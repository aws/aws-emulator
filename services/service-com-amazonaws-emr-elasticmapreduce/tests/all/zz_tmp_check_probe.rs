// SPDX-License-Identifier: CC0-1.0

//! What polling a cluster does to it: nothing, end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the
//! same bytes an SDK client sends.
//!
//! THE RULE: `DescribeCluster` REPORTS a cluster — it materialises the phases of coming up
//! the clock has already made due and nothing else — so how often a client reads a cluster
//! changes neither the states it passes through nor the state it settles in, and a settled
//! cluster answers the same report to every read after it. A client that polls hard and a
//! client that waits and reads once therefore see the same cluster, which is what makes a
//! poll a safe way to wait for one.
//!
//! The rows span what the rule generalises over: how hard the cluster is read while it comes
//! up (read back to back without pausing, and read once per look) and whether the launch
//! carried a step for it to run.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{at, Emr, INSTANCE_PROFILE, SERVICE_ROLE};

/// How long a wait keeps looking before it gives up. Generous, and only here so a failure is
/// a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(180);

/// How often the row that paces itself looks.
const POLL: Duration = Duration::from_millis(50);

/// The states a cluster reports once it is no longer coming up.
const SETTLED: [&str; 5] = [
    "RUNNING",
    "WAITING",
    "TERMINATING",
    "TERMINATED",
    "TERMINATED_WITH_ERRORS",
];

/// The phases of coming up, in the order they are passed through.
const COMING_UP: [&str; 2] = ["STARTING", "BOOTSTRAPPING"];

/// How many times a settled cluster is re-read to show that reading it moves nothing.
/// CHOSEN: more than one, so an unchanged report is a repeated answer.
const SETTLED_REREADS: usize = 5;

/// One row: how hard it reads the cluster while it comes up, and what its launch carries.
struct Row {
    case: &'static str,
    /// Whether the row pauses between looks.
    paced: bool,
    carries_a_step: bool,
    settles_in: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "read back to back, with a step to run",
            paced: false,
            carries_a_step: true,
            settles_in: "RUNNING",
        },
        Row {
            case: "read back to back, with no steps",
            paced: false,
            carries_a_step: false,
            settles_in: "WAITING",
        },
        Row {
            case: "read once per look, with no steps",
            paced: true,
            carries_a_step: false,
            settles_in: "WAITING",
        },
    ]
}

/// A kept-alive launch, with the step the row asks for.
fn launch_request(row: &Row) -> Value {
    let mut request = json!({
        "Name": row.case,
        "ReleaseLabel": "emr-7.10.0",
        "Applications": [{ "Name": "Hadoop" }],
        "ServiceRole": SERVICE_ROLE,
        "JobFlowRole": INSTANCE_PROFILE,
        "Instances": {
            "InstanceCount": 1,
            "MasterInstanceType": "m5.xlarge",
            "KeepJobFlowAliveWhenNoSteps": true,
        },
    });
    if row.carries_a_step {
        request["Steps"] = json!([{
            "Name": row.case,
            "ActionOnFailure": "CONTINUE",
            "HadoopJarStep": { "Jar": "command-runner.jar", "Args": ["bash", "-c", "sleep 1500"] },
        }]);
    }
    request
}

/// THE RULE over the whole table: however hard a cluster is read while it comes up, it
/// passes through the phases of coming up and settles where its queue says, and every read
/// after it has settled answers the same report.
#[tokio::test]
async fn reading_a_cluster_while_it_comes_up_moves_nothing_about_it() {
    let emr = Emr::new();
    let rows = rows();

    for row in &rows {
        let case = row.case;
        let cluster_id = emr.run_job_flow(launch_request(row)).await;
        let deadline = Instant::now() + DEADLINE;
        let mut seen: Vec<String> = Vec::new();
        let settled = loop {
            let state = at(&emr.describe_cluster(&cluster_id).await, &["Status", "State"])
                .as_str()
                .unwrap_or_default()
                .to_string();
            if seen.last() != Some(&state) {
                seen.push(state.clone());
            }
            if SETTLED.contains(&state.as_str()) {
                break state;
            }
            assert!(
                COMING_UP.contains(&state.as_str()),
                "case {case:?}: a cluster coming up reports only {COMING_UP:?}, got states \
                 {seen:?}"
            );
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the cluster never left the phases of coming up, got states \
                 {seen:?}"
            );
            if row.paced {
                tokio::time::sleep(POLL).await;
            }
        };
        assert_eq!(
            settled, row.settles_in,
            "case {case:?}: expected the cluster to settle in {}, got states {seen:?}",
            row.settles_in
        );

        // Reading a cluster that has settled answers the same cluster every time: the report
        // is of the state it holds, not a step along a progression the read advances.
        let first = emr.describe_cluster(&cluster_id).await;
        for round in 0..SETTLED_REREADS {
            let again = emr.describe_cluster(&cluster_id).await;
            assert_eq!(
                at(&again, &["Status", "State"]),
                at(&first, &["Status", "State"]),
                "case {case:?}: re-read {round} of a settled cluster answers the state it \
                 holds, got {again}"
            );
            assert_eq!(
                at(&again, &["Status", "Timeline", "ReadyDateTime"]),
                at(&first, &["Status", "Timeline", "ReadyDateTime"]),
                "case {case:?}: re-read {round} reports the instant the cluster became ready, \
                 got {again}"
            );
        }
    }
}
