Issue-Source: trace-sweep-divergence
Issue-Trace: get-metric-data-v2-request-refusals
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-metric-data-v2-request-refusals connect-stop-contact-media-processing-refusals stop-contact-media-processing-request-refusals
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|GetMetricDataV2|4xx->4xx|$.Message
Issue-Key: connect|GetMetricDataV2|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|GetMetricDataV2|4xx->4xx|status
Issue-Key: connect|StopContactMediaProcessing|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 73269aeb957a23ada58a31e2031c6a04e7ccb3d3

# connect: GetMetricDataV2 and StopContactMediaProcessing refusals carry wrong status and message text

> _Note: this issue was identified against the code base at commit `73269aeb957a23ada58a31e2031c6a04e7ccb3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricDataV2

## Description
Four causes in the connect crate, all of them refusal paths that answer with a generic placeholder instead of the refusal AWS actually returns: three on GetMetricDataV2 (two wrong messages, one wrong status AND message AND error type) and one on StopContactMediaProcessing (wrong resource-type token). A fixer must close all FOUR before submitting.

Cause 1 of 4 - GetMetricDataV2 refuses an out-of-range reporting window with a generic 'Invalid parameter: <member>' instead of the time-range message.
AWS: Smithy (services/service-com-amazonaws-connect-amazonconnectservice): GetMetricDataV2 -> POST /metrics/data; required input members ResourceArn (ARN), StartTime (Timestamp), EndTime (Timestamp), Filters (@length 1..5), Metrics; modeled client errors are InvalidParameterException(@httpError 400), InvalidRequestException(400), ResourceNotFoundException(404) and ThrottlingException(429). The model documents StartTime as 'The timestamp, in UNIX Epoch time format, at which to start the reporting interval ... The time must be before the end time timestamp ... Historical metrics are available for 3 months.' When the requested window is not a valid reporting interval relative to now (e.g. an EndTime in the future, or a window that does not lie within the current time), the refusal is HTTP 400 with Message 'Time range not valid. Start and End Time must be within the current time'. That message is entirely fixed text - it names no member and interpolates no request value, which is precisely why it is a requirement and not a per-run string.
Emulator: answers HTTP 400 (correct status) but with Message 'Invalid parameter: EndTime' - the crate's generic per-member constraint message, i.e. the window check is wired into the same code path that reports a syntactically bad member rather than into the time-range validator. Replay reports $.Message value_mismatch (expected 'Time range not valid. Start and End Time must be within the current time', got 'Invalid parameter: EndTime') on 3 recorded steps of fixture get-metric-data-v2-request-refusals.
Why: a caller cannot tell a malformed timestamp from a semantically rejected window. Clients that branch on the message (or surface it to an operator) conclude the EndTime field itself is unparseable and re-encode the timestamp instead of moving the window inside the allowed range, so every retry is refused identically.
Fix: the connect crate's GetMetricDataV2 validation - give the start/end window check its own refusal carrying the fixed AWS time-range text, separate from the generic 'Invalid parameter: <member>' builder.
Traces: get-metric-data-v2-request-refusals#task#1 (representative), plus the other steps of that cluster: get-metric-data-v2-request-refusals#task#2, #task#4.

Cause 2 of 4 - GetMetricDataV2 refuses a window longer than the selected interval allows with 'Invalid parameter: StartTime' and the wrong error type.
AWS: same operation and modeled errors as Cause 1. The window length AWS permits depends on the Interval (IntervalDetails) selected; for the default/TOTAL interval the maximum is 35 days (the model's StartTime documentation states 'By default the time range between start and end time is 35 days'). A window exceeding that is refused with HTTP 400 and Message 'The time range specified is too long for the interval selected. The maximum time range for the TOTAL interval is 35 days.' In that message the fixed text is 'The time range specified is too long for the interval selected. The maximum time range for the <INTERVAL> interval is <N> days.'; the variable parts are the interval name taken from the request's Interval member and the limit for that interval, so the message is request-derived, not a recorded constant. The recorded response also asserts an error type for this refusal that is NOT InvalidParameterException (replay flags the emulator's x-amzn-errortype as a shape mismatch against the recording). Hypothesis: AWS classifies a semantically over-long window as InvalidRequestException(400) rather than a per-parameter InvalidParameterException, since no single parameter is individually invalid.
Emulator: answers HTTP 400 with Message 'Invalid parameter: StartTime' and x-amzn-errortype: InvalidParameterException - again the generic per-member builder, with no interval-length check at all.
Why: the caller is told a single timestamp member is invalid, when in fact both timestamps are well-formed and only their SPAN is too wide for the chosen interval. A client has no way to learn the 35-day ceiling or which interval it applies to, so it cannot split the query into conforming windows - the usual correct remediation; code that dispatches on x-amzn-errortype also routes this into per-parameter handling instead of request-level handling.
Fix: the connect crate's GetMetricDataV2 validation and its error serializer - add the interval-vs-window-length check emitting the templated too-long-range message, and emit the error type the recording asserts rather than defaulting every 400 to InvalidParameterException.
Traces: get-metric-data-v2-request-refusals#task#3.

Cause 3 of 4 - GetMetricDataV2 answers an authorization refusal with 404 ResourceNotFoundException instead of 400.
AWS: same operation; ResourceArn is a required ARN naming the instance/queue resource being reported on. When the caller is not permitted to report on the named resource, AWS refuses with HTTP 400 and Message 'Invalid request. You do not have access to this resource.' - fixed text, no interpolation - rather than disclosing whether the resource exists. ResourceNotFoundException(404) is modeled for a resource that genuinely does not resolve, which is a different condition.
Emulator: answers HTTP 404 with Message 'Resource not found' and x-amzn-errortype: ResourceNotFoundException. Replay reports status: expected 400, got 404; $.Message value_mismatch (expected 'Invalid request. You do not have access to this resource.', got 'Resource not found'); and an x-amzn-errortype shape mismatch. So the handler collapses 'not authorized for this resource' into its generic not-found path.
Why: the status CLASS a client sees changes - SDK retry/error-mapping layers and application branching treat 404 ResourceNotFoundException as 'provision or re-resolve the resource' and 400 as 'this request will never be accepted as-is'. A client therefore loops re-creating or re-looking-up a resource that exists, and never surfaces the access problem to an operator; it is also an information-disclosure difference, since AWS deliberately does not confirm existence here.
Fix: the connect crate's GetMetricDataV2 handler - distinguish 'resource not visible/permitted to this caller' from 'resource absent' and refuse the former with 400 and the fixed access message, keeping 404 ResourceNotFoundException for genuinely unresolvable ResourceArns.
Traces: get-metric-data-v2-request-refusals#task#9.

Cause 4 of 4 - StopContactMediaProcessing's 404 names InstanceId when the CONTACT is what cannot be resolved.
AWS: Smithy (same model): StopContactMediaProcessing -> POST /contact/stop-contact-media-processing, input members InstanceId (@length 1..100) and ContactId (@length 1..256); modeled client errors AccessDeniedException(403), InternalServiceException(500), InvalidParameterException(400), InvalidRequestException(400), LimitExceededException(429), ResourceNotFoundException(@httpError 404). AWS resolves the containing instance first and only then the contact inside it, so when the InstanceId names an existing instance and the ContactId names no contact in it, the refusal is HTTP 404 ResourceNotFoundException with Message 'Resource not found of Type: CONTACT'. The fixed text is 'Resource not found of Type: ' and the single variable part is the token naming WHICH resource failed to resolve, derived from the request and the emulator's state - 'InstanceId' when the instance is unresolvable, 'CONTACT' when the instance resolved and the contact did not.
Emulator: status (404) and error type are right, but Message is 'Resource not found of Type: InstanceId' for every miss, including the recorded cases where the instance resolves and only the contact is absent - the handler labels each miss with the outer identifier unconditionally. Replay reports $.Message value_mismatch (expected 'Resource not found of Type: CONTACT', got 'Resource not found of Type: InstanceId') on 3 steps across 2 fixtures.
Why: that token is the only part of the refusal telling a caller which identifier was wrong. Handed 'InstanceId', a client re-resolves or re-creates the Connect instance - which is present and valid - and never corrects the contact id it actually got wrong, so the call can never succeed.
Fix: the connect crate's StopContactMediaProcessing handler plus the shared Connect not-found message builder - look the instance up first and label with 'InstanceId' only when THAT lookup fails, then look the contact up and label with 'CONTACT'.
Traces: connect-stop-contact-media-processing-refusals#task#1 (representative), plus connect-stop-contact-media-processing-refusals#task#2 and stop-contact-media-processing-request-refusals#task#3.

Related but NOT covering these: open issue 20261226T233030Z-connect-stopcontactmediaprocessing-404-names-the-wrong-resource-type.md describes the MIRROR direction on StopContactMediaProcessing (expected 'InstanceId', got 'CONTACT') from a different fixture and owns only that replay key; open issue 20261227T155141Z-connect-startcontactmediaprocessing-404-names-instanceid-when-the-contact.md carries the same mislabelling on the sibling StartContactMediaProcessing. Neither carries these fixtures/steps, and neither touches GetMetricDataV2.

## Evidence
Replay of trace set simparity-wire-aws-v1, service=connect. Four net-new divergence clusters, 8 recorded steps total:

1) divergence key service=connect|GetMetricDataV2|status=400->400|keys=$.Message - representative get-metric-data-v2-request-refusals#task#1 (cluster: #task#1, #task#2, #task#4), expected status 400, actual 400:
     $.Message: value_mismatch
       expected 'Time range not valid. Start and End Time must be within the current time'
       got      'Invalid parameter: EndTime'
   Message anatomy: entirely fixed text; no request- or state-derived part.

2) divergence key service=connect|GetMetricDataV2|status=400->400|keys=$.Message,$headers.x-amzn-errortype - get-metric-data-v2-request-refusals#task#3, expected status 400, actual 400:
     $.Message: value_mismatch
       expected 'The time range specified is too long for the interval selected. The maximum time range for the TOTAL interval is 35 days.'
       got      'Invalid parameter: StartTime'
     $headers.x-amzn-errortype: shape_mismatch
       expected '<shaped-not-asserted>'
       got      'InvalidParameterException'
   Message anatomy: fixed text 'The time range specified is too long for the interval selected. The maximum time range for the <INTERVAL> interval is <N> days.'; variable parts are the interval name from the request's Interval member and that interval's documented maximum (35 days for TOTAL).

3) divergence key service=connect|GetMetricDataV2|status=400->404|keys=$.Message,$headers.x-amzn-errortype,status - get-metric-data-v2-request-refusals#task#9, expected status 400, actual 404:
     status: expected 400, got 404
     $.Message: value_mismatch
       expected 'Invalid request. You do not have access to this resource.'
       got      'Resource not found'
     $headers.x-amzn-errortype: shape_mismatch (got 'ResourceNotFoundException')
   Message anatomy: entirely fixed text.

4) divergence key service=connect|StopContactMediaProcessing|status=404->404|keys=$.Message - representative connect-stop-contact-media-processing-refusals#task#1 (cluster: connect-stop-contact-media-processing-refusals#task#1, #task#2, stop-contact-media-processing-request-refusals#task#3), expected status 404, actual 404:
     $.Message: value_mismatch
       expected 'Resource not found of Type: CONTACT'
       got      'Resource not found of Type: InstanceId'
   Message anatomy: fixed text 'Resource not found of Type: '; variable part is the token naming the resource that failed to resolve, taken from the request and the emulator's state.

No cluster carries a stub_path, and only the StartContactMediaProcessing cluster (excluded here) carries an owned_by.

## Steps to Reproduce
Cause 1 (get-metric-data-v2-request-refusals#task#1):
1. Boot the emulator and bring up the connect service.
2. POST /metrics/data (GetMetricDataV2) with a valid ResourceArn, Filters (1..5) and Metrics, and a reporting window that is not within the current time (e.g. an EndTime in the future).
3. Expect HTTP 400 with Message 'Time range not valid. Start and End Time must be within the current time'.
4. Observe HTTP 400 with Message 'Invalid parameter: EndTime'.

Cause 2 (get-metric-data-v2-request-refusals#task#3):
1. Call GetMetricDataV2 with the TOTAL interval and a StartTime/EndTime window longer than 35 days.
2. Expect HTTP 400 with Message 'The time range specified is too long for the interval selected. The maximum time range for the TOTAL interval is 35 days.' and the error type the recording asserts (not InvalidParameterException).
3. Observe HTTP 400 with Message 'Invalid parameter: StartTime' and x-amzn-errortype: InvalidParameterException.

Cause 3 (get-metric-data-v2-request-refusals#task#9):
1. Call GetMetricDataV2 with a ResourceArn the caller is not permitted to report on.
2. Expect HTTP 400 with Message 'Invalid request. You do not have access to this resource.'
3. Observe HTTP 404 ResourceNotFoundException with Message 'Resource not found'.

Cause 4 (connect-stop-contact-media-processing-refusals#task#1):
1. Seed a Connect instance so its InstanceId resolves.
2. POST /contact/stop-contact-media-processing with {"InstanceId": "<existing instance id>", "ContactId": "<1..256 char id of no existing contact>"}.
3. Expect HTTP 404 ResourceNotFoundException with Message 'Resource not found of Type: CONTACT'.
4. Observe HTTP 404 with Message 'Resource not found of Type: InstanceId'.
