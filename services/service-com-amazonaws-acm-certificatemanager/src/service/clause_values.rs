// SPDX-License-Identifier: CC0-1.0

//! What a constraint clause STATES in place of the value at the position it names.
//!
//! A constraint clause of this service names the input POSITION that failed and reports
//! NOTHING of the value the request carried there — `Value of the input at '<member
//! path>' failed to satisfy constraint: <requirement>`. Which member carries the value
//! decides nothing: an identifier, a token, a tag key, a tag value, a value outside an
//! enum's set — each is a position in the input, and a clause about any of them states
//! that position alone ([`super::SUBJECT`]), so no refusal of this service echoes a
//! caller's own text back to it.
//!
//! One property of the member's TYPE reads differently, and it is not about withholding
//! anything either:
//!
//! * a BLOB has no text rendering at all — the member declares itself one
//!   ([`names_a_blob`]), and the validating walk records its byte count in place of a
//!   value ([`::service_common::validation_message::blob_byte_count`]), which is the size
//!   of what arrived and no part of it — so its clause names the position with the bare
//!   `Value at` subject ([`super::VALUELESS_SUBJECT`]), which is also the form a
//!   `@sensitive` member's clause takes.
//!
//! A member the request never sent is neither: there is no position in the request to
//! report on, so its clause reads as absent ([`super::ABSENT_SUBJECT`]).
//!
//! The reading of the walk's blob rendering is the tree's shared one
//! ([`::service_common::validation_message::blob_byte_count`]), so what counts as the
//! walk's own rendering here is what counts as one everywhere.

/// What a clause states where the request DID carry a value at the position it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StatedValue {
    /// Nothing at all: the position, with no token standing in for the value
    /// ([`super::valueless_subject`]) — a blob member, which has no text rendering.
    Valueless,
    /// The position alone ([`super::withheld_subject`]) — every other position, whose
    /// submitted text this service does not state.
    PositionOnly,
}

/// What a clause about a position the request carried `stored` at states there — `stored`
/// being the text the validating walk recorded for that position.
pub(super) fn stated_value(path: &str, stored: &str) -> StatedValue {
    // A blob: it has no text rendering, so neither the walk's `<n> bytes` nor anything
    // else stands in for what arrived. The member's own declaration says so wherever it
    // can be resolved, and the walk's rendering says so for the rest.
    if names_a_blob(path)
        || ::service_common::validation_message::blob_byte_count(stored).is_some()
    {
        return StatedValue::Valueless;
    }
    StatedValue::PositionOnly
}

/// Whether the member at `path` targets a BLOB, read off the model-derived input schemas
/// codegen produced ([`super::input_schemas`]) — the same source the element constraint
/// set is read from, and the only runtime source for what a member declares.
///
/// Resolved by member NAME across every operation input, because `override_refusal` is
/// handed the violations and not the operation they came from: a violation carries the
/// member path and the constraint that was broken, not the shape that declared it. A name
/// one input declares as a blob and another as something else is declined, so no clause
/// reads a member of one type as one of another.
///
/// Only a TOP-LEVEL member resolves: a member schema carries its own traits and not the
/// members of the shape it targets, so a blob nested inside a structure is not reachable
/// here and is read off the walk's own rendering of it instead
/// ([`::service_common::validation_message::blob_byte_count`]).
fn names_a_blob(path: &str) -> bool {
    if path.contains('.') {
        return false;
    }
    let mut blob = false;
    for input in super::input_schemas() {
        for member in input.members() {
            if member
                .member_name()
                .is_some_and(|declared| super::lower_camel(declared) == path)
            {
                if matches!(member.shape_type(), ::aws_smithy_schema::ShapeType::Blob) {
                    blob = true;
                } else {
                    return false;
                }
            }
        }
    }
    blob
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a clause names the position that failed and states no value of the request's
    /// at it, whichever member that is and whatever the walk recorded there — except a
    /// blob, which has no text rendering at all and whose clause states nothing in place
    /// of the value.
    ///
    /// The rows span the member classes a caller's text arrives at (an ARN member, a
    /// token member, a tag key, a tag value inside a list element, a value outside an
    /// enum's set, a string under a union member, a number, the empty string), the walk's
    /// own renderings (a list, a map, a document, an elision) and the blob members this
    /// service declares (the `@sensitive` one and the two that are not), plus a blob
    /// reached through a structure, which only the walk's rendering names.
    #[test]
    fn a_clause_states_the_position_and_nothing_of_the_value() {
        let cases: Vec<(&str, &str, &str, StatedValue)> = vec![
            ("a top-level string member", "domainName", "nope_1", StatedValue::PositionOnly),
            (
                "a string under a union member",
                "prevalidationOptions.dnsPrevalidation.hostedZoneId",
                "",
                StatedValue::PositionOnly,
            ),
            ("a number", "maxItems", "0", StatedValue::PositionOnly),
            (
                "a string member of a list element",
                "domainValidationOptions.1.member.domainName",
                "nope_2",
                StatedValue::PositionOnly,
            ),
            ("a resource identifier", "resourceArn", "not-an-arn", StatedValue::PositionOnly),
            (
                "an identifier reached through a structure",
                "options.certificateAuthorityArn",
                "arn:aws:acm:x",
                StatedValue::PositionOnly,
            ),
            (
                "a request token member",
                "idempotencyToken",
                "has-dashes",
                StatedValue::PositionOnly,
            ),
            ("a tag key", "tags.1.member.key", "{nope}", StatedValue::PositionOnly),
            ("a tag value", "tags.1.member.value", "x", StatedValue::PositionOnly),
            (
                "a value outside an enum's set",
                "certificateType",
                "NOT_A_TYPE",
                StatedValue::PositionOnly,
            ),
            // The three blob members this service declares, by name: the two that are not
            // `@sensitive` read exactly like the one that is.
            ("a non-sensitive blob member", "certificateChain", "2097153 bytes", StatedValue::Valueless),
            ("the other non-sensitive blob member", "certificate", "32769 bytes", StatedValue::Valueless),
            ("the @sensitive blob member", "privateKey", "8193 bytes", StatedValue::Valueless),
            // An EMPTY blob, whose rendering states a count no longer than itself: the
            // member's own declaration is what says it is a blob.
            ("an empty blob member", "certificate", "0 bytes", StatedValue::Valueless),
            // A blob this service does not declare at a resolvable position, read off the
            // walk's rendering alone.
            (
                "a blob reached through a structure",
                "material.body",
                "4096 bytes",
                StatedValue::Valueless,
            ),
            ("a list, rendered as its element count", "tagKeys", "51 items", StatedValue::PositionOnly),
            (
                "a map, rendered as its entry count",
                "expiryEvents",
                "7 entries",
                StatedValue::PositionOnly,
            ),
            ("a document, rendered as a word", "policy", "<document>", StatedValue::PositionOnly),
            (
                "a value past the walk's echo ceiling",
                "domainName",
                "aaaa... [1012 bytes]",
                StatedValue::PositionOnly,
            ),
        ];

        for (what, path, stored, expected) in cases {
            let actual = stated_value(path, stored);
            assert_eq!(
                actual, expected,
                "case {what:?} ({path} = {stored:?}): expected stated_value == {expected:?}, \
                 got {actual:?}"
            );
        }
    }
}
