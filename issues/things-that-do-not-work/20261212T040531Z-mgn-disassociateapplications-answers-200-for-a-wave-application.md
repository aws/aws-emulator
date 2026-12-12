Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn.archive-wave-with-active-application-rejected
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn.archive-wave-with-active-application-rejected|_refusal#29|AssertionError|raise AssertionError(f"the call was expected to be refused but it succeeded: {answer!r}")
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 5b9187f53c22543f1466fb651b95cc9a2b386b06

# mgn DisassociateApplications answers 200 for a (wave, application) pair that is not associated instead of 409 ConflictException

> _Note: this issue was identified against the code base at commit `5b9187f53c22543f1466fb651b95cc9a2b386b06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateApplications

## Description
One net-new root cause, grounded in behavioral check mgn.archive-wave-with-active-application-rejected.

Related open issue: 20261209T172621Z-mgn-conflict-and-validation-conditions-answered-as-success.md (its Cause 4 describes the same handler gap observed from the wire corpus). That issue is NOT marked as owning this behavioral check, so this finding is filed independently and grounded in the behavioral replay; a fixer closing the two together should re-replay both key sets.

Cause 1 of 1: DisassociateApplications accepts and succeeds on an unassociated pair.

AWS: Smithy (com.amazonaws.mgn#ApplicationMigrationService): DisassociateApplications -> @http POST /DisassociateApplications, success code 200 with an EMPTY output shape (DisassociateApplicationsResponse has no members); modeled errors are ConflictException (errorKind client, @httpError 409), ResourceNotFoundException (404) and UninitializedAccountException (400). Input members: waveID (required, pattern ^wave-[0-9a-zA-Z]{17}$) and applicationIDs (required, list, length 1..50). Recorded behavior: when the named application is not currently associated with the named wave, AWS refuses the call with HTTP 409, __type 'com.amazon.mgn#ConflictException', an x-amzn-errortype header naming ConflictException, 'errors' null, and a message whose FIXED text is 'Application ' + ' is not associated with wave ' + '.' with the two VARIABLE parts taken from the request: the applicationID from the request's applicationIDs member and the waveID from the request's waveID member — i.e. 'Application <applicationID> is not associated with wave <waveID>.' (the concrete app-/wave- ids in any single run only fill that template; they are not part of it).

Emulator: answers HTTP 200 with an empty JSON body ({}) and no error at all. The check reaches this state legitimately: it creates a wave and an application, associates them, disassociates them (so the pairing no longer exists), archives the wave, then unarchives it; a second DisassociateApplications for the same (waveID, applicationIDs) pair must then be refused with ConflictException, and the emulator instead reports success. Note the emulator DOES refuse the earlier disassociation attempt against the archived wave (ConflictException 'Cannot perform actions on an archived wave'), so the gap is specifically the missing association-state precondition, not a missing ConflictException serializer path.

Why: a client cannot distinguish a real disassociation from a no-op. Reconciliation logic that treats a 200 from DisassociateApplications as proof that a wave/application pairing existed and has now been removed silently accepts a membership that never existed, and its ConflictException handler (retry, re-read, surface to the operator) never runs. Idempotent-looking success also masks requests sent with the wrong wave id or the wrong application id.

Fix: the DisassociateApplications handler's validation against wave/application association state — before mutating, check each requested applicationID is currently associated with waveID and, if not, raise the modeled ConflictException (409) with the message template above, serialized with __type 'com.amazon.mgn#ConflictException', the x-amzn-errortype header and 'errors' null.

Traces: behavioral check mgn.archive-wave-with-active-application-rejected (assertion at the second DisassociateApplications refusal, after UnarchiveWave).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, check mgn.archive-wave-with-active-application-rejected [mismatch]:

  File "check_mgn_archive_wave_with_active_application_rejected.py", line 111, in run
    code, message = _refusal(lambda: mgn.disassociate_applications(waveID=wave_id, applicationIDs=[app_id]))
  File "check_mgn_archive_wave_with_active_application_rejected.py", line 39, in _refusal
    raise AssertionError(f"the call was expected to be refused but it succeeded: {answer!r}")
  AssertionError: the call was expected to be refused but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}, 'RetryAttempts': 0}}

Expected: ClientError with Error.Code 'ConflictException' (HTTP 409) and Error.Message of the form 'Application <applicationID> is not associated with wave <waveID>.' — fixed text 'Application ', ' is not associated with wave ', '.'; variable parts are the applicationID and waveID from the request.
Actual: HTTP 200, content-length 2 (body '{}'), no Error member, no x-amzn-errortype header.

The same check shows the preceding refusals are served correctly (ArchiveWave with an active application -> ConflictException; DisassociateApplications on the archived wave -> ConflictException 'Cannot perform actions on an archived wave'), so the emulator reached the final step with the pair genuinely unassociated.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. With an mgn client: CreateWave(name=<unique>) -> waveID; CreateApplication(name=<unique>) -> applicationID.
3. AssociateApplications(waveID, applicationIDs=[applicationID]); wait until ListWaves reports waveAggregatedStatus.totalApplications == 1.
4. DisassociateApplications(waveID, applicationIDs=[applicationID]); wait until totalApplications == 0.
5. ArchiveWave(waveID), then UnarchiveWave(waveID).
6. Call DisassociateApplications(waveID, applicationIDs=[applicationID]) again for the now-unassociated pair.
   Observed: HTTP 200 with body '{}'.
   Expected: HTTP 409 ConflictException, __type 'com.amazon.mgn#ConflictException', x-amzn-errortype header, errors null, message 'Application <applicationID> is not associated with wave <waveID>.'
7. Re-replay behavioral check mgn.archive-wave-with-active-application-rejected to confirm the fix.
