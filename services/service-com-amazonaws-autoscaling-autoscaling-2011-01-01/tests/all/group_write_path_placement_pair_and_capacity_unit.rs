// SPDX-License-Identifier: CC0-1.0

//! Two refusals a group's WRITE paths answer with the service's own sentence: a placement
//! stated in both spellings at once, and a capacity unit outside the ones the service counts
//! in.
//!
//! THE RULES UNDER TEST:
//!
//! 1. PLACEMENT PAIR. `AvailabilityZones` names a group's zones by NAME and
//!    `AvailabilityZoneIds` names the same zones by ID, so the two members are two spellings of
//!    one placement and a request states at most one of them
//!    (`smithy_query(query="doc",shape="CreateAutoScalingGroupType",member="AvailabilityZoneIds")`).
//!    A request naming both is refused with HTTP 400, the `ValidationError` sender fault and
//!    the service's fixed sentence for that mutual exclusion — entirely fixed text, naming
//!    neither the zones it carried nor which member carried them — whichever of the two write
//!    paths it arrives on, and the group is left exactly as it was: a create leaves none behind
//!    and an update changes nothing.
//! 2. CAPACITY UNIT. "The unit of measurement for the value specified for desired capacity …
//!    valid values: `units` | `vcpu` | `memory-mib`"
//!    (`…member="DesiredCapacityType"`): a value outside those three names no unit the service
//!    counts capacity in, and is refused with 400 / `ValidationError` / the service's sentence
//!    for that class, which quotes the submitted value and offers the units it does count in.
//!    Each of the three IS accepted where the rest of the request supports it.
//!
//! The rows span what each rule generalises over: for the pair, how many zones each member
//! names, whether the ids name zones the Region really has, and which write path the request
//! arrives on; for the unit, values that differ from a listed one by case, by spelling, by a
//! neighbouring unit of the same dimension and by naming something else entirely, plus every
//! listed value — including ones this issue never cited.
//!
//! Auto Scaling and Amazon EC2 are mounted on ONE engine and driven over their own wires, so
//! every group here launches from a template the account really holds.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::support::{
    borrowed, create_launch_template, element_body, emulator, group_exists, p, query, tag_value,
    tag_values, xml_unescape, REGION,
};

/// The launch template every group here launches from.
const TEMPLATE: &str = "lt-write-path-refusals";

/// The wire error code of the sender fault both refusals use.
const VALIDATION_ERROR: &str = "ValidationError";

/// The whole sentence a request naming both spellings of one placement is refused with, written
/// out here rather than taken from the implementation — a test re-using that literal would
/// assert nothing.
const BOTH_ZONE_FORMS: &str = "AvailabilityZones and AvailabilityZoneIds can't be used together. \
                               Specify only one of these parameters.";

/// The whole sentence a request naming a capacity unit outside the three is refused with: the
/// submitted value single-quoted, and the units the service offers bare and comma-separated in
/// the order it offers them.
fn invalid_capacity_unit(value: &str) -> String {
    format!("Invalid DesiredCapacityType value '{value}', it should be one of vcpu, memory-mib, units")
}

/// The Availability Zones Amazon EC2 publishes for the signed Region — the catalog a placement
/// is resolved against, read from the service that owns it rather than written out.
fn zones_of_the_region() -> Vec<ec2::AvailabilityZoneRecord> {
    ec2::availability_zones_in_region(REGION)
}

/// The `(code, message)` of a refused awsQuery answer.
fn refusal(body: &str) -> (String, String) {
    (
        tag_value(body, "Code"),
        xml_unescape(&tag_value(body, "Message")),
    )
}

/// The base every create here is built from: the launch source and the group's sizes, with no
/// placement at all — each row states the placement it means.
fn base_create(name: &str) -> Vec<(String, String)> {
    vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", "0"),
        p("DesiredCapacity", "0"),
    ]
}

/// The zones a described group reports, by name.
async fn described_zones(router: &MultiServiceRouter, group: &str) -> Vec<String> {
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
    let zones = element_body(&body, "AvailabilityZones").unwrap_or("");
    tag_values(zones, "member")
}

/// One row of the placement-pair table: the zone names and the zone ids the request carries.
struct PairRow {
    case: &'static str,
    /// How many of the Region's zones the request names BY NAME.
    zone_names: usize,
    /// The zone ids the request names beside them.
    zone_ids: Vec<String>,
}

/// The placement members one row states, in both spellings: the first `zone_names` zones of
/// the Region by NAME, and the row's own ids beside them.
fn placement_params(
    catalog: &[ec2::AvailabilityZoneRecord],
    row: &PairRow,
) -> Vec<(String, String)> {
    let mut params = Vec::new();
    for (position, zone) in catalog.iter().enumerate().take(row.zone_names) {
        params.push(p(
            &format!("AvailabilityZones.member.{}", position + 1),
            zone.zone_name.clone(),
        ));
    }
    for (position, zone_id) in row.zone_ids.iter().enumerate() {
        params.push(p(
            &format!("AvailabilityZoneIds.member.{}", position + 1),
            zone_id.clone(),
        ));
    }
    params
}

/// RULE 1: a request naming both spellings of one placement is refused with the service's fixed
/// sentence, on the create and on the update, and leaves the group exactly as it was.
#[tokio::test]
async fn a_placement_stated_in_both_spellings_is_refused_with_one_sentence() {
    let (router, _engine) = emulator();
    create_launch_template(&router, TEMPLATE).await;
    let catalog = zones_of_the_region();
    assert!(
        catalog.len() >= 2,
        "the Region {REGION} must publish at least two zones for this table"
    );

    // The group an update is taken against, created from ONE spelling so the update has
    // something to leave alone.
    let standing = "asg-pair-standing";
    let standing_zone = catalog[0].zone_name.clone();
    let mut params = base_create(standing);
    params.push(p("AvailabilityZones.member.1", standing_zone.clone()));
    let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "creating the standing group expected 200, got {status}: {body}"
    );

    let rows = [
        PairRow {
            case: "one zone by name beside the id of that same zone",
            zone_names: 1,
            zone_ids: vec![catalog[0].zone_id.clone()],
        },
        PairRow {
            case: "one zone by name beside the id of another zone",
            zone_names: 1,
            zone_ids: vec![catalog[1].zone_id.clone()],
        },
        PairRow {
            case: "two zones by name beside two ids",
            zone_names: 2,
            zone_ids: vec![catalog[0].zone_id.clone(), catalog[1].zone_id.clone()],
        },
        PairRow {
            case: "one zone by name beside an id the Region does not have",
            zone_names: 1,
            zone_ids: vec!["zzz9-az99".to_string()],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        // The CREATE path.
        let group = format!("asg-pair-{index}");
        let mut params = base_create(&group);
        params.extend(placement_params(&catalog, row));
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected the create to be refused, got {status}: {body}",
            row.case
        );
        assert_eq!(
            refusal(&body),
            (VALIDATION_ERROR.to_string(), BOTH_ZONE_FORMS.to_string()),
            "case {:?}: expected the mutual-exclusion refusal, got {body}",
            row.case
        );
        assert!(
            !group_exists(&router, &group).await,
            "case {:?}: a refused create must leave no group behind",
            row.case
        );

        // The UPDATE path, against the standing group.
        let mut params = vec![p("AutoScalingGroupName", standing)];
        params.extend(placement_params(&catalog, row));
        let (status, body) = query(&router, "UpdateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected the update to be refused, got {status}: {body}",
            row.case
        );
        assert_eq!(
            refusal(&body),
            (VALIDATION_ERROR.to_string(), BOTH_ZONE_FORMS.to_string()),
            "case {:?}: expected the update's refusal to state the same sentence, got {body}",
            row.case
        );
        let zones = described_zones(&router, standing).await;
        assert_eq!(
            zones,
            vec![standing_zone.clone()],
            "case {:?}: a refused update must leave the group's placement exactly as it was, got \
             {zones:?}",
            row.case
        );
    }
}

/// Create one group counting its capacity in `unit`, whose mixed instances policy states
/// `InstanceRequirements` — "Amazon EC2 Auto Scaling supports `DesiredCapacityType` for
/// attribute-based instance type selection only" — so each of the three listed units is one
/// this group's configuration supports.
async fn create_with_unit(
    router: &MultiServiceRouter,
    group: &str,
    zone: &str,
    unit: &str,
) -> (u16, String) {
    let params = vec![
        p("AutoScalingGroupName", group),
        p("MinSize", "0"),
        p("MaxSize", "0"),
        p("DesiredCapacity", "0"),
        p("AvailabilityZones.member.1", zone),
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
        p("DesiredCapacityType", unit),
    ];
    query(router, "CreateAutoScalingGroup", &borrowed(&params)).await
}

/// RULE 2: a capacity unit outside the three the service counts in is refused with the
/// service's sentence, quoting the value, on the create and on the update; each listed unit is
/// accepted.
#[tokio::test]
async fn a_capacity_unit_outside_the_listed_three_is_refused_with_the_value_it_named() {
    let (router, _engine) = emulator();
    create_launch_template(&router, TEMPLATE).await;
    let zone = zones_of_the_region()[0].zone_name.clone();

    // (case, the DesiredCapacityType the request states, whether the service accepts it). The
    // accepted rows are the member's own documented value list, including entries this issue
    // never cited.
    let rows: [(&str, &str, bool); 9] = [
        ("the default unit, stated outright", "units", true),
        ("the vCPU unit", "vcpu", true),
        ("the memory unit", "memory-mib", true),
        ("a neighbouring unit of the same dimension", "memory-gib", false),
        ("a unit of no dimension the service counts", "gigabytes", false),
        ("the vCPU unit in upper case", "VCPU", false),
        ("the default unit capitalised", "Units", false),
        ("the memory unit with an underscore", "memory_mib", false),
        ("a unit named by its wire type", "instances", false),
    ];

    for (index, (case, unit, accepted)) in rows.iter().enumerate() {
        let group = format!("asg-unit-{index}");
        let (status, body) = create_with_unit(&router, &group, &zone, unit).await;
        if *accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the unit {unit:?} to be accepted, got {status}: {body}"
            );
            let (_, described) = query(
                &router,
                "DescribeAutoScalingGroups",
                &[("AutoScalingGroupNames.member.1", group.as_str())],
            )
            .await;
            assert_eq!(
                tag_value(&described, "DesiredCapacityType"),
                *unit,
                "case {case:?}: expected the group to report the unit it was created with, got \
                 {described}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected the unit {unit:?} to be refused, got {status}: {body}"
        );
        assert_eq!(
            refusal(&body),
            (VALIDATION_ERROR.to_string(), invalid_capacity_unit(unit)),
            "case {case:?}: expected the unit refusal quoting {unit:?}, got {body}"
        );
        assert!(
            !group_exists(&router, &group).await,
            "case {case:?}: a refused create must leave no group behind"
        );

        // The same sentence on the UPDATE path, against a group that already holds a unit the
        // service counts in.
        let standing = format!("asg-unit-standing-{index}");
        let (status, body) = create_with_unit(&router, &standing, &zone, "vcpu").await;
        assert_eq!(
            status, 200,
            "case {case:?}: creating the standing group expected 200, got {status}: {body}"
        );
        let (status, body) = query(
            &router,
            "UpdateAutoScalingGroup",
            &[
                ("AutoScalingGroupName", standing.as_str()),
                ("DesiredCapacityType", unit),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the update to be refused, got {status}: {body}"
        );
        assert_eq!(
            refusal(&body),
            (VALIDATION_ERROR.to_string(), invalid_capacity_unit(unit)),
            "case {case:?}: expected the update's refusal to quote {unit:?}, got {body}"
        );
        let (_, described) = query(
            &router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", standing.as_str())],
        )
        .await;
        assert_eq!(
            tag_value(&described, "DesiredCapacityType"),
            "vcpu",
            "case {case:?}: a refused update must leave the group's unit as it was, got \
             {described}"
        );
    }
}
