// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached by more than one operation: the modelled failures both
//! reads of the Extension's cache answer with, and the one wording each of them has.
//!
//! Each structure/union is declared exactly once across this service's `types/`
//! modules, and `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-appconfigcloudextension-appconfig.json");

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#ValidationException")]
#[derive(Debug, Clone, Default)]
pub struct ValidationException {
    pub message: String,
    pub reason: String,
    pub errors: Option<Vec<ValidationError>>,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.appconfigcloudextension#ValidationError")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum ValidationError {
    fieldConstraint(FieldConstraint),
    semanticError(SemanticError),
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#SemanticError")]
#[derive(Debug, Clone, Default)]
pub struct SemanticError {
    pub problem: String,
    pub item: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#FieldConstraint")]
#[derive(Debug, Clone)]
pub struct FieldConstraint {
    pub field: String,
    pub value: Option<String>,
    pub constraint: Constraint,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.appconfigcloudextension#Constraint")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum Constraint {
    Required(bool),
    Type(TypeConstraint),
    Length(LengthConstraint),
    Range(RangeConstraint),
    Pattern(PatternConstraint),
    Enum(EnumConstraint),
    Union(bool),
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#TypeConstraint")]
#[derive(Debug, Clone, Default)]
pub struct TypeConstraint {
    pub expected: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#LengthConstraint")]
#[derive(Debug, Clone, Default)]
pub struct LengthConstraint {
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub tested: i64,
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#RangeConstraint")]
#[derive(Debug, Clone, Default)]
pub struct RangeConstraint {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#PatternConstraint")]
#[derive(Debug, Clone, Default)]
pub struct PatternConstraint {
    pub pattern: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#EnumConstraint")]
#[derive(Debug, Clone, Default)]
pub struct EnumConstraint {
    pub allowed: Vec<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#InternalServerException")]
#[derive(Debug, Clone, Default)]
pub struct InternalServerException {
    pub message: String,
}

/// The values `ValidationExceptionReason` accepts on the wire.
pub const VALIDATION_EXCEPTION_REASON_VALUES: &[&str] =
    &["FIELD_VALIDATION_FAILED", "CANNOT_PARSE", "UNKNOWN_OPERATION"];

/// The reason a refusal of a request's own members carries: one or more members
/// failed validation, or the request was refused for a reason named in `errors`.
pub const REASON_FIELD_VALIDATION_FAILED: &str = VALIDATION_EXCEPTION_REASON_VALUES[0];

/// The `SemanticError::problem` of a request naming a configuration the Extension holds
/// nothing for, as `ValidationException` itself documents its `errors` member ("A
/// configuration or flag that doesn't exist is a semanticError with problem
/// RESOURCE_NOT_FOUND or FLAG_NOT_FOUND").
pub const PROBLEM_RESOURCE_NOT_FOUND: &str = "RESOURCE_NOT_FOUND";

/// The `SemanticError::problem` of a request naming a flag a FLAG configuration profile
/// does not configure — the flag key itself being absent from a profile flags can be read
/// from; see [`PROBLEM_RESOURCE_NOT_FOUND`].
pub const PROBLEM_FLAG_NOT_FOUND: &str = "FLAG_NOT_FOUND";

/// The `SemanticError::problem` of a flag read the cached configuration cannot be read as
/// flags AT ALL: the profile named is not a feature flag profile, so no flag key of it can
/// be resolved, which is a different failure from [`PROBLEM_FLAG_NOT_FOUND`] and asks the
/// caller for a different repair. `problem` is "An UPPER_SNAKE code for what was wrong"
/// (`smithy_query(query="shape",shape="SemanticError")`), an open code rather than an enum,
/// and this is the code the Extension answers that class with.
pub const PROBLEM_FLAG_UNREADABLE: &str = "FLAG_UNREADABLE";

/// The input member a flag refusal is about.
const FLAG_MEMBER: &str = "flag";

/// The modelled `ValidationException` (HTTP 400) for a triple the Extension's cache
/// holds no configuration for — the refusal BOTH reads answer, so neither can word it
/// differently from the other.
///
/// The Extension serves what its poll of AWS AppConfig put in its cache, so a read it
/// holds nothing for is refused with what that service answers the poll: `item` is the
/// RESOURCE AppConfig reports it does not hold — the level of the hierarchy, or the
/// deployment that would have put a configuration into the environment — and `message`
/// is that refusal's own wording. No `value`: what is missing is a resource AppConfig
/// does not hold rather than a member of the request, and `value` is "the value the
/// problem concerns".
pub fn unserved_configuration(resource: &str, message: &str) -> ValidationException {
    ValidationException {
        message: message.to_string(),
        reason: REASON_FIELD_VALIDATION_FAILED.to_string(),
        errors: Some(vec![ValidationError::semanticError(SemanticError {
            problem: PROBLEM_RESOURCE_NOT_FOUND.to_string(),
            item: Some(resource.to_string()),
            value: None,
        })]),
    }
}

/// The modelled `ValidationException` (HTTP 400) for a flag a FLAG configuration profile
/// does not configure: the profile is one flags can be read from
/// ([`crate::state::CachedConfiguration::holds_flags`]) and simply configures no flag under
/// the key asked for.
///
/// A SEMANTIC failure rather than one of the request's form: the key is a flag key the
/// model admits and the configuration simply configures no flag under it, so the message
/// states exactly that — fixed text naming the thing that was not found and the thing it
/// was looked for in, with the flag key and the configuration profile taken from the
/// request — and the failure travels in `errors` as the `semanticError` the shape
/// documents for it ("A configuration or flag that doesn't exist is a semanticError with
/// problem RESOURCE_NOT_FOUND or FLAG_NOT_FOUND").
///
/// A configuration that is not a flag profile at all is a DIFFERENT class and is refused as
/// [`flag_unreadable`].
pub fn no_such_flag(configuration: &str, flag: &str) -> ValidationException {
    ValidationException {
        message: format!("flag '{flag}' not found in configuration '{configuration}'"),
        reason: REASON_FIELD_VALIDATION_FAILED.to_string(),
        errors: Some(vec![ValidationError::semanticError(SemanticError {
            problem: PROBLEM_FLAG_NOT_FOUND.to_string(),
            item: Some(FLAG_MEMBER.to_string()),
            value: Some(flag.to_string()),
        })]),
    }
}

/// The modelled `ValidationException` (HTTP 400) for a flag read of a configuration that is
/// not a feature flag profile: such a configuration cannot be read as flags under ANY key
/// — "Returns one flag of a feature flag configuration profile"
/// (`smithy_query(query="doc",shape="GetFlag")`) — whatever its content happens to be, so
/// the refusal states that the flag could not be READ rather than that the profile does not
/// configure it, and names the repair: deploy the key to a profile type that supports flags.
///
/// The failure is a `semanticError` like the not-found one beside it, carrying
/// [`PROBLEM_FLAG_UNREADABLE`], the `flag` item it is about and the flag key the request
/// sent; `message` is fixed text whose two variable parts are the request's own `flag` and
/// `configuration` members.
pub fn flag_unreadable(configuration: &str, flag: &str) -> ValidationException {
    ValidationException {
        message: format!(
            "unable to read flag '{flag}' from configuration '{configuration}'; use a \
             configuration type that supports flags (e.g. {FLAG_PROFILE_TYPE})"
        ),
        reason: REASON_FIELD_VALIDATION_FAILED.to_string(),
        errors: Some(vec![ValidationError::semanticError(SemanticError {
            problem: PROBLEM_FLAG_UNREADABLE.to_string(),
            item: Some(FLAG_MEMBER.to_string()),
            value: Some(flag.to_string()),
        })]),
    }
}

/// The configuration profile TYPE the refusal above names as one that supports flags: the
/// `Type` AWS AppConfig's own `CreateConfigurationProfile` takes for a feature flag profile,
/// read from that service rather than spelled again here, so the two cannot drift apart.
pub const FLAG_PROFILE_TYPE: &str =
    ::service_com_amazonaws_appconfig_amazonappconfig::state::FEATURE_FLAGS_PROFILE_TYPE;

/// What the Extension says when its own cache cannot be reached at all: the modelled
/// `InternalServerException` (HTTP 500), whose shape documents it as "An unexpected
/// internal error occurred. Retry the request."
///
/// Fixed text that carries nothing from the request — the request is not what went
/// wrong. Reached only when this service's store is absent from the engine the
/// operation was constructed with, which no client can cause.
pub const CACHE_UNREACHABLE_MESSAGE: &str =
    "The Extension's configuration cache is unavailable. Retry the request.";

/// The modelled `InternalServerException` for a cache that cannot be read; see
/// [`CACHE_UNREACHABLE_MESSAGE`].
pub fn cache_unreachable() -> InternalServerException {
    InternalServerException {
        message: CACHE_UNREACHABLE_MESSAGE.to_string(),
    }
}
