// SPDX-License-Identifier: CC0-1.0

//! The whole life of a CloudFormation-deployed Elastic Load Balancing v2 estate, on the
//! emulator a client STARTS: the built binary, on its own port, with request authentication
//! on, every control-plane call signed — and the load balancer's own address reached in the
//! clear by a client that holds that address and nothing else.
//!
//! RULE under test: **a stack operation on an Elastic Load Balancing estate settles in a
//! terminal status, and what the load balancer's published address serves follows the
//! configuration that settled** — the rules of a listener are evaluated lowest priority
//! first, a `forward` to a group holding no target is answered by the load balancer itself
//! with `503`, an in-place rule change keeps the rule's ARN, a change the owning service
//! cannot apply to the group that exists replaces it (the old ARN then resolves to nothing),
//! and a delete the owning service refuses — `deletion_protection.enabled` — fails the
//! stack's delete, leaves the resource serving, and refuses a further update of that stack,
//! while the delete retried once the refusal no longer holds completes.
//!
//! Why it is pinned HERE rather than only in process: every leg of it is a client holding an
//! address and a stack id and nothing else. The sibling in-process suite
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/elbv2_stack_update_lifecycle.rs`
//! drives the same stack operations on a router it assembles in its own process, where the
//! published address is dispatched to rather than dialled and the data plane is never read;
//! what is new here is that each operation has to SETTLE and be SERVED on a socket of a
//! process no test is inside — the two things a client waits on and the two the recorded flow
//! this suite follows could not observe.
//!
//! Every wait is on the CONDITION (a terminal stack status, an answer from the published
//! address), polled for until it holds, with a generous deadline that only turns something
//! nothing will ever satisfy into a readable failure instead of a hang.

use std::time::Instant;

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;
use crate::elbv2_stack_rule_priority_move_is_served_as_settled::{
    dialling_client, exchange, reasons, settled, CREATE_COMPLETE, LOOK, SETTLE_DEADLINE,
};
use crate::query_wire::{opt_element, outputs_of};

/// The API versions the two form wires this suite calls carry.
const ELB_VERSION: &str = "2015-12-01";
const EC2_VERSION: &str = "2016-11-15";

/// The statuses the stack operations of this flow settle in.
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const DELETE_FAILED: &str = "DELETE_FAILED";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The stack this suite deploys, and the path both listener rules match.
const STACK: &str = "started-elbv2-estate";
const MATCHED: &str = "/a";
/// A path no rule of the listener matches, so the listener's own default action answers it.
const UNMATCHED: &str = "/unmatched";

/// What the two rules answer, and what the first one answers after the in-place update.
const FIRST_BODY: &str = "v1";
const SECOND_BODY: &str = "v2";
const UPDATED_BODY: &str = "v1b";

/// The priorities the two rules are created at, and the one the first rule is moved to.
const FIRST_PRIORITY: &str = "10";
const SECOND_PRIORITY: &str = "50";
const MOVED_PRIORITY: &str = "5";

/// The status an Application Load Balancer answers a `forward` to a target group holding no
/// target with: the load balancer has nowhere to send the request, so it answers itself.
const NO_TARGET_STATUS: u16 = 503;

/// The names the target group is declared under, before and after the change that replaces
/// it: `Name` is a property Elastic Load Balancing cannot change on the group that exists.
const FIRST_GROUP_NAME: &str = "started-estate-targets";
const REPLACEMENT_GROUP_NAME: &str = "started-estate-targets-2";

/// The attribute that gates the delete, as `ModifyLoadBalancerAttributes` spells it.
const DELETION_PROTECTION: &str = "deletion_protection.enabled";

/// The refusals this flow reads off the two services' own wires.
const TARGET_GROUP_NOT_FOUND: &str = "TargetGroupNotFound";
const TARGET_GROUP_NOT_FOUND_MESSAGE: &str = "One or more target groups not found";
const LOAD_BALANCER_NOT_FOUND: &str = "LoadBalancerNotFound";
const LOAD_BALANCER_NOT_FOUND_MESSAGE: &str = "One or more load balancers not found";
const VPC_NOT_FOUND: &str = "InvalidVpcID.NotFound";
const VALIDATION_ERROR: &str = "ValidationError";

/// The whole template of the estate, parameterised by the three values the flow's updates
/// change: the first rule's priority and body, the target group's name, and the load
/// balancer's `deletion_protection.enabled`.
fn template(
    first_priority: &str,
    first_body: &str,
    group_name: &str,
    deletion_protection: &str,
) -> String {
    format!(
        "Resources:
  Vpc:
    Type: AWS::EC2::VPC
    Properties:
      CidrBlock: 10.11.0.0/16
  SubnetA:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Vpc
      CidrBlock: 10.11.1.0/24
      AvailabilityZone: us-east-1a
  SubnetB:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Vpc
      CidrBlock: 10.11.2.0/24
      AvailabilityZone: us-east-1b
  Igw:
    Type: AWS::EC2::InternetGateway
  IgwAttach:
    Type: AWS::EC2::VPCGatewayAttachment
    Properties:
      VpcId: !Ref Vpc
      InternetGatewayId: !Ref Igw
  Sg:
    Type: AWS::EC2::SecurityGroup
    Properties:
      GroupDescription: the group the load balancer is placed in
      VpcId: !Ref Vpc
      SecurityGroupIngress:
        - IpProtocol: tcp
          FromPort: 80
          ToPort: 80
          CidrIp: 0.0.0.0/0
  Alb:
    Type: AWS::ElasticLoadBalancingV2::LoadBalancer
    Properties:
      Type: application
      Scheme: internet-facing
      Subnets:
        - !Ref SubnetA
        - !Ref SubnetB
      SecurityGroups:
        - !Ref Sg
      LoadBalancerAttributes:
        - Key: {DELETION_PROTECTION}
          Value: \"{deletion_protection}\"
  Tg:
    Type: AWS::ElasticLoadBalancingV2::TargetGroup
    Properties:
      Name: {group_name}
      Port: 80
      Protocol: HTTP
      TargetType: ip
      VpcId: !Ref Vpc
      HealthCheckPath: /
  Listener:
    Type: AWS::ElasticLoadBalancingV2::Listener
    Properties:
      LoadBalancerArn: !Ref Alb
      Port: 80
      Protocol: HTTP
      DefaultActions:
        - Type: forward
          TargetGroupArn: !Ref Tg
  RuleFirst:
    Type: AWS::ElasticLoadBalancingV2::ListenerRule
    Properties:
      ListenerArn: !Ref Listener
      Priority: {first_priority}
      Conditions:
        - Field: path-pattern
          Values:
            - {MATCHED}
      Actions:
        - Type: fixed-response
          FixedResponseConfig:
            StatusCode: \"200\"
            ContentType: text/plain
            MessageBody: {first_body}
  RuleSecond:
    Type: AWS::ElasticLoadBalancingV2::ListenerRule
    Properties:
      ListenerArn: !Ref Listener
      Priority: {SECOND_PRIORITY}
      Conditions:
        - Field: path-pattern
          Values:
            - {MATCHED}
      Actions:
        - Type: fixed-response
          FixedResponseConfig:
            StatusCode: \"200\"
            ContentType: text/plain
            MessageBody: {SECOND_BODY}
Outputs:
  AlbArn:
    Value: !Ref Alb
  AlbDns:
    Value: !GetAtt Alb.DNSName
  ListenerArn:
    Value: !Ref Listener
  TgArn:
    Value: !Ref Tg
  RuleFirstArn:
    Value: !Ref RuleFirst
  VpcId:
    Value: !Ref Vpc
"
    )
}

/// One Elastic Load Balancing call over that service's own form wire.
fn elbv2(emulator: &Started, action: &str, members: &[(&str, &str)]) -> (u16, String) {
    emulator.form_call("elasticloadbalancing", ELB_VERSION, action, members)
}

/// The value `name` is reported at in the stack's outputs.
fn output(described: &str, case: &str, name: &str) -> String {
    outputs_of(described)
        .get(name)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the stack published no {name} in {described}"))
}

/// Submit an update of the stack with the template the arguments state and answer the settled
/// stack's description.
fn updated(
    emulator: &Started,
    case: &str,
    first_priority: &str,
    first_body: &str,
    group_name: &str,
    deletion_protection: &str,
) -> String {
    let body = template(first_priority, first_body, group_name, deletion_protection);
    let (code, answered) = emulator.cloudformation(
        "UpdateStack",
        &[("StackName", STACK), ("TemplateBody", &body)],
    );
    assert_eq!(
        code, 200,
        "case {case:?}: expected 200 from UpdateStack, got {code} with {answered}"
    );
    let described = settled(emulator, case, STACK);
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some(UPDATE_COMPLETE),
        "case {case:?}: the update must complete; its reasons were {:?}",
        reasons(emulator, STACK)
    );
    described
}

/// Look at the published address until `path` is answered with `status` and `body`, which is
/// how a client judges a configuration to be in force.
fn assert_served(case: &str, published: &str, path: &str, status: u16, body: &str) {
    let client = dialling_client(case, published);
    let expected = (status, body.to_string());
    let started = Instant::now();
    loop {
        let answered = exchange(&client, published, path);
        if answered == expected {
            return;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: expected http://{published}{path} to answer {status} {body:?}, and \
             the last answer was {answered:?}"
        );
        std::thread::sleep(LOOK);
    }
}

/// RULE: every operation of the flow settles, and the published address serves the
/// configuration that settled — including the refusals the owning service answers.
#[test]
fn a_deployed_load_balancing_estate_settles_and_serves_every_operation_of_its_life() {
    let emulator = Started::start();

    // The create: the estate comes up and the address it published answers out of the two
    // rules it declared, lowest priority first, while a path no rule matches is answered by
    // the load balancer itself — the listener's default action forwards to a group holding no
    // target.
    let case = "the deployed estate";
    let (code, answered) = emulator.cloudformation(
        "CreateStack",
        &[
            ("StackName", STACK),
            (
                "TemplateBody",
                &template(FIRST_PRIORITY, FIRST_BODY, FIRST_GROUP_NAME, "false"),
            ),
        ],
    );
    assert_eq!(
        code, 200,
        "case {case:?}: expected 200 from CreateStack, got {code} with {answered}"
    );
    let described = settled(&emulator, case, STACK);
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some(CREATE_COMPLETE),
        "case {case:?}: the create must complete; its reasons were {:?}; the emulator's log:\n{}",
        reasons(&emulator, STACK),
        emulator.log()
    );
    let stack_id = opt_element(&described, "StackId").unwrap_or_default();
    let published = output(&described, case, "AlbDns");
    let listener_arn = output(&described, case, "ListenerArn");
    let load_balancer_arn = output(&described, case, "AlbArn");
    let first_rule_arn = output(&described, case, "RuleFirstArn");
    let first_group_arn = output(&described, case, "TgArn");
    let vpc_id = output(&described, case, "VpcId");

    // The priorities the listener reports are the declared ones, as the strings this API
    // reports a rule's priority in.
    let (code, rules) = elbv2(
        &emulator,
        "DescribeRules",
        &[("ListenerArn", &listener_arn)],
    );
    assert_eq!(
        code, 200,
        "case {case:?}: expected 200 from DescribeRules, got {code} with {rules}"
    );
    for priority in [FIRST_PRIORITY, SECOND_PRIORITY] {
        assert!(
            rules.contains(&format!("<Priority>{priority}</Priority>")),
            "case {case:?}: expected the listener to report priority {priority:?} as a string, \
             got {rules}"
        );
    }

    assert_served(case, &published, MATCHED, 200, FIRST_BODY);
    assert_served(case, &published, UNMATCHED, NO_TARGET_STATUS, "");

    // The in-place rule change: the same rule, at its new priority, answering its new body.
    let case = "the rule moved in place";
    let described = updated(
        &emulator,
        case,
        MOVED_PRIORITY,
        UPDATED_BODY,
        FIRST_GROUP_NAME,
        "false",
    );
    assert_eq!(
        output(&described, case, "RuleFirstArn"),
        first_rule_arn,
        "case {case:?}: an in-place change must keep the rule it changed"
    );
    assert_served(case, &published, MATCHED, 200, UPDATED_BODY);

    // The change the owning service cannot apply to the group that exists: the group is
    // REPLACED, the listener is not, and the old group resolves to nothing.
    let case = "the target group renamed";
    let described = updated(
        &emulator,
        case,
        MOVED_PRIORITY,
        UPDATED_BODY,
        REPLACEMENT_GROUP_NAME,
        "false",
    );
    let replacement_group_arn = output(&described, case, "TgArn");
    assert_ne!(
        replacement_group_arn, first_group_arn,
        "case {case:?}: a name the owning service cannot change must replace the group"
    );
    assert_eq!(
        output(&described, case, "ListenerArn"),
        listener_arn,
        "case {case:?}: the listener that forwards to the group keeps its own identity"
    );
    let (code, refused) = elbv2(
        &emulator,
        "DescribeTargetGroups",
        &[("TargetGroupArns.member.1", &first_group_arn)],
    );
    assert_eq!(
        (
            code,
            opt_element(&refused, "Code").unwrap_or_default(),
            opt_element(&refused, "Message").unwrap_or_default()
        ),
        (
            400,
            TARGET_GROUP_NOT_FOUND.to_string(),
            TARGET_GROUP_NOT_FOUND_MESSAGE.to_string()
        ),
        "case {case:?}: the replaced group must be gone from the owning service, got {refused}"
    );
    assert_served(case, &published, UNMATCHED, NO_TARGET_STATUS, "");

    // The attribute that gates the delete, declared on the resource.
    let case = "the protected estate";
    updated(
        &emulator,
        case,
        MOVED_PRIORITY,
        UPDATED_BODY,
        REPLACEMENT_GROUP_NAME,
        "true",
    );
    let (code, attributes) = elbv2(
        &emulator,
        "DescribeLoadBalancerAttributes",
        &[("LoadBalancerArn", &load_balancer_arn)],
    );
    assert_eq!(
        code, 200,
        "case {case:?}: expected 200 from DescribeLoadBalancerAttributes, got {code} with \
         {attributes}"
    );
    assert!(
        attributes.contains(DELETION_PROTECTION) && attributes.contains("<Value>true</Value>"),
        "case {case:?}: expected the load balancer to carry {DELETION_PROTECTION} at true, got \
         {attributes}"
    );

    // The delete the owning service refuses: the stack's delete fails, the load balancer is
    // still there and still serving, and a further update of that stack is refused.
    let (code, answered) = emulator.cloudformation("DeleteStack", &[("StackName", STACK)]);
    assert_eq!(
        code, 200,
        "case {case:?}: expected 200 from DeleteStack, got {code} with {answered}"
    );
    let described = settled(&emulator, case, &stack_id);
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some(DELETE_FAILED),
        "case {case:?}: a delete the owning service refuses must fail the stack; its reasons \
         were {:?}",
        reasons(&emulator, &stack_id)
    );
    let (code, reported) = elbv2(
        &emulator,
        "DescribeLoadBalancers",
        &[("LoadBalancerArns.member.1", &load_balancer_arn)],
    );
    assert_eq!(
        (code, reported.contains("<State><Code>active</Code></State>")),
        (200, true),
        "case {case:?}: the protected load balancer must still be there and still report itself \
         active, got {reported}"
    );

    let (code, refused) = emulator.cloudformation(
        "UpdateStack",
        &[
            ("StackName", &stack_id),
            (
                "TemplateBody",
                &template(
                    MOVED_PRIORITY,
                    UPDATED_BODY,
                    REPLACEMENT_GROUP_NAME,
                    "false",
                ),
            ),
        ],
    );
    assert_eq!(
        (
            code,
            opt_element(&refused, "Code").unwrap_or_default(),
            opt_element(&refused, "Message").unwrap_or_default()
        ),
        (
            400,
            VALIDATION_ERROR.to_string(),
            format!("Stack:{stack_id} is in {DELETE_FAILED} state and can not be updated.")
        ),
        "case {case:?}: a stack whose delete failed takes no update, got {refused}"
    );

    // ...and once the refusal no longer holds, the retried delete completes and every resource
    // the stack owned is gone from the service that owns it.
    let case = "the retried delete";
    let (code, answered) = elbv2(
        &emulator,
        "ModifyLoadBalancerAttributes",
        &[
            ("LoadBalancerArn", &load_balancer_arn),
            ("Attributes.member.1.Key", DELETION_PROTECTION),
            ("Attributes.member.1.Value", "false"),
        ],
    );
    assert_eq!(
        code, 200,
        "case {case:?}: expected 200 from ModifyLoadBalancerAttributes, got {code} with \
         {answered}"
    );
    let (code, answered) = emulator.cloudformation("DeleteStack", &[("StackName", &stack_id)]);
    assert_eq!(
        code, 200,
        "case {case:?}: expected 200 from DeleteStack, got {code} with {answered}"
    );
    let described = settled(&emulator, case, &stack_id);
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some(DELETE_COMPLETE),
        "case {case:?}: the retried delete must complete; its reasons were {:?}",
        reasons(&emulator, &stack_id)
    );

    let (code, refused) = elbv2(
        &emulator,
        "DescribeLoadBalancers",
        &[("LoadBalancerArns.member.1", &load_balancer_arn)],
    );
    assert_eq!(
        (
            code,
            opt_element(&refused, "Code").unwrap_or_default(),
            opt_element(&refused, "Message").unwrap_or_default()
        ),
        (
            400,
            LOAD_BALANCER_NOT_FOUND.to_string(),
            LOAD_BALANCER_NOT_FOUND_MESSAGE.to_string()
        ),
        "case {case:?}: the deleted load balancer must be gone, got {refused}"
    );
    let (code, refused) = elbv2(
        &emulator,
        "DescribeTargetGroups",
        &[("TargetGroupArns.member.1", &replacement_group_arn)],
    );
    assert_eq!(
        (
            code,
            opt_element(&refused, "Code").unwrap_or_default(),
            opt_element(&refused, "Message").unwrap_or_default()
        ),
        (
            400,
            TARGET_GROUP_NOT_FOUND.to_string(),
            TARGET_GROUP_NOT_FOUND_MESSAGE.to_string()
        ),
        "case {case:?}: the deleted target group must be gone, got {refused}"
    );
    let (code, refused) = emulator.form_call(
        "ec2",
        EC2_VERSION,
        "DescribeVpcs",
        &[("VpcId.1", &vpc_id)],
    );
    assert_eq!(
        (code, opt_element(&refused, "Code").unwrap_or_default()),
        (400, VPC_NOT_FOUND.to_string()),
        "case {case:?}: the deleted network must be gone, got {refused}"
    );
}
