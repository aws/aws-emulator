// SPDX-License-Identifier: CC0-1.0

//! The notify-configuration plane of AWS End User Messaging SMS, end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rule under test: a create PERSISTS the resource it reports, and the paginated read
//! of that resource kind computes every page from the stored records — so each member a
//! describe reports is the one the create persisted, and walking the pages of a result set
//! with any page size concatenates to exactly the unpaged list, in one order, with nothing
//! skipped and nothing repeated.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::sync::Arc;
use std::time::{Duration, Instant};

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use smithy_server_runtime::MultiServiceRouter;

/// The region these tests sign for, so the ARNs under assertion are not the default one.
const REGION: &str = "eu-west-1";

/// The account id every emulated ARN carries.
const ACCOUNT_ID: &str = emulator_server::EMULATOR_ACCOUNT_ID;

/// How long this suite is willing to wait for a clock-owed transition to come due, and how
/// often it looks again. Generous: the suite waits for the CONDITION (the configuration's
/// status) rather than for a fixed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);

/// The `NotifyConfigurationStatus` a created configuration is in, and the one its review
/// finishes in (`smithy_query(query="shape",shape="NotifyConfigurationStatus")`).
const PENDING: &str = "PENDING";
const ACTIVE: &str = "ACTIVE";

/// The only `NotifyConfigurationUseCase` the model declares
/// (`smithy_query(query="shape",shape="NotifyConfigurationUseCase")`).
const CODE_VERIFICATION: &str = "CODE_VERIFICATION";

/// One emulator: the shared engine plus a router with only this service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests assert behaviour, not signatures; the emulator verifies signatures
        // itself and a service never checks them.
        router.set_request_authentication(false);
        router.register_service(sms_voice::EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and answer `(http status, parsed JSON body)`.
    async fn call(&self, operation: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("PinpointSMSVoiceV2.{operation}"))
            // The SigV4 credential scope is what routes the request to this service and
            // what names the region its ARNs carry.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation and require HTTP 200, reporting the body when it is not.
    async fn ok(&self, operation: &str, body: serde_json::Value) -> serde_json::Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// Create one notify configuration and answer the create's response.
    async fn create(&self, request: serde_json::Value) -> serde_json::Value {
        self.ok("CreateNotifyConfiguration", request).await
    }

    /// Describe notify configurations and answer the records of one page, in order.
    async fn describe(&self, request: serde_json::Value) -> (Vec<serde_json::Value>, Option<String>) {
        let described = self.ok("DescribeNotifyConfigurations", request).await;
        let records = described
            .get("NotifyConfigurations")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();
        let next = described
            .get("NextToken")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        (records, next)
    }
}

/// A string member of a response body.
fn member(body: &serde_json::Value, name: &str) -> String {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {name} in {body}"))
        .to_string()
}

/// The `NotifyConfigurationId`s of a page of records, in the order they were reported.
fn ids(records: &[serde_json::Value]) -> Vec<String> {
    records
        .iter()
        .map(|record| member(record, "NotifyConfigurationId"))
        .collect()
}

/// One create request, and what the configuration it persists must report.
#[derive(Debug, Clone, Copy)]
struct Case {
    /// What this row is called in every assertion message.
    case: &'static str,
    /// The display name, which `NotifyConfigurationDisplayName` bounds at 1..15
    /// characters of `^[A-Za-z0-9_ -]+$`.
    display_name: &'static str,
    /// The channels the configuration enables, at least one
    /// (`NotifyEnabledChannelsList`, `len 1..4`).
    channels: &'static [&'static str],
    /// The two-character ISO 3166-1 alpha-2 codes it enables, possibly none.
    countries: &'static [&'static str],
    /// The default template, when the request names one.
    template: Option<&'static str>,
    /// The pool, when the request names one — by id in some rows and by ARN in others.
    pool: Option<&'static str>,
    /// Whether the request asks for deletion protection.
    protected: bool,
    /// The tags the request carries, as `Key=Value` pairs.
    tags: &'static [&'static str],
}

/// The create requests this suite spans: the rule generalises over which optional members
/// a request carries, how many channels and countries it names, how a pool is addressed and
/// whether deletion protection and tags are asked for, so the rows differ along each.
const CASES: &[Case] = &[
    Case {
        case: "only the required members",
        display_name: "Verify",
        channels: &["SMS"],
        countries: &[],
        template: None,
        pool: None,
        protected: false,
        tags: &[],
    },
    Case {
        case: "two channels and three countries",
        display_name: "OTP Codes",
        channels: &["SMS", "VOICE"],
        countries: &["US", "CA", "GB"],
        template: None,
        pool: None,
        protected: false,
        tags: &[],
    },
    Case {
        case: "a default template and deletion protection",
        display_name: "Protected-1",
        channels: &["VOICE"],
        countries: &["DE"],
        template: Some("standard_otp-1"),
        pool: None,
        protected: true,
        tags: &[],
    },
    Case {
        case: "a pool named by id, and tags",
        display_name: "Pooled",
        channels: &["SMS"],
        countries: &[],
        template: None,
        pool: Some("pool-0123456789abcdef"),
        protected: false,
        tags: &["team=messaging", "tier=basic"],
    },
    Case {
        case: "a pool named by ARN",
        display_name: "Pooled by ARN",
        channels: &["SMS", "VOICE"],
        countries: &["FR", "ES"],
        template: None,
        pool: Some("arn:aws:sms-voice:eu-west-1:000000000000:pool/pool-fedcba9876543210"),
        protected: true,
        tags: &["owner=platform"],
    },
];

impl Case {
    /// This row as a `CreateNotifyConfiguration` request body. `attempt` makes the
    /// `ClientToken` unique, so repeated creates of one row are separate requests rather
    /// than idempotent replays.
    fn request(&self, attempt: usize) -> serde_json::Value {
        let mut request = serde_json::Map::new();
        request.insert(
            "DisplayName".to_string(),
            serde_json::Value::String(self.display_name.to_string()),
        );
        request.insert(
            "UseCase".to_string(),
            serde_json::Value::String(CODE_VERIFICATION.to_string()),
        );
        request.insert("EnabledChannels".to_string(), serde_json::json!(self.channels));
        if !self.countries.is_empty() {
            request.insert(
                "EnabledCountries".to_string(),
                serde_json::json!(self.countries),
            );
        }
        if let Some(template) = self.template {
            request.insert(
                "DefaultTemplateId".to_string(),
                serde_json::Value::String(template.to_string()),
            );
        }
        if let Some(pool) = self.pool {
            request.insert(
                "PoolId".to_string(),
                serde_json::Value::String(pool.to_string()),
            );
        }
        if self.protected {
            request.insert("DeletionProtectionEnabled".to_string(), serde_json::json!(true));
        }
        if !self.tags.is_empty() {
            let tags: Vec<serde_json::Value> = self
                .tags
                .iter()
                .map(|pair| {
                    let (key, value) = pair.split_once('=').expect("a Key=Value tag");
                    serde_json::json!({"Key": key, "Value": value})
                })
                .collect();
            request.insert("Tags".to_string(), serde_json::Value::Array(tags));
        }
        request.insert(
            "ClientToken".to_string(),
            serde_json::Value::String(format!("{}-{attempt}", self.display_name.replace(' ', "_"))),
        );
        serde_json::Value::Object(request)
    }

    /// The `PoolId` a read of this row's configuration reports: the pool's own identifier,
    /// whether the request named it by id or by ARN.
    fn expected_pool_id(&self) -> Option<String> {
        self.pool.map(|pool| {
            pool.rsplit('/')
                .next()
                .unwrap_or(pool)
                .to_string()
        })
    }
}

/// Assert that `record` reports everything `row` asked for.
fn assert_reports_row(row: &Case, record: &serde_json::Value, where_from: &str) {
    assert_eq!(
        member(record, "DisplayName"),
        row.display_name,
        "case {:?} ({where_from}): expected the persisted display name, got {record}",
        row.case
    );
    assert_eq!(
        member(record, "UseCase"),
        CODE_VERIFICATION,
        "case {:?} ({where_from}): expected the persisted use case, got {record}",
        row.case
    );
    assert_eq!(
        record.get("EnabledChannels").cloned(),
        Some(serde_json::json!(row.channels)),
        "case {:?} ({where_from}): expected the persisted channels, got {record}",
        row.case
    );
    assert_eq!(
        record.get("EnabledCountries").cloned(),
        (!row.countries.is_empty()).then(|| serde_json::json!(row.countries)),
        "case {:?} ({where_from}): expected the persisted countries, got {record}",
        row.case
    );
    assert_eq!(
        record
            .get("DefaultTemplateId")
            .and_then(serde_json::Value::as_str),
        row.template,
        "case {:?} ({where_from}): expected the persisted default template, got {record}",
        row.case
    );
    assert_eq!(
        record.get("PoolId").and_then(serde_json::Value::as_str),
        row.expected_pool_id().as_deref(),
        "case {:?} ({where_from}): expected the pool's own identifier, got {record}",
        row.case
    );
    assert_eq!(
        record
            .get("DeletionProtectionEnabled")
            .and_then(serde_json::Value::as_bool),
        Some(row.protected),
        "case {:?} ({where_from}): expected the persisted deletion-protection flag, got {record}",
        row.case
    );
    // A created configuration is at the basic tier and has asked for no upgrade.
    assert_eq!(
        (member(record, "Tier"), member(record, "TierUpgradeStatus")),
        ("BASIC".to_string(), "BASIC".to_string()),
        "case {:?} ({where_from}): expected the basic tier and no upgrade, got {record}",
        row.case
    );
    // Nothing rejects a configuration here, so none carries a rejection reason.
    assert!(
        record.get("RejectionReason").is_none(),
        "case {:?} ({where_from}): expected no rejection reason, got {record}",
        row.case
    );
    let created = record
        .get("CreatedTimestamp")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or_else(|| {
            panic!(
                "case {:?} ({where_from}): expected a CreatedTimestamp in {record}",
                row.case
            )
        });
    assert!(
        created > 0.0,
        "case {:?} ({where_from}): expected an epoch-seconds CreatedTimestamp, got {created}",
        row.case
    );
}

#[tokio::test]
async fn a_created_notify_configuration_is_reported_from_the_store() {
    for row in CASES {
        let emulator = Emulator::new();
        let created = emulator.create(row.request(0)).await;
        let id = member(&created, "NotifyConfigurationId");
        let arn = member(&created, "NotifyConfigurationArn");

        // The identifier is the service's to mint, and the ARN is built around it.
        assert!(
            id.starts_with("notify-"),
            "case {:?}: expected a minted NotifyConfigurationId, got {id:?}",
            row.case
        );
        assert_eq!(
            arn,
            format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:notify-configuration/{id}"),
            "case {:?}: expected the ARN to carry the resource type and the minted id, got {arn:?}",
            row.case
        );
        assert_eq!(
            member(&created, "Status"),
            PENDING,
            "case {:?}: expected a created configuration to be pending review, got {created}",
            row.case
        );
        assert_reports_row(row, &created, "the create");

        // Round trip: the describe reads the SAME record back, by id and by ARN.
        for selector in [id.clone(), arn.clone()] {
            let (records, next) = emulator
                .describe(serde_json::json!({"NotifyConfigurationIds": [selector.clone()]}))
                .await;
            assert_eq!(
                ids(&records),
                vec![id.clone()],
                "case {:?}: expected exactly the created configuration for {selector:?}, got {records:?}",
                row.case
            );
            assert!(
                next.is_none(),
                "case {:?}: expected no cursor for a single record, got {next:?}",
                row.case
            );
            assert_reports_row(row, &records[0], "the describe");
            assert_eq!(
                member(&records[0], "NotifyConfigurationArn"),
                arn,
                "case {:?}: expected the stored ARN, got {records:?}",
                row.case
            );
        }

        // The tags the create carried are the resource's tags, reported by the tag plane.
        let listed = emulator
            .ok("ListTagsForResource", serde_json::json!({"ResourceArn": arn}))
            .await;
        let reported: Vec<String> = listed
            .get("Tags")
            .and_then(serde_json::Value::as_array)
            .map(|tags| {
                tags.iter()
                    .map(|tag| format!("{}={}", member(tag, "Key"), member(tag, "Value")))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            reported,
            row.tags
                .iter()
                .map(|pair| (*pair).to_string())
                .collect::<Vec<String>>(),
            "case {:?}: expected the created tags on the resource, got {listed}",
            row.case
        );
    }
}

#[tokio::test]
async fn describing_pages_concatenates_to_the_unpaged_list() {
    let emulator = Emulator::new();
    // Enough configurations that a page boundary falls inside the result set for every page
    // size below, and that one page size does not divide the total evenly.
    let mut created: Vec<String> = Vec::new();
    for (index, row) in CASES.iter().cycle().take(7).enumerate() {
        let configuration = emulator.create(row.request(index)).await;
        created.push(member(&configuration, "NotifyConfigurationId"));
    }

    let (unpaged, next) = emulator.describe(serde_json::json!({})).await;
    let unpaged = ids(&unpaged);
    assert_eq!(
        unpaged.len(),
        created.len(),
        "the unpaged read must report every created configuration, got {unpaged:?}"
    );
    assert!(
        next.is_none(),
        "an unpaged read that reported everything must carry no cursor, got {next:?}"
    );
    let mut sorted = created.clone();
    sorted.sort();
    assert_eq!(
        unpaged, sorted,
        "the unpaged read must report the created configurations in one stable order"
    );

    // Each page size walks the same result set: concatenating the pages reproduces the
    // unpaged list exactly, and the last page is the one that carries no cursor.
    for page_size in [1_i64, 2, 3, 6, 7, 100] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0_usize;
        loop {
            let mut request = serde_json::json!({"MaxResults": page_size});
            if let Some(cursor) = token.clone() {
                request
                    .as_object_mut()
                    .expect("the request is a JSON object")
                    .insert("NextToken".to_string(), serde_json::Value::String(cursor));
            }
            let (records, next) = emulator.describe(request).await;
            pages += 1;
            assert!(
                records.len() <= usize::try_from(page_size).expect("a positive page size"),
                "page size {page_size}: a page must hold at most {page_size} records, got {}",
                records.len()
            );
            walked.extend(ids(&records));
            match next {
                Some(cursor) => {
                    assert!(
                        !records.is_empty(),
                        "page size {page_size}: a page that carries a cursor must hold records"
                    );
                    token = Some(cursor);
                }
                None => break,
            }
            assert!(
                pages <= unpaged.len() + 1,
                "page size {page_size}: paging must advance, it has taken {pages} pages"
            );
        }
        assert_eq!(
            walked, unpaged,
            "page size {page_size}: the pages must concatenate to the unpaged list"
        );
    }

    // A cursor this service did not issue is refused rather than silently driving paging.
    for token in ["not-a-cursor", "notifyconfigurations-000000ff"] {
        let (status, refused) = emulator
            .call(
                "DescribeNotifyConfigurations",
                serde_json::json!({"NextToken": token}),
            )
            .await;
        assert_eq!(
            status, 400,
            "token {token:?}: expected the cursor to be refused, got {refused}"
        );
        assert_eq!(
            refused.get("Reason").and_then(serde_json::Value::as_str),
            Some("INVALID_NEXT_TOKEN"),
            "token {token:?}: expected an invalid-cursor refusal, got {refused}"
        );
    }
}

#[tokio::test]
async fn a_filter_reports_only_the_configurations_whose_attribute_matches() {
    let emulator = Emulator::new();
    // One configuration per row, so every attribute the filters below name is carried by
    // some rows and not by others.
    let mut by_case: Vec<(Case, String)> = Vec::new();
    for (index, row) in CASES.iter().enumerate() {
        let created = emulator.create(row.request(index)).await;
        by_case.push((*row, member(&created, "NotifyConfigurationId")));
    }

    // The filter names are the model's own `NotifyConfigurationFilterName` enum
    // (`smithy_query(query="shape",shape="NotifyConfigurationFilterName")`); each row below
    // names one and the value to match, with the predicate that decides which
    // configurations must come back.
    #[allow(clippy::type_complexity)]
    let filters: Vec<(&str, &str, Box<dyn Fn(&Case) -> bool>)> = vec![
        (
            "use-case",
            CODE_VERIFICATION,
            Box::new(|_row: &Case| true) as Box<dyn Fn(&Case) -> bool>,
        ),
        // Not `status`: that attribute is the one the clock moves, and this test asserts
        // what a filter SELECTS rather than when a review comes due.
        ("tier-upgrade-status", "BASIC", Box::new(|_row: &Case| true)),
        (
            "deletion-protection-enabled",
            "true",
            Box::new(|row: &Case| row.protected),
        ),
        (
            "deletion-protection-enabled",
            "false",
            Box::new(|row: &Case| !row.protected),
        ),
        (
            "enabled-channels",
            "VOICE",
            Box::new(|row: &Case| row.channels.contains(&"VOICE")),
        ),
        (
            "enabled-countries",
            "ES",
            Box::new(|row: &Case| row.countries.contains(&"ES")),
        ),
        (
            "default-template",
            "standard_otp-1",
            Box::new(|row: &Case| row.template == Some("standard_otp-1")),
        ),
        (
            "default-pool",
            "pool-0123456789abcdef",
            Box::new(|row: &Case| row.expected_pool_id().as_deref() == Some("pool-0123456789abcdef")),
        ),
        (
            "display-name",
            "Verify",
            Box::new(|row: &Case| row.display_name == "Verify"),
        ),
    ];

    for (name, value, matches) in filters {
        let (records, _) = emulator
            .describe(serde_json::json!({"Filters": [{"Name": name, "Values": [value]}]}))
            .await;
        let mut expected: Vec<String> = by_case
            .iter()
            .filter(|(row, _)| matches(row))
            .map(|(_, id)| id.clone())
            .collect();
        expected.sort();
        assert_eq!(
            ids(&records),
            expected,
            "filter {name:?}={value:?}: expected exactly the matching configurations, got {records:?}"
        );
    }

    // An id this account does not hold is a not-found, not an empty page.
    let (status, refused) = emulator
        .call(
            "DescribeNotifyConfigurations",
            serde_json::json!({"NotifyConfigurationIds": ["notify-00000000000000000000000000000000"]}),
        )
        .await;
    assert_eq!(
        (
            status,
            refused.get("ResourceType").and_then(serde_json::Value::as_str)
        ),
        (400, Some("notify-configuration")),
        "expected an unknown id to be a not-found, got {refused}"
    );
}

#[tokio::test]
async fn a_pending_review_finishes_on_its_own() {
    // `CreateNotifyConfiguration` answers `PENDING` — the configuration is pending review —
    // and it reaches `ACTIVE` without anybody asking for it.
    let row = &CASES[0];
    let emulator = Emulator::new();
    let created = emulator.create(row.request(0)).await;
    let id = member(&created, "NotifyConfigurationId");
    assert_eq!(
        member(&created, "Status"),
        PENDING,
        "case {:?}: expected the create to answer a pending review, got {created}",
        row.case
    );

    // Wait for the CONDITION, looking again until the status has moved or a generous
    // deadline passes.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (records, _) = emulator
            .describe(serde_json::json!({"NotifyConfigurationIds": [id.clone()]}))
            .await;
        let reported = records
            .first()
            .unwrap_or_else(|| panic!("case {:?}: no configuration reported", row.case));
        let status = member(reported, "Status");
        if status == ACTIVE {
            // It is still the same configuration, with everything the create persisted.
            assert_eq!(
                member(reported, "NotifyConfigurationId"),
                id,
                "case {:?}: expected the same configuration, got {reported}",
                row.case
            );
            assert_reports_row(row, reported, "the describe after the review");
            return;
        }
        assert_eq!(
            status, PENDING,
            "case {:?}: expected the review to be pending or finished, got {reported}",
            row.case
        );
        assert!(
            Instant::now() < deadline,
            "case {:?}: expected the review to finish, it is still {status:?}",
            row.case
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

#[tokio::test]
async fn a_replayed_client_token_creates_no_second_configuration() {
    let emulator = Emulator::new();
    let row = &CASES[1];
    let request = row.request(0);
    let first = emulator.create(request.clone()).await;
    let replayed = emulator.create(request.clone()).await;
    assert_eq!(
        member(&replayed, "NotifyConfigurationId"),
        member(&first, "NotifyConfigurationId"),
        "a replayed token must answer the configuration it already created, got {replayed}"
    );

    // The SAME token with a different display name is a different request.
    let mut different = request.clone();
    different
        .as_object_mut()
        .expect("the create request is a JSON object")
        .insert(
            "DisplayName".to_string(),
            serde_json::Value::String("Other".to_string()),
        );
    let (status, refused) = emulator
        .call("CreateNotifyConfiguration", different)
        .await;
    assert_eq!(
        (
            status,
            refused.get("Message").and_then(serde_json::Value::as_str)
        ),
        (400, Some("Token used for different request")),
        "a token reused for another request must be refused, got {refused}"
    );

    // Neither the replay nor the refusal created anything: the account holds exactly one.
    let (records, _) = emulator.describe(serde_json::json!({})).await;
    assert_eq!(
        ids(&records),
        vec![member(&first, "NotifyConfigurationId")],
        "expected exactly the first configuration, got {records:?}"
    );
}
