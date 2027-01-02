Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: guardduty.trustedentityset-lifecycle-create-delete guardduty.threatentityset-lifecycle
Issue-Shape-Id: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Key: guardduty.trustedentityset-lifecycle-create-delete|run#13|AssertionError|assert result in ("DELETE_PENDING", "DELETED", "BadRequestException"), (
Issue-Key: guardduty|GetThreatEntitySet|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Trace-Services: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Commit: 75b0b94a1201cdea41278de71ed34eccd57b049c

# Entity-set delete purges the record: post-delete reads answer an unmodeled ResourceNotFoundException instead of DELETE_PENDING/DELETED (or BadRequestException)

> _Note: this issue was identified against the code base at commit `75b0b94a1201cdea41278de71ed34eccd57b049c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTrustedEntitySet

## Description
Two root causes, one per entity-set family, in how a DELETED entity set reads back. Both are grounded in failing behavioral checks; they share the helper `crate::state::entity_set_not_found` but live in two separate operation/state paths, so both must be closed.

Cause 1 of 2: TrustedEntitySet — DeleteTrustedEntitySet removes the record outright, so GetTrustedEntitySet of the just-deleted id is refused with ResourceNotFoundException. Failing check id: guardduty.trustedentityset-lifecycle-create-delete.
AWS: TrustedEntitySetStatus is modeled as `INACTIVE | ACTIVATING | ACTIVE | DEACTIVATING | ERROR | DELETE_PENDING | DELETED` (Smithy: shape TrustedEntitySetStatus), and GetTrustedEntitySet declares `Status` as a **required** output member — so the deletion AWS performs is asynchronous and is reported ON the id it named: a read after DeleteTrustedEntitySet either still resolves the set with Status DELETE_PENDING (then DELETED), or, once the retained record is gone, is refused in the only client-error class the operation models. Smithy: GetTrustedEntitySet errors = BadRequestException (httpError 400) and InternalServerErrorException (httpError 500); DeleteTrustedEntitySet the same. ResourceNotFoundException (httpError 404) exists as a shape in com.amazonaws.guardduty but is NOT bound to either operation, so no SDK models it for this call. Recorded behavior only for the precise not-found sentence; the requirement carried here is the class, status and code: HTTP 400 with error code `BadRequestException`, whose `message`/`type` members carry GuardDuty's wording, and whose variable parts are the entity-set id and detector id taken from the request.
Emulator: DeleteTrustedEntitySet drops the map entry at the instant it is served, and GetTrustedEntitySet then returns `crate::state::entity_set_not_found()` — HTTP 404, `x-amzn-errortype: ResourceNotFoundException`, body `__type`/`type` = ResourceNotFoundException, message `The specified entity set does not exist.` (fixed text; it names neither the id nor the detector). The check observed error code `ResourceNotFoundException` where it accepts `DELETE_PENDING`, `DELETED`, or `BadRequestException`. The DELETE_PENDING and DELETED statuses are never reachable on this service: no read of a deleted entity set can report them.
Why: a client that polls Get* after Delete* to confirm the asynchronous removal — the documented lifecycle — never sees the DELETE_PENDING/DELETED statuses AWS serves, and its error branch never fires either, because botocore has no modeled member for ResourceNotFoundException on this operation: the SDK surfaces a bare `botocore.errorfactory.ResourceNotFoundException` and a `ClientError`-code test against `BadRequestException` (the code a real caller's already-gone branch matches) silently fails to match, so cleanup and idempotent-delete paths break.
Fix: the delete must park the record in DELETE_PENDING and let the clock settle it to DELETED (the retention the service already has a module for) instead of removing it, and the read must report that status; once the retained record expires, the absence must be refused in the operation's modeled client-error class, not in a 404 class the operation does not declare. This belongs in DeleteTrustedEntitySet's handler and the entity-set state/retention rules, plus the shared absence-refusal helper the reads use.
Traces: services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/delete_trusted_entity_set.rs, src/ops/get_trusted_entity_set.rs, src/state/entity_sets.rs lines 11-17 and 51-73 (`entity_set_not_found`, documented as answering in the ResourceNotFoundException class), src/state/deleted_set_retention.rs.

Cause 2 of 2: ThreatEntitySet — the same defect on the threat family. Failing check id: guardduty.threatentityset-lifecycle.
AWS: ThreatEntitySetStatus is modeled as `INACTIVE | ACTIVATING | ACTIVE | DEACTIVATING | ERROR | DELETE_PENDING | DELETED` (Smithy: shape ThreatEntitySetStatus), GetThreatEntitySet declares `Status` **required**, and its modeled errors are BadRequestException (400) and InternalServerErrorException (500) only (Smithy: GetThreatEntitySet, DeleteThreatEntitySet). So a read after DeleteThreatEntitySet reports DELETE_PENDING, then DELETED, and any later absence is a 400 `BadRequestException`.
Emulator: DeleteThreatEntitySet removes the map entry when served (src/ops/delete_threat_entity_set.rs explicitly notes the record is removed "rather than parked in the DELETE_PENDING / DELETED statuses the enum also carries"), and the following GetThreatEntitySet raises `ResourceNotFoundException` (HTTP 404) with message `The specified entity set does not exist.` — the replay shows `botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetThreatEntitySet operation: The specified entity set does not exist.` escaping the check's DELETED poll.
Why: identical to Cause 1 for threat entity sets — the DELETED terminal state is unobservable and the refusal arrives with a status code and error code no SDK models for this operation, so neither the success branch nor the not-found branch of a conforming client fires.
Fix: DeleteThreatEntitySet's handler plus the entity-set state/retention rules must transition to DELETE_PENDING/DELETED rather than drop the record, and GetThreatEntitySet's absence refusal must use the operation's modeled client-error class.
Traces: src/ops/delete_threat_entity_set.rs lines 185-236, src/ops/get_threat_entity_set.rs lines 214-219, src/state/entity_sets.rs.

## Evidence
Check guardduty.trustedentityset-lifecycle-create-delete: CreateTrustedEntitySet + GetTrustedEntitySet read back fine (Name, Status ACTIVATING/ACTIVE), DeleteTrustedEntitySet returns 200, then the post-delete poll of GetTrustedEntitySet yields error code ResourceNotFoundException. Expected: Status DELETE_PENDING or DELETED, or error code BadRequestException. Assertion: "expected DELETE_PENDING/DELETED status or BadRequestException after delete, got ResourceNotFoundException".

Check guardduty.threatentityset-lifecycle: after create -> ACTIVE -> rename -> DeleteThreatEntitySet (accepted, no ConflictException), the DELETED poll raises botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetThreatEntitySet operation: The specified entity set does not exist.

Model: GetThreatEntitySet / GetTrustedEntitySet / DeleteThreatEntitySet / DeleteTrustedEntitySet each declare errors = [BadRequestException httpError 400, InternalServerErrorException httpError 500]; ResourceNotFoundException (httpError 404) is an unbound shape for these operations. ThreatEntitySetStatus and TrustedEntitySetStatus both include DELETE_PENDING and DELETED, and Status is a required output member of both Get operations.

Emulator source confirms the cause: src/state/entity_sets.rs documents "a delete takes effect when it is SERVED ... the record is gone" and entity_set_not_found() answers "in the MISSING-RESOURCE class - ResourceNotFoundException at its own httpError 404"; src/ops/delete_threat_entity_set.rs documents the record is "REMOVED rather than parked in the DELETE_PENDING / DELETED statuses the enum also carries ... which no read of a deleted entity set reports".

## Steps to Reproduce
1. CreateDetector(Enable=true) (or reuse the Region's detector).
2. Put a TXT list in S3 and CreateTrustedEntitySet(DetectorId, Name, Format=TXT, Location=s3://<bucket>/<key>, Activate=true); note TrustedEntitySetId.
3. GetTrustedEntitySet(DetectorId, TrustedEntitySetId) -> 200, Status ACTIVATING/ACTIVE.
4. DeleteTrustedEntitySet(DetectorId, TrustedEntitySetId) -> 200.
5. GetTrustedEntitySet(DetectorId, TrustedEntitySetId) again. Emulator: HTTP 404 ResourceNotFoundException "The specified entity set does not exist.". AWS: Status DELETE_PENDING then DELETED, and only later an absence in the modeled BadRequestException (HTTP 400) class.
6. Repeat steps 2-5 with CreateThreatEntitySet / GetThreatEntitySet / DeleteThreatEntitySet for the same divergence on the threat family.
