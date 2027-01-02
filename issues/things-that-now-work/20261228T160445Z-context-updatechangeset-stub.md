Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.held-change-set-drops-operation-on-update context.published-change-set-refuses-update
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context|UpdateChangeSet|NotImplemented
Issue-Key: context.published-change-set-refuses-update|run#37|AssertionError|assert (code, msg) == (
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 4210329b643f3e825126dd0f28018e83d15dd8a2

# Implement context UpdateChangeSet: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `4210329b643f3e825126dd0f28018e83d15dd8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateChangeSet

## Description
`UpdateChangeSet` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-context-context/src/ops/update_change_set.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `UpdateChangeSet` call, so each one unblocks only when `UpdateChangeSet` works: `context.held-change-set-drops-operation-on-update`, `context.published-change-set-refuses-update`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-context-context/src/ops/update_change_set.rs`. Replaying the corpus, the emulator refused the `UpdateChangeSet` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the UpdateChangeSet operation: operation UpdateChangeSet is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the context emulator
Call UpdateChangeSet and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
