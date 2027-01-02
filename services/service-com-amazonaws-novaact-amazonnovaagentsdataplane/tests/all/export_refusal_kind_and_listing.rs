// SPDX-License-Identifier: CC0-1.0

//! Which refusal a closed export destination earns, and that an accepted definition is
//! enumerated.
//!
//! TWO rules are under test here, both of `CreateWorkflowDefinition` and the listing beside it:
//!
//! 1. a destination this service cannot VALIDATE is an invalid value of the member that named
//!    it — HTTP 400 `ValidationException` keyed by `exportConfig.s3BucketName`, naming the
//!    bucket and that it must exist, be accessible and be owned by the calling account — and a
//!    bucket whose OWN policy explicitly denies the export write is such a destination, exactly
//!    as a name no bucket stands under is: an explicit deny overrides every allow, so nothing
//!    this service asks of that bucket is admitted and, to the caller, it is not accessible.
//!    What the CALLER's own identity documents withhold is the other failure and is refused 403
//!    (`export_object_written`), so this suite's destinations are closed by the bucket alone.
//! 2. a definition whose create was ACCEPTED is a live resource, so its name appears in
//!    `workflowDefinitionSummaries[].workflowDefinitionName` on the pages
//!    `ListWorkflowDefinitions` returns until it is deleted — whatever page size the caller
//!    pages with — while a create that was refused leaves no name behind.
//!
//! The rows span what the rules generalise over: which place the bucket's policy closes (a deep
//! path, one component, every object of the bucket), whether the create's own prefix falls under
//! it, how many definitions the store holds, and the page size the listing is paged with.
//!
//! Amazon S3 is mounted beside this service on ONE engine, exactly as the assembled router
//! mounts them: every bucket, every policy and the caller's own write attempt go through S3's
//! own front door, so what closes a destination is the document S3 holds.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_novaact_amazonnovaagentsdataplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for and every bucket is created in.
const REGION: &str = "us-east-1";

/// The Amazon S3 action an export write is decided for.
const EXPORT_WRITE_ACTION: &str = "s3:PutObject";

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
        // read for the routing key and for which identity a write is decided for.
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

    /// One `ListWorkflowDefinitions` call: `maxResults` and `nextToken` are `@httpQuery`
    /// members, `sortOrder` travels in the body.
    async fn list(&self, max_results: Option<i64>, next_token: Option<&str>) -> Reply {
        let mut query: Vec<String> = Vec::new();
        if let Some(max_results) = max_results {
            query.push(format!("maxResults={max_results}"));
        }
        if let Some(token) = next_token {
            query.push(format!("nextToken={token}"));
        }
        let path = if query.is_empty() {
            "/workflow-definitions".to_string()
        } else {
            format!("/workflow-definitions?{}", query.join("&"))
        };
        self.call("POST", &path, Some(json!({}))).await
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

    /// One request to Amazon S3's front door, path-style at `REGION`'s endpoint.
    async fn s3(&self, method: &str, path: &str, body: &str) -> (u16, String) {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.{REGION}.amazonaws.com/{path}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("content-type", "application/xml")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/s3/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(body.to_string()))
            .expect("valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        (status, text)
    }

    /// `CreateBucket` through Amazon S3 itself.
    async fn create_bucket(&self, bucket: &str) {
        let (status, body) = self.s3("PUT", bucket, "").await;
        assert_eq!(
            status, 200,
            "bucket {bucket}: expected CreateBucket to answer 200, got {status} {body}"
        );
    }

    /// `PutBucketPolicy` through Amazon S3 itself.
    async fn put_bucket_policy(&self, bucket: &str, document: &Value) {
        let (status, body) = self
            .s3("PUT", &format!("{bucket}?policy"), &document.to_string())
            .await;
        assert_eq!(
            status, 204,
            "bucket {bucket}: expected PutBucketPolicy to answer 204, got {status} {body}"
        );
    }
}

/// A one-statement bucket policy denying `action` on `resource` to every principal.
fn deny(action: &str, resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": "*",
            "Action": action,
            "Resource": resource,
        }],
    })
}

/// The refusal text a destination this service could not validate answers with: the bucket the
/// caller named and the account the call was made for.
fn export_bucket_message(bucket: &str) -> String {
    format!(
        "Failed to validate export bucket '{bucket}'. Ensure the bucket exists, is \
         accessible, and is owned by the calling account ({}).",
        engine::emulator_account_id()
    )
}

/// The `workflowDefinitionName` of every summary in one page, in the order the page carries
/// them.
fn page_names(body: &Value) -> Vec<String> {
    body["workflowDefinitionSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("workflowDefinitionSummaries must be a list in {body}"))
        .iter()
        .map(|summary| {
            summary["workflowDefinitionName"]
                .as_str()
                .unwrap_or_else(|| panic!("a summary carries its name in {summary}"))
                .to_string()
        })
        .collect()
}

/// Page the whole listing with `max_results` as the page size, answering every name it
/// reported.
async fn drain(harness: &Harness, label: &str, max_results: Option<i64>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    // One page more than the definitions this suite creates: a listing that does not
    // terminate is a bug, not something to loop forever on.
    for page in 0..16 {
        let reply = harness.list(max_results, token.as_deref()).await;
        assert_eq!(
            reply.status, 200,
            "case {label}: page {page} expected HTTP 200, got {} {}",
            reply.status, reply.body
        );
        names.extend(page_names(&reply.body));
        match reply.body["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return names,
        }
    }
    panic!("case {label}: the listing never ended, collected {names:?}");
}

/// RULE 2, over the wire FORMS a listing request takes: the definitions the store holds are
/// reported whether the request carries a body at all, carries the empty JSON object, names a
/// page size, names an order, or is addressed by its absolute endpoint URL — the operation
/// reads the store, not the shape of the request that asked for it.
#[tokio::test]
async fn the_listing_reports_the_stored_definitions_in_every_wire_form() {
    let harness = Harness::new();
    for name in ["form-one", "form-two"] {
        let created = harness.create(json!({ "name": name })).await;
        assert_eq!(
            created.status, 201,
            "case create {name:?}: expected HTTP 201, got {} {}",
            created.status, created.body
        );
    }

    /// One wire form of a listing request: how it is addressed, what it carries, and how it
    /// declares what it carries.
    struct Form {
        case: &'static str,
        method: &'static str,
        /// The path or the absolute endpoint URL the request is addressed to.
        target: String,
        body: Vec<u8>,
        /// The content type the request declares, or `None` for a request that declares none.
        content_type: Option<&'static str>,
    }

    let forms: Vec<Form> = vec![
        Form {
            case: "the empty JSON object",
            method: "POST",
            target: "/workflow-definitions".to_string(),
            body: b"{}".to_vec(),
            content_type: Some("application/json"),
        },
        Form {
            case: "no body at all",
            method: "POST",
            target: "/workflow-definitions".to_string(),
            body: Vec::new(),
            content_type: Some("application/json"),
        },
        Form {
            case: "no body and no content type",
            method: "POST",
            target: "/workflow-definitions".to_string(),
            body: Vec::new(),
            content_type: None,
        },
        Form {
            case: "the empty JSON object with no content type",
            method: "POST",
            target: "/workflow-definitions".to_string(),
            body: b"{}".to_vec(),
            content_type: None,
        },
        Form {
            case: "a page size, with no body",
            method: "POST",
            target: "/workflow-definitions?maxResults=100".to_string(),
            body: Vec::new(),
            content_type: Some("application/json"),
        },
        Form {
            case: "a trailing separator on the collection",
            method: "POST",
            target: "/workflow-definitions/".to_string(),
            body: b"{}".to_vec(),
            content_type: Some("application/json"),
        },
        Form {
            case: "an order in the body",
            method: "POST",
            target: "/workflow-definitions".to_string(),
            body: br#"{"sortOrder":"Descending"}"#.to_vec(),
            content_type: Some("application/json"),
        },
        Form {
            case: "the absolute endpoint URL",
            method: "POST",
            target: format!("https://nova-act.{REGION}.amazonaws.com/workflow-definitions"),
            body: b"{}".to_vec(),
            content_type: Some("application/json"),
        },
    ];

    for form in forms {
        let Form {
            case,
            method,
            target,
            body,
            content_type,
        } = form;
        let mut builder = http::Request::builder()
            .method(method)
            .uri(&target)
            .header("host", format!("nova-act.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20240101/{REGION}/nova-act/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            );
        if let Some(content_type) = content_type {
            builder = builder.header("content-type", content_type);
        }
        let request = builder.body(Bytes::from(body)).expect("valid request");
        let response = harness.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} {parsed}"
        );
        let mut listed = page_names(&parsed);
        listed.sort();
        assert_eq!(
            listed,
            vec!["form-one".to_string(), "form-two".to_string()],
            "case {case:?}: every stored definition must be reported, got {parsed}"
        );
    }
}

/// RULE: every `s3KeyPrefix` the model admits is accepted and reads back, and every value
/// outside its published constraints is refused — so a create is judged by the member's own
/// `@pattern`/`@length` and not by some narrower reading of it.
///
/// `WorkflowExportConfig$s3KeyPrefix` is `@length(1..100)` with
/// `^[a-zA-Z0-9!\-_.*'()]+(?:/[a-zA-Z0-9!\-_.*'()]+)*$`
/// (`smithy_query(query="shape",shape="WorkflowExportConfig")`), so the rows below span the
/// forms that pattern admits — one component, a deep path, every punctuation character in its
/// class, and the length bounds — and the forms just outside it.
#[tokio::test]
async fn every_export_prefix_the_model_admits_is_accepted() {
    let harness = Harness::new();
    let bucket = "nova-act-prefix-forms";
    harness.create_bucket(bucket).await;

    // (case, the configured prefix, whether the model admits it)
    let rows: &[(&str, &str, bool)] = &[
        ("one component", "exports", true),
        ("a deep path", "exports/workflow-data", true),
        ("three components", "a/b/c", true),
        ("digits and hyphens", "sim2real-nvok816fd60d493f", true),
        ("a dot", "out.d", true),
        ("an underscore", "out_d", true),
        ("the punctuation the class admits", "a!b-c_d.e*f'g(h)", true),
        ("the shortest prefix", "a", true),
        ("the longest prefix", &["x"; 100].concat(), true),
        ("a trailing separator", "exports/", false),
        ("a leading separator", "/exports", false),
        ("an empty component", "a//b", false),
        ("a space", "a b", false),
        ("one past the longest prefix", &["x"; 101].concat(), false),
    ];

    for (index, (case, prefix, admitted)) in rows.iter().enumerate() {
        let name = format!("prefix-form-{index}");
        let reply = harness
            .create(json!({
                "name": name,
                "exportConfig": { "s3BucketName": bucket, "s3KeyPrefix": prefix },
            }))
            .await;
        if *admitted {
            assert_eq!(
                reply.status, 201,
                "case {case:?} ({prefix:?}): a prefix the model admits must be accepted, got {} {}",
                reply.status, reply.body
            );
            let read = harness.get(&name).await;
            assert_eq!(
                read.body["exportConfig"]["s3KeyPrefix"],
                json!(prefix),
                "case {case:?}: the stored prefix is reported, got {}",
                read.body
            );
        } else {
            assert_eq!(
                reply.status, 400,
                "case {case:?} ({prefix:?}): a prefix outside the model's constraints must be \
                 refused, got {} {}",
                reply.status, reply.body
            );
        }
    }
}

/// One row: the place the destination's own policy closes, and the place the create configures.
struct ClosedCase {
    case: &'static str,
    /// The definition's name, so each row reads its own record back.
    name: &'static str,
    /// The bucket the `exportConfig` names; one per row, so no row sees another's policy.
    bucket: &'static str,
    /// The Amazon S3 action and resource the bucket's policy denies, or `None` for a bucket
    /// carrying no policy at all.
    denied: Option<(&'static str, &'static str)>,
    /// The `s3KeyPrefix` the create configures, or `None` for a configuration carrying none.
    prefix: Option<&'static str>,
    /// Whether the create must be refused as an unvalidatable destination.
    refused: bool,
}

fn closed_cases() -> Vec<ClosedCase> {
    vec![
        ClosedCase {
            case: "the policy closes exactly the configured deep path",
            name: "closed-deep-path",
            bucket: "nova-act-closed-deep-path",
            denied: Some((
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-closed-deep-path/exports/workflow-data/*",
            )),
            prefix: Some("exports/workflow-data"),
            refused: true,
        },
        ClosedCase {
            case: "the policy closes the one component the create configures",
            name: "closed-one-component",
            bucket: "nova-act-closed-component",
            denied: Some((
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-closed-component/runs/*",
            )),
            prefix: Some("runs"),
            refused: true,
        },
        ClosedCase {
            case: "the policy closes every object of the bucket, no prefix configured",
            name: "closed-whole-bucket",
            bucket: "nova-act-closed-bucket",
            denied: Some((
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-closed-bucket/*",
            )),
            prefix: None,
            refused: true,
        },
        ClosedCase {
            case: "the policy closes every Amazon S3 action under the configured place",
            name: "closed-every-action",
            bucket: "nova-act-closed-every-action",
            denied: Some(("s3:*", "arn:aws:s3:::nova-act-closed-every-action/logs/*")),
            prefix: Some("logs"),
            refused: true,
        },
        ClosedCase {
            case: "the policy closes another place of the same bucket",
            name: "open-other-place",
            bucket: "nova-act-open-other-place",
            denied: Some((
                EXPORT_WRITE_ACTION,
                "arn:aws:s3:::nova-act-open-other-place/exports/elsewhere/*",
            )),
            prefix: Some("exports/workflow-data"),
            refused: false,
        },
        ClosedCase {
            case: "the policy closes another action under the configured place",
            name: "open-other-action",
            bucket: "nova-act-open-other-action",
            denied: Some((
                "s3:GetObject",
                "arn:aws:s3:::nova-act-open-other-action/runs/*",
            )),
            prefix: Some("runs"),
            refused: false,
        },
        ClosedCase {
            case: "a bucket carrying no policy at all",
            name: "open-no-policy",
            bucket: "nova-act-open-no-policy",
            denied: None,
            prefix: Some("runs"),
            refused: false,
        },
    ]
}

/// RULE 1: a create whose export destination the bucket's own policy closes is refused as an
/// invalid export bucket — HTTP 400 `ValidationException` naming `exportConfig.s3BucketName`,
/// in the sentence a destination this service could not validate is refused with — and stores
/// nothing; a destination that policy does not close is accepted and reads back.
#[tokio::test]
async fn a_destination_its_own_policy_closes_is_refused_as_an_invalid_export_bucket() {
    let harness = Harness::new();

    for case in closed_cases() {
        harness.create_bucket(case.bucket).await;
        if let Some((action, resource)) = case.denied {
            harness
                .put_bucket_policy(case.bucket, &deny(action, resource))
                .await;
        }

        let mut export = json!({ "s3BucketName": case.bucket });
        if let Some(prefix) = case.prefix {
            export["s3KeyPrefix"] = json!(prefix);
        }
        let reply = harness
            .create(json!({ "name": case.name, "exportConfig": export.clone() }))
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
                "case {:?}: expected the x-amzn-errortype header to name ValidationException, \
                 got {error_type:?}",
                case.case
            );
            assert_eq!(
                reply.body["message"],
                export_bucket_message(case.bucket),
                "case {:?}: expected the refusal to name the bucket and the account, got {}",
                case.case, reply.body
            );
            assert_eq!(
                reply.body["reason"], "FieldValidationFailed",
                "case {:?}: the refusal reports which class of validation failed, got {}",
                case.case, reply.body
            );
            assert_eq!(
                reply.body["fieldList"][0]["name"], "exportConfig.s3BucketName",
                "case {:?}: the refusal names the member to fix, got {}",
                case.case, reply.body
            );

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

    // RULE 2 over the same store: exactly the names whose create was ACCEPTED are enumerated,
    // whatever page size the caller pages with.
    let expected: Vec<String> = closed_cases()
        .iter()
        .filter(|case| !case.refused)
        .map(|case| case.name.to_string())
        .collect();
    for max_results in [None, Some(1), Some(2), Some(100)] {
        let label = format!("page size {max_results:?}");
        let mut listed = drain(&harness, &label, max_results).await;
        listed.sort();
        let mut wanted = expected.clone();
        wanted.sort();
        assert_eq!(
            listed, wanted,
            "case {label}: the listing must report exactly the accepted definitions, got \
             {listed:?}"
        );
    }
}

/// RULE 2: a definition `CreateWorkflowDefinition` accepted is enumerated by
/// `ListWorkflowDefinitions` — on the pages it returns, at every page size — while the name of
/// a create the same bucket's policy refused is enumerated nowhere.
///
/// This is the recorded scenario end to end: one bucket whose policy denies the export write
/// under one place, the caller's own write under that place refused by Amazon S3 itself, a
/// create naming an open place beside it, and a create naming the closed one.
#[tokio::test]
async fn an_accepted_definition_is_enumerated_and_a_refused_one_is_not() {
    let harness = Harness::new();
    let bucket = "nova-act-deny-on-prefix";
    let closed = "closed-place";
    let open = "open-place";
    harness.create_bucket(bucket).await;
    harness
        .put_bucket_policy(
            bucket,
            &deny(
                EXPORT_WRITE_ACTION,
                &format!("arn:aws:s3:::{bucket}/{closed}/*"),
            ),
        )
        .await;

    // The caller's OWN write under the closed place is refused by Amazon S3 itself, which is
    // what makes the document in force real rather than something this suite asserted.
    let (status, body) = harness
        .s3("PUT", &format!("{bucket}/{closed}/probe"), "probe")
        .await;
    assert_eq!(
        status, 403,
        "the caller's own write under the closed place must be refused, got {status} {body}"
    );

    // The control create names the open place beside it: nothing closes that destination.
    let control = harness
        .create(json!({
            "name": "control-definition",
            "exportConfig": { "s3BucketName": bucket, "s3KeyPrefix": open },
        }))
        .await;
    assert_eq!(
        control.status, 201,
        "the control create must be accepted, got {} {}",
        control.status, control.body
    );

    // And the create naming the closed place is refused for that destination.
    let refused = harness
        .create(json!({
            "name": "refused-definition",
            "exportConfig": { "s3BucketName": bucket, "s3KeyPrefix": closed },
        }))
        .await;
    assert_eq!(
        refused.status, 400,
        "the closed destination must be refused 400, got {} {}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.body["message"],
        export_bucket_message(bucket),
        "the closed destination must be refused as an unvalidatable bucket, got {}",
        refused.body
    );

    // A second accepted definition, so the listing is paged over more than one page at the
    // smallest page size.
    let second = harness
        .create(json!({ "name": "control-definition-2" }))
        .await;
    assert_eq!(
        second.status, 201,
        "the second create must be accepted, got {} {}",
        second.status, second.body
    );

    for max_results in [None, Some(1), Some(2), Some(100)] {
        let label = format!("page size {max_results:?}");
        let listed = drain(&harness, &label, max_results).await;
        for name in ["control-definition", "control-definition-2"] {
            assert!(
                listed.contains(&name.to_string()),
                "case {label}: the accepted definition {name:?} must be listed, got {listed:?}"
            );
        }
        assert!(
            !listed.contains(&"refused-definition".to_string()),
            "case {label}: the refused create must leave no name behind, got {listed:?}"
        );
    }
}
