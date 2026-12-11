// SPDX-License-Identifier: CC0-1.0

//! What `CreateLifecyclePolicy` answers a request whose configuration states the
//! LANGUAGE of one kind of policy beside a member naming another, end to end over
//! HTTP.
//!
//! The rule under test: `PolicyDetails$PolicyLanguage` is documented "The type of
//! policy to create. Specify one of the following: `SIMPLIFIED` To create a
//! default or MultiAvailabilityZone policy. `STANDARD` To create a custom policy"
//! (`smithy_query(query="doc", shape="PolicyDetails", member="PolicyLanguage")`),
//! so the member STATES which kind of policy the request asks for. A request that
//! names its kind another way too — the body's `DefaultPolicy` ("Specify the type
//! of default policy to create") or the `PolicyClass` that "Creates a
//! MultiAvailabilityZone policy" — and states a language that kind's configuration
//! is not written in asks for two kinds of policy at once, so it describes no
//! single policy and is refused with the modelled client error before anything is
//! stored, exactly as a configuration whose `PolicyType` contradicts the kind
//! asked for already is (`default_policy_managed_type.rs`). The stated member is
//! never overwritten with the kind's own language and stored as a policy the
//! caller did not ask for, so of every create answered 200 it holds that the
//! language a read reports is the language the request stated.
//!
//! The rows span what the rule generalises over: each kind of policy a create can
//! name by a member other than the language (both members of
//! `DefaultPolicyTypeValues` as the kind of default policy), the configuration
//! stated beside that member (none, the type the kind manages, a body cadence, a
//! fixed-interval custom schedule and a cron-driven one), and every
//! `PolicyLanguageValues` member as the language stated — each one as the kind's
//! own language, which is accepted, and as another kind's, which is refused.
//!
//! The class `PolicyClassValues` publishes is no row of these tables: a create of
//! a policy of that class states its parameters in the request body and may carry
//! no configuration structure at all
//! (`CreateLifecyclePolicyRequest$PolicyDetails`: "If you create a
//! MultiAvailabilityZone policy, specify the request parameters in the request
//! body. You can't use the PolicyDetails request structure"), so no create of one
//! states a language for the handler to find a contradiction in — see
//! `policy_class_states_its_parameters_in_the_request_body.rs`.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// Every `PolicyLanguageValues` member, from `smithy_query(query="shape",
/// shape="PolicyLanguageValues")`.
const POLICY_LANGUAGE_VALUES: &[&str] = &["SIMPLIFIED", "STANDARD"];

/// The language the configuration of a DEFAULT or a MultiAvailabilityZone policy
/// is written in: `SIMPLIFIED` "To create a default or MultiAvailabilityZone
/// policy".
const SIMPLIFIED: &str = "SIMPLIFIED";

/// The language a CUSTOM policy's configuration is written in: `STANDARD` "To
/// create a custom policy".
const STANDARD: &str = "STANDARD";

/// The `PolicyTypeValues` member a default `VOLUME` policy manages, which is also
/// the documented default ("The default is `EBS_SNAPSHOT_MANAGEMENT`").
const SNAPSHOT_POLICY_TYPE: &str = "EBS_SNAPSHOT_MANAGEMENT";

/// The modelled client error this service answers for a refused parameter, its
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

/// A SigV4 credential scope naming this service in `region` — what routes the
/// request to this service's endpoint in that region.
fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn call(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{region}.amazonaws.com"))
        .header("authorization", signed_for(region));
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

async fn create(router: &MultiServiceRouter, region: &str, request: Value) -> Answer {
    call(router, region, "POST", "/policies", Some(request)).await
}

async fn get(router: &MultiServiceRouter, region: &str, id: &str) -> Answer {
    call(router, region, "GET", &format!("/policies/{id}"), None).await
}

/// How many policies the region's store holds, so a refused create can be shown
/// to have added none.
async fn policy_count(router: &MultiServiceRouter, region: &str) -> usize {
    call(router, region, "GET", "/policies", None)
        .await
        .listed_ids()
        .len()
}

fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// The catalog member that is not `language`.
fn other_languages(language: &str) -> Vec<&'static str> {
    POLICY_LANGUAGE_VALUES
        .iter()
        .copied()
        .filter(|candidate| *candidate != language)
        .collect()
}

/// A custom snapshot policy's configuration, whose schedule creates on a fixed
/// interval inside `CreateRule$Interval`'s supported set.
fn snapshot_details(resource_type: &str) -> Value {
    json!({
        "PolicyType": SNAPSHOT_POLICY_TYPE,
        "ResourceTypes": [resource_type],
        "TargetTags": [{"Key": "tier", "Value": "prod"}],
        "Schedules": [{
            "Name": "daily",
            "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
            "RetainRule": {"Count": 1},
        }],
    })
}

/// The same configuration with a cron-driven creation rule instead.
fn cron_snapshot_details(resource_type: &str) -> Value {
    let mut details = snapshot_details(resource_type);
    details["Schedules"][0]["CreateRule"] = json!({"CronExpression": "cron(0 12 * * ? *)"});
    details
}

/// The `PolicyDetails` members a CUSTOM policy alone is configured from that
/// [`snapshot_details`] states, by the names a refusal gives them: the rows that
/// state one of these for a policy the language asks to be a DEFAULT policy are
/// refused for them (`custom_policy_only_parameters.rs` owns that rule).
const CUSTOM_ONLY_MEMBERS: &[&str] = &[
    "PolicyDetails.ResourceTypes",
    "PolicyDetails.TargetTags",
    "PolicyDetails.Schedules",
];

/// One kind of policy a create can ask for by a member OTHER than the language,
/// beside the language that kind's configuration is written in.
struct Kind {
    /// What is particular about this row.
    case: &'static str,
    /// The region it is signed for: a region holds one policy of the class ("You
    /// can create one MultiAvailabilityZone policy per Region"), so every row
    /// stating one has a region to itself.
    region: &'static str,
    /// The request-body members that name the kind, beside the ones every create
    /// states.
    body: Value,
    /// The configuration structure, stating no `PolicyLanguage`.
    details: Value,
    /// The language this kind of policy's configuration is written in, which the
    /// accepted rows state and every read reports.
    language: &'static str,
    /// How a refusal of another kind's language names this kind.
    kind_name: &'static str,
    /// True when a member OTHER than the language names this kind, which is what
    /// makes a stated language of another kind a contradiction. False for the row
    /// whose kind the language alone names: stating the other language there asks
    /// for the other kind of policy, so the members that kind does not admit are
    /// what the refusal names.
    named_independently: bool,
}

/// The table: each kind of policy a create names by a member other than the
/// language, with a different configuration stated beside it.
fn kinds() -> Vec<Kind> {
    vec![
        Kind {
            case: "a default VOLUME policy named by DefaultPolicy",
            region: "us-west-2",
            body: json!({"DefaultPolicy": "VOLUME"}),
            details: json!({}),
            language: SIMPLIFIED,
            kind_name: "default",
            named_independently: true,
        },
        Kind {
            case: "a default INSTANCE policy named by DefaultPolicy",
            region: "eu-west-1",
            body: json!({"DefaultPolicy": "INSTANCE"}),
            details: json!({}),
            language: SIMPLIFIED,
            kind_name: "default",
            named_independently: true,
        },
        Kind {
            case: "a default VOLUME policy stating the type that kind manages",
            region: "eu-central-1",
            body: json!({"DefaultPolicy": "VOLUME"}),
            details: json!({"PolicyType": SNAPSHOT_POLICY_TYPE}),
            language: SIMPLIFIED,
            kind_name: "default",
            named_independently: true,
        },
        Kind {
            case: "a default INSTANCE policy stating its cadence in the request body",
            region: "ap-south-1",
            body: json!({
                "DefaultPolicy": "INSTANCE",
                "CreateInterval": 3,
                "RetainInterval": 7,
                "CopyTags": true,
            }),
            details: json!({}),
            language: SIMPLIFIED,
            kind_name: "default",
            named_independently: true,
        },
        Kind {
            case: "a classless custom snapshot policy",
            region: "sa-east-1",
            body: json!({}),
            details: snapshot_details("VOLUME"),
            language: STANDARD,
            kind_name: "custom",
            named_independently: false,
        },
        Kind {
            case: "a classless custom snapshot policy with a cron-driven schedule",
            region: "us-east-1",
            body: json!({}),
            details: cron_snapshot_details("VOLUME"),
            language: STANDARD,
            kind_name: "custom",
            named_independently: false,
        },
    ]
}

impl Kind {
    /// This row's create request, stating `language` inside its configuration
    /// structure (or none at all when it is `None`).
    fn request(&self, language: Option<&str>) -> Value {
        let mut request = json!({
            "ExecutionRoleArn": role_arn(),
            "Description": "policy language case",
            "State": "ENABLED",
        });
        for (member, value) in self.body.as_object().expect("the body members are an object") {
            request[member] = value.clone();
        }
        let mut details = self.details.clone();
        if let Some(language) = language {
            details["PolicyLanguage"] = json!(language);
        }
        request["PolicyDetails"] = details;
        request
    }
}

/// How this service words the refusal of a language that contradicts the kind of
/// policy the request asks for: the member refused, the language that kind is
/// written in, the kind, and the language the request stated.
fn language_refusal(kind_name: &str, required: &str, stated: &str) -> String {
    format!(
        "The parameter PolicyDetails.PolicyLanguage must be {required} for a {kind_name} policy, \
         but {stated} was requested."
    )
}

/// A refusal of a parameter: the modelled error, its status and its `Code`.
fn assert_refusal_class(case: &str, answer: &Answer) {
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
}

/// A create stating the language of the kind of policy it asks for — or stating
/// none at all — is accepted, and the policy reads back written in that language.
#[tokio::test]
async fn a_create_stating_its_own_kinds_language_is_accepted() {
    for kind in kinds() {
        for (stated, label) in [
            (Some(kind.language), "stating its own language"),
            (None, "stating no language"),
        ] {
            let case = format!("{} {label}", kind.case);
            let case = case.as_str();
            // One emulator per row, so a row stating the class is the only
            // policy of that class in its region.
            let router = emulator();

            let created = create(&router, kind.region, kind.request(stated)).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the create must be accepted, got {} with {:?}",
                created.status, created.body
            );

            let read = get(&router, kind.region, &created.policy_id()).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected HTTP 200 from GetLifecyclePolicy, got {} with {:?}",
                read.status, read.body
            );
            let reported = at(read.policy(), "/PolicyDetails/PolicyLanguage");
            assert_eq!(
                reported,
                json!(kind.language),
                "case {case:?}: expected PolicyDetails.PolicyLanguage {:?}, got {reported:?}",
                kind.language
            );
        }
    }
}

/// A create whose configuration states the language of ANOTHER kind of policy is
/// refused, with a message naming the member, the language the kind it asks for
/// is written in and the one it stated — and stores nothing.
#[tokio::test]
async fn a_create_stating_another_kinds_language_is_refused() {
    for kind in kinds() {
        for stated in other_languages(kind.language) {
            let case = format!("{} stating {stated}", kind.case);
            let case = case.as_str();
            let router = emulator();
            let before = policy_count(&router, kind.region).await;

            let answer = create(&router, kind.region, kind.request(Some(stated))).await;
            assert_refusal_class(case, &answer);
            if kind.named_independently {
                let expected = language_refusal(kind.kind_name, kind.language, stated);
                assert_eq!(
                    answer.message(),
                    expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    answer.message()
                );
            } else {
                for member in CUSTOM_ONLY_MEMBERS {
                    assert!(
                        answer.message().contains(member),
                        "case {case:?}: the refusal must name {member:?}, got {:?}",
                        answer.message()
                    );
                }
            }

            let after = policy_count(&router, kind.region).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused create must store no policy, the store went from \
                 {before} to {after}"
            );
        }
    }
}

/// The property both tables serve: of every create that states a language and is
/// accepted, the language a read reports is the one the request stated — no
/// request is answered 200 with the member it stated rewritten.
#[tokio::test]
async fn an_accepted_create_reports_the_language_it_stated() {
    for kind in kinds() {
        for stated in POLICY_LANGUAGE_VALUES {
            let case = format!("{} stating {stated}", kind.case);
            let case = case.as_str();
            let router = emulator();

            let answer = create(&router, kind.region, kind.request(Some(stated))).await;
            if answer.status != 200 {
                assert_refusal_class(case, &answer);
                continue;
            }
            let read = get(&router, kind.region, &answer.policy_id()).await;
            let reported = at(read.policy(), "/PolicyDetails/PolicyLanguage");
            assert_eq!(
                reported,
                json!(stated),
                "case {case:?}: an accepted create must report the language it stated \
                 ({stated:?}), got {reported:?}"
            );
        }
    }
}

/// The tables cover the catalog: every `PolicyLanguageValues` member is the
/// language of some kind of policy in the table (accepted for it) and the stated
/// language of some refusal.
#[tokio::test]
async fn the_table_covers_every_modelled_language() {
    for language in POLICY_LANGUAGE_VALUES {
        assert!(
            kinds().iter().any(|kind| kind.language == *language),
            "PolicyLanguageValues {language:?} must be the language of some kind in the table"
        );
        assert!(
            kinds()
                .iter()
                .any(|kind| other_languages(kind.language).contains(language)),
            "PolicyLanguageValues {language:?} must be the stated language of some refused row"
        );
    }
}
