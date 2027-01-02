// SPDX-License-Identifier: CC0-1.0

//! How this service answers a request the boundary REFUSED before a handler ran: which error
//! type it names, and which of its own sentences it states.
//!
//! The centralized walk hands `Service::override_refusal` the violations alone, described
//! structurally, and takes back the code a client branches on and the message it shows. For
//! most of this service's members the framework's own report is what Device Advisor answers,
//! so this declines them; two classes it words itself, and the rule for each is:
//!
//! * a value outside an ENUMERATED type's set never reaches a bound at all — the service could
//!   not CONVERT the string to that type, which it says in that type's own fixed sentence, so
//!   it is answered first, whatever else the request got wrong;
//! * the member carrying the IAM role a device under test is reached under is not judged by
//!   the length its shape publishes: that member is judged by RESOLVING the role, so a value
//!   outside the bound contributes no finding of its own and the request is answered by the
//!   role rule — or, where another member also broke a constraint, by the framework's envelope
//!   over that member alone.
//!
//! The error TYPE is the same in both: `ValidationException`, the one client error every
//! operation of this model declares for a refused input, which is also what the framework's
//! renderer names — so rewording a refusal never moves the code a client branches on. The
//! SENTENCES themselves are `crate::state::refused_input`'s, beside every other refusal text
//! of this crate; what this module owns is which refusal earns which.

use ::service_common::submitted_collections::framework_clause;
use ::service_common::validation_message::envelope_over;
use ::smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The error shape this service answers a refused input under — the one client error every
/// operation of the model declares for bad input (`ValidationException`, `@httpError(400)`).
pub const VALIDATION_EXCEPTION: &str = "ValidationException";

/// True when `path` names the device-role member, at whatever position in the request it was
/// sent ([`crate::state::refused_input::DEVICE_ROLE_MEMBER`]).
fn names_the_device_role(path: &str) -> bool {
    path.rsplit('.').next() == Some(crate::state::refused_input::DEVICE_ROLE_MEMBER)
}

/// True when `violation` is the device-role member refused for the LENGTH its shape publishes
/// — the one class this service does not judge that member by.
fn is_a_device_role_length(violation: &Violation) -> bool {
    names_the_device_role(&violation.path)
        && matches!(
            violation.kind,
            ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
        )
}

/// How this service states a refusal the request boundary made, or `None` to keep the
/// framework's own wording — the whole of `Service::override_refusal`.
///
/// The two rules above, in the order the service applies them. Everything else keeps the
/// framework's report, and the code is always the shape the model declares for a refused
/// input ([`VALIDATION_EXCEPTION`]).
#[must_use]
pub fn refused_input(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let refused = |message: String| Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message,
    };

    if let Some(enumerated_type) = violations.iter().find_map(|violation| match &violation.kind {
        ViolationKind::EnumValue(permitted) => crate::state::enumerated_type_of(permitted),
        _ => None,
    }) {
        return Some(refused(crate::state::enum_conversion_message(
            enumerated_type,
        )));
    }

    if !violations.iter().any(is_a_device_role_length) {
        return None;
    }
    let kept: Vec<String> = violations
        .iter()
        .filter(|violation| !is_a_device_role_length(violation))
        .map(framework_clause)
        .collect();
    let message = envelope_over(&kept).unwrap_or_else(|| {
        crate::state::unassumable_role_message(crate::state::refused_input::DEVICE_ROLE_MEMBER)
    });
    Some(refused(crate::state::bounded_message(message)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A violation of `kind` at `path`, as the walk reports one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("sent".to_string()),
            sensitive: false,
        }
    }

    /// The permitted set a walk reports, in an order that is not the model's.
    fn permitted(values: &[&str]) -> Vec<String> {
        values
            .iter()
            .rev()
            .map(|value| (*value).to_string())
            .collect()
    }

    /// RULE: a value outside an enumerated type's set is refused with that TYPE's conversion
    /// sentence, whatever the value, the member path or the order the walk states the set in.
    ///
    /// The rows span the enumerated types a request carries a value of and the positions they
    /// are sent at; each one's sentence names the type and nothing of the request.
    #[test]
    fn a_value_outside_an_enumerated_set_is_refused_by_its_type() {
        // (case, the member path, the set the walk reported, the type named)
        let rows: Vec<(&str, &str, Vec<String>, &str)> = vec![
            (
                "the authentication method of a GetEndpoint request",
                "authenticationMethod",
                permitted(crate::ops::types::AUTHENTICATION_METHOD_VALUES),
                "AuthenticationMethod",
            ),
            (
                "the protocol of a suite definition configuration",
                "suiteDefinitionConfiguration.protocol",
                permitted(crate::ops::types::PROTOCOL_VALUES),
                "Protocol",
            ),
        ];

        for (case, path, set, named) in rows {
            let refusal = Refusal::Invalid(vec![violation(path, ViolationKind::EnumValue(set))]);
            let stated = refused_input(&refusal)
                .unwrap_or_else(|| panic!("case {case:?}: the value must be refused by its type"));
            assert_eq!(
                stated.message,
                crate::state::enum_conversion_message(named),
                "case {case:?}: expected the conversion sentence for {named}, got {:?}",
                stated.message
            );
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected the modelled refused-input shape, got {:?}",
                stated.code
            );
            assert!(
                !stated.message.contains(path) && !stated.message.contains("sent"),
                "case {case:?}: the sentence states nothing of the request, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: the device-role member is not judged by the length its shape publishes — a value
    /// outside it earns the role refusal, at either bound and at any position a device is
    /// sent at, while a length broken by ANOTHER member keeps the framework's report.
    #[test]
    fn the_device_role_member_is_refused_by_the_role_and_not_by_the_length() {
        let role = crate::state::unassumable_role_message("deviceRoleArn");
        // (case, the violations, the message the refusal has to carry)
        let rows: Vec<(&str, Vec<Violation>, Option<String>)> = vec![
            (
                "a device of a suite definition, past the maximum",
                vec![violation(
                    "suiteDefinitionConfiguration.devices.1.member.deviceRoleArn",
                    ViolationKind::MaxLength(2048),
                )],
                Some(role.clone()),
            ),
            (
                "a suite run's primary device, below the minimum",
                vec![violation(
                    "suiteRunConfiguration.primaryDevice.deviceRoleArn",
                    ViolationKind::MinLength(20),
                )],
                Some(role.clone()),
            ),
            (
                "a GetEndpoint request's own member",
                vec![violation("deviceRoleArn", ViolationKind::MaxLength(2048))],
                Some(role.clone()),
            ),
            (
                "another ARN member of the same device",
                vec![violation(
                    "suiteDefinitionConfiguration.devices.1.member.thingArn",
                    ViolationKind::MaxLength(2048),
                )],
                None,
            ),
            (
                "a member whose name merely ends in the same text",
                vec![violation("notTheDeviceRoleArn", ViolationKind::MaxLength(2048))],
                None,
            ),
        ];

        for (case, violations, expected) in rows {
            let stated = refused_input(&Refusal::Invalid(violations));
            match expected {
                None => assert!(
                    stated.is_none(),
                    "case {case:?}: expected the framework's own report, got {stated:?}"
                ),
                Some(message) => {
                    let stated =
                        stated.unwrap_or_else(|| panic!("case {case:?}: the value must be refused"));
                    assert_eq!(
                        stated.message, message,
                        "case {case:?}: expected the role refusal, got {:?}",
                        stated.message
                    );
                }
            }
        }
    }

    /// RULE: a request that broke the device-role length BESIDE another member's constraint is
    /// answered over the other member alone — the device-role length is no finding of this
    /// service, so it is not counted in the envelope either.
    #[test]
    fn the_device_role_length_is_not_counted_beside_another_finding() {
        let refusal = Refusal::Invalid(vec![
            violation(
                "suiteDefinitionConfiguration.devices.1.member.deviceRoleArn",
                ViolationKind::MaxLength(2048),
            ),
            violation(
                "suiteDefinitionConfiguration.devices.1.member.thingArn",
                ViolationKind::MaxLength(2048),
            ),
        ]);
        let stated = refused_input(&refusal).expect("the request is refused");
        assert!(
            stated.message.starts_with("1 validation error detected: "),
            "one remaining fault is one counted finding, got {:?}",
            stated.message
        );
        assert!(
            stated.message.contains("thingArn") && !stated.message.contains("deviceRoleArn"),
            "only the member this service judges by its length is stated, got {:?}",
            stated.message
        );
    }

    /// RULE: a value set no single enumerated type of this service publishes is left with the
    /// framework's own report, and so is a refusal that is not about a value at all.
    #[test]
    fn an_unattributable_refusal_keeps_the_frameworks_wording() {
        let foreign = vec!["Yes".to_string(), "No".to_string()];
        assert!(
            refused_input(&Refusal::Invalid(vec![violation(
                "answer",
                ViolationKind::EnumValue(foreign),
            )]))
            .is_none(),
            "a set this service cannot attribute keeps the framework's report"
        );
        assert!(
            refused_input(&Refusal::Unauthenticated).is_none(),
            "a refusal that is not about a value keeps the framework's wording"
        );
    }
}
