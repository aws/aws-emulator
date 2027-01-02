// SPDX-License-Identifier: CC0-1.0

//! How a listing SELECTS and PAGES the remediation tasks a project holds.
//!
//! The tasks themselves are opened by the assessment runs of the project that holds them
//! ([`crate::state::assessments`]), keyed by the identity one task is addressed by — the framework
//! name, its version, the control the task is about and the task's own identifier
//! ([`crate::state::assessments::TaskKey`]). This module is the other half: which of those records
//! one request selects, and in which order and how many at a time they are reported.
//!
//! A criterion names one ATTRIBUTE of a task and the values it may equal: "a result must match
//! every attribute you name, and matches if it equals any of the values you give for that
//! attribute", "repeating an attribute name unions its value lists", and "every criterion matches
//! on exact equality"
//! (`smithy_query(query="doc",shape="ListTasksInput",member="filters")` and
//! `smithy_query(query="shape",shape="TaskFilter")`). Omitting the criteria returns every task the
//! project holds.
//!
//! One of the attributes is not an attribute of the task record at all: "an `assessment-id`
//! criterion returns the task history for that assessment. It accepts one value and requires
//! single-valued `framework`, `framework-version`, and `control-id` criteria alongside it." So it
//! addresses ONE assessment record of the project — which is exactly what those three companions
//! complete the identity of — and the tasks it reports are the ones that run opened, the tasks its
//! requirement outcomes reference. A task reported that way carries the assessment it was reached
//! through, which `TaskSummary$assessmentId` is "present when the request selected an assessment".
//!
//! The order is the identity order the store already holds the tasks in, so a page is a range of
//! it and the continuation token is the identity of the first task the page did not carry — the
//! same contract [`crate::state::page_of_projects`] serves for a project listing, over a key with
//! four components rather than one.

use std::collections::{BTreeMap, BTreeSet};

use crate::ops::types::{Task, TaskFilter, TaskSummary};
use crate::state::assessments::{self, TaskKey};
use crate::state::Project;

/// The attribute a criterion names to match a task's framework
/// (`smithy_query(query="shape",shape="TaskFilterName")`).
pub const FILTER_FRAMEWORK: &str = "framework";

/// The attribute a criterion names to match a task's framework version.
pub const FILTER_FRAMEWORK_VERSION: &str = "framework-version";

/// The attribute a criterion names to match the control a task is about.
pub const FILTER_CONTROL_ID: &str = "control-id";

/// The attribute a criterion names to match a task's own identifier.
pub const FILTER_TASK_ID: &str = "task-id";

/// The attribute a criterion names to match a task's lifecycle state.
pub const FILTER_STATUS: &str = "status";

/// The attribute a criterion names to match a task's priority.
pub const FILTER_PRIORITY: &str = "priority";

/// The attribute a criterion names to report the task history of one assessment.
pub const FILTER_ASSESSMENT_ID: &str = "assessment-id";

/// What a continuation token joins the components of a task's identity with.
///
/// None of the four can carry it: `FrameworkName`, `FrameworkVersion`, `ControlID` and `TaskId`
/// each declare a pattern admitting letters, digits and a few punctuation marks
/// (`smithy_query(query="shape",shape="TaskSummary")`), and this character is in none of them — so
/// the joined form splits back into exactly the identity it was made from.
pub const TOKEN_SEPARATOR: char = '/';

/// How many components a continuation token carries: the four a task's identity is composed of.
pub const TOKEN_COMPONENTS: usize = 4;

/// The token that continues a listing after the task `key` names.
pub fn continuation_token(key: &TaskKey) -> String {
    let (framework, version, control_id, task_id) = key;
    [
        framework.as_str(),
        version.as_str(),
        control_id.as_str(),
        task_id.as_str(),
    ]
    .join(&TOKEN_SEPARATOR.to_string())
}

/// The identity a continuation token carries, and `None` for a value no token of this service
/// could be — which is a malformed request rather than a page that holds nothing.
pub fn token_identity(token: &str) -> Option<TaskKey> {
    let components: Vec<&str> = token.split(TOKEN_SEPARATOR).collect();
    let [framework, version, control_id, task_id] = components[..] else {
        return None;
    };
    Some((
        framework.to_string(),
        version.to_string(),
        control_id.to_string(),
        task_id.to_string(),
    ))
}

/// How this service states that the pagination token a listing carried is not one it issued.
///
/// The whole sentence is fixed text for this error class, in the form this service states a
/// malformed identifier in ([`assessments::invalid_assessment_id_message`]): `nextToken` is the
/// input member the rule is about, and nothing of the request — in particular not the rejected
/// value — is part of it.
pub fn invalid_next_token_message() -> String {
    "Invalid nextToken format".to_string()
}

/// How this service states that an `assessment-id` criterion is not accompanied by the criteria it
/// requires.
///
/// The sentence states the rule the member documents — one value, and a single-valued criterion
/// for each broader component of the assessment's identity — and names the attribute it is about,
/// since a request may carry criteria on several.
pub fn assessment_criterion_message() -> String {
    format!(
        "Filter {FILTER_ASSESSMENT_ID} accepts one value and requires single-valued \
         {FILTER_FRAMEWORK}, {FILTER_FRAMEWORK_VERSION}, and {FILTER_CONTROL_ID} filters."
    )
}

/// The criteria one listing selects by: for each attribute it names, the union of the values given
/// for that attribute.
///
/// Values are held as a set because the criteria are a MATCH: a value given twice for one
/// attribute selects what one copy of it selects, and "repeating an attribute name unions its
/// value lists".
#[derive(Debug, Clone, Default)]
pub struct TaskCriteria {
    by_attribute: BTreeMap<String, BTreeSet<String>>,
}

impl TaskCriteria {
    /// The criteria `filters` asks for. An absent or empty filter list selects everything, which
    /// is what "omitting filters returns every task in the project" states.
    pub fn of(filters: Option<&[TaskFilter]>) -> Self {
        let mut by_attribute: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for filter in filters.unwrap_or_default() {
            by_attribute
                .entry(filter.name.clone())
                .or_default()
                .extend(filter.values.iter().cloned());
        }
        Self { by_attribute }
    }

    /// The values named for `attribute`, and `None` when the request did not name it at all.
    fn values(&self, attribute: &str) -> Option<&BTreeSet<String>> {
        self.by_attribute.get(attribute)
    }

    /// The ONE value named for `attribute`, and `None` when the request named the attribute not at
    /// all or with more than one value.
    fn only(&self, attribute: &str) -> Option<&str> {
        let values = self.values(attribute)?;
        match values.len() {
            1 => values.iter().next().map(String::as_str),
            _ => None,
        }
    }

    /// The assessment whose task history this listing reports, and `None` when it named none.
    pub fn selected_assessment(&self) -> Option<&str> {
        self.only(FILTER_ASSESSMENT_ID)
    }

    /// Whether an `assessment-id` criterion carries one value and every companion criterion its
    /// rule requires. A listing that names no assessment has nothing to satisfy.
    pub fn assessment_criterion_holds(&self) -> bool {
        if self.values(FILTER_ASSESSMENT_ID).is_none() {
            return true;
        }
        self.only(FILTER_ASSESSMENT_ID).is_some()
            && self.only(FILTER_FRAMEWORK).is_some()
            && self.only(FILTER_FRAMEWORK_VERSION).is_some()
            && self.only(FILTER_CONTROL_ID).is_some()
    }

    /// Whether `task` matches every attribute these criteria name.
    pub fn matches(&self, task: &Task) -> bool {
        self.by_attribute
            .iter()
            .all(|(attribute, values)| match attribute.as_str() {
                FILTER_FRAMEWORK => values.contains(&task.framework),
                FILTER_FRAMEWORK_VERSION => values.contains(&task.framework_version),
                FILTER_CONTROL_ID => values.contains(&task.control_id),
                FILTER_TASK_ID => values.contains(&task.task_id),
                FILTER_STATUS => values.contains(&task.status),
                // A task carries a priority only once something set one, and an attribute a task
                // does not carry equals no value: `TaskPriority` declares no default
                // (`smithy_query(query="shape",shape="Task")`).
                FILTER_PRIORITY => task
                    .priority
                    .as_ref()
                    .is_some_and(|priority| values.contains(priority)),
                // `assessment-id` is no attribute of the task record: it addresses the assessment
                // whose task history is reported, which [`assessment_history`] resolves. Every
                // other name is outside `TaskFilterName`, which the request boundary refuses
                // before a listing is selected at all.
                _ => true,
            })
    }
}

/// The identifiers of the tasks the assessment a listing selected opened, and `None` when it
/// selected none.
///
/// A run's outcome references the task each gap it found opened
/// (`crate::state::assessments::RequirementOutcome::task_id`), so that is the task history of the
/// run. An assessment the project does not hold opened nothing, so the history is empty rather
/// than unrestricted.
fn assessment_history(project: &Project, criteria: &TaskCriteria) -> Option<BTreeSet<String>> {
    let assessment_id = criteria.selected_assessment()?;
    let (framework, version, control_id) = (
        criteria.only(FILTER_FRAMEWORK)?,
        criteria.only(FILTER_FRAMEWORK_VERSION)?,
        criteria.only(FILTER_CONTROL_ID)?,
    );
    let key = assessments::assessment_key(framework, version, control_id, assessment_id);
    Some(
        project
            .assessments
            .get(&key)
            .map(|assessment| {
                assessment
                    .requirement_outcomes
                    .iter()
                    .filter_map(|outcome| outcome.task_id.clone())
                    .collect()
            })
            .unwrap_or_default(),
    )
}

/// One task as a listing reports it, reached through `assessment_id` when the request selected an
/// assessment.
pub fn summary_of(task: &Task, assessment_id: Option<String>) -> TaskSummary {
    TaskSummary {
        environment: task.environment.clone(),
        project: task.project.clone(),
        framework: task.framework.clone(),
        framework_version: task.framework_version.clone(),
        control_id: task.control_id.clone(),
        task_id: task.task_id.clone(),
        title: task.title.clone(),
        status: task.status.clone(),
        created_by: task.created_by.clone(),
        assessment_id,
        due_at: task.due_at,
        priority: task.priority.clone(),
    }
}

/// One page of the tasks of `project` that `criteria` selects, in identity order, plus the
/// `nextToken` to continue from — `None` when the page reached the end, which is what tells a
/// client it holds the last page.
///
/// The token is the IDENTITY OF THE FIRST TASK NOT RETURNED, and a resumed call starts at the
/// first identity at or after it. Resuming is therefore well defined even when the task the token
/// names is gone: the scan carries on at the next identity.
pub fn page_of_tasks(
    project: &Project,
    criteria: &TaskCriteria,
    resume_at: Option<TaskKey>,
    page_size: usize,
) -> (Vec<TaskSummary>, Option<String>) {
    let history = assessment_history(project, criteria);
    let reached_through = criteria.selected_assessment().map(str::to_string);
    let mut page = Vec::new();
    // The identity is sought rather than scanned past: the store is ordered by the very key the
    // token carries, so a resumed call starts at the first identity at or after it.
    for (key, task) in project.tasks.range(resume_at.unwrap_or_default()..) {
        if !criteria.matches(task) {
            continue;
        }
        if history
            .as_ref()
            .is_some_and(|opened| !opened.contains(&task.task_id))
        {
            continue;
        }
        if page.len() == page_size {
            return (page, Some(continuation_token(key)));
        }
        page.push(summary_of(task, reached_through.clone()));
    }
    (page, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One task of the project, as a run that found a gap opened it.
    fn task(control_id: &str, task_id: &str, status: &str, priority: Option<&str>) -> Task {
        Task {
            environment: "assurance-governance".to_string(),
            project: "payments-prod".to_string(),
            framework: "payments-controls".to_string(),
            framework_version: "2024.1".to_string(),
            control_id: control_id.to_string(),
            task_id: task_id.to_string(),
            title: assessments::remediation_task_title(task_id),
            description: None,
            status: status.to_string(),
            created_by: None,
            due_at: None,
            priority: priority.map(str::to_string),
            created_at: None,
            updated_at: None,
        }
    }

    /// One criterion, as a request carries it.
    fn filter(name: &str, values: &[&str]) -> TaskFilter {
        TaskFilter {
            name: name.to_string(),
            values: values.iter().map(|value| (*value).to_string()).collect(),
        }
    }

    /// RULE: a task matches when, for every attribute the criteria name, its own value for that
    /// attribute equals one of the values given for it.
    ///
    /// The rows span what the rule generalises over: which attribute is named, how many values it
    /// carries, how many attributes are named at once, whether the same attribute is named twice,
    /// and whether the task carries the attribute at all.
    #[test]
    fn a_task_matches_every_attribute_the_criteria_name() {
        // (case, the criteria, the task, whether it matches)
        let cases: Vec<(&str, Vec<TaskFilter>, Task, bool)> = vec![
            (
                "no criterion selects every task",
                Vec::new(),
                task("PAY-1.1", "PAY-1.1-R1", "OPEN", None),
                true,
            ),
            (
                "one value of one attribute, equal",
                vec![filter(FILTER_CONTROL_ID, &["PAY-1.1"])],
                task("PAY-1.1", "PAY-1.1-R1", "OPEN", None),
                true,
            ),
            (
                "one value of one attribute, unequal",
                vec![filter(FILTER_CONTROL_ID, &["PAY-1.2"])],
                task("PAY-1.1", "PAY-1.1-R1", "OPEN", None),
                false,
            ),
            (
                "several values of one attribute match any of them",
                vec![filter(FILTER_STATUS, &["COMPLETED", "OPEN"])],
                task("PAY-1.1", "PAY-1.1-R1", "OPEN", None),
                true,
            ),
            (
                "two attributes must both match",
                vec![
                    filter(FILTER_CONTROL_ID, &["PAY-1.1"]),
                    filter(FILTER_TASK_ID, &["PAY-1.2-R1"]),
                ],
                task("PAY-1.1", "PAY-1.1-R1", "OPEN", None),
                false,
            ),
            (
                "the same attribute named twice unions its values",
                vec![
                    filter(FILTER_CONTROL_ID, &["PAY-1.2"]),
                    filter(FILTER_CONTROL_ID, &["PAY-1.1"]),
                ],
                task("PAY-1.1", "PAY-1.1-R1", "OPEN", None),
                true,
            ),
            (
                "an attribute the task does not carry equals no value",
                vec![filter(FILTER_PRIORITY, &["HIGH"])],
                task("PAY-1.1", "PAY-1.1-R1", "OPEN", None),
                false,
            ),
            (
                "that same attribute, carried and equal",
                vec![filter(FILTER_PRIORITY, &["HIGH"])],
                task("PAY-1.1", "PAY-1.1-R1", "OPEN", Some("HIGH")),
                true,
            ),
            (
                "the framework version, equal",
                vec![filter(FILTER_FRAMEWORK_VERSION, &["2024.1"])],
                task("PAY-1.1", "PAY-1.1-R1", "OPEN", None),
                true,
            ),
            (
                "the framework, unequal",
                vec![filter(FILTER_FRAMEWORK, &["other-controls"])],
                task("PAY-1.1", "PAY-1.1-R1", "OPEN", None),
                false,
            ),
        ];

        for (case, filters, held, expected) in cases {
            let criteria = TaskCriteria::of(Some(&filters));
            let matched = criteria.matches(&held);
            assert_eq!(
                matched, expected,
                "case {case:?}: expected the criteria to select the task: {expected}, got \
                 {matched} for {held:?}"
            );
        }
    }

    /// RULE: an `assessment-id` criterion holds only when it carries one value and a single-valued
    /// criterion accompanies it for each broader component of the assessment's identity.
    ///
    /// The rows span what the rule generalises over: whether the attribute is named at all, how
    /// many values it carries, and which companion is absent or multi-valued.
    #[test]
    fn an_assessment_criterion_needs_one_value_and_its_companions() {
        let framework = filter(FILTER_FRAMEWORK, &["payments-controls"]);
        let version = filter(FILTER_FRAMEWORK_VERSION, &["2024.1"]);
        let control = filter(FILTER_CONTROL_ID, &["PAY-1.1"]);

        // (case, the criteria, whether the rule holds)
        let cases: Vec<(&str, Vec<TaskFilter>, bool)> = vec![
            ("no assessment named at all", Vec::new(), true),
            (
                "another attribute alone",
                vec![filter(FILTER_STATUS, &["OPEN"])],
                true,
            ),
            (
                "one value with every companion",
                vec![
                    filter(FILTER_ASSESSMENT_ID, &["1700000000000"]),
                    framework.clone(),
                    version.clone(),
                    control.clone(),
                ],
                true,
            ),
            (
                "two values of the attribute itself",
                vec![
                    filter(FILTER_ASSESSMENT_ID, &["1700000000000", "1700000000001"]),
                    framework.clone(),
                    version.clone(),
                    control.clone(),
                ],
                false,
            ),
            (
                "no companion at all",
                vec![filter(FILTER_ASSESSMENT_ID, &["1700000000000"])],
                false,
            ),
            (
                "the control absent",
                vec![
                    filter(FILTER_ASSESSMENT_ID, &["1700000000000"]),
                    framework.clone(),
                    version.clone(),
                ],
                false,
            ),
            (
                "a multi-valued companion",
                vec![
                    filter(FILTER_ASSESSMENT_ID, &["1700000000000"]),
                    framework,
                    version,
                    filter(FILTER_CONTROL_ID, &["PAY-1.1", "PAY-1.2"]),
                ],
                false,
            ),
        ];

        for (case, filters, expected) in cases {
            let holds = TaskCriteria::of(Some(&filters)).assessment_criterion_holds();
            assert_eq!(
                holds, expected,
                "case {case:?}: expected the criterion to hold: {expected}, got {holds}"
            );
        }
    }

    /// RULE: a continuation token carries the whole identity of the task it continues from, and a
    /// value that is not such an identity is not a token this service issued.
    ///
    /// The rows span what the rule generalises over: the shape of the components (ordinary,
    /// carrying the punctuation each pattern admits, empty) and how many components a candidate
    /// token splits into.
    #[test]
    fn a_token_round_trips_the_identity_it_continues_from() {
        // (case, the identity)
        let identities: Vec<(&str, TaskKey)> = vec![
            (
                "an ordinary identity",
                (
                    "payments-controls".to_string(),
                    "2024.1".to_string(),
                    "PAY-1.1".to_string(),
                    "PAY-1.1-R1".to_string(),
                ),
            ),
            (
                "components carrying the punctuation their patterns admit",
                (
                    "AWS:payments_controls".to_string(),
                    "2024.1-rc.1".to_string(),
                    "PAY-1.1(a)".to_string(),
                    "PAY-1.1(a)-R1".to_string(),
                ),
            ),
            (
                "the lowest identity of all",
                (
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                ),
            ),
        ];
        for (case, identity) in identities {
            let token = continuation_token(&identity);
            assert_eq!(
                token_identity(&token),
                Some(identity.clone()),
                "case {case:?}: expected the token {token:?} to carry {identity:?}, got \
                 {:?}",
                token_identity(&token)
            );
        }

        // (case, a value no token of this service could be)
        let malformed = [
            ("too few components", "payments-controls/2024.1/PAY-1.1"),
            ("no component at all", "opaque-token"),
            (
                "too many components",
                "payments-controls/2024.1/PAY-1.1/PAY-1.1-R1/extra",
            ),
        ];
        for (case, token) in malformed {
            assert!(
                token_identity(token).is_none(),
                "case {case:?}: expected {token:?} to be no identity, got {:?}",
                token_identity(token)
            );
        }
    }
}
