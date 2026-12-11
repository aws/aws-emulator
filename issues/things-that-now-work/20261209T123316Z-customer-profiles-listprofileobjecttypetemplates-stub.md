Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.get-profile-object-type-template-rejects-an-unlisted-template-id customer-profiles.object-type-built-from-a-listed-template-inherits-its-settings-and-stores-no-fields customer-profiles.put-profile-object-type-rejects-an-unlisted-template-id
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListProfileObjectTypeTemplates|NotImplemented
Issue-Commit: f435937e472eb25d0a2cdcf033226b58357f9309

# Implement customer-profiles ListProfileObjectTypeTemplates: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f435937e472eb25d0a2cdcf033226b58357f9309`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfileObjectTypeTemplates

## Description
`ListProfileObjectTypeTemplates` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/list_profile_object_type_templates.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `ListProfileObjectTypeTemplates` call, so each one unblocks only when `ListProfileObjectTypeTemplates` works: `customer-profiles.get-profile-object-type-template-rejects-an-unlisted-template-id`, `customer-profiles.object-type-built-from-a-listed-template-inherits-its-settings-and-stores-no-fields`, `customer-profiles.put-profile-object-type-rejects-an-unlisted-template-id`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/list_profile_object_type_templates.rs`. Replaying the corpus, the emulator refused the `ListProfileObjectTypeTemplates` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListProfileObjectTypeTemplates operation: operation ListProfileObjectTypeTemplates is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the customer-profiles emulator
Call ListProfileObjectTypeTemplates and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
