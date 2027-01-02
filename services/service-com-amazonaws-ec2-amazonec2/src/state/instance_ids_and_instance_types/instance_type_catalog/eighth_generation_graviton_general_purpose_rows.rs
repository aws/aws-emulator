// SPDX-License-Identifier: CC0-1.0

//! The published rows of the eighth generation AWS Graviton GENERAL PURPOSE families — the plain
//! one, the variant with local NVMe devices and the network optimized one — read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! All three are carved out of the 192-vCPU AWS Graviton4 host the compute and memory
//! optimized families of the same generation sit on
//! ([`super::PUBLISHED_INSTANCE_TYPE_FACTS`]'s `c8g`, `c8gd` and `r8g` rows), so the hardware a
//! size holds is that host's published share rather than anything the `m` of the name or the
//! size multiplier yields: two families of one size on one host publish the same EBS figures,
//! the same network column and the same volume limit, and a family's own capability letter is
//! what changes them.
//!
//! What the PLAIN family publishes is that host's figures with no capability letter changing
//! them: the Graviton4 general purpose EBS ladder, the host's published network column, the
//! volumes it holds attached on EBS hardware of its own (32 up to the `12xlarge`, then 48, 64 and
//! 128, while a bare metal size shares its host's one pool of 39 or 79), the bandwidth weightings
//! a launch may ask for, the fixed number of ENA queues of its adapter, no copying of a session's
//! packets under its guest and no interface attachment from a secondary network. Carrying no
//! local data of its own, it IS offered reboot migration and — on its two bare metal sizes, which
//! drive the host's network card with no hypervisor between them and it — CloudWatch action based
//! recovery, the Elastic Fabric Adapter and ENA Express.
//!
//! What the variant with local NVMe devices publishes that no function of the size gives: the
//! devices themselves — one device of the share of the host's storage the size holds up to the
//! 1,900 GB device this hardware carries, and whole devices of that size above it, so the
//! `12xlarge` holds three 950 GB ones rather than the halves an even split would give it — the
//! EBS ladder of 312.5 Mbps and 1,250 IOPS per vCPU, which the sizes below the `8xlarge` publish
//! as a baseline they burst above up to 10,000 Mbps and 40,000 IOPS, the volumes it holds
//! attached on EBS hardware of its own (so the limit it reports is the `dedicated` kind, 32 up to
//! the `12xlarge` and then 48, 64 and 128 as the size grows, while a bare metal size shares its
//! host's one pool of 39 or 79 between every device it has), the network column of that host and
//! the pair of Gbps figures behind it, and the host features its local data costs it: no size of
//! it is offered reboot migration, the bare metal ones included, since the data of an instance
//! store is what such a migration could not carry over, while the PTP hardware clock of this
//! hardware generation is offered on every size. The number of ENA queues cannot be changed on
//! its adapter, the packets of a session cannot be copied under its guest, it takes no interface
//! attachment from a secondary network — so no private address at all is available on one — and
//! an enclave is offered from two vCPUs up on this architecture rather than from the four an x86
//! type needs, so the `large` size carries one. ENA Express is offered from the `8xlarge` up, the
//! narrower sizes carrying less dedicated network bandwidth than its transport needs, and on both
//! bare metal sizes.
//!
//! The NETWORK optimized family is that same host with twice its EBS allocation and an adapter
//! built for the network, exactly as its compute optimized sibling
//! ([`super::eighth_generation_graviton_network_rows`]) is: a size sustains 625 Mbps and 2,500
//! IOPS per vCPU all the way up to the host's own 120,000 Mbps and 480,000 IOPS while the sizes
//! below the `4xlarge` burst to the plain family's 10,000 Mbps and 40,000 IOPS, its published
//! "Network performance" column is 3.125 Gigabit per vCPU of a size that holds a dedicated share
//! of the host's 600 and the ceiling each narrower size's own row names above it, its adapter
//! takes a CONFIGURABLE number of ENA queues, its connection tracking holds an established TCP
//! connection for the shorter idle timeout the newest hardware publishes, and the size that holds
//! the whole host carries that 600 Gigabit on two network cards and spreads its volumes over one
//! EBS card per processor socket. Its split between network and EBS bandwidth is FIXED — the
//! allocation its `n` names is what the family is — so, unlike the family beside it, no size of
//! it publishes a bandwidth weighting a launch could ask for.
//!
//! The figures come from each family's own instance-type specification page (vCPUs, memory, the
//! local devices, the network performance and the ENA queue counts of its adapter), the "Amazon
//! EBS optimized instance types" table (the four EBS figures per size), "Instance volume limits"
//! (how many volumes a size holds attached and whether that limit is the volumes' own), the "IP
//! addresses per network interface per instance type" table (the interfaces a size attaches and
//! the addresses each of them takes), "Connection tracking timeouts" and the "CPU cores and
//! threads per CPU core per instance type" table (the core counts a size publishes).

use super::*;

/// The published hardware facts of the eighth generation AWS Graviton general purpose families,
/// one row per instance type.
pub(super) static EIGHTH_GENERATION_GRAVITON_GENERAL_PURPOSE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // M8g — general purpose on AWS Graviton4 with no local instance store, at a sustained 2.8 GHz
    // on the sizes whose cores sit on ONE of the host's processor sockets and 2.7 on the two that
    // carry both.
    PublishedInstanceTypeFacts::of("m8g.medium")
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
    PublishedInstanceTypeFacts::of("m8g.large")
        .ebs(630, 3_600, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.937, GRAVITON4_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .nitro_enclaves(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8g.xlarge")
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
    PublishedInstanceTypeFacts::of("m8g.2xlarge")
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
    PublishedInstanceTypeFacts::of("m8g.4xlarge")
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
    PublishedInstanceTypeFacts::of("m8g.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("15 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8g.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .network("22.5 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8g.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .network("30 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8g.24xlarge")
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
    // The whole host: its cores sit on BOTH processor sockets, which run at the lower sustained
    // frequency that part publishes, and are taken one per socket.
    PublishedInstanceTypeFacts::of("m8g.48xlarge")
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
    // volumes come out of the one pool their host shares between every device. With no local data
    // to carry over, both are offered CloudWatch action based recovery and reboot migration.
    PublishedInstanceTypeFacts::of("m8g.metal-24xl")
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
    PublishedInstanceTypeFacts::of("m8g.metal-48xl")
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
    // M8gd — general purpose on AWS Graviton4, carrying the local NVMe devices its `d` names.
    PublishedInstanceTypeFacts::of("m8gd.medium")
        .ebs(315, 2_500, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 59)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.52, GRAVITON4_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gd.large")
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
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gd.xlarge")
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
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gd.2xlarge")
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
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gd.4xlarge")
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
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    // The first size whose share of the host's EBS allocation IS the ceiling the narrower sizes
    // burst to, and the first offered ENA Express.
    PublishedInstanceTypeFacts::of("m8gd.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, GRAVITON4_LOCAL_DEVICE_GB)
        .network("15 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gd.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .instance_store(3, 950)
        .network("22.5 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gd.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .instance_store(2, GRAVITON4_LOCAL_DEVICE_GB)
        .network("30 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gd.24xlarge")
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
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    // The whole host: its cores sit on BOTH processor sockets, which run at the lower sustained
    // frequency that part publishes, and are taken one per socket.
    PublishedInstanceTypeFacts::of("m8gd.48xlarge")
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
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    // The bare metal sizes: their guests drive the host's network card with no hypervisor between
    // them and it, so each interface is given the queues that card's adapter holds, and their EBS
    // volumes come out of the one pool their host shares between every device.
    PublishedInstanceTypeFacts::of("m8gd.metal-24xl")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(39)
        .instance_store(3, GRAVITON4_LOCAL_DEVICE_GB)
        .network("40 Gigabit")
        .ena_queues(GRAVITON4_FULL_ENA_QUEUES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gd.metal-48xl")
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(79)
        .instance_store(6, GRAVITON4_LOCAL_DEVICE_GB)
        .network("50 Gigabit")
        .ena_queues(GRAVITON4_FULL_ENA_QUEUES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", GRAVITON4_TWO_SOCKET_SUSTAINED_GHZ)
        .ena_srd(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    // M8gn — the same Graviton4 general purpose host with twice its EBS allocation and the
    // adapter built for the network, which is what its `n` names.
    PublishedInstanceTypeFacts::of("m8gn.medium")
        // The narrowest row of the ladder, which is the one that does NOT follow from the share a
        // vCPU holds of the host's 120,000 Mbps and 480,000 IOPS: AWS publishes the floor of the
        // family's table for it — 760 Mbps, 95 MB/s in the column's other unit, and the 2,500 IOPS
        // of that same floor — above the 625 Mbps a single vCPU's share would come to.
        .ebs(760, 2_500, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 25 Gigabit")
        .network_bandwidth(3.125, 25.0)
        .interfaces(2)
        .ipv4_per_interface(4)
        // Two interfaces of the ONE queue a one-vCPU guest's adapter hands each of them.
        .ena_queue_limits(2, 1)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gn.large")
        .ebs(1_250, 5_000, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 30 Gigabit")
        .network_bandwidth(6.25, 30.0)
        // Three interfaces of two queues each, and the two vCPUs of the size as the most one
        // interface may be given.
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .nitro_enclaves(true)
        .flexible_ena_queues(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gn.xlarge")
        .ebs(2_500, 10_000, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 40 Gigabit")
        .network_bandwidth(12.5, 40.0)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gn.2xlarge")
        .ebs(5_000, 20_000, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 50 Gigabit")
        .network_bandwidth(25.0, 50.0)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The first size with a dedicated share of the host's network, which is where ENA Express is
    // offered from — and the first whose share of the host's EBS allocation reaches the ceiling
    // the narrower sizes burst to.
    PublishedInstanceTypeFacts::of("m8gn.4xlarge")
        .ebs(10_000, 40_000, GRAVITON4_BURST_MBPS, GRAVITON4_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .flexible_ena_queues(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gn.8xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(32)
        .interfaces(10)
        .network("100 Gigabit")
        .network_bandwidth(100.0, 100.0)
        .ena_queue_limits(128, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .flexible_ena_queues(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gn.12xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(32)
        .interfaces(12)
        .network("150 Gigabit")
        .network_bandwidth(150.0, 150.0)
        .ena_queues(GRAVITON4_NETWORK_WIDE_ENA_QUEUES)
        .ena_queue_limits(192, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .flexible_ena_queues(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gn.16xlarge")
        .ebs(40_000, 160_000, 40_000, 160_000)
        .dedicated_ebs_attachments(48)
        .interfaces(16)
        .network("200 Gigabit")
        .network_bandwidth(200.0, 200.0)
        .ena_queues(GRAVITON4_NETWORK_WIDE_ENA_QUEUES)
        .ena_queue_limits(256, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .flexible_ena_queues(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8gn.24xlarge")
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(64)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .network("300 Gigabit")
        .network_bandwidth(300.0, 300.0)
        .ena_queues(GRAVITON4_NETWORK_WIDE_ENA_QUEUES)
        .ena_queue_limits(384, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("AWS", GRAVITON4_SUSTAINED_GHZ)
        .flexible_ena_queues(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The whole host: its sustained EBS bandwidth is that host's own ceiling, its cores sit on
    // both of its processor sockets and are taken one per socket at the lower sustained frequency
    // that part publishes, and its 600 Gigabit is carried on TWO network cards, so the published
    // column of ONE of them names the half it carries.
    PublishedInstanceTypeFacts::of("m8gn.48xlarge")
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(
            GRAVITON4_NETWORK_HOST_MBPS,
            480_000,
            GRAVITON4_NETWORK_HOST_MBPS,
            480_000,
        )
        .dedicated_ebs_attachments(128)
        .ebs_cards(GRAVITON4_WHOLE_HOST_CARDS)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .network("600 Gigabit")
        .network_bandwidth(
            GRAVITON4_NETWORK_CARD_GBPS,
            GRAVITON4_NETWORK_CARD_GBPS,
        )
        .network_card(GRAVITON4_NETWORK_CARD_PERFORMANCE)
        .ena_queues(GRAVITON4_NETWORK_WHOLE_HOST_ENA_QUEUES)
        // Each card holds the queues the twelve interfaces IT takes are given together, the
        // instance's twenty-four being spread over its two cards.
        .ena_queue_limits(384, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("AWS", GRAVITON4_TWO_SOCKET_SUSTAINED_GHZ)
        .efa(GRAVITON4_WHOLE_HOST_CARDS)
        .flexible_ena_queues(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
];

/// The size, in GB, of ONE local NVMe device of the AWS Graviton4 general purpose host: the
/// device the sizes from the `8xlarge` up hold whole ones of, and whose fractions the narrower
/// sizes hold one of.
///
/// Read by the memory optimized family on the same host
/// ([`super::eighth_generation_graviton_memory_storage_rows`]) as well: one host, one published
/// device.
pub(super) const GRAVITON4_LOCAL_DEVICE_GB: i64 = 1_900;

/// The EBS bandwidth, in Mbps, the sizes below the host's dedicated share can REACH: the ceiling
/// the rows of those sizes name, whatever share of it each of them sustains.
pub(super) const GRAVITON4_BURST_MBPS: i32 = 10_000;

/// And the I/O operations per second they can reach, on the same terms.
pub(super) const GRAVITON4_BURST_IOPS: i32 = 40_000;

/// The network bandwidth, in Gbps, the NARROW sizes of this host can reach: the ceiling the
/// `Up to` of the three smallest sizes' published column names.
pub(super) const GRAVITON4_NARROW_BURST_GBPS: f64 = 12.5;

/// And the higher ceiling the two sizes above them name, on the same terms.
pub(super) const GRAVITON4_WIDE_BURST_GBPS: f64 = 15.0;

/// The sustained all-core frequency, in GHz, of the AWS Graviton4 processor this generation is
/// built on, as the EC2 User Guide's "Instance types" chapter publishes it for the sizes whose
/// cores sit on ONE of the host's processor sockets.
pub(super) const GRAVITON4_SUSTAINED_GHZ: f64 = 2.8;

/// And the frequency published for the sizes that carry BOTH sockets.
pub(super) const GRAVITON4_TWO_SOCKET_SUSTAINED_GHZ: f64 = 2.7;

/// The sustained EBS bandwidth, in Mbps, of a WHOLE host of the network optimized family: 625
/// Mbps for each of its 192 vCPUs, the share its ladder carries all the way up rather than
/// stopping at a ceiling below it.
const GRAVITON4_NETWORK_HOST_MBPS: i32 = 120_000;

/// The cards the size that holds that whole host carries: one per processor socket, for its
/// network, for the Elastic Fabric Adapters it is offered and for the EBS hardware its volumes
/// are attached to alike.
const GRAVITON4_WHOLE_HOST_CARDS: i32 = 2;

/// The bandwidth, in Gbps, ONE of those two network cards carries: half the host's published 600
/// Gigabit, the cards of one instance being identical.
const GRAVITON4_NETWORK_CARD_GBPS: f64 = 300.0;

/// And the published "Network performance" column of one of them, which names what that CARD
/// carries rather than the whole instance's 600 Gigabit.
const GRAVITON4_NETWORK_CARD_PERFORMANCE: &str = "300 Gigabit";

/// The ENA queues one interface of a network optimized size from the `12xlarge` up is given by
/// default: the next step of that adapter's published ladder above the eight a size that shares
/// the host is handed.
const GRAVITON4_NETWORK_WIDE_ENA_QUEUES: i32 = 16;

/// And the count the size that holds the WHOLE host is given: the queues of the whole adapter.
const GRAVITON4_NETWORK_WHOLE_HOST_ENA_QUEUES: i32 = 32;
