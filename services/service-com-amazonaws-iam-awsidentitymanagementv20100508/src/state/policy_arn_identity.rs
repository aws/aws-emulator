// SPDX-License-Identifier: CC0-1.0

//! WHICH managed policy an ARN names, and when it names none because IAM's ARN parser
//! cannot read the identifier it carries.
//!
//! Every operation addressed by a `PolicyArn` has to decide whether two spellings of an ARN
//! are one policy: the store resolving the record, the catalog resolving a published entry,
//! the counts a reader derives, and the attachment sets an identity carries. The decision is
//! stated once here, so no two of them can read one ARN differently. The reading that comes
//! FIRST is stated here too ([`unreadable_policy_arn`]): a value whose identifier is outside
//! the length IAM publishes for a policy's path and friendly name is one that parser refuses,
//! so no operation carries it into a lookup.

#[allow(unused_imports)]
use super::*;

/// Whether `left` and `right` name the SAME managed policy.
///
/// IAM entity names "are not distinguished by case" ([`name_key`]), and a managed policy's
/// name is the LAST segment of its ARN, so an ARN spelling a policy's name in another case
/// names that policy — the name the account enforces uniqueness on is the name every reader
/// resolves by. Every other part of the ARN is compared as written: the partition, the
/// account that owns the policy, the resource type and the PATH it is filed under are part
/// of WHICH policy is named rather than of how it is spelled, which is why only the segment
/// after the last `/` is folded.
///
/// A value that is not a managed-policy ARN is not this question's business, so two such
/// values are compared literally: an operation taking a `PolicyArn` refuses a value it
/// cannot read as one before it asks.
pub fn same_policy_arn(left: &str, right: &str) -> bool {
    if parse_policy_arn(left).is_none() || parse_policy_arn(right).is_none() {
        return left == right;
    }
    match (left.rfind('/'), right.rfind('/')) {
        (Some(left_slash), Some(right_slash)) => {
            left[..=left_slash] == right[..=right_slash]
                && name_key(&left[left_slash + 1..]) == name_key(&right[right_slash + 1..])
        }
        _ => left == right,
    }
}

/// The ARN the attachment set `attached` holds for the policy `arn` names — the spelling the
/// attach that wrote it carried — or `None` when the set carries no attachment of it.
///
/// An attachment is held under the ARN the attach named, and `ListAttachedUserPolicies` and
/// its peers report it back as it was written; which POLICY it is, though, is
/// [`same_policy_arn`]'s question, so one policy can never be attached twice under two
/// spellings of its ARN.
pub fn attached_policy_arn<'a>(
    attached: &'a AttachedPolicyArns,
    arn: &str,
) -> Option<&'a String> {
    attached.iter().find(|held| same_policy_arn(held, arn))
}

/// Whether the attachment set `attached` carries the policy `arn` names, however the ARN it
/// was attached under is spelled ([`attached_policy_arn`]).
pub fn holds_policy_arn(attached: &AttachedPolicyArns, arn: &str) -> bool {
    attached_policy_arn(attached, arn).is_some()
}

/// The longest friendly NAME a managed policy's ARN can carry: "`PolicyName`
/// (policyNameType, len 1..128)" (`smithy_query(query="shape", shape="policyNameType")`),
/// which is the name the last segment of the ARN's resource states
/// ([`parse_policy_arn`]).
const MAX_POLICY_NAME_CHARACTERS: usize = 128;

/// The longest PATH a managed policy's ARN can carry, counted with the `/` that opens and
/// closes it: "`policyPathType`, len 1..512" (`smithy_query(query="shape",
/// shape="policyPathType")`), the form `/` by itself satisfies at its minimum.
const MAX_POLICY_PATH_CHARACTERS: usize = 512;

/// Whether `value` carries an IAM managed-policy ARN whose identifier is outside the length
/// IAM publishes for one — a friendly name past [`MAX_POLICY_NAME_CHARACTERS`] or a path past
/// [`MAX_POLICY_PATH_CHARACTERS`].
///
/// The whole value stays inside `arnType`'s own 20..2048 bound, which is why the model-level
/// walk admits it: that bound is about the ARN as a STRING, while this is about the resource
/// the ARN addresses. A policy is identified by its path and its friendly name, each with a
/// published length of its own, and an ARN stating an identifier longer than those lengths
/// names no policy that could ever exist — so it is not a policy that happens to be missing.
///
/// A value that is not a managed-policy ARN at all answers `false`: whether such a value is
/// an ARN, and whether the resource it names is one the member can address, are the readings
/// the operations do next, each with its own refusal.
pub fn policy_arn_identifier_past_published_length(value: &str) -> bool {
    parse_policy_arn(value).is_some_and(|parsed| {
        parsed.policy_name.chars().count() > MAX_POLICY_NAME_CHARACTERS
            || parsed.path.chars().count() > MAX_POLICY_PATH_CHARACTERS
    })
}

/// How an operation addressed by a `PolicyArn` refuses a value whose identifier IAM's ARN
/// parser cannot read ([`policy_arn_identifier_past_published_length`]), or `None` when the
/// value is one it can.
///
/// The parser's own statement: the sentence states the ARN it managed to read between two
/// fixed halves, and there is no reading, so the slot renders empty ([`ARN_UNPARSEABLE`]).
/// It carries the code IAM answers a value whose form is wrong for the member it was supplied
/// for with, which is not the modelled "invalid … value … supplied for an input parameter" —
/// that one is the refusal of an ARN that READS, and names another service or resource type.
///
/// ONE statement for the whole family, reached by every operation that resolves a
/// `PolicyArn`, so the parsing step cannot word its refusal one way for an attach and another
/// way for a read, and none of them can leave it out.
pub fn unreadable_policy_arn<E>(value: &str) -> Option<crate::scaffolded::Scaffolded<E>> {
    policy_arn_identifier_past_published_length(value)
        .then(|| crate::scaffolded::Scaffolded::validation_error(ARN_UNPARSEABLE))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a managed-policy ARN's identifier is its path and friendly name, each inside the
    /// length IAM publishes for one; a value past either published length is one the ARN
    /// parser cannot read, whatever else about the ARN is well formed.
    #[test]
    fn an_identifier_past_a_published_length_cannot_be_read() {
        let account = ::engine::emulator_account_id();
        // Rows: where the over-long part sits (the name, the name under a path, the path
        // itself), each against the longest value the published length admits.
        let name_of = |characters: usize| {
            format!("arn:aws:iam::{account}:policy/{}", "n".repeat(characters))
        };
        let under_a_path = |characters: usize| {
            format!("arn:aws:iam::{account}:policy/team/{}", "n".repeat(characters))
        };
        // A path of `characters` counted with its opening and closing `/`, under which the
        // name is the shortest the model admits.
        let path_of = |characters: usize| {
            format!(
                "arn:aws:iam::{account}:policy/{}/n",
                "p".repeat(characters - 2)
            )
        };
        let rows: Vec<(String, String, bool)> = vec![
            (
                "a name at the published maximum".to_string(),
                name_of(MAX_POLICY_NAME_CHARACTERS),
                false,
            ),
            (
                "a name one past the published maximum".to_string(),
                name_of(MAX_POLICY_NAME_CHARACTERS + 1),
                true,
            ),
            (
                "a name under a path, one past the published maximum".to_string(),
                under_a_path(MAX_POLICY_NAME_CHARACTERS + 1),
                true,
            ),
            (
                "a path at the published maximum".to_string(),
                path_of(MAX_POLICY_PATH_CHARACTERS),
                false,
            ),
            (
                "a path one past the published maximum".to_string(),
                path_of(MAX_POLICY_PATH_CHARACTERS + 1),
                true,
            ),
            (
                "a value that is no ARN at all".to_string(),
                "n".repeat(MAX_POLICY_NAME_CHARACTERS + 1),
                false,
            ),
            (
                "an ARN naming another resource type, past the policy name's length"
                    .to_string(),
                format!(
                    "arn:aws:iam::{account}:role/{}",
                    "n".repeat(MAX_POLICY_NAME_CHARACTERS + 1)
                ),
                false,
            ),
        ];
        for (case, value, unreadable) in rows {
            assert_eq!(
                policy_arn_identifier_past_published_length(&value),
                unreadable,
                "case {case:?}: expected unreadable: {unreadable}, got the opposite for a value \
                 of {} characters",
                value.chars().count()
            );
            let refusal: Option<crate::scaffolded::Scaffolded<()>> =
                unreadable_policy_arn(&value);
            assert_eq!(
                refusal.is_some(),
                unreadable,
                "case {case:?}: the refusal must follow the reading"
            );
        }
    }
}
