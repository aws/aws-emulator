Issue-Source: trace-sweep-divergence
Issue-Trace: create-pipe-ecs-placement-strategy-field-length-bounds
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-pipe-ecs-placement-strategy-field-length-bounds pipes-create-pipe-batch-depends-on-count-bound pipes-create-pipe-ecs-ephemeral-storage-limit pipes-create-pipe-ecs-security-group-length-bound pipes-create-pipe-ecs-target-reference-id-length-bound pipes-create-pipe-ecs-task-definition-arn-length-bound pipes-ecs-target-capacity-provider-name-length-bound pipes-ecs-target-placement-expression-length-bound pipes-ecs-target-placement-strategy-count-bound pipes-create-pipe-kafka-sasl-scram-256-secret-arn-grammar pipes-create-pipe-kafka-sasl-scram-512-secret-arn-length-bound
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes|DescribePipe|2xx->2xx|$.SourceParameters.SqsQueueParameters.BatchSize
Issue-Key: pipes|CreatePipe|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: acdeed173f5f211f891c7e655710c09d3bcdb704

# pipes: 2 net-new causes — DescribePipe reports a constant SQS BatchSize and CreatePipe's ValidationException clause list is mis-ordered

> _Note: this issue was identified against the code base at commit `acdeed173f5f211f891c7e655710c09d3bcdb704`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePipe

## Description
This issue carries 2 root causes in the pipes service, both found by replaying the wire corpus (simparity-wire-aws-v1) against the emulator built from this checkout. Both must be closed before submitting; re-replay the fixture/step named under each cause plus the members of its cluster.

Cause 1 of 2: DescribePipe does not round-trip SourceParameters.SqsQueueParameters.BatchSize as CreatePipe received it — it reports a constant 10 instead. Fixture create-pipe-ecs-placement-strategy-field-length-bounds, step task#10 (representative; 9 steps in the cluster).

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) — PipeSourceSqsQueueParameters$BatchSize targets LimitMax10000, an integer with @range min 1 / max 10000, documented "The maximum number of records to include in each batch." The member carries NO @default trait, so the service stores exactly the value the caller supplied on CreatePipe and DescribePipe (HTTP 200, output member SourceParameters -> PipeSourceParameters) projects that stored value back verbatim. The recordings show CreatePipe called with SourceParameters.SqsQueueParameters.BatchSize and a subsequent DescribePipe 200 whose body reports that same value. The requirement is the round-trip itself: ANY in-range BatchSize a pipe was created with must read back unchanged, and no value may be substituted for a member the model gives no default.

Emulator: DescribePipe answers HTTP 200 (the status matches) but the body reports $.SourceParameters.SqsQueueParameters.BatchSize = 10 for a pipe created with BatchSize = 1 — a value independent of both the request and the pipe's stored state. Replay detail: "$.SourceParameters.SqsQueueParameters.BatchSize: value_mismatch (expected 1, got 10)", divergence key service=pipes|DescribePipe|status=200->200|keys=$.SourceParameters.SqsQueueParameters.BatchSize. It reproduces on 9 steps across 9 distinct fixtures, every one of them a pipe whose SQS source was created with BatchSize = 1.

Why: a client that configures the source batch size and then reads the pipe back — a console refresh, a CloudFormation/Terraform drift read, any create-then-describe assertion — sees a batch size it never requested. Infrastructure tools treat DescribePipe as the authoritative current state, so they report permanent spurious drift or try to "correct" the configuration on every apply. A pipe deliberately built for single-record delivery reports (and is assumed to poll with) ten-record batches, changing downstream batch handling, ordering assumptions and per-batch failure blast radius.

Fix: the CreatePipe handler's persistence of SourceParameters (the SqsQueueParameters branch) together with the describe-path projection of stored source parameters — the effective-batch-size reporting path named by the related pipes issues (crate::state::SourceTypeMember::report_effective_batch_size and the SqsQueueParameters branch of the create/update source-parameter writers under services/service-com-amazonaws-pipes-pipes/src/ops/) must carry the supplied value and must not substitute a constant. NOTE: this is a REGRESSION — the resolved issue 20261226T212535Z-pipes-describepipe-reports-a-hardcoded-sqs-source-batchsize.md describes exactly this cluster and is marked fixed, yet the divergence reproduces at the current commit on one MORE step than before (9 vs 8). A resolved issue does not cover a reproducing failure, so it is re-filed here. The still-open 20261229T051539Z-pipes-updatepipe-drops-the-stored-source-batchsize-when.md covers the same constant 10 on the UPDATE path and does not cover the CreatePipe-then-describe path; the fixes are likely the same reporting path and should be made together.

Traces: create-pipe-ecs-placement-strategy-field-length-bounds#task#10 (representative); also pipes-create-pipe-batch-depends-on-count-bound#task#5, pipes-create-pipe-ecs-ephemeral-storage-limit#task#9, pipes-create-pipe-ecs-security-group-length-bound#task#6, pipes-create-pipe-ecs-target-reference-id-length-bound#task#7, pipes-create-pipe-ecs-task-definition-arn-length-bound#task#6, pipes-ecs-target-capacity-provider-name-length-bound#task#11, pipes-ecs-target-placement-expression-length-bound#task#7, pipes-ecs-target-placement-strategy-count-bound#task#11.

Cause 2 of 2: CreatePipe's 400 ValidationException reports the right set of constraint violations in the WRONG order inside its bracketed clause list. Fixture pipes-create-pipe-kafka-sasl-scram-256-secret-arn-grammar, step task#7 (representative; 2 steps in the cluster, the other being pipes-create-pipe-kafka-sasl-scram-512-secret-arn-length-bound#task#7).

AWS: recorded behavior only — the pipes model declares ValidationException (httpError 400) on CreatePipe but does not specify the text of its message; the wire recording is the requirement. The recorded response is HTTP 400 with $.message = "[numeric instance is lower than the required minimum (minimum: 1, found: 0), instance failed to match exactly one schema (matched 0 out of 4)]". The fixed text of this error class is the bracketed, comma-separated list of JSON-schema violation clauses, each clause's own fixed wording ("numeric instance is lower than the required minimum (minimum: N, found: N)", "instance failed to match exactly one schema (matched N out of N)") and, critically, the ORDER of the clauses: the member-level numeric @range violation is reported BEFORE the union-level "matched exactly one schema" clause. The variable parts are taken from the request and the model: the minimum and the found value come from the violated @range member (here LimitMax10000, @range min 1, sent as 0) and the "out of 4" count is the number of variants of the union the request failed to satisfy (SelfManagedKafkaAccessConfigurationCredentials has exactly 4 members: BasicAuth, SaslScram512Auth, SaslScram256Auth, ClientCertificateTlsAuth). Hypothesis: AWS emits the clauses ordered by the position of the violating instance in the request document, so a member-level violation precedes the enclosing union-level one; nothing in the model or the recording states the rule, only the resulting order.

Emulator: CreatePipe answers HTTP 400 with the same two clauses in the opposite order — $.message = "[instance failed to match exactly one schema (matched 0 out of 4), numeric instance is lower than the required minimum (minimum: 1, found: 0)]". Status and error class match; only the clause sequence diverges. Replay detail: "$.message: value_mismatch (expected '[numeric instance is lower than the required minimum (minimum: 1, found: 0), instance failed to match exactly one schema (matched 0 out of 4)]', got '[instance failed to match exactly one schema (matched 0 out of 4), numeric instance is lower than the required minimum (minimum: 1, found: 0)]')", divergence key service=pipes|CreatePipe|status=400->400|keys=$.message.

Why: the message is part of the error contract. Clients, SDK test suites and support tooling that assert on, parse or diff the refusal text get a message AWS never emits, so a caller cannot reliably read the first (most specific) violation out of the list, and recorded-vs-live comparisons of the same bad request do not match.

Fix: the CreatePipe input-validation aggregation that builds the ValidationException clause list (the pipes request-validation layer that walks the input shape and collects @range and union violations, under services/service-com-amazonaws-pipes-pipes/src/) — the collected clauses must be emitted member-level-violation-first, i.e. in the order the recorded responses show, rather than in the order the union check happens to run. The open issue 20261230T161633Z-pipes-tag-write-validation-refusals-omit-the-message.md concerns the tag-write refusal ENVELOPE and does not cover the ordering of CreatePipe's clause list.

Traces: pipes-create-pipe-kafka-sasl-scram-256-secret-arn-grammar#task#7 (representative); also pipes-create-pipe-kafka-sasl-scram-512-secret-arn-length-bound#task#7.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health answered 200 and the data listener accepts), 76 fixtures replayed, 1017 steps, 1006 passed, 11 mismatched, 0 errored, 0 blocked, score 98.9%, divergence_count 2, bootstrap_signal false — the pipes control plane was serving throughout (CreatePipe and DescribePipe both answered, with matching HTTP status on every diverging step).

Cause 1 — cluster service=pipes|DescribePipe|status=200->200|keys=$.SourceParameters.SqsQueueParameters.BatchSize
  verdict: mismatch; expected_status 200; actual_status 200
  detail: "$.SourceParameters.SqsQueueParameters.BatchSize: value_mismatch (expected 1, got 10)"
  Expected (recorded AWS DescribePipe body): SourceParameters.SqsQueueParameters.BatchSize = 1, the value passed to CreatePipe.
  Actual (emulator DescribePipe body): SourceParameters.SqsQueueParameters.BatchSize = 10, a constant unrelated to the request or the stored pipe.
  Representative: fixture create-pipe-ecs-placement-strategy-field-length-bounds, step task#10. affected_count 9: create-pipe-ecs-placement-strategy-field-length-bounds#task#10, pipes-create-pipe-batch-depends-on-count-bound#task#5, pipes-create-pipe-ecs-ephemeral-storage-limit#task#9, pipes-create-pipe-ecs-security-group-length-bound#task#6, pipes-create-pipe-ecs-target-reference-id-length-bound#task#7, pipes-create-pipe-ecs-task-definition-arn-length-bound#task#6, pipes-ecs-target-capacity-provider-name-length-bound#task#11, pipes-ecs-target-placement-expression-length-bound#task#7, pipes-ecs-target-placement-strategy-count-bound#task#11. stub_path empty, owned_by empty.
  Model reference: PipeSourceSqsQueueParameters$BatchSize -> LimitMax10000 (integer, @range 1..10000, no @default). Regression of fixed issue 20261226T212535Z (same divergence key, now 9 steps instead of 8).

Cause 2 — cluster service=pipes|CreatePipe|status=400->400|keys=$.message
  verdict: mismatch; expected_status 400; actual_status 400
  detail: "$.message: value_mismatch (expected '[numeric instance is lower than the required minimum (minimum: 1, found: 0), instance failed to match exactly one schema (matched 0 out of 4)]', got '[instance failed to match exactly one schema (matched 0 out of 4), numeric instance is lower than the required minimum (minimum: 1, found: 0)]')"
  Expected message (AWS, 400 ValidationException): "[numeric instance is lower than the required minimum (minimum: 1, found: 0), instance failed to match exactly one schema (matched 0 out of 4)]" — fixed text: the bracket-wrapped comma-separated clause list and each clause's wording; values from the request/model: the @range minimum (1) and the value sent (0), and the union variant count (4, the members of SelfManagedKafkaAccessConfigurationCredentials).
  Actual message (emulator, 400): the same two clauses with the union clause first.
  Representative: fixture pipes-create-pipe-kafka-sasl-scram-256-secret-arn-grammar, step task#7. affected_count 2, the other being pipes-create-pipe-kafka-sasl-scram-512-secret-arn-length-bound#task#7. stub_path empty, owned_by empty.

Generated pipe/queue/role names, ARNs, request ids and timestamps differ every run and are examples only; the constant 10 and the clause order do not — neither tracks the request.

## Steps to Reproduce
1. Clone the repository and boot the emulator built from this checkout, then replay the wire corpus (simparity-wire-aws-v1).

Cause 1 (DescribePipe BatchSize):
2. Replay fixture create-pipe-ecs-placement-strategy-field-length-bounds and stop at step task#10; the fixture earlier calls CreatePipe with SourceParameters.SqsQueueParameters.BatchSize = 1.
3. Equivalently by hand: CreatePipe(Name, RoleArn, Source=<sqs queue arn>, Target=<target arn>, SourceParameters={"SqsQueueParameters":{"BatchSize":1}}), then GET /v1/pipes/<Name> (DescribePipe).
4. Observe the HTTP 200 body: $.SourceParameters.SqsQueueParameters.BatchSize is 10, while the recorded AWS response for the same request is 1 — this is the defect.
5. Repeat with other in-range batch sizes (e.g. 5, 7000) to confirm the reported value does not track the request, i.e. it is a substituted constant.
6. The same mismatch reproduces at pipes-create-pipe-batch-depends-on-count-bound#task#5, pipes-create-pipe-ecs-ephemeral-storage-limit#task#9, pipes-create-pipe-ecs-security-group-length-bound#task#6, pipes-create-pipe-ecs-target-reference-id-length-bound#task#7, pipes-create-pipe-ecs-task-definition-arn-length-bound#task#6, pipes-ecs-target-capacity-provider-name-length-bound#task#11, pipes-ecs-target-placement-expression-length-bound#task#7 and pipes-ecs-target-placement-strategy-count-bound#task#11.

Cause 2 (CreatePipe ValidationException clause order):
7. Replay fixture pipes-create-pipe-kafka-sasl-scram-256-secret-arn-grammar and stop at step task#7.
8. Equivalently by hand: CreatePipe with a self-managed Kafka source whose SourceParameters carry (a) a Credentials union value satisfying none of the union's 4 variants (e.g. a SaslScram256Auth ARN that breaks SecretManagerArn's @pattern) and (b) an integer member whose @range minimum is 1 sent as 0.
9. Observe the HTTP 400 ValidationException body: $.message is "[instance failed to match exactly one schema (matched 0 out of 4), numeric instance is lower than the required minimum (minimum: 1, found: 0)]", while the recorded AWS response lists the numeric clause FIRST.
10. Repeat at pipes-create-pipe-kafka-sasl-scram-512-secret-arn-length-bound#task#7 (SaslScram512Auth, length bound) to confirm the order is independent of which union variant and which bound were violated.
11. After fixing, re-replay create-pipe-ecs-placement-strategy-field-length-bounds#task#10 and pipes-create-pipe-kafka-sasl-scram-256-secret-arn-grammar#task#7 plus the other cluster members listed above; the corpus must reach 1017/1017.
