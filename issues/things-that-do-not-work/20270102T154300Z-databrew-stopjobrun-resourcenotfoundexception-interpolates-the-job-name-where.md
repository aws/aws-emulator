Issue-Source: trace-sweep-divergence
Issue-Trace: databrew-job-run-and-session-name-bounds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: databrew-job-run-and-session-name-bounds
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew|StopJobRun|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: 265c38a806ae4c1903c28a868390ac36f2e8efcd

# databrew: StopJobRun ResourceNotFoundException interpolates the job Name where AWS interpolates the RunId

> _Note: this issue was identified against the code base at commit `265c38a806ae4c1903c28a868390ac36f2e8efcd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopJobRun

## Description
Cause 1 of 1: StopJobRun against a job this account does not hold answers the right status and error shape but words its message around the wrong path label.

AWS: Smithy: StopJobRun -> HTTP 200 POST /jobs/{Name}/jobRun/{RunId}/stopJobRun, with `Name` (JobName, len 1..240, @required, @httpLabel) and `RunId` (JobRunId, len 1..255, @required, @httpLabel); modeled errors `ResourceNotFoundException` (HTTP 404, single `Message` member) and `ValidationException` (400). The model does not state the message text, so this is recorded behavior only: the recorded 404 body for a StopJobRun naming a job that does not exist carries `Message` = the fixed text `The job ` + `<the RunId path label from the request>` + ` wasn't found`. The fixed text is `The job ` / ` wasn't found`; the only variable part is the value taken from the request's `RunId` label — in the recording that value was the run id the request carried, not the job name it carried.
Emulator: HTTP 404 with `ResourceNotFoundException` (correct status, correct error code, correct single-member shape), but the message interpolates the `Name` label instead: it serves `The job <Name> wasn't found`. The handler is explicit about this choice — it looks up `store.jobs` by `input.name` and, on a miss, builds the message from `(Self::NAME, "Job", &input.name)`, with a module comment asserting that "the identifier that refusal interpolates is the `Name` path label whose lookup failed". The recording contradicts that: DataBrew interpolates the `RunId` label.
Why: the error message is a requirement of the operation. A client that parses the 404 message to report which run it failed to stop, that correlates the refusal back to a specific run id in a batch of stop requests, or that asserts on the message text in a test, reads a job name where it expects a run id — so it mis-attributes the failure, and a run-keyed retry/reporting path keys off the wrong token. Because the status and error code are right, the mismatch is silent to any client that only checks the code.
Fix: the StopJobRun handler's not-found branch — the value it passes to the shared not-found message builder must be the request's `RunId` label, not its `Name` label; the surrounding definite-article wording (`The job ... wasn't found`) is already right and the lookup/short-circuit behavior needs no change.
Traces: databrew-job-run-and-session-name-bounds#task#4 (the only cluster; 1 affected step). No open databrew issue covers this — the existing one concerns the `jr_`/`db_` RunId prefix minted by StartJobRun, a different defect in a different component (note that once that prefix issue is fixed, the value interpolated here still comes from the request's label, so the two fixes are independent).

## Evidence
Fixture databrew-job-run-and-session-name-bounds, step task#4, StopJobRun:
  Expected (AWS): HTTP 404, ResourceNotFoundException, `Message` = "The job jr_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef wasn't found" — i.e. fixed text "The job " + the request's RunId label + " wasn't found".
  Actual (emulator): HTTP 404, ResourceNotFoundException, `Message` = "The job sim2real-probe-databrew-nojob-477e7767 wasn't found" — fixed text identical, but the interpolated value is the request's Name label (the job name) instead of its RunId label.
  Replay detail: `$.Message: value_mismatch`. Expected status 404, actual status 404 — status and error code agree; only the interpolated identifier diverges.
The literal run id and the literal probe job name above are per-run values supplied by that recording and are NOT the requirement; the requirement is WHICH request label fills the template.
Model: `com.amazonaws.databrew#ResourceNotFoundException` = client error, httpError 404, members { Message }. StopJobRun input binds both `Name` and `RunId` as @httpLabel, so both values are available to the handler.
Source: services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/stop_job_run.rs lines 186-197 — `if !store.jobs.contains_key(&input.name)` returns `ResourceNotFoundException` with `crate::state::not_found_message_stated_by(Self::NAME, "Job", &input.name)`; the module doc at lines 18-22 states the `Name`-label choice that the recording contradicts.

## Steps to Reproduce
1. Pick a job name this account holds no job under, e.g. any unused name.
2. Call StopJobRun(Name=<that unused job name>, RunId=<any syntactically valid run id, e.g. a 'jr_'/'db_' prefixed 64-hex token>).
3. The emulator answers HTTP 404 ResourceNotFoundException with Message "The job <the Name you passed> wasn't found".
4. Real DataBrew answers HTTP 404 ResourceNotFoundException with Message "The job <the RunId you passed> wasn't found".
5. Compare the interpolated identifier against the two labels the request carried: the emulator uses `Name`, AWS uses `RunId`.
