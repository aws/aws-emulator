Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: guardduty.threatentityset-lifecycle guardduty.trustedentityset-lifecycle-create-delete
Issue-Shape-Id: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Key: guardduty|GetThreatEntitySet|ResourceNotFoundException
Issue-Key: guardduty.trustedentityset-lifecycle-create-delete|run#13|AssertionError|assert result in ("DELETE_PENDING", "DELETED", "BadRequestException"), (
Issue-Finder-Service: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Trace-Services: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Commit: b9413dd922e4cbeb7bc4869737d196360d2fdeae

# guardduty: Delete{Threat,Trusted}EntitySet erases the record instead of entering DELETE_PENDING/DELETED, and Get then refuses 404 ResourceNotFoundException instead of 400 BadRequestException

> _Note: this issue was identified against the code base at commit `b9413dd922e4cbeb7bc4869737d196360d2fdeae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteTrustedEntitySet

## Description
Two root causes in GuardDuty's entity-set (threat and trusted) delete path. Both are grounded in the two failing behavioral checks listed under `### guardduty`.

Cause 1 of 2: a delete removes the entity-set record synchronously, so the deleting part of the status machine is never observable.
  AWS: Smithy — ThreatEntitySetStatus and TrustedEntitySetStatus are both enums whose values are INACTIVE | ACTIVATING | ACTIVE | DEACTIVATING | ERROR | DELETE_PENDING | DELETED, and `Status` is a **required** member of both GetThreatEntitySetResponse and GetTrustedEntitySetResponse. DELETE_PENDING and DELETED exist because Delete{Threat,Trusted}EntitySet is asynchronous: after an accepted delete the set is still a readable record whose `Status` reports the deletion in progress (DELETE_PENDING) and then completed (DELETED). That is exactly the terminal condition a confirm-delete poll waits for. Recorded behavior: both checks poll Get after a successful Delete and accept a DELETE_PENDING/DELETED status (or, once the record is genuinely gone, a BadRequestException — see Cause 2).
  Emulator: DeleteThreatEntitySet / DeleteTrustedEntitySet call `detector.delete_threat_entity_set(...)` / `delete_trusted_entity_set(...)`, which erases the map entry outright; the handler docs state the intent ("a delete removes the record", "every operation that carries the id, GetThreatEntitySet included, is refused the missing resource it now names"). Consequently the very next GetThreatEntitySet is refused and the trusted check observes no status at all. No request can ever observe Status=DELETE_PENDING or Status=DELETED from this emulator, so two of the seven modeled status values are unreachable.
  Why: a client that deletes an entity set and then polls Get until Status becomes DELETED — the documented way to confirm the delete landed — never sees a terminal status. Instead its poll raises on an error it did not model, so delete-confirmation loops abort mid-way and orchestration (CloudFormation-style custom resources, teardown scripts, retry-until-gone loops) fails against the emulator where it succeeds on AWS.
  Fix: the delete handlers (`DeleteThreatEntitySet`, `DeleteTrustedEntitySet`) and the shared entity-set state transition they call: an accepted delete must mark the record DELETE_PENDING and let the clock settle it to DELETED (the same settle path `GetThreatEntitySet` already invokes), rather than removing the entry; the Get handlers then report that status.
  Traces: guardduty.threatentityset-lifecycle (GetThreatEntitySet raised ResourceNotFoundException "The specified entity set does not exist." while polling for Status==DELETED after a successful DeleteThreatEntitySet); guardduty.trustedentityset-lifecycle-create-delete ("expected DELETE_PENDING/DELETED status or BadRequestException after delete, got ResourceNotFoundException"). Code: services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/delete_threat_entity_set.rs lines 195-246 and .../delete_trusted_entity_set.rs lines 195-246; .../ops/get_threat_entity_set.rs lines 221-231.

Cause 2 of 2: an entity-set id that resolves to no record is refused with HTTP 404 ResourceNotFoundException, an error neither Get operation models.
  AWS: Smithy — GetThreatEntitySet and GetTrustedEntitySet each model exactly two errors: BadRequestException (HTTP 400, members `message`/`type`) and InternalServerErrorException (HTTP 500). ResourceNotFoundException (HTTP 404) is NOT bound to either operation. GuardDuty therefore reports an entity set it does not hold under the BadRequestException class with HTTP 400. Recorded behavior: both checks' already-gone branches treat BadRequestException as the valid refusal for an entity set (and detector) that no longer exists; neither tolerates a 404.
  Emulator: the Get handlers deliberately widen ResourceNotFoundException onto the error enum (`#[smithy_macros::operation_error(..., extra_errors = ["ResourceNotFoundException"])]`) and answer HTTP 404, code `ResourceNotFoundException`, message `The specified entity set does not exist.` (from `crate::state::entity_set_not_found`). The same widening is used by the delete handlers for a second delete.
  Why: a client's error handling is written against the operation's modeled error set. An SDK caller catching BadRequestException for "this entity set is gone" does not catch ResourceNotFoundException, so the exception escapes — which is precisely how the threatentityset-lifecycle check died. The status also differs (404 vs 400), so status-based retry/branching diverges.
  Message rule: the requirement is HTTP 400 with code `BadRequestException`; the message's fixed text is GuardDuty's own absence wording for the entity-set family and its only variable part is the entity-set id taken from the request (the emulator's single fixed sentence names neither the member nor the id). Hypothesis: AWS words it as a rejection naming the invalid threatEntitySetId/trustedEntitySetId; the model does not state the literal text, so confirm against a recording before hard-coding it. The 404/ResourceNotFoundException pairing is wrong regardless, since the operation does not model that error.
  Fix: the Get{Threat,Trusted}EntitySet handlers' refusal path (and the shared `entity_set_not_found` helper): refuse an unresolvable entity-set id with the modeled BadRequestException at HTTP 400 instead of the widened 404 ResourceNotFoundException, and drop the `extra_errors` widening on these operations.
  Traces: guardduty.trustedentityset-lifecycle-create-delete (asserts the refusal class, got ResourceNotFoundException); guardduty.threatentityset-lifecycle (ResourceNotFoundException escaped the check's BadRequestException-tolerant handling). Code: .../ops/get_threat_entity_set.rs lines 116-131 and 221-231; .../ops/delete_threat_entity_set.rs lines 205-215; .../ops/delete_trusted_entity_set.rs lines 205-215.

## Evidence
Check guardduty.threatentityset-lifecycle (error): after CreateThreatEntitySet -> poll to ACTIVE -> UpdateThreatEntitySet(Name) -> DeleteThreatEntitySet returned 200, the follow-up poll raised `botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetThreatEntitySet operation: The specified entity set does not exist.` Expected: GetThreatEntitySet keeps answering 200 with Status=DELETE_PENDING and then Status=DELETED (both modeled TrustedEntitySetStatus/ThreatEntitySetStatus values).

Check guardduty.trustedentityset-lifecycle-create-delete (mismatch): after CreateTrustedEntitySet (Get showed Status=ACTIVATING/ACTIVE) and a successful DeleteTrustedEntitySet, polling GetTrustedEntitySet produced `AssertionError: expected DELETE_PENDING/DELETED status or BadRequestException after delete, got ResourceNotFoundException`. Expected: HTTP 200 with Status in {DELETE_PENDING, DELETED}, or — once the record is genuinely gone — HTTP 400 with error code BadRequestException, the only client error either Get operation models. Actual: HTTP 404 with error code ResourceNotFoundException.

Smithy (services/service-com-amazonaws-guardduty-guarddutyapiservice/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json): GetTrustedEntitySet errors = [BadRequestException 400, InternalServerErrorException 500]; GetThreatEntitySet errors = [BadRequestException 400, InternalServerErrorException 500]; ThreatEntitySetStatus / TrustedEntitySetStatus values = INACTIVE, ACTIVATING, ACTIVE, DEACTIVATING, ERROR, DELETE_PENDING, DELETED; Status is required on both Get responses.

## Steps to Reproduce
1. Boot the emulator and resolve a detector id (ListDetectors, or CreateDetector(Enable=true)).
2. Upload a two-line TXT list to an S3 bucket the emulator serves and note its S3 URL.
3. CreateTrustedEntitySet(DetectorId, Name=<name>, Format=TXT, Location=<s3 url>, Activate=true) -> note TrustedEntitySetId.
4. GetTrustedEntitySet(DetectorId, TrustedEntitySetId) -> 200, Status ACTIVATING/ACTIVE (passes today).
5. DeleteTrustedEntitySet(DetectorId, TrustedEntitySetId) -> 200.
6. GetTrustedEntitySet(DetectorId, TrustedEntitySetId) again. Observed: HTTP 404, code ResourceNotFoundException, message "The specified entity set does not exist." Expected: HTTP 200 with Status=DELETE_PENDING and, after the delete settles, Status=DELETED; an id that resolves to no record at all must be refused HTTP 400 with code BadRequestException.
7. Repeat 3-6 with CreateThreatEntitySet / GetThreatEntitySet / DeleteThreatEntitySet (poll Get until Status==DELETED) for the identical divergence.
