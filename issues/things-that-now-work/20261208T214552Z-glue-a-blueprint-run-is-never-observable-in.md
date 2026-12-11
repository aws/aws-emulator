Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.start-blueprint-run-while-running-accepted
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.start-blueprint-run-while-running-accepted|run#23|AssertionError|assert state_at_second_call == "RUNNING", (
Issue-Commit: 4ee12a5c9d42073e7c18d33cdcb4b4f4d236ed4e

# glue: a blueprint run is never observable in RUNNING — GetBlueprintRun reports SUCCEEDED on the first read after StartBlueprintRun

> _Note: this issue was identified against the code base at commit `4ee12a5c9d42073e7c18d33cdcb4b4f4d236ed4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBlueprintRun

## Description
One net-new root cause (Cause 1 of 1) reached through the glue behavioral checks.

Cause 1 of 1 — StartBlueprintRun completes the run synchronously, so the modelled RUNNING state is never served. Failing check: glue.start-blueprint-run-while-running-accepted.

AWS: Smithy (com.amazonaws.glue): BlueprintRunState is an enum with values RUNNING | SUCCEEDED | FAILED | ROLLING_BACK, and BlueprintRun$State is documented "The state of the blueprint run. Possible values are: Running — The blueprint run is in progress ...". BlueprintRun carries StartedOn and CompletedOn as separate members and documents WorkflowName as "the name of a workflow that is created as a result of a successful blueprint run" — i.e. the run's work (creating the workflow and the other entities of that workflow under the passed RoleArn) happens after StartBlueprintRun returns its RunId. StartBlueprintRun's modelled IllegalBlueprintStateException guards the blueprint's own status, not concurrent runs of an ACTIVE blueprint. So a freshly started run is in State=RUNNING with StartedOn set and CompletedOn absent, and only advances to SUCCEEDED (WorkflowName populated, CompletedOn set) once those entities exist; a run whose blueprint provisions a workflow plus a job is observable in RUNNING on a poll taken within a second of the start.

Emulator: GetBlueprintRun(BlueprintName, RunId) returns State 'SUCCEEDED' already on the first poll, taken ~1 s after StartBlueprintRun returned, for every run. The check deliberately tolerates a fast target by starting up to three fresh runs (each with its own WorkflowName) and polling each at a 1 s interval for any of RUNNING/SUCCEEDED/FAILED/ROLLING_BACK; all three runs were seen only in a terminal state, and it reported: "run1 expected RUNNING right before the concurrent StartBlueprintRun, got 'SUCCEEDED'". The run never passes through the RUNNING state at all — it is created terminal.

Why: a client that polls GetBlueprintRun/GetBlueprintRuns to follow provisioning can never observe progress, and anything conditioned on a run being in flight is unreachable: concurrency behavior on a RUNNING run (a second StartBlueprintRun against an ACTIVE blueprint must be accepted with a distinct RunId while the first is RUNNING) cannot be exercised, cancellation/overlap logic is dead code, and StartedOn/CompletedOn collapse to the same instant so elapsed-time reporting is meaningless. A client that instead treats the immediate SUCCEEDED as real will read the run's WorkflowName before the workflow and its job have been materialized.

Fix: the blueprint-run state machine behind StartBlueprintRun — the handler must record the new run in State=RUNNING with StartedOn set and CompletedOn/WorkflowName unset, hand back the RunId, and let a background step create the workflow and job entities and only then transition the run to SUCCEEDED (or FAILED/ROLLING_BACK with ErrorMessage/RollbackErrorMessage), so GetBlueprintRun serves RUNNING for the duration of that work.

Traces: glue.start-blueprint-run-while-running-accepted; the blueprint/blueprint-run handlers and state in services/service-com-amazonaws-glue-awsglue/src.

## Evidence
Cause 1 — expected (AWS): after StartBlueprintRun(BlueprintName=<bp>, Parameters={WorkflowName,ScriptLocation,PassRole}, RoleArn=<role>) returns a RunId, GetBlueprintRun(BlueprintName=<bp>, RunId=<run1>)['BlueprintRun']['State'] == 'RUNNING' on a poll taken ~1 s later, with CompletedOn absent; it becomes 'SUCCEEDED' only after the run's workflow and job exist.

Actual (emulator), from the replay:
  [mismatch] glue.start-blueprint-run-while-running-accepted
  AssertionError: run1 expected RUNNING right before the concurrent StartBlueprintRun, got 'SUCCEEDED'
The check retried with three independent runs (_ATTEMPTS = 3), each polled at interval_s=1 immediately after its StartBlueprintRun; every run was already terminal on the first read, so RUNNING was never served. The quoted state values are the modelled enum members (RUNNING / SUCCEEDED), not per-run values; the run ids and workflow names in the check are per-run and are not part of the requirement.

## Steps to Reproduce
1. Create a bucket; put a blueprint zip at blueprints/blueprint.zip whose layout provisions a workflow plus one job, and a job script at scripts/script.py.
2. Create an IAM role Glue can assume for blueprint provisioning.
3. glue.create_blueprint(Name=<bp>, BlueprintLocation='s3://<bucket>/blueprints/blueprint.zip'); poll glue.get_blueprint until Status == 'ACTIVE'.
4. run1 = glue.start_blueprint_run(BlueprintName=<bp>, Parameters=json({'WorkflowName': <wf1>, 'ScriptLocation': 's3://<bucket>/scripts/script.py', 'PassRole': <role arn>}), RoleArn=<role arn>)['RunId'].
5. Immediately poll glue.get_blueprint_run(BlueprintName=<bp>, RunId=run1)['BlueprintRun'] at a 1 s interval — observe State == 'SUCCEEDED' on the very first read (and CompletedOn already set), instead of 'RUNNING'. Repeat with fresh runs: the run is never observable in RUNNING.
