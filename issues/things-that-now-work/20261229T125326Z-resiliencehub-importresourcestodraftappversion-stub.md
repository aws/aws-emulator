Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resiliencehub.resource-drifts-page-by-max-results-after-source-stack-grows resiliencehub.resource-group-import-maps-group-and-resolves-its-member
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|ImportResourcesToDraftAppVersion|NotImplemented
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351

# Implement resiliencehub ImportResourcesToDraftAppVersion: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportResourcesToDraftAppVersion

## Description
`ImportResourcesToDraftAppVersion` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/import_resources_to_draft_app_version.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `ImportResourcesToDraftAppVersion` call, so each one unblocks only when `ImportResourcesToDraftAppVersion` works: `resiliencehub.resource-drifts-page-by-max-results-after-source-stack-grows`, `resiliencehub.resource-group-import-maps-group-and-resolves-its-member`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/import_resources_to_draft_app_version.rs`. Replaying the corpus, the emulator refused the `ImportResourcesToDraftAppVersion` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ImportResourcesToDraftAppVersion operation: operation ImportResourcesToDraftAppVersion is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the resiliencehub emulator
Call ImportResourcesToDraftAppVersion and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
