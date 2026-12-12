// SPDX-License-Identifier: CC0-1.0

//! An `AWS::Chatbot::CustomAction` a CloudFormation template declares is DEPLOYED: the stack is
//! accepted, the action is created in AWS Chatbot itself, the identifier the stack publishes is
//! the action's ARN, and deleting the stack takes the action away there.
//!
//! The rule under test: **a resource type CloudFormation publishes is one a template may
//! declare, and a declared resource of a published type is created in the service that OWNS it
//! — so the submission is accepted, the stack settles on its own terminal status, every reader
//! of the published identifier (`Ref`, the type's own `Fn::GetAtt` ARN attribute, the physical
//! id a resource listing reports, a sibling resource fed from either) carries the handle that
//! service answers for, and a property value outside the published form its type's schema
//! states fails the operation at the PRE-DEPLOYMENT stage — the stack rolls back with the
//! validation's own event row — rather than being refused as an unrecognised TYPE.** For this
//! type the handle is the `CustomActionArn` AWS Chatbot stores the action under, whose modelled
//! form is
//! `^arn:aws:chatbot:[A-Za-z0-9_/.-]{0,63}:[A-Za-z0-9_/.-]{0,63}:custom-action/[a-zA-Z0-9_-]{1,64}$`
//! — an account-scoped resource, so its region segment is EMPTY — and the published form of its
//! name is `^[a-zA-Z0-9_-]{1,64}$` (`CreateCustomAction$ActionName`).
//!
//! Two crates have to agree for the rule to hold (CloudFormation submits the template, computes
//! the identifier and makes the call; AWS Chatbot serves it and holds the action), so the suite
//! lives here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: the Region deployed in, the resource's
//! logical id, which readers the template publishes the identifier through (`Ref`, `Fn::GetAtt
//! CustomActionArn`, `Fn::Sub`, and the `Value` of a sibling resource of another type), which
//! optional properties the declaration carries (the chat-channel alias, the notification
//! attachments, the type's own `Tags`), the template spelling (JSON with long-form intrinsics,
//! YAML with the short-form tags) and — for the refused half — WHICH part of the published name
//! form the declared value breaks.
//!
//! Nothing here is asserted about elapsed time: what is waited for is the stack reaching a
//! TERMINAL status, looked at again until it does ([`settled_stack`]).
//!
//! The awsQuery form encoder and the XML readers are the test crate's own
//! ([`crate::query_wire`]), not another copy.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{elements, form_encode, members_of, opt_element, outputs_of, physical_ids_of};

/// How long a wait for a stack to reach a TERMINAL status may run before the suite calls it a
/// failure. What is waited for is the CONDITION — the stack out of its `_IN_PROGRESS` statuses —
/// and the deadline is only a safety net so a wait that will never be satisfied still ends. It
/// is far above every clock-owed span involved, so a loaded host cannot decide the outcome.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait between two looks at a condition that is not satisfied yet.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// AWS Chatbot's signing name, which is also its ARN namespace (that model's own `sigv4Name`
/// and `awsService.arnNamespace`).
const CHATBOT: &str = "chatbot";

/// Systems Manager's signing name and the `X-Amz-Target` prefix of its awsJson1_1 operations:
/// one stack feeds the published identifier into a parameter, which is where a client reads
/// back what the deployment handed on.
const SSM: &str = "ssm";
const SSM_TARGET_PREFIX: &str = "AmazonSSM";

/// The resource type every template below declares.
const CHATBOT_CUSTOM_ACTION: &str = "AWS::Chatbot::CustomAction";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The resource path a custom action's ARN carries before the action's name, from the modelled
/// `CustomActionArn` quoted in this module's doc.
const CUSTOM_ACTION_RESOURCE_PREFIX: &str = ":custom-action/";

/// The ARN a custom action named `action_name` is held under: the account-scoped form AWS
/// Chatbot mints, whose region segment is EMPTY.
fn custom_action_arn(action_name: &str) -> String {
    format!("arn:aws:{CHATBOT}::{ACCOUNT}{CUSTOM_ACTION_RESOURCE_PREFIX}{action_name}")
}

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callbacks CloudFormation makes sign their requests either way (the
/// credential scope is what routes them).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_chatbot_wheatleyorchestration_20171011::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which is
/// what routes the request and what each handler reads its Region from.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(String, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// [`cloudformation`] for a call whose only member is the stack it addresses.
async fn on_stack(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    stack_name: &str,
) -> (u16, String) {
    cloudformation(
        router,
        region,
        action,
        &[("StackName".to_string(), stack_name.to_string())],
    )
    .await
}

/// Call one AWS Chatbot operation over its restJson1 wire, signed for `region`.
async fn chatbot(
    router: &MultiServiceRouter,
    region: &str,
    uri: &str,
    body: &Value,
) -> (u16, Value) {
    let payload = serde_json::to_vec(body).expect("the request body serializes");
    let request = http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", format!("{CHATBOT}.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(CHATBOT, region))
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Every custom-action ARN AWS Chatbot reports for the calling account, out of its own
/// `ListCustomActions` (`POST /list-custom-actions`).
async fn listed_custom_actions(router: &MultiServiceRouter, region: &str) -> Vec<String> {
    let (status, answered) = chatbot(
        router,
        region,
        "/list-custom-actions",
        &json!({ "MaxResults": 100 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListCustomActions in {region} must answer 200, got {status} with {answered}"
    );
    answered
        .get("CustomActions")
        .and_then(Value::as_array)
        .map(|actions| {
            actions
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// AWS Chatbot's own read of ONE custom action (`POST /get-custom-action`), as the status and
/// the `CustomAction` document it reports.
async fn get_custom_action(
    router: &MultiServiceRouter,
    region: &str,
    custom_action_arn: &str,
) -> (u16, Value) {
    let (status, answered) = chatbot(
        router,
        region,
        "/get-custom-action",
        &json!({ "CustomActionArn": custom_action_arn }),
    )
    .await;
    let reported = answered
        .get("CustomAction")
        .cloned()
        .unwrap_or_else(|| answered.clone());
    (status, reported)
}

/// The tags AWS Chatbot holds on the resource at `resource_arn`, out of its own
/// `ListTagsForResource`, as the key-to-value map a client reads.
async fn resource_tags(
    router: &MultiServiceRouter,
    region: &str,
    resource_arn: &str,
) -> BTreeMap<String, String> {
    let (status, answered) = chatbot(
        router,
        region,
        "/list-tags-for-resource",
        &json!({ "ResourceARN": resource_arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListTagsForResource({resource_arn}) must answer 200, got {status} with {answered}"
    );
    answered
        .get("Tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    let key = tag.get("TagKey").and_then(Value::as_str)?;
                    let value = tag.get("TagValue").and_then(Value::as_str).unwrap_or("");
                    Some((key.to_string(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Read one Systems Manager parameter the stack wrote.
async fn parameter_value(router: &MultiServiceRouter, region: &str, name: &str) -> Option<String> {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{SSM}.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{SSM_TARGET_PREFIX}.GetParameter"))
        .header("authorization", authorization(SSM, region))
        .body(Bytes::from(
            serde_json::to_vec(&json!({ "Name": name })).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    parsed
        .get("Parameter")
        .and_then(|parameter| parameter.get("Value"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The stack's status once it is no longer `*_IN_PROGRESS`, with the `DescribeStacks` answer it
/// was read from: looked at again until it settles or [`TERMINAL_DEADLINE`] passes, so what the
/// suite waits for is the CONDITION rather than a span of the host's clock.
async fn settled_stack(
    router: &MultiServiceRouter,
    region: &str,
    stack_name: &str,
) -> (String, String) {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) = on_stack(router, region, "DescribeStacks", stack_name).await;
        assert_eq!(
            status, 200,
            "DescribeStacks({stack_name}) must answer 200, got {status} with body {described}"
        );
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") || Instant::now() >= deadline {
            return (reached, described);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The same wait for a stack being DELETED, which ends with the stack gone: a `DescribeStacks`
/// naming a stack by NAME stops resolving one that was deleted, which is the condition this
/// waits for — or a terminal status that is not a deletion in progress, which the caller then
/// judges.
async fn deleted_stack(router: &MultiServiceRouter, region: &str, stack_name: &str) -> String {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) = on_stack(router, region, "DescribeStacks", stack_name).await;
        if status != 200 {
            return described;
        }
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") || Instant::now() >= deadline {
            return described;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: a template declaring a custom action, and what the row says must be read back.
struct Row {
    case: &'static str,
    /// The Region the row deploys in. A custom action is ACCOUNT-scoped, so its ARN carries
    /// none of it — which is itself part of what each row pins.
    region: &'static str,
    /// The action's logical id in the template.
    logical_id: &'static str,
    /// The `ActionName` the declaration states, which the ARN carries.
    action_name: &'static str,
    /// The command text the declaration's `Definition` states, which AWS Chatbot must report
    /// back for the created action.
    command_text: &'static str,
    /// The alias the declaration states, where it states one.
    alias_name: Option<&'static str>,
    /// The template body.
    template: fn() -> String,
    /// The output keys whose value must be the action ARN: every output the template publishes
    /// over the resource, whichever intrinsic reads it.
    arn_outputs: &'static [&'static str],
    /// The Systems Manager parameter another resource of the same stack was fed the published
    /// identifier into, where the row declares one.
    parameter: Option<&'static str>,
    /// The tags the declaration asks for, which AWS Chatbot must then hold on the action.
    declared_tags: &'static [(&'static str, &'static str)],
    /// The STACK-level `Tags` the `CreateStack` call carries, which CloudFormation propagates to
    /// the resources of a stack — so they reach the action too, beside the three
    /// `aws:cloudformation:*` tags it records itself.
    stack_tags: &'static [(&'static str, &'static str)],
}

fn rows() -> Vec<Row> {
    vec![
        // The reported stack: the action alone, with `Ref` and `Fn::GetAtt CustomActionArn`
        // published side by side — the two values the report that led here asked for.
        Row {
            case: "the action alone, Ref beside Fn::GetAtt CustomActionArn",
            region: "us-west-2",
            logical_id: "Action",
            action_name: "my-action",
            command_text: "echo hi",
            alias_name: None,
            template: || {
                json!({
                    "AWSTemplateFormatVersion": "2010-09-09",
                    "Resources": {
                        "Action": {
                            "Type": CHATBOT_CUSTOM_ACTION,
                            "Properties": {
                                "ActionName": "my-action",
                                "Definition": {"CommandText": "echo hi"},
                            },
                        },
                    },
                    "Outputs": {
                        "ActionRef": {"Value": {"Ref": "Action"}},
                        "ActionArn": {"Value": {"Fn::GetAtt": ["Action", "CustomActionArn"]}},
                    },
                })
                .to_string()
            },
            arn_outputs: &["ActionRef", "ActionArn"],
            parameter: None,
            declared_tags: &[],
            stack_tags: &[],
        },
        // Another Region, another logical id, every optional property the type publishes, the
        // type's own `Tags` as the `[{Key, Value}]` list it states, and the identifier read
        // through `Fn::Sub` as well as fed into a sibling resource of another type.
        Row {
            case: "an alias, attachments and declared tags, Fn::Sub, and a sibling fed the \
                   identifier",
            region: "eu-central-1",
            logical_id: "RestartWeb",
            action_name: "Restart_web-01",
            command_text: "restart $instance",
            alias_name: Some("restart-web"),
            template: || {
                json!({
                    "Resources": {
                        "RestartWeb": {
                            "Type": CHATBOT_CUSTOM_ACTION,
                            "Properties": {
                                "ActionName": "Restart_web-01",
                                "AliasName": "restart-web",
                                "Definition": {"CommandText": "restart $instance"},
                                "Attachments": [{
                                    "ButtonText": "Restart",
                                    "NotificationType": "CloudWatchAlarm",
                                    "Criteria": [{
                                        "Operator": "EQUALS",
                                        "VariableName": "state",
                                        "Value": "ALARM",
                                    }],
                                    "Variables": {"instance": "web-01"},
                                }],
                                "Tags": [
                                    {"Key": "owner", "Value": "sre"},
                                    {"Key": "tier", "Value": "web"},
                                ],
                            },
                        },
                        "Published": {
                            "Type": "AWS::SSM::Parameter",
                            "Properties": {
                                "Name": "/chatbot-action/subbed",
                                "Type": "String",
                                "Value": {"Ref": "RestartWeb"},
                            },
                        },
                    },
                    "Outputs": {
                        "ActionRef": {"Value": {"Ref": "RestartWeb"}},
                        "ActionArn": {
                            "Value": {"Fn::GetAtt": ["RestartWeb", "CustomActionArn"]},
                        },
                        "ActionSubstituted": {"Value": {"Fn::Sub": "${RestartWeb}"}},
                    },
                })
                .to_string()
            },
            arn_outputs: &["ActionRef", "ActionArn", "ActionSubstituted"],
            parameter: Some("/chatbot-action/subbed"),
            declared_tags: &[("owner", "sre"), ("tier", "web")],
            stack_tags: &[],
        },
        // The YAML spelling with short-form intrinsics, the attribute feeding a sibling of
        // another type, and STACK-level tags, which CloudFormation propagates to the action.
        Row {
            case: "the YAML spelling, the attribute feeding a sibling, propagated stack tags",
            region: "ap-northeast-1",
            logical_id: "Runbook",
            action_name: "runbook_2026",
            command_text: "run $runbook",
            alias_name: None,
            template: || {
                "\
Resources:
  Runbook:
    Type: AWS::Chatbot::CustomAction
    Properties:
      ActionName: runbook_2026
      Definition:
        CommandText: run $runbook
  Published:
    Type: AWS::SSM::Parameter
    Properties:
      Name: /chatbot-action/yaml
      Type: String
      Value: !GetAtt Runbook.CustomActionArn
Outputs:
  ActionArn:
    Value: !GetAtt Runbook.CustomActionArn
  ActionRef:
    Value: !Ref Runbook
"
                .to_string()
            },
            arn_outputs: &["ActionArn", "ActionRef"],
            parameter: Some("/chatbot-action/yaml"),
            declared_tags: &[],
            stack_tags: &[("cost-centre", "sre-ops"), ("env", "test")],
        },
    ]
}

/// Every reader of the published identifier answers the custom action's ARN — the physical id a
/// resource listing reports, each output the template publishes over the resource, and the
/// parameter another resource of the stack was fed it into — and the action is one AWS Chatbot
/// really holds, with the command, the alias and the tags the declaration asked for.
#[tokio::test]
async fn a_declared_chatbot_custom_action_is_deployed_under_its_arn() {
    for (index, row) in rows().into_iter().enumerate() {
        // A router of its own per row: what each case is about is its own deployment, not what
        // another row left behind.
        let router = build_router();
        let case = row.case;
        let region = row.region;
        let stack_name = format!("chatbot-custom-action-{index}");

        let mut members = vec![
            ("StackName".to_string(), stack_name.clone()),
            ("TemplateBody".to_string(), (row.template)()),
        ];
        for (position, (key, value)) in row.stack_tags.iter().enumerate() {
            let slot = position + 1;
            members.push((format!("Tags.member.{slot}.Key"), (*key).to_string()));
            members.push((format!("Tags.member.{slot}.Value"), (*value).to_string()));
        }
        let (status, body) = cloudformation(&router, region, "CreateStack", &members).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack — the type is one a template may \
             declare — got {status} with body {body}"
        );

        let (stack_status, described) = settled_stack(&router, region, &stack_name).await;
        assert_eq!(
            stack_status, "CREATE_COMPLETE",
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {described}"
        );

        // The physical resource id a client lists the stack's resources for is the action's
        // ARN, of the account-scoped form AWS Chatbot's own model fixes — not the generated
        // name the stack would mint for a resource whose identifier it had to choose.
        let expected_arn = custom_action_arn(row.action_name);
        let (status, listed) = on_stack(&router, region, "ListStackResources", &stack_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListStackResources, got {status} with body \
             {listed}"
        );
        let physical_id = physical_ids_of(&listed)
            .get(row.logical_id)
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: no physical id for {} in {listed}",
                    row.logical_id
                )
            });
        assert_eq!(
            physical_id, expected_arn,
            "case {case:?}: expected the published identifier to be the action's ARN \
             {expected_arn}, got {physical_id:?}"
        );

        // Every output the template publishes over the resource carries that same string,
        // whichever intrinsic reads it: `Ref` and `Fn::GetAtt CustomActionArn` are ONE value.
        let outputs = outputs_of(&described);
        for key in row.arn_outputs {
            assert_eq!(
                outputs.get(*key).map(String::as_str),
                Some(physical_id.as_str()),
                "case {case:?}: expected output {key:?} to be the action ARN {physical_id}, got \
                 {outputs:?}"
            );
        }

        // And so does the property of ANOTHER resource of the stack that was fed the
        // identifier: what the deployment handed on is addressable, which is the point of
        // publishing the ARN.
        if let Some(name) = row.parameter {
            assert_eq!(
                parameter_value(&router, region, name).await.as_deref(),
                Some(physical_id.as_str()),
                "case {case:?}: expected the parameter {name} the stack wrote to hold \
                 {physical_id}"
            );
        }

        // The identifier resolves in the service that OWNS the action: AWS Chatbot lists
        // exactly the action the stack created, under the ARN the stack published...
        let actions = listed_custom_actions(&router, region).await;
        assert_eq!(
            actions,
            vec![physical_id.clone()],
            "case {case:?}: expected AWS Chatbot to hold exactly the published action \
             {physical_id}, got {actions:?}"
        );
        // ...and its own read of that action reports the name and the command the declaration
        // asked for, beside the alias where the declaration stated one.
        let (status, action) = get_custom_action(&router, region, &physical_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCustomAction({physical_id}) must answer 200, got {status} with \
             {action}"
        );
        assert_eq!(
            action.get("CustomActionArn").and_then(Value::as_str),
            Some(physical_id.as_str()),
            "case {case:?}: expected the read action to carry the published ARN, got {action}"
        );
        assert_eq!(
            action.get("ActionName").and_then(Value::as_str),
            Some(row.action_name),
            "case {case:?}: expected the declared action name, got {action}"
        );
        assert_eq!(
            action
                .get("Definition")
                .and_then(|definition| definition.get("CommandText"))
                .and_then(Value::as_str),
            Some(row.command_text),
            "case {case:?}: expected the declared command text, got {action}"
        );
        assert_eq!(
            action.get("AliasName").and_then(Value::as_str),
            row.alias_name,
            "case {case:?}: expected the declared alias, got {action}"
        );

        // The tags the declaration asked for reached that service too, on the same handle —
        // beside the stack-level tags CloudFormation propagates to the resources it creates and
        // the three it records itself.
        let held = resource_tags(&router, region, &physical_id).await;
        for (key, value) in row.declared_tags.iter().chain(row.stack_tags) {
            assert_eq!(
                held.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected AWS Chatbot to hold the tag {key}={value} on \
                 {physical_id}, got {held:?}"
            );
        }
        assert_eq!(
            held.get("aws:cloudformation:logical-id").map(String::as_str),
            Some(row.logical_id),
            "case {case:?}: expected CloudFormation's own logical-id tag on {physical_id}, got \
             {held:?}"
        );
    }
}

/// Deleting the stack takes the custom action away in AWS Chatbot itself: the action the stack
/// published an ARN for is no longer one that service holds, and the handle the stack published
/// no longer resolves there — it is that service's modelled 404, worded around the action the
/// requested ARN names and the account serving the request.
#[tokio::test]
async fn deleting_the_stack_deletes_the_custom_action_it_created() {
    let router = build_router();
    let case = "an action deleted with its stack";
    let region = "us-east-1";
    let stack_name = "chatbot-custom-action-deleted";
    let action_name = "retired-action";
    let template = json!({
        "Resources": {
            "Action": {
                "Type": CHATBOT_CUSTOM_ACTION,
                "Properties": {
                    "ActionName": action_name,
                    "Definition": {"CommandText": "echo bye"},
                },
            },
        },
        "Outputs": {"ActionRef": {"Value": {"Ref": "Action"}}},
    })
    .to_string();

    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[
            ("StackName".to_string(), stack_name.to_string()),
            ("TemplateBody".to_string(), template),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let (stack_status, described) = settled_stack(&router, region, stack_name).await;
    assert_eq!(
        stack_status, "CREATE_COMPLETE",
        "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {described}"
    );
    let arn = outputs_of(&described)
        .get("ActionRef")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no ActionRef output in {described}"));
    assert_eq!(
        arn,
        custom_action_arn(action_name),
        "case {case:?}: expected the action's account-scoped ARN"
    );
    assert_eq!(
        listed_custom_actions(&router, region).await,
        vec![arn.clone()],
        "case {case:?}: expected AWS Chatbot to hold the created action {arn}"
    );

    let (status, deleted) = on_stack(&router, region, "DeleteStack", stack_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    let described = deleted_stack(&router, region, stack_name).await;
    let stack_status = opt_element(&described, "StackStatus").unwrap_or_default();
    assert!(
        stack_status.is_empty() || stack_status == "DELETE_COMPLETE",
        "case {case:?}: expected the stack to be deleted, got {stack_status:?} with {described}"
    );
    let actions = listed_custom_actions(&router, region).await;
    assert!(
        actions.is_empty(),
        "case {case:?}: expected AWS Chatbot to hold no custom action once the stack is deleted, \
         got {actions:?}"
    );

    // The handle the stack published no longer resolves in that service: its modelled 404,
    // whose message names the action off the requested ARN and the account serving the request.
    let (status, refused) = get_custom_action(&router, region, &arn).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected HTTP 404 reading the deleted action {arn}, got {status} with \
         {refused}"
    );
    assert_eq!(
        refused.get("__type").and_then(Value::as_str),
        Some("ResourceNotFoundException"),
        "case {case:?}: expected that service's modelled not-found code, got {refused}"
    );
    let expected_message = format!("sdk action [{action_name}] not found for account [{ACCOUNT}]");
    assert_eq!(
        refused.get("Message").and_then(Value::as_str),
        Some(expected_message.as_str()),
        "case {case:?}: expected the not-found message AWS Chatbot words for a missing action, \
         got {refused}"
    );
}

/// What the pre-deployment validation must report about one refused declaration.
struct Refusal {
    /// The value it rejected, which the reason quotes.
    rejected: &'static str,
    /// The path under the resource's `Properties` the rejected value sits at.
    at: &'static str,
    /// The published form that value is held to, which the reason quotes beside it.
    pattern: &'static str,
}

/// The published form of a custom action's own name and of the alias it is invoked by, from
/// `CreateCustomAction`'s `ActionName` and `AliasName` members.
const ACTION_NAME_PATTERN: &str = r"^[a-zA-Z0-9_-]{1,64}$";
const ALIAS_NAME_PATTERN: &str = r"^[A-Za-z0-9-_]+$";

/// A declared value outside the published form its property is held to fails the deployment at
/// the PRE-DEPLOYMENT stage: the submission is accepted, the stack settles `ROLLBACK_COMPLETE`
/// with one `VALIDATION_ERROR` operation event naming the validation, its status, the value it
/// rejected beside the form it is held to and the member's own path — and AWS Chatbot is asked
/// for nothing.
///
/// This is the boundary the report that led here is about: a bad PROPERTY is not an
/// unrecognised TYPE, so the refusal is the validation's, on the resource, and never a
/// template-format error about the type.
#[tokio::test]
async fn an_action_name_outside_its_published_form_rolls_the_stack_back() {
    // (case, the properties declared, the refusal the validation must report)
    let rows: &[(&str, Value, Refusal)] = &[
        (
            "an action name carrying spaces, which its alphabet does not admit",
            json!({
                "ActionName": "bad action name",
                "Definition": {"CommandText": "echo bad action name"},
            }),
            Refusal {
                rejected: "bad action name",
                at: "ActionName",
                pattern: ACTION_NAME_PATTERN,
            },
        ),
        (
            "an action name carrying a character outside its alphabet",
            json!({
                "ActionName": "runbook.restart",
                "Definition": {"CommandText": "echo hi"},
            }),
            Refusal {
                rejected: "runbook.restart",
                at: "ActionName",
                pattern: ACTION_NAME_PATTERN,
            },
        ),
        (
            "a chat-channel alias carrying a space, the other patterned name of the type",
            json!({
                "ActionName": "restart-web",
                "AliasName": "restart web",
                "Definition": {"CommandText": "echo hi"},
            }),
            Refusal {
                rejected: "restart web",
                at: "AliasName",
                pattern: ALIAS_NAME_PATTERN,
            },
        ),
    ];

    for (index, (case, properties, refusal)) in rows.iter().enumerate() {
        let router = build_router();
        let region = "us-east-2";
        let logical_id = "Action";
        let stack_name = format!("chatbot-custom-action-refused-{index}");
        let template = json!({
            "Resources": {logical_id: {
                "Type": CHATBOT_CUSTOM_ACTION,
                "Properties": properties,
            }},
        })
        .to_string();

        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[
                ("StackName".to_string(), stack_name.clone()),
                ("TemplateBody".to_string(), template),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack — the type is one a template may \
             declare, so a bad property value is not a template-format error — got {status} with \
             body {body}"
        );
        let (stack_status, described) = settled_stack(&router, region, &stack_name).await;
        assert_eq!(
            stack_status, "ROLLBACK_COMPLETE",
            "case {case:?}: expected the stack to settle ROLLBACK_COMPLETE, got {described}"
        );

        // The DETAIL: the operation event naming the validation, its status, how its failure was
        // handled, the value it rejected beside the form that value is held to, and the member
        // of the template it was carried at.
        let (status, events) = on_stack(&router, region, "DescribeEvents", &stack_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the operation's events must be readable, got {status} with {events}"
        );
        let reported: Vec<Vec<String>> = members_of(&events)
            .into_iter()
            .filter(|event| !elements(event, "ValidationName").is_empty())
            .map(|event| {
                [
                    "LogicalResourceId",
                    "ResourceType",
                    "EventType",
                    "ValidationName",
                    "ValidationStatus",
                    "ValidationFailureMode",
                    "ValidationStatusReason",
                    "ValidationPath",
                ]
                .iter()
                .map(|field| {
                    elements(event, field)
                        .into_iter()
                        .next()
                        .unwrap_or_default()
                })
                .collect()
            })
            .collect();
        let expected: Vec<Vec<String>> = vec![vec![
            logical_id.to_string(),
            CHATBOT_CUSTOM_ACTION.to_string(),
            "VALIDATION_ERROR".to_string(),
            "PROPERTY_VALIDATION".to_string(),
            "FAILED".to_string(),
            "FAIL".to_string(),
            format!(
                "Property value [{}] does not match pattern: {}",
                refusal.rejected, refusal.pattern
            ),
            format!("/Resources/{logical_id}/Properties/{}", refusal.at),
        ]];
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the validation results {expected:?}, got {reported:?}"
        );

        // The service that OWNS the type is the proof: a refused deployment asked it for
        // nothing.
        let actions = listed_custom_actions(&router, region).await;
        assert!(
            actions.is_empty(),
            "case {case:?}: expected the refused create to leave no custom action, got \
             {actions:?}"
        );
    }
}
