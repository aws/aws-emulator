Issue-Source: trace-sweep-divergence
Issue-Trace: function-js-2-crypto-hmac-sha256-hex-test-output
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: function-js-2-crypto-hmac-sha256-hex-test-output
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|TestFunction|2xx->2xx|$.TestResult.FunctionErrorMessage
Issue-Key: cloudfront|TestFunction|2xx->2xx|$.TestResult.FunctionOutput
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# CloudFront TestFunction cannot run a function that requires the built-in crypto module

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestFunction

## Description
Cause 1 of 1: the CloudFront Functions runtime behind TestFunction does not provide `require`, so any function using the runtime's built-in crypto module fails instead of executing.
AWS: Smithy TestFunction (POST /2020-05-31/function/{Name}/test, success 200) returns TestResult with FunctionOutput and FunctionErrorMessage. The cloudfront-js-2.0 runtime provides built-in modules loaded with `require`, including the crypto module used for HMAC/SHA digests. The recording shows a successful test: FunctionErrorMessage is the empty string and FunctionOutput is the function's returned event object, here the request with the computed digest echoed in a header ('x-hmac').
Emulator: 200 with FunctionErrorMessage 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. Error: ReferenceError: require is not defined' and FunctionOutput '{}' — `require` is undefined in the sandbox, so the function body aborts on its first line and produces no event object.
Why: every CloudFront Function that signs, hashes or verifies a value — the main reason to use the runtime's crypto module — cannot be developed or tested against the emulator: TestFunction reports it as broken and returns no output, and by extension such a function would not run at the edge either.
Fix: the function-execution sandbox used by the TestFunction handler in the cloudfront service crate must expose the runtime's built-in modules via `require` (at minimum 'crypto', with createHmac/createHash and hex/base64 digests) for runtime cloudfront-js-2.0, and leave FunctionErrorMessage empty on success.
Traces: function-js-2-crypto-hmac-sha256-hex-test-output#task#2.

## Evidence
Cluster service=cloudfront|TestFunction|status=200->200 (function-js-2-crypto-hmac-sha256-hex-test-output#task#2): "$.TestResult.FunctionErrorMessage: value_mismatch (expected '', got 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. Error: ReferenceError: require is not defined')" and "$.TestResult.FunctionOutput: value_mismatch (expected '{\"request\":{\"method\":\"GET\",\"uri\":\"/index.html\",\"querystring\":{},\"headers\":{\"host\":{\"value\":\"example.com\"},\"x-hmac\":{\"value\":\"<hex digest>\"}},\"cookies\":{}}}', got '{}')" — the digest value itself is computed from the request and the function's key, the structure and the empty error message are the requirement.

## Steps to Reproduce
1. Replay fixture function-js-2-crypto-hmac-sha256-hex-test-output: create a cloudfront-js-2.0 function whose handler does `var crypto = require('crypto')` and sets a header to an HMAC-SHA256 hex digest of the request. 2. At step task#2 POST /2020-05-31/function/<Name>/test with the viewer-request event object — expect 200 with TestResult.FunctionErrorMessage '' and FunctionOutput carrying the returned request including the digest header; observe FunctionErrorMessage 'ReferenceError: require is not defined' and FunctionOutput '{}'.
