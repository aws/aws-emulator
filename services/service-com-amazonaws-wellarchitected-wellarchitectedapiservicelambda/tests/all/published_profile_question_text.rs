// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the CONTENT of the published profile questionnaire: the
//! guidance text and the choice vocabulary every projection of a profile question carries.
//!
//! The rule pinned here: a profile question's title, its guidance description, the choices it
//! offers and the title and description of each of those choices are fixed PUBLISHED catalog
//! content. The service reports each question's guidance whole — not an abbreviation of it —
//! under the published `ChoiceId`s a selection names, identically wherever that question is
//! projected: by `GetProfileTemplate`, by a read of a profile that answers it, and by a read
//! of that profile AT AN EARLIER VERSION. Those `ChoiceId`s are therefore the WRITE
//! vocabulary too: a selection naming one of them is accepted and read back.
//!
//! The rows below are a TABLE spanning the questionnaire, differing along what each row
//! states: a question whose whole published guidance paragraph the catalog carries, questions
//! stated by their published choice vocabulary, and a question stated by how many choices it
//! publishes plus the entries published for given positions. Each row is written out here
//! rather than read back out of the catalog under test.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization and the handlers all run as they do in production. The sibling suite
//! `super::published_profile_questions` pins the questionnaire's STRUCTURE (which questions,
//! in which order, with which bounds); this one pins what those questions SAY.

use serde_json::{json, Value};

use super::workload_harness::{member, minimal_profile, Client};

/// One published question, as this suite states it.
struct PublishedQuestion {
    /// The case this row is reported as.
    case: &'static str,
    /// `ProfileTemplateQuestion$QuestionId`/`ProfileQuestion$QuestionId`.
    question_id: &'static str,
    /// The published `QuestionTitle`.
    title: &'static str,
    /// The published `QuestionDescription`, or `""` for a question whose published guidance
    /// prose this emulator does not carry — such a row states no description.
    description: &'static str,
    /// How many choices the question publishes.
    choice_count: usize,
    /// The published entries of given positions: `(index, ChoiceId, ChoiceTitle)`, where `""`
    /// leaves that member unstated by this row.
    choices: &'static [(usize, &'static str, &'static str)],
    /// The published `ChoiceDescription` of given choices: `(ChoiceId, description)`.
    choice_descriptions: &'static [(&'static str, &'static str)],
}

/// SOURCE: the questionnaire the Well-Architected Tool publishes — the questions a client
/// discovers through `GetProfileTemplate` and answers through
/// `CreateProfile`/`UpdateProfile`.
const PUBLISHED_QUESTIONS: &[PublishedQuestion] = &[
    // The question the template opens with, whose whole published guidance paragraph the
    // catalog carries: the organization's phase of cloud adoption, offering the phases of the
    // AWS Cloud Adoption Framework.
    PublishedQuestion {
        case: "cloud-adoption-phase",
        question_id: "org-cloud-adoption-phase",
        title: "What is the current cloud adoption phase for the organization architecting or \
                operating the workloads in this profile?",
        description: "Consider your organization's experience and education about cloud \
                      best practices. Also consider if cloud technologies are new to your \
                      team, \
                      being explored, or already part of your production workloads. Evaluate \
                      if you are still mostly focusing on building core cloud capabilities, \
                      scaling cloud adoption, or on the continuous modernization of your \
                      workloads. Each organization's cloud journey is unique. To succeed \
                      in \
                      your transformation, you'll need to envision your desired target \
                      state, \
                      understand your cloud readiness, and adopt an agile approach to closing \
                      the gaps. Transforming incrementally will allow you to demonstrate value \
                      quickly while minimizing the need to make far-reaching predictions. \
                      Adopting an iterative approach will help you maintain momentum and \
                      evolve your roadmap as you learn from experience. The AWS Cloud Adoption \
                      Framework (AWS CAF) provides additional details to help you better \
                      determine your current phase of adoption. (Select the best option.)",
        choice_count: 5,
        choices: &[
            (0, "adoption-envision", "Envision Adoption Phase"),
            (1, "adoption-align", "Align Adoption Phase"),
            (2, "adoption-launch", "Launch Adoption Phase"),
            (3, "adoption-scale", "Scale Adoption Phase"),
            (4, "adoption-optimize", "Post-Adoption Optimization Phase"),
        ],
        choice_descriptions: &[
            (
                "adoption-envision",
                "The Envision phase focuses on demonstrating how the cloud will help \
                 accelerate your business outcomes. It does so by identifying and prioritizing \
                 transformation opportunities across each of the four transformation domains \
                 in line with your strategic business objectives. Associating your \
                 transformation initiatives with key stakeholders (senior individuals capable \
                 of influencing and driving change) and measurable business outcomes will help \
                 you demonstrate value as you progress through your transformation journey.",
            ),
            (
                "adoption-scale",
                "The Scale phase focuses on expanding production pilots and business value to \
                 the desired scale and ensuring that the business benefits associated with \
                 your cloud investments are realized and sustained.",
            ),
        ],
    },
    // A question stated by its published choice vocabulary: the kinds of business value the
    // workloads represent.
    PublishedQuestion {
        case: "business-value",
        question_id: "profile-business-priorities",
        title: "What is the business value that workloads in this profile represent for your \
                team, organization, or company?",
        description: "",
        choice_count: 6,
        choices: &[
            (0, "value-business-critical", "Business-Critical Workloads"),
            (
                1,
                "value-external-strategic",
                "Strategic External-facing Workloads",
            ),
            (
                2,
                "value-internal-strategic",
                "Strategic Internal-facing Workloads",
            ),
            (3, "value-internal-business", "Internal Business Workloads"),
            (4, "value-general-use", "General Use Workloads"),
            (
                5,
                "value-experiment-test",
                "Experimentation or Testing Workloads",
            ),
        ],
        choice_descriptions: &[],
    },
    // …and the published lifecycle phases of the workloads themselves, which are phases of a
    // workload's life rather than states a workload is "in".
    PublishedQuestion {
        case: "workload-lifecycle",
        question_id: "profile-workload-lifecycle",
        title: "What is the current architectural and operational lifecycle phase of the \
                workloads in this profile?",
        description: "",
        choice_count: 5,
        choices: &[
            (
                0,
                "lifecycle-plan-reqs-design",
                "Plan / Requirements Gathering / Design Phase",
            ),
            (
                1,
                "lifecycle-dev-build-implement",
                "Development / Build / Implementation Phase",
            ),
            (2, "lifecycle-test-preprod", "Testing / Pre-Production Phase"),
            (3, "lifecycle-deploy-prod", "Deploy / Production Launch Phase"),
            (
                4,
                "lifecycle-maintain-optimize",
                "Maintenance / Optimization Phase",
            ),
        ],
        choice_descriptions: &[],
    },
    // A question stated by HOW MANY choices it publishes plus the entries published for given
    // positions: the improvement priorities a review carried out against the profile weighs.
    // Every one of them is published under its own id and title, at the position the service
    // publishes it at — a client that reads a `ChoiceId` at an index and writes it back has to
    // find the same priority there.
    PublishedQuestion {
        case: "improvement-priorities",
        question_id: "profile-industry",
        title: "What are the improvement priorities for Well-Architected Framework Reviews \
                (WAFRs) in this profile?",
        description: "",
        choice_count: 14,
        choices: &[
            (0, "priority-cloud-strategy", "Evaluate organizational cloud strategy and priorities"),
            (1, "priority-ops-readiness", "Improve operational readiness"),
            (2, "priority-ops-efficiency", "Improve operational efficiency"),
            (
                3,
                "priority-ops-incident-response",
                "Improve operational incident response",
            ),
            (
                4,
                "priority-monitoring-observability",
                "Improve monitoring and observability",
            ),
            (
                5,
                "priority-availability",
                "Improve workload reliability, availability, and resiliency",
            ),
            (6, "priority-security-posture", "Improve security posture"),
            (
                7,
                "priority-sec-incident-response",
                "Improve security incident response",
            ),
            (
                8,
                "priority-perf-efficiency",
                "Improve workload performance efficiency",
            ),
            (
                9,
                "priority-cost-optimization",
                "Improve workload cost optimization",
            ),
            (
                10,
                "priority-org-cost-aware",
                "Increase organizational cost awareness",
            ),
            (11, "priority-sustainability", "Improve workload sustainability"),
            (
                12,
                "priority-org-sus-aware",
                "Improve organizational sustainability awareness",
            ),
            (
                13,
                "priority-fundamental-bp",
                "Improve knowledge of AWS fundamental architectural and operational best \
                 practices",
            ),
        ],
        choice_descriptions: &[],
    },
    // The question the template publishes last, which a profile may be created without
    // answering.
    PublishedQuestion {
        case: "industry-type",
        question_id: "profile-industry-type",
        title: "Which industry type best describes your organization?",
        description: "",
        choice_count: 5,
        choices: &[],
        choice_descriptions: &[],
    },
];

/// The modelled bound of a `QuestionDescription` and of a `ChoiceDescription`
/// (`@length(1, 1024)`, `smithy_query(query="shape",
/// shape="ProfileTemplateQuestion,ProfileTemplateChoice")`).
const MAX_DESCRIPTION: usize = 1024;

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

/// How many sentences `prose` is written in — guidance text is a paragraph, and an
/// abbreviation of one that keeps its first and last sentence is not.
fn sentences(prose: &str) -> usize {
    prose.matches(". ").count() + usize::from(prose.trim_end().ends_with('.'))
}

/// The `TemplateQuestions` `GetProfileTemplate` serves, in the order it serves them.
async fn template_questions(client: &Client) -> Vec<Value> {
    let answer = client.get_profile_template().await;
    assert_eq!(
        answer.status, 200,
        "case \"template\": expected GetProfileTemplate 200, got {answer:?}"
    );
    answer
        .body
        .get("ProfileTemplate")
        .map(|template| list(template, "TemplateQuestions"))
        .unwrap_or_default()
}

/// The `ProfileQuestions` a read of the profile `arn` reports, at `version` when one is
/// named and at the version the profile is AT otherwise.
async fn profile_questions(client: &Client, arn: &str, version: Option<&str>) -> Vec<Value> {
    let answer = client.get_profile(arn, version).await;
    assert_eq!(
        answer.status,
        200,
        "case {:?}: expected GetProfile 200, got {answer:?}",
        version.unwrap_or("current")
    );
    answer
        .body
        .get("Profile")
        .map(|profile| list(profile, "ProfileQuestions"))
        .unwrap_or_default()
}

/// The question `question_id` among `questions`, whichever projection served them.
fn question_of<'a>(questions: &'a [Value], question_id: &str, case: &str) -> &'a Value {
    questions
        .iter()
        .find(|question| text(question, "QuestionId") == question_id)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a row for {question_id:?}, got {questions:?}")
        })
}

/// Assert that `question` says what row `row` states it says, and that whatever guidance it
/// carries is a paragraph rather than an abbreviation of one.
fn assert_published_text(question: &Value, row: &PublishedQuestion, projection: &str) {
    let case = format!("{}/{projection}", row.case);
    assert_eq!(
        text(question, "QuestionTitle"),
        row.title,
        "case {case:?}: expected the published QuestionTitle, got {question:?}"
    );
    if !row.description.is_empty() {
        assert_eq!(
            text(question, "QuestionDescription"),
            row.description,
            "case {case:?}: expected the published QuestionDescription, got {question:?}"
        );
    }
    let description = text(question, "QuestionDescription");
    assert!(
        sentences(&description) > 1 && description.len() <= MAX_DESCRIPTION,
        "case {case:?}: QuestionDescription is a guidance paragraph within \
         @length(1, {MAX_DESCRIPTION}), got {description:?}"
    );

    let choices = list(question, "QuestionChoices");
    assert_eq!(
        choices.len(),
        row.choice_count,
        "case {case:?}: expected the {} published choices, got {choices:?}",
        row.choice_count
    );
    for (index, choice_id, title) in row.choices {
        let served = choices.get(*index).unwrap_or_else(|| {
            panic!("case {case:?}: expected a choice at {index}, got {choices:?}")
        });
        if !choice_id.is_empty() {
            assert_eq!(
                &text(served, "ChoiceId"),
                choice_id,
                "case {case:?}: expected the published ChoiceId at {index}, got {served:?}"
            );
        }
        if !title.is_empty() {
            assert_eq!(
                &text(served, "ChoiceTitle"),
                title,
                "case {case:?}: expected the published ChoiceTitle at {index}, got {served:?}"
            );
        }
    }
    for (choice_id, description) in row.choice_descriptions {
        let served = choices
            .iter()
            .find(|choice| &text(choice, "ChoiceId") == choice_id)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the choice {choice_id:?}, got {choices:?}")
            });
        assert_eq!(
            &text(served, "ChoiceDescription"),
            description,
            "case {case:?}/{choice_id:?}: expected the published ChoiceDescription, got \
             {served:?}"
        );
    }
    for choice in &choices {
        let choice_id = text(choice, "ChoiceId");
        let description = text(choice, "ChoiceDescription");
        assert!(
            !description.is_empty() && description.len() <= MAX_DESCRIPTION,
            "case {case:?}/{choice_id:?}: ChoiceDescription is published guidance within \
             @length(1, {MAX_DESCRIPTION}), got {description:?}"
        );
    }
}

/// Every row, as `GetProfileTemplate` publishes it.
#[tokio::test]
async fn the_published_template_says_what_the_questionnaire_publishes() {
    let client = Client::new();
    let served = template_questions(&client).await;
    for row in PUBLISHED_QUESTIONS {
        assert_published_text(question_of(&served, row.question_id, row.case), row, "template");
    }
}

/// Every row, as a PROFILE reports it — at the version the profile is at and at an earlier
/// one — and every published `ChoiceId` of it as the write vocabulary a selection names.
#[tokio::test]
async fn a_profile_reports_the_published_text_at_every_version_it_was_published_at() {
    let client = Client::new();
    let served = template_questions(&client).await;
    let created = client.create_profile(minimal_profile("published-text")).await;
    assert_eq!(
        created.status, 200,
        "case \"create\": expected CreateProfile 200, got {created:?}"
    );
    let arn = member(&created, "ProfileArn").to_string();

    // The revision the profile was created at, and the answers it carries there: the first
    // choice of every question a create has to answer.
    let first_version = member(&created, "ProfileVersion").to_string();
    let answered_at_first: Vec<(String, Vec<String>)> = profile_questions(&client, &arn, None)
        .await
        .iter()
        .map(|question| {
            (
                text(question, "QuestionId"),
                list(question, "SelectedChoiceIds")
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
            )
        })
        .collect();

    // Then answer each published question with the LAST choices of it that its published
    // bound admits, so a selection names ids other than the first and every published id of
    // the questionnaire is exercised as the write vocabulary.
    let mut selected_now: Vec<(String, Vec<String>)> = Vec::new();
    for row in PUBLISHED_QUESTIONS {
        let published = question_of(&served, row.question_id, row.case);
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
        let selected: Vec<String> = offered
            .iter()
            .skip(offered.len().saturating_sub(maximum))
            .cloned()
            .collect();
        let updated = client
            .update_profile(
                &arn,
                json!({
                    "ProfileQuestions": [{
                        "QuestionId": row.question_id,
                        "SelectedChoiceIds": selected,
                    }]
                }),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: a selection of the published choices {selected:?} is accepted, got \
             {updated:?}",
            row.case
        );
        selected_now.push((row.question_id.to_string(), selected));
    }

    // The read of the version the profile is AT carries the published text and the selections
    // just recorded…
    let current = profile_questions(&client, &arn, None).await;
    for row in PUBLISHED_QUESTIONS {
        let reported = question_of(&current, row.question_id, row.case);
        assert_published_text(reported, row, "profile");
        let expected = selected_now
            .iter()
            .find(|(question_id, _)| question_id == row.question_id)
            .map(|(_, selected)| {
                let mut sorted = selected.clone();
                sorted.sort();
                sorted
            })
            .unwrap_or_default();
        let mut got: Vec<String> = list(reported, "SelectedChoiceIds")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        got.sort();
        assert_eq!(
            got, expected,
            "case {:?}: expected the choices the update selected, got {reported:?}",
            row.case
        );
    }

    // …and a read AT THE EARLIER VERSION carries the same published text beside the answers
    // that version was published with, so the version-resolving read path reports the one
    // published questionnaire too.
    let earlier = profile_questions(&client, &arn, Some(&first_version)).await;
    for (question_id, selected) in &answered_at_first {
        let row = PUBLISHED_QUESTIONS
            .iter()
            .find(|row| row.question_id == question_id)
            .unwrap_or_else(|| panic!("case {question_id:?}: every answered question is published"));
        let reported = question_of(&earlier, question_id, row.case);
        assert_published_text(reported, row, "earlier-version");
        let got: Vec<String> = list(reported, "SelectedChoiceIds")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        assert_eq!(
            &got, selected,
            "case {:?}: the earlier version reports the answers it was published with, got \
             {reported:?}",
            row.case
        );
    }
}

/// The published `ChoiceId`s are the WRITE vocabulary, stated as literals rather than read
/// back out of the catalog under test: a selection naming one is accepted and read back.
///
/// The rows differ along which question is answered and how many of its choices the selection
/// names, and they name ids from positions other than the first, so a catalog that published
/// ids of its own would refuse them.
#[tokio::test]
async fn the_published_choice_ids_are_the_write_vocabulary() {
    // (case, QuestionId, the published ChoiceIds a selection names)
    const SELECTIONS: &[(&str, &str, &[&str])] = &[
        (
            "adoption-phase",
            "org-cloud-adoption-phase",
            &["adoption-scale"],
        ),
        (
            "business-value",
            "profile-business-priorities",
            &["value-experiment-test"],
        ),
        (
            "lifecycle-phase",
            "profile-workload-lifecycle",
            &["lifecycle-deploy-prod"],
        ),
        (
            "improvement-priorities",
            "profile-industry",
            &["priority-ops-readiness", "priority-fundamental-bp"],
        ),
        ("industry-type", "profile-industry-type", &["startup"]),
    ];

    let client = Client::new();
    let created = client.create_profile(minimal_profile("write-vocabulary")).await;
    assert_eq!(
        created.status, 200,
        "case \"create\": expected CreateProfile 200, got {created:?}"
    );
    let arn = member(&created, "ProfileArn").to_string();

    for (case, question_id, selected) in SELECTIONS {
        let updated = client
            .update_profile(
                &arn,
                json!({
                    "ProfileQuestions": [{
                        "QuestionId": question_id,
                        "SelectedChoiceIds": selected,
                    }]
                }),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the published choices {selected:?} are the write vocabulary of \
             {question_id:?}, got {updated:?}"
        );

        let reported = profile_questions(&client, &arn, None).await;
        let row = question_of(&reported, question_id, case);
        let mut got: Vec<String> = list(row, "SelectedChoiceIds")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        got.sort();
        let mut expected: Vec<String> = selected.iter().map(|id| (*id).to_string()).collect();
        expected.sort();
        assert_eq!(
            got, expected,
            "case {case:?}: expected the published choices the update selected, got {row:?}"
        );
    }
}

/// The questionnaire is served with the publisher's own PUNCTUATION as well as its own
/// wording: a possessive or a contraction is written with the ASCII apostrophe (U+0027),
/// never with the typographic apostrophe (U+2019) a typeset copy of the text would carry.
///
/// Pinned over every text the questionnaire serves — each question's title and guidance and
/// each choice's title and description — on both projections of it, so the typography cannot
/// hold on the template and be substituted on a profile. The second assertion keeps the first
/// from passing vacuously: the questionnaire really does write a possessive.
#[tokio::test]
async fn the_questionnaire_writes_a_possessive_with_the_published_apostrophe() {
    let client = Client::new();
    let created = client.create_profile(minimal_profile("typography")).await;
    assert_eq!(
        created.status, 200,
        "case \"create\": expected CreateProfile 200, got {created:?}"
    );
    let arn = member(&created, "ProfileArn").to_string();

    let projections = [
        ("template", template_questions(&client).await),
        ("profile", profile_questions(&client, &arn, None).await),
    ];

    for (projection, questions) in projections {
        assert!(
            !questions.is_empty(),
            "case {projection:?}: the questionnaire must serve its questions, got {questions:?}"
        );
        let mut published_apostrophes = 0usize;
        for question in &questions {
            let question_id = text(question, "QuestionId");
            let mut prose = vec![
                ("QuestionTitle", text(question, "QuestionTitle")),
                ("QuestionDescription", text(question, "QuestionDescription")),
            ];
            for choice in list(question, "QuestionChoices") {
                let choice_id = text(&choice, "ChoiceId");
                prose.push((
                    "ChoiceTitle",
                    format!("{choice_id}: {}", text(&choice, "ChoiceTitle")),
                ));
                prose.push((
                    "ChoiceDescription",
                    format!("{choice_id}: {}", text(&choice, "ChoiceDescription")),
                ));
            }
            for (member_name, served) in prose {
                let case = format!("{projection}/{question_id}/{member_name}");
                assert!(
                    !served.contains('\u{2019}'),
                    "case {case:?}: the questionnaire writes a possessive with the ASCII \
                     apostrophe, got {served:?}"
                );
                published_apostrophes += served.matches('\'').count();
            }
        }
        assert!(
            published_apostrophes > 0,
            "case {projection:?}: the questionnaire's published prose carries the ASCII \
             apostrophe, got none across {} questions",
            questions.len()
        );
    }
}
