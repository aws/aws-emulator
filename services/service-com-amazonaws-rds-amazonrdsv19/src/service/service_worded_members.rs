// SPDX-License-Identifier: CC0-1.0

//! The members whose VALUE DOMAIN Amazon RDS states in a sentence of its own, as against the
//! ones its refusal reports as the modelled constraint the value broke.
//!
//! A value outside a member's declared domain is refused by the request validator in front of
//! the operation, which reports it as that constraint in the framework's own clause (`1
//! validation error detected: Value '<value>' at '<member>' failed to satisfy constraint:
//! <requirement>`) — the text this front door answers that class with wherever it is raised
//! (`crate::service::invalid_parameter_value`). A FEW members are not answered that way: the
//! service publishes its own sentence for the domain, and the error CODE that sentence travels
//! with is its own too, and both are what a client dispatching on the refusal reads.
//!
//! This module holds those members — the member position the validating walk records, the code
//! and the sentence — and rewords such a refusal before the generic clause is built. Every
//! other member keeps the clause, which is what the service answers there.
//!
//! It sits on the refusal seam rather than in a handler because the validator finds the value
//! while READING the request, so the handler never runs; the handler holds the same rule for a
//! value that reaches it (`crate::state::set_activity_stream_audit_policy`), so the two cannot
//! disagree about what the service accepts.
//!
//! One member position identifies one member here: the walk spells a position as the model's
//! member name with its first character lowered, and each position below is declared by a
//! single input of this model.

use aws_smithy_schema_server::{Violation, ViolationKind};
use smithy_server_runtime::{Refusal, Refused};

/// One member whose domain the service words itself: where the walk records it, the Query API
/// code the refusal carries, and the sentence.
struct ServiceWordedDomain {
    /// The member position the validating walk records the value at.
    path: &'static str,
    /// The Query API error code Amazon RDS answers that value with.
    code: &'static str,
    /// The sentence it answers with — fixed text, echoing nothing of the request.
    message: &'static str,
}

/// The members this front door words the domain of itself.
///
/// `AuditPolicyState` is the one so far: `ModifyActivityStream` is the only operation of this
/// model that declares it (`smithy_query(query="operation",
/// operation="ModifyActivityStream,StartActivityStream")`), it targets an enum of two members,
/// and the recorded refusal of a third value is `InvalidParameterCombination` with the
/// service's own sentence naming that pair
/// (`crate::state::AUDIT_POLICY_STATE_UNSUPPORTED_MESSAGE`).
const SERVICE_WORDED_DOMAINS: &[ServiceWordedDomain] = &[ServiceWordedDomain {
    path: "auditPolicyState",
    code: "InvalidParameterCombination",
    message: crate::state::AUDIT_POLICY_STATE_UNSUPPORTED_MESSAGE,
}];

/// The service's own refusal for a value outside one of those members' domains, or `None` when
/// this refusal is about anything else — another member, or a member these say nothing about.
///
/// Only a value that WAS carried is reworded: an ABSENT member is a different claim about the
/// request, worded by naming the parameter to supply (`crate::service::missing_parameter`),
/// whichever member it is.
pub fn refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let worded = violations.iter().find_map(stated_domain)?;
    Some(Refused {
        code: worded.code.to_string(),
        message: worded.message.to_string(),
    })
}

/// The entry this violation is about, or `None` for a violation of any other member or of a
/// requirement these members do not state.
fn stated_domain(violation: &Violation) -> Option<&'static ServiceWordedDomain> {
    if !matches!(violation.kind, ViolationKind::EnumValue(_)) {
        return None;
    }
    SERVICE_WORDED_DOMAINS
        .iter()
        .find(|worded| worded.path == violation.path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A violation of `kind` at `path`, as the validating walk records one.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// The enum members of `AuditPolicyState`, as the walk reports the set it admits.
    fn audit_policy_states() -> Vec<String> {
        vec!["locked".to_string(), "unlocked".to_string()]
    }

    #[test]
    fn a_value_outside_a_service_worded_domain_carries_the_services_code_and_sentence() {
        // Values spanning the ways a value can sit outside the pair: another word, one of the
        // two in another case, and the empty value.
        for value in ["frozen", "LOCKED", ""] {
            let stated = refusal(&Refusal::Invalid(vec![violation(
                "auditPolicyState",
                ViolationKind::EnumValue(audit_policy_states()),
                Some(value),
            )]));
            let answered = stated.map(|refused| (refused.code, refused.message));
            assert_eq!(
                answered,
                Some((
                    "InvalidParameterCombination".to_string(),
                    crate::state::AUDIT_POLICY_STATE_UNSUPPORTED_MESSAGE.to_string()
                )),
                "case {value:?}: expected the service's own code and sentence, got {answered:?}"
            );
        }
    }

    #[test]
    fn every_other_refusal_keeps_the_constraint_clause() {
        // (case, the violation) — another member's enum, this member absent rather than
        // carried, and another requirement entirely.
        let rows = [
            (
                "another member's enum value",
                violation(
                    "mode",
                    ViolationKind::EnumValue(vec!["async".to_string(), "sync".to_string()]),
                    Some("batched"),
                ),
            ),
            (
                "this member absent rather than carried",
                violation("auditPolicyState", ViolationKind::MissingRequiredMember, None),
            ),
            (
                "a bound rather than a value set",
                violation("maxRecords", ViolationKind::MaxValue("100".to_string()), Some("500")),
            ),
        ];
        for (case, violated) in rows {
            let stated = refusal(&Refusal::Invalid(vec![violated]));
            let answered = stated.map(|refused| (refused.code, refused.message));
            assert!(
                answered.is_none(),
                "case {case:?}: expected the framework's clause to stand, got {answered:?}"
            );
        }
    }
}
