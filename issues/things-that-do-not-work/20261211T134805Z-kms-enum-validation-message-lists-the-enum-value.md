Issue-Source: trace-sweep-divergence
Issue-Trace: kms-sign-message-type-enum
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kms-sign-message-type-enum
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|Sign|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: 2ce6e170f80f7b960b02be6cbe66ad6ddaad0991

# KMS enum validation message lists the enum value set out of model declaration order

> _Note: this issue was identified against the code base at commit `2ce6e170f80f7b960b02be6cbe66ad6ddaad0991`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Sign

## Description
One net-new root cause in the BODY of KMS's `ValidationException` for an unmodelled enum value. The status (400) and the error code are already correct; only `$.message` diverges, and it diverges only in the ORDER in which the accepted values are listed inside the `Member must satisfy enum value set: [...]` clause.

The message is a requirement, and its template is: `<n> validation error<s> detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<v1>, <v2>, ...]`. Fixed text is everything outside the angle brackets, including the `, ` separator and the square brackets. The variable parts are the violation count, the offending value taken verbatim from the request, the lowerCamel member name of the input member, and the accepted-value list — which AWS emits in the enum shape's MODEL DECLARATION order, not sorted and not in whatever order a hash/set iteration yields.

Cause 1 of 1: Sign's `messageType` enum refusal lists the value set in the wrong order. AWS: Smithy (services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json) — `Sign.MessageType` targets `com.amazonaws.kms#MessageType`, an enum whose values are declared `RAW`, `DIGEST`, `EXTERNAL_MU` in that order; the recorded 400 response renders the clause as `Member must satisfy enum value set: [RAW, DIGEST, EXTERNAL_MU]`, i.e. declaration order. Emulator: answers the same 400 with the same leading text but the list as `[DIGEST, RAW, EXTERNAL_MU]` — `RAW` and `DIGEST` are transposed, consistent with the accepted values being held in an unordered or re-sorted collection rather than in model order. Why: the accepted-value list is what tells a client (or a human reading a log) which values are legal and, by its order, which is the canonical/default one; a client that asserts on, snapshots or diffs the refusal text gets a body that matches no AWS response, and any code that takes the first listed value as the default would pick `DIGEST` where AWS presents `RAW`. Fix: the shared enum-constraint renderer in KMS's input validation — it must emit the enum's accepted values in the order the Smithy enum declares them, for every enum member of every operation, instead of iterating a set.

Traces: kms-sign-message-type-enum#task#2 (cluster also covers #task#3 — the same transposition through a second Sign request).

Related but NOT covering: the open issue "KMS validation messages mis-render the offending value and mis-order multi-member violations (7 causes)" (20261209T161030Z-kms-validation-messages-mis-render-the-offending-value.md) covers long-string elision, blob value rendering and ordering of violations ACROSS DIFFERENT MEMBERS; it says nothing about the order of values WITHIN one enum's value-set clause. Note that the replay also reports the identical transposition on `Verify.messageType` (kms-verify-signature-length-bound#task#4), and that step is already owned by that issue's replay key, so it is not re-filed here — but fixing it requires this same renderer change, so that step should be re-replayed together with the ones listed here.

## Evidence
Replay of the simparity-wire-aws-v1 corpus, cluster service=kms|Sign|status=400->400|keys=$.message, verdict=mismatch, expected_status 400, actual_status 400, affected steps kms-sign-message-type-enum#task#2 and kms-sign-message-type-enum#task#3.

Request: kms:Sign with MessageType="HASHED" (not a member of the MessageType enum).
  expected $.message: "1 validation error detected: Value 'HASHED' at 'messageType' failed to satisfy constraint: Member must satisfy enum value set: [RAW, DIGEST, EXTERNAL_MU]"
  actual   $.message: "1 validation error detected: Value 'HASHED' at 'messageType' failed to satisfy constraint: Member must satisfy enum value set: [DIGEST, RAW, EXTERNAL_MU]"

Fixed text of this error class: "1 validation error detected: Value '" … "' at '" … "' failed to satisfy constraint: Member must satisfy enum value set: [" … "]". Variable parts: the offending value ('HASHED' here, taken from the request's MessageType), the member name ('messageType', the lowerCamel input member), and the bracketed accepted-value list (taken from the model, in declaration order). 'HASHED' is this recording's input value, not part of the template.

Model facts used (smithy_query): com.amazonaws.kms#MessageType is an enum with values ["RAW", "DIGEST", "EXTERNAL_MU"]; Sign input member MessageType targets it (optional), alongside required KeyId/Message/SigningAlgorithm. The same enum is reached from Verify.MessageType.

## Steps to Reproduce
With client-side parameter validation disabled so the unmodelled value reaches the wire:
1. Create any asymmetric signing key: kms:CreateKey(KeyUsage="SIGN_VERIFY", KeySpec="RSA_2048").
2. Call kms:Sign(KeyId=<that key>, Message=<any 1..4096-byte blob>, SigningAlgorithm="RSASSA_PKCS1_V1_5_SHA_256", MessageType="HASHED").
3. Read Error.Message from the 400 ValidationException: the enum value set is printed as [DIGEST, RAW, EXTERNAL_MU]; AWS prints [RAW, DIGEST, EXTERNAL_MU] (the model's declaration order). Everything else in the message already matches.
Fixture to re-replay: kms-sign-message-type-enum#task#2 (and #task#3). The same renderer also affects kms-verify-signature-length-bound#task#4 (Verify.messageType), which is owned by the existing validation-message issue — re-replay it too when confirming the fix.
