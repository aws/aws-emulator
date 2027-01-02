// SPDX-License-Identifier: CC0-1.0

//! The published rows of the HIGH FREQUENCY family with local NVMe devices — Z1D — read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! The family's `z` is the high frequency of its processor, which runs at a sustained
//! [`HIGH_FREQUENCY_NVME_SUSTAINED_GHZ`] — the whole point of the family, and a figure no other
//! Intel part of its generation publishes — while its `d` names the local NVMe devices it carries:
//! one device of the share of its host's storage the size holds, and two of the widest device on
//! the sizes that hold the whole host.
//!
//! What the rows carry that no reading of the size multiplier yields:
//!
//! * the EBS figures are the family's own rows of "Amazon EBS optimized instance types": 1,583⅓
//!   Mbps and 6,667 IOPS per `xlarge` of width as published, dedicated from the `2xlarge` up, with
//!   the narrower sizes bursting above the share they sustain to that size's
//!   [`HIGH_FREQUENCY_NVME_BURST_MBPS`] and [`HIGH_FREQUENCY_NVME_BURST_IOPS`].
//! * the network column is the one published for each size of the host: a share under the
//!   [`HIGH_FREQUENCY_NVME_BURST_GBPS`] the narrow sizes reach, the
//!   [`HIGH_FREQUENCY_NVME_HALF_HOST_GBPS`] the size that holds half of it is given, and
//!   [`HIGH_FREQUENCY_NVME_HOST_GBPS`] on the sizes that hold all of it.
//! * the interfaces a size attaches and the private addresses one of them takes are the published
//!   "IP addresses per network interface per instance type" rows of this family, which climb with
//!   the width rather than with the multiplier, and every size's interfaces are given the
//!   [`HIGH_FREQUENCY_NVME_ENA_QUEUES_PER_INTERFACE`] of the adapter its host's network card
//!   carries whatever its own vCPUs are.
//! * its cores are enabled a PAIR at a time from the `2xlarge` up, so the counts those sizes
//!   publish are the even ones up to their own.
//! * reboot migration is offered on NO size of this hardware generation, the bare metal size boots
//!   the host's own firmware — the legacy BIOS mode alone, and its packets are copied by the card
//!   of the host it IS rather than by a hypervisor it has none of.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory, the
//! processor and its frequency, the local devices and the network column), the "Amazon EBS
//! optimized instance types" table, the "IP addresses per network interface per instance type"
//! table and the "CPU cores and threads per CPU core per instance type" one.

use super::*;

/// The sustained all-core frequency, in GHz, of the high frequency Intel Xeon part this family is
/// built on: the figure its specification publishes for every size, bare metal one included.
const HIGH_FREQUENCY_NVME_SUSTAINED_GHZ: f64 = 4.0;

/// The EBS bandwidth, in Mbps, the sizes below the family's dedicated share can REACH: the share
/// the first dedicated size holds, which is the ceiling each narrower size's row names.
const HIGH_FREQUENCY_NVME_BURST_MBPS: i32 = 3_170;

/// And the I/O operations per second they can reach, on the same terms.
const HIGH_FREQUENCY_NVME_BURST_IOPS: i32 = 13_333;

/// The network bandwidth, in Gbps, those sizes can reach: the one ceiling the `Up to` of each of
/// their published columns names, whatever share of the host they sustain under it.
const HIGH_FREQUENCY_NVME_BURST_GBPS: f64 = 10.0;

/// The published "Network performance" column of the size that holds HALF of one of this family's
/// hosts: a dedicated share rather than a ceiling it bursts to, and a figure that is neither the
/// narrower sizes' ceiling nor half the whole host's column.
const HIGH_FREQUENCY_NVME_HALF_HOST_GBPS: f64 = 12.0;

/// The published "Network performance" column of the sizes that hold a WHOLE host of this family,
/// which is both the bandwidth such a size sustains and the bandwidth it reaches.
const HIGH_FREQUENCY_NVME_HOST_GBPS: f64 = 25.0;

/// The ENA queues one interface of this family is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queue count of the adapter its host's
/// network card carries, which every size publishes whatever its own vCPUs are.
const HIGH_FREQUENCY_NVME_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// The step the published core counts of a size of this host go up in (`VCpuInfo$ValidCores`): its
/// cores are enabled a PAIR at a time, so the counts a size publishes are the even ones up to its
/// own.
const HIGH_FREQUENCY_NVME_CORE_PAIR_STEP: i32 = 2;

/// The published hardware facts of the high frequency family's instance types, one row per type.
pub(super) static HIGH_FREQUENCY_NVME_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("z1d.large")
        .ebs(
            800,
            3_333,
            HIGH_FREQUENCY_NVME_BURST_MBPS,
            HIGH_FREQUENCY_NVME_BURST_IOPS,
        )
        .instance_store(1, 75)
        .network("Up to 10 Gigabit")
        // The share of the host's network this size SUSTAINS under that ceiling, which the
        // `Up to` of its published column does not name.
        .network_bandwidth(0.75, HIGH_FREQUENCY_NVME_BURST_GBPS)
        .ena_queues(HIGH_FREQUENCY_NVME_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", HIGH_FREQUENCY_NVME_SUSTAINED_GHZ)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("z1d.xlarge")
        .ebs(
            1_580,
            6_667,
            HIGH_FREQUENCY_NVME_BURST_MBPS,
            HIGH_FREQUENCY_NVME_BURST_IOPS,
        )
        .instance_store(1, 150)
        .network("Up to 10 Gigabit")
        .network_bandwidth(1.25, HIGH_FREQUENCY_NVME_BURST_GBPS)
        .ena_queues(HIGH_FREQUENCY_NVME_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", HIGH_FREQUENCY_NVME_SUSTAINED_GHZ)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("z1d.2xlarge")
        .cores_in_steps_of(HIGH_FREQUENCY_NVME_CORE_PAIR_STEP)
        .ebs(
            HIGH_FREQUENCY_NVME_BURST_MBPS,
            HIGH_FREQUENCY_NVME_BURST_IOPS,
            HIGH_FREQUENCY_NVME_BURST_MBPS,
            HIGH_FREQUENCY_NVME_BURST_IOPS,
        )
        .instance_store(1, 300)
        .network("Up to 10 Gigabit")
        .network_bandwidth(2.5, HIGH_FREQUENCY_NVME_BURST_GBPS)
        .ena_queues(HIGH_FREQUENCY_NVME_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", HIGH_FREQUENCY_NVME_SUSTAINED_GHZ)
        .host_features(false, false),
    // The first size whose share of the family's EBS allocation is its OWN dedicated figure rather
    // than the ceiling the narrower sizes burst to, and the first to take the published interface
    // and address counts of a wider width.
    PublishedInstanceTypeFacts::of("z1d.3xlarge")
        .cores_in_steps_of(HIGH_FREQUENCY_NVME_CORE_PAIR_STEP)
        .ebs(4_750, 20_000, 4_750, 20_000)
        .instance_store(1, 450)
        .interfaces(8)
        .ipv4_per_interface(30)
        .network("Up to 10 Gigabit")
        .network_bandwidth(5.0, HIGH_FREQUENCY_NVME_BURST_GBPS)
        .ena_queues(HIGH_FREQUENCY_NVME_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", HIGH_FREQUENCY_NVME_SUSTAINED_GHZ)
        .host_features(false, false),
    // Half the host: the first size whose network share is a dedicated figure of its own rather
    // than a ceiling it bursts to.
    PublishedInstanceTypeFacts::of("z1d.6xlarge")
        .cores_in_steps_of(HIGH_FREQUENCY_NVME_CORE_PAIR_STEP)
        .ebs(9_500, 40_000, 9_500, 40_000)
        .instance_store(1, 900)
        .interfaces(8)
        .ipv4_per_interface(30)
        .network("12 Gigabit")
        .network_bandwidth(
            HIGH_FREQUENCY_NVME_HALF_HOST_GBPS,
            HIGH_FREQUENCY_NVME_HALF_HOST_GBPS,
        )
        .ena_queues(HIGH_FREQUENCY_NVME_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", HIGH_FREQUENCY_NVME_SUSTAINED_GHZ)
        .host_features(false, false),
    // The whole host: two local devices rather than one, the interfaces and addresses its rows
    // publish for that width, the whole 25 Gigabit of its network card, and cores that sit on BOTH
    // processor sockets and are therefore taken two per socket at the smallest count.
    PublishedInstanceTypeFacts::of("z1d.12xlarge")
        .cores_in_steps_of(HIGH_FREQUENCY_NVME_CORE_PAIR_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(19_000, 80_000, 19_000, 80_000)
        .instance_store(2, 900)
        .interfaces(15)
        .ipv4_per_interface(50)
        .network("25 Gigabit")
        .network_bandwidth(HIGH_FREQUENCY_NVME_HOST_GBPS, HIGH_FREQUENCY_NVME_HOST_GBPS)
        .ena_queues(HIGH_FREQUENCY_NVME_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", HIGH_FREQUENCY_NVME_SUSTAINED_GHZ)
        .host_features(false, false),
    // The bare metal size IS that same host, so it publishes the same hardware figures; what it
    // publishes of its own is the firmware it boots and the volumes its host's own pool leaves.
    PublishedInstanceTypeFacts::of("z1d.metal")
        // No core count of its own: the CPU options a virtualized size is configured with are not
        // offered on a bare metal one, so the counts it publishes are the derivation's.
        .ebs(19_000, 80_000, 19_000, 80_000)
        // A bare metal instance's local devices are the guest's own hardware, so they draw nothing
        // from the attachment pool its volumes come out of, and the pool itself is the larger one
        // the whole host carries.
        .ebs_attachments(31)
        .instance_store(2, 900)
        .interfaces(15)
        .ipv4_per_interface(50)
        .network("25 Gigabit")
        .network_bandwidth(HIGH_FREQUENCY_NVME_HOST_GBPS, HIGH_FREQUENCY_NVME_HOST_GBPS)
        .ena_queues(HIGH_FREQUENCY_NVME_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", HIGH_FREQUENCY_NVME_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(false, false)
        // The packets of a session ARE copied under this size, which its host's own hardware does
        // rather than the hypervisor a bare metal instance has none of.
        .traffic_mirroring(true),
];
