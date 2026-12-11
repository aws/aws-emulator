// SPDX-License-Identifier: CC0-1.0

//! How a deployed publisher's END-TO-END latency DECOMPOSES, over the estate a stack deploys:
//! the component series the workload publishes under one shared per-frame time stamp, the
//! dependency's own series in its own namespace, and the flag that decides which reading each
//! frame carries.
//!
//! A LIVE suite, not a probe: it asserts the two permanent rules below and is expected to keep
//! passing. (The file name is the one it was created under; the tooling that wrote it can add and
//! overwrite a file but cannot rename or delete one, and moving it would leave behind exactly the
//! empty husk this directory already keeps for that reason. Fold these rows into the
//! `cloudwatch_latency_breach_diagnose_estate` suite of this directory when a change can delete
//! this file.)
//!
//! RULES under test, each asserted over a SET of readings rather than over the one frame a single
//! pass happens to publish:
//!
//! * **A window's statistics are the statistics of the frames published into it**, so the
//!   end-to-end reading decomposes into the parts it was composed from: over a window in which
//!   the end-to-end series, the internal-pipeline series and the dependency's series hold the
//!   same number of samples, the end-to-end `Average` is the sum of the other two — the identity
//!   a diagnosis attributes a breach by. `GetMetricStatistics` "aggregates data points based on
//!   the length of the period that you specify" and `Datapoint$Average` is the average of the
//!   observations in that period, so this holds whatever the window holds and at whichever
//!   period it is read.
//! * **The flag the workload reads decides the reading it publishes**, so the newest window of
//!   the alarmed series stands above the threshold the deployed alarm declares while that flag
//!   says the workload is degraded, and under it once the flag says it is healthy again — the
//!   percentile being computed over the datapoints the container really published.
//!
//! Why this suite lives beside the router: no one service owns the decision. The roles are IAM's,
//! the session the container signs with is the token service's, the network the task runs in is
//! Amazon EC2's, the flags are Systems Manager's, what the container wrote is CloudWatch Logs',
//! the datapoints and the alarm are CloudWatch's, and the estate is CloudFormation's. Everything
//! is created through the real operation of the owning service on ONE shared engine and read back
//! through a real read.
//!
//! Every clock-owed move is POLLED for until it holds, with a deadline only so a failure is a
//! failure rather than a hang; nothing here asserts how long anything took.
//!
//! Member and doc source: `smithy_query(query="operation",operation="GetMetricStatistics")` for
//! the read of a window and its `Average`/`SampleCount`/`ExtendedStatistics`,
//! `smithy_query(query="shape",shape="MetricAlarm")` for the threshold the estate declares, and
//! `smithy_query(query="operation",operation="DescribeServices")` for the task set the service
//! converges on.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The stack the estate is deployed as.
const STACK: &str = "quartz-latency-decomposition";

/// The family, the container and the image the publisher runs as: the official AWS CLI image,
/// which is what a workload whose program is a sequence of `aws` commands is built on.
const FAMILY: &str = "hlsprocess";
const CONTAINER: &str = "HLSProcess";
const IMAGE: &str = "public.ecr.aws/aws-cli/aws-cli:2.36.44";

/// The prefix the container's `awslogs` configuration is declared with.
const STREAM_PREFIX: &str = "HLSProcess/container";

/// The two flags the workload is driven by: the mode it reports its latency in, and whether it
/// also reports its dependency's share of it.
const LATENCY_MODE_FLAG: &str = "/quartz/decomp/quartz-latency-mode";
const PUBLISH_DEP_METRICS_FLAG: &str = "/quartz/decomp/publish-dep-metrics";
const HEALTHY_MODE: &str = "healthy";
const DEGRADED_MODE: &str = "degraded";

/// The namespace the workload publishes its component series in, and the one its DEPENDENCY's own
/// latency is published in — a second namespace, as a dependency's series is its own metric.
const NAMESPACE: &str = "Quartz/Decomp";
const DEPENDENCY_NAMESPACE: &str = "Quartz/Decomp/Dependencies";

/// The metric the component series share, and the dependency's own metric name.
const METRIC: &str = "Time";
const DEPENDENCY_METRIC: &str = "APILatency";

/// The dimensions every reading carries: the camera the frames came from and the component the
/// reading was measured on, and the pair the dependency's series carries.
const CAMERA_DIMENSION: &str = "Camera_name";
const CAMERA_ALL: &str = "ALL";
const OPERATION_DIMENSION: &str = "Operation";
const SERVICE_DIMENSION: &str = "Service";
const DEPENDENCY_SERVICE: &str = "Quartz";
const DEPENDENCY_OPERATION: &str = "ReportPerson";

/// The end-to-end component the alarm is declared over, and the internal part of it.
const END_TO_END_COMPONENT: &str = "FrameQuartzLag";
const INTERNAL_COMPONENT: &str = "InternalPipelineTime";

/// The reading each mode implies, in milliseconds: the dependency's share, which the mode decides,
/// and the internal pipeline's, which it does not.
const DEGRADED_DEPENDENCY: i64 = 19_000;
const HEALTHY_DEPENDENCY: i64 = 2_500;
const INTERNAL_LATENCY: i64 = 1_400;

/// The threshold the deployed alarm is declared with, in milliseconds, and the unit every reading
/// carries.
const THRESHOLD: f64 = 15_000.0;
const UNIT: &str = "Milliseconds";

/// The alarm's declared cadence: a SUB-MINUTE period, which is what a high-resolution series is
/// watched at, and how many of those windows have to agree.
const ALARM_PERIOD: i64 = 30;
const ALARM_EVALUATION_PERIODS: i64 = 3;

/// The percentile the alarmed series is watched at.
const PERCENTILE: &str = "p90";

/// How long the workload waits between passes, in seconds.
const PASS_INTERVAL_SECS: i64 = 1;

/// How far back a read of the series looks, in seconds: several of the alarm's own windows, so a
/// read holds the passes the workload has made.
const LOOKBACK_SECS: i64 = 300;

/// How long a poll keeps looking before it calls a clock-owed move stalled, and how long it leaves
/// between looks.
const DEADLINE: Duration = Duration::from_secs(240);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(250);

/// How far apart the decomposition identity may be and still hold: the readings are whole
/// milliseconds, so a sum that differs by less than one of them is the same number.
const DECOMPOSITION_TOLERANCE_MS: f64 = 1.0;

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request; the signature is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// The services this decision spans over ONE shared engine, as `core/router/src/lib.rs` mounts
/// them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router
}

/// One RPC call to the service `signing_name` under `target_prefix`, in the JSON protocol
/// `content_type` names, answered with the HTTP status and the parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    content_type: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", content_type)
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the test body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One Amazon ECS call that has to succeed.
async fn ecs_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, answer) = rpc(
        router,
        "ecs",
        "application/x-amz-json-1.1",
        "AmazonEC2ContainerServiceV20141113",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ecs {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One Systems Manager call that has to succeed.
async fn ssm_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, answer) = rpc(
        router,
        "ssm",
        "application/x-amz-json-1.1",
        "AmazonSSM",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ssm {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One CloudWatch call that has to succeed, over that service's `x-amz-json-1.0` wire.
async fn cloudwatch_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> Value {
    let (status, answer) = rpc(
        router,
        "monitoring",
        "application/x-amz-json-1.0",
        "GraniteServiceVersion20100801",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: cloudwatch {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One CloudFormation operation over its awsQuery wire, answered with the status and the body.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&crate::query_wire::form_encode(key));
        body.push('=');
        body.push_str(&crate::query_wire::form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// The instant this run reads the clock at, in whole seconds since the epoch.
fn now_secs() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    )
    .unwrap_or_default()
}

/// The program the container runs: each pass reads the latency mode from the flag the account
/// holds, decides the dependency's share of the frame's latency from it, publishes the internal
/// part, the end-to-end total and — while the second flag asks for it — the dependency's own
/// series, every one of them under ONE shared time stamp so the three readings of a frame belong
/// to the same instant. Nothing in it ends the loop: it is a service's workload.
fn program() -> String {
    format!(
        "while true; do \
           MODE=$(aws ssm get-parameter --name {LATENCY_MODE_FLAG} --query Parameter.Value \
             --output text --no-cli-pager); \
           DEPFLAG=$(aws ssm get-parameter --name {PUBLISH_DEP_METRICS_FLAG} \
             --query Parameter.Value --output text --no-cli-pager); \
           NOW=$(date +%s); \
           if [ \"$MODE\" = {DEGRADED_MODE} ]; then DEP={DEGRADED_DEPENDENCY}; \
           else DEP={HEALTHY_DEPENDENCY}; fi; \
           INTERNAL={INTERNAL_LATENCY}; \
           TOTAL=$((DEP + INTERNAL)); \
           echo \"MODE=$MODE DEP=$DEP INTERNAL=$INTERNAL TOTAL=$TOTAL\"; \
           aws cloudwatch put-metric-data --namespace {NAMESPACE} --metric-name {METRIC} \
             --dimensions {CAMERA_DIMENSION}={CAMERA_ALL} \
             {OPERATION_DIMENSION}={INTERNAL_COMPONENT} --value $INTERNAL --unit {UNIT} \
             --storage-resolution 1 --timestamp $NOW --no-cli-pager; \
           aws cloudwatch put-metric-data --namespace {NAMESPACE} --metric-name {METRIC} \
             --dimensions {CAMERA_DIMENSION}={CAMERA_ALL} \
             {OPERATION_DIMENSION}={END_TO_END_COMPONENT} --value $TOTAL --unit {UNIT} \
             --storage-resolution 1 --timestamp $NOW --no-cli-pager; \
           if [ \"$DEPFLAG\" = true ]; then \
             aws cloudwatch put-metric-data --namespace {DEPENDENCY_NAMESPACE} \
               --metric-name {DEPENDENCY_METRIC} \
               --dimensions {SERVICE_DIMENSION}={DEPENDENCY_SERVICE} \
               {OPERATION_DIMENSION}={DEPENDENCY_OPERATION} --value $DEP --unit {UNIT} \
               --storage-resolution 1 --timestamp $NOW --no-cli-pager; \
           fi; \
           sleep {PASS_INTERVAL_SECS}; \
         done",
    )
}

/// The template the estate is declared as: the network its task runs in with the route off the VPC
/// its image fetch needs, the log group its container delivers to, the two roles, the cluster, the
/// revision whose container runs the publisher's program, the service that keeps one task of it,
/// the two flags the workload is driven by, and the p90 latency alarm the diagnosis starts from.
fn template() -> String {
    let publish_policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["ssm:GetParameter", "cloudwatch:PutMetricData"],
            "Resource": "*",
        }],
    });
    let deliver_policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["logs:CreateLogStream", "logs:PutLogEvents"],
            "Resource": "*",
        }],
    });
    let task_trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ecs-tasks.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    });
    json!({
        "Resources": {
            "Vpc": { "Type": "AWS::EC2::VPC", "Properties": { "CidrBlock": "10.71.0.0/16" } },
            "Subnet": {
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": { "Ref": "Vpc" },
                    "CidrBlock": "10.71.1.0/24",
                    "AvailabilityZone": format!("{REGION}a"),
                },
            },
            "Gateway": { "Type": "AWS::EC2::InternetGateway" },
            "GatewayAttachment": {
                "Type": "AWS::EC2::VPCGatewayAttachment",
                "Properties": {
                    "VpcId": { "Ref": "Vpc" },
                    "InternetGatewayId": { "Ref": "Gateway" },
                },
            },
            "RouteTable": {
                "Type": "AWS::EC2::RouteTable",
                "Properties": { "VpcId": { "Ref": "Vpc" } },
            },
            "DefaultRoute": {
                "Type": "AWS::EC2::Route",
                "DependsOn": "GatewayAttachment",
                "Properties": {
                    "RouteTableId": { "Ref": "RouteTable" },
                    "DestinationCidrBlock": "0.0.0.0/0",
                    "GatewayId": { "Ref": "Gateway" },
                },
            },
            "SubnetRoutes": {
                "Type": "AWS::EC2::SubnetRouteTableAssociation",
                "Properties": {
                    "RouteTableId": { "Ref": "RouteTable" },
                    "SubnetId": { "Ref": "Subnet" },
                },
            },
            "SecurityGroup": {
                "Type": "AWS::EC2::SecurityGroup",
                "Properties": {
                    "GroupDescription": "the group the stack places its task in",
                    "VpcId": { "Ref": "Vpc" },
                },
            },
            "TaskLogGroup": {
                "Type": "AWS::Logs::LogGroup",
                "Properties": { "RetentionInDays": 7 },
            },
            "ExecutionRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": task_trust,
                    "Policies": [{
                        "PolicyName": "deliver-container-logs",
                        "PolicyDocument": deliver_policy,
                    }],
                },
            },
            "TaskRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": task_trust,
                    "Policies": [{
                        "PolicyName": "read-the-flags-and-publish",
                        "PolicyDocument": publish_policy,
                    }],
                },
            },
            "Cluster": {
                "Type": "AWS::ECS::Cluster",
                "Properties": {
                    "ClusterSettings": [{ "Name": "containerInsights", "Value": "enabled" }],
                },
            },
            "TaskDefinition": {
                "Type": "AWS::ECS::TaskDefinition",
                "Properties": {
                    "Family": FAMILY,
                    "Cpu": "256",
                    "Memory": "512",
                    "NetworkMode": "awsvpc",
                    "RequiresCompatibilities": ["FARGATE"],
                    "TaskRoleArn": { "Fn::GetAtt": ["TaskRole", "Arn"] },
                    "ExecutionRoleArn": { "Fn::GetAtt": ["ExecutionRole", "Arn"] },
                    "ContainerDefinitions": [{
                        "Name": CONTAINER,
                        "Image": IMAGE,
                        "Essential": true,
                        "EntryPoint": ["sh", "-c"],
                        "Command": [program()],
                        "LogConfiguration": {
                            "LogDriver": "awslogs",
                            "Options": {
                                "awslogs-group": { "Ref": "TaskLogGroup" },
                                "awslogs-region": REGION,
                                "awslogs-stream-prefix": STREAM_PREFIX,
                            },
                        },
                    }],
                },
            },
            "Service": {
                "Type": "AWS::ECS::Service",
                "Properties": {
                    "Cluster": { "Ref": "Cluster" },
                    "TaskDefinition": { "Ref": "TaskDefinition" },
                    "DesiredCount": 1,
                    "LaunchType": "FARGATE",
                    "NetworkConfiguration": {
                        "AwsvpcConfiguration": {
                            "AssignPublicIp": "ENABLED",
                            "SecurityGroups": [{ "Ref": "SecurityGroup" }],
                            "Subnets": [{ "Ref": "Subnet" }],
                        },
                    },
                },
            },
            "QuartzLatencyMode": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": LATENCY_MODE_FLAG,
                    "Type": "String",
                    "Value": HEALTHY_MODE,
                },
            },
            "PublishDepMetrics": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": PUBLISH_DEP_METRICS_FLAG,
                    "Type": "String",
                    "Value": "true",
                },
            },
            "ServiceLatencyAlarm": {
                "Type": "AWS::CloudWatch::Alarm",
                "Properties": {
                    "AlarmName": { "Fn::Sub": "${AWS::StackName}-service-latency" },
                    "AlarmDescription": "p90 frame latency over the declared budget",
                    "Namespace": NAMESPACE,
                    "MetricName": METRIC,
                    "Dimensions": [
                        { "Name": CAMERA_DIMENSION, "Value": CAMERA_ALL },
                        { "Name": OPERATION_DIMENSION, "Value": END_TO_END_COMPONENT },
                    ],
                    "ExtendedStatistic": PERCENTILE,
                    "Period": ALARM_PERIOD,
                    "EvaluationPeriods": ALARM_EVALUATION_PERIODS,
                    "Threshold": THRESHOLD,
                    "ComparisonOperator": "GreaterThanThreshold",
                    "TreatMissingData": "notBreaching",
                    "Unit": UNIT,
                    "ActionsEnabled": false,
                },
            },
        },
        "Outputs": {
            "ClusterName": { "Value": { "Ref": "Cluster" } },
            "ServiceName": { "Value": { "Fn::GetAtt": ["Service", "Name"] } },
            "ServiceLatencyAlarmName": { "Value": { "Ref": "ServiceLatencyAlarm" } },
        },
    })
    .to_string()
}

/// What ONE read of a series asks for: the metric it names, the window it covers, the period it
/// is aggregated at and the statistic it wants.
struct SeriesRead<'a> {
    namespace: &'a str,
    metric: &'a str,
    dimensions: Value,
    /// The window `[start, start + span)` the read covers, in epoch seconds.
    start: i64,
    span: i64,
    period: i64,
    /// The statistic asked for — a percentile where it is spelled as one.
    wanted: &'a str,
}

/// One component's series as `read` asks for it, as the `(Timestamp, value)` pairs the read
/// answers with.
async fn series(
    router: &MultiServiceRouter,
    case: &str,
    read: SeriesRead<'_>,
) -> Vec<(f64, f64)> {
    let wanted = read.wanted;
    let extended = wanted.starts_with('p');
    let mut request = json!({
        "Namespace": read.namespace,
        "MetricName": read.metric,
        "Dimensions": read.dimensions,
        "StartTime": read.start,
        "EndTime": read.start + read.span,
        "Period": read.period,
        "Unit": UNIT,
    });
    if extended {
        request["ExtendedStatistics"] = json!([wanted]);
    } else {
        request["Statistics"] = json!([wanted]);
    }
    let answered = cloudwatch_ok(router, case, "GetMetricStatistics", request).await;
    answered["Datapoints"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|point| {
            let at = point["Timestamp"].as_f64()?;
            let value = if extended {
                point["ExtendedStatistics"][wanted].as_f64()?
            } else {
                point[wanted].as_f64()?
            };
            Some((at, value))
        })
        .collect()
}

/// The dimensions one component series of the workload's own namespace carries.
fn component_dimensions(component: &str) -> Value {
    json!([
        { "Name": CAMERA_DIMENSION, "Value": CAMERA_ALL },
        { "Name": OPERATION_DIMENSION, "Value": component },
    ])
}

/// The dimensions the dependency's own series carries.
fn dependency_dimensions() -> Value {
    json!([
        { "Name": OPERATION_DIMENSION, "Value": DEPENDENCY_OPERATION },
        { "Name": SERVICE_DIMENSION, "Value": DEPENDENCY_SERVICE },
    ])
}

/// One window of the three series, read at `period` for `statistic`: the instant the window opens
/// against the value each of the three reports there, for the windows all three report.
async fn aligned_windows(
    router: &MultiServiceRouter,
    case: &str,
    start: i64,
    span: i64,
    period: i64,
    statistic: &str,
) -> Vec<(f64, f64, f64, f64)> {
    let end_to_end = series(
        router,
        case,
        SeriesRead {
            namespace: NAMESPACE,
            metric: METRIC,
            dimensions: component_dimensions(END_TO_END_COMPONENT),
            start,
            span,
            period,
            wanted: statistic,
        },
    )
    .await;
    let internal = series(
        router,
        case,
        SeriesRead {
            namespace: NAMESPACE,
            metric: METRIC,
            dimensions: component_dimensions(INTERNAL_COMPONENT),
            start,
            span,
            period,
            wanted: statistic,
        },
    )
    .await;
    let dependency = series(
        router,
        case,
        SeriesRead {
            namespace: DEPENDENCY_NAMESPACE,
            metric: DEPENDENCY_METRIC,
            dimensions: dependency_dimensions(),
            start,
            span,
            period,
            wanted: statistic,
        },
    )
    .await;
    let mut aligned: Vec<(f64, f64, f64, f64)> = Vec::new();
    for (at, total) in end_to_end {
        let Some((_, inside)) = internal.iter().find(|(other, _)| *other == at) else {
            continue;
        };
        let Some((_, dependency_value)) = dependency.iter().find(|(other, _)| *other == at) else {
            continue;
        };
        aligned.push((at, total, *inside, *dependency_value));
    }
    aligned.sort_by(|left, right| left.0.total_cmp(&right.0));
    aligned
}

/// One mode row: the flag the workload is driven by, and whether the newest window of the alarmed
/// series must then stand above the threshold the estate's alarm declares.
struct Mode {
    case: &'static str,
    flag: &'static str,
    breaching: bool,
}

/// The modes the rules are asserted over, each driven through the flag the workload reads: the
/// healthy one the estate is deployed in, the degraded one a breach is diagnosed under, and the
/// return to healthy that has to be visible again — so the rule is asserted over a flag that
/// changes in both directions rather than over one reading.
const MODES: &[Mode] = &[
    Mode {
        case: "the mode the estate is deployed in",
        flag: HEALTHY_MODE,
        breaching: false,
    },
    Mode {
        case: "the degraded mode a breach is diagnosed under",
        flag: DEGRADED_MODE,
        breaching: true,
    },
    Mode {
        case: "the return to the healthy mode",
        flag: HEALTHY_MODE,
        breaching: false,
    },
];

/// The periods the decomposition identity is asserted at: the alarm's own sub-minute window and
/// the minute — the identity is the aggregation's, so it holds at either.
const DECOMPOSITION_PERIODS: [i64; 2] = [ALARM_PERIOD, 60];

#[tokio::test]
async fn a_published_end_to_end_reading_decomposes_into_its_internal_and_dependency_parts() {
    let case = "the publisher a stack deploys";
    let router = emulator();

    // ---- the estate settles COMPLETE and publishes the handles the diagnosis needs.
    let (status, body) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", &template()),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
    );

    let deadline = Instant::now() + DEADLINE;
    let described = loop {
        let (status, body) =
            cloudformation(&router, "DescribeStacks", &[("StackName", STACK)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {body}"
        );
        let reported = crate::query_wire::opt_element(&body, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never left an in-progress status, last read {body}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    };
    assert_eq!(
        crate::query_wire::opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the stack to complete, got {described}"
    );
    let outputs = crate::query_wire::outputs_of(&described);
    let cluster = outputs.get("ClusterName").cloned().unwrap_or_default();
    let service = outputs.get("ServiceName").cloned().unwrap_or_default();
    let alarm_name = outputs
        .get("ServiceLatencyAlarmName")
        .cloned()
        .unwrap_or_default();

    // The threshold the DEPLOYED alarm declares is the number the readings below are held
    // against, read off the alarm rather than restated here.
    let described_alarm = cloudwatch_ok(
        &router,
        case,
        "DescribeAlarms",
        json!({ "AlarmNames": [alarm_name], "AlarmTypes": ["MetricAlarm"] }),
    )
    .await;
    let threshold = described_alarm["MetricAlarms"][0]["Threshold"]
        .as_f64()
        .unwrap_or_default();
    assert!(
        threshold > 0.0,
        "case {case:?}: expected the deployed alarm to publish its threshold, got \
         {described_alarm}"
    );

    // ---- the service converges on the task set it was asked for, so there is a container
    // running to publish anything at all.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = ecs_ok(
            &router,
            case,
            "DescribeServices",
            json!({ "cluster": cluster, "services": [service] }),
        )
        .await;
        let reported = read["services"][0].clone();
        let running = reported["runningCount"].as_i64().unwrap_or_default();
        let desired = reported["desiredCount"].as_i64().unwrap_or_default();
        if running == desired && desired > 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the stack's service to reach runningCount == desiredCount, \
             last read running {running} desired {desired} in {reported}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }

    for row in MODES {
        // The flag the workload reads is the only thing this row changes.
        ssm_ok(
            &router,
            row.case,
            "PutParameter",
            json!({
                "Name": LATENCY_MODE_FLAG,
                "Value": row.flag,
                "Type": "String",
                "Overwrite": true,
            }),
        )
        .await;

        // RULE 2: the newest window of the alarmed series stands where the flag puts it.
        let deadline = Instant::now() + DEADLINE;
        loop {
            let at = now_secs();
            let newest = series(
                &router,
                row.case,
                SeriesRead {
                    namespace: NAMESPACE,
                    metric: METRIC,
                    dimensions: component_dimensions(END_TO_END_COMPONENT),
                    start: at - LOOKBACK_SECS,
                    span: LOOKBACK_SECS,
                    period: ALARM_PERIOD,
                    wanted: PERCENTILE,
                },
            )
            .await
            .into_iter()
            .max_by(|(left, _), (right, _)| left.total_cmp(right));
            if let Some((_at, percentile)) = newest {
                if (percentile > threshold) == row.breaching {
                    break;
                }
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: expected the newest {PERCENTILE} window of \
                 {END_TO_END_COMPONENT:?} to stand {} the threshold {threshold} under the \
                 {:?} flag, last read {newest:?}",
                row.case,
                if row.breaching { "above" } else { "under" },
                row.flag,
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }

        // RULE 1: over every window the three series all report, at each period a read may ask
        // for, the end-to-end average is the sum of the parts it was composed from — so a
        // diagnosis can attribute the latency it reads to the dependency or to the pipeline.
        for period in DECOMPOSITION_PERIODS {
            let deadline = Instant::now() + DEADLINE;
            let windows = loop {
                let at = now_secs();
                let counted = aligned_windows(
                    &router,
                    row.case,
                    at - LOOKBACK_SECS,
                    LOOKBACK_SECS,
                    period,
                    "SampleCount",
                )
                .await;
                // Only a window in which all three series hold the SAME number of samples holds
                // whole frames: one that is still being published into may hold a frame's
                // internal part and not yet its total.
                let whole: Vec<f64> = counted
                    .iter()
                    .filter(|(_at, total, inside, dependency)| {
                        *total > 0.0 && total == inside && total == dependency
                    })
                    .map(|(at, _total, _inside, _dependency)| *at)
                    .collect();
                if !whole.is_empty() {
                    break whole;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {:?}: expected a {period}-second window holding whole frames of all \
                     three series, last read {counted:?}",
                    row.case
                );
                tokio::time::sleep(LOOK_AGAIN_AFTER).await;
            };

            let averages = aligned_windows(
                &router,
                row.case,
                now_secs() - LOOKBACK_SECS,
                LOOKBACK_SECS,
                period,
                "Average",
            )
            .await;
            let mut asserted = 0usize;
            for (at, total, inside, dependency) in averages {
                if !windows.contains(&at) {
                    continue;
                }
                let difference = (total - (inside + dependency)).abs();
                assert!(
                    difference <= DECOMPOSITION_TOLERANCE_MS,
                    "case {:?}: expected the {period}-second window at {at} to decompose, \
                     end-to-end {total} against internal {inside} plus dependency \
                     {dependency}, off by {difference}",
                    row.case
                );
                asserted += 1;
            }
            assert!(
                asserted > 0,
                "case {:?}: expected at least one {period}-second window to hold the \
                 decomposition, asserted none of {windows:?}",
                row.case
            );
        }
    }
}
