// SPDX-License-Identifier: CC0-1.0

//! The JOURNAL an assessment run writes as it goes, end to end over this service's own `rpcv2Cbor`
//! wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what a RUN persisted: the journal is read back through
//! `ListAssessmentJournalRecords` and what it says about the outcome is checked against what
//! `GetAssessment` reports for the same run.
//!
//! The rules these cases pin:
//!
//! * a run writes one journal record per step it takes — a phase beginning, a tool call and what it
//!   answered, the prose concluding a phase — in the order it takes them, every record of one
//!   control's run carrying that invocation's identifier and a payload addressed by name, and a
//!   step the run never takes leaves no record;
//! * the journal of a run still in progress holds the phase its start opened, and a read of it
//!   neither adds to it nor changes it;
//! * a page of the journal is bounded by `maxResults` and resumed by the token the previous page
//!   answered, which names the first record that page did not return;
//! * an environment, a framework version, a project, a control or an assessment nothing created is
//!   reported as not found.

use serde_json::Value;
use service_com_amazonaws_assurance_assurance::ops::types::{
    AssessmentJournalRecord, ControlReference, CreateControlGroupInput, CreateControlInput,
    CreateFrameworkInput, CreateProjectInput, EnableFrameworkInput, GetAssessmentInput,
    GetAssessmentOutput, ListAssessmentJournalRecordsInput, ListAssessmentJournalRecordsOutput,
    PublishFrameworkInput, PutControlStatusOverrideInput, PutEvidenceInput, Requirement,
    StartAssessmentInput, StartAssessmentOutput, CREATE_CONTROL_GROUP_INPUT_SCHEMA,
    CREATE_CONTROL_INPUT_SCHEMA, CREATE_FRAMEWORK_INPUT_SCHEMA, CREATE_PROJECT_INPUT_SCHEMA,
    ENABLE_FRAMEWORK_INPUT_SCHEMA, GET_ASSESSMENT_INPUT_SCHEMA,
    LIST_ASSESSMENT_JOURNAL_RECORDS_INPUT_SCHEMA, PUBLISH_FRAMEWORK_INPUT_SCHEMA,
    PUT_CONTROL_STATUS_OVERRIDE_INPUT_SCHEMA, PUT_EVIDENCE_INPUT_SCHEMA,
    START_ASSESSMENT_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The project every case assesses.
const PROJECT: &str = "journal-prod";

/// The framework every case assesses against.
const FRAMEWORK: &str = "journal-controls";

/// That framework's version.
const VERSION: &str = "2026.1";

/// The control group the controls hang off.
const GROUP_ID: &str = "JRN-1";

/// The control every case assesses.
const CONTROL_ID: &str = "JRN-1.1";

/// The error class a request naming a record this service does not hold is answered with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The record kinds the model declares, of which a journal may carry any
/// (`smithy_query(query="shape",shape="JournalRecordType")`).
const RECORD_TYPES: [&str; 7] = [
    "phase_start",
    "narrative",
    "thinking",
    "tool_start",
    "tool_result",
    "executed_scan_plan",
    "error",
];

/// The phases the model declares (`smithy_query(query="shape",shape="AssessmentPhase")`).
const PHASES: [&str; 6] = [
    "gathering_context",
    "evaluating",
    "auditor",
    "finalising",
    "needs_input",
    "failed",
];

/// The phases a run of this emulator takes, in the order it takes them: it resolves the control, it
/// evaluates what applies, it audits what that evaluation found, and it writes the outcome. The
/// phases it takes none of the steps of (`needs_input`, `failed`) are absent from a journal rather
/// than empty in it.
const RUN_PHASES: [&str; 4] = ["gathering_context", "evaluating", "auditor", "finalising"];

/// Assert one call was served, so a later read is about what it stored.
fn assert_served(case: &str, what: &str, answer: &Answer) {
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected {what} to be served with HTTP 200, got {} with body {}",
        answer.status,
        answer.render()
    );
    assert_envelope(case, answer);
}

/// The identifier this service issues for requirement `number` of `control_id`.
fn requirement_id(control_id: &str, number: usize) -> String {
    format!("{control_id}-R{number}")
}

/// One environment with [`PROJECT`] under it and [`FRAMEWORK`] at [`VERSION`] published and enabled
/// for that project, holding [`CONTROL_ID`] with `requirements` requirements. Answers the
/// environment's ARN.
async fn governed_project(emulator: &Assurance, case: &str, requirements: usize) -> String {
    let environment_arn = emulator.environment(&format!("journal-{case}")).await;
    let created = emulator
        .call(
            "CreateProject",
            CREATE_PROJECT_INPUT_SCHEMA,
            &CreateProjectInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                resource_filters: None,
            },
        )
        .await;
    assert_served(case, "the project", &created);

    let framework = emulator
        .call(
            "CreateFramework",
            CREATE_FRAMEWORK_INPUT_SCHEMA,
            &CreateFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                title: None,
                description: None,
            },
        )
        .await;
    assert_served(case, "the framework", &framework);

    let group = emulator
        .call(
            "CreateControlGroup",
            CREATE_CONTROL_GROUP_INPUT_SCHEMA,
            &CreateControlGroupInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: GROUP_ID.to_string(),
                title: "Journalled".to_string(),
                description: None,
                display_order: None,
            },
        )
        .await;
    assert_served(case, "the control group", &group);

    let control = emulator
        .call(
            "CreateControl",
            CREATE_CONTROL_INPUT_SCHEMA,
            &CreateControlInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: CONTROL_ID.to_string(),
                parent_control_id: GROUP_ID.to_string(),
                title: format!("what {CONTROL_ID} governs"),
                description: None,
                // A control classified by no intent is evaluated from the documents the project
                // uploads (`CreateControlInput$workflowType`), which is the run this journal traces.
                requirements: (requirements > 0).then(|| {
                    (1..=requirements)
                        .map(|number| Requirement {
                            id: requirement_id(CONTROL_ID, number),
                            description: format!(
                                "what {} checks",
                                requirement_id(CONTROL_ID, number)
                            ),
                        })
                        .collect()
                }),
                display_order: None,
                control_intents: None,
                workflow_type: None,
            },
        )
        .await;
    assert_served(case, "the control", &control);

    let published = emulator
        .call(
            "PublishFramework",
            PUBLISH_FRAMEWORK_INPUT_SCHEMA,
            &PublishFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
            },
        )
        .await;
    assert_served(case, "the publish", &published);

    let enabled = emulator
        .call(
            "EnableFramework",
            ENABLE_FRAMEWORK_INPUT_SCHEMA,
            &EnableFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                project: PROJECT.to_string(),
                framework_version: Some(VERSION.to_string()),
                assessment_mode: None,
            },
        )
        .await;
    assert_served(case, "the enable", &enabled);

    environment_arn
}

/// Add one evidence document to [`PROJECT`], linked to [`CONTROL_ID`] of the framework version.
async fn link_evidence(emulator: &Assurance, case: &str, environment: &str) {
    let added = emulator
        .call(
            "PutEvidence",
            PUT_EVIDENCE_INPUT_SCHEMA,
            &PutEvidenceInput {
                environment_arn: environment.to_string(),
                project: PROJECT.to_string(),
                title: Some(format!("{CONTROL_ID} policy")),
                content: Some(b"the retention standard, as signed off".to_vec()),
                content_mime_type: Some("text/plain".to_string()),
                control_references: Some(vec![ControlReference {
                    framework: FRAMEWORK.to_string(),
                    framework_version: VERSION.to_string(),
                    control_id: CONTROL_ID.to_string(),
                }]),
                ..Default::default()
            },
        )
        .await;
    assert_served(case, "the evidence", &added);
}

/// Declare [`CONTROL_ID`], or one requirement of it, not applicable to [`PROJECT`].
async fn exclude(emulator: &Assurance, case: &str, environment: &str, requirement: Option<String>) {
    let declared = emulator
        .call(
            "PutControlStatusOverride",
            PUT_CONTROL_STATUS_OVERRIDE_INPUT_SCHEMA,
            &PutControlStatusOverrideInput {
                environment_arn: environment.to_string(),
                project: PROJECT.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: CONTROL_ID.to_string(),
                requirement_id: requirement,
                r#type: "NOT_APPLICABLE".to_string(),
                justification: Some("handled by the processor".to_string()),
            },
        )
        .await;
    assert_served(case, "the decision", &declared);
}

/// Start one run of [`CONTROL_ID`] and answer the identifier it was minted with.
async fn start_run(emulator: &Assurance, case: &str, environment: &str) -> String {
    let answered = emulator
        .call(
            "StartAssessment",
            START_ASSESSMENT_INPUT_SCHEMA,
            &StartAssessmentInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: Some(CONTROL_ID.to_string()),
                project: PROJECT.to_string(),
                context: None,
            },
        )
        .await;
    assert_served(case, "the start", &answered);
    answered
        .decode::<StartAssessmentOutput>(case)
        .assessment_id
        .unwrap_or_else(|| panic!("case {case:?}: expected the start to answer an assessment id"))
}

/// Cross the span a run takes, by moving this emulator's own clock rather than by waiting for it.
fn finish_runs(emulator: &Assurance) {
    ::service_common::clock::advance(
        emulator.engine(),
        state::assessments::ASSESSMENT_RUN_SPAN,
    )
    .expect("the in-memory engine holds a clock store");
}

/// One `ListAssessmentJournalRecords` call, as a case addresses it.
async fn list_journal(
    emulator: &Assurance,
    environment: &str,
    control_id: &str,
    assessment_id: &str,
    next_token: Option<String>,
    max_results: Option<i32>,
) -> Answer {
    emulator
        .call(
            "ListAssessmentJournalRecords",
            LIST_ASSESSMENT_JOURNAL_RECORDS_INPUT_SCHEMA,
            &ListAssessmentJournalRecordsInput {
                environment_arn: environment.to_string(),
                project: PROJECT.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: control_id.to_string(),
                assessment_id: assessment_id.to_string(),
                next_token,
                max_results,
            },
        )
        .await
}

/// That read, served, as the page it reports.
async fn journal_page(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    assessment_id: &str,
    next_token: Option<String>,
    max_results: Option<i32>,
) -> ListAssessmentJournalRecordsOutput {
    let answered = list_journal(
        emulator,
        environment,
        CONTROL_ID,
        assessment_id,
        next_token,
        max_results,
    )
    .await;
    assert_served(case, "the journal read", &answered);
    answered.decode::<ListAssessmentJournalRecordsOutput>(case)
}

/// The whole journal of one run, read in one page.
async fn whole_journal(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    assessment_id: &str,
) -> Vec<AssessmentJournalRecord> {
    let page = journal_page(emulator, case, environment, assessment_id, None, None).await;
    assert!(
        page.next_token.is_none(),
        "case {case:?}: expected the whole journal in one unbounded page, got a token {:?}",
        page.next_token
    );
    page.records
}

/// A record's payload, which is a JSON object addressed by name.
fn content_of(case: &str, record: &AssessmentJournalRecord) -> Value {
    let content = record.content.clone().unwrap_or_else(|| {
        panic!("case {case:?}: expected record {record:?} to carry content")
    });
    serde_json::from_str(&content).unwrap_or_else(|error| {
        panic!("case {case:?}: expected record content to be a JSON document ({error}), got {content:?}")
    })
}

/// A record's kind, as the model spells it.
fn kind_of(case: &str, record: &AssessmentJournalRecord) -> String {
    record
        .record_type
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: expected record {record:?} to carry a kind"))
}

/// A record's phase, as the model spells it.
fn phase_of(case: &str, record: &AssessmentJournalRecord) -> String {
    record
        .phase
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: expected record {record:?} to carry a phase"))
}

/// The one record of `records` of the kind `kind` in the phase `phase`.
fn only_record<'a>(
    case: &str,
    records: &'a [AssessmentJournalRecord],
    kind: &str,
    phase: &str,
) -> &'a AssessmentJournalRecord {
    let found: Vec<&AssessmentJournalRecord> = records
        .iter()
        .filter(|record| kind_of(case, record) == kind && phase_of(case, record) == phase)
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one {kind} record in phase {phase}, got {found:?}"
    );
    found[0]
}

/// RULE: a run writes one journal record per step it takes — a phase beginning, a tool call and what
/// it answered, the prose concluding a phase — in the order it takes them, each record carrying the
/// phase it belongs to, the identifier of the invocation that produced it and a payload addressed by
/// name; the journal reports what that run actually evaluated and found, and nothing about a step it
/// never took.
///
/// The rows span what the rule generalises over: how many requirements the control holds (none, one,
/// several), whether the project holds evidence for it, and how much of it a decision excludes from
/// the outcome — which is what decides what there was to evaluate and what the run found.
#[tokio::test]
async fn a_runs_journal_traces_every_step_that_run_took() {
    /// One case: its name, how many requirements the control holds, whether the project holds
    /// evidence for it, which requirements it excludes (`None` excludes the whole control), how many
    /// requirements the run therefore scored, how many of those it found met, and the state the run
    /// reached.
    type Case = (
        &'static str,
        usize,
        bool,
        Option<Vec<usize>>,
        usize,
        usize,
        &'static str,
    );

    let rows: Vec<Case> = vec![
        (
            "two-requirements-with-evidence",
            2,
            true,
            Some(Vec::new()),
            2,
            2,
            "FINISHED",
        ),
        (
            "two-requirements-no-evidence",
            2,
            false,
            Some(Vec::new()),
            2,
            0,
            "NEEDS_ATTENTION",
        ),
        (
            "one-requirement-with-evidence",
            1,
            true,
            Some(Vec::new()),
            1,
            1,
            "FINISHED",
        ),
        (
            "one-of-three-excluded",
            3,
            false,
            Some(vec![2]),
            2,
            0,
            "NEEDS_ATTENTION",
        ),
        (
            "every-requirement-excluded",
            1,
            true,
            Some(vec![1]),
            0,
            0,
            "NOT_APPLICABLE",
        ),
        ("whole-control-excluded", 2, true, None, 0, 0, "NOT_APPLICABLE"),
        (
            "no-requirements-at-all",
            0,
            false,
            Some(Vec::new()),
            0,
            0,
            "FINISHED",
        ),
    ];

    for (case, requirements, evidence, excluded, scored, met, expected_status) in rows {
        let emulator = Assurance::new();
        let environment = governed_project(&emulator, case, requirements).await;
        if evidence {
            link_evidence(&emulator, case, &environment).await;
        }
        match &excluded {
            None => exclude(&emulator, case, &environment, None).await,
            Some(numbers) => {
                for number in numbers {
                    exclude(
                        &emulator,
                        case,
                        &environment,
                        Some(requirement_id(CONTROL_ID, *number)),
                    )
                    .await;
                }
            }
        }
        let assessment_id = start_run(&emulator, case, &environment).await;
        finish_runs(&emulator);

        let records = whole_journal(&emulator, case, &environment, &assessment_id).await;
        assert!(
            !records.is_empty(),
            "case {case:?}: expected the finished run to have written a journal, got none"
        );

        // Every record names a kind and a phase the model declares, carries this invocation's
        // identifier, is timestamped, and has its own identifier.
        let invocation = records
            .first()
            .and_then(|record| record.invocation_id.clone())
            .unwrap_or_else(|| panic!("case {case:?}: expected records to name an invocation"));
        assert!(
            !invocation.is_empty(),
            "case {case:?}: expected a non-empty invocation id, got {invocation:?}"
        );
        let mut seen_ids: Vec<&str> = Vec::new();
        for record in &records {
            let kind = kind_of(case, record);
            let phase = phase_of(case, record);
            assert!(
                RECORD_TYPES.contains(&kind.as_str()),
                "case {case:?}: expected a modelled record kind, got {kind:?}"
            );
            assert!(
                PHASES.contains(&phase.as_str()),
                "case {case:?}: expected a modelled phase, got {phase:?}"
            );
            assert_eq!(
                record.invocation_id.as_deref(),
                Some(invocation.as_str()),
                "case {case:?}: expected every record of one control's run to carry one invocation \
                 id, got {:?}",
                record.invocation_id
            );
            assert!(
                record.created_at.is_some(),
                "case {case:?}: expected record {record:?} to be timestamped"
            );
            assert!(
                !record.record_id.is_empty() && !seen_ids.contains(&record.record_id.as_str()),
                "case {case:?}: expected a unique, non-empty record id, got {:?} among {seen_ids:?}",
                record.record_id
            );
            seen_ids.push(&record.record_id);
        }

        // The steps are in the order the run took them: each phase begins once, the phases follow
        // one another in the run's order, and no record belongs to a phase the run never entered.
        let phase_starts: Vec<String> = records
            .iter()
            .filter(|record| kind_of(case, record) == "phase_start")
            .map(|record| phase_of(case, record))
            .collect();
        assert_eq!(
            phase_starts,
            RUN_PHASES.map(str::to_string).to_vec(),
            "case {case:?}: expected one beginning per phase the run took, in order, got \
             {phase_starts:?}"
        );
        let order: Vec<usize> = records
            .iter()
            .map(|record| {
                let phase = phase_of(case, record);
                RUN_PHASES
                    .iter()
                    .position(|known| known == &phase)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a phase this run took, got {phase:?}")
                    })
            })
            .collect();
        assert!(
            order.windows(2).all(|pair| pair[0] <= pair[1]),
            "case {case:?}: expected the records in the order the run wrote them, got phases \
             {order:?}"
        );

        // A phase's beginning carries the node it came from; the prose concluding a phase says so in
        // its payload.
        for record in &records {
            let kind = kind_of(case, record);
            let phase = phase_of(case, record);
            let content = content_of(case, record);
            match kind.as_str() {
                "phase_start" => assert_eq!(
                    content.get("node").and_then(Value::as_str),
                    Some(phase.as_str()),
                    "case {case:?}: expected the phase beginning to name its node, got {content}"
                ),
                "narrative" => assert_eq!(
                    content.get("type").and_then(Value::as_str),
                    Some("conclusion"),
                    "case {case:?}: expected the narrative to say which prose it is, got {content}"
                ),
                "tool_start" | "tool_result" => assert!(
                    content
                        .get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|name| !name.is_empty()),
                    "case {case:?}: expected the tool record to name its tool, got {content}"
                ),
                other => panic!("case {case:?}: unexpected record kind {other:?}"),
            }
        }

        // What the run resolved: the requirements the control holds and the ones the project
        // excluded from the outcome.
        let resolved = content_of(
            case,
            only_record(case, &records, "tool_result", "gathering_context"),
        );
        let held = resolved
            .pointer("/output/requirements")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        let not_applicable = resolved
            .pointer("/output/notApplicable")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            (held, not_applicable),
            (requirements, requirements - scored),
            "case {case:?}: expected the run to have resolved {requirements} requirement(s) with \
             {} excluded, got {resolved}",
            requirements - scored
        );
        assert_eq!(
            resolved
                .pointer("/output/workflowType")
                .and_then(Value::as_str),
            Some("document"),
            "case {case:?}: expected the resolved control's workflow, got {resolved}"
        );

        // What the run evaluated: one entry per requirement it scored, and the documents of the
        // project it read to score them.
        let evaluated = content_of(case, only_record(case, &records, "narrative", "evaluating"));
        let outcomes = evaluated
            .get("requirements")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            outcomes.len(),
            scored,
            "case {case:?}: expected {scored} requirement outcome(s), got {evaluated}"
        );
        assert_eq!(
            outcomes
                .iter()
                .filter(|outcome| outcome.get("status").and_then(Value::as_str) == Some("met"))
                .count(),
            met,
            "case {case:?}: expected {met} met requirement(s), got {evaluated}"
        );
        for outcome in &outcomes {
            assert!(
                outcome
                    .get("rationale")
                    .and_then(Value::as_str)
                    .is_some_and(|rationale| !rationale.is_empty()),
                "case {case:?}: expected every outcome to explain itself, got {outcome}"
            );
        }
        let analysis = content_of(
            case,
            only_record(case, &records, "tool_result", "evaluating"),
        );
        let sources = analysis
            .get("sources")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            sources.len(),
            usize::from(evidence),
            "case {case:?}: expected the analysis to name the document(s) it read, got {analysis}"
        );
        assert_eq!(
            analysis
                .pointer("/output/evidenceId")
                .is_some_and(Value::is_string),
            evidence,
            "case {case:?}: expected the analysis to report the evidence the project holds, got \
             {analysis}"
        );

        // What the run wrote: the state it reached, which is the state the record itself reports.
        let finalised = content_of(case, only_record(case, &records, "narrative", "finalising"));
        assert_eq!(
            finalised.get("status").and_then(Value::as_str),
            Some(expected_status),
            "case {case:?}: expected the run to have finished as {expected_status}, got {finalised}"
        );
        let reported = emulator
            .call(
                "GetAssessment",
                GET_ASSESSMENT_INPUT_SCHEMA,
                &GetAssessmentInput {
                    environment_arn: environment.clone(),
                    project: PROJECT.to_string(),
                    framework: FRAMEWORK.to_string(),
                    framework_version: VERSION.to_string(),
                    control_id: CONTROL_ID.to_string(),
                    assessment_id: assessment_id.clone(),
                },
            )
            .await;
        assert_served(case, "the assessment read", &reported);
        let assessment = reported.decode::<GetAssessmentOutput>(case);
        assert_eq!(
            finalised.get("status").and_then(Value::as_str),
            Some(assessment.status.as_str()),
            "case {case:?}: expected the journal and the record to agree on the state the run \
             reached, got {finalised} and {:?}",
            assessment.status
        );
    }
}

/// RULE: the journal of a run still in progress holds the phase its start opened, and a read of it
/// neither adds to it nor changes what it already holds; the rest of the trace appears when the
/// clock makes the run's outcome due.
#[tokio::test]
async fn a_running_run_reports_the_phase_it_opened_with() {
    let case = "in-progress";
    let emulator = Assurance::new();
    let environment = governed_project(&emulator, case, 2).await;
    let assessment_id = start_run(&emulator, case, &environment).await;

    let opened = whole_journal(&emulator, case, &environment, &assessment_id).await;
    assert_eq!(
        opened
            .iter()
            .map(|record| (kind_of(case, record), phase_of(case, record)))
            .collect::<Vec<(String, String)>>(),
        vec![("phase_start".to_string(), "gathering_context".to_string())],
        "case {case:?}: expected the running run to have opened its first phase and nothing more, \
         got {opened:?}"
    );

    // A read reports; it writes nothing, so reading again says exactly the same.
    let again = whole_journal(&emulator, case, &environment, &assessment_id).await;
    assert_eq!(
        again
            .iter()
            .map(|record| record.record_id.clone())
            .collect::<Vec<String>>(),
        opened
            .iter()
            .map(|record| record.record_id.clone())
            .collect::<Vec<String>>(),
        "case {case:?}: expected a second read to report the same journal, got {again:?}"
    );

    finish_runs(&emulator);
    let finished = whole_journal(&emulator, case, &environment, &assessment_id).await;
    assert!(
        finished.len() > opened.len()
            && finished
                .first()
                .map(|record| record.record_id.clone())
                .as_deref()
                == opened.first().map(|record| record.record_id.as_str()),
        "case {case:?}: expected the run to have appended to the journal it opened, got \
         {finished:?} after {opened:?}"
    );
}

/// RULE: a page of the journal carries at most `maxResults` records in the order the run wrote them,
/// and the token it answers names the first record it did not return — so walking the pages reads
/// the whole journal exactly once, and the last page answers no token.
///
/// The rows span the bound a caller may set: one record at a time, a few at a time, and the modelled
/// maximum, which is also what an unbounded read is served.
#[tokio::test]
async fn a_journal_pages_in_the_order_the_run_wrote_it() {
    let case = "paging";
    let emulator = Assurance::new();
    let environment = governed_project(&emulator, case, 2).await;
    link_evidence(&emulator, case, &environment).await;
    let assessment_id = start_run(&emulator, case, &environment).await;
    finish_runs(&emulator);

    let whole = whole_journal(&emulator, case, &environment, &assessment_id).await;
    let expected: Vec<String> = whole
        .iter()
        .map(|record| record.record_id.clone())
        .collect();
    assert!(
        expected.len() > 2,
        "case {case:?}: expected a journal worth paging, got {expected:?}"
    );

    for bound in [1_i32, 2, 3, 1000] {
        let row = format!("{case}-by-{bound}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // Bounded by the journal itself: every page returns at least one record until the walk ends,
        // so it cannot take more turns than the journal has records, plus the final empty-token page.
        for _ in 0..=expected.len() {
            let page = journal_page(
                &emulator,
                &row,
                &environment,
                &assessment_id,
                token.clone(),
                Some(bound),
            )
            .await;
            let size = usize::try_from(bound).unwrap_or(usize::MAX);
            assert!(
                page.records.len() <= size,
                "case {row:?}: expected at most {bound} record(s) a page, got {}",
                page.records.len()
            );
            if let Some(next) = &page.next_token {
                assert_eq!(
                    page.records.len(),
                    size,
                    "case {row:?}: expected a full page before a token, got {}",
                    page.records.len()
                );
                assert!(
                    expected.contains(next),
                    "case {row:?}: expected the token to name a record of this journal, got \
                     {next:?}"
                );
            }
            walked.extend(page.records.iter().map(|record| record.record_id.clone()));
            token = page.next_token;
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {row:?}: expected the walk to reach the last page, it did not"
        );
        assert_eq!(
            walked, expected,
            "case {row:?}: expected the pages to read the whole journal in order once"
        );
    }
}

/// RULE: a journal is of one run of one control of one project of one framework version of one
/// environment, so a request naming an identity this service holds no such run for is reported as
/// not found, naming what it could not resolve.
#[tokio::test]
async fn an_unheld_identity_is_reported_as_not_found() {
    let emulator = Assurance::new();
    let environment = governed_project(&emulator, "not-found", 1).await;
    let assessment_id = start_run(&emulator, "not-found", &environment).await;
    finish_runs(&emulator);

    let unknown_environment = list_journal(
        &emulator,
        "env-nothing-created",
        CONTROL_ID,
        &assessment_id,
        None,
        None,
    )
    .await;
    assert_failure(
        "unknown-environment",
        &unknown_environment,
        404,
        NOT_FOUND,
        &state::environment_not_found_message("env-nothing-created"),
    );

    let unknown_control = list_journal(
        &emulator,
        &environment,
        "JRN-9.9",
        &assessment_id,
        None,
        None,
    )
    .await;
    assert_failure(
        "unknown-control",
        &unknown_control,
        404,
        NOT_FOUND,
        &state::control_not_found_message(FRAMEWORK, "JRN-9.9"),
    );

    let unknown_assessment = list_journal(
        &emulator,
        &environment,
        CONTROL_ID,
        "1700000000999",
        None,
        None,
    )
    .await;
    assert_failure(
        "unknown-assessment",
        &unknown_assessment,
        404,
        NOT_FOUND,
        &state::assessments::assessment_not_found_message(),
    );

    // An identifier no assessment of this service could carry is a malformed request, not a record
    // this service does not hold.
    let malformed = list_journal(
        &emulator,
        &environment,
        CONTROL_ID,
        "not-an-assessment-id",
        None,
        None,
    )
    .await;
    assert_failure(
        "malformed-assessment-id",
        &malformed,
        400,
        "ValidationException",
        &state::assessments::invalid_assessment_id_message(),
    );
}
