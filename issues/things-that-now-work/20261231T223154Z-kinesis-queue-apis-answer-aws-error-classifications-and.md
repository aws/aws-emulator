Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-receive-queue-records-queue-arn-pattern-refused
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-receive-queue-records-queue-arn-pattern-refused kinesis-update-queue-records-visibility-queue-arn-pattern-refused kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused acknowledge-dead-letter-queue-records-entry-count-bound acknowledge-dead-letter-records-entry-count-bounds
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.__type
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.message
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.__type
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.message
Issue-Key: kinesis|AcknowledgeDeadLetterQueueRecords|2xx->2xx|$.Failed[*]
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 386005cfd548634f4a25a73217af56bc7255f404

# kinesis queue APIs answer AWS error classifications and messages with emulator wording (4 causes)

## Resolution

* **Cause 3 — fixed.** `queue_arn_reason` (`src/state/arn_format.rs`) now judges the ARN's Region
  segment before the charset and the length of the identifier its resource segment carries, so a
  `QueueARN` that reads as a queue ARN structurally and names another Region than the endpoint
  serves is refused `region must be '<the Region the request reached>'.` whatever identifier it
  carries. Pinned over the whole record surface by
  `tests/all/queue_arn_region_precedence.rs`; fixture
  `kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused` replays clean.
* **Cause 4 — fixed.** The DEAD-LETTER acknowledgement now words every entry whose receipt handle
  it holds no dead-letter record under with the one fixed sentence of that class,
  `The receipt handle is not valid.`, whatever the value is written like and however many entries
  the batch carries — `crate::state::dead_letter_acknowledgement_entry_message`
  (`src/state/queues/refusals.rs`), called from that operation's handler; the four batches that
  word the fault PER VALUE keep `record_entry_failure_message` and their two templates. Pinned by
  `tests/all/dead_letter_acknowledgement_sentence.rs` (written forms × batch counts × positions),
  by the state-level table in `src/state/queues/tests.rs` and by the shared
  `queue_absence_wording::entry_message_on` oracle the other batch suites read; both acknowledge
  fixtures replay clean.
* **Causes 1 and 2 — declined, NOT fixed; their steps still diverge.** The two fixtures record two
  DIFFERENT answers for the same request: `…-queue-arn-pattern-refused#task#6` and `#task#8` send a
  byte-identical body (`{"QueueARN": "arn:aws:kinesis:us-west-2:<account>:stream/<the fixture's own
  stream>", "Limit": 1, "WaitTimeSeconds": 1}`), the same `X-Amz-Target`, the same
  `application/x-amz-json-1.1` content type, the same host and the same signing scope — and task#6
  is recorded as `InvalidArgumentException: Value for parameter QueueARN is invalid. Reason:
  resource must start with 'queue/'.` while task#8 is recorded as the generic
  `ValidationException: 1 validation error detected: Value at 'queueARN' failed to satisfy
  constraint: Member must satisfy regular expression pattern: …`. No deterministic rule answers
  both, and both steps carry this issue's `ReceiveQueueRecords|4xx->4xx|$.__type`/`$.message` keys,
  so those keys diverge under either layering. The layering kept is the one the rest of the corpus
  needs (task#6/#7 of both fixtures, and
  `kinesis-dead-letter-visibility-queue-arn-off-pattern-refused#task#5`, whose off-pattern
  `QueueARN` is recorded as `Reason: account ID must be 12 digits.`). If the corpus is re-recorded
  so one answer stands, this is the single place to change:
  `src/service/queue_parameters.rs::queue_arn_grammar`.

> _Note: this issue was identified against the code base at commit `386005cfd548634f4a25a73217af56bc7255f404`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveQueueRecords

## Description
This issue bundles 4 net-new root causes in the kinesis service, all on the queue / dead-letter-queue APIs, that share ONE fault: the emulator gets the HTTP status right but reports the failure with its OWN classification or its OWN prose instead of AWS's. Causes 1-3 are 400 refusals whose $.__type and/or $.message diverge; cause 4 is a 200 batch response whose per-entry Failed[].ErrorMessage diverges. Each cause is a distinct replay cluster and needs its own fix; ALL FOUR must be closed before this issue is submitted.

Two refusal templates are in play on these operations and must not be swapped: (a) the generic REQUEST-CONSTRAINT layer, which answers __type 'ValidationException' with the framework sentence "<n> validation error detected: Value at '<memberPath>' failed to satisfy constraint: <constraint clause>" — fixed text, whose only variable parts are the lowerCamel member path and the modelled constraint, both read from the model; and (b) the HANDLER's own structural parameter checks, which answer __type 'InvalidArgumentException' with "Value for parameter <MemberName> is invalid. Reason: <reason clause>." — fixed text, whose variable parts are the input member's name and the reason clause for the structural rule that failed.

Note on existing issues (the replay reports owned_by EMPTY for all four clusters below, so none of them is owned): the RESOLVED issue 20261230T015853Z-kinesis-request-constraint-refusals-use-the-wrong-error.md describes causes 1 and 2 and even carries kinesis-receive-queue-records-queue-arn-pattern-refused#task#8 as its pointer, yet both clusters STILL diverge byte-for-byte against this checkout — a resolved issue does not cover a still-failing step, so they are re-filed here. The OPEN issue 20261230T203927Z-kinesis-batch-receipt-handle-failure-entries-carry-emulator.md covers the same ErrorMessage wording as cause 4 on other clusters and operations (it owns thirteen other clusters in this replay), but it does NOT own cause 4's cluster: the replay reports owned_by: [] for acknowledge-dead-letter-queue-records-entry-count-bound#task#5, which is a different AcknowledgeDeadLetterQueueRecords branch (the non-interpolating one, reached on the entry-count-bound path) than that issue's Cause 1, so it is filed here and must be closed on its own.

Cause 1 of 4: ReceiveQueueRecords refuses a QueueARN that violates the MODELLED @pattern with the handler's parameter template instead of the request-constraint layer.
  AWS:      400, __type 'ValidationException', message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+". Fixed text is "1 validation error detected: Value at '" + "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; the variable parts are the lowerCamel member path ('queueARN') and the modelled pattern with its ^/$ anchors stripped — both read from the model, never from the request. Smithy (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): ReceiveQueueRecords.QueueARN required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+$; the operation's modelled errors are AccessDenied/InternalFailure/InvalidArgument/KMS*/ResourceNotFound/Throttling — ValidationException is deliberately NOT among them because it belongs to the constraint layer that runs BEFORE the handler. The message text itself is recorded behavior only.
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'." — the handler's structural-ARN template, for an input the constraint pass should have refused before the handler ran.
  Why:      $.__type is the field clients branch on. A client expecting the generic ValidationException for a member that breaks a modelled constraint (botocore's error factory, typed Java/Go exceptions) finds no matching branch and falls through to an unknown-error path; the message also names neither the member path nor the pattern that was broken, so the caller cannot see which constraint failed.
  Fix:      the ownership boundary between the generic request-constraint pass and ReceiveQueueRecords' handler-side ARN parsing: an input failing the modelled @pattern must be refused by the constraint pass first. The handler's own structural rules (steps task#6/task#7 of the same fixture) must KEEP answering InvalidArgumentException, so distinguish the two layers rather than swapping templates.
  Traces:   kinesis-receive-queue-records-queue-arn-pattern-refused#task#8 (cluster of 2, also #task#9).

Cause 2 of 4: UpdateQueueRecordsVisibility refuses the same @pattern-violating QueueARN in the same wrong family.
  AWS:      400, __type 'ValidationException', the same generic constraint sentence with member path 'queueARN' and the same modelled pattern. Smithy: UpdateQueueRecordsVisibility.QueueARN required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+$; Entries required, @length 1..10; modelled errors AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling, again without ValidationException. Message text: recorded behavior only.
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."
  Why:      same as cause 1 — a batching client's per-request error handling has no branch for the wrong error family, and the refusal no longer identifies the rejected member path.
  Fix:      the same constraint-pass / handler boundary for UpdateQueueRecordsVisibility; its handler-owned structural refusals at task#6/task#7 must stay InvalidArgumentException.
  Traces:   kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#8 (cluster of 2, also #task#9).

Cause 3 of 4: ReceiveQueueRecords' handler-side ARN parse reports the wrong reason clause — it judges the queue-name characters before the ARN's region segment.
  AWS:      400, __type 'InvalidArgumentException' (modelled on ReceiveQueueRecords, client error, httpError 400 defaulted), message "Value for parameter QueueARN is invalid. Reason: region must be '<region>'." The fixed text is "Value for parameter QueueARN is invalid. Reason: region must be '" + "'."; the variable parts are the input member's name (QueueARN) and the region the endpoint serves, taken from the emulator's own configured region — never from the request. So for a structurally parseable kinesis queue ARN whose region segment is not the endpoint's region, the REGION rule is the one AWS reports, ahead of any rule about the queue name's characters. Message text: recorded behavior only.
  Emulator: 400, __type 'InvalidArgumentException' (correct), message "Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters." — a different structural rule is reported for the same ARN, so the reason clause names a defect the ARN does not have while the one it does have (the wrong region) goes unmentioned.
  Why:      the reason clause is the only part of this refusal that tells a caller WHAT to fix. A client told its queue name has invalid characters will rewrite a perfectly valid name and keep getting refused, because the actual fault is the ARN's region segment; cross-region misconfiguration — the common real cause — becomes undiagnosable.
  Fix:      the ReceiveQueueRecords handler's QueueARN structural validation: order the ARN-segment checks so the region segment is judged before the resource/queue-name characters, and emit the region reason clause for a region mismatch.
  Traces:   kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused#task#6.

Cause 4 of 4: AcknowledgeDeadLetterQueueRecords' entry-count-bound path words the per-entry Failed ErrorMessage itself.
  AWS:      200, and every entry naming a receipt handle the service never issued comes back in the output's Failed list as {ReceiptHandle: <the handle submitted>, ErrorCode: 'InvalidArgumentException', ErrorMessage: 'The receipt handle is not valid.'}. The ErrorMessage is the complete FIXED sentence for this error class — it has no variable parts, because the offending handle is identified by the entry's own ReceiptHandle member rather than interpolated into the text. Smithy: AcknowledgeDeadLetterQueueRecords.QueueARN required @length 1..2048 @pattern ^arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+$, Entries required @length 1..10; output.Successful and output.Failed both required; AcknowledgeDeadLetterQueueRecordsErrorEntry {ReceiptHandle required, ErrorCode required — documented as one of ResourceNotFoundException, InvalidArgumentException, ThrottlingException, InternalFailureException —, ErrorMessage "A description of the cause of the failure"}. The model does not pin the wording, so the sentence is recorded behavior only.
  Emulator: 200 with all ten entries present and correctly keyed, ErrorCode 'InvalidArgumentException' correct, but each ErrorMessage reads 'The input receipt handle is invalid.' — the emulator's own sentence.
  Why:      a client that keys on, logs or aggregates AWS's documented sentence for the unissued/expired-handle class never sees it from this operation, so message-based branching and log aggregation on the ordinary dead-letter acknowledge failure path break even though the status and ErrorCode look right.
  Fix:      the AcknowledgeDeadLetterQueueRecords handler's per-entry receipt-handle validation, on the branch reached when Entries is at its @length bound, where the Failed error entry is constructed — emit the fixed sentence and leave the handle to the entry's ReceiptHandle member.
  Traces:   acknowledge-dead-letter-queue-records-entry-count-bound#task#5 (cluster of 2, also acknowledge-dead-letter-records-entry-count-bounds#task#5).

## Evidence
Replay of trace set simparity-wire-aws-v1 against this checkout: 137 fixtures, 1093 steps, 1065 passed, 28 mismatched, 0 errored, 0 blocked, score 97.4%, emulator_up true, bootstrap_signal false, divergence_count 17. All four clusters below report verdict=mismatch with stub_path EMPTY and owned_by EMPTY (the other thirteen clusters in this replay are owned by open issues and are not re-filed).

Cause 1 — fixture kinesis-receive-queue-records-queue-arn-pattern-refused, step task#8, divergence_key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.__type,$.message, affected_count 2 (also #task#9), expected_status 400 == actual_status 400:
  $.__type  expected 'ValidationException', got 'InvalidArgumentException'
  $.message expected "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"
            got      "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."

Cause 2 — fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused, step task#8, divergence_key service=kinesis|UpdateQueueRecordsVisibility|status=400->400|keys=$.__type,$.message, affected_count 2 (also #task#9), expected_status 400 == actual_status 400: the identical expected/actual pair on UpdateQueueRecordsVisibility.

Cause 3 — fixture kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused, step task#6, divergence_key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.message, affected_count 1, expected_status 400 == actual_status 400 and $.__type matching ('InvalidArgumentException'):
  $.message expected "Value for parameter QueueARN is invalid. Reason: region must be 'us-west-2'."
            got      "Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters."
  (us-west-2 is the region this recording's endpoint serves — it is the clause's variable part; "Value for parameter QueueARN is invalid. Reason: region must be '...'." is the fixed text.)

Cause 4 — fixture acknowledge-dead-letter-queue-records-entry-count-bound, step task#5, divergence_key service=kinesis|AcknowledgeDeadLetterQueueRecords|status=200->200|keys=$.Failed[0]..$.Failed[9], affected_count 2 (also acknowledge-dead-letter-records-entry-count-bounds#task#5), expected_status 200 == actual_status 200:
  expected $.Failed[0..9] = {'ReceiptHandle': 'never-issued-handle-0N', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle is not valid.'}
  got      $.Failed[0..9] = {'ReceiptHandle': 'never-issued-handle-0N', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The input receipt handle is invalid.'}
  (the handle values are this recording's; the requirement is the fixed ErrorMessage sentence plus the echoed ReceiptHandle, whatever handles the request carried.)

Model evidence: smithy_query query=operation operation=ReceiveQueueRecords,UpdateQueueRecordsVisibility,AcknowledgeDeadLetterQueueRecords, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json — QueueARN is required on all three with @length 1..2048 and @pattern ^arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+$; Entries is required @length 1..10 on the two batch operations, whose outputs carry required Successful and Failed lists; InvalidArgumentException is modelled on all three (client error, httpError 400 defaulted) while ValidationException is on none of their error lists, confirming it is the request-constraint layer's error and not the handler's.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and look for the four clusters with owned_by: [].
3. Cause 1: call ReceiveQueueRecords with a QueueARN that violates the modelled @pattern (an ARN whose resource segment is not 'queue/<name>'). Expect 400 with __type 'ValidationException' and "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"; observe __type 'InvalidArgumentException' with the handler's parameter template. Equivalently replay fixture kinesis-receive-queue-records-queue-arn-pattern-refused steps task#8 and task#9.
4. Cause 2: repeat against UpdateQueueRecordsVisibility with one Entries element and the same @pattern-violating QueueARN; replay fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused steps task#8 and task#9.
5. Regression guard for causes 1 and 2: steps task#6/task#7 of those SAME two fixtures must STILL answer __type 'InvalidArgumentException' with the "Value for parameter QueueARN is invalid. Reason: ..." template (handler-owned structural rules), so re-check both step pairs after the change.
6. Cause 3: call ReceiveQueueRecords with a structurally parseable kinesis queue ARN whose region segment is not the region the endpoint serves. Expect 400 / InvalidArgumentException / "Value for parameter QueueARN is invalid. Reason: region must be '<the endpoint's region>'."; observe the reason clause "queue name contains invalid characters." instead. Replay fixture kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused step task#6.
7. Cause 4: call AcknowledgeDeadLetterQueueRecords against a known queue ARN with Entries at its @length bound, every entry naming a receipt handle that was never issued. The response is 200; read every $.Failed[*].ErrorMessage: AWS says 'The receipt handle is not valid.', the emulator says 'The input receipt handle is invalid.'. Replay fixture acknowledge-dead-letter-queue-records-entry-count-bound step task#5 (and acknowledge-dead-letter-records-entry-count-bounds#task#5).
8. The fix is confirmed only when all four fixture steps above (plus the cluster members named in Evidence and the task#6/task#7 regression guards) replay clean.
