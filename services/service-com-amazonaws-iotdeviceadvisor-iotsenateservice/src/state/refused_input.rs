// SPDX-License-Identifier: CC0-1.0

//! The WORDS this service refuses a VALUE with, where the words are its own rather than the
//! shared constraint validator's report.
//!
//! The framework's constraint walk describes what a value failed structurally and leaves the
//! wording to the service (`vendor/smithy-server-runtime/src/pre_dispatch.rs`). For most of
//! this service's members the framework's own report is what Device Advisor answers — the
//! `N validation error(s) detected: Value '<value>' at '<member>' failed to satisfy
//! constraint: <requirement>` envelope — but two classes of value it does not judge that way
//! at all, and the sentence each earns lives here:
//!
//! * a value outside an ENUMERATED type's set is a value the service could not CONVERT to
//!   that type, which it says in one fixed sentence naming the type and nothing of the
//!   request ([`enum_conversion_message`]);
//! * the member carrying the IAM role a device under test is reached under is judged by
//!   RESOLVING that role rather than by the length its shape publishes, so a value outside
//!   that length earns the one role refusal ([`super::unassumable_role_message`]) exactly as a
//!   role that does not resolve does — the refusal does not depend on WHICH way the ARN is
//!   unusable.
//!
//! WHICH refusal earns which sentence, and the error type it travels under, is the request
//! boundary's question and is answered at the seam that owns it
//! (`crate::service::validation_error_type`); what is here is the sentences themselves and the
//! model facts they are built from, beside every other refusal text of this crate.

/// Every enumerated type a REQUEST of this service carries a value of, each beside the value
/// set its shape publishes.
///
/// The sets are the generated ones (`crate::ops::types`), read off the model rather than
/// written out here, so an enumerated type that gains a value cannot leave this table
/// naming a set the wire no longer has. A type is identified by its SET because that is all
/// a constraint violation carries about it — the walk reports the permitted values, not the
/// shape — and the set is compared without regard to order, which is not a property of the
/// type either.
const ENUMERATED_REQUEST_TYPES: &[(&str, &[&str])] = &[
    (
        "AuthenticationMethod",
        crate::ops::types::AUTHENTICATION_METHOD_VALUES,
    ),
    ("Protocol", crate::ops::types::PROTOCOL_VALUES),
];

/// The member that carries the IAM role a device under test is reached under, as a violation
/// path's LAST segment spells it.
///
/// A device travels at several positions — a suite definition's device list, a suite run's
/// primary device, and a `GetEndpoint` request's own members — so the member is recognised by
/// its name at the end of the path rather than by any one position it is sent at.
pub const DEVICE_ROLE_MEMBER: &str = "deviceRoleArn";

/// The sentence Device Advisor refuses a value outside an enumerated type's set with.
///
/// Entirely FIXED text naming the TYPE the value could not be converted to, twice: what the
/// service could not do with the value, and what the caller has to send instead. Nothing of
/// the request reaches it — neither the offending value, nor the member path that carried it,
/// nor the set of values the type admits — so every bad value of one type earns one sentence.
#[must_use]
pub fn enum_conversion_message(enumerated_type: &str) -> String {
    super::bounded_message(format!(
        "Invalid request: Cannot convert String to {enumerated_type}, please provide a valid \
         {enumerated_type}"
    ))
}

/// The enumerated type whose published set is `permitted`, or `None` when no single type of
/// [`ENUMERATED_REQUEST_TYPES`] publishes exactly that set.
///
/// Compared as SETS: the walk states the permitted values in its own order, which belongs to
/// the report rather than to the type. `None` leaves the refusal with the framework's
/// report, which is the honest answer for a value set this service cannot attribute to one
/// type.
#[must_use]
pub fn enumerated_type_of(permitted: &[String]) -> Option<&'static str> {
    let named: Vec<&str> = {
        let mut named: Vec<&str> = permitted.iter().map(String::as_str).collect();
        named.sort_unstable();
        named
    };
    let mut matched = ENUMERATED_REQUEST_TYPES.iter().filter(|(_, declared)| {
        let mut declared: Vec<&str> = declared.to_vec();
        declared.sort_unstable();
        declared == named
    });
    let found = matched.next()?;
    matched.next().is_none().then_some(found.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The permitted set a walk reports, in an order that is not the model's.
    fn permitted(values: &[&str]) -> Vec<String> {
        values
            .iter()
            .rev()
            .map(|value| (*value).to_string())
            .collect()
    }

    /// RULE: a value set is attributed to the enumerated type that publishes exactly it,
    /// whatever order the walk states the set in, and to no type otherwise.
    ///
    /// The rows span the enumerated types a request of this service carries a value of and a
    /// set no type of it publishes.
    #[test]
    fn a_value_set_names_the_type_that_publishes_it() {
        for (case, set, expected) in [
            (
                "the authentication method's set",
                permitted(crate::ops::types::AUTHENTICATION_METHOD_VALUES),
                Some("AuthenticationMethod"),
            ),
            (
                "the protocol's set",
                permitted(crate::ops::types::PROTOCOL_VALUES),
                Some("Protocol"),
            ),
            (
                "a set this service publishes for no type",
                vec!["Yes".to_string(), "No".to_string()],
                None,
            ),
        ] {
            assert_eq!(
                enumerated_type_of(&set),
                expected,
                "case {case:?}: unexpected enumerated type"
            );
        }
    }

    /// RULE: the conversion sentence is fixed but for the type it names, and states nothing of
    /// the request.
    #[test]
    fn the_conversion_sentence_names_the_type_and_nothing_else() {
        for enumerated_type in ["AuthenticationMethod", "Protocol"] {
            let message = enum_conversion_message(enumerated_type);
            assert_eq!(
                message,
                format!(
                    "Invalid request: Cannot convert String to {enumerated_type}, please \
                     provide a valid {enumerated_type}"
                ),
                "case {enumerated_type:?}: the sentence must be the service's own"
            );
            assert!(
                message.chars().count() <= super::super::MAX_MESSAGE_LENGTH,
                "case {enumerated_type:?}: a refusal must fit the member it travels in, got {} \
                 characters",
                message.chars().count()
            );
        }
    }
}
