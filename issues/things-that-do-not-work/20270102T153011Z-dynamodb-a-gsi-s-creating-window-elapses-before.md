Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.gsi-creating-blocks-other-index-but-accepts-self-delete
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.gsi-creating-blocks-other-index-but-accepts-self-delete|_error#13|AssertionError|raise AssertionError(f"{what}: the call was ACCEPTED; real AWS rejects it: {result!r}")
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: d7d94ebe1e41d6223638f61e8ae6a64c6bb89249

# dynamodb: a GSI's CREATING window elapses before the next request, so UpdateTable accepts a second online index build instead of refusing it LimitExceededException

> _Note: this issue was identified against the code base at commit `d7d94ebe1e41d6223638f61e8ae6a64c6bb89249`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTable

## Description
Cause 1 of 1: UpdateTable accepts a GlobalSecondaryIndexUpdates Create for a SECOND global secondary index while a first GSI on the same table is still being built, where AWS refuses it with the control plane's one-online-index-at-a-time limit. Failing check: dynamodb.gsi-creating-blocks-other-index-but-accepts-self-delete.

AWS: Smithy: UpdateTable takes TableName (@length 1..1024, required) plus GlobalSecondaryIndexUpdates (GlobalSecondaryIndexUpdateList) and returns TableDescription; its modelled errors are InternalServerError (500), InvalidEndpointException (421), LimitExceededException (400, 'Too many operations for a given subscriber'), ResourceInUseException (400) and ResourceNotFoundException (400). The operation's own doc states 'You can create or delete only one global secondary index per UpdateTable operation', and the limit spans CALLS, not just one request: while an index an earlier UpdateTable added is still CREATING/backfilling, a later UpdateTable that creates (or deletes) a DIFFERENT index is refused HTTP 400 LimitExceededException. Recorded behavior for the text: the message is the fixed sentence 'Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously per table' — entirely fixed text apart from the limit figure (1); it names neither the table nor either index, so no part of it comes from the request. The refusal must also write nothing: a following DescribeTable still lists only the first index. By contrast, an UpdateTable that DELETES the very index still being built IS accepted and reports that index IndexStatus DELETING.

Emulator: the second UpdateTable is ACCEPTED with HTTP 200. Its TableDescription reports TableStatus 'UPDATING' and carries BOTH indexes — the first one ('idx-a') already IndexStatus 'ACTIVE' and the newly requested one ('idx-b') 'CREATING' — so two index builds are outstanding on one table and the index set that the refused call should have left untouched has grown. The guard itself exists and reads correctly (src/ops/update_table.rs index_build_refusal: when any stored index reports IndexStatus::Creating and the request's lifecycle actions are not all cancellations of that build, it answers LimitExceededException with online_index_limit_message(ONLINE_INDEX_ACTIONS_AT_ONCE) — exactly the sentence above). What it never sees is a BUILDING index: the first UpdateTable's own response stamped idx-a 'CREATING' (that assertion passes), but on the immediately following request the stored index already reports ACTIVE, and the table is no longer UPDATING either (no ResourceInUseException arm fires). Hypothesis: the index's transient->ACTIVE instant (GlobalSecondaryIndex::active_at / transient_status, set from added_index_backfill -> crate::state::IndexBackfill::added(.., crate::state::STATUS_TRANSITION)) is already due by the next request, so GlobalSecondaryIndex::status(now) answers Active — even though the table held 40 items, which is the case that is supposed to get a backfill phase at all.

Why: a client that relies on DynamoDB serialising online index builds gets the opposite answer. Orchestrators (CloudFormation/CDK resource providers, migration scripts, test harnesses) are written to catch LimitExceededException and retry one index at a time, or to treat acceptance as proof the previous build finished; against the emulator the second create is accepted, so the back-off/queueing path is never exercised, the concurrency limit is unreproducible, and code that depends on a non-ACTIVE build window (poll-for-Backfilling, cancel-the-build, refuse-while-building) cannot be tested at all. Nothing the emulator serves can ever be refused by this limit, so a real-AWS failure mode stays invisible until deployment.

Fix: the state clock for an index added by UpdateTable and for the table's own update — the GSI build phases must keep a just-created index IndexStatus::Creating (and the table UPDATING) for a span that survives the next request, so the existing one-online-index pre-condition in the UpdateTable handler can fire and answer 400 LimitExceededException with the fixed sentence above, leaving the stored index set unchanged. Related, NOT covering this check: open issue 20270101T092959Z-dynamodb-a-vector-index-s-creating-window-elapses.md reports the same shape for VECTOR indexes (check dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete) and fixed issue 20261204T210834Z-dynamodb-4-net-new-causes-413-reason-phrase.md claimed this GSI cause (its cause 2) fixed and recorded its replay key as passing; the check fails again in this replay, and the emulator ACCEPTS the call rather than refusing it, so this is not a fix that left a call refused.

Traces: dynamodb.gsi-creating-blocks-other-index-but-accepts-self-delete. Code references: services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/ops/update_table.rs lines 1664-1754 (index_build_refusal, the LimitExceededException arm at 1726-1734), online_index_limit_message at 1623-1628, ONLINE_INDEX_ACTIONS_AT_ONCE at 1637, added_index_backfill at 1610-1619; services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/state.rs lines 1596-1601 and 1652-1660 (GlobalSecondaryIndex::active_at / transient_status / status(now)) and 83 (STATUS_TRANSITION).

## Evidence
Check: dynamodb.gsi-creating-blocks-other-index-but-accepts-self-delete [mismatch]

Sequence: CreateTable (PAY_PER_REQUEST, pk HASH only) -> wait ACTIVE -> 40 PutItems {pk: item-NNN, g1: 'grp'} -> Scan Select=COUNT returns 40 -> UpdateTable GlobalSecondaryIndexUpdates=[Create idx-a on g1, Projection ALL] (accepted; the response reports idx-a IndexStatus 'CREATING' — that assertion passes) -> IMMEDIATELY UpdateTable GlobalSecondaryIndexUpdates=[Create idx-b on g2, Projection ALL].

Expected (AWS): HTTP 400 LimitExceededException with Error.Message exactly 'Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously per table' (fixed text; only the limit figure 1 is a value, and nothing in it comes from the request), and a following DescribeTable whose GlobalSecondaryIndexes still list only ['idx-a'].

Actual (emulator): HTTP 200 with a TableDescription: 'TableStatus': 'UPDATING', 'GlobalSecondaryIndexes': [{'IndexName': 'idx-a', 'KeySchema': [{'AttributeName': 'g1', 'KeyType': 'HASH'}], 'Projection': {'ProjectionType': 'ALL'}, 'IndexStatus': 'ACTIVE', ...}, {'IndexName': 'idx-b', 'KeySchema': [{'AttributeName': 'g2', 'KeyType': 'HASH'}], 'Projection': {'ProjectionType': 'ALL'}, 'IndexStatus': 'CREATING', ...}]. (The table name, ARN, TableId and CreationDateTime in that body are per-run values and are not the requirement; the requirement is the 400 + error code + message and the unchanged index set.)

Replay failure:
  File "check_dynamodb_gsi_creating_blocks_other_index_but_accepts_self_delete.py", line 106, in run
    err = _error(... "UpdateTable adding idx-b while idx-a is building")
  File "check_dynamodb_gsi_creating_blocks_other_index_but_accepts_self_delete.py", line 38, in _error
    raise AssertionError(f"{what}: the call was ACCEPTED; real AWS rejects it: {result!r}")
  AssertionError: UpdateTable adding idx-b while idx-a is building: the call was ACCEPTED; real AWS rejects it: {'TableDescription': {... 'TableStatus': 'UPDATING', ... 'GlobalSecondaryIndexes': [{'IndexName': 'idx-a', ..., 'IndexStatus': 'ACTIVE', ...}, {'IndexName': 'idx-b', ..., 'IndexStatus': 'CREATING', ...}]}}

Key detail: within the same run idx-a is reported 'CREATING' by the first UpdateTable response and 'ACTIVE' by the very next UpdateTable response, with the table no longer refusing as still-updating — the build window the limit is keyed off has already expired between two back-to-back requests, which is why neither the LimitExceededException arm nor the ResourceInUseException arm of index_build_refusal fires.

## Steps to Reproduce
1. Point an AWS SDK client for region us-west-2 at the emulator.
2. CreateTable with BillingMode=PAY_PER_REQUEST, KeySchema=[{pk, HASH}], AttributeDefinitions=[{pk, S}]; wait for TableStatus ACTIVE.
3. PutItem 40 items of the form {"pk": {"S": "item-NNN"}, "g1": {"S": "grp"}}; Scan Select=COUNT returns 40.
4. UpdateTable with AttributeDefinitions=[{pk,S},{g1,S}] and GlobalSecondaryIndexUpdates=[{"Create": {"IndexName": "idx-a", "KeySchema": [{"AttributeName": "g1", "KeyType": "HASH"}], "Projection": {"ProjectionType": "ALL"}}}]. The response reports idx-a IndexStatus CREATING.
5. Immediately issue a second UpdateTable with AttributeDefinitions=[{pk,S},{g1,S},{g2,S}] and GlobalSecondaryIndexUpdates=[{"Create": {"IndexName": "idx-b", "KeySchema": [{"AttributeName": "g2", "KeyType": "HASH"}], "Projection": {"ProjectionType": "ALL"}}}]. Observe HTTP 200 with both indexes described (idx-a already ACTIVE, idx-b CREATING); AWS answers HTTP 400 LimitExceededException 'Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously per table' and leaves only idx-a.
6. DescribeTable: the emulator lists idx-a and idx-b, where AWS still lists only idx-a.
7. Then UpdateTable with GlobalSecondaryIndexUpdates=[{"Delete": {"IndexName": "idx-a"}}] — the self-delete of the index being built must still be accepted and report idx-a DELETING.
8. Equivalent replay: run behavioral check dynamodb.gsi-creating-blocks-other-index-but-accepts-self-delete.
