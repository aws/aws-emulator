// SPDX-License-Identifier: CC0-1.0

//! The resources another API of this emulator created, which this one did not.
//!
//! ## The rule this module carries
//!
//! `GetResource` "can be used to return information about an existing resource in your account
//! and Amazon Web Services Region, whether those resources were provisioned using Cloud Control
//! API" (`smithy_query(query="doc",shape="GetResource")`). A resource a CLOUDFORMATION STACK
//! provisioned is such a resource: the stack created it in the service that OWNS it, so it is
//! the same resource this API reads, addressed by the identifier that service minted — which is
//! the `PhysicalResourceId` the stack publishes for it. The documented deploy-then-operate
//! pattern is exactly that: deploy with a template, then read or patch the individual resources
//! through this API.
//!
//! [`crate::state::native`] and [`crate::state::owning_api`] serve that rule for the types this
//! crate stands behind with a provider of its own, each of which acts on the owning service for
//! every operation. This module is the rule for EVERY OTHER type the emulator provisions: a
//! read of one asks the service that owns it through the ONE seam that already reads a
//! provisioned resource's live configuration back out of its owning service — the per-type read
//! CloudFormation's own drift detection and import planning are built from
//! ([`::service_com_amazonaswcloudformation::state::drift`]). So there is one catalogue of how
//! each type is read from its owning service, not two, and a type that catalogue covers is
//! readable here the day it is covered there.
//!
//! ## What it establishes, and what it does not
//!
//! Only what the OWNING service answered. A type no such read is served for, and a resource
//! that service reports it no longer holds, both report NOTHING here — so a `GetResource` of
//! either is answered with the handler's own not-found verdict exactly as before, and nothing
//! is ever reported as existing on the strength of another component's record of it.
//!
//! It is a FALLBACK: a resource this store holds is reported from this store, which is where a
//! resource this API created lives. The read below runs only where nothing resolved, so the
//! cost is one in-process read per `GetResource` that would otherwise answer not-found.
//!
//! Called with NO store of this service locked: the read is a call on another service.

use ::service_com_amazonaws_cloudformation_cloudformation::state as cfn;

use super::ResolvedResource;

/// The resource type's SCHEMA the answer is projected onto, which is what makes the model this
/// API reports the TYPE's model rather than the owning service's own record.
mod schema;

/// What the service that OWNS `type_name` reports for the resource `identifier` names, or
/// `None` where it reported nothing — a resource it no longer holds, and a type whose
/// configuration read is served nowhere, both of which establish no resource.
pub async fn read(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    type_name: &str,
    identifier: &str,
) -> Option<ResolvedResource> {
    // What the read is ABOUT: the type, and the identifier the owning service minted — which is
    // what every one of those per-type reads addresses the resource by. Nothing else of a
    // stack's record is involved, because nothing else decides what that service answers.
    let addressed = cfn::StoredResource {
        logical_id: String::new(),
        resource_type: type_name.to_string(),
        physical_resource_id: identifier.to_string(),
        attributes: ::std::collections::BTreeMap::new(),
        metadata: None,
        properties: ::serde_json::Value::Null,
        // The read is made for a resource that was really created in that service, which is
        // what this says: a record nothing was created for is read nowhere.
        materialised: true,
        deletion_policy: None,
        update_replace_policy: None,
    };
    let reported = cfn::drift::reported_configurations(ctx, region, &[addressed]).await;
    let (_, properties) = reported.into_iter().next()?;
    // What that service answered is its OWN record of the resource, in its own vocabulary: the
    // model this API reports is the resource TYPE's, so the answer is projected onto the type's
    // registry schema first ([`schema`] carries that rule and the catalogue it reads).
    let mut properties = schema::projected(type_name, properties);
    // The identifier a caller is handed is always findable as a property of the resource it
    // names — the rule every answer of this service is built on
    // ([`crate::state::primary_identifier_property`] is which property that is) — so the
    // reference the request resolved is written into the model under it. That value is the one
    // the owning service minted, not one computed here: it is the identifier the read was made
    // with and the resource answered to.
    let identifier_property = super::primary_identifier_property(type_name);
    if let (Some(property), Some(model)) = (identifier_property, properties.as_object_mut()) {
        model
            .entry(property.to_string())
            .or_insert_with(|| ::serde_json::Value::String(identifier.to_string()));
    }
    Some(ResolvedResource {
        type_name: type_name.to_string(),
        identifier: identifier.to_string(),
        // The property the model carries that identifier under, where the type's schema points
        // `primaryIdentifier` at a single one; a type whose identifier is a COMBINATION of
        // properties carries it under none of them on its own.
        identifier_property: identifier_property.unwrap_or_default().to_string(),
        properties,
    })
}
