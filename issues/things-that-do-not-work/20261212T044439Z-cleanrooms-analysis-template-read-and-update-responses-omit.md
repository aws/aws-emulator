Issue-Source: trace-sweep-divergence
Issue-Trace: analysis-template-list-read-update
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: analysis-template-list-read-update cleanrooms-analysis-template-description-update-and-collaboration-listing cleanrooms-analysis-template-member-view-update-delete cleanrooms-analysis-template-membership-and-collaboration-views cleanrooms-collaboration-analysis-template-get
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|UpdateAnalysisTemplate|2xx->2xx|$.analysisTemplate.validations
Issue-Key: cleanrooms|GetCollaborationAnalysisTemplate|2xx->2xx|$.collaborationAnalysisTemplate.validations
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: cfd4ca4e93bcec8f793a88c7c969a0a067f76042

# cleanrooms analysis-template read and update responses omit the modeled validations list

> _Note: this issue was identified against the code base at commit `cfd4ca4e93bcec8f793a88c7c969a0a067f76042`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAnalysisTemplate

## Description
Two analysis-template response paths return a 200 whose analysis-template structure has no `validations` member at all. Clean Rooms always reports the differential-privacy validation it performed on a template, so the member is present (and non-empty) on every analysis-template read. This bundle has 2 causes; both must be closed.

Cause 1 of 2: UpdateAnalysisTemplate omits $.analysisTemplate.validations (fixture analysis-template-list-read-update, step task#7).
  AWS: Smithy: UpdateAnalysisTemplate output member `analysisTemplate` @required, target AnalysisTemplate; AnalysisTemplate.validations -> AnalysisTemplateValidationStatusDetailList, documented "Information about the validations performed on the analysis template"; AnalysisTemplateValidationStatusDetail.type @required (enum AnalysisTemplateValidationType: DIFFERENTIAL_PRIVACY), .status @required (enum AnalysisTemplateValidationStatus: VALID | INVALID | UNABLE_TO_VALIDATE), .reasons -> list of {message}. The recording shows AWS returning, for a template whose source does not name a configured table, exactly one entry: type DIFFERENTIAL_PRIVACY, status UNABLE_TO_VALIDATE, with a single reason whose fixed message text is "A configured table name is required." (a per-template recording in the same corpus shows the sibling fixed text "The analysis template can't be validated because this analysis template does not provide query text. Tables with differential privacy are only supported in analysis templates using text-based source." for a template with artifact source). The list is a function of the template's source/schema, not of the request's ids; nothing in the entry is a per-run value.
  Emulator: status 200, but `$.analysisTemplate.validations` is missing (replay detail: "expected [{'reasons': [{'message': 'A configured table name is required.'}], 'status': 'UNABLE_TO_VALIDATE', 'type': 'DIFFERENTIAL_PRIVACY'}], got None"). The update otherwise succeeds, so the member is dropped on the way out rather than the call failing.
  Why: a client that updates a template and then inspects `validations` to decide whether the template can be used with a differential-privacy-protected table sees an empty/absent list and reads that as "no validation problem". It then proceeds to run a protected query that AWS would have told it is not validatable, and the failure surfaces much later, at query time, with an unrelated error.
  Fix: the UpdateAnalysisTemplate handler's response projection for AnalysisTemplate — the same template-to-response mapping must compute and emit `validations` (type/status/reasons) rather than leaving the member unset.
  Traces: analysis-template-list-read-update#task#7 (representative; cluster also covers cleanrooms-analysis-template-description-update-and-collaboration-listing#task#5, cleanrooms-analysis-template-member-view-update-delete#task#5, cleanrooms-analysis-template-membership-and-collaboration-views#task#5).

Cause 2 of 2: GetCollaborationAnalysisTemplate omits $.collaborationAnalysisTemplate.validations (fixture cleanrooms-collaboration-analysis-template-get, step task#4).
  AWS: Smithy: GetCollaborationAnalysisTemplate (GET /collaborations/{collaborationIdentifier}/analysistemplates/{analysisTemplateArn}) output member `collaborationAnalysisTemplate` @required, target CollaborationAnalysisTemplate; CollaborationAnalysisTemplate.validations -> AnalysisTemplateValidationStatusDetailList, documented "The validations that were performed." The collaboration-scoped view of a template carries the same validation detail as the membership-scoped view, and the recording shows the same single entry (DIFFERENTIAL_PRIVACY / UNABLE_TO_VALIDATE / reason message "A configured table name is required.").
  Emulator: status 200 with `$.collaborationAnalysisTemplate.validations` missing (replay detail: expected the one-entry list above, got None).
  Why: a collaboration member that can only see the collaboration-scoped view cannot tell whether a partner's template is validatable, so it cannot pre-flight a differential-privacy query the way AWS lets it; the gap is invisible because the response is a 200 with an otherwise complete template.
  Fix: the GetCollaborationAnalysisTemplate handler's response projection for CollaborationAnalysisTemplate — populate `validations` from the stored template's validation state, shared with the membership-scoped projection.
  Traces: cleanrooms-collaboration-analysis-template-get#task#4.

Related open issues that do NOT cover these steps: "cleanrooms success responses omit modeled members and mis-populate derived fields" (20261209T181751Z-cleanrooms-success-responses-omit-modeled-members-and-mis.md) carries the CreateAnalysisTemplate validations omission, and "cleanrooms update paths discard the new value and skip two update-time validations" (20261209T181751Z-cleanrooms-update-paths-discard-the-new-value-and.md) carries the GetAnalysisTemplate one; neither carries the two replay keys above, so they are filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout:

Cause 1 — analysis-template-list-read-update#task#7, UpdateAnalysisTemplate, expected status 200 / actual 200:
  $.analysisTemplate.validations: missing (expected [{'reasons': [{'message': 'A configured table name is required.'}], 'status': 'UNABLE_TO_VALIDATE', 'type': 'DIFFERENTIAL_PRIVACY'}], got None)
  cluster of 4 steps (divergence_key service=cleanrooms|UpdateAnalysisTemplate|status=200->200|keys=$.analysisTemplate.validations)

Cause 2 — cleanrooms-collaboration-analysis-template-get#task#4, GetCollaborationAnalysisTemplate, expected status 200 / actual 200:
  $.collaborationAnalysisTemplate.validations: missing (expected [{'reasons': [{'message': 'A configured table name is required.'}], 'status': 'UNABLE_TO_VALIDATE', 'type': 'DIFFERENTIAL_PRIVACY'}], got None)
  cluster of 1 step (divergence_key service=cleanrooms|GetCollaborationAnalysisTemplate|status=200->200|keys=$.collaborationAnalysisTemplate.validations)

Model evidence: AnalysisTemplate.validations and CollaborationAnalysisTemplate.validations both target AnalysisTemplateValidationStatusDetailList, whose member requires `type` (DIFFERENTIAL_PRIVACY) and `status` (VALID|INVALID|UNABLE_TO_VALIDATE) and allows `reasons[].message`. The emulator emits neither member.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture `analysis-template-list-read-update` and inspect step `task#7` — create an analysis template under a membership whose source does not name a configured table, then PATCH /memberships/{membershipIdentifier}/analysistemplates/{analysisTemplateIdentifier} with a new description. The 200 body's `analysisTemplate` has no `validations` member; AWS returns one entry {type: DIFFERENTIAL_PRIVACY, status: UNABLE_TO_VALIDATE, reasons: [{message: "A configured table name is required."}]}.
3. Cause 2: replay fixture `cleanrooms-collaboration-analysis-template-get` and inspect step `task#4` — GET /collaborations/{collaborationIdentifier}/analysistemplates/{analysisTemplateArn} for that same template. The 200 body's `collaborationAnalysisTemplate` likewise has no `validations` member.
4. Both steps pass once the two projections emit the validations list with its type/status/reasons.
