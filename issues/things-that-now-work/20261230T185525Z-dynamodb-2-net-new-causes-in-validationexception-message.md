Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.batch-request-items-key-not-a-table-name-rejected dynamodb.validation-messages-are-customer-intelligible dynamodb.nesting-depth-error-precedence-across-malformed-requests
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.batch-request-items-key-not-a-table-name-rejected|run#14|AssertionError|assert message == (
Issue-Key: dynamodb.validation-messages-are-customer-intelligible|run#7|AssertionError|assert message == expected_message, (
Issue-Key: dynamodb.nesting-depth-error-precedence-across-malformed-requests|run#11|AssertionError|assert message == msg_returnvalues, f'{key}: unexpected message {message!r}'
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 1219913cb476b8c80f9be7221046311bfe072d9b

# dynamodb: 2 net-new causes in ValidationException message rendering — BatchWriteItem echoes the request as wire JSON instead of AWS's request-model rendering, and the ReturnValues enum refusal spells the member list UPDATED_NEW instead of AWS's UPDATE_NEW

> _Note: this issue was identified against the code base at commit `1219913cb476b8c80f9be7221046311bfe072d9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchWriteItem, PutItem

## Description
2 net-new root causes (Cause 1 of 2, Cause 2 of 2). Both are wrong ValidationException message text on refusals the emulator otherwise classifies correctly (right HTTP status, right error code). No open dynamodb issue covers either: the open dynamodb issues concern vector search, StartBulkPutItems, on-demand ceilings, index/table-deletion state, gzip responses, the pre-auth 16 MiB 413 and CreateTable/UpdateTable/PutItem validation gaps.

Cause 1 of 2: BatchWriteItem's RequestItems map-key validation echoes the offending request value as the request's wire JSON rather than as AWS's server-side request-model rendering.
AWS: Smithy — BatchWriteItem.RequestItems is a required map (@length 1..25) whose key targets TableArn; the table-name constraint set AWS validates a key against is TableName's @length min 3 / max 255 and @pattern ^[a-zA-Z0-9_.-]+$, and the refusal is ValidationException (HTTP 400). Recorded behavior: for a key too short for the length-3 floor, AWS answers the message '1 validation error detected: Value '<ECHO>' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]'. Everything outside <ECHO> is fixed text, including the bracketed constraint list in that exact order. <ECHO> is the variable part: AWS renders the deserialized REQUEST MODEL, i.e. for BatchWriteItem a map printed as {<key>=[WriteRequest(putRequest=PutRequest(item={<item>}, workloadProfileName=null), deleteRequest=null)]} — structure names from the model, unset members shown as null, map braces with '=' — e.g. '{ab=[WriteRequest(putRequest=PutRequest(item={}, workloadProfileName=null), deleteRequest=null)]}' for RequestItems={'ab': [{'PutRequest': {'Item': {}}}]}. The sibling BatchGetItem refusal in the same recording echoes the JSON form ('{"ab":{"Keys":[{"pk":{"S":"a"}}]}}') and the emulator already matches it, so only the BatchWriteItem rendering diverges.
Emulator: answers ValidationException with '1 validation error detected: Value '{"ab":[{"PutRequest":{"Item":{}}}]}' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [...]' — the echo is the raw wire JSON of the write requests (PascalCase member names, JSON braces/colons, no WriteRequest/PutRequest structure names and no null members) instead of AWS's request-model rendering.
Why: a caller (or a test, or a log scraper) that matches AWS's message to decide which input was rejected sees a different value rendering for BatchWriteItem than AWS produces; the refusal is right, its diagnostic text is not.
Fix: the BatchWriteItem handler's RequestItems key validation in the dynamodb service — the echo formatter used when building the 'Value '<ECHO>' at 'requestItems'' message must render the deserialized BatchWriteItem request model (WriteRequest/PutRequest/DeleteRequest with unset members as null), not re-serialize the wire JSON.
Traces: dynamodb.batch-request-items-key-not-a-table-name-rejected.

Cause 2 of 2: the ReturnValues enum-constraint refusal lists the enum members as AWS's model spells them (UPDATED_NEW) instead of as AWS's error message spells them (UPDATE_NEW).
AWS: Smithy — PutItem.ReturnValues targets the ReturnValue enum with values NONE, ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW; an out-of-set value is refused ValidationException (HTTP 400). Recorded behavior: AWS's message is exactly '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE]' — the whole string is fixed text with NO variable part: it carries no "Value '<x>' at 'returnValues'" prefix (unlike BatchGetItem's ReturnConsumedCapacity refusal, which does carry "Value 'BOGUS' at 'returnConsumedCapacity' failed to satisfy constraint: Member must satisfy enum value set: [INDEXES, TOTAL, NONE]" and which the emulator already matches), and its member list is in the order ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE with the fourth member spelled UPDATE_NEW — AWS's own wording, which deliberately differs from the model's UPDATED_NEW. AWS gives this same message whether or not the same request ALSO violates another rule (the recording pairs it with a 40-level-deep item and the enum message still wins).
Emulator: answers the same code and status but with '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW, NONE]' — UPDATED_NEW where AWS says UPDATE_NEW.
Why: the Message is the only thing telling a caller which value set to choose from; a client, SDK test or support tool comparing against AWS's text sees a different member list, and precedence tests that assert the enum message wins over a deeper violation fail on text alone.
Fix: the PutItem handler's ReturnValues enum validation in the dynamodb service (the constant/formatter that renders the 'Member must satisfy enum value set: [...]' list for ReturnValues) — emit AWS's literal list [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE] rather than deriving it from the model's enum values.
Traces: dynamodb.validation-messages-are-customer-intelligible, dynamodb.nesting-depth-error-precedence-across-malformed-requests.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (2842/2943 checks passed, bootstrap_signal false). Per-service line: dynamodb 1869/1928 (97%) 59 failed; the three checks below are marked neither ALREADY FILED nor OWNED (the other 56 are OWNED by open issues and are skipped).

Cause 1 — dynamodb.batch-request-items-key-not-a-table-name-rejected (verdict 'mismatch'):
  File "check_dynamodb_batch_request_items_key_not_a_table_name_rejected.py", line 68, in run
    assert message == (
  AssertionError: unexpected message '1 validation error detected: Value \'{"ab":[{"PutRequest":{"Item":{}}}]}\' at \'requestItems\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]'
The call is batch_write_item(RequestItems={'ab': [{'PutRequest': {'Item': {}}}]}).
Expected message: "1 validation error detected: Value '{ab=[WriteRequest(putRequest=PutRequest(item={}, workloadProfileName=null), deleteRequest=null)]}' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]".
Observed: same code (ValidationException) and status, echo rendered as wire JSON. The BatchGetItem arm of the same check (RequestItems={'ab': {'Keys': [...]}}) passed, so only the BatchWriteItem echo diverges.

Cause 2 — dynamodb.validation-messages-are-customer-intelligible (verdict 'mismatch'):
  File "check_dynamodb_validation_messages_are_customer_intelligible.py", line 119, in run
    assert message == expected_message, (
  AssertionError: invalid ReturnValues: expected the message '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE]', got '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW, NONE]'
The call is put_item(TableName=<t>, Item={'pk': {'S': 'r'}}, ReturnValues='BOGUS'). The other eight message cases in that check (table-name length, 38-significant-digit number, empty string set, duplicate set member, empty AttributeValue, unparseable ConditionExpression, ReturnConsumedCapacity enum, empty map-attribute key) all passed.

Cause 2 — dynamodb.nesting-depth-error-precedence-across-malformed-requests (verdict 'mismatch'):
  File "check_dynamodb_nesting_depth_error_precedence_across_malformed_requests.py", line 74, in run
    assert message == msg_returnvalues, f'{key}: unexpected message {message!r}'
  AssertionError: a-combo: unexpected message '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW, NONE]'
Same divergence, reached through put_item(..., ReturnValues='BOGUS_VALUE') with a 40-level-deep item: the enum message correctly wins over the nesting-depth message, but its member list is spelled UPDATED_NEW.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Create a DynamoDB table (PAY_PER_REQUEST, HASH key 'pk' of type S) and wait for ACTIVE.
3. Cause 1: call BatchWriteItem with RequestItems={'ab': [{'PutRequest': {'Item': {}}}]}. Expect HTTP 400 ValidationException with message "1 validation error detected: Value '{ab=[WriteRequest(putRequest=PutRequest(item={}, workloadProfileName=null), deleteRequest=null)]}' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]"; observe the echo rendered as the wire JSON '{"ab":[{"PutRequest":{"Item":{}}}]}'.
4. For contrast, call BatchGetItem with RequestItems={'ab': {'Keys': [{'pk': {'S': 'a'}}]}} — this one already matches AWS.
5. Cause 2: call PutItem(TableName=<t>, Item={'pk': {'S': 'r'}}, ReturnValues='BOGUS'). Expect HTTP 400 ValidationException with message '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE]'; observe the member list spelled UPDATED_NEW.
6. Repeat step 5 with a 40-level-deep map attribute in the item to confirm the same message is produced (precedence is correct, only the text is wrong).
7. Replay the behavioral suite simparity-behavioral-aws-v1 and read the dynamodb section.
