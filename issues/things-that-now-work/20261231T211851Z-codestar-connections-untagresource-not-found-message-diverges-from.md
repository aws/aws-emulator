Issue-Source: trace-sweep-divergence
Issue-Trace: codestar-connections-connection-lifecycle-and-tags
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codestar-connections-connection-lifecycle-and-tags
Issue-Shape-Id: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Key: codestar-connections|UntagResource|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Trace-Services: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Commit: b4d37a58b2e87d484fd9d47896deace373810e14

# codestar-connections UntagResource not-found message diverges from AWS wording

> _Note: this issue was identified against the code base at commit `b4d37a58b2e87d484fd9d47896deace373810e14`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagResource

## Description
UntagResource in codestar-connections answers a not-found condition with an emulator-authored sentence instead of AWS's message for that error class. The HTTP status and the error code are correct; only the Message member diverges. This bundle has ONE cause.

Cause 1 of 1: UntagResource called with a ResourceArn that names no existing resource (fixture codestar-connections-connection-lifecycle-and-tags, step task#10 - the connection was deleted earlier in that fixture, so the ARN is well-formed but resolves to nothing).
AWS: UntagResource takes a required ResourceArn (Smithy: UntagResource.ResourceArn required, target AmazonResourceName, @length 1..1011, pattern ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$) and a required TagKeys list (@length 0..200); its only modeled error is ResourceNotFoundException (errorKind client, httpError 404), which carries a single Message member. The model does not state the message text, so the wording is taken from the recorded response (recorded behavior only): HTTP 400, Message beginning with the fixed text 'No connection exists with the ARN'. Fixed text: 'No connection exists with the ARN'; any variable part is the ResourceArn copied from the request - the recording's zeroed account field and uuid are only that run's values and are not part of the requirement.
Emulator: HTTP 400 (status and code match) with Message 'Connection with ARN <ResourceArn> was not found' - a different sentence, built from the emulator's own template rather than AWS's.
Why: a client, CLI user or test that matches on AWS's documented not-found wording for codestar-connections tagging never matches, so error handling branches that key on the message text (retry vs. give-up, 'already untagged' tolerance) take the wrong path against the emulator while behaving correctly against AWS.
Fix: the UntagResource handler's resource-lookup / not-found path in the codestar-connections service crate - or the shared connection-lookup error formatter the tagging handlers reuse - must emit AWS's message for ResourceNotFoundException ('No connection exists with the ARN' as fixed text, with the request's ResourceArn as the only variable part). Status and error code already match and need no change.
Traces: codestar-connections-connection-lifecycle-and-tags#task#10.

Related open issues that do NOT cover this cause: '20261230T224249Z-codestar-connections-getconnection-and-deleteconnection-return-generic-not.md' covers GetConnection and DeleteConnection only (its replay key names those two operations), and '20261029T175651Z-codestar-connections-error-messages-diverge-from-aws-wording.md' covers DeleteHost, GetRepositoryLink and CreateRepositoryLink. Neither names UntagResource nor carries this fixture step, so this cause is unowned.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 144 steps, 137 passed, 7 mismatched, score 95.1%).

Cause 1 - fixture codestar-connections-connection-lifecycle-and-tags, step task#10, operation UntagResource, verdict=mismatch, expected_status 400 / actual_status 400, only $.Message diverging:
  expected: 'No connection exists with the ARN'
  actual:   'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/c1acecce-7419-42c5-b8e7-000000000000 was not found'
  Cluster key: service=codestar-connections|UntagResource|status=400->400|keys=$.Message; affected: codestar-connections-connection-lifecycle-and-tags#task#10 (affected_count 1); owned_by: none; stub_path: none.

The ARN quoted above is the value that run happened to send (the connection created and then deleted earlier in the same fixture); the requirement is the fixed text 'No connection exists with the ARN' with the request's ResourceArn as the only variable part.

Model reference used: Smithy UntagResource - input ResourceArn (required, AmazonResourceName, @length 1..1011, pattern ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$) and TagKeys (required, TagKeyList, @length 0..200); sole error ResourceNotFoundException (client, httpError 404). Model is silent on message text.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture codestar-connections-connection-lifecycle-and-tags up to step task#10: create a connection, tag it, delete it, then call UntagResource with that (now absent) connection ARN as ResourceArn and any TagKeys list.
3. Observe the HTTP 400 ResourceNotFoundException response and read $.Message.
4. Expected: the message is AWS's not-found wording, beginning with the fixed text 'No connection exists with the ARN' (with the request's ResourceArn as the only variable part). Actual: the emulator returns 'Connection with ARN <ResourceArn> was not found'.
5. The status (400) and error code (ResourceNotFoundException) already match; only the Message wording is the defect.
