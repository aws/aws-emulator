Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.automation-step-past-its-timeout-ends-the-execution-timed-out ssm.rate-control-automation-with-a-timed-out-child-ends-failed ssm.rate-control-target-parameter-the-runbook-lacks-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.automation-step-past-its-timeout-ends-the-execution-timed-out|_settle#11|AssertionError|raise AssertionError(
Issue-Key: ssm.rate-control-automation-with-a-timed-out-child-ends-failed|_settle#8|AssertionError|raise AssertionError(f"parent execution not terminal at the deadline: {rows!r}")
Issue-Key: ssm.rate-control-target-parameter-the-runbook-lacks-rejected|_settled_parent#10|AssertionError|raise AssertionError(f"control run not terminal at the deadline: {states!r}")
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 663e67588d8e0d3baf3b45c720adb4249ae047e3

# ssm: 2 causes — Automation executions never leave Pending (aws:sleep never runs, timeoutSeconds never enforced) and rate-control starts mint no child executions

> _Note: this issue was identified against the code base at commit `663e67588d8e0d3baf3b45c720adb4249ae047e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomationExecution

## Description
StartAutomationExecution accepts a schemaVersion 0.3 runbook and mints an execution id, but the emulator never actually runs the automation: the execution sits in AutomationExecutionStatus 'Pending' forever, for both a plain start and a rate-control (TargetParameterName/Targets) start. Two distinct causes, both grounded in the failing checks below. Related but NOT the same as the already-open issue 20261209T161250Z-ssm-6-causes-automation-never-runs-oncancel-handlers.md (that one owns onCancel handling and three target/timeout REFUSAL wordings; it does not own these checks and does not cover a run that never starts at all), nor 20261209T123728Z-ssm-automation-metadata-node-availability-zone-and-session.md (metadata field fidelity).

Cause 1 of 2 — an accepted automation never progresses past Pending, so no step ever runs and a step's timeoutSeconds is never enforced.
AWS: Smithy: StartAutomationExecution returns AutomationExecutionId (length 36) and AutomationExecutionStatus is the enum Pending|InProgress|Waiting|Success|TimedOut|Cancelling|Cancelled|Failed|... (com.amazonaws.ssm#AutomationExecutionStatus). The model itself does not state the engine's scheduling, so for the execution semantics this is recorded/documented behavior only: a started automation leaves Pending and runs its mainSteps, an aws:sleep step whose Duration fits inside the step's timeoutSeconds ends StepStatus 'Success' and the execution 'Success'; a step that outlives its timeoutSeconds under the default Abort onTimeout ends StepStatus 'TimedOut' and the whole execution 'TimedOut', and DescribeAutomationExecutions reports the same 'TimedOut' for that execution id (AWS docs: automation-handling-timeouts).
Emulator: both executions of the one-step aws:sleep runbook (Duration PT1S and PT90S, timeoutSeconds 10) stay 'Pending' indefinitely; GetAutomationExecution still answers AutomationExecutionStatus='Pending' at the check's deadline (AssertionError: "execution still 'Pending' at the deadline"). Nothing ever reaches Success, and no step ever reaches TimedOut, so a timed-out step is unobservable.
Why: a client that starts a runbook and polls GetAutomationExecution/DescribeAutomationStepExecutions until a terminal status hangs forever instead of seeing Success or TimedOut; any orchestration (CloudFormation, maintenance windows, EventBridge targets, CLI `aws ssm start-automation-execution --wait`) that gates on an automation completing never proceeds, and timeout-handling logic can never be exercised.
Fix: the SSM Automation execution engine behind the StartAutomationExecution handler — the step driver that must advance an accepted execution out of Pending, execute the aws:sleep action, enforce per-step timeoutSeconds with the default Abort onTimeout, and write the resulting step/execution status into the state that GetAutomationExecution, DescribeAutomationStepExecutions and DescribeAutomationExecutions read.
Traces: ssm.automation-step-past-its-timeout-ends-the-execution-timed-out.

Cause 2 of 2 — a rate-control start (TargetParameterName + Targets Key=ParameterValues) creates the parent metadata but no child executions, and the parent never settles.
AWS: Smithy: StartAutomationExecution.TargetParameterName (AutomationParameterKey, length 1-50), Targets (AutomationTargets, max 1), MaxConcurrency (pattern ^([1-9][0-9]*|[1-9][0-9]%|[1-9]%|100%)$), MaxErrors; refusals modeled for this op include InvalidAutomationExecutionParametersException and InvalidTarget. The fan-out semantics are documented behavior only (AWS docs: running-automations-scale): one child automation is started per value of the target parameter, honouring MaxConcurrency/MaxErrors; each child keeps its own terminal status, the children are listed by DescribeAutomationExecutions with Filter Key=ParentExecutionId and carry ParentAutomationExecutionId; the parent reaches a terminal status — 'Success' when every child succeeded, and 'Failed' once a child's failure/timeout exceeds MaxErrors — and GetAutomationExecution and DescribeAutomationExecutions agree on it.
Emulator: the parent is listed by DescribeAutomationExecutions with Mode='Auto', TargetParameterName='Pause', Targets=[{Key: ParameterValues, Values: [PT1S, PT60S]}], ResolvedTargets={ParameterValues: [PT1S, PT60S], Truncated: false}, MaxConcurrency='2', MaxErrors='1' — and AutomationExecutionStatus='Pending' that never changes (AssertionError: "parent execution not terminal at the deadline"). No child execution is ever created for any resolved parameter value (the ParentExecutionId listing is empty), so neither the per-child statuses (expected PT1S->Success, PT60S->TimedOut) nor the parent's expected 'Failed' is ever reachable. The same holds for a single-value control run (two executions of the runbook both stuck 'Pending').
Why: rate-control automations are unusable — a client fanning a runbook over parameter values sees a parent that never completes and never gets child execution ids to inspect, so it cannot tell success from partial failure and MaxConcurrency/MaxErrors have no observable effect.
Fix: the rate-control fan-out in the StartAutomationExecution handler and the Automation engine's state — resolving the target parameter's values into one child execution each (with ParentAutomationExecutionId set so the ParentExecutionId filter finds them), running them under MaxConcurrency, and rolling the children's terminal statuses up into the parent's status consistently for both GetAutomationExecution and DescribeAutomationExecutions.
Traces: ssm.rate-control-automation-with-a-timed-out-child-ends-failed, ssm.rate-control-target-parameter-the-runbook-lacks-rejected.

## Evidence
Cause 1 — check ssm.automation-step-past-its-timeout-ends-the-execution-timed-out:
  Runbook: schemaVersion 0.3, one step 'HoldOn', action aws:sleep, timeoutSeconds 10, inputs.Duration = {{ Pause }}.
  Expected (AWS): start with Parameters={Pause:[PT1S]} -> execution AutomationExecutionStatus 'Success', StepStatus 'Success'; start with Parameters={Pause:[PT90S]} -> execution 'TimedOut', StepStatus 'TimedOut', and DescribeAutomationExecutions (Filter Key=ExecutionId) reports ['TimedOut'].
  Actual (emulator): GetAutomationExecution keeps answering AutomationExecutionStatus='Pending' for the PT1S execution until the poll deadline -> AssertionError: execution still 'Pending' at the deadline. No terminal status is ever reached for either execution.

Cause 2 — check ssm.rate-control-automation-with-a-timed-out-child-ends-failed:
  Start: DocumentName=<runbook>, TargetParameterName='Pause', Targets=[{Key:'ParameterValues',Values:['PT1S','PT60S']}], MaxConcurrency='2', MaxErrors='1'; the one step is aws:sleep with timeoutSeconds 10.
  Expected (AWS): one child per parameter value — the PT1S child 'Success', the PT60S child 'TimedOut' (listed via Filter Key=ParentExecutionId, each carrying ParentAutomationExecutionId=<parent>) — and the parent terminal 'Failed', reported identically by GetAutomationExecution and DescribeAutomationExecutions.
  Actual (emulator): DescribeAutomationExecutions returns exactly one row, the parent, with AutomationExecutionStatus='Pending' (Mode='Auto', TargetParameterName='Pause', ResolvedTargets={'ParameterValues': ['PT1S','PT60S'], 'Truncated': False}, MaxConcurrency='2', MaxErrors='1', AutomationType='Local'), and it stays 'Pending' to the deadline -> AssertionError: parent execution not terminal at the deadline. No child rows exist.

Cause 2 — check ssm.rate-control-target-parameter-the-runbook-lacks-rejected:
  The refusal leg (TargetParameterName='Interval', undeclared) is not the failure. The control leg — TargetParameterName='Pause', Targets=[{Key:'ParameterValues',Values:['PT1S']}], MaxConcurrency='1', MaxErrors='0' — must end parent 'Success' with exactly one child 'Success'.
  Actual (emulator): the DocumentNamePrefix listing shows two runs of the runbook, both AutomationExecutionStatus='Pending' at the deadline -> AssertionError: control run not terminal at the deadline: {'f675bff0-...': 'Pending', 'f96d3e72-...': 'Pending'} (ids are per-run values, not a requirement). Neither run carries ParentAutomationExecutionId, so no child was minted.

## Steps to Reproduce
1. CreateDocument with DocumentType='Automation', DocumentFormat='JSON' and content: schemaVersion '0.3', parameters {Pause: {type: String}}, mainSteps [{name: 'HoldOn', action: 'aws:sleep', timeoutSeconds: 10, inputs: {Duration: '{{ Pause }}'}}].
2. Cause 1: StartAutomationExecution(DocumentName=<doc>, Parameters={'Pause': ['PT1S']}) and again with ['PT90S']. Poll GetAutomationExecution(AutomationExecutionId=<id>) for AutomationExecutionStatus. Observe it never leaves 'Pending'; AWS ends the first 'Success' (StepStatus 'Success' via DescribeAutomationStepExecutions) and the second 'TimedOut' (StepStatus 'TimedOut'), with DescribeAutomationExecutions Filter Key=ExecutionId reporting 'TimedOut'.
3. Cause 2: StartAutomationExecution(DocumentName=<doc>, TargetParameterName='Pause', Targets=[{'Key':'ParameterValues','Values':['PT1S','PT60S']}], MaxConcurrency='2', MaxErrors='1'). Poll DescribeAutomationExecutions with Filters=[{'Key':'ExecutionId','Values':[<parent>]}] — the parent stays 'Pending'. Then list Filters=[{'Key':'ParentExecutionId','Values':[<parent>]}] — it is empty, where AWS lists one child per parameter value (PT1S -> Success, PT60S -> TimedOut) and settles the parent 'Failed'.
4. Repeat step 3 with a single value ['PT1S'], MaxConcurrency='1', MaxErrors='0': AWS ends the parent 'Success' with exactly one child 'Success'; the emulator leaves every run of the document 'Pending'.
