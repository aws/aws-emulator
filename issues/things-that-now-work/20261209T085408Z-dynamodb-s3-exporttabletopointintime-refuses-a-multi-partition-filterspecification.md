Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__s3.filtered-export-key-condition-on-two-partitions-rejected
Issue-Key: dynamodb__s3.filtered-export-key-condition-on-two-partitions-rejected|run#19|AssertionError|assert refusal == (
Issue-Commit: ba2da556a22554316b7718b395e1638812d0c5d5

# dynamodb__s3: ExportTableToPointInTime refuses a multi-partition FilterSpecification KeyConditionExpression with an emulator-authored message that drops the "Invalid Request:" prefix and names no operator

> _Note: this issue was identified against the code base at commit `ba2da556a22554316b7718b395e1638812d0c5d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportTableToPointInTime

## Description
THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: the ValidationException refusing a filtered export whose KeyConditionExpression spans two partitions carries the wrong message.
AWS: recorded behavior only for the wording — Smithy (dynamodb-20120810) models ExportTableToPointInTime's FilterSpecification but not the expression grammar, so the refusal rides on the service-common ValidationException. An export whose FilterSpecification.KeyConditionExpression uses `OR` between two partition-key equalities (`#t = :a OR #t = :g`) cannot be served, because an export filter selects a single partition; it is refused with HTTP 400, error code `ValidationException`, and message `Invalid Request: Invalid KeyConditionExpression: Invalid comparison operator for a key condition: OR`. Fixed text: the `Invalid Request: ` prefix, the clause `Invalid KeyConditionExpression: Invalid comparison operator for a key condition: `; the variable part is the offending operator taken verbatim from the submitted expression (here `OR`). The refusal must also create nothing: ListExports for the table reports no export. The positive control AWS serves — a single-partition filter `#t = :a AND begins_with(#r, :p)` — is accepted and the export completes with ExportStatus COMPLETED and no FailureCode.
Emulator: the status and the error code are right (400 ValidationException), but the message is the emulator's own: `Invalid KeyConditionExpression: Invalid operator used in KeyConditionExpression`. It drops AWS's `Invalid Request: ` prefix, replaces the `Invalid comparison operator for a key condition: ` clause with a different sentence, and — critically — names no operator at all, so the one piece of information the caller needs is absent. Replay output: `AssertionError: the two-partition key condition was refused with ('ValidationException', 'Invalid KeyConditionExpression: Invalid operator used in KeyConditionExpression')`.
Why: for an expression-level refusal the message IS the diagnosis. A caller who submits a multi-clause filter is told only that some operator is wrong, with no indication which, so a non-trivial expression has to be bisected by hand; and tooling, tests and runbooks that match AWS's `Invalid Request: Invalid KeyConditionExpression: ...` family (the same `Invalid Request: ` prefix DynamoDB uses across its request-level refusals) fail to classify the emulator's answer and treat it as an unknown error.
Fix: the FilterSpecification/KeyConditionExpression validator on the ExportTableToPointInTime path in the dynamodb service crate — render the ValidationException from AWS's template, prefixing `Invalid Request: ` and substituting the rejected operator token from the parsed expression, instead of emitting a fixed generic sentence. The surrounding behaviour the check also asserts (no export recorded for a refused request, and a single-partition `=` + begins_with filter completing as COMPLETED with no FailureCode) must keep working.
Traces (failing check id): dynamodb__s3.filtered-export-key-condition-on-two-partitions-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 2500/2617 passed; 117 failures, 87 of them marked OWNED by an existing open issue. The service line reads `dynamodb__s3 14/15 (93%) 1 failed`; the failure is listed under the `### dynamodb__s3` heading and carries no owner.

  check dynamodb__s3.filtered-export-key-condition-on-two-partitions-rejected
    request: ExportTableToPointInTime(TableArn=<table>, S3Bucket=<bucket>, S3Prefix="refused", ExportFormat="DYNAMODB_JSON", FilterSpecification={"KeyConditionExpression": "#t = :a OR #t = :g", "ExpressionAttributeNames": {"#t": "tenant"}, "ExpressionAttributeValues": {":a": {"S": "acme"}, ":g": {"S": "globex"}}})
    expected: ("ValidationException", "Invalid Request: Invalid KeyConditionExpression: Invalid comparison operator for a key condition: OR")
    actual:   ("ValidationException", "Invalid KeyConditionExpression: Invalid operator used in KeyConditionExpression")
    AssertionError: the two-partition key condition was refused with ('ValidationException', 'Invalid KeyConditionExpression: Invalid operator used in KeyConditionExpression')
    HTTP status (400) and error code (ValidationException) already match; the divergence is confined to the message — the missing "Invalid Request: " prefix, the substituted clause, and the absent operator token.
    The check's remaining legs — ListExports reporting no export for the refused request, and the single-partition control filter "#t = :a AND begins_with(#r, :p)" completing with ExportStatus COMPLETED and FailureCode None over the expected item set — were not reached after this assertion and are not claimed either way.

  Model evidence (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): ExportTableToPointInTime takes a FilterSpecification, but the KeyConditionExpression grammar and this refusal's wording are not modeled — they are recorded behavior, and ValidationException is the service-common error class both AWS and the emulator use here.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioral suite (simparity-behavioral-aws-v1). The check is under the `### dynamodb__s3` heading.
1. CreateBucket for the export destination. CreateTable with partition key `tenant` (S) and sort key (S), PAY_PER_REQUEST; wait ACTIVE; enable continuous backups/PITR so the table is exportable; put items under at least two tenant values (e.g. "acme" and "globex").
2. Call ExportTableToPointInTime with ExportFormat DYNAMODB_JSON and FilterSpecification {"KeyConditionExpression": "#t = :a OR #t = :g", "ExpressionAttributeNames": {"#t": "tenant"}, "ExpressionAttributeValues": {":a": {"S": "acme"}, ":g": {"S": "globex"}}}.
3. Assert HTTP 400, error code ValidationException, and message EXACTLY "Invalid Request: Invalid KeyConditionExpression: Invalid comparison operator for a key condition: OR" — the "Invalid Request: " prefix and the "Invalid comparison operator for a key condition: " clause are fixed text, and the trailing token must be the operator the submitted expression actually used. The emulator answers "Invalid KeyConditionExpression: Invalid operator used in KeyConditionExpression".
4. Assert ListExports for that table reports NO export — the refused request must leave nothing behind.
5. Vary the operator (e.g. an expression using a different unsupported comparison on the partition key) and assert the message names THAT operator, so the token is derived from the request and not hard-coded.
6. Regression guard: the single-partition filter {"KeyConditionExpression": "#t = :a AND begins_with(#r, :p)"} must still be accepted and the export must settle with ExportStatus "COMPLETED" and no FailureCode, writing the expected item set.
