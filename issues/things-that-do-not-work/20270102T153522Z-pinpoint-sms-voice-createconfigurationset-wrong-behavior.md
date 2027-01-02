Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 8b11cb0204bdb970422619f48d59211d128d1438

# CreateConfigurationSet's reason for storing the name verbatim names a carrier one of the crate's own resolvers does not use

_Filed: 2027-01-02T15:35:22Z_
_Operation: CreateConfigurationSet | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8b11cb0204bdb970422619f48d59211d128d1438`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateConfigurationSet` stores the admitted `ConfigurationSetName` exactly as sent, and its handler states why: "every other operation resolves the set by the raw `{ConfigurationSetName}` path label". That justification is false for one of this crate's own resolvers and for its listing:

* `SendVoiceMessage` resolves the very same set through the very same shared resolver (`types::resource_resolution::configuration_set`), but the name it resolves is a BODY member (`SendVoiceMessageRequest$ConfigurationSetName`, target `WordCharactersWithDelimiters`, no `@httpLabel`) — not a path label. The crate's own suite `configuration_set_lookup_is_shared_with_the_send.rs` exists to pin that the send asks exactly that one question.
* `ListConfigurationSets` does not resolve a path label either: it REPORTS the stored key in the response body, so a stored key that differed from what the caller sent would be reported differently as well.

The shared module that owns this rule words it correctly and carrier-independently (`member_form.rs`: "because every operation that resolves a resource by name resolves it by the raw VALUE the caller sent"); the handler's copy narrows the same rule to one carrier, and the narrowed form is not true of every resolver. Nothing on the wire is wrong — the name is stored verbatim, which is right for both carriers — but the stated reason is, and a reader cannot tell from it whether a body-carried name is held to the same rule or is a case the handler never considered. That matters exactly for the maintenance this comment exists for: someone reasoning only from it would conclude that normalising a name is safe for any path the request does not carry as a label.

## Evidence

The handler's claim — services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/create_configuration_set.rs:170-172:

        // An admitted name is stored EXACTLY as sent, because every other operation
        // resolves the set by the raw `{ConfigurationSetName}` path label, so a stored key
        // that differed from what the caller sent would not resolve there.

The resolver that carries no path label — src/ops/send_voice_message.rs:336-348:

            // WHICH set a name names in a region is `types::resource_resolution`'s one
            // question, so this send asks it there rather than reaching into the partition
            // itself: a send and the operations that address a set by name then cannot
            // disagree about what a name resolves to.
            ...
            let destinations: Vec<crate::state::EventDestinationRecord> = input
                .configuration_set_name
                .as_deref()
                .and_then(|name| {
                    super::types::resource_resolution::configuration_set(&store, &region, name)
                        .ok()
                })

What the model says that name is — `smithy_query(query="operation",operation="SendVoiceMessage")`:

    "input": {"CallerId": "String", "ConfigurationSetName": "WordCharactersWithDelimiters", "Content": "VoiceMessageContent", "DestinationPhoneNumber": "NonEmptyString", "OriginationPhoneNumber": "NonEmptyString"}

— no `httpLabel` on any member (the operation binds `POST /v1/sms-voice/voice/message`, a path carrying no label at all), against the label-bearing operations, e.g. `smithy_query(query="operation",operation="DeleteConfigurationSet")`: `"ConfigurationSetName": {"target": "__string", "httpLabel": true, "required": true}`.

The crate's own statement that the send is one of the resolvers — tests/all/configuration_set_lookup_is_shared_with_the_send.rs:3-12:

    //! The ONE question "which configuration set does this name name in this region?", asked by
    //! the operations that ADDRESS a set by name and by the send that reports on one.
    //! RULE: ... so every operation that needs the set a name names resolves it the same way ...
    //! The two paths differ only in what they do with that answer: an addressing operation refuses a
    //! name that resolves to nothing (HTTP 404), while a send that named such a name simply has
    //! no subscription to report on and is served.

The same rule, worded carrier-independently where it is owned — src/ops/types/member_form.rs:18-20:

    //! * a value a predicate admits is stored EXACTLY as sent — trimming is only how blankness
    //!   is detected, never what is recorded, because every operation that resolves a resource
    //!   by name resolves it by the raw value the caller sent.

And the listing, which reports the stored key rather than resolving a label — src/ops/list_configuration_sets.rs:277:

        let mut remaining = store.region(&region).configuration_sets.keys().filter(|name| {

Test coverage: `tests/all/configuration_set_names.rs` pins which names the create admits and that an admitted name reads back through the listing; `configuration_set_lookup_is_shared_with_the_send.rs` pins the send's resolution of a body-carried name. No assertion reads the handler comment, which is why the inaccuracy is invisible at test time.

## Steps to Reproduce

1. Open services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/create_configuration_set.rs:170-172 and read the stated reason: "every other operation resolves the set by the raw `{ConfigurationSetName}` path label".
2. Grep the crate for the shared resolver: `rg 'resource_resolution::configuration_set' services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src` — one of the answers is src/ops/send_voice_message.rs:346.
3. Ask the model what name that caller resolves: smithy_query(query="operation", operation="SendVoiceMessage") -> `ConfigurationSetName` targets `WordCharactersWithDelimiters` with no `httpLabel`, on `POST /v1/sms-voice/voice/message`, a URI with no label — so the send resolves a BODY member, not a path label.
4. Read tests/all/configuration_set_lookup_is_shared_with_the_send.rs:3-12, which states the send asks the same one resolution question as the addressing operations, confirming it is one of the "other operations" the comment generalises over.
5. Compare with src/ops/types/member_form.rs:18-20, which states the same rule correctly as "the raw value the caller sent" rather than as a path label, and with src/ops/list_configuration_sets.rs:277, which reports the stored key in a response body rather than resolving any label.
6. Run `cargo test -p service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice`: every suite still passes — only the handler's stated reason is wrong, not the behaviour it justifies.
