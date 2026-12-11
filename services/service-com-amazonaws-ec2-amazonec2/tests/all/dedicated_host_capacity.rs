// SPDX-License-Identifier: CC0-1.0

//! The hardware of a Dedicated Host and the capacity left on it, driven over the wire the
//! service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: **a Dedicated Host reports the hardware of the physical server it is,
//! and the capacity that server has left once the instances on it are taken off it.** "The
//! hardware specifications of the Dedicated Host" (`Host$HostProperties`) are the cores
//! (`$Cores`), the processor sockets (`$Sockets`) and the vCPUs (`$TotalVCpus`) of the machine
//! the host's instance family runs on — the machine the family's widest instance size fills —
//! and "all listed instances consume capacity on your Dedicated Host" (`DescribeHosts`), so
//! "the number of vCPUs available for launching instances onto the Dedicated Host"
//! (`AvailableCapacity$AvailableVCpus`) is the server's vCPUs less the vCPUs of the instances
//! the host reports, and each supported instance size reports how many instances of itself
//! those vCPUs hold (`$AvailableInstanceCapacity`) beside what it would hold with nothing
//! running (`InstanceCapacity$TotalCapacity`).
//!
//! The rows differ along what the rule generalises over: the instance family (and so the
//! server's socket, core and vCPU counts), whether the host was allocated for one instance type
//! or for a whole family, and how many instances are running on it.

use ec2::state::{DEFAULT_HOST_MAINTENANCE, TRANSITION_DELAY, availability_zones_in_region};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, indexed};
use super::wire::{Param, child_text, document, param, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The image every launch names: `RunInstances` only has to accept the id, and which image an
/// instance came from has no bearing on the capacity it consumes.
const AMI: &str = "ami-0123456789abcdef0";

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = super::ec2_query::call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The name of the first Availability Zone of the signed Region.
fn zone_name() -> String {
    availability_zones_in_region(REGION)[0].zone_name.clone()
}

/// A Dedicated Host of the account, as its `HostId`, allocated for the whole instance
/// `family` or — when `instance_type` is given — for that one instance type.
async fn allocate(
    case: &str,
    router: &MultiServiceRouter,
    family: &str,
    instance_type: Option<&str>,
) -> String {
    let mut params = vec![param("AvailabilityZone", &zone_name()), param("Quantity", "1")];
    match instance_type {
        Some(instance_type) => params.push(param("InstanceType", instance_type)),
        None => params.push(param("InstanceFamily", family)),
    }
    let body = ok(case, router, "AllocateHosts", &params).await;
    let allocated = element(&body, "hostIdSet")
        .map(|set| elements(&set, "item"))
        .unwrap_or_default();
    assert_eq!(
        allocated.len(),
        1,
        "case {case:?}: expected one allocated host, got {allocated:?} from {body}"
    );
    allocated[0].clone()
}

/// What one host reports about its hardware and its capacity: the `hostProperties` counts, the
/// vCPUs still available, and one `(instanceType, availableCapacity, totalCapacity)` row per
/// instance size the host reports capacity for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedCapacity {
    sockets: Option<i32>,
    cores: Option<i32>,
    total_vcpus: Option<i32>,
    available_vcpus: Option<i32>,
    instance_capacity: Vec<(String, i32, i32)>,
    host_maintenance: Option<String>,
}

/// The number one `name` child of `node` carries, or `None` when it carries none.
fn number(node: roxmltree::Node<'_, '_>, name: &str) -> Option<i32> {
    child_text(node, name).and_then(|text| text.parse().ok())
}

/// What `DescribeHosts` reports for the one host `host_id`.
async fn reported(case: &str, router: &MultiServiceRouter, host_id: &str) -> ReportedCapacity {
    let body = ok(
        case,
        router,
        "DescribeHosts",
        &indexed("HostId", &[host_id]),
    )
    .await;
    let parsed = document(case, &body);
    let host = parsed
        .descendants()
        .find(|node| node.is_element() && child_text(*node, "hostId").as_deref() == Some(host_id))
        .unwrap_or_else(|| panic!("case {case:?}: no host {host_id} in {body}"));
    let properties = super::wire::child(host, "hostProperties")
        .unwrap_or_else(|| panic!("case {case:?}: no hostProperties for {host_id} in {body}"));
    let capacity = super::wire::child(host, "availableCapacity")
        .unwrap_or_else(|| panic!("case {case:?}: no availableCapacity for {host_id} in {body}"));
    ReportedCapacity {
        sockets: number(properties, "sockets"),
        cores: number(properties, "cores"),
        total_vcpus: number(properties, "totalVCpus"),
        available_vcpus: number(capacity, "availableVCpus"),
        instance_capacity: set_items(capacity, "availableInstanceCapacity")
            .into_iter()
            .map(|item| {
                (
                    child_text(item, "instanceType").unwrap_or_default(),
                    number(item, "availableCapacity").unwrap_or_default(),
                    number(item, "totalCapacity").unwrap_or_default(),
                )
            })
            .collect(),
        host_maintenance: child_text(host, "hostMaintenance"),
    }
}

/// The instance ids a launch of `count` instances of `instance_type` onto `host_id` minted.
async fn launch_onto(
    case: &str,
    router: &MultiServiceRouter,
    host_id: &str,
    instance_type: &str,
    count: usize,
) -> Vec<String> {
    let body = ok(
        case,
        router,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("InstanceType", instance_type),
            param("MinCount", &count.to_string()),
            param("MaxCount", &count.to_string()),
            param("Placement.HostId", host_id),
            param("Placement.AvailabilityZone", &zone_name()),
            param("Placement.Tenancy", "host"),
        ],
    )
    .await;
    let ids = elements(&body, "instanceId");
    assert_eq!(
        ids.len(),
        count,
        "case {case:?}: expected {count} instance(s) launched onto {host_id}, got {ids:?}"
    );
    ids
}

/// The hardware AWS publishes for the physical server of one instance family: its processor
/// sockets, its physical cores and its vCPUs, beside the name of the size that fills it.
///
/// Source: the published figures of the family's WIDEST instance size — the size that fills the
/// whole machine — in "Amazon EC2 Instance Types" (`a1.metal` 16 vCPUs on 16 cores, `m5.metal`
/// and `r5.metal` 96 on 48, `i3.metal` 72 on 36, `c6g.metal` 64 on 64, `c6a.metal` 192 on 96,
/// `f2.48xlarge` 192 on 96, `c8gb.48xlarge` 192 on 192, `x1e.32xlarge` 128 on 64,
/// `u-6tb1.112xlarge` 448 on 224 and `mac1.metal` 12 on 6), with the sockets of the processor
/// those cores sit on: one for the single-socket Graviton and Mac mini machines, two for the
/// x86 server families and for the Arm machine that carries two Graviton processors, four for
/// the widest high-memory Xen family and eight for the High Memory one.
///
/// The rows span the three ways the catalog publishes a family's core counts, so none of them
/// can be mistaken for the machine's socket count: a family whose sizes publish their cores in
/// per-socket steps (`m5`, `i3`), one whose sizes take their cores all at once (`c6a`), one
/// whose cores are enabled a compute complex at a time (`f2`), and one whose widest size
/// publishes a step of every core the machine has (`c8gb`).
const PUBLISHED_HOST_HARDWARE: [(&str, i32, i32, i32, &str); 11] = [
    ("a1", 1, 16, 16, "a1.metal"),
    ("c6a", 2, 96, 192, "c6a.metal"),
    ("c6g", 1, 64, 64, "c6g.metal"),
    ("c8gb", 2, 192, 192, "c8gb.48xlarge"),
    ("f2", 2, 96, 192, "f2.48xlarge"),
    ("i3", 2, 36, 72, "i3.metal"),
    ("m5", 2, 48, 96, "m5.metal"),
    ("mac1", 1, 6, 12, "mac1.metal"),
    ("r5", 2, 48, 96, "r5.metal"),
    ("u-6tb1", 8, 224, 448, "u-6tb1.112xlarge"),
    ("x1e", 4, 64, 128, "x1e.32xlarge"),
];

/// The processor sockets of a server AWS builds an instance family on: a single-socket machine,
/// the two-socket x86 and Arm servers, the quad-socket high-memory one and the eight-socket
/// High Memory one. No machine EC2 offers a family on carries another count, so a family
/// reporting one outside this set is reporting something that is not a socket count.
const PUBLISHED_SERVER_SOCKETS: [i32; 4] = [1, 2, 4, 8];

/// The vCPUs AWS publishes for the sizes of the `m5` family, as "Amazon EC2 Instance Types"
/// lists them — the ladder the capacity of an `m5` host is reported per size of.
const M5_SIZE_VCPUS: [(&str, i32); 9] = [
    ("m5.large", 2),
    ("m5.xlarge", 4),
    ("m5.2xlarge", 8),
    ("m5.4xlarge", 16),
    ("m5.8xlarge", 32),
    ("m5.12xlarge", 48),
    ("m5.16xlarge", 64),
    ("m5.24xlarge", 96),
    ("m5.metal", 96),
];

/// RULE, over the WHOLE catalog rather than a table of families: what a host of any instance
/// family reports as its hardware is a machine — a published socket count
/// ([`PUBLISHED_SERVER_SOCKETS`]), at least one core, and at least one vCPU per core, the
/// threads of a machine never being fewer than its cores.
///
/// Any modelled family can be allocated as a host, so this holds every family the catalog
/// offers a type of to the shape of a machine; a count read off something that is not a socket
/// count fails here whichever family carries it.
#[test]
fn every_family_s_server_is_a_machine() {
    for (family, host) in ec2::state::dedicated_host_families() {
        let hardware = host.hardware;
        assert!(
            PUBLISHED_SERVER_SOCKETS.contains(&hardware.sockets),
            "case {family:?}: expected one of the published socket counts \
             {PUBLISHED_SERVER_SOCKETS:?}, got {hardware:?}"
        );
        assert!(
            hardware.cores >= 1 && hardware.total_vcpus >= hardware.cores,
            "case {family:?}: expected a machine with at least one core and at least one \
             thread per core, got {hardware:?}"
        );
    }
}

/// RULE: a Dedicated Host reports the sockets, cores and vCPUs of the physical server its
/// instance family runs on, whichever family that is and whether it was allocated for one
/// instance type or for the whole family.
#[tokio::test]
async fn a_host_reports_the_hardware_of_its_family_s_server() {
    for (family, sockets, cores, total_vcpus, widest_type) in PUBLISHED_HOST_HARDWARE {
        for configured_type in [None, Some(widest_type)] {
            let case = format!(
                "a {family} host allocated by {}",
                configured_type.map_or_else(
                    || "family".to_string(),
                    |one| format!("type {one}")
                )
            );
            let case = case.as_str();
            let (router, _engine) = super::ec2_query::emulator();
            let host_id = allocate(case, &router, family, configured_type).await;
            let report = reported(case, &router, &host_id).await;
            assert_eq!(
                (report.sockets, report.cores, report.total_vcpus),
                (Some(sockets), Some(cores), Some(total_vcpus)),
                "case {case:?}: expected the server's {sockets} socket(s), {cores} cores and \
                 {total_vcpus} vCPUs, got {report:?}"
            );
            // Nothing is running on a freshly allocated host, so every vCPU of the server is
            // available for launching onto it.
            assert_eq!(
                report.available_vcpus,
                Some(total_vcpus),
                "case {case:?}: expected all {total_vcpus} vCPUs available, got {report:?}"
            );
            // And the host carries the maintenance setting a newly allocated host is
            // maintained with, the request having named none.
            assert_eq!(
                report.host_maintenance.as_deref(),
                Some(DEFAULT_HOST_MAINTENANCE),
                "case {case:?}: expected the default host maintenance, got {report:?}"
            );
        }
    }
}

/// RULE: a host allocated for ONE instance type reports capacity for that type alone, and one
/// allocated for a whole family reports it for every size of the family — each size's total
/// being the instances of it the server's vCPUs hold.
#[tokio::test]
async fn capacity_is_reported_per_supported_instance_size() {
    let server_vcpus = 96;
    // Rows: the whole family, and two single-type hosts of sizes at opposite ends of its
    // ladder.
    for configured_type in [None, Some("m5.large"), Some("m5.12xlarge")] {
        let case = configured_type.map_or_else(
            || "the whole m5 family".to_string(),
            |one| format!("one type, {one}"),
        );
        let case = case.as_str();
        let (router, _engine) = super::ec2_query::emulator();
        let host_id = allocate(case, &router, "m5", configured_type).await;
        let report = reported(case, &router, &host_id).await;

        let expected: Vec<(String, i32, i32)> = match configured_type {
            Some(instance_type) => {
                let vcpus = M5_SIZE_VCPUS
                    .iter()
                    .find(|(size, _vcpus)| *size == instance_type)
                    .map(|(_size, vcpus)| *vcpus)
                    .unwrap_or_default();
                vec![(
                    instance_type.to_string(),
                    server_vcpus / vcpus,
                    server_vcpus / vcpus,
                )]
            }
            None => M5_SIZE_VCPUS
                .iter()
                .map(|(size, vcpus)| {
                    ((*size).to_string(), server_vcpus / vcpus, server_vcpus / vcpus)
                })
                .collect(),
        };
        let mut reported_rows = report.instance_capacity.clone();
        reported_rows.sort();
        let mut expected_rows = expected;
        expected_rows.sort();
        assert_eq!(
            reported_rows, expected_rows,
            "case {case:?}: expected one capacity row per supported size, got {report:?}"
        );
    }
}

/// RULE: the instances running on a host consume its capacity, and give it back once they are
/// gone — the vCPUs they take and the instances of each size the rest still holds.
#[tokio::test]
async fn running_instances_consume_the_host_s_capacity() {
    let server_vcpus = 96;
    // Rows: one instance of the narrowest size, two of it, and one of a wide size — each a
    // different number of vCPUs taken off the same server.
    for (instance_type, count) in [("m5.large", 1usize), ("m5.large", 2), ("m5.8xlarge", 1)] {
        let case = format!("{count} x {instance_type}");
        let case = case.as_str();
        let (router, _engine) = super::ec2_query::emulator();
        let host_id = allocate(case, &router, "m5", None).await;

        let instances = launch_onto(case, &router, &host_id, instance_type, count).await;
        let consumed = M5_SIZE_VCPUS
            .iter()
            .find(|(size, _vcpus)| *size == instance_type)
            .map(|(_size, vcpus)| *vcpus)
            .unwrap_or_default()
            * i32::try_from(count).expect("a small instance count");
        let left = server_vcpus - consumed;
        let report = reported(case, &router, &host_id).await;
        assert_eq!(
            report.available_vcpus,
            Some(left),
            "case {case:?}: expected {left} of {server_vcpus} vCPUs left, got {report:?}"
        );
        for (size, vcpus) in M5_SIZE_VCPUS {
            let row = report
                .instance_capacity
                .iter()
                .find(|(reported_size, _available, _total)| reported_size == size)
                .unwrap_or_else(|| panic!("case {case:?}: no capacity row for {size}: {report:?}"));
            assert_eq!(
                (row.1, row.2),
                (left / vcpus, server_vcpus / vcpus),
                "case {case:?}: expected {size} to report the instances {left} vCPUs hold out \
                 of the server's {server_vcpus}, got {row:?}"
            );
        }

        // Terminate them, and the capacity comes back once they have left the host.
        ok(
            case,
            &router,
            "TerminateInstances",
            &indexed(
                "InstanceId",
                &instances
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<&str>>(),
            ),
        )
        .await;
        let deadline = std::time::Instant::now() + TRANSITION_DELAY * 40;
        loop {
            let report = reported(case, &router, &host_id).await;
            if report.available_vcpus == Some(server_vcpus) {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: the host must report all {server_vcpus} vCPUs available once \
                 its instances are gone, last read {report:?}"
            );
            tokio::time::sleep(TRANSITION_DELAY / 10).await;
        }
    }
}
