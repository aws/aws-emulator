Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-batch-caps-and-unprocessed
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-batch-caps-and-unprocessed dynamodb-batch-get-item-key-schema-mismatch-matrix dynamodb-batch-get-item-request-items-key-length dynamodb-batch-get-item-request-items-key-length-1024-boundary dynamodb-batch-get-item-request-items-key-length-bounds dynamodb-batchget-requestitems-null-and-key-aggregate-errors dynamodb-create-table-multi-error-fold dynamodb-create-table-secondary-index-name-length-limits dynamodb-create-table-secondary-index-validation-precedence dynamodb-create-table-throughput-bounds-precedence dynamodb-delete-item-request-member-type-mismatches-rejected dynamodb-deleteitem-multi-error-aggregation dynamodb-execute-statement-incomplete-condition-rejected dynamodb-execute-statement-number-literal-exponent-overflow-rejected dynamodb-execute-statement-reserved-keyword-dotted-path-rejected dynamodb-execute-statement-table-alias-rejected-on-every-statement-kind dynamodb-execute-statement-where-leading-token-and-delete-from-identifier-rejected dynamodb-partiql-insert-bag-of-items-rejected dynamodb-partiql-set-add-refusal-messages dynamodb-partiql-set-delete-refusal-messages dynamodb-put-item-table-name-over-max-length-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|TransactWriteItems|4xx->4xx|$.message
Issue-Key: dynamodb|BatchGetItem|4xx->4xx|$.message
Issue-Key: dynamodb|CreateTable|4xx->4xx|$.message
Issue-Key: dynamodb|DeleteItem|4xx->4xx|$.message
Issue-Key: dynamodb|ExecuteStatement|4xx->4xx|$.message
Issue-Key: dynamodb|PutItem|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 6cc3364c0477c725870e63becc925bfa2b8862ce

# DynamoDB request-validation messages: wrong error template, wrong aggregation order and wrong refusal selected (6 causes)

> _Note: this issue was identified against the code base at commit `6cc3364c0477c725870e63becc925bfa2b8862ce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactWriteItems

## Description
Six net-new causes, all in DynamoDB's request-validation / refusal-message layer. Every one answers the right HTTP status (400) but the `message` (and in one case the refusal chosen) diverges from what AWS words for that error class. None of them is carried by an open issue: the replay reports no owner for any of these six clusters. Related-but-different open issues are named per cause below.

Cause 1 of 6: TransactWriteItems over-cap refusal message (fixture dynamodb-batch-caps-and-unprocessed, step task#12).
AWS: Smithy: TransactWriteItems.TransactItems -> TransactWriteItemList, required, @length {min:1,max:100}. A TransactItems list longer than 100 is refused 400 ValidationException with the standard constraint-violation template: `<n> validation error detected: Value '<serialized value>' at '<memberPath>' failed to satisfy constraint: Member must have length less than or equal to 100`. The recording shows AWS's fixed text `1 validation error detected: Value '` ... `' at 'transactItems' failed to satisfy constraint: Member must have length less than or equal to 100`; the variable parts are the serialized TransactWriteItem list taken from the request, the lowerCamel member path of the offending member, and the modeled bound (100).
Emulator: answers 400 but with a different `message` body for the same request ($.message value_mismatch; the recorded diff text for this cluster is truncated by the replay reporter past the echoed list, so only the divergence of the message is established, not a second emulator wording).
Why: a client that asserts on, logs, or parses the refusal text (and anything that reads the member path out of it to point the user at TransactItems) sees text AWS never sends, so an over-100 transaction is diagnosed as something else.
Fix: TransactWriteItems' input validation / its ValidationException message formatter. The open issue 20261208T185859Z-dynamodb-2-net-new-causes-the-transactgetitems-100.md covers the same cap on TransactGetItems, a different operation, and does not carry this step's replay key.

Cause 2 of 6: BatchGetItem picks the key-schema refusal where AWS reports the null AttributeValue (fixture dynamodb-batch-get-item-key-schema-mismatch-matrix, step task#6).
AWS: Smithy: BatchGetItem.RequestItems -> BatchGetRequestMap, required, @length {min:1,max:100}; keys carry KeysAndAttributes. A request whose key map contains an AttributeValue with no value set is refused 400 ValidationException `The supplied Item contains a null AttributeValue` — the whole message is fixed text, with no request-derived parts. That refusal takes precedence over the key/schema comparison, because a null AttributeValue cannot be compared against the schema at all.
Emulator: answers 400 with `The provided key element does not match the schema`, i.e. the schema-mismatch refusal, for the null-AttributeValue request.
Why: the client is told its key names/types are wrong when in fact it sent an empty AttributeValue; the two faults have different remedies, so error handling that branches on the message repairs the wrong thing. 12 recorded steps across the batch-get key-length and null-aggregate fixtures are affected.
Fix: BatchGetItem's key validation — order the null-AttributeValue check ahead of the key/schema comparison in the operation's validation path.

Cause 3 of 6: CreateTable aggregates its validation errors in a different order than AWS (fixture dynamodb-create-table-multi-error-fold, step task#1).
AWS: Smithy: CreateTable.BillingMode -> BillingMode enum [PROVISIONED, PAY_PER_REQUEST]; CreateTable.KeySchema @length {min:1}; ProvisionedThroughput.ReadCapacityUnits/WriteCapacityUnits @range {min:1}. When several constraints fail, AWS folds them into one 400 ValidationException `<n> validation errors detected: <clause>; <clause>; ...`, and the clause order is part of the message: the recording shows billingMode, then keySchema, then provisionedThroughput.writeCapacityUnits, then provisionedThroughput.readCapacityUnits. Each clause is AWS's fixed `Value '<v>' at '<memberPath>' failed to satisfy constraint: Member must ...` template with the value and path taken from the request and the bound from the model.
Emulator: produces the same four clauses and the same count, but emits keySchema before billingMode.
Why: the message is a single string, so a client (or a test) comparing the refusal it gets to AWS's refusal for the same malformed CreateTable sees a mismatch even though every individual clause is right; order is the only difference, and it is observable.
Fix: the multi-error fold in CreateTable's validation (the order in which member constraints are evaluated/collected before formatting). Distinct from 20261029T180026Z-dynamodb-createtable-updatetable-putitem-validation-10-missing-or.md and 20261103T042714Z-dynamodb-createtable-updatetable-accept-schemas-aws-refuses-and.md, which are about missing/invented refusals, not clause order; neither carries this step.

Cause 4 of 6: DeleteItem prefixes a legacy-Expected refusal with a constraint-violation count AWS does not send (fixture dynamodb-delete-item-request-member-type-mismatches-rejected, step task#11).
AWS: Smithy: DeleteItem.Expected -> ExpectedAttributeMap (legacy conditional parameters). When an ExpectedAttributeValue sets Exists true with no Value, AWS refuses 400 ValidationException `One or more parameter values were invalid: Value must be provided when Exists is true for Attribute: <attributeName>` — fixed text with the attribute name taken from the request's Expected map. This is a semantic parameter refusal, not a Smithy constraint violation, so it carries NO `<n> validation error detected:` preamble.
Emulator: answers 400 with `1 validation error detected: One or more parameter values were invalid: Value must be provided when Exists is true for Attribute: <attributeName>`, i.e. the same clause wrapped in the constraint-violation count preamble.
Why: a client that distinguishes Smithy constraint violations (retry never helps, the request shape is wrong) from parameter-semantics refusals by that preamble misclassifies this error, and any text comparison fails. 4 recorded steps affected.
Fix: DeleteItem's legacy-Expected validation — emit the parameter refusal without routing it through the constraint-violation aggregator. The open issue 20261211T083807Z-dynamodb-2-net-new-causes-the-6-lsi.md reports the OPPOSITE direction (legacy-Expected messages dropping AWS's preamble where AWS does send it) and does not carry this step's replay key.

Cause 5 of 6: ExecuteStatement's PartiQL parse detail is the generic 'Unexpected term' instead of AWS's specific clause (fixture dynamodb-execute-statement-incomplete-condition-rejected, step task#11).
AWS: Smithy: ExecuteStatement.Statement -> PartiQLStatement, required, @length {min:1,max:8192}; a statement that does not parse is refused 400 ValidationException. Recorded behavior: the message is `Statement wasn't well formed, can't be processed: <parser detail>`, where the prefix is fixed text and the detail names the specific syntax expectation the parser had — here `Expected identifier for simple path` for a path/identifier position (reserved-keyword dotted paths, table aliases, incomplete WHERE conditions, set-function operands, bag-of-items INSERT).
Emulator: answers 400 with the same prefix but the detail `Unexpected term` for all of these.
Why: the parser detail is the only thing telling the caller WHERE its statement is wrong; collapsing distinct syntax faults onto one generic detail makes PartiQL errors undiagnosable and breaks assertions on the refusal text. 20 recorded steps across 9 PartiQL fixtures are affected.
Fix: the PartiQL parser's error reporting in ExecuteStatement — the detail clause chosen for an identifier/simple-path position. The open issue 20261113T061255Z-dynamodb-the-partiql-parser-s-refusal-detail-for.md covers a different detail (misspelled DML keyword, 'Expected data manipulation' vs 'Unexpected token after expression') and does not carry this step.

Cause 6 of 6: PutItem's over-length TableName refusal echoes the value and lowercases the member path (fixture dynamodb-put-item-table-name-over-max-length-rejected, step task#3).
AWS: Smithy: PutItem.TableName -> TableArn, required, @length {min:1,max:1024}. A TableName longer than 1024 is refused 400 ValidationException `1 validation error detected: Value at 'TableName' failed to satisfy constraint: Member must have length less than or equal to 1024`. For this member AWS emits the no-value form of the template (`Value at '<member>'`, the oversize string is NOT echoed) and names the member `TableName`; the only variable parts are the member name and the bound.
Emulator: answers 400 with `1 validation error detected: Value '<the whole oversize table name>' at 'tableName' failed to satisfy constraint: Member must have length less than or equal to 1024` — it echoes the rejected value and renders the member path as lowerCamel `tableName`.
Why: the refusal differs from AWS in two observable ways (an echoed value AWS omits, and a member path of different case), so text assertions fail and the echoed payload can be arbitrarily large for a request AWS answers with a short fixed message.
Fix: PutItem's TableName length validation / the ValidationException message formatter's choice of the value-echoing vs no-value template and its member-path casing for this member.

Traces: see Issue-Trace/Issue-Step for cause 1 and trace_ids for causes 2-6; each cluster's remaining members are listed under `affected` in the replay output.

## Evidence
Replay of simparity-wire-aws-v1 (9143 steps, 8981 passed). Six unowned mismatch clusters, all expected 400 / actual 400 with a diverging body:

1. dynamodb-batch-caps-and-unprocessed#task#12 — TransactWriteItems. $.message: value_mismatch. Expected `1 validation error detected: Value '[TransactWriteItem(conditionCheck=null, put=Put(item={pk=AttributeValue(s=k0, ...)}, tableName=<table>, ...), delete=null, update=null), ...]' at 'transactItems' failed to satisfy constraint: Member must have length less than or equal to 100`. Actual: a different message (the reporter truncated the diff past the echoed list).

2. dynamodb-batch-get-item-key-schema-mismatch-matrix#task#6 — BatchGetItem. $.message: expected `The supplied Item contains a null AttributeValue`, got `The provided key element does not match the schema`. 12 affected steps (dynamodb-batch-get-item-request-items-key-length#task#6/#7, -1024-boundary#task#6/#7/#8, -bounds#task#6/#8, dynamodb-batchget-requestitems-null-and-key-aggregate-errors#task#5/#6/#7/#8).

3. dynamodb-create-table-multi-error-fold#task#1 — CreateTable. $.message: expected `4 validation errors detected: Value 'A' at 'billingMode' ... ; Value '[]' at 'keySchema' ... ; Value '-1' at 'provisionedThroughput.writeCapacityUnits' ... ; Value '-1' at 'provisionedThroughput.readCapacityUnits' ...`, got the same four clauses with keySchema emitted before billingMode. 7 affected steps (dynamodb-create-table-secondary-index-name-length-limits#task#4/#6/#7/#8, -secondary-index-validation-precedence#task#9, -throughput-bounds-precedence#task#3).

4. dynamodb-delete-item-request-member-type-mismatches-rejected#task#11 — DeleteItem. $.message: expected `One or more parameter values were invalid: Value must be provided when Exists is true for Attribute: attr`, got `1 validation error detected: One or more parameter values were invalid: Value must be provided when Exists is true for Attribute: attr`. 4 affected steps (dynamodb-deleteitem-multi-error-aggregation#task#6/#7/#8).

5. dynamodb-execute-statement-incomplete-condition-rejected#task#11 — ExecuteStatement. $.message: expected `Statement wasn't well formed, can't be processed: Expected identifier for simple path`, got `Statement wasn't well formed, can't be processed: Unexpected term`. 20 affected steps across dynamodb-execute-statement-number-literal-exponent-overflow-rejected, -reserved-keyword-dotted-path-rejected, -table-alias-rejected-on-every-statement-kind, -where-leading-token-and-delete-from-identifier-rejected, dynamodb-partiql-insert-bag-of-items-rejected, dynamodb-partiql-set-add-refusal-messages, dynamodb-partiql-set-delete-refusal-messages.

6. dynamodb-put-item-table-name-over-max-length-rejected#task#3 — PutItem. $.message: expected `1 validation error detected: Value at 'TableName' failed to satisfy constraint: Member must have length less than or equal to 1024`, got `1 validation error detected: Value 'qqqq...q' at 'tableName' failed to satisfy constraint: Member must have length less than or equal to 1024` (the full 1025+ char request value echoed, member path lowercased).

Model evidence (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model): TransactItems @length max 100 (required); BatchGetItem.RequestItems required map; CreateTable.KeySchema @length min 1, BillingMode enum [PROVISIONED, PAY_PER_REQUEST], ProvisionedThroughput read/write @range min 1; DeleteItem.Expected -> ExpectedAttributeMap; ExecuteStatement.Statement @length 1..8192; PutItem.TableName -> TableArn @length 1..1024. All six operations model ValidationException refusals at HTTP 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (`replay_wire_corpus`).
2. Cause 1: replay fixture dynamodb-batch-caps-and-unprocessed, step task#12 — TransactWriteItems with 101+ TransactItems; compare `message` to AWS's `1 validation error detected: Value '<serialized list>' at 'transactItems' failed to satisfy constraint: Member must have length less than or equal to 100`.
3. Cause 2: replay dynamodb-batch-get-item-key-schema-mismatch-matrix, step task#6 — BatchGetItem whose RequestItems key map holds an AttributeValue with no value set; expect `The supplied Item contains a null AttributeValue`, observe `The provided key element does not match the schema`.
4. Cause 3: replay dynamodb-create-table-multi-error-fold, step task#1 — CreateTable with BillingMode 'A', empty KeySchema and ProvisionedThroughput -1/-1; expect the four clauses in the order billingMode, keySchema, writeCapacityUnits, readCapacityUnits.
5. Cause 4: replay dynamodb-delete-item-request-member-type-mismatches-rejected, step task#11 — DeleteItem with Expected{attr:{Exists:true}} and no Value; expect the message with NO `1 validation error detected:` preamble.
6. Cause 5: replay dynamodb-execute-statement-incomplete-condition-rejected, step task#11 — ExecuteStatement with a statement whose identifier/simple-path position is malformed; expect detail `Expected identifier for simple path`, observe `Unexpected term`.
7. Cause 6: replay dynamodb-put-item-table-name-over-max-length-rejected, step task#3 — PutItem with a TableName longer than 1024 chars; expect `Value at 'TableName' ...` with no echoed value, observe the echoed value and `tableName`.
8. Re-replay all six fixture steps (plus each cluster's `affected` members) to confirm a fix.
