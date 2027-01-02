Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ec2instanceconnect#AWSEC2InstanceConnectService
Issue-Commit: d7d94ebe1e41d6223638f61e8ae6a64c6bb89249

# An AuthException raised by the authentication layer carries its reason on `message`, not on the modelled `Message` member the crate's own rule requires

_Filed: 2027-01-02T15:11:28Z_
_Operation: SendSSHPublicKey | Class: error-response_

> _Note: this issue was identified against the code base at commit `d7d94ebe1e41d6223638f61e8ae6a64c6bb89249`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states — and tests — one rule for how a refusal carries its reason: it must appear on the member the refusing shape declares, "whichever layer took the refusal". It implements that rule for `InvalidArgsException` by re-serialising a pre-handler refusal through the model's own schema (`service/modelled_refusal.rs` + `service/boundary_refusal.rs`), so a constraint refusal answers `{"__type":"...","Message":"..."}`.

The OTHER refusal class this service words itself — `Refusal::Unauthenticated`, which `service.rs` answers as the modelled `AuthException` — is NOT reshaped. It goes out through the framework's own refusal envelope, which writes the prose under the lowercase key `message`. `AuthException` declares exactly one member and it is spelled `Message`, so by this crate's own reasoning ("a body that spells it otherwise carries no reason to the caller at all") an SDK that maps the 403 onto `AuthException` finds no `Message` and surfaces an empty reason.

The result is an internal contradiction on one shape: the SAME `AuthException`, carrying the SAME sentence (`INVALID_CREDENTIAL_MESSAGE`, shared by both paths and asserted equal by `the_authentication_refusal_carries_the_modelled_sentence`), is serialised with the reason on `Message` when a handler raises it (the invalid-credential gate, via `push_refusal::refused` → the modelled schema) and on `message` when request authentication raises it. The crate's stated goal for this seam is that "WHICH layer caught the failure cannot change the code a client branches on"; the code was made consistent, the reason member was not — and the comment in `authentication_refusal.rs` admits exactly this gap. This is the same defect that was already filed and fixed once for `InvalidArgsException` (issue 20261127T205235Z, "constraint violation carries no Message member"), still present on the authentication path.

The same seam serves both operations (the `override_refusal` hook is the service's, not one operation's), so `SendSerialConsoleSSHPublicKey` answers an unauthenticated caller the same way; both symptoms are one defect in `EmulatedService::override_refusal`.

This is distinct from the already-FIXED SendSSHPublicKey/error-response issue 20261108 (which was about choosing `AuthException` over `AccessDeniedException` for an expired session): the code chosen here is already right — only the body member is wrong.

## Evidence

The model — `smithy_query(query="shape",shape="AuthException")`: `"members": {"Message": {"target": "String"}}` (the only member, capital M; `InvalidArgsException` is identical).

The rule this crate states, services/service-com-amazonaws-ec2instanceconnect-awsec2instanceconnectservice/src/service/modelled_refusal.rs:6-14:
"Both are found while the request is read and walked, so the framework answers them in its own refusal body, whose prose member is spelled `message`. EC2 Instance Connect states such a request as its modelled `InvalidArgsException` ... and the only member that shape declares is spelled `Message` ... An SDK reads the reason off the member the model declares, so a body that spells it otherwise carries no reason to the caller at all".

The path that SKIPS that reshaping, src/service.rs:159:
`Refusal::Unauthenticated => Some(authentication_refusal::refused_authentication()),`
and src/service/authentication_refusal.rs:40-43, which admits the gap:
"The framework writes the code and the sentence into its own refusal envelope and keeps the status the protocol gives the refusal (403); the shape itself cannot be serialized from here, because the hook chooses a code and a sentence rather than a body (the sibling `modelled_refusal` module reshapes the refusals it can)."

What that envelope actually writes, vendor/smithy-server-runtime/src/pre_dispatch.rs:464:
`let body = format!(r#"{{"__type":"{type_name}","message":"{message}"}}"#);`
reached for this refusal at vendor/smithy-server-runtime/src/multi_service_router.rs:263-267 (`ProtocolError::Unauthenticated { code, message }` → `override_refusal` → `refusal_response`), i.e. the service can choose only `Refused { code, message }` (vendor/smithy-server-runtime/src/pre_dispatch.rs:183-188).

The other side of the inconsistency — a handler-raised `AuthException` is serialised through the model schema (src/state/push_refusal.rs:128-137 `Refusal::InvalidCredential(message) => Scaffolded::Modeled(E::auth_exception(AuthException { message: Some(message) }))`, rendered by `OperationError::as_serializable`/`variant_schema`, src/scaffolded.rs:366-382), so it carries `Message`.

Test coverage: the rule is pinned for the sibling shape only — tests/all/error_status_and_input_constraints.rs:443-450 ("a refusal carries its reason on the member the refusing shape declares ... whichever layer took the refusal, the boundary validator or a handler") and :565-574, which asserts `names == vec!["Message", "__type"]`. The authentication table does NOT pin the member: src/service/authentication_refusal.rs:142-148 reads it through `body.get("message").or_else(|| body.get("Message"))`, so `an_unauthenticated_caller_is_refused_with_the_modelled_auth_exception` (:276-308) passes with either spelling and the divergence is unpinned.

## Steps to Reproduce

1. Boot an emulator with request authentication ON (the router default; the crate's own suites call `router.set_request_authentication(false)`), with EC2 Instance Connect mounted.
2. Send `POST /` with `X-Amz-Target: AWSEC2InstanceConnectService.SendSSHPublicKey`, a valid body (`InstanceId`, `InstanceOSUser`, `SSHPublicKey` of 80+ chars), signed with an access key id this emulator published no secret for (e.g. `AKIDEXAMPLE`) — the `Presented::UnknownKeyId` row of src/service/authentication_refusal.rs:280-285.
3. Observe the 403 body: `{"__type":"AuthException","message":"Either your AWS credentials are not valid or you do not have access to the EC2 instance."}` — the reason is on lowercase `message`; the modelled member `Message` is absent, so an SDK decoding `AuthException` surfaces no message.
4. Now reach the same shape from a handler instead: with request authentication off, sign the same request with a session credential STS holds as expired (tests/all/credential_validity_auth_exception.rs), so `state::authorization::authenticate` returns `Refusal::InvalidCredential` and `push_refusal::refused` answers the modelled shape.
5. Compare the two bodies: the handler-raised one carries the identical sentence under `Message`, the authentication-layer one under `message` — one shape, one sentence, two member spellings depending on which layer refused.
6. Contrast with the constraint path, which this crate already made consistent: send `SSHPublicKey: "ssh-ed25519 AAAA"` and observe `{"Message": ..., "__type": ...}` only (tests/all/error_status_and_input_constraints.rs:570-574).
