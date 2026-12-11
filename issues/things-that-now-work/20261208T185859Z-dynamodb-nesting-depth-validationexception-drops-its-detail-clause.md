Issue-Source: trace-sweep-divergence
Issue-Trace: ddbval-deep-expression-attribute-value-condition-and-set-rejected
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ddbval-deep-expression-attribute-value-condition-and-set-rejected ddbval-nesting-depth-over-32-levels-rejected ddbval-transact-write-items-nesting-depth-second-limit-edge-rejected ddbval-transact-write-items-update-condition-value-nesting-depth-rejected ddbval-transact-write-items-nesting-is-top-level-validation dynamodb-batch-caps-and-unprocessed dynamodb-partiql-parameter-nesting-depth-and-numeric-conversion-precedence
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|PutItem|4xx->4xx|$.message
Issue-Key: dynamodb|TransactWriteItems|4xx->4xx|$
Issue-Key: dynamodb|TransactWriteItems|4xx->4xx|$.message
Issue-Key: dynamodb|BatchExecuteStatement|2xx->2xx|$
Issue-Key: dynamodb|ExecuteTransaction|4xx->4xx|$.message
Issue-Commit: 02ce83c9892f4b0a087af52814f5b2d8b2f58451

# DynamoDB nesting-depth ValidationException drops its detail clause on PutItem, TransactWriteItems and the PartiQL surfaces

> _Note: this issue was identified against the code base at commit `02ce83c9892f4b0a087af52814f5b2d8b2f58451`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutItem

## Description
When a write carries an attribute value nested deeper than DynamoDB's supported nesting depth, the emulator refuses it with the right HTTP status (400), the right error class (com.amazon.coral.validate#ValidationException, and `Code: ValidationError` inside a PartiQL batch response) and the right lead-in sentence, but it TRUNCATES the message: everything from the colon onward -- the clause that says WHAT about the request exceeded the limit -- is missing. An HTTP status, an error code and the error message are all requirements, so each affected surface is a defect in its own right. The same truncation is already filed for the BatchWriteItem and UpdateItem surfaces (the replay reports those two clusters as owned by 20261208T082705Z-dynamodb-5-net-new-validationexception-message-causes-dropped.md), but the replay leaves owned_by EMPTY for all five clusters below, so none of them is gated by an existing issue's replay key; they are filed here with their own fixture#step keys.

THIS BUNDLE CONTAINS 4 CAUSES (5 divergence clusters).

Cause 1 of 4: PutItem's nesting-depth refusal loses its detail clause.
AWS: Smithy (dynamodb-20120810, awsJson1_0): PutItem.Item -> PutItemInputAttributeMap @required; neither the member's documentation nor any modeled constraint states a nesting bound (PutItem's modeled errors are ConditionalCheckFailedException/InternalServerError/InvalidEndpointException/ItemCollectionSizeLimitExceededException/ProvisionedThroughputExceededException/ReplicatedWriteConflictException/RequestLimitExceeded/ResourceNotFoundException/ThrottlingException/TransactionConflictException), so the depth ceiling is the documented DynamoDB item limit (32 levels of nesting) and the refusal is the service-common ValidationException -- the message text is recorded behavior only. The recording's 400 ValidationException reads '1 validation error detected: Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit'. The whole sentence is FIXED text with no variable part: the '1 validation error detected: ' count prefix, the 'Nesting Levels have exceeded supported limits' lead-in, a ': ' separator and the detail clause 'Attributes in the item have nested levels beyond supported limit'.
Emulator: 400 ValidationException with '1 validation error detected: Nesting Levels have exceeded supported limits' -- correct prefix and lead-in, no colon and no detail clause, for every over-depth item.
Why: the lead-in alone says a nesting limit was hit but not which part of the request hit it; AWS uses the same lead-in with different detail clauses to distinguish the item's attributes from other nested inputs, so a client branching on, logging or asserting the detail clause can never tell the cases apart and any assertion on AWS's sentence fails on every over-depth write.
Fix: the shared item nesting-depth validator's message composition (the component that builds the 'Nesting Levels have exceeded supported limits' ValidationException for the item-write path) -- it must append ': Attributes in the item have nested levels beyond supported limit' rather than returning the lead-in alone. The PutItem validation path reaches it with the '1 validation error detected: ' prefix already correct.
Traces: ddbval-deep-expression-attribute-value-condition-and-set-rejected#task#4 (cluster affected_count 3; also ddbval-nesting-depth-over-32-levels-rejected#task#4 and #task#10).

Cause 2 of 4: TransactWriteItems' nesting-depth refusal loses the same clause (two clusters).
AWS: Smithy: TransactWriteItems.TransactItems -> TransactWriteItemList @required @length 1..100; no nesting bound is modeled and the refusal is the service-common ValidationException (TransactWriteItems models IdempotentParameterMismatchException/InternalServerError/InvalidEndpointException/ProvisionedThroughputExceededException/RequestLimitExceeded/ResourceNotFoundException/ThrottlingException/TransactionCanceledException/TransactionInProgressException), so the text is recorded behavior only. The recorded body is exactly {'__type': 'com.amazon.coral.validate#ValidationException', 'message': 'Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit'} -- on this surface the sentence carries NO 'N validation error(s) detected' prefix (the depth check is a top-level validation, not an aggregated member-constraint violation), but it does carry the ': ' separator and the same detail clause.
Emulator: the same body with the message truncated to 'Nesting Levels have exceeded supported limits'. __type and status are already right; the sole diverging key is the message (one cluster compares the whole body, the other only $.message, so both report the same truncation).
Why: a transaction is refused with a sentence that names no subject, so a client cannot tell that it was an item's attributes (as opposed to a condition-expression value or another nested input) that broke the depth limit, and cannot trim the right member before retrying.
Fix: same shared nesting-depth message composition as Cause 1, reached from the TransactWriteItems top-level validation -- the detail clause must be present on this surface too, still without a count prefix.
Traces: ddbval-transact-write-items-nesting-depth-second-limit-edge-rejected#task#4 (cluster affected_count 4; also #task#6, #task#9 and ddbval-transact-write-items-update-condition-value-nesting-depth-rejected#task#6) and ddbval-transact-write-items-nesting-is-top-level-validation#task#4 (cluster affected_count 3; also #task#7 and dynamodb-batch-caps-and-unprocessed#task#12).

Cause 3 of 4: the per-statement error inside a BatchExecuteStatement response carries the truncated sentence.
AWS: Smithy: BatchExecuteStatement.Statements -> PartiQLBatchRequest @required @length 1..25; a statement that fails validation does NOT fail the call -- the operation answers 200 and reports the failure in its own Responses slot as {'Error': {'Code': 'ValidationError', 'Message': <text>}}, and the sibling slots still carry their successful results. The Message is the same recorded nesting sentence, 'Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit' (recorded behavior only; the Code 'ValidationError' is the batch-response spelling, not 'ValidationException').
Emulator: 200 with the right Responses shape, the right Code ('ValidationError') and the right sibling slot, but Message = 'Nesting Levels have exceeded supported limits' -- the detail clause is dropped here too.
Why: in a batch the per-slot Message is the ONLY diagnosis a client gets for the statement that failed, and the call itself succeeded; a client that surfaces or matches that text gets a sentence AWS never emits and cannot attribute the failure to the item's attribute nesting.
Fix: the PartiQL batch executor's per-statement error mapping must carry the full ValidationException detail text through into Responses[].Error.Message; it should reuse the Cause 1 message composition rather than re-wording it.
Traces: dynamodb-partiql-parameter-nesting-depth-and-numeric-conversion-precedence#task#9 (cluster affected_count 1).

Cause 4 of 4: ExecuteTransaction's nesting-depth refusal loses the same clause.
AWS: Smithy: ExecuteTransaction.TransactStatements -> ParameterizedStatements @required @length 1..100; no nesting bound modeled, refusal is the service-common ValidationException at 400 (modeled errors are IdempotentParameterMismatchException/InternalServerError/ProvisionedThroughputExceededException/RequestLimitExceeded/ResourceNotFoundException/ThrottlingException/TransactionCanceledException/TransactionInProgressException), so the text is recorded behavior only: 'Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit', again with no count prefix.
Emulator: 400 ValidationException with 'Nesting Levels have exceeded supported limits'.
Why: same as Cause 2 -- the transaction is refused without naming what exceeded the limit, so a parameter value that is too deeply nested cannot be distinguished from the other nested inputs of the statement.
Fix: the ExecuteTransaction validation path must build its ValidationException through the same full-text composition as Cause 1.
Traces: dynamodb-partiql-parameter-nesting-depth-and-numeric-conversion-precedence#task#15 (cluster affected_count 1).

Related open issues, and why they do not cover these: 20261208T082705Z-dynamodb-5-net-new-validationexception-message-causes-dropped.md and 20261201T152322Z-dynamodb-validationexception-detail-text-diverges-wrong-reason-wording.md own other members of the same message family (the BatchWriteItem and UpdateItem nesting clusters among them), but the five clusters above come back with owned_by EMPTY, so their replay keys are carried by no open issue.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: steps_total 8595, steps_passed 8441, steps_mismatched 153, score_pct 98.2, bootstrap_signal false, divergence_count 29. All five clusters below: verdict=mismatch, stub_path empty, owned_by empty. Service dynamodb answers 8441 of 8595 replayed steps, so this is a fidelity defect, not a service that is down.

Cause 1 - ddbval-deep-expression-attribute-value-condition-and-set-rejected#task#4, PutItem, status 400 -> 400, affected_count 3:
  $.message value_mismatch
    expected: '1 validation error detected: Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit'
    actual:   '1 validation error detected: Nesting Levels have exceeded supported limits'

Cause 2a - ddbval-transact-write-items-nesting-depth-second-limit-edge-rejected#task#4, TransactWriteItems, status 400 -> 400, affected_count 4:
  $ value_mismatch (whole body)
    expected: {'__type': 'com.amazon.coral.validate#ValidationException', 'message': 'Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit'}
    actual:   {'__type': 'com.amazon.coral.validate#ValidationException', 'message': 'Nesting Levels have exceeded supported limits'}
Cause 2b - ddbval-transact-write-items-nesting-is-top-level-validation#task#4, TransactWriteItems, status 400 -> 400, affected_count 3:
  $.message value_mismatch
    expected: 'Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit'
    actual:   'Nesting Levels have exceeded supported limits'

Cause 3 - dynamodb-partiql-parameter-nesting-depth-and-numeric-conversion-precedence#task#9, BatchExecuteStatement, status 200 -> 200, affected_count 1:
  $ value_mismatch (whole body)
    expected: {'Responses': [{'Error': {'Code': 'ValidationError', 'Message': 'Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit'}}, {'TableName': <the request's table>}]}
    actual:   {'Responses': [{'Error': {'Code': 'ValidationError', 'Message': 'Nesting Levels have exceeded supported limits'}}, {'TableName': <the request's table>}]}
  (the table name in the second slot is a per-run generated value and matches; only the Message diverges)

Cause 4 - dynamodb-partiql-parameter-nesting-depth-and-numeric-conversion-precedence#task#15, ExecuteTransaction, status 400 -> 400, affected_count 1:
  $.message value_mismatch
    expected: 'Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit'
    actual:   'Nesting Levels have exceeded supported limits'

In every cluster the HTTP status and the error class/Code already match; the sole diverging key is the message text, and the divergence is always the same missing ': Attributes in the item have nested levels beyond supported limit' clause. The recorded prefix differs by surface and the emulator already gets that part right: the single-item write path carries '1 validation error detected: ', the TransactWriteItems/ExecuteTransaction top-level validation carries no prefix, and the batch surface reports Code 'ValidationError' with a Message.

Model citations (dynamodb-20120810): PutItem.Item -> PutItemInputAttributeMap @required (documentation lists key/type/vector/empty-value rules and no nesting bound); TransactWriteItems.TransactItems -> TransactWriteItemList @required @length 1..100; ExecuteTransaction.TransactStatements -> ParameterizedStatements @required @length 1..100; BatchExecuteStatement.Statements -> PartiQLBatchRequest @required @length 1..25, output Responses -> PartiQLBatchResponse. None of these models a nesting-depth constraint, so the depth ceiling is the documented DynamoDB nesting limit and the refusal sentence is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: fixture ddbval-deep-expression-attribute-value-condition-and-set-rejected, step task#4 - PutItem whose Item nests an attribute value past the supported depth; assert 400 com.amazon.coral.validate#ValidationException with message '1 validation error detected: Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit' (prefix, lead-in, ': ' and detail clause, all fixed text).
3. Cause 2: fixtures ddbval-transact-write-items-nesting-depth-second-limit-edge-rejected step task#4 and ddbval-transact-write-items-nesting-is-top-level-validation step task#4 - TransactWriteItems carrying an over-depth item; assert the body is exactly {'__type': 'com.amazon.coral.validate#ValidationException', 'message': 'Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit'} with NO count prefix.
4. Cause 3: fixture dynamodb-partiql-parameter-nesting-depth-and-numeric-conversion-precedence, step task#9 - BatchExecuteStatement whose first statement carries an over-depth parameter and whose second is valid; assert 200, Responses[0].Error.Code 'ValidationError' and Responses[0].Error.Message carrying the full sentence including the detail clause, with Responses[1] still reporting its successful TableName.
5. Cause 4: the same fixture, step task#15 - ExecuteTransaction with an over-depth parameter; assert 400 ValidationException with the full sentence and no count prefix.
6. Re-replay each cluster's remaining members (the affected lists in Evidence, including ddbval-nesting-depth-over-32-levels-rejected#task#4/#task#10, ddbval-transact-write-items-nesting-depth-second-limit-edge-rejected#task#6/#task#9, ddbval-transact-write-items-update-condition-value-nesting-depth-rejected#task#6, ddbval-transact-write-items-nesting-is-top-level-validation#task#7, dynamodb-batch-caps-and-unprocessed#task#12) - they share this message template, so the edit must close them too.
7. All 4 causes (5 clusters) must pass before closing.
