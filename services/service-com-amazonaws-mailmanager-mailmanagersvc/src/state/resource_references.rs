// SPDX-License-Identifier: CC0-1.0

//! Which stored resource still NAMES the resource a delete was asked to remove, and how that
//! delete words its refusal.
//!
//! A rule set names the archive an `ArchiveAction` delivers to ("the identifier of the archive
//! to send the email to", `ArchiveAction$TargetArchive`) and the relay a `RelayAction` hands a
//! message to ("the identifier of the relay resource to be used when relaying an email",
//! `RelayAction$Relay`); a traffic policy and a rule set both name the address lists a boolean
//! condition evaluates an address against ("the address lists that will be used for
//! evaluation", `IngressIsInAddressList$AddressLists` and `RuleIsInAddressList$AddressLists`).
//!
//! Removing a resource one of those still names would leave the naming resource pointing at
//! nothing, so the delete is refused instead: the request conflicts with the configuration this
//! account holds, which is the modelled `ConflictException` ("the request configuration has
//! conflicts. For details, see the accompanying error message"). The scan is READ-ONLY and is
//! asked BEFORE a delete writes anything, so a refused delete leaves the resource exactly as it
//! was — readable, listable and, for an archive, still [`ARCHIVE_STATE_ACTIVE`].
//!
//! One module for every reference the store holds, so the three deletes ask the same question
//! of the same graph and a resource kind cannot be guarded on one surface and not on another.

use super::*;
use crate::ops::types::{
    IngressBooleanToEvaluate, PolicyCondition, Rule, RuleAction, RuleBooleanToEvaluate,
    RuleCondition,
};

/// The HTTP status this service answers the in-use refusal at.
///
/// 400, not the `@httpError(409)` the modelled `ConflictException` carries: the recorded wire
/// answer to a delete refused for a reference another resource holds is the client-error
/// status, which is how this service states that the REQUEST is at fault — the resource the
/// caller has to take the reference out of is the one it named. Returned through
/// `crate::scaffolded::Scaffolded::modeled_with_status`, which keeps the modelled shape, its
/// `Message` member and its wire error code and changes only the status, exactly as an
/// address-list lookup miss is answered ([`ADDRESS_LIST_LOOKUP_STATUS`]). The OTHER conflicts
/// this service answers keep the declared 409, which is the status recorded for them (the
/// `ResourceStatusReason` CloudFormation quotes for an `AddressListName` another resource of a
/// stack already took carries it): the status is per recorded refusal, not one number for
/// every conflict.
pub const RESOURCE_IN_USE_STATUS: u16 = 400;

/// How the referring resource kind is SPELLED in the refusal of an address-list delete: the
/// modelled resource name, followed by the `(s)` that covers one referrer or several.
const REFERRING_TRAFFIC_POLICY: &str = "TrafficPolicy";
/// See [`REFERRING_TRAFFIC_POLICY`].
const REFERRING_RULE_SET: &str = "RuleSet";

/// The whole refusal `DeleteAddressList` answers for a list some stored resource still names,
/// or `None` when nothing names it (an id that resolves to no stored list included — that one
/// is the delete's own not-found refusal).
///
/// The sentence names the kind of resource that holds the reference and the ids of the
/// referrers, so a caller knows what to take the reference out of first. A list that both a
/// traffic policy and a rule set name is reported for the TRAFFIC POLICIES: the statements of a
/// policy are what an ingress endpoint filters its traffic with, so that is the reference a
/// caller meets first.
pub fn address_list_in_use_refusal(
    store: &ComAmazonawsMailmanagerMailmanagersvcState,
    address_list_id: &str,
) -> Option<String> {
    let record = store.address_lists.get(address_list_id)?;
    let policies = traffic_policies_using_address_list(store, record);
    if !policies.is_empty() {
        return Some(address_list_in_use_message(
            &record.address_list_id,
            REFERRING_TRAFFIC_POLICY,
            &policies,
        ));
    }
    let rule_sets = rule_sets_using_address_list(store, record);
    (!rule_sets.is_empty()).then(|| {
        address_list_in_use_message(&record.address_list_id, REFERRING_RULE_SET, &rule_sets)
    })
}

/// The whole refusal `DeleteArchive` answers for an archive a stored rule set still delivers
/// to, or `None` when no rule set names it.
pub fn archive_in_use_refusal(
    store: &ComAmazonawsMailmanagerMailmanagersvcState,
    archive_id: &str,
) -> Option<String> {
    let record = store.archives.get(archive_id)?;
    let rule_set_id = rule_sets_using_archive(store, record).into_iter().next()?;
    Some(archive_in_use_message(&record.archive_id, &rule_set_id))
}

/// The whole refusal `DeleteRelay` answers for a relay a stored rule set still relays through,
/// or `None` when no rule set names it.
pub fn relay_in_use_refusal(
    store: &ComAmazonawsMailmanagerMailmanagersvcState,
    relay_id: &str,
) -> Option<String> {
    let record = store.relays.get(relay_id)?;
    let rule_set_id = rule_sets_using_relay(store, record).into_iter().next()?;
    Some(relay_in_use_message(&record.relay_id, &rule_set_id))
}

/// How an address-list delete words the refusal of a list `referring_ids` still name.
///
/// The fixed text is "AddressList " followed by " is in use by ", the referring resource kind
/// with its "(s)" and " with id(s) "; the variable parts are the id the request named and the
/// ids of the resources that name it, separated by ", " where there is more than one — the
/// sentence recorded for this refusal, whose `id(s)` is what says the list is read back
/// whatever the number of referrers. Carried by the modelled `ConflictException`.
fn address_list_in_use_message(
    address_list_id: &str,
    referring_kind: &str,
    referring_ids: &[String],
) -> String {
    format!(
        "AddressList {address_list_id} is in use by {referring_kind}(s) with id(s) {}",
        referring_ids.join(", ")
    )
}

/// How `DeleteArchive` words the refusal of an archive a rule set still delivers to.
///
/// The fixed text is "Archive <", "> is in use by ruleset with id <" and ">." — the angle
/// brackets and the closing stop included — and the two variable parts are the `ArchiveId` the
/// request named and the `RuleSetId` of the rule set that names it: the sentence recorded for
/// this refusal. Carried by the modelled `ConflictException`.
fn archive_in_use_message(archive_id: &str, rule_set_id: &str) -> String {
    format!("Archive <{archive_id}> is in use by ruleset with id <{rule_set_id}>.")
}

/// How `DeleteRelay` words the refusal of a relay a rule set still relays through; the same
/// fixed text and the same variable parts as [`archive_in_use_message`], with the resource kind
/// this delete addresses at the front, as recorded.
fn relay_in_use_message(relay_id: &str, rule_set_id: &str) -> String {
    format!("Relay <{relay_id}> is in use by ruleset with id <{rule_set_id}>.")
}

/// The `TrafficPolicyId` of every stored traffic policy whose statements evaluate an address
/// against `address_list`, in the store's one stable order.
fn traffic_policies_using_address_list(
    store: &ComAmazonawsMailmanagerMailmanagersvcState,
    address_list: &AddressListRecord,
) -> Vec<String> {
    store
        .traffic_policies
        .values()
        .filter(|policy| {
            policy.policy_statements.iter().any(|statement| {
                statement
                    .conditions
                    .iter()
                    .any(|condition| policy_condition_names(condition, address_list))
            })
        })
        .map(|policy| policy.traffic_policy_id.clone())
        .collect()
}

/// The `RuleSetId` of every stored rule set whose rules evaluate an address against
/// `address_list`, in the store's one stable order.
fn rule_sets_using_address_list(
    store: &ComAmazonawsMailmanagerMailmanagersvcState,
    address_list: &AddressListRecord,
) -> Vec<String> {
    rule_sets_naming(store, |rule| rule_names_address_list(rule, address_list))
}

/// The `RuleSetId` of every stored rule set with an `ArchiveAction` delivering to `archive`, in
/// the store's one stable order.
fn rule_sets_using_archive(
    store: &ComAmazonawsMailmanagerMailmanagersvcState,
    archive: &ArchiveRecord,
) -> Vec<String> {
    rule_sets_naming(store, |rule| {
        rule.actions.iter().any(|action| match action {
            RuleAction::Archive(archive_action) => {
                archive_handle_names(archive, &archive_action.target_archive)
            }
            _ => false,
        })
    })
}

/// The `RuleSetId` of every stored rule set with a `RelayAction` relaying through `relay`, in
/// the store's one stable order.
fn rule_sets_using_relay(
    store: &ComAmazonawsMailmanagerMailmanagersvcState,
    relay: &RelayRecord,
) -> Vec<String> {
    rule_sets_naming(store, |rule| {
        rule.actions.iter().any(|action| match action {
            RuleAction::Relay(relay_action) => {
                // `RelayAction$Relay` is an `IdOrArn`, so a rule set names a relay by its
                // `RelayId` or by its ARN — the two handles that value may carry.
                relay_action.relay == relay.relay_id || relay_action.relay == relay.relay_arn
            }
            _ => false,
        })
    })
}

/// The `RuleSetId` of every stored rule set holding a rule `names` holds for.
fn rule_sets_naming(
    store: &ComAmazonawsMailmanagerMailmanagersvcState,
    names: impl Fn(&Rule) -> bool,
) -> Vec<String> {
    store
        .rule_sets
        .values()
        .filter(|rule_set| rule_set.rules.iter().any(&names))
        .map(|rule_set| rule_set.rule_set_id.clone())
        .collect()
}

/// Whether one rule evaluates an address against `address_list`, in either of the two condition
/// lists a rule carries: `Conditions` and the "unless conditions" of `Unless` both name the
/// address lists they evaluate against, so either is a reference to the list.
fn rule_names_address_list(rule: &Rule, address_list: &AddressListRecord) -> bool {
    rule.conditions
        .as_deref()
        .unwrap_or_default()
        .iter()
        .chain(rule.unless.as_deref().unwrap_or_default())
        .any(|condition| match condition {
            RuleCondition::BooleanExpression(expression) => match &expression.evaluate {
                RuleBooleanToEvaluate::IsInAddressList(is_in) => {
                    names_address_list(&is_in.address_lists, address_list)
                }
                _ => false,
            },
            _ => false,
        })
}

/// Whether one traffic-policy condition evaluates an address against `address_list`.
fn policy_condition_names(condition: &PolicyCondition, address_list: &AddressListRecord) -> bool {
    match condition {
        PolicyCondition::BooleanExpression(expression) => match &expression.evaluate {
            IngressBooleanToEvaluate::IsInAddressList(is_in) => {
                names_address_list(&is_in.address_lists, address_list)
            }
            _ => false,
        },
        _ => false,
    }
}

/// Whether a condition's `AddressLists` member names `address_list`.
///
/// Its entries are `AddressListArn` values — the model declares that member as an
/// `@arnReference` — so a reference is matched on the ARN, exactly the handle the evaluation of
/// such a condition resolves a list by ([`traffic_policy_decision::address_in_any_list`]): a
/// value that names no list evaluates nothing and references nothing.
fn names_address_list(address_lists: &[String], address_list: &AddressListRecord) -> bool {
    address_lists
        .iter()
        .any(|arn| arn == &address_list.address_list_arn)
}

/// Whether `handle` names `archive`.
///
/// `ArchiveAction$TargetArchive` is a `NameOrArn`, so the value is one of the three handles
/// this service hands out for an archive: its `ArchiveId`, its ARN or its `ArchiveName`. The
/// one reading of that member, shared with the delivery path that resolves it to write a
/// message into the archive ([`rule_set_execution`]).
pub fn archive_handle_names(archive: &ArchiveRecord, handle: &str) -> bool {
    archive.archive_id == handle || archive.archive_arn == handle || archive.archive_name == handle
}

/// The archive `handle` names, whatever state it is in, or `None` for a value naming none; see
/// [`archive_handle_names`].
pub fn archive_named_by<'store>(
    store: &'store ComAmazonawsMailmanagerMailmanagersvcState,
    handle: &str,
) -> Option<&'store ArchiveRecord> {
    store.archives.get(handle).or_else(|| {
        store
            .archives
            .values()
            .find(|archive| archive_handle_names(archive, handle))
    })
}
