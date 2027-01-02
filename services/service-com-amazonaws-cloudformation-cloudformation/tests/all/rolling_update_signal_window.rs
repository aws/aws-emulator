// SPDX-License-Identifier: CC0-1.0

//! The SIGNAL WINDOW of the batched replacement an `UpdatePolicy`'s `AutoScalingRollingUpdate`
//! asks an update for: how long a batch that waits on resource signals is held, and what the
//! share `MinSuccessfulInstancesPercent` asks for is judged against once it is over.
//!
//! RULE: **a batch that waits on resource signals is held until every replacement it brought up
//! has signalled or the policy's `PauseTime` has run out, and only then is it judged against
//! `MinSuccessfulInstancesPercent` — the share of the replacements that must have signalled,
//! rounded up — coming through when the signalled share meets it and failing the update when it
//! does not.** "If you enable the `WaitOnResourceSignals` property,
//! `PauseTime` is the amount of time that CloudFormation should wait for the Auto Scaling group
//! to receive the required number of signals", and "if the `PauseTime` is exceeded before the
//! Auto Scaling group receives the required number of signals, the update fails": a replacement
//! that has not reported yet still may, so the span the template asked for is spent before a
//! batch one of whose instances is still to be heard from is called through.
//!
//! Why a client cares: the point of a signal-gated rollout is that the deployment's own result
//! reflects what the replacements reported. An update that goes terminal while a replacement has
//! never signalled tells a client its fleet is deployed before the window it asked for has
//! passed — so a rollout whose instances are still booting, or never will, reads exactly like one
//! that succeeded.
//!
//! The rows drive the model of the gate over a clock this suite advances itself — nothing here
//! sleeps — and span what the rule generalises over: how many replacements a batch brings up, how
//! many of them signal, the share the policy requires, how many batches the replacement takes and
//! how long the policy gives each of them.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_cloudformation_cloudformation::state::rolling_update::{
    BatchStep, GroupReport, RecordedSignals, RollingUpdate, RollingUpdatePolicy,
};

/// The type the policy governs, and the lifecycle state a serving instance of one is reported in
/// ("`InService` — the instance is running and in service", `Instance$LifecycleState`).
const GROUP_TYPE: &str = "AWS::AutoScaling::AutoScalingGroup";
const IN_SERVICE: &str = "InService";

/// How often the simulated client LOOKS at the group: the interval the simulation advances its
/// own clock by while the replacement holds. Nothing here waits for it.
const LOOK: Duration = Duration::from_millis(250);

/// A ceiling on the looks one row may take, so a model that neither came through nor failed fails
/// the case instead of running for ever.
const MAX_LOOKS: usize = 20_000;

/// One row: a group whose instances the policy replaces under a signal-gated batch.
struct Row {
    case: &'static str,
    /// How many instances the group holds, which is also the `DesiredCapacity` it was declared
    /// with, and how many of them one batch takes.
    instances: usize,
    max_batch_size: usize,
    /// How many of each batch's replacements signal success, batch by batch; the rest never
    /// report, and a batch past the end of the list has none of its own signalled.
    signals_by_batch: &'static [usize],
    /// `MinSuccessfulInstancesPercent` and `PauseTime`, as the policy states them.
    min_successful_instances_percent: u64,
    pause_time: Duration,
    /// Whether the replacement is expected to come through, and whether the batch is expected to
    /// be held for the whole `PauseTime` before the verdict.
    through: bool,
    holds_the_window: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "every replacement of the batch signals",
            instances: 2,
            max_batch_size: 2,
            signals_by_batch: &[2],
            min_successful_instances_percent: 100,
            pause_time: Duration::from_secs(120),
            through: true,
            holds_the_window: false,
        },
        Row {
            case: "the required share signals while one replacement never reports",
            instances: 2,
            max_batch_size: 2,
            signals_by_batch: &[1],
            min_successful_instances_percent: 50,
            pause_time: Duration::from_secs(120),
            through: true,
            holds_the_window: true,
        },
        Row {
            case: "no replacement signals at all",
            instances: 2,
            max_batch_size: 2,
            signals_by_batch: &[0],
            min_successful_instances_percent: 50,
            pause_time: Duration::from_secs(30),
            through: false,
            holds_the_window: true,
        },
        Row {
            case: "three of four signal, where half of them suffice",
            instances: 4,
            max_batch_size: 4,
            signals_by_batch: &[3],
            min_successful_instances_percent: 50,
            pause_time: Duration::from_secs(60),
            through: true,
            holds_the_window: true,
        },
        Row {
            case: "two of four signal, where three quarters are required",
            instances: 4,
            max_batch_size: 4,
            signals_by_batch: &[2],
            min_successful_instances_percent: 75,
            pause_time: Duration::from_secs(30),
            through: false,
            holds_the_window: true,
        },
        Row {
            case: "a group of one whose single replacement signals",
            instances: 1,
            max_batch_size: 1,
            signals_by_batch: &[1],
            min_successful_instances_percent: 100,
            pause_time: Duration::from_secs(120),
            through: true,
            holds_the_window: false,
        },
        Row {
            // The member's own worked example: "if you update five instances with a minimum
            // successful percentage of 50, three instances must signal success" — so two of five
            // is short of it.
            case: "two of five signal, where the member's own example asks for three",
            instances: 5,
            max_batch_size: 5,
            signals_by_batch: &[2],
            min_successful_instances_percent: 50,
            pause_time: Duration::from_secs(30),
            through: false,
            holds_the_window: true,
        },
        Row {
            case: "three of five signal, which is the example's own share",
            instances: 5,
            max_batch_size: 5,
            signals_by_batch: &[3],
            min_successful_instances_percent: 50,
            pause_time: Duration::from_secs(60),
            through: true,
            holds_the_window: true,
        },
        Row {
            case: "two batches of one, each replacement signalling",
            instances: 2,
            max_batch_size: 1,
            signals_by_batch: &[1, 1],
            min_successful_instances_percent: 100,
            pause_time: Duration::from_secs(120),
            through: true,
            holds_the_window: false,
        },
        Row {
            // The batch that is held is the one whose OWN replacement has not reported: the first
            // came through on the signal it received, and the second is held for the window its
            // replacement never reports in — and then failed, since a share of one instance is
            // that one instance.
            case: "two batches of one, the second batch's replacement never reporting",
            instances: 2,
            max_batch_size: 1,
            signals_by_batch: &[1, 0],
            min_successful_instances_percent: 50,
            pause_time: Duration::from_secs(60),
            through: false,
            holds_the_window: true,
        },
        Row {
            // Two batches of TWO, each meeting its own declared share: the second batch is
            // through on the signal ITS replacement sent, never charged for the replacement of
            // the first batch that never reported.
            case: "two batches of two, one replacement of each signalling where half suffice",
            instances: 4,
            max_batch_size: 2,
            signals_by_batch: &[1, 1],
            min_successful_instances_percent: 50,
            pause_time: Duration::from_secs(60),
            through: true,
            holds_the_window: true,
        },
        Row {
            // ...and the same replacement under a share that asks for every instance FAILS,
            // rather than being let through on the signal the first batch received.
            case: "two batches of one, the second reporting none where every one is required",
            instances: 2,
            max_batch_size: 1,
            signals_by_batch: &[1, 0],
            min_successful_instances_percent: 100,
            pause_time: Duration::from_secs(30),
            through: false,
            holds_the_window: true,
        },
    ]
}

/// The group the simulation holds, as the owning service would report it.
struct Group {
    in_service: Vec<String>,
    desired_capacity: usize,
    max_size: usize,
    launched: usize,
}

impl Group {
    /// Converge on the capacity the group is configured for: it launches replacements until it
    /// holds that many — `signalling` of the ones this convergence launches report success, as
    /// their boot configuration asks, and the rest never report — or terminates what it holds
    /// above it.
    fn converge(&mut self, signals: &mut RecordedSignals, signalling: usize) {
        let mut signalled = 0;
        while self.in_service.len() < self.desired_capacity {
            self.launched += 1;
            let instance_id = format!("i-after-{}", self.launched);
            if signalled < signalling {
                signals.succeeded.insert(instance_id.clone());
                signalled += 1;
            }
            self.in_service.push(instance_id);
        }
        while self.in_service.len() > self.desired_capacity {
            self.in_service.pop();
        }
    }

    /// What a `DescribeAutoScalingGroups` answer about the group says.
    fn report(&self) -> GroupReport {
        GroupReport {
            desired_capacity: self.desired_capacity,
            max_size: self.max_size,
            instances: self
                .in_service
                .iter()
                .map(|instance_id| (instance_id.clone(), IN_SERVICE.to_string()))
                .collect(),
        }
    }
}

/// What one row's replacement came to, and how long it took on the simulation's own clock.
struct Observed {
    through: bool,
    failure: Option<String>,
    elapsed: Duration,
}

/// Carry one row's replacement through, step by step, over a clock this function advances itself:
/// the step is the model's ([`RollingUpdate::next_step`]) and what each step does to the group is
/// what the owning service does with it.
fn replace(row: &Row) -> Observed {
    let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600);
    let mut now = start;
    let original: Vec<String> = (0..row.instances)
        .map(|index| format!("i-before-{index}"))
        .collect();
    let mut plan = RollingUpdate {
        logical_id: "Group".to_string(),
        resource_type: GROUP_TYPE.to_string(),
        physical_resource_id: "signalled-group".to_string(),
        policy: RollingUpdatePolicy {
            max_batch_size: row.max_batch_size,
            min_instances_in_service: 0,
            min_successful_instances_percent: row.min_successful_instances_percent,
            pause_time: row.pause_time,
            wait_on_resource_signals: true,
        },
        original: original.iter().cloned().collect::<BTreeSet<String>>(),
        batch: Vec::new(),
        batch_started_at: now,
        preceding_replacements: BTreeSet::new(),
        desired: row.instances,
        started: true,
        finished: false,
    };
    let mut group = Group {
        in_service: original,
        desired_capacity: row.instances,
        max_size: row.instances * 2,
        launched: 0,
    };
    let mut signals = RecordedSignals::default();
    let mut launch_withheld = false;
    // Which batch the replacement is on, which is what says how many of the replacements it
    // brings up report ([`Row::signals_by_batch`]).
    let mut batches = 0usize;
    let signalling = |batches: usize| {
        row.signals_by_batch
            .get(batches.saturating_sub(1))
            .copied()
            .unwrap_or(0)
    };
    for _ in 0..MAX_LOOKS {
        let elapsed = now
            .duration_since(start)
            .expect("a clock this function advanced itself");
        match plan.next_step(&group.report(), &signals, launch_withheld, now) {
            // Nothing is owed at this instant: the client looks again, which is the only thing
            // that moves this simulation's clock.
            BatchStep::Hold => now += LOOK,
            BatchStep::Replace(batch) => {
                // The group's launches are held back BEFORE the batch is terminated, so its
                // instances leave service before their replacements are launched.
                launch_withheld = true;
                // What the group is serving beside the instances being replaced is what the claim
                // records as the EARLIER batches' replacements, exactly as the pass that claims a
                // batch records it from the group's own report.
                plan.preceding_replacements = group
                    .in_service
                    .iter()
                    .filter(|held| !plan.original.contains(*held))
                    .cloned()
                    .collect();
                group.in_service.retain(|held| !batch.contains(held));
                plan.batch = batch;
                plan.batch_started_at = now;
                batches += 1;
            }
            BatchStep::LaunchReplacements(capacity) => {
                launch_withheld = false;
                group.desired_capacity = capacity;
                group.converge(&mut signals, signalling(batches));
            }
            BatchStep::Grow(capacity) | BatchStep::Shrink(capacity) => {
                group.desired_capacity = capacity;
                group.converge(&mut signals, signalling(batches + 1));
            }
            BatchStep::Finished => {
                return Observed {
                    through: true,
                    failure: None,
                    elapsed,
                }
            }
            BatchStep::Failed(reason) => {
                return Observed {
                    through: false,
                    failure: Some(reason),
                    elapsed,
                }
            }
        }
    }
    panic!(
        "case {:?}: the replacement neither came through nor failed within {MAX_LOOKS} looks",
        row.case
    );
}

/// RULE: a signal-gated batch is held until every replacement has signalled or `PauseTime` has
/// run out, and the share `MinSuccessfulInstancesPercent` asks for is judged then.
#[test]
fn a_signalled_batch_is_judged_once_every_replacement_reported_or_the_pause_time_ran_out() {
    for row in rows() {
        let case = row.case;
        let observed = replace(&row);
        assert_eq!(
            observed.through, row.through,
            "case {case:?}: expected the replacement to come through={}, got through={} \
             (failure {:?})",
            row.through, observed.through, observed.failure
        );
        if row.holds_the_window {
            assert!(
                observed.elapsed >= row.pause_time,
                "case {case:?}: expected the batch to be held for the whole {:?} PauseTime of a \
                 replacement that never signalled, got {:?}",
                row.pause_time,
                observed.elapsed
            );
        } else {
            assert!(
                observed.elapsed < row.pause_time,
                "case {case:?}: expected a batch every replacement signalled to come through \
                 inside its {:?} PauseTime, got {:?}",
                row.pause_time,
                observed.elapsed
            );
        }
    }
}

/// RULE: a batch short of the required share when its window runs out fails the update, and the
/// report names how many signals were still outstanding.
#[test]
fn a_batch_short_of_the_required_share_fails_the_update_when_its_window_runs_out() {
    let row = Row {
        case: "one of four signals, where three quarters are required",
        instances: 4,
        max_batch_size: 4,
        signals_by_batch: &[1],
        min_successful_instances_percent: 75,
        pause_time: Duration::from_secs(30),
        through: false,
        holds_the_window: true,
    };
    let observed = replace(&row);
    let reason = observed
        .failure
        .unwrap_or_else(|| panic!("case {:?}: expected a failure, got none", row.case));
    // Three of the four replacements are required and one signalled, so two are outstanding.
    assert_eq!(
        reason, "Failed to receive 2 resource signal(s) within the specified duration",
        "case {:?}: expected the count of outstanding signals, got {reason:?}",
        row.case
    );
}
