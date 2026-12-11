// SPDX-License-Identifier: CC0-1.0

//! The ORDER a constraint refusal of this service states its clauses in.
//!
//! # The rule
//!
//! A request breaking the constraints of more than one member is refused with ONE message
//! counting every clause it states (`N validation errors detected: <clause>; <clause>`), and
//! the order those clauses are stated in is not the order the request was read: this front
//! door collects what it found per MEMBER in a hash table keyed on the member path, and
//! states the table as it walks it — ascending bucket of the path's own string hash
//! ([`::service_common::validation_message::in_hashed_member_path_order`], the tree's one
//! derivation of that order and of the table's width).
//!
//! The framework's own walk reports violations in the order it REACHED them, which is the
//! input shape's member order — a fact about the model rather than about the request — so a
//! refusal naming two members reads in a different order there. The bucket is computed from
//! the member path alone, so the order belongs to the PATHS a refusal names: it needs no row
//! per operation, and a member the model gains needs nothing added here.
//!
//! Within ONE member the clauses run the other way round from the walk: the requirement
//! about the SHAPE of the value — the expression it must match — is stated before every
//! bound on it ([`::service_common::validation_message::in_pattern_first_order`]), where the
//! walk reports the bound it checked first. A value outside both is one refusal of two
//! clauses either way; only their order moves.
//!
//! The order is STABLE, so two clauses neither key separates keep the order the framework's
//! walk collected them in. Nothing else moves either: each clause, its member path, its
//! echoed value and its requirement all keep coming from the one place that writes them, so
//! a service that takes this cannot word a constraint differently from one that does not.
//!
//! # Evidence
//!
//! The refusals of this service recorded naming more than one clause, in the
//! `simparity-wire-aws-v1` corpus: an import whose token is longer than its blob admits AND
//! whose expiration model is outside its value set states `expirationModel` first
//! (`kms-import-key-material-import-token-length-bound#task#4`), a custom-key-store update
//! whose new name is longer than the member admits AND whose connectivity is outside its
//! value set states `xksProxyConnectivity` first
//! (`kms-update-custom-key-store-name-length-bound#task#2`) — neither the model's member
//! order nor the paths sorted, and both the order this table is walked in — and an update
//! whose new name is EMPTY states that one member's expression clause before its minimum
//! length (`#task#3`).

use ::service_common::validation_message::{in_hashed_member_path_order, in_pattern_first_order};
use smithy_server_runtime::{Refusal, Violation};

/// `violations` in the order this service states their clauses (see the module docs): the
/// members as the table holding them is walked, and within one member its expression clause
/// before every bound on it.
pub(super) fn as_this_service_orders(violations: &[Violation]) -> Vec<Violation> {
    let by_member: Vec<Violation> = in_hashed_member_path_order(violations)
        .into_iter()
        .cloned()
        .collect();
    in_pattern_first_order(&by_member)
        .into_iter()
        .cloned()
        .collect()
}

/// `refusal` with its clauses in the order this service states them, and a refusal that
/// carries no violations — an authentication outcome — returned as it came.
pub(super) fn as_this_service_orders_refusal(refusal: &Refusal) -> Refusal {
    match refusal {
        Refusal::Invalid(violations) => Refusal::Invalid(as_this_service_orders(violations)),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// One violation of `member`, of the class `kind`.
    fn broke(member: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: member.to_string(),
            kind,
            value: Some("a submitted value".to_string()),
            sensitive: false,
        }
    }

    /// The member paths a refusal states its clauses at, in order.
    fn paths(violations: &[Violation]) -> Vec<&str> {
        violations
            .iter()
            .map(|violation| violation.path.as_str())
            .collect()
    }

    /// Both refusals of this service recorded naming two members state the member the
    /// table holds first, whichever order the walk reached the two in.
    #[test]
    fn two_members_are_stated_in_the_order_the_table_holds_them() {
        // (case, the paths as the walk reached them, the paths as the refusal states them)
        let cases: [(&str, [&str; 2], [&str; 2]); 2] = [
            (
                "an import's token length and expiration model",
                ["importToken", "expirationModel"],
                ["expirationModel", "importToken"],
            ),
            (
                "a key store update's new name and connectivity",
                ["newCustomKeyStoreName", "xksProxyConnectivity"],
                ["xksProxyConnectivity", "newCustomKeyStoreName"],
            ),
        ];

        for (case, reached, expected) in cases {
            for presented in [reached, [reached[1], reached[0]]] {
                let reported = [
                    broke(presented[0], ViolationKind::MaxLength(8)),
                    broke(
                        presented[1],
                        ViolationKind::EnumValue(vec!["A".to_string(), "B".to_string()]),
                    ),
                ];
                let stated = as_this_service_orders(&reported);
                assert_eq!(
                    paths(&stated),
                    expected.to_vec(),
                    "case {case:?}: presented as {presented:?}: expected {expected:?}, got \
                     {:?}",
                    paths(&stated)
                );
            }
        }
    }

    /// Two requirements of ONE member are stated with its expression clause first, where the
    /// walk reports the bound it checked first: only that pair moves, and the members stay
    /// where the table holds them.
    #[test]
    fn one_members_expression_clause_is_stated_before_its_bounds() {
        let reported = [
            broke("cloudHsmClusterId", ViolationKind::MinLength(19)),
            broke(
                "cloudHsmClusterId",
                ViolationKind::Pattern("cluster-[2-7a-zA-Z]{11,16}".to_string()),
            ),
        ];
        let stated = as_this_service_orders(&reported);
        assert_eq!(
            stated
                .iter()
                .map(|violation| violation.message())
                .collect::<Vec<String>>(),
            vec![reported[1].message(), reported[0].message()],
            "expected the expression clause first, got {stated:?}"
        );

        // Two bounds of one member, which no key separates, keep the order they were
        // collected in.
        let bounds = [
            broke("newCustomKeyStoreName", ViolationKind::MinLength(1)),
            broke("newCustomKeyStoreName", ViolationKind::MaxLength(256)),
        ];
        assert_eq!(
            as_this_service_orders(&bounds)
                .iter()
                .map(|violation| violation.message())
                .collect::<Vec<String>>(),
            bounds
                .iter()
                .map(|violation| violation.message())
                .collect::<Vec<String>>(),
            "two bounds of one member must keep the order the walk collected them in"
        );
    }

    /// A refusal with no violations at all is not a constraint refusal and is untouched.
    #[test]
    fn a_refusal_with_no_violations_is_untouched() {
        assert_eq!(
            as_this_service_orders_refusal(&Refusal::Unauthenticated),
            Refusal::Unauthenticated,
            "an authentication refusal must come back as it came"
        );
    }
}
