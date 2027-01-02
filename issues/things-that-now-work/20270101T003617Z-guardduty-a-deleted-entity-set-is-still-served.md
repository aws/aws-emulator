Issue-Source: trace-sweep-divergence
Issue-Trace: guardduty-all-set-types-coexist-on-detector
Issue-Step: task#19
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: guardduty-all-set-types-coexist-on-detector guardduty-threatentityset-lifecycle-with-metadata guardduty-trusted-entity-set-lifecycle guardduty-trustedentityset-lifecycle-with-metadata
Issue-Shape-Id: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$.__type
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$.message
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$.type
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|status
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$.__type
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$.message
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$.type
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Trace-Services: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Commit: 0292265cc2e9294f6c5beac027099d5c90ca8aa7

# guardduty: a deleted entity set is still served 200 by the read instead of ResourceNotFoundException 404

> _Note: this issue was identified against the code base at commit `0292265cc2e9294f6c5beac027099d5c90ca8aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetThreatEntitySet

## Description
Two divergences, one root fault, in ONE service (guardduty): for both entity-set families the READ keeps serving a set whose delete has already been accepted, so the disappearance of the resource is never reported. A fixer must close BOTH causes.

Cause 1 of 2 - GetThreatEntitySet on a threat entity set whose DeleteThreatEntitySet has been accepted answers HTTP 200 with the set body instead of the not-found refusal.
  AWS: recorded behavior only. Smithy: GetThreatEntitySet (GET /detector/{DetectorId}/threatentityset/{ThreatEntitySetId}, success 200) declares errors [BadRequestException 400, InternalServerErrorException 500] only and does NOT bind ResourceNotFoundException, so the model says nothing about the absence case; the recording is what states it. The recorded response is HTTP 404 with body `$.__type` = 'ResourceNotFoundException', `$.type` = 'ResourceNotFoundException', `$.message` = 'The specified entity set does not exist.' and header `x-amzn-errortype: ResourceNotFoundException`. That sentence is ENTIRELY FIXED text for this error class: it names neither the member, nor the detector, nor the id, so it has no parts interpolated from the request or from state. The rule: once a delete of an entity-set id has been accepted, every later read of that id is an absence - AWS does not keep serving the deleted record while it settles.
  Emulator: HTTP 200 carrying the entity set's body (name/format/location/status/tags/createdAt/updatedAt); all four error fields are absent ($.message, $.__type, $.type and x-amzn-errortype missing). This is deliberate in the handler: it settles the detector's sets, then resolves the id against `detector.threat_entity_sets` and reports the RETAINED, already-deleted record, so the read announces DELETE_PENDING/DELETED while every write treats the same id as gone.
  Why: a client that deletes an entity set and then polls the read to confirm the deletion never sees it. The SDK's ResourceNotFoundException branch is never taken, so a 'wait until gone' loop runs to its deadline, an idempotent teardown never observes completion, and a delete-then-recreate flow is told the detector still holds a set it does not.
  Fix: the GetThreatEntitySet handler - the arm that resolves an entity-set id to a record whose delete has been accepted must treat that record as the same absence the writes already do, and refuse through the shared not-found envelope (`crate::state::entity_set_not_found`, which already produces ResourceNotFoundException/404 with the fixed sentence) instead of serializing the retained record as a 200.
  Traces: guardduty-all-set-types-coexist-on-detector#task#19 (cluster also covers guardduty-threatentityset-lifecycle-with-metadata#task#6).

Cause 2 of 2 - GetTrustedEntitySet on a trusted entity set whose DeleteTrustedEntitySet has been accepted answers HTTP 200 instead of the not-found refusal. The same fault in the trusted family.
  AWS: recorded behavior only; GetTrustedEntitySet (GET /detector/{DetectorId}/trustedentityset/{TrustedEntitySetId}, success 200) likewise models only BadRequestException 400 / InternalServerErrorException 500. Recorded: HTTP 404, `$.__type`/`$.type` = 'ResourceNotFoundException', `$.message` = 'The specified entity set does not exist.' (fixed text, no variable parts), `x-amzn-errortype: ResourceNotFoundException`.
  Emulator: HTTP 200 with the set body and no error fields at all.
  Why: identical to cause 1, for the trusted-entity-set family - and because a detector may hold only one trusted entity set at a time, a delete-then-recreate sequence is the normal flow, so the wrong answer is hit immediately.
  Fix: the GetTrustedEntitySet handler, the same retained-record arm as cause 1.
  Traces: guardduty-all-set-types-coexist-on-detector#task#21 (cluster also covers guardduty-trusted-entity-set-lifecycle#task#6 and guardduty-trustedentityset-lifecycle-with-metadata#task#6).

Related but NOT covering these: open issue 20261229T044144Z-guardduty-entity-set-absence-is-never-reported-as.md described this same retained-record fault among six causes, and open issue 20261229T081051Z-guardduty-getthreatentityset-refuses-a-deleted-entity-set-with--r2.md covers the sibling 400-vs-404 classification. The shared classification helper now returns the not-found envelope (state/entity_sets.rs:103-105 `entity_set_not_found` -> `Scaffolded::not_found`), so the error CLASS is fixed; what is still wrong is that the read never reaches that helper for an accepted delete. Replay reported neither of these two clusters as owned by any open issue, so they are filed here with their current replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1: 88 fixtures, 562 steps, 555 passed, 7 mismatched, score 98.8%.

Cause 1 - fixture guardduty-all-set-types-coexist-on-detector, step task#19, operation GetThreatEntitySet, verdict mismatch (affected_count 2):
  status: expected 404, got 200
  $.message: missing (expected 'The specified entity set does not exist.', got None)
  $.__type: missing (expected 'ResourceNotFoundException', got None)
  $.type: missing (expected 'ResourceNotFoundException', got None)
  $headers.x-amzn-errortype: missing (expected 'ResourceNotFoundException', got None)
  divergence_key: service=guardduty|GetThreatEntitySet|status=404->200|keys=$.__type,$.message,$.type,$headers.x-amzn-errortype,status
  cluster members: guardduty-all-set-types-coexist-on-detector#task#19, guardduty-threatentityset-lifecycle-with-metadata#task#6

Cause 2 - fixture guardduty-all-set-types-coexist-on-detector, step task#21, operation GetTrustedEntitySet, verdict mismatch (affected_count 3): identical diff (status expected 404 got 200; $.message, $.__type, $.type and $headers.x-amzn-errortype all missing with the same expected values).
  divergence_key: service=guardduty|GetTrustedEntitySet|status=404->200|keys=$.__type,$.message,$.type,$headers.x-amzn-errortype,status
  cluster members: guardduty-all-set-types-coexist-on-detector#task#21, guardduty-trusted-entity-set-lifecycle#task#6, guardduty-trustedentityset-lifecycle-with-metadata#task#6

Expected (AWS, after an accepted delete, either family):
  HTTP 404
  header x-amzn-errortype: ResourceNotFoundException
  body $.__type = 'ResourceNotFoundException', $.type = 'ResourceNotFoundException', $.message = 'The specified entity set does not exist.'
Actual (emulator): HTTP 200 with the entity set's success body; no error code, no error type header, no message.

Model evidence (services/service-com-amazonaws-guardduty-guarddutyapiservice/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json): GetThreatEntitySet errors = [BadRequestException 400, InternalServerErrorException 500]; GetTrustedEntitySet errors = [BadRequestException 400, InternalServerErrorException 500]; ResourceNotFoundException exists in the model (httpError 404, members Message jsonName 'message', Type jsonName 'type') and is bound by e.g. GetInvestigation. The recordings show the entity-set families answering that 404 shape, so treating the modeled errors list as the exhaustive envelope set is part of what produces this divergence.

Code evidence: services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/get_threat_entity_set.rs:208-247 - after `detector.settle_threat_entity_sets(now)` the handler's own comment states "A set whose delete has been ACCEPTED still has a record, and this read reports that deletion", and the `threat_entity_sets.get(...)` hit arm serializes that retained record as the 200 body; only the MISS arm (line 221) returns `crate::state::entity_set_not_found()`. services/service-com-amazonaws-guardduty-guarddutyapiservice/src/state/entity_sets.rs:103-105 shows that helper already builds the correct ResourceNotFoundException/404 envelope, so the defect is purely which arm the accepted-delete record lands in. The trusted-family read mirrors this.

## Steps to Reproduce
1. Boot the emulator and point a GuardDuty client at it.
2. detector_id = CreateDetector(Enable=true) (or reuse the account-singleton detector from ListDetectors).
3. Cause 1: CreateThreatEntitySet(DetectorId=detector_id, Name=<unique>, Format='TXT', Location='s3://<bucket>/<key>', Activate=true); capture ThreatEntitySetId. Call DeleteThreatEntitySet(DetectorId, ThreatEntitySetId) and let it be accepted. Then GET /detector/{DetectorId}/threatentityset/{ThreatEntitySetId}.
   Expected: HTTP 404, x-amzn-errortype: ResourceNotFoundException, body {"__type":"ResourceNotFoundException","type":"ResourceNotFoundException","message":"The specified entity set does not exist."}
   Observed: HTTP 200 with the entity set body (status DELETE_PENDING/DELETED), no error fields.
4. Cause 2: the same sequence with CreateTrustedEntitySet / DeleteTrustedEntitySet and GET /detector/{DetectorId}/trustedentityset/{TrustedEntitySetId}. Same expected 404 refusal; same observed 200.
5. Re-replay to confirm: guardduty-all-set-types-coexist-on-detector task#19 and task#21, plus the clustered steps guardduty-threatentityset-lifecycle-with-metadata#task#6, guardduty-trusted-entity-set-lifecycle#task#6 and guardduty-trustedentityset-lifecycle-with-metadata#task#6.
