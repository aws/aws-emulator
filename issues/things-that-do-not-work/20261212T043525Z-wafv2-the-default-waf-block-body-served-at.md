Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.deploy-ipset-cloudformation-membership-enforced wafv2.deploy-webacl-cfn-blocks-matching-request wafv2.deploy-webacl-cloudformation-enforces-block-rule
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.deploy-ipset-cloudformation-membership-enforced|run#20|AssertionError|assert member_body == '{"message":"Forbidden"}', f"expected WAF's default block body, got {member_body!r}"
Issue-Key: wafv2.deploy-webacl-cfn-blocks-matching-request|run#19|AssertionError|assert blocked_body == '{"message":"Forbidden"}', f"expected WAF's default block body, got {blocked_body!r}"
Issue-Key: wafv2.deploy-webacl-cloudformation-enforces-block-rule|run#17|AssertionError|assert blocked_body == '{"message":"Forbidden"}', f"expected WAF's default block body, got {blocked_body!r}"
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: cfd4ca4e93bcec8f793a88c7c969a0a067f76042

# wafv2: the default WAF block body served at a protected API Gateway stage carries a trailing newline — {"message":"Forbidden"}\n instead of {"message":"Forbidden"}

> _Note: this issue was identified against the code base at commit `cfd4ca4e93bcec8f793a88c7c969a0a067f76042`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateWebACL

## Description
Cause 1 of 1: when a WAFv2 Web ACL whose rule Action is Block (with NO CustomResponse) is associated with a deployed REST API stage, the 403 the data plane serves for a matching request is written with one extra 0x0A byte appended after the JSON object. Failing checks: wafv2.deploy-ipset-cloudformation-membership-enforced, wafv2.deploy-webacl-cfn-blocks-matching-request, wafv2.deploy-webacl-cloudformation-enforces-block-rule. All three are listed under '### wafv2' and are marked neither ALREADY FILED nor OWNED. NOTE: open issue 20261211T214813Z-apigateway-cloudformation-wafv2-the-waf-filtered-403-body.md describes the same serializer defect but is keyed to the check under '### apigateway__cloudformation__wafv2'; it does not carry the three replay keys above, so they are filed here. They are not new defects beyond that one — a single fix should close both, but these keys must be re-replayed to confirm it.

AWS: recorded behavior only. The wafv2 model's Block action (com.amazonaws.wafv2#BlockAction) with no CustomResponse member leaves the refusal body to the protected service; for an API Gateway REST stage that is the WAF_FILTERED gateway response, exactly HTTP 403 with body bytes `{"message":"Forbidden"}` — one compact JSON object, 23 bytes, entirely fixed text, no trailing newline or whitespace, with no part taken from the request or from state. The allow path (non-matching request -> 200) and the block decision itself agree with AWS; only the body framing diverges.
Emulator: HTTP 403 with `{"message":"Forbidden"}\n` — the same text plus one appended line terminator (24 bytes).
Why: a refusal body is a byte-exact contract. A client that byte-compares or hashes the body, or reads Content-Length, sees a body one byte longer than AWS's and cannot recognise the WAF block; a strict JSON reader that forbids trailing data fails outright. A test that distinguishes a Block with no CustomResponse (403 `{"message":"Forbidden"}`) from a Block that does define a CustomResponse (that response's own status/body) can no longer match the first case.
Fix: the execute-api data plane's gateway-response serializer — the writer that renders a gateway-response body (WAF_FILTERED here) into the HTTP response — must emit the body with no appended line terminator. The WebACL/IPSet creation, the CloudFormation provisioning, AssociateWebACL, GetWebACLForResource and the rule evaluation are all correct in these checks and are not at fault.
Traces: wafv2.deploy-ipset-cloudformation-membership-enforced, wafv2.deploy-webacl-cfn-blocks-matching-request, wafv2.deploy-webacl-cloudformation-enforces-block-rule.

## Evidence
Suite details, verbatim:
[mismatch] wafv2.deploy-ipset-cloudformation-membership-enforced — `AssertionError: expected WAF's default block body, got '{"message":"Forbidden"}\n'` (asserts `member_body == '{"message":"Forbidden"}'`).
[mismatch] wafv2.deploy-webacl-cfn-blocks-matching-request — `AssertionError: expected WAF's default block body, got '{"message":"Forbidden"}\n'` (check line 3233 of the replay listing asserts `blocked_body == '{"message":"Forbidden"}'`).
[mismatch] wafv2.deploy-webacl-cloudformation-enforces-block-rule — `AssertionError: expected WAF's default block body, got '{"message":"Forbidden"}\n'`.

Expected (AWS): status 403; body bytes exactly `{"message":"Forbidden"}` (23 bytes). Fixed text: the entire string; variable parts: none.
Actual (emulator): status 403 (correct); body `{"message":"Forbidden"}` followed by 0x0A (24 bytes).
In each check the preceding assertions pass — the stack reaches CREATE_COMPLETE, GetWebACLForResource resolves the stage to the deployed ACL ARN, the rule's action reads back as Block, the matching request is refused 403 and the non-matching request is served 200 — so the divergence is isolated to the body framing.
Not requirements (per-run values): stack names, Web ACL / IPSet names, ids and ARNs, REST API id, stage name, invoke host and port, request ids and timestamps.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite(); re-replay wafv2.deploy-webacl-cfn-blocks-matching-request, wafv2.deploy-webacl-cloudformation-enforces-block-rule and wafv2.deploy-ipset-cloudformation-membership-enforced.
2. Create a REGIONAL REST API with a MOCK GET integration on the root resource and deploy it to a stage.
3. Deploy a CloudFormation stack declaring an AWS::WAFv2::WebACL (Scope REGIONAL, DefaultAction Allow) with one rule whose Statement matches a request attribute (a SingleHeader ByteMatchStatement, or an IPSetReferenceStatement for the IPSet check) and whose Action is Block with NO CustomResponse.
4. AssociateWebACL the ACL ARN to the stage ARN (retrying WAFUnavailableEntityException) and confirm GetWebACLForResource resolves it.
5. GET the stage invoke URL with the matching attribute. Expect HTTP 403 with body bytes exactly `{"message":"Forbidden"}`. Observed: 403 with `{"message":"Forbidden"}\n`.
6. Compare the response body BYTES, not a parsed JSON value (e.g. `curl -s ... | xxd | tail -1`): the emulator's last byte is 0a.
7. A non-matching GET still returns 200, which already behaves correctly.
