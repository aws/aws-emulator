Issue-Source: trace-sweep-divergence
Issue-Trace: start-protected-query-result-bucket-pattern
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: start-protected-query-result-bucket-pattern cleanrooms-analysis-log-export-key-prefix-pattern batch-get-schema-alias-pattern analysis-template-artifact-bucket-name-length
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|StartProtectedQuery|4xx->4xx|$.fieldList
Issue-Key: cleanrooms|StartProtectedQuery|4xx->4xx|$.message
Issue-Key: cleanrooms|StartProtectedQuery|4xx->4xx|$.reason
Issue-Key: cleanrooms|StartProtectedQuery|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cleanrooms|StartProtectedQuery|4xx->4xx|status
Issue-Key: cleanrooms|StartAnalysisLogExport|4xx->4xx|$.message
Issue-Key: cleanrooms|BatchGetSchema|2xx->2xx|$.errors[*]
Issue-Key: cleanrooms|GetAnalysisTemplate|2xx->2xx|$.analysisTemplate.validations[*].reasons[*].message
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 9ff057a74ae3658fca18c5526f1f4ccf51654ae2

# cleanrooms membership resolution preempts field validation and not-found, schema-error and validation-reason messages are reworded

> _Note: this issue was identified against the code base at commit `9ff057a74ae3658fca18c5526f1f4ccf51654ae2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartProtectedQuery

## Description
Four independent cleanrooms response-fidelity defects: the emulator resolves the path membership BEFORE validating the request body (turning a 400 into a 404), it rewords the protected-query not-found message, it rewrites the caller-supplied alias in BatchGetSchema's per-item error, and it emits the wrong analysis-template validation reason message. There are FOUR causes in this bundle and all four must be closed.

Cause 1 of 4 — StartProtectedQuery: input validation must precede membership resolution.
AWS: Smithy: StartProtectedQuery has httpLabel membershipIdentifier and models BOTH ValidationException (httpError 400) and ResourceNotFoundException (httpError 404); resultConfiguration.outputConfiguration.s3.bucket carries a @pattern rejecting bare IPv4-shaped names. AWS validates the modelled input constraints first, so a request with an invalid bucket and a non-existent membership is rejected 400 ValidationException with reason `FIELD_VALIDATION_FAILED`, fieldList `[{name: "bucket", message: "Value '<submitted bucket>' at 'resultConfiguration.outputConfiguration.s3.bucket' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"}]` and message `The following request parameter is invalid: <that message>.` Fixed text is the envelope and the constraint clause; the bucket value, member path and pattern are the variable parts.
Emulator: returns 404 with x-amzn-errortype ResourceNotFoundException and message `No such membership: <membership id> for account <account id>`; no `$.fieldList`, no `$.reason`. The body is not a ValidationException at all.
Why: a client that distinguishes a retryable/428-class resource problem from a non-retryable input defect gets the wrong class, the wrong HTTP status and no fieldList, so it cannot tell the user which parameter is wrong — and SDK retry/error-mapping keyed on ResourceNotFoundException takes the wrong branch.
Fix: the StartProtectedQuery handler's ordering — run modelled input validation before the membership lookup in the handler/validation layer.
Traces: start-protected-query-result-bucket-pattern#task#1 (cluster also covers #task#2).

Cause 2 of 4 — StartAnalysisLogExport: not-found message reworded.
AWS: recorded behavior only (the model gives ResourceNotFoundException httpError 404 with required message/resourceId/resourceType and no message template). The recording shows the message is `No such protected query: <protected query id>` — fixed text `No such protected query: ` plus the id taken from the request.
Emulator: returns the correct 404/ResourceNotFoundException but with `membership <membership id> holds no protected query <protected query id>`, i.e. different fixed text and an extra membership id.
Why: callers that match on AWS's message text (or display it) see a different sentence for the same error class; the id-bearing membership detail is not part of AWS's message for this error.
Fix: the StartAnalysisLogExport handler's not-found error construction.
Traces: cleanrooms-analysis-log-export-key-prefix-pattern#task#4.

Cause 3 of 4 — BatchGetSchema: the per-item error rewrites the caller-supplied alias.
AWS: Smithy: BatchGetSchemaOutput.errors -> BatchGetSchemaError{name: TableAlias (required), code: String (required), message: String (required)}; the 200 partial-failure body echoes the alias AS SUBMITTED in `errors[].name` and inside `errors[].message` (`No such schema with collaborationId: <collaboration id> and name: <submitted alias>`). The fixed text is `No such schema with collaborationId: ` / ` and name: `; the collaboration id and the alias are the variable parts, both from the request.
Emulator: substitutes a differently-cased form of the alias in both `errors[].name` and `errors[].message` — the request's alias is replaced by the casing of a similarly-named stored schema (Hypothesis: the alias lookup compares case-insensitively and the echoed name is taken from the matched stored record rather than from the request, while the item is still reported as not found).
Why: a client correlating `errors[].name` back to the names it submitted cannot match them, so a batch result cannot be joined to its request items.
Fix: the BatchGetSchema handler's error-item construction — echo the request alias verbatim.
Traces: batch-get-schema-alias-pattern#task#4.

Cause 4 of 4 — GetAnalysisTemplate: wrong validation reason message.
AWS: Smithy: AnalysisTemplateValidationStatusReason{message: String (required)} is returned under `analysisTemplate.validations[].reasons[]`. For a template whose source is not text-based SQL the recorded reason message is `The query format is unsupported. The query must be written in SQL.` — fixed text with no variable part.
Emulator: returns 200 with a different sentence: `The analysis template can't be validated because this analysis template does not provide query text. Tables with differential privacy are only supported in analysis templates using text-based source.`
Why: the reason message is the only machine/human-readable explanation on this status (the shape has no code member), so a client surfacing or matching it reports a different cause than AWS does.
Fix: the GetAnalysisTemplate validation-status projection in the analysis-template state/handler.
Traces: analysis-template-artifact-bucket-name-length#task#12.

Not covered by the open issue 20261229T013354Z-cleanrooms-batchgetschema-schema-status-details-omit-the-additional-analysis.md (that one owns the schemaStatusDetails divergence of cleanrooms-batch-get-schema-found-missing-and-removed#task#10, a different step and a different field) nor by 20261229T200713Z-cleanrooms-startprotectedjob-... (StartProtectedJob, not StartProtectedQuery).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (60 fixtures, 919 steps, 42 mismatched).

Cause 1 — start-protected-query-result-bucket-pattern#task#1, StartProtectedQuery, expected 400, got 404:
  status: expected 400, got 404
  $headers.x-amzn-errortype: got 'ResourceNotFoundException' where a ValidationException body was expected
  $.reason: expected 'FIELD_VALIDATION_FAILED', got None
  $.fieldList: expected [{'name': 'bucket', 'message': "Value '192.0.2.44' at 'resultConfiguration.outputConfiguration.s3.bucket' failed to satisfy constraint: Member must satisfy regular expression pattern: .*(?!^(\\d+\\.)+\\d+$)(^(([a-z0-9]|[a-z0-9][a-z0-9\\-]*[a-z0-9])\\.)*([a-z0-9]|[a-z0-9][a-z0-9\\-]*[a-z0-9])$).*"}], got None
  $.message: expected "The following request parameter is invalid: Value '192.0.2.44' at 'resultConfiguration.outputConfiguration.s3.bucket' failed to satisfy constraint: Member must satisfy regular expression pattern: ….", got 'No such membership: ffffffff-0000-4000-8000-5c4ada79a080 for account 000000000000'
  (cluster also covers start-protected-query-result-bucket-pattern#task#2)

Cause 2 — cleanrooms-analysis-log-export-key-prefix-pattern#task#4, StartAnalysisLogExport, 404 vs 404:
  $.message: expected 'No such protected query: 5c0ffee0-0000-4000-8000-00000000000b', got 'membership 26dde402-80c5-43da-902d-e65cec1a13d4 holds no protected query 5c0ffee0-0000-4000-8000-00000000000b'

Cause 3 — batch-get-schema-alias-pattern#task#4, BatchGetSchema, 200 vs 200:
  $.errors[0]: expected {'code': '404', 'name': 'orders-2024 q1', 'message': 'No such schema with collaborationId: e03b3008-89e1-4bc6-91c9-582b63f2354a and name: orders-2024 q1'}
  got {'code': '404', 'name': 'Orders-2024 Q1', 'message': 'No such schema with collaborationId: e03b3008-89e1-4bc6-91c9-582b63f2354a and name: Orders-2024 Q1'}

Cause 4 — analysis-template-artifact-bucket-name-length#task#12, GetAnalysisTemplate, 200 vs 200:
  $.analysisTemplate.validations[0].reasons[0].message: expected 'The query format is unsupported. The query must be written in SQL.', got "The analysis template can't be validated because this analysis template does not provide query text. Tables with differential privacy are only supported in analysis templates using text-based source."

## Steps to Reproduce
Replay fixture start-protected-query-result-bucket-pattern step task#1 against the emulator (the representative): it POSTs StartProtectedQuery to a non-existent membership with an IPv4-shaped resultConfiguration.outputConfiguration.s3.bucket and must get 400 ValidationException with reason FIELD_VALIDATION_FAILED and a fieldList entry named 'bucket'. Then replay cleanrooms-analysis-log-export-key-prefix-pattern#task#4 (StartAnalysisLogExport on an absent protected query; compare $.message), batch-get-schema-alias-pattern#task#4 (BatchGetSchema for an alias differing only in case from a stored schema; compare $.errors[0].name and $.errors[0].message), and analysis-template-artifact-bucket-name-length#task#12 (GetAnalysisTemplate for a non-text source; compare $.analysisTemplate.validations[0].reasons[0].message).
