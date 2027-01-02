// SPDX-License-Identifier: CC0-1.0

//! The published rows of the eighth generation Intel MEMORY-RICH family — X8i — read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! The family is carved out of the same 384-vCPU Intel Xeon 6 host as the general purpose families
//! beside it ([`super::intel_nvme_compute_rows`] and
//! [`super::eighth_generation_intel_storage_rows`]), with the extra memory its `x` names rather
//! than the memory of a general purpose size and with NO local instance store at all. One host
//! publishes ONE column at each width, so every hardware figure of a row here is that host's
//! figure for the width the row names — and none of them follows from the size multiplier, which
//! is why the rows exist.
//!
//! What they carry:
//!
//! * the EBS figures are that host's rows of "Amazon EBS optimized instance types" — 650 Mbps and
//!   3,600 IOPS on the narrowest size, then 1,250 Mbps and 5,000 IOPS per `xlarge` of width, a
//!   baseline the sizes below the `8xlarge` burst above up to [`XEON6_BURST_MBPS`] and
//!   [`XEON6_BURST_IOPS`], then dedicated bandwidth from that size up, which stops climbing at the
//!   host's own 80,000 Mbps while the IOPS go on to 480,000.
//! * those volumes are attached to EBS hardware of the type's own rather than out of the pool
//!   shared with its interfaces, so every size reports the `dedicated` kind of limit and the
//!   volumes of its own row: 32 up to the `12xlarge`, then 48, 64, the 88 of the step between that
//!   and the published ceiling of 128, and that ceiling as the size grows, while each BARE METAL
//!   size reports the figure published for its own width of the host.
//! * its network and EBS bandwidth is CONFIGURABLE, so every size publishes the bandwidth
//!   weightings a launch may ask for, and the network column is the host's: the two narrowest
//!   sizes sustain a share under [`XEON6_BURST_GBPS`], the next two under
//!   [`XEON6_WIDER_BURST_GBPS`], and every wider size holds a dedicated share up to the whole
//!   host's [`XEON6_WHOLE_HOST_NETWORK_PERFORMANCE`].
//! * the interfaces a size attaches and the addresses one of them takes are that host's published
//!   rows, its adapter hands an interface a queue per vCPU up to [`XEON6_SHARED_HOST_ENA_QUEUES`],
//!   then [`XEON6_WIDE_SIZE_ENA_QUEUES`] from the `12xlarge` and the whole adapter's
//!   [`XEON6_FULL_ENA_QUEUES`] from the size that holds half the host, one card holds four queues
//!   for each of the size's vCPUs, one interface may be given up to the published ceiling of its
//!   own width, and no size takes an interface beyond the ones it publishes once those queues are
//!   configured.
//! * its connection tracking applies the shorter established-TCP idle timeout this hardware
//!   generation publishes, it takes no interface attachment from a secondary network — so no
//!   private address at all is available on one — the packets of a session cannot be copied under
//!   its guest, On-Demand hibernation is offered on the sizes whose memory is under the published
//!   ceiling for it and on no wider size, and its processor publishes the hypervisor it runs inside
//!   the guest beside the compatibility of that guest with the host's bare metal size.
//! * the Elastic Fabric Adapter is offered from the size that holds half the host up, the bare
//!   metal sizes included; those sizes boot the host's own firmware — the legacy BIOS mode alone —
//!   drive the adapter directly, which is what lets their ENA queue count be reconfigured, and
//!   carry the local PTP hardware clock of this generation.
//! * from the `24xlarge` up its cores sit on hardware enabled in GROUPS, so the counts such a size
//!   publishes are the multiples of its group from twice that group up: two at a time up to the
//!   `32xlarge`, three on the size that holds half the host, four on the one that holds two thirds
//!   of it and six on the one that holds all of it, whose cores sit on both processor sockets.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory, the
//! network column and the ENA queue counts of its adapter), the "Amazon EBS optimized instance
//! types" table, "Instance volume limits", "Connection tracking timeouts", the "IP addresses per
//! network interface per instance type" table and the "CPU cores and threads per CPU core per
//! instance type" one.

use super::*;
// The published columns of this Xeon 6 host, read from the rows of the families already carved out
// of the SAME hardware: one host, one network ladder, one set of core groups and one EBS ceiling,
// rather than those figures written once per family.
use super::eighth_generation_intel_storage_rows::{XEON6_BURST_IOPS, XEON6_BURST_MBPS};
use super::intel_nvme_compute_rows::{
    HALF_HOST_BARE_METAL_EBS_ATTACHMENTS, TWICE_THE_CORE_GROUP, XEON6_2XLARGE_BASELINE_GBPS,
    XEON6_4XLARGE_BASELINE_GBPS, XEON6_BURST_GBPS, XEON6_BURST_NETWORK_PERFORMANCE,
    XEON6_FULL_ENA_QUEUES, XEON6_HALF_HOST_CORE_STEP, XEON6_LARGE_BASELINE_GBPS,
    XEON6_MINIMUM_PAIRED_CORES, XEON6_PAIRED_CORE_STEP, XEON6_SHARED_HOST_ENA_QUEUES,
    XEON6_WHOLE_HOST_CORE_STEP, XEON6_WHOLE_HOST_NETWORK_PERFORMANCE, XEON6_WIDER_BURST_GBPS,
    XEON6_WIDER_BURST_NETWORK_PERFORMANCE, XEON6_WIDE_SIZE_ENA_QUEUES,
    XEON6_XLARGE_BASELINE_GBPS,
};

/// The ENA queues ONE network card of the `64xlarge` holds (`NetworkCardInfo$MaximumEnaQueueCount`)
/// — four queues for each of its 256 vCPUs, which is the count this adapter's published ladder
/// carries at every width of the host.
const XEON6_TWO_THIRDS_HOST_ENA_QUEUES_PER_CARD: i32 = 1_024;

/// The step the published core counts of that width go up in (`VCpuInfo$ValidCores`): the host
/// enables its cores in the same number of GROUPS at every width, so the group of a size holding
/// two thirds of it is four cores where the size holding half publishes three and the one holding
/// all of it publishes six.
const XEON6_TWO_THIRDS_HOST_CORE_STEP: i32 = 4;

/// The published hardware facts of the eighth generation Intel memory-rich family, one row per
/// instance type.
pub(super) static EIGHTH_GENERATION_INTEL_MEMORY_RICH_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("x8i.large")
        .ebs(650, 3_600, XEON6_BURST_MBPS, XEON6_BURST_IOPS)
        .dedicated_ebs_attachments(32)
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
        // The memory of this width is under the ceiling AWS publishes hibernation up to, which the
        // wider sizes of a family carrying this much memory per vCPU pass.
        .hibernation(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8i.xlarge")
        .ebs(1_250, 6_000, XEON6_BURST_MBPS, XEON6_BURST_IOPS)
        .dedicated_ebs_attachments(32)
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
        .hibernation(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8i.2xlarge")
        .ebs(2_500, 12_000, XEON6_BURST_MBPS, XEON6_BURST_IOPS)
        .dedicated_ebs_attachments(32)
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
        .hibernation(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8i.4xlarge")
        .ebs(5_000, 20_000, XEON6_BURST_MBPS, XEON6_BURST_IOPS)
        .dedicated_ebs_attachments(32)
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
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The first size whose share of the host's EBS allocation IS the ceiling the narrower sizes
    // burst to, and the first offered ENA Express.
    PublishedInstanceTypeFacts::of("x8i.8xlarge")
        .ebs(XEON6_BURST_MBPS, XEON6_BURST_IOPS, XEON6_BURST_MBPS, XEON6_BURST_IOPS)
        .dedicated_ebs_attachments(32)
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
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8i.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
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
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8i.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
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
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8i.24xlarge")
        .cores_in_steps_of(XEON6_PAIRED_CORE_STEP)
        .cores_from(XEON6_MINIMUM_PAIRED_CORES)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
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
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8i.32xlarge")
        .cores_in_steps_of(XEON6_PAIRED_CORE_STEP)
        .cores_from(XEON6_MINIMUM_PAIRED_CORES)
        .ebs(40_000, 160_000, 40_000, 160_000)
        // The step of the published limit ladder between the 64 the size below carries and the
        // 128 the wider sizes do, which is the host's own figure for this width of it.
        .dedicated_ebs_attachments(88)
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
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The size that holds HALF the host takes its cores in the groups of three that hardware
    // enables them in, from two groups up, and is the first offered an Elastic Fabric Adapter.
    PublishedInstanceTypeFacts::of("x8i.48xlarge")
        .cores_in_steps_of(XEON6_HALF_HOST_CORE_STEP)
        .cores_from(XEON6_HALF_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(128)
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
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The width between half the host and all of it: its network column and its EBS figures are
    // the rungs published for that width: the EBS bandwidth the rung between the one the size
    // holding half the host carries and the host's own ceiling, with the IOPS its vCPUs come to.
    // Its cores are taken four at a time, the group this host enables them in at that width.
    PublishedInstanceTypeFacts::of("x8i.64xlarge")
        .cores_in_steps_of(XEON6_TWO_THIRDS_HOST_CORE_STEP)
        .cores_from(XEON6_TWO_THIRDS_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(70_000, 320_000, 70_000, 320_000)
        .dedicated_ebs_attachments(128)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network("80 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_FULL_ENA_QUEUES)
        .ena_queue_limits(
            XEON6_TWO_THIRDS_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(true)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The whole host: its cores sit on both processor sockets and are published in sixes.
    PublishedInstanceTypeFacts::of("x8i.96xlarge")
        .cores_in_steps_of(XEON6_WHOLE_HOST_CORE_STEP)
        .cores_from(XEON6_WHOLE_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(80_000, 480_000, 80_000, 480_000)
        .dedicated_ebs_attachments(128)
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
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The bare metal sizes run the caller's software on the host with no hypervisor under it, so
    // each publishes the volume limit of its own width, boots the host's own firmware — the legacy
    // BIOS mode alone — and drives the adapter directly, which is what lets its ENA queue count be
    // reconfigured. Neither publishes the nested virtualization or the bare metal compatibility a
    // guest's processor does, there being no guest, and a move to another host on a user-initiated
    // reboot needs the hypervisor neither has.
    PublishedInstanceTypeFacts::of("x8i.metal-48xl")
        .cores_in_steps_of(XEON6_HALF_HOST_CORE_STEP)
        .cores_from(XEON6_HALF_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(HALF_HOST_BARE_METAL_EBS_ATTACHMENTS)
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
        .auto_recovery(true)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("x8i.metal-96xl")
        .cores_in_steps_of(XEON6_WHOLE_HOST_CORE_STEP)
        .cores_from(XEON6_WHOLE_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(80_000, 480_000, 80_000, 480_000)
        // The volumes its HOST's own pool leaves once every other device of the whole host is
        // attached, which is the figure published for this width rather than the 128 ceiling its
        // virtualized twin carries.
        .dedicated_ebs_attachments(79)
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
        .auto_recovery(true)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
];
