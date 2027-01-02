// SPDX-License-Identifier: CC0-1.0

//! The PARTITION segment of an ARN a request supplies, driven end to end over the shared wire
//! harness in [`crate::ecs_wire`] — the same front door a client uses.
//!
//! THE RULE UNDER TEST: an ARN is a WHOLE identifier, and its first segment is the partition
//! the resource lives in. A partition is an Amazon Web Services namespace of its own, and an
//! endpoint of one partition serves no resource of another, so a reference spelled as an ARN of
//! this service's namespace (`smithy_query(query="doc", shape="StopTaskRequest", member="task")`
//! — "The task ID or full Amazon Resource Name (ARN) of the task to stop") is refused for that
//! segment BEFORE it is resolved against anything this store holds: HTTP 400 with the fixed
//! sentence `Invalid partition in ARN`, never a not-found about the resource it names. The
//! caller's remedy is the identifier it sent, and a not-found would have it retry or poll for a
//! resource that could never be addressed.
//!
//! The rows span what the rule generalises over: the partition the ARN names (the partitions of
//! the AWS General Reference's partition table, plus values that are no partition code at all),
//! the operation and the MEMBER kind the identifier reaches it through (a task reference, a
//! cluster reference, a service reference, a container-instance reference), and the shape of the
//! resource path the ARN carries. The controls pin the ORDER this segment is decided in: this
//! endpoint's own partition is resolved as the identifier it is, an ARN of another Region is
//! still refused for its Region, and an ARN of ANOTHER SERVICE's namespace is still refused for
//! that namespace — such a value is not this member's ARN form at all, so its partition is not
//! this service's to judge.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    answered, cluster_with_capacity, ok, refusal, register_definition, service, ACCOUNT,
    SIGNED_REGION,
};

/// The cluster every row below addresses.
const CLUSTER: &str = "partitionscope";

/// The task-definition family the live task of the fixture runs.
const FAMILY: &str = "partitionscopefamily";

/// The service the service-shaped rows name.
const SERVICE: &str = "partitionscopeservice";

/// A task id of the form a launch mints: 32 hexadecimal digits.
const TASK_ID: &str = "0123456789abcdef0123456789abcdef";

/// A container-instance id of the form a registration mints.
const INSTANCE_ID: &str = "fedcba9876543210fedcba9876543210";

/// The sentence an ARN of another partition is refused with. FIXED text, naming nothing of the
/// request: what is wrong with the value is the partition it spells, which the caller can see in
/// the identifier it sent.
const INVALID_PARTITION: &str = "Invalid partition in ARN";

/// The sentence an ARN of another Region is refused with, which the controls show still belongs
/// to that segment.
const INVALID_REGION: &str = "Invalid Region in ARN";

/// The sentence an ARN of another service's namespace is refused with, which the controls show
/// is still answered ahead of the partition.
const INVALID_SERVICE: &str = "Invalid service in ARN";

/// The error class these refusals carry on the client-facing operations.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The error class the AGENT-facing operations answer an ARN whose address segments are not this
/// endpoint's with (`crate::ops::discover_poll_endpoint`, recorded behavior of that surface).
const CLIENT_EXCEPTION: &str = "ClientException";

/// Partition segments that are NOT the one this endpoint serves. The first four are partition
/// codes from the partition table of the AWS General Reference (`aws-cn`, `aws-us-gov`,
/// `aws-iso`, `aws-iso-b`); the last two are values that are no partition code at all. What
/// makes an ARN another partition's is only that its partition segment is not this endpoint's.
const OTHER_PARTITIONS: [&str; 6] = [
    "aws-cn",
    "aws-us-gov",
    "aws-iso",
    "aws-iso-b",
    "not-a-partition",
    "AWS",
];

/// One row of the table: the operation, the ARN it is given (built in the partition the row is
/// run with), the request built around that ARN, and the error code this operation answers the
/// partition refusal under.
struct ArnRow {
    case: &'static str,
    operation: &'static str,
    arn: fn(&str) -> String,
    request: fn(&str) -> Value,
    code: &'static str,
}

/// An ECS ARN in `partition`, in the Region these requests are addressed to, for the resource
/// path `resource`.
fn ecs_arn(partition: &str, resource: &str) -> String {
    format!("arn:{partition}:ecs:{SIGNED_REGION}:{ACCOUNT}:{resource}")
}

/// A task ARN in `partition`, cluster-qualified the way a stored task's is.
fn task_arn(partition: &str) -> String {
    ecs_arn(partition, &format!("task/{CLUSTER}/{TASK_ID}"))
}

/// A task ARN in `partition` carrying NO cluster segment, the other form a task ARN takes.
fn unqualified_task_arn(partition: &str) -> String {
    ecs_arn(partition, &format!("task/{TASK_ID}"))
}

/// The cluster's own ARN in `partition`.
fn cluster_arn(partition: &str) -> String {
    ecs_arn(partition, &format!("cluster/{CLUSTER}"))
}

/// The service's ARN in `partition`.
fn service_arn(partition: &str) -> String {
    ecs_arn(partition, &format!("service/{CLUSTER}/{SERVICE}"))
}

/// A container-instance ARN in `partition`.
fn instance_arn(partition: &str) -> String {
    ecs_arn(
        partition,
        &format!("container-instance/{CLUSTER}/{INSTANCE_ID}"),
    )
}

/// The rows: one per operation and member kind a caller-supplied ARN reaches this surface
/// through.
fn arn_rows() -> Vec<ArnRow> {
    vec![
        ArnRow {
            case: "StopTask, the task",
            operation: "StopTask",
            arn: task_arn,
            request: |arn| json!({ "cluster": CLUSTER, "task": arn }),
            code: INVALID_PARAMETER,
        },
        ArnRow {
            case: "StopTask, an unqualified task ARN",
            operation: "StopTask",
            arn: unqualified_task_arn,
            request: |arn| json!({ "cluster": CLUSTER, "task": arn }),
            code: INVALID_PARAMETER,
        },
        ArnRow {
            case: "StopTask, the cluster",
            operation: "StopTask",
            arn: cluster_arn,
            request: |arn| json!({ "cluster": arn, "task": TASK_ID }),
            code: INVALID_PARAMETER,
        },
        ArnRow {
            case: "ExecuteCommand, the task",
            operation: "ExecuteCommand",
            arn: task_arn,
            request: |arn| {
                json!({
                    "cluster": CLUSTER,
                    "task": arn,
                    "command": "/bin/sh",
                    "interactive": true,
                })
            },
            code: INVALID_PARAMETER,
        },
        ArnRow {
            case: "ExecuteCommand, the cluster",
            operation: "ExecuteCommand",
            arn: cluster_arn,
            request: |arn| {
                json!({
                    "cluster": arn,
                    "task": TASK_ID,
                    "command": "/bin/sh",
                    "interactive": true,
                })
            },
            code: INVALID_PARAMETER,
        },
        ArnRow {
            case: "DescribeTasks, one of the tasks",
            operation: "DescribeTasks",
            arn: task_arn,
            request: |arn| json!({ "cluster": CLUSTER, "tasks": [arn] }),
            code: INVALID_PARAMETER,
        },
        ArnRow {
            case: "GetTaskProtection, one of the tasks",
            operation: "GetTaskProtection",
            arn: task_arn,
            request: |arn| json!({ "cluster": CLUSTER, "tasks": [arn] }),
            code: INVALID_PARAMETER,
        },
        ArnRow {
            case: "ListTasks, the cluster",
            operation: "ListTasks",
            arn: cluster_arn,
            request: |arn| json!({ "cluster": arn }),
            code: INVALID_PARAMETER,
        },
        ArnRow {
            case: "DescribeServices, one of the services",
            operation: "DescribeServices",
            arn: service_arn,
            request: |arn| json!({ "cluster": CLUSTER, "services": [arn] }),
            code: INVALID_PARAMETER,
        },
        ArnRow {
            case: "DescribeContainerInstances, one of the instances",
            operation: "DescribeContainerInstances",
            arn: instance_arn,
            request: |arn| json!({ "cluster": CLUSTER, "containerInstances": [arn] }),
            code: INVALID_PARAMETER,
        },
        ArnRow {
            case: "DiscoverPollEndpoint, the container instance",
            operation: "DiscoverPollEndpoint",
            arn: instance_arn,
            request: |arn| json!({ "cluster": CLUSTER, "containerInstance": arn }),
            code: CLIENT_EXCEPTION,
        },
        ArnRow {
            case: "SubmitContainerStateChange, the task",
            operation: "SubmitContainerStateChange",
            arn: task_arn,
            request: |arn| json!({ "cluster": CLUSTER, "task": arn, "status": "RUNNING" }),
            code: CLIENT_EXCEPTION,
        },
    ]
}

/// The cluster, the revision and the service every row above names, so a row carrying THIS
/// endpoint's own spelling names resources that exist.
async fn fixture() -> MultiServiceRouter {
    let case = "fixture";
    let router = service();
    cluster_with_capacity(&router, CLUSTER, case).await;
    register_definition(&router, FAMILY, case).await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "launchType": "EC2",
        }),
        case,
    )
    .await;
    router
}

#[tokio::test]
async fn an_arn_of_another_partition_is_refused_before_the_identifier_is_resolved() {
    let router = fixture().await;

    for row in arn_rows() {
        for partition in OTHER_PARTITIONS {
            let arn = (row.arn)(partition);
            let case = format!("{}: {arn}", row.case);
            let (code, message) = refusal(&router, row.operation, (row.request)(&arn), &case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (row.code, INVALID_PARTITION),
                "case {case:?}: expected the ARN-partition refusal, got {code} with {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_partition_is_decided_after_the_namespace_and_the_region_of_the_same_arn() {
    let router = fixture().await;

    // THIS endpoint's partition: every row is answered as the identifier it carries — either
    // served, or refused for the resource it names rather than for the ARN.
    for row in arn_rows() {
        let arn = (row.arn)("aws");
        let case = format!("{}: {arn}", row.case);
        let (status, body) = answered(&router, row.operation, (row.request)(&arn)).await;
        assert_ne!(
            body["message"].as_str(),
            Some(INVALID_PARTITION),
            "case {case:?}: this partition's own ARN is not refused for its partition, got \
             {status} with {body}"
        );
    }

    // An ARN with an EMPTY partition segment names no partition to disagree with, exactly as an
    // empty Region or account segment names none, so it is not refused for its partition: this
    // one is refused for the SHAPE of the identifier instead, by the rule that counts an ARN's
    // separators.
    let case = "a task ARN with an empty partition segment";
    let empty = format!("arn::ecs:{SIGNED_REGION}:{ACCOUNT}:task/{CLUSTER}/{TASK_ID}");
    let (code, message) = refusal(
        &router,
        "StopTask",
        json!({ "cluster": CLUSTER, "task": empty }),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (
            INVALID_PARAMETER,
            "Invalid identifier: Unexpected number of separators"
        ),
        "case {case:?}: expected the identifier's own shape rule to decide it, got {code} with \
         {message:?}"
    );

    // The ORDER the segments are decided in, over ARNs that are wrong in TWO of them at once:
    // the namespace first (such a value is not this member's ARN form at all), then the Region
    // (which decides which endpoint owns the resource), then the partition.
    let rows: [(&str, String, &str); 3] = [
        (
            "another partition's ARN in another service's namespace",
            format!("arn:aws-cn:ec2:{SIGNED_REGION}:{ACCOUNT}:task/{CLUSTER}/{TASK_ID}"),
            INVALID_SERVICE,
        ),
        (
            "another partition's ARN of another Region",
            format!("arn:aws-cn:ecs:cn-north-1:{ACCOUNT}:task/{CLUSTER}/{TASK_ID}"),
            INVALID_REGION,
        ),
        (
            "this endpoint's own Region in another partition",
            task_arn("aws-cn"),
            INVALID_PARTITION,
        ),
    ];
    for (case, reference, expected) in rows {
        let (code, message) = refusal(
            &router,
            "StopTask",
            json!({ "cluster": CLUSTER, "task": reference }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, expected),
            "case {case:?}: expected {expected:?}, got {code} with {message:?}"
        );
    }
}
