Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediatailor.delete-source-location-holding-vod-source-rejected mediatailor.vod-source-describe-returns-each-member-create-set
Issue-Shape-Id: com.amazonaws.mediatailor#MediaTailor
Issue-Key: mediatailor|ListVodSources|NotImplemented
Issue-Finder-Service: com.amazonaws.mediatailor#MediaTailor
Issue-Trace-Services: com.amazonaws.mediatailor#MediaTailor
Issue-Commit: 9ab3ca94f9b27e28a52027123635ce2810021eae

# Implement mediatailor ListVodSources: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `9ab3ca94f9b27e28a52027123635ce2810021eae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListVodSources

## Description
`ListVodSources` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-mediatailor-mediatailor/src/ops/list_vod_sources.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `ListVodSources` call, so each one unblocks only when `ListVodSources` works: `mediatailor.delete-source-location-holding-vod-source-rejected`, `mediatailor.vod-source-describe-returns-each-member-create-set`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-mediatailor-mediatailor/src/ops/list_vod_sources.rs`. Replaying the corpus, the emulator refused the `ListVodSources` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListVodSources operation: operation ListVodSources is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the mediatailor emulator
Call ListVodSources and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
