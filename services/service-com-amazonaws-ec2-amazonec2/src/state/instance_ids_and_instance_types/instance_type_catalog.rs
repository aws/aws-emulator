// SPDX-License-Identifier: CC0-1.0

//! The per-instance-type hardware facts AWS publishes, as a table.
//!
//! An instance type's size ladder — its vCPUs, its cores and threads, its memory — follows
//! from its NAME, and the module above derives it that way. Its HARDWARE does not: how many
//! local devices it carries and how big they are, the EBS bandwidth and IOPS AWS dedicates
//! to it, how many volumes it can hold attached and whether that limit is its own, its
//! network performance and interface limits, its processor and that processor's sustained
//! frequency, its accelerators, and which host features it is offered with (Dedicated Hosts,
//! CloudWatch action based recovery, hibernation, reboot migration, in-transit encryption)
//! are FACTS of the type that AWS publishes per type. No function of the name yields them:
//! two types of one size differ in all of them, and two sizes of one family do not scale by
//! the size multiplier.
//!
//! So they are held here, one row per instance type, and
//! [`super::instance_type_info`] reports what the row carries. A column a row leaves unset
//! is one the derivation above answers for every type of the catalog, and a type with no row
//! is described by that derivation alone — the table grows as AWS's published figures for
//! more of the catalog are recorded here, and nothing about the way a row is read depends on
//! which types have one.

use super::*;
use crate::ops::types::{
    EbsCardInfo, FpgaDeviceInfo, FpgaDeviceMemoryInfo, FpgaInfo, GpuDeviceInfo,
    GpuDeviceMemoryInfo, GpuInfo, InferenceAcceleratorInfo, InferenceDeviceInfo,
    InferenceDeviceMemoryInfo, MediaAcceleratorInfo, MediaDeviceInfo, MediaDeviceMemoryInfo,
    NeuronDeviceCoreInfo, NeuronDeviceInfo, NeuronDeviceMemoryInfo, NeuronInfo,
};
// The ENA queue ceiling of the 3rd generation Intel Xeon Scalable (Ice Lake) host's adapter,
// read from the table of the compute optimized families on that host: the general purpose
// family below sits on the SAME host, so the two read one figure rather than writing it twice.
use sixth_generation_intel_compute_rows::SIXTH_GENERATION_INTEL_BURST_GBPS as ICE_LAKE_BURST_GBPS;
use sixth_generation_intel_compute_rows::SIXTH_GENERATION_INTEL_ENA_QUEUE_CEILING_PER_INTERFACE as ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE;
// The sustained frequency of the 2nd generation Intel Xeon Scalable (Cascade Lake) part, read
// from the graphics family's table: the figure is the PROCESSOR's, so every family built on that
// part reads one figure rather than writing it again.
use fourth_generation_graphics_rows::CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ as CASCADE_LAKE_SUSTAINED_GHZ;
// And the queues one interface of a guest holding a whole accelerated network card is handed,
// read from the GPU table for the same reason: one figure of that class of card.
use gpu_rows::ACCELERATED_WHOLE_CARD_ENA_QUEUES_PER_INTERFACE;

mod amd_epyc_rows;
mod block_storage_optimized_graviton_compute_rows;
mod block_storage_optimized_graviton_general_purpose_rows;
mod block_storage_optimized_graviton_memory_rows;
mod burstable_rows;
mod burstable_xen_rows;
mod dense_hdd_storage_rows;
mod dense_nvme_storage_rows;
mod eighth_generation_graviton_extended_storage_rows;
mod eighth_generation_graviton_general_purpose_rows;
mod eighth_generation_graviton_memory_rich_rows;
mod eighth_generation_graviton_memory_storage_rows;
mod eighth_generation_graviton_network_rows;
mod eighth_generation_amd_frequency_optimized_rows;
mod eighth_generation_graviton_storage_rows;
mod eighth_generation_intel_compute_rows;
mod eighth_generation_intel_memory_rich_rows;
mod eighth_generation_intel_memory_storage_rows;
mod eighth_generation_intel_rows;
mod eighth_generation_intel_storage_rows;
mod fifth_generation_intel_block_storage_rows;
mod fifth_generation_intel_compute_rows;
mod fifth_generation_intel_memory_rows;
mod fifth_generation_intel_nvme_compute_rows;
mod fifth_generation_intel_rows;
mod fifth_generation_network_optimized_rows;
mod first_generation_graviton_rows;
mod fourth_generation_graphics_rows;
mod fourth_generation_xen_rows;
mod fpga_accelerated_rows;
mod general_purpose_nvme_rows;
mod gpu_rows;
mod high_frequency_memory_rows;
mod high_frequency_nvme_rows;
mod intel_extended_storage_rows;
mod intel_nvme_compute_rows;
mod intel_storage_optimized_rows;
mod mac_host_rows;
mod media_accelerated_rows;
mod memory_optimized_network_rows;
mod memory_optimized_nvme_rows;
mod network_optimized_rows;
mod neuron_accelerated_rows;
mod newest_generation_graviton_memory_rows;
mod newest_generation_graviton_extended_storage_rows;
mod newest_generation_graviton_storage_rows;
mod newest_generation_graviton_general_purpose_rows;
mod newest_generation_graviton_rows;
mod newest_generation_graviton_storage_compute_rows;
mod newest_generation_graviton_storage_general_purpose_rows;
mod newest_generation_graviton_storage_memory_rows;
mod previous_generation_rows;
mod published_accelerator_inventories;
mod seventh_generation_graphics_extended_rows;
mod seventh_generation_graphics_rows;
mod seventh_generation_graviton_general_purpose_rows;
mod seventh_generation_graviton_memory_rows;
mod seventh_generation_graviton_memory_storage_rows;
mod seventh_generation_intel_flex_rows;
mod sixth_generation_graviton_compute_rows;
mod sixth_generation_graviton_memory_rows;
mod sixth_generation_graviton_nvme_rows;
mod sixth_generation_graviton_rows;
mod sixth_generation_intel_compute_rows;
mod sixth_generation_intel_memory_nvme_rows;
mod sixth_generation_intel_memory_rows;
mod storage_optimized_graviton_rows;
mod xen_high_memory_rows;
mod xen_storage_optimized_rows;
mod catalog_rows;
use catalog_rows::PUBLISHED_INSTANCE_TYPE_FACTS;

pub use published_accelerator_inventories::*;

/// The EBS-optimized performance AWS publishes for one instance type: the two bandwidth and
/// the two IOPS figures of its row in "Amazon EBS optimized instance types".
///
/// A size with dedicated bandwidth publishes its sustained figure as both its baseline and
/// its maximum; a size below the family's dedicated row publishes a baseline it bursts above
/// up to that maximum.
///
/// Written once in a row, copied out of it and projected into the modelled members, so it carries
/// `Copy` alone of the derivable traits: nothing formats or compares one.
#[derive(Clone, Copy)]
pub struct PublishedEbsPerformance {
    /// The bandwidth the type sustains, in TENTHS of an Mbps.
    ///
    /// The unit is a tenth because the published figure of a size whose share of its host's
    /// bandwidth is not a whole number of Mbps carries a fraction — 1,562.5 Mbps is 15,625
    /// tenths and 1,153.6 Mbps is 11,536 — and the two members that report it relate
    /// differently to that fraction: the integer `baselineBandwidthInMbps` cannot hold it and
    /// reports the whole Mbps, while `baselineThroughputInMBps` carries the megabytes of the
    /// UNtruncated figure, which is how the published table's Mbps and MB/s columns relate for
    /// such a size. Holding the figure in this one unit is what keeps the two members, and the
    /// per-card shares of them, from disagreeing about it.
    pub baseline_bandwidth_tenth_mbps: i32,
    /// The I/O operations per second it sustains.
    pub baseline_iops: i32,
    /// The bandwidth, in TENTHS of an Mbps, it can reach — the same unit, and for the same
    /// reason, as the sustained figure above.
    pub maximum_bandwidth_tenth_mbps: i32,
    /// The I/O operations per second it can reach.
    pub maximum_iops: i32,
    /// The sustained bandwidth in MEGABYTES per second, as the published table's MB/s column
    /// writes it, where that column is NOT the Mbps one in the other unit.
    ///
    /// The two readings of a sustained figure that carries a FRACTION of an Mbps do not always
    /// divide into each other: the integer `baselineBandwidthInMbps` member reports the whole
    /// Mbps below it, while `baselineThroughputInMBps` carries the published megabytes of the
    /// whole figure. A row whose figure is a whole tenth of an Mbps needs no such column — the
    /// tenths above carry it exactly, and the megabytes follow from them — so this is set only
    /// where the published megabytes are finer than that.
    pub baseline_throughput_m_bps: Option<f64>,
}

/// The tenths of an Mbps in one Mbps, the unit
/// [`PublishedEbsPerformance::baseline_bandwidth_tenth_mbps`] and
/// [`PublishedEbsPerformance::maximum_bandwidth_tenth_mbps`] count a published bandwidth in.
const EBS_TENTHS_PER_MBPS: i32 = 10;

impl PublishedEbsPerformance {
    /// The whole Mbps of a bandwidth of `tenths`, as the integer `baselineBandwidthInMbps` and
    /// `maximumBandwidthInMbps` members report it: neither can hold a fraction, so a published
    /// figure that carries one reports the whole Mbps below it.
    const fn whole_mbps(tenths: i32) -> i32 {
        tenths / EBS_TENTHS_PER_MBPS
    }

    /// The megabytes per second of a bandwidth of `tenths`, as the
    /// `baselineThroughputInMBps` and `maximumThroughputInMBps` members report it: the megabits
    /// of the WHOLE published figure, fraction included, in the other unit.
    ///
    /// ONE division, so the figure is the nearest double to the published decimal rather than
    /// the rounding of two steps.
    fn megabytes_of_tenths(tenths: i32) -> f64 {
        f64::from(tenths) / (f64::from(EBS_TENTHS_PER_MBPS) * EBS_MEGABITS_PER_MEGABYTE)
    }

    /// This row as the modelled `EbsOptimizedInfo`.
    ///
    /// The throughput members are the bandwidth ones in the other unit — a megabyte being
    /// [`EBS_MEGABITS_PER_MEGABYTE`] megabits — which is exactly how the published table's
    /// Mbps and MB/s columns relate; a row whose published megabytes carry digits the Mbps
    /// member cannot hold reports them as published
    /// ([`PublishedEbsPerformance::baseline_throughput_m_bps`]).
    pub fn to_ebs_optimized_info(self) -> EbsOptimizedInfo {
        EbsOptimizedInfo {
            baseline_bandwidth_in_mbps: Some(Self::whole_mbps(
                self.baseline_bandwidth_tenth_mbps,
            )),
            baseline_throughput_in_m_bps: Some(self.baseline_megabytes()),
            baseline_iops: Some(self.baseline_iops),
            maximum_bandwidth_in_mbps: Some(Self::whole_mbps(self.maximum_bandwidth_tenth_mbps)),
            maximum_throughput_in_m_bps: Some(Self::megabytes_of_tenths(
                self.maximum_bandwidth_tenth_mbps,
            )),
            maximum_iops: Some(self.maximum_iops),
        }
    }

    /// The megabytes per second of this row's sustained bandwidth, as the published MB/s column
    /// writes it: the published megabytes where the row carries them
    /// ([`PublishedEbsPerformance::baseline_throughput_m_bps`]), and else the tenths of an Mbps
    /// it holds, in the other unit.
    fn baseline_megabytes(self) -> f64 {
        match self.baseline_throughput_m_bps {
            Some(megabytes) => megabytes,
            None => Self::megabytes_of_tenths(self.baseline_bandwidth_tenth_mbps),
        }
    }

    /// This row spread over the `cards` EBS cards the type carries, as
    /// `EbsInfo$EbsCards` reports them.
    ///
    /// The cards of one instance are identical and the instance's own figures are what its
    /// cards carry together — the same way [`super::network_cards`] reads the network cards of
    /// an instance — so each card takes an equal share of the four figures. A card's share of
    /// the sustained bandwidth is taken in the same tenths the row holds it in, and reported
    /// through the same two readings, so a card cannot report that figure differently from the
    /// instance it belongs to.
    pub fn to_ebs_cards(self, cards: i32) -> Vec<EbsCardInfo> {
        let count = cards.max(1);
        let share = |figure: i32| (figure / count).max(1);
        let baseline_tenths = share(self.baseline_bandwidth_tenth_mbps);
        let maximum_tenths = share(self.maximum_bandwidth_tenth_mbps);
        (0..count)
            .map(|index| EbsCardInfo {
                ebs_card_index: Some(index),
                baseline_bandwidth_in_mbps: Some(Self::whole_mbps(baseline_tenths)),
                baseline_throughput_in_m_bps: Some(Self::megabytes_of_tenths(baseline_tenths)),
                baseline_iops: Some(share(self.baseline_iops)),
                maximum_bandwidth_in_mbps: Some(Self::whole_mbps(maximum_tenths)),
                maximum_throughput_in_m_bps: Some(Self::megabytes_of_tenths(maximum_tenths)),
                maximum_iops: Some(share(self.maximum_iops)),
            })
            .collect()
    }
}

/// The published facts of ONE instance type.
///
/// Every column is optional: `None` means AWS's figure for this type is the one the
/// derivation above computes for every type, so the row says nothing about it.
///
/// A row is written once, read by [`published_instance_type_facts`] and projected into the
/// modelled members; it is never formatted or compared, so it carries `Copy` alone of the
/// derivable traits — a `Debug` or a `PartialEq` for a structure this wide is compiled code the
/// emulator's one integration-test binary would carry for no reader.
#[derive(Clone, Copy)]
pub struct PublishedInstanceTypeFacts {
    /// The instance type these facts are about — a value of the modelled `InstanceType`
    /// enum.
    pub instance_type: &'static str,
    /// Is it "the latest generation instance type of an instance family" — AWS's "Previous
    /// generation instances" page answers per family, and a family that page lists is NOT.
    pub current_generation: Option<bool>,
    /// Is it "a burstable performance T instance type"
    /// (`InstanceTypeInfo$BurstablePerformanceSupported`), where the answer for the type is not
    /// the one its family letter gives: the first burstable family predates the CPU credit
    /// model that member reports, so AWS publishes it as not one.
    pub burstable_performance_supported: Option<bool>,
    /// Its memory, in MiB, where the family's ratio of memory to vCPUs is its own.
    pub memory_mib: Option<i64>,
    /// The vCPUs it runs with, where AWS's figure for the type is its own rather than the one
    /// its step of the size ladder carries.
    pub default_vcpus: Option<i32>,
    /// The threads each of its cores runs (`VCpuInfo$DefaultThreadsPerCore`), where AWS's
    /// figure for the type is its own rather than the one its processor's architecture gives:
    /// a type whose hardware runs — or is shipped with — one thread per core publishes its
    /// vCPUs as that many CORES.
    pub threads_per_core: Option<i32>,
    /// The step the published core counts of the type go up in (`VCpuInfo$ValidCores`): a
    /// type whose cores sit on more than one processor socket takes them one per socket, so
    /// its counts are multiples of the sockets rather than every count up to its default.
    pub valid_core_step: Option<i32>,
    /// The smallest core count AWS publishes for the type, where its published list starts
    /// above its step rather than at it.
    pub valid_core_minimum: Option<i32>,
    /// The cores ONE compute complex of the type's processor carries, where its cores are
    /// enabled core by core inside a complex and a whole complex at a time beyond one: the
    /// published counts of such a type are every count up to a complex's cores, and then the
    /// multiples of them (`VCpuInfo$ValidCores`), rather than every count up to its default.
    pub cores_per_complex: Option<i32>,
    /// The step the counts INSIDE one of those complexes go up in, where the type's cores are
    /// not handed out one at a time inside one: a width whose cores are given out in pairs
    /// publishes the even counts of a complex rather than every count of it, and the floor of
    /// its published list ([`PublishedInstanceTypeFacts::valid_core_minimum`]) applies inside
    /// the complex as well as above it.
    pub cores_per_complex_step: Option<i32>,
    /// The core counts AWS publishes for the type (`VCpuInfo$ValidCores`), where its published
    /// list is not one the step, the floor and the complex above describe at all: the counts a
    /// type's hardware is offered are the type's own, and a row that holds the list carries it
    /// whole, in the order AWS writes it.
    pub published_valid_cores: Option<&'static [i32]>,
    /// Its EBS-optimized performance.
    pub ebs_performance: Option<PublishedEbsPerformance>,
    /// How many Amazon EBS volumes it can hold attached.
    pub maximum_ebs_attachments: Option<i32>,
    /// Whether that limit is shared with its interfaces and instance store devices or is the
    /// EBS volumes' own — one value of the modelled `AttachmentLimitType`.
    pub attachment_limit_type: Option<&'static str>,
    /// Its local instance store, as (devices, GB each). A row that publishes NO devices
    /// (`Some((0, 0))`) says the type carries no instance store at all, which is a fact as
    /// much as a device count is; a row that leaves this unset keeps the derived answer.
    pub instance_store_devices: Option<(i32, i64)>,
    /// Whether that store is encrypted (`InstanceStorageInfo$EncryptionSupport`), where the
    /// published answer for the type is not the one its device model gives: a store AWS
    /// encrypts with a key the host holds reports `required` whether or not the devices are
    /// presented as NVMe ones, which `InstanceStorageInfo$NvmeSupport` answers on its own.
    pub instance_store_encrypted: Option<bool>,
    /// "The network performance", as the published table writes it.
    pub network_performance: Option<&'static str>,
    /// The network bandwidth AWS publishes for the type, in Gbps, as (the figure it sustains,
    /// the figure it can reach).
    ///
    /// This is the ONE published network figure of the type, and what differs between the
    /// members that report it is only the reading: `NetworkInfo$NetworkPerformance` is its
    /// TEXT as the published table writes that column — `Up to` the ceiling where the size
    /// sustains less than it reaches, and the figure itself where it sustains what it reaches
    /// ([`PublishedInstanceTypeFacts::published_network_performance`]) — while a network card
    /// of the type reports the same figure in Gbps through
    /// `NetworkCardInfo$BaselineBandwidthInGbps` and `$PeakBandwidthInGbps`. A row carries
    /// the pair rather than the text because the text of an `Up to` row does not say what the
    /// size SUSTAINS, which is half the published figure.
    pub network_bandwidth_gbps: Option<(f64, f64)>,
    /// "The network performance of each network card" (`NetworkCardInfo$NetworkPerformance`),
    /// where the column AWS publishes for ONE CARD of the type is not the instance's own: a
    /// card's column names what that CARD carries — the ceiling its hardware reaches, which a
    /// type whose cards each carry less than the instance's whole figure publishes below it —
    /// while `NetworkInfo$NetworkPerformance` names what the instance is given. A row that
    /// publishes no card column of its own leaves every card reporting the instance's.
    pub network_card_performance: Option<&'static str>,
    /// The bandwidth, in Gbps, of the DEFAULT network card
    /// (`NetworkInfo$DefaultNetworkCardIndex`) of a type whose cards are NOT all alike, as (the
    /// figure that card sustains, the figure it can reach).
    ///
    /// An accelerated type whose Elastic Fabric Adapters sit one per card carries its ordinary
    /// interface traffic on a card of its own beside them: that card publishes its own rate and
    /// takes no adapter, so it lists the plain interface alone, while every other card of the
    /// type carries the rate [`PublishedInstanceTypeFacts::network_bandwidth_gbps`] publishes. A
    /// row that leaves this unset has cards that are all alike, which is what every other type
    /// publishes.
    pub default_network_card_bandwidth_gbps: Option<(f64, f64)>,
    /// The bandwidth weightings the type can be configured with
    /// (`NetworkInfo$BandwidthWeightings`): a type whose network and EBS bandwidth can be
    /// weighted towards one or the other publishes the weightings it accepts, one value of
    /// the modelled `BandwidthWeightingType` per entry, and a type whose bandwidth is fixed
    /// publishes none at all.
    pub bandwidth_weightings: Option<&'static [&'static str]>,
    /// Whether the number of ENA queues can be changed
    /// (`NetworkInfo$FlexibleEnaQueuesSupport`), where AWS's answer for the type is its own
    /// rather than the one its hardware generation gives.
    pub flexible_ena_queues_supported: Option<bool>,
    /// The ENA queues each of the type's network interfaces is given by default
    /// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): a figure of the adapter the type's
    /// network card carries, which AWS publishes per instance type. A row that publishes none
    /// leaves the member absent, the way every other member the catalog has no fact for is
    /// reported absent rather than invented.
    pub ena_queues_per_interface: Option<i32>,
    /// The ENA queues ONE of the type's network cards holds
    /// (`NetworkCardInfo$MaximumEnaQueueCount`): the queues its published interfaces are given
    /// together, which the card can be reconfigured to hand out differently. A row that
    /// publishes no such total leaves the member absent, the way every other member the catalog
    /// has no fact for is reported absent rather than invented — which is what AWS reports for a
    /// card whose queues cannot be redistributed at all.
    pub maximum_ena_queue_count: Option<i32>,
    /// The most ENA queues ONE interface of that card may be given
    /// (`NetworkCardInfo$MaximumEnaQueueCountPerInterface`): the published ceiling of the
    /// adapter the card carries, which an interface reaches on queues the card's others give up.
    /// A row that publishes no ceiling leaves the member absent.
    pub maximum_ena_queue_count_per_interface: Option<i32>,
    /// The interfaces one card takes BEYOND the ones the type publishes once its ENA queues are
    /// configured (`NetworkCardInfo$AdditionalFlexibleNetworkInterfaces`, "in addition to the
    /// base number specified by `maximumNetworkInterfaces`"), where the row publishes the
    /// figure.
    pub additional_flexible_network_interfaces: Option<i32>,
    /// The most network interfaces it can have attached.
    pub maximum_network_interfaces: Option<i32>,
    /// The most private IPv4 addresses each of those interfaces can have.
    pub ipv4_addresses_per_interface: Option<i32>,
    /// The Elastic Fabric Adapters it is offered, zero where it is offered none.
    pub efa_interfaces: Option<i32>,
    /// Who makes its processor (`ProcessorInfo$Manufacturer`).
    pub processor_manufacturer: Option<&'static str>,
    /// That processor's sustained all-core frequency, in GHz.
    pub sustained_clock_speed_ghz: Option<f64>,
    /// Is the type offered on a Dedicated Host?
    pub dedicated_hosts_supported: Option<bool>,
    /// Is Amazon CloudWatch action based recovery supported?
    pub auto_recovery_supported: Option<bool>,
    /// Whether Elastic Network Adapter is supported — one value of the modelled `EnaSupport`,
    /// which AWS publishes per instance type ("Enable enhanced networking with ENA").
    pub ena_support: Option<&'static str>,
    /// Does the type support ENA Express, the Scalable Reliable Datagram transport AWS
    /// publishes the supported types of?
    pub ena_srd_supported: Option<bool>,
    /// The boot modes the type is offered with, where AWS's list for it is its own rather
    /// than the one its architecture and hypervisor give — one value of the modelled
    /// `BootModeType` per entry.
    pub supported_boot_modes: Option<&'static [&'static str]>,
    /// Is On-Demand hibernation supported?
    pub hibernation_supported: Option<bool>,
    /// Does the type encrypt in-transit traffic between instances automatically?
    pub encryption_in_transit_supported: Option<bool>,
    /// Is reboot migration during a user-initiated reboot supported?
    pub reboot_migration_supported: Option<bool>,
    /// Is a local Precision Time Protocol hardware clock supported?
    pub phc_supported: Option<bool>,
    /// Does the type support Traffic Mirroring — whether the packets of a session can be
    /// copied under its guest?
    pub traffic_mirroring_supported: Option<bool>,
    /// Does it take interface attachments from a secondary network?
    pub secondary_network_supported: Option<bool>,
    /// The most private IPv4 addresses one interface attached from a secondary network can
    /// have (`NetworkInfo$Ipv4AddressesPerSecondaryInterface`), reported whatever the answer
    /// above is where the row publishes it.
    pub ipv4_addresses_per_secondary_interface: Option<i32>,
    /// Is Nitro Enclaves supported?
    pub nitro_enclaves_supported: Option<bool>,
    /// Is NitroTPM supported — the virtual trusted platform module AWS publishes the supported
    /// instance types of (`InstanceTypeInfo$NitroTpmSupport`) — where the published answer for
    /// the type is not the one its hypervisor gives?
    pub nitro_tpm_supported: Option<bool>,
    /// The EBS cards the type's volumes are attached to, where its row publishes hardware of
    /// its own for them (`EbsInfo$MaximumEbsCards`).
    pub ebs_cards: Option<i32>,
    /// The idle timeout, in seconds, its connection tracking applies to an established TCP
    /// connection by default (`DefaultConnectionTrackingConfiguration$DefaultTcpEstablishedTimeout`),
    /// where the type's own default is not the one every earlier type reports.
    pub default_tcp_established_timeout: Option<i32>,
    /// Whether Amazon EBS encryption is supported (`EbsInfo$EncryptionSupport`), where the
    /// published answer for the type is not the one its generation gives.
    pub ebs_encryption_supported: Option<bool>,
    /// The usage classes the type is offered in (`InstanceTypeInfo$SupportedUsageClasses`),
    /// where AWS's list for it is its own rather than the one its family gives — one value of
    /// the modelled `UsageClassType` per entry.
    pub usage_classes: Option<&'static [&'static str]>,
    /// Whether the type has an EBS-optimized mode — one value of the modelled
    /// `EbsOptimizedSupport` — where the published "EBS optimized" column of its row is not
    /// what its hardware generation gives. A type published as `unsupported` has no
    /// EBS-optimized performance to report either.
    pub ebs_optimized_support: Option<&'static str>,
    /// The placement group strategies the type is offered
    /// (`PlacementGroupInfo$SupportedStrategies`), where AWS's list for it is its own rather
    /// than the one its generation gives — one value of the modelled
    /// `PlacementGroupStrategy` per entry.
    pub placement_group_strategies: Option<&'static [&'static str]>,
    /// The root device types the type's AMIs may be backed by
    /// (`InstanceTypeInfo$SupportedRootDeviceTypes`), where AWS's list for it is its own —
    /// one value of the modelled `RootDeviceType` per entry.
    pub root_device_types: Option<&'static [&'static str]>,
    /// The additional processor features the type publishes
    /// (`ProcessorInfo$SupportedFeatures`), where AWS's list for it is not the one its
    /// processor's generation gives — one value of the modelled
    /// `SupportedAdditionalProcessorFeature` per entry.
    pub processor_features: Option<&'static [&'static str]>,
    /// Its FPGA accelerators.
    pub fpga_devices: Option<PublishedFpgaDevices>,
    /// Its GPU accelerators.
    pub gpu_devices: Option<PublishedGpuDevices>,
    /// Its Inference accelerators.
    pub inference_devices: Option<PublishedInferenceDevices>,
    /// Its Neuron devices, where it carries any.
    pub neuron_devices: Option<PublishedNeuronDevices>,
    /// Its media accelerators, where it carries any.
    pub media_devices: Option<PublishedMediaDevices>,
}

impl PublishedInstanceTypeFacts {
    /// A row that carries no fact yet: every column is the derivation's.
    const fn of(instance_type: &'static str) -> Self {
        Self {
            instance_type,
            current_generation: None,
            burstable_performance_supported: None,
            memory_mib: None,
            default_vcpus: None,
            threads_per_core: None,
            ebs_encryption_supported: None,
            usage_classes: None,
            valid_core_step: None,
            valid_core_minimum: None,
            cores_per_complex: None,
            cores_per_complex_step: None,
            published_valid_cores: None,
            ebs_performance: None,
            maximum_ebs_attachments: None,
            attachment_limit_type: None,
            instance_store_devices: None,
            instance_store_encrypted: None,
            network_performance: None,
            network_bandwidth_gbps: None,
            network_card_performance: None,
            default_network_card_bandwidth_gbps: None,
            bandwidth_weightings: None,
            flexible_ena_queues_supported: None,
            ena_queues_per_interface: None,
            maximum_ena_queue_count: None,
            maximum_ena_queue_count_per_interface: None,
            additional_flexible_network_interfaces: None,
            maximum_network_interfaces: None,
            ipv4_addresses_per_interface: None,
            efa_interfaces: None,
            processor_manufacturer: None,
            sustained_clock_speed_ghz: None,
            dedicated_hosts_supported: None,
            auto_recovery_supported: None,
            ena_support: None,
            ena_srd_supported: None,
            supported_boot_modes: None,
            hibernation_supported: None,
            encryption_in_transit_supported: None,
            reboot_migration_supported: None,
            phc_supported: None,
            traffic_mirroring_supported: None,
            secondary_network_supported: None,
            ipv4_addresses_per_secondary_interface: None,
            nitro_enclaves_supported: None,
            nitro_tpm_supported: None,
            ebs_cards: None,
            default_tcp_established_timeout: None,
            ebs_optimized_support: None,
            placement_group_strategies: None,
            root_device_types: None,
            processor_features: None,
            fpga_devices: None,
            gpu_devices: None,
            inference_devices: None,
            neuron_devices: None,
            media_devices: None,
        }
    }

    /// A family AWS's "Previous generation instances" page lists, so the type is not the
    /// latest generation of its family.
    const fn previous_generation(mut self) -> Self {
        self.current_generation = Some(false);
        self
    }

    /// Whether the type is a burstable performance T instance type, as AWS publishes it for the
    /// type rather than as its family letter reads.
    ///
    /// This answers the REPORTED member (and the burst model that follows from it) alone: which
    /// hypervisor the type runs on, whether it has an EBS-optimized mode and how its sizes are
    /// read off the ladder stay the family letter's own, so a type published as not burstable
    /// is still described by its family's hardware.
    const fn burstable_performance(mut self, supported: bool) -> Self {
        self.burstable_performance_supported = Some(supported);
        self
    }

    /// The memory of the type, in MiB, where the published specification states a figure that
    /// is not a whole number of GiB (3.75 GiB is 3,840 MiB).
    const fn memory_mib(mut self, mib: i64) -> Self {
        self.memory_mib = Some(mib);
        self
    }

    /// The vCPUs the type runs with, where AWS's figure for it is its own rather than the one
    /// its step of the size ladder carries.
    const fn vcpus(mut self, vcpus: i32) -> Self {
        self.default_vcpus = Some(vcpus);
        self
    }

    /// The threads each of the type's cores runs, where AWS's figure for it is its own rather
    /// than the one its architecture gives.
    const fn threads_per_core(mut self, threads: i32) -> Self {
        self.threads_per_core = Some(threads);
        self
    }

    /// Whether Amazon EBS encryption is supported, as the published answer for the type says.
    const fn ebs_encryption(mut self, supported: bool) -> Self {
        self.ebs_encryption_supported = Some(supported);
        self
    }

    /// The usage classes the type is offered in, where AWS's published list for it is its own.
    const fn usage_classes(mut self, classes: &'static [&'static str]) -> Self {
        self.usage_classes = Some(classes);
        self
    }

    /// The step the type's published core counts go up in: `sockets` for a type whose cores
    /// sit on that many processor sockets and are taken one per socket.
    const fn cores_in_steps_of(mut self, sockets: i32) -> Self {
        self.valid_core_step = Some(sockets);
        self
    }

    /// The smallest core count AWS's published list for the type starts at, where that is
    /// above the step the counts go up in.
    const fn cores_from(mut self, minimum: i32) -> Self {
        self.valid_core_minimum = Some(minimum);
        self
    }

    /// Whether Elastic Network Adapter is supported, as the published list of the types
    /// offered enhanced networking with ENA says.
    const fn ena(mut self, support: &'static str) -> Self {
        self.ena_support = Some(support);
        self
    }

    /// Whether ENA Express is supported, as the published list of the types offered it says.
    const fn ena_srd(mut self, supported: bool) -> Self {
        self.ena_srd_supported = Some(supported);
        self
    }

    /// The boot modes the type is offered with, where AWS's list for it is its own.
    const fn boot_modes(mut self, modes: &'static [&'static str]) -> Self {
        self.supported_boot_modes = Some(modes);
        self
    }

    /// The memory of the type, in GiB as the published specification writes it.
    const fn memory_gib(mut self, gib: i64) -> Self {
        self.memory_mib = Some(gib * 1024);
        self
    }

    /// The four EBS figures of the type's row: sustained bandwidth and IOPS, then the
    /// bandwidth and IOPS it can reach.
    const fn ebs(
        self,
        baseline_bandwidth_mbps: i32,
        baseline_iops: i32,
        maximum_bandwidth_mbps: i32,
        maximum_iops: i32,
    ) -> Self {
        self.ebs_in_tenth_mbps(
            baseline_bandwidth_mbps * EBS_TENTHS_PER_MBPS,
            baseline_iops,
            maximum_bandwidth_mbps * EBS_TENTHS_PER_MBPS,
            maximum_iops,
        )
    }

    /// The same four figures for a type whose published bandwidth is NOT a whole number of
    /// Mbps, the two bandwidths given in tenths of an Mbps: a published 1,562.5 Mbps is 15,625
    /// and a published 1,153.6 Mbps is 11,536.
    const fn ebs_in_tenth_mbps(
        mut self,
        baseline_bandwidth_tenth_mbps: i32,
        baseline_iops: i32,
        maximum_bandwidth_tenth_mbps: i32,
        maximum_iops: i32,
    ) -> Self {
        self.ebs_performance = Some(PublishedEbsPerformance {
            baseline_bandwidth_tenth_mbps,
            baseline_iops,
            maximum_bandwidth_tenth_mbps,
            maximum_iops,
            baseline_throughput_m_bps: None,
        });
        self
    }

    /// The published MB/s column of a row whose sustained bandwidth carries a FRACTION of an
    /// Mbps: the integer `baselineBandwidthInMbps` member reports the whole Mbps below that
    /// figure, so the megabytes it publishes are not those of the figure that member reports
    /// and the row carries them as published.
    const fn ebs_baseline_throughput(mut self, megabytes_per_second: f64) -> Self {
        if let Some(performance) = self.ebs_performance {
            self.ebs_performance = Some(PublishedEbsPerformance {
                baseline_bandwidth_tenth_mbps: performance.baseline_bandwidth_tenth_mbps,
                baseline_iops: performance.baseline_iops,
                maximum_bandwidth_tenth_mbps: performance.maximum_bandwidth_tenth_mbps,
                maximum_iops: performance.maximum_iops,
                baseline_throughput_m_bps: Some(megabytes_per_second),
            });
        }
        self
    }

    /// An EBS volume limit of the type's own, rather than one shared with its interfaces and
    /// instance store devices.
    const fn dedicated_ebs_attachments(mut self, limit: i32) -> Self {
        self.maximum_ebs_attachments = Some(limit);
        self.attachment_limit_type = Some(DEDICATED_ATTACHMENT_LIMIT);
        self
    }

    /// An EBS volume limit above the attachments a shared pool leaves, the type's EBS
    /// devices being attached beside that pool rather than out of it — the limit stays the
    /// `shared` kind the type reports.
    const fn ebs_attachments(mut self, limit: i32) -> Self {
        self.maximum_ebs_attachments = Some(limit);
        self
    }

    /// An EBS volume limit shared with the type's interfaces and instance store devices,
    /// where the shared total is the type's own rather than the Nitro pool.
    const fn shared_ebs_attachments(mut self, limit: i32) -> Self {
        self.maximum_ebs_attachments = Some(limit);
        self.attachment_limit_type = Some(SHARED_ATTACHMENT_LIMIT);
        self
    }

    /// The type carries NO local instance store, where the families its name reads as having
    /// one do.
    const fn no_instance_store(mut self) -> Self {
        self.instance_store_devices = Some((0, 0));
        self
    }

    /// The type's local instance store: `devices` devices of `gb_each` GB.
    const fn instance_store(mut self, devices: i32, gb_each: i64) -> Self {
        self.instance_store_devices = Some((devices, gb_each));
        self
    }

    /// Whether that store is encrypted, as the published answer for the type says — a fact of
    /// the store rather than of the device model, which is what lets a type whose devices are
    /// not NVMe still publish an encrypted store.
    const fn instance_store_encryption(mut self, encrypted: bool) -> Self {
        self.instance_store_encrypted = Some(encrypted);
        self
    }

    /// The type's network performance, as the published table writes it.
    const fn network(mut self, performance: &'static str) -> Self {
        self.network_performance = Some(performance);
        self
    }

    /// The network bandwidth the type publishes, in Gbps: the figure it sustains and the
    /// figure it can reach, which are the same where its share of the host is dedicated.
    const fn network_bandwidth(mut self, baseline_gbps: f64, peak_gbps: f64) -> Self {
        self.network_bandwidth_gbps = Some((baseline_gbps, peak_gbps));
        self
    }

    /// The published column of ONE CARD of the type, where it is not the instance's own column:
    /// the ceiling that card's hardware reaches, which every card of the type reports.
    const fn network_card(mut self, performance: &'static str) -> Self {
        self.network_card_performance = Some(performance);
        self
    }

    /// The bandwidth of the type's DEFAULT network card, where that card is an ordinary network
    /// card beside the type's Elastic Fabric Adapter cards rather than one more of them: the rate
    /// it sustains and the one it can reach.
    const fn default_network_card(mut self, baseline_gbps: f64, peak_gbps: f64) -> Self {
        self.default_network_card_bandwidth_gbps = Some((baseline_gbps, peak_gbps));
        self
    }

    /// The type takes its cores ALL at once, so the one count it can be configured with is
    /// its default: a step no core count of the type is a multiple of, which is what
    /// [`super::InstanceTypeRecord::valid_cores`] reports that default alone for.
    const fn cores_all_at_once(mut self) -> Self {
        self.valid_core_step = Some(i32::MAX);
        self
    }

    /// The core counts AWS publishes for the type, where its published list is the type's own
    /// rather than one the step, the floor and the complex describe.
    const fn valid_cores(mut self, counts: &'static [i32]) -> Self {
        self.published_valid_cores = Some(counts);
        self
    }

    /// The `cores` of one compute complex of the type's processor, for a type whose cores are
    /// enabled core by core inside one complex and a whole complex at a time beyond it: the
    /// counts up to a complex's own are each published, and above it the multiples of them
    /// are, which is the step the counts then go up in.
    const fn cores_in_complexes_of(mut self, cores: i32) -> Self {
        self.valid_core_step = Some(cores);
        self.cores_per_complex = Some(cores);
        self
    }

    /// The `cores` of one compute complex of a type whose cores are handed out in PAIRS inside
    /// one complex, from [`PAIRED_COMPLEX_MINIMUM_CORES`], and a whole complex at a time beyond
    /// it: the counts such a width publishes are the even ones of a complex from that floor up,
    /// and then the multiples of the whole complex up to the type's own cores.
    const fn cores_in_paired_complexes_of(mut self, cores: i32) -> Self {
        self.valid_core_step = Some(cores);
        self.cores_per_complex = Some(cores);
        self.cores_per_complex_step = Some(PAIRED_COMPLEX_CORE_STEP);
        self.valid_core_minimum = Some(PAIRED_COMPLEX_MINIMUM_CORES);
        self
    }

    /// The bandwidth weightings the type publishes, as the modelled enum spells them.
    const fn bandwidth_weightings(mut self, weightings: &'static [&'static str]) -> Self {
        self.bandwidth_weightings = Some(weightings);
        self
    }

    /// Whether the type's adapter takes a configurable number of ENA queues, as the published
    /// list of the types offered that says.
    const fn flexible_ena_queues(mut self, supported: bool) -> Self {
        self.flexible_ena_queues_supported = Some(supported);
        self
    }

    /// The ENA queues each of the type's interfaces is given by default, as the published
    /// queue counts of its adapter say.
    const fn ena_queues(mut self, queues: i32) -> Self {
        self.ena_queues_per_interface = Some(queues);
        self
    }

    /// The ceilings those published counts carry: the queues one of the type's network cards
    /// holds, and the most queues one interface of it may be given.
    const fn ena_queue_limits(mut self, per_card: i32, per_interface: i32) -> Self {
        self.maximum_ena_queue_count = Some(per_card);
        self.maximum_ena_queue_count_per_interface = Some(per_interface);
        self
    }

    /// The per-interface ceiling of that adapter ALONE, for a type whose card publishes no queue
    /// total of its own: a bare metal size's guest drives the adapter directly, so the ceiling
    /// one of its interfaces may be given is published while the card's queues, which no
    /// hypervisor is there to redistribute, are not.
    const fn ena_queue_limit_per_interface(mut self, per_interface: i32) -> Self {
        self.maximum_ena_queue_count_per_interface = Some(per_interface);
        self
    }

    /// The interfaces one card of the type takes beyond the ones it publishes, once its ENA
    /// queues are configured.
    const fn additional_flexible_interfaces(mut self, interfaces: i32) -> Self {
        self.additional_flexible_network_interfaces = Some(interfaces);
        self
    }

    /// The most network interfaces the type can have attached, where AWS's figure for it is
    /// its own rather than the one its step of the size ladder publishes.
    const fn interfaces(mut self, interfaces: i32) -> Self {
        self.maximum_network_interfaces = Some(interfaces);
        self
    }

    /// The most private IPv4 addresses each of those interfaces can have, on the same terms.
    const fn ipv4_per_interface(mut self, addresses: i32) -> Self {
        self.ipv4_addresses_per_interface = Some(addresses);
        self
    }

    /// The Elastic Fabric Adapters the type is offered, zero where it is offered none.
    const fn efa(mut self, interfaces: i32) -> Self {
        self.efa_interfaces = Some(interfaces);
        self
    }

    /// The type's processor and that processor's sustained frequency.
    const fn processor(mut self, manufacturer: &'static str, sustained_ghz: f64) -> Self {
        self.processor_manufacturer = Some(manufacturer);
        self.sustained_clock_speed_ghz = Some(sustained_ghz);
        self
    }

    /// Whether the type is offered on a Dedicated Host.
    const fn dedicated_hosts(mut self, supported: bool) -> Self {
        self.dedicated_hosts_supported = Some(supported);
        self
    }

    /// Whether CloudWatch action based recovery is supported.
    const fn auto_recovery(mut self, supported: bool) -> Self {
        self.auto_recovery_supported = Some(supported);
        self
    }

    /// Whether On-Demand hibernation is supported.
    const fn hibernation(mut self, supported: bool) -> Self {
        self.hibernation_supported = Some(supported);
        self
    }

    /// Whether the type encrypts in-transit traffic between instances.
    const fn encryption_in_transit(mut self, supported: bool) -> Self {
        self.encryption_in_transit_supported = Some(supported);
        self
    }

    /// Whether reboot migration is supported, and whether a local PTP hardware clock is.
    const fn host_features(mut self, reboot_migration: bool, phc: bool) -> Self {
        self.reboot_migration_supported = Some(reboot_migration);
        self.phc_supported = Some(phc);
        self
    }

    /// Whether Nitro Enclaves is supported, where the published answer for the type is not
    /// the one its hypervisor and size give.
    const fn nitro_enclaves(mut self, supported: bool) -> Self {
        self.nitro_enclaves_supported = Some(supported);
        self
    }

    /// Whether NitroTPM is supported, as the published list of the instance types offered it
    /// says.
    const fn nitro_tpm(mut self, supported: bool) -> Self {
        self.nitro_tpm_supported = Some(supported);
        self
    }

    /// The idle timeout, in seconds, the type's connection tracking applies to an established
    /// TCP connection by default.
    const fn tcp_established_timeout(mut self, seconds: i32) -> Self {
        self.default_tcp_established_timeout = Some(seconds);
        self
    }

    /// Whether interface attachments from a secondary network are supported, where the
    /// published answer for the type is not the one its hardware generation gives.
    const fn secondary_network(mut self, supported: bool) -> Self {
        self.secondary_network_supported = Some(supported);
        self
    }

    /// The most private IPv4 addresses one interface attached from a secondary network can
    /// have — none at all on a type that takes no such attachment.
    const fn ipv4_per_secondary_interface(mut self, addresses: i32) -> Self {
        self.ipv4_addresses_per_secondary_interface = Some(addresses);
        self
    }

    /// The EBS cards the type's volumes are attached to, where it carries hardware of its own
    /// for them.
    const fn ebs_cards(mut self, cards: i32) -> Self {
        self.ebs_cards = Some(cards);
        self
    }

    /// Whether Traffic Mirroring is supported, where the published answer for the type is not
    /// the one its hypervisor gives.
    const fn traffic_mirroring(mut self, supported: bool) -> Self {
        self.traffic_mirroring_supported = Some(supported);
        self
    }

    /// Whether the type has an EBS-optimized mode at all, as the published "EBS optimized"
    /// column of its row says.
    const fn ebs_optimized(mut self, support: &'static str) -> Self {
        self.ebs_optimized_support = Some(support);
        self
    }

    /// The placement group strategies the type is offered, where AWS's published list for it
    /// is its own.
    const fn placement_strategies(mut self, strategies: &'static [&'static str]) -> Self {
        self.placement_group_strategies = Some(strategies);
        self
    }

    /// The root device types the type's AMIs may be backed by, where AWS's published list for
    /// it is its own.
    const fn root_devices(mut self, types: &'static [&'static str]) -> Self {
        self.root_device_types = Some(types);
        self
    }

    /// The additional processor features the type publishes, where AWS's list for it is not the
    /// one its processor's generation gives.
    const fn processor_features(mut self, features: &'static [&'static str]) -> Self {
        self.processor_features = Some(features);
        self
    }

    /// The type's GPU accelerators: `count` whole devices of `memory_mib_each` MiB, offered for
    /// the `workloads` the published inventory names.
    const fn gpus(
        mut self,
        count: i32,
        name: &'static str,
        manufacturer: &'static str,
        memory_mib_each: i32,
        workloads: &'static [&'static str],
    ) -> Self {
        self.gpu_devices = Some(PublishedGpuDevices {
            count,
            logical_count: count,
            name,
            manufacturer,
            memory_mib_each,
            partition_size: WHOLE_GPU_PARTITION,
            workloads,
        });
        self
    }

    /// The type's GPU accelerator where it holds a FRACTION of one device rather than whole
    /// devices: `partition_size` of a device named `name`, the fraction carrying
    /// `partition_memory_mib` of that device's memory, offered for the `workloads` the
    /// published inventory names.
    ///
    /// A fraction of a device is no WHOLE device, so the count of whole ones is
    /// [`NO_WHOLE_GPU`] while the instance is presented [`ONE_PARTITIONED_GPU`] logical device
    /// of that fraction — and the memory the device member reports is the fraction's own share
    /// of the device's, which is the whole accelerator memory such an instance holds.
    const fn fractional_gpu(
        mut self,
        partition_size: f64,
        name: &'static str,
        manufacturer: &'static str,
        partition_memory_mib: i32,
        workloads: &'static [&'static str],
    ) -> Self {
        self.gpu_devices = Some(PublishedGpuDevices {
            count: NO_WHOLE_GPU,
            logical_count: ONE_PARTITIONED_GPU,
            name,
            manufacturer,
            memory_mib_each: partition_memory_mib,
            partition_size,
            workloads,
        });
        self
    }

    /// The type's FPGA accelerators.
    const fn fpgas(
        mut self,
        count: i32,
        name: &'static str,
        manufacturer: &'static str,
        memory_mib_each: i32,
    ) -> Self {
        self.fpga_devices = Some(PublishedFpgaDevices {
            count,
            name,
            manufacturer,
            memory_mib_each,
        });
        self
    }

    /// The type's Inference accelerators.
    const fn inference(
        mut self,
        count: i32,
        name: &'static str,
        manufacturer: &'static str,
        memory_mib_each: i32,
    ) -> Self {
        self.inference_devices = Some(PublishedInferenceDevices {
            count,
            name,
            manufacturer,
            memory_mib_each,
        });
        self
    }

    /// The type's Neuron devices: `count` devices named `name`, each carrying `cores_each`
    /// NeuronCores of version `core_version` and `memory_mib_each` MiB of memory.
    const fn neurons(
        mut self,
        count: i32,
        name: &'static str,
        cores_each: i32,
        core_version: i32,
        memory_mib_each: i32,
    ) -> Self {
        self.neuron_devices = Some(PublishedNeuronDevices {
            count,
            name,
            cores_each,
            core_version,
            memory_mib_each,
        });
        self
    }

    /// The type's media accelerators: `count` devices named `name`, each with `memory_mib_each`
    /// MiB of memory of its own.
    const fn media(
        mut self,
        count: i32,
        name: &'static str,
        manufacturer: &'static str,
        memory_mib_each: i32,
    ) -> Self {
        self.media_devices = Some(PublishedMediaDevices {
            count,
            name,
            manufacturer,
            memory_mib_each,
        });
        self
    }

    /// The network performance this row publishes, as the published table writes that column,
    /// or `None` where the row publishes no network figure at all.
    ///
    /// A row that carries the TEXT of the column reports that; a row that carries the Gbps
    /// figure instead ([`PublishedInstanceTypeFacts::network_bandwidth_gbps`]) reports the
    /// text OF that figure, so the one published fact answers this member and the type's
    /// network cards alike rather than being written twice and able to disagree.
    pub fn published_network_performance(&self) -> Option<String> {
        if let Some(performance) = self.network_performance {
            return Some(performance.to_string());
        }
        let (baseline_gbps, peak_gbps) = self.network_bandwidth_gbps?;
        Some(network_performance(
            centi_gbps(baseline_gbps),
            centi_gbps(peak_gbps),
        ))
    }
}

/// The `AttachmentLimitType` of a type whose EBS volumes have a limit of their own.
const DEDICATED_ATTACHMENT_LIMIT: &str = "dedicated";

/// The `AttachmentLimitType` of a type whose EBS volumes share their limit with its network
/// interfaces and its instance store devices.
const SHARED_ATTACHMENT_LIMIT: &str = "shared";

/// The `EnaSupport` of a type that predates the Elastic Network Adapter.
const ENA_UNSUPPORTED: &str = "unsupported";

/// The `GpuDeviceInfo$GpuPartitionSize` of an instance that holds WHOLE GPUs: each one is a
/// full device, which is the whole of the fraction that member reports.
const WHOLE_GPU_PARTITION: f64 = 1.0;

/// The `GpuDeviceInfo$Count` of an instance that holds a FRACTION of a device: it holds no
/// whole one, which is a count, not an absence.
const NO_WHOLE_GPU: i32 = 0;

/// And the `$LogicalGpuCount` of such an instance: the one partitioned device it is presented.
const ONE_PARTITIONED_GPU: i32 = 1;

/// The `GpuDeviceInfo$Workloads` entry of an accelerator published for the GRAPHICS workload
/// alone, which is what a fractional graphics part's published inventory names: a share of a
/// device drives displays rather than the training and inference a whole one is given.
const GRAPHICS_WORKLOAD: &[&str] = &["graphics"];

/// The `GpuDeviceInfo$Workloads` entry of an accelerator built for machine learning, which is
/// what the published inventory of the accelerated families names.
const ML_AI_WORKLOAD: &[&str] = &["ml-ai"];

/// The `GpuDeviceInfo$Workloads` of an accelerator published for BOTH the graphics and the
/// machine learning workload, which is what a graphics family's published inventory names where
/// its device is a graphics part that also runs inference. A published list of the device as the
/// instance type carries it rather than of the silicon, so two families holding the same device
/// need not name the same workloads.
const GRAPHICS_AND_ML_AI_WORKLOADS: &[&str] = &["graphics", "ml-ai"];

/// The same two workloads in the order the sixth generation graphics family's own inventory
/// names them: the device is published as a machine learning part that also drives graphics,
/// which is the order that family's list is written in.
const ML_AI_AND_GRAPHICS_WORKLOADS: &[&str] = &["ml-ai", "graphics"];

/// The established-TCP idle timeout, in seconds, the newest instance types' connection
/// tracking applies by default: a figure of the type's own hardware, well below the one the
/// earlier types report ([`CONNECTION_TRACKING_TIMEOUTS`]).
const SHORT_TCP_ESTABLISHED_TIMEOUT: i32 = 350;

/// The `BandwidthWeightingType` values a type whose network and EBS bandwidth can be weighted
/// towards one or the other publishes: the default split, and one weighting for each side the
/// extra bandwidth can be given to.
const CONFIGURABLE_BANDWIDTH_WEIGHTINGS: &[&str] = &["default", "ebs-1", "vpc-1"];

/// The `PlacementGroupStrategy` values a type offered EVERY placement group strategy
/// publishes, in the order AWS lists them.
const EVERY_PLACEMENT_STRATEGY: &[&str] = &["cluster", "partition", "spread"];

/// The `PlacementGroupStrategy` values a type that is NOT offered a cluster placement group
/// publishes: a cluster group packs its members onto one rack of hardware, which a type whose
/// share of a host is not a fixed allocation is not offered, while a partition and a spread
/// group place any instance.
const PARTITION_AND_SPREAD_STRATEGIES: &[&str] = &["partition", "spread"];

/// The `UsageClassType` values a type offered on NO Spot capacity publishes: On-Demand alone.
const ON_DEMAND_USAGE_CLASS: &[&str] = &["on-demand"];

/// The `RootDeviceType` values a type whose AMIs may be backed by either an EBS volume or its
/// local instance store publishes.
const EBS_AND_INSTANCE_STORE_ROOT_DEVICES: &[&str] = &["ebs", "instance-store"];

/// The `SupportedAdditionalProcessorFeature` value of a processor that runs a hypervisor inside
/// the guest, which is what a type offered nested virtualization publishes.
const NESTED_VIRTUALIZATION: &[&str] = &["nested-virtualization"];

/// The processor features a VIRTUALIZED size of a seventh generation Intel family publishes:
/// the hypervisor its processor runs inside the guest, and the compatibility of that guest with
/// the bare metal size of the same host, which a size holding the host with no hypervisor under
/// it does not publish.
const NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY: &[&str] =
    &["nested-virtualization", "metal-compatibility"];

/// The bandwidth, in Gbps, a size of a seventh generation Intel compute optimized family below
/// its host's dedicated share can REACH: the one ceiling the `Up to` of such a size's published
/// column names, whatever share of the host it sustains under it.
const SEVENTH_GENERATION_INTEL_BURST_GBPS: f64 = 12.5;

/// The ENA queues each interface of a seventh generation Intel size is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queues that generation's network
/// adapter hands an interface, which every size built on it publishes whatever its vCPUs — the
/// per-vCPU share the generations before it publish stops at eight, and this adapter hands out
/// twice that.
const SEVENTH_GENERATION_INTEL_ENA_QUEUES: i32 = 16;

/// The ENA queues each interface of a `flex` size is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): HALF the count the family's full-share
/// sibling of the same size is given — the way every other figure a `flex` size is guaranteed
/// is half that sibling's — so the sizes whose sibling reaches the per-vCPU ceiling of eight
/// publish four, and the two narrowest sizes half of their own vCPUs.
const FLEX_ENA_QUEUES_PER_INTERFACE: i32 = 4;

/// The queues the narrowest `flex` size is given on those terms: half the two its full-share
/// sibling publishes.
const FLEX_NARROWEST_ENA_QUEUES_PER_INTERFACE: i32 = 1;

/// And half the four the size above it publishes.
const FLEX_SECOND_ENA_QUEUES_PER_INTERFACE: i32 = 2;

/// The `BootModeType` value of a type offered the legacy BIOS boot mode alone, which is what a
/// bare metal size of an x86 family publishes.
const LEGACY_BIOS_BOOT_MODE: &[&str] = &["legacy-bios"];

/// The network bandwidth, in Gbps, of a WHOLE host of the newest AWS Graviton hardware
/// generation: the figure the "Network performance" column publishes for the size that holds
/// one, which is both the bandwidth that size sustains and the bandwidth it reaches, there
/// being no wider share of the host to burst into.
const NEWEST_GENERATION_GRAVITON_HOST_GBPS: f64 = 100.0;

/// The sustained all-core frequency, in GHz, of the AWS Graviton processor the newest
/// generation's families are built on: the figure the EC2 User Guide's "Instance types" chapter
/// publishes for the families built on it, which every size of them reports.
const NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ: f64 = 3.3;

/// The ENA queues each interface of a newest-generation AWS Graviton instance that holds a
/// WHOLE host is given by default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the
/// published count of the adapter that host's network card carries.
const NEWEST_GENERATION_GRAVITON_ENA_QUEUES: i32 = 32;

/// The ENA queues each interface of a bare metal size of a newer AWS Graviton host is given by
/// default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): such an instance runs with no
/// hypervisor between it and the host's network card, so its interfaces are given the queues
/// that card's adapter holds rather than the per-vCPU share a virtualized size of the same
/// hardware is given — the count AWS publishes for a bare metal size whatever width of its host
/// that size holds.
const GRAVITON4_FULL_ENA_QUEUES: i32 = 32;

/// The ENA queues each interface of a size on the 200 Gigabit AWS Graviton3E network optimized
/// host is given by default once its vCPUs pass that count: the queues that host's adapter
/// holds, far above the ceiling an ordinary adapter of the generation hands an interface — the
/// count every size of the family from the `8xlarge` up publishes, and the bare metal size,
/// whose guest drives that adapter directly, with them.
const NETWORK_OPTIMIZED_GRAVITON_ENA_QUEUES: i32 = 32;

/// The ENA queues each interface of a size that holds at least 128 vCPUs of a seventh or eighth
/// generation host is given by default: twice the ceiling the per-vCPU default stops at, which
/// is the count AWS publishes for the widest virtualized sizes of such a host and for its bare
/// metal size of the same width.
const WIDEST_VIRTUALIZED_ENA_QUEUES: i32 = 16;

/// The network interfaces a size that holds a whole host of the newest hardware generation can
/// have attached, and the private IPv4 addresses each of them takes: the figures the published
/// "IP addresses per network interface per instance type" table carries for a whole host of it,
/// well above the ones an earlier generation's whole-host sizes publish.
///
/// The widest VIRTUALIZED size of a host and the bare metal size of the same host are the same
/// hardware — one host, one network card — so the two publish these figures alike, exactly as
/// they publish one bandwidth figure.
const WHOLE_HOST_NETWORK_INTERFACES: i32 = 24;

/// The private IPv4 addresses one interface of that size takes.
const WHOLE_HOST_IPV4_PER_INTERFACE: i32 = 64;

/// The ENA queues ONE network card of such a size holds
/// (`NetworkCardInfo$MaximumEnaQueueCount`): the queue count its published interfaces are given
/// together — [`WHOLE_HOST_NETWORK_INTERFACES`] of them at
/// [`NEWEST_GENERATION_GRAVITON_ENA_QUEUES`] queues each.
const WHOLE_HOST_ENA_QUEUES_PER_CARD: i32 = 768;

/// The most ENA queues ONE interface of that card may be given
/// (`NetworkCardInfo$MaximumEnaQueueCountPerInterface`): four times the count an interface is
/// given by default, which an interface reaches on queues the card's others give up.
///
/// The ceiling of the ADAPTER rather than of one size, so it is where the per-size ladder the
/// module above derives ([`super::derived_ena_queue_limit_per_interface`]) stops climbing.
pub(super) const WHOLE_HOST_ENA_QUEUES_PER_INTERFACE: i32 = 128;

/// The interfaces a card takes BEYOND the ones its instance type publishes once its ENA queues
/// are configured (`NetworkCardInfo$AdditionalFlexibleNetworkInterfaces`, "in addition to the
/// base number specified by `maximumNetworkInterfaces`"): none, where the queues the card holds
/// are exactly the ones its published interfaces are given by default.
const NO_ADDITIONAL_FLEXIBLE_INTERFACES: i32 = 0;

/// The ENA queues each interface of a WIDE size on the eighth generation Intel host is given by
/// default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the step of that adapter's
/// published ladder above the eight an interface of a narrower size is handed, which every
/// family on the host — with the `b` capability letter and without it — publishes from the width
/// its own row names up.
pub(super) const XEON6_WIDE_ENA_QUEUES: i32 = 16;

/// And the count an interface of a size that holds HALF that host or more is given: the queues
/// of the whole adapter, there being no other instance on the host to hand them to.
pub(super) const XEON6_WHOLE_HOST_ENA_QUEUES: i32 = 32;

/// The ENA queues ONE network card of a size that holds a WHOLE host of this hardware generation
/// holds (`NetworkCardInfo$MaximumEnaQueueCount`): four queues for each of the host's vCPUs,
/// which is the count this adapter's published ladder carries at every width of it.
pub(super) const XEON6_WHOLE_HOST_ENA_QUEUES_PER_CARD: i32 = 1_536;

/// The processor sockets a whole host of this hardware generation carries, which is also the
/// network cards a size that holds all of it is given where its family publishes one per socket.
pub(super) const XEON6_HOST_SOCKETS: i32 = 2;

/// The queues ONE of those cards holds, for a family whose cards are one per socket of the SAME
/// adapter (`NetworkCardInfo$MaximumEnaQueueCount` being a fact of a card rather than of the
/// instance): the queues of the adapter that card is, which is the figure the single-card size
/// holding HALF the host publishes for its own card — a second card does not double what either
/// one holds. A family whose cards carry an adapter of their own publishes that adapter's own
/// count instead.
pub(super) const XEON6_PER_SOCKET_ENA_QUEUES_PER_CARD: i32 =
    XEON6_WHOLE_HOST_ENA_QUEUES_PER_CARD / XEON6_HOST_SOCKETS;

/// The ENA queues each interface of a VIRTUALIZED size on the network optimized Ice Lake host
/// is given by default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queue count the
/// adapter that host's network cards carry hands an interface, which a size narrower than that
/// count publishes its own vCPUs instead of.
const NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES: i32 = 16;

/// And the count a size that holds the WHOLE host publishes: with no other instance on the host
/// to hand queues to, the adapter gives an interface its full count by default.
const NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES: i32 = 32;

/// The most ENA queues ONE interface of that adapter may be given
/// (`NetworkCardInfo$MaximumEnaQueueCountPerInterface`): the published ceiling, which the sizes
/// from the `8xlarge` up reach and the narrower ones, an interface being given one queue per
/// vCPU of its instance at most, publish their own vCPUs as.
const NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// The published "Network performance" column of ONE network card of a size that holds a whole
/// network optimized Ice Lake host: that host carries its 200 Gigabit across TWO cards, neither
/// of which reaches the instance's whole figure on its own, so each card's column names the
/// ceiling its own hardware reaches while the instance's names the 200 it is given.
const NETWORK_OPTIMIZED_ICE_LAKE_CARD_PERFORMANCE: &str = "Up to 170 Gigabit";

/// The sustained all-core frequency, in GHz, of the AWS Graviton2 processor the sixth
/// generation Graviton families are built on — shared by the burstable and the general purpose
/// families built on it, which is why it is here rather than in one of their tables.
const GRAVITON2_SUSTAINED_GHZ: f64 = 2.5;

/// The ENA queues each interface of an instance on the AWS Graviton2 compute optimized host is
/// given by default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queue count of
/// the adapter that host's network card carries, which every size built on it publishes
/// whatever its vCPUs — a count the per-vCPU default only reaches from the `2xlarge` up.
const GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// The bandwidth, in Gbps, a size of that family below its host's dedicated share can REACH:
/// the one ceiling the `Up to` of every such size's published column names, whatever share of
/// the host it sustains under it.
const GRAVITON2_COMPUTE_BURST_GBPS: f64 = 10.0;

/// The bandwidth, in Gbps, the narrowest size of the AWS Graviton2 compute optimized host
/// SUSTAINS under that ceiling: the "Baseline bandwidth" column of its own row in the published
/// network specifications of the families carved out of that host.
///
/// The five constants that follow are that column, one per size that bursts above its baseline,
/// and they are figures of the published ROW rather than of the size's vCPUs: a four-vCPU size
/// of this 64-vCPU host publishes 1.25, not the 1.5625 its share of the host's 25 Gigabit would
/// give, and the one-vCPU size publishes more than its share. Every family on the host — the
/// plain compute optimized one and the one with local NVMe devices — publishes the same column,
/// so the two read these figures rather than writing them twice.
const GRAVITON2_COMPUTE_MEDIUM_BASELINE_GBPS: f64 = 0.5;

/// The same column for the `large` size of that host.
const GRAVITON2_COMPUTE_LARGE_BASELINE_GBPS: f64 = 0.75;

/// The same column for the `xlarge` size of that host.
const GRAVITON2_COMPUTE_XLARGE_BASELINE_GBPS: f64 = 1.25;

/// The same column for the `2xlarge` size of that host.
const GRAVITON2_COMPUTE_2XLARGE_BASELINE_GBPS: f64 = 2.5;

/// The same column for the `4xlarge` size of that host, the widest size that still bursts above
/// what it sustains.
const GRAVITON2_COMPUTE_4XLARGE_BASELINE_GBPS: f64 = 5.0;

/// The bandwidth, in Gbps, the NARROW sizes of the AWS Graviton3 families can REACH: the one
/// ceiling the `Up to` of the three smallest sizes' published column names, whatever share of
/// the host each of them sustains under it. A figure of the GENERATION's host rather than of
/// one family: the compute and the general purpose families built on it publish it alike.
const GRAVITON3_NARROW_BURST_GBPS: f64 = 12.5;

/// And the higher ceiling the two sizes above them name, on the same terms: a published
/// ceiling is a figure of the size's own row rather than one the family shares.
const GRAVITON3_WIDE_BURST_GBPS: f64 = 15.0;

/// The MB/s column published for the `xlarge` size of the AWS Graviton3 compute optimized
/// family, which the `d` family on the same host publishes at that width too.
///
/// The sustained bandwidth of this one width carries a fraction FINER than a tenth of an Mbps, so
/// the integer `baselineBandwidthInMbps` member reports the whole 1,250 Mbps below it and the two
/// readings of the figure do not divide into each other: the megabytes are carried as PUBLISHED
/// rather than computed back from the integer member, which is a different number.
const GRAVITON3_XLARGE_BASELINE_MEGABYTES_PER_SECOND: f64 = 156.250_399_999_999_98;

/// The bandwidth, in Gbps, the NARROW sizes of an AWS Graviton4 compute optimized family can
/// REACH, on the same terms as [`GRAVITON3_NARROW_BURST_GBPS`]: the ceiling the `Up to`
/// of the three smallest sizes' published column names.
const GRAVITON4_COMPUTE_NARROW_BURST_GBPS: f64 = 12.5;

/// And the higher ceiling the two sizes above them name, on the same terms.
const GRAVITON4_COMPUTE_WIDE_BURST_GBPS: f64 = 15.0;

/// The step the published core counts of a size whose cores sit on TWO processor sockets go up
/// in (`VCpuInfo$ValidCores`): such a size takes its cores one per socket, so its published
/// counts are the multiples of the sockets rather than every count up to its default.
const TWO_SOCKET_CORE_STEP: i32 = 2;

/// And the smallest count such a size publishes: its published list starts at two cores per
/// socket rather than at one.
const TWO_SOCKET_MINIMUM_CORES: i32 = 4;

/// The step the published core counts INSIDE one compute complex go up in, for a width whose
/// cores are handed out in pairs inside one (`VCpuInfo$ValidCores`): the counts of such a
/// complex are the even ones rather than every count of it
/// ([`PublishedInstanceTypeFacts::cores_in_paired_complexes_of`]).
const PAIRED_COMPLEX_CORE_STEP: i32 = 2;

/// And the smallest count such a width publishes, inside a complex as well as above it: its
/// published list starts at two pairs rather than at one.
const PAIRED_COMPLEX_MINIMUM_CORES: i32 = 4;

/// The sustained all-core frequency, in GHz, of the Intel Xeon 6 processor the eighth
/// generation Intel families are built on — shared by the burstable and the compute families
/// built on it, which is why it is here rather than in one of their tables.
const XEON6_SUSTAINED_GHZ: f64 = 3.9;

/// The network bandwidth, in Gbps, of the whole host the fifth generation network optimized
/// compute family is built on: the figure its two full-size rows publish as both the bandwidth
/// they sustain and the bandwidth they reach.
const C5N_HOST_GBPS: f64 = 100.0;

/// The bandwidth, in Gbps, the sizes of that family below a dedicated share burst to: the
/// ceiling their published "Network performance" column reads as `Up to`, which every one of
/// them reaches whatever the share it sustains.
const C5N_BURST_GBPS: f64 = 25.0;

/// The ENA queues each interface of a NARROW size of that family is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queue count of the adapter the
/// family's network card carries, eight being the fewest queues any size of it publishes — the
/// three narrowest sizes publish that count whatever their vCPUs.
const C5N_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// And the adapter's FULL count, published by every size from the `4xlarge` up — the sizes that
/// hold a dedicated share of the host, and the bare metal size whose guest drives that adapter
/// directly, included.
const C5N_FULL_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// The cores one compute complex of the 2nd generation AMD EPYC (7R32) carries: the processor
/// enables the cores of ONE complex individually and whole complexes beyond it, so the core
/// counts published for a size built on it are every count up to four and then the multiples of
/// four up to its own ([`PublishedInstanceTypeFacts::cores_in_complexes_of`]).
const EPYC_ROME_CORES_PER_COMPLEX: i32 = 4;

/// The ENA queues each interface of a 2nd generation AMD EPYC (7R32) instance is given by
/// default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queue count of the adapter
/// that host's network card carries, which every size of the families built on it publishes
/// whatever its own vCPUs are.
const EPYC_ROME_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// The network bandwidth, in Gbps, a size of those families below the host's dedicated share can
/// REACH: the one ceiling the `Up to` of such a size's published column names, whatever share of
/// the host it sustains under it.
const EPYC_ROME_BURST_GBPS: f64 = 10.0;

/// The network bandwidth, in Gbps, each of those sizes SUSTAINS under that ceiling: the share of
/// the host its vCPUs carry, which the published column's `Up to` does not name — a `large`
/// carries three quarters of a Gigabit and each step of the ladder doubles it.
const EPYC_ROME_LARGE_BASELINE_GBPS: f64 = 0.75;

/// The same figure for the `xlarge` step.
const EPYC_ROME_XLARGE_BASELINE_GBPS: f64 = 1.25;

/// The same figure for the `2xlarge` step.
const EPYC_ROME_2XLARGE_BASELINE_GBPS: f64 = 2.5;

/// The same figure for the `4xlarge` step, the widest size still below the host's dedicated
/// share.
const EPYC_ROME_4XLARGE_BASELINE_GBPS: f64 = 5.0;

/// "The network performance" every size of the T3 family publishes: the sizes share one host's
/// adapter, so the column reads the same at every step of the ladder.
const T3_NETWORK_PERFORMANCE: &str = "Up to 5 Gigabit";

/// The Gigabit that adapter carries, which is the figure every size of the family can reach:
/// the one ceiling behind the `Up to` of the column above.
const T3_ADAPTER_PEAK_GBPS: f64 = 5.0;

/// The step the published core counts of a T3 size go up in (`VCpuInfo$ValidCores`): the cores of
/// its host are enabled a PAIR at a time, so a size publishes the even counts up to its own and a
/// size holding a single core publishes that one count alone.
const T3_CORE_PAIR_STEP: i32 = 2;

/// The Gigabit ONE network card of the Blackwell accelerated hardware carries, which is the rate
/// that card publishes and the share of the instance's own column it holds: the instance's figure
/// is this rate times the cards it carries.
const BLACKWELL_CARD_GBPS: f64 = 400.0;

/// The Gigabit ONE card of the FIRST Blackwell type carries instead: a card's rate is published
/// per instance type, so the type whose eight cards carry this reports it rather than the rate of
/// the generation's wider sibling.
const B200_CARD_GBPS: f64 = 200.0;

/// And the column ONE of those eight cards publishes for itself, which names what that CARD
/// carries rather than restating the instance's own.
const B200_CARD_PERFORMANCE: &str = "200 Gigabit";

/// The most network interfaces that type can have attached: four on each of its eight cards,
/// which is the figure the instance publishes and the cards spread between them.
const B200_MAXIMUM_NETWORK_INTERFACES: i32 = 32;

/// "The network performance of the network card" (`NetworkCardInfo$NetworkPerformance`) of one of
/// those cards: the rate above as the published column writes it, which names what the CARD
/// reaches rather than restating the instance's total.
const BLACKWELL_CARD_PERFORMANCE: &str = "400 Gigabit";

/// The rate the DEFAULT card of that hardware sustains: the card that carries the instance's
/// ordinary interface traffic beside the cards holding its Elastic Fabric Adapters publishes a
/// figure of its own, below the ceiling its hardware reaches.
const BLACKWELL_DEFAULT_CARD_GBPS: f64 = 350.0;

/// The ENA queues each interface of a Blackwell accelerated instance is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the full queue count of the adapter one
/// of its network cards carries, which is what a guest holding whole cards is handed.
const BLACKWELL_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// The Gigabit the network adapter of a pre-Nitro Xen host carries, which is the figure the
/// sizes carved out of one that are not held to a narrower published ceiling can reach
/// (`NetworkCardInfo$PeakBandwidthInGbps`).
///
/// The sustained figure beside it (`$BaselineBandwidthInGbps`) is the type's OWN published
/// one, held to [`XEN_SUSTAINED_CEILING_GBPS`] on the widest sizes, which is as much of the
/// adapter as one instance of such a host sustains. That is why the published words of the
/// "Network performance" column (`Moderate`, `High`, `10 Gigabit`) and both figures are stated
/// per row: no reading of the size multiplier yields any of them.
const XEN_ADAPTER_PEAK_GBPS: f64 = 10.0;

/// The most of that adapter one instance sustains, whatever its size: the figure the widest
/// sizes of these families publish, which their ladders stop at.
const XEN_SUSTAINED_CEILING_GBPS: f64 = 5.0;

/// The NARROWEST ceiling a published row of one of those families names
/// (`NetworkCardInfo$PeakBandwidthInGbps`): the Gigabit the network device of a size that holds
/// a small share of its Xen host reaches, well under the adapter's own figure.
const XEN_NARROW_PEAK_GBPS: f64 = 1.2;

/// And the ceiling the step above it names, on the same terms: a published ceiling is a figure
/// of the size's own row rather than one its family shares, which is why these rows carry three
/// of them.
const XEN_MID_PEAK_GBPS: f64 = 2.8;

/// The ENA queues one interface of the previous generation memory optimized family is given by
/// default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): a figure of the network device
/// its Xen host carries, which every size of its ladder publishes whatever its own vCPUs are.
const R3_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// The ENA queues one interface of a High Memory instance is given by default: the queue count
/// of the network device its eight-socket server carries, far above the per-vCPU default an
/// ordinary adapter hands an interface.
const HIGH_MEMORY_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// The step the published core counts of a size whose cores sit on EIGHT processor sockets go up
/// in (`VCpuInfo$ValidCores`): such a size takes its cores one per socket, so its published
/// counts are the multiples of the sockets rather than every count up to its default.
const EIGHT_SOCKET_CORE_STEP: i32 = 8;

/// And the smallest count such a size publishes: its published list starts at two cores per
/// socket rather than at one, the way [`TWO_SOCKET_MINIMUM_CORES`] does on two sockets.
const EIGHT_SOCKET_MINIMUM_CORES: i32 = 16;

/// Every published row the catalog holds, whichever table it sits in.
///
/// The rows of the families above, then the rows each child module holds for the families it
/// groups — the AMD EPYC families, the accelerated ones, the network optimized ones, the
/// previous generation ones, the burstable families on Nitro and the one on pre-Nitro
/// hardware, the dense HDD storage ones, the eighth generation Intel compute optimized ones,
/// the fifth generation Intel general purpose one and the memory optimized family sharing its
/// host, the fifth generation network optimized ones, those of them that carry local NVMe
/// devices, the general purpose families with local
/// NVMe devices, the families whose accelerators are Neuron devices, the compute optimized
/// families on the newest AWS Graviton hardware, the storage optimized Graviton ones, the
/// fourth generation families on the Xen hypervisor and the memory optimized ones with local
/// NVMe devices, the seventh generation graphics family, the block storage optimized memory
/// one on the newest AWS Graviton hardware, the compute optimized family with local NVMe
/// devices on that same hardware, the two sixth generation Intel compute optimized ones, the
/// two storage optimized families on the Xen
/// hypervisor, the two Intel storage optimized ones, the two high-memory families on the
/// Xen hypervisor, the sixth generation AWS Graviton general purpose one, the first generation
/// AWS Graviton general purpose one and the EC2 Mac hosts, and the sixth generation AWS
/// Graviton compute optimized ones — the variant with local NVMe devices and the network
/// optimized variant — the Intel storage optimized family whose local store is the extended
/// one its `e` names, and the storage optimized family on the newest AWS Graviton hardware, the
/// eighth generation AWS Graviton family built for the network, the eighth generation Intel
/// compute optimized family with no local store, the storage optimized family whose local store
/// is the dense NVMe one of its `n`, the sixth generation AWS Graviton memory optimized family
/// and the general purpose one with local NVMe devices on that same Graviton2 host,
/// the seventh generation AWS Graviton memory optimized family
/// with no local store and the memory optimized family with local NVMe devices on the newest AWS
/// Graviton hardware, the block storage optimized COMPUTE family on that same Graviton hardware
/// and the high frequency memory optimized family on 2nd generation Intel Xeon Scalable
/// hardware, and the FPGA accelerated family, the eighth generation AWS Graviton general purpose
/// families that carry hardware of their own — the one with local NVMe devices and the network
/// optimized one — and the eighth generation Intel memory optimized families with local NVMe
/// devices, the block storage optimized one and the network optimized one, and the AWS Graviton
/// storage optimized family whose local store is the EXTENDED one its `e` names, and the
/// media accelerated family whose accelerators transcode video, and the memory optimized family
/// built for the network on the same Ice Lake host as its general purpose sibling, and the fifth
/// generation Intel memory optimized family whose volumes are carried on EBS hardware of its own,
/// and the eighth generation AMD general purpose family built for frequency and for the network,
/// and the seventh generation AWS Graviton general purpose family with no local store, and the
/// block storage optimized general purpose family on the AWS Graviton4 host its compute optimized
/// sibling is carved out of, and the memory optimized family on the newest AWS Graviton hardware
/// with no local store, and the eighth generation Intel general purpose family with local NVMe
/// devices, and the general purpose family on that newest AWS Graviton hardware with no local
/// store, and the general purpose family with local NVMe devices on that same hardware, and the
/// sixth generation Intel memory optimized family with local NVMe devices, and the sixth
/// generation Intel memory optimized family with no local store, whose rows carry the adapter of
/// the host those two share, and the seventh generation Intel GENERAL PURPOSE family offered with
/// a flexible share of the host its full-share sibling is carved out of, and the eighth generation
/// MEMORY-RICH families — the AWS Graviton4 one and the Intel Xeon 6 one — and the high frequency
/// family with local NVMe devices, and the eighth generation
/// AWS Graviton MEMORY optimized family with local NVMe devices, and the storage optimized
/// families on the newest AWS Graviton hardware — the one whose local store is the EXTENDED one
/// its `e` names and the one without that letter.
/// A row is reached by its instance
/// type alone, so which table it is written in is nothing but where the figures of one group
/// of families are kept together.
fn published_rows() -> impl Iterator<Item = &'static PublishedInstanceTypeFacts> {
    PUBLISHED_ROW_TABLES.iter().copied().flatten()
}

/// The tables themselves, one entry per group of families.
///
/// Held as a table OF tables rather than as a chain of iterators: the rows of every group are read
/// the same way, so one slice per group says that once — and the whole catalog is then walked by
/// one flattening iterator rather than by a type nested as deeply as the groups are many.
static PUBLISHED_ROW_TABLES: &[&[PublishedInstanceTypeFacts]] = &[
    PUBLISHED_INSTANCE_TYPE_FACTS,
    amd_epyc_rows::AMD_EPYC_INSTANCE_TYPE_FACTS,
    burstable_rows::BURSTABLE_INSTANCE_TYPE_FACTS,
    gpu_rows::GPU_INSTANCE_TYPE_FACTS,
    intel_nvme_compute_rows::INTEL_NVME_COMPUTE_INSTANCE_TYPE_FACTS,
    network_optimized_rows::NETWORK_OPTIMIZED_INSTANCE_TYPE_FACTS,
    neuron_accelerated_rows::NEURON_ACCELERATED_INSTANCE_TYPE_FACTS,
    newest_generation_graviton_rows::NEWEST_GENERATION_GRAVITON_INSTANCE_TYPE_FACTS,
    newest_generation_graviton_storage_compute_rows::NEWEST_GENERATION_GRAVITON_STORAGE_COMPUTE_INSTANCE_TYPE_FACTS,
    sixth_generation_intel_compute_rows::SIXTH_GENERATION_INTEL_COMPUTE_INSTANCE_TYPE_FACTS,
    previous_generation_rows::PREVIOUS_GENERATION_INSTANCE_TYPE_FACTS,
    burstable_xen_rows::BURSTABLE_XEN_INSTANCE_TYPE_FACTS,
    dense_hdd_storage_rows::DENSE_HDD_STORAGE_INSTANCE_TYPE_FACTS,
    eighth_generation_intel_rows::EIGHTH_GENERATION_INTEL_INSTANCE_TYPE_FACTS,
    fifth_generation_intel_rows::FIFTH_GENERATION_INTEL_INSTANCE_TYPE_FACTS,
    fifth_generation_intel_memory_rows::FIFTH_GENERATION_INTEL_MEMORY_INSTANCE_TYPE_FACTS,
    fifth_generation_intel_compute_rows::FIFTH_GENERATION_INTEL_COMPUTE_INSTANCE_TYPE_FACTS,
    fifth_generation_intel_nvme_compute_rows::FIFTH_GENERATION_INTEL_NVME_COMPUTE_INSTANCE_TYPE_FACTS,
    first_generation_graviton_rows::FIRST_GENERATION_GRAVITON_INSTANCE_TYPE_FACTS,
    fifth_generation_network_optimized_rows::FIFTH_GENERATION_NETWORK_OPTIMIZED_INSTANCE_TYPE_FACTS,
    fourth_generation_xen_rows::FOURTH_GENERATION_XEN_INSTANCE_TYPE_FACTS,
    fpga_accelerated_rows::FPGA_ACCELERATED_INSTANCE_TYPE_FACTS,
    general_purpose_nvme_rows::GENERAL_PURPOSE_NVME_INSTANCE_TYPE_FACTS,
    memory_optimized_nvme_rows::MEMORY_OPTIMIZED_NVME_INSTANCE_TYPE_FACTS,
    storage_optimized_graviton_rows::STORAGE_OPTIMIZED_GRAVITON_INSTANCE_TYPE_FACTS,
    seventh_generation_graphics_rows::SEVENTH_GENERATION_GRAPHICS_INSTANCE_TYPE_FACTS,
    seventh_generation_graphics_extended_rows::SEVENTH_GENERATION_GRAPHICS_EXTENDED_INSTANCE_TYPE_FACTS,
    fourth_generation_graphics_rows::FOURTH_GENERATION_GRAPHICS_INSTANCE_TYPE_FACTS,
    block_storage_optimized_graviton_memory_rows::BLOCK_STORAGE_OPTIMIZED_GRAVITON_MEMORY_INSTANCE_TYPE_FACTS,
    xen_storage_optimized_rows::XEN_STORAGE_OPTIMIZED_INSTANCE_TYPE_FACTS,
    intel_storage_optimized_rows::INTEL_STORAGE_OPTIMIZED_INSTANCE_TYPE_FACTS,
    xen_high_memory_rows::XEN_HIGH_MEMORY_INSTANCE_TYPE_FACTS,
    sixth_generation_graviton_rows::SIXTH_GENERATION_GRAVITON_INSTANCE_TYPE_FACTS,
    mac_host_rows::MAC_HOST_INSTANCE_TYPE_FACTS,
    sixth_generation_graviton_compute_rows::SIXTH_GENERATION_GRAVITON_COMPUTE_INSTANCE_TYPE_FACTS,
    intel_extended_storage_rows::INTEL_EXTENDED_STORAGE_INSTANCE_TYPE_FACTS,
    eighth_generation_graviton_storage_rows::EIGHTH_GENERATION_GRAVITON_STORAGE_INSTANCE_TYPE_FACTS,
    eighth_generation_graviton_network_rows::EIGHTH_GENERATION_GRAVITON_NETWORK_INSTANCE_TYPE_FACTS,
    eighth_generation_intel_compute_rows::EIGHTH_GENERATION_INTEL_COMPUTE_INSTANCE_TYPE_FACTS,
    eighth_generation_intel_storage_rows::EIGHTH_GENERATION_INTEL_STORAGE_INSTANCE_TYPE_FACTS,
    dense_nvme_storage_rows::DENSE_NVME_STORAGE_INSTANCE_TYPE_FACTS,
    seventh_generation_graviton_memory_rows::SEVENTH_GENERATION_GRAVITON_MEMORY_INSTANCE_TYPE_FACTS,
    seventh_generation_graviton_memory_storage_rows::SEVENTH_GENERATION_GRAVITON_MEMORY_STORAGE_INSTANCE_TYPE_FACTS,
    newest_generation_graviton_storage_memory_rows::NEWEST_GENERATION_GRAVITON_STORAGE_MEMORY_INSTANCE_TYPE_FACTS,
    newest_generation_graviton_memory_rows::NEWEST_GENERATION_GRAVITON_MEMORY_INSTANCE_TYPE_FACTS,
    block_storage_optimized_graviton_compute_rows::BLOCK_STORAGE_OPTIMIZED_GRAVITON_COMPUTE_INSTANCE_TYPE_FACTS,
    high_frequency_memory_rows::HIGH_FREQUENCY_MEMORY_INSTANCE_TYPE_FACTS,
    eighth_generation_graviton_general_purpose_rows::EIGHTH_GENERATION_GRAVITON_GENERAL_PURPOSE_INSTANCE_TYPE_FACTS,
    eighth_generation_intel_memory_storage_rows::EIGHTH_GENERATION_INTEL_MEMORY_STORAGE_INSTANCE_TYPE_FACTS,
    eighth_generation_graviton_extended_storage_rows::EIGHTH_GENERATION_GRAVITON_EXTENDED_STORAGE_INSTANCE_TYPE_FACTS,
    sixth_generation_graviton_memory_rows::SIXTH_GENERATION_GRAVITON_MEMORY_INSTANCE_TYPE_FACTS,
    sixth_generation_graviton_nvme_rows::SIXTH_GENERATION_GRAVITON_NVME_INSTANCE_TYPE_FACTS,
    media_accelerated_rows::MEDIA_ACCELERATED_INSTANCE_TYPE_FACTS,
    memory_optimized_network_rows::MEMORY_OPTIMIZED_NETWORK_INSTANCE_TYPE_FACTS,
    fifth_generation_intel_block_storage_rows::FIFTH_GENERATION_INTEL_BLOCK_STORAGE_INSTANCE_TYPE_FACTS,
    eighth_generation_amd_frequency_optimized_rows::EIGHTH_GENERATION_AMD_FREQUENCY_OPTIMIZED_INSTANCE_TYPE_FACTS,
    seventh_generation_graviton_general_purpose_rows::SEVENTH_GENERATION_GRAVITON_GENERAL_PURPOSE_INSTANCE_TYPE_FACTS,
    block_storage_optimized_graviton_general_purpose_rows::BLOCK_STORAGE_OPTIMIZED_GRAVITON_GENERAL_PURPOSE_INSTANCE_TYPE_FACTS,
    newest_generation_graviton_general_purpose_rows::NEWEST_GENERATION_GRAVITON_GENERAL_PURPOSE_INSTANCE_TYPE_FACTS,
    newest_generation_graviton_storage_general_purpose_rows::NEWEST_GENERATION_GRAVITON_STORAGE_GENERAL_PURPOSE_INSTANCE_TYPE_FACTS,
    sixth_generation_intel_memory_nvme_rows::SIXTH_GENERATION_INTEL_MEMORY_NVME_INSTANCE_TYPE_FACTS,
    sixth_generation_intel_memory_rows::SIXTH_GENERATION_INTEL_MEMORY_INSTANCE_TYPE_FACTS,
    seventh_generation_intel_flex_rows::SEVENTH_GENERATION_INTEL_FLEX_INSTANCE_TYPE_FACTS,
    eighth_generation_graviton_memory_rich_rows::EIGHTH_GENERATION_GRAVITON_MEMORY_RICH_INSTANCE_TYPE_FACTS,
    eighth_generation_intel_memory_rich_rows::EIGHTH_GENERATION_INTEL_MEMORY_RICH_INSTANCE_TYPE_FACTS,
    high_frequency_nvme_rows::HIGH_FREQUENCY_NVME_INSTANCE_TYPE_FACTS,
    eighth_generation_graviton_memory_storage_rows::EIGHTH_GENERATION_GRAVITON_MEMORY_STORAGE_INSTANCE_TYPE_FACTS,
    newest_generation_graviton_storage_rows::NEWEST_GENERATION_GRAVITON_STORAGE_INSTANCE_TYPE_FACTS,
    newest_generation_graviton_extended_storage_rows::NEWEST_GENERATION_GRAVITON_EXTENDED_STORAGE_INSTANCE_TYPE_FACTS,
];

/// The published facts of `instance_type`, or `None` where the catalog holds no row for it
/// and every member is the derivation's.
pub fn published_instance_type_facts(
    instance_type: &str,
) -> Option<&'static PublishedInstanceTypeFacts> {
    published_rows().find(|facts| facts.instance_type == instance_type)
}

/// Every instance type the table above holds a row for.
///
/// A row is reached by its instance type ([`published_instance_type_facts`]), so a key that
/// names no type of the catalog would be a row nothing ever reads; this is what lets a test
/// hold every key to being one.
pub fn published_instance_types() -> impl Iterator<Item = &'static str> {
    published_rows().map(|facts| facts.instance_type)
}

/// The local instance store of one instance type: the devices `facts` publishes for it, or
/// the `derived` store of its name where its row publishes none.
///
/// A row that publishes devices says how many there are and how big they are, which is the
/// half of the fact no name yields; the device MODEL — magnetic or solid state, NVMe or not —
/// comes from the derived store of the same type where its name yields one, and from the name
/// itself where it does not. A row that publishes NO devices says the type carries no instance
/// store at all, which overrides the derivation rather than falling back to it: a family whose
/// name reads as having local devices can still have a size that carries none.
///
/// Whether the store is ENCRYPTED is a published fact of its own, so a row carries it apart
/// from the devices and from the device model: the key the host holds is applied to the store
/// of the types AWS publishes it for, whether or not those devices are presented as NVMe ones
/// — and a row that publishes nothing about it keeps the derived answer, which is that the
/// NVMe stores are the encrypted ones.
pub(super) fn published_instance_storage(
    facts: Option<&'static PublishedInstanceTypeFacts>,
    name: &InstanceTypeName<'_>,
    derived: Option<InstanceStorageFacts>,
) -> Option<InstanceStorageFacts> {
    let published_encryption = facts.and_then(|facts| facts.instance_store_encrypted);
    let Some((devices, gb_each)) = facts.and_then(|facts| facts.instance_store_devices) else {
        return derived.map(|store| InstanceStorageFacts {
            encrypted: published_encryption.unwrap_or(store.encrypted),
            ..store
        });
    };
    if devices <= 0 {
        return None;
    }
    let (disk_type, nvme) = match derived {
        Some(derived) => (derived.disk_type, derived.nvme),
        None => instance_storage_device_model(name),
    };
    Some(InstanceStorageFacts {
        total_size_gb: gb_each.saturating_mul(i64::from(devices)),
        disk_count: devices,
        disk_size_gb: gb_each,
        disk_type,
        nvme,
        encrypted: published_encryption.unwrap_or(nvme),
    })
}
