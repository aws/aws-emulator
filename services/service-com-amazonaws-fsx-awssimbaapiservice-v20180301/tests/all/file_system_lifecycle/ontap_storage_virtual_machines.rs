// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FSx for NetApp ONTAP storage-virtual-machine slice, driven over
//! the wire.
//!
//! RULE: a storage virtual machine is a resource of its own, created ON an ONTAP file system
//! this account has: an accepted create persists the SVM in `CREATING` and answers with the
//! stored record, the clock then owes it `CREATED`, and
//! `DescribeStorageVirtualMachines` reports exactly those stored values — the ones its ids
//! name, or every SVM its `Filters` admit — paged at `MaxResults` under a cursor scoped to
//! that selection. An id this store holds nothing for (or that a filter excludes) is
//! `StorageVirtualMachineNotFound` naming it, a file system the account does not have is
//! `FileSystemNotFound`, one of any other type is `UnsupportedOperation`, and the SVMs of a
//! file system go when that file system does.
//!
//! Every case goes through the same front door a client uses, through the helpers in the
//! parent suite: nothing here reaches into the store directly, so a response that is not
//! computed from persisted state cannot pass. The tables span what the rule generalises over
//! — the root-volume security style, whether the request joins an Active Directory, the tags
//! it carries, the number of SVMs and file systems in play, and the file-system type —
//! rather than one recorded request.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::file_system_lifecycle::{
    call, emulator, ok, tag_pairs, with_client_request_token, Emulator, ACCOUNT, REGION,
};
use crate::not_found_messages::error_of;

/// How long a wait below gives a clock-owed transition to be materialised: far longer than
/// the service's own transition span, so what the wait is bounded by is the CONDITION and
/// not how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
/// How long a wait below pauses between two looks.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// The modelled `StorageVirtualMachineLifecycle` values this suite observes
/// (`smithy_query(query="shape", shape="StorageVirtualMachineLifecycle")`: CREATED |
/// CREATING | DELETING | FAILED | MISCONFIGURED | PENDING).
const CREATING: &str = "CREATING";
/// See [`CREATING`].
const CREATED: &str = "CREATED";

/// The only `StorageVirtualMachineSubtype` a plain create mints
/// (`smithy_query(query="shape", shape="StorageVirtualMachineSubtype")`: DEFAULT |
/// DP_DESTINATION | SYNC_DESTINATION | SYNC_SOURCE).
const SUBTYPE_DEFAULT: &str = "DEFAULT";

/// The modelled `StorageVirtualMachineFilterName` this listing selects by
/// (`smithy_query(query="shape", shape="StorageVirtualMachineFilterName")`: file-system-id).
const FILTER_FILE_SYSTEM_ID: &str = "file-system-id";

/// An SVM id satisfying the modelled `StorageVirtualMachineId` (`length 21..21`,
/// `^(svm-[0-9a-f]{17,})$`) that no create below mints: the shortest legal payload.
const ABSENT_SVM: &str = "svm-0123456789abcdef0";
/// A second one, differing only in its hex payload, so the refusal is about the id and not
/// about its shape.
const OTHER_ABSENT_SVM: &str = "svm-ffffffffffffffff0";

/// A password satisfying the modelled `AdminPassword` (`length 8..50`). It is a SECRET: no
/// response may carry it, which every case below checks.
const SVM_ADMIN_PASSWORD: &str = "ontap-admin-0";

/// Create an ONTAP file system and answer its `FileSystemId`.
///
/// A storage virtual machine is an ONTAP construct, so every accepted case below is created
/// on one of these. The file system is minted through the service's own front door, so the
/// id an SVM is created on is one this emulator really holds.
async fn ontap_file_system(router: &Emulator) -> String {
    let created = ok(
        router,
        "CreateFileSystem",
        &with_client_request_token(&json!({
            "FileSystemType": "ONTAP",
            "StorageCapacity": 1200,
            "StorageType": "SSD",
            "SubnetIds": [router.subnet_a(), router.subnet_b()],
        })),
    )
    .await;
    created["FileSystem"]["FileSystemId"]
        .as_str()
        .expect("CreateFileSystem must answer a FileSystemId")
        .to_string()
}

/// Create one SVM on `file_system_id` and answer the `StorageVirtualMachine` it reported.
async fn create_svm(router: &MultiServiceRouter, file_system_id: &str, name: &str) -> Value {
    ok(
        router,
        "CreateStorageVirtualMachine",
        &with_client_request_token(&json!({
            "FileSystemId": file_system_id,
            "Name": name,
        })),
    )
    .await["StorageVirtualMachine"]
        .clone()
}

/// The `StorageVirtualMachineId` of a created SVM.
fn svm_id(storage_virtual_machine: &Value) -> String {
    storage_virtual_machine["StorageVirtualMachineId"]
        .as_str()
        .expect("a created SVM carries its StorageVirtualMachineId")
        .to_string()
}

/// Every SVM this store holds, as an unfiltered `DescribeStorageVirtualMachines` reports
/// them.
async fn described_svms(router: &MultiServiceRouter, body: &Value) -> Vec<Value> {
    ok(router, "DescribeStorageVirtualMachines", body)
        .await
        .get("StorageVirtualMachines")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The ids an unfiltered listing reports, in the order it reports them.
async fn described_ids(router: &MultiServiceRouter, body: &Value) -> Vec<String> {
    described_svms(router, body)
        .await
        .iter()
        .map(svm_id)
        .collect()
}

/// The stored SVM with this id, as the listing that names it reports it, or `None` when the
/// store holds none.
async fn described_svm(router: &MultiServiceRouter, storage_virtual_machine_id: &str) -> Option<Value> {
    described_svms(router, &json!({}))
        .await
        .into_iter()
        .find(|svm| svm["StorageVirtualMachineId"] == json!(storage_virtual_machine_id))
}

/// Look again until the SVM's `Lifecycle` is `expected`, or [`SETTLE_DEADLINE`] passes.
///
/// A transition this service owes the clock is never slept for: the condition is polled, so
/// the case is bounded by what the store reports and not by how fast the host runs.
async fn await_lifecycle(router: &MultiServiceRouter, storage_virtual_machine_id: &str, expected: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = described_svm(router, storage_virtual_machine_id)
            .await
            .map(|svm| svm["Lifecycle"].clone());
        if reported == Some(json!(expected)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "svm {storage_virtual_machine_id}: expected Lifecycle {expected}, got {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Look again until the store holds no SVM with this id, or [`SETTLE_DEADLINE`] passes.
async fn await_removed(router: &MultiServiceRouter, storage_virtual_machine_id: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = described_svm(router, storage_virtual_machine_id).await;
        if reported.is_none() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "svm {storage_virtual_machine_id}: expected the record to go with its file \
             system, still got {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Whether `id` matches the modelled `StorageVirtualMachineId` pattern
/// `^(svm-[0-9a-f]{17,})$` with `length 21..21`.
fn is_well_formed_svm_id(id: &str) -> bool {
    id.len() == 21
        && id.strip_prefix("svm-").is_some_and(|hex| {
            hex.len() == 17
                && hex
                    .chars()
                    .all(|digit| digit.is_ascii_hexdigit() && !digit.is_uppercase())
        })
}

/// Whether `uuid` is a hyphenated UUID, as the modelled `UUID` (`length 0..36`) carries it:
/// lowercase hex in `8-4-4-4-12` groups.
fn is_hyphenated_uuid(uuid: &str) -> bool {
    let groups: Vec<&str> = uuid.split('-').collect();
    groups.len() == 5
        && groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|group| group.chars().all(|digit| digit.is_ascii_hexdigit()))
}

/// One row of the create table: the SVM's name, the root-volume security style the request
/// states (if any), the Active Directory configuration it joins (if any), and its tags.
type CreateCase<'row> = (
    &'row str,
    Option<&'row str>,
    Option<Value>,
    &'row [(&'row str, &'row str)],
);

/// The Active Directory configuration a case joins: the NetBIOS name alone, or one with the
/// self-managed directory's own attributes. Shapes from
/// `smithy_query(query="shape", shape="CreateSvmActiveDirectoryConfiguration,SelfManagedActiveDirectoryConfiguration")`.
fn net_bios_only() -> Value {
    json!({ "NetBiosName": "svm-nb" })
}

/// See [`net_bios_only`].
fn self_managed_directory() -> Value {
    json!({
        "NetBiosName": "svm-joined",
        "SelfManagedActiveDirectoryConfiguration": {
            "DomainName": "corp.example.com",
            "UserName": "Admin",
            "Password": SVM_ADMIN_PASSWORD,
            "DnsIps": ["10.0.0.10", "10.0.0.11"],
            "OrganizationalUnitDistinguishedName": "OU=FSx,DC=corp,DC=example,DC=com",
            "FileSystemAdministratorsGroup": "FsxAdmins",
        },
    })
}

/// RULE: a created SVM is persisted against the ONTAP file system it was created on, the
/// response is that stored record, and `DescribeStorageVirtualMachines` reports the very same
/// values — whatever security style, directory configuration and tags the request carried.
/// The secrets the request may carry are never reported back.
#[tokio::test]
async fn a_created_svm_is_persisted_and_described_from_the_stored_record() {
    let router = emulator().await;
    let file_system_id = ontap_file_system(&router).await;

    // The rows differ along what the rule generalises over: the documented security styles
    // (`StorageVirtualMachineRootVolumeSecurityStyle`: UNIX | NTFS | MIXED) and none at all,
    // whether the SVM joins a directory and with how much of one, and whether it carries
    // tags.
    let cases: &[CreateCase] = &[
        ("plain", None, None, &[]),
        ("unix-styled", Some("UNIX"), None, &[("team", "storage")]),
        ("ntfs-styled", Some("NTFS"), Some(net_bios_only()), &[]),
        (
            "mixed-styled",
            Some("MIXED"),
            Some(self_managed_directory()),
            &[("team", "storage"), ("tier", "gold")],
        ),
    ];

    for case in cases {
        let (name, security_style, directory, tags) = case;
        let mut body = json!({
            "FileSystemId": file_system_id,
            "Name": name,
            "SvmAdminPassword": SVM_ADMIN_PASSWORD,
        });
        if let Some(style) = security_style {
            body["RootVolumeSecurityStyle"] = json!(style);
        }
        if let Some(configuration) = directory {
            body["ActiveDirectoryConfiguration"] = configuration.clone();
        }
        if !tags.is_empty() {
            body["Tags"] = Value::Array(
                tags.iter()
                    .map(|(key, value)| json!({ "Key": key, "Value": value }))
                    .collect(),
            );
        }

        let created = ok(
            &router,
            "CreateStorageVirtualMachine",
            &with_client_request_token(&body),
        )
        .await["StorageVirtualMachine"]
            .clone();
        let id = svm_id(&created);

        assert!(
            is_well_formed_svm_id(&id),
            "case {case:?}: expected a minted StorageVirtualMachineId, got {id:?}"
        );
        assert_eq!(
            created["FileSystemId"],
            json!(file_system_id),
            "case {case:?}: expected the SVM on {file_system_id}, got {:?}",
            created["FileSystemId"]
        );
        assert_eq!(
            created["Lifecycle"],
            json!(CREATING),
            "case {case:?}: a create returns while the SVM is still {CREATING}, got {:?}",
            created["Lifecycle"]
        );
        assert_eq!(
            created["Subtype"],
            json!(SUBTYPE_DEFAULT),
            "case {case:?}: expected Subtype {SUBTYPE_DEFAULT}, got {:?}",
            created["Subtype"]
        );
        assert_eq!(
            created["Name"],
            json!(name),
            "case {case:?}: expected Name {name:?}, got {:?}",
            created["Name"]
        );
        assert_eq!(
            created["ResourceARN"],
            json!(format!(
                "arn:aws:fsx:{REGION}:{ACCOUNT}:storage-virtual-machine/{id}"
            )),
            "case {case:?}: expected the SVM's own ARN, got {:?}",
            created["ResourceARN"]
        );
        assert!(
            created["UUID"]
                .as_str()
                .is_some_and(is_hyphenated_uuid),
            "case {case:?}: expected a hyphenated UUID, got {:?}",
            created["UUID"]
        );
        assert_eq!(
            created["RootVolumeSecurityStyle"],
            security_style.map_or(Value::Null, |style| json!(style)),
            "case {case:?}: expected the stated RootVolumeSecurityStyle, got {:?}",
            created["RootVolumeSecurityStyle"]
        );
        assert_eq!(
            created["ActiveDirectoryConfiguration"]["NetBiosName"],
            directory
                .as_ref()
                .map_or(Value::Null, |configuration| configuration["NetBiosName"]
                    .clone()),
            "case {case:?}: expected the stated NetBiosName, got {:?}",
            created["ActiveDirectoryConfiguration"]
        );
        assert_eq!(
            tag_pairs(created.get("Tags")),
            tags.iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect::<Vec<(String, String)>>(),
            "case {case:?}: expected the stated tags, got {:?}",
            created["Tags"]
        );
        assert!(
            !created.to_string().contains(SVM_ADMIN_PASSWORD),
            "case {case:?}: no response may carry the password, got {created}"
        );

        // The READ BACK: every member of the stored record is what the create answered with.
        let described = described_svm(&router, &id)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: DescribeStorageVirtualMachines must report {id}"));
        for member in [
            "StorageVirtualMachineId",
            "FileSystemId",
            "Name",
            "Subtype",
            "ResourceARN",
            "UUID",
            "CreationTime",
            "RootVolumeSecurityStyle",
            "ActiveDirectoryConfiguration",
            "Tags",
        ] {
            assert_eq!(
                described[member], created[member],
                "case {case:?}: member {member} must be read back as stored, got {:?} after \
                 {:?}",
                described[member], created[member]
            );
        }
        assert!(
            !described.to_string().contains(SVM_ADMIN_PASSWORD),
            "case {case:?}: no read may carry the password, got {described}"
        );

        // The clock owes the SVM its way out of `CREATING`.
        await_lifecycle(&router, &id, CREATED).await;
    }
}

/// RULE: `DescribeStorageVirtualMachines` reports the SVMs its ids name and the ones its
/// `Filters` admit TOGETHER, paged at `MaxResults` under a cursor scoped to that selection; a
/// `Filter` it cannot read as a selection is `BadRequest`, and so is a cursor minted for
/// another selection.
#[tokio::test]
async fn the_listing_selects_by_ids_and_filters_and_pages_its_selection() {
    let router = emulator().await;
    let first_file_system = ontap_file_system(&router).await;
    let second_file_system = ontap_file_system(&router).await;

    let mut of_first: Vec<String> = Vec::new();
    for name in ["one", "two", "three"] {
        of_first.push(svm_id(
            &create_svm(&router, &first_file_system, name).await,
        ));
    }
    let of_second = svm_id(&create_svm(&router, &second_file_system, "four").await);
    let mut every: Vec<String> = of_first.clone();
    every.push(of_second.clone());
    every.sort();

    // (request, the ids it must report) — the rows differ along which half of the request
    // selects: nothing, the ids, the filter, or both.
    let mut by_ids = of_first.clone();
    by_ids.sort();
    let cases: Vec<(Value, Vec<String>)> = vec![
        (json!({}), every.clone()),
        (
            json!({ "StorageVirtualMachineIds": [of_first[0].clone(), of_first[2].clone()] }),
            {
                let mut selected = vec![of_first[0].clone(), of_first[2].clone()];
                selected.sort();
                selected
            },
        ),
        (
            json!({
                "Filters": [{ "Name": FILTER_FILE_SYSTEM_ID, "Values": [first_file_system.clone()] }]
            }),
            by_ids.clone(),
        ),
        (
            json!({
                "StorageVirtualMachineIds": [of_first[1].clone()],
                "Filters": [{ "Name": FILTER_FILE_SYSTEM_ID, "Values": [first_file_system.clone()] }],
            }),
            vec![of_first[1].clone()],
        ),
        (
            json!({
                "Filters": [{
                    "Name": FILTER_FILE_SYSTEM_ID,
                    "Values": [first_file_system.clone(), second_file_system.clone()],
                }]
            }),
            every.clone(),
        ),
    ];
    for (request, expected) in &cases {
        let reported = described_ids(&router, request).await;
        assert_eq!(
            &reported, expected,
            "case {request}: expected {expected:?}, got {reported:?}"
        );
    }

    // One page at a time over the same selection, walking the cursor to the end: the pages
    // join up to exactly the selection, with no id reported twice.
    let mut walked: Vec<String> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut request = json!({ "MaxResults": 2 });
        if let Some(token) = &next_token {
            request["NextToken"] = json!(token);
        }
        let page = ok(&router, "DescribeStorageVirtualMachines", &request).await;
        walked.extend(
            page["StorageVirtualMachines"]
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .map(svm_id),
        );
        next_token = page["NextToken"].as_str().map(str::to_string);
        if next_token.is_none() {
            break;
        }
        assert!(
            walked.len() <= every.len(),
            "paging must end: walked {walked:?} over a store of {every:?}"
        );
    }
    assert_eq!(
        walked, every,
        "paging at MaxResults=2 must report the whole selection once, got {walked:?}"
    );

    // A cursor minted for one selection means nothing over another.
    let first_page = ok(
        &router,
        "DescribeStorageVirtualMachines",
        &json!({ "MaxResults": 1 }),
    )
    .await;
    let cursor = first_page["NextToken"]
        .as_str()
        .expect("a store larger than one page must answer a NextToken")
        .to_string();
    let (status, code, _message) = error_of(
        &router,
        "DescribeStorageVirtualMachines",
        &json!({
            "MaxResults": 1,
            "NextToken": cursor,
            "Filters": [{ "Name": FILTER_FILE_SYSTEM_ID, "Values": [first_file_system.clone()] }],
        }),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "BadRequest"),
        "case cursor of another selection: expected 400 BadRequest, got {status} {code}"
    );

    // A filter name outside the modelled `StorageVirtualMachineFilterName` enum is refused
    // by the constraint layer in front of the handler, and one the request leaves unnamed
    // reaches the handler, which cannot read it as a selection either. Both are the modelled
    // `BadRequest`, and the handler's own refusal names the filter names this listing
    // accepts.
    for unsupported in ["storage-virtual-machine-id", "volume-id", "backup-type"] {
        let (status, code, _message) = error_of(
            &router,
            "DescribeStorageVirtualMachines",
            &json!({ "Filters": [{ "Name": unsupported, "Values": ["anything"] }] }),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "BadRequest"),
            "case filter {unsupported}: expected 400 BadRequest, got {status} {code}"
        );
    }
    let (status, code, message) = error_of(
        &router,
        "DescribeStorageVirtualMachines",
        &json!({ "Filters": [{ "Values": [first_file_system.clone()] }] }),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "BadRequest"),
        "case filter without a Name: expected 400 BadRequest, got {status} {code}"
    );
    assert!(
        message.contains(FILTER_FILE_SYSTEM_ID),
        "case filter without a Name: the refusal must name the supported filter names, got \
         {message:?}"
    );
}

/// RULE: an id this store holds nothing for — or one a filter excludes — is
/// `StorageVirtualMachineNotFound`, whose `Message` names the id the request asked about.
#[tokio::test]
async fn describing_an_svm_this_store_does_not_hold_names_it() {
    let router = emulator().await;
    let first_file_system = ontap_file_system(&router).await;
    let second_file_system = ontap_file_system(&router).await;
    let stored = svm_id(&create_svm(&router, &first_file_system, "stored").await);

    // (request, the id the Message must name) — the rows differ along how the id fails to be
    // reportable: absent alone, absent beside a stored one, and stored but excluded by the
    // filter the same request carries.
    let cases: Vec<(Value, String)> = vec![
        (
            json!({ "StorageVirtualMachineIds": [ABSENT_SVM] }),
            ABSENT_SVM.to_string(),
        ),
        (
            json!({ "StorageVirtualMachineIds": [OTHER_ABSENT_SVM] }),
            OTHER_ABSENT_SVM.to_string(),
        ),
        (
            json!({ "StorageVirtualMachineIds": [stored.clone(), ABSENT_SVM] }),
            ABSENT_SVM.to_string(),
        ),
        (
            json!({
                "StorageVirtualMachineIds": [stored.clone()],
                "Filters": [{ "Name": FILTER_FILE_SYSTEM_ID, "Values": [second_file_system.clone()] }],
            }),
            stored.clone(),
        ),
    ];
    for (request, missing) in &cases {
        let (status, code, message) =
            error_of(&router, "DescribeStorageVirtualMachines", request).await;
        let expected = format!("Storage virtual machine '{missing}' does not exist.");
        assert_eq!(
            (status, code.as_str()),
            (400, "StorageVirtualMachineNotFound"),
            "case {request}: expected 400 StorageVirtualMachineNotFound, got {status} {code}"
        );
        assert_eq!(
            message, expected,
            "case {request}: expected Message {expected:?}, got {message:?}"
        );
    }

    // A filter VALUE is a selector and not an assertion: one matching no stored SVM leaves
    // the page empty rather than refusing the request.
    let reported = described_ids(
        &router,
        &json!({
            "Filters": [{ "Name": FILTER_FILE_SYSTEM_ID, "Values": [second_file_system] }]
        }),
    )
    .await;
    assert!(
        reported.is_empty(),
        "case filter matching nothing: expected an empty page, got {reported:?}"
    );
}

/// RULE: an SVM is created on an ONTAP file system THIS ACCOUNT HAS — one it does not have is
/// `FileSystemNotFound`, one of any other type is `UnsupportedOperation` — and nothing is
/// stored for a refused create.
#[tokio::test]
async fn a_create_is_refused_for_a_file_system_that_cannot_hold_an_svm() {
    let router = emulator().await;

    for absent in ["fs-00000000deadbeef", "fs-0123456789abcdef0"] {
        let (status, code, message) = error_of(
            &router,
            "CreateStorageVirtualMachine",
            &with_client_request_token(&json!({ "FileSystemId": absent, "Name": "orphan" })),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "FileSystemNotFound"),
            "case absent {absent}: expected 400 FileSystemNotFound, got {status} {code}"
        );
        assert_eq!(
            message,
            format!("File system '{absent}' does not exist."),
            "case absent {absent}: the refusal must name the file system, got {message:?}"
        );
    }

    // The rows are the other file-system types the model declares
    // (`smithy_query(query="shape", shape="FileSystemType")`: WINDOWS | LUSTRE | ONTAP |
    // OPENZFS), each created through this service's own front door.
    let others: &[(&str, Value)] = &[
        ("WINDOWS", json!({ "ThroughputCapacity": 8 })),
        (
            "LUSTRE",
            json!({ "DeploymentType": "PERSISTENT_2", "PerUnitStorageThroughput": 125 }),
        ),
        (
            "OPENZFS",
            json!({ "DeploymentType": "SINGLE_AZ_1", "ThroughputCapacity": 64 }),
        ),
    ];
    for (file_system_type, configuration) in others {
        let mut body = json!({
            "FileSystemType": file_system_type,
            "StorageCapacity": 1200,
            "SubnetIds": [router.subnet_a()],
        });
        match *file_system_type {
            "WINDOWS" => body["WindowsConfiguration"] = configuration.clone(),
            "LUSTRE" => body["LustreConfiguration"] = configuration.clone(),
            _ => body["OpenZFSConfiguration"] = configuration.clone(),
        }
        let created = ok(&router, "CreateFileSystem", &with_client_request_token(&body)).await;
        let other_file_system = created["FileSystem"]["FileSystemId"]
            .as_str()
            .expect("CreateFileSystem must answer a FileSystemId")
            .to_string();

        let (status, code, message) = error_of(
            &router,
            "CreateStorageVirtualMachine",
            &with_client_request_token(
                &json!({ "FileSystemId": other_file_system, "Name": "wrong-type" }),
            ),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "UnsupportedOperation"),
            "case {file_system_type}: expected 400 UnsupportedOperation, got {status} {code}"
        );
        assert!(
            message.contains(file_system_type),
            "case {file_system_type}: the refusal must name the type that cannot hold an SVM, \
             got {message:?}"
        );
    }

    // Nothing was stored for any refused create.
    let reported = described_ids(&router, &json!({})).await;
    assert!(
        reported.is_empty(),
        "a refused create must store no SVM, got {reported:?}"
    );
}

/// RULE: an SVM belongs to the file system it was created on — the records go when that file
/// system does — and one `ClientRequestToken` mints one SVM: a replay answers with the SVM
/// that token created, and the same token with different parameters is
/// `IncompatibleParameterError`.
#[tokio::test]
async fn an_svm_belongs_to_its_file_system_and_one_token_mints_one_svm() {
    let router = emulator().await;
    let file_system_id = ontap_file_system(&router).await;

    let request = json!({
        "FileSystemId": file_system_id,
        "Name": "replayed",
        "ClientRequestToken": "svm-token-1",
    });
    let first = ok(&router, "CreateStorageVirtualMachine", &request).await;
    let replayed = ok(&router, "CreateStorageVirtualMachine", &request).await;
    assert_eq!(
        svm_id(&replayed["StorageVirtualMachine"]),
        svm_id(&first["StorageVirtualMachine"]),
        "a replayed token must answer the SVM it created, got {replayed}"
    );
    assert_eq!(
        described_ids(&router, &json!({})).await.len(),
        1,
        "a replayed token must mint no second SVM"
    );

    let mut changed = request.clone();
    changed["Name"] = json!("something-else");
    let (status, code, _message) =
        error_of(&router, "CreateStorageVirtualMachine", &changed).await;
    assert_eq!(
        (status, code.as_str()),
        (400, "IncompatibleParameterError"),
        "case same token, different Name: expected 400 IncompatibleParameterError, got \
         {status} {code}"
    );

    // The SVMs of a file system go when the file system does.
    let kept_file_system = ontap_file_system(&router).await;
    let kept = svm_id(&create_svm(&router, &kept_file_system, "kept").await);
    let doomed = svm_id(&first["StorageVirtualMachine"]);
    ok(
        &router,
        "DeleteFileSystem",
        &with_client_request_token(&json!({ "FileSystemId": file_system_id })),
    )
    .await;
    await_removed(&router, &doomed).await;
    assert!(
        described_svm(&router, &kept).await.is_some(),
        "the SVM of another file system must stay, got none for {kept}"
    );
}

/// RULE: a resource created ON an SVM resolves that id against the SVMs this account has —
/// the ONTAP policy creates report the SVM's own file system and the `SVM` scope for a stored
/// one, and `StorageVirtualMachineNotFound` for an id the store holds nothing for.
#[tokio::test]
async fn a_policy_created_on_a_stored_svm_belongs_to_that_svms_file_system() {
    let router = emulator().await;
    let file_system_id = ontap_file_system(&router).await;
    let stored = svm_id(&create_svm(&router, &file_system_id, "policy-host").await);

    // (create operation, the request members that operation needs, the member the created
    // policy is read back under) — both policy families are created the same way on an SVM.
    let cases: &[(&str, Value, &str)] = &[
        (
            "CreateSnapmirrorPolicy",
            json!({ "Name": "policy-on-svm" }),
            "SnapmirrorPolicy",
        ),
        (
            "CreateSnapshotPolicy",
            json!({ "Name": "policy-on-svm", "Schedules": [{ "Name": "daily", "Count": 7 }] }),
            "SnapshotPolicy",
        ),
    ];
    for (operation, members, reported_under) in cases {
        let mut body = members.clone();
        body["StorageVirtualMachineId"] = json!(stored);
        let created = ok(&router, operation, &with_client_request_token(&body)).await;
        let policy = &created[*reported_under];
        assert_eq!(
            policy["StorageVirtualMachineId"],
            json!(stored),
            "case {operation}: expected the policy on {stored}, got {policy}"
        );
        assert_eq!(
            policy["FileSystemId"],
            json!(file_system_id),
            "case {operation}: expected the SVM's own file system, got {policy}"
        );
        assert_eq!(
            policy["Scope"],
            json!("SVM"),
            "case {operation}: a policy created on an SVM has the SVM scope, got {policy}"
        );

        // An SVM this store holds nothing for is still refused, by the same lookup.
        let mut absent_body = members.clone();
        absent_body["StorageVirtualMachineId"] = json!(ABSENT_SVM);
        let (status, code, message) =
            error_of(&router, operation, &with_client_request_token(&absent_body)).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "StorageVirtualMachineNotFound"),
            "case {operation} on an absent SVM: expected 400 StorageVirtualMachineNotFound, \
             got {status} {code}"
        );
        assert_eq!(
            message,
            format!("Storage virtual machine '{ABSENT_SVM}' does not exist."),
            "case {operation} on an absent SVM: the refusal must name the id, got {message:?}"
        );
    }

    // The SVM itself is unchanged by what was created on it: reading it back still reports
    // the stored record.
    let (status, _body) = call(
        &router,
        "DescribeStorageVirtualMachines",
        &json!({ "StorageVirtualMachineIds": [stored.clone()] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the SVM must still be reportable after a policy was created on it"
    );
}
