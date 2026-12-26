Issue-Source: trace-sweep-divergence
Issue-Trace: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-01.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-02.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-03.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-04.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-05.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-06.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-07.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-08.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-09.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-10.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-11.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-12.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-13.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-14.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-15.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-16.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-17.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-18.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-19.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-20.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-21.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-22.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-23.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-24.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-a8f302c4-25.ErrorMessage
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 6a85d3e84f32ef471b43fe864ef85936c74b96f4

# Glue BatchDeleteConnection reports absent names with a re-worded, account-qualified not-found sentence

> _Note: this issue was identified against the code base at commit `6a85d3e84f32ef471b43fe864ef85936c74b96f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteConnection

## Description
One cause.

Cause 1 of 1: the per-entry ErrorDetail.ErrorMessage that BatchDeleteConnection returns in its Errors map for a connection name that does not exist is emulator-authored text, and it splices the caller's account id into a message AWS never qualifies by account.

AWS: BatchDeleteConnection answers HTTP 200 even when some of the requested names cannot be deleted; the deletable names come back under Succeeded and every name that failed comes back under Errors (Smithy: BatchDeleteConnection input ConnectionNameList -> DeleteConnectionNameList, required, @length min 0 max 25; output Errors -> ErrorByName, a map<NameString, ErrorDetail>; ErrorDetail = {ErrorCode: NameString, ErrorMessage: DescriptionString @length max 2048}; the operation models only InternalServiceException and OperationTimeoutException, so an absent name is NOT an error response). For a name with no connection behind it the recorded response carries the fixed text 'Connection not found ' followed by exactly one variable part taken from the request -- the requested connection name -- i.e. 'Connection not found <ConnectionNameList entry>'. The HTTP status (200), the Errors map keys and the ErrorCode all matched on replay; only the message text diverged. The exact wording is recorded behavior only: the Smithy model documents ErrorMessage merely as 'A message describing the error', so the recording is the authority for the template.

Emulator: for the same absent names, at the same 200 status and under the same Errors keys, it serves 'Connection with name <name> in account <account-id> is not found'. That is two defects in one sentence. (a) The fixed text is different wording with a different shape -- 'Connection with name ... is not found' instead of AWS's 'Connection not found ...'. (b) It interpolates a value that is not part of AWS's template at all: the account id, which is emulator state rather than a request value. The replay reports the identical substitution for every requested absent name in the batch -- the cluster lists the same value_mismatch under 25 distinct $.Errors.<name>.ErrorMessage keys in the single step -- so this is one message template, not 25 causes.

Why: BatchDeleteConnection's whole point is that absent names are reported per entry rather than failing the call, so a client's only signal about WHY one entry failed is this sentence. A caller implementing idempotent 'delete if present' matches the 'Connection not found <name>' sentence to distinguish an already-absent connection from a genuine failure; against the emulator that match never succeeds, so the delete is reported as an unexpected error and the flow aborts or retries forever. Operators and logs additionally see an account id leak into a per-entry message AWS keeps account-free.

Fix: the BatchDeleteConnection handler's per-entry error construction on the not-found branch. It must emit the service's fixed text with the requested connection name substituted and nothing else, rather than composing its own account-qualified sentence; the ErrorCode and the 200 status it already produces are correct and must not change.

Related open issues that look similar but do NOT carry this replay key -- the replay reports owned_by empty for this step, so none of them covers it (their Issue-Key lines name per-run probe connection names from earlier runs, which is why the key never joins): 20261218T100139Z-glue-batchdeleteconnection-not-found-entries-carry-emulator-authored.md, 20261220T130758Z-glue-batchdeleteconnection-errormessage-for-a-missing-connection-is.md, 20261220T234318Z-glue-batchdeleteconnection-per-entry-errormessage-splices-an-account.md, 20261221T052254Z-glue-batchdeleteconnection-absent-name-errormessage-replaces-aws-s.md, 20261221T143414Z-glue-batchdeleteconnection-errors-map-errormessage-is-rewritten-with.md, 20261221T213845Z-glue-per-entry-batch-failure-messages-are-emulator.md.

Traces: glue-batch-delete-connection-list-and-catalog-id-edges#task#2.

## Evidence
Step glue-batch-delete-connection-list-and-catalog-id-edges#task#2, service glue, operation BatchDeleteConnection, expected status 200 / actual status 200, verdict mismatch.

$.Errors.<connection-name>.ErrorMessage: value_mismatch
  expected: 'Connection not found <connection-name>'
  actual:   'Connection with name <connection-name> in account <account-id> is not found'

Message anatomy:
  - fixed text (requirement): 'Connection not found ' -- exactly this, then a single space-separated name.
  - variable part (requirement, taken from the request): the entry of ConnectionNameList that had no connection behind it.
  - the emulator's additional '<account-id>' is a value read from emulator state and is NOT part of AWS's template; its presence is itself the defect, independent of which account id a given run happens to hold.

Status 200, the Errors map keys and ErrorCode all matched; only ErrorMessage diverged. The replay cluster reports the same substitution under 25 distinct $.Errors.<name>.ErrorMessage keys for that one step, i.e. one template applied to every absent name in the batch.

## Steps to Reproduce
1. Replay fixture glue-batch-delete-connection-list-and-catalog-id-edges against the emulator and stop at step task#2.
2. Call glue BatchDeleteConnection with a ConnectionNameList whose entries name connections that do not exist in the catalog.
3. Observe HTTP 200 and read the response's Errors map.
4. Compare each entry's ErrorMessage with AWS's 'Connection not found <name>' sentence: the emulator instead answers 'Connection with name <name> in account <account-id> is not found' for every entry.
