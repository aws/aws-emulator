// SPDX-License-Identifier: CC0-1.0

//! What a FIREWALL ENDPOINT decides about a packet routed through it, as the components that
//! CARRY that packet reach it.
//!
//! A network firewall is interposed by ROUTING: a route table of the VPC names the firewall's
//! endpoint as the target for a destination, and every packet that follows that route crosses
//! the endpoint before it reaches the destination. What the endpoint then does with the packet
//! — let it through, or block it — follows from the policy attached to the firewall and the
//! rule groups that policy references, and those are the records of ONE service: the one that
//! owns firewalls. So the decision is made there, over that service's own live records.
//!
//! This register is how a component that moves a packet between two addresses of an account
//! asks for it: the owning service records its filter when it is mounted on the engine, and
//! whatever carries a packet — a program inside one instance's guest opening a connection to
//! another instance — reads the decision out of the register instead of holding a copy of the
//! rules. Nothing is duplicated and nothing goes stale: a decision is read at the instant the
//! connection is attempted, off the very store the firewall's own operations write.
//!
//! Engine-scoped, like every other store two services on either side of a hand-off share: the
//! record lives in the SAME shared engine as the services' own, so the filter one service
//! registered is the one another consults, and two engines in one process share nothing. An
//! engine with no filter registered — one this emulator did not build, and one no firewall
//! service was mounted on — decides nothing about any endpoint, which is the position every
//! packet was in before a firewall existed.
//!
//! LOCK ORDER: this record is taken LAST and released before the filter is called. The filter
//! itself takes the owning service's stores, so a caller must ask with no guard of ITS own
//! store held either, exactly as the sibling register of in-VPC DNS decisions asks
//! ([`crate::vpc_dns_firewall`]).

use std::sync::Arc;

/// What a firewall endpoint decides about one packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacketVerdict {
    /// The packet goes on to its destination.
    Pass,
    /// The packet is blocked and never reaches its destination, so the sender sees nothing
    /// come back.
    Drop,
}

/// ONE packet offered to an endpoint: its five-tuple — what a firewall's header criteria are
/// stated over — and the application-layer request the flow it belongs to opened with, which
/// is what a firewall's application-layer criteria are stated over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectedPacket {
    /// The IANA keyword of the protocol the packet carries, lower case (`tcp`, `udp`).
    pub protocol: String,
    /// The address the packet comes from.
    pub source: String,
    /// The port it comes from.
    pub source_port: u16,
    /// The address it is going to.
    pub destination: String,
    /// The port it is going to.
    pub destination_port: u16,
    /// The HTTP request the flow carries, for a packet of a flow the carrying component knows
    /// one of, and `None` for a flow whose application layer it holds nothing of — where a
    /// criterion stated over that layer has nothing to match against.
    pub http: Option<InspectedHttpRequest>,
}

/// The HTTP request ONE inspected flow opened with, as an application-layer criterion is
/// stated over it.
///
/// A firewall inspects the CONTENT of a flow as well as its addresses — the domain a client
/// names in a request is the criterion a domain rule is written on — so the component that
/// carries the flow offers that request beside the five-tuple. Each field is one request field
/// as the client sent it; a component that carries a flow it knows no request of offers none at
/// all rather than an empty one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InspectedHttpRequest {
    /// The host the client named for the request — the value of its `Host` header.
    pub host: String,
    /// The method it asked with.
    pub method: String,
    /// The target it asked for: the path, with the query after it.
    pub uri: String,
}

/// A port range one inspected rule states, as the component that reports the rule reads it.
///
/// Inclusive at both ends, the way every rule format states a range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InspectedPortRange {
    /// The first port of the range.
    pub from: i32,
    /// The last port of it.
    pub to: i32,
}

/// Which KIND of rules one stateful rule group states, as a component that reports the group
/// tells them apart.
///
/// The distinction is what a component can and cannot evaluate: a group whose criteria are
/// stated over the five-tuple of a flow is decided by the addresses and ports alone, while a
/// group whose criteria are stated over the DOMAINS a flow names needs the application-layer
/// request the flow carries — which a component offering no request cannot produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectedRuleGroupKind {
    /// A group whose criteria are the domains a flow names.
    DomainList,
    /// A group whose criteria are stated as rules over the flow itself.
    Rules,
}

/// One stateful rule group an inspection names, with the kind of rules it states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectedRuleGroup {
    /// The ARN the owning service holds that group under.
    pub rule_group_arn: String,
    /// What kind of rules it states ([`InspectedRuleGroupKind`]).
    pub kind: InspectedRuleGroupKind,
}

/// The STATEFUL rule an inspection decided a packet by, as the component that carried it
/// reports the verdict.
///
/// Every field is the criterion the matched rule itself states, so a client reads WHY the
/// packet was decided the way it was rather than only that it was. A criterion the rule states
/// as "match anything" constrains nothing and is reported as no entry at all.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InspectedStatefulRule {
    /// The ARN of the rule group the rule is in.
    pub rule_group_arn: String,
    /// The source addresses, in CIDR notation.
    pub sources: Vec<String>,
    /// The destination addresses, in CIDR notation.
    pub destinations: Vec<String>,
    /// The source ports.
    pub source_ports: Vec<InspectedPortRange>,
    /// The destination ports.
    pub destination_ports: Vec<InspectedPortRange>,
    /// The protocol the rule inspects for.
    pub protocol: String,
    /// What the rule does with a flow that matches it: whether the flow goes on, is stopped,
    /// or is only logged ([`InspectedRuleAction`]).
    pub rule_action: InspectedRuleAction,
    /// Whether the rule matches the flow in one orientation or both.
    pub direction: InspectedRuleDirection,
}

/// The STATELESS rule an inspection decided a packet by, reported on the same terms as
/// [`InspectedStatefulRule`] — with the protocol NUMBERS a stateless rule names protocols by
/// and the priority the rule carries inside its group.
///
/// A packet the stage's own DEFAULT actions decided — rather than a rule of a group — is
/// reported by the action alone: there is no group to name, no criteria it matched and no
/// priority it sat at, so those are left empty.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InspectedStatelessRule {
    /// The ARN of the rule group the rule is in, and `None` where the stage's default actions
    /// decided.
    pub rule_group_arn: Option<String>,
    /// The source addresses, in CIDR notation.
    pub sources: Vec<String>,
    /// The destination addresses, in CIDR notation.
    pub destinations: Vec<String>,
    /// The source ports.
    pub source_ports: Vec<InspectedPortRange>,
    /// The destination ports.
    pub destination_ports: Vec<InspectedPortRange>,
    /// The assigned internet protocol numbers the rule inspects for.
    pub protocols: Vec<i32>,
    /// What the rule does with a packet that matches it.
    pub rule_action: InspectedRuleAction,
    /// The rule's priority inside its own group, and `None` where the stage's default actions
    /// decided.
    pub priority: Option<i32>,
}

/// What a matched rule does with the flow it matched.
///
/// The three outcomes a rule can state, as the component carrying the packet needs them: the
/// flow goes on, the flow is stopped, or the flow goes on and the match is only recorded. A
/// rule format with more spellings than three (one that stops a flow by answering the sender
/// rather than by dropping it) maps onto the outcome it produces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectedRuleAction {
    /// The flow is permitted to go to its destination.
    #[default]
    Pass,
    /// The flow is blocked from going to its destination.
    Drop,
    /// The match is recorded and the flow goes on.
    Alert,
}

/// Whether a rule matches a flow in the one orientation it is written in, or in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectedRuleDirection {
    /// Only traffic going from the rule's source to its destination.
    #[default]
    Forward,
    /// Traffic in either orientation.
    Any,
}

/// What ONE firewall endpoint's inspection of one packet found.
///
/// The verdict is what the component carrying the packet acts on; the rest is what a component
/// that REPORTS the crossing — a path analysis — puts in a client's hands: which firewall was
/// crossed, which rule decided, and which of the firewall's rule groups could not be evaluated
/// against the packet at all.
///
/// Exactly one of the two rules is reported: the STAGE that decided the packet is the one whose
/// rule produced the verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointInspection {
    /// The firewall the endpoint belongs to, as the owning service identifies it.
    pub firewall_id: String,
    /// That firewall's ARN.
    pub firewall_arn: String,
    /// What the endpoint decided about the packet.
    pub verdict: PacketVerdict,
    /// The stateless rule that decided it, where the stateless stage did.
    pub stateless_rule: Option<InspectedStatelessRule>,
    /// The stateful rule that decided it, where a stateful rule did.
    pub stateful_rule: Option<InspectedStatefulRule>,
    /// The rule groups the inspection could NOT evaluate against this packet, which would have
    /// been evaluated BEFORE the rule that decided it: a group whose criteria are the domains a
    /// flow names states nothing this packet can be held to when the component offers no
    /// application-layer request, so what it would have decided is unknown.
    pub unevaluated_rule_groups: Vec<InspectedRuleGroup>,
}

/// The service that owns firewalls, as the components carrying a packet reach it.
///
/// One implementation per engine: the service that holds the firewalls, their policies and
/// their rule groups.
pub trait EndpointPacketFilter: Send + Sync + 'static {
    /// What the firewall whose endpoint `endpoint_id` names finds in `packet` — `None` when
    /// that id is no endpoint of a firewall this service holds, or when the firewall it belongs
    /// to is not filtering yet, which decides nothing at all about the packet.
    ///
    /// The one question this trait answers: a caller that only moves the packet reads the
    /// verdict off the answer ([`EndpointPacketFilters::verdict`]), and one that reports the
    /// crossing reads the rest of it, so the two can never disagree about what the firewall did.
    fn inspect(&self, endpoint_id: &str, packet: &InspectedPacket) -> Option<EndpointInspection>;
}

/// One engine's registered filter.
#[derive(Default)]
struct RegisteredFilter {
    /// The filter the owning service recorded, or `None` until one does.
    filter: Option<Arc<dyn EndpointPacketFilter>>,
}

/// Written by hand rather than derived: a filter carries no `Debug`, and what is diagnosable
/// about this record is whether one is registered at all.
impl std::fmt::Debug for RegisteredFilter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RegisteredFilter")
            .field("registered", &self.filter.is_some())
            .finish()
    }
}

/// A handle on one engine's registered filter.
///
/// Clone-cheap (an `Arc` inside) and `'static`, so a service that has to ask about a packet
/// long after the request that built the handle — a guest's own program, performed when the
/// clock brings the machine up — can keep one.
#[derive(Clone)]
pub struct EndpointPacketFilters(::engine::ServiceState<RegisteredFilter>);

/// Written by hand rather than derived, for the reason [`RegisteredFilter`]'s own is.
impl std::fmt::Debug for EndpointPacketFilters {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EndpointPacketFilters")
            .field("registered", &self.0.lock().filter.is_some())
            .finish()
    }
}

impl EndpointPacketFilters {
    /// The record of the SAME shared engine the services' own stores live in, or `None` for an
    /// engine that vends none.
    #[must_use]
    pub fn of<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        (engine as &dyn ::std::any::Any)
            .downcast_ref::<::engine::InMemoryEngine>()
            .map(|engine| Self(engine.state::<RegisteredFilter>()))
    }

    /// Record `filter` as what decides the packets crossing this engine's firewall endpoints,
    /// replacing whatever was recorded: the service that owns firewalls calls this when it is
    /// mounted, and mounting it again records the same decision over the same stores.
    pub fn registering(&self, filter: Arc<dyn EndpointPacketFilter>) {
        self.0.lock().filter = Some(filter);
    }

    /// What the registered filter decides about `packet` crossing the endpoint `endpoint_id`,
    /// and `None` where nothing decides it.
    ///
    /// The verdict half of [`Self::inspect`], for a caller that only has to move the packet.
    #[must_use]
    pub fn verdict(&self, endpoint_id: &str, packet: &InspectedPacket) -> Option<PacketVerdict> {
        self.inspect(endpoint_id, packet)
            .map(|inspection| inspection.verdict)
    }

    /// What the registered filter FINDS in `packet` crossing the endpoint `endpoint_id` — the
    /// verdict and what produced it ([`EndpointInspection`]) — and `None` where nothing decides
    /// it.
    ///
    /// The filter is cloned out of the record first, so its own stores are taken with this
    /// record's guard already released (see this module's header).
    #[must_use]
    pub fn inspect(
        &self,
        endpoint_id: &str,
        packet: &InspectedPacket,
    ) -> Option<EndpointInspection> {
        let filter = self.0.lock().filter.clone()?;
        filter.inspect(endpoint_id, packet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A filter that blocks one port at one endpoint, for the rows below.
    struct OnePort {
        /// The endpoint it filters.
        endpoint_id: &'static str,
        /// The destination port it blocks there.
        port: u16,
    }

    impl EndpointPacketFilter for OnePort {
        fn inspect(
            &self,
            endpoint_id: &str,
            packet: &InspectedPacket,
        ) -> Option<EndpointInspection> {
            if endpoint_id != self.endpoint_id {
                return None;
            }
            let blocked = packet.destination_port == self.port;
            Some(EndpointInspection {
                firewall_id: "one-port".to_string(),
                firewall_arn: "arn:aws:network-firewall:us-east-1:123456789012:firewall/one-port"
                    .to_string(),
                verdict: if blocked {
                    PacketVerdict::Drop
                } else {
                    PacketVerdict::Pass
                },
                stateless_rule: None,
                stateful_rule: Some(InspectedStatefulRule {
                    rule_group_arn:
                        "arn:aws:network-firewall:us-east-1:123456789012:stateful-rulegroup/one"
                            .to_string(),
                    destination_ports: vec![InspectedPortRange {
                        from: i32::from(self.port),
                        to: i32::from(self.port),
                    }],
                    protocol: packet.protocol.to_uppercase(),
                    rule_action: if blocked {
                        InspectedRuleAction::Drop
                    } else {
                        InspectedRuleAction::Pass
                    },
                    ..InspectedStatefulRule::default()
                }),
                unevaluated_rule_groups: Vec::new(),
            })
        }
    }

    /// One packet of the rows below.
    fn packet(destination_port: u16) -> InspectedPacket {
        InspectedPacket {
            protocol: "tcp".to_string(),
            source: "10.0.1.10".to_string(),
            source_port: 40_000,
            destination: "10.0.2.10".to_string(),
            destination_port,
            http: None,
        }
    }

    /// RULE: a packet is decided by the filter the owning service registered on the SAME
    /// engine, and an engine with none registered decides nothing.
    #[test]
    fn the_registered_filter_decides_the_packets_of_its_own_engine() {
        let engine = ::engine::InMemoryEngine::new();
        let other = ::engine::InMemoryEngine::new();
        let filters = EndpointPacketFilters::of(&engine).expect("the engine vends the record");
        assert_eq!(
            filters.verdict("vpce-0123456789abcdef0", &packet(8080)),
            None,
            "case \"nothing registered\": expected no verdict, got one"
        );
        filters.registering(Arc::new(OnePort {
            endpoint_id: "vpce-0123456789abcdef0",
            port: 8080,
        }));
        // (the case, the endpoint the packet crosses, its destination port, the verdict)
        let rows: &[(&str, &str, u16, Option<PacketVerdict>)] = &[
            (
                "the port the filter blocks at the endpoint it filters",
                "vpce-0123456789abcdef0",
                8080,
                Some(PacketVerdict::Drop),
            ),
            (
                "another port at that endpoint",
                "vpce-0123456789abcdef0",
                8081,
                Some(PacketVerdict::Pass),
            ),
            (
                "the blocked port at an endpoint the filter does not hold",
                "vpce-00000000000000000",
                8080,
                None,
            ),
        ];
        for (case, endpoint_id, port, expected) in rows {
            let decided = filters.verdict(endpoint_id, &packet(*port));
            assert_eq!(
                decided, *expected,
                "case {case:?}: expected {expected:?}, got {decided:?}"
            );
        }
        // Another engine shares nothing: its own record holds no filter.
        let elsewhere =
            EndpointPacketFilters::of(&other).expect("the other engine vends the record");
        assert_eq!(
            elsewhere.verdict("vpce-0123456789abcdef0", &packet(8080)),
            None,
            "case \"another engine\": expected no verdict, got one"
        );
    }

    /// RULE: the verdict a mover reads and the rule a reporter reads come out of ONE
    /// inspection, so the registered filter's own answer carries both — the rule that decided
    /// beside the verdict it produced, and the firewall the endpoint belongs to.
    ///
    /// The rows span both verdicts at the endpoint the filter holds, and an endpoint it does
    /// not.
    #[test]
    fn one_inspection_carries_the_verdict_and_the_rule_that_produced_it() {
        let engine = ::engine::InMemoryEngine::new();
        let filters = EndpointPacketFilters::of(&engine).expect("the engine vends the record");
        filters.registering(Arc::new(OnePort {
            endpoint_id: "vpce-0123456789abcdef0",
            port: 8080,
        }));
        // What one row expects: the verdict the inspection carries and the action the rule that
        // produced it states.
        type Expected = Option<(PacketVerdict, InspectedRuleAction)>;
        // (the case, the endpoint, the port, the verdict and the action the rule carries)
        let rows: &[(&str, &str, u16, Expected)] = &[
            (
                "the port the filter blocks",
                "vpce-0123456789abcdef0",
                8080,
                Some((PacketVerdict::Drop, InspectedRuleAction::Drop)),
            ),
            (
                "another port",
                "vpce-0123456789abcdef0",
                8081,
                Some((PacketVerdict::Pass, InspectedRuleAction::Pass)),
            ),
            (
                "an endpoint the filter does not hold",
                "vpce-00000000000000000",
                8080,
                None,
            ),
        ];
        for (case, endpoint_id, port, expected) in rows {
            let inspected = filters.inspect(endpoint_id, &packet(*port));
            let read = inspected.as_ref().map(|inspection| {
                (
                    inspection.verdict,
                    inspection
                        .stateful_rule
                        .as_ref()
                        .map(|rule| rule.rule_action)
                        .unwrap_or_default(),
                )
            });
            assert_eq!(
                read, *expected,
                "case {case:?}: expected {expected:?}, got {inspected:?}"
            );
            // The verdict a mover reads is the one this very inspection carries.
            assert_eq!(
                filters.verdict(endpoint_id, &packet(*port)),
                inspected.map(|inspection| inspection.verdict),
                "case {case:?}: the verdict and the inspection must agree"
            );
        }
    }
}
