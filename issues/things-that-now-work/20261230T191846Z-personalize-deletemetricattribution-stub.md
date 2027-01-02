Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.metric-attribution-without-output-role-rejected
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|DeleteMetricAttribution|NotImplemented
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 74a3906367ff4d74ee9b18dc60502d872791b091

# Implement personalize DeleteMetricAttribution: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `74a3906367ff4d74ee9b18dc60502d872791b091`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteMetricAttribution

## Description
`DeleteMetricAttribution` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_metric_attribution.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DeleteMetricAttribution` call, so each one unblocks only when `DeleteMetricAttribution` works: `personalize.metric-attribution-without-output-role-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_metric_attribution.rs`. Replaying the corpus, the emulator refused the `DeleteMetricAttribution` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the DeleteMetricAttribution operation: operation DeleteMetricAttribution is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the personalize emulator
Call DeleteMetricAttribution and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
