// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the AWS Graviton families built around LOCAL NVMe
//! devices whose rows the catalog had to record — the storage optimized families on the newest
//! Graviton hardware, the one whose store is the EXTENDED one its `e` names and the one without
//! that letter, and the memory optimized family with local devices on the Graviton4 host — driven
//! over the wire the service speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST
//! answered with XML; README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULE: `DescribeInstanceTypes` is a published catalog read, so every hardware member it
//! reports about an instance type is the figure AWS publishes FOR THAT TYPE, served from the
//! catalog's stored row, and none of them is computed from the generation or the size suffix of
//! the name: the EBS allocation and the limit and kind of its volume attachments, the geometry of
//! its local store, its network column and the figures its card carries, the queues that card
//! hands an interface and whether their number can be changed at all, the sustained frequency of
//! its processor, the host features it is offered and the core counts it can be configured with.
//! And the SAME rows are what the launch path reads, so a request held to one of those figures is
//! held to the published one.
//!
//! The tables below span what the rule generalises over: three families on two hardware
//! generations, each read at several widths of its host (the narrowest size of its ladder, a size
//! whose share of the host is still a ceiling it bursts to, the first size with a dedicated share,
//! the widest virtualized size and the bare metal sizes), and the members a client sizes its
//! volumes, its networking and its local storage from. Most rows name sizes no report of this
//! defect cited. The figures are the ones AWS states for each type on its family's instance-type
//! specification page and in the "Amazon EBS optimized instance types", "Instance volume limits",
//! "IP addresses per network interface per instance type" and "CPU cores and threads per CPU core
//! per instance type" tables.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    assert_published_ebs, call, described_instance_type, element, error_code, error_message,
    instance_type_member_number, launch_interface, reported_instance_type_list,
    reported_network_cards, required_instance_type_member,
};
use super::wire::param;

/// The Region every call here is signed for: the emulator's own default Region, whose default VPC
/// and subnets a fresh account already holds. The published hardware of an instance type is the
/// same in every Region, so one Region covers the rules.
const REGION: &str = "us-east-1";

/// The image the launches below name; which image an instance would run from has no bearing on
/// the hardware figures its type publishes.
const AMI: &str = "ami-0123456789abcdef0";

/// The error code EC2 answers for a parameter value it cannot serve. The EC2 model declares no
/// error shapes at all, so the code is matched as the wire string the service answers with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// How a LAUNCH words an ENA queue count asked of a type whose queue count cannot be changed —
/// fixed text, with no variable part.
const LAUNCH_TAKES_NO_QUEUE_COUNT: &str = "You cannot specify ENA queue counts if the instance \
                                           type does not support flexible ENA queues";

/// The body `DescribeInstanceTypes` answers for exactly one instance type.
async fn described(case: &str, router: &MultiServiceRouter, instance_type: &str) -> String {
    described_instance_type(case, router, REGION, instance_type).await
}

/// The published EBS row of one instance type: the four figures of its row of "Amazon EBS
/// optimized instance types", how many volumes it holds attached, and whether that limit is the
/// volumes' own.
struct EbsRow {
    /// `i9g.12xlarge` and the like.
    instance_type: &'static str,
    /// `(sustained Mbps, sustained IOPS, the Mbps it reaches, the IOPS it reaches)`.
    ebs: (f64, f64, f64, f64),
    /// `EbsInfo$MaximumEbsAttachments`.
    attachments: i64,
    /// `EbsInfo$AttachmentLimitType`.
    limit_type: &'static str,
}

/// The published EBS rows: three families at 312.5 Mbps and 1,250 IOPS per vCPU, whose narrower
/// sizes burst above the share they sustain while the sizes from a family's dedicated rung up
/// publish one figure both ways, and whose volumes sit on EBS hardware of the type's own at every
/// width, the bare metal sizes included.
const EBS_ROWS: [EbsRow; 13] = [
    EbsRow {
        instance_type: "r8gd.medium",
        // The floor of the family's published table rather than the share one vCPU stands for.
        ebs: (315.0, 2_500.0, 10_000.0, 40_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "r8gd.4xlarge",
        ebs: (5_000.0, 20_000.0, 10_000.0, 40_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "r8gd.12xlarge",
        ebs: (15_000.0, 60_000.0, 15_000.0, 60_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "r8gd.24xlarge",
        ebs: (30_000.0, 120_000.0, 30_000.0, 120_000.0),
        attachments: 64,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "r8gd.48xlarge",
        ebs: (40_000.0, 240_000.0, 40_000.0, 240_000.0),
        attachments: 128,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "r8gd.metal-24xl",
        // Half a host, whose bare metal size holds the attachments of that half.
        ebs: (30_000.0, 120_000.0, 30_000.0, 120_000.0),
        attachments: 39,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "i9g.2xlarge",
        ebs: (2_500.0, 10_000.0, 10_000.0, 40_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "i9g.12xlarge",
        ebs: (15_000.0, 60_000.0, 15_000.0, 60_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "i9g.16xlarge",
        ebs: (20_000.0, 80_000.0, 20_000.0, 80_000.0),
        attachments: 48,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "i9g.metal-48xl",
        ebs: (60_000.0, 240_000.0, 60_000.0, 240_000.0),
        attachments: 79,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "i9ge.xlarge",
        ebs: (1_250.0, 5_000.0, 10_000.0, 40_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "i9ge.18xlarge",
        ebs: (22_500.0, 90_000.0, 22_500.0, 90_000.0),
        attachments: 48,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "i9ge.48xlarge",
        ebs: (60_000.0, 240_000.0, 60_000.0, 240_000.0),
        attachments: 128,
        limit_type: "dedicated",
    },
];

/// Rule: the EBS figures and the volume limit of a type are the published ones of that type, and
/// the kind of that limit says whose hardware the volumes are attached to — never the `shared`
/// pool a Nitro type is otherwise answered with.
#[tokio::test]
async fn published_ebs_rows_are_the_rows_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in EBS_ROWS {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
        let attachments =
            instance_type_member_number(case, &body, &["ebsInfo", "maximumEbsAttachments"]) as i64;
        assert_eq!(
            attachments, row.attachments,
            "case {case:?}: expected maximumEbsAttachments {}, got {attachments}",
            row.attachments
        );
        let limit_type = required_instance_type_member(case, &body, &["ebsInfo", "attachmentLimitType"]);
        assert_eq!(
            limit_type, row.limit_type,
            "case {case:?}: expected attachmentLimitType {:?}, got {limit_type:?}",
            row.limit_type
        );
    }
}

/// The published local store of one type: how many devices it carries and how big each of them
/// is, as `(instance type, devices, GB each)`.
///
/// The three families carry devices of three different sizes, so no function of the size
/// multiplier yields the geometry of one of them: the Graviton4 memory optimized host's 1,900 GB
/// devices and the halves of one its middle rung holds, the newest generation's 5,625 GB devices
/// and the third of one its narrowest size holds, and the extended 7,500 GB device of the family
/// whose `e` names it.
const INSTANCE_STORE_ROWS: [(&str, i64, i64); 11] = [
    ("r8gd.medium", 1, 59),
    ("r8gd.12xlarge", 3, 950),
    ("r8gd.48xlarge", 6, 1_900),
    ("i9g.2xlarge", 1, 1_875),
    ("i9g.12xlarge", 2, 5_625),
    ("i9g.24xlarge", 4, 5_625),
    ("i9g.metal-48xl", 8, 5_625),
    ("i9ge.xlarge", 1, 2_500),
    ("i9ge.3xlarge", 1, 7_500),
    ("i9ge.24xlarge", 8, 7_500),
    ("i9ge.48xlarge", 16, 7_500),
];

/// Rule: the devices of a type's local store are published per type — their count, their size and
/// the total those two come to, which is the product of the published pair and not a figure of
/// its own.
#[tokio::test]
async fn published_instance_store_rows_are_the_devices_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, devices, gb_each) in INSTANCE_STORE_ROWS {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        for (path, expected) in [
            (vec!["instanceStorageInfo", "disks", "item", "count"], devices),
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

/// The published capability row of one instance type: whether the number of its ENA queues can be
/// changed, whether an instance of it is migrated on a user-initiated reboot, whether it carries a
/// local PTP hardware clock, the sustained frequency of its processor and whether it is offered
/// On-Demand hibernation.
struct CapabilityRow {
    /// `i9ge.xlarge` and the like.
    instance_type: &'static str,
    /// `NetworkInfo$FlexibleEnaQueuesSupport`.
    flexible_ena_queues: &'static str,
    /// `InstanceTypeInfo$RebootMigrationSupport`.
    reboot_migration: &'static str,
    /// `InstanceTypeInfo$PhcSupport`.
    phc: &'static str,
    /// `ProcessorInfo$SustainedClockSpeedInGhz`.
    sustained_ghz: f64,
    /// `InstanceTypeInfo$HibernationSupported`.
    hibernation: &'static str,
}

/// The published capability rows: every size of these families holds local data, which a reboot
/// migration could not carry over, while the sustained frequency is the one of the processor the
/// size's cores sit on — the lower figure of the Graviton4 part where they sit on both of its
/// sockets — hibernation is offered up to the memory the prerequisites bound an instance at, and
/// the number of ENA queues can be changed on a virtualized size of these families but not on a
/// bare metal one, whose guest drives the host's network card with no hypervisor under it.
const CAPABILITY_ROWS: [CapabilityRow; 8] = [
    CapabilityRow {
        instance_type: "r8gd.2xlarge",
        flexible_ena_queues: "supported",
        reboot_migration: "unsupported",
        phc: "supported",
        sustained_ghz: 2.8,
        hibernation: "true",
    },
    CapabilityRow {
        instance_type: "r8gd.48xlarge",
        flexible_ena_queues: "supported",
        reboot_migration: "unsupported",
        phc: "supported",
        // The cores of this size sit on BOTH of the host's processor sockets, which publish the
        // lower sustained frequency.
        sustained_ghz: 2.7,
        hibernation: "false",
    },
    CapabilityRow {
        instance_type: "r8gd.metal-24xl",
        flexible_ena_queues: "unsupported",
        reboot_migration: "unsupported",
        phc: "supported",
        sustained_ghz: 2.8,
        hibernation: "false",
    },
    CapabilityRow {
        instance_type: "r8gd.metal-48xl",
        flexible_ena_queues: "unsupported",
        reboot_migration: "unsupported",
        phc: "supported",
        sustained_ghz: 2.7,
        hibernation: "false",
    },
    CapabilityRow {
        instance_type: "i9g.2xlarge",
        flexible_ena_queues: "supported",
        reboot_migration: "unsupported",
        phc: "supported",
        sustained_ghz: 3.3,
        hibernation: "true",
    },
    CapabilityRow {
        instance_type: "i9g.metal-48xl",
        flexible_ena_queues: "unsupported",
        reboot_migration: "unsupported",
        phc: "supported",
        sustained_ghz: 3.3,
        hibernation: "false",
    },
    CapabilityRow {
        instance_type: "i9ge.xlarge",
        flexible_ena_queues: "supported",
        reboot_migration: "unsupported",
        phc: "supported",
        sustained_ghz: 3.3,
        hibernation: "true",
    },
    CapabilityRow {
        instance_type: "i9ge.metal-48xl",
        flexible_ena_queues: "unsupported",
        reboot_migration: "unsupported",
        phc: "supported",
        sustained_ghz: 3.3,
        hibernation: "false",
    },
];

/// Rule: the host features a type is offered and the processor it sits on are published per type,
/// so two sizes of one family answer differently and none of the answers follows from the
/// generation in the name.
#[tokio::test]
async fn published_capability_rows_are_the_features_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in CAPABILITY_ROWS {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
        for (path, expected) in [
            (
                vec!["networkInfo", "flexibleEnaQueuesSupport"],
                row.flexible_ena_queues,
            ),
            (vec!["rebootMigrationSupport"], row.reboot_migration),
            (vec!["phcSupport"], row.phc),
            (vec!["hibernationSupported"], row.hibernation),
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
            &["processorInfo", "sustainedClockSpeedInGhz"],
        );
        assert!(
            (reported - row.sustained_ghz).abs() < 0.001,
            "case {case:?}: expected sustainedClockSpeedInGhz {}, got {reported}",
            row.sustained_ghz
        );
        // Every size of these families publishes the weightings a launch may ask for, and none of
        // them takes an interface attachment from a secondary network — so no private address at
        // all is available on one, which is a figure rather than an absence.
        let weightings =
            reported_instance_type_list(case, &body, &["networkInfo", "bandwidthWeightings"]);
        assert_eq!(
            weightings,
            vec![
                "default".to_string(),
                "ebs-1".to_string(),
                "vpc-1".to_string()
            ],
            "case {case:?}: expected the published weightings, got {weightings:?}"
        );
        let secondary =
            required_instance_type_member(case, &body, &["networkInfo", "secondaryNetworkSupported"]);
        assert_eq!(
            secondary, "false",
            "case {case:?}: expected secondaryNetworkSupported \"false\", got {secondary:?}"
        );
        let addresses = instance_type_member_number(
            case,
            &body,
            &["networkInfo", "ipv4AddressesPerSecondaryInterface"],
        ) as i64;
        assert_eq!(
            addresses, 0,
            "case {case:?}: expected ipv4AddressesPerSecondaryInterface 0, got {addresses}"
        );
    }
}

/// The published network row of one instance type: the column its specification page carries, the
/// bandwidth one of its network cards sustains and reaches, and the ENA queues that card gives one
/// interface by default, as `(instance type, column, baseline Gbps, peak Gbps, default queues)`.
///
/// A size whose share of its host is below the ceiling its column names publishes that ceiling as
/// an `Up to` and sustains its own share under it; a size whose share IS its own publishes one
/// figure both ways.
const NETWORK_ROWS: [(&str, &str, f64, f64, i64); 9] = [
    ("r8gd.medium", "Up to 12.5 Gigabit", 0.52, 12.5, 1),
    ("r8gd.8xlarge", "15 Gigabit", 15.0, 15.0, 8),
    ("r8gd.48xlarge", "50 Gigabit", 50.0, 50.0, 16),
    ("r8gd.metal-48xl", "50 Gigabit", 50.0, 50.0, 32),
    ("i9g.2xlarge", "Up to 17 Gigabit", 4.25, 17.0, 8),
    ("i9g.12xlarge", "25 Gigabit", 25.0, 25.0, 16),
    ("i9g.metal-48xl", "100 Gigabit", 100.0, 100.0, 32),
    ("i9ge.3xlarge", "Up to 17 Gigabit", 6.25, 17.0, 8),
    ("i9ge.48xlarge", "100 Gigabit", 100.0, 100.0, 32),
];

/// Rule: the network figures of a type are the published ones of its host's share, read the same
/// way by the instance's column and by the card that carries it — a card reports the figures it
/// CARRIES, so the two readings of one row cannot disagree.
#[tokio::test]
async fn published_network_rows_are_the_figures_of_the_host() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, column, baseline, peak, default_queues) in NETWORK_ROWS {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let reported = required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            reported, column,
            "case {case:?}: expected networkPerformance {column:?}, got {reported:?}"
        );
        let cards = reported_network_cards(case, &body);
        assert_eq!(
            cards.len(),
            1,
            "case {case:?}: expected one network card, got {cards:?}"
        );
        let card = &cards[0];
        for (member, expected) in [
            ("baselineBandwidthInGbps", baseline),
            ("peakBandwidthInGbps", peak),
            ("defaultEnaQueueCountPerInterface", default_queues as f64),
        ] {
            let text = card.get(member).unwrap_or_else(|| {
                panic!("case {case:?}: the card reports no {member}, got {card:?}")
            });
            let actual: f64 = text.parse().unwrap_or_else(|_| {
                panic!("case {case:?}: {member} must be a number, got {text:?}")
            });
            assert!(
                (actual - expected).abs() < 0.001,
                "case {case:?}: expected {member} {expected}, got {actual}"
            );
        }
    }
}

/// The core counts a size publishes (`VCpuInfo$ValidCores`), as `(instance type, the counts it
/// begins with)`: the cores of the newest Graviton hardware are enabled in PAIRS from four up on
/// every size wide enough to hold more than one pair, and so are the cores of a Graviton4 size
/// that carries both of its host's processor sockets, while a size narrower than two pairs
/// publishes every count up to its own.
const CORE_COUNT_ROWS: [(&str, &[i64]); 5] = [
    ("i9g.2xlarge", &[4, 6, 8]),
    ("i9g.12xlarge", &[4, 6, 8]),
    ("i9ge.3xlarge", &[4, 6, 8]),
    ("i9ge.xlarge", &[1, 2, 3, 4]),
    ("r8gd.48xlarge", &[4, 6, 8]),
];

/// Rule: the core counts a type can be configured with are the published ones of its hardware, so
/// a size whose cores are taken two at a time publishes no odd count while a narrower size of the
/// same family publishes every count.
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

/// Rule: the launch path reads the SAME published rows, so whether a request may name an ENA queue
/// count at all follows from the row of the type it names — a bare metal size of these families,
/// whose row publishes no configurable queue count, takes none, while a virtualized size of the
/// same family does.
#[tokio::test]
async fn a_launch_is_held_to_the_queue_count_the_published_row_admits() {
    let (router, _engine) = super::ec2_query::emulator();
    let subnet = {
        let case = "the default network";
        let (status, body) = call(
            &router,
            REGION,
            "DescribeSubnets",
            &super::ec2_query::filters(&[("default-for-az", &["true"])]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeSubnets, got {status} with body {body}"
        );
        element(&body, "subnetId").expect("a fresh account has a default subnet per zone")
    };

    let launch = async |instance_type: &str, queues: &str| {
        call(
            &router,
            REGION,
            "RunInstances",
            &[
                vec![
                    param("ImageId", AMI),
                    param("InstanceType", instance_type),
                    param("MinCount", "1"),
                    param("MaxCount", "1"),
                ],
                launch_interface(
                    1,
                    &[
                        ("DeviceIndex", "0"),
                        ("SubnetId", &subnet),
                        ("EnaQueueCount", queues),
                    ],
                ),
            ]
            .concat(),
        )
        .await
    };

    // The bare metal sizes, whose published rows report `unsupported`: the count is a power of two
    // well inside any ceiling, so the only thing wrong with it is the type it was asked of.
    for instance_type in ["i9g.metal-48xl", "i9ge.metal-48xl", "r8gd.metal-48xl"] {
        let case = instance_type;
        let (status, body) = launch(instance_type, "8").await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a launch naming a queue count to be refused, got {status} \
             with body {body}"
        );
        let (code, message) = (error_code(&body), error_message(&body));
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER_VALUE, LAUNCH_TAKES_NO_QUEUE_COUNT),
            "case {case:?}: expected the launch to be refused ({INVALID_PARAMETER_VALUE}, \
             {LAUNCH_TAKES_NO_QUEUE_COUNT:?}), got ({code:?}, {message:?})"
        );
        assert!(
            element(&body, "instanceId").is_none(),
            "case {case:?}: a refused launch minted an instance: {body}"
        );
    }

    // And the virtualized sizes beside them, whose rows admit the same count.
    for instance_type in ["i9g.12xlarge", "i9ge.12xlarge", "r8gd.12xlarge"] {
        let case = instance_type;
        let (status, body) = launch(instance_type, "8").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a launch naming a queue count the row admits to be served, \
             got {status} with body {body}"
        );
    }
}

/// Rule, the sharp edge: two types of the SAME size publish different hardware, so no function of
/// the size multiplier can answer for both — each pair names the member it disagrees on.
const SAME_SIZE_PAIRS: [(&str, &str, &[&str]); 3] = [
    (
        "i9g.12xlarge",
        "i9ge.12xlarge",
        &["instanceStorageInfo", "totalSizeInGB"],
    ),
    (
        "i9g.12xlarge",
        "r8gd.12xlarge",
        &["instanceStorageInfo", "disks", "item", "sizeInGB"],
    ),
    (
        "i9g.metal-48xl",
        "r8gd.metal-48xl",
        &["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
    ),
];

/// Rule: one size, two published rows — the members of two types of the same width disagree
/// wherever their hardware does.
#[tokio::test]
async fn two_types_of_one_size_publish_the_hardware_of_their_own_rows() {
    let (router, _engine) = super::ec2_query::emulator();

    for (left, right, path) in SAME_SIZE_PAIRS {
        let case = format!("{left} beside {right}");
        let left_body = described(&case, &router, left).await;
        let right_body = described(&case, &router, right).await;
        let left_value = required_instance_type_member(&case, &left_body, path);
        let right_value = required_instance_type_member(&case, &right_body, path);
        assert_ne!(
            left_value,
            right_value,
            "case {case:?}: expected the two rows to disagree on {}, got {left_value:?} both \
             times",
            path.join("/")
        );
    }
}
