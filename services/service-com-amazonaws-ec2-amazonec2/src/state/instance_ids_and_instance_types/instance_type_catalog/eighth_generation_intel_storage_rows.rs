// SPDX-License-Identifier: CC0-1.0

//! The published rows of the eighth generation Intel GENERAL PURPOSE family that carries local
//! NVMe devices, read through [`super::published_instance_type_facts`] like every other row of the
//! catalog.
//!
//! The family sits on the same Intel Xeon 6 host as the compute optimized family with the same `d`
//! ([`super::intel_nvme_compute_rows`]) — one host of 384 vCPUs at a sustained
//! [`XEON6_SUSTAINED_GHZ`], twice the width of the generation before it — and differs from it only
//! in the memory it is offered per vCPU, which follows from its name and not from its hardware. So
//! every HARDWARE figure of a size is that host's, read off that sibling's row for the same size:
//! the four EBS figures and the volumes the size holds attached, the network column and the pair of
//! Gbps figures behind it, the interfaces it attaches and the addresses each of those takes, the
//! ENA queue counts of that host's adapter, its local devices, the core counts it can be configured
//! with and the features its processor publishes.
//!
//! What the family publishes that no function of a size suffix yields:
//!
//! * its EBS volumes are attached to hardware of the type's own rather than out of the pool shared
//!   with its interfaces and its devices, so every size — the bare metal ones included — reports the
//!   `dedicated` kind of limit and the volumes of its own row.
//! * its network and EBS bandwidth is CONFIGURABLE, so every size publishes the weightings a launch
//!   may ask for, and its connection tracking holds an established TCP connection for the much
//!   shorter idle timeout this hardware generation publishes.
//! * no size is offered On-Demand hibernation or reboot migration: the local data of the instance
//!   store its `d` names is what neither could carry over. A local PTP hardware clock is offered on
//!   every size, the bare metal ones included.
//! * it takes no interface attachment from a secondary network, so no private address at all is
//!   available on one, and the packets of a session cannot be copied under its guest.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory, the
//! network performance, the local devices and the ENA queue counts of its adapter), the "Amazon EBS
//! optimized instance types" table (the four EBS figures per size), "Instance volume limits",
//! "Connection tracking timeouts", the "IP addresses per network interface per instance type" table
//! and the "CPU cores and threads per CPU core per instance type" one.

use super::*;
// The figures of the host this family shares with its compute optimized sibling, read from that
// sibling's rows: one host, one published set of figures rather than the same numbers written
// twice.
use super::intel_nvme_compute_rows::{
    HALF_HOST_BARE_METAL_EBS_ATTACHMENTS, TWICE_THE_CORE_GROUP, XEON6_2XLARGE_BASELINE_GBPS,
    XEON6_4XLARGE_BASELINE_GBPS, XEON6_BURST_GBPS, XEON6_BURST_NETWORK_PERFORMANCE,
    XEON6_FULL_ENA_QUEUES, XEON6_HALF_HOST_CORE_STEP, XEON6_LARGE_BASELINE_GBPS,
    XEON6_LOCAL_DEVICE_GB, XEON6_MINIMUM_PAIRED_CORES, XEON6_PAIRED_CORE_STEP,
    XEON6_SHARED_HOST_ENA_QUEUES, XEON6_WHOLE_HOST_CORE_STEP,
    XEON6_WHOLE_HOST_NETWORK_PERFORMANCE, XEON6_WIDE_SIZE_ENA_QUEUES, XEON6_WIDER_BURST_GBPS,
    XEON6_WIDER_BURST_NETWORK_PERFORMANCE, XEON6_XLARGE_BASELINE_GBPS,
};

/// The published hardware facts of the eighth generation Intel general purpose family with local
/// NVMe devices, one row per instance type.
pub(super) static EIGHTH_GENERATION_INTEL_STORAGE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("m8id.large")
        .ebs(650, 3_600, XEON6_BURST_MBPS, XEON6_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 118)
        .ipv4_per_interface(20)
        .network(XEON6_BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(XEON6_LARGE_BASELINE_GBPS, XEON6_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(2)
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8id.xlarge")
        .ebs(1_250, 6_000, XEON6_BURST_MBPS, XEON6_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 237)
        .ipv4_per_interface(30)
        .network(XEON6_BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(XEON6_XLARGE_BASELINE_GBPS, XEON6_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(4)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8id.2xlarge")
        .ebs(2_500, 12_000, XEON6_BURST_MBPS, XEON6_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 474)
        .ipv4_per_interface(30)
        .network(XEON6_WIDER_BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(XEON6_2XLARGE_BASELINE_GBPS, XEON6_WIDER_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_SHARED_HOST_ENA_QUEUES)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8id.4xlarge")
        .ebs(5_000, 20_000, XEON6_BURST_MBPS, XEON6_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 950)
        .ipv4_per_interface(50)
        .network(XEON6_WIDER_BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(XEON6_4XLARGE_BASELINE_GBPS, XEON6_WIDER_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_SHARED_HOST_ENA_QUEUES)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The first size whose share of the host's EBS allocation IS the ceiling the narrower sizes
    // burst to, and the first offered ENA Express.
    PublishedInstanceTypeFacts::of("m8id.8xlarge")
        .ebs(XEON6_BURST_MBPS, XEON6_BURST_IOPS, XEON6_BURST_MBPS, XEON6_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 1_900)
        .interfaces(10)
        .ipv4_per_interface(50)
        .network("15 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_SHARED_HOST_ENA_QUEUES)
        .ena_queue_limits(128, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(true)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8id.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 2_850)
        .interfaces(12)
        .ipv4_per_interface(50)
        .network("22.5 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_WIDE_SIZE_ENA_QUEUES)
        .ena_queue_limits(192, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(true)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8id.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .instance_store(1, XEON6_LOCAL_DEVICE_GB)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network("30 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_WIDE_SIZE_ENA_QUEUES)
        .ena_queue_limits(256, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(true)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8id.24xlarge")
        .cores_in_steps_of(XEON6_PAIRED_CORE_STEP)
        .cores_from(XEON6_MINIMUM_PAIRED_CORES)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .instance_store(2, 2_850)
        // The published interface count of this width of the host, which is the one the
        // `16xlarge` carries: the host's ladder stops climbing here rather than at the width
        // above.
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network("40 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_WIDE_SIZE_ENA_QUEUES)
        .ena_queue_limits(384, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(true)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8id.32xlarge")
        .cores_in_steps_of(XEON6_PAIRED_CORE_STEP)
        .cores_from(XEON6_MINIMUM_PAIRED_CORES)
        .ebs(40_000, 160_000, 40_000, 160_000)
        // The step of the published limit ladder between the 64 the size below carries and the
        // 128 the size above does, which is the host's own figure for this width of it.
        .dedicated_ebs_attachments(88)
        .instance_store(2, XEON6_LOCAL_DEVICE_GB)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network("50 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_WIDE_SIZE_ENA_QUEUES)
        .ena_queue_limits(512, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(true)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8id.48xlarge")
        .cores_in_steps_of(XEON6_HALF_HOST_CORE_STEP)
        .cores_from(XEON6_HALF_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(128)
        .instance_store(3, XEON6_LOCAL_DEVICE_GB)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network("75 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_FULL_ENA_QUEUES)
        .ena_queue_limits(
            WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(true)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8id.96xlarge")
        .cores_in_steps_of(XEON6_WHOLE_HOST_CORE_STEP)
        .cores_from(XEON6_WHOLE_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(80_000, 480_000, 80_000, 480_000)
        .dedicated_ebs_attachments(128)
        .instance_store(6, XEON6_LOCAL_DEVICE_GB)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network(XEON6_WHOLE_HOST_NETWORK_PERFORMANCE)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_FULL_ENA_QUEUES)
        .ena_queue_limits(
            XEON6_WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(true)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The bare metal sizes run the caller's software on the host with no hypervisor under it, so
    // each publishes the volume limit of its own width, boots the host's own firmware — the legacy
    // BIOS mode alone — and drives the adapter directly, which is what lets its ENA queue count be
    // reconfigured. Neither publishes
    // the nested virtualization or the bare metal compatibility a guest's processor does, there
    // being no guest.
    PublishedInstanceTypeFacts::of("m8id.metal-48xl")
        .cores_in_steps_of(XEON6_HALF_HOST_CORE_STEP)
        .cores_from(XEON6_HALF_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(HALF_HOST_BARE_METAL_EBS_ATTACHMENTS)
        .instance_store(3, XEON6_LOCAL_DEVICE_GB)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network("75 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .flexible_ena_queues(true)
        .ena_queues(XEON6_FULL_ENA_QUEUES)
        .ena_queue_limits(
            WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(true)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8id.metal-96xl")
        .cores_in_steps_of(XEON6_WHOLE_HOST_CORE_STEP)
        .cores_from(XEON6_WHOLE_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(80_000, 480_000, 80_000, 480_000)
        .dedicated_ebs_attachments(79)
        .instance_store(6, XEON6_LOCAL_DEVICE_GB)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network(XEON6_WHOLE_HOST_NETWORK_PERFORMANCE)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .flexible_ena_queues(true)
        .ena_queues(XEON6_FULL_ENA_QUEUES)
        .ena_queue_limits(
            XEON6_WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(true)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
];

/// The EBS bandwidth, in Mbps, the sizes of this host below its dedicated share can REACH: the
/// share the first dedicated size holds, which is the ceiling each narrower size's row names.
pub(super) const XEON6_BURST_MBPS: i32 = 10_000;

/// And the I/O operations per second they can reach, on the same terms.
pub(super) const XEON6_BURST_IOPS: i32 = 40_000;
