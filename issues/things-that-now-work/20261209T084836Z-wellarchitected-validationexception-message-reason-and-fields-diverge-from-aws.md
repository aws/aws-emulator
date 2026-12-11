Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-consolidated-report-formats
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-consolidated-report-formats wellarchitected-review-template-lens-guidance-and-answers wellarchitected-profile-from-template-shares-and-deletion wellarchitected-review-template-lens-upgrade-and-shares wellarchitected-share-invitations-scoped-listing wellarchitected-custom-lens-share-listing wellarchitected-workload-trusted-advisor-check-listings
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|GetConsolidatedReport|4xx->4xx|$.Fields[*]
Issue-Key: wellarchitected|GetConsolidatedReport|4xx->4xx|$.Message
Issue-Key: wellarchitected|UpdateReviewTemplateLensReview|4xx->4xx|$.Fields[*].Message
Issue-Key: wellarchitected|UpdateReviewTemplateLensReview|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListProfileShares|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListProfileShares|4xx->4xx|$.Reason
Issue-Key: wellarchitected|ListTemplateShares|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListTemplateShares|4xx->4xx|$.Reason
Issue-Key: wellarchitected|ListShareInvitations|4xx->4xx|$.Reason
Issue-Key: wellarchitected|ListShareInvitations|4xx->4xx|$.Message
Issue-Key: wellarchitected|CreateProfile|4xx->4xx|$.Message
Issue-Key: wellarchitected|CreateProfile|4xx->4xx|$.Reason
Issue-Key: wellarchitected|ListLensShares|4xx->2xx|$.Message
Issue-Key: wellarchitected|ListLensShares|4xx->2xx|$.Reason
Issue-Key: wellarchitected|ListLensShares|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|ListLensShares|4xx->2xx|status
Issue-Key: wellarchitected|ListCheckDetails|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListCheckDetails|4xx->4xx|$.Reason
Issue-Key: wellarchitected|ListCheckSummaries|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListCheckSummaries|4xx->4xx|$.Reason
Issue-Commit: 5ef4ed89cff68fbaba88752bb12229761b3bbe77

# ValidationException Message, Reason and Fields diverge from AWS across request validation

> _Note: this issue was identified against the code base at commit `5ef4ed89cff68fbaba88752bb12229761b3bbe77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConsolidatedReport

## Description
Ten causes, one shared fault: the emulator builds its own ValidationException body (and in one case skips the check entirely) instead of the envelope AWS Well-Architected Tool returns. Smithy: ValidationException {Message (required), Reason (ValidationExceptionReason enum: UNKNOWN_OPERATION|CANNOT_PARSE|FIELD_VALIDATION_FAILED|OTHER), Fields: list<ValidationExceptionField{Name, Message}>}, httpError 400. The open issue 20261120T200450Z-wellarchitected-listanswers-refuses-an-undefined-pillarid-with-a-constant.md covers only ListAnswers/PillarId and does not cover any operation below.

Cause 1 of 10: GetConsolidatedReport rejects a bad report format naming the wrong field.
AWS: Smithy GetConsolidatedReport input member is `Format` (httpQuery "Format", required, target ReportFormat enum). Recorded response: 400 with Message exactly the fixed sentence "[Validation] The validation of one or more fields has failed." (wholly fixed text, no variable part) and the per-field detail in Fields[0] = {Name: "Format" — the modeled input member name from the request, Message: "Format must be present in request and it's value must be JSON or PDF."}.
Emulator: Message "[Validation] The ReportFormat that was passed in is invalid." and Fields[0] = {Name: "ReportFormat", Message: "The ReportFormat that was passed in is invalid."} — it names the target shape, not the member, and inlines the field detail into the top-level Message.
Why: a client that maps Fields[].Name back to the member it sent finds no "ReportFormat" member and cannot attribute the failure; code matching AWS's constant top-level Message never matches.
Fix: GetConsolidatedReport's input validation plus the shared ValidationException serializer.
Traces: wellarchitected-consolidated-report-formats#task#3.

Cause 2 of 10: UpdateReviewTemplateLensReview rejects an unknown PillarNotes pillar with constraint-echo prose.
AWS: recorded behavior only — 400, Message is the same fixed sentence "[Validation] The validation of one or more fields has failed.", and Fields[0].Message is "PillarNotes contains one or more invalid pillar IDs. Valid pillar IDs are: [<pillar ids of the lens, comma separated>]." (fixed text; the bracketed list is taken from the lens in state).
Emulator: Message and Fields[0].Message both carry "Value at PillarNotes failed to satisfy constraint: every pillar must be a pillar of lens <lens arn>, which <pillar id> is not" — internal constraint prose, and the top-level Message is not the constant.
Why: the client is told nothing about which pillar IDs are valid, and the top-level Message is operation-specific where AWS's is constant.
Fix: UpdateReviewTemplateLensReview validation + ValidationException serializer.
Traces: wellarchitected-review-template-lens-guidance-and-answers#task#11.

Cause 3 of 10: ListProfileShares MaxResults out of range returns the wrong Message envelope and a non-empty Reason.
AWS: Smithy ListProfileShares.MaxResults @range min 1 max 50. Recorded response: 400, Reason is the empty string, and Message is a JSON envelope: '[Validation] {"message":"[Validation] MaxResults must be between 1 and 50.","fields":"[{\"Name\":\"MaxResults\",\"Message\":\"MaxResults must be between 1 and 50.\"}]","reason":"FIELD_VALIDATION_FAILED"}'. Fixed text: the "[Validation] " prefix, the envelope keys, and "MaxResults must be between <min> and <max>."; variable: the bounds, which come from the operation's modeled MaxResults range.
Emulator: Message is the bare sentence "[Validation] MaxResults must be between 1 and 50." and Reason is "FIELD_VALIDATION_FAILED".
Why: AWS reports the reason inside the Message envelope and leaves the Reason member empty for this class; a client reading Reason or parsing the envelope gets a different answer from the emulator.
Fix: the shared pagination/MaxResults validation and the ValidationException serializer.
Traces: wellarchitected-profile-from-template-shares-and-deletion#task#5.

Cause 4 of 10: ListTemplateShares MaxResults out of range — identical envelope divergence (bounds 1..50 from the model), same emulator output.
AWS: as Cause 3, with ListTemplateShares' own modeled bounds.
Emulator: bare sentence Message, Reason "FIELD_VALIDATION_FAILED".
Why/Fix: as Cause 3.
Traces: wellarchitected-review-template-lens-upgrade-and-shares#task#14.

Cause 5 of 10: ListShareInvitations MaxResults out of range sets Reason where AWS leaves it empty.
AWS: recorded response has Reason as the empty string (the Message envelope already carries reason FIELD_VALIDATION_FAILED).
Emulator: Reason "FIELD_VALIDATION_FAILED".
Why: clients branching on Reason see a value AWS does not send for this class.
Fix: ValidationException serializer / ListShareInvitations validation.
Traces: wellarchitected-share-invitations-scoped-listing#task#6.

Cause 6 of 10: ListShareInvitations rejects a malformed TemplateNamePrefix with a Smithy constraint echo.
AWS: Smithy ListShareInvitations.TemplateNamePrefix @pattern ^[A-Za-z0-9-_.,:/()@!&?#+'\u2019\s]+$. Recorded response: 400 with Reason empty and Message "[Validation] Invalid TemplateNamePrefix given (must be 1-128 characters, allowed characters are A-Z, 0-9, a-z, - _ . , : / ( ) @ ! & # + ' and \u2019)" — wholly fixed text naming the member and its allowed characters; the rejected value is NOT echoed.
Emulator: Message "[Validation] 1 validation error detected: Value '<value>' at 'templateNamePrefix' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9-_.,:/()@!&?#+'\u2019\\s]+$" and Reason omitted entirely (AWS sends the empty string).
Why: the emulator leaks the raw regex and the lower-camel wire name instead of AWS's human message, and omits a member AWS always sends.
Fix: ListShareInvitations input validation + ValidationException serializer.
Traces: wellarchitected-share-invitations-scoped-listing#task#7.

Cause 7 of 10: CreateProfile rejects an unknown selected choice with the wrong message.
AWS: recorded behavior only — 400, Reason empty, Message "[Validation] Invalid selectedChoiceId '<choice id from the request>' provided." (fixed text; the quoted id comes from the request's ProfileQuestions[].SelectedChoiceIds).
Emulator: Message "[Validation] Value at ProfileQuestions failed to satisfy constraint: every choice must be a choice of question <question id>, which <choice id> is not" and Reason "FIELD_VALIDATION_FAILED".
Why/Fix: as above — CreateProfile validation + serializer.
Traces: wellarchitected-profile-from-template-shares-and-deletion#task#7.

Cause 8 of 10: ListLensShares does not validate MaxResults at all.
AWS: recorded response for an out-of-range MaxResults on ListLensShares is 400 with Reason empty and the envelope Message '[Validation] {"message":"[Validation] MaxResults must be between 1 and 10.","fields":"[{\"Name\":\"MaxResults\",\"Message\":\"MaxResults must be between 1 and 10.\"}]","reason":"FIELD_VALIDATION_FAILED"}'. (The Smithy range for ListLensShares.MaxResults is 1..50; the recorded service enforces 1..10 for this operation, so the recording is the requirement here.)
Emulator: 200 with a share listing and no error at all.
Why: a client that relies on the service to reject an oversized page size silently gets a success, so the paging bug it has never surfaces.
Fix: ListLensShares' input validation.
Traces: wellarchitected-custom-lens-share-listing#task#6.

Cause 9 of 10: ListCheckDetails reports the wrong failure when Trusted Advisor is not enabled for the workload.
AWS: recorded behavior only — 400 ValidationException with Reason empty and Message "[Validation] Trusted advisor is not enabled for this workload." (wholly fixed text). AWS checks Trusted Advisor enablement for the workload before it validates the question binding.
Emulator: 400 with Message "[Validation] Value at QuestionId failed to satisfy constraint: every question must be a question pillar <pillar> of lens <lens arn> asks, which <question id> is not" and Reason "FIELD_VALIDATION_FAILED" — it validates QuestionId first and never reports the Trusted Advisor precondition.
Why: the client is told its request is malformed when the real cause is a workload-level feature that is off, so it retries with different question ids forever.
Fix: ListCheckDetails' handler — order the Trusted Advisor enablement precondition ahead of question validation.
Traces: wellarchitected-workload-trusted-advisor-check-listings#task#2.

Cause 10 of 10: ListCheckSummaries reports the same wrong failure for the same precondition.
AWS: 400, Reason empty, Message "[Validation] Trusted advisor is not enabled for this workload."
Emulator: the same QuestionId constraint prose and Reason "FIELD_VALIDATION_FAILED".
Why/Fix: as Cause 9, in ListCheckSummaries' handler.
Traces: wellarchitected-workload-trusted-advisor-check-listings#task#3.

## Evidence
Cause 1: expected Message '[Validation] The validation of one or more fields has failed.' + Fields[0].Name 'Format'; actual Message '[Validation] The ReportFormat that was passed in is invalid.' + Fields[0].Name 'ReportFormat'.
Cause 2: expected Fields[0].Message 'PillarNotes contains one or more invalid pillar IDs. Valid pillar IDs are: [guidancepillar].' and the constant top-level Message; actual constraint-echo prose in both.
Cause 3/4: expected Reason '' and the JSON-envelope Message ('{"message":...,"fields":...,"reason":"FIELD_VALIDATION_FAILED"}'); actual Reason 'FIELD_VALIDATION_FAILED' and bare '[Validation] MaxResults must be between 1 and 50.'
Cause 5: expected Reason ''; actual 'FIELD_VALIDATION_FAILED'.
Cause 6: expected "[Validation] Invalid TemplateNamePrefix given (must be 1-128 characters, allowed characters are A-Z, 0-9, a-z, - _ . , : / ( ) @ ! & # + ' and \u2019)" and Reason ''; actual "[Validation] 1 validation error detected: Value 'tpl*prefix' at 'templateNamePrefix' failed to satisfy constraint: Member must satisfy regular expression pattern: ..." and Reason absent.
Cause 7: expected "[Validation] Invalid selectedChoiceId '<id>' provided." + Reason ''; actual constraint prose + Reason 'FIELD_VALIDATION_FAILED'.
Cause 8: expected status 400 with the MaxResults 1..10 envelope; actual status 200.
Cause 9/10: expected '[Validation] Trusted advisor is not enabled for this workload.' + Reason ''; actual QuestionId constraint prose + Reason 'FIELD_VALIDATION_FAILED'.

## Steps to Reproduce
Replay the wellarchitected wire fixtures and inspect these steps: wellarchitected-consolidated-report-formats#task#3 (GetConsolidatedReport with a bad Format), wellarchitected-review-template-lens-guidance-and-answers#task#11 (UpdateReviewTemplateLensReview with an unknown PillarNotes pillar), wellarchitected-profile-from-template-shares-and-deletion#task#5 and #task#7 (ListProfileShares MaxResults=0/oversized; CreateProfile with an unknown SelectedChoiceId), wellarchitected-review-template-lens-upgrade-and-shares#task#14 (ListTemplateShares MaxResults out of range), wellarchitected-share-invitations-scoped-listing#task#6 and #task#7 (ListShareInvitations MaxResults out of range; TemplateNamePrefix containing '*'), wellarchitected-custom-lens-share-listing#task#6 (ListLensShares MaxResults out of range), wellarchitected-workload-trusted-advisor-check-listings#task#2 and #task#3 (ListCheckDetails / ListCheckSummaries on a workload whose Trusted Advisor integration is off).
