Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.legacy-lambda-task-in-another-region-rejected-as-states-runtime stepfunctions.express-map-run-failure-lets-running-children-finish-and-redrive-reruns-the-failed-item stepfunctions.parallel-retrier-exhausted-by-branch-task-failure-fails-execution-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.legacy-lambda-task-in-another-region-rejected-as-states-runtime|run#32|AssertionError|assert (far.get("error"), far.get("cause")) == ("States.Runtime", expected_cause), (
Issue-Key: stepfunctions.express-map-run-failure-lets-running-children-finish-and-redrive-reruns-the-failed-item|run#35|AssertionError|assert counts == {"total": 3, "pending": 0, "running": 0, "succeeded": 2, "failed": 1,
Issue-Key: stepfunctions.parallel-retrier-exhausted-by-branch-task-failure-fails-execution-rejected|_run_once#20|AssertionError|raise AssertionError("the execution was still RUNNING at the deadline")
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions

# stepfunctions: 3 causes left open by the execution-semantics fix — a cross-Region Task's refusal, a failed Map Run's own terminal reading, and a Parallel branch whose retrier is spent

> _Carried forward from
> `issues/things-that-now-work/20261229T143005Z-stepfunctions-10-causes-in-execution-semantics-task-credentials.md`,
> whose other seven causes are fixed and whose nine other recorded checks pass. These three
> are the ones that change did NOT close; each is stated with what is already implemented,
> what still diverges, and what evidence the next attempt needs._

## Operation
StartExecution

## Description

Cause 1 of 3 — a `Task` whose `Resource` names a function of ANOTHER Region. Nothing of
this is fixed. The execution still invokes the function and fails under the invoked
service's own error (`Lambda.AWSLambdaException`, a 403 body) after the function's own
lifecycle events, where AWS refuses the reference with `States.Runtime` before any of them.
A refusal was written and then WITHDRAWN: the check compares an exact cause sentence, the
report this was carried from quotes only the emulator's own, and no wording the language's
documented rule supports matched it — so shipping one would have been a different sentence
for the same error class rather than the fix. The next attempt needs AWS's cause for that
error class (the recorded cause itself, or a recording of any cross-Region `Resource`
refusal) and then implements the refusal and its sentence together, in the `Task` state's
own resource reading.
Check: stepfunctions.legacy-lambda-task-in-another-region-rejected-as-states-runtime.

Cause 2 of 3 — a failed Map Run's own TERMINAL reading with every item counted. The
behaviour the report asked for is implemented: a Map Run that failed starts no further child
and stops waiting only for an answer that cannot come, while the children it had already
started reach their own outcome and are counted under it (`DescribeMapRun` reads
`{total:3, succeeded:2, failed:1, aborted:0}` and the run reports `FAILED`, driven end to
end by
`services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/map_run_failure_and_creation.rs`
over three positions of the failing item, with the redrive after it). The recorded check now
fails one step later: its Map Run does not reach "terminal with every item counted" inside
the check's 20 s budget. No shape the report describes reproduces that, so the next attempt
needs the recorded definition — how many items the state fans out over, the concurrency it
admits, and what each EXPRESS child does — to see which item the run is left holding.
Check: stepfunctions.express-map-run-failure-lets-running-children-finish-and-redrive-reruns-the-failed-item.

Cause 3 of 3 — a `Parallel` branch whose `States.TaskFailed` retrier is SPENT leaves the
execution RUNNING. Nothing of this is fixed: the rule — once the retrier is spent, the next
failure of the branch task's work fails the branch, hence the state and the execution, with
the error and cause the work reported — is driven over fifteen shapes in
`services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/concurrent_state_teardown.rs`
and `tests/all/` beside it (one and two reruns, either branch position, a sibling that
finished, one waiting at a task nobody answers, one held at a span of its own, one retrying a
task of the same activity, the `Parallel` declaring only the failing branch, a catcher on the
task and on the state, a JSONata machine, a machine with its own `TimeoutSeconds`, a retrier
with a backoff rate, a heartbeat bound, and the branch nested inside a `Map` iteration), and
every one of them reaches a terminal status. The recorded check still reports the execution
RUNNING at its deadline, so the hang needs a definition or a call ORDER the report does not
state. The next attempt needs the recorded definition and the worker's call sequence.
Check: stepfunctions.parallel-retrier-exhausted-by-branch-task-failure-fails-execution-rejected.

## Evidence
Cause 1: the emulator answers `Lambda.AWSLambdaException` with a 403 body after
`LambdaFunctionScheduled`/`Started`/`Failed`, where AWS answers `States.Runtime` with a cause
the report does not quote and no function event at all.
Cause 2: `a terminal Map Run with every item counted not reached within 19.98s`.
Cause 3: `the execution was still RUNNING at the deadline`.

## Steps to Reproduce
Replay the three checks in trace_ids.
1. A legacy Lambda `Task` whose `Resource` is the function's ARN in another Region; read the
   execution's `error` and `cause`.
2. A Distributed Map over three items with EXPRESS children where one item fails and two are
   still running; poll `DescribeMapRun` until it is terminal with every item counted, then
   redrive.
3. A `Parallel` whose branch `Task` has a `States.TaskFailed` retrier with `MaxAttempts` 1;
   have the activity worker report a failure twice; poll `DescribeExecution`.
