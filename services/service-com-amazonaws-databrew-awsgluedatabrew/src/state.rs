// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-databrew-awsgluedatabrew service.
//!
//! DataBrew addresses datasets and jobs by NAME (scoped to the caller's
//! account/region), and a job run by its job's name plus the minted run id, so the
//! maps below are keyed exactly that way. Everything an operation answers with is
//! computed from these records — the handlers hold no state of their own.
//!
//! Besides the records this module carries the few derivations several handlers
//! share (the caller's principal and region, a resource ARN, the `Source` a stored
//! `Input` implies, name validation and page tokens). They live here rather than in
//! one operation's file because `src/lib.rs` is generated and cannot declare another
//! module, and because every one of them is a property of the stored record.

use std::collections::{BTreeMap, HashMap};
use std::ops::Bound;
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    DataCatalogOutput, Dataset, DatabaseOutput, FormatOptions, Input, Job, JobRun, JobSample,
    Output, PathOptions, ProfileConfiguration, Project, Recipe, RecipeReference, RecipeStep,
    S3Location, Sample, Schedule, ValidationConfiguration,
};

/// The DATA PROFILE a run of a profile job computes from the rows it read, and the JSON
/// document it is written as.
pub mod data_profile;
/// The `FormatOptions` a dataset's data is interpreted with, as its record holds them.
pub mod dataset_format;
/// The write PROBE performed against the encryption key a job names, before the job is
/// stored.
pub mod job_encryption;
/// What a recipe job RUN does: reads the dataset's object, applies the recipe version's
/// steps and writes the result to the job's outputs.
pub mod job_execution;
/// The transformations a recipe's steps name, applied to a read table.
pub mod recipe_steps;
/// The READ of the dataset's object a project's session performs when the project is created
/// over it.
pub mod project_dataset_object;
/// The tabular value a dataset's object holds and a job's output is written from.
pub mod tabular_data;

/// The data-quality RULESET a profile job validates a dataset against: the record a
/// ruleset write stores and the reads of it answer from.
pub mod rulesets;

/// Which DataBrew resource a caller-supplied resource ARN addresses, and the tag map that
/// resource carries.
pub mod tagged_resources;

pub use dataset_format::effective_format_options;
pub use recipe_steps::recipe_step_error_message;
pub use rulesets::{
    stored_rules, target_arn_not_a_dataset_message, targeted_dataset_name,
    unbound_substitution_message, RulesetRecord,
};
pub use tagged_resources::{
    addressed_resource, resource_arn_not_a_resource_message, tag_count_after,
    too_many_tags_message, AddressedResource, ResourceKind, EVERY_RESOURCE_KIND,
    MAX_TAGS_PER_RESOURCE,
};

/// The forms DataBrew words a NOT-FOUND refusal in, each the whole sentence around the
/// resource kind and the identifier the request carried.
///
/// Which form a refusal takes is decided by the resource kind ([`kind_not_found_form`])
/// and, at the sites whose recorded wording differs from their kind's, by the site
/// ([`SITE_NOT_FOUND_FORMS`]). The forms themselves live here once, so two refusals in one
/// form cannot drift apart in anything but the kind and the identifier they name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NotFoundForm {
    /// The bare predicate: the kind, the identifier and `not found`, with no terminating
    /// period (`Schedule nightly not found`).
    ShortPredicate,
    /// The service's sentence form: the capitalised kind, the identifier and the predicate,
    /// ended with a period (`Dataset orders wasn't found.`).
    KindSentence,
    /// That same sentence without its terminating period (`Recipe orders wasn't found`).
    KindPredicate,
    /// The capitalised kind, the identifier and the past-tense predicate, with no
    /// terminating period (`Dataset orders was not found`).
    KindPastPredicate,
    /// The definite article with the kind in LOWER case, ended with a period (`The project
    /// orders wasn't found.`).
    ArticleSentence,
    /// That same sentence without its terminating period (`The project orders wasn't
    /// found`).
    ArticlePredicate,
    /// The whole sentence FIXED: the refusal is about the resource a caller-supplied ARN
    /// addressed, and it names neither the kind nor the identifier that ARN carries
    /// (`Resource was not found`), with no terminating period.
    AddressedResourceFixed,
}

impl NotFoundForm {
    /// Whether this form is a full SENTENCE — one DataBrew ends with a period — rather
    /// than the bare predicate forms it words without punctuation.
    ///
    /// The punctuation belongs to the form rather than to the predicate, so every refusal
    /// DataBrew states about a kind in one form is punctuated alike: the not-found
    /// sentence and the already-exists sentence of one kind either both end in a period or
    /// neither does ([`already_exists_message`]).
    fn ends_in_a_period(self) -> bool {
        match self {
            NotFoundForm::KindSentence | NotFoundForm::ArticleSentence => true,
            NotFoundForm::ShortPredicate
            | NotFoundForm::KindPredicate
            | NotFoundForm::KindPastPredicate
            | NotFoundForm::ArticlePredicate
            | NotFoundForm::AddressedResourceFixed => false,
        }
    }
}

/// `form`'s sentence about `kind`'s `identifier`: the kind as DataBrew names it in prose,
/// capitalised (`Dataset`, `Job`, `Recipe`, `Schedule`), and the identifier the request
/// looked the resource up by.
fn stated_not_found(form: NotFoundForm, kind: &str, identifier: &str) -> String {
    match form {
        NotFoundForm::ShortPredicate => format!("{kind} {identifier} not found"),
        NotFoundForm::KindSentence => format!("{kind} {identifier} wasn't found."),
        NotFoundForm::KindPredicate => format!("{kind} {identifier} wasn't found"),
        NotFoundForm::KindPastPredicate => format!("{kind} {identifier} was not found"),
        NotFoundForm::ArticleSentence => {
            format!("The {} {identifier} wasn't found.", kind.to_lowercase())
        }
        NotFoundForm::ArticlePredicate => {
            format!("The {} {identifier} wasn't found", kind.to_lowercase())
        }
        // Neither the kind nor the identifier is interpolated: this form IS the whole
        // sentence, which is why a site worded in it reports nothing the request carried.
        NotFoundForm::AddressedResourceFixed => "Resource was not found".to_string(),
    }
}

/// The resource kinds whose refusals DataBrew words in a form OTHER than its default
/// sentence (`Dataset orders wasn't found.`, `Dataset orders already exists.`), and the
/// not-found form each of them takes:
///
/// * the SHORT form — the kind, the identifier the request carried and the bare predicate,
///   with no terminating period (`Schedule nightly not found`, `Schedule nightly already
///   exists`);
/// * the definite-article sentence, with the kind spelled in LOWER case (`The project
///   orders wasn't found.`);
/// * the kind sentence WITHOUT its terminating period (`Ruleset orders wasn't found`).
///
/// The wording belongs to the RESOURCE the request addressed rather than to the operation
/// that addressed it, so one kind reads the same from every lookup and every create that
/// names it — a read, an update, a delete — and an operation added on a kind listed here
/// states what the kind's existing operations state without a case of its own. A kind off
/// this table takes the default sentence. A recipe addressed together with a version is
/// worded by the pair sentence [`recipe_version_not_found_message`] builds instead.
const KIND_NOT_FOUND_FORMS: [(&str, NotFoundForm); 3] = [
    ("Schedule", NotFoundForm::ShortPredicate),
    ("Project", NotFoundForm::ArticleSentence),
    ("Ruleset", NotFoundForm::KindPredicate),
];

/// The form `kind`'s own not-found refusals are worded in, wherever the kind is looked up
/// by name: the form [`KIND_NOT_FOUND_FORMS`] records for it, else the capitalised
/// bare-kind sentence every other kind takes.
fn kind_not_found_form(kind: &str) -> NotFoundForm {
    KIND_NOT_FOUND_FORMS
        .iter()
        .find(|(about, _)| *about == kind)
        .map_or(NotFoundForm::KindSentence, |(_, form)| *form)
}

/// Whether DataBrew punctuates its refusals about `kind` with a terminating period — the
/// property of the form [`KIND_NOT_FOUND_FORMS`] records for it, which is the punctuation
/// that kind's already-exists sentence takes too.
fn stated_with_a_period(kind: &str) -> bool {
    kind_not_found_form(kind).ends_in_a_period()
}

/// The message DataBrew answers a `ResourceNotFoundException` with: the kind of
/// resource the lookup addressed, the identifier the request carried for it, and the
/// predicate stating it was not found.
///
/// The sentence the model documents on the error SHAPE ("One or more resources can't
/// be found.") describes the error class, not the message a particular lookup
/// answers with: DataBrew builds that message from the request, so a client can tell
/// which resource was missing, and of which kind. `kind` is the resource kind as
/// DataBrew names it in prose, capitalised (`Dataset`, `Job`, `Recipe`, `Schedule`);
/// `identifier` is what the request looked the resource up by. The sentence is the one
/// DataBrew words that kind's refusals with ([`kind_not_found_form`]) — which is what
/// every lookup of a kind states, bar the few SITES recorded wording it differently
/// ([`not_found_message_stated_by`]).
pub fn not_found_message(kind: &str, identifier: &str) -> String {
    stated_not_found(kind_not_found_form(kind), kind, identifier)
}

/// The refusal SITES — the operation stating the refusal, together with the resource kind
/// it addressed — whose recorded not-found wording is NOT the form their kind's own lookups
/// state ([`kind_not_found_form`]), and the form each of them states instead.
///
/// A kind's sentence is a property of the RESOURCE, and almost every refusal is worded by
/// the kind alone — but not quite every one: the recipe PUBLISH states the recipe sentence
/// without its terminating period while every recipe read ends in one, the operations that
/// address a job's RUNS state a missing JOB with the definite article and the kind in lower
/// case where every lookup of the job itself states the bare kind (the run READ, the run
/// LISTING and the run START ending in a period and the run STOP not), and the
/// project-session START states
/// the project sentence without its terminating period while every project read ends in one,
/// and the ruleset writes and listings that resolve the DATASET a ruleset targets state a
/// missing dataset in the past tense where every dataset
/// lookup states `wasn't found.`, and the profile-job create that resolves the dataset it
/// profiles states the dataset sentence without its terminating period where every dataset
/// lookup ends in one. What decides those is therefore the site the refusal is
/// stated at, and a site off this list keeps its kind's form, so one row here can never
/// reword another operation.
///
/// The run sites are the operations that address a job's RUNS rather than the job's own
/// definition — the operations the model binds under the job's run collection
/// (`GET /jobs/{Name}/jobRuns`, `GET /jobs/{Name}/jobRun/{RunId}`,
/// `POST /jobs/{Name}/jobRun/{RunId}/stopJobRun`) and the run START bound beside it
/// (`POST /jobs/{Name}/startJobRun`), which mints a run rather than reading the job. An
/// operation bound at the job's own definition (`/jobs/{Name}`) is no run site and keeps
/// the job kind's own sentence.
///
/// The TAG-plane sites are the operations the model binds at `/tags/{ResourceArn}`: they
/// address their resource by ARN rather than by name, and their refusal is the fixed
/// sentence about the resource that ARN addressed, naming neither the kind nor the name the
/// ARN carries. A row's kind is therefore `None` — the form answers for EVERY kind an ARN
/// can address, since the kind is no part of what it states.
const SITE_NOT_FOUND_FORMS: [(&str, Option<&str>, NotFoundForm); 12] = [
    ("PublishRecipe", Some("Recipe"), NotFoundForm::KindPredicate),
    ("DescribeJobRun", Some("Job"), NotFoundForm::ArticleSentence),
    ("ListJobRuns", Some("Job"), NotFoundForm::ArticleSentence),
    ("StartJobRun", Some("Job"), NotFoundForm::ArticleSentence),
    ("StopJobRun", Some("Job"), NotFoundForm::ArticlePredicate),
    (
        "StartProjectSession",
        Some("Project"),
        NotFoundForm::ArticlePredicate,
    ),
    (
        "CreateRuleset",
        Some("Dataset"),
        NotFoundForm::KindPastPredicate,
    ),
    (
        "ListRulesets",
        Some("Dataset"),
        NotFoundForm::KindPastPredicate,
    ),
    (
        "CreateProfileJob",
        Some("Dataset"),
        NotFoundForm::KindPredicate,
    ),
    (
        "ListTagsForResource",
        None,
        NotFoundForm::AddressedResourceFixed,
    ),
    ("TagResource", None, NotFoundForm::AddressedResourceFixed),
    ("UntagResource", None, NotFoundForm::AddressedResourceFixed),
];

/// The message the refusal STATED BY `operation` about `kind`'s `identifier` answers with:
/// the form that SITE words such a refusal in ([`SITE_NOT_FOUND_FORMS`]), else the form the
/// kind's own lookups state ([`not_found_message`]).
///
/// `operation` is the modelled operation name the refusal is stated by. An operation whose
/// refusal of a kind is worded like every other lookup of that kind needs no row and calls
/// [`not_found_message`] directly, so the few sites recorded saying something else are the
/// only ones that name themselves. A row that names no kind words every kind's miss alike,
/// which is what a site addressing its resource by ARN states.
pub fn not_found_message_stated_by(operation: &str, kind: &str, identifier: &str) -> String {
    let form = SITE_NOT_FOUND_FORMS
        .iter()
        .find(|(stated_by, about, _)| {
            *stated_by == operation && about.is_none_or(|about| about == kind)
        })
        .map_or_else(|| kind_not_found_form(kind), |(_, _, form)| *form);
    stated_not_found(form, kind, identifier)
}

/// The message a lookup that addressed a (recipe, VERSION) pair answers its
/// `ResourceNotFoundException` with: the recipe name the request carried and the
/// version identifier that was looked up, which is a different sentence from the
/// single-resource one [`not_found_message`] builds.
///
/// A recipe is versioned, so an operation that takes a `RecipeVersion` never looks a
/// recipe up on its own: it resolves the pair, and the message names both halves so a
/// client can tell "no such recipe" from "that recipe holds no such version".
pub fn recipe_version_not_found_message(name: &str, version: &str) -> String {
    format!("The recipe {name} for version {version} wasn't found.")
}

/// The message a lookup of a RUN of an existing job answers its
/// `ResourceNotFoundException` with: the job name the request carried and the run id it
/// asked for, which is a different sentence from the single-resource one
/// [`not_found_message`] builds.
///
/// A run has no identity of its own — it is addressed by its job's name AND the minted run
/// id (model: `DescribeJobRun`/`StopJobRun` bind both `Name` and `RunId` as required path
/// labels) — so the resource that could not be resolved is the PAIR, and the sentence names
/// both halves, exactly as the (recipe, version) pair sentence
/// ([`recipe_version_not_found_message`]) does. A client polling a run therefore keeps the
/// run id it asked for in the message.
///
/// This is the sentence for a run of a job that EXISTS. A lookup whose JOB does not exist
/// never gets as far as the pair: it is refused about the JOB NAME the request carried, in
/// the form that site words a job miss in ([`not_found_message_stated_by`]).
pub fn job_run_not_found_message(job_name: &str, run_id: &str) -> String {
    format!("Job Run with job name: {job_name} and runId: {run_id} was not found.")
}

/// The `ErrorMessage` a PER-ITEM version failure reports for a version the recipe does
/// not hold: the recipe name the request carried and the version identifier that item
/// asked for.
///
/// A batch version delete reports each version's failure as an item of its own rather
/// than refusing the whole request, and the item's sentence states the pair it could
/// not resolve the same way a single lookup does — but in the per-item wording recorded
/// for this operation, which names the version without the `for` of
/// [`recipe_version_not_found_message`].
pub fn recipe_version_item_not_found_message(name: &str, version: &str) -> String {
    format!("The recipe {name} version {version} wasn't found.")
}

/// The `ErrorMessage` a per-item version failure reports for a version a PROJECT is
/// developing: the recipe the request addressed, the version identifier the item asked
/// for, and the project that holds it, read from state.
///
/// A project develops its recipe's working version, so that version cannot be deleted
/// while the project exists; the sentence names the (recipe, version) pair that is held
/// and then the project holding it, so a client reading a 200 with partial failures can
/// tell WHICH recipe version survived and what to delete first.
pub fn recipe_version_used_by_project_message(name: &str, version: &str, project: &str) -> String {
    recipe_version_used_by_message(name, version, "project", project)
}

/// The `ErrorMessage` a per-item version failure reports for a version a JOB runs: the
/// recipe the request addressed, the version identifier the item asked for, and the job
/// whose recipe reference names it.
///
/// A job runs one version of one recipe (model: `Job$RecipeReference`), so a version a
/// job references cannot be deleted out from under it. The sentence is the one
/// [`recipe_version_used_by_project_message`] states, for a holder that is a job.
pub fn recipe_version_used_by_job_message(name: &str, version: &str, job: &str) -> String {
    recipe_version_used_by_message(name, version, "job", job)
}

/// The one sentence every "this recipe version is still held" refusal states: the recipe
/// name and the version identifier the request addressed, the kind of resource holding
/// that version, and its name — every part read from the request or from state.
fn recipe_version_used_by_message(
    name: &str,
    version: &str,
    holder_kind: &str,
    holder: &str,
) -> String {
    format!("Recipe {name} version {version} are used by {holder_kind} {holder}.")
}

/// The message `DeleteRecipeVersion` refuses the working draft with: the operation does
/// not delete that version, stated as DataBrew's own sentence about the identifier this
/// operation will not take.
///
/// The sentence has NO variable part — it names neither the recipe, nor the versions the
/// recipe holds, nor the number the draft currently carries; the alias in it is the
/// literal identifier the refusal is about, not a value echoed from the request. The
/// single-version delete states that this version is not deletable through it, where the
/// per-item failure of the batch operation states the ORDERING rule instead
/// ([`working_version_not_last_item_message`]), so the two operations keep saying
/// different things about the same version.
pub fn working_version_delete_refused_message() -> String {
    format!("Recipe version {LATEST_WORKING} is not allowed to be deleted")
}

/// The `ErrorMessage` a per-item version failure of the BATCH delete reports for the
/// working draft of a recipe that still holds other versions: the recipe name the request
/// addressed and the version identifier that item asked for, then the ordering rule.
///
/// "The LATEST_WORKING version will only be deleted if the recipe has no other versions"
/// (model: `BatchDeleteRecipeVersion`), so the batch operation reports the draft as a
/// partial failure that states WHAT clears it — delete the other versions and ask again —
/// and names the pair it is about, since one request's `Errors` can carry several items.
pub fn working_version_not_last_item_message(name: &str, version: &str) -> String {
    format!(
        "Recipe {name} version {version} can only be deleted if all other versions got \
         deleted."
    )
}

/// The message a schedule write answers its refusal with when a name in `JobNames`
/// resolves to no job: the fixed `Job ` / ` not found` text, with the name the request
/// carried, so a client can tell WHICH of the jobs it named does not exist.
///
/// A schedule runs the jobs it names, so a name that resolves to no job is reported as
/// the miss it is, in DataBrew's `<resource> <identifier> not found` phrasing, rather
/// than as a nameless complaint about the member.
pub fn job_not_found_message(name: &str) -> String {
    format!("Job {name} not found")
}

/// The message DataBrew answers a `ConflictException` with when a create names a
/// resource that already exists: the resource kind, capitalised, and the name the
/// request carried, so the message states which resource conflicted. The predicate is
/// the one DataBrew words that kind's refusals with ([`KIND_NOT_FOUND_FORMS`]).
pub fn already_exists_message(kind: &str, name: &str) -> String {
    if stated_with_a_period(kind) {
        format!("{kind} {name} already exists.")
    } else {
        format!("{kind} {name} already exists")
    }
}

/// The message `CreateProject` answers its `ConflictException` with when the recipe the
/// create names is already developed in another project: DataBrew's own sentence for
/// this refusal, which names the recipe the request carried, the ONE project that
/// already holds it, and the step that clears the refusal.
///
/// The sentence the model documents on the error SHAPE ("Updating or deleting a
/// resource can cause an inconsistent state.") describes the error class, and the error
/// shape carries no per-resource member, so the message is the only detail a client can
/// tell this 409 by. The project is named in the SINGULAR because a recipe belongs to at
/// most one project (model: `Recipe$ProjectName` is a single name), so there is never
/// more than one holder to report, and the remediation clause states the rule the caller
/// ran into: a recipe may be part of only one project.
pub fn recipe_already_in_project_message(recipe_name: &str, project_name: &str) -> String {
    format!(
        "The recipe {recipe_name} is already associated with project {project_name}. \
         Choose a recipe that isn't already part of a project."
    )
}

/// The message `DeleteDataset` answers its `ConflictException` with when a project was
/// created against the dataset the request addresses: DataBrew's own per-resource
/// sentence, which names the dataset, the ONE project that acts upon it, and the step
/// that clears the refusal.
///
/// The sentence the model documents on the error SHAPE ("Updating or deleting a
/// resource can cause an inconsistent state.") describes the error class, and the
/// message is the only detail this error carries about which resource pinned which —
/// there is no per-resource member on the error shape — so a client that tells this 409
/// from any other 409 reads the message. The project is named in the SINGULAR because
/// DataBrew's sentence is: a dataset several projects act upon reports the first of
/// them in name order, and the delete runs into the same refusal for the next one until
/// every project naming the dataset is gone.
pub fn dataset_in_use_by_project_message(dataset_name: &str, project_name: &str) -> String {
    format!(
        "The dataset {dataset_name} is used in project {project_name}. To delete this \
         dataset, first delete the associated project."
    )
}

/// The message `StartProjectSession` answers its `ConflictException` with when the
/// project it addresses is already being worked on in a session: DataBrew's own sentence
/// about the project the request named and the holder of the session that blocks it.
///
/// The sentence the model documents on the error SHAPE ("Updating or deleting a resource
/// can cause an inconsistent state.") describes the error class, and the shape carries no
/// per-resource member, so the message is the only detail a client can tell this 409 by.
/// Its variable parts are the project name the request carried and the principal holding
/// the session, read from the stored session ([`ProjectSession::opened_by`]) — which is
/// what a client needs in order to know who to ask, since the start that clears the
/// refusal takes the session away from them (model:
/// `StartProjectSessionRequest$AssumeControl`).
pub fn session_held_message(project_name: &str, opened_by: &str) -> String {
    format!("The project {project_name} is already in use by {opened_by}.")
}

/// The message `SendProjectSessionAction` answers its `ConflictException` with when the
/// project it addresses holds no open interactive session: DataBrew's own sentence about
/// the project the request named, whose only variable part is that name.
///
/// An action "will be performed on this session" (model:
/// `SendProjectSessionActionRequest$ClientSessionId`), so a project nobody has opened a
/// session on has nothing to perform the action in — which the sentence states as the
/// project being CLOSED, the condition a `StartProjectSession` clears. The sentence the
/// model documents on the error SHAPE ("Updating or deleting a resource can cause an
/// inconsistent state.") describes the error class, and the shape carries no per-resource
/// member, so the message is the only detail a client can tell this 409 by — and what lets
/// it tell "open a session first" from the 404 of a project that does not exist.
pub fn session_closed_message(project_name: &str) -> String {
    format!("The project {project_name} was closed.")
}

/// The region an ARN carries when the request's SigV4 scope names none.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The service principal a role must let assume it to be a role DataBrew runs a job as.
///
/// A job's `RoleArn` is "the IAM role to be assumed when DataBrew runs the job" (model:
/// `CreateRecipeJobRequest$RoleArn`), and the principal that assumes it is this service.
pub const SERVICE_PRINCIPAL: &str = "databrew.amazonaws.com";

/// The message DataBrew answers its `ValidationException` with for a job whose data
/// access role does not let this service assume it: the service's own sentence, with the
/// role ARN the REQUEST carried as its variable part, so a client can tell which value
/// was refused.
///
/// The sentence the model documents on the error SHAPE ("The input parameters for this
/// request failed validation.") describes the error class rather than this refusal, and
/// the error carries no per-member field, so the message is the only detail a client has.
pub fn untrusted_role_message(role_arn: &str) -> String {
    format!("DataBrew is not a trusted entity for the data access role {role_arn}.")
}

/// The message DataBrew answers its `ValidationException` with when a job create selects
/// no output at all: every modelled output list (`Outputs`, `DataCatalogOutputs`,
/// `DatabaseOutputs`) is absent, so the job has nowhere to write and DataBrew refuses it
/// rather than creating a job whose run can produce nothing.
pub const NO_OUTPUTS_SELECTED_MESSAGE: &str = "No outputs were selected for this job.";

/// Whether a job write selects NOWHERE to write: each of the three modelled output lists
/// (`Outputs`, `DataCatalogOutputs`, `DatabaseOutputs`) is absent or carries no entry.
///
/// A job's purpose is the objects its runs write, so a write that leaves it with no output
/// at all is refused ([`NO_OUTPUTS_SELECTED_MESSAGE`]) rather than stored as a job whose
/// run can produce nothing. An empty list selects no output exactly as an absent one does
/// (the modelled lists are `len 1..`), so the two are judged alike — and the question is
/// asked by every operation that STORES a recipe job's outputs, the create and the update,
/// so neither can admit a job the other refuses.
pub fn selects_no_output(
    outputs: Option<&[Output]>,
    data_catalog_outputs: Option<&[DataCatalogOutput]>,
    database_outputs: Option<&[DatabaseOutput]>,
) -> bool {
    outputs.unwrap_or_default().is_empty()
        && data_catalog_outputs.unwrap_or_default().is_empty()
        && database_outputs.unwrap_or_default().is_empty()
}

/// The `MaxCapacity` a job carries when the create asked for none.
///
/// `MaxCapacity` is "the maximum number of nodes that DataBrew can consume when the job
/// processes data" (model: `CreateRecipeJobRequest$MaxCapacity`, whose wire default is
/// 0 — "no value given"): a job runs on nodes, so DataBrew fills in its own default
/// rather than running a job with none, and that is the capacity a later `DescribeJob`
/// reports.
pub const DEFAULT_MAX_CAPACITY: i32 = 5;

/// The `MaxCapacity` a created job carries: the one the request asked for, else
/// [`DEFAULT_MAX_CAPACITY`]. A request that carries no value sends the modelled default
/// of 0, which is not a number of nodes a job can run on.
pub fn effective_max_capacity(requested: i32) -> i32 {
    if requested > 0 {
        requested
    } else {
        DEFAULT_MAX_CAPACITY
    }
}

/// The `JobType` of a job that applies a recipe: "RECIPE - A job to apply one or more
/// transformations to a dataset" (model: `Job$Type`, one of `PROFILE` and `RECIPE`).
pub const RECIPE_JOB_TYPE: &str = "RECIPE";

/// The `JobType` of a job that profiles a dataset: "PROFILE - A job to analyze a dataset,
/// to determine its size, data types, data distribution, and more" (model: `Job$Type`).
///
/// The type belongs to the operation that CREATED the job — `CreateRecipeJob` mints the
/// one and `CreateProfileJob` the other — and it is what a read of the job reports as its
/// `Type`.
pub const PROFILE_JOB_TYPE: &str = "PROFILE";

/// How DataBrew names a job of each modelled `JobType` in running prose: the kind of job
/// the type stands for, lower case, as the service's own sentences word it (model:
/// `Job$Type` — "PROFILE - A job to analyze a dataset …", "RECIPE - A job to apply one or
/// more transformations …"). A type the model does not declare is named by the value
/// itself, so an added type still reads as something rather than as nothing.
fn job_type_in_prose(job_type: &str) -> &str {
    match job_type {
        PROFILE_JOB_TYPE => "profile job",
        RECIPE_JOB_TYPE => "recipe job",
        other => other,
    }
}

/// The message DataBrew answers its `ValidationException` with when a TYPE-SPECIFIC job
/// update addresses a job of the OTHER type: the kind of job the operation applies updates
/// to, then the kind of job the account actually holds under that name.
///
/// Each job type has an update of its own (`PUT /profileJobs/{Name}` and
/// `PUT /recipeJobs/{Name}`), and each carries the definition members of its own kind only,
/// so a definition of one kind is not something that can be written onto a job of the
/// other — a mismatch is a bad request about the input, not a missing resource. The
/// sentence has no part taken from the request: both halves are the prose names of the
/// modelled job types ([`job_type_in_prose`]), so a client is told which API to call
/// instead without being handed back its own values.
pub fn job_type_mismatch_message(applies_to: &str, held: &str) -> String {
    format!(
        "Updates to a {} can't be applied to a {}.",
        job_type_in_prose(applies_to),
        job_type_in_prose(held)
    )
}

/// Why a type-specific job update cannot be applied to the name it addresses, each variant
/// carrying the message its refusal is stated with.
///
/// The two are DIFFERENT refusals: a name the account holds no job under is a missing
/// resource (`ResourceNotFoundException`, HTTP 404 — "one or more resources can't be
/// found"), while a name that does resolve, to a job of the other type, is an input the
/// operation cannot act on (`ValidationException`, HTTP 400). A caller therefore tells
/// "create it" from "call the other update", which collapsing both into the 404 would hide.
#[derive(Debug)]
pub enum JobUpdateRefusal {
    /// No job of any type is stored under the name ([`not_found_message`]).
    NotFound(String),
    /// A job is stored under the name, but of the other `JobType`
    /// ([`job_type_mismatch_message`]).
    WrongType(String),
}

/// The sampling mode a profile job runs with when the create asked for no `JobSample`:
/// "If a `JobSample` value isn't provided, the default is used. The default value is
/// CUSTOM_ROWS for the mode parameter and 20,000 for the size parameter" (model:
/// `JobSample`).
pub const DEFAULT_JOB_SAMPLE_MODE: &str = "CUSTOM_ROWS";

/// The number of rows that same sentence documents.
pub const DEFAULT_JOB_SAMPLE_SIZE: i64 = 20_000;

/// The sample configuration a created profile job carries: the one the request asked for,
/// with the documented default filled in for a half it left out, and the documented
/// default entirely when the request carried no sample at all.
///
/// An omitted `JobSample` still samples ([`DEFAULT_JOB_SAMPLE_MODE`]), and so does one
/// that names only its mode. `Size` "is only required when the mode is CUSTOM_ROWS"
/// (model: `JobSample$Size`), so the row count is filled in only for that mode: a sample
/// that reads the whole dataset has no number of rows to report. The default is a property
/// of the job rather than of one read, so it is settled once, where the job is stored.
pub fn effective_job_sample(requested: Option<&JobSample>) -> JobSample {
    let mode = requested
        .and_then(|sample| sample.mode.clone())
        .unwrap_or_else(|| DEFAULT_JOB_SAMPLE_MODE.to_string());
    let requested_size = requested.and_then(|sample| sample.size);
    let size = if mode == DEFAULT_JOB_SAMPLE_MODE {
        requested_size.or(Some(DEFAULT_JOB_SAMPLE_SIZE))
    } else {
        requested_size
    };
    JobSample {
        mode: Some(mode),
        size,
    }
}

/// The data format a profile job's output is written in: a profile job "analyzes a dataset
/// and creates its data profile" (model: `CreateProfileJob`), and DataBrew writes that
/// profile to the job's output location as a JSON document — one of the modelled
/// `OutputFormat` values.
pub const PROFILE_OUTPUT_FORMAT: &str = "JSON";

/// The `Outputs` a profile job reports: the ONE output the `OutputLocation` it was created
/// with names.
///
/// `CreateProfileJob` takes a single required `OutputLocation` where `CreateRecipeJob`
/// takes a list of `Outputs`, while a READ of either job reports the same `Outputs` member
/// (model: `DescribeJobResponse$Outputs`), so the location a profile job writes its profile
/// to is recorded as that one output. It goes through the same recording every stored
/// output does ([`job_execution::recorded_outputs`]), so a read reports the account that
/// owns the destination bucket here too.
pub fn profile_outputs(location: &S3Location) -> Vec<Output> {
    job_execution::recorded_outputs(&[Output {
        location: location.clone(),
        format: Some(PROFILE_OUTPUT_FORMAT.to_string()),
        ..Output::default()
    }])
}

/// Whether this emulator's own IAM ANSWERED that `role_arn` is a role DataBrew cannot
/// assume: this account holds a role under the name the ARN carries, and the trust policy
/// that role carries does not admit [`SERVICE_PRINCIPAL`].
///
/// A job RUNS AS its `RoleArn`, so a role DataBrew cannot assume backs no run at all and
/// the service settles that before it stores the job. The whole question — which role of
/// this account the value names, what IAM answers about it, and whether the trust document
/// it carries admits a service principal — is the ONE reading every emulated service that
/// resolves a caller-supplied execution role shares
/// (`service_common::iam_role::held_role_is_unassumable`), so this crate states only WHICH
/// principal has to be admitted and WHICH operations ask. IAM is reached the way any
/// emulated service reaches another: an AWS SDK client over the emulator's own in-process
/// callback, so nothing here opens a socket or reads an ambient credential.
///
/// `false` — do not refuse — wherever nothing is KNOWN about a role of this account: a
/// value naming no role of this account, an emulator with no IAM mounted to ask, an answer
/// this emulator could not read, and a role this account's IAM holds nothing under. The
/// last case is why the reading is the one that SERVES such a request: a data access role
/// is routinely provisioned out of band, so "IAM holds no such role" is evidence about
/// this emulator's store rather than about the role the caller named. A refusal has to be
/// grounded in the trust document IAM itself returned. Awaited with NO store guard held.
pub async fn role_is_unassumable(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
) -> bool {
    ::service_common::iam_role::held_role_is_unassumable(ctx, region, role_arn, SERVICE_PRINCIPAL)
        .await
}

/// `MaxResults100`'s modelled maximum, used as the page size when a request asks
/// for none (model: `ListDatasets`/`ListJobRuns` `maxResults` range 1..100).
pub const MAX_PAGE_SIZE: i32 = 100;

/// The most datasets this emulator retains for one account/region.
///
/// Every create is a growth site a caller drives, so the store carries an explicit
/// ceiling: past it the create is REFUSED with the modelled
/// `ServiceQuotaExceededException` (the error AWS answers a quota with) rather than
/// inserting, so emulator memory cannot be grown without bound.
pub const MAX_DATASETS: usize = 1_000;

/// The most jobs this emulator retains, for the reason [`MAX_DATASETS`] gives.
pub const MAX_JOBS: usize = 1_000;

/// The most schedules this emulator retains, for the reason [`MAX_DATASETS`] gives.
pub const MAX_SCHEDULES: usize = 1_000;

/// The most recipes this emulator retains, for the reason [`MAX_DATASETS`] gives.
pub const MAX_RECIPES: usize = 1_000;

/// The most projects this emulator retains, for the reason [`MAX_DATASETS`] gives.
pub const MAX_PROJECTS: usize = 1_000;

/// The most rulesets this emulator retains, for the reason [`MAX_DATASETS`] gives.
pub const MAX_RULESETS: usize = 1_000;

/// The most steps a recipe's working draft is GROWN to one step at a time: the number of
/// steps a run applies ([`recipe_steps::MAX_STEPS`]).
///
/// An interactive session action appends one step per request, so the draft is a growth
/// site a caller drives and carries an explicit ceiling, for the reason [`MAX_DATASETS`]
/// gives. The ceiling is the number a RUN applies, because a draft grown past it is one
/// no run of it would perform.
pub const MAX_WORKING_STEPS: usize = recipe_steps::MAX_STEPS;

/// The message a session action is refused with when the draft it would grow already
/// holds as many steps as a recipe may hold: the limit, so a client knows what to clear.
///
/// The sentence the model documents on the error SHAPE ("The input parameters for this
/// request failed validation.") describes the error class, and the error carries no
/// per-member field, so the message is the only detail the client has.
pub fn too_many_recipe_steps_message() -> String {
    format!("A recipe can hold at most {MAX_WORKING_STEPS} steps.")
}

/// The most published versions this emulator retains for one recipe.
///
/// Every publish freezes another version of the recipe, so it is a growth site a
/// caller drives: past this ceiling the publish is REFUSED with the modelled
/// `ServiceQuotaExceededException` (the error AWS answers a quota with) rather than
/// appending, for the reason [`MAX_DATASETS`] gives.
pub const MAX_PUBLISHED_RECIPE_VERSIONS: usize = 1_000;

/// The number of rows a project samples when the create named no `Sample`: "If this
/// parameter isn't specified, then the sample consists of the first 500 rows from the
/// dataset" (model: `Project$Sample`).
pub const DEFAULT_SAMPLE_SIZE: i32 = 500;

/// The sampling type that same sentence describes — the FIRST rows of the dataset
/// (model: `SampleType` is one of `FIRST_N`, `LAST_N`, `RANDOM`).
pub const DEFAULT_SAMPLE_TYPE: &str = "FIRST_N";

/// The version identifier a recipe carries the moment `CreateRecipe` mints it.
///
/// A recipe version is `X.Y`, major and minor (model: `Recipe$RecipeVersion` —
/// "Numeric version (X.Y) ... Both X and Y are required, and \"0.0\" isn't a valid
/// version"), and publishing takes the next MAJOR number, so the version a recipe is
/// created at is the first minor of major 0: its working version, which no publish has
/// frozen yet.
pub const INITIAL_RECIPE_VERSION: &str = "0.1";

/// The alias naming "the most recent valid version being developed" (model:
/// `Recipe$RecipeVersion`).
pub const LATEST_WORKING: &str = "LATEST_WORKING";

/// The alias naming "the most recent published version" (model:
/// `Recipe$RecipeVersion`), and the identifier a request that carries no
/// `RecipeVersion` asks for: "If this parameter isn't specified, then the latest
/// published version is returned" (model: `DescribeRecipeRequest$RecipeVersion`).
pub const LATEST_PUBLISHED: &str = "LATEST_PUBLISHED";

/// The version identifier a request looked a recipe version up by: the one it carried,
/// or — when it carried none — the alias an omitted identifier asks for.
///
/// An omitted `RecipeVersion` is not "any version this recipe holds": the model
/// documents it as asking for the latest published version, so it is exactly
/// [`LATEST_PUBLISHED`] that resolves, and the same identifier is what a miss reports.
pub fn requested_recipe_version(requested: Option<&str>) -> &str {
    requested.unwrap_or(LATEST_PUBLISHED)
}

/// The most digits one half of a numeric recipe version may carry: "The maximum
/// length of each is 6 digits" (model: `Recipe$RecipeVersion`).
const RECIPE_VERSION_MAX_DIGITS: usize = 6;

/// The most runs this emulator retains for one job. `StartJobRun` inserts a record
/// on every call and a run has no name of its own to collide on, so retention is
/// bounded by EVICTING the oldest run of the job rather than by refusing the start:
/// a run history is a rolling window, and the newest runs are the ones a caller
/// polls.
pub const MAX_RUNS_PER_JOB: usize = 100;

/// The most runs this emulator retains across every job, evicted oldest-first for
/// the reason [`MAX_RUNS_PER_JOB`] gives.
pub const MAX_JOB_RUNS: usize = 10_000;

/// How long into a run it is reported `RUNNING` rather than `STARTING`.
///
/// A run is non-terminal until its end falls due ([`RUN_COMPLETION_DUE_AFTER`]), and this
/// span is what splits that window into the two non-terminal states a run moves through on
/// its way to its end (model: `JobRunState` carries `STARTING` and `RUNNING`); it is CHOSEN,
/// as AWS publishes no duration for it, and shorter than the window itself, so a run is
/// reported in each of the two states it moves through.
const RUN_RUNNING_DUE_AFTER: Duration = Duration::from_millis(300);

/// How long after `StartJobRun` a started run's END falls due: the span a run of a job is
/// IN FLIGHT for, and the span after which the run's own WORK is owed.
///
/// `StartJobRun` answers the id of a run that has not been performed yet (model:
/// `StartJobRunResponse` carries the `RunId` and nothing of the run's outcome, and
/// `JobRunState` carries the non-terminal `STARTING` and `RUNNING` a started run is reported
/// in), so a run is in flight for a span rather than for the instant this emulator takes to
/// compute what the run produces: the work it is to be performed with is held against the run
/// ([`JobRunRecord::owed_work`]) and falls DUE only once this span has passed, and the state
/// that work settles ([`JobRunRecord::settled_work`]) is reported from the instant it
/// answered. What a run REPORTS and what a run has DONE therefore never disagree: a run
/// reported in a non-terminal state has written nothing, and a run whose object is in Amazon
/// S3 reports the terminal state its work settled.
///
/// The span is CHOSEN, as AWS publishes no duration for a run, and deliberately non-zero: a
/// client that starts a run and acts straight after still observes the run in flight and the
/// refusal that window carries ([`JOB_ALREADY_RUNNING_MESSAGE`]). Nothing SLEEPS for it —
/// the work and the end it settles are materialised by whoever next touches the job's runs
/// ([`job_execution::perform_work_that_is_due`], [`JobRunRecord::advance_to`]), and both were
/// owed at that instant whether or not anybody called.
const RUN_COMPLETION_DUE_AFTER: Duration = Duration::from_secs(3);

/// How long after `StopJobRun` a stopped run's `STOPPING -> STOPPED` transition falls
/// due. CHOSEN, as AWS publishes no duration for it, and deliberately non-zero: a stop is
/// reported as the run "stopping" and reaches `STOPPED` on its own (model: `JobRunState`
/// carries both), so a caller that reads the run straight after stopping it still
/// observes `STOPPING`. Unlike a run's own work, a stop has nothing the emulator performs
/// for it, so there is no work whose end could settle it.
const RUN_STOPPED_DUE_AFTER: Duration = Duration::from_millis(600);

/// How long a DataBrew job run ATTEMPTS to run: the time a run spends acquiring the nodes
/// it runs on and processing its dataset, as this emulator models a run's own duration.
///
/// This is what a job's `Timeout` is measured against — "the job's timeout in minutes. A
/// job that attempts to run longer than this timeout period ends with a status of
/// `TIMEOUT`" (model: `CreateProfileJobRequest$Timeout`) — so a job whose `Timeout` is
/// shorter than this is a job whose run does not finish inside it
/// ([`JobRunRecord::advance_to`]). The duration is CHOSEN for this emulator (AWS publishes
/// none for a run) and longer than one minute, the shortest non-zero timeout a client can
/// ask for, so such a job's run reaches `TIMEOUT` rather than its work's outcome. It is
/// not how long anything SLEEPS: a run finishes when its work does
/// ([`JobRunRecord::finish`]), and this is also the bound after which a run whose work never
/// reported an outcome at all is given up on ([`JobRunRecord::advance_to`]).
const RUN_ATTEMPT_DURATION: Duration = Duration::from_secs(2 * 60);

/// The `Timeout` value that imposes no timeout on a run: the modelled wire default of
/// `Timeout` is 0 (model: `CreateProfileJobRequest$Timeout`, range min 0) — "no value
/// given" — and zero minutes is not a period a run can finish inside, so a job carrying it
/// is one whose runs are not cut off.
const NO_TIMEOUT: i32 = 0;

/// The message DataBrew answers `StartJobRun`'s `ConflictException` with when the job
/// already has a run in flight.
///
/// A DataBrew job runs at most one run at a time, so a start while the job's run is in a
/// non-terminal state is refused. The sentence has NO variable part: it names neither the
/// job nor the run already in flight, so nothing of the request is echoed into it.
pub const JOB_ALREADY_RUNNING_MESSAGE: &str = "Job is already running.";

/// The `JobRunState` values a run no longer moves out of (model: `JobRunState`, whose
/// other values — `STARTING`, `RUNNING` and `STOPPING` — are the states a run is still
/// moving through).
///
/// A run in one of these has finished: it is what decides whether a further `StartJobRun`
/// on the job is admitted ([`ComAmazonawsDatabrewAwsgluedatabrewState::run_in_flight`])
/// and whether `StopJobRun` has anything to stop.
const TERMINAL_RUN_STATES: [&str; 4] = ["SUCCEEDED", "FAILED", "TIMEOUT", "STOPPED"];

/// Whether `state` is one a run no longer moves out of ([`TERMINAL_RUN_STATES`]).
pub fn run_state_is_terminal(state: &str) -> bool {
    TERMINAL_RUN_STATES.contains(&state)
}

/// The period a job whose `Timeout` is `timeout` MINUTES allows a run of it to run for,
/// or `None` when the job imposes no timeout ([`NO_TIMEOUT`]).
fn timeout_period(timeout: i32) -> Option<Duration> {
    if timeout == NO_TIMEOUT {
        return None;
    }
    let minutes = u64::try_from(timeout).ok()?;
    Some(Duration::from_secs(minutes.saturating_mul(60)))
}

/// Whether a run of a job whose `Timeout` is `timeout` minutes is CUT OFF by that timeout:
/// the period the job allows is shorter than a run attempts to run
/// ([`RUN_ATTEMPT_DURATION`]).
///
/// One rule, asked in two places: `StartJobRun` asks it before it performs the run, so a
/// run that the timeout cuts off writes nothing at all, and [`JobRunRecord::finish`] asks
/// it when the run's terminal state is recorded, so such a run reports `TIMEOUT` and the
/// period it was given rather than the outcome of work that was never finished.
pub fn run_cut_off_by_timeout(timeout: i32) -> bool {
    timeout_period(timeout).is_some_and(|period| RUN_ATTEMPT_DURATION > period)
}

/// How long after `StartProjectSession` an opened session's
/// `PROVISIONING -> ASSIGNED` transition falls due.
///
/// A session is reported "allocating resources for the session" (`PROVISIONING`) and
/// becomes "ready for use" (`ASSIGNED`) without anybody asking for it (model:
/// `DescribeProjectResponse$SessionStatus`), so the emulator owes that transition to
/// the clock rather than to a later call. The span is chosen — AWS publishes no
/// duration for it — and deliberately non-zero, so a client that describes the project
/// straight after opening the session still observes `PROVISIONING`.
const SESSION_ASSIGNED_DUE_AFTER: Duration = Duration::from_secs(3);

/// The create/modify audit a named DataBrew resource carries, as the modelled
/// `CreateDate`/`CreatedBy`/`LastModifiedDate`/`LastModifiedBy` members report it.
///
/// The create pair is set once, when the resource is minted. The last-modified pair
/// is `None` until an operation that MODIFIES the resource runs: the modelled members
/// are optional (model: only `Name` and `Input` are required on
/// `DescribeDatasetResponse`), and a resource that has never been modified has no
/// modification to report, so both members are absent from the response. That is what
/// lets a client tell a freshly created resource from an edited one.
#[derive(Debug, Clone)]
pub struct Audit {
    pub create_date: SystemTime,
    pub created_by: String,
    pub last_modified_date: Option<SystemTime>,
    pub last_modified_by: Option<String>,
}

impl Audit {
    /// The audit of a resource `principal` created at `at`: created, never modified.
    pub fn created(at: SystemTime, principal: String) -> Self {
        Self {
            create_date: at,
            created_by: principal,
            last_modified_date: None,
            last_modified_by: None,
        }
    }

    /// Record that `principal` modified the resource at `at`. Called ONLY from an
    /// operation the spec says mutates the resource — never from a read.
    pub fn modified(&mut self, at: SystemTime, principal: String) {
        self.last_modified_date = Some(at);
        self.last_modified_by = Some(principal);
    }

    /// `LastModifiedDate` as the wire member: absent while the resource is unmodified.
    pub fn wire_last_modified_date(&self) -> Option<::aws_smithy_types::DateTime> {
        self.last_modified_date.map(wire_date)
    }

    /// `LastModifiedBy` as the wire member: absent while the resource is unmodified.
    pub fn wire_last_modified_by(&self) -> Option<String> {
        self.last_modified_by.clone()
    }
}

/// A stored DataBrew dataset. `Source`, the ARN and the [`Audit`] are server-derived,
/// never client-supplied.
#[derive(Debug, Clone)]
pub struct DatasetRecord {
    pub name: String,
    pub format: Option<String>,
    /// The options this dataset's data is interpreted with, as
    /// [`effective_format_options`] settled them from the definition the write carried: a
    /// read reports the options that APPLY to the dataset rather than only the members a
    /// write spelled out.
    pub format_options: Option<FormatOptions>,
    pub input: Input,
    pub path_options: Option<PathOptions>,
    pub source: Option<String>,
    pub tags: BTreeMap<String, String>,
    pub resource_arn: String,
    pub audit: Audit,
}

/// A stored DataBrew job. `job_type` is the modelled `JobType` (`RECIPE` for a job
/// created by `CreateRecipeJob`, `PROFILE` by `CreateProfileJob`).
#[derive(Debug, Clone)]
pub struct JobRecord {
    pub name: String,
    pub job_type: String,
    pub dataset_name: Option<String>,
    pub project_name: Option<String>,
    pub recipe_reference: Option<RecipeReference>,
    pub outputs: Vec<Output>,
    /// The Glue Data Catalog outputs the create selected, held so a read reports what the
    /// job was created with. A recipe job run writes an Amazon S3 output; these are
    /// reported, never written ([`job_execution::plan`]).
    pub data_catalog_outputs: Vec<DataCatalogOutput>,
    /// The JDBC database outputs the create selected, held for the reason
    /// [`JobRecord::data_catalog_outputs`] gives.
    pub database_outputs: Vec<DatabaseOutput>,
    pub role_arn: String,
    pub max_capacity: i32,
    pub max_retries: i32,
    pub timeout: i32,
    pub encryption_mode: Option<String>,
    pub encryption_key_arn: Option<String>,
    pub log_subscription: Option<String>,
    /// The rows a PROFILE job is run on, as [`effective_job_sample`] settled them.
    /// `None` on a recipe job: `JobSample` is "a sample configuration for profile jobs
    /// only" (model: `Job$JobSample`).
    pub job_sample: Option<JobSample>,
    /// The columns a PROFILE job profiles and the evaluations it runs, as the create
    /// selected them; `None` where it selected none, in which case "the profile job will
    /// apply default settings to all supported columns" (model: `ProfileConfiguration`).
    pub profile_configuration: Option<ProfileConfiguration>,
    /// The data-quality validations applied to a PROFILE job, empty where the create
    /// selected none — "the profile job will run without data quality validation" (model:
    /// `ValidationConfiguration`).
    pub validation_configurations: Vec<ValidationConfiguration>,
    pub tags: BTreeMap<String, String>,
    pub resource_arn: String,
    pub audit: Audit,
}

/// A stored DataBrew schedule: the cron expression it runs on and the jobs it runs.
/// The ARN and the [`Audit`] are server-derived, never client-supplied.
#[derive(Debug, Clone)]
pub struct ScheduleRecord {
    pub name: String,
    pub cron_expression: String,
    pub job_names: Vec<String>,
    pub tags: BTreeMap<String, String>,
    pub resource_arn: String,
    pub audit: Audit,
}

/// One version of a stored recipe: the definition that version holds, plus who
/// created, last modified and published it.
///
/// A recipe is versioned (model: `Recipe$RecipeVersion`), so the definition members —
/// the steps and the description — belong to the VERSION rather than to the recipe:
/// publishing freezes a version while development carries on from the working one, so
/// two versions of one recipe answer with two different definitions.
#[derive(Debug, Clone)]
pub struct RecipeVersionRecord {
    pub version: String,
    /// The description this version's DEFINITION holds: the one it was created with,
    /// or — on a version a publish froze — the one the draft held when it was frozen.
    /// It is the description a read of this version BY ITS NUMBER answers with, and the
    /// one a listing reports for it.
    pub description: Option<String>,
    pub steps: Vec<RecipeStep>,
    /// The description the PUBLISH that froze this version carried, which describes the
    /// recipe's published state rather than the definition that was frozen: it is what
    /// the latest-published VIEW of the recipe reports
    /// ([`RecipeRecord::resolve_version_view`]), while this version's own
    /// [`RecipeVersionRecord::description`] stays the definition's.
    ///
    /// `None` on a working version — no publish carried anything for it — and on a
    /// frozen version whose publish carried no description.
    pub publish_description: Option<String>,
    /// Set only on a version a publish froze; `None` on a working version, whose
    /// modelled `PublishedBy`/`PublishedDate` report a publish that has not happened
    /// ([`RecipeRecord::publish`] is what sets them).
    pub published_by: Option<String>,
    pub published_date: Option<SystemTime>,
    pub audit: Audit,
}

/// One version of a recipe as a READ of it answers: the version an identifier resolved
/// to, and the description that view of the version reports.
///
/// The pair is held together because the two halves come from different places: the
/// definition is the version's own, while the description depends on HOW the version was
/// addressed — the recipe's latest-published view reports what its publish said about the
/// recipe, a version addressed by its number reports the definition's own description.
#[derive(Debug, Clone, Copy)]
pub struct RecipeVersionView<'a> {
    /// The version the identifier resolved to.
    pub held: &'a RecipeVersionRecord,
    /// The description this view of that version reports.
    pub description: Option<&'a str>,
}

/// A stored DataBrew recipe: the versions it holds, plus the members that belong to
/// the recipe as a whole (its name, ARN, tags and the project it is attached to).
///
/// A recipe is created holding one working version and publishing adds frozen versions
/// beside it, so the two are held apart rather than in one map: `LATEST_WORKING` and
/// `LATEST_PUBLISHED` name exactly these. Every recipe has a working version for as long
/// as the recipe exists: that version is deleted only when the recipe holds no other
/// version, and the delete that takes it takes the recipe with it.
#[derive(Debug, Clone)]
pub struct RecipeRecord {
    pub name: String,
    /// The project this recipe is attached to, which is a project's doing rather than
    /// a recipe's: `None` until a project names the recipe (`CreateProject`, still its
    /// own stub issue, is what sets it).
    pub project_name: Option<String>,
    pub tags: BTreeMap<String, String>,
    pub resource_arn: String,
    /// The `LATEST_WORKING` version — the one development continues on. Every recipe
    /// has one.
    pub working: RecipeVersionRecord,
    /// The published versions, oldest first, so the last of them is
    /// `LATEST_PUBLISHED`. Empty until a publish freezes a version.
    pub published: Vec<RecipeVersionRecord>,
}

/// The interactive session a project is being worked on in: who opened it, when, the
/// identifier the client works through, and the instant the session's own status
/// transition falls due.
///
/// A session is opened by `StartProjectSession` and is what the three session members of
/// a project read report (`SessionStatus`, `OpenedBy`, `OpenDate`); a project nobody has
/// opened holds none, which is what lets a client tell an idle project from one being
/// worked on. The status is DERIVED from the clock ([`ProjectSession::status_at`]) rather
/// than stored, so reporting it writes nothing.
#[derive(Clone)]
pub struct ProjectSession {
    /// The `ClientSessionId` the start handed its caller — "a system-generated
    /// identifier for the session" (model: `StartProjectSessionResponse`), which a
    /// session action carries back.
    pub client_session_id: String,
    /// The principal that opened the session, as `OpenedBy` reports it.
    pub opened_by: String,
    /// When the session was opened, as `OpenDate` reports it.
    pub open_date: SystemTime,
    /// The instant this session's `PROVISIONING -> ASSIGNED` transition falls due,
    /// recorded when the session was opened so nothing has to sleep for it.
    assigned_due: SystemTime,
}

impl ProjectSession {
    /// The session `principal` opened at `at` under `client_session_id`: allocating its
    /// resources now, ready for use once the clock owes the transition.
    pub fn opened(client_session_id: String, principal: String, at: SystemTime) -> Self {
        Self {
            client_session_id,
            opened_by: principal,
            open_date: at,
            assigned_due: at + SESSION_ASSIGNED_DUE_AFTER,
        }
    }

    /// The `SessionStatus` this session reports at `now`: `PROVISIONING` — "allocating
    /// resources for the session" — until the transition is due, then `ASSIGNED` — "the
    /// session is ready for use" (model: `DescribeProjectResponse$SessionStatus`).
    pub fn status_at(&self, now: SystemTime) -> &'static str {
        if now >= self.assigned_due {
            SESSION_ASSIGNED_STATUS
        } else {
            SESSION_PROVISIONING_STATUS
        }
    }
}

/// This session WITHOUT its `ClientSessionId`. The id is `@sensitive` (model:
/// `StartProjectSessionResponse$ClientSessionId`): it is handed to the one caller that
/// opened the session, and the records around it derive `Debug`, so the id is kept out of
/// anything that formats them.
impl ::std::fmt::Debug for ProjectSession {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("ProjectSession")
            .field("opened_by", &self.opened_by)
            .field("open_date", &self.open_date)
            .field("assigned_due", &self.assigned_due)
            .finish_non_exhaustive()
    }
}

/// The `SessionStatus` of a session whose resources are still being allocated (model:
/// `DescribeProjectResponse$SessionStatus` — "PROVISIONING - allocating resources for
/// the session").
pub const SESSION_PROVISIONING_STATUS: &str = "PROVISIONING";

/// The `SessionStatus` of a session that is ready for use (same member: "ASSIGNED - the
/// session is ready for use").
pub const SESSION_ASSIGNED_STATUS: &str = "ASSIGNED";

/// A stored DataBrew project: the dataset it acts upon, the recipe developed in it,
/// the role DataBrew assumes for it and the sample it reads. The ARN and the [`Audit`]
/// are server-derived, never client-supplied.
///
/// The session is held apart from the definition because a session is opened by a LATER
/// call rather than by the create: a project nobody has opened reports no
/// `SessionStatus`, `OpenedBy` or `OpenDate` (model: all three optional on
/// `DescribeProjectResponse`), which is what lets a client tell an idle project from one
/// with an interactive session.
#[derive(Debug, Clone)]
pub struct ProjectRecord {
    pub name: String,
    pub dataset_name: String,
    pub recipe_name: String,
    pub role_arn: String,
    /// The sample the create asked for, `None` when it asked for none — in which case
    /// the project reads the documented default, which [`ProjectRecord::effective_sample`]
    /// is.
    pub sample: Option<Sample>,
    pub tags: BTreeMap<String, String>,
    pub resource_arn: String,
    pub audit: Audit,
    /// The interactive session this project is being worked on in, `None` until one is
    /// opened for it (`StartProjectSession` is what opens one, and a start that takes
    /// control replaces it).
    pub session: Option<ProjectSession>,
    /// How many session actions have been performed on this project, which is what the
    /// NEXT action's `ActionId` follows from ([`ProjectRecord::perform_action`]). A
    /// created project has performed none.
    pub actions_performed: i32,
}

impl ProjectRecord {
    /// Apply an `UpdateProject` request's definition onto this record and stamp the audit's
    /// last-modified pair, so a later `DescribeProject`/`ListProjects` serves what the
    /// update wrote.
    ///
    /// `UpdateProject` is a PUT carrying the project's whole changeable definition (model:
    /// `UpdateProject` `PUT /projects/{Name}` with `RoleArn` required and `Sample`
    /// optional), so each of those members is REPLACED by what the request carries: an
    /// omitted `Sample` leaves the project reading the documented default rather than the
    /// sample it was last given, exactly as a create carrying none does
    /// ([`ProjectRecord::effective_sample`]). The members this request carries none of —
    /// the name, the dataset it acts upon, the recipe it develops, the ARN, the tags, the
    /// create pair and any session opened on it — are not the operation's to change.
    pub fn apply_update(
        &mut self,
        role_arn: String,
        sample: Option<Sample>,
        at: SystemTime,
        principal: String,
    ) {
        self.role_arn = role_arn;
        // Stored as the request carried it, for the reason the create stores it that way:
        // a project asking for no sample keeps reading the documented default rather than
        // a frozen copy of it.
        self.sample = sample;
        self.audit.modified(at, principal);
    }

    /// Record one session action performed on this project and answer the `ActionId` that
    /// identifies it — "a unique identifier for the action that was performed" (model:
    /// `SendProjectSessionActionResponse$ActionId`).
    ///
    /// The count belongs to the PROJECT rather than to the session that performed the
    /// action, so the id is unique across every action the project has seen: a session
    /// another client takes control of continues the count rather than handing out an id
    /// an earlier action already carried.
    pub fn perform_action(&mut self) -> i32 {
        self.actions_performed = self.actions_performed.saturating_add(1);
        self.actions_performed
    }

    /// The sample this project reads with: the one the create carried, with the
    /// documented default size filled in for a half it left out, and the documented
    /// default sample entirely when the create carried none.
    ///
    /// "If this parameter isn't specified, then the sample consists of the first 500
    /// rows from the dataset" (model: `Project$Sample`) — so an omitted sample still
    /// samples, and so does a sample that names only its type: the size it reads is
    /// the documented one. `Sample$Type` is required, so a sample always carries it.
    /// The default is a property of the project rather than of one read, which is why
    /// it is derived here instead of being stored as if the caller had asked for it.
    pub fn effective_sample(&self) -> Sample {
        match &self.sample {
            Some(sample) => Sample {
                size: sample.size.or(Some(DEFAULT_SAMPLE_SIZE)),
                r#type: sample.r#type.clone(),
            },
            None => Sample {
                size: Some(DEFAULT_SAMPLE_SIZE),
                r#type: DEFAULT_SAMPLE_TYPE.to_string(),
            },
        }
    }

    /// This record as the modelled `Project` that `ListProjects` returns.
    ///
    /// Every member a listing reports is the one `DescribeProject` reports for the same
    /// project (model: `Project` carries the same members as `DescribeProjectResponse`
    /// apart from `SessionStatus`, which the listed shape does not have), plus the
    /// account that owns it, so a client reading a project out of a listing learns what
    /// a read of it by name would say. A project nobody has opened reports neither
    /// `OpenedBy` nor `OpenDate` (model: both optional on `Project`), which is what tells
    /// an idle project from one being worked on.
    pub fn to_wire(&self) -> Project {
        Project {
            account_id: Some(::engine::emulator_account_id().to_string()),
            create_date: Some(wire_date(self.audit.create_date)),
            created_by: Some(self.audit.created_by.clone()),
            dataset_name: Some(self.dataset_name.clone()),
            last_modified_date: self.audit.wire_last_modified_date(),
            last_modified_by: self.audit.wire_last_modified_by(),
            name: self.name.clone(),
            recipe_name: self.recipe_name.clone(),
            resource_arn: Some(self.resource_arn.clone()),
            // The sample the project reads with, which is the documented default when
            // the create asked for none — the same value a read by name reports.
            sample: Some(self.effective_sample()),
            tags: wire_tags(&self.tags),
            role_arn: Some(self.role_arn.clone()),
            opened_by: self
                .session
                .as_ref()
                .map(|session| session.opened_by.clone()),
            open_date: self
                .session
                .as_ref()
                .map(|session| wire_date(session.open_date)),
        }
    }
}

/// A stored run of a job: what `StartJobRun` minted plus the job's shape copied at
/// start time, so the run still reports what it ran with after the job changes.
#[derive(Debug, Clone)]
pub struct JobRunRecord {
    pub run_id: String,
    pub job_name: String,
    pub dataset_name: Option<String>,
    pub state: String,
    pub attempt: i32,
    pub execution_time: i32,
    pub started_on: SystemTime,
    pub started_by: String,
    pub completed_on: Option<SystemTime>,
    pub error_message: Option<String>,
    pub outputs: Vec<Output>,
    /// The other outputs the job was created with, copied onto the run for the reason
    /// every other member of the job's shape is ([`JobRecord::data_catalog_outputs`]).
    pub data_catalog_outputs: Vec<DataCatalogOutput>,
    pub database_outputs: Vec<DatabaseOutput>,
    pub recipe_reference: Option<RecipeReference>,
    pub log_subscription: Option<String>,
    pub log_group_name: Option<String>,
    /// The job's `Timeout` in minutes, copied at start time like every other member of
    /// the job's shape: "a job that attempts to run longer than this timeout period ends
    /// with a status of `TIMEOUT`" (model: `CreateProfileJobRequest$Timeout`), so the
    /// period this run is held to is the one the job carried when it started, whatever
    /// the job is updated to afterwards.
    pub timeout: i32,
    /// The profile-only members of the job, copied onto the run for the reason every
    /// other member of the job's shape is: the run reports what it RAN with (model:
    /// `JobRun$JobSample`, `DescribeJobRunResponse$ProfileConfiguration` and
    /// `$ValidationConfigurations`). All three are absent on a run of a recipe job.
    pub job_sample: Option<JobSample>,
    /// See [`JobRunRecord::job_sample`].
    pub profile_configuration: Option<ProfileConfiguration>,
    /// See [`JobRunRecord::job_sample`].
    pub validation_configurations: Vec<ValidationConfiguration>,
    /// When a caller asked for this run to be stopped (`StopJobRun`), `None` while none
    /// has. A stop is reported as the run `STOPPING` and reaches the terminal `STOPPED`
    /// on the clock, so the instant the stop was asked for is what that transition is
    /// owed from ([`JobRunRecord::advance_to`]).
    pub stop_requested_on: Option<SystemTime>,
    /// What this run's own WORK settled, recorded by whoever performed it the moment that
    /// work finished ([`JobRunRecord::finish`]), and `None` for as long as the run has work
    /// in flight.
    ///
    /// This is the state the run REPORTS once its end falls due, to every caller alike
    /// ([`JobRunRecord::advance_to`]): WHICH terminal state a run reaches is its work's to
    /// settle, and WHEN it reports it is the span a started run is in flight for
    /// ([`RUN_COMPLETION_DUE_AFTER`]).
    pub settled_work: Option<SettledWork>,
    /// What this run is to be PERFORMED with, held against the run from the start that
    /// admitted it until the instant that work falls due
    /// ([`JobRunRecord::work_is_due`]), and `None` once it has been taken to be performed
    /// ([`ComAmazonawsDatabrewAwsgluedatabrewState::take_work_that_is_due`]) or dropped
    /// because the run is no longer one that will write anything
    /// ([`JobRunRecord::request_stop`]).
    ///
    /// A run's work is owed at the END of the span the run is in flight for, so what the
    /// run REPORTS and what the run has DONE never disagree: while the run is reported in a
    /// non-terminal state nothing of it has been written, and the state its work settled is
    /// reported from the instant that work answered — with the objects it wrote in Amazon S3
    /// by then, because performing it is what put them there.
    pub owed_work: Option<job_execution::OwedWork>,
}

/// The outcome a run's own WORK reached, and the instant it reached it
/// ([`JobRunRecord::finish`]).
#[derive(Debug, Clone)]
pub struct SettledWork {
    /// The terminal state the work settled, with the `ErrorMessage` that goes with it.
    pub outcome: RunOutcome,
    /// When that work finished.
    pub finished_on: SystemTime,
}

/// What performing a job run answered: the terminal `JobRunState` it reached and, for a
/// run that did not finish its work, the `ErrorMessage` that says why.
#[derive(Debug, Clone)]
pub struct RunOutcome {
    pub state: String,
    pub error_message: Option<String>,
}

impl RunOutcome {
    /// The outcome of a run that read its dataset, applied its recipe and wrote every
    /// output.
    pub fn succeeded() -> Self {
        Self {
            state: "SUCCEEDED".to_string(),
            error_message: None,
        }
    }

    /// The outcome of a run that did not write its output, carrying the reason as the
    /// modelled `ErrorMessage`.
    pub fn failed(reason: String) -> Self {
        Self {
            state: "FAILED".to_string(),
            error_message: Some(reason),
        }
    }

    /// The outcome of a run that was still running when its job's `Timeout` period ran
    /// out: "a job that attempts to run longer than this timeout period ends with a status
    /// of `TIMEOUT`" (model: `CreateProfileJobRequest$Timeout`).
    ///
    /// The state is the diagnosis, so the run reports no `ErrorMessage`: nothing failed,
    /// the run was cut off.
    pub fn timed_out() -> Self {
        Self {
            state: "TIMEOUT".to_string(),
            error_message: None,
        }
    }

    /// The outcome of a run a caller STOPPED before it reached a state of its own
    /// (`StopJobRun`).
    pub fn stopped() -> Self {
        Self {
            state: "STOPPED".to_string(),
            error_message: None,
        }
    }
}

/// The `ErrorMessage` a run reports when its work never reported an outcome at all —
/// the task performing it did not get to the end (the process was shutting down, the
/// work panicked). Nothing ran, so nothing may be reported as succeeded.
pub const UNPERFORMED_RUN_MESSAGE: &str =
    "The job run did not complete: the emulator did not finish performing it.";

/// Per-service state for com-amazonaws-databrew-awsgluedatabrew. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsDatabrewAwsgluedatabrewState {
    /// Datasets by `Name`.
    pub datasets: BTreeMap<String, DatasetRecord>,
    /// Recipe and profile jobs by `Name`.
    pub jobs: BTreeMap<String, JobRecord>,
    /// Schedules by `Name`.
    pub schedules: BTreeMap<String, ScheduleRecord>,
    /// Recipes by `Name`, each holding its own versions.
    pub recipes: BTreeMap<String, RecipeRecord>,
    /// Projects by `Name`.
    pub projects: BTreeMap<String, ProjectRecord>,
    /// Data-quality rulesets by `Name`.
    pub rulesets: BTreeMap<String, RulesetRecord>,
    /// Job runs by `(JobName, RunId)`, so one job's runs are a contiguous range.
    pub job_runs: BTreeMap<(String, String), JobRunRecord>,
}

/// How many bytes of randomness a minted `RunId` carries: 32 bytes rendered as the 64
/// lowercase hexadecimal characters a DataBrew run id's variable part is written in.
const RUN_ID_RANDOM_BYTES: usize = 32;

/// The fixed prefix every DataBrew `RunId` carries, ahead of its 64 hexadecimal
/// characters.
///
/// `jr_`, the prefix this API's own answers carry for a job run: a `RunId` DataBrew hands
/// out is `jr_` followed by the 64 hexadecimal characters of its variable part, which is
/// what a client matching an id against the shape of this service's run ids — or carrying
/// one it read from another of this service's answers — reads. The model states no pattern
/// for `JobRunId` (`smithy_query(query="shape", shape="JobRunId")` reports `len 1..255`
/// alone), so the form is the recorded one.
const RUN_ID_PREFIX: &str = "jr_";

/// How many times [`ComAmazonawsDatabrewAwsgluedatabrewState::mint_run_id`] draws again
/// when the id it drew is one the store already holds. A 32-byte draw collides with
/// vanishing probability, so one further attempt is already more than the uniqueness of
/// the id needs; the loop is bounded so minting cannot spin.
const RUN_ID_MINT_ATTEMPTS: usize = 8;

impl ComAmazonawsDatabrewAwsgluedatabrewState {
    /// The job a TYPE-SPECIFIC job update is to be applied to, or why it cannot be.
    ///
    /// A job is stored under its `Name` alone — one namespace for both types, which is why
    /// a create of either type conflicts with a name the other already holds — so the name
    /// a request carries is resolved WITHOUT regard to type: a name the account holds a job
    /// under never reads as absent. `applies_to` is the modelled `JobType` the calling
    /// operation's definition belongs to (`PROFILE` for `UpdateProfileJob`, `RECIPE` for
    /// `UpdateRecipeJob`); a job of the other type is refused as the mismatch it is
    /// ([`JobUpdateRefusal`]) and, since the refusal happens before anything is written, it
    /// is left exactly as its own operations last wrote it.
    pub fn job_to_update(
        &mut self,
        name: &str,
        applies_to: &str,
    ) -> Result<&mut JobRecord, JobUpdateRefusal> {
        let Some(record) = self.jobs.get_mut(name) else {
            return Err(JobUpdateRefusal::NotFound(not_found_message("Job", name)));
        };
        if record.job_type != applies_to {
            return Err(JobUpdateRefusal::WrongType(job_type_mismatch_message(
                applies_to,
                &record.job_type,
            )));
        }
        Ok(record)
    }

    /// Mint a run id: the `jr_` prefix and 64 lowercase hexadecimal characters, which is
    /// the form of every DataBrew `RunId` (model: `JobRunId`, len 1..255, states no
    /// pattern). It is the id the run is stored under, so a `DescribeJobRun` with it
    /// resolves.
    ///
    /// The variable part is drawn from the operating system's randomness through the
    /// maintained `rand` crate and rendered by the maintained `hex` crate, so an id is
    /// OPAQUE: it is neither derived from the job, nor sequential, so holding one id tells
    /// a caller nothing about another run's. An id the store already holds is drawn again
    /// ([`RUN_ID_MINT_ATTEMPTS`]), so the id handed back is one no run of this emulator is
    /// stored under.
    pub fn mint_run_id(&mut self) -> String {
        let mut minted = String::new();
        for _ in 0..RUN_ID_MINT_ATTEMPTS {
            let mut bytes = [0u8; RUN_ID_RANDOM_BYTES];
            ::rand::RngCore::fill_bytes(&mut ::rand::rng(), &mut bytes);
            minted = format!("{RUN_ID_PREFIX}{}", ::hex::encode(bytes));
            if !self.job_runs.keys().any(|(_, run_id)| *run_id == minted) {
                break;
            }
        }
        minted
    }

    /// Whether the store holds a run of `job_name` that is still in flight at `now`: a run
    /// whose state, once the transitions the clock already owes it are materialised, is
    /// not one a run stops moving out of ([`TERMINAL_RUN_STATES`]).
    ///
    /// A DataBrew job runs at most one run at a time, so this is what `StartJobRun` admits
    /// a start by: a run is in flight until its end falls due
    /// ([`JobRunRecord::advance_to`]), so a start that arrives inside that window is refused
    /// and one that arrives after it is admitted. The
    /// runs of one job are a contiguous
    /// range of the map, so the walk is bounded by that job's retained runs
    /// ([`MAX_RUNS_PER_JOB`]) rather than by the whole store.
    pub fn run_in_flight(&mut self, job_name: &str, now: SystemTime) -> Option<String> {
        let lower = Bound::Included((job_name.to_string(), String::new()));
        for (key, run) in self.job_runs.range_mut((lower, Bound::Unbounded)) {
            // The key orders every run of one job before the next job's, so the first key
            // of another job ends this job's range.
            if key.0 != job_name {
                break;
            }
            run.advance_to(now);
            if !run_state_is_terminal(&run.state) {
                return Some(run.run_id.clone());
            }
        }
        None
    }

    /// The WORK of every run of `job_name` the clock has made due by `now`, TAKEN out of
    /// the runs that owe it ([`JobRunRecord::work_is_due`]).
    ///
    /// A run's work falls due at the end of the span the run is in flight for, and is
    /// performed by whoever next touches the job's runs
    /// ([`job_execution::perform_work_that_is_due`]) — it was owed at that instant whether
    /// or not anybody called. Taking it out of the record is what makes one run performed
    /// ONCE however many callers arrive at the same instant: the caller that takes it is the
    /// one that performs it and records what it came to ([`JobRunRecord::finish`]).
    ///
    /// The runs of one job are a contiguous range of the map, so the walk is bounded by that
    /// job's retained runs ([`MAX_RUNS_PER_JOB`]) rather than by the whole store.
    pub fn take_work_that_is_due(
        &mut self,
        job_name: &str,
        now: SystemTime,
    ) -> Vec<job_execution::DueWork> {
        let lower = Bound::Included((job_name.to_string(), String::new()));
        let mut due = Vec::new();
        for (key, run) in self.job_runs.range_mut((lower, Bound::Unbounded)) {
            // The key orders every run of one job before the next job's, so the first key
            // of another job ends this job's range.
            if key.0 != job_name {
                break;
            }
            if !run.work_is_due(now) {
                continue;
            }
            if let Some(owed) = run.owed_work.take() {
                due.push(job_execution::DueWork {
                    run_id: run.run_id.clone(),
                    timeout: run.timeout,
                    region: owed.region,
                    plan: owed.plan,
                });
            }
        }
        due
    }

    /// Store a run, then evict the oldest runs over [`MAX_RUNS_PER_JOB`] for its job
    /// and over [`MAX_JOB_RUNS`] in total, so a caller that keeps starting runs grows
    /// the store to a fixed ceiling and no further.
    ///
    /// A run id is opaque and carries no order ([`Self::mint_run_id`]), so the OLDEST run
    /// is the one that started first — its `StartedOn` — with the id breaking a tie
    /// between two runs that started in the same instant, so the eviction is decided by
    /// one total order rather than by map position.
    pub fn record_run(&mut self, record: JobRunRecord) {
        let job_name = record.job_name.clone();
        self.job_runs
            .insert((job_name.clone(), record.run_id.clone()), record);

        while self.runs_held_for(&job_name) > MAX_RUNS_PER_JOB {
            let Some(oldest) = self.oldest_run_of(&job_name) else {
                break;
            };
            self.job_runs.remove(&oldest);
        }
        while self.job_runs.len() > MAX_JOB_RUNS {
            let Some(oldest) = self.oldest_run(|_| true) else {
                break;
            };
            self.job_runs.remove(&oldest);
        }
    }

    /// How many runs of `job_name` the store holds.
    fn runs_held_for(&self, job_name: &str) -> usize {
        self.job_runs.keys().filter(|key| key.0 == job_name).count()
    }

    /// The key of the oldest retained run of `job_name`.
    fn oldest_run_of(&self, job_name: &str) -> Option<(String, String)> {
        self.oldest_run(|key| key.0 == job_name)
    }

    /// The key of the oldest retained run among those whose key `wanted` admits: the one
    /// that STARTED first, with the run id breaking a tie.
    fn oldest_run(&self, wanted: impl Fn(&(String, String)) -> bool) -> Option<(String, String)> {
        self.job_runs
            .iter()
            .filter(|(key, _)| wanted(key))
            .min_by(|(left_key, left), (right_key, right)| {
                left.started_on
                    .cmp(&right.started_on)
                    .then_with(|| left_key.1.cmp(&right_key.1))
            })
            .map(|(key, _)| key.clone())
    }

    /// One page of the runs of `job_name`, in run-id order, materialising the
    /// transitions the clock already owed the runs ON THIS PAGE.
    ///
    /// A reporting operation may materialise a transition the clock already made due
    /// — it was owed at this instant whether or not anybody called. The walk is a
    /// `BTreeMap` range that stops at the end of the page, so neither the work nor
    /// the allocation is sized by the store.
    pub fn page_runs_of_job(
        &mut self,
        job_name: &str,
        resume_after: Option<&str>,
        page_size: usize,
        now: SystemTime,
    ) -> Page<JobRun> {
        let lower = match resume_after {
            Some(run_id) => Bound::Excluded((job_name.to_string(), run_id.to_string())),
            None => Bound::Included((job_name.to_string(), String::new())),
        };

        let mut items = Vec::new();
        let mut last_key: Option<String> = None;
        let mut more = false;
        for (key, run) in self.job_runs.range_mut((lower, Bound::Unbounded)) {
            // The key orders every run of one job before the next job's, so the
            // first key of another job ends this job's range.
            if key.0 != job_name {
                break;
            }
            if items.len() == page_size {
                more = true;
                break;
            }
            run.advance_to(now);
            items.push(run.to_wire());
            last_key = Some(key.1.clone());
        }

        Page {
            items,
            next_token: match (more, last_key) {
                (true, Some(key)) => Some(encode_page_token(&key)),
                _ => None,
            },
        }
    }

    /// The job that runs a version of `recipe_name` addressed by any of `identifiers`,
    /// or `None` when no stored job references that version.
    ///
    /// A job runs ONE version of one recipe (model: `Job$RecipeReference`), so a version
    /// a job references cannot be deleted out from under it, and every operation that
    /// deletes a recipe version asks this the same way. One version is addressed by more
    /// than one identifier — its own number and the alias that resolves to it — so the
    /// caller passes every identifier that names the version it is asking about; a
    /// reference carrying no version addresses the latest published one exactly as a
    /// versionless lookup does. The store is keyed by job name, so the job answered is
    /// the first in that order and two calls about one version always name the same job.
    pub fn job_running_recipe_version(
        &self,
        recipe_name: &str,
        identifiers: &[&str],
    ) -> Option<String> {
        self.jobs
            .values()
            .find(|job| {
                job.recipe_reference.as_ref().is_some_and(|reference| {
                    reference.name == recipe_name
                        && identifiers.contains(
                            &reference
                                .recipe_version
                                .as_deref()
                                .unwrap_or(LATEST_PUBLISHED),
                        )
                })
            })
            .map(|job| job.name.clone())
    }
}

impl DatasetRecord {
    /// Apply an `UpdateDataset` request's definition onto this record and stamp the
    /// audit's last-modified pair, so a later read serves what the update wrote.
    ///
    /// `UpdateDataset` is a PUT that carries the dataset's whole definition (model:
    /// `UpdateDataset` `PUT /datasets/{Name}` with `Input` required), so each
    /// definition member is REPLACED by what the request carries: an optional member
    /// the request omits is cleared, not kept. `Source` is re-derived from the new
    /// `Input`, the format options are re-settled for the new definition
    /// ([`effective_format_options`]), and `Name`, the ARN, the tags and the create pair are
    /// not the operation's to change.
    pub fn apply_update(
        &mut self,
        format: Option<String>,
        format_options: Option<FormatOptions>,
        input: Input,
        path_options: Option<PathOptions>,
        at: SystemTime,
        principal: String,
    ) {
        self.source = source_of(&input).map(str::to_string);
        self.format_options = effective_format_options(format.as_deref(), &input, format_options);
        self.format = format;
        self.input = input;
        self.path_options = path_options;
        self.audit.modified(at, principal);
    }

    /// This record as the modelled `Dataset` that `ListDatasets` returns.
    pub fn to_wire(&self) -> Dataset {
        Dataset {
            account_id: Some(::engine::emulator_account_id().to_string()),
            created_by: Some(self.audit.created_by.clone()),
            create_date: Some(wire_date(self.audit.create_date)),
            name: self.name.clone(),
            format: self.format.clone(),
            format_options: self.format_options.clone(),
            input: self.input.clone(),
            last_modified_date: self.audit.wire_last_modified_date(),
            last_modified_by: self.audit.wire_last_modified_by(),
            source: self.source.clone(),
            path_options: self.path_options.clone(),
            tags: wire_tags(&self.tags),
            resource_arn: Some(self.resource_arn.clone()),
        }
    }
}

/// The definition of a PROFILE job, as the one operation that MODIFIES one carries it.
///
/// `UpdateProfileJob` is a PUT that carries the job's whole definition (model:
/// `UpdateProfileJob` `PUT /profileJobs/{Name}`, with `OutputLocation`, `RoleArn`,
/// `MaxCapacity`, `MaxRetries` and `Timeout` required), so the members here are the ones
/// an update REPLACES — gathered into one value rather than passed as a dozen
/// positional arguments.
#[derive(Debug, Clone)]
pub struct ProfileJobDefinition {
    /// The one Amazon S3 location the job writes its profile to.
    pub output_location: S3Location,
    pub role_arn: String,
    pub max_capacity: i32,
    pub max_retries: i32,
    pub timeout: i32,
    pub encryption_mode: Option<String>,
    pub encryption_key_arn: Option<String>,
    pub log_subscription: Option<String>,
    /// The rows the job is run on, as the request asked for them; the documented default
    /// is filled in where it asked for none ([`effective_job_sample`]).
    pub job_sample: Option<JobSample>,
    pub profile_configuration: Option<ProfileConfiguration>,
    pub validation_configurations: Vec<ValidationConfiguration>,
}

/// The definition of a RECIPE job, as the one operation that MODIFIES one carries it.
///
/// `UpdateRecipeJob` is a PUT that carries the job's whole definition (model:
/// `UpdateRecipeJob` `PUT /recipeJobs/{Name}`, with `RoleArn`, `MaxCapacity`, `MaxRetries`
/// and `Timeout` required and the three output lists optional), so the members here are
/// the ones an update REPLACES — gathered into one value for the reason
/// [`ProfileJobDefinition`] gives.
#[derive(Debug, Clone)]
pub struct RecipeJobDefinition {
    /// The Amazon S3 outputs the job writes, as the request selected them; they are
    /// recorded the way every stored output is ([`job_execution::recorded_outputs`]).
    pub outputs: Vec<Output>,
    /// The Glue Data Catalog outputs the request selected, held so a read reports what
    /// the job now writes to, for the reason [`JobRecord::data_catalog_outputs`] gives.
    pub data_catalog_outputs: Vec<DataCatalogOutput>,
    /// The JDBC database outputs the request selected, held for that same reason.
    pub database_outputs: Vec<DatabaseOutput>,
    pub role_arn: String,
    pub max_capacity: i32,
    pub max_retries: i32,
    pub timeout: i32,
    pub encryption_mode: Option<String>,
    pub encryption_key_arn: Option<String>,
    pub log_subscription: Option<String>,
}

impl JobRecord {
    /// Apply an `UpdateRecipeJob` request's definition onto this record and stamp the
    /// audit's last-modified pair, so a later read of the job — and the next run of it —
    /// serves what the update wrote.
    ///
    /// The operation "modifies the definition of an existing DataBrew recipe job" (model:
    /// `UpdateRecipeJob`) and carries that whole definition, so each definition member is
    /// REPLACED by what the request carries and an optional member the request omits is
    /// cleared, exactly as [`JobRecord::apply_profile_update`] replaces the other job
    /// kind's. The members that are not the operation's to change keep their values — the
    /// name, the job's `Type`, the dataset and project it reads, the recipe version it
    /// applies, the ARN, the tags and the create pair are not in its input — and so do the
    /// sampling, profiling and validation members, which belong to a PROFILE job (model:
    /// `Job$JobSample` — "a sample configuration for profile jobs only") and which a
    /// recipe job holds none of.
    pub fn apply_recipe_update(
        &mut self,
        definition: RecipeJobDefinition,
        at: SystemTime,
        principal: String,
    ) {
        self.outputs = job_execution::recorded_outputs(&definition.outputs);
        self.data_catalog_outputs = definition.data_catalog_outputs;
        self.database_outputs = definition.database_outputs;
        self.role_arn = definition.role_arn;
        self.max_capacity = effective_max_capacity(definition.max_capacity);
        self.max_retries = definition.max_retries;
        self.timeout = definition.timeout;
        self.encryption_mode = definition.encryption_mode;
        self.encryption_key_arn = definition.encryption_key_arn;
        self.log_subscription = definition.log_subscription;
        self.audit.modified(at, principal);
    }

    /// Apply an `UpdateProfileJob` request's definition onto this record and stamp the
    /// audit's last-modified pair, so a later read of the job — and the next run of it —
    /// serves what the update wrote.
    ///
    /// The operation "modifies the definition of an existing profile job" (model:
    /// `UpdateProfileJob`) and carries that whole definition, so each definition member is
    /// REPLACED by what the request carries: an optional member the request omits is
    /// cleared, not kept. The members that are not the operation's to change keep their
    /// values — the name, the job's `Type`, the dataset it profiles, the ARN, the tags and
    /// the create pair are not in its input.
    ///
    /// The server-settled members are settled exactly as the create settles them
    /// ([`effective_max_capacity`], [`effective_job_sample`], [`profile_outputs`]), so a
    /// job reports the same derived values however it last got them.
    pub fn apply_profile_update(
        &mut self,
        definition: ProfileJobDefinition,
        at: SystemTime,
        principal: String,
    ) {
        self.outputs = profile_outputs(&definition.output_location);
        self.role_arn = definition.role_arn;
        self.max_capacity = effective_max_capacity(definition.max_capacity);
        self.max_retries = definition.max_retries;
        self.timeout = definition.timeout;
        self.encryption_mode = definition.encryption_mode;
        self.encryption_key_arn = definition.encryption_key_arn;
        self.log_subscription = definition.log_subscription;
        self.job_sample = Some(effective_job_sample(definition.job_sample.as_ref()));
        self.profile_configuration = definition.profile_configuration;
        self.validation_configurations = definition.validation_configurations;
        self.audit.modified(at, principal);
    }

    /// This record as the modelled `Job` that `ListJobs` returns.
    ///
    /// Every member a listing reports is the one `DescribeJob` reports for the same job
    /// (model: `Job` carries the same members as `DescribeJobResponse`), plus the account
    /// that owns it, so a client reading a job out of a listing learns what a read of it
    /// by name would say.
    pub fn to_wire(&self) -> Job {
        Job {
            account_id: Some(::engine::emulator_account_id().to_string()),
            created_by: Some(self.audit.created_by.clone()),
            create_date: Some(wire_date(self.audit.create_date)),
            dataset_name: self.dataset_name.clone(),
            encryption_key_arn: self.encryption_key_arn.clone(),
            encryption_mode: self.encryption_mode.clone(),
            name: self.name.clone(),
            r#type: Some(self.job_type.clone()),
            last_modified_by: self.audit.wire_last_modified_by(),
            last_modified_date: self.audit.wire_last_modified_date(),
            log_subscription: self.log_subscription.clone(),
            max_capacity: self.max_capacity,
            max_retries: self.max_retries,
            outputs: wire_list(&self.outputs),
            data_catalog_outputs: wire_list(&self.data_catalog_outputs),
            database_outputs: wire_list(&self.database_outputs),
            project_name: self.project_name.clone(),
            recipe_reference: self.recipe_reference.clone(),
            resource_arn: Some(self.resource_arn.clone()),
            role_arn: Some(self.role_arn.clone()),
            timeout: self.timeout,
            tags: wire_tags(&self.tags),
            job_sample: self.job_sample.clone(),
            validation_configurations: wire_list(&self.validation_configurations),
        }
    }
}

/// A recipe step as the store HOLDS it: the action the request carried, and the step's
/// condition list made EXPLICIT — a step stated with no conditions holds the empty list.
///
/// `ConditionExpressions` is "one or more conditions that must be met for the recipe step
/// to succeed" (model: `RecipeStep$ConditionExpressions`, a `ConditionExpressionList`) and
/// is optional on a write, while a READ answers the conditions the step carries for every
/// step it reports: the conditions of a step are a LIST, and a step carrying none carries
/// the empty one rather than nothing at all. Normalising on the way IN is what keeps the
/// reads of a step from drifting apart — `DescribeRecipe`, `ListRecipes` and
/// `ListRecipeVersions` each serve the stored step as it stands — and what makes a step
/// appended by a session action read like one a write carried.
fn stored_recipe_step(step: RecipeStep) -> RecipeStep {
    RecipeStep {
        action: step.action,
        condition_expressions: Some(step.condition_expressions.unwrap_or_default()),
    }
}

/// Every step of a recipe definition as the store holds it ([`stored_recipe_step`]).
fn stored_recipe_steps(steps: Vec<RecipeStep>) -> Vec<RecipeStep> {
    steps.into_iter().map(stored_recipe_step).collect()
}

impl RecipeRecord {
    /// The recipe `principal` created at `at`: one working version holding the
    /// definition the request carried, and no published version, since a create
    /// publishes nothing.
    pub fn created(
        name: String,
        resource_arn: String,
        tags: BTreeMap<String, String>,
        description: Option<String>,
        steps: Vec<RecipeStep>,
        at: SystemTime,
        principal: String,
    ) -> Self {
        Self {
            name,
            project_name: None,
            tags,
            resource_arn,
            working: RecipeVersionRecord {
                version: INITIAL_RECIPE_VERSION.to_string(),
                description,
                steps: stored_recipe_steps(steps),
                publish_description: None,
                published_by: None,
                published_date: None,
                audit: Audit::created(at, principal),
            },
            published: Vec::new(),
        }
    }

    /// Apply an `UpdateRecipe` request's definition onto this recipe's WORKING version
    /// and stamp that version's last-modified pair, so a later read of the draft serves
    /// what the update wrote.
    ///
    /// `UpdateRecipe` "modifies the definition of the LATEST_WORKING version" (model:
    /// `UpdateRecipe`), so the draft is the only version it touches: a version a publish
    /// froze keeps the definition it was frozen with, and the recipe's own members (the
    /// name, the ARN, the tags, the project it is attached to) carry no member on this
    /// request at all. It is a PUT carrying the whole definition (model: `UpdateRecipe`
    /// `PUT /recipes/{Name}`, both definition members optional), so each definition
    /// member is REPLACED by what the request carries: an omitted `Steps` leaves the
    /// draft performing no step, exactly as an empty list does, and an omitted
    /// `Description` leaves it with none — the same rule [`DatasetRecord::apply_update`]
    /// applies to the other PUT update of a stored definition.
    pub fn apply_working_update(
        &mut self,
        description: Option<String>,
        steps: Vec<RecipeStep>,
        at: SystemTime,
        principal: String,
    ) {
        self.working.description = description;
        self.working.steps = stored_recipe_steps(steps);
        self.working.audit.modified(at, principal);
    }

    /// Append one step to this recipe's WORKING version and stamp that version's
    /// last-modified pair, so a later read of the draft serves the step as its last one.
    ///
    /// This is what an interactive session's action writes: a step performed in a session
    /// is applied to the recipe being developed in the project (model:
    /// `SendProjectSessionAction` — "the result of the recipe step will be returned, but
    /// not applied" is what asking for a PREVIEW instead does), so the draft gains that
    /// step and keeps the ones already applied, exactly where an `UpdateRecipe` carrying
    /// the whole list would have put it. The version a publish froze is untouched, like
    /// every other write of the draft ([`RecipeRecord::apply_working_update`]).
    ///
    /// The caller appends only while the draft has room ([`RecipeRecord::working_steps_at_capacity`]).
    pub fn append_working_step(&mut self, step: RecipeStep, at: SystemTime, principal: String) {
        self.working.steps.push(stored_recipe_step(step));
        self.working.audit.modified(at, principal);
    }

    /// Whether this recipe's working draft already holds as many steps as one may hold
    /// ([`MAX_WORKING_STEPS`]), which is what refuses the next append.
    ///
    /// Appending a step is a growth site a caller drives one request at a time, so the
    /// draft carries a ceiling and the append past it is refused rather than stored.
    pub fn working_steps_at_capacity(&self) -> bool {
        self.working.steps.len() >= MAX_WORKING_STEPS
    }

    /// Whether this recipe's published history already holds as many versions as one
    /// recipe may hold ([`MAX_PUBLISHED_RECIPE_VERSIONS`]), which is what refuses the
    /// next publish.
    ///
    /// Publishing freezes another version, so it is a growth site a caller drives one
    /// request at a time, exactly as appending a step to the draft is
    /// ([`RecipeRecord::working_steps_at_capacity`]): the history carries a ceiling and
    /// the publish past it is refused rather than appended, which is what keeps
    /// [`RecipeRecord::publish`] from growing the store without bound.
    pub fn published_versions_at_capacity(&self) -> bool {
        self.published.len() >= MAX_PUBLISHED_RECIPE_VERSIONS
    }

    /// The version a request's `RecipeVersion` names, or `None` when this recipe holds
    /// no such version.
    ///
    /// The identifier is either a numeric `X.Y` version or one of the two aliases the
    /// model documents, and omitting it asks for "the latest published version"
    /// (model: `DescribeRecipeRequest$RecipeVersion`) — so an absent identifier
    /// resolves exactly what [`LATEST_PUBLISHED`] does and nothing else: a recipe no
    /// publish has frozen a version of holds no latest-published version, and the
    /// working draft is NOT a fallback for it. `LATEST_WORKING`, or the working
    /// version's own number, is how that draft is addressed.
    pub fn resolve_version(&self, requested: Option<&str>) -> Option<&RecipeVersionRecord> {
        match requested_recipe_version(requested) {
            LATEST_PUBLISHED => self.published.last(),
            LATEST_WORKING => Some(&self.working),
            version if version == self.working.version => Some(&self.working),
            version => self.published.iter().find(|held| held.version == version),
        }
    }

    /// The version a request's `RecipeVersion` names, as a READ of it answers
    /// ([`RecipeVersionView`]): the version [`RecipeRecord::resolve_version`] resolves,
    /// plus the description that view of it reports.
    ///
    /// The recipe's LATEST_PUBLISHED view — which an omitted identifier asks for too —
    /// is the recipe AS PUBLISHED, so the description it reports is the one the publish
    /// carried for it (model: `PublishRecipeRequest$Description` — "A description of the
    /// recipe to be published, for this version of the recipe"), falling back to the
    /// frozen definition's own when that publish carried none. Every other identifier
    /// addresses a version's DEFINITION — the working draft, or a frozen version by its
    /// number — and reports the description that definition holds, which is the same
    /// description a listing reports for it
    /// ([`RecipeRecord::version_to_wire`]).
    pub fn resolve_version_view(&self, requested: Option<&str>) -> Option<RecipeVersionView<'_>> {
        let held = self.resolve_version(requested)?;
        let description = if requested_recipe_version(requested) == LATEST_PUBLISHED {
            held.publish_description
                .as_deref()
                .or(held.description.as_deref())
        } else {
            held.description.as_deref()
        };
        Some(RecipeVersionView { held, description })
    }

    /// Whether this recipe holds a version BESIDE its working one, which is what keeps
    /// that working version from being deleted (model: `BatchDeleteRecipeVersion` — "The
    /// LATEST_WORKING version will only be deleted if the recipe has no other versions").
    ///
    /// The question is asked of the versions the recipe holds when the request ARRIVES —
    /// "if you try to delete LATEST_WORKING while other versions exist" — so a request
    /// that names the working version together with every other one still runs into it.
    pub fn holds_other_versions(&self) -> bool {
        !self.published.is_empty()
    }

    /// The number the NEXT publish of this recipe freezes a version at: the major
    /// after the highest one this recipe holds, at minor 0.
    ///
    /// A version number is `X.Y`, major and minor, and `"0.0"` is not a valid one
    /// (model: `Recipe$RecipeVersion`); a recipe is created at major 0
    /// ([`INITIAL_RECIPE_VERSION`]), so the first publish of any recipe is `1.0` and
    /// each later one takes the next whole number.
    pub fn next_published_version(&self) -> String {
        let highest = self
            .published
            .iter()
            .chain(::std::iter::once(&self.working))
            .filter_map(|held| version_major(&held.version))
            .max()
            .unwrap_or(0);
        format!("{}.0", highest.saturating_add(1))
    }

    /// Renumber the working draft onto the highest major version this recipe holds
    /// published.
    ///
    /// The draft's number is a FUNCTION of the publish history rather than a number of
    /// its own: the working version is the first MINOR revision on top of the latest
    /// published major version, which is why a recipe no publish has frozen a version
    /// of sits at `0.1` ([`INITIAL_RECIPE_VERSION`]) — major 0, nothing published — and
    /// a recipe whose newest published version is major X carries its draft at `X.1`.
    /// So an operation that changes which versions this recipe holds published ends by
    /// calling this. [`RecipeRecord::publish`] is the one that does today; the rule binds
    /// any later handler that removes a published version too, since the draft's number
    /// is read off the history rather than stored independently of it. The draft keeps
    /// its definition and its audit across the renumber: it is the same draft, named for
    /// the major it now revises.
    fn renumber_working(&mut self) {
        // The HIGHEST published major, which is the same derivation
        // [`RecipeRecord::next_published_version`] reads the history with, so the two
        // never disagree about which major the recipe has reached.
        let published_major = self
            .published
            .iter()
            .filter_map(|held| version_major(&held.version))
            .max()
            .unwrap_or(0);
        self.working.version = format!("{published_major}.1");
    }

    /// Freeze this recipe's working version as a new published version, and answer the
    /// number it was frozen at.
    ///
    /// Publishing is ADDITIVE to the version history: it copies the definition the
    /// working version holds into a version of its own, numbered by
    /// [`RecipeRecord::next_published_version`] and appended to
    /// [`RecipeRecord::published`] (oldest first, so it becomes `LATEST_PUBLISHED`),
    /// while the working version carries on with the same definition as the draft
    /// development continues on. The FROZEN DEFINITION is the draft's, description
    /// included: what is frozen is the recipe as it stands, so reading that version
    /// back by its number (or listing it) answers with the definition the publish
    /// took. `description` is what the publish said about the recipe it published, kept
    /// beside the definition ([`RecipeVersionRecord::publish_description`]) because the
    /// recipe's latest-published view is what reports it.
    ///
    /// The draft is RENUMBERED onto the major just frozen
    /// ([`RecipeRecord::renumber_working`]): the draft revises the latest published
    /// major version, so publishing `X.0` leaves it at `X.1`. Its definition and its
    /// audit are untouched — a publish freezes a copy, it does not edit the draft.
    ///
    /// The caller publishes only while the history has room
    /// ([`RecipeRecord::published_versions_at_capacity`]), so this append is bounded by
    /// [`MAX_PUBLISHED_RECIPE_VERSIONS`] however many publishes a caller drives.
    pub fn publish(
        &mut self,
        description: Option<String>,
        at: SystemTime,
        principal: String,
    ) -> String {
        let frozen = RecipeVersionRecord {
            version: self.next_published_version(),
            description: self.working.description.clone(),
            steps: self.working.steps.clone(),
            publish_description: description,
            published_by: Some(principal.clone()),
            published_date: Some(at),
            // The frozen version is minted by this publish, so its create audit is
            // the publish itself rather than the draft's.
            audit: Audit::created(at, principal),
        };
        let version = frozen.version.clone();
        self.published.push(frozen);
        self.renumber_working();
        version
    }

    /// Remove the published versions `versions` names from this recipe's history, and
    /// renumber the working draft onto the major it now revises.
    ///
    /// A delete of a published version changes which versions the recipe holds, so the
    /// draft's number — a function of that history, not a number of its own
    /// ([`RecipeRecord::renumber_working`]) — is owed the same recomputation a publish
    /// owes it: dropping the newest published major leaves the draft revising the
    /// highest major that is left, and dropping every published version leaves it back
    /// at major 0. The draft keeps its definition and its audit: a delete of another
    /// version does not edit it.
    pub fn delete_published_versions(&mut self, versions: &[String]) {
        self.published
            .retain(|held| !versions.contains(&held.version));
        self.renumber_working();
    }

    /// The version `held` of this recipe as the modelled `Recipe` a listing carries.
    ///
    /// A `Recipe` item is one VERSION of a recipe (model: `Recipe$RecipeVersion`), so
    /// the definition members and the audit are the version's own — the same values
    /// `DescribeRecipe` answers for that version — while the members that belong to the
    /// recipe as a whole (its name, its ARN, its tags and the project it is attached to)
    /// are the record's, whichever of its versions is reported.
    pub fn version_to_wire(&self, held: &RecipeVersionRecord) -> Recipe {
        Recipe {
            created_by: Some(held.audit.created_by.clone()),
            create_date: Some(wire_date(held.audit.create_date)),
            // Absent until a mutating operation has modified this version.
            last_modified_by: held.audit.wire_last_modified_by(),
            last_modified_date: held.audit.wire_last_modified_date(),
            project_name: self.project_name.clone(),
            // Absent on a version no publish has frozen.
            published_by: held.published_by.clone(),
            published_date: held.published_date.map(wire_date),
            description: held.description.clone(),
            name: self.name.clone(),
            resource_arn: Some(self.resource_arn.clone()),
            steps: Some(held.steps.clone()),
            tags: wire_tags(&self.tags),
            recipe_version: Some(held.version.clone()),
        }
    }

    /// This recipe AT the version `requested` names, as the modelled `Recipe` a listing
    /// carries, or `None` when the recipe holds no such version.
    ///
    /// A listing that reports ONE version per recipe addresses that version exactly as a
    /// read of the recipe does ([`RecipeRecord::resolve_version_view`]): the definition
    /// and the audit are the resolved version's
    /// ([`RecipeRecord::version_to_wire`]), and the description is the one that VIEW of
    /// the version reports — what the publish said about the recipe when the
    /// latest-published view is the one addressed, the definition's own otherwise. A
    /// recipe no publish has frozen a version of therefore resolves no latest-published
    /// version, and a listing of that view leaves it out rather than reporting its draft.
    pub fn version_view_to_wire(&self, requested: Option<&str>) -> Option<Recipe> {
        let view = self.resolve_version_view(requested)?;
        Some(Recipe {
            description: view.description.map(ToString::to_string),
            ..self.version_to_wire(view.held)
        })
    }

    /// One page of the versions this recipe holds PUBLISHED, oldest first, from
    /// `resume_after` onwards.
    ///
    /// The published history is kept oldest first and numbered by increasing major
    /// version ([`RecipeRecord::publish`]), so the page walks it in version order and
    /// the returned token names the version this page ENDED on — the same contract
    /// [`page_map`] gives a name-keyed store, so a resumed call carries on at the next
    /// version rather than restarting. A token naming a version a later delete removed
    /// still resumes at the next version held, because the walk compares version
    /// numbers rather than positions.
    pub fn page_published_versions(
        &self,
        resume_after: Option<&str>,
        page_size: usize,
    ) -> Page<Recipe> {
        let after = resume_after.map(version_order);
        let mut remaining = self
            .published
            .iter()
            .filter(|held| after.is_none_or(|after| version_order(&held.version) > after));

        let mut items = Vec::new();
        let mut last_version: Option<String> = None;
        for held in remaining.by_ref().take(page_size) {
            items.push(self.version_to_wire(held));
            last_version = Some(held.version.clone());
        }

        Page {
            items,
            next_token: match (remaining.next().is_some(), last_version) {
                (true, Some(version)) => Some(encode_page_token(&version)),
                _ => None,
            },
        }
    }
}

/// A version identifier as the pair that ORDERS it against another: the major and
/// minor halves of a numeric `X.Y` version (model: `Recipe$RecipeVersion`).
///
/// An identifier that is not numeric — an alias, or a half too long to be a version
/// number — orders after every numeric one, so it never silently sorts among them.
fn version_order(version: &str) -> (u64, u64) {
    match version.split_once('.') {
        Some((major, minor)) => (
            major.parse().unwrap_or(u64::MAX),
            minor.parse().unwrap_or(u64::MAX),
        ),
        None => (u64::MAX, u64::MAX),
    }
}

/// The major half of a numeric `X.Y` version, or `None` when the identifier is not
/// numeric (an alias, say).
fn version_major(version: &str) -> Option<u64> {
    let (major, minor) = version.split_once('.')?;
    minor.parse::<u64>().ok()?;
    major.parse().ok()
}

impl ScheduleRecord {
    /// Apply an `UpdateSchedule` request's definition onto this record and stamp the
    /// audit's last-modified pair, so a later read serves what the update wrote.
    ///
    /// `UpdateSchedule` is a PUT that carries the schedule's whole definition (model:
    /// `UpdateSchedule` `PUT /schedules/{Name}` with `CronExpression` required and
    /// `JobNames` optional), so each definition member is REPLACED by what the request
    /// carries: an omitted `JobNames` leaves the schedule naming no job, exactly as an
    /// empty list does, rather than keeping the jobs it named before. `Name`, the ARN,
    /// the tags and the create pair are not this operation's to change — it carries no
    /// member for any of them.
    pub fn apply_update(
        &mut self,
        cron_expression: String,
        job_names: Vec<String>,
        at: SystemTime,
        principal: String,
    ) {
        self.cron_expression = cron_expression;
        self.job_names = job_names;
        self.audit.modified(at, principal);
    }

    /// This record as the modelled `Schedule` that `ListSchedules` returns.
    ///
    /// Every member a listing reports is the one `DescribeSchedule` reports for the same
    /// schedule (model: `Schedule` carries the same members as
    /// `DescribeScheduleResponse`), plus the account that owns it, so a client reading a
    /// schedule out of a listing learns what a read of it by name would say.
    pub fn to_wire(&self) -> Schedule {
        Schedule {
            account_id: Some(::engine::emulator_account_id().to_string()),
            created_by: Some(self.audit.created_by.clone()),
            create_date: Some(wire_date(self.audit.create_date)),
            // `JobNameList` is modelled `len 0..50`, so a schedule that names no job
            // reports an EMPTY list rather than omitting the member: zero jobs is a
            // value the list can carry.
            job_names: Some(self.job_names.clone()),
            last_modified_by: self.audit.wire_last_modified_by(),
            last_modified_date: self.audit.wire_last_modified_date(),
            resource_arn: Some(self.resource_arn.clone()),
            cron_expression: Some(self.cron_expression.clone()),
            tags: wire_tags(&self.tags),
            name: self.name.clone(),
        }
    }
}

impl JobRunRecord {
    /// Whether the WORK this run still owes ([`JobRunRecord::owed_work`]) has fallen due by
    /// `now`: the span a started run is in flight for has passed
    /// ([`RUN_COMPLETION_DUE_AFTER`]) and the run is still one that will write something —
    /// neither already finished nor asked to stop.
    ///
    /// A run's work is owed at the END of that span rather than performed by the start that
    /// admitted it, so nothing of the run exists while the run is reported in flight; it was
    /// owed at this instant whether or not anybody called, and whoever next touches the
    /// job's runs performs it ([`job_execution::perform_work_that_is_due`]).
    pub fn work_is_due(&self, now: SystemTime) -> bool {
        self.owed_work.is_some()
            && self.stop_requested_on.is_none()
            && !run_state_is_terminal(&self.state)
            && now >= self.started_on + RUN_COMPLETION_DUE_AFTER
    }

    /// Record the state this run's WORK reached, at the instant that work finished.
    ///
    /// A run reaches a terminal state because its work got there — reading the dataset,
    /// applying the recipe or computing the profile, and writing what it produced
    /// ([`job_execution::perform`]) — so WHICH state a run reports is settled HERE, by
    /// whoever performed it, rather than guessed later by a clock. That is what keeps a
    /// `SUCCEEDED` run backed by the objects the run wrote.
    ///
    /// The outcome is held as [`JobRunRecord::settled_work`] and is the state the run
    /// REPORTS once the span a started run is in flight for has passed
    /// ([`RUN_COMPLETION_DUE_AFTER`]): the end of a run is owed at one instant to every
    /// caller alike, so it is materialised by whoever next reads the run
    /// ([`JobRunRecord::advance_to`]) and here, against the run itself, for a run whose end
    /// is due already.
    ///
    /// `ExecutionTime` is the whole seconds the run consumed (model: "The amount of time,
    /// in seconds, during which the job run consumed resources"), measured from
    /// `StartedOn` to the instant the run completed ([`JobRunRecord::complete`]).
    ///
    /// Nothing is recorded for a run that is no longer this transition's to settle: a run a
    /// caller asked to stop keeps the stop's outcome ([`JobRunRecord::request_stop`]), and
    /// a run already in a terminal state keeps the one it reached.
    pub fn finish(&mut self, outcome: RunOutcome, finished: SystemTime) {
        if self.stop_requested_on.is_some() || run_state_is_terminal(&self.state) {
            return;
        }
        self.settled_work = Some(SettledWork {
            outcome,
            finished_on: finished,
        });
        // Reported here as well, so a run whose end is due already does not wait for a
        // reader to materialise it.
        self.advance_to(finished);
    }

    /// Report the state this run's own WORK settled, once that state is DUE by `now`:
    /// the terminal state the work reached, the instant the run completed, and the
    /// `ExecutionTime` that span consumed ([`JobRunRecord::complete`]).
    ///
    /// A run's end is owed from the instant its own work ANSWERED
    /// ([`JobRunRecord::finish`]), and never before the span a started run is in flight for
    /// has passed ([`RUN_COMPLETION_DUE_AFTER`]) — the work itself is owed at the end of that
    /// span ([`JobRunRecord::work_is_due`]), so for a run this emulator performs the two are
    /// the same instant: the state the run reports and the objects the run wrote never
    /// disagree. It is the same instant for every caller, so no operation sees a run in a
    /// state another operation would report differently, and whoever reads the run next only
    /// materialises what was already due.
    ///
    /// WHICH state a performed run reaches is never a clock's: it is the one its work
    /// recorded — except that a run whose job gave it a `Timeout`
    /// period shorter than a run attempts to run ([`RUN_ATTEMPT_DURATION`]) reports that
    /// cut-off instead: "a job that attempts to run longer than this timeout period ends with
    /// a status of `TIMEOUT`" (model: `CreateProfileJobRequest$Timeout`), so it ends
    /// `TIMEOUT`, having consumed exactly the period it was given — the duration the job
    /// documents, rather than the span this emulator took.
    ///
    /// Nothing is reported for a run that is no longer this transition's to settle: one a
    /// caller asked to stop, and one already in a terminal state.
    fn settle_the_work_it_answered(&mut self, now: SystemTime) {
        if run_state_is_terminal(&self.state) || self.stop_requested_on.is_some() {
            return;
        }
        let Some(settled) = self.settled_work.clone() else {
            return;
        };
        // The end of a run is owed from the instant its work answered, and never inside the
        // span the run is in flight for: a run whose work this emulator computed in
        // microseconds is still a run the service was performing.
        let due = settled
            .finished_on
            .max(self.started_on + RUN_COMPLETION_DUE_AFTER);
        if now < due {
            return;
        }
        let (outcome, completed_on) = match timeout_period(self.timeout) {
            Some(period) if run_cut_off_by_timeout(self.timeout) => {
                (RunOutcome::timed_out(), self.started_on + period)
            }
            _ => (settled.outcome, due),
        };
        self.complete(outcome, completed_on);
    }

    /// Materialise onto this run everything it is already owed by `now`.
    ///
    /// A run still in flight is reported `RUNNING` rather than `STARTING` once that span
    /// has passed ([`RUN_RUNNING_DUE_AFTER`]); a run whose end is DUE reports the
    /// state its work settled ([`JobRunRecord::settle_the_work_it_answered`]); and a run a
    /// caller asked to stop reaches the terminal `STOPPED` ([`RUN_STOPPED_DUE_AFTER`]). Every
    /// one of them was owed at this instant whether or not anybody called, and WHICH state a
    /// performed run reaches is never this clock's.
    ///
    /// A run nothing finished is given up on: a run still non-terminal after the period a
    /// run attempts to run ([`RUN_ATTEMPT_DURATION`]) is one whose work never reported an
    /// outcome — the work was taken to be performed and the task performing it did not get
    /// to the end — so it reports `FAILED` carrying [`UNPERFORMED_RUN_MESSAGE`], rather than
    /// being reported as in flight for
    /// ever and holding every later start of its job off
    /// ([`ComAmazonawsDatabrewAwsgluedatabrewState::run_in_flight`]). Nothing may be
    /// reported as succeeded for work that did not finish. A run that still OWES its work
    /// ([`JobRunRecord::owed_work`]) is NOT one nothing performed: that work falls due on
    /// the clock and is performed by whoever next touches the job's runs
    /// ([`job_execution::perform_work_that_is_due`]), so it is never given up on unasked.
    pub fn advance_to(&mut self, now: SystemTime) {
        if self.state == "STARTING" && now >= self.started_on + RUN_RUNNING_DUE_AFTER {
            self.state = "RUNNING".to_string();
        }
        // The end of a run whose work has answered, owed from the instant it answered.
        self.settle_the_work_it_answered(now);
        if !run_state_is_terminal(&self.state)
            && self.stop_requested_on.is_none()
            // A run whose work DID answer is not one nothing performed: it reports the state
            // that work settled, once that is due above, and never this give-up.
            && self.settled_work.is_none()
            // Neither is a run whose work is still owed: nothing has had to perform it yet.
            && self.owed_work.is_none()
            && now >= self.started_on + RUN_ATTEMPT_DURATION
        {
            let given_up_at = self.started_on + RUN_ATTEMPT_DURATION;
            self.complete(
                RunOutcome::failed(UNPERFORMED_RUN_MESSAGE.to_string()),
                given_up_at,
            );
        }
        // A run a caller asked to stop reaches the terminal `STOPPED` on the clock too,
        // owed from the instant the stop was asked for rather than from the start.
        if self.state == "STOPPING" {
            if let Some(requested) = self.stop_requested_on {
                if now >= requested + RUN_STOPPED_DUE_AFTER {
                    self.complete(RunOutcome::stopped(), requested + RUN_STOPPED_DUE_AFTER);
                }
            }
        }
    }

    /// Record that a caller asked for this run to be stopped at `requested`: the run
    /// reports `STOPPING` and is owed the terminal `STOPPED`
    /// ([`RUN_STOPPED_DUE_AFTER`]).
    ///
    /// Called ONLY from `StopJobRun` — the operation whose documented effect is to stop a
    /// run — and only for a run that has not finished: a run already in a terminal state
    /// keeps the state its own work reached. A run stopped while its work was still in
    /// flight reaches the stop's own terminal state instead of that work's
    /// ([`JobRunRecord::finish`] records nothing against a run a caller asked to stop).
    ///
    /// A run stopped before its work fell due does not perform it at all: the work the run
    /// still owed is DROPPED, so a stopped run writes nothing — there is no artifact of a
    /// run the service was asked to stop before it did anything.
    pub fn request_stop(&mut self, requested: SystemTime) {
        self.state = "STOPPING".to_string();
        self.stop_requested_on = Some(requested);
        self.owed_work = None;
    }

    /// Record that this run finished at `completed_on` in `outcome`'s state, with the
    /// `ExecutionTime` that span consumed.
    ///
    /// One place settles the three members a finished run reports, so the state a run ends
    /// in and the duration it reports cannot be set apart from each other — whether the
    /// run finished its work, was cut off by its timeout, or was stopped by a caller.
    pub fn complete(&mut self, outcome: RunOutcome, completed_on: SystemTime) {
        self.state = outcome.state;
        self.error_message = outcome.error_message;
        self.completed_on = Some(completed_on);
        self.execution_time = completed_on
            .duration_since(self.started_on)
            .unwrap_or_default()
            .as_secs()
            .min(i32::MAX as u64) as i32;
    }

    /// This record as the modelled `JobRun` that `ListJobRuns` returns.
    pub fn to_wire(&self) -> JobRun {
        JobRun {
            attempt: self.attempt,
            completed_on: self.completed_on.map(wire_date),
            dataset_name: self.dataset_name.clone(),
            error_message: self.error_message.clone(),
            execution_time: self.execution_time,
            job_name: Some(self.job_name.clone()),
            run_id: Some(self.run_id.clone()),
            state: Some(self.state.clone()),
            log_subscription: self.log_subscription.clone(),
            log_group_name: self.log_group_name.clone(),
            outputs: wire_list(&self.outputs),
            data_catalog_outputs: wire_list(&self.data_catalog_outputs),
            database_outputs: wire_list(&self.database_outputs),
            recipe_reference: self.recipe_reference.clone(),
            started_by: Some(self.started_by.clone()),
            started_on: Some(wire_date(self.started_on)),
            job_sample: self.job_sample.clone(),
            validation_configurations: wire_list(&self.validation_configurations),
        }
    }
}

/// An instant as the modelled `Date` timestamp.
///
/// The instant is taken to the MILLISECOND. This protocol carries a timestamp as an
/// epoch-seconds number, and the number it carries is one of at most millisecond
/// precision, so the finer reading the host clock happens to offer is not part of the
/// value: a client reading the number back, or re-sending it, sees a form the service
/// defines, and two instants are not ordered on digits it does not define.
pub fn wire_date(at: SystemTime) -> ::aws_smithy_types::DateTime {
    let since_epoch = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    ::aws_smithy_types::DateTime::from_millis(
        i64::try_from(since_epoch.as_millis()).unwrap_or_default(),
    )
}

/// A stored tag map as the modelled `TagMap`: absent rather than empty, because
/// `TagMap` is `len 1..200` and an untagged resource carries no map at all.
///
/// The conversion itself is [`wire_recipe_tags`]; what this adds is the rule that an
/// empty map is left out, which is how a tag map NESTED in a reported structure is
/// answered.
pub fn wire_tags(tags: &BTreeMap<String, String>) -> Option<HashMap<String, String>> {
    Some(wire_recipe_tags(tags)).filter(|tags| !tags.is_empty())
}

/// A stored tag map as the whole `Tags` member a RECIPE READ answers with: the map
/// itself, holding no entry when the recipe carries no tag.
///
/// Where [`wire_tags`] omits an empty map, this map is answered as it stands, which is
/// why it is NOT an `Option`: the recipe read reports the recipe's whole tag set, and "no
/// tags" is the empty set rather than a member a client has to test for presence before
/// it can enumerate or diff them. The two differ because the member of a response and the
/// member of a nested `Recipe` a listing carries are reported differently: the listing's
/// item leaves the empty map out ([`RecipeRecord::version_to_wire`]).
pub fn wire_recipe_tags(tags: &BTreeMap<String, String>) -> HashMap<String, String> {
    tags.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// A stored list as a modelled `len 1..` list member: absent rather than empty.
pub fn wire_list<T: Clone>(items: &[T]) -> Option<Vec<T>> {
    if items.is_empty() {
        None
    } else {
        Some(items.to_vec())
    }
}

/// The modelled `TagMap` as stored tags.
pub fn stored_tags(tags: Option<&HashMap<String, String>>) -> BTreeMap<String, String> {
    tags.map(|tags| tags.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default()
}

/// The region this request is scoped to: the one its SigV4 credential scope names,
/// else [`DEFAULT_REGION`].
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The IAM user name of the identity this emulator's long-term credentials speak for.
///
/// The emulator publishes exactly ONE long-term identity, and STS is what defines it:
/// `GetCallerIdentity` answers `arn:aws:iam::<account>:user/emulator` for every request
/// whose access key id names no session (`AMBIENT_USER_NAME` in
/// `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/src/state.rs`).
const AMBIENT_USER_NAME: &str = "emulator";

/// The principal that made this request, as the ARN DataBrew reports in
/// `CreatedBy`/`LastModifiedBy`/`StartedBy` (model: `DescribeRulesetResponse$CreatedBy`
/// — "The Amazon Resource Name (ARN) of the user who created the ...").
///
/// Server-derived from the emulator's own identity contract, never from the request:
/// it is the ARN of the identity a request signed with this emulator's credentials
/// speaks for, which is the one [`AMBIENT_USER_NAME`] names. An access key id is a
/// credential id, not a user name, so it is never rendered into an IAM ARN — a thing
/// no AWS rule produces. The value is therefore the same on every call and across
/// restarts, exactly as the IAM identity behind one set of credentials is.
pub fn request_principal() -> String {
    ::engine::emulator_arn("iam", "", &format!("user/{AMBIENT_USER_NAME}"))
}

/// The ARN of a DataBrew resource of `kind` (`dataset`, `job`, `recipe`, ...).
pub fn resource_arn(region: &str, kind: &str, name: &str) -> String {
    ::engine::emulator_arn("databrew", region, &format!("{kind}/{name}"))
}

/// How many characters a minted `ClientSessionId` carries: enough to be unguessable,
/// well inside the modelled `len 1..255`.
const CLIENT_SESSION_ID_CHARS: usize = 32;

/// A fresh `ClientSessionId` for an interactive project session — "a system-generated
/// identifier for the session" (model: `StartProjectSessionResponse$ClientSessionId`) —
/// or `None` when the credential store minted no secret to build one from, which leaves
/// the operation to refuse rather than report an id it made up.
///
/// The id addresses the SESSION rather than authenticating to this emulator, so it must
/// never be accepted as a SigV4 credential — but the model marks it `@sensitive`, it is
/// handed to one caller and a later session action is performed under it, and nothing in
/// a service may construct a secret itself. It is therefore minted by the one component
/// that generates secrets, the emulator's credential store, and then removed from that
/// store again: the caller gets the id, the emulator keeps no credential it would accept,
/// and nothing accumulates per call.
///
/// Only the alphanumeric characters of the minted secret are kept, because
/// `ClientSessionId` is `^[a-zA-Z0-9][a-zA-Z0-9-]*$` (model: the same member): every
/// character of the id a client sends back is then one the pattern admits.
pub fn mint_client_session_id(store: &::emulator_server::CredentialStore) -> Option<String> {
    let minted = store.create(&::emulator_server::aws_credentials::AWS_SESSION);
    let session_id: Option<String> = minted
        .secret(::emulator_server::aws_credentials::SESSION_TOKEN)
        .map(|secret| {
            secret
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .take(CLIENT_SESSION_ID_CHARS)
                .collect()
        });
    // Reclaimed on EVERY path: the id is not a credential of this emulator (see above),
    // so a mint that yielded no secret must not leave one behind either.
    let _ = store.delete(&minted.id);
    session_id.filter(|session_id| session_id.chars().count() == CLIENT_SESSION_ID_CHARS)
}

/// The CloudWatch log group a job's runs log to, when the job subscribes to logs.
pub fn log_group_name(job_name: &str) -> String {
    format!("/aws-glue-databrew/jobs-{job_name}")
}

/// The `Source` a stored `Input` implies: which of the three input definitions it
/// carries (model: `Source` is one of `S3`, `DATA-CATALOG`, `DATABASE`). `None`
/// when the input carries none of them, which is not a dataset DataBrew can read.
pub fn source_of(input: &Input) -> Option<&'static str> {
    if input.s3_input_definition.is_some() {
        Some("S3")
    } else if input.data_catalog_input_definition.is_some() {
        Some("DATA-CATALOG")
    } else if input.database_input_definition.is_some() {
        Some("DATABASE")
    } else {
        None
    }
}

/// Refuse a name outside the character set DataBrew documents for it: "Valid
/// characters are alphanumeric (A-Z, a-z, 0-9), hyphen (-), period (.), and space"
/// (model: `CreateDatasetRequest$Name`, `CreateRecipeJobRequest$Name`). A name of
/// nothing but spaces names no resource, so it is refused too.
///
/// `Err` carries the message of the `ValidationException` to answer with; the
/// modelled length bounds are already enforced before a handler runs.
pub fn validate_resource_name(member: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err(format!("{member} must not be blank"));
    }
    match value
        .chars()
        .find(|c| !(c.is_ascii_alphanumeric() || *c == '-' || *c == '.' || *c == ' '))
    {
        Some(bad) => Err(format!(
            "{member} contains the invalid character '{bad}': valid characters are \
             alphanumeric (A-Z, a-z, 0-9), hyphen (-), period (.), and space"
        )),
        None => Ok(()),
    }
}

/// Refuse a `RecipeVersion` that is not an identifier DataBrew documents.
///
/// The documented forms are a numeric `X.Y` version — major and minor, both required,
/// each at most 6 digits, neither negative, and not `0.0` — or the `LATEST_WORKING`
/// and `LATEST_PUBLISHED` aliases (model: `Recipe$RecipeVersion`). The modelled length
/// bounds (1..16) are already enforced before a handler runs.
///
/// `Err` carries the message of the `ValidationException` to answer with.
pub fn validate_recipe_version(member: &str, value: &str) -> Result<(), String> {
    if value == LATEST_WORKING || value == LATEST_PUBLISHED {
        return Ok(());
    }
    let malformed = || {
        Err(format!(
            "{member} must be a numeric version X.Y, with X and Y of at most \
             {RECIPE_VERSION_MAX_DIGITS} digits and not 0.0, or {LATEST_WORKING} or \
             {LATEST_PUBLISHED}"
        ))
    };
    let Some((major, minor)) = value.split_once('.') else {
        return malformed();
    };
    for half in [major, minor] {
        if half.is_empty()
            || half.len() > RECIPE_VERSION_MAX_DIGITS
            || !half.bytes().all(|byte| byte.is_ascii_digit())
        {
            return malformed();
        }
    }
    // "0.0" isn't a valid version, whichever way it is written.
    if major.bytes().chain(minor.bytes()).all(|byte| byte == b'0') {
        return malformed();
    }
    Ok(())
}

/// One field of a DataBrew cron expression: the values and wildcards it accepts.
///
/// The six fields, their ranges and their wildcards are the ones the Glue DataBrew
/// Developer Guide's "Cron expressions" page documents — the page the model's
/// `CreateScheduleRequest$CronExpression` doc links to
/// (<https://docs.aws.amazon.com/databrew/latest/dg/jobs.cron.html>):
/// `cron(minutes hours day-of-month month day-of-week year)`, with minutes 0-59,
/// hours 0-23, day-of-month 1-31, month 1-12 or JAN-DEC, day-of-week 1-7 or
/// SUN-SAT, and year 1970-2199.
struct CronField {
    /// The lowest numeric value the field accepts.
    min: u32,
    /// The highest numeric value the field accepts.
    max: u32,
    /// The aliases the field accepts, the one for [`CronField::min`] first.
    names: &'static [&'static str],
    /// Whether `?` ("no specific value") is a value of this field.
    question: bool,
    /// Whether `L` ("last") is a value of this field.
    last: bool,
    /// Whether `W` ("nearest weekday") is a value of this field.
    weekday: bool,
    /// Whether `#` ("nth day of the month") is a value of this field.
    nth: bool,
}

/// The month aliases the guide lists for the month field, January first.
const MONTH_NAMES: &[&str] = &[
    "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
];

/// The day aliases the guide lists for the day-of-week field. Sunday is the field's
/// lowest value (1), which is where AWS cron differs from standard cron's 0.
const DAY_OF_WEEK_NAMES: &[&str] = &["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];

/// The six fields of a DataBrew cron expression, in the order they are written.
const CRON_FIELDS: [CronField; 6] = [
    // minutes
    CronField {
        min: 0,
        max: 59,
        names: &[],
        question: false,
        last: false,
        weekday: false,
        nth: false,
    },
    // hours
    CronField {
        min: 0,
        max: 23,
        names: &[],
        question: false,
        last: false,
        weekday: false,
        nth: false,
    },
    // day-of-month
    CronField {
        min: 1,
        max: 31,
        names: &[],
        question: true,
        last: true,
        weekday: true,
        nth: false,
    },
    // month
    CronField {
        min: 1,
        max: 12,
        names: MONTH_NAMES,
        question: false,
        last: false,
        weekday: false,
        nth: false,
    },
    // day-of-week
    CronField {
        min: 1,
        max: 7,
        names: DAY_OF_WEEK_NAMES,
        question: true,
        last: true,
        weekday: false,
        nth: true,
    },
    // year
    CronField {
        min: 1970,
        max: 2199,
        names: &[],
        question: false,
        last: false,
        weekday: false,
        nth: false,
    },
];

/// The message DataBrew answers a `ValidationException` with when a schedule's
/// `CronExpression` is not written as a cron expression at all.
///
/// This sentence reports the expected FORM and names no part of the request, so it is
/// reserved for input that is not a `cron(...)` expression — a bare field list, another
/// expression language, free text. An input that IS written as one, but whose fields
/// DataBrew cannot read, is answered by [`invalid_cron_expression_message`] instead.
pub const INVALID_CRON_EXPRESSION_FORMAT_MESSAGE: &str =
    "Invalid schedule cron expression. Expected format: Cron(CRON_EXPRESSION)";

/// The message DataBrew answers a `ValidationException` with when a `CronExpression` is
/// written as a cron expression but is not one it can read — a field outside its
/// published range, a malformed term, the wrong field count.
///
/// The fixed text is followed by the expression the request carried, verbatim, which is
/// what tells a caller submitting several schedules WHICH expression was refused.
pub fn invalid_cron_expression_message(expression: &str) -> String {
    format!("Invalid schedule cron expression: {expression}")
}

/// Refuse a `CronExpression` that is not a cron expression DataBrew accepts.
///
/// A schedule runs its jobs on the dates and times its cron expression names, so the
/// expression must be one: `cron(` + the six documented fields + `)`, each field a
/// comma-separated list of values, ranges, steps and the wildcards that field accepts,
/// with `?` in exactly one of day-of-month and day-of-week. The modelled `len 1..512`
/// bound is already enforced before a handler runs; the rest is not.
///
/// The two refusals are distinct classes: input that is not written as a `cron(...)`
/// expression is told the expected form, and input written as one whose fields do not
/// read is told so with the expression echoed back.
///
/// `Err` carries the message of the `ValidationException` to answer with.
pub fn validate_cron_expression(value: &str) -> Result<(), String> {
    let Some(body) = value
        .strip_prefix("cron(")
        .and_then(|body| body.strip_suffix(')'))
    else {
        return Err(INVALID_CRON_EXPRESSION_FORMAT_MESSAGE.to_string());
    };

    if cron_body_is_valid(body) {
        Ok(())
    } else {
        Err(invalid_cron_expression_message(value))
    }
}

/// Whether the body between a cron expression's parentheses is one DataBrew reads: the
/// six documented fields, each a value of its own field, and `?` in exactly one of
/// day-of-month and day-of-week.
fn cron_body_is_valid(body: &str) -> bool {
    let fields: Vec<&str> = body.split_whitespace().collect();
    if fields.len() != CRON_FIELDS.len() {
        return false;
    }

    if !fields
        .iter()
        .zip(CRON_FIELDS.iter())
        .all(|(field, spec)| cron_field_is_valid(spec, field))
    {
        return false;
    }

    // The guide's limit: "You can't specify the Day-of-month and Day-of-week fields in
    // the same cron expression. If you specify a value (or a *) in one of the fields,
    // you must use a ? (question mark) in the other." So exactly one of the two is `?`.
    let day_of_month_unspecified = fields[2] == "?";
    let day_of_week_unspecified = fields[4] == "?";
    day_of_month_unspecified != day_of_week_unspecified
}

/// Whether one field of a cron expression is one `spec` accepts: the single value `?`
/// where the field has it, else a comma-separated list of terms.
fn cron_field_is_valid(spec: &CronField, field: &str) -> bool {
    if field == "?" {
        return spec.question;
    }
    field
        .split(',')
        .all(|term| cron_term_is_valid(spec, term))
}

/// Whether one comma-separated term of a field is one `spec` accepts: `*`, a value, a
/// `low-high` range, any of those with a `/step` increment, or one of the field's
/// wildcards (`L`, `LW`, `<day>W`, `<day>L`, `<day>#<nth>`).
fn cron_term_is_valid(spec: &CronField, term: &str) -> bool {
    let (base, step) = match term.split_once('/') {
        Some((base, step)) => (base, Some(step)),
        None => (term, None),
    };
    // A step is the increment between values, so it is a positive integer.
    if let Some(step) = step {
        if cron_number(step).is_none_or(|step| step < 1) {
            return false;
        }
    }
    if base == "*" {
        return true;
    }
    if let Some((low, high)) = base.split_once('-') {
        return match (cron_value(spec, low), cron_value(spec, high)) {
            (Some(low), Some(high)) => low <= high,
            _ => false,
        };
    }
    // `L` is the last day of the month or week and `LW` the last weekday of the month.
    if spec.last && (base == "L" || (spec.weekday && base == "LW")) {
        return true;
    }
    if spec.weekday {
        if let Some(day) = base.strip_suffix('W') {
            return cron_value(spec, day).is_some();
        }
    }
    if spec.last {
        if let Some(day) = base.strip_suffix('L') {
            return cron_value(spec, day).is_some();
        }
    }
    if spec.nth {
        if let Some((day, nth)) = base.split_once('#') {
            // `#` takes the 1st to 5th such day of the month.
            return cron_value(spec, day).is_some()
                && cron_number(nth).is_some_and(|nth| (1..=5).contains(&nth));
        }
    }
    cron_value(spec, base).is_some()
}

/// One value of `spec`'s field: a number in its range, or one of its aliases.
fn cron_value(spec: &CronField, token: &str) -> Option<u32> {
    let alias = token.to_ascii_uppercase();
    if let Some(index) = spec.names.iter().position(|name| *name == alias) {
        return Some(spec.min + index as u32);
    }
    cron_number(token).filter(|value| (spec.min..=spec.max).contains(value))
}

/// A cron token as a plain decimal number: digits only, so a sign or a stray
/// character is not a cron value.
fn cron_number(token: &str) -> Option<u32> {
    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    token.parse().ok()
}

/// One page of a listing, and the token that resumes after it.
#[derive(Debug, Clone)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_token: Option<String>,
}

/// Page `map` (a name-keyed store) from `resume_after` onwards, WITHOUT
/// materialising it: the walk is a `BTreeMap` range that starts after the token's
/// key and stops at the end of the page, so neither the work nor the allocation is
/// sized by the store. `to_item` converts only the entries on this page.
///
/// The returned token is opaque and names where this page ENDED, so the next call
/// resumes at the following entry rather than restarting.
pub fn page_map<V, T>(
    map: &BTreeMap<String, V>,
    resume_after: Option<&str>,
    page_size: usize,
    to_item: impl Fn(&V) -> T,
) -> Page<T> {
    page_map_where(map, resume_after, page_size, |_| true, to_item)
}

/// [`page_map`] over the entries `keep` admits: a listing whose request NARROWS what it
/// reports (model: a `ListJobs` naming a `DatasetName` "returns only those jobs that act
/// on the specified dataset") pages the entries that match, so a page is full whenever
/// enough matching entries remain rather than being thinned by the ones that do not.
///
/// The token still names the last entry this page REPORTED, and the walk stays a
/// `BTreeMap` range, so resuming after it skips exactly what was already served.
pub fn page_map_where<V, T>(
    map: &BTreeMap<String, V>,
    resume_after: Option<&str>,
    page_size: usize,
    keep: impl Fn(&V) -> bool,
    to_item: impl Fn(&V) -> T,
) -> Page<T> {
    page_map_filter_map(map, resume_after, page_size, |value| {
        keep(value).then(|| to_item(value))
    })
}

/// [`page_map_where`] where deciding whether an entry is reported and converting it are
/// ONE step: `to_item` answers `None` for an entry this listing does not report (a
/// resource that holds nothing at the version the request addressed, say) and the item
/// otherwise.
///
/// The token still names the last entry this page REPORTED, and the walk stays a
/// `BTreeMap` range, so resuming after it skips exactly what was already served.
pub fn page_map_filter_map<V, T>(
    map: &BTreeMap<String, V>,
    resume_after: Option<&str>,
    page_size: usize,
    to_item: impl Fn(&V) -> Option<T>,
) -> Page<T> {
    let lower = match resume_after {
        Some(key) => Bound::Excluded(key.to_string()),
        None => Bound::Unbounded,
    };

    let mut entries = map
        .range((lower, Bound::Unbounded))
        .filter_map(|(key, value)| to_item(value).map(|item| (key, item)));
    let mut items = Vec::new();
    let mut last_key: Option<String> = None;
    for (key, item) in entries.by_ref().take(page_size) {
        items.push(item);
        last_key = Some(key.clone());
    }

    Page {
        items,
        next_token: match (entries.next().is_some(), last_key) {
            (true, Some(key)) => Some(encode_page_token(&key)),
            _ => None,
        },
    }
}

/// The page size to serve a request that asked for `max_results`, clamped
/// server-side to the modelled 1..100 so a caller cannot ask for an unbounded page.
pub fn page_size(max_results: Option<i32>) -> usize {
    max_results.unwrap_or(MAX_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE) as usize
}

/// The key a request's `nextToken` resumes after, or the `ValidationException`
/// message to answer with for a token this service did not mint.
pub fn page_resume_after(next_token: Option<&str>) -> Result<Option<String>, String> {
    match next_token {
        Some(token) => decode_page_token(token).map(Some),
        None => Ok(None),
    }
}

/// The opaque pagination token naming the last key of a page.
fn encode_page_token(key: &str) -> String {
    hex::encode(key.as_bytes())
}

/// The key an opaque pagination token names, or the `ValidationException` message
/// for a token this service did not mint.
///
/// The message names the token the request carried, which is what tells a caller WHICH
/// of its tokens was refused when it is following several listings at once.
fn decode_page_token(token: &str) -> Result<String, String> {
    hex::decode(token)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| invalid_next_token_message(token))
}

/// The `ValidationException` message every paged listing of this service answers a
/// token it did not issue with, naming that token.
pub fn invalid_next_token_message(token: &str) -> String {
    format!("Invalid next token: {token}")
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsDatabrewAwsgluedatabrewState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsDatabrewAwsgluedatabrewState>)
}

/// The clock a started run moves on: a run is in flight for the span after its START, its
/// own WORK falls due at the end of that span, and the state that work settles is reported
/// from the instant it answered — so what a run reports and what a run has written never
/// disagree.
#[cfg(test)]
mod run_in_flight_window {
    use super::*;

    /// A run of one job, admitted at `started_on` with nothing performed yet and nothing
    /// owed — the record of a run whose work was taken to be performed and never came back.
    fn admitted_at(started_on: SystemTime) -> JobRunRecord {
        JobRunRecord {
            run_id: "db_test".to_string(),
            job_name: "job".to_string(),
            dataset_name: None,
            state: "STARTING".to_string(),
            attempt: 0,
            execution_time: 0,
            started_on,
            started_by: "principal".to_string(),
            completed_on: None,
            error_message: None,
            outputs: Vec::new(),
            data_catalog_outputs: Vec::new(),
            database_outputs: Vec::new(),
            recipe_reference: None,
            log_subscription: None,
            log_group_name: None,
            timeout: NO_TIMEOUT,
            job_sample: None,
            profile_configuration: None,
            validation_configurations: Vec::new(),
            stop_requested_on: None,
            settled_work: None,
            owed_work: None,
        }
    }

    /// A run of one job admitted at `started_on` that still OWES its work — the record
    /// `StartJobRun` writes, which carries what the run is to be performed with once that
    /// work falls due. WHICH work it is does not decide any transition here, so the plan is
    /// the one that needs nothing read.
    fn admitted_owing_work_at(started_on: SystemTime) -> JobRunRecord {
        JobRunRecord {
            owed_work: Some(job_execution::OwedWork {
                region: DEFAULT_REGION.to_string(),
                plan: job_execution::RunPlan::Unperformable("nothing to read".to_string()),
            }),
            ..admitted_at(started_on)
        }
    }

    /// How long performing a run took once its work fell due. The rows span the class the
    /// rule generalises over: work that answered in no time at all, inside the window, a
    /// whole window, and well past it — up to just short of the period a run attempts to run
    /// ([`RUN_ATTEMPT_DURATION`]), which bounds how long a run may be performed for at all.
    fn work_durations() -> Vec<(&'static str, Duration)> {
        vec![
            ("work that answered in no time at all", Duration::ZERO),
            ("work that answered inside a window", RUN_RUNNING_DUE_AFTER),
            ("work that took a whole window", RUN_COMPLETION_DUE_AFTER),
            ("work that took several windows", RUN_COMPLETION_DUE_AFTER * 7),
            (
                "work that took nearly as long as a run may run",
                RUN_ATTEMPT_DURATION - RUN_COMPLETION_DUE_AFTER - Duration::from_secs(1),
            ),
        ]
    }

    /// A run is in flight for the window after its START, its own work falls due at the end
    /// of that window and not before, and the state that work settles is reported from the
    /// instant it answered — however long performing it took.
    #[test]
    fn a_run_is_in_flight_until_its_work_is_due_and_reports_what_that_work_settled() {
        let started_on = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let due = started_on + RUN_COMPLETION_DUE_AFTER;
        for (case, work) in work_durations() {
            // Through the whole window the run is in flight, has completed nothing, and owes
            // work nothing has had to perform yet.
            let mut run = admitted_owing_work_at(started_on);
            for inside in [
                started_on,
                started_on + RUN_RUNNING_DUE_AFTER,
                due - Duration::from_millis(1),
            ] {
                run.advance_to(inside);
                assert!(
                    !run.work_is_due(inside) && !run_state_is_terminal(&run.state),
                    "case {case:?}: inside the window a run is in flight and owes its work \
                     still, got {:?} at {inside:?}",
                    run.state
                );
                assert_eq!(
                    run.completed_on, None,
                    "case {case:?}: a run still in flight has not completed, got {:?}",
                    run.completed_on
                );
            }

            // At the window's end the work is DUE, and the run is still in flight until that
            // work answers: nothing is reported for work that has not run.
            run.advance_to(due);
            assert!(
                run.work_is_due(due) && !run_state_is_terminal(&run.state),
                "case {case:?}: at the window's end the work is due and the run still in \
                 flight, got {:?}",
                run.state
            );

            // ...and from the instant that work answers the run reports the state it
            // settled, having consumed the span from its start to that instant.
            let answered = due + work;
            let mut ended = run.clone();
            ended.owed_work = None;
            ended.finish(RunOutcome::succeeded(), answered);
            assert_eq!(
                (ended.state.as_str(), ended.completed_on),
                ("SUCCEEDED", Some(answered)),
                "case {case:?}: expected the state the work settled at {answered:?}, got {:?} \
                 {:?}",
                ended.state,
                ended.completed_on
            );
            assert_eq!(
                ended.execution_time,
                (RUN_COMPLETION_DUE_AFTER + work).as_secs() as i32,
                "case {case:?}: ExecutionTime is the span the run consumed, got {}",
                ended.execution_time
            );

            // A later read materialises nothing further: the run no longer moves.
            let mut later = ended.clone();
            later.advance_to(answered + RUN_ATTEMPT_DURATION * 10);
            assert_eq!(
                (later.state.as_str(), later.completed_on, later.error_message),
                ("SUCCEEDED", Some(answered), None),
                "case {case:?}: a run that has ended keeps the state it reached, got {:?}",
                later.state
            );
        }
    }

    /// The give-up is for a run whose work was taken to be performed and never reported an
    /// outcome. A run that still OWES its work is not that run — its work falls due on the
    /// clock and is performed by whoever next touches the job's runs — and neither is a run
    /// whose work DID answer, however long that work took.
    #[test]
    fn only_a_run_whose_taken_work_never_answered_is_given_up_on() {
        let started_on = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let given_up_at = started_on + RUN_ATTEMPT_DURATION;

        let mut unperformed = admitted_at(started_on);
        unperformed.advance_to(given_up_at);
        assert_eq!(
            (
                unperformed.state.as_str(),
                unperformed.error_message.as_deref()
            ),
            ("FAILED", Some(UNPERFORMED_RUN_MESSAGE)),
            "case \"work that was taken and never answered\": expected the run given up on, got \
             {:?} {:?}",
            unperformed.state,
            unperformed.error_message
        );

        let mut owing = admitted_owing_work_at(started_on);
        owing.advance_to(given_up_at);
        assert!(
            !run_state_is_terminal(&owing.state) && owing.work_is_due(given_up_at),
            "case \"work still owed\": a run nothing has had to perform is not given up on, got \
             {:?} {:?}",
            owing.state,
            owing.error_message
        );

        for (case, work) in work_durations() {
            let answered = started_on + RUN_COMPLETION_DUE_AFTER + work;
            let mut run = admitted_at(started_on);
            run.finish(RunOutcome::succeeded(), answered);
            assert_eq!(
                (run.state.as_str(), run.error_message.as_deref()),
                ("SUCCEEDED", None),
                "case {case:?}: expected the state the work settled, got {:?} {:?}",
                run.state,
                run.error_message
            );
            // Read well past the period a run attempts to run: the work answered, so the
            // give-up is never this run's.
            run.advance_to(answered + RUN_ATTEMPT_DURATION);
            assert_eq!(
                (run.state.as_str(), run.error_message.as_deref()),
                ("SUCCEEDED", None),
                "case {case:?}: work that answered is never given up on, got {:?} {:?}",
                run.state,
                run.error_message
            );
        }
    }
}
