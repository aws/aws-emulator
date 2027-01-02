// SPDX-License-Identifier: CC0-1.0

//! How long ONE batch of an `UpdatePolicy`'s `AutoScalingRollingUpdate` is held, as the number of
//! batches the replacement takes grows.
//!
//! RULE: **a batched replacement holds EACH of its batches below the group's capacity for a whole
//! look of the client that hold exists for — not a share of one look divided among the batches —
//! so a client polling `DescribeAutoScalingGroups` on its own cadence lands inside every batch's
//! dip, and a replacement of several batches therefore takes about one hold per batch.** What the
//! policy promises is stated PER BATCH: "the minimum number of instances that must be in service
//! within the Auto Scaling group while CloudFormation updates old instances" is a floor under the
//! dip each batch makes, and a client holds a deploy to it by reading the group over and over
//! while the stack reports the update in flight. A dip shorter than one of those reads is sampled
//! straight past — the client looks before the batch's instances leave service and again after
//! their replacements are serving — so a hold cut to a fraction of a look by the number of batches
//! leaves the floor modelled but unobservable, however correct the model is.
//!
//! Why a client cares: `AutoScalingRollingUpdate` is declared to assert that a deploy is
//! capacity-preserving — at most `MaxBatchSize` instances out of service at a time, never below
//! `MinInstancesInService`, and a batch that fails to signal stopping the update. A client checking
//! that samples the group while the update runs and holds the deploy to the smallest in-service
//! count it saw. Against a replacement whose per-batch dips are briefer than its own polling
//! interval it observes nothing at all, so a template whose batching is wrong is indistinguishable
//! from a correct one.
//!
//! The first suite drives the MODEL of the hold over rows spanning what the rule generalises over:
//! how many instances the group holds, how many of them one batch takes (one, several, and more
//! than the group has) and so how many batches the replacement takes — one, a few, the most the
//! shared budget holds in full, and far more than that. It asserts no span of the host's clock:
//! the hold is read off the model. The second drives the whole flow end to end over the wire for
//! the three-batch shape, with a client looking at the group on a cadence of its own while the
//! stack reports the update in flight, and counts the LOOKS that found each batch's dip.
//!
//! What this suite does NOT re-pin is what `rolling_update_pacing.rs` beside it holds the emulator
//! to: that the batches share one bounded budget, that the whole replacement spends at most that
//! budget, and the create/paced-update/failed-signal legs of the flow. Its rows are about the
//! BUDGET; these are about the hold ONE batch gets out of it as the batch count grows, which is
//! the half a budget divided among the batches used to decide.

use std::collections::BTreeSet;
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::rolling_update::{
    RollingUpdate, RollingUpdatePolicy, BATCH_REPLACEMENT, MIN_BATCH_REPLACEMENT,
    PACED_REPLACEMENT_WINDOW, WATCHER_LOOK_INTERVAL,
};

// The readers this crate's suites already share, rather than a second copy of each: the group as
// its owning service reports it (`auto_scaling_group_reads`), the stack's own status
// (`independent_gate_ready_set`), the physical id it published and the event trail a failing
// assertion reports (`computed_instance_signal_status`), and the waiter for a leg that settles
// inside the shared deadline (`harness`).
use crate::auto_scaling_group_reads::{group_launch_template_version, in_service_now};
use crate::computed_instance_signal_status::{event_trail, physical_id};
use crate::harness::settled_stack_status;
use crate::independent_gate_ready_set::stack_status_of;
use crate::stack_lifecycle::{call, create_stack, member, router, REGION};

/// The type the policy governs: it is declared on an Auto Scaling group and on nothing else.
const GROUP_TYPE: &str = "AWS::AutoScaling::AutoScalingGroup";

// ---------------------------------------------------------------------------
// The hold one batch gets, read off the model
// ---------------------------------------------------------------------------

/// One row: a group of `instances` instances whose policy replaces `max_batch_size` of them at a
/// time, and the batches that divides the replacement into.
struct HoldRow {
    case: &'static str,
    instances: usize,
    max_batch_size: usize,
    /// How many batches the replacement takes, which is what the hold used to be divided by.
    batches: u32,
}

fn hold_rows() -> Vec<HoldRow> {
    vec![
        HoldRow {
            case: "a group of one, replaced in a single batch",
            instances: 1,
            max_batch_size: 1,
            batches: 1,
        },
        HoldRow {
            case: "a batch larger than the group, so one batch takes all of it",
            instances: 2,
            max_batch_size: 3,
            batches: 1,
        },
        HoldRow {
            case: "two instances replaced one at a time",
            instances: 2,
            max_batch_size: 1,
            batches: 2,
        },
        HoldRow {
            case: "three instances replaced one at a time",
            instances: 3,
            max_batch_size: 1,
            batches: 3,
        },
        HoldRow {
            case: "seven instances replaced three at a time",
            instances: 7,
            max_batch_size: 3,
            batches: 3,
        },
        HoldRow {
            case: "eight instances replaced two at a time",
            instances: 8,
            max_batch_size: 2,
            batches: 4,
        },
        HoldRow {
            case: "six instances replaced one at a time, the most batches the shared budget \
                   holds in full",
            instances: 6,
            max_batch_size: 1,
            batches: 6,
        },
        HoldRow {
            case: "nine instances replaced one at a time, past what the budget holds in full",
            instances: 9,
            max_batch_size: 1,
            batches: 9,
        },
        HoldRow {
            case: "a fleet of fifty replaced one at a time",
            instances: 50,
            max_batch_size: 1,
            batches: 50,
        },
    ]
}

/// The replacement one row asks for, opened over the instances the group was holding.
fn plan(row: &HoldRow) -> RollingUpdate {
    RollingUpdate {
        logical_id: "Group".to_string(),
        resource_type: GROUP_TYPE.to_string(),
        physical_resource_id: "paced-group".to_string(),
        policy: RollingUpdatePolicy {
            max_batch_size: row.max_batch_size,
            min_instances_in_service: 0,
            min_successful_instances_percent: 100,
            // The span the policy documents for a batch that waits on signals, which is what the
            // batch's own deadline is and not what this suite is about.
            pause_time: Duration::from_secs(300),
            wait_on_resource_signals: true,
        },
        original: (0..row.instances)
            .map(|index| format!("i-before-{index}"))
            .collect(),
        batch: Vec::new(),
        batch_started_at: SystemTime::UNIX_EPOCH,
        preceding_replacements: Default::default(),
        desired: row.instances,
        started: true,
        finished: false,
    }
}

/// The batch count a deploy of the shape the policy is WRITTEN for takes: a group of a handful of
/// instances replaced at the default `MaxBatchSize` of 1 — the shape the issue this suite was
/// written for reports, and the one a signal-gated rolling deploy is declared in.
///
/// A replacement of this many batches or fewer must be held in full, whatever the shared budget is
/// sized at: a budget of fewer whole holds than this would put such a deploy back on a fraction of
/// a look per batch, which is the defect.
const A_HANDFUL_OF_BATCHES: u32 = 3;

/// RULE: every batch of a replacement that takes no more batches than the shared budget holds in
/// full is held for a WHOLE look of a client watching the group, whatever the batch count — and a
/// replacement of more batches than that shares the budget out instead of growing without limit,
/// never holding a batch for less than the floor one hold has.
#[test]
fn each_batch_of_a_replacement_is_held_for_a_whole_look_of_its_watcher() {
    // The budget the batches share is stated in whole holds, so this is the batch count up to
    // which every batch gets one ([`PACED_REPLACEMENT_WINDOW`] against [`BATCH_REPLACEMENT`]).
    let batches_held_in_full = u32::try_from(
        PACED_REPLACEMENT_WINDOW.as_secs() / BATCH_REPLACEMENT.as_secs().max(1),
    )
    .expect("a budget of a readable number of holds");
    assert!(
        batches_held_in_full >= A_HANDFUL_OF_BATCHES,
        "the shared budget must hold at least the {A_HANDFUL_OF_BATCHES} batch(es) a deploy of \
         the shape the policy is written for takes, each for a whole {BATCH_REPLACEMENT:?}: \
         {PACED_REPLACEMENT_WINDOW:?} holds {batches_held_in_full}"
    );

    for row in hold_rows() {
        let case = row.case;
        let plan = plan(&row);
        let hold = plan.batch_replacement();
        let batches = row.instances.div_ceil(row.max_batch_size).max(1);
        assert_eq!(
            u32::try_from(batches).expect("a group of a readable size"),
            row.batches,
            "case {case:?}: expected {} instance(s) taken {} at a time to be replaced in {} \
             batch(es), got {batches}",
            row.instances,
            row.max_batch_size,
            row.batches
        );

        if row.batches <= batches_held_in_full {
            // The rule itself: the hold does not shrink with the batch count, so a client looking
            // every [`WATCHER_LOOK_INTERVAL`] has a look fall inside every batch's dip.
            assert_eq!(
                hold, BATCH_REPLACEMENT,
                "case {case:?}: expected each of the {} batch(es) to be held for the whole \
                 {BATCH_REPLACEMENT:?} a watcher's look is, got {hold:?}",
                row.batches
            );
        } else {
            // Past that, the budget is shared out: a batch is held for less than the whole hold,
            // and never for less than the floor one hold has.
            assert!(
                hold < BATCH_REPLACEMENT,
                "case {case:?}: expected the {} batch(es) past the {batches_held_in_full} the \
                 budget holds in full to be held for less than {BATCH_REPLACEMENT:?}, got \
                 {hold:?}",
                row.batches
            );
            assert!(
                hold >= MIN_BATCH_REPLACEMENT,
                "case {case:?}: expected no batch to be held for less than \
                 {MIN_BATCH_REPLACEMENT:?}, got {hold:?}"
            );
        }

        // ...and the whole replacement stays bounded either way: the holds it spends are the
        // budget the batches share, or the floor under one hold times the batches where there are
        // more of them than shares of it.
        let spent = hold * row.batches;
        let bound = PACED_REPLACEMENT_WINDOW.max(MIN_BATCH_REPLACEMENT * row.batches);
        assert!(
            spent <= bound,
            "case {case:?}: expected the {} batch(es) to spend at most {bound:?} on their holds, \
             got {spent:?}",
            row.batches
        );
    }
}

// ---------------------------------------------------------------------------
// The same, end to end over the wire, watched on a client's own cadence
// ---------------------------------------------------------------------------

/// The AMI the group's instances launch from, in Amazon EC2's own id form, and a published
/// instance type.
const IMAGE_ID: &str = "ami-00000000000000002";
const INSTANCE_TYPE: &str = "t3.micro";

/// The group's declared capacity, the batch size its policy states and the floor it keeps: three
/// instances replaced one at a time with one always in service, which is three batches.
const DESIRED_CAPACITY: usize = 3;
const MAX_BATCH_SIZE: usize = 1;
const MIN_INSTANCES_IN_SERVICE: usize = 1;
const BATCHES: usize = DESIRED_CAPACITY / MAX_BATCH_SIZE;

/// How often the client of this suite LOOKS at the group while the update runs.
///
/// A client that polls at least as often as a batch is held, which is what a canary or a
/// deployment gate checking the floor does: the hold is sized against a watcher's look
/// ([`WATCHER_LOOK_INTERVAL`]), so a client looking twice as often as that gets more than one look
/// inside every batch's dip. It is a POLL cadence and not a span this suite waits out — every wait
/// below looks again for the condition it is about.
const CLIENT_LOOK: Duration =
    Duration::from_millis(WATCHER_LOOK_INTERVAL.as_secs() * 1_000 / 2);

/// How many of those looks one batch must leave the client, and how many of them must find the
/// group held below the capacity it serves.
///
/// The DIPPED count is what the rule is about — a look of such a client falls inside every
/// batch's dip — and the total is the floor under it, so neither is a measure of how quickly the
/// host answered a read.
const LOOKS_PER_BATCH: usize = 1;
const DIPPED_LOOKS_PER_BATCH: usize = 1;

/// How long one leg of the flow is given to reach a terminal stack status.
///
/// Twice the budget a whole replacement's holds share, plus room for the stack's own transitions
/// and the calls each batch makes on a loaded host — so what the case holds the emulator to is the
/// BOUND the rule states with generous room inside it, and what each leg waits for is the STATUS
/// rather than the time it took.
const LEG_WINDOW: Duration = Duration::from_secs(PACED_REPLACEMENT_WINDOW.as_secs() * 2 + 30);

/// The boot configuration of the group's instances: it reports the outcome of its own bootstrap
/// with the helper script's exit code — "a non-zero exit code" is the failure of that bootstrap —
/// and carries the generation it belongs to, which is what makes one revision's configuration
/// differ from another's.
fn boot_configuration(generation: u32) -> String {
    format!(
        "#!/bin/bash\n# generation {generation}\n/opt/aws/bin/cfn-signal -e 0 --stack \
         paced-batch-hold --resource Group --region us-east-1\n"
    )
}

/// The estate the flow deploys: the launch template the group boots from, and the group whose
/// `CreationPolicy` its instances' signals release and whose `UpdatePolicy` paces an update of it.
fn estate(generation: u32) -> String {
    json!({"Resources": {
        "Launch": {
            "Type": "AWS::EC2::LaunchTemplate",
            "Properties": {"LaunchTemplateData": {
                "ImageId": IMAGE_ID,
                "InstanceType": INSTANCE_TYPE,
                "UserData": {"Fn::Base64": boot_configuration(generation)},
            }},
        },
        "Group": {
            "Type": "AWS::AutoScaling::AutoScalingGroup",
            "Properties": {
                "MinSize": "1",
                "MaxSize": "4",
                "DesiredCapacity": DESIRED_CAPACITY.to_string(),
                "AvailabilityZones": ["us-east-1a"],
                "LaunchTemplate": {
                    "LaunchTemplateId": {"Ref": "Launch"},
                    "Version": {"Fn::GetAtt": ["Launch", "LatestVersionNumber"]},
                },
            },
            "CreationPolicy": {"ResourceSignal": {
                "Count": DESIRED_CAPACITY,
                "Timeout": "PT15M",
            }},
            "UpdatePolicy": {"AutoScalingRollingUpdate": {
                "MaxBatchSize": MAX_BATCH_SIZE,
                "MinInstancesInService": MIN_INSTANCES_IN_SERVICE,
                "MinSuccessfulInstancesPercent": 100,
                "WaitOnResourceSignals": true,
            }},
        },
    }})
    .to_string()
}

/// The ids the group's owning service reports IN SERVICE in it, as a set.
async fn in_service(case: &str, router: &MultiServiceRouter, group: &str) -> BTreeSet<String> {
    in_service_now(case, router, group).await.into_iter().collect()
}

/// RULE, end to end: a client looking at the group on its own cadence while a THREE-batch
/// replacement runs gets looks of every batch — several in total per batch, at least one of them
/// finding the group held below the capacity it serves — with the dip never below the floor the
/// policy states and never above the capacity the group was declared with, and the update settles.
#[tokio::test]
async fn a_client_watching_a_three_batch_replacement_sees_every_batch_held() {
    const CASE: &str = "three instances replaced one at a time, one of them always in service";
    let stack = "paced-batch-hold";
    let router = router();

    // The create: the group's three instances signal their own bootstrap, which is what the
    // `CreationPolicy` waits for.
    let (code, body) = create_stack(&router, stack, &estate(1), &[]).await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: expected CreateStack to succeed, got {code} {body}"
    );
    let status = settled_stack_status(CASE, &router, REGION, stack).await;
    assert_eq!(
        status, "CREATE_COMPLETE",
        "case {CASE:?}: expected the signalled create to complete, got {status:?}; events {:?}",
        event_trail(&router, stack).await
    );
    let group = physical_id(&router, stack, "Group").await;
    let before = in_service(CASE, &router, &group).await;
    assert_eq!(
        before.len(),
        DESIRED_CAPACITY,
        "case {CASE:?}: expected the created group to serve {DESIRED_CAPACITY} instance(s), got \
         {before:?}"
    );
    let created_version = group_launch_template_version(CASE, &router, &group).await;

    // The update: a changed boot configuration, which is a new launch template version and so a
    // change to the group's own `LaunchTemplate` — the change the policy paces.
    let (code, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", &estate(2)),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: expected UpdateStack to be accepted, got {code} {body}"
    );

    // ...watched the way a client watching a deploy watches it: one look per cadence while the
    // stack reports the update in flight, each recording what that look found the group serving.
    let deadline = Instant::now() + LEG_WINDOW;
    let mut looks: Vec<usize> = Vec::new();
    let settled = loop {
        looks.push(in_service(CASE, &router, &group).await.len());
        let status = stack_status_of(CASE, &router, stack).await;
        if !status.ends_with("_IN_PROGRESS") {
            break status;
        }
        assert!(
            Instant::now() < deadline,
            "case {CASE:?}: expected the paced update to reach a terminal status within \
             {LEG_WINDOW:?}, got {status:?} after the looks {looks:?}; events {:?}",
            event_trail(&router, stack).await
        );
        tokio::time::sleep(CLIENT_LOOK).await;
    };
    assert_eq!(
        settled, "UPDATE_COMPLETE",
        "case {CASE:?}: expected the paced update to complete, got {settled:?} after the looks \
         {looks:?}; events {:?}",
        event_trail(&router, stack).await
    );

    // What those looks must show: the client got several per batch, and at least one per batch
    // found the group holding a batch out of service — which is the dip the policy's floor is a
    // floor under, and the thing a client checking the deploy reads.
    assert!(
        looks.len() >= LOOKS_PER_BATCH * BATCHES,
        "case {CASE:?}: expected a client looking every {CLIENT_LOOK:?} to get at least \
         {LOOKS_PER_BATCH} look(s) per batch of the {BATCHES} this replacement takes, got {} \
         ({looks:?})",
        looks.len()
    );
    let dipped = looks
        .iter()
        .filter(|serving| **serving < DESIRED_CAPACITY)
        .count();
    assert!(
        dipped >= DIPPED_LOOKS_PER_BATCH * BATCHES,
        "case {CASE:?}: expected at least {DIPPED_LOOKS_PER_BATCH} look(s) per batch of the \
         {BATCHES} this replacement takes to find the group serving fewer than the \
         {DESIRED_CAPACITY} it holds, got {dipped} of {} ({looks:?})",
        looks.len()
    );
    let floor = looks.iter().copied().min().unwrap_or_default();
    let ceiling = looks.iter().copied().max().unwrap_or_default();
    assert_eq!(
        floor,
        DESIRED_CAPACITY - MAX_BATCH_SIZE,
        "case {CASE:?}: expected the dip to be exactly the batch `MaxBatchSize` of \
         {MAX_BATCH_SIZE} allows below the {DESIRED_CAPACITY} the group serves, got {floor} \
         ({looks:?})"
    );
    assert!(
        floor >= MIN_INSTANCES_IN_SERVICE,
        "case {CASE:?}: expected the replacement to keep at least {MIN_INSTANCES_IN_SERVICE} \
         instance(s) in service, got {floor} ({looks:?})"
    );
    assert!(
        ceiling <= DESIRED_CAPACITY,
        "case {CASE:?}: this policy replaces in place, so the group must never be taken past the \
         {DESIRED_CAPACITY} instance(s) it serves, got {ceiling} ({looks:?})"
    );

    // ...and the replacement really happened: the group serves a capacity of entirely new
    // instances, launched from the version the update put in force.
    let after = in_service(CASE, &router, &group).await;
    assert_eq!(
        after.len(),
        DESIRED_CAPACITY,
        "case {CASE:?}: expected the group to be back to {DESIRED_CAPACITY} serving instance(s), \
         got {after:?}"
    );
    assert!(
        after.is_disjoint(&before),
        "case {CASE:?}: expected none of the original instances {before:?} to be left in the \
         group, which is serving {after:?}"
    );
    let updated_version = group_launch_template_version(CASE, &router, &group).await;
    assert_ne!(
        updated_version, created_version,
        "case {CASE:?}: expected the group to be pinned to a new launch template version, got \
         {updated_version:?} against the {created_version:?} it started on"
    );
}
