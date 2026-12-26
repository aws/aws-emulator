// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch series a batch evaluation publishes its SCORES as.
//!
//! WHERE A JOB'S METRICS GO is the job's own decision, taken by the start: "the CloudWatch
//! metrics namespace where evaluation result metrics are published. If you omit this value, the
//! service publishes metrics to `Bedrock-AgentCore/Evaluations`" (source: smithy_query
//! query="shape" shape="CloudWatchOutputConfig", member `metricsNamespace`), which is the
//! namespace the start resolved onto the record ([`super::resolved_output_config`]). So this is
//! where the scores of a run become a series a dashboard plots and an alarm is evaluated against:
//! a job that rated sessions and published nothing would leave every metrics consumer of batch
//! evaluation — a dashboard, an alarm, a per-label breakdown — reading an empty namespace.
//!
//! WHAT ONE DATAPOINT IS: one score of one session, published as the measure the EVALUATOR that
//! rated it names — a job running `Builtin.Helpfulness` publishes a `Builtin.Helpfulness` score —
//! so a client watching one evaluator of its agents watches one metric of its own namespace, and
//! a job running several leaves one measure per evaluator. Each score is published under every
//! dimension set a client addresses it by, exactly as one observation of an embedded-metric
//! document is published under each projection it declares:
//!
//! * with NO dimension at all, the evaluator's series over the whole namespace, which is what a
//!   dashboard of "how is this evaluator scoring" plots and what an alarm over it reads;
//! * dimensioned by the SESSION it is the score of ([`SESSION_ID_DIMENSION`]), so a namespace
//!   holds a series for exactly the sessions the job evaluated and a client can read one
//!   session's score on its own;
//! * dimensioned by the SERVICE whose sessions were evaluated ([`SERVICE_NAME_DIMENSION`]), the
//!   series of ONE AGENT across every job that ever rated it, which is what a client holding a
//!   service name and no job id reads — the scores of an agent over time, whichever run measured
//!   them;
//! * dimensioned by the JOB that measured it and the SERVICE whose sessions it evaluated
//!   ([`EVALUATION_JOB_DIMENSION`], [`SERVICE_NAME_DIMENSION`]), which is the series of ONE run:
//!   a namespace a client points several jobs at holds every job's scores, and only this
//!   projection lets a reader take the scores of the job it started — its sample count is how
//!   many sessions that job rated and its sum the total it rated them — apart from another's.
//!
//! A dimension SELECTS a series exactly in the reads that take one (`GetMetricStatistics`,
//! `GetMetricData`), so a score published under one projection cannot be read under another:
//! each projection a client addresses a score by is published, rather than left to be derived
//! from a wider one.
//!
//! A run that rated no session publishes nothing at all, which is what a filter matching no
//! logged session comes to.
//!
//! WHERE THEY ARE WRITTEN is the CloudWatch emulator's OWN metric store — the very series
//! `ListMetrics`, `GetMetricStatistics`, `GetMetricData` and the alarm evaluation read — reached
//! through the shared engine, so one metric has one home and a publisher cannot drift from its
//! readers. This is the same seam this service's built-in tools publish their session gauge
//! through ([`super::session_metrics`]); nothing travels over `PutMetricData`.
//!
//! Nothing here fails a run: the datapoints are published off a job whose results are already
//! written, so an engine carrying no CloudWatch store, or one at capacity, drops the sample and
//! the job is reported exactly as it was.

use std::time::SystemTime;

use ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;

use super::EvaluationScore;

/// The measure a score is published as where the job names NO evaluator at all: the
/// evaluation-score metric of the GenAI semantic conventions, whose result event this service
/// already writes (`gen_ai.evaluation.result`, with `gen_ai.evaluation.score.value` on it). A
/// score an evaluator gave is published as the measure that evaluator names instead.
pub const EVALUATION_SCORE_METRIC: &str = "gen_ai.evaluation.score";

/// The dimension naming the session a score is of: the one thing one score of a job is told
/// apart from another's by, spelled as the OpenTelemetry attribute the session is read from and
/// as the result record carries it, so the series and the record name a session the same way.
pub const SESSION_ID_DIMENSION: &str = "session.id";

/// The dimension naming the SERVICE whose sessions a score belongs to: the `service.name` the
/// job's data source selects its sessions by ("matches the `service.name` resource attribute in
/// its traces", source: smithy_query query="shape" shape="CloudWatchLogsSourceConfig", member
/// `serviceNames`), spelled as the spans and the result records spell it.
pub const SERVICE_NAME_DIMENSION: &str = "service.name";

/// The dimension naming the batch evaluation JOB a score was measured by, carrying that job's
/// ARN — the name a client holds a started job by across accounts and Regions, and the one it
/// can read a series of its own run under.
pub const EVALUATION_JOB_DIMENSION: &str = "evaluationJobId";

/// The `StorageResolution` these datapoints are published at, in seconds: the regular
/// resolution, "which CloudWatch stores at 1-minute resolution"
/// (`MetricDatum$StorageResolution`).
const STANDARD_STORAGE_RESOLUTION_SECONDS: i32 = 60;

/// The measure one score is published as: the evaluator that rated the session, or the
/// convention's own evaluation-score measure where the job names none.
#[must_use]
pub fn score_measure(score: &EvaluationScore) -> &str {
    score
        .evaluator_id
        .as_deref()
        .filter(|evaluator_id| !evaluator_id.is_empty())
        .unwrap_or(EVALUATION_SCORE_METRIC)
}

/// The job ONE run's scores belong to, as the series they are published under name it: the
/// service whose sessions the job evaluated and the job itself.
#[derive(Debug, Clone, Default)]
pub struct ScoredJob {
    /// The `service.name` the job's data source selected its sessions by, or empty where it
    /// named none.
    pub service_name: String,
    /// The ARN of the job that measured the scores.
    pub evaluation_job_arn: String,
}

/// The series ONE score belongs to, in the namespace the job publishes into: the evaluator's own
/// series over the whole namespace, the series of the session it is the score of, the series of
/// the evaluated service, and the series of that service and the job that measured it.
#[must_use]
pub fn score_series(
    namespace: &str,
    job: &ScoredJob,
    score: &EvaluationScore,
) -> Vec<cloudwatch::state::MetricKey> {
    let whole_namespace = cloudwatch::state::MetricKey {
        namespace: namespace.to_string(),
        metric_name: score_measure(score).to_string(),
        dimensions: cloudwatch::state::DimensionSet::new(),
    };
    let mut dimensions = cloudwatch::state::DimensionSet::new();
    dimensions.insert(SESSION_ID_DIMENSION.to_string(), score.session_id.clone());
    let of_the_session = cloudwatch::state::MetricKey {
        dimensions,
        ..whole_namespace.clone()
    };
    let mut series = vec![whole_namespace.clone(), of_the_session];
    // A dimension carries a value, so a series is published only where there is one to carry: a
    // run that knows neither the service it evaluated nor the job it belongs to has neither of
    // the two projections below.
    if !job.service_name.is_empty() {
        // The evaluated SERVICE's own series, which is what a client holding the agent's name
        // reads whether or not it knows which job measured the score.
        let mut dimensions = cloudwatch::state::DimensionSet::new();
        dimensions.insert(
            SERVICE_NAME_DIMENSION.to_string(),
            job.service_name.clone(),
        );
        series.push(cloudwatch::state::MetricKey {
            dimensions: dimensions.clone(),
            ..whole_namespace.clone()
        });
        if !job.evaluation_job_arn.is_empty() {
            dimensions.insert(
                EVALUATION_JOB_DIMENSION.to_string(),
                job.evaluation_job_arn.clone(),
            );
            series.push(cloudwatch::state::MetricKey {
                dimensions,
                ..whole_namespace
            });
        }
    }
    series
}

/// Publish one datapoint per score into `namespace`, and make the alarms watching those series
/// due for evaluation.
///
/// Call it with NO store guard of this service held: it takes CloudWatch's own store to append
/// the datapoints.
pub fn publish_evaluation_scores<Eng: Send + Sync + 'static>(
    engine: &Eng,
    namespace: &str,
    job: &ScoredJob,
    scores: &[EvaluationScore],
    at: SystemTime,
) {
    if namespace.is_empty() || scores.is_empty() {
        return;
    }
    let Some(state) = cloudwatch::state::service_state(engine) else {
        return;
    };
    let at_secs = epoch_secs(at);
    let mut store = state.lock();
    let mut written: Vec<cloudwatch::state::WrittenSeries> = Vec::new();
    for score in scores {
        for key in score_series(namespace, job, score) {
            // ONE observation of the score this session was rated with, so every statistic over
            // the period it lands in reports that score rather than a total of ratings.
            let datum = cloudwatch::state::StoredDatum {
                timestamp_secs: at_secs,
                sample_count: 1.0,
                sum: score.value,
                minimum: score.value,
                maximum: score.value,
                // A score is a share of what was expected, so it is measured in no unit at all.
                unit: Some(cloudwatch::state::UNIT_NONE.to_string()),
                storage_resolution: STANDARD_STORAGE_RESOLUTION_SECONDS,
            };
            if store.append_datapoints(key.clone(), vec![datum]).is_err() {
                // The metric store holds no more series. The job's results are written either
                // way; the dropped score is reported where a developer can see it.
                ::tracing::warn!(
                    namespace = %namespace,
                    session_id = %score.session_id,
                    "the CloudWatch metric store is at capacity, so this evaluation score was not \
                     published"
                );
                continue;
            }
            written.push(cloudwatch::state::WrittenSeries {
                key,
                units: vec![cloudwatch::state::UNIT_NONE.to_string()],
            });
        }
    }
    // An alarm on an evaluation score is an alarm on one of these series, so the arriving
    // datapoints are what makes its next evaluation due.
    store.make_alarms_due(&written, at_secs);
}

/// `at` as the epoch seconds a stored datapoint carries, which is the unit CloudWatch's own
/// readers window by.
fn epoch_secs(at: SystemTime) -> f64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: one score is published under the measure its evaluator names, into the job's
    /// namespace, under every projection a reader of those scores takes them by — the whole
    /// namespace, the session it is the score of, the evaluated service, and the job that
    /// measured it.
    #[test]
    fn one_score_is_published_under_the_measure_its_evaluator_names() {
        let score = EvaluationScore {
            session_id: "sess-1".to_string(),
            evaluator_id: Some("Builtin.Helpfulness".to_string()),
            value: 1.0,
            label: super::super::SCORE_LABEL_PASS.to_string(),
        };
        let job = ScoredJob {
            service_name: "checkout-agent".to_string(),
            evaluation_job_arn: "arn:aws:bedrock-agentcore:us-east-1:123456789012:batch-evaluate/\
                 nightly-abcdefghij"
                .to_string(),
        };
        let series = score_series("acme/evaluations", &job, &score);
        assert_eq!(
            series.len(),
            4,
            "case \"a scored session\": expected the evaluator's own series, the session's, the \
             evaluated service's and the job's, got {series:?}"
        );
        for key in &series {
            assert_eq!(
                (key.namespace.as_str(), key.metric_name.as_str()),
                ("acme/evaluations", "Builtin.Helpfulness"),
                "case \"a scored session\": expected the job's namespace and the evaluator's own \
                 measure, got {key:?}"
            );
        }
        assert!(
            series[0].dimensions.is_empty(),
            "case \"the whole namespace\": expected the evaluator's series to carry no dimension, \
             got {:?}",
            series[0]
        );
        let of_the_session = &series[1];
        assert_eq!(
            of_the_session
                .dimensions
                .get(SESSION_ID_DIMENSION)
                .map(String::as_str),
            Some("sess-1"),
            "case \"the session's series\": expected the session to be its one dimension, got \
             {of_the_session:?}"
        );
        assert_eq!(
            of_the_session.dimensions.len(),
            1,
            "case \"the session's series\": expected the session to be its one dimension, got \
             {of_the_session:?}"
        );
        let of_the_service = &series[2];
        assert_eq!(
            (
                of_the_service
                    .dimensions
                    .get(SERVICE_NAME_DIMENSION)
                    .map(String::as_str),
                of_the_service.dimensions.len(),
            ),
            (Some(job.service_name.as_str()), 1),
            "case \"the evaluated service's series\": expected the service to be its one \
             dimension, got {of_the_service:?}"
        );
        let of_the_job = &series[3];
        assert_eq!(
            (
                of_the_job
                    .dimensions
                    .get(SERVICE_NAME_DIMENSION)
                    .map(String::as_str),
                of_the_job
                    .dimensions
                    .get(EVALUATION_JOB_DIMENSION)
                    .map(String::as_str),
                of_the_job.dimensions.len(),
            ),
            (
                Some(job.service_name.as_str()),
                Some(job.evaluation_job_arn.as_str()),
                2
            ),
            "case \"the job's series\": expected the evaluated service and the job to be its two \
             dimensions, got {of_the_job:?}"
        );

        // A run that knows neither the service it evaluated nor the job it belongs to publishes
        // neither of their series, rather than ones dimensioned by nothing.
        let anonymous = score_series("acme/evaluations", &ScoredJob::default(), &score);
        assert_eq!(
            anonymous.len(),
            2,
            "case \"a job naming no service\": expected the namespace's and the session's series \
             alone, got {anonymous:?}"
        );

        // A run that knows the service it evaluated but holds no ARN to be told apart by has the
        // service's own series and no series of the job: each projection is published only where
        // every dimension it carries has a value.
        let unnamed_job = score_series(
            "acme/evaluations",
            &ScoredJob {
                service_name: job.service_name.clone(),
                evaluation_job_arn: String::new(),
            },
            &score,
        );
        assert_eq!(
            (
                unnamed_job.len(),
                unnamed_job
                    .last()
                    .map(|key| key.dimensions.len())
                    .unwrap_or_default(),
            ),
            (3, 1),
            "case \"a job holding no ARN\": expected the evaluator's own series, the session's \
             and the evaluated service's, got {unnamed_job:?}"
        );

        // A job that names no evaluator rates the session under none, so the score is published
        // as the convention's own evaluation-score measure rather than under an empty name.
        let unevaluated = EvaluationScore {
            evaluator_id: None,
            ..score
        };
        assert_eq!(
            score_measure(&unevaluated),
            EVALUATION_SCORE_METRIC,
            "case \"a job naming no evaluator\": expected the convention's own measure"
        );
    }
}
