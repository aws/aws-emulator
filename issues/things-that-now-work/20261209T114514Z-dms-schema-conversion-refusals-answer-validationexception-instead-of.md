Issue-Source: trace-sweep-divergence
Issue-Trace: dms-conversion-configuration-and-maintenance-refused-for-absent-resources
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dms-conversion-configuration-and-maintenance-refused-for-absent-resources metadata-model-calls-name-no-existing-project dms-metadata-model-creation-and-exports-refused-for-absent-project schema-conversion-requests-refused-without-the-project
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|ModifyConversionConfiguration|4xx->4xx|$.__type
Issue-Key: dms|CancelMetadataModelConversion|4xx->4xx|$.__type
Issue-Key: dms|CancelMetadataModelCreation|4xx->4xx|$.__type
Issue-Key: dms|StartMetadataModelExportAsScript|4xx->4xx|$.__type
Issue-Key: dms|StartMetadataModelExportToTarget|4xx->4xx|$.__type
Issue-Key: dms|StartMetadataModelCreation|4xx->4xx|$.__type
Issue-Key: dms|StartMetadataModelAssessment|4xx->4xx|$.__type
Issue-Key: dms|StartMetadataModelConversion|4xx->4xx|$.__type
Issue-Key: dms|DescribeMetadataModel|4xx->4xx|$.__type
Issue-Key: dms|DescribeExtensionPackAssociations|4xx->4xx|$.__type
Issue-Key: dms|DescribeExtensionPackAssociations|4xx->4xx|$.message
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# dms schema-conversion refusals answer ValidationException instead of InvalidParameterValueException

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyConversionConfiguration

## Description
10 causes, all the same fault in a different operation: every DMS schema-conversion / metadata-model operation that refuses a request naming a MigrationProjectIdentifier the account does not hold answers with the emulator's generic framework error `ValidationException` instead of the DMS service error `InvalidParameterValueException` that the recordings show AWS returning. The HTTP status (400) is right in every case; the `__type` discriminator in the awsJson1_1 body is wrong, and in cause 10 the message text is wrong as well.

Shared root cause (hypothesis): these handlers route the migration-project lookup failure (and in cause 10 the MigrationProjectIdentifier length check) through the shared input-validation layer that emits `ValidationException` with the generic "N validation error(s) detected: ..." template, instead of raising the DMS-specific `InvalidParameterValueException` the service raises for an argument whose value names no such resource / is out of bounds.

Cause 1 of 10: ModifyConversionConfiguration.
  AWS: recorded behavior only — the Smithy model binds ModifyConversionConfiguration with MigrationProjectIdentifier required and does not model `InvalidParameterValueException` at all (it is a wire-only DMS error; `smithy_query shape=InvalidParameterValueException` -> not found). The recorded response is HTTP 400 with `__type` = `InvalidParameterValueException`.
  Emulator: HTTP 400 with `__type` = `ValidationException`.
  Why: a client that branches on the error code (retry/report paths, `botocore` `ClientError.response['Error']['Code']`, or a modelled-exception catch) never matches `InvalidParameterValueException`, so the "no such migration project" condition is indistinguishable from a malformed-input condition.
  Fix: the operation's refusal path — raise the DMS `InvalidParameterValueException` for the absent-project case rather than falling through to the shared validation serializer.
  Traces: dms-conversion-configuration-and-maintenance-refused-for-absent-resources#task#2.

Cause 2 of 10: CancelMetadataModelConversion. AWS: recorded behavior only — 400 `InvalidParameterValueException`. Emulator: 400 `ValidationException`. Why/Fix: as cause 1, in this operation's refusal path. Traces: dms-conversion-configuration-and-maintenance-refused-for-absent-resources#task#4 (also metadata-model-calls-name-no-existing-project#task#9).

Cause 3 of 10: CancelMetadataModelCreation. AWS: recorded behavior only — 400 `InvalidParameterValueException`. Emulator: 400 `ValidationException`. Why/Fix: as cause 1. Traces: dms-metadata-model-creation-and-exports-refused-for-absent-project#task#2.

Cause 4 of 10: StartMetadataModelExportAsScript. AWS: recorded behavior only — 400 `InvalidParameterValueException`. Emulator: 400 `ValidationException`. Why/Fix: as cause 1. Traces: dms-metadata-model-creation-and-exports-refused-for-absent-project#task#3.

Cause 5 of 10: StartMetadataModelExportToTarget. AWS: recorded behavior only — 400 `InvalidParameterValueException`. Emulator: 400 `ValidationException`. Why/Fix: as cause 1. Traces: dms-metadata-model-creation-and-exports-refused-for-absent-project#task#4.

Cause 6 of 10: StartMetadataModelCreation. AWS: recorded behavior only — 400 `InvalidParameterValueException` (Smithy: StartMetadataModelCreation models AccessDeniedFault/ResourceAlreadyExistsFault/ResourceNotFoundFault/ResourceQuotaExceededFault, none of them `ValidationException`). Emulator: 400 `ValidationException`. Why/Fix: as cause 1. Traces: dms-metadata-model-creation-and-exports-refused-for-absent-project#task#6.

Cause 7 of 10: StartMetadataModelAssessment. AWS: recorded behavior only — 400 `InvalidParameterValueException`. Emulator: 400 `ValidationException`. Why/Fix: as cause 1. Traces: metadata-model-calls-name-no-existing-project#task#4.

Cause 8 of 10: StartMetadataModelConversion. AWS: recorded behavior only — 400 `InvalidParameterValueException`. Emulator: 400 `ValidationException`. Why/Fix: as cause 1. Traces: metadata-model-calls-name-no-existing-project#task#8.

Cause 9 of 10: DescribeMetadataModel. AWS: recorded behavior only — 400 `InvalidParameterValueException`. Emulator: 400 `ValidationException`. Why/Fix: as cause 1. Traces: schema-conversion-requests-refused-without-the-project#task#4.

Cause 10 of 10: DescribeExtensionPackAssociations with an over-long MigrationProjectIdentifier — BOTH the code and the message diverge.
  AWS: Smithy: DescribeExtensionPackAssociations.MigrationProjectIdentifier targets MigrationProjectIdentifier with @length min 0 max 255. The recorded refusal is 400 `InvalidParameterValueException` whose message is the DMS argument-length template: fixed text "The parameter value ", then the submitted value, then " is not valid for argument ", the member name as DMS spells it (MigrationProjectIdentifier, PascalCase), then " due to its length ", the submitted value's actual length, " exceeds ", the modelled maximum, "." — i.e. only the value, its length and the limit vary; everything else is fixed text.
  Emulator: 400 `ValidationException` with the generic framework template "1 validation error detected: Value '<value>' at 'migrationProjectIdentifier' failed to satisfy constraint: Member must have length less than or equal to 255" — wrong error code, wrong wording, and the member rendered lowerCamelCase.
  Why: a client cannot tell an argument-length refusal from any other input problem, and anything that parses the message for the offending argument/limit finds neither the DMS phrasing nor the PascalCase member name.
  Fix: this operation's validation — the MigrationProjectIdentifier length check must raise `InvalidParameterValueException` with the DMS argument-length message, not the shared ValidationException serializer.
  Traces: schema-conversion-requests-refused-without-the-project#task#6.

No open issue covers these: the dms open issues are per-operation unimplemented-stub items plus one about StartReplicationTaskAssessmentRun's S3AccessDeniedFault message (20261209T104213Z-dms-startreplicationtaskassessmentrun-...), none of which touch the schema-conversion error code.

## Evidence
Per-cause expected (recorded AWS) vs actual (emulator), all at HTTP 400:
1. ModifyConversionConfiguration — __type expected 'InvalidParameterValueException', got 'ValidationException' (dms-conversion-configuration-and-maintenance-refused-for-absent-resources#task#2)
2. CancelMetadataModelConversion — same, #task#4 (+ metadata-model-calls-name-no-existing-project#task#9)
3. CancelMetadataModelCreation — same, dms-metadata-model-creation-and-exports-refused-for-absent-project#task#2
4. StartMetadataModelExportAsScript — same, #task#3
5. StartMetadataModelExportToTarget — same, #task#4
6. StartMetadataModelCreation — same, #task#6
7. StartMetadataModelAssessment — same, metadata-model-calls-name-no-existing-project#task#4
8. StartMetadataModelConversion — same, metadata-model-calls-name-no-existing-project#task#8
9. DescribeMetadataModel — same, schema-conversion-requests-refused-without-the-project#task#4
10. DescribeExtensionPackAssociations — __type expected 'InvalidParameterValueException', got 'ValidationException'; message expected "The parameter value <256-char value> is not valid for argument MigrationProjectIdentifier due to its length 256 exceeds 255.", got "1 validation error detected: Value '<256-char value>' at 'migrationProjectIdentifier' failed to satisfy constraint: Member must have length less than or equal to 255" (schema-conversion-requests-refused-without-the-project#task#6)

Model evidence: smithy_query query=shape shape=InvalidParameterValueException -> not present in the DMS model (wire-only error, so it must be emitted by the handler); ExportMetadataModelAssessment/DescribeExtensionPackAssociations/StartMetadataModelCreation all take MigrationProjectIdentifier @length min 0 max 255.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. For causes 1-9: call the named operation with a MigrationProjectIdentifier (or conversion-configuration identifier) that the account does not hold — e.g. fixture dms-metadata-model-creation-and-exports-refused-for-absent-project step task#6 (StartMetadataModelCreation). Observe HTTP 400 with __type ValidationException where the recording has InvalidParameterValueException.
3. For cause 10: call DescribeExtensionPackAssociations with a 256-character MigrationProjectIdentifier (fixture schema-conversion-requests-refused-without-the-project step task#6). Observe the generic ValidationException length message instead of the DMS InvalidParameterValueException argument-length message.
