// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHICH profiles a listing reports, in WHAT order, and how the
//! instants a profile carries are rendered — the three rules a client that lists profiles
//! to pick one depends on. `super::profile_listing` pins the filters and the paging members
//! of `ListProfiles`; what this suite adds are the rules that span the create and the
//! listing:
//!
//! 1. SCOPE. A profile is built FROM the published profile template, so a `CreateProfile`
//!    that leaves a question that template asks for a choice of unanswered is a
//!    `400 ValidationException` and stores NOTHING: no later `ListProfiles` or `GetProfile`
//!    reports a profile for it. A create that answers every one of those questions is
//!    stored and reported.
//! 2. ORDER. `ListProfiles` reports the stored profiles most recently created FIRST, and
//!    `NextToken` resumes that same order however the pages cut it.
//! 3. INSTANTS AND VERSION. Every `CreatedAt`/`UpdatedAt` a profile read or a listing
//!    reports is a WHOLE epoch second, whatever precision the stored instant carries, and
//!    the listing and the read report the same value; the `ProfileVersion` both report is
//!    the dotted revision number the create answered.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the profile request builders live in
//! `super::workload_harness`; the listing walk lives in `super::profile_listing`.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::profile_listing::{arn_of, summaries, walk};
use super::workload_harness::{
    completed_answers, created_profile, every_required_answer, is_profile_version, member,
    minimal_profile, Client,
};

/// The ids of the questions the published profile template asks for a choice of
/// (`MinSelectedChoices` above zero), in the template's own order — the questions a create
/// has to answer. Read off `state::PROFILE_TEMPLATE_QUESTIONS`, the table
/// `GetProfileTemplate` serves and the only place a client discovers one.
fn required_question_ids() -> Vec<&'static str> {
    state::PROFILE_TEMPLATE_QUESTIONS
        .iter()
        .filter(|question| question.min_selected_choices > 0)
        .map(|question| question.question_id)
        .collect()
}

/// The ids of the questions that same table asks for NO choice of, which a create has
/// answered by selecting none of them.
fn optional_question_ids() -> Vec<&'static str> {
    state::PROFILE_TEMPLATE_QUESTIONS
        .iter()
        .filter(|question| question.min_selected_choices == 0)
        .map(|question| question.question_id)
        .collect()
}

/// An answer to `question_id` selecting the first choice that question offers, which is a
/// choice it offers whatever the template's revision.
fn answer_to(question_id: &str) -> Value {
    let question = state::profile_template_question(question_id)
        .expect("the ids under test are the published template's own");
    let selected: Vec<&str> = question
        .choices
        .iter()
        .take(1)
        .map(|choice| choice.choice_id)
        .collect();
    json!({ "QuestionId": question_id, "SelectedChoiceIds": selected })
}

/// A `CreateProfile` request answering exactly `answered`.
fn create_answering(name: &str, answered: &[&str]) -> Value {
    let mut request = minimal_profile(name);
    request["ProfileQuestions"] = Value::Array(answered.iter().map(|id| answer_to(id)).collect());
    request
}

/// Rule 1, the refusal. The rows differ along WHICH questions are left unanswered: all of
/// them, each required question answered on its own, each required question left out on its
/// own, and a request that answers only the questions the template asks no choice of — so
/// the rule is pinned over the whole set rather than over one recorded request.
#[tokio::test]
async fn a_create_that_leaves_a_template_question_unanswered_stores_nothing() {
    let required = required_question_ids();
    let mut rows: Vec<(String, Vec<&str>)> = vec![("answers-nothing".to_string(), Vec::new())];
    for question_id in &required {
        rows.push((format!("answers-only-{question_id}"), vec![*question_id]));
        rows.push((
            format!("answers-all-but-{question_id}"),
            required
                .iter()
                .copied()
                .filter(|other| other != question_id)
                .collect(),
        ));
    }
    for question_id in optional_question_ids() {
        rows.push((
            format!("answers-only-the-optional-{question_id}"),
            vec![question_id],
        ));
    }

    for (case, answered) in rows {
        // Whether the row leaves a question the template asks an answer of unanswered,
        // which is what the refusal is about.
        let answers_every_question = required
            .iter()
            .all(|question_id| answered.contains(question_id));
        if answers_every_question {
            continue;
        }

        // A store of its own, so what the refused create left behind is all there is to see.
        let client = Client::new();
        let answer = client
            .create_profile(create_answering("refused-profile", &answered))
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: a create that answers {answered:?} must be refused, got {answer:?}"
        );
        let expected_message = format!(
            "[Validation] All questions must be answered: [{}]",
            required.join(", ")
        );
        assert_eq!(
            member(&answer, "Message"),
            expected_message,
            "case {case:?}: expected Message {expected_message:?}, got {answer:?}"
        );
        assert_eq!(
            answer.body.get("Reason").and_then(Value::as_str),
            Some(""),
            "case {case:?}: the refusal states no modelled classification, got {answer:?}"
        );

        // Nothing was stored: neither the store itself nor any read reports a profile.
        assert!(
            client.store().lock().profiles.is_empty(),
            "case {case:?}: a refused create must store no profile"
        );
        let listed = client.list_profiles("").await;
        assert!(
            summaries(&listed, &case).is_empty(),
            "case {case:?}: a profile the create was refused for must not be listed, \
             got {listed:?}"
        );
        assert_eq!(
            member(&answer, "ProfileArn"),
            "",
            "case {case:?}: a refused create mints no ARN, got {answer:?}"
        );
    }
}

/// Rule 1, the accepted half: a create that answers every question the template asks for a
/// choice of is stored and reported. The rows differ along whether the request also answers
/// the questions the template asks no choice of, and along how many choices it selects.
#[tokio::test]
async fn a_create_answering_every_question_the_template_asks_is_listed() {
    let required = required_question_ids();
    let mut with_the_optional: Vec<&str> = required.clone();
    with_the_optional.extend(optional_question_ids());

    let rows: Vec<(&str, Value)> = vec![
        ("the-questions-it-asks-a-choice-of", every_required_answer()),
        (
            "those-and-the-ones-it-asks-no-choice-of",
            Value::Array(with_the_optional.iter().map(|id| answer_to(id)).collect()),
        ),
        (
            "every-choice-the-first-question-offers-selected",
            completed_answers(&json!([{
                "QuestionId": required
                    .first()
                    .copied()
                    .expect("the template asks at least one question"),
                "SelectedChoiceIds": state::profile_template_question(
                    required.first().copied().expect("as above"),
                )
                .expect("a published question")
                .choices
                .iter()
                .map(|choice| choice.choice_id)
                .collect::<Vec<&str>>(),
            }])),
        ),
    ];

    for (case, questions) in rows {
        let client = Client::new();
        let mut request = minimal_profile(&format!("accepted-{case}"));
        request["ProfileQuestions"] = questions;
        let answer = client.create_profile(request).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a create answering every question must be served, got {answer:?}"
        );
        let arn = member(&answer, "ProfileArn").to_string();
        let version = member(&answer, "ProfileVersion").to_string();
        assert!(
            is_profile_version(&version),
            "case {case:?}: the create must answer the dotted revision number, got {version:?}"
        );

        let listed = walk(&client, case, None, "").await;
        assert_eq!(
            listed.iter().map(arn_of).collect::<Vec<String>>(),
            vec![arn.clone()],
            "case {case:?}: the stored profile must be the one the list reports"
        );
        assert_eq!(
            listed
                .first()
                .and_then(|summary| summary.get("ProfileVersion"))
                .and_then(Value::as_str),
            Some(version.as_str()),
            "case {case:?}: the summary must report the version the create answered, \
             got {listed:?}"
        );
        let fetched = client.get_profile(&arn, None).await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: the created profile must read back, got {fetched:?}"
        );
        // The version the create answered is a version a read RESOLVES at: a caller that
        // stores it and sends it back reads the profile it named.
        let at_version = client.get_profile(&arn, Some(&version)).await;
        assert_eq!(
            at_version.status, 200,
            "case {case:?}: a read at the version the create answered must resolve, \
             got {at_version:?}"
        );
    }
}

/// Rule 2. The rows are the store sizes a listing can report, crossed with the page sizes
/// it can be cut into and with a profile deleted from the head, the middle and the tail —
/// the order is the creation order reversed in every one of them.
#[tokio::test]
async fn the_list_reports_the_most_recently_created_profile_first() {
    for count in [1usize, 2, 3, 5] {
        let client = Client::new();
        let mut created: Vec<String> = Vec::new();
        for index in 0..count {
            let (arn, _) = created_profile(&client, &format!("order-{count}-{index:03}")).await;
            created.push(arn);
        }
        let expected: Vec<String> = created.iter().rev().cloned().collect();

        for page_size in [None, Some(1), Some(2), Some(50)] {
            let case = format!("{count}-profiles/page-{page_size:?}");
            let walked: Vec<String> = walk(&client, &case, page_size, "")
                .await
                .iter()
                .map(arn_of)
                .collect();
            assert_eq!(
                walked, expected,
                "case {case:?}: the list must report the most recently created profile first"
            );
        }

        // The head of the first page is the profile created LAST, which is what a client
        // that lists to pick the profile it has just created reads.
        let head = client.list_profiles("MaxResults=1").await;
        let case = format!("{count}-profiles/head");
        assert_eq!(
            summaries(&head, &case).iter().map(arn_of).collect::<Vec<String>>(),
            vec![created
                .last()
                .cloned()
                .expect("each row creates at least one profile")],
            "case {case:?}: the first page must start at the most recently created profile"
        );

        // A deleted profile leaves the order of the rest alone, wherever it sat.
        for position in [0usize, count / 2, count - 1] {
            let client = Client::new();
            let mut remaining: Vec<String> = Vec::new();
            for index in 0..count {
                let (arn, _) =
                    created_profile(&client, &format!("deleted-{count}-{position}-{index:03}"))
                        .await;
                remaining.push(arn);
            }
            let dropped = remaining.remove(position);
            let deleted = client
                .delete_profile(&dropped, &format!("tok-delete-{count}-{position}"))
                .await;
            assert_eq!(
                deleted.status, 200,
                "case {count}/{position}: expected DeleteProfile 200, got {deleted:?}"
            );
            let expected: Vec<String> = remaining.iter().rev().cloned().collect();
            for page_size in [None, Some(1)] {
                let case = format!("{count}-profiles/deleted-{position}/page-{page_size:?}");
                let walked: Vec<String> = walk(&client, &case, page_size, "")
                    .await
                    .iter()
                    .map(arn_of)
                    .collect();
                assert_eq!(
                    walked, expected,
                    "case {case:?}: a delete must leave the order of the rest where it was"
                );
            }
        }
    }
}

/// Rule 3. The rows are the sub-second offsets a stored instant can carry — none, the
/// smallest there is, half a second and the largest below the next second — plus the
/// instant the clock itself hands a create: every one of them is reported as the whole
/// epoch second it falls in, by the listing and by the read alike.
#[tokio::test]
async fn every_instant_a_profile_reports_is_a_whole_epoch_second() {
    /// The epoch second every seeded row's instants fall in.
    const SECONDS: u64 = 1_700_000_000;

    let client = Client::new();
    let (clock_arn, _) = created_profile(&client, "instants-from-the-clock").await;

    // (case, the nanoseconds past SECONDS the stored instants carry)
    let rows: Vec<(&str, u32)> = vec![
        ("a-whole-second", 0),
        ("one-nanosecond-past-a-second", 1),
        ("half-a-second", 500_000_000),
        ("one-nanosecond-short-of-the-next-second", 999_999_999),
    ];

    let mut seeded: Vec<(&str, String)> = Vec::new();
    for (case, nanos) in rows {
        let (arn, _) = created_profile(&client, &format!("instants-{case}")).await;
        // Only the SEED reaches state directly: the rendering under test is the handler's.
        {
            let state = client.store();
            let mut store = state.lock();
            let profile = store
                .profiles
                .get_mut(&arn)
                .expect("the profile under test is stored");
            let at = SystemTime::UNIX_EPOCH + Duration::new(SECONDS, nanos);
            profile.created_at = at;
            profile.updated_at = at;
        }
        seeded.push((case, arn));
    }

    let listed = walk(&client, "instants", None, "").await;
    for (case, arn) in &seeded {
        let summary = listed
            .iter()
            .find(|summary| &arn_of(summary) == arn)
            .unwrap_or_else(|| panic!("case {case:?}: the list must report {arn:?}"));
        let profile = client
            .get_profile(arn, None)
            .await
            .body
            .get("Profile")
            .cloned()
            .unwrap_or(Value::Null);
        for name in ["CreatedAt", "UpdatedAt"] {
            let reported = summary.get(name).and_then(Value::as_f64).unwrap_or_else(|| {
                panic!("case {case:?}: a summary must report {name}, got {summary:?}")
            });
            assert_eq!(
                reported,
                SECONDS as f64,
                "case {case:?}: {name} must be the whole epoch second the instant falls in, \
                 got {reported}"
            );
            assert_eq!(
                profile.get(name),
                summary.get(name),
                "case {case:?}: the read and the listing must report the same {name}, \
                 got {profile:?} and {summary:?}"
            );
        }
    }

    // The instant the clock itself handed the create is reported the same way: a whole
    // second, with nothing of a fraction left in it.
    let from_the_clock = listed
        .iter()
        .find(|summary| arn_of(summary) == clock_arn)
        .unwrap_or_else(|| panic!("the list must report {clock_arn:?}"));
    for name in ["CreatedAt", "UpdatedAt"] {
        let reported = from_the_clock
            .get(name)
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("a summary must report {name}, got {from_the_clock:?}"));
        assert_eq!(
            reported.fract(),
            0.0,
            "case \"from-the-clock\": {name} must carry no fraction of a second, got {reported}"
        );
    }
}
