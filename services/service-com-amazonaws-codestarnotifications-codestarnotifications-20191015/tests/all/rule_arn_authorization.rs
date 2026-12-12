// SPDX-License-Identifier: CC0-1.0

//! How this service answers an `Arn` that names no notification rule of its own.
//!
//! The RULE: every operation that addresses a notification rule by ARN runs the
//! resource-based authorization check FIRST, before it looks anything up — so a value
//! outside the notification-rule ARN form (`NotificationRuleArn`'s
//! `^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$`)
//! identifies no resource of this service, nothing can authorize the caller for it, and
//! the answer is HTTP 403 `AccessDeniedException` over fixed text either side of the ARN
//! exactly as submitted. That answer is deliberately distinct from the one a WELL-FORMED
//! ARN naming no rule gets, which is each operation's own absence answer.
//!
//! Each suite asserts that rule over a TABLE: the rows differ in WHICH field of the ARN
//! form the value breaks (the resource type, the service namespace, the partition, the
//! region, the account, the resource prefix, trailing whitespace inside the id, no ARN at
//! all) crossed with every operation that carries the member, rather than pinning the one
//! malformed value an issue happened to quote.
//!
//! "Every operation that carries the member" includes the one that carries it somewhere
//! other than the JSON body: `UntagResource` binds `Arn` to `@httpLabel` and `TagKeys` to
//! `@httpQuery` (`POST /untagResource/{Arn}`), so the value under test travels in the
//! request URI and its 403 answer travels a different plumbing path from the body-carried
//! rows. Each row therefore builds a request LINE as well as a body.
//!
//! The harness (`Emulator`, `error_code`, `message`, `string`, …) is the one
//! `notification_rule_lifecycle` already builds: one shared engine behind the same
//! `MultiServiceRouter` dispatch the emulator serves production requests with; the
//! `UntagResource` request line is the one `list_tags_for_resource` already builds.

use serde_json::{json, Value};
use service_com_amazonaws_codestarnotifications_codestarnotifications_20191015 as codestar;

use crate::list_tags_for_resource::untag_path;
use crate::notification_rule_lifecycle::{error_code, message, string, Emulator};
use crate::tag_resource::{over_tag_limit_message, reserved_message};

/// The region every call in this suite is signed for.
const REGION: &str = "us-east-1";

/// A target address used wherever an operation needs one.
const TARGET: &str = "arn:aws:sns:us-east-1:123456789012:authz-topic";

/// A well-formed `CreateNotificationRule` body.
fn create_body(name: &str) -> Value {
    json!({
        "Name": name,
        "Resource": "arn:aws:codecommit:us-east-1:123456789012:MyRepo",
        "DetailType": "BASIC",
        "EventTypeIds": ["codecommit-repository-comments-on-commits"],
        "Targets": [{ "TargetType": "SNS", "TargetAddress": TARGET }],
    })
}

/// The 403 text: fixed either side of the ARN exactly as submitted.
fn not_authorized(arn: &str) -> String {
    format!(
        "You don't have sufficient permissions to perform operations on the following \
         resource: {arn}. For more information, see the notifications feature \
         documentation in the user guide for the Developer Tools console."
    )
}

/// Every operation of this service that names a notification rule by ARN — the whole set
/// whose input carries `NotificationRuleArn`, which is the set that applies the check —
/// each sent with a request that is otherwise well formed, so the ARN is the only thing
/// under test.
const RULE_ARN_OPERATIONS: &[(&str, &str)] = &[
    ("DescribeNotificationRule", "/describeNotificationRule"),
    ("DeleteNotificationRule", "/deleteNotificationRule"),
    ("UpdateNotificationRule", "/updateNotificationRule"),
    ("Subscribe", "/subscribe"),
    ("Unsubscribe", "/unsubscribe"),
    ("TagResource", "/tagResource"),
    ("ListTagsForResource", "/listTagsForResource"),
    ("UntagResource", "/untagResource"),
];

/// The request each of those operations sends for `arn`: the request LINE (the URI path,
/// with whatever the operation binds into it) and the JSON body.
fn request_for(path: &str, arn: &str) -> (String, Value) {
    match path {
        "/updateNotificationRule" => (
            path.to_string(),
            json!({ "Arn": arn, "Status": "DISABLED" }),
        ),
        "/subscribe" => (
            path.to_string(),
            json!({
                "Arn": arn,
                "Target": { "TargetType": "SNS", "TargetAddress": TARGET },
            }),
        ),
        "/unsubscribe" => (
            path.to_string(),
            json!({ "Arn": arn, "TargetAddress": TARGET }),
        ),
        "/tagResource" => (
            path.to_string(),
            json!({ "Arn": arn, "Tags": { "team": "dev" } }),
        ),
        // The one operation that carries neither member in the body: the ARN is a path
        // segment and the keys are the query string, so the whole request is its line.
        "/untagResource" => (untag_path(arn, &["team"]), json!({})),
        _ => (path.to_string(), json!({ "Arn": arn })),
    }
}

/// The malformed forms, each breaking ONE field of the ARN form. `id` is the rule id of a
/// rule that really exists, so nothing in a row depends on the resource being absent.
fn malformed_forms(id: &str) -> Vec<(String, String)> {
    vec![
        (
            "the resource-type segment is not notificationrule".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:wrongsegment/{id}"),
        ),
        (
            "another service's namespace".to_string(),
            format!("arn:aws:codepipeline:{REGION}:000000000000:notificationrule/{id}"),
        ),
        (
            "a partition that is not an aws one".to_string(),
            format!("arn:notaws:codestar-notifications:{REGION}:000000000000:notificationrule/{id}"),
        ),
        (
            "an empty region".to_string(),
            format!("arn:aws:codestar-notifications::000000000000:notificationrule/{id}"),
        ),
        (
            "an account that is not twelve digits".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:12345:notificationrule/{id}"),
        ),
        (
            "an account that is not digits at all".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:00000000000a:notificationrule/{id}"),
        ),
        (
            "no resource prefix at all".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:{id}"),
        ),
        (
            "an id that ends on whitespace".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:notificationrule/{id} "),
        ),
        (
            "not an ARN at all".to_string(),
            "not-an-arn".to_string(),
        ),
        (
            "too few ARN fields".to_string(),
            "arn:aws:codestar-notifications:notificationrule/x".to_string(),
        ),
    ]
}

/// RULE: a value outside the notification-rule ARN form is answered 403
/// `AccessDeniedException` with the fixed text either side of the submitted value — by
/// every operation that names a rule by ARN, for every field of the form it breaks.
#[tokio::test]
async fn an_arn_that_names_no_rule_of_this_service_is_not_authorized() {
    let emulator = Emulator::new();

    // A rule that really exists, so a refusal cannot be mistaken for absence.
    let created = emulator
        .ok("seed", "/createNotificationRule", &create_body("authz-seed"))
        .await;
    let arn = string(&created, "Arn");
    let id = arn
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .expect("a rule ARN carries its id");

    for (form, value) in malformed_forms(&id) {
        for (operation, path) in RULE_ARN_OPERATIONS {
            let case = format!("{operation} with {form}");
            let (line, request) = request_for(path, &value);
            let (status, body) = emulator.post(&line, &request).await;
            assert_eq!(
                status, 403,
                "case {case:?}: expected 403, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "AccessDeniedException",
                "case {case:?}: got {body}"
            );
            let stated = message(&body);
            let expected = not_authorized(&value);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // Nothing above touched the rule that exists: it still describes, with the one target
    // it was created with.
    let described = emulator
        .ok("seed", "/describeNotificationRule", &json!({ "Arn": arn }))
        .await;
    assert_eq!(
        string(&described, "Name"),
        "authz-seed",
        "a refused call must not have changed the rule, got {described}"
    );
    assert_eq!(
        described
            .get("Targets")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default(),
        1,
        "a refused call must not have changed the rule's targets, got {described}"
    );
    assert_eq!(
        string(&described, "Status"),
        "ENABLED",
        "a refused update must not have changed the status, got {described}"
    );
    assert!(
        described
            .get("Tags")
            .and_then(Value::as_object)
            .is_some_and(serde_json::Map::is_empty),
        "a refused tagging must not have tagged the rule, got {described}"
    );
}

/// RULE: a WELL-FORMED rule ARN that names no rule is a different answer — each
/// operation's own, and never the 403 above. This is what the three-way distinction
/// (403 not authorized / absent / served) rests on.
///
/// The rows differ in the form of the rule id the ARN carries, so the answer cannot be
/// keyed to one value.
#[tokio::test]
async fn a_well_formed_arn_no_rule_holds_is_not_answered_as_a_denial() {
    let emulator = Emulator::new();

    // (operation, path, expected status, expected code)
    let expectations: &[(&str, &str, u16, &str)] = &[
        (
            "DescribeNotificationRule",
            "/describeNotificationRule",
            404,
            "ResourceNotFoundException",
        ),
        (
            "UpdateNotificationRule",
            "/updateNotificationRule",
            404,
            "ResourceNotFoundException",
        ),
        ("Subscribe", "/subscribe", 404, "ResourceNotFoundException"),
        ("TagResource", "/tagResource", 404, "ResourceNotFoundException"),
        (
            "ListTagsForResource",
            "/listTagsForResource",
            404,
            "ResourceNotFoundException",
        ),
        // The ARN travels in the URI here, so this row is also what shows the absence
        // answer of the label-carried path is the operation's own and not the denial.
        (
            "UntagResource",
            "/untagResource",
            404,
            "ResourceNotFoundException",
        ),
        // Models no not-found error, so it states the absence in the one client error it
        // does model.
        ("Unsubscribe", "/unsubscribe", 400, "ValidationException"),
    ];

    for id in [
        "11111111-1111-4111-8111-111111111111",
        "r1",
        "a-notification-rule-id-of-some-length",
        "abcdef0123456789",
    ] {
        let arn =
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:notificationrule/{id}");
        for (operation, path, expected_status, expected_code) in expectations {
            let case = format!("{operation} on an absent {id}");
            let (line, request) = request_for(path, &arn);
            let (status, body) = emulator.post(&line, &request).await;
            assert_eq!(
                status, *expected_status,
                "case {case:?}: expected {expected_status}, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                *expected_code,
                "case {case:?}: got {body}"
            );
            assert_ne!(
                message(&body),
                not_authorized(&arn),
                "case {case:?}: an absent rule is not reported as a denial, got {body}"
            );
        }

        // The idempotent delete answers for the ARN it was given, absent or not.
        let deleted = emulator
            .ok(
                "absent delete",
                "/deleteNotificationRule",
                &json!({ "Arn": arn }),
            )
            .await;
        assert_eq!(
            string(&deleted, "Arn"),
            arn,
            "case {id:?}: a delete of a well-formed absent ARN stays idempotent, got {deleted}"
        );
    }
}

/// RULE: the form check is the ARN's, not the region's — an ARN of this service's own
/// form for ANOTHER region is authorized (it names a rule of this service) and is then
/// reported absent by the endpoint that does not hold it.
#[tokio::test]
async fn a_rule_arn_from_another_region_is_absent_rather_than_denied() {
    let emulator = Emulator::new();

    for (case, home, other) in [
        ("created in us-east-1", "us-east-1", "eu-west-1"),
        ("created in ap-south-1", "ap-south-1", "us-west-2"),
    ] {
        let (status, created) = emulator
            .post_in(
                home,
                "/createNotificationRule",
                // The name carries the region: a rule name is taken for the whole
                // account, so the next row cannot re-use this one's.
                &create_body(&format!("cross-region-{home}")),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must succeed, got {status} with {created}"
        );
        let arn = string(&created, "Arn");

        let (status, body) = emulator
            .post_in(other, "/describeNotificationRule", &json!({ "Arn": arn }))
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: another region reports it absent, not denied, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: got {body}"
        );
    }
}

/// RULE: the check runs FIRST — before an operation tests anything else the request
/// carries — so a value outside the rule-ARN form is answered 403 `AccessDeniedException`
/// even when the rest of the request would itself be refused.
///
/// The rows are the two paths that take tag keys from a caller (one carrying them in the
/// body, one in the query string beside a `@httpLabel` ARN) crossed with the conditions
/// those keys would otherwise be refused for — the reserved key prefix and the per-rule
/// tag count bound, taken from the constant rather than a literal — so neither the path
/// the keys travel nor the refusal they would earn can displace the denial.
#[tokio::test]
async fn the_check_precedes_every_other_test_a_request_is_subject_to() {
    let emulator = Emulator::new();
    let max = codestar::state::MAX_TAGS_PER_RULE;

    // A rule that really exists, so each row's key set can first be shown to earn its own
    // refusal when the ARN is in form — without that, a 403 for the malformed ARN would
    // say nothing about which test ran first.
    let created = emulator
        .ok("seed", "/createNotificationRule", &create_body("authz-order"))
        .await;
    let seeded = string(&created, "Arn");

    let over_limit: Vec<String> = (0..=max).map(|index| format!("key-{index}")).collect();
    let over_limit: Vec<&str> = over_limit.iter().map(String::as_str).collect();

    // (case, the keys the request names, and the status, code and text those keys earn on
    // their own — the answer the ARN check must displace)
    let key_sets: &[(&str, &[&str], u16, &str, String)] = &[
        (
            "a reserved key",
            &["aws:reserved"],
            400,
            "ValidationException",
            reserved_message(&["aws:reserved"]),
        ),
        (
            "more keys than one rule holds",
            &over_limit,
            400,
            "LimitExceededException",
            over_tag_limit_message(),
        ),
    ];

    // The two paths that take tag keys from a caller: one carrying them in the body beside
    // the ARN, one carrying them in the query string beside a `@httpLabel` ARN.
    fn requests_for(arn: &str, keys: &[&str]) -> Vec<(&'static str, String, Value)> {
        vec![
            (
                "TagResource",
                "/tagResource".to_string(),
                json!({
                    "Arn": arn,
                    "Tags": keys
                        .iter()
                        .map(|key| ((*key).to_string(), json!("v")))
                        .collect::<serde_json::Map<String, Value>>(),
                }),
            ),
            ("UntagResource", untag_path(arn, keys), json!({})),
        ]
    }

    for (keys_case, keys, own_status, own_code, own_message) in key_sets {
        // First: in form, on a rule that exists, the key set earns its own refusal — so
        // the row's keys really are a condition that answers for itself.
        for (operation, line, request) in requests_for(&seeded, keys) {
            let case = format!("{operation} on a rule that exists with {keys_case}");
            let (status, body) = emulator.post(&line, &request).await;
            assert_eq!(
                status, *own_status,
                "case {case:?}: expected {own_status}, got {status} with {body}"
            );
            assert_eq!(error_code(&body), *own_code, "case {case:?}: got {body}");
            let stated = message(&body);
            assert_eq!(
                &stated, own_message,
                "case {case:?}: expected {own_message:?}, got {stated:?}"
            );
        }

        // Then: the same keys with an ARN outside the form are answered by the check that
        // runs first, for every field of the form the value breaks.
        for (form, value) in malformed_forms("11111111-1111-4111-8111-111111111111") {
            for (operation, line, request) in requests_for(&value, keys) {
                let case = format!("{operation} with {form} and {keys_case}");
                let (status, body) = emulator.post(&line, &request).await;
                assert_eq!(
                    status, 403,
                    "case {case:?}: expected 403, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "AccessDeniedException",
                    "case {case:?}: got {body}"
                );
                let stated = message(&body);
                let expected = not_authorized(&value);
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }
    }

    // Nothing above tagged the rule that exists: every call was refused.
    let described = emulator
        .ok("seed", "/describeNotificationRule", &json!({ "Arn": seeded }))
        .await;
    assert!(
        described
            .get("Tags")
            .and_then(Value::as_object)
            .is_some_and(serde_json::Map::is_empty),
        "a refused tagging must not have tagged the rule, got {described}"
    );
}
