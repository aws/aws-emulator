// SPDX-License-Identifier: CC0-1.0

use super::*;

/// The question answers a request's `ProfileQuestionUpdates` record, keyed by the question
/// each update answers — or the modelled `ValidationException` (HTTP 400) for an entry no
/// profile can record.
///
/// The updates are answers to questions, so each one is recorded UNDER the question it
/// answers (`ProfileQuestionUpdate$QuestionId`): the request's list becomes the map a
/// profile holds. Two entries the model allows cannot be recorded that way, and both are
/// refused rather than silently dropped or merged: an update that names no question
/// (`QuestionId` is optional) answers nothing, and two updates naming the SAME question
/// disagree about one answer. The selected choices, by contrast, are a SET — "the selected
/// choices" — so a choice is either selected or not and naming one twice in one update
/// selects it once.
///
/// Both identifiers an update carries come from the ONE profile template this service
/// publishes ([`PROFILE_TEMPLATE_QUESTIONS`], which `GetProfileTemplate` serves and which
/// is the only place a client discovers either), so each is RESOLVED against it: a
/// `QuestionId` naming a question the template does not ask answers no question of this
/// service, and a `SelectedChoiceIds` entry naming no choice of the question it answers
/// selects nothing of that question. Either is refused rather than stored — the rule every
/// other identifier taken from a published catalog follows here
/// ([`undefined_choice_refusal`], [`undefined_pillar_refusal`]) — so a stored profile's
/// answers and the question text reported beside them
/// ([`ProfileRecord::profile_questions`]) cannot disagree.
///
/// Shared by the two operations that record a profile's answers from this member
/// (`CreateProfile` and `UpdateProfile`), so neither can normalise or refuse one
/// differently.
pub fn recorded_profile_questions(
    updates: &[crate::ops::types::ProfileQuestionUpdate],
) -> Result<BTreeMap<String, BTreeSet<String>>, crate::ops::types::ValidationException> {
    let mut questions: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for update in updates {
        let question_id = update.question_id.as_deref().unwrap_or_default();
        if question_id.is_empty() {
            return Err(member_constraint_exception(
                PROFILE_QUESTIONS_MEMBER,
                "Member must name the question it answers in QuestionId",
            ));
        }
        if questions.contains_key(question_id) {
            return Err(member_constraint_exception(
                PROFILE_QUESTIONS_MEMBER,
                &format!(
                    "Member must answer each question at most once, got {question_id} twice"
                ),
            ));
        }
        let published = profile_template_question(question_id).ok_or_else(|| {
            member_constraint_exception(
                PROFILE_QUESTIONS_MEMBER,
                &format!(
                    "every question must be a question the profile template asks, which \
                     {question_id} is not"
                ),
            )
        })?;
        let selected = update.selected_choice_ids.clone().unwrap_or_default();
        // A `SelectedChoiceIds` entry is a choice of the question it answers, and the
        // profile template's own catalog is the only place a client discovers those ids, so
        // an id that catalog does not offer selects nothing and is refused naming THAT id —
        // the one value of the request the caller has to drop — in the request's own order,
        // and nothing else about the question. `Reason` is carried holding no value: the
        // refusal is about one value inside the member rather than a finding about the
        // member, so there is nothing for a client to look in `Fields` for.
        if let Some(undefined) = selected
            .iter()
            .find(|choice_id| !published.offers_choice(choice_id))
        {
            return Err(unstated_reason_exception(format!(
                "Invalid {SELECTED_CHOICE_ID_SUBJECT} '{undefined}' provided."
            )));
        }
        let in_force: BTreeSet<String> = selected.into_iter().collect();
        // The published question states the most of its choices one answer selects
        // (`ProfileTemplateQuestion$MaxSelectedChoices`), so a selection past that bound
        // answers no question this template asks and is refused naming the question and the
        // bound it broke. Counted over the choices IN FORCE, because the selection is a set:
        // naming one choice twice selects it once.
        if let Some(exception) = selection_above_maximum(question_id, published, in_force.len()) {
            return Err(exception);
        }
        questions.insert(question_id.to_string(), in_force);
    }
    Ok(questions)
}

/// The modelled `ValidationException` (HTTP 400) a selection of more than
/// `MaxSelectedChoices` choices of ONE profile-template question is refused with, or `None`
/// when `selected` is within that question's published bound.
///
/// The sentence names the question whose selection broke the bound and the bound itself —
/// the two values the caller needs to fix the request — and nothing else; the envelope is
/// [`unstated_reason_exception`]'s, because the finding is about one value inside the member
/// rather than a per-field rule over the member.
///
/// Shared by both operations that record a profile's answers
/// ([`recorded_profile_questions`] is the one place either resolves them), so a create and
/// an update cannot bound a selection differently.
fn selection_above_maximum(
    question_id: &str,
    published: &ProfileTemplateQuestionEntry,
    selected: usize,
) -> Option<crate::ops::types::ValidationException> {
    let maximum = usize::try_from(published.max_selected_choices).unwrap_or(0);
    (selected > maximum).then(|| {
        unstated_reason_exception(format!(
            "SelectedChoiceIds for '{question_id}' exceeded maximum size of {}.",
            published.max_selected_choices
        ))
    })
}

/// The subject a refused profile-question choice is reported as: ONE entry of the member
/// that carries them (`ProfileQuestionUpdate$SelectedChoiceIds`), named in the lowerCamel
/// spelling this service states a value's own subject in, because the refusal is about one
/// selected choice and not about the list.
pub const SELECTED_CHOICE_ID_SUBJECT: &str = "selectedChoiceId";

/// The ids of the questions the published profile template asks an answer of, in the
/// template's own order: the questions a created profile has to answer.
///
/// A profile is built FROM that template, and the published template states per question
/// whether a profile has to answer it ([`ProfileTemplateQuestionEntry::answer_required`]):
/// the service names exactly those questions when it refuses a create that leaves one of
/// them unanswered. A question the template does not ask an answer of — one a profile may
/// answer in a later revision, and one answered by selecting none of its choices
/// (`MinSelectedChoices` `0`) — is answered by a request that leaves it out.
///
/// Read off [`PROFILE_TEMPLATE_QUESTIONS`] rather than restated, so a revision of the
/// template is a revision of what a profile has to answer.
pub fn answerable_template_questions() -> Vec<&'static str> {
    PROFILE_TEMPLATE_QUESTIONS
        .iter()
        .filter(|question| question.answer_required && question.min_selected_choices > 0)
        .map(|question| question.question_id)
        .collect()
}

/// Whether `answered` answers every question [`answerable_template_questions`] names.
pub fn answers_every_template_question(answered: &BTreeMap<String, BTreeSet<String>>) -> bool {
    answerable_template_questions()
        .iter()
        .all(|question_id| answered.contains_key(*question_id))
}

/// The modelled `ValidationException` (HTTP 400) a create of a profile that leaves one of
/// the published template's questions unanswered is refused with: the rule it broke, and the
/// questions the template asks an answer of, which is what it has to answer to satisfy it.
///
/// The envelope is [`unstated_reason_exception`]'s — the finding is about the request as a
/// whole rather than about one value of one member, so there is nothing for a client to
/// look in `Fields` for.
pub fn unanswered_questions_exception() -> crate::ops::types::ValidationException {
    unstated_reason_exception(format!(
        "All questions must be answered: [{}]",
        answerable_template_questions().join(", ")
    ))
}

/// `instant` as the number of nanoseconds since the epoch, which is how a stored instant
/// travels inside a cursor ([`encode_profile_next_token`]): the enumeration order a cursor
/// resumes is by the instant a profile was created, and the whole second a response reports
/// cannot tell two profiles created in the same second apart.
pub fn epoch_nanos(instant: SystemTime) -> u64 {
    instant
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since_epoch| {
            u64::try_from(since_epoch.as_nanos()).unwrap_or(u64::MAX)
        })
}

/// Where one profile sits in the order `ListProfiles` enumerates them in: the instant it
/// was created, the MOST RECENT first, and the `ProfileArn` that names it to order two
/// profiles created at the same instant.
///
/// `Reverse` over the instant is what makes the order descend while the key itself still
/// ascends, so a page is a contiguous run of the sorted keys and the cursor that resumes it
/// compares as a key ([`profile_list_key`]).
pub type ProfileListKey = (::std::cmp::Reverse<u64>, String);

/// The [`ProfileListKey`] of the profile `profile_arn` names, created at `created_at`.
///
/// The one place the key is built, so the order the store enumerates profiles in
/// ([`ComAmazonawsWellarchitectedWellarchitectedapiservicelambdaState::profile_order`]) and
/// the position a cursor carries cannot disagree.
pub fn profile_list_key(created_at: SystemTime, profile_arn: &str) -> ProfileListKey {
    (
        ::std::cmp::Reverse(epoch_nanos(created_at)),
        profile_arn.to_string(),
    )
}

/// `ProfileOwnerType$SELF`: a profile the CALLING account owns
/// (`smithy_query(query="shape", shape="ProfileOwnerType")`, which publishes `SELF` and
/// `SHARED`).
pub const PROFILE_OWNER_TYPE_SELF: &str = "SELF";

/// `ProfileOwnerType$SHARED`: a profile another account owns and shared with the caller.
pub const PROFILE_OWNER_TYPE_SHARED: &str = "SHARED";

/// `ProfileNotificationType$PROFILE_ANSWERS_UPDATED`: the profile a workload is reviewed
/// against has been revised since the workload's association pinned a version of it
/// (`smithy_query(query="shape", shape="ProfileNotificationType")`, which publishes
/// `PROFILE_ANSWERS_UPDATED` and `PROFILE_DELETED`).
///
/// The one type this emulator raises: a notification reports the version an association is
/// pinned at beside the version the profile is now at, and only a profile that still
/// resolves has a version to compare — an association naming a profile that is gone is
/// skipped rather than reported under the other member.
pub const PROFILE_NOTIFICATION_ANSWERS_UPDATED: &str = "PROFILE_ANSWERS_UPDATED";

/// `NotificationType$LENS_VERSION_UPGRADED`: the lens a resource's lens review is a review
/// of has published a version later than the one that review is pinned at
/// (`smithy_query(query="shape", shape="NotificationType")`, which publishes
/// `LENS_VERSION_UPGRADED` and `LENS_VERSION_DEPRECATED`).
///
/// The other member cannot arise from the state this emulator keeps: no lens in either half
/// of the catalog is ever retired — an AWS-official lens is one of the published aliases
/// ([`AWS_OFFICIAL_LENS_ALIASES`]) for the life of the process, and a custom lens's versions
/// only ever accumulate — so no lens review is a review of a deprecated lens.
pub const LENS_NOTIFICATION_VERSION_UPGRADED: &str = "LENS_VERSION_UPGRADED";

/// One stored Well-Architected Tool profile: the resource `CreateProfile` mints and
/// `GetProfile` reports.
///
/// The record holds what the request carried plus what the SERVICE owns — the ARN it
/// minted, the version it is at, the account it attributed the create to and when it
/// happened. The `Profile` shape is DERIVED from it by [`ProfileRecord::to_profile`], the
/// only place a response is built from this record, so a read cannot drift from what is
/// stored.
#[derive(Debug, Clone)]
pub struct ProfileRecord {
    pub profile_arn: String,
    pub profile_version: String,
    pub profile_name: String,
    pub profile_description: String,
    /// The profile's answered questions: `QuestionId` -> the choices selected for it.
    ///
    /// A `BTreeMap` because a profile records ONE answer per question — the modelled
    /// `Profile$ProfileQuestions` reports each question once — so the question answered is
    /// the key; what ORDER a read reports them in is the published template's, not this
    /// key's ([`ProfileRecord::profile_questions`]). The selection is a `BTreeSet`
    /// for the same reason: "The selected choices"
    /// (`ProfileQuestionUpdate$SelectedChoiceIds`) is the set of choices in force, so a
    /// choice is either selected or not and naming one twice selects it once.
    pub questions: BTreeMap<String, BTreeSet<String>>,
    pub owner: String,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// The profile's tags, by key — a `BTreeMap` so they are reported in one stable
    /// order, as a workload's and a review template's tags are held.
    pub tags: BTreeMap<String, String>,
    /// The revisions this profile was PUBLISHED AT BEFORE the one it is at now, oldest
    /// first.
    ///
    /// A profile is versioned and read AT a version (`GetProfileInput$ProfileVersion`), and
    /// a revision publishes a NEW version rather than replacing the one before it — a
    /// workload is reviewed against the version its association pinned
    /// ([`WorkloadProfileRecord::profile_version`]) and `UpgradeProfileVersion` is what
    /// moves it to a later one — so a version a revision moved the profile off stays
    /// readable, with the answers it was published with, until the profile itself is
    /// deleted. The version the profile is AT is the record's own members, so it is not
    /// among these: one place holds each version's content.
    ///
    /// A queue in PUBLICATION order, held at [`MAX_RETAINED_PROFILE_VERSIONS`] by the one
    /// place that writes it ([`ProfileRecord::publish_revision`]): a caller can revise a
    /// profile as often as it likes, so the history a profile carries is bounded and the
    /// OLDEST revision is what a further one displaces. The order is the publication order
    /// rather than the version's own text, because the version is a dotted number and its
    /// text does not sort by when it was published.
    pub prior_versions: VecDeque<ProfileRevision>,
}

/// The most PRIOR revisions of one profile this emulator keeps.
///
/// Every version a profile has been published at is readable (`GetProfile` takes a
/// `ProfileVersion`), and nothing in the model bounds how many a caller may publish —
/// `UpdateProfile` publishes one per revision — so this is this emulator's own ceiling on
/// the history one profile carries, the same reading as [`MAX_PROFILES`] for the profiles
/// themselves. It sits far above any realistic client workflow, so a caller never meets it
/// by accident, and it is what keeps a profile's own growth bounded however often it is
/// revised.
pub const MAX_RETAINED_PROFILE_VERSIONS: usize = 100;

/// One PUBLISHED revision of a profile: what the profile said at the version it was
/// published as.
///
/// It carries the version it was published as, the members a revision moves — the answers a
/// `ProfileQuestionUpdate` records and the description an update writes — and the instant
/// that revision was published at, which is the `UpdatedAt` a read of that version reports.
/// The members no revision can move (the ARN, the owner and the instant the profile was
/// created) are the profile's own and are read off the record itself, so a version read
/// cannot disagree with the profile it is a version of.
#[derive(Debug, Clone)]
pub struct ProfileRevision {
    pub profile_version: String,
    pub profile_name: String,
    pub profile_description: String,
    /// The answers this revision was published with, held exactly as
    /// [`ProfileRecord::questions`] holds the current ones.
    pub questions: BTreeMap<String, BTreeSet<String>>,
    pub updated_at: SystemTime,
}

impl ProfileRecord {
    /// The `Profile` shape `GetProfile` returns.
    pub fn to_profile(&self) -> Profile {
        Profile {
            profile_arn: Some(self.profile_arn.clone()),
            profile_version: Some(self.profile_version.clone()),
            profile_name: Some(self.profile_name.clone()),
            profile_description: Some(self.profile_description.clone()),
            profile_questions: Some(self.profile_questions()),
            owner: Some(self.owner.clone()),
            // Reported at the whole second the instant falls in
            // ([`whole_second_timestamp`]), the granularity this service reports an instant
            // at.
            created_at: Some(whole_second_timestamp(self.created_at)),
            updated_at: Some(whole_second_timestamp(self.updated_at)),
            // "The ID assigned to the share invitation": only a profile reached THROUGH a
            // share invitation carries one. An invitation is offered to the principal a
            // profile was shared with, and this emulator attributes every request to the
            // one account that owns the profiles it holds, so a profile read here is never
            // reached through one.
            share_invitation_id: None,
            // The tag map the profile carries, empty when it carries none: the
            // `@length(min: 1)` on `TagMap` constrains the tags a REQUEST supplies, not
            // what a projection of the stored profile reports.
            tags: Some(self.tags.clone().into_iter().collect()),
        }
    }

    /// The `Profile` a read of this profile AT `profile_version` reports, or `None` for a
    /// version it was never published at.
    ///
    /// The version the profile is at reports the profile itself; an earlier one reports the
    /// revision that version was published with ([`Self::prior_versions`]) — its own
    /// answers, its own text and the instant it was published at — beside the members no
    /// revision moves. The one place a version is resolved, so `GetProfile` cannot answer a
    /// version the store does not hold, or refuse one it does.
    pub fn to_profile_at(&self, profile_version: &str) -> Option<Profile> {
        if profile_version == self.profile_version {
            return Some(self.to_profile());
        }
        let revision = self
            .prior_versions
            .iter()
            .find(|revision| revision.profile_version == profile_version)?;
        Some(Profile {
            profile_version: Some(profile_version.to_string()),
            profile_name: Some(revision.profile_name.clone()),
            profile_description: Some(revision.profile_description.clone()),
            profile_questions: Some(profile_questions_of(&revision.questions)),
            updated_at: Some(whole_second_timestamp(revision.updated_at)),
            ..self.to_profile()
        })
    }

    /// Record the revision this profile is at now, so the version it was published as stays
    /// readable once the profile moves on from it.
    ///
    /// Called by the one operation that revises a profile (`UpdateProfile`) BEFORE it
    /// writes the new content, so what is kept is the revision the profile is moving off.
    /// The history is held at [`MAX_RETAINED_PROFILE_VERSIONS`] by dropping the OLDEST
    /// revision, so a profile revised without end carries a bounded history.
    pub fn publish_revision(&mut self) {
        self.prior_versions.push_back(ProfileRevision {
            profile_version: self.profile_version.clone(),
            profile_name: self.profile_name.clone(),
            profile_description: self.profile_description.clone(),
            questions: self.questions.clone(),
            updated_at: self.updated_at,
        });
        while self.prior_versions.len() > MAX_RETAINED_PROFILE_VERSIONS {
            self.prior_versions.pop_front();
        }
    }

    /// The `ProfileSummary` projection the profile LIST reports
    /// (`ListProfilesOutput$ProfileSummaries`), so one place decides how a stored profile
    /// is summarised.
    ///
    /// `ProfileSummary` is its own structure (`smithy_query(query="shape",
    /// shape="ProfileSummary")`) carrying the members it declares and no other: the
    /// questions, the tags and the share invitation `Profile` also carries are NOT among
    /// them. Every member it does declare is read off the same record [`Self::to_profile`]
    /// reads, so a listed profile cannot disagree with a read of it.
    pub fn to_summary(&self) -> ProfileSummary {
        ProfileSummary {
            profile_arn: Some(self.profile_arn.clone()),
            profile_version: Some(self.profile_version.clone()),
            profile_name: Some(self.profile_name.clone()),
            profile_description: Some(self.profile_description.clone()),
            owner: Some(self.owner.clone()),
            created_at: Some(whole_second_timestamp(self.created_at)),
            updated_at: Some(whole_second_timestamp(self.updated_at)),
        }
    }

    /// Whether this profile is owned by `account`, which is what a `ProfileOwnerType` of
    /// [`PROFILE_OWNER_TYPE_SELF`] selects — the complement,
    /// [`PROFILE_OWNER_TYPE_SHARED`], being a profile another account owns and shared
    /// with the caller. `Profile$Owner` is the account that created it, so ownership is
    /// decided by that member rather than by where the record is held.
    pub fn owned_by(&self, account: &str) -> bool {
        self.owner == account
    }

    /// The stored questions as the modelled `Profile$ProfileQuestions` carries them.
    ///
    /// `QuestionTitle`, `QuestionDescription`, `QuestionChoices`, `MinSelectedChoices`
    /// and `MaxSelectedChoices` describe the question itself, and the service reads them
    /// off the profile TEMPLATE it publishes (the same members on
    /// `ProfileTemplateQuestion` — `smithy_query(query="shape",
    /// shape="ProfileTemplateQuestion")`), so they are read off this emulator's published
    /// template ([`profile_template_question`]) rather than restated here: what the
    /// profile itself records is the question it answers and the choices selected for it.
    /// Every question a profile records is one that template asks WHEN IT IS RECORDED —
    /// both writers resolve the identifier against it ([`recorded_profile_questions`]) — so
    /// the published row is there to read; the members stay optional because the modelled
    /// shape declares them so, and nothing is invented for a row a later revision of the
    /// template no longer carries.
    ///
    /// The rows are the questions this profile ANSWERS — the published questionnaire is
    /// what they are answers to, so they are reported in that questionnaire's order
    /// ([`PROFILE_TEMPLATE_QUESTIONS`], the order `GetProfileTemplate` lists them in), but a
    /// question the profile holds no answer to is no answer of this profile and has no row:
    /// a client discovers the questions a profile has not answered, and the catalog it
    /// answers them from, by reading the published template. The map a profile stores is
    /// keyed by `QuestionId`, so that key order is the store's own and not an order to
    /// report; a stored answer the template no longer asks has no position in it and follows
    /// after, in key order, rather than being dropped.
    pub fn profile_questions(&self) -> Vec<ProfileQuestion> {
        profile_questions_of(&self.questions)
    }

    /// The `Profile` the operation that REVISES this profile answers with: the profile as it
    /// now stands, reporting the questions that revision answered in answer form ahead of the
    /// questionnaire a read projects ([`revised_profile_questions`]).
    ///
    /// `recorded` is what the revision answered, each question with the choices the request
    /// named for it. Every other member is the one [`Self::to_profile`] reports, so the write
    /// path and a later read cannot disagree about anything but which questions are reported
    /// and how much of the published catalog is reported beside them.
    pub fn to_revised_profile(&self, recorded: &[(String, Vec<String>)]) -> Profile {
        Profile {
            profile_questions: Some(revised_profile_questions(&self.questions, recorded)),
            ..self.to_profile()
        }
    }

    /// The questions as [`parameter_fingerprint`] input: the NORMALIZED question map, so
    /// two `CreateProfile` requests fingerprint alike exactly when they would record the
    /// same selections — the order the questions arrive in, and a choice named twice, do
    /// not make a different request.
    pub fn question_fingerprint(&self) -> ::serde_json::Value {
        ::serde_json::json!(self
            .questions
            .iter()
            .map(|(question_id, selected)| (
                question_id.clone(),
                selected.iter().cloned().collect::<Vec<String>>()
            ))
            .collect::<BTreeMap<String, Vec<String>>>())
    }
}

/// `answered` as the modelled `Profile$ProfileQuestions` carries it — the projection
/// [`ProfileRecord::profile_questions`] documents, written over a question map rather than
/// over a record so a read of the version a profile is AT and a read of an earlier one
/// ([`ProfileRecord::to_profile_at`]) report their answers the same way.
///
/// One row per question `answered` holds an answer to, and none for a question it does not:
/// the member carries the profile's answers, and a question nothing has answered is not one
/// of them — not even as an empty row — while a question answered by selecting none of its
/// choices IS one and is reported with its selection empty. The published text beside each
/// row (the title, the description, the choice catalog and the selection bounds) is read off
/// the template rather than stored, so a row cannot disagree with the question it answers.
pub fn profile_questions_of(answered: &BTreeMap<String, BTreeSet<String>>) -> Vec<ProfileQuestion> {
    let asked = PROFILE_TEMPLATE_QUESTIONS.iter().filter_map(|question| {
        answered
            .get_key_value(question.question_id)
            .map(|(question_id, selected)| (question_id.clone(), selected.clone(), Some(question)))
    });
    let unasked = answered
        .iter()
        .filter(|(question_id, _)| profile_template_question(question_id).is_none())
        .map(|(question_id, selected)| (question_id.clone(), selected.clone(), None));
    asked
        .chain(unasked)
        .map(|(question_id, selected, published)| ProfileQuestion {
            question_id: Some(question_id),
            selected_choice_ids: Some(selected.into_iter().collect()),
            question_title: published.map(|question| question.title.to_string()),
            question_description: published.map(|question| question.description.to_string()),
            question_choices: published.map(ProfileTemplateQuestionEntry::choice_catalog),
            min_selected_choices: published.map(|question| question.min_selected_choices),
            max_selected_choices: published.map(|question| question.max_selected_choices),
        })
        .collect()
}

/// The `Profile$ProfileQuestions` the WRITE path reports
/// (`UpdateProfileOutput$Profile$ProfileQuestions`): the questions the revision ANSWERED
/// first, in the order the request answered them and in ANSWER form, then the profile's
/// other answered questions as a read projects them ([`profile_questions_of`]).
///
/// An answer form row carries the question it answers and the choices now in force for it and
/// nothing else: the members that describe the question itself — its title, its guidance, the
/// choices it offers and its selection bounds — are published catalog content a client reads
/// through the template or through a read of the profile, so the row the revision answers
/// with carries none of them. They stay absent rather than empty, which the modelled shape
/// allows by declaring every one of them optional (`smithy_query(query="shape",
/// shape="ProfileQuestion")`).
///
/// `recorded` is what the request answered, each question with the choices it named for it in
/// the request's own order; the selection reported is those choices that are IN FORCE for the
/// question afterwards, read from the profile's stored answers, so the reply reports what a
/// later read reports and not an echo of the request. A question the profile holds no answer
/// to has nothing to report and has no row.
pub fn revised_profile_questions(
    answered: &BTreeMap<String, BTreeSet<String>>,
    recorded: &[(String, Vec<String>)],
) -> Vec<ProfileQuestion> {
    let answers = recorded.iter().filter_map(|(question_id, selected)| {
        let in_force = answered.get(question_id)?;
        let mut reported: Vec<String> = Vec::with_capacity(in_force.len());
        for choice_id in selected {
            if in_force.contains(choice_id) && !reported.contains(choice_id) {
                reported.push(choice_id.clone());
            }
        }
        Some(ProfileQuestion {
            question_id: Some(question_id.clone()),
            selected_choice_ids: Some(reported),
            question_title: None,
            question_description: None,
            question_choices: None,
            min_selected_choices: None,
            max_selected_choices: None,
        })
    });
    let untouched = profile_questions_of(answered).into_iter().filter(|question| {
        question.question_id.as_ref().is_none_or(|question_id| {
            !recorded
                .iter()
                .any(|(answered_id, _)| answered_id == question_id)
        })
    });
    answers.chain(untouched).collect()
}
