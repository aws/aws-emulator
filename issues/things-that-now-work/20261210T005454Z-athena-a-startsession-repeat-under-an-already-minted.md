Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.start-session-token-reuse-keeps-first-engine-and-outlives-session
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|StartSession|InvalidRequestException
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: e0b39d421e2619d67aa533ff68afd48d43166d3e

# athena: a StartSession repeat under an already-minted ClientRequestToken is refused 400 InvalidRequestException "Idempotent parameters do not match" when a parameter differs, instead of answering with the session the token already minted

> _Note: this issue was identified against the code base at commit `e0b39d421e2619d67aa533ff68afd48d43166d3e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSession

## Description
One root cause.

Cause 1 of 1: StartSession's ClientRequestToken replay compares the repeat's parameters against the stored session record and REFUSES the repeat when any of them differs, where the recording shows the repeat succeeding with the session the token already minted.
Failing check ids: athena.start-session-token-reuse-keeps-first-engine-and-outlives-session

AWS: Smithy (com.amazonaws.athena#StartSession) models ClientRequestToken as an IdempotencyToken (@length 32..128) and documents it as "A unique case-sensitive string used to ensure the request to create the session is idempotent (executes only once). If another StartSessionRequest is received, the same response is returned and another session is not created. If a parameter has changed, an error is returned." The modeled client errors are InvalidRequestException / ResourceNotFoundException / SessionAlreadyExistsException / TooManyRequestsException, all HTTP 400. Recorded behavior, which is the authority here, is narrower than that prose: a second StartSession carrying the FIRST request's ClientRequestToken into the same Spark workgroup is answered HTTP 200 with the first execution's SessionId and a SessionState, and the session keeps the EngineConfiguration of the FIRST request — the repeat is answered with the already-minted session even though its EngineConfiguration differs (MaxConcurrentDpus changed), and (recorded behavior only, not reached in this replay) also after that session has been terminated. In other words a differing EngineConfiguration on a token replay does not make the call a refusal on the recorded service; the token replay is answered with the first session.

Emulator: the second StartSession — same WorkGroup, same ClientRequestToken, EngineConfiguration differing only in MaxConcurrentDpus (1/3/1 instead of 1/2/1) — is refused HTTP 400 InvalidRequestException with message "Idempotent parameters do not match" (botocore: `An error occurred (InvalidRequestException) when calling the StartSession operation: Idempotent parameters do not match`). The whole fixed text of that message is emulator-authored; the recorded service serves no refusal at all for this request, so there is no variable part to fill. The handler builds the candidate record from the request (including engine_configuration, monitoring_configuration, requested_execution_role, resolved configuration, copy_work_group_tags and tags) and then refuses the replay unless `SessionRecord::same_parameters` holds over all of it, so any difference at all in the repeat — not just a difference in what the session would RUN — turns an idempotent retry into a 400.

Why: a client that retries StartSession with the token it already used (the normal SDK/idempotency pattern, including a retry after a changed or re-derived EngineConfiguration, and a retry after the first session has ended) gets a hard 400 instead of the existing SessionId. Such a client cannot recover the session it already started: it sees a client-fault error for a request the real service accepts, and it cannot distinguish it from a genuinely malformed start. Every later assertion of the token-reuse contract (the session keeping the FIRST EngineConfiguration on GetSession, ListSessions showing only the first session, and the token outliving a TERMINATED session) is unreachable because the replay dies on this refusal.

Fix: StartSession's idempotency handling — the token-replay branch in the operation's handler and the record comparison it calls (`SessionRecord::same_parameters`). The replay must resolve the token to the already-minted session and answer 200 with that session's SessionId and its current state, rather than refusing on a parameter difference; the stored session must keep the first request's EngineConfiguration. Nothing in the request's own validation needs to change.

Traces: athena.start-session-token-reuse-keeps-first-engine-and-outlives-session (failed at the second StartSession, check line 374). Handler and comparison live in services/service-com-amazonaws-athena-amazonathena/src/ops/start_session.rs lines 357-371 (`if !minted.same_parameters(&record) { return Err(invalid_request(crate::state::IDEMPOTENT_PARAMETERS_DO_NOT_MATCH)) }`).

## Evidence
Check: athena.start-session-token-reuse-keeps-first-engine-and-outlives-session

Sequence: CreateWorkGroup (EngineVersion.SelectedEngineVersion = "PySpark engine version 3", ExecutionRole = a freshly created role, ResultConfiguration.OutputLocation = s3://<bucket>/out/) -> StartSession(WorkGroup=<wg>, EngineConfiguration={CoordinatorDpuSize:1, MaxConcurrentDpus:2, DefaultExecutorDpuSize:1}, ClientRequestToken=<32-hex token>) -> 200, SessionId is a UUID, State is set -> StartSession(WorkGroup=<wg>, ClientRequestToken=<same token>, EngineConfiguration={CoordinatorDpuSize:1, MaxConcurrentDpus:3, DefaultExecutorDpuSize:1}).

Expected (recorded AWS): HTTP 200, SessionId == the first call's SessionId, State a non-empty SessionState string; GetSession then reports the FIRST request's EngineConfiguration.

Actual (emulator): HTTP 400
  botocore.errorfactory.InvalidRequestException: An error occurred (InvalidRequestException) when calling the StartSession operation: Idempotent parameters do not match

The replay aborts there, so the check's remaining assertions (engine kept, ListSessions == [first session], token replay after TerminateSession) never ran.

## Steps to Reproduce
1. Create a Spark workgroup: athena CreateWorkGroup with Configuration.EngineVersion.SelectedEngineVersion = "PySpark engine version 3", an ExecutionRole trusting athena.amazonaws.com, and ResultConfiguration.OutputLocation pointing at an existing bucket.
2. token = 32 hex chars. Call StartSession(WorkGroup=<wg>, EngineConfiguration={"CoordinatorDpuSize":1,"MaxConcurrentDpus":2,"DefaultExecutorDpuSize":1}, ClientRequestToken=token). Note the returned SessionId.
3. Call StartSession again with the SAME WorkGroup and the SAME ClientRequestToken but EngineConfiguration MaxConcurrentDpus=3.
4. Observe HTTP 400 InvalidRequestException "Idempotent parameters do not match". Expected: HTTP 200 whose SessionId equals step 2's SessionId, with GetSession still reporting MaxConcurrentDpus=2.
5. (Also recorded, blocked by step 4:) TerminateSession on that SessionId, wait for TERMINATED, then repeat StartSession with the same token and the original EngineConfiguration — AWS still answers with the first SessionId.
