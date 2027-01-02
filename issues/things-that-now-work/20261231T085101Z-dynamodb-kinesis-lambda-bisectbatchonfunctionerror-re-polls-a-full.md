Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__kinesis__lambda.xsvc-lambda-2-kinesis-esm-bisect-isolates-poison-and-processes-others-once
Issue-Key: dynamodb__kinesis__lambda.xsvc-lambda-2-kinesis-esm-bisect-isolates-poison-and-processes-others-once|run#21|AssertionError|assert steps == sorted(steps, reverse=True), (
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: ad24853d75aa395b2f2fc2ea3b0e5e4dc5cd6b64

# dynamodb__kinesis__lambda: BisectBatchOnFunctionError re-polls a full-size batch instead of retrying the split halves, so the poison-bearing batch GROWS, good records are re-processed and the retry cap is exceeded

> _Note: this issue was identified against the code base at commit `ad24853d75aa395b2f2fc2ea3b0e5e4dc5cd6b64`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
One cause (Cause 1 of 1).

AWS: Smithy — Lambda CreateEventSourceMapping.BisectBatchOnFunctionError: "(Kinesis, DynamoDB Streams, Amazon MSK, and self-managed Apache Kafka) If the function returns an error, split the batch in two and retry." With BisectBatchOnFunctionError=true the failing batch itself is split: each retry carries at most ceil(n/2) of the batch that failed, so the poison-bearing batch size is monotonically non-increasing until the throwing record is alone in a batch of one. Each half that succeeds is checkpointed, so every non-throwing record is delivered successfully EXACTLY once and the successful batches concatenate to shard order with only the throwing record missing. Retries of a given batch are bounded by MaximumRetryAttempts.

Emulator: with a 1-shard stream holding 8 records committed before the mapping existed, BatchSize=10, MaximumBatchingWindowInSeconds=0, BisectBatchOnFunctionError=true, MaximumRetryAttempts=4, the observed invocation trail was [([0,1,2,3,4,5,6,7],fail), ([0,1,2,3],fail), ([0,1],ok), ([2,3,4,5,6,7],fail), ([2,3,4],fail), ([2,3],fail), ([2],ok), ([3,4,5,6,7],fail), ([3,4,5],fail), ([3,4],fail), ([3],fail), ([3],fail), ([3],fail), ([3],fail), ([3],fail), ([4,5,6,7],ok)] — poison-bearing batch sizes over time [8,4,6,3,2,5,3,2,1,1,1,1,1]. After the good half [0,1] is checkpointed the emulator does NOT retry the sibling half [2,3]; it re-polls the shard from the new checkpoint and forms a fresh batch of up to BatchSize (6 records, then 5), so the failing batch grows from 4 to 6 and again from 2 to 5. The same record (3) is then delivered 5 times as a batch of one, exceeding MaximumRetryAttempts=4, and record 2 is delivered in several distinct batches ([2,3,4,5,6,7], [2,3,4], [2,3], [2]) before it finally succeeds.

Why: a client that enables bisection to isolate one bad record gets the opposite — the batch re-expands, so every retry re-delivers records that already failed alongside it and records that will succeed are invoked repeatedly. A non-idempotent consumer therefore double-processes an unbounded number of good records, and MaximumRetryAttempts no longer bounds the attempts on the bad one. The isolation guarantee (exactly-once success for every non-throwing record, at most ceil(n/2) per bisection step) is the whole point of the flag.

Fix: the Lambda event-source-mapping poller/dispatcher for Kinesis sources — the bisection state machine. On a function error it must split the batch that failed into two halves and keep BOTH halves as pending work units, retrying each (recursively bisecting the half that fails) rather than discarding the un-run half and re-deriving the next batch from the shard checkpoint with the configured BatchSize; and the per-unit attempt counter must be enforced against MaximumRetryAttempts before the unit is dropped.

Traces: dynamodb__kinesis__lambda.xsvc-lambda-2-kinesis-esm-bisect-isolates-poison-and-processes-others-once.

## Evidence
Check dynamodb__kinesis__lambda.xsvc-lambda-2-kinesis-esm-bisect-isolates-poison-and-processes-others-once.

Expected (AWS): poison-bearing batch sizes non-increasing, each step at most ceil(n/2) of the previous failing batch, narrowest failing batch == [POISON], every other record processed successfully exactly once, successful batches concatenating to shard order minus the poison.

Actual (emulator): AssertionError: bisection must never GROW the poison-bearing batch: sizes over time [8, 4, 6, 3, 2, 5, 3, 2, 1, 1, 1, 1, 1]; trail=[([0, 1, 2, 3, 4, 5, 6, 7], 0), ([0, 1, 2, 3], 0), ([0, 1], 1), ([2, 3, 4, 5, 6, 7], 0), ([2, 3, 4], 0), ([2, 3], 0), ([2], 1), ([3, 4, 5, 6, 7], 0), ([3, 4, 5], 0), ([3, 4], 0), ([3], 0), ([3], 0), ([3], 0), ([3], 0), ([3], 0), ([4, 5, 6, 7], 1)]

The trail also shows the poison record delivered 5 times as a batch of one against MaximumRetryAttempts=4, and record 2 delivered in 4 distinct batches before succeeding.

## Steps to Reproduce
1. CreateStream with ShardCount=1 (PROVISIONED).
2. PutRecords 8 records {"n":0..7} with one PartitionKey, all committed before any mapping exists.
3. CreateFunction with a handler that writes the batch's record list to a sink and raises RuntimeError when the batch contains n == 3.
4. CreateEventSourceMapping(FunctionName=fn, EventSourceArn=<stream arn>, StartingPosition=TRIM_HORIZON, BatchSize=10, MaximumBatchingWindowInSeconds=0, BisectBatchOnFunctionError=true, MaximumRetryAttempts=4).
5. Read the sink's ordered list of (batch, ok) entries until the poison is isolated.
Observed: the failing batch grows (4 -> 6, 2 -> 5) because each retry is re-polled from the shard checkpoint at full BatchSize; the poison is delivered more times than MaximumRetryAttempts; non-poison records appear in multiple invocations.
