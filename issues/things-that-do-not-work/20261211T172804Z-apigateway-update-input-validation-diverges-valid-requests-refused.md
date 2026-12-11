Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-http-api-update-cors-origin-without-scheme-refused-endpoint-port-and-path-origins-stored
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-http-api-update-cors-origin-without-scheme-refused-endpoint-port-and-path-origins-stored apigatewayv2-route-response-update-refusals apigatewayv2-update-model-accepts-a-sibling-models-name http-api-update-authorizer-type-outside-enum
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|UpdateApi|2xx->4xx|$.apiEndpoint
Issue-Key: apigateway|UpdateApi|2xx->4xx|$.apiId
Issue-Key: apigateway|UpdateApi|2xx->4xx|$.apiKeySelectionExpression
Issue-Key: apigateway|UpdateApi|2xx->4xx|$.corsConfiguration
Issue-Key: apigateway|UpdateApi|2xx->4xx|$.createdDate
Issue-Key: apigateway|UpdateApi|2xx->4xx|$.disableExecuteApiEndpoint
Issue-Key: apigateway|UpdateApi|2xx->4xx|$.ipAddressType
Issue-Key: apigateway|UpdateApi|2xx->4xx|$.name
Issue-Key: apigateway|UpdateApi|2xx->4xx|$.protocolType
Issue-Key: apigateway|UpdateApi|2xx->4xx|$.routeSelectionExpression
Issue-Key: apigateway|UpdateApi|2xx->4xx|$.tags
Issue-Key: apigateway|UpdateApi|2xx->4xx|status
Issue-Key: apigateway|GetApi|2xx->2xx|$.corsConfiguration.allowOrigins[*]
Issue-Key: apigateway|UpdateRouteResponse|4xx->2xx|$.message
Issue-Key: apigateway|UpdateRouteResponse|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|UpdateRouteResponse|4xx->2xx|status
Issue-Key: apigateway|GetRouteResponse|2xx->2xx|$.responseModels
Issue-Key: apigateway|UpdateModel|2xx->4xx|$.contentType
Issue-Key: apigateway|UpdateModel|2xx->4xx|$.modelId
Issue-Key: apigateway|UpdateModel|2xx->4xx|$.name
Issue-Key: apigateway|UpdateModel|2xx->4xx|$.schema
Issue-Key: apigateway|UpdateModel|2xx->4xx|status
Issue-Key: apigateway|GetModels|2xx->2xx|$.items[modelId="bhui75"].name
Issue-Key: apigateway|UpdateAuthorizer|4xx->2xx|$.message
Issue-Key: apigateway|UpdateAuthorizer|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|UpdateAuthorizer|4xx->2xx|status
Issue-Key: apigateway|UpdateAuthorizer|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 6835373e055c74a77aecc2f806b5a60aefb4e1f6

# apigateway Update* input validation diverges: valid requests refused and invalid ones accepted (5 causes)

> _Note: this issue was identified against the code base at commit `6835373e055c74a77aecc2f806b5a60aefb4e1f6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApi

## Description
FIVE independent net-new causes in the apigatewayv2 control plane's Update* request validation, bundled because they share one fault: the admission decision taken before the update is applied disagrees with AWS — two valid requests are refused, two invalid ones are admitted, and one refusal is worded wrongly. Each wrong decision also poisons the subsequent read (the stored object diverges), which is why some causes carry a follow-on Get* cluster. A fixer must close all five before submitting. The open issue 20261130T050522Z-apigateway-accepts-control-plane-requests-aws-refuses-so.md and 20261209T133528Z-apigateway-control-plane-10-causes-clientcertificateid-refuses-every.md cover a DIFFERENT set of apigateway admission defects (REST control plane / other members) and do not carry any of the replay keys below.

=== Cause 1 of 5: UpdateApi refuses a corsConfiguration.allowOrigins entry that carries an explicit port and a path ===
AWS: Smithy: UpdateApi input member CorsConfiguration targets com.amazonaws.apigatewayv2#Cors; Cors$AllowOrigins targets CorsOriginList ("Represents a collection of allowed origins. Supported only for HTTP APIs.") and the model puts NO pattern or length constraint on the origin member, so origin syntax is service-side policy only. Recorded behavior: AWS ACCEPTS an allowOrigins entry of the full form '<scheme>://<host>:<port>/<path>' and stores it verbatim, answering the UpdateApi success status recorded by the corpus (201) with the API body echoing corsConfiguration.allowOrigins containing that origin. (The same fixture's neighbouring step, which passes, shows AWS refusing an origin written WITHOUT a scheme — so a scheme check is correct; a port/path check is not.)
Emulator: answers 400 and no response body at all — every modeled output member (apiId, name, protocolType, ipAddressType, routeSelectionExpression, apiKeySelectionExpression, apiEndpoint, createdDate, tags, corsConfiguration, disableExecuteApiEndpoint) is missing. Because the update is rejected, the API's stored corsConfiguration is never changed, so the follow-on GetApi still publishes the PREVIOUS allowOrigins value instead of the one just set.
Hypothesis: the allowOrigins validator rejects anything other than '<scheme>://<host>' and so treats a ':<port>' or a '/<path>' suffix as malformed, instead of only requiring a scheme.
Why: a client cannot configure CORS for an origin served on a non-default port or published under a path prefix — the common case for a non-production front end. Worse, the refusal is silent in state terms: a later GetApi reports the stale origin, so a client that re-reads to confirm sees the old allowlist and a browser preflight keeps being denied for an origin the client believes it allowed.
Fix: UpdateApi's input validation for CorsConfiguration.AllowOrigins (the CORS-origin syntax check in the apigatewayv2 Update/CreateApi validation path) — require a scheme, do not reject a port or a path component.

=== Cause 2 of 5: UpdateRouteResponse admits responseModels with no modelSelectionExpression ===
AWS: Smithy: UpdateRouteResponse input carries both ResponseModels (jsonName responseModels, target RouteModels) and ModelSelectionExpression (jsonName modelSelectionExpression), and models BadRequestException (httpError 400, "The request is not valid, for example, the input is incomplete or incorrect. See the accompanying error message for details."). Recorded behavior: when responseModels is supplied and the route response has no model selection expression, AWS refuses with 400 and the message 'If response models are provided, then a model selection expression should be provided as well.' — that whole string is FIXED text with no variable part — plus the x-amzn-errortype header naming the error.
Emulator: answers the success status 201 with the updated route response, no error body and no x-amzn-errortype header. The responseModels map is then committed to state, so the follow-on GetRouteResponse publishes a responseModels member AWS would never have stored (an unexpected_present member).
Why: a client writing an incomplete route-response configuration gets a success it must not get, and the API ends up holding a response-model binding that can never be selected at invoke time. A test asserting the documented refusal fails against the emulator, and a later GetRouteResponse diff against AWS shows an extra member.
Fix: UpdateRouteResponse's input validation (the cross-member check that responseModels requires modelSelectionExpression), plus the state write that must not happen when the check fails.

=== Cause 3 of 5: UpdateModel refuses renaming a model to a name another model of the same API already uses ===
AWS: Smithy: UpdateModel (PATCH /v2/apis/{ApiId}/models/{ModelId}) input Name targets StringWithLengthBetween1And128; the operation models ConflictException (httpError 409, "The requested operation would cause a conflict with the current state of a service resource associated with the request.") but the recorded behavior shows AWS does NOT apply a name-uniqueness conflict to UpdateModel: renaming a model to a sibling model's name SUCCEEDS, answering the corpus's recorded success status (201) with modelId, name (the newly requested name), schema and contentType echoed.
Emulator: answers 409 and no body — modelId, name, schema and contentType are all missing. The rename is dropped, so the follow-on GetModels still lists the model under its OLD name.
Why: a client that renames models (e.g. swapping names during a schema migration, or re-applying an IaC template that reorders models) is blocked by a conflict AWS never raises, and because the 409 leaves state untouched the client's subsequent read shows the pre-update name, making the failure look like a lost write.
Fix: UpdateModel's validation/state layer — drop the sibling-name uniqueness conflict for the update path and apply the requested Name to the stored model.

=== Cause 4 of 5: UpdateAuthorizer admits an authorizerType that is invalid for an HTTP protocol API ===
AWS: Smithy: UpdateAuthorizer$AuthorizerType targets the AuthorizerType enum whose values are REQUEST and JWT ("Specify REQUEST for a Lambda function using incoming request parameters. Specify JWT to use JSON Web Tokens (supported only for HTTP APIs)."); the operation models BadRequestException (400). Recorded behavior: switching an authorizer on an HTTP protocol API to a type that protocol does not support is refused 400 with the message 'Invalid authorizer type. Only JWT authorizer type is supported on HTTP protocol Apis.' — all fixed text — together with the x-amzn-errortype header.
Emulator: answers 200 with the updated authorizer, no message and no x-amzn-errortype header; the unsupported type is accepted into state.
Why: the emulator lets a client build an authorizer configuration that cannot exist on AWS, so code paths that depend on the refusal (validation tests, IaC drift detection) pass locally and fail on AWS, and the API is left holding an authorizer whose type its protocol cannot evaluate.
Fix: UpdateAuthorizer's input validation — gate AuthorizerType against the parent API's ProtocolType and raise BadRequestException with AWS's message.

=== Cause 5 of 5: UpdateAuthorizer's missing-AuthorizerUri refusal carries the wrong message ===
AWS: Smithy: UpdateAuthorizer$AuthorizerUri targets UriWithLengthBetween1And2048 and is not @required at the shape level, so the requirement is enforced by the service; BadRequestException (400) is modeled. Recorded behavior: the 400 body's message is exactly 'AuthorizerUri is a required field in an Authorizer' — entirely fixed text, with no value interpolated from the request (in particular AWS does NOT name the authorizer type in it).
Emulator: same status 400, but the message is 'AuthorizerUri is required for an authorizer of type REQUEST' — different fixed wording and an extra request-derived fragment ('of type REQUEST').
Why: an error message is part of the contract. A client that matches on AWS's string (log scraping, retry/branch logic, test assertions) does not match the emulator's, so the same refusal is classified differently.
Fix: UpdateAuthorizer's validation error construction — emit AWS's fixed message text verbatim.

Traces: apigatewayv2-http-api-update-cors-origin-without-scheme-refused-endpoint-port-and-path-origins-stored#task#2 (UpdateApi, cause 1) and #task#3 (GetApi, cause 1's stale read; also covers #task#6/#task#7/#task#9 in the same clusters); apigatewayv2-route-response-update-refusals#task#5 (UpdateRouteResponse, cause 2) and #task#8 (GetRouteResponse, cause 2's extra member); apigatewayv2-update-model-accepts-a-sibling-models-name#task#4 (UpdateModel, cause 3) and #task#5 (GetModels, cause 3's lost rename); http-api-update-authorizer-type-outside-enum#task#4 (cause 4) and #task#6 (cause 5).

## Evidence
Cause 1 — cluster service=apigateway|UpdateApi|status=201->400: 'status: expected 201, got 400' and every output member missing ($.apiId, $.name, $.protocolType, $.ipAddressType, $.routeSelectionExpression, $.apiKeySelectionExpression, $.apiEndpoint, $.createdDate, $.tags, $.corsConfiguration, $.disableExecuteApiEndpoint). Follow-on cluster service=apigateway|GetApi|status=200->200: '$.corsConfiguration.allowOrigins[0]: value_mismatch (expected the port+path origin just set, got the previously-stored origin https://app.example.com)'.
Cause 2 — cluster service=apigateway|UpdateRouteResponse|status=400->201: 'status: expected 400, got 201'; '$.message: missing (expected "If response models are provided, then a model selection expression should be provided as well.", got None)'; '$headers.x-amzn-errortype: missing'. Follow-on cluster service=apigateway|GetRouteResponse|status=200->200: '$.responseModels: unexpected_present (expected None, got {"application/json": "ReplyModel"})'.
Cause 3 — cluster service=apigateway|UpdateModel|status=201->409: 'status: expected 201, got 409'; $.modelId, $.name, $.schema, $.contentType all missing. Follow-on cluster service=apigateway|GetModels|status=200->200: '$.items[modelId=...].name: value_mismatch (expected the newly requested name, got the pre-update name)'.
Cause 4 — cluster service=apigateway|UpdateAuthorizer|status=400->200: 'status: expected 400, got 200'; '$.message: missing (expected "Invalid authorizer type. Only JWT authorizer type is supported on HTTP protocol Apis.", got None)'; '$headers.x-amzn-errortype: missing'.
Cause 5 — cluster service=apigateway|UpdateAuthorizer|status=400->400: '$.message: value_mismatch (expected "AuthorizerUri is a required field in an Authorizer", got "AuthorizerUri is required for an authorizer of type REQUEST")'.

## Steps to Reproduce
Cause 1: replay apigatewayv2-http-api-update-cors-origin-without-scheme-refused-endpoint-port-and-path-origins-stored — at task#2 call UpdateApi with corsConfiguration.allowOrigins set to an origin that includes an explicit port and a path component; the emulator answers 400 instead of the recorded success. Then task#3 GetApi shows the previous origin still stored.
Cause 2: replay apigatewayv2-route-response-update-refusals — at task#5 call UpdateRouteResponse supplying responseModels with no modelSelectionExpression; the emulator answers 201 instead of 400 BadRequestException. Then task#8 GetRouteResponse returns the stored responseModels.
Cause 3: replay apigatewayv2-update-model-accepts-a-sibling-models-name — create two models, then at task#4 call UpdateModel on one with the other's name; the emulator answers 409 instead of the recorded success. Then task#5 GetModels still shows the old name.
Cause 4: replay http-api-update-authorizer-type-outside-enum — at task#4 call UpdateAuthorizer on an HTTP protocol API with an authorizerType that protocol does not support; the emulator answers 200 instead of 400.
Cause 5: same fixture, task#6 — call UpdateAuthorizer with no authorizerUri for a type that requires one; compare the 400 message against AWS's fixed text.
