// SPDX-License-Identifier: CC0-1.0

//! The SHAPE of the identifiers CodeBuild takes as plain strings.
//!
//! Most identifiers a request carries are constrained by the model — a fleet's own
//! `CreateFleetInput$name` targets `FleetName`, which carries the `@pattern` — so the
//! boundary validator refuses a malformed one before any handler runs. The batch and
//! per-sandbox operations do NOT: their identifier members target `NonEmptyString`
//! (`BatchGetFleetsInput$names`, `ListCommandExecutionsForSandboxInput$sandboxId`), so
//! the constraint walk passes anything non-empty and the rule belongs to the service.
//!
//! Each rule below is the SYNTAX question only — whether the value can name a resource
//! of that kind at all — which is what keeps the two absent-input classes apart: a
//! value that is not an identifier is refused with the modelled `InvalidInputException`
//! before any lookup, while a well-formed identifier this account holds nothing for is
//! answered from the store (an empty listing, or an entry in the not-found half of a
//! batch read).

use super::{
    is_arn, project_name_from_arn, project_name_from_resource_id, resource_from_arn,
    INVALID_BUILD_BATCH_ID_MESSAGE, INVALID_BUILD_ID_MESSAGE,
};

/// The characters a RESOURCE NAME of this service is written with, from the `@pattern`
/// the model puts on each of them — `FleetName`
/// (`^[A-Za-z0-9][A-Za-z0-9\-_]{1,127}$`) and `ProjectName`
/// (`^[A-Za-z0-9][A-Za-z0-9\-_]{1,149}$`) allow the same set and differ only in how long
/// a name may be: ASCII letters and digits, dash and underscore.
///
/// One predicate for both, so the set a refusal names ([`INVALID_FLEET_NAME_MESSAGE`],
/// [`INVALID_PROJECT_NAME_MESSAGE`]) and the set that is checked cannot drift apart.
pub fn is_supported_name_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '-' || character == '_'
}

/// What CodeBuild states as the reason a value handed to a fleet-addressing operation
/// cannot be a fleet name, carried by the modelled `InvalidInputException`.
///
/// Wholly fixed text — recorded behaviour, as the model states no message for the error:
/// the sentence names the character set that IS supported rather than quoting the
/// rejected value, so every malformed name is refused with the same words and a client
/// can key on them.
pub const INVALID_FLEET_NAME_MESSAGE: &str =
    "Invalid characters in fleet name. Only alphanumeric characters, dash, and underscore \
     are supported";

/// Why `identifier` cannot name a compute fleet, as the message the modelled
/// `InvalidInputException` carries — or `None` when it can.
///
/// `BatchGetFleetsInput$names` takes "the names or ARNs of the compute fleets", so an
/// identifier is one of two things: an ARN, whose own fields are checked by the resolver
/// that looks it up ([`super::ComAmazonawsCodebuildCodebuild20161006State::fleet_key`]),
/// or a fleet NAME, which has to be written with the characters a fleet name is written
/// with ([`is_supported_name_character`]). A name carrying anything else is no fleet name,
/// so there is nothing to look up and the request is refused rather than answered with
/// an empty result that would read as "this account holds no such fleet".
///
/// The CHARACTER SET is the whole of the rule stated here, because it is the whole of
/// what CodeBuild's recorded sentence for this refusal states
/// ([`INVALID_FLEET_NAME_MESSAGE`]). `FleetName`'s other two clauses — its 2..=128 length
/// and its leading character — are not refused here: a name that satisfies the character
/// set but not those simply names no fleet this account holds, which is the store's
/// answer, and nothing records CodeBuild stating this sentence for them.
pub fn fleet_identifier_violation(identifier: &str) -> Option<&'static str> {
    if is_arn(identifier) {
        return None;
    }
    (!identifier.chars().all(is_supported_name_character)).then_some(INVALID_FLEET_NAME_MESSAGE)
}

/// What CodeBuild states as the reason a value cannot be a build project name, carried by
/// the modelled `InvalidInputException`.
///
/// Wholly fixed text, under [`INVALID_FLEET_NAME_MESSAGE`]'s rule and the sibling of it
/// for the other resource this service addresses by name: the sentence names the
/// character set that IS supported, so it quotes neither the rejected value, the member
/// it came in on nor the model's pattern, and every malformed name is refused with the
/// same words.
pub const INVALID_PROJECT_NAME_MESSAGE: &str =
    "Invalid characters in project name. Only alphanumeric characters, dash, and \
     underscore are supported";

/// What CodeBuild states as the reason a value handed to a sandbox-addressing operation
/// cannot be a sandbox id, carried by the modelled `InvalidInputException`.
///
/// Fixed text, under [`INVALID_FLEET_NAME_MESSAGE`]'s rule: the sentence names the
/// member at fault and never quotes the value the request sent.
pub const INVALID_SANDBOX_ID_MESSAGE: &str = "Invalid sandbox ID provided";

/// Why `identifier` cannot name a sandbox, as the message the modelled
/// `InvalidInputException` carries — or `None` when it can.
///
/// Every sandbox-addressing member takes "a sandboxId or sandboxArn", and a sandbox id
/// is STRUCTURED: it is the `<projectName>:<id>` pair [`super::sandbox_uuid`] mints,
/// which is what lets an id name the project the sandbox belongs to as well as the
/// sandbox itself. So an identifier is either a sandbox ARN, whose resource segment
/// carries that pair, or the pair itself; a bare, unstructured value is neither, and
/// carries no sandbox to look up.
///
/// The SHAPE question only — whether the value is a sandbox id at all — so a well-formed
/// id this account holds no sandbox for stays the store's answer rather than this
/// refusal.
pub fn sandbox_identifier_violation(identifier: &str) -> Option<&'static str> {
    let id = if identifier.starts_with("arn:") {
        // An ARN names a sandbox only through this service's `sandbox/` resource
        // segment; any other ARN carries no sandbox id at all.
        match resource_from_arn(identifier, "sandbox/") {
            Some(resource) => resource,
            None => return Some(INVALID_SANDBOX_ID_MESSAGE),
        }
    } else {
        identifier
    };
    let structured = id
        .split_once(':')
        .is_some_and(|(project, rest)| !project.is_empty() && !rest.is_empty());
    (!structured).then_some(INVALID_SANDBOX_ID_MESSAGE)
}

/// Why `identifier` cannot name a build of the Region the request was signed for, as the
/// message the modelled `InvalidInputException` carries — or `None` when it can.
///
/// Every build-addressing member takes a build ID or the build's ARN, so an identifier is
/// one of two things: the `<projectName>:<uuid>` id every build of this service is keyed
/// by, or the ARN whose resource segment is such an id
/// ([`super::addresses_a_build`] is the one reading of both). A value of neither form
/// addresses no build that could ever exist, so there is nothing to look up.
///
/// An ARN names a build of ONE Region, so the fields of an ARN are read in the order this
/// crate reads them for every operation addressed by one ([`super::arn_region_violation`]):
/// a region field that is no Region at all is refused with that sentence, then a Region other
/// than the one this call was signed for — which addresses no build this call could reach —
/// with [`BUILD_ARN_REGION_MISMATCH_MESSAGE`], and only then is the resource segment behind
/// the region judged.
///
/// The SHAPE question only, under [`sandbox_identifier_violation`]'s rule: a well-formed id
/// this account holds no build for stays the store's answer — the modelled
/// `ResourceNotFoundException` on the operations that act on one build, an entry in the
/// not-found half of a batch read — while a value that is no build id at all is refused
/// before any lookup. The ACCOUNT field is the same: an ARN of another account names a build
/// this account does not hold, which is the store's answer and not a malformed value.
pub fn build_identifier_violation(identifier: &str, caller_region: &str) -> Option<String> {
    if let Some(stated) = super::arn_region_violation(identifier) {
        return Some(stated);
    }
    if names_another_region(identifier, caller_region) {
        return Some(BUILD_ARN_REGION_MISMATCH_MESSAGE.to_string());
    }
    (!super::addresses_a_build(identifier)).then(|| INVALID_BUILD_ID_MESSAGE.to_string())
}

/// Whether `identifier` is an ARN of THIS service whose region field is not the Region the
/// request was signed for.
///
/// A value that is not an ARN of this service names no Region at all, so it never mismatches:
/// another service's ARN is the NAME it is, and is judged by the form rules above. The region
/// field is read by the one reader of an ARN's fields ([`super::arn_region`]), and the service
/// field is the third of the six.
fn names_another_region(identifier: &str, caller_region: &str) -> bool {
    let Some(region) = super::arn_region(identifier) else {
        return false;
    };
    identifier.split(':').nth(2) == Some(super::ARN_NAMESPACE) && region != caller_region
}

/// What CodeBuild states as the reason a build ARN names another Region than the caller's,
/// carried by the modelled `InvalidInputException`.
///
/// Fixed text whose two halves are the RESOURCE KIND the ARN was handed in place of — spelled
/// the way [`INVALID_BUILD_ID_MESSAGE`] spells it — and the field at fault. Recorded
/// behaviour; neither the ARN nor either Region is quoted back, so the sentence is the same
/// for every such ARN.
pub const BUILD_ARN_REGION_MISMATCH_MESSAGE: &str =
    "Invalid build ARN: ARN region does not match caller's region";

/// The batch build id an `arn:<partition>:codebuild:<region>:<account>:build-batch/<id>`
/// ARN of this service names, or `None` when the value is not one.
///
/// The sibling of [`super::build_id_from_arn`] for the other kind of work a project runs:
/// the batch registry is keyed by id, while a batch build is NAMED by its ARN wherever this
/// service reports one (`BuildBatch$arn`, and the `buildBatchArn` a build of the batch
/// carries), so the ARN of a batch build names the same record its id does. It answers the
/// SYNTAX question only; whether this account holds that batch build is a lookup in the
/// store.
pub fn build_batch_id_from_arn(arn: &str) -> Option<&str> {
    resource_from_arn(arn, "build-batch/")
}

/// Whether `value` ADDRESSES a batch build at all: it has the `<projectName>:<uuid>` shape
/// every batch build this service mints is keyed by
/// ([`super::project_name_from_resource_id`]), or it is a batch build ARN of this service,
/// whose resource segment is such an id ([`build_batch_id_from_arn`]).
///
/// [`super::addresses_a_build`]'s rule for the other kind of work a project runs: an ARN of
/// another resource kind — a build's, a project's — carries no batch build id, so it
/// addresses no batch build either.
pub fn addresses_a_build_batch(value: &str) -> bool {
    project_name_from_resource_id(value).is_some() || build_batch_id_from_arn(value).is_some()
}

/// Why `identifier` cannot name a batch build of the Region the request was signed for, as
/// the message the modelled `InvalidInputException` carries — or `None` when it can.
///
/// [`build_identifier_violation`]'s rule for the batch build, in the same order: an ARN whose
/// region field is no Region at all is refused with this crate's one sentence for that field
/// ([`super::arn_region_violation`]), then an ARN of this service naming another Region with
/// [`BUILD_BATCH_ARN_REGION_MISMATCH_MESSAGE`], and only then is the form judged — before any
/// lookup, so a well-formed id this account holds no batch build under stays the store's
/// answer.
pub fn build_batch_identifier_violation(
    identifier: &str,
    caller_region: &str,
) -> Option<String> {
    if let Some(stated) = super::arn_region_violation(identifier) {
        return Some(stated);
    }
    if names_another_region(identifier, caller_region) {
        return Some(BUILD_BATCH_ARN_REGION_MISMATCH_MESSAGE.to_string());
    }
    (!addresses_a_build_batch(identifier)).then(|| INVALID_BUILD_BATCH_ID_MESSAGE.to_string())
}

/// What CodeBuild states as the reason a batch build ARN names another Region than the
/// caller's, carried by the modelled `InvalidInputException`.
///
/// [`BUILD_ARN_REGION_MISMATCH_MESSAGE`]'s rule for the other kind of work a project runs,
/// with the resource kind spelled the way [`INVALID_BUILD_BATCH_ID_MESSAGE`] spells it.
pub const BUILD_BATCH_ARN_REGION_MISMATCH_MESSAGE: &str =
    "Invalid BuildBatch ARN: ARN region does not match caller's region";

/// The store key for one batch build a request names.
///
/// [`super::build_store_id`]'s rule for the batch registry: a value given in ARN form is
/// rewritten to the id that ARN carries ([`build_batch_id_from_arn`]), and every other value
/// is looked up as it stands.
pub fn build_batch_store_id(entry: &str) -> &str {
    build_batch_id_from_arn(entry).unwrap_or(entry)
}

/// What CodeBuild states as the reason a request that addresses ONE build carries no build
/// identifier at all, carried by the modelled `InvalidInputException`.
///
/// Fixed text, and it names the two FORMS the member takes rather than the member itself —
/// the sibling of the sentence this service states for a request that addresses one PROJECT
/// and names none (`crate::service`'s refusal wording): the member is typed as a plain
/// string precisely because either a build's id or its ARN is a legal value there. Recorded
/// behaviour — the model marks the member neither `@required` nor with a message, so a
/// request that omits it is refused at the SERVICE level rather than by the structural
/// required-member check.
pub const BUILD_IDENTIFIER_REQUIRED_MESSAGE: &str = "Build ID or ARN is required";

/// What CodeBuild states as the reason a request that addresses ONE batch build carries no
/// identifier at all, carried by the modelled `InvalidInputException`.
///
/// [`BUILD_IDENTIFIER_REQUIRED_MESSAGE`]'s rule for the other kind of work a project runs,
/// with the resource named the way every other sentence of this service names it —
/// `BuildBatch`, the shape's own name, which is how [`INVALID_BUILD_BATCH_ID_MESSAGE`] and
/// the absent-batch sentences name it.
pub const BUILD_BATCH_IDENTIFIER_REQUIRED_MESSAGE: &str = "BuildBatch ID or ARN is required";

/// What CodeBuild states as the reason a BATCH READ of batch builds names nothing to report
/// on, carried by the modelled `InvalidInputException`.
///
/// Fixed text naming the KIND of list the request left empty rather than the member it
/// arrived on, the sibling of the sentences this service states for the other batch reads
/// whose list is empty (`crate::service` words those, for the lists the MODEL bounds below
/// at one). This one is the service's because the model does NOT bound it: `BuildBatchIds` is
/// `@length(min: 0, max: 100)`, so a request carrying `[]` passes the constraint walk and
/// reaches the handler — where it is refused rather than answered with an empty result a
/// caller would have to interpret. Recorded behaviour — the model states no message for the
/// error.
pub const EMPTY_BUILD_BATCH_ID_LIST_MESSAGE: &str =
    "The input build batch ID list cannot be empty.";

/// What CodeBuild states as the reason a value handed to it where a BATCH BUILD's id belongs
/// is empty, carried by the modelled `InvalidInputException`.
///
/// Fixed text that names the KIND of value that was empty rather than the member path or the
/// bound it broke, the sibling of [`EMPTY_PROJECT_NAME_MESSAGE`] for the other resource this
/// service addresses by a plain-string id — and it names the resource the way every other
/// sentence of this service names it (`BuildBatch`, the shape's own name, as
/// [`INVALID_BUILD_BATCH_ID_MESSAGE`] and [`BUILD_BATCH_IDENTIFIER_REQUIRED_MESSAGE`] do).
/// Recorded behaviour — the model states no message for the error.
pub const EMPTY_BUILD_BATCH_ID_MESSAGE: &str = "BuildBatch ID cannot be empty";

/// Why `id` cannot be a batch build's identifier, as the message the modelled
/// `InvalidInputException` carries — or `None` when it can.
///
/// The EMPTY value is the whole of the rule stated here, because a batch build is addressed
/// by its id OR its ARN and whether a non-empty value is one is a question each operation
/// answers for itself: the operations that act on ONE batch build hold it to the form
/// ([`build_batch_identifier_violation`]), while the batch READ of batch builds reports an id
/// it cannot resolve in its not-found half, which is what a caller diffing what it asked for
/// against what came back reads. An empty value is neither: it addresses no batch build in
/// any form, so it is refused wherever a request carries one.
pub fn build_batch_id_violation(id: &str) -> Option<String> {
    id.is_empty()
        .then(|| EMPTY_BUILD_BATCH_ID_MESSAGE.to_string())
}

/// What CodeBuild states as the reason a value handed to it where a project NAME belongs is
/// empty, carried by the modelled `InvalidInputException`.
///
/// Fixed text that names the KIND of value that was empty rather than the member path or the
/// bound it broke, so the sentence is the same wherever a request carries an empty project
/// name. Recorded behaviour — the model states no message for the error.
pub const EMPTY_PROJECT_NAME_MESSAGE: &str = "Project name cannot be empty";

/// The shortest a project NAME may be, from the MODEL's own `@length` on the member that
/// carries one where the model constrains it: `CreateProjectInput$name` targets
/// `ProjectName`, `@length(min: 2, max: 150)`
/// (`smithy_query(query="shape",shape="ProjectName")`).
///
/// Read from the schema rather than written here, so the floor this service holds every
/// project name to is the one the model states for the name a project is CREATED under — a
/// name shorter than it is a name no project of this account could ever have been created
/// with. A model that stated no minimum would leave the floor at zero, refusing nothing.
fn project_name_min_length() -> usize {
    static MIN: ::std::sync::LazyLock<usize> = ::std::sync::LazyLock::new(|| {
        crate::ops::types::CREATE_PROJECT_INPUT_SCHEMA
            .members()
            .iter()
            .find(|member| member.member_name() == Some("name"))
            .and_then(|member| member.traits())
            .and_then(|traits| {
                traits.get(&::aws_smithy_schema_server::constraints::LengthTrait::TRAIT_ID)
            })
            .and_then(|carried| {
                carried
                    .as_any()
                    .downcast_ref::<::aws_smithy_schema_server::constraints::LengthTrait>()
                    .copied()
            })
            .and_then(|length| length.min)
            .and_then(|min| usize::try_from(min).ok())
            .unwrap_or(0)
    });
    *MIN
}

/// What CodeBuild states as the reason a value is too short to be a project name, carried by
/// the modelled `InvalidInputException`.
///
/// The sentence states the FLOOR and nothing of the request — neither the rejected value nor
/// the member it arrived on — so every too-short name is refused with the same words; the
/// number in it is the model's own ([`project_name_min_length`]) rather than a figure written
/// into the text. Recorded behaviour — the model states no message for the error.
pub fn project_name_too_short_message() -> String {
    format!(
        "Project name length cannot be less than {} characters",
        project_name_min_length()
    )
}

/// Why the project NAME `identifier` carries cannot be one, as the message the modelled
/// `InvalidInputException` carries — or `None` when it can.
///
/// The ONE project-name rule of this service, applied wherever a request names a project
/// through a member the model types as a plain string, and applied BEFORE any lookup: a value
/// that cannot be a project name names no project this account could hold, so the request is
/// bad input rather than a project that merely is not there — which is what tells a client to
/// repair the value instead of creating the resource. Its clauses are asked in the order a
/// name is read, each with the sentence CodeBuild states for it:
///
/// 1. an EMPTY value is no name at all ([`EMPTY_PROJECT_NAME_MESSAGE`]);
/// 2. a name the model's `@pattern` for a project name says is written with characters a
///    project name is not — a character outside the set it allows
///    ([`is_supported_name_character`]), or a leading character outside the narrower set it
///    allows FIRST (`^[A-Za-z0-9]`, alphanumerics only: a name may carry a dash or an
///    underscore but may not begin with one) — is no project name
///    ([`INVALID_PROJECT_NAME_MESSAGE`]), the clause CodeBuild words by naming the
///    characters that are supported;
/// 3. a name shorter than the floor the model gives `ProjectName` ([`project_name_min_length`])
///    is a name no project could have been created under
///    ([`project_name_too_short_message`]).
///
/// The name is the one the identifier CARRIES: a project ARN of this service names its
/// project through the ARN's resource name ([`project_name_from_arn`]), the reading
/// [`super::ProjectReference`] takes of such a value, so one name is judged alike in either
/// form. A value that is an ARN of something ELSE — another service, another resource kind of
/// this one, a project ARN carrying no resource name — names a project through no ARN, so it
/// is the NAME it is, punctuation and all, and an ARN's separators are not characters a
/// project name is written with.
///
/// `ProjectName`'s remaining clause — its maximum length — is not refused here: a name that
/// satisfies the three clauses above but is longer than that maximum simply names no project
/// this account holds, which is the store's answer, and nothing records CodeBuild stating a
/// sentence of its own for it. Where the MODEL constrains the member itself
/// (`CreateProjectInput$name` and the webhook operations' `projectName` target `ProjectName`,
/// which carries the `@pattern` and the `@length`) the constraint walk refuses the name before
/// any handler runs and `crate::service` words that refusal — with
/// [`INVALID_PROJECT_NAME_MESSAGE`] for the character clause, so one unwritable name is
/// refused with one sentence either way.
pub fn project_name_violation(identifier: &str) -> Option<String> {
    let name = project_name_from_arn(identifier).unwrap_or(identifier);
    if name.is_empty() {
        return Some(EMPTY_PROJECT_NAME_MESSAGE.to_string());
    }
    let written_as_a_name = name.chars().all(is_supported_name_character)
        && name
            .chars()
            .next()
            .is_some_and(|leading| leading.is_ascii_alphanumeric());
    if !written_as_a_name {
        return Some(INVALID_PROJECT_NAME_MESSAGE.to_string());
    }
    (name.chars().count() < project_name_min_length()).then(project_name_too_short_message)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the floor a project name is held to is the MODEL's own minimum for the name a
    /// project is created under, and the sentence states that number.
    #[test]
    fn the_project_name_floor_is_the_models_own_minimum() {
        assert_eq!(
            project_name_min_length(),
            2,
            "expected the @length(min: 2) the model puts on ProjectName, got {}",
            project_name_min_length()
        );
        assert_eq!(
            project_name_too_short_message(),
            "Project name length cannot be less than 2 characters",
            "expected CodeBuild's too-short sentence, got {:?}",
            project_name_too_short_message()
        );
    }

    /// RULE: a value naming a project is judged by the one project-name rule, clause by
    /// clause: the empty value, then the characters a name is written with, then the floor the
    /// model gives the name — and a name that satisfies all three is a name a project could
    /// hold, whatever else the store says about it.
    ///
    /// The rows span the class: both ends of the floor, each in bare-name and in ARN form, the
    /// empty value and every way a name can carry a character a project name may not, and
    /// names far longer than a project name may be (another clause's question, not this
    /// rule's).
    #[test]
    fn a_project_name_is_judged_clause_by_clause() {
        let region = "us-west-2";
        let too_short = [
            ("one character", "a".to_string()),
            ("one digit", "9".to_string()),
            (
                "one character in ARN form",
                crate::state::project_arn(region, "a"),
            ),
        ];
        for (case, identifier) in too_short {
            assert_eq!(
                project_name_violation(&identifier).as_deref(),
                Some(project_name_too_short_message().as_str()),
                "case {case:?}: expected the too-short sentence, got {:?}",
                project_name_violation(&identifier)
            );
        }

        assert_eq!(
            project_name_violation("").as_deref(),
            Some(EMPTY_PROJECT_NAME_MESSAGE),
            "case \"the empty value\": expected the empty-name sentence, got {:?}",
            project_name_violation("")
        );

        // A value carrying a character a project name may not: a dot, a separator, a space,
        // an ARN whose resource name is empty — which is no project ARN at all, so the value
        // is the name it is, ARN separators and all — and a name BEGINNING with a character
        // that may only follow one (the pattern's leading clause).
        let unwritable = [
            ("a dot", "a.b".to_string()),
            ("a one-character name with a dot", "a.".to_string()),
            ("a slash", "a/b".to_string()),
            ("a space", "not a name".to_string()),
            ("a tab alone", "\t".to_string()),
            ("a leading dash", "-z".to_string()),
            ("a leading underscore", "_leading".to_string()),
            ("a dash alone", "-".to_string()),
            (
                "a leading dash in ARN form",
                crate::state::project_arn(region, "-z"),
            ),
            (
                "an ARN carrying no resource name",
                crate::state::project_arn(region, ""),
            ),
        ];
        for (case, identifier) in unwritable {
            assert_eq!(
                project_name_violation(&identifier).as_deref(),
                Some(INVALID_PROJECT_NAME_MESSAGE),
                "case {case:?}: expected the character sentence, got {:?}",
                project_name_violation(&identifier)
            );
        }

        let names = [
            ("at the floor", "ab".to_string()),
            (
                "at the floor in ARN form",
                crate::state::project_arn(region, "ab"),
            ),
            ("a usual name", "held-project".to_string()),
            ("dashes and underscores", "a-_0".to_string()),
            ("a leading digit", "9z".to_string()),
            ("a trailing dash", "a-".to_string()),
            ("longer than a project name may be", "p".repeat(300)),
        ];
        for (case, identifier) in names {
            assert_eq!(
                project_name_violation(&identifier),
                None,
                "case {case:?}: the rule must pass this value, got {:?}",
                project_name_violation(&identifier)
            );
        }
    }
}
