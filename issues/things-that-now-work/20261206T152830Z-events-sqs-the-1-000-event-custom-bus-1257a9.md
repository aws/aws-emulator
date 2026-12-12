Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent
Issue-Key: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent|run#16|Timeout|with ThreadPoolExecutor(max_workers=12) as pool:
Issue-Commit: 79242e49dfeb1303cb0edfb71a31c1b32f9c23f7

# events__sqs: the 1,000-event custom-bus fanout across four pattern matchers reaches no verdict — the four-queue warm-up/drain never converges and the check is cut off at the harness cap

> _Note: this issue was identified against the code base at commit `79242e49dfeb1303cb0edfb71a31c1b32f9c23f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause under the service heading events__sqs.

Cause 1 of 1: a custom event bus with four rules whose patterns use four different matcher kinds over the same events never reaches an observable fanout verdict — the check is terminated at the harness cap (Error: Check timed out after 60.0s) with none of its at-least-once, no-foreign-event, partition or order-independence claims reported.

AWS: recorded/documented behavior only for the delivery semantics; the wire surface is modeled (Smithy eventbridge CreateEventBus, PutRule with EventPattern, PutTargets, PutEvents whose response carries Entries[].EventId per entry and FailedEntryCount). AWS's documented guarantees are: PutEvents accepts up to 10 entries per call and reports FailedEntryCount 0 with one EventId per accepted entry; delivery to a rule's target is AT-LEAST-ONCE with NO ordering guarantee; and a rule delivers exactly the events its EventPattern matches. Over one workload of 1,000 events on one bus, four rules using a prefix matcher on detail.tenant, a numeric-range matcher on detail.n, a detail-type matcher and an anything-but matcher must therefore each receive every event its own predicate selects (drops are illegal, duplicates are legal), no event its predicate rejects, and the prefix and anything-but rules on the same tenant value must partition the event set exactly — their supports are disjoint and their union equals the match-everything rule's support.

Emulator: the check is terminated at the 60 s harness cap with no assertion reported. Hypothesis (the replay output reports only the cutoff, not which poll was blocked): the warm-up stage is where it is blocked — before publishing the workload the check publishes throwaway events for two tenants and requires each of the four queues to prove it received at least one, on a 240 s budget, then drains each queue to two consecutive empty ReceiveMessage calls on a 120 s budget; if any one of the four rules never delivers (the anything-but or numeric-range matcher being the most likely, as those are the matchers this check uniquely exercises here), that warm-up never converges. The fanout assertions that follow are consequently unreported.

Why: a client that fans one bus out to several consumers with different pattern matchers cannot establish against this emulator that each consumer sees exactly its own slice. A rule whose matcher silently matches nothing turns a consumer off without any error — FailedEntryCount stays 0 and PutEvents still returns EventIds — so a fanout topology that drops a whole tenant class, or a complementary pair of rules that no longer partitions the space and double-delivers, ships undetected.

Fix: the EventBridge rule-matching and target-dispatch path for a custom bus — in particular the pattern matchers this check exercises (prefix on a detail string, numeric range on a detail number, detail-type, anything-but) and the per-rule dispatch to an SQS target under a multi-rule bus — and whatever in that path leaves one of the four queues never receiving its warm-up event.

Traces: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent.

## Evidence
Replay verdict: [mismatch] events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent — `Error: Check timed out after 60.0s`. No assertion in the check body was reached.

Expected (AWS), in order, on one custom bus with four rules (r1 prefix tenant "t-000", r2 numeric range on detail.n, r3 detail-type match-everything, r4 anything-but tenant "t-000"), each with its own SQS target:
  1. a warm-up publish for two tenants causes all four queues to receive at least one message, after which each drains to two consecutive empty receives;
  2. 1,000 events published in PutEvents batches of 10, every batch answering FailedEntryCount 0 with len(Entries) == len(batch) and a non-empty EventId per entry;
  3. for each rule: no expected event is missing from what it received, no event its pattern rejects is present, and the total received is >= the number of expected events (at-least-once permits more, never fewer);
  4. r3's support covers all 1,000 events; r1's and r4's supports are disjoint and their union equals r3's support.

Actual (emulator): the check is terminated at the 60 s cap with none of 1-4 observed. Its own internal budgets are 240 s for the four-queue warm-up and 120 s per queue for the drain-to-empty, so it reports only the cutoff; the warm-up convergence is where it is blocked.

## Steps to Reproduce
1. events.CreateEventBus(Name=<bus>).
2. Create four SQS queues, each with a Policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on its ARN conditioned on the bus ARN.
3. events.PutRule on <bus> four times, one per matcher kind over the same event shape {"detail":{"tenant":...,"n":...,"id":...}}: r1 {"detail":{"tenant":[{"prefix":"t-000"}]}}, r2 a numeric range on detail.n, r3 a detail-type match, r4 {"detail":{"tenant":[{"anything-but":"t-000"}]}}; events.PutTargets each to its own queue, asserting FailedEntryCount 0.
4. PutEvents two throwaway entries (tenant "t-000" and "t-001") on <bus> and ReceiveMessage on all four queues. Observe that at least one of the four queues never receives anything — expected all four to receive a warm-up event (r1 and r4 are complementary, so the two tenants together reach all four). This is where the check hangs.
5. Then publish 1,000 events in PutEvents batches of 10 and drain all four queues concurrently: expect per rule no missing and no foreign ids, total >= expected, r1 and r4 disjoint with union equal to r3's support.

## Resolution

Cause 1 is VERIFIED SERVED, and the stage this report names as the blocking one — step 4, the
four-queue warm-up barrier — now has a suite of its own.

The whole recorded scenario was driven against the emulator a customer STARTS (the built binary,
its own TLS data port, every call signed), in the recorded check's own shape: the custom bus, four
subscriber queues each granted `sqs:SendMessage` for the rules of that bus under an `ArnLike`
`aws:SourceArn` condition, the four rules (`prefix` on `detail.tenant`, a `numeric` range on
`detail.n`, a `detail-type` value list, `anything-but` on `detail.tenant`) with one queue target
each, the two-tenant barrier, a drain of each queue to two consecutive empty receives, 1,000 events
published in 100 requests of ten entries from twelve clients at once, and a final drain by twelve
workers to eight consecutive empty receives — every receive naming the `WaitTimeSeconds` 2 long
poll the recorded consumer uses. Its timeline, from the first call:

* the binary is serving in 0.4 s; the bus, the four queues and their policies, and the four rules
  and targets are seventeen calls in 0.18 s;
* the barrier confirms on the FIRST round, in 0.08 s: all four queues yield a message — the
  `anything-but` rule's queue included, for the `t-001` entry, and the `numeric` rule's for both;
* 1,000 events in 100 `PutEvents` requests from twelve clients: 1.15 s, every request answering
  `FailedEntryCount` 0 with ten `Entries`, each carrying a distinct `EventId`;
* what the four queues then hand over: 50, 500, 1,000 and 950 messages — exactly the events each
  pattern selects, each exactly once, nothing missing and nothing foreign; the `prefix` and
  `anything-but` sets are disjoint and their union is precisely the match-everything set.

The run reaches that verdict in 37.5 s end to end, of which 32.0 s is empty long polls the CLIENT
asks for: four queues x two empty two-second receives in the drain after the barrier (16.0 s), plus
eight consecutive empty two-second receives per drain worker (16.0 s). Everything the emulator does
for the scenario — barrier, publication and the hand-over of all 2,500 messages together — is under
5.5 s of that. An empty receive naming a two-second wait is answered in 2.006 s, which is the bound
Amazon SQS documents ("Amazon SQS sends an empty response only if the polling wait time expires"),
and a look at a queue that already holds its messages is answered at once with up to the ten it
asked for ("if a message is available, the call returns sooner than `WaitTimeSeconds`") — which is
why 2,500 messages cost 2.2 s rather than one wait each. So the hypothesis in the report above (one
of the four rules never delivering, the `anything-but` or `numeric` matcher being the most likely)
is not what the cutoff is: every one of the four delivers, on the first round.

What is new here rather than only measured: step 4 is now pinned by
`services/service-com-amazonaws-eventbridge-awsevents/tests/all/fan_out_warm_up_barrier.rs`. One
`PutEvents` request carrying the value inside the complementary split and the value outside it must
confirm the queue target of every one of the four matcher families, each handed exactly the entries
its own pattern selects and nothing else, with nothing left on a second look. No sibling suite made
that observation: `tests/all/bulk_fan_out.rs` reads the SETS the four rules received over a
thousand-event workload, `tests/all/bulk_profile.rs` is about what ONE queue receives when a request
hands it more messages than a batched send carries, and
`core/router/tests/all/events_custom_bus_fan_out_drained_by_long_polling_subscribers.rs` is about
what a WATCHING consumer sees. A rule whose matcher silently selected nothing, or deliveries made
only on some later call, now fail that suite rather than being invisible.

Siblings answered by the same measurements: `20261204T053205Z-events-sqs-the-1-000-event-custom-bus--r2.md`
(no replay key) and `20261208T054620Z-events-sqs-2-causes-the-four-matcher-1.md` (cause 1), which
describe this same scenario and carry the same `anything-but` hypothesis.

