Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-token-vault-get-unknown-id-not-found
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-token-vault-get-unknown-id-not-found bedrock-agentcore-control-token-vault-set-cmk-unknown-id-not-found bedrock-agentcore-control-dataset-version-publish-freezes-examples payment-connector-update-input-bounds bedrock-agentcore-control-harness-create-ready-and-duplicate-name bedrock-agentcore-control-configuration-bundle-update-input-validation bedrock-agentcore-control-evaluator-update-description-and-rubric
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|GetTokenVault|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|SetTokenVaultCMK|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|ListDatasetExamples|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdatePaymentConnector|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreateHarness|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateConfigurationBundle|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateConfigurationBundle|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|UpdateConfigurationBundle|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|UpdateEvaluator|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateEvaluator|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|UpdateEvaluator|4xx->4xx|status
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# Not-found and conflict errors use emulator-specific messages and the wrong status class

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTokenVault

## Description
7 causes. For an absent resource, a duplicate name or a missing required body member, the emulator returns a message AWS does not use — and in two causes the wrong status class altogether, reporting a resource as missing when AWS reports the request as invalid.

Cause 1 of 7: GetTokenVault on an unknown id.
AWS: Smithy: GetTokenVault models ResourceNotFoundException @httpError(404). The recording shows the message "Token Vault not found" — entirely fixed text, no identifier interpolated.
Emulator: 404 with "Failed to retrieve token vault because it doesn't exist. Retry the request with a different resource identifier."
Why: a client matching the AWS sentence does not match; the message is a requirement of the error class.
Fix: the GetTokenVault handler's not-found error construction.
Traces: bedrock-agentcore-control-token-vault-get-unknown-id-not-found#task#1.

Cause 2 of 7: SetTokenVaultCMK on an unknown id.
AWS: same 404 ResourceNotFoundException with "Token Vault not found".
Emulator: 404 with the same generic "Failed to retrieve token vault because it doesn't exist..." sentence.
Fix: the SetTokenVaultCMK handler's not-found error construction.
Traces: bedrock-agentcore-control-token-vault-set-cmk-unknown-id-not-found#task#1.

Cause 3 of 7: ListDatasetExamples for a dataset version that was never published.
AWS: 404 ResourceNotFoundException whose message is "Dataset version <version> not found for datasetId=<datasetId>" — fixed text "Dataset version ", " not found for datasetId="; variable parts are the requested version and the dataset id from the request.
Emulator: 404 with "Failed to retrieve dataset version because it doesn't exist. Retry the request with a different resource identifier." — it names neither the version nor the dataset.
Why: a client cannot tell from the message which version of which dataset was missing, so it cannot log or branch on it.
Fix: the ListDatasetExamples handler's version-resolution error construction.
Traces: bedrock-agentcore-control-dataset-version-publish-freezes-examples#task#9.

Cause 4 of 7: UpdatePaymentConnector names the wrong missing resource.
AWS: 404 ResourceNotFoundException with "Payment manager not found: managerId=<paymentManagerId>" — the manager is resolved FIRST, so when the manager is absent AWS reports the manager, not the connector. Fixed text "Payment manager not found: managerId="; the id comes from the request path.
Emulator: 404 with "Payment connector not found: connectorId=<paymentConnectorId>, managerId=<paymentManagerId>" — it reports the connector as the missing resource.
Why: a client is told to create the connector when the manager that would own it does not exist, so the remediation it attempts cannot succeed.
Fix: the UpdatePaymentConnector handler's resolution order (resolve and report the payment manager before the connector).
Traces: payment-connector-update-input-bounds#task#3.

Cause 5 of 7: CreateHarness duplicate-name conflict message.
AWS: Smithy: CreateHarness models ConflictException @httpError(409). The recording shows the message "An agent with the specified name already exists. Use a different name and try again." — entirely fixed text, with no name interpolated.
Emulator: 409 with "Harness with name '<harnessName>' already exists in this account".
Why: the status matches but a client matching the AWS sentence does not; the emulator also echoes the caller's name where AWS does not.
Fix: the CreateHarness handler's duplicate-name conflict error construction.
Traces: bedrock-agentcore-control-harness-create-ready-and-duplicate-name#task#5.

Cause 6 of 7: UpdateConfigurationBundle with no components answers 404 instead of 400.
AWS: Smithy: UpdateConfigurationBundle models both ValidationException @httpError(400) and ResourceNotFoundException @httpError(404); components is a required member of the bundle representation. The recording shows 400 with the message "components field is required for UpdateConfigurationBundle" — entirely fixed text.
Emulator: 404 ResourceNotFoundException with "Configuration bundle not found": it attempts to load the bundle before validating the body and reports the bundle as missing.
Why: a client is told the bundle does not exist when the real problem is the omitted components member, so it recreates a bundle that already exists.
Fix: the UpdateConfigurationBundle handler must validate required body members before resolving the bundle.
Traces: bedrock-agentcore-control-configuration-bundle-update-input-validation#task#2.

Cause 7 of 7: UpdateEvaluator on a built-in evaluator answers 404 instead of 400.
AWS: Smithy: EvaluatorId admits built-in ids (pattern branch Builtin\.[a-zA-Z0-9._-]+) and GetEvaluatorResponse carries lockedForModification, so a built-in evaluator EXISTS but may not be modified. UpdateEvaluator models ValidationException @httpError(400). The recording shows 400 with "Built-in evaluator update is not allowed" — entirely fixed text.
Emulator: 404 ResourceNotFoundException with "Evaluator does not exist" — it does not know the built-in evaluator catalogue, so it reports the id as unknown.
Why: a client is told a documented built-in evaluator does not exist, instead of that it is locked for modification.
Fix: the UpdateEvaluator handler must recognise built-in evaluator ids and refuse modification with a validation error.
Traces: bedrock-agentcore-control-evaluator-update-description-and-rubric#task#5.

## Evidence
Replay of simparity-wire-aws-v1. GetTokenVault 404 and SetTokenVaultCMK 404: `$.message: value_mismatch (expected 'Token Vault not found', got "Failed to retrieve token vault because it doesn't exist. Retry the request with a different resource identifier.")`. ListDatasetExamples 404: `expected 'Dataset version 2 not found for datasetId=<datasetId>', got "Failed to retrieve dataset version because it doesn't exist. ..."`. UpdatePaymentConnector 404: `expected 'Payment manager not found: managerId=<managerId>', got 'Payment connector not found: connectorId=<connectorId>, managerId=<managerId>'`. CreateHarness 409: `expected 'An agent with the specified name already exists. Use a different name and try again.', got "Harness with name '<name>' already exists in this account"`. UpdateConfigurationBundle: `status: expected 400, got 404`, `expected 'components field is required for UpdateConfigurationBundle', got 'Configuration bundle not found'`, errortype ResourceNotFoundException. UpdateEvaluator: `status: expected 400, got 404`, `expected 'Built-in evaluator update is not allowed', got 'Evaluator does not exist'`, errortype ResourceNotFoundException.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay bedrock-agentcore-control-token-vault-get-unknown-id-not-found task#1 and bedrock-agentcore-control-token-vault-set-cmk-unknown-id-not-found task#1 — both messages diverge from 'Token Vault not found'.
3. Replay bedrock-agentcore-control-dataset-version-publish-freezes-examples task#9 — the message names neither the version nor the dataset.
4. Replay payment-connector-update-input-bounds task#3 — the connector is reported missing instead of the manager.
5. Replay bedrock-agentcore-control-harness-create-ready-and-duplicate-name task#5 — the 409 message diverges.
6. Replay bedrock-agentcore-control-configuration-bundle-update-input-validation task#2 — 404 instead of 400.
7. Replay bedrock-agentcore-control-evaluator-update-description-and-rubric task#5 — 404 instead of 400.
