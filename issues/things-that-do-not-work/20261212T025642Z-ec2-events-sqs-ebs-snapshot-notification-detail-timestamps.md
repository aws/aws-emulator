Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__events__sqs.events-ec2-lifecycle-ebs-snapshot-notification-carries-snapshot-state ec2__events__sqs.events-ec2-lifecycle-copy-snapshot-from-missing-source-fails-asynchronously
Issue-Key: ec2__events__sqs.events-ec2-lifecycle-ebs-snapshot-notification-carries-snapshot-state|_ms_stamp#19|AssertionError|assert isinstance(raw, str) and _MS_ISO.match(raw), (
Issue-Key: ec2__events__sqs.events-ec2-lifecycle-copy-snapshot-from-missing-source-fails-asynchronously|_ms_stamp#28|AssertionError|assert isinstance(raw, str) and _MS_ISO.match(raw), (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 9372579ab008292d50358e5dc778dcdefe81ddab

# ec2__events__sqs: EBS Snapshot Notification detail timestamps are serialized at second precision — detail.startTime/detail.endTime omit the documented milliseconds (createSnapshot and copySnapshot)

> _Note: this issue was identified against the code base at commit `9372579ab008292d50358e5dc778dcdefe81ddab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSnapshot

## Description
1 net-new root cause, grounded in the two failing checks under the `ec2__events__sqs` heading that are neither ALREADY FILED nor OWNED (the third, deregister-image-refused-under-deregistration-protection..., is ALREADY FILED against the unimplemented `EnableImageDeregistrationProtection` stub and is skipped; instance-state-change-notifications... and xsvc-ec2-1-attach-and-detach... are OWNED and skipped).

Related open issues that do NOT carry these checks' replay keys and therefore do not cover this cause: 20261104T221115Z-ec2-events-sqs-deletesnapshot-answers-501-notimplemented-and.md and 20261127T024328Z-ec2-events-sqs-copysnapshot-emits-no-ebs-snapshot.md both claim the 'EBS Snapshot Notification' event is never published at all; the events now DO arrive (both checks get past delivery and past the event/result/snapshot_id/source/cause assertions and fail only on the timestamp format), so this is a different, downstream cause. 20261209T142827Z-ec2-volume-and-snapshot-timestamps-mis-serialized-and.md concerns timestamps in EC2 API response bodies, not the EventBridge event detail payload.

Cause 1 of 1: the `aws.ec2` / 'EBS Snapshot Notification' event detail carries `startTime` and `endTime` as second-precision ISO-8601 instants instead of AWS's millisecond-precision instants.
  AWS: the event detail payload of an EventBridge event is not a Smithy-modelled shape (no member of CreateSnapshot/CopySnapshot describes it), so this is documented/recorded behavior only. AWS's EBS event documentation renders both `detail.startTime` and `detail.endTime` of an 'EBS Snapshot Notification' as an ISO-8601 UTC instant WITH a three-digit millisecond fraction, i.e. matching `^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$` (shape `YYYY-MM-DDTHH:MM:SS.mmmZ`, e.g. the documented `2019-05-24T20:10:19.000Z` — only the shape is the requirement, the instant itself is a per-run value). This holds for every `detail.event` value of this detail-type, including `createSnapshot` and `copySnapshot`, and for both `result` values (`succeeded`, `failed`). It is distinct from the envelope's top-level `time` field, which AWS renders at second precision (`...THH:MM:SSZ`) and which the emulator gets right.
  Emulator: the delivered detail carries the second-precision form with no fraction. The createSnapshot check asserted on `detail.startTime` and got `'2026-12-12T02:39:43Z'`; the copySnapshot/failed check asserted on `detail.startTime` and got `'2026-12-12T02:45:27Z'`. Both runs fail at the first `_ms_stamp(...)` call with `AssertionError: detail.startTime must be an ISO-8601 UTC instant with milliseconds, got '<instant>Z'`, so the sibling `detail.endTime` assertion and the `startTime <= endTime` ordering assertion are never reached (the same serializer produces endTime, so it is affected identically).
  Why: a client that parses these two fields with a format that requires the fractional part — the format AWS documents, and the one a strict ISO-8601-with-millis parser or a generated model binds — raises a parse error on every snapshot notification instead of reading the snapshot's start/end instants. Automation that computes snapshot duration from `endTime - startTime`, or correlates the notification against a millisecond-resolution timeline, silently loses sub-second resolution or fails outright; the event is otherwise correct, so the failure surfaces only in the consumer.
  Fix: the EC2 EBS-snapshot notification emitter that builds the 'EBS Snapshot Notification' detail payload (the createSnapshot and copySnapshot publishers) — its timestamp serializer for the detail-level `startTime`/`endTime` members must render UTC with three-digit millisecond precision, independently of the envelope `time` serializer, which stays at second precision.
  Traces: ec2__events__sqs.events-ec2-lifecycle-ebs-snapshot-notification-carries-snapshot-state (createSnapshot/succeeded), ec2__events__sqs.events-ec2-lifecycle-copy-snapshot-from-missing-source-fails-asynchronously (copySnapshot/failed).

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout. Per-service pass rate: ec2__events__sqs 6/11 (55%), 5 failed — 2 OWNED, 1 ALREADY FILED, and the 2 below.

[mismatch] ec2__events__sqs.events-ec2-lifecycle-ebs-snapshot-notification-carries-snapshot-state
```
File "check_ec2__events__sqs_events_ec2_lifecycle_ebs_snapshot_notification_carries_snapshot_state.py", line 75, in run
begun = _ms_stamp(detail.get("startTime"), "detail.startTime")
File "...", line 91, in _ms_stamp
assert isinstance(raw, str) and _MS_ISO.match(raw), (
AssertionError: detail.startTime must be an ISO-8601 UTC instant with milliseconds, got '2026-12-12T02:39:43Z'
```

[mismatch] ec2__events__sqs.events-ec2-lifecycle-copy-snapshot-from-missing-source-fails-asynchronously
```
File "check_ec2__events__sqs_events_ec2_lifecycle_copy_snapshot_from_missing_source_fails_asynchronously.py", line 119, in run
_ms_stamp(d.get("startTime"), "detail.startTime")
File "...", line 130, in _ms_stamp
assert isinstance(raw, str) and _MS_ISO.match(raw), (
AssertionError: detail.startTime must be an ISO-8601 UTC instant with milliseconds, got '2026-12-12T02:45:27Z'
```

Expected (AWS): `detail.startTime` and `detail.endTime` of an 'EBS Snapshot Notification' match `^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$` — the millisecond fraction is part of the format AWS publishes. The instants themselves are per-run values and not part of the requirement.
Actual (emulator): `'<YYYY-MM-DD>T<HH:MM:SS>Z'` — no `.mmm` fraction. Everything else both checks asserted before that point passed: the events were delivered to the reason-scoped rule's queue, `detail.event` was `createSnapshot`/`copySnapshot`, `detail.result` was `succeeded`/`failed`, `detail.cause` was `''`/`'Source snapshot is not found'`, and `detail.snapshot_id`/`detail.source`/`resources` named the right `arn:aws:ec2::<region>:snapshot|volume/<id>` ARNs. Only the two detail timestamps diverge.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create an SQS queue, allow `events.amazonaws.com` `sqs:SendMessage` on it, and events.PutRule on the default bus with pattern {"source":["aws.ec2"],"detail-type":["EBS Snapshot Notification"],"detail":{"event":["createSnapshot"]}}; events.PutTargets to the queue (FailedEntryCount must be 0).
3. ec2.CreateVolume (1 GiB, gp3) in an available AZ, wait for `available`, then ec2.CreateSnapshot on it and poll DescribeSnapshots until State is `completed`.
4. ReceiveMessage on the queue and read the delivered envelope's `detail`.
   Expected: `detail.startTime` and `detail.endTime` both match `^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$`.
   Actual: both are second-precision, e.g. `2026-12-12T02:39:43Z`.
5. Repeat for the copy path with a rule on {"detail":{"event":["copySnapshot"]}}: snapshot a volume, delete that snapshot, then ec2.CopySnapshot from the deleted source id; wait for the copy to reach State `error` / StateMessage `Source snapshot is not found` and read the copySnapshot/failed notification. Same divergence on `detail.startTime`/`detail.endTime`.
6. Re-replay both check ids listed in trace_ids to confirm.
