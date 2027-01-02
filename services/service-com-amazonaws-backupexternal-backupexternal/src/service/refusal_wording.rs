// SPDX-License-Identifier: CC0-1.0

//! The two things this service decides about the BODY of a constraint-violation refusal
//! beyond the clause each violation states: the order the clauses run in, and the order an
//! enumerated type's admissible values are listed in inside one.
//!
//! Both are ORDERS only. Every clause, its member path, its requirement sentence and the
//! envelope around them stay with the framework and with
//! [`service_common::validation_message`], so nothing a refusal of this service SAYS can
//! drift from what another service answering the same wording says; what moves here is the
//! sequence the already-written clauses, and the already-written values, are stated in.

use smithy_server_runtime::{Refusal, Violation};

/// `refusal` with its clauses in the order this service states them.
///
/// Two orders, applied to the violations as they arrive rather than per operation, so each
/// answers for every member of every operation that breaks the constraint class it is about:
///
/// * an enumerated type's value set is listed in the order the front door's own table over
///   those values is walked ([`service_common::validation_message::in_hashed_enum_order`],
///   which derives it from the values themselves), rather than in the order the generated
///   schema presents them in;
/// * a member whose value broke BOTH a length CEILING and the expression it had to match is
///   stated with the ceiling first, and a member whose value broke its length FLOOR and that
///   expression is stated with the expression first
///   ([`service_common::validation_message::in_length_ceiling_first_order`]): a value past its
///   ceiling is reported as too long before it is read against the expression, while a value
///   under its floor carries too little for the expression to be a measure of, so the
///   expression is stated ahead of the floor. The MEMBERS keep the order the validating walk
///   reached them in.
pub(super) fn as_this_service_states(refusal: &Refusal) -> Refusal {
    let Refusal::Invalid(violations) = refusal else {
        return refusal.clone();
    };
    let listed: Vec<Violation> = violations
        .iter()
        .map(service_common::validation_message::in_hashed_enum_order)
        .collect();
    Refusal::Invalid(
        service_common::validation_message::in_length_ceiling_first_order(&listed)
            .into_iter()
            .cloned()
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_schema_server::constraints::ViolationKind;

    /// A violation of `kind` at `path`, carrying the value a request sent.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("sent".to_string()),
            sensitive: false,
        }
    }

    /// Anything that is not a constraint refusal travels unchanged, so nothing but a
    /// violation list is re-ordered here.
    #[test]
    fn a_refusal_carrying_no_violation_is_unchanged() {
        let refusal = Refusal::Invalid(Vec::new());
        assert!(
            matches!(as_this_service_states(&refusal), Refusal::Invalid(violations) if violations.is_empty()),
            "an empty violation list must stay empty"
        );
    }

    /// An enumerated type's admissible values are listed in the order this service states
    /// them, whichever order they reached the clause in — the listing belongs to the TYPE,
    /// not to the order a model revision or the generated schema happens to carry.
    #[test]
    fn an_enum_value_set_is_listed_in_the_order_this_service_states_it() {
        // Each row is one enumerated type, the order its values reached the clause in, and
        // the listing this service states them with. The rows differ along how many values
        // the type declares (two and five), whether two of them share a bucket of the table
        // the front door holds the set in (`AgentPlatform`'s `LINUX_DEB` and `LINUX_SCRIPT`
        // do, and the shared bucket is read from the value pushed onto it last, so
        // `LINUX_SCRIPT` is stated first), and whether the values arrive in the order the
        // model declares them or in the ascending order the generated schema carries.
        // SOURCE for the declared values:
        // `smithy_query(query="shape",shape="AgentPlatform,DiskType,ResourceTargetType")`.
        let rows: Vec<(&str, Vec<&str>, Vec<&str>)> = vec![
            (
                "AgentPlatform in the order the model declares it",
                vec![
                    "WINDOWS",
                    "LINUX_RPM",
                    "LINUX_SUSE_RPM",
                    "LINUX_DEB",
                    "LINUX_SCRIPT",
                ],
                vec![
                    "WINDOWS",
                    "LINUX_RPM",
                    "LINUX_SUSE_RPM",
                    "LINUX_SCRIPT",
                    "LINUX_DEB",
                ],
            ),
            (
                "AgentPlatform ascending, as the generated schema carries it",
                crate::ops::types::AGENT_PLATFORM_VALUES.to_vec(),
                vec![
                    "WINDOWS",
                    "LINUX_RPM",
                    "LINUX_SUSE_RPM",
                    "LINUX_SCRIPT",
                    "LINUX_DEB",
                ],
            ),
            (
                "DiskType, a two-value type",
                crate::ops::types::DISK_TYPE_VALUES.to_vec(),
                vec!["DATA", "METADATA"],
            ),
            (
                "ResourceTargetType, a five-value type with no shared bucket",
                crate::ops::types::RESOURCE_TARGET_TYPE_VALUES.to_vec(),
                vec![
                    "VMWARE_VM",
                    "SERVER_FILESYSTEM",
                    "NAS_FILESYSTEM",
                    "MSSQL_DATABASE",
                    "ORACLEDB_DATABASE",
                ],
            ),
        ];

        for (case, declared, published) in rows {
            let refusal = Refusal::Invalid(vec![violation(
                "platform",
                ViolationKind::EnumValue(declared.iter().map(|value| (*value).to_string()).collect()),
            )]);
            let Refusal::Invalid(stated) = as_this_service_states(&refusal) else {
                panic!("case {case:?}: a constraint refusal stays a constraint refusal");
            };
            let [only] = stated.as_slice() else {
                panic!("case {case:?}: one violation in, one violation out, got {stated:?}");
            };
            let ViolationKind::EnumValue(listed) = &only.kind else {
                panic!("case {case:?}: a value-set violation stays one, got {only:?}");
            };
            let listed: Vec<&str> = listed.iter().map(String::as_str).collect();
            assert_eq!(
                listed, published,
                "case {case:?}: expected {published:?}, got {listed:?}"
            );
        }
    }

    /// A length CEILING is stated before the expression the same value broke; the length FLOOR
    /// and every other requirement stay behind it; and the members keep the order the walk
    /// reached them.
    #[test]
    fn one_member_states_its_length_ceiling_before_its_expression() {
        let refusal = Refusal::Invalid(vec![
            violation("nextToken", ViolationKind::MinLength(1)),
            violation("nextToken", ViolationKind::Pattern("[!-~]+".to_string())),
            violation("maxResults", ViolationKind::MaxValue("100".to_string())),
            violation(
                "resourceProviderArn",
                ViolationKind::Pattern("arn:aws:backup-external".to_string()),
            ),
            violation("resourceProviderArn", ViolationKind::MaxLength(256)),
        ]);
        let Refusal::Invalid(stated) = as_this_service_states(&refusal) else {
            panic!("a constraint refusal stays a constraint refusal");
        };
        let stated: Vec<(&str, &ViolationKind)> = stated
            .iter()
            .map(|violation| (violation.path.as_str(), &violation.kind))
            .collect();
        assert_eq!(
            stated,
            vec![
                (
                    "nextToken",
                    &ViolationKind::Pattern("[!-~]+".to_string())
                ),
                ("nextToken", &ViolationKind::MinLength(1)),
                ("maxResults", &ViolationKind::MaxValue("100".to_string())),
                ("resourceProviderArn", &ViolationKind::MaxLength(256)),
                (
                    "resourceProviderArn",
                    &ViolationKind::Pattern("arn:aws:backup-external".to_string())
                ),
            ],
            "expected the ceiling ahead of the expression, the floor behind it and the members \
             left where the walk found them, got {stated:?}"
        );
    }
}
