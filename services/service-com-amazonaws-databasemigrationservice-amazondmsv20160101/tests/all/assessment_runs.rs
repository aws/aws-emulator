// SPDX-License-Identifier: CC0-1.0

//! `StartReplicationTaskAssessmentRun` and `DescribeReplicationTaskAssessmentRuns`: a
//! premigration assessment run only starts where DMS can STORE its results, and a run that
//! starts is persisted and read back.
//!
//! The rule under test: a premigration assessment run is accepted only if the result
//! location the request points DMS at can take the write of the run's results — the bucket
//! has to be one Amazon S3 holds, and the key the results would be encrypted under one KMS
//! holds. The two halves fail DIFFERENTLY: a bucket the object store holds nothing under is
//! refused with the modelled `S3ResourceNotFoundFault` (HTTP 400) naming that bucket, while
//! a key the results cannot be encrypted with denies the write itself and is refused with
//! `S3AccessDeniedFault` (HTTP 400) in a sentence naming the service access role the write
//! would be made as and the bucket it could not be made on. Nothing is persisted either
//! way. A run that IS accepted is held under its own ARN, answered in its `starting`
//! status, and arrives at the status it completes in on the clock alone.
//!
//! The rows span what the rule generalises over: WHICH half of the location fails (the
//! bucket, the encryption key, both), whether the request asks for encryption at all and
//! under which mode, whether it names a folder within the bucket, and — for the accepted
//! rows — whether it names the key itself or leaves DMS to use the account's default one.
//!
//! Amazon S3, KMS and IAM are mounted beside this service on ONE engine and every resource
//! the rows resolve against is created through the owning service's own operations, so a
//! bucket exists only because S3 answered for it, a key only because KMS did and a role only
//! because IAM did.
//!
//! Two further rules are asserted here, over their own tables:
//!
//! * the REPORT resolves each filter against the collection its values address, and a filter
//!   that selects nothing raises the one error it models in the sentence of that collection —
//!   the replication-tasks sentence when a `replication-task-arn` filter selects no task of
//!   the account, the assessment-runs sentence when the filters select no run — while an
//!   UNFILTERED report answers with what the account holds;
//! * the START resolves the service access role it would act as BEFORE any resource it would
//!   reach as that role, so a role DMS cannot assume is an `AccessDeniedFault` naming that
//!   role whatever else the request gets wrong, and the result location's own refusal and the
//!   absent task's are only reached by a request whose role DMS can take on;
//! * the START resolves the result location by PERFORMING the write it would make there —
//!   DMS's access probe, an empty object under one fixed key at the root of the location's
//!   bucket — so the bucket then holds that object and Amazon S3's own listing and read
//!   report it like any other, whatever the start goes on to answer, while a start refused
//!   before the location is reached leaves the bucket holding nothing;
//! * the START performs the individual assessments the request SELECTS, and a selection that
//!   resolves to none leaves it nothing to assess, so it is refused as the parameter problem
//!   it is and records no run.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::{
    ASSESSMENT_RUN_STARTING, ASSESSMENT_RUN_WARNING, TASK_READY, TASK_RUNNING,
};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::EmulatedService;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::migration_task_slice::{error_code, table_mappings, text, ACCOUNT, REGION};

/// The error code DMS answers a result location whose bucket exists but cannot take the
/// run's results with.
const S3_ACCESS_DENIED: &str = "S3AccessDeniedFault";

/// The error code DMS answers a `ResultLocationBucket` Amazon S3 holds nothing under with.
const S3_RESOURCE_NOT_FOUND: &str = "S3ResourceNotFoundFault";

/// The error code DMS answers a filter that selects no record, and an ARN that names no
/// resource of the account, with.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundFault";

/// The error code DMS answers a service access role it cannot assume with.
const ACCESS_DENIED: &str = "AccessDeniedFault";

/// What the report says when the `Filters` a request carried select no premigration
/// assessment run — wholly fixed text for that error class.
const NO_RUN_MATCH: &str = "No assessment runs found matching provided filters";

/// What the report says when a `replication-task-arn` filter selects no replication task
/// of the account: a verdict about the TASKS the values addressed, wholly fixed text too.
const NO_TASK_MATCH: &str = "No replication tasks found using provided filter.";

/// How long a case waits for a clock-owed transition before giving up. Generous: what is
/// waited for is the CONDITION, so a loaded host takes as long as it needs.
const POLL_BUDGET: Duration = Duration::from_secs(60);

/// How long a case sleeps between two readings while polling.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The individual assessments a start that must be SERVED names through `IncludeOnly`. A run
/// performs the individual assessments the request selects, so a start that selects none has
/// nothing to perform and is refused instead of started.
const SELECTED_ASSESSMENTS: [&str; 2] = ["validate-source-schema", "validate-target-storage"];

/// This service mounted beside the owners of everything an assessment run resolves — Amazon
/// S3 (the result bucket), KMS (the result encryption key) and IAM (the service access
/// role) — on ONE shared engine.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One awsJson1_1 call in `signing_name`'s scope, reached by `X-Amz-Target: <target>`.
    async fn awsjson(&self, signing_name: &str, target: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", target)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(body.to_string()))
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// One DMS call.
    async fn dms(&self, operation: &str, body: &Value) -> (u16, Value) {
        self.awsjson("dms", &format!("AmazonDMSv20160101.{operation}"), body)
            .await
    }

    /// One DMS call that must answer 200.
    async fn dms_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, response) = self.dms(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200, got {status} {response}"
        );
        response
    }

    /// A customer managed KMS key, as KMS answered for it: its ARN.
    async fn kms_key(&self, case: &str) -> String {
        let (status, response) = self
            .awsjson("kms", "TrentService.CreateKey", &json!({}))
            .await;
        assert_eq!(
            status, 200,
            "setup {case:?}: KMS must create a key, got {status} {response}"
        );
        text(&response, "/KeyMetadata/Arn")
    }

    /// A bucket in Amazon S3, created through S3's own `CreateBucket` (`PUT /<bucket>` on
    /// the emulator's path-style front door).
    async fn bucket(&self, case: &str, name: &str) -> String {
        let request = http::Request::builder()
            .method("PUT")
            .uri(format!("https://s3.{REGION}.amazonaws.com/{name}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(Bytes::new())
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        assert!(
            response.status().is_success(),
            "setup {case:?}: Amazon S3 must create the bucket {name}, got {}",
            response.status()
        );
        name.to_string()
    }

    /// An Amazon S3 client over this router's own in-process callback — the SAME seam DMS
    /// reaches the object store through — so a suite reads a bucket through Amazon S3's own
    /// operations rather than by reaching into its store.
    fn s3(&self) -> ::aws_sdk_s3::Client {
        ::service_common::s3_client::s3_client(
            &EmbeddedEmulator::from_router(self.router.clone()),
            REGION,
        )
    }

    /// An IAM role of this account whose trust policy admits DMS, as IAM answered for it.
    async fn role(&self, name: &str) -> String {
        self.role_at("/", name).await
    }

    /// The same role created under an explicit IAM `path`, which the ARN IAM answers with
    /// carries — so a suite can vary the ARN a request hands DMS.
    async fn role_at(&self, path: &str, name: &str) -> String {
        let iam = ::aws_sdk_iam::Client::from_conf(
            ::aws_sdk_iam::Config::builder()
                .behavior_version(::aws_sdk_iam::config::BehaviorVersion::latest())
                .region(::aws_sdk_iam::config::Region::new(REGION.to_string()))
                .endpoint_url(format!("https://iam.{REGION}.amazonaws.com"))
                .credentials_provider(
                    EmbeddedEmulator::from_router(self.router.clone()).aws_credentials_provider(),
                )
                .http_client(EmbeddedEmulator::from_router(self.router.clone()).http_client())
                .retry_config(::aws_sdk_iam::config::retry::RetryConfig::disabled())
                .timeout_config(::aws_sdk_iam::config::timeout::TimeoutConfig::disabled())
                .identity_cache(::aws_sdk_iam::config::IdentityCache::no_cache())
                .stalled_stream_protection(
                    ::aws_sdk_iam::config::StalledStreamProtectionConfig::disabled(),
                )
                .build(),
        );
        iam.create_role()
            .role_name(name)
            .path(path)
            .assume_role_policy_document(
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "Service": "dms.amazonaws.com" },
                        "Action": "sts:AssumeRole",
                    }],
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap_or_else(|error| panic!("setup: IAM must create the role {name}: {error:?}"))
            .role()
            .map(|role| role.arn().to_string())
            .unwrap_or_else(|| panic!("setup: IAM must report an ARN for {name}"))
    }

    /// A replication task of `migration_type` that is ready to be assessed, and its ARN.
    async fn task(&self, case: &str, identifier: &str, migration_type: &str) -> String {
        let instance = self
            .dms_ok(
                case,
                "CreateReplicationInstance",
                &json!({
                    "ReplicationInstanceIdentifier": format!("{identifier}-instance"),
                    "ReplicationInstanceClass": "dms.t3.medium",
                }),
            )
            .await;
        let instance_arn = text(&instance, "/ReplicationInstance/ReplicationInstanceArn");
        self.poll_until(
            case,
            "the replication instance never finished provisioning",
            || async {
                let described = self
                    .dms_ok(
                        case,
                        "DescribeReplicationInstances",
                        &json!({
                            "Filters": [{
                                "Name": "replication-instance-arn",
                                "Values": [instance_arn],
                            }],
                        }),
                    )
                    .await;
                text(
                    &described,
                    "/ReplicationInstances/0/ReplicationInstanceStatus",
                ) == "available"
            },
        )
        .await;

        let mut endpoints = Vec::new();
        for endpoint_type in ["source", "target"] {
            let created = self
                .dms_ok(
                    case,
                    "CreateEndpoint",
                    &json!({
                        "EndpointIdentifier": format!("{identifier}-{endpoint_type}"),
                        "EndpointType": endpoint_type,
                        "EngineName": "mysql",
                        "ServerName": "db.example.internal",
                        "Port": 3306,
                    }),
                )
                .await;
            endpoints.push(text(&created, "/Endpoint/EndpointArn"));
        }

        let created = self
            .dms_ok(
                case,
                "CreateReplicationTask",
                &json!({
                    "ReplicationTaskIdentifier": identifier,
                    "MigrationType": migration_type,
                    "ReplicationInstanceArn": instance_arn,
                    "SourceEndpointArn": endpoints[0],
                    "TargetEndpointArn": endpoints[1],
                    "TableMappings": table_mappings(),
                }),
            )
            .await;
        let task_arn = text(&created, "/ReplicationTask/ReplicationTaskArn");
        self.poll_until(case, "the replication task never became ready", || async {
            self.task_status(case, &task_arn).await == TASK_READY
        })
        .await;
        task_arn
    }

    /// The status the account reports for the task `arn` names.
    async fn task_status(&self, case: &str, arn: &str) -> String {
        let described = self
            .dms_ok(
                case,
                "DescribeReplicationTasks",
                &json!({ "Filters": [{ "Name": "replication-task-arn", "Values": [arn] }] }),
            )
            .await;
        text(&described, "/ReplicationTasks/0/Status")
    }

    /// The assessment runs the account holds for the task `arn` names, oldest first.
    ///
    /// A filtered report that narrows to nothing is refused rather than answered with an
    /// empty list, so a task that holds no run reads as no runs here — the refusal itself
    /// is asserted on in [`a_filter_that_selects_nothing_is_refused`].
    async fn runs_of_task(&self, case: &str, arn: &str) -> Vec<Value> {
        let (status, described) = self
            .dms(
                "DescribeReplicationTaskAssessmentRuns",
                &json!({ "Filters": [{ "Name": "replication-task-arn", "Values": [arn] }] }),
            )
            .await;
        if status == 400 && error_code(&described) == RESOURCE_NOT_FOUND {
            return Vec::new();
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the runs of {arn} to be reported, got {status} {described}"
        );
        described
            .pointer("/ReplicationTaskAssessmentRuns")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// The replication instance the task `arn` names runs on, as the account reports it.
    async fn instance_of_task(&self, case: &str, arn: &str) -> String {
        let described = self
            .dms_ok(
                case,
                "DescribeReplicationTasks",
                &json!({ "Filters": [{ "Name": "replication-task-arn", "Values": [arn] }] }),
            )
            .await;
        text(&described, "/ReplicationTasks/0/ReplicationInstanceArn")
    }

    /// Look again until `condition` holds, or the budget passes.
    async fn poll_until<F, Fut>(&self, case: &str, what: &str, condition: F)
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = bool>,
    {
        let deadline = Instant::now() + POLL_BUDGET;
        loop {
            if condition().await {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: {what}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// One result location a row points the run at, and whether the run must start.
struct Row {
    /// What this row varies.
    case: &'static str,
    /// Whether the bucket named is one Amazon S3 holds.
    bucket_is_held: bool,
    /// The folder within the bucket, when the row names one.
    folder: Option<&'static str>,
    /// The `ResultEncryptionMode`, when the row names one.
    mode: Option<&'static str>,
    /// Which key the row names: none, the one KMS holds, or one it does not.
    key: Key,
    /// Whether the run must start.
    accepted: bool,
}

/// Which `ResultKmsKeyArn` a row carries.
#[derive(PartialEq, Eq)]
enum Key {
    /// The member is left unset.
    Unset,
    /// A key KMS answered for.
    Held,
    /// A well-formed key ARN of this account that KMS holds nothing under.
    Absent,
}

/// Every result location the rule is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a held bucket with no result encryption",
            bucket_is_held: true,
            folder: None,
            mode: None,
            key: Key::Unset,
            accepted: true,
        },
        Row {
            case: "a held bucket and folder with SSE_S3",
            bucket_is_held: true,
            folder: Some("assessments"),
            mode: Some("SSE_S3"),
            key: Key::Unset,
            accepted: true,
        },
        Row {
            case: "a held bucket with SSE_KMS naming a key KMS holds",
            bucket_is_held: true,
            folder: None,
            mode: Some("SSE_KMS"),
            key: Key::Held,
            accepted: true,
        },
        Row {
            case: "a held bucket with SSE_KMS naming no key, which is the default key",
            bucket_is_held: true,
            folder: Some("assessments/nested"),
            mode: Some("SSE_KMS"),
            key: Key::Unset,
            accepted: true,
        },
        Row {
            case: "a held bucket with SSE_KMS naming a key KMS does not hold",
            bucket_is_held: true,
            folder: None,
            mode: Some("SSE_KMS"),
            key: Key::Absent,
            accepted: false,
        },
        Row {
            case: "a held bucket and folder with SSE_KMS naming a key KMS does not hold",
            bucket_is_held: true,
            folder: Some("assessments"),
            mode: Some("SSE_KMS"),
            key: Key::Absent,
            accepted: false,
        },
        Row {
            case: "a bucket Amazon S3 does not hold",
            bucket_is_held: false,
            folder: None,
            mode: None,
            key: Key::Unset,
            accepted: false,
        },
        Row {
            case: "a bucket Amazon S3 does not hold with a key KMS does hold",
            bucket_is_held: false,
            folder: Some("assessments"),
            mode: Some("SSE_KMS"),
            key: Key::Held,
            accepted: false,
        },
    ]
}

#[tokio::test]
async fn the_result_location_decides_whether_an_assessment_run_starts() {
    let harness = Harness::new();
    let role = harness.role("dms-premigration-assessment").await;
    let held_bucket = harness.bucket("setup", "dms-assessment-results").await;
    let held_key = harness.kms_key("setup").await;
    // A well-formed key ARN of this account and Region that KMS holds nothing under.
    let absent_key = format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/{}", "0".repeat(32));
    let task = harness.task("setup", "assessed-task", "full-load").await;

    for (index, row) in rows().into_iter().enumerate() {
        let name = format!("run-{index}");
        let bucket = if row.bucket_is_held {
            held_bucket.clone()
        } else {
            format!("dms-assessment-absent-{index}")
        };
        let mut request = json!({
            "ReplicationTaskArn": task,
            "ServiceAccessRoleArn": role,
            "ResultLocationBucket": bucket,
            "AssessmentRunName": name,
            "IncludeOnly": SELECTED_ASSESSMENTS,
        });
        if let Some(folder) = row.folder {
            request["ResultLocationFolder"] = json!(folder);
        }
        if let Some(mode) = row.mode {
            request["ResultEncryptionMode"] = json!(mode);
        }
        match row.key {
            Key::Unset => {}
            Key::Held => request["ResultKmsKeyArn"] = json!(held_key),
            Key::Absent => request["ResultKmsKeyArn"] = json!(absent_key),
        }

        let (status, response) = harness
            .dms("StartReplicationTaskAssessmentRun", &request)
            .await;
        let held: Vec<String> = harness
            .runs_of_task(row.case, &task)
            .await
            .iter()
            .map(|run| text(run, "/AssessmentRunName"))
            .collect();

        if row.accepted {
            assert_eq!(
                status, 200,
                "case {:?}: expected the run to start, got {status} {response}",
                row.case
            );
            assert_eq!(
                text(&response, "/ReplicationTaskAssessmentRun/Status"),
                ASSESSMENT_RUN_STARTING,
                "case {:?}: a started run is answered in its starting status, got {response}",
                row.case
            );
            assert_eq!(
                text(&response, "/ReplicationTaskAssessmentRun/ResultLocationBucket"),
                bucket,
                "case {:?}: the run reports the bucket the request named, got {response}",
                row.case
            );
            // "SSE_KMS" encryption uses "either a custom KMS encryption key that you
            // specify or the default KMS encryption key that DMS provides", so a run under
            // that mode always reports the key its results are encrypted with.
            if row.mode == Some("SSE_KMS") {
                let reported = text(&response, "/ReplicationTaskAssessmentRun/ResultKmsKeyArn");
                assert!(
                    reported.starts_with(&format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/")),
                    "case {:?}: expected the run to report the key its results are \
                     encrypted with, got {reported:?}",
                    row.case
                );
                if row.key == Key::Held {
                    assert_eq!(
                        reported, held_key,
                        "case {:?}: expected the run to report the key the request named",
                        row.case
                    );
                }
            }
            assert!(
                held.contains(&name),
                "case {:?}: an accepted run must be persisted, the account holds {held:?}",
                row.case
            );
        } else {
            // Which half of the location failed decides the fault: a bucket the object
            // store holds nothing under is its absent resource, while a bucket it DOES
            // hold with a key the results cannot be encrypted under denies the write.
            let (expected_code, expected_message) = if row.bucket_is_held {
                (
                    S3_ACCESS_DENIED,
                    put_object_denial(&role, &bucket),
                )
            } else {
                (S3_RESOURCE_NOT_FOUND, format!("Bucket '{bucket}' not found"))
            };
            let code = error_code(&response);
            assert_eq!(
                (status, code.as_str()),
                (400, expected_code),
                "case {:?}: expected the start to be refused with {expected_code}, got \
                 {status} {response}",
                row.case
            );
            assert_eq!(
                text(&response, "/message"),
                expected_message,
                "case {:?}: expected the fault's own sentence, got {response}",
                row.case
            );
            assert!(
                !held.contains(&name),
                "case {:?}: a refused start must persist nothing, the account holds {held:?}",
                row.case
            );
        }
    }
}

/// AWS's sentence for a result location whose results the service access role could not be
/// made to write: fixed text — "Role '", "' does not have permission to call PutObject on
/// bucket '", "'" — around the two variable parts the request carried, the service access
/// role ARN verbatim and the result bucket's name. The bucket is named WITHOUT an article,
/// and nothing of what made the write fail appears in it.
fn put_object_denial(role_arn: &str, bucket: &str) -> String {
    format!("Role '{role_arn}' does not have permission to call PutObject on bucket '{bucket}'")
}

/// One request the PutObject denial is worded for. The rows vary the sentence's two
/// variable parts — the shape of the role ARN the request hands DMS and the name of the
/// bucket it points DMS at — and the members that do NOT reach the sentence: the folder
/// within the bucket and which key the unusable encryption names.
struct DenialRow {
    /// What this row varies.
    case: &'static str,
    /// The IAM path the role is created under, which its ARN carries.
    role_path: &'static str,
    /// The role's name, the last part of its ARN.
    role_name: &'static str,
    /// The bucket the results would be written to, which Amazon S3 holds.
    bucket: &'static str,
    /// The folder within that bucket, when the row names one.
    folder: Option<&'static str>,
    /// The key id the request's `ResultKmsKeyArn` names, which KMS holds nothing under.
    absent_key_id: &'static str,
}

/// Every request the one sentence is asserted over.
fn denial_rows() -> Vec<DenialRow> {
    vec![
        DenialRow {
            case: "a role at the account root and a dashed bucket name",
            role_path: "/",
            role_name: "dms-assessment-results-role",
            bucket: "dms-assessment-results-one",
            folder: None,
            absent_key_id: "0000aaaa-11bb-22cc-33dd-444444eeeeee",
        },
        DenialRow {
            case: "a role under an IAM path, so its ARN carries that path",
            role_path: "/service-role/dms/",
            role_name: "AssessmentWriter",
            bucket: "dms.assessment.results.two",
            folder: Some("assessments"),
            absent_key_id: "ffffffff-eeee-dddd-cccc-bbbbbbbbaaaa",
        },
        DenialRow {
            case: "a long role name and a numeric bucket name, with a nested folder",
            role_path: "/",
            role_name: "sim-premigration-assessment-results-writer-0123456789",
            bucket: "3-dms-assessment-results",
            folder: Some("assessments/nested/deeper"),
            absent_key_id: "12345678-90ab-cdef-1234-567890abcdef",
        },
    ]
}

#[tokio::test]
async fn the_put_object_denial_names_the_role_and_the_bucket_the_request_carried() {
    let harness = Harness::new();
    let task = harness.task("setup", "denied-results-task", "full-load").await;

    for (index, row) in denial_rows().into_iter().enumerate() {
        let role = harness.role_at(row.role_path, row.role_name).await;
        let bucket = harness.bucket(row.case, row.bucket).await;
        let name = format!("denied-run-{index}");
        let mut request = json!({
            "ReplicationTaskArn": task,
            "ServiceAccessRoleArn": role,
            "ResultLocationBucket": bucket,
            "AssessmentRunName": name,
            // SSE-KMS under a key KMS holds nothing under, so the write of the results into
            // the location cannot be made at all.
            "ResultEncryptionMode": "SSE_KMS",
            "ResultKmsKeyArn": format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/{}", row.absent_key_id),
            // Individual assessments to perform, so what refuses the start is the result
            // location and nothing about the selection.
            "IncludeOnly": SELECTED_ASSESSMENTS,
        });
        if let Some(folder) = row.folder {
            request["ResultLocationFolder"] = json!(folder);
        }

        let (status, response) = harness
            .dms("StartReplicationTaskAssessmentRun", &request)
            .await;
        let code = error_code(&response);
        assert_eq!(
            (status, code.as_str()),
            (400, S3_ACCESS_DENIED),
            "case {:?}: expected the start to be refused with {S3_ACCESS_DENIED}, got \
             {status} {response}",
            row.case
        );
        let message = text(&response, "/message");
        assert_eq!(
            message,
            put_object_denial(&role, &bucket),
            "case {:?}: expected the PutObject denial naming the role and the bucket, got \
             {message:?}",
            row.case
        );
        // The role ARN travels into the sentence exactly as the request carried it, path
        // and all, and the bucket's name is the one the request named.
        assert!(
            message.contains(&format!("Role '{role}'")) && message.ends_with(&format!("bucket '{bucket}'")),
            "case {:?}: expected the request's own role ARN and bucket in the sentence, got \
             {message:?}",
            row.case
        );
        let held: Vec<String> = harness
            .runs_of_task(row.case, &task)
            .await
            .iter()
            .map(|run| text(run, "/AssessmentRunName"))
            .collect();
        assert!(
            !held.contains(&name),
            "case {:?}: a refused start must persist nothing, the account holds {held:?}",
            row.case
        );
    }
}

/// AWS's sentence for a start whose individual assessments resolve to none: fixed text — "No
/// individual premigration assessments found for the replication task with ARN " and the
/// terminating period — around the one variable part, the `ReplicationTaskArn` the request
/// carried.
fn no_individual_assessments(task_arn: &str) -> String {
    format!(
        "No individual premigration assessments found for the replication task with ARN \
         {task_arn}."
    )
}

/// How one row names the individual assessments its start would perform.
struct SelectionRow {
    /// What this row varies.
    case: &'static str,
    /// The `IncludeOnly` list the request carries, when it carries that member at all.
    include_only: Option<Vec<&'static str>>,
    /// The `Exclude` list the request carries, when it carries that member at all.
    exclude: Option<Vec<&'static str>>,
}

/// Every way a start can end up with no individual assessment to perform: naming neither
/// list, naming an empty one, and narrowing the default list — which this emulator holds
/// none of — with `Exclude`.
fn selection_rows() -> Vec<SelectionRow> {
    vec![
        SelectionRow {
            case: "neither list named",
            include_only: None,
            exclude: None,
        },
        SelectionRow {
            case: "an IncludeOnly naming nothing",
            include_only: Some(Vec::new()),
            exclude: None,
        },
        SelectionRow {
            case: "an Exclude naming one assessment",
            include_only: None,
            exclude: Some(vec!["validate-source-schema"]),
        },
        SelectionRow {
            case: "an Exclude naming several assessments",
            include_only: None,
            exclude: Some(vec![
                "validate-source-schema",
                "validate-target-storage",
                "validate-table-mappings",
            ]),
        },
        SelectionRow {
            case: "an Exclude naming nothing",
            include_only: None,
            exclude: Some(Vec::new()),
        },
    ]
}

#[tokio::test]
async fn a_start_with_no_individual_assessment_to_perform_is_refused() {
    let harness = Harness::new();
    let role = harness.role("dms-premigration-assessment").await;
    let bucket = harness.bucket("setup", "dms-assessment-selection").await;
    let task = harness.task("setup", "selected-task", "full-load").await;

    for (index, row) in selection_rows().into_iter().enumerate() {
        let name = format!("selection-run-{index}");
        let mut request = json!({
            "ReplicationTaskArn": task,
            "ServiceAccessRoleArn": role,
            "ResultLocationBucket": bucket,
            "AssessmentRunName": name,
        });
        if let Some(include_only) = &row.include_only {
            request["IncludeOnly"] = json!(include_only);
        }
        if let Some(exclude) = &row.exclude {
            request["Exclude"] = json!(exclude);
        }

        let (status, response) = harness
            .dms("StartReplicationTaskAssessmentRun", &request)
            .await;
        let code = error_code(&response);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidParameterValueException"),
            "case {:?}: expected a start with nothing to assess to be refused, got {status} \
             {response}",
            row.case
        );
        let message = text(&response, "/message");
        assert_eq!(
            message,
            no_individual_assessments(&task),
            "case {:?}: expected the sentence naming the task with nothing to assess, got \
             {message:?}",
            row.case
        );
        let held: Vec<String> = harness
            .runs_of_task(row.case, &task)
            .await
            .iter()
            .map(|run| text(run, "/AssessmentRunName"))
            .collect();
        assert!(
            !held.contains(&name),
            "case {:?}: a refused start must persist nothing, the account holds {held:?}",
            row.case
        );
    }

    // The SAME request that names individual assessments to perform is served, so what the
    // rows are refused for is the empty selection and nothing else about them.
    let case = "an IncludeOnly naming two assessments";
    let started = harness
        .dms_ok(
            case,
            "StartReplicationTaskAssessmentRun",
            &json!({
                "ReplicationTaskArn": task,
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": bucket,
                "AssessmentRunName": "selected-run",
                "IncludeOnly": SELECTED_ASSESSMENTS,
            }),
        )
        .await;
    assert_eq!(
        started.pointer(
            "/ReplicationTaskAssessmentRun/AssessmentProgress/IndividualAssessmentCount"
        ),
        Some(&json!(SELECTED_ASSESSMENTS.len())),
        "case {case:?}: expected the run to report the assessments it was given, got {started}"
    );
}

#[tokio::test]
async fn a_started_assessment_run_is_read_back_and_completes_on_the_clock() {
    let harness = Harness::new();
    let case = "an accepted run";
    let role = harness.role("dms-premigration-assessment").await;
    let bucket = harness.bucket(case, "dms-assessment-results").await;
    let task = harness.task(case, "assessed-task", "full-load").await;
    // The names of the individual assessments to run. DMS takes them from the default list
    // it supports for the task, which this emulator does not hold, so they are the caller's
    // own names here: what the run reports is how many it was given.
    let selected = ["validate-source-schema", "validate-target-storage"];

    let started = harness
        .dms_ok(
            case,
            "StartReplicationTaskAssessmentRun",
            &json!({
                "ReplicationTaskArn": task,
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": bucket,
                "ResultLocationFolder": "assessments",
                "AssessmentRunName": "first-run",
                "IncludeOnly": selected,
                "Tags": [{ "Key": "owner", "Value": "migration-team" }],
            }),
        )
        .await;
    let run_arn = text(&started, "/ReplicationTaskAssessmentRun/ReplicationTaskAssessmentRunArn");
    assert!(
        run_arn.starts_with(&format!("arn:aws:dms:{REGION}:{ACCOUNT}:assessment-run:")),
        "case {case:?}: expected the run to be held under a DMS assessment-run ARN, got \
         {run_arn:?}"
    );
    assert_eq!(
        started.pointer("/ReplicationTaskAssessmentRun/AssessmentProgress/IndividualAssessmentCount"),
        Some(&json!(selected.len())),
        "case {case:?}: expected the run to report the individual assessments it was given, \
         got {started}"
    );
    assert_eq!(
        started.pointer("/ReplicationTaskAssessmentRun/ResultStatistic"),
        None,
        "case {case:?}: a run that has not completed has no result statistics, got {started}"
    );
    assert_eq!(
        started.pointer("/ReplicationTaskAssessmentRun/IsLatestTaskAssessmentRun"),
        Some(&json!(true)),
        "case {case:?}: a run just started is the latest of its task, got {started}"
    );

    // Read back through the report, by the run's own ARN.
    let described = harness
        .dms_ok(
            case,
            "DescribeReplicationTaskAssessmentRuns",
            &json!({
                "Filters": [{
                    "Name": "replication-task-assessment-run-arn",
                    "Values": [run_arn],
                }],
            }),
        )
        .await;
    let read_back = described
        .pointer("/ReplicationTaskAssessmentRuns/0")
        .cloned()
        .unwrap_or(Value::Null);
    for member in [
        "ReplicationTaskArn",
        "ServiceAccessRoleArn",
        "ResultLocationBucket",
        "ResultLocationFolder",
        "AssessmentRunName",
        "ReplicationTaskAssessmentRunCreationDate",
    ] {
        assert_eq!(
            read_back.get(member),
            started.pointer(&format!("/ReplicationTaskAssessmentRun/{member}")),
            "case {case:?}: expected {member} to be read back as the start answered it, got \
             {read_back}"
        );
    }

    // The run arrives at the status it completes in on the clock alone: every individual
    // assessment it selected completes, and the run reports them as skipped — nothing ran
    // them.
    harness
        .poll_until(case, "the run never left its starting status", || async {
            let runs = harness.runs_of_task(case, &task).await;
            runs.first()
                .is_some_and(|run| text(run, "/Status") != ASSESSMENT_RUN_STARTING)
        })
        .await;
    let completed = harness.runs_of_task(case, &task).await;
    let run = completed.first().cloned().unwrap_or(Value::Null);
    assert_eq!(
        text(&run, "/Status"),
        ASSESSMENT_RUN_WARNING,
        "case {case:?}: expected the completed run's status, got {run}"
    );
    assert_eq!(
        run.pointer("/AssessmentProgress/IndividualAssessmentCompletedCount"),
        Some(&json!(selected.len())),
        "case {case:?}: a completed run has completed every individual assessment it was \
         given, got {run}"
    );
    assert_eq!(
        run.pointer("/ResultStatistic/Skipped"),
        Some(&json!(selected.len())),
        "case {case:?}: expected the completed run to report its individual assessments as \
         skipped, got {run}"
    );

    // A second run of the same task takes the "latest" flag over from the first.
    harness
        .dms_ok(
            case,
            "StartReplicationTaskAssessmentRun",
            &json!({
                "ReplicationTaskArn": task,
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": bucket,
                "AssessmentRunName": "second-run",
                "IncludeOnly": SELECTED_ASSESSMENTS,
            }),
        )
        .await;
    let runs = harness.runs_of_task(case, &task).await;
    let latest: Vec<(String, Option<bool>)> = runs
        .iter()
        .map(|run| {
            (
                text(run, "/AssessmentRunName"),
                run.pointer("/IsLatestTaskAssessmentRun").and_then(Value::as_bool),
            )
        })
        .collect();
    assert_eq!(
        latest,
        vec![
            ("first-run".to_string(), Some(false)),
            ("second-run".to_string(), Some(true)),
        ],
        "case {case:?}: expected only the newest run of the task to be the latest one"
    );
}

#[tokio::test]
async fn a_start_that_cannot_be_served_is_refused_and_persists_nothing() {
    let harness = Harness::new();
    let role = harness.role("dms-premigration-assessment").await;
    let bucket = harness.bucket("setup", "dms-assessment-results").await;
    let task = harness.task("setup", "assessed-task", "full-load").await;
    let running_task = harness.task("setup", "migrating-task", "full-load-and-cdc").await;

    // One run that exists, so the duplicate-name row has a name to collide with.
    harness
        .dms_ok(
            "a run that exists",
            "StartReplicationTaskAssessmentRun",
            &json!({
                "ReplicationTaskArn": task,
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": bucket,
                "AssessmentRunName": "taken-name",
                "IncludeOnly": SELECTED_ASSESSMENTS,
            }),
        )
        .await;

    // A task on a run cannot be assessed, so one is put on a run — and polled for, rather
    // than assumed to have got there.
    harness
        .dms_ok(
            "a task on a run",
            "StartReplicationTask",
            &json!({
                "ReplicationTaskArn": running_task,
                "StartReplicationTaskType": "start-replication",
            }),
        )
        .await;
    harness
        .poll_until("a task on a run", "the task never started running", || async {
            harness.task_status("a task on a run", &running_task).await == TASK_RUNNING
        })
        .await;

    let absent_task = format!("arn:aws:dms:{REGION}:{ACCOUNT}:task:AAAAAAAAAAAAAAAAAAAAAAAAAAA");
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "a ReplicationTaskArn that is not an ARN of this service",
            json!({
                "ReplicationTaskArn": "assessed-task",
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": bucket,
                "AssessmentRunName": "not-an-arn",
            }),
            "InvalidParameterValueException",
        ),
        (
            "an ARN naming no replication task of the account",
            json!({
                "ReplicationTaskArn": absent_task,
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": bucket,
                "AssessmentRunName": "absent-task",
            }),
            "ResourceNotFoundFault",
        ),
        (
            "both IncludeOnly and Exclude",
            json!({
                "ReplicationTaskArn": task,
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": bucket,
                "AssessmentRunName": "both-lists",
                "IncludeOnly": ["validate-source-schema"],
                "Exclude": ["validate-target-storage"],
            }),
            "ValidationException",
        ),
        (
            "a ResultEncryptionMode outside the published set",
            json!({
                "ReplicationTaskArn": task,
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": bucket,
                "AssessmentRunName": "bad-mode",
                "ResultEncryptionMode": "SSE_C",
            }),
            "InvalidParameterValueException",
        ),
        (
            "an AssessmentRunName the task already holds a run under",
            json!({
                "ReplicationTaskArn": task,
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": bucket,
                "AssessmentRunName": "taken-name",
                "IncludeOnly": SELECTED_ASSESSMENTS,
            }),
            "ResourceAlreadyExistsFault",
        ),
        (
            "a service access role the account does not hold",
            json!({
                "ReplicationTaskArn": task,
                "ServiceAccessRoleArn": format!("{role}-absent"),
                "ResultLocationBucket": bucket,
                "AssessmentRunName": "absent-role",
            }),
            "AccessDeniedFault",
        ),
        (
            "a replication task that is on a run",
            json!({
                "ReplicationTaskArn": running_task,
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": bucket,
                "AssessmentRunName": "running-task",
            }),
            "InvalidResourceStateFault",
        ),
    ];

    for (case, request, expected) in cases {
        let (status, response) = harness
            .dms("StartReplicationTaskAssessmentRun", &request)
            .await;
        let code = error_code(&response);
        assert_eq!(
            (status, code.as_str()),
            (400, expected),
            "case {case:?}: expected the start to be refused with {expected}, got {status} \
             {response}"
        );
        let name = text(&request, "/AssessmentRunName");
        for task_arn in [&task, &running_task] {
            let held: Vec<String> = harness
                .runs_of_task(case, task_arn)
                .await
                .iter()
                .map(|run| text(run, "/AssessmentRunName"))
                .collect();
            assert!(
                held.iter().filter(|held_name| **held_name == name).count()
                    <= usize::from(name == "taken-name"),
                "case {case:?}: a refused start must persist nothing, the account holds \
                 {held:?} for {task_arn}"
            );
        }
    }
}

/// What a row expects of the report.
enum Expected {
    /// The report answers 200 and names exactly these runs, oldest first.
    Runs(Vec<&'static str>),
    /// The report is refused `ResourceNotFoundFault` with exactly this message.
    Refused(&'static str),
}

#[tokio::test]
async fn a_filter_that_selects_nothing_is_refused() {
    let harness = Harness::new();
    let case = "setup";
    let role = harness.role("dms-premigration-assessment").await;
    let bucket = harness.bucket(case, "dms-assessment-results").await;
    // One task that holds a run, and one that holds none, so a row can select a task the
    // account DOES hold and still select no run through it.
    let assessed = harness.task(case, "assessed-task", "full-load").await;
    let unassessed = harness.task(case, "unassessed-task", "full-load").await;
    let instance = harness.instance_of_task(case, &assessed).await;
    let started = harness
        .dms_ok(
            case,
            "StartReplicationTaskAssessmentRun",
            &json!({
                "ReplicationTaskArn": assessed,
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": bucket,
                "AssessmentRunName": "only-run",
                "IncludeOnly": SELECTED_ASSESSMENTS,
            }),
        )
        .await;
    let run_arn = text(
        &started,
        "/ReplicationTaskAssessmentRun/ReplicationTaskAssessmentRunArn",
    );

    // A well-formed DMS ARN of each resource type the filters address that the account
    // holds nothing under.
    let absent_run = format!("arn:aws:dms:{REGION}:{ACCOUNT}:assessment-run:{}", "Z".repeat(26));
    let absent_task = format!("arn:aws:dms:{REGION}:{ACCOUNT}:task:{}", "Z".repeat(26));
    let absent_instance = format!("arn:aws:dms:{REGION}:{ACCOUNT}:rep:{}", "Z".repeat(26));
    // A status of the published `ReplicationTaskAssessmentRun$Status` set that a run of
    // this emulator never reaches, so a `status` filter on it selects no run.
    let unreached_status = "failed";

    let rows: Vec<(&str, Value, Expected)> = vec![
        (
            "no filters at all",
            json!({}),
            Expected::Runs(vec!["only-run"]),
        ),
        (
            "the run's own ARN",
            json!({ "Filters": [{
                "Name": "replication-task-assessment-run-arn",
                "Values": [&run_arn],
            }] }),
            Expected::Runs(vec!["only-run"]),
        ),
        (
            "an assessment-run ARN the account holds nothing under",
            json!({ "Filters": [{
                "Name": "replication-task-assessment-run-arn",
                "Values": [&absent_run],
            }] }),
            Expected::Refused(NO_RUN_MATCH),
        ),
        (
            "the ARN of the task that holds the run",
            json!({ "Filters": [{ "Name": "replication-task-arn", "Values": [&assessed] }] }),
            Expected::Runs(vec!["only-run"]),
        ),
        (
            "the ARN of a task the account holds that holds no run",
            json!({ "Filters": [{ "Name": "replication-task-arn", "Values": [&unassessed] }] }),
            Expected::Refused(NO_RUN_MATCH),
        ),
        (
            "an ARN naming no replication task of the account",
            json!({ "Filters": [{ "Name": "replication-task-arn", "Values": [&absent_task] }] }),
            Expected::Refused(NO_TASK_MATCH),
        ),
        (
            "two task ARNs, one of which the account holds",
            json!({ "Filters": [{
                "Name": "replication-task-arn",
                "Values": [&absent_task, &assessed],
            }] }),
            Expected::Runs(vec!["only-run"]),
        ),
        (
            "the statuses a started run passes through",
            json!({ "Filters": [{
                "Name": "status",
                "Values": [ASSESSMENT_RUN_STARTING, ASSESSMENT_RUN_WARNING],
            }] }),
            Expected::Runs(vec!["only-run"]),
        ),
        (
            "a published status the run is not in",
            json!({ "Filters": [{ "Name": "status", "Values": [unreached_status] }] }),
            Expected::Refused(NO_RUN_MATCH),
        ),
        (
            "the ARN of the instance the assessed task runs on",
            json!({ "Filters": [{ "Name": "replication-instance-arn", "Values": [&instance] }] }),
            Expected::Runs(vec!["only-run"]),
        ),
        (
            "a replication-instance ARN the account holds nothing under",
            json!({ "Filters": [{
                "Name": "replication-instance-arn",
                "Values": [&absent_instance],
            }] }),
            Expected::Refused(NO_RUN_MATCH),
        ),
        (
            "two filters that each select something, but not the same run",
            json!({ "Filters": [
                { "Name": "replication-task-arn", "Values": [&assessed] },
                { "Name": "status", "Values": [unreached_status] },
            ] }),
            Expected::Refused(NO_RUN_MATCH),
        ),
    ];

    for (row, request, expected) in rows {
        let (status, response) = harness
            .dms("DescribeReplicationTaskAssessmentRuns", &request)
            .await;
        match expected {
            Expected::Runs(names) => {
                assert_eq!(
                    status, 200,
                    "case {row:?}: expected the report to answer, got {status} {response}"
                );
                let reported: Vec<String> = response
                    .pointer("/ReplicationTaskAssessmentRuns")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|run| text(run, "/AssessmentRunName"))
                    .collect();
                assert_eq!(
                    reported, names,
                    "case {row:?}: expected the report to name {names:?}, got {reported:?}"
                );
            }
            Expected::Refused(message) => {
                let code = error_code(&response);
                assert_eq!(
                    (status, code.as_str()),
                    (400, RESOURCE_NOT_FOUND),
                    "case {row:?}: expected the report to be refused with \
                     {RESOURCE_NOT_FOUND}, got {status} {response}"
                );
                assert_eq!(
                    text(&response, "/message"),
                    message,
                    "case {row:?}: expected the refusal's own sentence, got {response}"
                );
            }
        }
    }
}

/// One start a row makes, and the fault it must be answered with.
struct PreFlightRow {
    /// What this row varies.
    case: &'static str,
    /// The `ServiceAccessRoleArn` the row names.
    role: String,
    /// The `ResultLocationBucket` the row names.
    bucket: String,
    /// The `ReplicationTaskArn` the row names.
    task: String,
    /// Whether the row asks for `SSE_KMS` under a key KMS holds nothing under.
    absent_key: bool,
    /// The error code and message the start must be refused with, or `None` where it must
    /// be accepted.
    refused: Option<(&'static str, String)>,
}

#[tokio::test]
async fn the_start_resolves_the_role_before_what_it_would_reach_as_that_role() {
    let harness = Harness::new();
    let case = "setup";
    let role = harness.role("dms-premigration-assessment").await;
    let held_bucket = harness.bucket(case, "dms-assessment-results").await;
    let task = harness.task(case, "assessed-task", "full-load").await;
    let absent_task = format!("arn:aws:dms:{REGION}:{ACCOUNT}:task:{}", "Z".repeat(26));
    let absent_bucket = "dms-assessment-absent".to_string();
    // Two well-formed role ARNs of this account IAM holds nothing under, so the refusal is
    // read for more than one value and its variable part is shown to come from the request.
    let absent_roles = [
        format!("{role}-absent"),
        format!("arn:aws:iam::{ACCOUNT}:role/service-role/dms-assessment-missing"),
    ];

    let mut rows = vec![PreFlightRow {
        case: "a role IAM holds nothing under, and a bucket Amazon S3 holds nothing under",
        role: absent_roles[0].clone(),
        bucket: absent_bucket.clone(),
        task: task.clone(),
        absent_key: false,
        refused: Some((
            ACCESS_DENIED,
            format!("DMS was not able to assume role '{}'.", absent_roles[0]),
        )),
    }];
    rows.push(PreFlightRow {
        case: "a second role IAM holds nothing under, with a bucket it does hold",
        role: absent_roles[1].clone(),
        bucket: held_bucket.clone(),
        task: task.clone(),
        absent_key: false,
        refused: Some((
            ACCESS_DENIED,
            format!("DMS was not able to assume role '{}'.", absent_roles[1]),
        )),
    });
    rows.push(PreFlightRow {
        case: "a role IAM holds nothing under, and an ARN naming no replication task",
        role: absent_roles[0].clone(),
        bucket: held_bucket.clone(),
        task: absent_task.clone(),
        absent_key: false,
        refused: Some((
            ACCESS_DENIED,
            format!("DMS was not able to assume role '{}'.", absent_roles[0]),
        )),
    });
    rows.push(PreFlightRow {
        case: "a role IAM holds nothing under, and a key KMS holds nothing under",
        role: absent_roles[0].clone(),
        bucket: held_bucket.clone(),
        task: task.clone(),
        absent_key: true,
        refused: Some((
            ACCESS_DENIED,
            format!("DMS was not able to assume role '{}'.", absent_roles[0]),
        )),
    });
    rows.push(PreFlightRow {
        case: "a role DMS can assume, and a bucket Amazon S3 holds nothing under",
        role: role.clone(),
        bucket: absent_bucket.clone(),
        task: task.clone(),
        absent_key: false,
        refused: Some((
            S3_RESOURCE_NOT_FOUND,
            format!("Bucket '{absent_bucket}' not found"),
        )),
    });
    rows.push(PreFlightRow {
        case: "a role DMS can assume, and an ARN naming no replication task",
        role: role.clone(),
        bucket: held_bucket.clone(),
        task: absent_task.clone(),
        absent_key: false,
        refused: Some((
            RESOURCE_NOT_FOUND,
            format!("Replication Task with ARN {absent_task} could not be found."),
        )),
    });
    rows.push(PreFlightRow {
        case: "a role DMS can assume, a bucket Amazon S3 holds and a task of the account",
        role: role.clone(),
        bucket: held_bucket.clone(),
        task: task.clone(),
        absent_key: false,
        refused: None,
    });

    for (index, row) in rows.into_iter().enumerate() {
        let name = format!("pre-flight-{index}");
        let mut request = json!({
            "ReplicationTaskArn": row.task,
            "ServiceAccessRoleArn": row.role,
            "ResultLocationBucket": row.bucket,
            "AssessmentRunName": name,
            "IncludeOnly": SELECTED_ASSESSMENTS,
        });
        if row.absent_key {
            request["ResultEncryptionMode"] = json!("SSE_KMS");
            request["ResultKmsKeyArn"] =
                json!(format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/{}", "0".repeat(32)));
        }

        let (status, response) = harness
            .dms("StartReplicationTaskAssessmentRun", &request)
            .await;
        let held: Vec<String> = harness
            .runs_of_task(row.case, &task)
            .await
            .iter()
            .map(|run| text(run, "/AssessmentRunName"))
            .collect();

        match &row.refused {
            Some((expected_code, expected_message)) => {
                let code = error_code(&response);
                assert_eq!(
                    (status, code.as_str()),
                    (400, *expected_code),
                    "case {:?}: expected the start to be refused with {expected_code}, got \
                     {status} {response}",
                    row.case
                );
                assert_eq!(
                    text(&response, "/message"),
                    *expected_message,
                    "case {:?}: expected the fault's own sentence, got {response}",
                    row.case
                );
                assert!(
                    !held.contains(&name),
                    "case {:?}: a refused start must persist nothing, the account holds \
                     {held:?}",
                    row.case
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected the run to start, got {status} {response}",
                    row.case
                );
                assert!(
                    held.contains(&name),
                    "case {:?}: an accepted run must be read back through the report, the \
                     account holds {held:?}",
                    row.case
                );
            }
        }
    }
}

/// The key DMS writes its Amazon S3 access probe under, spelled out here rather than imported
/// so a probe written under another key fails these rows: one fixed name, at the root of the
/// location's bucket, as the recorded listing of a probed bucket carries it.
const PROBE_KEY: &str = "dms-s3-role-access-test-file";

/// One result location the access probe is asserted over.
struct ProbeRow {
    /// What this row varies.
    case: &'static str,
    /// The folder within the bucket the run would store its results under, when the row
    /// names one.
    folder: Option<&'static str>,
    /// The `ResultEncryptionMode`, when the row names one.
    mode: Option<&'static str>,
    /// How many starts are made against this location: the probe is a write under ONE key,
    /// so a location probed twice still holds one object.
    starts: usize,
    /// Whether the row's `ReplicationTaskArn` names a task of the account — so the run
    /// starts — or names none, so the start is refused AFTER the location has been probed.
    task_is_held: bool,
}

/// Every location the probe rule is asserted over.
fn probe_rows() -> Vec<ProbeRow> {
    vec![
        ProbeRow {
            case: "no folder and no result encryption, for a task of the account",
            folder: None,
            mode: None,
            starts: 1,
            task_is_held: true,
        },
        ProbeRow {
            case: "a folder within the bucket, with SSE_S3",
            folder: Some("assessments"),
            mode: Some("SSE_S3"),
            starts: 1,
            task_is_held: true,
        },
        ProbeRow {
            case: "a nested folder, probed by two starts",
            folder: Some("assessments/nested"),
            mode: None,
            starts: 2,
            task_is_held: true,
        },
        ProbeRow {
            case: "an ARN naming no replication task, so the start is refused",
            folder: None,
            mode: None,
            starts: 1,
            task_is_held: false,
        },
        ProbeRow {
            case: "a folder and an ARN naming no replication task, probed by two starts",
            folder: Some("results"),
            mode: Some("SSE_S3"),
            starts: 2,
            task_is_held: false,
        },
    ]
}

#[tokio::test]
async fn the_result_location_is_probed_by_writing_an_object_the_bucket_then_holds() {
    let harness = Harness::new();
    let role = harness.role("dms-premigration-assessment").await;
    let task = harness.task("setup", "probed-task", "full-load").await;
    // A well-formed DMS replication-task ARN of this account that holds no task: the probe
    // is made BEFORE the task is resolved, so such a start probes the location too.
    let absent_task = format!("arn:aws:dms:{REGION}:{ACCOUNT}:task:{}", "A".repeat(26));
    let s3 = harness.s3();

    for (index, row) in probe_rows().into_iter().enumerate() {
        // One bucket per row, so what the row's own starts wrote is all the bucket holds.
        let bucket = harness
            .bucket(row.case, &format!("dms-probe-location-{index}"))
            .await;
        let addressed = if row.task_is_held {
            task.clone()
        } else {
            absent_task.clone()
        };

        for attempt in 0..row.starts {
            let mut request = json!({
                "ReplicationTaskArn": addressed,
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": bucket,
                "AssessmentRunName": format!("probe-{index}-{attempt}"),
                "IncludeOnly": SELECTED_ASSESSMENTS,
            });
            if let Some(folder) = row.folder {
                request["ResultLocationFolder"] = json!(folder);
            }
            if let Some(mode) = row.mode {
                request["ResultEncryptionMode"] = json!(mode);
            }
            let (status, response) = harness
                .dms("StartReplicationTaskAssessmentRun", &request)
                .await;
            let expected = if row.task_is_held { 200 } else { 400 };
            assert_eq!(
                status, expected,
                "case {:?}: expected start {attempt} to answer {expected}, got {status} \
                 {response}",
                row.case
            );
            if !row.task_is_held {
                let code = error_code(&response);
                assert_eq!(
                    code, RESOURCE_NOT_FOUND,
                    "case {:?}: expected the task lookup to be what refused start {attempt}, \
                     got {response}",
                    row.case
                );
            }
        }

        // What the bucket holds now, read through Amazon S3's own listing.
        let listed = s3
            .list_objects_v2()
            .bucket(&bucket)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {:?}: Amazon S3 must list {bucket}: {error:?}",
                    row.case
                )
            });
        let keys: Vec<String> = listed
            .contents()
            .iter()
            .map(|object| object.key().unwrap_or("<no key>").to_string())
            .collect();
        assert_eq!(
            keys,
            vec![PROBE_KEY.to_string()],
            "case {:?}: expected the probed bucket to hold the probe key at its root, got \
             {keys:?}",
            row.case
        );
        assert_eq!(
            listed.key_count(),
            Some(1),
            "case {:?}: expected the listing to count the one key it returned, got {:?}",
            row.case,
            listed.key_count()
        );
        let entry = listed
            .contents()
            .first()
            .unwrap_or_else(|| panic!("case {:?}: the listing has an entry", row.case));
        assert_eq!(
            entry.size(),
            Some(0),
            "case {:?}: the probe stores no content, got {:?}",
            row.case,
            entry.size()
        );
        // The properties Amazon S3 applies to a write that named none of them: the storage
        // class of an object stored without one, and the default checksum "CRC64NVME" S3
        // "added to the uploaded object", which "is always a full object checksum"
        // (`PutObjectOutput$ChecksumCRC64NVME`, `PutObjectRequest$ChecksumType`).
        assert_eq!(
            entry.storage_class().map(|class| class.as_str()),
            Some("STANDARD"),
            "case {:?}: expected the default storage class, got {:?}",
            row.case,
            entry.storage_class()
        );
        let algorithms: Vec<&str> = entry
            .checksum_algorithm()
            .iter()
            .map(::aws_sdk_s3::types::ChecksumAlgorithm::as_str)
            .collect();
        assert_eq!(
            algorithms,
            vec!["CRC64NVME"],
            "case {:?}: expected the default checksum algorithm, got {algorithms:?}",
            row.case
        );
        assert_eq!(
            entry.checksum_type().map(|kind| kind.as_str()),
            Some("FULL_OBJECT"),
            "case {:?}: expected the default checksum's type, got {:?}",
            row.case,
            entry.checksum_type()
        );
        assert!(
            entry.last_modified().is_some(),
            "case {:?}: a listed object carries the instant it was written, got {entry:?}",
            row.case
        );

        // Read back through Amazon S3's own reader: the listing and the read of the same
        // object agree, and the probe object really is empty.
        let read = s3
            .head_object()
            .bucket(&bucket)
            .key(PROBE_KEY)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {:?}: Amazon S3 must serve the probe object of {bucket}: {error:?}",
                    row.case
                )
            });
        assert_eq!(
            read.content_length(),
            Some(0),
            "case {:?}: expected the probe object to be empty, got {:?}",
            row.case,
            read.content_length()
        );
        assert_eq!(
            entry.e_tag(),
            read.e_tag(),
            "case {:?}: expected the listing and the read to report one ETag, got {:?} and \
             {:?}",
            row.case,
            entry.e_tag(),
            read.e_tag()
        );
    }
}

#[tokio::test]
async fn a_start_refused_before_the_probe_writes_nothing_into_the_location() {
    let harness = Harness::new();
    let role = harness.role("dms-premigration-assessment").await;
    // A well-formed role ARN of this account that IAM holds nothing under, so DMS cannot
    // take it on and never reaches the location.
    let absent_role = format!("arn:aws:iam::{ACCOUNT}:role/dms-probe-no-such-role");
    let absent_task = format!("arn:aws:dms:{REGION}:{ACCOUNT}:task:{}", "A".repeat(26));
    let s3 = harness.s3();

    // The role is resolved BEFORE the location, so a start DMS cannot act for leaves the
    // location untouched.
    let case = "a role IAM holds nothing under";
    let bucket = harness.bucket(case, "dms-probe-unreached").await;
    let (status, response) = harness
        .dms(
            "StartReplicationTaskAssessmentRun",
            &json!({
                "ReplicationTaskArn": absent_task,
                "ServiceAccessRoleArn": absent_role,
                "ResultLocationBucket": bucket,
                "AssessmentRunName": "unreached",
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, ACCESS_DENIED),
        "case {case:?}: expected the role to be what refused the start, got {status} {response}"
    );
    let listed = s3
        .list_objects_v2()
        .bucket(&bucket)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: Amazon S3 must list {bucket}: {error:?}"));
    assert_eq!(
        (listed.key_count(), listed.contents().len()),
        (Some(0), 0),
        "case {case:?}: expected the location to hold nothing, got {listed:?}"
    );

    // A bucket the object store holds nothing under takes no write at all, and the probe
    // reports that as the absent resource it is.
    let case = "a bucket Amazon S3 holds nothing under";
    let absent_bucket = "dms-probe-absent-bucket";
    let (status, response) = harness
        .dms(
            "StartReplicationTaskAssessmentRun",
            &json!({
                "ReplicationTaskArn": absent_task,
                "ServiceAccessRoleArn": role,
                "ResultLocationBucket": absent_bucket,
                "AssessmentRunName": "absent-location",
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, S3_RESOURCE_NOT_FOUND),
        "case {case:?}: expected the absent bucket to be what refused the start, got {status} \
         {response}"
    );
    assert_eq!(
        text(&response, "/message"),
        format!("Bucket '{absent_bucket}' not found"),
        "case {case:?}: expected the fault's own sentence, got {response}"
    );
    let refused = s3
        .list_objects_v2()
        .bucket(absent_bucket)
        .send()
        .await
        .err()
        .map(|error| {
            ::aws_smithy_types::error::metadata::ProvideErrorMetadata::code(&error)
                .unwrap_or("<no code>")
                .to_string()
        });
    assert_eq!(
        refused.as_deref(),
        Some("NoSuchBucket"),
        "case {case:?}: expected Amazon S3 to hold no such bucket after the refused start, \
         got {refused:?}"
    );
}
