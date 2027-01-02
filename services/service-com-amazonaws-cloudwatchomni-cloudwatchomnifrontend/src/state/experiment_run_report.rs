// SPDX-License-Identifier: CC0-1.0

//! What a REPORT of results into a run is judged by: the definition the creating call has to
//! carry, the state a run has to be in to take more results, and the status the service
//! derives for each reported case.
//!
//! It lives beside the run record because every one of these is a reading of that record: a
//! later call's definition is judged against the one the run was created with, a report is
//! refused against the status the run already carries, and a case's status is derived from the
//! scores the producer reported and the rule the run holds. `PutExperimentRunResults` is the
//! only operation that writes any of it, but `CompleteExperimentRun` and `GetExperimentRun`
//! read the statuses it derived, so the derivation belongs to the state rather than to one
//! handler.

use crate::ops::types::{
    CaseEvaluatorResult, CaseCriterion, ControlSource, ExperimentCaseResult, ExperimentEvaluator,
    ExperimentRule, ExperimentTarget, ReportedRunInfo, RunMetric,
};

use super::{StoredExperiment, StoredExperimentRun};

/// `ExperimentRunSource`'s value for a run the caller's own code reports — "Whether the run is
/// reported by the caller's code or hosted by the service" (`ExperimentRunDetails$source`).
pub const RUN_SOURCE_REPORTED: &str = "REPORTED";

/// `CaseExecutionStatus`'s value for a case that ran to the end against the target, "before
/// scoring".
pub const CASE_EXECUTION_COMPLETED: &str = "COMPLETED";

/// `CaseExecutionStatus`'s value for a case the target failed to answer.
pub const CASE_EXECUTION_TARGET_ERROR: &str = "TARGET_ERROR";

/// `CaseExecutionStatus`'s value for a case that ran out of time.
pub const CASE_EXECUTION_TIMED_OUT: &str = "TIMED_OUT";

/// `CaseExecutionStatus`'s value for a case that was never run.
pub const CASE_EXECUTION_NOT_RUN: &str = "NOT_RUN";

/// `CaseStatus`'s value for a case that "met every case criterion of the run's rule".
pub const CASE_STATUS_PASSED: &str = "PASSED";

/// `CaseStatus`'s value for a case that did not meet one.
pub const CASE_STATUS_FAILED: &str = "FAILED";

/// `CaseStatus`'s value for a case that "ran and was scored, and the run has no rule to pass
/// or fail it against".
pub const CASE_STATUS_COMPLETED: &str = "COMPLETED";

/// `CaseStatus`'s value for a case the target failed to answer.
pub const CASE_STATUS_TARGET_ERROR: &str = "TARGET_ERROR";

/// `CaseStatus`'s value for a case that ran out of time.
pub const CASE_STATUS_TIMED_OUT: &str = "TIMED_OUT";

/// `CaseStatus`'s value for a case that "ran but could not be scored".
pub const CASE_STATUS_NOT_SCORED: &str = "NOT_SCORED";

/// `CaseStatus`'s value for a case that was never run, "including cases that were never
/// reported" (`ExperimentCaseSummary$notRun`).
pub const CASE_STATUS_NOT_RUN: &str = "NOT_RUN";

/// How many runs one experiment holds before `PutExperimentRunResults` refuses to create
/// another with the modelled `ServiceQuotaExceededException`.
///
/// This emulator models neither Service Quotas nor an account's adjustments, so this is the
/// emulator's OWN bound on the record rather than a claim about any account's limit — set far
/// above any workflow an emulator serves, beside the other per-kind bounds of this service
/// ([`super::EXPERIMENT_QUOTA`]). It is what stops one experiment's `runs` map growing without
/// end.
pub const RUN_QUOTA: usize = 10_000;

/// How many cases one run holds before a report into it is refused with the same quota
/// failure.
///
/// `ExperimentRunDataset$caseCount` is bounded at 100,000 by its own `@range`, so a run cannot
/// test more cases than that; the bound on what one run holds is that same number.
pub const CASES_PER_RUN_QUOTA: usize = 100_000;

/// The whole text a call made against a run that has already ended carries.
///
/// `PutExperimentRunResults`: "Fails with a ConflictException (RUN_TERMINAL) for a run that has
/// ended"; `ExperimentRunStatus`: "COMPLETED and DID_NOT_FINISH are terminal; STOPPING occurs
/// only for hosted runs" — so the one refusal covers a run that has ended AND one that is
/// ending, which is what the text states. FIXED text carrying the error code and the state the
/// run is in; nothing of the request appears in it, so every such refusal reads the same way.
pub const RUN_TERMINAL: &str = "RUN_TERMINAL: the run has ended or is ending";

/// The whole text a report under the id of a DELETED run carries.
///
/// `DeleteExperimentRun`: "a deleted run's ID cannot be reused: PutExperimentRunResults fails
/// with a ConflictException (RUN_ID_DELETED)". FIXED text, for the same reason
/// [`RUN_TERMINAL`] is.
pub const RUN_ID_DELETED: &str =
    "RUN_ID_DELETED: a deleted run had this run id, and run ids are never reused. Use a new \
     runId";

/// The whole text a report whose `run` block differs from the one the run was created with
/// carries.
///
/// `ReportedRunInfo`: "Later calls must repeat it exactly or omit the run block
/// (RUN_DEFINITION_MISMATCH)." FIXED text: what differs is named by the member the caller can
/// compare, not by the values either side holds.
pub const RUN_DEFINITION_MISMATCH: &str =
    "RUN_DEFINITION_MISMATCH: the run block differs from the one this run was created with. \
     Repeat it exactly or omit it";

/// The whole text a creating report that carries no `run` block carries.
///
/// `PutExperimentRunResultsInput$run`: "Required on the call that creates the run; optional
/// afterwards, and must match the run when present." FIXED text naming the input member and
/// the operation whose creating call needs it; nothing of the request appears in it.
pub const RUN_INFO_REQUIRED: &str =
    "RUN_INFO_REQUIRED: run is required on the PutExperimentRunResults call that creates the \
     run";

/// The whole text a creating report whose `run` block declares no evaluators carries.
///
/// `ReportedRunInfo$evaluators`: "The evaluators the run is scored with, from 1 to 20.
/// Required on the creating call."
pub const RUN_EVALUATORS_REQUIRED: &str =
    "RUN_EVALUATORS_REQUIRED: run.evaluators is required on the call that creates the run";

/// The whole text a `control` naming a target rather than a run carries.
///
/// `ReportedRunInfo$control`: "Only runId or latestPassed is supported
/// (CONTROL_TARGET_UNSUPPORTED for target)."
pub const CONTROL_TARGET_UNSUPPORTED: &str =
    "CONTROL_TARGET_UNSUPPORTED: a reported run's control is named by runId or latestPassed, \
     not by a target";

/// The whole text a `run.target` of another kind than the experiment's own target carries.
///
/// `ReportedRunInfo$target`: "Must be the same kind as the experiment's target."
pub const RUN_TARGET_KIND_MISMATCH: &str =
    "RUN_TARGET_KIND_MISMATCH: run.target must be the same kind of target as the experiment's \
     own target";

/// The whole text a rule that needs a control, on a run that has none, carries.
///
/// `ReportedRunInfo$control`: "Required by rules that use vsControl bounds or paired metrics."
pub const RUN_CONTROL_REQUIRED: &str =
    "RUN_CONTROL_REQUIRED: run.control is required by a rule whose gates use vsControl bounds \
     or paired metrics";

/// The message a `control.runId` that names no run of the experiment carries: the run id the
/// request named, which is the only variable in it.
pub fn control_run_not_found_message(run_id: &str) -> String {
    format!("CONTROL_RUN_NOT_FOUND: control.runId names {run_id}, which is not a run of this experiment")
}

/// The message a result item the service refuses carries: the item and the member it sits at,
/// as the operation's own doc words it ("a ValidationException that names the item and field,
/// for example results[3].caseId"), then the requirement that member has to satisfy.
///
/// The requirement is what every value of that member has to satisfy rather than the one value
/// that did not, as this service's constraint refusals are worded
/// ([`crate::service::validation`]), so nothing the caller submitted appears in it beyond the
/// position of the item.
pub fn result_item_rejection(index: usize, member: &str, requirement: &str) -> String {
    format!("results[{index}].{member}: {requirement}")
}

/// The message a turn reported without the trace id its case requires carries: the item and the
/// turn it sits at, then the requirement every turn of that member has to satisfy.
///
/// `CaseTurn$traceId`: "Required on every turn of a COMPLETED case. A case that didn't complete
/// may end in turns without a trace ID, such as turns that weren't run; every turn before them
/// must have one." FIXED text carrying the `TRACE_ID_REQUIRED` error code and that requirement;
/// the variables are the position of the item and of the turn within it, both read off the
/// request.
pub fn trace_id_required_message(index: usize, turn: usize) -> String {
    format!(
        "TRACE_ID_REQUIRED: results[{index}].turns[{turn}].traceId is required on every turn of \
         a COMPLETED case, and on every turn before the last untraced turns of another case"
    )
}

/// Why the turns of the case reported at `index` may not be written, or `None` when they may.
///
/// `CaseTurn$traceId` states the rule for the whole class: a case that COMPLETED has a trace for
/// every turn it ran, and a case that did not complete may END in untraced turns — "such as
/// turns that weren't run" — so the untraced turns of such a case are its trailing ones and any
/// turn before a traced turn carries a trace of its own. The refusal names the FIRST turn that
/// breaks it, which is the turn the caller has to fix.
fn turn_trace_rejection(index: usize, result: &ExperimentCaseResult) -> Option<String> {
    let turns = result.turns.as_deref().unwrap_or_default();
    let completed = result.execution_status == CASE_EXECUTION_COMPLETED;
    // The last traced turn is where the trailing untraced turns of a case that did not complete
    // begin: a turn without a trace before it is a turn the case ran and reported no trace for.
    let last_traced = turns.iter().rposition(|turn| turn.trace_id.is_some());
    turns
        .iter()
        .enumerate()
        .filter(|(_, turn)| turn.trace_id.is_none())
        .find(|(position, _)| completed || last_traced.is_some_and(|last| *position < last))
        .map(|(position, _)| trace_id_required_message(index, position))
}

/// The message a reported CASE naming an evaluator the run does not declare carries: the error
/// code of this refusal class, the item and the entry of it that named the evaluator, and the
/// evaluator id it named.
///
/// One error CLASS, one wording: "The rule and every reported case can name only these
/// evaluators" (`ReportedRunInfo$evaluators`) is the requirement, and `CaseEvaluatorResult$
/// evaluatorId` repeats it for an entry of a case ("Must be one of the run's evaluators"). The
/// recorded refusal of that class is a fixed code prefix, the member path and the trailing
/// clause, with the position and the evaluator id taken from the request — the shape
/// [`rule_evaluator_unknown_message`] carries for the half of the class the RULE breaks, so this
/// one carries it for the half a reported CASE breaks, under the code of its own subject and
/// with the member path the operation's doc words for an item of the batch ("a
/// ValidationException that names the item and field, for example, results[3].caseId"). Nothing
/// in it is copied from a recording: the index, the entry and the id are the request's.
pub fn case_evaluator_unknown_message(index: usize, scored: usize, evaluator_id: &str) -> String {
    format!(
        "CASE_EVALUATOR_UNKNOWN: results[{index}].evaluators[{scored}].evaluatorId names \
         evaluator '{evaluator_id}', which is not one of the run's evaluators"
    )
}

/// Why the results a request carries may not be written, or `None` when they may.
///
/// "The batch is atomic: an invalid item fails the whole request with a ValidationException
/// that names the item and field … and nothing is written", so every item is judged BEFORE any
/// of them is applied. The rules are the ones the model states and the framework cannot:
///
/// * "Each case can appear at most once in a request" (`ExperimentCaseResult$caseId`);
/// * `statusReason` is "Required when executionStatus is TARGET_ERROR or TIMED_OUT … and absent
///   for COMPLETED" (`ExperimentCaseResult$statusReason`);
/// * "The turns of a case. Empty only when executionStatus is NOT_RUN" (`CaseTurnList`);
/// * "Required on every turn of a COMPLETED case … every turn before them must have one"
///   (`CaseTurn$traceId`), judged by [`turn_trace_rejection`];
/// * "Each entry refers to one of the run's evaluators" (`ExperimentCaseResult$evaluators`) —
///   "every reported case can name only these evaluators" (`ReportedRunInfo$evaluators`).
pub fn results_rejection(
    results: &[ExperimentCaseResult],
    evaluators: &[ExperimentEvaluator],
) -> Option<String> {
    let mut seen: ::std::collections::HashSet<&str> = ::std::collections::HashSet::new();
    for (index, result) in results.iter().enumerate() {
        if !seen.insert(result.case_id.as_str()) {
            return Some(result_item_rejection(
                index,
                "caseId",
                "each case can appear at most once in a request",
            ));
        }
        let reason_required = result.execution_status == CASE_EXECUTION_TARGET_ERROR
            || result.execution_status == CASE_EXECUTION_TIMED_OUT;
        if reason_required && result.status_reason.is_none() {
            return Some(result_item_rejection(
                index,
                "statusReason",
                "a reason is required when executionStatus is TARGET_ERROR or TIMED_OUT",
            ));
        }
        if result.execution_status == CASE_EXECUTION_COMPLETED && result.status_reason.is_some() {
            return Some(result_item_rejection(
                index,
                "statusReason",
                "no reason is reported when executionStatus is COMPLETED",
            ));
        }
        let turns = result.turns.as_ref().map_or(0, Vec::len);
        if turns == 0 && result.execution_status != CASE_EXECUTION_NOT_RUN {
            return Some(result_item_rejection(
                index,
                "turns",
                "a case has at least one turn unless its executionStatus is NOT_RUN",
            ));
        }
        if let Some(reason) = turn_trace_rejection(index, result) {
            return Some(reason);
        }
        for (scored, scoring) in result.evaluators.iter().flatten().enumerate() {
            if !evaluators
                .iter()
                .any(|declared| declared.evaluator_id == scoring.evaluator_id)
            {
                return Some(case_evaluator_unknown_message(
                    index,
                    scored,
                    &scoring.evaluator_id,
                ));
            }
        }
    }
    None
}

/// Why the `run` block a creating call carries may not define a run, or `None` when it may.
///
/// The rules the model states for a reported run's definition, each applied wherever it holds
/// rather than to one call: the evaluators the creating call has to declare, the kind of
/// target the experiment fixes, the control a reported run may name, and the control a rule's
/// own gates require.
pub fn reported_run_rejection(info: &ReportedRunInfo, target: &ExperimentTarget) -> Option<String> {
    if info.evaluators.as_ref().is_none_or(Vec::is_empty) {
        return Some(RUN_EVALUATORS_REQUIRED.to_string());
    }
    // "The rule and every reported case can name only these evaluators": the case half is
    // judged per report ([`results_rejection`]), the rule half as the rule is taken up, which
    // is the call that declares it.
    if let Some(rule) = &info.rule {
        if let Some(reason) = rule_evaluator_rejection(
            rule,
            info.evaluators.as_deref().unwrap_or_default(),
            REPORTED_RULE_MEMBER,
        ) {
            return Some(reason);
        }
    }
    if let Some(run_target) = &info.target {
        if !super::same_target_kind(run_target, target) {
            return Some(RUN_TARGET_KIND_MISMATCH.to_string());
        }
    }
    if matches!(info.control, Some(ControlSource::Target(_))) {
        return Some(CONTROL_TARGET_UNSUPPORTED.to_string());
    }
    if info.control.is_none()
        && info
            .rule
            .as_ref()
            .is_some_and(|rule| rule.gates.iter().any(gate_needs_control))
    {
        return Some(RUN_CONTROL_REQUIRED.to_string());
    }
    None
}

/// Where the rule of a REPORTED run sits in that call's input, which is what a refusal naming
/// one of the rule's own members states the path from
/// (`PutExperimentRunResultsInput$run` carries `run.rule`).
const REPORTED_RULE_MEMBER: &str = "run.rule";

/// The message a rule naming an evaluator the run does not declare carries: the member of the
/// rule that named it, and the evaluator id it named — both read off the request, with the rest
/// fixed.
///
/// `ReportedRunInfo$evaluators`: "The rule and every reported case can name only these
/// evaluators", so the refusal states WHICH member of the rule named an evaluator the run has
/// not got, the way this service's other member-level refusals do
/// ([`result_item_rejection`]).
fn rule_evaluator_unknown_message(rule_member: &str, member: &str, evaluator_id: &str) -> String {
    format!(
        "RULE_EVALUATOR_UNKNOWN: {rule_member}.{member} names evaluator '{evaluator_id}', which \
         is not one of the run's evaluators"
    )
}

/// Why `rule` may not be the rule of a run scored with `evaluators`, or `None` when it may.
///
/// Every place a rule can name an evaluator is checked, because the rule that holds for one is
/// the rule for all of them: a case criterion names the evaluator whose score it judges
/// (`EvaluatorCriterion$evaluatorId`, "Must be one of the run's evaluators"), and an
/// `evaluatorAverage` gate names the evaluator whose average it measures. A metric that names
/// no evaluator has none to check.
///
/// The ids the run declares are collected ONCE and each name is then resolved against that set,
/// so the work is the sum of what the request carries rather than the product of its rule and
/// its evaluator list.
pub(super) fn rule_evaluator_rejection(
    rule: &ExperimentRule,
    evaluators: &[ExperimentEvaluator],
    rule_member: &str,
) -> Option<String> {
    let declared: ::std::collections::HashSet<&str> = evaluators
        .iter()
        .map(|evaluator| evaluator.evaluator_id.as_str())
        .collect();
    for (index, criterion) in rule.case_criteria.iter().flatten().enumerate() {
        let CaseCriterion::Evaluator(criterion) = criterion;
        if !declared.contains(criterion.evaluator_id.as_str()) {
            return Some(rule_evaluator_unknown_message(
                rule_member,
                &format!("caseCriteria[{index}].evaluator"),
                &criterion.evaluator_id,
            ));
        }
    }
    for (index, gate) in rule.gates.iter().enumerate() {
        if let RunMetric::evaluatorAverage(measured) = &gate.metric {
            if !declared.contains(measured.evaluator_id.as_str()) {
                return Some(rule_evaluator_unknown_message(
                    rule_member,
                    &format!("gates[{index}].metric.evaluatorAverage"),
                    &measured.evaluator_id,
                ));
            }
        }
    }
    None
}

/// Whether a gate can only be checked against a CONTROL run: one bounded against the control
/// ("vsControl"), or one measuring a metric that pairs the run's cases with the control's.
pub fn gate_needs_control(gate: &crate::ops::types::RunGate) -> bool {
    matches!(
        gate.bound,
        Some(crate::ops::types::GateBound::vsControl(_))
    ) || matches!(
        gate.metric,
        RunMetric::regressedCases(_)
            | RunMetric::fixedCases(_)
            | RunMetric::regressedScores(_)
            | RunMetric::unpairedCaseRate(_)
    )
}

/// Whether a later call's `run` block is the one the run was created with.
///
/// "Later calls must repeat it exactly or omit the run block": every member of the definition
/// counts, so the comparison is over the whole block as it is stored on the run.
pub fn same_reported_run(run: &StoredExperimentRun, info: &ReportedRunInfo) -> bool {
    let detail = &run.detail;
    let declared_evaluators: Vec<&str> = info
        .evaluators
        .iter()
        .flatten()
        .map(|evaluator| evaluator.evaluator_id.as_str())
        .collect();
    let stored_evaluators: Vec<&str> = detail
        .evaluators
        .iter()
        .map(|evaluator| evaluator.evaluator_id.as_str())
        .collect();
    detail
        .producer
        .as_ref()
        .is_some_and(|producer| same_producer(producer, &info.producer))
        && declared_evaluators == stored_evaluators
        && detail.dataset.as_ref().is_some_and(|dataset| {
            dataset.source == info.dataset.source
                && dataset.id == info.dataset.id
                && dataset.name == info.dataset.name
                && dataset.version == info.dataset.version
                && dataset.case_count == info.dataset.case_count
                && dataset.content_hash == info.dataset.content_hash
        })
        && run.summary.description == info.description
        && detail.rule.as_ref().map(rule_identity) == info.rule.as_ref().map(rule_identity)
}

/// Whether two producers are the same producer.
fn same_producer(
    stored: &crate::ops::types::ExperimentProducer,
    declared: &crate::ops::types::ExperimentProducer,
) -> bool {
    stored.kind == declared.kind
        && stored.name == declared.name
        && stored.version == declared.version
        && stored.external_id == declared.external_id
}

/// A rule's identity for the purpose of comparing two `run` blocks: its source, its name and
/// the content hash that fixes "the same case criteria and gates"
/// (`ExperimentRunSummary$ruleContentHash`).
///
/// The hash is the one taken over the rule's OWN content on both sides, because
/// `ExperimentRule$contentHash` is "ignored on input": a later call repeating the rule verbatim
/// states the same criteria and gates whether or not it carries a hash for them.
fn rule_identity(rule: &ExperimentRule) -> (String, Option<String>, String) {
    (
        rule.source.clone(),
        rule.name.clone(),
        super::rule_content_hash(rule),
    )
}

/// The run of `experiment` a reported run's `control` names, or `None` when it names none the
/// experiment holds.
///
/// `ExperimentRunDetails$controlRunId` is "The ID of the run this run is compared with,
/// resolved when the run starts: either the live control run or the earlier run", so the
/// reading happens once, as the run is created, and the id is held on the run from then on. A
/// `latestPassed` control names "the latest run that passed", which is the most recently
/// started run of the experiment that ended with a PASSED verdict.
pub fn resolve_control_run(
    experiment: &StoredExperiment,
    control: &ControlSource,
) -> Option<String> {
    match control {
        ControlSource::runId(run_id) => experiment
            .runs
            .get(run_id)
            .map(|run| run.summary.run_id.clone()),
        ControlSource::latestPassed(_) => experiment
            .runs
            .values()
            .filter(|run| run.summary.verdict.as_deref() == Some(super::VERDICT_PASSED))
            .max_by_key(|run| (run.started_at.secs(), run.started_at.subsec_nanos(), run.seq))
            .map(|run| run.summary.run_id.clone()),
        // Refused before a run is created ([`CONTROL_TARGET_UNSUPPORTED`]), so no stored run
        // carries one.
        ControlSource::Target(_) => None,
    }
}

/// The status the service derives for one reported case, and the reason that status carries.
///
/// `CaseWriteResult$status` is "derived from its scores and the run's rule, if the run has
/// one", and each value the model declares states when it holds: a case the target did not
/// answer keeps the execution outcome it was reported with, a case that "ran but could not be
/// scored" is NOT_SCORED — which is a case SCORING failed for, an evaluator that errored or a
/// criterion with no result to judge it against — a case judged by a rule's case criteria is
/// PASSED or FAILED by them, and a case the run has no criterion to judge is COMPLETED.
pub fn derived_case_status(
    rule: Option<&ExperimentRule>,
    result: &ExperimentCaseResult,
) -> (String, Option<String>) {
    match result.execution_status.as_str() {
        CASE_EXECUTION_TARGET_ERROR => (
            CASE_STATUS_TARGET_ERROR.to_string(),
            result.status_reason.clone(),
        ),
        CASE_EXECUTION_TIMED_OUT => (
            CASE_STATUS_TIMED_OUT.to_string(),
            result.status_reason.clone(),
        ),
        CASE_EXECUTION_NOT_RUN => (
            CASE_STATUS_NOT_RUN.to_string(),
            result.status_reason.clone(),
        ),
        // Every other value of `CaseExecutionStatus` is COMPLETED: the case ran, so what it is
        // is decided by its scores and the run's criteria.
        _ => scored_case_status(rule, result),
    }
}

/// [`derived_case_status`] for a case that RAN: what its scores and the run's case criteria
/// make of it.
fn scored_case_status(
    rule: Option<&ExperimentRule>,
    result: &ExperimentCaseResult,
) -> (String, Option<String>) {
    let scored: Vec<&CaseEvaluatorResult> = result
        .evaluators
        .iter()
        .flatten()
        .filter(|scoring| is_scored(scoring))
        .collect();
    // "The case ran but could not be scored. The status reason gives the cause": a case that
    // ran is NOT_SCORED where SCORING was attempted and did not answer for it — an evaluator
    // that reported an error, and below a criterion of the rule no result can be judged
    // against. A case nothing scored and nothing failed to score is judged by the rule like
    // any other.
    if scored.is_empty() {
        if let Some(code) = first_scoring_error(result) {
            return (CASE_STATUS_NOT_SCORED.to_string(), Some(code));
        }
    }
    let criteria: &[CaseCriterion] = rule
        .and_then(|rule| rule.case_criteria.as_deref())
        .unwrap_or_default();
    if criteria.is_empty() {
        // "The case ran and was scored, and the run has no rule to pass or fail it against":
        // with no criterion to judge it by, a case that ran reached its end.
        return (CASE_STATUS_COMPLETED.to_string(), None);
    }
    for criterion in criteria {
        let CaseCriterion::Evaluator(criterion) = criterion;
        match scored
            .iter()
            .find(|scoring| scoring.evaluator_id == criterion.evaluator_id)
        {
            // A criterion whose evaluator did not score this case cannot be judged, so the
            // case "ran but could not be scored".
            None => {
                return (
                    CASE_STATUS_NOT_SCORED.to_string(),
                    first_scoring_error(result),
                )
            }
            Some(scoring) => {
                if !meets_threshold(scoring, &criterion.threshold) {
                    return (CASE_STATUS_FAILED.to_string(), None);
                }
            }
        }
    }
    (CASE_STATUS_PASSED.to_string(), None)
}

/// Whether one evaluator's result for a case IS a score: an evaluator that answered with a
/// score or a label scored the case, and one that answered with an error did not.
pub fn is_scored(scoring: &CaseEvaluatorResult) -> bool {
    scoring.error.is_none() && (scoring.score.is_some() || scoring.label.is_some())
}

/// The code of the first scoring error a case's evaluators reported, which is the reason a
/// case that could not be scored carries. `ScoringErrorCode`'s values are a subset of
/// `CaseStatusReason`'s, so the code a scorer reported IS the reason the case carries.
fn first_scoring_error(result: &ExperimentCaseResult) -> Option<String> {
    result
        .evaluators
        .iter()
        .flatten()
        .find_map(|scoring| scoring.error.as_ref().map(|error| error.code.clone()))
}

/// Whether one evaluator's result for a case meets `threshold`.
///
/// `RuleThreshold` declares the three forms a criterion takes: a score at or above a minimum,
/// a score at or below a maximum, and a label among the labels that pass. A result carrying
/// nothing the threshold reads — a label where a score is required, or the other way round —
/// does not meet it.
pub fn meets_threshold(
    scoring: &CaseEvaluatorResult,
    threshold: &crate::ops::types::RuleThreshold,
) -> bool {
    match threshold {
        crate::ops::types::RuleThreshold::minScore(min) => {
            scoring.score.is_some_and(|score| score >= *min)
        }
        crate::ops::types::RuleThreshold::maxScore(max) => {
            scoring.score.is_some_and(|score| score <= *max)
        }
        crate::ops::types::RuleThreshold::passLabels(labels) => scoring
            .label
            .as_ref()
            .is_some_and(|label| labels.contains(label)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        CaseEvaluatorResult, CaseTurn, EvaluatorCriterion, RuleThreshold, ScoringError,
    };

    /// What one evaluator answered for a case: its id, the score and the label it gave, and the
    /// code it failed with.
    type Scored<'a> = (&'a str, Option<f64>, Option<&'a str>, Option<&'a str>);

    /// A trace id of the form `ExperimentTraceId` admits (32 hexadecimal digits), as a producer
    /// reports for a turn the target ran.
    const TRACE_ID: &str = "4f0c1a2b3d4e5f60718293a4b5c6d7e8";

    /// One reported case, scored by each entry of `scores`.
    fn case(
        case_id: &str,
        execution_status: &str,
        scores: Vec<Scored<'_>>,
    ) -> ExperimentCaseResult {
        ExperimentCaseResult {
            case_id: case_id.to_string(),
            session_id: None,
            execution_status: execution_status.to_string(),
            status_reason: (execution_status == CASE_EXECUTION_TARGET_ERROR
                || execution_status == CASE_EXECUTION_TIMED_OUT)
                .then(|| "TARGET_INVOKE_ERROR".to_string()),
            turns: (execution_status != CASE_EXECUTION_NOT_RUN).then(|| {
                vec![CaseTurn {
                    trace_id: Some(TRACE_ID.to_string()),
                    input: Some("ask".to_string()),
                    output: Some("answer".to_string()),
                    truncated: None,
                }]
            }),
            evaluators: Some(
                scores
                    .into_iter()
                    .map(|(id, score, label, error)| CaseEvaluatorResult {
                        evaluator_id: id.to_string(),
                        score,
                        label: label.map(str::to_string),
                        explanation: None,
                        explanation_truncated: None,
                        error: error.map(|code| ScoringError {
                            code: code.to_string(),
                        }),
                    })
                    .collect(),
            ),
        }
    }

    /// A rule whose one case criterion requires `evaluator_id` to score at least `min`.
    fn rule_requiring(evaluator_id: &str, min: f64) -> ExperimentRule {
        ExperimentRule {
            source: "INLINE".to_string(),
            name: None,
            case_criteria: Some(vec![CaseCriterion::Evaluator(EvaluatorCriterion {
                evaluator_id: evaluator_id.to_string(),
                threshold: RuleThreshold::minScore(min),
            })]),
            gates: Vec::new(),
            content_hash: None,
        }
    }

    /// A case's status follows from how it ran and from what the run's rule asks of its
    /// scores. The rows span every `CaseExecutionStatus` the model declares, a scored case
    /// with and without a rule to judge it, a case whose scorer errored, and a case the rule's
    /// evaluator did not score.
    #[test]
    fn a_case_status_follows_from_its_scores_and_the_runs_rule() {
        let rule = rule_requiring("helpfulness", 4.0);
        for (label, rule_in_force, reported, expected) in [
            (
                "a scored case meeting the rule's criterion",
                Some(&rule),
                case("a", CASE_EXECUTION_COMPLETED, vec![("helpfulness", Some(4.5), None, None)]),
                CASE_STATUS_PASSED,
            ),
            (
                "a scored case below the rule's criterion",
                Some(&rule),
                case("b", CASE_EXECUTION_COMPLETED, vec![("helpfulness", Some(2.0), None, None)]),
                CASE_STATUS_FAILED,
            ),
            (
                "a scored case on a run with no rule",
                None,
                case("c", CASE_EXECUTION_COMPLETED, vec![("helpfulness", Some(2.0), None, None)]),
                CASE_STATUS_COMPLETED,
            ),
            (
                "a case whose only scorer errored",
                Some(&rule),
                case(
                    "d",
                    CASE_EXECUTION_COMPLETED,
                    vec![("helpfulness", None, None, Some("SCORING_ERROR"))],
                ),
                CASE_STATUS_NOT_SCORED,
            ),
            (
                "a case the rule's evaluator did not score",
                Some(&rule),
                case("e", CASE_EXECUTION_COMPLETED, vec![("tone", Some(5.0), None, None)]),
                CASE_STATUS_NOT_SCORED,
            ),
            (
                "a case the target failed to answer",
                Some(&rule),
                case("f", CASE_EXECUTION_TARGET_ERROR, vec![]),
                CASE_STATUS_TARGET_ERROR,
            ),
            (
                "a case that ran out of time",
                Some(&rule),
                case("g", CASE_EXECUTION_TIMED_OUT, vec![]),
                CASE_STATUS_TIMED_OUT,
            ),
            (
                "a case that was never run",
                Some(&rule),
                case("h", CASE_EXECUTION_NOT_RUN, vec![]),
                CASE_STATUS_NOT_RUN,
            ),
        ] {
            let (status, _) = derived_case_status(rule_in_force, &reported);
            assert_eq!(
                status, expected,
                "case {label:?}: expected {expected:?}, got {status:?}"
            );
        }
    }

    /// Every form of threshold the model declares decides a result by what that result
    /// carries, and a result carrying nothing the threshold reads does not meet it.
    #[test]
    fn a_threshold_is_met_only_by_what_it_reads() {
        let numeric = |score: f64| CaseEvaluatorResult {
            evaluator_id: "helpfulness".to_string(),
            score: Some(score),
            label: None,
            explanation: None,
            explanation_truncated: None,
            error: None,
        };
        let categorical = |label: &str| CaseEvaluatorResult {
            evaluator_id: "helpfulness".to_string(),
            score: None,
            label: Some(label.to_string()),
            explanation: None,
            explanation_truncated: None,
            error: None,
        };
        for (label, scoring, threshold, expected) in [
            ("a score at the minimum", numeric(4.0), RuleThreshold::minScore(4.0), true),
            ("a score below the minimum", numeric(3.9), RuleThreshold::minScore(4.0), false),
            ("a score at the maximum", numeric(0.2), RuleThreshold::maxScore(0.2), true),
            ("a score above the maximum", numeric(0.3), RuleThreshold::maxScore(0.2), false),
            (
                "a label among the passing labels",
                categorical("good"),
                RuleThreshold::passLabels(vec!["good".to_string(), "great".to_string()]),
                true,
            ),
            (
                "a label outside them",
                categorical("poor"),
                RuleThreshold::passLabels(vec!["good".to_string()]),
                false,
            ),
            (
                "a label where a score is required",
                categorical("good"),
                RuleThreshold::minScore(4.0),
                false,
            ),
            (
                "a score where a label is required",
                numeric(4.0),
                RuleThreshold::passLabels(vec!["good".to_string()]),
                false,
            ),
        ] {
            let met = meets_threshold(&scoring, &threshold);
            assert_eq!(
                met, expected,
                "case {label:?}: expected {expected}, got {met}"
            );
        }
    }

    /// Every rule the batch is judged by names the item and the member it sits at, and a batch
    /// that breaks none is accepted. The rows span each rule the service applies.
    #[test]
    fn an_invalid_item_names_the_item_and_the_member() {
        let evaluators = vec![ExperimentEvaluator {
            evaluator_id: "helpfulness".to_string(),
            rating_scale: None,
            score_direction: None,
        }];
        let scored = |id: &str| case(id, CASE_EXECUTION_COMPLETED, vec![("helpfulness", Some(4.0), None, None)]);
        for (label, results, expected) in [
            ("a well-formed batch", vec![scored("a"), scored("b")], None),
            (
                "the same case twice",
                vec![scored("a"), scored("a")],
                Some("results[1].caseId"),
            ),
            (
                "a case naming an evaluator the run is not scored with",
                vec![case(
                    "a",
                    CASE_EXECUTION_COMPLETED,
                    vec![("tone", Some(4.0), None, None)],
                )],
                Some("CASE_EVALUATOR_UNKNOWN: results[0].evaluators[0].evaluatorId names \
                      evaluator 'tone', which is not one of the run's evaluators"),
            ),
            (
                "a case that ran with no turns",
                vec![ExperimentCaseResult {
                    turns: None,
                    ..scored("a")
                }],
                Some("results[0].turns"),
            ),
            (
                "a case that timed out with no reason",
                vec![ExperimentCaseResult {
                    status_reason: None,
                    ..case("a", CASE_EXECUTION_TIMED_OUT, vec![])
                }],
                Some("results[0].statusReason"),
            ),
            (
                "a completed case whose turn carries no trace id",
                vec![scored("a"), untraced_turns(scored("b"), &[false])],
                Some("TRACE_ID_REQUIRED: results[1].turns[0].traceId"),
            ),
        ] {
            let rejection = results_rejection(&results, &evaluators);
            match expected {
                None => assert!(
                    rejection.is_none(),
                    "case {label:?}: expected the batch to be accepted, got {rejection:?}"
                ),
                Some(member) => {
                    let stated = rejection.unwrap_or_else(|| {
                        panic!("case {label:?}: expected a refusal naming {member}, got none")
                    });
                    assert!(
                        stated.starts_with(member),
                        "case {label:?}: expected a refusal naming {member}, got {stated:?}"
                    );
                }
            }
        }
    }

    /// The case `result` with one turn per entry of `traced`, in that order, each carrying a
    /// trace id only where the entry is `true`.
    fn untraced_turns(result: ExperimentCaseResult, traced: &[bool]) -> ExperimentCaseResult {
        ExperimentCaseResult {
            turns: Some(
                traced
                    .iter()
                    .map(|traced| CaseTurn {
                        trace_id: traced.then(|| TRACE_ID.to_string()),
                        input: Some("ask".to_string()),
                        output: Some("answer".to_string()),
                        truncated: None,
                    })
                    .collect(),
            ),
            ..result
        }
    }

    /// Every turn of a COMPLETED case carries a trace id, and a case that did not complete may
    /// only END in untraced turns — so the refusal names the first turn that breaks it, and a
    /// case whose untraced turns are its trailing ones is accepted.
    ///
    /// The rows differ along the execution status of the case, how many turns it reports and
    /// WHERE the untraced turns sit in them (first, middle, trailing, all of them), which is
    /// what the rule generalises over.
    #[test]
    fn a_turn_carries_a_trace_id_unless_it_is_a_trailing_turn_of_an_unfinished_case() {
        let evaluators = vec![ExperimentEvaluator {
            evaluator_id: "helpfulness".to_string(),
            rating_scale: None,
            score_direction: None,
        }];
        let scored = |status: &str| {
            case(
                "a",
                status,
                if status == CASE_EXECUTION_COMPLETED {
                    vec![("helpfulness", Some(4.0), None, None)]
                } else {
                    vec![]
                },
            )
        };
        for (label, status, traced, expected) in [
            (
                "a completed case whose every turn is traced",
                CASE_EXECUTION_COMPLETED,
                vec![true, true, true],
                None,
            ),
            (
                "a completed case whose first turn is untraced",
                CASE_EXECUTION_COMPLETED,
                vec![false, true],
                Some(0_usize),
            ),
            (
                "a completed case whose last turn is untraced",
                CASE_EXECUTION_COMPLETED,
                vec![true, true, false],
                Some(2),
            ),
            (
                "a case that timed out ending in untraced turns",
                CASE_EXECUTION_TIMED_OUT,
                vec![true, false, false],
                None,
            ),
            (
                "a case that timed out with every turn untraced",
                CASE_EXECUTION_TIMED_OUT,
                vec![false, false],
                None,
            ),
            (
                "a case the target errored on with an untraced turn in the middle",
                CASE_EXECUTION_TARGET_ERROR,
                vec![true, false, true, false],
                Some(1),
            ),
        ] {
            let results = vec![untraced_turns(scored(status), &traced)];
            let rejection = results_rejection(&results, &evaluators);
            let expected = expected.map(|turn| trace_id_required_message(0, turn));
            assert_eq!(
                rejection, expected,
                "case {label:?}: expected {expected:?}, got {rejection:?}"
            );
        }
    }
}
