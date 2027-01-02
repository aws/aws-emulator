// SPDX-License-Identifier: CC0-1.0

//! The per-group ceiling bounds the INSTANCES a capacity resolves to, never the capacity
//! figure itself.
//!
//! THE RULE UNDER TEST: "the unit of measurement for the value specified for desired capacity"
//! (`smithy_query(query="doc",shape="CreateAutoScalingGroupType",member="DesiredCapacityType")`)
//! is what a group's `DesiredCapacity` is stated in — `units`, "which translates into number of
//! instances", or `vcpu` or `memory-mib`, the attribute of its instances the capacity is
//! counted in — and Amazon EC2 Auto Scaling "launches instances until the desired capacity is
//! totally fulfilled, even if this results in an overage"
//! (`LaunchTemplateOverrides$WeightedCapacity`). So a capacity stated in an instance ATTRIBUTE
//! is fulfilled by as many instances as it takes for that attribute to sum to the figure asked
//! for — rounded up — and the limit on how many instances one group may run is weighed against
//! THAT count, not against the figure: a memory budget of thousands of mebibytes is a handful
//! of instances and a normal request, while a request whose instances would pass the limit is
//! refused with the service's `LimitExceeded` fault naming the instance count.
//!
//! The rows span what the rule generalises over: the unit the capacity is stated in (the
//! default, `vcpu`, `memory-mib`), and where the capacity sits — one unit above the figure the
//! instance limit is stated in, several instances' worth of it, and a figure whose instances
//! pass the limit. Every expectation is DERIVED from Amazon EC2's own published facts for the
//! type the group launches ([`ec2::instance_type_record`], the service that owns instance types
//! and their attributes), so no row writes a vCPU count or a memory size by hand. The accepted
//! edge of the limit itself, in instance units, is pinned by the suite that drives a group's
//! size bounds.
//!
//! Auto Scaling and Amazon EC2 are mounted on ONE engine and driven over their own wires, so
//! the instances a row counts are the account's own.

use std::time::Instant;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::support::{
    borrowed, create_launch_template, ec2_query, emulator, p, query, seed_subnets, tag_value,
    tag_values, xml_unescape, CONDITION_DEADLINE, LOOK_AGAIN_AT_THE_GROUP,
};

/// The launch template every group here launches from.
const TEMPLATE: &str = "lt-capacity-ceiling";

/// The units a `DesiredCapacityType` may name, written out here rather than imported so a
/// wrong spelling in the handler cannot make a row pass: "valid values: `units` | `vcpu` |
/// `memory-mib`" (`CreateAutoScalingGroupType$DesiredCapacityType`).
const UNIT_VCPU: &str = "vcpu";
const UNIT_MEMORY_MIB: &str = "memory-mib";

/// The one instance type the requirements of every group here admit, so the units one of its
/// instances provides are Amazon EC2's published facts for exactly this type.
const SELECTED_TYPE: &str = "t3.micro";

/// The most instances this emulator holds ONE group to, written out here rather than taken
/// from the crate: it is a bound on this process (the model puts no `@range` on
/// `AutoScalingGroupDesiredCapacity`), and what it bounds is INSTANCES.
const MAX_GROUP_CAPACITY: i32 = 1_000;

/// The wire error code the service answers a quota with.
const LIMIT_EXCEEDED: &str = "LimitExceeded";

/// The whole message a request whose instances would pass the ceiling is refused with: the
/// instance count it resolves to, and the ceiling.
fn group_size_past_ceiling_message(instances: i32) -> String {
    format!(
        "The group size {instances} exceeds the limit of {MAX_GROUP_CAPACITY} instances per Auto \
         Scaling group"
    )
}

/// The units ONE instance of [`SELECTED_TYPE`] provides to a group counting in `unit`, from
/// Amazon EC2's own published facts for the type.
fn units_per_instance(unit: Option<&str>) -> i32 {
    let record = ec2::instance_type_record(SELECTED_TYPE)
        .unwrap_or_else(|| panic!("Amazon EC2 publishes no facts for {SELECTED_TYPE:?}"));
    match unit {
        Some(UNIT_VCPU) => record.default_vcpus,
        Some(UNIT_MEMORY_MIB) => {
            i32::try_from(record.memory_mib).expect("a published memory size fits in an i32")
        }
        // "`units`, which translates into number of instances", and a group stating no unit
        // counts in that default.
        _ => 1,
    }
}

/// One row: the unit the capacity is stated in, and the capacity itself as a multiple of what
/// one instance provides plus a remainder — so the figure follows Amazon EC2's published facts
/// rather than being written out.
struct Row {
    case: &'static str,
    unit: Option<&'static str>,
    /// How many whole instances' worth of the unit the capacity carries.
    instances_worth: i32,
    /// The units asked for on top of them, which is what makes a capacity the instances do not
    /// divide exactly.
    extra_units: i32,
}

impl Row {
    /// The `DesiredCapacity` this row asks for.
    fn capacity(&self) -> i32 {
        units_per_instance(self.unit)
            .saturating_mul(self.instances_worth)
            .saturating_add(self.extra_units)
    }

    /// The instances that capacity resolves to: the figure divided by what one instance
    /// provides, ROUNDED UP.
    fn expected_instances(&self) -> i32 {
        let units = units_per_instance(self.unit);
        (self.capacity() + units - 1) / units
    }
}

/// Every row of the table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the default unit: a capacity of three instances",
            unit: None,
            instances_worth: 3,
            extra_units: 0,
        },
        Row {
            case: "the default unit: one instance past the ceiling",
            unit: None,
            instances_worth: MAX_GROUP_CAPACITY + 1,
            extra_units: 0,
        },
        Row {
            case: "memory-mib: one mebibyte more than one instance provides",
            unit: Some(UNIT_MEMORY_MIB),
            instances_worth: 1,
            extra_units: 1,
        },
        Row {
            case: "memory-mib: a budget of four instances' memory",
            unit: Some(UNIT_MEMORY_MIB),
            instances_worth: 4,
            extra_units: 0,
        },
        Row {
            case: "memory-mib: a budget whose instances pass the ceiling",
            unit: Some(UNIT_MEMORY_MIB),
            instances_worth: MAX_GROUP_CAPACITY + 1,
            extra_units: 0,
        },
        Row {
            case: "vcpu: a budget of three instances' vCPUs",
            unit: Some(UNIT_VCPU),
            instances_worth: 3,
            extra_units: 0,
        },
        Row {
            case: "vcpu: one vCPU more than the instances at the ceiling provide",
            unit: Some(UNIT_VCPU),
            instances_worth: MAX_GROUP_CAPACITY,
            extra_units: 1,
        },
    ]
}

/// Create one group counting its capacity in `unit`, whose mixed instances policy selects
/// [`SELECTED_TYPE`] by attributes — "Amazon EC2 Auto Scaling supports `DesiredCapacityType`
/// for attribute-based instance type selection only" — and answer the call's status and body.
async fn create_group(
    router: &MultiServiceRouter,
    group: &str,
    subnets: &str,
    unit: Option<&str>,
    capacity: i32,
) -> (u16, String) {
    let capacity = capacity.to_string();
    let mut params = vec![
        p("AutoScalingGroupName", group),
        p("MinSize", "0"),
        p("MaxSize", capacity.clone()),
        p("DesiredCapacity", capacity),
        p("VPCZoneIdentifier", subnets),
        p(
            "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.LaunchTemplateName",
            TEMPLATE,
        ),
        p(
            "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1.InstanceRequirements.\
             VCpuCount.Min",
            "1",
        ),
        p(
            "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1.InstanceRequirements.\
             MemoryMiB.Min",
            "512",
        ),
        // The family [`SELECTED_TYPE`] belongs to is burstable, and that member's own default
        // is "excluded" (`InstanceRequirements$BurstablePerformance`), so the requirements say
        // so outright.
        p(
            "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1.InstanceRequirements.\
             BurstablePerformance",
            "included",
        ),
        p(
            "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1.InstanceRequirements.\
             AllowedInstanceTypes.member.1",
            SELECTED_TYPE,
        ),
    ];
    if let Some(unit) = unit {
        params.push(p("DesiredCapacityType", unit));
    }
    query(router, "CreateAutoScalingGroup", &borrowed(&params)).await
}

/// The instance ids `group` reports.
async fn reported_instance_ids(router: &MultiServiceRouter, group: &str) -> Vec<String> {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups for {group:?} expected 200, got {status}: {body}"
    );
    tag_values(&body, "InstanceId")
}

/// Look again until `group` reports `wanted` instances or the deadline passes; answers what it
/// last saw either way.
async fn instances_until(
    router: &MultiServiceRouter,
    group: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let reported = reported_instance_ids(router, group).await;
        if reported.len() == wanted || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(LOOK_AGAIN_AT_THE_GROUP).await;
    }
}

/// The `DesiredCapacity` a described group reports, as the digits on the wire.
async fn reported_capacity(router: &MultiServiceRouter, group: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups for {group:?} expected 200, got {status}: {body}"
    );
    tag_value(&body, "DesiredCapacity")
}

/// A capacity stated in an instance attribute is fulfilled by the instances it takes, and the
/// instance ceiling is weighed against that count rather than against the figure.
#[tokio::test]
async fn the_instance_ceiling_is_weighed_against_the_instances_a_capacity_resolves_to() {
    for (index, row) in rows().iter().enumerate() {
        // One emulator per row: each row is its own account, so the instances of one row never
        // count towards another's.
        let (router, engine) = emulator();
        let subnets = seed_subnets(&engine, 2);
        let identifier = format!("{},{}", subnets[0].id, subnets[1].id);
        create_launch_template(&router, TEMPLATE).await;

        let group = format!("asg-ceiling-{index}");
        let capacity = row.capacity();
        let expected = row.expected_instances();
        let (status, body) =
            create_group(&router, &group, &identifier, row.unit, capacity).await;

        if expected > MAX_GROUP_CAPACITY {
            assert_eq!(
                status, 400,
                "case {:?}: a capacity of {capacity} resolving to {expected} instances must be \
                 refused, got {status}: {body}",
                row.case
            );
            assert_eq!(
                (
                    tag_value(&body, "Code"),
                    xml_unescape(&tag_value(&body, "Message"))
                ),
                (
                    LIMIT_EXCEEDED.to_string(),
                    group_size_past_ceiling_message(expected)
                ),
                "case {:?}: expected the ceiling refusal naming the instance count {expected}, \
                 got {body}",
                row.case
            );
            let reported = reported_instance_ids(&router, &group).await;
            assert!(
                reported.is_empty(),
                "case {:?}: a refused create must leave no group behind, got {reported:?}",
                row.case
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {:?}: a capacity of {capacity} resolving to {expected} instances must be \
             served, got {status}: {body}",
            row.case
        );
        // The capacity the group holds is the figure it was asked for, in its own units — not a
        // figure cut down to the instance ceiling.
        let held = reported_capacity(&router, &group).await;
        assert_eq!(
            held,
            capacity.to_string(),
            "case {:?}: expected the group to hold the capacity {capacity} it was asked for, got \
             {held:?}",
            row.case
        );

        let wanted = usize::try_from(expected).expect("an instance count fits in a usize");
        let reported = instances_until(&router, &group, wanted).await;
        assert_eq!(
            reported.len(),
            wanted,
            "case {:?}: {capacity} units of {SELECTED_TYPE} ({} each) need {expected} instances, \
             got {reported:?}",
            row.case,
            units_per_instance(row.unit)
        );
        // And what they provide FULFILS the capacity, with no whole instance to spare.
        let per_instance = units_per_instance(row.unit);
        let provided = expected.saturating_mul(per_instance);
        assert!(
            provided >= capacity && provided - per_instance < capacity,
            "case {:?}: {expected} instances provide {provided} units, which must fulfil \
             {capacity} without a whole instance to spare",
            row.case
        );
        // Every one of them is an instance of the account, of the type the requirements admit.
        for instance_id in &reported {
            let (status, described) =
                ec2_query(&router, "DescribeInstances", &[p("InstanceId.1", instance_id)]).await;
            assert_eq!(
                status, 200,
                "case {:?}: DescribeInstances({instance_id:?}) expected 200, got {status}: \
                 {described}",
                row.case
            );
            assert_eq!(
                tag_value(&described, "instanceType"),
                SELECTED_TYPE,
                "case {:?}: the group's member {instance_id:?} must run as the type its \
                 requirements admit, got {described}",
                row.case
            );
        }
    }
}

/// The same rule on the paths that CHANGE a group's capacity: an update and a
/// `SetDesiredCapacity` that state a memory budget above the figure the instance ceiling is
/// stated in are served, and the group holds the figure they asked for.
#[tokio::test]
async fn a_capacity_change_in_memory_units_is_held_to_the_instances_it_resolves_to() {
    let (router, engine) = emulator();
    let subnets = seed_subnets(&engine, 2);
    let identifier = format!("{},{}", subnets[0].id, subnets[1].id);
    create_launch_template(&router, TEMPLATE).await;
    let group = "asg-ceiling-change";
    let per_instance = units_per_instance(Some(UNIT_MEMORY_MIB));

    // A group counted in mebibytes, created holding one instance's worth.
    let (status, body) = create_group(
        &router,
        group,
        &identifier,
        Some(UNIT_MEMORY_MIB),
        per_instance,
    )
    .await;
    assert_eq!(
        status, 200,
        "creating the group expected 200, got {status}: {body}"
    );

    // (case, the capacity the change asks for, the instances it resolves to)
    let changes = [
        ("an update to three instances' memory", per_instance * 3, 3),
        ("a capacity change to two instances' memory", per_instance * 2, 2),
    ];

    let (status, body) = query(
        &router,
        "UpdateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", group),
            ("MaxSize", &(per_instance * 4).to_string()),
            ("DesiredCapacity", &changes[0].1.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected the update to be served, got {status}: {body}",
        changes[0].0
    );
    let held = reported_capacity(&router, group).await;
    assert_eq!(
        held,
        changes[0].1.to_string(),
        "case {:?}: expected the group to hold {} mebibytes, got {held:?}",
        changes[0].0,
        changes[0].1
    );
    let wanted = usize::try_from(changes[0].2).expect("an instance count fits in a usize");
    let reported = instances_until(&router, group, wanted).await;
    assert_eq!(
        reported.len(),
        wanted,
        "case {:?}: {} mebibytes of {per_instance} each need {} instances, got {reported:?}",
        changes[0].0,
        changes[0].1,
        changes[0].2
    );

    let (status, body) = query(
        &router,
        "SetDesiredCapacity",
        &[
            ("AutoScalingGroupName", group),
            ("DesiredCapacity", &changes[1].1.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected the capacity change to be served, got {status}: {body}",
        changes[1].0
    );
    let held = reported_capacity(&router, group).await;
    assert_eq!(
        held,
        changes[1].1.to_string(),
        "case {:?}: expected the group to hold {} mebibytes, got {held:?}",
        changes[1].0,
        changes[1].1
    );
}
