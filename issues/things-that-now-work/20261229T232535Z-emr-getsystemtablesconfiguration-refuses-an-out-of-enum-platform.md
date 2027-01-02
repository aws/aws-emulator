Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr.get-system-tables-configuration-unknown-platform-rejected
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: emr.get-system-tables-configuration-unknown-platform-rejected|run#10|AssertionError|assert got == ("ValidationException", "Platform is not supported."), (
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82

# emr: GetSystemTablesConfiguration refuses an out-of-enum Platform with the generic framework constraint sentence instead of EMR's 'Platform is not supported.'

> _Note: this issue was identified against the code base at commit `4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSystemTablesConfiguration

## Description
ONE net-new root cause (service heading `### emr` of behavioral suite simparity-behavioral-aws-v1). The failing check is not marked ALREADY FILED or OWNED in the replay report.

Cause 1 of 1: the out-of-enum Platform refusal is the generic request-validation sentence, not EMR's own.
AWS:      Smithy (com.amazonaws.emr#ElasticMapReduce): GetSystemTablesConfiguration(Platform target enum SystemTablesPlatform, values EMR_EC2 | EMR_SERVERLESS | EMR_EKS) -> GetSystemTablesConfigurationOutput{Configurations required, @length 0..4}, errors AccessDeniedException (403), InternalServerException (500), ThrottlingException (429) and ValidationException (400). The model gives no message text, so the sentence is recorded behavior only: a Platform value outside the enum is refused with HTTP 400, Error.Code `ValidationException` and the wholly fixed Message `Platform is not supported.` — no variable part at all: it neither echoes the rejected value nor names a member path or the allowed set. The refusal changes nothing: the unfiltered read afterwards reports the same per-platform modes as before.
Emulator: HTTP 400 with the correct error code but Message `1 validation error detected: Value '<value>' at 'platform' failed to satisfy constraint: Member must satisfy enum value set: [EMR_SERVERLESS, EMR_EKS, EMR_EC2]` — the generic framework constraint sentence, which interpolates the rejected value, the lower-cased member path and the enum set, none of which AWS emits for this operation.
Why:      ValidationException is shared by every input fault of this operation, so the message is the only discriminator; a client, CLI wrapper or runbook matching AWS's sentence does not recognise the refusal, and anything that snapshots or diffs error bodies sees a member path and enum listing AWS never sends. It is also a family defect: the same generic sentence leaking through EMR's refusal path has already been filed and fixed for other EMR members (see fixed issues 20261209T115042Z-elasticmapreduce-emr-identifier-refusals-answer-a-generic-framework-validationexception.md and 20261217T001156Z-elasticmapreduce-emr-length-and-control-character-identifier-refusals-emit.md); neither carries this operation's replay key, so this surface was left behind.
Fix:      GetSystemTablesConfiguration's Platform validation in the EMR service crate's handler — reject an out-of-enum Platform in the operation's own validation branch with ValidationException and the fixed sentence `Platform is not supported.`, instead of letting the generic shape-constraint validator author the message.
Traces:   emr.get-system-tables-configuration-unknown-platform-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the booted emulator: 315/364 passed (86.5%), 46 mismatched, 3 errored, bootstrap_signal false. Service heading `### emr`: 247/270 (91%), 23 failed; this one is net-new (not ALREADY FILED, not OWNED).

emr.get-system-tables-configuration-unknown-platform-rejected [mismatch]. The check's earlier arms all passed: the unfiltered get_system_tables_configuration() describes EMR_EC2 with a Mode in {ALL, NONE} and no EMR_LAMBDA, and the read narrowed to Platform='EMR_EC2' describes only EMR_EC2 with the same Mode. Then `get_system_tables_configuration(Platform='EMR_LAMBDA')` was expected to raise ('ValidationException', 'Platform is not supported.'). Replay: `AssertionError: a platform outside the enum must be refused as invalid, got ('ValidationException', "1 validation error detected: Value 'EMR_LAMBDA' at 'platform' failed to satisfy constraint: Member must satisfy enum value set: [EMR_SERVERLESS, EMR_EKS, EMR_EC2]")`. The status (400) and the error code (`ValidationException`) already match; only the message diverges. `EMR_LAMBDA` is this check's probe input, not part of the expected template — the expected sentence has no variable part.

## Steps to Reproduce
Boot the emulator and replay emr.get-system-tables-configuration-unknown-platform-rejected from behavioral suite simparity-behavioral-aws-v1 (service heading `### emr`). By hand:
1. get_system_tables_configuration() — must describe EMR_EC2 (and no platform outside the enum), every SystemTables.Mode in {ALL, NONE}.
2. get_system_tables_configuration(Platform='EMR_EC2') — must describe only EMR_EC2, with the Mode the unfiltered read reported.
3. get_system_tables_configuration(Platform='EMR_LAMBDA') (any value outside EMR_EC2|EMR_SERVERLESS|EMR_EKS) — must answer HTTP 400 with Error.Code `ValidationException` and Message exactly `Platform is not supported.`, with no echo of the rejected value, no `at 'platform'` member path and no enum listing.
4. get_system_tables_configuration() again — the per-platform modes must be unchanged by the refused read.
