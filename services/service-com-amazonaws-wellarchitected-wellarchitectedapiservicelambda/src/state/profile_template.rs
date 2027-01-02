// SPDX-License-Identifier: CC0-1.0

//! The ONE profile template this emulator publishes, and the lookup every operation that
//! reports a profile question goes through.
//!
//! "Get profile template" (`smithy_query(query="operation",
//! operation="GetProfileTemplate")`) answers a single `ProfileTemplate` and takes no input
//! at all (`GetProfileTemplateInput` declares no member), so the template is SERVICE-level
//! published content: there is one of it per service, every caller reads the same one, and
//! nothing a caller does revises it. It is the catalog a client reads to discover the
//! `QuestionId`s and `ChoiceId`s that `CreateProfile`/`UpdateProfile`'s
//! `ProfileQuestionUpdate$QuestionId` and `$SelectedChoiceIds` name, and the one place the
//! text of a profile question is decided: a stored profile records WHICH question it
//! answers and the choices selected for it, while what that question SAYS — its title, its
//! description, the choices it offers and how many of them may be selected — is read off
//! here ([`profile_template_question`], which
//! [`super::ProfileRecord::profile_questions`] reports a profile's answers through — one row
//! per question that profile has answered, and none for a question it has not). One
//! table, so the template a client reads and the question text a profile reports cannot
//! disagree.
//!
//! ## Where the content comes from
//!
//! A profile "records your business priorities" so that a review can be prioritized
//! against them, which is what the modelled `Profile`/`ProfileTemplate` pair expresses;
//! the QUESTIONS that template asks are template CONTENT, which neither the Smithy model
//! nor the service docs publish in a machine-readable form.
//!
//! The published QUESTION and CHOICE IDS are the ones the service publishes, because they
//! are the API's vocabulary: `ProfileQuestionUpdate$QuestionId` and `$SelectedChoiceIds`
//! name them, so a client built against the published template sends exactly these and an id
//! of this emulator's own would refuse a request the service accepts. The ORDER of the rows
//! is published too — a profile reports the questions it answers in it
//! ([`super::ProfileRecord::profile_questions`]) — as is the text of the questions this
//! emulator carries the published wording of: every question's own TITLE; the
//! cloud-adoption question's whole guidance paragraph and the phases of the AWS Cloud
//! Adoption Framework it offers, under that framework's own wording; the titles of the kinds
//! of business value and of the workload-lifecycle phases; and every improvement priority's
//! own id and title, each at its published POSITION in the question (the positions are what
//! an index-based client reads them at). A question's
//! remaining text (the choice descriptions whose published prose this emulator does not
//! carry) is this emulator's own,
//! exactly as the lens question sets in [`super::official_lenses`] are — written as the
//! guidance a reviewer reads beside the choice, never as a restatement that keeps a published
//! paragraph's first and last sentence and drops what is between them.
//!
//! Published prose is carried with its own PUNCTUATION as well as its own wording: the
//! questionnaire writes a possessive and a contraction with the ASCII apostrophe (U+0027),
//! which is the character this text is served with, so the prose here carries it and never
//! the typographic apostrophe (U+2019) a typeset copy of it would have. The lens content
//! [`super::FRAMEWORK_LENS_QUESTIONS`] carries is a different body of published text, served
//! as its own publisher writes it, so the two are carried — and pinned — separately. A client
//! that hashes the questionnaire, diffs it against the published text or renders it beside
//! the documentation sees the same bytes either way, which a substituted character breaks
//! while reading identically to a human.
//!
//! Every value sits
//! inside the bounds the modelled
//! shapes publish — `ProfileTemplate$TemplateName` is a `ProfileName`
//! (`@length(3, 100)`), `ProfileTemplateQuestion$QuestionId` `@length(1, 128)`,
//! `$QuestionTitle` `@length(1, 512)`, `$QuestionDescription` `@length(1, 1024)`,
//! `$MinSelectedChoices`/`$MaxSelectedChoices` `@range(min: 0)`, and
//! `ProfileTemplateChoice$ChoiceId` `@length(1, 64)`, `$ChoiceTitle` `@length(1, 512)`,
//! `$ChoiceDescription` `@length(1, 1024)` (`smithy_query(query="shape",
//! shape="ProfileTemplate,ProfileTemplateQuestion,ProfileTemplateChoice")`) — and a test
//! pins that, pins that each question's selection bounds are a REACHABLE bound within the
//! choices it offers — at least one choice may be selected and FEWER than the question
//! offers, so a selection past the published maximum exists for every question and is
//! refused — and pins that a discovered id round-trips through a created profile.
//!
//! The table is extensible by construction: another question the template asks is another
//! row, and nothing below it is keyed to how many rows there are.

use std::time::SystemTime;

use crate::ops::types::{
    ProfileChoice, ProfileTemplate, ProfileTemplateChoice, ProfileTemplateQuestion,
};

use super::official_lenses::midnight_utc;

/// `ProfileTemplate$TemplateName`: the name the service publishes its one profile
/// template under, within the modelled `ProfileName` `@length(3, 100)`.
pub const PROFILE_TEMPLATE_NAME: &str = "Wellarchitected Profile Template";

/// The revision of the template content below, as a calendar day.
///
/// `ProfileTemplate$CreatedAt`/`$UpdatedAt` are when the template was created and last
/// updated, and for content the SERVICE publishes that is when the revision a caller reads
/// was published ([`profile_template_published_at`]) — the same reading as
/// [`super::official_lenses::AUTHORED_CONTENT_REVISION`] for a published lens. A revision of
/// the PUBLISHED questionnaire changes it; carrying more of one published revision's own
/// wording below does not, because the revision a caller reads is still that one. Read from
/// here rather than from the clock: a template nobody can revise must report the same
/// instants to every caller.
pub const PROFILE_TEMPLATE_REVISION: &str = "2025-02-19";

/// One choice a template question offers: the shape of `ProfileTemplateChoice`, as the
/// table holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileTemplateChoiceEntry {
    /// `ProfileTemplateChoice$ChoiceId` — what a request's `SelectedChoiceIds` names the
    /// choice by, unique within the question that offers it.
    pub choice_id: &'static str,
    /// `$ChoiceTitle`: the choice, in one line.
    pub title: &'static str,
    /// `$ChoiceDescription`: what selecting it means. Optional on the shape, and every
    /// entry here carries one.
    pub description: &'static str,
}

/// One question the profile template asks: the shape of `ProfileTemplateQuestion`, as the
/// table holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileTemplateQuestionEntry {
    /// `ProfileTemplateQuestion$QuestionId` — the key of the table, and what a profile's
    /// answer is recorded under.
    pub question_id: &'static str,
    /// `$QuestionTitle`: the question, as it is asked.
    pub title: &'static str,
    /// `$QuestionDescription`: what the answer is used for.
    pub description: &'static str,
    /// `$QuestionChoices`: the choices this question offers, in the template's own order.
    pub choices: &'static [ProfileTemplateChoiceEntry],
    /// `$MinSelectedChoices`: the fewest choices an answer to this question selects — `0`
    /// for a question a profile may leave unanswered.
    pub min_selected_choices: i32,
    /// `$MaxSelectedChoices`: the most choices an answer to this question selects — `1`
    /// for a question that asks for exactly one of its choices.
    pub max_selected_choices: i32,
    /// Whether a created profile has to ANSWER this question
    /// ([`super::answerable_template_questions`]).
    ///
    /// A profile is built from this template and the service refuses a create that leaves
    /// one of the questions it has to answer unanswered, naming those questions
    /// ([`super::unanswered_questions_exception`]) — but not every published question is one
    /// of them: a question a profile may start out saying nothing about, and answer in a
    /// later revision, is left out of that set. So the requirement is this row's own datum
    /// rather than a reading of [`Self::min_selected_choices`], which bounds a selection of
    /// this question when one is made.
    pub answer_required: bool,
}

impl ProfileTemplateQuestionEntry {
    /// This row as the `ProfileTemplateQuestion` `GetProfileTemplate` reports.
    pub fn to_template_question(&self) -> ProfileTemplateQuestion {
        ProfileTemplateQuestion {
            question_id: Some(self.question_id.to_string()),
            question_title: Some(self.title.to_string()),
            question_description: Some(self.description.to_string()),
            question_choices: Some(
                self.choices
                    .iter()
                    .map(|choice| ProfileTemplateChoice {
                        choice_id: Some(choice.choice_id.to_string()),
                        choice_title: Some(choice.title.to_string()),
                        choice_description: Some(choice.description.to_string()),
                    })
                    .collect(),
            ),
            min_selected_choices: Some(self.min_selected_choices),
            max_selected_choices: Some(self.max_selected_choices),
        }
    }

    /// This question's choices as a PROFILE reports them (`ProfileQuestion$QuestionChoices`
    /// is a `ProfileChoice` list, carrying the same three members
    /// `ProfileTemplateChoice` does), so the catalog a profile reports and the one the
    /// template publishes are the same rows.
    pub fn choice_catalog(&self) -> Vec<ProfileChoice> {
        self.choices
            .iter()
            .map(|choice| ProfileChoice {
                choice_id: Some(choice.choice_id.to_string()),
                choice_title: Some(choice.title.to_string()),
                choice_description: Some(choice.description.to_string()),
            })
            .collect()
    }

    /// Whether `choice_id` names one of this question's choices — a choice belongs to the
    /// question that offers it, so this is what a selection is judged against.
    pub fn offers_choice(&self, choice_id: &str) -> bool {
        self.choices
            .iter()
            .any(|choice| choice.choice_id == choice_id)
    }
}

/// The questions the published profile template asks, in the template's own order: the
/// phase of cloud adoption the organization is in first, then the business value its
/// workloads represent, then the lifecycle phase those workloads are at, then the
/// improvement priorities a Well-Architected Framework Review of them is to weigh, and last
/// the type of organization around them — which is the one question a profile may be created
/// without answering.
///
/// A profile is the published questionnaire answered, and a read of one reports the
/// questions it answers in this order ([`super::profile_questions_of`]), so a client that
/// walks a profile beside the template it fetched meets those questions in the order the
/// template asks them. The
/// questions a create has to answer are published in this order too, which is the order the
/// service's own refusal of an incomplete create names them in
/// ([`super::answerable_template_questions`]).
///
/// The ids, the order and the published wording this emulator carries are the service's own
/// (see this module's docs); every value sits
/// inside the bounds the modelled shapes publish, which a test pins.
pub const PROFILE_TEMPLATE_QUESTIONS: &[ProfileTemplateQuestionEntry] = &[
    ProfileTemplateQuestionEntry {
        // The published question the template opens with: the phase of cloud adoption the
        // ORGANIZATION around the workloads is in, which is why its id is not in the
        // `profile-` family the questions about the workloads themselves carry.
        question_id: "org-cloud-adoption-phase",
        title: "What is the current cloud adoption phase for the organization architecting \
                or operating the workloads in this profile?",
        // The published guidance paragraph, whole: everything the service states about what
        // to weigh when picking a phase, from its opening sentence through to the framework
        // it closes by pointing at.
        description: "Consider your organization's experience and education about cloud best \
                      practices. Also consider if cloud technologies are new to your team, \
                      being explored, or already part of your production workloads. Evaluate \
                      if you are still mostly focusing on building core cloud capabilities, \
                      scaling cloud adoption, or on the continuous modernization of your \
                      workloads. Each organization's cloud journey is unique. To succeed in \
                      your transformation, you'll need to envision your desired target state, \
                      understand your cloud readiness, and adopt an agile approach to closing \
                      the gaps. Transforming incrementally will allow you to demonstrate value \
                      quickly while minimizing the need to make far-reaching predictions. \
                      Adopting an iterative approach will help you maintain momentum and \
                      evolve your roadmap as you learn from experience. The AWS Cloud Adoption \
                      Framework (AWS CAF) provides additional details to help you better \
                      determine your current phase of adoption. (Select the best option.)",
        // The phases the AWS Cloud Adoption Framework publishes, in the order it presents
        // them, each under the `ChoiceId` the template publishes it as.
        choices: &[
            ProfileTemplateChoiceEntry {
                choice_id: "adoption-envision",
                title: "Envision Adoption Phase",
                description: "The Envision phase focuses on demonstrating how the cloud will \
                              help accelerate your business outcomes. It does so by \
                              identifying and prioritizing transformation opportunities \
                              across each of the four transformation domains in line with \
                              your strategic business objectives. Associating your \
                              transformation initiatives with key stakeholders (senior \
                              individuals capable of influencing and driving change) and \
                              measurable business outcomes will help you demonstrate value as \
                              you progress through your transformation journey.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "adoption-align",
                title: "Align Adoption Phase",
                description: "The Align phase focuses on identifying capability gaps across \
                              the six AWS CAF perspectives, identifying cross-organizational \
                              dependencies, and surfacing stakeholder concerns and \
                              challenges. Doing so helps you create action plans for \
                              improving your cloud readiness, ensure stakeholder alignment, \
                              and facilitate relevant organizational change management \
                              activities.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "adoption-launch",
                title: "Launch Adoption Phase",
                description: "The Launch phase focuses on delivering pilot initiatives in \
                              production and on demonstrating incremental business value. \
                              Pilots should have a meaningful impact on your business, and \
                              their learnings should help influence future direction.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "adoption-scale",
                title: "Scale Adoption Phase",
                description: "The Scale phase focuses on expanding production pilots and \
                              business value to the desired scale and ensuring that the \
                              business benefits associated with your cloud investments are \
                              realized and sustained.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "adoption-optimize",
                title: "Post-Adoption Optimization Phase",
                description: "The Post-Adoption Optimization phase follows adoption itself: \
                              the organization already operates in the cloud at the scale it \
                              set out to reach, and its attention has moved to continuously \
                              modernizing and optimizing the workloads it migrated or built \
                              there. The work is measured by how much more the business gets \
                              out of those workloads rather than by how many of them run in \
                              the cloud.",
            },
        ],
        // The question asks for the phase the organization is in, so exactly one of the
        // phases answers it.
        min_selected_choices: 1,
        max_selected_choices: 1,
        // One of the questions the service names when it refuses a create that leaves a
        // question of the template unanswered.
        answer_required: true,
    },
    ProfileTemplateQuestionEntry {
        question_id: "profile-business-priorities",
        title: "What is the business value that workloads in this profile represent for your \
                team, organization, or company?",
        description: "Consider what the workloads in this profile are worth to your team, \
                      organization, or company, and what the business stands to lose for as \
                      long as they are unavailable. The business value you select here is \
                      what a Well-Architected Framework Review of those workloads weighs most \
                      heavily, so answer it for the business the workloads serve rather than \
                      for any one of them. (Select the best option.)",
        // The published kinds of business value, in the order the template offers them, each
        // under the `ChoiceId` the template publishes it as: how much of the business rests
        // on the workloads, from the ones it cannot operate without down to the ones that
        // exist to try something out.
        choices: &[
            ProfileTemplateChoiceEntry {
                choice_id: "value-business-critical",
                title: "Business-Critical Workloads",
                description: "The business cannot operate while these workloads are down. A \
                              review of them weighs staying available and staying protected \
                              above everything else, because an interruption of them is an \
                              interruption of the business itself.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "value-external-strategic",
                title: "Strategic External-facing Workloads",
                description: "These workloads carry a strategic initiative to the people \
                              outside the organization it is aimed at. How they respond, and \
                              what is done with the data they are trusted with, is what those \
                              people judge the initiative by.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "value-internal-strategic",
                title: "Strategic Internal-facing Workloads",
                description: "These workloads carry a strategic initiative for the \
                              organization's own teams. The initiative advances as fast as \
                              the teams can operate them, so how they are run is what a review \
                              of them weighs first.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "value-internal-business",
                title: "Internal Business Workloads",
                description: "These workloads run the business day to day for the \
                              organization's own teams. They are expected to be there every \
                              working day and to cost no more than the work they carry is \
                              worth.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "value-general-use",
                title: "General Use Workloads",
                description: "These workloads serve general purposes, and the business \
                              tolerates an interruption of them. What they cost is therefore \
                              weighed ahead of how quickly they recover.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "value-experiment-test",
                title: "Experimentation or Testing Workloads",
                description: "These workloads exist to try something out, and nothing the \
                              business depends on runs on them. They are expected to be \
                              created and thrown away, so what they consume while they exist \
                              is what a review of them weighs.",
            },
        ],
        // The question asks what the workloads are worth to the business, so exactly one of
        // the kinds of value it offers answers it.
        min_selected_choices: 1,
        max_selected_choices: 1,
        answer_required: true,
    },
    ProfileTemplateQuestionEntry {
        // The published question about the WORKLOADS a profile covers rather than about the
        // organization around them: where they sit in their architectural and operational
        // lifecycle.
        question_id: "profile-workload-lifecycle",
        title: "What is the current architectural and operational lifecycle phase of the \
                workloads in this profile?",
        description: "Consider where the workloads in this profile are in their architectural \
                      and operational lifecycle: whether they are still being planned, are \
                      being built, are being validated before they serve anyone, have just \
                      been launched into production, or are being maintained and optimized \
                      there. A profile covers a set of workloads, and the phase they are at \
                      decides which best practices a Well-Architected Framework Review of them \
                      raises first, so select the phase that describes them. (Select the best \
                      option.)",
        // The published lifecycle phases, in the order the template offers them, each under
        // the `ChoiceId` the template publishes it as: a workload's life from the design that
        // precedes it to the optimization that follows its launch.
        choices: &[
            ProfileTemplateChoiceEntry {
                choice_id: "lifecycle-plan-reqs-design",
                title: "Plan / Requirements Gathering / Design Phase",
                description: "The workloads are being planned: their requirements are being \
                              gathered and their architecture designed, and nothing has been \
                              built yet. A review at this phase is the cheapest place to \
                              change a decision, because no implementation rests on it.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "lifecycle-dev-build-implement",
                title: "Development / Build / Implementation Phase",
                description: "The workloads are being built to the design that was agreed: \
                              the implementation is under way and is not serving traffic yet. \
                              A review at this phase weighs the practices being built in \
                              while they are still being written.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "lifecycle-test-preprod",
                title: "Testing / Pre-Production Phase",
                description: "The workloads are built and are being tested and validated \
                              before they serve anyone. A review at this phase weighs what \
                              the testing has to prove before the workloads are launched.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "lifecycle-deploy-prod",
                title: "Deploy / Production Launch Phase",
                description: "The workloads are being deployed into production or have just \
                              been launched there. A review at this phase weighs how the \
                              launch is being carried out and how it would be rolled back.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "lifecycle-maintain-optimize",
                title: "Maintenance / Optimization Phase",
                description: "The workloads are running in production and the work on them is \
                              maintaining and optimizing what is already there. A review at \
                              this phase weighs what they cost to operate and how they are \
                              being improved while they keep serving.",
            },
        ],
        // The question asks for the phase those workloads are AT, so exactly one of the
        // phases answers it.
        min_selected_choices: 1,
        max_selected_choices: 1,
        answer_required: true,
    },
    ProfileTemplateQuestionEntry {
        // The published question about what a REVIEW of those workloads is for: the
        // improvement priorities a Well-Architected Framework Review carried out against this
        // profile is to weigh, under the `QuestionId` the template publishes it as.
        question_id: "profile-industry",
        title: "What are the improvement priorities for Well-Architected Framework Reviews \
                (WAFRs) in this profile?",
        description: "Consider what you want a Well-Architected Framework Review of the \
                      workloads in this profile to improve, from the strategy the organization \
                      is pursuing in the cloud down to the way one pillar of the framework is \
                      practised. A profile records these priorities so that whoever carries \
                      out the next review knows what it is being asked to move, so select the \
                      few that really describe it.",
        // The published improvement priorities, in the order the template offers them, each
        // under the `ChoiceId` a selection names it by: the organization's own strategy
        // first, then the readiness of the way the workloads are run, then the improvements
        // that belong to one pillar of the framework each — the operational ones, then the
        // workload's reliability, then the security ones, then performance, then cost, then
        // sustainability, with each workload-level priority followed by the
        // ORGANIZATION-level awareness of the same concern — and last the knowledge of the
        // framework's own fundamentals.
        //
        // A selection is a `ChoiceId`, so every id and title below is published data stated
        // at its published POSITION, which is the position an index-based client reads it
        // at. What a choice's DESCRIPTION says is this emulator's own prose (see this
        // module's docs): a priority published under a description this emulator does not
        // carry is not text to compose here.
        choices: &[
            ProfileTemplateChoiceEntry {
                choice_id: "priority-cloud-strategy",
                title: "Evaluate organizational cloud strategy and priorities",
                description: "The next review is asked to look at how the organization's \
                              cloud strategy and its stated priorities are reflected in these \
                              workloads, and where the two have drifted apart.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-ops-readiness",
                title: "Improve operational readiness",
                description: "The next review is asked to look at whether these workloads can \
                              be operated as they are run today: how their health is \
                              understood, how changes reach them, and how the teams behind them \
                              respond when something goes wrong.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-ops-efficiency",
                title: "Improve operational efficiency",
                description: "The next review is asked to look at the work operating these \
                              workloads takes today, and at which of it could be carried out \
                              with less effort or not at all.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-ops-incident-response",
                title: "Improve operational incident response",
                description: "The next review is asked to look at how an operational event \
                              affecting these workloads is noticed, escalated and resolved, and \
                              at what the teams behind them learn from one afterwards.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-monitoring-observability",
                title: "Improve monitoring and observability",
                description: "The next review is asked to look at what these workloads report \
                              about themselves — their metrics, their logs and their traces — \
                              and at whether that is enough to tell how they are behaving.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-availability",
                title: "Improve workload reliability, availability, and resiliency",
                description: "The next review is asked to look at what these workloads survive \
                              without losing their service or their data, and how quickly they \
                              recover from what they do not.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-security-posture",
                title: "Improve security posture",
                description: "The next review is asked to look at how identities, data and the \
                              workloads themselves are protected, and at where that protection \
                              is weaker than the business asks for.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-sec-incident-response",
                title: "Improve security incident response",
                description: "The next review is asked to look at how a security event \
                              affecting these workloads would be detected, contained and \
                              investigated, and at what is rehearsed before one happens.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-perf-efficiency",
                title: "Improve workload performance efficiency",
                description: "The next review is asked to look at whether these workloads use \
                              resources that fit the demand they serve, and whether they keep \
                              doing so as that demand changes.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-cost-optimization",
                title: "Improve workload cost optimization",
                description: "The next review is asked to look at what these workloads cost \
                              for the value they deliver, and which of that cost the business \
                              is paying without getting anything for it.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-org-cost-aware",
                title: "Increase organizational cost awareness",
                description: "The next review is asked to look at how the teams behind these \
                              workloads see what they cost, and at what it would take for the \
                              cost of a change to be weighed while it is being decided rather \
                              than after the bill for it arrives.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-sustainability",
                title: "Improve workload sustainability",
                description: "The next review is asked to look at the resources these \
                              workloads consume for the work they do, and what would reduce \
                              that consumption without reducing the work.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-org-sus-aware",
                title: "Improve organizational sustainability awareness",
                description: "The next review is asked to look at how the teams behind these \
                              workloads understand the impact of what they run, and at how a \
                              sustainability goal the organization has set reaches the \
                              decisions they take day to day.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "priority-fundamental-bp",
                title: "Improve knowledge of AWS fundamental architectural and operational \
                        best practices",
                description: "The next review is asked to look at how well the practices the \
                              framework states are known to the teams behind these workloads, \
                              and to leave them knowing more of the fundamental ones than they \
                              did before it.",
            },
        ],
        // A review is commissioned for the few improvements it is really asked to move, so an
        // answer selects several of them and never the whole catalog: bounded BELOW the
        // priorities the question offers, so the published maximum stays a bound a caller can
        // reach and exceed.
        min_selected_choices: 1,
        max_selected_choices: 3,
        answer_required: true,
    },
    ProfileTemplateQuestionEntry {
        // The question the template publishes LAST: what the organization around those
        // workloads is.
        question_id: "profile-industry-type",
        title: "Which industry type best describes your organization?",
        description: "Consider the kind of organization the workloads in this profile are \
                      built and operated by, because a Well-Architected Framework Review is \
                      read against the practices usual for that kind of organization. An \
                      organization's industry type is what its review is compared against, so \
                      exactly one of these describes it. (Select the best option.)",
        choices: &[
            ProfileTemplateChoiceEntry {
                choice_id: "enterprise",
                title: "Enterprise",
                description: "A large organization running many workloads across several \
                              business units.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "public-sector",
                title: "Public sector",
                description: "A government, education or non-profit organization.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "small-or-medium-business",
                title: "Small or medium business",
                description: "An organization running a small number of workloads with a small \
                              operations team.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "startup",
                title: "Startup",
                description: "An organization whose workloads are still finding their market.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "independent-software-vendor",
                title: "Independent software vendor",
                description: "An organization whose workloads are the software it sells to \
                              others.",
            },
        ],
        min_selected_choices: 1,
        max_selected_choices: 1,
        // NOT one of the questions a create has to answer: a profile may be created saying
        // nothing about the organization it is built for, and answer this question in a later
        // revision (see [`ProfileTemplateQuestionEntry::answer_required`]).
        answer_required: false,
    },
];

/// The ONE question the published template asks under `question_id`, when it asks it.
///
/// `QuestionId` is how a profile's answers are keyed, so this is the lookup every reading
/// of "what does this question say?" goes through — `None` for a question the template
/// does not publish, which has no published text to report.
pub fn profile_template_question(
    question_id: &str,
) -> Option<&'static ProfileTemplateQuestionEntry> {
    PROFILE_TEMPLATE_QUESTIONS
        .iter()
        .find(|question| question.question_id == question_id)
}

/// When the revision of the template this emulator publishes was published — midnight UTC
/// of the day [`PROFILE_TEMPLATE_REVISION`] names.
pub fn profile_template_published_at() -> SystemTime {
    midnight_utc(PROFILE_TEMPLATE_REVISION)
}

/// The `ProfileTemplate` `GetProfileTemplate` reports: the published name, every question
/// of [`PROFILE_TEMPLATE_QUESTIONS`] in the template's own order, and the instants the
/// revision those questions belong to was published.
///
/// The only place the response is built, so two readings of the template cannot differ,
/// and `CreatedAt` equals `UpdatedAt` because nothing has revised what the service
/// published.
pub fn profile_template() -> ProfileTemplate {
    let published_at = super::whole_second_timestamp(profile_template_published_at());
    ProfileTemplate {
        template_name: Some(PROFILE_TEMPLATE_NAME.to_string()),
        template_questions: Some(
            PROFILE_TEMPLATE_QUESTIONS
                .iter()
                .map(ProfileTemplateQuestionEntry::to_template_question)
                .collect(),
        ),
        created_at: Some(published_at),
        updated_at: Some(published_at),
    }
}
