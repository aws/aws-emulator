// SPDX-License-Identifier: CC0-1.0

//! The four Amazon Connect Cases rows — the case domain, the template, the case and the related
//! item beneath it — carried in a file of their own so [`super`] stays inside the line bound this
//! project holds a file to. Moved out of that table unchanged.

use super::*;

/// What `Ref` returns for one of the four Amazon Connect Cases resources, and what `Fn::GetAtt`
/// reads off it.
///
/// That service MINTS every one of those identifiers: each create takes the identifiers of the
/// resources ABOVE the one it makes and no identifier of its own, and answers the id it assigned
/// with the ARN built around it. So the values here are STAND-INS of those forms, over the parents
/// the declaration names, which `super::super::provisioning` re-points at what the create really
/// answered ([`crate::state::provisioner::Provisioner::CasesResource`]).
pub(super) fn row(
    other: &str,
    resource_type: &str,
    region: &str,
    name: &str,
    properties: &Value,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> (String, BTreeMap<String, String>) {
    let mut parent = |property: &str| {
        properties
            .get(property)
            .and_then(|value| text(value, scope, 0, budget))
            .unwrap_or_default()
    };
    cases::stand_in_return_values(
        other,
        region,
        &generated_uuid(resource_type, name),
        &parent(cases::DOMAIN_ID_PROPERTY),
        &parent(cases::CASE_ID_PROPERTY),
        // The one published value that is neither the ARN nor the identifier it is built around:
        // the STATUS a domain is in, which is that service's own to report.
        &service_assigned_document(name, cases::DOMAIN_STATUS_ATTRIBUTE),
    )
}
