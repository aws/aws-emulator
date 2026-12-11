Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Commit: b02831a176913c20df6c1841d7ef0d4ce0fde635

# The external-id refusal answers ChannelInsufficientPermission with an emulator-authored sentence, breaking the rule the handler's own doc states for every refusal of a modelled shape

_Filed: 2026-12-08T21:59:18Z_
_Operation: PutAuditEvents | Class: error-response_

> _Note: this issue was identified against the code base at commit `b02831a176913c20df6c1841d7ef0d4ce0fde635`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler answers two different faults with the modelled `ChannelInsufficientPermission` shape:

1. a channel whose registered owner is not the caller's account, and
2. a request whose `externalId` does not satisfy the channel's resource policy.

Fault (1) carries the sentence the model documents for the shape, verbatim, through the named constant `CHANNEL_NOT_OWNED_MESSAGE`. Fault (2) carries a sentence written in the handler body ("The externalId does not match the external ID in the channel's resource policy.") that appears nowhere in this service's model.

That breaks the rule this very handler's module doc states for its refusals — "Each refusal states the message the service words for its class: the sentence the model documents for the error shape" — which the handler honours for `InvalidChannelARN` (stated verbatim), for `ChannelNotFound` (the documented sentence plus the one slot its wording has for the reference), for `ChannelUnsupportedSchema` (verbatim), and for the ownership spelling of `ChannelInsufficientPermission` (verbatim) — every refusal of this operation except this one.

It also breaks the non-disclosure property the crate states for this shape one function above: `channel_not_owned()`'s doc says "The sentence has no slot for a caller value, so it discloses nothing about what the registry holds", while the hand-written sentence tells the caller that the channel's registration carries a resource policy that includes an external ID — a fact of the registry, stated under the same shape that is documented to disclose nothing.

No test pins the hand-written sentence: the rows that exercise it assert only the status and the error code, so the prose is unconstrained in either direction.

## Evidence

The model's sentence for the shape — `smithy_query(query="shape", shape="ChannelInsufficientPermission")`:
```
"ChannelInsufficientPermission": { ... "httpError": 400, "doc": "<p>The caller's account ID must be the same as the channel owner's account ID.</p>"}
```

The rule the handler states for its own refusals — services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/ops/put_audit_events.rs:28-31:
```
//! Each refusal states the message the service words for its class: the sentence the
//! model documents for the error shape, which carries no caller value where that wording
//! leaves no slot for one (`InvalidChannelARN`) and names the channel the request asked
//! about where it does (`ChannelNotFound`).
```

The side that honours it — put_audit_events.rs:176-180:
```
/// The message of `ChannelInsufficientPermission` for a channel the caller's account
/// does not own, as the model documents the shape: "The caller's account ID must be the
/// same as the channel owner's account ID."
const CHANNEL_NOT_OWNED_MESSAGE: &str =
    "The caller's account ID must be the same as the channel owner's account ID.";
```
and the non-disclosure property stated for that same shape, put_audit_events.rs:249-250:
```
/// account whose attached resource policy allowed the call across that boundary, which is the only
/// grant that can (see [`crate::service::authorization`]). ... The sentence has no slot for a caller value, so it
/// discloses nothing about what the registry holds.
```

The side that breaks it — the same shape, a sentence the model does not document, put_audit_events.rs:714-732:
```
        if !channel.accepts_external_id(input.external_id.as_deref()) {
            record_access(...);
            return Err(
                PutAuditEventsErrorModeled::ChannelInsufficientPermission(
                    ChannelInsufficientPermission {
                        message: Some(
                            "The externalId does not match the external ID in the channel's \
                             resource policy."
                                .to_string(),
                        ),
                    },
                )
                .into(),
            );
        }
```

Test coverage, both sides:
* The ownership spelling IS pinned to the model's sentence — tests/all/channel_arn_refusals.rs:977-979 `/// The sentence the model documents for \`ChannelInsufficientPermission\`, verbatim.` and the assertion at channel_arn_refusals.rs:1181-1186 (`expected the sentence the model documents ({CHANNEL_NOT_OWNED:?})`).
* The external-id spelling is NOT pinned — tests/all/put_audit_events.rs:1053-1065 declares the rows `"external id required but absent"` and `"external id required but different"` as `(..., 400, "ChannelInsufficientPermission")` and the loop at put_audit_events.rs:1094-1104 asserts only `reply.status` and `reply.error_code()`; a grep of tests/ for `externalId does not match` returns no match.

## Steps to Reproduce

1. Register a channel of the emulator's own account whose resource policy requires an external id, as tests/all/put_audit_events.rs:1021-1026 does: `Channel::from_arn(&channel_arn("<uuid>"), "Custom").requiring_external_id("secret-123")`.
2. Call `POST /PutAuditEvents?channelArn=<that ARN>` with one valid audit event and NO `externalId` (or with `externalId=wrong-value`). Observe 400 `ChannelInsufficientPermission` whose `message` is "The externalId does not match the external ID in the channel's resource policy." — a sentence this service's model documents nowhere, and one that reports that the channel's registration carries an external-id policy.
3. Call the same operation naming a channel ARN of another account whose resource policy grants the ingest (tests/all/channel_arn_refusals.rs:1042-1052). Observe the same shape, 400 `ChannelInsufficientPermission`, carrying the model's documented sentence verbatim: "The caller's account ID must be the same as the channel owner's account ID."
4. Compare with put_audit_events.rs:28-31, which states that each refusal carries "the sentence the model documents for the error shape": one of the two refusals of this shape does, the other does not.
