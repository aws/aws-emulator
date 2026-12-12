Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__apigatewayv2.product-rest-endpoint-page-renders-method-docs-and-a-deleted-stage-fails
Issue-Key: apigateway__apigatewayv2.product-rest-endpoint-page-renders-method-docs-and-a-deleted-stage-fails|run#13|JSONDecodeError|raw = json.loads(live["RawDisplayContent"])
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 94ad06908f2f3ac86485eac00dd8841e3fe7505a

# apigatewayv2 GetProductRestEndpointPage returns an empty RawDisplayContent when IncludeRawDisplayContent=TRUE, so the page's raw source cannot be parsed

> _Note: this issue was identified against the code base at commit `94ad06908f2f3ac86485eac00dd8841e3fe7505a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProductRestEndpointPage

## Description
This issue carries 1 net-new root cause for the apigateway__apigatewayv2 group, grounded in 1 failing behavioral check the replay report marked neither ALREADY FILED nor OWNED, so no open issue carries its replay key.

Why this is not already covered: open issue issues/things-that-do-not-work/20261209T133528Z-apigateway-getproductrestendpointpage-renders-only-the-endpoint-the-method.md is grounded in the same check but is keyed on the EARLIER assertion (DisplayContent carrying only 'Endpoint', with 'Body' and 'OperationName' missing). That assertion now passes in this checkout — the emulator renders DisplayContent = {Body, Endpoint, OperationName} exactly as expected — and the check dies one step later, on the RawDisplayContent member, which that issue says nothing about. Open issue 20261209T020246Z-apigateway-getproductrestendpointpage-reports-an-internal-unable-to-generate.md reports the operation answering an internal 'Unable to generate the display content' statusException; here the page settles AVAILABLE with no StatusException, so neither issue covers this cause.

Cause 1 of 1: GetProductRestEndpointPage called with IncludeRawDisplayContent='TRUE' answers 200 with a RawDisplayContent that is an empty string instead of the page's raw content document, so a client that parses it gets nothing.
Failing check ids for this cause: apigateway__apigatewayv2.product-rest-endpoint-page-renders-method-docs-and-a-deleted-stage-fails.

AWS: Smithy com.amazonaws.apigatewayv2 — GetProductRestEndpointPage (GET /v2/portalproducts/{PortalProductId}/productrestendpointpages/{ProductRestEndpointPageId}, success 200) takes IncludeRawDisplayContent as the httpQuery parameter 'includeRawDisplayContent' ('The query parameter to include raw display content.') and returns RawDisplayContent (__string, jsonName 'rawDisplayContent', 'The raw display content of the product REST endpoint page.') beside DisplayContent, Status, StatusException and RestEndpointIdentifier. Everything past the member's existence is recorded behavior only: for a page whose Status has settled to AVAILABLE and whose RestEndpointIdentifier names a live REST stage, a read with includeRawDisplayContent=TRUE returns RawDisplayContent as a JSON DOCUMENT serialized into that string — it parses with a strict JSON reader — and it carries the resolved endpoint's own values: 'path' = the resource path of the identified method, 'httpMethod' = that method's HTTP verb, and 'methodDocPartConfig.properties' = the REST API documentation part's properties for that method, itself a JSON string (the properties the publisher passed to apigateway CreateDocumentationPart and published to the stage's documentation version). The key names 'path', 'httpMethod', 'methodDocPartConfig' and 'properties' are fixed; the path, verb and the properties' contents are values taken from the request and from the emulator's state (the documentation part on the named REST API/stage), never from any one run.

Emulator: the page reaches Status='AVAILABLE' with StatusException absent, and DisplayContent is correct, but RawDisplayContent is an empty string: parsing it raises json.decoder.JSONDecodeError 'Expecting value: line 1 column 1 (char 0)' at char 0, i.e. there are no bytes at all to decode (the member is present as a str, since an absent/None member would raise TypeError instead). Hypothesis: the handler/serializer populates DisplayContent from the resolved documentation but leaves the raw-content member at its default empty value and never honours the includeRawDisplayContent query parameter.

Why: RawDisplayContent is the machine-readable source of the page — the only way a portal publisher, a CI check or a docs pipeline can verify WHICH method and WHICH documentation part a page resolved to, and the input to any client that re-renders the page itself. A client that does what it does on AWS (read the page with includeRawDisplayContent=TRUE and json-parse the result) crashes on an empty string here instead of getting a document, and cannot detect that its documentation parts were mis-resolved. Because the call still answers 200/AVAILABLE, the gap looks like a client bug rather than a missing field.

Fix: the apigatewayv2 GetProductRestEndpointPage handler and its page state/serializer — when includeRawDisplayContent is TRUE, serialize the page's resolved source as a JSON document string (the identified path and httpMethod plus the methodDocPartConfig with the documentation part's properties resolved from the REST API and stage named by RestEndpointIdentifier) rather than emitting an empty string.

Side effect worth noting for the fixer: because the check dies on this parse, the beats after it are still ungraded — the refusal of CreateProductRestEndpointPage for a DELETED stage (expected BadRequestException, message 'Invalid restEndpointIdentifier stage or restApiId', with ListProductRestEndpointPages left empty) and the page that must settle AVAILABLE again after the stage is re-created. They are not separate findings here, only unverified.

Traces: apigateway__apigatewayv2.product-rest-endpoint-page-renders-method-docs-and-a-deleted-stage-fails (error).

## Evidence
Behavioral suite, check listed under '### apigateway__apigatewayv2', verdict [error], marked neither ALREADY FILED nor OWNED:

  File "decoder.py", line 338, in decode
    obj, end = self.raw_decode(s, idx=_w(s, 0).end())
  File "decoder.py", line 356, in raw_decode
    raise JSONDecodeError("Expecting value", s, err.value) from None
  json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)

The raising line is `raw = json.loads(live["RawDisplayContent"])`, where `live` is the settled result of apigatewayv2 GetProductRestEndpointPage(PortalProductId=<product>, ProductRestEndpointPageId=<page>, IncludeRawDisplayContent='TRUE') for a page whose RestEndpointIdentifier.IdentifierParts are {RestApiId:<api>, Stage:'live', Method:'GET', Path:'/pets'}.

The assertions BEFORE it passed, so the emulator already answers:
  Status = 'AVAILABLE', StatusException absent;
  DisplayContent = {'Body': '<the documentation part's summary>\n\n### Responses\n\n#### 200\n\n', 'Endpoint': <the stage's invoke URL>, 'OperationName': 'GET - /pets'}.

Expected (AWS): RawDisplayContent is a non-empty JSON document string that parses, with raw['path'] == '/pets', raw['httpMethod'] == 'GET' and json.loads(raw['methodDocPartConfig']['properties']) == the documentation part's properties for that method ({'summary': <the summary published to the documentation version>}).
Actual (emulator): RawDisplayContent is an empty string — the JSON decoder fails at character 0.

Not requirements (per-run values): the portal product id, the page id, the REST API id, the invoke host/port, the generated display names, the summary text itself, and any timestamps or request ids. The requirement is that includeRawDisplayContent=TRUE yields a parseable JSON document naming the resolved path, httpMethod and the method's documentation-part properties.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite(); re-replay apigateway__apigatewayv2.product-rest-endpoint-page-renders-method-docs-and-a-deleted-stage-fails.
2. apigateway: CreateRestApi(endpointConfiguration={types:[REGIONAL]}); CreateResource(pathPart='pets'); PutMethod(GET, authorizationType=NONE); PutIntegration(type=MOCK, requestTemplates {application/json: '{"statusCode": 200}'}); PutMethodResponse(200); PutIntegrationResponse(200, responseTemplates {application/json: '[]'}).
3. apigateway: CreateDocumentationPart(location={type:'METHOD', path:'/pets', method:'GET'}, properties='{"summary": "<a summary>"}'); CreateDeployment(stageName='live') and CreateDeployment(stageName='doomed'); CreateDocumentationVersion(documentationVersion='1', stageName='live').
4. apigatewayv2: CreatePortalProduct(DisplayName=<name>); CreateProductRestEndpointPage(PortalProductId=<product>, RestEndpointIdentifier={IdentifierParts:{RestApiId:<api>, Stage:'live', Method:'GET', Path:'/pets'}}).
5. apigatewayv2: poll GetProductRestEndpointPage(PortalProductId=<product>, ProductRestEndpointPageId=<page>, IncludeRawDisplayContent='TRUE') until Status != 'IN_PROGRESS'. Observe Status='AVAILABLE' and a correct DisplayContent.
6. json-parse the response's RawDisplayContent. Expect a JSON document with path='/pets', httpMethod='GET' and methodDocPartConfig.properties == the documentation part's properties. Observed: RawDisplayContent is an empty string and the parse fails with 'Expecting value: line 1 column 1 (char 0)'.
