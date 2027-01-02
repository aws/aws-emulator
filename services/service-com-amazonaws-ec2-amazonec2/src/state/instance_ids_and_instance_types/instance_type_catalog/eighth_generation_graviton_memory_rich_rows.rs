// SPDX-License-Identifier: CC0-1.0

//! The published rows of the eighth generation AWS Graviton MEMORY-RICH family — X8g — read
//! through [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! The family is carved out of the same AWS Graviton4 host as the general purpose and memory
//! optimized families beside it ([`super::eighth_generation_graviton_general_purpose_rows`]), with
//! the extra memory its `x` names rather than the memory of a general purpose size. One host
//! publishes ONE column at each width, so every hardware figure of a row here is that host's
//! figure for the same width — which is why these rows exist at all: what the family's name
//! yields is its memory ratio, and nothing in it yields the EBS ladder, the network column, the
//! interfaces a size attaches or the host features it is offered with.
//!
//! What the rows carry that no function of the size multiplier gives:
//!
//! * its network and EBS bandwidth is CONFIGURABLE, so every size publishes the bandwidth
//!   weightings a launch may ask for, where a family whose split is fixed publishes none.
//! * the EBS figures are the Graviton4 ladder's rows of "Amazon EBS optimized instance types":
//!   the sizes below the `8xlarge` publish a baseline they burst above, up to
//!   [`GRAVITON4_BURST_MBPS`] and [`GRAVITON4_BURST_IOPS`], and the bandwidth is dedicated from
//!   that size up, reaching 40,000 Mbps and 240,000 IOPS on the sizes that hold the whole host.
//! * those volumes are attached to EBS hardware of the type's own rather than out of the pool
//!   shared with its interfaces, so every size reports the `dedicated` kind of limit and the
//!   volumes of its own row — 32 up to the `12xlarge`, then 48, 64 and 128 as the size grows,
//!   while each BARE METAL size reports its host's own figure instead.
//! * the narrowest size takes two interfaces of four private addresses each rather than the count
//!   its step of the size ladder publishes.
//! * the family takes no interface attachment from a secondary network, so no private address at
//!   all is available on one; the packets of a session cannot be copied under its guest; and the
//!   number of ENA queues cannot be changed on this family's adapter.
//! * the Elastic Fabric Adapter is offered on the sizes that hold three quarters of the host or
//!   more and on both bare metal sizes, which are also offered CloudWatch action based recovery,
//!   reboot migration and a local PTP hardware clock, and whose interfaces are given the queues
//!   the host's adapter holds, their guests driving it with no hypervisor in between.
//! * the sizes that carry the cores of TWO processor sockets publish the lower sustained frequency
//!   of that part ([`GRAVITON4_TWO_SOCKET_SUSTAINED_GHZ`]) and take their cores one per socket,
//!   and ENA Express is offered from the `8xlarge` up, the sizes under it carrying less dedicated
//!   bandwidth than its transport needs.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory, the
//! network column and the ENA queue counts of its adapter), the "Amazon EBS optimized instance
//! types" table, "Instance volume limits", and the "IP addresses per network interface per
//! instance type" table.

use super::*;
// The Graviton4 host's published figures, read from the rows of the general purpose family carved
// out of the SAME hardware: one host, one EBS ceiling, one burst column and one processor
// frequency, rather than those figures written once per family.
use super::eighth_generation_graviton_general_purpose_rows::{
    GRAVITON4_BURST_IOPS, GRAVITON4_BURST_MBPS, GRAVITON4_NARROW_BURST_GBPS,
    GRAVITON4_SUSTAINED_GHZ, GRAVITON4_TWO_SOCKET_SUSTAINED_GHZ, GRAVITON4_WIDE_BURST_GBPS,
};

/// The published hardware facts of the eighth generation AWS Graviton memory-rich family, one row
/// per instance type.
pub(super) static EIGHTH_GENERATION_GRAVITON_MEMORY_RICH_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("x8g.medium")
        .ebs(315, 2_500, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        // The share of the host's network this size SUSTAINS under that ceiling, which the
        // `Up to` of its published column does not name.
        .network_bandwidth(0.52, GRAVITON4_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8g.large")
        .ebs(630, 3_600, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.937, GRAVITON4_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        // An enclave is offered from two vCPUs up on this architecture rather than from the four
        // an x86 type needs, so this size carries one.
        .nitro_enclaves(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8g.xlarge")
        .ebs(1_250, 6_000, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.875, GRAVITON4_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8g.2xlarge")
        .ebs(2_500, 12_000, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 15 Gigabit")
        .network_bandwidth(3.75, GRAVITON4_WIDE_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8g.4xlarge")
        .ebs(5_000, 20_000, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 15 Gigabit")
        .network_bandwidth(7.5, GRAVITON4_WIDE_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    // The first size whose share of the host's EBS allocation IS the ceiling the narrower sizes
    // burst to, and the first offered ENA Express.
    PublishedInstanceTypeFacts::of("x8g.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("15 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8g.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .network("22.5 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8g.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .network("30 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8g.24xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .network("40 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    // The widest virtualized size holds the whole host: its cores sit on BOTH processor sockets,
    // which run at the lower sustained frequency that part publishes, and are taken one per socket.
    PublishedInstanceTypeFacts::of("x8g.48xlarge")
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(128)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", GRAVITON4_TWO_SOCKET_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    // The bare metal sizes: their guests drive the host's network card with no hypervisor between
    // them and it, so each interface is given the queues that card's adapter holds, and their EBS
    // volumes come out of the one pool their host shares between every device — 39 volumes on the
    // half of the host the smaller one holds and 79 on the whole of it. With no local data to carry
    // over, both are offered CloudWatch action based recovery and reboot migration.
    PublishedInstanceTypeFacts::of("x8g.metal-24xl")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(39)
        .network("40 Gigabit")
        .ena_queues(GRAVITON4_FULL_ENA_QUEUES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(true, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8g.metal-48xl")
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(79)
        .network("50 Gigabit")
        .ena_queues(GRAVITON4_FULL_ENA_QUEUES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", GRAVITON4_TWO_SOCKET_SUSTAINED_GHZ)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(true, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
];
