// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ORDER a profile reports its answers in.
//!
//! The rule, pinned over a table of request orderings rather than one recorded request: a
//! profile's answers are answers TO the ONE profile template this service publishes, so
//! every read of a profile reports them in that template's own order — the order
//! `GetProfileTemplate` lists its questions in — whatever order the request supplied them
//! in, and however their `QuestionId`s sort. Two consequences a client depends on and this
//! suite asserts:
//!
//! 1. the question a profile reports at a position is the question the published template
//!    asks at that position, so a client that reads `ProfileQuestions` positionally, or
//!    renders the n-th answer beside the n-th question of the template it fetched, sees
//!    each selection against the question it answers;
//! 2. every member that describes the question — its title, description, choice catalog
//!    and selection bounds — is the published row of the question that entry answers, not
//!    of the question that happened to sit at that position in the request.
//!
//! The operation that REVISES a profile answers with the answers it recorded instead, in the
//! request's own order (`super::profile_revision_answer_projection`), and the read of the
//! profile it leaves behind is in the published order like every other read.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client is the shared `super::workload_harness`.

use serde_json::{json, Value};

use super::profile_lifecycle::{created, profile_of};
use super::workload_harness::{Client, PROFILE_DESCRIPTION};

fn str_member(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn array_member(value: &Value, name: &str) -> Vec<Value> {
    value
        .get(name)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The questions the published template asks, in the template's own order, as
/// `GetProfileTemplate` reports them — the only place a client discovers either a
/// `QuestionId` or a `ChoiceId`, so the expected order is read from there rather than
/// restated here.
async fn published_questions(client: &Client) -> Vec<Value> {
    let answer = client.get_profile_template().await;
    assert_eq!(
        answer.status, 200,
        "case \"published\": expected GetProfileTemplate 200, got {answer:?}"
    );
    let questions = answer
        .body
        .get("ProfileTemplate")
        .map(|template| array_member(template, "TemplateQuestions"))
        .unwrap_or_default();
    assert!(
        questions.len() >= 2,
        "case \"published\": an order is only observable over several questions, got \
         {questions:?}"
    );
    questions
}

/// The `QuestionId`s of `questions`, in the order they are carried.
fn question_ids(questions: &[Value]) -> Vec<String> {
    questions
        .iter()
        .map(|question| str_member(question, "QuestionId"))
        .collect()
}

/// An answer to every published question, each selecting the first choice that question
/// offers: one choice satisfies every published question's bounds, because each asks for
/// at most one more than none and offers at least one.
fn one_choice_each(published: &[Value]) -> Vec<Value> {
    published
        .iter()
        .map(|question| {
            let choices = array_member(question, "QuestionChoices");
            let first = choices
                .first()
                .map(|choice| str_member(choice, "ChoiceId"))
                .unwrap_or_default();
            json!({
                "QuestionId": str_member(question, "QuestionId"),
                "SelectedChoiceIds": [first],
            })
        })
        .collect()
}

/// The `ProfileQuestions` a request carries, as this row orders them.
type Ordering = fn(&[Value]) -> Vec<Value>;

fn as_published(entries: &[Value]) -> Vec<Value> {
    entries.to_vec()
}

fn reversed(entries: &[Value]) -> Vec<Value> {
    let mut ordered = entries.to_vec();
    ordered.reverse();
    ordered
}

fn rotated(entries: &[Value]) -> Vec<Value> {
    let mut ordered = entries.to_vec();
    ordered.rotate_left(1);
    ordered
}

/// The order a store keyed by `QuestionId` would enumerate the answers in — the one order
/// a client must not be served instead of the template's.
fn by_question_id(entries: &[Value]) -> Vec<Value> {
    let mut ordered = entries.to_vec();
    ordered.sort_by_key(|entry| str_member(entry, "QuestionId"));
    ordered
}

fn by_question_id_descending(entries: &[Value]) -> Vec<Value> {
    let mut ordered = by_question_id(entries);
    ordered.reverse();
    ordered
}

/// The rows: the SAME answers, supplied in a different order by each row. They differ
/// along the only thing the rule generalises over — the order the request lists its
/// answers in — including the two orders a naive reader would report instead (the
/// request's own, and the questions' identifiers').
const ORDERINGS: &[(&str, Ordering)] = &[
    ("template-order", as_published as Ordering),
    ("reversed", reversed as Ordering),
    ("rotated-by-one", rotated as Ordering),
    ("question-id-ascending", by_question_id as Ordering),
    ("question-id-descending", by_question_id_descending as Ordering),
];

/// The profile a create with `questions` minted, read back through `GetProfile`.
async fn profile_created_with(client: &Client, case: &str, questions: &[Value]) -> (String, Value) {
    // `ProfileName` is @length(3, 100), so the case's own short label names it.
    let answer = client
        .create_profile(json!({
            "ProfileName": format!("order-{case}"),
            "ProfileDescription": PROFILE_DESCRIPTION,
            "ProfileQuestions": questions,
            "ClientRequestToken": format!("tok-order-{case}"),
        }))
        .await;
    let (arn, _version) = created(&answer, case);

    let read = client.get_profile(&arn, None).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected GetProfile 200, got {read:?}"
    );
    (arn, profile_of(&read))
}

/// Rule 1: a profile reports its answers in the published template's order, whatever order
/// the request supplied them in.
#[tokio::test]
async fn a_profile_reports_its_answers_in_the_published_template_order() {
    let client = Client::new();
    let published = published_questions(&client).await;
    let expected = question_ids(&published);
    let entries = one_choice_each(&published);

    for (case, order) in ORDERINGS {
        let supplied = order(&entries);
        let (_arn, profile) = profile_created_with(&client, case, &supplied).await;
        let reported = array_member(&profile, "ProfileQuestions");

        assert_eq!(
            question_ids(&reported),
            expected,
            "case {case:?}: the answers must be reported in the published template's order, \
             got {reported:?}"
        );
    }
}

/// Rule 1, over a SUBSET: a profile that answers only some of the published questions
/// reports those in the template's order too — the order is the template's, not a dense
/// index into it.
#[tokio::test]
async fn a_partly_answered_profile_keeps_the_published_order() {
    let client = Client::new();
    let published = published_questions(&client).await;
    let entries = one_choice_each(&published);

    // Every question the template asks for a choice of has to be answered, so the subsets
    // a create can leave out are the ones that ask for none.
    let optional: Vec<String> = published
        .iter()
        .filter(|question| {
            question
                .get("MinSelectedChoices")
                .and_then(Value::as_u64)
                .unwrap_or_default()
                == 0
        })
        .map(|question| str_member(question, "QuestionId"))
        .collect();
    if optional.is_empty() {
        return;
    }

    for dropped in &optional {
        let case = format!("without-{dropped}");
        let supplied: Vec<Value> = reversed(&entries)
            .into_iter()
            .filter(|entry| &str_member(entry, "QuestionId") != dropped)
            .collect();
        let expected: Vec<String> = question_ids(&published)
            .into_iter()
            .filter(|question_id| question_id != dropped)
            .collect();

        let (_arn, profile) = profile_created_with(&client, &case, &supplied).await;
        let reported = array_member(&profile, "ProfileQuestions");
        assert_eq!(
            question_ids(&reported),
            expected,
            "case {case:?}: the answers it does record must stay in the published order, got \
             {reported:?}"
        );
    }
}

/// Rule 2: each reported entry carries the selection stored for THAT question beside that
/// question's published text, so nothing lands against the wrong `QuestionId`.
#[tokio::test]
async fn every_reported_answer_sits_against_its_own_question() {
    let client = Client::new();
    let published = published_questions(&client).await;
    let entries = one_choice_each(&published);

    for (case, order) in ORDERINGS {
        let supplied = order(&entries);
        let (_arn, profile) = profile_created_with(&client, case, &supplied).await;

        for reported in array_member(&profile, "ProfileQuestions") {
            let question_id = str_member(&reported, "QuestionId");
            let case = format!("{case}/{question_id}");
            let published_row = published
                .iter()
                .find(|question| str_member(question, "QuestionId") == question_id)
                .cloned()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: a profile answers a question the template asks, got \
                         {reported:?}"
                    )
                });
            let sent = supplied
                .iter()
                .find(|entry| str_member(entry, "QuestionId") == question_id)
                .cloned()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the profile must report only what the request \
                         answered, got {reported:?}"
                    )
                });

            assert_eq!(
                reported,
                json!({
                    "QuestionId": question_id,
                    "SelectedChoiceIds": sent.get("SelectedChoiceIds"),
                    "QuestionTitle": published_row.get("QuestionTitle"),
                    "QuestionDescription": published_row.get("QuestionDescription"),
                    "QuestionChoices": published_row.get("QuestionChoices"),
                    "MinSelectedChoices": published_row.get("MinSelectedChoices"),
                    "MaxSelectedChoices": published_row.get("MaxSelectedChoices"),
                }),
                "case {case:?}: the selection must be reported against its own question's \
                 published text, got {reported:?}"
            );
        }
    }
}

/// Rule 1, on the other operation that reports a `Profile`: a revision ANSWERS with what it
/// recorded — the questions it answered, in the order the request answered them, each
/// carrying the question and its selection and none of the published text — while a READ of
/// the revised profile reports those same selections in the published template's order.
#[tokio::test]
async fn a_revision_answers_with_its_answers_and_reads_back_in_the_published_order() {
    let client = Client::new();
    let published = published_questions(&client).await;
    let expected = question_ids(&published);
    let entries = one_choice_each(&published);

    let case = "revised";
    let (arn, _profile) = profile_created_with(&client, case, &as_published(&entries)).await;

    // The updates name the same questions in the reverse order, each selecting the LAST
    // choice its question offers, so the revision records a different answer to every one
    // of them.
    let updates: Vec<Value> = reversed(&published)
        .iter()
        .map(|question| {
            let choices = array_member(question, "QuestionChoices");
            let last = choices
                .last()
                .map(|choice| str_member(choice, "ChoiceId"))
                .unwrap_or_default();
            json!({
                "QuestionId": str_member(question, "QuestionId"),
                "SelectedChoiceIds": [last],
            })
        })
        .collect();

    let answer = client
        .update_profile(&arn, json!({ "ProfileQuestions": updates }))
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected UpdateProfile 200, got {answer:?}"
    );
    let reported = array_member(&profile_of(&answer), "ProfileQuestions");
    assert_eq!(
        reported, updates,
        "case {case:?}: a revision must answer with the answers it recorded, in the order the \
         request answered them and carrying nothing but each question and its selection, got \
         {reported:?}"
    );

    let read = client.get_profile(&arn, None).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected GetProfile 200, got {read:?}"
    );
    let read_back = array_member(&profile_of(&read), "ProfileQuestions");
    assert_eq!(
        question_ids(&read_back),
        expected,
        "case {case:?}: a read of the revised profile must report the answers in the \
         published template's order, got {read_back:?}"
    );
    for answered in &read_back {
        let question_id = str_member(answered, "QuestionId");
        let recorded = updates
            .iter()
            .find(|update| str_member(update, "QuestionId") == question_id)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the read must report only what the revision answered")
            });
        assert_eq!(
            answered.get("SelectedChoiceIds"),
            recorded.get("SelectedChoiceIds"),
            "case {case:?}/{question_id}: the read must report the selection the revision \
             recorded, got {answered:?}"
        );
    }
}
