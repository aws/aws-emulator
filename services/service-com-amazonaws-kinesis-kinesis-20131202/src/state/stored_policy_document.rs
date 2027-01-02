// SPDX-License-Identifier: CC0-1.0

//! The form a resource-based policy of this service is STORED and reported in.
//!
//! A resource policy "is formatted as a JSON string" (`PutResourcePolicyInput$Policy`) whose
//! statements name the identity of the principal and the actions allowed on the resource: the
//! policy language types each of those elements as "String or Array of strings", so a list
//! holding exactly one string and that bare string say the very same thing. This service keeps
//! ONE of those two forms — the string — so the document a read reports names a lone principal,
//! a lone action and a lone resource as a string whichever of the two the attach submitted, and
//! a read of what was just attached no longer differs from it for a client that compares the
//! two.
//!
//! The elements that holds for are the ones the language gives that type
//! ([`::service_common::iam_policy_rendering::STRING_OR_ARRAY_ELEMENTS`]): a statement's
//! `Action`/`NotAction` and `Resource`/`NotResource`, and the principal lists inside
//! `Principal`/`NotPrincipal` (`AWS`, `Service`, `Federated`, `CanonicalUser`). `Statement`
//! itself is not one of them, so a one-statement policy keeps its one-element array, and a list
//! of SEVERAL strings says what no bare string can and keeps its list form.
//!
//! The statement's EFFECT is kept in one form the same way: the language defines two effects
//! ("the `Effect` element is required and specifies whether the statement results in an allow or
//! an explicit deny") and this service reads the name of an effect without regard to case
//! ([`super::resource_policy_refusal`] accepts either spelling), so a read reports the effect the
//! document named in the spelling the language defines it under, whichever case the attach
//! submitted.
//!
//! Everything else is the caller's own text and survives byte for byte: the whitespace between
//! the document's tokens, the member order, the statement count, a list of several values or of
//! none, and the list form of every element the language does not type that way (a `Condition`
//! key's values included). The walk is the ONE rendering of a policy document this tree holds
//! ([`::service_common::iam_policy_rendering`]), applied to the elements this service keeps in a
//! form of its own, so no second reading of the policy language lives here.

/// The statement element whose value is kept in the spelling the policy language defines it
/// under, as the language spells the element's own name.
const EFFECT_ELEMENT: &str = "Effect";

/// The document this service stores for the `Policy` an attach carried: `policy` with each
/// one-element list of a string-or-array element written as the string it holds, each statement's
/// effect written in the spelling the policy language defines, and every other byte as it
/// arrived.
///
/// A FIXED POINT — storing what was read back changes nothing — so a caller that puts back the
/// document it read sees the same bytes again.
pub fn stored_resource_policy(policy: &str) -> String {
    let collapsed = ::service_common::iam_policy_rendering::collapsed_elements(
        policy,
        &::service_common::iam_policy_rendering::STRING_OR_ARRAY_ELEMENTS,
    );
    ::service_common::iam_policy_rendering::rewritten_values(
        &collapsed,
        &::service_common::iam_policy_rendering::ElementValues {
            element: EFFECT_ELEMENT,
            written_as: &defined_effect,
        },
    )
}

/// The spelling the policy language defines the effect `value` under, and `None` for a value that
/// is already written in it — and for one that names no effect at all, which no attach stores
/// ([`super::resource_policy_refusal`] refuses it).
fn defined_effect(value: &str) -> Option<String> {
    ::service_common::iam_policy::POLICY_EFFECTS
        .iter()
        .find(|defined| defined.eq_ignore_ascii_case(value))
        .filter(|defined| **defined != value)
        .map(|defined| (*defined).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A statement's effect is stored in the spelling the language defines it under, whichever
    /// case the attach submitted, and storing what was stored changes nothing.
    #[test]
    fn an_effect_is_stored_in_the_spelling_the_language_defines() {
        // (case, the effect as submitted, the effect as stored)
        let rows: [(&str, &str, &str); 6] = [
            ("the spelling the language defines", "Allow", "Allow"),
            ("the same effect in lower case", "allow", "Allow"),
            ("the same effect in upper case", "ALLOW", "Allow"),
            ("the other effect, defined", "Deny", "Deny"),
            ("the other effect in lower case", "deny", "Deny"),
            ("the other effect in mixed case", "dEnY", "Deny"),
        ];
        for (case, submitted, stored) in rows {
            let document = format!(
                r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{submitted}","Principal":{{"AWS":["111122223333"]}},"Action":"kinesis:GetRecords","Resource":"arn"}}]}}"#
            );
            let expected = format!(
                r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{stored}","Principal":{{"AWS":"111122223333"}},"Action":"kinesis:GetRecords","Resource":"arn"}}]}}"#
            );
            let written = stored_resource_policy(&document);
            assert_eq!(
                written, expected,
                "case {case:?}: expected {expected:?}, got {written:?}"
            );
            let again = stored_resource_policy(&written);
            assert_eq!(
                again, written,
                "case {case:?}: expected the stored form to be a fixed point, got {again:?}"
            );
        }
    }

    /// A statement element the policy language types as "String or Array of strings" is stored as
    /// the string its one-element list holds, wherever that element carries one — and a list that
    /// says something no bare string can keeps its list form.
    #[test]
    fn a_one_element_list_is_stored_as_the_string_it_holds() {
        // (case, the element as submitted, the element as stored). The element names are the ones
        // the policy language gives that type
        // (`service_common::iam_policy_rendering::STRING_OR_ARRAY_ELEMENTS`).
        let rows: [(&str, &str, &str); 12] = [
            (
                "a one-element Action list",
                r#""Action":["kinesis:DescribeStreamSummary"]"#,
                r#""Action":"kinesis:DescribeStreamSummary""#,
            ),
            (
                "an Action already written as the string",
                r#""Action":"kinesis:DescribeStreamSummary""#,
                r#""Action":"kinesis:DescribeStreamSummary""#,
            ),
            (
                "an Action list of two",
                r#""Action":["kinesis:GetRecords","kinesis:ListShards"]"#,
                r#""Action":["kinesis:GetRecords","kinesis:ListShards"]"#,
            ),
            (
                "an empty Action list",
                r#""Action":[]"#,
                r#""Action":[]"#,
            ),
            (
                "a one-element NotAction list",
                r#""Action":"*","NotAction":["kinesis:DeleteStream"]"#,
                r#""Action":"*","NotAction":"kinesis:DeleteStream""#,
            ),
            (
                "a one-element Resource list",
                r#""Action":"kinesis:GetRecords","Resource":["arn:aws:kinesis:us-east-1:111122223333:stream/one"]"#,
                r#""Action":"kinesis:GetRecords","Resource":"arn:aws:kinesis:us-east-1:111122223333:stream/one""#,
            ),
            (
                "a Resource list of two",
                r#""Action":"kinesis:GetRecords","Resource":["arn:aws:kinesis:us-east-1:111122223333:stream/one","arn:aws:kinesis:us-east-1:111122223333:stream/two"]"#,
                r#""Action":"kinesis:GetRecords","Resource":["arn:aws:kinesis:us-east-1:111122223333:stream/one","arn:aws:kinesis:us-east-1:111122223333:stream/two"]"#,
            ),
            (
                "a one-element NotResource list",
                r#""Action":"kinesis:GetRecords","NotResource":["arn:aws:kinesis:us-east-1:111122223333:stream/other"]"#,
                r#""Action":"kinesis:GetRecords","NotResource":"arn:aws:kinesis:us-east-1:111122223333:stream/other""#,
            ),
            (
                "a one-element Service principal list",
                r#""Action":"kinesis:PutRecord","Principal":{"Service":["firehose.amazonaws.com"]}"#,
                r#""Action":"kinesis:PutRecord","Principal":{"Service":"firehose.amazonaws.com"}"#,
            ),
            (
                "a one-element Federated principal list",
                r#""Action":"kinesis:PutRecord","Principal":{"Federated":["accounts.google.com"]}"#,
                r#""Action":"kinesis:PutRecord","Principal":{"Federated":"accounts.google.com"}"#,
            ),
            (
                "a one-element CanonicalUser principal list",
                r#""Action":"kinesis:PutRecord","Principal":{"CanonicalUser":["79a59df900b949e55d96a1e698fbacedfd6e09d98eacf8f8d5218e7cd47ef2be"]}"#,
                r#""Action":"kinesis:PutRecord","Principal":{"CanonicalUser":"79a59df900b949e55d96a1e698fbacedfd6e09d98eacf8f8d5218e7cd47ef2be"}"#,
            ),
            (
                "a one-element list under a Condition key, which the language does not type that way",
                r#""Action":"kinesis:GetRecords","Condition":{"StringEquals":{"aws:SourceVpce":["vpce-0a1b2c3d"]}}"#,
                r#""Action":"kinesis:GetRecords","Condition":{"StringEquals":{"aws:SourceVpce":["vpce-0a1b2c3d"]}}"#,
            ),
        ];
        for (case, submitted, stored) in rows {
            let document = format!(
                r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"111122223333"}},{submitted}}}]}}"#
            );
            let expected = format!(
                r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"111122223333"}},{stored}}}]}}"#
            );
            let written = stored_resource_policy(&document);
            assert_eq!(
                written, expected,
                "case {case:?}: expected {expected:?}, got {written:?}"
            );
            let again = stored_resource_policy(&written);
            assert_eq!(
                again, written,
                "case {case:?}: expected the stored form to be a fixed point, got {again:?}"
            );
        }
    }

    /// A one-statement policy keeps its one-element `Statement` array: `Statement` is not an
    /// element the policy language types as "String or Array of strings".
    #[test]
    fn a_lone_statement_keeps_its_array() {
        let document = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"*","Action":"kinesis:GetRecords"}]}"#;
        let written = stored_resource_policy(document);
        assert_eq!(
            written, document,
            "expected the one-statement array to survive, got {written:?}"
        );
    }

    /// Every other byte of the document survives the rewrite: the whitespace a caller indented
    /// with, the member order, and a value that merely READS like an effect.
    #[test]
    fn every_other_byte_of_the_document_survives() {
        let indented = "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\n      \
                        \"Effect\": \"deny\",\n      \"Sid\": \"allow\",\n      \"Principal\": \
                        \"*\",\n      \"Action\": \"kinesis:GetRecords\"\n    }\n  ]\n}\n";
        let written = stored_resource_policy(indented);
        assert_eq!(
            written,
            indented.replace("\"Effect\": \"deny\"", "\"Effect\": \"Deny\""),
            "expected only the effect rewritten, got {written:?}"
        );
    }
}
