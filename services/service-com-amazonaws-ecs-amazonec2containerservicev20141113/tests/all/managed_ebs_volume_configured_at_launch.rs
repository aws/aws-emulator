// SPDX-License-Identifier: CC0-1.0

//! The Amazon EBS volume an Amazon ECS launch CONFIGURES AT LAUNCH, as Amazon EC2 holds it.
//!
//! RULE: a volume a task definition declares `configuredAtLaunch` is configured by the LAUNCH,
//! matched by name — `Volume$configuredAtLaunch`: "To configure a volume at launch time, use this
//! task definition revision and specify a `volumeConfigurations` object when calling the
//! `CreateService`, `UpdateService`, `RunTask` or `StartTask` APIs", and
//! `RunTaskRequest$volumeConfigurations`: "The `name` of the volume must match the `name` from the
//! task definition". So a launch that carries no configuration for such a volume, or one whose
//! configuration names no such volume, is refused with `InvalidParameterException` and places
//! nothing; and a launch that carries it is launched with a REAL Amazon EBS volume of the account —
//! "one volume created for each task" (`TaskManagedEBSVolumeConfiguration`) — which Amazon EC2's own
//! `DescribeVolumes` resolves, carrying the tags the configuration asked for, attached to the task
//! Amazon ECS created it for (`VolumeAttachment$AssociatedResource` / `InstanceOwningService`), and
//! reported on the task as an `AmazonElasticBlockStorage` attachment whose `details` are the ones
//! `Attachment$details` lists for that type ("`roleArn`, `deleteOnTermination`, `volumeName`,
//! `volumeId`").
//!
//! The volume is Amazon EC2's, so it is read back through that service's own `DescribeVolumes` on
//! the SAME engine that serves Amazon ECS — the Amazon EC2 service is a dependency of this crate,
//! and [`crate::ecs_wire::emulator_with_ec2`] mounts the two the way the production router does — so
//! the id in every assertion is one Amazon EC2 minted rather than one this suite made up, and so is
//! the subnet whose Availability Zone the volume has to be created in.
//!
//! The rows differ along what the rule generalises over: for the refusals, WHAT is missing or
//! unmatched (no configuration at all, an empty list, a configuration naming another volume, one
//! naming a volume the revision does not configure at launch, a managed volume stating neither size
//! nor snapshot, a configuration carrying no `managedEBSVolume`, more configurations than one launch
//! may carry, and each reserved tag key); for the accepted launches, the SIZE, whether the
//! configuration names a volume type at all, how many tags it asks for, whether the revision
//! declares another volume beside the one configured at launch, and how many tasks the one launch
//! places.
//!
//! Member, default and detail sources:
//! `smithy_query(query="shape", shape="com.amazonaws.ecs#Volume")`,
//! `smithy_query(query="shape", shape="com.amazonaws.ecs#TaskManagedEBSVolumeConfiguration")`,
//! `smithy_query(query="shape", shape="com.amazonaws.ecs#EBSTagSpecification")` (the two reserved tag
//! keys), `smithy_query(query="shape", shape="com.amazonaws.ecs#Attachment")` (the `details` list for
//! Elastic Block Storage) and `smithy_query(query="shape", shape="com.amazonaws.ec2#VolumeAttachment")`
//! (what Amazon EC2 reports for a volume attached to an Amazon Web Services-managed resource).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_infrastructure_role, ec2_form, emulator_with_ec2, ok, refusal, xml_element,
    xml_elements, ACCOUNT, SIGNED_REGION,
};

/// The cluster every launch below runs in.
const CLUSTER: &str = "ebsatlaunch";

/// The revision that declares one volume `configuredAtLaunch`, under this name.
const AT_LAUNCH_FAMILY: &str = "ebsatlaunchfamily";
const AT_LAUNCH_VOLUME: &str = "data";

/// The revision that declares a volume the launch does NOT configure (a bind mount host volume),
/// under this name.
const HOST_FAMILY: &str = "ebshostfamily";
const HOST_VOLUME: &str = "scratch";

/// The revision that declares BOTH: a host volume beside the one configured at launch.
const MIXED_FAMILY: &str = "ebsmixedfamily";

/// The image the one container of each family starts from; irrelevant to the rule.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:latest";

/// `Attachment$type` of the volume a launch configured at launch, and the `details` keys that
/// attachment carries — `Attachment$details`: "For Elastic Block Storage, this includes `roleArn`,
/// `deleteOnTermination`, `volumeName`, `volumeId`".
const EBS_ATTACHMENT_TYPE: &str = "AmazonElasticBlockStorage";
const DETAIL_VOLUME_NAME: &str = "volumeName";
const DETAIL_VOLUME_ID: &str = "volumeId";
const DETAIL_ROLE_ARN: &str = "roleArn";
const DETAIL_DELETE_ON_TERMINATION: &str = "deleteOnTermination";

/// The tag keys Amazon ECS applies to the volume itself, which a caller's own tag specification may
/// not use (`EBSTagSpecification$tags`: "`AmazonECSCreated` and `AmazonECSManaged` are reserved tags
/// that can't be used").
const RESERVED_CREATED_TAG: &str = "AmazonECSCreated";
const RESERVED_MANAGED_TAG: &str = "AmazonECSManaged";

/// The service principal Amazon EC2 reports for a volume attached to an Amazon ECS task
/// (`VolumeAttachment$InstanceOwningService`).
const ECS_PRINCIPAL: &str = "ecs.amazonaws.com";

/// The volume type Amazon EC2 creates a volume with when the configuration names none —
/// `CreateVolumeRequest$VolumeType`: "Default: gp2".
const DEFAULT_VOLUME_TYPE: &str = "gp2";

/// The sentence a launch earns for a `configuredAtLaunch` volume it configures nothing for. Amazon
/// ECS words it about the task definition, so the WHOLE sentence is fixed text: it names neither the
/// volume nor the revision, and every row below expects the same one.
const MISSING_CONFIGURATION: &str =
    "Task definition has configuredAtLaunch volume but no volume configuration provided at \
     runtime.";

/// The sentence a launch earns for a managed volume that states neither size nor snapshot:
/// `TaskManagedEBSVolumeConfiguration$sizeInGiB`'s own rule.
const SIZE_REQUIRED: &str = "You must specify either a volume size or a snapshot ID.";

/// The sentence a launch earns for a tag specification using one of the reserved keys:
/// `EBSTagSpecification$tags`'s own rule.
const RESERVED_TAG: &str =
    "AmazonECSCreated and AmazonECSManaged are reserved tags that can't be used.";

/// The sentence a launch earns for more volume configurations than one launch may carry — `Volume`:
/// "only one volume configured at launch is supported" — in this API's wording for a bounded list.
const TOO_MANY_CONFIGURATIONS: &str = "volumeConfigurations can have at most 1 items.";

/// The modelled error every refusal below carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The sentence a LAUNCH earns for a configuration that names no `configuredAtLaunch` volume of the
/// revision it runs — `RunTaskRequest$volumeConfigurations`: "The `name` of the volume must match the
/// `name` from the task definition". Amazon ECS words it to a launch about the PAIR it was given, so
/// the WHOLE sentence is fixed text: it names neither the volume the request asked for nor the
/// revision it was matched against. (The SERVICE calls word the same condition about the name they
/// were given; that sentence is asserted in `crate::service_volume_infrastructure_role` and
/// `crate::request_bound_refusals`.)
const UNMATCHED_CONFIGURATION: &str =
    "Volume configuration provided but no matching configuredAtLaunch volume found in task \
     definition.";

/// The infrastructure role each configuration associates with its volume
/// (`TaskManagedEBSVolumeConfiguration$roleArn`, which is required), created in this account's own
/// IAM records by [`seed_ecs`]: Amazon ECS resolves that reference against them while it answers
/// the launch.
const INFRASTRUCTURE_ROLE: &str = "ecsInfrastructureRole";

fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{INFRASTRUCTURE_ROLE}")
}

/// The zone the one subnet below is in, which is where every volume of a task placed into it has to
/// be created.
fn zone() -> String {
    format!("{SIGNED_REGION}a")
}

/// The subnet every launch below places its task in, minted by Amazon EC2 itself so the zone the
/// volume is created in is one that service holds.
async fn ec2_subnet(router: &MultiServiceRouter, case: &str) -> String {
    let vpc = xml_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", "10.90.0.0/16")], case).await,
        "vpcId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: expected the VPC Amazon EC2 minted"));
    let zone = zone();
    xml_element(
        &ec2_form(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.90.1.0/24"),
                ("AvailabilityZone", zone.as_str()),
            ],
            case,
        )
        .await,
        "subnetId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: expected the subnet Amazon EC2 minted"))
}

/// Create the cluster, the infrastructure role every configuration names, and register the three
/// revisions the rows launch: one declaring a volume `configuredAtLaunch`, one declaring a host
/// volume instead, and one declaring both.
async fn seed_ecs(router: &MultiServiceRouter) {
    create_infrastructure_role(router, INFRASTRUCTURE_ROLE, "setup").await;
    ok(
        router,
        "CreateCluster",
        json!({ "clusterName": CLUSTER }),
        "setup",
    )
    .await;
    let container = json!({ "name": "app", "image": IMAGE, "memory": 128 });
    for (family, volumes) in [
        (
            AT_LAUNCH_FAMILY,
            json!([{ "name": AT_LAUNCH_VOLUME, "configuredAtLaunch": true }]),
        ),
        (HOST_FAMILY, json!([{ "name": HOST_VOLUME, "host": {} }])),
        (
            MIXED_FAMILY,
            json!([
                { "name": HOST_VOLUME, "host": {} },
                { "name": AT_LAUNCH_VOLUME, "configuredAtLaunch": true },
            ]),
        ),
    ] {
        ok(
            router,
            "RegisterTaskDefinition",
            json!({
                "family": family,
                "networkMode": "awsvpc",
                "requiresCompatibilities": ["FARGATE"],
                "cpu": "256",
                "memory": "512",
                "volumes": volumes,
                "containerDefinitions": [container],
            }),
            "setup",
        )
        .await;
    }
}

/// The `RunTask` body a row sends: a Fargate placement into `subnet`, carrying
/// `volume_configurations` when the row names any.
fn run_task_body(
    family: &str,
    subnet: &str,
    volume_configurations: Option<Value>,
    count: u32,
) -> Value {
    let mut body = json!({
        "cluster": CLUSTER,
        "taskDefinition": family,
        "launchType": "FARGATE",
        "count": count,
        "networkConfiguration": { "awsvpcConfiguration": { "subnets": [subnet] } },
    });
    if let Some(configurations) = volume_configurations {
        body["volumeConfigurations"] = configurations;
    }
    body
}

/// One managed-volume configuration, carrying only the members the row names.
fn managed_volume(
    name: &str,
    size_in_gib: Option<u32>,
    volume_type: Option<&str>,
    tags: &[(&str, &str)],
) -> Value {
    let mut managed = json!({ "roleArn": role_arn() });
    if let Some(size) = size_in_gib {
        managed["sizeInGiB"] = json!(size);
    }
    if let Some(volume_type) = volume_type {
        managed["volumeType"] = json!(volume_type);
    }
    if !tags.is_empty() {
        managed["tagSpecifications"] = json!([{
            "resourceType": "volume",
            "tags": tags
                .iter()
                .map(|(key, value)| json!({ "key": key, "value": value }))
                .collect::<Vec<Value>>(),
        }]);
    }
    json!([{ "name": name, "managedEBSVolume": managed }])
}

/// The `<item>` entries of one `ec2Query` list: an ec2Query list wraps each entry in `<item>`, so a
/// read scoped to one entry of a multi-entry answer reads that entry's own elements rather than the
/// first element of that name anywhere in the answer.
pub(crate) fn items_of(xml: &str) -> Vec<&str> {
    xml.split("<item")
        .skip(1)
        .filter_map(|block| block.split_once('>'))
        .filter_map(|(_, body)| body.split("</item>").next())
        .collect()
}

/// The `DescribeVolumes` answer for the volumes carrying the tag `key`=`value`.
async fn volumes_tagged(
    router: &MultiServiceRouter,
    key: &str,
    value: &str,
    case: &str,
) -> String {
    let filter = format!("tag:{key}");
    ec2_form(
        router,
        "DescribeVolumes",
        &[
            ("Filter.1.Name", filter.as_str()),
            ("Filter.1.Value.1", value),
        ],
        case,
    )
    .await
}

/// The `DescribeVolumes` answer for ONE volume, which is what every per-volume assertion reads: the
/// volume list's own `<item>`s carry further `<item>`s (the volume's tags, its attachments), so a
/// flat reader cannot scope a read to one entry of a multi-volume answer — asking for one volume at a
/// time is what makes each read unambiguous.
async fn describe_volume(router: &MultiServiceRouter, volume_id: &str, case: &str) -> String {
    ec2_form(router, "DescribeVolumes", &[("VolumeId.1", volume_id)], case).await
}

/// How many volumes a `DescribeVolumes` answer reports: `Volume$CreateTime` is a member of the volume
/// itself and of nothing nested inside it (an attachment carries `attachTime`), so counting it counts
/// the entries of the list.
fn reported_volumes(answer: &str) -> usize {
    xml_elements(answer, "createTime").len()
}

/// The volume ids a `DescribeVolumes` answer names, deduplicated: each volume reports its own id, and
/// each attachment of it repeats that same id.
fn reported_volume_ids(answer: &str) -> Vec<String> {
    let mut ids = xml_elements(answer, "volumeId");
    ids.sort();
    ids.dedup();
    ids
}

/// The tags one volume's answer carries, as key/value pairs. The `tagSet` holds flat
/// `<item><key/><value/></item>` entries, so the entries are read off that block alone.
fn volume_tags(answer: &str) -> Vec<(String, String)> {
    let Some(tag_set) = xml_element(answer, "tagSet") else {
        return Vec::new();
    };
    items_of(&tag_set)
        .into_iter()
        .filter_map(|tag| {
            let key = xml_elements(tag, "key").into_iter().next()?;
            let value = xml_elements(tag, "value").into_iter().next()?;
            Some((key, value))
        })
        .collect()
}

/// The `details` of a task attachment, as the key/value pairs a client reads them as.
fn details_of(attachment: &Value) -> Vec<(String, String)> {
    attachment["details"]
        .as_array()
        .map(|details| {
            details
                .iter()
                .map(|detail| {
                    (
                        detail["name"].as_str().unwrap_or_default().to_string(),
                        detail["value"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The value the attachment's `details` entry named `name` carries.
fn detail(attachment: &Value, name: &str) -> Option<String> {
    details_of(attachment)
        .into_iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

/// The `AmazonElasticBlockStorage` attachments of one task view.
fn ebs_attachments(task: &Value) -> Vec<Value> {
    task["attachments"]
        .as_array()
        .map(|attachments| {
            attachments
                .iter()
                .filter(|attachment| attachment["type"].as_str() == Some(EBS_ATTACHMENT_TYPE))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// The tasks `DescribeTasks` reports for `task_arns`.
async fn describe_tasks(
    router: &MultiServiceRouter,
    task_arns: &[String],
    case: &str,
) -> Vec<Value> {
    let read = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": task_arns }),
        case,
    )
    .await;
    read["tasks"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn a_launch_that_does_not_configure_its_at_launch_volume_is_refused() {
    let router = emulator_with_ec2();
    let subnet = ec2_subnet(&router, "setup").await;
    seed_ecs(&router).await;

    // (case, the revision it runs, the `volumeConfigurations` it carries, the sentence)
    let rows: Vec<(&str, &str, Option<Value>, String)> = vec![
        (
            "no volumeConfigurations at all",
            AT_LAUNCH_FAMILY,
            None,
            MISSING_CONFIGURATION.to_string(),
        ),
        (
            "an empty volumeConfigurations list",
            AT_LAUNCH_FAMILY,
            Some(json!([])),
            MISSING_CONFIGURATION.to_string(),
        ),
        (
            "a configuration naming another volume",
            AT_LAUNCH_FAMILY,
            Some(managed_volume("other", Some(4), None, &[])),
            MISSING_CONFIGURATION.to_string(),
        ),
        (
            "a configuration for a revision whose volume is not configured at launch",
            HOST_FAMILY,
            Some(managed_volume(HOST_VOLUME, Some(4), None, &[])),
            UNMATCHED_CONFIGURATION.to_string(),
        ),
        (
            "a configuration naming the host volume of the mixed revision",
            MIXED_FAMILY,
            Some(managed_volume(HOST_VOLUME, Some(4), None, &[])),
            // The volume the revision DID configure at launch is unconfigured either way, and
            // that is the first thing the launch is refused for.
            MISSING_CONFIGURATION.to_string(),
        ),
        (
            "a managed volume with neither a size nor a snapshot",
            AT_LAUNCH_FAMILY,
            Some(managed_volume(AT_LAUNCH_VOLUME, None, None, &[])),
            SIZE_REQUIRED.to_string(),
        ),
        (
            "a configuration carrying no managedEBSVolume at all",
            AT_LAUNCH_FAMILY,
            Some(json!([{ "name": AT_LAUNCH_VOLUME }])),
            MISSING_CONFIGURATION.to_string(),
        ),
        (
            "more configurations than one launch may carry",
            AT_LAUNCH_FAMILY,
            Some(json!([
                managed_volume(AT_LAUNCH_VOLUME, Some(4), None, &[])[0].clone(),
                managed_volume("other", Some(4), None, &[])[0].clone(),
            ])),
            TOO_MANY_CONFIGURATIONS.to_string(),
        ),
        (
            "a tag specification using the reserved AmazonECSCreated key",
            AT_LAUNCH_FAMILY,
            Some(managed_volume(
                AT_LAUNCH_VOLUME,
                Some(4),
                None,
                &[(RESERVED_CREATED_TAG, "mine")],
            )),
            RESERVED_TAG.to_string(),
        ),
        (
            "a tag specification using the reserved AmazonECSManaged key",
            AT_LAUNCH_FAMILY,
            Some(managed_volume(
                AT_LAUNCH_VOLUME,
                Some(4),
                None,
                &[("Owner", "me"), (RESERVED_MANAGED_TAG, "true")],
            )),
            RESERVED_TAG.to_string(),
        ),
    ];

    for (case, family, configurations, expected) in rows {
        let (code, message) = refusal(
            &router,
            "RunTask",
            run_task_body(family, &subnet, configurations, 1),
            case,
        )
        .await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case:?}: expected an {INVALID_PARAMETER}, got {code:?} with {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal {expected:?}, got {message:?}"
        );
    }

    // A refused launch places NOTHING: no task of the cluster, and no volume in the account.
    let case = "the refused launches";
    let listed = ok(&router, "ListTasks", json!({ "cluster": CLUSTER }), case).await;
    assert!(
        listed["taskArns"]
            .as_array()
            .is_none_or(|arns| arns.is_empty()),
        "case {case:?}: a refused launch must place no task, got {listed}"
    );
    let volumes = ec2_form(&router, "DescribeVolumes", &[], case).await;
    assert!(
        xml_elements(&volumes, "volumeId").is_empty(),
        "case {case:?}: a refused launch must create no volume, got {volumes}"
    );
}

/// One accepted row: what the launch configures, and what the account must then hold.
struct AcceptedCase {
    name: &'static str,
    /// The revision the row launches — the one that declares only the at-launch volume, or the one
    /// that declares a host volume beside it.
    family: &'static str,
    /// The size the configuration asks for.
    size_in_gib: u32,
    /// The volume type it asks for, or `None` to take Amazon EC2's own default.
    volume_type: Option<&'static str>,
    /// The type every created volume must then report.
    expected_volume_type: &'static str,
    /// The tags the configuration asks for, beside the unique one every row carries.
    extra_tags: &'static [(&'static str, &'static str)],
    /// How many tasks the launch places — "one volume created for each task".
    count: u32,
}

/// The rows: they differ along the size, whether the configuration names a volume type at all, how
/// many tags it asks for, whether the revision declares another volume beside the one configured at
/// launch, and how many tasks the one launch places.
fn accepted_cases() -> Vec<AcceptedCase> {
    vec![
        AcceptedCase {
            name: "one task, the default volume type, one tag",
            family: AT_LAUNCH_FAMILY,
            size_in_gib: 1,
            volume_type: None,
            expected_volume_type: DEFAULT_VOLUME_TYPE,
            extra_tags: &[],
            count: 1,
        },
        AcceptedCase {
            name: "one task, a gp3 volume, two tags",
            family: AT_LAUNCH_FAMILY,
            size_in_gib: 10,
            volume_type: Some("gp3"),
            expected_volume_type: "gp3",
            extra_tags: &[("Owner", "me")],
            count: 1,
        },
        AcceptedCase {
            name: "one task, an st1 volume at its smallest published size",
            family: AT_LAUNCH_FAMILY,
            // `TaskManagedEBSVolumeConfiguration$sizeInGiB`: "st1 and sc1: 125-16,384".
            size_in_gib: 125,
            volume_type: Some("st1"),
            expected_volume_type: "st1",
            extra_tags: &[],
            count: 1,
        },
        AcceptedCase {
            name: "a revision declaring a host volume beside the one configured at launch",
            family: MIXED_FAMILY,
            size_in_gib: 2,
            volume_type: None,
            expected_volume_type: DEFAULT_VOLUME_TYPE,
            extra_tags: &[],
            count: 1,
        },
        AcceptedCase {
            name: "two tasks of one launch, one volume each",
            family: AT_LAUNCH_FAMILY,
            size_in_gib: 3,
            volume_type: None,
            expected_volume_type: DEFAULT_VOLUME_TYPE,
            extra_tags: &[],
            count: 2,
        },
    ]
}

#[tokio::test]
async fn a_configured_at_launch_volume_is_created_in_ec2_and_attached_to_its_task() {
    let router = emulator_with_ec2();
    let subnet = ec2_subnet(&router, "setup").await;
    seed_ecs(&router).await;

    for (index, test) in accepted_cases().iter().enumerate() {
        let case = test.name;
        // The tag this row finds its own volumes by, which is also what proves the configuration's
        // tags reached the volume Amazon EC2 holds.
        let run_tag = format!("ebsrun{index}");
        let mut tags: Vec<(&str, &str)> = vec![("Run", run_tag.as_str())];
        tags.extend_from_slice(test.extra_tags);
        let launched = ok(
            &router,
            "RunTask",
            run_task_body(
                test.family,
                &subnet,
                Some(managed_volume(
                    AT_LAUNCH_VOLUME,
                    Some(test.size_in_gib),
                    test.volume_type,
                    &tags,
                )),
                test.count,
            ),
            case,
        )
        .await;
        let placed = launched["tasks"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            placed.len(),
            test.count as usize,
            "case {case:?}: expected {} task(s) placed, got {launched}",
            test.count
        );
        let task_arns: Vec<String> = placed
            .iter()
            .map(|task| task["taskArn"].as_str().unwrap_or_default().to_string())
            .collect();

        // Each task reports ONE Elastic Block Storage attachment, carrying the details the member's
        // own doc lists for that type — the volume id among them, so a client can resolve the volume
        // the task runs with.
        let described = describe_tasks(&router, &task_arns, case).await;
        assert_eq!(
            described.len(),
            test.count as usize,
            "case {case:?}: expected every placed task to be described, got {described:?}"
        );
        let mut attached_volume_ids = Vec::new();
        for task in &described {
            let attachments = ebs_attachments(task);
            assert_eq!(
                attachments.len(),
                1,
                "case {case:?}: expected one {EBS_ATTACHMENT_TYPE} attachment, got {task}"
            );
            let attachment = &attachments[0];
            assert_eq!(
                detail(attachment, DETAIL_VOLUME_NAME),
                Some(AT_LAUNCH_VOLUME.to_string()),
                "case {case:?}: expected the attachment to name the volume of the task \
                 definition, got {:?}",
                details_of(attachment)
            );
            assert_eq!(
                detail(attachment, DETAIL_ROLE_ARN),
                Some(role_arn()),
                "case {case:?}: expected the attachment to carry the configuration's role, got \
                 {:?}",
                details_of(attachment)
            );
            assert_eq!(
                detail(attachment, DETAIL_DELETE_ON_TERMINATION),
                Some("true".to_string()),
                "case {case:?}: a configuration stating no termination policy takes the \
                 documented default, got {:?}",
                details_of(attachment)
            );
            let volume_id = detail(attachment, DETAIL_VOLUME_ID).unwrap_or_default();
            assert!(
                volume_id.starts_with("vol-"),
                "case {case:?}: expected the attachment to name the EBS volume Amazon EC2 minted, \
                 got {:?}",
                details_of(attachment)
            );
            attached_volume_ids.push(volume_id);
        }
        attached_volume_ids.sort();
        attached_volume_ids.dedup();
        assert_eq!(
            attached_volume_ids.len(),
            test.count as usize,
            "case {case:?}: one volume is created for each task, got {attached_volume_ids:?}"
        );

        // And the volumes the account holds under this row's tag are exactly those: Amazon EC2's own
        // DescribeVolumes resolves the ids the tasks report, with the configuration the launch asked
        // for.
        let held = volumes_tagged(&router, "Run", &run_tag, case).await;
        assert_eq!(
            reported_volumes(&held),
            test.count as usize,
            "case {case:?}: expected {} volume(s) tagged {run_tag:?}, got {held}",
            test.count
        );
        assert_eq!(
            reported_volume_ids(&held),
            attached_volume_ids,
            "case {case:?}: the volumes Amazon EC2 holds are the ones the tasks are attached to, \
             got {held}"
        );
        for volume_id in &attached_volume_ids {
            let item = describe_volume(&router, volume_id, case).await;
            assert_eq!(
                xml_elements(&item, "size").into_iter().next(),
                Some(test.size_in_gib.to_string()),
                "case {case:?}: expected a volume of {} GiB, got {item}",
                test.size_in_gib
            );
            assert_eq!(
                xml_elements(&item, "volumeType").into_iter().next(),
                Some(test.expected_volume_type.to_string()),
                "case {case:?}: expected a {} volume, got {item}",
                test.expected_volume_type
            );
            assert_eq!(
                xml_elements(&item, "availabilityZone").into_iter().next(),
                Some(zone()),
                "case {case:?}: a task's volume is created in the zone the task runs in, got {item}"
            );
            // The caller's tags, and the two Amazon ECS applies itself.
            let carried = volume_tags(&item);
            for (key, value) in &tags {
                assert!(
                    carried
                        .iter()
                        .any(|(held_key, held_value)| held_key == key && held_value == value),
                    "case {case:?}: expected the tag {key}={value} on the volume, got {carried:?}"
                );
            }
            assert_eq!(
                carried
                    .iter()
                    .find(|(key, _)| key == RESERVED_MANAGED_TAG)
                    .map(|(_, value)| value.as_str()),
                Some("true"),
                "case {case:?}: expected the service-managed marker on the volume, got {carried:?}"
            );
            let created_for = carried
                .iter()
                .find(|(key, _)| key == RESERVED_CREATED_TAG)
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            assert!(
                task_arns.contains(&created_for),
                "case {case:?}: expected the volume to be tagged with the task that created it, \
                 got {carried:?}"
            );
            // Amazon EC2 reports it attached to that task rather than to an instance: "if the
            // volume is attached to an Amazon Web Services-managed resource, this parameter returns
            // null" of `InstanceId` and `Device`.
            let attachment = xml_element(&item, "attachmentSet").unwrap_or_default();
            let attachment_items = items_of(&attachment);
            assert_eq!(
                attachment_items.len(),
                1,
                "case {case:?}: expected the volume to report one attachment, got {item}"
            );
            let associated = xml_elements(attachment_items[0], "associatedResource")
                .into_iter()
                .next()
                .unwrap_or_default();
            assert!(
                task_arns.contains(&associated),
                "case {case:?}: expected the attachment to name the task it was created for, got \
                 {item}"
            );
            assert_eq!(
                xml_elements(attachment_items[0], "instanceOwningService")
                    .into_iter()
                    .next(),
                Some(ECS_PRINCIPAL.to_string()),
                "case {case:?}: expected the owning service principal, got {item}"
            );
            assert_eq!(
                xml_element(attachment_items[0], "instanceId"),
                None,
                "case {case:?}: a volume attached to a managed resource reports no instance, got \
                 {item}"
            );
            assert_eq!(
                xml_element(attachment_items[0], "device"),
                None,
                "case {case:?}: a volume attached to a managed resource reports no device, got \
                 {item}"
            );
        }
    }
}
