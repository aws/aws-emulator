// SPDX-License-Identifier: CC0-1.0

//! The maintenance actions a request may name, and how a value outside them is refused.
//!
//! The set is the SERVICE's rather than the model's: this model's `MaintenanceType`
//! declares three actions (`smithy_query(query="shape",shape="MaintenanceType")`) while the
//! live service also takes the replacement of a node, and the refusal recorded for a value
//! outside the set lists that fourth action among the ones it admits. A set a refusal
//! advertises is the set the service ACCEPTS — a clause offering a caller a value the
//! service then refuses would name something it cannot take — so the published set is both
//! what a clause lists and what a request is held to.
//!
//! That is why the members carrying it are off the request boundary (`skip_validation` in
//! `src/ops/types/`, which can only hold a member to the modelled three) and the two
//! operations that take one apply this rule instead, each BEFORE it resolves the domain the
//! request names: an action outside the set is a bad request whatever the store holds.
//!
//! Stated ONCE for the whole service, so the operation that STARTS a maintenance action and
//! the one that LISTS a domain's actions cannot admit different sets.

use crate::ops::types::ValidationException;

/// The maintenance actions this service publishes, in the order the model declares the
/// three it carries, with the one it does not declared beside them.
///
/// The ORDER a refusal lists them in is not this one: an enumerated type's value set is
/// stated in the order this front door walks its own hash table over the values
/// (`crate::service::validation`), which is computed from the values themselves.
pub const PUBLISHED_MAINTENANCE_ACTIONS: &[&str] = &[
    "REBOOT_NODE",
    "RESTART_SEARCH_PROCESS",
    "RESTART_DASHBOARD",
    // Not declared by this model's `MaintenanceType`: the live service takes it and lists
    // it among the actions its own refusals admit.
    "REPLACE_NODE",
];

/// Whether `action` is a maintenance action this service takes.
#[must_use]
pub fn maintenance_action(action: &str) -> bool {
    PUBLISHED_MAINTENANCE_ACTIONS.contains(&action)
}

/// The refusal for a value outside that set at the input member `member`, or `None` for one
/// it admits.
///
/// The clause, the member path, the listed set's ORDER and the envelope are the ones this
/// service states for every member outside an enumerated type
/// ([`crate::service::validation::enum_value_set_report`]), so a caller cannot tell this
/// refusal from the one the request boundary would have worded for a modelled value set —
/// only which values earn it differs, which is the point.
#[must_use]
pub fn maintenance_action_refusal(member: &str, action: &str) -> Option<ValidationException> {
    if maintenance_action(action) {
        return None;
    }
    Some(ValidationException {
        message: Some(crate::service::validation::enum_value_set_report(
            member,
            action,
            PUBLISHED_MAINTENANCE_ACTIONS,
        )),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the set a request is held to is the published one — every action the model
    /// declares, and the one it does not.
    #[test]
    fn the_published_set_is_what_a_request_is_held_to() {
        for action in crate::ops::types::MAINTENANCE_TYPE_VALUES {
            assert!(
                maintenance_action(action),
                "case {action:?}: a modelled action must stay admitted"
            );
        }
        // (case, the value, whether the service takes it)
        for (case, action, admitted) in [
            ("the action the model does not declare", "REPLACE_NODE", true),
            ("a near miss of a published action", "REBOOT_DOMAIN", false),
            ("another near miss", "RESTART_DASHBOARDS", false),
            ("a published action in lower case", "replace_node", false),
            ("the empty value", "", false),
        ] {
            assert_eq!(
                maintenance_action(action),
                admitted,
                "case {case}: expected maintenance_action({action:?}) == {admitted}"
            );
        }
    }

    /// RULE: a value outside the set is refused with the published set listed in the order
    /// this front door states an enumerated type's values, and a value inside it earns no
    /// refusal.
    #[test]
    fn a_refusal_lists_the_published_set() {
        assert!(
            maintenance_action_refusal("action", "REPLACE_NODE").is_none(),
            "case an admitted action: expected no refusal"
        );
        let refused = maintenance_action_refusal("action", "REBOOT_CLUSTER")
            .expect("case a value outside the set: expected a refusal");
        let message = refused.message.unwrap_or_default();
        assert_eq!(
            message,
            "1 validation error detected: Value 'REBOOT_CLUSTER' at 'action' failed to satisfy \
             constraint: Member must satisfy enum value set: [RESTART_DASHBOARD, \
             RESTART_SEARCH_PROCESS, REPLACE_NODE, REBOOT_NODE]",
            "case a value outside the set: got {message:?}"
        );
    }
}
