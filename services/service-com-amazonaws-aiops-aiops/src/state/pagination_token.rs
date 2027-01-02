// SPDX-License-Identifier: CC0-1.0

//! How a paginated read of this service words its refusal of a `nextToken` it cannot
//! resume from.
//!
//! An opaque pagination token is not judged as a value of its input member: the member's
//! own constraints (for `nextToken` the modelled `SensitiveStringWithLengthLimits`, a
//! length bound and nothing else —
//! `smithy_query(query="shape",shape="SensitiveStringWithLengthLimits")`) are checked by
//! the boundary walk, and a token that satisfies them still reaches the PAGINATION layer,
//! whose job is to read a resume position out of it. A token that layer cannot read is a
//! token-decoding failure, reported in the pagination layer's own words
//! ([`pagination_token_message`]) rather than as a member-constraint violation: the caller
//! did not send a value outside a published class, it sent a token that no longer, or
//! never, named a place in the listing.
//!
//! The sentence names the operation the token was presented to and then the DEFECT the
//! layer found in the token's own payload: a payload it could read a wrapping schema out of
//! states that schema's number, and one it could read no wrapping at all out of reports the
//! field that leaves missing. Both are read off the refused call — the operation from the
//! request being served, the defect from the token it carried — so the sentence is a
//! function of that call and of nothing else, and no part of it comes from service state.
//! Nothing of the token's own text travels in it, which matters here because `nextToken` is
//! `@sensitive`.
//!
//! The WORDING itself, and the reading of the payload behind it, live in the workspace's
//! shared home for them ([`service_common::pagination_token_refusal`]); this module is where
//! this service reaches it.

/// The message a paginated read refuses a `token` it cannot resume from with.
///
/// Fixed text around two variable parts: `operation`, the operation the refused call was
/// made against (as the model names it, which is each operation's own
/// `smithy_server_runtime::Operation::NAME`), and the defect found in the token — the
/// wrapping schema its payload states, or, where that payload carries no wrapping at all,
/// the field that leaves missing.
///
/// The SENTENCE, and the reading of the payload behind it, belong to the shared
/// pagination-refusal wording ([`service_common::pagination_token_refusal`]), so this service
/// cannot word the fault differently from the other paginated reads that take it from there.
pub fn pagination_token_message(operation: &str, token: &str) -> String {
    ::service_common::pagination_token_refusal::pagination_token_message(operation, token)
}

#[cfg(test)]
mod tests {
    //! The reading of a presented token's payload, over the FORMS such a token takes. Which
    //! refusal each form becomes, end to end, is pinned by this crate's
    //! `tests/all/page_token_refusal_is_modelled.rs` and
    //! `tests/all/pagination_token_refusal_wording.rs`.

    use super::pagination_token_message;
    use ::service_common::pagination_token_refusal::payload_wrapping_schema;

    /// Rows: `(case, the token presented, the wrapping schema its payload states)`. Each
    /// expected schema is the first two octets the token's leading base64 group spells,
    /// worked out independently of the code under test and written here as a literal;
    /// `None` is a payload carrying no wrapping at all. The rows differ along the FORM of
    /// the token — all-zero sextets, printable ASCII payloads, a payload whose leading bit
    /// is set (the negative half of the 16-bit range), a group of the other base64
    /// alphabet, a token shorter than one group, a group spelling a single octet, and text
    /// that is not base64 at all.
    fn rows() -> Vec<(&'static str, String, Option<i16>)> {
        vec![
            // "AAAA" spells three zero octets.
            ("a group of zero sextets", "AAAA".to_string(), Some(0)),
            (
                "a token of zero sextets at the member's length maximum",
                "A".repeat(2048),
                Some(0),
            ),
            // "c2lt" spells 0x73 0x69 0x6D.
            (
                "a payload of printable ASCII",
                "c2ltMnJlYWwtbmV2ZXItaXNzdWVk".to_string(),
                Some(0x7369),
            ),
            // "zzzz" spells 0xCF 0x3C 0xF3; 0xCF3C read signed is -12484.
            (
                "a payload whose leading bit is set",
                "zzzz".to_string(),
                Some(-12484),
            ),
            // "not-" is §5's alphabet ('-' is 62) and spells 0x9E 0x8B 0x7E.
            (
                "a group of the URL-safe alphabet",
                "not-a-token".to_string(),
                Some(-24949),
            ),
            // Hex, the form this service's own tokens take: "6162" spells 0xEB 0x5E 0xB6.
            (
                "a hex-encoded value, the form a minted token takes",
                ::hex::encode("ab"),
                Some(-5282),
            ),
            ("the empty token", String::new(), None),
            ("a token shorter than one group", "abc".to_string(), None),
            // "AA==" spells one octet, fewer than a wrapping schema occupies.
            ("a group spelling a single octet", "AA==".to_string(), None),
            (
                "text whose leading characters are not base64",
                "!!!!-not-a-token".to_string(),
                None,
            ),
        ]
    }

    #[test]
    fn the_schema_is_read_out_of_the_presented_token() {
        for (case, token, expected) in rows() {
            let actual = payload_wrapping_schema(&token);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn the_message_names_the_operation_and_the_defect_and_never_the_token() {
        for (case, token, expected) in rows() {
            let reason = expected.map_or_else(
                || "invalid payload (no encryption schema version)".to_string(),
                |schema| format!("invalid payload wrapping schema {schema}"),
            );
            let message = pagination_token_message("ListInvestigationGroups", &token);
            assert_eq!(
                message,
                format!(
                    "Pagination token exception in operation 'ListInvestigationGroups': {reason}"
                ),
                "case {case:?}: the message must name the operation and {reason:?}"
            );
            assert!(
                token.is_empty() || !message.contains(&token),
                "case {case:?}: the message must not echo the token, got {message:?}"
            );
        }
    }
}
