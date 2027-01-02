Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-serverless.job-run-id-scoped-to-its-application-rejected
Issue-Shape-Id: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Key: emr-serverless.job-run-id-scoped-to-its-application-rejected|_wait#25|AssertionError|raise AssertionError(f"{what} not reached within {budget:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: fc87b21be7e303ac6c850025cb5b50e37791827f

# EMR Serverless: a single job run on an autoStart application parks in QUEUED ('waiting for capacity') and never advances to a terminal state

> _Note: this issue was identified against the code base at commit `fc87b21be7e303ac6c850025cb5b50e37791827f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobRun

## Description
One cause.

Related open issues that do NOT cover this one: 20261022T154846Z-emr-serverless-job-runs-are-recorded-but-never-executed.md, 20261024T013257Z-emr-serverless-job-runs-never-execute-the-submitted.md and 20261026T072046Z-emr-serverless-startjobrun-s-accepted-run-terminates-failed.md all describe a run that DOES settle terminally (FAILED, without executing the workload); 20261130T134035Z-emr-serverless-a-job-run-submitted-alongside-another.md describes a run parked in the ENTRY state SUBMITTED only when a SECOND run of the same application is in flight. Here exactly ONE run exists on the application and it is parked in QUEUED with stateDetails 'Job run queued, waiting for capacity.', i.e. the lifecycle advanced the run out of SUBMITTED and then stopped. None of those issues carries this check's replay key, and the replay report did not mark this check as owned.

Cause 1 of 1: a single sparkSubmit job run started on an EMR Serverless application that is in state CREATED with autoStartConfiguration.enabled=true and maximumCapacity 8vCPU/32GB is read back by GetJobRun as state 'QUEUED' with stateDetails 'Job run queued, waiting for capacity.' and never leaves that state — no PENDING/SCHEDULED/RUNNING transition and no terminal SUCCESS/FAILED/CANCELLED is ever observed, even though jobRun.updatedAt keeps being refreshed. Failing check: emr-serverless.job-run-id-scoped-to-its-application-rejected

AWS: Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json (com.amazonaws.emrserverless#AwsToledoWebService). com.amazonaws.emrserverless#JobRunState enumerates SUBMITTED, PENDING, SCHEDULED, RUNNING, SUCCESS, FAILED, CANCELLING, CANCELLED, QUEUED; com.amazonaws.emrserverless#JobRun marks `state` -> JobRunState, `stateDetails` -> String256 and `updatedAt` @required, i.e. the state is expected to move and be re-reported. QUEUED is a transient capacity state: on AWS a run is queued only while the application has no room for it, and an application whose autoStart is enabled is started on submission, so a lone run requesting one 1-core/2g driver and one 1-core/2g executor against an 8vCPU/32GB maximumCapacity is placed immediately and settles terminally — SUCCESS for the SparkPi example whose entryPoint and entryPointArguments resolve. Recorded behavior only for the pace of the intermediate transitions and the exact stateDetails wording.
Emulator: GetJobRun(applicationId, jobRunId) answers 200 with jobRun.state == 'QUEUED' and jobRun.stateDetails == 'Job run queued, waiting for capacity.' on every poll for the whole wait budget; createdAt and updatedAt differ (the run was re-touched) but the state never changes. StartJobRun answered 200 with a jobRunId, so nothing in the control-plane response signals that the run will never be scheduled. Hypothesis: the lifecycle treats the application's capacity as unavailable until the application reaches STARTED, and a CREATED application with autoStartConfiguration.enabled=true is never auto-started by the arrival of a job run, so the run's capacity predicate is never satisfied and it is left parked in QUEUED.
Why: the normal EMR Serverless usage — create an application with autoStart enabled, submit one run, poll for the outcome — hangs forever with no error and no timeout to branch on. A poller waiting for a terminal JobRunState, a Step Functions .sync task, an Airflow sensor or a shell driver all block to their own deadline and report a timeout instead of the run's verdict, and every assertion keyed on a settled run (terminal state, stateDetails, the run's S3/Glue side effects, ListJobRuns filtered by state) is unreachable. In this check it also hides the run-scoping behaviour under test: because the run never ends, the suite cannot confirm that a cancel refused under a foreign applicationId left the run running and that it still ended SUCCESS.
Fix: the job-run scheduler / lifecycle state machine in the emr-serverless ops/state layer that advances a run behind StartJobRun and is read by GetJobRun and ListJobRuns — submitting a run to an application whose autoStartConfiguration.enabled is true must start that application and admit the run, and any run whose requested driver/executor capacity fits the application's maximumCapacity must leave QUEUED and be advanced to a terminal state rather than parked indefinitely; the application-state side of the same path (CREATED -> STARTING -> STARTED on submission) belongs in the application lifecycle handler.
Traces: emr-serverless.job-run-id-scoped-to-its-application-rejected (AssertionError raised in the check's `_wait` helper at line 52 while polling for an ended job run from line 185).

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout: 61/77 passed (79.2%), 11 mismatched, 5 errored. Per-service: emr-serverless 56/62 (90%), 6 failed — the other five emr-serverless failures and all failures of athena__emr-serverless__glue__s3, cloudformation__emr-serverless, ec2__emr-serverless and emr-serverless__glue are OWNED by open issues and are not part of this issue.

[mismatch] emr-serverless.job-run-id-scoped-to-its-application-rejected
  check_emr_serverless_job_run_id_scoped_to_its_application_rejected.py line 185:
    final = _wait(ctx, lambda: emrs.get_job_run(applicationId=owner, jobRunId=run_id)["jobRun"],
                  lambda r: r["state"] in _ENDED, 1200, "an ended job run")
  -> line 52 in _wait:
    AssertionError: an ended job run not reached within 5s; last read {... 'state': 'QUEUED', 'stateDetails': 'Job run queued, waiting for capacity.', ...}

Expected (AWS): the lone sparkSubmit run on the CREATED, autoStart-enabled application leaves QUEUED, passes through the non-terminal JobRunState values and settles with jobRun.state == 'SUCCESS'; GetJobRun reports a stateDetails consistent with that progression.
Actual (emulator): GetJobRun reports jobRun.state == 'QUEUED' with stateDetails 'Job run queued, waiting for capacity.' on every poll and never transitions; GetApplication keeps reporting the application as 'CREATED'. HTTP status is 200 throughout — the divergence is the parked state, not a refusal. The applicationId/jobRunId values, ARNs and timestamps in the recorded read are per-run values, not part of the requirement; the fixed text of the diverging stateDetails is 'Job run queued, waiting for capacity.'

## Steps to Reproduce
1. Boot the emulator from this checkout, point botocore at it, and replay check emr-serverless.job-run-id-scoped-to-its-application-rejected. By hand:
2. iam CreateRole with a trust policy allowing sts:AssumeRole for the service principal emr-serverless.amazonaws.com.
3. emr-serverless CreateApplication(name=..., releaseLabel='emr-7.0.0', type='SPARK', clientToken=..., autoStartConfiguration={'enabled': True}, autoStopConfiguration={'enabled': True, 'idleTimeoutMinutes': 1}, maximumCapacity={'cpu': '8vCPU', 'memory': '32GB'}); poll GetApplication until application.state == 'CREATED'.
4. StartJobRun(applicationId=<that app>, clientToken=..., executionRoleArn=<role arn>, name='scoped-pi', jobDriver={'sparkSubmit': {'entryPoint': 'local:///usr/lib/spark/examples/jars/spark-examples.jar', 'entryPointArguments': ['2'], 'sparkSubmitParameters': '--class org.apache.spark.examples.SparkPi --conf spark.dynamicAllocation.enabled=false --conf spark.executor.instances=1 --conf spark.driver.cores=1 --conf spark.driver.memory=2g --conf spark.executor.cores=1 --conf spark.executor.memory=2g'}}). It is accepted with 200 and a jobRunId.
5. Poll GetJobRun(applicationId, jobRunId) until jobRun.state is one of SUCCESS / FAILED / CANCELLED.
6. Observe that jobRun.state stays 'QUEUED' with stateDetails 'Job run queued, waiting for capacity.' on every poll while jobRun.updatedAt keeps advancing, and that GetApplication still reports 'CREATED' (never STARTING/STARTED) even though autoStartConfiguration.enabled is true; expected the run to leave QUEUED and settle 'SUCCESS'.
7. Then confirm what the stall blocks: after a CancelJobRun refused under a different applicationId (ResourceNotFoundException 'Job Run with given ID doesn't exist'), the run should still end SUCCESS under its owning application and ListJobRuns(applicationId=<owner>) should list exactly that one run.
