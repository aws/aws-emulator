Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.object-type-attribute-values-list-each-ingested-value-once-across-profiles customer-profiles.object-type-attribute-values-rejects-a-field-of-another-object-type
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListObjectTypeAttributeValues|NotImplemented
Issue-Commit: f435937e472eb25d0a2cdcf033226b58357f9309

# Implement customer-profiles ListObjectTypeAttributeValues: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f435937e472eb25d0a2cdcf033226b58357f9309`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectTypeAttributeValues

## Description
`ListObjectTypeAttributeValues` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/list_object_type_attribute_values.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `ListObjectTypeAttributeValues` call, so each one unblocks only when `ListObjectTypeAttributeValues` works: `customer-profiles.object-type-attribute-values-list-each-ingested-value-once-across-profiles`, `customer-profiles.object-type-attribute-values-rejects-a-field-of-another-object-type`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/list_object_type_attribute_values.rs`. Replaying the corpus, the emulator refused the `ListObjectTypeAttributeValues` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListObjectTypeAttributeValues operation: operation ListObjectTypeAttributeValues is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the customer-profiles emulator
Call ListObjectTypeAttributeValues and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
