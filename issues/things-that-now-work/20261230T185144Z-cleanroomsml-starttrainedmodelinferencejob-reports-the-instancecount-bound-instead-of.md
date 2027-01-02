Issue-Source: trace-sweep-divergence
Issue-Trace: cleanroomsml-trained-model-inference-job-authorization-precedes-validation
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanroomsml-trained-model-inference-job-authorization-precedes-validation
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml|StartTrainedModelInferenceJob|4xx->4xx|$.message
Issue-Key: cleanroomsml|StartTrainedModelInferenceJob|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cleanroomsml|StartTrainedModelInferenceJob|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Trace-Services: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Commit: 1baede1a3f500f34068e22398cc2f77be2dff9d0

# cleanroomsml StartTrainedModelInferenceJob reports the instanceCount bound instead of the trained-model association refusal

> _Note: this issue was identified against the code base at commit `1baede1a3f500f34068e22398cc2f77be2dff9d0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTrainedModelInferenceJob

## Description
One root cause in the Clean Rooms ML control plane, grounded in one replayed wire fixture step.

Cause 1 of 1: StartTrainedModelInferenceJob enforces the modelled resourceConfig.instanceCount range before it resolves/authorizes the referenced trained model and its configured-model-algorithm association, so a request naming a trained model with no resolvable association is answered a 400 ValidationException on instanceCount instead of the 403 AccessDeniedException AWS returns.

AWS: Smithy StartTrainedModelInferenceJob declares AccessDeniedException (403), ConflictException (409), ResourceNotFoundException (404), ServiceQuotaExceededException (402), ThrottlingException (429) and ValidationException (400); InferenceResourceConfig$instanceCount targets Integer with @range {min 1, max 10} and @default 1, and trainedModelArn is @required with @length 20..2048 and the membership/trained-model ARN @pattern. The precedence itself is recorded behavior only (the model states no ordering between resource resolution and shape validation). When the trainedModelArn names a trained model for which no Configured Model Algorithm Association can be resolved, AWS refuses at resource resolution / resource-policy evaluation and never applies the instanceCount bound: HTTP 403, x-amzn-errortype AccessDeniedException, message `Configured Model Algorithm Association not found for Trained Model <trainedModelArn>. because no resource-based policy allows the cleanrooms-ml:StartTrainedModelInferenceJob action`. Fixed text: `Configured Model Algorithm Association not found for Trained Model `, then `. because no resource-based policy allows the cleanrooms-ml:StartTrainedModelInferenceJob action`. The only variable part is <trainedModelArn>, taken verbatim from the request's trainedModelArn (membership uuid, region, account and trained-model id inside it are per-run values, not part of the template); the action name is this operation's fixed cleanrooms-ml action.

Emulator: answers HTTP 400 with x-amzn-errortype ValidationException and message `1 validation error detected: Value at 'resourceConfig.instanceCount' failed to satisfy constraint: Member must have value less than or equal to 10` — the modelled @range check on instanceCount fires first and the trained model / association is never resolved or authorized.

Why: a caller gets a 400 client-input class where AWS gives a 403 authorization class, so SDK retry/credential-refresh and IAM-remediation paths that key on AccessDeniedException never fire, and error-code branching written against AWS takes the wrong arm. The response also names the wrong member entirely: a client correcting its request lowers instanceCount and the same call keeps failing, because the real refusal AWS reports is that no resource-based policy grants the action for the referenced trained model's association.

Fix: StartTrainedModelInferenceJob's handler/pre-handler ordering — resolve the trainedModelArn's configured-model-algorithm association and evaluate the resource policy before enforcing the modelled resourceConfig bounds, and emit the AccessDeniedException above for a trained model whose association cannot be resolved. This is the same precedence family as the open issue 'cleanroomsml resource-resolution refusals are preempted by input validation, and list-of-enum constraint messages are rendered at the wrong member path' (20261230T032905Z), whose Causes 1 and 2 cover StartAudienceGenerationJob and CreateTrainedModel; neither covers StartTrainedModelInferenceJob, and this step is reported by the replay with no owning issue. Note also the open issue 'REOPENS cleanroomsml StartTrainedModelInferenceJob ordering' (20261230T164144Z), which constrains the SAME operation's ordering from the other side (a request satisfying every modelled constraint must reach the collaboration's MODEL_INFERENCE payer rule rather than the resource gate); the fix must satisfy both — the resource/authorization gate precedes the resourceConfig shape bound here, while a request that passes resource resolution must still reach the payer rule.

Traces: cleanroomsml-trained-model-inference-job-authorization-precedes-validation#task#1.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (16 fixtures, 137 steps, 113 passed, 24 mismatched; 4 divergence clusters, all cleanroomsml, 3 of them already owned by 20261230T032905Z-cleanroomsml-resource-resolution-refusals-are-preempted-by-input.md).

Cause 1 — fixture cleanroomsml-trained-model-inference-job-authorization-precedes-validation, step task#1, StartTrainedModelInferenceJob:
  expected: HTTP 403, x-amzn-errortype AccessDeniedException, $.message = 'Configured Model Algorithm Association not found for Trained Model arn:aws:cleanrooms-ml:<region>:<account>:membership/<uuid>/trained-model/<id>. because no resource-based policy allows the cleanrooms-ml:StartTrainedModelInferenceJob action'
  actual:   HTTP 400, x-amzn-errortype: ValidationException, $.message = "1 validation error detected: Value at 'resourceConfig.instanceCount' failed to satisfy constraint: Member must have value less than or equal to 10"
  divergence keys: status, $.message, $headers.x-amzn-errortype

The ARN components in the expected message are per-run values; the requirement is the status (403), the error code (AccessDeniedException) and the message template quoted in the description.

## Steps to Reproduce
Replay the wire corpus (replay_wire_corpus) and re-run the fixture step named in Issue-Trace/Issue-Step. By hand against the emulator endpoint, with client-side parameter validation disabled:
1. Create a collaboration and membership (cleanrooms CreateCollaboration + CreateMembership).
2. Call StartTrainedModelInferenceJob on that membership with a trainedModelArn under the membership for which no configured-model-algorithm association can be resolved, AND resourceConfig.instanceCount above the modelled maximum of 10 (e.g. 11), with instanceType, outputConfiguration and dataSource otherwise well formed.
3. Observe HTTP 400 ValidationException "1 validation error detected: Value at 'resourceConfig.instanceCount' failed to satisfy constraint: Member must have value less than or equal to 10" instead of HTTP 403 AccessDeniedException 'Configured Model Algorithm Association not found for Trained Model <trainedModelArn>. because no resource-based policy allows the cleanrooms-ml:StartTrainedModelInferenceJob action'.
