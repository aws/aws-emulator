// SPDX-License-Identifier: CC0-1.0

//! The remediation TASKS a project holds, as `ListTasks` reports them, end to end over this
//! service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: the tasks the assessment runs of the project
//! opened, never anything a request carried.
//!
//! The rules these cases pin:
//!
//! * a listing reports the tasks of the one project it names, in the identity order the store
//!   holds them in, and selects by the criteria the request carries — every attribute it names
//!   must match, on any one of the values given for that attribute, the same attribute named twice
//!   unioning its values, and no criteria selecting every task;
//! * `maxResults` and `nextToken` are real pagination: a page carries at most the bound, the token
//!   is the identity of the first task the page did not carry, and the last page carries none;
//! * an `assessment-id` criterion reports the task history of that one assessment, each task
//!   carrying the assessment it was reached through, and it requires one value of its own plus a
//!   single-valued criterion for each broader component of the assessment's identity;
//! * an environment or a project nothing created is reported as not found, and a pagination token
//!   no listing issued is refused.

use service_com_amazonaws_assurance_assurance::ops::types::{
    ListTasksInput, ListTasksOutput, StartAssessmentOutput, TaskFilter, TaskSummary,
    LIST_TASKS_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::assessment_runs::{
    assert_served, finish_runs, governed_project, start_assessment, CONTROL_ID, FRAMEWORK,
    OTHER_CONTROL_ID, PROJECT, VERSION,
};
use crate::environment_and_project_lifecycle::{assert_failure, Answer, Assurance};

/// The error class a refused request is answered with, and the status it carries it at
/// (`smithy_query(query="operation",operation="ListTasks")`).
const VALIDATION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// The error class a request naming a record this service does not hold is answered with, and its
/// status, from the same source.
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The identifier this service issues for requirement `number` of `control_id`
/// (`state::issued_requirement_id`), which is also the identifier of the task its gap opens.
fn task_id(control_id: &str, number: usize) -> String {
    format!("{control_id}-R{number}")
}

/// One criterion, as a request carries it.
fn filter(name: &str, values: &[&str]) -> TaskFilter {
    TaskFilter {
        name: name.to_string(),
        values: values.iter().map(|value| (*value).to_string()).collect(),
    }
}

/// One governance environment whose project holds a remediation task per requirement of
/// [`CONTROL_ID`] (two of them) and of [`OTHER_CONTROL_ID`] (one): the project holds no evidence,
/// so every requirement is a gap and every gap opens its task. Answers the environment's ARN and
/// the identifier of the assessment of each control.
async fn project_with_tasks(emulator: &Assurance, case: &str) -> (String, String, String) {
    let environment = governed_project(emulator, case, &[(CONTROL_ID, 2), (OTHER_CONTROL_ID, 1)])
        .await;
    let mut started = Vec::new();
    for control_id in [CONTROL_ID, OTHER_CONTROL_ID] {
        let answered = start_assessment(emulator, &environment, Some(control_id)).await;
        assert_served(case, "the start", &answered);
        let assessment = answered.decode::<StartAssessmentOutput>(case);
        started.push(assessment.assessment_id.clone().unwrap_or_else(|| {
            panic!("case {case:?}: expected the start to answer an assessment id, got {assessment:?}")
        }));
    }
    // Cross the span a run takes by moving this emulator's own clock, so the gaps have opened
    // their tasks by the time anything lists them.
    finish_runs(emulator);
    let (one, other) = (started[0].clone(), started[1].clone());
    (environment, one, other)
}

/// One `ListTasks` call.
async fn list_tasks(
    emulator: &Assurance,
    environment: &str,
    project: &str,
    filters: Option<Vec<TaskFilter>>,
    max_results: Option<i32>,
    next_token: Option<String>,
) -> Answer {
    emulator
        .call(
            "ListTasks",
            LIST_TASKS_INPUT_SCHEMA,
            &ListTasksInput {
                environment_arn: environment.to_string(),
                project: project.to_string(),
                filters,
                max_results,
                next_token,
            },
        )
        .await
}

/// That listing, served, as the page it answered.
async fn listed(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    filters: Option<Vec<TaskFilter>>,
    max_results: Option<i32>,
    next_token: Option<String>,
) -> ListTasksOutput {
    let answered = list_tasks(
        emulator,
        environment,
        PROJECT,
        filters,
        max_results,
        next_token,
    )
    .await;
    assert_served(case, "the listing", &answered);
    answered.decode::<ListTasksOutput>(case)
}

/// The identifiers of the tasks a page carries, in the order it carries them.
fn identifiers(tasks: &[TaskSummary]) -> Vec<String> {
    tasks.iter().map(|task| task.task_id.clone()).collect()
}

/// RULE: a listing selects the tasks of the project whose attributes match every attribute the
/// criteria name, on any one of the values given for that attribute.
///
/// The rows span what the rule generalises over: which attribute is named, how many values it
/// carries, how many attributes are named at once, whether one attribute is named twice, whether
/// the tasks carry the attribute at all, and no criteria whatsoever.
#[tokio::test]
async fn a_listing_selects_the_tasks_matching_every_attribute_it_names() {
    let emulator = Assurance::new();
    let (environment, _, _) = project_with_tasks(&emulator, "filters").await;
    let every_task = vec![
        task_id(CONTROL_ID, 1),
        task_id(CONTROL_ID, 2),
        task_id(OTHER_CONTROL_ID, 1),
    ];

    /// One case: its name, the criteria it lists by, and the identifiers of the tasks expected.
    type Case = (&'static str, Option<Vec<TaskFilter>>, Vec<String>);

    let cases: Vec<Case> = vec![
        ("no criteria at all", None, every_task.clone()),
        (
            "one control",
            Some(vec![filter("control-id", &[CONTROL_ID])]),
            vec![task_id(CONTROL_ID, 1), task_id(CONTROL_ID, 2)],
        ),
        (
            "either control, as two values of one attribute",
            Some(vec![filter("control-id", &[CONTROL_ID, OTHER_CONTROL_ID])]),
            every_task.clone(),
        ),
        (
            "either control, as the same attribute named twice",
            Some(vec![
                filter("control-id", &[OTHER_CONTROL_ID]),
                filter("control-id", &[CONTROL_ID]),
            ]),
            every_task.clone(),
        ),
        (
            "the state every task was opened in",
            Some(vec![filter("status", &["OPEN"])]),
            every_task.clone(),
        ),
        (
            "a state no task has reached",
            Some(vec![filter("status", &["COMPLETED"])]),
            Vec::new(),
        ),
        (
            "one task by its own identifier",
            Some(vec![filter("task-id", &[&task_id(OTHER_CONTROL_ID, 1)])]),
            vec![task_id(OTHER_CONTROL_ID, 1)],
        ),
        (
            "two attributes that cannot both hold",
            Some(vec![
                filter("control-id", &[CONTROL_ID]),
                filter("task-id", &[&task_id(OTHER_CONTROL_ID, 1)]),
            ]),
            Vec::new(),
        ),
        (
            "two attributes that both hold",
            Some(vec![
                filter("framework", &[FRAMEWORK]),
                filter("framework-version", &[VERSION]),
            ]),
            every_task.clone(),
        ),
        (
            "a framework no task of the project is about",
            Some(vec![filter("framework", &["other-controls"])]),
            Vec::new(),
        ),
        (
            "a framework version no task of the project is about",
            Some(vec![filter("framework-version", &["2023.1"])]),
            Vec::new(),
        ),
        (
            "a priority no task carries",
            Some(vec![filter("priority", &["HIGH"])]),
            Vec::new(),
        ),
    ];

    for (case, filters, expected) in cases {
        let page = listed(&emulator, case, &environment, filters, None, None).await;
        assert_eq!(
            identifiers(&page.tasks),
            expected,
            "case {case:?}: expected exactly those tasks, got {:?}",
            page.tasks
        );
        assert!(
            page.next_token.is_none(),
            "case {case:?}: expected no continuation from an unbounded page, got {:?}",
            page.next_token
        );
    }
}

/// RULE: every member a listing reports for a task is the one the project persisted for it — the
/// identity it is addressed by, the title of the requirement it remediates, the state it was
/// opened in and the principal that opened it — and the members nothing has set are absent.
#[tokio::test]
async fn a_reported_task_carries_what_the_project_holds_for_it() {
    let emulator = Assurance::new();
    let case = "members";
    let (environment, _, _) = project_with_tasks(&emulator, case).await;
    let environment_id = state::environment_id_of(&environment).to_string();

    let page = listed(&emulator, case, &environment, None, None, None).await;
    let reported = page
        .tasks
        .iter()
        .find(|task| task.task_id == task_id(CONTROL_ID, 1))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the task of the first requirement, got {:?}",
                page.tasks
            )
        });

    let expected = TaskSummary {
        environment: environment_id,
        project: PROJECT.to_string(),
        framework: FRAMEWORK.to_string(),
        framework_version: VERSION.to_string(),
        control_id: CONTROL_ID.to_string(),
        task_id: task_id(CONTROL_ID, 1),
        title: state::assessments::remediation_task_title(&task_id(CONTROL_ID, 1)),
        status: state::assessments::TASK_STATUS_OPEN.to_string(),
        created_by: Some(state::SERVICE_PRINCIPAL.to_string()),
        // No assessment was selected, no deadline was set and no priority was decided.
        assessment_id: None,
        due_at: None,
        priority: None,
    };
    assert_eq!(
        (
            reported.environment.as_str(),
            reported.project.as_str(),
            reported.framework.as_str(),
            reported.framework_version.as_str(),
            reported.control_id.as_str(),
            reported.task_id.as_str(),
            reported.title.as_str(),
            reported.status.as_str(),
            reported.created_by.as_deref(),
            reported.assessment_id.as_deref(),
            reported.due_at,
            reported.priority.as_deref(),
        ),
        (
            expected.environment.as_str(),
            expected.project.as_str(),
            expected.framework.as_str(),
            expected.framework_version.as_str(),
            expected.control_id.as_str(),
            expected.task_id.as_str(),
            expected.title.as_str(),
            expected.status.as_str(),
            expected.created_by.as_deref(),
            expected.assessment_id.as_deref(),
            expected.due_at,
            expected.priority.as_deref(),
        ),
        "case {case:?}: expected the task the project holds, got {reported:?}"
    );
}

/// RULE: a page carries at most the bound the request set, the token continues at the first task
/// the page did not carry, and the last page carries no token — so walking the pages yields every
/// task exactly once, whatever the bound.
///
/// The rows span what the rule generalises over: the page size (one, two, every task at once, and
/// a bound wider than the project holds).
#[tokio::test]
async fn pages_walk_every_task_exactly_once() {
    let emulator = Assurance::new();
    let (environment, _, _) = project_with_tasks(&emulator, "paging").await;
    let every_task = vec![
        task_id(CONTROL_ID, 1),
        task_id(CONTROL_ID, 2),
        task_id(OTHER_CONTROL_ID, 1),
    ];

    // (case, the page size, how many pages the walk takes)
    let cases = [
        ("one task a page", 1, 3),
        ("two tasks a page", 2, 2),
        ("every task in one page", 3, 1),
        ("a bound wider than the project holds", 1000, 1),
    ];

    for (case, bound, pages) in cases {
        let mut walked = Vec::new();
        let mut next_token = None;
        let mut seen = 0;
        loop {
            let page = listed(&emulator, case, &environment, None, Some(bound), next_token).await;
            seen += 1;
            assert!(
                page.tasks.len() <= usize::try_from(bound).unwrap_or(usize::MAX),
                "case {case:?}: expected at most {bound} tasks on a page, got {:?}",
                page.tasks
            );
            walked.extend(identifiers(&page.tasks));
            next_token = page.next_token;
            if next_token.is_none() {
                break;
            }
            assert!(
                seen <= pages,
                "case {case:?}: expected the walk to end after {pages} pages, got {walked:?}"
            );
        }
        assert_eq!(
            (seen, walked.as_slice()),
            (pages, every_task.as_slice()),
            "case {case:?}: expected {pages} pages carrying every task once, got {seen} pages \
             carrying {walked:?}"
        );
    }
}

/// RULE: an `assessment-id` criterion reports the task history of that one assessment — the tasks
/// the run it names opened — and each reported task carries the assessment it was reached through.
#[tokio::test]
async fn an_assessment_criterion_reports_that_run_s_task_history() {
    let emulator = Assurance::new();
    let case = "history";
    let (environment, of_one_control, of_other_control) =
        project_with_tasks(&emulator, case).await;

    // (case, the assessment named, the control named, the identifiers expected)
    let cases: Vec<(&str, &str, &str, Vec<String>)> = vec![
        (
            "the run of the control with two requirements",
            &of_one_control,
            CONTROL_ID,
            vec![task_id(CONTROL_ID, 1), task_id(CONTROL_ID, 2)],
        ),
        (
            "the run of the control with one",
            &of_other_control,
            OTHER_CONTROL_ID,
            vec![task_id(OTHER_CONTROL_ID, 1)],
        ),
        (
            "that same run, against the other control",
            &of_other_control,
            CONTROL_ID,
            Vec::new(),
        ),
        (
            "an assessment the project does not hold",
            "1700000000000",
            CONTROL_ID,
            Vec::new(),
        ),
    ];

    for (case, assessment_id, control_id, expected) in cases {
        let page = listed(
            &emulator,
            case,
            &environment,
            Some(vec![
                filter("assessment-id", &[assessment_id]),
                filter("framework", &[FRAMEWORK]),
                filter("framework-version", &[VERSION]),
                filter("control-id", &[control_id]),
            ]),
            None,
            None,
        )
        .await;
        assert_eq!(
            identifiers(&page.tasks),
            expected,
            "case {case:?}: expected exactly that run's task history, got {:?}",
            page.tasks
        );
        assert!(
            page.tasks
                .iter()
                .all(|task| task.assessment_id.as_deref() == Some(assessment_id)),
            "case {case:?}: expected every task to carry the assessment it was reached through, \
             got {:?}",
            page.tasks
        );
    }
}

/// RULE: a request a listing cannot be served for is refused in the class the model declares for it
/// — an environment or a project nothing created is not found, an `assessment-id` criterion without
/// one value of its own and a single-valued criterion for each broader component of the
/// assessment's identity does not hold, and a pagination token no listing issued is not one.
///
/// The rows span what the rule generalises over: which part of the request is wrong, and — for the
/// criterion — whether it carries too many values, no companion at all, one absent companion or a
/// multi-valued one.
#[tokio::test]
async fn a_request_a_listing_cannot_serve_is_refused() {
    let emulator = Assurance::new();
    let (environment, of_one_control, _) = project_with_tasks(&emulator, "refusals").await;
    let companions = [
        filter("framework", &[FRAMEWORK]),
        filter("framework-version", &[VERSION]),
        filter("control-id", &[CONTROL_ID]),
    ];
    let criterion_refusal = state::tasks::assessment_criterion_message();

    // (case, the answer, the status, the error class, the message)
    let cases: Vec<(&str, Answer, u16, &str, String)> = vec![
        (
            "an environment nothing created",
            list_tasks(&emulator, "no-such-environment", PROJECT, None, None, None).await,
            NOT_FOUND_STATUS,
            NOT_FOUND,
            state::environment_not_found_message("no-such-environment"),
        ),
        (
            "a project the environment does not hold",
            list_tasks(&emulator, &environment, "no-such-project", None, None, None).await,
            NOT_FOUND_STATUS,
            NOT_FOUND,
            state::project_not_found_message("no-such-project"),
        ),
        (
            "a pagination token no listing issued",
            list_tasks(
                &emulator,
                &environment,
                PROJECT,
                None,
                None,
                Some("opaque-token".to_string()),
            )
            .await,
            VALIDATION_STATUS,
            VALIDATION,
            state::tasks::invalid_next_token_message(),
        ),
        (
            "an assessment criterion with no companion at all",
            list_tasks(
                &emulator,
                &environment,
                PROJECT,
                Some(vec![filter("assessment-id", &[&of_one_control])]),
                None,
                None,
            )
            .await,
            VALIDATION_STATUS,
            VALIDATION,
            criterion_refusal.clone(),
        ),
        (
            "an assessment criterion missing the control",
            list_tasks(
                &emulator,
                &environment,
                PROJECT,
                Some(vec![
                    filter("assessment-id", &[&of_one_control]),
                    companions[0].clone(),
                    companions[1].clone(),
                ]),
                None,
                None,
            )
            .await,
            VALIDATION_STATUS,
            VALIDATION,
            criterion_refusal.clone(),
        ),
        (
            "an assessment criterion with two values of its own",
            list_tasks(
                &emulator,
                &environment,
                PROJECT,
                Some(vec![
                    filter("assessment-id", &[&of_one_control, "1700000000000"]),
                    companions[0].clone(),
                    companions[1].clone(),
                    companions[2].clone(),
                ]),
                None,
                None,
            )
            .await,
            VALIDATION_STATUS,
            VALIDATION,
            criterion_refusal.clone(),
        ),
        (
            "an assessment criterion beside a multi-valued companion",
            list_tasks(
                &emulator,
                &environment,
                PROJECT,
                Some(vec![
                    filter("assessment-id", &[&of_one_control]),
                    companions[0].clone(),
                    companions[1].clone(),
                    filter("control-id", &[CONTROL_ID, OTHER_CONTROL_ID]),
                ]),
                None,
                None,
            )
            .await,
            VALIDATION_STATUS,
            VALIDATION,
            criterion_refusal.clone(),
        ),
    ];

    for (case, answer, status, code, message) in cases {
        assert_failure(case, &answer, status, code, &message);
    }
}
