Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 97fcd7f2c4219ed598c56c90a6c4b950dfd0761f

# The serving Decrypt leg of a revision's customer managed key never asks whether the key admits a cryptographic operation, although the sealing leg beside it does

_Filed: 2026-12-08T00:33:09Z_
_Operation: CreateWebFunctionRevision | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `97fcd7f2c4219ed598c56c90a6c4b950dfd0761f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A revision created with `kmsKeyArn` has its code and environment variables sealed under a data key drawn from that KMS key, and the endpoint data plane opens that data key again on every request (`crate::state::revision_key::open_revision_material`, called from `endpoint_plane::serve_request`).

The module states that BOTH legs are cryptographic operations under the named key, and that a key "whose own key state admits no cryptographic operation at that moment — disabled, awaiting deletion, awaiting key material" is refused, "only for as long as the key stays in it" — i.e. the key state is re-judged per call, and `DisableKey` / `ScheduleKeyDeletion` are named as moving that judgement "with nothing else changed" so that "the two services cannot disagree about what a key admits".

Two of the three legs honour that: the create pre-flight (`refusal`) refuses an unusable key with the key-state sentence, and the sealing leg (`seal_revision_material`) returns `None` when `!key.is_usable()`. The third — the opening leg, which is the one that actually runs per request — resolves the key record and goes straight to the raw AEAD open; `is_usable()` is never consulted, and `kms_store::unseal` is pure cryptography that only tries the key's material versions. So once a revision has been created under an enabled key, disabling that key (or scheduling it for deletion) changes nothing about serving: the endpoint keeps answering 200 with the revision's code, and the handler additionally writes a SUCCESSFUL service-principal `Decrypt` record into the account's management-event log for a call the key service would have refused.

This is the exact failure the create's dry-run probe was added to predict ("The probe is what tells a client at CREATE time that a revision's code could not be served") — yet after the key leaves its usable state nothing ever surfaces on the request path, and `open_revision_material`'s own doc enumerates only two reasons it answers `false` (the key is gone, or the sealed copy no longer opens), with the key's state not among them.

## Evidence

The rule, in this module's own header:

- `services/service-com-amazonaws-lambdaweb-lambdaweb/src/state/revision_key.rs:14-16`: "the key is asked for a data key, the revision's material is sealed with it, and the data key is opened again whenever the revision's code has to run. Both legs are cryptographic operations under the named key"
- `services/service-com-amazonaws-lambdaweb-lambdaweb/src/state/revision_key.rs:35-39`: "* a key of the right kind whose own key state admits no cryptographic operation at that moment — disabled, awaiting deletion, awaiting key material — reported as the tree's one sentence for that class ([`::service_common::kms_key::key_state_sentence`]), which is refused only for as long as the key stays in it."
- `services/service-com-amazonaws-lambdaweb-lambdaweb/src/state/revision_key.rs:41-45`: "The facts are the KEY SERVICE's own, read off the key record its handlers wrote over the shared engine, so `CreateKey`, `DisableKey` and `ScheduleKeyDeletion` move this judgement with nothing else changed and the two services cannot disagree about what a key admits."

The sibling leg that applies it — `seal_revision_material`, called by `create_web_function_revision.rs:385-392` and `create_web_function.rs:560-567`:

- `revision_key.rs:455-460`:
```
        let kms_store::KeyRef::Found(key) = store.resolve(region, identifier) else {
            return None;
        };
        if !key.is_symmetric_encryption() || !key.is_usable() {
            return None;
        }
```

The leg that skips it — `open_revision_material`, the per-request leg:

- `revision_key.rs:538-551`:
```
pub fn open_revision_material(leg: &KeyLeg, sealed: &SealedRevisionKey, now: SystemTime) -> bool {
    let Some(keys) = &leg.keys else {
        return true;
    };
    let context = encryption_context(&sealed.revision_arn);
    let opened = {
        let store = keys.lock();
        let kms_store::KeyRef::Found(key) = store.resolve(&sealed.region, &sealed.key_arn) else {
            return false;
        };
        kms_store::parse_envelope(&sealed.sealed)
            .and_then(|envelope| kms_store::unseal(key, &envelope, Some(&context)))
            .is_some()
    };
```
  — no `is_usable()` anywhere, and its own doc at `revision_key.rs:528-531` lists only two `false` cases: "`false` when the key service holds the revision's key no more, or its material no longer opens the sealed copy under the revision's own encryption context".

What `is_usable()` means, in the key service this module reads: `services/service-com-amazonaws-kms-trentservice/src/state.rs:3326-3338`: "/// Whether this key can be used in a cryptographic operation right now." with body `self.enabled && matches!(self.reported_key_state(), KEY_STATE_ENABLED | KEY_STATE_UPDATING)`.

And the open itself carries no state check of its own: `services/service-com-amazonaws-kms-trentservice/src/state/cryptography.rs:129-152` — `unseal` only walks `key.open_candidates()` and verifies the AEAD tag ("`None` means no version verified the tag: the ciphertext was sealed by another key, under a different encryption context, or has been altered").

The consequence on the request path: `services/service-com-amazonaws-lambdaweb-lambdaweb/src/state/endpoint_plane.rs:541-562` serves `503 NO_CODE_TO_SERVE` only when `open_revision_material` answers `false`, so a disabled key leaves the endpoint answering the revision's own 200 — and `revision_key.rs:558-578` then records a `Decrypt` with `response_elements: None` and no refusal, i.e. a served call.

Test coverage: `services/service-com-amazonaws-lambdaweb-lambdaweb/tests/all/revision_customer_managed_key.rs` covers the create-time key path; no test drives a request to a published endpoint after the revision's key has been disabled or scheduled for deletion.

## Steps to Reproduce

1. kms CreateKey with the default symmetric encryption spec; note the key ARN.
2. lambda-web CreateWebFunction with `revisionConfig.kmsKeyArn` = that key ARN, a readable .zip deployment package, and an `endpointConfig` (HomeRegion, ApplicationManaged).
3. Wait for the revision and the endpoint to report `Active`, then issue a request to the endpoint's published `domainName`: it is answered 200 by the revision's own code (the opening leg succeeded).
4. kms DisableKey(KeyId = that key ARN) — or ScheduleKeyDeletion(KeyId = ..., PendingWindowInDays=7).
5. Issue the same request to the endpoint's `domainName` again. Observed: still 200 with the revision's code, and cloudtrail LookupEvents(EventName=Decrypt) gains another served service-principal `Decrypt` under `aws:lambda:WebFunctionRevisionArn`. Expected from this crate's own rule: the key admits no cryptographic operation while it is in that state, so the open establishes nothing and the address answers its `NO_CODE_TO_SERVE` 503, exactly as it does for a revision whose key the store no longer holds.
6. Contrast under the same disabled key: CreateWebFunctionRevision(functionName=..., kmsKeyArn = that key ARN, ...) is refused 400 ValidationException with the key-state sentence (`revision_key::refusal`), and `seal_revision_material` answers `None` for it (`revision_key.rs:458`) — the create-time legs and the serving leg disagree about what the key admits.
