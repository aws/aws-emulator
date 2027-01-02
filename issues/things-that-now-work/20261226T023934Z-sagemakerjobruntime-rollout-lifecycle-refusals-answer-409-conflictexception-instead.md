Issue-Source: trace-sweep-divergence
Issue-Trace: sagemakerjobruntime-failed-rollout-seals-trajectory
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemakerjobruntime-failed-rollout-seals-trajectory
Issue-Shape-Id: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Key: sagemakerjobruntime|CompleteRollout|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: sagemakerjobruntime|CompleteRollout|4xx->4xx|status
Issue-Key: sagemakerjobruntime|UpdateReward|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: sagemakerjobruntime|UpdateReward|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Trace-Services: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 3e18d6b694982dff1d8fbff9d04e87ab6e7ed846

# sagemakerjobruntime rollout lifecycle refusals answer 409 ConflictException instead of the recorded 400 ValidationException

> _Note: this issue was identified against the code base at commit `3e18d6b694982dff1d8fbff9d04e87ab6e7ed846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteRollout

## Description
Both rollout-lifecycle operations of this crate report a transition the trajectory's current status does not admit through the modelled ConflictException (HTTP 409). The recording shows AWS refusing exactly those calls with HTTP 400 and the operation's modelled ValidationException, carrying the SAME refusal sentence the emulator already produces. Only the status code and the error class diverge, which is why the body key does not appear in the replay detail at all: the emulator's message text matches, its error identity does not. This is a single mis-classification applied in one place per handler, so the two causes below are one fault with two sites.

Cause 1 of 2 — CompleteRollout: a seal of a trajectory whose current status does not admit the requested transition. Fixture `sagemakerjobruntime-failed-rollout-seals-trajectory`, step `task#3` (same cluster: `task#4`).
AWS: recorded behavior only for the CHOICE of error — the model (`smithy_query(query="operation",operation="CompleteRollout")`, model `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/smithy-model/com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice.json`) declares BOTH `{"shape":"ValidationException","errorKind":"client","httpError":400}` and `{"shape":"ConflictException","errorKind":"client","httpError":409}` on `CompleteRollout` (POST `/complete-rollout`, success 200) and says nothing about which one a non-admitted lifecycle transition takes. The recording settles it: the step is answered HTTP `400` with the `x-amzn-errortype` header naming the modelled 400 error (ValidationException), not ConflictException. The message is the lifecycle transition sentence: fixed text `Cannot transition trajectory `, ` to `, ` from current status: `, with the variable parts taken from the request and the store — the request's own `TrajectoryId`, the `Status` the call asks for, and the status the stored trajectory currently holds. Those variable parts are filled per request; no recorded id or status value is itself part of the requirement.
Emulator: HTTP `409` with `x-amzn-errortype: ConflictException` — replay reports `status: expected 400, got 409` and `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ConflictException')`. The refusal is produced by the shared admission helper and then wrapped: `crate::state::admit_lifecycle_transition(current, target, || crate::state::seal_refusal_message(...)).map_err(|refused| conflict(refused.into_message()))?`.
Why: a client that branches on the error class — an SDK's modelled error match, a retry policy that treats ConflictException as a contendable/retryable conflict and ValidationException as a terminal client fault, or a test asserting the refusal — takes the wrong branch. The call is reported as a concurrency conflict worth retrying when AWS reports an invalid request that will never succeed, so a worker that double-seals a rollout retries forever instead of failing fast.
Fix: the operation's handler — the error constructor the non-admitted-transition refusal is reported through must be the modelled 400 ValidationException, not `conflict(...)`; the sentence itself is already correct and must be preserved verbatim.
Traces: sagemakerjobruntime-failed-rollout-seals-trajectory#task#3, sagemakerjobruntime-failed-rollout-seals-trajectory#task#4.

Cause 2 of 2 — UpdateReward: a reward submission against a trajectory whose current status does not admit the reward-received transition. Fixture `sagemakerjobruntime-failed-rollout-seals-trajectory`, step `task#5`.
AWS: recorded behavior only for the CHOICE of error — `smithy_query(query="operation",operation="UpdateReward")` declares the same error set (`ValidationException` 400 and `ConflictException` 409; POST `/update-reward`, success 200) without stating which covers a non-admitted transition. The recording answers the step HTTP `400` with the error-type header naming the modelled 400 error, body carrying the same lifecycle transition sentence (fixed text `Cannot transition trajectory `, ` to `, ` from current status: `; variable parts: the request's `TrajectoryId`, the target status the operation transitions to, and the trajectory's stored current status).
Emulator: HTTP `409` with `x-amzn-errortype: ConflictException` — replay reports `status: expected 400, got 409` and `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ConflictException')`. Same wrapper as Cause 1: `admit_lifecycle_transition(current, target, || transition_message(...)).map_err(|refused| conflict(refused.into_message()))?`.
Why: identical to Cause 1 — a client submitting rewards for a rollout that was never sealed, was sealed terminal, or was already rewarded is told it hit a conflict (retry) rather than an invalid request (stop), so duplicate-submission and reconciliation logic written against AWS misbehaves.
Fix: the operation's handler — report the non-admitted transition through the modelled 400 ValidationException, keeping the existing sentence.
Traces: sagemakerjobruntime-failed-rollout-seals-trajectory#task#5.

Already-filed issues that do NOT cover these: the two RESOLVED issues `20261220T231056Z-sagemakerjobruntime-completerollout-error-response--r4.md` ("Answer the modelled ConflictException (409) for a seal that conflicts with the trajectory's current status") and `20261220T231056Z-sagemakerjobruntime-updatereward-error-response--r2.md` asked for exactly the 409 the corpus now contradicts; a resolved issue never covers a failure. The OPEN issue `20261225T163012Z-sagemakerjobruntime-completerollout-a-repeated-seal-of-an-already.md` owns step `task#2` only (a re-seal answered 200 with no refusal at all) and is skipped here.

## Evidence
Replay summary: trace_set_id `simparity-wire-aws-v1`, emulator_up true, 31 steps, 27 passed, 4 mismatched, score 87.1%.

Cluster A (verdict `mismatch`, key `service=sagemakerjobruntime|CompleteRollout|status=400->409|keys=$headers.x-amzn-errortype,status`), fixture `sagemakerjobruntime-failed-rollout-seals-trajectory`, step `task#3`, also affecting `task#4`:
- status: expected 400, got 409
- $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ConflictException')
- response body matched: the expected refusal sentence is served, only its status/error class is wrong.

Cluster B (verdict `mismatch`, key `service=sagemakerjobruntime|UpdateReward|status=400->409|keys=$headers.x-amzn-errortype,status`), fixture `sagemakerjobruntime-failed-rollout-seals-trajectory`, step `task#5`:
- status: expected 400, got 409
- $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ConflictException')

Model: both operations declare ValidationException (400) and ConflictException (409); the recording selects the 400 ValidationException for a lifecycle transition the trajectory does not admit.

Emulator code for the behavior:
- `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/ops/complete_rollout.rs:365-368` — `admit_lifecycle_transition(...).map_err(|refused| conflict(refused.into_message()))?`
- `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/ops/update_reward.rs:323-326` — the same `conflict(...)` wrapper
- `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/state.rs` — `admit_lifecycle_transition`, `seal_refusal_message`, `transition_message` build the (correct) sentence.

## Steps to Reproduce
1. Replay fixture `sagemakerjobruntime-failed-rollout-seals-trajectory` against the emulator; the divergences are steps `task#3`, `task#4` (CompleteRollout) and `task#5` (UpdateReward).
2. By hand, Cause 1: POST `/complete-rollout` with header `X-Amzn-SageMaker-Job-Arn: arn:aws:sagemaker:<region>:<account>:job/<category>/<name>` and body `{"TrajectoryId":"<id>","Status":"failed","ClientToken":"<tok1>"}` to seal the trajectory (200). Then POST `/complete-rollout` again for the same pair with a DIFFERENT `ClientToken` (so the idempotency short-circuit does not apply), e.g. `{"TrajectoryId":"<id>","Status":"failed","ClientToken":"<tok2>"}`.
   - Observed: 409 with `x-amzn-errortype: ConflictException`.
   - Expected (recorded): 400 with `x-amzn-errortype` naming the modelled ValidationException and body `{"Message":"Cannot transition trajectory <TrajectoryId> to <requested status> from current status: <stored status>"}`.
3. By hand, Cause 2: POST `/update-reward` with the same JobArn header and body `{"TrajectoryId":"<id>","Rewards":[<one score per captured turn>],"ClientToken":"<tok3>"}` for a trajectory whose current status does not admit the reward-received transition (e.g. the trajectory sealed `failed` above).
   - Observed: 409 with `x-amzn-errortype: ConflictException`.
   - Expected (recorded): 400 with `x-amzn-errortype` naming the modelled ValidationException and the same `Cannot transition trajectory ...` sentence.
4. In both cases the response BODY already matches the recording; only the HTTP status and the error type diverge.
