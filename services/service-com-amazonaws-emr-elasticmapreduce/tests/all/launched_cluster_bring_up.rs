// SPDX-License-Identifier: CC0-1.0

//! How a launched cluster comes up, and what a client that polls it then sees, end to end
//! over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the
//! same bytes an SDK client sends. Nothing reaches into the service's state struct: every
//! state below is read back through `DescribeCluster`, `ListClusters`, `ListSteps` or
//! `DescribeStep`.
//!
//! THE RULE: a cluster `RunJobFlow` accepted LEAVES `STARTING` on its own — it provisions,
//! bootstraps, and then reports which of the two states being up means: `RUNNING` while its
//! queue still holds a step to run, `WAITING` when it holds none and the launch asked it to
//! stay up — with `ClusterStatus.Timeline` recording the instant it became ready, and
//! `ListClusters(ClusterStates=[...])` naming it under exactly the state it reports and
//! under no other. No call of the caller's is what moves it: the whole progression is owed
//! to the clock from the launch, so a client that only polls `DescribeCluster` converges.
//!
//! The rows span what the rule generalises over: whether the launch carries a step at all
//! (which is what decides WHICH state being up it settles in), how its capacity was asked
//! for (an explicit `InstanceGroups` list, and a uniform instance count), and the release
//! the launch names.
//!
//! Nothing here waits a fixed time and nothing asserts on a clock: every phase is a stored
//! due instant, so each wait LOOKS AGAIN until the condition holds or a generous deadline
//! passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{assert_minted_id, at, Emr, INSTANCE_PROFILE, SERVICE_ROLE};

/// How long a wait keeps looking before it gives up, and how often it looks. Generous, and
/// only here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(180);
const POLL: Duration = Duration::from_millis(50);

/// The states a cluster that is no longer coming up reports
/// (`com.amazonaws.emr#ClusterState` less the two phases of coming up): what a client
/// waiting for a usable cluster watches for.
const SETTLED: [&str; 5] = [
    "RUNNING",
    "WAITING",
    "TERMINATING",
    "TERMINATED",
    "TERMINATED_WITH_ERRORS",
];

/// The two phases of coming up, in the order a cluster passes through them.
const COMING_UP: [&str; 2] = ["STARTING", "BOOTSTRAPPING"];

/// The state a cluster reports while a step of its queue is running, and the one it reports
/// with nothing left to run.
const RUNNING: &str = "RUNNING";
const WAITING: &str = "WAITING";

/// The states a step never leaves (`com.amazonaws.emr#StepState`).
const TERMINAL_STEP: [&str; 4] = ["COMPLETED", "CANCELLED", "FAILED", "INTERRUPTED"];

/// How many times the cancel case submits a fresh step when the step it was watching
/// finished its own work before the cancel reached it. A step's execution span is the
/// service's, not this case's, so a loaded host can lose that race; a cluster resting with
/// an empty queue runs the next step submitted to it at once, so the case simply looks
/// again. CHOSEN: more than one, so one lost race does not fail the case.
const CANCEL_ATTEMPTS: usize = 6;

/// How the launch asks for its capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Capacity {
    /// An explicit `InstanceGroups` list, as the recorded launch spells it.
    Groups,
    /// A uniform instance count and primary instance type.
    Uniform,
}

/// One row: the launch's shape, and the state the rule says its cluster settles in.
struct Row {
    case: &'static str,
    release_label: &'static str,
    capacity: Capacity,
    /// Whether the launch carries a step for the cluster to run once it is up.
    carries_a_step: bool,
    settles_in: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "instance groups, one step to run",
            release_label: "emr-7.10.0",
            capacity: Capacity::Groups,
            carries_a_step: true,
            settles_in: RUNNING,
        },
        Row {
            case: "instance groups, no steps at all",
            release_label: "emr-7.10.0",
            capacity: Capacity::Groups,
            carries_a_step: false,
            settles_in: WAITING,
        },
        Row {
            case: "a uniform instance count, one step to run",
            release_label: "emr-6.15.0",
            capacity: Capacity::Uniform,
            carries_a_step: true,
            settles_in: RUNNING,
        },
        Row {
            case: "a uniform instance count, no steps at all",
            release_label: "emr-6.15.0",
            capacity: Capacity::Uniform,
            carries_a_step: false,
            settles_in: WAITING,
        },
    ]
}

/// The step a row's launch carries: a command line that WAITS, which is the work a client
/// watches a cluster run.
fn holding_step(name: &str) -> Value {
    json!({
        "Name": name,
        "ActionOnFailure": "CONTINUE",
        "HadoopJarStep": { "Jar": "command-runner.jar", "Args": ["bash", "-c", "sleep 1500"] },
    })
}

/// The `RunJobFlow` request one row launches with: a cluster that stays up when it has no
/// steps left, in a subnet of the caller's, with the policy, tags and visibility a launch
/// carries.
fn launch_request(row: &Row) -> Value {
    let mut instances = json!({
        "Ec2SubnetId": "subnet-0a1b2c3d4e5f60718",
        "KeepJobFlowAliveWhenNoSteps": true,
        "TerminationProtected": false,
    });
    match row.capacity {
        Capacity::Groups => {
            instances["InstanceGroups"] = json!([{
                "Name": "primary",
                "InstanceRole": "MASTER",
                "InstanceType": "m5.xlarge",
                "InstanceCount": 1,
                "Market": "ON_DEMAND",
            }]);
        }
        Capacity::Uniform => {
            instances["InstanceCount"] = json!(1);
            instances["MasterInstanceType"] = json!("m5.xlarge");
        }
    }
    let mut request = json!({
        "Name": row.case,
        "ReleaseLabel": row.release_label,
        "Applications": [{ "Name": "Hadoop" }],
        "ServiceRole": SERVICE_ROLE,
        "JobFlowRole": INSTANCE_PROFILE,
        "VisibleToAllUsers": true,
        "AutoTerminationPolicy": { "IdleTimeout": 900 },
        "Tags": [{ "Key": "suite", "Value": "bring-up" }],
        "Instances": instances,
    });
    if row.carries_a_step {
        request["Steps"] = json!([holding_step(row.case)]);
    }
    request
}

/// The cluster `cluster_id` as `DescribeCluster` reports it now.
async fn cluster(emr: &Emr, cluster_id: &str) -> Value {
    emr.describe_cluster(cluster_id).await
}

/// The state `cluster_id` reports now.
async fn state(emr: &Emr, cluster_id: &str) -> String {
    at(&cluster(emr, cluster_id).await, &["Status", "State"])
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Watch `cluster_id` until it reports a state it is no longer coming up through, and answer
/// the distinct states seen on the way, in order.
async fn watch_until_settled(emr: &Emr, case: &str, cluster_id: &str) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let state = state(emr, cluster_id).await;
        if seen.last() != Some(&state) {
            seen.push(state.clone());
        }
        if SETTLED.contains(&state.as_str()) {
            return seen;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the cluster never left the phases of coming up, got states {seen:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// The ids `ListClusters` names for the states `wanted`.
async fn listed_under(emr: &Emr, wanted: &[&str]) -> Vec<String> {
    let listed = emr
        .ok("ListClusters", json!({ "ClusterStates": wanted }))
        .await;
    at(&listed, &["Clusters"])
        .as_array()
        .map(|clusters| {
            clusters
                .iter()
                .filter_map(|cluster| cluster.get("Id")?.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Assert the `ListClusters` partition around `cluster_id` while it reports `reported`: the
/// listing of that state names it, and the listing of the OTHER state a cluster that is up
/// can report does not.
///
/// The cluster's state is read on both sides of the two listings, and the assertion is made
/// only for a window it did not move in — a cluster whose queue moved between the two calls
/// is legitimately in neither answer, so this looks again instead of asserting.
async fn assert_partitioned_under(emr: &Emr, case: &str, cluster_id: &str, reported: &str) {
    let other = if reported == RUNNING { WAITING } else { RUNNING };
    let deadline = Instant::now() + DEADLINE;
    loop {
        let before = state(emr, cluster_id).await;
        let under = listed_under(emr, &[reported]).await;
        let under_other = listed_under(emr, &[other]).await;
        let after = state(emr, cluster_id).await;
        if before == reported && after == reported {
            assert!(
                under.iter().any(|id| id == cluster_id),
                "case {case:?}: a cluster reporting {reported} is named by \
                 ListClusters(ClusterStates=[{reported}]), got {under:?}"
            );
            assert!(
                !under_other.iter().any(|id| id == cluster_id),
                "case {case:?}: a cluster reporting {reported} is not named by \
                 ListClusters(ClusterStates=[{other}]), got {under_other:?}"
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a window in which the cluster reported {reported}, got \
             {before:?} then {after:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Watch `cluster_id` until it reports `wanted`.
async fn await_state(emr: &Emr, case: &str, cluster_id: &str, wanted: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let state = state(emr, cluster_id).await;
        if state == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the cluster never reported {wanted}, last {state:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// The state the step `step_id` reports now.
async fn step_state(emr: &Emr, cluster_id: &str, step_id: &str) -> String {
    let described = emr
        .ok(
            "DescribeStep",
            json!({ "ClusterId": cluster_id, "StepId": step_id }),
        )
        .await;
    at(&described, &["Step", "Status", "State"])
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Watch the step `step_id` until it reports a state other than `PENDING`, and answer it.
async fn await_step_past_pending(emr: &Emr, case: &str, cluster_id: &str, step_id: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let state = step_state(emr, cluster_id, step_id).await;
        if state != "PENDING" {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the step never left PENDING"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Watch the step `step_id` until it reports a state it never leaves, and answer it.
async fn await_step_settled(emr: &Emr, case: &str, cluster_id: &str, step_id: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let state = step_state(emr, cluster_id, step_id).await;
        if TERMINAL_STEP.contains(&state.as_str()) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the step never settled, last {state:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// THE RULE over the whole table: every launched cluster leaves `STARTING`, passes through
/// the phases of coming up in order, and settles in the state its queue says — reporting the
/// instant it became ready, its own ARN, and being named by `ListClusters` under that state
/// and no other.
#[tokio::test]
async fn a_launched_cluster_leaves_starting_and_settles_where_its_queue_says() {
    let emr = Emr::new();
    let rows = rows();

    // Every row's cluster is launched FIRST, so the phases the clock owes them run together
    // rather than one row's waiting standing in front of the next row's launch. Each is read
    // ONCE straight after its own launch, which is the state a client acting immediately
    // sees; the waits below then watch them all through the rest of the progression.
    let mut launched: Vec<String> = Vec::new();
    for row in &rows {
        let cluster_id = emr.run_job_flow(launch_request(row)).await;
        let first = state(&emr, &cluster_id).await;
        assert_eq!(
            first,
            COMING_UP[0],
            "case {:?}: a cluster a launch accepted is first reported {}, got {first:?}",
            row.case,
            COMING_UP[0]
        );
        launched.push(cluster_id);
    }

    for (row, cluster_id) in rows.iter().zip(&launched) {
        let case = row.case;
        assert_minted_id(case, "j-", cluster_id);
        let seen = watch_until_settled(&emr, case, cluster_id).await;

        // The progression: the first state a client reads is the first phase of coming up,
        // and every state after it is further along the one order a cluster comes up in —
        // the phases, then the state it settles in.
        let progression: Vec<&str> = COMING_UP
            .iter()
            .copied()
            .chain([row.settles_in])
            .collect();
        let mut at_phase = 0;
        for state in &seen {
            let found = progression
                .iter()
                .position(|phase| phase == state)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: a cluster coming up to {} reports only {progression:?}, \
                         got states {seen:?}",
                        row.settles_in
                    )
                });
            assert!(
                found >= at_phase,
                "case {case:?}: the states a cluster reports only move forward, got {seen:?}"
            );
            at_phase = found;
        }
        assert_eq!(
            seen.last().map(String::as_str),
            Some(row.settles_in),
            "case {case:?}: a cluster {} settles in {}, got {seen:?}",
            if row.carries_a_step {
                "with a step to run"
            } else {
                "with no step to run"
            },
            row.settles_in
        );

        // What the settled cluster reports about itself: its own ARN, and the timeline of
        // the phases it came up through.
        let settled = cluster(&emr, cluster_id).await;
        let arn = at(&settled, &["ClusterArn"]).as_str().unwrap_or_default();
        assert!(
            arn.starts_with("arn:aws") && arn.ends_with(&format!(":cluster/{cluster_id}")),
            "case {case:?}: the cluster reports its own ARN, got {arn:?}"
        );
        assert!(
            arn.contains(":elasticmapreduce:"),
            "case {case:?}: the ARN names this service, got {arn:?}"
        );
        let created = at(&settled, &["Status", "Timeline", "CreationDateTime"]).as_f64();
        let ready = at(&settled, &["Status", "Timeline", "ReadyDateTime"]).as_f64();
        let created = created.unwrap_or_else(|| {
            panic!("case {case:?}: a cluster reports when it was created, got {settled}")
        });
        let ready = ready.unwrap_or_else(|| {
            panic!("case {case:?}: a cluster that came up reports when it was ready, got {settled}")
        });
        assert!(
            ready >= created,
            "case {case:?}: the cluster was ready at or after it was created, got {ready} \
             against {created}"
        );

        assert_partitioned_under(&emr, case, cluster_id, row.settles_in).await;
    }

    // The step each launch carried is the cluster's own: it is named back under a minted id
    // and, while it is still to run, its cluster is the one reporting RUNNING.
    for (row, cluster_id) in rows.iter().zip(&launched).filter(|(row, _)| row.carries_a_step) {
        let case = row.case;
        let listed = emr.list_steps(json!({ "ClusterId": cluster_id })).await;
        let steps = at(&listed, &["Steps"]).as_array().cloned().unwrap_or_default();
        assert_eq!(
            steps.len(),
            1,
            "case {case:?}: the launch's one step is the cluster's queue, got {listed}"
        );
        let step_id = steps[0]["Id"].as_str().unwrap_or_default();
        assert_minted_id(case, "s-", step_id);
        assert!(
            step_id.len() >= "s-".len() + 8,
            "case {case:?}: a minted step id carries at least eight characters after its \
             prefix, got {step_id:?}"
        );
        assert_eq!(
            steps[0]["Name"].as_str(),
            Some(case),
            "case {case:?}: the step is named as it was submitted, got {listed}"
        );
    }
}

/// THE RULE's running half, read through the step itself: a cluster that is up with a step
/// still to run reports `RUNNING` while that step does, the cancel of a step that is running
/// is ACKNOWLEDGED, the step then settles `CANCELLED`, and the cluster goes back to resting
/// and is listed under the state it then reports.
#[tokio::test]
async fn a_cluster_rests_again_once_the_step_it_was_running_is_cancelled() {
    let case = "a cancelled holding step";
    let emr = Emr::new();
    let cluster_id = emr
        .run_job_flow(launch_request(&Row {
            case,
            release_label: "emr-7.10.0",
            capacity: Capacity::Groups,
            carries_a_step: false,
            settles_in: WAITING,
        }))
        .await;
    await_state(&emr, case, &cluster_id, WAITING).await;

    let mut acknowledged: Option<(String, String)> = None;
    let mut outcomes: Vec<Value> = Vec::new();
    for _ in 0..CANCEL_ATTEMPTS {
        // A cluster resting with an empty queue runs the next step submitted to it at once,
        // so the step is running from the moment it is accepted.
        let added = emr
            .ok(
                "AddJobFlowSteps",
                json!({ "JobFlowId": &cluster_id, "Steps": [holding_step(case)] }),
            )
            .await;
        let step_id = added["StepIds"][0]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: AddJobFlowSteps answers a StepId, got {added}"))
            .to_string();
        let started = await_step_past_pending(&emr, case, &cluster_id, &step_id).await;
        if TERMINAL_STEP.contains(&started.as_str()) {
            // The step did its own work before this case could read it running: nothing to
            // cancel, so look again with a fresh one.
            outcomes.push(json!({ "step": started }));
            continue;
        }
        assert_eq!(
            started, RUNNING,
            "case {case:?}: a step whose turn has come is running, got {started:?}"
        );

        // The CLUSTER is read before its step, so a step found outstanding here was
        // outstanding when the cluster was read: a step's state only moves toward a terminal
        // one, never back.
        let while_running = state(&emr, &cluster_id).await;
        let still = step_state(&emr, &cluster_id, &step_id).await;
        if !TERMINAL_STEP.contains(&still.as_str()) {
            assert_eq!(
                while_running, RUNNING,
                "case {case:?}: a cluster with a step still to run reports {RUNNING}, got \
                 {while_running:?} with the step {still:?}"
            );
        }

        let answered = emr
            .ok(
                "CancelSteps",
                json!({
                    "ClusterId": &cluster_id,
                    "StepIds": [&step_id],
                    "StepCancellationOption": "TERMINATE_PROCESS",
                }),
            )
            .await;
        let info = at(&answered, &["CancelStepsInfoList"])[0].clone();
        assert_eq!(
            info["StepId"].as_str(),
            Some(step_id.as_str()),
            "case {case:?}: the cancel answers for the step it was asked about, got {answered}"
        );
        outcomes.push(info.clone());
        match info["Status"].as_str() {
            Some("SUBMITTED") => {
                acknowledged = Some((step_id, started));
                break;
            }
            // The step finished its own work before the cancel reached it, which is the
            // reason this answer carries: look again with a fresh step.
            _ => continue,
        }
    }

    let (step_id, _) = acknowledged.unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected one cancel of a running step to be acknowledged, got \
             {outcomes:?}"
        )
    });

    // A cancel the service accepted settles the step as cancelled, and the cluster that was
    // running it rests again — which is the state it is then listed under.
    let settled = await_step_settled(&emr, case, &cluster_id, &step_id).await;
    assert_eq!(
        settled, "CANCELLED",
        "case {case:?}: a step whose cancel was acknowledged settles CANCELLED, got {settled:?}"
    );
    await_state(&emr, case, &cluster_id, WAITING).await;
    assert_partitioned_under(&emr, case, &cluster_id, WAITING).await;
}
