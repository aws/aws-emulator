// SPDX-License-Identifier: CC0-1.0

//! The two INSTANCE-TYPE LISTS a set of `InstanceRequirements` carries, and how EC2 refuses an
//! entry of one that is longer than the member admits.
//!
//! "The instance types to apply your specified attributes against" and "the instance types to
//! exclude" (`InstanceRequirementsRequest$AllowedInstanceTypes`, `$ExcludedInstanceTypes`) are
//! two lists of the same kind of value, and each publishes the same rule for one entry: a
//! `@length` of 1..30 on the member the list holds
//! (`smithy_query(query="shape",shape="AllowedInstanceTypeSet")` and
//! `…="ExcludedInstanceTypeSet"`). An entry past that maximum is refused by the dispatch
//! boundary's constraint walk before any handler runs, and EC2 answers it with the code its
//! clients branch on for a parameter whose value it cannot use, over the sentence it words for
//! THAT RULE ([`instance_requirements_type_entry_length_message`]) — naming the list a caller
//! has to fix and the maximum an entry may carry, and echoing no part of the entry.
//!
//! The rule is a fact of the MEMBER and not of the operation carrying it: the same specification
//! is carried by the instance-type preview, by a fleet's launch template overrides and by a
//! launch template's own data, so the refusal is keyed on the member the walk reports
//! ([`instance_requirements_type_list_member`]) and every operation that takes a requirement set
//! answers one code and one wording for an over-long entry.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

/// The member the list of instance types a requirement set applies its attributes AGAINST is
/// named by, as the API spells it (`InstanceRequirementsRequest$AllowedInstanceTypes`).
pub const ALLOWED_INSTANCE_TYPES_MEMBER: &str = "AllowedInstanceTypes";

/// The member the list of instance types a requirement set EXCLUDES is named by
/// (`InstanceRequirementsRequest$ExcludedInstanceTypes`).
pub const EXCLUDED_INSTANCE_TYPES_MEMBER: &str = "ExcludedInstanceTypes";

/// The segment the constraint walk paths a LIST ELEMENT by, after the element's 1-based
/// position (`aws_smithy_schema_server::constraints::path` spells an element
/// `<list>.<position>.member`).
const WALKED_LIST_ELEMENT_SUFFIX: &str = ".member";

/// Which of the two instance-type lists of a requirement set the member the constraint walk
/// reports at `path` belongs to, as the API spells that list — or `None` when `path` names
/// neither.
///
/// Read off the path the way every other catalog- and bound-keyed refusal of this crate reads
/// one ([`super::catalog_member_name`], which drops an element's position and the fixed element
/// segment), so the list is named whichever operation carried the specification and however
/// deep in the input it sat.
pub fn instance_requirements_type_list_member(path: &str) -> Option<&'static str> {
    let named = super::catalog_member_name(path);
    [
        ALLOWED_INSTANCE_TYPES_MEMBER,
        EXCLUDED_INSTANCE_TYPES_MEMBER,
    ]
    .into_iter()
    .find(|member| *member == named)
}

/// Whether `path` names ONE ENTRY of such a list rather than the list itself: the walk paths an
/// element through its position and a fixed element segment, and only an entry carries the
/// per-entry `@length` this module words the refusal of.
///
/// The LIST's own count bound is a different rule about a different thing — how many entries
/// were sent rather than how long one of them is — so it is not answered here.
pub fn names_one_instance_requirements_type_entry(path: &str) -> bool {
    path.ends_with(WALKED_LIST_ELEMENT_SUFFIX)
}

/// How EC2 states an entry of one of those lists that carries more characters than the member
/// admits: `<Member> contains an instance type that has more than the maximum allowed number of
/// characters (<maximum>).`
///
/// RECORDED. Everything but the list and the maximum is fixed text: `member` is the list as the
/// API spells it ([`instance_requirements_type_list_member`]) and `maximum` is the bound the
/// member's own `@length` publishes, read off the violation the walk reports rather than written
/// here — so a member declared with another bound states its own. The entry itself is NOT echoed:
/// the sentence states the rule and the list it was broken in.
pub fn instance_requirements_type_entry_length_message(member: &str, maximum: usize) -> String {
    format!(
        "{member} contains an instance type that has more than the maximum allowed number of \
         characters ({maximum})."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Either list is named from an entry's path and from the list's own, however deep in the
    /// input the specification sits; another member is named by neither.
    #[test]
    fn the_two_instance_type_lists_are_named_off_the_walked_path() {
        // (case, the path the walk reports, the member it belongs to, whether it is an entry)
        let cases: [(&str, &str, Option<&str>, bool); 6] = [
            (
                "an entry of the allowed list on the preview's own request",
                "instanceRequirements.allowedInstanceTypes.1.member",
                Some(ALLOWED_INSTANCE_TYPES_MEMBER),
                true,
            ),
            (
                "an entry of the excluded list, deeper in the input",
                "launchTemplateConfigs.1.overrides.2.instanceRequirements.\
                 excludedInstanceTypes.3.member",
                Some(EXCLUDED_INSTANCE_TYPES_MEMBER),
                true,
            ),
            (
                "the allowed list itself",
                "instanceRequirements.allowedInstanceTypes",
                Some(ALLOWED_INSTANCE_TYPES_MEMBER),
                false,
            ),
            (
                "the excluded list itself",
                "instanceRequirements.excludedInstanceTypes",
                Some(EXCLUDED_INSTANCE_TYPES_MEMBER),
                false,
            ),
            (
                "another list of the same specification",
                "instanceRequirements.cpuManufacturers.1.member",
                None,
                true,
            ),
            (
                "another list of instance types altogether",
                "instanceTypeSpecification.supportedInstanceTypes.1.member",
                None,
                true,
            ),
        ];
        for (case, path, expected, entry) in cases {
            let named = instance_requirements_type_list_member(path);
            assert_eq!(
                named, expected,
                "case {case:?}: expected the member {expected:?}, got {named:?}"
            );
            let is_entry = names_one_instance_requirements_type_entry(path);
            assert_eq!(
                is_entry, entry,
                "case {case:?}: expected an entry of a list: {entry}, got {is_entry}"
            );
        }
    }

    /// The sentence names the list and the maximum the violation reported, and nothing else.
    #[test]
    fn the_entry_length_sentence_states_the_list_and_the_maximum() {
        // (the member, the maximum the walk reported, the sentence)
        let cases: [(&str, usize, &str); 2] = [
            (
                ALLOWED_INSTANCE_TYPES_MEMBER,
                30,
                "AllowedInstanceTypes contains an instance type that has more than the maximum \
                 allowed number of characters (30).",
            ),
            (
                EXCLUDED_INSTANCE_TYPES_MEMBER,
                30,
                "ExcludedInstanceTypes contains an instance type that has more than the maximum \
                 allowed number of characters (30).",
            ),
        ];
        for (member, maximum, expected) in cases {
            let worded = instance_requirements_type_entry_length_message(member, maximum);
            assert_eq!(
                worded, expected,
                "case {member:?}: expected {expected:?}, got {worded:?}"
            );
        }
    }
}
