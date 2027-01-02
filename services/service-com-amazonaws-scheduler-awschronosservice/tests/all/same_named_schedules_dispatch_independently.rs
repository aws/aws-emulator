// SPDX-License-Identifier: CC0-1.0

//! Same-named schedules in different groups are DISPATCHED independently: end to end over
//! the wire through the real `MultiServiceRouter`, with AWS Batch, Amazon SQS and IAM
//! mounted beside EventBridge Scheduler on ONE engine — so each occurrence is asserted
//! where a client observes it, in the tags AWS Batch's own `ListTagsForResource` reports
//! for the resource the invoked call acts on.
//!
//! RULE: a schedule's identity on the dispatch clock is the pair of the group it lives in
//! and its own name — the identity its group-qualified `ScheduleArn` carries
//! (`^arn:aws[a-z-]*:scheduler:[a-z0-9\-]+:\d{12}:schedule\/[0-9a-zA-Z-_.]+\/[0-9a-zA-Z-_.]+$`,
//! `smithy_query(query="operation",operation="CreateSchedule")`) — so each schedule of one
//! name in several groups is armed and invoked on its OWN series, with the reserved
//! schedule-arn context attribute resolving to its OWN ARN, and what becomes of a
//! same-named sibling in another group settles nothing about it: a live sibling fires its
//! own occurrence beside it, and a sibling that has been disabled or deleted fires none
//! while this one still does.
//!
//! This is the dispatch half of the identity rule whose control-plane half
//! (`CreateSchedule`'s answer, the per-group conflict, the per-group read and listing) is
//! asserted in `tests/all/schedule_identity_is_group_and_name.rs`: there both holders of a
//! name are left live, while the rows here differ along what the SIBLING is left as.
//!
//! The rows span the class rather than one recorded case: they differ along what becomes of
//! the sibling holding the same name (left live, `UpdateSchedule`d to `DISABLED`, and
//! `DeleteSchedule`d), along whether the two occurrences fall at the SAME instant or at
//! staggered ones, along the pair of groups sharing the name (the built-in group beside a
//! created one, and two created groups) and along the name itself (a single character, a
//! name using every character class the pattern admits, and the published 64-character
//! maximum — the last both with a live sibling, where BOTH holders of the longest name a
//! group admits fire, and with a sibling that has been disabled).
//!
//! Nothing here waits for a fixed span: each wait watches for the CONDITION it expects
//! until a generous deadline, and the check of an absence keeps looking for as long as a
//! delivery this emulator would have made needs.

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::schedule_invocation::{
    at_expression_body, given_execution_role_granting, schedule_read, scheduler, seconds_from_now,
    POLL_INTERVAL, REGION,
};
use crate::universal_target_batch_invocation::{
    emulator, given_group, given_scheduling_policy, listed_tags, SCHEDULE_ARN_ATTRIBUTE,
    TAG_RESOURCE, UNIVERSAL_TARGET,
};
use crate::wire_harness::{account_id, error_code};

/// How long the wait for the occurrences watches for the condition it expects: room for the
/// invocation clock's ticks and the in-process calls on a host running every suite at once,
/// not a latency expectation.
const PATIENCE: Duration = Duration::from_secs(90);

/// How long the check of the occurrences that must NOT happen keeps looking, so an
/// invocation this emulator would have made has had its chance. Nothing is asserted about
/// how long anything took.
const QUIET_WINDOW: Duration = Duration::from_secs(10);

/// How far ahead of its own create the FIRST holder of a row's name states its one
/// occurrence.
const OCCURRENCE_IN: u64 = 8;

/// How far ahead the row's SECOND holder states its occurrence when the row staggers the
/// two, so one name's two schedules are seen on two different instants as well as on one.
const STAGGERED_OCCURRENCE_IN: u64 = 12;

/// The built-in schedule group every account owns, which a row pairs with a created one.
const BUILT_IN_GROUP: &str = "default";

/// The published maximum of `Name`'s `@length`
/// (`smithy_query(query="shape",shape="com.amazonaws.scheduler#Name")`: min 1, max 64).
const NAME_MAX: usize = 64;

/// The `ScheduleState` a row puts its sibling into, as that enum spells it.
const DISABLED: &str = "DISABLED";

/// See [`DISABLED`].
const ENABLED: &str = "ENABLED";

/// What becomes of the SECOND holder of the row's name, which is what the row varies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sibling {
    /// Left exactly as it was created, so it fires its own occurrence.
    Live,
    /// Put into `DISABLED` by an `UpdateSchedule`, so it invokes nothing — "specifies
    /// whether the schedule is enabled or disabled".
    Disabled,
    /// Removed by a `DeleteSchedule` addressed to its own group, so it invokes nothing and
    /// no longer resolves.
    Deleted,
}

/// One row: the name two groups share, which groups share it, when each holder's one
/// occurrence falls, and what becomes of the second holder.
struct Row {
    case: &'static str,
    /// Built when the row runs, so a length bound is COMPUTED rather than typed out.
    name: fn() -> String,
    /// The group of the holder every row asserts fires.
    first: &'static str,
    /// The group of the holder the row then acts on.
    second: &'static str,
    /// Whether the second holder's occurrence falls at the first's instant or later.
    staggered: bool,
    sibling: Sibling,
}

const ROWS: &[Row] = &[
    Row {
        case: "both holders left live, firing at the same instant, in the built-in group \
               and a created one",
        name: || "z".to_string(),
        first: BUILT_IN_GROUP,
        second: "dispatch-tenant-a",
        staggered: false,
        sibling: Sibling::Live,
    },
    Row {
        case: "both holders left live at staggered instants, in two created groups",
        name: || "Ten4nt.7_west-2".to_string(),
        first: "dispatch-tenant-b",
        second: "dispatch-tenant-c",
        staggered: true,
        sibling: Sibling::Live,
    },
    Row {
        case: "the sibling holder disabled, in two created groups",
        name: || format!("sim{}", "y".repeat(NAME_MAX - 3)),
        first: "dispatch-tenant-d",
        second: "dispatch-tenant-e",
        staggered: false,
        sibling: Sibling::Disabled,
    },
    Row {
        case: "both holders left live at the published 64-character maximum, firing at the \
               same instant, in two created groups",
        name: || format!("Fired.A_b-9{}", "n".repeat(NAME_MAX - "Fired.A_b-9".len())),
        first: "dispatch-tenant-g",
        second: "dispatch-tenant-h",
        staggered: false,
        sibling: Sibling::Live,
    },
    Row {
        case: "the sibling holder deleted, in a created group and the built-in one",
        name: || "d.1".to_string(),
        first: "dispatch-tenant-f",
        second: BUILT_IN_GROUP,
        staggered: true,
        sibling: Sibling::Deleted,
    },
];

/// The ARN a schedule of `name` in `group` is identified by: the total function of the
/// partition, the service, the Region, the account, the GROUP and the name that a schedule
/// ARN is, written out here so every expectation is computed rather than read back out of
/// the answer being checked.
fn schedule_arn(group: &str, name: &str) -> String {
    format!(
        "arn:aws:scheduler:{REGION}:{}:schedule/{group}/{name}",
        account_id()
    )
}

/// The tag key the holder of row `row` in its group number `which` writes, so every
/// schedule of the table has a key of its own on the one resource they all tag.
fn tag_key(row: usize, which: usize) -> String {
    format!("dispatched-{row}-{which}")
}

/// The definition a holder is written with: the universal AWS Batch tag write, whose one
/// tag carries the reserved schedule-arn attribute, due at `at`.
fn definition(
    group: &str,
    role: &str,
    policy_arn: &str,
    key: &str,
    at: SystemTime,
    state: &str,
) -> Value {
    let input =
        json!({ "ResourceArn": policy_arn, "Tags": { key: SCHEDULE_ARN_ATTRIBUTE } }).to_string();
    json!({
        "GroupName": group,
        "ScheduleExpression": format!("at({})", at_expression_body(at)),
        "ScheduleExpressionTimezone": "UTC",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": state,
        "Target": {
            "Arn": UNIVERSAL_TARGET,
            "RoleArn": role,
            "Input": input,
            "RetryPolicy": { "MaximumRetryAttempts": 3, "MaximumEventAgeInSeconds": 300 },
        },
    })
}

/// What one prepared row carries into the assertions on its occurrences.
struct Prepared {
    case: &'static str,
    /// The tag key of each holder that must have fired, with the ARN it must have written.
    fired: Vec<(String, String)>,
    /// The tag key of the holder that must have fired NOTHING, for the rows that leave one
    /// that may not.
    silent: Option<String>,
}

/// Every row: one name in two groups is two schedules the clock holds apart, so the holder
/// this row asserts fires does so with its own group-qualified ARN whether its same-named
/// sibling fires beside it, has been disabled, or has been deleted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_same_named_sibling_settles_nothing_about_a_schedule_s_own_occurrence() {
    let emulator = emulator();
    let table = "the independent dispatch table";
    // ONE resource every occurrence of the table tags, so the tag each schedule wrote is
    // read side by side with the others on the resource they all act on.
    let policy_arn = given_scheduling_policy(&emulator, table, "dispatch-identity-policy").await;
    let role = given_execution_role_granting(
        &emulator,
        table,
        "dispatch-identity-role",
        &[(TAG_RESOURCE, policy_arn.as_str())],
    )
    .await;

    let mut prepared = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        prepared.push(written(&emulator, index, row, &role, &policy_arn).await);
    }

    // Every holder that must fire has written its own tag, valued with its OWN
    // group-qualified ARN. The wait watches for that condition rather than for a span.
    let expected: BTreeMap<String, String> = prepared
        .iter()
        .flat_map(|state| state.fired.iter().cloned())
        .collect();
    let deadline = Instant::now() + PATIENCE;
    loop {
        let tags = listed_tags(&emulator, table, &policy_arn).await;
        let missing: BTreeMap<&String, &String> = expected
            .iter()
            .filter(|(key, value)| tags.get(*key) != Some(*value))
            .collect();
        if missing.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {table:?}: expected every live holder of a shared name to fire with its \
             own ARN; still missing {missing:?}, got {tags:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // ...and the holder a row disabled or deleted has written nothing at all: its key never
    // appears, however long the check keeps looking.
    let silent: Vec<(&str, &String)> = prepared
        .iter()
        .filter_map(|state| state.silent.as_ref().map(|key| (state.case, key)))
        .collect();
    let deadline = Instant::now() + QUIET_WINDOW;
    while Instant::now() < deadline {
        let tags = listed_tags(&emulator, table, &policy_arn).await;
        for (case, key) in &silent {
            assert!(
                !tags.contains_key(*key),
                "case {case:?}: expected the sibling holder to fire nothing, so no \
                 {key:?} tag, got {tags:?}"
            );
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Write one row's two holders of its shared name, act on the second as the row asks, and
/// assert the first is left exactly as it was: what the row then expects its occurrences to
/// have done.
async fn written(
    emulator: &MultiServiceRouter,
    index: usize,
    row: &'static Row,
    role: &str,
    policy_arn: &str,
) -> Prepared {
    let case = row.case;
    let name = (row.name)();
    assert!(
        name.len() <= NAME_MAX,
        "case {case:?}: the row's own name is inside the published maximum, got {} characters",
        name.len()
    );
    for group in [row.first, row.second] {
        if group != BUILT_IN_GROUP {
            given_group(emulator, case, group).await;
        }
    }

    // The two holders, each with its own tag key and its own occurrence instant. The
    // instants are pinned immediately before the writes that state them, so both are still
    // ahead of the clock however loaded the host is.
    let first_key = tag_key(index, 0);
    let second_key = tag_key(index, 1);
    let first_at = seconds_from_now(OCCURRENCE_IN);
    let second_at = if row.staggered {
        seconds_from_now(STAGGERED_OCCURRENCE_IN)
    } else {
        first_at
    };
    for (group, key, at) in [
        (row.first, &first_key, first_at),
        (row.second, &second_key, second_at),
    ] {
        let (status, created) = scheduler(
            emulator,
            "POST",
            &format!("/schedules/{name}"),
            Some(definition(group, role, policy_arn, key, at, ENABLED)),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateSchedule in {group:?} answered {status} {created}"
        );
        let arn = schedule_arn(group, &name);
        assert_eq!(
            created["ScheduleArn"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected the create in {group:?} to answer {arn:?}, got {created}"
        );
    }

    // What the row does to the SECOND holder, which is the dimension the rows differ along.
    match row.sibling {
        Sibling::Live => {}
        Sibling::Disabled => {
            let (status, updated) = scheduler(
                emulator,
                "PUT",
                &format!("/schedules/{name}"),
                Some(definition(
                    row.second,
                    role,
                    policy_arn,
                    &second_key,
                    second_at,
                    DISABLED,
                )),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: UpdateSchedule in {:?} answered {status} {updated}",
                row.second
            );
        }
        Sibling::Deleted => {
            let (status, deleted) = scheduler(
                emulator,
                "DELETE",
                &format!("/schedules/{name}?groupName={}", row.second),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DeleteSchedule in {:?} answered {status} {deleted}",
                row.second
            );
            // The holder the row deleted no longer resolves, while the one it did not is
            // read back below: the delete reached the schedule of ONE group.
            let (status, refused) = schedule_read(emulator, row.second, &name).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: expected the deleted sibling to resolve no more, got {status} \
                 {refused}"
            );
        }
    }

    // The holder this row asserts fires is untouched by what happened to its sibling: it
    // still resolves under its own group, carrying its own ARN and still `ENABLED`.
    let (status, read) = schedule_read(emulator, row.first, &name).await;
    let arn = schedule_arn(row.first, &name);
    assert_eq!(
        (
            status,
            read["Arn"].as_str(),
            read["GroupName"].as_str(),
            read["Name"].as_str(),
            read["State"].as_str(),
        ),
        (
            200,
            Some(arn.as_str()),
            Some(row.first),
            Some(name.as_str()),
            Some(ENABLED),
        ),
        "case {case:?}: expected the surviving holder to read back as its own, got {status} \
         {read}"
    );

    let mut fired = vec![(first_key, arn)];
    let mut silent = None;
    match row.sibling {
        Sibling::Live => fired.push((second_key, schedule_arn(row.second, &name))),
        Sibling::Disabled | Sibling::Deleted => silent = Some(second_key),
    }
    Prepared {
        case,
        fired,
        silent,
    }
}
