// SPDX-License-Identifier: CC0-1.0

//! A cataloging flow run on an emulator that VERIFIES request signatures.
//!
//! The rule under test: **a run registers its output in the Glue Data Catalog on an emulator that
//! verifies every request signature, exactly as it does on one that verifies none** — the
//! registration a run makes is an in-process call like any other caller's, so it carries the
//! signature that emulator's own verifier computes (`service_common::in_process_sigv4`), and a
//! run's catalog registration therefore settles `Successful` whether or not request
//! authentication is on.
//!
//! It is the one suite of this crate that drives a VERIFYING emulator: every other suite turns
//! request authentication off, so none of them would notice a registration the verifier refuses —
//! which a client would see as a run whose `tableRegistrationOutput` is `Error` and a database
//! with no table in it, on exactly the emulator a client runs (`-a on`).
//!
//! Amazon AppFlow, Amazon S3 and Amazon Web Services Glue are mounted on ONE shared engine, as the
//! router mounts them, and every request a client sends here is signed with the credential this
//! emulator published.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::flow_lifecycle::{appflow_bucket_policy, map_task, on_demand_trigger, ACCOUNT};

/// The Region every request here is signed for, and the host each is addressed to.
const REGION: &str = "us-east-1";

/// The database this run registers into, and the prefix its tables are named with.
const DATABASE: &str = "verified_catalog_db";
const TABLE_PREFIX: &str = "orders";

/// The records the run transfers.
const SOURCE_CSV: &str = "order_id,amount\n1,7\n2,9\n";

/// How long the positive expectation keeps looking before giving up, and how long between looks.
///
/// Generous: what is waited on is the CONDITION — a run that has reached a terminal status — and
/// never a span of the clock, so a loaded host takes more looks rather than failing.
const DEADLINE: Duration = Duration::from_secs(60);
/// See [`DEADLINE`].
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// One answer: its status and its body.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Amazon AppFlow, Amazon S3 and the Glue Data Catalog on one shared engine, VERIFYING every
/// request signature.
fn verifying_emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(
        service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        engine,
    ));
    router
}

/// One SIGNED request a client sends, on the regional endpoint of `signing_name`.
///
/// Signed through the one signer this tree has for a caller inside the process
/// (`service_common::in_process_sigv4`), with the credential this emulator publishes — which is
/// the signature its own verifier re-computes.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    target: Option<&str>,
    body: &[u8],
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json");
    if let Some(target) = target {
        builder = builder.header("x-amz-target", target);
    }
    let mut request = builder
        .body(body.to_vec())
        .expect("the test request is well formed");
    let callback = EmbeddedEmulator::from_router(router.clone());
    service_common::in_process_sigv4::sign_callback_request(
        &mut request,
        signing_name,
        REGION,
        &callback,
    )
    .await
    .expect("the test request signs");
    let (parts, body) = request.into_parts();
    let response = router
        .dispatch(http::Request::from_parts(parts, bytes::Bytes::from(body)))
        .await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body: body.to_vec(),
    }
}

/// One AppFlow operation, by the URI its `@http` trait binds it to.
async fn appflow(router: &MultiServiceRouter, path: &str, body: &Value) -> Answer {
    send(
        router,
        "appflow",
        "POST",
        path,
        None,
        &serde_json::to_vec(body).expect("the request body serializes"),
    )
    .await
}

/// One Glue operation, as its `awsJson1_1` protocol addresses one.
async fn glue(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answer {
    send(
        router,
        "glue",
        "POST",
        "/",
        Some(&format!("AWSGlue.{operation}")),
        &serde_json::to_vec(body).expect("the request body serializes"),
    )
    .await
}

/// RULE: a cataloging run settles terminally and registers its tables on an emulator that verifies
/// request signatures, just as it does on one that verifies none.
#[tokio::test]
async fn a_cataloging_run_registers_its_tables_on_a_verifying_emulator() {
    let case = "an emulator verifying every request signature";
    let router = verifying_emulator();
    let buckets = ("verified-catalog-in", "verified-catalog-out");
    for bucket in [buckets.0, buckets.1] {
        let created = send(&router, "s3", "PUT", &format!("/{bucket}"), None, b"").await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateBucket {bucket:?} to succeed, got {} {:?}",
            created.status,
            created.json()
        );
        let policy =
            appflow_bucket_policy(bucket, &["s3:ListBucket", "s3:GetObject", "s3:PutObject"]);
        let applied = send(
            &router,
            "s3",
            "PUT",
            &format!("/{bucket}?policy"),
            None,
            policy.to_string().as_bytes(),
        )
        .await;
        assert_eq!(
            applied.status, 204,
            "case {case:?}: expected PutBucketPolicy on {bucket:?} to succeed, got {}",
            applied.status
        );
    }
    let put = send(
        &router,
        "s3",
        "PUT",
        &format!("/{}/in/orders.csv", buckets.0),
        None,
        SOURCE_CSV.as_bytes(),
    )
    .await;
    assert!(
        put.is_ok(),
        "case {case:?}: expected the source object to be stored, got {}",
        put.status
    );
    let database = glue(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    assert!(
        database.is_ok(),
        "case {case:?}: expected CreateDatabase to succeed, got {} {:?}",
        database.status,
        database.json()
    );

    let flow_name = "verified-catalog-flow";
    let created = appflow(
        &router,
        "/create-flow",
        &json!({
            "flowName": flow_name,
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": {
                "connectorType": "S3",
                "sourceConnectorProperties": {
                    "S3": {
                        "bucketName": buckets.0,
                        "bucketPrefix": "in",
                        "s3InputFormatConfig": { "s3InputFileType": "CSV" }
                    }
                }
            },
            "destinationFlowConfigList": [{
                "connectorType": "S3",
                "destinationConnectorProperties": {
                    "S3": {
                        "bucketName": buckets.1,
                        "bucketPrefix": "out",
                        "s3OutputFormatConfig": {
                            "fileType": "CSV",
                            "prefixConfig": {
                                "pathPrefixHierarchy": ["SCHEMA_VERSION", "EXECUTION_ID"]
                            }
                        }
                    }
                }
            }],
            "tasks": [map_task("order_id", "order_id"), map_task("amount", "amount")],
            "metadataCatalogConfig": {
                "glueDataCatalog": {
                    "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/appflow-catalog"),
                    "databaseName": DATABASE,
                    "tablePrefix": TABLE_PREFIX
                }
            }
        }),
    )
    .await;
    assert!(
        created.is_ok(),
        "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
        created.status,
        created.json()
    );

    let started = appflow(&router, "/start-flow", &json!({ "flowName": flow_name })).await;
    assert!(
        started.is_ok(),
        "case {case:?}: expected StartFlow to succeed, got {} {:?}",
        started.status,
        started.json()
    );
    let execution_id = started
        .json()
        .get("executionId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !execution_id.is_empty(),
        "case {case:?}: expected StartFlow to report the run it started, got {:?}",
        started.json()
    );

    // The run the start recorded, read back until it has left `InProgress` — the condition, never
    // a span of the clock.
    let looking_since = Instant::now();
    let record = loop {
        let answered = appflow(
            &router,
            "/describe-flow-execution-records",
            &json!({ "flowName": flow_name }),
        )
        .await;
        assert!(
            answered.is_ok(),
            "case {case:?}: expected DescribeFlowExecutionRecords to succeed, got {} {:?}",
            answered.status,
            answered.json()
        );
        let runs = answered
            .json()
            .get("flowExecutions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let found = runs
            .iter()
            .find(|run| run.get("executionId").and_then(Value::as_str) == Some(&execution_id))
            .cloned();
        if let Some(found) = found {
            if found.get("executionStatus").and_then(Value::as_str) != Some("InProgress") {
                break found;
            }
        }
        assert!(
            looking_since.elapsed() < DEADLINE,
            "case {case:?}: expected the run {execution_id} to reach a terminal status, got \
             {runs:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    };
    assert_eq!(
        record.get("executionStatus").and_then(Value::as_str),
        Some("Successful"),
        "case {case:?}: expected the run to succeed, got {record:?}"
    );

    // Every registration the run reports was MADE: a call the verifier refused would report
    // `Error` here and leave the database empty.
    let details = record
        .get("metadataCatalogDetails")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let reported: Vec<String> = details
        .iter()
        .filter_map(|detail| Some(detail.get("tableName")?.as_str()?.to_string()))
        .collect();
    let flow_segment = flow_name.replace('-', "_");
    let run_segment: String = execution_id.chars().filter(|one| *one != '-').collect();
    for expected in [
        format!("{TABLE_PREFIX}_appflow_{flow_segment}_sv1"),
        format!("{TABLE_PREFIX}_appflow_{flow_segment}_sv1_{run_segment}"),
    ] {
        assert!(
            reported.contains(&expected),
            "case {case:?}: expected the run to report {expected:?}, got {reported:?}"
        );
    }
    for detail in &details {
        assert_eq!(
            (
                detail.get("catalogType").and_then(Value::as_str),
                detail
                    .get("tableRegistrationOutput")
                    .and_then(|output| output.get("status"))
                    .and_then(Value::as_str)
            ),
            (Some("GLUE"), Some("Successful")),
            "case {case:?}: expected a successful GLUE registration, got {detail:?}"
        );
    }

    let answered = glue(&router, "GetTables", &json!({ "DatabaseName": DATABASE })).await;
    assert!(
        answered.is_ok(),
        "case {case:?}: expected GetTables to succeed, got {} {:?}",
        answered.status,
        answered.json()
    );
    let held: Vec<String> = answered
        .json()
        .get("TableList")
        .and_then(Value::as_array)
        .map(|tables| {
            tables
                .iter()
                .filter_map(|table| Some(table.get("Name")?.as_str()?.to_string()))
                .collect()
        })
        .unwrap_or_default();
    for table in &reported {
        assert!(
            held.contains(table),
            "case {case:?}: expected the catalog to hold {table:?}, got {held:?}"
        );
    }
}
