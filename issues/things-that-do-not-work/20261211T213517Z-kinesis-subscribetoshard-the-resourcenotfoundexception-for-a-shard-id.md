Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis.subscribe-to-shard-with-shard-id-from-another-stream-rejected
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis.subscribe-to-shard-with-shard-id-from-another-stream-rejected|run#31|AssertionError|assert error.get("Message") == want, f"expected message {want!r}, got {error.get('Message')!r}"
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 50f39976aca78df1598cba954673cd19b31f932e

# kinesis SubscribeToShard: the ResourceNotFoundException for a shard id outside the consumer's stream is worded "Could not find shard ..." instead of AWS's "Shard <id> in stream <name> under account <acct> does not exist"

> _Note: this issue was identified against the code base at commit `50f39976aca78df1598cba954673cd19b31f932e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubscribeToShard

## Description
Cause 1 of 1: SubscribeToShard's shard-not-found refusal carries emulator-authored prose instead of the message AWS words for that error class.

AWS: Smithy (services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json) binds SubscribeToShard with required ConsumerARN + ShardId and models ResourceNotFoundException (client error, HTTP 400) among its errors; the ShardId is resolved inside the stream the ConsumerARN is registered against, so a shard id that exists only in another stream is a not-found. The recorded AWS behavior for that refusal is ResourceNotFoundException whose message is the template: fixed text `Shard `, ` in stream `, ` under account `, ` does not exist` — with no trailing period — and three variable parts taken from the request and state: the ShardId sent in the request, the name of the stream the consumer is registered on, and the account id owning that stream. The model documents no message text, so the wording is recorded behavior only.

Emulator: the error Code is correct (ResourceNotFoundException), but the message is a different template: fixed text `Could not find shard `, ` in stream `, ` under account `, and a terminating `.` — i.e. the clause is re-ordered ("Could not find shard X in stream Y under account Z." rather than "Shard X in stream Y under account Z does not exist") and a period is appended. Replay detail: `expected message 'Shard shardId-000000000001 in stream sim2real-behav-kds-30aeb9fa0063 under account 000000000000 does not exist', got 'Could not find shard shardId-000000000001 in stream sim2real-behav-kds-30aeb9fa0063 under account 000000000000.'` (the shard id, stream name and account id there are that run's values filling the template, not requirements).

Why: an error message is part of the contract. Clients, SDK retry/classification wrappers, log scrapers and tests that match on AWS's not-found phrasing ("... does not exist") see a message they do not recognise, so a cross-stream shard id is reported with non-AWS text — and the trailing period alone breaks exact-match assertions. Everything else in the scenario is already correct: the refusal is raised, the consumer stays ACTIVE and the other stream's record is not consumed, so this is wording only.

Fix: the message construction for the shard-resolution not-found path of the SubscribeToShard handler (the shard-lookup error in the Kinesis service's SubscribeToShard handler / its shared shard-not-found error constructor) must emit AWS's template with no trailing period.

Traces: kinesis.subscribe-to-shard-with-shard-id-from-another-stream-rejected.

Note: no open issue covers this message; the nearest neighbours (20261126T154215Z-kinesis-a-second-subscribetoshard-for-the-same-consumer.md, 20261114T051647Z-kinesis-3-net-new-causes-a-subscribetoshard-subscription.md) concern subscription lifecycle/second-subscription faulting, not this refusal's wording.

## Evidence
Failing check kinesis.subscribe-to-shard-with-shard-id-from-another-stream-rejected (mismatch).

Expected (AWS): Code=ResourceNotFoundException, Message="Shard <ShardId> in stream <StreamName> under account <AccountId> does not exist" (no trailing period). Recorded instance: 'Shard shardId-000000000001 in stream sim2real-behav-kds-30aeb9fa0063 under account 000000000000 does not exist'.

Actual (emulator): Code=ResourceNotFoundException (correct), Message='Could not find shard shardId-000000000001 in stream sim2real-behav-kds-30aeb9fa0063 under account 000000000000.' — different fixed text and a trailing period.

Assertion: check line 374 — `assert error.get("Message") == want`.

## Steps to Reproduce
1. CreateStream A with ShardCount=1 (PROVISIONED) and CreateStream B with ShardCount=2; wait both ACTIVE and shards addressable.
2. ListShards on B and pick a shard id that does not exist in A (e.g. shardId-000000000001).
3. RegisterStreamConsumer on A's StreamARN; wait for ConsumerStatus ACTIVE.
4. Positive control: SubscribeToShard(ConsumerARN=<A's consumer>, ShardId=<A's only shard>, StartingPosition=TRIM_HORIZON) — succeeds.
5. SubscribeToShard(ConsumerARN=<A's consumer>, ShardId=<B's extra shard id>, StartingPosition=TRIM_HORIZON).
6. Observe ResourceNotFoundException whose Message is 'Could not find shard <id> in stream <A> under account <acct>.' instead of 'Shard <id> in stream <A> under account <acct> does not exist'.
