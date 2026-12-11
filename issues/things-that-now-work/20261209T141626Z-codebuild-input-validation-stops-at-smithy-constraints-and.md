Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-batch-compute-types-allowed-unknown-type
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-batch-compute-types-allowed-unknown-type codebuild-create-project-service-role-min-length codebuild-batch-get-build-batches-id-count-bounds codebuild-batch-get-report-groups-arn-member-min-length codebuild-project-name-members-length-floor codebuild-report-arn-bounds
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|CreateProject|4xx->2xx|$.__type
Issue-Key: codebuild|CreateProject|4xx->2xx|$.message
Issue-Key: codebuild|CreateProject|4xx->2xx|status
Issue-Key: codebuild|CreateProject|4xx->4xx|$.message
Issue-Key: codebuild|BatchGetBuildBatches|4xx->2xx|$.__type
Issue-Key: codebuild|BatchGetBuildBatches|4xx->2xx|$.message
Issue-Key: codebuild|BatchGetBuildBatches|4xx->2xx|status
Issue-Key: codebuild|BatchGetReportGroups|4xx->2xx|$.__type
Issue-Key: codebuild|BatchGetReportGroups|4xx->2xx|$.message
Issue-Key: codebuild|BatchGetReportGroups|4xx->2xx|status
Issue-Key: codebuild|DeleteProject|4xx->2xx|$.__type
Issue-Key: codebuild|DeleteProject|4xx->2xx|$.message
Issue-Key: codebuild|DeleteProject|4xx->2xx|status
Issue-Key: codebuild|BatchGetProjects|4xx->2xx|$.__type
Issue-Key: codebuild|BatchGetProjects|4xx->2xx|$.message
Issue-Key: codebuild|BatchGetProjects|4xx->2xx|status
Issue-Key: codebuild|InvalidateProjectCache|4xx->4xx|$.__type
Issue-Key: codebuild|InvalidateProjectCache|4xx->4xx|$.message
Issue-Key: codebuild|BatchGetReports|4xx->2xx|$.__type
Issue-Key: codebuild|BatchGetReports|4xx->2xx|$.message
Issue-Key: codebuild|BatchGetReports|4xx->2xx|status
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeBuild input validation stops at Smithy constraints and misses AWS's semantic checks, accepting invalid requests

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
The emulator validates CodeBuild input only against the constraints written in the Smithy model. AWS additionally applies semantic checks — a compute type must be a known value, a batch-id list must be non-empty, an ARN must look like a CodeBuild ARN, a report id must be a UUID, a project name must be at least two characters — and refuses with 400 InvalidInputException. Because the emulator has no equivalent check, these requests are accepted with 200 (or refused for the wrong reason), so a client never learns its input was invalid.

Cause 1 of 8 — CreateProject accepts an unknown value in buildBatchConfig.restrictions.computeTypesAllowed.
AWS: Smithy: CreateProject.buildBatchConfig -> ProjectBuildBatchConfig.restrictions -> BatchRestrictions.computeTypesAllowed targets ComputeTypesAllowed, a list of NonEmptyString (@length min 1) — the model constrains only element length, so the value check is recorded behavior only: AWS answers 400 InvalidInputException with the entirely fixed message "Compute type is invalid in AllowedComputeTypes" when an element is not one of CodeBuild's compute-type identifiers.
Emulator: 200 with a created project; $.__type and $.message are absent.
Why: a client can create a batch-build project whose restrictions can never be satisfied; the misconfiguration surfaces only at build time (or never), where on AWS it is rejected at CreateProject.
Fix: CreateProject's validation — add the compute-type membership check on BatchRestrictions.computeTypesAllowed.
Traces: codebuild-batch-compute-types-allowed-unknown-type#task#4 (cluster also covers codebuild-create-project-service-role-min-length#task#3).

Cause 2 of 8 — CreateProject rejects the same input for the wrong reason when an element is empty.
AWS: as cause 1 — 400 InvalidInputException "Compute type is invalid in AllowedComputeTypes"; AWS reports an empty element as an invalid compute type, not as a length violation.
Emulator: 400 but with "1 validation error detected: Value '' at 'buildBatchConfig.restrictions.computeTypesAllowed.1.member' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: the refusal is attributed to the element's length rather than to its value, so a client correcting the field by padding the string still gets rejected with no indication the value set is what matters.
Fix: CreateProject's validation — the compute-type check must run ahead of (and in place of) the element-length report.
Traces: codebuild-batch-compute-types-allowed-unknown-type#task#3 (cluster also covers codebuild-create-project-service-role-min-length#task#2).

Cause 3 of 8 — BatchGetBuildBatches accepts an empty `ids` list.
AWS: Smithy: BatchGetBuildBatches.ids targets BuildBatchIds (@length min 0, max 100) — the model permits an empty list, so the refusal is recorded behavior only: 400 InvalidInputException with the fixed message "The input build batch ID list cannot be empty."
Emulator: 200 with no $.__type and no $.message.
Why: a client that sends an empty id list (a common effect of an empty upstream collection) gets a success it must then interpret, instead of AWS's explicit refusal — and its error path is never exercised.
Fix: BatchGetBuildBatches' validation — the empty-list check is semantic and cannot be derived from the model's min 0.
Traces: codebuild-batch-get-build-batches-id-count-bounds#task#1.

Cause 4 of 8 — BatchGetReportGroups accepts a malformed report-group ARN.
AWS: Smithy: BatchGetReportGroups.reportGroupArns member is NonEmptyString (@length min 1), so ARN shape is recorded behavior only: 400 InvalidInputException with the fixed message "Invalid report group ARN".
Emulator: 200 with no $.__type and no $.message.
Why: a client passing a name where an ARN is required (or a truncated ARN) gets a 200 whose empty result it reads as "not found" rather than "bad input".
Fix: BatchGetReportGroups' validation — validate each element as a CodeBuild report-group ARN before lookup.
Traces: codebuild-batch-get-report-groups-arn-member-min-length#task#4.

Cause 5 of 8 — DeleteProject accepts a one-character project name.
AWS: Smithy: ProjectName is @length min 2, max 150 with pattern ^[A-Za-z0-9][A-Za-z0-9\\-_]{1,149}$; DeleteProject.name targets NonEmptyString, so the two-character floor comes from the service: 400 InvalidInputException with the fixed message "Project name length cannot be less than 2 characters".
Emulator: 200 with no $.__type and no $.message.
Why: a name AWS can never have created is treated as a deletable project, so a client's negative test passes against the emulator and fails on AWS.
Fix: DeleteProject's validation — apply the project-name length floor.
Traces: codebuild-project-name-members-length-floor#task#2.

Cause 6 of 8 — BatchGetProjects accepts a one-character project name.
AWS: as cause 5 — 400 InvalidInputException "Project name length cannot be less than 2 characters".
Emulator: 200 with no $.__type and no $.message.
Why: as cause 5; the under-length name is silently reported as merely not found.
Fix: BatchGetProjects' validation — apply the name length floor to every element of `names`.
Traces: codebuild-project-name-members-length-floor#task#6.

Cause 7 of 8 — InvalidateProjectCache refuses an under-length project name with the wrong error class.
AWS: as cause 5 — 400 InvalidInputException with the fixed message "Project name length cannot be less than 2 characters". Smithy: InvalidateProjectCache models both InvalidInputException and ResourceNotFoundException, and AWS selects the former because the name is rejected before any lookup.
Emulator: 400 with $.__type ResourceNotFoundException and the message "Project does not exist: " followed by the submitted name (fixed text "Project does not exist: ", the name taken from the request).
Why: the error code is what clients branch on — a bad-input failure presented as not-found drives a client to create the resource rather than to fix the name, and makes the refusal look retryable.
Fix: InvalidateProjectCache's validation — validate projectName before the state lookup and raise InvalidInputException.
Traces: codebuild-project-name-members-length-floor#task#9 (cluster also covers #task#10).

Cause 8 of 8 — BatchGetReports accepts a report ARN whose report id is not a UUID.
AWS: Smithy: BatchGetReports.reportArns member is NonEmptyString (@length min 1), so the id format is recorded behavior only: 400 InvalidInputException with the fixed message "Invalid report ID: Report ID should be in UUID format".
Emulator: 200 with no $.__type and no $.message.
Whey/Why: a client supplying a non-UUID report id reads the empty result as "report absent" instead of "ARN malformed".
Fix: BatchGetReports' validation — check the report-id component of each ARN is a UUID.
Traces: codebuild-report-arn-bounds#task#4.

## Evidence
Clusters 7, 11, 14, 22, 23 and 25 of the replay report expected_status 400 / actual_status 200 with $.__type and $.message both missing (expected 'InvalidInputException' plus the message quoted per cause). Cluster 24 reports expected $.__type 'InvalidInputException' / actual 'ResourceNotFoundException' and expected message 'Project name length cannot be less than 2 characters' / actual 'Project does not exist: a.'. Cluster 6 reports 400->400 with expected $.message 'Compute type is invalid in AllowedComputeTypes' and actual "1 validation error detected: Value '' at 'buildBatchConfig.restrictions.computeTypesAllowed.1.member' failed to satisfy constraint: Member must have length greater than or equal to 1".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. CreateProject with buildBatchConfig.restrictions.computeTypesAllowed containing an unknown compute type (fixture codebuild-batch-compute-types-allowed-unknown-type step task#4) — the emulator answers 200 instead of 400 InvalidInputException.
3. BatchGetBuildBatches with ids=[] (codebuild-batch-get-build-batches-id-count-bounds#task#1).
4. BatchGetReportGroups with a malformed report-group ARN (codebuild-batch-get-report-groups-arn-member-min-length#task#4).
5. DeleteProject / BatchGetProjects / InvalidateProjectCache with a one-character or two-character-with-dot project name (codebuild-project-name-members-length-floor#task#2, #task#6, #task#9).
6. BatchGetReports with a report ARN whose id is not a UUID (codebuild-report-arn-bounds#task#4).
