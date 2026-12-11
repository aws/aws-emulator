Issue-Source: trace-sweep-divergence
Issue-Trace: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-9c29e274"].createdAt
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-9c29e274"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: cd23bf97d4bb6d62aff62758d8c06f403b7babe9

# bedrock ListAutomatedReasoningPolicies renders summary createdAt/updatedAt with nanosecond precision instead of a date-time instant

> _Note: this issue was identified against the code base at commit `cd23bf97d4bb6d62aff62758d8c06f403b7babe9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAutomatedReasoningPolicies

## Description
One cause.

Cause 1 of 1: ListAutomatedReasoningPolicies serializes each policy summary's createdAt/updatedAt with 9 fractional-second digits.

AWS: Smithy services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice, shape com.amazonaws.bedrock#AutomatedReasoningPolicySummary - members createdAt and updatedAt are both @required, target Timestamp, and carry @timestampFormat("date-time"), i.e. each must be serialized as an RFC 3339 / ISO-8601 UTC instant. The recording asserts the shape of both members (expected '<shaped-not-asserted>') rather than a literal instant, and the emulator's rendering fails that shape assertion. The exact fractional-digit count AWS emits is recorded behavior only; the modelled requirement is date-time. Hypothesis: AWS renders these instants with at most millisecond fractional precision (e.g. 2026-12-11T20:38:32.704Z), so the sub-millisecond digits are the divergence.

Emulator: answers 200 (the expected status) but every automatedReasoningPolicySummaries[].createdAt and .updatedAt carries a nanosecond rendering - 9 fractional digits, e.g. 2026-12-11T20:38:32.704517985Z. The date, time and the policy name used to address the entry are per-run values and are not part of the requirement; the fractional precision is.

Why: these are @required members on the list/enumerate path. A client parsing date-time with up-to-millisecond fractional precision (the common AWS SDK and JSON date parsers, and anything round-tripping the value through a millisecond clock) either fails to parse the summary or silently truncates it, so listing policies to find the most recently updated one, or to diff a summary's updatedAt against the value read back from GetAutomatedReasoningPolicy, is unreliable.

Fix: the date-time timestamp serializer used by the bedrock control-plane crate for automated-reasoning responses, reached through the ListAutomatedReasoningPolicies handler's summary projection (the serializer, not the list/pagination logic or the stored state).

Traces: automated-reasoning-policy-timestamps-utc-z-date-time#task#3.

Related but not covering: open issue 20261209T125847Z-bedrock-control-plane-response-bodies-carry-emulator-authored.md describes this same defect as its Cause 3, but its ListAutomatedReasoningPolicies replay keys are bound to a different per-run policy name ($.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-525c1580"]...), so this replay's key ($.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-9c29e274"].createdAt/.updatedAt) is not carried by it and came back unowned. A fixer closing either should re-replay both. The sibling clusters on the same fixture (task#1 CreateAutomatedReasoningPolicy, task#2 GetAutomatedReasoningPolicy) ARE owned by that issue and are not re-filed here.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, score 82.9%).

Fixture automated-reasoning-policy-timestamps-utc-z-date-time, step task#3 - ListAutomatedReasoningPolicies, status 200 expected, 200 actual, so this is a body divergence only. Divergence key: service=bedrock|ListAutomatedReasoningPolicies|status=200->200|keys=$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-9c29e274"].createdAt,$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-9c29e274"].updatedAt.

Detail as reported by the replay:
  $.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-9c29e274"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-11T20:38:32.704517985Z')
  $.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-9c29e274"].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-11T20:38:32.704517985Z')

Expected: both members present and serialized as an RFC 3339 date-time instant whose fractional-second precision a date-time parser accepts (AWS's recorded rendering is at most millisecond). Actual: an instant with 9 fractional digits, which fails the recording's shape assertion.

Model citation: AutomatedReasoningPolicySummary.createdAt and .updatedAt - @required, target com.amazonaws.bedrock#Timestamp, timestampFormat "date-time". The generated policy name, the account id in the sibling ARNs and the wall-clock instant itself are per-environment and are not requirements.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. Replay trace set simparity-wire-aws-v1, fixture automated-reasoning-policy-timestamps-utc-z-date-time.
3. task#1 creates an Automated Reasoning policy (POST /automated-reasoning-policies); task#3 then lists them (GET /automated-reasoning-policies).
4. Inspect $.automatedReasoningPolicySummaries[].createdAt and .updatedAt in the task#3 body: each is rendered with 9 fractional-second digits (e.g. 2026-12-11T20:38:32.704517985Z) instead of a date-time instant with at most millisecond fractional precision, and the step's shape assertion on both members fails.
