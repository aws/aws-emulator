Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__payment-cryptography.import-key-naming-an-alias-without-a-key-rejected-and-audited-with-its-error-code
Issue-Key: cloudtrail__payment-cryptography.import-key-naming-an-alias-without-a-key-rejected-and-audited-with-its-error-code|run#13|AssertionError|assert got == ("ValidationException", "KeyIdentifier or KeyArn must not be null"), (
Issue-Finder-Service: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Commit: 26c32d7c2e171f1f746f0cc67b7d3a88766a8c0e

# payment-cryptography ImportKey through a key-less alias: ValidationException message names the alias instead of AWS's "KeyIdentifier or KeyArn must not be null"

> _Note: this issue was identified against the code base at commit `26c32d7c2e171f1f746f0cc67b7d3a88766a8c0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportKey

## Description
One cause.

Cause 1 of 1: ImportKey whose KeyMaterial.Tr31KeyBlock.WrappingKeyIdentifier names an alias that exists but has no KeyArn assigned is refused with the wrong ValidationException message. Failing check: cloudtrail__payment-cryptography.import-key-naming-an-alias-without-a-key-rejected-and-audited-with-its-error-code

AWS: recorded behavior only — the Smithy model (services/service-com-amazonaws-paymentcryptography-paymentcryptographycontrolplane) declares ImportKey with error ValidationException (client, httpError 400) and says nothing about the message text. The recording shows AWS refusing this request with HTTP 400, Error.Code "ValidationException" and Error.Message exactly "KeyIdentifier or KeyArn must not be null". That message is entirely fixed text: it has no variable part — AWS does not interpolate the alias name, the key identifier or the member path into it. Hypothesis: AWS resolves the alias first and then re-validates the resolved key identifier, so the refusal is reported against the resolved (null) identifier rather than against the alias the caller supplied.

Emulator: answers the same code, ValidationException, but with the message "Alias <aliasName> does not have a KeyArn assigned to it." — i.e. fixed text "Alias " ... " does not have a KeyArn assigned to it." wrapping the alias name taken from the request (in the replay that value was the run-unique alias the check created; the name itself is a per-run value and is not part of any requirement). The replay reports: ImportKey under a key-less alias answered ('ValidationException', 'Alias alias/sim2real-... does not have a KeyArn assigned to it.').

Why: the error message is part of the contract. A client that branches on, logs, or asserts the refusal text for this class (and anything that compares refusals across the control plane and the data plane) sees a message AWS never emits. Because the wording differs, callers matching AWS's text treat a correctly refused import as an unrecognised failure, and the check cannot even reach its downstream assertions (that the alias is still key-less after the refusal, and that CloudTrail audits the refused ImportKey with errorCode ValidationException, readOnly false, eventCategory Management, responseElements null, requestParameters.keyMaterial.tr31KeyBlock.wrappingKeyIdentifier equal to the alias, and no wrapped key block in the record) — those remain unverified behind this divergence.

Fix: belongs in the ImportKey handler's wrapping-key resolution/validation step of the payment-cryptography control-plane service — the branch that detects an alias with no KeyArn must emit AWS's fixed ValidationException message rather than composing an alias-specific one. Note the related but distinct open issue 20261230T040621Z-payment-cryptography-data-plane-a-request-through-an.md, which covers the DATA plane refusing a keyless alias as not-found; it does not cover this control-plane message, and this defect must be fixed separately.

Traces: cloudtrail__payment-cryptography.import-key-naming-an-alias-without-a-key-rejected-and-audited-with-its-error-code

## Evidence
Expected (AWS, from the recording): HTTP 400, Error.Code = "ValidationException", Error.Message = "KeyIdentifier or KeyArn must not be null" (wholly fixed text, no interpolated values).
Actual (emulator): HTTP 400, Error.Code = "ValidationException", Error.Message = "Alias alias/sim2real-xsvc-wrap-d45a3bc26dde does not have a KeyArn assigned to it." — fixed text "Alias "/" does not have a KeyArn assigned to it." around the request's AliasName (a per-run value).
Replay assertion: assert got == ("ValidationException", "KeyIdentifier or KeyArn must not be null") -> AssertionError: ImportKey under a key-less alias answered ('ValidationException', 'Alias alias/sim2real-xsvc-wrap-d45a3bc26dde does not have a KeyArn assigned to it.')
Code matches; only the message diverges. Blocked downstream (unverified): alias still reads {AliasName} after the refusal, and the CloudTrail record for the refused request (errorCode ValidationException, readOnly false, eventCategory Management, responseElements null, wrappingKeyIdentifier = the alias, wrapped key block absent).

## Steps to Reproduce
1. CreateAlias with a fresh alias name and no TargetKeyArn; confirm GetAlias returns only {"AliasName": <alias>} (no KeyArn).
2. Call ImportKey with KeyMaterial={"Tr31KeyBlock": {"WrappingKeyIdentifier": <that alias>, "WrappedKeyBlock": "D0144D0AB00E0000" + "FEDCBA9876543210"*8}}.
3. Inspect the refusal: Error.Code is ValidationException (correct) but Error.Message is "Alias <alias> does not have a KeyArn assigned to it." instead of AWS's "KeyIdentifier or KeyArn must not be null".
