// SPDX-License-Identifier: CC0-1.0

//! The OpsCenter target a rule delivers to: the OpsItem a matched event OPENS.
//!
//! EventBridge addresses OpsCenter as a target by an ARN that names no resource of the
//! account but the ingress itself — `arn:<partition>:ssm:<region>:<account>:opsitem:<severity>`
//! — and the delivery to it is an `ssm:CreateOpsItem`: one operational item per matched event,
//! so an event a rule matched becomes work an operator sees in OpsCenter.
//!
//! WHAT the item is opened with is what the TARGET receives, the way it is for every other
//! Systems Manager target of this service ([`super::ssm_target`]): a target that reshapes the
//! event ("Input: valid JSON text passed to the target", an `InputPath` or an
//! `InputTransformer`) is how a client states the item, in the members Systems Manager models
//! that call with — its `Title`, `Source` and `Description`, and the attributes an operator
//! triages by. The SEVERITY the target's own ARN names is what an input that states none is
//! opened at, which is the one thing the ARN of such a target carries.
//!
//! Nothing here decides whether the item may be opened: the call is made and OpsCenter
//! answers it, so an input that states no complete item is refused by the service that holds
//! the items and that refusal is what the delivery is dead-lettered with
//! ([`super::deliver`]) — including the create that names a dedup string an OPEN item already
//! carries, which is how one item per distinct dedup string is what a rule's firings leave
//! behind.
//!
//! The create is made as a SESSION of the role the target names where it names one
//! ([`super::target_role_session`]), so OpsCenter records that session as the item's creator.
//! A target naming NO role is accepted by `PutTargets` all the same — the role is a
//! prerequisite of this invocation rather than a member that call requires
//! ([`crate::state::request_validation`]) — and such a delivery opens its item as this
//! service itself, which is the identity OpsCenter then records for it.
//!
//! Split out of the parent for length, the way the two document targets are: it is a
//! self-contained concern, and nothing of the dispatch passes depends on how it makes its
//! call.

use super::*;

/// The resource type the OpsCenter ingress is addressed by, and the whole resource field of
/// such a target's ARN ahead of the severity it names.
pub(super) const OPS_ITEM_RESOURCE_TYPE: &str = "opsitem";

/// The action an OpsItem target's delivery performs, which the target's role has to be
/// allowed to do ("Actions defined by AWS Systems Manager", IAM Service Authorization
/// Reference).
pub(super) const CREATE_OPS_ITEM_ACTION: &str = "ssm:CreateOpsItem";

/// Whether `arn` addresses the OpsCenter ingress: the Systems Manager resource type above,
/// carrying at most the severity such a target names after it.
///
/// A resource field naming anything FURTHER (a path segment, a second colon-separated name)
/// addresses something else, so no item is opened for it.
pub(super) fn names_an_ops_item(arn: &str) -> bool {
    let Some(parsed) = ::service_common::arn::parse(arn) else {
        return false;
    };
    if parsed.vendor != ssm_target::SSM_ARN_NAMESPACE
        || parsed.resource_type() != OPS_ITEM_RESOURCE_TYPE
    {
        return false;
    }
    match parsed.resource.strip_prefix(OPS_ITEM_RESOURCE_TYPE) {
        Some("") => true,
        Some(named) => named
            .strip_prefix(':')
            .is_some_and(|severity| !severity.is_empty() && !severity.contains([':', '/'])),
        None => false,
    }
}

/// The severity an OpsItem target's ARN names, or `None` for one that names none.
///
/// "A specification of the severity level" (`OpsItem$Severity`): it is the one member such a
/// target's ARN carries, so it is what an input that states none is opened at.
fn ops_item_severity(arn: &str) -> Option<&str> {
    ::service_common::arn::parse(arn)?
        .resource
        .strip_prefix(OPS_ITEM_RESOURCE_TYPE)?
        .strip_prefix(':')
        .filter(|severity| !severity.is_empty())
}

/// The RESOURCE a delivery to the OpsCenter ingress target of `handover` performs its
/// `ssm:CreateOpsItem` on: the OpsItem that create OPENS, in the account and Region the
/// target's ARN addresses the ingress of.
///
/// Systems Manager publishes that action's resource as the ITEM
/// (`arn:<partition>:ssm:<region>:<account>:opsitem/<OpsItemId>`, IAM Service Authorization
/// Reference, the same form `CreateOpsItemResponse$OpsItemArn` is modelled with) — never the
/// ingress a target names, which is no resource of the account at all, so a grant written the
/// way that action is granted would cover nothing. The id is MINTED by the create, so there is
/// no item to name yet: the decision is taken over the account's OpsItem resource with no id
/// in it, which a grant written over the items a rule may open covers and a grant naming one
/// item that already exists does not.
///
/// Composed off the target's OWN ARN, so the partition, Region and account the decision is
/// taken in are the ones the target addressed. A target addressing no ingress at all is handed
/// to the decision exactly as it was written: nothing is composed for an ARN this delivery
/// cannot read.
pub(super) fn opened_item_resource(arn: &str) -> String {
    let composed = ::service_common::arn::parse(arn)
        .filter(|_| names_an_ops_item(arn))
        // The resource field is the ARN's own tail, so the fields ahead of it are taken from
        // the target rather than spelled again here.
        .map(|parsed| &arn[..arn.len() - parsed.resource.len()]);
    match composed {
        Some(head) => format!("{head}{OPS_ITEM_RESOURCE_TYPE}/"),
        None => arn.to_string(),
    }
}

/// Open one OpsItem for this handover's matched event, and answer what came of it.
///
/// The create is made AS a session of the target's role ([`target_role_session`]) where one
/// can be opened, so the item OpsCenter records names that session as its creator ("the ARN of
/// the Amazon Web Services account that created the OpsItem", `OpsItem$CreatedBy`).
pub(super) async fn create_ops_item(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    clients: &mut Clients,
    stores: &Stores<'_>,
    region: &str,
    handover: &Handover<'_>,
    body: &str,
) -> crate::state::InvocationOutcome {
    let target = handover.target;
    if !names_an_ops_item(&target.arn) {
        return crate::state::InvocationOutcome::NotAttempted(
            "the target ARN addresses no OpsCenter ingress".to_string(),
        );
    }
    // The item the TARGET states, in the members Systems Manager models the call with. A
    // target that asked for the event AS PUBLISHED states no item: the envelope is an event
    // rather than an item, and OpsCenter is what refuses a create that states none.
    let stated = target
        .reshapes()
        .then(|| crate::state::parse_delivered_event(body))
        .flatten();
    let stated = stated.as_ref().and_then(::serde_json::Value::as_object);
    let member = |name: &str| stated.and_then(|stated| named_member(stated, name));
    let text = |name: &str| {
        member(name)
            .and_then(::serde_json::Value::as_str)
            .map(str::to_string)
    };
    let session = target_role_session::open(stores, handover, target.role_arn.as_deref());
    let signed = session
        .as_ref()
        .map(|session| target_role_session::ssm_signed_as(callback, region, session));
    let answer = signed
        .as_ref()
        .unwrap_or_else(|| clients.ssm(callback, region))
        .create_ops_item()
        .set_title(text("Title"))
        .set_source(text("Source"))
        .set_description(text("Description"))
        .set_category(text("Category"))
        .set_ops_item_type(text("OpsItemType"))
        // "A specification of the severity level": the item's own, and the one the target's
        // ARN names for an input that states none.
        .set_severity(text("Severity").or_else(|| ops_item_severity(&target.arn).map(str::to_string)))
        // "The importance of this OpsItem in relation to other OpsItems in the system"
        // (`CreateOpsItemRequest$Priority`), which is a number rather than text.
        .set_priority(
            member("Priority")
                .and_then(::serde_json::Value::as_i64)
                .and_then(|priority| i32::try_from(priority).ok()),
        )
        // "Operational data is custom data that provides useful reference details about the
        // OpsItem" (`CreateOpsItemRequest$OperationalData`), each entry a value and the type
        // it is of — the member a create states its DEDUP string in, which is what makes one
        // item per distinct string.
        .set_operational_data(operational_data(member("OperationalData")))
        .send()
        .await;
    // The session existed for THIS call, so it is given up on every path out of it.
    target_role_session::forget(stores, session);
    outcome(answer, ssm_target::SSM_SERVICE_NAME)
}

/// The value the stated document holds for the member `name` of the call, or `None` when it
/// states none.
///
/// The member is matched by its NAME — its letters and digits, without regard to the case or
/// the separators one spelling carries and another does not — rather than by the exact
/// characters the input spelled it with. RECORDED behaviour: the item this target opens is
/// stated in an input a client writes by hand, and the create AWS makes from it takes the
/// member whether it was written as the model spells it (`OpsItemType`) or in the spelling
/// OpsCenter's own published event uses for the same member (`ops-item-type`) — a delivery
/// that read only the modelled spelling opens nothing for the other, which is the divergence
/// this reading fixes. A name the call does not carry still states nothing, so nothing is
/// inferred from an input that names something else.
fn named_member<'a>(
    stated: &'a ::serde_json::Map<String, ::serde_json::Value>,
    name: &str,
) -> Option<&'a ::serde_json::Value> {
    if let Some(value) = stated.get(name) {
        return Some(value);
    }
    let wanted = compared(name);
    stated
        .iter()
        .find(|(held, _)| compared(held) == wanted)
        .map(|(_, value)| value)
}

/// A member name as it is COMPARED: its letters and digits, lowercased, so the separators one
/// spelling of a name carries and another does not decide nothing ([`named_member`]).
fn compared(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

/// The `OperationalData` the target stated, as the map that call takes: each member's `Value`
/// and the `Type` it is of.
///
/// An entry that states no `Value` is left out rather than opened empty: the member is "the
/// value of the OperationalData key" and an entry without one states nothing.
fn operational_data(
    stated: Option<&::serde_json::Value>,
) -> Option<::std::collections::HashMap<String, ::aws_sdk_ssm::types::OpsItemDataValue>> {
    let data = stated?.as_object()?;
    let mut held: ::std::collections::HashMap<String, ::aws_sdk_ssm::types::OpsItemDataValue> =
        ::std::collections::HashMap::new();
    for (key, entry) in data {
        let entry = entry.as_object()?;
        let value = named_member(entry, "Value").and_then(::serde_json::Value::as_str)?;
        let kind = named_member(entry, "Type")
            .and_then(::serde_json::Value::as_str)
            .map(::aws_sdk_ssm::types::OpsItemDataType::from);
        held.insert(
            key.clone(),
            ::aws_sdk_ssm::types::OpsItemDataValue::builder()
                .value(value)
                .set_type(kind)
                .build(),
        );
    }
    Some(held)
}

