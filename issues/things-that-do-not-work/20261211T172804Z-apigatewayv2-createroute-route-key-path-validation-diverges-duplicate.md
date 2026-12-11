Issue-Source: trace-sweep-divergence
Issue-Trace: http-route-key-path-variable-names-and-segments
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: http-route-key-path-variable-names-and-segments
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2|CreateRoute|4xx->2xx|$.message
Issue-Key: apigatewayv2|CreateRoute|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigatewayv2|CreateRoute|4xx->2xx|status
Issue-Key: apigatewayv2|CreateRoute|4xx->4xx|$.message
Issue-Key: apigatewayv2|CreateRoute|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apigatewayv2|CreateRoute|4xx->4xx|status
Issue-Key: apigatewayv2|CreateRoute|2xx->4xx|$.apiKeyRequired
Issue-Key: apigatewayv2|CreateRoute|2xx->4xx|$.authorizationType
Issue-Key: apigatewayv2|CreateRoute|2xx->4xx|$.routeId
Issue-Key: apigatewayv2|CreateRoute|2xx->4xx|$.routeKey
Issue-Key: apigatewayv2|CreateRoute|2xx->4xx|status
Issue-Key: apigatewayv2|GetRoutes|2xx->2xx|$.items[*]
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 6835373e055c74a77aecc2f806b5a60aefb4e1f6

# apigatewayv2 CreateRoute route-key path validation diverges: duplicate variable admitted, dotted variable refused, wrong refusal (3 causes)

> _Note: this issue was identified against the code base at commit `6835373e055c74a77aecc2f806b5a60aefb4e1f6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRoute

## Description
THREE net-new causes in CreateRoute's route-key path validation, all in the same validator and all observed on fixture http-route-key-path-variable-names-and-segments: the emulator admits a route key AWS refuses, refuses a route key AWS admits, and words/codes its one refusal differently. The wrong admission in cause 1 then makes the emulator's state diverge, which is what turns causes 2 and 3 into conflict errors and leaves GetRoutes listing the wrong route set. A fixer must close all three before submitting.

=== Cause 1 of 3: a route key whose path reuses the same variable name twice is accepted ===
AWS: Smithy: CreateRoute (POST /v2/apis/{ApiId}/routes, success code 201) input RouteKey targets SelectionKey and is @required; the operation models BadRequestException (httpError 400, "The request is not valid, for example, the input is incomplete or incorrect. See the accompanying error message for details."). Recorded behavior: a route key whose path contains the SAME path-variable name in two segments is refused 400 with the message "Route key's path should not reuse the same variable {id}" — the fixed text is "Route key's path should not reuse the same variable " and the trailing "{<name>}" is the duplicated variable name taken from the request's routeKey — plus the x-amzn-errortype header naming the error.
Emulator: answers 201 and creates the route; no message and no x-amzn-errortype header. The malformed route enters state.
Why: a client can create an HTTP API route whose path variables cannot be bound unambiguously at invoke time, which AWS prevents at create time; the route then exists only in the emulator, so every later read and every routing decision diverges from AWS.
Fix: CreateRoute's route-key validation (the path-variable check in the route-key parser) — reject a repeated variable name with BadRequestException and AWS's message.

=== Cause 2 of 3: the invalid-path-part refusal answers 409 ConflictException instead of 400 BadRequestException with AWS's regex message ===
AWS: Smithy: BadRequestException -> 400, ConflictException -> 409 are both modeled on CreateRoute, so the code choice is observable. Recorded behavior: a route key containing a path part that is neither a legal literal segment nor a legal variable (e.g. an EMPTY variable "{}") is refused 400 with the message 'One or more path parts appear to be invalid. Parts are validated against this regular expression: ^(\{[\w.:-]+\+?\}|[a-zA-Z0-9.:_-]+)$' — the entire string, regex included, is fixed text with no request-derived part.
Emulator: answers 409 with x-amzn-errortype ConflictException and the message 'The provided route key "<routeKey>" has a conflicting variable on the same hierarchical level as "<other stored route key>"' — a different status, a different error type and a different message. Hypothesis: the emulator has no path-part regex check at all, so the malformed key falls through to a sibling-variable conflict check against the route cause 1 wrongly stored.
Why: the caller gets a retryable-looking conflict (409) for what is a permanent input error (400), and the message blames an unrelated existing route instead of naming the invalid path part, so a client cannot correct the request from the response. Code and error type are part of the contract, so SDK error classification diverges too.
Fix: CreateRoute's route-key validation — validate every path part against the documented regex BEFORE any conflict check, and raise BadRequestException (400) with AWS's fixed message.

=== Cause 3 of 3: a route key with a dotted path-variable name is refused ===
AWS: Smithy: RouteKey targets SelectionKey (free-form string; no pattern in the model), and the path-part regex AWS publishes in cause 2's message, ^(\{[\w.:-]+\+?\}|[a-zA-Z0-9.:_-]+)$, explicitly permits '.' inside a variable name. Recorded behavior: a route key whose variable name contains a dot (e.g. 'GET /shelves/{shelf.id}') is ACCEPTED with 201 and the body echoing routeId, routeKey, authorizationType 'NONE' and apiKeyRequired false.
Emulator: answers 409 (conflict) and no body — $.routeId, $.routeKey, $.authorizationType and $.apiKeyRequired are all missing, so the route is never created. The next CreateRoute in the same fixture is refused the same way. Consequently GetRoutes lists only the route cause 1 should have rejected and neither of the two routes AWS holds — items[0] carries the wrong routeKey and items[1] is absent entirely.
Why: a legal route key is unusable, so an API that AWS accepts cannot be built on the emulator at all; and because the rejected routes are missing while an AWS-rejected route is present, the route table a client reads back bears no relation to the one AWS would serve.
Fix: CreateRoute's route-key validation and its sibling-variable conflict check — allow '.', ':', '-', '_' and word characters in a variable name per the documented regex, and only report a conflict when two route keys really collide on the same hierarchical level.

Traces: http-route-key-path-variable-names-and-segments#task#2 (cause 1, CreateRoute 400->201), #task#3 (cause 2, CreateRoute 400->409), #task#4 (cause 3, CreateRoute 201->409; the same cluster covers #task#5), #task#6 (cause 3's consequence, GetRoutes).

## Evidence
Cause 1 — cluster service=apigatewayv2|CreateRoute|status=400->201: 'status: expected 400, got 201'; '$.message: missing (expected "Route key\u2019s path should not reuse the same variable {id}", got None)'; '$headers.x-amzn-errortype: missing'.
Cause 2 — cluster service=apigatewayv2|CreateRoute|status=400->409: 'status: expected 400, got 409'; '$.message: value_mismatch (expected "One or more path parts appear to be invalid. Parts are validated against this regular expression: ^(\\{[\\w.:-]+\\+?\\}|[a-zA-Z0-9.:_-]+)$", got "The provided route key \"GET /shelves/{}\" has a conflicting variable on the same hierarchical level as \"GET /shelves/{id}/books/{id}\"")'; '$headers.x-amzn-errortype: shape_mismatch (got ConflictException)'.
Cause 3 — cluster service=apigatewayv2|CreateRoute|status=201->409: 'status: expected 201, got 409'; $.routeId, $.routeKey (expected the dotted route key 'GET /shelves/{shelf.id}'), $.authorizationType (expected 'NONE') and $.apiKeyRequired (expected false) all missing. Consequence cluster service=apigatewayv2|GetRoutes|status=200->200: expected items[0] = the dotted route key and items[1] = the multi-variable route key; actual items[0] = the duplicate-variable route key cause 1 wrongly stored, items[1] absent.

## Steps to Reproduce
Replay fixture http-route-key-path-variable-names-and-segments against the emulator:
1. task#2 — CreateRoute with a route key whose path repeats one variable name in two segments: the emulator answers 201 and stores the route; AWS answers 400 BadRequestException "Route key's path should not reuse the same variable {<name>}".
2. task#3 — CreateRoute with a route key containing an empty variable "{}": the emulator answers 409 ConflictException naming the route stored in step 1; AWS answers 400 BadRequestException with the path-part regex message.
3. task#4/task#5 — CreateRoute with a dotted variable name (e.g. 'GET /shelves/{shelf.id}'): the emulator answers 409 with no body; AWS answers 201 with the route.
4. task#6 — GetRoutes: the emulator lists the step-1 route and neither of the routes AWS would hold.
