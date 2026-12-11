// SPDX-License-Identifier: CC0-1.0

//! WHERE a `CreateLifecyclePolicy` states the parameters of the policy it
//! creates, end to end over HTTP.
//!
//! The rule under test: `CreateLifecyclePolicyRequest$PolicyDetails` says which
//! places each kind of policy states its parameters in, and for the kind the
//! policy class names it gives ONE place and rules the structure out — "If you
//! create a MultiAvailabilityZone policy, specify the request parameters in the
//! request body. You can't use the PolicyDetails request structure"
//! (`smithy_query(query="doc", shape="CreateLifecyclePolicyRequest",
//! member="PolicyDetails")`). So a create of a policy of that class is COMPLETE
//! carrying no configuration structure — it is accepted, the parameters it stated
//! in the request body are stored, and every read of the policy reports them —
//! and a create carrying a structure is refused with the modelled client error
//! naming `PolicyDetails`, the parameter the caller has to drop, and mints
//! nothing. For every other kind of policy the structure stays a place the
//! configuration is stated in, so what refuses it is the class.
//!
//! The rows differ along what the rule generalises over: which of the parameters
//! its class takes a body-only create states (none, each of them, all of them at
//! once, and both truth values of the boolean one), what a refused create's
//! structure holds (nothing, a custom policy's configuration, a simplified one,
//! and each of the class's own parameters restated inside it), and the kind of
//! policy the same structure is stated for (the class, a classless custom policy
//! and a default policy).
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same
//! path a client takes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every case is signed for. One emulator per case, so no case shares
/// a region's stored policies — or the count the class publishes, "You can create
/// one MultiAvailabilityZone policy per Region" — with another.
const REGION: &str = "us-east-1";

/// The one `PolicyClassValues` member (`smithy_query(query="shape",
/// shape="PolicyClassValues")`), which "Creates a MultiAvailabilityZone policy".
const MULTI_AVAILABILITY_ZONE_POLICY: &str = "MULTI_AVAILABILITY_ZONE_POLICY";

/// How a refusal names the kind of policy that class creates, and the member it
/// may not state.
const POLICY_DETAILS_MEMBER: &str = "PolicyDetails";

/// `PolicyDetails$PolicyLanguage`: "`SIMPLIFIED` To create a default or
/// MultiAvailabilityZone policy", so that is the language a policy of the class
/// reports.
const SIMPLIFIED: &str = "SIMPLIFIED";

/// The `PolicyTypeValues` member `PolicyDetails$PolicyType` publishes as its
/// default ("The default is `EBS_SNAPSHOT_MANAGEMENT`"), which is what a policy
/// whose configuration names no type manages.
const SNAPSHOT_POLICY_TYPE: &str = "EBS_SNAPSHOT_MANAGEMENT";

/// The modelled client error a refused parameter is answered with, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,4}){0,2}:iam::\d+:role/`
/// in the emulator's own account, so `iam:PassRole` is granted.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/AWSDataLifecycleManagerDefaultRole",
        engine::emulator_account_id()
    )
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The `LifecyclePolicy` a `GetLifecyclePolicy` reported.
    fn policy(&self) -> &Value {
        &self.body["Policy"]
    }

    fn policy_id(&self) -> String {
        self.body["PolicyId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    /// The refusal's `Message`, or the empty string.
    fn message(&self) -> &str {
        self.body["Message"].as_str().unwrap_or_default()
    }

    /// The policy ids a `GetLifecyclePolicies` answer lists.
    fn listed_ids(&self) -> Vec<String> {
        self.body["Policies"]
            .as_array()
            .map(|policies| {
                policies
                    .iter()
                    .map(|policy| policy["PolicyId"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// A SigV4 credential scope naming this service in `REGION` — what makes a call a
/// call to that region's endpoint.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{REGION}.amazonaws.com"))
        .header("authorization", authorization());
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

async fn create(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "POST", "/policies", Some(request)).await
}

async fn get(router: &MultiServiceRouter, id: &str) -> Answer {
    call(router, "GET", &format!("/policies/{id}"), None).await
}

async fn list(router: &MultiServiceRouter) -> Answer {
    call(router, "GET", "/policies", None).await
}

/// The value at `pointer`, or `Value::Null`.
fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// A create request carrying `extra` on top of the three members the model marks
/// `@required`. The description is spelled in the characters
/// `PolicyDescription`'s `@pattern(^[0-9A-Za-z _-]+$)` admits, so a case name is
/// never what gets refused.
fn create_request(description: &str, extra: Value) -> Value {
    let spelled: String = description
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, ' ' | '_' | '-') {
                character
            } else {
                '-'
            }
        })
        .take(500)
        .collect();
    let mut request = json!({
        "ExecutionRoleArn": role_arn(),
        "Description": spelled,
        "State": "ENABLED",
    });
    for (member, value) in extra.as_object().expect("the extra members are an object") {
        request[member] = value.clone();
    }
    request
}

/// The cross-Region copy settings a policy of the class states:
/// `{"CopyInterval": {...}, "Destinations": [...]}` (`smithy_query(query="shape",
/// shape="CrossRegionCopyConfiguration")` — `CopyInterval` is `{Interval,
/// IntervalUnit}` with `CopyIntervalUnitValues` `DAYS | HOURS`, and `Destinations`
/// is 1..3 `CrossRegionCopyTarget`).
fn copy_configuration(interval: i64, unit: &str, destinations: &[&str]) -> Value {
    json!({
        "CopyInterval": {"Interval": interval, "IntervalUnit": unit},
        "Destinations": destinations
            .iter()
            .map(|region| json!({"TargetRegion": region}))
            .collect::<Vec<Value>>(),
    })
}

/// A complete custom EBS snapshot configuration: the three members such a policy
/// is built from.
fn snapshot_details() -> Value {
    json!({
        "PolicyType": SNAPSHOT_POLICY_TYPE,
        "ResourceTypes": ["VOLUME"],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": [{
            "Name": "daily",
            "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
            "RetainRule": {"Count": 7},
        }],
    })
}

/// One body-only create of a policy of the class: what it states beside the
/// class, and what every read of the policy must report for it.
struct BodyOnly {
    case: &'static str,
    /// The request-body parameters it states beside the class.
    stated: Value,
}

/// The table of accepted creates: the parameters the class's own sentences give a
/// policy of it — `CrossRegionCopyConfiguration` ("[MultiAvailabilityZone
/// policies only]"), and `CopyTags` and `Exclusions` ("[Default and
/// MultiAvailabilityZone policies only]") — each stated in the request body, and
/// a create stating none of them at all.
fn body_only_rows() -> Vec<BodyOnly> {
    vec![
        BodyOnly {
            case: "no configuration parameters at all",
            stated: json!({}),
        },
        BodyOnly {
            case: "hourly cross-Region copies to one Region",
            stated: json!({
                "CrossRegionCopyConfiguration": copy_configuration(1, "HOURS", &["us-west-2"]),
            }),
        },
        BodyOnly {
            case: "daily cross-Region copies to three Regions",
            stated: json!({
                "CrossRegionCopyConfiguration": copy_configuration(
                    3,
                    "DAYS",
                    &["us-west-2", "eu-west-1", "ap-northeast-1"],
                ),
            }),
        },
        BodyOnly {
            case: "CopyTags stated true",
            stated: json!({"CopyTags": true}),
        },
        BodyOnly {
            case: "CopyTags stated false",
            stated: json!({"CopyTags": false}),
        },
        BodyOnly {
            case: "the exclusion that names no target",
            stated: json!({"Exclusions": {"ExcludeTags": [{"Key": "tier", "Value": "dev"}]}}),
        },
        BodyOnly {
            case: "the exclusions of a policy for EBS snapshots",
            stated: json!({
                "Exclusions": {"ExcludeBootVolumes": true, "ExcludeVolumeTypes": ["gp2", "st1"]},
            }),
        },
        BodyOnly {
            case: "every parameter its class takes at once",
            stated: json!({
                "CopyTags": true,
                "Exclusions": {"ExcludeBootVolumes": false},
                "CrossRegionCopyConfiguration": copy_configuration(12, "HOURS", &["eu-west-1"]),
            }),
        },
    ]
}

/// RULE, the documented form — a create of a policy of the class states that
/// policy's parameters in the request body and carries no configuration
/// structure: it is accepted, and every read of the policy reports the parameters
/// it stated, the class, and the language a policy of that class is written in.
#[tokio::test]
async fn a_create_of_the_class_states_its_parameters_in_the_request_body() {
    for BodyOnly { case, stated } in body_only_rows() {
        // One emulator per row: a region holds one policy of the class.
        let router = emulator();
        let mut body = stated.clone();
        body["PolicyClass"] = json!(MULTI_AVAILABILITY_ZONE_POLICY);

        let created = create(&router, create_request(case, body)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: a body-only create of the class must be accepted, got {} with {:?}",
            created.status, created.body
        );
        let id = created.policy_id();
        assert!(
            id.starts_with("policy-"),
            "case {case:?}: the create must report the minted PolicyId, got {id:?}"
        );

        let read = get(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetLifecyclePolicy, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            at(read.policy(), "/PolicyClass"),
            json!(MULTI_AVAILABILITY_ZONE_POLICY),
            "case {case:?}: the read must report the stored class, got {:?}",
            at(read.policy(), "/PolicyClass")
        );
        assert_eq!(
            at(read.policy(), "/DefaultPolicy"),
            json!(false),
            "case {case:?}: a policy of the class is no default policy, got {:?}",
            at(read.policy(), "/DefaultPolicy")
        );
        assert_eq!(
            at(read.policy(), "/PolicyDetails/PolicyLanguage"),
            json!(SIMPLIFIED),
            "case {case:?}: expected PolicyDetails.PolicyLanguage {SIMPLIFIED:?}, got {:?}",
            at(read.policy(), "/PolicyDetails/PolicyLanguage")
        );

        // Every parameter the request stated in the body is reported for the
        // policy, from the one place the record keeps it.
        for (member, value) in stated.as_object().expect("the stated members are an object") {
            let pointer = format!("/PolicyDetails/{member}");
            assert_eq!(
                at(read.policy(), &pointer),
                *value,
                "case {case:?}: expected {pointer} to report {value:?}, got {:?}",
                at(read.policy(), &pointer)
            );
        }

        assert_eq!(
            list(&router).await.listed_ids(),
            vec![id],
            "case {case:?}: the region must hold the policy the create minted, got {:?}",
            list(&router).await.body
        );
    }
}

/// What a refused create's `PolicyDetails` holds, beside the request-body
/// parameters stated next to it.
struct Structure {
    case: &'static str,
    details: Value,
    /// The request-body parameters stated beside the structure.
    body: Value,
}

/// The table of refused creates: a structure holding nothing, a whole custom
/// policy's configuration, a simplified one, and each parameter the class takes
/// restated inside the structure instead of in the request body — with and
/// without body parameters beside it.
fn structure_rows() -> Vec<Structure> {
    vec![
        Structure {
            case: "an empty structure",
            details: json!({}),
            body: json!({}),
        },
        Structure {
            case: "a custom policys configuration",
            details: snapshot_details(),
            body: json!({}),
        },
        Structure {
            case: "a simplified configuration",
            details: json!({"PolicyLanguage": SIMPLIFIED}),
            body: json!({}),
        },
        Structure {
            case: "the copy settings stated inside the structure",
            details: json!({
                "CrossRegionCopyConfiguration": copy_configuration(1, "HOURS", &["us-west-2"]),
            }),
            body: json!({}),
        },
        Structure {
            case: "CopyTags stated inside the structure",
            details: json!({"CopyTags": true}),
            body: json!({}),
        },
        Structure {
            case: "the exclusions stated inside the structure",
            details: json!({"Exclusions": {"ExcludeTags": [{"Key": "tier", "Value": "dev"}]}}),
            body: json!({}),
        },
        Structure {
            case: "a custom policys configuration beside the body parameters",
            details: snapshot_details(),
            body: json!({
                "CopyTags": true,
                "CrossRegionCopyConfiguration": copy_configuration(1, "HOURS", &["us-west-2"]),
            }),
        },
    ]
}

/// How this service words the refusal of a parameter the kind of policy the
/// request creates does not take.
fn not_supported(parameter: &str, policy_kind: &str) -> String {
    format!("The parameter {parameter} is not supported for {policy_kind} policies.")
}

/// RULE, the forbidden form — a create of a policy of the class carrying a
/// `PolicyDetails` structure is refused with the modelled client error, naming
/// that structure whatever it holds, and mints nothing.
#[tokio::test]
async fn a_create_of_the_class_may_not_carry_the_configuration_structure() {
    for Structure { case, details, body } in structure_rows() {
        let router = emulator();
        let mut request = body;
        request["PolicyClass"] = json!(MULTI_AVAILABILITY_ZONE_POLICY);
        request[POLICY_DETAILS_MEMBER] = details;

        let answer = create(&router, create_request(case, request)).await;
        assert_eq!(
            answer.status, INVALID_REQUEST_STATUS,
            "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.error_code().ends_with(INVALID_REQUEST_EXCEPTION),
            "case {case:?}: expected the modelled {INVALID_REQUEST_EXCEPTION}, got {:?}",
            answer.error_code()
        );
        assert_eq!(
            at(&answer.body, "/Code"),
            json!(INVALID_PARAMETER_CODE),
            "case {case:?}: expected Code {INVALID_PARAMETER_CODE:?}, got {:?}",
            at(&answer.body, "/Code")
        );
        let expected = not_supported(POLICY_DETAILS_MEMBER, "MultiAvailabilityZone");
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
        assert_eq!(
            list(&router).await.listed_ids(),
            Vec::<String>::new(),
            "case {case:?}: a refused create must mint nothing, got {:?}",
            list(&router).await.body
        );
    }
}

/// RULE, what the refusal turns on — the same structure is the place a policy of
/// EVERY other kind states its configuration, so a create carrying it is accepted
/// for a classless custom policy and for a default policy: it is the class that
/// rules the structure out, not the structure.
#[tokio::test]
async fn the_same_structure_is_accepted_for_a_policy_of_no_class() {
    let accepted: Vec<(&str, Value)> = vec![
        (
            "a classless custom policy stating a custom configuration",
            json!({"PolicyDetails": snapshot_details()}),
        ),
        (
            "a default policy stating a simplified configuration",
            json!({"PolicyDetails": {"PolicyLanguage": SIMPLIFIED, "ResourceType": "VOLUME"}}),
        ),
    ];

    for (case, stated) in accepted {
        let router = emulator();
        let created = create(&router, create_request(case, stated.clone())).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the structure must be accepted for a policy of no class, got {} \
             with {:?}",
            created.status, created.body
        );
        let read = get(&router, &created.policy_id()).await;
        assert_eq!(
            at(read.policy(), "/PolicyClass"),
            Value::Null,
            "case {case:?}: a policy created with no class reports none, got {:?}",
            at(read.policy(), "/PolicyClass")
        );

        // And the one difference: the same request with the class stated is
        // refused for the structure.
        let mut classed = stated;
        classed["PolicyClass"] = json!(MULTI_AVAILABILITY_ZONE_POLICY);
        let refused = create(&router, create_request(case, classed)).await;
        assert_eq!(
            refused.status, INVALID_REQUEST_STATUS,
            "case {case:?}: the same structure stated for a policy of the class must be \
             refused, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.message(),
            not_supported(POLICY_DETAILS_MEMBER, "MultiAvailabilityZone"),
            "case {case:?}: unexpected refusal wording, got {:?}",
            refused.message()
        );
    }
}
