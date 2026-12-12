Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: databrew.start-job-run-rejects-second-run-while-first-is-active databrew.start-job-run-while-its-run-is-in-flight-rejected databrew.start-job-run-while-run-active-rejected
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew.start-job-run-rejects-second-run-while-first-is-active|_rejection#19|AssertionError|raise AssertionError(f"expected a refusal, the call returned {out!r}")
Issue-Key: databrew.start-job-run-while-its-run-is-in-flight-rejected|_refusal#28|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {result!r}")
Issue-Key: databrew.start-job-run-while-run-active-rejected|_refusal#20|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Commit: 0d3c343d1e7356f9899ac24e3b9751fc389ba6d9

# databrew: StartJobRun never refuses a concurrent second start with ConflictException "Job is already running." — the run is already terminal before the first StartJobRun answers

> _Note: this issue was identified against the code base at commit `0d3c343d1e7356f9899ac24e3b9751fc389ba6d9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
One root cause, grounded in three failing behavioral checks.

NOTE ON EXISTING ISSUES: the open issue 20261209T114238Z-databrew-startjobrun-never-refuses-a-second-start-with.md describes the same family of symptom, and the open issues 20261206T123943Z-databrew-listjobruns-not-found-refusal-words-the-missing.md and 20261206T160002Z-databrew-stopjobrun-s-missing-job-refusal-words-the.md cover unrelated not-found message wording for ListJobRuns/StopJobRun. The suite did not report any of the three checks below as OWNED by or ALREADY FILED, so they are filed here and those issues are named for cross-reference rather than assumed to cover them.

Cause 1 of 1: StartJobRun on a job that already has a run in flight is ACCEPTED (HTTP 200, a fresh RunId) instead of being refused HTTP 409 / ConflictException / "Job is already running.", and the job records a second run.
Failing check ids: databrew.start-job-run-rejects-second-run-while-first-is-active, databrew.start-job-run-while-its-run-is-in-flight-rejected, databrew.start-job-run-while-run-active-rejected

AWS: Smithy (service-com-amazonaws-databrew-awsgluedatabrew) models StartJobRun as POST /jobs/{Name}/startJobRun, success code 200, output member RunId @required (JobRunId, @length 1..255), input Name @required @httpLabel (JobName, @length 1..240). Its modeled errors are ConflictException (@httpError 409), ResourceNotFoundException (404), ServiceQuotaExceededException (402) and ValidationException (400). A DataBrew job runs at most one run at a time: while a run of that job is in a non-terminal JobRunState (STARTING / RUNNING / STOPPING), a further StartJobRun on the same job is refused with HTTP 409, error code ConflictException, and the message "Job is already running." — a sentence that is entirely fixed text with NO variable part: it echoes neither the job name nor the run id. The refused call mints and records nothing, so ListJobRuns(Name=<job>) still reports exactly the one run that was started. Once that run reaches a terminal state (SUCCEEDED, FAILED, TIMEOUT, STOPPED), the identical StartJobRun is admitted and returns a new RunId. Because a real run takes time, this busy window is observable to the very client that started the run: the StartJobRun that returns the RunId returns while the run is still STARTING/RUNNING. (The emulator's own databrew state module already carries this exact wording as its job-already-running message constant, so the required text is not in dispute — only its reachability.)

Emulator: the second StartJobRun answers HTTP 200 with a brand-new RunId. Replay: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '79', ...}}, 'RunId': 'db_<64 hex>'} where AWS answers 409 with Error.Code "ConflictException" and Error.Message "Job is already running.". The conflict branch exists in the StartJobRun handler (it refuses when the state store's in-flight-run lookup finds a non-terminal run for the job) but it is unreachable: the same handler performs the run's work inline and records the run's terminal outcome BEFORE it returns the RunId. By the time the first StartJobRun answers, that run is already SUCCEEDED/FAILED/TIMEOUT, the in-flight lookup returns nothing, and every later start is admitted. There is therefore no client-observable interval in which a job has a run in flight, and the job's one-run-at-a-time invariant is undecidable in either direction. The emulator also records the extra run, so ListJobRuns reports two runs where AWS reports one.

Why: an entire negative class disappears. The documented way to serialise DataBrew runs is to call StartJobRun, catch ConflictException and back off — exactly what these checks implement around code == "ConflictException". Against the emulator that refusal never arrives, so schedulers, retry wrappers and idempotency guards built on the 409 silently double-run jobs, duplicating profile/recipe output objects under the same output location and inflating ListJobRuns. Conversely, a client that polls DescribeJobRun to watch STARTING -> RUNNING -> SUCCEEDED only ever observes the terminal state, so progress reporting and "wait until done" helpers cannot be exercised at all. Any test asserting the busy refusal passes against AWS and fails against the emulator.

Fix: the StartJobRun handler in the databrew service crate (its ops module for StartJobRun) must leave an admitted run in a non-terminal state when it answers, so the job's single-run-at-a-time rule is decidable by a client: the run's execution and its terminal transition must not both complete on the request path ahead of the response, and the in-flight window must be derived from the run record in the crate's state store rather than collapsed to zero. With that window restored, the existing refusal path (409, ConflictException, the fixed message "Job is already running.", minting and recording nothing) is already correct and needs no change.

Traces: databrew.start-job-run-rejects-second-run-while-first-is-active, databrew.start-job-run-while-its-run-is-in-flight-rejected, databrew.start-job-run-while-run-active-rejected. The run ids and dates quoted in the evidence are per-run values that fill the response, not part of the requirement.

## Evidence
Suite: 15/26 passed (57.7%). Per-service: databrew 15/19 (79%), 4 failed — one of them (databrew.profile-job-run-past-its-timeout-ends-timeout) is OWNED by an existing ListJobRuns-wording issue and is skipped here.

[mismatch] databrew.start-job-run-rejects-second-run-while-first-is-active
  Setup: bucket + CSV + IAM role + dataset + PROFILE job; check constant _BUSY = ("ConflictException", "Job is already running.")
  first = StartJobRun(Name=<job>) -> 200, RunId validated as 1..255 chars
  then  StartJobRun(Name=<job>) with that run not yet observed to end
  Expected (AWS): HTTP 409, (Error.Code, Error.Message) == ("ConflictException", "Job is already running.")
  Actual (emulator): AssertionError: expected a refusal, the call returned {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '79', 'date': '...'}, 'RetryAttempts': 0}, 'RunId': 'db_544ebc133acf039186a9abab603c0278cba61885593c1a4ffd17d45eb515c984'}

[mismatch] databrew.start-job-run-while-its-run-is-in-flight-rejected
  assert got == ("ConflictException", "Job is already running.")
  Actual: AssertionError: expected a refusal, but the call was accepted: {... 'HTTPStatusCode': 200 ..., 'RunId': 'db_089cd2593c6ea1a1d5043fdba1bd51a65acdd77547314ccebde445568eac2bc1'}

[mismatch] databrew.start-job-run-while-run-active-rejected
  assert got == ("ConflictException", "Job is already running."), f"a second StartJobRun on a job with an active run answered {got!r}"
  Actual: AssertionError: the call was expected to be refused but returned {... 'HTTPStatusCode': 200 ..., 'RunId': 'db_0816bf78b52097a8c7eb22f77df0fbc8743a0fd8baa6e2b224510e5cbbc7995d'}
  The checks then assert ListJobRuns(Name=<job>) reports exactly the first run id; that assertion is unreachable because the emulator recorded the second run.

Message anatomy: the whole message "Job is already running." is fixed text — this error class has no variable part (no job name, no run id). Required status: HTTP 409 (Smithy StartJobRun errors include ConflictException @httpError 409). Required error code: ConflictException.

Smithy cited: StartJobRun POST /jobs/{Name}/startJobRun, 200, output RunId @required @length(1,255); errors {ConflictException 409, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ValidationException 400}.

## Steps to Reproduce
1. s3.CreateBucket, s3.PutObject a small CSV, iam.CreateRole assumable by databrew.amazonaws.com with s3:GetObject/PutObject/ListBucket on that bucket.
2. databrew.CreateDataset(Name=<ds>, Input.S3InputDefinition={Bucket:<b>, Key:<k>}).
3. databrew.CreateProfileJob(Name=<job>, DatasetName=<ds>, RoleArn=<role>, OutputLocation={Bucket:<b>, Key:<prefix>})  (a recipe job via CreateRecipeJob reproduces it identically).
4. first = databrew.StartJobRun(Name=<job>)["RunId"] -> HTTP 200.
5. Immediately call databrew.StartJobRun(Name=<job>) again, without waiting and without stopping the first run.
   Expected: HTTP 409, Error.Code "ConflictException", Error.Message "Job is already running.", and no new run recorded.
   Actual: HTTP 200 with a second, different RunId.
6. databrew.ListJobRuns(Name=<job>) across all pages: AWS reports exactly the one run id from step 4; the emulator reports two.
7. Also observable: databrew.DescribeJobRun(Name=<job>, RunId=first) never reports a non-terminal State (STARTING/RUNNING) — it is already terminal by the time step 4 returns.
