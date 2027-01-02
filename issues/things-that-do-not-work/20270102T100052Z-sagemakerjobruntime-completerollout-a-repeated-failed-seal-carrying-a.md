Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemakerjobruntime.complete-rollout-repeated-failed-mark-accepted
Issue-Shape-Id: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Key: sagemakerjobruntime|CompleteRollout|ValidationException
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Trace-Services: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 3408acb711e3313a575a147069456e6699045c9f

# sagemakerjobruntime CompleteRollout: a repeated `failed` seal carrying a ClientToken is refused 400 ValidationException instead of replaying the recorded 200 empty success

> _Note: this issue was identified against the code base at commit `3408acb711e3313a575a147069456e6699045c9f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteRollout

## Description
REOPENS 20261230T005913Z-sagemakerjobruntime-2-net-new-causes-a-repeated-failed.md: its fix left the call refused.

Cause 1 of 1 — CompleteRollout asked a second (and third) time to seal a trajectory `failed` while carrying a `ClientToken` is refused 400 `ValidationException` with the lifecycle transition sentence, where the recording answers the 200 empty success and leaves the trajectory `failed`. Failing check: sagemakerjobruntime.complete-rollout-repeated-failed-mark-accepted.

AWS: Smithy (`smithy_query(query="operation", operation="CompleteRollout")` on services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/smithy-model/com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice.json) binds CompleteRollout to POST `/complete-rollout`, `@idempotent: true`, success 200 with the EMPTY `CompleteRolloutResponse`; input is `JobArn` (header `X-Amzn-SageMaker-Job-Arn`, required, length 1..256, pattern `^arn:aws[a-z\-]*:sagemaker:...:job/...$`), required `TrajectoryId` (length 1..256), `Status` targeting the `CompletionStatus` enum (`ready` | `failed`) and `ClientToken` carrying `@idempotencyToken`. Declared errors include ValidationException (400), ConflictException (409) and ResourceNotFoundException (404). The model states NO admission rule for re-entering a status the trajectory already holds, so for the rule itself this is recorded behavior only: a repeat `failed` seal that CARRIES a `ClientToken` — the same token as the first mark or a brand-new one — is ACCEPTED, answered HTTP 200 with an empty body (`{}` once ResponseMetadata is stripped), and writes nothing: the trajectory remains `failed`, so a following `UpdateReward` on it is still refused 400 `ValidationException` with the message whose fixed text is `Cannot transition trajectory `, ` to `, ` from current status: `, instantiated as `Cannot transition trajectory <TrajectoryId> to reward_received from current status: failed`. In that sentence the only variable parts are the trajectory id taken from the request's own `TrajectoryId`, the wire value of the status asked for and the wire value of the stored status; the id `sim2real-behav-rep-traj-91bf7d0f1be3` seen in this run fills the template and is not part of it.

This recording and the already-passing check sagemakerjobruntime.concurrent-failed-rollout-marks-once (five simultaneous `failed` marks carrying NO ClientToken, of which EXACTLY ONE is accepted and the other four refused 400 `Cannot transition trajectory <id> to failed from current status: failed`) differ in exactly one respect: the presence of `ClientToken`. Read together the two recordings pin the rule as the `@idempotencyToken` member implies — a repeat seal that carries a `ClientToken` is an idempotent replay answered 200 with the empty output, while a seal carrying no token at all is a plain transition request the lifecycle refuses from the stored terminal status. A single unconditional rule in either direction cannot satisfy both, and the current code implements the token-blind refusal.

Emulator: the first mark succeeds, and the same-token retry is refused with `botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CompleteRollout operation: Cannot transition trajectory <TrajectoryId> to failed from current status: failed` (HTTP 400); the new-token retry would be refused identically. The handler now passes a hard-coded `false` as the replay predicate: `crate::state::admit_lifecycle_call(current, target, false, || crate::state::seal_refusal_message(...))`, so the `LifecycleCall::Replay` arm is unreachable for every repeat and every inadmissible transition — `failed -> failed` included — is mapped to `validation(...)`. `TrajectoryStatus::admits` matches only `(InProgress, Ready|Failed)` and `(Ready, RewardReceived)`, so the re-entry is inadmissible by construction and the request's `ClientToken` is never consulted.

Why: a client that loses the response to a CompleteRollout and retries — precisely what `@idempotent` and the `@idempotencyToken` member tell an SDK it may do, and what an SDK's own retry layer does without being asked — is told its rollout cannot be sealed at all. A trainer or orchestrator reconciling by re-asserting the terminal status it believes a rollout reached gets a hard 400 for a mark the service already holds, so a transport-level retry is indistinguishable from a genuine lifecycle error and callers must parse the transition sentence to tell "already done" from a real failure. Error-handling branches keyed on the 200 empty success never fire, and a retry loop that treats 400 ValidationException as fatal aborts a rollout that in fact completed.

Fix: the operation's handler together with the shared lifecycle admission in state — the replay predicate handed to `admit_lifecycle_call` from CompleteRollout must again be true for a repeat seal that carries a `ClientToken` (whether or not it matches the recorded one), returning the operation's 200 empty output and writing nothing to the trajectory; it must stay false for a seal carrying no token, so the single-winner behaviour the concurrent check pins is preserved. Whatever predicate is chosen must be decided from what the call CARRIES, not from the stored terminal status alone.

Traces: behavioral check sagemakerjobruntime.complete-rollout-repeated-failed-mark-accepted.

## Evidence
Behavioral suite: 21/22 passed (95.5%); sagemakerjobruntime 21/22, 1 failed. The failure is not marked ALREADY FILED and not marked OWNED by an open issue.

[error] sagemakerjobruntime.complete-rollout-repeated-failed-mark-accepted:
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CompleteRollout operation: Cannot transition trajectory sim2real-behav-rep-traj-91bf7d0f1be3 to failed from current status: failed

What the check does and expects:
1. UpdateReward on an unknown (JobArn, TrajectoryId) pair -> refused ResourceNotFoundException `Trajectory <TrajectoryId> not found for account <account>` (this step PASSED).
2. Three CompleteRollout calls for the same (JobArn, TrajectoryId) with Status="failed": the first with ClientToken <tok1>, a same-token retry with <tok1>, and a new-token retry with a fresh <tok2>.
   - Expected: each answers 200 with body {} once ResponseMetadata is stripped.
   - Observed: the first answers 200; the same-token retry is refused 400 ValidationException `Cannot transition trajectory <id> to failed from current status: failed`. The new-token retry is never reached.
3. After each accepted mark the check asserts UpdateReward is refused ('ValidationException', `Cannot transition trajectory <id> to reward_received from current status: failed`), i.e. the replay must leave the trajectory failed and write nothing.

Expected message template for the refusal that IS correct (step 3): fixed text `Cannot transition trajectory ` + <TrajectoryId from the request> + ` to ` + <requested status wire value> + ` from current status: ` + <stored status wire value>. The recorded id `sim2real-behav-rep-traj-91bf7d0f1be3` is that run's value filling the template.

Model: CompleteRollout POST /complete-rollout, @idempotent, http code 200 with empty output shape CompleteRolloutResponse; input JobArn (httpHeader X-Amzn-SageMaker-Job-Arn, required), TrajectoryId (required), Status -> CompletionStatus enum, ClientToken (@idempotencyToken); errors include ValidationException (400), ConflictException (409), ResourceNotFoundException (404).

Emulator code for the behavior (paths under services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice):
- src/ops/complete_rollout.rs:364-373 — `admit_lifecycle_call(current, target, false, || seal_refusal_message(&input.trajectory_id, target, current))` then `.map_err(|refused| validation(refused.into_message()))?`; the third argument is the hard-coded literal `false`.
- src/ops/complete_rollout.rs:374-376 — `if admitted == LifecycleCall::Replay { return Ok(CompleteRolloutOutput {}) }`, now unreachable.
- src/ops/complete_rollout.rs:354-360 — comment asserting a later seal is refused "under the same token, a fresh one or none", which is what contradicts this check.
- src/ops/complete_rollout.rs:380 — `trajectory.complete_rollout_token = input.client_token.clone();` records the token that the admission never reads.
- src/state.rs — `TrajectoryStatus::admits` (only (InProgress, Ready|Failed) and (Ready, RewardReceived)); `admit_lifecycle_call`; `seal_refusal_message`/`transition_message`.

History: FIXED 20261230T005913Z-sagemakerjobruntime-2-net-new-causes-a-repeated-failed.md (commit 5bef733) filed this exact check as Cause 1 and its fix installed an accept-the-repeat arm. OPEN 20270101T075009Z-sagemakerjobruntime-completerollout-a-repeated-failed-seal-is-answered.md (wire) and OPEN 20270101T205912Z-sagemakerjobruntime-completerollout-every-repeat-failed-seal-of-an.md (behavioral, check sagemakerjobruntime.concurrent-failed-rollout-marks-once) then asked for the repeat to be refused; the current code refuses unconditionally, which makes concurrent-failed-rollout-marks-once pass and this check fail. The two recordings are separated by the presence of ClientToken, so both can hold: see the reconciliation in the description. OPEN 20261229T170028Z (wording of the failed -> ready refusal) and OPEN 20261226T023934Z (409 vs 400 on refusals that ARE emitted) concern different calls and do not cover this.

## Steps to Reproduce
1. Replay the behavioral check sagemakerjobruntime.complete-rollout-repeated-failed-mark-accepted against the emulator.
2. By hand, with a job ARN of the form arn:aws:sagemaker:<region>:<account>:job/AgentRFT/<job-name> and a fresh <trajectory-id>:
   a. POST /update-reward with header X-Amzn-SageMaker-Job-Arn: <job-arn> and body {"TrajectoryId":"<trajectory-id>","Rewards":[0.5]} — expect 404 ResourceNotFoundException `Trajectory <trajectory-id> not found for account <account>` (matches today).
   b. POST /complete-rollout with the same header and body {"TrajectoryId":"<trajectory-id>","Status":"failed","ClientToken":"<tok1>"} — 200 with an empty body (correct today).
   c. POST /update-reward again for the pair — expect 400 ValidationException `Cannot transition trajectory <trajectory-id> to reward_received from current status: failed` (correct today).
   d. Repeat the identical seal of step (b), SAME ClientToken <tok1>.
      - Observed: 400 ValidationException `Cannot transition trajectory <trajectory-id> to failed from current status: failed`.
      - Expected (recorded): 200 with an empty body, and the trajectory still failed.
   e. Repeat the seal once more with a NEW ClientToken <tok2>.
      - Observed: the same 400.
      - Expected (recorded): 200 with an empty body, and the trajectory still failed.
   f. After each accepted mark, POST /update-reward for the pair and confirm it is still refused 400 ValidationException with the `to reward_received from current status: failed` sentence — the replay must write nothing.
3. Regression guard for the reconciliation: release five simultaneous POST /complete-rollout calls for one fresh pair with body {"TrajectoryId":"<id2>","Status":"failed"} and NO ClientToken — exactly one must answer 200 and the other four must answer 400 ValidationException with the `to failed from current status: failed` sentence (check sagemakerjobruntime.concurrent-failed-rollout-marks-once, which passes today and must keep passing).
