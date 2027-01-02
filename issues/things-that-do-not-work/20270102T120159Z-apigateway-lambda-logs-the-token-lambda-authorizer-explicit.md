Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation
Issue-Key: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation|_stays_absent#22|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: e45e29df9d8977c1ac8ea9d30f877aba15cbeb4a

# apigateway__lambda__logs: the TOKEN Lambda-authorizer explicit-Deny path reaches no verdict — the deny/allow scenario is cut at the 60 s ceiling, so nothing proves a denied request is refused 403 and never reaches the backend

> _Note: this issue was identified against the code base at commit `e45e29df9d8977c1ac8ea9d30f877aba15cbeb4a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthorizer

## Description
Cause 1 of 1: a REST method with authorizationType CUSTOM backed by a TOKEN Lambda authorizer never reaches a verdict on the one observable that separates 'authorizer denied' from 'authorizer ignored'.
Failing check id: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation

AWS: CreateAuthorizer with type=TOKEN, identitySource=method.request.header.Authorization and authorizerResultTtlInSeconds=0 wires a Lambda authorizer to a method put with authorizationType=CUSTOM/authorizerId. On invoke, API Gateway calls the authorizer with authorizationToken and methodArn and evaluates the returned IAM policy document: an Effect of Deny for execute-api:Invoke on that methodArn makes API Gateway answer the caller 403 with its explicit-deny body — the fixed text is API Gateway's "User is not authorized to access this resource with an explicit deny" message class (the check asserts case-insensitively on the fixed substring "not authorized"); its variable parts are the principal/resource taken from the request and policy. The AWS_PROXY backend integration MUST NOT be invoked for that request (no backend log line), and the request MUST still be written to the stage's accessLogSettings destination with $context.status 403 and $context.path. An Allow for the same methodArn yields 200 from the backend. Recorded behavior only for the precise body text; the 403 status and the never-invoked backend are the requirements.

Emulator: `Check timed out after 60.0s`. The scenario reaches NO verdict — the emulator answered nothing within the replay budget, so none of (403 for the denied token, the explicit-deny message, the absence of a BACKEND-INVOKED marker in the backend function's /aws/lambda/<fn> log group, the 200 + marker for the allowing token, the access-log record carrying $context.requestId/status/path) is observed. The request to the authorizer-protected route is polled accepting 200/401/403 and never settles.

Why: this is the overly-permissive class. A client that protects a route with a Lambda authorizer and relies on an explicit Deny to stop the backend gets neither the refusal nor any answer at all: the call hangs instead of being refused 403, and there is no evidence the backend was not run — a denied caller may in fact be reaching the integration. Authorization tests built on this path hang rather than pass or fail.

Fix: the REST data plane's custom-authorizer path — invoking the TOKEN authorizer Lambda with authorizationToken/methodArn, evaluating the returned policyDocument (honouring authorizerResultTtlInSeconds=0, i.e. no caching), short-circuiting to a 403 explicit-deny gateway response BEFORE the AWS_PROXY integration is dispatched, and emitting the access-log record for the refused request — together with whatever in that path currently prevents the invoke from answering at all.

Traces: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation.

Note: the service heading the suite lists this check under is the composite apigateway__lambda__logs (the check declares SERVICES = ["apigateway", "lambda", "logs"]); the defect is in the apigateway REST data plane.

## Evidence
Expected (real AWS): GET <invoke-url>/secure with header Authorization: deny-me returns HTTP 403 whose body contains API Gateway's explicit-deny text (fixed text matched case-insensitively on "not authorized"; principal/resource are values from the request and the authorizer's policy), the backend Lambda's log group /aws/lambda/<backend> never gains a "BACKEND-INVOKED <marker>" event, and the stage's access log gains a record with $context.requestId, $context.status 403 and $context.path. The same GET with Authorization: allow-me returns 200 and the marker appears.

Actual (replay): Check timed out after 60.0s — no verdict. The poll of the authorizer-protected route (accepting 200, 401 or 403) never produced an accepted status inside the replay budget, so the emulator produced no status code, no error body and no log evidence at all. A 200 here would mean the emulator ignored the authorizer's policy document; the emulator instead produced nothing.

## Steps to Reproduce
1. Create two Python Lambda functions: an authorizer returning {"principalId": "...", "policyDocument": {"Version": "2012-10-17", "Statement": [{"Action": "execute-api:Invoke", "Effect": "Allow" if event["authorizationToken"] == "allow-me" else "Deny", "Resource": event["methodArn"]}]}}, and a backend that prints "BACKEND-INVOKED " + os.environ["MARKER"] and returns 200.
2. Create a CloudWatch log group for access logs and set the apigateway account-level cloudwatchRoleArn (UpdateStage refuses accessLogSettings without it).
3. CreateRestApi; CreateAuthorizer(type="TOKEN", authorizerUri=arn:aws:apigateway:<region>:lambda:path/2015-03-31/functions/<authorizer arn>/invocations, identitySource="method.request.header.Authorization", authorizerResultTtlInSeconds=0); AddPermission on the authorizer function for arn:aws:execute-api:<region>:<account>:<apiId>/authorizers/<authorizerId>.
4. CreateResource pathPart="secure"; PutMethod httpMethod=GET, authorizationType="CUSTOM", authorizerId=<id>; PutIntegration type="AWS_PROXY", integrationHttpMethod="POST", uri pointing at the backend function; AddPermission on the backend for arn:aws:execute-api:<region>:<account>:<apiId>/*/*.
5. CreateDeployment to stage "test" with accessLogSettings={destinationArn: <log group arn>, format: '{"requestId":"$context.requestId","status":"$context.status","path":"$context.path"}'}.
6. GET <invoke-url>/test/secure with header Authorization: deny-me — expect 403 with the explicit-deny body; then FilterLogEvents on /aws/lambda/<backend> and assert "BACKEND-INVOKED <marker>" stays absent. Repeat with Authorization: allow-me — expect 200 and the marker present.
Replay: behavioral check apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation.
