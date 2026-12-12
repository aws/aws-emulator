// SPDX-License-Identifier: CC0-1.0

//! The ONE reading of a schedule rule's interval, exercised through both policy
//! writing operations.
//!
//! The rule under test: the interval this service itself materializes onto a
//! stored schedule — reported by every read of such a policy, and so a value
//! this API's own responses carry rather than one a request asked for — states
//! no interval, and every check that judges what a request asked for reads it
//! the same way. The crate now has exactly one reading of such a value, shared
//! by the three checks that used to compare against the filler themselves:
//!
//! * the creation interval a schedule's `CreateRule` states, which decides both
//!   the documented form that rule is stated in and whether the value falls in
//!   the set `CreateRule$Interval` publishes;
//! * the either/or form every rule nested in a schedule states, whose interval
//!   half the `RetainRule`, the `FastRestoreRule`, the `DeprecateRule` and the
//!   archive tier are all judged by;
//! * the period a `DeprecateRule` or a `RetainRule` states, which is what bounds
//!   how much a deprecation rule may deprecate.
//!
//! Each row drives one of those three checks through `CreateLifecyclePolicy` and
//! `UpdateLifecyclePolicy`, and each is paired with a contrast row that states a
//! value of its own on the very same member, so a reading that treated the
//! filler as a stated value — or a stated value as the filler — is caught on
//! either side.
//!
//! The two members the service materializes are the two that can carry the
//! filler in a request: `CreateRule$Interval`, whose modelled `@range(min: 1)`
//! is withheld from the boundary walk so the value a read reports reaches the
//! handler, and `RetainRule$Interval`, which targets
//! `StandardTierRetainRuleInterval` (`@range(min: 0)`,
//! `smithy_query(query="shape", shape="StandardTierRetainRuleInterval")`). Every
//! other interval in these rules targets `Interval` (`@range(min: 1)`), so no
//! request can state the filler for one.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "us-west-2";

/// The modelled client error this service answers for a refused parameter, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// The interval a read reports for a rule that stated none: the value the
/// service materializes.
const MATERIALIZED_INTERVAL: i64 = 0;

/// `IntervalUnitValues` offers `HOURS` alone
/// (`smithy_query(query="shape", shape="IntervalUnitValues")`).
const CREATE_INTERVAL_UNIT: &str = "HOURS";

/// How the schedule under test is named, so a refusal can be seen to blame it.
const SUBJECT_SCHEDULE: &str = "under-test";

/// Which kind of custom policy a row's configuration describes: a `DeprecateRule`
/// is `[Custom AMI policies only]` and a `FastRestoreRule` is
/// `[Custom snapshot policies only]`, so each row names the kind whose
/// documentation declares the rule it drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PolicyKind {
    Snapshot,
    Image,
}

impl PolicyKind {
    fn policy_type(self) -> &'static str {
        match self {
            PolicyKind::Snapshot => "EBS_SNAPSHOT_MANAGEMENT",
            PolicyKind::Image => "IMAGE_MANAGEMENT",
        }
    }

    fn resource_type(self) -> &'static str {
        match self {
            PolicyKind::Snapshot => "VOLUME",
            PolicyKind::Image => "INSTANCE",
        }
    }

    /// A configuration of this kind carrying `schedules`.
    fn details(self, schedules: Value) -> Value {
        json!({
            "PolicyType": self.policy_type(),
            "ResourceTypes": [self.resource_type()],
            "TargetTags": [{"Key": "backup", "Value": "nightly"}],
            "Schedules": schedules,
        })
    }
}

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,3}){0,2}:iam::\d+:role/`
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
}

/// A SigV4 credential scope naming this service — what routes the request to dlm.
fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{REGION}.amazonaws.com"))
        .header("authorization", signed_for(REGION));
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

async fn update(router: &MultiServiceRouter, id: &str, request: Value) -> Answer {
    call(router, "PATCH", &format!("/policies/{id}"), Some(request)).await
}

fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// A create request carrying `configuration` on top of the three members the
/// model marks `@required`. `description` is spelled in the characters
/// `PolicyDescription`'s `@pattern(^[0-9A-Za-z _-]+$)` admits, so a case name is
/// never what gets refused.
fn create_request(description: &str, configuration: Value) -> Value {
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
    json!({
        "ExecutionRoleArn": role_arn(),
        "Description": if spelled.is_empty() { "a policy".to_string() } else { spelled },
        "State": "ENABLED",
        "PolicyDetails": configuration,
    })
}

/// What the service owes a configuration.
#[derive(Debug, Clone, Copy)]
enum Owed {
    /// Applied: nothing in the configuration states what the row's check
    /// refuses.
    Accepted,
    /// Refused, with a message carrying this fragment — the sentence the check
    /// under test refuses by.
    Refused(&'static str),
}

/// One configuration, and what the check it drives owes it.
struct Row {
    case: &'static str,
    kind: PolicyKind,
    /// The `Schedule` members under test, merged over the schedule's name.
    schedule: Value,
    owed: Owed,
}

/// The schedule a row drives, named so a refusal can be seen to blame it.
fn schedule_for(row: &Row) -> Value {
    let mut schedule = json!({"Name": SUBJECT_SCHEDULE});
    for (member, value) in row
        .schedule
        .as_object()
        .expect("a row states its schedule as a JSON object")
    {
        schedule[member] = value.clone();
    }
    schedule
}

/// Assert `answer` satisfies `owed`.
fn assert_owed(case: &str, answer: &Answer, owed: Owed) {
    match owed {
        Owed::Accepted => assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        ),
        Owed::Refused(fragment) => {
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
            assert!(
                answer.message().contains(fragment),
                "case {case:?}: the refusal must say {fragment:?}, got {:?}",
                answer.message()
            );
            assert!(
                answer.message().contains(&format!("{{{SUBJECT_SCHEDULE}}}")),
                "case {case:?}: the refusal must name the schedule carrying the fault, got {:?}",
                answer.message()
            );
        }
    }
}

/// A policy of `kind` holding a configuration the service accepts, for the
/// update rows to patch: `PolicyDetails$PolicyType` cannot be changed by an
/// update, so a row's update is driven against a subject of its own kind.
async fn subject(router: &MultiServiceRouter, kind: PolicyKind) -> String {
    let created = create(
        router,
        create_request(
            "stated interval subject",
            kind.details(json!([{
                "Name": "daily",
                "CreateRule": {"Interval": 24, "IntervalUnit": CREATE_INTERVAL_UNIT},
                "RetainRule": {"Count": 7},
            }])),
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the {kind:?} subject policy must be created, got {} with {:?}",
        created.status, created.body
    );
    created.policy_id()
}

/// The rows: each of the three checks that share the one reading, driven over
/// the materialized filler and over a value the request states on the same
/// member.
fn rows() -> Vec<Row> {
    vec![
        // THE CREATION INTERVAL. A cron-driven rule reports the filler beside
        // its expression, so the filler must state neither the interval form
        // nor a value for the supported set to judge.
        Row {
            case: "the filler on a cron-driven CreateRule states no creation interval",
            kind: PolicyKind::Snapshot,
            schedule: json!({
                "CreateRule": {
                    "CronExpression": "cron(0 12 * * ? *)",
                    "Interval": MATERIALIZED_INTERVAL,
                },
                "RetainRule": {"Count": 7},
            }),
            owed: Owed::Accepted,
        },
        Row {
            case: "a stated interval on a cron-driven CreateRule states both forms",
            kind: PolicyKind::Snapshot,
            schedule: json!({
                "CreateRule": {"CronExpression": "cron(0 12 * * ? *)", "Interval": 24},
                "RetainRule": {"Count": 7},
            }),
            owed: Owed::Refused(
                "Interval based CreateRule and Cron based CreateRule cannot both be present",
            ),
        },
        Row {
            // A stated interval IS judged against the set the member publishes:
            // "The supported values are 1, 2, 3, 4, 6, 8, 12, and 24"
            // (`smithy_query(query="doc", shape="CreateRule", member="Interval")`).
            case: "a stated creation interval outside the supported set is refused",
            kind: PolicyKind::Snapshot,
            schedule: json!({
                "CreateRule": {"Interval": 5, "IntervalUnit": CREATE_INTERVAL_UNIT},
                "RetainRule": {"Count": 7},
            }),
            owed: Owed::Refused(
                "The parameter CreateRule.Interval in schedule {under-test} was 5. The supported \
                 values are 1, 2, 3, 4, 6, 8, 12, 24.",
            ),
        },
        // THE EITHER/OR FORM. A count-based retention rule reports the filler
        // beside its count, so the filler must not state the interval form the
        // count excludes.
        Row {
            case: "the filler on a count-based RetainRule states no interval form",
            kind: PolicyKind::Snapshot,
            schedule: json!({
                "CreateRule": {"Interval": 24, "IntervalUnit": CREATE_INTERVAL_UNIT},
                "RetainRule": {"Count": 7, "Interval": MATERIALIZED_INTERVAL},
            }),
            owed: Owed::Accepted,
        },
        Row {
            case: "a stated interval on a count-based RetainRule states both forms",
            kind: PolicyKind::Snapshot,
            schedule: json!({
                "CreateRule": {"Interval": 24, "IntervalUnit": CREATE_INTERVAL_UNIT},
                "RetainRule": {"Count": 7, "Interval": 3},
            }),
            owed: Owed::Refused(
                "Count based RetainRule and interval based RetainRule cannot both be present",
            ),
        },
        // THE PERIOD A RULE STATES. A retention whose interval is the filler
        // publishes no period, so it bounds no deprecation; a retention that
        // states one does.
        Row {
            case: "the filler on a RetainRule states no retention period to bound a deprecation",
            kind: PolicyKind::Image,
            schedule: json!({
                "CreateRule": {"Interval": 24, "IntervalUnit": CREATE_INTERVAL_UNIT},
                "RetainRule": {"Interval": MATERIALIZED_INTERVAL, "IntervalUnit": "DAYS"},
                "DeprecateRule": {"Interval": 1, "IntervalUnit": "DAYS"},
            }),
            owed: Owed::Accepted,
        },
        Row {
            case: "a stated retention period bounds the deprecation beside it",
            kind: PolicyKind::Image,
            schedule: json!({
                "CreateRule": {"Interval": 24, "IntervalUnit": CREATE_INTERVAL_UNIT},
                "RetainRule": {"Interval": 1, "IntervalUnit": "DAYS"},
                "DeprecateRule": {"Interval": 2, "IntervalUnit": "DAYS"},
            }),
            owed: Owed::Refused(
                "The parameter DeprecateRule.Interval in schedule {under-test} was 2 DAYS. The \
                 period must be less than or equal to the schedule's retention period, which is \
                 1 DAYS.",
            ),
        },
    ]
}

/// RULE — the interval this service materializes states no interval, and every
/// check that judges what a request asked for reads it that way: through
/// `CreateLifecyclePolicy` and through `UpdateLifecyclePolicy`, for the creation
/// interval, for the either/or form of a nested rule, and for the period a rule
/// states.
#[tokio::test]
async fn the_materialized_interval_states_nothing_to_every_check_that_reads_one() {
    let router = emulator();
    let snapshot_subject = subject(&router, PolicyKind::Snapshot).await;
    let image_subject = subject(&router, PolicyKind::Image).await;

    for row in rows() {
        let details = row.kind.details(json!([schedule_for(&row)]));

        let created = create(&router, create_request(row.case, details.clone())).await;
        assert_owed(row.case, &created, row.owed);
        if matches!(row.owed, Owed::Accepted) {
            // Read back: each interval member reports what the request stated,
            // and the filler where it stated nothing.
            let stored = at(get(&router, &created.policy_id()).await.policy(), "/PolicyDetails");
            for rule in ["CreateRule", "RetainRule"] {
                let pointer = format!("/Schedules/0/{rule}/Interval");
                let reported = at(&stored, &pointer);
                let expected = match at(&details, &pointer) {
                    Value::Null => json!(MATERIALIZED_INTERVAL),
                    stated => stated,
                };
                assert_eq!(
                    reported, expected,
                    "case {:?}: {rule}.Interval must be reported as the stated interval or the \
                     materialized one, got {reported:?}",
                    row.case
                );
            }
        }

        let subject_id = match row.kind {
            PolicyKind::Snapshot => &snapshot_subject,
            PolicyKind::Image => &image_subject,
        };
        let before = at(get(&router, subject_id).await.policy(), "/PolicyDetails");
        let updated = update(&router, subject_id, json!({"PolicyDetails": details.clone()})).await;
        assert_owed(row.case, &updated, row.owed);
        let after = at(get(&router, subject_id).await.policy(), "/PolicyDetails");
        match row.owed {
            Owed::Accepted => assert_eq!(
                at(&after, "/Schedules/0/Name"),
                json!(SUBJECT_SCHEDULE),
                "case {:?}: an accepted update must store the configuration it was given, got \
                 {after:?}",
                row.case
            ),
            Owed::Refused(_) => assert_eq!(
                after, before,
                "case {:?}: a refused update must leave the stored configuration as it was, got \
                 {after:?}",
                row.case
            ),
        }
    }
}
