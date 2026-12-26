Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: b9c7df926a755f1645c3988b7a7f5d801690395c

# A repeated RedactChannelMessage moves the message's LastUpdatedTimestamp, although the handler states it leaves the message exactly as it is

_Filed: 2026-12-26T14:24:34Z_
_Operation: RedactChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b9c7df926a755f1645c3988b7a7f5d801690395c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`RedactChannelMessage` applies `ChannelMessageRecord::redact` unconditionally, including to a message that is ALREADY redacted. The handler's own comment above that call states the rule it is relying on — a second redaction "leaves it exactly as it is" — but `redact` writes `self.last_updated_millis = now` on every call, and that field is what both message readers project as the modelled `LastUpdatedTimestamp`.

So a second (or third) redaction of the same message is not the no-op the handler claims: it answers 200 and silently advances the message's `LastUpdatedTimestamp`, which `GetChannelMessage` and `ListChannelMessages` then report, even though nothing about the message's content, metadata, attributes or `Redacted` flag changed — there was nothing left to remove. The crate's code and the comment that justifies it disagree about whether the write happens at all.

The crate elsewhere treats "already redacted" as a state it tests BEFORE writing: `UpdateChannelMessage` resolves the same `redacted` flag and refuses rather than writing over a redacted record. Only the redaction path writes unconditionally while claiming it does not.

## Evidence

The rule the handler states, directly above the call:

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/redact_channel_message.rs:273-275` —
  "// Redacting a message already redacted leaves it exactly as it is: the content is\n        // already gone.\n        message.redact(now);"

The code under it, which writes a field on every call:

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2536-2545` —
  "/// Redact this message: its content, metadata and attributes are dropped from the\n    /// store and the message itself stays in the channel, so every later reader reports\n    /// the message with `Redacted` true and none of what it carried.\n    pub fn redact(&mut self, now: i64) {\n        self.content.clear();\n        self.metadata = None;\n        self.message_attributes = None;\n        self.redacted = true;\n        self.last_updated_millis = now;\n    }"

That the written field is observable on the wire — both message projections report it:

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2442` (in `to_channel_message`, "as `GetChannelMessage` returns it") — "last_updated_timestamp: Some(date_time(self.last_updated_millis)),"
* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2464` (in `to_summary`, "as `ListChannelMessages` returns it") — "last_updated_timestamp: Some(date_time(self.last_updated_millis)),"

The sibling write that DOES test the same flag before writing:

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/update_channel_message.rs:236-247` — "// A redacted message has no content left to edit, and restoring content the\n        // redaction removed would undo it.\n        if message.redacted {\n            return Err(UpdateChannelMessageErrorModeled::ConflictException(ConflictException { ... }"

Test coverage: the crate's redaction cases never redact the same message twice. `tests/all/channel_membership.rs:1374-1419` redacts once and then asserts the follow-up edit is refused 409; `tests/all/channel_resource_refusals.rs:2106-2137` redacts once and reads the status twice ("reading it twice never changes it"); `tests/all/targeted_channel_messages.rs:548-587` and `tests/all/channel_message_write_roles.rs:211-328` each redact a given message once. No test pins the second redaction's effect on `LastUpdatedTimestamp`, so nothing in the crate justifies the divergence from the comment.

## Steps to Reproduce

1. CreateChannel as a bearer, then SendChannelMessage to it with STANDARD/PERSISTENT content, keeping the returned MessageId.
2. GetChannelMessage and note ChannelMessage.LastUpdatedTimestamp (call it T0).
3. POST /channels/{ChannelArn}/messages/{MessageId}?operation=redact as the sender — answers 200; the message now reads Redacted=true with no Content.
4. GetChannelMessage and note LastUpdatedTimestamp (call it T1, the instant of the first redaction).
5. Wait past the emulator's millisecond resolution and POST the SAME redact request again — it answers 200.
6. GetChannelMessage a third time and compare LastUpdatedTimestamp with T1.
7. Expected by the rule the handler states at redact_channel_message.rs:273-274 ("leaves it exactly as it is"): the stamp is still T1 — the second redaction removed nothing and changed nothing a reader sees.
8. Actual: the stamp has moved to the instant of the second redaction, because state.rs:2544 writes `self.last_updated_millis = now` on every call, and state.rs:2442 / state.rs:2464 report it.
