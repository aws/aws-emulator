// SPDX-License-Identifier: CC0-1.0

//! The JOURNAL one assessment run writes as it goes, and the page of it a read reports.
//!
//! A journal record is "a single journal or audit record produced during an assessment run"
//! (`smithy_query(query="shape",shape="AssessmentJournalRecord")`), so it is written BY A RUN and
//! only by a run: `JournalRecordType` names the kinds of step a run takes — a phase beginning, a
//! tool call and what it answered, the prose composed for a phase — and `AssessmentPhase` the
//! phases it takes them in, which makes the journal of a run the trace of the work that run
//! actually did. Every record of one control's run carries the identifier of the agent invocation
//! that produced it (`AssessmentJournalRecord$invocationId`), so the trace of one control is
//! separable from the trace of another control of the same run.
//!
//! This emulator's run takes four phases. It resolves the control, its requirements and the
//! not-applicable decisions the project declares on them (`AssessmentPhase$GATHERING_CONTEXT`,
//! "resolving the control, its intents, and the evidence available to it"); it evaluates each
//! requirement that still applies against the evidence the project holds for the control
//! (`AssessmentPhase$EVALUATING`); it audits what that evaluation found, checking each finding is
//! backed by the state it cites and that the score follows from the findings
//! (`AssessmentPhase$AUDITOR`, "auditing the evaluation's findings"); and it writes the outcome with
//! the remediation tasks the gaps opened (`AssessmentPhase$FINALISING`, "composing and persisting
//! the assessment outcome"). A step the run never takes leaves no record: nothing scans a resource
//! scope — a run scores the project's evidence, never resource configuration, so no
//! `executed_scan_plan` is executed to report — no model reasons over the control (`thinking`),
//! nothing blocks on customer input (`needs_input`) and no run fails (`error`, which is "always
//! paired with phase `failed`").
//!
//! The trace is written at the two instants the run reaches: the start opens its first phase, and
//! the instant its outcome falls due ([`crate::state::assessments::ASSESSMENT_RUN_SPAN`]) writes
//! the rest. So a caller reading the journal of a run that is still in progress sees the phase it
//! opened with, and nothing is ever written by the read itself.

use crate::ops::types::{AssessmentJournalRecord, Requirement};
use crate::state::assessments::{met_share, ScoredControl};
use crate::state::control_decisions::ControlDecisions;

/// A phase of the run began (`JournalRecordType$PHASE_START`), whose content "carries the
/// originating graph node".
pub const RECORD_TYPE_PHASE_START: &str = "phase_start";

/// Customer-facing prose for a phase (`JournalRecordType$NARRATIVE`), "either its opening intro or
/// its closing conclusion, distinguished by `content.type`".
pub const RECORD_TYPE_NARRATIVE: &str = "narrative";

/// A customer-visible tool call was invoked (`JournalRecordType$TOOL_START`).
pub const RECORD_TYPE_TOOL_START: &str = "tool_start";

/// That tool call returned (`JournalRecordType$TOOL_RESULT`).
pub const RECORD_TYPE_TOOL_RESULT: &str = "tool_result";

/// The phase that resolves what the run is about (`AssessmentPhase$GATHERING_CONTEXT`).
pub const PHASE_GATHERING_CONTEXT: &str = "gathering_context";

/// The phase that evaluates the control's requirements (`AssessmentPhase$EVALUATING`).
pub const PHASE_EVALUATING: &str = "evaluating";

/// The phase that audits what the evaluation found (`AssessmentPhase$AUDITOR`).
pub const PHASE_AUDITOR: &str = "auditor";

/// The phase that writes the outcome (`AssessmentPhase$FINALISING`).
pub const PHASE_FINALISING: &str = "finalising";

/// The `content.type` of the prose closing a phase, which is the narrative this run composes — it
/// states what the phase established, so it is the phase's conclusion rather than its intro.
pub const NARRATIVE_CONCLUSION: &str = "conclusion";

/// The call a run makes to resolve the control it is about, named in the records of that call.
pub const TOOL_GET_CONTROL: &str = "get_control";

/// The call a run makes to read and analyse the evidence the project holds for that control.
pub const TOOL_ANALYSE_EVIDENCE: &str = "analyse_evidence";

/// The identifier of the agent invocation that produces the journal of ONE control's run.
///
/// "The identifier of the agent invocation that produced the record"
/// (`AssessmentJournalRecord$invocationId`): a run covers one control per record it writes an
/// outcome onto, and each of those is evaluated on its own, so one invocation is one control of one
/// run — named from the order that record was started in, which is unique within this store by
/// construction and needs nothing scanned. Neither `AssessmentJournalRecord$invocationId` nor
/// `$recordId` is modelled as anything but a string, so the form is a handle shaped like the UUID
/// AWS names one with, with a leading letter marking what kind of handle it is.
pub fn invocation_id(sequence: u64) -> String {
    format!(
        "i{:07x}-0000-4000-8000-{:012x}",
        sequence & 0x0fff_ffff,
        sequence & 0xffff_ffff_ffff
    )
}

/// The identifier of the `ordinal`-th record of the invocation `invocation_id`.
///
/// "The unique identifier of the journal record" (`AssessmentJournalRecord$recordId`): the
/// invocation it belongs to and its place in that invocation's trace identify it, and the ordinal
/// is zero-padded so the identifiers of one journal SORT in the order the run wrote them — which is
/// what lets a pagination token name the first record a page did not return
/// ([`page_of_journal_records`]).
pub fn record_id(invocation_id: &str, ordinal: usize) -> String {
    format!("{invocation_id}-r{ordinal:04}")
}

/// One record of an invocation's trace.
fn record(
    invocation_id: &str,
    ordinal: usize,
    record_type: &str,
    phase: &str,
    content: &::serde_json::Value,
    at: ::aws_smithy_types::DateTime,
) -> AssessmentJournalRecord {
    AssessmentJournalRecord {
        record_id: record_id(invocation_id, ordinal),
        record_type: Some(record_type.to_string()),
        phase: Some(phase.to_string()),
        created_at: Some(at),
        // The payload is a JSON document: the model reads `content.type` to tell a narrative's
        // intro from its conclusion and `content.part` to correlate the records of one scan, so a
        // record's content is an object whose members the reader addresses by name.
        content: Some(content.to_string()),
        invocation_id: Some(invocation_id.to_string()),
    }
}

/// The trace a START writes: the run has begun, so its first phase has begun with it.
pub fn opening_records(
    invocation_id: &str,
    at: ::aws_smithy_types::DateTime,
) -> Vec<AssessmentJournalRecord> {
    vec![record(
        invocation_id,
        0,
        RECORD_TYPE_PHASE_START,
        PHASE_GATHERING_CONTEXT,
        &::serde_json::json!({ "node": PHASE_GATHERING_CONTEXT }),
        at,
    )]
}

/// What one control's run worked from and what it found, which is what the rest of its trace
/// reports.
pub struct RunTrace<'a> {
    /// The framework the run is against.
    pub framework: &'a str,
    /// That framework's version.
    pub framework_version: &'a str,
    /// The control this invocation evaluated.
    pub control_id: &'a str,
    /// The project whose state it evaluated.
    pub project: &'a str,
    /// "How AWS Assurance evaluates the control" (`Control$workflowType`), as the version holds it.
    pub workflow_type: Option<&'a str>,
    /// The requirements the control holds, in the order it holds them.
    pub requirements: &'a [Requirement],
    /// The not-applicable decisions the project declares on that control, if any.
    pub decisions: Option<&'a ControlDecisions>,
    /// The evidence item of the project the run evaluated the control against, absent when it
    /// holds none for it.
    pub evidence_id: Option<&'a str>,
    /// The titles of the evidence documents the run read to evaluate the control, in the order the
    /// project holds them — the sources the analysis worked from, empty when it had none.
    pub sources: &'a [String],
    /// What the run found.
    pub scored: &'a ScoredControl,
}

impl RunTrace<'_> {
    /// The identifiers of the requirements the project declares not applicable, in the order the
    /// control holds them — what the run had to leave out of the outcome.
    fn excluded(&self) -> Vec<String> {
        let Some(decisions) = self.decisions else {
            return Vec::new();
        };
        if decisions.control.is_some() {
            return self
                .requirements
                .iter()
                .map(|requirement| requirement.id.clone())
                .collect();
        }
        self.requirements
            .iter()
            .filter(|requirement| decisions.requirements.contains_key(&requirement.id))
            .map(|requirement| requirement.id.clone())
            .collect()
    }

    /// The trace the SETTLEMENT of the run writes: the remaining steps of the phase the start
    /// opened, then the phase that evaluated the control and the phase that wrote the outcome.
    ///
    /// `first_ordinal` is how many records the invocation has already written, so the trace
    /// continues where the start left it.
    pub fn settlement_records(
        &self,
        invocation_id: &str,
        first_ordinal: usize,
        at: ::aws_smithy_types::DateTime,
    ) -> Vec<AssessmentJournalRecord> {
        let excluded = self.excluded();
        let scored_ids: Vec<&str> = self
            .scored
            .requirement_outcomes
            .iter()
            .map(|outcome| outcome.requirement_id.as_str())
            .collect();
        let met = self
            .scored
            .requirement_outcomes
            .iter()
            .filter(|outcome| outcome.met)
            .count();
        let tasks: Vec<&str> = self
            .scored
            .requirement_outcomes
            .iter()
            .filter_map(|outcome| outcome.task_id.as_deref())
            .collect();

        let mut steps: Vec<(&str, &str, ::serde_json::Value)> = Vec::new();

        // The phase the start opened: what the run resolved about the control it is about.
        steps.push((
            RECORD_TYPE_TOOL_START,
            PHASE_GATHERING_CONTEXT,
            ::serde_json::json!({
                "name": TOOL_GET_CONTROL,
                "input": {
                    "framework": self.framework,
                    "frameworkVersion": self.framework_version,
                    "controlId": self.control_id,
                },
            }),
        ));
        steps.push((
            RECORD_TYPE_TOOL_RESULT,
            PHASE_GATHERING_CONTEXT,
            ::serde_json::json!({
                "name": TOOL_GET_CONTROL,
                "output": {
                    "workflowType": self.workflow_type,
                    "requirements": self
                        .requirements
                        .iter()
                        .map(|requirement| requirement.id.as_str())
                        .collect::<Vec<&str>>(),
                    "notApplicable": excluded,
                },
            }),
        ));
        steps.push((
            RECORD_TYPE_NARRATIVE,
            PHASE_GATHERING_CONTEXT,
            ::serde_json::json!({
                "type": NARRATIVE_CONCLUSION,
                "text": format!(
                    "Control {} of framework {} version {} holds {} requirement(s), {} of which \
                     apply to project {}.",
                    self.control_id,
                    self.framework,
                    self.framework_version,
                    self.requirements.len(),
                    scored_ids.len(),
                    self.project,
                ),
            }),
        ));

        // The phase that evaluated what still applied: the documents the project holds for this
        // control are read — `AssessmentPhase$EVALUATING` is "analysing evidence" — and each
        // requirement that still applies is scored against them.
        steps.push((
            RECORD_TYPE_PHASE_START,
            PHASE_EVALUATING,
            ::serde_json::json!({ "node": PHASE_EVALUATING }),
        ));
        steps.push((
            RECORD_TYPE_TOOL_START,
            PHASE_EVALUATING,
            ::serde_json::json!({
                "name": TOOL_ANALYSE_EVIDENCE,
                "input": {
                    "project": self.project,
                    "framework": self.framework,
                    "frameworkVersion": self.framework_version,
                    "controlId": self.control_id,
                },
            }),
        ));
        steps.push((
            RECORD_TYPE_TOOL_RESULT,
            PHASE_EVALUATING,
            ::serde_json::json!({
                "name": TOOL_ANALYSE_EVIDENCE,
                // What the analysis read: the documents of the project linked to this control, by
                // the title each is held under.
                "sources": self.sources,
                "output": { "evidenceId": self.evidence_id },
            }),
        ));
        steps.push((
            RECORD_TYPE_NARRATIVE,
            PHASE_EVALUATING,
            ::serde_json::json!({
                "type": NARRATIVE_CONCLUSION,
                "text": if scored_ids.is_empty() {
                    format!(
                        "No requirement of control {} applies to project {}, so nothing was \
                         evaluated.",
                        self.control_id, self.project,
                    )
                } else {
                    format!(
                        "{} of {} requirement(s) of control {} are met in project {}.",
                        met,
                        scored_ids.len(),
                        self.control_id,
                        self.project,
                    )
                },
                "requirements": self
                    .scored
                    .requirement_outcomes
                    .iter()
                    .map(|outcome| ::serde_json::json!({
                        "requirementId": outcome.requirement_id,
                        "status": outcome.status(),
                        "rationale": outcome.rationale,
                    }))
                    .collect::<Vec<::serde_json::Value>>(),
            }),
        ));

        // The phase that audited what the evaluation found: every finding is backed by the state it
        // cites — a gap by the remediation task it opened, a met requirement by the evidence it was
        // evaluated against — and the control's score is the share of the findings that are met,
        // recounted here from the findings themselves.
        steps.push((
            RECORD_TYPE_PHASE_START,
            PHASE_AUDITOR,
            ::serde_json::json!({ "node": PHASE_AUDITOR }),
        ));
        steps.push((
            RECORD_TYPE_NARRATIVE,
            PHASE_AUDITOR,
            ::serde_json::json!({
                "type": NARRATIVE_CONCLUSION,
                "text": format!(
                    "Audited {} finding(s) for control {}: {} met, {} not met, with {} remediation \
                     task(s) opened.",
                    scored_ids.len(),
                    self.control_id,
                    met,
                    scored_ids.len().saturating_sub(met),
                    tasks.len(),
                ),
                "findings": scored_ids.len(),
                "met": met,
                "remediationTasks": tasks.len(),
                // The share of the findings that are met, recounted here from the findings
                // themselves by the one reading of that share the run itself calculates with, so
                // the audit and the outcome it audits cannot disagree.
                "outcomePercentage": met_share(met, scored_ids.len()),
            }),
        ));

        // The phase that wrote the outcome: the state the run reached, the score it calculated and
        // the remediation tasks its gaps opened.
        steps.push((
            RECORD_TYPE_PHASE_START,
            PHASE_FINALISING,
            ::serde_json::json!({ "node": PHASE_FINALISING }),
        ));
        steps.push((
            RECORD_TYPE_NARRATIVE,
            PHASE_FINALISING,
            ::serde_json::json!({
                "type": NARRATIVE_CONCLUSION,
                "text": format!(
                    "The assessment of control {} in project {} finished as {}.",
                    self.control_id, self.project, self.scored.status,
                ),
                "status": self.scored.status,
                "outcomePercentage": self.scored.outcome_percentage,
                "tasks": tasks,
            }),
        ));

        steps
            .into_iter()
            .enumerate()
            .map(|(offset, (record_type, phase, content))| {
                record(
                    invocation_id,
                    first_ordinal.saturating_add(offset),
                    record_type,
                    phase,
                    &content,
                    at,
                )
            })
            .collect()
    }
}

/// One page of an invocation's journal, in the order the run wrote it, plus the `nextToken` to
/// continue from — `None` when the page reached the end, which is what tells a client it holds the
/// last page.
///
/// The token is the RECORD ID OF THE FIRST RECORD NOT RETURNED, and a resumed call starts at the
/// first record whose identifier is at or after the token. A journal is only ever appended to and
/// its identifiers sort in the order they were written ([`record_id`]), so resuming is well defined
/// even when the run wrote further records between the two calls: the scan simply carries on at the
/// first record the last page did not reach.
pub fn page_of_journal_records(
    records: &[AssessmentJournalRecord],
    next_token: Option<&str>,
    page_size: usize,
) -> (Vec<AssessmentJournalRecord>, Option<String>) {
    let resume_at = next_token.unwrap_or_default();
    let mut page = Vec::new();
    for held in records
        .iter()
        .filter(|held| held.record_id.as_str() >= resume_at)
    {
        if page.len() == page_size {
            return (page, Some(held.record_id.clone()));
        }
        page.push(held.clone());
    }
    (page, None)
}
