Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.held-change-set-drops-operation-on-update
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context.held-change-set-drops-operation-on-update|run#47|AssertionError|assert (node_code, node_msg) == (
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: d377f5ecd4f29ce5408de9c0b41e13db857aab42

# context UpdateChangeSet refuses removing a node put that a remaining edge names with ConflictException instead of ValidationException "The change operations are not valid for this ChangeSet's latest version."

> _Note: this issue was identified against the code base at commit `d377f5ecd4f29ce5408de9c0b41e13db857aab42`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateChangeSet

## Description
Cause 1 of 1: UpdateChangeSet misclassifies the refusal of an operationsToRemove list that is not a valid edit of the change set's latest version — it answers ConflictException (HTTP 409) with an invented, situation-specific message instead of ValidationException (HTTP 400) with AWS's wording. Failing check: context.held-change-set-drops-operation-on-update.

AWS: Smithy (services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json) models UpdateChangeSet with both ConflictException (httpError 409) and ValidationException (httpError 400). The two are separated by what the request got wrong: `changeSetVersion` is documented as "The change set version that you read with GetChangeSet. The edit applies only if it's still the latest version. Otherwise, the request fails with ConflictException" — i.e. ConflictException is reserved for a STALE version. `operationsToRemove` is documented as "Operations to remove, copied unchanged from ListChangeSetOperations"; a list that is not a removable set for the change set at its current (non-stale) version is a request-content fault, and the recorded behavior refuses it as ValidationException with the fixed message "The change operations are not valid for this ChangeSet's latest version." That message is entirely fixed text — it contains no request- or state-derived value, no id, count or member name — so it must be reproduced verbatim.

Emulator: for the same request — a current (non-stale) changeSetVersion, with operationsToRemove naming a node put that an edge still held by the change set references — the emulator refuses with error code 'ConflictException' and the message 'Node concept:<conceptId> cannot be removed while ChangeSet <changeSetId> holds an edge that names it. Remove the edge in the same request.' (the replay recorded 'Node concept:revenue cannot be removed while ChangeSet cs-4009b1cbb9cf40b488560ce2f1c65bae holds an edge that names it. Remove the edge in the same request.'; the concept id and change set id are per-run values, the rest is the emulator's own invented fixed text). AWS's error code, HTTP status and message text are all different.

Why: a client cannot tell a retryable/refresh-and-retry condition from a bad request. ConflictException/409 tells an SDK caller the change set moved under it, so the documented recovery is "read it again with GetChangeSet for its current changeSetVersion and retry" — a loop that will never succeed here, because re-reading returns the same version and the same removal is refused again. The same client on AWS receives ValidationException/400 and stops, surfacing the request as un-retryable. Error-code-keyed handling (`except ctx.exceptions.ValidationException`) and any message match also miss entirely.

Fix: the refusal classification for an operationsToRemove list the change set cannot apply, in the change-set edit rule in the service state (crate::state::edited_change_set, reached from the UpdateChangeSet handler) and its ChangeSetEditRejection mapping in the handler. The rejection kind for "these operations are not a valid edit of the latest version" must be a distinct variant mapped to UpdateChangeSetErrorModeled::ValidationException carrying AWS's fixed message, not the Conflict variant; the Conflict variant must stay reserved for the stale-changeSetVersion case (which this same check confirms the emulator already gets right).

Traces: context.held-change-set-drops-operation-on-update — after a successful edit at version 1 and a correctly-refused stale edit at version 1, UpdateChangeSet(changeSetVersion=2, operationsToRemove=[<node put>]) asserts ("ValidationException", "The change operations are not valid for this ChangeSet's latest version.") and got ('ConflictException', 'Node concept:revenue cannot be removed while ChangeSet cs-... holds an edge that names it. Remove the edge in the same request.'). Handler: services/service-com-amazonaws-context-context/src/ops/update_change_set.rs lines 248-274 (the ChangeSetEditRejection match).

## Evidence
Check context.held-change-set-drops-operation-on-update, assertion at check_context_held_change_set_held_change_set_drops_operation_on_update.py:299:

Expected (AWS): code 'ValidationException', HTTP 400, message 'The change operations are not valid for this ChangeSet's latest version.' (all fixed text).
Actual (emulator): code 'ConflictException', HTTP 409, message 'Node concept:revenue cannot be removed while ChangeSet cs-4009b1cbb9cf40b488560ce2f1c65bae holds an edge that names it. Remove the edge in the same request.'

AssertionError: removing a node put was refused 'ConflictException': 'Node concept:revenue cannot be removed while ChangeSet cs-4009b1cbb9cf40b488560ce2f1c65bae holds an edge that names it. Remove the edge in the same request.'

Model evidence: UpdateChangeSet errors = [ConflictException 409, ResourceNotFoundException 404, AccessDeniedException 403, InternalServerException 500, ThrottlingException 429, ValidationException 400]; input member changeSetVersion doc: "The edit applies only if it's still the latest version. Otherwise, the request fails with ConflictException." The preceding stale-version assertion in the same check PASSED, so the emulator already emits ConflictException correctly for the stale case and is reusing it for a second, distinct cause.

## Steps to Reproduce
1. Opt the account in to Glue catalog discovery, create an ingestion role and a Glue database, then context:CreateConnection over the Glue Data Catalog scoped to that database.
2. CreateCurationPolicy with a document that forbids PublishChangeSet when resource.generatedBy == DIRECT_MODIFICATION, publish a version, and CreateAgentContext referencing the connection and that curation policy; wait for status ACTIVE.
3. CreateChangeSet with 5 operations: node puts for concepts 'revenue', 'net-revenue', 'gross-revenue' plus two BROADER edge puts net-revenue->revenue and gross-revenue->revenue. It is held PENDING at changeSetVersion 1.
4. ListChangeSetOperations to get the operations back verbatim; UpdateChangeSet(changeSetVersion=1, operationsToRemove=[first edge]) -> succeeds, changeSetVersion 2.
5. UpdateChangeSet(agentContextId, changeSetId, changeSetVersion=2, operationsToRemove=[the node put for 'revenue']).
   Expected: ValidationException (HTTP 400) 'The change operations are not valid for this ChangeSet's latest version.'
   Actual: ConflictException (HTTP 409) 'Node concept:revenue cannot be removed while ChangeSet <changeSetId> holds an edge that names it. Remove the edge in the same request.'
