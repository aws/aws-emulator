// SPDX-License-Identifier: CC0-1.0

//! The ASSESSMENTS a project runs against the controls of a framework version, and the
//! remediation TASKS the gaps they find open in that project.
//!
//! An assessment "begins for a control or framework"
//! (`smithy_query(query="doc",shape="StartAssessment")`) and belongs to the PROJECT it was
//! started for, so it is held under that project, keyed by the framework version, the control it
//! scored and the identifier it was minted with — the identity `GetAssessment` addresses
//! (`smithy_query(query="operation",operation="GetAssessment")`: every one of them is
//! `@required`). `AssessmentSummary$controlId` is `@required` too, so a run that names no control
//! scores one record per leaf control of the version rather than one frameworkwide record, and
//! each of those records is an assessment of its own control with an identifier of its own — which
//! is why `StartAssessmentOutput$assessmentId` is optional and a frameworkwide dispatch answers no
//! identifier at all.
//!
//! What a run SCORES is the project's own state. `EvidencePurpose$CONTROL_EVIDENCE` is "evidence
//! that supports controls. It can be linked to controls, manually or automatically, and
//! assessments evaluate it against the controls it is linked to", and `PutEvidenceInput$linkMode`
//! states the division of labour: "a link shows that the evidence is relevant to a control, not
//! that you meet the control. An assessment determines whether you meet the control." So a
//! requirement of a control the project holds assessable evidence for is MET, one of a control it
//! holds none for is NOT MET, and — `Requirement` being "a single check within a leaf control,
//! scored independently during an assessment" — the share of the requirements that still apply
//! which are met is the control's `outcomePercentage`.
//!
//! A gap opens a remediation task. `RequirementStatus$taskId` is "the identifier of the
//! remediation task for this requirement in the project, when one exists", and "findings,
//! assessment results, and remediation tasks reference the requirement by id"
//! (`smithy_query(query="doc",shape="Requirement",member="id")`) — so one requirement has one task
//! in one project, addressed within its control by the requirement's own identifier, and a later
//! run that finds the same gap again leaves the task the project already holds exactly as it is,
//! whatever state it has reached.
//!
//! A run TAKES TIME: `AssessmentStatus$IN_PROGRESS` is "the assessment is running", a state AWS
//! reports before any outcome exists. So a start records the instant its run falls due
//! ([`ASSESSMENT_RUN_SPAN`]) and every later call that reads what a run produced first
//! materialises the runs the clock has already made due
//! ([`StoredEnvironment::settle_due_assessments`]). Nothing waits for that instant and no run is
//! scored twice.

use std::time::{Duration, Instant};

use crate::ops::types::{AssessmentJournalRecord, Requirement, Task};
use crate::state::control_decisions::{self, ControlDecisions, ControlStatus};
use crate::state::evidence;
use crate::state::journal;
use crate::state::{Project, StoredEnvironment};

/// The event that started an assessment a `StartAssessment` call began.
///
/// `AssessmentTrigger$USER_ACTION` (`smithy_query(query="shape",shape="AssessmentTrigger")`): "A
/// `StartAssessment` call", which is the only way a run starts in this emulator — no schedule runs
/// one and no change detection does.
pub const TRIGGER_USER_ACTION: &str = "USER_ACTION";

/// The state of a run that has started and has produced no outcome yet.
///
/// `AssessmentStatus$IN_PROGRESS`: "The assessment is running."
pub const STATUS_IN_PROGRESS: &str = "IN_PROGRESS";

/// The state of a run that finished with every applicable requirement met.
///
/// `AssessmentStatus$FINISHED`: "The assessment finished with a score of 100 and no open tasks."
pub const STATUS_FINISHED: &str = "FINISHED";

/// The state of a run that finished with a requirement it could not show was met.
///
/// `AssessmentStatus$NEEDS_ATTENTION`: "The assessment finished with a score below 100 and has
/// open tasks."
pub const STATUS_NEEDS_ATTENTION: &str = "NEEDS_ATTENTION";

/// The state of a run of a control that does not apply to the project at all.
///
/// `AssessmentStatus$NOT_APPLICABLE`: "The control doesn't apply ... This status isn't a score of
/// 0", so such a run reports no score beside it.
pub const STATUS_NOT_APPLICABLE: &str = "NOT_APPLICABLE";

/// The effective compliance status of a control whose most recent run met every applicable
/// requirement (`ComplianceStatus$COMPLIANT`: "Every applicable requirement is met").
pub const COMPLIANCE_COMPLIANT: &str = "COMPLIANT";

/// The effective compliance status of a control whose most recent run did not
/// (`ComplianceStatus$NEEDS_ATTENTION`: "At least one applicable requirement is not met").
pub const COMPLIANCE_NEEDS_ATTENTION: &str = "NEEDS_ATTENTION";

/// The outcome of a requirement a run showed to be met
/// (`RequirementComplianceStatus$MET`: "The requirement is met").
pub const REQUIREMENT_MET: &str = "met";

/// The outcome of a requirement a run showed to be partly met
/// (`RequirementComplianceStatus$PARTIAL`: "The requirement is partially met").
pub const REQUIREMENT_PARTIAL: &str = "partial";

/// The outcome of a requirement a run did not show to be met
/// (`RequirementComplianceStatus$NOT_MET`: "The requirement isn't met").
pub const REQUIREMENT_NOT_MET: &str = "not_met";

/// The lifecycle state a remediation task is opened in
/// (`smithy_query(query="shape",shape="TaskStatus")`: `OPEN`, before anyone works it).
pub const TASK_STATUS_OPEN: &str = "OPEN";

/// The score of a control every applicable requirement of which is met — the full
/// `outcomePercentage`, which `AssessmentStatus` words as "a score of 100".
pub const FULL_SCORE: f32 = 100.0;

/// How long a run takes before its outcome falls due.
///
/// No AWS document states the duration of a run, so this is the span this emulator chooses. It is
/// not zero: `AssessmentStatus$IN_PROGRESS` ("the assessment is running") is a state AWS reports,
/// so a caller that reads straight after a start sees the run in progress rather than an outcome
/// that appeared with no run behind it.
pub const ASSESSMENT_RUN_SPAN: Duration = Duration::from_secs(3);

/// How many assessment records one project may hold.
///
/// `AssessmentSummaryList` is `@length ..1000` and `ListAssessmentsInput$maxResults` ranges to
/// 1000, so a project's whole history of runs is a value this service can report in one page;
/// past that a start is refused rather than growing this process's memory without bound.
pub const MAX_ASSESSMENTS_PER_PROJECT: usize = 1000;

/// What a project holds one assessment record under: the framework name, its version, the control
/// the record scored and the identifier of the run it belongs to — the identity `GetAssessment`
/// addresses one by.
pub type AssessmentKey = (String, String, String, String);

/// What a project holds one task under: the framework name, its version, the control the task is
/// about and the task's own identifier — the identity `GetTask` and `TaskKey` address one by.
pub type TaskKey = (String, String, String, String);

/// That assessment key, from the members a request carries.
pub fn assessment_key(
    framework: &str,
    version: &str,
    control_id: &str,
    assessment_id: &str,
) -> AssessmentKey {
    (
        framework.to_string(),
        version.to_string(),
        control_id.to_string(),
        assessment_id.to_string(),
    )
}

/// The identifier of the remediation task a gap in `requirement_id` opens.
///
/// "Findings, assessment results, and remediation tasks reference the requirement by id"
/// (`smithy_query(query="doc",shape="Requirement",member="id")`), and a task is addressed within
/// the same control the requirement is, so the requirement's own identifier is what names its one
/// task: a second run that finds the same gap addresses the task the first run opened instead of
/// opening another.
pub fn remediation_task_id(requirement_id: &str) -> String {
    requirement_id.to_string()
}

/// The outcome one run produced for one requirement of the control it scored.
#[derive(Debug, Clone)]
pub struct RequirementOutcome {
    /// The requirement this outcome is about, by the identifier its control issued for it.
    pub requirement_id: String,
    /// Whether the run showed the requirement to be met.
    pub met: bool,
    /// "The evaluator's explanation of the outcome from the most recent assessment"
    /// (`RequirementStatus$rationale`), which names the state the outcome was read from.
    pub rationale: String,
    /// The remediation task this outcome opened, absent for a requirement that is met — a met
    /// requirement has nothing to remediate.
    pub task_id: Option<String>,
}

impl RequirementOutcome {
    /// The outcome as `RequirementStatus$status` reports it.
    pub fn status(&self) -> &'static str {
        if self.met {
            REQUIREMENT_MET
        } else {
            REQUIREMENT_NOT_MET
        }
    }
}

/// What one run of one control produced: its state, its score and the outcome of each requirement
/// it scored.
#[derive(Debug, Clone)]
pub struct ScoredControl {
    /// The state the run reached (`AssessmentStatus`).
    pub status: String,
    /// "The compliance percentage that the most recent assessment of the control calculated"
    /// (`GetControlStatusOutput$outcomePercentage`) — absent for a run that produced no outcome at
    /// all, which `AssessmentStatus` says of `NOT_APPLICABLE` is "not a score of 0".
    pub outcome_percentage: Option<f32>,
    /// One entry per requirement the run scored, in the order the control holds them.
    pub requirement_outcomes: Vec<RequirementOutcome>,
}

/// One assessment record: the run it belongs to, the control it scored and what the scoring found.
#[derive(Debug, Clone)]
pub struct StoredAssessment {
    /// "The identifier of the newly started assessment" (`StartAssessmentOutput$assessmentId`),
    /// shared by every record of one run.
    pub assessment_id: String,
    /// The control this record scored, within the framework version the key names.
    pub control_id: String,
    /// "The optional user-provided context or guidance for the assessment evaluation"
    /// (`StartAssessmentInput$context`), as the start supplied it.
    pub context: Option<String>,
    /// "The event that started an assessment" (`AssessmentSummary$trigger`).
    pub trigger: String,
    /// When the run was started (`AssessmentSummary$createdAt`).
    pub created_at: ::aws_smithy_types::DateTime,
    /// When the record was last written (`AssessmentSummary$updatedAt`) — the start, and then the
    /// instant its outcome was materialised.
    pub updated_at: ::aws_smithy_types::DateTime,
    /// The order the runs of one project were started in, which is what makes "the most recent
    /// assessment of the control" ([`Project::latest_assessment`]) a question with one answer
    /// however coarse the clock is.
    pub sequence: u64,
    /// The state the record is in (`AssessmentStatus`).
    pub status: String,
    /// The score the run calculated, absent until it produced one.
    pub outcome_percentage: Option<f32>,
    /// The outcome of each requirement the run scored — empty until the run produced them.
    pub requirement_outcomes: Vec<RequirementOutcome>,
    /// "The identifier of the agent invocation that produced the record"
    /// (`AssessmentJournalRecord$invocationId`) — this record's own run of this control, which every
    /// record of its journal carries.
    pub invocation_id: String,
    /// The journal this run has written so far, in the order it wrote it
    /// ([`crate::state::journal`]).
    pub journal: Vec<AssessmentJournalRecord>,
    /// "The detailed result of the assessment" (`GetAssessmentOutput$result`), as the run that
    /// produced the outcomes above counted them — `None` until the run has produced an outcome at
    /// all.
    pub result: Option<String>,
    /// The instant this run's outcome falls due, and `None` once it has been materialised.
    pub finishes_at: Option<Instant>,
}

impl StoredAssessment {
    /// Whether this run is still owed its outcome and the clock has reached the instant it is
    /// owed at.
    pub fn is_due(&self, now: Instant) -> bool {
        self.finishes_at.is_some_and(|due| now >= due)
    }

    /// Record what the run found, which is what every later read of it reports, and append the
    /// trace of the phases that produced it to this run's journal.
    pub fn finish(
        &mut self,
        scored: ScoredControl,
        at: ::aws_smithy_types::DateTime,
        journal: Vec<AssessmentJournalRecord>,
    ) {
        self.result = Some(assessment_result(&scored));
        self.status = scored.status;
        self.outcome_percentage = scored.outcome_percentage;
        self.requirement_outcomes = scored.requirement_outcomes;
        self.journal.extend(journal);
        self.updated_at = at;
        self.finishes_at = None;
    }

    /// The outcome this record holds for `requirement_id`, if the run scored it.
    pub fn outcome(&self, requirement_id: &str) -> Option<&RequirementOutcome> {
        self.requirement_outcomes
            .iter()
            .find(|outcome| outcome.requirement_id == requirement_id)
    }
}

/// One assessment a start begins: the control it scores and the identity it was minted with.
#[derive(Debug, Clone)]
pub struct StartedAssessment {
    /// The control this assessment scores.
    pub control_id: String,
    /// The identifier this assessment is addressed by.
    pub assessment_id: String,
    /// Where it sits in the order this store's runs were started in.
    pub sequence: u64,
}

/// One run as a start asks for it: the framework version it is against, the assessments it begins
/// and when it started.
#[derive(Debug, Clone)]
pub struct AssessmentRun {
    /// The framework the run is against.
    pub framework: String,
    /// That framework's version.
    pub framework_version: String,
    /// What the run begins: one assessment of the control the start named, or one assessment of
    /// each leaf control of the version when it named none.
    pub started: Vec<StartedAssessment>,
    /// The context the start supplied.
    pub context: Option<String>,
    /// When the run started.
    pub started_at: ::aws_smithy_types::DateTime,
    /// The instant its outcome falls due.
    pub finishes_at: Instant,
}

impl Project {
    /// Record `run`: one assessment of each control it covers, each in progress until its outcome
    /// falls due.
    pub fn start_assessment(&mut self, run: AssessmentRun) {
        for started in run.started {
            let key = assessment_key(
                &run.framework,
                &run.framework_version,
                &started.control_id,
                &started.assessment_id,
            );
            // Each control of a run is evaluated on its own, so each is its own agent invocation —
            // and the run having begun, the first phase of that invocation has begun with it.
            let invocation_id = journal::invocation_id(started.sequence);
            let journal = journal::opening_records(&invocation_id, run.started_at);
            self.assessments.insert(
                key,
                StoredAssessment {
                    assessment_id: started.assessment_id,
                    control_id: started.control_id,
                    context: run.context.clone(),
                    trigger: TRIGGER_USER_ACTION.to_string(),
                    created_at: run.started_at,
                    updated_at: run.started_at,
                    sequence: started.sequence,
                    status: STATUS_IN_PROGRESS.to_string(),
                    outcome_percentage: None,
                    requirement_outcomes: Vec::new(),
                    invocation_id,
                    journal,
                    result: None,
                    finishes_at: Some(run.finishes_at),
                },
            );
        }
    }

    /// "The most recent assessment of the control" in this project
    /// (`GetControlStatusOutput$lastAssessmentId`) — the record of the last run started against
    /// `control_id` of that framework version, and `None` when no run has covered it.
    pub fn latest_assessment(
        &self,
        framework: &str,
        version: &str,
        control_id: &str,
    ) -> Option<&StoredAssessment> {
        self.assessments
            .iter()
            .filter(|((held_framework, held_version, held_control, _), _)| {
                held_framework == framework && held_version == version && held_control == control_id
            })
            .map(|(_, assessment)| assessment)
            .max_by_key(|assessment| assessment.sequence)
    }

    /// How many assessment records this project holds, which [`MAX_ASSESSMENTS_PER_PROJECT`]
    /// bounds.
    pub fn assessments_held(&self) -> usize {
        self.assessments.len()
    }

    /// The evidence item of this project that an assessment of the control `control_id` of that
    /// framework version evaluates — `None` when the project holds none for it.
    ///
    /// The first of the documents the run reads ([`Project::supporting_documents`]), which is the
    /// one an outcome of that control is explained by.
    pub fn supporting_evidence(
        &self,
        framework: &str,
        version: &str,
        control_id: &str,
    ) -> Option<&str> {
        self.supporting_documents(framework, version, control_id)
            .first()
            .map(|(evidence_id, _)| *evidence_id)
    }

    /// The evidence documents of this project that an assessment of the control `control_id` of that
    /// framework version reads, each as the identifier it is held under and the title of the version
    /// read, in the order the project holds them.
    ///
    /// `EvidencePurpose$CONTROL_EVIDENCE`: "assessments evaluate it against the controls it is
    /// linked to", and only an ASSESSABLE version is evaluated at all
    /// ([`evidence::EvidenceVersion::is_assessable`]), so a document whose newest version is
    /// blocked supports nothing. The newest version is the one read, because that is the document
    /// as it now stands.
    pub fn supporting_documents(
        &self,
        framework: &str,
        version: &str,
        control_id: &str,
    ) -> Vec<(&str, &str)> {
        self.evidence
            .values()
            .filter(|item| item.purpose == evidence::PURPOSE_CONTROL_EVIDENCE)
            .filter_map(|item| {
                let newest = item.latest()?;
                let linked = newest.is_assessable()
                    && newest.linked_controls.iter().any(|link| {
                        link.framework == framework
                            && link.framework_version == version
                            && link.control_id == control_id
                    });
                linked.then_some((item.evidence_id.as_str(), newest.title.as_str()))
            })
            .collect()
    }
}

/// What one run finds for a control with `requirements`, under the decisions the project holds on
/// it and the evidence it holds for it.
///
/// Every requirement that still applies is scored — a requirement, or a control, declared not
/// applicable is excluded from the outcome (`StatusOverrideType$NOT_APPLICABLE`: "excludes the
/// control or requirement from the project's outcome") — and the share of them that is met is the
/// score. A control nothing applies to is `NOT_APPLICABLE` and deliberately unscored; a control
/// with no requirements has nothing to score, so its run finishes having produced no outcome,
/// which `ComplianceStatus$NOT_ASSESSED` words as "no finished assessment has produced an outcome
/// for the control".
pub fn score_control(
    control_id: &str,
    requirements: &[Requirement],
    decisions: Option<&ControlDecisions>,
    supporting_evidence: Option<&str>,
) -> ScoredControl {
    let excluded_by_control = decisions.is_some_and(|held| held.control.is_some());
    let applicable: Vec<&Requirement> = requirements
        .iter()
        .filter(|requirement| {
            !excluded_by_control
                && decisions.is_none_or(|held| !held.requirements.contains_key(&requirement.id))
        })
        .collect();

    // A control the project excludes, or one every requirement of which it excludes, applies to
    // nothing the run could score.
    if excluded_by_control || (!requirements.is_empty() && applicable.is_empty()) {
        return ScoredControl {
            status: STATUS_NOT_APPLICABLE.to_string(),
            outcome_percentage: None,
            requirement_outcomes: Vec::new(),
        };
    }

    let requirement_outcomes: Vec<RequirementOutcome> = applicable
        .iter()
        .map(|requirement| match supporting_evidence {
            Some(evidence_id) => RequirementOutcome {
                requirement_id: requirement.id.clone(),
                met: true,
                rationale: met_rationale(evidence_id, control_id),
                task_id: None,
            },
            None => RequirementOutcome {
                requirement_id: requirement.id.clone(),
                met: false,
                rationale: unmet_rationale(control_id),
                task_id: Some(remediation_task_id(&requirement.id)),
            },
        })
        .collect();

    let met = requirement_outcomes
        .iter()
        .filter(|outcome| outcome.met)
        .count();
    let outcome_percentage = met_share(met, requirement_outcomes.len());
    let status = if outcome_percentage.is_some_and(|score| score < FULL_SCORE) {
        STATUS_NEEDS_ATTENTION
    } else {
        STATUS_FINISHED
    };

    ScoredControl {
        status: status.to_string(),
        outcome_percentage,
        requirement_outcomes,
    }
}

/// The share of `scored` requirement outcomes that are met, as a percentage — the one reading of
/// "the compliance percentage that the most recent assessment of the control calculated"
/// (`GetControlStatusOutput$outcomePercentage`), used both where a run calculates it and where its
/// journal reports what the audit recounted.
///
/// `None` where the run scored nothing at all: it finishes without a score rather than with a full
/// or an empty one, which `AssessmentStatus$NOT_APPLICABLE` words as "not a score of 0". The share
/// is counted into `u16` and widened from there, which is exact: a control holds at most as many
/// requirements as `RequirementStatusList` carries (`@length ..100`).
pub fn met_share(met: usize, scored: usize) -> Option<f32> {
    (scored > 0).then(|| {
        let scored = u16::try_from(scored).unwrap_or(u16::MAX);
        let met = u16::try_from(met).unwrap_or(u16::MAX);
        FULL_SCORE * f32::from(met) / f32::from(scored)
    })
}

/// How a run explains a requirement it found MET: the document the project holds for the control,
/// which is what an assessment of that control evaluates.
pub fn met_rationale(evidence_id: &str, control_id: &str) -> String {
    format!(
        "Evidence {evidence_id} is linked to control {control_id} in this project and was \
         evaluated against it."
    )
}

/// How a run explains a requirement it could NOT find met: the project holds no document the
/// assessment of that control could evaluate.
pub fn unmet_rationale(control_id: &str) -> String {
    format!(
        "This project holds no assessable evidence linked to control {control_id}, so the \
         requirement was not shown to be met."
    )
}

/// "The detailed result of the assessment" (`GetAssessmentOutput$result`) a settled run reports:
/// how many of the requirements it scored were met, how many only partly, and how many remediation
/// tasks its gaps leave open — the summary the model's own published example of this member words
/// ("1 of 2 requirements met, 1 partially met; one open remediation task remains."), with every
/// count taken from the outcomes this run produced.
///
/// A run that has produced no outcome has none of those counts, so it reports no detailed result
/// at all ([`StoredAssessment::finish`] is what words one).
pub fn assessment_result(scored: &ScoredControl) -> String {
    let total = scored.requirement_outcomes.len();
    let met = scored
        .requirement_outcomes
        .iter()
        .filter(|outcome| outcome.status() == REQUIREMENT_MET)
        .count();
    // `RequirementComplianceStatus$PARTIAL` ("the requirement is partially met") is a state a
    // requirement can be reported in, so the summary counts it; an outcome of this emulator is met
    // or not met, which is what makes the count what it is.
    let partial = scored
        .requirement_outcomes
        .iter()
        .filter(|outcome| outcome.status() == REQUIREMENT_PARTIAL)
        .count();
    let open = scored
        .requirement_outcomes
        .iter()
        .filter(|outcome| outcome.task_id.is_some())
        .count();
    let tasks = match open {
        0 => "no open remediation tasks remain".to_string(),
        1 => "one open remediation task remains".to_string(),
        open => format!("{open} open remediation tasks remain"),
    };
    format!("{met} of {total} requirements met, {partial} partially met; {tasks}.")
}

/// The title of the remediation task a gap opens: the requirement it is about, which is what the
/// task references it by.
pub fn remediation_task_title(requirement_id: &str) -> String {
    format!("Remediate requirement {requirement_id}")
}

/// How this service states that the framework version a start addressed holds no leaf control for
/// a run to score.
///
/// A framework version is publishable, and so assessable, once it holds any node of a control tree
/// (`crate::state::empty_framework_message` is what refuses a publish of one holding none), but
/// only a LEAF control carries the requirements a run scores and only a leaf control is what
/// `AssessmentSummary$controlId` names a record by — so a version holding groups alone has nothing
/// for a run to produce an outcome about. The sentence names the identity the request addressed.
pub fn no_assessable_controls_message(framework: &str, version: &str) -> String {
    format!("Framework {framework} version {version} holds no controls to assess.")
}

/// Whether `assessment_id` is in the form an assessment of this service is named by.
///
/// `AssessmentId` is `@length 1..128, @pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_]*$`
/// (`smithy_query(query="shape",shape="AssessmentId")`), but the identifier an assessment actually
/// carries is the all-digit number its start minted — the form the model's own examples of
/// `StartAssessment`, `GetAssessment` and `ListAssessments` all show
/// (`crate::state::ComAmazonawsAssuranceAssuranceState::next_assessment_identity`) — so a value the
/// modelled pattern admits but no assessment could ever carry is MALFORMED rather than absent — a
/// distinction a reader has to be able to make.
pub fn names_an_assessment(assessment_id: &str) -> bool {
    !assessment_id.is_empty() && assessment_id.bytes().all(|byte| byte.is_ascii_digit())
}

/// How this service states that the identifier a read addressed an assessment by is not in the
/// form an assessment is named by.
///
/// The whole sentence is fixed text for this error class: `assessmentId` is the input member the
/// rule is about, and nothing of the request — in particular not the rejected value — is part of
/// it.
pub fn invalid_assessment_id_message() -> String {
    "Invalid assessmentId format".to_string()
}

/// How this service states that the assessment a read addressed is none this project holds.
///
/// The sentence is fixed in full and names no identifier: the members of an assessment's identity
/// are reported as their own resources when THEY are missing, and which identifier was asked for
/// is the request's own, not something the answer restates.
pub fn assessment_not_found_message() -> String {
    "Assessment not found".to_string()
}

/// How this service states that a project holds as many assessment records as it may.
///
/// The sentence names the project the start addressed and the bound it is held to
/// ([`MAX_ASSESSMENTS_PER_PROJECT`]), in the form this service's other quota refusals state.
pub fn assessment_quota_message(project: &str) -> String {
    format!(
        "Project {project} holds the maximum of {MAX_ASSESSMENTS_PER_PROJECT} assessments; no \
         further assessment can be started for it."
    )
}

/// How this service states that the framework version a start addressed is not enabled in the
/// project it addressed.
///
/// A framework is enabled "for a project in a governance environment"
/// (`smithy_query(query="doc",shape="EnableFramework")`) and `EnableFrameworkInput$assessmentMode`
/// is "the way that assessments run for the framework", so a version the project does not assess
/// against has no assessment of its controls to start. The sentence names the identity the request
/// addressed and the call that resolves it, as this service's other refusals of an unenabled
/// version do.
pub fn framework_not_enabled_message(framework: &str, version: &str, project: &str) -> String {
    format!(
        "Framework {framework} version {version} is not enabled in project {project}. Enable it \
         before starting an assessment of its controls."
    )
}

impl StoredEnvironment {
    /// Materialise every assessment of this environment whose run the clock has already made due:
    /// score the control the record is about from the project's own state, open a remediation task
    /// for each gap, and write the outcome onto the record.
    ///
    /// Called by every operation that reads or writes what a run produced, BEFORE it reads
    /// anything — the transition is owed at its due instant whether or not anybody calls, so the
    /// call that first arrives after it is the one that records it, and a record already
    /// materialised is left alone.
    pub fn settle_due_assessments(&mut self, now: Instant, at: ::aws_smithy_types::DateTime) {
        let Self {
            environment,
            projects,
            frameworks,
        } = self;
        let environment_id = environment.environment_id.clone();
        for project in projects.values_mut() {
            let due: Vec<AssessmentKey> = project
                .assessments
                .iter()
                .filter(|(_, assessment)| assessment.is_due(now))
                .map(|(key, _)| key.clone())
                .collect();
            for key in due {
                let (framework, version, control_id, _) = key.clone();
                // What the run scores comes from the framework version the control belongs to;
                // the control tree of a version an assessment can run against is published, so it
                // is the same tree the start resolved.
                let control = frameworks
                    .get(&(framework.clone(), version.clone()))
                    .and_then(|held| held.controls.get(&control_id));
                let requirements = control
                    .and_then(|control| control.requirements.clone())
                    .unwrap_or_default();
                let workflow_type = control.map(|control| control.workflow_type.clone());
                let decisions = project
                    .control_decisions
                    .get(&control_decisions::control_key(
                        &framework,
                        &version,
                        &control_id,
                    ))
                    .cloned();
                let support = project
                    .supporting_evidence(&framework, &version, &control_id)
                    .map(str::to_string);
                // The documents that evidence is held as, by title: the sources the run's analysis
                // of this control read.
                let sources: Vec<String> = project
                    .supporting_documents(&framework, &version, &control_id)
                    .into_iter()
                    .map(|(_, title)| title.to_string())
                    .collect();
                let scored = score_control(
                    &control_id,
                    &requirements,
                    decisions.as_ref(),
                    support.as_deref(),
                );

                // The rest of this invocation's trace: the steps the run took after the phase its
                // start opened, continuing that journal where the start left it.
                let (invocation_id, written) = project
                    .assessments
                    .get(&key)
                    .map(|held| (held.invocation_id.clone(), held.journal.len()))
                    .unwrap_or_default();
                let trace = journal::RunTrace {
                    framework: &framework,
                    framework_version: &version,
                    control_id: &control_id,
                    project: &project.name,
                    workflow_type: workflow_type.as_deref(),
                    requirements: &requirements,
                    decisions: decisions.as_ref(),
                    evidence_id: support.as_deref(),
                    sources: &sources,
                    scored: &scored,
                }
                .settlement_records(&invocation_id, written, at);

                // A gap is a task of the PROJECT, so it outlives the run that opened it: a run
                // that finds the same gap again addresses the task already there rather than
                // opening a second one or reopening a task someone closed.
                for outcome in &scored.requirement_outcomes {
                    let Some(task_id) = outcome.task_id.clone() else {
                        continue;
                    };
                    let description = requirements
                        .iter()
                        .find(|requirement| requirement.id == outcome.requirement_id)
                        .map(|requirement| requirement.description.clone());
                    project
                        .tasks
                        .entry((
                            framework.clone(),
                            version.clone(),
                            control_id.clone(),
                            task_id.clone(),
                        ))
                        .or_insert_with(|| Task {
                            environment: environment_id.clone(),
                            project: project.name.clone(),
                            framework: framework.clone(),
                            framework_version: version.clone(),
                            control_id: control_id.clone(),
                            task_id,
                            title: remediation_task_title(&outcome.requirement_id),
                            description,
                            status: TASK_STATUS_OPEN.to_string(),
                            // The run opened it, and the run is this service's own work rather
                            // than the caller's, so the principal that created the task is the
                            // service itself.
                            created_by: Some(crate::state::SERVICE_PRINCIPAL.to_string()),
                            // No deadline and no priority: neither is a value an assessment
                            // decides, and the model declares a default for neither. `UpdateTask`
                            // is what sets them.
                            due_at: None,
                            priority: None,
                            created_at: Some(at),
                            updated_at: Some(at),
                        });
                }

                if let Some(assessment) = project.assessments.get_mut(&key) {
                    assessment.finish(scored, at, trace);
                }
            }
        }
    }
}

/// Report `reported` — the status the project's DECISIONS give a control — as the control's most
/// recent assessment leaves it.
///
/// The status "combines the most recent assessment of the control with the not-applicable
/// decisions that you declare" (`smithy_query(query="doc",shape="GetControlStatus")`): a control
/// the project excludes stays `NOT_APPLICABLE` whatever a run found, and otherwise the score that
/// run calculated decides between `COMPLIANT` and `NEEDS_ATTENTION`. A requirement keeps the task
/// its gap opened even once a decision excludes it, because the task exists in the project either
/// way — `RequirementStatus$taskId` is reported "when one exists ... in any state".
pub fn apply_assessment(reported: &mut ControlStatus, assessment: &StoredAssessment) {
    for requirement in &mut reported.requirement_statuses {
        let Some(outcome) = assessment.outcome(&requirement.requirement_id) else {
            continue;
        };
        requirement.task_id = outcome.task_id.clone();
        // A requirement the project excludes NOW reports that it does not apply, whatever the run
        // found for it: `RequirementStatus$status` is "not_applicable when the requirement or its
        // control is declared not applicable".
        if requirement.status == control_decisions::REQUIREMENT_NOT_APPLICABLE {
            continue;
        }
        requirement.status = outcome.status().to_string();
        requirement.rationale = Some(outcome.rationale.clone());
    }

    let scored = assessment
        .outcome_percentage
        .filter(|_| reported.status != control_decisions::STATUS_NOT_APPLICABLE);
    if let Some(score) = scored {
        reported.status = if score < FULL_SCORE {
            COMPLIANCE_NEEDS_ATTENTION
        } else {
            COMPLIANCE_COMPLIANT
        }
        .to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One requirement of a control, by id.
    fn requirement(id: &str) -> Requirement {
        Requirement {
            id: id.to_string(),
            description: format!("what {id} checks"),
        }
    }

    /// One decision, as a declaration would have stored it.
    fn decision() -> control_decisions::Decision {
        control_decisions::Decision {
            justification: "handled by the processor".to_string(),
            declared_by: "arn:aws:iam::000000000000:user/emulator".to_string(),
            declared_at: ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
        }
    }

    /// RULE: a run scores every requirement that still applies to the project — met where the
    /// project holds evidence linked to the control, not met otherwise — and the share that is met
    /// is the score, while a control nothing applies to is not scored at all.
    ///
    /// The rows span what the rule generalises over: how many requirements the control has (none,
    /// one, several), how many of them a decision excludes, and whether the project holds evidence
    /// for the control.
    #[test]
    fn a_run_scores_the_requirements_that_still_apply() {
        /// One case: its name, the control's requirements, the requirements excluded by a
        /// decision, whether the control itself is excluded, whether evidence supports it, the
        /// state the run reaches, the score, and how many requirements it scored.
        type Case = (
            &'static str,
            Vec<Requirement>,
            Vec<&'static str>,
            bool,
            bool,
            &'static str,
            Option<f32>,
            usize,
        );

        let rows: Vec<Case> = vec![
            (
                "no requirements at all",
                Vec::new(),
                Vec::new(),
                false,
                false,
                STATUS_FINISHED,
                None,
                0,
            ),
            (
                "one requirement and no evidence",
                vec![requirement("PAY-1.1-R1")],
                Vec::new(),
                false,
                false,
                STATUS_NEEDS_ATTENTION,
                Some(0.0),
                1,
            ),
            (
                "one requirement with evidence",
                vec![requirement("PAY-1.1-R1")],
                Vec::new(),
                false,
                true,
                STATUS_FINISHED,
                Some(100.0),
                1,
            ),
            (
                "four requirements with evidence",
                (1..=4)
                    .map(|number| requirement(&format!("PAY-1.1-R{number}")))
                    .collect(),
                Vec::new(),
                false,
                true,
                STATUS_FINISHED,
                Some(100.0),
                4,
            ),
            (
                "three requirements, one excluded, no evidence",
                (1..=3)
                    .map(|number| requirement(&format!("PAY-1.1-R{number}")))
                    .collect(),
                vec!["PAY-1.1-R2"],
                false,
                false,
                STATUS_NEEDS_ATTENTION,
                Some(0.0),
                2,
            ),
            (
                "every requirement excluded",
                vec![requirement("PAY-1.1-R1"), requirement("PAY-1.1-R2")],
                vec!["PAY-1.1-R1", "PAY-1.1-R2"],
                false,
                true,
                STATUS_NOT_APPLICABLE,
                None,
                0,
            ),
            (
                "the control itself excluded",
                vec![requirement("PAY-1.1-R1")],
                Vec::new(),
                true,
                true,
                STATUS_NOT_APPLICABLE,
                None,
                0,
            ),
        ];

        for (case, requirements, excluded, control_excluded, supported, status, score, scored) in
            rows
        {
            let mut decisions = ControlDecisions::default();
            if control_excluded {
                decisions.control = Some(decision());
            }
            for requirement_id in &excluded {
                decisions
                    .requirements
                    .insert((*requirement_id).to_string(), decision());
            }
            let answered = score_control(
                "PAY-1.1",
                &requirements,
                Some(&decisions),
                supported.then_some("assurance://policy"),
            );
            assert_eq!(
                answered.status, status,
                "case {case:?}: expected the run to reach {status}, got {:?}",
                answered.status
            );
            assert_eq!(
                answered.outcome_percentage, score,
                "case {case:?}: expected the score {score:?}, got {:?}",
                answered.outcome_percentage
            );
            assert_eq!(
                answered.requirement_outcomes.len(),
                scored,
                "case {case:?}: expected {scored} requirements scored, got {:?}",
                answered.requirement_outcomes
            );
            for outcome in &answered.requirement_outcomes {
                assert_eq!(
                    outcome.met,
                    supported,
                    "case {case:?}: expected every scored requirement to be met={supported}, got \
                     {outcome:?}"
                );
                assert_eq!(
                    outcome.task_id.is_some(),
                    !supported,
                    "case {case:?}: expected a remediation task exactly for a gap, got {outcome:?}"
                );
                assert!(
                    !excluded.contains(&outcome.requirement_id.as_str()),
                    "case {case:?}: expected an excluded requirement not to be scored, got \
                     {outcome:?}"
                );
            }
        }
    }

    /// RULE: a run that has not reached its due instant is not materialised, and one that has is
    /// materialised exactly once.
    #[test]
    fn a_run_is_due_only_once_its_instant_has_arrived() {
        let started = Instant::now();
        let mut assessment = StoredAssessment {
            assessment_id: "1700000000000".to_string(),
            control_id: "PAY-1.1".to_string(),
            context: None,
            trigger: TRIGGER_USER_ACTION.to_string(),
            created_at: ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
            updated_at: ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
            sequence: 1,
            status: STATUS_IN_PROGRESS.to_string(),
            outcome_percentage: None,
            requirement_outcomes: Vec::new(),
            invocation_id: journal::invocation_id(1),
            journal: Vec::new(),
            result: None,
            finishes_at: Some(started + ASSESSMENT_RUN_SPAN),
        };

        // (case, the instant read, whether the outcome is due)
        let rows = [
            ("the instant it started", started, false),
            (
                "a moment before it is due",
                started + ASSESSMENT_RUN_SPAN - Duration::from_millis(1),
                false,
            ),
            ("the instant it is due", started + ASSESSMENT_RUN_SPAN, true),
            (
                "long after it is due",
                started + ASSESSMENT_RUN_SPAN + Duration::from_secs(3_600),
                true,
            ),
        ];
        for (case, read, due) in rows {
            assert_eq!(
                assessment.is_due(read),
                due,
                "case {case:?}: expected is_due={due}, got {:?}",
                assessment.is_due(read)
            );
        }

        assessment.finish(
            ScoredControl {
                status: STATUS_FINISHED.to_string(),
                outcome_percentage: Some(FULL_SCORE),
                requirement_outcomes: Vec::new(),
            },
            ::aws_smithy_types::DateTime::from_secs(1_700_000_003),
            Vec::new(),
        );
        assert!(
            !assessment.is_due(started + ASSESSMENT_RUN_SPAN + Duration::from_secs(3_600)),
            "case \"materialised once\": expected a settled run never to fall due again, got \
             {assessment:?}"
        );
    }
}
