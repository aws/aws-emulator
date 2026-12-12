Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__lambda.kinesis-esm-and-a-direct-shard-reader-both-see-every-record
Issue-Key: kinesis__lambda|GetShardIterator|ProvisionedThroughputExceededException
Issue-Commit: 3380d8ce27dcc13133db8100e45726018285743b

# kinesis__lambda: GetShardIterator on a 1-shard PROVISIONED stream is refused ProvisionedThroughputExceededException while an event source mapping polls the same shard

> _Note: this issue was identified against the code base at commit `3380d8ce27dcc13133db8100e45726018285743b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetShardIterator

## Description
REOPENS 20261025T151735Z-events-kinesis-target-checks-cannot-be-graded-kinesis.md: its fix left the call refused. That issue reported kinesis GetShardIterator answering 501 NotImplemented and is marked fixed; GetShardIterator now answers, but a direct shard read of a freshly created single-shard PROVISIONED stream is still refused — now with a throughput refusal instead of the scaffold status.

Cause 1 of 1: GetShardIterator refuses a handful of calls from one direct reader as a per-shard rate violation, apparently charging an event source mapping's own polling of the same shard to the caller's per-shard GetShardIterator allowance.

AWS: Smithy (kinesis, GetShardIterator) models ProvisionedThroughputExceededException as a client error at HTTP 400, documented as "The request rate for the stream is too high, or the requested data is too large for the available throughput. Reduce the frequency or size of your requests." AWS applies that refusal to GetShardIterator only above 5 transactions per second per shard; a Lambda event source mapping consuming the same shard polls through its own service-side reader and does not consume the caller's GetShardIterator allowance. A reader that calls GetShardIterator once per shard (with botocore's default 3 retries available) on a just-created single-shard stream is far inside the limit and gets a ShardIterator (max length 512) back.

Emulator: every attempt, including all retries, is refused:
  ProvisionedThroughputExceededException (HTTP 400) — "Rate exceeded for shard <shardId> in stream <streamName> under account <accountId>."
The fixed text is "Rate exceeded for shard ", " in stream ", " under account " and the trailing period; the shard id, stream name and account id are values taken from the request and the emulator's state (the recorded run showed shardId-000000000000, a sim2real-xsvc-shr-src-* stream and account 000000000000 — those literals are per-run fill, not part of the requirement). Botocore reported "reached max retries: 3", i.e. four consecutive refusals.

Why: a client that reads a shard directly while a Lambda event source mapping consumes the same stream — the ordinary shared-throughput consumer pattern — cannot get a shard iterator at all, so it can never call GetRecords. The refusal is also indistinguishable from real throttling, so client retry/backoff logic never succeeds.

Fix: the kinesis GetShardIterator handler's per-shard rate accounting — the allowance must be per caller per shard at AWS's 5 TPS, and an event source mapping's internal polling of the shard must not be charged to it.

Traces: kinesis__lambda.kinesis-esm-and-a-direct-shard-reader-both-see-every-record.

## Evidence
Expected (AWS): GetShardIterator(StreamName=<1-shard PROVISIONED stream>, ShardId=shardId-000000000000, ShardIteratorType=TRIM_HORIZON) returns 200 with a ShardIterator, even while a Lambda event source mapping is polling the same shard.

Actual (emulator): 400 ProvisionedThroughputExceededException on the first call and on all three botocore retries:
  botocore.errorfactory.ProvisionedThroughputExceededException: An error occurred (ProvisionedThroughputExceededException) when calling the GetShardIterator operation (reached max retries: 3): Rate exceeded for shard shardId-000000000000 in stream sim2real-xsvc-shr-src-ece36927e6bb under account 000000000000.
(the shard id, stream name and account id are per-run values filling the message template)

## Steps to Reproduce
1. CreateStream with ShardCount=1 and StreamModeDetails={StreamMode: PROVISIONED}; wait for ACTIVE (stream_exists waiter).
2. Create a second relay stream, an execution role granting kinesis Describe*/GetRecords/GetShardIterator/ListShards on the source and PutRecord on the relay, and a python3.13 relay function.
3. CreateEventSourceMapping from the source stream to that function.
4. From the check's own client, call GetShardIterator(ShardId=shardId-000000000000) on the source stream once.
5. Observe 400 ProvisionedThroughputExceededException instead of a ShardIterator, on the first attempt and on every retry.
6. Re-replay: kinesis__lambda.kinesis-esm-and-a-direct-shard-reader-both-see-every-record
