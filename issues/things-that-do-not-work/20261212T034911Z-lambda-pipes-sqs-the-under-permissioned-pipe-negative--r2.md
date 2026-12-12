Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__pipes__sqs.deploy-pipes-missing-role-negative
Issue-Key: lambda__pipes__sqs.deploy-pipes-missing-role-negative|run#18|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: 9db52f9ee35b7443bf05e6be1cbd136015b2127c

# lambda__pipes__sqs: the under-permissioned-pipe negative never reaches a verdict — the stack's positive-control pipe delivers nothing, so the deploy-and-observe scenario stalls

> _Note: this issue was identified against the code base at commit `9db52f9ee35b7443bf05e6be1cbd136015b2127c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
One surviving root cause under the service heading lambda__pipes__sqs, grounded in the one failing check there that the replay report marked neither ALREADY FILED nor OWNED (its two siblings are OWNED by 20261207T233744Z and 20261126T113031Z and are skipped).

Cause 1 of 1: a CloudFormation-deployed stack holding two AWS::Pipes::Pipe resources — one with a correctly scoped role (the positive control) and one whose role lacks the source queue's poll permissions (the subject) — never reaches an observable verdict: the check is killed at the harness cap with no assertion reached, so neither the control's delivery nor the subject's non-delivery is graded.

AWS: CreatePipe is modeled (Smithy com.amazonaws.pipes#CreatePipe, POST /v1/pipes/{Name}, 200, required Name/Source/Target/RoleArn, optional SourceParameters -> PipeSourceParameters with SqsQueueParameters; DescribePipe reports CurrentState from PipeState). The rest is recorded/documented behavior: a stack reaches CREATE_COMPLETE once each pipe has stabilized into its DesiredState and publishes its declared Outputs; a pipe whose role CAN poll its SQS source moves to CurrentState RUNNING and, with no client action, receives each source message and invokes its Lambda target, which the stack's forwarder writes on to a result queue; a pipe whose role LACKS sqs:ReceiveMessage/DeleteMessage on the source still reaches a terminal startup state (RUNNING, or START_FAILED/CREATE_FAILED), and its failure is a silent runtime one — it polls nothing, so its message is never forwarded, stays on the source queue and keeps ApproximateNumberOfMessages >= 1. All of it happens in ordinary provisioning time, and each of the check's waits is independently bounded (420 s for the deploy, 150 s for the control delivery, 150 s for the pipe's startup state).

Emulator: nothing is graded — the replay reports only `Error: Check timed out after 60.0s`, with no frame captured. The check's first two blocking waits are the CloudFormation deploy to a terminal stack status and then the POSITIVE CONTROL (the correctly permissioned pipe's message reaching the good result queue); the control's absence is what leaves the rest of the scenario unobservable, since the subject's emptiness only means something once the control has proven the wiring delivers. Recorded behavior only as to which wait blocked: the report carries no emulator response for this check. The control plane does answer in this run (CloudFormation, IAM, Lambda, SQS and Pipes all serve elsewhere), so the divergence is the absent delivery, not a refusal.

Why: this is the ordinary IaC shape of an event pipeline and of the security test an operator writes against it — deploy two pipes, one correctly scoped and one not, and assert that only the correct one delivers. Against this emulator the stack provisions and the pipes are accepted while nothing is ever processed and no error is raised anywhere, so a client cannot tell "my role is under-scoped" (the finding the test exists for) from "no pipe in this emulator ever delivers": the negative passes vacuously and a real IAM mistake in the user's template is unprovable.

Fix: the pipes data plane and the hand-off that starts polling for a pipe created by the AWS::Pipes::Pipe resource provider — the per-pipe SQS source poller, its batch collection and its one-Invoke-per-batch Lambda delivery, so a stack-created pipe polls and delivers exactly as an API-created one does — together with the role-authorization gate on that poll, which must be what stops the under-permissioned pipe (and only it) from consuming its source.

Related open issue, named because it is adjacent and does NOT carry this check's replay key: 20261207T233744Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r5.md reports that a CloudFormation-deployed AWS::Pipes::Pipe with template-declared FilterCriteria never delivers (check deploy-pipes-filter-pattern-config-positive). If that stage is the same non-delivering poller, fixing it should also unblock this check — but this check's own observable, the permission differential between two pipes in one stack, is not covered there and must be re-replayed.

Traces: lambda__pipes__sqs.deploy-pipes-missing-role-negative.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1) against this checkout: Total 1884/2071 passed (91.0%); Mismatched 154, Errored 33, Skipped 0, Unloadable 0. No bootstrap signal — the emulator served (lambda__pipes__sqs 3 failures, 2 of them OWNED).

Failing check:
  [mismatch] lambda__pipes__sqs.deploy-pipes-missing-role-negative
  Error: Check timed out after 60.0s      (no frame reported — no assertion was reached)

The check's sequence and its own budgets, from the replayed source:
  1. _deploy_cfn(template, timeout_s=420.0): CreateStack, then poll DescribeStacks until StackStatus is one of CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED, require CREATE_COMPLETE, and read Outputs (SourceQueueGoodUrl/BadUrl, ResultQueueGoodUrl, …).
  2. Positive control: SendMessage a marked body to the good source queue and poll for it on the good result queue — _poll_until(..., timeout_s=150.0, interval_s=5.0, description="positive-control pipe delivery"), then assert the forwarded marker matches.
  3. Subject: poll DescribePipe(Name=<bad pipe>) until CurrentState is in {RUNNING, START_FAILED, CREATE_FAILED} (timeout_s=150.0) and assert it reached one of them.
  4. Assert the bad marker is NEVER seen downstream ("message was delivered despite the pipe lacking receive permission").
  5. Assert GetQueueAttributes(ApproximateNumberOfMessages) on the bad source queue is >= 1 ("message unexpectedly left the source queue").

Expected (AWS): stack CREATE_COMPLETE with its Outputs; the control's marker appears on the good result queue; the bad pipe reports a terminal startup state; the bad marker never appears downstream; the bad source queue still holds its message.
Actual (emulator): the run is cut off at the 60 s harness cap with none of 2-5 observed — the deploy-then-control stage never converged. The 60 s value is the harness's cap and the stack/queue/pipe names and markers are per-run values; the requirement is that the stack settles and the correctly permissioned pipe delivers while the under-permissioned one does not.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite; observe lambda__pipes__sqs.deploy-pipes-missing-role-negative failing with "Check timed out after 60.0s".
2. By hand (or with the harness cap raised above the check's 420 s deploy budget and its two 150 s polls): CreateStack with CAPABILITY_IAM/CAPABILITY_NAMED_IAM for a template holding two SQS source queues (good, bad), a result queue, a Lambda execution role and a forwarder function that writes each received record on to the result queue, a pipe role WITH sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the good source queue plus lambda:InvokeFunction, a second pipe role WITHOUT those sqs grants, and two AWS::Pipes::Pipe resources wiring each source queue to the function with its own role.
3. Poll DescribeStacks until a terminal status; require CREATE_COMPLETE and read the Outputs. Note whether the stack settles at all.
4. SendMessage a marked body to the GOOD source queue and long-poll the result queue.
   Expected: the marker arrives (the correctly permissioned, stack-created pipe polls and invokes its target). If nothing ever arrives, the stack-created pipe delivers nothing — this is the blocking defect.
5. DescribePipe on the BAD pipe: expect CurrentState in {RUNNING, START_FAILED, CREATE_FAILED}.
6. SendMessage a second marked body to the BAD source queue; over a window sized to the latency measured in step 4, expect that marker NEVER to appear downstream and GetQueueAttributes(ApproximateNumberOfMessages) on the bad source queue to stay >= 1.
7. Re-replay lambda__pipes__sqs.deploy-pipes-missing-role-negative to confirm the fix.
