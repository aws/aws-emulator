Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation__wafv2.deploy-webacl-association-blocks-a-matching-request-at-the-stage-then-stack-delete-removes-it
Issue-Key: apigateway__cloudformation__wafv2.deploy-webacl-association-blocks-a-matching-request-at-the-stage-then-stack-delete-removes-it|run#23|AssertionError|assert blocked_body == '{"message":"Forbidden"}', (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 51d0a12fae73f776edc0331cd07250156965c4f2

# apigateway + cloudformation + wafv2: the WAF_FILTERED 403 body served for a Block rule with no CustomResponse carries a trailing newline

> _Note: this issue was identified against the code base at commit `51d0a12fae73f776edc0331cd07250156965c4f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: the default WAF_FILTERED gateway response a deployed REST stage serves when an associated WAFv2 Web ACL blocks a request is written with a trailing newline (LF) appended after the JSON object. The check is listed under '### apigateway__cloudformation__wafv2' and is marked neither ALREADY FILED nor OWNED; the WebACLAssociation itself works — the matching request is blocked with the right status — and only the body framing diverges.

AWS: recorded behavior only — com.amazonaws.apigateway#GatewayResponseType includes WAF_FILTERED, the class the data plane renders when an associated Web ACL blocks the request; wafv2's Block action without a CustomResponse leaves the response to the protected service. For a REST stage that answer is exactly HTTP 403 with body `{"message":"Forbidden"}` — one compact JSON object, entirely fixed text, with no trailing newline or whitespace and nothing taken from the request.
Emulator: the same status and JSON plus one extra 0x0A byte: `{"message":"Forbidden"}\n`.
Why: the refusal body is a byte-exact contract. A client that byte-compares the body, hashes it or reads Content-Length sees a body one byte longer than AWS's and cannot recognise the block; a strict JSON reader that forbids trailing data fails. A WAF test that distinguishes a Block with no CustomResponse (403 {"message":"Forbidden"}) from a Block with one (the custom status/body) can no longer match the first case.
Fix: the execute-api data plane's gateway-response serializer (the writer that renders a gateway-response body into the HTTP response) — emit the body with no appended line terminator. The WAF association, the stack create and the stack-delete disassociation are not at fault.
Traces: apigateway__cloudformation__wafv2.deploy-webacl-association-blocks-a-matching-request-at-the-stage-then-stack-delete-removes-it. The same single serializer defect appears under four other headings and is filed once per heading: '### apigateway' (INVALID_API_KEY/THROTTLED/UNAUTHORIZED), '### apigateway__lambda' (AUTHORIZER_CONFIGURATION_ERROR, RESOURCE_NOT_FOUND), '### apigateway__dynamodb__lambda' and '### apigateway__lambda__secretsmanager'.

## Evidence
Suite detail, verbatim:
[mismatch] apigateway__cloudformation__wafv2.deploy-webacl-association-blocks-a-matching-request-at-the-stage-then-stack-delete-removes-it — `AssertionError: a Block rule with no CustomResponse answers {"message":"Forbidden"}; got '{"message":"Forbidden"}\n'` (check line 274 asserts `blocked_body == '{"message":"Forbidden"}'`).
Expected (AWS): body bytes exactly `{"message":"Forbidden"}` (23 bytes) with HTTP 403.
Actual (emulator): 24 bytes — the same text with 0x0A appended. The 403 status and the blocking decision agree, so the divergence is isolated to body framing.
Not requirements (per-run values): the stack name, Web ACL name/id/ARN, REST API id, invoke host/port, stage name, request ids and timestamps.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite(); re-replay apigateway__cloudformation__wafv2.deploy-webacl-association-blocks-a-matching-request-at-the-stage-then-stack-delete-removes-it.
2. Deploy a CloudFormation stack declaring a REST API with a deployed stage, an AWS::WAFv2::WebACL whose rule matches on a request attribute with Action: Block and NO CustomResponse, and an AWS::WAFv2::WebACLAssociation binding the ACL to the stage ARN.
3. Issue a request to the stage that matches the Block rule.
4. Expect HTTP 403 with body bytes exactly `{"message":"Forbidden"}`. Observed: 403 with `{"message":"Forbidden"}\n`.
5. Delete the stack and confirm the same request is served again (this part already behaves).
6. Compare the response body BYTES (e.g. `curl -s ... | xxd | tail -1`), not a parsed JSON value.
