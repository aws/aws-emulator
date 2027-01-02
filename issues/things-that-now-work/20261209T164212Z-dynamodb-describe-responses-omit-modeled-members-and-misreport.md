Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-bulk-put-items-cancel-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-bulk-put-items-cancel-lifecycle dynamodb-bulk-put-items-loads-staged-items-and-describes-completion dynamodb-replica-autoscaling-describe-on-global-table
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|StartBulkPutItems|2xx->2xx|$.BulkOperationDescription.InputS3Configuration.InputCompressionType
Issue-Key: dynamodb|StartBulkPutItems|2xx->2xx|$.BulkOperationDescription.InputS3Configuration.S3BucketOwner
Issue-Key: dynamodb|StartBulkPutItems|2xx->2xx|$.BulkOperationDescription.OutputS3Configuration.S3BucketOwner
Issue-Key: dynamodb|StartBulkPutItems|2xx->2xx|$.BulkOperationDescription.PerformanceTier
Issue-Key: dynamodb|DescribeBulkOperation|2xx->2xx|$.BulkOperationDescription.BulkOperationUsage[*].BulkPutBytes
Issue-Key: dynamodb|DescribeBulkOperation|2xx->2xx|$.BulkOperationDescription.BulkOperationUsage[*].Table.BulkPutBytes
Issue-Key: dynamodb|DescribeBulkOperation|2xx->2xx|$.BulkOperationDescription.InputS3Configuration.InputCompressionType
Issue-Key: dynamodb|DescribeBulkOperation|2xx->2xx|$.BulkOperationDescription.InputS3Configuration.S3BucketOwner
Issue-Key: dynamodb|DescribeBulkOperation|2xx->2xx|$.BulkOperationDescription.OutputS3Configuration.S3BucketOwner
Issue-Key: dynamodb|DescribeBulkOperation|2xx->2xx|$.BulkOperationDescription.PerformanceTier
Issue-Key: dynamodb|DescribeTableReplicaAutoScaling|2xx->2xx|$.TableAutoScalingDescription.Replicas[RegionName="us-east-1"].GlobalSecondaryIndexes
Issue-Key: dynamodb|DescribeTableReplicaAutoScaling|2xx->2xx|$.TableAutoScalingDescription.Replicas[RegionName="us-east-1"].ReplicaProvisionedReadCapacityAutoScalingSettings
Issue-Key: dynamodb|DescribeTableReplicaAutoScaling|2xx->2xx|$.TableAutoScalingDescription.Replicas[RegionName="us-east-1"].ReplicaProvisionedWriteCapacityAutoScalingSettings
Issue-Key: dynamodb|DescribeTableReplicaAutoScaling|2xx->2xx|$.TableAutoScalingDescription.Replicas[RegionName="us-west-2"].GlobalSecondaryIndexes
Issue-Key: dynamodb|DescribeTableReplicaAutoScaling|2xx->2xx|$.TableAutoScalingDescription.Replicas[RegionName="us-west-2"].ReplicaProvisionedReadCapacityAutoScalingSettings
Issue-Key: dynamodb|DescribeTableReplicaAutoScaling|2xx->2xx|$.TableAutoScalingDescription.Replicas[RegionName="us-west-2"].ReplicaProvisionedWriteCapacityAutoScalingSettings
Issue-Commit: 2cd63db59895ffdbeaef7bb02e30f084dd3ca4df

# DynamoDB describe responses omit modeled members and misreport bulk usage bytes

> _Note: this issue was identified against the code base at commit `2cd63db59895ffdbeaef7bb02e30f084dd3ca4df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBulkOperation

## Description
This issue bundles 5 distinct causes that share one fault: dynamodb description structures are serialized only from what the request explicitly supplied, so members AWS always materializes (service-applied defaults and always-present nested settings) are absent from the response, and one usage counter is computed from the wrong quantity. All 5 causes must be closed before submitting.

Cause 1 of 5: StartBulkPutItems' BulkOperationDescription omits defaulted members.
AWS: Smithy: StartBulkPutItems output BulkOperationDescription @required. BulkOperationDescription.PerformanceTier doc: 'Valid values are STANDARD and ACCELERATED. If the start request omitted this value, DynamoDB uses STANDARD.' InputS3Configuration.InputCompressionType doc: 'Valid values are GZIP, ZSTD, and NONE. If you don't specify a value, DynamoDB uses NONE.' InputS3Configuration.S3BucketOwner / OutputS3Configuration.S3BucketOwner doc: 'If you omit this value, DynamoDB uses the Amazon Web Services account ID of the requester.' So AWS echoes the RESOLVED configuration: PerformanceTier, InputCompressionType and both S3BucketOwner members are present in the 200 response even when the request omitted them, S3BucketOwner being the calling account id.
Emulator: HTTP 200 but $.BulkOperationDescription.PerformanceTier, $.BulkOperationDescription.InputS3Configuration.InputCompressionType, $.BulkOperationDescription.InputS3Configuration.S3BucketOwner and $.BulkOperationDescription.OutputS3Configuration.S3BucketOwner are all absent.
Why: a client that reads back the resolved tier/compression/bucket-owner from the start response (to log it, to re-issue an equivalent request, or to assert on it) gets nulls and cannot tell which defaults the service applied.
Fix: StartBulkPutItems' serializer/state — persist and emit the resolved defaults, not only the supplied members.
Traces: dynamodb-bulk-put-items-cancel-lifecycle#task#5.

Cause 2 of 5: DescribeBulkOperation's BulkOperationDescription omits the same defaulted members.
AWS: as cause 1 — DescribeBulkOperation returns the same BulkOperationDescription shape, so PerformanceTier, InputS3Configuration.InputCompressionType and both S3BucketOwner members are present.
Emulator: those four paths are missing from the describe response.
Why: the gap persists for the whole lifetime of the operation, so polling DescribeBulkOperation never reveals the resolved configuration.
Fix: DescribeBulkOperation's serializer (shared BulkOperationDescription projection).
Traces: dynamodb-bulk-put-items-cancel-lifecycle#task#6.

Cause 3 of 5: StartBulkPutItems omits S3BucketOwner even when the rest of the configuration round-trips.
AWS: InputS3Configuration.S3BucketOwner and OutputS3Configuration.S3BucketOwner (pattern ^[0-9]{12}$) default to the requester's account id and are returned.
Emulator: both are absent from the 200 start response on a request that supplies InputFormat/compression explicitly, showing the omission is specifically the bucket-owner defaulting rather than a general echo failure.
Why: a cross-account caller cannot confirm which account the service attributed the input/output buckets to.
Fix: the bulk-operation state record — resolve S3BucketOwner at start time from the request's account and include it in every projection.
Traces: dynamodb-bulk-put-items-loads-staged-items-and-describes-completion#task#5.

Cause 4 of 5: BulkOperationUsage BulkPutBytes reports the item payload size instead of DynamoDB's metered bulk-put bytes.
AWS: Smithy: BulkOperationDescription.BulkOperationUsage targets BulkOperationUsageMultiple ('Usage information for the table and its indexes'). Recorded behavior: for a completed bulk put the per-table and per-operation BulkPutBytes are the METERED write size (rounded up to DynamoDB's write-unit granularity), which is far larger than the raw serialized item bytes — the recordings show 30720 and 2048 where the raw sizes are 479 and 53.
Emulator: reports the raw serialized byte count (479, 53) at both $.BulkOperationDescription.BulkOperationUsage[0].BulkPutBytes and $.BulkOperationDescription.BulkOperationUsage[0].Table.BulkPutBytes.
Why: a caller sizing cost or capacity from BulkPutBytes under-reports consumption by one to two orders of magnitude. (The specific recorded numbers are examples; the requirement is the rounding-up metering rule, not the literal values.)
Fix: the bulk-operation usage accounting in the bulk-put state machine.
Traces: dynamodb-bulk-put-items-cancel-lifecycle#task#6, dynamodb-bulk-put-items-loads-staged-items-and-describes-completion#task#6.

Cause 5 of 5: DescribeTableReplicaAutoScaling omits every replica's auto-scaling settings sub-structures.
AWS: Smithy: DescribeTableReplicaAutoScaling output TableAutoScalingDescription; ReplicaAutoScalingDescription members GlobalSecondaryIndexes (list), ReplicaProvisionedReadCapacityAutoScalingSettings and ReplicaProvisionedWriteCapacityAutoScalingSettings (AutoScalingSettingsDescription). Recorded behavior: for a replica with no auto scaling configured AWS still emits GlobalSecondaryIndexes as an empty list and both ReplicaProvisioned*CapacityAutoScalingSettings as {AutoScalingDisabled: true, ScalingPolicies: []} for every replica region.
Emulator: HTTP 200 but those three members are absent on each replica entry.
Why: a client reading AutoScalingDisabled to decide whether to register a scalable target sees null instead of an explicit 'disabled with no policies' answer, and index-level iteration over GlobalSecondaryIndexes NPEs instead of looping zero times.
Fix: DescribeTableReplicaAutoScaling's serializer — materialize the disabled-by-default auto-scaling settings per replica.
Traces: dynamodb-replica-autoscaling-describe-on-global-table#task#6 and #task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 — all five clusters have empty owned_by and empty stub_path; every step returned the expected HTTP 200, so these are body-shape divergences only.
Cause 1 — dynamodb-bulk-put-items-cancel-lifecycle#task#5 (StartBulkPutItems, 200->200): $.BulkOperationDescription.InputS3Configuration.InputCompressionType missing (expected 'NONE'); $.BulkOperationDescription.InputS3Configuration.S3BucketOwner missing (expected the caller's 12-digit account id); $.BulkOperationDescription.OutputS3Configuration.S3BucketOwner missing; $.BulkOperationDescription.PerformanceTier missing (expected 'STANDARD').
Cause 2 — dynamodb-bulk-put-items-cancel-lifecycle#task#6 (DescribeBulkOperation, 200->200): same four members missing.
Cause 3 — dynamodb-bulk-put-items-loads-staged-items-and-describes-completion#task#5 (StartBulkPutItems, 200->200): both InputS3Configuration.S3BucketOwner and OutputS3Configuration.S3BucketOwner missing.
Cause 4 — dynamodb-bulk-put-items-cancel-lifecycle#task#6: $.BulkOperationDescription.BulkOperationUsage[0].BulkPutBytes and [0].Table.BulkPutBytes expected 30720, got 479; dynamodb-bulk-put-items-loads-staged-items-and-describes-completion#task#6: expected 2048, got 53.
Cause 5 — dynamodb-replica-autoscaling-describe-on-global-table#task#6 (DescribeTableReplicaAutoScaling, 200->200): for Replicas[RegionName="us-east-1"] and Replicas[RegionName="us-west-2"], GlobalSecondaryIndexes missing (expected []), ReplicaProvisionedReadCapacityAutoScalingSettings and ReplicaProvisionedWriteCapacityAutoScalingSettings missing (expected {'AutoScalingDisabled': True, 'ScalingPolicies': []}).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture dynamodb-bulk-put-items-cancel-lifecycle, step task#5 — StartBulkPutItems without PerformanceTier, InputCompressionType or S3BucketOwner; inspect BulkOperationDescription in the 200 response.
3. Cause 2: replay the same fixture, step task#6 — DescribeBulkOperation on the returned ARN.
4. Cause 3: replay dynamodb-bulk-put-items-loads-staged-items-and-describes-completion, step task#5.
5. Cause 4: replay dynamodb-bulk-put-items-cancel-lifecycle step task#6 and dynamodb-bulk-put-items-loads-staged-items-and-describes-completion step task#6 and compare BulkOperationUsage[0].BulkPutBytes / [0].Table.BulkPutBytes against the fixture.
6. Cause 5: replay dynamodb-replica-autoscaling-describe-on-global-table, step task#6 — DescribeTableReplicaAutoScaling on a global table with two replicas.
