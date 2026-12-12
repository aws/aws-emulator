Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-channel-lifecycle-to-s3
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-channel-lifecycle-to-s3
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|CreateChannel|4xx->4xx|$.__type
Issue-Key: kinesis|CreateChannel|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 74e7c75dc101120f535799f54efb1c2599875a04

# kinesis CreateChannel never checks that ServiceExecutionRoleARN is assumable, refusing on the stream instead

> _Note: this issue was identified against the code base at commit `74e7c75dc101120f535799f54efb1c2599875a04`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
Cause 1 of 1: CreateChannel does not validate the service execution role, so a channel-creation request whose ServiceExecutionRoleARN cannot be assumed by the Kinesis service principal is refused with the wrong error class and the wrong message.

AWS: CreateChannel takes a required ServiceExecutionRoleARN (Smithy: CreateChannel.ServiceExecutionRoleARN -> RoleARN, @required, @length min 1 max 512, @pattern ^arn:aws[-a-z0-9]*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+$) alongside the required StreamConfigurationList. The modeled CreateChannel docs state that Kinesis Data Streams must be able to use that role ("you must have permission to pass the specified service execution IAM role to Amazon Kinesis Data Streams"), and ValidationException is modeled on the operation (errorKind client, httpError 400) as "The request failed validation ... The error message describes the specific reason." The recorded response shows AWS resolving the role's assumability FIRST and refusing the whole call before it resolves any stream named in StreamConfigurationList: HTTP 400, __type ValidationException, message "Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions." That message is entirely FIXED text for this error class — it interpolates no request or state values (no role ARN, channel name or stream name), so it must be reproduced verbatim.

Emulator: the emulator skips the role check entirely. It goes straight to resolving the stream named in StreamConfigurationList and answers HTTP 400 with __type ResourceNotFoundException and message "Stream <streamName> under account <accountId> not found." (recorded instance: "Stream sim2real-probe-kinesis-kinesis-stream-ea479c47 under account 000000000000 not found." — the stream name and account id are per-run values from the request and the emulator's ambient account, not part of the requirement). So both the error code and the message are wrong, and the precedence between the role check and the stream lookup is inverted/absent.

Why: a client that provisions a channel with a freshly created role (or a role whose trust policy omits the Kinesis service principal) gets ResourceNotFoundException instead of ValidationException. The two call for opposite remediations: SDK/user retry logic treats the role failure as a fixable trust-policy or eventual-consistency problem on the role and retries CreateChannel, while ResourceNotFoundException sends the client off to create or wait on a data stream that already exists and is fine. Error-code-driven branching (catch ValidationException vs ResourceNotFoundException) takes the wrong arm, and the surfaced message names an unrelated resource, so the real misconfiguration is never reported.

Fix: CreateChannel's handler/validation in the kinesis crate. Add a service-execution-role admissibility check that runs BEFORE the StreamConfigurationList stream lookup, and have it raise ValidationException (400) with AWS's fixed wording above when the referenced role does not exist or its trust policy does not allow the Kinesis service principal to sts:AssumeRole. Keep the existing ResourceNotFoundException path for a genuinely missing stream, but only after the role check passes.

Note: this is not covered by the open issues on the channel surface. 20261202T123100Z-cloudformation-kinesis-5-net-new-causes-a-tag.md and 20261103T071946Z-kinesis-4-net-new-root-causes-listchannels-misclassifies.md concern tag-only channel updates, ResourcePolicy wording and ListChannels pagination, not CreateChannel's role validation; 20261205T000944Z-kinesis-the-emulator-s-ambient-aws-account-id.md concerns the all-zeros account id appearing inside otherwise-faithful values, not this error class/precedence defect.

## Evidence
Fixture kinesis-channel-lifecycle-to-s3, step task#1, operation CreateChannel (verdict: mismatch; expected_status 400, actual_status 400).

Expected (recorded AWS):
  HTTP 400
  $.__type   = "ValidationException"
  $.message  = "Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions."

Actual (emulator):
  HTTP 400
  $.__type   = "ResourceNotFoundException"
  $.message  = "Stream sim2real-probe-kinesis-kinesis-stream-ea479c47 under account 000000000000 not found."

Replay detail: "$.__type: value_mismatch (expected 'ValidationException', got 'ResourceNotFoundException')" and "$.message: value_mismatch" as quoted above. Divergence key: service=kinesis|CreateChannel|status=400->400|keys=$.__type,$.message. The status matches; the error code and message do not. Fixed text vs values: the expected message is 100% fixed text for this class; in the emulator's message the stream name (from StreamConfigurationList in the request) and the account id (emulator state) are the only variable parts.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1); fixture kinesis-channel-lifecycle-to-s3 step task#1 fails.
3. Equivalently, by hand: call kinesis CreateChannel with a valid ChannelName, an S3DestinationConfiguration, a StreamConfigurationList naming a data stream, and a ServiceExecutionRoleARN that is syntactically valid but not assumable by the Kinesis service principal (role absent, or trust policy without kinesis.amazonaws.com / sts:AssumeRole).
4. Observe HTTP 400 with __type ResourceNotFoundException and message "Stream <name> under account <acct> not found.".
5. Expected: HTTP 400 with __type ValidationException and the fixed message "Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions." — raised before the stream is resolved.
