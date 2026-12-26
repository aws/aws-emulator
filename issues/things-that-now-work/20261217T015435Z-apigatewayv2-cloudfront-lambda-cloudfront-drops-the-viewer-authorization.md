Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cloudfront__lambda.all-viewer-except-host-policy-forwards-the-viewer-authorization-to-an-http-api apigatewayv2__cloudfront__lambda.caching-optimized-behavior-without-an-origin-request-policy-withholds-the-viewer-authorization
Issue-Key: apigatewayv2__cloudfront__lambda.all-viewer-except-host-policy-forwards-the-viewer-authorization-to-an-http-api|run#6|AssertionError|assert seen.get("authorization") == token, (
Issue-Key: apigatewayv2__cloudfront__lambda.caching-optimized-behavior-without-an-origin-request-policy-withholds-the-viewer-authorization|run#6|AssertionError|assert control.get("authorization") == token, (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 5c8463bb73772a0aec29148ce0bf3934685d04d6

# apigatewayv2__cloudfront__lambda: CloudFront drops the viewer Authorization header, so an HTTP API origin never receives it even with AllViewerExceptHostHeader

> _Note: this issue was identified against the code base at commit `5c8463bb73772a0aec29148ce0bf3934685d04d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Cause 1 of 1: a CloudFront cache behavior that is supposed to forward the viewer's Authorization header to its origin forwards nothing.
  AWS: the origin request policy decides which viewer headers reach the origin. With the managed Managed-AllViewerExceptHostHeader policy (and with any behavior configured to forward the viewer headers), a request carrying 'Authorization: <value>' is delivered to the HTTP API origin with that exact header value, which the integration then echoes back; only a behavior with no origin request policy and a caching policy that does not include Authorization withholds it. Recorded behavior only (the CloudFront model names the policy ids but states no header rule).
  Emulator: the origin receives no Authorization header at all — the echoing Lambda reports authorization=None both on the AllViewerExceptHostHeader behavior and on the forwarding control behavior of the caching-optimized check. The withholding leg is therefore indistinguishable from the forwarding leg.
  Why: every authenticated request routed through CloudFront to an API Gateway origin loses its credentials, so a JWT/IAM/Lambda-authorizer protected API behind a distribution rejects every request, and the whole point of the AllViewerExceptHostHeader policy is unobservable.
  Fix: the CloudFront distribution request-forwarding path in the cloudfront service crate — apply the behavior's origin request policy (and the cache policy's header list) when building the origin request, instead of stripping viewer headers.
  Traces: apigatewayv2__cloudfront__lambda.all-viewer-except-host-policy-forwards-the-viewer-authorization-to-an-http-api, apigatewayv2__cloudfront__lambda.caching-optimized-behavior-without-an-origin-request-policy-withholds-the-viewer-authorization.

## Evidence
- AssertionError: the origin received Authorization None, expected the viewer's 'Bearer <token>' (behavior using the managed Managed-AllViewerExceptHostHeader origin request policy; the token value itself is generated per run, the requirement is that the origin sees the viewer's exact value).
- AssertionError: the forwarding behavior's origin received Authorization None (the control behavior of the caching-optimized check, which must forward while the policy-less caching-optimized behavior withholds).

## Steps to Reproduce
1. Create an HTTP API whose AWS_PROXY Lambda integration echoes the request headers it received, and deploy it.
2. CreateDistribution with that API's endpoint as the origin and a cache behavior using the managed caching-disabled cache policy plus the managed AllViewerExceptHostHeader origin request policy (4135ea2d-6df8-44a3-9df3-4b5a84be39ad / Managed-AllViewerExceptHostHeader).
3. GET the distribution path with header 'Authorization: Bearer <token>' and read the echoed headers -> AWS shows the same Authorization value at the origin; the emulator shows none. Repeat with a caching-optimized behavior and no origin request policy, which must withhold it.
