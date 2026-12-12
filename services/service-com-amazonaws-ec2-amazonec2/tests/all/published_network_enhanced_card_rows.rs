// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the network of an instance type whose family is built
//! for the network, driven over the wire this service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML — README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! The rule under test: EVERY NETWORK FIGURE REPORTED FOR AN INSTANCE TYPE IS THE ONE THE CATALOG
//! PUBLISHES FOR THAT TYPE, never a function of the size multiplier in its name. That covers the
//! interface and address limits (`NetworkInfo$MaximumNetworkInterfaces`,
//! `$Ipv4AddressesPerInterface`, `$Ipv6AddressesPerInterface`,
//! `NetworkCardInfo$MaximumNetworkInterfaces`), the bandwidth pair of the type's card
//! (`NetworkCardInfo$BaselineBandwidthInGbps` / `$PeakBandwidthInGbps`) with the words of the
//! published column that names it (`NetworkInfo$NetworkPerformance` and the card's own
//! `$NetworkPerformance`), and the ENA queue facts of its adapter
//! (`$DefaultEnaQueueCountPerInterface`, `$MaximumEnaQueueCount`,
//! `$MaximumEnaQueueCountPerInterface`, `$AdditionalFlexibleNetworkInterfaces`) — which AWS
//! reports for a current type rather than leaving absent.
//!
//! The rows span what the rule generalises over. Along ONE family's ladder (the eighth generation
//! Intel network-enhanced compute family): the narrowest size, whose published interface count is
//! above its ladder step's and whose card column carries the figure to a different precision than
//! the instance's; the sizes whose interface count IS the step's; the size whose addresses per
//! interface climb; and the widest size, which holds the whole host and publishes both the most
//! interfaces and the most queues. Across FAMILIES on the same host, two sizes of the plain
//! network optimized family beside it — a size whose share is still a ceiling it bursts to, so
//! its column reads `Up to`, and a size whose interface count and queue ladder differ from the
//! enhanced family's at the same width. Each type is read back through the operation end to end,
//! one `ec2Query` call per type.

use super::ec2_query::{
    self, described_instance_type, instance_type_member_number, required_instance_type_member,
};

/// The Region every call here is signed for: a type's published hardware is the same in each.
const REGION: &str = "eu-central-1";

/// How close two published figures in Gbps have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// The member path of one figure of the first (and, for every type here, only) network card.
fn card(member: &str) -> [&str; 4] {
    ["networkInfo", "networkCards", "item", member]
}

/// One row of the table: everything the catalog publishes about one type's network.
struct NetworkRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    instance_type: &'static str,
    /// `NetworkInfo$MaximumNetworkInterfaces`, which the type's single card reports as its own.
    interfaces: &'static str,
    /// `NetworkInfo$Ipv4AddressesPerInterface`, which an interface of a type that supports IPv6
    /// takes as many IPv6 addresses as.
    addresses_per_interface: &'static str,
    /// `NetworkCardInfo$BaselineBandwidthInGbps` and `$PeakBandwidthInGbps`.
    baseline_gbps: f64,
    peak_gbps: f64,
    /// `NetworkInfo$NetworkPerformance`: the words of the column published for the INSTANCE.
    performance: &'static str,
    /// And the column published for one CARD of it, which is the instance's own wherever the
    /// published table prints the two the same way.
    card_performance: &'static str,
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`.
    queues_per_interface: &'static str,
    /// `NetworkCardInfo$MaximumEnaQueueCount` and `$MaximumEnaQueueCountPerInterface`.
    queue_limits: (&'static str, &'static str),
    /// `NetworkCardInfo$AdditionalFlexibleNetworkInterfaces`.
    additional_interfaces: &'static str,
}

/// The rule, over the ladder of a network-enhanced family and over two sizes of the plain network
/// optimized family on the same host.
#[tokio::test]
async fn a_network_family_reports_the_published_network_facts_of_each_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [NetworkRow; 8] = [
        NetworkRow {
            // Four interfaces where its step of the published address table carries three, 20
            // addresses on each where that step carries 10, and a card column that prints the
            // sustained figure to the hundredth where the instance's prints it in full.
            case: "the narrowest size of the network-enhanced ladder",
            instance_type: "c8ine.large",
            interfaces: "4",
            addresses_per_interface: "20",
            baseline_gbps: 3.125,
            peak_gbps: 3.125,
            performance: "3.125 Gigabit",
            card_performance: "3.12 Gigabit",
            queues_per_interface: "2",
            queue_limits: ("8", "2"),
            additional_interfaces: "0",
        },
        NetworkRow {
            // Twice the share of the size below it, and a queue per vCPU on each of the same four
            // interfaces: the queue count is the adapter's, not the step multiplier's.
            case: "the step above it, whose interface count is its ladder step's own",
            instance_type: "c8ine.xlarge",
            interfaces: "4",
            addresses_per_interface: "30",
            baseline_gbps: 6.25,
            peak_gbps: 6.25,
            performance: "6.25 Gigabit",
            card_performance: "6.25 Gigabit",
            queues_per_interface: "4",
            queue_limits: ("16", "4"),
            additional_interfaces: "0",
        },
        NetworkRow {
            case: "the size whose addresses per interface stop climbing with the step",
            instance_type: "c8ine.2xlarge",
            interfaces: "4",
            addresses_per_interface: "30",
            baseline_gbps: 12.5,
            peak_gbps: 12.5,
            performance: "12.5 Gigabit",
            card_performance: "12.5 Gigabit",
            queues_per_interface: "8",
            queue_limits: ("32", "8"),
            additional_interfaces: "0",
        },
        NetworkRow {
            // Eight interfaces of 50 addresses, and sixteen queues each: the queues the card
            // holds are what its published interfaces are given together.
            case: "the size whose interfaces double and whose addresses reach the host's own",
            instance_type: "c8ine.4xlarge",
            interfaces: "8",
            addresses_per_interface: "50",
            baseline_gbps: 25.0,
            peak_gbps: 25.0,
            performance: "25 Gigabit",
            card_performance: "25 Gigabit",
            queues_per_interface: "16",
            queue_limits: ("128", "16"),
            additional_interfaces: "0",
        },
        NetworkRow {
            // The same interface count as the size below it although its share doubles, and the
            // adapter's full count of queues per interface.
            case: "the size given the adapter's whole queue count per interface",
            instance_type: "c8ine.8xlarge",
            interfaces: "8",
            addresses_per_interface: "50",
            baseline_gbps: 50.0,
            peak_gbps: 50.0,
            performance: "50 Gigabit",
            card_performance: "50 Gigabit",
            queues_per_interface: "32",
            queue_limits: ("256", "32"),
            additional_interfaces: "0",
        },
        NetworkRow {
            // The whole host: twelve interfaces, the 384 queues those twelve are given together,
            // and a per-interface ceiling of twice the default, reached on queues the card's
            // other interfaces give up.
            case: "the size of that ladder that holds the whole host",
            instance_type: "c8ine.12xlarge",
            interfaces: "12",
            addresses_per_interface: "50",
            baseline_gbps: 75.0,
            peak_gbps: 75.0,
            performance: "75 Gigabit",
            card_performance: "75 Gigabit",
            queues_per_interface: "32",
            queue_limits: ("384", "64"),
            additional_interfaces: "0",
        },
        NetworkRow {
            // The plain network optimized family on the same host: at this width its share is a
            // baseline it bursts above, so its column names the ceiling it reaches instead.
            case: "a size of the plain network optimized family that bursts above its share",
            instance_type: "c8in.2xlarge",
            interfaces: "4",
            addresses_per_interface: "30",
            baseline_gbps: 12.5,
            peak_gbps: 40.0,
            performance: "Up to 40 Gigabit",
            card_performance: "Up to 40 Gigabit",
            queues_per_interface: "8",
            queue_limits: ("32", "8"),
            additional_interfaces: "0",
        },
        NetworkRow {
            // And at the width where the two families publish the same bandwidth, that family
            // publishes ten interfaces against the enhanced family's eight and half the queues
            // per interface: one width, two rows, two sets of figures.
            case: "the size of that family whose interfaces and queues differ at one width",
            instance_type: "c8in.8xlarge",
            interfaces: "10",
            addresses_per_interface: "50",
            baseline_gbps: 50.0,
            peak_gbps: 50.0,
            performance: "50 Gigabit",
            card_performance: "50 Gigabit",
            queues_per_interface: "16",
            queue_limits: ("128", "32"),
            additional_interfaces: "0",
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        for (member, expected) in [
            ("baselineBandwidthInGbps", row.baseline_gbps),
            ("peakBandwidthInGbps", row.peak_gbps),
        ] {
            let actual = instance_type_member_number(case, &body, &card(member));
            assert!(
                (actual - expected).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected the card of {} to report {member} {expected}, got \
                 {actual}",
                row.instance_type
            );
        }
        let (queue_count, queue_count_per_interface) = row.queue_limits;
        // Every member the published row carries, read off the reported type: a figure the
        // catalog has is reported, and the one the catalog publishes.
        for (path, expected) in [
            (
                vec!["networkInfo", "maximumNetworkInterfaces"],
                row.interfaces,
            ),
            (
                vec!["networkInfo", "ipv4AddressesPerInterface"],
                row.addresses_per_interface,
            ),
            (
                vec!["networkInfo", "ipv6AddressesPerInterface"],
                row.addresses_per_interface,
            ),
            (
                vec!["networkInfo", "networkPerformance"],
                row.performance,
            ),
            (card("networkPerformance").to_vec(), row.card_performance),
            (card("maximumNetworkInterfaces").to_vec(), row.interfaces),
            (
                card("defaultEnaQueueCountPerInterface").to_vec(),
                row.queues_per_interface,
            ),
            (card("maximumEnaQueueCount").to_vec(), queue_count),
            (
                card("maximumEnaQueueCountPerInterface").to_vec(),
                queue_count_per_interface,
            ),
            (
                card("additionalFlexibleNetworkInterfaces").to_vec(),
                row.additional_interfaces,
            ),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {} to report {path:?} {expected:?}, got {reported:?}",
                row.instance_type
            );
        }
    }
}
