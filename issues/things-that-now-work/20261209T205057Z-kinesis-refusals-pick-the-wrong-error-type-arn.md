Issue-Source: trace-sweep-divergence
Issue-Trace: decrease-retention-stream-arn-length-bounds
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: decrease-retention-stream-arn-length-bounds delete-resource-policy-arn-length-bounds create-channel-s3-tables-bucket-arn-length-bounds kinesis-channel-to-table-bucket-lifecycle kinesis-remove-tags-from-stream-invalid-argument-refusals subscribe-to-shard-shard-id-length-bounds
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|DecreaseStreamRetentionPeriod|4xx->4xx|$.__type
Issue-Key: kinesis|DecreaseStreamRetentionPeriod|4xx->4xx|$.message
Issue-Key: kinesis|DeleteResourcePolicy|4xx->4xx|$.__type
Issue-Key: kinesis|DeleteResourcePolicy|4xx->4xx|$.message
Issue-Key: kinesis|CreateChannel|4xx->4xx|$.__type
Issue-Key: kinesis|CreateChannel|4xx->4xx|$.message
Issue-Key: kinesis|UpdateChannel|4xx->4xx|$.__type
Issue-Key: kinesis|UpdateChannel|4xx->4xx|$.message
Issue-Key: kinesis|RemoveTagsFromStream|4xx->2xx|$
Issue-Key: kinesis|RemoveTagsFromStream|4xx->2xx|status
Issue-Key: kinesis|SubscribeToShard|4xx->4xx|$.__type
Issue-Key: kinesis|SubscribeToShard|4xx->4xx|$.message
Issue-Commit: 8afde4886ad2b87afb5dcc228255ab4c06d509a6

# kinesis: refusals pick the wrong error type — ARN-format, channel-destination, system-tag and DryRun checks

> _Note: this issue was identified against the code base at commit `8afde4886ad2b87afb5dcc228255ab4c06d509a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DecreaseStreamRetentionPeriod

## Description
SIX net-new causes, all the same fault: when a Kinesis request must be refused, the emulator selects a different modelled error (or no error at all) than AWS does, because the check that should fire is missing and a later/unrelated check answers instead. A fixer must close all six before submitting.

Cause 1 of 6 — DecreaseStreamRetentionPeriod: a syntactically invalid StreamARN is answered as a missing stream.
AWS: Smithy: DecreaseStreamRetentionPeriod.StreamARN -> StreamARN, @length min 1 max 2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:stream/\S+$; modelled errors include InvalidArgumentException and ResourceNotFoundException. The recorded response for an ARN that does not match that shape is 400 InvalidArgumentException with message "The format of the stream ARN is invalid." — that message is entirely FIXED text, it interpolates nothing from the request.
Emulator: 400 ResourceNotFoundException, message of the form "Stream <name> under account <accountId> not found." — it takes whatever follows the last '/' of the string and does a stream-name lookup instead of checking the ARN's shape first.
Why: a client that distinguishes a malformed-ARN programming error (InvalidArgumentException, not retryable, fix the caller) from an absent stream (ResourceNotFoundException, create it / stop polling) takes the wrong branch: it concludes the stream was deleted and may recreate or silently skip it.
Fix: the DecreaseStreamRetentionPeriod handler's input validation — validate the ARN against the modelled pattern/length and raise InvalidArgumentException before resolving the stream in state.
Traces: decrease-retention-stream-arn-length-bounds#task#6.

Cause 2 of 6 — DeleteResourcePolicy: the same inversion on ResourceARN.
AWS: Smithy: DeleteResourcePolicy.ResourceARN @required, @length min 1 max 2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:.*(stream|channel|queue)/\S+$; modelled errors include InvalidArgumentException, ValidationException and ResourceNotFoundException. Recorded: 400 InvalidArgumentException, message "The format of the resource ARN is invalid." — again entirely fixed text.
Emulator: 400 ResourceNotFoundException with "Stream <name> under account <accountId> not found.", derived from the trailing segment of the malformed ARN.
Why: policy-management code cannot tell "you built the ARN wrong" from "the resource is gone"; a teardown loop treats a caller bug as an already-deleted resource and reports success.
Fix: the DeleteResourcePolicy handler's input validation — ARN-shape check (covering stream, channel and queue resource types) ahead of resource lookup.
Traces: delete-resource-policy-arn-length-bounds#task#2.

Cause 3 of 6 — CreateChannel: an unmodelled required member fires instead of the missing-stream refusal.
AWS: Smithy: S3TablesConfiguration members @required are TableBucketARN, Namespace, TableName and CompressionType; PartitionSpec is NOT @required ("The partitioning specification for the destination table."). CreateChannel's modelled errors include ResourceNotFoundException and ValidationException. Recorded: 400 ResourceNotFoundException, message "Stream <streamName> under account <accountId> not found." — fixed text "Stream ", " under account ", " not found.", with the stream name taken from the request's StreamConfigurationList and the account id from the caller's identity.
Emulator: 400 ValidationException, message "PartitionSpec is required." — it rejects a destination configuration AWS accepts, and so never reaches the check on the streams the channel is asked to read.
Why: a client creating a channel over a stream that does not exist is told its destination configuration is malformed. It "fixes" a non-problem by inventing a PartitionSpec and still cannot create the channel, and never learns the stream is missing; conversely a valid channel with no partition spec can never be created at all.
Fix: CreateChannel's validation — drop the PartitionSpec requirement (it is optional in the model), and resolve every referenced stream (raising ResourceNotFoundException) before/independently of destination-configuration checks.
Traces: create-channel-s3-tables-bucket-arn-length-bounds#task#3.

Cause 4 of 6 — UpdateChannel: a destination-type mismatch is InvalidArgumentException with emulator-authored prose instead of AWS's ValidationException.
AWS: Smithy: UpdateChannel input carries S3DestinationConfiguration (S3DestinationUpdateInput) and S3TablesDestinationConfiguration (S3TablesDestinationUpdateInput, "Only DataFreshnessInSeconds can be updated"); modelled errors include both ValidationException and InvalidArgumentException. Recorded: 400 ValidationException with message "S3DestinationConfiguration is not applicable for this channel's destination type." — entirely fixed text naming the offending input member; no channel ARN, id or destination name is interpolated.
Emulator: 400 InvalidArgumentException with authored prose of the form "channel <channelArn> delivers to the S3_TABLES destination; you cannot change the destination of an existing channel".
Why: the error type is part of the contract — a client branching on ValidationException for "this member does not apply here" falls through to its generic InvalidArgumentException path, and any message assertion fails because the wording is invented rather than AWS's.
Fix: UpdateChannel's validation — classify an inapplicable destination member as ValidationException and emit AWS's fixed message text.
Traces: kinesis-channel-to-table-bucket-lifecycle#task#14.

Cause 5 of 6 — RemoveTagsFromStream: 'aws:'-prefixed tag keys are accepted instead of refused (no refusal at all).
AWS: Smithy: RemoveTagsFromStream.TagKeys @required, @length min 1 max 50; modelled errors include InvalidArgumentException. Recorded: 400 InvalidArgumentException with message "Some tag keys in the request started with 'aws:'. System tags cannot be modified." — entirely fixed text, independent of which keys were sent.
Emulator: 200 with an empty JSON body — the request is accepted and the reserved-prefix check does not exist.
Why: AWS reserves the aws: tag namespace; a caller that tries to strip system tags is supposed to be refused. Here it is told it succeeded, so any code that verifies reserved tags are protected (or that relies on the refusal to stop a destructive bulk untag) proceeds on a false success, and the subsequent tag listing contradicts the 200.
Fix: RemoveTagsFromStream's validation (and the shared tag-key validator it should share with AddTagsToStream) — refuse any key beginning "aws:" with InvalidArgumentException before touching tag state.
Related but not covering: open issue 20261204T054031Z-kinesis-2-net-new-causes-the-over-50.md covers AddTagsToStream's over-50-tags refusal; it does not cover the missing reserved-prefix refusal on RemoveTagsFromStream.
Traces: kinesis-remove-tags-from-stream-invalid-argument-refusals#task#5.

Cause 6 of 6 — SubscribeToShard: the DryRun flag is ignored, so a dry run is answered as a missing shard.
AWS: Smithy: SubscribeToShard.DryRun -> BooleanObject, and DryRunOperationException is a modelled client error (400) documented "The request was rejected because the DryRun parameter was specified." Recorded: 400 DryRunOperationException with message "DryRunOperation validation succeeded while calling SubscribeToShard operation.: Request would have succeeded, but DryRun flag is set." — fixed text with the operation name as its only variable part.
Emulator: 400 ResourceNotFoundException with "Shard <shardId> in stream <streamName> under account <accountId> does not exist": DryRun is not honoured at all, and the handler additionally fails to resolve the shard the request names. Hypothesis: the handler resolves ShardId only in its fully-qualified "shardId-0000000000NN" form, so the short form in the recording resolves to nothing; whatever the resolution rule, a request with DryRun set must terminate in DryRunOperationException once validation succeeds rather than continuing into stream/shard lookup failure.
Why: a client probing permissions/arguments with DryRun gets a hard "shard does not exist" instead of the documented dry-run success, so pre-flight checks report the stream as broken and real subscriptions are never attempted.
Fix: the SubscribeToShard handler — evaluate DryRun after input validation and raise DryRunOperationException with AWS's message, and align shard-id resolution with the ids the service accepts.
Traces: subscribe-to-shard-shard-id-length-bounds#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (466/478 steps passed; these six clusters mismatched):

1) decrease-retention-stream-arn-length-bounds#task#6 — DecreaseStreamRetentionPeriod, expected 400 / $.__type 'InvalidArgumentException' + $.message 'The format of the stream ARN is invalid.'; actual 400 / 'ResourceNotFoundException' + 'Stream sim2real-probe-kinesis-ca7e255cxxxx... under account 000000000000 does not exist' (the stream name and account id are per-run values; the fixed text is what diverges).

2) delete-resource-policy-arn-length-bounds#task#2 — DeleteResourcePolicy, expected 400 / 'InvalidArgumentException' + 'The format of the resource ARN is invalid.'; actual 400 / 'ResourceNotFoundException' + 'Stream sim2real-probe-kinesis-rparn-...zzzz... under account 000000000000 does not exist'.

3) create-channel-s3-tables-bucket-arn-length-bounds#task#3 — CreateChannel, expected 400 / 'ResourceNotFoundException' + 'Stream <name> under account <accountId> not found.'; actual 400 / 'ValidationException' + 'PartitionSpec is required.'

4) kinesis-channel-to-table-bucket-lifecycle#task#14 — UpdateChannel, expected 400 / 'ValidationException' + "S3DestinationConfiguration is not applicable for this channel's destination type."; actual 400 / 'InvalidArgumentException' + 'channel <channelArn> delivers to the S3_TABLES destination; you cannot change the destination of an existing channel'.

5) kinesis-remove-tags-from-stream-invalid-argument-refusals#task#5 — RemoveTagsFromStream, expected 400 with {'__type': 'InvalidArgumentException', 'message': "Some tag keys in the request started with 'aws:'. System tags cannot be modified."}; actual 200 with an empty body {}.

6) subscribe-to-shard-shard-id-length-bounds#task#8 — SubscribeToShard with DryRun, expected 400 / 'DryRunOperationException' + 'DryRunOperation validation succeeded while calling SubscribeToShard operation.: Request would have succeeded, but DryRun flag is set.'; actual 400 / 'ResourceNotFoundException' + 'Shard 0 in stream <name> under account <accountId> does not exist'.

Model evidence: Smithy kinesis-2013-12-02 — DecreaseStreamRetentionPeriod.StreamARN/@pattern ^arn:aws.*:kinesis:.*:\d{12}:stream/\S+$; DeleteResourcePolicy.ResourceARN/@pattern ^arn:aws.*:kinesis:.*:\d{12}:.*(stream|channel|queue)/\S+$; S3TablesConfiguration.PartitionSpec NOT @required; UpdateChannel errors include ValidationException; RemoveTagsFromStream errors include InvalidArgumentException; SubscribeToShard has member DryRun and error DryRunOperationException.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1, or exercise the steps directly against the kinesis front door:
   a. DecreaseStreamRetentionPeriod with a StreamARN that violates the modelled ARN pattern/length -> expect 400 InvalidArgumentException 'The format of the stream ARN is invalid.' (fixture decrease-retention-stream-arn-length-bounds, step task#6).
   b. DeleteResourcePolicy with a malformed ResourceARN -> expect 400 InvalidArgumentException 'The format of the resource ARN is invalid.' (fixture delete-resource-policy-arn-length-bounds, step task#2).
   c. CreateChannel with an S3TablesDestinationConfiguration that omits PartitionSpec and a StreamConfigurationList naming a stream that does not exist -> expect 400 ResourceNotFoundException naming the missing stream (fixture create-channel-s3-tables-bucket-arn-length-bounds, step task#3).
   d. UpdateChannel passing S3DestinationConfiguration on a channel created with an S3_TABLES destination -> expect 400 ValidationException "S3DestinationConfiguration is not applicable for this channel's destination type." (fixture kinesis-channel-to-table-bucket-lifecycle, step task#14).
   e. RemoveTagsFromStream with a TagKeys entry beginning 'aws:' -> expect 400 InvalidArgumentException "Some tag keys in the request started with 'aws:'. System tags cannot be modified." (fixture kinesis-remove-tags-from-stream-invalid-argument-refusals, step task#5).
   f. SubscribeToShard with DryRun set on an existing consumer/shard -> expect 400 DryRunOperationException with the dry-run message (fixture subscribe-to-shard-shard-id-length-bounds, step task#8).
3. Compare __type and message of each response with the expectations above.
