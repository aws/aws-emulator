Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-web.create-web-function-endpoint-name-longer-than-64-characters-rejected
Issue-Shape-Id: com.amazonaws.lambdaweb#LambdaWeb
Issue-Key: lambda-web.create-web-function-endpoint-name-longer-than-64-characters-rejected|run#14|AssertionError|assert message == (
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: 756253f05f9cbfa1c7431ba799c70627ab479ad6

# lambda-web CreateWebFunction: a 65-character endpointConfig.endpointName is refused with a generic length message instead of AWS's invalid-endpoint-ARN wording

> _Note: this issue was identified against the code base at commit `756253f05f9cbfa1c7431ba799c70627ab479ad6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebFunction

## Description
Cause 1 of 1: CreateWebFunction refuses an endpointConfig.endpointName longer than 64 characters (but within the modeled 256-character @length bound) with an emulator-authored constraint sentence rather than the message AWS serves for that refusal. Failing check: lambda-web.create-web-function-endpoint-name-longer-than-64-characters-rejected.

AWS: Smithy (services/service-com-amazonaws-lambdaweb-lambdaweb) models CreateWebFunctionRequest.endpointConfig -> EndpointConfig.endpointName as target EndpointName with @length {min: 1, max: 256} and @required; CreateWebFunction declares ValidationException (client, httpError 400). The member's own documentation states the service limit separately from that constraint: "The name of the endpoint. The name can contain letters, numbers, hyphens (-), and underscores (_), and can't begin or end with a hyphen or an underscore. The name is limited to 64 characters in length." So the 64-character ceiling is NOT a modeled constraint — it is enforced after the modeled 256 bound, when the service builds the endpoint ARN from the name, the function name, the region and the account. The two bounds therefore produce two DIFFERENT refusals, and the recorded behavior for each is:
  * length > 256 — ValidationException whose message is the standard constraint report: "1 validation error detected: Value '<endpointName>' at 'endpointConfig.endpointName' failed to satisfy constraint: Member must have length less than or equal to 256". Fixed text: "1 validation error detected: Value '", "' at 'endpointConfig.endpointName' failed to satisfy constraint: Member must have length less than or equal to 256"; the only variable part is the rejected endpointName value from the request. The emulator already serves this one correctly.
  * 64 < length <= 256 — ValidationException whose message is the invalid-endpoint-ARN sentence: "The endpoint ARN <endpointName> with the function name <functionName>, the region <region> and the account id <accountId> is invalid." Fixed text: "The endpoint ARN ", " with the function name ", ", the region ", " and the account id ", " is invalid."; the four variable parts are the request's endpointConfig.endpointName, the request's functionName, the caller's region and the caller's account id — never literal values from any one run.

Emulator: for a 65-character endpointName the emulator answers ValidationException (the code is right) with the message 'Member must have length less than or equal to 64: endpointName'. That is neither AWS wording nor either AWS message template: it names the member as a bare suffix, declares a 64-character @length constraint the model does not carry, omits the rejected value, and omits the function name, region and account id entirely. It shows the emulator implementing the documented 64-character limit as a plain model-style length check on the member instead of as the endpoint-ARN construction failure it is in AWS.

Why: a client that branches on the refusal text — or an operator reading it — is told the request broke a 64-character member constraint, when AWS tells it the endpoint ARN assembled from the name plus the function name, region and account id is invalid. Message-matching clients (retry/repair logic, test suites, CLI output assertions) that key on AWS's sentence see no match, and the diagnostic loses the three identifiers AWS includes, so the caller cannot tell which function/region/account the rejected ARN belonged to. It also conceals that the 256-bound and the 64-bound are distinct refusals with distinct wording.

Fix: CreateWebFunction's request validation for endpointConfig.endpointName in the lambda-web handler. Keep the modeled @length 1..256 check and its "1 validation error detected: ..." rendering, then add the separate service-level stage that rejects a name over 64 characters while building the endpoint ARN, emitting ValidationException with the invalid-endpoint-ARN template filled from the request's endpointName and functionName plus the caller's region and account id. Do not express the 64-character rule as a member length constraint.

Traces: lambda-web.create-web-function-endpoint-name-longer-than-64-characters-rejected (assertion at check line 229: "unexpected message for a 65-character endpointName: 'Member must have length less than or equal to 64: endpointName'").

## Evidence
Check: lambda-web.create-web-function-endpoint-name-longer-than-64-characters-rejected [mismatch]

Request: CreateWebFunction with endpointConfig = {endpointName: 'e'*65, endpointType: 'HomeRegion', authType: 'IamAuth'}, a valid functionName, revisionConfig and serviceConfig.executionRoleArn.

Expected (AWS):
  Error code: ValidationException (HTTP 400)
  Message:    "The endpoint ARN <endpointName> with the function name <functionName>, the region <region> and the account id <accountId> is invalid."
              fixed text: "The endpoint ARN " / " with the function name " / ", the region " / " and the account id " / " is invalid."
              variable: endpointName and functionName from the request, region and account id of the caller.

Actual (emulator):
  Error code: ValidationException (matches)
  Message:    "Member must have length less than or equal to 64: endpointName"

AssertionError raised at check_lambda_web_create_web_function_endpoint_name_longer_than_64_characters_rejected.py line 229:
  AssertionError: unexpected message for a 65-character endpointName: 'Member must have length less than or equal to 64: endpointName'

Contrast — the same check's preceding step passes: a 257-character endpointName is refused ValidationException with "1 validation error detected: Value '<value>' at 'endpointConfig.endpointName' failed to satisfy constraint: Member must have length less than or equal to 256", so only the 64-character (service-level/endpoint-ARN) refusal is misworded.

Model evidence: EndpointConfig.endpointName -> EndpointName, @required, @length {min: 1, max: 256}; member doc: "... The name is limited to 64 characters in length." CreateWebFunction errors include ValidationException (client, httpError 400).

## Steps to Reproduce
1. Create an IAM execution role assumable by lambda.amazonaws.com and a versioned S3 bucket holding the web-function code zip (readable by Lambda), as the check does.
2. Call lambda-web CreateWebFunction with a valid functionName and revisionConfig/serviceConfig, and endpointConfig = {"endpointName": "e" * 65, "endpointType": "HomeRegion", "authType": "IamAuth"}.
3. Observe the ClientError: code is ValidationException, message is "Member must have length less than or equal to 64: endpointName".
4. AWS instead answers ValidationException with "The endpoint ARN <the 65-character name> with the function name <functionName>, the region <region> and the account id <accountId> is invalid."
5. For contrast, repeat with endpointName = "m" * 257 and observe the correctly worded "1 validation error detected: Value '...' at 'endpointConfig.endpointName' failed to satisfy constraint: Member must have length less than or equal to 256".
