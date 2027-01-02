// SPDX-License-Identifier: CC0-1.0

//! How Security Hub words the request-validation refusals its two surfaces state, over the
//! classes a value can break that are NOT a value outside a `@range` (the sibling suite
//! `tests/all/parameter_range_refusals.rs` holds that one).
//!
//! RULE: a request refused before any handler runs is answered HTTP 400 with the
//! client-input error the addressed operation's own model declares, in the envelope every
//! failure of this service carries, and a `Message` stating:
//!
//! * for a collection outside a `@length` bound, the parameter, the SIZE the request carried
//!   and the bound the model declares;
//! * for a string outside a `@length` bound, the parameter, the value the request carried and
//!   the longest value its published constraints describe;
//! * for a query value the member's modelled number cannot hold, the parameter and the text
//!   the caller sent, after the article that sentence's fixed text carries — never the
//!   codec's own diagnostic;
//! * for the idempotency token an operation requires beside the members its model marks
//!   `@required`, the parameter the request left out — stated ahead of anything this
//!   service's own state says about the call;
//! * for a union carried with other than one of its members, and for an action whose type
//!   names a configuration it does not carry, what the request has to choose or carry.
//!
//! The VOCABULARY those sentences are stated in is the serving surface's: the cross-account
//! INVITATION surface names a parameter in the lowerCamel spelling and states neither the
//! value nor the bound.
//!
//! Every case drives the real restJson1 wire path through `MultiServiceRouter`, so a status,
//! a header or a serialized member that is wrong on the wire fails here.

use serde_json::{json, Value};

// The harness, the answer and the envelope assertion the sibling boundary-refusal suites
// already drive the wire with, reused rather than copied, so the suites cannot drift into
// two different request signings.
use crate::parameter_range_refusals::{assert_refused, Answer, Harness};

/// The client-input error the v2 surface and the connector plane declare.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The client-input error the CSPM surface declares.
const INVALID_INPUT_EXCEPTION: &str = "InvalidInputException";

/// A `CreateAutomationRuleV2` body carrying every member the model marks required and the
/// idempotency token the operation requires, with `actions` as its action list.
fn rule_with_actions(actions: Value) -> Value {
    json!({
        "ClientToken": "size-bound-probe",
        "RuleName": "probed",
        "Description": "probed",
        "RuleOrder": 1,
        "Criteria": { "OcsfFindingCriteria": {} },
        "Actions": actions,
    })
}

/// One action the model admits, named so a list can carry several of them.
fn action(comment: &str) -> Value {
    json!({
        "Type": "FINDING_FIELDS_UPDATE",
        "FindingFieldsUpdate": { "Comment": comment },
    })
}

/// RULE: a collection or a string outside a `@length` bound is refused with the sentence
/// naming the parameter, the size the request carried and the bound the model declares —
/// whichever bound was broken, whichever kind of value carried it, and whichever operation
/// was addressed.
///
/// The rows span what the rule generalises over: both halves of a bound, a list, a map and
/// a string, both client-input errors, a member carried in the body of one operation and of
/// another, and sizes either side of the published bound.
#[tokio::test]
async fn a_value_outside_its_length_bound_is_refused_naming_the_size_and_the_bound() {
    let harness = Harness::subscribed().await;

    // (case, method, path, body, exception, message)
    let rows: Vec<(&str, &str, &str, Value, &str, &str)> = vec![
        (
            "CreateAutomationRuleV2 with an empty action list",
            "POST",
            "/automationrulesv2/create",
            rule_with_actions(json!([])),
            VALIDATION_EXCEPTION,
            "Invalid parameter 'Actions'. Size '0' is less than minimum value: 1.",
        ),
        (
            "CreateAutomationRuleV2 with two actions where the model admits one",
            "POST",
            "/automationrulesv2/create",
            rule_with_actions(json!([action("first"), action("second")])),
            VALIDATION_EXCEPTION,
            "Invalid parameter 'Actions'. Size '2' is greater than maximum value: 1.",
        ),
        (
            "CreateAutomationRuleV2 with an empty tag map",
            "POST",
            "/automationrulesv2/create",
            json!({
                "ClientToken": "size-bound-probe",
                "RuleName": "probed",
                "Description": "probed",
                "RuleOrder": 1,
                "Criteria": { "OcsfFindingCriteria": {} },
                "Actions": [action("tagged")],
                "Tags": {},
            }),
            VALIDATION_EXCEPTION,
            "Invalid parameter 'Tags'. Size '0' is less than minimum value: 1.",
        ),
        (
            "CreateAutomationRuleV2 with a client token past the length its pattern publishes",
            "POST",
            "/automationrulesv2/create",
            json!({
                "ClientToken": "probe-token-0123456789012345678901234567890123456789012345678901234",
                "RuleName": "probed",
                "Description": "probed",
                "RuleOrder": 1,
                "Criteria": { "OcsfFindingCriteria": {} },
                "Actions": [action("tagged")],
            }),
            VALIDATION_EXCEPTION,
            "Invalid parameter 'ClientToken'. \
             'probe-token-0123456789012345678901234567890123456789012345678901234' is longer \
             than maximum length: '64'.",
        ),
        (
            "GetEnabledStandards with an empty subscription-ARN list",
            "POST",
            "/standards/get",
            json!({ "StandardsSubscriptionArns": [] }),
            INVALID_INPUT_EXCEPTION,
            "Invalid parameter 'StandardsSubscriptionArns'. Size '0' is less than minimum \
             value: 1.",
        ),
        (
            "BatchEnableStandards with an empty subscription-request list",
            "POST",
            "/standards/register",
            json!({ "StandardsSubscriptionRequests": [] }),
            INVALID_INPUT_EXCEPTION,
            "Invalid parameter 'StandardsSubscriptionRequests'. Size '0' is less than \
             minimum value: 1.",
        ),
    ];

    for (case, method, path, body, exception, message) in rows {
        let answer = harness.call(method, path, Some(body)).await;
        assert_refused(case, &answer, exception, message);
    }
}

/// RULE: a size INSIDE the published bound is not refused for it — the refusal is of a
/// collection outside the bound, so what a request at the bound then answers is its own
/// business.
#[tokio::test]
async fn a_size_within_its_published_bound_is_not_refused_for_it() {
    let harness = Harness::subscribed().await;

    // (case, method, path, body) — every collection is inside its own published bounds.
    let admitted: Vec<(&str, &str, &str, Value)> = vec![
        (
            "CreateAutomationRuleV2 with the one action the model admits",
            "POST",
            "/automationrulesv2/create",
            rule_with_actions(json!([action("only")])),
        ),
        (
            "GetEnabledStandards with one subscription ARN",
            "POST",
            "/standards/get",
            json!({
                "StandardsSubscriptionArns": [
                    "arn:aws:securityhub:us-east-1:000000000000:subscription/\
                     aws-foundational-security-best-practices/v/1.0.0",
                ],
            }),
        ),
    ];

    for (case, method, path, body) in admitted {
        let answer = harness.call(method, path, Some(body)).await;
        let rendered = answer.body.to_string();
        assert!(
            !rendered.contains("Size '"),
            "case {case:?}: a size inside the published bound must not be refused for it, \
             got {} with {rendered}",
            answer.status
        );
    }
}

/// RULE: a query value the member's modelled number cannot hold is refused with the
/// operation's own client-input error, naming the parameter and the text the caller sent —
/// never a diagnostic of the codec that could not read it. The article before the value is
/// the service's own fixed text (`Expected a number, value was a <value>.`).
///
/// The rows span what the rule generalises over: the text that was sent (a word, a fraction,
/// a value carrying a space, a value past the modelled width), the operation addressed and
/// the client-input error its model declares.
#[tokio::test]
async fn an_unconvertible_query_number_is_refused_naming_the_parameter_and_the_value() {
    let harness = Harness::subscribed().await;

    // (case, path, exception, message)
    let rows: Vec<(&str, String, &str, String)> = vec![
        (
            "ListStandardsControlAssociations with a word as its page size",
            "/associations?SecurityControlId=ACM.1&MaxResults=fifty".to_string(),
            INVALID_INPUT_EXCEPTION,
            "Invalid parameter 'MaxResults'. Expected a number, value was a fifty.".to_string(),
        ),
        (
            "ListStandardsControlAssociations with a fractional page size",
            "/associations?SecurityControlId=ACM.1&MaxResults=2.5".to_string(),
            INVALID_INPUT_EXCEPTION,
            "Invalid parameter 'MaxResults'. Expected a number, value was a 2.5.".to_string(),
        ),
        (
            "ListStandardsControlAssociations with a page size carrying a space",
            "/associations?SecurityControlId=ACM.1&MaxResults=ten%20of%20them".to_string(),
            INVALID_INPUT_EXCEPTION,
            "Invalid parameter 'MaxResults'. Expected a number, value was a ten of them."
                .to_string(),
        ),
        (
            "DescribeProducts with a page size past the modelled width",
            "/products?MaxResults=2147483648".to_string(),
            INVALID_INPUT_EXCEPTION,
            "Invalid parameter 'MaxResults'. Expected a number, value was a 2147483648."
                .to_string(),
        ),
        (
            "ListAutomationRulesV2 with a word as its page size",
            "/automationrulesv2/list?MaxResults=lots".to_string(),
            VALIDATION_EXCEPTION,
            "Invalid parameter 'MaxResults'. Expected a number, value was a lots.".to_string(),
        ),
    ];

    for (case, path, exception, message) in rows {
        let answer = harness.call("GET", &path, None).await;
        assert_refused(case, &answer, exception, &message);
        assert!(
            !answer.member("Message").contains("i32"),
            "case {case:?}: the sentence states the parameter and the value, not the codec's \
             own diagnostic, got {}",
            answer.body
        );
    }
}

/// RULE: the cross-account invitation surface words the same two classes its own way — the
/// parameter in the lowerCamel spelling, and neither the value nor the bound.
///
/// The rows span what the rule generalises over: both halves of the published page-size
/// range and a page size that is no number at all.
#[tokio::test]
async fn the_invitation_surface_words_its_refusals_as_the_membership_surface_does() {
    let harness = Harness::subscribed().await;

    // (case, path, message)
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "ListInvitations with a page size below its floor",
            "/invitations?MaxResults=0",
            "The request is rejected because the parameter maxResults is out-of-bounds.",
        ),
        (
            "ListInvitations with a page size past its ceiling",
            "/invitations?MaxResults=51",
            "The request is rejected because the parameter maxResults is out-of-bounds.",
        ),
        (
            "ListInvitations with a word as its page size",
            "/invitations?MaxResults=fifty",
            "The request is rejected because the parameter maxResults has an invalid value.",
        ),
    ];

    for (case, path, message) in rows {
        let answer = harness.call("GET", path, None).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} with {}",
            answer.status, answer.body
        );
        let actual = answer.member("Message");
        assert_eq!(
            actual, message,
            "case {case:?}: expected the message {message:?}, got {actual:?} in {}",
            answer.body
        );
        // The body's own discriminator and the `x-amzn-errortype` header both name the
        // shape, as they do for every other failure of this service.
        assert_eq!(
            (answer.member("__type"), answer.error_type.clone()),
            (
                INVALID_INPUT_EXCEPTION.to_string(),
                INVALID_INPUT_EXCEPTION.to_string()
            ),
            "case {case:?}: expected the shape in the body's discriminator and in \
             x-amzn-errortype, got {:?} with {}",
            answer.error_type,
            answer.body
        );
    }
}

/// RULE: a page size the invitation surface's published range admits is not refused for it.
#[tokio::test]
async fn a_page_size_the_invitation_surface_admits_is_not_refused_for_it() {
    let harness = Harness::subscribed().await;

    for value in ["1", "25", "50"] {
        let case = format!("ListInvitations with MaxResults={value}");
        let answer = harness
            .call("GET", &format!("/invitations?MaxResults={value}"), None)
            .await;
        let rendered = answer.body.to_string();
        assert!(
            !rendered.contains("out-of-bounds") && !rendered.contains("invalid value"),
            "case {case:?}: a page size inside the published range must not be refused for \
             it, got {} with {rendered}",
            answer.status
        );
    }
}

/// RULE: an operation that requires the idempotency token its input declares refuses a
/// request that leaves it out, naming that parameter — and does so ahead of anything this
/// service's own state says about the call, so a caller learns which parameter it omitted
/// rather than reading a report about its subscription.
///
/// The rows span what the rule generalises over: an account that has enabled the V2 service
/// and one that has not, a request repeated, and the token supplied — which is not refused.
#[tokio::test]
async fn an_operation_that_requires_an_idempotency_token_refuses_a_request_without_one() {
    let omitted = json!({
        "RuleName": "probed",
        "Description": "probed",
        "RuleOrder": 1,
        "Criteria": { "OcsfFindingCriteria": {} },
        "Actions": [action("triaged")],
    });
    let message = "Missing required parameter: 'ClientToken'.";

    // The subscription state of the account does not decide this refusal: the request's own
    // parameters are read first, on both sides of the decision.
    for (case, harness) in [
        ("an account that has enabled the V2 service", Harness::subscribed().await),
        ("an account that has not", Harness::new()),
    ] {
        for attempt in 1..=2 {
            let case = format!("{case} (attempt {attempt})");
            let answer = harness
                .call("POST", "/automationrulesv2/create", Some(omitted.clone()))
                .await;
            assert_refused(&case, &answer, VALIDATION_EXCEPTION, message);
        }
    }

    // The token supplied: the create is not refused for it, and the rule it made reads back.
    let harness = Harness::subscribed().await;
    let answer = harness
        .call(
            "POST",
            "/automationrulesv2/create",
            Some(rule_with_actions(json!([action("triaged")]))),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case a create carrying its idempotency token: expected 200, got {} with {}",
        answer.status, answer.body
    );
    let identifier = answer.member("RuleId");
    assert!(
        !identifier.is_empty(),
        "case a create carrying its idempotency token: expected the minted RuleId, got {}",
        answer.body
    );
    let read_back = harness
        .call("GET", &format!("/automationrulesv2/{identifier}"), None)
        .await;
    assert_eq!(
        read_back.status, 200,
        "case reading the created rule back: expected 200, got {} with {}",
        read_back.status, read_back.body
    );
    assert_eq!(
        read_back.member("RuleId"),
        identifier,
        "case reading the created rule back: expected the rule the create minted, got {}",
        read_back.body
    );
}

/// RULE: a request that names an operation's own method and URI but leaves out a member the
/// model both marks `@required` and binds to the query string is refused for that omission —
/// the parameter named, in the operation's own client-input error — rather than answered as a
/// route nobody serves.
///
/// The rows are every route of this model that declares such a member
/// (`src/service/validation.rs` holds the list to the model), which span what the rule
/// generalises over: two methods, a URI with a label and two without, and a member whose
/// query name differs in case from the member the message names.
#[tokio::test]
async fn a_request_that_omits_a_required_query_member_is_refused_naming_it() {
    let harness = Harness::subscribed().await;

    // (case, method, path, the parameter the refusal names)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "ListStandardsControlAssociations with no SecurityControlId",
            "GET",
            "/associations",
            "SecurityControlId",
        ),
        (
            "ListStandardsControlAssociations with another parameter but no SecurityControlId",
            "GET",
            "/associations?MaxResults=10",
            "SecurityControlId",
        ),
        (
            "GetSecurityControlDefinition with no SecurityControlId",
            "GET",
            "/securityControl/definition",
            "SecurityControlId",
        ),
        (
            "UntagResource with no tag keys",
            "DELETE",
            "/tags/arn%3Aaws%3Asecurityhub%3Aus-east-1%3A000000000000%3Ahub%2Fdefault",
            "TagKeys",
        ),
    ];

    for (case, method, path, parameter) in rows {
        let answer = harness.call(method, path, None).await;
        assert_refused(
            case,
            &answer,
            INVALID_INPUT_EXCEPTION,
            &format!("Missing required parameter: '{parameter}'."),
        );
    }

    // The member supplied: the request reaches the operation the route names, whatever that
    // operation then answers, and is not refused for an omission.
    for (case, method, path) in [
        (
            "ListStandardsControlAssociations with a SecurityControlId",
            "GET",
            "/associations?SecurityControlId=ACM.1",
        ),
        (
            "GetSecurityControlDefinition with a SecurityControlId",
            "GET",
            "/securityControl/definition?SecurityControlId=ACM.1",
        ),
    ] {
        let answer = harness.call(method, path, None).await;
        let rendered = answer.body.to_string();
        assert!(
            !rendered.contains("Missing required parameter"),
            "case {case:?}: a request that omits nothing must not be refused for an omission, \
             got {} with {rendered}",
            answer.status
        );
    }
}

/// RULE: a union member of an operation's input that the request carried other than exactly
/// one member for is refused naming that parameter and the members the union chooses
/// between — a union IS one of its members, so a document carrying none of them, or two, is
/// not a value of it at all.
///
/// The rows span what the rule generalises over: no member at all and both members at once,
/// on an account that has enabled the V2 service and one that has not — the request's own
/// parameters are read before anything this service's state says about the call.
#[tokio::test]
async fn a_union_carried_with_other_than_one_member_is_refused_naming_them() {
    let message =
        "Criteria must specify exactly one of OcsfFindingCriteria or ResourceCriteria";

    // (case, the Criteria the request carried)
    let rows: Vec<(&str, Value)> = vec![
        ("no member at all", json!({})),
        (
            "both members at once",
            json!({
                "OcsfFindingCriteria": {},
                "ResourceCriteria": {},
            }),
        ),
    ];

    for (case, criteria) in rows {
        for (subscription, harness) in [
            (
                "an account that has enabled the V2 service",
                Harness::subscribed().await,
            ),
            ("an account that has not", Harness::new()),
        ] {
            let case = format!("Criteria with {case}, {subscription}");
            let answer = harness
                .call(
                    "POST",
                    "/automationrulesv2/create",
                    Some(json!({
                        "ClientToken": "criteria-probe",
                        "RuleName": "probed",
                        "Description": "probed",
                        "RuleOrder": 1,
                        "Criteria": criteria,
                        "Actions": [action("triaged")],
                    })),
                )
                .await;
            assert_refused(&case, &answer, VALIDATION_EXCEPTION, message);
        }
    }
}

/// RULE: an action of a V2 automation rule carries the configuration its own `Type` names —
/// a request whose action states a type without that configuration is refused naming both,
/// and, like every other check this operation states of its own, ahead of anything this
/// service's state says about the call.
///
/// The rows are every action type the model publishes
/// (`smithy_query(query="shape", shape="AutomationRulesActionTypeV2")`), each tested with no
/// configuration at all and with the configuration ANOTHER type names, so the rule is about
/// the type the action states and not about which member happens to be set.
#[tokio::test]
async fn an_action_without_the_configuration_its_type_names_is_refused() {
    /// A `ResourceFieldsUpdate` the model admits: its one required member, carrying a value
    /// `ResourceCriticality` declares.
    fn resource_fields_update() -> Value {
        json!({ "Criticality": "Medium" })
    }

    // (the action type, the configuration it names and a value the model admits for it, the
    // configuration another type names and a value the model admits for it)
    /// One row: the action type, the configuration it names with a value the model admits
    /// for it, and the configuration another type names with a value the model admits for
    /// that one.
    type ActionRow = (&'static str, &'static str, fn() -> Value, &'static str, fn() -> Value);

    let rows: &[ActionRow] = &[
        (
            "FINDING_FIELDS_UPDATE",
            "FindingFieldsUpdate",
            || json!({}),
            "ResourceFieldsUpdate",
            resource_fields_update,
        ),
        (
            "EXTERNAL_INTEGRATION",
            "ExternalIntegrationConfiguration",
            || json!({}),
            "FindingFieldsUpdate",
            || json!({}),
        ),
        (
            "RESOURCE_FIELDS_UPDATE",
            "ResourceFieldsUpdate",
            resource_fields_update,
            "FindingFieldsUpdate",
            || json!({}),
        ),
    ];

    let harness = Harness::subscribed().await;
    for (action_type, required, carried, another, other_value) in rows.iter().copied() {
        let message = format!("{required} configuration is required for {action_type} action type");
        for (case, action) in [
            ("no configuration at all", json!({ "Type": action_type })),
            (
                "the configuration of another type",
                json!({ "Type": action_type, another: other_value() }),
            ),
        ] {
            let case = format!("an action of type {action_type} with {case}");
            let answer = harness
                .call(
                    "POST",
                    "/automationrulesv2/create",
                    Some(json!({
                        "ClientToken": "action-probe",
                        "RuleName": "probed",
                        "Description": "probed",
                        "RuleOrder": 1,
                        "Criteria": { "OcsfFindingCriteria": {} },
                        "Actions": [action],
                    })),
                )
                .await;
            assert_refused(&case, &answer, VALIDATION_EXCEPTION, &message);
        }

        // The configuration its own type names: the create is not refused for it.
        let answer = harness
            .call(
                "POST",
                "/automationrulesv2/create",
                Some(json!({
                    "ClientToken": format!("action-probe-{action_type}"),
                    "RuleName": format!("rule-{action_type}"),
                    "Description": "probed",
                    "RuleOrder": 1,
                    "Criteria": { "OcsfFindingCriteria": {} },
                    "Actions": [json!({ "Type": action_type, required: carried() })],
                })),
            )
            .await;
        assert!(
            !answer.body.to_string().contains("configuration is required"),
            "case an action of type {action_type} carrying {required}: expected no refusal \
             for its configuration, got {} with {}",
            answer.status,
            answer.body
        );
    }
}

/// A refusal of this layer names the parameter and nothing of the framework's own counted
/// constraint envelope: a caller never reads one refusal half in this service's voice.
#[tokio::test]
async fn no_refused_request_reads_the_frameworks_counted_envelope() {
    let harness = Harness::subscribed().await;

    // (case, method, path, body)
    let refused: Vec<(&str, &str, &str, Option<Value>)> = vec![
        (
            "an empty action list",
            "POST",
            "/automationrulesv2/create",
            Some(rule_with_actions(json!([]))),
        ),
        (
            "a page size that is no number",
            "GET",
            "/products?MaxResults=fifty",
            None,
        ),
        (
            "an absent idempotency token",
            "POST",
            "/automationrulesv2/create",
            Some(json!({
                "RuleName": "probed",
                "Description": "probed",
                "RuleOrder": 1,
                "Criteria": { "OcsfFindingCriteria": {} },
                "Actions": [action("triaged")],
            })),
        ),
    ];

    for (case, method, path, body) in refused {
        let answer: Answer = harness.call(method, path, body).await;
        let rendered = answer.body.to_string();
        for leaked in ["validation error", "failed to satisfy constraint"] {
            assert!(
                !rendered.contains(leaked),
                "case {case:?}: expected this service's own sentence, got {rendered}"
            );
        }
    }
}
