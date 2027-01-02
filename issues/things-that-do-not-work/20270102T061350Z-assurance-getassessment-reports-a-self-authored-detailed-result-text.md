Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-control-assessment-start-read-and-list
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-control-assessment-start-read-and-list assurance-document-evidence-annotation-read assurance-single-control-assessment-run
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|GetAssessment|2xx->2xx|$.result
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 16ac5d2c5dac86c48d43a9d802923b42a30bdcab

# GetAssessment reports a self-authored detailed result text for a settled run

> _Note: this issue was identified against the code base at commit `16ac5d2c5dac86c48d43a9d802923b42a30bdcab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAssessment

## Description
One cause, in the assurance service's assessment-result wording.

Cause 1 of 1: GetAssessment answers HTTP 200 with the right assessment identity, the right AssessmentStatus and the right outcomePercentage -- none of those keys diverge -- but the value it puts in GetAssessmentOutput$result does not agree with the recorded response for the same settled run. Fixture assurance-control-assessment-start-read-and-list, step task#9 (the same cluster also covers assurance-document-evidence-annotation-read#task#10 and assurance-single-control-assessment-run#task#9).

AWS: Smithy (services/service-com-amazonaws-assurance-assurance/smithy-model/com-amazonaws-assurance-assurance.json) models GetAssessmentOutput$result as AssessmentResult, a @sensitive string, documented only as "The detailed result of the assessment"; the shape itself carries no prose doc and no constraints, and the operation is readonly with one published example. Because the member is @sensitive, the corpus does not publish the recorded text: the recorded expectation for $.result is carried as the shaped, value-unasserted marker '<shaped-not-asserted>', so this is recorded behavior only for the text. What the recording DOES pin down is that the emulator's value is not the one AWS serves for this member on a run whose status and outcomePercentage the emulator already reproduces exactly. Hypothesis: AWS's detailed result is not a single free-text counting sentence of the emulator's own wording -- the emulator's sentence is copied from the model's published example of this member rather than derived from what the service serves for an arbitrary run.

Emulator: for every settled run it synthesises one prose sentence of the form '<met> of <total> requirements met, <partial> partially met; <open-tasks clause>.', where the counts come from the requirement outcomes the run produced and the trailing clause is one of 'no open remediation tasks remain' / 'one open remediation task remains' / '<n> open remediation tasks remain'. On the replayed steps that renders as '0 of 1 requirements met, 0 partially met; one open remediation task remains.' (the 0/1/0/one here are this run's counts filling the emulator's template, not part of any requirement). The text is built by assessment_result() in this service's assessments state module, written onto the record by StoredAssessment::finish() when a due run is materialised, and handed back unchanged by the GetAssessment handler.

Why: a client that reads, logs, displays or asserts on the detailed result of an assessment gets a sentence AWS does not serve, on a response whose every other member is faithful -- so report renderers, compliance dashboards and test suites keyed on the AWS value diverge, while status and outcomePercentage look correct and hide the mismatch. The member is @sensitive, so the emulator is also emitting self-authored content in the one member AWS treats as sensitive.

Fix: the detailed-result wording for assessments -- the assessment_result() builder in this service's assessments state module and the StoredAssessment::finish() call that stores it; the GetAssessment handler itself only copies the stored value. No other open assurance issue covers this member: 20261228T164257Z-assurance-not-applicable-and-not-found-error-messages.md and 20261225T030449Z-assurance-getproject-not-found-error-names-the-environment-instead.md are about error-message wording, and the four assurance stub issues (GetTask, ListTasks, ListAssessmentJournalRecords, StartAssessmentReportExport) are unimplemented operations.

Traces: assurance-control-assessment-start-read-and-list#task#9 (representative), assurance-document-evidence-annotation-read#task#10, assurance-single-control-assessment-run#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200, data listener accepting):

divergence key service=assurance|GetAssessment|status=200->200|keys=$.result
  fixture assurance-control-assessment-start-read-and-list, step task#9
  cluster also covers: assurance-document-evidence-annotation-read#task#10, assurance-single-control-assessment-run#task#9 (affected_count 3)
  verdict: mismatch; expected HTTP 200, actual HTTP 200
  $.result: value_mismatch
    Expected (AWS, recorded): '<shaped-not-asserted>' -- AssessmentResult is @sensitive, so the corpus records the member as shaped and does not assert its literal text
    Actual (emulator):        '0 of 1 requirements met, 0 partially met; one open remediation task remains.'
  No other key of the response diverges: the HTTP status, $.status (AssessmentStatus) and $.outcomePercentage all match, so the emulator's scoring of the run agrees with AWS and only the detailed-result text does not.
  Fixed text vs variables in the emulator's template: '<met> of <total> requirements met, <partial> partially met; ' is fixed, the counts are taken from the run's requirement outcomes, and the trailing clause is selected by the number of outcomes that opened a remediation task. The literal 0/1/0/'one' in the recorded run are that run's values, not a requirement.
  Emulator source: assessment_result() at services/service-com-amazonaws-assurance-assurance/src/state/assessments.rs:470-504 (its own doc comment says the sentence is copied from the model's published example, "1 of 2 requirements met, 1 partially met; one open remediation task remains."), stored by StoredAssessment::finish() at services/service-com-amazonaws-assurance-assurance/src/state/assessments.rs:239-247, returned as-is by services/service-com-amazonaws-assurance-assurance/src/ops/get_assessment.rs:275-278.

## Steps to Reproduce
Fixture assurance-control-assessment-start-read-and-list, step task#9:
1. CreateEnvironment and capture environmentArn; CreateProject under that environment.
2. CreateFramework, CreateControlGroup, CreateControl with at least one requirement, PublishFramework, then EnableFramework for the project.
3. StartAssessment for that environmentArn/project/framework/frameworkVersion/controlId and capture the assessmentId.
4. Let the run fall due (any later read materialises it), then call GetAssessment with the same environmentArn/framework/frameworkVersion/controlId/project and that assessmentId.
5. Observe HTTP 200 with the correct status and outcomePercentage, but $.result carrying the emulator's own counting sentence ('<met> of <total> requirements met, <partial> partially met; one open remediation task remains.') instead of the detailed result AWS serves for this @sensitive member.

Re-replay assurance-control-assessment-start-read-and-list#task#9 (and the cluster's other members assurance-document-evidence-annotation-read#task#10 and assurance-single-control-assessment-run#task#9) to confirm the cause is closed.
