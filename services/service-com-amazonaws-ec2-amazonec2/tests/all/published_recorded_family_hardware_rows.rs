// SPDX-License-Identifier: CC0-1.0

//! The per-instance-type hardware facts `DescribeInstanceTypes` reports for the families whose
//! published rows this fix recorded — C8in, G6e, I7i, Inf1 and M7i — driven over the wire the
//! service speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML;
//! README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULE: every member `DescribeInstanceTypes` reports about an instance type carries the
//! hardware fact AWS PUBLISHES FOR THAT TYPE, held row by row in the catalog, and is never a
//! function of the vCPUs or the memory the type's NAME gives. Two types of the same size
//! therefore disagree on the interfaces they take, the addresses each interface holds, the ENA
//! queues their adapters hand out, the bandwidth one of their network cards carries and the
//! core counts they can be configured with; and a member AWS reports as a LIST — the processor
//! features, a GPU's workloads, the core counts, the interface types of a card — is reported as
//! one however many entries the type publishes.
//!
//! The tables below span what the rule generalises over: five families of four hardware
//! generations, each with several sizes of it (the narrow ones, the ones that hold a whole
//! socket, the whole host and the bare metal ones), and the members a client sizes its
//! networking, its volumes and its CPU options from. The figures are the ones AWS states for
//! each type on its family's instance-type specification page, in the "IP addresses per network
//! interface per instance type", "Instance volume limits" and "Amazon EBS optimized instance
//! types" tables and in the published ENA queue counts of each adapter.

use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeMap;

use super::ec2_query::{
    described_instance_type, instance_type_member_number, owned, reported_instance_type_list,
    reported_instance_type_member, required_instance_type_member,
};

/// The Region every call here is signed for; an instance type is a fact of the catalog, the
/// same in each.
const REGION: &str = "us-east-1";

/// The body `DescribeInstanceTypes` answers for exactly one instance type.
async fn described(case: &str, router: &MultiServiceRouter, instance_type: &str) -> String {
    described_instance_type(case, router, REGION, instance_type).await
}

/// The interface and address row of one instance type: the figures a client counts before it
/// attaches an interface or a secondary address.
struct InterfaceRow {
    /// `c8in.12xlarge` and the like.
    instance_type: &'static str,
    /// The network interfaces it can hold attached.
    interfaces: i64,
    /// The private IPv4 addresses each of those interfaces takes, which is also the IPv6
    /// addresses each takes on a type that supports IPv6.
    addresses: i64,
    /// The physical network cards its interfaces are attached to.
    cards: i64,
}

/// The published interface rows, one per size: the eighth generation Intel network optimized
/// family from its narrowest size to the two that hold its whole host, the graphics family's
/// multi-card sizes, and the first generation inference family, whose accelerators take
/// attachments from the same pool as its interfaces.
const INTERFACE_ROWS: [InterfaceRow; 10] = [
    InterfaceRow {
        instance_type: "c8in.12xlarge",
        interfaces: 12,
        addresses: 50,
        cards: 1,
    },
    InterfaceRow {
        instance_type: "c8in.16xlarge",
        interfaces: 16,
        addresses: 64,
        cards: 1,
    },
    InterfaceRow {
        instance_type: "c8in.24xlarge",
        interfaces: 16,
        addresses: 64,
        cards: 1,
    },
    InterfaceRow {
        instance_type: "c8in.32xlarge",
        interfaces: 16,
        addresses: 64,
        cards: 1,
    },
    InterfaceRow {
        instance_type: "c8in.96xlarge",
        interfaces: 24,
        addresses: 64,
        cards: 2,
    },
    InterfaceRow {
        instance_type: "c8in.metal-96xl",
        interfaces: 24,
        addresses: 64,
        cards: 2,
    },
    InterfaceRow {
        instance_type: "g6e.12xlarge",
        interfaces: 10,
        addresses: 30,
        cards: 1,
    },
    InterfaceRow {
        instance_type: "g6e.24xlarge",
        interfaces: 20,
        addresses: 50,
        cards: 2,
    },
    InterfaceRow {
        instance_type: "inf1.2xlarge",
        interfaces: 4,
        addresses: 10,
        cards: 1,
    },
    InterfaceRow {
        instance_type: "inf1.24xlarge",
        interfaces: 11,
        addresses: 30,
        cards: 1,
    },
];

/// Rule: the interfaces a type takes, the addresses one of them holds and the cards they are
/// attached to are the published figures of THAT type — and the interfaces of a multi-card type
/// are shared equally between its cards.
#[tokio::test]
async fn published_interface_and_address_rows_are_the_figures_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in INTERFACE_ROWS {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
        for (path, expected) in [
            (vec!["networkInfo", "maximumNetworkInterfaces"], row.interfaces),
            (
                vec!["networkInfo", "ipv4AddressesPerInterface"],
                row.addresses,
            ),
            // Every one of these types supports IPv6, and an interface of such a type takes as
            // many IPv6 addresses as it takes private IPv4 ones.
            (
                vec!["networkInfo", "ipv6AddressesPerInterface"],
                row.addresses,
            ),
            (vec!["networkInfo", "maximumNetworkCards"], row.cards),
        ] {
            let reported = instance_type_member_number(case, &body, &path) as i64;
            assert_eq!(
                reported,
                expected,
                "case {case:?}: expected {} {expected}, got {reported}",
                path.join("/")
            );
        }
        // The cards of one instance are identical, so the interfaces the INSTANCE publishes are
        // what its cards take together.
        let per_card: Vec<i64> = network_cards(case, &body)
            .iter()
            .map(|card| card_number(case, card, "maximumNetworkInterfaces") as i64)
            .collect();
        assert_eq!(
            per_card.len() as i64,
            row.cards,
            "case {case:?}: expected {} network card(s), got {per_card:?}",
            row.cards
        );
        assert_eq!(
            per_card.iter().sum::<i64>(),
            row.interfaces,
            "case {case:?}: the cards take the instance's {} interfaces together, got \
             {per_card:?}",
            row.interfaces
        );
    }
}

/// The ENA queue row of one network card: the queues an interface is given by default, the
/// queues the whole card holds, the most one interface may be given, and the interfaces the
/// card takes beyond the published ones.
struct QueueRow {
    /// `c8in.12xlarge` and the like.
    instance_type: &'static str,
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`.
    default_per_interface: i64,
    /// `NetworkCardInfo$MaximumEnaQueueCount`, and `None` for a type that publishes no total
    /// for its card at all — which is reported ABSENT rather than invented.
    per_card: Option<i64>,
    /// `NetworkCardInfo$MaximumEnaQueueCountPerInterface`, on the same terms.
    ceiling_per_interface: Option<i64>,
    /// `NetworkCardInfo$AdditionalFlexibleNetworkInterfaces`, on the same terms.
    additional_interfaces: Option<i64>,
}

/// The published queue rows: the eighth generation Intel adapter at three widths of its host,
/// the seventh generation Intel adapter on two families that publish no card total at all, and
/// the graphics family's own adapter.
const QUEUE_ROWS: [QueueRow; 6] = [
    QueueRow {
        instance_type: "c8in.12xlarge",
        default_per_interface: 16,
        per_card: Some(192),
        ceiling_per_interface: Some(64),
        additional_interfaces: Some(0),
    },
    QueueRow {
        instance_type: "c8in.24xlarge",
        default_per_interface: 16,
        per_card: Some(256),
        ceiling_per_interface: Some(128),
        additional_interfaces: Some(0),
    },
    QueueRow {
        instance_type: "c8in.96xlarge",
        default_per_interface: 32,
        // The queues ONE of its two cards holds: the queues of the adapter that card IS, which is
        // the figure the single-card size of half this host publishes for its own card, rather
        // than the count the two cards hold together.
        per_card: Some(768),
        ceiling_per_interface: Some(128),
        additional_interfaces: Some(0),
    },
    QueueRow {
        instance_type: "m7i.large",
        default_per_interface: 16,
        per_card: None,
        ceiling_per_interface: None,
        additional_interfaces: None,
    },
    QueueRow {
        instance_type: "i7i.48xlarge",
        default_per_interface: 16,
        per_card: None,
        ceiling_per_interface: None,
        additional_interfaces: None,
    },
    QueueRow {
        instance_type: "g6e.24xlarge",
        default_per_interface: 32,
        per_card: None,
        ceiling_per_interface: None,
        additional_interfaces: None,
    },
];

/// Rule: what a card reports about its ENA queues is what the type's row publishes — the same
/// figures on every card of one instance — and a queue figure the catalog publishes for no type
/// is reported absent rather than derived from the type's vCPUs.
#[tokio::test]
async fn published_ena_queue_rows_are_the_figures_of_the_adapter() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in QUEUE_ROWS {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
        for card in network_cards(case, &body) {
            let reported = card_number(case, &card, "defaultEnaQueueCountPerInterface") as i64;
            assert_eq!(
                reported, row.default_per_interface,
                "case {case:?}: expected defaultEnaQueueCountPerInterface {}, got {reported}",
                row.default_per_interface
            );
            for (member, expected) in [
                ("maximumEnaQueueCount", row.per_card),
                (
                    "maximumEnaQueueCountPerInterface",
                    row.ceiling_per_interface,
                ),
                (
                    "additionalFlexibleNetworkInterfaces",
                    row.additional_interfaces,
                ),
            ] {
                let reported = card.get(member).cloned();
                match expected {
                    Some(expected) => {
                        let reported = reported.unwrap_or_else(|| {
                            panic!("case {case:?}: no <{member}> on the card, got {body}")
                        });
                        assert_eq!(
                            reported,
                            expected.to_string(),
                            "case {case:?}: expected {member} {expected}, got {reported:?}"
                        );
                    }
                    None => assert!(
                        reported.is_none(),
                        "case {case:?}: a type publishing no {member} reports none, got \
                         {reported:?}"
                    ),
                }
            }
        }
    }
}

/// The network card bandwidth row of one instance type: the Gbps figures EACH of its cards
/// carries, as (the bandwidth that CARD sustains, the bandwidth it can reach).
const CARD_BANDWIDTH_ROWS: [(&str, f64, f64); 8] = [
    // The seventh generation Intel storage family sustains 0.5859375 Gigabit per vCPU,
    // truncated to the three decimals the published figures carry, and reaches the ceiling its
    // published column names until that share IS the ceiling.
    ("i7i.large", 1.171, 10.0),
    ("i7i.2xlarge", 4.687, 12.0),
    ("i7i.12xlarge", 28.125, 28.125),
    ("i7i.metal-24xl", 56.25, 56.25),
    // The seventh generation Intel general purpose family sustains 0.390625 Gigabit per vCPU on
    // the same terms, capped at the 50 Gigabit of the adapter on the sizes that hold the whole
    // host.
    ("m7i.large", 0.781, 12.5),
    ("m7i.12xlarge", 18.75, 18.75),
    ("m7i.48xlarge", 50.0, 50.0),
    // And a card of a type whose host carries one card per processor socket carries the share of
    // the instance's published figure its own socket is given.
    ("c8in.96xlarge", 300.0, 300.0),
];

/// Rule: the Gbps figures a card reports are the published figures of that CARD, so the text of
/// the card's own published column and its figures cannot disagree.
#[tokio::test]
async fn a_card_carries_the_published_bandwidth_of_its_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, baseline, peak) in CARD_BANDWIDTH_ROWS {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        for card in network_cards(case, &body) {
            for (member, expected) in [
                ("baselineBandwidthInGbps", baseline),
                ("peakBandwidthInGbps", peak),
            ] {
                let reported = card_number(case, &card, member);
                assert!(
                    (reported - expected).abs() < 0.001,
                    "case {case:?}: expected the card's {member} {expected}, got {reported}"
                );
            }
        }
    }
}

/// The list members of one instance type, each with the entries AWS publishes for it: the
/// processor features, a GPU's workloads, the interface types one card takes and the core
/// counts the type can be configured with.
const LIST_ROWS: [(&str, &[&str], &[&str]); 9] = [
    // The seventh generation Intel families publish TWO processor features on a virtualized
    // size — a list, not one value — and the first alone on a bare metal size, which runs no
    // hypervisor inside a guest there is none of.
    (
        "m7i.12xlarge",
        &["processorInfo", "supportedFeatures"],
        &["nested-virtualization", "metal-compatibility"],
    ),
    (
        "i7i.2xlarge",
        &["processorInfo", "supportedFeatures"],
        &["nested-virtualization", "metal-compatibility"],
    ),
    (
        "m7i.metal-48xl",
        &["processorInfo", "supportedFeatures"],
        &["nested-virtualization"],
    ),
    // The graphics family's accelerator is published for graphics work beside machine learning.
    (
        "g6e.24xlarge",
        &["gpuInfo", "gpus", "item", "workloadSet"],
        &["graphics", "ml-ai"],
    ),
    (
        "g6e.xlarge",
        &["gpuInfo", "gpus", "item", "workloadSet"],
        &["graphics", "ml-ai"],
    ),
    // A card of a type offered an Elastic Fabric Adapter takes BOTH forms of it beside an
    // ordinary interface; a card of a type offered none takes the interface alone.
    (
        "i7i.48xlarge",
        &["networkInfo", "networkCards", "item", "interfaceTypeSet"],
        &["interface", "efa", "efa-only"],
    ),
    (
        "i7i.2xlarge",
        &["networkInfo", "networkCards", "item", "interfaceTypeSet"],
        &["interface"],
    ),
    // The first generation inference family's cores are taken one per processor socket, so the
    // counts it publishes are the even ones alone rather than every count up to its default.
    ("inf1.2xlarge", &["vCpuInfo", "validCores"], &["2", "4"]),
    (
        "inf1.6xlarge",
        &["vCpuInfo", "validCores"],
        &["2", "4", "6", "8", "10", "12"],
    ),
];

/// Rule: a member AWS reports as a list is reported as one, carrying the entries published for
/// that type — so a client that iterates it reads every entry rather than parsing a scalar.
#[tokio::test]
async fn published_list_members_carry_the_entries_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, path, expected) in LIST_ROWS {
        let case = format!("{instance_type} {}", path.join("/"));
        let body = described(&case, &router, instance_type).await;
        let reported = reported_instance_type_list(&case, &body, path);
        assert_eq!(
            reported,
            owned(expected),
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }
}

/// Facts of the first generation inference family that no reading of its name yields: the
/// sustained frequency of its processor, and the volumes left by the one attachment pool its
/// accelerators, its interfaces and its EBS devices all draw on.
const INFERENCE_ROWS: [(&str, f64, i64); 4] = [
    ("inf1.xlarge", 2.5, 26),
    ("inf1.2xlarge", 2.5, 26),
    ("inf1.6xlarge", 2.5, 23),
    ("inf1.24xlarge", 2.5, 11),
];

/// Rule: the processor frequency and the volume limit a type reports are the published facts of
/// that type — the frequency the same for every size of one family, and the limit what the
/// size's OWN accelerators leave of the shared pool.
#[tokio::test]
async fn published_accelerated_rows_are_the_facts_of_the_host() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, sustained_ghz, attachments) in INFERENCE_ROWS {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let reported =
            instance_type_member_number(case, &body, &["processorInfo", "sustainedClockSpeedInGhz"]);
        assert!(
            (reported - sustained_ghz).abs() < 0.001,
            "case {case:?}: expected sustainedClockSpeedInGhz {sustained_ghz}, got {reported}"
        );
        let reported =
            instance_type_member_number(case, &body, &["ebsInfo", "maximumEbsAttachments"]) as i64;
        assert_eq!(
            reported, attachments,
            "case {case:?}: expected maximumEbsAttachments {attachments}, got {reported}"
        );
        // Reboot migration is offered on this family, which its hardware generation alone does
        // not say.
        let reported = required_instance_type_member(case, &body, &["rebootMigrationSupport"]);
        assert_eq!(
            reported, "supported",
            "case {case:?}: expected rebootMigrationSupport \"supported\", got {reported:?}"
        );
    }
}

/// Pairs of instance types with the SAME vCPU count whose published rows disagree, each with
/// the member they disagree on: the sharp edge of the rule, since no function of the size
/// multiplier can answer two ways for one size.
const SAME_SIZE_PAIRS: [(&str, &str, &[&str]); 5] = [
    (
        "c8in.12xlarge",
        "m7i.12xlarge",
        &["networkInfo", "ipv4AddressesPerInterface"],
    ),
    (
        "c8in.12xlarge",
        "m7i.12xlarge",
        &["networkInfo", "maximumNetworkInterfaces"],
    ),
    (
        "c8in.12xlarge",
        "g6e.12xlarge",
        &["networkInfo", "networkCards", "item", "defaultEnaQueueCountPerInterface"],
    ),
    (
        "i7i.2xlarge",
        "m7i.2xlarge",
        &["networkInfo", "networkCards", "item", "baselineBandwidthInGbps"],
    ),
    (
        "inf1.2xlarge",
        "m7i.2xlarge",
        &["processorInfo", "sustainedClockSpeedInGhz"],
    ),
];

/// Rule, the sharp edge: two instance types of ONE size publish different hardware, so the
/// reported figures cannot be a function of the vCPUs or the memory the name gives.
#[tokio::test]
async fn two_types_of_one_size_publish_different_hardware() {
    let (router, _engine) = super::ec2_query::emulator();

    for (left_type, right_type, path) in SAME_SIZE_PAIRS {
        let case = format!("{left_type} against {right_type} on {}", path.join("/"));
        let left = described(&case, &router, left_type).await;
        let right = described(&case, &router, right_type).await;
        let left_vcpus = instance_type_member_number(&case, &left, &["vCpuInfo", "defaultVCpus"]);
        let right_vcpus = instance_type_member_number(&case, &right, &["vCpuInfo", "defaultVCpus"]);
        assert_eq!(
            left_vcpus, right_vcpus,
            "case {case:?}: both types must be the same size, got {left_vcpus} and {right_vcpus}"
        );
        let left_value = reported_instance_type_member(&case, &left, path);
        let right_value = reported_instance_type_member(&case, &right, path);
        assert_ne!(
            left_value, right_value,
            "case {case:?}: two types of one size must publish a different {}, got {left_value:?}",
            path.join("/")
        );
    }
}

/// Every `<item>` of the reported instance type's `networkCards` list, in the order the type
/// reported them, each as its member names and their text.
///
/// The shared readers answer the FIRST entry of a list of structures, and a multi-card type is
/// exactly the case where every entry has to be read.
fn network_cards(case: &str, body: &str) -> Vec<BTreeMap<String, String>> {
    let parsed = super::wire::document(case, body);
    let item = parsed
        .descendants()
        .find(|node| node.is_element() && super::wire::child(*node, "instanceType").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no reported instance type in {body}"));
    let cards = super::wire::child(item, "networkInfo")
        .and_then(|network| super::wire::child(network, "networkCards"))
        .unwrap_or_else(|| panic!("case {case:?}: no networkCards reported, got {body}"));
    cards
        .children()
        .filter(roxmltree::Node::is_element)
        .map(|card| {
            card.children()
                .filter(roxmltree::Node::is_element)
                .map(|member| {
                    (
                        member.tag_name().name().to_string(),
                        member.text().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .collect()
}

/// One member of a reported network card, read as a number.
fn card_number(case: &str, card: &BTreeMap<String, String>, member: &str) -> f64 {
    let text = card
        .get(member)
        .unwrap_or_else(|| panic!("case {case:?}: no <{member}> on a network card"));
    text.parse()
        .unwrap_or_else(|_| panic!("case {case:?}: <{member}> must be a number, got {text:?}"))
}
