Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ivs.deploy-ivs-channel-stream-key-playback-key-pair-and-restriction-policy-round-trip-and-delete
Issue-Key: cloudformation__ivs.deploy-ivs-channel-stream-key-playback-key-pair-and-restriction-policy-round-trip-and-delete|run#10|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.ivs#AmazonInteractiveVideoService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ivs#AmazonInteractiveVideoService
Issue-Commit: c8fa041615226e714c9dbac79931987a6c1be829

# cloudformation__ivs: an AWS::IVS::StreamKey declared beside its AWS::IVS::Channel fails creation, so the whole IVS channel stack rolls back (ROLLBACK_COMPLETE)

> _Note: this issue was identified against the code base at commit `c8fa041615226e714c9dbac79931987a6c1be829`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause. AWS::IVS::StreamKey cannot be created inside a stack that also declares the AWS::IVS::Channel it points at, so the stack rolls back and no IVS estate is deployed.

AWS: AWS::IVS::StreamKey is a public CloudFormation resource type whose only required property is ChannelArn. In a template that declares `Channel` (AWS::IVS::Channel) and a `StreamKey` whose ChannelArn is {"Fn::GetAtt": ["Channel", "Arn"]}, CloudFormation creates the channel, then the stream key, and the stack reaches CREATE_COMPLETE; the StreamKey's Ref is the stream key ARN and ivs:ListStreamKeys(channelArn) lists exactly that one key. Smithy (com.amazonaws.ivs) CreateStreamKey — POST /CreateStreamKey, input channelArn: ChannelArn (required, @length 1..128, @pattern ^arn:aws:ivs:[a-z0-9-]+:[0-9]+:channel/[a-zA-Z0-9-]+$), output streamKey; modelled errors AccessDeniedException 403, PendingVerification 403, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ValidationException 400. Recorded behavior: the four-resource stack (Channel, StreamKey, PlaybackKeyPair, PlaybackRestrictionPolicy) deploys to CREATE_COMPLETE, an update dropping only the StreamKey leaves the channel answering with zero stream keys, and the stack delete removes the rest.
Emulator: the other three resources reach CREATE_COMPLETE and the StreamKey reaches CREATE_FAILED, which rolls the stack back — the recorded event sequence is [('Policy','CREATE_COMPLETE'), ('KeyPair','CREATE_COMPLETE'), ('Channel','CREATE_COMPLETE'), ('StreamKey','CREATE_FAILED'), ('StreamKey','DELETE_COMPLETE'), ('KeyPair','DELETE_COMPLETE'), ('Policy','DELETE_COMPLETE'), ('Channel','DELETE_COMPLETE'), (<stack name>,'ROLLBACK_COMPLETE')], i.e. final stack status ROLLBACK_COMPLETE instead of CREATE_COMPLETE. Hypothesis: this emulator's ivs:CreateChannel mints a default stream key for the new channel (its CreateChannel response carries one), so the template's explicit StreamKey is a second key for the same channel and the create is refused (the one-key-per-channel limit surfaces as ServiceQuotaExceededException); the suite report carries the resource statuses but not the ResourceStatusReason, so the precise refusal is not pinned by the recording — what IS pinned is that the resource fails and the stack rolls back.
Why: no IVS channel estate that declares its own stream key — the shape every broadcaster template uses, since the stream key is what an encoder needs — can be deployed at all. The failure is not confined to the StreamKey: CloudFormation rolls the whole stack back, so the channel, playback key pair and restriction policy are deleted too, and a client gets an empty account where AWS gives it a working channel. Nothing downstream of the create (the Ref/GetAtt outputs, the child-before-parent update that drops the stream key, and the stack delete) can be exercised.
Fix: the AWS::IVS::StreamKey resource provider in the CloudFormation crate (services/service-com-amazonaws-cloudformation-cloudformation, resource handling in src/state.rs) together with the AWS::IVS::Channel provider's create path — a channel created by CloudFormation must leave the template's StreamKey resource free to be the channel's stream key (either the Channel provider must not leave a default key behind, or the StreamKey provider must adopt/replace it), and any IVS refusal must be propagated as the resource's ResourceStatusReason.
Traces: cloudformation__ivs.deploy-ivs-channel-stream-key-playback-key-pair-and-restriction-policy-round-trip-and-delete.

No open issue covers this. The resolved 20261109T223435Z-cloudformation-ivs-2-net-new-causes-aws-ivs.md covered registering AWS::IVS::PlaybackRestrictionPolicy (which now creates fine here) and playback-key-material validation, and never named AWS::IVS::StreamKey; the open cloudformation__ivs__s3 issues (20261109T220008Z, 20261227T121157Z) are about recording configurations and S3 buckets, and the open cloudformation__ivs__mediatailor issue (20261109T113214Z, which OWNS this run's other two CloudFormation failures) is about unrecognized AdConfiguration/PlaybackConfiguration types.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): 74/85 passed (87.1%); cloudformation__ivs 1/2 (50%), 1 failed.

cloudformation__ivs.deploy-ivs-channel-stream-key-playback-key-pair-and-restriction-policy-round-trip-and-delete [mismatch]:
  Expected: DescribeStacks reports StackStatus 'CREATE_COMPLETE' for the stack declaring Channel + StreamKey + KeyPair + Policy.
  Actual:   "AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Policy', 'CREATE_COMPLETE'), ('KeyPair', 'CREATE_COMPLETE'), ('Channel', 'CREATE_COMPLETE'), ('StreamKey', 'CREATE_FAILED'), ('StreamKey', 'DELETE_COMPLETE'), ('KeyPair', 'DELETE_COMPLETE'), ('Policy', 'DELETE_COMPLETE'), ('Channel', 'DELETE_COMPLETE'), ('sim2real-behav-ivsall-5800e89be304', 'ROLLBACK_COMPLETE')]" — the stack name in the last row is that run's generated name.
  The StreamKey is the only resource that failed; Channel, PlaybackKeyPair and PlaybackRestrictionPolicy all reached CREATE_COMPLETE before the rollback deleted them. Every later phase of the check (Ref/GetAtt outputs compared against ivs:ListChannels / GetChannel / ListStreamKeys / ListPlaybackKeyPairs / ListPlaybackRestrictionPolicies, the UpdateStack that drops the StreamKey and must leave the channel with zero stream keys, and the final DeleteStack) was unreachable.

## Steps to Reproduce
Boot the emulator from this checkout and point botocore at it with region us-west-2.
1. Build a template with Resources: Channel {Type: AWS::IVS::Channel, Properties: {Name: <n>, Type: BASIC}}, StreamKey {Type: AWS::IVS::StreamKey, Properties: {ChannelArn: {"Fn::GetAtt": ["Channel", "Arn"]}}}, KeyPair {Type: AWS::IVS::PlaybackKeyPair, Properties: {Name: <kp>, PublicKeyMaterial: <a fresh ECDSA P-384 SubjectPublicKeyInfo PEM>}}, Policy {Type: AWS::IVS::PlaybackRestrictionPolicy, Properties: {Name: <p>, AllowedCountries: ["US"], AllowedOrigins: ["https://example.com"], EnableStrictOriginEnforcement: true}}.
2. cloudformation.create_stack(StackName=<s>, TemplateBody=<that JSON>, Tags=[{'Key':'sim2real','Value':<s>}]).
3. Poll cloudformation.describe_stacks(StackName=<StackId>) until terminal -> StackStatus is 'ROLLBACK_COMPLETE' instead of 'CREATE_COMPLETE'.
4. cloudformation.describe_stack_events(StackName=<StackId>) -> the StreamKey resource is CREATE_FAILED (inspect its ResourceStatusReason) while Channel, KeyPair and Policy reached CREATE_COMPLETE.
5. For the suspected cause, call ivs.create_channel(name=<n2>) directly and then ivs.list_stream_keys(channelArn=<that channel arn>): if the channel already owns a stream key, a subsequent ivs.create_stream_key(channelArn=<same arn>) is the call CloudFormation makes for the StreamKey resource.
