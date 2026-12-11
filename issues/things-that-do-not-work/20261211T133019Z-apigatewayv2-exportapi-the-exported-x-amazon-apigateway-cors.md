Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.http-api-export-extensions-flag-and-reimport-keep-cors-and-jwt-authorizer
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.http-api-export-extensions-flag-and-reimport-keep-cors-and-jwt-authorizer|run#22|AssertionError|assert cors == want_cors, f"exported x-amazon-apigateway-cors {cors!r}, expected {want_cors!r}"
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 51f268db48b70ed5e2b737a3d749faad214797a8

# apigatewayv2 ExportApi: the exported x-amazon-apigateway-cors extension omits allowCredentials, which AWS always materialises as false for an HTTP API created with a CorsConfiguration

> _Note: this issue was identified against the code base at commit `51f268db48b70ed5e2b737a3d749faad214797a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportApi

## Description
Cause 1 of 1: ExportApi(Specification=OAS30, ExportVersion=1.0, IncludeExtensions=true) renders the API's CORS configuration under x-amazon-apigateway-cors without the allowCredentials key, for an HTTP API whose CorsConfiguration was supplied without AllowCredentials. Failing check: apigatewayv2.http-api-export-extensions-flag-and-reimport-keep-cors-and-jwt-authorizer.

AWS: Smithy: apigatewayv2 ExportApi (GET /v2/apis/{ApiId}/exports/{Specification}, members IncludeExtensions/ExportVersion/OutputType) returns the OpenAPI document; the CORS shape it projects is Cors, whose members carry wire names allowCredentials (__boolean), allowHeaders, allowMethods, allowOrigins, exposeHeaders, maxAge. AWS materialises the unset Cors.AllowCredentials as the boolean false when the API is created with a CorsConfiguration, and the export therefore carries allowCredentials: false alongside the configured members; the re-import of that document reproduces CorsConfiguration with AllowCredentials=false. Members never configured and with no default (exposeHeaders here) are absent — the divergence is specific to the boolean flag AWS does default.
Emulator: the exported extension is {'allowHeaders': ['authorization'], 'allowMethods': ['GET'], 'allowOrigins': ['https://shop.example.com'], 'maxAge': 120} — allowCredentials is missing entirely rather than present as false. (Every other assertion of the check up to this point passes: the http_proxy integration extension, the route security list and the JWT security scheme are all exported correctly.)
Why: a client that round-trips an export through ImportApi, or that diffs an exported document against the API's declared CORS policy, loses the explicit allowCredentials=false: the re-imported API's CorsConfiguration differs from the source API's, and infrastructure tooling that treats the exported document as the authoritative rendering of the policy sees an under-specified CORS block. Any consumer reading cors['allowCredentials'] raises KeyError against the emulator while succeeding on AWS.
Fix: the ExportApi handler's OpenAPI serializer for the x-amazon-apigateway-cors extension (and the CreateApi/UpdateApi state that stores CorsConfiguration, if AllowCredentials is dropped rather than defaulted at store time) — the boolean must be materialised as false and emitted.
Traces: apigatewayv2.http-api-export-extensions-flag-and-reimport-keep-cors-and-jwt-authorizer.

## Evidence
Check apigatewayv2.http-api-export-extensions-flag-and-reimport-keep-cors-and-jwt-authorizer, assertion on the exported CORS extension:
Expected (AWS): {'allowOrigins': ['https://shop.example.com'], 'allowMethods': ['GET'], 'allowHeaders': ['authorization'], 'maxAge': 120, 'allowCredentials': False} — the origin/method/header/maxAge values are the ones passed to CreateApi; allowCredentials: False is the value AWS defaults for the member that was not passed.
Actual (emulator): {'allowHeaders': ['authorization'], 'allowMethods': ['GET'], 'allowOrigins': ['https://shop.example.com'], 'maxAge': 120}.
AssertionError: exported x-amazon-apigateway-cors {...}, expected {... 'allowCredentials': False}.
The check's later assertion on the re-imported API (GetApi(ApiId=<copy>).CorsConfiguration must equal the created configuration plus AllowCredentials=False) is blocked by this same cause.

## Steps to Reproduce
1. apigatewayv2 CreateApi(ProtocolType="HTTP", CorsConfiguration={AllowOrigins:["https://shop.example.com"], AllowMethods:["GET"], AllowHeaders:["authorization"], MaxAge:120}) — note AllowCredentials is NOT supplied.
2. CreateIntegration(IntegrationType="HTTP_PROXY", IntegrationMethod="GET", PayloadFormatVersion="1.0"), CreateAuthorizer(AuthorizerType="JWT", ...), CreateRoute(RouteKey="GET /orders", AuthorizationType="JWT", AuthorizerId=<id>).
3. ExportApi(ApiId=<id>, Specification="OAS30", OutputType="JSON", ExportVersion="1.0", IncludeExtensions=true) and parse the body.
4. Read the document's top-level x-amazon-apigateway-cors: it has no allowCredentials key; AWS returns allowCredentials: false.
5. ImportApi(Body=<that export>) then GetApi on the copy: CorsConfiguration comes back without AllowCredentials=false.
