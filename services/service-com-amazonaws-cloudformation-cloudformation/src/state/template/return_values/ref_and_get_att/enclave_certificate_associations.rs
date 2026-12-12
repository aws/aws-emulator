// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for an `AWS::EC2::EnclaveCertificateIamRoleAssociation` and what
//! `Fn::GetAtt` reads off it — one concern of [`super`], carried here so that file stays
//! inside the line bound this project holds a file to.
//!
//! `Ref` returns the pair the access binds, which the composite identifier computes from the
//! resolved declaration ([`crate::state::template::composite_identity`]) once the certificate
//! and the role it names resolve to their own identifiers — so nothing here replaces the
//! identity the naming rules gave the resource.
//!
//! All three published attributes are facts of the certificate bundle the association
//! uploads, and all three are Amazon EC2's alone: no call takes them, and that service decides
//! the bucket, the key and the encryption key when it makes the association. So each carries
//! the service-assigned stand-in until the create answers and the deployment re-points it at
//! what that service really reported
//! ([`crate::state::provisioner::enclave_certificate_associations`]), exactly as a webhook's
//! `Url` does.

use super::*;

/// What `Fn::GetAtt` reads off a resource of the type.
///
/// `attributes` is the map the caller is building for the resource, so this adds to the one map
/// every row of the table adds to.
pub(super) fn enclave_certificate_association_return_values(
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    for attribute in
        crate::state::provisioner::enclave_certificate_associations::ENCLAVE_CERTIFICATE_ASSOCIATION_ATTRIBUTES
    {
        attributes.insert(
            (*attribute).to_string(),
            service_assigned_document(name, attribute),
        );
    }
    (name.to_string(), attributes)
}
