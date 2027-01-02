Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.browser-origin-unsigned-admin-create-user-rejected cognito-idp.browser-origin-sign-up-missing-required-attribute-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.browser-origin-unsigned-admin-create-user-rejected|run#8|AssertionError|assert r.headers.get("Access-Control-Allow-Origin") == "*", (
Issue-Key: cognito-idp.browser-origin-sign-up-missing-required-attribute-rejected|run#8|AssertionError|assert r.headers.get("Access-Control-Allow-Origin") == "*", (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 694f5b24bc5446b0195cc53f6d1cd45058c7ec27

# cognito-idp: user-pool API error responses to a request carrying a browser Origin carry no Access-Control-Allow-Origin or Access-Control-Expose-Headers

> _Note: this issue was identified against the code base at commit `694f5b24bc5446b0195cc53f6d1cd45058c7ec27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminCreateUser

## Description
Cause 1 of 1: the cognito-idp JSON API answers a 4xx to a request that carries a browser Origin header without any CORS response headers, so a page cannot read why it was refused.
AWS: the user-pool API is addressable from a browser, and its answers — success AND refusal alike — carry Access-Control-Allow-Origin: * together with Access-Control-Expose-Headers: x-amzn-RequestId,x-amzn-ErrorType,x-amzn-ErrorMessage,Date, plus x-amzn-ErrorType: <ErrorCode>: on an error. Smithy supports this addressing: SignUp is optionalAuth with an empty auth list, so a browser may call it unsigned, and an unsigned call to an operation that does require SigV4 (AdminCreateUser) is refused with HTTP 400, body {"__type":"MissingAuthenticationTokenException","message":"Missing Authentication Token"} and header x-amzn-ErrorType: MissingAuthenticationTokenException: — a document whose fixed text is the whole of it, with no value taken from the request. A SignUp missing a schema-required attribute is refused HTTP 400 InvalidParameterException with message "Attributes did not conform to the schema: <attribute path>: The attribute <attribute path> is required", whose only variable part is the attribute path taken from the pool's schema. In every one of these cases the CORS headers above are on the response.
Emulator: the status and the body of the unsigned AdminCreateUser refusal are now right — HTTP 400 with exactly that MissingAuthenticationTokenException document — but the response carries no Access-Control-Allow-Origin at all (the check reads None), and the same is true of the 400 the browser-origin SignUp is refused with. The headers are evidently attached on some paths only: the suite's CORS preflight and OAuth2 endpoint checks show Access-Control-* headers being emitted elsewhere in this service, but not on these JSON API error responses.
Why: a browser will not hand a cross-origin response to the page that asked for it unless Access-Control-Allow-Origin is present, and will not expose x-amzn-ErrorType / x-amzn-ErrorMessage unless they are named in Access-Control-Expose-Headers. A single-page app signing users up therefore sees a generic network failure instead of the refusal AWS sent it, and cannot tell "this attribute is required" from "your request was not signed" — the error-handling branch every hosted-UI-less front end depends on.
Fix: the CORS response-header decoration of the cognito-idp service's JSON API responses — it must run on the error path, not only the success path, so Access-Control-Allow-Origin and Access-Control-Expose-Headers are emitted with every answer to a request bearing an Origin.
Naming the open issue a reader will reach for: 20261124T120000Z-cognito-idp-browser-origin-core-gate-and-cloudformation-domain-remainders.md lists both of these check ids, but it describes a DIFFERENT defect — the core refusing every Origin-bearing request with HTTP 403 AccessDenied — and the replay shows that refusal is gone (the status and body are now the recorded ones). It does not cover the missing headers, and it is open, so it cannot. One caveat a fixer should check while here: that issue's Cause 1 also requires the unsigned browser SignUp itself to be SERVED rather than refused, and the companion check cognito-idp.browser-origin-sign-up-response-carries-cors-headers still reports unsigned SignUp answered 400 MissingAuthenticationTokenException — so the 400 seen in the second trace below may still be that missing-auth refusal rather than the schema refusal. The missing CORS headers are a defect either way, and the first trace below is clean evidence of them on a response whose status and body are correct.
Traces: cognito-idp.browser-origin-unsigned-admin-create-user-rejected, cognito-idp.browser-origin-sign-up-missing-required-attribute-rejected.

## Evidence
POST / with Origin: https://app.example.com, Content-Type: application/x-amz-json-1.1 and X-Amz-Target: AWSCognitoIdentityProviderService.AdminCreateUser, unsigned: answered HTTP 400 with the expected body {"__type":"MissingAuthenticationTokenException","message":"Missing Authentication Token"}, and "AssertionError: Access-Control-Allow-Origin was None" (expected "*"; the response must also carry Access-Control-Expose-Headers: x-amzn-RequestId,x-amzn-ErrorType,x-amzn-ErrorMessage,Date and x-amzn-ErrorType: MissingAuthenticationTokenException:).
The same request shape for AWSCognitoIdentityProviderService.SignUp against a pool whose schema makes an attribute required, with that attribute omitted: answered HTTP 400 and "AssertionError: Access-Control-Allow-Origin on the 400 was None".

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Create a user pool (and, for the SignUp case, one whose Schema marks an attribute Required) and an app client.
3. POST / to the cognito-idp endpoint with headers Origin: https://app.example.com, Content-Type: application/x-amz-json-1.1 and X-Amz-Target: AWSCognitoIdentityProviderService.AdminCreateUser, with no SigV4 signature; read the response headers.
4. Repeat with X-Amz-Target: AWSCognitoIdentityProviderService.SignUp omitting the schema-required attribute.
5. Both answers are 400 and neither carries Access-Control-Allow-Origin: * or Access-Control-Expose-Headers: x-amzn-RequestId,x-amzn-ErrorType,x-amzn-ErrorMessage,Date.
