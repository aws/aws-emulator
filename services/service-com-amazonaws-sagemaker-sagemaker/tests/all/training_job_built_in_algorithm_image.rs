// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for what `DescribeTrainingJob` reports about a job launched from an
//! image AWS itself publishes as a BUILT-IN algorithm.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, on the harness
//! `tests/all/inference_deployment_lifecycle.rs` owns, so what these tests exercise is what a
//! real SDK client gets.
//!
//! The rules under test, each over a TABLE of inputs rather than one call:
//!
//! * the CLASSIFICATION a job's image is reported with follows from the image the path names —
//!   an image published as a built-in algorithm, out of a registry AWS publishes SageMaker's
//!   containers from in that Region, is a first-party algorithm image, and an image whose
//!   family nothing states is reported with no classification;
//! * the METRIC SET a job is reported with follows from the built-in algorithm the image names,
//!   keyed by that algorithm: the linear models algorithm's quality, progress and throughput
//!   metrics — one entry per metric per channel its container measures that metric on, each read
//!   out of the line its container writes it on — the gradient-boosted tree algorithm's own
//!   metrics for its image, and no set at all for a built-in algorithm whose published metrics
//!   this service does not carry;
//! * nothing the job reports about its image is an address or a version this emulator resolved
//!   for itself: it pulls no image, so no digest path of one is announced.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{Emulator, ACCOUNT};
use crate::training_job_admission::training_body;
// The image-path form, the `AlgorithmSpecification` that names an image and the classification
// AWS publishes a built-in algorithm's image with are the sibling suite's
// (`tests/all/training_job_algorithm_image_detail.rs`): both suites are modules of the same test
// binary, so each is stated once.
use crate::training_job_algorithm_image_detail::{
    image_path, specification, FIRST_PARTY_ALGORITHM,
};

/// The channels the linear models algorithm takes data on, in the names that algorithm's own
/// channel table gives them.
const CHANNELS: &[&str] = &["train", "validation", "test"];

/// The kinds of value a quality line carries: a loss, a score, or neither — which that
/// container writes as its own `None`.
const VALUE_KINDS: &[&str] = &["loss", "score", "None"];

/// The expression that reads how far through its work a run is, off that container's own
/// progress line, which carries neither a channel nor a kind of value.
const PROGRESS_REGEX: &str = "#progress_metric: host=\\S+, completed (\\S+) %";

/// Metrics the linear models algorithm publishes that a metric set built as the CROSS PRODUCT of
/// its metric names with its channels could not carry: that algorithm names enough metrics for
/// the product to be larger than `MetricDefinitionList`'s own `@length 0..40`, so what it
/// publishes is one entry per metric per channel measured on it — including a metric measured on
/// one channel and not another.
///
/// Written out here rather than read from `state::builtin_algorithm_metrics`, so a set edited in
/// the implementation fails this test instead of silently moving with it.
const PUBLISHED_SPOT_CHECKS: &[&str] = &[
    "train:binary_classification_accuracy",
    "validation:binary_classification_accuracy",
    "validation:multiclass_top_k_accuracy",
    "test:multiclass_top_k_accuracy",
    "test:macro_f_beta",
    "test:objective_loss",
    "test:precision",
    "validation:binary_balanced_accuracy",
    "train:absolute_loss",
    "train:objective_loss",
    "train:objective_loss:final",
    "train:progress",
    "train:throughput",
];

/// Create the training job `name` on the image `image` and read it back.
async fn job_on_image(emulator: &Emulator, name: &str, image: &str) -> Value {
    let body = training_body(name, specification(image), "s3://demo/output/");
    emulator.ok("CreateTrainingJob", &body).await;
    emulator
        .ok("DescribeTrainingJob", &json!({ "TrainingJobName": name }))
        .await
}

/// RULE: the classification a job's image is reported with is a fact about the IMAGE the path
/// names — a repository AWS publishes a built-in algorithm as, in a registry AWS publishes
/// SageMaker's containers from in the Region the host names — so every other path is reported
/// with no classification at all.
#[tokio::test]
async fn the_image_classification_follows_the_image_the_path_names() {
    // Rows differ along what the rule generalises over: which published registry (and so which
    // Region) the path names, which built-in algorithm's repository it names, whether it
    // carries a tag, a digest or neither, whose registry the host addresses, and whether the
    // repository names an algorithm at all. `kmeans`, `pca` and `factorization-machines` are
    // repositories the issue that motivated this suite did not cite.
    let rows: Vec<(&str, String, Option<&str>)> = vec![
        (
            "a published algorithm repository in one Region",
            format!("{}:1", image_path("433757028032", "us-west-2", "xgboost")),
            Some(FIRST_PARTY_ALGORITHM),
        ),
        (
            "another published algorithm in another Region",
            format!(
                "{}:1",
                image_path("811284229777", "us-east-1", "linear-learner")
            ),
            Some(FIRST_PARTY_ALGORITHM),
        ),
        (
            "a published algorithm named with no tag at all",
            image_path("433757028032", "us-west-2", "kmeans"),
            Some(FIRST_PARTY_ALGORITHM),
        ),
        (
            "a published algorithm pinned by digest",
            format!(
                "{}@sha256:{}",
                image_path("174872318107", "us-west-2", "pca"),
                "2".repeat(64)
            ),
            Some(FIRST_PARTY_ALGORITHM),
        ),
        (
            "a published algorithm of a third Region",
            format!(
                "{}:1",
                image_path("664544806723", "eu-central-1", "factorization-machines")
            ),
            Some(FIRST_PARTY_ALGORITHM),
        ),
        (
            "a framework image published beside the algorithms",
            format!(
                "{}:1.7-1",
                image_path("246618743249", "us-west-2", "sagemaker-xgboost")
            ),
            None,
        ),
        (
            "a deep-learning container",
            format!(
                "{}:2.1-cpu",
                image_path("763104351884", "us-west-2", "pytorch-inference")
            ),
            None,
        ),
        (
            "the same algorithm repository in the caller's own registry",
            format!("{}:1", image_path(ACCOUNT, "us-east-1", "linear-learner")),
            None,
        ),
        (
            "a published registry account inside another Region's host",
            format!("{}:1", image_path("433757028032", "us-east-1", "xgboost")),
            None,
        ),
        (
            "a container of the caller's own",
            format!("{}:1", image_path(ACCOUNT, "us-east-1", "trainer")),
            None,
        ),
        (
            "a repository whose name merely starts the same",
            format!("{}:1", image_path("433757028032", "us-west-2", "xgboostish")),
            None,
        ),
        (
            "a registry that is no Amazon ECR registry",
            "registry.example.com/xgboost:1".to_string(),
            None,
        ),
    ];

    for (index, (case, image, classification)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let name = format!("classified-{index}");
        let described = job_on_image(&emulator, &name, &image).await;
        let reported = described
            .get("ImageMetadata")
            .unwrap_or_else(|| panic!("case {case:?}: expected ImageMetadata in {described}"));
        assert_eq!(
            reported.get("SpecifiedImage").and_then(Value::as_str),
            Some(image.as_str()),
            "case {case:?}: the image the job runs is reported as specified, got {reported:?}"
        );
        assert_eq!(
            reported.get("ImageType").and_then(Value::as_str),
            classification,
            "case {case:?}: expected the classification {classification:?} for {image:?}, \
             got {reported:?}"
        );
        // No address and no image version this emulator resolved for itself is announced: it
        // pulls no image, so there is no digest path of one to report.
        for absent in ["ResolvedImage", "ResolutionTime"] {
            assert!(
                reported.get(absent).is_none(),
                "case {case:?}: {absent} names a resolution this service did not make, got \
                 {reported:?}"
            );
        }
    }
}

/// The token the linear models algorithm's container LOGS a metric as, where that token is not
/// the metric's own name — wildcarded where it carries a value the run configured into it (the
/// beta an F-score was computed for, the k a top-k accuracy was computed at, the predictor whose
/// objective the fit minimises) and shared where one logged token is published under two metric
/// names (the balanced accuracy of either task family).
///
/// Written out here rather than read from `state::builtin_algorithm_metrics`, so a set edited in
/// the implementation fails this test instead of silently moving with it.
const LOGGED_TOKENS: &[(&str, &str)] = &[
    ("binary_f_beta", "binary_f_\\S+"),
    ("macro_f_beta", "macro_f_\\S+"),
    ("binary_log_loss", "binary_logloss"),
    ("binary_balanced_accuracy", "balanced_accuracy"),
    ("multiclass_balanced_accuracy", "balanced_accuracy"),
    ("multiclass_top_k_accuracy", "multiclass_top_k_accuracy_\\S+"),
    ("objective_loss", "\\S+_objective"),
    ("objective_loss:final", "\\S+_objective"),
];

/// Whether `regex` reads the metric `metric` of `channel` out of the line the linear models
/// algorithm's container writes THAT metric on, under the token it logs it as: the quality line a
/// measurement of the run as a whole is written on, the quality line a per-pass measurement
/// carries the pass it was taken on, that container's own progress line, or its throughput line.
fn reads_its_own_token(channel: &str, metric: &str, regex: &str) -> bool {
    if metric == "progress" {
        return regex == PROGRESS_REGEX;
    }
    if metric == "throughput" {
        return regex
            == format!(
                "#throughput_metric: host=\\S+, {channel} throughput <records/second>=(\\S+)"
            );
    }
    let token = LOGGED_TOKENS
        .iter()
        .find(|(name, _)| *name == metric)
        .map_or(metric, |(_, token)| *token);
    VALUE_KINDS.iter().any(|kind| {
        regex == format!("#quality_metric: host=\\S+, {channel} {token} <{kind}>=(\\S+)")
            || regex
                == format!(
                    "#quality_metric: host=\\S+, epoch=\\S+, {channel} {token} <{kind}>=(\\S+)"
                )
    })
}

/// The published set a job on an image is reported with: the linear models algorithm's own, the
/// gradient-boosted tree algorithm's own, or none — which is what a built-in algorithm whose
/// published metrics this service does not carry resolves to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Published {
    LinearModels,
    BoostedTrees,
    Nothing,
}

/// RULE: the metric set a job is reported with is the one the ALGORITHM its image names
/// publishes, keyed by that algorithm — the linear models algorithm's quality and progress
/// metrics for its image, the gradient-boosted tree algorithm's own for its image, and none at
/// all for a built-in algorithm whose published metrics this service does not carry, rather than
/// another algorithm's names.
#[tokio::test]
async fn a_job_from_a_published_algorithm_image_reports_that_algorithms_metric_set() {
    // Rows differ along which published algorithm the image names, which Region's registry
    // publishes it, and how the path names the image — the last of which never changes the set,
    // because the set belongs to the algorithm's container rather than to the reference.
    let rows: Vec<(&str, String, Published)> = vec![
        (
            "the linear models algorithm with a tag",
            format!(
                "{}:1",
                image_path("433757028032", "us-west-2", "linear-learner")
            ),
            Published::LinearModels,
        ),
        (
            "the same algorithm in another Region, with no tag",
            image_path("811284229777", "us-east-1", "linear-learner"),
            Published::LinearModels,
        ),
        (
            "the same algorithm pinned by digest",
            format!(
                "{}@sha256:{}",
                image_path("433757028032", "us-west-2", "linear-learner"),
                "3".repeat(64)
            ),
            Published::LinearModels,
        ),
        (
            "the gradient-boosted tree algorithm",
            format!("{}:1", image_path("433757028032", "us-west-2", "xgboost")),
            Published::BoostedTrees,
        ),
        (
            "a clustering algorithm whose published metrics this service does not carry",
            format!("{}:1", image_path("811284229777", "us-east-1", "kmeans")),
            Published::Nothing,
        ),
        (
            "an anomaly-detection algorithm, likewise",
            format!(
                "{}:1",
                image_path("174872318107", "us-west-2", "randomcutforest")
            ),
            Published::Nothing,
        ),
        (
            "a container of the caller's own",
            format!("{}:1", image_path(ACCOUNT, "us-east-1", "trainer")),
            Published::Nothing,
        ),
    ];

    for (index, (case, image, published)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let name = format!("published-metrics-{index}");
        let described = job_on_image(&emulator, &name, &image).await;
        let member = described.pointer("/AlgorithmSpecification/MetricDefinitions");
        if published == Published::Nothing {
            assert_eq!(
                member, None,
                "case {case:?}: an algorithm whose published metrics this service does not \
                 carry must be reported with no metric set, got {described:?}"
            );
            continue;
        }
        let reported = member
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected MetricDefinitions in {described}"));
        // `MetricDefinitionList` is `@length 0..40`, so the whole published set is carriable
        // by the member that carries it.
        assert!(
            reported.len() <= 40,
            "case {case:?}: MetricDefinitionList is @length 0..40, got {} entries",
            reported.len()
        );
        let entry_of = |metric: &str| -> Option<&Value> {
            reported
                .iter()
                .find(|entry| entry.get("Name").and_then(Value::as_str) == Some(metric))
        };
        if published == Published::BoostedTrees {
            // That algorithm's container writes one line per boosting round, so each of its
            // metrics is read off its own `#011`-separated log token — and none of them off
            // the quality line the linear models algorithm writes.
            for entry in reported {
                let metric = entry
                    .get("Name")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| panic!("case {case:?}: expected a Name in {entry}"));
                let regex = entry
                    .get("Regex")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| panic!("case {case:?}: expected a Regex in {entry}"));
                let logged = metric.replace(':', "-");
                assert!(
                    regex.contains(&format!("#011{logged}:")),
                    "case {case:?}: {metric:?} must be read off that algorithm's own log \
                     token {logged:?}, got {regex:?}"
                );
                assert!(
                    !regex.starts_with("#quality_metric:"),
                    "case {case:?}: {metric:?} must not be read off another algorithm's \
                     quality line, got {regex:?}"
                );
            }
            assert!(
                entry_of("train:progress").is_none(),
                "case {case:?}: that algorithm publishes no progress metric, got {reported:?}"
            );
            continue;
        }
        // Every entry is a `<channel>:<metric>` measurement of a channel that algorithm takes
        // data on, read off one of the lines its container writes.
        let mut metrics_of: Vec<(&str, Vec<&str>)> = CHANNELS
            .iter()
            .map(|channel| (*channel, Vec::new()))
            .collect();
        for entry in reported {
            let metric = entry
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: expected a Name in {entry}"));
            let regex = entry
                .get("Regex")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: expected a Regex in {entry}"));
            let (channel, metric_name) = metric
                .split_once(':')
                .unwrap_or_else(|| panic!("case {case:?}: {metric:?} names no channel"));
            let held = metrics_of
                .iter_mut()
                .find(|(known, _)| *known == channel)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {metric:?} names no channel that algorithm takes")
                });
            held.1.push(metric);
            assert!(
                reads_its_own_token(channel, metric_name, regex),
                "case {case:?}: {metric:?} must be read out of the line that container writes \
                 it on, under the token it logs it as, got {regex:?}"
            );
            assert!(
                !regex.is_empty() && regex.len() <= 500,
                "case {case:?}: MetricRegex is @length 1..500, got {regex:?}"
            );
        }
        // A channel held out for EVALUATION is measured on the evaluation suite, while the data
        // being FITTED is measured on the few metrics the fit computes as it goes beside the
        // metrics of the run itself.
        let suite_of = |channel: &str| -> Vec<String> {
            let mut suite: Vec<String> = metrics_of
                .iter()
                .find(|(known, _)| known == &channel)
                .map(|(_, metrics)| {
                    metrics
                        .iter()
                        .filter_map(|metric| metric.split_once(':'))
                        .map(|(_, metric)| metric.to_string())
                        .collect()
                })
                .unwrap_or_default();
            suite.sort();
            suite
        };
        assert!(
            suite_of("train").len() < suite_of("validation").len()
                && suite_of("train").len() < suite_of("test").len(),
            "case {case:?}: the data being fitted is measured on fewer metrics than a held-out \
             channel, got {reported:?}"
        );
        // Each of these is published, and a cross product of the algorithm's metric names with
        // its channels could carry none of them: it would not fit the member that carries it.
        for metric in PUBLISHED_SPOT_CHECKS {
            assert!(
                entry_of(metric).is_some(),
                "case {case:?}: expected the published metric {metric:?} in {reported:?}"
            );
        }
        let progress = entry_of("train:progress")
            .and_then(|entry| entry.get("Regex"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected train:progress in {reported:?}"));
        assert_eq!(
            progress, PROGRESS_REGEX,
            "case {case:?}: the run's progress is read off that container's progress line"
        );
        // The sequence is the ALGORITHM's: the channels interleave, so it is neither grouped by
        // channel nor the order a sort by name answers with.
        let sequence: Vec<&str> = reported
            .iter()
            .filter_map(|entry| entry.get("Name").and_then(Value::as_str))
            .collect();
        let channel_runs = 1 + sequence
            .windows(2)
            .filter(|pair| pair[0].split(':').next() != pair[1].split(':').next())
            .count();
        assert!(
            channel_runs > CHANNELS.len(),
            "case {case:?}: the published sequence interleaves the channels it measures, got \
             {sequence:?}"
        );
        let mut sorted = sequence.clone();
        sorted.sort_unstable();
        assert_ne!(
            sequence, sorted,
            "case {case:?}: the published sequence is the algorithm's, not the one a sort by \
             name answers with"
        );
    }
}

/// RULE: the published set fills an ABSENT member, so a job that states metric definitions of
/// its own keeps exactly those, whichever built-in algorithm's image it runs.
#[tokio::test]
async fn a_job_that_states_its_own_metrics_keeps_them_on_a_published_algorithm_image() {
    // Rows differ along the image the job runs — each an algorithm whose own set the service
    // would otherwise resolve — and along the set the job states.
    let rows: Vec<(&str, String, Value)> = vec![
        (
            "one stated metric on the linear models algorithm",
            format!(
                "{}:1",
                image_path("433757028032", "us-west-2", "linear-learner")
            ),
            json!([{ "Name": "train:objective", "Regex": "objective=(\\S+)" }]),
        ),
        (
            "several stated metrics on the gradient-boosted tree algorithm",
            format!("{}:1", image_path("433757028032", "us-west-2", "xgboost")),
            json!([
                { "Name": "train:loss", "Regex": "loss=(\\S+)" },
                { "Name": "validation:loss", "Regex": "val_loss=(\\S+)" },
            ]),
        ),
    ];

    for (index, (case, image, stated)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let name = format!("stated-metrics-{index}");
        let mut algorithm = specification(&image);
        algorithm["MetricDefinitions"] = stated.clone();
        let body = training_body(&name, algorithm, "s3://demo/output/");
        emulator.ok("CreateTrainingJob", &body).await;
        let described = emulator
            .ok("DescribeTrainingJob", &json!({ "TrainingJobName": name }))
            .await;
        assert_eq!(
            described.pointer("/AlgorithmSpecification/MetricDefinitions"),
            Some(&stated),
            "case {case:?}: the request's own metric set must be kept, got {described:?}"
        );
    }
}
