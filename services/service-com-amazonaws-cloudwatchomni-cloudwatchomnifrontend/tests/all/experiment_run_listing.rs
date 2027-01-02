// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `ListExperimentRuns`.
//!
//! The rule under test: **a listing of an experiment's runs is a READING of the runs that
//! experiment holds — every run it still holds and no other, reported as the summary the run
//! already reports to every reader of it, newest first, cut at the page size the request asked
//! for, with a `nextToken` that resumes the rest of that same sequence and is absent on the
//! last page; an id the account holds no experiment under names no collection to list.**
//!
//! Every assertion is made against what the operations themselves answer: the runs come from
//! `PutExperimentRunResults`, their ends from `CompleteExperimentRun`, `StopExperimentRun` and
//! `DeleteExperimentRun`, and each listed summary is checked against what `GetExperimentRun`
//! answers for the same run — never against a copy kept beside them.
//!
//! The rows differ along what the rule generalises over: how many runs the experiment holds,
//! the page size the request names (one, several, exactly the run count, more than it, and the
//! default the member declares), where the runs are in their lifecycle, and what a token
//! carries.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, OperationError, Service,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::complete_experiment_run::CompleteExperimentRun;
use omni::ops::create_experiment::CreateExperiment;
use omni::ops::delete_experiment::DeleteExperiment;
use omni::ops::delete_experiment_run::DeleteExperimentRun;
use omni::ops::get_experiment_run::GetExperimentRun;
use omni::ops::list_experiment_runs::{ListExperimentRuns, ListExperimentRunsError};
use omni::ops::put_experiment_run_results::PutExperimentRunResults;
use omni::ops::stop_experiment_run::StopExperimentRun;
use omni::ops::types::{
    CaseCriterion, CaseEvaluatorResult, CaseTurn, CompleteExperimentRunInput, CreateExperimentInput,
    CustomTarget, DatasetExperimentConfig, DeleteExperimentInput, DeleteExperimentRunInput,
    EvaluatorCriterion, ExperimentCaseResult, ExperimentConfig, ExperimentEvaluator,
    ExperimentProducer, ExperimentRunDataset, ExperimentRunDetails, ExperimentRule,
    ExperimentTarget, GetExperimentRunInput, ListExperimentRunsInput, ListExperimentRunsOutput,
    PutExperimentRunResultsInput, ReportedRunInfo, RuleThreshold, StopExperimentRunInput,
    TargetConfig, TargetDefinition, TargetUnitValue,
};

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// The `X-Amz-Target` prefix the CloudWatch Logs model names an operation under.
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// The evaluator every run below is scored with.
const EVALUATOR: &str = "helpfulness";

/// A well-formed `experimentId` the account holds nothing under: `exp-` and 26 characters of
/// `[0-9A-Z]`, so it passes the boundary and reaches the handler's lookup.
const UNHELD_EXPERIMENT_ID: &str = "exp-00000000000000000000000000";

/// How many pages a walk of one listing may take before the walk is judged not to terminate:
/// far above the page count any table below needs, so a listing that never hands back a last
/// page fails instead of looping.
const PAGE_WALK_LIMIT: usize = 64;

/// The emulator this suite drives: this service and the owner of the log group its run records
/// land in, mounted on ONE engine exactly as `core/router/src/lib.rs` mounts them, plus the
/// request metadata a handler reads.
struct Omni {
    engine: Arc<engine::InMemoryEngine>,
    service: omni::EmulatedService<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    parts: http::request::Parts,
}

impl Omni {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(omni::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        let (parts, ()) = http::Request::builder()
            .method("POST")
            .uri("/service/CloudWatchOmniFrontend/operation/Unused")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEMULATOR/20260101/{REGION}/cloudwatch/aws4_request, \
                     SignedHeaders=host, Signature=emulator"
                ),
            )
            .body(())
            .expect("a well-formed request")
            .into_parts();
        Self {
            service: omni::EmulatedService::new(Arc::clone(&engine)),
            engine,
            router,
            parts,
        }
    }

    fn ctx(&self) -> OperationContext<'_> {
        OperationContext::new(
            &self.parts,
            self.service.definition().identity(),
            EmbeddedEmulator::from_router(self.router.clone()),
        )
    }

    /// Create an experiment writing its run results to `log_group`, and answer its id.
    async fn experiment(&self, log_group: &str) -> String {
        let created = CreateExperiment::new(Arc::clone(&self.engine))
            .handle(
                CreateExperimentInput {
                    client_token: None,
                    name: Some("answers".to_string()),
                    description: None,
                    target: ExperimentTarget {
                        name: Some("Answer service".to_string()),
                        service_name: "answer-service".to_string(),
                        environment: "staging".to_string(),
                        definition: TargetDefinition::Custom(TargetUnitValue {}),
                    },
                    experiment_type: "DATASET".to_string(),
                    experiment_config: ExperimentConfig::Dataset(DatasetExperimentConfig {
                        execution_role_arn: "arn:aws:iam::000000000000:role/OmniRunner".to_string(),
                        results_log_group: log_group.to_string(),
                        trace_log_groups: None,
                        collect_trace_stats: None,
                    }),
                    tags: None,
                },
                &self.ctx(),
            )
            .await
            .expect("the create is accepted");
        created.experiment.experiment_id
    }

    /// Report one case into `run_id`, creating the run with a rule when `rule` is set.
    async fn report(&self, experiment_id: &str, run_id: &str, rule: bool, score: f64) {
        PutExperimentRunResults::new(Arc::clone(&self.engine))
            .handle(
                PutExperimentRunResultsInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                    client_token: None,
                    run: Some(run_info(rule)),
                    results: vec![case(run_id, score)],
                },
                &self.ctx(),
            )
            .await
            .expect("a well-formed report is accepted");
    }

    async fn complete(&self, experiment_id: &str, run_id: &str) {
        CompleteExperimentRun::new(Arc::clone(&self.engine))
            .handle(
                CompleteExperimentRunInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                },
                &self.ctx(),
            )
            .await
            .expect("an open run completes");
    }

    async fn stop(&self, experiment_id: &str, run_id: &str) {
        StopExperimentRun::new(Arc::clone(&self.engine))
            .handle(
                StopExperimentRunInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                    detail: Some("the fleet was rolled back".to_string()),
                },
                &self.ctx(),
            )
            .await
            .expect("an open run stops");
    }

    async fn delete_run(&self, experiment_id: &str, run_id: &str) {
        DeleteExperimentRun::new(Arc::clone(&self.engine))
            .handle(
                DeleteExperimentRunInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                },
                &self.ctx(),
            )
            .await
            .expect("an ended run is deleted");
    }

    async fn delete_experiment(&self, experiment_id: &str) {
        DeleteExperiment::new(Arc::clone(&self.engine))
            .handle(
                DeleteExperimentInput {
                    experiment_id: experiment_id.to_string(),
                },
                &self.ctx(),
            )
            .await
            .expect("the experiment is deleted");
    }

    async fn read(&self, experiment_id: &str, run_id: &str) -> ExperimentRunDetails {
        GetExperimentRun::new(Arc::clone(&self.engine))
            .handle(
                GetExperimentRunInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                },
                &self.ctx(),
            )
            .await
            .expect("the run reads back")
            .run
    }

    /// One `ListExperimentRuns` call.
    async fn list(
        &self,
        experiment_id: &str,
        max_results: i32,
        next_token: Option<String>,
    ) -> Result<ListExperimentRunsOutput, ListExperimentRunsError> {
        ListExperimentRuns::new(Arc::clone(&self.engine))
            .handle(
                ListExperimentRunsInput {
                    experiment_id: experiment_id.to_string(),
                    max_results,
                    next_token,
                },
                &self.ctx(),
            )
            .await
    }

    /// Walk every page of one listing, answering the run ids in the order they were reported
    /// and how long each page was.
    async fn walk(&self, case: &str, experiment_id: &str, max_results: i32) -> PagedRuns {
        let mut listed = Vec::new();
        let mut page_lengths = Vec::new();
        let mut token = None;
        for page in 0..PAGE_WALK_LIMIT {
            let output = self
                .list(experiment_id, max_results, token.clone())
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: page {page} was refused with {error:?}")
                });
            page_lengths.push(output.items.len());
            listed.extend(output.items.iter().map(|run| run.run_id.clone()));
            token = output.next_token;
            if token.is_none() {
                return PagedRuns {
                    listed,
                    page_lengths,
                };
            }
        }
        panic!("case {case:?}: the listing never handed back a last page within {PAGE_WALK_LIMIT}");
    }

    /// Call one CloudWatch Logs operation, answered with its status and parsed body.
    async fn logs(&self, operation: &str, request: &Value) -> (u16, Value) {
        let http_request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("logs.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{LOGS_TARGET_PREFIX}.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEMULATOR/20260101/{REGION}/logs/aws4_request, \
                     SignedHeaders=host, Signature=emulator"
                ),
            )
            .body(bytes::Bytes::from(request.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(http_request).await;
        let status = response.status().as_u16();
        let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, payload)
    }

    /// An experiment whose results log group the account holds, so a run of it can be
    /// completed.
    async fn experiment_with_group(&self, leaf: &str) -> String {
        let group = format!("{}{leaf}", omni::state::RESULTS_LOG_GROUP_PREFIX);
        let (status, payload) = self
            .logs("CreateLogGroup", &json!({ "logGroupName": group }))
            .await;
        assert_eq!(
            status, 200,
            "expected the results log group to be created, got {status} with {payload}"
        );
        self.experiment(&group).await
    }
}

/// What a walk of one listing reported: the run ids, in order, and each page's length.
struct PagedRuns {
    listed: Vec<String>,
    page_lengths: Vec<usize>,
}

/// A trace id of the form `ExperimentTraceId` admits — 32 hexadecimal digits.
fn trace_id(case_id: &str) -> String {
    let digits: String = case_id.bytes().map(|byte| format!("{byte:02x}")).collect();
    format!("{digits:0<32}").chars().take(32).collect()
}

/// One case the producer reports as completed with `score`.
fn case(case_id: &str, score: f64) -> ExperimentCaseResult {
    ExperimentCaseResult {
        case_id: case_id.to_string(),
        session_id: Some(format!("session-{case_id}")),
        execution_status: "COMPLETED".to_string(),
        status_reason: None,
        turns: Some(vec![CaseTurn {
            trace_id: Some(trace_id(case_id)),
            input: Some(format!("ask {case_id}")),
            output: Some(format!("answer {case_id}")),
            truncated: None,
        }]),
        evaluators: Some(vec![CaseEvaluatorResult {
            evaluator_id: EVALUATOR.to_string(),
            score: Some(score),
            label: None,
            explanation: None,
            explanation_truncated: None,
            error: None,
        }]),
    }
}

/// The definition of a reported run testing one case, with a rule requiring the evaluator to
/// score at least 0.5 when `rule` is set.
fn run_info(rule: bool) -> ReportedRunInfo {
    ReportedRunInfo {
        producer: ExperimentProducer {
            kind: "SDK".to_string(),
            name: "omni-harness".to_string(),
            version: Some("1.2.3".to_string()),
            external_id: None,
        },
        rule: rule.then(|| ExperimentRule {
            source: "INLINE".to_string(),
            name: Some("answers must help".to_string()),
            case_criteria: Some(vec![CaseCriterion::Evaluator(EvaluatorCriterion {
                evaluator_id: EVALUATOR.to_string(),
                threshold: RuleThreshold::minScore(0.5),
            })]),
            gates: Vec::new(),
            content_hash: None,
        }),
        control: None,
        evaluators: Some(vec![ExperimentEvaluator {
            evaluator_id: EVALUATOR.to_string(),
            rating_scale: Some("NUMERIC".to_string()),
            score_direction: Some("HIGHER_IS_BETTER".to_string()),
        }]),
        target: Some(TargetConfig::Custom(CustomTarget {
            version: Some("answers-v7".to_string()),
            endpoint: None,
        })),
        dataset: ExperimentRunDataset {
            source: "FILE".to_string(),
            id: None,
            name: Some("answer-cases".to_string()),
            version: Some("3".to_string()),
            case_count: Some(1),
            content_hash: None,
        },
        metadata: None,
        description: Some("the nightly answer check".to_string()),
        started_at: None,
    }
}

/// Require a modelled failure with the status and error code the model declares for it, and
/// answer its message.
fn expect_modelled_error<O: std::fmt::Debug, E: OperationError + std::fmt::Debug>(
    case: &str,
    result: Result<O, E>,
    expected_status: u16,
    expected_code: &str,
) -> E {
    match result {
        Ok(output) => {
            panic!("case {case:?}: expected {expected_code} ({expected_status}), got Ok({output:?})")
        }
        Err(error) => {
            assert_eq!(
                error.shape_name(),
                expected_code,
                "case {case:?}: expected error code {expected_code}, got {error:?}"
            );
            assert_eq!(
                error.http_status(),
                expected_status,
                "case {case:?}: expected HTTP {expected_status} for {expected_code}, got {}",
                error.http_status()
            );
            error
        }
    }
}

/// The runs of an experiment are listed NEWEST FIRST and paged at `maxResults`, with a
/// `nextToken` that resumes the rest of that same sequence and no token on the last page.
///
/// The rows differ along the page size the request names: one run at a time, a size that does
/// not divide the run count, one that does, exactly the run count, more than it, the largest
/// the member admits, and the default the member declares.
#[tokio::test]
async fn the_runs_of_an_experiment_are_listed_newest_first_and_paged_at_max_results() {
    let omni = Omni::new();
    let experiment_id = omni.experiment_with_group("listing-order").await;

    // Five runs, reported one after another, so the order they were created in is known.
    let reported = ["build-1", "build-2", "build-3", "build-4", "build-5"];
    for run_id in reported {
        omni.report(&experiment_id, run_id, true, 0.9).await;
    }
    // "newest first": the most recently created run leads the sequence.
    let newest_first: Vec<String> = reported.iter().rev().map(|id| (*id).to_string()).collect();

    for (case, max_results, expected_pages) in [
        ("one run a page", 1, vec![1, 1, 1, 1, 1]),
        ("a page size that does not divide the run count", 2, vec![2, 2, 1]),
        ("a page size that divides it evenly", 5, vec![5]),
        ("a page size of three", 3, vec![3, 2]),
        ("a page size above the run count", 7, vec![5]),
        ("the largest page the member admits", 100, vec![5]),
        ("the default the member declares", 50, vec![5]),
    ] {
        let walked = omni.walk(case, &experiment_id, max_results).await;
        assert_eq!(
            walked.page_lengths, expected_pages,
            "case {case:?}: expected pages of {expected_pages:?}, got {:?}",
            walked.page_lengths
        );
        assert_eq!(
            walked.listed, newest_first,
            "case {case:?}: expected {newest_first:?}, got {:?}",
            walked.listed
        );
    }

    // The last page carries no token, and every earlier one does.
    let first = omni
        .list(&experiment_id, 2, None)
        .await
        .expect("the first page is answered");
    assert!(
        first.next_token.is_some(),
        "expected a token while runs remain beyond the page, got {:?}",
        first.next_token
    );
    let last = omni
        .list(&experiment_id, 100, None)
        .await
        .expect("a single page is answered");
    assert!(
        last.next_token.is_none(),
        "expected no token on the last page, got {:?}",
        last.next_token
    );
}

/// A listed summary is the run the experiment HOLDS: every member the listing reports is the
/// one a read of that run reports, whatever lifecycle the run is in.
///
/// The rows differ along where the run stands: still open, completed with a verdict, and ended
/// without finishing because it was stopped.
#[tokio::test]
async fn a_listed_run_reports_what_a_read_of_that_run_reports() {
    let omni = Omni::new();
    let experiment_id = omni.experiment_with_group("listing-projection").await;

    omni.report(&experiment_id, "run-open", true, 0.9).await;
    omni.report(&experiment_id, "run-done", true, 0.9).await;
    omni.complete(&experiment_id, "run-done").await;
    omni.report(&experiment_id, "run-stopped", false, 0.2).await;
    omni.stop(&experiment_id, "run-stopped").await;

    let listed = omni
        .list(&experiment_id, 100, None)
        .await
        .expect("the listing is answered")
        .items;
    assert_eq!(
        listed.len(),
        3,
        "expected every run the experiment holds, got {:?}",
        listed.iter().map(|run| &run.run_id).collect::<Vec<_>>()
    );

    for (case, status) in [
        ("a run still open", "RUNNING"),
        ("a run that completed", "COMPLETED"),
        ("a run that was stopped", "DID_NOT_FINISH"),
    ] {
        let run_id = match status {
            "RUNNING" => "run-open",
            "COMPLETED" => "run-done",
            _ => "run-stopped",
        };
        let summary = listed
            .iter()
            .find(|run| run.run_id == run_id)
            .unwrap_or_else(|| panic!("case {case:?}: expected {run_id} to be listed"));
        assert_eq!(
            summary.status, status,
            "case {case:?}: expected status {status}, got {:?}",
            summary.status
        );
        let read = omni.read(&experiment_id, run_id).await;
        // Each member of the summary beside the member of the full read that reports the same
        // thing, rendered so a mismatch names the member that differs.
        let from_listing = vec![
            format!("runId={:?}", summary.run_id),
            format!("source={:?}", summary.source),
            format!("status={:?}", summary.status),
            format!("statusReason={:?}", summary.status_reason),
            format!("role={:?}", summary.role),
            format!("verdict={:?}", summary.verdict),
            format!("verdictReasonCode={:?}", summary.verdict_reason_code),
            format!("verdictReason={:?}", summary.verdict_reason),
            format!("passRate={:?}", summary.pass_rate),
            format!("casesTotal={:?}", summary.cases_total),
            format!("passed={:?}", summary.passed),
            format!("description={:?}", summary.description),
            format!("datasetName={:?}", summary.dataset_name),
            format!("createdAt={:?}", summary.created_at),
            format!("completedAt={:?}", summary.completed_at),
        ];
        let from_read = vec![
            format!("runId={:?}", read.run_id),
            format!("source={:?}", read.source),
            format!("status={:?}", read.status),
            format!("statusReason={:?}", read.status_reason),
            format!("role={:?}", read.role),
            format!("verdict={:?}", read.verdict),
            format!("verdictReasonCode={:?}", read.verdict_reason_code),
            format!("verdictReason={:?}", read.verdict_reason),
            format!(
                "passRate={:?}",
                read.summary.as_ref().and_then(|counts| counts.pass_rate)
            ),
            format!(
                "casesTotal={:?}",
                read.summary.as_ref().and_then(|counts| counts.cases_total)
            ),
            format!(
                "passed={:?}",
                read.summary.as_ref().and_then(|counts| counts.passed)
            ),
            format!("description={:?}", read.description),
            format!(
                "datasetName={:?}",
                read.dataset.as_ref().and_then(|dataset| dataset.name.clone())
            ),
            format!("createdAt={:?}", read.created_at),
            format!("completedAt={:?}", read.completed_at),
        ];
        assert_eq!(
            from_listing, from_read,
            "case {case:?}: expected the listing to report what a read reports, got \
             {from_listing:?} against {from_read:?}"
        );
    }
}

/// A listing reports exactly the runs the experiment still holds: an experiment no run has been
/// reported for answers an empty page, a deleted run is gone from the page while the rest stay,
/// and deleting the experiment leaves no collection to list.
#[tokio::test]
async fn a_listing_reports_exactly_the_runs_the_experiment_still_holds() {
    let omni = Omni::new();
    let experiment_id = omni.experiment_with_group("listing-membership").await;

    let empty = omni
        .list(&experiment_id, 50, None)
        .await
        .expect("an experiment with no runs is listed");
    assert!(
        empty.items.is_empty() && empty.next_token.is_none(),
        "expected an empty page for an experiment no run has been reported for, got {empty:?}"
    );

    for run_id in ["build-1", "build-2", "build-3"] {
        omni.report(&experiment_id, run_id, true, 0.9).await;
    }
    omni.stop(&experiment_id, "build-2").await;
    omni.delete_run(&experiment_id, "build-2").await;

    let after_delete: Vec<String> = omni
        .list(&experiment_id, 50, None)
        .await
        .expect("the listing is answered")
        .items
        .iter()
        .map(|run| run.run_id.clone())
        .collect();
    assert_eq!(
        after_delete,
        vec!["build-3".to_string(), "build-1".to_string()],
        "expected the deleted run to be gone and the rest to stay, got {after_delete:?}"
    );

    // "Deletes an experiment and its runs": the experiment goes once its runs have ended, and
    // with it the collection this operation lists.
    for run_id in ["build-1", "build-3"] {
        omni.stop(&experiment_id, run_id).await;
    }
    omni.delete_experiment(&experiment_id).await;
    expect_modelled_error(
        "a listing of an experiment that was deleted",
        omni.list(&experiment_id, 50, None).await,
        404,
        "ResourceNotFoundException",
    );
}

/// An id the account holds no experiment under names no collection of runs, and a `nextToken`
/// this listing did not mint names no resume point.
///
/// The rows differ along what the token carries: text that is not a token at all, a token
/// minted for the runs of ANOTHER experiment, and a token minted for a different listing of
/// this service.
#[tokio::test]
async fn a_listing_refuses_an_unknown_experiment_and_a_token_it_did_not_mint() {
    let omni = Omni::new();
    let experiment_id = omni.experiment_with_group("listing-refusals").await;
    let other_id = omni.experiment_with_group("listing-refusals-other").await;
    for run_id in ["build-1", "build-2"] {
        omni.report(&experiment_id, run_id, true, 0.9).await;
        omni.report(&other_id, run_id, true, 0.9).await;
    }

    let unknown = expect_modelled_error(
        "an experiment id the account holds nothing under",
        omni.list(UNHELD_EXPERIMENT_ID, 50, None).await,
        404,
        "ResourceNotFoundException",
    );
    let reported = format!("{unknown:?}");
    assert!(
        reported.contains(UNHELD_EXPERIMENT_ID),
        "expected the refusal to name the experiment the request asked for, got {reported}"
    );

    let minted_for_other = omni
        .list(&other_id, 1, None)
        .await
        .expect("the other experiment's first page is answered")
        .next_token
        .expect("a token while runs remain beyond the page");
    for (case, token) in [
        ("text that is not a token at all", "not-a-token".to_string()),
        (
            "a token minted for the runs of another experiment",
            minted_for_other,
        ),
        (
            "a token minted for a different listing of this service",
            omni::state::encode_experiment_page_token(1),
        ),
    ] {
        let refused = expect_modelled_error(
            case,
            omni.list(&experiment_id, 50, Some(token)).await,
            400,
            "ValidationException",
        );
        let reported = format!("{refused:?}");
        assert!(
            reported.contains(omni::state::INVALID_NEXT_TOKEN_MESSAGE),
            "case {case:?}: expected the refusal to state {:?}, got {reported}",
            omni::state::INVALID_NEXT_TOKEN_MESSAGE
        );
    }

    // A token minted for THIS experiment's runs resumes its own listing, which is what makes
    // the refusals above about the token rather than about paging at all.
    let resumed = omni
        .list(
            &experiment_id,
            1,
            omni.list(&experiment_id, 1, None)
                .await
                .expect("the first page is answered")
                .next_token,
        )
        .await
        .expect("the page the token names is answered");
    assert_eq!(
        resumed
            .items
            .iter()
            .map(|run| run.run_id.as_str())
            .collect::<Vec<_>>(),
        vec!["build-1"],
        "expected the second page to carry the run the first one stopped before, got {:?}",
        resumed.items
    );
}

