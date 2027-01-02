// SPDX-License-Identifier: CC0-1.0

//! The metric attributions a dataset group holds, end to end over the wire.
//!
//! RULE: `CreateMetricAttribution` persists the attribution its request describes — its dataset
//! group, the metrics it reports on and the output configuration its reports are written
//! through — so `DescribeMetricAttribution` reads back what was created and
//! `ListMetricAttributions` enumerates the attributions of the group the request names, one
//! page at a time. A metric whose expression names no available function over a column a report
//! can sum is refused with the modelled `InvalidInputException` and persists nothing.
//!
//! A dataset group holds AT MOST ONE metric attribution, so a create naming a group that
//! already holds one is refused with the modelled `ResourceAlreadyExistsException` and persists
//! nothing; `DeleteMetricAttribution` removes the attribution from state, so every later read
//! of it resolves to nothing and its group takes a new one again.
//!
//! RULE: `UpdateMetricAttribution` applies the changes its request names to the attribution it
//! names — the metrics it removes, the metrics it adds and a replacement output configuration —
//! so `ListMetricAttributionMetrics` reports the metrics the attribution now reports on and
//! `DescribeMetricAttribution` the configuration its reports are now written through. A change
//! that cannot be applied — a metric the attribution does not report on, a name it already
//! reports on, an expression no report can be computed from, a configuration the owning services
//! answer cannot be written through — is refused with the modelled exception for what the request
//! got wrong and persists nothing.
//!
//! WHICH output configurations are accepted at all is the sibling rule, driven as a table
//! against IAM, Amazon S3 and KMS in
//! `src/state/metric_attribution_output.rs`; this suite is about what a SERVED create leaves
//! behind and what the reads of it report.
//!
//! Every case drives the production `MultiServiceRouter` with the Personalize control plane
//! (awsJson1_1, `POST /` with `X-Amz-Target: AmazonPersonalize.<Operation>`), Amazon S3 and IAM
//! mounted on ONE shared engine, so what is asserted is what a signing AWS client would see —
//! routing, deserialization, constraint validation, the handlers and serialization included.
//!
//! This crate declares each suite by hand in `tests/all.rs`, a file a fix may not edit; the
//! `#[path]` on this suite's declaration in `dataset_group_lifecycle.rs` is what points it into
//! that suite's own directory.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The region every request is signed for, and every minted ARN is scoped to.
const REGION: &str = "us-east-1";

/// The bucket a metric attribution's reports are written into.
const BUCKET: &str = "personalize-attribution-reports";

/// The folder below the bucket the suite's destinations name.
const FOLDER: &str = "metrics/";

/// Every object of the bucket, which the role and the bucket policy both grant.
const ANY_OBJECT: &str = "arn:aws:s3:::personalize-attribution-reports/*";

/// Amazon S3's own write of one object, and the listing of the bucket it goes in: the two calls
/// storing a report in a destination is made of.
const WRITE_ACTION: &str = "s3:PutObject";
const LIST_ACTION: &str = "s3:ListBucket";

/// The service principal a role has to trust for Amazon Personalize to act as it.
const PERSONALIZE: &str = "personalize.amazonaws.com";

/// The one status an `awsJson1_1` service puts on a client error, whatever `@httpError` the
/// error shape declares (the rule `tests/all/client_error_status.rs` states for this service).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The terminal status of a create in this emulator.
const STATUS_ACTIVE: &str = "ACTIVE";

/// One emulator: the Personalize control plane, Amazon S3 and IAM on ONE shared engine — which
/// is what the assembled router does.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are verified by the emulator, never by a service; this suite is about
        // behaviour, so it signs with a fixed scope and verifies nothing.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_personalize_amazonpersonalize::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// The in-process transport every emulated service reaches another through, which is the
    /// seam the handler asks IAM and Amazon S3 over.
    fn callback(&self) -> EmbeddedEmulator {
        EmbeddedEmulator::from_router(self.router.clone())
    }

    /// One control-plane call (`AmazonPersonalize.<Operation>` on `POST /`).
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("personalize.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
                     /personalize/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(::bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let parsed = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&payload).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create the dataset group a metric attribution reports on, and answer its ARN.
    async fn given_dataset_group(&self, name: &str) -> String {
        let (status, body) = self.call("CreateDatasetGroup", json!({ "name": name })).await;
        assert_eq!(
            status, 200,
            "CreateDatasetGroup {name}: expected 200, got {status} {body:?}"
        );
        body["datasetGroupArn"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateDatasetGroup {name} answered no ARN: {body:?}"))
            .to_string()
    }

    /// Create [`BUCKET`] and put on it the bucket policy AWS documents for giving Amazon
    /// Personalize access to a bucket: the write of its objects and the listing of the bucket,
    /// for the service principal.
    async fn given_bucket(&self) {
        let s3 = service_common::s3_client::s3_client(&self.callback(), REGION);
        s3.create_bucket()
            .bucket(BUCKET)
            .send()
            .await
            .expect("the object store takes the bucket");
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": PERSONALIZE },
                "Action": [WRITE_ACTION, LIST_ACTION],
                "Resource": [format!("arn:aws:s3:::{BUCKET}"), ANY_OBJECT],
            }],
        })
        .to_string();
        s3.put_bucket_policy()
            .bucket(BUCKET)
            .policy(document)
            .send()
            .await
            .expect("the object store takes the bucket policy");
    }

    /// Create one IAM role trusting Amazon Personalize and allowing the write of every object of
    /// [`BUCKET`], and answer the ARN IAM persisted for it.
    async fn given_role(&self, name: &str) -> String {
        self.given_role_granting(name, ANY_OBJECT).await
    }

    /// The same, with the role's own inline policy allowing the write on `objects` alone — so a
    /// destination outside `objects` is one the role's own permissions do not cover.
    async fn given_role_granting(&self, name: &str, objects: &str) -> String {
        let iam = service_common::iam_client::iam_client_through(&self.callback(), REGION);
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": PERSONALIZE },
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        let created = iam
            .create_role()
            .role_name(name)
            .assume_role_policy_document(trust)
            .send()
            .await
            .expect("IAM takes the role");
        let grant = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": [WRITE_ACTION, LIST_ACTION],
                "Resource": [format!("arn:aws:s3:::{BUCKET}"), objects],
            }],
        })
        .to_string();
        iam.put_role_policy()
            .role_name(name)
            .policy_name("write-reports")
            .policy_document(grant)
            .send()
            .await
            .expect("IAM takes the role policy");
        created
            .role()
            .map(|role| role.arn().to_string())
            .expect("IAM answers the role it created")
    }
}

/// One metric a `CreateMetricAttribution` reports on: the model's own example expression
/// (`smithy_query(query="doc", shape="MetricAttribute", member="expression")`).
fn metrics() -> Value {
    json!([{
        "eventType": "Purchase",
        "metricName": "revenue",
        "expression": "SUM(Items.PRICE)",
    }])
}

/// The `__type` discriminator an error body carries, or `""`.
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// The `message` an error body carries, or `""`.
fn error_message(body: &Value) -> &str {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// The sentence a lookup of a metric attribution this service holds none of answers: it names
/// the kind of resource the ARN addresses, with that ARN as its one variable part.
///
/// Written out here rather than read from `crate::state`: a test that asserted the handler's
/// own helper would pass whatever that helper said.
fn not_found_message(arn: &str) -> String {
    format!("The given metric attribution does not exist: {arn}")
}

/// The sentence a create naming a dataset group that already holds a metric attribution is
/// refused with: fixed text, with the dataset group the request named as its one variable part.
fn already_exists_message(dataset_group_arn: &str) -> String {
    format!("Metric Attribution already exists for dataset group: {dataset_group_arn}")
}

/// RULE: a create that was served persists the attribution, and `DescribeMetricAttribution`
/// reports back what it was created with — its name, its dataset group, the output configuration
/// exactly as the request spelled it, and the status the clock owes it — while an ARN this
/// service holds no attribution for is answered as a missing resource.
///
/// The rows vary the form of the destination path (a folder, a folder written without the
/// delimiter, a deep folder, the bucket root), so the round trip is asserted over the forms
/// `S3DataConfig$path` admits for a place rather than over one of them.
#[tokio::test]
async fn a_created_attribution_is_read_back_as_it_was_created() {
    for (ordinal, folder) in ["metrics/", "metrics", "deep/path/under/it/", ""]
        .into_iter()
        .enumerate()
    {
        let case = format!("path {folder:?}");
        let emulator = Emulator::new();
        let group = emulator.given_dataset_group("roundtrip-group").await;
        emulator.given_bucket().await;
        let role = emulator
            .given_role(&format!("RoundTripRole{ordinal}"))
            .await;

        let name = format!("roundtrip-{ordinal}");
        let output = json!({
            "s3DataDestination": { "path": format!("s3://{BUCKET}/{folder}") },
            "roleArn": role,
        });
        let (status, body) = emulator
            .call(
                "CreateMetricAttribution",
                json!({
                    "name": name,
                    "datasetGroupArn": group,
                    "metrics": metrics(),
                    "metricsOutputConfig": output,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got {status} {body:?}"
        );
        let arn = body["metricAttributionArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected an ARN, got {body:?}"))
            .to_string();

        let (read, answered) = emulator
            .call(
                "DescribeMetricAttribution",
                json!({ "metricAttributionArn": arn }),
            )
            .await;
        assert_eq!(
            read, 200,
            "case {case:?}: expected the attribution to be read back, got {read} {answered:?}"
        );
        let reported = &answered["metricAttribution"];
        assert_eq!(
            reported["name"].as_str(),
            Some(name.as_str()),
            "case {case:?}: expected the name {name:?}, got {reported:?}"
        );
        assert_eq!(
            reported["metricAttributionArn"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected the ARN {arn:?}, got {reported:?}"
        );
        assert_eq!(
            reported["datasetGroupArn"].as_str(),
            Some(group.as_str()),
            "case {case:?}: expected the dataset group {group:?}, got {reported:?}"
        );
        assert_eq!(
            reported["metricsOutputConfig"], output,
            "case {case:?}: expected the configuration {output:?}, got {reported:?}"
        );
        // The switch saying whether the attribution's events are published to Amazon S3 is
        // reported as the boolean it is on every read, and no member of this create asks for
        // that publishing, so it reads false.
        assert_eq!(
            reported["publishEventsMetricToS3"],
            Value::Bool(false),
            "case {case:?}: expected publishEventsMetricToS3 to be reported as false, got \
             {reported:?}"
        );
        assert_eq!(
            reported["status"].as_str(),
            Some(STATUS_ACTIVE),
            "case {case:?}: expected the terminal status, got {reported:?}"
        );
        assert!(
            reported["creationDateTime"].is_number() && reported["lastUpdatedDateTime"].is_number(),
            "case {case:?}: expected both timestamps to be reported, got {reported:?}"
        );

        // An ARN this service holds no attribution for resolves to nothing, so a create that
        // was refused leaves nothing a read can find either.
        let absent = format!("{arn}-absent");
        let (missing, refusal) = emulator
            .call(
                "DescribeMetricAttribution",
                json!({ "metricAttributionArn": absent }),
            )
            .await;
        assert_eq!(
            missing, CLIENT_ERROR_STATUS,
            "case {case:?}: expected an unknown ARN to be refused, got {missing} {refusal:?}"
        );
        assert_eq!(
            error_code(&refusal),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {refusal:?}"
        );
        assert_eq!(
            error_message(&refusal),
            not_found_message(&absent),
            "case {case:?}: expected the metric-attribution not-found sentence, got {refusal:?}"
        );
    }
}

/// One row of the collision table: a second `CreateMetricAttribution` naming a dataset group
/// that already holds one, and what this row varies about that submission.
struct CollisionRow {
    case: &'static str,
    /// The name the second create asks for.
    name: String,
    /// The metrics it would report on.
    metrics: Value,
    /// The destination its reports would be written into, below the bucket.
    folder: &'static str,
}

/// RULE: a dataset group holds AT MOST ONE metric attribution, so a `CreateMetricAttribution`
/// naming a group that already holds one is refused with the modelled
/// `ResourceAlreadyExistsException` and persists nothing — the group keeps exactly the
/// attribution it had.
///
/// The rows vary what the second submission changes about itself: the name it asks for
/// (another name, and the name the attribution already there carries), the metrics it would
/// report on, and the destination its reports would go to. None of them is what the refusal
/// turns on, which is the dataset group alone — so a submission identical but for the group it
/// names is served.
#[tokio::test]
async fn a_dataset_group_holds_at_most_one_metric_attribution() {
    let emulator = Emulator::new();
    let case = "a dataset group that already holds an attribution";
    let held_group = emulator.given_dataset_group("single-attribution-group").await;
    let free_group = emulator.given_dataset_group("free-attribution-group").await;
    emulator.given_bucket().await;
    let role = emulator.given_role("SingleAttributionRole").await;

    let held_name = "the-one-attribution";
    let held = given_attribution(&emulator, held_name, &held_group, &role, case).await;

    let rows = vec![
        CollisionRow {
            case: "another name",
            name: "a-second-attribution".to_string(),
            metrics: metrics(),
            folder: FOLDER,
        },
        CollisionRow {
            case: "the name the attribution already there carries",
            name: held_name.to_string(),
            metrics: metrics(),
            folder: FOLDER,
        },
        CollisionRow {
            // `SAMPLECOUNT()` is the other function a metric expression may name
            // (`smithy_query(query="doc", shape="MetricAttribute", member="expression")`), so
            // this row reports on something else entirely.
            case: "other metrics",
            name: "a-third-attribution".to_string(),
            metrics: json!([{
                "eventType": "Click",
                "metricName": "clicks",
                "expression": "SAMPLECOUNT()",
            }]),
            folder: FOLDER,
        },
        CollisionRow {
            case: "another destination below the same bucket",
            name: "a-fourth-attribution".to_string(),
            metrics: metrics(),
            folder: "elsewhere/",
        },
    ];

    for row in &rows {
        let (status, body) = emulator
            .call(
                "CreateMetricAttribution",
                json!({
                    "name": row.name,
                    "datasetGroupArn": held_group,
                    "metrics": row.metrics,
                    "metricsOutputConfig": {
                        "s3DataDestination": { "path": format!("s3://{BUCKET}/{}", row.folder) },
                        "roleArn": role,
                    },
                }),
            )
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {:?}: expected the second create to be refused, got {status} {body:?}",
            row.case
        );
        assert_eq!(
            error_code(&body),
            "ResourceAlreadyExistsException",
            "case {:?}: expected ResourceAlreadyExistsException, got {body:?}",
            row.case
        );
        assert_eq!(
            error_message(&body),
            already_exists_message(&held_group),
            "case {:?}: expected the sentence naming the dataset group, got {body:?}",
            row.case
        );
        assert!(
            body["metricAttributionArn"].is_null(),
            "case {:?}: expected a refusal to mint no ARN, got {body:?}",
            row.case
        );

        // Nothing was persisted and nothing was overwritten: the group still holds exactly
        // the attribution it held, with the name and the destination it was created with.
        let listed = walk_listing(&emulator, Some(&held_group), None, row.case).await;
        assert_eq!(
            listed,
            vec![held.clone()],
            "case {:?}: expected the group to still hold exactly its one attribution",
            row.case
        );
        let (read, answered) = emulator
            .call(
                "DescribeMetricAttribution",
                json!({ "metricAttributionArn": held }),
            )
            .await;
        assert_eq!(
            read, 200,
            "case {:?}: expected the attribution already there to still be read back, got \
             {read} {answered:?}",
            row.case
        );
        assert_eq!(
            answered["metricAttribution"]["name"].as_str(),
            Some(held_name),
            "case {:?}: expected the attribution already there to be untouched, got \
             {answered:?}",
            row.case
        );
    }

    // The refusal is about the GROUP and nothing else: a submission is served against a group
    // that holds no attribution yet. The row re-using the held attribution's name is left out
    // and checked below — its ARN is minted from that name, so it collides on the ARN whatever
    // group it names, which is a different rule.
    for row in rows.iter().filter(|row| row.name != held_name) {
        let (status, body) = emulator
            .call(
                "CreateMetricAttribution",
                json!({
                    "name": row.name,
                    "datasetGroupArn": free_group,
                    "metrics": row.metrics,
                    "metricsOutputConfig": {
                        "s3DataDestination": { "path": format!("s3://{BUCKET}/{}", row.folder) },
                        "roleArn": role,
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the same submission to be served for a group holding none, \
             got {status} {body:?}",
            row.case
        );
        let minted = body["metricAttributionArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: expected an ARN, got {body:?}", row.case))
            .to_string();
        // That group now holds one, so a further submission for it is refused in turn.
        let (second, refusal) = emulator
            .call(
                "CreateMetricAttribution",
                json!({
                    "name": "one-more-attribution",
                    "datasetGroupArn": free_group,
                    "metrics": metrics(),
                    "metricsOutputConfig": {
                        "s3DataDestination": { "path": format!("s3://{BUCKET}/{FOLDER}") },
                        "roleArn": role,
                    },
                }),
            )
            .await;
        assert_eq!(
            second, CLIENT_ERROR_STATUS,
            "case {:?}: expected the group that now holds one to take no second, got \
             {second} {refusal:?}",
            row.case
        );
        assert_eq!(
            error_message(&refusal),
            already_exists_message(&free_group),
            "case {:?}: expected the sentence naming the dataset group, got {refusal:?}",
            row.case
        );
        // Freed again, so the next row meets a group holding none.
        let (status, body) = emulator
            .call(
                "DeleteMetricAttribution",
                json!({ "metricAttributionArn": minted }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the delete that frees the group to be served, got {status} \
             {body:?}",
            row.case
        );
    }

    // A name already in use is the OTHER already-exists rule of this operation, and it is
    // worded the way every name collision of this service is — by the ARN of the resource the
    // create collided with ([`crate::already_exists_wording`]) — so the two refusals are told
    // apart by their sentence.
    let (status, body) = emulator
        .call(
            "CreateMetricAttribution",
            json!({
                "name": held_name,
                "datasetGroupArn": free_group,
                "metrics": metrics(),
                "metricsOutputConfig": {
                    "s3DataDestination": { "path": format!("s3://{BUCKET}/{FOLDER}") },
                    "roleArn": role,
                },
            }),
        )
        .await;
    assert_eq!(
        status, CLIENT_ERROR_STATUS,
        "case \"a name already in use, in another group\": expected a refusal, got {status} \
         {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceAlreadyExistsException",
        "case \"a name already in use, in another group\": expected \
         ResourceAlreadyExistsException, got {body:?}"
    );
    assert_eq!(
        error_message(&body),
        format!("Another metric attribution with name {held_name} already exists."),
        "case \"a name already in use, in another group\": expected the name-collision \
         sentence, got {body:?}"
    );
}

/// RULE: a delete REMOVES the metric attribution from this service's state, so every later
/// read of it resolves to nothing — `DescribeMetricAttribution` answers the modelled
/// `ResourceNotFoundException`, the listing of its dataset group no longer reports it, and
/// that group takes a new attribution again.
///
/// The rows vary which attribution of a store holding several is deleted, so what the delete
/// removes is asserted against what it leaves: each of three groups holding one, deleted in
/// turn, with the reads of every survivor checked after each.
#[tokio::test]
async fn a_deleted_attribution_is_gone_from_every_read() {
    let emulator = Emulator::new();
    let case = "three dataset groups, each holding one attribution";
    emulator.given_bucket().await;
    let role = emulator.given_role("DeletedAttributionRole").await;

    let mut groups: Vec<String> = Vec::new();
    let mut held: Vec<(String, String)> = Vec::new();
    for ordinal in 0..3 {
        let group = emulator
            .given_dataset_group(&format!("deleted-group-{ordinal}"))
            .await;
        let name = format!("deleted-{ordinal}");
        let arn = given_attribution(&emulator, &name, &group, &role, case).await;
        held.push((group.clone(), arn));
        groups.push(group);
    }

    let mut surviving: Vec<String> = held.iter().map(|(_, arn)| arn.clone()).collect();
    surviving.sort();
    assert_eq!(
        walk_listing(&emulator, None, None, case).await,
        surviving,
        "case {case:?}: expected every created attribution to be listed before any delete"
    );

    for (group, arn) in &held {
        let (status, body) = emulator
            .call(
                "DeleteMetricAttribution",
                json!({ "metricAttributionArn": arn }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {arn:?}: expected the delete to be served, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "",
            "case {arn:?}: expected the delete to answer no error, got {body:?}"
        );

        // The record is gone: the read of it resolves to nothing, worded as a missing metric
        // attribution.
        let (read, refusal) = emulator
            .call(
                "DescribeMetricAttribution",
                json!({ "metricAttributionArn": arn }),
            )
            .await;
        assert_eq!(
            read, CLIENT_ERROR_STATUS,
            "case {arn:?}: expected the deleted attribution to be refused, got {read} \
             {refusal:?}"
        );
        assert_eq!(
            error_code(&refusal),
            "ResourceNotFoundException",
            "case {arn:?}: expected ResourceNotFoundException, got {refusal:?}"
        );
        assert_eq!(
            error_message(&refusal),
            not_found_message(arn),
            "case {arn:?}: expected the metric-attribution not-found sentence, got {refusal:?}"
        );

        // A second delete of the same ARN finds nothing to remove, so it is refused the same
        // way rather than reporting a delete it did not perform.
        let (again, answered) = emulator
            .call(
                "DeleteMetricAttribution",
                json!({ "metricAttributionArn": arn }),
            )
            .await;
        assert_eq!(
            again, CLIENT_ERROR_STATUS,
            "case {arn:?}: expected a second delete to be refused, got {again} {answered:?}"
        );
        assert_eq!(
            error_code(&answered),
            "ResourceNotFoundException",
            "case {arn:?}: expected ResourceNotFoundException, got {answered:?}"
        );

        // Its group's listing reports it no more, and the attributions of the other groups
        // are exactly the ones not yet deleted.
        let (listed, enumerated) = emulator
            .call(
                "ListMetricAttributions",
                json!({ "datasetGroupArn": group }),
            )
            .await;
        assert_eq!(
            listed, 200,
            "case {arn:?}: expected the listing to answer 200, got {listed} {enumerated:?}"
        );
        assert_eq!(
            enumerated["metricAttributions"].as_array().map(Vec::len),
            Some(0),
            "case {arn:?}: expected the group's listing to be empty after the delete, got \
             {enumerated:?}"
        );
        surviving.retain(|survivor| survivor != arn);
        assert_eq!(
            walk_listing(&emulator, None, None, case).await,
            surviving,
            "case {arn:?}: expected the listing to report exactly the attributions not deleted"
        );
    }

    // Each group holds none again, so each takes a new attribution — under the very name its
    // deleted one carried, since the ARN minted from that name is free again.
    for (ordinal, group) in groups.iter().enumerate() {
        let name = format!("deleted-{ordinal}");
        let recreated = given_attribution(&emulator, &name, group, &role, case).await;
        let (read, answered) = emulator
            .call(
                "DescribeMetricAttribution",
                json!({ "metricAttributionArn": recreated }),
            )
            .await;
        assert_eq!(
            read, 200,
            "case {name:?}: expected the re-created attribution to be read back, got {read} \
             {answered:?}"
        );
        assert_eq!(
            answered["metricAttribution"]["status"].as_str(),
            Some(STATUS_ACTIVE),
            "case {name:?}: expected the re-created attribution to be active, got {answered:?}"
        );
    }
}

/// The Region a copy of a held attribution's ARN is re-scoped to, so that copy addresses the
/// same name in a Region this emulator minted no attribution in.
const OTHER_REGION: &str = "eu-west-2";

/// The partition such a copy is re-scoped to: the `Arn` shape's own pattern admits any partition
/// (`smithy_query(query="operation", operation="DeleteMetricAttribution")` —
/// `^arn:([a-z\d-]+):personalize:.*:.*:.+$`), so a copy carrying another one is still a
/// well-formed ARN this store holds nothing under.
const OTHER_PARTITION: &str = "aws-cn";

/// The ARN Amazon Personalize mints for the metric attribution `name` in `region` of `partition`.
/// Written out here rather than taken from `crate::state`: a test reading the handler's own
/// helper would agree with whatever that helper said.
fn attribution_arn(partition: &str, region: &str, name: &str) -> String {
    format!(
        "arn:{partition}:personalize:{region}:{}:metric-attribution/{name}",
        super::ACCOUNT
    )
}

/// RULE: a delete removes the metric attribution this store holds UNDER THE ARN the request
/// names, so an ARN it holds no attribution under removes nothing and is refused as a missing
/// metric attribution — whatever else that ARN addresses — while every attribution it does hold
/// is left exactly as it stands.
///
/// The rows span the ways a well-formed ARN resolves to no attribution of this store: a name no
/// create ever minted, the very ARN of an attribution already deleted, the ARN of a resource of
/// another KIND that does exist, an ARN naming a kind this store holds no resource of at all, and
/// the held attribution's own name re-scoped to another Region and to another partition. The
/// held ARN itself is the row that is SERVED, so the table shows the discriminator is which ARN
/// this store holds an attribution under and not the shape of the ARN; after every refusal the
/// held attribution is read back and listed unchanged.
#[tokio::test]
async fn a_delete_removes_only_the_attribution_its_own_arn_resolves_to() {
    let emulator = Emulator::new();
    let case = "one held attribution";
    emulator.given_bucket().await;
    let role = emulator.given_role("SelectiveDeleteRole").await;
    let group = emulator.given_dataset_group("selective-delete-group").await;
    let held_name = "selective-delete";
    let held = given_attribution(&emulator, held_name, &group, &role, case).await;

    // A second group's attribution, created and deleted again: its ARN was minted by a create,
    // and resolves to nothing now.
    let spare_group = emulator.given_dataset_group("selective-delete-spare").await;
    let deleted = given_attribution(
        &emulator,
        "selective-delete-gone",
        &spare_group,
        &role,
        case,
    )
    .await;
    let (removed, answered) = emulator
        .call(
            "DeleteMetricAttribution",
            json!({ "metricAttributionArn": deleted }),
        )
        .await;
    assert_eq!(
        removed, 200,
        "case {case:?}: expected the delete of the spare attribution to be served, got {removed} \
         {answered:?}"
    );

    let unheld = [
        (
            "a name no create ever minted",
            attribution_arn("aws", REGION, "never-created"),
        ),
        ("an attribution already deleted", deleted.clone()),
        (
            "the dataset group the held attribution reports on",
            group.clone(),
        ),
        (
            "a kind this store holds no resource of",
            format!(
                "arn:aws:personalize:{REGION}:{}:event-tracker/none",
                super::ACCOUNT
            ),
        ),
        (
            "the held name in another Region",
            attribution_arn("aws", OTHER_REGION, held_name),
        ),
        (
            "the held name in another partition",
            attribution_arn(OTHER_PARTITION, REGION, held_name),
        ),
    ];

    for (row, arn) in &unheld {
        let (status, body) = emulator
            .call(
                "DeleteMetricAttribution",
                json!({ "metricAttributionArn": arn }),
            )
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {row:?}: expected the delete of {arn} to be refused, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {row:?}: expected ResourceNotFoundException for {arn}, got {body:?}"
        );
        assert_eq!(
            error_message(&body),
            not_found_message(arn),
            "case {row:?}: expected the metric-attribution not-found sentence for {arn}, got \
             {body:?}"
        );

        // The refused delete removed nothing: the attribution this store does hold reads back and
        // is still the one its group's listing reports.
        let (read, reported) = emulator
            .call(
                "DescribeMetricAttribution",
                json!({ "metricAttributionArn": held }),
            )
            .await;
        assert_eq!(
            read, 200,
            "case {row:?}: expected the held attribution to still be read back, got {read} \
             {reported:?}"
        );
        assert_eq!(
            reported["metricAttribution"]["status"].as_str(),
            Some(STATUS_ACTIVE),
            "case {row:?}: expected the held attribution to still be active, got {reported:?}"
        );
        assert_eq!(
            walk_listing(&emulator, None, None, row).await,
            vec![held.clone()],
            "case {row:?}: expected the refused delete to leave the held attribution listed"
        );
    }

    // The one ARN this store DOES hold an attribution under is served, and then resolves to
    // nothing exactly as every row above does.
    let (status, body) = emulator
        .call(
            "DeleteMetricAttribution",
            json!({ "metricAttributionArn": held }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the delete of the held attribution to be served, got {status} \
         {body:?}"
    );
    let (read, refusal) = emulator
        .call(
            "DescribeMetricAttribution",
            json!({ "metricAttributionArn": held }),
        )
        .await;
    assert_eq!(
        read, CLIENT_ERROR_STATUS,
        "case {case:?}: expected the deleted attribution to resolve to nothing, got {read} \
         {refusal:?}"
    );
    assert_eq!(
        error_message(&refusal),
        not_found_message(&held),
        "case {case:?}: expected the metric-attribution not-found sentence, got {refusal:?}"
    );
    assert!(
        walk_listing(&emulator, None, None, case).await.is_empty(),
        "case {case:?}: expected no attribution to be listed once every one is deleted"
    );
}

/// RULE: every metric's expression is judged before anything the request names is resolved, so
/// an expression no report could be computed from is refused with `InvalidInputException` and
/// persists nothing.
///
/// The rows span the ways an expression fails the rule — a function that is not one of the two
/// available, a `SUM()` of a column reserved for a record's own members, a `SUM()` of a dataset
/// type that is not summable, and a parameter given to the function that takes none — beside the
/// model's own accepted example and a column the issue did not cite.
#[tokio::test]
async fn an_expression_no_report_can_be_computed_from_is_refused() {
    let emulator = Emulator::new();
    emulator.given_bucket().await;
    let role = emulator.given_role("ExpressionRole").await;

    for (ordinal, (expression, accepted)) in [
        ("SUM(Items.PRICE)", true),
        ("SAMPLECOUNT()", true),
        ("SUM(Interactions.EVENT_VALUE)", true),
        ("AVG(Items.PRICE)", false),
        ("SUM(Interactions.TIMESTAMP)", false),
        ("SUM(Interactions.USER_ID)", false),
        ("SUM(Users.AGE)", false),
        ("SAMPLECOUNT(Items.PRICE)", false),
    ]
    .into_iter()
    .enumerate()
    {
        // A dataset group holds at most one metric attribution, so each row submits against
        // its own group: what is under test is the expression, not the group's occupancy.
        let group = emulator
            .given_dataset_group(&format!("expression-group-{ordinal}"))
            .await;
        let name = format!("expression-{ordinal}");
        let (status, body) = emulator
            .call(
                "CreateMetricAttribution",
                json!({
                    "name": name,
                    "datasetGroupArn": group,
                    "metrics": [{
                        "eventType": "Purchase",
                        "metricName": "measured",
                        "expression": expression,
                    }],
                    "metricsOutputConfig": {
                        "s3DataDestination": { "path": format!("s3://{BUCKET}/{FOLDER}") },
                        "roleArn": role,
                    },
                }),
            )
            .await;
        if accepted {
            assert_eq!(
                status, 200,
                "case {expression:?}: expected the create to be served, got {status} {body:?}"
            );
            continue;
        }
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {expression:?}: expected the create to be refused, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {expression:?}: expected InvalidInputException, got {body:?}"
        );
        assert!(
            !error_message(&body).is_empty(),
            "case {expression:?}: expected a refusal message, got {body:?}"
        );
        // Nothing is persisted by a refused create: the listing of the group reports only the
        // attributions whose creates were served.
        let (listed, enumerated) = emulator
            .call(
                "ListMetricAttributions",
                json!({ "datasetGroupArn": group }),
            )
            .await;
        assert_eq!(
            listed, 200,
            "case {expression:?}: expected the listing to answer 200, got {listed} {enumerated:?}"
        );
        assert!(
            !enumerated["metricAttributions"]
                .as_array()
                .expect("the listing answers a list")
                .iter()
                .any(|entry| entry["name"].as_str() == Some(name.as_str())),
            "case {expression:?}: expected the refused attribution to be absent, got \
             {enumerated:?}"
        );
    }
}

/// The page sizes `ListMetricAttributions` admits, as one table: no `maxResults` at all,
/// each published bound of the member's range, and a size between them.
///
/// Source: `smithy_query(query="operation", operation="ListMetricAttributions")` —
/// `maxResults` targets `MaxResults`, `@range` 1..100.
const ADMITTED_PAGE_SIZES: &[Option<usize>] = &[None, Some(1), Some(2), Some(100)];

/// The page sizes one past each published bound of that range, which no listing serves.
const REFUSED_PAGE_SIZES: &[i64] = &[0, 101];

/// The error code an input outside a modelled constraint is refused with, on the envelope's
/// `__type` (the rule `tests/all/refusal_wording/pattern_constraint_wording.rs` states).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A ceiling on how many pages one walk may take before the test calls the cursor stuck. Far
/// above the number any case of this suite needs, so it bounds a non-terminating loop and
/// nothing else.
const MAX_PAGES: usize = 64;

/// Create one metric attribution of `group` writing its reports through `role`, and answer the
/// ARN the create minted.
async fn given_attribution(
    emulator: &Emulator,
    name: &str,
    group: &str,
    role: &str,
    case: &str,
) -> String {
    given_attribution_of(emulator, name, group, role, metrics(), case).await
}

/// The same, reporting on `metrics` rather than on this suite's one example metric.
async fn given_attribution_of(
    emulator: &Emulator,
    name: &str,
    group: &str,
    role: &str,
    metrics: Value,
    case: &str,
) -> String {
    let (status, body) = emulator
        .call(
            "CreateMetricAttribution",
            json!({
                "name": name,
                "datasetGroupArn": group,
                "metrics": metrics,
                "metricsOutputConfig": {
                    "s3DataDestination": { "path": format!("s3://{BUCKET}/{FOLDER}") },
                    "roleArn": role,
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the create of {name:?} to be served, got {status} {body:?}"
    );
    body["metricAttributionArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the create of {name:?} to answer an ARN, got {body:?}")
        })
        .to_string()
}

/// Walk every page of one listing to the end, answering the ARNs it reported in the order it
/// reported them.
///
/// Each page is checked against what the request asked for — a served status, a list, and no
/// more entries than the page size — so a walk that reports the right set the wrong way still
/// fails.
async fn walk_listing(
    emulator: &Emulator,
    dataset_group_arn: Option<&str>,
    max_results: Option<usize>,
    case: &str,
) -> Vec<String> {
    let mut reported: Vec<String> = Vec::new();
    let mut next: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut request = Map::new();
        if let Some(group) = dataset_group_arn {
            request.insert("datasetGroupArn".to_string(), json!(group));
        }
        if let Some(size) = max_results {
            request.insert("maxResults".to_string(), json!(size));
        }
        if let Some(token) = next.as_deref() {
            request.insert("nextToken".to_string(), json!(token));
        }
        let (status, body) = emulator
            .call("ListMetricAttributions", Value::Object(request))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to answer 200, got {status} {body:?}"
        );
        let page = body["metricAttributions"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a list, got {body:?}"))
            .clone();
        if let Some(size) = max_results {
            assert!(
                page.len() <= size,
                "case {case:?}: expected at most {size} entries in a page, got {}",
                page.len()
            );
        }
        for entry in &page {
            assert_eq!(
                entry["status"].as_str(),
                Some(STATUS_ACTIVE),
                "case {case:?}: expected each summary to carry the status the clock owes it, got \
                 {entry:?}"
            );
            reported.push(
                entry["metricAttributionArn"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a summary ARN, got {entry:?}")
                    })
                    .to_string(),
            );
        }
        pages += 1;
        assert!(
            pages <= MAX_PAGES,
            "case {case:?}: expected the walk to terminate, got {pages} page(s)"
        );
        match body["nextToken"].as_str() {
            Some(token) => next = Some(token.to_string()),
            None => break,
        }
    }
    reported
}

/// RULE: a listing reports the metric attributions this store holds — every one of them when
/// the request names no dataset group, and only that group's when it names one — so a group
/// this account holds no attribution for is reported as an empty listing rather than refused.
///
/// The rows vary what the request narrows by: nothing at all, each of two groups that hold an
/// attribution, and a group that holds none.
#[tokio::test]
async fn a_listing_reports_every_attribution_it_is_not_narrowed_away_from() {
    let emulator = Emulator::new();
    let case = "attributions spread over three dataset groups";
    let first = emulator.given_dataset_group("narrowed-first").await;
    let second = emulator.given_dataset_group("narrowed-second").await;
    let empty = emulator.given_dataset_group("narrowed-empty").await;
    emulator.given_bucket().await;
    let role = emulator.given_role("NarrowedRole").await;

    // A dataset group holds at most one metric attribution, so a store holding several spreads
    // them over several groups.
    let of_first = vec![given_attribution(&emulator, "narrowed-first-0", &first, &role, case).await];
    let of_second =
        vec![given_attribution(&emulator, "narrowed-second-0", &second, &role, case).await];
    let mut everything: Vec<String> = of_first.iter().chain(of_second.iter()).cloned().collect();
    everything.sort();

    // Narrowed by nothing: every attribution this store holds, whichever group it reports on.
    let listed = walk_listing(&emulator, None, None, case).await;
    assert_eq!(
        listed, everything,
        "case {case:?}: expected a listing naming no group to report every attribution"
    );

    for (group, expected) in [(&first, &of_first), (&second, &of_second)] {
        let listed = walk_listing(&emulator, Some(group), None, case).await;
        assert_eq!(
            &listed, expected,
            "case {case:?}: expected the listing of {group:?} to report exactly its own \
             attributions"
        );
    }

    // A group this account holds no attribution for: this operation models no missing-resource
    // error, so the listing is served and reports nothing.
    let (status, body) = emulator
        .call(
            "ListMetricAttributions",
            json!({ "datasetGroupArn": empty }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected a group holding nothing to be served, got {status} {body:?}"
    );
    assert_eq!(
        body["metricAttributions"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: expected an empty listing for a group holding nothing, got {body:?}"
    );
    assert!(
        body["nextToken"].is_null(),
        "case {case:?}: expected no cursor beyond an empty listing, got {body:?}"
    );
}

/// RULE: a listing serves one page of at most `maxResults` attributions and a cursor that
/// resumes after its last entry, so every page size the member's range admits walks the same
/// attributions in the same order, and the last page of a walk carries no cursor; a size
/// outside that range is refused and serves no page at all, and a cursor this operation did not
/// issue is refused rather than read as "from the start".
#[tokio::test]
async fn every_page_size_the_range_admits_walks_the_same_attributions() {
    let emulator = Emulator::new();
    let case = "a store holding more attributions than the smallest page";
    emulator.given_bucket().await;
    let role = emulator.given_role("PagedRole").await;

    // A dataset group holds at most one metric attribution, so the attributions a walk pages
    // through are spread over one group each.
    let mut created = Vec::new();
    for ordinal in 0..3 {
        let group = emulator
            .given_dataset_group(&format!("paged-group-{ordinal}"))
            .await;
        created.push(
            given_attribution(&emulator, &format!("paged-{ordinal}"), &group, &role, case).await,
        );
    }
    created.sort();

    for size in ADMITTED_PAGE_SIZES {
        let walked = walk_listing(&emulator, None, *size, case).await;
        assert_eq!(
            walked, created,
            "case {case:?}: expected maxResults {size:?} to walk every attribution in ARN order"
        );
    }

    for size in REFUSED_PAGE_SIZES {
        let (status, body) = emulator
            .call("ListMetricAttributions", json!({ "maxResults": size }))
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case maxResults {size}: expected a size outside the modelled range to be refused, \
             got {status} {body:?}"
        );
        assert!(
            error_code(&body).contains(VALIDATION_EXCEPTION),
            "case maxResults {size}: expected {VALIDATION_EXCEPTION}, got {body:?}"
        );
        assert!(
            body["metricAttributions"].is_null(),
            "case maxResults {size}: expected a refusal to serve no page, got {body:?}"
        );
    }

    let (status, body) = emulator
        .call(
            "ListMetricAttributions",
            json!({ "nextToken": "not-a-token" }),
        )
        .await;
    assert_eq!(
        status, CLIENT_ERROR_STATUS,
        "case \"a cursor this operation did not issue\": expected a refusal, got {status} \
         {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidNextTokenException",
        "case \"a cursor this operation did not issue\": expected InvalidNextTokenException, \
         got {body:?}"
    );
}

// ---------------------------------------------------------------------------
// What an UPDATE applies, and what it refuses
// ---------------------------------------------------------------------------

/// One metric as the wire spells it.
fn metric(event_type: &str, metric_name: &str, expression: &str) -> Value {
    json!({
        "eventType": event_type,
        "metricName": metric_name,
        "expression": expression,
    })
}

/// One metric as a table row carries it: `[eventType, metricName, expression]`.
type Row = [&'static str; 3];

/// The metrics of `rows`, in order: what a request spells for them, and what a read of them
/// reports.
fn metrics_of(rows: &[Row]) -> Vec<Value> {
    rows.iter()
        .map(|row| metric(row[0], row[1], row[2]))
        .collect()
}

/// The metrics every attribution of this section is created with: three, spanning both
/// available functions and both summable dataset types, each named in mixed case so what the
/// reads report is the service's own spelling rather than the request's.
const CREATED: &[Row] = &[
    ["view", "viewTally", "SAMPLECOUNT()"],
    ["rate", "rateTally", "SUM(Interactions.EVENT_VALUE)"],
    ["purchase", "priceTally", "SUM(Items.PRICE)"],
];

/// The same three as the reads report them: the name and the event type upper-cased, the
/// expression exactly as the request supplied it.
const CREATED_AS_REPORTED: &[Row] = &[
    ["VIEW", "VIEWTALLY", "SAMPLECOUNT()"],
    ["RATE", "RATETALLY", "SUM(Interactions.EVENT_VALUE)"],
    ["PURCHASE", "PRICETALLY", "SUM(Items.PRICE)"],
];

/// The sentence a `SUM()` over a column reserved for a record's own members is refused with: the
/// whole sentence is fixed text, naming the fields the service names.
const RESERVED_COLUMN_MESSAGE: &str =
    "The following fields cannot be used: ITEM_ID, USER_ID, TIMESTAMP, or EVENT_TYPE";

/// The sentence a destination the permissions in force withhold the write of is refused with.
const NO_S3_ACCESS_MESSAGE: &str = "Insufficient privileges for writing data in S3. Please \
     ensure that the supplied role is configured correctly.";

/// The output configuration a request spells for `folder` of [`BUCKET`], written through `role`.
fn output_config(role: &str, folder: &str) -> Value {
    json!({
        "s3DataDestination": { "path": format!("s3://{BUCKET}/{folder}") },
        "roleArn": role,
    })
}

/// The `UpdateMetricAttribution` body a case sends: the members it names and no others, so an
/// update asking for nothing carries nothing but the ARN.
fn update_body(arn: &str, remove: &[&str], add: &[Row], output: Option<Value>) -> Value {
    let mut body = Map::new();
    body.insert("metricAttributionArn".to_string(), json!(arn));
    if !remove.is_empty() {
        body.insert("removeMetrics".to_string(), json!(remove));
    }
    if !add.is_empty() {
        body.insert(
            "addMetrics".to_string(),
            Value::Array(metrics_of(add)),
        );
    }
    if let Some(output) = output {
        body.insert("metricsOutputConfig".to_string(), output);
    }
    Value::Object(body)
}

/// Walk every page of one `ListMetricAttributionMetrics` to the end, answering the metrics it
/// reported in the order it reported them.
///
/// Each page is checked against what the request asked for — a served status, a list, and no more
/// entries than the page size — so a walk that reports the right metrics the wrong way still
/// fails.
async fn walk_metrics(
    emulator: &Emulator,
    arn: &str,
    max_results: Option<usize>,
    case: &str,
) -> Vec<Value> {
    let mut reported: Vec<Value> = Vec::new();
    let mut next: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut request = Map::new();
        request.insert("metricAttributionArn".to_string(), json!(arn));
        if let Some(size) = max_results {
            request.insert("maxResults".to_string(), json!(size));
        }
        if let Some(token) = next.as_deref() {
            request.insert("nextToken".to_string(), json!(token));
        }
        let (status, body) = emulator
            .call("ListMetricAttributionMetrics", Value::Object(request))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the metric listing to answer 200, got {status} {body:?}"
        );
        let page = body["metrics"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a list of metrics, got {body:?}"))
            .clone();
        if let Some(size) = max_results {
            assert!(
                page.len() <= size,
                "case {case:?}: expected at most {size} metrics in a page, got {}",
                page.len()
            );
        }
        reported.extend(page);
        pages += 1;
        assert!(
            pages <= MAX_PAGES,
            "case {case:?}: expected the walk to terminate, got {pages} page(s)"
        );
        match body["nextToken"].as_str() {
            Some(token) => next = Some(token.to_string()),
            None => break,
        }
    }
    reported
}

/// Assert the metric listing of `arn` reports exactly `expected`, in that order — twice over,
/// since a read must not change what the next caller sees.
async fn assert_lists_metrics(emulator: &Emulator, arn: &str, expected: &[Row], case: &str) {
    let want = metrics_of(expected);
    for read in ["the first read", "a second read"] {
        let reported = walk_metrics(emulator, arn, None, case).await;
        assert_eq!(
            reported, want,
            "case {case:?}: expected {read} to report {want:?}, got {reported:?}"
        );
    }
}

/// The output configuration `DescribeMetricAttribution` reports for `arn`, with the status it
/// reports beside it.
async fn described_output(emulator: &Emulator, arn: &str, case: &str) -> (String, Value) {
    let (status, body) = emulator
        .call(
            "DescribeMetricAttribution",
            json!({ "metricAttributionArn": arn }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the describe to answer 200, got {status} {body:?}"
    );
    (
        body["metricAttribution"]["status"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        body["metricAttribution"]["metricsOutputConfig"].clone(),
    )
}

/// One row of the applied-change table: what the update asks for, and what the reads then report.
struct AppliedUpdate {
    /// The case this row is, named in every assertion it makes.
    case: &'static str,
    /// The metric names the update removes.
    remove: &'static [&'static str],
    /// The metrics the update adds.
    add: &'static [Row],
    /// The metrics the attribution reports on once the update is applied, in order.
    expected: &'static [Row],
}

/// Every row of the applied-change table: the rows vary what the update changes — how many
/// metrics it removes, the spelling it names them by, what it adds, a removal and an addition of
/// ONE name in the same call (which is how a metric's expression is replaced), and an update that
/// asks for nothing at all.
const APPLIED_UPDATES: &[AppliedUpdate] = &[
    AppliedUpdate {
        case: "removes one of several",
        remove: &["viewTally"],
        add: &[],
        expected: &[
            ["RATE", "RATETALLY", "SUM(Interactions.EVENT_VALUE)"],
            ["PURCHASE", "PRICETALLY", "SUM(Items.PRICE)"],
        ],
    },
    AppliedUpdate {
        case: "removes several, each named in another spelling",
        remove: &["VIEWTALLY", "pricetally"],
        add: &[],
        expected: &[["RATE", "RATETALLY", "SUM(Interactions.EVENT_VALUE)"]],
    },
    AppliedUpdate {
        case: "removes every metric it reports on",
        remove: &["viewTally", "rateTally", "priceTally"],
        add: &[],
        expected: &[],
    },
    AppliedUpdate {
        case: "adds one metric after the ones already there",
        remove: &[],
        add: &[["click", "clickTally", "SAMPLECOUNT()"]],
        expected: &[
            ["VIEW", "VIEWTALLY", "SAMPLECOUNT()"],
            ["RATE", "RATETALLY", "SUM(Interactions.EVENT_VALUE)"],
            ["PURCHASE", "PRICETALLY", "SUM(Items.PRICE)"],
            ["CLICK", "CLICKTALLY", "SAMPLECOUNT()"],
        ],
    },
    AppliedUpdate {
        case: "replaces one metric's expression under its own name",
        remove: &["rateTally"],
        add: &[["rate", "rateTally", "SUM(Items.PRICE)"]],
        expected: &[
            ["VIEW", "VIEWTALLY", "SAMPLECOUNT()"],
            ["PURCHASE", "PRICETALLY", "SUM(Items.PRICE)"],
            ["RATE", "RATETALLY", "SUM(Items.PRICE)"],
        ],
    },
    AppliedUpdate {
        case: "asks for no change at all",
        remove: &[],
        add: &[],
        expected: CREATED_AS_REPORTED,
    },
];

/// RULE: an update applies every change it names to the attribution it names — the metrics it
/// removes are gone, the metrics it adds are reported after the ones that stay, and a
/// configuration it carries replaces the one the attribution was created with — so the reads of
/// the attribution report the changed resource and nothing else about it moves.
#[tokio::test]
async fn an_update_applies_every_change_it_names() {
    for (ordinal, row) in APPLIED_UPDATES.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        emulator.given_bucket().await;
        let role = emulator.given_role(&format!("UpdateRole{ordinal}")).await;
        let group = emulator
            .given_dataset_group(&format!("update-group-{ordinal}"))
            .await;
        let arn = given_attribution_of(
            &emulator,
            &format!("update-{ordinal}"),
            &group,
            &role,
            Value::Array(metrics_of(CREATED)),
            case,
        )
        .await;
        assert_lists_metrics(&emulator, &arn, CREATED_AS_REPORTED, case).await;

        let (status, answered) = emulator
            .call(
                "UpdateMetricAttribution",
                update_body(&arn, row.remove, row.add, None),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be served, got {status} {answered:?}"
        );
        assert_eq!(
            answered["metricAttributionArn"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected the update to answer the attribution it changed, got \
             {answered:?}"
        );

        assert_lists_metrics(&emulator, &arn, row.expected, case).await;
        let (reported_status, reported_output) = described_output(&emulator, &arn, case).await;
        assert_eq!(
            reported_status, STATUS_ACTIVE,
            "case {case:?}: expected the updated attribution to keep the status the clock owes \
             it, got {reported_status:?}"
        );
        assert_eq!(
            reported_output,
            output_config(&role, FOLDER),
            "case {case:?}: expected an update naming no configuration to leave the one the \
             create stored, got {reported_output:?}"
        );
    }
}

/// RULE: a configuration an update carries REPLACES the one the attribution was created with, and
/// is resolved against the services that own what it names exactly as the create's was — so a
/// destination the role's own permissions do not cover is refused and nothing about the
/// attribution changes.
#[tokio::test]
async fn an_updated_output_configuration_is_resolved_before_it_replaces_the_stored_one() {
    let case = "a destination the role's grant covers";
    let emulator = Emulator::new();
    emulator.given_bucket().await;
    // The role's own policy covers the objects under `metrics/` and nothing else, so a
    // destination below another folder is one its permissions do not reach.
    let role = emulator
        .given_role_granting(
            "NarrowUpdateRole",
            &format!("arn:aws:s3:::{BUCKET}/{FOLDER}*"),
        )
        .await;
    let group = emulator.given_dataset_group("update-output-group").await;
    let arn = given_attribution(&emulator, "update-output", &group, &role, case).await;

    // A destination the role's grant does not cover is refused, and the stored configuration is
    // the one the create left behind.
    let (status, body) = emulator
        .call(
            "UpdateMetricAttribution",
            update_body(&arn, &[], &[], Some(output_config(&role, "elsewhere/"))),
        )
        .await;
    let outside = "a destination outside the role's grant";
    assert_eq!(
        status, CLIENT_ERROR_STATUS,
        "case {outside:?}: expected the update to be refused, got {status} {body:?}"
    );
    assert_eq!(
        (error_code(&body), error_message(&body)),
        ("InvalidInputException", NO_S3_ACCESS_MESSAGE),
        "case {outside:?}: expected the S3 refusal, got {body:?}"
    );
    let (_, kept) = described_output(&emulator, &arn, outside).await;
    assert_eq!(
        kept,
        output_config(&role, FOLDER),
        "case {outside:?}: expected the refused update to change nothing, got {kept:?}"
    );

    // A destination the grant does cover replaces it, and the describe reads the replacement
    // back.
    let deeper = format!("{FOLDER}deeper/");
    let (status, body) = emulator
        .call(
            "UpdateMetricAttribution",
            update_body(&arn, &[], &[], Some(output_config(&role, &deeper))),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update to be served, got {status} {body:?}"
    );
    let (_, replaced) = described_output(&emulator, &arn, case).await;
    assert_eq!(
        replaced,
        output_config(&role, &deeper),
        "case {case:?}: expected the configuration the update carried, got {replaced:?}"
    );
}

/// One row of the refusal table: the update a case sends, and the refusal it must answer.
struct RefusedUpdate {
    /// The case this row is, named in every assertion it makes.
    case: &'static str,
    /// Whether the update names the attribution that exists, or an ARN that addresses none.
    held_attribution: bool,
    /// The metric names the update removes.
    remove: &'static [&'static str],
    /// The metrics the update adds.
    add: &'static [Row],
    /// The `__type` the refusal carries.
    code: &'static str,
    /// The sentence the refusal carries, or `None` where only the class is pinned.
    message: Option<&'static str>,
}

/// Every row of the refusal table: the rows vary which change cannot be applied — a metric the
/// attribution does not report on (alone, and beside ones it does), a name it already reports on
/// (in its own spelling and in another), an expression no report can be computed from (a reserved
/// column and a function that is not one of the two available), and an ARN that addresses no
/// attribution at all.
const REFUSED_UPDATES: &[RefusedUpdate] = &[
    RefusedUpdate {
        case: "removes a metric the attribution does not report on",
        held_attribution: true,
        remove: &["skipTally"],
        add: &[],
        code: "InvalidInputException",
        message: Some("Metric name skipTally doesn't exist"),
    },
    RefusedUpdate {
        case: "removes an unheld metric beside two held ones",
        held_attribution: true,
        remove: &["viewTally", "skipTally", "rateTally"],
        add: &[],
        code: "InvalidInputException",
        message: Some("Metric name skipTally doesn't exist"),
    },
    RefusedUpdate {
        case: "adds a metric the attribution already reports on",
        held_attribution: true,
        remove: &[],
        add: &[["view", "viewTally", "SAMPLECOUNT()"]],
        code: "ResourceAlreadyExistsException",
        message: Some("Another metric with name viewTally already exists."),
    },
    RefusedUpdate {
        case: "adds a name it already reports on, spelled another way",
        held_attribution: true,
        remove: &[],
        add: &[["view", "VIEWTALLY", "SAMPLECOUNT()"]],
        code: "ResourceAlreadyExistsException",
        message: Some("Another metric with name VIEWTALLY already exists."),
    },
    RefusedUpdate {
        case: "adds one name twice in the same list",
        held_attribution: true,
        remove: &[],
        add: &[
            ["click", "clickTally", "SAMPLECOUNT()"],
            ["click", "clicktally", "SAMPLECOUNT()"],
        ],
        code: "ResourceAlreadyExistsException",
        message: Some("Another metric with name clicktally already exists."),
    },
    RefusedUpdate {
        case: "adds a SUM() over a column reserved for a record's own members",
        held_attribution: true,
        remove: &[],
        add: &[["view", "typeTally", "SUM(Interactions.EVENT_TYPE)"]],
        code: "InvalidInputException",
        message: Some(RESERVED_COLUMN_MESSAGE),
    },
    RefusedUpdate {
        case: "adds an expression naming no available function",
        held_attribution: true,
        remove: &[],
        add: &[["view", "avgTally", "AVG(Items.PRICE)"]],
        code: "InvalidInputException",
        message: None,
    },
    RefusedUpdate {
        case: "names an ARN that addresses no attribution",
        held_attribution: false,
        remove: &["viewTally"],
        add: &[],
        code: "ResourceNotFoundException",
        message: None,
    },
];

/// RULE: an update whose changes cannot be applied is refused with the modelled exception for
/// what it got wrong and persists NOTHING — the attribution goes on reporting on exactly the
/// metrics it reported on before.
#[tokio::test]
async fn an_update_that_cannot_be_applied_changes_nothing() {
    for (ordinal, row) in REFUSED_UPDATES.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        emulator.given_bucket().await;
        let role = emulator.given_role(&format!("RefusedRole{ordinal}")).await;
        let group = emulator
            .given_dataset_group(&format!("refused-group-{ordinal}"))
            .await;
        let held = given_attribution_of(
            &emulator,
            &format!("refused-{ordinal}"),
            &group,
            &role,
            Value::Array(metrics_of(CREATED)),
            case,
        )
        .await;
        let unheld = format!("{held}-nobody-holds-this");
        let addressed = if row.held_attribution {
            held.clone()
        } else {
            unheld.clone()
        };

        let (status, body) = emulator
            .call(
                "UpdateMetricAttribution",
                update_body(&addressed, row.remove, row.add, None),
            )
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected the update to be refused, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            row.code,
            "case {case:?}: expected {}, got {body:?}",
            row.code
        );
        match row.message {
            Some(expected) => assert_eq!(
                error_message(&body),
                expected,
                "case {case:?}: expected the refusal {expected:?}, got {:?}",
                error_message(&body)
            ),
            None => assert!(
                !error_message(&body).is_empty(),
                "case {case:?}: expected a refusal message, got {body:?}"
            ),
        }

        // Nothing the refused update named was applied: the attribution reports on the metrics
        // its create left it with.
        assert_lists_metrics(&emulator, &held, CREATED_AS_REPORTED, case).await;
    }
}

/// RULE: the metric listing serves one page of at most `maxResults` metrics and a cursor that
/// resumes after its last entry, so every page size the member's range admits walks the same
/// metrics in the same order; a size outside that range is refused and serves no page, and an ARN
/// addressing no attribution is refused as the value it is.
#[tokio::test]
async fn every_page_size_the_range_admits_walks_the_same_metrics() {
    let case = "an attribution reporting on more metrics than the smallest page";
    let emulator = Emulator::new();
    emulator.given_bucket().await;
    let role = emulator.given_role("MetricPageRole").await;
    let group = emulator.given_dataset_group("metric-page-group").await;
    let arn = given_attribution_of(
        &emulator,
        "metric-page",
        &group,
        &role,
        Value::Array(metrics_of(CREATED)),
        case,
    )
    .await;
    let want = metrics_of(CREATED_AS_REPORTED);

    for size in ADMITTED_PAGE_SIZES {
        let walked = walk_metrics(&emulator, &arn, *size, case).await;
        assert_eq!(
            walked, want,
            "case {case:?}: expected maxResults {size:?} to walk every metric in the order the \
             attribution holds them"
        );
    }

    for size in REFUSED_PAGE_SIZES {
        let (status, body) = emulator
            .call(
                "ListMetricAttributionMetrics",
                json!({ "metricAttributionArn": arn, "maxResults": size }),
            )
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case maxResults {size}: expected a size outside the modelled range to be refused, \
             got {status} {body:?}"
        );
        assert!(
            error_code(&body).contains(VALIDATION_EXCEPTION),
            "case maxResults {size}: expected {VALIDATION_EXCEPTION}, got {body:?}"
        );
        assert!(
            body["metrics"].is_null(),
            "case maxResults {size}: expected a refusal to serve no page, got {body:?}"
        );
    }

    // Which cursors this listing resumes from at all — and the sentence it refuses the others
    // with — is the sibling rule
    // `only_a_cursor_this_listing_issued_over_the_held_metrics_resumes_a_walk` drives as a table;
    // this case is about the page SIZES alone.

    let unheld = format!("{arn}-nobody-holds-this");
    let (status, body) = emulator
        .call(
            "ListMetricAttributionMetrics",
            json!({ "metricAttributionArn": unheld }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body), error_message(&body)),
        (
            CLIENT_ERROR_STATUS,
            "InvalidInputException",
            not_found_message(&unheld).as_str()
        ),
        "case \"an ARN addressing no attribution\": expected the refusal, got {status} {body:?}"
    );
}

/// The sentence every paginated listing of this service refuses an unreadable cursor with: ONE
/// fixed sentence naming neither the token nor the member it arrived in, so nothing in it comes
/// from the request.
///
/// Read from the one place this test target states it — [`crate::refusal_wording`], which writes
/// it out independently of the handler's own constant — rather than carrying a second copy.
use crate::refusal_wording::INVALID_NEXT_TOKEN_MESSAGE as INVALID_TOKEN_MESSAGE;

/// The metrics the attribution of the cursor table reports on once the update removes the first
/// one — the two that stay, in the order the attribution holds them.
const AFTER_REMOVAL: &[Row] = &[
    ["RATE", "RATETALLY", "SUM(Interactions.EVENT_VALUE)"],
    ["PURCHASE", "PRICETALLY", "SUM(Items.PRICE)"],
];

/// The metrics a second attribution of the cursor table reports on: names no attribution of
/// [`CREATED`] carries, so a cursor issued over them resumes at nothing here.
const OTHERS: &[Row] = &[
    ["click", "clickTally", "SAMPLECOUNT()"],
    ["share", "shareTally", "SAMPLECOUNT()"],
];

/// The `nextToken` one page of `operation` answers, which is the cursor it would be resumed with.
async fn issued_cursor(emulator: &Emulator, operation: &str, request: Value, case: &str) -> String {
    let (status, body) = emulator.call(operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to serve a page, got {status} {body:?}"
    );
    body["nextToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {operation} to answer a cursor, got {body:?}")
        })
        .to_string()
}

/// Assert the metric listing of `arn` refuses `cursor` with the modelled
/// `InvalidNextTokenException` and serves no page with it.
async fn assert_cursor_refused(emulator: &Emulator, arn: &str, cursor: &str, case: &str) {
    let (status, body) = emulator
        .call(
            "ListMetricAttributionMetrics",
            json!({ "metricAttributionArn": arn, "nextToken": cursor }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body), error_message(&body)),
        (
            CLIENT_ERROR_STATUS,
            "InvalidNextTokenException",
            INVALID_TOKEN_MESSAGE
        ),
        "case {case:?}: expected the cursor to be refused, got {status} {body:?}"
    );
    assert!(
        body["metrics"].is_null(),
        "case {case:?}: expected a refused cursor to serve no page, got {body:?}"
    );
}

/// RULE: the metric listing resumes ONLY from a cursor it issued over the metrics the named
/// attribution still reports on; a cursor that resolves to no metric the attribution holds —
/// one another paginated operation issued, one issued over another attribution's metrics and
/// naming a metric this one does not report on, one no operation issued at all, or one whose
/// metric a later update removed — is refused with the modelled `InvalidNextTokenException` and
/// serves no page, while the listing itself goes on reporting every metric the attribution
/// holds.
///
/// The rows vary where the cursor came from: another operation of the same service, the same
/// operation over another attribution, nothing at all, and this attribution before an update
/// moved the metrics under it.
#[tokio::test]
async fn only_a_cursor_this_listing_issued_over_the_held_metrics_resumes_a_walk() {
    let case = "a store holding two attributions of several metrics each";
    let emulator = Emulator::new();
    emulator.given_bucket().await;
    let role = emulator.given_role("CursorRole").await;
    let group = emulator.given_dataset_group("cursor-group").await;
    let other_group = emulator.given_dataset_group("cursor-other-group").await;
    let arn = given_attribution_of(
        &emulator,
        "cursor",
        &group,
        &role,
        Value::Array(metrics_of(CREATED)),
        case,
    )
    .await;
    let other = given_attribution_of(
        &emulator,
        "cursor-other",
        &other_group,
        &role,
        Value::Array(metrics_of(OTHERS)),
        case,
    )
    .await;

    // A cursor the attribution LISTING issued: it resumes that listing, not a walk over one
    // attribution's metrics.
    let of_another_operation = issued_cursor(
        &emulator,
        "ListMetricAttributions",
        json!({ "maxResults": 1 }),
        case,
    )
    .await;
    // A cursor this operation issued over the OTHER attribution's metrics: it names a metric
    // this attribution does not report on.
    let of_another_attribution = issued_cursor(
        &emulator,
        "ListMetricAttributionMetrics",
        json!({ "metricAttributionArn": other, "maxResults": 1 }),
        case,
    )
    .await;

    // A cursor no paginated operation issued at all: ASCII the member's pattern admits, which
    // decodes to no cursor of any kind.
    let of_nothing = "page-2".to_string();

    for (row, cursor) in [
        (
            "a cursor another paginated operation issued",
            &of_another_operation,
        ),
        (
            "a cursor issued over another attribution's metrics",
            &of_another_attribution,
        ),
        ("a cursor no operation issued at all", &of_nothing),
    ] {
        assert_cursor_refused(&emulator, &arn, cursor, row).await;
    }

    // None of those refusals moved anything: the listing goes on reporting every metric the
    // attribution holds, in the order it holds them.
    assert_lists_metrics(&emulator, &arn, CREATED_AS_REPORTED, case).await;

    // A cursor this operation DID issue over this attribution, gone stale because a later update
    // removed the metric it names: there is nothing to resume after, so it is refused rather than
    // answered with a page taken from the wrong place.
    let stale = issued_cursor(
        &emulator,
        "ListMetricAttributionMetrics",
        json!({ "metricAttributionArn": arn, "maxResults": 1 }),
        case,
    )
    .await;
    let (status, body) = emulator
        .call(
            "UpdateMetricAttribution",
            update_body(&arn, &[CREATED[0][1]], &[], None),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update to be served, got {status} {body:?}"
    );
    let row = "a cursor whose metric a later update removed";
    assert_cursor_refused(&emulator, &arn, &stale, row).await;
    assert_lists_metrics(&emulator, &arn, AFTER_REMOVAL, row).await;
}
