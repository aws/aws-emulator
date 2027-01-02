Issue-Source: trace-sweep-divergence
Issue-Trace: emr-containers-start-job-run-validation-refusals
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-containers-start-job-run-validation-refusals
Issue-Shape-Id: com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Key: emr-containers|StartJobRun|4xx->4xx|$.message
Issue-Key: emr-containers|StartJobRun|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Trace-Services: com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Commit: 87f82773b636815e4edb200cee43915ec655df1d

# emr-containers StartJobRun validation refusals carry the wrong ValidationException message text

> _Note: this issue was identified against the code base at commit `87f82773b636815e4edb200cee43915ec655df1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
StartJobRun rejects bad input with HTTP 400 as AWS does, but the body message of the refusal does not match the text AWS emits. Two distinct causes, both in the StartJobRun input-validation path. 2 causes in this issue; both must be closed.

Cause 1 of 2 — the `name` pattern refusal echoes the ANCHORED regex (fixture emr-containers-start-job-run-validation-refusals, step task#3; same cause also at step task#8).
AWS: Smithy: StartJobRun.name targets ResourceNameString, @length min 1 max 64, @pattern ^[\.\-_/#A-Za-z0-9]+$; modeled error ValidationException (errorKind client, httpError 400). Recorded response: HTTP 400, message "1 validation error detected: Value 'sim2real probe run' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\.\-_/#A-Za-z0-9]+". Fixed text of this error class: "<n> validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Variable parts: the error count, the rejected value taken from the request, the member name, and the pattern. The requirement is that AWS renders the member's pattern WITHOUT the leading ^ and trailing $ anchors, even though the Smithy trait carries them.
Emulator: returns HTTP 400 with the same sentence but renders the pattern verbatim from the model, anchors included: "... Member must satisfy regular expression pattern: ^[\.\-_/#A-Za-z0-9]+$".
Why: a client that surfaces or parses the constraint message (to show the user the allowed character class, or to assert on the refusal) receives a pattern string AWS never emits; anchored/unanchored pattern text is a literal string difference that breaks message assertions and any regex re-derived from the message.
Fix: the StartJobRun input-validation constraint-message formatter — strip the ^/$ anchors from the @pattern value when rendering the "Member must satisfy regular expression pattern" clause (shared formatter, so it affects every pattern-constrained member).

Cause 2 of 2 — the over-50 `tags` refusal uses the generic collection-length message instead of AWS's tag-set message (fixture emr-containers-start-job-run-validation-refusals, step task#7).
AWS: Smithy: StartJobRun.tags targets TagMap (map, @length min 0 max 50, key String128, value StringEmpty256); modeled error ValidationException (client, httpError 400). Recorded response: HTTP 400, message "The resultant tag set must not have more than 50 user tags." That message is entirely fixed text apart from the limit (50), which is the service's per-resource user-tag quota; it does NOT name the member or echo the submitted values. The recording did not assert the x-amzn-errortype header for this step.
Emulator: returns HTTP 400 with the generic Smithy constraint message "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50", and sets x-amzn-errortype: ValidationException where the recorded response's error-type header diverges (reported as shape_mismatch against <shaped-not-asserted>).
Why: a client or test asserting on the documented tag-quota refusal (the wording AWS uses uniformly for tag-set overflow across tagging APIs) sees an unrelated member-constraint sentence, so tag-quota handling and user-facing messaging are both wrong.
Fix: StartJobRun validation (its state/tag handling) — the tag-count check must run as a tag-set quota check that emits "The resultant tag set must not have more than 50 user tags.", taking precedence over the generic TagMap @length collection-constraint message.

Neither cause is covered by an already-open issue: 20261022T001417Z-emr-containers-error-paths-missing-input-validation-on.md owns the DescribeJobRun nonexistent-id refusal (a different operation and fixture), and the other open emr-containers issues cover job-run lifecycle/state, pagination tokens for ListJobTemplates, CreateVirtualCluster namespace checks and CloudFormation/service-quotas surfaces — none of them the StartJobRun validation message text.

## Evidence
Replay of trace set simparity-wire-aws-v1 (8 fixtures, 47 steps, 43 passed, 4 mismatched, score 91.5%).

Cause 1 — emr-containers-start-job-run-validation-refusals#task#3 (also task#8), StartJobRun, expected 400 / actual 400:
  $.message value_mismatch
    expected: "1 validation error detected: Value 'sim2real probe run' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\.\-_/#A-Za-z0-9]+"
    actual:   "1 validation error detected: Value 'sim2real probe run' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\.\-_/#A-Za-z0-9]+$"
  (divergence_key service=emr-containers|StartJobRun|status=400->400|keys=$.message)

Cause 2 — emr-containers-start-job-run-validation-refusals#task#7, StartJobRun, expected 400 / actual 400:
  $.message value_mismatch
    expected: "The resultant tag set must not have more than 50 user tags."
    actual:   "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50"
  $headers.x-amzn-errortype shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')
  (divergence_key service=emr-containers|StartJobRun|status=400->400|keys=$.message,$headers.x-amzn-errortype)

Model evidence (services/service-com-amazonaws-emrcontainers-awschicagowebservice/smithy-model): StartJobRun POST /virtualclusters/{virtualClusterId}/jobruns, errors InternalServerException(500), ResourceNotFoundException(400), ValidationException(400); name -> ResourceNameString @length 1..64 @pattern ^[\.\-_/#A-Za-z0-9]+$; tags -> TagMap @length 0..50.

## Steps to Reproduce
1. git_clone() and boot the emulator from the checkout.
2. Replay fixture emr-containers-start-job-run-validation-refusals.
3. Cause 1 — step task#3 (and task#8): POST /virtualclusters/{virtualClusterId}/jobruns with name set to a value containing a space (e.g. 'sim2real probe run'), which violates ResourceNameString's pattern. Observe HTTP 400 whose message renders the pattern as '^[\.\-_/#A-Za-z0-9]+$'; AWS renders it unanchored as '[\.\-_/#A-Za-z0-9]+'.
4. Cause 2 — step task#7: POST the same URI with a tags map holding more than 50 entries. Observe HTTP 400 with '1 validation error detected: Value at \'tags\' failed to satisfy constraint: Member must have length less than or equal to 50' plus x-amzn-errortype: ValidationException; AWS answers 400 with 'The resultant tag set must not have more than 50 user tags.'
