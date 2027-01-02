// SPDX-License-Identifier: CC0-1.0

//! What a registered Data Catalog table SAYS, driven over the wire: the description a run of a
//! cataloging flow leaves in the Glue database its definition names.
//!
//! The rule under test: **a table a flow run registers describes the data standing at its
//! location — it is an `EXTERNAL_TABLE` whose `StorageDescriptor.Location` is the Amazon S3 path
//! that run wrote, and its `Parameters` name the flow whose run registered it, the principal that
//! registered it and the FORMAT the files at that location are written in** (AppFlow user guide,
//! "Amazon AppFlow and the AWS Glue Data Catalog"; `TableInput$TableType` of the catalog's own
//! model states that "Glue will create tables with the `EXTERNAL_TABLE` type"). A reader of the
//! database resolves the format of a table's data from that property, so it follows the
//! destination's own `fileType` rather than being fixed to one format.
//!
//! The rows span what the rule generalises over: the FORMAT the destination writes
//! (`smithy_query(query="shape", shape="FileType")` lists `CSV`, `JSON` and `PARQUET`), crossed
//! with flow names written with hyphens and with underscores, since the table's name is the
//! normalised form of the flow's while the property carries the flow's own.
//!
//! Amazon AppFlow, Amazon S3 and Amazon Web Services Glue are mounted on ONE shared engine,
//! exactly as the router mounts them: the AppFlow calls are the `restJson1` requests a client
//! sends, the bucket writes the path-style Amazon S3 requests a client sends, and the catalog
//! reads the `awsJson1_1` requests a client sends.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::flow_lifecycle::{appflow_bucket_policy, map_task, on_demand_trigger, ACCOUNT};

/// The Region every request here is signed for, and the host each is addressed to.
const REGION: &str = "us-east-1";

/// The database these runs register into, and the prefix their tables are named with.
const DATABASE: &str = "described_catalog_db";
const TABLE_PREFIX: &str = "sales";

/// The records every run here transfers.
const SOURCE_CSV: &str = "order_id,amount\n1,7\n2,9\n";

/// The principal a table this service registered records as its creator, and the properties the
/// description carries beside the format — the same values `crate::state` writes.
const APPFLOW_PRINCIPAL: &str = "appflow.amazonaws.com";

/// How long a positive expectation keeps looking before giving up, and how long between looks.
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

/// Amazon AppFlow, Amazon S3 and the Glue Data Catalog on one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the front door's concern, not this suite's: the credential scope
    // is what routes a request to a service here.
    router.set_request_authentication(false);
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

/// One request a client sends, on the regional endpoint of `signing_name`.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    target: Option<&str>,
    body: &[u8],
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        );
    if let Some(target) = target {
        request = request.header("x-amz-target", target);
    }
    let response = router
        .dispatch(
            request
                .body(bytes::Bytes::copy_from_slice(body))
                .expect("the test request is well formed"),
        )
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

/// Stand up the buckets a run reads and writes, with the policy AppFlow asks a caller to place on
/// them, the object the run transfers, and the database the registration lands in.
async fn stand_up(router: &MultiServiceRouter, case: &str, buckets: (&str, &str)) {
    for bucket in [buckets.0, buckets.1] {
        let created = send(router, "s3", "PUT", &format!("/{bucket}"), None, b"").await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateBucket {bucket:?} to succeed, got {} {:?}",
            created.status,
            created.json()
        );
        let policy =
            appflow_bucket_policy(bucket, &["s3:ListBucket", "s3:GetObject", "s3:PutObject"]);
        let applied = send(
            router,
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
        router,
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
        router,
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
}

/// The definition of the flow a row runs: an on-demand Amazon S3 → Amazon S3 transfer whose
/// destination writes `file_type` under a path carrying the schema version, cataloged in
/// [`DATABASE`].
fn cataloging_flow(flow_name: &str, buckets: (&str, &str), file_type: &str) -> Value {
    json!({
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
                        "fileType": file_type,
                        "prefixConfig": { "pathPrefixHierarchy": ["SCHEMA_VERSION"] }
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
    })
}

/// Start `flow_name` and read its runs back until the one this start recorded has left
/// `InProgress`.
async fn settled_run(router: &MultiServiceRouter, case: &str, flow_name: &str) -> Value {
    let started = appflow(router, "/start-flow", &json!({ "flowName": flow_name })).await;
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
    let looking_since = Instant::now();
    loop {
        let answered = appflow(
            router,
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
        let record = runs
            .iter()
            .find(|run| run.get("executionId").and_then(Value::as_str) == Some(&execution_id))
            .cloned();
        if let Some(record) = record {
            if record.get("executionStatus").and_then(Value::as_str) != Some("InProgress") {
                return record;
            }
        }
        assert!(
            looking_since.elapsed() < DEADLINE,
            "case {case:?}: expected the run {execution_id} of {flow_name:?} to reach a terminal \
             status, got {runs:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One row: the flow a run carries out, the format its destination writes, and the format a
/// reader of the registered table resolves from it.
struct Row {
    case: &'static str,
    flow_name: &'static str,
    buckets: (&'static str, &'static str),
    /// The `fileType` the destination writes, as the model's `FileType` names it.
    file_type: &'static str,
    /// The `classification` the registered table carries, which is that format as a reader of the
    /// table resolves it.
    classification: &'static str,
}

/// RULE: a table a flow run registers describes the data standing at its location — an
/// `EXTERNAL_TABLE` located at the Amazon S3 path the run wrote, whose properties name the flow
/// whose run registered it, the principal that registered it and the format of the files there.
#[tokio::test]
async fn a_registered_table_describes_the_output_standing_at_its_location() {
    let rows = [
        Row {
            case: "a destination writing CSV, a flow named with hyphens",
            flow_name: "described-orders-csv",
            buckets: ("described-csv-in", "described-csv-out"),
            file_type: "CSV",
            classification: "csv",
        },
        Row {
            case: "a destination writing JSON, a flow named with underscores",
            flow_name: "described_orders_json",
            buckets: ("described-json-in", "described-json-out"),
            file_type: "JSON",
            classification: "json",
        },
        Row {
            case: "a destination writing PARQUET",
            flow_name: "described-orders-parquet",
            buckets: ("described-parquet-in", "described-parquet-out"),
            file_type: "PARQUET",
            classification: "parquet",
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator();
        stand_up(&router, case, row.buckets).await;
        let created = appflow(
            &router,
            "/create-flow",
            &cataloging_flow(row.flow_name, row.buckets, row.file_type),
        )
        .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
            created.status,
            created.json()
        );

        let record = settled_run(&router, case, row.flow_name).await;
        assert_eq!(
            record.get("executionStatus").and_then(Value::as_str),
            Some("Successful"),
            "case {case:?}: expected the run to succeed, got {record:?}"
        );

        // The table the run says it registered, which is the one the catalog is then read for:
        // the schema-version table of the version this run transferred under.
        let reported: Vec<String> = record
            .get("metadataCatalogDetails")
            .and_then(Value::as_array)
            .map(|details| {
                details
                    .iter()
                    .filter_map(|detail| Some(detail.get("tableName")?.as_str()?.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let schema_version_table = format!(
            "{TABLE_PREFIX}_appflow_{}_sv1",
            row.flow_name.replace('-', "_")
        );
        assert!(
            reported.contains(&schema_version_table),
            "case {case:?}: expected the run to report {schema_version_table:?}, got {reported:?}"
        );

        let answered = glue(&router, "GetTables", &json!({ "DatabaseName": DATABASE })).await;
        assert!(
            answered.is_ok(),
            "case {case:?}: expected GetTables to succeed, got {} {:?}",
            answered.status,
            answered.json()
        );
        let held = answered.json();
        let table = held
            .get("TableList")
            .and_then(Value::as_array)
            .and_then(|tables| {
                tables
                    .iter()
                    .find(|table| {
                        table.get("Name").and_then(Value::as_str) == Some(&schema_version_table)
                    })
                    .cloned()
            })
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the catalog to hold {schema_version_table:?}, got {held:?}")
            });

        assert_eq!(
            table.get("TableType").and_then(Value::as_str),
            Some("EXTERNAL_TABLE"),
            "case {case:?}: expected the registered table to be an external table, got {table:?}"
        );
        // The location the run really wrote under: the destination's own prefix, then the folder
        // of the schema version the run transferred under.
        assert_eq!(
            table
                .get("StorageDescriptor")
                .and_then(|storage| storage.get("Location"))
                .and_then(Value::as_str),
            Some(
                format!(
                    "s3://{}/out/{}/schema_version=1/",
                    row.buckets.1, row.flow_name
                )
                .as_str()
            ),
            "case {case:?}: expected the table to stand at the path the run wrote, got {table:?}"
        );
        let parameters = table
            .get("Parameters")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            (
                parameters.get("classification").and_then(Value::as_str),
                parameters.get("appflowName").and_then(Value::as_str),
                parameters.get("createdBy").and_then(Value::as_str),
            ),
            (
                Some(row.classification),
                // The flow's OWN name, not the normalised one the table is named by.
                Some(row.flow_name),
                Some(APPFLOW_PRINCIPAL),
            ),
            "case {case:?}: expected the table to name its format, its flow and its creator, got \
             {parameters:?}"
        );
    }
}
