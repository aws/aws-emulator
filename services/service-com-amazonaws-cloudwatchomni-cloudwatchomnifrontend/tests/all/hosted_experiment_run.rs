// SPDX-License-Identifier: CC0-1.0

//! Cover for `StartExperimentRun`, the call that starts a run the SERVICE runs.
//!
//! The rule under test: **a hosted run is a run of the experiment's own target that the service
//! performs itself, so a start is answered off the experiment the request names — refused
//! `ResourceNotFoundException` when the account holds no such experiment, refused
//! `ValidationException` when that experiment's target is not one the service can run on the
//! caller's behalf or when the run the request describes is not a run of it, and otherwise
//! recorded as a RUNNING hosted run of that experiment that every later read of the run
//! reports.** Every assertion below is made against what the operations themselves answer,
//! never against a copy kept beside them.
//!
//! The rows differ along what each rule generalises over: which kind of target the experiment
//! declares, which kind the request names, whether the experiment is there at all, what the
//! dataset version is, and what the run is compared against.

use std::sync::Arc;

use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, OperationError, Service,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::create_experiment::CreateExperiment;
use omni::ops::delete_experiment::DeleteExperiment;
use omni::ops::get_experiment_run::GetExperimentRun;
use omni::ops::start_experiment_run::{StartExperimentRun, StartExperimentRunError};
use omni::ops::types::{
    AgentCoreRuntimeDefinition, AgentCoreRuntimeTarget, ControlBound, ControlSource,
    CreateExperimentInput, CustomTarget, DatasetExperimentConfig, DeleteExperimentInput,
    ExperimentConfig, ExperimentEvaluator, ExperimentRunDataset, ExperimentRunDetails,
    ExperimentRule, ExperimentTarget, GateBound, GetExperimentRunInput, HttpsEndpointDefinition,
    HttpsEndpointTarget, RunGate, RunMetric, StartExperimentRunInput, TargetConfig,
    TargetDefinition, TargetUnitValue,
};

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// The evaluator every run below is scored with.
const EVALUATOR: &str = "helpfulness";

/// The emulator with the service this suite exercises, plus the request metadata a handler
/// reads.
struct Hosted {
    engine: Arc<engine::InMemoryEngine>,
    service: omni::EmulatedService<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    parts: http::request::Parts,
}

impl Hosted {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(omni::EmulatedService::new(Arc::clone(&engine)));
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

    /// Create an experiment whose target is `definition`, and answer its id.
    async fn experiment(&self, definition: TargetDefinition) -> String {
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
                        definition,
                    },
                    experiment_type: "DATASET".to_string(),
                    experiment_config: ExperimentConfig::Dataset(DatasetExperimentConfig {
                        execution_role_arn: "arn:aws:iam::000000000000:role/OmniRunner".to_string(),
                        results_log_group: format!(
                            "{}hosted",
                            omni::state::RESULTS_LOG_GROUP_PREFIX
                        ),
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

    async fn start(
        &self,
        input: &StartExperimentRunInput,
    ) -> Result<ExperimentRunDetails, StartExperimentRunError> {
        StartExperimentRun::new(Arc::clone(&self.engine))
            .handle(input.clone(), &self.ctx())
            .await
            .map(|output| output.run)
    }

    /// The run as `GetExperimentRun` reports it, which is the read a started run has to survive.
    async fn get(&self, experiment_id: &str, run_id: &str) -> ExperimentRunDetails {
        GetExperimentRun::new(Arc::clone(&self.engine))
            .handle(
                GetExperimentRunInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                },
                &self.ctx(),
            )
            .await
            .unwrap_or_else(|error| panic!("expected the started run to be readable: {error:?}"))
            .run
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
            .expect("the delete is accepted");
    }
}

/// Require a modelled failure with the status and error code the model declares for it, and
/// answer the message it carries.
fn expect_refusal(
    case: &str,
    result: Result<ExperimentRunDetails, StartExperimentRunError>,
    expected_status: u16,
    expected_code: &str,
) -> String {
    match result {
        Ok(run) => panic!(
            "case {case:?}: expected {expected_code} ({expected_status}), got Ok({run:?})"
        ),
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
            message(case, &error)
        }
    }
}

/// The message one of `StartExperimentRun`'s modelled refusals states.
fn message(case: &str, error: &StartExperimentRunError) -> String {
    use omni::ops::start_experiment_run::StartExperimentRunErrorModeled as Modeled;
    use omni::scaffolded::Scaffolded;
    match error {
        Scaffolded::Modeled(Modeled::ValidationException(refusal)) => refusal.message.clone(),
        Scaffolded::Modeled(Modeled::ResourceNotFoundException(refusal)) => {
            refusal.message.clone()
        }
        other => panic!("case {case:?}: expected a refusal with a message, got {other:?}"),
    }
}

/// An AgentCore runtime target definition, the one kind of target the service runs itself.
fn agent_core_definition() -> TargetDefinition {
    TargetDefinition::agentCoreRuntime(AgentCoreRuntimeDefinition {
        runtime_arn: format!("arn:aws:bedrock-agentcore:{REGION}:000000000000:runtime/answers"),
    })
}

/// The version of an AgentCore runtime target a run tests.
fn agent_core_target(version: &str) -> TargetConfig {
    TargetConfig::agentCoreRuntime(AgentCoreRuntimeTarget {
        endpoint_arn: format!(
            "arn:aws:bedrock-agentcore:{REGION}:000000000000:runtime/answers/endpoint/prod"
        ),
        request_template: None,
        version: Some(version.to_string()),
    })
}

/// A start of a hosted run of `experiment_id` against `target`, with the dataset and evaluators
/// such a run needs.
fn start_input(experiment_id: &str, target: TargetConfig) -> StartExperimentRunInput {
    StartExperimentRunInput {
        experiment_id: experiment_id.to_string(),
        client_token: None,
        rule: None,
        evaluators: vec![ExperimentEvaluator {
            evaluator_id: EVALUATOR.to_string(),
            rating_scale: Some("NUMERIC".to_string()),
            score_direction: Some("HIGHER_IS_BETTER".to_string()),
        }],
        target,
        dataset: ExperimentRunDataset {
            source: "AGENTCORE".to_string(),
            id: Some("answers-dataset".to_string()),
            name: None,
            version: Some("4".to_string()),
            case_count: None,
            content_hash: None,
        },
        control: None,
        metadata: None,
        description: None,
    }
}

/// A hosted run can only be started against an experiment whose target the service reaches
/// itself, and a refusal names the kind of target the EXPERIMENT declares — whichever kind the
/// request itself named.
///
/// The rows span every member `TargetConfig` and `TargetDefinition` declare
/// (`smithy_query(query="shape", shape="TargetDefinition")`).
#[tokio::test]
async fn a_hosted_run_needs_an_experiment_whose_target_the_service_runs() {
    for (case, definition, run_target) in [
        (
            "custom",
            TargetDefinition::Custom(TargetUnitValue {}),
            TargetConfig::Custom(CustomTarget {
                version: Some("7".to_string()),
                endpoint: None,
            }),
        ),
        (
            "httpsEndpoint",
            TargetDefinition::httpsEndpoint(HttpsEndpointDefinition {
                base_url: "https://answers.example.com".to_string(),
            }),
            TargetConfig::httpsEndpoint(HttpsEndpointTarget {
                url: Some("https://answers.example.com".to_string()),
                version: Some("7".to_string()),
            }),
        ),
    ] {
        let omni = Hosted::new();
        let experiment_id = omni.experiment(definition).await;
        // The kind the refusal states is the EXPERIMENT's, so a request naming the matching
        // kind and one naming the kind a hosted run would need are refused alike.
        for (named, target) in [
            ("the experiment's own kind", run_target.clone()),
            ("an agentCoreRuntime version", agent_core_target("7")),
        ] {
            let row = format!("{case} target, request naming {named}");
            let refusal = expect_refusal(
                &row,
                omni.start(&start_input(&experiment_id, target)).await,
                400,
                "ValidationException",
            );
            let expected = format!(
                "HOSTED_TARGET_UNSUPPORTED: hosted runs need an experiment whose target is \
                 agentCoreRuntime, not {case}"
            );
            assert_eq!(
                refusal, expected,
                "case {row:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }
    // The one kind a hosted run can be started against is accepted.
    let omni = Hosted::new();
    let experiment_id = omni.experiment(agent_core_definition()).await;
    let started = omni
        .start(&start_input(&experiment_id, agent_core_target("7")))
        .await
        .expect("a hosted run of an agentCoreRuntime experiment is started");
    assert_eq!(
        started.status, "RUNNING",
        "case \"agentCoreRuntime target\": expected a RUNNING run, got {:?}",
        started.status
    );
}

/// A start for an experiment the account does not hold is refused as the miss it is, naming the
/// `experimentId` the request addressed — whether that experiment never existed or was deleted.
#[tokio::test]
async fn a_start_for_an_experiment_that_is_not_there_is_not_found() {
    let omni = Hosted::new();
    let deleted = omni.experiment(agent_core_definition()).await;
    omni.delete_experiment(&deleted).await;
    for (case, experiment_id) in [
        ("a deleted experiment", deleted.clone()),
        // A well-formed id of the form `ExperimentId` admits that nothing was ever minted
        // under (`^exp-[0-9A-Z]{26}$`).
        (
            "an id nothing was minted under",
            "exp-0123456789ABCDEFGHJKMNPQRS".to_string(),
        ),
    ] {
        let refusal = expect_refusal(
            case,
            omni.start(&start_input(&experiment_id, agent_core_target("7")))
                .await,
            404,
            "ResourceNotFoundException",
        );
        let expected = format!("Experiment not found: {experiment_id}");
        assert_eq!(
            refusal, expected,
            "case {case:?}: expected {expected:?}, got {refusal:?}"
        );
    }
}

/// The run a start records is state this service HOLDS: the service minted its id, it is a
/// RUNNING hosted TARGET run of the experiment, and the read of it answers the same run.
#[tokio::test]
async fn a_started_hosted_run_is_the_run_every_read_of_it_reports() {
    let omni = Hosted::new();
    let experiment_id = omni.experiment(agent_core_definition()).await;
    let mut minted: Vec<String> = Vec::new();
    for case in ["the first start", "a second start"] {
        let started = omni
            .start(&start_input(&experiment_id, agent_core_target("7")))
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: expected a started run: {error:?}"));
        let suffix = started
            .run_id
            .strip_prefix(omni::state::HOSTED_RUN_ID_PREFIX)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a service-generated run id, got {:?}",
                    started.run_id
                )
            });
        assert_eq!(
            suffix.chars().count(),
            omni::state::HOSTED_RUN_ID_SUFFIX_LENGTH,
            "case {case:?}: expected a 26-character suffix, got {:?}",
            started.run_id
        );
        assert!(
            !minted.contains(&started.run_id),
            "case {case:?}: expected a run id of its own, got {:?} again",
            started.run_id
        );
        minted.push(started.run_id.clone());

        for (member, expected, actual) in [
            ("source", "HOSTED".to_string(), started.source.clone()),
            ("status", "RUNNING".to_string(), started.status.clone()),
            ("role", "TARGET".to_string(), started.role.clone()),
            (
                "experimentId",
                experiment_id.clone(),
                started.experiment_id.clone(),
            ),
        ] {
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {member} {expected:?}, got {actual:?}"
            );
        }
        // "The producer that reports the run. Reported runs only"
        // (`ExperimentRunDetails$producer`), and the batch evaluation's progress is the
        // evaluation's own rather than anything this call declares.
        assert!(
            started.producer.is_none(),
            "case {case:?}: expected no producer on a hosted run, got {:?}",
            started.producer
        );
        assert!(
            started.batch_evaluation.is_none(),
            "case {case:?}: expected no batch-evaluation progress for a run no evaluation has \
             been accepted for, got {:?}",
            started.batch_evaluation
        );
        let dataset = started
            .dataset
            .as_ref()
            .unwrap_or_else(|| panic!("case {case:?}: expected the dataset the run tests"));
        assert_eq!(
            dataset.version.as_deref(),
            Some("4"),
            "case {case:?}: expected the dataset version the request named, got {:?}",
            dataset.version
        );
        // "Omit caseCount and contentHash" — both are output only for a hosted run.
        assert!(
            dataset.case_count.is_none() && dataset.content_hash.is_none(),
            "case {case:?}: expected no case count or content hash on a run nothing has run, \
             got {dataset:?}"
        );

        let read = omni.get(&experiment_id, &started.run_id).await;
        for (member, expected, actual) in [
            ("runId", started.run_id.clone(), read.run_id.clone()),
            ("source", started.source.clone(), read.source.clone()),
            ("status", started.status.clone(), read.status.clone()),
            ("role", started.role.clone(), read.role.clone()),
            (
                "producerPrincipal",
                started.producer_principal.clone(),
                read.producer_principal.clone(),
            ),
        ] {
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the read to report {member} {expected:?}, got {actual:?}"
            );
        }
        assert_eq!(
            read.evaluators.as_ref().map(Vec::len),
            Some(1),
            "case {case:?}: expected the evaluators the start declared, got {:?}",
            read.evaluators
        );
    }
}

/// A run's target has to be a version of the experiment's own target, and a live control's has
/// to be one too: a target of another kind is refused, naming the member it was given under.
#[tokio::test]
async fn a_target_of_another_kind_than_the_experiments_is_refused() {
    let omni = Hosted::new();
    let experiment_id = omni.experiment(agent_core_definition()).await;
    let other_kinds = [
        (
            "custom",
            TargetConfig::Custom(CustomTarget {
                version: Some("7".to_string()),
                endpoint: None,
            }),
        ),
        (
            "httpsEndpoint",
            TargetConfig::httpsEndpoint(HttpsEndpointTarget {
                url: Some("https://answers.example.com".to_string()),
                version: Some("7".to_string()),
            }),
        ),
    ];
    for (kind, target) in other_kinds {
        // The run's own target.
        let case = format!("target of kind {kind}");
        let refusal = expect_refusal(
            &case,
            omni.start(&start_input(&experiment_id, target.clone()))
                .await,
            400,
            "ValidationException",
        );
        let expected =
            "TARGET_MISMATCH: target must be the same kind of target as the experiment's own \
             target";
        assert_eq!(
            refusal, expected,
            "case {case:?}: expected {expected:?}, got {refusal:?}"
        );

        // The live control's target, which the same requirement holds for.
        let case = format!("control.target of kind {kind}");
        let mut asked = start_input(&experiment_id, agent_core_target("7"));
        asked.control = Some(ControlSource::Target(target));
        let refusal = expect_refusal(&case, omni.start(&asked).await, 400, "ValidationException");
        let expected = "TARGET_MISMATCH: control.target must be the same kind of target as the \
                        experiment's own target";
        assert_eq!(
            refusal, expected,
            "case {case:?}: expected {expected:?}, got {refusal:?}"
        );
    }
}

/// The dataset a hosted run tests is a PUBLISHED version of it: a start without a version, and
/// one naming the draft, are refused; a published version is accepted.
#[tokio::test]
async fn a_hosted_run_tests_a_published_dataset_version() {
    let omni = Hosted::new();
    let experiment_id = omni.experiment(agent_core_definition()).await;
    for (case, version, expected) in [
        (
            "no version",
            None,
            Some("FIELD_REQUIRED: dataset.version is required for a hosted run"),
        ),
        (
            "the draft version",
            Some("DRAFT"),
            Some(
                "dataset.version cannot be DRAFT: a hosted run tests a published version of the \
                 dataset",
            ),
        ),
        ("a published version", Some("12"), None),
    ] {
        let mut asked = start_input(&experiment_id, agent_core_target("7"));
        asked.dataset.version = version.map(str::to_string);
        match expected {
            Some(expected) => {
                let refusal =
                    expect_refusal(case, omni.start(&asked).await, 400, "ValidationException");
                assert_eq!(
                    refusal, expected,
                    "case {case:?}: expected {expected:?}, got {refusal:?}"
                );
            }
            None => {
                let started = omni.start(&asked).await.unwrap_or_else(|error| {
                    panic!("case {case:?}: expected a started run: {error:?}")
                });
                assert_eq!(
                    started
                        .dataset
                        .as_ref()
                        .and_then(|dataset| dataset.version.clone()),
                    version.map(str::to_string),
                    "case {case:?}: expected the version the request named, got {:?}",
                    started.dataset
                );
            }
        }
    }
}

/// "A target control starts a second, live control run alongside this one": the second run is a
/// CONTROL run of the same experiment, each run names the other, and a control the request gives
/// as a run id resolves to that earlier run instead.
#[tokio::test]
async fn a_target_control_starts_a_live_control_run_beside_the_run() {
    let omni = Hosted::new();
    let experiment_id = omni.experiment(agent_core_definition()).await;
    let mut asked = start_input(&experiment_id, agent_core_target("8"));
    asked.control = Some(ControlSource::Target(agent_core_target("7")));
    let started = omni
        .start(&asked)
        .await
        .expect("a hosted run with a live control is started");

    let control_run_id = started
        .control_run_id
        .clone()
        .expect("a live control run is resolved as the run starts");
    let control = omni.get(&experiment_id, &control_run_id).await;
    for (member, expected, actual) in [
        ("role", "CONTROL".to_string(), control.role.clone()),
        ("source", "HOSTED".to_string(), control.source.clone()),
        ("status", "RUNNING".to_string(), control.status.clone()),
        (
            "targetRunId",
            started.run_id.clone(),
            control.target_run_id.clone().unwrap_or_default(),
        ),
    ] {
        assert_eq!(
            actual, expected,
            "case \"live control\": expected the control run's {member} {expected:?}, got \
             {actual:?}"
        );
    }
    assert_eq!(
        omni::state::target_version(&control.target).unwrap_or_default(),
        "7",
        "case \"live control\": expected the control to run the version the control named, got \
         {:?}",
        control.target
    );

    // A control named by run id is an EARLIER run of the experiment, resolved to that run.
    let mut by_run_id = start_input(&experiment_id, agent_core_target("9"));
    by_run_id.control = Some(ControlSource::runId(started.run_id.clone()));
    let compared = omni
        .start(&by_run_id)
        .await
        .expect("a hosted run compared with an earlier run is started");
    assert_eq!(
        compared.control_run_id.as_deref(),
        Some(started.run_id.as_str()),
        "case \"control by run id\": expected the earlier run as the control, got {:?}",
        compared.control_run_id
    );

    // An id the experiment holds no run under names none to compare with.
    let mut missing = start_input(&experiment_id, agent_core_target("9"));
    missing.control = Some(ControlSource::runId("run-not-here".to_string()));
    let refusal = expect_refusal(
        "control by an unknown run id",
        omni.start(&missing).await,
        400,
        "ValidationException",
    );
    let expected = "CONTROL_RUN_NOT_FOUND: control.runId names run-not-here, which is not a run \
                    of this experiment";
    assert_eq!(
        refusal, expected,
        "case \"control by an unknown run id\": expected {expected:?}, got {refusal:?}"
    );
}

/// A rule whose gates can only be checked against a control needs one, and a start without one
/// is refused.
#[tokio::test]
async fn a_rule_that_needs_a_control_is_refused_without_one() {
    let omni = Hosted::new();
    let experiment_id = omni.experiment(agent_core_definition()).await;
    let rule = ExperimentRule {
        source: "INLINE".to_string(),
        name: Some("no regressions".to_string()),
        case_criteria: None,
        gates: vec![RunGate {
            metric: RunMetric::passRate(TargetUnitValue {}),
            bound: Some(GateBound::vsControl(ControlBound {
                min_delta: 0.0,
                mode: "ABSOLUTE".to_string(),
            })),
        }],
        content_hash: None,
    };
    for (case, control) in [
        ("no control", None),
        (
            "a live control",
            Some(ControlSource::Target(agent_core_target("7"))),
        ),
    ] {
        let mut asked = start_input(&experiment_id, agent_core_target("8"));
        asked.rule = Some(rule.clone());
        asked.control = control;
        match &asked.control {
            None => {
                let refusal =
                    expect_refusal(case, omni.start(&asked).await, 400, "ValidationException");
                let expected = "RULE_CONTROL_REQUIRED: control is required by a rule whose gates \
                                use vsControl bounds or paired metrics";
                assert_eq!(
                    refusal, expected,
                    "case {case:?}: expected {expected:?}, got {refusal:?}"
                );
            }
            Some(_) => {
                let started = omni.start(&asked).await.unwrap_or_else(|error| {
                    panic!("case {case:?}: expected a started run: {error:?}")
                });
                assert!(
                    started.rule.is_some() && started.control_run_id.is_some(),
                    "case {case:?}: expected the rule and the control it needs on the run, got \
                     {started:?}"
                );
            }
        }
    }
}

/// "Repeated requests with the same token return the original run instead of starting another",
/// and a request under another token starts a run of its own.
#[tokio::test]
async fn a_repeated_client_token_answers_the_run_it_started() {
    let omni = Hosted::new();
    let experiment_id = omni.experiment(agent_core_definition()).await;
    let mut asked = start_input(&experiment_id, agent_core_target("7"));
    asked.client_token = Some("one-start".to_string());
    let first = omni.start(&asked).await.expect("the first start is accepted");
    for case in ["the first retry", "a second retry"] {
        let replayed = omni
            .start(&asked)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: expected the original run: {error:?}"));
        assert_eq!(
            replayed.run_id, first.run_id,
            "case {case:?}: expected the run the token already started, got {:?}",
            replayed.run_id
        );
    }
    asked.client_token = Some("another-start".to_string());
    let second = omni
        .start(&asked)
        .await
        .expect("a start under another token is accepted");
    assert_ne!(
        second.run_id, first.run_id,
        "case \"another token\": expected a run of its own, got {:?}",
        second.run_id
    );
}
