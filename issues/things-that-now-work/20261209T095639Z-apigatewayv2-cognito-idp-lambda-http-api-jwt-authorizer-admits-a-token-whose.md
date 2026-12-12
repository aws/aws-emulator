Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cognito-idp__lambda.http-api-jwt-missing-scope-forbidden-while-forged-token-unauthorized
Issue-Key: apigatewayv2__cognito-idp__lambda.http-api-jwt-missing-scope-forbidden-while-forged-token-unauthorized|run#19|AssertionError|assert forged == _UNAUTHORIZED, f"an altered-signature token answered {forged!r}"
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# HTTP API JWT authorizer admits a token whose signature was altered (200 instead of 401)

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthorizer

## Description
Cause 1 of 1: the JWT authorizer does not verify the token signature.

AWS: a route protected by a JWT authorizer (Smithy: apigatewayv2 CreateAuthorizer, AuthorizerType JWT, JwtConfiguration {Issuer, Audience}) validates the token against the issuer's JWKS before any route logic runs. A token whose signature does not verify - here a well-formed Cognito id token with an altered signature - is refused with 401 and body {"message":"Unauthorized"}; a valid token that lacks a required scope is refused with 403 {"message":"Forbidden"}.
Emulator: the altered-signature token is admitted and the route runs, answering 200 with the integration's payload.
Why: authentication is bypassable - anyone can mint a token body and reach a protected route, so every JWT-protected HTTP API in the emulator is effectively open. Clients also cannot test their 401 handling.
Fix: the apigatewayv2 JWT authorizer evaluation on the HTTP API front door (signature verification against the issuer's keys, before issuer/audience/scope checks).
Traces: the failing check below.

## Evidence
Check apigatewayv2__cognito-idp__lambda.http-api-jwt-missing-scope-forbidden-while-forged-token-unauthorized:

AssertionError: an altered-signature token answered (200, 'route:GET /held')

Expected: (401, {"message":"Unauthorized"}) for the forged token. The route label 'route:GET /held' is the integration's own payload; the requirement is the 401 refusal, whose message text is fixed.

## Steps to Reproduce
1. Create a Cognito user pool + client, sign a user in and obtain an id token.
2. Create an apigatewayv2 HTTP API with a JWT authorizer (Issuer = the pool, Audience = the client) and a route requiring a scope.
3. Call the route with the token's signature bytes altered.
4. Observe 200; AWS answers 401 {"message":"Unauthorized"}.
