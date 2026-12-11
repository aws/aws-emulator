// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for how this service refuses a value it MATCHED against a catalog
//! it holds — the pillars a lens defines, the choices a profile question offers — and for
//! the refusals a read of a workload's Trusted Advisor checks answers.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one recorded request:
//!
//! 1. A body member carrying pillar ids of the lens under review that the lens does not
//!    define, or a choice id the question it addresses does not offer, is refused with the
//!    class sentence in `Message` and ONE `Fields` entry naming that member, stating that it
//!    holds invalid values of that kind and listing the ones the lens — or the question —
//!    DOES define: the catalog a caller repairs the request from, which no other part of the
//!    refusal carries. Nothing of the request is echoed back.
//! 2. A `SelectedChoiceIds` entry the profile question it answers does not offer is refused
//!    naming THAT choice — the one value to drop — with `Reason` carried holding no value
//!    and no per-member finding.
//! 3. A read of a workload's Trusted Advisor checks states an identifier of the best
//!    practice it is about that the lens's content does not define as a whole-request
//!    sentence naming the MEMBER it arrived in, with `Reason` carried holding no value and
//!    no per-member finding — and the `ChoiceId`, which is what such a read is about, is
//!    resolved before the pillar and the question that locate it.
//! 4. A read of a workload's Trusted Advisor checks is refused while that workload's
//!    integration with Trusted Advisor is not activated, and that precondition is answered
//!    BEFORE the best practice the request names is judged, so a caller is not sent to fix
//!    identifiers that are not what failed.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, the boundary walk and the handlers all run as they do in production.
//! The HTTP client and the resource builders are the shared `super::workload_harness`.

use serde_json::{json, Value};

use super::workload_harness::{
    created_id, created_profile, encode_path_segment, minimal_create, official_lens_arn,
    review_template, template_choice, template_question, Answer, Client,
};

/// The alias of the AWS Well-Architected Framework lens.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// The Region the shared harness signs its requests for.
const REGION: &str = "us-west-2";

/// The `PillarId` of each pillar of that lens, in the order the framework presents them —
/// which is the order a refusal lists the lens's own pillars in. Spelled out here rather
/// than read back out of the code under test (`super::official_lens_catalog` pins the
/// catalog itself).
const FRAMEWORK_PILLARS: [&str; 6] = [
    "operationalExcellence",
    "security",
    "reliability",
    "performance",
    "costOptimization",
    "sustainability",
];

/// The `Message` of a refusal whose findings are all in `Fields`: the class of the failure,
/// with no variable part.
const FIELDS_FAILED: &str = "[Validation] The validation of one or more fields has failed.";

/// The `ValidationExceptionReason` a field validation is classified under, from
/// `smithy_query(query="shape", shape="ValidationExceptionReason")`.
const REASON_FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// One best practice of the framework lens, for a request that has to be well formed
/// everywhere except where its row is wrong: the pillar, the question that pillar asks and
/// the choice that question offers.
const BEST_PRACTICE: (&str, &str, &str) = (
    "security",
    "securely-operate",
    "sec_securely_operate_aws_account",
);

/// `UpdateLensReview`: `PATCH /workloads/{WorkloadId}/lensReviews/{LensAlias}`.
async fn update_lens_review(client: &Client, workload_id: &str, body: Value) -> Answer {
    client
        .send(
            "PATCH",
            &format!("/workloads/{workload_id}/lensReviews/{FRAMEWORK_LENS}"),
            Some(body),
        )
        .await
}

/// `ListCheckDetails`: `POST /workloads/{WorkloadId}/checks` — every member but the workload
/// id travels in the body.
async fn list_check_details(client: &Client, workload_id: &str, body: Value) -> Answer {
    client
        .send(
            "POST",
            &format!("/workloads/{workload_id}/checks"),
            Some(body),
        )
        .await
}

/// `ListCheckSummaries`: `POST /workloads/{WorkloadId}/checkSummaries`.
async fn list_check_summaries(client: &Client, workload_id: &str, body: Value) -> Answer {
    client
        .send(
            "POST",
            &format!("/workloads/{workload_id}/checkSummaries"),
            Some(body),
        )
        .await
}

/// A `ListCheckDetails` / `ListCheckSummaries` body naming one best practice of the
/// framework lens.
fn best_practice(pillar_id: &str, question_id: &str, choice_id: &str) -> Value {
    json!({
        "LensArn": official_lens_arn(REGION, FRAMEWORK_LENS),
        "PillarId": pillar_id,
        "QuestionId": question_id,
        "ChoiceId": choice_id,
    })
}

/// A workload reviewing the framework lens, with its Trusted Advisor integration left where
/// `integration` puts it (unset when none is given, which the service defaults to
/// `DISABLED`).
async fn workload(client: &Client, name: &str, integration: Option<&str>) -> String {
    let mut body = minimal_create(name, &format!("tok-{name}"));
    if let Some(status) = integration {
        body["DiscoveryConfig"] = json!({ "TrustedAdvisorIntegrationStatus": status });
    }
    created_id(&client.create(body).await, name)
}

/// Assert the shared facts of a refusal and hand back its body.
fn refused(answer: &Answer, case: &str) -> Value {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {answer:?}"
    );
    assert_eq!(
        answer.error_code, "ValidationException",
        "case {case:?}: expected ValidationException, got {answer:?}"
    );
    answer.body.clone()
}

/// Rule 1: every member that names pillars OF THE LENS UNDER REVIEW is refused the same
/// way, naming the member and handing back the lens's own pillar ids.
///
/// Rows cross the member carrying the ids — the notes a workload's lens review records per
/// pillar and the same member on a review template's lens review — with the ids sent: one
/// the lens does not define, one that only differs in case from one it does, one beside a
/// pillar it does define, and two bad ones at once.
#[tokio::test]
async fn a_pillar_the_lens_does_not_define_hands_back_the_lenses_pillars() {
    let client = Client::new();
    let workload_id = workload(&client, "pillar-catalog", Some("ENABLED")).await;
    let template_arn = review_template(&client, "pillar-catalog", &[FRAMEWORK_LENS]).await;
    let detail = format!(
        "contains one or more invalid pillar IDs. Valid pillar IDs are: [{}].",
        FRAMEWORK_PILLARS.join(", ")
    );

    for sent in [
        json!({ "notAPillar": "x" }),
        json!({ "Security": "x" }),
        json!({ "security": "ok", "notAPillar": "x" }),
        json!({ "notAPillar": "x", "stillNotAPillar": "y" }),
    ] {
        for (case, answer) in [
            (
                "UpdateLensReview$PillarNotes",
                update_lens_review(&client, &workload_id, json!({ "PillarNotes": sent })).await,
            ),
            (
                "UpdateReviewTemplateLensReview$PillarNotes",
                client
                    .update_review_template_lens_review(
                        &template_arn,
                        FRAMEWORK_LENS,
                        json!({ "PillarNotes": sent }),
                    )
                    .await,
            ),
        ] {
            let case = format!("{case} {sent}");
            let body = refused(&answer, &case);
            assert_eq!(
                body.get("Message").and_then(Value::as_str),
                Some(FIELDS_FAILED),
                "case {case:?}: Message states the class of the failure, got {body:?}"
            );
            assert_eq!(
                body.get("Reason").and_then(Value::as_str),
                Some(REASON_FIELD_VALIDATION_FAILED),
                "case {case:?}: a refused member value is a field validation, got {body:?}"
            );
            assert_eq!(
                body.get("Fields"),
                Some(&json!([{
                    "Name": "PillarNotes",
                    "Message": format!("PillarNotes {detail}"),
                }])),
                "case {case:?}: the finding must name the member and the lens's pillars, got \
                 {body:?}"
            );
        }
    }

    // A pillar the lens DOES define is accepted, so the refusals above are about the value.
    for pillar_id in FRAMEWORK_PILLARS {
        let answer = update_lens_review(
            &client,
            &workload_id,
            json!({ "PillarNotes": { pillar_id: "a note" } }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {pillar_id:?}: a pillar of the lens must be accepted, got {answer:?}"
        );
    }
}

/// Rule 3: a read of a workload's Trusted Advisor checks states an identifier of the best
/// practice the lens's content does not define as the fixed sentence naming the MEMBER it
/// arrived in — no catalog, no echo of the value, no per-member finding and no
/// classification — and the `ChoiceId` is resolved before the pillar and the question that
/// locate it, so a request that gets the choice wrong is told about the choice however wrong
/// the rest of the path is.
///
/// Rows cross both views of those checks with the member at fault and the kind of value
/// sent: a choice no question offers, a choice of another question, one differing only in
/// case, a choice named beside a question the lens does not ask at all, a pillar the lens
/// does not define, a pillar differing only in case, a question of another pillar, and a
/// question the lens does not ask beside a choice it does define.
#[tokio::test]
async fn an_identifier_the_lens_does_not_define_names_the_member_it_arrived_in() {
    let client = Client::new();
    let workload_id = workload(&client, "best-practice-path", Some("ENABLED")).await;
    let (pillar, question, choice) = BEST_PRACTICE;

    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "choice-no-question-offers",
            best_practice(pillar, question, "sec-01-bp-99"),
            "ChoiceId",
        ),
        (
            "choice-of-another-question",
            best_practice(pillar, question, "sec_permissions_analyze_cross_account"),
            "ChoiceId",
        ),
        (
            "choice-differing-only-in-case",
            best_practice(pillar, question, &choice.to_uppercase()),
            "ChoiceId",
        ),
        (
            // The ChoiceId comes first, so an unresolvable question does not hide a choice
            // that names nothing: the caller is told which choice to fix.
            "choice-and-question-the-lens-does-not-define",
            best_practice(pillar, "sec-99", "sec-99-bp-01"),
            "ChoiceId",
        ),
        (
            "pillar-the-lens-does-not-define",
            best_practice("notAPillar", question, choice),
            "PillarId",
        ),
        (
            "pillar-differing-only-in-case",
            best_practice("Security", question, choice),
            "PillarId",
        ),
        (
            "question-of-another-pillar",
            best_practice("reliability", question, choice),
            "QuestionId",
        ),
        (
            "question-the-lens-does-not-ask",
            best_practice(pillar, "sec-99", choice),
            "QuestionId",
        ),
    ];

    for (row, request, member) in &rows {
        for (view, answer) in [
            (
                "ListCheckDetails",
                list_check_details(&client, &workload_id, request.clone()).await,
            ),
            (
                "ListCheckSummaries",
                list_check_summaries(&client, &workload_id, request.clone()).await,
            ),
        ] {
            let case = format!("{row}/{view}");
            let body = refused(&answer, &case);
            assert_eq!(
                body.get("Message").and_then(Value::as_str),
                Some(format!("[Validation] Provided {member} does not exist.").as_str()),
                "case {case:?}: the refusal must name the member that resolves to nothing, \
                 got {body:?}"
            );
            assert_eq!(
                body.get("Reason").and_then(Value::as_str),
                Some(""),
                "case {case:?}: no modelled reason classifies this refusal, got {body:?}"
            );
            assert_eq!(
                body.get("Fields"),
                None,
                "case {case:?}: the refusal states the request's sentence, not a per-member \
                 finding, got {body:?}"
            );
        }
    }

    // The best practice the lens DOES define is served by both views, so every refusal above
    // is about the identifier and not about the read.
    for (view, answer) in [
        (
            "ListCheckDetails",
            list_check_details(&client, &workload_id, best_practice(pillar, question, choice))
                .await,
        ),
        (
            "ListCheckSummaries",
            list_check_summaries(&client, &workload_id, best_practice(pillar, question, choice))
                .await,
        ),
    ] {
        assert_eq!(
            answer.status, 200,
            "case \"defined-best-practice\"/{view}: the read must be served, got {answer:?}"
        );
    }
}

/// Rule 2: a profile records answers to the questions the published profile template asks,
/// so a `SelectedChoiceIds` entry that question does not offer is refused naming that one
/// choice.
///
/// Rows cross both operations that record a profile's answers with the choice sent: one no
/// question offers, a choice of ANOTHER published question, and one differing only in case
/// from a choice the question does offer.
#[tokio::test]
async fn a_choice_the_profile_question_does_not_offer_names_that_choice() {
    let client = Client::new();
    let (profile_arn, _version) = created_profile(&client, "choice-catalog").await;
    let question_id = template_question(0);

    for sent in [
        "not-a-choice".to_string(),
        template_choice(1, 0).to_string(),
        template_choice(0, 0).to_uppercase(),
    ] {
        let questions = json!([{ "QuestionId": question_id, "SelectedChoiceIds": [sent] }]);
        for (case, answer) in [
            (
                "CreateProfile",
                client
                    .create_profile(json!({
                        "ProfileName": format!("refused-{sent}"),
                        "ProfileDescription": "a profile the service cannot record",
                        "ProfileQuestions": questions,
                        "ClientRequestToken": format!("tok-refused-{sent}"),
                    }))
                    .await,
            ),
            (
                "UpdateProfile",
                client
                    .update_profile(&profile_arn, json!({ "ProfileQuestions": questions }))
                    .await,
            ),
        ] {
            let case = format!("{case} {sent:?}");
            let body = refused(&answer, &case);
            assert_eq!(
                body.get("Message").and_then(Value::as_str),
                Some(format!("[Validation] Invalid selectedChoiceId '{sent}' provided.").as_str()),
                "case {case:?}: the refusal must name the choice it could not record, got \
                 {body:?}"
            );
            assert_eq!(
                body.get("Reason").and_then(Value::as_str),
                Some(""),
                "case {case:?}: no modelled reason classifies this refusal, got {body:?}"
            );
            assert_eq!(
                body.get("Fields"),
                None,
                "case {case:?}: the refusal is about one value, not a member, got {body:?}"
            );
        }
    }

    // Every choice the question DOES offer is recorded, so the refusals above are about the
    // value: each one reads back out of the stored profile.
    let offered = json!([{
        "QuestionId": question_id,
        "SelectedChoiceIds": [template_choice(0, 0), template_choice(0, 1)],
    }]);
    let accepted = client
        .update_profile(&profile_arn, json!({ "ProfileQuestions": offered }))
        .await;
    assert_eq!(
        accepted.status, 200,
        "case \"offered-choices\": choices the question offers must be recorded, got {accepted:?}"
    );
}

/// Rule 4: while a workload's Trusted Advisor integration is not activated, both reads of
/// its checks are refused on that precondition — and that refusal comes FIRST, so a request
/// that also names a pillar, a question or a choice the lens does not define is still told
/// about the precondition rather than about the identifier.
///
/// Rows cross both views with what else the request gets wrong: nothing, the pillar, the
/// question and the choice.
#[tokio::test]
async fn a_workload_without_the_integration_is_refused_before_its_request_is_judged() {
    let client = Client::new();
    let off = workload(&client, "ta-off", None).await;
    let on = workload(&client, "ta-on", Some("ENABLED")).await;
    let expected = "[Validation] Trusted advisor is not enabled for this workload.";

    let rows = [
        ("well-formed", best_practice(BEST_PRACTICE.0, BEST_PRACTICE.1, BEST_PRACTICE.2)),
        ("unknown-pillar", best_practice("notAPillar", BEST_PRACTICE.1, BEST_PRACTICE.2)),
        ("unknown-question", best_practice(BEST_PRACTICE.0, "sec-99", BEST_PRACTICE.2)),
        ("unknown-choice", best_practice(BEST_PRACTICE.0, BEST_PRACTICE.1, "sec-01-bp-99")),
    ];

    for (row, request) in &rows {
        for (view, answer) in [
            (
                "ListCheckDetails",
                list_check_details(&client, &off, request.clone()).await,
            ),
            (
                "ListCheckSummaries",
                list_check_summaries(&client, &off, request.clone()).await,
            ),
        ] {
            let case = format!("{row}/{view}");
            let body = refused(&answer, &case);
            assert_eq!(
                body.get("Message").and_then(Value::as_str),
                Some(expected),
                "case {case:?}: the precondition must be reported first, got {body:?}"
            );
            assert_eq!(
                body.get("Reason").and_then(Value::as_str),
                Some(""),
                "case {case:?}: no modelled reason classifies this refusal, got {body:?}"
            );
            assert_eq!(
                body.get("Fields"),
                None,
                "case {case:?}: no member of the request failed, got {body:?}"
            );
        }
    }

    // With the integration activated the same requests are judged on their own merits: the
    // well-formed one is served, and each wrong identifier is refused about THAT identifier
    // rather than about the precondition.
    for (row, request) in &rows {
        let answer = list_check_details(&client, &on, request.clone()).await;
        if *row == "well-formed" {
            assert_eq!(
                answer.status, 200,
                "case {row:?}: an activated workload serves the read, got {answer:?}"
            );
            continue;
        }
        let body = refused(&answer, row);
        assert_ne!(
            body.get("Message").and_then(Value::as_str),
            Some(expected),
            "case {row:?}: an activated workload is refused about the request, got {body:?}"
        );
    }

    // The refused reads changed nothing: the workload still reports the integration status
    // it was created with.
    let fetched = client
        .send("GET", &format!("/workloads/{}", encode_path_segment(&off)), None)
        .await;
    assert_eq!(
        fetched
            .body
            .get("Workload")
            .and_then(|workload| workload.get("DiscoveryConfig")),
        Some(&json!({ "TrustedAdvisorIntegrationStatus": "DISABLED" })),
        "case \"after-the-refusals\": a refused read must change nothing, got {fetched:?}"
    );
}
