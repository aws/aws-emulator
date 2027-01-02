// SPDX-License-Identifier: CC0-1.0

//! The permission half of the `exportConfig` precondition `CreateWorkflowDefinition` settles
//! before it stores anything.
//!
//! The rule under test: a definition's export destination has to be one this service may
//! WRITE the exported objects into — "the IAM role used to access Nova Act must also have
//! write permissions to this bucket" (`WorkflowExportConfig$s3BucketName`) — so a create whose
//! destination bucket carries a policy that explicitly denies that write under the configured
//! prefix is refused with the modelled `ValidationException` (HTTP 400) keyed by the member that
//! named the destination, worded as the failure to validate the export bucket, and nothing is
//! stored: an explicit deny overrides every allow, so nothing this service asks of that bucket
//! is admitted and, to the caller, the destination is a bucket that is not accessible — the one
//! member of the request to fix, exactly as for a bucket the account does not hold. (What the
//! CALLER's own identity documents withhold is the other failure, refused 403 — see
//! `export_object_written`.) A bucket whose policy says nothing about the write, one that denies
//! some OTHER prefix, action or principal, and one carrying no policy at
//! all establish no refusal: such a grant is routinely made out of band, so the create stands
//! and the destination reads back.
//!
//! The destination is resolved WHEREVER its bucket lives: a `WorkflowExportConfig` names the
//! bucket and nothing about where it is, so a bucket another Region's endpoint serves is
//! resolved and its policy read at that Region — a definition created in one Region may export
//! to a bucket in another.
//!
//! The rows span what the rule generalises over: which prefix the deny is scoped to and how it
//! is spelled, whether a prefix is configured at all, which principal the deny names (every
//! principal, this service's own, the account the call is made for, another account's), which
//! action it names, whether the statement allows rather than denies, and which Region the
//! destination's bucket lives in.
//!
//! The Amazon S3 service is mounted beside this one on ONE engine, exactly as the assembled
//! router mounts them, and every bucket and every policy is created through S3's own front
//! door: what the refusal is grounded in is the document S3 holds, not anything this suite
//! seeded.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_novaact_amazonnovaagentsdataplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every `CreateWorkflowDefinition` below is signed for, and the one every bucket
/// is created in unless its row says otherwise.
const REGION: &str = "us-east-1";

/// Another Region of the same partition, for the destination that does not live where the
/// create was made.
const OTHER_REGION: &str = "us-west-2";

/// The Amazon S3 action an export write is decided for.
const EXPORT_WRITE_ACTION: &str = "s3:PutObject";

/// The service principal a bucket policy names this service by.
const SERVICE_PRINCIPAL: &str = "nova-act.amazonaws.com";

/// One answer off the wire: the status, the parsed body and the error class the protocol put
/// in `x-amzn-errortype`.
struct Reply {
    status: u16,
    body: Value,
    error_type: Option<String>,
}

/// This service AND Amazon S3 on one shared engine, reached through the production router.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not what these cases are about; the credential scope below is still
        // read for the routing key and for which identity the write is decided for.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router }
    }

    /// `CreateWorkflowDefinition` with `body` as written.
    async fn create(&self, body: Value) -> Reply {
        self.call("PUT", "/workflow-definitions", Some(body)).await
    }

    /// `GetWorkflowDefinition` for `name`.
    async fn get(&self, name: &str) -> Reply {
        self.call("GET", &format!("/workflow-definitions/{name}"), None)
            .await
    }

    /// One request to this service's front door.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serializable body")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20240101/{REGION}/nova-act/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("valid request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Reply {
            status,
            body,
            error_type,
        }
    }

    /// One request to Amazon S3's front door, at `region`'s endpoint and path-style because
    /// the emulator serves one endpoint per region. Answers the HTTP status.
    async fn s3(&self, method: &str, region: &str, path: &str, body: &str) -> u16 {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.{region}.amazonaws.com/{path}"))
            .header("host", format!("s3.{region}.amazonaws.com"))
            .header("content-type", "application/xml")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{region}/s3/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(body.to_string()))
            .expect("valid request");
        self.router.dispatch(request).await.status().as_u16()
    }

    /// `CreateBucket` through Amazon S3 itself, in `region` — stated as the location
    /// constraint for every Region but the one an unconstrained create lands in.
    async fn create_bucket(&self, bucket: &str, region: &str) {
        let body = if region == REGION {
            String::new()
        } else {
            format!(
                "<CreateBucketConfiguration><LocationConstraint>{region}\
                 </LocationConstraint></CreateBucketConfiguration>"
            )
        };
        let status = self.s3("PUT", region, bucket, &body).await;
        assert_eq!(
            status, 200,
            "bucket {bucket}: expected CreateBucket in {region} to answer 200, got {status}"
        );
    }

    /// `PutBucketPolicy` through Amazon S3 itself, at the endpoint of the Region the bucket
    /// lives in, with `document` as the body.
    async fn put_bucket_policy(&self, bucket: &str, region: &str, document: &Value) {
        let status = self
            .s3(
                "PUT",
                region,
                &format!("{bucket}?policy"),
                &document.to_string(),
            )
            .await;
        assert_eq!(
            status, 204,
            "bucket {bucket}: expected PutBucketPolicy to answer 204, got {status} for {document}"
        );
    }
}

/// The account this emulator serves, written as the root principal of that account — a
/// spelling a bucket policy denies every principal of the account by.
fn account_root() -> String {
    format!("arn:aws:iam::{}:root", engine::emulator_account_id())
}

/// A one-statement bucket policy document.
fn policy(effect: &str, principal: Value, action: &str, resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": principal,
            "Action": action,
            "Resource": resource,
        }],
    })
}

/// The refusal text a create whose export destination this service could not validate answers
/// with, which names the bucket and the account the call was made for.
fn export_bucket_message(bucket: &str) -> String {
    format!(
        "Failed to validate export bucket '{bucket}'. Ensure the bucket exists, is \
         accessible, and is owned by the calling account ({}).",
        engine::emulator_account_id()
    )
}

/// One row of the table: the destination the create names, the policy its bucket carries, and
/// whether the create must be refused.
struct PolicyCase {
    case: &'static str,
    /// The definition's name, so each row reads its own record back.
    name: &'static str,
    /// The bucket the `exportConfig` names; one per row, so no row sees another's policy.
    bucket: &'static str,
    /// The Region that bucket is created in.
    region: &'static str,
    /// The `s3KeyPrefix` beside it, or `None` for a configuration that carries none.
    prefix: Option<&'static str>,
    /// The policy that bucket carries, or `None` for a bucket carrying none.
    policy: Option<Value>,
    /// Whether the create must be refused for the destination's permissions.
    refused: bool,
}

fn policy_cases() -> Vec<PolicyCase> {
    vec![
        PolicyCase {
            case: "a deny of the write under the configured prefix",
            name: "export-prefix-denied",
            bucket: "nova-act-prefix-denied",
            region: REGION,
            prefix: Some("exports/workflow-data"),
            policy: Some(policy(
                "Deny",
                json!("*"),
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-prefix-denied/exports/workflow-data/*",
            )),
            refused: true,
        },
        PolicyCase {
            case: "a deny of the write under the configured prefix, written without a separator",
            name: "export-unslashed-deny",
            bucket: "nova-act-unslashed-deny",
            region: REGION,
            prefix: Some("runs"),
            policy: Some(policy(
                "Deny",
                json!("*"),
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-unslashed-deny/runs*",
            )),
            refused: true,
        },
        PolicyCase {
            case: "a deny of every object of the bucket, with no prefix configured",
            name: "export-bucket-denied",
            bucket: "nova-act-bucket-denied",
            region: REGION,
            prefix: None,
            policy: Some(policy(
                "Deny",
                json!("*"),
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-bucket-denied/*",
            )),
            refused: true,
        },
        PolicyCase {
            case: "a deny naming this service's own principal",
            name: "export-service-denied",
            bucket: "nova-act-service-denied",
            region: REGION,
            prefix: Some("runs"),
            policy: Some(policy(
                "Deny",
                json!({ "Service": SERVICE_PRINCIPAL }),
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-service-denied/runs/*",
            )),
            refused: true,
        },
        PolicyCase {
            case: "a deny naming the account the call is made for",
            name: "export-account-denied",
            bucket: "nova-act-account-denied",
            region: REGION,
            prefix: Some("runs"),
            policy: Some(policy(
                "Deny",
                json!({ "AWS": account_root() }),
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-account-denied/runs/*",
            )),
            refused: true,
        },
        PolicyCase {
            case: "a deny of every Amazon S3 action on the bucket",
            name: "export-every-action-denied",
            bucket: "nova-act-every-action",
            region: REGION,
            prefix: Some("logs/exported"),
            policy: Some(policy(
                "Deny",
                json!("*"),
                "s3:*",
                "arn:aws:s3:::nova-act-every-action/*",
            )),
            refused: true,
        },
        PolicyCase {
            case: "a deny of the configured prefix of a bucket in another Region",
            name: "export-elsewhere-denied",
            bucket: "nova-act-elsewhere-denied",
            region: OTHER_REGION,
            prefix: Some("exports/workflow-data"),
            policy: Some(policy(
                "Deny",
                json!("*"),
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-elsewhere-denied/exports/workflow-data/*",
            )),
            refused: true,
        },
        PolicyCase {
            case: "a bucket in another Region whose policy says nothing about the write",
            name: "export-elsewhere-open",
            bucket: "nova-act-elsewhere-open",
            region: OTHER_REGION,
            prefix: Some("exports/workflow-data"),
            policy: Some(policy(
                "Deny",
                json!("*"),
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-elsewhere-open/exports/elsewhere/*",
            )),
            refused: false,
        },
        PolicyCase {
            case: "a deny scoped to another prefix of the same bucket",
            name: "export-other-prefix",
            bucket: "nova-act-other-prefix",
            region: REGION,
            prefix: Some("exports/workflow-data"),
            policy: Some(policy(
                "Deny",
                json!("*"),
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-other-prefix/exports/elsewhere/*",
            )),
            refused: false,
        },
        PolicyCase {
            case: "a deny of another action under the configured prefix",
            name: "export-other-action",
            bucket: "nova-act-other-action",
            region: REGION,
            prefix: Some("runs"),
            policy: Some(policy(
                "Deny",
                json!("*"),
                "s3:GetObject",
                "arn:aws:s3:::nova-act-other-action/runs/*",
            )),
            refused: false,
        },
        PolicyCase {
            case: "a deny naming another account's principals",
            name: "export-other-account",
            bucket: "nova-act-other-account",
            region: REGION,
            prefix: Some("runs"),
            policy: Some(policy(
                "Deny",
                json!({ "AWS": "arn:aws:iam::123456789012:root" }),
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-other-account/runs/*",
            )),
            refused: false,
        },
        PolicyCase {
            case: "a policy that allows the write under the configured prefix",
            name: "export-allowed",
            bucket: "nova-act-allowed",
            region: REGION,
            prefix: Some("runs"),
            policy: Some(policy(
                "Allow",
                json!({ "Service": SERVICE_PRINCIPAL }),
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-allowed/runs/*",
            )),
            refused: false,
        },
        PolicyCase {
            case: "a bucket carrying no policy at all",
            name: "export-no-policy",
            bucket: "nova-act-no-policy",
            region: REGION,
            prefix: Some("runs"),
            policy: None,
            refused: false,
        },
    ]
}

/// RULE: a create whose export destination's own bucket policy explicitly denies this service
/// the write under the configured prefix is refused 400 as an invalid export bucket and stores
/// nothing; one the policies in force do not deny is created and reads its destination back.
#[tokio::test]
async fn an_export_destination_whose_policy_denies_the_write_is_refused_before_anything_is_stored()
{
    let harness = Harness::new();

    for case in policy_cases() {
        harness.create_bucket(case.bucket, case.region).await;
        if let Some(document) = &case.policy {
            harness
                .put_bucket_policy(case.bucket, case.region, document)
                .await;
        }

        let mut export = json!({ "s3BucketName": case.bucket });
        if let Some(prefix) = case.prefix {
            export["s3KeyPrefix"] = json!(prefix);
        }
        let reply = harness
            .create(json!({
                "name": case.name,
                "description": "exporting",
                "exportConfig": export.clone(),
            }))
            .await;

        if case.refused {
            assert_eq!(
                reply.status, 400,
                "case {:?}: expected HTTP 400, got {} {}",
                case.case, reply.status, reply.body
            );
            assert_eq!(
                reply.body["__type"], "ValidationException",
                "case {:?}: expected ValidationException, got {}",
                case.case, reply.body
            );
            let error_type = reply.error_type.clone().unwrap_or_default();
            assert!(
                error_type.starts_with("ValidationException"),
                "case {:?}: expected the x-amzn-errortype header to name \
                 ValidationException, got {error_type:?}",
                case.case
            );
            assert_eq!(
                reply.body["message"],
                export_bucket_message(case.bucket),
                "case {:?}: expected the refusal to name the bucket and the account, got {}",
                case.case, reply.body
            );
            assert_eq!(
                reply.body["fieldList"][0]["name"], "exportConfig.s3BucketName",
                "case {:?}: the refusal names the member to fix, got {}",
                case.case, reply.body
            );

            // Refused BEFORE anything was stored: the definition does not exist.
            let read = harness.get(case.name).await;
            assert_eq!(
                read.status, 404,
                "case {:?}: a refused create must leave no definition behind, got {} {}",
                case.case, read.status, read.body
            );
        } else {
            assert_eq!(
                reply.status, 201,
                "case {:?}: expected HTTP 201, got {} {}",
                case.case, reply.status, reply.body
            );
            assert_eq!(
                reply.body["status"], "ACTIVE",
                "case {:?}: the create reports the stored status, got {}",
                case.case, reply.body
            );

            // Round trip: the destination the create accepted is the one the record reports.
            let read = harness.get(case.name).await;
            assert_eq!(
                read.status, 200,
                "case {:?}: the definition must resolve, got {} {}",
                case.case, read.status, read.body
            );
            assert_eq!(
                read.body["exportConfig"], export,
                "case {:?}: the stored export configuration is reported, got {}",
                case.case, read.body
            );
        }
    }
}

/// RULE, continued: the decision is taken from the document in force AT THE CALL — a deny
/// attached after a create refuses the next create, and replacing it lifts the refusal again.
#[tokio::test]
async fn the_decision_follows_the_document_the_destination_carries_at_the_call() {
    let harness = Harness::new();
    let bucket = "nova-act-policy-lifecycle";
    let prefix = "exports/workflow-data";
    harness.create_bucket(bucket, REGION).await;

    let body = |name: &str| {
        json!({
            "name": name,
            "exportConfig": { "s3BucketName": bucket, "s3KeyPrefix": prefix },
        })
    };

    // No policy in force: the destination is accepted.
    let first = harness.create(body("lifecycle-before")).await;
    assert_eq!(
        first.status, 201,
        "case no policy in force: expected HTTP 201, got {} {}",
        first.status, first.body
    );

    // The account attaches a deny of exactly that prefix.
    harness
        .put_bucket_policy(
            bucket,
            REGION,
            &policy(
                "Deny",
                json!("*"),
                EXPORT_WRITE_ACTION,
                &format!("arn:aws:s3:::{bucket}/{prefix}/*"),
            ),
        )
        .await;
    let refused = harness.create(body("lifecycle-denied")).await;
    assert_eq!(
        refused.status, 400,
        "case the deny is in force: expected HTTP 400, got {} {}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.body["message"],
        export_bucket_message(bucket),
        "case the deny is in force: expected the export-bucket refusal, got {}",
        refused.body
    );

    // And the account replaces it with a document that says nothing about the write.
    harness
        .put_bucket_policy(
            bucket,
            REGION,
            &policy(
                "Deny",
                json!("*"),
                "s3:DeleteObject",
                &format!("arn:aws:s3:::{bucket}/{prefix}/*"),
            ),
        )
        .await;
    let again = harness.create(body("lifecycle-after")).await;
    assert_eq!(
        again.status, 201,
        "case the deny was replaced: expected HTTP 201, got {} {}",
        again.status, again.body
    );
    let read = harness.get("lifecycle-after").await;
    assert_eq!(
        read.body["exportConfig"],
        json!({ "s3BucketName": bucket, "s3KeyPrefix": prefix }),
        "case the deny was replaced: the stored destination is reported, got {}",
        read.body
    );
}
