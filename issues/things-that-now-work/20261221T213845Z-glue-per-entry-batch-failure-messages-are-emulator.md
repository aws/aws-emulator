Issue-Source: trace-sweep-divergence
Issue-Trace: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-batch-delete-connection-list-and-catalog-id-edges glue-blueprint-update-and-table-optimizer-errors glue-iceberg-compaction-optimizer-get-and-delete glue-table-retention-optimizer-lifecycle
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-01.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-02.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-03.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-04.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-05.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-06.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-07.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-08.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-09.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-10.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-11.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-12.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-13.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-14.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-15.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-16.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-17.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-18.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-19.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-20.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-21.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-22.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-23.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-24.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-4ec8dcea-25.ErrorMessage
Issue-Key: glue|BatchGetTableOptimizer|2xx->2xx|$.Failures[*].error.ErrorMessage
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 1f25824a2a7a74f6c6c6a4cfc7efaeedde874497

# Glue per-entry batch failure messages are emulator-authored (BatchDeleteConnection, BatchGetTableOptimizer)

> _Note: this issue was identified against the code base at commit `1f25824a2a7a74f6c6c6a4cfc7efaeedde874497`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteConnection

## Description
Both operations report per-item failures inside a 200 response (an Errors map keyed by name, or a Failures list), and in both the emulator writes its own sentence into the per-entry error message instead of the message AWS puts there. The HTTP status and the per-entry error code are right; only the message text diverges, so the defect is confined to how the per-entry error message is composed. Two causes.

Cause 1 of 2: BatchDeleteConnection, fixture glue-batch-delete-connection-list-and-catalog-id-edges, step task#2.
  AWS: recorded behavior only (Smithy: BatchDeleteConnection output Errors : ErrorByName, a map of connection name -> ErrorDetail{ErrorCode, ErrorMessage}; the operation models only InternalServiceException and OperationTimeoutException as top-level errors, so a missing name is reported per entry, not as a top-level error). For each requested name that does not exist the recorded ErrorMessage is the fixed text 'Connection not found ' followed by the one variable part, the connection name as supplied in ConnectionNameList — e.g. 'Connection not found <ConnectionName>'. The response status is 200 and every absent name gets its own entry.
  Emulator: returns 200 with the right keys, but each ErrorMessage reads 'Connection with name <ConnectionName> in account <AccountId> is not found' — different fixed text, and it splices in an account id that AWS's message does not mention (the account id is state, not part of the template).
  Why: a client that matches on or surfaces the per-entry ErrorMessage (log scraping, user-facing reporting, or a test asserting AWS's sentence) does not recognise the failure, and the message exposes an account id in a field AWS keeps free of it.
  Fix: BatchDeleteConnection's handler — the per-entry ErrorDetail it builds for an absent connection.
  Traces: glue-batch-delete-connection-list-and-catalog-id-edges#task#2 (25 requested names, every entry's ErrorMessage diverges).

Cause 2 of 2: BatchGetTableOptimizer, fixture glue-blueprint-update-and-table-optimizer-errors, step task#4.
  AWS: recorded behavior only (Smithy: BatchGetTableOptimizer output Failures : BatchGetTableOptimizerErrors, each carrying an error detail; InvalidInputException is a modeled error of the operation). For an entry naming a table whose type cannot carry an optimizer, the recorded per-entry ErrorMessage is exactly 'Request Validation Failed: Unsupported Table type' — fixed text, with no variable part — inside a 200 response.
  Emulator: returns 200 and the same sentence with an SDK-style trailer appended: 'Request Validation Failed: Unsupported Table type (Service: glue; Status Code: 400; Error Code: InvalidInputException; Request ID: <uuid>; Proxy: null)'. That trailer is not part of AWS's per-entry message (AWS's own trailers, when present, name the service as 'AWSGlue...' and appear on top-level exception messages, not inside a Failures entry), and it embeds a per-run request id into a field the recording keeps clean.
  Why: a client comparing the per-entry ErrorMessage against AWS's text never matches, and the response advertises a 400/InvalidInputException inside a 200 body, which contradicts the per-item failure contract.
  Fix: BatchGetTableOptimizer's handler — the per-entry failure it builds for an unsupported table type must carry the bare message, with no serialized-exception trailer.
  Traces: glue-blueprint-update-and-table-optimizer-errors#task#4, glue-iceberg-compaction-optimizer-get-and-delete#task#9, glue-iceberg-compaction-optimizer-get-and-delete#task#11, glue-table-retention-optimizer-lifecycle#task#8, glue-table-retention-optimizer-lifecycle#task#10 (one cluster, five affected steps).

Open issues describing BatchDeleteConnection wording exist (20261220T130758Z-glue-batchdeleteconnection-errormessage-for-a-missing-connection-is.md, 20261221T143414Z-glue-batchdeleteconnection-errors-map-errormessage-is-rewritten-with.md, 20261221T052254Z-glue-batchdeleteconnection-absent-name-errormessage-replaces-aws-s.md) but none carries this fixture step's replay key, and none covers BatchGetTableOptimizer at all.

## Evidence
Replay of trace set simparity-wire-aws-v1.

BatchDeleteConnection — fixture glue-batch-delete-connection-list-and-catalog-id-edges, step task#2: expected HTTP 200, actual HTTP 200. $.Errors.<name>.ErrorMessage for all 25 requested names diverges, e.g. expected 'Connection not found sim2real-probe-glue-gone-4ec8dcea-01', got 'Connection with name sim2real-probe-glue-gone-4ec8dcea-01 in account 000000000000 is not found'. Fixed text = 'Connection not found '; variable part = the connection name from ConnectionNameList. The account id in the emulator's text has no counterpart in AWS's message.

BatchGetTableOptimizer — fixture glue-blueprint-update-and-table-optimizer-errors, step task#4: expected HTTP 200, actual HTTP 200. $.Failures[0].error.ErrorMessage expected 'Request Validation Failed: Unsupported Table type', got 'Request Validation Failed: Unsupported Table type (Service: glue; Status Code: 400; Error Code: InvalidInputException; Request ID: ae95018d-9313-4740-93f9-d6c7aa22b592; Proxy: null)'. The whole expected message is fixed text; the appended parenthetical (including the per-run Request ID) is emulator-authored. Same cluster also hit at glue-iceberg-compaction-optimizer-get-and-delete#task#9 and #task#11 and glue-table-retention-optimizer-lifecycle#task#8 and #task#10.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture glue-batch-delete-connection-list-and-catalog-id-edges, step task#2: BatchDeleteConnection with a ConnectionNameList of names that do not exist. The call returns 200 and every Errors entry's ErrorMessage is 'Connection with name <name> in account <account-id> is not found' instead of 'Connection not found <name>'.
3. Replay fixture glue-blueprint-update-and-table-optimizer-errors, step task#4 (also glue-iceberg-compaction-optimizer-get-and-delete task#9/task#11 and glue-table-retention-optimizer-lifecycle task#8/task#10): BatchGetTableOptimizer for a table whose type supports no optimizer. The call returns 200 and Failures[0].error.ErrorMessage carries the '(Service: glue; Status Code: 400; Error Code: InvalidInputException; Request ID: ...; Proxy: null)' trailer appended to the expected bare message.
