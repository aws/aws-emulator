Issue-Source: trace-sweep-divergence
Issue-Trace: networkmonitor-create-monitor-tag-count-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmonitor-create-monitor-tag-count-bounds
Issue-Shape-Id: com.amazonaws.networkmonitor#NetworkMonitor
Issue-Key: networkmonitor|CreateMonitor|4xx->2xx|$.message
Issue-Key: networkmonitor|CreateMonitor|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: networkmonitor|CreateMonitor|4xx->2xx|status
Issue-Key: networkmonitor|GetMonitor|4xx->2xx|$.message
Issue-Key: networkmonitor|GetMonitor|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: networkmonitor|GetMonitor|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.networkmonitor#NetworkMonitor
Issue-Trace-Services: com.amazonaws.networkmonitor#NetworkMonitor
Issue-Commit: 7c892294bcdec5c957f6d59b92db7685bc78928a

# CreateMonitor never enforces the 50-user-tag ceiling, so an over-tagged monitor is created and then readable

> _Note: this issue was identified against the code base at commit `7c892294bcdec5c957f6d59b92db7685bc78928a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMonitor

## Description
Two causes, one root: CreateMonitor applies no per-resource tag-count ceiling, so a request AWS refuses succeeds and leaves a monitor behind that every later read reports.

Cause 1 of 2 — CreateMonitor accepts more than 50 user tags.
AWS: HTTP 400 with the message 'The resultant tag set must not have more than 50 user tags.' — entirely fixed text (the limit is part of the template; no request values appear in it) — and creates nothing. Smithy: CreateMonitor.tags target TagMap @length(0..200) with key TagKey @length(1..128) / value TagValue @length(0..256); the 50-USER-tag ceiling is not expressible in the model, so this is recorded behavior plus the service quota, and the modeled client error that carries it is ValidationException (HTTP 400).
Emulator: HTTP 200 with a full CreateMonitorOutput and no error at all ($.message absent, x-amzn-errortype absent), and the monitor is stored. The handler checks reserved tag KEYS (crate::state::check_tag_keys) but never the tag COUNT — CreateProbe does call crate::state::check_tag_count for exactly this ceiling, CreateMonitor does not.
Why: a client that over-tags gets a success it cannot get on AWS. Quota-handling and tag-pruning code paths are never exercised, and the monitor's tag set exceeds what AWS would ever hold, so later TagResource/ListTagsForResource behaviour diverges from the moment of creation.
Fix: CreateMonitor's validation — apply the same per-resource tag-count rule CreateProbe already applies (crate::state::check_tag_count) to the monitor's tags before anything is written, raising ValidationException with the sentence above.
Traces: networkmonitor-create-monitor-tag-count-bounds#task#1.

Cause 2 of 2 — GetMonitor answers 200 for a monitor AWS never created.
AWS: because the create above was refused, GET /monitors/{monitorName} is HTTP 404 ResourceNotFoundException with message 'No existing monitor found for account <accountId> and monitorName <monitorName>.' — fixed text with the account id (caller identity) and the monitor name (request path) filled in. Smithy: GetMonitor errors include ResourceNotFoundException (httpError 404, doc 'The specified resource does not exist.').
Emulator: HTTP 200 and a GetMonitorOutput body, because the over-tagged monitor was stored by cause 1 (no $.message, no x-amzn-errortype).
Why: state after a refused create diverges — a client's 'does this monitor exist?' check answers yes where AWS answers no, and cleanup/idempotency logic keyed on 404 never runs.
Fix: state — nothing must be inserted for a create the tag-count rule refuses; fixing cause 1 closes this read path too, so re-replay the read step to confirm.
Traces: networkmonitor-create-monitor-tag-count-bounds#task#2.

## Evidence
Cause 1: fixture networkmonitor-create-monitor-tag-count-bounds step task#1 — expected status 400 with $.message 'The resultant tag set must not have more than 50 user tags.' and an x-amzn-errortype header; actual status 200 with $.message missing and no x-amzn-errortype header.
Cause 2: same fixture step task#2 (GetMonitor) — expected status 404 with $.message 'No existing monitor found for account 000000000000 and monitorName sim2real-probe-nwm-tagcount-u-b34da62c.'; actual status 200, $.message missing, x-amzn-errortype missing.
Code: services/service-com-amazonaws-networkmonitor-networkmonitor/src/ops/create_monitor.rs lines 275-311 check reserved tag keys only — there is no check_tag_count call, unlike src/ops/create_probe.rs lines 280-285.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. POST /monitors (CreateMonitor) with a tags map holding more than 50 user tag keys — fixture networkmonitor-create-monitor-tag-count-bounds step task#1. Observe 200 instead of 400 'The resultant tag set must not have more than 50 user tags.'.
3. GET /monitors/{monitorName} for that same monitor name — step task#2. Observe 200 instead of 404 'No existing monitor found for account <accountId> and monitorName <monitorName>.'.
