Issue-Source: trace-sweep-divergence
Issue-Trace: securityhub-list-invitations-page-size-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityhub-list-invitations-page-size-bounds
Issue-Shape-Id: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Key: securityhub|ListInvitations|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Trace-Services: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Commit: 2cfeca4e42ebdabd351a64e219628e5f4a8e044f

# securityhub ListInvitations MaxResults bound rejection wires the wrong error identity on x-amzn-errortype

> _Note: this issue was identified against the code base at commit `2cfeca4e42ebdabd351a64e219628e5f4a8e044f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInvitations

## Description
Cause 1 of 1: GET /invitations (ListInvitations) rejects an out-of-bounds MaxResults with the right HTTP status but the wrong error identity on the wire.

AWS: Smithy: ListInvitations.MaxResults targets CrossAccountMaxResults, an integer with @range min 1 / max 50, bound as httpQuery "MaxResults" on GET /invitations; the operation models InvalidInputException (client, httpError 400), InvalidAccessException (401), LimitExceededException (429) and InternalException (500). The recorded responses for every MaxResults value outside 1..50 are HTTP 400, so the status class is settled by the recording. The error identity that AWS actually puts on the restJson1 x-amzn-errortype header for this out-of-range rejection is asserted by SHAPE in the fixture ('<shaped-not-asserted>'), so the recording does not pin a literal string, but it does establish that the value the emulator sends is not of the shape AWS wires. Per restJson1, the error identity travels on the x-amzn-errortype response header and (for the SDKs that read it) in the body's error-code field, and for an error class the status, the error code and the error message are all requirements: the message's fixed text is AWS's wording for the out-of-range input class (per the model, "The request was rejected because you supplied an invalid or out-of-range value for an input parameter."), with the variable parts — the member name (maxResults) and the offending value — taken from the request. Hypothesis: AWS rejects the @range violation at the request-validation layer with the framework's validation error type rather than the service-modeled InvalidInputException, which is why a literal InvalidInputException does not satisfy the recorded shape; the recording, not this hypothesis, is the requirement.

Emulator: the replay shows the emulator answering all three MaxResults bound probes with HTTP 400 and x-amzn-errortype: InvalidInputException — the same hard-coded error type for every step of the fixture — which fails the recorded header assertion ($headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'InvalidInputException')). Status 400 itself matches; nothing else in the response diverges.

Why: an SDK client deserializes a restJson1 error by the x-amzn-errortype header, so the exception object it raises is chosen by that string. A caller that catches the validation error AWS raises for an out-of-range page size — or that branches on the error code to clamp MaxResults and retry — sees a different exception type from the emulator than from AWS, so the catch arm never fires and the request-validation failure surfaces as an unhandled/unknown error instead. Pagination-bounds probing, which is exactly what this fixture models, is therefore untestable against the emulator.

Fix: the ListInvitations handler's input validation and the securityhub error serializer — the MaxResults @range check must raise the error class AWS raises for an out-of-range httpQuery integer, and the serializer must wire that class's code on x-amzn-errortype (and in the body) along with AWS's message text for that class, with the member name and offending value filled in from the request. Do not special-case the three recorded values; the rule is the @range bound 1..50 from the model.

Traces: securityhub-list-invitations-page-size-bounds#task#1 (representative), #task#2, #task#3 — all three in one cluster, divergence key service=securityhub|ListInvitations|status=400->400|keys=$headers.x-amzn-errortype. No open issue owns this step: the two other open securityhub issues (20261029T180317Z-securityhub-mutations-are-not-reflected-by-later-reads.md and 20261119T005715Z-securityhub-listsecuritycontroldefinitions-serves-a-truncated-text-divergent-control.md) own the DescribeActionTargets and ListSecurityControlDefinitions clusters respectively and carry neither this fixture nor this step.

## Evidence
Replay of fixture securityhub-list-invitations-page-size-bounds (trace set simparity-wire-aws-v1), steps task#1, task#2, task#3, operation ListInvitations, verdict mismatch.

Expected (recording): HTTP 400, x-amzn-errortype asserted by shape ('<shaped-not-asserted>') — i.e. the recorded AWS error identity for an out-of-range MaxResults.
Actual (emulator):   HTTP 400, x-amzn-errortype: InvalidInputException.
Reported detail:     "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'InvalidInputException')".
affected_count: 3; affected: securityhub-list-invitations-page-size-bounds#task#1, #task#2, #task#3.

Model evidence: Smithy ListInvitations input member MaxResults -> CrossAccountMaxResults (integer, @range min 1 max 50), httpQuery "MaxResults", http GET /invitations (success code 200); errors InternalException(500), InvalidAccessException(401), InvalidInputException(400), LimitExceededException(429). InvalidInputException doc: "The request was rejected because you supplied an invalid or out-of-range value for an input parameter."

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture securityhub-list-invitations-page-size-bounds from trace set simparity-wire-aws-v1, steps task#1 / task#2 / task#3.
3. Equivalently by hand: send GET /invitations?MaxResults=<value outside 1..50> (e.g. 0 and 51) to the securityhub data listener with sigv4 credentials.
4. Observe HTTP 400 with response header x-amzn-errortype: InvalidInputException.
5. Compare with the recorded AWS response for the same request: status 400, but an error identity on x-amzn-errortype that does not match the literal InvalidInputException the emulator sends (the recording asserts that header by shape).
