Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms.collaboration-analysis-template-view-follows-member-template
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms.collaboration-analysis-template-view-follows-member-template|_until#18|AssertionError|raise AssertionError(f"{what}: last read {value!r}")
Issue-Commit: 24a4d662d4924748a117391123b6fdcac5eeb66f

# Implement cleanrooms GetCollaborationAnalysisTemplate: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `24a4d662d4924748a117391123b6fdcac5eeb66f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCollaborationAnalysisTemplate

## Description
`GetCollaborationAnalysisTemplate` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/get_collaboration_analysis_template.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `GetCollaborationAnalysisTemplate` call, so each one unblocks only when `GetCollaborationAnalysisTemplate` works: `cleanrooms.collaboration-analysis-template-view-follows-member-template`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/get_collaboration_analysis_template.rs`. Replaying the corpus, the emulator refused the `GetCollaborationAnalysisTemplate` call: File "check_cleanrooms_collaboration_analysis_template_view_follows_member_template.py", line 173, in run
    _until(
  File "check_cleanrooms_collaboration_analysis_template_view_follows_member_template.py", line 105, in _until
    raise AssertionError(f"{what}: last read {value!r}")
AssertionError: GetCollaborationAnalysisTemplate never returned {'id': '9e73fa2c-7121-496b-b928-0acd4f698607', 'arn': 'arn:aws:cleanrooms:us-west-2:000000000000:membership/7ed29b6c-706f-43ff-9678-2a95c218ced8/analysistemplate/9e73fa2c-7121-496b-b928-0acd4f698607', 'name': 'sim2real-cat-tpl-b58956ea2d76', 'description': 'regional filter', 'collaborationId': '4f0f7f5c-8016-4716-a45e-bb24a2cdbaa2', 'collaborationArn': 'arn:aws:cleanrooms:us-west-2:000000000000:collaboration/4f0f7f5c-8016-4716-a45e-bb24a2cdbaa2', 'creatorAccountId': '000000000000', 'format': 'SQL', 'source': {'text': 'SELECT region_code FROM sales_source WHERE region_code = :code'}, 'analysisParameters': [{'name': 'code', 'type': 'VARCHAR', 'defaultValue': 'west'}]}: last read ('NotImplemented', 'operation GetCollaborationAnalysisTemplate is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the cleanrooms emulator
Call GetCollaborationAnalysisTemplate and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
