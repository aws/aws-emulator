Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-source-server-bulk-job-error-paths
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-source-server-bulk-job-error-paths mgn-source-server-config-error-paths mgn-connector-name-and-settings-refusals mgn-remote-source-action-invocations-unknown-job-rejected mgn-replication-configuration-template-delete-id-pattern mgn-source-server-actions-action-id-filter-bound
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|StartCutover|4xx->4xx|$.__type
Issue-Key: mgn|StartCutover|4xx->4xx|$.errors
Issue-Key: mgn|StartCutover|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|StartCutover|4xx->4xx|status
Issue-Key: mgn|StartTest|4xx->4xx|$.__type
Issue-Key: mgn|StartTest|4xx->4xx|$.errors
Issue-Key: mgn|StartTest|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|StartTest|4xx->4xx|status
Issue-Key: mgn|TerminateTargetInstances|4xx->4xx|$.__type
Issue-Key: mgn|TerminateTargetInstances|4xx->4xx|$.errors
Issue-Key: mgn|TerminateTargetInstances|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|TerminateTargetInstances|4xx->4xx|status
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|$.__type
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|$.message
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|status
Issue-Key: mgn|CreateConnector|4xx->4xx|$.__type
Issue-Key: mgn|CreateConnector|4xx->4xx|$.code
Issue-Key: mgn|CreateConnector|4xx->4xx|$.message
Issue-Key: mgn|CreateConnector|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|CreateConnector|4xx->4xx|status
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|$.__type
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|$.message
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|$.resourceId
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|$.resourceType
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|status
Issue-Key: mgn|DeleteReplicationConfigurationTemplate|4xx->4xx|$.__type
Issue-Key: mgn|DeleteReplicationConfigurationTemplate|4xx->4xx|$.message
Issue-Key: mgn|DeleteReplicationConfigurationTemplate|4xx->4xx|$.resourceId
Issue-Key: mgn|DeleteReplicationConfigurationTemplate|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|DeleteReplicationConfigurationTemplate|4xx->4xx|status
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.__type
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.message
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.resourceId
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.resourceType
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|status
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$.__type
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$.message
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$.resourceId
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$.resourceType
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|PutSourceServerAction|4xx->4xx|status
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$.__type
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$.message
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$.resourceId
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$.resourceType
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|status
Issue-Related: 20261230T032020Z-mgn-request-validation-rejects-valid-input-and-misreports.md
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: afb21ae2ab6e3568058a7cbaaf5c51f18edc8656

# mgn conflict refusals and job error paths answer 400 UninitializedAccountException

> _Note: this issue was identified against the code base at commit `afb21ae2ab6e3568058a7cbaaf5c51f18edc8656`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCutover

## Description
Ten net-new root causes in the mgn (ApplicationMigrationService) crate: operations whose recorded refusal is a modeled ConflictException (409) or ResourceNotFoundException (404) all answer the account-initialization gate's UninitializedAccountException (400) instead. Each must be closed separately.

Common shape: the gate `if !store.is_initialized(&account)` runs first in every gated handler (pattern at services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/create_application.rs:191, keyed by `crate::state::account_key(input.account_id.as_deref())`, while initialize_service.rs:216 records only `account_key(None)`), so no per-resource or per-state refusal is ever reached. The emulator's gate answer is HTTP 400, `__type` com.amazon.mgn#UninitializedAccountException, header x-amzn-errortype UninitializedAccountException, message fixed text 'Account not initialized'.

Cause 1 of 10: StartCutover naming a sourceServerID the account does not hold.
AWS: Smithy (com.amazonaws.mgn#StartCutover) POST /StartCutover, success 202, errors ConflictException(409), UninitializedAccountException(400), ValidationException(400); sourceServerIDs @length 1..200, required. Recorded response: HTTP 409, `__type` com.amazon.mgn#ConflictException, header x-amzn-errortype: ConflictException, body member `errors` carrying one entry PER rejected server: {message, code, resourceId, resourceType}. The entry's `code` is the fixed token 'ResourceNotFoundException', `resourceType` the fixed token 'Source server', `message` the fixed text "Source server with Id: '<id>' was not found" and `resourceId`/`<id>` the sourceServerID taken from the request (the recording's 's-0123456789abcdef0' is a filler).
Emulator: HTTP 400 UninitializedAccountException, message 'Account not initialized', no `errors` member at all.
Why: bulk job APIs report per-server outcomes in `errors`; a client that iterates that list to learn which servers were rejected gets no list and an unclassifiable account-level 400, so partial-failure handling never runs.
Fix: the StartCutover handler — the gate must not shadow the per-server lookup, and the handler must assemble the modeled ConflictException with its per-server `errors` list.
Traces: mgn-source-server-bulk-job-error-paths#task#1.

Cause 2 of 10: StartTest naming an unknown sourceServerID — same 409 ConflictException-with-`errors` contract (Smithy com.amazonaws.mgn#StartTest models ConflictException(409), UninitializedAccountException(400), ValidationException(400)).
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized', `errors` absent, x-amzn-errortype UninitializedAccountException instead of ConflictException.
Why: as cause 1, on the test-launch path.
Fix: the StartTest handler.
Traces: mgn-source-server-bulk-job-error-paths#task#2.

Cause 3 of 10: TerminateTargetInstances naming an unknown sourceServerID — same 409 ConflictException-with-`errors` contract.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized', `errors` absent.
Why: as cause 1, on the teardown path.
Fix: the TerminateTargetInstances handler.
Traces: mgn-source-server-bulk-job-error-paths#task#3.

Cause 4 of 10: UpdateSourceServerReplicationType against a server whose replication type cannot take the API.
AWS: Smithy com.amazonaws.mgn#UpdateSourceServerReplicationType models ConflictException(409). Recorded response: HTTP 409, `__type` com.amazon.mgn#ConflictException, x-amzn-errortype ConflictException, message — entirely fixed text — 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details'.
Emulator: HTTP 400 UninitializedAccountException, message 'Account not initialized'.
Why: a caller cannot tell 'this server is in the wrong replication mode' (retry never helps) from an account setup fault (retry after initialize).
Fix: the UpdateSourceServerReplicationType handler's state precondition check.
Traces: mgn-source-server-config-error-paths#task#7.

Cause 5 of 10: CreateConnector under a name the account already uses.
AWS: Smithy com.amazonaws.mgn#CreateConnector models ConflictException(409). Recorded response: HTTP 409, `__type` com.amazon.mgn#ConflictException, body `message` fixed text 'Connector with the same name already exists.' and `code` fixed token 'ConnectorNameAlreadyExists' (this refusal names no id — the message carries no request-derived part).
Emulator: HTTP 400 UninitializedAccountException, message 'Account not initialized', `code` absent.
Why: a client that keys on `code` == 'ConnectorNameAlreadyExists' to reuse an existing connector instead treats the account as unusable.
Fix: the CreateConnector handler's duplicate-name check (it must run, and its refusal must carry `code`).
Traces: mgn-connector-name-and-settings-refusals#task#2 (cluster also covers #task#8).

Cause 6 of 10: ListRemoteSourceActionInvocations for a remote-source-action job id that does not exist.
AWS: Smithy com.amazonaws.mgn#ListRemoteSourceActionInvocations models ResourceNotFoundException(404). Recorded response: HTTP 404, `__type` com.amazon.mgn#ResourceNotFoundException, `resourceType` fixed token 'Remote source action job', `message` "Remote source action job with Id: '<id>' was not found" with `<id>`/`resourceId` taken from the request.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: job polling cannot detect a stale job id.
Fix: the ListRemoteSourceActionInvocations handler.
Traces: mgn-remote-source-action-invocations-unknown-job-rejected#task#1.

Cause 7 of 10: DeleteReplicationConfigurationTemplate for a template id the account does not hold.
AWS: Smithy com.amazonaws.mgn#DeleteReplicationConfigurationTemplate models ResourceNotFoundException(404). Recorded response: HTTP 404 with `resourceType` fixed token 'Replication Configuration Template' and message "Replication Configuration Template with Id: '<id>' was not found", `<id>`/`resourceId` from the request.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: template cleanup cannot be made idempotent.
Fix: the DeleteReplicationConfigurationTemplate handler.
Traces: mgn-replication-configuration-template-delete-id-pattern#task#2.

Cause 8 of 10: ListSourceServerActions for an unknown sourceServerID — HTTP 404, resourceType 'Source server', message "Source server with Id: '<id>' was not found" (Smithy com.amazonaws.mgn#ListSourceServerActions models ResourceNotFoundException(404)).
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: action listing cannot report a bad server id.
Fix: the ListSourceServerActions handler.
Traces: mgn-source-server-actions-action-id-filter-bound#task#2 (cluster also covers #task#3 and mgn-source-server-config-error-paths#task#17).

Cause 9 of 10: PutSourceServerAction for an unknown sourceServerID — HTTP 404, resourceType 'Source server', message "Source server with Id: '<id>' was not found", header x-amzn-errortype ResourceNotFoundException.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: writing a post-launch action silently reports an account fault rather than the missing server.
Fix: the PutSourceServerAction handler.
Traces: mgn-source-server-config-error-paths#task#16.

Cause 10 of 10: RemoveSourceServerAction for an unknown sourceServerID — the same 404 'Source server' contract.
Emulator: HTTP 400 UninitializedAccountException / 'Account not initialized'.
Why: as cause 9, on the removal path.
Fix: the RemoveSourceServerAction handler.
Traces: mgn-source-server-config-error-paths#task#18.

Related open issue (does not cover these clusters; the replay marks them unowned): 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md.

## Evidence
Wire corpus simparity-wire-aws-v1, service mgn.

[mismatch] mgn-source-server-bulk-job-error-paths#task#1 StartCutover
  status: expected 409, got 400
  $.errors: expected [{'message': "Source server with Id: 's-0123456789abcdef0' was not found", 'code': 'ResourceNotFoundException', 'resourceId': 's-0123456789abcdef0', 'resourceType': 'Source server'}], got None
  $.__type: expected 'com.amazon.mgn#ConflictException', got 'com.amazon.mgn#UninitializedAccountException'
  $headers.x-amzn-errortype: expected 'ConflictException', got 'UninitializedAccountException'

[mismatch] mgn-source-server-bulk-job-error-paths#task#2 StartTest — identical substitution.
[mismatch] mgn-source-server-bulk-job-error-paths#task#3 TerminateTargetInstances — identical substitution.

[mismatch] mgn-source-server-config-error-paths#task#7 UpdateSourceServerReplicationType
  status: expected 409, got 400
  $.message: expected 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details', got 'Account not initialized'
  $.__type: expected 'com.amazon.mgn#ConflictException', got 'com.amazon.mgn#UninitializedAccountException'

[mismatch] mgn-connector-name-and-settings-refusals#task#2 CreateConnector (affects #task#8)
  status: expected 409, got 400
  $.message: expected 'Connector with the same name already exists.', got 'Account not initialized'
  $.code: expected 'ConnectorNameAlreadyExists', got None

[mismatch] mgn-remote-source-action-invocations-unknown-job-rejected#task#1 ListRemoteSourceActionInvocations
  status: expected 404, got 400; expected message "Remote source action job with Id: 'rsajob-bf174d41a021fd864' was not found"; resourceType 'Remote source action job' missing.

[mismatch] mgn-replication-configuration-template-delete-id-pattern#task#2 DeleteReplicationConfigurationTemplate
  status: expected 404, got 400; expected "Replication Configuration Template with Id: 'rct-46bb5392a4b51baaZ' was not found".

[mismatch] mgn-source-server-actions-action-id-filter-bound#task#2 ListSourceServerActions (affects #task#3, mgn-source-server-config-error-paths#task#17)
  status: expected 404, got 400; expected "Source server with Id: 's-e247cbb4137a44d5b' was not found".

[mismatch] mgn-source-server-config-error-paths#task#16 PutSourceServerAction
  status: expected 404, got 400; $headers.x-amzn-errortype: expected 'ResourceNotFoundException', got 'UninitializedAccountException'.

[mismatch] mgn-source-server-config-error-paths#task#18 RemoveSourceServerAction — identical substitution.

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): StartCutover POST /StartCutover success 202, errors ConflictException(409), UninitializedAccountException(400), ValidationException(400).
Code: the gate pattern at src/ops/create_application.rs:191; initialize_service.rs:216 initializes `account_key(None)` only.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay mgn-source-server-bulk-job-error-paths and inspect task#1: StartCutover with sourceServerIDs=['s-0123456789abcdef0']. The emulator answers 400 UninitializedAccountException / 'Account not initialized'; AWS answers 409 ConflictException with an `errors` entry {code 'ResourceNotFoundException', resourceType 'Source server', message "Source server with Id: '<id>' was not found", resourceId <id>}.
3. Repeat for the other bundled causes: mgn-source-server-bulk-job-error-paths#task#2 and #task#3, mgn-source-server-config-error-paths#task#7, #task#16 and #task#18, mgn-connector-name-and-settings-refusals#task#2, mgn-remote-source-action-invocations-unknown-job-rejected#task#1, mgn-replication-configuration-template-delete-id-pattern#task#2, mgn-source-server-actions-action-id-filter-bound#task#2.
4. Re-replay all ten steps after the fix; ALL must pass before closing.
