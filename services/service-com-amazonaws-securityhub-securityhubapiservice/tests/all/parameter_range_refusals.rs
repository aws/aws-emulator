// SPDX-License-Identifier: CC0-1.0

//! How Security Hub refuses a request carrying a value outside a `@range` its model
//! declares.
//!
//! RULE: such a request is answered HTTP 400 with the client-input error the addressed
//! operation's own model declares — `ValidationException` on the v2 surface and the
//! connector plane, `InvalidInputException` on the CSPM surface — in the envelope every
//! failure of this service carries: the exception's name in `Code`, in `Type` and in the
//! `x-amzn-errortype` header, the response's own `RequestId`, and a `Message` naming the
//! refused parameter and the bound the model publishes for it (the ceiling stated bare, the
//! floor quoted).
//!
//! The rule is about the CLASS, not about one operation or one member: it holds for a value
//! the request carries in its query string and for one it carries in its body, for every
//! operation, and for whatever bound the member's own range declares. One thing is per
//! operation: the connector plane states the requirement without quoting the value, where
//! every other operation quotes it. Every other constraint class keeps the framework's own
//! wording, which carries no such sentence.
//!
//! Every case drives the real restJson1 wire path through `MultiServiceRouter`, so a
//! status, a header or a serialized member that is wrong on the wire fails here.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every case signs for.
const REGION: &str = "us-east-1";

/// The exception a value outside a modelled constraint is refused with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One emulator with the Security Hub service mounted, driven over HTTP.
///
/// Shared with the sibling suite that holds the other half of the boundary refusals
/// (`tests/all/missing_required_parameter_refusals.rs`), so the two cannot drive the wire
/// through two different copies of the same request signing.
pub(crate) struct Harness {
    router: MultiServiceRouter,
}

/// One response, as a client sees it: the status, the `x-amzn-errortype` header and the
/// parsed body.
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) error_type: String,
    pub(crate) body: Value,
}

impl Answer {
    /// A body member as a string, or the empty string when it is absent.
    pub(crate) fn member(&self, name: &str) -> String {
        self.body[name].as_str().unwrap_or_default().to_string()
    }
}

impl Harness {
    /// One emulator whose account has ENABLED the Security Hub V2 service, so a V2 row's
    /// answer is that operation's own whatever it carries: a value outside a modelled
    /// constraint is refused for THAT ahead of the authorization decision in front of the V2
    /// surface, and enabling the service settles that decision too.
    pub(crate) async fn subscribed() -> Self {
        let harness = Self::new();
        let answer = harness.call("POST", "/hubv2", Some(json!({}))).await;
        assert_eq!(
            answer.status, 200,
            "case enabling the V2 service: expected 200, got {} with {}",
            answer.status, answer.body
        );
        harness
    }

    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_securityhub_securityhubapiservice::EmulatedService::new(engine),
        );
        Self { router }
    }

    pub(crate) async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let serialized = body.map(|b| serde_json::to_vec(&b).expect("serializable request body"));
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/securityhub/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(serialized.unwrap_or_default()))
            .expect("valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        Answer {
            status,
            error_type,
            body,
        }
    }
}

/// Is `value` a v4-UUID-shaped identifier — the 8-4-4-4-12 hex grouping an AWS request id
/// carries?
fn is_uuid_shaped(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.iter().map(|group| group.len()).collect::<Vec<_>>() == vec![8, 4, 4, 4, 12]
        && groups
            .iter()
            .all(|group| group.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Where a request carries the page size it is refused for: the query string, or the body.
#[derive(Debug, Clone, Copy)]
enum Carried {
    /// An `@httpQuery` parameter of a `GET`.
    InTheQueryString,
    /// A body member of a `POST`.
    InTheBody,
}

/// The exception an operation names such a refusal with: the client-input error its own
/// model declares.
#[derive(Debug, Clone, Copy)]
enum Named {
    /// The v2 surface and the connector plane.
    ValidationException,
    /// The CSPM surface.
    InvalidInputException,
}

impl Named {
    /// The exception's own name, which the `x-amzn-errortype` header, `Code` and `Type` all
    /// report.
    fn code(self) -> &'static str {
        match self {
            Self::ValidationException => "ValidationException",
            Self::InvalidInputException => "InvalidInputException",
        }
    }
}

/// Whether the operation addressed quotes the value its refusal is about.
#[derive(Debug, Clone, Copy)]
enum Quotes {
    /// Every operation outside the connector plane.
    TheValue,
    /// The connector plane, which names the requirement alone.
    NothingButTheRequirement,
}

/// One operation of this service addressed by a page size, with the bounds its own
/// `MaxResults` member declares.
#[derive(Debug, Clone, Copy)]
struct Addressed {
    /// The operation, for the case label.
    operation: &'static str,
    /// Its `@http` path.
    path: &'static str,
    /// Where its page size travels.
    carried: Carried,
    /// The client-input error its model declares.
    named: Named,
    /// Whether its refusal quotes the value.
    quotes: Quotes,
    /// The floor the member's `@range` declares.
    minimum: i64,
    /// The ceiling the member's `@range` declares.
    maximum: i64,
}

impl Addressed {
    /// This operation called with `max_results` as its page size.
    async fn with(&self, harness: &Harness, max_results: i64) -> Answer {
        match self.carried {
            Carried::InTheQueryString => {
                harness
                    .call("GET", &format!("{}?MaxResults={max_results}", self.path), None)
                    .await
            }
            Carried::InTheBody => {
                harness
                    .call("POST", self.path, Some(json!({ "MaxResults": max_results })))
                    .await
            }
        }
    }

    /// The sentence this operation states for a page size above its ceiling.
    fn above_the_maximum(&self, value: i64) -> String {
        format!(
            "Invalid parameter 'MaxResults'. {} is greater than maximum value: {}.",
            self.quoted(value),
            self.maximum
        )
    }

    /// The sentence this operation states for a page size below its floor.
    fn below_the_minimum(&self, value: i64) -> String {
        format!(
            "Invalid parameter 'MaxResults'. {} is less than minimum value: '{}'.",
            self.quoted(value),
            self.minimum
        )
    }

    /// How this operation names the value its sentence is about.
    fn quoted(&self, value: i64) -> String {
        match self.quotes {
            Quotes::TheValue => format!("'{value}'"),
            Quotes::NothingButTheRequirement => "Value".to_string(),
        }
    }
}

/// The operations the rows below address, with the bounds their own `MaxResults` declares
/// (`smithy_query(query="operation", operation="ListAutomationRulesV2,ListConnectorsV2,\
/// ListConnectors,ListFreeTrialStatusesV2,DescribeStandards,ListMembers,\
/// ListOrganizationAdminAccounts,GetEnabledStandards")`).
///
/// They span what the rule generalises over: both bindings a page size travels in, three
/// different published ceilings, both sentence forms, and operations whose model declares
/// `ValidationException` beside operations whose model does not — the refusal is the
/// validation layer's either way.
const ADDRESSED: &[Addressed] = &[
    Addressed {
        operation: "ListAutomationRulesV2",
        path: "/automationrulesv2/list",
        carried: Carried::InTheQueryString,
        named: Named::ValidationException,
        quotes: Quotes::TheValue,
        minimum: 1,
        maximum: 100,
    },
    Addressed {
        operation: "ListConnectorsV2",
        path: "/connectorsv2",
        carried: Carried::InTheQueryString,
        named: Named::ValidationException,
        quotes: Quotes::NothingButTheRequirement,
        minimum: 1,
        maximum: 100,
    },
    Addressed {
        operation: "ListConnectors",
        path: "/connectors",
        carried: Carried::InTheQueryString,
        named: Named::ValidationException,
        quotes: Quotes::NothingButTheRequirement,
        minimum: 1,
        maximum: 100,
    },
    Addressed {
        operation: "DescribeStandards",
        path: "/standards",
        carried: Carried::InTheQueryString,
        named: Named::InvalidInputException,
        quotes: Quotes::TheValue,
        minimum: 1,
        maximum: 100,
    },
    Addressed {
        operation: "ListMembers",
        path: "/members",
        carried: Carried::InTheQueryString,
        named: Named::InvalidInputException,
        quotes: Quotes::TheValue,
        minimum: 1,
        maximum: 50,
    },
    Addressed {
        operation: "ListOrganizationAdminAccounts",
        path: "/organization/admin",
        carried: Carried::InTheQueryString,
        named: Named::InvalidInputException,
        quotes: Quotes::TheValue,
        minimum: 1,
        maximum: 10,
    },
    Addressed {
        operation: "ListFreeTrialStatusesV2",
        path: "/freetrial/statusv2/list",
        carried: Carried::InTheBody,
        named: Named::ValidationException,
        quotes: Quotes::TheValue,
        minimum: 1,
        maximum: 100,
    },
    Addressed {
        operation: "GetEnabledStandards",
        path: "/standards/get",
        carried: Carried::InTheBody,
        named: Named::InvalidInputException,
        quotes: Quotes::TheValue,
        minimum: 1,
        maximum: 100,
    },
];

/// Assert one refusal names `exception` through all three channels and carries `message`
/// and a request id of its own, and answer that id so a caller can check two refusals do
/// not share one.
pub(crate) fn assert_refused(
    case: &str,
    answer: &Answer,
    exception: &str,
    message: &str,
) -> String {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected 400, got {} with {}",
        answer.status, answer.body
    );
    // The header a restJson1 client resolves the error SHAPE from, and the two body members
    // that classify the failure for a client that reads the document.
    assert_eq!(
        (
            answer.error_type.as_str(),
            answer.member("Code").as_str(),
            answer.member("Type").as_str(),
        ),
        (exception, exception, exception),
        "case {case:?}: expected {exception} in the x-amzn-errortype header, in Code and in \
         Type, got {:?} with {}",
        answer.error_type,
        answer.body
    );
    let actual = answer.member("Message");
    assert_eq!(
        actual, message,
        "case {case:?}: expected the message {message:?}, got {actual:?} in {}",
        answer.body
    );
    let request_id = answer.member("RequestId");
    assert!(
        is_uuid_shaped(&request_id),
        "case {case:?}: expected a UUID-shaped RequestId, got {request_id:?} in {}",
        answer.body
    );
    request_id
}

/// RULE: a page size above its member's published ceiling is refused with the sentence
/// naming the parameter, the value the request carried (where the operation quotes it) and
/// that ceiling — whichever operation was addressed, wherever the value travelled, and
/// whatever the ceiling is.
///
/// The rows are every addressed operation crossed with the values past its own ceiling: one
/// past it, well past it, and the largest value the member's integer type can carry.
#[tokio::test]
async fn a_page_size_above_its_ceiling_is_refused_naming_the_value_and_the_ceiling() {
    let harness = Harness::subscribed().await;
    let mut request_ids: BTreeSet<String> = BTreeSet::new();
    for addressed in ADDRESSED {
        for value in [
            addressed.maximum + 1,
            addressed.maximum * 3,
            i64::from(i32::MAX),
        ] {
            let case = format!("{} with MaxResults={value}", addressed.operation);
            let answer = addressed.with(&harness, value).await;
            let request_id = assert_refused(
                &case,
                &answer,
                addressed.named.code(),
                &addressed.above_the_maximum(value),
            );
            assert!(
                request_ids.insert(request_id.clone()),
                "case {case:?}: every response reports its own RequestId, got the repeat \
                 {request_id}"
            );
        }
    }
}

/// RULE: a page size below its member's published floor is refused with the sentence naming
/// the parameter, the value the request carried (where the operation quotes it) and that
/// floor.
///
/// The rows are every addressed operation crossed with the values below its own floor: one
/// below it, zero, a negative value, and the smallest value the member's integer type can
/// carry.
#[tokio::test]
async fn a_page_size_below_its_floor_is_refused_naming_the_value_and_the_floor() {
    let harness = Harness::subscribed().await;
    for addressed in ADDRESSED {
        for value in [addressed.minimum - 1, 0, -7, i64::from(i32::MIN)] {
            let case = format!("{} with MaxResults={value}", addressed.operation);
            let answer = addressed.with(&harness, value).await;
            assert_refused(
                &case,
                &answer,
                addressed.named.code(),
                &addressed.below_the_minimum(value),
            );
        }
    }
}

/// RULE: the bound itself is admitted — the refusal is of values OUTSIDE the published
/// range, so each published bound and the values between them are not refused with it.
///
/// The rows are every addressed operation at its own floor, at its own ceiling and at a
/// value between them. What each operation then answers is its own business (a hub that is
/// not subscribed, an operation nobody has written yet); what the rule says is that none of
/// them is refused for its page size.
#[tokio::test]
async fn a_page_size_within_its_published_range_is_not_refused_for_it() {
    let harness = Harness::subscribed().await;
    for addressed in ADDRESSED {
        for value in [
            addressed.minimum,
            (addressed.minimum + addressed.maximum) / 2,
            addressed.maximum,
        ] {
            let case = format!("{} with MaxResults={value}", addressed.operation);
            let answer = addressed.with(&harness, value).await;
            let rendered = answer.body.to_string();
            assert!(
                !rendered.contains("Invalid parameter 'MaxResults'"),
                "case {case:?}: a page size inside the published range must not be refused \
                 for it, got {} with {rendered}",
                answer.status
            );
        }
    }
}

/// RULE: a provider the CSPM connector plane does not support is refused as an unsupported
/// provider TYPE, in the same envelope, with the sentence listing the providers the model
/// publishes — whatever the caller sent.
///
/// The rows span the forms an unsupported provider takes: a provider of the connector-v2
/// enum, a supported one in the wrong case, the provider that is not a cloud at all, and a
/// name no enum of this service declares.
#[tokio::test]
async fn an_unsupported_cspm_provider_is_refused_naming_the_supported_providers() {
    /// The sentence this refusal states. Written out here rather than imported, so the
    /// layer and the expectation cannot drift together.
    const EXPECTED: &str = "Unsupported CSPM provider type. Supported types are: Azure and GCP";

    let harness = Harness::subscribed().await;
    for sent in ["JIRA_CLOUD", "SERVICENOW", "azure", "AWS", "OracleCloud"] {
        let case = format!("ListConnectors with ProviderName={sent}");
        let answer = harness
            .call("GET", &format!("/connectors?ProviderName={sent}"), None)
            .await;
        assert_refused(&case, &answer, VALIDATION_EXCEPTION, EXPECTED);
        assert!(
            !answer.member("Message").contains(sent),
            "case {case:?}: the sentence lists the supported providers and quotes no \
             refused value, got {}",
            answer.body
        );
    }

    // A provider the plane DOES support is not refused for it: the refusal is of values
    // outside the published set.
    for sent in ["AZURE", "GCP"] {
        let case = format!("ListConnectors with ProviderName={sent}");
        let answer = harness
            .call("GET", &format!("/connectors?ProviderName={sent}"), None)
            .await;
        let rendered = answer.body.to_string();
        assert!(
            !rendered.contains("Unsupported CSPM provider type"),
            "case {case:?}: a published provider must not be refused as unsupported, got \
             {} with {rendered}",
            answer.status
        );
    }
}

/// RULE: this sentence is the `@range` class's alone — a value refused for any other
/// constraint the model declares keeps the wording the framework states for it, so a
/// caller never reads one refusal half in this service's voice.
///
/// The rows span the other classes the model declares over these operations' inputs: a
/// value outside an enumerated type's value set, carried in the query string and in the
/// body. A value outside a `@length` bound is NOT among them: that class has a sentence of
/// this service's own, stated over the SIZE the request carried
/// (`tests/all/request_validation_wording.rs`).
#[tokio::test]
async fn every_other_constraint_class_keeps_its_own_wording() {
    let harness = Harness::subscribed().await;

    // (case, method, path, body)
    let cases: Vec<(&str, &str, &str, Option<Value>)> = vec![
        (
            "DescribeStandards with a Providers value the enum does not declare",
            "GET",
            "/standards?Providers=OracleCloud",
            None,
        ),
        (
            "ListConnectorsV2 with a ConnectorStatus the enum does not declare",
            "GET",
            "/connectorsv2?ConnectorStatus=NOT_A_STATUS",
            None,
        ),
        (
            "ListFreeTrialStatusesV2 with a Statuses value the enum does not declare",
            "POST",
            "/freetrial/statusv2/list",
            Some(json!({ "Statuses": ["NOT_A_STATUS"] })),
        ),
    ];

    for (case, method, path, body) in cases {
        let answer = harness.call(method, path, body).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} with {}",
            answer.status, answer.body
        );
        let rendered = answer.body.to_string();
        assert!(
            !rendered.contains("Invalid parameter '"),
            "case {case:?}: only a @range refusal states that sentence, got {rendered}"
        );
    }
}
