Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-profile-from-template-shares-and-deletion
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-profile-from-template-shares-and-deletion wellarchitected-workload-trusted-advisor-check-listings
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|ListProfileShares|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListCheckDetails|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListCheckDetails|4xx->4xx|$.Reason
Issue-Key: wellarchitected|ListCheckSummaries|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListCheckSummaries|4xx->4xx|$.Reason
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: a7fa5b3ddb07ca9cf632ad43d56f483307b937eb

# WellArchitected error bodies carry emulator-authored prose instead of AWS messages

> _Note: this issue was identified against the code base at commit `a7fa5b3ddb07ca9cf632ad43d56f483307b937eb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfileShares

## Description
Four causes, one shared fault: on the error paths of ListProfileShares, ListCheckDetails and ListCheckSummaries the emulator builds its own exception prose (and in two cases diagnoses the wrong field) instead of the message AWS Well-Architected Tool returns, and it populates ValidationException.Reason where AWS leaves it empty.

Smithy (services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda): ResourceNotFoundException {Message (required), ResourceId (required), ResourceType (required)}, httpError 404; ValidationException {Message (required), Reason: ValidationExceptionReason enum UNKNOWN_OPERATION|CANNOT_PARSE|FIELD_VALIDATION_FAILED|OTHER, Fields: list<ValidationExceptionField>}, httpError 400. Both are modeled errors of ListProfileShares, ListCheckDetails and ListCheckSummaries; ListCheckDetails/ListCheckSummaries input members include the required LensArn, PillarId, QuestionId and ChoiceId.

Related open issues describe these operations in prose but their replay keys do not carry any of the steps below, so the replay reports every cluster here unowned: 20261209T084836Z-wellarchitected-resourcenotfoundexception-is-missed-or-mis-shaped-wrong-status.md (not-found wording) and 20261209T084836Z-wellarchitected-validationexception-message-reason-and-fields-diverge-from-aws.md (ValidationException envelope, and the Trusted-Advisor-not-enabled precondition at task#2/task#3 of the same fixture, which is a different cause from task#6/task#7 below).

Cause 1 of 4: ListProfileShares' not-found Message for a profile that has been deleted.
AWS: recorded behavior only - 404 ResourceNotFoundException whose Message is "[ResourceNotFound] PROFILE with id <profile identifier exactly as supplied in the request> not found". Fixed text: "[ResourceNotFound] PROFILE with id " and " not found"; the only variable part is the profile identifier taken from the request's ProfileArn label.
Emulator: 404 with Message "[ResourceNotFound] No profile with ARN <profile arn> was found in account <account id>." - different wording and an extra account clause AWS does not emit.
Why: a client or operator that matches on the not-found message (log alerting, retry-vs-recreate branching, test assertions written against AWS) never matches, so a deleted profile looks like an unrecognised failure class.
Fix: ListProfileShares' error construction and the shared ResourceNotFoundException message builder.
Traces: wellarchitected-profile-from-template-shares-and-deletion#task#11.

Cause 2 of 4: ListCheckDetails blames QuestionId when the request's ChoiceId does not exist, and sets Reason.
AWS: recorded behavior only - 400 ValidationException with Message "[Validation] Provided ChoiceId does not exist." (wholly fixed text; the rejected value is NOT echoed) and Reason the empty string.
Emulator: 400 with Message "[Validation] Value at QuestionId failed to satisfy constraint: every question must be a question pillar <pillar id> of lens <lens arn> asks, which <question id> is not" and Reason "FIELD_VALIDATION_FAILED" - internal constraint prose that names the wrong input member, plus a Reason AWS does not send for this class.
Why: the client is told its QuestionId is wrong when the invalid member is ChoiceId, so it keeps retrying with new question ids and never corrects the choice; code branching on Reason sees a value AWS leaves empty.
Fix: ListCheckDetails' input validation - validate ChoiceId membership and report it as its own error, and stop populating Reason in the shared ValidationException serializer.
Traces: wellarchitected-workload-trusted-advisor-check-listings#task#6.

Cause 3 of 4: ListCheckSummaries has the same mis-attributed validation failure for the same request shape.
AWS: 400, Message "[Validation] Provided ChoiceId does not exist.", Reason the empty string.
Emulator: the same QuestionId constraint-echo Message and Reason "FIELD_VALIDATION_FAILED".
Why/Fix: as Cause 2, in ListCheckSummaries' input validation.
Traces: wellarchitected-workload-trusted-advisor-check-listings#task#7.

Cause 4 of 4: ListCheckSummaries' not-found Message for a workload that does not exist.
AWS: recorded behavior only - 404 ResourceNotFoundException with Message "[ResourceNotFound] WORKLOAD with id <workload id from the request> not found". Fixed text: "[ResourceNotFound] WORKLOAD with id " and " not found"; the variable part is the 32-hex WorkloadId from the request path.
Emulator: 404 with Message "[ResourceNotFound] No workload with ID <workload id> was found in account <account id>."
Why: as Cause 1 - the status is right but the message a client reads back differs from AWS's, so message-matching clients mis-classify a missing workload.
Fix: ListCheckSummaries' error construction and the shared ResourceNotFoundException message builder.
Traces: wellarchitected-workload-trusted-advisor-check-listings#task#9.

## Evidence
Cause 1 (ListProfileShares, status 404 both sides): expected $.Message '[ResourceNotFound] PROFILE with id <profile arn from the request> not found'; actual '[ResourceNotFound] No profile with ARN <profile arn> was found in account <account id>.'
Cause 2 (ListCheckDetails, status 400 both sides): expected $.Message '[Validation] Provided ChoiceId does not exist.' and $.Reason ''; actual $.Message '[Validation] Value at QuestionId failed to satisfy constraint: every question must be a question pillar <pillar id> of lens <lens arn> asks, which <question id> is not' and $.Reason 'FIELD_VALIDATION_FAILED'.
Cause 3 (ListCheckSummaries, status 400 both sides): expected $.Message '[Validation] Provided ChoiceId does not exist.' and $.Reason ''; actual the same QuestionId constraint prose and $.Reason 'FIELD_VALIDATION_FAILED'.
Cause 4 (ListCheckSummaries, status 404 both sides): expected $.Message '[ResourceNotFound] WORKLOAD with id <workload id> not found'; actual '[ResourceNotFound] No workload with ID <workload id> was found in account <account id>.'

## Steps to Reproduce
Replay the wellarchitected wire fixtures of trace set simparity-wire-aws-v1 and inspect these steps: wellarchitected-profile-from-template-shares-and-deletion#task#11 (ListProfileShares against a profile that was just deleted - compare $.Message), wellarchitected-workload-trusted-advisor-check-listings#task#6 (ListCheckDetails with a ChoiceId that the question does not define - compare $.Message and $.Reason), wellarchitected-workload-trusted-advisor-check-listings#task#7 (ListCheckSummaries with the same request - compare $.Message and $.Reason), wellarchitected-workload-trusted-advisor-check-listings#task#9 (ListCheckSummaries against a deleted workload - compare $.Message).
