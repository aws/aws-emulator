// SPDX-License-Identifier: CC0-1.0

//! The wire harness the suites in this target share.
//!
//! Every call goes through the same `MultiServiceRouter::dispatch` the emulator's front
//! door uses: `POST /` with `X-Amz-Target: <Prefix>.<Operation>` and an `awsJson` body.
//! Nothing here reaches into the state struct, so what a suite built on it proves is what a
//! client sees — and one definition of the dispatch shape means no two suites can drift
//! apart on the header set or the routing credential.
//!
//! Compute Optimizer does not stand alone: an Amazon ECS service recommendation is computed
//! over the ECS service the ECS emulator holds and the `AWS/ECS` utilization the CloudWatch
//! emulator holds, so [`emulator_with_analysed_services`] mounts all three on ONE engine —
//! exactly what `core/router` assembles. An Amazon Aurora or RDS database recommendation is
//! computed the same way over the DB instances the Amazon RDS emulator holds and the
//! `AWS/RDS` utilization published for them, which is what
//! [`emulator_with_analysed_databases`] mounts. An Amazon EBS volume recommendation is
//! computed over the volumes the Amazon EC2 emulator holds and the `AWS/EBS` utilization
//! published for them, so every emulator here starts with the account's own volumes in that
//! store ([`register_analysed_volumes`]) — and [`emulator_with_volume_inventory`] starts with
//! none, for a suite that creates one over Amazon EC2's own wire. Amazon S3 is mounted by
//! every emulator here for the same reason: a recommendations export is written into a bucket
//! of the one object store this emulator holds, so an export suite CREATES its destination
//! bucket over S3's own wire ([`create_bucket`]) and reads the exported objects back over it
//! ([`get_object`]).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::ops::types::RESOURCE_TYPE_VALUES;
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    service_state, EBS_METRIC_NAMESPACE, EBS_VOLUME_DIMENSION, EXPORT_JOB_STEP,
    JOB_STATUS_COMPLETE, JOB_STATUS_FAILED, MAX_REQUESTED_IDENTIFIERS, METRIC_STATISTIC_MAXIMUM,
    MemberAccountEnrollment, RESOURCE_TYPE_AUTO_SCALING_GROUP, SCOPE_ACCOUNT_ID,
    SCOPE_RESOURCE_ARN, ANALYSIS_DELAY,
};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The one account this service answers for, and so the account that owns every resource
/// the suites name: this emulator presents exactly ONE standalone account
/// (`engine::emulator_account_id`) and records no organization, so a request naming another
/// account's resource — in `accountIds`, in a resource ARN, or in an `AccountId` scope — is
/// refused rather than answered. A `Scope` of `AccountId` must be a 12-digit account id
/// (the model's `Scope$value` doc), and an account-level preference applies to the resources
/// of that account.
pub(crate) const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// An EC2 instance ARN — one of the two ARN forms the preference API accepts.
pub(crate) fn instance_arn(instance_id: &str) -> String {
    format!("arn:aws:ec2:us-east-1:{ACCOUNT}:instance/{instance_id}")
}

/// An Auto Scaling group ARN — the other accepted form.
pub(crate) fn auto_scaling_group_arn(name: &str) -> String {
    format!(
        "arn:aws:autoscaling:us-east-1:{ACCOUNT}:autoScalingGroup:\
         12345678-1234-1234-1234-123456789012:autoScalingGroupName/{name}"
    )
}

/// The region every request in these suites signs for; every ARN the ECS emulator mints
/// carries it, because the SigV4 credential scope is what names a request's region.
pub(crate) const REGION: &str = "us-east-1";

/// One emulator: one engine, one shared store, reached only over HTTP.
pub(crate) fn emulator() -> MultiServiceRouter {
    emulator_with_engine().0
}

/// The same emulator, with the engine it was built on — for a suite that has to RECORD
/// analysis output (an idle resource recommendation, say) that no operation of this API
/// creates, and then read it back over the wire like any client.
pub(crate) fn emulator_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    register_analysed_volumes(&engine);
    record_analysed_instances(&engine, &analysed_instance_inventory());
    record_licensed_instances(&engine, &licensed_instance_inventory());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    // AWS Lambda, so a suite can create the functions a Lambda function recommendation is
    // computed over the way a client does ([`register_analysed_functions`]).
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// Compute Optimizer, Amazon EC2 and CloudWatch over ONE engine, with NO volume of the
/// account's own: the emulator a suite needs to CREATE an Amazon EBS volume over Amazon EC2's
/// own wire and publish the `AWS/EBS` utilization its recommendation is computed from.
///
/// Every other emulator here starts with the account's analysed volumes already in the Amazon
/// EC2 store ([`register_analysed_volumes`]); this one starts with none, so a suite can drive
/// the whole path from "the account owns no volume" to "it owns this one".
pub(crate) fn emulator_with_volume_inventory() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>)
{
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_ec2_amazonec2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// One Amazon EC2 call at the endpoint of `region`: an `ec2Query` `POST /` whose body carries
/// the `Action`, the API `Version` and the request's parameters, as an SDK sends one. EC2
/// answers XML, so the body comes back as the document text.
pub(crate) async fn call_ec2_in(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://ec2.{region}.amazonaws.com/"))
        .header("content-type", "application/x-www-form-urlencoded")
        // The SigV4 credential scope is what routes a request to its service, and the region
        // it names is the regional endpoint the request addressed.
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{region}/ec2/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(Bytes::from(body))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// The Amazon EC2 API version a client sends in an `ec2Query` body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The text of the first `<tag>` element of an `awsQuery` or `ec2Query` response document,
/// and the empty string where the document carries none.
///
/// The ONE reader the suites that drive another emulated service over a query protocol share:
/// those services answer XML, and what a suite needs out of the answer is one element — the id
/// a create minted, the identifier a describe reports back.
pub(crate) fn element(document: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let Some(start) = document.find(&open).map(|at| at + open.len()) else {
        return String::new();
    };
    let rest = &document[start..];
    let Some(end) = rest.find(&close) else {
        return String::new();
    };
    rest[..end].to_string()
}

/// Compute Optimizer, Amazon ECS and CloudWatch over ONE engine: the emulator a suite needs
/// to drive a recommendation that is computed over another service's resources and the
/// utilization published for them.
pub(crate) fn emulator_with_analysed_services() -> MultiServiceRouter {
    emulator_with_analysed_services_and_engine().0
}

/// The subnet the analysed ECS services are placed in ([`ANALYSED_SUBNET`]), and the VPC it
/// is in, in the account's own Amazon EC2 store.
///
/// An ECS service of the `awsvpc` network mode — which a Fargate service is — is placed in
/// subnets Amazon ECS RESOLVES against Amazon VPC's records before it creates the service,
/// so a suite that creates one has to hold the subnet its placement names. The records are
/// the modelled shapes that service reports.
fn register_analysed_network(engine: &engine::InMemoryEngine) {
    use service_com_amazonaws_ec2_amazonec2 as ec2;

    let ec2_state = ec2::state::service_state(engine)
        .expect("the in-memory engine carries the account's Amazon EC2 store");
    let mut store = ec2_state.lock();
    store.vpcs.insert(
        ANALYSED_VPC.to_string(),
        ec2::ops::types::Vpc {
            vpc_id: Some(ANALYSED_VPC.to_string()),
            cidr_block: Some("10.0.0.0/16".to_string()),
            state: Some(ec2::state::VPC_STATE_AVAILABLE.to_string()),
            ..Default::default()
        },
    );
    store.subnets.insert(
        ANALYSED_SUBNET.to_string(),
        ec2::ops::types::Subnet {
            subnet_id: Some(ANALYSED_SUBNET.to_string()),
            vpc_id: Some(ANALYSED_VPC.to_string()),
            cidr_block: Some("10.0.0.0/24".to_string()),
            availability_zone: Some(format!("{REGION}a")),
            state: Some(ec2::state::SUBNET_STATE_AVAILABLE.to_string()),
            ..Default::default()
        },
    );
}

/// The subnet every analysed ECS service below is placed in.
pub(crate) const ANALYSED_SUBNET: &str = "subnet-0123456789abcdef0";

/// The VPC [`ANALYSED_SUBNET`] is in.
const ANALYSED_VPC: &str = "vpc-0123456789abcdef0";

/// The Availability Zone the analysed Amazon EBS volumes are in, and so the Region they are
/// reported at: a volume belongs to ONE Region, the one its zone is in.
const ANALYSED_VOLUME_ZONE: &str = "us-east-1a";

/// The period one seeded `AWS/EBS` datapoint covers, in seconds — the default
/// `StorageResolution` [`seed_cloudwatch_series`] publishes under. Amazon EBS publishes its
/// ops and bytes metrics as COUNTS over the datapoint's period, so a per-second rate is
/// published as that rate times this span.
const EBS_METRIC_PERIOD_SECS: f64 = 60.0;

/// Bytes in a MiB: the `VolumeRead/WriteBytes` series are bytes and a volume's throughput is
/// MiB per second. The crate's own figure, so a suite and the analysis cannot differ on it.
pub(crate) use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::BYTES_PER_MIB;

/// One interval of demand observed on a seeded volume: how long before now it was observed,
/// and the per-second read and write rates observed in it.
struct VolumeDemand {
    days_ago: f64,
    read_ops: f64,
    write_ops: f64,
    read_mib: f64,
    write_mib: f64,
}

/// One Amazon EBS volume of the account's own Amazon EC2 inventory, with the demand observed
/// on it.
struct AnalysedVolume {
    volume_id: &'static str,
    volume_type: &'static str,
    size: i32,
    /// The `Iops` and `Throughput` provisioned on it, for the types that provision them.
    iops: Option<i32>,
    /// See [`AnalysedVolume::iops`].
    throughput: Option<i32>,
    tags: &'static [(&'static str, &'static str)],
    /// The device an instance holds this volume at, when one does — a root device name makes
    /// it that instance's root volume.
    attached_at: Option<&'static str>,
    demand: Vec<VolumeDemand>,
}

/// The Amazon EBS volumes the account owns while these suites run, and the `AWS/EBS`
/// utilization published for each.
///
/// A volume recommendation is computed over the volumes AMAZON EC2 holds for the account and
/// the utilization published for them, so a suite that reads one holds both: the volumes go
/// into Amazon EC2's own volume store and the series into the CloudWatch metric store, exactly
/// as the analysed ECS services and DB instances of this crate's other suites are held by the
/// services that own them.
///
/// The set spans the cases a volume recommendation distinguishes: a previous-generation volume
/// whose demand fits its capacity (cheaper on gp3), a gp3 volume whose demand outruns its
/// provisioned IOPS (needs more performance), a heavily over-provisioned Provisioned IOPS
/// volume whose peak demand arrived outside the default look-back period, and a gp3 volume
/// already provisioned for its workload.
fn analysed_volumes() -> Vec<AnalysedVolume> {
    vec![
        // gp2, 500 GiB: 3 IOPS per GiB of baseline (1,500) with a 3,000 IOPS burst and 250
        // MiB/s of throughput. Its peak fits that comfortably, so the gp3 option carries the
        // same workload for less money. An instance boots from it.
        AnalysedVolume {
            volume_id: "vol-0a1b2c3d4e5f60001",
            volume_type: "gp2",
            size: 500,
            iops: None,
            throughput: None,
            tags: &[("Owner", "TeamA")],
            attached_at: Some("/dev/xvda"),
            demand: vec![
                VolumeDemand {
                    days_ago: 0.0,
                    read_ops: 300.0,
                    write_ops: 400.0,
                    read_mib: 20.0,
                    write_mib: 25.0,
                },
                VolumeDemand {
                    days_ago: 3.0,
                    read_ops: 450.0,
                    write_ops: 450.0,
                    read_mib: 30.0,
                    write_mib: 30.0,
                },
                VolumeDemand {
                    days_ago: 40.0,
                    read_ops: 200.0,
                    write_ops: 150.0,
                    read_mib: 10.0,
                    write_mib: 8.0,
                },
            ],
        },
        // gp3, 100 GiB at its included performance, driven past it: the option has to
        // provision more IOPS and more throughput, which costs MORE than the volume costs
        // today — a recommendation is not always a saving.
        AnalysedVolume {
            volume_id: "vol-0a1b2c3d4e5f60002",
            volume_type: "gp3",
            size: 100,
            iops: Some(3_000),
            throughput: Some(125),
            tags: &[("Owner", "TeamB")],
            // Amazon EBS publishes a volume's utilization while the volume is attached to a
            // running instance, so a volume these suites observe demand on is one an instance
            // holds — at a DATA device, which is what keeps it no instance's root volume.
            attached_at: Some("/dev/sdf"),
            demand: vec![
                VolumeDemand {
                    days_ago: 0.0,
                    read_ops: 2_400.0,
                    write_ops: 2_400.0,
                    read_mib: 60.0,
                    write_mib: 60.0,
                },
                VolumeDemand {
                    days_ago: 10.0,
                    read_ops: 1_000.0,
                    write_ops: 900.0,
                    read_mib: 40.0,
                    write_mib: 30.0,
                },
            ],
        },
        // io1, 200 GiB with 8,000 provisioned IOPS: far more than the workload asks for, and
        // its heaviest day falls OUTSIDE the default look-back period, so a longer look-back
        // preference changes the option this volume gets.
        AnalysedVolume {
            volume_id: "vol-0a1b2c3d4e5f60003",
            volume_type: "io1",
            size: 200,
            iops: Some(8_000),
            throughput: None,
            tags: &[("Owner", "TeamB"), ("Environment", "production")],
            // See the volume above: a volume demand was observed on is an attached volume.
            attached_at: Some("/dev/sdg"),
            demand: vec![
                VolumeDemand {
                    days_ago: 1.0,
                    read_ops: 600.0,
                    write_ops: 600.0,
                    read_mib: 30.0,
                    write_mib: 20.0,
                },
                VolumeDemand {
                    days_ago: 50.0,
                    read_ops: 1_500.0,
                    write_ops: 1_500.0,
                    read_mib: 100.0,
                    write_mib: 60.0,
                },
            ],
        },
        // gp3, 50 GiB, already provisioned for its workload, and carrying no tag at all.
        AnalysedVolume {
            volume_id: "vol-0a1b2c3d4e5f60004",
            volume_type: "gp3",
            size: 50,
            iops: Some(3_000),
            throughput: Some(125),
            tags: &[],
            // See the volumes above: a volume demand was observed on is an attached volume.
            attached_at: Some("/dev/sdh"),
            demand: vec![VolumeDemand {
                days_ago: 0.0,
                read_ops: 700.0,
                write_ops: 800.0,
                read_mib: 20.0,
                write_mib: 20.0,
            }],
        },
    ]
}

/// Put [`analysed_volumes`] into the stores that OWN them: each volume into Amazon EC2's
/// volume store, and the demand observed on it into the CloudWatch metric store as the
/// `AWS/EBS` series Amazon EBS publishes for a volume.
fn register_analysed_volumes(engine: &Arc<engine::InMemoryEngine>) {
    use service_com_amazonaws_ec2_amazonec2 as ec2;

    let now = ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::now_secs();
    let available_at = std::time::Instant::now();
    for volume in analysed_volumes() {
        {
            let ec2_state = ec2::state::service_state(&**engine)
                .expect("the in-memory engine carries the account's Amazon EC2 store");
            let mut store = ec2_state.lock();
            let view = ec2::state::VolumeView {
                volume_id: Some(volume.volume_id.to_string()),
                owner_id: Some(ACCOUNT.to_string()),
                availability_zone: Some(ANALYSED_VOLUME_ZONE.to_string()),
                volume_type: Some(volume.volume_type.to_string()),
                size: Some(volume.size),
                iops: volume.iops,
                throughput: volume.throughput,
                create_time: Some(DateTime::from_secs_f64(now)),
                tags: Some(
                    volume
                        .tags
                        .iter()
                        .map(|(key, value)| ec2::ops::types::Tag {
                            key: Some((*key).to_string()),
                            value: Some((*value).to_string()),
                        })
                        .collect(),
                ),
                attachments: volume.attached_at.map(|device| {
                    vec![ec2::ops::types::AttachVolumeOutput {
                        volume_id: Some(volume.volume_id.to_string()),
                        instance_id: Some(ANALYSED_VOLUME_INSTANCE.to_string()),
                        device: Some(device.to_string()),
                        state: Some(ec2::state::VOLUME_ATTACHMENT_STATE_ATTACHED.to_string()),
                        ..Default::default()
                    }]
                }),
                ..Default::default()
            };
            store.volumes.insert(
                volume.volume_id.to_string(),
                ec2::state::VolumeRecord::created(view, available_at),
            );
        }
        for observed in &volume.demand {
            let at = now - observed.days_ago * 86_400.0;
            for (metric_name, unit, rate) in [
                ("VolumeReadOps", "Count", observed.read_ops),
                ("VolumeWriteOps", "Count", observed.write_ops),
                ("VolumeReadBytes", "Bytes", observed.read_mib * BYTES_PER_MIB),
                (
                    "VolumeWriteBytes",
                    "Bytes",
                    observed.write_mib * BYTES_PER_MIB,
                ),
            ] {
                seed_cloudwatch_series(
                    engine,
                    EBS_METRIC_NAMESPACE,
                    metric_name,
                    &[(EBS_VOLUME_DIMENSION, volume.volume_id)],
                    Some(unit),
                    at,
                    // A count over the datapoint's period, which is the rate over it.
                    &[rate * EBS_METRIC_PERIOD_SECS],
                );
            }
        }
    }
}

/// The instance the root volume of [`analysed_volumes`] is attached to.
const ANALYSED_VOLUME_INSTANCE: &str = "i-0123456789abcdef0";

/// Put ONE Amazon EBS volume into Amazon EC2's own volume store — the inventory Compute
/// Optimizer's volume analyses read — held by an instance at `attached_at` when one holds it,
/// and attached to nothing when none does.
///
/// Whether a volume is attached is the inventory fact the idle analysis reads for its
/// `Unattached` finding, so a suite that drives that finding registers the volume HERE, in the
/// store that owns it, rather than recording an analysis of its own.
pub(crate) fn register_volume(
    engine: &Arc<engine::InMemoryEngine>,
    volume_id: &str,
    volume_type: &str,
    size: i32,
    attached_at: Option<&str>,
    tags: &[(&str, &str)],
) {
    use service_com_amazonaws_ec2_amazonec2 as ec2;

    let now = ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::now_secs();
    let ec2_state = ec2::state::service_state(&**engine)
        .expect("the in-memory engine carries the account's Amazon EC2 store");
    let mut store = ec2_state.lock();
    let view = ec2::state::VolumeView {
        volume_id: Some(volume_id.to_string()),
        owner_id: Some(ACCOUNT.to_string()),
        availability_zone: Some(ANALYSED_VOLUME_ZONE.to_string()),
        volume_type: Some(volume_type.to_string()),
        size: Some(size),
        create_time: Some(DateTime::from_secs_f64(now)),
        tags: Some(
            tags.iter()
                .map(|(key, value)| ec2::ops::types::Tag {
                    key: Some((*key).to_string()),
                    value: Some((*value).to_string()),
                })
                .collect(),
        ),
        attachments: attached_at.map(|device| {
            vec![ec2::ops::types::AttachVolumeOutput {
                volume_id: Some(volume_id.to_string()),
                instance_id: Some(ANALYSED_VOLUME_INSTANCE.to_string()),
                device: Some(device.to_string()),
                state: Some(ec2::state::VOLUME_ATTACHMENT_STATE_ATTACHED.to_string()),
                ..Default::default()
            }]
        }),
        ..Default::default()
    };
    store.volumes.insert(
        volume_id.to_string(),
        ec2::state::VolumeRecord::created(view, std::time::Instant::now()),
    );
}

/// The same emulator, with the engine it was built on — for a suite that has to seed a
/// CloudWatch series of the AWS-reserved namespace space ([`seed_cloudwatch_series`]), which
/// no client call can write.
pub(crate) fn emulator_with_analysed_services_and_engine(
) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    register_analysed_network(&engine);
    register_analysed_volumes(&engine);
    record_analysed_instances(&engine, &analysed_instance_inventory());
    record_licensed_instances(&engine, &licensed_instance_inventory());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    // AWS Lambda, for the same reason: a Lambda function recommendation is computed over the
    // functions that service holds ([`register_analysed_functions`]).
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// Compute Optimizer, Amazon RDS and CloudWatch over ONE engine: the emulator a suite needs
/// to drive an Amazon Aurora or RDS database recommendation, which is computed over the DB
/// instances the Amazon RDS emulator holds and the `AWS/RDS` utilization published for them.
pub(crate) fn emulator_with_analysed_databases() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>)
{
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    register_analysed_volumes(&engine);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_rds_amazonrdsv19::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// One Amazon RDS call at the endpoint of `region`: an `awsQuery` `POST /` whose body carries
/// the `Action`, the API `Version` and the request's parameters, as an SDK sends one.
pub(crate) async fn call_rds_in(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2014-10-31");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("https://rds.amazonaws.com/")
        .header("content-type", "application/x-www-form-urlencoded")
        // The SigV4 credential scope is what routes a request to its service, and the region
        // it names is the regional endpoint the request addressed.
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{region}/rds/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(Bytes::from(body))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8(response.body().to_vec()).expect("a UTF-8 response body");
    (status, body)
}

/// One Amazon RDS call at the endpoint every suite here signs for ([`REGION`]).
pub(crate) async fn call_rds(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    call_rds_in(router, REGION, action, params).await
}

/// One form value as a client puts it in an `application/x-www-form-urlencoded` body: every
/// byte outside the unreserved set (`A-Z`, `a-z`, `0-9`, `-`, `_`, `.`, `~`) is
/// percent-escaped.
fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// The endpoint every Amazon S3 request below is addressed to (its `Host`), which is what
/// makes it a PATH-STYLE request: `PUT /<bucket>`, `GET /<bucket>/<key>`.
const OBJECT_ENDPOINT_HOST: &str = "127.0.0.1:9297";

/// Create `bucket` in the one object store this emulator holds, over Amazon S3's own
/// `CreateBucket`.
///
/// "You must create the destination Amazon S3 bucket for your recommendations export before
/// you create the export job. Compute Optimizer does not create the S3 bucket for you"
/// (`S3DestinationConfig`), so an export suite creates its destination the way a client does
/// — through S3 — rather than reaching into the object store.
pub(crate) async fn create_bucket(router: &MultiServiceRouter, bucket: &str) {
    let (status, body) = object_request(router, "PUT", &format!("/{bucket}")).await;
    assert!(
        (200..300).contains(&status),
        "creating bucket {bucket}: expected 2xx, got {status}: {}",
        String::from_utf8_lossy(&body)
    );
}

/// `GET /<bucket>/<key>` — Amazon S3's `GetObject`, answering the status and the object's
/// bytes, which is how a client downloads an exported recommendations file.
pub(crate) async fn get_object(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
) -> (u16, Vec<u8>) {
    object_request(router, "GET", &format!("/{bucket}/{key}")).await
}

/// How many times [`exported_recommendation_rows`] looks at an export job before giving up, one
/// of the job's own lifecycle steps apart: a deadline far past the steps a job takes, because
/// what it waits for is the job reaching its terminal status rather than a span of the clock.
const JOB_POLLS: usize = 60;

/// Export one recommendation surface and answer the exported FILE as rows of cells, header row
/// first.
///
/// The documented export-then-download workflow, performed the way a client performs it:
/// `operation` (an `Export*Recommendations`) is called with `fields` as its `fieldsToExport` and
/// `bucket` — which the caller created over Amazon S3 first ([`create_bucket`]) — as its
/// destination, the job is polled to its TERMINAL status, and the object the job names is
/// downloaded over Amazon S3's own `GetObject` and read with the same `csv` codec it is written
/// with. Shared so no export suite differs from another on the workflow, on how long it waits or
/// on how it reads the file; polling waits for the job's own status rather than for a span of the
/// clock, so nothing built on it depends on how fast the host runs.
pub(crate) async fn exported_recommendation_rows(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    bucket: &str,
    fields: &[&str],
) -> Vec<Vec<String>> {
    exported_recommendation_rows_asking(router, case, operation, bucket, fields, None).await
}

/// The same export-then-download workflow for an export that carries a
/// `recommendationPreferences` of its own, which selects which recommendation options the
/// exported file holds a row of.
pub(crate) async fn exported_recommendation_rows_asking(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    bucket: &str,
    fields: &[&str],
    preference: Option<&Value>,
) -> Vec<Vec<String>> {
    exported_rows(router, case, operation, bucket, fields, preference, None).await
}

/// The same export-then-download workflow for an export whose `filters` select which
/// recommendations the exported file holds a row of — the filter list a recommendation READER
/// takes as well, so a suite can compare what one filter list selects on either surface.
pub(crate) async fn exported_recommendation_rows_selecting(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    bucket: &str,
    fields: &[&str],
    filters: &Value,
) -> Vec<Vec<String>> {
    exported_rows(router, case, operation, bucket, fields, None, Some(filters)).await
}

/// The ONE export-then-download workflow the wrappers above narrow: `preference` and `filters`
/// are the members an export carries beside its destination and its field set.
async fn exported_rows(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    bucket: &str,
    fields: &[&str],
    preference: Option<&Value>,
    filters: Option<&Value>,
) -> Vec<Vec<String>> {
    let mut request = json!({
        "s3DestinationConfig": {"bucket": bucket, "keyPrefix": "options"},
        "fieldsToExport": fields,
    });
    if let Some(asked) = preference {
        request["recommendationPreferences"] = asked.clone();
    }
    if let Some(selecting) = filters {
        request["filters"] = selecting.clone();
    }
    let (status, body) = call(router, operation, request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {request} to be accepted, got {status}: {body}"
    );
    let job_id = body["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an accepted export answers a job id, got {body}"))
        .to_string();
    let (bucket, key, _) = export_destination(case, &body);

    let mut status = String::new();
    for _ in 0..JOB_POLLS {
        let (code, reported) = call(
            router,
            "DescribeRecommendationExportJobs",
            json!({"jobIds": [job_id]}),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: reading job {job_id}: got {code}: {reported}"
        );
        status = reported["recommendationExportJobs"][0]["status"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if status == JOB_STATUS_COMPLETE || status == JOB_STATUS_FAILED {
            break;
        }
        tokio::time::sleep(EXPORT_JOB_STEP).await;
    }
    assert_eq!(
        status, JOB_STATUS_COMPLETE,
        "case {case:?}: the export job never completed, last status {status:?}"
    );

    let (code, object) = get_object(router, &bucket, &key).await;
    assert_eq!(
        code, 200,
        "case {case:?}: downloading {key}: got {code}: {}",
        String::from_utf8_lossy(&object)
    );
    let document = String::from_utf8(object)
        .unwrap_or_else(|error| panic!("case {case:?}: the export file is text: {error}"));
    csv_rows(&document)
}

/// `DELETE /<bucket>` — Amazon S3's `DeleteBucket`, for a suite that has to take the
/// destination of an export away again.
pub(crate) async fn delete_bucket(router: &MultiServiceRouter, bucket: &str) -> u16 {
    object_request(router, "DELETE", &format!("/{bucket}")).await.0
}

/// One path-style Amazon S3 request, answering its status and body.
async fn object_request(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
) -> (u16, Vec<u8>) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{OBJECT_ENDPOINT_HOST}{path}"))
        .header("host", OBJECT_ENDPOINT_HOST)
        // The SigV4 credential scope's service field is what routes a request to S3.
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(Bytes::new())
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, response.body().to_vec())
}

/// Write datapoints straight into the CloudWatch metric store, the way the AWS service that
/// OWNS the metric writes them.
///
/// A client cannot publish into the AWS-reserved namespace space: `PutMetricData` refuses a
/// `Namespace` beginning with `AWS/` ("To avoid conflicts with Amazon Web Services service
/// namespaces, you should not specify a namespace that begins with AWS/"), and the
/// utilization Compute Optimizer analyses is exactly such a series (`AWS/ECS`), authored by
/// the service that owns the resource. So a suite seeds it here and reads the recommendation
/// computed from it over the wire, like any client.
pub(crate) fn seed_cloudwatch_series(
    engine: &Arc<engine::InMemoryEngine>,
    namespace: &str,
    metric_name: &str,
    dimensions: &[(&str, &str)],
    unit: Option<&str>,
    at_secs: f64,
    values: &[f64],
) {
    seed_cloudwatch_series_at_resolution(
        engine,
        namespace,
        metric_name,
        dimensions,
        unit,
        at_secs,
        values,
        // The default `StorageResolution` of a published datum.
        DEFAULT_STORAGE_RESOLUTION,
    );
}

/// The `StorageResolution` a datapoint carries unless the series is a high-resolution one:
/// "CloudWatch stores [a regular-resolution metric] at 1-minute resolution"
/// (`MetricDatum$StorageResolution`), which is the span such a datapoint stands for.
pub(crate) const DEFAULT_STORAGE_RESOLUTION: i32 = 60;

/// [`seed_cloudwatch_series`] with the `StorageResolution` the datapoints are published at —
/// which is the SPAN each one stands for, so a suite can observe a series whose datapoints
/// cover something other than a minute (a high-resolution series is published at one second).
#[allow(clippy::too_many_arguments)]
pub(crate) fn seed_cloudwatch_series_at_resolution(
    engine: &Arc<engine::InMemoryEngine>,
    namespace: &str,
    metric_name: &str,
    dimensions: &[(&str, &str)],
    unit: Option<&str>,
    at_secs: f64,
    values: &[f64],
    storage_resolution: i32,
) {
    use service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;

    let key = cloudwatch::MetricKey {
        namespace: namespace.to_string(),
        metric_name: metric_name.to_string(),
        dimensions: dimensions
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect(),
    };
    let data: Vec<cloudwatch::StoredDatum> = values
        .iter()
        .map(|value| cloudwatch::StoredDatum {
            timestamp_secs: at_secs,
            sample_count: 1.0,
            sum: *value,
            minimum: *value,
            maximum: *value,
            unit: unit.map(ToString::to_string),
            storage_resolution,
        })
        .collect();
    engine
        .state::<cloudwatch::ComAmazonawsCloudwatchGraniteserviceversion20100801State>()
        .lock()
        .append_datapoints(key, data)
        .expect("the metric store has room for the seeded series");
}

/// Call one Compute Optimizer operation and return the HTTP status and the parsed JSON body.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    call_in_region(router, REGION, operation, body).await
}

/// The same call at the endpoint of `region` — the region a client's SigV4 credential scope
/// names — for a suite that asserts what a regional endpoint reports.
pub(crate) async fn call_in_region(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    dispatch(
        router,
        region,
        "compute-optimizer",
        "application/x-amz-json-1.0",
        &format!("ComputeOptimizerService.{operation}"),
        body,
    )
    .await
}

/// Call one Amazon ECS operation (`awsJson1_1`).
pub(crate) async fn call_ecs(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    dispatch(
        router,
        REGION,
        "ecs",
        "application/x-amz-json-1.1",
        &format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        body,
    )
    .await
}

/// Call one AWS Organizations operation (`awsJson1_1`), for a suite that records the
/// organization the way a client does: WHICH accounts an organization holds is that service's
/// record, and this service reads it rather than holding one of its own.
pub(crate) async fn call_organizations(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    dispatch(
        router,
        REGION,
        "organizations",
        "application/x-amz-json-1.1",
        &format!("AWSOrganizationsV20161128.{operation}"),
        body,
    )
    .await
}

/// Compute Optimizer and AWS Organizations over ONE engine: the emulator a suite needs to
/// create the organization over AWS Organizations' own wire, the way a client does, and then
/// read the Compute Optimizer surfaces that are answered against it.
pub(crate) fn emulator_with_organizations() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (mut router, engine) = emulator_with_engine();
    router.register_service(
        service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// Dispatch one request, returning the HTTP status and the parsed JSON body.
async fn dispatch(
    router: &MultiServiceRouter,
    region: &str,
    signing_name: &str,
    content_type: &str,
    target: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", content_type)
        .header("x-amz-target", target)
        // The SigV4 credential scope is what routes a request to its service, and the
        // region it names is the regional endpoint the request addressed.
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{region}/{signing_name}/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=not-verified"
            ),
        )
        .body(Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The wire error code (`__type`) of an error response.
pub(crate) fn error_code(body: &Value) -> String {
    body["__type"].as_str().unwrap_or_default().to_string()
}

/// The refusal a caller-supplied identifier list longer than this service answers for is given:
/// it names the member at fault and the service's own ceiling, and says how many the request
/// named. Stated once here, built from that ceiling, so no suite can pin a different sentence or
/// a different number for the one bound every surface of this service shares.
pub(crate) fn too_many_identifiers_message(member: &str, named: usize) -> String {
    format!(
        "The value supplied for parameter {member} is not valid: at most \
         {MAX_REQUESTED_IDENTIFIERS} resources can be named per request, not {named}."
    )
}

/// The `s3Destination` members an accepted `Export*Recommendations` call answered:
/// (bucket, key, metadataKey). Shared so no export suite reads the destination differently.
pub(crate) fn export_destination(case: &str, body: &Value) -> (String, String, String) {
    let destination = &body["s3Destination"];
    let member = |name: &str| {
        destination[name]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: an accepted export answers s3Destination.{name}, got {body}")
            })
            .to_string()
    };
    (member("bucket"), member("key"), member("metadataKey"))
}

/// One export file as rows of cells, read with the same `csv` codec it is written with.
pub(crate) fn csv_rows(document: &str) -> Vec<Vec<String>> {
    ::csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(document.as_bytes())
        .records()
        .map(|record| {
            let record = record
                .unwrap_or_else(|error| panic!("the export file is comma-separated values: {error}"));
            record.iter().map(ToString::to_string).collect()
        })
        .collect()
}

/// The cell of `row` under `column`, by the header the document carries.
pub(crate) fn cell<'a>(header: &[String], row: &'a [String], column: &str) -> &'a str {
    header
        .iter()
        .position(|held| held == column)
        .and_then(|at| row.get(at))
        .map_or("", String::as_str)
}

/// A list-valued member of a reported recommendation as the strings it holds; the empty list
/// for a member reporting none, so a suite reads a member the response omits the same way it
/// reads an empty one.
pub(crate) fn strings(reported: &Value) -> Vec<String> {
    reported
        .as_array()
        .map(|values| {
            values
                .iter()
                .map(|value| value.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The utilization metrics a reported member carries, by metric name, under the ONE statistic
/// this API reports them with ([`METRIC_STATISTIC_MAXIMUM`]): "the Compute Optimizer API,
/// Command Line Interface (CLI), and SDKs return utilization metrics using only the `Maximum`
/// statistic".
pub(crate) fn metrics(reported: &Value) -> BTreeMap<String, f64> {
    reported
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter(|metric| metric["statistic"].as_str() == Some(METRIC_STATISTIC_MAXIMUM))
                .filter_map(|metric| {
                    let name = metric["name"].as_str()?.to_string();
                    Some((name, metric["value"].as_f64().unwrap_or_default()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Assert the cell of `row` under `column` holds `expected`, as the figure every export cell is
/// rounded to — so an export suite compares a cell against a figure a recommendation reader
/// reported rather than against its text.
pub(crate) fn assert_figure(
    case: &str,
    header: &[String],
    row: &[String],
    column: &str,
    expected: f64,
) {
    let held = cell(header, row, column);
    let actual: f64 = held.parse().unwrap_or_else(|_| {
        panic!("case {case:?}: {column} holds a figure, got {held:?} in {row:?}")
    });
    assert!(
        (actual - expected).abs() < 1e-6,
        "case {case:?}: {column} must hold the figure the reader reports ({expected}), got \
         {actual} in {row:?}"
    );
}

/// Record `members` as the member accounts of the caller's organization, the way AWS
/// Organizations would: WHICH accounts an organization holds is that service's record and no
/// operation of THIS API creates one, so the organization is written into the AWS Organizations
/// store — an organization this account created, holding its management account and each of
/// `members` — which is exactly what makes the account this emulator presents an organization's
/// management account (`organization_membership`). The enrollment each `MemberAccountEnrollment`
/// carries is written into THIS service's store, which is the only thing this API records about
/// a member account.
///
/// A suite needs it to reach any surface served only to a management account — the
/// organization's enrollment statuses, the organization-wide `includeMemberAccounts`, and a
/// preference created at the organization-level scope.
pub(crate) fn record_organization(
    engine: &Arc<engine::InMemoryEngine>,
    members: &[MemberAccountEnrollment],
) {
    record_organization_accounts(
        engine,
        &members
            .iter()
            .map(|member| member.account_id.clone())
            .collect::<Vec<String>>(),
    );
    let state = service_state(&**engine).expect("the engine bears this service's state");
    let mut guard = state.lock();
    for member in members {
        guard.organization_members.insert(member.clone());
    }
}

/// Record an organization this account MANAGES, holding `member_account_ids` besides its own
/// management account, in the AWS Organizations store that owns that record — the way that
/// service writes it: the organization its management account created
/// (`create_organization`), with one account record and one hierarchy edge under the root per
/// member account.
///
/// Recording a member account twice leaves one record, and recording members into an
/// organization that already exists adds to it rather than replacing it.
pub(crate) fn record_organization_accounts(
    engine: &Arc<engine::InMemoryEngine>,
    member_account_ids: &[String],
) {
    use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;

    let state = organizations::service_state(&**engine)
        .expect("the engine bears the AWS Organizations store");
    let mut guard = state.lock();
    if guard.organization.is_none() {
        guard.create_organization(organizations::DEFAULT_FEATURE_SET);
    }
    let organization_id = guard
        .organization
        .as_ref()
        .expect("the organization was just created")
        .id
        .clone();
    let root_id = guard
        .root()
        .expect("the created organization has one root")
        .id
        .clone();
    for account_id in member_account_ids {
        if guard.accounts.contains_key(account_id) {
            continue;
        }
        guard.accounts.insert(
            account_id.clone(),
            organizations::AccountRecord {
                arn: engine::emulator_arn(
                    organizations::ARN_SERVICE,
                    organizations::ARN_REGION,
                    &format!("account/{organization_id}/{account_id}"),
                ),
                id: account_id.clone(),
                email: format!("{account_id}@example.com"),
                name: format!("Member account {account_id}"),
                status: organizations::ACCOUNT_STATUS_ACTIVE.to_string(),
                joined_method: organizations::ACCOUNT_JOINED_METHOD_CREATED.to_string(),
                joined_timestamp: DateTime::from(std::time::SystemTime::now()),
            },
        );
        guard
            .children
            .entry(root_id.clone())
            .or_default()
            .push(organizations::ChildRef {
                id: account_id.clone(),
                child_type: organizations::CHILD_TYPE_ACCOUNT.to_string(),
            });
    }
}

/// The member account [`management_account_emulator`] records: a well-formed account id other
/// than the one this emulator presents ([`ACCOUNT`]), since a management account's organization
/// is made of OTHER accounts.
pub(crate) const ORGANIZATION_MEMBER_ACCOUNT: &str = "200000000001";

/// The emulator a suite needs to write a preference at the organization-level scope: the same
/// emulator as [`emulator_with_engine`], with one member account recorded, so the account it
/// presents MANAGES an organization — "You can create recommendation preferences at the
/// organization level (for management accounts of an organization only)"
/// (`PutRecommendationPreferences$scope`).
///
/// The organization's size and the enrollment of its members are what that rule does NOT depend
/// on, so one member account is enough here; the table in
/// `tests/all/enrollment_and_preferences.rs` spans the organizations a management account can be
/// recorded with.
pub(crate) fn management_account_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_engine();
    record_organization(
        &engine,
        &[MemberAccountEnrollment::new(ORGANIZATION_MEMBER_ACCOUNT)],
    );
    (router, engine)
}

/// Record that this account BELONGS to an organization ANOTHER account manages — a member
/// account of one, which is neither its management account nor its delegated administrator.
///
/// No request of the one account this emulator presents can establish that — only the other
/// organization's management account could invite it — so it is written into the AWS
/// Organizations store that OWNS the record, the way that service's own suites write it. The ONE
/// definition of this standing for the whole test crate, so no two suites can drift on what a
/// member account of another account's organization looks like.
pub(crate) fn join_another_accounts_organization(engine: &Arc<engine::InMemoryEngine>) {
    use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;

    let state = organizations::service_state(&**engine)
        .expect("the engine bears the AWS Organizations store");
    state
        .lock()
        .join_member_organization(organizations::DEFAULT_FEATURE_SET);
}

/// The emulator a suite needs to drive a MEMBER account: the same emulator as
/// [`emulator_with_engine`], with this account recorded as belonging to an organization another
/// account manages ([`join_another_accounts_organization`]) — the standing every surface served
/// only to an organization's manager is refused for.
pub(crate) fn member_account_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_engine();
    join_another_accounts_organization(&engine);
    (router, engine)
}

/// Opt the account in, which every preference operation requires.
pub(crate) async fn opt_in(router: &MultiServiceRouter) {
    let (status, body) = call(
        router,
        "UpdateEnrollmentStatus",
        json!({"status": "Active", "includeMemberAccounts": false}),
    )
    .await;
    assert_eq!(status, 200, "opting in: expected 200, got {status}: {body}");
}

/// Make the analysis the account's enrollment started DUE, without waiting for the clock to
/// reach the instant it becomes due.
///
/// The service derives that instant from the stored enrollment record — `ANALYSIS_DELAY`
/// after `Enrollment::last_updated_timestamp`, which is what every reader gates its records
/// on (`Enrollment::analysis_visible`) — so a suite that needs the analysis READABLE moves
/// the stored instant back a span instead of sleeping for one: the condition is then true
/// however fast or loaded the host is, and nothing in the suite depends on elapsed time.
pub(crate) fn make_analysis_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = service_state(&**engine).expect("the engine bears this service's state");
    let mut store = state.lock();
    let written = store
        .enrollment
        .last_updated_timestamp
        .as_ref()
        .map(DateTime::as_secs_f64)
        .expect("the account must be opted in before its analysis can be made due");
    store.enrollment.last_updated_timestamp =
        Some(DateTime::from_secs_f64(written - ANALYSIS_DELAY.as_secs_f64()));
}

/// Read the recommendation summaries, asserting the call succeeded. ONE call is ONE page: a
/// suite that wants the whole set either asks for no size (the default page holds it) or walks
/// the `nextToken`.
pub(crate) async fn summary_set(
    router: &MultiServiceRouter,
    case: &str,
    request: Value,
) -> Value {
    let (status, body) = call(router, "GetRecommendationSummaries", request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the summaries for {request} must be served, got {status}: {body}"
    );
    body
}

/// The resource types a summary answer reports, in the order it reports them.
pub(crate) fn summary_resource_types(case: &str, body: &Value) -> Vec<String> {
    body["recommendationSummaries"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: recommendationSummaries must be a list, got {body}")
        })
        .iter()
        .map(|summary| {
            summary["recommendationResourceType"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The summary of one resource type in an answer.
pub(crate) fn summary_of<'a>(case: &str, body: &'a Value, resource_type: &str) -> &'a Value {
    body["recommendationSummaries"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .find(|summary| summary["recommendationResourceType"] == json!(resource_type))
        .unwrap_or_else(|| panic!("case {case:?}: {resource_type} must be summarised, got {body}"))
}

/// Write one preference, asserting it was accepted.
pub(crate) async fn put_preference(router: &MultiServiceRouter, request: &Value) {
    let (status, body) = call(router, "PutRecommendationPreferences", request.clone()).await;
    assert_eq!(
        status, 200,
        "put {request}: expected 200, got {status}: {body}"
    );
    assert_eq!(
        body,
        json!({}),
        "put {request}: PutRecommendationPreferences has an empty output, got {body}"
    );
}

/// Every value of the model's `ResourceType` enum — the type a preference request's
/// `resourceType` member carries — taken from the crate's generated value set rather than
/// copied, so a resource type the model adds is covered the day it appears
/// (`RESOURCE_TYPE_VALUES`: AuroraDBClusterStorage | AutoScalingGroup | EbsVolume |
/// Ec2Instance | EcsService | Idle | LambdaFunction | License | NotApplicable |
/// RdsDBInstance).
pub(crate) const RESOURCE_TYPES: &[&str] = RESOURCE_TYPE_VALUES;

/// The `ResourceType` values whose recommendations this service analyses per resource, which
/// `PutRecommendationPreferences$lookBackPeriod` enumerates: "You can only set this preference
/// for the Amazon EC2 instance, Auto Scaling group, Amazon EBS volume, Amazon ECS service on
/// Fargate, Amazon RDS DB instance, and Aurora DB cluster storage resource types" —
/// `preferredResources` documents the same six, in the order the service's refusal lists them.
/// Stated once here so no suite that asserts a preference's resource types can drift from
/// another on them.
pub(crate) const ANALYSED_PER_RESOURCE_TYPES: &[&str] = &[
    "Ec2Instance",
    "AutoScalingGroup",
    "EbsVolume",
    "EcsService",
    "RdsDBInstance",
    "AuroraDBClusterStorage",
];

/// The scope a preference for `resource_type` may be written at.
///
/// An Auto Scaling group preference "can only be set at the resource level by specifying a
/// scope name of `ResourceArn`" (`PutRecommendationPreferences$scope`); every other
/// resource type takes the account-level scope, whose "value must be a 12-digit Amazon Web
/// Services account ID" (`Scope$value`). Stated once here so no suite that walks the whole
/// enum can drift from another on it.
pub(crate) fn scope_for(resource_type: &str) -> Value {
    if resource_type == RESOURCE_TYPE_AUTO_SCALING_GROUP {
        json!({"name": SCOPE_RESOURCE_ARN, "value": auto_scaling_group_arn("batch-tier")})
    } else {
        json!({"name": SCOPE_ACCOUNT_ID, "value": ACCOUNT})
    }
}

/// Read the preference records stored for `resource_type`, optionally at one scope.
pub(crate) async fn get_preferences(
    router: &MultiServiceRouter,
    resource_type: &str,
    scope: Option<&Value>,
) -> Value {
    let mut request = json!({"resourceType": resource_type});
    if let Some(scope) = scope {
        request["scope"] = scope.clone();
    }
    let (status, body) = call(router, "GetRecommendationPreferences", request.clone()).await;
    assert_eq!(
        status, 200,
        "get {request}: expected 200, got {status}: {body}"
    );
    body
}

/// The effective preferences in force for one resource.
pub(crate) async fn effective_for(router: &MultiServiceRouter, resource_arn: &str) -> Value {
    let (status, body) = call(
        router,
        "GetEffectiveRecommendationPreferences",
        json!({"resourceArn": resource_arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "effective preferences for {resource_arn}: expected 200, got {status}: {body}"
    );
    body
}

/// The prefix a preferred-resource value matches instance types by: "You can specify the exact
/// resource type value, such as m5.large, or use wild card expressions, such as m5"
/// (`PreferredResource$includeList`), so a value names every instance type its text is a prefix
/// of, and a trailing `*` is the same expression written out.
fn prefix_of(value: &str) -> &str {
    value.strip_suffix('*').unwrap_or(value)
}

/// Whether an include list of `included` and an exclude list of `excluded` leave `instance_type`
/// a recommendation candidate: it has to be named by the include list — or by no include list at
/// all, which includes every supported resource — and not by the exclude list.
///
/// The ORACLE every preferred-resource suite narrows a baseline with, computed here from the
/// written lists rather than read out of the emulator, so no suite can borrow the behaviour it
/// is checking.
pub(crate) fn admits(included: &[&str], excluded: &[&str], instance_type: &str) -> bool {
    let names = |values: &[&str]| {
        values
            .iter()
            .any(|value| instance_type.starts_with(prefix_of(value)))
    };
    (included.is_empty() || names(included)) && !names(excluded)
}

/// The `preferredResources` entry an include list of `included` and an exclude list of
/// `excluded` are written as, or `None` where both are empty — which is no preference at all,
/// since "you must specify either an includeList or excludeList".
pub(crate) fn preferred_resource_entry(included: &[&str], excluded: &[&str]) -> Option<Value> {
    if included.is_empty() && excluded.is_empty() {
        return None;
    }
    // "Compute Optimizer only supports the customization of Ec2InstanceTypes"
    // (`PreferredResource$name`).
    let mut written = json!({"name": "Ec2InstanceTypes"});
    if !included.is_empty() {
        written["includeList"] = json!(included);
    }
    if !excluded.is_empty() {
        written["excludeList"] = json!(excluded);
    }
    Some(written)
}

/// An emulator whose account is opted in and whose analysis is due, so every recommendation
/// reader reports the analysis this service holds.
///
/// The enrollment instant is moved back a span ([`make_analysis_due`]) instead of slept for, so
/// a suite built on it does not depend on how fast the host runs.
pub(crate) async fn analysed_emulator() -> MultiServiceRouter {
    let (router, engine) = emulator_with_engine();
    opt_in(&router).await;
    make_analysis_due(&engine);
    router
}

/// Store the `preferredResources` preference `written` for every group in `arns`, at the scope
/// an Auto Scaling group preference is written at — "you can create recommendation preferences
/// for Auto Scaling groups only at the resource level by specifying a scope name of ResourceArn
/// and a scope value of the Auto Scaling group Amazon Resource Name (ARN)"
/// (`PutRecommendationPreferences$scope`).
pub(crate) async fn store_for_each_group(
    router: &MultiServiceRouter,
    arns: &[String],
    written: &Value,
) {
    for arn in arns {
        put_preference(
            router,
            &json!({
                "resourceType": RESOURCE_TYPE_AUTO_SCALING_GROUP,
                "scope": {"name": SCOPE_RESOURCE_ARN, "value": arn},
                "preferredResources": [written.clone()],
            }),
        )
        .await;
    }
}

/// Read every Auto Scaling group recommendation, asserting the call was served.
pub(crate) async fn group_recommendations(router: &MultiServiceRouter, case: &str) -> Value {
    let request = json!({"maxResults": 100});
    let (status, body) = call(router, "GetAutoScalingGroupRecommendations", request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {request}, got {status}: {body}"
    );
    body
}

/// The instance types of every option a group recommendation reports, keyed by group ARN: one
/// list per option, since a configuration runs one instance type or several
/// (`AutoScalingGroupConfiguration$instanceType` / `$mixedInstanceTypes`).
pub(crate) fn reported_group_options(
    case: &str,
    body: &Value,
) -> BTreeMap<String, Vec<Vec<String>>> {
    body["autoScalingGroupRecommendations"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: autoScalingGroupRecommendations must be a list, got {body}")
        })
        .iter()
        .map(|recommendation| {
            let arn = recommendation["autoScalingGroupArn"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let options = recommendation["recommendationOptions"]
                .as_array()
                .map(|options| {
                    options
                        .iter()
                        .map(|option| {
                            let configuration = &option["configuration"];
                            let mixed = strings(&configuration["mixedInstanceTypes"]);
                            if mixed.is_empty() {
                                vec![configuration["instanceType"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_string()]
                            } else {
                                mixed
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            (arn, options)
        })
        .collect()
}

/// The configurations a stored preferred-resource preference leaves of `baseline`: every option
/// whose instance types the lists all admit ([`admits`]), in the order the analysis ranks them.
///
/// A configuration is a candidate only where EVERY instance type it runs is one, since one
/// running an excluded type would consider that type.
pub(crate) fn narrowed_group_options(
    baseline: &BTreeMap<String, Vec<Vec<String>>>,
    included: &[&str],
    excluded: &[&str],
) -> BTreeMap<String, Vec<Vec<String>>> {
    baseline
        .iter()
        .map(|(arn, options)| {
            let left: Vec<Vec<String>> = options
                .iter()
                .filter(|types| {
                    types
                        .iter()
                        .all(|instance_type| admits(included, excluded, instance_type))
                })
                .cloned()
                .collect();
            (arn.clone(), left)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// The account's own AWS Lambda functions, and what was observed of their runs.
//
// A Lambda function recommendation is computed over the function versions AWS LAMBDA holds
// for the account, the `AWS/Lambda` utilization published for each and the memory its run
// reports stated — so a suite that reads one holds all three: the functions are created over
// Lambda's OWN wire ([`create_lambda_function`]), the series go into the CloudWatch metric
// store and the reports into the log group Lambda delivers a function's logs to
// ([`publish_function_runs`]), exactly as the analysed ECS services, DB instances and EBS
// volumes of this crate's other suites are held by the services that own them.
// ---------------------------------------------------------------------------

/// A deployment package as `Code.ZipFile` carries it: base64 in a `restJson1` JSON body. What
/// it holds is irrelevant to these suites — only that Lambda accepts it and stores a function
/// — so it is a fixed, valid base64 constant rather than a built archive.
const FUNCTION_ZIP_FILE: &str = "UEsDBAoAAAAAAAAAAAA=";

/// A role ARN inside `CreateFunction$Role`'s pattern.
const FUNCTION_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/analysed";

/// The `LogFormat` values `LoggingConfig` declares: a function's run reports are delivered in
/// the runtime's plain-text framing or as structured JSON records, and the memory a run used
/// is stated in either form.
const LOG_FORMAT_TEXT: &str = "Text";
/// See [`LOG_FORMAT_TEXT`].
const LOG_FORMAT_JSON: &str = "JSON";

/// The unpublished version of a function, which an unqualified ARN names.
pub(crate) const LATEST_VERSION: &str = "$LATEST";

/// What was observed of one interval of a function version's runs: when, how many invocations
/// AWS Lambda counted, how long each of them took and how much memory each of them reported
/// using.
pub(crate) struct ObservedRuns<'a> {
    /// How long before now the interval was observed.
    pub days_ago: f64,
    /// How many invocations the interval's `Invocations` datapoint counted.
    pub invocations: f64,
    /// The durations the interval's `Duration` series carried, in milliseconds.
    pub durations_ms: &'a [f64],
    /// The memory each run of the interval reported using, in MB — one run report each.
    pub memory_used_mb: &'a [f64],
}

/// One Lambda function of the account's own inventory, and what was observed of its runs.
struct AnalysedFunction {
    name: &'static str,
    memory_mb: i32,
    tags: &'static [(&'static str, &'static str)],
    /// The `LogFormat` its run reports are delivered in.
    log_format: &'static str,
    observed: &'static [ObservedRuns<'static>],
}

/// The Lambda functions the account holds while these suites run.
///
/// The set spans the cases a function recommendation distinguishes: an over-provisioned
/// function whose heaviest day falls OUTSIDE the default look-back period, an
/// under-provisioned one, one already sized for its workload, one invoked too rarely to
/// analyse, and one whose memory utilization was never observed — and it is delivered in both
/// log formats, since a run report states the memory it used in either.
fn analysed_functions() -> Vec<AnalysedFunction> {
    vec![
        // 1 GB configured for a workload that peaks at 420 MB inside the analysed window: the
        // recommendation sizes the memory down. Its heaviest day (780 MB) is 40 days old, so
        // the default look-back period does not analyse it.
        AnalysedFunction {
            name: "invoice-renderer",
            memory_mb: 1_024,
            tags: &[("Owner", "TeamA")],
            log_format: LOG_FORMAT_TEXT,
            observed: &[
                ObservedRuns {
                    days_ago: 0.0,
                    invocations: 42_000.0,
                    durations_ms: &[180.0, 310.0, 900.0],
                    memory_used_mb: &[350.0, 400.0],
                },
                ObservedRuns {
                    days_ago: 6.0,
                    invocations: 58_000.0,
                    durations_ms: &[200.0, 328.0, 1_100.0],
                    memory_used_mb: &[362.0, 420.0],
                },
                ObservedRuns {
                    days_ago: 40.0,
                    invocations: 30_000.0,
                    durations_ms: &[240.0, 520.0, 1_800.0],
                    memory_used_mb: &[610.0, 780.0],
                },
            ],
        },
        // 128 MB for a workload that peaks at 120 MB, which leaves no headroom — the
        // recommendation sizes the memory UP, and an under-provisioned function saves nothing
        // by taking it.
        AnalysedFunction {
            name: "thumbnail-resizer",
            memory_mb: 128,
            tags: &[("Owner", "TeamB"), ("Environment", "production")],
            log_format: LOG_FORMAT_TEXT,
            observed: &[ObservedRuns {
                days_ago: 1.0,
                invocations: 8_400.0,
                durations_ms: &[420.0, 850.0, 2_400.0],
                memory_used_mb: &[104.0, 120.0],
            }],
        },
        // 128 MB — Lambda's smallest — for a workload whose peak plus headroom still fits
        // inside it, so there is no other memory size to move to: optimized. Its logs are
        // delivered as structured records.
        AnalysedFunction {
            name: "order-dispatcher",
            memory_mb: 128,
            tags: &[],
            log_format: LOG_FORMAT_JSON,
            observed: &[ObservedRuns {
                days_ago: 0.0,
                invocations: 15_000.0,
                durations_ms: &[40.0, 95.0, 260.0],
                memory_used_mb: &[88.0, 100.0],
            }],
        },
        // Invoked a handful of times in the analysed period — below what the service needs to
        // reach a finding — so the analysis has insufficient data for it.
        AnalysedFunction {
            name: "log-forwarder",
            memory_mb: 512,
            tags: &[],
            log_format: LOG_FORMAT_TEXT,
            observed: &[ObservedRuns {
                days_ago: 2.0,
                invocations: 12.0,
                durations_ms: &[60.0, 140.0, 300.0],
                memory_used_mb: &[180.0, 240.0],
            }],
        },
        // Invoked often enough, but no run of it reported the memory it used, so the analysis
        // has no demand to size its memory from and cannot conclude anything.
        AnalysedFunction {
            name: "nightly-reconciler",
            memory_mb: 256,
            tags: &[("Owner", "TeamA")],
            log_format: LOG_FORMAT_TEXT,
            observed: &[ObservedRuns {
                days_ago: 1.0,
                invocations: 2_000.0,
                durations_ms: &[500.0, 1_200.0, 4_000.0],
                memory_used_mb: &[],
            }],
        },
    ]
}

/// Put [`analysed_functions`] into the stores that OWN them: each function into AWS Lambda's
/// own inventory over its wire, the invocations and durations observed on it into the
/// CloudWatch metric store as the `AWS/Lambda` series Lambda publishes for an invoked
/// resource, and the memory its runs used into the log group Lambda delivers its reports to.
pub(crate) async fn register_analysed_functions(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
) {
    for function in analysed_functions() {
        create_lambda_function(
            router,
            REGION,
            function.name,
            function.memory_mb,
            function.tags,
            function.log_format,
        )
        .await;
        publish_function_runs(
            engine,
            function.name,
            LATEST_VERSION,
            function.log_format,
            function.observed,
        );
    }
}

/// Create one Lambda function over Lambda's OWN wire, then read it back through
/// `GetFunction` — which proves the service that owns a function holds the function the
/// analysis is about.
pub(crate) async fn create_lambda_function(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    memory_mb: i32,
    tags: &[(&str, &str)],
    log_format: &str,
) -> String {
    let tags: serde_json::Map<String, Value> = tags
        .iter()
        .map(|(key, value)| ((*key).to_string(), json!(value)))
        .collect();
    let (status, created) = call_lambda(
        router,
        region,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": name,
            "Role": FUNCTION_ROLE_ARN,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": {"ZipFile": FUNCTION_ZIP_FILE},
            "MemorySize": memory_mb,
            "LoggingConfig": {"LogFormat": log_format},
            "Tags": Value::Object(tags),
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {name:?}: creating the function must succeed, got {status}: {created}"
    );
    let (status, read) = call_lambda(
        router,
        region,
        "GET",
        &format!("/2015-03-31/functions/{name}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: AWS Lambda must hold the function it created, got {status}: {read}"
    );
    let arn = read["Configuration"]["FunctionArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        arn,
        format!("arn:aws:lambda:{region}:{ACCOUNT}:function:{name}"),
        "case {name:?}: AWS Lambda must report the function's own ARN, got {read}"
    );
    arn
}

/// Publish one version of a function over Lambda's own wire, answering the version number
/// Lambda minted. The function has to be `Active` first, which the suite waits for by POLLING
/// the state Lambda reports rather than by sleeping a span.
pub(crate) async fn publish_function_version(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
) -> String {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        let (status, read) = call_lambda(
            router,
            region,
            "GET",
            &format!("/2015-03-31/functions/{name}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: AWS Lambda must hold the function, got {status}: {read}"
        );
        if read["Configuration"]["State"] == json!("Active") {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {name:?}: the function must become Active, last read {read}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (status, published) = call_lambda(
        router,
        region,
        "POST",
        &format!("/2015-03-31/functions/{name}/versions"),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {name:?}: publishing a version must succeed, got {status}: {published}"
    );
    published["Version"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One AWS Lambda call at the endpoint of `region`: a `restJson1` request as an SDK sends
/// one, whose SigV4 credential scope routes it to Lambda.
pub(crate) async fn call_lambda(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |body| Bytes::from(body.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("lambda.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{region}/lambda/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Record one log event that is NOT a run report in a function version's log stream, the way
/// a handler's own output arrives there: what a function writes to its standard streams lands
/// in the same stream as the report that closes the run.
pub(crate) fn publish_log_line(
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    version: &str,
    days_ago: f64,
    message: &str,
) {
    use service_com_amazonaws_cloudwatchlogs_logs_20140328::state as logs;
    use service_com_amazonaws_lambda_awsgirapiservice::state as lambda;

    let now = ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::now_secs();
    let at_ms = ((now - days_ago * 86_400.0) * 1_000.0) as i64;
    let group_name = lambda::default_log_group(name);
    let stream_name = format!("2026/01/01/[{version}]{days_ago}");
    let state = engine.state::<logs::ComAmazonawsCloudwatchlogsLogs20140328State>();
    let mut store = state.lock();
    let group = store
        .log_groups
        .entry(group_name.clone())
        .or_insert_with(|| logs::LogGroupRecord::new(REGION, &group_name, at_ms));
    let stream = group
        .streams
        .entry(stream_name.clone())
        .or_insert_with(|| logs::LogStreamRecord::new(REGION, &group_name, &stream_name, at_ms));
    let sequence = stream.events.len() as u64;
    stream.events.push(logs::StoredEvent {
        timestamp: at_ms,
        message: message.to_string(),
        masked_message: None,
        ingestion_time: at_ms,
        ingestion_seq: sequence,
        ingest_kms_key_id: None,
        transformed_message: None,
        transform_refused: false,
        entity: None,
    });
    stream.refresh_event_times();
}

/// Record what was observed of one function VERSION's runs where the services that own those
/// observations hold them: the invocations and durations as the `AWS/Lambda` series of the
/// invoked resource, and the memory each run used as the report that closes it, in the log
/// stream of the execution environment that served it.
///
/// Neither series can be written by a client — `PutMetricData` refuses the AWS-reserved
/// namespace space, and a function's run reports are AWS Lambda's own output — so a suite
/// that needs observed runs records them here and reads the recommendation computed from them
/// over the wire, like any client.
pub(crate) fn publish_function_runs(
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    version: &str,
    log_format: &str,
    observed: &[ObservedRuns<'_>],
) {
    use service_com_amazonaws_cloudwatchlogs_logs_20140328::state as logs;
    use service_com_amazonaws_lambda_awsgirapiservice::state as lambda;

    let now = ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::now_secs();
    // The dimension set AWS Lambda publishes an invoked resource's series under: the function,
    // and the resource the invocation addressed — the function itself for the unpublished
    // version, `name:version` for a published one.
    let resource = if version == LATEST_VERSION {
        name.to_string()
    } else {
        format!("{name}:{version}")
    };
    for interval in observed {
        let at = now - interval.days_ago * 86_400.0;
        seed_cloudwatch_series(
            engine,
            LAMBDA_NAMESPACE,
            "Invocations",
            &[("FunctionName", name), ("Resource", resource.as_str())],
            Some("Count"),
            at,
            // A count over the datapoint's period: how many times the function ran in it.
            &[interval.invocations],
        );
        seed_cloudwatch_series(
            engine,
            LAMBDA_NAMESPACE,
            "Duration",
            &[("FunctionName", name), ("Resource", resource.as_str())],
            Some("Milliseconds"),
            at,
            interval.durations_ms,
        );
        if interval.memory_used_mb.is_empty() {
            continue;
        }
        let group_name = lambda::default_log_group(name);
        // The stream of the execution environment that served the runs, whose name states the
        // version that ran them between square brackets, as AWS Lambda names it.
        let stream_name = format!("2026/01/01/[{version}]{}", interval.days_ago);
        let at_ms = (at * 1_000.0) as i64;
        let state = engine.state::<logs::ComAmazonawsCloudwatchlogsLogs20140328State>();
        let mut store = state.lock();
        let group = store
            .log_groups
            .entry(group_name.clone())
            .or_insert_with(|| logs::LogGroupRecord::new(REGION, &group_name, at_ms));
        let stream = group
            .streams
            .entry(stream_name.clone())
            .or_insert_with(|| logs::LogStreamRecord::new(REGION, &group_name, &stream_name, at_ms));
        for (run, used_mb) in interval.memory_used_mb.iter().enumerate() {
            stream.events.push(logs::StoredEvent {
                timestamp: at_ms,
                message: run_report(log_format, run, *used_mb),
                masked_message: None,
                ingestion_time: at_ms,
                ingestion_seq: run as u64,
                ingest_kms_key_id: None,
                transformed_message: None,
                transform_refused: false,
                entity: None,
            });
        }
        stream.refresh_event_times();
    }
}

/// The CloudWatch namespace AWS Lambda publishes a function's metrics in.
const LAMBDA_NAMESPACE: &str = "AWS/Lambda";

// ---------------------------------------------------------------------------
// The Amazon EC2 instances the account RUNS, and the utilization published for them
//
// A Compute Optimizer instance recommendation is computed over the instances Amazon EC2 holds
// for the account and the utilization published for each of them, so a suite that reads one
// puts the instance in the store that OWNS it and the utilization in the metric store, exactly
// as it does for an Amazon EBS volume ([`register_analysed_volumes`]).
// ---------------------------------------------------------------------------

/// The namespace and dimension Amazon EC2 publishes an instance's own series under, and the
/// unit of a percentage series.
///
/// Source: the Amazon EC2 User Guide's instance metrics reference, which publishes the
/// per-instance metrics in the `AWS/EC2` namespace under the `InstanceId` dimension —
/// `CPUUtilization` in Percent, and `NetworkIn`/`NetworkOut` and the disk metrics as counts
/// over the datapoint's period.
pub(crate) const EC2_NAMESPACE: &str = "AWS/EC2";
/// See [`EC2_NAMESPACE`].
pub(crate) const INSTANCE_DIMENSION: &str = "InstanceId";
/// See [`EC2_NAMESPACE`].
pub(crate) const PERCENT_UNIT: &str = "Percent";

/// The namespace and measurement the CLOUDWATCH AGENT publishes a machine's memory under:
/// `mem_used_percent` in the agent's own default namespace, which is the series the Compute
/// Optimizer User Guide names for the memory utilization of an EC2 instance ("Compute Optimizer
/// requires the CloudWatch agent" for memory).
pub(crate) const AGENT_NAMESPACE: &str = "CWAgent";
/// See [`AGENT_NAMESPACE`].
pub(crate) const AGENT_MEMORY_METRIC: &str = "mem_used_percent";

/// The period one datapoint of a COUNT series covers, in seconds: such a series is published as
/// a total over the datapoint's period, so a per-second rate is published as that rate times
/// this span.
pub(crate) const INSTANCE_METRIC_PERIOD_SECS: f64 = 60.0;

/// The `AWS/EC2` series each COUNT metric of this API's own vocabulary is published as, with
/// the unit it carries.
///
/// Source: the same instance metrics reference — `NetworkIn`/`NetworkOut` are "the number of
/// bytes received on"/"sent out on all network interfaces by the instance",
/// `NetworkPacketsIn`/`NetworkPacketsOut` the packets, and `DiskRead*`/`DiskWrite*` the
/// operations and bytes of the instance store volumes — each over the datapoint's period.
const PUBLISHED_RATE_SERIES: &[(&str, &str, &str)] = &[
    ("NETWORK_IN_BYTES_PER_SECOND", "NetworkIn", "Bytes"),
    ("NETWORK_OUT_BYTES_PER_SECOND", "NetworkOut", "Bytes"),
    (
        "NETWORK_PACKETS_IN_PER_SECOND",
        "NetworkPacketsIn",
        "Count",
    ),
    (
        "NETWORK_PACKETS_OUT_PER_SECOND",
        "NetworkPacketsOut",
        "Count",
    ),
    ("DISK_READ_OPS_PER_SECOND", "DiskReadOps", "Count"),
    ("DISK_WRITE_OPS_PER_SECOND", "DiskWriteOps", "Count"),
    ("DISK_READ_BYTES_PER_SECOND", "DiskReadBytes", "Bytes"),
    ("DISK_WRITE_BYTES_PER_SECOND", "DiskWriteBytes", "Bytes"),
];

/// How long before now the utilization of an analysed instance is published: inside every
/// look-back period a preference can put in force, so what the analysis reads does not depend
/// on which period a suite set.
const PUBLISHED_AT_SECS_AGO: f64 = 3_600.0;

/// One Amazon EC2 instance of the account, as a suite declares it: the instance Amazon EC2
/// holds and the utilization published for it, which is everything a recommendation for it is
/// computed from.
#[derive(Debug, Clone)]
pub(crate) struct AnalysedInstanceSpec {
    /// The instance id Amazon EC2 holds it under.
    pub(crate) instance_id: String,
    /// The instance type it runs.
    pub(crate) instance_type: String,
    /// The tags Amazon EC2 holds for it, in order.
    pub(crate) tags: Vec<(String, String)>,
    /// The programs its GUEST runs, which is what an inferred workload type is inferred from.
    pub(crate) programs: Vec<String>,
    /// The percentage series published for it, as `(the MetricName this API reports it as, the
    /// peak observed, the average observed)`.
    pub(crate) percentages: Vec<(String, f64, f64)>,
    /// The COUNT series published for it, as `(the MetricName this API reports it as, the
    /// per-second rate observed)`.
    pub(crate) rates: Vec<(String, f64)>,
}

impl AnalysedInstanceSpec {
    /// An instance of `instance_type`, with no tag, no guest program and no utilization yet.
    pub(crate) fn new(instance_id: &str, instance_type: &str) -> Self {
        Self {
            instance_id: instance_id.to_string(),
            instance_type: instance_type.to_string(),
            tags: Vec::new(),
            programs: Vec::new(),
            percentages: Vec::new(),
            rates: Vec::new(),
        }
    }

    /// The same instance, carrying `tags`.
    pub(crate) fn tagged(mut self, tags: &[(&str, &str)]) -> Self {
        self.tags = tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        self
    }

    /// The same instance, whose guest runs `programs`.
    pub(crate) fn running(mut self, programs: &[&str]) -> Self {
        self.programs = programs.iter().map(|name| (*name).to_string()).collect();
        self
    }

    /// The same instance, with a percentage series observed at `peak` and `average`.
    pub(crate) fn observing(mut self, metric_name: &str, peak: f64, average: f64) -> Self {
        self.percentages
            .push((metric_name.to_string(), peak, average));
        self
    }

    /// The same instance, with a COUNT series observed at `rate` per second.
    pub(crate) fn observing_rate(mut self, metric_name: &str, rate: f64) -> Self {
        self.rates.push((metric_name.to_string(), rate));
        self
    }
}

/// The Amazon EC2 instances every emulator here starts with, and the utilization published for
/// them.
///
/// They span the cases an instance recommendation distinguishes: an instance the analysis would
/// size DOWN (so adopting its option saves), one it would size UP (so its option saves nothing)
/// and one it would leave at the capacity it has (so its option costs what it costs today).
/// They differ in whether Amazon EC2 names them — an instance is named by its `Name` tag, and
/// one carries none — and in what their guests run, which is what an inferred workload type is
/// inferred from.
pub(crate) fn analysed_instance_inventory() -> Vec<AnalysedInstanceSpec> {
    vec![
        // Not much of either resource is in use: the analysis can move the workload to a
        // smaller, cheaper type.
        AnalysedInstanceSpec::new("i-0a1b2c3d4e5f60001", "m5.2xlarge")
            .tagged(&[("Name", "reporting-db"), ("Owner", "TeamA")])
            .running(&["postgres"])
            .observing("Cpu", 22.5, 12.0)
            .observing("Memory", 31.0, 20.0)
            // A series the instance type does not size: the workload's own network traffic.
            .observing_rate("NETWORK_IN_BYTES_PER_SECOND", 1_250_000.0),
        // The workload outgrew the instance: it needs more memory than the type provides, so
        // the analysis moves it to a bigger type, which costs MORE.
        AnalysedInstanceSpec::new("i-0a1b2c3d4e5f60002", "m5.large")
            .tagged(&[("Name", "session-cache")])
            .running(&["redis-server"])
            .observing("Cpu", 88.0, 64.0)
            .observing("Memory", 97.0, 90.0),
        // Already the size its workload needs: no smaller type carries it.
        AnalysedInstanceSpec::new("i-0a1b2c3d4e5f60003", "m5.xlarge")
            .observing("Cpu", 80.0, 60.0)
            .observing("Memory", 80.0, 70.0),
    ]
}

/// The Availability Zone the analysed instances are placed in — a zone of [`REGION`], so they
/// are instances of the Region every suite here signs for.
pub(crate) const ANALYSED_INSTANCE_ZONE: &str = "us-east-1a";

/// Put `instances` into the stores that OWN them: each instance into Amazon EC2's instance
/// store, and the utilization observed on it into the CloudWatch metric store as the series its
/// own publisher writes — the `AWS/EC2` series Amazon EC2 publishes about an instance, and the
/// agent measurement a guest's memory is observed with.
///
/// Every instance Amazon EC2 already held is replaced, so what the account runs is exactly this
/// list: a suite that declares its own inventory reads recommendations for that inventory and
/// nothing else.
pub(crate) fn record_analysed_instances(
    engine: &Arc<engine::InMemoryEngine>,
    instances: &[AnalysedInstanceSpec],
) {
    use service_com_amazonaws_ec2_amazonec2 as ec2;

    let now = ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::now_secs();
    {
        let ec2_state = ec2::state::service_state(&**engine)
            .expect("the in-memory engine carries the account's Amazon EC2 store");
        let mut store = ec2_state.lock();
        store.instances.clear();
        for (index, instance) in instances.iter().enumerate() {
            let mut guest_runtime = ec2::state::GuestRuntime::default();
            for program in &instance.programs {
                guest_runtime.running.insert(program.clone());
            }
            store.instances.insert(
                instance.instance_id.clone(),
                stored_instance_record(
                    &instance.instance_id,
                    &instance.instance_type,
                    index,
                    None,
                    ::std::time::SystemTime::now(),
                    &instance.tags,
                    guest_runtime,
                ),
            );
        }
    }
    for instance in instances {
        publish_instance_utilization(engine, instance, now - PUBLISHED_AT_SECS_AGO);
    }
}

/// Publish the utilization one instance's spec states, at `at_secs`.
///
/// A percentage series is published as the datapoints whose fold is the peak and the average the
/// spec names — the highest reading, and a second reading that puts their mean at the average —
/// because that is what a series observed over a window carries. An average BELOW half the peak
/// cannot be written as two readings that way, so a spec states one at or above it. A COUNT
/// series is published as the total its rate comes to over the period one datapoint covers.
fn publish_instance_utilization(
    engine: &Arc<engine::InMemoryEngine>,
    instance: &AnalysedInstanceSpec,
    at_secs: f64,
) {
    for (metric_name, peak, average) in &instance.percentages {
        assert!(
            *average >= peak / 2.0 && average <= peak,
            "a published series states an average between half its peak and the peak itself, \
             got {average} against {peak}"
        );
        let (namespace, published) = match metric_name.as_str() {
            "Cpu" => (EC2_NAMESPACE, "CPUUtilization"),
            "Memory" => (AGENT_NAMESPACE, AGENT_MEMORY_METRIC),
            other => panic!("no publisher writes a percentage series for {other}"),
        };
        let mut values = vec![*peak];
        if (average - peak).abs() > f64::EPSILON {
            // The reading that puts the mean of the window at the average observed.
            values.push(2.0 * average - peak);
        }
        seed_cloudwatch_series(
            engine,
            namespace,
            published,
            &[(INSTANCE_DIMENSION, &instance.instance_id)],
            Some(PERCENT_UNIT),
            at_secs,
            &values,
        );
    }
    for (metric_name, rate) in &instance.rates {
        let (_, published, unit) = PUBLISHED_RATE_SERIES
            .iter()
            .find(|(reported, _, _)| reported == metric_name)
            .unwrap_or_else(|| panic!("no publisher writes a count series for {metric_name}"));
        seed_cloudwatch_series(
            engine,
            EC2_NAMESPACE,
            published,
            &[(INSTANCE_DIMENSION, &instance.instance_id)],
            Some(unit),
            at_secs,
            // A count over the datapoint's period, which is the rate over it.
            &[rate * INSTANCE_METRIC_PERIOD_SECS],
        );
    }
}


/// The report that closes one run, as AWS Lambda writes it in the format the function's logs
/// are delivered in: the plain-text `REPORT` line the runtime frames, or the structured
/// `platform.report` record. Both state the memory the run used at its peak.
fn run_report(log_format: &str, run: usize, used_mb: f64) -> String {
    if log_format == LOG_FORMAT_JSON {
        return json!({
            "time": "2026-01-01T00:00:00.000Z",
            "type": "platform.report",
            "record": {
                "requestId": format!("00000000-0000-4000-8000-00000000000{run}"),
                "metrics": {"durationMs": 1.0, "billedDurationMs": 1, "maxMemoryUsedMB": used_mb},
                "status": "success",
            },
        })
        .to_string();
    }
    format!(
        "REPORT RequestId: 00000000-0000-4000-8000-00000000000{run}\tDuration: 1.00 ms\tBilled \
         Duration: 1 ms\tMemory Size: 128 MB\tMax Memory Used: {used_mb} MB\t"
    )
}

// ---------------------------------------------------------------------------
// The account's own Amazon EC2 instance records, and the commercial software licenses
// running on them.
//
// A Compute Optimizer license recommendation is computed over the instances Amazon EC2 holds
// for the account and the CloudWatch Application Insights application that watches each
// licensed workload, so a suite that reads one puts the instance in the store that OWNS it
// and the application in Application Insights' own store.
// ---------------------------------------------------------------------------

/// One Amazon EC2 instance record as the stores that own it hold it, built in ONE place so
/// every instance a suite records is the same kind of record: a RUNNING instance of
/// [`ANALYSED_INSTANCE_ZONE`] the clock owes no further move, launched at `launch_time`, with
/// the AMI `image_id` (none for an instance whose launch named no image), the tags Amazon EC2
/// holds for it and the guest runtime its own programs left behind.
fn stored_instance_record(
    instance_id: &str,
    instance_type: &str,
    index: usize,
    image_id: Option<String>,
    launch_time: ::std::time::SystemTime,
    tags: &[(String, String)],
    guest_runtime: service_com_amazonaws_ec2_amazonec2::state::GuestRuntime,
) -> service_com_amazonaws_ec2_amazonec2::state::InstanceRecord {
    use service_com_amazonaws_ec2_amazonec2 as ec2;

    ec2::state::InstanceRecord {
        instance_id: instance_id.to_string(),
        reservation_id: format!("r-{:017x}", index + 1),
        image_id,
        instance_type: instance_type.to_string(),
        key_name: None,
        subnet_id: None,
        security_groups: Vec::new(),
        private_dns_name: format!("ip-10-0-0-{}.ec2.internal", index + 10),
        private_ip: format!("10.0.0.{}", index + 10),
        public_ip: None,
        mapped_public_ipv4: false,
        // A running instance: that is the state Compute Optimizer analyses the workload of,
        // and the clock owes it no further move.
        state: ec2::state::InstanceStateName::Running,
        pending_transition: None,
        state_transition_reason: None,
        state_reason: None,
        queued_reboots: 0,
        last_reboot_queued_at: None,
        boots: Vec::new(),
        guest_files: BTreeMap::new(),
        guest_runtime,
        managed_ssh_keys: Vec::new(),
        boot_due: None,
        diagnostic_interrupts: 0,
        last_diagnostic_interrupt_at: None,
        launch_time,
        ami_launch_index: 0,
        user_data: None,
        placement_az: ANALYSED_INSTANCE_ZONE.to_string(),
        monitoring_state: "disabled".to_string(),
        monitoring_transition: None,
        detail: ec2::state::InstanceDetail::default(),
        architecture: ec2::state::architecture_for(instance_type),
        kernel_id: None,
        ramdisk_id: None,
        source_dest_check: true,
        ebs_optimized: false,
        sriov_net_support: None,
        ena_support: None,
        hibernation_configured: false,
        hibernated: false,
        root_block_device: None,
        data_block_devices: Vec::new(),
        disable_api_termination: false,
        tags: tags
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        launched_volume_tags: Vec::new(),
        launched_interface_tags: Vec::new(),
        client_token: None,
        spot_instance_request_id: None,
        cpu_credits: None,
    }
}

/// The `PlatformDetails`/`UsageOperation` billing pairs of an AMI, from Amazon's own
/// billing-code table ("Understand AMI billing information", the Amazon EC2 User Guide): the
/// hours that INCLUDE a SQL Server license of each edition, and the plain Windows hour that
/// includes none, so a license running on such an instance is one the customer brought.
pub(crate) const BILLING_SQL_SERVER_ENTERPRISE: (&str, &str) =
    ("Windows with SQL Server Enterprise", "RunInstances:0102");
/// See [`BILLING_SQL_SERVER_ENTERPRISE`].
pub(crate) const BILLING_SQL_SERVER_STANDARD: (&str, &str) =
    ("Windows with SQL Server Standard", "RunInstances:0006");
/// See [`BILLING_SQL_SERVER_ENTERPRISE`].
pub(crate) const BILLING_SQL_SERVER_WEB: (&str, &str) =
    ("Windows with SQL Server Web", "RunInstances:0202");
/// See [`BILLING_SQL_SERVER_ENTERPRISE`].
pub(crate) const BILLING_WINDOWS: (&str, &str) = ("Windows", "RunInstances:0002");

/// The `Tier` values of a CloudWatch Application Insights component the suites configure: the
/// plain SQL Server workload, the one running availability groups, and a tier that names no
/// licensed product at all (`Tier`, the model's own vocabulary).
pub(crate) const TIER_SQL_SERVER: &str = "SQL_SERVER";
/// See [`TIER_SQL_SERVER`].
pub(crate) const TIER_SQL_SERVER_ALWAYSON: &str = "SQL_SERVER_ALWAYSON_AVAILABILITY_GROUP";
/// See [`TIER_SQL_SERVER`].
pub(crate) const TIER_DEFAULT: &str = "DEFAULT";

/// One licensed Amazon EC2 instance of the account, as a suite declares it: the instance
/// Amazon EC2 holds, the AMI billing pair that says which commercial software license its hour
/// includes, and the CloudWatch Application Insights application that watches the workload —
/// which is everything a license recommendation for it is computed from.
#[derive(Debug, Clone)]
pub(crate) struct LicensedInstanceSpec {
    /// The instance id Amazon EC2 holds it under.
    pub(crate) instance_id: String,
    /// The instance type it runs, which is what its cores are read off.
    pub(crate) instance_type: String,
    /// The `PlatformDetails` and `UsageOperation` of the AMI it was launched from.
    pub(crate) billing: (String, String),
    /// The resource group of the Application Insights application that watches it.
    pub(crate) resource_group: String,
    /// The `Tier` that application's component for the instance is configured with.
    pub(crate) tier: String,
    /// Whether that component is MONITORED, which only a component configuration turns on.
    pub(crate) monitored: bool,
    /// The user-side issue the application records as blocking its monitoring, for an
    /// application whose monitoring is answering with one.
    pub(crate) remarks: Option<String>,
    /// Whether the instance is RUNNING; a stopped instance runs no workload to analyse.
    pub(crate) running: bool,
    /// Whether Amazon EC2 holds the instance at all: an application may watch a resource the
    /// service that owns it no longer has.
    pub(crate) held_by_ec2: bool,
    /// The Availability Zone Amazon EC2 placed it in, which is what says which REGION the
    /// instance belongs to.
    pub(crate) zone: String,
    /// The tags Amazon EC2 holds for it, in order.
    pub(crate) tags: Vec<(String, String)>,
}

impl LicensedInstanceSpec {
    /// An instance of `instance_type` launched from an AMI whose hour `billing` prices,
    /// watched by a monitored Application Insights component of `resource_group` in the plain
    /// SQL Server tier, running and launched long enough ago for any look-back period.
    pub(crate) fn new(
        instance_id: &str,
        instance_type: &str,
        billing: (&str, &str),
        resource_group: &str,
    ) -> Self {
        Self {
            instance_id: instance_id.to_string(),
            instance_type: instance_type.to_string(),
            billing: (billing.0.to_string(), billing.1.to_string()),
            resource_group: resource_group.to_string(),
            tier: TIER_SQL_SERVER.to_string(),
            monitored: true,
            remarks: None,
            running: true,
            held_by_ec2: true,
            zone: ANALYSED_INSTANCE_ZONE.to_string(),
            tags: Vec::new(),
        }
    }

    /// The same instance, watched by a component of `tier`.
    pub(crate) fn in_tier(mut self, tier: &str) -> Self {
        self.tier = tier.to_string();
        self
    }

    /// The same instance, whose watching component nothing has configured for monitoring.
    pub(crate) fn unmonitored(mut self) -> Self {
        self.monitored = false;
        self
    }

    /// The same instance, whose application records `remarks` blocking its monitoring.
    pub(crate) fn with_remarks(mut self, remarks: &str) -> Self {
        self.remarks = Some(remarks.to_string());
        self
    }

    /// The same instance, STOPPED rather than running.
    pub(crate) fn stopped(mut self) -> Self {
        self.running = false;
        self
    }

    /// The same watched resource, which Amazon EC2 does NOT hold: nothing is put in that
    /// store for it, so only the application that watches it exists.
    pub(crate) fn absent_from_ec2(mut self) -> Self {
        self.held_by_ec2 = false;
        self
    }

    /// The same instance, placed in `zone` — and so an instance of that zone's Region.
    pub(crate) fn in_zone(mut self, zone: &str) -> Self {
        self.zone = zone.to_string();
        self
    }

    /// The same instance, carrying `tags`.
    pub(crate) fn tagged(mut self, tags: &[(&str, &str)]) -> Self {
        self.tags = tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        self
    }
}

/// The licensed Amazon EC2 instances every emulator here starts with.
///
/// They span the cases a license recommendation distinguishes: a license-included Enterprise
/// license whose workload stays inside Standard's feature set (so the license can be
/// downgraded and the move saves money), one already at the edition its workload needs, one
/// whose Enterprise features ARE in use (so there is nothing to downgrade to), a license the
/// customer brought — whose edition AWS bills no hour for — an instance whose Application
/// Insights component nothing has configured for monitoring, and one whose application is
/// answering with an error. They differ in instance type (and so in cores) and in whether
/// Amazon EC2 holds tags for them.
pub(crate) fn licensed_instance_inventory() -> Vec<LicensedInstanceSpec> {
    vec![
        LicensedInstanceSpec::new(
            "i-0a1b2c3d4e5f70001",
            "r5.4xlarge",
            BILLING_SQL_SERVER_ENTERPRISE,
            "sql-reporting",
        )
        .tagged(&[("Owner", "TeamA"), ("Environment", "production")]),
        LicensedInstanceSpec::new(
            "i-0a1b2c3d4e5f70002",
            "m5.2xlarge",
            BILLING_SQL_SERVER_STANDARD,
            "sql-orders",
        )
        .tagged(&[("Owner", "TeamB")]),
        LicensedInstanceSpec::new(
            "i-0a1b2c3d4e5f70003",
            "m5.xlarge",
            BILLING_WINDOWS,
            "sql-analytics",
        ),
        LicensedInstanceSpec::new(
            "i-0a1b2c3d4e5f70004",
            "m5.large",
            BILLING_SQL_SERVER_STANDARD,
            "sql-staging",
        )
        .unmonitored()
        .tagged(&[("Owner", "TeamB")]),
        LicensedInstanceSpec::new(
            "i-0a1b2c3d4e5f70005",
            "c5.2xlarge",
            BILLING_SQL_SERVER_ENTERPRISE,
            "sql-billing",
        )
        .with_remarks("Amazon CloudWatch Application Insights could not read the workload."),
        LicensedInstanceSpec::new(
            "i-0a1b2c3d4e5f70006",
            "r5.xlarge",
            BILLING_SQL_SERVER_ENTERPRISE,
            "sql-availability",
        )
        .in_tier(TIER_SQL_SERVER_ALWAYSON),
    ]
}

/// How long ago the licensed instances a suite records were LAUNCHED: long enough ago that
/// every look-back period a preference can put in force is a period the instance existed for.
const LICENSED_INSTANCE_AGE: Duration = Duration::from_secs(120 * 24 * 60 * 60);

/// Put `licensed` into the stores that OWN them: each instance (and the AMI whose billing pair
/// says what its hour licenses) into Amazon EC2's own store, and the application that watches
/// its workload into CloudWatch Application Insights' own store.
///
/// Instances Amazon EC2 already holds are LEFT in place, so a suite can record licensed
/// instances beside the analysed inventory ([`record_analysed_instances`], which replaces it).
pub(crate) fn record_licensed_instances(
    engine: &Arc<engine::InMemoryEngine>,
    licensed: &[LicensedInstanceSpec],
) {
    use service_com_amazonaws_applicationinsights_ec2windowsbarleyservice as insights;
    use service_com_amazonaws_ec2_amazonec2 as ec2;

    {
        let ec2_state = ec2::state::service_state(&**engine)
            .expect("the in-memory engine carries the account's Amazon EC2 store");
        let mut store = ec2_state.lock();
        for (index, instance) in licensed.iter().enumerate() {
            if !instance.held_by_ec2 {
                continue;
            }
            // The AMI the instance was launched from: AWS states the commercial software its
            // hour pays for on the image's billing pair, which no client call writes.
            let image_id = store.insert_image(ec2::state::ImageSpec {
                name: format!("{}-image", instance.instance_id),
                platform: Some(ec2::state::IMAGE_PLATFORM_WINDOWS.to_string()),
                platform_details: instance.billing.0.clone(),
                usage_operation: instance.billing.1.clone(),
                ..ec2::state::ImageSpec::default()
            });
            let launched = ::std::time::SystemTime::now() - LICENSED_INSTANCE_AGE;
            let mut record = stored_instance_record(
                &instance.instance_id,
                &instance.instance_type,
                index + licensed.len(),
                Some(image_id),
                launched,
                &instance.tags,
                ec2::state::GuestRuntime::default(),
            );
            record.placement_az = instance.zone.clone();
            if !instance.running {
                record.state = ec2::state::InstanceStateName::Stopped;
            }
            store
                .instances
                .insert(instance.instance_id.clone(), record);
        }
    }

    let insights_state = insights::state::service_state(&**engine)
        .expect("the in-memory engine carries the account's Application Insights store");
    let mut store = insights_state.lock();
    for instance in licensed {
        let resource_arn = instance_arn(&instance.instance_id);
        let component = insights::state::Component {
            component_name: resource_arn.clone(),
            resource_list: vec![resource_arn.clone()],
            resource_type: Some(insights::state::RESOURCE_TYPE_EC2_INSTANCE.to_string()),
            os_type: None,
            tier: instance.tier.clone(),
            monitor: instance.monitored,
            component_remarks: None,
            component_configuration: None,
            origin: insights::state::ComponentOrigin::Discovered,
        };
        let application = store
            .applications
            .entry(instance.resource_group.clone())
            .or_insert_with(|| insights::state::Application {
                resource_group_name: instance.resource_group.clone(),
                account_id: ACCOUNT.to_string(),
                ops_center_enabled: None,
                cwe_monitor_enabled: None,
                auto_config_enabled: None,
                ops_item_sns_topic_arn: None,
                sns_notification_arn: None,
                attach_missing_permission: None,
                discovery_type: Some(
                    insights::state::DISCOVERY_TYPE_RESOURCE_GROUP_BASED.to_string(),
                ),
                remarks: instance.remarks.clone(),
                tags: Vec::new(),
                components: BTreeMap::new(),
                // Onboarded: the span the create owes has already passed, so the application
                // is as configured as its components are.
                onboarded_at: ::std::time::SystemTime::now()
                    - insights::state::ONBOARDING_SPAN,
            });
        application.components.insert(resource_arn, component);
    }
}

