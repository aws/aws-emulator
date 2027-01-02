// SPDX-License-Identifier: CC0-1.0

//! The published rows of the newest-generation AWS Graviton storage optimized family whose local
//! store is the EXTENDED one its `e` names, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! The same 192-vCPU host as the storage optimized family without that letter
//! ([`super::newest_generation_graviton_storage_rows`]) and as the compute, general purpose and
//! memory optimized families of the generation, carrying local NVMe devices of
//! [`EXTENDED_DEVICE_GB`] apiece — sixteen of them on a whole host, so the share a size holds is
//! one device of a fraction of that size at the narrowest size of the ladder, two of those
//! fractions at the `2xlarge`, one whole device at the `3xlarge` and whole devices from there up.
//!
//! Every figure that is the HOST's is the one its sibling families publish: the sustained
//! frequency of its processor, its network ladder, the interfaces a size attaches and the
//! addresses each of them carries, the ENA queues its adapter hands an interface, the bandwidth
//! weightings a launch may ask for, and the shorter idle timeout its connection tracking holds an
//! established TCP connection for.
//!
//! What this family publishes that no function of the size yields:
//!
//! * its EBS figures: 312.5 Mbps and 1,250 IOPS per vCPU, which the sizes below the `12xlarge`
//!   publish as a baseline they burst above up to 10,000 Mbps and 40,000 IOPS, and which is
//!   dedicated from that width up — the whole host's own 60,000 Mbps and 240,000 IOPS on the sizes
//!   that hold it.
//! * how many EBS volumes a size holds attached, and whether that limit is the volumes' own: its
//!   volumes are attached to EBS hardware of the type's own, so every size reports the `dedicated`
//!   kind — 32 volumes up to the `12xlarge`, then 48, 64 and 128 as the size grows, and the 79 a
//!   whole host of this generation holds on the bare metal size.
//! * the host features its local data costs it: no size is offered reboot migration, the bare
//!   metal one included, the data of an instance store being what such a migration could not carry
//!   over, nor is the bare metal size offered CloudWatch action based recovery, which brings an
//!   instance up on another host where that data is not — while the PTP hardware clock of this
//!   hardware generation is offered on every size. On-Demand hibernation is offered up to the
//!   memory the hibernation prerequisites bound an instance at, so the sizes above the `3xlarge`
//!   are not offered it; ENA Express from the `12xlarge`, the narrowest size whose share of the
//!   host is its own rather than a ceiling it bursts to, and on the bare metal size, whose guest
//!   drives the host's network card itself; the Elastic Fabric Adapter on the two sizes that hold
//!   a whole host. The virtual trusted platform module, which the hypervisor provides, is not
//!   offered on the bare metal size, and neither is a change to the number of ENA queues, there
//!   being no hypervisor under its guest to hand that card's queues out again. No size takes an
//!   interface attachment from a secondary network — so no private address at all is available on
//!   one — and the packets of a session cannot be copied under its guest.
//! * the core counts a size can be configured with: the cores of this hardware are enabled in
//!   PAIRS from four up on every size wide enough to hold more than one pair, so such a size
//!   publishes the even counts from four up to its own, while the `xlarge`, whose four cores are
//!   one pair and a pair, publishes every count up to them.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory, the
//! local devices, the network performance and the ENA queue counts of its adapter), the "Amazon
//! EBS optimized instance types" table (the four EBS figures per size), "Instance volume limits"
//! (how many volumes a size holds attached and whether that limit is the volumes' own), the "IP
//! addresses per network interface per instance type" table (the interfaces a size attaches and
//! the addresses each of them takes) and the "CPU cores and threads per CPU core per instance
//! type" table (the core counts a size publishes).

use super::*;
// The core ladder of this host and the figures of its storage optimized sibling, read from their
// own rows: one host, one set of published figures, rather than the same numbers written twice.
use super::newest_generation_graviton_storage_compute_rows::{
    GRAVITON_CORE_PAIR_STEP, GRAVITON_MINIMUM_PAIRED_CORES,
};
use super::newest_generation_graviton_storage_rows::{
    STORAGE_BURST_IOPS, STORAGE_BURST_MBPS, WHOLE_HOST_NETWORK_PERFORMANCE,
};

/// The size, in GB, of ONE local NVMe device of this family: the extended device its `e` names,
/// sixteen of which a whole host carries.
pub(super) const EXTENDED_DEVICE_GB: i64 = 7_500;

/// The size, in GB, of the device a size whose share of the host's storage is BELOW a whole one
/// holds instead: the `xlarge`'s share, which the `2xlarge` holds two of.
const EXTENDED_PART_DEVICE_GB: i64 = 2_500;

/// The private IPv4 addresses each interface of a size below the `12xlarge` takes, as this
/// hardware generation's published "IP addresses per network interface per instance type" table
/// carries them for those widths — not the count the earlier ladder's step gives them.
const NARROW_IPV4_PER_INTERFACE: i32 = 30;

/// And the count each interface of a size from the `12xlarge` to the `18xlarge` takes, on the
/// same terms.
const WIDE_IPV4_PER_INTERFACE: i32 = 50;

/// The published hardware facts of the newest generation AWS Graviton extended-storage family,
/// one row per instance type.
pub(super) static NEWEST_GENERATION_GRAVITON_EXTENDED_STORAGE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("i9ge.xlarge")
        .ebs(1_250, 5_000, STORAGE_BURST_MBPS, STORAGE_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, EXTENDED_PART_DEVICE_GB)
        .network("Up to 15 Gigabit")
        // The share of the host this size holds, under the ceiling its published column names.
        .network_bandwidth(2.1, 15.0)
        .ipv4_per_interface(NARROW_IPV4_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        // The transport of ENA Express needs more of the host's network than the shares the sizes
        // under the `12xlarge` hold, so the published list of the types offered it leaves them
        // out.
        .ena_srd(false)
        .hibernation(true)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i9ge.2xlarge")
        .ebs(2_500, 10_000, STORAGE_BURST_MBPS, STORAGE_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(2, EXTENDED_PART_DEVICE_GB)
        .network("Up to 17 Gigabit")
        .network_bandwidth(4.25, 17.0)
        .ipv4_per_interface(NARROW_IPV4_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .cores_in_steps_of(GRAVITON_CORE_PAIR_STEP)
        .cores_from(GRAVITON_MINIMUM_PAIRED_CORES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .ena_srd(false)
        .hibernation(true)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i9ge.3xlarge")
        .ebs(3_750, 15_000, STORAGE_BURST_MBPS, STORAGE_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        // The narrowest size whose share of the host's storage IS a whole device.
        .instance_store(1, EXTENDED_DEVICE_GB)
        .network("Up to 17 Gigabit")
        .network_bandwidth(6.25, 17.0)
        .interfaces(6)
        .ipv4_per_interface(NARROW_IPV4_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .cores_in_steps_of(GRAVITON_CORE_PAIR_STEP)
        .cores_from(GRAVITON_MINIMUM_PAIRED_CORES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .ena_srd(false)
        .hibernation(true)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i9ge.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        // A quarter of the host: four of its sixteen devices.
        .instance_store(4, EXTENDED_DEVICE_GB)
        .network("25 Gigabit")
        .network_bandwidth(25.0, 25.0)
        .interfaces(12)
        .ipv4_per_interface(WIDE_IPV4_PER_INTERFACE)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .cores_in_steps_of(GRAVITON_CORE_PAIR_STEP)
        .cores_from(GRAVITON_MINIMUM_PAIRED_CORES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i9ge.18xlarge")
        .ebs(22_500, 90_000, 22_500, 90_000)
        .dedicated_ebs_attachments(48)
        // Three eighths of the host: six of its sixteen devices.
        .instance_store(6, EXTENDED_DEVICE_GB)
        .network("37.5 Gigabit")
        .network_bandwidth(37.5, 37.5)
        .interfaces(16)
        .ipv4_per_interface(WIDE_IPV4_PER_INTERFACE)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .cores_in_steps_of(GRAVITON_CORE_PAIR_STEP)
        .cores_from(GRAVITON_MINIMUM_PAIRED_CORES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i9ge.24xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        // Half the host: eight of its sixteen devices.
        .instance_store(8, EXTENDED_DEVICE_GB)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .cores_in_steps_of(GRAVITON_CORE_PAIR_STEP)
        .cores_from(GRAVITON_MINIMUM_PAIRED_CORES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i9ge.48xlarge")
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(128)
        // The whole host: its sixteen devices, whole.
        .instance_store(16, EXTENDED_DEVICE_GB)
        .network(WHOLE_HOST_NETWORK_PERFORMANCE)
        .network_bandwidth(
            NEWEST_GENERATION_GRAVITON_HOST_GBPS,
            NEWEST_GENERATION_GRAVITON_HOST_GBPS,
        )
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(NEWEST_GENERATION_GRAVITON_ENA_QUEUES)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .cores_in_steps_of(GRAVITON_CORE_PAIR_STEP)
        .cores_from(GRAVITON_MINIMUM_PAIRED_CORES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .efa(1)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i9ge.metal-48xl")
        .ebs(60_000, 240_000, 60_000, 240_000)
        // The volumes a whole host of this generation holds attached, on EBS hardware of the
        // type's own rather than out of a pool shared with its other devices.
        .dedicated_ebs_attachments(79)
        .instance_store(16, EXTENDED_DEVICE_GB)
        .network(WHOLE_HOST_NETWORK_PERFORMANCE)
        .network_bandwidth(
            NEWEST_GENERATION_GRAVITON_HOST_GBPS,
            NEWEST_GENERATION_GRAVITON_HOST_GBPS,
        )
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(NEWEST_GENERATION_GRAVITON_ENA_QUEUES)
        // Its guest drives the host's network card with no hypervisor between them and it, so the
        // queues of that card are not reconfigured: the published row carries no ceiling such a
        // change would be held to.
        .flexible_ena_queues(false)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .efa(1)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        // The host's own features rather than a hypervisor's, exactly as its sibling family's
        // bare metal size publishes them.
        .ena_srd(true)
        .auto_recovery(false)
        .nitro_tpm(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
];
