Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.automation-step-past-its-timeout-ends-the-execution-timed-out ssm.rate-control-automation-with-a-timed-out-child-ends-failed ssm.rate-control-target-parameter-the-runbook-lacks-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.automation-step-past-its-timeout-ends-the-execution-timed-out|_settle#11|AssertionError|raise AssertionError(
Issue-Key: ssm.rate-control-automation-with-a-timed-out-child-ends-failed|_settle#8|AssertionError|raise AssertionError(f"parent execution not terminal at the deadline: {rows!r}")
Issue-Key: ssm.rate-control-target-parameter-the-runbook-lacks-rejected|_settled_parent#10|AssertionError|raise AssertionError(f"control run not terminal at the deadline: {states!r}")
Issue-Commit: 89a516e0f78a46892dcfff48ff8ae78605e53636

# ssm: an Automation execution whose step is aws:sleep never leaves 'Pending' — the engine never dispatches it, so step timeoutSeconds is never enforced and no rate-control parent or child ever settles

> _Note: this issue was identified against the code base at commit `89a516e0f78a46892dcfff48ff8ae78605e53636`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomationExecution

## Description
1 net-new root cause, grounded in the three failing checks the suite lists under `### ssm` (GROUPs `automation-timeouts` and `automation-rate-control`) that are marked neither ALREADY FILED nor OWNED. Related OPEN issue that does NOT carry these checks' replay keys and therefore does not cover them (a fixer should dedupe against it): 20261127T125407Z-ssm-7-causes-stopautomationexecution-refuses-a-running-execution.md — it covers the control signals (Stop/Approve/StartStep/Resume and their refusal messages), not an execution that never starts.

=== Cause 1 of 1: a started Automation execution stays in 'Pending' forever ===
AWS: Smithy com.amazonaws.ssm#StartAutomationExecution takes DocumentName (+ Parameters, or TargetParameterName/Targets/MaxConcurrency/MaxErrors for rate control) and returns a 36-character AutomationExecutionId; com.amazonaws.ssm#AutomationExecutionStatus = [Pending, InProgress, Waiting, Success, TimedOut, Cancelling, Cancelled, Failed, PendingApproval, Approved, Rejected, Scheduled, RunbookInProgress, PendingChangeCalendarOverride, ChangeCalendarOverrideApproved, ChangeCalendarOverrideRejected, CompletedWithSuccess, CompletedWithFailure, Exited]. 'Pending' is the brief admission state only: the engine then dispatches the runbook's mainSteps, so a schemaVersion 0.3 runbook whose single step is `aws:sleep` with inputs Duration `{{ Pause }}` reaches a TERMINAL status, visible through both GetAutomationExecution and DescribeAutomationExecutions. Specifically, per https://docs.aws.amazon.com/systems-manager/latest/userguide/automation-handling-timeouts.html, a step that outlives its declared timeoutSeconds under the default onTimeout Abort ends StepStatus 'TimedOut' and the whole execution 'TimedOut', while the same runbook with a pause inside the timeout ends 'Success'; and per https://docs.aws.amazon.com/systems-manager/latest/userguide/running-automations-scale.html a rate-control start over Targets Key=ParameterValues creates exactly one CHILD execution per value (each child keeping its own terminal status and carrying its own Parameters), and the parent ends 'Failed' when a child's failure/timeout exceeds MaxErrors.
Emulator: every such execution is admitted (a well-formed UUID is returned, DescribeAutomationExecutions lists it with Mode, TargetParameterName, ResolvedTargets, MaxConcurrency and MaxErrors populated) and then stays `Pending` for the whole poll: still 'Pending' after 240 s for the single-step timeout runbook (both the 1-second and the 90-second pause), the rate-control parent still 'Pending' after 300 s, and the rate-control control run plus its sibling row still 'Pending' after 180 s. No step ever runs, no step timeout fires, no child reaches a terminal status and no parent aggregates one. (Note the input validation already works: the start whose TargetParameterName the runbook does not declare is correctly refused InvalidAutomationExecutionParametersException before this point.)
Why: SSM Automation has no execution engine from a client's perspective. Every caller that starts a runbook and waits for a terminal status — a deployment runbook, a remediation triggered by an alarm or an EventBridge rule, a rate-controlled fan-out over a parameter list — blocks forever on 'Pending'; step timeouts never bound a run, and nothing keyed on Success/Failed/TimedOut ever fires. A 'Pending' execution is also indistinguishable from a throttled or queued one, so clients cannot even time out meaningfully.
Fix: the Automation engine in the ssm service crate — dispatch an admitted execution out of Pending through its mainSteps (the `aws:sleep` action handler), enforce each step's timeoutSeconds under the default Abort so the step and the execution end 'TimedOut', and implement the rate-control fan-out so one child per ParameterValues value runs with its own Parameters and the parent aggregates the children's statuses against MaxErrors. The same statuses must be served by GetAutomationExecution, DescribeAutomationStepExecutions and DescribeAutomationExecutions.
Traces: ssm.automation-step-past-its-timeout-ends-the-execution-timed-out, ssm.rate-control-automation-with-a-timed-out-child-ends-failed, ssm.rate-control-target-parameter-the-runbook-lacks-rejected.

## Evidence
Suite: service heading `### ssm`, 398/429 (93%), 31 failed; 28 are OWNED/ALREADY FILED, the 3 below are not.

ssm.automation-step-past-its-timeout-ends-the-execution-timed-out —
Expected (AWS): the Pause=PT1S run ends 'Success' with its step 'Success'; the Pause=PT90S run under timeoutSeconds 10 ends 'TimedOut' with StepStatus 'TimedOut', and DescribeAutomationExecutions filtered to that ExecutionId reports ['TimedOut'].
Actual (mismatch): `AssertionError: execution still 'Pending' at the deadline` from GetAutomationExecution polled for 240 s — the FIRST (1-second) run never settles either.

ssm.rate-control-automation-with-a-timed-out-child-ends-failed —
Expected (AWS): one child per value, the PT1S child 'Success' and the PT60S child 'TimedOut', the parent 'Failed', and GetAutomationExecution agreeing with DescribeAutomationExecutions.
Actual (mismatch): `AssertionError: parent execution not terminal at the deadline: [{... 'AutomationExecutionStatus': 'Pending', 'Mode': 'Auto', 'TargetParameterName': 'Pause', 'Targets': [{'Key': 'ParameterValues', 'Values': ['PT1S', 'PT60S']}], 'ResolvedTargets': {'ParameterValues': ['PT1S','PT60S'], 'Truncated': False}, 'MaxConcurrency': '2', 'MaxErrors': '1', 'AutomationType': 'Local'}]` after 300 s. The execution id, document name and timestamps in that row are per-run values; the requirement is the terminal status.

ssm.rate-control-target-parameter-the-runbook-lacks-rejected —
Expected (AWS): after the correctly refused undeclared-TargetParameterName start, the control start naming the declared parameter ends 'Success' with exactly one child 'Success'.
Actual (mismatch): `AssertionError: control run not terminal at the deadline: {'<id1>': 'Pending', '<id2>': 'Pending'}` after 180 s — both listed runs of the runbook stay Pending.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. ssm CreateDocument with DocumentType Automation, DocumentFormat JSON and content {"schemaVersion":"0.3","parameters":{"Pause":{"type":"String"}},"mainSteps":[{"name":"HoldOn","action":"aws:sleep","timeoutSeconds":10,"inputs":{"Duration":"{{ Pause }}"}}]}.
3. StartAutomationExecution on it with Parameters {"Pause":["PT1S"]} and poll GetAutomationExecution: the status stays 'Pending' (AWS reaches 'Success' within seconds). Repeat with {"Pause":["PT90S"]}: AWS ends the step and the execution 'TimedOut'; the emulator stays 'Pending'.
4. StartAutomationExecution on the same document with TargetParameterName 'Pause', Targets [{Key: ParameterValues, Values: [PT1S, PT60S]}], MaxConcurrency 2, MaxErrors 1. Poll DescribeAutomationExecutions filtered by ExecutionId for the parent and by ParentExecutionId for the children: no child row ever becomes terminal and the parent stays 'Pending' (AWS: PT1S child Success, PT60S child TimedOut, parent Failed).
5. Repeat step 4 with one value and MaxErrors 0 against a runbook declaring only 'Pause': the control parent and its child both stay 'Pending' (AWS: both Success).
6. Re-replay the three checks listed in trace_ids.
