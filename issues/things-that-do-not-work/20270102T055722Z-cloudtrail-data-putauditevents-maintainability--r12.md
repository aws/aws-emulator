Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.cloudtraildata#CloudTrailDataService
Issue-Commit: 5b9fc114bfdb1b2f3fd0a84c801e366073f621a1

# IngestAttempt.source_id is written on every accepted and refused event and read by nothing

_Filed: 2027-01-02T05:57:22Z_
_Operation: PutAuditEvents | Class: maintainability_

> _Note: this issue was identified against the code base at commit `5b9fc114bfdb1b2f3fd0a84c801e366073f621a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Channel` records the caller-supplied `AuditEvent$id` of an ingestion attempt TWICE: once in the ingest-log entry (`IngestedEvent.source_id`, which is read) and once in the attempt record (`IngestAttempt.source_id`, which nothing in the repository reads). Both writers of an attempt — `Channel::record_ingest` and `Channel::record_refusal` — fill that second copy on every accepted and every refused event, and the only reader of an attempt, `channel_ingestion`, takes `attempted_at`, `event_id` and `error_code` from it and never `source_id`; the struct the reader fills (`ChannelIngestion`) declares no member for it either. So one fact is stored in two places while only one of them can ever be observed, and the unread copy can silently drift from the log. `Channel::record_refusal`'s first parameter exists only to fill it, which is also why the handler clones the event id a second time per refused event. Dropping the field (and the now-unused parameter) changes no response and no assertion of any existing test.

## Evidence

The unread field — services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs:230-243:
```
pub struct IngestAttempt {
    /// `AuditEvent$id`: the event id the caller supplied for this attempt.
    pub source_id: String,
```
Writer 1 — src/state.rs:388-393: "pub fn record_ingest(&mut self, event: IngestedEvent) { self.latest_attempt = Some(IngestAttempt { source_id: event.source_id.clone(),".
Writer 2 — src/state.rs:415-428: "pub fn record_refusal(&mut self, source_id: impl Into<String>, ... ) { let attempt = IngestAttempt { source_id: source_id.into(),".
The only reader of an attempt — src/state.rs:674-684: "let attempt = channel.latest_attempt()?; ... latest_attempt_at: Some(attempt.attempted_at), latest_attempt_event_id: attempt.event_id.clone(), latest_error_code: channel.latest_refusal().and_then(|refused| refused.error_code.clone())," — and the struct it fills, src/state.rs:639-651, declares only `latest_success_at`, `latest_success_event_id`, `latest_attempt_at`, `latest_attempt_event_id`, `latest_error_code`.
The copy that IS read is the log's — tests/all/put_audit_events.rs:250: ".map(|e| (e.source_id.clone(), e.event_id.clone()))" over `Channel::events()`, and src/state/control_plane_seam.rs:138: ".find(|e| e.source_id == source_id)".
The handler's extra clone feeding the unread field — src/ops/put_audit_events.rs:858: "channel.record_refusal(event.id.clone(), error_code, decided_at);".
Repository-wide searches for `IngestAttempt` and for `latest_attempt`/`latest_refusal` return only src/state.rs (plus `latest_attempt_event_id`, a `ChannelIngestion` member, in src/state/control_plane_seam.rs:335,381), so no crate outside this one reads the field.
Tests that cover both writers and must stay unchanged: src/state/control_plane_seam.rs:306 `the_channel_reports_the_newest_event_id_it_assigned` (asserts only `latest_success_event_id`, `latest_attempt_event_id`, `latest_error_code`, including the "a refused attempt" case at :365-383), tests/all/put_audit_events.rs:379 `ingest_accumulates_in_the_channel_across_calls` and :482 `per_event_defects_are_reported_per_event`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs and read the `IngestAttempt` declaration at lines 230-243 — `pub source_id: String`.
2. Search the repository for `IngestAttempt`: the only hits are src/state.rs (declaration, the two constructions at :389 and :421, and the two accessors at :447/:452).
3. Search for reads of the field: `channel_ingestion` (src/state.rs:666-685) is the only consumer of `latest_attempt()`/`latest_refusal()` and reads `attempted_at`, `event_id` and `error_code` only; `ChannelIngestion` (src/state.rs:639-651) has no member carrying an `AuditEvent$id`.
4. Confirm the live copy of the same fact is `IngestedEvent.source_id` (src/state.rs:247-258), read through `Channel::events()` by tests/all/put_audit_events.rs:250 and src/state/control_plane_seam.rs:138.
5. Note src/ops/put_audit_events.rs:858 clones the event id per refused event solely to fill the unread field.
