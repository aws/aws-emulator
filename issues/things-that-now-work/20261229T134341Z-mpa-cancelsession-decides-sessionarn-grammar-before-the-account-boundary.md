Issue-Source: trace-sweep-divergence
Issue-Trace: mpa-cancel-session-arn-grammar-cells
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mpa-cancel-session-arn-grammar-cells
Issue-Shape-Id: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Key: mpa|CancelSession|4xx->4xx|$.Message
Issue-Key: mpa|CancelSession|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mpa|CancelSession|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Trace-Services: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: d87306a18bc683ece37895db16ff8f84ba671883

# CancelSession decides SessionArn grammar before the account boundary, answering 400 ValidationException where AWS answers 403 AccessDeniedException

> _Note: this issue was identified against the code base at commit `d87306a18bc683ece37895db16ff8f84ba671883`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelSession

## Description
Cause 1 of 1: CancelSession refuses a SessionArn that is outside the caller's account with the malformed-ARN ValidationException instead of the authorization denial, because the handler screens the ARN grammar before it screens the account boundary. The recorded fixture exercises three SessionArn grammar cells (fixture mpa-cancel-session-arn-grammar-cells, steps task#1, task#2, task#3) and every one of them diverges identically, which is why they cluster as one cause.

AWS: PUT /sessions/{SessionArn} answers 403 AccessDeniedException for these values. Smithy: CancelSession$SessionArn is @httpLabel @required, @length(min 20, max 2048), @pattern "^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:session/[a-zA-Z0-9._-]+/[a-zA-Z0-9_-]+$"; CancelSession's modeled errors include AccessDeniedException (httpError 403) and ValidationException (httpError 400). The model does not state which of the two refusals is decided first, so for the ORDER this is recorded behavior only: the recorded response for all three cells is HTTP 403 with body member Message = "Access Denied." and an x-amzn-errortype the fixture does not assert beyond its shape. "Access Denied." is wholly FIXED text for this error class on this service - it carries no variable part taken from the request or from state, so it must be reproduced verbatim and must not be expanded with the submitted ARN. The status 403 and the AccessDeniedException error code are likewise requirements. Hypothesis: AWS evaluates the authorization boundary off the raw ARN string (the account field read positionally) before any grammar validation runs, so an ARN that is simultaneously outside the caller's account and outside the @pattern is reported as a denial, not as a malformed value.

Emulator: all three cells answer HTTP 400 with x-amzn-errortype: ValidationException and Message = "Invalid Resource Arn". Replay detail for the representative step: "status: expected 403, got 400; $.Message: value_mismatch (expected 'Access Denied.', got 'Invalid Resource Arn'); $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')". The emulator's own addressed-ARN screen numbers the grammar check 1 and the account boundary 2 and returns on the first, so the 403 branch is unreachable for any ARN that also fails the pattern.

Why: a client that distinguishes authorization failures from input failures mis-handles every one of these responses. 403/AccessDeniedException is a terminal permission signal that drives credential or role remediation, while 400/ValidationException tells the caller its own argument is malformed and should be rebuilt; an SDK error matcher keyed on AccessDeniedException never fires, retry and alarm policies that treat access denials specially never engage, and the emulator additionally discloses that it parsed and rejected an ARN the caller is not authorized to address at all.

Fix: the refusal ORDER in the CancelSession handler's SessionArn validation path - the shared addressed-ARN screen it delegates to must evaluate the account boundary against the ARN's account field before it rejects on the member's grammar, so a cross-account value yields AccessDeniedException (403, Message "Access Denied.") and only an in-account value that still fails the @pattern yields ValidationException (400). Note that open issue 20261227T114015Z-mpa-cancelsession-error-response.md covers the SAME path but asserts the opposite conclusion - that the handler's grammar-first order is correct and only its header comment is wrong. This replay shows the order itself is the defect, so that issue does not cover this finding and its documentation-only remedy would entrench the divergence.

Traces: mpa-cancel-session-arn-grammar-cells#task#1 (representative), #task#2, #task#3 - all three cells of the same cluster.

## Evidence
Fixture mpa-cancel-session-arn-grammar-cells, steps task#1 / task#2 / task#3, operation CancelSession (service mpa), verdict mismatch, divergence_key service=mpa|CancelSession|status=403->400|keys=$.Message,$headers.x-amzn-errortype,status.

Expected (recorded AWS response):
  HTTP 403
  x-amzn-errortype: AccessDeniedException (asserted by shape only)
  {"Message": "Access Denied."}

Actual (emulator):
  HTTP 400
  x-amzn-errortype: ValidationException
  {"Message": "Invalid Resource Arn"}

Replay detail, verbatim:
  status: expected 403, got 400
  $.Message: value_mismatch (expected 'Access Denied.', got 'Invalid Resource Arn')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')

Message anatomy: "Access Denied." is entirely fixed text for AccessDeniedException on this service - no request value, resource id, account id or member name is interpolated into it. "Invalid Resource Arn" is the emulator's malformed-ARN sentence and belongs to the ValidationException class that must not be reached for these inputs.

Model grounding (smithy_query, services/service-com-amazonaws-mpa-awsfluffycoreservice/smithy-model/com-amazonaws-mpa-awsfluffycoreservice.json): CancelSession http PUT /sessions/{SessionArn}, code 200, idempotent; input member SessionArn @httpLabel @required @length(20,2048) @pattern ^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:session/[a-zA-Z0-9._-]+/[a-zA-Z0-9_-]+$; errors AccessDeniedException(403), ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400).

Score impact: 3 of 45 replayed steps, the only divergence in the corpus (score_pct 93.3).

## Steps to Reproduce
1. Boot the emulator from this checkout and confirm it serves mpa (/__admin/health answers 200 and the data listener accepts).
2. Replay fixture mpa-cancel-session-arn-grammar-cells, step task#1: issue PUT /sessions/{SessionArn} for CancelSession with a SessionArn whose account field is not the caller's account and which also falls outside the member's @pattern (for example an account field that is not twelve digits).
3. Observe the emulator answers HTTP 400 with x-amzn-errortype: ValidationException and {"Message": "Invalid Resource Arn"}.
4. Compare with the recorded AWS response for that step: HTTP 403, AccessDeniedException, {"Message": "Access Denied."}.
5. Repeat for steps task#2 and task#3 of the same fixture - the other two grammar cells diverge identically, confirming the refusal order and not a per-cell value is at fault.
6. After a fix, re-replay all three steps: each must answer 403 AccessDeniedException with the exact message "Access Denied.", while an in-account SessionArn that still violates the @pattern must continue to answer 400 ValidationException.
