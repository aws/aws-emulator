Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-product-rest-endpoint-page-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-product-rest-endpoint-page-lifecycle
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|GetProductRestEndpointPage|2xx->2xx|$.statusException.message
Issue-Commit: 4d7027ab97c5c8cb5c95be76a92d96890787f013

# apigateway GetProductRestEndpointPage reports an internal 'Unable to generate the display content' statusException

> _Note: this issue was identified against the code base at commit `4d7027ab97c5c8cb5c95be76a92d96890787f013`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProductRestEndpointPage

## Description
Cause 1 of 1 — GetProductRestEndpointPage (GET /v2/portalproducts/{PortalProductId}/productrestendpointpages/{ProductRestEndpointPageId}, modeled 200).
AWS: the response carries the rendered page (displayContent / rawDisplayContent), a status from Status = AVAILABLE | IN_PROGRESS | FAILED, and statusException { exception, message } to describe a generation failure. Smithy: GetProductRestEndpointPageResponse.StatusException -> StatusException.Message (jsonName message, __stringMin1Max2048, 'The error message'), StatusException.Exception ('The exception'), Status enum values AVAILABLE/IN_PROGRESS/FAILED. Beyond that the model does not fix the message text; recorded behavior only — the recording asserts this member as a service-shaped value, and the emulator's value is not of that kind.
Emulator: answers 200 but fills statusException.message with its own internal failure sentence: the fixed template 'Unable to generate the display content for restApiId <restApiId> stage <stageName> endpoint <httpMethod> <resourcePath>', whose variable parts (restApiId, stage name, method, resource path) are taken straight from the request/state — i.e. the emulator never renders the endpoint page and reports its own inability in a field AWS uses to report a service-side generation error. 'Unable to generate the display content for restApiId / stage / endpoint' is the emulator's fixed text; the ids, stage, method and path are request/state values and are not part of any requirement.
Hypothesis: the portal-product REST endpoint-page renderer is not implemented, so the handler short-circuits into statusException instead of producing displayContent.
Why: a client reading a portal product's REST endpoint page is told the page failed with emulator-authored wording, so (a) it never receives the display content AWS returns and (b) any client that matches on the exception/message vocabulary to decide whether to retry or surface an error sees text that exists nowhere in API Gateway.
Fix: the GetProductRestEndpointPage handler and the portal-product display-content generation it depends on (and, once content is produced, the statusException/status fields it stops emitting).
Traces: apigatewayv2-product-rest-endpoint-page-lifecycle#task#7 and #task#9 (one cluster, same cause).

No open issue carries this step's replay key; 20261030T153728Z-apigateway-portal-product-page-delete-and-list-responses-diverge.md is about the delete/list framing of portal product pages and does not cover this field.

## Evidence
GetProductRestEndpointPage, expected status 200 / actual 200. $.statusException.message: value_mismatch — expected the recording's service-shaped message value, got 'Unable to generate the display content for restApiId mp67t4dbd4 stage sim2real-probe-apigatewayv2-prepstg-0c1247d8 endpoint GET /items'. The cluster covers apigatewayv2-product-rest-endpoint-page-lifecycle#task#7 and #task#9. The restApiId, stage name and 'GET /items' in that string are per-run request values; the 'Unable to generate the display content for ...' sentence is the emulator's own fixed text.

## Steps to Reproduce
1. Replay fixture apigatewayv2-product-rest-endpoint-page-lifecycle through step task#7 (GetProductRestEndpointPage), and again at task#9.
2. Inspect the 200 body: expect the rendered displayContent/rawDisplayContent with a status of AVAILABLE and no emulator-authored statusException.
3. Observe statusException.message = 'Unable to generate the display content for restApiId <id> stage <stage> endpoint <method> <path>'.
