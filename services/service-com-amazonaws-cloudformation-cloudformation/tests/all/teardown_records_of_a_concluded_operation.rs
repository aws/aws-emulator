// SPDX-License-Identifier: CC0-1.0

//! WHEN the records a stack operation's walk still owes are recorded if the operation
//! CONCLUDES before the span that walk was laid out across has elapsed — read end to end over
//! the awsQuery wire, by a client that reads the log as soon as the operation answers.
//!
//! RULE: **`StackEvent$Timestamp` is "time the status was updated", so the records a stack
//! operation's walk still owes when that operation concludes are recorded at that conclusion
//! KEEPING THE SHAPE OF THE WALK: the records the walk made at one instant — the resources of
//! one level of the dependency graph, which it schedules and finishes together — carry one
//! instant, and the records of a level come after the records of the level that level waited
//! for.** So the deletions of resources with no dependency between them OVERLAP, and a
//! dependent's `DELETE_COMPLETE` comes at or before its dependency's `DELETE_IN_PROGRESS`,
//! whether the client reads the log a poll interval later or the moment the call answers.
//!
//! A DELETION is what reads the log first: it is due its terminal status as soon as the
//! resources it took down are gone (`state::DELETION_CONCLUSION_DELAY`), so a client's first
//! poll concludes it while the walk's own span is still running and every record that span
//! still owed falls due at once. Without the rule those records are stamped one ordering step
//! apart in the order the walk happened to visit the resources, so a client reading a teardown
//! it has just asked for sees independent branches coming down one after another — their
//! intervals disjoint — and anything keyed on two branches tearing down concurrently reads a
//! sequence that never happened.
//!
//! The rows differ along what the rule generalises over: the SHAPE of the relation (one level
//! on its own, two independent branches behind a level, a diamond with a join), HOW MANY
//! resources one level carries (two, three, five), and the resource TYPES (ones an owning
//! service of this emulator really holds — an `AWS::SNS::Topic`, an `AWS::SSM::Parameter` —
//! and one it provisions nowhere, `AWS::CloudFormation::WaitConditionHandle`). Every case is
//! read twice — the reading that concludes the teardown, and a later reading of the same log —
//! so the instants a client reads are the ones the walk recorded and are never restamped.
//! (`stack_teardown_events.rs` is the suite that reads a teardown's log a transition later,
//! which is the same walk read after its own span has elapsed.)
//!
//! Nothing here asserts on elapsed time or on how fast the host runs: every wait is on a
//! CONDITION — the stack's own terminal record appearing in the log, the status the stack comes
//! to rest in — looked for again until it holds or a generous deadline passes.
//!
//! The second test is the other way a walk outlives its operation: a create held at a wait
//! condition nothing signals, whose own `Timeout` ends the operation while the walk has not
//! reached the resource declared BEHIND the gate at all, so BOTH records that resource owes
//! fall due at the conclusion.

use std::time::Instant;

use service_com_amazonaws_cloudformation_cloudformation::state::resource_status;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{settled_stack_status, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL};
use crate::stack_event_timeline::{events_of, finished, instant, last_instant, scheduled, Event};
use crate::stack_lifecycle::{
    call, create_stack, describe_stack, member, router, xml_text, REGION,
};

/// The `StackStatus` a create must settle in for the teardown below to be the thing under
/// test (`com.amazonaws.cloudformation#StackStatus`).
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// A policy document an `AWS::SNS::TopicPolicy` declares, spelled as the template's own nested
/// JSON object — the join of the diamond row.
const TOPIC_POLICY_DOCUMENT: &str = r#"{"Version":"2012-10-17","Statement":[
    {"Effect":"Allow","Principal":"*","Action":"sns:Publish","Resource":"*"}]}"#;

/// One row: a stack to build and tear down, the dependency edges its template states and the
/// resources it leaves independent of one another.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: String,
    /// `(dependency, dependent)`: the teardown walks the relation BACKWARDS, so the dependent
    /// is gone before the dependency's deletion starts.
    edges: &'static [(&'static str, &'static str)],
    /// Groups of resources with no dependency between them, whose deletions therefore
    /// overlap.
    concurrent: &'static [&'static [&'static str]],
}

/// Two independent branches, each a parameter reading a topic of its own: the teardown has a
/// level of parameters and, behind it, a level of topics — the shape a client watching two
/// branches come down together reads.
fn independent_branches() -> String {
    r#"{"Resources":{
        "TopicA":{"Type":"AWS::SNS::Topic",
          "Properties":{"TopicName":"concluded-branches-a"}},
        "TopicB":{"Type":"AWS::SNS::Topic",
          "Properties":{"TopicName":"concluded-branches-b"}},
        "ParamA":{"Type":"AWS::SSM::Parameter","Properties":{
          "Name":"/concluded-branches/a","Type":"String","Value":{"Ref":"TopicA"}}},
        "ParamB":{"Type":"AWS::SSM::Parameter","Properties":{
          "Name":"/concluded-branches/b","Type":"String","Value":{"Ref":"TopicB"}}}}}"#
        .to_string()
}

/// A diamond: one topic, a parameter on each side of it, and a policy joining both sides.
fn diamond() -> String {
    format!(
        r#"{{"Resources":{{
            "Root":{{"Type":"AWS::SNS::Topic",
              "Properties":{{"TopicName":"concluded-diamond-root"}}}},
            "ParamA":{{"Type":"AWS::SSM::Parameter","Properties":{{
              "Name":"/concluded-diamond/a","Type":"String","Value":{{"Ref":"Root"}}}}}},
            "ParamB":{{"Type":"AWS::SSM::Parameter","Properties":{{
              "Name":"/concluded-diamond/b","Type":"String","Value":{{"Ref":"Root"}}}}}},
            "Join":{{"Type":"AWS::SNS::TopicPolicy",
              "DependsOn":["ParamA","ParamB"],"Properties":{{
              "Topics":[{{"Ref":"Root"}}],
              "PolicyDocument":{TOPIC_POLICY_DOCUMENT}}}}}}}}}"#
    )
}

/// A level of `count` resources of a type no owning service of this emulator holds, declared
/// independently of one another: the widest level a row asks for.
fn one_wide_level(count: usize) -> String {
    let declarations: Vec<String> = (0..count)
        .map(|index| format!(r#""Handle{index}":{{"Type":"AWS::CloudFormation::WaitConditionHandle"}}"#))
        .collect();
    format!(r#"{{"Resources":{{{}}}}}"#, declarations.join(","))
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "two resources on one level, of a type an owning service really holds",
            stack: "concluded-pair",
            template: r#"{"Resources":{
                "TopicA":{"Type":"AWS::SNS::Topic",
                  "Properties":{"TopicName":"concluded-pair-a"}},
                "TopicB":{"Type":"AWS::SNS::Topic",
                  "Properties":{"TopicName":"concluded-pair-b"}}}}"#
                .to_string(),
            edges: &[],
            concurrent: &[&["TopicA", "TopicB"]],
        },
        Row {
            case: "two independent branches, each a parameter behind a topic",
            stack: "concluded-branches",
            template: independent_branches(),
            edges: &[("TopicA", "ParamA"), ("TopicB", "ParamB")],
            concurrent: &[&["ParamA", "ParamB"], &["TopicA", "TopicB"]],
        },
        Row {
            case: "a diamond: two parameters on one topic, joined by a policy",
            stack: "concluded-diamond",
            template: diamond(),
            edges: &[
                ("Root", "ParamA"),
                ("Root", "ParamB"),
                ("ParamA", "Join"),
                ("ParamB", "Join"),
                ("Root", "Join"),
            ],
            concurrent: &[&["ParamA", "ParamB"]],
        },
        Row {
            case: "five resources on one level, of a type nothing provisions",
            stack: "concluded-five",
            template: one_wide_level(5),
            edges: &[],
            concurrent: &[&["Handle0", "Handle1", "Handle2", "Handle3", "Handle4"]],
        },
    ]
}

/// The log of `stack_id`, looked for again until the stack's own terminal deletion record is
/// in it or [`SETTLE_DEADLINE`] passes — the CONDITION a client waiting for a teardown waits
/// for.
///
/// The first look is taken with no wait at all, which is what makes this the reading the rule
/// is about: a deletion is due its terminal status as soon as its resources are gone, so that
/// first read is what concludes it, while the walk's own span is still running.
async fn events_once_deleted(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    stack_id: &str,
) -> Vec<Event> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let events = events_of(router, stack_id).await;
        let concluded = events.iter().any(|event| {
            event.logical_id == stack && event.status == resource_status::DELETE_COMPLETE
        });
        if concluded {
            return events;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the teardown of {stack} to be reported complete, got \
             {events:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// Hold one reading of a torn-down stack's log to the shape of the walk that made it.
fn assert_the_walks_shape(case: &str, read: &str, row: &Row, events: &[Event]) {
    for logical_id in row
        .concurrent
        .iter()
        .flat_map(|group| group.iter())
        .chain(row.edges.iter().flat_map(|(from, to)| [from, to]))
    {
        let opened = scheduled(case, events, logical_id, resource_status::DELETE_IN_PROGRESS);
        let ended = finished(case, events, logical_id, resource_status::DELETE_COMPLETE);
        assert!(
            ended > opened,
            "case {case:?} read {read}: {logical_id} must finish deleting after its deletion \
             was scheduled, got {ended} against {opened} in {events:?}"
        );
    }

    // Resources the walk acted on TOGETHER: their records carry one instant, so their
    // deletions overlap however early the log is read.
    for group in row.concurrent {
        let last_scheduled = group
            .iter()
            .map(|logical_id| {
                scheduled(case, events, logical_id, resource_status::DELETE_IN_PROGRESS)
            })
            .max()
            .unwrap_or_default();
        let first_finished = group
            .iter()
            .map(|logical_id| finished(case, events, logical_id, resource_status::DELETE_COMPLETE))
            .min()
            .unwrap_or_default();
        assert!(
            first_finished > last_scheduled,
            "case {case:?} read {read}: {group:?} have no dependency between them, so their \
             deletions must overlap, got the first finishing at {first_finished} and the last \
             scheduled at {last_scheduled} in {events:?}"
        );
    }

    // ...and a level's records still come after the records of the level it waited for: the
    // walk runs against the dependency relation.
    for (dependency, dependent) in row.edges {
        let dependent_ended = finished(case, events, dependent, resource_status::DELETE_COMPLETE);
        let dependency_opened =
            scheduled(case, events, dependency, resource_status::DELETE_IN_PROGRESS);
        assert!(
            dependent_ended <= dependency_opened,
            "case {case:?} read {read}: {dependent} depends on {dependency}, so its \
             DELETE_COMPLETE must come at or before {dependency}'s DELETE_IN_PROGRESS, got \
             {dependent_ended} against {dependency_opened} in {events:?}"
        );
    }
}

#[tokio::test]
async fn a_teardown_read_the_moment_it_answers_still_reports_the_shape_of_its_walk() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let (code, created) = create_stack(&router, row.stack, &row.template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to succeed, got {code} {created}"
        );
        let stack_id = xml_text(&created, "StackId").unwrap_or_else(|| {
            panic!("case {case:?}: expected CreateStack to answer a StackId, got {created}")
        });
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled, CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {settled:?}"
        );

        let (code, deleted) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected DeleteStack to succeed, got {code} {deleted}"
        );
        // The log as the client that asked for the teardown reads it: the first look is taken
        // with no wait, so it is the one that concludes the deletion.
        let straight_away = events_once_deleted(&router, case, row.stack, &stack_id).await;
        assert_the_walks_shape(case, "the moment the teardown answered", &row, &straight_away);

        // ...and the same log read again: a record already in the log keeps the instant it
        // was recorded at, so the two readings report one walk.
        let read_again = events_of(&router, &stack_id).await;
        assert_the_walks_shape(case, "a later read of the same log", &row, &read_again);
        let reported = |events: &[Event]| -> Vec<(String, String, String)> {
            events
                .iter()
                .map(|event| {
                    (
                        event.logical_id.clone(),
                        event.status.clone(),
                        event.timestamp.clone(),
                    )
                })
                .collect()
        };
        assert_eq!(
            reported(&read_again),
            reported(&straight_away),
            "case {case:?}: the log a client has already read is never restamped"
        );
    }
}

/// The other way a walk outlives its operation: a create held at a WAIT CONDITION nothing
/// signals, with a resource declared BEHIND that gate. The wait's own `Timeout` ends the
/// operation, and the walk never reached the resource behind the gate at all — so BOTH records
/// that resource owes fall due at the conclusion, which is the case a record's place inside its
/// own transition has to survive.
const GATED_TEMPLATE: &str = r#"{"Resources":{
    "Alpha":{"Type":"AWS::SSM::Parameter","Properties":{
      "Name":"/concluded-gated/alpha","Type":"String","Value":"a"}},
    "Beta":{"Type":"AWS::SSM::Parameter","Properties":{
      "Name":"/concluded-gated/beta","Type":"String","Value":"b"}},
    "Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"},
    "Wait":{"Type":"AWS::CloudFormation::WaitCondition","DependsOn":["Alpha","Beta"],
      "Properties":{"Handle":{"Ref":"Handle"},"Timeout":"1","Count":"1"}},
    "Behind":{"Type":"AWS::SSM::Parameter","DependsOn":"Wait","Properties":{
      "Name":"/concluded-gated/behind","Type":"String","Value":"c"}}}}"#;

/// The `StackStatus` a create whose wait ran out comes to rest in, its rollback through
/// (`com.amazonaws.cloudformation#StackStatus`).
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The statuses one phase of a resource's life is reported under: the record that OPENS the
/// transition, and the records that END it either way.
const CREATE_PHASE: (&str, &[&str]) = (
    resource_status::CREATE_IN_PROGRESS,
    &[
        resource_status::CREATE_COMPLETE,
        resource_status::CREATE_FAILED,
    ],
);
/// See [`CREATE_PHASE`]: the same reading for the removal half, which the rollback records.
const DELETE_PHASE: (&str, &[&str]) = (
    resource_status::DELETE_IN_PROGRESS,
    &[
        resource_status::DELETE_COMPLETE,
        resource_status::DELETE_FAILED,
        resource_status::DELETE_SKIPPED,
    ],
);

/// The instants one phase of `logical_id` was LAST reported still open at and the instant it
/// ENDED at, or `None` where the log reports no record of that phase for it at all.
///
/// The last in-progress record rather than the first, because a transition makes more than one
/// of them — the record that opens it, and the one that says the owning service was asked — and
/// EVERY one of them reports the transition as still open, so none may be stamped after the
/// record that ends it.
fn phase(
    case: &str,
    events: &[Event],
    logical_id: &str,
    (in_progress, terminals): (&str, &[&str]),
) -> Option<(i128, i128)> {
    let opened = last_instant(case, events, logical_id, in_progress);
    let ended = terminals
        .iter()
        .filter_map(|terminal| instant(case, events, logical_id, terminal))
        .min();
    match (opened, ended) {
        (Some(opened), Some(ended)) => Some((opened, ended)),
        _ => None,
    }
}

/// Poll `stack` until it reports `expected`, the status the case needs it to come to rest in.
async fn rests_in(router: &MultiServiceRouter, case: &str, stack: &str, expected: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = describe_stack(router, stack).await;
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if reported == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack} to come to rest {expected}, got {code} with \
             {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// RULE, the half a GATE makes observable: an operation that concludes while a gate of its walk
/// is still unreleased records every record that walk owed at that conclusion — and each
/// resource's own records keep their order there, so no resource is reported as having FINISHED
/// a transition before the record that OPENED it.
#[tokio::test]
async fn records_flushed_while_a_gate_is_unreleased_keep_each_resources_own_order() {
    const CASE: &str = "a create held at a wait condition nothing signals, with a resource \
                        declared behind the gate";
    const STACK: &str = "concluded-gated";
    let router = router();
    let (code, created) = create_stack(&router, STACK, GATED_TEMPLATE, &[]).await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: expected CreateStack to succeed, got {code} {created}"
    );
    // The wait's own `Timeout` is what ends the operation; the CONDITION polled for is the
    // status it comes to rest in once its rollback is through.
    rests_in(&router, CASE, STACK, ROLLBACK_COMPLETE).await;

    let events = events_of(&router, STACK).await;
    // Every resource the walk recorded anything for — including the one behind the gate, which
    // it never reached — reports every record of a phase that says the transition is still open
    // at or before the record that ends it.
    let mut phases = 0;
    for logical_id in ["Alpha", "Beta", "Handle", "Wait", "Behind"] {
        for (named, reading) in [("create", CREATE_PHASE), ("delete", DELETE_PHASE)] {
            let Some((open_through, ended)) = phase(CASE, &events, logical_id, reading) else {
                continue;
            };
            phases += 1;
            assert!(
                open_through <= ended,
                "case {CASE:?}: {logical_id}'s {named} was reported as ending at {ended}, \
                 before a record at {open_through} that still reported it in progress, in \
                 {events:?}"
            );
        }
    }
    // ...and the log really did report the pairs the assertion is about, so a stream that
    // reported none of them cannot pass.
    assert!(
        phases >= 6,
        "case {CASE:?}: expected the log to report both phases of the resources the create \
         made and the one behind the gate, got {phases} pair(s) in {events:?}"
    );
}
