Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.e2e-custom-domain-mapping-invoke
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.e2e-custom-domain-mapping-invoke|_poll_domain_invoke#18|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 94ad06908f2f3ac86485eac00dd8841e3fe7505a

# apigatewayv2: the end-to-end custom-domain invoke never completes — an HTTP API mapped to a custom domain answers nothing for the whole check budget

> _Note: this issue was identified against the code base at commit `94ad06908f2f3ac86485eac00dd8841e3fe7505a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApiMapping

## Description
Cause 1 of 1: the end-to-end custom-domain path of an HTTP API — invoke the API on its own published endpoint, then invoke it through a REGIONAL custom domain whose API mapping points at the same stage — never produces a servable answer: the check's HTTP polls retry for their whole budget and the run is cut at the harness limit with no status, code or body recorded. Failing check id for this cause: apigatewayv2.e2e-custom-domain-mapping-invoke.

AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json): GetApi GET /v2/apis/{ApiId} -> 200 publishes ApiEndpoint, the base URL of the API's own execute-api address; CreateDomainName POST /v2/domainnames -> 201 and GetDomainName GET /v2/domainnames/{DomainName} -> 200 carry DomainNameConfigurations[].ApiGatewayDomainName and DomainNameStatus (enum, AVAILABLE); CreateApiMapping POST /v2/domainnames/{DomainName}/apimappings -> 201 with ApiId/Stage (no ApiMappingKey = the empty base path); GetApiMappings GET /v2/domainnames/{DomainName}/apimappings -> 200 lists them. The data plane is recorded behavior only: GET <ApiEndpoint>/<stage>/hello answers 200 with the proxied Lambda's body, and a GET to the domain's published regional host with Host set to the custom domain is resolved through that domain's API mappings and answers 200 with the SAME mapped integration's body. The function's response text is a check-authored value; the requirement is that both addresses answer 200 with the mapped integration's body.
Emulator: the check never reaches its final assertion; the suite reports only 'Error: Check timed out after 60.0s'. The check has exactly two polling legs, and both are HTTP GETs that require (200, expected body) and swallow every requests exception while retrying: first the API's own published endpoint (<ApiEndpoint>/<stage>/hello, 90s budget, 3s interval), then the custom-domain invoke via the published regional host with Host=<custom domain> (600s budget, 10s interval). Whichever leg is stuck, the emulator produced no acceptable HTTP response for the whole window, so there is no status, error code or body to compare. Hypothesis: the custom-domain invoke leg is the one that never answers (the emulator serves no front door bound to the domain's published regional host), the same seam reported for sibling custom-domain checks; the API's own ApiEndpoint leg is the other candidate.
Why: this is the plain customer flow — create an HTTP API, front it with a custom domain, invoke it. A client ported from AWS gets neither a response nor a refusal it can branch on; it simply hangs, after CreateDomainName, CreateApiMapping and GetApiMappings all reported success. Any estate whose traffic enters through custom domains cannot be run end to end against the emulator.
Fix: the apigatewayv2 custom-domain data plane — the host/listener registration that must make DomainNameConfigurations[].ApiGatewayDomainName (and the custom domain name itself as Host/SNI) a host the emulator answers on, and the execute-api front door's resolution of an incoming Host through that domain's API mappings to ApiId+Stage and the mapped route's AWS_PROXY integration; plus, if that leg is already served, the handler publishing ApiEndpoint for the API's own invoke address. Related open issues that do NOT carry this check's replay key and do not cover it: 20261101T041930Z-apigatewayv2-3-net-new-root-causes-the-http.md owns the sibling check e2e-custom-domain-mapping-invoke-flow, 20261124T103252Z-apigatewayv2-a-custom-domain-name-created-by-createdomainname.md owns deploy-api-mapping-cfn-behaves, and 20261121T045409Z-apigatewayv2-iam-lambda-apigatewayv2-http-api-the-invoke-address-published-for.md owns other HTTP-API invoke-address checks; the suite attributed this failure to none of them.
Traces: apigatewayv2.e2e-custom-domain-mapping-invoke (mismatch, timed out).

## Evidence
Cause 1 — Expected (AWS): with an HTTP API whose route 'ANY /hello' is an AWS_PROXY Lambda integration on the auto-deployed 'prod' stage, GET <GetApi.ApiEndpoint>/prod/hello answers 200 carrying the function's response text; then, after ImportCertificate, CreateDomainName(DomainNameConfigurations=[{CertificateArn:<arn>, EndpointType:'REGIONAL'}]) and CreateApiMapping(ApiId=<api>, DomainName=<domain>, Stage='prod'), a GET to the domain's published regional host for path /hello with Host: <domain> answers 200 carrying the same text. GetApiMappings already lists the mapping with the right ApiMappingId/ApiId (that assertion is not what fails).
Actual (emulator): no leg of the invoke ever produced an acceptable response —
  Error: Check timed out after 60.0s
Both of the check's poll loops demand status 200 plus the expected body and otherwise retry (90s budget on <ApiEndpoint>/prod/hello, 600s budget on the custom-domain invoke), so the emulator emitted no 200 for either address inside the window: no HTTP status, no error code and no body are observable. The generated domain label, the per-run published host/port and the function's tag string are per-run values; the divergence is that the end-to-end invoke of an HTTP API through a custom-domain API mapping yields no answer at all.
Verdict: mismatch.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite() and read the failure under '### apigatewayv2'.
2. lambda/iam: create a function returning {'statusCode':200,'body':<tag>}; apigatewayv2: CreateApi(ProtocolType='HTTP'), CreateIntegration(IntegrationType='AWS_PROXY', PayloadFormatVersion='2.0'), CreateRoute(RouteKey='ANY /hello'), CreateStage(StageName='prod', AutoDeploy=True); lambda:AddPermission for apigateway.amazonaws.com.
3. GetApi and GET <ApiEndpoint>/prod/hello — expect 200 with <tag>. Note whether this answers at all.
4. acm: ImportCertificate a self-signed leaf for <domain>; apigatewayv2: CreateDomainName(DomainName=<domain>, DomainNameConfigurations=[{CertificateArn:<arn>, EndpointType:'REGIONAL'}]); poll GetDomainName to DomainNameStatus='AVAILABLE' and read ApiGatewayDomainName.
5. CreateApiMapping(ApiId=<api>, DomainName=<domain>, Stage='prod'); GetApiMappings lists it (passes today).
6. GET the address the emulator gives for the published regional host, path /hello, with header Host: <domain>. Expect 200 with <tag>; observe that no response is produced on any retry.
7. Re-replay apigatewayv2.e2e-custom-domain-mapping-invoke.
