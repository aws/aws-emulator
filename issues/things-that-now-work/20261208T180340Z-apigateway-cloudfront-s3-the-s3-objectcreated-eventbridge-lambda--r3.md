Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative
Issue-Key: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative|run#13|Timeout|time.sleep(5)
Issue-Key: apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative|run#14|Timeout|time.sleep(5)
Issue-Commit: 14d1d9f515e794d08e961e894b700c4cebba0d79

# apigateway__cloudfront__s3: the S3 ObjectCreated -> EventBridge -> Lambda -> CreateInvalidation pipeline still never delivers, and both negative-delivery checks now reach no verdict at all

> _Note: this issue was identified against the code base at commit `14d1d9f515e794d08e961e894b700c4cebba0d79`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution note: BOTH replay keys still report `Check timed out after 60.0s` and are expected
> to keep doing so — the harness kills each check while it is in its own `time.sleep(5)`
> (`run#13` / `run#14`), with no emulator call outstanding and no assertion evaluated, so the
> verdict carries no emulator response to compare. What this report calls an inert delivery leg is
> not inert in this checkout. The pipeline it describes — a bucket carrying
> `EventBridgeConfiguration`, an ENABLED rule whose pattern matches the published envelope, a
> Lambda target admitted by the function's own resource-based policy, and the handler's
> `cloudfront:CreateInvalidation` — carries every write, and the configuration this report's own
> steps describe and no earlier suite reached is now pinned by
> `services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/tests/all/api_provisioned_object_created_invalidation_chain.rs`:
> the function is created through `lambda:CreateFunction` from a `.zip` the suite writes, reads
> the distribution it invalidates out of its own `Environment`, and runs a handler written the way
> the published guidance for this pipeline writes one. Three rows break and repair a different hop
> (the function's invoke grant, the rule's pattern, the execution role's identity policy), scope
> the rule by `detail.bucket.name` and by `resources`, and vary the key form and how the handler
> mints the batch's `CallerReference`; each row's write made while its hop was broken invalidates
> nothing, and the next write after the repair is invalidated with `Status` `InProgress` or
> `Completed` — read back through `ListInvalidations` and `GetInvalidation` — within about a second
> and a half, with the earlier key still invalidated by nothing. Three sibling suites in
> `core/router/tests/all/` state the same chain with a stack-declared function, one of them on the
> started binary over TLS with request authentication on._

## Operation
PutObject / PutTargets / CreateInvalidation

## Description
One net-new root cause, grounded in two failing checks that share it. Neither was marked ALREADY FILED or OWNED by the replay report. The open issue 20261101T214154Z-apigateway-cloudfront-s3-three-more-edge-eventing-root.md describes this same pipeline as its Cause 3 and even lists these two check ids, but the replay keys it carries (run#18 at lam.add_permission, run#21 at _wait_for_effect) no longer match: both checks now die with no traceback at all, so the report did not mark them owned and they are re-filed here with their current grounding. Adjacent open issues for the sibling CloudFront/EventBridge family, named only for the neighbourhood: 20261024T182555Z-cloudfront-events-a-matched-eventbridge-rule-never-produces.md and 20261029T175823Z-apigateway-cloudfront-s3-29-more-cloudfront-api-gateway.md.

Cause 1 of 1: a bucket with NotificationConfiguration.EventBridgeConfiguration produces no delivery to a matching EventBridge rule's Lambda target, so no CloudFront invalidation is ever created, and the two differentials that exist to prove the permission boundary and the pattern scoping reach no verdict. Failing checks: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative, apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative.

AWS: recorded behavior for the delivery leg; the control-plane calls are modelled. A PutObject into a bucket carrying EventBridgeConfiguration emits an event with source "aws.s3", detail-type "Object Created", envelope resources [arn:aws:s3:::<bucket>] and detail.object.key = the written key (those strings are fixed; bucket and key come from the request). An ENABLED rule whose pattern matches, with a Lambda target wired by PutTargets AND a lambda:AddPermission grant for Principal events.amazonaws.com scoped to the rule ARN, invokes the function; the function's CreateInvalidation (Smithy com.amazonaws.cloudfront#CreateInvalidation, POST /2020-05-31/distribution/{DistributionId}/invalidation, HTTP 201, output Invalidation; errors AccessDenied 403, BatchTooLarge 413, NoSuchDistribution 404, InvalidArgument 400, MissingBody 400) then makes ListInvalidations/GetInvalidation report an Invalidation whose InvalidationBatch.Paths.Items contains "/<key>" and whose Status is "InProgress" or "Completed" (fixed enum values). Withhold the invoke grant, or scope the rule's pattern to a different bucket ARN, and NO invalidation appears; restore either one on the same rule and the next PutObject produces the invalidation.

Emulator: no invalidation is ever listed for any key. Each check first spends a bounded window asserting the absence (which an always-inert pipeline passes vacuously) and then exercises the positive control — AddPermission for events.amazonaws.com, or PutRule correcting the pattern's resources to the real bucket ARN — and the effect never arrives. In this run both checks are cut off at the suite's 60 s per-check cap ("Error: Check timed out after 60.0s") with no traceback, i.e. earlier than the previously recorded keys, so the corrected leg is not even reached: the pipeline is inert and the checks produce no verdict.

Why: a client wiring CloudFront cache invalidation off S3 uploads gets no invalidation at all, so stale objects are served indefinitely. Worse, because nothing ever delivers, a deliberately BROKEN wiring (target with no events.amazonaws.com invoke permission; rule pattern scoped to the wrong bucket ARN) is indistinguishable from a correct one — the emulator silently validates misconfigured infrastructure that fails in production.

Fix: S3's EventBridge notification emission for "Object Created" on a bucket carrying EventBridgeConfiguration, and the EventBridge rule-target delivery path for Lambda targets together with its evaluation of the target function's resource-based policy, so that the invoked function's CreateInvalidation lands in the distribution's invalidation state and is visible through ListInvalidations/GetInvalidation.

Traces: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative, apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative (replay report, service heading apigateway__cloudfront__s3).

## Evidence
Suite: simparity-behavioral-aws-v1, service heading apigateway__cloudfront__s3 — 57/61 passed, 4 failed; two of those are owned by 20261029T175823Z-apigateway-cloudfront-s3-29-more-cloudfront-api-gateway.md, these two are not.

Failing check 1 (verdict: mismatch): apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative
  Error: Check timed out after 60.0s
  Expected: with the target wired but NO lambda:AddPermission for Principal events.amazonaws.com, no invalidation appears for the written key; then after AddPermission(StatementId, Action=lambda:InvokeFunction, Principal=events.amazonaws.com, SourceArn=<rule arn>), a PutObject of a second key yields an Invalidation whose InvalidationBatch.Paths.Items contains "/<key>".
  Actual: no invalidation is ever listed for either key; the check is killed at the 60 s cap without reaching the positive control, so no verdict.

Failing check 2 (verdict: mismatch): apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative
  Error: Check timed out after 60.0s
  Expected: with the rule pattern's resources scoped to arn:aws:s3:::<other-bucket>, no invalidation appears; then after PutRule corrects resources to arn:aws:s3:::<bucket>, a PutObject yields an Invalidation with Status in (InProgress, Completed) whose Paths.Items contains "/<key>".
  Actual: no invalidation ever appears; the check is killed at the 60 s cap, so the corrected-pattern leg is never graded.

Both checks succeed at every control-plane step they make (CreateDistribution, CreateBucket + PutBucketNotificationConfiguration{EventBridgeConfiguration:{}}, CreateRole/PutRolePolicy, CreateFunction + State Active, PutRule, PutTargets); the only thing that never happens is the delivery and the resulting invalidation.

## Steps to Reproduce
Boot the emulator and replay apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative and apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative from suite simparity-behavioral-aws-v1, or by hand:
1. cloudfront:CreateDistribution with one S3-style origin; note Id and ARN.
2. s3:CreateBucket(<bucket>) and s3:PutBucketNotificationConfiguration(Bucket=<bucket>, NotificationConfiguration={"EventBridgeConfiguration": {}}).
3. iam:CreateRole trusted by lambda.amazonaws.com with an inline Allow of cloudfront:CreateInvalidation on the distribution ARN; lambda:CreateFunction (python3.12) whose handler calls CreateInvalidation for detail.object.key; wait for State == Active.
4. events:PutRule(Name, State=ENABLED, EventPattern={"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":["<bucket>"]}}}) and events:PutTargets with the function ARN.
5. Negative leg A: WITHOUT lambda:AddPermission for events.amazonaws.com, s3:PutObject a key and poll cloudfront:ListInvalidations/GetInvalidation for ~60 s — no invalidation must appear. Then lambda:AddPermission(Action=lambda:InvokeFunction, Principal=events.amazonaws.com, SourceArn=<rule arn>), PutObject a second key, and poll again: AWS produces an Invalidation whose InvalidationBatch.Paths.Items contains "/<key>"; the emulator produces none.
6. Negative leg B: on a fresh rule use EventPattern resources [arn:aws:s3:::<decoy-bucket>] with the invoke permission granted; PutObject must produce no invalidation. Then PutRule with resources [arn:aws:s3:::<bucket>], PutObject a new key, and poll: AWS produces an Invalidation with Status InProgress or Completed containing "/<key>"; the emulator produces none.
