// SPDX-License-Identifier: CC0-1.0

//! The SIGNAL GATE of the batched replacement an `UpdatePolicy`'s `AutoScalingRollingUpdate`
//! asks an update for, end to end over the wire.
//!
//! RULE: **a batch that waits on resource signals is judged against
//! `MinSuccessfulInstancesPercent` — the share of the replacements it brought up that must have
//! signalled success, rounded up — once every replacement has signalled or the policy's
//! `PauseTime` has run out: the update completes when the signalled share meets it, and is failed
//! and rolled back when it does not.** "If you enable the `WaitOnResourceSignals` property,
//! `PauseTime` is the amount of time that CloudFormation should wait for the Auto Scaling group
//! to receive the required number of signals", and "if the `PauseTime` is exceeded before the
//! Auto Scaling group receives the required number of signals, the update fails".
//!
//! Why a client cares: this is the gate a signal-driven rollout exists for. An update that goes
//! terminal while a replacement has never reported tells the client its fleet is deployed before
//! the window it asked for has passed, and one that fails although the share it asked for did
//! signal rolls back a deploy that met its own criterion.
//!
//! The rows differ along what the rule generalises over: how many of the replacements signal and
//! what share the policy requires — a share that is met, and one that is not.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    autoscaling, call, create_stack, ec2, member, router, xml_blocks, xml_text, xml_texts,
};

/// The logical ids the template declares.
const GROUP: &str = "Group";

/// The lifecycle state a SERVING instance of a group is reported in.
const IN_SERVICE: &str = "InService";

/// How a client resolves the image its instances boot from, as the suite beside this one does:
/// the newest available image the `amazon` owner publishes under the Amazon Linux 2023 name
/// family, for one architecture.
const AMAZON: &str = "amazon";
const AVAILABLE: &str = "available";
const AL2023_NAME_PATTERN: &str = "al2023-ami-2*-kernel-*-x86_64";

/// A published instance type, and the zone the group is declared in.
const INSTANCE_TYPE: &str = "t3.micro";
const ZONE: &str = "us-east-1a";

/// The span the policy gives each batch to receive its signals, as the template states it and as
/// this suite reads it back. Short, because what every assertion here is about is WHICH verdict
/// the batch gets once the window is over, never how long the window is — the span itself is
/// pinned over a clock of its own in `rolling_update_signal_window.rs`.
const PAUSE_TIME: &str = "PT5S";

/// How long one leg of the flow is given to reach a terminal stack status: far more than the
/// window above plus the batches' own pacing, so a loaded host settles inside it too. Nothing
/// here asserts on elapsed time; this is the generous deadline of a poll loop.
const LEG_WINDOW: Duration = Duration::from_secs(180);

/// How often this suite's client looks at the stack while a leg runs.
const LOOK: Duration = Duration::from_millis(500);

/// The template every row deploys: a group of two instances whose boot configuration signals
/// NOTHING, so the only signals the batch receives are the ones this suite sends for the
/// replacements — which is how a row states how many of them reported.
const TEMPLATE: &str = r#"
Parameters:
  Generation:
    Type: Number
    Default: 1
Resources:
  Launch:
    Type: AWS::EC2::LaunchTemplate
    Properties:
      LaunchTemplateData:
        ImageId: __IMAGE__
        InstanceType: __INSTANCE_TYPE__
        UserData:
          Fn::Base64: !Sub |
            #!/bin/bash
            set -u
            # revision ${Generation}
            echo "no signal from this bootstrap"
  Group:
    Type: AWS::AutoScaling::AutoScalingGroup
    Properties:
      MinSize: "2"
      MaxSize: "4"
      DesiredCapacity: "2"
      AvailabilityZones:
        - __ZONE__
      LaunchTemplate:
        LaunchTemplateId: !Ref Launch
        Version: !GetAtt Launch.LatestVersionNumber
    UpdatePolicy:
      AutoScalingRollingUpdate:
        MaxBatchSize: 2
        MinInstancesInService: 0
        MinSuccessfulInstancesPercent: __SHARE__
        WaitOnResourceSignals: true
        PauseTime: __PAUSE__
"#;

/// One row: how many of the two replacements signal success, the share the policy requires, and
/// the status the update must settle in.
struct Row {
    case: &'static str,
    stack: &'static str,
    signalling_replacements: usize,
    min_successful_instances_percent: u32,
    settles_in: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one of the two replacements signals, where half of them suffice",
            stack: "rolling-update-share-met",
            signalling_replacements: 1,
            min_successful_instances_percent: 50,
            settles_in: "UPDATE_COMPLETE",
        },
        Row {
            case: "one of the two replacements signals, where every one is required",
            stack: "rolling-update-share-short",
            signalling_replacements: 1,
            min_successful_instances_percent: 100,
            settles_in: "UPDATE_ROLLBACK_COMPLETE",
        },
    ]
}

/// The template of `row`, launching from `image`.
fn template(row: &Row, image: &str) -> String {
    TEMPLATE
        .replace("__IMAGE__", image)
        .replace("__INSTANCE_TYPE__", INSTANCE_TYPE)
        .replace("__ZONE__", ZONE)
        .replace(
            "__SHARE__",
            &row.min_successful_instances_percent.to_string(),
        )
        .replace("__PAUSE__", PAUSE_TIME)
}

/// The id of the newest available Amazon-owned image of the AL2023 family, resolved the way a
/// client resolves one.
async fn newest_al2023_image(case: &str, router: &MultiServiceRouter) -> String {
    let (code, body) = ec2(
        router,
        "DescribeImages",
        &[
            ("Owner.1", AMAZON),
            ("Filter.1.Name", "name"),
            ("Filter.1.Value.1", AL2023_NAME_PATTERN),
            ("Filter.2.Name", "state"),
            ("Filter.2.Value.1", AVAILABLE),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected Amazon EC2 to describe its images, got {code} {body}"
    );
    xml_texts(&body, "imageId")
        .into_iter()
        .zip(xml_texts(&body, "creationDate"))
        .max_by(|left, right| left.1.cmp(&right.1))
        .map(|(image_id, _)| image_id)
        .unwrap_or_else(|| panic!("case {case:?}: expected an available image, got {body}"))
}

/// The `StackStatus` the stack reports right now.
async fn stack_status(case: &str, router: &MultiServiceRouter, stack: &str) -> String {
    let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStacks({stack}) to answer, got {code} {body}"
    );
    xml_text(&body, "StackStatus").unwrap_or_default()
}

/// The ids the group's owning service reports IN SERVICE in it, sorted.
async fn in_service(case: &str, router: &MultiServiceRouter, group: &str) -> Vec<String> {
    let (code, body) = autoscaling(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected Amazon EC2 Auto Scaling to describe {group}, got {code} {body}"
    );
    let mut serving: Vec<String> = xml_texts(&body, "InstanceId")
        .into_iter()
        .zip(xml_texts(&body, "LifecycleState"))
        .filter(|(_, state)| state == IN_SERVICE)
        .map(|(instance_id, _)| instance_id)
        .collect();
    serving.sort();
    serving
}

/// The physical id the stack reports for one of its resources.
async fn physical_id(case: &str, router: &MultiServiceRouter, stack: &str, logical: &str) -> String {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStackResource({logical}) to answer, got {code} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

/// Every `logical:status:reason` triple the stack's event stream carries, which is the diagnosis a
/// failing assertion reports.
async fn event_trail(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (_, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    xml_blocks(&body, "member")
        .iter()
        .map(|event| {
            format!(
                "{}:{}:{}",
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ResourceStatus").unwrap_or_default(),
                xml_text(event, "ResourceStatusReason").unwrap_or_default()
            )
        })
        .collect()
}

/// Signal the resource `GROUP` for the instance `unique_id`, exactly as an instance's own
/// bootstrap would.
async fn signal(case: &str, router: &MultiServiceRouter, stack: &str, unique_id: &str) {
    let (code, body) = call(
        router,
        "SignalResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", GROUP),
            member("UniqueId", unique_id),
            member("Status", "SUCCESS"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected SignalResource({unique_id}) to be accepted, got {code} {body}"
    );
}

/// Poll the stack until it reports a terminal status, signalling the first
/// `signalling_replacements` replacements the group brings up on the way — which is what makes a
/// row's share met or short.
async fn settled_while_signalling(
    row: &Row,
    router: &MultiServiceRouter,
    group: &str,
    before: &[String],
) -> String {
    let case = row.case;
    let deadline = Instant::now() + LEG_WINDOW;
    let mut signalled: Vec<String> = Vec::new();
    loop {
        for instance_id in in_service(case, router, group).await {
            if before.contains(&instance_id) || signalled.contains(&instance_id) {
                continue;
            }
            if signalled.len() >= row.signalling_replacements {
                continue;
            }
            signal(case, router, row.stack, &instance_id).await;
            signalled.push(instance_id);
        }
        let status = stack_status(case, router, row.stack).await;
        if !status.ends_with("_IN_PROGRESS") {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the update to reach a terminal status within \
             {LEG_WINDOW:?}, got {status:?} having signalled {signalled:?}; events {:?}",
            event_trail(router, row.stack).await
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Poll the stack until it settles, for a leg whose replacements nothing signals.
async fn settled_within(case: &str, router: &MultiServiceRouter, stack: &str) -> String {
    let deadline = Instant::now() + LEG_WINDOW;
    loop {
        let status = stack_status(case, router, stack).await;
        if !status.ends_with("_IN_PROGRESS") {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the leg to reach a terminal status within {LEG_WINDOW:?}, \
             got {status:?}; events {:?}",
            event_trail(router, stack).await
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// RULE: the batch's verdict is the share the policy asks for, judged once its window is over.
#[tokio::test]
async fn a_batch_is_judged_against_the_required_share_once_its_signal_window_is_over() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let image = newest_al2023_image(case, &router).await;
        let body = template(&row, &image);

        let (code, answer) = create_stack(
            &router,
            row.stack,
            &body,
            &[
                member("Parameters.member.1.ParameterKey", "Generation"),
                member("Parameters.member.1.ParameterValue", "1"),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to succeed, got {code} {answer}"
        );
        let created = settled_within(case, &router, row.stack).await;
        assert_eq!(
            created, "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {created:?}; events {:?}",
            event_trail(&router, row.stack).await
        );
        let group = physical_id(case, &router, row.stack, GROUP).await;
        let before = in_service(case, &router, &group).await;
        assert_eq!(
            before.len(),
            2,
            "case {case:?}: expected the group to serve two instances after the create, got \
             {before:?}"
        );

        // The update rewrites the configuration the group launches from, which is what the
        // policy paces a batch at a time — and this batch waits on the replacements' signals.
        let (code, answer) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", row.stack),
                member("TemplateBody", &body),
                member("Parameters.member.1.ParameterKey", "Generation"),
                member("Parameters.member.1.ParameterValue", "2"),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected UpdateStack to be accepted, got {code} {answer}"
        );
        let settled = settled_while_signalling(&row, &router, &group, &before).await;
        assert_eq!(
            settled, row.settles_in,
            "case {case:?}: expected the update to settle in {}, got {settled:?}; events {:?}",
            row.settles_in,
            event_trail(&router, row.stack).await
        );
        // Either verdict leaves the group serving the capacity it was declared with: a batch
        // through gives back whatever capacity the replacement borrowed, and a failed one is
        // rolled back.
        let after = in_service(case, &router, &group).await;
        assert_eq!(
            after.len(),
            2,
            "case {case:?}: expected the group to serve two instances once the update settled, \
             got {after:?}"
        );
    }
}
