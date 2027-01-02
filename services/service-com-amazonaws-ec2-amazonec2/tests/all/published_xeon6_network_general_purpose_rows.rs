// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the general purpose family built for the NETWORK on the
//! eighth generation Intel host, driven over the wire the service speaks through the shared
//! `super::ec2_query` harness.
//!
//! The rules under test:
//!
//! 1. EVERY hardware member of an instance type is the published row of THAT type, held in the
//!    catalog — the four EBS-optimized figures and the volumes it holds attached, the network
//!    column of the instance and the Gigabit pair of each of its cards, the interfaces it attaches
//!    and the addresses each of those carries, the ENA queue counts of its adapter, its Elastic
//!    Fabric Adapters, the idle timeout its connection tracking applies and the frequency its
//!    processor sustains. None of them is a function of the size multiplier in the name: no
//!    multiplier applied to one row yields another, and a family's row at a width is not its
//!    neighbour's.
//! 2. `VCpuInfo$ValidCores` carries the WHOLE list of core counts a type is offered: a size wide
//!    enough to hold more than one of the core groups its host enables at a time publishes every
//!    multiple of that group up to its own count — never the single count its vCPUs divide into —
//!    and a size whose cores are enabled one by one publishes every count up to its own.
//! 3. A size that holds a whole host carries that host's HARDWARE: the network cards its row
//!    publishes, each of them carrying the share of the instance's published column its own
//!    processor socket is given, an Elastic Fabric Adapter per card, and the EBS cards its volumes
//!    are attached to, each carrying an equal share of the type's published EBS figures.
//!
//! The figures are the published rows of this hardware generation — the family's instance-type
//! specification page, the "Amazon EBS optimized instance types" table, "Instance volume limits",
//! "Connection tracking timeouts", the "IP addresses per network interface per instance type"
//! table and the "CPU cores and threads per CPU core per instance type" one — which the catalog
//! holds per type (`crate::state::published_instance_type_facts`). Every table below spans what its
//! rule generalises over: where a size sits on the ladder (the narrowest one, the sizes that burst
//! above their share, the first dedicated one, a quarter of the host, half of it, the whole of it)
//! and the bare metal size against the virtualized one of the same width.

use super::ec2_query::{
    self, assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, reported_instance_type_member, reported_network_cards,
    required_instance_type_member,
};

/// The Region the catalog is read for; a type's published hardware is the same in each.
const REGION: &str = "us-west-2";

/// How close two published Gigabit figures have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// The frequency the processor of this hardware generation sustains, in GHz, which every size of
/// the family publishes.
const SUSTAINED_GHZ: f64 = 3.9;

/// The network bandwidth, in Gbps, of the whole host this family is carved out of, which the size
/// that holds it publishes as its own column.
const WHOLE_HOST_GBPS: f64 = 600.0;

/// And the bandwidth ONE network card of such a size carries: that host's cards are one per
/// processor socket, so each carries the half of the instance's column its own socket is given —
/// the whole share the single-card size that holds HALF the host carries.
const PER_CARD_GBPS: f64 = WHOLE_HOST_GBPS / 2.0;

/// One published row of the family: the members AWS publishes for one of its instance types.
struct Row {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    /// The type the row is about.
    instance_type: &'static str,
    /// `(sustained Mbps, sustained IOPS, the Mbps it reaches, the IOPS it reaches)`.
    ebs: (f64, f64, f64, f64),
    /// `EbsInfo$MaximumEbsAttachments` and `$AttachmentLimitType`.
    attachments: &'static str,
    limit_type: &'static str,
    /// `NetworkInfo$NetworkPerformance`, and the Gigabit pair each of the type's cards carries.
    performance: &'static str,
    bandwidth_gbps: (f64, f64),
    /// `NetworkInfo$MaximumNetworkInterfaces` and `$Ipv4AddressesPerInterface`.
    interfaces: &'static str,
    addresses: &'static str,
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`, `$MaximumEnaQueueCount` and
    /// `$MaximumEnaQueueCountPerInterface`.
    queues: (&'static str, &'static str, &'static str),
    /// Whether the type is offered an Elastic Fabric Adapter.
    efa: &'static str,
}

/// The published rows of the family, one per size of its ladder.
///
/// The narrowest sizes sustain their share of the host's 600 Gigabit and burst to the published
/// ceiling of their own row; from the `8xlarge` up the share is dedicated, and the `96xlarge` holds
/// the host. The EBS rows are that host's: 650 Mbps and 3,600 IOPS at the narrowest size, then
/// 1,250 Mbps and 5,000 IOPS per `xlarge` of width, a baseline the sizes below the `8xlarge` burst
/// above up to 10,000 Mbps and 40,000 IOPS.
const ROWS: &[Row] = &[
    Row {
        case: "the narrowest size, which bursts above the share it sustains",
        instance_type: "m8in.large",
        ebs: (650.0, 3_600.0, 10_000.0, 40_000.0),
        attachments: "32",
        limit_type: "dedicated",
        performance: "Up to 25 Gigabit",
        bandwidth_gbps: (3.125, 25.0),
        interfaces: "4",
        addresses: "20",
        queues: ("2", "8", "2"),
        efa: "false",
    },
    Row {
        case: "the size above it, whose row publishes a higher ceiling",
        instance_type: "m8in.xlarge",
        ebs: (1_250.0, 6_000.0, 10_000.0, 40_000.0),
        attachments: "32",
        limit_type: "dedicated",
        performance: "Up to 30 Gigabit",
        bandwidth_gbps: (6.25, 30.0),
        interfaces: "4",
        addresses: "30",
        queues: ("4", "16", "4"),
        efa: "false",
    },
    Row {
        case: "a burst size whose share is a fraction of the ceiling it reaches",
        instance_type: "m8in.2xlarge",
        ebs: (2_500.0, 12_000.0, 10_000.0, 40_000.0),
        attachments: "32",
        limit_type: "dedicated",
        performance: "Up to 40 Gigabit",
        bandwidth_gbps: (12.5, 40.0),
        interfaces: "4",
        addresses: "30",
        queues: ("8", "32", "8"),
        efa: "false",
    },
    Row {
        case: "the widest burst size, whose share is half the ceiling",
        instance_type: "m8in.4xlarge",
        ebs: (5_000.0, 20_000.0, 10_000.0, 40_000.0),
        attachments: "32",
        limit_type: "dedicated",
        performance: "Up to 50 Gigabit",
        bandwidth_gbps: (25.0, 50.0),
        interfaces: "8",
        addresses: "50",
        queues: ("8", "64", "16"),
        efa: "false",
    },
    Row {
        case: "the first size whose share of both allocations is dedicated",
        instance_type: "m8in.8xlarge",
        ebs: (10_000.0, 40_000.0, 10_000.0, 40_000.0),
        attachments: "32",
        limit_type: "dedicated",
        performance: "50 Gigabit",
        bandwidth_gbps: (50.0, 50.0),
        interfaces: "8",
        addresses: "50",
        queues: ("16", "128", "32"),
        efa: "false",
    },
    Row {
        case: "a wider dedicated size, which attaches more interfaces than its step of the ladder",
        instance_type: "m8in.12xlarge",
        ebs: (15_000.0, 60_000.0, 15_000.0, 60_000.0),
        attachments: "32",
        limit_type: "dedicated",
        performance: "75 Gigabit",
        bandwidth_gbps: (75.0, 75.0),
        interfaces: "12",
        addresses: "50",
        queues: ("16", "192", "64"),
        efa: "false",
    },
    Row {
        case: "the size whose row publishes the host's own address allowance",
        instance_type: "m8in.16xlarge",
        ebs: (20_000.0, 80_000.0, 20_000.0, 80_000.0),
        attachments: "48",
        limit_type: "dedicated",
        performance: "100 Gigabit",
        bandwidth_gbps: (100.0, 100.0),
        interfaces: "16",
        addresses: "64",
        queues: ("16", "256", "64"),
        efa: "false",
    },
    Row {
        case: "a quarter of the host, whose row publishes more volumes",
        instance_type: "m8in.24xlarge",
        ebs: (30_000.0, 120_000.0, 30_000.0, 120_000.0),
        attachments: "64",
        limit_type: "dedicated",
        performance: "150 Gigabit",
        bandwidth_gbps: (150.0, 150.0),
        interfaces: "16",
        addresses: "64",
        queues: ("16", "256", "128"),
        efa: "false",
    },
    Row {
        case: "a third of the host, on the step of the volume ladder below its ceiling",
        instance_type: "m8in.32xlarge",
        ebs: (40_000.0, 160_000.0, 40_000.0, 160_000.0),
        attachments: "88",
        limit_type: "dedicated",
        performance: "200 Gigabit",
        bandwidth_gbps: (200.0, 200.0),
        interfaces: "16",
        addresses: "64",
        queues: ("32", "512", "128"),
        efa: "false",
    },
    Row {
        case: "half the host, the narrowest size offered an Elastic Fabric Adapter",
        instance_type: "m8in.48xlarge",
        ebs: (60_000.0, 240_000.0, 60_000.0, 240_000.0),
        attachments: "128",
        limit_type: "dedicated",
        performance: "300 Gigabit",
        bandwidth_gbps: (300.0, 300.0),
        interfaces: "24",
        addresses: "64",
        queues: ("32", "768", "128"),
        efa: "true",
    },
    Row {
        case: "the virtualized size that holds the whole host",
        instance_type: "m8in.96xlarge",
        ebs: (120_000.0, 480_000.0, 120_000.0, 480_000.0),
        attachments: "128",
        limit_type: "dedicated",
        performance: "600 Gigabit",
        // Its two cards are one per processor socket, so each carries the half of the instance's
        // published column its own socket is given — and holds the queues of the adapter that card
        // IS, which is the figure the single-card size of half this host publishes.
        bandwidth_gbps: (PER_CARD_GBPS, PER_CARD_GBPS),
        interfaces: "24",
        addresses: "64",
        queues: ("32", "768", "128"),
        efa: "true",
    },
    Row {
        case: "the bare metal size of half the host, which shares its attachment pool",
        instance_type: "m8in.metal-48xl",
        ebs: (60_000.0, 240_000.0, 60_000.0, 240_000.0),
        attachments: "128",
        limit_type: "shared",
        performance: "300 Gigabit",
        bandwidth_gbps: (300.0, 300.0),
        interfaces: "24",
        addresses: "64",
        queues: ("32", "768", "128"),
        efa: "true",
    },
    Row {
        case: "the bare metal size of the whole host",
        instance_type: "m8in.metal-96xl",
        ebs: (120_000.0, 480_000.0, 120_000.0, 480_000.0),
        attachments: "128",
        limit_type: "shared",
        performance: "600 Gigabit",
        bandwidth_gbps: (PER_CARD_GBPS, PER_CARD_GBPS),
        interfaces: "24",
        addresses: "64",
        queues: ("32", "768", "128"),
        efa: "true",
    },
];

/// Rule 1: each size serves the published figures of its own row — in both EBS units, as the text
/// of its network column and as the Gigabit pair its card carries, and as the interface, address
/// and queue counts of its adapter.
#[tokio::test]
async fn a_published_row_serves_the_hardware_of_its_own_type() {
    let (router, _engine) = ec2_query::emulator();
    for row in ROWS {
        let case = row.case;
        let instance_type = row.instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
        let (default_queues, queues_per_card, queues_per_interface) = row.queues;
        for (path, expected) in [
            (vec!["ebsInfo", "maximumEbsAttachments"], row.attachments),
            (vec!["ebsInfo", "attachmentLimitType"], row.limit_type),
            (vec!["networkInfo", "networkPerformance"], row.performance),
            (vec!["networkInfo", "maximumNetworkInterfaces"], row.interfaces),
            (vec!["networkInfo", "ipv4AddressesPerInterface"], row.addresses),
            // The published allowance is ONE figure: an interface of a type that supports IPv6
            // carries as many IPv6 addresses as it carries private IPv4 ones.
            (vec!["networkInfo", "ipv6AddressesPerInterface"], row.addresses),
            (vec!["networkInfo", "efaSupported"], row.efa),
            (
                vec![
                    "networkInfo",
                    "networkCards",
                    "item",
                    "defaultEnaQueueCountPerInterface",
                ],
                default_queues,
            ),
            (
                vec!["networkInfo", "networkCards", "item", "maximumEnaQueueCount"],
                queues_per_card,
            ),
            (
                vec![
                    "networkInfo",
                    "networkCards",
                    "item",
                    "maximumEnaQueueCountPerInterface",
                ],
                queues_per_interface,
            ),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported,
                expected,
                "case {case:?}: expected {instance_type} to report {} {expected:?}, got \
                 {reported:?}",
                path.join("/")
            );
        }
        let (baseline_gbps, peak_gbps) = row.bandwidth_gbps;
        for (member, expected) in [
            ("baselineBandwidthInGbps", baseline_gbps),
            ("peakBandwidthInGbps", peak_gbps),
        ] {
            let path = ["networkInfo", "networkCards", "item", member];
            let actual = instance_type_member_number(case, &body, &path);
            assert!(
                (actual - expected).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected a card of {instance_type} to report {member} {expected}, \
                 got {actual}"
            );
        }
    }
}

/// Rule 1, second half: the facts this hardware generation publishes for every size of the family
/// — the idle timeout its connection tracking applies to an established TCP connection, the
/// frequency its processor sustains, that it carries no local PTP hardware clock, that the packets
/// of a session cannot be copied under its guest and that it takes no interface attachment from a
/// secondary network, so no private address at all is available on one.
#[tokio::test]
async fn the_generation_facts_are_published_for_every_size() {
    let (router, _engine) = ec2_query::emulator();
    for row in ROWS {
        let case = row.case;
        let instance_type = row.instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (path, expected) in [
            (
                vec![
                    "networkInfo",
                    "connectionTrackingConfiguration",
                    "defaultTcpEstablishedTimeout",
                ],
                "350",
            ),
            (vec!["phcSupport"], "unsupported"),
            (vec!["networkInfo", "trafficMirroringSupport"], "unsupported"),
            (vec!["networkInfo", "secondaryNetworkSupported"], "false"),
            (
                vec!["networkInfo", "ipv4AddressesPerSecondaryInterface"],
                "0",
            ),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported,
                expected,
                "case {case:?}: expected {instance_type} to report {} {expected:?}, got \
                 {reported:?}",
                path.join("/")
            );
        }
        // The frequency the host's processor sustains, read as the number it is.
        let path = ["processorInfo", "sustainedClockSpeedInGhz"];
        let actual = instance_type_member_number(case, &body, &path);
        assert!(
            (actual - SUSTAINED_GHZ).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected {instance_type} to report sustainedClockSpeedInGhz \
             {SUSTAINED_GHZ}, got {actual}"
        );
    }
}

/// Rule 2: the whole published list of core counts, which is a fact of the groups the type's host
/// enables its cores in — pairs from two pairs up on the sizes that hold a quarter of it or more,
/// threes from two groups on the size that holds half of it and sixes on the one that holds all of
/// it, both of the host's processor sockets being behind that last step — while a narrower size
/// publishes every count up to its own.
#[tokio::test]
async fn valid_cores_carry_every_count_the_type_is_offered() {
    /// One case: the type, the cores it defaults to, and the group its host enables at a time.
    struct CoreRow {
        case: &'static str,
        instance_type: &'static str,
        cores: i64,
        group: i64,
    }

    let (router, _engine) = ec2_query::emulator();
    let rows: [CoreRow; 6] = [
        CoreRow {
            case: "a size whose cores are enabled one by one",
            instance_type: "m8in.4xlarge",
            cores: 8,
            group: 1,
        },
        CoreRow {
            case: "the widest size whose cores are enabled one by one",
            instance_type: "m8in.16xlarge",
            cores: 32,
            group: 1,
        },
        CoreRow {
            case: "a quarter of the host, whose cores are enabled in pairs",
            instance_type: "m8in.24xlarge",
            cores: 48,
            group: 2,
        },
        CoreRow {
            case: "a third of the host, on the same pairs",
            instance_type: "m8in.32xlarge",
            cores: 64,
            group: 2,
        },
        CoreRow {
            case: "half the host, whose cores are enabled in threes",
            instance_type: "m8in.48xlarge",
            cores: 96,
            group: 3,
        },
        CoreRow {
            case: "the whole host, whose cores sit on both sockets and are enabled in sixes",
            instance_type: "m8in.96xlarge",
            cores: 192,
            group: 6,
        },
    ];
    for row in rows {
        let case = row.case;
        let instance_type = row.instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        // Every multiple of the group up to the type's own cores, the list starting at two groups
        // where the group is more than one core: no size publishes a single group on its own.
        let first = if row.group == 1 { 1 } else { row.group * 2 };
        let expected: Vec<String> = (1..=row.cores)
            .filter(|count| count % row.group == 0 && *count >= first)
            .map(|count| count.to_string())
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish every core count its groups of {} \
             offer up to {}, got {reported:?}",
            row.group, row.cores
        );
        assert!(
            reported.len() > 1,
            "case {case:?}: expected {instance_type} to publish a LIST of core counts, got \
             {reported:?}"
        );
    }
}

/// Rule 3: a size that holds the whole host carries the host's cards — one network card per
/// processor socket, each the instance's own adapter rather than a share of it and each offered an
/// Elastic Fabric Adapter, and the EBS cards its volumes are attached to, each carrying an equal
/// share of the type's published figures — which holds for the bare metal size of that width as
/// much as for the virtualized one, a bare metal size BEING its host. A size that holds half the
/// host carries one card of each kind.
#[tokio::test]
async fn a_whole_host_size_carries_the_cards_its_row_publishes() {
    let (router, _engine) = ec2_query::emulator();
    for (case, instance_type) in [
        (
            "the virtualized size that holds the whole host",
            "m8in.96xlarge",
        ),
        ("the bare metal size of that width", "m8in.metal-96xl"),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (path, expected) in [
            (vec!["networkInfo", "maximumNetworkCards"], "2"),
            (vec!["networkInfo", "efaInfo", "maximumEfaInterfaces"], "2"),
            (vec!["ebsInfo", "maximumEbsCards"], "2"),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported,
                expected,
                "case {case:?}: expected {instance_type} to report {} {expected:?}, got \
                 {reported:?}",
                path.join("/")
            );
        }
        let cards = reported_network_cards(case, &body);
        assert_eq!(
            cards.len(),
            2,
            "case {case:?}: expected {instance_type} to report two network cards, got {cards:?}"
        );
        for (index, card) in cards.iter().enumerate() {
            let reported = card.get("networkCardIndex").map(String::as_str);
            assert_eq!(
                reported,
                Some(index.to_string().as_str()),
                "case {case:?}: expected the cards of {instance_type} to be reported in index \
                 order, got {cards:?}"
            );
            let baseline = card
                .get("baselineBandwidthInGbps")
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a card reported no bandwidth, got {cards:?}")
                })
                .parse::<f64>()
                .unwrap_or_else(|_| {
                    panic!("case {case:?}: a card's bandwidth must be a number, got {cards:?}")
                });
            assert!(
                (baseline - PER_CARD_GBPS).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected each card of {instance_type} to carry the \
                 {PER_CARD_GBPS} Gigabit its own processor socket is given out of the instance's \
                 {WHOLE_HOST_GBPS}, got {baseline}"
            );
        }
        // Each EBS card carries an equal share of the type's published EBS figures.
        for (member, expected) in [
            ("baselineBandwidthInMbps", "60000"),
            ("baselineIops", "240000"),
            ("maximumBandwidthInMbps", "60000"),
            ("maximumIops", "240000"),
        ] {
            let path = ["ebsInfo", "ebsCardSet", "item", member];
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected an EBS card of {instance_type} to report {member} \
                 {expected:?}, got {reported:?}"
            );
        }
    }

    // The sizes that hold HALF the host carry one card of each kind, so the pairs above are a
    // published fact of the whole-host width rather than of the family.
    for (case, instance_type) in [
        ("half the host", "m8in.48xlarge"),
        ("the bare metal size of half the host", "m8in.metal-48xl"),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (path, member) in [
            (
                vec!["networkInfo", "maximumNetworkCards"],
                "maximumNetworkCards",
            ),
            (
                vec!["networkInfo", "efaInfo", "maximumEfaInterfaces"],
                "maximumEfaInterfaces",
            ),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, "1",
                "case {case:?}: expected {instance_type} to report {member} \"1\", got {reported:?}"
            );
        }
        let reported = reported_instance_type_member(case, &body, &["ebsInfo", "maximumEbsCards"]);
        assert_eq!(
            reported, None,
            "case {case:?}: expected {instance_type} to publish no EBS cards of its own, got \
             {reported:?}"
        );
    }
}
