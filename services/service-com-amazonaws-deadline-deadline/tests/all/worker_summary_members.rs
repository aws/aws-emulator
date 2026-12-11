// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the members an answer that reports a worker states beside the
//! worker's ids and status: its own ARN, the log destination it has been assigned, and
//! `updatedBy`.
//!
//! The rules under test:
//!
//! * every answer that reports a worker — its registration, the read of the one worker and
//!   its fleet's listing — names the worker's own Amazon Resource Name: the fixed
//!   `arn:aws:deadline:` prefix and the `farm/`, `fleet/` and `worker/` segments, with the
//!   Region the call was signed for, the account this emulator presents and the three ids
//!   the worker's own path names — and that ARN ADDRESSES the worker: the tagging plane
//!   resolves it to that worker and to no other;
//! * `log` is the destination the service assigns a worker when its own agent starts, so a
//!   summary names it for a worker that has started and for no other — a worker that has
//!   since stopped keeps it, because it is still the worker that was given it;
//! * `updatedBy` is STATED on every summary: the principal of the last update, or an
//!   explicit null for a worker nothing has updated, so a client can tell "never updated"
//!   from "not returned".
//!
//! The rows span the report sequences a worker's agent can make (none at all, a start, a
//! start and a stop, a stop and a start again), the host properties a registration can
//! carry, several workers of one fleet and workers of different fleets and farms, and the
//! Regions a call can be signed for.
//!
//! The harness (`Emulator`) and the fleet, worker and tagging helpers are the ones the
//! other suites drive the service with, so every call goes through routing,
//! deserialization, constraint validation, the handler and serialization, exactly as the
//! router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{caller, string_at, Emulator, DEFAULT_ACCESS_KEY_ID};
use crate::resource_tags::{list_tags, tag_resource};
use crate::worker::{
    create_fleet_with_max, create_worker, create_worker_path, expected_worker_arn,
    expected_worker_arn_in, expected_worker_log, get_worker_path, worker_capabilities,
    SIGNED_REGION,
};

/// Register a worker under `fleet_id` carrying `body` and return its id.
async fn register(emulator: &Emulator, farm_id: &str, fleet_id: &str, body: Value) -> String {
    let (status, created) = create_worker(emulator, farm_id, fleet_id, body, None).await;
    assert_eq!(
        status, 200,
        "CreateWorker: expected 200, got {status} with {created}"
    );
    string_at(&created, "workerId")
}

/// Report `status` for one worker through `UpdateWorker`, the way its own agent reports
/// itself. A start report carries the capabilities `UpdateWorker` requires of one.
async fn report_status(
    emulator: &Emulator,
    farm_id: &str,
    fleet_id: &str,
    worker_id: &str,
    status: &str,
) {
    let (code, answer) = emulator
        .call(
            "PATCH",
            &get_worker_path(farm_id, fleet_id, worker_id),
            Some(json!({"status": status, "capabilities": worker_capabilities()})),
            None,
        )
        .await;
    assert_eq!(
        code, 200,
        "UpdateWorker {worker_id} to {status}: expected 200, got {code} with {answer}"
    );
}

/// The summaries `ListWorkers` reports for `fleet_id`, failing the test if the read did not
/// succeed.
async fn summaries(emulator: &Emulator, case: &str, farm_id: &str, fleet_id: &str) -> Vec<Value> {
    let (status, body) = emulator.get(&create_worker_path(farm_id, fleet_id)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListWorkers to answer 200, got {status} with {body}"
    );
    body["workers"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a workers list in {body}"))
        .clone()
}

/// The summary of `worker_id` among `listed`.
fn summary_of<'a>(case: &str, listed: &'a [Value], worker_id: &str) -> &'a Value {
    listed
        .iter()
        .find(|item| string_at(item, "workerId") == worker_id)
        .unwrap_or_else(|| panic!("case {case:?}: expected {worker_id} among {listed:?}"))
}

/// `ListWorkers` for `fleet_id`, signed for `region` rather than for the harness's own.
///
/// The ONE thing that differs from [`Emulator::call`] is the credential scope's Region and
/// the host it is sent to, which is what the ARNs in the answer are stamped with.
async fn list_workers_signed_for(
    emulator: &Emulator,
    region: &str,
    farm_id: &str,
    fleet_id: &str,
) -> (u16, Value) {
    let path = create_worker_path(farm_id, fleet_id);
    let request = ::http::Request::builder()
        .method("GET")
        .uri(format!("https://deadline.{region}.amazonaws.com{path}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={DEFAULT_ACCESS_KEY_ID}/20231012/{region}/deadline/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .header("host", format!("deadline.{region}.amazonaws.com"))
        .body(::bytes::Bytes::new())
        .expect("valid request");
    emulator.send(request).await
}

#[tokio::test]
async fn every_answer_that_reports_a_worker_names_its_arn() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("worker arns").await;
    let fleet_id = create_fleet_with_max(&emulator, &farm_id, "named", 8).await;

    // The rows differ along what the registration carried — nothing, a host, a host and
    // tags, and a retried create carrying a `clientToken`, which answers with the worker the
    // first call registered and so has to name that worker's ARN.
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        ("a bare registration", json!({}), None),
        (
            "a registration carrying a host",
            json!({"hostProperties": {"hostName": "render-51"}}),
            None,
        ),
        (
            "a registration carrying a host and tags",
            json!({
                "hostProperties": {"ipAddresses": {"ipV4Addresses": ["10.0.0.51"]}},
                "tags": {"team": "lighting"},
            }),
            None,
        ),
        (
            "a create retried under the same client token",
            json!({}),
            Some("6f1b0f3e-0f7b-4f1a-9f2a-0a1b2c3d4e5f"),
        ),
    ];

    for (case, request, client_token) in &cases {
        let (status, created) =
            create_worker(&emulator, &farm_id, &fleet_id, request.clone(), *client_token).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateWorker to answer 200, got {status} with {created}"
        );
        let worker_id = string_at(&created, "workerId");
        let want = expected_worker_arn(&farm_id, &fleet_id, &worker_id);
        assert_eq!(
            created.get("arn").and_then(Value::as_str),
            Some(want.as_str()),
            "case {case:?}: expected the registration to name the worker's ARN, got {created}"
        );

        // A retry under the same token answers with the worker the first call registered, so
        // it names that worker's ARN rather than a second one.
        if client_token.is_some() {
            let (status, again) =
                create_worker(&emulator, &farm_id, &fleet_id, request.clone(), *client_token)
                    .await;
            assert_eq!(
                (status, again.get("arn").and_then(Value::as_str)),
                (200, Some(want.as_str())),
                "case {case:?}: expected the retry to name the first worker's ARN, got {again}"
            );
        }

        let (status, read) = emulator
            .get(&get_worker_path(&farm_id, &fleet_id, &worker_id))
            .await;
        assert_eq!(
            (status, read.get("arn").and_then(Value::as_str)),
            (200, Some(want.as_str())),
            "case {case:?}: expected the read of the one worker to name the same ARN, got {read}"
        );

        let listed = summaries(&emulator, case, &farm_id, &fleet_id).await;
        let item = summary_of(case, &listed, &worker_id);
        assert_eq!(
            item.get("arn").and_then(Value::as_str),
            Some(want.as_str()),
            "case {case:?}: expected the fleet's listing to name the same ARN, got {item}"
        );
    }
}

#[tokio::test]
async fn a_worker_summary_states_its_arn_its_log_destination_and_updated_by() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("worker summaries").await;
    let fleet_id = create_fleet_with_max(&emulator, &farm_id, "summarised", 8).await;

    // The rows differ along what the registration said about the host and along the reports
    // the worker's own agent then made: none at all, a start, a start and the stop reports
    // after it, and a worker that stopped and started again — which is where the rule that
    // the destination STAYS once assigned is read.
    let cases: Vec<(&str, Value, &[&str])> = vec![
        ("registered and never reported on", json!({}), &[]),
        (
            "started",
            json!({"hostProperties": {"hostName": "render-41"}}),
            &["STARTED"],
        ),
        (
            "started and winding down",
            json!({"hostProperties": {"ipAddresses": {"ipV4Addresses": ["10.0.0.41"]}}}),
            &["STARTED", "STOPPING"],
        ),
        (
            "started, stopped for good",
            json!({"hostProperties": {"hostName": "render-42"}}),
            &["STARTED", "STOPPING", "STOPPED"],
        ),
        (
            "stopped and started again",
            json!({}),
            &["STARTED", "STOPPING", "STOPPED", "STARTED"],
        ),
    ];

    let mut registered: Vec<(&str, String, bool)> = Vec::new();
    for (case, request, reports) in &cases {
        let worker_id = register(&emulator, &farm_id, &fleet_id, request.clone()).await;
        for status in *reports {
            report_status(&emulator, &farm_id, &fleet_id, &worker_id, status).await;
        }
        registered.push((case, worker_id, reports.contains(&"STARTED")));
    }

    let listed = summaries(&emulator, "every summary", &farm_id, &fleet_id).await;
    assert_eq!(
        listed.len(),
        registered.len(),
        "expected one summary per registered worker, got {listed:?}"
    );

    for (case, worker_id, started) in &registered {
        let item = summary_of(case, &listed, worker_id);
        assert_eq!(
            item.get("arn").and_then(Value::as_str),
            Some(expected_worker_arn(&farm_id, &fleet_id, worker_id).as_str()),
            "case {case:?}: expected the worker's own ARN on the summary, got {item}"
        );
        assert_eq!(
            item.get("log"),
            started
                .then(|| expected_worker_log(&farm_id, &fleet_id, worker_id))
                .as_ref(),
            "case {case:?}: expected the log destination only once the worker's agent has \
             started, got {item}"
        );
        // Every report is made by this harness's own credential, so a worker a report moved
        // names that principal and one nothing reported on states the explicit null.
        let expected_updated_by = if *started {
            json!(caller())
        } else {
            Value::Null
        };
        assert_eq!(
            item.get("updatedBy"),
            Some(&expected_updated_by),
            "case {case:?}: expected updatedBy stated as {expected_updated_by}, got {item}"
        );
        // The read of the one worker names the destination whatever the worker has done, so
        // a client that has only ever listed a started worker and one that read it directly
        // are told the same place.
        let (status, read) = emulator
            .get(&get_worker_path(&farm_id, &fleet_id, worker_id))
            .await;
        assert_eq!(
            (status, read.get("log")),
            (
                200,
                Some(&expected_worker_log(&farm_id, &fleet_id, worker_id))
            ),
            "case {case:?}: expected the read of the one worker to name its destination, got \
             {read}"
        );
    }

    // Listing is a read: the same answer again, ARNs and all.
    let again = summaries(&emulator, "a second listing", &farm_id, &fleet_id).await;
    assert_eq!(
        again, listed,
        "a second ListWorkers answered differently, got {again:?}"
    );
}

#[tokio::test]
async fn the_arn_a_summary_reports_addresses_that_worker() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("addressed workers").await;
    let other_farm_id = emulator.farm("other addressed workers").await;
    let fleet_id = create_fleet_with_max(&emulator, &farm_id, "addressed", 8).await;
    let sibling_fleet_id = create_fleet_with_max(&emulator, &farm_id, "sibling", 8).await;
    let other_fleet_id = create_fleet_with_max(&emulator, &other_farm_id, "elsewhere", 8).await;

    // The rows differ along where the worker hangs: two workers of one fleet, a worker of a
    // sibling fleet of the same farm, and a worker of another farm's fleet.
    let places: Vec<(&str, &String, &String)> = vec![
        ("the first worker of its fleet", &farm_id, &fleet_id),
        ("a second worker of the same fleet", &farm_id, &fleet_id),
        (
            "a worker of a sibling fleet",
            &farm_id,
            &sibling_fleet_id,
        ),
        (
            "a worker of another farm's fleet",
            &other_farm_id,
            &other_fleet_id,
        ),
    ];

    let mut addressed: Vec<(&str, String, String, String)> = Vec::new();
    for (case, farm, fleet) in &places {
        let worker_id = register(&emulator, farm, fleet, json!({})).await;
        let listed = summaries(&emulator, case, farm, fleet).await;
        let item = summary_of(case, &listed, &worker_id);
        let arn = string_at(item, "arn");
        assert_eq!(
            arn,
            expected_worker_arn(farm, fleet, &worker_id),
            "case {case:?}: expected the ARN of the worker's own place in the hierarchy, got \
             {item}"
        );
        addressed.push((case, (*farm).clone(), worker_id, arn));
    }
    let arns: Vec<&String> = addressed.iter().map(|(_, _, _, arn)| arn).collect();
    let mut distinct = arns.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        arns.len(),
        "expected one ARN per worker, got {arns:?}"
    );

    // The ARN the listing reported is the ARN of that worker: the tagging plane, which
    // resolves a `resourceArn` to a stored resource, reaches the worker through it — and
    // reaches no other worker, so what was written is read back on exactly one of them.
    for (case, _, _, arn) in &addressed {
        let (status, answer) = tag_resource(
            &emulator,
            arn,
            json!({"tags": {"tagged-through": *case}}),
        )
        .await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected TagResource through the summary's ARN to answer its \
             modelled 204, got {status} with {answer}"
        );
    }
    for (case, _, _, arn) in &addressed {
        let (status, body) = list_tags(&emulator, arn).await;
        assert_eq!(
            (status, body.get("tags")),
            (200, Some(&json!({"tagged-through": *case}))),
            "case {case:?}: expected the ARN to resolve to the worker it was reported for, got \
             {status} with {body}"
        );
    }
}

#[tokio::test]
async fn the_arn_a_summary_reports_names_the_region_the_call_was_signed_for() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("regional workers").await;
    let fleet_id = create_fleet_with_max(&emulator, &farm_id, "regional", 8).await;
    let worker_id = register(&emulator, &farm_id, &fleet_id, json!({})).await;

    // The rows are Regions of this partition: the one the harness signs for and two others,
    // read through the same store, because the Region an answer stamps comes from the call
    // that asked.
    for region in [SIGNED_REGION, "eu-west-2", "ap-southeast-2"] {
        let (status, body) = list_workers_signed_for(&emulator, region, &farm_id, &fleet_id).await;
        assert_eq!(
            status, 200,
            "case {region:?}: expected ListWorkers to answer 200, got {status} with {body}"
        );
        let listed = body["workers"]
            .as_array()
            .unwrap_or_else(|| panic!("case {region:?}: expected a workers list in {body}"))
            .clone();
        let item = summary_of(region, &listed, &worker_id);
        assert_eq!(
            item.get("arn").and_then(Value::as_str),
            Some(expected_worker_arn_in(region, &farm_id, &fleet_id, &worker_id).as_str()),
            "case {region:?}: expected the ARN to name the Region the call was signed for, got \
             {item}"
        );
    }
}
