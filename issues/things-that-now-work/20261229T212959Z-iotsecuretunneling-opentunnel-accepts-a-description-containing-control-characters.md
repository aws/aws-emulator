Issue-Source: trace-sweep-divergence
Issue-Trace: iotsecuretunneling-open-tunnel-description-control-character-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotsecuretunneling-open-tunnel-description-control-character-refused
Issue-Shape-Id: com.amazonaws.iotsecuretunneling#IoTSecuredTunneling
Issue-Key: iotsecuretunneling|OpenTunnel|4xx->2xx|$.__type
Issue-Key: iotsecuretunneling|OpenTunnel|4xx->2xx|$.message
Issue-Key: iotsecuretunneling|OpenTunnel|4xx->2xx|status
Issue-Key: iotsecuretunneling|ListTunnels|2xx->2xx|$.tunnelSummaries[*]
Issue-Finder-Service: com.amazonaws.iotsecuretunneling#IoTSecuredTunneling
Issue-Trace-Services: com.amazonaws.iotsecuretunneling#IoTSecuredTunneling
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iotsecuretunneling: OpenTunnel accepts a description containing control characters

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
OpenTunnel

## Description
There are TWO causes in this issue: the unenforced input constraint, and the tunnel it leaves in the store. Both must be closed.

Cause 1 of 2 — the modelled description pattern is not enforced at all.
AWS: Smithy `OpenTunnelRequest.description` -> `Description` @pattern `^[^\p{C}]{1,2048}$`, i.e. no Unicode control character (\p{C}) is admitted and the value is 1..2048 characters. A description holding a control character — a TAB, a newline, a C0/C1 control, a private-use or unassigned code point — is refused 400 `ValidationException` with `__type: ValidationException` and the message `1 validation error detected: Value '<value>' at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: [^\p{C}]{1,2048}`. Fixed text: `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must satisfy regular expression pattern: ` plus the character class; variable parts: the rejected description and the member path, both from the request.
Emulator: answers HTTP 200 and mints the tunnel — no `__type`, no `message`, no refusal of any kind. Every other @pattern member of this service IS validated (see the sibling issue on constraint-message rendering), so this member's pattern is being skipped, most likely because the `\p{C}` Unicode property class is not supported by the validator's regex engine and the constraint is silently dropped.
Why: a client gets a 200 and a usable tunnel for a request AWS rejects, so control characters reach the caller's `description` field and every later read of it (DescribeTunnel, ListTunnels) carries bytes AWS guarantees cannot be stored. Code that round-trips the description through a text channel, a log or a terminal is handed data it could never receive from AWS.
Fix: the `validate` stage of the request walk for OpenTunnel — the shared constraint-validation layer must apply `Description`'s @pattern (including Unicode property classes such as \p{C}) and raise ValidationException before the handler runs.
Traces: iotsecuretunneling-open-tunnel-description-control-character-refused#task#1.

Cause 2 of 2 — the wrongly-accepted tunnel is then published by ListTunnels.
AWS: because OpenTunnel is refused, no tunnel exists, so the following ListTunnels returns an empty `tunnelSummaries` (recorded behavior: the fixture's expected ListTunnels response carries no summary for the request).
Emulator: ListTunnels answers 200 with an extra `tunnelSummaries[0]` entry for the tunnel OpenTunnel should never have minted — status OPEN, carrying the control character in its `description`.
Why: the invalid input is not merely accepted, it is persisted and served back, so the divergence outlives the one request: listings, describes and the tunnel quota all count a resource AWS would not hold.
Fix: once cause 1 refuses the request before anything is minted (the handler's documented ordering: refuse before mint/store/hand-out), nothing is stored and the listing is empty again; this cause is listed separately so the fixer re-replays the listing step and confirms the store is clean.
Traces: iotsecuretunneling-open-tunnel-description-control-character-refused#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 (29 fixtures, 114 steps, 84 passed, 30 mismatched).

Cause 1 — fixture iotsecuretunneling-open-tunnel-description-control-character-refused, step task#1, OpenTunnel:
  expected status 400, got 200
  $.__type: missing (expected 'ValidationException', got None)
  $.message: missing (expected "1 validation error detected: Value 'remote\tsupport session' at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: [^\\p{C}]{1,2048}", got None)

Cause 2 — same fixture, step task#2, ListTunnels (200 -> 200):
  $.tunnelSummaries[0]: extra (expected None, got {'tunnelId': ..., 'tunnelArn': 'arn:aws:iot:<region>:<account>:tunnel/<tunnelId>', 'status': 'OPEN', 'description': 'remote\tsupport session', 'createdAt': ..., 'lastUpdatedAt': ...})
  (the generated id, ARN account/region and timestamps are per-run values; the defect is the presence of the summary at all, and the control character surviving in its description)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Call OpenTunnel with description = "remote\tsupport session" (any value containing a \p{C} control character) — fixture iotsecuretunneling-open-tunnel-description-control-character-refused, step task#1. AWS answers 400 ValidationException; the emulator answers 200 and returns tunnelId/tunnelArn plus both access tokens.
3. Call ListTunnels — step task#2. The emulator reports the tunnel it just minted, with the control character intact in its description; AWS reports no such tunnel.
