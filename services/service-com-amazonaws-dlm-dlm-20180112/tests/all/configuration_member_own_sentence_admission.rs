// SPDX-License-Identifier: CC0-1.0

//! Which policies may state a configuration member, end to end over HTTP.
//!
//! The rule under test: a configuration member is admitted for exactly the
//! policies its OWN `[... only]` sentence names, and for no narrower set — a
//! member whose sentence names no target resource type is admitted whichever
//! resource type the policy targets, and a member whose sentence names the
//! MultiAvailabilityZone class beside the default policies is admitted for a
//! policy of that class. Both write paths read the same admission, so what a
//! `CreateLifecyclePolicy` may state an `UpdateLifecyclePolicy` may patch, and
//! an accepted member is stored once and reported by every later read.
//!
//! The members and their sentences come from the model
//! (`smithy_query(query="shape", shape="Exclusions")`,
//! `smithy_query(query="shape", shape="CreateLifecyclePolicyRequest")`,
//! `smithy_query(query="shape", shape="UpdateLifecyclePolicyRequest")` and
//! `smithy_query(query="shape", shape="PolicyDetails")`):
//!
//! * `Exclusions$ExcludeTags` — "[Default and MultiAvailabilityZone policies
//!   only] Specifies the tags of the volumes or instances to exclude", which
//!   names no target, while its siblings `ExcludeBootVolumes` and
//!   `ExcludeVolumeTypes` are "[Default and MultiAvailabilityZone policies for
//!   EBS snapshots only]", which is the kind that targets volumes;
//! * `CopyTags` and `Exclusions` — "[Default and MultiAvailabilityZone policies
//!   only]", against the rest of that set (`CreateInterval`, `RetainInterval`,
//!   `ExtendDeletion`, `CrossRegionCopyTargets`, and the member that states
//!   which kind of default policy to create), which names the default policies
//!   alone.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the
//! same path a client takes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,4}){0,2}:iam::\d+:role/`
/// in the emulator's own account, so `iam:PassRole` is granted.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AWSDataLifecycleManagerDefaultRole";

/// The region every case is signed for. One emulator per case, so no case shares
/// a region's stored policies — or the count the policy class publishes — with
/// another.
const REGION: &str = "us-east-1";

/// Every `DefaultPolicyTypeValues` member: the two kinds of default policy, one
/// targeting volumes and one targeting instances
/// (`smithy_query(query="doc", shape="PolicyDetails", member="ResourceType")`).
const DEFAULT_POLICY_KINDS: [&str; 2] = ["VOLUME", "INSTANCE"];

/// The one `PolicyClassValues` member (`smithy_query(query="shape",
/// shape="PolicyClassValues")`).
const MULTI_AVAILABILITY_ZONE_POLICY: &str = "MULTI_AVAILABILITY_ZONE_POLICY";

/// `PolicyDetails$PolicyLanguage`: "`SIMPLIFIED` To create a default or
/// MultiAvailabilityZone policy."
const SIMPLIFIED: &str = "SIMPLIFIED";

/// The modelled refusal of a member the policy does not admit, and its
/// `@httpError` status.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;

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
}

/// A SigV4 credential scope naming this service in `REGION` — what makes a call
/// a call to that region's endpoint.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answer {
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

async fn patch(router: &MultiServiceRouter, id: &str, request: Value) -> Answer {
    call(router, "PATCH", &format!("/policies/{id}"), Some(request)).await
}

async fn get(router: &MultiServiceRouter, id: &str) -> Answer {
    call(router, "GET", &format!("/policies/{id}"), None).await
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
        "ExecutionRoleArn": ROLE_ARN,
        "Description": if spelled.is_empty() { "a policy".to_string() } else { spelled },
        "State": "ENABLED",
    });
    let body = request.as_object_mut().expect("the request is an object");
    for (name, value) in extra.as_object().expect("the extra members are an object") {
        body.insert(name.clone(), value.clone());
    }
    request
}

/// A custom EBS snapshot policy's `PolicyDetails` — the configuration a policy
/// of the MultiAvailabilityZone class is created from, which "create[s] EBS
/// snapshots only".
fn snapshot_details() -> Value {
    json!({
        "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
        "ResourceTypes": ["VOLUME"],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": [{
            "Name": "daily",
            "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
            "RetainRule": {"Count": 7},
        }],
    })
}

/// The two places a request may state a `[Default policies only]` member in:
/// "either in the request body, or in the PolicyDetails request structure, but
/// not both".
#[derive(Debug, Clone, Copy)]
enum Place {
    Body,
    Details,
}

impl Place {
    fn label(self) -> &'static str {
        match self {
            Place::Body => "the request body",
            Place::Details => "PolicyDetails",
        }
    }
}

/// Tags of a policy's exclusions, as many as `count` — one row of the value
/// column, sized at a published bound of `ExcludeTagsList`
/// (`@length(min: 0, max: 50)`) or between them.
fn exclude_tags(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({"Key": format!("skip-{index}"), "Value": "never"}))
            .collect(),
    )
}

/// RULE — `Exclusions$ExcludeTags` names no target resource type, so a default
/// policy of EITHER kind states it and every later read reports it, whichever of
/// the two places the request stated the structure in.
///
/// The rows differ along what the rule generalises over: both kinds of default
/// policy, both places, and the size of the tag list at each published bound of
/// `ExcludeTagsList` (`@length(min: 0, max: 50)`) and between them.
#[tokio::test]
async fn a_default_policy_of_either_kind_states_the_exclusion_that_names_no_target() {
    for kind in DEFAULT_POLICY_KINDS {
        for place in [Place::Body, Place::Details] {
            for count in [0, 1, 2, 50] {
                let case = format!(
                    "{count} excluded tags on a default {kind} policy, stated in {}",
                    place.label()
                );
                let router = emulator();
                let tags = exclude_tags(count);
                let exclusions = json!({"ExcludeTags": tags.clone()});
                let stated = match place {
                    Place::Body => json!({
                        "DefaultPolicy": kind,
                        "Exclusions": exclusions,
                    }),
                    Place::Details => json!({
                        "PolicyDetails": {
                            "PolicyLanguage": SIMPLIFIED,
                            "ResourceType": kind,
                            "Exclusions": exclusions,
                        },
                    }),
                };

                let created = create(&router, create_request(&case, stated)).await;
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: expected HTTP 200, got {} with {:?}",
                    created.status, created.body
                );
                let id = created.policy_id();
                let read = get(&router, &id).await;
                assert_eq!(
                    at(read.policy(), "/PolicyDetails/Exclusions/ExcludeTags"),
                    tags,
                    "case {case:?}: expected the read to report {tags:?}, got {:?}",
                    at(read.policy(), "/PolicyDetails/Exclusions/ExcludeTags")
                );
            }
        }
    }
}

/// RULE, the same member on the update path — what a create may state an update
/// may patch, so adding the member to a stored default policy of either kind is
/// accepted and is what every later read reports.
#[tokio::test]
async fn an_update_patches_the_exclusion_that_names_no_target_onto_either_kind() {
    for kind in DEFAULT_POLICY_KINDS {
        for place in [Place::Body, Place::Details] {
            let case = format!(
                "excluded tags patched onto a default {kind} policy in {}",
                place.label()
            );
            let router = emulator();
            let created = create(
                &router,
                create_request(&case, json!({"DefaultPolicy": kind})),
            )
            .await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the subject policy must be created, got {} with {:?}",
                created.status, created.body
            );
            let id = created.policy_id();
            assert_eq!(
                at(get(&router, &id).await.policy(), "/PolicyDetails/Exclusions"),
                Value::Null,
                "case {case:?}: the subject policy must start with no exclusions"
            );

            let tags = exclude_tags(3);
            let exclusions = json!({"ExcludeTags": tags.clone()});
            let replacement = match place {
                Place::Body => json!({"Exclusions": exclusions}),
                Place::Details => json!({
                    "PolicyDetails": {
                        "PolicyLanguage": SIMPLIFIED,
                        "ResourceType": kind,
                        "Exclusions": exclusions,
                    },
                }),
            };
            let updated = patch(&router, &id, replacement).await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: expected HTTP 200, got {} with {:?}",
                updated.status, updated.body
            );
            let reported = at(
                get(&router, &id).await.policy(),
                "/PolicyDetails/Exclusions/ExcludeTags",
            );
            assert_eq!(
                reported, tags,
                "case {case:?}: expected the read to report {tags:?} after the update, got \
                 {reported:?}"
            );
        }
    }
}

/// The siblings whose own sentence DOES name a target: the admission is no wider
/// than each member's sentence, so an EBS-snapshot-only exclusion stays refused
/// for the kind of default policy that targets instances, naming the target and
/// the member.
#[tokio::test]
async fn the_exclusions_documented_for_ebs_snapshots_stay_refused_for_the_other_kind() {
    // Source: `smithy_query(query="shape", shape="Exclusions")` — both open
    // "[Default and MultiAvailabilityZone policies for EBS snapshots only]".
    let members: Vec<(&str, Value)> = vec![
        ("ExcludeBootVolumes", json!(true)),
        ("ExcludeBootVolumes", json!(false)),
        ("ExcludeVolumeTypes", json!(["gp3"])),
        ("ExcludeVolumeTypes", json!(["standard", "gp2", "io1"])),
    ];
    for (member, value) in members {
        for place in [Place::Body, Place::Details] {
            let case = format!(
                "{member} on a default INSTANCE policy, stated in {}",
                place.label()
            );
            let router = emulator();
            let exclusions = json!({member: value.clone()});
            let stated = match place {
                Place::Body => json!({
                    "DefaultPolicy": "INSTANCE",
                    "Exclusions": exclusions,
                }),
                Place::Details => json!({
                    "PolicyDetails": {
                        "PolicyLanguage": SIMPLIFIED,
                        "ResourceType": "INSTANCE",
                        "Exclusions": exclusions,
                    },
                }),
            };
            let answer = create(&router, create_request(&case, stated)).await;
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
                answer.message(),
                format!(
                    "The following parameter(s) are invalid for Resource Type {{INSTANCE}}: \
                     {member}"
                ),
                "case {case:?}: unexpected refusal wording, got {:?}",
                answer.message()
            );
        }
    }
}

/// RULE — a member of the `[Default policies only]` set whose sentence names the
/// MultiAvailabilityZone class beside the default policies is admitted for a
/// policy of that class, and is what every later read of that policy reports.
///
/// A create of such a policy states it in the request body, the one place such a
/// create states a parameter in
/// (`policy_class_states_its_parameters_in_the_request_body.rs` owns that rule);
/// an update of one states it in either place, the structure carrying no such
/// sentence.
///
/// The rows differ along what the rule generalises over: each such member, both
/// places an update can state it in, and both truth values of the boolean one (a
/// stated `false` is a stated member).
#[tokio::test]
async fn a_policy_of_the_class_states_the_members_whose_sentence_names_the_class() {
    // Source: `CreateLifecyclePolicyRequest$CopyTags`,
    // `PolicyDetails$CopyTags`, `CreateLifecyclePolicyRequest$Exclusions` and
    // `PolicyDetails$Exclusions` — all four open "[Default and
    // MultiAvailabilityZone policies only]".
    let members: Vec<(&str, Value)> = vec![
        ("CopyTags", json!(true)),
        ("CopyTags", json!(false)),
        ("Exclusions", json!({"ExcludeBootVolumes": true})),
        ("Exclusions", json!({"ExcludeTags": exclude_tags(2)})),
    ];
    for (member, value) in members {
        for place in [Place::Body, Place::Details] {
            let case = format!(
                "a policy of the class stating {member} as {value}, patched in {}",
                place.label()
            );
            let router = emulator();
            let mut stated = json!({"PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY});
            stated[member] = value.clone();

            let created = create(&router, create_request(&case, stated)).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: expected HTTP 200, got {} with {:?}",
                created.status, created.body
            );
            let id = created.policy_id();
            let read = get(&router, &id).await;
            let pointer = format!("/PolicyDetails/{member}");
            assert_eq!(
                at(read.policy(), &pointer),
                value,
                "case {case:?}: expected {pointer} to report {value:?}, got {:?}",
                at(read.policy(), &pointer)
            );
            // The class makes the policy no default policy, whichever of those
            // members it states.
            assert_eq!(
                at(read.policy(), "/DefaultPolicy"),
                json!(false),
                "case {case:?}: a policy of the class is not a default policy, got {:?}",
                at(read.policy(), "/DefaultPolicy")
            );

            // And an update of that policy patches the same member, in the same
            // place, onto the stored record.
            let patched_value = match member {
                "CopyTags" => json!(!value.as_bool().expect("the member is a boolean")),
                _ => json!({"ExcludeVolumeTypes": ["st1"]}),
            };
            let replacement = match place {
                Place::Body => {
                    let mut replacement = json!({});
                    replacement[member] = patched_value.clone();
                    replacement
                }
                Place::Details => {
                    let mut details = snapshot_details();
                    details[member] = patched_value.clone();
                    json!({"PolicyDetails": details})
                }
            };
            let updated = patch(&router, &id, replacement).await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: expected HTTP 200 from the update, got {} with {:?}",
                updated.status, updated.body
            );
            let reported = at(get(&router, &id).await.policy(), &pointer);
            assert_eq!(
                reported, patched_value,
                "case {case:?}: expected {pointer} to report {patched_value:?} after the \
                 update, got {reported:?}"
            );
        }
    }
}

/// The admission is no wider than each member's own sentence: the members of
/// that set whose sentence names the default policies alone stay refused for a
/// policy of the class, on the create and on the update alike, and the stored
/// policy is left as it was.
#[tokio::test]
async fn the_rest_of_that_set_stays_refused_for_a_policy_of_the_class() {
    // Source: `smithy_query(query="shape", shape="CreateLifecyclePolicyRequest")`
    // — each opens "[Default policies only]"; `CrossRegionCopyTargets` names the
    // class only to send it to `CrossRegionCopyConfiguration` instead.
    let members: Vec<(&str, Value)> = vec![
        ("CreateInterval", json!(2)),
        ("RetainInterval", json!(7)),
        ("ExtendDeletion", json!(true)),
        (
            "CrossRegionCopyTargets",
            json!([{"TargetRegion": "us-west-2"}]),
        ),
    ];
    for (member, value) in members {
        let case = format!("a policy of the class stating {member}");
        let router = emulator();

        let mut stated = json!({"PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY});
        stated[member] = value.clone();
        let answer = create(&router, create_request(&case, stated)).await;
        assert_eq!(
            answer.status, INVALID_REQUEST_STATUS,
            "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.message().contains(member)
                && answer
                    .message()
                    .contains("supported for default policies only."),
            "case {case:?}: the refusal must name {member:?} and the kind of policy it \
             belongs to, got {:?}",
            answer.message()
        );

        // The same member patched onto a stored policy of the class is refused
        // too, and changes nothing.
        let created = create(
            &router,
            create_request(
                &case,
                json!({"PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY}),
            ),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the subject policy must be created, got {} with {:?}",
            created.status, created.body
        );
        let id = created.policy_id();
        let stored = at(get(&router, &id).await.policy(), "/PolicyDetails");
        let mut replacement = json!({});
        replacement[member] = value;
        let patched = patch(&router, &id, replacement).await;
        assert_eq!(
            patched.status, INVALID_REQUEST_STATUS,
            "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS} from the update, got {} \
             with {:?}",
            patched.status, patched.body
        );
        let reported = at(get(&router, &id).await.policy(), "/PolicyDetails");
        assert_eq!(
            reported, stored,
            "case {case:?}: a refused update must leave the stored configuration as it was, \
             got {reported:?}"
        );
    }
}
