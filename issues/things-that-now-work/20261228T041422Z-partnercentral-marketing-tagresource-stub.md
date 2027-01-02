Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: partnercentral-marketing.campaign-asset-calls-rejected-on-identifier-pattern-before-partner-state
Issue-Shape-Id: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Key: partnercentral-marketing.campaign-asset-calls-rejected-on-identifier-pattern-before-partner-state|_past_validation#23|AssertionError|assert _PAST_VALIDATION.get(got["code"]) == got["status"], (
Issue-Finder-Service: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Trace-Services: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Commit: bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13

# Implement partnercentral-marketing TagResource: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
`TagResource` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator/src/ops/tag_resource.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `TagResource` call, so each one unblocks only when `TagResource` works: `partnercentral-marketing.campaign-asset-calls-rejected-on-identifier-pattern-before-partner-state`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator/src/ops/tag_resource.rs`. Replaying the corpus, the emulator refused the `TagResource` call: File "check_partnercentral_marketing_campaign_asset_calls_rejected_on_identifier_pattern_before_partner_state.py", line 131, in run
    _past_validation("TagResource", _refusal(
  File "check_partnercentral_marketing_campaign_asset_calls_rejected_on_identifier_pattern_before_partner_state.py", line 77, in _past_validation
    assert _PAST_VALIDATION.get(got["code"]) == got["status"], (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: TagResource well-formed on an unknown campaign: expected one of {'AccessDeniedException': 403, 'ResourceNotFoundException': 404}, got 'NotImplemented' HTTP 501 'operation TagResource is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the partnercentral-marketing emulator
Call TagResource and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
