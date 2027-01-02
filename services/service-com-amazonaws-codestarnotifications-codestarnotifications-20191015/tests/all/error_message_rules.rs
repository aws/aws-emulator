// SPDX-License-Identifier: CC0-1.0

//! What this service's failures SAY, over the wire.
//!
//! The status and the error code of every modelled failure are asserted by the suites
//! beside this one; this suite asserts the `Message` member, which is part of the
//! contract too — a client surfaces it, parses an identifier out of it, or matches its
//! wording to classify a failure.
//!
//! Each suite asserts a RULE over a TABLE of inputs rather than one recorded request:
//!
//! * a boundary constraint refusal states the member path and the constraint the
//!   framework reported, withholds the value of a member the model marks `@sensitive`,
//!   quotes it for every other member — including a member a `@sensitive` shape merely
//!   shares a NAME with, such as a listing's filter name — and advertises the `@pattern`
//!   expression this service publishes for the member;
//! * the name-already-taken refusal is the service's FIXED text: it interpolates neither
//!   the submitted name nor the rule that holds it;
//! * a refusal that states a bound this service keeps carries the ONE sentence declared
//!   beside that bound, which interpolates the bound and nothing of the request, so every
//!   path refusing a given bound states it identically;
//! * an absent rule is reported from the SUBMITTED ARN, in the form the calling operation
//!   states — `DescribeNotificationRule` by the rule ID the ARN carries plus the sentence
//!   telling the caller to check it, the rule-changing paths as `A notification rule with
//!   the Id <identifier> was not found.`, and the three tagging-API operations, which
//!   address a generic resource rather than the rule, as `The following resource ARN was
//!   not found: <arn>. …` whether they change the tag map or only report it — so the
//!   message is per-operation rather than one string for every call;
//! * every refusal this service words itself, including the refusal of a page token on each
//!   paginated operation, holds what it quotes of a value the request carried to the ONE
//!   ceiling this tree quotes a submitted value under, so a member the model leaves
//!   unbounded cannot size a response body.
//!
//! The harness (`Emulator`, `error_code`, `string`, …) is the one
//! `notification_rule_lifecycle` already builds: one shared engine behind the same
//! `MultiServiceRouter` dispatch the emulator serves production requests with.

use serde_json::{json, Value};
use service_com_amazonaws_codestarnotifications_codestarnotifications_20191015 as codestar;

use crate::event_type_catalog_and_next_token::PAGINATED_PATHS;
use crate::list_tags_for_resource::untag_path;
use crate::notification_rule_lifecycle::{error_code, message, string, Emulator};
use crate::rule_arn_authorization::permissions_refusal;
use crate::tag_resource::over_tag_limit_message;

/// The one text this service states for a rule-name conflict, whichever operation
/// refuses: it states the name-uniqueness rule and interpolates nothing.
const TAKEN_NAME_TEXT: &str = "The notification rule was not created because another \
                              notification rule already exists with the same name. \
                              Notification rule names must be unique within an AWS \
                              account. This helps prevent exceeding the maximum allowed \
                              number of notification rules.";

/// A well-formed `CreateNotificationRule` body, which each row then breaks in ONE place.
fn create_body(name: &str) -> Value {
    json!({
        "Name": name,
        "Resource": "arn:aws:codecommit:us-east-1:123456789012:MyRepo",
        "DetailType": "BASIC",
        "EventTypeIds": ["codecommit-repository-comments-on-commits"],
        "Targets": [],
    })
}

/// An ARN of this service's own form, for a rule nothing created.
fn absent_rule_arn(region: &str, id: &str) -> String {
    format!("arn:aws:codestar-notifications:{region}:000000000000:notificationrule/{id}")
}

/// RULE: a refusal the framework raises before any handler runs is stated as
/// `N validation error(s) detected: ` over one clause per violation; a clause names the
/// member path and the constraint, quotes the submitted value only for a member the model
/// does not mark `@sensitive`, reports an absent member as `null`, and advertises the
/// `@pattern` expression this service publishes for the member.
///
/// The rows differ along what the rule generalises over: the constraint class (`@pattern`,
/// `@length` at both bounds, an absent `@required` member), whether the member is
/// `@sensitive`, how deeply the member is nested (top level, and inside a structure), and
/// which operation carries it. The expressions and bounds are the model's own
/// (`smithy_query(query="operation",operation="CreateNotificationRule,Subscribe,Unsubscribe")`).
#[tokio::test]
async fn a_boundary_refusal_withholds_a_sensitive_members_value_and_advertises_the_pattern() {
    let long_name = "n".repeat(65);
    let long_address = format!("arn:aws:sns:us-east-1:123456789012:{}", "t".repeat(300));
    let arn = absent_rule_arn("us-east-1", "11111111-1111-4111-8111-111111111111");

    let mut absent_name = create_body("placeholder");
    absent_name
        .as_object_mut()
        .expect("the body is an object")
        .remove("Name");

    // (case, path, request, the whole message expected)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "the sensitive Name outside its pattern",
            "/createNotificationRule",
            create_body("bad name!"),
            r"1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9\-_ ]+$".to_string(),
        ),
        (
            "the sensitive Name over its length maximum",
            "/createNotificationRule",
            create_body(&long_name),
            "1 validation error detected: Value at 'name' failed to satisfy constraint: Member \
             must have length less than or equal to 64"
                .to_string(),
        ),
        (
            "the sensitive Name absent",
            "/createNotificationRule",
            absent_name,
            "1 validation error detected: Value null at 'name' failed to satisfy constraint: \
             Member must not be null"
                .to_string(),
        ),
        (
            "a non-sensitive member outside its pattern",
            "/createNotificationRule",
            json!({
                "Name": "resource-case",
                "Resource": "not-an-arn",
                "DetailType": "BASIC",
                "EventTypeIds": ["codecommit-repository-comments-on-commits"],
                "Targets": [],
            }),
            r"1 validation error detected: Value 'not-an-arn' at 'resource' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[^:\s]*:[^:\s]*:[^:\s]*:[0-9]{12}:[^\s]+$".to_string(),
        ),
        (
            "a non-sensitive token outside its pattern",
            "/createNotificationRule",
            json!({
                "Name": "token-case",
                "Resource": "arn:aws:codecommit:us-east-1:123456789012:MyRepo",
                "DetailType": "BASIC",
                "EventTypeIds": ["codecommit-repository-comments-on-commits"],
                "Targets": [],
                "ClientRequestToken": "bad token",
            }),
            r"1 validation error detected: Value 'bad token' at 'clientRequestToken' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\w:/-]+$".to_string(),
        ),
        (
            "a sensitive member nested in a structure, under its length minimum",
            "/subscribe",
            json!({
                "Arn": arn,
                "Target": { "TargetType": "SNS", "TargetAddress": "" },
            }),
            "1 validation error detected: Value at 'target.targetAddress' failed to satisfy \
             constraint: Member must have length greater than or equal to 1"
                .to_string(),
        ),
        (
            "a top-level sensitive member over its length maximum",
            "/unsubscribe",
            json!({ "Arn": arn, "TargetAddress": long_address }),
            "1 validation error detected: Value at 'targetAddress' failed to satisfy constraint: \
             Member must have length less than or equal to 320"
                .to_string(),
        ),
    ];

    let emulator = Emulator::new();

    for (case, path, request, expected) in rows {
        let (status, body) = emulator.post(path, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a constraint refusal is a 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: got {body}"
        );
        let stated = message(&body);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// RULE: a constraint refusal quotes the submitted value for every member the MODEL does
/// not mark `@sensitive`, whatever that member is named — sensitivity is a property of the
/// member and its target shape, never of how the member path happens to be spelled.
///
/// The three listing operations each carry a `Filters` list whose `Name` member targets a
/// plain enum (`ListEventTypesFilterName`, `ListNotificationRulesFilterName`,
/// `ListTargetsFilterName`: no `sensitive` trait — `smithy_query(query="shape",
/// shape="ListEventTypesFilterName,ListNotificationRulesFilterName,ListTargetsFilterName")`),
/// so a name none of those enums lists is refused with the value quoted back, exactly as
/// `Resource` or `ClientRequestToken` is above — even though `NotificationRuleName`, which
/// the model DOES mark `@sensitive`, is reached at a path spelled `name` too.
///
/// The rows differ along what the rule generalises over: which operation carried the
/// filter, the form of the refused value (another listing's filter name, a lower-cased
/// spelling of a listed one, a near miss, a plain word and a long value), and the POSITION
/// the filter sits at in the list, which is what the reported path's element index is
/// taken from.
#[tokio::test]
async fn a_refused_filter_name_quotes_the_value_because_no_filter_name_is_sensitive() {
    // (the operation's path, a filter name its own enum lists, that enum's value set as
    // the clause states it) — the value sets are the model's own
    // (`smithy_query(query="shape",shape="ListEventTypesFilterName,ListNotificationRulesFilterName,ListTargetsFilterName")`).
    let listings: [(&str, &str, &[&str]); 3] = [
        (
            "/listEventTypes",
            "SERVICE_NAME",
            &["RESOURCE_TYPE", "SERVICE_NAME"],
        ),
        (
            "/listNotificationRules",
            "RESOURCE",
            &["EVENT_TYPE_ID", "CREATED_BY", "RESOURCE", "TARGET_ADDRESS"],
        ),
        (
            "/listTargets",
            "TARGET_TYPE",
            &["TARGET_TYPE", "TARGET_ADDRESS", "TARGET_STATUS"],
        ),
    ];

    // Values no filter-name enum of this model lists, so every listing refuses each of
    // them. The last is long enough to show that nothing shortens the quoted value.
    let long_name = "FILTER_".repeat(8);
    let refused_names: [(&str, &str); 5] = [
        ("a filter name of no listing", "TARGET_NAME"),
        ("a listed name lower-cased", "service_name"),
        ("a near miss of a listed name", "TARGET_ADDRESSES"),
        ("a plain word", "Name"),
        ("a long value", long_name.as_str()),
    ];

    // How many LISTED filters precede the refused one, so the reported element index
    // varies: the path numbers list elements from 1.
    let leading_counts = [0usize, 1, 3];

    let emulator = Emulator::new();

    for (path, listed, allowed) in listings {
        for (value_case, refused) in refused_names {
            for leading in leading_counts {
                let mut filters: Vec<Value> = (0..leading)
                    .map(|index| json!({ "Name": listed, "Value": format!("v-{index}") }))
                    .collect();
                filters.push(json!({ "Name": refused, "Value": "v-refused" }));
                let position = leading + 1;

                let case = format!("{value_case} at position {position} on {path}");
                let (status, body) = emulator.post(path, &json!({ "Filters": filters })).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: a constraint refusal is a 400, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "ValidationException",
                    "case {case:?}: got {body}"
                );
                let expected = format!(
                    "1 validation error detected: Value '{refused}' at \
                     'filters.{position}.member.name' failed to satisfy constraint: Member must \
                     satisfy enum value set: [{}]",
                    allowed.join(", ")
                );
                let stated = message(&body);
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }

        // The same request with every filter name listed is not refused at all: the rows
        // above fail on the NAME they submitted, not on carrying filters.
        let listed_filters: Vec<Value> = (0..3)
            .map(|index| json!({ "Name": listed, "Value": format!("v-{index}") }))
            .collect();
        let (status, body) = emulator
            .post(path, &json!({ "Filters": listed_filters }))
            .await;
        assert_eq!(
            status, 200,
            "case \"every filter name listed on {path}\": expected 200, got {status} with {body}"
        );
    }

    // The contrast, on the one member of this model that IS `@sensitive` and is reached at
    // a path spelled `name`: its value stays out of the message.
    let secret_name = "secret name!";
    let (status, body) = emulator
        .post("/createNotificationRule", &create_body(secret_name))
        .await;
    assert_eq!(
        status, 400,
        "case \"the sensitive Name outside its pattern\": expected 400, got {status} with {body}"
    );
    let stated = message(&body);
    assert_eq!(
        stated,
        r"1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9\-_ ]+$",
        "case \"the sensitive Name outside its pattern\": expected the withheld clause, got \
         {stated:?}"
    );
    assert!(
        !stated.contains(secret_name),
        "case \"the sensitive Name outside its pattern\": the value must not be echoed, got \
         {stated:?}"
    );
}

/// RULE: a refusal over a `Target` that did not carry both of its members states the
/// MEMBER that is missing and no submitted value — `Target$TargetAddress` targets the
/// `TargetAddress` shape, which the model marks `@sensitive`
/// (`smithy_query(query="shape",shape="Target")`), so the address stays out of the error
/// body on this path exactly as it does when the framework refuses that member's own
/// `@length`.
///
/// The rows differ along what the rule generalises over: which of the two members the
/// target omits (either, and both at once), the form and length of the submitted address
/// (a topic ARN, a chat-client ARN, and one at the member's modelled 320-character
/// maximum), and which of the three operations that store a target carried it.
#[tokio::test]
async fn an_incomplete_target_names_the_missing_member_and_never_the_address() {
    const TOPIC_PREFIX: &str = "arn:aws:sns:us-east-1:123456789012:";
    // `Target$TargetAddress` is `@length(min: 1, max: 320)`, so 320 characters is the
    // longest address a caller can submit at all.
    let longest = format!("{TOPIC_PREFIX}{}", "t".repeat(320 - TOPIC_PREFIX.len()));
    let addresses: [(&str, String); 3] = [
        ("a topic address", format!("{TOPIC_PREFIX}a-topic")),
        (
            "a chat-client address",
            "arn:aws:chatbot::123456789012:chat-configuration/slack-channel/confidential"
                .to_string(),
        ),
        ("an address at the modelled maximum", longest),
    ];

    let emulator = Emulator::new();

    // One complete target on a stored rule, so a refused request can be shown to leave
    // the rule it addressed alone.
    let kept = format!("{TOPIC_PREFIX}kept");
    let mut host_body = create_body("incomplete-target-host");
    host_body["Targets"] = json!([{ "TargetType": "SNS", "TargetAddress": kept }]);
    let host = emulator
        .ok("the host rule", "/createNotificationRule", &host_body)
        .await;
    let host_arn = string(&host, "Arn");

    let mut row = 0usize;
    for (address_case, address) in addresses {
        // (case, the target a request submits, the member the refusal must name)
        let incomplete: [(&str, Value, &str); 3] = [
            (
                "no TargetType",
                json!({ "TargetAddress": address }),
                "TargetType",
            ),
            (
                "no TargetAddress",
                json!({ "TargetType": "SNS" }),
                "TargetAddress",
            ),
            ("neither member", json!({}), "TargetAddress"),
        ];

        for (target_case, target, member) in incomplete {
            let expected = format!("Target.{member} is required for every target");

            let mut created = create_body(&format!("incomplete-target-{row}"));
            created["Targets"] = json!([target.clone()]);
            row += 1;

            // (the operation, its path, its request)
            let calls: [(&str, &str, Value); 3] = [
                ("CreateNotificationRule", "/createNotificationRule", created),
                (
                    "Subscribe",
                    "/subscribe",
                    json!({ "Arn": host_arn, "Target": target.clone() }),
                ),
                (
                    "UpdateNotificationRule",
                    "/updateNotificationRule",
                    json!({ "Arn": host_arn, "Targets": [target.clone()] }),
                ),
            ];

            for (operation, path, request) in calls {
                let case = format!("{address_case} / {target_case} on {operation}");
                let (status, body) = emulator.post(path, &request).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: an incomplete target is a 400, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "ConfigurationException",
                    "case {case:?}: got {body}"
                );
                let stated = message(&body);
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
                assert!(
                    !stated.contains(&address),
                    "case {case:?}: the sensitive address must not be echoed, got {stated:?}"
                );
            }
        }
    }

    // A refused request stored nothing: the host rule still carries the one target it was
    // created with.
    let described = emulator
        .ok(
            "the host rule after the refusals",
            "/describeNotificationRule",
            &json!({ "Arn": host_arn }),
        )
        .await;
    let targets = described
        .get("Targets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let addresses_held: Vec<String> = targets
        .iter()
        .map(|target| string(target, "TargetAddress"))
        .collect();
    assert_eq!(
        addresses_held,
        vec![kept.clone()],
        "case \"the host rule after the refusals\": expected only {kept:?}, got {described}"
    );
}

/// RULE: the name-already-taken refusal is the service's fixed text — it names neither the
/// submitted name (`NotificationRuleName` is `@sensitive`) nor the rule that holds it.
///
/// The rows differ along the name's own form (plain, spaced, underscored, hyphenated, and
/// the modelled 64-character maximum), so nothing about the message can be keyed to the
/// value: every row states the same sentence.
#[tokio::test]
async fn the_taken_name_refusal_is_a_constant_that_echoes_neither_the_name_nor_the_rule() {
    const EXPECTED: &str = TAKEN_NAME_TEXT;

    let max_length_name = "N".repeat(64);
    let names = [
        "taken",
        "Taken Rule With Spaces",
        "taken_rule_1",
        "taken-rule-2",
        max_length_name.as_str(),
    ];

    let emulator = Emulator::new();

    for name in names {
        let first = emulator
            .ok(name, "/createNotificationRule", &create_body(name))
            .await;
        let arn = string(&first, "Arn");

        // Same name, everything else different, so only the name can be the conflict.
        let mut second = create_body(name);
        second["Resource"] = json!("arn:aws:codebuild:us-east-1:123456789012:project/other");
        second["DetailType"] = json!("FULL");
        let (status, body) = emulator.post("/createNotificationRule", &second).await;

        assert_eq!(
            status, 409,
            "case {name:?}: a taken name is a 409, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceAlreadyExistsException",
            "case {name:?}: got {body}"
        );
        let stated = message(&body);
        assert_eq!(
            stated, EXPECTED,
            "case {name:?}: expected the service's fixed text, got {stated:?}"
        );
        assert!(
            !stated.contains(name),
            "case {name:?}: the submitted name must not be echoed, got {stated:?}"
        );
        assert!(
            !stated.contains(&arn) && !stated.contains("notificationrule/"),
            "case {name:?}: the conflicting rule must not be named, got {stated:?}"
        );
    }
}

/// RULE: a rename onto a name another rule of the account holds is refused with the SAME
/// text the create path states for the class, and echoes neither the submitted name nor
/// the other rule.
///
/// `UpdateNotificationRule` models no `ResourceAlreadyExistsException`, so only the SHAPE
/// differs: the refusal is this service's `ValidationException` (HTTP 400).
#[tokio::test]
async fn a_rename_onto_a_taken_name_echoes_neither_the_name_nor_the_other_rule() {
    const EXPECTED: &str = TAKEN_NAME_TEXT;

    let emulator = Emulator::new();

    // Rows differ in the name being taken, so the refusal cannot be keyed to the value.
    for (index, taken) in ["held", "Held Rule", "held_rule-3"].iter().enumerate() {
        let holder = emulator
            .ok(taken, "/createNotificationRule", &create_body(taken))
            .await;
        let holder_arn = string(&holder, "Arn");
        let mover = emulator
            .ok(
                taken,
                "/createNotificationRule",
                &create_body(&format!("mover-{index}")),
            )
            .await;
        let mover_arn = string(&mover, "Arn");

        let (status, body) = emulator
            .post(
                "/updateNotificationRule",
                &json!({ "Arn": mover_arn, "Name": taken }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {taken:?}: a rename onto a taken name is a 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {taken:?}: got {body}"
        );
        let stated = message(&body);
        assert_eq!(
            stated, EXPECTED,
            "case {taken:?}: expected the service's fixed text, got {stated:?}"
        );
        assert!(
            !stated.contains(taken) && !stated.contains(&holder_arn),
            "case {taken:?}: neither the name nor the holding rule may be echoed, got {stated:?}"
        );
    }
}

/// RULE: an absent notification rule is reported from the SUBMITTED ARN, in the form the
/// calling operation states — `DescribeNotificationRule` names the rule ID the ARN carries
/// and tells the caller to check it; the paths that change a rule or its subscriptions
/// state `A notification rule with the Id <identifier> was not found.`, over the identifier
/// each of them names the rule by. The third form, the one the tagging-API operations
/// state over a generic resource, is asserted by the suite below this one.
///
/// The rows differ along the region the ARN is signed for and the form of the rule id it
/// carries (a UUID, a short opaque id, a long one, and a hyphen-free one), so nothing in
/// the message can be keyed to one recorded ARN.
#[tokio::test]
async fn an_absent_rule_is_reported_from_the_submitted_arn_per_operation() {
    // (case, region, rule id)
    let rows: [(&str, &str, &str); 4] = [
        ("a uuid id", "us-east-1", "11111111-1111-4111-8111-111111111111"),
        ("a short opaque id", "us-east-1", "r1"),
        ("a long id", "eu-west-1", "a-notification-rule-id-of-some-length"),
        ("an id without hyphens", "us-east-1", "abcdef0123456789"),
    ];

    let emulator = Emulator::new();

    for (case, region, id) in rows {
        let arn = absent_rule_arn(region, id);

        let reporting_form = format!(
            "A notification rule with the following ID cannot be found: {id}. Verify that the \
             notification rule ID is correct, and then try again."
        );
        let by_id = format!("A notification rule with the Id {id} was not found.");
        let by_arn = format!("A notification rule with the Id {arn} was not found.");

        // (operation, path, request, expected status, expected code, expected message)
        let calls: [(&str, &str, Value, u16, &str, &str); 4] = [
            (
                "DescribeNotificationRule",
                "/describeNotificationRule",
                json!({ "Arn": arn }),
                404,
                "ResourceNotFoundException",
                reporting_form.as_str(),
            ),
            (
                "UpdateNotificationRule",
                "/updateNotificationRule",
                json!({ "Arn": arn, "Status": "DISABLED" }),
                404,
                "ResourceNotFoundException",
                by_id.as_str(),
            ),
            (
                "Subscribe",
                "/subscribe",
                json!({
                    "Arn": arn,
                    "Target": {
                        "TargetType": "SNS",
                        "TargetAddress": "arn:aws:sns:us-east-1:123456789012:topic",
                    },
                }),
                404,
                "ResourceNotFoundException",
                by_arn.as_str(),
            ),
            (
                // Models no not-found error, so the absence is stated in the one client
                // error it does model — with the same per-operation identifier form.
                "Unsubscribe",
                "/unsubscribe",
                json!({
                    "Arn": arn,
                    "TargetAddress": "arn:aws:sns:us-east-1:123456789012:topic",
                }),
                400,
                "ValidationException",
                by_id.as_str(),
            ),
        ];

        for (operation, path, request, expected_status, expected_code, expected_message) in calls {
            let (status, body) = emulator.post_in(region, path, &request).await;
            assert_eq!(
                status, expected_status,
                "case {case:?} on {operation}: expected {expected_status}, got {status} with \
                 {body}"
            );
            assert_eq!(
                error_code(&body),
                expected_code,
                "case {case:?} on {operation}: got {body}"
            );
            let stated = message(&body);
            assert_eq!(
                stated, expected_message,
                "case {case:?} on {operation}: expected {expected_message:?}, got {stated:?}"
            );
        }

        // The reporting form names the rule by ID alone, and the subscribe form by the
        // whole ARN: the message is per-operation, not one string for every call.
        assert!(
            !reporting_form.contains("arn:aws"),
            "case {case:?}: the reporting form names the ID, not the ARN, got \
             {reporting_form:?}"
        );
        assert_ne!(
            by_id, by_arn,
            "case {case:?}: the two mutating forms name different identifiers"
        );
    }
}

/// RULE: which absence text an operation states follows the VOCABULARY that operation
/// addresses its subject with, not whether the call reads or writes — the three
/// resource-level tagging-API operations (`TagResource`, `UntagResource` and
/// `ListTagsForResource`) address a generic RESOURCE, so each reports an ARN this account
/// and region holds no rule for over the WHOLE submitted ARN, while an operation that
/// addresses the notification rule itself states one of the two rule forms the suite above
/// asserts.
///
/// This is the third form, the one neither that suite nor the absent-rule texts'
/// declarations used to account for: the tag listing only reports and states the same text
/// as the two tagging calls that change a rule, while `DescribeNotificationRule` reports
/// too and states a different one.
///
/// The rows differ along the region the ARN is signed for and the form of the rule id it
/// carries (a UUID, a short opaque id, a long one, and a hyphen-free one); the calls differ
/// along the wire shape this service binds each operation to — two JSON bodies and the
/// `@httpLabel` / `@httpQuery` request line `UntagResource` takes — so nothing in the
/// message can be keyed to one request form.
#[tokio::test]
async fn the_absence_form_follows_the_vocabulary_of_the_calling_operation() {
    // (case, region, rule id)
    let rows: [(&str, &str, &str); 4] = [
        ("a uuid id", "us-east-1", "22222222-2222-4222-8222-222222222222"),
        ("a short opaque id", "us-west-2", "r2"),
        (
            "a long id",
            "eu-west-1",
            "another-notification-rule-id-of-some-length",
        ),
        ("an id without hyphens", "ap-south-1", "fedcba9876543210"),
    ];

    let emulator = Emulator::new();

    for (case, region, id) in rows {
        let arn = absent_rule_arn(region, id);

        // The sentence an operation addressing a generic RESOURCE states, over the whole
        // submitted ARN, and the one the path addressing the RULE states, over the id that
        // ARN carries. Both are written out here rather than taken from the service, so the
        // wording is asserted and not merely echoed.
        let over_the_resource = format!(
            "The following resource ARN was not found: {arn}. Make sure that the resource \
             ARN is correct and then try again."
        );
        let over_the_rule = format!(
            "A notification rule with the following ID cannot be found: {id}. Verify that \
             the notification rule ID is correct, and then try again."
        );

        // (operation, request line, body, expected message)
        let calls: [(&str, String, Value, &str); 4] = [
            (
                "TagResource",
                "/tagResource".to_string(),
                json!({ "Arn": arn, "Tags": { "env": "prod" } }),
                over_the_resource.as_str(),
            ),
            (
                "UntagResource",
                untag_path(&arn, &["env"]),
                json!({}),
                over_the_resource.as_str(),
            ),
            (
                "ListTagsForResource",
                "/listTagsForResource".to_string(),
                json!({ "Arn": arn }),
                over_the_resource.as_str(),
            ),
            (
                "DescribeNotificationRule",
                "/describeNotificationRule".to_string(),
                json!({ "Arn": arn }),
                over_the_rule.as_str(),
            ),
        ];

        let mut stated_by: Vec<(&str, String)> = Vec::new();
        for (operation, path, request, expected_message) in &calls {
            let (status, body) = emulator.post_in(region, path, request).await;
            assert_eq!(
                status, 404,
                "case {case:?} on {operation}: expected 404, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case:?} on {operation}: got {body}"
            );
            let stated = message(&body);
            assert_eq!(
                &stated.as_str(),
                expected_message,
                "case {case:?} on {operation}: expected {expected_message:?}, got {stated:?}"
            );
            stated_by.push((operation, stated));
        }

        let stated = |operation: &str| -> String {
            stated_by
                .iter()
                .find(|(called, _)| *called == operation)
                .map(|(_, stated)| stated.clone())
                .unwrap_or_else(|| panic!("case {case:?}: {operation} was not called"))
        };

        // The tag listing is a read, and it states what its tagging-API siblings state
        // rather than what the other read states: the form goes with the vocabulary, not
        // with reading or writing.
        for sibling in ["TagResource", "UntagResource"] {
            assert_eq!(
                stated("ListTagsForResource"),
                stated(sibling),
                "case {case:?}: the tag listing states what {sibling} states, got {:?} \
                 against {:?}",
                stated("ListTagsForResource"),
                stated(sibling)
            );
        }
        assert_ne!(
            stated("ListTagsForResource"),
            stated("DescribeNotificationRule"),
            "case {case:?}: the rule-addressed read states its own form, got {:?} from both",
            stated("ListTagsForResource")
        );
    }
}

/// RULE: a rule that EXISTS is served, so none of the above fires on a present rule —
/// the not-found text is reached only by an ARN this region does not hold, and a rule
/// created in one region is absent from another.
#[tokio::test]
async fn a_present_rule_is_served_and_only_another_regions_endpoint_reports_it_absent() {
    let emulator = Emulator::new();

    for (case, region, other) in [
        ("created in us-east-1", "us-east-1", "eu-west-1"),
        ("created in ap-south-1", "ap-south-1", "us-west-2"),
    ] {
        let (status, created) = emulator
            .post_in(
                region,
                "/createNotificationRule",
                // The name carries the region: a rule name is taken for the whole
                // account, so the next row cannot re-use this one's.
                &create_body(&format!("present-{region}")),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must succeed, got {status} with {created}"
        );
        let arn = string(&created, "Arn");

        let (status, described) = emulator
            .post_in(region, "/describeNotificationRule", &json!({ "Arn": arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the rule's own region serves it, got {status} with {described}"
        );
        assert_eq!(
            message(&described),
            String::new(),
            "case {case:?}: a served read carries no message, got {described}"
        );

        let (status, body) = emulator
            .post_in(other, "/describeNotificationRule", &json!({ "Arn": arn }))
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: another region does not hold it, got {status} with {body}"
        );
        let id = arn.rsplit('/').next().unwrap_or_default();
        assert_eq!(
            message(&body),
            format!(
                "A notification rule with the following ID cannot be found: {id}. Verify that \
                 the notification rule ID is correct, and then try again."
            ),
            "case {case:?}: expected the reporting form over the ARN's own id, got {body}"
        );
    }
}

/// The text this service states for a request that would take a notification rule past the
/// targets it carries: the bound is read off the constant rather than written as a literal,
/// exactly as this target's statement of the tag bound is.
///
/// `pub(crate)`: one statement of the wording for the whole test target, whichever path
/// stated it.
pub(crate) fn over_target_limit_message() -> String {
    format!(
        "A notification rule carries at most {} targets",
        codestar::state::MAX_TARGETS_PER_RULE
    )
}

/// Bring a rule to the targets bound, `at_create` of its targets given to the create and
/// the rest subscribed one at a time, and return its ARN — so a row can reach the bound by
/// either route and the refusal cannot depend on how the rule got there.
async fn rule_at_the_target_bound(
    emulator: &Emulator,
    case: &str,
    region: &str,
    name: &str,
    target_type: &str,
    address_prefix: &str,
    at_create: usize,
) -> String {
    let bound = codestar::state::MAX_TARGETS_PER_RULE;
    let address = |index: usize| format!("{address_prefix}{index}");

    let mut body = create_body(name);
    body["Targets"] = Value::Array(
        (0..at_create)
            .map(|index| json!({ "TargetType": target_type, "TargetAddress": address(index) }))
            .collect(),
    );
    let (status, created) = emulator
        .post_in(region, "/createNotificationRule", &body)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the create must succeed, got {status} with {created}"
    );
    let arn = string(&created, "Arn");

    for index in at_create..bound {
        let (status, answer) = emulator
            .post_in(
                region,
                "/subscribe",
                &json!({
                    "Arn": arn,
                    "Target": { "TargetType": target_type, "TargetAddress": address(index) },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: target {index} is within the bound of {bound}, got {status} with \
             {answer}"
        );
    }
    arn
}

/// RULE: a refusal that states a bound this service keeps carries the ONE sentence declared
/// beside that bound, which interpolates the bound itself and nothing of the request — so
/// every path refusing a given bound states it identically, and no handler words a bound
/// refusal of its own.
///
/// The rows differ along what the rule generalises over: which bound was met (the targets a
/// rule carries, the tags it holds), which operation refused it (`Subscribe`, `TagResource`,
/// `CreateNotificationRule`), the region the request was signed for, the route by which the
/// rule reached the bound (given at the create, subscribed one at a time, or a mix), and the
/// type and form of the value that would have gone past it. Each bound's sentence is built
/// here from the bound's own constant, so a row cannot pass on a literal that has drifted
/// from it.
#[tokio::test]
async fn a_bound_refusal_states_the_one_text_declared_beside_the_bound() {
    let bound = codestar::state::MAX_TARGETS_PER_RULE;
    let tag_bound = codestar::state::MAX_TAGS_PER_RULE;
    let targets_text = over_target_limit_message();
    let tags_text = over_tag_limit_message();

    // Each bound declares its own sentence beside itself, and that declaration is what the
    // wire rows below are then asserted to carry: pinning it here is what ties the sentence
    // to its ONE declaration rather than to a wording some handler authored.
    let declared_targets_text = codestar::state::over_target_limit();
    let declared_tags_text = codestar::state::over_tag_limit();
    assert_eq!(
        declared_targets_text, targets_text,
        "the targets bound's declared sentence must state the bound, got \
         {declared_targets_text:?}"
    );
    assert_eq!(
        declared_tags_text, tags_text,
        "the tags bound's declared sentence must state the bound, got {declared_tags_text:?}"
    );

    let emulator = Emulator::new();

    // (region, target type, address prefix, how many targets the create carried) — the
    // types are the ones this service publishes
    // (`codestar::state::SUPPORTED_TARGET_TYPES`).
    let target_rows: [(&str, &str, &str, usize); 3] = [
        (
            "us-east-1",
            "SNS",
            "arn:aws:sns:us-east-1:123456789012:bound-topic-",
            0,
        ),
        (
            "eu-west-1",
            "AWSChatbotSlack",
            "arn:aws:chatbot::123456789012:chat-configuration/slack-channel/bound-eng-",
            codestar::state::MAX_TARGETS_PER_RULE,
        ),
        (
            "ap-south-1",
            "AWSChatbotMicrosoftTeams",
            "arn:aws:chatbot::123456789012:chat-configuration/teams-channel/bound-ops-",
            codestar::state::MAX_TARGETS_PER_RULE / 2,
        ),
    ];

    for (index, (region, target_type, address_prefix, at_create)) in
        target_rows.into_iter().enumerate()
    {
        let case = format!(
            "the targets bound on Subscribe, {target_type} in {region}, {at_create} at the create"
        );
        let arn = rule_at_the_target_bound(
            &emulator,
            &case,
            region,
            &format!("target-bound-{index}"),
            target_type,
            address_prefix,
            at_create,
        )
        .await;

        let overflowing = format!("{address_prefix}{bound}");
        let (status, body) = emulator
            .post_in(
                region,
                "/subscribe",
                &json!({
                    "Arn": arn,
                    "Target": { "TargetType": target_type, "TargetAddress": overflowing },
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a target past the bound is a 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ConfigurationException",
            "case {case:?}: got {body}"
        );
        let stated = message(&body);
        assert_eq!(
            stated, targets_text,
            "case {case:?}: expected {targets_text:?}, got {stated:?}"
        );
        assert!(
            stated.contains(&bound.to_string()),
            "case {case:?}: the sentence states the bound {bound}, got {stated:?}"
        );
        assert!(
            !stated.contains(&overflowing)
                && !stated.contains(target_type)
                && !stated.contains(&arn),
            "case {case:?}: nothing of the request may enter the sentence, got {stated:?}"
        );
    }

    // The same rule on the OTHER bound this service keeps, which already takes its text from
    // beside the bound: the tags one rule holds, refused from two different paths.
    let tag_keys: Vec<String> = (0..=tag_bound)
        .map(|index| format!("key-{index}"))
        .collect();
    let tags_object = |keys: &[String]| -> Value {
        Value::Object(keys.iter().map(|key| (key.clone(), json!("v"))).collect())
    };

    let mut at_bound = create_body("tag-bound-host");
    at_bound["Tags"] = tags_object(&tag_keys[..tag_bound]);
    let host = emulator
        .ok(
            "the tag-bound host rule",
            "/createNotificationRule",
            &at_bound,
        )
        .await;
    let host_arn = string(&host, "Arn");

    let mut over_at_create = create_body("tag-bound-create");
    over_at_create["Tags"] = tags_object(&tag_keys);

    // (case, path, request)
    let tag_calls: [(&str, &str, Value); 2] = [
        (
            "the tags bound on TagResource",
            "/tagResource",
            json!({ "Arn": host_arn, "Tags": tags_object(&tag_keys[tag_bound..]) }),
        ),
        (
            "the tags bound on CreateNotificationRule",
            "/createNotificationRule",
            over_at_create,
        ),
    ];

    for (case, path, request) in tag_calls {
        let (status, body) = emulator.post(path, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a request past the bound is a 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "LimitExceededException",
            "case {case:?}: got {body}"
        );
        let stated = message(&body);
        assert_eq!(
            stated, tags_text,
            "case {case:?}: expected {tags_text:?}, got {stated:?}"
        );
        assert!(
            stated.contains(&tag_bound.to_string()) && !stated.contains("key-"),
            "case {case:?}: the sentence states the bound {tag_bound} and nothing of the \
             request, got {stated:?}"
        );
    }

    // The two bounds are stated by different sentences, so neither row above could have
    // passed on the other bound's text.
    assert_ne!(
        targets_text, tags_text,
        "each bound states its own sentence: targets {targets_text:?}, tags {tags_text:?}"
    );
}

/// One row of the filters-bound table: a listing request carrying more `Filters` entries
/// than one request may carry.
struct FilterBoundRow {
    case: String,
    path: &'static str,
    /// The region the request is signed for, which is what the handler works in.
    region: &'static str,
    /// Filter names this listing's own enum lists, cycled over the entries.
    names: &'static [&'static str],
    /// What every entry's `Value` begins with, so a row can assert no value entered the
    /// refusal.
    value_prefix: &'static str,
    /// How many entries the request carries.
    count: usize,
}

/// The text this service states for a request carrying more `Filters` entries than one
/// request may carry, stated here independently of the declaration under test: the bound is
/// read off the constant rather than written as a literal, exactly as this target's
/// statement of the targets and tags bounds is.
pub(crate) fn over_filter_limit_message() -> String {
    format!(
        "Filters carries at most {} entries",
        codestar::state::MAX_FILTERS
    )
}

/// The `Filters` entries one request carries: `count` entries whose names cycle over
/// `names`, so a row can repeat ONE name or mix several of them.
fn filters_entries(names: &[&str], value_prefix: &str, count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                json!({
                    "Name": names[index % names.len()],
                    "Value": format!("{value_prefix}{index}"),
                })
            })
            .collect(),
    )
}

/// RULE (the same one, on the bound every paginated listing of this service shares): the
/// bound on how many `Filters` entries one request may carry has its own single sentence
/// declared beside the bound, which interpolates the bound and nothing of the request — so
/// every listing that refuses it states it identically, however far past the bound the
/// request went.
///
/// The rows differ along what the rule generalises over: which listing refused (all three
/// paginated operations), how far past the bound the request went (one past it, two past
/// it, a multiple of it), whether the entries repeat ONE filter name or mix several, the
/// form of the values they carry (an ARN, a short token), and the region the request was
/// signed for. The accepted rows sit exactly AT the bound, so a row cannot pass on a
/// refusal of every filtered request. The filter names are each listing's own enum values
/// (`smithy_query(query="shape",shape="ListEventTypesFilterName,ListNotificationRulesFilterName,ListTargetsFilterName")`),
/// and the bound is read off its constant.
#[tokio::test]
async fn the_filters_bound_states_the_one_text_declared_beside_the_bound() {
    let bound = codestar::state::MAX_FILTERS;
    // The sentence this suite states for the bound, and the one DECLARED beside the bound:
    // the rows below are asserted against the declaration, and the declaration against this
    // target's own statement of it, so a wording that drifts in `src/state.rs` fails here
    // rather than passing every row.
    let declared = codestar::state::over_filter_limit();
    let expected = over_filter_limit_message();
    assert_eq!(
        declared, expected,
        "the filters bound's declared sentence must state the bound, got {declared:?}"
    );
    assert!(
        declared.contains(&bound.to_string()),
        "the declared sentence states the bound {bound}, got {declared:?}"
    );
    assert!(
        declared != codestar::state::over_target_limit()
            && declared != codestar::state::over_tag_limit()
            && declared != codestar::state::over_total_rule_limit(),
        "each bound states its own sentence, got {declared:?}"
    );

    let rows: Vec<FilterBoundRow> = vec![
        FilterBoundRow {
            case: "one filter past the bound on ListNotificationRules".to_string(),
            path: "/listNotificationRules",
            region: "us-east-1",
            names: &["RESOURCE"],
            value_prefix: "arn:aws:codecommit:us-east-1:123456789012:filter-repo-",
            count: bound + 1,
        },
        FilterBoundRow {
            case: "a multiple of the bound, mixed names, on ListNotificationRules".to_string(),
            path: "/listNotificationRules",
            region: "eu-west-1",
            names: &["EVENT_TYPE_ID", "CREATED_BY", "RESOURCE", "TARGET_ADDRESS"],
            value_prefix: "mixed-rule-filter-",
            count: bound * 3,
        },
        FilterBoundRow {
            case: "two filters past the bound on ListTargets".to_string(),
            path: "/listTargets",
            region: "ap-south-1",
            names: &["TARGET_ADDRESS"],
            value_prefix: "arn:aws:sns:us-east-1:123456789012:filter-topic-",
            count: bound + 2,
        },
        FilterBoundRow {
            case: "twice the bound, mixed names, on ListTargets".to_string(),
            path: "/listTargets",
            region: "us-west-2",
            names: &["TARGET_TYPE", "TARGET_STATUS"],
            value_prefix: "mixed-target-filter-",
            count: bound * 2,
        },
        FilterBoundRow {
            case: "one filter past the bound on ListEventTypes".to_string(),
            path: "/listEventTypes",
            region: "us-east-1",
            names: &["RESOURCE_TYPE"],
            value_prefix: "filter-resource-type-",
            count: bound + 1,
        },
        FilterBoundRow {
            case: "twice the bound, mixed names, on ListEventTypes".to_string(),
            path: "/listEventTypes",
            region: "eu-central-1",
            names: &["SERVICE_NAME", "RESOURCE_TYPE"],
            value_prefix: "mixed-event-type-filter-",
            count: bound * 2,
        },
    ];

    let emulator = Emulator::new();

    for FilterBoundRow {
        case,
        path,
        region,
        names,
        value_prefix,
        count,
    } in rows
    {
        let request = json!({ "Filters": filters_entries(names, value_prefix, count) });
        let (status, body) = emulator.post_in(region, path, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a request past the bound is a 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: got {body}"
        );
        let stated = message(&body);
        assert_eq!(
            stated, declared,
            "case {case:?}: expected {declared:?}, got {stated:?}"
        );
        assert!(
            !stated.contains(&count.to_string())
                && !stated.contains(value_prefix)
                && !names.iter().any(|name| stated.contains(name))
                && !stated.contains(region),
            "case {case:?}: nothing of the request may enter the sentence, got {stated:?}"
        );

        // AT the bound the same listing answers, so the rows above are refused for the
        // count and not for carrying filters at all.
        let at_bound = json!({ "Filters": filters_entries(names, value_prefix, bound) });
        let (status, body) = emulator.post_in(region, path, &at_bound).await;
        assert_eq!(
            status, 200,
            "case {case:?}: exactly {bound} filters are within the bound, got {status} with \
             {body}"
        );
    }
}

/// One row of the enum-value table: a request that states one unlisted value, and what
/// the clause it earns names.
struct EnumRefusal {
    case: String,
    path: &'static str,
    /// The member's path on the WIRE, as the framework's walk reports it.
    member_path: &'static str,
    request: Value,
    submitted: String,
    /// The value set the member's enum declares, in the model's own order.
    allowed: &'static [&'static str],
}

/// RULE: a value a modelled enum does not list is refused in this service's ONE
/// input-constraint dialect — `N validation error(s) detected: ` over a clause naming the
/// member's WIRE path, quoting the submitted value and stating the enum's value set in the
/// model's own order — whichever operation carries the member and however deeply it is
/// nested, and the refused request leaves the store as it was.
///
/// The rows differ along what the rule generalises over: which enum (`DetailType`,
/// `NotificationRuleStatus` and the three filter-name enums), which operation carries the
/// member, whether the member is top level or an element of a list, and the FORM of the
/// unlisted value (a listed value lower-cased, a near miss of one, a value another enum of
/// this model lists, and one longer than any listed value). The value sets and their order
/// are the model's own
/// (`smithy_query(query="shape",shape="DetailType,NotificationRuleStatus,ListEventTypesFilterName,ListNotificationRulesFilterName,ListTargetsFilterName")`).
#[tokio::test]
async fn an_unlisted_enum_value_is_refused_in_the_one_constraint_dialect() {
    // The value sets, in the order the model declares them — which is not the order the
    // generated `*_VALUES` slices hold them in, so a clause built from a slice would state
    // a different set.
    const DETAIL_TYPE: &[&str] = &["BASIC", "FULL"];
    const RULE_STATUS: &[&str] = &["ENABLED", "DISABLED"];

    let arn = absent_rule_arn("us-east-1", "22222222-2222-4222-8222-222222222222");
    let long = "DETAIL_TYPE_".repeat(8);

    let mut rows: Vec<EnumRefusal> = Vec::new();

    for (value_case, refused) in [
        ("a listed value lower-cased", "basic".to_string()),
        ("a near miss of a listed value", "FULLY".to_string()),
        (
            "a value another enum of this model lists",
            "RESOURCE_TYPE".to_string(),
        ),
        ("a value longer than any listed value", long.clone()),
    ] {
        let mut created = create_body("detail-type-case");
        created["Name"] = json!(format!("detail-type-{}", rows.len()));
        created["DetailType"] = json!(refused);
        rows.push(EnumRefusal {
            case: format!("{value_case} as the DetailType of CreateNotificationRule"),
            path: "/createNotificationRule",
            member_path: "detailType",
            request: created,
            submitted: refused.clone(),
            allowed: DETAIL_TYPE,
        });
        rows.push(EnumRefusal {
            case: format!("{value_case} as the DetailType of UpdateNotificationRule"),
            path: "/updateNotificationRule",
            member_path: "detailType",
            request: json!({ "Arn": arn, "DetailType": refused }),
            submitted: refused,
            allowed: DETAIL_TYPE,
        });
    }

    for (value_case, refused) in [
        ("a listed value lower-cased", "enabled".to_string()),
        ("a near miss of a listed value", "ENABLE".to_string()),
        (
            "a value another enum of this model lists",
            "TARGET_STATUS".to_string(),
        ),
        ("a value longer than any listed value", long.clone()),
    ] {
        let mut created = create_body("status-case");
        created["Name"] = json!(format!("status-{}", rows.len()));
        created["Status"] = json!(refused);
        rows.push(EnumRefusal {
            case: format!("{value_case} as the Status of CreateNotificationRule"),
            path: "/createNotificationRule",
            member_path: "status",
            request: created,
            submitted: refused.clone(),
            allowed: RULE_STATUS,
        });
        rows.push(EnumRefusal {
            case: format!("{value_case} as the Status of UpdateNotificationRule"),
            path: "/updateNotificationRule",
            member_path: "status",
            request: json!({ "Arn": arn, "Status": refused }),
            submitted: refused,
            allowed: RULE_STATUS,
        });
    }

    // The same rule on a member nested in a LIST element: each listing's filter name. The
    // refused name is the second element, so the clause states that element's own index —
    // the path numbers list elements from 1.
    let listings: [(&'static str, &str, &str, &'static [&'static str]); 3] = [
        (
            "/listEventTypes",
            "RESOURCE_TYPE",
            "SERVICE",
            &["RESOURCE_TYPE", "SERVICE_NAME"],
        ),
        (
            "/listNotificationRules",
            "RESOURCE",
            "RESOURCES",
            &["EVENT_TYPE_ID", "CREATED_BY", "RESOURCE", "TARGET_ADDRESS"],
        ),
        (
            "/listTargets",
            "TARGET_TYPE",
            "target_type",
            &["TARGET_TYPE", "TARGET_ADDRESS", "TARGET_STATUS"],
        ),
    ];
    for (path, listed, refused, allowed) in listings {
        rows.push(EnumRefusal {
            case: format!("an unlisted filter name on {path}"),
            path,
            member_path: "filters.2.member.name",
            request: json!({
                "Filters": [
                    { "Name": listed, "Value": "v-0" },
                    { "Name": refused, "Value": "v-1" },
                ],
            }),
            submitted: refused.to_string(),
            allowed,
        });
    }

    let emulator = Emulator::new();

    for EnumRefusal {
        case,
        path,
        member_path,
        request,
        submitted,
        allowed,
    } in rows
    {
        let (status, body) = emulator.post(path, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: an unlisted enum value is a 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: got {body}"
        );
        let expected = format!(
            "1 validation error detected: Value '{submitted}' at '{member_path}' failed to \
             satisfy constraint: Member must satisfy enum value set: [{}]",
            allowed.join(", ")
        );
        let stated = message(&body);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // And the refused requests changed nothing: the name a refused create submitted is
    // still free, and a refused update left every member of the stored rule as it was —
    // including the member the same request stated a LISTED value for.
    let mut refused_create = create_body("enum-refusal-name");
    refused_create["DetailType"] = json!("LOW");
    let (status, body) = emulator
        .post("/createNotificationRule", &refused_create)
        .await;
    assert_eq!(
        status, 400,
        "case \"a refused create\": expected 400, got {status} with {body}"
    );

    let mut accepted = create_body("enum-refusal-name");
    accepted["DetailType"] = json!("FULL");
    accepted["Status"] = json!("DISABLED");
    let created = emulator
        .ok(
            "the same name after a refused create",
            "/createNotificationRule",
            &accepted,
        )
        .await;
    let created_arn = string(&created, "Arn");

    let (status, body) = emulator
        .post(
            "/updateNotificationRule",
            &json!({ "Arn": created_arn, "DetailType": "BASIC", "Status": "enabled" }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"a refused update\": expected 400, got {status} with {body}"
    );
    let described = emulator
        .ok(
            "the rule after a refused update",
            "/describeNotificationRule",
            &json!({ "Arn": created_arn }),
        )
        .await;
    assert_eq!(
        string(&described, "DetailType"),
        "FULL",
        "case \"the rule after a refused update\": the detail type is untouched, got {described}"
    );
    assert_eq!(
        string(&described, "Status"),
        "DISABLED",
        "case \"the rule after a refused update\": the status is untouched, got {described}"
    );
}

/// RULE (the same one, on the bounds that cap the STORE rather than one rule): the
/// per-region rule bound and the whole-store rule bound each have their own single text,
/// declared beside the bound, and the create path states that text rather than rendering a
/// sentence of its own.
///
/// The rows are the Regions the store is filled through, so the per-region text is asserted
/// for more than one Region — the Region it interpolates is the one the request was signed
/// for, not a fixed value — and once every per-region budget is spent the store sits at its
/// global bound, which a create in a Region holding NO rules at all then states.
#[tokio::test]
async fn the_rule_count_bounds_state_the_services_one_text_per_bound() {
    let emulator = Emulator::new();
    let per_region = codestar::state::MAX_RULES_PER_REGION;
    let total = codestar::state::MAX_RULES_TOTAL;
    // Each Region takes the per-region bound, so filling the global bound takes this many
    // of them — and the Region after those holds nothing at all.
    let regions = total / per_region;

    for region_index in 0..regions {
        let region = format!("eu-bound-{region_index}");
        for index in 0..per_region {
            // A rule name is taken for the whole account, so the Region is part of it.
            let (status, body) = emulator
                .post_in(
                    &region,
                    "/createNotificationRule",
                    &create_body(&format!("count-bound-{region}-{index}")),
                )
                .await;
            assert_eq!(
                status, 200,
                "case \"rule {index} in {region}\": expected 200, got {status} with {body}"
            );
        }

        // One past this Region's budget: the per-region text, over this Region.
        let (status, body) = emulator
            .post_in(
                &region,
                "/createNotificationRule",
                &create_body(&format!("count-bound-{region}-past")),
            )
            .await;
        assert_states_rule_count_bound(
            &format!("one past the per-region bound in {region}"),
            status,
            &body,
            &codestar::state::over_region_rule_limit(&region),
        );
    }

    // Every per-region budget is spent, so the store sits at its global bound: a Region
    // holding no rules at all is refused with the text for THAT bound.
    let (status, body) = emulator
        .post_in(
            "eu-bound-empty",
            "/createNotificationRule",
            &create_body("count-bound-fresh-region"),
        )
        .await;
    assert_states_rule_count_bound(
        "a fresh Region once the store holds its global bound",
        status,
        &body,
        &codestar::state::over_total_rule_limit(),
    );
}

/// RULE (the same one, on a bound the request alone does not reach): the tags bound is on
/// the tags one RULE holds, so a call naming fewer keys than the bound still meets it when
/// the MERGE into the tags the rule already carries would take the rule past it — and that
/// path states the same single declared text, storing nothing.
///
/// The rows differ in how the overflow is composed: the tags the rule already holds and the
/// keys the call then adds on top of them.
#[tokio::test]
async fn the_merged_tag_bound_states_the_services_same_one_text() {
    let emulator = Emulator::new();
    let max = codestar::state::MAX_TAGS_PER_RULE;
    let expected = codestar::state::over_tag_limit();
    let tags_object = |keys: &[String]| -> Value {
        Value::Object(keys.iter().map(|key| (key.clone(), json!("v"))).collect())
    };

    // (case, tags the rule is created with, keys the call then supplies)
    let rows: [(&str, usize, usize); 4] = [
        ("the whole bound held, one key added", max, 1),
        ("one under the bound, two keys added", max - 1, 2),
        ("half the bound held, the whole bound added", max / 2, max),
        ("nothing held, the bound passed in one call", 0, max + 1),
    ];

    for (index, (case, held, added)) in rows.iter().enumerate() {
        let held_keys: Vec<String> = (0..*held).map(|key| format!("held-{key}")).collect();
        let mut created = create_body(&format!("merged-bound-{index}"));
        created["Tags"] = tags_object(&held_keys);
        let host = emulator
            .ok(case, "/createNotificationRule", &created)
            .await;
        let host_arn = string(&host, "Arn");

        // None of the supplied keys is one the rule already holds, so the merge would grow
        // the stored map by all of them.
        let added_keys: Vec<String> = (0..*added).map(|key| format!("added-{key}")).collect();
        let (status, body) = emulator
            .post(
                "/tagResource",
                &json!({ "Arn": host_arn, "Tags": tags_object(&added_keys) }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a merge past the bound is a 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "LimitExceededException",
            "case {case:?}: expected the modelled limit error, got {body}"
        );
        let stated = message(&body);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        assert!(
            !stated.contains("added-") && !stated.contains("held-"),
            "case {case:?}: the text states the bound, not the request, got {stated:?}"
        );

        // The refused merge stored nothing: the rule still holds exactly the tags it was
        // created with.
        let described = emulator
            .ok(case, "/describeNotificationRule", &json!({ "Arn": host_arn }))
            .await;
        let held_now = described
            .get("Tags")
            .and_then(Value::as_object)
            .map_or(0, serde_json::Map::len);
        assert_eq!(
            held_now, *held,
            "case {case:?}: a refused merge must store nothing, expected {held} tags, got \
             {described}"
        );
    }
}

/// Assert one refused create states a rule-count bound: the status and modelled error the
/// model declares for the class, and the service's own declared text for that bound.
fn assert_states_rule_count_bound(case: &str, status: u16, body: &Value, expected: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: a bound refusal is a 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        "LimitExceededException",
        "case {case:?}: expected the modelled limit error, got {body}"
    );
    let stated = message(body);
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
    assert!(
        !stated.contains("count-bound-"),
        "case {case:?}: the text states the bound, not the request, got {stated:?}"
    );
}

/// What a refusal may QUOTE of a value a request carried: the value itself while it fits the
/// one ceiling this tree quotes a submitted value under, and past it a prefix of exactly
/// that many bytes followed by the marker naming the whole value's byte count.
///
/// The ceiling is read off the shared constant that states it, and the rendering is written
/// out here rather than taken from the helper that produces it, so the assertion is about
/// what the wire carries rather than about which function built it. Every value this suite
/// submits is ASCII, so a prefix of that many bytes is a prefix of that many characters; the
/// multi-byte case is covered by the table in `crate::state`.
fn quoted(value: &str) -> String {
    let ceiling = service_common::validation::MAX_RESTORED_ECHO;
    if value.len() <= ceiling {
        return value.to_string();
    }
    format!("{}... [{} bytes]", &value[..ceiling], value.len())
}

/// RULE: every refusal this service words itself holds what it quotes of a value the request
/// carried to the one ceiling this tree quotes a submitted value under, so one submitted
/// value is reported the same way whichever refusal states it and no request sizes a
/// response body.
///
/// `NotificationRuleArn` declares a `@pattern` and no `@length`
/// (`smithy_query(query="shape",shape="NotificationRuleArn")`), and every input that carries
/// the member marks it `skip_validation`, so nothing ahead of a handler bounds the value a
/// caller puts there: the rows carry an `Arn` far past the ceiling and differ along which
/// refusal the value earns (the authorization refusal, the constraint clause decided one
/// branch later on the same string, the absent-resource text the tagging-API paths state,
/// and the two absent-rule texts) and along where the over-long run sits — in the ARN's
/// own resource field, or inside the rule id a well-formed rule ARN carries.
#[tokio::test]
async fn a_refusal_quotes_a_submitted_value_under_the_one_ceiling_whichever_class_states_it() {
    let ceiling = service_common::validation::MAX_RESTORED_ECHO;
    let run = "x".repeat(ceiling + 7);
    // Reads as an ARN of another service, so it names a resource no policy for these
    // actions can grant: the authorization refusal.
    let foreign_arn = format!("arn:aws:s3:::{run}");
    // No ARN at all: the constraint clause, decided one branch later on the same string.
    let not_an_arn = run.clone();
    // A rule ARN this service's expression admits, carrying an over-long rule id.
    let long_id_arn = absent_rule_arn("us-east-1", &run);

    let by_id = format!(
        "A notification rule with the Id {} was not found.",
        quoted(&run)
    );
    let reporting = format!(
        "A notification rule with the following ID cannot be found: {}. Verify that the \
         notification rule ID is correct, and then try again.",
        quoted(&run)
    );
    let no_resource = format!(
        "The following resource ARN was not found: {}. Make sure that the resource ARN is \
         correct and then try again.",
        quoted(&long_id_arn)
    );
    let pattern_clause = format!(
        "1 validation error detected: Value '{}' at 'arn' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {}",
        quoted(&not_an_arn),
        codestar::state::RULE_ARN_PATTERN
    );
    let target = json!({
        "TargetType": "SNS",
        "TargetAddress": "arn:aws:sns:us-east-1:123456789012:topic",
    });

    // (case, path, request, the value the refusal is about, expected status, code, message)
    let rows: Vec<(&str, &str, Value, &String, u16, &str, String)> = vec![
        (
            "an ARN of another service, refused as an authorization failure",
            "/deleteNotificationRule",
            json!({ "Arn": foreign_arn }),
            &foreign_arn,
            403,
            "AccessDeniedException",
            permissions_refusal(&quoted(&foreign_arn)),
        ),
        (
            "the same length, no ARN at all, refused as outside the modelled form",
            "/deleteNotificationRule",
            json!({ "Arn": not_an_arn }),
            &not_an_arn,
            400,
            "ValidationException",
            pattern_clause.clone(),
        ),
        (
            "a well-formed rule ARN no rule holds, on the rule-addressed read",
            "/describeNotificationRule",
            json!({ "Arn": long_id_arn }),
            &long_id_arn,
            404,
            "ResourceNotFoundException",
            reporting.clone(),
        ),
        (
            "the same ARN on a tag listing",
            "/listTagsForResource",
            json!({ "Arn": long_id_arn }),
            &long_id_arn,
            404,
            "ResourceNotFoundException",
            no_resource.clone(),
        ),
        (
            "the same ARN on a tag write",
            "/tagResource",
            json!({ "Arn": long_id_arn, "Tags": { "team": "builders" } }),
            &long_id_arn,
            404,
            "ResourceNotFoundException",
            no_resource.clone(),
        ),
        (
            "the same ARN on the rule-changing path that names the rule by the whole ARN",
            "/subscribe",
            json!({ "Arn": long_id_arn, "Target": target }),
            &long_id_arn,
            404,
            "ResourceNotFoundException",
            format!(
                "A notification rule with the Id {} was not found.",
                quoted(&long_id_arn)
            ),
        ),
        (
            "the same ARN on the rule-changing path that names the rule by its id",
            "/updateNotificationRule",
            json!({ "Arn": long_id_arn, "Status": "DISABLED" }),
            &long_id_arn,
            404,
            "ResourceNotFoundException",
            by_id.clone(),
        ),
        (
            "the same ARN on the path that models no absence error",
            "/unsubscribe",
            json!({
                "Arn": long_id_arn,
                "TargetAddress": "arn:aws:sns:us-east-1:123456789012:topic",
            }),
            &long_id_arn,
            400,
            "ValidationException",
            by_id.clone(),
        ),
    ];

    let emulator = Emulator::new();

    for (case, path, request, submitted, expected_status, expected_code, expected_message) in rows
    {
        let (status, body) = emulator.post(path, &request).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected {expected_status}, got {status} with a {} byte body",
            body.to_string().len()
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected {expected_code}, got {}",
            error_code(&body)
        );
        let stated = message(&body);
        assert_eq!(
            stated, expected_message,
            "case {case:?}: expected a message of {} bytes quoting the submitted value under \
             the ceiling, got one of {} bytes",
            expected_message.len(),
            stated.len()
        );
        assert!(
            !stated.contains(submitted.as_str()),
            "case {case:?}: the message must not carry the whole submitted value, got {} bytes \
             for a value of {} bytes",
            stated.len(),
            submitted.len()
        );
        assert!(
            stated.contains("... ["),
            "case {case:?}: expected the quote to be marked as an elision, got a message of {} \
             bytes",
            stated.len()
        );
    }
}

/// RULE: the refusal of a page token is one more refusal this service words itself, so what
/// it quotes of the `NextToken` the request carried is held to the same ceiling as every
/// other value a refusal of this service quotes — the token is named while it fits, and past
/// the ceiling only a prefix of it plus the whole value's byte count.
///
/// `NextToken` declares a `@pattern` and no `@length`
/// (`smithy_query(query="shape",shape="NextToken")`), so nothing ahead of a handler bounds
/// the value a caller puts there. The rows differ along what the rule generalises over: the
/// SIZE of the token (short, exactly at the ceiling, one byte past it, far past it) and the
/// characters it is built from (hexadecimal, and the `/+=` characters the pattern admits),
/// crossed with every paginated operation, all of which decode a token through the one
/// function that words this refusal.
#[tokio::test]
async fn a_refused_page_token_is_quoted_under_the_one_ceiling_on_every_paginated_operation() {
    let ceiling = service_common::validation::MAX_RESTORED_ECHO;

    // (case, the token the request submits) — every one satisfies `^[\w/+=]+$`, so it
    // reaches the handler, and none of them decodes to a position this service minted.
    let tokens: Vec<(&str, String)> = vec![
        ("a short token", "notarealtoken".to_string()),
        ("a token exactly at the ceiling", "a".repeat(ceiling)),
        ("a token one byte past the ceiling", "a".repeat(ceiling + 1)),
        ("a token far past the ceiling", "a".repeat(8 * ceiling)),
        (
            "a long token of the padding characters the pattern admits",
            "a/b+c=".repeat(ceiling),
        ),
    ];

    let emulator = Emulator::new();
    // Something for the rule and target listings to page over, so the refusal is the
    // token's and not an empty store's.
    emulator
        .ok(
            "seed",
            "/createNotificationRule",
            &json!({
                "Name": "page-token-ceiling-rule",
                "Resource": "arn:aws:codecommit:us-east-1:123456789012:MyRepo",
                "DetailType": "BASIC",
                "EventTypeIds": ["codecommit-repository-comments-on-commits"],
                "Targets": [{
                    "TargetType": "SNS",
                    "TargetAddress": "arn:aws:sns:us-east-1:123456789012:page-token-ceiling",
                }],
            }),
        )
        .await;

    for path in PAGINATED_PATHS {
        for (token_case, token) in &tokens {
            let case = format!("{token_case} on {path}");
            let expected = format!("Invalid nextToken parameter {}.", quoted(token));
            let (status, body) = emulator.post(path, &json!({ "NextToken": token })).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with a {} byte body",
                body.to_string().len()
            );
            assert_eq!(
                error_code(&body),
                "InvalidNextTokenException",
                "case {case:?}: expected InvalidNextTokenException, got {}",
                error_code(&body)
            );
            let stated = message(&body);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected a message of {} bytes quoting the token under the \
                 ceiling, got one of {} bytes",
                expected.len(),
                stated.len()
            );
            if token.len() > ceiling {
                assert!(
                    !stated.contains(token.as_str()),
                    "case {case:?}: the message must not carry the whole token, got {} bytes \
                     for a token of {} bytes",
                    stated.len(),
                    token.len()
                );
                assert!(
                    stated.contains("... ["),
                    "case {case:?}: expected the quote to be marked as an elision, got a \
                     message of {} bytes",
                    stated.len()
                );
            }
        }
    }
}
