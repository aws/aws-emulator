Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent
Issue-Key: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent|run#16|Timeout|with ThreadPoolExecutor(max_workers=12) as pool:
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 9372579ab008292d50358e5dc778dcdefe81ddab

# events__sqs: the four-matcher 1,000-event custom-bus fanout still reaches no verdict — the warm-up never proves all four rules deliver, so the run is cut off at the harness cap

> _Note: this issue was identified against the code base at commit `9372579ab008292d50358e5dc778dcdefe81ddab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
1 net-new root cause, grounded in the one failing check under the `events__sqs` heading that is neither ALREADY FILED nor OWNED (the other seven failures under that heading are all OWNED — by 20261206T102929Z, 20261208T054620Z, 20261027T000839Z, 20261130T211353Z and 20261113T113607Z — and are skipped).

Related open issues that do NOT carry this check's replay key and therefore do not cover it: 20261208T054620Z-events-sqs-2-causes-the-four-matcher-1.md describes this fanout as its Cause 1 and lists this check id in its prose, yet the replay report marks only its sibling (deleted-rule-stops-delivering...) as OWNED by it and leaves this check unowned, so the key that gates it does not bind this check — a fixer closing that issue must re-replay the check id below rather than assume it is covered. 20261204T053205Z-events-sqs-the-1-000-event-custom-bus--r2.md describes the same scenario and also carries no key for it.

Cause 1 of 1: a custom bus carrying four rules, each exercising a different matcher kind over one event shape, never reaches an observable fanout verdict — the run is terminated before any delivery assertion.
  AWS: the wire surface is modelled (Smithy eventbridge: CreateEventBus; PutRule with Name @length 1..64 @pattern ^[\.\-_A-Za-z0-9]+$ and EventPattern @length 0..4096; PutTargets; PutEvents.Entries @length 1..10 with output FailedEntryCount and one Entries[].EventId per accepted entry). The delivery semantics are documented/recorded behavior only: PutEvents takes at most 10 entries per call and answers FailedEntryCount 0 with a non-empty EventId for each accepted entry; delivery to a rule's target is at-least-once with NO ordering guarantee; and a rule receives exactly the events its EventPattern selects. Over one workload on one bus, a `prefix` matcher on a detail string, a `numeric` range matcher on a detail number, a `detail-type` matcher and an `anything-but` matcher on that same detail string must each receive every event its own predicate selects (duplicates legal, drops not) and nothing its predicate rejects; and the `prefix` and `anything-but` rules on the same field value, being complementary by construction, must partition the space exactly — disjoint supports whose union equals the match-everything rule's support.
  Emulator: the check is killed at the harness cap (`Error: Check timed out after 60.0s`) with none of its at-least-once, no-foreign-event, partition or order-independence assertions reached. The check's own budgets for the stage before those assertions are 240 s for the four-queue warm-up and 120 s per queue to drain to two consecutive empty ReceiveMessage calls, so the cutoff means the warm-up never converged: it publishes throwaway events for two field values (one inside and one outside the prefix/anything-but split, which between them must reach all four rules) and requires each of the four queues to prove it received at least one message before any verdict is taken. Hypothesis (the replay output reports only the cutoff, not which poll blocked): at least one of the four rules — most plausibly the `anything-but` or `numeric` matcher, the two this check uniquely exercises on a custom bus — never delivers, so that observable condition never becomes true.
  Why: a client fanning one bus out to several consumers with different matchers cannot establish that each consumer sees exactly its own slice, and the failure mode is silent — a matcher that selects nothing switches a consumer off while PutEvents still answers FailedEntryCount 0 with EventIds, so a topology that drops a whole class of events, or a complementary rule pair that stops partitioning and double-delivers, ships undetected.
  Fix: the EventBridge rule-matching and target-dispatch path for a custom bus — the pattern matchers (`prefix` on a detail string, `numeric` range on a detail number, `detail-type`, `anything-but`) and the per-rule dispatch to an SQS target when one bus holds several rules; dispatch must also converge fast enough for a bounded warm-up to observe one message per queue.
  Traces: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout. Per-service pass rate: events__sqs 104/112 (93%), 8 failed — 7 OWNED, and this one.

[mismatch] events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent
```
Error: Check timed out after 60.0s
```
No assertion in the check body was reached.

Expected (AWS), in order, on one custom bus with four rules (r1 prefix on detail.tenant, r2 numeric >= on detail.n, r3 detail-type match-everything, r4 anything-but on detail.tenant), each with its own SQS target:
  1. a warm-up publish for two tenant values causes all four queues to receive at least one message, after which each drains to two consecutive empty receives;
  2. 1,000 events published in PutEvents batches of 10, every batch answering FailedEntryCount 0, len(Entries) == len(batch) and a non-empty EventId per entry;
  3. per rule: nothing expected is missing, nothing its pattern rejects is present, total received >= number expected (at-least-once permits more, never fewer);
  4. r3's support covers every published event, and r1's and r4's supports are disjoint with their union equal to r3's support.
Actual (emulator): terminated at the 60 s cap with none of 1-4 observed, although the check's own budgets for stage 1 alone are 240 s (warm-up) and 120 s per queue (drain-to-empty) — i.e. stage 1 did not converge. The 60 s value is the harness's cap and the bus/queue/rule names are per-run values; the requirement is the delivery contract in 1-4.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay simparity-behavioral-aws-v1 and re-run events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent (report heading `events__sqs`).
3. events.CreateEventBus(Name=<bus>).
4. Create four SQS queues; on each set a Policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on its ARN, conditioned ArnLike on arn:aws:events:<region>:<account>:rule/<bus>/*.
5. events.PutRule on <bus> four times over the event shape {"detail":{"tenant":...,"n":...,"id":...}}: r1 {"source":[S],"detail":{"tenant":[{"prefix":"t-000"}]}}, r2 {"source":[S],"detail":{"n":[{"numeric":[">=",500]}]}}, r3 {"source":[S],"detail-type":[DT]}, r4 {"source":[S],"detail":{"tenant":[{"anything-but":["t-000"]}]}}; events.PutTargets each to its own queue and assert FailedEntryCount 0.
6. PutEvents two throwaway entries (tenant "t-000" and "t-001") on <bus>, then ReceiveMessage on all four queues.
   Expected: all four queues receive at least one message (r1 and r4 are complementary, so the two tenants together reach every rule). Observe which queue never receives anything — this is where the run blocks.
7. With the warm-up converging, publish 1,000 events in PutEvents batches of 10 and drain all four queues: expect per rule no missing and no foreign ids, total >= expected, and r1/r4 disjoint with union equal to r3's support.
