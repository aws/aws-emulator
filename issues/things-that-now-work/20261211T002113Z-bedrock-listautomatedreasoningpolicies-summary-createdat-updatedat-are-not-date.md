Issue-Source: trace-sweep-divergence
Issue-Trace: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-ab822259"].createdAt
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-ab822259"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 35e71864f9fb65ae856c4a5ea9dc96ca72e7d251

# bedrock ListAutomatedReasoningPolicies summary createdAt/updatedAt are not date-time instants

> _Note: this issue was identified against the code base at commit `35e71864f9fb65ae856c4a5ea9dc96ca72e7d251`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAutomatedReasoningPolicies

## Description
One cause (Cause 1 of 1).

Cause 1 of 1: the per-summary timestamps in the ListAutomatedReasoningPolicies page are serialized with sub-millisecond (nanosecond) fractional digits, so they are not the date-time instant the model requires.

AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice) — AutomatedReasoningPolicySummary.createdAt and AutomatedReasoningPolicySummary.updatedAt both target `Timestamp` with `@required` and `@timestampFormat("date-time")`. A date-time member is an RFC 3339 / ISO-8601 instant; AWS Bedrock renders these control-plane instants in UTC with at most millisecond fractional precision (e.g. `2024-11-04T18:03:02Z` or `2024-11-04T18:03:02.240Z`), the same rendering ListAutomatedReasoningPolicies' own fixture asserts shape-wise. The recorded step asserts the member's SHAPE, not a literal value, so the requirement here is the rendering form (UTC `Z`, no sub-millisecond digits), never the recorded clock reading.

Emulator: for the single summary in the page the emulator serves createdAt and updatedAt with nine fractional-second digits, e.g. `$.automatedReasoningPolicySummaries[name="..."].createdAt = 2026-12-11T00:16:35.330251714Z` and the same value for `updatedAt`, where a date-time instant was expected ('<shaped-not-asserted>'). Status is 200 both sides; only the timestamp rendering diverges.

Why: a client that parses these members with a strict RFC 3339 / date-time reader (the AWS SDKs' date-time unmarshaller, or any consumer formatting the instant for display or comparison) either rejects the value or silently loses the trailing digits, so a policy listing cannot be round-tripped against the Get/Create views of the same policy. Policy ordering and "changed since" comparisons built on these members become unreliable because the listing's precision does not match the rest of the surface.

Fix: the ListAutomatedReasoningPolicies response serializer / summary projection in the bedrock control-plane crate — the summary timestamps must go through the same date-time encoder the rest of the service uses (UTC, `Z` suffix, millisecond-or-coarser fractional seconds) instead of the raw nanosecond-precision instant from state.

Related but NOT covering this step: the open issues `20261209T125847Z-bedrock-control-plane-response-bodies-carry-emulator-authored.md` (owns the Create/Get steps task#1 and task#2 of this very fixture, but not the listing step), and the several open issues titled around nanosecond-precision ListAutomatedReasoningPolicies summary timestamps (`20261209T202804Z-...`, `20261210T002745Z-...`, `20261210T063240Z-...`, `20261210T130819Z-...`, `20261210T135556Z-...`, `20261210T204426Z-...`). None of them carries this fixture step as its replay key — the replay reports this cluster as unowned — so this step is filed on its own and a fixer must re-replay it to close it.

Traces: automated-reasoning-policy-timestamps-utc-z-date-time#task#3.

## Evidence
Replay cluster `service=bedrock|ListAutomatedReasoningPolicies|status=200->200|keys=$.automatedReasoningPolicySummaries[...].createdAt,$.automatedReasoningPolicySummaries[...].updatedAt`, fixture `automated-reasoning-policy-timestamps-utc-z-date-time`, step `task#3` (owned_by: none, stub_path: none).

Expected (status 200): `$.automatedReasoningPolicySummaries[name="<policy name>"].createdAt` and `.updatedAt` shaped as a date-time instant ('<shaped-not-asserted>' — shape asserted, value not).
Actual (status 200): `$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-ab822259"].createdAt = '2026-12-11T00:16:35.330251714Z'`, `.updatedAt = '2026-12-11T00:16:35.330251714Z'` — nine fractional-second digits.

The divergence is the fractional-second precision of the rendering; the date, time and policy name in the recorded values are per-run values (generated policy name, emulator clock) and are not part of the requirement.

Model citation: Smithy AutomatedReasoningPolicySummary.createdAt / .updatedAt -> Timestamp, @required, @timestampFormat("date-time").

## Steps to Reproduce
1. Replay the wire fixture `automated-reasoning-policy-timestamps-utc-z-date-time` against the emulator (`replay_wire_corpus`).
2. The fixture creates an Automated Reasoning policy (task#1), reads it back (task#2), then calls ListAutomatedReasoningPolicies (task#3).
3. Inspect the task#3 200 body: `$.automatedReasoningPolicySummaries[*].createdAt` / `.updatedAt`.
4. Observe nine fractional-second digits (e.g. `...T00:16:35.330251714Z`) where a @timestampFormat("date-time") instant (no sub-millisecond digits) is required; the step is reported as a mismatch cluster for ListAutomatedReasoningPolicies.
