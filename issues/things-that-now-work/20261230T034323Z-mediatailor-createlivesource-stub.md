Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediatailor.list-live-sources-small-pages-concatenate-to-unpaged-list
Issue-Shape-Id: com.amazonaws.mediatailor#MediaTailor
Issue-Key: mediatailor|CreateLiveSource|NotImplemented
Issue-Finder-Service: com.amazonaws.mediatailor#MediaTailor
Issue-Trace-Services: com.amazonaws.mediatailor#MediaTailor
Issue-Commit: e835224e49e40bc62c7870b754f1f934d1bc5e83

# Implement mediatailor CreateLiveSource: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `e835224e49e40bc62c7870b754f1f934d1bc5e83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLiveSource

## Description
`CreateLiveSource` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-mediatailor-mediatailor/src/ops/create_live_source.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CreateLiveSource` call, so each one unblocks only when `CreateLiveSource` works: `mediatailor.list-live-sources-small-pages-concatenate-to-unpaged-list`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-mediatailor-mediatailor/src/ops/create_live_source.rs`. Replaying the corpus, the emulator refused the `CreateLiveSource` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateLiveSource operation: operation CreateLiveSource is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the mediatailor emulator
Call CreateLiveSource and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
