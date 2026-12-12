// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PUBLISHED METADATA a DB (instance) parameter report carries
//! beside a value, through `DescribeDBParameters` and the `DescribeEngineDefaultParameters`
//! catalog it is joined onto.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST carrying the SigV4 credential scope the
//! router keys on, so every assertion reads the XML the emulator itself produced.
//!
//! The rules under test:
//!
//! 1. A caller's setting replaces the VALUE of the parameter's published catalog entry and
//!    none of its metadata columns: a row reported under `Source` `user` carries the entry's
//!    `Description`, `ApplyType`, `DataType`, `AllowedValues`, `IsModifiable` and
//!    `MinimumEngineVersion` exactly as the family's engine-default report publishes them,
//!    beside the caller's `ParameterValue`, `Source` and `ApplyMethod` — and a name the
//!    published catalog carries no entry for has no metadata to report, so it carries the
//!    caller's four members alone.
//! 2. A reset puts the published row back: the parameter is reported under the published
//!    source at the published value, with the SAME metadata columns it carried while the
//!    caller's value was in force, so a reset moves the value and the source and nothing else.
//! 3. `Description` is a column of every published entry, so it is reported for every entry
//!    the catalog carries — as the EMPTY text for an entry the published list carries no
//!    sentence for — and a parameter the published entry does not let a caller modify is
//!    refused at a modify rather than stored.
//!
//! The tables span what each rule generalises over rather than one request: the data types and
//! domain forms the catalog publishes (an enumerated string, a boolean, an integer range), a
//! parameter published only from the engine's later release line, a parameter outside the
//! published catalog, and both of the MySQL-compatible engines that publish the list.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, REGION};
use crate::db_parameters::{create_group, describe, modify_in};
use crate::engine_default_parameters::{reported, Reported};
use crate::published_parameter_descriptions::parameter_name_filter;

/// The per-instance engine-default door: the catalog a group's own report is joined onto.
const DEFAULTS: &str = "DescribeEngineDefaultParameters";

/// The family the settings below are written on: one release line of one engine, which is
/// what publishes a parameter list.
const FAMILY: &str = "mysql8.0";

/// `Parameter$Source` for a value the caller set.
const USER: &str = "user";

/// `Parameter$Source` for a value the engine's own build settles.
const ENGINE_DEFAULT: &str = "engine-default";

/// `Parameter$ApplyMethod` for a change a dynamic parameter takes without a restart.
const IMMEDIATE: &str = "immediate";

/// `Parameter$ApplyMethod` a parameter nobody has changed is reported under.
const PENDING_REBOOT: &str = "pending-reboot";

/// The error code Amazon RDS answers a parameter value it cannot serve with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The metadata columns of a published entry: the members a caller's VALUE does not replace.
type Metadata = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// The metadata columns of `row`: `(Description, ApplyType, DataType, AllowedValues,
/// IsModifiable, MinimumEngineVersion)`.
fn metadata(row: &Reported) -> Metadata {
    (
        row.description.clone(),
        row.apply_type.clone(),
        row.data_type.clone(),
        row.allowed_values.clone(),
        row.is_modifiable.clone(),
        row.minimum_engine_version.clone(),
    )
}

/// The row the engine-default door of `family` publishes for `name`, or `None` where that
/// family's published list carries no entry of that name.
async fn published(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
    name: &str,
) -> Option<Reported> {
    let mut params = vec![("DBParameterGroupFamily".to_string(), family.to_string())];
    params.extend(parameter_name_filter(name));
    let body = expect_ok(case, call(router, DEFAULTS, &params).await);
    reported(&body).into_iter().find(|row| row.name == name)
}

/// The rows `group` reports, narrowed to `names` by the one filter this operation supports
/// and to `source` where one is named.
async fn group_rows(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    names: &[&str],
    source: Option<&str>,
) -> Vec<Reported> {
    let mut extra: Vec<(&str, String)> = vec![("Filters.Filter.1.Name", "parameter-name".to_string())];
    for (index, name) in names.iter().enumerate() {
        extra.push((
            match index {
                0 => "Filters.Filter.1.Values.Value.1",
                1 => "Filters.Filter.1.Values.Value.2",
                2 => "Filters.Filter.1.Values.Value.3",
                _ => panic!("case {case:?}: this suite filters at most three names"),
            },
            (*name).to_string(),
        ));
    }
    if let Some(source) = source {
        extra.push(("Source", source.to_string()));
    }
    let body = expect_ok(case, describe(router, group, &extra).await);
    reported(&body)
}

/// The one row of `rows` named `name`.
fn row_named<'a>(case: &str, rows: &'a [Reported], name: &str) -> &'a Reported {
    rows.iter().find(|row| row.name == name).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected {name} in {:?}",
            rows.iter().map(|row| row.name.clone()).collect::<Vec<String>>()
        )
    })
}

/// One setting the caller writes: the case it stands for, the parameter, the value, and
/// whether the published catalog carries an entry for it at all.
struct Written {
    case: &'static str,
    name: &'static str,
    value: &'static str,
    /// Whether this family's published list carries an entry for the name, which is what
    /// decides whether there are metadata columns to join onto the setting.
    published: bool,
}

/// The settings rule 1 is asserted over: one per form the published record takes — a string
/// bounded by the engine's character-set table, a second parameter of that same pair, a
/// string bounded by an enumeration, a boolean, an integer bounded by a published range —
/// plus a name the published list carries no entry for, which the engine's own settings
/// namespace still admits.
const WRITTEN: &[Written] = &[
    Written {
        case: "a string parameter bounded by the engine's character-set table",
        name: "character_set_client",
        value: "utf8mb4",
        published: true,
    },
    Written {
        case: "the other half of that session pair",
        name: "character_set_results",
        value: "utf8mb4",
        published: true,
    },
    Written {
        case: "a string parameter bounded by an enumeration",
        name: "binlog_checksum",
        value: "NONE",
        published: true,
    },
    Written {
        case: "a boolean parameter",
        name: "autocommit",
        value: "0",
        published: true,
    },
    Written {
        case: "an integer parameter bounded by a published range",
        name: "connect_timeout",
        value: "20",
        published: true,
    },
    Written {
        case: "a setting the published list carries no entry for",
        name: "collation_connection",
        value: "utf8mb4_general_ci",
        published: false,
    },
];

/// A caller's setting is reported with the metadata columns of the parameter's published
/// entry, read back from the very catalog the join reads — and with none at all for a name
/// that catalog does not carry.
#[tokio::test]
async fn a_caller_set_parameter_is_reported_with_its_published_metadata() {
    let router = emulator();
    let group = create_group(&router, "the group under test", "metadata-join", FAMILY).await;

    for written in WRITTEN {
        let case = format!("{} ({})", written.case, written.name);
        let (status, body) = modify_in(
            &router,
            REGION,
            &group,
            &[(written.name, written.value, Some(IMMEDIATE))],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the published entry admits this value, got {body}"
        );

        let rows = group_rows(&router, &case, &group, &[written.name], Some(USER)).await;
        let row = row_named(&case, &rows, written.name);
        assert_eq!(
            (
                row.value.as_deref(),
                row.source.as_deref(),
                row.apply_method.as_deref()
            ),
            (Some(written.value), Some(USER), Some(IMMEDIATE)),
            "case {case:?}: expected the caller's value under the caller's source, got {row:?}"
        );

        let entry = published(&router, &case, FAMILY, written.name).await;
        assert_eq!(
            entry.is_some(),
            written.published,
            "case {case:?}: the published list carries an entry for this name: {}, got \
             {entry:?}",
            written.published
        );
        match entry {
            Some(entry) => {
                assert_eq!(
                    metadata(row),
                    metadata(&entry),
                    "case {case:?}: a setting replaces the published VALUE and no metadata \
                     column, got {row:?} against the published {entry:?}"
                );
                assert!(
                    row.description.is_some()
                        && row.apply_type.is_some()
                        && row.data_type.is_some()
                        && row.allowed_values.is_some()
                        && row.is_modifiable.is_some(),
                    "case {case:?}: every metadata column of the published entry is reported, \
                     got {row:?}"
                );
            }
            None => assert_eq!(
                metadata(row),
                (None, None, None, None, None, None),
                "case {case:?}: there is no published entry to join onto, so no metadata \
                 column is reported, got {row:?}"
            ),
        }
    }
}

/// A reset moves the value and the source back to the published row and leaves every metadata
/// column exactly as it was.
#[tokio::test]
async fn a_reset_parameter_keeps_the_published_metadata_it_carried() {
    let router = emulator();
    let group = create_group(&router, "the group under test", "metadata-reset", FAMILY).await;

    let kept = "character_set_client";
    let cleared = "binlog_checksum";
    let settings = [
        (kept, "utf8mb4", Some(IMMEDIATE)),
        (cleared, "NONE", Some(IMMEDIATE)),
    ];
    let (status, body) = modify_in(&router, REGION, &group, &settings).await;
    assert_eq!(status, 200, "the published entries admit these values, got {body}");

    let before = group_rows(&router, "before the reset", &group, &[kept, cleared], None).await;
    let set = metadata(row_named("before the reset", &before, cleared));

    expect_ok(
        "the reset",
        call(
            &router,
            "ResetDBParameterGroup",
            &[
                ("DBParameterGroupName", group.as_str()),
                ("Parameters.Parameter.1.ParameterName", cleared),
            ],
        )
        .await,
    );

    let held = group_rows(&router, "the caller's own settings", &group, &[kept, cleared], Some(USER))
        .await;
    assert_eq!(
        held.iter().map(|row| row.name.clone()).collect::<Vec<String>>(),
        vec![kept.to_string()],
        "the reset takes the one setting away and leaves the other, got {held:?}"
    );

    let after = group_rows(&router, "after the reset", &group, &[kept, cleared], None).await;
    let row = row_named("after the reset", &after, cleared);
    let entry = published(&router, "after the reset", FAMILY, cleared)
        .await
        .expect("the family publishes this parameter");
    assert_eq!(
        (row.value.as_deref(), row.source.as_deref()),
        (entry.value.as_deref(), Some(ENGINE_DEFAULT)),
        "a reset parameter falls back to the published value under the published source, got \
         {row:?}"
    );
    assert_eq!(
        metadata(row),
        set,
        "a reset moves the value and the source and no metadata column, got {row:?}"
    );
    assert_eq!(
        metadata(row),
        metadata(&entry),
        "the metadata columns are the published entry's, got {row:?} against {entry:?}"
    );
}

/// The switch the published list of the engine's 8.0 release line carries WITHOUT text: the
/// families of that line publish the entry with an empty `Description`, the earlier line's
/// families carry no such parameter, and a group of that line reports the same record under
/// the apply method a parameter nobody has changed carries.
#[tokio::test]
async fn an_entry_the_published_list_carries_no_text_for_reports_an_empty_description() {
    let router = emulator();

    /// The entry, as the published list of the 8.0 line carries it.
    const NAME: &str = "binlog_direct_non_transactional_updates";

    for family in ["mysql8.0", "aurora-mysql8.0", "mariadb10.11"] {
        let case = format!("{NAME} of {family}");
        let entry = published(&router, &case, family, NAME)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: this family publishes the entry"));
        assert_eq!(
            (
                entry.description.as_deref(),
                entry.apply_type.as_deref(),
                entry.data_type.as_deref(),
                entry.allowed_values.as_deref(),
                entry.value.as_deref(),
                entry.is_modifiable.as_deref(),
                entry.source.as_deref(),
            ),
            (
                Some(""),
                Some("dynamic"),
                Some("boolean"),
                Some("0,1"),
                Some("0"),
                Some("false"),
                Some(ENGINE_DEFAULT),
            ),
            "case {case:?}: expected the published record, with the empty text reported as an \
             empty Description, got {entry:?}"
        );
        assert_eq!(
            entry.minimum_engine_version, None,
            "case {case:?}: the bound is the published catalog's, so no engine release is \
             named, got {entry:?}"
        );
    }

    for family in ["mysql5.7", "aurora-mysql5.7"] {
        let case = format!("{NAME} of {family}");
        let entry = published(&router, &case, family, NAME).await;
        assert!(
            entry.is_none(),
            "case {case:?}: the published list of this line carries no such entry, got {entry:?}"
        );
    }

    // A group of a family that publishes the entry reports the same record, under the apply
    // method a parameter nobody has changed carries — and the published entry does not let a
    // caller set it, so a modify of it is refused rather than stored.
    let group = create_group(&router, "the group under test", "empty-text", FAMILY).await;
    let rows = group_rows(&router, "the group's own report", &group, &[NAME], None).await;
    let row = row_named("the group's own report", &rows, NAME);
    assert_eq!(
        (row.description.as_deref(), row.apply_method.as_deref()),
        (Some(""), Some(PENDING_REBOOT)),
        "the group reports the published text and the apply method of an unchanged parameter, \
         got {row:?}"
    );

    for name in [NAME, "binlog_expire_logs_seconds"] {
        let case = format!("a modify of {name}");
        let body = expect_error(
            &case,
            modify_in(&router, REGION, &group, &[(name, "0", None)]).await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        assert!(
            body.contains(&format!("The parameter {name} cannot be modified.")),
            "case {case:?}: expected the refusal naming the parameter, got {body}"
        );
    }
}
