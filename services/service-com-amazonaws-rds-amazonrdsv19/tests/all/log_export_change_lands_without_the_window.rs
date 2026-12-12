// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHEN a `ModifyDBInstance` log-export change takes effect.
//!
//! The rule under test: `CloudwatchLogsExportConfiguration` is "the log types to be enabled
//! for export to CloudWatch Logs for a specific DB instance. A change to the
//! `CloudwatchLogsExportConfiguration` parameter is always applied to the DB instance
//! immediately. Therefore, the `ApplyImmediately` parameter has no effect." So the delta a
//! modification stages for that member is owed from the instant the call was accepted whatever
//! `ApplyImmediately` said, and never waits for the preferred maintenance window: the
//! instance reports it under `PendingModifiedValues.PendingCloudwatchLogsExports` until it
//! lands and lists the types it is exporting in `EnabledCloudwatchLogsExports` from then on.
//! Every OTHER setting the same request stages goes on waiting for that window, which is what
//! `ApplyImmediately` disabled asks for.
//!
//! Each instance here keeps a maintenance window whose next occurrence is days away, so a
//! setting that does wait for the window cannot land while the suite runs: what makes the
//! log-export delta land is its own documented instant and nothing else.
//!
//! The rows span what the rule generalises over: the `ApplyImmediately` the request carries
//! (omitted, disabled, enabled), the DIRECTION of the delta (a type enabled, a type disabled,
//! and one of each in a single request), the NUMBER of types it names, and the engine whose
//! log types they are — the values `CloudwatchLogsExportConfiguration` publishes per engine
//! (RDS for PostgreSQL: `postgresql | upgrade | iam-db-auth-error`; RDS for MySQL: `error |
//! general | slowquery | iam-db-auth-error`).
//!
//! Every call goes over the wire through `db_instances::emulator` as a real awsQuery form
//! POST, and every wait is a poll for the CONDITION a client waits on — never a sleep for the
//! span this service owes a change.

use std::time::Instant;

use service_com_amazonaws_rds_amazonrdsv19::state::STATUS_TRANSITION_DELAY;

use crate::db_instances::{call, emulator, expect_ok, optional_text, subtrees};
use crate::pending_modified_values::{pending, poll_instance, texts_in, window_days_ahead};

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The compute class and storage every instance below is created with.
const CLASS: &str = "db.t3.micro";
const STORAGE: &str = "20";

/// One row of the log-export table.
struct Case {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    master_username: &'static str,
    /// The log types the CREATE turns on, which are the ones the instance exports before the
    /// modification.
    created_with: &'static [&'static str],
    /// The types the modification's `EnableLogTypes` names.
    enable: &'static [&'static str],
    /// The types its `DisableLogTypes` names.
    disable: &'static [&'static str],
    /// The `ApplyImmediately` the request carries, or `None` for a request that omits the
    /// member altogether — the default, which is "disabled by default".
    apply_immediately: Option<bool>,
    /// The list the instance must report once the delta has landed.
    exporting: &'static [&'static str],
}

const CASES: &[Case] = &[
    Case {
        case: "a type enabled by a request that omits ApplyImmediately",
        identifier: "emu-logx-omitted",
        engine: "postgres",
        master_username: "pgadmin",
        created_with: &[],
        enable: &["postgresql"],
        disable: &[],
        apply_immediately: None,
        exporting: &["postgresql"],
    },
    Case {
        case: "the one exported type disabled while ApplyImmediately is disabled",
        identifier: "emu-logx-disabled",
        engine: "postgres",
        master_username: "pgadmin",
        created_with: &["postgresql"],
        enable: &[],
        disable: &["postgresql"],
        apply_immediately: Some(false),
        exporting: &[],
    },
    Case {
        case: "two types of a mysql instance enabled at once while ApplyImmediately is disabled",
        identifier: "emu-logx-two-types",
        engine: "mysql",
        master_username: "myadmin",
        created_with: &[],
        enable: &["error", "slowquery"],
        disable: &[],
        apply_immediately: Some(false),
        exporting: &["error", "slowquery"],
    },
    Case {
        case: "one type enabled and another disabled in the same deferred request",
        identifier: "emu-logx-both-ways",
        engine: "mysql",
        master_username: "myadmin",
        created_with: &["general"],
        enable: &["slowquery"],
        disable: &["general"],
        apply_immediately: Some(false),
        exporting: &["slowquery"],
    },
    Case {
        case: "a type enabled by a request that asks for its changes at once",
        identifier: "emu-logx-at-once",
        engine: "postgres",
        master_username: "pgadmin",
        created_with: &[],
        enable: &["upgrade"],
        disable: &[],
        apply_immediately: Some(true),
        exporting: &["upgrade"],
    },
];

/// Create one row's instance with a maintenance window days away and the types the row was
/// created exporting, and wait until it reports itself `available`.
async fn provision(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Case,
    window: &str,
) {
    let mut settings: Vec<(String, String)> = params![
        "DBInstanceIdentifier" => row.identifier,
        "Engine" => row.engine,
        "DBInstanceClass" => CLASS,
        "AllocatedStorage" => STORAGE,
        "MasterUsername" => row.master_username,
        "MasterUserPassword" => "a-strong-password-1",
        "PreferredMaintenanceWindow" => window,
    ]
    .iter()
    .map(|(member, value)| ((*member).to_string(), value.clone()))
    .collect();
    settings.extend(list_members("EnableCloudwatchLogsExports", row.created_with));
    expect_ok(row.case, call(router, "CreateDBInstance", &settings).await);
}

/// The awsQuery members of one list parameter: `<prefix>.member.<n>`, numbered from one.
fn list_members(prefix: &str, values: &[&str]) -> Vec<(String, String)> {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            (
                format!("{prefix}.member.{}", index + 1),
                (*value).to_string(),
            )
        })
        .collect()
}

/// The `EnabledCloudwatchLogsExports` entries one `DBInstance` envelope reports.
fn exports_of(instance: &str) -> Vec<String> {
    texts_in(instance, "EnabledCloudwatchLogsExports")
}

/// What the instance reports as the log-export change being applied, or `None` when it reports
/// none: `(LogTypesToEnable, LogTypesToDisable)`.
fn pending_exports(instance: &str) -> Option<(Vec<String>, Vec<String>)> {
    let staged = pending(instance)?;
    let delta = subtrees(&staged, "PendingCloudwatchLogsExports")
        .into_iter()
        .next()?;
    Some((
        texts_in(&delta, "LogTypesToEnable"),
        texts_in(&delta, "LogTypesToDisable"),
    ))
}

/// Stage one row's log-export delta, and answer the `DBInstance` the modification itself
/// reported.
async fn modify_exports(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Case,
) -> String {
    let mut settings: Vec<(String, String)> =
        vec![("DBInstanceIdentifier".to_string(), row.identifier.to_string())];
    if let Some(immediately) = row.apply_immediately {
        settings.push(("ApplyImmediately".to_string(), immediately.to_string()));
    }
    settings.extend(list_members(
        "CloudwatchLogsExportConfiguration.EnableLogTypes",
        row.enable,
    ));
    settings.extend(list_members(
        "CloudwatchLogsExportConfiguration.DisableLogTypes",
        row.disable,
    ));
    let answered = expect_ok(row.case, call(router, "ModifyDBInstance", &settings).await);
    subtrees(&answered, "DBInstance")
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the modification answers with the instance, got {answered}",
                row.case
            )
        })
}

#[tokio::test]
async fn a_log_export_change_lands_whatever_apply_immediately_said() {
    let router = emulator();
    // One window for the whole table, days away from the instant the suite runs at, so no
    // occurrence of it opens while the rows run: a change that waits for the window cannot
    // land here.
    let window = window_days_ahead();

    // The instances are provisioned TOGETHER, so the spans their creates owe overlap rather
    // than running one after another.
    for row in CASES {
        provision(&router, row, &window).await;
    }
    for row in CASES {
        let created = poll_instance(
            &router,
            row.case,
            &format!("{} reaching available", row.identifier),
            row.identifier,
            |instance| optional_text(instance, "DBInstanceStatus").as_deref() == Some("available"),
        )
        .await;
        let exporting = exports_of(&created);
        let created_with: Vec<String> =
            row.created_with.iter().map(|t| (*t).to_string()).collect();
        assert_eq!(
            exporting, created_with,
            "case {:?}: expected the created instance to export {created_with:?}, got \
             {exporting:?}",
            row.case
        );
    }

    // The delta is staged by each modification and reported as pending by the call that
    // accepted it: the change is applied asynchronously, so it is published before it lands.
    for row in CASES {
        let answered = modify_exports(&router, row).await;
        let staged = pending_exports(&answered).unwrap_or_else(|| {
            panic!(
                "case {:?}: the log-export change must be reported as pending, got {answered}",
                row.case
            )
        });
        let enabling: Vec<String> = row.enable.iter().map(|t| (*t).to_string()).collect();
        let disabling: Vec<String> = row.disable.iter().map(|t| (*t).to_string()).collect();
        assert_eq!(
            staged,
            (enabling.clone(), disabling.clone()),
            "case {:?}: expected the types being enabled and disabled reported as \
             ({enabling:?}, {disabling:?}), got {staged:?}",
            row.case
        );
        // A modification the caller did not ask to apply at once takes the instance out of
        // service for nothing, so it is still running.
        if row.apply_immediately != Some(true) {
            let status = optional_text(&answered, "DBInstanceStatus");
            assert_eq!(
                status.as_deref(),
                Some("available"),
                "case {:?}: expected the instance to stay available, got {status:?}",
                row.case
            );
        }
    }

    // And each delta LANDS, on its own documented instant, while the window every other
    // staged setting waits for stays shut.
    for row in CASES {
        let expected: Vec<String> = row.exporting.iter().map(|t| (*t).to_string()).collect();
        let landed = poll_instance(
            &router,
            row.case,
            &format!("{} exporting {:?}", row.identifier, row.exporting),
            row.identifier,
            |instance| exports_of(instance) == expected,
        )
        .await;
        let exporting = exports_of(&landed);
        assert_eq!(
            exporting, expected,
            "case {:?}: expected the instance to export {expected:?} once the change landed, \
             got {exporting:?}",
            row.case
        );
        // Nothing of the delta is left pending: `PendingModifiedValues` reports "changes that
        // will be applied", and this one has been.
        let left = pending_exports(&landed);
        assert!(
            left.is_none(),
            "case {:?}: expected no log-export change left pending, got {left:?}",
            row.case
        );
    }
}

/// The setting staged beside the log-export delta in ONE request, with the value the
/// instance runs under and the value the modification asks for.
const STAGED_MEMBER: &str = "AllocatedStorage";
const STAGED_VALUE: &str = "30";

/// How long the storage change is watched after the log-export delta landed: several times
/// over the span this service owes a change it has accepted, so a read taken after every
/// instant the clock could have made the staged setting due is included. Nothing asserts how
/// long the reads took or how many there were.
fn observation_span() -> std::time::Duration {
    STATUS_TRANSITION_DELAY * 8
}

/// The gap between two reads of the loop below.
const READ_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

#[tokio::test]
async fn the_log_export_delta_lands_while_what_was_staged_beside_it_waits_for_the_window() {
    let router = emulator();
    let window = window_days_ahead();
    let row = &Case {
        case: "a log-export change and a storage change in one deferred request",
        identifier: "emu-logx-and-storage",
        engine: "postgres",
        master_username: "pgadmin",
        created_with: &[],
        enable: &["postgresql"],
        disable: &[],
        apply_immediately: Some(false),
        exporting: &["postgresql"],
    };
    provision(&router, row, &window).await;
    poll_instance(
        &router,
        row.case,
        &format!("{} reaching available", row.identifier),
        row.identifier,
        |instance| optional_text(instance, "DBInstanceStatus").as_deref() == Some("available"),
    )
    .await;

    // ONE modification, carrying both the log-export delta and a setting that waits for the
    // window, with `ApplyImmediately` disabled.
    expect_ok(
        row.case,
        call(
            &router,
            "ModifyDBInstance",
            &[
                ("DBInstanceIdentifier", row.identifier.to_string()),
                ("ApplyImmediately", "false".to_string()),
                (STAGED_MEMBER, STAGED_VALUE.to_string()),
                (
                    "CloudwatchLogsExportConfiguration.EnableLogTypes.member.1",
                    row.enable[0].to_string(),
                ),
            ],
        )
        .await,
    );

    let landed = poll_instance(
        &router,
        row.case,
        &format!("{} exporting {:?}", row.identifier, row.exporting),
        row.identifier,
        |instance| exports_of(instance) == vec!["postgresql".to_string()],
    )
    .await;
    let left = pending_exports(&landed);
    assert!(
        left.is_none(),
        "case {:?}: expected no log-export change left pending, got {left:?}",
        row.case
    );

    // The storage change stays staged, read after read, for the whole observation span: the
    // window it waits for is days away, and the log-export delta landing is not that window
    // coming round.
    let until = Instant::now() + observation_span();
    let mut reads = 0usize;
    loop {
        let instance = poll_instance(
            &router,
            row.case,
            &format!("{} answering a read", row.identifier),
            row.identifier,
            |_| true,
        )
        .await;
        reads += 1;
        let live = optional_text(&instance, STAGED_MEMBER);
        assert_eq!(
            live.as_deref(),
            Some(STORAGE),
            "case {:?}: expected the live {STAGED_MEMBER} to stay {STORAGE:?} outside the \
             window, got {live:?} on read {reads}",
            row.case
        );
        let staged = pending(&instance).unwrap_or_else(|| {
            panic!(
                "case {:?}: the staged {STAGED_MEMBER} must stay pending, got {instance} on \
                 read {reads}",
                row.case
            )
        });
        let waiting = optional_text(&staged, STAGED_MEMBER);
        assert_eq!(
            waiting.as_deref(),
            Some(STAGED_VALUE),
            "case {:?}: expected {STAGED_MEMBER} {STAGED_VALUE:?} published as pending, got \
             {waiting:?} on read {reads}",
            row.case
        );
        let exporting = exports_of(&instance);
        assert_eq!(
            exporting,
            vec!["postgresql".to_string()],
            "case {:?}: expected the landed export to stay listed, got {exporting:?} on read \
             {reads}",
            row.case
        );
        if Instant::now() >= until {
            break;
        }
        tokio::time::sleep(READ_INTERVAL).await;
    }
    assert!(
        reads > 1,
        "case {:?}: the holding must be observed on more than one read, got {reads}",
        row.case
    );
}
