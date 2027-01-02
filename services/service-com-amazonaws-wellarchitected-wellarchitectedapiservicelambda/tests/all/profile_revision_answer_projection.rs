// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the projection the operation that REVISES a profile answers
//! with (`PATCH /profiles/{ProfileArn}`, `smithy_query(query="operation",
//! operation="UpdateProfile")`).
//!
//! The rule pinned here, over a TABLE of revisions rather than one recorded request: the
//! operation that revises a profile answers with the ANSWERS that revision recorded — one row
//! per question it answered, in the order the request answered them, carrying the question it
//! answers and the choices now in force for it and none of the published text that describes
//! that question — followed by the profile's other answers as a READ of the profile projects
//! them, with the published title, guidance, choice catalog and selection bounds beside each.
//! A read of the profile afterwards projects every answer that way, so the revision changed
//! what the profile records and not how a reader sees it.
//!
//! The rows differ along what the rule generalises over: how many questions one revision
//! answers, which of the published questions those are, the order the request names them in,
//! how many choices each answer selects and the order it names those in. The published
//! catalog the rows index into is discovered through `GetProfileTemplate`, so they follow a
//! revision of it; what that catalog SAYS is pinned by `super::published_profile_question_text`
//! and its structure by `super::published_profile_questions`.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization and the handlers all run as they do in production.

use serde_json::{json, Value};

use super::workload_harness::{member, minimal_profile, Client};

/// One revision, as this suite states it.
struct Revision {
    /// The case this row is reported as.
    case: &'static str,
    /// The questions the revision answers, by their position in the published template, in
    /// the order the request names them. Positions wrap, so a row stays valid however many
    /// questions the template publishes.
    questions: &'static [usize],
    /// How many choices each answer selects, bounded by the `MaxSelectedChoices` of the
    /// question it answers.
    choices: usize,
    /// Whether the request names those choices in the reverse of the order their question
    /// offers them, so the order the reply reports is observably the REQUEST's.
    reversed: bool,
}

/// The rows: the same profile, revised by requests that differ along the shape of the
/// revision itself.
const REVISIONS: &[Revision] = &[
    Revision {
        case: "one-question-one-choice",
        questions: &[3],
        choices: 1,
        reversed: false,
    },
    Revision {
        case: "one-question-several-choices-in-reverse",
        questions: &[3],
        choices: 3,
        reversed: true,
    },
    Revision {
        case: "several-questions-against-the-published-order",
        questions: &[3, 1, 0],
        choices: 2,
        reversed: false,
    },
    Revision {
        case: "every-published-question",
        questions: &[0, 1, 2, 3, 4],
        choices: 1,
        reversed: false,
    },
    Revision {
        case: "no-question-at-all",
        questions: &[],
        choices: 1,
        reversed: false,
    },
];

/// One member of a JSON object as a string, empty when the object carries none.
fn text(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The elements of one array member, empty when the object carries none.
fn list(value: &Value, name: &str) -> Vec<Value> {
    value
        .get(name)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `ChoiceId`s of the `SelectedChoiceIds` a row carries.
fn selected_of(question: &Value) -> Vec<String> {
    list(question, "SelectedChoiceIds")
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// The questions the published template asks, in the order it asks them — the only place a
/// client discovers a `QuestionId` or a `ChoiceId`.
async fn published_questions(client: &Client) -> Vec<Value> {
    let answer = client.get_profile_template().await;
    assert_eq!(
        answer.status, 200,
        "case \"template\": expected GetProfileTemplate 200, got {answer:?}"
    );
    let questions = answer
        .body
        .get("ProfileTemplate")
        .map(|template| list(template, "TemplateQuestions"))
        .unwrap_or_default();
    assert!(
        questions.len() >= 2,
        "case \"template\": the projection is only observable over several questions, got \
         {questions:?}"
    );
    questions
}

/// The `ProfileQuestions` a read of the profile `arn` reports.
async fn profile_questions(client: &Client, arn: &str, case: &str) -> Vec<Value> {
    let answer = client.get_profile(arn, None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected GetProfile 200, got {answer:?}"
    );
    answer
        .body
        .get("Profile")
        .map(|profile| list(profile, "ProfileQuestions"))
        .unwrap_or_default()
}

/// The `ProfileQuestions` the revision answered with, which is what the reply carries.
async fn revision_questions(client: &Client, arn: &str, case: &str, updates: &[Value]) -> Vec<Value> {
    let answer = client
        .update_profile(arn, json!({ "ProfileQuestions": updates }))
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected UpdateProfile 200, got {answer:?}"
    );
    answer
        .body
        .get("Profile")
        .map(|profile| list(profile, "ProfileQuestions"))
        .unwrap_or_default()
}

/// The row a READ projects for the published question `published`, answered by `selected`:
/// the answer beside the published text of the question it answers. The selection a read
/// reports is the set of choices in force, so it is stated in sorted order.
fn read_row(published: &Value, selected: &[String]) -> Value {
    let mut in_force = selected.to_vec();
    in_force.sort();
    in_force.dedup();
    json!({
        "QuestionId": published.get("QuestionId"),
        "SelectedChoiceIds": in_force,
        "QuestionTitle": published.get("QuestionTitle"),
        "QuestionDescription": published.get("QuestionDescription"),
        "QuestionChoices": published.get("QuestionChoices"),
        "MinSelectedChoices": published.get("MinSelectedChoices"),
        "MaxSelectedChoices": published.get("MaxSelectedChoices"),
    })
}

/// The `ProfileQuestionUpdate` the row `revision` sends for the published question
/// `published`: the LAST choices that question offers, as many as the row asks for and its
/// published `MaxSelectedChoices` admits, named in the row's own order.
fn update_for(published: &Value, revision: &Revision) -> Value {
    let maximum = usize::try_from(
        published
            .get("MaxSelectedChoices")
            .and_then(Value::as_i64)
            .unwrap_or(1),
    )
    .unwrap_or(1);
    let offered: Vec<String> = list(published, "QuestionChoices")
        .iter()
        .map(|choice| text(choice, "ChoiceId"))
        .collect();
    let wanted = revision.choices.min(maximum).min(offered.len());
    let mut selected: Vec<String> = offered
        .iter()
        .skip(offered.len() - wanted)
        .cloned()
        .collect();
    if revision.reversed {
        selected.reverse();
    }
    json!({
        "QuestionId": published.get("QuestionId"),
        "SelectedChoiceIds": selected,
    })
}

/// The rule, row by row: the revision's own answers first, then the rest of the profile's
/// answers as a read projects them — and a read afterwards projects them all.
#[tokio::test]
async fn a_revision_answers_with_its_answers_ahead_of_the_projected_questionnaire() {
    let client = Client::new();
    let published = published_questions(&client).await;

    for revision in REVISIONS {
        let created = client.create_profile(minimal_profile(revision.case)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected CreateProfile 200, got {created:?}",
            revision.case
        );
        let arn = member(&created, "ProfileArn").to_string();

        // What the profile answers before the revision, read off the profile itself rather
        // than assumed: the selection of a question the revision does not name is what the
        // reply reports for it.
        let before: Vec<(String, Vec<String>)> = profile_questions(&client, &arn, revision.case)
            .await
            .iter()
            .map(|question| (text(question, "QuestionId"), selected_of(question)))
            .collect();

        let updates: Vec<Value> = revision
            .questions
            .iter()
            .map(|index| update_for(&published[index % published.len()], revision))
            .collect();
        let named: Vec<String> = updates
            .iter()
            .map(|update| text(update, "QuestionId"))
            .collect();

        // What the revision answers with: its own answers, in the request's order and in
        // answer form, then the profile's other answers as a read projects them.
        let mut expected: Vec<Value> = updates.clone();
        for question in &published {
            let question_id = text(question, "QuestionId");
            if named.contains(&question_id) {
                continue;
            }
            if let Some((_, selected)) = before
                .iter()
                .find(|(answered_id, _)| answered_id == &question_id)
            {
                expected.push(read_row(question, selected));
            }
        }

        let answered = revision_questions(&client, &arn, revision.case, &updates).await;
        assert_eq!(
            answered, expected,
            "case {:?}: a revision answers with the answers it recorded ahead of the \
             questionnaire a read projects, got {answered:?}",
            revision.case
        );

        // …and a read of the revised profile projects every answer, the revision's own
        // included, beside the published text of the question it answers.
        let mut after: Vec<(String, Vec<String>)> = before.clone();
        for update in &updates {
            let question_id = text(update, "QuestionId");
            let selected = selected_of(update);
            match after
                .iter_mut()
                .find(|(answered_id, _)| answered_id == &question_id)
            {
                Some(entry) => entry.1 = selected,
                None => after.push((question_id, selected)),
            }
        }
        let projected: Vec<Value> = published
            .iter()
            .filter_map(|question| {
                let question_id = text(question, "QuestionId");
                after
                    .iter()
                    .find(|(answered_id, _)| answered_id == &question_id)
                    .map(|(_, selected)| read_row(question, selected))
            })
            .collect();
        let read = profile_questions(&client, &arn, revision.case).await;
        assert_eq!(
            read, projected,
            "case {:?}: a read of the revised profile projects every answer beside its \
             question's published text, got {read:?}",
            revision.case
        );
    }
}

/// The selection a revision answers with is the set of choices IN FORCE for the question,
/// read back out of the profile rather than echoed from the request: a request that names one
/// choice twice selects it once, so the reply reports it once and the read agrees.
#[tokio::test]
async fn a_revision_reports_each_choice_it_recorded_once() {
    let case = "choice-named-twice";
    let client = Client::new();
    let published = published_questions(&client).await;
    let created = client.create_profile(minimal_profile(case)).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected CreateProfile 200, got {created:?}"
    );
    let arn = member(&created, "ProfileArn").to_string();

    // Any published question answers this: the choice is named twice, which selects it once
    // whatever the question's bound on a selection.
    let question = &published[0];
    let choice_id = list(question, "QuestionChoices")
        .last()
        .map(|choice| text(choice, "ChoiceId"))
        .unwrap_or_default();
    let updates = vec![json!({
        "QuestionId": question.get("QuestionId"),
        "SelectedChoiceIds": [choice_id.clone(), choice_id.clone()],
    })];

    let answered = revision_questions(&client, &arn, case, &updates).await;
    let reported = answered.first().cloned().unwrap_or(Value::Null);
    assert_eq!(
        reported,
        json!({
            "QuestionId": question.get("QuestionId"),
            "SelectedChoiceIds": [choice_id.clone()],
        }),
        "case {case:?}: the revision answers with the choices in force for the question it \
         answered, got {answered:?}"
    );

    let read = profile_questions(&client, &arn, case).await;
    let question_id = text(question, "QuestionId");
    let row = read
        .iter()
        .find(|answered| text(answered, "QuestionId") == question_id)
        .unwrap_or_else(|| panic!("case {case:?}: the read must report the answer, got {read:?}"));
    assert_eq!(
        selected_of(row),
        vec![choice_id],
        "case {case:?}: the read must report the same selection, got {row:?}"
    );
}
