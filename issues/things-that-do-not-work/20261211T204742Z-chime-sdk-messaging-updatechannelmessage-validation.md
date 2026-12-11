Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 86bcdd86ac3b52e85264c2885c7ab4c044ffd2d8

# A CONTROL message is accepted, stored and read back carrying Metadata, although the model says CONTROL messages do not contain metadata — the other half of the very sentence this crate enforces

_Filed: 2026-12-11T20:47:42Z_
_Operation: UpdateChannelMessage | Class: validation_

> _Note: this issue was identified against the code base at commit `86bcdd86ac3b52e85264c2885c7ab4c044ffd2d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model states one sentence about a CONTROL message's payload: it is "limited to 30 bytes and do not contain metadata". The crate treats the FIRST clause of that sentence as a hard rule — `crate::state::MAX_CONTROL_MESSAGE_CONTENT_BYTES = 30` with a per-type refusal helper (`content_size_refusal`) that both message writers call — and ignores the SECOND clause entirely.

`UpdateChannelMessage` runs `content_size_refusal(&message.r#type, &input.content)` (so a CONTROL body of 31 bytes is refused 400) and then, eight lines later, writes the request's `Metadata` onto the very same CONTROL message with no check at all. `SendChannelMessage` does the same: it calls `content_size_refusal` on the way in and then moves `input.metadata` straight onto the stored `ChannelMessageRecord`. `ChannelMessageRecord::to_channel_message` / `to_summary` then report that `Metadata` to every later `GetChannelMessage` and `ListChannelMessages`, so the emulator both accepts and republishes a member the model says this message type does not carry.

The two halves of the rule are therefore enforced inconsistently inside one handler: the body ceiling the sentence states is refused before the write, the metadata prohibition in the same sentence is not weighed anywhere in the crate (`grep -n 'metadata' src/ops/send_channel_message.rs src/ops/update_channel_message.rs` shows the member only being byte-counted and stored).

## Evidence

Smithy, `smithy_query(query="doc", shape="SendChannelMessageRequest", member="Type")` — the sentence verbatim:
> "`STANDARD` messages can be up to 4KB in size and contain metadata. … `CONTROL` messages are limited to 30 bytes and do not contain metadata."
(the same sentence is in the operation doc, reproduced in the handler header at `src/ops/send_channel_message.rs:70-72`: "CONTROL messages are limited to 30 bytes and do not contain metadata.")

The crate enforcing the FIRST clause — `src/state.rs:276-286`:
```
/// How many UTF-8 BYTES of `Content` a message of `ChannelMessageType` `CONTROL` carries.
...
pub const MAX_CONTROL_MESSAGE_CONTENT_BYTES: usize = 30;
```
and `src/state.rs:373-385` (`content_size_refusal`, "One function so every operation that stores a message's content — the send and the edit — holds it to the same ceiling.").

The handler applying that clause and then storing Metadata anyway — `src/ops/update_channel_message.rs:258-275`:
```
258        // The edited content is stored, so it is held to the same per-TYPE `Content`
259        // ceiling as the content a send stores — counted in UTF-8 bytes, against the type
260        // the message was sent as, which is the type it keeps.
261        if let Some(refusal) = crate::state::content_size_refusal(&message.r#type, &input.content) {
...
271        message.content = input.content;
272        message.metadata = input.metadata;
273        message.content_type = input.content_type;
```
The send path, identical — `src/ops/send_channel_message.rs:235-237` (`content_size_refusal`) and `src/ops/send_channel_message.rs:344-349`:
```
344        let message = crate::state::ChannelMessageRecord {
345            message_id: minted_id,
346            content: input.content,
347            content_type: input.content_type,
348            metadata: input.metadata,
349            r#type: input.r#type,
```
The read-back that republishes it — `src/state.rs:1736-1741`:
```
1736        ChannelMessage {
...
1740            metadata: self.metadata.clone(),
1741            r#type: Some(self.r#type.clone()),
```

Test coverage: the current behaviour is pinned only incidentally, by one row of an optional-member table that states no reason for it — `tests/all/channel_messaging.rs:592-600`:
```
592        MessageCase {
593            label: "control + persistent, with metadata",
594            content: "ping".to_string(),
595            kind: "CONTROL",
596            persistence: "PERSISTENT",
597            metadata: Some("{\"kind\":\"ping\"}"),
```
under a header whose stated rule is only that the tables span "optional members present and absent" (`tests/all/channel_messaging.rs:13-17`). The CONTROL cases that DO state a reason are the byte-ceiling ones (`tests/all/channel_messaging.rs:2107-2140`, `2230-2300` for the edit), i.e. only the first clause of the sentence is under test; nothing asserts that metadata on a CONTROL message must be accepted.

## Steps to Reproduce

1. Create an app instance and an AppInstanceUser alice (Chime SDK Identity), then CreateChannel as alice.
2. POST /channels/{ChannelArn}/messages as alice with {"Content":"ping","Type":"CONTROL","Persistence":"PERSISTENT","ClientRequestToken":"t1","Metadata":"{\"kind\":\"ping\"}"} — observe HTTP 201.
3. GET /channels/{ChannelArn}/messages/{MessageId} — the ChannelMessage comes back with Type CONTROL and Metadata "{\"kind\":\"ping\"}", a member the model says a CONTROL message does not contain.
4. PUT /channels/{ChannelArn}/messages/{MessageId} as alice with {"Content":"pong","Metadata":"{\"kind\":\"pong\"}"} — HTTP 200, and the next GET reports the new Metadata on the same CONTROL message.
5. Contrast with the clause the crate does enforce from the same sentence: the same PUT with a 31-byte Content is refused 400 BadRequestException "Control Messages size limit exceeded." (tests/all/channel_messaging.rs:2258-2266).
6. Regression check: a STANDARD message's Metadata must keep round-tripping unchanged (tests/all/channel_messaging.rs:619-627).
