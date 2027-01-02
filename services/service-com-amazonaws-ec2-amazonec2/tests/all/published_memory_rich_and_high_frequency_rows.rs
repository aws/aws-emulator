// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the MEMORY-RICH families of the eighth generation — the
//! AWS Graviton4 one and the Intel Xeon 6 one — for the high frequency family with local NVMe
//! devices, and for the NETWORK CARDS of the Xeon 6 network optimized sizes whose host carries its
//! bandwidth on one card per processor socket, driven over the wire the service speaks (`ec2Query`,
//! an `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! THE RULE: every member `DescribeInstanceTypes` reports about an instance type is the figure AWS
//! PUBLISHES for that type, served from the catalog's stored row, and never a function of the
//! family letters and the size multiplier in its NAME. Two readings of that rule are what these
//! tables hold to:
//!
//! * a member of a NETWORK CARD (`NetworkCardInfo$BaselineBandwidthInGbps`,
//!   `$PeakBandwidthInGbps`, `$NetworkPerformance`, `$MaximumEnaQueueCount`) is the figure
//!   published for ONE CARD of the type — which a type whose cards are one per processor socket
//!   publishes below the instance's own column — rather than the instance's total copied onto every
//!   card, while `NetworkInfo$NetworkPerformance` names what the whole instance is given;
//! * every other per-type member (the four EBS figures and the two readings of each, the volume
//!   limit and its kind, the network column, the interfaces a size attaches and the addresses one
//!   of them takes, the local devices it carries, its processor's sustained frequency, the core
//!   counts it can be configured with and the host features it is offered) is the row's own.
//!
//! The tables span what the rule generalises over: three families on three hardware generations,
//! each read at several widths of its host (the narrowest size, the first size whose share is
//! dedicated, a middle rung, the widest virtualized size and a bare metal one), and, for the cards,
//! both a size whose two cards each carry half its column and a size of the same host whose single
//! card carries all of it. The figures are the ones AWS states for each type on its family's
//! instance-type specification page, in the "Amazon EBS optimized instance types", "Instance volume
//! limits", "IP addresses per network interface per instance type", "Connection tracking timeouts"
//! and "CPU cores and threads per CPU core per instance type" tables.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, reported_instance_type_member, reported_network_cards,
    required_instance_type_member,
};

/// The Region every call here is signed for; an instance type is a fact of the catalog, the same
/// in each.
const REGION: &str = "us-east-1";

/// The body `DescribeInstanceTypes` answers for exactly one instance type.
async fn described(case: &str, router: &MultiServiceRouter, instance_type: &str) -> String {
    described_instance_type(case, router, REGION, instance_type).await
}

/// The published network CARD row of one instance type: how many cards its interfaces are attached
/// to, the column the instance publishes for itself, and the column and figures ONE of those cards
/// publishes.
struct CardRow {
    /// `m8in.96xlarge` and the like.
    instance_type: &'static str,
    /// `NetworkInfo$MaximumNetworkCards`.
    cards: usize,
    /// `NetworkInfo$NetworkPerformance` — what the whole instance is given.
    performance: &'static str,
    /// `NetworkCardInfo$NetworkPerformance` — what ONE of its cards carries.
    card_performance: &'static str,
    /// `NetworkCardInfo$BaselineBandwidthInGbps` and `$PeakBandwidthInGbps` of that card.
    card_gbps: f64,
    /// `NetworkCardInfo$MaximumEnaQueueCount` — the queues that one card holds.
    card_queues: i64,
}

/// The published card rows of the eighth generation Intel network optimized host: the sizes that
/// hold the WHOLE host carry its 600 Gigabit on one card per processor socket, each card carrying
/// and naming the 300 its own socket is given and holding that socket's share of the adapter's
/// queues, while the size that holds HALF the host carries its whole 300 Gigabit column on a single
/// card. The memory optimized family on the same host is read beside the general purpose and
/// compute optimized ones: one host, one published figure per card at each width.
const CARD_ROWS: [CardRow; 5] = [
    CardRow {
        instance_type: "m8in.96xlarge",
        cards: 2,
        performance: "600 Gigabit",
        card_performance: "300 Gigabit",
        card_gbps: 300.0,
        card_queues: 768,
    },
    CardRow {
        instance_type: "m8in.metal-96xl",
        cards: 2,
        performance: "600 Gigabit",
        card_performance: "300 Gigabit",
        card_gbps: 300.0,
        card_queues: 768,
    },
    CardRow {
        instance_type: "c8in.96xlarge",
        cards: 2,
        performance: "600 Gigabit",
        card_performance: "300 Gigabit",
        card_gbps: 300.0,
        card_queues: 768,
    },
    CardRow {
        instance_type: "r8idn.96xlarge",
        cards: 2,
        performance: "600 Gigabit",
        card_performance: "300 Gigabit",
        card_gbps: 300.0,
        card_queues: 768,
    },
    // Half the host on ONE card: here the card's column and the instance's are the same figure,
    // which is what makes the reading above a per-CARD fact rather than a halving of every type.
    CardRow {
        instance_type: "m8in.metal-48xl",
        cards: 1,
        performance: "300 Gigabit",
        card_performance: "300 Gigabit",
        card_gbps: 300.0,
        card_queues: 768,
    },
];

/// Rule: a member of a network card is the published figure of ONE CARD — so EVERY card of a
/// multi-card type reports that figure and the instance's own column reports what its cards carry
/// together, rather than the instance's total being copied onto each card.
#[tokio::test]
async fn per_card_members_are_the_published_figures_of_one_card() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in CARD_ROWS {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
        let reported = required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            reported, row.performance,
            "case {case:?}: expected the instance's networkPerformance {:?}, got {reported:?}",
            row.performance
        );
        let reported =
            instance_type_member_number(case, &body, &["networkInfo", "maximumNetworkCards"]) as usize;
        assert_eq!(
            reported, row.cards,
            "case {case:?}: expected maximumNetworkCards {}, got {reported}",
            row.cards
        );
        let cards = reported_network_cards(case, &body);
        assert_eq!(
            cards.len(),
            row.cards,
            "case {case:?}: expected {} reported networkCards, got {}",
            row.cards,
            cards.len()
        );
        for (index, card) in cards.iter().enumerate() {
            let read = |member: &str| -> String {
                card.get(member).cloned().unwrap_or_else(|| {
                    panic!("case {case:?}: card {index} reported no {member}, got {card:?}")
                })
            };
            let reported = read("networkPerformance");
            assert_eq!(
                reported, row.card_performance,
                "case {case:?}: expected card {index} to name {:?}, got {reported:?}",
                row.card_performance
            );
            for member in ["baselineBandwidthInGbps", "peakBandwidthInGbps"] {
                let text = read(member);
                let reported: f64 = text.parse().unwrap_or_else(|_| {
                    panic!("case {case:?}: card {index} {member} must be a number, got {text:?}")
                });
                assert!(
                    (reported - row.card_gbps).abs() < 0.001,
                    "case {case:?}: expected card {index} {member} {}, got {reported}",
                    row.card_gbps
                );
            }
            let text = read("maximumEnaQueueCount");
            let reported: i64 = text.parse().unwrap_or_else(|_| {
                panic!("case {case:?}: card {index} maximumEnaQueueCount must be a number, got {text:?}")
            });
            assert_eq!(
                reported, row.card_queues,
                "case {case:?}: expected card {index} to hold {} queues, got {reported}",
                row.card_queues
            );
        }
    }
}

/// The published EBS row of one instance type: the four figures of its row of "Amazon EBS
/// optimized instance types", how many volumes it holds attached, and whether that limit is the
/// volumes' own.
struct EbsRow {
    /// `x8g.12xlarge` and the like.
    instance_type: &'static str,
    /// `(sustained Mbps, sustained IOPS, the Mbps it reaches, the IOPS it reaches)`.
    ebs: (f64, f64, f64, f64),
    /// `EbsInfo$MaximumEbsAttachments`.
    attachments: i64,
    /// `EbsInfo$AttachmentLimitType`.
    limit_type: &'static str,
}

/// The published EBS rows: the Graviton4 memory-rich ladder, whose narrow sizes burst to the
/// host's 10,000 Mbps and whose volumes are attached to hardware of their own, the plain Xeon 6
/// ladder at 1,250 Mbps and 5,000 IOPS per `xlarge`, and the high frequency family, whose volumes
/// come out of the pool it shares with its interfaces and its local devices.
const EBS_ROWS: [EbsRow; 12] = [
    EbsRow {
        instance_type: "x8g.medium",
        ebs: (315.0, 2_500.0, 10_000.0, 40_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "x8g.12xlarge",
        ebs: (15_000.0, 60_000.0, 15_000.0, 60_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "x8g.16xlarge",
        ebs: (20_000.0, 80_000.0, 20_000.0, 80_000.0),
        attachments: 48,
        limit_type: "dedicated",
    },
    // A bare metal size reports the volumes its HOST's own pool leaves rather than a rung of the
    // ladder the virtualized sizes climb.
    EbsRow {
        instance_type: "x8g.metal-48xl",
        ebs: (40_000.0, 240_000.0, 40_000.0, 240_000.0),
        attachments: 79,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "x8i.large",
        ebs: (650.0, 3_600.0, 10_000.0, 40_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "x8i.12xlarge",
        ebs: (15_000.0, 60_000.0, 15_000.0, 60_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "x8i.32xlarge",
        ebs: (40_000.0, 160_000.0, 40_000.0, 160_000.0),
        // The step of the published limit ladder between the 64 the size below carries and the 128
        // the wider sizes do.
        attachments: 88,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "x8i.96xlarge",
        ebs: (80_000.0, 480_000.0, 80_000.0, 480_000.0),
        attachments: 128,
        limit_type: "dedicated",
    },
    // The high frequency family's volumes share one attachment total with its interfaces and its
    // local NVMe devices, so every size reports the `shared` kind of limit.
    EbsRow {
        instance_type: "z1d.large",
        ebs: (800.0, 3_333.0, 3_170.0, 13_333.0),
        attachments: 26,
        limit_type: "shared",
    },
    EbsRow {
        instance_type: "z1d.3xlarge",
        ebs: (4_750.0, 20_000.0, 4_750.0, 20_000.0),
        attachments: 26,
        limit_type: "shared",
    },
    EbsRow {
        instance_type: "z1d.12xlarge",
        ebs: (19_000.0, 80_000.0, 19_000.0, 80_000.0),
        // Two local devices take two of the pool's attachments, which is what leaves this size one
        // fewer volume than the sizes carrying a single device.
        attachments: 25,
        limit_type: "shared",
    },
    EbsRow {
        instance_type: "z1d.metal",
        ebs: (19_000.0, 80_000.0, 19_000.0, 80_000.0),
        // A bare metal instance's local devices are its own hardware and draw nothing from the
        // pool, which is the whole host's rather than a guest's share of it.
        attachments: 31,
        limit_type: "shared",
    },
];

/// Rule: the EBS performance, the volume limit and the kind of that limit are the published facts
/// of the type, so a size below its family's dedicated share reports the baseline it sustains with
/// the ceiling it bursts to, and a size whose volumes are attached to EBS hardware of its own
/// reports the `dedicated` kind.
#[tokio::test]
async fn published_ebs_rows_are_the_figures_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in EBS_ROWS {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
        let reported =
            instance_type_member_number(case, &body, &["ebsInfo", "maximumEbsAttachments"]) as i64;
        assert_eq!(
            reported, row.attachments,
            "case {case:?}: expected maximumEbsAttachments {}, got {reported}",
            row.attachments
        );
        let reported = required_instance_type_member(case, &body, &["ebsInfo", "attachmentLimitType"]);
        assert_eq!(
            reported, row.limit_type,
            "case {case:?}: expected attachmentLimitType {:?}, got {reported:?}",
            row.limit_type
        );
    }
}

/// The published network row of one instance type: the text of its "Network performance" column and
/// the Gbps figures its card carries, beside the interfaces it attaches and the private IPv4
/// addresses one of them holds.
struct NetworkRow {
    /// `z1d.3xlarge` and the like.
    instance_type: &'static str,
    /// `NetworkInfo$NetworkPerformance`.
    performance: &'static str,
    /// `NetworkCardInfo$BaselineBandwidthInGbps` of its one card.
    card_baseline: f64,
    /// `NetworkCardInfo$PeakBandwidthInGbps` of the same card.
    card_peak: f64,
    /// `NetworkInfo$MaximumNetworkInterfaces`.
    interfaces: i64,
    /// `NetworkInfo$Ipv4AddressesPerInterface`, which is also the IPv6 addresses one holds.
    addresses: i64,
}

/// The published network rows: sizes that burst above the share they sustain, sizes whose share is
/// dedicated, and the widest sizes of each host.
const NETWORK_ROWS: [NetworkRow; 9] = [
    NetworkRow {
        instance_type: "x8g.medium",
        performance: "Up to 12.5 Gigabit",
        card_baseline: 0.52,
        card_peak: 12.5,
        // The narrowest size takes two interfaces of four addresses, which its step of the size
        // ladder does not give it.
        interfaces: 2,
        addresses: 4,
    },
    NetworkRow {
        instance_type: "x8g.8xlarge",
        performance: "15 Gigabit",
        card_baseline: 15.0,
        card_peak: 15.0,
        interfaces: 8,
        addresses: 30,
    },
    NetworkRow {
        instance_type: "x8g.48xlarge",
        performance: "50 Gigabit",
        card_baseline: 50.0,
        card_peak: 50.0,
        interfaces: 15,
        addresses: 50,
    },
    NetworkRow {
        instance_type: "x8i.large",
        performance: "Up to 12.5 Gigabit",
        card_baseline: 0.937,
        card_peak: 12.5,
        interfaces: 3,
        addresses: 20,
    },
    NetworkRow {
        instance_type: "x8i.12xlarge",
        performance: "22.5 Gigabit",
        card_baseline: 22.5,
        card_peak: 22.5,
        interfaces: 12,
        addresses: 50,
    },
    // The width between half the host and all of it, whose published rung is neither the 75 the
    // half-host size carries nor the 100 of the whole host.
    NetworkRow {
        instance_type: "x8i.64xlarge",
        performance: "80 Gigabit",
        card_baseline: 80.0,
        card_peak: 80.0,
        interfaces: 24,
        addresses: 64,
    },
    NetworkRow {
        instance_type: "z1d.3xlarge",
        performance: "Up to 10 Gigabit",
        card_baseline: 5.0,
        card_peak: 10.0,
        interfaces: 8,
        addresses: 30,
    },
    NetworkRow {
        instance_type: "z1d.6xlarge",
        performance: "12 Gigabit",
        card_baseline: 12.0,
        card_peak: 12.0,
        interfaces: 8,
        addresses: 30,
    },
    NetworkRow {
        instance_type: "z1d.12xlarge",
        performance: "25 Gigabit",
        card_baseline: 25.0,
        card_peak: 25.0,
        interfaces: 15,
        addresses: 50,
    },
];

/// Rule: the network column a type publishes, the figures its card carries and the interfaces and
/// addresses it holds are the published facts of THAT type, none of them a share of its host
/// computed from its vCPUs.
#[tokio::test]
async fn published_network_rows_are_the_figures_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in NETWORK_ROWS {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
        let reported = required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            reported, row.performance,
            "case {case:?}: expected networkPerformance {:?}, got {reported:?}",
            row.performance
        );
        for (member, expected) in [
            ("baselineBandwidthInGbps", row.card_baseline),
            ("peakBandwidthInGbps", row.card_peak),
        ] {
            let reported = instance_type_member_number(
                case,
                &body,
                &["networkInfo", "networkCards", "item", member],
            );
            assert!(
                (reported - expected).abs() < 0.001,
                "case {case:?}: expected the card's {member} {expected}, got {reported}"
            );
        }
        for (path, expected) in [
            (
                vec!["networkInfo", "maximumNetworkInterfaces"],
                row.interfaces,
            ),
            (
                vec!["networkInfo", "ipv4AddressesPerInterface"],
                row.addresses,
            ),
            (
                vec!["networkInfo", "ipv6AddressesPerInterface"],
                row.addresses,
            ),
        ] {
            let reported = instance_type_member_number(case, &body, &path) as i64;
            assert_eq!(
                reported,
                expected,
                "case {case:?}: expected {} {expected}, got {reported}",
                path.join("/")
            );
        }
    }
}

/// The published capability row of one instance type: its processor's sustained all-core frequency,
/// whether an instance of it is migrated on a user-initiated reboot, whether it carries a local PTP
/// hardware clock, and the idle timeout its connection tracking applies to an established TCP
/// connection.
struct CapabilityRow {
    /// `z1d.6xlarge` and the like.
    instance_type: &'static str,
    /// `ProcessorInfo$SustainedClockSpeedInGhz`.
    sustained_ghz: f64,
    /// `InstanceTypeInfo$RebootMigrationSupport`.
    reboot_migration: &'static str,
    /// `InstanceTypeInfo$PhcSupport`.
    phc: &'static str,
    /// `NetworkInfo$ConnectionTrackingConfiguration$DefaultTcpEstablishedTimeout`, in seconds.
    tcp_established_timeout: i64,
}

/// The published capability rows: the high frequency family, whose 4.0 GHz part is the whole point
/// of it and whose hardware generation has neither reboot migration nor a PTP clock; the Graviton4
/// memory-rich family, whose bare metal sizes are offered both; and the Xeon 6 memory-rich one,
/// which holds an established connection for a fraction of the time the earlier hardware does.
const CAPABILITY_ROWS: [CapabilityRow; 6] = [
    CapabilityRow {
        instance_type: "z1d.large",
        sustained_ghz: 4.0,
        reboot_migration: "unsupported",
        phc: "unsupported",
        // The timeout of the hardware generations before the newest, which this family's row does
        // not change.
        tcp_established_timeout: 432_000,
    },
    CapabilityRow {
        instance_type: "z1d.6xlarge",
        sustained_ghz: 4.0,
        reboot_migration: "unsupported",
        phc: "unsupported",
        tcp_established_timeout: 432_000,
    },
    CapabilityRow {
        instance_type: "x8g.12xlarge",
        sustained_ghz: 2.8,
        reboot_migration: "supported",
        phc: "supported",
        tcp_established_timeout: 432_000,
    },
    // The sizes that carry the cores of BOTH processor sockets publish the lower sustained
    // frequency of that part.
    CapabilityRow {
        instance_type: "x8g.48xlarge",
        sustained_ghz: 2.7,
        reboot_migration: "supported",
        phc: "supported",
        tcp_established_timeout: 432_000,
    },
    CapabilityRow {
        instance_type: "x8g.metal-24xl",
        sustained_ghz: 2.8,
        reboot_migration: "supported",
        phc: "supported",
        tcp_established_timeout: 432_000,
    },
    CapabilityRow {
        instance_type: "x8i.24xlarge",
        sustained_ghz: 3.9,
        reboot_migration: "supported",
        phc: "supported",
        tcp_established_timeout: 350,
    },
];

/// Rule: a type's processor frequency and the host features it is offered are published per type,
/// so two families of one size answer differently and none of the answers follows from the
/// generation in the name.
#[tokio::test]
async fn published_capability_rows_are_the_features_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in CAPABILITY_ROWS {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
        let reported = instance_type_member_number(
            case,
            &body,
            &["processorInfo", "sustainedClockSpeedInGhz"],
        );
        assert!(
            (reported - row.sustained_ghz).abs() < 0.001,
            "case {case:?}: expected sustainedClockSpeedInGhz {}, got {reported}",
            row.sustained_ghz
        );
        for (path, expected) in [
            (vec!["rebootMigrationSupport"], row.reboot_migration),
            (vec!["phcSupport"], row.phc),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported,
                expected,
                "case {case:?}: expected {} {expected:?}, got {reported:?}",
                path.join("/")
            );
        }
        let reported = instance_type_member_number(
            case,
            &body,
            &[
                "networkInfo",
                "connectionTrackingConfiguration",
                "defaultTcpEstablishedTimeout",
            ],
        ) as i64;
        assert_eq!(
            reported, row.tcp_established_timeout,
            "case {case:?}: expected defaultTcpEstablishedTimeout {}, got {reported}",
            row.tcp_established_timeout
        );
    }
}

/// The published local store of one instance type: how many devices it carries and how big each one
/// is, which multiply to the total it reports.
const INSTANCE_STORE_ROWS: [(&str, i64, i64); 4] = [
    ("z1d.large", 1, 75),
    ("z1d.3xlarge", 1, 450),
    // Two devices of the host's own size rather than one device of twice it.
    ("z1d.12xlarge", 2, 900),
    ("z1d.metal", 2, 900),
];

/// Rule: the geometry of a type's instance store — the device count and the size of one device — is
/// published per type, so a total is not split into equal parts of a size the derivation picks.
#[tokio::test]
async fn published_instance_store_rows_are_the_devices_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, devices, gb_each) in INSTANCE_STORE_ROWS {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        for (path, expected) in [
            (
                vec!["instanceStorageInfo", "disks", "item", "count"],
                devices,
            ),
            (
                vec!["instanceStorageInfo", "disks", "item", "sizeInGB"],
                gb_each,
            ),
            (
                vec!["instanceStorageInfo", "totalSizeInGB"],
                devices * gb_each,
            ),
        ] {
            let reported = instance_type_member_number(case, &body, &path) as i64;
            assert_eq!(
                reported,
                expected,
                "case {case:?}: expected {} {expected}, got {reported}",
                path.join("/")
            );
        }
    }
}

/// The core counts a size publishes (`VCpuInfo$ValidCores`): a size whose cores are enabled a PAIR
/// at a time publishes the even counts up to its own, one whose cores sit on two processor sockets
/// starts at two per socket, and one whose cores are enabled in wider GROUPS publishes the multiples
/// of its group from twice that group up.
const CORE_COUNT_ROWS: [(&str, &[i64]); 5] = [
    ("z1d.2xlarge", &[2, 4]),
    ("z1d.3xlarge", &[2, 4, 6]),
    ("z1d.12xlarge", &[4, 6, 8]),
    ("x8g.48xlarge", &[4, 6, 8]),
    ("x8i.64xlarge", &[8, 12, 16]),
];

/// Rule: the core counts a type can be configured with are the published ones of its hardware, so a
/// size whose cores are taken two at a time publishes no odd count and one whose cores are enabled
/// in groups publishes the multiples of a group up to its own count.
#[tokio::test]
async fn published_core_counts_are_the_counts_of_the_hardware() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, leading) in CORE_COUNT_ROWS {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let reported: Vec<i64> = reported
            .iter()
            .map(|count| {
                count.parse().unwrap_or_else(|_| {
                    panic!("case {case:?}: a core count must be a number, got {count:?}")
                })
            })
            .collect();
        assert!(
            reported.starts_with(leading),
            "case {case:?}: expected the published counts to start {leading:?}, got {reported:?}"
        );
        let default_cores =
            instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]) as i64;
        assert_eq!(
            reported.last().copied(),
            Some(default_cores),
            "case {case:?}: the published counts end at the size's own {default_cores}, got \
             {reported:?}"
        );
    }
}

/// Rule: a member AWS publishes for one family and not another is served for the first and left
/// ABSENT for the second — the memory-rich hosts' bandwidth can be weighted towards their network
/// or their EBS, while the high frequency family, whose split is fixed, publishes no weighting at
/// all.
#[tokio::test]
async fn bandwidth_weightings_are_served_only_where_the_type_publishes_them() {
    let (router, _engine) = super::ec2_query::emulator();

    for instance_type in ["x8g.medium", "x8g.metal-48xl", "x8i.12xlarge", "x8i.96xlarge"] {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["networkInfo", "bandwidthWeightings"]);
        assert_eq!(
            reported,
            vec![
                "default".to_string(),
                "ebs-1".to_string(),
                "vpc-1".to_string()
            ],
            "case {case:?}: expected the published weightings, got {reported:?}"
        );
    }
    for instance_type in ["z1d.large", "z1d.6xlarge", "z1d.metal"] {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let reported =
            reported_instance_type_member(case, &body, &["networkInfo", "bandwidthWeightings"]);
        assert!(
            reported.is_none(),
            "case {case:?}: a type whose bandwidth split is fixed publishes no weighting, got \
             {reported:?}"
        );
    }
}

/// Pairs of instance types of the SAME size whose published rows disagree, each with the member
/// they disagree on: the sharp edge of the rule, since no function of the size multiplier can
/// answer two ways for one size.
const SAME_SIZE_PAIRS: [(&str, &str, &[&str]); 3] = [
    (
        "x8g.12xlarge",
        "x8i.12xlarge",
        &["networkInfo", "ipv4AddressesPerInterface"],
    ),
    (
        "x8g.12xlarge",
        "x8i.12xlarge",
        &[
            "networkInfo",
            "connectionTrackingConfiguration",
            "defaultTcpEstablishedTimeout",
        ],
    ),
    (
        "x8i.large",
        "z1d.large",
        &["ebsInfo", "ebsOptimizedInfo", "maximumIops"],
    ),
];

/// Rule, the sharp edge: two instance types of ONE size publish different hardware, so the reported
/// figures cannot be a function of the vCPUs the name gives.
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
