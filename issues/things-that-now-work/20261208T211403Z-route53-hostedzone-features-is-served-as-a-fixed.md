Issue-Source: trace-sweep-divergence
Issue-Trace: route53-hosted-zone-comment-tags-and-not-found
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-hosted-zone-comment-tags-and-not-found route53-hosted-zone-accelerated-recovery-toggle route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus
Issue-Key: route53|UpdateHostedZoneComment|2xx->2xx|$.UpdateHostedZoneCommentResponse.HostedZone.Features.AcceleratedRecoveryStatus
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[*].Status
Issue-Commit: 8f11fcf1c9abb27f5418f4edc3bfa5499f1254a7

# route53: HostedZone.Features is served as a fixed default block instead of the zone's own feature state

> _Note: this issue was identified against the code base at commit `8f11fcf1c9abb27f5418f4edc3bfa5499f1254a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHostedZone

## Description
Every Route 53 operation that returns a `HostedZone` structure serves one hard-wired `Features` block rather than the feature state of the zone being described. The block is emitted unconditionally (even where AWS emits none), it never carries `AcceleratedRecoveryStatus`, and the per-guardrail statuses it carries are always `DISABLED` regardless of what the zone was created with. 5 net-new causes, all in service route53.

Cause 1 of 5: GetHostedZone omits HostedZone.Features.AcceleratedRecoveryStatus.
AWS: Smithy: GetHostedZone output member `HostedZone` -> `com.amazonaws.route53#HostedZone`, whose optional member `Features` targets `HostedZoneFeatures`; `HostedZoneFeatures.AcceleratedRecoveryStatus` targets the `AcceleratedRecoveryStatus` enum (ENABLING, ENABLE_FAILED, ENABLING_HOSTED_ZONE_LOCKED, ENABLED, DISABLING, DISABLE_FAILED, DISABLED, DISABLING_HOSTED_ZONE_LOCKED) and is documented as "The current status of accelerated recovery for the hosted zone." The recording shows that when a zone has never had accelerated recovery enabled, AWS still serializes the member, with the value `DISABLED`, inside the `Features` element of `GetHostedZoneResponse.HostedZone`.
Emulator: the `Features` element is present but `AcceleratedRecoveryStatus` is absent entirely — replay reports `$.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)` on a 200 response whose status otherwise matches.
Why: a client that reads the accelerated-recovery state of a zone gets no value at all. In a typed SDK the member deserializes to null/None, so "accelerated recovery is off" is indistinguishable from "the field was not reported"; code that branches on the enum (or that polls the ENABLING/DISABLING transitional values after a toggle) can neither observe the steady state nor detect that a toggle has settled.
Fix: the GetHostedZone handler's `HostedZone` serializer — the member must be emitted from the zone's stored feature state, defaulting to `DISABLED` for a zone that has never been toggled, not left out of the `Features` struct.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#3 (also task#13).

Cause 2 of 5: CreateHostedZone omits HostedZone.Features.AcceleratedRecoveryStatus.
AWS: Smithy: CreateHostedZone (POST /2013-04-01/hostedzone, success 201) returns required member `HostedZone` -> `HostedZone`, carrying the same optional `Features` -> `HostedZoneFeatures`. The recording shows the newly created zone's `Features` carrying `AcceleratedRecoveryStatus` = `DISABLED` in the 201 body — i.e. a zone is born with the feature reported, and off.
Emulator: answers 201 with a `Features` element that has no `AcceleratedRecoveryStatus`: `$.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)`.
Why: a client that provisions a zone and records its feature baseline from the create response captures nothing for accelerated recovery, so a later diff against a GetHostedZone reads as a change that never happened, and provisioning code that asserts the initial state on the create response fails.
Fix: the CreateHostedZone handler's `HostedZone` serializer (and the zone state it initialises, which must seed the feature as `DISABLED`).
Traces: route53-hosted-zone-comment-tags-and-not-found#task#1.

Cause 3 of 5: UpdateHostedZoneComment omits HostedZone.Features.AcceleratedRecoveryStatus.
AWS: Smithy: UpdateHostedZoneComment (POST /2013-04-01/hostedzone/{Id}, success 200) returns required member `HostedZone` -> `HostedZone` — the same structure, so the same `Features` content is expected. The recording shows `AcceleratedRecoveryStatus` = `DISABLED` present in the comment-update response body.
Emulator: `$.UpdateHostedZoneCommentResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)`.
Why: the comment update is a read-modify-write echo of the whole zone; a client that writes back what it reads, or that caches the returned zone, silently loses the feature state on every comment edit even though the edit touched only the comment.
Fix: the UpdateHostedZoneComment handler's `HostedZone` serializer — it should share one `HostedZone` serialization path with Create/Get rather than building the `Features` struct separately.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#12.

Cause 4 of 5: the per-guardrail statuses in HostedZone.Features.ChangeGuardrails are always DISABLED — guardrails selected for the zone are not persisted.
AWS: Smithy: `HostedZoneFeatures.ChangeGuardrails` -> `ChangeGuardrails` (a list with @length min 1 whose member has xmlName `ChangeGuardrail`) of `ChangeGuardrail{Name: ChangeGuardrailName (required), Status: ChangeGuardrailStatus (required)}`; `Status` is documented as ENABLED = "the guardrail is turned on" / DISABLED = "the guardrail is turned off". Both `CreateHostedZone` and `UpdateHostedZoneFeatures` (POST /2013-04-01/hostedzone/{HostedZoneId}/features) take a `ChangeGuardrails` input list, so the status AWS reports per guardrail is whatever that zone was configured with. The recording shows a zone whose `Features.ChangeGuardrails` reports `NS_DELEGATION_AUTHORITY_CHECK` = `ENABLED` and `NS_FORMAT_CHECK` = `ENABLED` while the remaining guardrails are `DISABLED`.
Emulator: every guardrail comes back `DISABLED` — `$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[1].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')` and the same for `ChangeGuardrail[2].Status`. The guardrail list itself is present and in the right order, so only the status is wrong. Hypothesis: the guardrail list is rendered from a constant table and the `ChangeGuardrails` member of the create/update request is dropped rather than stored on the zone.
Why: a client cannot tell which Change Guardrails are armed on a zone. Code that turns a guardrail on and then reads the zone back to confirm sees it off forever, so it either retries indefinitely or concludes that record-level protection is unavailable; conversely a client that trusts the report assumes NS-format and NS-delegation-authority checks are off when they are on.
Fix: the hosted-zone state must store a per-guardrail status taken from `CreateHostedZone`/`UpdateHostedZoneFeatures` input, and the `Features` serializer must render it from there instead of from a fixed all-DISABLED table.
Traces: route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone#task#5 (also task#9, task#10).

Cause 5 of 5: GetHostedZone emits a HostedZone.Features element where AWS emits none.
AWS: Smithy: `HostedZone.Features` is an OPTIONAL member, and the `HostedZone` doc notes the pattern Route 53 uses for `Config`/`Comment`: elements that were not supplied "don't appear in the response". Recorded behavior only for this case: in the accelerated-recovery-toggle sequence AWS answers 200 with a `GetHostedZoneResponse.HostedZone` that carries NO `Features` element at all, so an absent `Features` is a state AWS does produce and a client must handle.
Emulator: unconditionally attaches a `Features` element — `$.GetHostedZoneResponse.HostedZone.Features: unexpected_present (expected None, got {'ChangeHistory': {'Status': 'DISABLED'}, 'ChangeGuardrails': {'ChangeGuardrail': [{'Name': 'NS_OCCLUSION_CHECK', 'Status': 'DISABLED'}, ... ]}})`, i.e. the same fixed all-DISABLED block it serves everywhere else, with `AcceleratedRecoveryStatus` again absent.
Why: the emulator reports feature configuration for a zone AWS reports none for, so a client that treats the presence of `Features` as "this zone has feature configuration" (or that renders/diffs the block only when present) sees state that does not exist, and a round-trip through the emulator turns an unconfigured zone into a configured-but-all-off one.
Fix: the GetHostedZone handler's `HostedZone` serializer must emit `Features` only when the zone actually has feature state, rather than materialising a default block for every zone.
Traces: route53-hosted-zone-accelerated-recovery-toggle#task#4.

Related but not covering: open issue 20261202T131125Z-route53-gethostedzone-is-refused-403-for-a-read.md owns the 403-instead-of-200 refusal on route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone#task#8 and is not part of this bundle; none of the other open route53 issues concerns `HostedZone.Features`.

## Evidence
Replay of trace set simparity-wire-aws-v1 (54 fixtures, 384 steps, 375 passed, 9 mismatched, score 97.7%). All 5 bundled clusters are `verdict: mismatch` on route53:

1) fixture route53-hosted-zone-comment-tags-and-not-found step task#3 (GetHostedZone, expected 200 / actual 200; cluster also covers task#13):
   $.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)

2) fixture route53-hosted-zone-comment-tags-and-not-found step task#1 (CreateHostedZone, expected 201 / actual 201):
   $.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)

3) fixture route53-hosted-zone-comment-tags-and-not-found step task#12 (UpdateHostedZoneComment, expected 200 / actual 200):
   $.UpdateHostedZoneCommentResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)

4) fixture route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone step task#5 (GetHostedZone, expected 200 / actual 200; cluster also covers task#9 and task#10):
   $.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)
   $.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[1].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')
   $.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[2].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')
   (ChangeGuardrail[1] is NS_DELEGATION_AUTHORITY_CHECK, ChangeGuardrail[2] is NS_FORMAT_CHECK.)

5) fixture route53-hosted-zone-accelerated-recovery-toggle step task#4 (GetHostedZone, expected 200 / actual 200):
   $.GetHostedZoneResponse.HostedZone.Features: unexpected_present (expected None, got {'ChangeHistory': {'Status': 'DISABLED'}, 'ChangeGuardrails': {'ChangeGuardrail': [{'Name': 'NS_OCCLUSION_CHECK', 'Status': 'DISABLED'}, {'Name': 'NS_DELEGATION_AUTHORITY_CHECK', 'Status': 'DISABLED'}, {'Name': 'NS_FORMAT_CHECK', 'Status': 'DISABLED'}, {'Name': 'ALIAS_TARGET_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_RECORD_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_DELEGATION_CHECK', 'Status': 'DISABLED'}]}})

No status codes diverge in these five clusters — the HTTP status, the error-free envelope and every other member match; the divergence is confined to the HostedZone.Features subtree. Model evidence: com.amazonaws.route53#HostedZone member Features -> HostedZoneFeatures{AcceleratedRecoveryStatus: AcceleratedRecoveryStatus enum, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails}; ChangeGuardrail{Name required, Status required}; CreateHostedZone and UpdateHostedZoneFeatures both accept a ChangeGuardrails input list.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture route53-hosted-zone-comment-tags-and-not-found and compare step task#3 (and task#13) — GetHostedZone on the zone created at task#1; the 200 body's HostedZone.Features has no AcceleratedRecoveryStatus member.
4. Cause 2: same fixture, step task#1 — CreateHostedZone; the 201 body's HostedZone.Features has no AcceleratedRecoveryStatus member.
5. Cause 3: same fixture, step task#12 — UpdateHostedZoneComment on that zone; the 200 body's HostedZone.Features has no AcceleratedRecoveryStatus member.
6. Cause 4: replay fixture route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone and compare step task#5 (and task#9, task#10) — GetHostedZone on a zone whose NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK guardrails are armed; every ChangeGuardrail Status in the 200 body comes back DISABLED.
7. Cause 5: replay fixture route53-hosted-zone-accelerated-recovery-toggle and compare step task#4 — GetHostedZone; the emulator attaches a full default Features element where the recorded 200 body carries none.
8. In each case diff the emulator's XML body against the fixture's expected body under $.<Op>Response.HostedZone.Features.
