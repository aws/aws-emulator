// SPDX-License-Identifier: CC0-1.0

//! Which Regions a MultiAvailabilityZone policy may copy its snapshots to, end
//! to end over HTTP.
//!
//! The rule under test: the destination list of a policy's cross-Region copy
//! settings names each Region at most once and never the Region the policy is
//! created in, and a create or an update stating one that does is refused with
//! `InvalidRequestException` (HTTP 400, `Code` `InvalidParameter`) before
//! anything is stored or changed.
//!
//! Both sentences are `CrossRegionCopyConfiguration$Destinations`'s own
//! (`smithy_query(query="doc", shape="CrossRegionCopyConfiguration",
//! member="Destinations")`): "The destination Regions for the snapshot copies,
//! specified as a list of `CrossRegionCopyTarget`. You can specify up to 3
//! destinations. You can specify each Region only once, and you can't specify the
//! Region in which the policy is created." The ceiling is modelled
//! (`CrossRegionCopyDestinationList` is `@length(min: 1, max: 3)`,
//! `smithy_query(query="shape", shape="CrossRegionCopyDestinationList")`) and the
//! other two sentences are not — the list carries no `uniqueItems`, and no trait
//! can relate a destination to the Region the request was signed for.
//!
//! The table spans the class rather than the list an issue cited:
//!
//! * one destination and the three the modelled ceiling admits, all distinct and
//!   none the policy's own;
//! * a repeat at the second and at the third element, a repeat of the policy's
//!   own Region, the policy's own Region as the first and as a later element, and
//!   a destination that names no Region at all;
//! * each row in both places a request states the settings (the request body and
//!   inside `PolicyDetails`) and through both write paths (the create and the
//!   update, which run the one rule);
//! * every row in two home Regions, so the refused Region is read off the
//!   request rather than from any fixed value.
//!
//! Every refusal is checked to have stored and changed nothing, and every
//! accepted list is read back through `GetLifecyclePolicy`.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The one `PolicyClassValues` member, which is the class the settings belong to:
/// `CrossRegionCopyConfiguration` is "[MultiAvailabilityZone policies only]"
/// (`smithy_query(query="shape", shape="PolicyClassValues")` and
/// `smithy_query(query="doc", shape="CreateLifecyclePolicyRequest",
/// member="CrossRegionCopyConfiguration")`).
const MULTI_AVAILABILITY_ZONE_POLICY: &str = "MULTI_AVAILABILITY_ZONE_POLICY";

/// The Regions a row's policy is created in. Every row runs in each of them, so
/// the Region the refusal is about is the one the request was signed for.
const HOME_REGIONS: [&str; 2] = ["us-east-1", "eu-west-1"];

/// Destination Regions a row copies to, each matching `TargetRegion`'s
/// `^([a-z]+-){2,3}\d$`. A row uses the first three that are not its own home
/// Region, so no accepted list names the policy's Region.
const DESTINATION_POOL: [&str; 4] = ["us-west-2", "eu-west-1", "ap-northeast-1", "ca-central-1"];

/// The modelled client error this service answers for a refused parameter, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// The fixed text of each refusal, which is the sentence that rules the list
/// out.
const ONLY_ONCE_SENTENCE: &str = "You can specify each Region only once.";
const NOT_THE_POLICYS_REGION_SENTENCE: &str =
    "You can't specify the Region in which the policy is created.";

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
        self.body["Message"]
            .as_str()
            .or_else(|| self.body["message"].as_str())
            .unwrap_or_default()
    }

    /// The ids `GetLifecyclePolicies` reported.
    fn listed_ids(&self) -> Vec<String> {
        self.body["Policies"]
            .as_array()
            .map(|summaries| {
                summaries
                    .iter()
                    .map(|summary| summary["PolicyId"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// A SigV4 credential scope naming this service in `region` — what makes a call
/// a call to that region's endpoint.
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

async fn update(router: &MultiServiceRouter, region: &str, id: &str, request: Value) -> Answer {
    call(
        router,
        region,
        "PATCH",
        &format!("/policies/{id}"),
        Some(request),
    )
    .await
}

async fn delete(router: &MultiServiceRouter, region: &str, id: &str) -> Answer {
    call(router, region, "DELETE", &format!("/policies/{id}"), None).await
}

/// The ids the region holds, read through `GetLifecyclePolicies`.
async fn listed_ids(router: &MultiServiceRouter, region: &str) -> Vec<String> {
    call(router, region, "GET", "/policies", None)
        .await
        .listed_ids()
}

fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// A complete custom EBS snapshot policy configuration, which is what a policy
/// of the class is configured from (`LifecyclePolicy$DefaultPolicy`: "`false` -
/// the policy is a custom policy or a MultiAvailabilityZone policy").
fn snapshot_details() -> Value {
    json!({
        "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
        "ResourceTypes": ["VOLUME"],
        "TargetTags": [{"Key": "tier", "Value": "prod"}],
        "Schedules": [{
            "Name": "daily",
            "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
            "RetainRule": {"Count": 3},
        }],
    })
}

/// The cross-Region copy settings carrying `destinations`:
/// `{"CopyInterval": {...}, "Destinations": [...]}`
/// (`smithy_query(query="shape", shape="CrossRegionCopyConfiguration")` —
/// `CopyInterval` is `{Interval, IntervalUnit}` with `CopyIntervalUnitValues`
/// `DAYS | HOURS`).
fn copy_configuration(destinations: &[Value]) -> Value {
    json!({
        "CopyInterval": {"Interval": 1, "IntervalUnit": "HOURS"},
        "Destinations": destinations,
    })
}

/// One destination naming `region`.
fn destination(region: &str) -> Value {
    json!({"TargetRegion": region})
}

/// A row's case as a `Description`: the member's `@pattern` is
/// `^[0-9A-Za-z _-]+$` and its `@length` is 0..500
/// (`smithy_query(query="shape", shape="PolicyDescription")`), so anything else
/// a case name spells is written as a dash.
fn description(case: &str) -> String {
    case.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, ' ' | '_' | '-') {
                character
            } else {
                '-'
            }
        })
        .take(500)
        .collect()
}

/// Where ONE request states the settings — the two alternative places
/// `CrossRegionCopyConfiguration` is declared in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// The request body's own member.
    Body,
    /// The same member inside the configuration structure.
    Details,
}

impl Place {
    fn case(self) -> &'static str {
        match self {
            Place::Body => "stated in the request body",
            Place::Details => "stated inside PolicyDetails",
        }
    }

    /// How a refusal qualifies the member stated here, as every other refused
    /// nested parameter is qualified.
    fn prefix(self) -> &'static str {
        match self {
            Place::Body => "CrossRegionCopyConfiguration.",
            Place::Details => "PolicyDetails.CrossRegionCopyConfiguration.",
        }
    }

    /// A create of a policy of the class whose settings are stated here.
    ///
    /// Such a create states the parameters of the policy it creates in the
    /// request body and carries no configuration structure at all
    /// (`policy_class_states_its_parameters_in_the_request_body.rs`), so only
    /// [`Place::Body`] is a place a create of one can state them in.
    fn create_request(self, case: &str, configuration: &Value) -> Value {
        let mut request = json!({
            "ExecutionRoleArn": role_arn(),
            "Description": description(case),
            "State": "ENABLED",
            "PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY,
        });
        self.state_in(&mut request, configuration);
        request
    }

    /// A create of a CLASSLESS custom policy whose settings are stated here — the
    /// policy that may state them in neither place. Its configuration is the
    /// structure it carries, so the structure is stated whichever place the
    /// settings go in.
    fn classless_create_request(self, case: &str, configuration: &Value) -> Value {
        let mut request = json!({
            "ExecutionRoleArn": role_arn(),
            "Description": description(case),
            "State": "ENABLED",
            "PolicyDetails": snapshot_details(),
        });
        self.state_in(&mut request, configuration);
        request
    }

    /// An update whose settings are stated here. The configuration structure
    /// REPLACES the stored one wholesale, so the body half states the structure
    /// too when that is where the member goes.
    fn update_request(self, configuration: &Value) -> Value {
        let mut request = json!({});
        if self == Place::Details {
            request["PolicyDetails"] = snapshot_details();
        }
        self.state_in(&mut request, configuration);
        request
    }

    fn state_in(self, request: &mut Value, configuration: &Value) {
        match self {
            Place::Body => request["CrossRegionCopyConfiguration"] = configuration.clone(),
            Place::Details => {
                request["PolicyDetails"]["CrossRegionCopyConfiguration"] = configuration.clone()
            }
        }
    }
}

/// What the service owes one request.
#[derive(Debug, Clone)]
enum Owed {
    /// Every destination names a Region other than the policy's own, once, so
    /// the settings are applied.
    Accepted,
    /// Refused, naming the element of the list at fault, the Region it names and
    /// the sentence that rules it out.
    Refused {
        /// The 1-based position of the element the refusal names, as the
        /// validation path numbers a list element.
        element: usize,
        region: String,
        sentence: &'static str,
    },
}

/// One row: the destination list stated and what the service owes.
struct DestinationCase {
    case: String,
    destinations: Vec<Value>,
    owed: Owed,
}

/// Assert `answer` satisfies `owed` for settings stated in `place`.
fn assert_owed(case: &str, answer: &Answer, owed: &Owed, place: Place) {
    match owed {
        Owed::Accepted => assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        ),
        Owed::Refused {
            element,
            region,
            sentence,
        } => {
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
            let message = answer.message();
            for named in [
                format!("{}Destinations[{element}].TargetRegion", place.prefix()),
                region.clone(),
                (*sentence).to_string(),
            ] {
                assert!(
                    message.contains(&named),
                    "case {case:?}: the refusal must name {named:?}, got {message:?}"
                );
            }
            // The rule is about the elements of one list nested inside a request
            // parameter, not about two of the request's own parameters, so
            // neither structured parameter list is filled in.
            for list in ["RequiredParameters", "MutuallyExclusiveParameters"] {
                let reported = at(&answer.body, &format!("/{list}"));
                assert_eq!(
                    reported,
                    Value::Null,
                    "case {case:?}: {list} must be absent, got {reported:?}"
                );
            }
        }
    }
}

/// The three destination Regions a row copies to in `home`: the pool's first
/// three entries that are not the policy's own Region.
fn elsewhere(home: &str) -> Vec<&'static str> {
    DESTINATION_POOL
        .into_iter()
        .filter(|region| *region != home)
        .take(3)
        .collect()
}

/// Every row, for a policy created in `home`.
fn rows(home: &str) -> Vec<DestinationCase> {
    let away = elsewhere(home);
    let (first, second, third) = (away[0], away[1], away[2]);
    vec![
        DestinationCase {
            case: format!("one destination, {first}"),
            destinations: vec![destination(first)],
            owed: Owed::Accepted,
        },
        DestinationCase {
            case: "the three distinct destinations the ceiling admits".to_string(),
            destinations: vec![
                destination(first),
                destination(second),
                destination(third),
            ],
            owed: Owed::Accepted,
        },
        DestinationCase {
            case: "a destination that names no Region beside one that does".to_string(),
            destinations: vec![json!({}), destination(first)],
            owed: Owed::Accepted,
        },
        DestinationCase {
            case: format!("{first} twice"),
            destinations: vec![destination(first), destination(first)],
            owed: Owed::Refused {
                element: 2,
                region: first.to_string(),
                sentence: ONLY_ONCE_SENTENCE,
            },
        },
        DestinationCase {
            case: format!("{first} repeated past another Region"),
            destinations: vec![
                destination(first),
                destination(second),
                destination(first),
            ],
            owed: Owed::Refused {
                element: 3,
                region: first.to_string(),
                sentence: ONLY_ONCE_SENTENCE,
            },
        },
        DestinationCase {
            case: "the policy's own Region alone".to_string(),
            destinations: vec![destination(home)],
            owed: Owed::Refused {
                element: 1,
                region: home.to_string(),
                sentence: NOT_THE_POLICYS_REGION_SENTENCE,
            },
        },
        DestinationCase {
            case: "the policy's own Region after another".to_string(),
            destinations: vec![destination(first), destination(home)],
            owed: Owed::Refused {
                element: 2,
                region: home.to_string(),
                sentence: NOT_THE_POLICYS_REGION_SENTENCE,
            },
        },
        DestinationCase {
            case: "the policy's own Region twice".to_string(),
            // Both sentences at once: the element is refused for naming the
            // policy's Region, which it breaks on its own.
            destinations: vec![destination(home), destination(home)],
            owed: Owed::Refused {
                element: 1,
                region: home.to_string(),
                sentence: NOT_THE_POLICYS_REGION_SENTENCE,
            },
        },
        DestinationCase {
            case: "the policy's own Region past a destination that names none".to_string(),
            destinations: vec![json!({}), destination(home)],
            owed: Owed::Refused {
                element: 2,
                region: home.to_string(),
                sentence: NOT_THE_POLICYS_REGION_SENTENCE,
            },
        },
    ]
}

/// RULE: a policy's cross-Region copy destinations name each Region at most once
/// and never the Region the policy is created in — wherever the request states
/// them, on the create and on the update, in whichever Region the policy lives.
#[tokio::test]
async fn a_destination_list_names_each_region_once_and_never_the_policys_own() {
    let router = emulator();

    for home in HOME_REGIONS {
        let baseline = copy_configuration(&[destination(elsewhere(home)[0])]);

        // The create: a policy of the class states its settings in the request
        // body, which is the one place a create of one states a parameter in. A
        // region holds one policy of the class, so an accepted row's policy is
        // read back and then deleted, which releases the class for the next row.
        let place = Place::Body;
        for row in rows(home) {
            let case = format!("{} in {home}, {} (create)", row.case, place.case());
            let configuration = copy_configuration(&row.destinations);
            let answer = create(&router, home, place.create_request(&case, &configuration)).await;
            assert_owed(&case, &answer, &row.owed, place);
            match row.owed {
                Owed::Accepted => {
                    let id = answer.policy_id();
                    assert_eq!(
                        at(
                            get(&router, home, &id).await.policy(),
                            "/PolicyDetails/CrossRegionCopyConfiguration"
                        ),
                        configuration,
                        "case {case:?}: the read must report the stored copy settings"
                    );
                    let deleted = delete(&router, home, &id).await;
                    assert_eq!(
                        deleted.status, 200,
                        "case {case:?}: the accepted policy must be deleted, got {} with {:?}",
                        deleted.status, deleted.body
                    );
                }
                Owed::Refused { .. } => assert_eq!(
                    listed_ids(&router, home).await,
                    Vec::<String>::new(),
                    "case {case:?}: a refused create must mint nothing"
                ),
            }
        }

        // The update: one subject policy of the class, patched by every row.
        let subject = create(
            &router,
            home,
            Place::Body.create_request("the subject policy", &baseline),
        )
        .await;
        assert_eq!(
            subject.status, 200,
            "the subject policy must be created in {home}, got {} with {:?}",
            subject.status, subject.body
        );
        let subject = subject.policy_id();

        for place in [Place::Body, Place::Details] {
            for row in rows(home) {
                let case = format!("{} in {home}, {} (update)", row.case, place.case());
                let configuration = copy_configuration(&row.destinations);
                let stored_before = at(
                    get(&router, home, &subject).await.policy(),
                    "/PolicyDetails",
                );
                let answer =
                    update(&router, home, &subject, place.update_request(&configuration)).await;
                assert_owed(&case, &answer, &row.owed, place);
                let read = at(
                    get(&router, home, &subject).await.policy(),
                    "/PolicyDetails",
                );
                match row.owed {
                    Owed::Accepted => {
                        assert_eq!(
                            at(&read, "/CrossRegionCopyConfiguration"),
                            configuration,
                            "case {case:?}: the read must report the settings the update wrote"
                        );
                        // Leave the subject holding the accepted settings again,
                        // so the next row compares against a known state.
                        let restored = update(
                            &router,
                            home,
                            &subject,
                            Place::Body.update_request(&baseline),
                        )
                        .await;
                        assert_eq!(
                            restored.status, 200,
                            "case {case:?}: the subject must be restored, got {} with {:?}",
                            restored.status, restored.body
                        );
                    }
                    Owed::Refused { .. } => assert_eq!(
                        read, stored_before,
                        "case {case:?}: a refused update must leave the stored configuration alone"
                    ),
                }
            }
        }

        let deleted = delete(&router, home, &subject).await;
        assert_eq!(
            deleted.status, 200,
            "the subject policy must be deleted in {home}, got {} with {:?}",
            deleted.status, deleted.body
        );
    }
}

/// A policy that may not state the settings AT ALL is refused for the parameter
/// itself — the one the caller has to remove — and not for either sentence:
/// `CrossRegionCopyConfiguration` is "[MultiAvailabilityZone policies only]", so
/// a classless custom policy has no destination list for them to be asked about.
#[tokio::test]
async fn a_policy_of_another_kind_is_refused_for_the_parameter_it_may_not_state() {
    let router = emulator();
    let home = HOME_REGIONS[0];

    for place in [Place::Body, Place::Details] {
        let case = format!("a classless custom policy, {}", place.case());
        let configuration = copy_configuration(&[destination(home), destination(home)]);
        let request = place.classless_create_request(&case, &configuration);

        let answer = create(&router, home, request).await;
        assert_eq!(
            answer.status, INVALID_REQUEST_STATUS,
            "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
            answer.status, answer.body
        );
        let message = answer.message();
        assert!(
            message.contains("CrossRegionCopyConfiguration"),
            "case {case:?}: the refusal must name the parameter the policy may not state, \
             got {message:?}"
        );
        for sentence in [ONLY_ONCE_SENTENCE, NOT_THE_POLICYS_REGION_SENTENCE] {
            assert!(
                !message.contains(sentence),
                "case {case:?}: a policy that may not state the parameter is not refused for \
                 the destination sentences, got {message:?}"
            );
        }
        assert_eq!(
            listed_ids(&router, home).await,
            Vec::<String>::new(),
            "case {case:?}: a refused create must mint nothing"
        );
    }
}
