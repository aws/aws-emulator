Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__cloudformation.cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled
Issue-Key: cloudcontrol__cloudformation.cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update|_first_deploy#18|AssertionError|assert rows and all(any(m in (r[2] or "").lower() for m in _ROLE_NOT_READY)
Issue-Key: cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types|run#33|AssertionError|assert got == want, f"listener read {got!r}, expected {want!r}"
Issue-Key: cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id|run#28|AssertionError|assert p == want, f"route reads {p!r}, expected {want!r}"
Issue-Key: cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled|run#32|AssertionError|assert (props["StackName"], props["TemplateBody"], props["Tags"]) == (name, _INNER, tags_in), (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# cloudcontrol__cloudformation: 4 net-new causes — a Guard hook sees a non-null Previous template on stack CREATE, two read projections mistype/leak resource-model properties, and the IaC generator renders a nested stack's TemplateBody as a JSON string

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResource

## Description
This issue bundles 4 net-new root causes found by the behavioral suite. All four failing checks are listed under the suite's `cloudcontrol__cloudformation` heading, so all four carry that one service token. The fifth failing check under that heading (deploy-account-types-getresource-by-stack-physical-id) is filed separately because it reopens a fixed issue. None of the four below is marked OWNED or ALREADY FILED. Related but NOT covering: fixed issue 20261222T171506Z-cloudformation-6-net-new-causes-guardhook-createresource... and fixed issue 20261217T020047Z-cloudcontrol-cloudformation-six-net-new-causes-cloud-control.md both touch Guard hooks and stack-provisioned reads; neither describes the hook input's Previous template or the three projection defects here.

Cause 1 of 4: on a stack CREATE the Guard hook input carries a non-null previous template, so a rule that asserts there is none fails (failing check: cloudcontrol__cloudformation.cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update).
AWS: a Guard hook targeting STACK evaluates CreateStack and UpdateStack with different inputs — on a CREATE there is no previously deployed template, so the hook payload's previous-template slot is null/absent, and only on an UPDATE is it the stack's last deployed template. That is what lets a rule tell a create from an update (reference: https://docs.aws.amazon.com/cloudformation-cli/latest/hooks-userguide/guard-hooks-write-rules.html). A Guard rule `rule previous_template_absent { Previous == null }` therefore PASSES on the create, and the stack's hook row reports HookStatus HOOK_COMPLETE_SUCCEEDED. Recorded behavior only for the exact payload key; the model says nothing about hook input shape.
Emulator: the same rule FAILS on the stack create. The stack reaches CREATE_COMPLETE (the hook is in WARN mode) but its hook row is `('HOOK_COMPLETE_FAILED', 'WARN', 'Hook failed with message: Template failed validation, the following rule(s) failed: previous_template_absent.')`, i.e. Previous was non-null on a create.
Why: the create/update distinction is the whole point of a Guard hook's Previous binding. A rule that only permits a property to be introduced on a create, or only permits a value to move in one direction across an update, evaluates against the wrong input: in FAIL mode it blocks every create of a compliant stack, and in WARN mode it emits a false finding on every create. Governance built on Previous is simply wrong against the emulator.
Fix: the hook-invocation input assembly in the CloudFormation hook layer — the step that builds a STACK-target Guard hook's payload must leave the previous-template binding null for a CreateStack invocation and populate it with the last deployed template only for an UpdateStack invocation. The WARN-mode pass-through behaviour and the hook row's shape are already correct.
Traces: cloudcontrol__cloudformation.cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update.

Cause 2 of 4: GetResource of AWS::ElasticLoadBalancingV2::Listener mistypes Port as a string and reports no DefaultActions (failing check: cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types).
AWS: Cloud Control's resource model is the type's schema-typed properties. AWS::ElasticLoadBalancingV2::Listener declares Port as an integer and DefaultActions as the listener's configured action list, so a GetResource on a stack-provisioned listener reads Port as a JSON number and DefaultActions as the one forward action naming the stack's target group — recorded behavior only for the member set; the type's schema fixes the types. The arn values in the recording are per-run.
Emulator: Port is rendered as the string `'8080'` instead of the number `8080`, and DefaultActions reads as an empty list where the listener does have a forward action to its target group.
Why: a client deserialising the model against the resource schema gets a type error on Port, and a drift/diff tool comparing the template's `Port: 8080` to the model's `"8080"` reports a spurious change. An empty DefaultActions says the listener routes nowhere, so an inventory or a reconciliation loop concludes the listener is misconfigured and tries to re-add the action it already has.
Fix: the AWS::ElasticLoadBalancingV2::Listener read projection in the Cloud Control resource-model serializer — Port must be emitted with its schema integer type, and DefaultActions must be read from the listener's actual configured actions rather than defaulted to empty.
Traces: cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types.

Cause 3 of 4: GetResource of AWS::EC2::Route leaks EC2 describe-only fields (`Origin`, `State`) that the resource type's schema does not declare (failing check: cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id).
AWS: the Cloud Control model for AWS::EC2::Route carries only the properties the type's schema declares — for a route to a network interface that is RouteTableId, CidrBlock, DestinationCidrBlock and NetworkInterfaceId. `Origin` and `State` are members of EC2's own DescribeRouteTables route structure, not of the AWS::EC2::Route resource schema, so they are absent from the resource model. Recorded behavior only; the cidr, rtb- and eni- ids are values from the request and from state.
Emulator: the model additionally carries `'Origin': 'CreateRoute'` and `'State': 'blackhole'`, i.e. the EC2 route record is passed through instead of being projected through the resource schema (and the state reported is `blackhole` for a route whose interface the stack created).
Why: Cloud Control's contract is that the model validates against the type's schema. Extra properties break strict-schema deserialisers, and they leak into generated templates and into UpdateResource patch documents, where a property the schema does not declare is then refused. A consumer that trusts `State` also reads the route as black-holed when it is live.
Fix: the AWS::EC2::Route read projection in the Cloud Control resource-model serializer — project only the schema-declared properties and drop the EC2 describe-only members.
Traces: cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id.

Cause 4 of 4: the IaC generator renders an AWS::CloudFormation::Stack resource's TemplateBody as an escaped JSON string instead of the nested template object (failing check: cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled).
AWS: GetGeneratedTemplate for a generated template that models an AWS::CloudFormation::Stack returns TemplateBody as the nested template itself — a JSON object with AWSTemplateFormatVersion and Resources as structured members — matching the same property as read through Cloud Control's GetResource, so the generated template can be deployed as-is. Recorded behavior only; the stack name, stack id and tag values are per-run.
Emulator: the generated template's TemplateBody is the string `'{"AWSTemplateFormatVersion": "2010-09-09", "Resources": {"Pin": {"Type": "AWS::CloudFormation::WaitConditionHandle"}}}'` — the template serialised into a string member — where the comparison expects the object. StackName and Tags are correct.
Why: a generated template is consumed by deploying it. A nested stack whose TemplateBody is a quoted string either fails template validation or deploys a child whose body is a literal string, so the round trip (describe an existing stack, regenerate it, redeploy it) does not reproduce the stack. Tooling that diffs the generated body against the live body also compares a string to an object and reports every stack as changed.
Fix: the generated-template renderer for AWS::CloudFormation::Stack in the CloudFormation IaC-generator path — TemplateBody must be emitted as the nested template object, consistent with the value Cloud Control's GetResource reports for the same property.
Traces: cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 2402/3771 passed, 729 mismatched, 640 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Per-service: cloudcontrol__cloudformation 10/15 (67%), 5 failed. None of the four checks below is marked OWNED or ALREADY FILED.

Cause 1 — [mismatch] cloudcontrol__cloudformation.cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update
  check_..._guard_hook_sees_no_previous_template_on_stack_create_but_last_deployed_on_update.py, line 177 (_first_deploy):
    _RULES = "rule previous_template_absent {\n    Previous == null\n}"   # passes only when the hook input carries no previous template
    assert rows and all(any(m in (r[2] or "").lower() for m in _ROLE_NOT_READY) for r in rows)
  AssertionError: the create was judged for another reason: [('CREATE_COMPLETE', [('HOOK_COMPLETE_FAILED', 'WARN', 'Hook failed with message: Template failed validation, the following rule(s) failed: previous_template_absent.')])]
  Expected: the create's hook row is HOOK_COMPLETE_SUCCEEDED (the rule passes because Previous is null on a create).
  Actual:   HOOK_COMPLETE_FAILED with "Template failed validation, the following rule(s) failed: previous_template_absent." — the rule name in that message is the check's own rule name; the divergence is that the rule evaluated false, i.e. Previous was non-null.

Cause 2 — [mismatch] cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types
  check_..._rejects_ecs_service_physical_id_reads_other_stack_types.py, line 340:
    assert got == want, f"listener read {got!r}, expected {want!r}"
  AssertionError: listener read ('<listener arn>', {'ListenerArn': '<listener arn>', 'LoadBalancerArn': '<lb arn>', 'Port': '8080', 'Protocol': 'TCP'}, []), expected ('<listener arn>', {'ListenerArn': '<listener arn>', 'LoadBalancerArn': '<lb arn>', 'Port': 8080, 'Protocol': 'TCP'}, [('forward', '<target group arn>')])
  Expected: Port 8080 as a number; DefaultActions [(forward, <the stack's target group arn>)].
  Actual:   Port '8080' as a string; DefaultActions [].
  The arns and the port number itself are per-run/request values; the requirement is the JSON type of Port and the presence of the forward action.

Cause 3 — [mismatch] cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id
  check_..._deploy_ec2_network_types_getresource_by_stack_physical_id.py, line 276:
    assert p == want, f"route reads {p!r}, expected {want!r}"
  AssertionError: route reads {'DestinationCidrBlock': '10.43.7.0/24', 'NetworkInterfaceId': 'eni-...', 'Origin': 'CreateRoute', 'State': 'blackhole', 'RouteTableId': 'rtb-...', 'CidrBlock': '10.43.7.0/24'}, expected {'RouteTableId': 'rtb-...', 'CidrBlock': '10.43.7.0/24', 'DestinationCidrBlock': '10.43.7.0/24', 'NetworkInterfaceId': 'eni-...'}
  Expected: exactly the four schema-declared properties.
  Actual:   those four plus 'Origin': 'CreateRoute' and 'State': 'blackhole'. The cidr and the rtb-/eni- ids are values from the request and from state.

Cause 4 — [mismatch] cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled
  check_..._iac_generator_unregistered_type_rejected_while_cloudcontrol_stack_is_modelled.py, line 155:
    _INNER = {"AWSTemplateFormatVersion": "2010-09-09", "Resources": {"Pin": {"Type": "AWS::CloudFormation::WaitConditionHandle"}}}
    assert (props["StackName"], props["TemplateBody"], props["Tags"]) == (name, _INNER, tags_in)
  AssertionError: the generated template models the stack as {'StackId': '<stack arn>', 'StackName': '<name>', 'TemplateBody': '{"AWSTemplateFormatVersion": "2010-09-09", "Resources": {"Pin": {"Type": "AWS::CloudFormation::WaitConditionHandle"}}}', 'Tags': [{'Key': 'sim2real', 'Value': '<check>'}], 'DisableRollback': False, 'EnableTerminationProtection': False}
  Expected: TemplateBody is the nested template OBJECT.
  Actual:   TemplateBody is that template serialised to a STRING. StackName and Tags match. The stack name/id and tag value are per-run.

Model (smithy_query, services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json): the resource model Cloud Control returns is schema-typed per resource type; the Smithy model itself carries no per-type property typing, so causes 2–4 are recorded behavior plus the resource type schemas.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Cause 1: replay cloudcontrol__cloudformation.cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update. By hand: create an AWS::CloudFormation::GuardHook (through Cloud Control CreateResource) in WARN mode, STACK target, with the Guard rule `rule previous_template_absent { Previous == null }`; then CreateStack a one-resource stack (a single AWS::CloudFormation::WaitConditionHandle) and read DescribeStackEvents for the hook rows. The create's hook row reports HOOK_COMPLETE_FAILED on previous_template_absent; AWS reports HOOK_COMPLETE_SUCCEEDED because Previous is null on a create.
3. Confirm the other half still holds after the fix: UpdateStack the same stack and the SAME rule must now FAIL (Previous is the last deployed template on an update), with the update still completing because the hook is in WARN mode.
4. Cause 2: replay cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types. By hand: CreateStack a network load balancer, a target group and an AWS::ElasticLoadBalancingV2::Listener with a forward DefaultAction to the target group; then cloudcontrol GetResource(TypeName="AWS::ElasticLoadBalancingV2::Listener", Identifier=<listener arn>). Port comes back as a quoted string and DefaultActions as [].
5. Cause 3: replay cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id. By hand: CreateStack a VPC, subnet, network interface, route table and an AWS::EC2::Route to the interface; then cloudcontrol GetResource(TypeName="AWS::EC2::Route", Identifier=<the route's physical id>). The model carries Origin and State, which the AWS::EC2::Route schema does not declare.
6. Cause 4: replay cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled. By hand: Cloud Control CreateResource(TypeName="AWS::CloudFormation::Stack", DesiredState={StackName, TemplateBody, Tags}); then CreateGeneratedTemplate over that stack's AWS::CloudFormation::Stack resource and GetGeneratedTemplate. The modelled resource's TemplateBody is a JSON string; AWS renders it as the nested template object, equal to the TemplateBody Cloud Control's own GetResource reports.
7. Re-replay all four check ids in trace_ids before closing.
