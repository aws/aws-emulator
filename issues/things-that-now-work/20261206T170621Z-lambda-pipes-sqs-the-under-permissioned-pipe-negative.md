Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__pipes__sqs.deploy-pipes-missing-role-negative
Issue-Key: lambda__pipes__sqs.deploy-pipes-missing-role-negative|run#18|Timeout|resp = sqs.receive_message(
Issue-Commit: aab79f2c97be2a468af0fe1ebf562cb983288037

# lambda__pipes__sqs: the under-permissioned-pipe negative scenario reaches no verdict — the CloudFormation-deployed positive-control pipe never delivers its SQS message to its Lambda target, and the run is cut off at the harness cap

> _Note: this issue was identified against the code base at commit `aab79f2c97be2a468af0fe1ebf562cb983288037`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
One net-new root cause under the service heading lambda__pipes__sqs. This failing check was reported by the replay suite WITHOUT an owning issue and WITHOUT an unimplemented-stub attribution, so it is filed here.

Cause 1 of 1: a CloudFormation-deployed EventBridge Pipe with an SQS source and a Lambda target does not move messages — the check's POSITIVE CONTROL (a correctly permissioned pipe that must deliver end to end) never produces a delivery, so the run is cut off at the harness cap and the scenario's actual subject — that an under-permissioned pipe can report CurrentState RUNNING yet silently deliver nothing and leave its message on the source queue — is never graded.

AWS: Smithy (com.amazonaws.pipes#CreatePipe) models input {Name @required (@length 1..64, @pattern ^[\.\-_A-Za-z0-9]+$), Source @required (ArnOrUrl, @length 1..1600), Target @required (Arn), RoleArn @required (@pattern ^arn:(aws[a-zA-Z-]*)?:iam::\d{12}:role/?[a-zA-Z0-9+=,.@\-_/]+$), SourceParameters, TargetParameters, DesiredState, ...} with output {Arn, Name, DesiredState, CurrentState, CreationTime, LastModifiedTime} and errors ConflictException(409)/NotFoundException(404)/ServiceQuotaExceededException(402)/ThrottlingException(429)/ValidationException(400)/InternalException(500); DescribePipe (GET /v1/pipes/{Name}) reports {CurrentState, DesiredState, StateReason, Source, Target, RoleArn, ...}. Recorded behavior for the data plane: a RUNNING pipe whose RoleArn grants sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the source and lambda:InvokeFunction on the target polls the source queue continuously and invokes the target with an SQS-record envelope, so a message sent to the source is forwarded (here: the target function relays each record's `body` to a result queue) and leaves the source queue. Also recorded: unlike Lambda's CreateEventSourceMapping, Pipes does NOT synchronously validate that the role can poll the source — a pipe holding only sqs:GetQueueAttributes still reaches CurrentState RUNNING, and the missing receive permission manifests only as a silent runtime failure (nothing forwarded, the message still on the queue with ApproximateNumberOfMessages >= 1).

Emulator: verdict `mismatch`, whole detail `Error: Check timed out after 60.0s`. Nothing downstream of the positive control was reached: not the under-permissioned pipe's terminal startup state (expected one of RUNNING / START_FAILED / CREATE_FAILED), not the absence of its marker on the result queue, and not the ApproximateNumberOfMessages >= 1 on its source queue. No error was returned anywhere on the configuration path. Hypothesis (the cap does not localise the stall): the first blocking gate is the CloudFormation deploy of the stack (four AWS::SQS::Queue, an AWS::IAM::Role, two AWS::Lambda::Function, an AWS::IAM::Role for pipes and the good AWS::Pipes::Pipe) followed by a 150 s wait for the positive-control pipe to forward one message from SourceQueueGood to ResultQueueGood; the already-recorded defect that a CloudFormation-deployed AWS::Pipes::Pipe never delivers its matching SQS message to its target (open issue 20261205T022742Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r4.md, a sibling check under this same heading) is the same positive-control leg this check depends on. The same evidence equally admits that the stack deploy itself (its own budget is 420 s) does not converge inside the cap.

Why: a client that wires an SQS -> Lambda pipe through CloudFormation gets CREATE_COMPLETE, a pipe that reads back RUNNING, and no delivery — a completely dead integration that is indistinguishable from a working one, with no error on any API call. Worse, because the correctly permissioned pipe is also silent, the diagnostic signal this scenario exists to establish is destroyed: a developer cannot tell a permissions problem (the negative case, which on AWS leaves the message on the source queue) from a pipe that never runs at all, so the documented troubleshooting path for Pipes is unusable.

Fix: the pipes crate's pipe runtime — the poller started for a RUNNING pipe with an SQS source, the SQS-record envelope it hands the Lambda target, the target invocation and the source-message deletion on success — together with the CloudFormation AWS::Pipes::Pipe resource handler that must stand up that running poller for a template-declared pipe (and must not report the resource complete before the pipe is pollable). The role-scoped behavior must also be preserved: a pipe whose role lacks sqs:ReceiveMessage/DeleteMessage still reaches a terminal startup state, forwards nothing, and leaves the message on the source queue.

ALREADY-OPEN, NOT ATTRIBUTED TO THIS CHECK: 20261205T022742Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r4.md (CFN-deployed pipe with FilterCriteria never delivers), 20261027T020619Z-lambda-pipes-sqs-a-started-pipe-with-an.md and 20261206T042942Z-pipes-sqs-a-structured-body-filtercriteria-clause-admits.md describe neighbouring never-delivering-pipe causes. None carries this check's replay key, so it is filed here against its own signature; a fixer closing this cause should close those together.

Traces: lambda__pipes__sqs.deploy-pipes-missing-role-negative

## Evidence
Cause 1 — lambda__pipes__sqs.deploy-pipes-missing-role-negative
Replay verdict: [mismatch], whole detail `Error: Check timed out after 60.0s`.

Setup (per the check): one CloudFormation stack declaring SourceQueueGood, SourceQueueBad, ResultQueueGood, ResultQueueBad (AWS::SQS::Queue); LambdaExecRole (AWS::IAM::Role, trusted by lambda.amazonaws.com, allowed sqs:SendMessage on both result queues and logs:*); ForwarderFunctionGood / ForwarderFunctionBad (AWS::Lambda::Function, python3.12, handler relays each record's `body` to RESULT_QUEUE_URL); a pipes role trusted by pipes.amazonaws.com; and the correctly scoped AWS::Pipes::Pipe from SourceQueueGood to ForwarderFunctionGood. The under-permissioned pipe (SourceQueueBad -> ForwarderFunctionBad, role holding only sqs:GetQueueAttributes on the source) is created directly with pipes:CreatePipe so its lifecycle is controlled by the check.

Expected (AWS): the stack deploys; sending a marker message to SourceQueueGood results, within 150 s, in that exact marker appearing on ResultQueueGood (positive control). Then the under-permissioned pipe reaches a terminal startup state in {RUNNING, START_FAILED, CREATE_FAILED} per DescribePipe; a marker sent to SourceQueueBad NEVER appears on ResultQueueBad; and sqs:GetQueueAttributes(SourceQueueBad, ['ApproximateNumberOfMessages']) reports >= 1, i.e. the message stayed on the queue.

Actual (emulator): the run is terminated at the 60 s cap with none of the above observed. The positive-control delivery — the check's FIRST blocking wait, with its own 150 s budget, behind a stack deploy with a 420 s budget — never completed, so no marker was seen on ResultQueueGood, and the negative legs were never reached.

What this establishes and does not: it establishes that no end-to-end delivery through a CloudFormation-deployed SQS->Lambda pipe was observed on this emulator, with no error reported by CreateStack, CreatePipe or any SQS call. It does NOT localise whether the stack deploy or the pipe poller is the blocking step, hence the Hypothesis label. The generated stack/queue/function/pipe names, the marker strings and the account/region are per-run values and are not part of the requirement; the positive control's end-to-end delivery, the terminal startup state of an under-permissioned pipe, the absence of its marker on the result queue and the >= 1 remaining message on its source queue are.

## Steps to Reproduce
1. Boot the emulator. cloudformation:CreateStack with a template declaring: four AWS::SQS::Queue (SourceQueueGood, SourceQueueBad, ResultQueueGood, ResultQueueBad); an AWS::IAM::Role trusted by lambda.amazonaws.com allowing sqs:SendMessage on both result queues and logs:CreateLogGroup/CreateLogStream/PutLogEvents; two AWS::Lambda::Function (python3.12, inline handler relaying each record's `body` to the queue named by env RESULT_QUEUE_URL); an AWS::IAM::Role trusted by pipes.amazonaws.com allowing sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on SourceQueueGood and lambda:InvokeFunction on ForwarderFunctionGood; and an AWS::Pipes::Pipe from SourceQueueGood to ForwarderFunctionGood using that role. Wait for CREATE_COMPLETE and read the stack Outputs for the four queue URLs.
2. sqs:SendMessage to SourceQueueGood with body {"marker": "<m1>"}; long-poll ResultQueueGood.
   Expect: a message whose body carries marker <m1>, within 150 s (positive control).
   Observe: nothing arrives; the run is cut off at the 60 s harness cap.
3. Once (2) works: iam:CreateRole trusted by pipes.amazonaws.com allowing ONLY sqs:GetQueueAttributes on SourceQueueBad (plus lambda:InvokeFunction on ForwarderFunctionBad); pipes:CreatePipe(Name=<p>, Source=<SourceQueueBad arn>, Target=<ForwarderFunctionBad arn>, RoleArn=<that role>).
4. Poll pipes:DescribePipe(Name=<p>) until CurrentState is terminal -> expect one of RUNNING, START_FAILED, CREATE_FAILED.
5. sqs:SendMessage to SourceQueueBad with body {"marker": "<m2>"}; drain ResultQueueBad for the full window -> expect <m2> NEVER to appear.
6. sqs:GetQueueAttributes(QueueUrl=SourceQueueBad, AttributeNames=['ApproximateNumberOfMessages']) -> expect >= 1 (the message never left the source queue).
Replay the check id in trace_ids to confirm a fix.

## Resolution

SERVED, and the non-delivery this report names was NOT REPRODUCIBLE in any configuration the
scenario can be driven in. A later reader must NOT take the pipes data plane or the
`AWS::Pipes::Pipe` provider as having been repaired here: no handler changed. What changed is that
the one configuration of this scenario no suite drove — the whole sequence, including the
under-permissioned leg, against the emulator a client STARTS, with the under-permissioned pipe's
execution role written through IAM's OWN `CreateRole`/`PutRolePolicy` rather than declared in the
template — is now driven and asserted green in
`core/router/tests/all/pipes_deployed_sqs_source_lambda_target_diag.rs`.

What each leg of the report answers, on the started binary over TLS with SigV4-signed calls:

1. The deployment the report states — four queues, one function execution role granting
   `sqs:SendMessage` on both result queues beside the log calls, two inline-`ZipFile` python3.12
   forwarders reading `RESULT_QUEUE_URL` from `{"Ref": <result queue>}`, a role trusting
   `pipes.amazonaws.com`, and the well-permissioned `AWS::Pipes::Pipe` — reaches `CREATE_COMPLETE`
   and publishes the four queue urls.
2. The marker sent to `SourceQueueGood` reaches the Lambda target and the body the handler forwards
   reads back off `ResultQueueGood` (the positive control).
3. `CreatePipe` for the under-permissioned pipe is ACCEPTED, and the pipe comes to rest in a
   startup state of the model's own `PipeState` (`RUNNING`, `START_FAILED` or `CREATE_FAILED`).
4. Its marker NEVER appears on `ResultQueueBad`, however long that queue is watched.
5. Its source still reports `ApproximateNumberOfMessages` 1 with `…NotVisible` 0, and hands that
   record to the next consumer that receives.

Why the replay key is unchanged: the harness `Timeout` grades nothing, and the frames the keys
carry say where the cap lands. This check's key is a `receive_message` at the 18th statement of its
own `run` — past the positive control, which the earlier filings of this same check localised to
its `_drain_for_marker` helper — and the sibling negative check under the same heading
(`sqs-esm-disabled-mapping-no-invocation-negative`) carries `time.sleep(2)` at the 30th statement
of `run`, inside the 45 s drain window that issue's own text documents. The 60 s cap is reached
inside the checks' own unconditional collection windows (90 s for the `deploy-pipes-filter-pattern`
sibling, per its report), not at a delivery that never happened: the whole sequence above runs in a
few seconds on this emulator.
