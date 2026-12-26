// SPDX-License-Identifier: CC0-1.0

//! What a firewall's endpoint decides about one PACKET routed through it: the inspection a
//! firewall performs, over the policy attached to it and the rule groups that policy
//! references.
//!
//! # The rule this module implements
//!
//! A firewall is interposed by routing: "in each configured subnet, Network Firewall
//! instantiates a firewall endpoint to handle network traffic" and "you use this to identify
//! the firewall endpoint in the VPC route tables, when you redirect traffic to it"
//! (`Attachment$EndpointId`). A packet that follows such a route crosses the endpoint, and
//! what happens to it there is what the firewall's own configuration says, in the two stages
//! the model states:
//!
//! * the STATELESS stage decides first. A packet is compared against the stateless rule
//!   groups the policy references, "starting with the lowest priority setting"
//!   (`StatelessRuleGroupReference$Priority`) and, inside one group, with the rules in their
//!   own priority order ("Network Firewall evaluates the rules in a rule group starting with
//!   the lowest priority setting", `StatelessRule$Priority`). The first rule whose
//!   `MatchAttributes` the packet satisfies decides it with that rule's standard action, and a
//!   packet matching no rule takes "the actions to take on a packet if it doesn't match any of
//!   the stateless rules in the policy" (`FirewallPolicy$StatelessDefaultActions`). The three
//!   standard actions are the modelled ones: `aws:pass` "permits it to go to its intended
//!   destination", `aws:drop` "blocks it from going to its intended destination", and
//!   `aws:forward_to_sfe` "forwards it to the stateful rule engine for inspection"
//!   (`RuleDefinition$Actions`);
//! * the STATEFUL stage decides a packet the stateless stage forwarded. The stateful rules of
//!   the referenced rule groups are compared against the flow — its five-tuple
//!   ([`Header`]-matching below) and the criteria a rule states over the flow's own
//!   APPLICATION layer ([`super::application_criteria`]: a protocol keyword naming an
//!   application protocol, the `content` its options state over a buffer of the request, and
//!   the targets of a domain list rule group) — and a matched rule's action decides it: "PASS — permits the
//!   packets to go to the intended destination", "DROP — blocks the packets from going to the
//!   intended destination", "ALERT — sends an alert log message", "REJECT — drops traffic that
//!   matches the conditions of the stateful rule" (`StatefulRule$Action`). So `PASS` and
//!   `ALERT` leave the packet on its way and `DROP` and `REJECT` stop it. WHICH matched rule
//!   decides follows from the rule order the policy is evaluated under
//!   ([`super::effective_rule_order`]): under `STRICT_ORDER` the rule groups are taken in
//!   their priority order and the first matching rule decides, and under
//!   `DEFAULT_ACTION_ORDER` the action decides — pass before drop, drop before reject, reject
//!   before alert — which is Suricata's own action order. A packet no stateful rule matches
//!   takes the policy's `StatefulDefaultActions`, which is "only valid when using the strict
//!   rule order": one of its `aws:drop_*` values stops the packet, an `aws:alert_*` value
//!   leaves it on its way, and a policy stating none lets it through.
//!
//! A packet the two stages leave on its way reaches its destination; one they stop never
//! arrives, so the sender sees nothing come back from it.
//!
//! # What asks, and what this answers over
//!
//! The component that CARRIES the packet is not this service: the addresses are Amazon EC2's,
//! and the route table that names the endpoint is EC2's resource. It reads the decision out of
//! the shared register of firewall-endpoint decisions
//! ([`::service_common::firewall_endpoint_packets`]), which this service records itself in when
//! it is mounted ([`register_as_the_endpoint_packet_filter`]). So nothing of the rules is
//! copied anywhere: a verdict is computed, at the instant the packet is offered, off the very
//! stores `CreateFirewall`, `AssociateFirewallPolicy`, `UpdateFirewallPolicy` and
//! `UpdateRuleGroup` write.
//!
//! A component that REPORTS the crossing rather than only performing it — a path analysis naming
//! the firewall as a hop — reads the same one answer: beside the verdict it carries the firewall
//! the endpoint belongs to, the rule of the deciding stage that produced that verdict, and the
//! rule groups whose criteria the offered packet carries nothing for, so what is reported and
//! what the packet actually met are one decision.
//!
//! The endpoint has to be one this service holds and one that is FILTERING: the firewall it
//! belongs to is `READY` and that attachment's own endpoint is `READY`
//! ([`super::FIREWALL_READY`], [`super::ATTACHMENT_READY`]) — an endpoint still provisioning
//! has no inspection to perform yet, and an id no firewall of this account carries is not this
//! service's to decide, which is what `None` says.
//!
//! Nothing here holds this service's store while it decides: the policy and the rule groups
//! the verdict needs are read into a view under the guard and the guard is released before the
//! packet is compared against them, so no caller of the register waits on an inspection.

use ::std::net::IpAddr;
use ::std::sync::Arc;

use ::service_common::firewall_endpoint_packets::{
    EndpointInspection, EndpointPacketFilter, EndpointPacketFilters, InspectedPacket,
    InspectedPortRange, InspectedRuleAction, InspectedRuleDirection, InspectedRuleGroup,
    InspectedRuleGroupKind, InspectedStatefulRule, InspectedStatelessRule, PacketVerdict,
};
use ::suricatax_rule_parser::scanner::{RuleScanEvent, RuleScanner};

use crate::ops::types::{
    Header, MatchAttributes, RuleGroup, RuleOption, StatefulRule, StatelessRule,
};

use super::application_criteria::{application_protocol_match, domain_list_action, ContentCriteria};
use super::{
    effective_rule_order, service_state, ComAmazonawsNetworkfirewallNetworkfirewall20201112State,
    ATTACHMENT_READY, FIREWALL_READY, RULE_GROUP_STATEFUL, RULE_GROUP_STATELESS, STRICT_RULE_ORDER,
};

/// The stateless standard action that permits a packet
/// (`RuleDefinition$Actions`/`FirewallPolicy$StatelessDefaultActions`).
const STATELESS_PASS: &str = "aws:pass";

/// The stateless standard action that blocks it.
const STATELESS_DROP: &str = "aws:drop";

/// The stateless standard action that hands it to the stateful rule engine.
const STATELESS_FORWARD: &str = "aws:forward_to_sfe";

/// The `StatefulAction` values, as `StatefulRule$Action` spells them
/// (`smithy_query(query="shape",shape="StatefulAction")`).
///
/// `pub(crate)` because a DOMAIN LIST rule group states the same actions as the behaviour its
/// `GeneratedRulesType` names, which is read beside the rest of a rule's application-layer
/// criteria ([`super::application_criteria`]).
pub(crate) const STATEFUL_PASS: &str = "PASS";
pub(crate) const STATEFUL_DROP: &str = "DROP";
pub(crate) const STATEFUL_ALERT: &str = "ALERT";
pub(crate) const STATEFUL_REJECT: &str = "REJECT";

/// The spelling a header criterion uses for "match with any": "to match with any address,
/// specify `ANY`" (`Header$Source`), and the same for a port (`Header$SourcePort`).
const HEADER_ANY: &str = "ANY";

/// The `StatefulRuleProtocol` value that matches every protocol: "to specify all, you can use
/// `IP`, because all traffic on Amazon Web Services and on the internet is IP"
/// (`Header$Protocol`).
const HEADER_EVERY_PROTOCOL: &str = "IP";

/// The `StatefulRuleDirection` value that matches a flow in either orientation: "if set to
/// `ANY`, the inspection matches bidirectional traffic" (`Header$Direction`); `FORWARD`
/// "only matches traffic going from the source to the destination".
const DIRECTION_ANY: &str = "ANY";

/// The prefix of the `StatefulDefaultActions` values that STOP a packet no stateful rule
/// matched, against the `aws:alert_*` values that only log one
/// ([`super::STATEFUL_DEFAULT_ACTIONS`]).
const STATEFUL_DEFAULT_DROP_PREFIX: &str = "aws:drop";

/// The IANA protocol numbers a stateless rule's `Protocols` names a protocol by ("the
/// protocols to inspect for, specified using the assigned internet protocol number (IANA) for
/// each protocol", `MatchAttributes$Protocols`), for the keywords a carried packet states.
const PROTOCOL_NUMBERS: [(&str, i32); 3] = [("icmp", 1), ("tcp", 6), ("udp", 17)];

/// This service, as the component carrying a packet between two addresses reaches it.
///
/// Holds the store handle and nothing else, so what it answers is always the firewalls,
/// policies and rule groups this service holds NOW.
#[derive(Clone)]
pub struct StoredFirewalls(
    ::engine::ServiceState<ComAmazonawsNetworkfirewallNetworkfirewall20201112State>,
);

/// Written by hand rather than derived: the store handle carries no `Debug`, and what is
/// diagnosable about this filter is how many firewalls it decides for — never a caller's
/// addresses or rules in a log line.
impl ::std::fmt::Debug for StoredFirewalls {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("StoredFirewalls")
            .field("firewalls", &self.0.lock().firewalls.len())
            .finish()
    }
}

impl StoredFirewalls {
    /// This service's store in the shared engine, or `None` for an engine that vends none.
    #[must_use]
    pub fn of<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        service_state(engine).map(Self)
    }

    /// The inspection the endpoint `endpoint_id` performs, read off the store under its own
    /// guard — `None` for an id no FILTERING firewall endpoint of this account carries.
    #[must_use]
    pub fn inspection_at(&self, endpoint_id: &str) -> Option<Inspection> {
        let store = self.0.lock();
        let firewall = store.firewalls.values().find(|firewall| {
            firewall.status == FIREWALL_READY
                && firewall.sync_states.values().any(|sync_state| {
                    sync_state.endpoint_id == endpoint_id
                        && sync_state.attachment_status == ATTACHMENT_READY
                })
        })?;
        let policy_name = store
            .firewall_policy_arn_index
            .get(&firewall.firewall_policy_arn)?;
        let policy = store.firewall_policies.get(policy_name)?.policy.clone();
        // The rule groups the policy references, each read out of the store by its own ARN and
        // carried into the view with the priority the reference gives it. A reference this
        // store holds no rule group for carries nothing: a rule group that is not there states
        // no criteria.
        let mut stateless_groups: Vec<ReferencedRuleGroup> = policy
            .stateless_rule_group_references
            .iter()
            .flatten()
            .filter_map(|reference| {
                let group = referenced_group(&store, &reference.resource_arn, RULE_GROUP_STATELESS)?;
                Some(ReferencedRuleGroup {
                    priority: reference.priority,
                    rule_group_arn: reference.resource_arn.clone(),
                    rule_group: group,
                })
            })
            .collect();
        stateless_groups.sort_by_key(|group| group.priority);
        let mut stateful_groups: Vec<ReferencedRuleGroup> = policy
            .stateful_rule_group_references
            .iter()
            .flatten()
            .filter_map(|reference| {
                let group = referenced_group(&store, &reference.resource_arn, RULE_GROUP_STATEFUL)?;
                Some(ReferencedRuleGroup {
                    priority: reference.priority.unwrap_or_default(),
                    rule_group_arn: reference.resource_arn.clone(),
                    rule_group: group,
                })
            })
            .collect();
        stateful_groups.sort_by_key(|group| group.priority);
        Some(Inspection {
            firewall_id: firewall.firewall_name.clone(),
            firewall_arn: firewall.firewall_arn.clone(),
            strict_rule_order: effective_rule_order(&policy) == STRICT_RULE_ORDER,
            stateless_default_actions: policy.stateless_default_actions.clone(),
            stateful_default_actions: policy.stateful_default_actions.clone().unwrap_or_default(),
            stateless_groups,
            stateful_groups,
        })
    }
}

/// The rule group `resource_arn` names, where this store holds one of `rule_group_type`.
fn referenced_group(
    store: &ComAmazonawsNetworkfirewallNetworkfirewall20201112State,
    resource_arn: &str,
    rule_group_type: &str,
) -> Option<RuleGroup> {
    let key = store.rule_group_arn_index.get(resource_arn)?;
    let record = store.rule_groups.get(key)?;
    (record.rule_group_type == rule_group_type).then(|| record.rule_group.clone())
}

impl EndpointPacketFilter for StoredFirewalls {
    fn inspect(&self, endpoint_id: &str, packet: &InspectedPacket) -> Option<EndpointInspection> {
        // The view is taken under the guard and the guard is released with it, so the packet is
        // compared against the rules with no store of this service held (see the module docs).
        let inspection = self.inspection_at(endpoint_id)?;
        Some(inspection.inspected(packet))
    }
}

/// ONE rule group a policy references, as the inspection reads it: the priority the reference
/// gives it, the ARN it is referenced by — which is what a report of the inspection names the
/// group by — and the group itself.
#[derive(Debug, Clone)]
pub struct ReferencedRuleGroup {
    /// `StatelessRuleGroupReference$Priority` / `StatefulRuleGroupReference$Priority`.
    pub priority: i32,
    /// The ARN the reference names the group by.
    pub rule_group_arn: String,
    /// The group as this service holds it.
    pub rule_group: RuleGroup,
}

impl ReferencedRuleGroup {
    /// What KIND of rules this group states, as a report of the inspection tells them apart:
    /// a group whose `RulesSource` is a `RulesSourceList` states DOMAINS
    /// (`RulesSourceList$Targets`, "the domains that you want to inspect for in your traffic
    /// flows"), and every other form states rules over the flow itself.
    fn kind(&self) -> InspectedRuleGroupKind {
        if self.rule_group.rules_source.rules_source_list.is_some() {
            InspectedRuleGroupKind::DomainList
        } else {
            InspectedRuleGroupKind::Rules
        }
    }

    /// This group as a report of the inspection names it.
    fn named(&self) -> InspectedRuleGroup {
        InspectedRuleGroup {
            rule_group_arn: self.rule_group_arn.clone(),
            kind: self.kind(),
        }
    }

    /// Whether `packet` carries NOTHING this group's criteria are stated over, so what the
    /// group would decide about the flow it belongs to cannot be determined at all.
    ///
    /// A domain list states its criteria over the domain a flow names, which lives in the
    /// flow's application layer: a component that offers no request of the flow
    /// ([`InspectedPacket::http`]) offers nothing for such a list to be held to, so the group is
    /// not evaluated rather than evaluated to "no match". Every other form states its criteria
    /// over the five-tuple, which every offered packet carries.
    fn states_criteria_the_packet_carries_nothing_for(&self, packet: &InspectedPacket) -> bool {
        self.kind() == InspectedRuleGroupKind::DomainList && packet.http.is_none()
    }
}

/// Record this service as what decides the packets crossing this engine's firewall endpoints,
/// which the service does when it is mounted on it
/// ([`crate::service::EmulatedService::new`]).
///
/// A component of ANOTHER crate that carries a packet between two addresses of the account then
/// reads the verdict out of that register
/// ([`::service_common::firewall_endpoint_packets`]) instead of holding a copy of the rules —
/// the firewalls, policies and rule groups are this service's records.
pub fn register_as_the_endpoint_packet_filter<Eng: Send + Sync + 'static>(engine: &Eng) {
    if let (Some(filters), Some(firewalls)) = (
        EndpointPacketFilters::of(engine),
        StoredFirewalls::of(engine),
    ) {
        filters.registering(Arc::new(firewalls));
    }
}

/// The inspection ONE firewall endpoint performs: everything the two stages are stated over,
/// read out of the store once.
#[derive(Debug, Clone)]
pub struct Inspection {
    /// The firewall the endpoint belongs to, as a client names it: its `FirewallName`, which is
    /// the identifier every operation of this service resolves a firewall by.
    pub firewall_id: String,
    /// That firewall's `FirewallArn`.
    pub firewall_arn: String,
    /// Whether the policy is evaluated under `STRICT_ORDER` ([`super::effective_rule_order`]).
    pub strict_rule_order: bool,
    /// `FirewallPolicy$StatelessDefaultActions`.
    pub stateless_default_actions: Vec<String>,
    /// `FirewallPolicy$StatefulDefaultActions`.
    pub stateful_default_actions: Vec<String>,
    /// The stateless rule groups the policy references, in their reference priority order.
    pub stateless_groups: Vec<ReferencedRuleGroup>,
    /// The stateful rule groups the policy references, in their reference priority order.
    pub stateful_groups: Vec<ReferencedRuleGroup>,
}

/// What the stateful stage found: the verdict, the rule that produced it, and the groups the
/// stage could not evaluate before reaching that rule.
struct StatefulFinding {
    /// What the stage decided.
    verdict: PacketVerdict,
    /// The rule that decided, and `None` where the policy's default actions did.
    rule: Option<InspectedStatefulRule>,
    /// The groups whose criteria the packet carries nothing for
    /// ([`ReferencedRuleGroup::states_criteria_the_packet_carries_nothing_for`]), in the order
    /// the stage reached them.
    unevaluated: Vec<InspectedRuleGroup>,
}

impl Inspection {
    /// What this endpoint does with `packet`: the two stages, in the order a firewall reaches
    /// them (see the module docs).
    ///
    /// The verdict half of [`Self::inspected`], for a caller that only has to move the packet.
    #[must_use]
    pub fn verdict(&self, packet: &InspectedPacket) -> PacketVerdict {
        self.inspected(packet).verdict
    }

    /// What this endpoint FINDS in `packet`: the verdict the two stages reach, the rule that
    /// produced it, and the rule groups the inspection could not evaluate against this packet at
    /// all — everything a component that REPORTS the crossing puts in a client's hands.
    ///
    /// One pass, so the verdict a mover acts on and the rule a reporter names are the one
    /// firewall's single decision.
    #[must_use]
    pub fn inspected(&self, packet: &InspectedPacket) -> EndpointInspection {
        let stateless = self.stateless_match(packet);
        let actions = match stateless {
            Some((_, rule)) => rule.rule_definition.actions.as_slice(),
            None => self.stateless_default_actions.as_slice(),
        };
        if let Some(verdict) = stateless_action_verdict(actions) {
            return EndpointInspection {
                firewall_id: self.firewall_id.clone(),
                firewall_arn: self.firewall_arn.clone(),
                verdict,
                // The STAGE that decided is what is reported: the rule the packet matched where
                // one did, and otherwise the stage's own default actions — which carry no rule
                // group, no criteria and no priority, only the action that decided
                // ([`InspectedStatelessRule`]).
                stateless_rule: Some(match stateless {
                    Some((group, rule)) => inspected_stateless_rule(group, rule),
                    None => InspectedStatelessRule {
                        rule_action: stateless_rule_action(actions),
                        ..InspectedStatelessRule::default()
                    },
                }),
                stateful_rule: None,
                unevaluated_rule_groups: Vec::new(),
            };
        }
        let finding = self.stateful_finding(packet);
        EndpointInspection {
            firewall_id: self.firewall_id.clone(),
            firewall_arn: self.firewall_arn.clone(),
            verdict: finding.verdict,
            stateless_rule: None,
            stateful_rule: finding.rule,
            unevaluated_rule_groups: finding.unevaluated,
        }
    }

    /// The first stateless rule `packet` matches, with the group it is in — the groups in their
    /// reference priority order and, inside one group, the rules in their own priority order
    /// ("Network Firewall evaluates the rules in a rule group starting with the lowest priority
    /// setting", `StatelessRule$Priority`).
    fn stateless_match(
        &self,
        packet: &InspectedPacket,
    ) -> Option<(&ReferencedRuleGroup, &StatelessRule)> {
        self.stateless_groups.iter().find_map(|group| {
            let rules = group
                .rule_group
                .rules_source
                .stateless_rules_and_custom_actions
                .as_ref()?;
            let mut ordered: Vec<_> = rules.stateless_rules.iter().collect();
            ordered.sort_by_key(|rule| rule.priority);
            ordered
                .into_iter()
                .find(|rule| match_attributes_match(&rule.rule_definition.match_attributes, packet))
                .map(|rule| (group, rule))
        })
    }

    /// What the STATEFUL stage finds in a packet the stateless stage forwarded.
    fn stateful_finding(&self, packet: &InspectedPacket) -> StatefulFinding {
        let mut matched: Vec<(String, InspectedStatefulRule)> = Vec::new();
        let mut unevaluated: Vec<InspectedRuleGroup> = Vec::new();
        for group in &self.stateful_groups {
            // A group this packet carries nothing for is not evaluated at all, and is REPORTED
            // as such: under the strict rule order the groups are reached in priority order, so
            // the ones collected before the deciding rule are exactly the higher-priority
            // groups whose verdict is unknown.
            if group.states_criteria_the_packet_carries_nothing_for(packet) {
                unevaluated.push(group.named());
                continue;
            }
            for (action, rule) in matching_stateful_rules(group, packet) {
                if self.strict_rule_order {
                    // The groups are in priority order and a group's rules in the order they
                    // were given, so the FIRST matching rule is the one that decides.
                    return StatefulFinding {
                        verdict: stateful_action_verdict(&action),
                        rule: Some(rule),
                        unevaluated,
                    };
                }
                matched.push((action, rule));
            }
        }
        // Under the default rule order it is the ACTION that decides between the rules that
        // matched, in Suricata's own order: pass, then drop, then reject, then alert.
        for action in [STATEFUL_PASS, STATEFUL_DROP, STATEFUL_REJECT, STATEFUL_ALERT] {
            if let Some((carried, rule)) = matched
                .iter()
                .find(|(carried, _)| carried == action)
            {
                return StatefulFinding {
                    verdict: stateful_action_verdict(carried),
                    rule: Some(rule.clone()),
                    unevaluated,
                };
            }
        }
        // No stateful rule matched, so the policy's own stateful default actions decide — and
        // there is no rule to report.
        let stopped = self
            .stateful_default_actions
            .iter()
            .any(|action| action.starts_with(STATEFUL_DEFAULT_DROP_PREFIX));
        StatefulFinding {
            verdict: if stopped {
                PacketVerdict::Drop
            } else {
                PacketVerdict::Pass
            },
            rule: None,
            unevaluated,
        }
    }
}

/// The stateless rule `rule` of `group`, as a report of the inspection names it.
///
/// Every criterion is the one the rule's own `MatchAttributes` state, and a criterion the rule
/// leaves out matches anything — "if not specified, this matches with any source address"
/// (`MatchAttributes$Sources`) — so it constrains nothing and is reported as no entry at all.
fn inspected_stateless_rule(
    group: &ReferencedRuleGroup,
    rule: &StatelessRule,
) -> InspectedStatelessRule {
    let attributes = &rule.rule_definition.match_attributes;
    InspectedStatelessRule {
        rule_group_arn: Some(group.rule_group_arn.clone()),
        sources: stated_address_definitions(attributes.sources.as_deref()),
        destinations: stated_address_definitions(attributes.destinations.as_deref()),
        source_ports: stated_match_port_ranges(attributes.source_ports.as_deref()),
        destination_ports: stated_match_port_ranges(attributes.destination_ports.as_deref()),
        protocols: attributes.protocols.clone().unwrap_or_default(),
        rule_action: stateless_rule_action(&rule.rule_definition.actions),
        priority: Some(rule.priority),
    }
}

/// The addresses a stateless rule's `Sources`/`Destinations` state, in the CIDR notation each
/// `Address$AddressDefinition` carries.
fn stated_address_definitions(addresses: Option<&[crate::ops::types::Address]>) -> Vec<String> {
    addresses
        .unwrap_or_default()
        .iter()
        .map(|address| address.address_definition.trim().to_string())
        .collect()
}

/// The port ranges a stateless rule's `SourcePorts`/`DestinationPorts` state, as a report names
/// them: the modelled `PortRange` is already a pair of ports, read low end first.
fn stated_match_port_ranges(
    ranges: Option<&[crate::ops::types::PortRange]>,
) -> Vec<InspectedPortRange> {
    ranges
        .unwrap_or_default()
        .iter()
        .map(|range| InspectedPortRange {
            from: range.from_port.min(range.to_port),
            to: range.from_port.max(range.to_port),
        })
        .collect()
}

/// What the standard action among a stateless rule's `Actions` does to the packet
/// ([`stateless_action_verdict`]): the forward to the stateful engine leaves the packet on its
/// way as far as this stage is concerned, so it is reported as the pass it is for the stage that
/// named it.
fn stateless_rule_action(actions: &[String]) -> InspectedRuleAction {
    match stateless_action_verdict(actions) {
        Some(PacketVerdict::Drop) => InspectedRuleAction::Drop,
        _ => InspectedRuleAction::Pass,
    }
}

/// What one stateful action does to the flow, as a report of the inspection names it: `PASS`
/// permits it, `ALERT` records the match and leaves it on its way, and `DROP` and `REJECT` both
/// stop it — one by dropping the packets and one by answering the sender — so both are reported
/// as the stop they are ([`stateful_action_verdict`] decides the packet the same way).
fn stateful_rule_action(action: &str) -> InspectedRuleAction {
    match action {
        STATEFUL_ALERT => InspectedRuleAction::Alert,
        STATEFUL_DROP | STATEFUL_REJECT => InspectedRuleAction::Drop,
        _ => InspectedRuleAction::Pass,
    }
}

/// The rule `header` states, in the group `group`, as a report of the inspection names it.
///
/// Each criterion is read through the one reading this module has of that criterion's own form
/// ([`stated_addresses`], [`stated_port_ranges`]), so what a report names and what the packet
/// was held to cannot disagree: a criterion that matches anything (`ANY`) constrains nothing and
/// is reported as no entry at all.
fn inspected_stateful_rule(
    group: &ReferencedRuleGroup,
    header: &Header,
    action: &str,
) -> InspectedStatefulRule {
    InspectedStatefulRule {
        rule_group_arn: group.rule_group_arn.clone(),
        sources: stated_addresses(&header.source).unwrap_or_default(),
        destinations: stated_addresses(&header.destination).unwrap_or_default(),
        source_ports: stated_port_ranges(&header.source_port).unwrap_or_default(),
        destination_ports: stated_port_ranges(&header.destination_port).unwrap_or_default(),
        protocol: header.protocol.trim().to_string(),
        rule_action: stateful_rule_action(action),
        direction: if header.direction.trim().eq_ignore_ascii_case(DIRECTION_ANY) {
            InspectedRuleDirection::Any
        } else {
            InspectedRuleDirection::Forward
        },
    }
}

/// A DOMAIN LIST match of `group`, as a report of the inspection names it: a list states its
/// criteria over the domains a flow names rather than over a five-tuple, so the rule it produces
/// carries the group it is in and the behaviour the list applies, and no header criteria at all.
fn inspected_domain_list_rule(
    group: &ReferencedRuleGroup,
    action: &str,
) -> InspectedStatefulRule {
    InspectedStatefulRule {
        rule_group_arn: group.rule_group_arn.clone(),
        rule_action: stateful_rule_action(action),
        ..InspectedStatefulRule::default()
    }
}

/// What a set of stateless actions decides: the standard action among them
/// ([`STATELESS_PASS`], [`STATELESS_DROP`], [`STATELESS_FORWARD`]), `None` being the forward to
/// the stateful engine.
///
/// "For every rule, you must specify exactly one of the following standard actions"
/// (`RuleDefinition$Actions`), and the custom actions beside it publish metrics rather than
/// decide the packet, so a name that is not one of the three decides nothing. A set naming no
/// standard action at all leaves the packet to the stateful engine, which is what a policy
/// whose default actions this service holds none of does.
fn stateless_action_verdict(actions: &[String]) -> Option<PacketVerdict> {
    for action in actions {
        match action.as_str() {
            STATELESS_PASS => return Some(PacketVerdict::Pass),
            STATELESS_DROP => return Some(PacketVerdict::Drop),
            STATELESS_FORWARD => return None,
            _ => {}
        }
    }
    None
}

/// What one stateful action decides: `PASS` and `ALERT` leave the packet on its way, `DROP` and
/// `REJECT` stop it (`StatefulRule$Action`).
fn stateful_action_verdict(action: &str) -> PacketVerdict {
    match action {
        STATEFUL_DROP | STATEFUL_REJECT => PacketVerdict::Drop,
        _ => PacketVerdict::Pass,
    }
}

/// Every rule of `group` that `packet` matches, in the order the rules were given: the action it
/// carries, and the rule as a report of the inspection names it.
///
/// A stateful rule group states its rules in the forms the model carries, and each is read: the
/// structured `StatefulRules`, the `RulesString` "provided in Suricata compatible rules", "with
/// one rule per line" — whose header and options are read with the same scanner this service
/// reads a submitted rules string with ([`super::stateful_rules`]), so nothing here parses that
/// format itself — and the `RulesSourceList` of a domain list rule group, whose targets are a
/// criterion over the flow's own content like a rule's `content` options
/// ([`super::application_criteria`]).
///
/// A rule matches only where EVERY criterion it states matches: its header, and the criteria
/// its options state over the application layer of the flow.
fn matching_stateful_rules(
    group: &ReferencedRuleGroup,
    packet: &InspectedPacket,
) -> Vec<(String, InspectedStatefulRule)> {
    let rules_source = &group.rule_group.rules_source;
    let mut matched: Vec<(String, InspectedStatefulRule)> = rules_source
        .stateful_rules
        .iter()
        .flatten()
        .filter(|rule| {
            header_matches(&rule.header, packet)
                && ContentCriteria::stated_by(
                    rule.rule_options
                        .iter()
                        .map(|option| (option.keyword.as_str(), stated_setting(option))),
                )
                .matched_by(packet)
        })
        .map(|rule: &StatefulRule| {
            let action = rule.action.trim().to_ascii_uppercase();
            let reported = inspected_stateful_rule(group, &rule.header, &action);
            (action, reported)
        })
        .collect();
    let from_string = rules_source
        .rules_string
        .as_deref()
        .map(|rules| {
            super::suricata_rule_lines(rules)
                .filter_map(scanned_rule)
                .filter(|(_, header, criteria)| {
                    header_matches(header, packet) && criteria.matched_by(packet)
                })
                .map(|(action, header, _)| {
                    let reported = inspected_stateful_rule(group, &header, &action);
                    (action, reported)
                })
                .collect::<Vec<(String, InspectedStatefulRule)>>()
        })
        .unwrap_or_default();
    matched.extend(from_string);
    matched.extend(
        rules_source
            .rules_source_list
            .as_ref()
            .and_then(|list| domain_list_action(list, packet))
            .map(|action| {
                let reported = inspected_domain_list_rule(group, action);
                (action.to_string(), reported)
            }),
    );
    matched
}

/// The setting one structured rule option states, as a `content` reading takes it: "rule
/// options have zero or more setting values" (`RuleOption$Settings`), and the ones read here
/// carry at most one.
fn stated_setting(option: &RuleOption) -> Option<&str> {
    option
        .settings
        .as_deref()
        .and_then(<[String]>::first)
        .map(String::as_str)
}

/// The action, the header and the application-layer criteria one rule of a Suricata flat-format
/// rules string states, read with the scanner — `None` for a rule the scanner could not read a
/// whole header out of, which states no criteria this service can compare a packet against.
fn scanned_rule(rule: &str) -> Option<(String, Header, ContentCriteria)> {
    let mut action: Option<String> = None;
    let mut header = Header::default();
    let mut options: Vec<(String, Option<String>)> = Vec::new();
    for event in RuleScanner::new(rule) {
        match event {
            Ok(RuleScanEvent::Action(token)) => action = Some(token.trim().to_ascii_uppercase()),
            Ok(RuleScanEvent::Protocol(token)) => header.protocol = token.trim().to_string(),
            Ok(RuleScanEvent::SourceIp(token)) => header.source = token.trim().to_string(),
            Ok(RuleScanEvent::SourcePort(token)) => header.source_port = token.trim().to_string(),
            Ok(RuleScanEvent::Direction(token)) => header.direction = direction_of(token.trim()),
            Ok(RuleScanEvent::DestIp(token)) => header.destination = token.trim().to_string(),
            Ok(RuleScanEvent::DestPort(token)) => {
                header.destination_port = token.trim().to_string();
            }
            Ok(RuleScanEvent::Option { name, value }) => options.push((name, value)),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let action = action?;
    if header.protocol.is_empty() || header.source.is_empty() || header.destination.is_empty() {
        return None;
    }
    let criteria = ContentCriteria::stated_by(
        options
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_deref())),
    );
    Some((action, header, criteria))
}

/// The `StatefulRuleDirection` the arrow a Suricata rule is written with states: `<>` is the
/// bidirectional form, which is what `ANY` means, and `->` is the forward one.
fn direction_of(arrow: &str) -> String {
    if arrow.contains("<>") || arrow.contains("<-") {
        DIRECTION_ANY.to_string()
    } else {
        "FORWARD".to_string()
    }
}

/// Whether the stateful criteria `header` states match `packet`.
///
/// Every criterion has to match, and each is read as the model states it: `ANY` matches
/// anything, an address is "an IP address or a block of IP addresses in Classless Inter-Domain
/// Routing (CIDR) notation", a port is "an individual port … and you can specify a port range,
/// for example `1990:1994`", and the direction decides whether the packet's own orientation is
/// compared one way or both ([`DIRECTION_ANY`]).
fn header_matches(header: &Header, packet: &InspectedPacket) -> bool {
    if !protocol_matches(&header.protocol, packet) {
        return false;
    }
    let forward = address_matches(&header.source, &packet.source)
        && port_matches(&header.source_port, packet.source_port)
        && address_matches(&header.destination, &packet.destination)
        && port_matches(&header.destination_port, packet.destination_port);
    if forward {
        return true;
    }
    // A bidirectional rule "matches … both from the source to the destination and from the
    // destination to the source", so the packet is compared against the mirrored criteria too.
    header.direction.trim().eq_ignore_ascii_case(DIRECTION_ANY)
        && address_matches(&header.source, &packet.destination)
        && port_matches(&header.source_port, packet.destination_port)
        && address_matches(&header.destination, &packet.source)
        && port_matches(&header.destination_port, packet.source_port)
}

/// Whether the protocol criterion `stated` matches the flow `packet` belongs to: `IP` matches
/// every protocol, a keyword naming an APPLICATION protocol matches a flow carrying that
/// protocol ([`application_protocol_match`], where that reading lives), and every other value
/// names the transport the packet itself carries.
fn protocol_matches(stated: &str, packet: &InspectedPacket) -> bool {
    let stated = stated.trim();
    if stated.eq_ignore_ascii_case(HEADER_EVERY_PROTOCOL) {
        return true;
    }
    if let Some(carries_it) = application_protocol_match(stated, packet) {
        return carries_it;
    }
    stated.eq_ignore_ascii_case(&packet.protocol)
}

/// The addresses the header criterion `stated` names, or `None` where it covers EVERY address.
///
/// "To match with any address, specify `ANY`" (`Header$Source`), which constrains nothing and so
/// names no address at all; every other value is "an IP address or a block of IP addresses in
/// Classless Inter-Domain Routing (CIDR) notation", written singly or as a bracketed list. A
/// rule variable (`$HOME_NET`) and a negated criterion (`!…`) name a set this service holds no
/// definition for, so they name NO address — an empty list, which covers nothing rather than
/// everything.
///
/// The one reading of that form: what a packet is held to ([`address_matches`]) and what a
/// report of the matched rule names are read out of it together, so the two cannot disagree.
fn stated_addresses(stated: &str) -> Option<Vec<String>> {
    let stated = stated.trim();
    if stated.eq_ignore_ascii_case(HEADER_ANY) {
        return None;
    }
    if stated.starts_with('$') || stated.starts_with('!') {
        return Some(Vec::new());
    }
    Some(
        stated
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(|entry| entry.trim().to_string())
            .filter(|entry| !entry.is_empty())
            .collect(),
    )
}

/// Whether the address criterion `stated` covers `address`: a criterion that names no address
/// covers every one of them, and otherwise the address has to be in one of the blocks it names
/// ([`stated_addresses`], [`block_contains`]).
fn address_matches(stated: &str, address: &str) -> bool {
    match stated_addresses(stated) {
        None => true,
        Some(blocks) => blocks.iter().any(|block| block_contains(block, address)),
    }
}

/// The port ranges the header criterion `stated` names, or `None` where it covers EVERY port.
///
/// "To match with any port, specify `ANY`" and "you can specify an individual port, for example
/// `1994`… and you can specify a port range, for example `1990:1994`" (`Header$SourcePort`),
/// written singly or as a bracketed list; a criterion this service cannot read names no range,
/// which covers nothing. The one reading of that form, for the reason [`stated_addresses`]
/// gives.
fn stated_port_ranges(stated: &str) -> Option<Vec<InspectedPortRange>> {
    let stated = stated.trim();
    if stated.is_empty() || stated.eq_ignore_ascii_case(HEADER_ANY) {
        return None;
    }
    Some(
        stated
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .filter_map(|entry| {
                let entry = entry.trim();
                match entry.split_once(':') {
                    Some((from, to)) => Some(InspectedPortRange {
                        from: i32::from(from.trim().parse::<u16>().unwrap_or(0)),
                        to: i32::from(to.trim().parse::<u16>().unwrap_or(u16::MAX)),
                    }),
                    None => entry.parse::<u16>().ok().map(|port| InspectedPortRange {
                        from: i32::from(port),
                        to: i32::from(port),
                    }),
                }
            })
            .collect(),
    )
}

/// Whether the port criterion `stated` covers `port`: a criterion that names no range covers
/// every port, and otherwise the port has to be in one of the ranges it names
/// ([`stated_port_ranges`]).
fn port_matches(stated: &str, port: u16) -> bool {
    match stated_port_ranges(stated) {
        None => true,
        Some(ranges) => ranges
            .iter()
            .any(|range| (range.from..=range.to).contains(&i32::from(port))),
    }
}

/// Whether the stateless criteria `attributes` match `packet`.
///
/// "Each match attributes set can include one or more items such as IP address, CIDR range,
/// port number, protocol, and TCP flags" (`MatchAttributes`), and a setting the rule leaves out
/// matches anything: "if not specified, this matches with any source address"
/// (`MatchAttributes$Sources`). A rule that inspects TCP FLAGS states a criterion over a part
/// of the packet this emulator holds nothing of, so it matches no packet carried here rather
/// than matching one on its other criteria alone.
fn match_attributes_match(attributes: &MatchAttributes, packet: &InspectedPacket) -> bool {
    if attributes
        .tcp_flags
        .as_ref()
        .is_some_and(|flags| !flags.is_empty())
    {
        return false;
    }
    let protocols = attributes.protocols.as_deref().unwrap_or_default();
    if !protocols.is_empty() {
        let carried = PROTOCOL_NUMBERS
            .iter()
            .find(|(keyword, _)| keyword.eq_ignore_ascii_case(&packet.protocol))
            .map(|(_, number)| *number);
        if !carried.is_some_and(|number| protocols.contains(&number)) {
            return false;
        }
    }
    let addresses_match = |stated: Option<&Vec<crate::ops::types::Address>>, address: &str| {
        stated.is_none_or(|addresses| {
            addresses.is_empty()
                || addresses
                    .iter()
                    .any(|entry| block_contains(entry.address_definition.trim(), address))
        })
    };
    let ports_match = |stated: Option<&Vec<crate::ops::types::PortRange>>, port: u16| {
        stated.is_none_or(|ranges| {
            ranges.is_empty()
                || ranges.iter().any(|range| {
                    let from = u16::try_from(range.from_port).unwrap_or(0);
                    let to = u16::try_from(range.to_port).unwrap_or(u16::MAX);
                    (from.min(to)..=from.max(to)).contains(&port)
                })
        })
    };
    addresses_match(attributes.sources.as_ref(), &packet.source)
        && addresses_match(attributes.destinations.as_ref(), &packet.destination)
        && ports_match(attributes.source_ports.as_ref(), packet.source_port)
        && ports_match(attributes.destination_ports.as_ref(), packet.destination_port)
}

/// Whether the address or CIDR block `block` contains `address`.
///
/// Both are read by the standard library's own address parser rather than by anything written
/// here, and the prefix is compared over the parsed bytes, so an IPv4 block never contains an
/// IPv6 address or the other way round. A block this parse cannot read contains nothing.
fn block_contains(block: &str, address: &str) -> bool {
    let Ok(address) = address.trim().parse::<IpAddr>() else {
        return false;
    };
    let (network, prefix) = match block.split_once('/') {
        Some((network, prefix)) => {
            let Ok(prefix) = prefix.trim().parse::<u32>() else {
                return false;
            };
            (network, prefix)
        }
        // An address with no prefix at all names exactly itself, which is the whole-length
        // prefix of its own family.
        None => (block, u32::MAX),
    };
    let Ok(network) = network.trim().parse::<IpAddr>() else {
        return false;
    };
    let (network, address) = match (network, address) {
        (IpAddr::V4(network), IpAddr::V4(address)) => {
            (network.octets().to_vec(), address.octets().to_vec())
        }
        (IpAddr::V6(network), IpAddr::V6(address)) => {
            (network.octets().to_vec(), address.octets().to_vec())
        }
        // Two different families: no block of one contains an address of the other.
        _ => return false,
    };
    let bits = u32::try_from(network.len().saturating_mul(8)).unwrap_or(u32::MAX);
    let prefix = prefix.min(bits);
    let mut left = prefix;
    for (network_byte, address_byte) in network.iter().zip(&address) {
        if left == 0 {
            break;
        }
        let taken = left.min(8);
        let mask = u8::try_from(0xFF_u16 << (8 - taken) & 0xFF).unwrap_or(0xFF);
        if network_byte & mask != address_byte & mask {
            return false;
        }
        left -= taken;
    }
    true
}
