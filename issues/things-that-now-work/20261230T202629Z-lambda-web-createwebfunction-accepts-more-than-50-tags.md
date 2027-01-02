Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-web-create-web-function-tag-count-stops-at-50-below-the-model-maximum
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-web-create-web-function-tag-count-stops-at-50-below-the-model-maximum lambda-web-create-web-function-tag-value-character-set lambda-web-create-web-function-tag-value-length-0-to-256
Issue-Shape-Id: com.amazonaws.lambdaweb#LambdaWeb
Issue-Key: lambda-web|CreateWebFunction|4xx->2xx|$.message
Issue-Key: lambda-web|CreateWebFunction|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda-web|CreateWebFunction|4xx->2xx|status
Issue-Key: lambda-web|GetWebFunction|4xx->2xx|$.message
Issue-Key: lambda-web|GetWebFunction|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda-web|GetWebFunction|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: d985ccf60c6c916b48b9d3e4de1ad3b9228b5383

# lambda-web CreateWebFunction accepts more than 50 tags, so the function is created and GetWebFunction serves it

> _Note: this issue was identified against the code base at commit `d985ccf60c6c916b48b9d3e4de1ad3b9228b5383`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebFunction

## Description
Two causes, both rooted in CreateWebFunction never enforcing the service's resource tag limit. The tag-count limit AWS enforces (51 tags and above are refused) is lower than the Smithy @length maximum on the Tags map, so a validator that only honours the modelled bound lets the request through and a function that AWS would never have created exists in emulator state for every later call.

Cause 1 of 2 - CreateWebFunction with more than 50 tags is accepted instead of refused.
AWS: CreateWebFunction (Smithy: CreateWebFunctionRequest.tags -> Tags, a map with @length min 0 max 200, key TagKey @length 1..128 @pattern ^[a-zA-Z0-9 _\.:/=+\-@]+$, value String @length 0..256; error ValidationException, errorKind client, httpError 400). The modelled map maximum is 200, but the service's enforced resource tag limit is lower: a CreateWebFunction request carrying 51 tags is rejected with HTTP 400 ValidationException (x-amzn-errortype header present) and the message "The number of tags exceeds the resource tag limit." - fixed text with no variable parts (recorded behavior only for the 50-tag threshold; the model states only the 200 bound). No function, revision or endpoint is created.
Emulator: the request is accepted. The replayed step returns HTTP 202 with a full CreateWebFunction success body; $.message is absent (expected "The number of tags exceeds the resource tag limit.", got None) and $headers.x-amzn-errortype is absent.
Why: a client that relies on AWS refusing an over-tagged create gets a 202 and a live function instead of a 400. Tag-budget handling, retry-on-validation-error paths and any test that asserts the limit all take the wrong branch, and the account is left holding a resource AWS would not have created.
Fix: CreateWebFunction's input validation - the tag-count check must apply the service's enforced limit of 50 (not just the Tags @length 200 bound) and raise ValidationException/400 with AWS's wording before any state is written.
Traces: lambda-web-create-web-function-tag-count-stops-at-50-below-the-model-maximum#task#9, plus task#10 of the same fixture and lambda-web-create-web-function-tag-value-character-set#task#9, #task#11, #task#13 and lambda-web-create-web-function-tag-value-length-0-to-256#task#9.

Cause 2 of 2 - GetWebFunction returns 200 for the function whose creation should have been refused.
AWS: GetWebFunction (Smithy: GetWebFunctionRequest.functionName @httpLabel, required, @length 1..256; GET /2025-03-07/web-functions/{functionName}; error ResourceNotFoundException, errorKind client, httpError 404). After a CreateWebFunction that was refused, the function does not exist, so GetWebFunction answers HTTP 404 ResourceNotFoundException (x-amzn-errortype header present) with the message "The function <functionArn> does not exist." - the fixed text is "The function " ... " does not exist.", and the only variable part is the function ARN built from the request's functionName plus the caller's partition/region/account (in the recording arn:aws:lambda:us-west-2:000000000000:web-function/sim2real-probe-lwtn-over-63bfa544, which is one run's value, not part of the requirement).
Emulator: GetWebFunction answers HTTP 200 with a function body; $.message and $headers.x-amzn-errortype are absent (expected 404 with the not-found message).
Why: the client's follow-up read confirms a function that AWS says does not exist, so cleanup, existence probes and idempotency logic all conclude the over-tagged create succeeded.
Fix: downstream of Cause 1 - once CreateWebFunction refuses the request without writing state, GetWebFunction's handler finds no function and its ResourceNotFoundException path serves 404; verify the not-found branch of GetWebFunction renders AWS's message template.
Traces: lambda-web-create-web-function-tag-count-stops-at-50-below-the-model-maximum#task#11, plus task#12 of the same fixture and lambda-web-create-web-function-tag-value-character-set#task#10, #task#12, #task#14 and lambda-web-create-web-function-tag-value-length-0-to-256#task#10.

## Evidence
Cause 1 (fixture lambda-web-create-web-function-tag-count-stops-at-50-below-the-model-maximum, step task#9, cluster of 6 steps):
  Expected: status 400, $.message = 'The number of tags exceeds the resource tag limit.', $headers.x-amzn-errortype present.
  Actual:   status 202, $.message missing (None), $headers.x-amzn-errortype missing.
  divergence_key: service=lambda-web|CreateWebFunction|status=400->202|keys=$.message,$headers.x-amzn-errortype,status

Cause 2 (same fixture, step task#11, cluster of 6 steps):
  Expected: status 404, $.message = 'The function <functionArn> does not exist.' (recorded as 'The function arn:aws:lambda:us-west-2:000000000000:web-function/sim2real-probe-lwtn-over-63bfa544 does not exist.'; the ARN is the request/state value, the rest is fixed text), $headers.x-amzn-errortype present.
  Actual:   status 200, $.message missing (None), $headers.x-amzn-errortype missing.
  divergence_key: service=lambda-web|GetWebFunction|status=404->200|keys=$.message,$headers.x-amzn-errortype,status

Model evidence: Smithy Tags @length max 200 (so the modelled bound alone cannot produce the refusal); CreateWebFunction errors include ValidationException (400); GetWebFunction errors include ResourceNotFoundException (404).

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Fixture lambda-web-create-web-function-tag-count-stops-at-50-below-the-model-maximum, step task#9: issue PUT /2025-03-07/web-functions (CreateWebFunction) with a valid functionName, revisionConfig and endpointConfig and 51 valid tags. The emulator answers 202 with a success body; AWS answers 400 ValidationException 'The number of tags exceeds the resource tag limit.'
4. Same fixture, step task#11: issue GET /2025-03-07/web-functions/{functionName} (GetWebFunction) for that same functionName. The emulator answers 200 with the function; AWS answers 404 ResourceNotFoundException 'The function <functionArn> does not exist.'
5. The same pair repeats in lambda-web-create-web-function-tag-value-character-set (task#9-#14) and lambda-web-create-web-function-tag-value-length-0-to-256 (task#9, #10).
