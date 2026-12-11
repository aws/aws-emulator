// SPDX-License-Identifier: CC0-1.0

//! The metric set a SageMaker BUILT-IN algorithm publishes, as the job that runs it is
//! reported with.
//!
//! # Why a built-in algorithm brings its own metric set
//!
//! `AlgorithmSpecification$MetricDefinitions` is "a list of metric definition objects. Each
//! object specifies the metric name and regular expressions used to parse algorithm logs.
//! SageMaker publishes each metric to Amazon CloudWatch", and each entry is a
//! `MetricDefinition` of a required `Name` and a required `Regex`
//! (`smithy_query(query="shape",shape="AlgorithmSpecification,MetricDefinition")`). The
//! definitions therefore belong to the ALGORITHM whose logs they parse, not to the request
//! that launches a job: a caller's own container publishes whatever metrics the caller
//! declares, while an algorithm AWS itself publishes already emits a fixed set of metrics and
//! already has the expressions that read them out of its logs. The same member's neighbour
//! says so in as many words — time-series metrics are generated without the caller asking
//! when "You use one of the SageMaker built-in algorithms"
//! (`AlgorithmSpecification$EnableSageMakerMetricsTimeSeries`).
//!
//! So a job launched from a built-in algorithm image is reported with that algorithm's own
//! metric set when its request states none, exactly as a job naming a REGISTERED algorithm is
//! reported with the set that algorithm's `TrainingSpecification` declares; a job that states
//! its own keeps exactly those, and a job running a container of the caller's own is reported
//! with none, because nothing here knows what such a container writes.
//!
//! # Which algorithm an image names, and what it publishes
//!
//! A built-in algorithm is published as an image whose repository is the algorithm's own name
//! ("Docker registry paths and example code"), so the algorithm is read off the repository the
//! image path names — through the ONE reading of which built-in algorithm a reference names
//! ([`super::built_in_algorithm_repository`]), the same reading the image's classification
//! follows from. The metric set is then that ALGORITHM's, keyed by its repository, because the
//! metrics a container emits are the container's own:
//!
//! * the gradient-boosted tree algorithm ([`super::BOOSTED_TREES_REPOSITORY`], whose artifacts
//!   this service also models — [`super::boosted_model`]) writes one line per boosting round, so
//!   its metrics are the `<channel>:<eval_metric>` pairs it publishes, read out of those lines
//!   ([`BOOSTED_TREES_METRICS`]);
//! * the linear models algorithm ([`super::LINEAR_MODELS_REPOSITORY`]) — the one built-in
//!   algorithm whose single image is trained for binary classification, multiclass
//!   classification and regression alike — writes a `#quality_metric` line per measurement it
//!   took, a `#progress_metric` line for the run's own progress and a `#throughput_metric` line
//!   per channel it read, so its metrics are the quality metrics of each of those tasks on each
//!   channel it measured them on, beside the metrics of the run itself
//!   ([`LINEAR_MODELS_PUBLISHED`]).
//!
//! A published set is NOT the cross product of an algorithm's metric names with its channels.
//! The linear models algorithm publishes 20 metric names across its three task families, and one
//! entry per name per channel would be 60 entries where `MetricDefinitionList` is `@length 0..40`
//! — so the set cannot be, and is not, uniform across channels: a channel held out for
//! EVALUATION is measured on the evaluation suite, while the data being fitted is measured on the
//! few metrics the fit computes as it goes. Each algorithm's set is therefore stated as the
//! sequence of entries it publishes, one entry per metric per channel that metric is measured on,
//! and reported in that sequence: `MetricDefinitionList` is a `list`, so the position an entry
//! holds is part of the value a read answers with, and the sequence belongs to the algorithm
//! rather than to the read (it is not the order a sort by name answers with).
//!
//! Every OTHER built-in algorithm publishes metrics of its own — the clustering algorithm its
//! mean squared distance, the sequence-to-sequence algorithm its BLEU score, the object detection
//! algorithm its mean average precision — and this service carries none of those sets, so a job
//! on one of those images is reported with NO metric set rather than with another algorithm's
//! names: "a name no container emits would be a name a client could never collect a value for",
//! and a set is reported only for an algorithm whose published metrics are stated here. The same
//! holds for a container of the caller's own, whose metric names are the caller's to declare.

use super::{BOOSTED_TREES_REPOSITORY, LINEAR_MODELS_REPOSITORY};
use crate::ops::types::MetricDefinition;

/// The metric names SageMaker's built-in gradient-boosted tree algorithm publishes, and the
/// ORDER a read reports them in: recorded behaviour, which is where a built-in algorithm's
/// own set is stated at all — a `DescribeTrainingJob` of a job launched from that algorithm's
/// image carries exactly these entries. That algorithm's published metric table names the same
/// `<channel>:<metric>` metrics; neither the entries nor their order follow from the request,
/// so every job on that image is reported with this same set.
///
/// `MetricDefinitionList` is `@length 0..40`, so the whole set is reportable as it stands.
const BOOSTED_TREES_METRICS: &[&str] = &[
    "train:mae",
    "train:merror",
    "validation:mae",
    "validation:logloss",
    "validation:macro_precision",
    "train:mlogloss",
    "validation:binary_f_beta",
    "validation:recall",
    "validation:precision",
    "train:error",
    "train:ndcg",
    "validation:map",
    "validation:auc",
    "train:auc",
    "validation:error",
];

/// The expression that reads the metric `name` out of the gradient-boosted tree algorithm's
/// logs.
///
/// That algorithm writes one line per boosting round — the round in brackets, then each
/// metric as `<channel>-<metric>:<value>` behind a tab, which is the `#011` an Amazon
/// CloudWatch log line carries a tab as. So the expression anchors on the round, then on the
/// metric's own logged token, and captures the number behind it in the decimal or exponent
/// form a floating-point value is written in.
#[must_use]
fn boosted_trees_metric_regex(name: &str) -> String {
    // The logged token of a metric named `<channel>:<metric>`: the same pair, written the way
    // the container writes it into the line.
    let logged = name.replace(':', "-");
    format!(".*\\[[0-9]+\\].*#011{logged}:([-+]?[0-9]*\\.?[0-9]+(?:[eE][-+]?[0-9]+)?).*")
}

/// The gradient-boosted tree algorithm's published metric set, as every job launched from its
/// image is reported with it.
#[must_use]
fn boosted_trees_metric_definitions() -> Vec<MetricDefinition> {
    BOOSTED_TREES_METRICS
        .iter()
        .map(|name| MetricDefinition {
            name: (*name).to_string(),
            regex: boosted_trees_metric_regex(name),
        })
        .collect()
}

/// The channel the data being FITTED is supplied on, and so the channel the metrics of the RUN
/// itself are published under: the objective the fit minimises and how far through the data it is
/// are measured while the model is being fitted.
///
/// The metric a container writes carries the channel it measured, which is why a published metric
/// name is `<channel>:<metric>`.
const TRAIN: &str = "train";

/// The channel a model is evaluated on WHILE it is fitted, held out of the fit
/// (`Channel$ChannelName` carries the name the algorithm expects, and that algorithm's own
/// channel table names this one).
const VALIDATION: &str = "validation";

/// The channel a FITTED model is evaluated on, held out of both the fit and the validation.
const TEST: &str = "test";

/// The marker a quality line carries for a metric whose value is a LOSS — the lower the
/// better.
const LOSS_VALUE: &str = "loss";

/// The marker a quality line carries for a metric whose value is a SCORE — the higher the
/// better.
const SCORE_VALUE: &str = "score";

/// The marker a quality line carries for a metric that is neither, which the container writes
/// as its own `None`.
const NO_VALUE_KIND: &str = "None";

/// The token the container LOGS the F-score of a BINARY classifier as.
///
/// Where a logged token carries a value the RUN's own configuration chooses, the published
/// expression WILDCARDS that part of it rather than naming one run's value: an F-score is logged
/// with the beta it was computed for (`binary_f_<beta>`, whose beta is the `f_beta`
/// hyperparameter's), so one expression reads that metric whatever beta the job was configured
/// with — see [`OBJECTIVE_LOGGED_TOKEN`] for the same rule on the objective's own name.
const BINARY_F_SCORE_TOKEN: &str = "binary_f_\\S+";

/// The token the container LOGS the MACRO-averaged F-score of a multiclass classifier as, whose
/// beta is wildcarded for the same reason as [`BINARY_F_SCORE_TOKEN`]'s.
const MACRO_F_SCORE_TOKEN: &str = "macro_f_\\S+";

/// The token the container LOGS the top-k accuracy of a multiclass classifier as: the token
/// carries the k the accuracy was computed at, which is the run's own configuration, so it is
/// wildcarded like an F-score's beta.
const TOP_K_ACCURACY_TOKEN: &str = "multiclass_top_k_accuracy_\\S+";

/// The token the container LOGS a BALANCED accuracy as — one token, which the algorithm
/// publishes under the metric name of each task family that has such an accuracy, because the
/// line a binary classifier's balanced accuracy is measured on is the line a multiclass
/// classifier's is measured on.
const BALANCED_ACCURACY_TOKEN: &str = "balanced_accuracy";

/// The token the container LOGS the log loss of a binary classifier as.
const BINARY_LOG_LOSS_TOKEN: &str = "binary_logloss";

/// The token the container LOGS the accuracy of a binary classifier as.
const BINARY_ACCURACY_TOKEN: &str = "binary_classification_accuracy";

/// The LINE of the linear models algorithm's log a published metric is read off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum LoggedLine {
    /// The quality line a measurement of the run as a whole is written on.
    Quality,
    /// The quality line a measurement taken on ONE PASS over the data is written on, which
    /// carries the pass it was taken on.
    PerPassQuality,
    /// That container's own progress line, which carries neither a channel nor a kind of value.
    Progress,
    /// That container's own THROUGHPUT line, which reports how many records a second the fit
    /// consumed on the channel it read them from.
    Throughput,
}

/// One metric the linear models algorithm publishes: the channel whose measurement it is, the
/// metric's own name, the token the container LOGS it as, the kind of value its line carries and
/// the line it is written on.
#[derive(Debug, Clone, Copy)]
struct PublishedMetric {
    channel: &'static str,
    metric: &'static str,
    token: &'static str,
    kind: &'static str,
    line: LoggedLine,
}

impl PublishedMetric {
    /// The `{Name, Regex}` entry this metric is published as: its `<channel>:<metric>` name, and
    /// the expression that reads it out of the line its container writes it on.
    #[must_use]
    fn definition(&self) -> MetricDefinition {
        let regex = match self.line {
            LoggedLine::Quality => {
                linear_models_quality_regex(self.channel, self.token, self.kind)
            }
            LoggedLine::PerPassQuality => {
                linear_models_pass_quality_regex(self.channel, self.token, self.kind)
            }
            LoggedLine::Progress => PROGRESS_REGEX.to_string(),
            LoggedLine::Throughput => linear_models_throughput_regex(self.channel),
        };
        MetricDefinition {
            name: format!("{}:{}", self.channel, self.metric),
            regex,
        }
    }
}

/// A metric measured for the run as a whole, read off that container's quality line.
#[must_use]
const fn quality(
    channel: &'static str,
    metric: &'static str,
    token: &'static str,
    kind: &'static str,
) -> PublishedMetric {
    PublishedMetric {
        channel,
        metric,
        token,
        kind,
        line: LoggedLine::Quality,
    }
}

/// A metric measured on every PASS over the data, read off the quality line that carries the
/// pass it was measured on.
#[must_use]
const fn per_pass(
    channel: &'static str,
    metric: &'static str,
    token: &'static str,
    kind: &'static str,
) -> PublishedMetric {
    PublishedMetric {
        channel,
        metric,
        token,
        kind,
        line: LoggedLine::PerPassQuality,
    }
}

/// A metric read off that container's own throughput line.
#[must_use]
const fn throughput(channel: &'static str) -> PublishedMetric {
    PublishedMetric {
        channel,
        metric: THROUGHPUT_METRIC,
        // The throughput line names the metric and the unit its value is in, so neither the
        // token nor the kind below takes part in the expression that reads it.
        token: THROUGHPUT_METRIC,
        kind: NO_VALUE_KIND,
        line: LoggedLine::Throughput,
    }
}

/// How far through its work the run is, read off that container's own progress line.
#[must_use]
const fn progress(channel: &'static str) -> PublishedMetric {
    PublishedMetric {
        channel,
        metric: PROGRESS_METRIC,
        // The progress line carries neither the channel it measured nor a kind of value, so
        // neither takes part in the expression that reads it.
        token: PROGRESS_METRIC,
        kind: NO_VALUE_KIND,
        line: LoggedLine::Progress,
    }
}

/// The metric set the LINEAR MODELS algorithm publishes, in the sequence it publishes them in —
/// one entry per metric per channel its container measures THAT metric on.
///
/// Recorded behaviour, which is where a built-in algorithm's own set and its sequence are stated
/// at all: a `DescribeTrainingJob` of a job launched from that algorithm's image carries these
/// entries, in this sequence, for every such job. Neither the entries nor their order follow from
/// the request, so both belong to the algorithm — and the sequence is not a sort: the channels
/// interleave, so reporting the set sorted by name, or grouped by channel, answers a different
/// entry at nearly every index than the algorithm publishes there.
///
/// The set spans three task families, because that algorithm's single image fits a binary
/// classifier, a multiclass classifier and a regressor alike, so it publishes the binary metrics,
/// the multiclass ones and the regression losses together. The token is the metric's own name
/// except where the container logs it differently ([`BINARY_LOG_LOSS_TOKEN`],
/// [`BALANCED_ACCURACY_TOKEN`]) or logs a value the run configured into it
/// ([`BINARY_F_SCORE_TOKEN`], [`MACRO_F_SCORE_TOKEN`], [`TOP_K_ACCURACY_TOKEN`],
/// [`OBJECTIVE_LOGGED_TOKEN`]), and the kind is the one the metric's value IS — a loss or an
/// error is a loss; an accuracy, a precision, a recall or a gain is a score.
///
/// Where the recording leaves an entry of the sequence unstated, the set is completed by the
/// symmetry of what it does state: a metric one channel held out for evaluation is measured on is
/// a metric the other is measured on too. Four entries stand on that inference rather than on a
/// statement — `validation:macro_f_beta`, `validation:mse`, `test:mae` and
/// `test:binary_balanced_accuracy`, each the counterpart of a metric the recording does state on
/// the other evaluation channel — as does the UNIT the throughput line carries, which no source
/// available here states; the metric it carries (`train:throughput`) is stated.
const LINEAR_MODELS_PUBLISHED: &[PublishedMetric] = &[
    quality(VALIDATION, "binary_log_loss", BINARY_LOG_LOSS_TOKEN, NO_VALUE_KIND),
    quality(TEST, "dcg", "dcg", SCORE_VALUE),
    progress(TRAIN),
    quality(VALIDATION, "mae", "mae", LOSS_VALUE),
    quality(TEST, "binary_f_beta", BINARY_F_SCORE_TOKEN, SCORE_VALUE),
    per_pass(TRAIN, OBJECTIVE_LOSS_METRIC, OBJECTIVE_LOGGED_TOKEN, LOSS_VALUE),
    quality(
        VALIDATION,
        "multiclass_balanced_accuracy",
        BALANCED_ACCURACY_TOKEN,
        SCORE_VALUE,
    ),
    quality(VALIDATION, "macro_precision", "macro_precision", SCORE_VALUE),
    quality(VALIDATION, "dcg", "dcg", SCORE_VALUE),
    quality(TEST, "mse", "mse", LOSS_VALUE),
    quality(VALIDATION, "binary_f_beta", BINARY_F_SCORE_TOKEN, SCORE_VALUE),
    quality(TEST, "macro_recall", "macro_recall", SCORE_VALUE),
    quality(TEST, "absolute_loss", "absolute_loss", LOSS_VALUE),
    quality(TRAIN, "recall", "recall", SCORE_VALUE),
    quality(TRAIN, "mse", "mse", LOSS_VALUE),
    quality(TRAIN, "precision", "precision", SCORE_VALUE),
    quality(
        TRAIN,
        FINAL_OBJECTIVE_LOSS_METRIC,
        OBJECTIVE_LOGGED_TOKEN,
        LOSS_VALUE,
    ),
    quality(TEST, "multiclass_accuracy", "multiclass_accuracy", SCORE_VALUE),
    quality(VALIDATION, "absolute_loss", "absolute_loss", LOSS_VALUE),
    quality(TRAIN, "binary_f_beta", BINARY_F_SCORE_TOKEN, SCORE_VALUE),
    quality(VALIDATION, "macro_f_beta", MACRO_F_SCORE_TOKEN, SCORE_VALUE),
    quality(VALIDATION, "macro_recall", "macro_recall", SCORE_VALUE),
    quality(TEST, "macro_f_beta", MACRO_F_SCORE_TOKEN, SCORE_VALUE),
    quality(TEST, OBJECTIVE_LOSS_METRIC, OBJECTIVE_LOGGED_TOKEN, LOSS_VALUE),
    quality(VALIDATION, "binary_balanced_accuracy", BALANCED_ACCURACY_TOKEN, SCORE_VALUE),
    quality(TEST, "precision", "precision", SCORE_VALUE),
    quality(VALIDATION, "multiclass_top_k_accuracy", TOP_K_ACCURACY_TOKEN, SCORE_VALUE),
    quality(TRAIN, "binary_classification_accuracy", BINARY_ACCURACY_TOKEN, SCORE_VALUE),
    quality(VALIDATION, "multiclass_accuracy", "multiclass_accuracy", SCORE_VALUE),
    quality(TEST, "multiclass_top_k_accuracy", TOP_K_ACCURACY_TOKEN, SCORE_VALUE),
    quality(VALIDATION, "binary_classification_accuracy", BINARY_ACCURACY_TOKEN, SCORE_VALUE),
    quality(TRAIN, "absolute_loss", "absolute_loss", LOSS_VALUE),
    quality(TEST, "binary_classification_accuracy", BINARY_ACCURACY_TOKEN, SCORE_VALUE),
    quality(VALIDATION, "mse", "mse", LOSS_VALUE),
    throughput(TRAIN),
    quality(TEST, "mae", "mae", LOSS_VALUE),
    quality(TEST, "macro_precision", "macro_precision", SCORE_VALUE),
    quality(TEST, "binary_balanced_accuracy", BALANCED_ACCURACY_TOKEN, SCORE_VALUE),
];

/// The objective the fit minimises, published as a quality metric of the training channel —
/// once per pass over the data, and once more for the value the whole run ended on, which that
/// metric's own name marks as the final one.
const OBJECTIVE_LOSS_METRIC: &str = "objective_loss";

/// The objective loss of the run as a WHOLE, published beside the per-pass one.
const FINAL_OBJECTIVE_LOSS_METRIC: &str = "objective_loss:final";

/// The token the container LOGS the objective it minimises as.
///
/// The objective a fit minimises is the one the PREDICTOR being fitted has — that algorithm
/// trains a binary classifier, a multiclass classifier or a regressor from the same container,
/// each logging its own objective (`binary_classifier_objective`, `multiclass_objective`,
/// `regressor_objective`) — and which one a run fits is the run's own configuration. So the
/// published expression wildcards the part of the token that names the predictor, exactly as an
/// F-score's beta is wildcarded in [`BINARY_F_SCORE_TOKEN`]: one expression reads the objective
/// of whichever predictor the job fits, rather than reading one and missing the others.
const OBJECTIVE_LOGGED_TOKEN: &str = "\\S+_objective";

/// How far through its work the run is, published through that container's own progress line
/// rather than as a quality metric.
const PROGRESS_METRIC: &str = "progress";

/// The expression that reads how far through its work the run is: that container's progress
/// line carries no channel and no kind, because it reports the share of the work the run has
/// completed, as a percentage.
const PROGRESS_REGEX: &str = "#progress_metric: host=\\S+, completed (\\S+) %";

/// The metric a container measures as it READS a channel: how many records a second the fit
/// consumed of it, which that container writes on a throughput line of its own.
const THROUGHPUT_METRIC: &str = "throughput";

/// The expression that reads how many records a second the fit consumed of `channel`, off the
/// throughput line that container writes per channel it reads.
#[must_use]
fn linear_models_throughput_regex(channel: &str) -> String {
    format!("#throughput_metric: host=\\S+, {channel} throughput <records/second>=(\\S+)")
}

/// The expression that reads the quality metric logged as `token` for the channel `channel`
/// out of the linear models algorithm's logs.
///
/// That container writes one quality line per measurement — the host that measured it, the
/// channel, the metric's logged token and the kind of value behind it — so the expression
/// anchors on that line and captures the value written after the kind marker.
#[must_use]
fn linear_models_quality_regex(channel: &str, token: &str, kind: &str) -> String {
    format!("#quality_metric: host=\\S+, {channel} {token} <{kind}>=(\\S+)")
}

/// The expression that reads the quality metric logged as `token` for the channel `channel` out
/// of a line that container writes for ONE PASS over the data.
///
/// A measurement taken per pass is logged with the pass it was taken on, between the host that
/// measured it and the channel it measured — so the expression that reads such a metric anchors
/// on that part of the line too, and a measurement of the run as a whole is read by
/// [`linear_models_quality_regex`], whose line carries no pass.
#[must_use]
fn linear_models_pass_quality_regex(channel: &str, token: &str, kind: &str) -> String {
    format!("#quality_metric: host=\\S+, epoch=\\S+, {channel} {token} <{kind}>=(\\S+)")
}

/// The linear models algorithm's published metric set, as every job launched from its image is
/// reported with it: one `{Name, Regex}` entry per metric of [`LINEAR_MODELS_PUBLISHED`], in the
/// sequence that algorithm publishes them in.
#[must_use]
fn linear_models_metric_definitions() -> Vec<MetricDefinition> {
    LINEAR_MODELS_PUBLISHED
        .iter()
        .map(PublishedMetric::definition)
        .collect()
}

/// The metric set the built-in algorithm the image path `image` names publishes, and `None` for
/// a path naming no built-in algorithm image, and for a built-in algorithm whose published
/// metrics this service does not carry — a caller's own container included.
///
/// Read off the ALGORITHM the image names ([`super::built_in_algorithm_repository`]), because
/// that is whose metrics they are: a reference to a REGISTERED algorithm carries its own declared
/// set (`TrainingSpecification$MetricDefinitions`), which is resolved where that reference is.
#[must_use]
pub fn builtin_image_metric_definitions(image: &str) -> Option<Vec<MetricDefinition>> {
    let algorithm = super::built_in_algorithm_repository(image)?;
    if algorithm == BOOSTED_TREES_REPOSITORY {
        return Some(boosted_trees_metric_definitions());
    }
    if algorithm == LINEAR_MODELS_REPOSITORY {
        return Some(linear_models_metric_definitions());
    }
    None
}

/// The metric set an `AlgorithmSpecification` is reported with when it states none of its own
/// and names no registered algorithm: the set of the built-in algorithm its `TrainingImage`
/// names ([`builtin_image_metric_definitions`]), and `None` for a specification that names no
/// image or names one of the caller's own containers.
#[must_use]
pub fn builtin_specification_metric_definitions(
    specification: &crate::ops::types::AlgorithmSpecification,
) -> Option<Vec<MetricDefinition>> {
    specification
        .training_image
        .as_deref()
        .and_then(builtin_image_metric_definitions)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The set a path resolves to: the gradient-boosted tree algorithm's own, the linear models
    /// algorithm's own, or none at all.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Published {
        BoostedTrees,
        LinearModels,
        Nothing,
    }

    /// RULE: the metric set follows the ALGORITHM the image names, so every entry is one of
    /// that algorithm's published metrics with the expression that reads it out of its logs,
    /// and an image naming no built-in algorithm resolves to no set.
    #[test]
    fn the_metric_set_follows_the_built_in_algorithm_the_image_names() {
        // Rows differ along what the rule generalises over: the registry the image is pulled
        // from, whether the path carries a tag, a digest or neither, which built-in algorithm
        // the repository names, and whether it names one at all.
        let rows: [(&str, &str, Published); 10] = [
            (
                "the published algorithm image of one Region",
                "433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost:1",
                Published::BoostedTrees,
            ),
            (
                "the same algorithm published in another Region, with no tag",
                "811284229777.dkr.ecr.us-east-1.amazonaws.com/xgboost",
                Published::BoostedTrees,
            ),
            (
                "the same repository pinned by digest",
                "433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost@sha256:abc",
                Published::BoostedTrees,
            ),
            (
                "the linear models algorithm's published image",
                "433757028032.dkr.ecr.us-west-2.amazonaws.com/linear-learner:1",
                Published::LinearModels,
            ),
            (
                "the same algorithm in another Region, named with no tag",
                "811284229777.dkr.ecr.us-east-1.amazonaws.com/linear-learner",
                Published::LinearModels,
            ),
            (
                "a built-in algorithm whose published metrics this service does not carry",
                "811284229777.dkr.ecr.us-east-1.amazonaws.com/kmeans:1",
                Published::Nothing,
            ),
            (
                "a framework image published beside the algorithms",
                "683313688378.dkr.ecr.us-east-1.amazonaws.com/sagemaker-xgboost:1.7-1",
                Published::Nothing,
            ),
            (
                "the same algorithm repository in the caller's own registry",
                "000000000000.dkr.ecr.us-east-1.amazonaws.com/linear-learner:1",
                Published::Nothing,
            ),
            (
                "a container of the caller's own",
                "000000000000.dkr.ecr.us-east-1.amazonaws.com/trainer:1",
                Published::Nothing,
            ),
            (
                "a repository whose name merely starts the same",
                "433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboostish:1",
                Published::Nothing,
            ),
        ];
        for (case, image, published) in rows {
            let resolved = builtin_image_metric_definitions(image);
            assert_eq!(
                resolved.is_some(),
                published != Published::Nothing,
                "case {case:?}: expected the published set {published:?}, got {resolved:?}"
            );
            let Some(resolved) = resolved else {
                continue;
            };
            // Whichever set it is, every entry is carriable by the members that carry it:
            // `MetricDefinitionList` is `@length 0..40` and `MetricRegex` `@length 1..500`.
            assert!(
                resolved.len() <= 40,
                "case {case:?}: MetricDefinitionList is @length 0..40, got {}",
                resolved.len()
            );
            for entry in &resolved {
                assert!(
                    !entry.name.is_empty() && entry.name.len() <= 255,
                    "case {case:?}: MetricName is @length 1..255, got {:?}",
                    entry.name
                );
                assert!(
                    !entry.regex.is_empty() && entry.regex.len() <= 500,
                    "case {case:?}: MetricRegex is @length 1..500, got {:?}",
                    entry.regex
                );
            }
            match published {
                Published::BoostedTrees => {
                    assert_eq!(
                        resolved.len(),
                        BOOSTED_TREES_METRICS.len(),
                        "case {case:?}: one entry per metric that algorithm publishes, got \
                         {resolved:?}"
                    );
                    for (entry, name) in resolved.iter().zip(BOOSTED_TREES_METRICS) {
                        assert_eq!(
                            entry.name, *name,
                            "case {case:?}: expected the metric {name:?}, got {:?}",
                            entry.name
                        );
                        let logged = name.replace(':', "-");
                        assert!(
                            entry.regex.contains(&format!("#011{logged}:")),
                            "case {case:?}: {name:?}'s expression must read the logged token \
                             {logged:?}, got {:?}",
                            entry.regex
                        );
                    }
                }
                Published::LinearModels => {
                    assert_eq!(
                        resolved.len(),
                        LINEAR_MODELS_PUBLISHED.len(),
                        "case {case:?}: one entry per metric that algorithm publishes, got \
                         {resolved:?}"
                    );
                    // Every entry is a `<channel>:<metric>` measurement of a channel that
                    // algorithm takes data on.
                    let metrics_of = |channel: &str| -> ::std::collections::BTreeSet<String> {
                        resolved
                            .iter()
                            .filter_map(|entry| {
                                entry
                                    .name
                                    .strip_prefix(&format!("{channel}:"))
                                    .map(ToString::to_string)
                            })
                            .collect()
                    };
                    let train = metrics_of(TRAIN);
                    let validation = metrics_of(VALIDATION);
                    let test = metrics_of(TEST);
                    assert_eq!(
                        train.len() + validation.len() + test.len(),
                        resolved.len(),
                        "case {case:?}: every entry measures one of that algorithm's channels, \
                         got {resolved:?}"
                    );
                    // A channel held out for EVALUATION is measured on the evaluation suite,
                    // while the data being FITTED is measured on the few metrics the fit
                    // computes as it goes beside the metrics of the run itself: the set is one
                    // entry per metric per channel measured on it, not one metric list per
                    // channel.
                    assert!(
                        train.len() < validation.len() && train.len() < test.len(),
                        "case {case:?}: the data being fitted is measured on fewer metrics \
                         than a held-out channel, got {train:?} against {validation:?} and \
                         {test:?}"
                    );
                    // Every metric an evaluation channel is measured on is a metric of the
                    // evaluation suite, so the two held-out channels are measured on metrics of
                    // one set rather than on two unrelated ones.
                    let shared: ::std::collections::BTreeSet<&String> =
                        validation.intersection(&test).collect();
                    assert!(
                        shared.len() * 2 > validation.len() + test.len() - shared.len(),
                        "case {case:?}: the channels held out for evaluation are measured on \
                         metrics of one suite, got {validation:?} against {test:?}"
                    );
                    // Nor could the set be the cross product: that algorithm publishes enough
                    // metric names that one entry per name per channel would not fit inside
                    // `MetricDefinitionList`'s own `@length 0..40`.
                    let names: ::std::collections::BTreeSet<&String> =
                        train.union(&validation).chain(test.iter()).collect();
                    assert!(
                        names.len() * 3 > 40,
                        "case {case:?}: the cross product of {} metric names over 3 channels \
                         is carriable, so this rule claims nothing",
                        names.len()
                    );
                    // The sequence is the ALGORITHM's: the channels interleave, so it is
                    // neither grouped by channel nor the order a sort by name answers with.
                    let sequence: Vec<&str> =
                        resolved.iter().map(|entry| entry.name.as_str()).collect();
                    let channel_runs = 1 + sequence
                        .windows(2)
                        .filter(|pair| pair[0].split(':').next() != pair[1].split(':').next())
                        .count();
                    assert!(
                        channel_runs > 3,
                        "case {case:?}: the published sequence interleaves the channels it \
                         measures, got {sequence:?}"
                    );
                    let mut sorted = sequence.clone();
                    sorted.sort_unstable();
                    assert_ne!(
                        sequence, sorted,
                        "case {case:?}: the published sequence is the algorithm's, not the one \
                         a sort by name answers with"
                    );
                    // And the run's own metrics: the objective it minimises, the value that
                    // objective ended on, and its progress through the work, which that
                    // container writes on its progress line.
                    let progress = resolved
                        .iter()
                        .find(|entry| entry.name == "train:progress")
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: expected train:progress in {resolved:?}")
                        });
                    assert!(
                        progress.regex.starts_with("#progress_metric: host="),
                        "case {case:?}: the progress metric is read off the progress line, \
                         got {:?}",
                        progress.regex
                    );
                    for metric in ["train:objective_loss", "train:objective_loss:final"] {
                        assert!(
                            resolved.iter().any(|entry| entry.name == metric),
                            "case {case:?}: expected {metric} in {resolved:?}"
                        );
                    }
                }
                Published::Nothing => unreachable!("an unpublished path resolves to no set"),
            }
        }
    }

    /// The image the gradient-boosted tree algorithm is published as, in one Region.
    const BOOSTED_TREES_IMAGE: &str = "433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost:1";

    /// The image the linear models algorithm is published as, in one Region.
    const LINEAR_MODELS_IMAGE: &str =
        "433757028032.dkr.ecr.us-west-2.amazonaws.com/linear-learner:1";

    /// RULE: a metric's expression reads THAT metric's line and no other's, so no two entries
    /// of a published set share a name, and two entries are read by one expression only where
    /// their container logs ONE token for both of them.
    #[test]
    fn every_published_metric_is_read_by_its_own_expression() {
        for image in [BOOSTED_TREES_IMAGE, LINEAR_MODELS_IMAGE] {
            let resolved =
                builtin_image_metric_definitions(image).expect("a published metric set");
            let names: ::std::collections::BTreeSet<&str> =
                resolved.iter().map(|entry| entry.name.as_str()).collect();
            assert_eq!(
                names.len(),
                resolved.len(),
                "case {image:?}: every entry names a metric of its own, got {resolved:?}"
            );
        }
        // The gradient-boosted tree algorithm logs every metric it publishes under a token of
        // its own, so its set holds one expression per entry.
        let boosted =
            builtin_image_metric_definitions(BOOSTED_TREES_IMAGE).expect("a published set");
        let expressions: ::std::collections::BTreeSet<&str> =
            boosted.iter().map(|entry| entry.regex.as_str()).collect();
        assert_eq!(
            expressions.len(),
            boosted.len(),
            "every entry of that set is read by an expression of its own, got {boosted:?}"
        );
        // The linear models algorithm logs a BALANCED accuracy under one token and publishes it
        // under the metric name of each task family that has one, so an expression of its set is
        // a fact about the LINE it is read off: the set holds one expression per line it reads,
        // which is fewer than one per entry.
        let linear =
            builtin_image_metric_definitions(LINEAR_MODELS_IMAGE).expect("a published set");
        let expressions: ::std::collections::BTreeSet<&str> =
            linear.iter().map(|entry| entry.regex.as_str()).collect();
        let lines: ::std::collections::BTreeSet<(&str, &str, LoggedLine)> =
            LINEAR_MODELS_PUBLISHED
                .iter()
                .map(|published| (published.channel, published.token, published.line))
                .collect();
        assert_eq!(
            expressions.len(),
            lines.len(),
            "every line that set is read off is read by one expression, got {linear:?}"
        );
        assert!(
            expressions.len() < linear.len(),
            "one logged token published under two metric names is read by one expression, got \
             {linear:?}"
        );
    }

    /// RULE: a published entry's expression reads the line its own container writes that metric
    /// on — the channel measured, the token the metric is logged as (wildcarded where the token
    /// carries a value the run configured into it) and the kind of value behind it — so a log
    /// line is read by the entries of the channel and token it carries, and by no other.
    #[test]
    fn a_published_expression_reads_the_line_its_metric_is_logged_on() {
        let definitions = builtin_image_metric_definitions(LINEAR_MODELS_IMAGE)
            .expect("the linear models algorithm's published metric set");
        // Rows differ along what the rule generalises over: the channel measured, the kind of
        // value the line carries (a loss, a score, neither), whether the logged token carries a
        // value the run configured into it (an F-score's beta, a top-k accuracy's k, the
        // objective of the predictor being fitted), and the line the metric is written on — a
        // quality line, the one a per-pass measurement carries the pass on, the progress line or
        // the throughput line. One row is the one token that algorithm publishes under TWO
        // metric names.
        let rows: [(&str, &str, &[&str], &str); 10] = [
            (
                "a loss measured on a held-out channel",
                "#quality_metric: host=algo-1, validation mae <loss>=0.1234",
                &["validation:mae"],
                "0.1234",
            ),
            (
                "a score measured on the data being fitted",
                "#quality_metric: host=algo-1, train precision <score>=0.91",
                &["train:precision"],
                "0.91",
            ),
            (
                "a value of neither kind",
                "#quality_metric: host=algo-2, validation binary_logloss <None>=0.3",
                &["validation:binary_log_loss"],
                "0.3",
            ),
            (
                "an F-score, logged with the beta it was computed for",
                "#quality_metric: host=algo-1, test macro_f_2.0 <score>=0.42",
                &["test:macro_f_beta"],
                "0.42",
            ),
            (
                "a top-k accuracy, logged with the k it was computed at",
                "#quality_metric: host=algo-2, validation multiclass_top_k_accuracy_3 \
                 <score>=0.8",
                &["validation:multiclass_top_k_accuracy"],
                "0.8",
            ),
            (
                "the objective of the predictor being fitted, measured for the whole run",
                "#quality_metric: host=algo-1, test binary_classifier_objective <loss>=0.21",
                &["test:objective_loss"],
                "0.21",
            ),
            (
                "the same objective, measured on one pass over the data",
                "#quality_metric: host=algo-1, epoch=3, train regressor_objective \
                 <loss>=1.5e-2",
                &["train:objective_loss"],
                "1.5e-2",
            ),
            (
                "how far through its work the run is, on the container's progress line",
                "#progress_metric: host=algo-1, completed 64.0 %",
                &["train:progress"],
                "64.0",
            ),
            (
                "how many records a second the fit consumed, on the throughput line",
                "#throughput_metric: host=algo-1, train throughput <records/second>=25000.0",
                &["train:throughput"],
                "25000.0",
            ),
            (
                "a balanced accuracy, the one token published under two metric names",
                "#quality_metric: host=algo-1, validation balanced_accuracy <score>=0.75",
                &[
                    "validation:binary_balanced_accuracy",
                    "validation:multiclass_balanced_accuracy",
                ],
                "0.75",
            ),
        ];
        for (case, line, expected, value) in rows {
            let mut read: Vec<&str> = Vec::new();
            let mut captured: Option<String> = None;
            for entry in &definitions {
                let expression = ::regex::Regex::new(&entry.regex).unwrap_or_else(|_| {
                    panic!("case {case:?}: {:?} is no expression", entry.regex)
                });
                if let Some(found) = expression.captures(line).and_then(|found| found.get(1)) {
                    read.push(entry.name.as_str());
                    captured = Some(found.as_str().to_string());
                }
            }
            read.sort_unstable();
            assert_eq!(
                read, expected,
                "case {case:?}: expected {line:?} to be read by {expected:?}, got {read:?}"
            );
            assert_eq!(
                captured.as_deref(),
                Some(value),
                "case {case:?}: expected the value {value:?} out of {line:?}, got {captured:?}"
            );
        }
    }

    /// RULE: the expression captures the value the container logs, in every floating-point
    /// form it writes one in.
    #[test]
    fn the_expression_reads_the_value_the_container_logs() {
        let definitions = builtin_image_metric_definitions(
            "433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost:1",
        )
        .expect("the built-in algorithm's metric set");
        let entry = definitions
            .iter()
            .find(|entry| entry.name == "validation:auc")
            .expect("a metric of the published set");
        let expression = ::regex::Regex::new(&entry.regex).expect("a usable expression");
        // Rows differ along the form the logged value takes: a plain decimal, an integer, a
        // signed value and an exponent form.
        let rows: [(&str, &str, &str); 4] = [
            ("a decimal", "[0]#011validation-auc:0.8312", "0.8312"),
            ("an integer", "[12]#011validation-auc:1", "1"),
            ("a signed value", "[3]#011validation-auc:-0.5", "-0.5"),
            ("an exponent", "[7]#011validation-auc:1.5e-3", "1.5e-3"),
        ];
        for (case, line, expected) in rows {
            let captured = expression
                .captures(line)
                .and_then(|captures| captures.get(1))
                .map(|value| value.as_str().to_string());
            assert_eq!(
                captured.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?} out of {line:?}, got {captured:?}"
            );
        }
        // A line of another metric is not read as this one's.
        assert!(
            expression.captures("[0]#011validation-logloss:0.2").is_none(),
            "another metric's line must not match validation:auc's expression"
        );
    }
}
