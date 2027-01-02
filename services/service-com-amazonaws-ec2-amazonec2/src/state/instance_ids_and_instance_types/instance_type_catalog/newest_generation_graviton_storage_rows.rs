// SPDX-License-Identifier: CC0-1.0

//! The published rows of the STORAGE optimized family on the newest AWS Graviton hardware, read
//! through [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! The family is carved out of the same 192-vCPU host as the compute, general purpose and memory
//! optimized families of that generation
//! ([`super::newest_generation_graviton_storage_memory_rows`] carries the memory optimized one
//! with the same local devices), so every figure a size publishes that is the HOST's is theirs
//! too: the sustained frequency of its processor, its network ladder, the interfaces a size
//! attaches and the addresses each of them carries, the ENA queues its adapter hands an interface,
//! the bandwidth weightings a launch may ask for and the shorter idle timeout its connection
//! tracking holds an established TCP connection for.
//!
//! What this family publishes that no function of the size yields:
//!
//! * the local NVMe devices it is built around: eight [`STORAGE_DEVICE_GB`] devices on a whole
//!   host, so the share a size holds is the whole devices its share of the host covers and a third
//!   of one device at the narrowest size of the ladder.
//! * its EBS figures: 312.5 Mbps and 1,250 IOPS per vCPU, which the narrowest size publishes as a
//!   baseline it bursts above up to [`STORAGE_BURST_MBPS`] and [`STORAGE_BURST_IOPS`] and which is
//!   dedicated from the `12xlarge` up — the whole host's own 60,000 Mbps and 240,000 IOPS on the
//!   sizes that hold it.
//! * how many EBS volumes a size holds attached, and whether that limit is the volumes' own: its
//!   volumes are attached to EBS hardware of the type's own, so every size reports the `dedicated`
//!   kind — 32 volumes up to the `12xlarge`, then 48, 64 and 128 as the size grows, and the 79 a
//!   whole host of this generation holds on the bare metal size.
//! * the host features its local data costs it: no size is offered reboot migration, the bare
//!   metal one included, the data of an instance store being what such a migration could not carry
//!   over, nor is the bare metal size offered CloudWatch action based recovery, which brings an
//!   instance up on another host where that data is not — while the PTP hardware clock of this
//!   hardware generation is offered on every size. On-Demand hibernation is offered up to the
//!   memory the hibernation prerequisites bound an instance at, so the sizes above the narrowest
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
//!   publishes the even counts from four up to its own.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory, the
//! local devices, the network performance and the ENA queue counts of its adapter), the "Amazon
//! EBS optimized instance types" table (the four EBS figures per size), "Instance volume limits"
//! (how many volumes a size holds attached and whether that limit is the volumes' own), the "IP
//! addresses per network interface per instance type" table (the interfaces a size attaches and
//! the addresses each of them takes) and the "CPU cores and threads per CPU core per instance
//! type" table (the core counts a size publishes).

use super::*;
// The core ladder of this host, read from the rows of the compute optimized family that sits on
// it: one host, one published way of enabling its cores, rather than the same figures written
// twice.
use super::newest_generation_graviton_storage_compute_rows::{
    GRAVITON_CORE_PAIR_STEP, GRAVITON_MINIMUM_PAIRED_CORES,
};

/// The size, in GB, of ONE local NVMe device of this family: the device a whole host carries
/// eight of.
pub(super) const STORAGE_DEVICE_GB: i64 = 5_625;

/// The size, in GB, of the device the narrowest size of the ladder holds instead: a third of one
/// of those devices, its share of the host's storage being below a whole device.
const STORAGE_THIRD_DEVICE_GB: i64 = 1_875;

/// The EBS bandwidth, in Mbps, a size whose share of the host's EBS allocation is below the
/// published ceiling can REACH: the ceiling its row names, whatever share of it that size
/// sustains.
pub(super) const STORAGE_BURST_MBPS: i32 = 10_000;

/// And the I/O operations per second such a size can reach, on the same terms.
pub(super) const STORAGE_BURST_IOPS: i32 = 40_000;

/// "The network performance" a size that holds a WHOLE host of this hardware generation
/// publishes, as the published column writes it: the figure
/// [`NEWEST_GENERATION_GRAVITON_HOST_GBPS`] names, which such a size both sustains and reaches,
/// there being no wider share of the host to burst into.
pub(super) const WHOLE_HOST_NETWORK_PERFORMANCE: &str = "100 Gigabit";

/// The published hardware facts of the newest generation AWS Graviton storage optimized family,
/// one row per instance type.
pub(super) static NEWEST_GENERATION_GRAVITON_STORAGE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("i9g.2xlarge")
        .ebs(2_500, 10_000, STORAGE_BURST_MBPS, STORAGE_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, STORAGE_THIRD_DEVICE_GB)
        // The share of the host this size holds, under the ceiling its published column names.
        .network("Up to 17 Gigabit")
        .network_bandwidth(4.25, 17.0)
        .ipv4_per_interface(30)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .cores_in_steps_of(GRAVITON_CORE_PAIR_STEP)
        .cores_from(GRAVITON_MINIMUM_PAIRED_CORES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        // The transport of ENA Express needs more of the host's network than the share this size
        // holds under its ceiling carries, so the published list of the types offered it leaves
        // this size out.
        .ena_srd(false)
        .hibernation(true)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i9g.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        // A quarter of the host: two of its eight devices.
        .instance_store(2, STORAGE_DEVICE_GB)
        .network("25 Gigabit")
        .network_bandwidth(25.0, 25.0)
        .interfaces(12)
        .ipv4_per_interface(50)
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
    PublishedInstanceTypeFacts::of("i9g.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        // A third of the host, which this hardware publishes as three whole devices: the eight
        // devices of one host are not split between the instances that share it.
        .instance_store(3, STORAGE_DEVICE_GB)
        .network("34 Gigabit")
        .network_bandwidth(34.0, 34.0)
        .interfaces(16)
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
    PublishedInstanceTypeFacts::of("i9g.24xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        // Half the host: four of its eight devices.
        .instance_store(4, STORAGE_DEVICE_GB)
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
    PublishedInstanceTypeFacts::of("i9g.48xlarge")
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(128)
        // The whole host: its eight devices, whole.
        .instance_store(8, STORAGE_DEVICE_GB)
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
    PublishedInstanceTypeFacts::of("i9g.metal-48xl")
        .ebs(60_000, 240_000, 60_000, 240_000)
        // The volumes a whole host of this generation holds attached, on EBS hardware of the
        // type's own rather than out of a pool shared with its other devices.
        .dedicated_ebs_attachments(79)
        .instance_store(8, STORAGE_DEVICE_GB)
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
        // The host's own features rather than a hypervisor's: the ENA Express transport sits on
        // its Nitro card whether or not a hypervisor sits under the guest, while the virtual
        // trusted platform module and the move to another host on a user-initiated reboot are
        // not offered on a bare metal size, and neither is CloudWatch action based recovery,
        // which no size of a family holding local data is offered.
        .ena_srd(true)
        .auto_recovery(false)
        .nitro_tpm(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
];
