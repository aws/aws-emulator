Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.create-dataset-type-outside-enum-rejected personalize.dataset-group-domain-outside-enum-rejected personalize.metric-attribution-without-output-role-rejected
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.create-dataset-type-outside-enum-rejected|run#20|AssertionError|assert got == want, f"datasetType {bad_type!r} answered {got!r}, expected {want!r}"
Issue-Key: personalize.dataset-group-domain-outside-enum-rejected|run#8|AssertionError|assert message == expected, f"refusal message was {message!r}, expected {expected!r}"
Issue-Key: personalize.metric-attribution-without-output-role-rejected|run#33|AssertionError|assert message == expected, f"refusal message was {message!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# personalize: 2 net-new causes — an off-list datasetType is refused as a modeled-enum violation, and every constraint-violation message echoes the offending value where AWS writes only "Value at '<path>'"

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataset

## Description
Two net-new root causes in how this service words refusals.

Cause 1 of 2: CreateDataset refuses an off-list datasetType with an invented enum-constraint sentence.
AWS: Smithy CreateDataset.datasetType is a plain string (target DatasetType, @required, length 0..256, pattern ^[A-Za-z_]+$) — NOT a modeled enum — documented as "One of the following (case insensitive) values: Interactions Items Users Actions Action_Interactions"; the modeled refusal is InvalidInputException (HTTP 400). Recorded behavior: a pattern-legal value that names no dataset type is refused with HTTP 400 InvalidInputException and the message "<datasetType> is not a valid dataset type" — the fixed text is " is not a valid dataset type" and the single variable part is the datasetType value taken verbatim from the request.
Emulator: answers InvalidInputException "Value '<datasetType>' at 'datasetType' failed to satisfy constraint: Member must be one of [Interactions, Items, Users, Actions, Action_Interactions]" — i.e. it words a service-level lookup failure as if datasetType were a modeled enum. Source: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_dataset.rs lines 181-188.
Failing check: personalize.create-dataset-type-outside-enum-rejected.

Cause 2 of 2: the shared boundary validator's violation message echoes the offending value; AWS's does not.
AWS: for a request the service refuses at the boundary, the message is "1 validation error detected: Value at '<member path>' failed to satisfy constraint: <rule>" — the fixed text is "1 validation error detected: Value at '", "' failed to satisfy constraint: " and the rule clause ("Member must not be null", "Member must satisfy enum value set: [ECOMMERCE, VIDEO_ON_DEMAND]" for Smithy CreateDatasetGroup.domain → Domain enum); the only variable parts are the member path and, for an enum, the modeled value set. The value that was sent is NOT reproduced. Code ValidationException for a missing required member, InvalidInputException/400 where the service models it.
Emulator: inserts the value into the same template — "Value 'RETAIL' at 'domain' failed to satisfy constraint: Member must satisfy enum value set: [...]" and "Value null at 'metricsOutputConfig.roleArn' failed to satisfy constraint: Member must not be null" — so every boundary refusal of this service carries an extra token AWS omits. This is the shared constraint-violation renderer (aws-smithy-schema-server constraints / smithy_server_runtime::render_refusal) as surfaced for Personalize, not per-operation code; the same divergence shows up on CreateDatasetImportJob (filed separately under personalize__s3).
Failing checks: personalize.dataset-group-domain-outside-enum-rejected, personalize.metric-attribution-without-output-role-rejected.

Why (both): callers and tests that branch on, log or alarm against AWS's refusal text see a sentence AWS never produces; for cause 1 the wrong framing also claims datasetType is enum-constrained at the wire boundary, which the model contradicts and which hides that the value failed a service lookup, not a schema constraint.

Fix: cause 1 — the CreateDataset handler's datasetType resolution (create_dataset.rs, the canonical_dataset_type arm): word the modeled InvalidInputException as "<value> is not a valid dataset type". Cause 2 — the shared violation-message builder used by the request validator for this service: emit "Value at '<path>' …" without the offending value, for both the null-member and enum-value-set rules.

Traces: personalize.create-dataset-type-outside-enum-rejected, personalize.dataset-group-domain-outside-enum-rejected, personalize.metric-attribution-without-output-role-rejected.

## Evidence
Cause 1 — expected ('InvalidInputException', 'Clicks is not a valid dataset type'); actual ('InvalidInputException', "Value 'Clicks' at 'datasetType' failed to satisfy constraint: Member must be one of [Interactions, Items, Users, Actions, Action_Interactions]").
Cause 2 — expected "1 validation error detected: Value at 'domain' failed to satisfy constraint: Member must satisfy enum value set: [ECOMMERCE, VIDEO_ON_DEMAND]"; actual "1 validation error detected: Value 'RETAIL' at 'domain' failed to satisfy constraint: Member must satisfy enum value set: [ECOMMERCE, VIDEO_ON_DEMAND]". And expected "1 validation error detected: Value at 'metricsOutputConfig.roleArn' failed to satisfy constraint: Member must not be null"; actual "1 validation error detected: Value null at 'metricsOutputConfig.roleArn' failed to satisfy constraint: Member must not be null".

## Steps to Reproduce
Cause 1: create a dataset group and an Interactions schema, then CreateDataset(name, datasetGroupArn, schemaArn, datasetType='Clicks') — a value matching ^[A-Za-z_]+$ that names no type — and read the refusal message.
Cause 2a: CreateDatasetGroup(name, domain='RETAIL') with client-side parameter validation disabled and read the refusal message.
Cause 2b: CreateMetricAttribution(name, datasetGroupArn, metrics=[...], metricsOutputConfig={'s3DataDestination': {...}}) omitting metricsOutputConfig.roleArn, with parameter validation disabled, and read the refusal message.
