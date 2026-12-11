Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.resource-policy-update-takes-effect-only-after-redeploy apigateway.disabled-default-endpoint-keeps-serving-until-the-api-is-redeployed apigateway.put-gateway-response-needs-an-existing-api-and-a-redeploy-to-reach-the-stage apigateway.create-rest-api-policy-explicit-deny-refuses-signed-invoke-until-replaced apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.resource-policy-update-takes-effect-only-after-redeploy|run#21|AssertionError|assert before == [(200, None, json.dumps({"at": "door"}))] * 3, (
Issue-Key: apigateway.disabled-default-endpoint-keeps-serving-until-the-api-is-redeployed|run#17|AssertionError|assert off == [], (
Issue-Key: apigateway.put-gateway-response-needs-an-existing-api-and-a-redeploy-to-reach-the-stage|run#35|AssertionError|assert (status, json.loads(text), "x-refusal" in headers) == (
Issue-Key: apigateway.create-rest-api-policy-explicit-deny-refuses-signed-invoke-until-replaced|run#33|AssertionError|assert (status, got) == (403, "User: <caller> is not authorized to perform: execute-api:Invoke"
Issue-Key: apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke|run#31|AssertionError|assert headers.get("x-amzn-ErrorType") == "AccessDeniedException", (
Issue-Key: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals|run#25|AssertionError|assert unsigned == (403, None, '{"message":"Missing Authentication Token"}\n'), (
Issue-Key: apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals|_settled#18|Timeout|time.sleep(1 if streak else 2)
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigateway execute-api authorization: 4 causes — the stage serves live config instead of the deployed snapshot, a resource-policy explicit Deny does not refuse a signed invoke, refusals carry no x-amzn-ErrorType, and custom gateway responses are not applied

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateRestApi

## Description
FOUR net-new causes where the deployed stage's authorization and refusal shaping diverge. All four must be closed before this issue is submitted.

Cause 1 of 4: a deployed stage answers from the API's LIVE configuration instead of the deployment snapshot it was created from.
AWS: a stage serves the snapshot captured by the deployment it points at. Changes to the API's resource policy, to disableExecuteApiEndpoint, and to gateway responses do not reach a stage until a new deployment is created. Recorded behaviour in these checks: before the redeploy the stage keeps answering exactly as it did (200 from the integration for the still-permissive policy; the first deployment's marker body for the API whose default endpoint was just disabled; the UNCUSTOMISED 403 {"message":"Missing Authentication Token"} refusal for a gateway response that was only just put).
Emulator: applies each change immediately — the pre-redeploy GET of the policy-denied path answered 403 with the explicit-deny body, the API whose default endpoint was disabled answered 403 {"message":"Forbidden"} on 5 of 5 reads before any redeploy, and the just-put gateway response was already serving its custom 401 body with its custom header.
Why: the snapshot is the whole point of deployments — operators change configuration on an API and rely on nothing happening to live traffic until they deploy. An emulator that applies edits live makes staged rollouts, canaries and 'edit then deploy' runbooks untestable, and in the disable-default-endpoint case it takes a serving stage down immediately.
Fix: the execute-api request path's configuration lookup, plus the deployment snapshotting in state — resolve the policy, endpoint-disable flag and gateway responses from the deployment the stage points at, and capture them at CreateDeployment rather than reading current API state per request.
Traces: apigateway.resource-policy-update-takes-effect-only-after-redeploy, apigateway.disabled-default-endpoint-keeps-serving-until-the-api-is-redeployed, apigateway.put-gateway-response-needs-an-existing-api-and-a-redeploy-to-reach-the-stage.

Cause 2 of 4: a REST API resource policy whose Deny statement covers the invoked path does not refuse a SigV4-signed invoke.
AWS: the resource policy is evaluated for every execute-api invoke. An explicit Deny covering the resource refuses the call with 403 and the explicit-deny message naming the caller and the (masked) method ARN — the body AWS serves is {"Message":"User: <caller-arn> is not authorized to perform: execute-api:Invoke on resource: <method ARN> with an explicit deny in an identity-based policy"}, with the caller ARN and resource ARN taken from the request and the policy; the refusal also carries x-amzn-ErrorType.
Emulator: a signed GET of the denied path answered 200 with the integration's body ('{"path": "sealed"}'), i.e. the explicit Deny is not consulted for a signed caller at all.
Why: this is an authorization bypass. A policy an operator wrote to seal a path is ignored for exactly the callers it is meant to constrain, so an emulator-passing deployment serves data AWS would refuse.
Fix: the execute-api authorizer stage's resource-policy evaluation — evaluate the API's resource policy (from the deployed snapshot, see cause 1) for signed callers as well as anonymous ones, and refuse on an explicit Deny.
Traces: apigateway.create-rest-api-policy-explicit-deny-refuses-signed-invoke-until-replaced.

Cause 3 of 4: a resource-policy refusal carries no x-amzn-ErrorType response header.
AWS: execute-api refusals carry the x-amzn-ErrorType header naming the exception class alongside the JSON body; for a policy refusal of an anonymous invoke the header is present.
Emulator: the refusal's x-amzn-ErrorType was None (header absent) even though the 403 was served.
Why: SDKs and clients classify gateway refusals from x-amzn-ErrorType; without it a 403 cannot be distinguished from an application 403, and retry/alerting logic takes the wrong branch.
Fix: the execute-api refusal serializer — set x-amzn-ErrorType on every gateway-generated refusal response, including resource-policy denials.
Traces: apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke.

Cause 4 of 4: PutGatewayResponse customisations are not applied to the refusals they are registered for.
AWS: a gateway response customised with PutGatewayResponse (e.g. MISSING_AUTHENTICATION_TOKEN, ACCESS_DENIED, THROTTLED, QUOTA_EXCEEDED) replaces the default refusal's status code, body template and response parameters once the API is redeployed; an unsigned call to an AWS_IAM method then receives the customised status/body/headers rather than the default (403, {"message":"Missing Authentication Token"}).
Emulator: the deployed stage answered the DEFAULT refusal (403, no x-amzn-ErrorType, '{"message":"Missing Authentication Token"}') for the customised policy/signature refusal, and the throttle/quota variant never reached its asserted state inside the check's budget (killed at 60 s) — no customised refusal is ever served.
Why: gateway responses are how an API presents errors to its own clients (CORS headers, branded error bodies, mapped status codes). Serving the default shape means every error contract a customer builds on top of API Gateway is wrong, and the 4xx/5xx mapping their clients parse never appears.
Fix: the execute-api refusal path — look the refusal's response type up in the deployed snapshot's gateway responses and apply its statusCode, responseTemplates and responseParameters (with $context.error.* available) before serving.
Traces: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals, apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals.

## Evidence
Behavioral suite, all under '### apigateway', none 'ALREADY FILED' or 'OWNED by'.

Cause 1:
  [mismatch] apigateway.resource-policy-update-takes-effect-only-after-redeploy — 'GET /door before the redeploy answered [(403, \'{"Message":"User: anonymous is not authorized to perform: execute-api:Invoke on resource: arn:aws:execute-api:us-west-2:...\'), x3]; expected 200 from the integration each time'
  [mismatch] apigateway.disabled-default-endpoint-keeps-serving-until-the-api-is-redeployed — 'the disabled but not redeployed API stopped serving its first deployment; 5 of 5 reads were not its marker: [(403, \'{"message":"Forbidden"}\') ...]'
  [mismatch] apigateway.put-gateway-response-needs-an-existing-api-and-a-redeploy-to-reach-the-stage — 'before a redeploy the stage served 401 \'{"refusal":"MISSING_AUTHENTICATION_TOKEN"}\' with x-refusal=\'unsigned\'; the deployed snapshot predates the customization'

Cause 2: [mismatch] apigateway.create-rest-api-policy-explicit-deny-refuses-signed-invoke-until-replaced — 'a signed GET of the denied path answered 200 \'{"path": "sealed"}\', expected 403 with the explicit-deny message naming the caller and the masked resource ARN'

Cause 3: [mismatch] apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke — 'refusal x-amzn-ErrorType was None'

Cause 4: [mismatch] apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals — 'an unsigned call to the AWS_IAM method answered (403, None, \'{"message":"Missing Authentication Token"}\')' (status, x-amzn-ErrorType, body); [mismatch] apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals — 'Check timed out after 60.0s' with no customised refusal observed.

Region, account, API ids, ports and the generated marker bodies in these messages are per-run values; the statuses, the error bodies and the presence/absence of the customisation are the requirements.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Cause 1: deploy a stage, then (a) replace the API's resource policy with one that denies the path, (b) set disableExecuteApiEndpoint=true, (c) PutGatewayResponse for MISSING_AUTHENTICATION_TOKEN — in each case GET the stage BEFORE creating a new deployment. Expect the pre-change behaviour (200 / first deployment's marker / default 403 refusal); actual: the change is already in force.
3. Cause 2: CreateRestApi with a policy whose Deny covers /sealed, deploy, then issue a SigV4-signed GET of /sealed. Expect 403 with the explicit-deny message; actual 200 from the integration.
4. Cause 3: same API, anonymous GET of the denied path. Expect the 403 to carry x-amzn-ErrorType; actual the header is absent.
5. Cause 4: PutGatewayResponse for MISSING_AUTHENTICATION_TOKEN (and THROTTLED/QUOTA_EXCEEDED) with a custom status, body template and response parameter, redeploy, then make the refused call. Expect the customised status/body/headers; actual the default refusal.
