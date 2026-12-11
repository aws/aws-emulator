Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative
Issue-Key: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative|run#13|Timeout|time.sleep(5)
Issue-Key: apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative|run#14|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 4269bc9bede3a5839d34f8c98d125346b158e94c

# apigateway__cloudfront__s3: the S3 Object Created → EventBridge → Lambda → CreateInvalidation pipeline never delivers, so both negative-delivery differentials (missing target invoke permission, wrong bucket ARN in the pattern) reach no verdict

> _Note: this issue was identified against the code base at commit `4269bc9bede3a5839d34f8c98d125346b158e94c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
This issue carries 1 net-new root cause in the apigateway__cloudfront__s3 behavioral service, grounded in the 2 failing checks listed under Traces. Neither check was marked ALREADY FILED or OWNED by the replay report. Adjacent OPEN issues that look similar and do NOT own these checks per the report (named here only so a fixer can see the family): 20261101T214154Z-apigateway-cloudfront-s3-three-more-edge-eventing-root.md (describes the same pipeline for this service family), 20261029T175823Z-apigateway-cloudfront-s3-29-more-cloudfront-api-gateway.md, 20261029T180026Z-dynamodb-events-lambda-eventbridge-rules-never-invoke-their-lambda-targets-ddb.md. A similar open issue does not cover these checks.

=== Cause 1 of 1: an S3 'Object Created' event never reaches its EventBridge rule's Lambda target, so no CloudFront invalidation is ever created and the permission/pattern boundaries are indistinguishable from an always-inert pipeline ===
AWS: a bucket carrying NotificationConfiguration.EventBridgeConfiguration publishes an event with source 'aws.s3', detail-type 'Object Created', envelope resources = ["arn:aws:s3:::<bucket>"] and detail.object.key = the written key (those source/detail-type strings are fixed text; bucket and key are values from the request and state). An ENABLED rule whose EventPattern matches, with a Lambda target whose function carries a lambda:AddPermission statement for Principal events.amazonaws.com scoped to the rule ARN, invokes that function. The function's CreateInvalidation call (Smithy: CreateInvalidation, POST /2020-05-31/distribution/{DistributionId}/invalidation, success code 201, output Invalidation; modeled errors AccessDenied 403, BatchTooLarge 413, InconsistentQuantities 400, InvalidArgument 400, MissingBody 400, NoSuchDistribution 404, TooManyInvalidationsInProgress 400) then makes ListInvalidations (Smithy: GET /2020-05-31/distribution/{DistributionId}/invalidation, 200, output InvalidationList) report an entry whose InvalidationBatch.Paths.Items contains "/<key>" with Status 'InProgress' or 'Completed'. AWS also distinguishes the two broken wirings each check builds: with the events.amazonaws.com invoke grant withheld, and with the rule pattern's `resources` scoped to a different bucket ARN, no invocation and therefore no invalidation occurs; once the grant is added (AddPermission) or the pattern corrected (PutRule), the next PutObject does produce the invalidation. Recorded behavior only for the delivery timing itself; the model does not describe EventBridge delivery.
Emulator: no invalidation ever appears for any key written to the bucket. In both checks the bounded 60 s negative window is satisfied only vacuously — nothing is ever delivered — and the positive control that must make the effect appear (grant the missing lambda:InvokeFunction for Principal events.amazonaws.com on the same rule, or PutRule the pattern back to arn:aws:s3:::<the real bucket>, then PutObject a new key and poll ListInvalidations) never produces an entry; each run ends 'Error: Check timed out after 60.0s' without a single invalidation ever being listed. No refusal, no error code and no 2xx effect is observed on the delivery leg: it is inert.
Why: a client wiring CloudFront cache invalidation off S3 uploads gets no invalidation at all. Worse, because the pipeline never delivers, a deliberately misconfigured wiring (target missing the events.amazonaws.com invoke permission, or a rule pattern scoped to the wrong bucket ARN) is indistinguishable from a correct one, so the emulator silently validates infrastructure that would be broken on AWS, and the permission boundary the checks exist to prove cannot be observed.
Fix: the EventBridge rule-target delivery path for Lambda targets — including evaluation of the target function's resource-based policy and of the rule's EventPattern `resources` scoping — plus S3's EventBridge 'Object Created' notification emission, so that the invoked function's CreateInvalidation lands in the distribution's invalidation state and is returned by ListInvalidations.
Traces: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative, apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative

## Evidence
Suite: simparity-behavioral-aws-v1, service apigateway__cloudfront__s3 — 57/61 passed (93%), 4 failed; 2 of those are OWNED by 20261029T175823Z-apigateway-cloudfront-s3-29-more-cloudfront-api-gateway.md, these 2 are not marked ALREADY FILED or OWNED.

[mismatch] apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative
  Expected: with the target lacking the events.amazonaws.com invoke grant, no invalidation for "/no-permission/object.txt"; then after lam.add_permission(StatementId=AllowEventBridgeInvoke, Action=lambda:InvokeFunction, Principal=events.amazonaws.com, SourceArn=<rule arn>), a PutObject of a new key yields a CloudFront invalidation whose InvalidationBatch.Paths.Items contains "/<new key>" and whose Status is InProgress or Completed.
  Actual: no invalidation is ever listed for any key — the positive control never produces the effect; run ends 'Error: Check timed out after 60.0s'.

[mismatch] apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative
  Expected: with the rule pattern's resources scoped to arn:aws:s3:::<decoy bucket>, no invalidation for "/wrong-arn/object.txt"; then after PutRule corrects the pattern to {"source":["aws.s3"],"detail-type":["Object Created"],"resources":["arn:aws:s3:::<real bucket>"]} with State=ENABLED, a PutObject of a new key yields an invalidation whose Paths.Items contains "/<new key>".
  Actual: no invalidation is ever listed for any key; run ends 'Error: Check timed out after 60.0s'.

In both cases the negative half passes only because the pipeline never delivers anything, so the emulator cannot be distinguished from one that ignores EventBridge entirely.

## Steps to Reproduce
1. Create an S3 bucket and PutBucketNotificationConfiguration with {"EventBridgeConfiguration": {}}.
2. CreateDistribution (any origin domain string) and note its Id and ARN.
3. Create an IAM role trusted by lambda.amazonaws.com with cloudfront:CreateInvalidation on the distribution ARN; CreateFunction for a Lambda that calls CreateInvalidation with Paths.Items = ["/" + detail.object.key].
4. PutRule with EventPattern {"source":["aws.s3"],"detail-type":["Object Created"],"resources":["arn:aws:s3:::<bucket>"]}, State=ENABLED; PutTargets with the function ARN.
5. Negative A: omit lambda AddPermission for Principal events.amazonaws.com / SourceArn=<rule arn>. PutObject a key and poll ListInvalidations for ~60 s — expect none. Then AddPermission and PutObject a new key: expect ListInvalidations to return an entry whose InvalidationBatch.Paths.Items contains "/<new key>" with Status InProgress or Completed. The emulator returns none.
6. Negative B: with the invoke grant present, PutRule the pattern's resources to arn:aws:s3:::<a different bucket>. PutObject a key and poll ~60 s — expect none. Then PutRule the pattern back to the real bucket ARN and PutObject a new key: expect the invalidation to appear. The emulator returns none.
