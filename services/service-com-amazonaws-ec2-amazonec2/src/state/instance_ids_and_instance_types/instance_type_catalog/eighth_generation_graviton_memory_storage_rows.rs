// SPDX-License-Identifier: CC0-1.0

//! The published rows of the eighth generation AWS Graviton MEMORY optimized family with local
//! NVMe devices, read through [`super::published_instance_type_facts`] like every other row of
//! the catalog.
//!
//! The family is carved out of the same 192-vCPU AWS Graviton4 host as the general purpose
//! family with the same `d` ([`super::eighth_generation_graviton_general_purpose_rows`]) and as
//! the memory optimized family without it ([`super::PUBLISHED_INSTANCE_TYPE_FACTS`]'s `r8g`
//! rows), and differs from them only in the memory it is offered per vCPU, which follows from
//! its name rather than from its hardware. So every HARDWARE figure of a size is that host's
//! published one: the four EBS figures, the volumes it holds attached, the local devices, the
//! network column and the pair of Gbps figures behind it, the ENA queues its adapter hands an
//! interface and the core counts a size can be configured with.
//!
//! What it publishes that no function of the size yields:
//!
//! * its EBS figures, which are the host's rows of "Amazon EBS optimized instance types": 312.5
//!   Mbps and 1,250 IOPS per vCPU from the `8xlarge` up, where the share a size holds is its own
//!   — the whole host's 40,000 Mbps and 240,000 IOPS on the sizes that hold all of it — while the
//!   narrower sizes publish the share their row names as a baseline they burst above up to 10,000
//!   Mbps and 40,000 IOPS, and the three narrowest of them carry the published floor of that
//!   table rather than the share their vCPUs stand for.
//! * how many EBS volumes a size holds attached, and whether that limit is the volumes' own: its
//!   volumes are attached to EBS hardware of the type's own, so every size reports the
//!   `dedicated` kind — 32 volumes up to the `12xlarge`, then 48, 64 and 128 as the size grows,
//!   and the 39 and 79 of the half host and the whole host a bare metal size holds.
//! * the local NVMe devices its `d` names: one device of the share of the host's storage a size
//!   holds up to the 1,900 GB device this hardware carries, and whole devices of that size above
//!   it, so the `12xlarge` holds three 950 GB ones rather than the halves an even split would
//!   give it.
//! * its network column and the Gbps figures behind it: the host's published ladder, an `Up to`
//!   while the share a size holds is below the ceiling its column names and the size's own figure
//!   from the `8xlarge` up.
//! * the host features its local data costs it: no size of it is offered reboot migration, the
//!   bare metal ones included, since the data of an instance store is what such a migration could
//!   not carry over, and no bare metal size is offered CloudWatch action based recovery either,
//!   which brings an instance up on another host where that data is not — while the PTP hardware
//!   clock of this hardware generation is offered on every size. ENA Express is offered from the
//!   `8xlarge` up, the narrower sizes carrying less dedicated network bandwidth than its transport
//!   needs, and on both bare metal sizes, whose guest drives the host's network card itself. The
//!   Elastic Fabric Adapter is offered from the `24xlarge` up and on both bare metal sizes, an
//!   enclave from two vCPUs up on this architecture rather than from the four an x86 type needs,
//!   and the bandwidth weightings a launch may ask for at every size. The number of ENA queues
//!   cannot be changed on a BARE METAL size of this family, whose published rows carry no ceiling
//!   such a change would be held to, the packets of a session cannot be copied under its guest,
//!   and it takes no interface attachment from a secondary network, so no private address at all
//!   is available on one.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory, the
//! local devices, the network performance), the "Amazon EBS optimized instance types" table (the
//! four EBS figures per size), "Instance volume limits" (how many volumes a size holds attached
//! and whether that limit is the volumes' own), the "IP addresses per network interface per
//! instance type" table (the interfaces a size attaches and the addresses each of them takes) and
//! the "CPU cores and threads per CPU core per instance type" table (the core counts a size
//! publishes).

use super::*;
// The figures of the AWS Graviton4 host this family shares with its general purpose sibling, read
// from that family's rows: one host, one set of published figures, rather than the same numbers
// written twice.
use super::eighth_generation_graviton_general_purpose_rows::{
    GRAVITON4_BURST_IOPS, GRAVITON4_BURST_MBPS, GRAVITON4_LOCAL_DEVICE_GB,
    GRAVITON4_NARROW_BURST_GBPS, GRAVITON4_SUSTAINED_GHZ, GRAVITON4_TWO_SOCKET_SUSTAINED_GHZ,
    GRAVITON4_WIDE_BURST_GBPS,
};

/// The published hardware facts of the eighth generation AWS Graviton memory optimized family
/// with local NVMe devices, one row per instance type.
pub(super) static EIGHTH_GENERATION_GRAVITON_MEMORY_STORAGE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // R8gd — memory optimized on AWS Graviton4, carrying the local NVMe devices its `d` names.
    PublishedInstanceTypeFacts::of("r8gd.medium")
        .ebs(315, 2_500, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 59)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.52, GRAVITON4_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        // The narrowest size of this host attaches two interfaces of four private addresses each
        // rather than the counts its step of the size ladder publishes.
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8gd.large")
        .ebs(630, 3_600, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 118)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.937, GRAVITON4_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .nitro_enclaves(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8gd.xlarge")
        .ebs(1_250, 6_000, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 237)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.875, GRAVITON4_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8gd.2xlarge")
        .ebs(2_500, 12_000, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 474)
        .network("Up to 15 Gigabit")
        .network_bandwidth(3.75, GRAVITON4_WIDE_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8gd.4xlarge")
        .ebs(5_000, 20_000, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 950)
        .network("Up to 15 Gigabit")
        .network_bandwidth(7.5, GRAVITON4_WIDE_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The first size whose share of the host's EBS allocation IS the ceiling the narrower sizes
    // burst to, and the first offered ENA Express.
    PublishedInstanceTypeFacts::of("r8gd.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, GRAVITON4_LOCAL_DEVICE_GB)
        .network("15 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8gd.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        // A quarter of the host's storage, which this hardware publishes as three of the 950 GB
        // halves of its devices rather than as the one and a half devices an even split gives it.
        .instance_store(3, 950)
        .network("22.5 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8gd.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .instance_store(2, GRAVITON4_LOCAL_DEVICE_GB)
        .network("30 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8gd.24xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .instance_store(3, GRAVITON4_LOCAL_DEVICE_GB)
        .network("40 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The whole host: its cores sit on BOTH processor sockets, which run at the lower sustained
    // frequency that part publishes, and are taken one per socket.
    PublishedInstanceTypeFacts::of("r8gd.48xlarge")
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(128)
        .instance_store(6, GRAVITON4_LOCAL_DEVICE_GB)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", GRAVITON4_TWO_SOCKET_SUSTAINED_GHZ)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The bare metal sizes: their guests drive the host's network card with no hypervisor between
    // them and it, so each interface is given the queues that card's adapter holds and the count
    // cannot be changed, there being no hypervisor to hand those queues out again.
    PublishedInstanceTypeFacts::of("r8gd.metal-24xl")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(39)
        .instance_store(3, GRAVITON4_LOCAL_DEVICE_GB)
        .network("40 Gigabit")
        .ena_queues(GRAVITON4_FULL_ENA_QUEUES)
        .flexible_ena_queues(false)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8gd.metal-48xl")
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(79)
        .instance_store(6, GRAVITON4_LOCAL_DEVICE_GB)
        .network("50 Gigabit")
        .ena_queues(GRAVITON4_FULL_ENA_QUEUES)
        .flexible_ena_queues(false)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", GRAVITON4_TWO_SOCKET_SUSTAINED_GHZ)
        .ena_srd(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
];
