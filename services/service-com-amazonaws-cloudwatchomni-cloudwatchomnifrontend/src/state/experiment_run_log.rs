// SPDX-License-Identifier: CC0-1.0

//! The records a run writes to its experiment's results log group.
//!
//! "The name of a Standard-class log group in the caller's account for run results. Each run
//! writes to its own log stream in it" (`DatasetExperimentConfig$resultsLogGroup`), and the
//! stream is the one `DeleteExperimentRun` names: `{experimentId}/{runId}`, whose records
//! "are kept" when the run itself is deleted. `CompleteExperimentRun` writes the run's own
//! record and one record per case into that stream.
//!
//! Each record NAMES the event it reports and carries that event's values as its attributes,
//! beside the resource those values are about — so a reader of the stream tells the run's own
//! record from a case's by the event each names, and finds the experiment and the target under
//! test on every one of them. An attribute is named one of two ways, and only these two:
//!
//! * the IDENTITY of what the record is about, as a dotted name of the thing and its part —
//!   `experiment.id`, `run.id`, `run.source`, and `case.id` on a case's record;
//! * every other attribute is the MEMBER PATH of the value as the API reports it, so an
//!   attribute of a record and a member of `GetExperimentRun`'s answer are the same name:
//!   `status`, `verdict`, `dataset.version`, `summary.casesTotal`.
//!
//! The records are rendered here, off the stored run, rather than in the handler that writes
//! them, because what a run reports to a reader of the log group and what it reports to
//! `GetExperimentRun` are two renderings of ONE record: every value below is read off the same
//! stored run the API answers from, so a reader of the group and a reader of the API cannot be
//! told different things.

use crate::ops::types::{EvaluatorMetric, ExperimentCaseSummary, TargetConfig};

use super::{StoredCase, StoredExperiment, StoredExperimentRun};

/// The event the record of the run itself reports.
pub const RUN_RECORD_TYPE: &str = "experiment.run";

/// The event the record of one of the run's cases reports.
pub const CASE_RECORD_TYPE: &str = "experiment.case";

/// The log stream one run's records are written to: the run inside its experiment, as
/// `DeleteExperimentRun` names it ("the log stream {experimentId}/{runId}").
pub fn run_log_stream(experiment_id: &str, run_id: &str) -> String {
    format!("{experiment_id}/{run_id}")
}

/// One record of a run's log stream: the event it reports, the values it reports about that
/// event, and the resource those values are about.
fn record(
    name: &str,
    attributes: ::serde_json::Map<String, ::serde_json::Value>,
    experiment: &StoredExperiment,
) -> String {
    ::serde_json::json!({
        "name": name,
        "attributes": ::serde_json::Value::Object(attributes),
        "resource": { "attributes": resource_attributes(experiment) },
    })
    .to_string()
}

/// The attributes every record of a run carries about WHAT was tested.
///
/// A record in the results log group is read on its own, away from the API that holds the
/// experiment, so it names the resource it reports on: the experiment, and the target the
/// experiment tests — "What the experiment tests" is an `ExperimentTarget`, whose `serviceName`
/// is the service under test and whose `environment` is the environment that service runs in.
fn resource_attributes(experiment: &StoredExperiment) -> ::serde_json::Value {
    let mut attributes = ::serde_json::Map::new();
    attributes.insert(
        "aws.cloudwatch.experiment.id".to_string(),
        experiment.experiment_id.clone().into(),
    );
    attributes.insert(
        "aws.cloudwatch.experiment.arn".to_string(),
        experiment.experiment_arn.clone().into(),
    );
    if let Some(name) = &experiment.name {
        attributes.insert(
            "aws.cloudwatch.experiment.name".to_string(),
            name.clone().into(),
        );
    }
    attributes.insert(
        "service.name".to_string(),
        experiment.target.service_name.clone().into(),
    );
    attributes.insert(
        "deployment.environment.name".to_string(),
        experiment.target.environment.clone().into(),
    );
    ::serde_json::Value::Object(attributes)
}

/// One instant as a record states it.
fn instant(at: ::aws_smithy_types::DateTime) -> ::serde_json::Value {
    at.fmt(::aws_smithy_types::date_time::Format::DateTime)
        .map_or(::serde_json::Value::Null, ::serde_json::Value::String)
}

/// The record of the RUN, written when the run ends.
///
/// Every attribute is read off the stored run: its identity and status, the definition it was
/// created with, the case summary and the evaluator metrics its cases make of it, and — for a
/// run with a rule — the verdict and the reason behind it.
pub fn run_record(
    experiment: &StoredExperiment,
    run: &StoredExperimentRun,
    summary: &ExperimentCaseSummary,
    metrics: &[EvaluatorMetric],
) -> String {
    let detail = &run.detail;
    let mut attributes = ::serde_json::Map::new();
    let mut state = |name: &str, value: Option<::serde_json::Value>| {
        if let Some(value) = value {
            attributes.insert(name.to_string(), value);
        }
    };
    state(
        "experiment.id",
        Some(experiment.experiment_id.clone().into()),
    );
    state(
        "experiment.arn",
        Some(experiment.experiment_arn.clone().into()),
    );
    state("run.id", Some(run.summary.run_id.clone().into()));
    state("run.source", Some(run.summary.source.clone().into()));
    state("status", Some(run.summary.status.clone().into()));
    state("statusReason", text(run.summary.status_reason.as_ref()));
    state("statusDetail", text(detail.status_detail.as_ref()));
    state("role", Some(run.summary.role.clone().into()));
    state("controlRunId", text(run.summary.control_run_id.as_ref()));
    state(
        "producerPrincipal",
        Some(detail.producer_principal.clone().into()),
    );
    if let Some(producer) = &detail.producer {
        state("producer.kind", Some(producer.kind.clone().into()));
        state("producer.name", Some(producer.name.clone().into()));
        state("producer.version", text(producer.version.as_ref()));
        state("producer.externalId", text(producer.external_id.as_ref()));
    }
    // "The target that an experiment tests. Each run specifies the version of the target it
    // tests" (`ExperimentTarget`): the record states WHICH kind of target the run tested and
    // the version it declared for it, which is what `ExperimentRunDetails$target` carries —
    // "The version of the experiment's target that the run tested, as given when the run was
    // started or created".
    if let Some(target) = &detail.target {
        state("target", Some(target_record(target)));
    }
    state("target.name", text(experiment.target.name.as_ref()));
    if let Some(target) = &detail.target {
        state(
            "target.kind",
            Some(super::target_config_member(target).into()),
        );
        state(
            "target.version",
            text(super::target_version(target).as_ref()),
        );
        state("target.endpoint", text(target_endpoint(target).as_ref()));
    }
    if let Some(dataset) = &detail.dataset {
        state("dataset.source", Some(dataset.source.clone().into()));
        state("dataset.id", text(dataset.id.as_ref()));
        state("dataset.name", text(dataset.name.as_ref()));
        state("dataset.version", text(dataset.version.as_ref()));
        state("dataset.caseCount", dataset.case_count.map(Into::into));
        state("dataset.contentHash", text(dataset.content_hash.as_ref()));
    }
    if let Some(rule) = &detail.rule {
        state("rule.source", Some(rule.source.clone().into()));
        state("rule.name", text(rule.name.as_ref()));
        state("rule.contentHash", text(rule.content_hash.as_ref()));
    }
    state("description", text(run.summary.description.as_ref()));
    state("summary.casesTotal", summary.cases_total.map(Into::into));
    state(
        "summary.casesReported",
        summary.cases_reported.map(Into::into),
    );
    state("summary.casesDone", summary.cases_done.map(Into::into));
    state("summary.passed", summary.passed.map(Into::into));
    state("summary.failed", summary.failed.map(Into::into));
    state("summary.completed", summary.completed.map(Into::into));
    state("summary.targetError", summary.target_error.map(Into::into));
    state("summary.timedOut", summary.timed_out.map(Into::into));
    state("summary.notScored", summary.not_scored.map(Into::into));
    state("summary.notRun", summary.not_run.map(Into::into));
    state("summary.passRate", summary.pass_rate.map(Into::into));
    state(
        "summary.notScoredRate",
        summary.not_scored_rate.map(Into::into),
    );
    state("verdict", text(run.summary.verdict.as_ref()));
    state(
        "verdictReasonCode",
        text(run.summary.verdict_reason_code.as_ref()),
    );
    state("verdictReason", text(run.summary.verdict_reason.as_ref()));
    state("createdAt", Some(instant(run.summary.created_at)));
    state("startedAt", Some(instant(run.started_at)));
    state("completedAt", run.summary.completed_at.map(instant));
    // The evaluators the run is scored with, and what each of them made of its cases.
    state(
        "evaluators",
        Some(::serde_json::Value::Array(
            detail.evaluators.iter().map(evaluator_record).collect(),
        )),
    );
    state(
        "metrics",
        Some(::serde_json::Value::Array(
            metrics.iter().map(evaluator_metric_record).collect(),
        )),
    );
    for (key, value) in run.summary.metadata.iter().flatten() {
        state(&format!("metadata.{key}"), Some(value.clone().into()));
    }
    record(RUN_RECORD_TYPE, attributes, experiment)
}

/// One of the run's evaluators as a record states it.
fn evaluator_record(evaluator: &crate::ops::types::ExperimentEvaluator) -> ::serde_json::Value {
    let mut stated = ::serde_json::Map::new();
    stated.insert(
        "evaluatorId".to_string(),
        evaluator.evaluator_id.clone().into(),
    );
    if let Some(rating_scale) = &evaluator.rating_scale {
        stated.insert("ratingScale".to_string(), rating_scale.clone().into());
    }
    if let Some(score_direction) = &evaluator.score_direction {
        stated.insert(
            "scoreDirection".to_string(),
            score_direction.clone().into(),
        );
    }
    ::serde_json::Value::Object(stated)
}

/// One evaluator's statistics as a record states them: what it scored the run's cases on
/// average, and how many of them it scored at all — with the counts per label for a
/// categorical evaluator, and, for a run with a rule naming it, how many cases met that
/// rule's criterion for it.
fn evaluator_metric_record(metric: &EvaluatorMetric) -> ::serde_json::Value {
    let mut stated = ::serde_json::Map::new();
    stated.insert(
        "evaluatorId".to_string(),
        metric.evaluator_id.clone().into(),
    );
    if let Some(scored_count) = metric.scored_count {
        stated.insert("scoredCount".to_string(), scored_count.into());
    }
    if let Some(average) = metric.average {
        stated.insert("average".to_string(), average.into());
    }
    if let Some(label_counts) = &metric.label_counts {
        stated.insert(
            "labelCounts".to_string(),
            ::serde_json::json!(label_counts.clone()),
        );
    }
    if let Some(passed_count) = metric.passed_count {
        stated.insert("passedCount".to_string(), passed_count.into());
    }
    ::serde_json::Value::Object(stated)
}

/// One optional string as a record states it.
fn text(value: Option<&String>) -> Option<::serde_json::Value> {
    value.map(|value| value.clone().into())
}

/// The run's target as a record states it: which KIND of target the run tested, the version it
/// declared for that target, and where it was reached when the kind names an address.
fn target_record(target: &TargetConfig) -> ::serde_json::Value {
    let mut stated = ::serde_json::Map::new();
    stated.insert("kind".to_string(), super::target_config_member(target).into());
    if let Some(version) = super::target_version(target) {
        stated.insert("version".to_string(), version.into());
    }
    if let Some(endpoint) = target_endpoint(target) {
        stated.insert("endpoint".to_string(), endpoint.into());
    }
    ::serde_json::Value::Object(stated)
}

/// Where the run's target was reached: the AgentCore endpoint it is published at, the URL it
/// answers on, or the endpoint a caller-driven target declares for itself.
fn target_endpoint(target: &TargetConfig) -> Option<String> {
    match target {
        TargetConfig::agentCoreRuntime(runtime) => Some(runtime.endpoint_arn.clone()),
        TargetConfig::httpsEndpoint(endpoint) => endpoint.url.clone(),
        TargetConfig::Custom(custom) => custom.endpoint.clone(),
    }
}

/// The record of ONE case of the run, written when the run ends.
///
/// The case as the producer reported it — the turns it ran and what each evaluator made of
/// them — beside the status the service derived for it, so a reader of the log group sees the
/// same case the API answers for.
pub fn case_record(
    experiment: &StoredExperiment,
    run: &StoredExperimentRun,
    case: &StoredCase,
) -> String {
    let mut attributes = ::serde_json::Map::new();
    let mut state = |name: &str, value: Option<::serde_json::Value>| {
        if let Some(value) = value {
            attributes.insert(name.to_string(), value);
        }
    };
    state(
        "experiment.id",
        Some(experiment.experiment_id.clone().into()),
    );
    state("run.id", Some(run.summary.run_id.clone().into()));
    state("case.id", Some(case.result.case_id.clone().into()));
    state("sessionId", text(case.result.session_id.as_ref()));
    state(
        "executionStatus",
        Some(case.result.execution_status.clone().into()),
    );
    state("status", Some(case.status.clone().into()));
    state("statusReason", text(case.status_reason.as_ref()));
    state("reportedAt", Some(instant(case.reported_at)));
    // The turns the case ran, and what each evaluator made of them.
    state(
        "turns",
        Some(::serde_json::Value::Array(
            case.result.turns.iter().flatten().map(turn_record).collect(),
        )),
    );
    state(
        "evaluators",
        Some(::serde_json::Value::Array(
            case.result
                .evaluators
                .iter()
                .flatten()
                .map(case_evaluator_record)
                .collect(),
        )),
    );
    record(CASE_RECORD_TYPE, attributes, experiment)
}

/// One turn of a case as a record states it.
fn turn_record(turn: &crate::ops::types::CaseTurn) -> ::serde_json::Value {
    let mut stated = ::serde_json::Map::new();
    if let Some(trace_id) = &turn.trace_id {
        stated.insert("traceId".to_string(), trace_id.clone().into());
    }
    if let Some(input) = &turn.input {
        stated.insert("input".to_string(), input.clone().into());
    }
    if let Some(output) = &turn.output {
        stated.insert("output".to_string(), output.clone().into());
    }
    if let Some(truncated) = &turn.truncated {
        stated.insert(
            "truncated".to_string(),
            ::serde_json::json!(truncated.clone()),
        );
    }
    ::serde_json::Value::Object(stated)
}

/// What one evaluator made of one case, as a record states it.
fn case_evaluator_record(
    scoring: &crate::ops::types::CaseEvaluatorResult,
) -> ::serde_json::Value {
    let mut stated = ::serde_json::Map::new();
    stated.insert(
        "evaluatorId".to_string(),
        scoring.evaluator_id.clone().into(),
    );
    if let Some(score) = scoring.score {
        stated.insert("score".to_string(), score.into());
    }
    if let Some(label) = &scoring.label {
        stated.insert("label".to_string(), label.clone().into());
    }
    if let Some(explanation) = &scoring.explanation {
        stated.insert("explanation".to_string(), explanation.clone().into());
    }
    if let Some(truncated) = scoring.explanation_truncated {
        stated.insert("explanationTruncated".to_string(), truncated.into());
    }
    if let Some(error) = &scoring.error {
        stated.insert("error".to_string(), error.code.clone().into());
    }
    ::serde_json::Value::Object(stated)
}
