// SPDX-License-Identifier: CC0-1.0

//! The published rows of the eighth generation Intel MEMORY optimized families that carry local
//! NVMe devices beside hardware of their own — the block storage optimized one and the network
//! optimized one — read through [`super::published_instance_type_facts`] like every other row of
//! the catalog.
//!
//! Both families are carved out of a 384-vCPU Intel Xeon 6 host at a sustained 3.9 GHz, twice the
//! width of the generation before it, so no step of an earlier family's ladder lines up with
//! theirs: the EBS figures, the network column, the interfaces a size attaches and the local
//! devices it holds are that host's figures divided by the share the size holds, and the widest
//! sizes reach figures no earlier memory optimized family publishes. Each family's own capability
//! letters are what change those figures — the `b` family's volumes are carried on EBS hardware
//! built for them, the `n` family's network on an adapter built for it — while the local store
//! the `d` names is the same on both: ONE device of the share of the host's storage the size
//! holds up to the 3,800 GB device this hardware carries, and whole or halved devices of that
//! size above it, so the widest sizes hold six of them.
//!
//! What they publish that no function of a size suffix yields:
//!
//! * their EBS volumes are attached to hardware of the type's own rather than out of the pool
//!   shared with its interfaces and its devices, so every size reports the `dedicated` kind of
//!   limit and the volumes of its own row — 32 up to the `12xlarge`, then 48, 64, the 88 of the
//!   step between that and the published ceiling, and that ceiling of 128 as the size grows.
//! * their connection tracking holds an established TCP connection for the much shorter idle
//!   timeout this hardware generation publishes.
//! * they take no interface attachment from a secondary network, so no private address at all is
//!   available on one; the packets of a session cannot be copied under their guests; they carry no
//!   local PTP hardware clock; and no size of either is offered reboot migration — the local data
//!   of the instance store their `d` names is what a move to another host could not carry over,
//!   which is the same answer the general purpose family with those devices publishes.
//! * the interfaces a size attaches and the addresses one of them takes are the host's published
//!   ones, and its adapter hands an interface a queue per vCPU up to eight,
//!   [`XEON6_WIDE_ENA_QUEUES`] from the `8xlarge` and the whole adapter's
//!   [`XEON6_WHOLE_HOST_ENA_QUEUES`] from the `32xlarge`; one card holds the queues its published
//!   interfaces are given together, one interface may be given up to the ceiling of its own size,
//!   and no size takes an interface beyond the ones it publishes once those queues are configured.
//! * the Elastic Fabric Adapter is offered on the sizes that hold half a host or the whole of it
//!   alone — one adapter per network card — which for the network optimized family means the
//!   sizes BELOW that width publish none even though its `n` would otherwise offer them.
//! * the size that holds the whole host carries its network on one card per processor socket and
//!   spreads its volumes over one EBS card per socket; from the `24xlarge` up its cores sit
//!   on hardware enabled two at a time, so the counts it publishes start at four and go up in
//!   twos, and the two sizes that hold HALF the host and the whole of it take theirs in the
//!   groups that hardware enables them in ([`XEON6_HALF_HOST_CORE_STEP`] and
//!   [`XEON6_WHOLE_HOST_CORE_STEP`], from twice a group up), which is the published ladder every
//!   family of this host reads at those two widths.
//! * a member of a network CARD is the figure that card carries rather than the instance's total:
//!   a size whose two cards together carry its published column names the half of it one of them
//!   is given, and the queues one card holds are the queues of the adapter that card IS.
//!
//! The figures come from each family's own instance-type specification page (vCPUs, memory, the
//! network column, the local devices and the ENA queue counts of its adapter), the "Amazon EBS
//! optimized instance types" table (the four EBS figures per size), "Instance volume limits",
//! "Connection tracking timeouts", the "IP addresses per network interface per instance type"
//! table and the "CPU cores and threads per CPU core per instance type" one.

use super::*;
// The groups this eighth generation Intel host enables its cores in, read from the rows of the
// compute optimized family carved out of the SAME hardware with local NVMe devices
// ([`super::intel_nvme_compute_rows`] defines them, and the general purpose and network optimized
// families of that host read them too): one host, one published way of enabling its cores.
use super::intel_nvme_compute_rows::{
    TWICE_THE_CORE_GROUP, XEON6_HALF_HOST_CORE_STEP, XEON6_WHOLE_HOST_CORE_STEP,
};

/// The published hardware facts of the eighth generation Intel memory optimized families with
/// local NVMe devices, one row per instance type.
pub(super) static EIGHTH_GENERATION_INTEL_MEMORY_STORAGE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // R8idb — memory optimized on the EBS-optimized hardware the family's `b` names, carrying the
    // local NVMe devices its `d` names. Its sustained EBS ladder is 3,125 Mbps and 15,000 IOPS per
    // `xlarge`, dedicated from the `8xlarge` up with the sizes below it bursting to that size's
    // 25,000 Mbps and 120,000 IOPS, and it reaches the host's own 300,000 Mbps and 1,440,000 IOPS
    // on the size that holds the whole of it. Its network is that `b` host's own column: 400
    // Gigabit over 384 vCPUs, so each size holds the share its vCPUs come to while the four sizes
    // below the first dedicated share sustain theirs and burst to the published ceiling of their
    // own row.
    PublishedInstanceTypeFacts::of("r8idb.large")
        .ebs(1_563, 7_500, BLOCK_STORAGE_BURST_MBPS, BLOCK_STORAGE_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 118)
        // The ceiling this size reaches above the share it sustains, which its CARD reports as the
        // figure it carries and names to the hundredth of a Gigabit, beside the two decimals the
        // INSTANCE's own published column is written to.
        .network("Up to 16.66 Gigabit")
        .network_bandwidth(2.083, 16.667)
        .network_card("Up to 16.67 Gigabit")
        .interfaces(4)
        .ipv4_per_interface(20)
        .ena_queue_limits(8, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idb.xlarge")
        .ebs(3_125, 15_000, BLOCK_STORAGE_BURST_MBPS, BLOCK_STORAGE_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 237)
        .network("Up to 20 Gigabit")
        .network_bandwidth(4.166, 20.0)
        .ipv4_per_interface(30)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idb.2xlarge")
        .ebs(6_250, 30_000, BLOCK_STORAGE_BURST_MBPS, BLOCK_STORAGE_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 474)
        .network("Up to 26.66 Gigabit")
        .network_bandwidth(8.333, 26.667)
        .network_card("Up to 26.67 Gigabit")
        .ipv4_per_interface(30)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idb.4xlarge")
        .ebs(12_500, 60_000, BLOCK_STORAGE_BURST_MBPS, BLOCK_STORAGE_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 950)
        .network("Up to 33.33 Gigabit")
        .network_bandwidth(16.666, BLOCK_STORAGE_BURST_GBPS)
        .ipv4_per_interface(50)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        // The last size below the family's dedicated network share, which is where the published
        // list of the types offered ENA Express starts.
        .ena_srd(false)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idb.8xlarge")
        .ebs(25_000, 120_000, 25_000, 120_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 1_900)
        .network_bandwidth(BLOCK_STORAGE_BURST_GBPS, BLOCK_STORAGE_BURST_GBPS)
        .ipv4_per_interface(50)
        .ena_queues(XEON6_WIDE_ENA_QUEUES)
        .ena_queue_limits(128, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idb.12xlarge")
        .ebs(37_500, 180_000, 37_500, 180_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 2_850)
        .network_bandwidth(50.0, 50.0)
        .interfaces(12)
        .ipv4_per_interface(50)
        .ena_queues(XEON6_WIDE_ENA_QUEUES)
        .ena_queue_limits(192, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idb.16xlarge")
        .ebs(50_000, 240_000, 50_000, 240_000)
        .dedicated_ebs_attachments(48)
        .instance_store(1, XEON6_LOCAL_DEVICE_GB)
        // A share that carries a repeating fraction of a Gigabit: the instance's own column
        // publishes the two decimals below it while its card's column is written to the nearest
        // hundredth of the figure the card carries.
        .network("66.66 Gigabit")
        .network_bandwidth(66.666, 66.666)
        .network_card("66.67 Gigabit")
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(XEON6_WIDE_ENA_QUEUES)
        .ena_queue_limits(256, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idb.24xlarge")
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(75_000, 360_000, 75_000, 360_000)
        .dedicated_ebs_attachments(64)
        .instance_store(2, 2_850)
        .network_bandwidth(100.0, 100.0)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(XEON6_WIDE_ENA_QUEUES)
        .ena_queue_limits(256, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idb.32xlarge")
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(100_000, 480_000, 100_000, 480_000)
        // The step of the published limit ladder between the 64 the size below carries and the 128
        // the two widest sizes do.
        .dedicated_ebs_attachments(88)
        .instance_store(2, XEON6_LOCAL_DEVICE_GB)
        .network_bandwidth(133.333, 133.333)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(XEON6_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(512, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // The widest size that SHARES the host takes its cores in the groups of three that hardware
    // enables them in, from two groups up, where the sizes below it publish them in twos.
    PublishedInstanceTypeFacts::of("r8idb.48xlarge")
        .cores_in_steps_of(XEON6_HALF_HOST_CORE_STEP)
        .cores_from(XEON6_HALF_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(150_000, 720_000, 150_000, 720_000)
        .dedicated_ebs_attachments(128)
        .instance_store(3, XEON6_LOCAL_DEVICE_GB)
        .network_bandwidth(BLOCK_STORAGE_CARD_GBPS, BLOCK_STORAGE_CARD_GBPS)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(XEON6_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(768, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .efa(1)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // The whole host: its 400 Gigabit is carried on one network card per processor socket, so the
    // instance's own column names the 400 while each CARD names the 200 it carries, each card is
    // offered an Elastic Fabric Adapter of its own, and the volumes are spread over one EBS card
    // per socket.
    PublishedInstanceTypeFacts::of("r8idb.96xlarge")
        // Twice the host's groups of three, the size holding both of its processor sockets.
        .cores_in_steps_of(XEON6_WHOLE_HOST_CORE_STEP)
        .cores_from(XEON6_WHOLE_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(300_000, 1_440_000, 300_000, 1_440_000)
        .dedicated_ebs_attachments(128)
        .ebs_cards(WHOLE_HOST_CARDS)
        .instance_store(6, XEON6_LOCAL_DEVICE_GB)
        .network(BLOCK_STORAGE_WHOLE_HOST_PERFORMANCE)
        .network_bandwidth(BLOCK_STORAGE_CARD_GBPS, BLOCK_STORAGE_CARD_GBPS)
        .network_card(BLOCK_STORAGE_CARD_PERFORMANCE)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(XEON6_WHOLE_HOST_ENA_QUEUES)
        // One card per processor socket, each holding the queues of the adapter it IS — the
        // figure the single-card size of half this host publishes for its own card — rather than
        // the count the two cards hold together.
        .ena_queue_limits(
            XEON6_PER_SOCKET_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .efa(WHOLE_HOST_CARDS)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // R8idn — memory optimized on the same host with the adapter its `n` names: the plain Xeon 6
    // EBS ladder of 1,250 Mbps and 6,000 IOPS per `xlarge` — dedicated from the `8xlarge` up, the
    // sizes below it bursting to 10,000 Mbps and 40,000 IOPS — beside the family's own published
    // network column of 1.5625 Gigabit per vCPU, up to the 600 Gigabit of a whole host.
    PublishedInstanceTypeFacts::of("r8idn.large")
        .ebs(650, 3_600, NETWORK_BURST_MBPS, NETWORK_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 118)
        .interfaces(4)
        .ipv4_per_interface(20)
        .network_bandwidth(3.125, 25.0)
        // Four queues per vCPU on the card, the count every size of this host publishes for it,
        // and the two vCPUs of the size as the most one interface may be given.
        .ena_queue_limits(8, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idn.xlarge")
        .ebs(1_250, 6_000, NETWORK_BURST_MBPS, NETWORK_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 237)
        .ipv4_per_interface(30)
        .network_bandwidth(6.25, 30.0)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idn.2xlarge")
        .ebs(2_500, 12_000, NETWORK_BURST_MBPS, NETWORK_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 474)
        .ipv4_per_interface(30)
        .network_bandwidth(12.5, 40.0)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idn.4xlarge")
        .ebs(5_000, 20_000, NETWORK_BURST_MBPS, NETWORK_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 950)
        .ipv4_per_interface(50)
        .network_bandwidth(25.0, 50.0)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // The first size whose share of the host's network is dedicated rather than a ceiling it
    // bursts to, and the first offered ENA Express.
    PublishedInstanceTypeFacts::of("r8idn.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 1_900)
        .ipv4_per_interface(50)
        .network_bandwidth(50.0, 50.0)
        .ena_queues(XEON6_WIDE_ENA_QUEUES)
        .ena_queue_limits(128, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idn.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 2_850)
        .interfaces(12)
        .ipv4_per_interface(50)
        .network_bandwidth(75.0, 75.0)
        .ena_queues(XEON6_WIDE_ENA_QUEUES)
        .ena_queue_limits(192, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idn.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .instance_store(1, XEON6_LOCAL_DEVICE_GB)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(100.0, 100.0)
        .ena_queues(XEON6_WIDE_ENA_QUEUES)
        .ena_queue_limits(256, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idn.24xlarge")
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .instance_store(2, 2_850)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(150.0, 150.0)
        .ena_queues(XEON6_WIDE_ENA_QUEUES)
        // The queues its card holds are the ones its sixteen published interfaces are given
        // together, the size's guest driving no more of the adapter than they take.
        .ena_queue_limits(256, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r8idn.32xlarge")
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .dedicated_ebs_attachments(88)
        .instance_store(2, XEON6_LOCAL_DEVICE_GB)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(200.0, 200.0)
        .ena_queues(XEON6_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(512, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // The size that holds HALF the host: the first offered an Elastic Fabric Adapter, one on its
    // single network card, and it takes its cores in that hardware's groups of three, from two
    // groups up.
    PublishedInstanceTypeFacts::of("r8idn.48xlarge")
        .cores_in_steps_of(XEON6_HALF_HOST_CORE_STEP)
        .cores_from(XEON6_HALF_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(128)
        .instance_store(3, XEON6_LOCAL_DEVICE_GB)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(300.0, 300.0)
        .ena_queues(XEON6_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(768, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // The whole host: its 600 Gigabit is carried on one network card per processor socket, so the
    // instance's own column names the 600 while each CARD names the 300 it carries; each card is
    // offered an Elastic Fabric Adapter of its own, its volumes are spread over one EBS card per
    // socket, and it takes its cores in twice the groups of three the size below it does.
    PublishedInstanceTypeFacts::of("r8idn.96xlarge")
        .cores_in_steps_of(XEON6_WHOLE_HOST_CORE_STEP)
        .cores_from(XEON6_WHOLE_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(120_000, 480_000, 120_000, 480_000)
        .dedicated_ebs_attachments(128)
        .ebs_cards(WHOLE_HOST_CARDS)
        .instance_store(6, XEON6_LOCAL_DEVICE_GB)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network(NETWORK_WHOLE_HOST_PERFORMANCE)
        .network_bandwidth(NETWORK_CARD_GBPS, NETWORK_CARD_GBPS)
        .network_card(NETWORK_CARD_PERFORMANCE)
        .ena_queues(XEON6_WHOLE_HOST_ENA_QUEUES)
        // One card per processor socket, each holding the queues of the adapter it IS — the figure
        // the single-card size of half this host publishes for its own card — rather than the
        // count the two cards hold together.
        .ena_queue_limits(
            XEON6_PER_SOCKET_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(WHOLE_HOST_CARDS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
];

/// The size, in GB, of ONE local NVMe device of this hardware generation: the device the sizes
/// from the `16xlarge` up hold whole ones of, and whose fractions the narrower sizes hold one of.
const XEON6_LOCAL_DEVICE_GB: i64 = 3_800;

/// The EBS bandwidth, in Mbps, the sizes of the BLOCK STORAGE optimized family below its dedicated
/// share can REACH: the share the first dedicated size holds, which is the ceiling each narrower
/// size's row names.
const BLOCK_STORAGE_BURST_MBPS: i32 = 25_000;

/// And the I/O operations per second they can reach, on the same terms.
const BLOCK_STORAGE_BURST_IOPS: i32 = 120_000;

/// The network bandwidth, in Gbps, those sizes can reach at the top of their own ladder of
/// published ceilings: the share that first dedicated size holds of this host's 400 Gigabit.
const BLOCK_STORAGE_BURST_GBPS: f64 = 33.333;

/// The bandwidth, in Gbps, ONE network card of that host carries: the half of its 400 Gigabit its
/// own processor socket is given, which is also the whole share the size holding HALF the host is
/// given on its single card.
const BLOCK_STORAGE_CARD_GBPS: f64 = 200.0;

/// The published "Network performance" column of the size that holds the whole of that host: the
/// 400 Gigabit carried on its two network cards together.
const BLOCK_STORAGE_WHOLE_HOST_PERFORMANCE: &str = "400 Gigabit";

/// And the column published for ONE of those cards, which carries the half of that figure its own
/// processor socket is given.
const BLOCK_STORAGE_CARD_PERFORMANCE: &str = "200 Gigabit";

/// The cards a size that holds a whole host of this generation carries: one per processor socket,
/// for its network, for the Elastic Fabric Adapters it is offered and for the EBS hardware its
/// volumes are attached to alike.
const WHOLE_HOST_CARDS: i32 = 2;

/// The EBS bandwidth, in Mbps, the sizes of the NETWORK optimized family below its dedicated share
/// can REACH: the plain ceiling of this host, which that family's narrow rows name where the block
/// storage optimized one beside it names its own.
const NETWORK_BURST_MBPS: i32 = 10_000;

/// And the I/O operations per second they can reach, on the same terms.
const NETWORK_BURST_IOPS: i32 = 40_000;

/// The published "Network performance" column of the size that holds a whole host of the NETWORK
/// optimized family: the 600 Gigabit carried on its two network cards together.
pub(super) const NETWORK_WHOLE_HOST_PERFORMANCE: &str = "600 Gigabit";

/// And the column published for ONE of those cards, which carries the half of that figure its own
/// processor socket is given — the whole share the single-card size holding HALF the host is given.
pub(super) const NETWORK_CARD_PERFORMANCE: &str = "300 Gigabit";

/// That same per-card figure in Gbps, which is what `NetworkCardInfo$BaselineBandwidthInGbps` and
/// `$PeakBandwidthInGbps` of one of those cards carry.
pub(super) const NETWORK_CARD_GBPS: f64 = 300.0;
