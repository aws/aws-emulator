Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__mediaconnect.deploy-mediaconnect-audio-media-stream-without-attributes-rejected cloudformation__mediaconnect.deploy-mediaconnect-flow-media-stream-round-trip-then-child-and-stack-delete cloudformation__mediaconnect.deploy-mediaconnect-flow-output-attaches-then-child-and-stack-delete cloudformation__mediaconnect.deploy-mediaconnect-flow-reads-back-then-not-found-after-delete cloudformation__mediaconnect.deploy-mediaconnect-flow-source-joins-failover-flow-then-child-and-stack-delete cloudformation__mediaconnect.deploy-mediaconnect-flow-source-on-flow-without-failover-rejected cloudformation__mediaconnect.deploy-mediaconnect-flow-vpc-interface-added-then-dropped-from-same-flow cloudformation__mediaconnect.deploy-mediaconnect-flow-vpc-interface-outside-flow-zone-rejected cloudformation__mediaconnect.deploy-mediaconnect-gateway-reads-back-networks-then-deleted-with-stack cloudformation__mediaconnect.deploy-mediaconnect-router-input-round-trip-then-child-and-stack-delete cloudformation__mediaconnect.deploy-mediaconnect-router-output-reads-back-then-not-found-after-delete cloudformation__mediaconnect.deploy-mediaconnect-source-endpoint-round-trip-then-stack-delete
Issue-Key: cloudformation__mediaconnect|CreateStack|ValidationError
Issue-Commit: 109a3a3dfc3eb99ccd113b2abd360b6d162afb01

# cloudformation__mediaconnect: no AWS::MediaConnect::* resource type is registered — CreateStack refuses every MediaConnect template with "Template format error: Unrecognized resource types"

> _Note: this issue was identified against the code base at commit `109a3a3dfc3eb99ccd113b2abd360b6d162afb01`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One root cause, filed for service heading `cloudformation__mediaconnect`; it blocks all 12 checks the suite lists under that heading (0/12 passed).

=== Cause 1 of 1: CloudFormation's resource-type registry carries none of the AWS::MediaConnect::* types, so CreateStack rejects the template outright ===
AWS: CloudFormation publishes the MediaConnect resource types as first-class provider types — AWS::MediaConnect::Flow, ::FlowSource, ::FlowOutput, ::FlowMediaStream, ::FlowVpcInterface, ::Gateway, ::RouterNetworkInterface, ::RouterInput, ::RouterOutput and ::SourceEndpoint (see the AWS::MediaConnect resource-type reference). A CreateStack whose template declares them is ACCEPTED: the call answers 200 with a StackId, the stack walks CREATE_IN_PROGRESS -> CREATE_COMPLETE, each resource records a physical id (the MediaConnect ARN) readable by DescribeStackResources, Ref/Fn::GetAtt resolve against it, and DeleteStack removes the underlying flow/gateway/endpoint so the corresponding MediaConnect read answers 404 NotFoundException afterwards. When a declared property is invalid, AWS still accepts the template and fails at the RESOURCE level: the stack rolls back and the resource's CREATE_FAILED ResourceStatusReason is the handler envelope `Resource handler returned message: "<the MediaConnect error message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)` — e.g. message `Validation failed:\nA MediaStream of type audio must specify attributes. (Service: MediaConnect; Operation: AddFlowMediaStreams; Status Code: 400; Error Code: BadRequestException; Request ID: <id>)` with HandlerErrorCode `InvalidRequest`. `Template format error: Unrecognized resource types: [...]` is AWS's own wording, but it is reserved for types that genuinely do not exist; its fixed text is `Template format error: Unrecognized resource types: [` + the comma-joined type names + `]`.
Emulator: every CreateStack carrying a MediaConnect resource is refused up front with HTTP 400, error code `ValidationError` and exactly that message, naming the MediaConnect types in the template: `[AWS::MediaConnect::Flow]`, `[AWS::MediaConnect::Flow, AWS::MediaConnect::FlowMediaStream]`, `[AWS::MediaConnect::Flow, AWS::MediaConnect::FlowOutput]`, `[AWS::MediaConnect::Flow, AWS::MediaConnect::FlowSource]`, `[AWS::MediaConnect::Gateway]`, `[AWS::MediaConnect::RouterNetworkInterface, AWS::MediaConnect::RouterInput]`, `[AWS::MediaConnect::RouterNetworkInterface, AWS::MediaConnect::RouterOutput]`, `[AWS::MediaConnect::SourceEndpoint]`. No stack is ever created, so no resource provisioning, no rollback reason, no child-resource delete and no post-delete MediaConnect 404 can be observed.
Why: MediaConnect cannot be provisioned declaratively at all against the emulator. Every IaC client (CloudFormation templates, CDK, SAM, Serverless) fails at the first API call with a template-format error, so no infrastructure-as-code path to flows, gateways, router inputs/outputs or source endpoints exists, and the negative checks that depend on a resource-level CREATE_FAILED reason cannot be reached either. The same class of gap is already filed for other services (e.g. 20261204T061658Z-cloudformation-gamelift-aws-gamelift-containerfleet-is-not-a.md and 20261209T081459Z-cloudformation-iotsecuretunneling-aws-iotsecuretunneling-tunnel-is-not-a.md); neither covers the MediaConnect types.
Fix: CloudFormation's resource-type registry / provider dispatch in the cloudformation service crate (the table CreateStack's template validation consults, and the per-type create/read/update/delete providers) — register the AWS::MediaConnect::* types listed above and route their lifecycle to the mediaconnect crate's state, surfacing a MediaConnect refusal as a resource-level CREATE_FAILED with the `Resource handler returned message: "..." (RequestToken: ..., HandlerErrorCode: ...)` envelope instead of a template-format ValidationError.
Traces: cloudformation__mediaconnect.deploy-mediaconnect-flow-reads-back-then-not-found-after-delete, cloudformation__mediaconnect.deploy-mediaconnect-flow-media-stream-round-trip-then-child-and-stack-delete, cloudformation__mediaconnect.deploy-mediaconnect-audio-media-stream-without-attributes-rejected, cloudformation__mediaconnect.deploy-mediaconnect-flow-output-attaches-then-child-and-stack-delete, cloudformation__mediaconnect.deploy-mediaconnect-flow-source-joins-failover-flow-then-child-and-stack-delete, cloudformation__mediaconnect.deploy-mediaconnect-flow-source-on-flow-without-failover-rejected, cloudformation__mediaconnect.deploy-mediaconnect-flow-vpc-interface-added-then-dropped-from-same-flow, cloudformation__mediaconnect.deploy-mediaconnect-flow-vpc-interface-outside-flow-zone-rejected, cloudformation__mediaconnect.deploy-mediaconnect-gateway-reads-back-networks-then-deleted-with-stack, cloudformation__mediaconnect.deploy-mediaconnect-router-input-round-trip-then-child-and-stack-delete, cloudformation__mediaconnect.deploy-mediaconnect-router-output-reads-back-then-not-found-after-delete, cloudformation__mediaconnect.deploy-mediaconnect-source-endpoint-round-trip-then-stack-delete.

## Evidence
Replay report: cloudformation__mediaconnect 0/12 passed (0%), 12 failed, every one an `error` raised by the check's first CreateStack call.

All twelve fail identically in shape:
  botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [<types>]

Per check, the types named in the refusal:
  deploy-mediaconnect-flow-reads-back-then-not-found-after-delete:                 [AWS::MediaConnect::Flow]
  deploy-mediaconnect-audio-media-stream-without-attributes-rejected:              [AWS::MediaConnect::Flow]
  deploy-mediaconnect-flow-vpc-interface-added-then-dropped-from-same-flow:        [AWS::MediaConnect::Flow]
  deploy-mediaconnect-flow-vpc-interface-outside-flow-zone-rejected:               [AWS::MediaConnect::Flow]
  deploy-mediaconnect-flow-media-stream-round-trip-then-child-and-stack-delete:    [AWS::MediaConnect::Flow, AWS::MediaConnect::FlowMediaStream]
  deploy-mediaconnect-flow-output-attaches-then-child-and-stack-delete:            [AWS::MediaConnect::Flow, AWS::MediaConnect::FlowOutput]
  deploy-mediaconnect-flow-source-joins-failover-flow-then-child-and-stack-delete: [AWS::MediaConnect::Flow, AWS::MediaConnect::FlowSource]
  deploy-mediaconnect-flow-source-on-flow-without-failover-rejected:               [AWS::MediaConnect::Flow, AWS::MediaConnect::FlowSource]
  deploy-mediaconnect-gateway-reads-back-networks-then-deleted-with-stack:         [AWS::MediaConnect::Gateway]
  deploy-mediaconnect-router-input-round-trip-then-child-and-stack-delete:         [AWS::MediaConnect::RouterNetworkInterface, AWS::MediaConnect::RouterInput]
  deploy-mediaconnect-router-output-reads-back-then-not-found-after-delete:        [AWS::MediaConnect::RouterNetworkInterface, AWS::MediaConnect::RouterOutput]
  deploy-mediaconnect-source-endpoint-round-trip-then-stack-delete:                [AWS::MediaConnect::SourceEndpoint]

expected (AWS): CreateStack answers 200 with a StackId; DescribeStacks reports CREATE_IN_PROGRESS then CREATE_COMPLETE; each MediaConnect resource is readable through the MediaConnect API by the physical id the stack recorded; after DeleteStack the stack reaches DELETE_COMPLETE and the MediaConnect read of that ARN is refused 404 NotFoundException with message 'Not found: <arn>'. For the two rejection checks, the stack is accepted and rolls back with a resource-level CREATE_FAILED whose reason is 'Resource handler returned message: "<MediaConnect BadRequestException message>" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)'.
actual: 400 ValidationError at CreateStack; no stack, no events, no resources.

## Steps to Reproduce
Boot the emulator and run the behavioral suite (run_behavioral_suite), or with a botocore `cloudformation` client pointed at the emulator endpoint:

cf.create_stack(StackName='mc-flow', TemplateBody=json.dumps({'Resources': {'Flow': {'Type': 'AWS::MediaConnect::Flow', 'Properties': {'Name': 'flow1', 'Source': {'Name': 'source1', 'Protocol': 'rtp', 'WhitelistCidr': '0.0.0.0/0'}}}}})) -> observe 400 ValidationError 'Template format error: Unrecognized resource types: [AWS::MediaConnect::Flow]' instead of a StackId and a stack that reaches CREATE_COMPLETE.

Repeat with a template declaring AWS::MediaConnect::FlowSource, ::FlowOutput, ::FlowMediaStream, ::FlowVpcInterface, ::Gateway, ::RouterNetworkInterface, ::RouterInput, ::RouterOutput or ::SourceEndpoint — each is named in the same refusal.
