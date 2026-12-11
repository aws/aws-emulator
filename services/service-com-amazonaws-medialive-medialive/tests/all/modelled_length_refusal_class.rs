// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request whose string member is outside the
//! `@length` its target shape declares, and what such a refusal leaves behind.
//!
//! A declared length bound is part of the request contract, so a value outside
//! it does not make the service judge a well-formed request: it makes the
//! REQUEST invalid, and it is refused the way AWS's request validation refuses
//! one — HTTP 400, the error code `ValidationException` (which no operation of
//! this service models, because it belongs to the layer ahead of them), and the
//! counted clause that echoes the submitted value, names the member as the
//! request spells it and states the bound that broke. A client branching on the
//! error code, or parsing that clause for the field and the limit, reads the
//! same answer whichever member of whichever resource it sent.
//!
//! This suite drives the whole sequence a caller sees around such a refusal: the
//! value AT the declared maximum is accepted, echoed and stored; one character
//! past it is refused with that code and that message; the refusal leaves the
//! stored value exactly as it was; and a later request inside the bound is
//! served. The rows span which RESOURCE the member belongs to, which MEMBER it
//! is, the bound it is held to and which end of that bound the value fell
//! outside — the recorded case of any one of them is one row.
//!
//! Every test drives the service the way a client does, through
//! `MultiServiceRouter::dispatch` with real HTTP requests, so what is asserted
//! is the emulator's wire behaviour rather than an internal function's return
//! value.

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::ops::types::{
    CLOUD_WATCH_ALARM_TEMPLATE_COMPARISON_OPERATOR_VALUES,
    CLOUD_WATCH_ALARM_TEMPLATE_STATISTIC_VALUES,
    CLOUD_WATCH_ALARM_TEMPLATE_TARGET_RESOURCE_TYPE_VALUES,
    CLOUD_WATCH_ALARM_TEMPLATE_TREAT_MISSING_DATA_VALUES,
};
use service_com_amazonaws_medialive_medialive::state::{
    MAX_METRIC_NAME_LEN, MAX_RESOURCE_DESCRIPTION_LEN, MAX_RESOURCE_NAME_LEN,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    call, error_code, error_message, medialive, too_long_message, too_short_message,
    VALIDATION_EXCEPTION,
};

/// The collections these resources are created in and addressed inside
/// (`smithy_query(query="operation", operation="<Operation>")`: POST
/// /prod/eventbridge-rule-template-groups and PATCH + GET of
/// /prod/eventbridge-rule-template-groups/{Identifier}, and the three beside
/// it).
const RULE_TEMPLATE_GROUPS: &str = "/prod/eventbridge-rule-template-groups";
const ALARM_TEMPLATE_GROUPS: &str = "/prod/cloudwatch-alarm-template-groups";
const RULE_TEMPLATES: &str = "/prod/eventbridge-rule-templates";
const ALARM_TEMPLATES: &str = "/prod/cloudwatch-alarm-templates";

/// One `EventBridgeRuleTemplateEventType` value, which a rule template's create
/// requires (`smithy_query(query="shape",
/// shape="EventBridgeRuleTemplateEventType")`).
const EVENT_TYPE: &str = "MEDIALIVE_CHANNEL_STATE_CHANGE";

/// Which resource a row holds its member on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resource {
    RuleTemplateGroup,
    AlarmTemplateGroup,
    RuleTemplate,
    AlarmTemplate,
}

impl Resource {
    /// The collection this resource is created in, and inside which one of them
    /// is addressed by identifier.
    fn collection(self) -> &'static str {
        match self {
            Self::RuleTemplateGroup => RULE_TEMPLATE_GROUPS,
            Self::AlarmTemplateGroup => ALARM_TEMPLATE_GROUPS,
            Self::RuleTemplate => RULE_TEMPLATES,
            Self::AlarmTemplate => ALARM_TEMPLATES,
        }
    }
}

/// One resource of each kind, created with values well inside every bound, and
/// answering the id a later request addresses it by.
async fn created(router: &MultiServiceRouter, case: &str, resource: Resource) -> String {
    let body = match resource {
        Resource::RuleTemplateGroup | Resource::AlarmTemplateGroup => {
            json!({ "name": "under-test", "description": "first description" })
        }
        Resource::RuleTemplate => {
            let group = group(router, case, Resource::RuleTemplateGroup).await;
            json!({
                "name": "under-test",
                "groupIdentifier": group,
                "eventType": EVENT_TYPE,
                "description": "first description",
            })
        }
        Resource::AlarmTemplate => {
            let group = group(router, case, Resource::AlarmTemplateGroup).await;
            json!({
                "name": "under-test",
                "groupIdentifier": group,
                "comparisonOperator": CLOUD_WATCH_ALARM_TEMPLATE_COMPARISON_OPERATOR_VALUES[1],
                "evaluationPeriods": 1,
                "metricName": "InputVideoFrameRate",
                "period": 60,
                "statistic": CLOUD_WATCH_ALARM_TEMPLATE_STATISTIC_VALUES[0],
                "targetResourceType": CLOUD_WATCH_ALARM_TEMPLATE_TARGET_RESOURCE_TYPE_VALUES[3],
                "threshold": 29.97,
                "treatMissingData": CLOUD_WATCH_ALARM_TEMPLATE_TREAT_MISSING_DATA_VALUES[3],
                "description": "first description",
            })
        }
    };
    let (status, created) = call(router, "POST", resource.collection(), Some(body)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: setup: expected {resource:?} to be created, got {status}: {created}"
    );
    created["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: setup: the created {resource:?} carries no id"))
        .to_string()
}

/// The group a template is created inside, answering the id its
/// `GroupIdentifier` names. A group of its own per template, so one row's
/// refusals cannot reach another's resources.
async fn group(router: &MultiServiceRouter, case: &str, resource: Resource) -> String {
    let (status, group) = call(
        router,
        "POST",
        resource.collection(),
        Some(json!({ "name": format!("group-{case}").replace(' ', "-") })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: setup: expected the {resource:?} to be created, got {status}: {group}"
    );
    group["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: setup: the created group carries no id"))
        .to_string()
}

/// One update of `member` on the resource `identifier` names.
async fn update(
    router: &MultiServiceRouter,
    resource: Resource,
    identifier: &str,
    member: &str,
    value: &str,
) -> (u16, Value) {
    call(
        router,
        "PATCH",
        &format!("{}/{identifier}", resource.collection()),
        Some(json!({ member: value })),
    )
    .await
}

/// The resource `identifier` names, read back through its own reader.
async fn read(
    router: &MultiServiceRouter,
    case: &str,
    resource: Resource,
    identifier: &str,
) -> Value {
    let (status, read) = call(
        router,
        "GET",
        &format!("{}/{identifier}", resource.collection()),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the stored {resource:?} to be readable, got {status}: {read}"
    );
    read
}

/// Rule: a string member whose value is outside the `@length` its target shape
/// declares is refused by request validation — 400 `ValidationException` with
/// the counted clause echoing the submitted value, naming the member as the
/// request spells it and stating the bound that broke — the value AT the bound
/// is served and stored, the refusal writes nothing, and a later value inside
/// the bound is served.
///
/// The rows span the RESOURCE (each of the four this family of operations
/// writes), the MEMBER (each bounded string those updates carry), the bound
/// itself (255, 1024 and 64 characters, each read off the member's target shape)
/// and the END of the bound the value fell outside (one character past the
/// maximum, and the empty string for a member whose minimum is one). Both
/// one-byte and two-byte characters fill the values, because the bound counts
/// characters rather than bytes.
#[tokio::test]
async fn a_member_outside_its_declared_length_is_refused_as_an_invalid_request() {
    // (the resource, the member it holds, that member's floor and ceiling)
    let rows: [(Resource, &str, usize, usize); 7] = [
        (
            Resource::RuleTemplateGroup,
            "description",
            0,
            MAX_RESOURCE_DESCRIPTION_LEN,
        ),
        (
            Resource::AlarmTemplateGroup,
            "description",
            0,
            MAX_RESOURCE_DESCRIPTION_LEN,
        ),
        (
            Resource::RuleTemplate,
            "description",
            0,
            MAX_RESOURCE_DESCRIPTION_LEN,
        ),
        (Resource::RuleTemplate, "name", 1, MAX_RESOURCE_NAME_LEN),
        (
            Resource::AlarmTemplate,
            "description",
            0,
            MAX_RESOURCE_DESCRIPTION_LEN,
        ),
        (Resource::AlarmTemplate, "name", 1, MAX_RESOURCE_NAME_LEN),
        (
            Resource::AlarmTemplate,
            "metricName",
            0,
            MAX_METRIC_NAME_LEN,
        ),
    ];

    // One byte per character and two, so the rows at the bound prove it counts
    // characters: 1024 two-byte characters are 2048 bytes.
    let fills: [(&str, char); 2] = [("one-byte characters", 'c'), ("two-byte characters", 'é')];

    for (resource, member, min, max) in rows {
        for (fill_case, fill) in fills {
            let case = format!("{resource:?}.{member} bounded to {min}..={max}, {fill_case}");
            let router = medialive();
            let id = created(&router, &case, resource).await;

            // The value AT the declared maximum is served, echoed and stored.
            let at_the_bound = fill.to_string().repeat(max);
            let (status, answered) = update(&router, resource, &id, member, &at_the_bound).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the value at the bound to be served, got {status}: \
                 {answered}"
            );
            assert_eq!(
                answered[member],
                json!(at_the_bound),
                "case {case:?}: expected the update to echo the value at the bound, got {:?}",
                answered[member]
            );
            let stored = read(&router, &case, resource, &id).await;
            assert_eq!(
                stored[member],
                json!(at_the_bound),
                "case {case:?}: expected the stored value at the bound, got {:?}",
                stored[member]
            );

            // One character past it is REFUSED, as the request-validation
            // failure it is, and the stored value is left exactly as it was.
            let past_the_bound = fill.to_string().repeat(max + 1);
            let (status, refused) = update(&router, resource, &id, member, &past_the_bound).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the value past the bound to be refused, got {status}: \
                 {refused}"
            );
            assert_eq!(
                error_code(status, &refused),
                VALIDATION_EXCEPTION,
                "case {case:?}: expected the request-validation refusal, got {refused}"
            );
            let expected = too_long_message(member, &past_the_bound, max);
            assert_eq!(
                error_message(&refused),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                error_message(&refused)
            );
            let after = read(&router, &case, resource, &id).await;
            assert_eq!(
                after[member],
                json!(at_the_bound),
                "case {case:?}: expected the refused update to store nothing, got {:?}",
                after[member]
            );

            // The empty string is below the floor where the floor is one, and
            // is refused with the sentence for THAT end of the bound.
            if min > 0 {
                let (status, refused) = update(&router, resource, &id, member, "").await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the empty value to be refused, got {status}: \
                     {refused}"
                );
                assert_eq!(
                    error_code(status, &refused),
                    VALIDATION_EXCEPTION,
                    "case {case:?}: expected the request-validation refusal, got {refused}"
                );
                let expected = too_short_message(member, "", min);
                assert_eq!(
                    error_message(&refused),
                    expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    error_message(&refused)
                );
            }

            // A later value inside the bound is served: the refusals above left
            // the resource updatable.
            let (status, answered) = update(&router, resource, &id, member, "final value").await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the value inside the bound to be served, got {status}: \
                 {answered}"
            );
            assert_eq!(
                answered[member],
                json!("final value"),
                "case {case:?}: expected the update to echo the final value, got {:?}",
                answered[member]
            );
        }
    }
}

/// Rule, at its other edge: the clause echoes the value the request sent, and a
/// value far longer than any clause may carry is elided rather than echoed in
/// full — the refusal still names the member and the bound, and the message is
/// not sized by the request.
///
/// The rows span the size of the submitted value (just past the bound, where the
/// echo is the value itself, and far past the ceiling one clause quotes) on the
/// member the bound is largest for.
#[tokio::test]
async fn the_clause_echoes_the_submitted_value_without_being_sized_by_it() {
    let router = medialive();
    let case = "the echo of a submitted description";
    let id = created(&router, case, Resource::RuleTemplateGroup).await;

    // (case, how many characters the request sends)
    let rows: [(&str, usize); 2] = [
        ("one past the bound", MAX_RESOURCE_DESCRIPTION_LEN + 1),
        ("far past any clause's ceiling", 64 * 1024),
    ];

    for (case, length) in rows {
        let submitted = "c".repeat(length);
        let (status, refused) = update(
            &router,
            Resource::RuleTemplateGroup,
            &id,
            "description",
            &submitted,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a {length}-character description to be refused, got \
             {status}: {refused}"
        );
        assert_eq!(
            error_code(status, &refused),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected the request-validation refusal, got {refused}"
        );
        let message = error_message(&refused);
        assert!(
            message.ends_with(&format!(
                "at 'description' failed to satisfy constraint: Member must have length less \
                 than or equal to {MAX_RESOURCE_DESCRIPTION_LEN}"
            )),
            "case {case:?}: expected the clause to name the member and the bound, got {message:?}"
        );
        if length <= 16 * 1024 {
            assert!(
                message.contains(&submitted),
                "case {case:?}: expected the clause to echo the submitted value, got a \
                 {}-character message",
                message.chars().count()
            );
            continue;
        }
        assert!(
            message.chars().count() < submitted.chars().count(),
            "case {case:?}: expected a message the request does not size, got {} characters \
             for {} submitted",
            message.chars().count(),
            submitted.chars().count()
        );
        assert!(
            message.contains(&format!("[{length} bytes]")),
            "case {case:?}: expected the elision to name the submitted byte count, got \
             {message:?}"
        );
    }
}
