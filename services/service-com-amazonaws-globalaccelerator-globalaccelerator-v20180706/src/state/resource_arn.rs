// SPDX-License-Identifier: CC0-1.0

//! Reading a caller-supplied ARN as one of THIS service's resources: which kind it names, and
//! whether it names one at all.
//!
//! Every operation that takes an ARN from the caller has two distinct failures to tell apart: an
//! ARN whose SYNTAX names no resource of this service, which is a malformed argument, and a
//! well-formed ARN whose resource the store does not hold, which is a missing resource. The
//! first is refused with the modelled `InvalidArgumentException` in the wording of the argument
//! it was supplied as, the second with the not-found error of the kind the ARN names — so one
//! parse, here, decides which of the two a handler answers.
//!
//! The accepted forms are exactly the ones this service MINTS ([`super::mint_accelerator`],
//! [`super::mint_listener_arn`], [`super::mint_endpoint_group_arn`] and
//! [`super::mint_attachment_arn`]): an account-scoped, Region-less ARN in this service's
//! namespace whose resource path is `accelerator/<id>`, `accelerator/<id>/listener/<id>`,
//! `accelerator/<id>/listener/<id>/endpoint-group/<id>` or `attachment/<id>`.
//!
//! One file of [`super`]'s, because reading an ARN belongs to no single map of that store. The
//! ARN's own six fields are read by the shared reader in `service-common`
//! ([`::service_common::arn::parse_of`]), which this crate already uses elsewhere; what is local
//! here is only which resource path this service mints an ARN under.

/// This service's namespace, the third field of every ARN it mints.
const SERVICE_NAMESPACE: &str = "globalaccelerator";

/// The resource path's first segment for the two resource kinds an ARN names directly.
const ACCELERATOR_PATH: &str = "accelerator";
/// See [`ACCELERATOR_PATH`].
const ATTACHMENT_PATH: &str = "attachment";
/// The path segment each nested kind hangs under, as this service's own ARNs spell it.
const LISTENER_PATH: &str = "listener";
/// See [`LISTENER_PATH`].
const ENDPOINT_GROUP_PATH: &str = "endpoint-group";

/// Which resource kind an ARN of this service names.
///
/// The name is the tag read's, which is the reading every kind of this service answers for; an
/// operation about one kind compares against the variant it addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaggedKind {
    Accelerator,
    Listener,
    EndpointGroup,
    Attachment,
}

/// A caller-supplied ARN read as one of this service's resources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceArn<'a> {
    /// The ARN as the request supplied it — the key every map of this store holds a resource
    /// under, and the one variable part of the refusal a handler states about it.
    pub resource_arn: &'a str,
    /// The kind the resource path names.
    pub kind: TaggedKind,
    /// The account field, the owner of the resource the ARN names.
    pub account_id: &'a str,
    /// The last segment of the resource path: the id of the resource itself, as opposed to the
    /// ids of the parents a nested path carries.
    pub resource_id: &'a str,
}

/// The ARN `arn` read as one of this service's resources, or `None` where its syntax names none
/// — an ARN of another service, an ARN that is not well formed, one whose account field is not an
/// account id, or a resource path this service mints no ARN under.
///
/// The six fields are read by [`::service_common::arn::parse_of`], the tree's one reading of what
/// an ARN is; this adds only what is this service's own: the account field has to BE an account
/// id (`AwsAccountId` is `@pattern ^\d{12}$` in this service's model) and the resource path has to
/// be one of the four this service mints.
///
/// The Region field is NOT constrained: Global Accelerator is a global service and mints
/// Region-less ARNs, but what this reading decides is WHICH resource an ARN names, and no
/// Region is part of that.
pub fn parse_service_arn(arn: &str) -> Option<ServiceArn<'_>> {
    let parsed = ::service_common::arn::parse_of(arn, SERVICE_NAMESPACE)?;
    if !::service_common::arn::is_account_id(parsed.account) {
        return None;
    }

    let path: Vec<&str> = parsed.resource.split('/').collect();
    if path.iter().any(|segment| segment.is_empty()) {
        return None;
    }
    let kind = match path[..] {
        [ACCELERATOR_PATH, _] => TaggedKind::Accelerator,
        [ACCELERATOR_PATH, _, LISTENER_PATH, _] => TaggedKind::Listener,
        [ACCELERATOR_PATH, _, LISTENER_PATH, _, ENDPOINT_GROUP_PATH, _] => TaggedKind::EndpointGroup,
        [ATTACHMENT_PATH, _] => TaggedKind::Attachment,
        _ => return None,
    };
    Some(ServiceArn {
        resource_arn: arn,
        kind,
        account_id: parsed.account,
        resource_id: path.last().copied().unwrap_or_default(),
    })
}

/// Whether `arn` validates as the ARN of a cross-account attachment: this service's attachment
/// path over an id in the `8-4-4-4-12` UUID form it mints one under
/// ([`super::GlobalAcceleratorState::mint_uuid`]).
///
/// An ARN outside that form names no attachment this service could ever have minted, so a call
/// that addresses an attachment by it is a malformed argument rather than a missing attachment.
pub fn names_attachment(arn: &str) -> bool {
    parse_service_arn(arn).is_some_and(|parsed| {
        parsed.kind == TaggedKind::Attachment && is_uuid_text(parsed.resource_id)
    })
}

/// Whether `id` is a UUID in the `8-4-4-4-12` hexadecimal text form.
fn is_uuid_text(id: &str) -> bool {
    const GROUPS: [usize; 5] = [8, 4, 4, 4, 12];
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == GROUPS.len()
        && groups.iter().zip(GROUPS).all(|(group, width)| {
            group.len() == width && group.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

/// The sentence a tag call states for a `ResourceArn` whose syntax names no resource of this
/// service.
///
/// Recorded wire behaviour: the refusal names no resource KIND — it could not identify one —
/// and carries the ARN the request supplied, verbatim, as its one variable part.
pub fn unable_to_identify_resource_message(resource_arn: &str) -> String {
    format!("Unable to identify resource: {resource_arn}")
}

/// The sentence a call about one attachment states for an `AttachmentArn` that does not
/// validate as one ([`names_attachment`]), with the ARN the request supplied as its one
/// variable part. This class is worded with no colon and no closing full stop, which is the
/// wording recorded for it.
pub fn invalid_attachment_arn_message(attachment_arn: &str) -> String {
    format!("Invalid Attachment Arn {attachment_arn}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an ARN parses as one of this service's resources only when every field is the one
    /// this service mints — and then it reads as the kind its resource path names.
    #[test]
    fn an_arn_reads_as_the_kind_its_path_names() {
        let accelerator = "arn:aws:globalaccelerator::000000000000:accelerator/\
                           00000000-0000-4000-8000-000000000000";
        // (case, the ARN, the kind it names)
        let rows: [(&str, String, Option<TaggedKind>); 11] = [
            ("an accelerator", accelerator.to_string(), Some(TaggedKind::Accelerator)),
            (
                "a listener under one",
                format!("{accelerator}/listener/0a0a0a0a"),
                Some(TaggedKind::Listener),
            ),
            (
                "an endpoint group under that listener",
                format!("{accelerator}/listener/0a0a0a0a/endpoint-group/0b0b0b0b0b0b"),
                Some(TaggedKind::EndpointGroup),
            ),
            (
                "an attachment",
                "arn:aws:globalaccelerator::000000000000:attachment/\
                 11111111-1111-4111-8111-111111111111"
                    .to_string(),
                Some(TaggedKind::Attachment),
            ),
            (
                "another partition",
                accelerator.replace("arn:aws:", "arn:aws-us-gov:"),
                Some(TaggedKind::Accelerator),
            ),
            ("too few fields", "arn:aws:globalaccelerator::not-an-arn".to_string(), None),
            (
                "another service's namespace",
                accelerator.replace("globalaccelerator", "elasticloadbalancing"),
                None,
            ),
            (
                "an account field that is not an account id",
                accelerator.replace("000000000000", "my-account"),
                None,
            ),
            (
                "a resource path of no kind this service mints",
                accelerator.replace("accelerator/", "widget/"),
                None,
            ),
            (
                "a kind segment with no id after it",
                "arn:aws:globalaccelerator::000000000000:attachment/".to_string(),
                None,
            ),
            ("not an ARN at all", "not-an-arn".to_string(), None),
        ];

        for (case, arn, expected) in rows {
            let parsed = parse_service_arn(&arn).map(|parsed| parsed.kind);
            assert_eq!(
                parsed, expected,
                "case {case:?}: expected {expected:?} for {arn:?}, got {parsed:?}"
            );
        }
    }

    /// RULE: an `AttachmentArn` validates only as this service's attachment path over an id in
    /// the UUID form it mints.
    #[test]
    fn an_attachment_arn_validates_only_in_the_form_the_service_mints() {
        // (case, the ARN, whether it validates as an attachment's)
        let rows: [(&str, &str, bool); 6] = [
            (
                "the form the service mints",
                "arn:aws:globalaccelerator::000000000000:attachment/\
                 11111111-1111-4111-8111-111111111111",
                true,
            ),
            (
                "upper-case hexadecimal in the id",
                "arn:aws:globalaccelerator::000000000000:attachment/\
                 AAAAAAAA-BBBB-4CCC-8DDD-EEEEEEEEEEEE",
                true,
            ),
            (
                "an id that is not a UUID",
                "arn:aws:globalaccelerator::000000000000:attachment/probe-ga-missing-99cc1128",
                false,
            ),
            (
                "a UUID with a group of the wrong width",
                "arn:aws:globalaccelerator::000000000000:attachment/\
                 1111111-1111-4111-8111-111111111111",
                false,
            ),
            (
                "an accelerator's ARN",
                "arn:aws:globalaccelerator::000000000000:accelerator/\
                 11111111-1111-4111-8111-111111111111",
                false,
            ),
            ("not an ARN at all", "attachment/11111111", false),
        ];

        for (case, arn, expected) in rows {
            let answered = names_attachment(arn);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected} for {arn:?}, got {answered}"
            );
        }
    }
}
