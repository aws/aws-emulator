Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-data-automation.ingestion-job-client-token-reused-with-new-payload-rejected bedrock-data-automation.ingestion-job-on-deleting-library-conflict-rejected
Issue-Shape-Id: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Key: bedrock-data-automation.ingestion-job-client-token-reused-with-new-payload-rejected|_refused#23|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: bedrock-data-automation.ingestion-job-on-deleting-library-conflict-rejected|_refused#24|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Trace-Services: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: 042d0a2e8c8813f72afb792b3b151d51953cf159

# InvokeDataAutomationLibraryIngestionJob accepts two submissions AWS refuses: a clientToken replayed with different parameters, and a job on a DELETING library

> _Note: this issue was identified against the code base at commit `042d0a2e8c8813f72afb792b3b151d51953cf159`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeDataAutomationLibraryIngestionJob

## Description
This issue bundles TWO causes in which bedrock-data-automation's InvokeDataAutomationLibraryIngestionJob returns 201 Created for a submission AWS refuses with a modelled 4xx error. A fixer must close BOTH causes before submitting.

Cause 1 of 2 — an `@idempotencyToken` already used for one ingestion job is silently replayed for a DIFFERENT payload instead of being refused (failing check: bedrock-data-automation.ingestion-job-client-token-reused-with-new-payload-rejected).
AWS: Smithy (com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService): InvokeDataAutomationLibraryIngestionJob.clientToken -> ClientToken, @idempotencyToken, @length min 33 max 256, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$; the operation models ValidationException (httpError 400). An idempotency token is scoped to the request it first accepted: replaying it with the SAME parameters answers about the first job, but replaying it with DIFFERENT parameters is an input fault and is refused with HTTP 400, error code ValidationException and the message "ClientToken already sent with different parameters." (recorded behavior for this error class). The whole sentence is fixed text — no part of it is interpolated from the request. Nothing of the refused submission is stored: a subsequent GetDataAutomationLibraryEntity for the entityId the refused payload named answers 404 ResourceNotFoundException with "The specified entity ID and entity type is not found.", and the library lists only the accepted job(s).
Emulator: the token replay path (services/service-com-amazonaws-bedrockdataautomation-amazonbedrockkeystonebuildtimeservice/src/ops/invoke_data_automation_library_ingestion_job.rs:354-362) looks the token up in `store.ingestion_job_idempotency`, resolves the job it maps to, and returns 201 with that stored jobArn — it compares NOTHING about the current request against the parameters the first call carried. The replay with a different entityId/phrases payload therefore succeeds (observed: HTTP 201, body {"jobArn": "arn:aws:bedrock:<region>:<account>:data-automation-library-ingestion-job/<id>"}) where AWS answers 400 ValidationException.
Why: a client that relies on AWS's idempotency contract gets the opposite of safety. A caller that accidentally reuses a token for a new payload — a retry loop that mutates its request, a token held in a wrapper across calls — is told its new ingestion was accepted and handed a jobArn, then polls that job to COMPLETED and concludes the new entities were ingested. They never were: the job is the FIRST submission's job. AWS would have surfaced the programming error at the call. The divergence is a silent data-loss hazard, not just a wrong status code.
Fix: InvokeDataAutomationLibraryIngestionJob's handler, in the idempotency-replay branch — the store must record a fingerprint of the accepted request's idempotency-relevant parameters (libraryArn, entityType, operationType, inputConfiguration, outputConfiguration, notificationConfiguration) alongside the token in `ingestion_job_idempotency`, and the replay branch must compare the incoming request against it: identical -> answer with the stored jobArn as today; different -> raise ValidationException with the fixed sentence above and mint/store nothing.
Traces: bedrock-data-automation.ingestion-job-client-token-reused-with-new-payload-rejected.

Cause 2 of 2 — a library whose delete is under way (status DELETING) still accepts new ingestion jobs instead of refusing them as a conflict (failing check: bedrock-data-automation.ingestion-job-on-deleting-library-conflict-rejected).
AWS: Smithy: InvokeDataAutomationLibraryIngestionJob models ConflictException (httpError 409) and ResourceNotFoundException (httpError 404); DeleteDataAutomationLibrary returns `status` of DataAutomationLibraryStatus and a delete answers status DELETING. Ingestion is only admitted into a library in ACTIVE status: while the library reads back DELETING, a new submission is refused with HTTP 409, error code ConflictException and the message "Library is not in ACTIVE status." (recorded behavior for this error class; the whole sentence is fixed text). Nothing of the refused submission is stored — the refused entityId is not resolvable (404 ResourceNotFoundException, "The specified entity ID and entity type is not found.") and ListDataAutomationLibraryIngestionJobs still lists only the job accepted while the library was ACTIVE. Once the delete completes the same request is refused 404 ResourceNotFoundException with the library-not-found sentence (which the emulator already produces).
Emulator: the handler's only library pre-condition is existence — it settles due deletions and then tests `store.libraries.contains_key(&input.library_arn)` (same file, :208-225), so a library record that is present but in DELETING passes the check. The submission runs to the insert at :407 and answers HTTP 201 with a new jobArn (observed: 201, {"jobArn": "arn:aws:bedrock:<region>:<account>:data-automation-library-ingestion-job/<id>"}), and that job is then listed under a library that is being torn down. No status gate exists anywhere on this path.
Why: the terminal state of a resource is a contract a client depends on. A caller that submits into a library it is concurrently deleting is told the ingestion was accepted, gets a jobArn it can poll, and sees the job and its entities vanish with the library instead of being told at submit time that the library can no longer be written to. Error-handling code written for AWS catches ConflictException to back off or re-create the library; against the emulator that branch never runs, and the 4xx subclass used for retry classification and alarms differs. It also lets state be minted against a resource mid-removal, which is the window the related open issue 20261229T001606Z-bedrock-data-automation-invokedataautomationlibraryingestionjob-wrong-behavior--r3.md describes from the other side (that issue is about the missing re-check across the await and does NOT cover the missing ACTIVE-status gate reported here).
Why both are one operation's admission logic: both causes are pre-conditions this handler never evaluates before minting a job.
Fix: InvokeDataAutomationLibraryIngestionJob's handler validation — in the library-resolution critical section, read the resolved library's status and, when it is anything other than ACTIVE, raise ConflictException with the fixed sentence above before any ARN is minted or any record inserted; keep the existing 404 for an ARN the store holds no library under.
Traces: bedrock-data-automation.ingestion-job-on-deleting-library-conflict-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 52/54 passed; both failures are mismatches under service heading `### bedrock-data-automation`, both on InvokeDataAutomationLibraryIngestionJob.

Cause 1 — check bedrock-data-automation.ingestion-job-client-token-reused-with-new-payload-rejected:
  Expected: the second submit (same clientToken, different entityId and phrases) is refused with (400, "ValidationException", "ClientToken already sent with different parameters."), and GetDataAutomationLibraryEntity for the refused entityId answers (404, "ResourceNotFoundException", "The specified entity ID and entity type is not found.").
  Actual: the second submit SUCCEEDED — HTTPStatusCode 201 with body {'jobArn': 'arn:aws:bedrock:us-west-2:000000000000:data-automation-library-ingestion-job/11f8884f-0000000000000001'} (the ARN of the FIRST submission's job; the ids/account/region shown are this run's values, not part of the requirement). The check's `_refused` helper raised: AssertionError: the call was expected to be refused but returned {...}.

Cause 2 — check bedrock-data-automation.ingestion-job-on-deleting-library-conflict-rejected:
  Setup verified by the check itself: DeleteDataAutomationLibrary answered status 'DELETING' and GetDataAutomationLibrary read the library back as 'DELETING'.
  Expected: a submit against that DELETING library is refused with (409, "ConflictException", "Library is not in ACTIVE status."), the refused entityId is not found (404/ResourceNotFoundException), and ListDataAutomationLibraryIngestionJobs still lists only the job accepted while ACTIVE.
  Actual: the submit SUCCEEDED — HTTPStatusCode 201 with body {'jobArn': 'arn:aws:bedrock:us-west-2:000000000000:data-automation-library-ingestion-job/27eefa33-0000000000000002'} (a second, newly minted job; per-run id values). The check's `_refused` helper raised: AssertionError: the call was expected to be refused but returned {...}.

Code: services/service-com-amazonaws-bedrockdataautomation-amazonbedrockkeystonebuildtimeservice/src/ops/invoke_data_automation_library_ingestion_job.rs — library pre-condition is existence only at lines 208-225 (`store.libraries.contains_key(...)`, no status read); idempotency replay compares only the token at lines 354-362; the insert that both causes reach is at line 407.

## Steps to Reproduce
Cause 1 (clientToken replayed with different parameters):
1. CreateDataAutomationLibrary -> libraryArn; create an S3 bucket for outputConfiguration.s3Uri.
2. InvokeDataAutomationLibraryIngestionJob with clientToken=T, entityType=VOCABULARY, operationType=UPSERT, inlinePayload upserting entityId A with phrases ["thermocouple"]. Poll to COMPLETED.
3. Call InvokeDataAutomationLibraryIngestionJob AGAIN with the same clientToken=T but a different payload (entityId B, phrases ["pyrometer"]).
4. Observe HTTP 201 and a jobArn (the first job's ARN) instead of HTTP 400 / ValidationException / "ClientToken already sent with different parameters."
5. Replay check bedrock-data-automation.ingestion-job-client-token-reused-with-new-payload-rejected to confirm.

Cause 2 (job on a DELETING library):
1. CreateDataAutomationLibrary -> libraryArn; create an S3 bucket for outputConfiguration.s3Uri.
2. Submit one ingestion job while the library is ACTIVE and let it reach COMPLETED (positive control).
3. DeleteDataAutomationLibrary(libraryArn) — it answers status DELETING; GetDataAutomationLibrary reads back status DELETING.
4. While the library still reads DELETING, call InvokeDataAutomationLibraryIngestionJob against it with a new entityId.
5. Observe HTTP 201 and a newly minted jobArn instead of HTTP 409 / ConflictException / "Library is not in ACTIVE status."; ListDataAutomationLibraryIngestionJobs then lists two jobs where AWS lists only the accepted one.
6. Replay check bedrock-data-automation.ingestion-job-on-deleting-library-conflict-rejected to confirm.
