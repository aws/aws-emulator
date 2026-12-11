Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.batch-write-over-25-rejected dynamodb.batch-request-items-key-not-a-table-name-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.batch-write-over-25-rejected|run#15|AssertionError|assert message == expected, f'expected message {expected!r}, got {message!r}'
Issue-Key: dynamodb.batch-request-items-key-not-a-table-name-rejected|run#14|AssertionError|assert message == (
Issue-Commit: 746853752c1913ae482fe7380eb7c618dd6e5c20

# dynamodb: 2 net-new causes — BatchWriteItem's over-25 RequestItems refusal drops the echoed value and uses the single-member clause at a synthetic path, and its map-key refusal echoes RequestItems as JSON instead of AWS's WriteRequest rendering

> _Note: this issue was identified against the code base at commit `746853752c1913ae482fe7380eb7c618dd6e5c20`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchWriteItem

## Description
TWO net-new root causes in the `dynamodb` service group, both in the ValidationException message BatchWriteItem's input validation builds for a malformed `RequestItems` map. Both grounding checks are reported by the suite as neither owned by an open issue nor blocked by an unimplemented scaffold stub. Both causes must be closed before this issue is submitted.

=== Cause 1 of 2: the over-25-write-requests refusal message omits the echoed value, names a synthetic member path and uses the single-member @length clause instead of AWS's map-value aggregate ===
Failing check: dynamodb.batch-write-over-25-rejected (1 check).

AWS: Smithy (dynamodb, awsJson1_0) models BatchWriteItem.RequestItems as com.amazonaws.dynamodb#BatchWriteItemRequestMap — a map with @length min 1 max 25 whose KEY targets TableArn and whose VALUE targets WriteRequests, a list that itself carries @length min 1 max 25. A single table entry holding 26 write requests therefore violates the @length on the map's VALUE shape, not on the map, and AWS reports it as the map-value aggregate. The refusal is HTTP 400, error code ValidationException. The message text is recorded behavior only; AWS answers:
  1 validation error detected: Value '<echoed requestItems map>' at 'requestItems' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 25, Member must have length greater than or equal to 1]
Fixed text (the requirement): "1 validation error detected: Value '", "' at 'requestItems' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 25, Member must have length greater than or equal to 1]". The member path 'requestItems' is fixed, lower-cased, with NO table name and NO '.member' element appended. The single variable slot holds the whole submitted RequestItems map rendered as in Cause 2 below (AWS's Java-object form, '{<table>=[WriteRequest(...), ...]}'); the table name and the item values in it come from the request, so no literal from any one run is part of the requirement.

Emulator: the status (400) and the error code (ValidationException) are right, the message is not. It answers
  1 validation error detected: Value at 'RequestItems.<table-name>.member' failed to satisfy constraint: Member must have length less than or equal to 25
which diverges in three ways at once: (a) the echoed rejected value is dropped — the sentence jumps from "detected: " straight to "Value at", so AWS's "Value '<map>' at" slot is absent; (b) the member path is 'RequestItems.<table-name>.member' — capital-R, with the request's own table name and a '.member' element interpolated — where AWS emits the bare lower-cased 'requestItems'; (c) the constraint clause is the single-member sentence "Member must have length less than or equal to 25" instead of the aggregate "Map value must satisfy constraint: [Member must have length less than or equal to 25, Member must have length greater than or equal to 1]", so the lower bound is never named.

Why: this refusal is the only signal a client gets that its batch broke the 25-request cap. A client that branches on, logs or asserts the constraint clause never sees the cap in AWS's words and never sees the lower bound; one that keys an error map on the reported member path is handed a path AWS never emits and that embeds a per-request table name, so the mapping mis-keys; one that reads the echoed value back to retry with a trimmed batch has nothing to read. Because the emulator's text carries no "' at 'requestItems'" landmark at all, a client splitting the message on AWS's landmarks recovers empty strings.

Fix: the BatchWriteItem input-validation message builder (the shared Coral-style @length-constraint message builder it calls). When the violated @length sits on a map's VALUE shape it must emit the aggregate 'Map value must satisfy constraint: [<max clause>, <min clause>]' form at the map member's own modelled, lower-cased path 'requestItems', and must include the "Value '<echoed input>' at" prefix for this class, instead of descending into a synthetic 'RequestItems.<key>.member' path and reporting only the bound that was breached.

=== Cause 2 of 2: the RequestItems map-KEY refusal echoes a BatchWriteItem map as JSON instead of AWS's WriteRequest/PutRequest/AttributeValue rendering ===
Failing check: dynamodb.batch-request-items-key-not-a-table-name-rejected (1 check).

AWS: the same operation, refused for a RequestItems map key that is not a legal table name (here a 2-character key, below the length-3 floor; note the model's TableArn key constraints are @length 1..1024, so the enforced table-name rule and its sentence are recorded behavior only). HTTP 400, ValidationException, message:
  1 validation error detected: Value '<echoed requestItems map>' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]
Everything except the echoed value is fixed text. The echoed value is the submitted RequestItems map, and for BatchWriteItem AWS renders it in its Java-object form, not as JSON: '{<table>=[WriteRequest(putRequest=PutRequest(item={<attr>=AttributeValue(s=<v>, n=null, b=null, iNT=null, dECIMAL=null, dOUBLE=null, sS=null, nS=null, bS=null, iNTSET=null, dECIMALSET=null, dOUBLESET=null, m=null, l=null, nULL=null, bOOL=null)}, workloadProfileName=null), deleteRequest=null), ...]}' — i.e. '{' then the map key, '=[' then one WriteRequest(...) per request of the entry, in request order, with the un-set members spelled '=null'. The table key, the attribute names and the attribute values in that slot all come from the request; the surrounding structure is the requirement.

Emulator: the status (400), the error code, the path 'requestItems' and the whole map-keys constraint clause are correct, but the echoed value is rendered as JSON — "Value '{\"ab\":[{\"PutRequest\":{\"Item\":{}}}]}' at 'requestItems' ..." — where AWS has "Value '{ab=[WriteRequest(putRequest=PutRequest(item={}, workloadProfileName=null), deleteRequest=null)]}' at 'requestItems' ...". The BatchGetItem leg of the same check PASSES (its KeysAndAttributes value IS echoed in the JSON form AWS uses there), so the defect is specific to how a WriteRequests map value is rendered into the echo slot. The emulator already produces the Java-object rendering for other shapes — its TransactGetItems/TransactWriteItems refusals in the same replay echo 'TransactGetItem(get=Get(key={pk=AttributeValue(s=k0, n=null, ...)}, tableName=<t>, ...))' — so the renderer exists and is simply not used for WriteRequest values.

Why: the echoed value is the only place the rejected input is reported, and a client (or a CLI user, or a log scraper keyed on the `Value '...' at '...'` shape) that reads it back to find which entry it mis-keyed is handed a rendering AWS never emits; any assertion or parse of that slot that works against AWS fails against the emulator, and the two protocols' renderings disagree for the same request.

Fix: the value-rendering branch of the same BatchWriteItem input-validation message builder — render a WriteRequests map value through the Java-object renderer already used for the Transact* item lists, rather than re-serialising the request's JSON body.

Traces: the two check ids above, both listed in trace_ids.

Related, and NOT covering these causes: 20261207T103159Z-appsync-dynamodb-the-batchwriteitem-over-25-requestitems-refusal.md is OPEN and describes the same over-25 message defect, but it is filed under the appsync__dynamodb service group and carries only the three AppSync check ids as its replay keys; the suite reports the direct-SDK check dynamodb.batch-write-over-25-rejected as unowned, and that check additionally pins the echoed-value rendering of Cause 2, which that issue does not. 20261105T142606Z-dynamodb-input-validation-requestitems-key-message-omits-the.md is FIXED: its Cause 1 restored the echoed value for the BatchGetItem map-key refusal (that leg now passes) and did not address the BatchWriteItem rendering filed here as Cause 2 — the call is refused by AWS as well as by the emulator, so this is not a reopening of it. 20261130T233222Z-dynamodb-5-net-new-causes-batchwriteitem-s-empty.md is FIXED and addressed the EMPTY-RequestItems refusal (the map's min bound), a different template slot.

## Evidence
From one replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 2408/2506 passed (96.1%), 90 mismatched, 8 errored, 0 skipped, bootstrap_signal false. The `dynamodb` group answers 1560/1609 of its checks, so this is a fidelity defect and not a service that is down; of its 49 failures, 47 are reported owned by open issues and the two below are the net-new ones.

Cause 1 — [mismatch] dynamodb.batch-write-over-25-rejected
  check_dynamodb_batch_write_over_25_rejected.py:47
    assert message == expected, f'expected message {expected!r}, got {message!r}'
  The check creates a PAY_PER_REQUEST table, confirms a 25-request BatchWriteItem is fully accepted (that leg PASSES, UnprocessedItems empty, items readable), then sends 26 PutRequests for one table.
  Expected (AWS), as the check builds it: code ValidationException, message
    "1 validation error detected: Value '{<table>=[WriteRequest(putRequest=PutRequest(item={pk=AttributeValue(s=<key-0>, n=null, b=null, iNT=null, dECIMAL=null, dOUBLE=null, sS=null, nS=null, bS=null, iNTSET=null, dECIMALSET=null, dOUBLESET=null, m=null, l=null, nULL=null, bOOL=null)}, workloadProfileName=null), deleteRequest=null), ... one WriteRequest(...) per request, in order ...]}' at 'requestItems' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 25, Member must have length greater than or equal to 1]"
  Actual (emulator): the error code ValidationException is correct (the check's code assertion passes and the message assertion is the one that fires). The replay report truncated this assertion's rendered `got` value at its character budget, so the emulator's sentence is quoted here from three checks in the SAME replay that drive the SAME handler with a 26-request BatchWriteItem through AppSync:
    appsync__dynamodb.appsync-js-batch-delete-over-25-keys-rejected -> "1 validation error detected: Value at 'RequestItems.<table>.member' failed to satisfy constraint: Member must have length less than or equal to 25 (Service: DynamoDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: 1)"
    appsync__dynamodb.appsync-js-batch-put-over-25-items-rejected-and-writes-nothing -> "1 validation error detected: Value at 'RequestItems.<table>..."
    appsync__dynamodb.vtl-batch-delete-item-of-26-keys-rejected-and-table-unchanged -> the same sentence.
  So: no echoed value, member path 'RequestItems.<table-name>.member', single-member clause, lower bound never stated. The table names, request ids and SDK attempt counts are per-run values and are not part of the requirement; the fixed text, the member path and the constraint clause are.

Cause 2 — [mismatch] dynamodb.batch-request-items-key-not-a-table-name-rejected
  check_dynamodb_batch_request_items_key_not_a_table_name_rejected.py:68
    assert message == (...), f'unexpected message {message!r}'
  The check first sends BatchGetItem(RequestItems={'ab': {'Keys': [{'pk': {'S': 'a'}}]}}) — that leg PASSES, message exactly "1 validation error detected: Value '{\"ab\":{\"Keys\":[{\"pk\":{\"S\":\"a\"}}]}}' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]". It then sends BatchWriteItem(RequestItems={'ab': [{'PutRequest': {'Item': {}}}]}).
  Expected (AWS): ValidationException, "1 validation error detected: Value '{ab=[WriteRequest(putRequest=PutRequest(item={}, workloadProfileName=null), deleteRequest=null)]}' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]"
  Actual (emulator): ValidationException, "1 validation error detected: Value '{\"ab\":[{\"PutRequest\":{\"Item\":{}}}]}' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]"
  Only the echoed value diverges: JSON ('{"ab":[{"PutRequest":{"Item":{}}}]}') where AWS renders the Java-object form ('{ab=[WriteRequest(putRequest=PutRequest(item={}, workloadProfileName=null), deleteRequest=null)]}'). The key 'ab' is the request's own value; the rendering shape is the requirement. The check's closing assertion that both rejected calls leave an unrelated table unchanged is never reached.
  Corroborating that the Java-object renderer exists in this build: in the same replay, dynamodb.transact-get-items-over-the-item-cap-rejected and dynamodb.transact-write-items-over-the-item-cap-rejected show the emulator echoing "Value '[TransactGetItem(get=Get(key={pk=AttributeValue(s=k0, n=null, b=null, iNT=null, ...)}, tableName=<t>, projectionExpression=null, ...))...]'" (those two checks are owned by other open issues and are not filed here).

## Steps to Reproduce
Boot the emulator from this checkout. No AppSync is needed: both causes are in DynamoDB's BatchWriteItem input validation.

Setup (both causes): CreateTable(TableName=<T>, KeySchema=[{pk, HASH}], AttributeDefinitions=[{pk, S}], BillingMode='PAY_PER_REQUEST'); wait table_exists.

Cause 1 (over-25 map-value clause, path and missing echo):
1. Control: BatchWriteItem(RequestItems={<T>: [25 PutRequests, Item={'pk':{'S':'bw-ctrl-<i>'}}]}) -> expect 200, UnprocessedItems empty, items readable. This leg already passes.
2. BatchWriteItem(RequestItems={<T>: [26 PutRequests, Item={'pk':{'S':'bw-over-<i>'}}]}).
   Expected (AWS): HTTP 400 ValidationException, message "1 validation error detected: Value '{<T>=[WriteRequest(putRequest=PutRequest(item={pk=AttributeValue(s=bw-over-000, n=null, b=null, iNT=null, dECIMAL=null, dOUBLE=null, sS=null, nS=null, bS=null, iNTSET=null, dECIMALSET=null, dOUBLESET=null, m=null, l=null, nULL=null, bOOL=null)}, workloadProfileName=null), deleteRequest=null), ... all 26 requests in order ...]}' at 'requestItems' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 25, Member must have length greater than or equal to 1]".
   Observed: HTTP 400 ValidationException, message "1 validation error detected: Value at 'RequestItems.<T>.member' failed to satisfy constraint: Member must have length less than or equal to 25" — no echoed value, capitalised dotted path carrying the table name and '.member', single-member clause, no lower bound.
3. Repeat with 26 DeleteRequests: same divergence.
4. Confirm GetItem(Key={'pk':{'S':'bw-over-000'}}, ConsistentRead=True) returns no Item (the rejected batch must write nothing).

Cause 2 (echo rendering on the map-key refusal):
5. BatchGetItem(RequestItems={'ab': {'Keys': [{'pk': {'S': 'a'}}]}}) -> already correct: the message echoes '{"ab":{"Keys":[{"pk":{"S":"a"}}]}}' at 'requestItems' with the map-keys constraint list.
6. BatchWriteItem(RequestItems={'ab': [{'PutRequest': {'Item': {}}}]}).
   Expected (AWS): HTTP 400 ValidationException, message "1 validation error detected: Value '{ab=[WriteRequest(putRequest=PutRequest(item={}, workloadProfileName=null), deleteRequest=null)]}' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]".
   Observed: the same sentence but with the value echoed as JSON: "Value '{\"ab\":[{\"PutRequest\":{\"Item\":{}}}]}' at 'requestItems' ...".
7. Confirm the unrelated table <T> is unchanged after both rejections.
8. Re-replay the two check ids in trace_ids to confirm the fix.
