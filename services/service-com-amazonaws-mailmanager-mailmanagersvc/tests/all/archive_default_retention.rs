// SPDX-License-Identifier: CC0-1.0

//! What an archive is retained for when its create named no retention, end to end over the
//! wire.
//!
//! RULE: `CreateArchiveRequest$Retention` is optional and the model declares no `@default` for
//! it, while `GetArchiveResponse$Retention` is **required** — so the SERVICE applies a
//! retention period to an archive created without one, and a read reports it. A create that
//! DOES name a retention is stored as submitted, so the applied period is only ever what fills
//! an absent member.
//!
//! Every assertion goes through the real request path — `MultiServiceRouter::dispatch` with
//! `awsJson1_0` bodies, `POST /` and `X-Amz-Target: MailManagerSvc.<Operation>` — so what it
//! pins is the emulator's HTTP behaviour, not an internal helper.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The `RetentionPeriod` a read reports for an archive whose create named none: recorded
/// behaviour, read from the `GetArchive` answer for such an archive in the wire corpus
/// `simparity-wire-aws-v1`. One of the values the model's `RetentionPeriod` enum declares
/// (`smithy_query(query="shape",shape="RetentionPeriod")`), asserted here as the wire value
/// rather than read back out of the implementation.
const APPLIED_RETENTION_PERIOD: &str = "SIX_MONTHS";

/// The region the test signs for.
const REGION: &str = "eu-west-1";

/// One emulator holding one MailManager service on one shared engine.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below is
        // not this process's signing key.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and return `(http status, parsed body)`.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            // A signed SDK request routes by its SigV4 credential scope, whose 4th field is
            // this service's signing name (`ses`) and whose 3rd is the region.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            json!({})
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create an archive from `body` and read it back, answering its `GetArchive` body.
    async fn create_then_read(&self, case: &str, body: Value) -> Value {
        let (status, created) = self.call("CreateArchive", body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateArchive to answer 200, got {status} {created:?}"
        );
        let archive_id = created["ArchiveId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no ArchiveId in {created:?}"))
            .to_string();
        let (status, read) = self
            .call("GetArchive", json!({ "ArchiveId": archive_id }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetArchive to answer 200, got {status} {read:?}"
        );
        read
    }
}

/// RULE: an archive created without a `Retention` is reported with the retention period the
/// service applies to one, whatever else the create carried.
///
/// The rows span the other members a create may carry beside the absent one — a bare create, one
/// with tags, one carrying a `ClientToken` — so what they share is the absent member and not one
/// request's shape.
#[tokio::test]
async fn an_archive_created_without_a_retention_is_reported_with_the_applied_one() {
    let harness = Harness::new();

    let rows: [(&str, Value); 3] = [
        (
            "a bare create",
            json!({ "ArchiveName": "default-retention-bare" }),
        ),
        (
            "a create carrying tags",
            json!({
                "ArchiveName": "default-retention-tagged",
                "Tags": [{ "Key": "team", "Value": "mail" }],
            }),
        ),
        (
            "a create carrying a ClientToken",
            json!({ "ArchiveName": "default-retention-token", "ClientToken": "tok-default" }),
        ),
    ];

    for (case, body) in rows {
        let read = harness.create_then_read(case, body).await;
        assert_eq!(
            read["Retention"]["RetentionPeriod"].as_str(),
            Some(APPLIED_RETENTION_PERIOD),
            "case {case:?}: unexpected retention for an archive created without one, got {read:?}"
        );
    }
}

/// RULE (the other side of it): a create that names a `Retention` keeps it — the applied default
/// fills an absent member and never replaces a submitted one.
///
/// The rows are `RetentionPeriod` values from the model's enum
/// (`smithy_query(query="shape",shape="RetentionPeriod")`), including ones that are NOT the
/// period the service applies by itself, so a handler that ignored the member could not pass.
#[tokio::test]
async fn a_create_that_names_a_retention_keeps_it() {
    let harness = Harness::new();

    for (index, period) in ["THREE_MONTHS", "TEN_YEARS", "PERMANENT"].into_iter().enumerate() {
        let case = format!("an explicit {period}");
        let read = harness
            .create_then_read(
                &case,
                json!({
                    "ArchiveName": format!("explicit-retention-{index}"),
                    "Retention": { "RetentionPeriod": period },
                }),
            )
            .await;
        assert_eq!(
            read["Retention"]["RetentionPeriod"].as_str(),
            Some(period),
            "case {case:?}: a submitted retention must be stored as submitted, got {read:?}"
        );
    }
}
