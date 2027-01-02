// SPDX-License-Identifier: CC0-1.0

//! The CROSS-ACCOUNT ATTACHMENT slice of this service's store: the record one attachment
//! is persisted as, the ARN the service mints for it, the idempotency key its create is
//! replayed under, and the wording of the refusal that names one the store does not hold.
//!
//! An attachment is a resource of this control plane in its own right: `Name`,
//! `Principals` and `Resources` go in, the service MINTS the `AttachmentArn` every later
//! call addresses it by, and `DescribeCrossAccountAttachment`,
//! `ListCrossAccountAttachments` and `DeleteCrossAccountAttachment` read and remove it by
//! that ARN. It hangs off no accelerator — nothing of an attachment names one — so it is
//! held in a map of its own beside the accelerators rather than under one.
//!
//! One file of [`super`]'s, so the record and the small readers beside it live together and
//! that file keeps one concern per part.

use std::time::SystemTime;

use crate::ops::types::{Attachment, Resource};

/// Cross-account attachments the account may hold at once.
///
/// A create past it is refused with the modelled `LimitExceededException`, which is what
/// bounds this store's resident size: `Name`, `Principals` and `Resources` are
/// caller-supplied, so without a cap a caller could grow the map without limit. The
/// number is this store's own resident bound and not a quota this service documents.
pub const MAX_CROSS_ACCOUNT_ATTACHMENTS_PER_ACCOUNT: usize = 20;

/// The resource path an attachment's ARN carries, as this service's own ARNs spell it
/// (`arn:aws:globalaccelerator::<account>:attachment/<id>`).
const ATTACHMENT_ARN_PATH: &str = "attachment";

/// Principals one attachment may list at once.
///
/// Like [`MAX_CROSS_ACCOUNT_ATTACHMENTS_PER_ACCOUNT`], this is the store's own resident bound and
/// not a quota this service documents: a principal is caller-supplied and a create or an update
/// can list any number of them, so without a cap one record could grow without limit.
pub const MAX_PRINCIPALS_PER_ATTACHMENT: usize = 50;

/// Resources one attachment may list at once — the same resident bound as
/// [`MAX_PRINCIPALS_PER_ATTACHMENT`], for the other list a create or an update grows.
pub const MAX_RESOURCES_PER_ATTACHMENT: usize = 50;

/// The sentence a create or an update states when the attachment would list more principals than
/// [`MAX_PRINCIPALS_PER_ATTACHMENT`], with the limit interpolated from the constant.
pub fn attachment_principal_quota_exceeded_message() -> String {
    format!("an attachment may list at most {MAX_PRINCIPALS_PER_ATTACHMENT} principals")
}

/// The sentence a create or an update states when the attachment would list more resources than
/// [`MAX_RESOURCES_PER_ATTACHMENT`], with the limit interpolated from the constant.
pub fn attachment_resource_quota_exceeded_message() -> String {
    format!("an attachment may list at most {MAX_RESOURCES_PER_ATTACHMENT} resources")
}

/// Mint a cross-account attachment ARN over the record's own freshly minted id (see
/// [`super::GlobalAcceleratorState::mint_uuid`]), so it is unique and stable for the life
/// of the record.
///
/// Region-less, exactly as [`super::mint_accelerator`] is: Global Accelerator is a global
/// service and its ARNs carry no Region.
pub fn mint_attachment_arn(uuid: &str) -> String {
    ::engine::emulator_arn(
        "globalaccelerator",
        "",
        &format!("{ATTACHMENT_ARN_PATH}/{uuid}"),
    )
}

/// An `IdempotencyToken` key for `CreateCrossAccountAttachment`.
///
/// ACCOUNT-scoped, like an accelerator's: an attachment hangs off no parent resource, so
/// the token identifies the create request within the account alone. Its own kind prefix
/// keeps the same token sent to another create from replaying an attachment.
pub fn attachment_idempotency_key(token: &str) -> String {
    format!("cross-account-attachment:{token}")
}

/// The message for a refusal that names an attachment the store does not hold.
///
/// The same rule as [`super::accelerator_not_found_message`]: the resource kind as the
/// model spells the shape, and the ARN the request carried as the sentence's one variable
/// part, so a caller looping over many attachments can attribute the refusal. This class is
/// worded with NO closing full stop, which is the wording recorded for it.
pub fn attachment_not_found_message(attachment_arn: &str) -> String {
    format!("Attachment {attachment_arn} not found")
}

/// The sentence a create states when the account already holds as many attachments as
/// [`MAX_CROSS_ACCOUNT_ATTACHMENTS_PER_ACCOUNT`] allows — the same rule as
/// [`super::accelerator_quota_exceeded_message`], with the limit interpolated from the
/// constant rather than written into the sentence.
pub fn attachment_quota_exceeded_message() -> String {
    format!(
        "the account already holds the maximum of \
         {MAX_CROSS_ACCOUNT_ATTACHMENTS_PER_ACCOUNT} cross-account attachments"
    )
}

/// The account an attachment created here is OWNED by: the account this emulator serves,
/// which is the caller of every request it answers.
fn attachment_owner_account() -> &'static str {
    ::engine::emulator_account_id()
}

/// The FIRST principal of `principals` that belongs to the attachment owner's own account, if
/// any.
///
/// A cross-account attachment is what grants OTHER accounts access to the owner's resources,
/// so a principal from the owner's own account grants nothing and is refused. A principal is
/// "an Amazon Web Services account number or the Amazon Resource Name (ARN) for an
/// accelerator" (`CreateCrossAccountAttachment$Principals`), so both forms are read: the
/// account id itself, and the account field of an ARN.
pub fn own_account_principal(principals: &[String]) -> Option<&str> {
    let owner = attachment_owner_account();
    principals
        .iter()
        .find(|principal| {
            principal.as_str() == owner || principal_account_field(principal) == Some(owner)
        })
        .map(String::as_str)
}

/// The account field of an ARN-shaped principal, or `None` for a principal that is not an ARN.
///
/// Read through [`::service_common::arn::parse`], the tree's one reading of an ARN's fields, so
/// a principal that is not a well-formed ARN belongs to no account at all.
fn principal_account_field(principal: &str) -> Option<&str> {
    ::service_common::arn::parse(principal).map(|arn| arn.account)
}

/// The sentence a create or an update states for a principal from the attachment owner's own
/// account.
///
/// Recorded wire behaviour: one fixed sentence that states the rule, then names the offending
/// principal taken from the request as its one variable part — so a caller listing several
/// principals learns WHICH one the refusal is about.
pub fn own_account_principal_message(principal: &str) -> String {
    format!(
        "Principal list must include only principals from other accounts, not the attachment \
         owner's account. The following principal is from the attachment owner's account: \
         {principal}"
    )
}

/// One resource an attachment lists, as persisted: the three members of the modelled
/// `Resource`, each kept exactly as the request stated it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredAttachmentResource {
    /// `Resource$EndpointId` — "the ARN of an Amazon Web Services resource".
    pub endpoint_id: Option<String>,
    /// `Resource$Cidr` — an address range stated instead of an endpoint id.
    pub cidr: Option<String>,
    /// `Resource$Region` — where a shared endpoint resource is located.
    pub region: Option<String>,
}

impl StoredAttachmentResource {
    /// One modelled `Resource` as persisted.
    pub fn from_wire(resource: &Resource) -> Self {
        Self {
            endpoint_id: resource.endpoint_id.clone(),
            cidr: resource.cidr.clone(),
            region: resource.region.clone(),
        }
    }

    /// This record as the modelled `Resource`.
    pub fn to_wire(&self) -> Resource {
        Resource {
            endpoint_id: self.endpoint_id.clone(),
            cidr: self.cidr.clone(),
            region: self.region.clone(),
        }
    }
}

/// A cross-account attachment, as persisted.
#[derive(Debug, Clone)]
pub struct StoredAttachment {
    /// `AttachmentArn` — also this record's key in
    /// [`super::GlobalAcceleratorState::cross_account_attachments`].
    pub arn: String,
    /// `Attachment$Name`.
    pub name: String,
    /// `Attachment$Principals`, in the order they were supplied.
    pub principals: Vec<String>,
    /// `Attachment$Resources`, in the order they were supplied.
    pub resources: Vec<StoredAttachmentResource>,
    pub created_time: SystemTime,
    pub last_modified_time: SystemTime,
    /// `Tags`, as key/value pairs in the order they were supplied. An attachment is a
    /// taggable resource of this service, so the set travels with the record even while
    /// this slice serves no tagging call of its own.
    pub tags: Vec<(String, String)>,
}

impl StoredAttachment {
    /// This record as the modelled `Attachment`.
    ///
    /// Every member the shape carries is reported: an attachment has no status and no
    /// deployment of its own, so what a client reads back is the configuration it asked
    /// for beside the ARN this service minted and the two instants of its clock.
    pub fn to_wire(&self) -> Attachment {
        Attachment {
            attachment_arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            principals: Some(self.principals.clone()),
            resources: Some(
                self.resources
                    .iter()
                    .map(StoredAttachmentResource::to_wire)
                    .collect(),
            ),
            created_time: Some(super::to_date_time(self.created_time)),
            last_modified_time: Some(super::to_date_time(self.last_modified_time)),
        }
    }

    /// Apply one update to this record: the name it states, then the principals and resources it
    /// REMOVES, then the ones it ADDS — "add or remove principals or resources"
    /// (`UpdateCrossAccountAttachment`).
    ///
    /// Removals are applied before additions, so a declaration naming one entry in both ends with
    /// it listed. An addition already listed changes nothing (the lists are sets of grants), a
    /// removal of something not listed removes nothing, and an update that would take either list
    /// past its resident bound is refused with that bound's sentence, leaving the record
    /// untouched.
    pub fn apply_update(&mut self, update: AttachmentUpdate, now: SystemTime) -> Result<(), String> {
        let mut principals = self.principals.clone();
        principals.retain(|held| !update.remove_principals.contains(held));
        for principal in update.add_principals {
            if !principals.contains(&principal) {
                principals.push(principal);
            }
        }
        if principals.len() > MAX_PRINCIPALS_PER_ATTACHMENT {
            return Err(attachment_principal_quota_exceeded_message());
        }

        let mut resources = self.resources.clone();
        resources.retain(|held| !update.remove_resources.contains(held));
        for resource in update.add_resources {
            if !resources.contains(&resource) {
                resources.push(resource);
            }
        }
        if resources.len() > MAX_RESOURCES_PER_ATTACHMENT {
            return Err(attachment_resource_quota_exceeded_message());
        }

        if let Some(name) = update.name {
            self.name = name;
        }
        self.principals = principals;
        self.resources = resources;
        self.last_modified_time = now;
        Ok(())
    }
}

/// What one `UpdateCrossAccountAttachment` request states, as [`StoredAttachment::apply_update`]
/// takes it: the members the caller stated, each already defaulted to the empty list where the
/// request omitted it.
#[derive(Debug, Default)]
pub struct AttachmentUpdate {
    /// `Name`, where the request renames the attachment.
    pub name: Option<String>,
    /// `AddPrincipals`.
    pub add_principals: Vec<String>,
    /// `RemovePrincipals`.
    pub remove_principals: Vec<String>,
    /// `AddResources`.
    pub add_resources: Vec<StoredAttachmentResource>,
    /// `RemoveResources`.
    pub remove_resources: Vec<StoredAttachmentResource>,
}
