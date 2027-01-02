// SPDX-License-Identifier: CC0-1.0

//! The storage-virtual-machine slice of this service's state: the SVMs
//! `CreateStorageVirtualMachine` writes on an FSx for NetApp ONTAP file system, and what
//! `DescribeStorageVirtualMachines` reads back.
//!
//! An SVM is a resource of its own — "the globally unique ID of the SVM, assigned by Amazon
//! FSx" (`StorageVirtualMachine$StorageVirtualMachineId`) — so it is minted and stored here
//! rather than folded into the file system's record, and it belongs to the ONTAP file system
//! it was created on: the records go when that file system does, which is also what keeps
//! this store bounded by the live file systems.
//!
//! The SVM is also what the ONTAP policy families are created ON when a create names one
//! ([`super::ontap_policies`]), so those operations resolve the id against THIS map rather
//! than refusing every SVM-scoped create.

use std::collections::BTreeMap;
use std::time::{Instant, SystemTime};

use crate::ops::types::{
    CreateSvmActiveDirectoryConfiguration, SelfManagedActiveDirectoryAttributes,
    StorageVirtualMachine, SvmActiveDirectoryConfiguration,
};

use super::{
    epoch_date_time, fsx_arn, tag_list, within_error_message_length,
    ComAmazonawsFsxAwssimbaapiserviceV20180301State, DescribedRecord, PendingTransition,
    TransitionTarget, ONTAP_FILTER_FILE_SYSTEM_ID,
};

/// The resource type an SVM's `ResourceARN` names, as the `<type>/<id>` half of an FSx ARN
/// (one of [`super::FSX_RESOURCE_TYPES`]).
pub const STORAGE_VIRTUAL_MACHINE_RESOURCE_TYPE: &str = "storage-virtual-machine";

/// `StorageVirtualMachineLifecycle` members this slice uses, from the modelled enum
/// (`smithy_query(query="shape", shape="StorageVirtualMachineLifecycle")`: CREATED |
/// CREATING | DELETING | FAILED | MISCONFIGURED | PENDING), as
/// `StorageVirtualMachine$Lifecycle` documents them: "`CREATING` - Amazon FSx is creating the
/// new SVM", so a create returns while the SVM is still `CREATING`, which is what the clock
/// then owes its way out of.
pub const SVM_LIFECYCLE_CREATING: &str = "CREATING";
/// See [`SVM_LIFECYCLE_CREATING`]. "`CREATED` - The SVM is fully available for use."
pub const SVM_LIFECYCLE_CREATED: &str = "CREATED";
/// See [`SVM_LIFECYCLE_CREATING`]. "`DELETING` - Amazon FSx is deleting an existing SVM."
pub const SVM_LIFECYCLE_DELETING: &str = "DELETING";

/// The `StorageVirtualMachineSubtype` of an SVM a `CreateStorageVirtualMachine` mints, from
/// the modelled enum (`smithy_query(query="shape", shape="StorageVirtualMachineSubtype")`:
/// DEFAULT | DP_DESTINATION | SYNC_DESTINATION | SYNC_SOURCE).
///
/// The other three subtypes describe an SVM that is one END of a replication relationship,
/// which is not what this create makes: a plain SVM of the file system is the `DEFAULT` one.
pub const SVM_SUBTYPE_DEFAULT: &str = "DEFAULT";

/// The modelled `StorageVirtualMachineFilterName`s `DescribeStorageVirtualMachines` selects
/// SVMs by (`smithy_query(query="shape", shape="StorageVirtualMachineFilterName")`:
/// file-system-id).
pub const STORAGE_VIRTUAL_MACHINE_FILTER_NAMES: &[&str] = &[ONTAP_FILTER_FILE_SYSTEM_ID];

/// The largest page `DescribeStorageVirtualMachines` returns, from the modelled
/// `StorageVirtualMachines` list's own `length: max 50`
/// (`smithy_query(query="operation", operation="DescribeStorageVirtualMachines")`).
pub const MAX_STORAGE_VIRTUAL_MACHINES_PER_PAGE: usize = 50;

/// The most SVMs this store holds for ONE file system.
///
/// CHOSEN, not published in the model: the store — which a caller grows one entry per
/// `CreateStorageVirtualMachine` — is bounded at the most ONE page of
/// `DescribeStorageVirtualMachines` can report (the modelled `StorageVirtualMachines` list's
/// own `length max 50`, which is also the most `StorageVirtualMachineIds` can name in one
/// request). The model DOES name this limit class, so a create past it is the modelled
/// `ServiceLimitExceeded` carrying
/// [`SERVICE_LIMIT_STORAGE_VIRTUAL_MACHINES_PER_FILE_SYSTEM`].
pub const MAX_STORAGE_VIRTUAL_MACHINES_PER_FILE_SYSTEM: usize = 50;

/// The modelled `ServiceLimit` value that goes with
/// [`MAX_STORAGE_VIRTUAL_MACHINES_PER_FILE_SYSTEM`]
/// (`smithy_query(query="shape", shape="ServiceLimit")`).
pub const SERVICE_LIMIT_STORAGE_VIRTUAL_MACHINES_PER_FILE_SYSTEM: &str =
    "STORAGE_VIRTUAL_MACHINES_PER_FILE_SYSTEM";

/// One stored SVM. Mirrors the modelled `StorageVirtualMachine` shape so
/// [`StorageVirtualMachineRecord::to_storage_virtual_machine`] is a projection and never a
/// second source of truth.
#[derive(Debug, Clone)]
pub struct StorageVirtualMachineRecord {
    pub storage_virtual_machine_id: String,
    /// The ONTAP file system this SVM was created on; the record is removed with it.
    pub file_system_id: String,
    pub name: String,
    pub lifecycle: String,
    pub subtype: String,
    pub creation_time: SystemTime,
    /// The Active Directory the SVM is joined to, as the create stated it — without the
    /// password, which the service never stores or echoes.
    pub active_directory_configuration: Option<SvmActiveDirectoryConfiguration>,
    /// The security style the create stated for the SVM's root volume, or `None` when it
    /// stated none (the model documents no default for the member).
    pub root_volume_security_style: Option<String>,
    /// The UUID this store derived from
    /// [`StorageVirtualMachineRecord::storage_virtual_machine_id`] ([`super::ontap_uuid`]),
    /// so every read of the SVM reports the same one.
    pub uuid: String,
    pub resource_arn: String,
    pub tags: BTreeMap<String, String>,
    pub pending: Option<PendingTransition>,
}

impl StorageVirtualMachineRecord {
    /// This record as the modelled `StorageVirtualMachine` shape. Every member comes from the
    /// stored record, so a response can never disagree with what a later read sees.
    pub fn to_storage_virtual_machine(&self) -> StorageVirtualMachine {
        StorageVirtualMachine {
            active_directory_configuration: self.active_directory_configuration.clone(),
            creation_time: Some(epoch_date_time(self.creation_time)),
            // `SvmEndpoints` are the server-allocated DNS names and addresses an SVM's
            // iSCSI, management, NFS and SMB services answer on, which this emulator has no
            // network plane to allocate — the same reason the ONTAP file system's own
            // `Endpoints` stay absent (`super::stored_ontap_configuration`). An address
            // nothing answers on is worse than none, so the member stays absent.
            endpoints: None,
            file_system_id: Some(self.file_system_id.clone()),
            lifecycle: Some(self.lifecycle.clone()),
            name: Some(self.name.clone()),
            resource_arn: Some(self.resource_arn.clone()),
            storage_virtual_machine_id: Some(self.storage_virtual_machine_id.clone()),
            subtype: Some(self.subtype.clone()),
            uuid: Some(self.uuid.clone()),
            tags: tag_list(&self.tags),
            // An SVM this slice stores either owes the clock its transition or has completed
            // it, so there is no failure to explain.
            lifecycle_transition_reason: None,
            root_volume_security_style: self.root_volume_security_style.clone(),
        }
    }
}

impl DescribedRecord for StorageVirtualMachineRecord {
    fn filtered_value(&self, filter_name: &str) -> Option<&str> {
        match filter_name {
            ONTAP_FILTER_FILE_SYSTEM_ID => Some(self.file_system_id.as_str()),
            _ => None,
        }
    }
}

impl ComAmazonawsFsxAwssimbaapiserviceV20180301State {
    /// Apply every SVM lifecycle transition the clock has already made due. Called from
    /// [`ComAmazonawsFsxAwssimbaapiserviceV20180301State::settle_due_transitions`], which
    /// every handler runs.
    pub(super) fn settle_due_storage_virtual_machine_transitions(&mut self, now: Instant) {
        let mut removed: Vec<String> = Vec::new();
        for (id, record) in &mut self.storage_virtual_machines {
            let Some(pending) = record.pending else {
                continue;
            };
            if pending.due > now {
                continue;
            }
            match pending.target {
                // "CREATED - The SVM is fully available for use."
                TransitionTarget::Available => {
                    record.lifecycle = SVM_LIFECYCLE_CREATED.to_string();
                    record.pending = None;
                }
                TransitionTarget::Removed => removed.push(id.clone()),
            }
        }
        for id in removed {
            self.storage_virtual_machines.remove(&id);
        }
    }

    /// Store a newly created SVM, refusing once its file system holds
    /// [`MAX_STORAGE_VIRTUAL_MACHINES_PER_FILE_SYSTEM`].
    ///
    /// The ONE write path for a new record, so the bound cannot be bypassed. Replacing a
    /// record that is already stored is not growth, so it is always allowed.
    pub fn insert_storage_virtual_machine(
        &mut self,
        record: StorageVirtualMachineRecord,
    ) -> Result<(), StorageVirtualMachineLimitReached> {
        if self
            .storage_virtual_machines
            .contains_key(&record.storage_virtual_machine_id)
        {
            self.storage_virtual_machines
                .insert(record.storage_virtual_machine_id.clone(), record);
            return Ok(());
        }
        if self.storage_virtual_machine_count_of_file_system(&record.file_system_id)
            >= MAX_STORAGE_VIRTUAL_MACHINES_PER_FILE_SYSTEM
        {
            return Err(StorageVirtualMachineLimitReached);
        }
        self.storage_virtual_machines
            .insert(record.storage_virtual_machine_id.clone(), record);
        Ok(())
    }

    /// How many stored SVMs belong to `file_system_id`.
    pub fn storage_virtual_machine_count_of_file_system(&self, file_system_id: &str) -> usize {
        self.storage_virtual_machines
            .values()
            .filter(|record| record.file_system_id == file_system_id)
            .count()
    }

    /// Remove every SVM of `file_system_id`.
    ///
    /// An SVM belongs to the file system it was created on — AWS deletes the SVMs of an ONTAP
    /// file system with it — so the records go when the file system does.
    pub fn remove_storage_virtual_machines_of_file_system(&mut self, file_system_id: &str) {
        self.storage_virtual_machines
            .retain(|_, record| record.file_system_id != file_system_id);
    }

    /// Mint the next `StorageVirtualMachineId`.
    ///
    /// Shaped to the modelled `StorageVirtualMachineId` pattern `^(svm-[0-9a-f]{17,})$` with
    /// `length 21..21`: `svm-` plus exactly 17 lowercase hex digits, the form AWS documents
    /// as "the globally unique ID of the SVM, assigned by Amazon FSx".
    pub fn mint_storage_virtual_machine_id(&mut self) -> String {
        self.next_storage_virtual_machine_id_counter += 1;
        format!("svm-{:017x}", self.next_storage_virtual_machine_id_counter)
    }
}

/// [`ComAmazonawsFsxAwssimbaapiserviceV20180301State::insert_storage_virtual_machine`]
/// refused the record: the file system already holds
/// [`MAX_STORAGE_VIRTUAL_MACHINES_PER_FILE_SYSTEM`] SVMs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageVirtualMachineLimitReached;

/// The stored `SvmActiveDirectoryConfiguration` for a `CreateSvmActiveDirectoryConfiguration`.
///
/// The self-managed AD *attributes* shape deliberately has no `Password` member, so the
/// secret the caller supplied is never stored or echoed — the same projection the file
/// system's own Windows configuration makes (`super::stored_windows_configuration`).
pub fn stored_svm_active_directory_configuration(
    requested: &CreateSvmActiveDirectoryConfiguration,
) -> SvmActiveDirectoryConfiguration {
    SvmActiveDirectoryConfiguration {
        net_bios_name: Some(requested.net_bios_name.clone()),
        self_managed_active_directory_configuration: requested
            .self_managed_active_directory_configuration
            .as_ref()
            .map(|ad| SelfManagedActiveDirectoryAttributes {
                domain_name: Some(ad.domain_name.clone()),
                organizational_unit_distinguished_name: ad
                    .organizational_unit_distinguished_name
                    .clone(),
                file_system_administrators_group: ad.file_system_administrators_group.clone(),
                user_name: ad.user_name.clone(),
                dns_ips: Some(ad.dns_ips.clone()),
                domain_join_service_account_secret: ad.domain_join_service_account_secret.clone(),
            }),
    }
}

/// The `ServiceLimitExceeded$Message` for a create that would hold more SVMs than
/// [`MAX_STORAGE_VIRTUAL_MACHINES_PER_FILE_SYSTEM`], worded once beside the bound itself.
pub fn storage_virtual_machine_limit_message() -> String {
    within_error_message_length(format!(
        "This file system already has the maximum of \
         {MAX_STORAGE_VIRTUAL_MACHINES_PER_FILE_SYSTEM} storage virtual machines."
    ))
}

/// The `BadRequest$Message` for a `DescribeStorageVirtualMachines` `Filter` whose name this
/// listing does not select by, from the shared wording in
/// [`super::unsupported_filter_name_message_for`] with this listing's own accepted names.
pub fn unsupported_storage_virtual_machine_filter_name_message(filter_name: &str) -> String {
    super::unsupported_filter_name_message_for(
        "DescribeStorageVirtualMachines",
        STORAGE_VIRTUAL_MACHINE_FILTER_NAMES,
        filter_name,
    )
}

/// The pagination scope of one `DescribeStorageVirtualMachines` listing, from the shared
/// [`super::filtered_page_scope`] under this listing's own name.
pub fn storage_virtual_machines_page_scope(
    selected: &[String],
    filters: &[(String, Vec<String>)],
) -> String {
    super::filtered_page_scope("storage-virtual-machines", selected, filters)
}

/// The ARN of a stored SVM, through the one canonical builder ([`super::fsx_arn`]).
pub fn storage_virtual_machine_arn(region: &str, storage_virtual_machine_id: &str) -> String {
    fsx_arn(
        region,
        STORAGE_VIRTUAL_MACHINE_RESOURCE_TYPE,
        storage_virtual_machine_id,
    )
}
