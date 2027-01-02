Issue-Source: trace-sweep-divergence
Issue-Trace: rolesanywhere-trust-anchor-certificate-data-length-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rolesanywhere-trust-anchor-certificate-data-length-bounds rolesanywhere-trust-anchor-notification-event-enum rolesanywhere-trust-anchor-notification-threshold-bounds rolesanywhere-trust-anchor-notification-settings-count-limit
Issue-Shape-Id: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Key: rolesanywhere|CreateTrustAnchor|2xx->2xx|$.trustAnchor.enabled
Issue-Key: rolesanywhere|GetTrustAnchor|2xx->2xx|$.trustAnchor.enabled
Issue-Key: rolesanywhere|GetTrustAnchor|2xx->2xx|$.trustAnchor.notificationSettings[*].threshold
Issue-Key: rolesanywhere|CreateTrustAnchor|2xx->2xx|$.trustAnchor.notificationSettings[*].threshold
Issue-Finder-Service: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Trace-Services: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Commit: e46d59247a2d71f743bff3e5901ae132a8613e43

# rolesanywhere: trust-anchor state diverges — enabled defaults to true, repeated notification settings keep the last, read reports a threshold AWS omits

> _Note: this issue was identified against the code base at commit `e46d59247a2d71f743bff3e5901ae132a8613e43`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTrustAnchor

## Description
Three distinct root causes in the state a created trust anchor holds and the projection every trust-anchor read is built from. All of them are observable on a successful (2xx) CreateTrustAnchor and again on the GetTrustAnchor of the same anchor. A fixer must close all three before submitting.

Cause 1 of 3: CreateTrustAnchor defaults `enabled` to true; AWS creates the anchor disabled.
AWS: Smithy: CreateTrustAnchor POST /trustanchors (success 201), input member `enabled` is an optional Boolean with NO @default; TrustAnchorDetail$enabled "Indicates whether the trust anchor is enabled." The model publishes no default, so this is recorded behavior only: a CreateTrustAnchor that does not carry `enabled` is answered 201 with trustAnchor.enabled = false, and the subsequent GetTrustAnchor of that anchor reports trustAnchor.enabled = false. Enabling is the separate EnableTrustAnchor call.
Emulator: the create handler stores `enabled: input.enabled.unwrap_or(true)`, so a request that omits the member creates an ENABLED anchor and both the 201 create response and every later 200 read report enabled = true. Note the same crate's CreateProfile already defaults its own `enabled` to false, so the two creates in one service disagree.
Why: the anchor is the trust decision for credential vending. A client that creates an anchor and relies on it being inert until it explicitly enables it finds the emulator already trusting the CA, so CreateSession succeeds against an anchor AWS would refuse; conversely a client that asserts the documented post-create state sees the wrong flag on every read.
Fix: the CreateTrustAnchor handler's record construction — the `enabled` default — and the same default wherever UpdateTrustAnchor re-derives it.
Traces: rolesanywhere-trust-anchor-certificate-data-length-bounds#task#3 (create; cluster also covers rolesanywhere-trust-anchor-notification-event-enum#task#2 and rolesanywhere-trust-anchor-notification-threshold-bounds#task#3), rolesanywhere-trust-anchor-certificate-data-length-bounds#task#4 (read; cluster also covers rolesanywhere-trust-anchor-notification-threshold-bounds#task#4) and rolesanywhere-trust-anchor-notification-event-enum#task#3 (read).

Cause 2 of 3: when a create carries several notificationSettings for the same event/channel key, the emulator keeps the LAST; AWS keeps the FIRST.
AWS: Smithy: CreateTrustAnchor.notificationSettings -> NotificationSettings @length(0,50) of NotificationSetting{enabled (required), event (required, NotificationEvent = [CA_CERTIFICATE_EXPIRY, END_ENTITY_CERTIFICATE_EXPIRY]), threshold @range(1,360), channel}; a setting is held under its event+channel key (NotificationSettingKey), so a request at the list's 50-entry cap necessarily repeats keys. Recorded behavior only for the precedence: the recorded 201 response and the recorded 200 read both report, for each key, the threshold of the FIRST setting the request submitted for that key (the submitted list's thresholds 1 and 2), not the last.
Emulator: both the create response and the read report the thresholds of the LAST submitted settings for those keys (49 and 50), because the per-key store replaces the held setting on every repeat instead of keeping the one already held.
Why: a client that sends a settings list with a repeated event/channel (the ordinary way to express a default followed by an override, and unavoidable at the modelled 50-entry cap) gets the opposite notification threshold from AWS, so the expiry notification it believes it configured fires at the wrong lead time and its read-back assertion fails.
Fix: the notification-settings precedence in the shared state helper that applies a request's settings to the held set (apply_notification_settings / put_notification_detail) — a key already written by this same request must not be overwritten by a later entry.
Traces: rolesanywhere-trust-anchor-notification-settings-count-limit#task#2 (create) and #task#3 (read).

Cause 3 of 3: GetTrustAnchor reports a `threshold` for a notification setting the recorded read reports without one.
AWS: recorded behavior only. For the same trust anchor, the recorded CreateTrustAnchor response carries notificationSettings[1].threshold = 30 (which the emulator matches) while the recorded GetTrustAnchor of that anchor carries NO threshold member for that setting. Hypothesis: AWS keeps a threshold on a read only for a setting it reads back as enabled — "This value is required for a notification setting that is enabled" (NotificationSetting$threshold doc) — so the read-back projection of a setting that is not enabled omits it, while the create response echoes what the request submitted.
Emulator: the read reports notificationSettings[1].threshold = 30, i.e. the read-back projection returns the stored threshold unconditionally.
Why: a client that reads its notification configuration back sees a lead time on a setting AWS reports none for, so a reconcile loop that compares desired against actual settings never converges and rewrites the setting on every pass.
Fix: the notification-settings projection the trust-anchor reads are built from (TrustAnchorRecord::to_detail and the detail it clones) — the read must report the threshold only where AWS reports it.
Traces: rolesanywhere-trust-anchor-notification-event-enum#task#3.

File citations: services/service-com-amazonaws-rolesanywhere-rolesanywhere/src/ops/create_trust_anchor.rs:258 (the `enabled` default) against src/ops/create_profile.rs:253; src/state.rs:794-832 (put_notification_detail / apply_notification_settings); src/state.rs:187-200 (TrustAnchorRecord::to_detail). Unrelated to the open issue 20261229T125021Z-rolesanywhere-alias-arns-are-not-resolved-by-createsession.md, which covers alias ARN resolution and the held-alias refusal message only.

## Evidence
Cause 1 — rolesanywhere-trust-anchor-certificate-data-length-bounds#task#3 (CreateTrustAnchor, 201 both sides): $.trustAnchor.enabled expected false, got true. Same value mismatch on rolesanywhere-trust-anchor-notification-event-enum#task#2 and rolesanywhere-trust-anchor-notification-threshold-bounds#task#3, and on the reads rolesanywhere-trust-anchor-certificate-data-length-bounds#task#4, rolesanywhere-trust-anchor-notification-threshold-bounds#task#4 and rolesanywhere-trust-anchor-notification-event-enum#task#3 (GetTrustAnchor, 200 both sides).
Cause 2 — rolesanywhere-trust-anchor-notification-settings-count-limit#task#2 (CreateTrustAnchor, 201 both sides): $.trustAnchor.notificationSettings[0].threshold expected 1, got 49; [1].threshold expected 2, got 50. Identical on #task#3 (GetTrustAnchor, 200 both sides), so the wrong value is stored, not just serialized.
Cause 3 — rolesanywhere-trust-anchor-notification-event-enum#task#3 (GetTrustAnchor, 200 both sides): $.trustAnchor.notificationSettings[1].threshold type_mismatch, expected None (member absent), got 30 — while the create response for the same anchor (#task#2) agreed on that member.

## Steps to Reproduce
1. Boot the emulator and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: POST /trustanchors with name=<valid> and source={sourceType: CERTIFICATE_BUNDLE, sourceData: {x509CertificateData: <a valid PEM CA bundle>}} and NO `enabled` member. Observe trustAnchor.enabled = true in the 201 body, and again in GET /trustanchor/{trustAnchorId}; AWS reports false in both.
3. Cause 2: POST /trustanchors with notificationSettings carrying several entries for the same event (and no channel, i.e. the same event/channel key) with distinct thresholds — for example 50 entries alternating the two NotificationEvent values with thresholds 1..50. Observe the response and the subsequent GetTrustAnchor reporting the last submitted thresholds (49, 50) instead of the first (1, 2).
4. Cause 3: create a trust anchor with a notificationSettings entry carrying a threshold, then GET /trustanchor/{trustAnchorId} and compare notificationSettings[1].threshold against the recorded read, which omits the member.
