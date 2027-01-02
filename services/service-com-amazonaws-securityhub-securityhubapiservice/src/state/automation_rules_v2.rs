// SPDX-License-Identifier: CC0-1.0

//! The V2 automation rule: the resource `CreateAutomationRuleV2` creates, that
//! `GetAutomationRuleV2` and `ListAutomationRulesV2` report and that
//! `DeleteAutomationRuleV2` removes.
//!
//! A V2 rule belongs to the hub V2 subscription of the account and Region it was created
//! in ([`super::HubV2`]), so the record below is keyed on the same [`super::HubKey`] that
//! subscription is, plus the identifier this service minted for the rule. What it holds is
//! what a read of the rule reports: the identity, the priority, the status, the name, the
//! description, the filtering criteria, the actions and the two instants of the rule's own
//! clock.
//!
//! The V1 rule beside it ([`super::AutomationRule`]) is a DIFFERENT resource: it filters
//! the Security Hub CSPM finding shape through `AutomationRulesFindingFilters` and is
//! addressed by `BatchGetAutomationRules`, while a V2 rule filters the OCSF shape through
//! the `Criteria` union and is addressed by its own ARN — so neither record nor map is
//! shared between them.

use std::collections::HashMap;

use super::*;
use crate::ops::types::{
    AutomationRulesActionTypeObjectV2, AutomationRulesActionV2, AutomationRulesMetadataV2, Criteria,
};

/// The resource type a V2 automation rule's ARN carries
/// (`arn:aws:securityhub:<region>:<account>:automation-rulev2/<id>`).
///
/// The `v2` suffix is glued onto the resource type the way this service's other V2
/// resources spell theirs ([`super::HUB_V2_RESOURCE`] is `hubv2/default`, the spelling an
/// Amazon Web Services document in this checkout quotes for a Security Hub V2 resource
/// ARN), over the `automation-rule` type the V1 rule is addressed under
/// ([`super::new_automation_rule_arn`]).
pub const AUTOMATION_RULE_V2_RESOURCE_TYPE: &str = "automation-rulev2";

/// `RuleStatusV2$ENABLED` / `$DISABLED`: the two statuses a V2 rule may be in
/// (`smithy_query(query="shape", shape="RuleStatusV2")`).
pub const RULE_STATUS_V2_ENABLED: &str = "ENABLED";
pub const RULE_STATUS_V2_DISABLED: &str = "DISABLED";

/// The status a V2 rule is created with when the request names none.
///
/// `RuleStatus` is optional on `CreateAutomationRuleV2` and the V1 create documents the
/// same member as leaving the rule active ("the rule is active after it is created",
/// [`super::DEFAULT_RULE_STATUS`]), so a create that states no status produces the active
/// rule here too.
pub const DEFAULT_RULE_STATUS_V2: &str = RULE_STATUS_V2_ENABLED;

/// How many V2 automation rules one account holds in one Region.
///
/// Source: the "Automation rules — 100 per account per Region" quota of the AWS Security
/// Hub quotas page, the same published figure the V1 rule store is held to
/// ([`super::MAX_AUTOMATION_RULES_PER_HUB`]). The create that would exceed it is what the
/// modelled `ServiceQuotaExceededException` answers.
pub const MAX_AUTOMATION_RULES_V2_PER_HUB: usize = 100;

/// One V2 automation rule's identity in this store: the hub V2 subscription it belongs to
/// and the identifier this service minted for it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AutomationRuleV2Key {
    pub account_id: String,
    pub region: String,
    /// `RuleId`: the identifier this service minted, which the rule's ARN carries.
    pub rule_id: String,
}

/// The rule `CreateAutomationRuleV2` creates and `GetAutomationRuleV2` reports.
#[derive(Debug, Clone)]
pub struct AutomationRuleV2 {
    /// `RuleArn`: the ARN this rule answers to, [`automation_rule_v2_arn`] of its key.
    pub rule_arn: String,
    /// `RuleId`: the identifier inside that ARN.
    pub rule_id: String,
    /// `RuleName`: "The name of the V2 automation rule".
    pub rule_name: String,
    /// A `RuleStatusV2`: whether the rule is active.
    pub rule_status: String,
    /// `RuleOrder`: "The value for the rule priority", a `RuleOrderValueV2`.
    pub rule_order: f32,
    /// `Description`: "A description of the V2 automation rule".
    pub description: String,
    /// `Criteria`: "The filtering type and configuration of the automation rule".
    pub criteria: Criteria,
    /// `Actions`: "A list of actions to be performed when the rule criteria is met".
    pub actions: Vec<AutomationRulesActionV2>,
    /// `CreatedAt`: when the rule was created. Stable for the rule's lifetime.
    pub created_at: ::aws_smithy_types::DateTime,
    /// `UpdatedAt`: "The timestamp for the most recent modification to the automation
    /// rule" — the instant it was created until an update moves it.
    pub updated_at: ::aws_smithy_types::DateTime,
    /// The tags `CreateAutomationRuleV2`'s `Tags` carried.
    pub tags: HashMap<String, String>,
    /// The store's write sequence at the instant the rule was created, so a listing
    /// reports the rules of one account and Region in the order they were created.
    pub created_seq: u64,
}

/// `arn:aws:securityhub:<region>:<account>:automation-rulev2/<id>` for a rule of `key`.
pub fn automation_rule_v2_arn(key: &AutomationRuleV2Key) -> String {
    // `emulator_arn` stamps the canonical emulator account id; the key's account is that
    // same id, so the two cannot drift.
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        &key.region,
        &format!("{AUTOMATION_RULE_V2_RESOURCE_TYPE}/{}", key.rule_id),
    )
}

/// A fresh V2 rule identifier, in the 8-4-4-4-12 hex grouping every identifier this
/// service mints carries ([`mint_resource_id`]): SHA-256 over the hub, the store's
/// monotonic write sequence and the clock, so two creates cannot mint the same id even in
/// one instant and no part of it is derived from caller input.
pub fn new_automation_rule_v2_id(
    account_id: &str,
    region: &str,
    write_seq: u64,
    now_nanos: i128,
) -> String {
    mint_resource_id(
        &[account_id.as_bytes(), region.as_bytes()],
        write_seq,
        now_nanos,
    )
}

/// The message a V2 rule operation refuses an identifier that names no rule of the
/// caller's account and Region with, beside the modelled `ResourceNotFoundException`.
///
/// RECORDED behaviour, not a modelled sentence: the behavioral corpus
/// `simparity-behavioral-aws-v1` records Security Hub answering this refusal with exactly
/// this body and nothing else — no part of the request appears in it — which is what the
/// replayed check `cloudformation__securityhub.deploy-securityhub-hubv2-aggregatorv2-\
/// rulev2-round-trip` reads back for a rule the account no longer holds.
pub const AUTOMATION_RULE_V2_NOT_FOUND_MESSAGE: &str = "ResourceNotFound";

/// The message `CreateAutomationRuleV2` refuses a rule past the published quota with: the
/// account and Region that are full, and the quota they are held to
/// ([`MAX_AUTOMATION_RULES_V2_PER_HUB`]).
pub fn automation_rule_v2_quota_message(account_id: &str, region: &str) -> String {
    format!(
        "Account {account_id} has reached the quota of {MAX_AUTOMATION_RULES_V2_PER_HUB} \
         automation rules in Region {region}"
    )
}

/// The rule of `key`'s account and Region that `identifier` addresses, or `None` when the
/// hub holds no such rule.
///
/// `Identifier` is documented as "The ARN of the V2 automation rule", and the id inside
/// that ARN is the other handle this service hands a client back (`RuleId`), so a rule is
/// found by either — an identifier that is neither names no rule.
pub fn automation_rule_v2_key_for(
    store: &ComAmazonawsSecurityhubSecurityhubapiserviceState,
    hub: &HubKey,
    identifier: &str,
) -> Option<AutomationRuleV2Key> {
    let by_id = AutomationRuleV2Key {
        account_id: hub.0.clone(),
        region: hub.1.clone(),
        rule_id: identifier.to_string(),
    };
    if store.automation_rules_v2.contains_key(&by_id) {
        return Some(by_id);
    }
    store
        .automation_rules_v2
        .iter()
        .find(|(key, rule)| {
            key.account_id == hub.0 && key.region == hub.1 && rule.rule_arn == identifier
        })
        .map(|(key, _)| key.clone())
}

/// The input member the V2 automation-rule operations carry the rule's handle in, as their
/// own model names it: `Identifier`, the `@httpLabel` of `GetAutomationRuleV2`,
/// `UpdateAutomationRuleV2` and `DeleteAutomationRuleV2` (`smithy_query(query="operation",
/// operation="GetAutomationRuleV2")`).
pub const AUTOMATION_RULE_V2_IDENTIFIER_MEMBER: &str = "Identifier";

/// The message an operation refuses a handle that is not of the form the service hands a
/// client back with, beside the modelled `ValidationException`.
///
/// FIXED TEXT plus the name of the input member the value arrived in, which is the model's
/// own: nothing of the request's value and nothing of this service's state appears in it, so
/// one malformed handle reads exactly as the next.
pub fn invalid_format_message(member: &str) -> String {
    format!("Invalid format in {member}")
}

/// Whether `identifier` has the FORM of a handle this service hands a client back for a V2
/// automation rule.
///
/// `Identifier` is documented as "The ARN of the V2 automation rule", and the id inside that
/// ARN is the other handle a client is handed (`RuleId`), so a well-formed value is one of
/// those two: an ARN of this service's own namespace naming its
/// [`AUTOMATION_RULE_V2_RESOURCE_TYPE`] with a non-blank id, or that id on its own
/// ([`is_minted_resource_id`]). A value of any other form is a malformed handle — it names
/// no rule of any account — so it is refused on the INPUT, before the account's
/// subscription or the hub's rules are read at all.
#[must_use]
pub fn well_formed_automation_rule_v2_identifier(identifier: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse_of(identifier, ARN_NAMESPACE) else {
        return is_minted_resource_id(identifier);
    };
    arn.resource_type() == AUTOMATION_RULE_V2_RESOURCE_TYPE
        && ::service_common::arn::resource_id_of_type(identifier, AUTOMATION_RULE_V2_RESOURCE_TYPE)
            .is_some_and(|rule_id| {
                !rule_id.is_empty() && !rule_id.contains(char::is_whitespace)
            })
}

/// The rules one account holds in one Region, oldest first.
///
/// The order is the store's own write sequence, so one listing never reports the rules in
/// a different order than the next and a rule created later is never reported before one
/// created earlier.
pub fn automation_rules_v2_of<'a>(
    store: &'a ComAmazonawsSecurityhubSecurityhubapiserviceState,
    hub: &HubKey,
) -> Vec<&'a AutomationRuleV2> {
    let mut rules: Vec<&AutomationRuleV2> = store
        .automation_rules_v2
        .iter()
        .filter(|(key, _)| key.account_id == hub.0 && key.region == hub.1)
        .map(|(_, rule)| rule)
        .collect();
    rules.sort_by_key(|rule| rule.created_seq);
    rules
}

/// The one projection `ListAutomationRulesV2` reports a stored rule with.
///
/// The listing reports `AutomationRulesMetadataV2`, which carries the rule's metadata and
/// the TYPE of each of its actions rather than the actions themselves ("The list of action
/// to be performed when the rule criteria is met", an `AutomationRulesActionTypeListV2`),
/// so the configuration of an action is read through `GetAutomationRuleV2` instead.
pub fn automation_rule_v2_metadata(rule: &AutomationRuleV2) -> AutomationRulesMetadataV2 {
    AutomationRulesMetadataV2 {
        rule_arn: Some(rule.rule_arn.clone()),
        rule_id: Some(rule.rule_id.clone()),
        rule_order: Some(rule.rule_order),
        rule_name: Some(rule.rule_name.clone()),
        rule_status: Some(rule.rule_status.clone()),
        description: Some(rule.description.clone()),
        actions: Some(
            rule.actions
                .iter()
                .map(|action| AutomationRulesActionTypeObjectV2 {
                    r#type: Some(action.r#type.clone()),
                })
                .collect(),
        ),
        created_at: Some(rule.created_at),
        updated_at: Some(rule.updated_at),
    }
}

/// One action type of a V2 automation rule, with the configuration member it names and the
/// reading of whether an action carries it.
///
/// The accessor travels WITH the name, so a type cannot be admitted carrying no
/// configuration because a second list was not updated beside this one.
pub struct ActionV2Configuration {
    /// The `AutomationRulesActionTypeV2` value the action states.
    pub action_type: &'static str,
    /// The member of `AutomationRulesActionV2` that type's configuration travels in.
    pub configuration: &'static str,
    /// Whether one action carries that member.
    carried: fn(&AutomationRulesActionV2) -> bool,
}

/// The configuration member each `AutomationRulesActionTypeV2` names, in the order the enum
/// declares its values (`smithy_query(query="shape",
/// shape="AutomationRulesActionTypeV2,AutomationRulesActionV2")`): an action of one of those
/// types IS the configuration that type names, and the action structure carries one member
/// per type.
///
/// `every_published_action_type_names_a_configuration_of_the_action_shape` holds the list to
/// the model.
pub const ACTION_V2_CONFIGURATION: &[ActionV2Configuration] = &[
    ActionV2Configuration {
        action_type: "FINDING_FIELDS_UPDATE",
        configuration: "FindingFieldsUpdate",
        carried: |action| action.finding_fields_update.is_some(),
    },
    ActionV2Configuration {
        action_type: "EXTERNAL_INTEGRATION",
        configuration: "ExternalIntegrationConfiguration",
        carried: |action| action.external_integration_configuration.is_some(),
    },
    ActionV2Configuration {
        action_type: "RESOURCE_FIELDS_UPDATE",
        configuration: "ResourceFieldsUpdate",
        carried: |action| action.resource_fields_update.is_some(),
    },
];

/// Why a V2 automation rule's actions cannot be stored, or `None` when every one of them
/// carries the configuration its own `Type` names.
///
/// The model declares every configuration member optional and names none of them per type,
/// so which one an action must carry is a fact about the TYPE it states
/// ([`ACTION_V2_CONFIGURATION`]) and is checked here, once, rather than inside the operation
/// that reads one action list today. A type the enum does not declare carries no requirement
/// here: such a value is refused where every other value outside a modelled value set is
/// (`crate::service::validation`).
pub fn action_v2_configuration_violation(actions: &[AutomationRulesActionV2]) -> Option<String> {
    for action in actions {
        let Some(stated) = ACTION_V2_CONFIGURATION
            .iter()
            .find(|published| published.action_type == action.r#type)
        else {
            continue;
        };
        if (stated.carried)(action) {
            continue;
        }
        return Some(format!(
            "{} configuration is required for {} action type",
            stated.configuration, stated.action_type
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model that generated this crate, beside it.
    const MODEL_PATH: &str = "smithy-model/com-amazonaws-securityhub-securityhubapiservice.json";

    /// RULE behind [`ACTION_V2_CONFIGURATION`]: every action type the model publishes names
    /// a configuration member the action shape declares — and the list states exactly those
    /// types.
    ///
    /// Read off the MODEL rather than from a second list written here, so a type added to
    /// the enum, or a configuration member renamed, fails here instead of being admitted
    /// with no configuration at all.
    #[test]
    fn every_published_action_type_names_a_configuration_of_the_action_shape() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = &model["shapes"];
        let mut published: Vec<&str> = shapes
            ["com.amazonaws.securityhub#AutomationRulesActionTypeV2"]["members"]
            .as_object()
            .expect("an enum of this model declares its values as members")
            .values()
            .filter_map(|value| value["traits"]["smithy.api#enumValue"].as_str())
            .collect();
        published.sort_unstable();
        let mut recorded: Vec<&str> = ACTION_V2_CONFIGURATION
            .iter()
            .map(|published| published.action_type)
            .collect();
        recorded.sort_unstable();
        assert_eq!(
            recorded, published,
            "case AutomationRulesActionTypeV2: expected the values the model publishes, got \
             the recorded ones"
        );

        let declared = shapes["com.amazonaws.securityhub#AutomationRulesActionV2"]["members"]
            .as_object()
            .expect("the action shape declares members");
        for stated in ACTION_V2_CONFIGURATION {
            assert!(
                declared.contains_key(stated.configuration),
                "case {}: expected {} among the action's members {:?}",
                stated.action_type,
                stated.configuration,
                declared.keys().collect::<Vec<_>>()
            );
        }
    }

    /// RULE: an action carrying the configuration its own type names is stored; one carrying
    /// none, or the configuration of another type, is refused naming both.
    ///
    /// Every published type is a row, crossed with the configuration of the type after it in
    /// the list, so no row is about one type alone.
    #[test]
    fn an_action_carries_the_configuration_its_type_names() {
        for (index, stated) in ACTION_V2_CONFIGURATION.iter().enumerate() {
            let another = &ACTION_V2_CONFIGURATION[(index + 1) % ACTION_V2_CONFIGURATION.len()];
            let expected = format!(
                "{} configuration is required for {} action type",
                stated.configuration, stated.action_type
            );

            let carried = AutomationRulesActionV2 {
                r#type: stated.action_type.to_string(),
                ..with_the_configuration_of(stated)
            };
            assert_eq!(
                action_v2_configuration_violation(&[carried]),
                None,
                "case {}: an action carrying {} is stored",
                stated.action_type,
                stated.configuration
            );

            let absent = AutomationRulesActionV2 {
                r#type: stated.action_type.to_string(),
                ..AutomationRulesActionV2::default()
            };
            assert_eq!(
                action_v2_configuration_violation(&[absent]).as_deref(),
                Some(expected.as_str()),
                "case {}: an action carrying no configuration is refused",
                stated.action_type
            );

            let other = AutomationRulesActionV2 {
                r#type: stated.action_type.to_string(),
                ..with_the_configuration_of(another)
            };
            assert_eq!(
                action_v2_configuration_violation(&[other]).as_deref(),
                Some(expected.as_str()),
                "case {}: an action carrying {} instead is refused for the one its type \
                 names",
                stated.action_type,
                another.configuration
            );
        }
    }

    /// An action carrying `stated`'s configuration member and nothing else, whichever member
    /// that is.
    fn with_the_configuration_of(stated: &ActionV2Configuration) -> AutomationRulesActionV2 {
        let mut action = AutomationRulesActionV2::default();
        match stated.configuration {
            "FindingFieldsUpdate" => action.finding_fields_update = Some(Default::default()),
            "ExternalIntegrationConfiguration" => {
                action.external_integration_configuration = Some(Default::default());
            }
            "ResourceFieldsUpdate" => action.resource_fields_update = Some(Default::default()),
            other => panic!("the list states a configuration this helper cannot set: {other}"),
        }
        action
    }
}
