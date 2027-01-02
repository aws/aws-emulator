Issue-Source: trace-sweep-divergence
Issue-Trace: dsql-cluster-subresource-guards
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dsql-cluster-subresource-guards
Issue-Shape-Id: com.amazonaws.dsql#DSQL
Issue-Key: dsql|TagResource|4xx->4xx|$.message
Issue-Key: dsql|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.dsql#DSQL
Issue-Trace-Services: com.amazonaws.dsql#DSQL
Issue-Commit: 116423c73b70e2efa1dc6c093a962f128cca2d83

# dsql TagResource refuses an out-of-character-set tag key with the generic constraint-walk envelope instead of Aurora DSQL's fixed tag-character sentence

> _Note: this issue was identified against the code base at commit `116423c73b70e2efa1dc6c093a962f128cca2d83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Cause 1 of 1: TagResource — a tag KEY carrying a character outside the set TagKey's pattern admits is refused with the right status but an emulator-authored message, and the reply's error-type header does not match the recorded one either.

AWS: Smithy (services/service-com-amazonaws-dsql-dsql/smithy-model/com-amazonaws-dsql-dsql.json; smithy_query query="operation" operation="TagResource" and query="shape" shape="TagMap,TagKey,TagValue"): POST /tags/{resourceArn}; input member tags targets TagMap (@length 0..200) whose key targets TagKey (@length 1..128, @pattern "^[a-zA-Z0-9_.:/=+\\-@ ]*$") and whose value targets TagValue (@length 0..256, same pattern); the operation models ValidationException with @httpError 400. The model states the character set but not the sentence, so for the wording this is recorded behavior only: the recording answers HTTP 400 with the message "Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @". That message is ENTIRELY fixed text for this error class — it names no member, echoes no key, no value and no limit, and it ends by enumerating the special characters the shapes' pattern admits; there is no variable part at all, so nothing of the request appears in it. The recorded reply's x-amzn-errortype header is reported by the replay as a shaped (not literally asserted) value that the emulator's literal 'ValidationException' does not match, i.e. the recorded error-type for this class is not the one the emulator sends. Hypothesis: Aurora DSQL answers caller-supplied tag TEXT that leaves the tag character set from its REST tagging frontend with a non-modelled code, the way this crate already concedes for one neighbouring class (services/service-com-amazonaws-dsql-dsql/src/service/validation.rs lines 37-44 and 66-71 answer a tag map over TagMap's entry ceiling with BadRequestException "Invalid request body" rather than the modelled ValidationException). The status (400) is agreed by both sides and is not in question.

Emulator: HTTP 400 with the message "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9_.:/=+\\-@ ]*]" and header x-amzn-errortype: ValidationException. That is the framework's counted constraint-walk envelope: a "N validation error(s) detected:" prefix, a "Value at '<member>' failed to satisfy constraint:" clause and the bracketed bundle of every constraint the tag shape declares — a string Aurora DSQL never emits for this input.

Why: the tag-character refusal is a service-worded condition with one fixed sentence, not a generic per-member constraint report. A client that distinguishes DSQL's tagging refusals by message, matches the real service's text, or merely shows the message to an operator, gets a constraint walk naming the 'tags' member and a regex instead of the plain sentence that tells the user which characters a tag may contain; and a client that branches on the error type header sees a code the real service did not send for this class, so error handling that works against AWS does not fire against the emulator. The same wrong envelope is reachable from every operation of this service that accepts caller tags (CreateCluster, CreateStream, UntagResource), not just TagResource.

Fix: the tag-text refusal wording in this service's validation module — `tags_outside_their_constraints` and the `tag_text_clause`/`bundled_requirement` helpers it builds its message from — must emit Aurora DSQL's fixed tag-character sentence for text outside the tag character set, rather than delegating to the counted constraint-walk envelope, and the pre-dispatch half of the same refusal (`refused_for`) must be worded from the same place so the handler path and the boundary-walk path cannot disagree; the error-type the reply announces for this class must likewise be the one the recording carries. The modelled shape's @required `reason` and its `fieldList` stay as they are; the length-bound half of the tag constraints (a key longer than 128, a value longer than 256) is a different sub-class and is not what this step exercises.

Traces: dsql-cluster-subresource-guards#task#6 (TagResource, verdict mismatch, 400 -> 400, diverging keys $.message and $headers.x-amzn-errortype). File citations: services/service-com-amazonaws-dsql-dsql/src/ops/tag_resource.rs lines 206-220 (the handler calls `crate::state::validate_tag_map_constraints(crate::state::TAGS_MEMBER, ...)` before resolving the resource); services/service-com-amazonaws-dsql-dsql/src/state.rs lines 3106-3133 (`validate_tag_map_constraints`, which classifies the failing half as `TagText::MapKey` and hands it to the validation module); services/service-com-amazonaws-dsql-dsql/src/service/validation.rs lines 162-242 (`report_frame`, `bundled_requirement`, `tags_outside_their_constraints`, `tag_text_clause` — where the diverging sentence is authored) and lines 104-115/244-258 (`refused_for`/`validation_envelope`, the pre-dispatch path worded from the same helpers).

Related open issues, none of which covers this step: 20261229T194040Z-dsql-2-net-new-causes-createcluster-s-witness.md carries the same CLASS of defect (emulator-authored refusal messages) for CreateCluster's witness-Region refusal and UpdateCluster's duplicate-metricGroups refusal only; 20261029T185208Z-dsql-putclusterpolicy-s-lockout-safety-refusal-carries-the.md carries it for PutClusterPolicy only. This step is reported neither ALREADY FILED (no stub_path) nor OWNED (empty owned_by) by the replay.

## Evidence
Replay of fixture `dsql-cluster-subresource-guards`, step `task#6` (service dsql, operation TagResource, verdict mismatch, expected_status 400, actual_status 400), divergence_key `service=dsql|TagResource|status=400->400|keys=$.message,$headers.x-amzn-errortype`:

  $.message: value_mismatch
    expected: 'Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @'
    actual:   "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9_.:/=+\\-@ ]*]"

  $headers.x-amzn-errortype: shape_mismatch
    expected: '<shaped-not-asserted>' (the recorded value, shape-normalized by the harness)
    actual:   'ValidationException'

The HTTP status agrees (400 on both sides); the body's message and the error-type header are the diverging fields. The expected message is fixed text in full — no member name, no echoed key or value, no numeric limit — so no part of it comes from the request or from emulator state.

## Steps to Reproduce
1. Point an AWS DSQL client at the emulator and create a cluster (CreateCluster(deletionProtectionEnabled=false)); poll GetCluster until ACTIVE.
2. Call TagResource(resourceArn=<that cluster's ARN>, tags={"<a key containing a character outside [a-zA-Z0-9_.:/=+-@ ], e.g. '#'>": "any-value"}).
3. Observe HTTP 400 — correct — but Message "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9_.:/=+\\-@ ]*]" instead of the fixed sentence "Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @", and x-amzn-errortype: ValidationException instead of the error-type the recording carries.
4. Re-replay fixture dsql-cluster-subresource-guards, step task#6.
