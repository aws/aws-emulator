// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arm of Amazon EC2's ENCLAVE CERTIFICATE IAM ROLE ASSOCIATION:
//! the access an `AWS::EC2::EnclaveCertificateIamRoleAssociation` declares between an AWS
//! Certificate Manager certificate and the IAM role an ACM for Nitro Enclaves application
//! runs as. One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! The resource IS the pair it binds. `AssociateEnclaveCertificateIamRole`
//! (`smithy_query(query="operation", operation="AssociateEnclaveCertificateIamRole")` of the
//! `ec2` model: required input members `CertificateArn` and `RoleArn`, answering
//! `CertificateS3BucketName`, `CertificateS3ObjectKey` and `EncryptionKmsKeyId`) takes those
//! two and mints no identifier of its own, and `DisassociateEnclaveCertificateIamRole`
//! addresses the association by the same two — so what identifies one is the pair, which is
//! what the type's `Ref` returns ([`super::template::composite_identity_properties`] records
//! it) and what its delete acts on. Both parts are therefore create-only: a declaration
//! re-pointing either side asks for a DIFFERENT association.
//!
//! The three values the association publishes are the uploaded bundle's — "the certificate,
//! certificate chain, and encrypted private key are placed in an Amazon S3 location that only
//! the associated IAM role can access" — and all three are Amazon EC2's to decide, so they
//! are read off that service's own answer rather than computed here.
//!
//! Amazon EC2 is also what JUDGES the pair: a value that is no ACM certificate ARN or no IAM
//! role ARN is one of its malformed-ARN refusals, an ARN Certificate Manager issued no
//! certificate under is `InvalidCertificateArn.NotFound`, and a certificate already holding
//! the documented maximum of roles is its limit refusal — so a declaration naming a
//! certificate that is not there fails the resource with that service's own words, reported
//! through the handler-error class the code falls in
//! ([`super::provisioning::handler_error_code`]), rather than being recorded as access
//! nothing granted.
//!
//! There is no in-place UPDATE arm, for the reason the composite identity gives: every
//! property of the type is part of what identifies the association.

use super::*;

/// `AWS::EC2::EnclaveCertificateIamRoleAssociation`: the association that "enables the
/// certificate to be used by the ACM for Nitro Enclaves application inside an enclave",
/// which `AssociateEnclaveCertificateIamRole` makes,
/// `GetAssociatedEnclaveCertificateIamRoles` reports and
/// `DisassociateEnclaveCertificateIamRole` takes away.
pub(crate) const EC2_ENCLAVE_CERTIFICATE_IAM_ROLE_ASSOCIATION: &str =
    "AWS::EC2::EnclaveCertificateIamRoleAssociation";

/// The certificate the access is to, and the role it is for: the two properties of the type,
/// which are the two members every call on an association takes. In the order the composite
/// identifier joins them, the order that type's schema declares its `primaryIdentifier` in.
pub(crate) const ENCLAVE_CERTIFICATE_ASSOCIATION_IDENTITY: &[&str] =
    &[CERTIFICATE_ARN_PROPERTY, ROLE_ARN_PROPERTY];

/// See [`ENCLAVE_CERTIFICATE_ASSOCIATION_IDENTITY`].
pub(crate) const CERTIFICATE_ARN_PROPERTY: &str = "CertificateArn";
/// See [`ENCLAVE_CERTIFICATE_ASSOCIATION_IDENTITY`].
pub(crate) const ROLE_ARN_PROPERTY: &str = "RoleArn";

/// Every `Fn::GetAtt` attribute the type publishes, from its "Return values" section: the
/// Amazon S3 bucket the certificate bundle was uploaded to, the object key inside it, and the
/// KMS key the bundle's private key is encrypted with. All three are READ-ONLY — Amazon EC2
/// decides each when it makes the association — so a declaration that states one is not
/// carried onto the call.
///
/// Sorted, which is the order a resource's own attribute map holds them in.
pub(crate) const ENCLAVE_CERTIFICATE_ASSOCIATION_ATTRIBUTES: &[&str] = &[
    "CertificateS3BucketName",
    "CertificateS3ObjectKey",
    "EncryptionKmsKeyId",
];

/// The operations this module calls, as Amazon EC2's own model names them.
const ASSOCIATE_ENCLAVE_CERTIFICATE_IAM_ROLE: &str = "AssociateEnclaveCertificateIamRole";
const DISASSOCIATE_ENCLAVE_CERTIFICATE_IAM_ROLE: &str = "DisassociateEnclaveCertificateIamRole";
const GET_ASSOCIATED_ENCLAVE_CERTIFICATE_IAM_ROLES: &str =
    "GetAssociatedEnclaveCertificateIamRoles";

/// The members those calls take, which are the type's two writable properties under the names
/// of the same spelling — so the declaration IS the request, and a property outside the
/// catalogue is refused rather than dropped ([`query_members`]).
const ENCLAVE_CERTIFICATE_ASSOCIATION_MEMBERS: &[(&str, QueryMember)] = &[
    (CERTIFICATE_ARN_PROPERTY, QueryMember::Scalar),
    (ROLE_ARN_PROPERTY, QueryMember::Scalar),
];

/// The codes Amazon EC2 answers about a certificate ARN it will not resolve: one it holds no
/// certificate for, and one that is no certificate ARN at all. Either says the association is
/// not there, which is the state a delete asks for and what a drift read reports as gone.
const INVALID_CERTIFICATE_ARN_NOT_FOUND: &str = "InvalidCertificateArn.NotFound";
const INVALID_CERTIFICATE_ARN_MALFORMED: &str = "InvalidCertificateArn.Malformed";

/// The elements Amazon EC2's answers carry these values under: the `@xmlName` each output
/// member of the two reads fixes (`smithy_query(query="shape",
/// shape="AssociateEnclaveCertificateIamRoleResult,AssociatedRole,AssociatedRolesList")`).
const REPORTED_BUNDLE_ELEMENTS: &[(&str, &str)] = &[
    ("CertificateS3BucketName", "certificateS3BucketName"),
    ("CertificateS3ObjectKey", "certificateS3ObjectKey"),
    ("EncryptionKmsKeyId", "encryptionKmsKeyId"),
];
const REPORTED_ASSOCIATED_ROLE_SET: &str = "associatedRoleSet";
const REPORTED_ASSOCIATED_ROLE_ENTRY: &str = "item";
const REPORTED_ASSOCIATED_ROLE_ARN: &str = "associatedRoleArn";

/// Associate the IAM role an `AWS::EC2::EnclaveCertificateIamRoleAssociation` declares with
/// the certificate it names, so the role really can read the certificate bundle and Amazon
/// EC2's own report of that certificate's roles names it.
///
/// The declared pair IS the request. The association keeps the identity the composite
/// identifier gives it — that service mints none — so nothing is answered as a physical id,
/// and the three values the type publishes are taken off the call's own answer, which is where
/// the bucket, the object key and the encryption key the bundle was stored under are decided.
pub(crate) async fn associate_enclave_certificate_iam_role(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let parameters = query_members(
        &resource.properties,
        ENCLAVE_CERTIFICATE_ASSOCIATION_MEMBERS,
        // Every property of this type is its member's own name.
        &[],
        // The three read-only values the association publishes are Amazon EC2's to decide,
        // so a declaration restating one is not carried onto the call.
        ENCLAVE_CERTIFICATE_ASSOCIATION_ATTRIBUTES,
        EC2_ENCLAVE_CERTIFICATE_IAM_ROLE_ASSOCIATION,
    )?;
    let answered = call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        ASSOCIATE_ENCLAVE_CERTIFICATE_IAM_ROLE,
        &parameters,
    )
    .await?;
    let mut attributes = BTreeMap::new();
    for (attribute, element) in REPORTED_BUNDLE_ELEMENTS {
        if let Some(reported) = xml_element(&answered, element) {
            attributes.insert((*attribute).to_string(), reported);
        }
    }
    Ok(Created::attributes(attributes))
}

/// Take the association a stack made away again, through the call that removes one — which
/// "removes the Amazon S3 object that contains the certificate, certificate chain, and
/// encrypted private key from the Amazon S3 bucket" as well, so the bundle the stack published
/// goes with it.
///
/// The call is addressed by the pair the declaration states, which is what identifies the
/// association. A certificate Amazon EC2 will not resolve (judged on the CODES, never on a
/// message carrying the request's own values) holds no association, which is the state this
/// delete asks for.
pub(crate) async fn disassociate_enclave_certificate_iam_role(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let parameters = vec![
        (
            CERTIFICATE_ARN_PROPERTY.to_string(),
            required_property(resource, CERTIFICATE_ARN_PROPERTY)?,
        ),
        (
            ROLE_ARN_PROPERTY.to_string(),
            required_property(resource, ROLE_ARN_PROPERTY)?,
        ),
    ];
    match call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        DISASSOCIATE_ENCLAVE_CERTIFICATE_IAM_ROLE,
        &parameters,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal)
            if refusal.code == INVALID_CERTIFICATE_ARN_NOT_FOUND
                || refusal.code == INVALID_CERTIFICATE_ARN_MALFORMED =>
        {
            Ok(())
        }
        Err(refusal) => Err(refusal),
    }
}

/// The association's configuration as Amazon EC2 reports it, for drift detection: the pair the
/// declaration states, where that service still reports the role among the certificate's
/// associated roles, and `None` where the association is gone.
///
/// `GetAssociatedEnclaveCertificateIamRoles` is the read that service publishes for one — it
/// "returns the IAM roles associated with the specified ACM certificate" and takes the
/// certificate alone — so the role is looked for among the roles it reports. A certificate it
/// will not resolve holds no association, which is the same answer as a certificate holding
/// other roles but not this one.
pub(crate) async fn describe_enclave_certificate_iam_role_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    // The two members the association is identified by, refused as absent here rather than
    // read as an empty filter: a report of every role of every certificate says nothing about
    // this association.
    let certificate_arn = required_property(resource, CERTIFICATE_ARN_PROPERTY)?;
    let role_arn = required_property(resource, ROLE_ARN_PROPERTY)?;
    let answered = match call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        GET_ASSOCIATED_ENCLAVE_CERTIFICATE_IAM_ROLES,
        &[(CERTIFICATE_ARN_PROPERTY.to_string(), certificate_arn.clone())],
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal)
            if refusal.code == INVALID_CERTIFICATE_ARN_NOT_FOUND
                || refusal.code == INVALID_CERTIFICATE_ARN_MALFORMED =>
        {
            return Ok(None);
        }
        Err(refusal) => return Err(refusal),
    };
    let reported = xml_entry_structures(
        &answered,
        REPORTED_ASSOCIATED_ROLE_SET,
        REPORTED_ASSOCIATED_ROLE_ENTRY,
    )
    .into_iter()
    .any(|entry| {
        entry
            .get(REPORTED_ASSOCIATED_ROLE_ARN)
            .and_then(scalar_text)
            .is_some_and(|reported| reported == role_arn)
    });
    if !reported {
        return Ok(None);
    }
    let mut properties = Map::new();
    properties.insert(
        CERTIFICATE_ARN_PROPERTY.to_string(),
        Value::String(certificate_arn),
    );
    properties.insert(ROLE_ARN_PROPERTY.to_string(), Value::String(role_arn));
    Ok(Some(Value::Object(properties)))
}
