Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: 473cf914a0be243423acdf93bf38b57b15974d6c

# The INVALID_DEPENDENCY_REQUEST relay Message bypasses the crate's one message fit, so it exceeds the modelled ErrorMessage @length 0..256

_Filed: 2026-12-08T08:16:54Z_
_Operation: StartSnapshot | Class: error-response_

> _Note: this issue was identified against the code base at commit `473cf914a0be243423acdf93bf38b57b15974d6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartSnapshot` resolves a request's `KmsKeyArn` through the in-process KMS and, when KMS refuses it, answers the modelled `ValidationException` (HTTP 400, reason `INVALID_DEPENDENCY_REQUEST`) with a `Message` assembled in `crate::state::kms_reference::classify`.

That sentence is built with a bare `format!` that concatenates (a) this service's fixed prefix, (b) KMS's exception package and error code, (c) KMS's OWN message verbatim — which echoes the key identifier the caller supplied — and (d) a fixed clause carrying a 36-character request id. It is the only refusal this crate words around a caller-supplied value that does NOT go through `crate::state::fitted_message`, the one helper this crate created precisely so that a refusal message satisfies the `@length` of the `Message` member carrying it.

The member being echoed is `KmsKeyArn`, whose modelled `@length` is 1..2048 — eight times the whole 256-character budget of `ErrorMessage`. The bound is already blown by an entirely ordinary 75-character key ARN: the assembled sentence is 322 characters (arithmetic in the evidence), and it grows linearly with the ARN, up to ~2.3 KB for a `KmsKeyArn` at its modelled maximum.

This is the exact defect class a FIXED issue in this crate already established (`An INVALID_BLOCK_TOKEN refusal echoes the whole blockToken, so the Message can exceed the modelled ErrorMessage @length 0..256`), whose fix was `fitted_message`; this one path was never routed through it. Note also that `KmsKeyArn` is `@sensitive` in the model, so the unfitted relay is the one place a sensitive input value is reproduced whole into an error body.

No test exercises the relay at all: the suite mounts no KMS, so `resolve_key` always takes the `TRANSPORT_REFUSALS`/`Usable` branch and the `Refused` message is never asserted.

## Evidence

The modelled bound the Message must satisfy — `smithy_query(query="shape", shape="com.amazonaws.ebs#ErrorMessage,com.amazonaws.ebs#ValidationException")`:
```
"com.amazonaws.ebs#ErrorMessage": {"type": "string", "length": {"min": 0, "max": 256}}
"com.amazonaws.ebs#ValidationException": {... "members": {"Message": {"target": "ErrorMessage", "length": {"min": 0, "max": 256}}, ...}}
```
and the member whose value is relayed into it — `smithy_query(query="shape", shape="com.amazonaws.ebs#KmsKeyArn")`:
```
{"type": "string", "length": {"min": 1, "max": 2048}, "pattern": "^arn:aws[a-z\\-]*:kms:.*:[0-9]{12}:key/", "sensitive": true}
```

The rule this crate states for itself — services/service-com-amazonaws-ebs-ebs/src/state.rs:881-886:
```
/// The `@length` maximum of `ErrorMessage`, the shape EVERY modelled error's `Message`
/// member targets ... reports `@length` 0..256; `ValidationException$Message`,
/// `ResourceNotFoundException$Message` and each sibling target that shape). A Smithy
/// `@length` on a string counts CHARACTERS, so that is the unit a message is measured in.
pub const ERROR_MESSAGE_MAX_LENGTH: usize = 256;
```
and state.rs:911-916, stating that EVERY such refusal is fitted here:
```
/// Needed because an echoed member's own bound does not bound the sentence that carries
/// it: a member whose maximum is as large as the message member's (`BlockToken` is
/// `@length` 0..256, exactly the maximum of the `Message` echoing it) leaves no room for
/// the fixed text, and a header member whose constraints an operation takes off the
/// request boundary has no enforced bound at all by the time a refusal names its value. So
/// the fit happens here, once, for every refusal this service words around a request value.
```
and state.rs:1399-1401, applying exactly this reasoning to a 256-bounded member:
```
/// The token is echoed through [`fitted_message`]: `PageToken` is `@length` 0..256, which is
/// the whole budget the `Message` member carrying this sentence has, so a token at its own
/// maximum is elided to leave room for the sentence.
```

The side that breaks it — services/service-com-amazonaws-ebs-ebs/src/state/kms_reference.rs:148-156 (no `fitted_message`, no `MessagePart::Echoed`, no bound at all):
```
    let clause = format!(
        "(Service: {KMS_SERVICE_NAME}; Status Code: {status}; Error Code: {code}; \
         Request ID: {request_id}; Proxy: {ABSENT_FIELD})"
    );
    let relayed = match refused.message() {
        Some(message) => format!("{KMS_EXCEPTION_PACKAGE}.{code}: {message} {clause}"),
        None => format!("{KMS_EXCEPTION_PACKAGE}.{code}: {clause}"),
    };
    KeyReference::Refused(format!("{DEPENDENCY_RELAY_PREFIX} {relayed}"))
```
and the handler putting that string straight into the modelled `Message` — services/service-com-amazonaws-ebs-ebs/src/ops/start_snapshot.rs:298-304:
```
        if let Some(kms_key_arn) = input.kms_key_arn.as_deref() {
            if let KeyReference::Refused(message) =
                kms_reference::resolve_key(ctx, &region, kms_key_arn).await
            {
                return Err(validation("INVALID_DEPENDENCY_REQUEST", message));
            }
        }
```
(`validation` builds `ValidationException { message: Some(message), reason: ... }`, start_snapshot.rs:516-522.)

That the relayed KMS message echoes the caller's identifier — the in-process dependency this relay calls, services/service-com-amazonaws-kms-trentservice/src/state.rs:1141-1145:
```
            let resource = format!("key/{key_id}");
            format!(
                "Key '{}' does not exist",
                arn_of(region, scope, requested, &resource)
            )
```
reached from services/service-com-amazonaws-kms-trentservice/src/ops/describe_key.rs:236-237:
```
            DescribeKeyErrorModeled::NotFoundException(NotFoundException {
                message: Some(crate::state::key_not_found_message(&region, &input.key_id)),
```

Arithmetic for a 75-character ARN (`arn:aws:kms:us-east-1:123456789012:key/12345678-1234-1234-1234-123456789012`):
`"Invalid parameters for a dependent service: "` 44 + `"com.amazonaws.services.kms.model."` 33 + `"NotFoundException"` 17 + `": "` 2 + `"Key '"` 5 + ARN 75 + `"' does not exist"` 16 + space 1 + `"(Service: AWSKMS; Status Code: 400; Error Code: NotFoundException; Request ID: "` 79 + uuid 36 + `"; Proxy: null)"` 14 = **322 characters** > 256.

Test coverage: none. A grep of services/service-com-amazonaws-ebs-ebs/tests for `kms|dependent service|INVALID_DEPENDENCY_REQUEST` returns only rows that SUPPLY a `KmsKeyArn` and assert the created snapshot's `SseType`/`KmsKeyArn` (e.g. tests/all/snapshot_block_loop.rs:1806-1816, tests/all/tag_count_per_snapshot.rs:39-43); no row mounts KMS or asserts a refused reference, so nothing pins this message or states a reason for leaving it unfitted.

## Steps to Reproduce

1. Mount the EBS service and the KMS service (`service-com-amazonaws-kms-trentservice`) on one engine, as the router does, so `kms_reference::resolve_key` reaches a real KMS instead of the `UnknownService` transport branch.
2. POST /snapshots with body {"VolumeSize": 1, "KmsKeyArn": "arn:aws:kms:us-east-1:123456789012:key/12345678-1234-1234-1234-123456789012"} — an ARN of the modelled form naming a key KMS does not hold.
3. Observe the 400 ValidationException. Its Reason is INVALID_DEPENDENCY_REQUEST and its Message is `Invalid parameters for a dependent service: com.amazonaws.services.kms.model.NotFoundException: Key '<the ARN>' does not exist (Service: AWSKMS; Status Code: 400; Error Code: NotFoundException; Request ID: <uuid>; Proxy: null)`.
4. Count the Message characters: 322 for that ARN, against the modelled `ErrorMessage` @length 0..256 that `ValidationException$Message` targets.
5. Repeat with a longer but still legal `KmsKeyArn` (the modelled @length allows up to 2048 characters, e.g. the same ARN followed by extra path characters): the Message grows one-for-one with the ARN, to roughly 2.3 KB, because nothing on this path consults `ERROR_MESSAGE_MAX_LENGTH`.
6. Compare with any other StartSnapshot refusal that echoes a request value — e.g. POST /snapshots with a 64-character `ParentSnapshotId` that resolves to nothing — which goes through `crate::state::fitted_message` (state.rs:921) and is held inside 256 characters.
