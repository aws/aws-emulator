Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op|_until_terminal#30|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: f50f306eace7d82274e72e39d30c76b6724cc20b

# databrew: a profile job's run is still only observable as STARTING — StartJobRun performs the whole run on the request path and the terminal state/profile artifact are never served inside a polling client's window

> _Note: this issue was identified against the code base at commit `f50f306eace7d82274e72e39d30c76b6724cc20b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Cause 1 of 1: the profile-job data-plane round trip is still not demonstrable. The check starts a profile job run, then polls DescribeJobRun for a terminal state; the only observation it obtains is State='STARTING', and no terminal state, no Outputs entry and no profile document in Amazon S3 are ever served. Failing check: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op.

Note: the previously resolved issue 20261207T231539Z-databrew-a-profile-job-s-run-is-never.md claimed this check; its fix (a chosen 3 s completion-due span) left the check failing with the identical symptom, so the behaviour it claimed to deliver — a run whose terminal state and profile artifact a polling client can actually reach — is still not served. This is not a refusal (DescribeJobRun answers 200), so it is filed as a divergence rather than as a reopened refusal.

AWS: Smithy: StartJobRun — "Runs a DataBrew job"; input Name (JobName, len 1..240, required); output RunId (JobRunId, len 1..255, required). The start ADMITS the run and answers the RunId promptly; the run itself proceeds out-of-band, moving through the modelled JobRunState values (STARTING, RUNNING, STOPPING, STOPPED, SUCCEEDED, FAILED, TIMEOUT). A client polls DescribeJobRun(Name, RunId) and, for a small CSV input, reaches State='SUCCEEDED' within seconds-to-minutes, with RunId echoing the started id, JobName/DatasetName naming the job and its dataset, CompletedOn set ("The date and time when the job completed processing") and exactly one Outputs entry ("One or more output artifacts from a job run") whose Location.Bucket is the job's output bucket and whose Location.Key is a .json object under the job's configured output prefix; GetObject of that key returns the profile document whose statistics describe the input rows. Recorded behaviour only for the document's field names and the per-column statistics the check reads (jobName, jobRunId, sampleSize, duplicateRowsCount, and per column type/min/max/sum/missingValuesCount/distinctValuesCount/uniqueValuesCount).

Emulator: DescribeJobRun immediately after StartJobRun answers State='STARTING' (a correct non-terminal state in itself), and the replay never observes any later state: the assertion fires as `run of <job> still 'STARTING' after 0s`, i.e. the client's whole remaining wall clock had already been consumed by the calls that precede the poll loop, so a second read was never affordable. Everything past that point — SUCCEEDED, the single Outputs entry in the job's bucket, the .json key under the output prefix, the profile document's contents, StopJobRun on a finished run being a no-op that does not move CompletedOn, and StopJobRun echoing an unknown run id while adding no run — is therefore not served by this emulator in any observable way.

Hypothesis (neither the model nor the recording states this; read off the checkout): StartJobRun does the run's entire WORK on the request path before it answers — the dataset read, the profiling and the S3 write are awaited before the RunId is returned (services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs, the `job_execution::perform(...).await` before `Ok(StartJobRunOutput { run_id })`) — while the run's VISIBLE move out of STARTING is deferred to a clock-driven lazy advance materialised only by a later read (src/state.rs: RUN_RUNNING_DUE_AFTER, RUN_COMPLETE_DUE_AFTER, JobRunRecord::advance_to). The result is the inverse of AWS's shape: the start pays the run's full latency (plus whatever the preceding setup calls cost — CreateBucket/PutObject, CreateRole/PutRolePolicy, CreateDataset, and CreateProfileJob, which resolves and re-validates the role's trust on its own request path), yet the state a client reads afterwards is still non-terminal and requires further reads the client's budget may no longer allow.

Why: a client that starts a profile job and polls DescribeJobRun to decide it is done — the normal DataBrew data-plane pattern, and exactly what an SDK waiter does — never observes a terminal state here, so it never learns where the profile document was written and never reads the statistics. The entire purpose of a profile run (the artifact in S3 and the Outputs that point at it) is unreachable, and a StopJobRun the client issues believing the run is in flight is sent against a run whose work the emulator already completed.

Fix: StartJobRun's handler together with the run lifecycle in the DataBrew state — the start should admit the run and answer promptly without awaiting the run's work, and DescribeJobRun/ListJobRuns should report the run's progression to a terminal state (with CompletedOn and the written Outputs) within a bound a polling client can meet, without the transition depending on an extra read to be materialised.

Traces: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op.

## Evidence
Expected (AWS): StartJobRun(Name=<profile job>) returns a RunId promptly; polling DescribeJobRun(Name=<job>, RunId=<id>) reaches State='SUCCEEDED' with RunId=<id>, JobName=<job>, DatasetName=<dataset>, CompletedOn set and exactly one Outputs entry whose Location.Bucket is the job's bucket and whose Location.Key is a .json object under the job's output prefix; GetObject of that key returns the profile document (jobName, jobRunId, sampleSize, duplicateRowsCount, per-column statistics).

Actual (emulator, replay of databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op):
  File "check_databrew_profile_job_run_statistics_land_in_s3_and_stop_after_finish_is_a_no_op.py", line 182, in run
    finished = _until_terminal(ctx, db, job, run_id, _RUN_BUDGET_S)
  File "check_databrew_profile_job_run_statistics_land_in_s3_and_stop_after_finish_is_a_no_op.py", line 58, in _until_terminal
    raise AssertionError(
  AssertionError: run of sim2real-behav-dbprofile-job-66126ea56077 still 'STARTING' after 0s
The job name in that line is this run's generated name and is not part of the requirement; the requirement at issue is that the run is observed ONLY in 'STARTING' and no terminal state, no Outputs entry and no profile object are ever served. The polling helper's window had already collapsed to 0 s (it is the check's remaining wall clock minus a 60 s reserve), i.e. the calls preceding the poll consumed the client's whole budget.

Checkout references for the hypothesis: services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs lines 232-269 (the run's work is performed and awaited, and its outcome recorded, before the RunId is answered); services/service-com-amazonaws-databrew-awsgluedatabrew/src/state.rs lines 646-690 (RUN_RUNNING_DUE_AFTER = 300 ms, RUN_COMPLETE_DUE_AFTER = 3 s, materialised lazily by JobRunRecord::advance_to on a read); services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/create_profile_job.rs line 202 (the role's assumability is resolved on CreateProfileJob's request path).

Prior claim: 20261207T231539Z-databrew-a-profile-job-s-run-is-never.md (resolved) described this same symptom; after its fix the replay reproduces it verbatim.

## Steps to Reproduce
1. s3 CreateBucket, then PutObject a 4-row CSV at incoming/inventory.csv (columns sku,qty,colour, with one empty qty cell and one empty colour cell).
2. iam CreateRole trusting databrew.amazonaws.com and PutRolePolicy granting s3 read/write on that bucket.
3. databrew CreateDataset(Name=<ds>, Format='CSV', FormatOptions={Csv:{Delimiter:',',HeaderRow:true}}, Input={S3InputDefinition:{Bucket:<bucket>,Key:'incoming/inventory.csv'}}).
4. databrew CreateProfileJob(Name=<job>, DatasetName=<ds>, RoleArn=<role>, LogSubscription='DISABLE', OutputLocation={Bucket:<bucket>,Key:'profiles/'}). Note how long this call takes to answer.
5. Time the call run_id = databrew StartJobRun(Name=<job>)['RunId']: AWS answers promptly, before the run's work is done.
6. Poll databrew DescribeJobRun(Name=<job>, RunId=run_id) and record when State first becomes one of SUCCEEDED/FAILED/TIMEOUT/STOPPED and whether CompletedOn and exactly one Outputs entry (Location.Bucket=<bucket>, Location.Key a .json object under 'profiles/') are then populated. Observed: only 'STARTING' is ever observed; expected: a terminal 'SUCCEEDED' with the output artifact, readable with s3 GetObject.
7. Replay databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op to confirm.
