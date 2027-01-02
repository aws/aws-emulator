Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-session-action-assigned-and-reported
Issue-Step: task#29
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-session-action-assigned-and-reported
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|GetSessionAction|2xx->2xx|$.endedAt
Issue-Key: deadline|GetSessionAction|2xx->2xx|$.startedAt
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 054acc58e1365a80ba43375bc68a3d1efbd12f8f

# deadline GetSessionAction serializes date-time timestamps without the millisecond fraction

> _Note: this issue was identified against the code base at commit `054acc58e1365a80ba43375bc68a3d1efbd12f8f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSessionAction

## Description
Cause 1 of 1: GetSessionAction renders the session action's `startedAt` and `endedAt` members as second-precision RFC 3339 strings, dropping the millisecond fraction AWS always emits for these members.

AWS: Smithy (services/service-com-amazonaws-deadline-deadline/smithy-model/com-amazonaws-deadline-deadline.json) models GetSessionActionResponse$startedAt -> StartedAt and GetSessionActionResponse$endedAt -> EndedAt, both `timestamp` with @timestampFormat date-time (GetSessionActionResponse$workerUpdatedAt -> Timestamp is modeled the same way). AWS Deadline Cloud serializes these date-time members over the REST/JSON wire as an ISO-8601/RFC 3339 instant with a three-digit millisecond fraction and a trailing `Z`, i.e. `YYYY-MM-DDTHH:MM:SS.mmmZ`. The recorded response for this step confirms that shape: the fixed part of the value is the `.mmm` fraction and the `Z` suffix always being present, while the date, time and fraction digits themselves are whatever instant the session action was started/ended at in that run.

Emulator: the same members come back with the fractional-seconds component omitted entirely — the replayed step returned `startedAt` and `endedAt` as `<instant>Z` with no `.mmm` (expected `2026-12-01T10:00:00.000Z`, got `2026-12-01T10:00:00Z`; expected `2026-12-01T10:00:05.000Z`, got `2026-12-01T10:00:05Z`). Status is 200 in both cases and every other member of the response matches, so this is purely the timestamp rendering. The timestamps are not per-run clock values here — they are the instants the fixture itself reported via UpdateWorkerSchedule — so the difference is the format, not the value.

Why: a client that parses these fields with a strict `YYYY-MM-DDTHH:MM:SS.SSSZ` formatter (the shape every other AWS SDK/CLI consumer of a date-time member sees) fails to parse the emulator's value, and a client that compares the serialized string against a value it recorded or computed itself (for example to correlate a session action with a worker log line, or to diff two reads of the same action) sees a mismatch where AWS would agree. Downstream tooling that round-trips the value back into a request or a report loses the sub-second resolution of the session action's duration, which is exactly what `startedAt`/`endedAt` exist to express for per-task run timing.

Fix: the deadline crate's date-time timestamp serializer on the session-action response projection — the code that converts the stored session-action instants into the GetSessionAction response's `startedAt`/`endedAt` (and the sibling `workerUpdatedAt`) strings. It must emit a fixed three-digit millisecond fraction for every @timestampFormat date-time member rather than letting a zero fraction be elided. Sibling read paths that project the same session-action record (ListSessionActions, GetSession/ListSessions) should be checked for the same elision, since they share the member shapes.

Traces: deadline-session-action-assigned-and-reported#task#29 (GetSessionAction, 200 vs 200, $.startedAt and $.endedAt value_mismatch). No open issue owns this replay key; the replay report reported `owned_by` empty and `stub_path` empty for the cluster. The other deadline timestamp/format issues currently open concern other services' crates and do not cover the deadline session-action projection.

## Evidence
Fixture deadline-session-action-assigned-and-reported, step task#29, operation GetSessionAction (service deadline).
HTTP status: expected 200, actual 200 (no status divergence).
Body divergences reported by replay:
  $.startedAt: value_mismatch (expected '2026-12-01T10:00:00.000Z', got '2026-12-01T10:00:00Z')
  $.endedAt:   value_mismatch (expected '2026-12-01T10:00:05.000Z', got '2026-12-01T10:00:05Z')
Requirement (format, not the recorded instants): both members are @timestampFormat date-time per GetSessionActionResponse in the deadline Smithy model, so the serialized form must be YYYY-MM-DDTHH:MM:SS.mmmZ with the three-digit fraction always present. The date/time/fraction digits come from the instants the request stream set (the UpdateWorkerSchedule-reported start/end of the session action); only the `.mmm`+`Z` shape is the fixed part of the contract.
Emulator renders second precision with the fraction elided.
divergence_key: service=deadline|GetSessionAction|status=200->200|keys=$.endedAt,$.startedAt
stub_path: (empty)  owned_by: (empty)  affected_count: 1

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus()); fixture `deadline-session-action-assigned-and-reported` runs the full worker/session-action lifecycle: create farm/fleet/queue/job, register a worker, drive UpdateWorkerSchedule to assign the session action and then report it started and succeeded with explicit startedAt/endedAt instants.
3. At step `task#29` the fixture issues GET /2023-10-12/farms/{farmId}/queues/{queueId}/jobs/{jobId}/session-actions/{sessionActionId} (GetSessionAction) for the reported action.
4. Compare the response's `startedAt` and `endedAt` against the recording: the emulator returns them as `...T10:00:00Z` / `...T10:00:05Z` while the recorded AWS response carries `...T10:00:00.000Z` / `...T10:00:05.000Z`.
5. Equivalently: report a session action with any whole-second start/end instant and observe that the millisecond fraction is dropped from the GetSessionAction projection.
