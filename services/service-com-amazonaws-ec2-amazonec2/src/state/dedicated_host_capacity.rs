// SPDX-License-Identifier: CC0-1.0

//! The HARDWARE of a Dedicated Host and the capacity left on it.
//!
//! A Dedicated Host is one physical server, and "the hardware specifications of the Dedicated
//! Host" (`Host$HostProperties`) are facts of that server rather than of the request that
//! allocated it: "the number of cores" (`HostProperties$Cores`), "the number of sockets"
//! (`$Sockets`) and "the total number of vCPUs on the Dedicated Host" (`$TotalVCpus`). The
//! server a host of an instance family runs on is the one the family's WIDEST instance size
//! fills — that size is the whole machine, so its vCPUs and cores are the host's — and the
//! processors those cores sit on are [`dedicated_host_sockets`].
//!
//! What is LEFT on the host follows from what is running on it: "all listed instances consume
//! capacity on your Dedicated Host" (`DescribeHosts`), so the vCPUs available for launching
//! (`AvailableCapacity$AvailableVCpus`) are the server's less the vCPUs of the instances the
//! host reports ([`crate::ops::types::Host::instances`], which
//! [`super::ComAmazonawsEc2Amazonec2State::resync_dedicated_host_instances`] recomputes from
//! the instance store). Each instance size the host supports then reports how many instances of
//! it those vCPUs hold — "the number of instances that can be launched onto the Dedicated Host
//! depending on the host's available capacity. For Dedicated Hosts that support multiple
//! instance types, this parameter represents the number of instances for each instance size
//! that is supported on the host" (`AvailableCapacity$AvailableInstanceCapacity`) — beside what
//! it would hold with nothing running, which is "the total number of instances that can be
//! launched onto the Dedicated Host if there are no instances running on it"
//! (`InstanceCapacity$TotalCapacity`).
//!
//! So none of these members is stored as a caller's choice: they are DERIVED here from the
//! host's instance family, the instance-type catalog and the instances on the host, and
//! [`recompute_dedicated_host_capacity`] is the one function that writes them onto a record —
//! read by the allocation that mints a host and by the recompute every read of the host store
//! runs, so two calls that see the same instances report the same capacity.
//!
//! The per-family side of that — which server a family runs on and which of its sizes a host
//! runs — is a pure function of the catalog, so it is derived ONCE
//! ([`dedicated_host_families`]) rather than scanned per host on every read.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use ::std::collections::BTreeMap;
use ::std::sync::OnceLock;

use super::{
    ARCHITECTURE_ARM64_MAC, ComAmazonawsEc2Amazonec2State, InstanceTypeRecord,
    host_instance_family, instance_family_of, instance_type_supports_dedicated_hosts,
    instance_type_record, is_mac_instance_family, offered_instance_types,
};
use crate::ops::types::{AvailableCapacity, Host, HostProperties, InstanceCapacity};

/// The hardware of the physical server behind a Dedicated Host, as `HostProperties` reports
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DedicatedHostHardware {
    /// "The number of sockets on the Dedicated Host" (`HostProperties$Sockets`).
    pub sockets: i32,
    /// "The number of cores on the Dedicated Host" (`HostProperties$Cores`).
    pub cores: i32,
    /// "The total number of vCPUs on the Dedicated Host" (`HostProperties$TotalVCpus`).
    pub total_vcpus: i32,
}

/// What a Dedicated Host of one instance family is: the server it runs on, and the instance
/// sizes of the family a host runs.
#[derive(Debug, Clone)]
pub struct DedicatedHostFamily {
    /// The hardware of that server.
    pub hardware: DedicatedHostHardware,
    /// The sizes of the family offered on a Dedicated Host
    /// ([`instance_type_supports_dedicated_hosts`]), smallest first — the sizes a host's
    /// capacity is reported per.
    pub instance_types: Vec<InstanceTypeRecord>,
}

/// The processor sockets of the server AWS publishes for an instance family whose machine is
/// NOT of the layout [`dedicated_host_sockets`] reads from the family's hardware class.
///
/// Source: the server each of these families runs on, as the catalog's own rows record it — the
/// High Memory families are "an eight-socket Intel Xeon Platinum … server" whose cores are
/// taken one per socket, and the widest size of each of the two high-memory Xen families
/// carries the cores of FOUR processor sockets. Held per FAMILY because a Dedicated Host is one
/// machine of one family, and kept here rather than on the catalog's per-type rows for the same
/// reason: no member a type reports carries it.
pub const PUBLISHED_HOST_SOCKETS: [(&str, i32); 7] = [
    ("u-12tb1", 8),
    ("u-18tb1", 8),
    ("u-24tb1", 8),
    ("u-6tb1", 8),
    ("u-9tb1", 8),
    ("x1", 4),
    ("x1e", 4),
];

/// The processor sockets of the machine a single-socket family runs on: one.
pub const SINGLE_SOCKET: i32 = 1;

/// The processor sockets of the machine an x86 server family runs on, where
/// [`PUBLISHED_HOST_SOCKETS`] publishes none of its own: two, the layout of the x86 servers
/// EC2's families run on — which is also what the catalog records wherever a size of such a
/// family publishes its cores in steps of two, those cores being taken one per socket.
pub const X86_SERVER_SOCKETS: i32 = 2;

/// The cores ONE processor of an Arm family's machine carries at the newest Graviton
/// generation, every earlier generation's carrying fewer: the count that tells a machine with
/// one of those processors from a machine with two.
pub const ARM_CORES_PER_SOCKET: i32 = 96;

/// The processor sockets of the machine a Dedicated Host of `instance_family` runs on, whose
/// server carries `cores` cores of `architecture`.
///
/// Read from what each is: the count [`PUBLISHED_HOST_SOCKETS`] publishes for the family, where
/// it publishes one; otherwise the layout of the family's hardware class. The Apple hardware an
/// EC2 Mac family runs on presents ONE processor, and so does an Arm machine whose cores fit on
/// one Graviton processor ([`ARM_CORES_PER_SOCKET`]) — an Arm machine carrying more cores than
/// that carries another processor — while the x86 server families run on
/// [`X86_SERVER_SOCKETS`]-socket machines.
pub fn dedicated_host_sockets(instance_family: &str, architecture: &str, cores: i32) -> i32 {
    if let Some((_family, sockets)) = PUBLISHED_HOST_SOCKETS
        .iter()
        .find(|(family, _sockets)| *family == instance_family)
    {
        return *sockets;
    }
    if is_mac_instance_family(instance_family) {
        return SINGLE_SOCKET;
    }
    // The two modelled `ArchitectureValues` members an Arm instance type reports, read from the
    // crate's one spelling of each rather than written again here.
    if architecture == super::published_amazon_linux::ARCHITECTURE_ARM64
        || architecture == ARCHITECTURE_ARM64_MAC
    {
        // The sockets such a machine carries: one per processor its cores need, which is one
        // up to a processor's own cores and one more for every further processor's worth.
        let per_socket = ARM_CORES_PER_SOCKET.max(SINGLE_SOCKET);
        return (cores.max(SINGLE_SOCKET) + per_socket - 1) / per_socket;
    }
    X86_SERVER_SOCKETS
}

/// Every instance family the catalog offers a type of, as what a Dedicated Host of it is.
///
/// Derived ONCE from the catalog, which is static: the server a family runs on and the sizes a
/// host of it runs are facts of the published types, so a read of the host store looks one
/// family up here instead of walking every offered instance type again.
pub fn dedicated_host_families() -> &'static BTreeMap<&'static str, DedicatedHostFamily> {
    static FAMILIES: OnceLock<BTreeMap<&'static str, DedicatedHostFamily>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        let mut by_family: BTreeMap<&'static str, Vec<InstanceTypeRecord>> = BTreeMap::new();
        for instance_type in offered_instance_types() {
            if let Some(record) = instance_type_record(instance_type) {
                by_family
                    .entry(instance_family_of(instance_type))
                    .or_default()
                    .push(record);
            }
        }
        by_family
            .into_iter()
            .filter_map(|(instance_family, mut records)| {
                // The size ladder of the family, so one host reports its capacity in the same
                // order twice and the narrowest size — the one most instances fit on — is
                // first. The widest is then the server the family runs on.
                records.sort_by(|left, right| {
                    left.default_vcpus
                        .cmp(&right.default_vcpus)
                        .then_with(|| left.instance_type.cmp(&right.instance_type))
                });
                let widest = records.last()?;
                let hardware = DedicatedHostHardware {
                    sockets: dedicated_host_sockets(
                        instance_family,
                        &widest.architecture,
                        widest.default_cores,
                    ),
                    cores: widest.default_cores,
                    total_vcpus: widest.default_vcpus,
                };
                let instance_types: Vec<InstanceTypeRecord> = records
                    .iter()
                    .filter(|record| {
                        instance_type_supports_dedicated_hosts(&record.instance_type)
                    })
                    .cloned()
                    .collect();
                Some((
                    instance_family,
                    DedicatedHostFamily {
                        hardware,
                        instance_types,
                    },
                ))
            })
            .collect()
    })
}

/// What a Dedicated Host of `instance_family` is, or `None` for a family the catalog offers no
/// instance type of.
pub fn dedicated_host_family(instance_family: &str) -> Option<&'static DedicatedHostFamily> {
    dedicated_host_families().get(instance_family)
}

/// The hardware of a Dedicated Host of `instance_family`, or `None` for a family the catalog
/// offers no instance type of.
pub fn dedicated_host_hardware(instance_family: &str) -> Option<DedicatedHostHardware> {
    dedicated_host_family(instance_family).map(|family| family.hardware)
}

/// The instance types a Dedicated Host of `instance_family` can run, smallest first, or an
/// empty slice for a family the catalog offers no instance type of.
pub fn dedicated_host_instance_types(instance_family: &str) -> &'static [InstanceTypeRecord] {
    dedicated_host_family(instance_family)
        .map(|family| family.instance_types.as_slice())
        .unwrap_or_default()
}

/// The vCPUs the instances on `host` consume: "all listed instances consume capacity on your
/// Dedicated Host" (`DescribeHosts`), each one the vCPUs of the instance type it is running as
/// — the slot its placement took on the server, whatever CPU options its own guest was given.
///
/// The vCPUs are a fact of the TYPE ([`instance_type_record`]), so they are read from the type
/// itself rather than from the sizes a host of the family is offered: an instance of a type
/// outside that list still occupies the server it is running on, and counting it as nothing
/// would report capacity the host does not have.
fn consumed_vcpus(host: &Host) -> i32 {
    host.instances
        .iter()
        .flatten()
        .filter_map(|instance| instance.instance_type.as_deref())
        .filter_map(instance_type_record)
        .map(|record| record.default_vcpus)
        .fold(0, i32::saturating_add)
}

/// The capacity left on `host`, or `None` for a host whose instance family the catalog offers
/// no instance type of.
///
/// A host allocated for ONE instance type reports that type alone — it "supports a single
/// instance type only" (`Host$AllowsMultipleInstanceTypes`) — and one allocated for a family
/// reports every size of the family offered on a host. A family the catalog offers no size of on
/// a host at all reports the server's vCPUs and NO size: the machine is there and nothing is
/// running on it, and the sizes it holds are the ones the catalog publishes as offered on a
/// host, which for such a family are none — the honest answer, the member being "the number of
/// instances for each instance size that is supported on the host"
/// (`AvailableCapacity$AvailableInstanceCapacity`).
pub fn dedicated_host_available_capacity(host: &Host) -> Option<AvailableCapacity> {
    let instance_family = host_instance_family(host)?;
    let family = dedicated_host_family(instance_family)?;
    let hardware = family.hardware;
    let available_vcpus = hardware
        .total_vcpus
        .saturating_sub(consumed_vcpus(host))
        .max(0);
    let configured_type = host
        .host_properties
        .as_ref()
        .and_then(|properties| properties.instance_type.as_deref());
    let instances_of = |vcpus_available: i32, record: &InstanceTypeRecord| -> i32 {
        vcpus_available / record.default_vcpus.max(1)
    };
    let row = |record: &InstanceTypeRecord| InstanceCapacity {
        instance_type: Some(record.instance_type.clone()),
        available_capacity: Some(instances_of(available_vcpus, record)),
        total_capacity: Some(instances_of(hardware.total_vcpus, record)),
    };
    let rows: Vec<InstanceCapacity> = match configured_type {
        // The ONE type such a host is configured for, read as the type it is rather than looked
        // for among the family's offered sizes: the host supports exactly it.
        Some(instance_type) => instance_type_record(instance_type)
            .as_ref()
            .map(row)
            .into_iter()
            .collect(),
        None => family.instance_types.iter().map(row).collect(),
    };
    Some(AvailableCapacity {
        available_instance_capacity: Some(rows),
        available_v_cpus: Some(available_vcpus),
    })
}

/// Write the derived hardware and capacity members onto `host`.
///
/// The ONE writer of them, so the host a freshly served allocation stored and the host a
/// describe reports carry the same figures: the hardware is a fact of the family's server and
/// the capacity is what the instances the record lists leave of it.
pub fn recompute_dedicated_host_capacity(host: &mut Host) {
    let hardware = host_instance_family(host)
        .map(str::to_string)
        .and_then(|instance_family| dedicated_host_hardware(&instance_family));
    if let Some(hardware) = hardware {
        let properties = host
            .host_properties
            .get_or_insert_with(HostProperties::default);
        properties.cores = Some(hardware.cores);
        properties.sockets = Some(hardware.sockets);
        properties.total_v_cpus = Some(hardware.total_vcpus);
    }
    let available_capacity = dedicated_host_available_capacity(host);
    host.available_capacity = available_capacity;
}

impl ComAmazonawsEc2Amazonec2State {
    /// Recompute the derived hardware and capacity members of every stored Dedicated Host.
    ///
    /// Called where the instances on a host can have changed, through
    /// [`Self::resync_dedicated_host_instances`], so the capacity a host REPORTS is the one its
    /// instances leave at that instant rather than one a writer left behind. A pure recompute
    /// of derived members: it moves no state of its own and consumes nothing.
    pub fn resync_dedicated_host_capacity(&mut self) {
        for host in self.dedicated_hosts.values_mut() {
            recompute_dedicated_host_capacity(host);
        }
    }
}
