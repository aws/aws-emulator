// SPDX-License-Identifier: CC0-1.0

//! Cover for the placement a request may name on a volume and on a block device, driven over
//! the wire the service actually speaks — `ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness.
//!
//! The rule under test: a member the model documents as reserved for future use decides
//! NOTHING about the resource — a request that names it is served exactly as one that omits
//! it, and no read of the resource reports a value for it. `VolumePlacement`,
//! `VolumePlacementResponse` and both of their members carry that documentation
//! (`smithy_query(query="shape",shape="VolumePlacement,VolumePlacementResponse")`), which is
//! the reading `Volume$SseType` already gets.
//!
//! The rows span what the rule generalises over: which members of the placement a request
//! names (neither, each alone, both), the volume type and size they are named beside, the
//! zone of the Region the volume is created in, and which operation carries the placement —
//! `CreateVolume`'s own member, and the block device mapping a launch creates its volumes
//! from.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, indexed};
use super::volume_lifecycle::{is_volume_id, p, required_iops, zone_name, REGION};

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

/// One row of the launch table: `(case, the Amazon EBS members the mapping names, the device
/// it is mapped at, its size)`.
type LaunchRow = (&'static str, Vec<(&'static str, &'static str)>, &'static str, i64);

/// A placement group id of the form EC2 issues one in: `PlacementGroupId` is a plain string
/// in the model, so what matters here is only that the request names a value of the shape a
/// client would send.
const PLACEMENT_GROUP: &str = "pg-0123456789abcdef0";

/// A second one, so no row's value can be the one the handler happens to carry.
const OTHER_PLACEMENT_GROUP: &str = "pg-00fedcba9876543210";

/// A partition number inside the partitions a partition placement group has.
const PARTITION_NUMBER: &str = "3";

/// An AMI id of the right FORM that this account holds no image for: the launch is still
/// served, and its root device is the one this crate's default image carries — so the mapped
/// data device below is never the root one.
const AMI: &str = "ami-0123456789abcdef0";

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One `action` call signed for the Region the suite works in.
async fn op(router: &MultiServiceRouter, action: &str, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// Assert that `body` reports no placement at all: neither the structure nor either of the two
/// members it is made of.
fn assert_no_placement(case: &str, action: &str, body: &str) {
    for member in ["volumePlacement", "groupId", "partitionNumber"] {
        let reported = elements(body, member);
        assert!(
            reported.is_empty(),
            "case {case:?}: {action} must report no {member}, got {reported:?} in {body}"
        );
    }
}

/// The volume a request names a placement on is created as if it had named none, and neither
/// the create nor a later `DescribeVolumes` reports a placement.
#[tokio::test]
async fn a_created_volume_reports_no_placement_whatever_the_request_names() {
    // (case, the placement parameters the request carries, the volume type, the size, the
    // index of the Region zone it is created in)
    let rows: [(&str, Params, &str, i64, usize); 4] = [
        ("no placement at all", Vec::new(), "gp3", 8, 0),
        (
            "a placement group alone",
            vec![p("VolumePlacement.GroupId", PLACEMENT_GROUP)],
            "gp2",
            20,
            1,
        ),
        (
            "a partition number alone",
            vec![p("VolumePlacement.PartitionNumber", PARTITION_NUMBER)],
            "io2",
            4,
            2,
        ),
        (
            "both members of the placement",
            vec![
                p("VolumePlacement.GroupId", OTHER_PLACEMENT_GROUP),
                p("VolumePlacement.PartitionNumber", "1"),
            ],
            "standard",
            1,
            0,
        ),
    ];

    for (case, placement, volume_type, size, zone_index) in rows {
        let router = emulator();
        let mut params = vec![
            p("AvailabilityZone", zone_name(zone_index)),
            p("VolumeType", volume_type),
            p("Size", size.to_string()),
        ];
        params.extend(required_iops(volume_type));
        params.extend(placement);

        let (status, body) = op(&router, "CreateVolume", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateVolume, got {status} with body {body}"
        );
        let volume_id = element(&body, "volumeId").unwrap_or_default();
        assert!(
            is_volume_id(&volume_id),
            "case {case:?}: expected a minted volume id, got {volume_id:?} in {body}"
        );
        assert_no_placement(case, "CreateVolume", &body);

        let (status, described) =
            op(&router, "DescribeVolumes", &indexed("VolumeId", &[&volume_id])).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeVolumes, got {status} with body \
             {described}"
        );
        assert_eq!(
            element(&described, "size"),
            Some(size.to_string()),
            "case {case:?}: the stored volume must report the size it was created at, got \
             {described}"
        );
        assert_eq!(
            element(&described, "volumeType").as_deref(),
            Some(volume_type),
            "case {case:?}: the stored volume must report the type it was created as, got \
             {described}"
        );
        assert_no_placement(case, "DescribeVolumes", &described);
    }
}

/// The same rule over the other shape that carries a placement: the block device a LAUNCH
/// creates a volume from. The launch is served, it creates the volume it mapped, and no volume
/// of the account reports a placement.
#[tokio::test]
async fn a_volume_a_launch_creates_reports_no_placement_named_on_its_block_device() {
    // (case, the placement members the mapping names, the device it is mapped at, its size)
    let rows: [LaunchRow; 3] = [
        ("a device naming no placement", Vec::new(), "/dev/sdf", 4),
        (
            "a device naming a placement group",
            vec![("VolumePlacement.GroupId", PLACEMENT_GROUP)],
            "/dev/sdg",
            8,
        ),
        (
            "a device naming a group and a partition",
            vec![
                ("VolumePlacement.GroupId", OTHER_PLACEMENT_GROUP),
                ("VolumePlacement.PartitionNumber", PARTITION_NUMBER),
            ],
            "/dev/sdh",
            10,
        ),
    ];

    for (case, placement, device, size) in rows {
        let router = emulator();
        let mut params = vec![
            p("ImageId", AMI),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("BlockDeviceMapping.1.DeviceName", device),
            p("BlockDeviceMapping.1.Ebs.VolumeSize", size.to_string()),
        ];
        for (member, value) in placement {
            params.push(p(&format!("BlockDeviceMapping.1.Ebs.{member}"), value));
        }

        let (status, body) = op(&router, "RunInstances", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from RunInstances, got {status} with body {body}"
        );
        assert!(
            element(&body, "instanceId").is_some(),
            "case {case:?}: the launch must report the instance it created, got {body}"
        );

        let (status, described) = op(&router, "DescribeVolumes", &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeVolumes, got {status} with body \
             {described}"
        );
        let devices = elements(&described, "device");
        assert!(
            devices.iter().any(|reported| reported == device),
            "case {case:?}: the launch must create the volume it mapped at {device}, got \
             {devices:?} in {described}"
        );
        let sizes = elements(&described, "size");
        assert!(
            sizes.iter().any(|reported| reported == &size.to_string()),
            "case {case:?}: the mapped volume must report the size the mapping named, got \
             {sizes:?} in {described}"
        );
        assert_no_placement(case, "DescribeVolumes", &described);
    }
}
