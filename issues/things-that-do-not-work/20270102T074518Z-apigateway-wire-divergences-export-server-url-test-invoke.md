Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-stage-method-settings-duplicate-spelling
Issue-Step: teardown#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-stage-method-settings-duplicate-spelling apigateway-deploy-and-export-api-definition apigateway-iam-auth-agreement-endpoint-method-discovery apigateway-test-invoke-lambda-proxy-echo apigw-envelope-test-invoke-request-validator-body apigw-envelope-test-invoke-selection-pattern-mapped-status apigateway-authorizer-cognito-test-invoke apigw-envelope-api-keys-position-walk
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|DeleteRestApi|4xx->2xx|status
Issue-Key: apigateway|GetExport|2xx->2xx|$
Issue-Key: apigateway|TestInvokeMethod|2xx->2xx|$.log
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.log
Issue-Key: apigateway|GetApiKeys|2xx->2xx|$.position
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: e4da41f0ebf4e80957a3afaa73578519fb119f58

# apigateway wire divergences: export server URL, test-invoke execution log, api-key position cursor and delete-of-absent-API status (5 causes)

> _Note: this issue was identified against the code base at commit `e4da41f0ebf4e80957a3afaa73578519fb119f58`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetExport

## Description
Five net-new wire divergences in the API Gateway REST control plane, replayed from corpus simparity-wire-aws-v1 against the emulator built from this checkout. They are bundled because they all belong to the apigateway service; a fixer must close ALL FIVE before submitting. None of them is carried by an open issue: 20261206T060927Z-apigateway-control-plane-reads-are-refused-403-accessdenied.md owns the three 403/AccessDenied clusters in the same sweep (GetRestApi/GetApiKeys) and nothing else; 20261125T063702Z-apigateway-createapi-and-reimportapi-publish-apiendpoint-as-a.md and 20261127T014922Z-...-apigatewayv2-getapi-publishes-apiendpoint-as-a-path-style.md concern CreateApi/ReimportApi/GetApi apiEndpoint, not GetExport's exported document, and carry none of these replay keys.

Cause 1 of 5: DeleteRestApi answers 202 Accepted for a REST API identifier that AWS reports as not found.
AWS: Smithy - DeleteRestApi DELETE /restapis/{restApiId}, success status 202, modelled errors BadRequestException(400), ConflictException(409), NotFoundException(404) ("The requested resource is not found. Make sure that the request URI is correct."), TooManyRequestsException(429), UnauthorizedException(401). A delete addressed to an identifier that resolves to no API in the caller's account is refused 404 NotFoundException with x-amzn-ErrorType: NotFoundException - the 202 is reserved for a delete AWS actually accepted. The recorded step asserts only the status (404); the message text is not asserted at this step, so only the status and error class are the requirement here.
Emulator: answers HTTP 202 with an empty body at the same point of the same session - every step of this fixture before it matched AWS byte for byte, so the divergence is the emulator still resolving an identifier AWS no longer resolves.
Why: idempotent teardown and destroy paths (CloudFormation/CDK/Terraform delete, a retried cleanup, a `delete-rest-api` issued twice) use the 404 to confirm the resource is gone. Against the emulator the second delete is reported as newly accepted, so a client cannot distinguish "deleted just now" from "already absent", and a reconciler concludes an API still exists (and keeps waiting for it to disappear) where AWS has told it there is nothing there.
Fix: the DeleteRestApi handler's not-found guard and the state it reads. The handler does refuse an unknown id (it returns NotFoundException when `store.rest_apis` has no such key), so the defect is upstream of the guard: the record is still present in service state at this point of the session. Hypothesis: the delete-acceptance path leaves the API resolvable (the accepted-delete/referenceable window), or an earlier step of the session created a record AWS did not, so the guard never fires.
Traces: apigateway-stage-method-settings-duplicate-spelling#teardown#12 (expected 404, got 202).

Cause 2 of 5: GetExport renders the exported OpenAPI document's `servers[0].url` as a path-style loopback URL instead of the stage's execute-api invoke URL.
AWS: Smithy - GetExport GET /restapis/{restApiId}/stages/{stageName}/exports/{exportType}, output ExportResponse{contentType, contentDisposition, body (blob, httpPayload)}. For an oas30/swagger export, the document's single server entry is the stage's invoke URL: scheme https, host `<rest-api-id>.execute-api.<region>.amazonaws.com` - the API id is the FIRST LABEL of an execute-api host - and path exactly `/{basePath}`, with `variables.basePath.default` set to the stage name. The recorded body shows that form (host built from the API id and the region, path `/{basePath}`, basePath default "prod"); the particular API id, region and stage in the recording are session values, not part of the requirement.
Emulator: emits `https://<listener-host>:<port>/_aws/execute-api/<rest-api-id>/{basePath}` - the API id is moved out of the host into an `/_aws/execute-api/<id>` path prefix and the host is the bare listener authority. Every other line of the exported document (openapi version, info, paths, components, x-amazon-apigateway-security-policy) matches.
Why: the exported definition is consumed as a contract - re-imported into another API, handed to a client generator, published as a portal/SDK spec, or used to build request URLs. A server URL carrying a path prefix and no api-id host label produces request targets whose path is wrong for AWS and whose `basePath` variable no longer means the stage, so generated clients and re-imports built against the emulator do not work against AWS (and vice versa). The requirement is the URL's FORM, not the concrete host: a host whose first label is the API id and whose path is only `/{basePath}`.
Fix: the GetExport handler's export serializer (the component that renders the `servers` block of an oas30/swagger export), which must compose the stage invoke URL the same way the API's published endpoint is composed rather than a path-style local URL.
Traces: apigateway-deploy-and-export-api-definition#task#6 (expected the execute-api host form, got the `/_aws/execute-api/<id>` path form).

Cause 3 of 5: TestInvokeMethod's reported execution log does not match the log AWS records for the same simulation - 6 steps across 4 fixtures.
AWS: Smithy - TestInvokeMethod POST /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}, output member `log` = "The API Gateway execution log for the test invoke request" (model doc). The log is the ordered sequence of steps API Gateway took serving the simulated request, each line stamped with the instant that step happened, in the fixed `EEE MMM dd HH:mm:ss zzz yyyy : <step>` form, and opened by "Execution log for request <id>". The recorded value is shape-asserted, so the recording's literal text is NOT the requirement - the required thing is the set, order and wording of the logged steps.
Emulator: every other member of the response (status, body, headers, multiValueHeaders) matches AWS at all six steps; only `log` diverges, and it diverges the same way for every test invocation, so one renderer is responsible. Its rendering is, verbatim: "Execution log for request test-invoke-request" then stamped lines "Starting execution for request: test-invoke-request", "HTTP Method: GET, Resource Path: /data-agreements/{agreementId}", "Method request path: {agreementId=dua-analytics-001}", "Method request query string: {}", "Method request headers: {}", "Method request body before transformations: ", "Endpoint request body after transformations: {\"statusCode\": 200}", "Received response. Status: 200, Integration latency: 1 ms", "Endpoint response headers: {}", "Endpoint response body before transformations: {\"statusCode\": 200}", "Method response body after transformations: {...}", "Method response headers: {Content-Type=application/json, X-Amzn-Trace-Id=Root=...}", "Successfully completed execution", "Method completed with status: 200". Note what is NOT claimed as a defect here: the wall-clock stamps, the trace id and the "Integration latency: N ms" number inside the text are per-run values and are not the requirement. What must be reconciled with AWS is the rendering itself - which steps are logged, in what order, with what fixed sentences (the emulator also stamps EVERY line with the single instant the simulation started, where AWS stamps each line with the instant that step occurred).
Fix: the shared execution-log renderer used by the test-invoke operations - `ExecutionLog` in the apigateway crate's TestInvokeMethod op module (it builds the opening lines, the per-line stamp and each step's sentence), not the integration simulation, whose results already match.
Traces: apigateway-iam-auth-agreement-endpoint-method-discovery#task#12, apigateway-test-invoke-lambda-proxy-echo#task#11, apigw-envelope-test-invoke-request-validator-body#task#9 and #task#10, apigw-envelope-test-invoke-selection-pattern-mapped-status#task#10 and #task#11 (one cluster, 6 steps, all $.log).

Cause 4 of 5: TestInvokeAuthorizer's reported execution log diverges the same way, on the unauthorized path.
AWS: Smithy - TestInvokeAuthorizer POST /restapis/{restApiId}/authorizers/{authorizerId}, output member `log` = "The API Gateway execution log for the test authorizer request". Same contract as cause 3: the ordered, per-step stamped log of the simulated authorizer execution, shape-asserted in the recording.
Emulator: `clientStatus`, `latency`, `principalId`, `policy` and `authorization` all match AWS for this simulated Cognito authorizer invocation; only `log` diverges. Its rendering is: "Execution log for request test-invoke-request", then "Starting execution for request: test-invoke-request", "Method request path: /", "Method request query string: {}", "Method request headers: {Authorization=[TRUNCATED]}", "Method request body before transformations: ", "Unauthorized request: test-invoke-request", "Gateway response type: UNAUTHORIZED with status code: 401". As in cause 3 the instants are per-run values and not the requirement; the step set and wording are.
Why (causes 3 and 4): the test-invoke log is the only diagnostic a console/CLI test invocation produces. Clients and humans grep it for API Gateway's own sentences to decide which stage of the request pipeline failed (request validation, the integration, a mapping template, an authorizer denial). A log whose steps or wording differ sends that analysis to the wrong stage, and an automated check that asserts on a logged sentence passes or fails differently against the emulator than against AWS.
Fix: the same `ExecutionLog` renderer as cause 3, which TestInvokeAuthorizer shares (it is imported from the TestInvokeMethod op module), plus the unauthorized-request/gateway-response lines that only this path emits.
Traces: apigateway-authorizer-cognito-test-invoke#task#10 ($.log).

Cause 5 of 5: the `position` cursor GetApiKeys returns names a different API key than AWS's cursor does.
AWS: Smithy - GetApiKeys GET /apikeys, output ApiKeys{warnings, items (jsonName "item"), position}, @paginated{inputToken: position, outputToken: position, items: items, pageSize: limit}. The cursor returned with a page is the value a caller feeds back as `position` to get the next page, and AWS's cursor names a specific key of the walked sequence; the recording asserts its shape, so the literal token from one run is a generated id and not the requirement - WHICH key of the sequence the cursor names is.
Emulator: returns the identifier of the key the page ENDED on (`position: page.next_position`, documented in services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/get_api_keys.rs as "the id of the key the page REACHED", and resolved on input as "the position the request RESUMES AFTER"), which does not match the cursor recorded for the same page boundary. The walk itself stays self-consistent - the emulator resumes after its own cursor - which is why the remaining steps of the position walk pass and only the token diverges.
Why: the cursor is a value clients persist, log, compare and hand to another process (a resumable inventory scan, a paginator that stores the last position, code that correlates a position with an item id). A cursor that names the previous page's last key where AWS names the next page's first key (Hypothesis: that resume-after vs resume-at difference is the divergence, since the emulator's own input handling treats it as resume-after) makes a position minted by AWS and one minted by the emulator non-interchangeable, and any client that reasons about which key a position refers to draws the wrong conclusion.
Fix: the GetApiKeys handler's pagination cursor minting (the shared `position`/`limit` pager it calls, `crate::state::page_of`/`next_position`), which must mint and resolve the cursor the way AWS does for this collection.
Traces: apigw-envelope-api-keys-position-walk#task#3 ($.position).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up: true, 2654 steps, 2639 passed, 15 mismatched, score 99.4%). All five causes are mismatch verdicts with no stub_path and no owning issue.

Cause 1 - fixture apigateway-stage-method-settings-duplicate-spelling, step teardown#12, DeleteRestApi: "status: expected 404, got 202". Every earlier step of the fixture passed.

Cause 2 - fixture apigateway-deploy-and-export-api-definition, step task#6, GetExport: the whole payload ($) mismatched on one line of the document. Expected servers entry: `- url: "https://<rest-api-id>.execute-api.<region>.amazonaws.com/{basePath}"` with `variables.basePath.default: "<stage>"` (recorded as `https://u1m1j8124b.execute-api.us-west-2.amazonaws.com/{basePath}`, default "prod"). Got: `- url: "https://127.0.0.1:46201/_aws/execute-api/u1m1j8124b/{basePath}"` (host/port are this run's listener and are not themselves the finding; the missing api-id host label and the added `/_aws/execute-api/<id>` path segment are). openapi/info/paths/components/x-amazon-apigateway-security-policy all matched.

Cause 3 - fixture apigateway-iam-auth-agreement-endpoint-method-discovery, step task#12, TestInvokeMethod: "$.log: value_mismatch (expected '<shaped-not-asserted>', got 'Execution log for request test-invoke-request\n... : Starting execution for request: test-invoke-request\n... : HTTP Method: GET, Resource Path: /data-agreements/{agreementId}\n... : Method request path: {agreementId=dua-analytics-001}\n... : Method request query string: {}\n... : Method request headers: {}\n... : Method request body before transformations: \n... : Endpoint request body after transformations: {"statusCode": 200}\n... : Received response. Status: 200, Integration latency: 1 ms\n... : Endpoint response headers: {}\n... : Endpoint response body before transformations: {"statusCode": 200}\n... : Method response body after transformations: {"agreementId": "dua-analytics-001", "served": "GET"}\n... : Method response headers: {Content-Type=application/json, X-Amzn-Trace-Id=Root=1-...;Parent=...;Sampled=0}\n... : Successfully completed execution\n... : Method completed with status: 200\n')". The same cluster covers apigateway-test-invoke-lambda-proxy-echo#task#11, apigw-envelope-test-invoke-request-validator-body#task#9 and #task#10, apigw-envelope-test-invoke-selection-pattern-mapped-status#task#10 and #task#11 (affected_count 6). Status, body and headers matched at all six steps; only $.log diverged.

Cause 4 - fixture apigateway-authorizer-cognito-test-invoke, step task#10, TestInvokeAuthorizer: "$.log: value_mismatch (expected '<shaped-not-asserted>', got 'Execution log for request test-invoke-request\n... : Starting execution for request: test-invoke-request\n... : Method request path: /\n... : Method request query string: {}\n... : Method request headers: {Authorization=[TRUNCATED]}\n... : Method request body before transformations: \n... : Unauthorized request: test-invoke-request\n... : Gateway response type: UNAUTHORIZED with status code: 401\n')". All other response members matched.

Cause 5 - fixture apigw-envelope-api-keys-position-walk, step task#3, GetApiKeys: "$.position: value_mismatch (expected '<shaped-not-asserted>', got 'ibu9csp40w')" - the emulator's cursor is the id of the last key on the page, which is not the key AWS's recorded cursor for that page boundary names. The items of the page matched.

## Steps to Reproduce
Cause 1:
1. CreateRestApi, configure a stage and its method settings, then run the fixture's teardown: DELETE /restapis/<id> for an API the account no longer holds (replay apigateway-stage-method-settings-duplicate-spelling through teardown#12).
2. Expect HTTP 404 with x-amzn-ErrorType: NotFoundException; observe HTTP 202 with an empty body.

Cause 2:
3. CreateRestApi with a /pets GET method, CreateDeployment to a stage named prod, then GET /restapis/<id>/stages/prod/exports/oas30.
4. Expect the exported document's servers[0].url to be `https://<id>.execute-api.<region>.amazonaws.com/{basePath}` with variables.basePath.default "prod"; observe `https://<listener-host>:<port>/_aws/execute-api/<id>/{basePath}`.

Cause 3:
5. Create a resource + method with an integration (MOCK, AWS_PROXY or a request-validated body) and POST /restapis/<id>/resources/<resourceId>/methods/GET to test-invoke it.
6. Compare the returned `log` with the log AWS records for the same simulation: the status/body/headers agree, the logged step sequence and wording do not.

Cause 4:
7. Create a COGNITO_USER_POOLS authorizer and POST /restapis/<id>/authorizers/<authorizerId> with an Authorization header that does not authorize.
8. Compare the returned `log` with AWS's: clientStatus/latency/principalId/policy agree, the logged step sequence and wording do not.

Cause 5:
9. CreateApiKey several times, then walk GET /apikeys?limit=<n>, feeding each response's `position` back as the next request's `position`.
10. Compare the cursor returned with a page against the one AWS returns for the same page boundary: the emulator's names the key the page ended on, AWS's names a different key of the sequence.
