// SPDX-License-Identifier: CC0-1.0

//! The whole session a client spends on an account's metric attributions: create them, then
//! PAGE the listing of them to its end.
//!
//! RULE: `ListMetricAttributions` is a paginated listing, so a walk of it TERMINATES — each
//! page carries at most `maxResults` summaries, a page hands back a cursor only while
//! summaries remain beyond it, and the cursor resumes strictly AFTER the summary its page
//! ended on. An account holding N attributions therefore walks in exactly ceil(N / page size)
//! pages at every page size the member's range admits, reporting every attribution exactly
//! once, and a page size outside that range is refused before any page is served.
//!
//! The session below is the one a client drives end to end: the role the reports are written
//! under, the schema, one dataset group per attribution with its interactions dataset, the
//! attributions themselves, each read back ACTIVE, and only then the walks — so the listing is
//! graded where a client reaches it rather than in isolation.
//!
//! Every case drives the production `MultiServiceRouter` with the Personalize control plane
//! (awsJson1_1, `POST /` with `X-Amz-Target: AmazonPersonalize.<Operation>`) and IAM mounted on
//! ONE shared engine, so what is asserted is what a signing AWS client would see — routing,
//! deserialization, constraint validation, the handler and serialization included.
//!
//! The suite lives beside the handler rather than under `tests/`, the way this crate's other
//! router-driven suites do (`src/state/metric_attribution_output.rs`,
//! `src/ops/tag_resource/tag_writes_reach_the_next_read.rs`): this crate declares each
//! integration suite by hand in `tests/all.rs`, a file a fix may not edit.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ::serde_json::{json, Map, Value};
use ::smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The region every request is signed for, and every minted ARN is scoped to.
const REGION: &str = "us-east-1";

/// The service principal a role has to trust for Amazon Personalize to act as it.
const PERSONALIZE: &str = "personalize.amazonaws.com";

/// The permission a metric attribution's role carries when its reports go to Amazon CloudWatch
/// rather than to a bucket — "you can view reports in Amazon CloudWatch or Amazon S3"
/// (`smithy_query(query="doc", shape="MetricAttribution")`).
const CLOUDWATCH_WRITE_ACTION: &str = "cloudwatch:PutMetricData";

/// The one status an `awsJson1_1` service puts on a client error, whatever `@httpError` the
/// error shape declares (the rule `tests/all/client_error_status.rs` states for this service).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The error code an input outside a modelled constraint is refused with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The terminal status of a created attribution.
const STATUS_ACTIVE: &str = "ACTIVE";

/// The statuses a create of this service reports while its work is still outstanding.
/// Source: the model's own documentation for `CreateDatasetGroup` — "CREATE PENDING > CREATE
/// IN_PROGRESS > ACTIVE".
const NON_TERMINAL_CREATE_STATUSES: &[&str] = &["CREATE PENDING", "CREATE IN_PROGRESS"];

/// How long a read is polled for the status the clock owes a created resource before the case
/// calls it stuck. Far above anything this emulator takes, so it bounds a resource that never
/// settles and nothing else.
const ACTIVE_DEADLINE: Duration = Duration::from_secs(30);

/// The page sizes the listing admits, as one table: no `maxResults` at all, each published
/// bound of the member's range, and sizes between them.
///
/// Source: `smithy_query(query="operation", operation="ListMetricAttributions")` — `maxResults`
/// targets `MaxResults`, `@range` min 1 max 100.
const ADMITTED_PAGE_SIZES: &[Option<i64>] = &[None, Some(1), Some(2), Some(3), Some(100)];

/// The page sizes one past each published bound of that range, and one far outside each, which
/// no listing serves.
const REFUSED_PAGE_SIZES: &[(i64, &str)] = &[
    (0, "greater than or equal to 1"),
    (-1, "greater than or equal to 1"),
    (101, "less than or equal to 100"),
    (100_000, "less than or equal to 100"),
];

/// A ceiling on the pages ONE walk may take before the case calls the cursor stuck: a walk of N
/// attributions at page size S takes ceil(N / S) pages, so anything past that many is a cursor
/// that does not advance.
const MAX_PAGES: usize = 64;

/// The attributions this session creates: one per dataset group, since a dataset group holds at
/// most one. The names are not in ARN order, so the order the listing reports is the store's
/// own rather than the order the creates arrived in.
const ATTRIBUTIONS: &[&str] = &["session-c", "session-a", "session-b"];

/// One emulator: the Personalize control plane and IAM on ONE shared engine — which is what the
/// assembled router does, and IAM is where the role the reports are written under lives.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are verified by the emulator, never by a service; this suite is about
        // behaviour, so it signs with a fixed scope and verifies nothing.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            ::service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// The in-process transport every emulated service reaches another through.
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
                ::serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let parsed = if payload.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&payload).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create the IAM role Amazon Personalize writes the reports under: one trusting the
    /// service principal and allowed to add metrics to Amazon CloudWatch.
    async fn given_role(&self, name: &str) -> String {
        let iam = ::service_common::iam_client::iam_client_through(&self.callback(), REGION);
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
                "Action": CLOUDWATCH_WRITE_ACTION,
                "Resource": "*",
            }],
        })
        .to_string();
        iam.put_role_policy()
            .role_name(name)
            .policy_name("publish-metrics")
            .policy_document(grant)
            .send()
            .await
            .expect("IAM takes the role policy");
        created
            .role()
            .map(|role| role.arn().to_string())
            .expect("IAM answers the role it created")
    }

    /// Create an interactions schema and answer its ARN.
    async fn given_schema(&self, name: &str) -> String {
        let fields: Vec<Value> = crate::state::required_schema_fields("Interactions")
            .expect("Interactions is a dataset type this service knows")
            .iter()
            .map(|field| json!({ "name": field.to_ascii_uppercase(), "type": "string" }))
            .collect();
        let document = json!({
            "type": "record",
            "name": "Interactions",
            "namespace": "com.amazonaws.personalize.schema",
            "fields": fields,
            "version": "1.0",
        })
        .to_string();
        let (status, body) = self
            .call("CreateSchema", json!({ "name": name, "schema": document }))
            .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected CreateSchema to answer 200, got {status} {body:?}"
        );
        body["schemaArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: expected a schemaArn, got {body:?}"))
            .to_string()
    }

    /// Create a dataset group, read it back ACTIVE, and answer its ARN.
    async fn given_dataset_group(&self, name: &str) -> String {
        let (status, body) = self.call("CreateDatasetGroup", json!({ "name": name })).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected CreateDatasetGroup to answer 200, got {status} {body:?}"
        );
        let arn = body["datasetGroupArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: expected a datasetGroupArn, got {body:?}"))
            .to_string();
        self.await_active(
            "DescribeDatasetGroup",
            "datasetGroupArn",
            "datasetGroup",
            &arn,
            name,
        )
        .await;
        arn
    }

    /// Create the group's interactions dataset and read it back ACTIVE.
    async fn given_dataset(&self, group: &str, schema: &str, name: &str) -> String {
        let (status, body) = self
            .call(
                "CreateDataset",
                json!({
                    "name": name,
                    "schemaArn": schema,
                    "datasetGroupArn": group,
                    "datasetType": "Interactions",
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected CreateDataset to answer 200, got {status} {body:?}"
        );
        let arn = body["datasetArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: expected a datasetArn, got {body:?}"))
            .to_string();
        self.await_active("DescribeDataset", "datasetArn", "dataset", &arn, name)
            .await;
        arn
    }

    /// Create one metric attribution of `group` whose reports go to Amazon CloudWatch under
    /// `role`, read it back ACTIVE, and answer the ARN the create minted.
    async fn given_attribution(&self, name: &str, group: &str, role: &str) -> String {
        let (status, body) = self
            .call(
                "CreateMetricAttribution",
                json!({
                    "name": name,
                    "datasetGroupArn": group,
                    "metrics": [{
                        "eventType": "click",
                        "metricName": "CLICKS",
                        "expression": "SAMPLECOUNT()",
                    }],
                    "metricsOutputConfig": { "roleArn": role },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected CreateMetricAttribution to answer 200, got {status} {body:?}"
        );
        let arn = body["metricAttributionArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {name:?}: expected a metricAttributionArn, got {body:?}")
            })
            .to_string();
        let described = self
            .await_active(
                "DescribeMetricAttribution",
                "metricAttributionArn",
                "metricAttribution",
                &arn,
                name,
            )
            .await;
        // The configuration is read back as it was created: the reports of this attribution go
        // to Amazon CloudWatch under the role the request named, and no destination was asked
        // for, so none is reported.
        assert_eq!(
            described["metricsOutputConfig"]["roleArn"].as_str(),
            Some(role),
            "case {name:?}: expected the role the create named, got {described:?}"
        );
        assert!(
            described["metricsOutputConfig"]["s3DataDestination"].is_null(),
            "case {name:?}: expected no destination on a CloudWatch configuration, got \
             {described:?}"
        );
        arn
    }

    /// Poll one read until the resource it reports carries the status the clock owes it, and
    /// answer that resource.
    ///
    /// The wait is for the CONDITION rather than for a span: a create of this emulator finishes
    /// its own work before it answers, so the first read already reports `ACTIVE`, and any
    /// status seen before then still has to be one of the documented transient ones.
    async fn await_active(
        &self,
        operation: &str,
        arn_member: &str,
        resource_member: &str,
        arn: &str,
        case: &str,
    ) -> Value {
        let deadline = Instant::now() + ACTIVE_DEADLINE;
        loop {
            let (status, body) = self
                .call(operation, json!({ arn_member: arn }))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected {operation} to answer 200, got {status} {body:?}"
            );
            let resource = body[resource_member].clone();
            let reported = resource["status"].as_str().unwrap_or_default().to_string();
            if reported == STATUS_ACTIVE {
                return resource;
            }
            assert!(
                NON_TERMINAL_CREATE_STATUSES.contains(&reported.as_str()),
                "case {case:?}: expected {operation} to report {STATUS_ACTIVE} or one of \
                 {NON_TERMINAL_CREATE_STATUSES:?}, got {reported:?} in {body:?}"
            );
            assert!(
                Instant::now() < deadline,
                "case {case:?}: {operation} never reported {STATUS_ACTIVE}, last status \
                 {reported:?}"
            );
        }
    }
}

/// Walk one listing to its end, answering the ARNs it reported in the order it reported them
/// and how many pages the walk took.
///
/// Every page is checked against what the request asked for — a served status, a list, no more
/// entries than the page size, and the terminal status on each summary — and the walk is
/// bounded, so a cursor that never ends fails the case instead of hanging it.
async fn walk(
    emulator: &Emulator,
    dataset_group_arn: Option<&str>,
    max_results: Option<i64>,
    case: &str,
) -> (Vec<String>, usize) {
    let mut reported: Vec<String> = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut request = Map::new();
        if let Some(group) = dataset_group_arn {
            request.insert("datasetGroupArn".to_string(), json!(group));
        }
        if let Some(size) = max_results {
            request.insert("maxResults".to_string(), json!(size));
        }
        if let Some(token) = cursor.as_deref() {
            request.insert("nextToken".to_string(), json!(token));
        }
        let (status, body) = emulator
            .call("ListMetricAttributions", Value::Object(request))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected page {pages} to answer 200, got {status} {body:?}"
        );
        let page = body["metricAttributions"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a list, got {body:?}"))
            .clone();
        if let Some(size) = max_results {
            assert!(
                page.len() as i64 <= size,
                "case {case:?}: expected at most {size} entries in page {pages}, got {}",
                page.len()
            );
        }
        for entry in &page {
            assert_eq!(
                entry["status"].as_str(),
                Some(STATUS_ACTIVE),
                "case {case:?}: expected the status the clock owes each summary, got {entry:?}"
            );
            reported.push(
                entry["metricAttributionArn"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a summary ARN, got {entry:?}"))
                    .to_string(),
            );
        }
        pages += 1;
        assert!(
            pages <= MAX_PAGES,
            "case {case:?}: expected the walk to end, got {pages} page(s) and a cursor still \
             offered"
        );
        match body["nextToken"].as_str() {
            Some(token) => cursor = Some(token.to_string()),
            None => return (reported, pages),
        }
    }
}

/// RULE (termination): a client that creates metric attributions and then pages their listing
/// to the end reaches that end — at every page size the member's range admits the walk takes
/// exactly ceil(N / size) pages, reports every attribution exactly once in the store's ARN
/// order, and the last page carries no cursor.
#[tokio::test]
async fn paging_the_listing_of_an_account_ends_at_every_page_size() {
    let emulator = Emulator::new();
    let role = emulator.given_role("SessionAttributionRole").await;
    let schema = emulator.given_schema("session-interactions").await;

    // One dataset group per attribution, each with the interactions dataset the recorded
    // session gives it, exactly as a client reaches the listing.
    let mut created: Vec<String> = Vec::new();
    let mut of_group: Vec<(String, String)> = Vec::new();
    for name in ATTRIBUTIONS {
        let group = emulator.given_dataset_group(&format!("{name}-group")).await;
        emulator
            .given_dataset(&group, &schema, &format!("{name}-interactions"))
            .await;
        let arn = emulator.given_attribution(name, &group, &role).await;
        created.push(arn.clone());
        of_group.push((group, arn));
    }
    created.sort();

    for size in ADMITTED_PAGE_SIZES {
        let case = format!("the whole account at maxResults {size:?}");
        let (reported, pages) = walk(&emulator, None, *size, &case).await;
        assert_eq!(
            reported, created,
            "case {case:?}: expected every created attribution exactly once, in ARN order"
        );
        let page_size = size.unwrap_or(100).max(1) as usize;
        let expected_pages = created.len().div_ceil(page_size);
        assert_eq!(
            pages, expected_pages,
            "case {case:?}: expected {expected_pages} page(s) for {} attribution(s), got {pages}",
            created.len()
        );
    }

    // Narrowed to one dataset group, at the same page sizes: a group holds one attribution, so
    // every walk of it is one page with no cursor at all.
    for (group, arn) in &of_group {
        for size in ADMITTED_PAGE_SIZES {
            let case = format!("{group} at maxResults {size:?}");
            let (reported, pages) = walk(&emulator, Some(group), *size, &case).await;
            assert_eq!(
                reported,
                vec![arn.clone()],
                "case {case:?}: expected exactly that group's own attribution"
            );
            assert_eq!(
                pages, 1,
                "case {case:?}: expected one page for one attribution, got {pages}"
            );
        }
    }

    // A dataset group this account holds no attribution for: this operation models no
    // missing-resource error, so the listing is served, reports nothing and offers no cursor.
    let empty = emulator.given_dataset_group("session-empty-group").await;
    let case = "a group holding no attribution";
    let (reported, pages) = walk(&emulator, Some(&empty), Some(1), case).await;
    assert!(
        reported.is_empty() && pages == 1,
        "case {case:?}: expected one empty page, got {pages} page(s) of {reported:?}"
    );
}

/// RULE (the cursor resumes AFTER its page): the cursor a page hands back resumes the listing
/// strictly after the summary that page ended on, so pages never overlap — and a cursor this
/// listing did not issue is refused rather than read as "from the start".
#[tokio::test]
async fn a_cursor_resumes_the_listing_after_the_summary_its_page_ended_on() {
    let emulator = Emulator::new();
    let role = emulator.given_role("CursorAttributionRole").await;
    let schema = emulator.given_schema("cursor-interactions").await;
    let mut created: Vec<String> = Vec::new();
    for name in ATTRIBUTIONS {
        let group = emulator
            .given_dataset_group(&format!("cursor-{name}-group"))
            .await;
        emulator
            .given_dataset(&group, &schema, &format!("cursor-{name}-interactions"))
            .await;
        created.push(emulator.given_attribution(&format!("cursor-{name}"), &group, &role).await);
    }
    created.sort();

    // Page one of the smallest page size, then the cursor it handed back: what follows is the
    // rest of the listing, with nothing repeated and nothing skipped.
    let (status, body) = emulator
        .call("ListMetricAttributions", json!({ "maxResults": 1 }))
        .await;
    assert_eq!(
        status, 200,
        "case \"the first page\": expected 200, got {status} {body:?}"
    );
    assert_eq!(
        body["metricAttributions"][0]["metricAttributionArn"].as_str(),
        Some(created[0].as_str()),
        "case \"the first page\": expected the first attribution in ARN order, got {body:?}"
    );
    let cursor = body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case \"the first page\": expected a cursor, got {body:?}"))
        .to_string();

    let (status, body) = emulator
        .call("ListMetricAttributions", json!({ "nextToken": cursor }))
        .await;
    assert_eq!(
        status, 200,
        "case \"the cursor's page\": expected 200, got {status} {body:?}"
    );
    let resumed: Vec<String> = body["metricAttributions"]
        .as_array()
        .unwrap_or_else(|| panic!("case \"the cursor's page\": expected a list, got {body:?}"))
        .iter()
        .map(|entry| {
            entry["metricAttributionArn"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        resumed,
        created[1..].to_vec(),
        "case \"the cursor's page\": expected the listing to resume after the first summary"
    );
    assert!(
        body["nextToken"].is_null(),
        "case \"the cursor's page\": expected no cursor past the last summary, got {body:?}"
    );

    // Every form of cursor this listing did not issue: ASCII the member's pattern admits that
    // decodes to no cursor of this listing, and a cursor a SIBLING listing issued.
    let (status, body) = emulator
        .call("ListSchemas", json!({ "maxResults": 1 }))
        .await;
    assert_eq!(
        status, 200,
        "case \"a sibling listing's page\": expected 200, got {status} {body:?}"
    );
    let mut refused: Vec<(&str, String)> = vec![
        ("an arbitrary string", "page-2".to_string()),
        ("an ARN pasted in raw", created[0].clone()),
        (
            "hex that decodes to no tagged key",
            "6e6f742d612d746f6b656e".to_string(),
        ),
    ];
    if let Some(sibling) = body["nextToken"].as_str() {
        refused.push(("another listing's cursor", sibling.to_string()));
    }
    for (case, cursor) in refused {
        let (status, body) = emulator
            .call("ListMetricAttributions", json!({ "nextToken": cursor }))
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body:?}"
        );
        assert_eq!(
            body["__type"].as_str(),
            Some("InvalidNextTokenException"),
            "case {case:?}: expected InvalidNextTokenException, got {body:?}"
        );
    }
}

/// RULE (the page size's own range): `maxResults` is modelled 1..100, so a request naming a
/// size outside it is refused with `ValidationException` and serves no page at all — the
/// sentence states the member and the bound it broke, and nothing else.
#[tokio::test]
async fn a_page_size_outside_the_modelled_range_serves_no_page() {
    let emulator = Emulator::new();
    let role = emulator.given_role("BoundsAttributionRole").await;
    let schema = emulator.given_schema("bounds-interactions").await;
    let group = emulator.given_dataset_group("bounds-group").await;
    emulator
        .given_dataset(&group, &schema, "bounds-interactions")
        .await;
    emulator.given_attribution("bounds-0", &group, &role).await;

    for (size, requirement) in REFUSED_PAGE_SIZES {
        let case = format!("maxResults {size}");
        let (status, body) = emulator
            .call("ListMetricAttributions", json!({ "maxResults": size }))
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body:?}"
        );
        assert!(
            body["__type"]
                .as_str()
                .unwrap_or_default()
                .contains(VALIDATION_EXCEPTION),
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {body:?}"
        );
        let expected = format!(
            "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: \
             Member must have value {requirement}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {body:?}"
        );
        assert!(
            body["metricAttributions"].is_null(),
            "case {case:?}: expected a refusal to serve no page, got {body:?}"
        );
    }

    // And the listing still serves the page sizes the range admits, after the refusals.
    let (reported, pages) = walk(&emulator, None, Some(1), "after the refusals").await;
    assert_eq!(
        (reported.len(), pages),
        (1, 1),
        "case \"after the refusals\": expected the one attribution in one page"
    );
}
