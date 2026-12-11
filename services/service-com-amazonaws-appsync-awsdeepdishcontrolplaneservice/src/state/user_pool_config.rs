// SPDX-License-Identifier: CC0-1.0

//! The Amazon Cognito user-pool configuration a GraphQL API is created or updated with: the
//! DEFAULT ACTION it takes for a request the pool configuration does not match, and the
//! refusal a value outside that member's declared set takes.
//!
//! `UserPoolConfig$defaultAction` is "the action that you want your GraphQL API to take when
//! a request that uses Amazon Cognito user pool authentication doesn't match the Amazon
//! Cognito user pool configuration", targeting `DefaultAction`, whose declared values are
//! [`USER_POOL_DEFAULT_ACTIONS`] (`smithy_query(query="shape",
//! shape="UserPoolConfig,DefaultAction")`).
//!
//! THE REFUSAL IS THE SERVICE'S, not the validating layer's. A value outside that set is
//! answered with the operation's own modelled `BadRequestException` (HTTP 400) — the client
//! error both operations that carry the member declare — carrying AppSync's own sentence for
//! the member ([`invalid_default_action_message`]), which names the EFFECT TYPE the request
//! submitted: the one value the caller has to change, and the only thing in the sentence
//! that comes from the request. The layer's generic constraint report would name
//! `ValidationException`, a shape no operation of this service models, so a client's typed
//! dispatch (`except BadRequestException`) would never fire, and it would recite the
//! permitted set in place of the value the caller sent.
//!
//! The check runs HERE and in the handler (`skip_validation` on
//! `UserPoolConfig$defaultAction` in `src/ops/types/shared_types.rs`) rather than at the
//! request boundary, because WHETHER it runs at all depends on another member: the
//! configuration configures the `AMAZON_COGNITO_USER_POOLS` authentication type, and an API
//! that does not authenticate with that type is not judged on it — the configuration is
//! neither validated nor stored (see `crate::ops::create_graphql_api`), which the boundary's
//! walk cannot express.

/// The values `DefaultAction` declares, in the order the model declares them.
pub const USER_POOL_DEFAULT_ACTIONS: &[&str] = &["ALLOW", "DENY"];

/// AppSync's text for a `defaultAction` outside the set `DefaultAction` declares, carried by
/// `BadRequestException` (HTTP 400): fixed text around the effect type the request
/// submitted, taken from the request itself.
pub fn invalid_default_action_message(submitted: &str) -> String {
    format!("Invalid default effect type {submitted} given.")
}

/// The refusal text for an API's user-pool `defaultAction` outside the set `DefaultAction`
/// declares, or `None` for a value inside it.
pub fn user_pool_default_action_refusal(action: &str) -> Option<String> {
    (!USER_POOL_DEFAULT_ACTIONS.contains(&action)).then(|| invalid_default_action_message(action))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: each value the model declares is accepted.
    #[test]
    fn a_declared_default_action_is_accepted() {
        for action in USER_POOL_DEFAULT_ACTIONS {
            let refusal = user_pool_default_action_refusal(action);
            assert!(
                refusal.is_none(),
                "case {action:?}: expected no refusal, got {refusal:?}"
            );
        }
    }

    /// RULE: a value outside that set is refused with AppSync's sentence for the member,
    /// which carries the effect type the request submitted and nothing else of it.
    ///
    /// The rows differ along the FORM the submitted value takes: another word altogether, a
    /// declared value in the wrong case, a value with surrounding space, and no value at
    /// all.
    #[test]
    fn a_value_outside_the_declared_set_states_the_submitted_effect_type() {
        for (case, action) in [
            ("a word outside the set", "PERMIT"),
            ("a declared value in lower case", "allow"),
            ("a declared value with a trailing space", "DENY "),
            ("an empty value", ""),
        ] {
            let refusal = user_pool_default_action_refusal(action);
            let expected = format!("Invalid default effect type {action} given.");
            assert_eq!(
                refusal.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
            // The sentence states the submitted value, not the constraint the layer in
            // front of the service would have reported.
            let stated = refusal.unwrap_or_default();
            assert!(
                !stated.contains("validation error") && !stated.contains("Member must"),
                "case {case:?}: expected the service's own sentence rather than a constraint \
                 report, got {stated:?}"
            );
        }
    }
}
