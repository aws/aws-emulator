// SPDX-License-Identifier: CC0-1.0

//! The published rows of the eighth generation Intel network optimized compute families and of
//! the general purpose families on the same hosts as each of them, of the Ice Lake high-memory
//! family with local NVMe devices and of the Ice Lake network optimized general purpose family —
//! C8in, M8in, C8ine, M8ine, X2idn and M6in — read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! Each carries the `n` capability letter, "network and EBS optimized" (the instance type naming
//! conventions), and what it buys is hardware of the family's own: a network share per size
//! that no general purpose ladder yields, EBS figures of its own rows of "Amazon EBS optimized
//! instance types", and — on the sizes that hold a whole host — several Elastic Fabric
//! Adapters. None of that follows from the size multiplier in the name, which is why these
//! rows exist.
//!
//! Each family's comment says where its figures come from: the family's own instance-type
//! specification page (vCPUs, memory, local devices, network performance), the "Amazon EBS
//! optimized instance types" table (the four EBS figures), "Instance volume limits" (how many
//! volumes a type holds attached and whether that limit is the volumes' own) and the "IP
//! addresses per network interface per instance type" table (the interface and address
//! limits).

use super::*;
// The groups this eighth generation Intel host enables its cores in, read from the rows of the
// families already carved out of the SAME hardware with local NVMe devices
// ([`super::intel_nvme_compute_rows`] defines them, and the general purpose family of that host
// reads them too): one host, one published way of enabling its cores rather than those figures
// written once per family.
use super::intel_nvme_compute_rows::{
    TWICE_THE_CORE_GROUP, XEON6_HALF_HOST_CORE_STEP, XEON6_MINIMUM_PAIRED_CORES,
    XEON6_PAIRED_CORE_STEP, XEON6_WHOLE_HOST_CORE_STEP,
};
// And what ONE network card of a size that holds a whole host of that hardware carries, read from
// the rows of the memory optimized family built for the network on the SAME host
// ([`super::eighth_generation_intel_memory_storage_rows`]): the two cards of such a size are one
// per processor socket, so each carries the half of the instance's published 600 Gigabit its own
// socket is given and publishes a column naming that half — the whole share the single-card size
// holding HALF the host carries — rather than restating the instance's figure.
use super::eighth_generation_intel_memory_storage_rows::{
    NETWORK_CARD_GBPS, NETWORK_CARD_PERFORMANCE, NETWORK_WHOLE_HOST_PERFORMANCE,
};

/// The ENA queues each interface of a size of the eighth generation Intel host is given by
/// default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`) once its vCPUs pass the count
/// the per-vCPU default stops at: the queues that host's adapter hands an interface, which
/// every size of it from the `8xlarge` up publishes — the same figure its compute optimized
/// sibling on the same host publishes ([`super::eighth_generation_intel_compute_rows`]), the
/// adapter being the host's rather than the family's.
const EIGHTH_GENERATION_INTEL_ENA_QUEUES: i32 = 16;

/// And the count a size that holds a THIRD of that host or more publishes, its guest driving
/// more of the same adapter: twice the figure above.
const EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES: i32 = 32;

/// The most ENA queues ONE interface of a size of that host may be given
/// (`NetworkCardInfo$MaximumEnaQueueCountPerInterface`) from the `12xlarge` up: four times the
/// count an interface is given by default, reached on queues the card's other interfaces give
/// up.
const EIGHTH_GENERATION_INTEL_ENA_QUEUE_CEILING: i32 = 64;

/// And the ceiling the sizes that hold half the host or more publish, twice that again —
/// [`WHOLE_HOST_ENA_QUEUES_PER_INTERFACE`], the figure every whole-host size of the newest
/// hardware publishes.
const EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING: i32 =
    WHOLE_HOST_ENA_QUEUES_PER_INTERFACE;

/// The ENA queues each interface of a VIRTUALIZED size of the 3rd generation Intel Xeon
/// Scalable (Ice Lake) memory optimized host is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queues that host's adapter hands an
/// interface of a guest it shares, which every published size of that family carries whatever
/// its vCPUs.
const ICE_LAKE_MEMORY_ENA_QUEUES_PER_INTERFACE: i32 = 16;

/// And the count the BARE METAL size of that host is given: the queues of the whole adapter,
/// which its guest drives with no hypervisor between them to hand out a share.
const ICE_LAKE_MEMORY_WHOLE_HOST_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// The published hardware facts of the five families' instance types, one row per type.
pub(super) static NETWORK_OPTIMIZED_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // C8in — compute optimized built for the network, on the 8th generation Intel hardware at
    // a sustained 3.9 GHz, with no local instance store. The family's host carries 600 Gigabit
    // of network, each size taking its published share of it — 6.25 Gigabit per `xlarge` of
    // the ladder, with the four sizes below the `8xlarge` sustaining that share and bursting
    // to a published ceiling above it — and its EBS figures are the 1,250 Mbps and 5,000 IOPS
    // per `xlarge` of its rows of "Amazon EBS optimized instance types": a baseline the sizes
    // below the `8xlarge` burst above, up to 10,000 Mbps and 40,000 IOPS, then dedicated
    // bandwidth from that size up to the whole host's 120,000 Mbps and 480,000 IOPS, which the
    // widest size spreads over two EBS cards. Those volumes are attached to EBS hardware of
    // the type's own rather than out of the pool shared with its interfaces, so every
    // virtualized size reports the `dedicated` kind of limit — 32 volumes up to the
    // `12xlarge`, then 48, 64, the 88 of the step between that and the published ceiling of
    // 128, and that ceiling as the size grows — while a bare metal size shares its host's pool
    // with every other device and reports what the host's own width leaves.
    // Its interface and address limits are the published ones of the host it shares with the
    // eighth generation Intel compute optimized family
    // ([`super::eighth_generation_intel_compute_rows`]): the interfaces climb with the size
    // from the `8xlarge` up to the host's own [`WHOLE_HOST_NETWORK_INTERFACES`], the addresses
    // one interface takes from 20 at the narrowest size to the host's
    // [`WHOLE_HOST_IPV4_PER_INTERFACE`] from the `16xlarge` up, and that host's adapter is what
    // hands each interface its ENA queues — the per-vCPU count at the two narrowest sizes, then
    // [`EIGHTH_GENERATION_INTEL_ENA_QUEUES`] from the `8xlarge` up and, on the sizes that hold a
    // third of the host or more, [`EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES`] — while the
    // card of a size narrow enough to be given fewer queues than its interfaces could take holds
    // the four per vCPU of the size that its guest can drive, and the card of a wider one holds
    // exactly the queues its published interfaces are given together.
    // Its connection tracking applies the shorter established-TCP
    // idle timeout the newest hardware publishes, ENA Express is offered from the size that
    // carries the family's whole dedicated network share up, the sizes under it carrying less
    // than its transport needs, and the Elastic Fabric Adapter only on the sizes that hold a
    // whole host — one on the half-host width and two on the full one. The family takes no
    // interface attachment from a secondary network, so no private address at all is available
    // on one; the packets of a session cannot be copied under its guest and it carries no local
    // PTP hardware clock, while reboot migration is offered on every VIRTUALIZED size. Its
    // cores sit on two processor sockets on the `24xlarge` and the `32xlarge`, so those two
    // publish the even counts from four alone, the size that holds a whole socket publishes
    // every count up to its own, and the one that holds the whole host publishes the even
    // counts of its two sockets.
    // Each bare metal size is offered CloudWatch action based recovery, the legacy BIOS boot
    // mode alone, ENA Express — which its adapter carries whether or not a hypervisor sits
    // under the guest — and the configurable ENA queue count of the adapter its guest drives
    // directly, while reboot migration is NOT offered on it: the move to another host needs the
    // hypervisor a bare metal instance has none of.
    PublishedInstanceTypeFacts::of("c8in.large")
        .ebs(650, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .interfaces(4)
        .ipv4_per_interface(20)
        .network_bandwidth(3.125, 25.0)
        // Four queues per vCPU on the card, the count every size of this host publishes for it,
        // and the two vCPUs of the size as the most one interface may be given.
        .ena_queue_limits(8, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8in.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(30)
        .network_bandwidth(6.25, 30.0)
        // Four interfaces of four queues each, and four vCPUs to give them to.
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8in.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(30)
        .network_bandwidth(12.5, 40.0)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8in.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(50)
        .network_bandwidth(25.0, 50.0)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8in.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .interfaces(10)
        .ipv4_per_interface(50)
        .network_bandwidth(50.0, 50.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_ENA_QUEUES)
        .ena_queue_limits(128, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8in.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .interfaces(12)
        .ipv4_per_interface(50)
        .network_bandwidth(75.0, 75.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_ENA_QUEUES)
        .ena_queue_limits(192, EIGHTH_GENERATION_INTEL_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8in.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(100.0, 100.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_ENA_QUEUES)
        .ena_queue_limits(256, EIGHTH_GENERATION_INTEL_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8in.24xlarge")
        .cores_in_steps_of(2)
        .cores_from(4)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(150.0, 150.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_ENA_QUEUES)
        // The queues its card holds are the ones its sixteen published interfaces are given
        // together, the size's guest driving no more of the adapter than they take.
        .ena_queue_limits(256, EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8in.32xlarge")
        .cores_in_steps_of(2)
        .cores_from(4)
        .ebs(40_000, 160_000, 40_000, 160_000)
        // The step of the published limit ladder between the 64 the size below carries and the
        // 128 the size above does, as the family's compute optimized sibling on the same host
        // publishes it.
        .dedicated_ebs_attachments(88)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(200.0, 200.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        // The 512 queues its card holds are the 32 each of its sixteen published interfaces is
        // given.
        .ena_queue_limits(512, EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8in.48xlarge")
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(128)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(300.0, 300.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(768, EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8in.96xlarge")
        .cores_in_steps_of(2)
        .ebs(120_000, 480_000, 120_000, 480_000)
        .dedicated_ebs_attachments(128)
        .ebs_cards(2)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        // The instance's own published column names the 600 Gigabit its two network cards carry
        // TOGETHER, while each CARD carries — and names — the half of that figure its own
        // processor socket is given.
        .network(NETWORK_WHOLE_HOST_PERFORMANCE)
        .network_bandwidth(NETWORK_CARD_GBPS, NETWORK_CARD_GBPS)
        .network_card(NETWORK_CARD_PERFORMANCE)
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        // The queues ONE of those cards holds: the queues of the adapter that card IS, which is
        // the figure the single-card size holding HALF this host publishes for its own card,
        // rather than the count the two cards hold together.
        .ena_queue_limits(
            XEON6_PER_SOCKET_ENA_QUEUES_PER_CARD,
            EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(2)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8in.metal-48xl")
        .ebs(60_000, 240_000, 60_000, 240_000)
        // A bare metal size reports its HOST's own figure, which is the one its widest
        // virtualized size of the same width publishes.
        .shared_ebs_attachments(128)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(300.0, 300.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(768, EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(1)
        .ena_srd(true)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .auto_recovery(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8in.metal-96xl")
        .ebs(120_000, 480_000, 120_000, 480_000)
        .shared_ebs_attachments(128)
        .ebs_cards(2)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        // The instance's own published column names the 600 Gigabit its two network cards carry
        // TOGETHER, while each CARD carries — and names — the half of that figure its own
        // processor socket is given.
        .network(NETWORK_WHOLE_HOST_PERFORMANCE)
        .network_bandwidth(NETWORK_CARD_GBPS, NETWORK_CARD_GBPS)
        .network_card(NETWORK_CARD_PERFORMANCE)
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        // The queues ONE of those cards holds: the queues of the adapter that card IS, which is
        // the figure the single-card size holding HALF this host publishes for its own card,
        // rather than the count the two cards hold together.
        .ena_queue_limits(
            XEON6_PER_SOCKET_ENA_QUEUES_PER_CARD,
            EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(2)
        .ena_srd(true)
        .processor("Intel", 3.9)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .auto_recovery(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // M8in — the GENERAL PURPOSE share of the same eighth generation Intel network optimized host
    // as the C8in family above, with the memory its `m` names rather than the memory of a compute
    // size: one host, one published column at each width, so the figures of its NETWORK and EBS
    // hardware are that sibling's row for the same width — what differs is the memory per vCPU,
    // the interface counts, which are published per instance type, and the core groups, which the
    // GENERAL PURPOSE families of this host publish ([`super::eighth_generation_intel_rows`] and
    // [`super::eighth_generation_intel_storage_rows`]) rather than the compute optimized sibling
    // above. Its EBS figures
    // are that host's rows of "Amazon EBS optimized instance types" — 650 Mbps and 3,600 IOPS on
    // the narrowest size, then the ladder's 1,250 Mbps and 5,000 IOPS per `xlarge` of width, a
    // baseline the sizes below the `8xlarge` burst above up to 10,000 Mbps and 40,000 IOPS, then
    // dedicated bandwidth from that size up to the whole host's 120,000 Mbps and 480,000 IOPS,
    // which the widest size spreads over two EBS cards — and its volumes are attached to EBS
    // hardware of the type's own, so every virtualized size reports the `dedicated` kind of limit
    // and the volumes of its own row (32 up to the `12xlarge`, then 48, 64, the 88 of the step
    // between that and the published ceiling of 128, and that ceiling as the size grows), while a
    // bare metal size shares its host's one pool between every device and reports the published
    // figure of its own width.
    // Its network shares are that host's too: 6.25 Gigabit per `xlarge` of width, which the four
    // narrowest sizes sustain under a published ceiling they burst to and every wider size holds
    // dedicated, up to the whole 600 Gigabit of the host — carried on two network cards at the
    // widest size, each of which is the instance's adapter rather than a share of it. The
    // interfaces it attaches and the addresses each of them takes are the published "IP addresses
    // per network interface per instance type" rows of THIS family, so its `8xlarge` attaches the
    // eight interfaces of its step of that table where its compute optimized sibling publishes ten.
    // Its connection tracking holds an established TCP connection for the shorter idle timeout of
    // this hardware generation; ENA Express is offered from the size that carries the family's
    // whole dedicated network share up, the sizes under it carrying less than its transport needs;
    // and the Elastic Fabric Adapter only on the sizes that hold a whole host — one on the
    // half-host width and one per card on the full one. The family takes no interface attachment
    // from a secondary network, so no private address at all is available on one, the packets of
    // a session cannot be copied under its guest and it carries no local PTP hardware clock, while
    // an instance IS moved to another host on a user-initiated reboot.
    // Its cores are enabled in the groups this host's GENERAL PURPOSE families publish
    // ([`super::eighth_generation_intel_rows`], [`super::eighth_generation_intel_storage_rows`]
    // and the constants [`super::intel_nvme_compute_rows`] names them by): the sizes that hold a
    // quarter of the host or more
    // publish the even counts from four, the one that holds half of it publishes them in threes
    // from six, and the one that holds the whole host in sixes from twelve, its cores sitting on
    // both of the host's processor sockets — while the narrower sizes publish every count up to
    // their own.
    // Each bare metal size runs the caller's software on the host with no hypervisor under it, so
    // it is offered CloudWatch action based recovery, the legacy BIOS boot mode alone, ENA Express
    // — which its adapter carries whether or not a hypervisor sits under the guest — and the
    // configurable ENA queue count of the adapter its guest drives directly, while reboot
    // migration is NOT offered on it: the move to another host needs the hypervisor it has none of.
    PublishedInstanceTypeFacts::of("m8in.large")
        .ebs(650, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .interfaces(4)
        .ipv4_per_interface(20)
        .network_bandwidth(3.125, 25.0)
        // Four queues per vCPU on the card, the count every size of this host publishes for it,
        // and the two vCPUs of the size as the most one interface may be given.
        .ena_queue_limits(8, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8in.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(30)
        .network_bandwidth(6.25, 30.0)
        // Four interfaces of four queues each, and four vCPUs to give them to.
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8in.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(30)
        .network_bandwidth(12.5, 40.0)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8in.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(50)
        .network_bandwidth(25.0, 50.0)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // The first size whose share of the host's network IS the figure the narrower sizes burst to,
    // and the first offered ENA Express.
    PublishedInstanceTypeFacts::of("m8in.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(50)
        .network_bandwidth(50.0, 50.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_ENA_QUEUES)
        // The queues its card holds are the ones its eight published interfaces are given
        // together.
        .ena_queue_limits(128, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8in.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .interfaces(12)
        .ipv4_per_interface(50)
        .network_bandwidth(75.0, 75.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_ENA_QUEUES)
        .ena_queue_limits(192, EIGHTH_GENERATION_INTEL_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8in.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(100.0, 100.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_ENA_QUEUES)
        .ena_queue_limits(256, EIGHTH_GENERATION_INTEL_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8in.24xlarge")
        .cores_in_steps_of(XEON6_PAIRED_CORE_STEP)
        .cores_from(XEON6_MINIMUM_PAIRED_CORES)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(150.0, 150.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_ENA_QUEUES)
        // The queues its card holds are the ones its sixteen published interfaces are given
        // together, the size's guest driving no more of the adapter than they take.
        .ena_queue_limits(256, EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8in.32xlarge")
        .cores_in_steps_of(XEON6_PAIRED_CORE_STEP)
        .cores_from(XEON6_MINIMUM_PAIRED_CORES)
        .ebs(40_000, 160_000, 40_000, 160_000)
        // The step of the published limit ladder between the 64 the size below carries and the
        // 128 the size above does, as the family's compute optimized sibling on the same host
        // publishes it.
        .dedicated_ebs_attachments(88)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(200.0, 200.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        // The 512 queues its card holds are the 32 each of its sixteen published interfaces is
        // given.
        .ena_queue_limits(512, EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8in.48xlarge")
        .cores_in_steps_of(XEON6_HALF_HOST_CORE_STEP)
        .cores_from(XEON6_HALF_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(128)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(300.0, 300.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(768, EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // The whole host: its volumes are spread over two EBS cards, its network over two network
    // cards — each of which carries the instance's whole published figure and is offered an
    // Elastic Fabric Adapter of its own — and its cores sit on both processor sockets, so they are
    // published in sixes.
    PublishedInstanceTypeFacts::of("m8in.96xlarge")
        .cores_in_steps_of(XEON6_WHOLE_HOST_CORE_STEP)
        .cores_from(XEON6_WHOLE_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(120_000, 480_000, 120_000, 480_000)
        .dedicated_ebs_attachments(128)
        .ebs_cards(2)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        // The instance's own published column names the 600 Gigabit its two network cards carry
        // TOGETHER, while each CARD carries — and names — the half of that figure its own
        // processor socket is given.
        .network(NETWORK_WHOLE_HOST_PERFORMANCE)
        .network_bandwidth(NETWORK_CARD_GBPS, NETWORK_CARD_GBPS)
        .network_card(NETWORK_CARD_PERFORMANCE)
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        // The queues ONE of those cards holds: the queues of the adapter that card IS, which is
        // the figure the single-card size holding HALF this host publishes for its own card,
        // rather than the count the two cards hold together.
        .ena_queue_limits(
            XEON6_PER_SOCKET_ENA_QUEUES_PER_CARD,
            EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(2)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8in.metal-48xl")
        .cores_in_steps_of(XEON6_HALF_HOST_CORE_STEP)
        .cores_from(XEON6_HALF_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(60_000, 240_000, 60_000, 240_000)
        // A bare metal size reports its HOST's own figure, which is the one its widest
        // virtualized size of the same width publishes.
        .shared_ebs_attachments(128)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network_bandwidth(300.0, 300.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(768, EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(1)
        .ena_srd(true)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .auto_recovery(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8in.metal-96xl")
        .cores_in_steps_of(XEON6_WHOLE_HOST_CORE_STEP)
        .cores_from(XEON6_WHOLE_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(120_000, 480_000, 120_000, 480_000)
        .shared_ebs_attachments(128)
        .ebs_cards(2)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        // The instance's own published column names the 600 Gigabit its two network cards carry
        // TOGETHER, while each CARD carries — and names — the half of that figure its own
        // processor socket is given.
        .network(NETWORK_WHOLE_HOST_PERFORMANCE)
        .network_bandwidth(NETWORK_CARD_GBPS, NETWORK_CARD_GBPS)
        .network_card(NETWORK_CARD_PERFORMANCE)
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        // The queues ONE of those cards holds: the queues of the adapter that card IS, which is
        // the figure the single-card size holding HALF this host publishes for its own card,
        // rather than the count the two cards hold together.
        .ena_queue_limits(
            XEON6_PER_SOCKET_ENA_QUEUES_PER_CARD,
            EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUE_CEILING,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(2)
        .ena_srd(true)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .auto_recovery(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // X2idn — memory optimized for in-memory databases on the same 3rd generation Intel Xeon
    // Scalable (Ice Lake) host as the X2iedn family beside it and at the same sustained 3.5
    // GHz, with 16 GiB of memory per vCPU and local NVMe devices: the host's two 1,900 GB
    // devices, of which the narrowest size holds one, while the `24xlarge` holds two smaller
    // 1,425 GB ones. Its EBS bandwidth is dedicated at every published size, 2,500 Mbps per
    // `xlarge` of the ladder, and its IOPS figure is the share of the family's published
    // 260,000 ceiling that the size's bandwidth carries, which that ceiling caps from the
    // `24xlarge` up. The volumes come out of the pool the type shares with its interfaces and
    // its local devices, so the limit each size reports is what that pool leaves, and a bare
    // metal size reports the 31 volumes its host's own pool leaves. CloudWatch action based
    // recovery is offered at every size, the bare metal one included, ENA Express on the whole
    // family — every published size carrying the family's full network share — and the Elastic
    // Fabric Adapter only on the sizes that hold the whole host. Neither reboot migration nor a
    // local PTP hardware clock is offered on this hardware generation. The cores of the
    // virtualized sizes sit on both of the host's processor sockets and are taken one per
    // socket, so those sizes publish the even counts alone while the bare metal one publishes
    // every count, and that bare metal size is offered the legacy BIOS boot mode alone. Each
    // interface of a virtualized size is given the
    // [`ICE_LAKE_MEMORY_ENA_QUEUES_PER_INTERFACE`] its share of the host's adapter carries,
    // while the bare metal size, whose guest drives that adapter with no hypervisor handing out
    // its queues, is given the [`ICE_LAKE_MEMORY_WHOLE_HOST_ENA_QUEUES_PER_INTERFACE`] of the
    // whole adapter.
    PublishedInstanceTypeFacts::of("x2idn.16xlarge")
        .memory_gib(1_024)
        .cores_in_steps_of(2)
        .ebs(40_000, 173_333, 40_000, 173_333)
        .ebs_attachments(26)
        .instance_store(1, 1_900)
        .network_bandwidth(50.0, 50.0)
        .ena_queues(ICE_LAKE_MEMORY_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .processor("Intel", 3.5)
        .auto_recovery(true)
        .ena_srd(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("x2idn.24xlarge")
        .memory_gib(1_536)
        .cores_in_steps_of(2)
        .ebs(60_000, 260_000, 60_000, 260_000)
        .ebs_attachments(25)
        .instance_store(2, 1_425)
        .network_bandwidth(75.0, 75.0)
        .ena_queues(ICE_LAKE_MEMORY_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .processor("Intel", 3.5)
        .auto_recovery(true)
        .ena_srd(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("x2idn.32xlarge")
        .memory_gib(2_048)
        .cores_in_steps_of(2)
        .ebs(80_000, 260_000, 80_000, 260_000)
        .ebs_attachments(25)
        .instance_store(2, 1_900)
        .network_bandwidth(100.0, 100.0)
        .ena_queues(ICE_LAKE_MEMORY_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .processor("Intel", 3.5)
        .auto_recovery(true)
        .ena_srd(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("x2idn.metal")
        .memory_gib(2_048)
        .ebs(80_000, 260_000, 80_000, 260_000)
        .ebs_attachments(31)
        .instance_store(2, 1_900)
        .network_bandwidth(100.0, 100.0)
        .ena_queues(ICE_LAKE_MEMORY_WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .processor("Intel", 3.5)
        .auto_recovery(true)
        .ena_srd(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(false, false),
    // M6in — general purpose built for the NETWORK, on the same 3rd generation Intel Xeon
    // Scalable (Ice Lake) host as the C8in family's predecessor and at a sustained 3.5 GHz,
    // with no local instance store. The host carries 200 Gigabit of network and 100 Gbps of EBS
    // bandwidth, each size taking its published share of both, so its EBS figures are the `n`
    // ladder's rows of "Amazon EBS optimized instance types": a baseline the sizes below the
    // `8xlarge` burst above, up to 25,000 Mbps and 100,000 IOPS, then dedicated bandwidth from
    // that size up to 100,000 Mbps and 400,000 IOPS. Its EBS volumes come out of the pool
    // shared with its interfaces and publish 27 attachments at every virtualized size, while
    // the bare metal size reports the 31 its host's own pool leaves. The adapter takes a
    // configurable number of ENA queues on its virtualized sizes — changing them being the
    // hypervisor's to do, which a bare metal instance has none of — ENA Express is offered from
    // the size that carries the
    // family's whole dedicated share up, and the Elastic Fabric Adapter only on the two sizes
    // that hold the whole host — which carry TWO network cards, and so two Elastic Fabric
    // Adapters and half the family's interface limit per card. The family takes no interface
    // attachment from a secondary network, so no private address at all is available on one,
    // and it carries no local PTP hardware clock. Its two largest sizes publish core counts
    // that go up in twos from four rather than every count up to their default, the sizes below
    // them and the bare metal one publishing every count. That bare metal size is offered the
    // legacy BIOS boot mode alone, CloudWatch action based recovery and reboot migration — the
    // move to another host being the HOST's to make and not the hypervisor's it has none of —
    // and ENA Express, which its adapter carries whether or not a hypervisor sits under the
    // guest. The two widest sizes take eight interfaces per card, so the instance's own limit
    // is the sixteen its two cards take together, and each of those cards carries the whole
    // instance's published network bandwidth rather than a share of it, while each card's own
    // column names the ceiling that card's hardware reaches
    // ([`NETWORK_OPTIMIZED_ICE_LAKE_CARD_PERFORMANCE`]). The adapter's queue figures are this
    // host's own, the same ladder its compute optimized sibling publishes: the queues one
    // interface is given by default — which a size narrower than that count publishes its own
    // vCPUs as, and which a bare metal size, whose guest drives the adapter itself, publishes the
    // adapter's whole count of — the queues one card holds, the ceiling one interface may be
    // given, and the interfaces a card takes beyond the ones the size publishes once those queues
    // are redistributed. A bare metal size publishes no card total and no additional interfaces
    // at all, there being no hypervisor to redistribute its queues.
    PublishedInstanceTypeFacts::of("m6in.large")
        // The smallest size's published share of its host is 1,562.5 Mbps — 15,625 tenths of an
        // Mbps — which the integer bandwidth member reports as 1,562 while the throughput
        // member carries the megabytes of the whole figure.
        .ebs_in_tenth_mbps(15_625, 6_250, 250_000, 100_000)
        .ebs_attachments(27)
        .network_bandwidth(3.125, 25.0)
        .flexible_ena_queues(true)
        // Three interfaces of the two queues this size's adapter hands each of them, and the two
        // vCPUs of the size as the most one interface may be given.
        .ena_queues(2)
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m6in.xlarge")
        .ebs(3_125, 12_500, 25_000, 100_000)
        .ebs_attachments(27)
        .network_bandwidth(6.25, 30.0)
        .flexible_ena_queues(true)
        // Four interfaces of four queues each, and four vCPUs to give them to.
        .ena_queues(4)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m6in.2xlarge")
        .ebs(6_250, 25_000, 25_000, 100_000)
        .ebs_attachments(27)
        .network_bandwidth(12.5, 40.0)
        .flexible_ena_queues(true)
        .ena_queues(8)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m6in.4xlarge")
        .ebs(12_500, 50_000, 25_000, 100_000)
        .ebs_attachments(27)
        .network_bandwidth(25.0, 50.0)
        .flexible_ena_queues(true)
        // Eight interfaces of the eight queues this size's adapter hands each of them, and the
        // sixteen vCPUs of the size as the most one interface may be given.
        .ena_queues(8)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m6in.8xlarge")
        .ebs(25_000, 100_000, 25_000, 100_000)
        .ebs_attachments(27)
        .network_bandwidth(50.0, 50.0)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES)
        .ena_queue_limits(128, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        // The eight-interface card of this adapter takes two interfaces beyond the ones the size
        // publishes once its queues are redistributed.
        .additional_flexible_interfaces(2)
        .efa(0)
        .ena_srd(true)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m6in.12xlarge")
        .ebs(37_500, 150_000, 37_500, 150_000)
        .ebs_attachments(27)
        .network_bandwidth(75.0, 75.0)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES)
        .ena_queue_limits(128, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        // The queues this size's card holds leave room for four interfaces beyond the eight it
        // publishes once they are redistributed.
        .additional_flexible_interfaces(4)
        .efa(0)
        .ena_srd(true)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m6in.16xlarge")
        .ebs(50_000, 200_000, 50_000, 200_000)
        .ebs_attachments(27)
        .network_bandwidth(100.0, 100.0)
        .flexible_ena_queues(true)
        // Fifteen interfaces of sixteen queues each, and one interface beyond them.
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES)
        .ena_queue_limits(240, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(1)
        .efa(0)
        .ena_srd(true)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m6in.24xlarge")
        .cores_in_steps_of(2)
        .cores_from(4)
        .ebs(75_000, 300_000, 75_000, 300_000)
        .ebs_attachments(27)
        .network_bandwidth(150.0, 150.0)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(480, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        // Fifteen interfaces, and nine beyond them: the queues this size's card holds leave room
        // for the whole host's interface count once they are redistributed.
        .additional_flexible_interfaces(9)
        .efa(0)
        .ena_srd(true)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m6in.32xlarge")
        .cores_in_steps_of(2)
        .cores_from(4)
        .ebs(100_000, 400_000, 100_000, 400_000)
        .ebs_attachments(27)
        // The whole host's 200 Gigabit, which EACH of its two cards carries — a card of a
        // multi-card type is the instance's network adapter rather than a share of it — while each
        // card's own column names the ceiling that card reaches.
        .network_bandwidth(200.0, 200.0)
        .network_card(NETWORK_OPTIMIZED_ICE_LAKE_CARD_PERFORMANCE)
        .flexible_ena_queues(true)
        .interfaces(16)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(256, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(4)
        .efa(2)
        .ena_srd(true)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m6in.metal")
        .ebs(100_000, 400_000, 100_000, 400_000)
        .ebs_attachments(31)
        .network_bandwidth(200.0, 200.0)
        .network_card(NETWORK_OPTIMIZED_ICE_LAKE_CARD_PERFORMANCE)
        .interfaces(16)
        // The guest drives the adapter directly, so an interface is given the adapter's full count
        // of queues by default; the queues of the card as a whole cannot be redistributed with no
        // hypervisor to redistribute them, so no total is published.
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES)
        .efa(2)
        .ena_srd(true)
        .processor("Intel", 3.5)
        .auto_recovery(true)
        .host_features(true, false)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .ipv4_per_secondary_interface(0),
    // C8ine — compute optimized built for the network on the same eighth generation Intel
    // hardware as the C8in family above, at the same sustained 3.9 GHz, and reading the same
    // rows of "Amazon EBS optimized instance types": 650 Mbps and 3,600 IOPS on its narrowest
    // size, then the ladder's 1,250 Mbps and 6,000 IOPS per `xlarge` of width, a baseline the
    // sizes below the `8xlarge` burst above up to 10,000 Mbps and 40,000 IOPS, and dedicated
    // bandwidth from that size up — the recorded `12xlarge` row being that ladder's 15,000
    // Mbps and 60,000 IOPS. Its volumes are attached to EBS hardware of the type's own rather
    // than out of the pool shared with its interfaces and its devices, so the limit it reports
    // is the type's own 32 volumes of the `dedicated` kind at every size. Its connection
    // tracking holds an established TCP connection for the 350 s of this hardware generation;
    // ENA Express is offered at NO size of the family, the published list of the types whose
    // adapter carries that transport leaving it out; the packets of a session cannot be copied
    // under its guest and it carries no local PTP hardware clock, while an instance IS migrated
    // on a user-initiated reboot; it takes no interface attachment from a secondary network, so
    // no private address at all is available on one; and the family is offered neither on a
    // Dedicated Host nor with hibernation, which the published prerequisites name its sibling
    // compute families for and not this one.
    //
    // Its network figures are published per size as the share of that host the size takes — 6.25
    // Gigabit per `xlarge` of width — and this family holds every share DEDICATED, so each size
    // reports its share as the bandwidth it sustains and the bandwidth it reaches alike, up to the
    // whole 75 Gigabit of the `12xlarge`, which holds the host. The narrowest size's share is a
    // FRACTION of a Gigabit, which the column published for the instance writes out in full while
    // the column published for its card carries that same figure to the hundredth.
    // Its interface and address limits are the family's own published ones rather than its ladder
    // step's: four interfaces at the narrowest size, where the step publishes three, the step's
    // own count from the `xlarge` up, and twelve on the size that holds the whole host, with the
    // private addresses one interface takes climbing from 20 at the narrowest size to the 30 of
    // the two above it and the 50 of the `4xlarge` up.
    // Its adapter hands an interface ONE queue per vCPU of the size, up to the
    // [`EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES`] of the whole adapter, which the `8xlarge`
    // reaches and the size above it publishes too; a card holds exactly the queues its published
    // interfaces are given together — the 384 of the whole-host size's twelve interfaces at 32
    // queues each; and one interface may be given at most the count published for its own width,
    // up to that host's [`EIGHTH_GENERATION_INTEL_ENA_QUEUE_CEILING`] on the whole-host size,
    // which it reaches on queues the card's other interfaces give up. No size of the family takes
    // an interface BEYOND the ones it publishes once those queues are configured.
    PublishedInstanceTypeFacts::of("c8ine.large")
        .ebs(650, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .interfaces(4)
        .ipv4_per_interface(20)
        // The share this size sustains is a fraction of a Gigabit that the published column
        // writes out in full, while the column published for its CARD carries that same figure
        // to the hundredth the card's table prints.
        .network("3.125 Gigabit")
        .network_card("3.12 Gigabit")
        .network_bandwidth(3.125, 3.125)
        // One queue per vCPU of the size on each of its four published interfaces, which
        // together are the queues its card holds.
        .ena_queue_limits(8, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8ine.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(30)
        .network_bandwidth(6.25, 6.25)
        // Four interfaces of four queues each, one per vCPU of the size.
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8ine.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(30)
        .network_bandwidth(12.5, 12.5)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8ine.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(50)
        .network_bandwidth(25.0, 25.0)
        // One queue per vCPU again, the sixteen of this size, over its eight interfaces.
        .ena_queues(16)
        .ena_queue_limits(128, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8ine.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(50)
        .network_bandwidth(50.0, 50.0)
        // The adapter's own full count, which this size's vCPUs reach, on each of its eight
        // interfaces.
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(256, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c8ine.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .interfaces(12)
        .ipv4_per_interface(50)
        .network_bandwidth(75.0, 75.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        // The queues its card holds are the ones its twelve published interfaces are given
        // together, this size holding the whole host its guest drives the adapter of.
        .ena_queue_limits(384, EIGHTH_GENERATION_INTEL_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // M8ine — the GENERAL PURPOSE share of that same eighth generation Intel network optimized
    // host, with the memory its `m` names rather than the memory of a compute size: one host, one
    // published column at each width, so every figure of the C8ine rows above holds here and only
    // the memory per vCPU differs. Its EBS rows are that host's — 650 Mbps and 3,600 IOPS on the
    // narrowest size, then 1,250 Mbps and 6,000 IOPS per `xlarge` of width, a baseline the sizes
    // below the `8xlarge` burst above up to 10,000 Mbps and 40,000 IOPS, and dedicated bandwidth
    // from that size up to the 15,000 Mbps and 60,000 IOPS of the `12xlarge` that holds the host —
    // and its volumes are attached to EBS hardware of the type's own, so every size reports the
    // type's own 32 volumes of the `dedicated` kind. Its network shares are DEDICATED at every
    // size, 6.25 Gigabit per `xlarge` of width up to the whole 75 Gigabit of the host, the
    // narrowest size's share being a fraction of a Gigabit that the instance's column writes out
    // in full while its card's column carries it to the hundredth. Its connection tracking holds
    // an established TCP connection for the 350 s of this hardware generation; ENA Express is
    // offered at NO size of the family; the packets of a session cannot be copied under its guest
    // and it carries no local PTP hardware clock, while an instance IS migrated on a
    // user-initiated reboot; it takes no interface attachment from a secondary network, so no
    // private address at all is available on one; and the family is offered neither on a
    // Dedicated Host nor with hibernation.
    PublishedInstanceTypeFacts::of("m8ine.large")
        .ebs(650, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .interfaces(4)
        .ipv4_per_interface(20)
        // The share this size sustains is a fraction of a Gigabit that the published column writes
        // out in full, while the column published for its CARD carries that same figure to the
        // hundredth the card's table prints.
        .network("3.125 Gigabit")
        .network_card("3.12 Gigabit")
        .network_bandwidth(3.125, 3.125)
        // One queue per vCPU of the size on each of its four published interfaces, which together
        // are the queues its card holds.
        .ena_queue_limits(8, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8ine.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(30)
        .network_bandwidth(6.25, 6.25)
        // Four interfaces of four queues each, one per vCPU of the size.
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8ine.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(30)
        .network_bandwidth(12.5, 12.5)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8ine.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(50)
        .network_bandwidth(25.0, 25.0)
        // One queue per vCPU again, the sixteen of this size, over its eight interfaces.
        .ena_queues(EIGHTH_GENERATION_INTEL_ENA_QUEUES)
        .ena_queue_limits(128, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8ine.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .ipv4_per_interface(50)
        .network_bandwidth(50.0, 50.0)
        // The adapter's own full count, which this size's vCPUs reach, on each of its eight
        // interfaces.
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(256, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m8ine.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .interfaces(12)
        .ipv4_per_interface(50)
        .network_bandwidth(75.0, 75.0)
        .ena_queues(EIGHTH_GENERATION_INTEL_WHOLE_HOST_ENA_QUEUES)
        // The queues its card holds are the ones its twelve published interfaces are given
        // together, this size holding the whole host its guest drives the adapter of.
        .ena_queue_limits(384, EIGHTH_GENERATION_INTEL_ENA_QUEUE_CEILING)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
];
