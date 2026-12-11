Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline.listed-rule-type-is-accepted-in-a-stage-condition codepipeline.stage-condition-rule-missing-required-property-rejected
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|ListRuleTypes|NotImplemented
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: f0075947f923c7190acbc035bec27fdc79b38862

# Implement codepipeline ListRuleTypes: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f0075947f923c7190acbc035bec27fdc79b38862`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRuleTypes

## Description
`ListRuleTypes` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/list_rule_types.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `ListRuleTypes` call, so each one unblocks only when `ListRuleTypes` works: `codepipeline.listed-rule-type-is-accepted-in-a-stage-condition`, `codepipeline.stage-condition-rule-missing-required-property-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/list_rule_types.rs`. Replaying the corpus, the emulator refused the `ListRuleTypes` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListRuleTypes operation: operation ListRuleTypes is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the codepipeline emulator
Call ListRuleTypes and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
