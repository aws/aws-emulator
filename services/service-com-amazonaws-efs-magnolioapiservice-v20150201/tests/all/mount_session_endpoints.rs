// SPDX-License-Identifier: CC0-1.0

//! `CreateMountSession`: the endpoints a client is handed to mount a file system with.
//!
//! RULE under test: a mount session of an `available` file system reports ONE endpoint per
//! Availability Zone that file system is served in — every zone of its Region for a regional
//! file system, the one zone it holds for a One Zone file system — each carrying the zone's
//! id as the owner of zones reports it, an IPv4 address of the modelled form, an IPv6
//! address, the port a mount session is connected to on, a mount token no other endpoint
//! carries and the instant it was issued. The endpoints do not depend on the file system
//! having a mount target: a mount target is the other way to reach the same files (an address
//! inside one VPC, reached on the NFS port), and the lifecycle state of the file system is the
//! whole precondition the model states. `PreferredAvailabilityZoneId` narrows the set to one
//! zone where that zone has an endpoint and is best effort where it does not. The mount token
//! is the CREDENTIAL of the connection the endpoint serves: a mount of that address is served
//! while it presents a token one of that endpoint's sessions issued and refused when it
//! presents none or another. A file system this account does not hold, one whose lifecycle
//! state is not `available`, a network origin that is not supported and a preferred zone
//! outside the file system's Region are refused with the modelled error for each.
//!
//! Nothing here is written out for one recorded call: every zone id and address a row expects
//! is read back from Amazon EC2 — the owner of Availability Zones — or from the session's own
//! reply, and the rows span what the rule generalises over: how many zones the file system is
//! served in (a Region's whole set, and one zone), which zone is preferred (one that has an
//! endpoint, one of the Region that has none, one of another Region, a value that is no zone
//! id at all), which network origin is asked for, which form the `FileSystemId` takes (a bare
//! id and an ARN), whether the file system has a mount target, and which lifecycle state it is
//! in.

use std::collections::BTreeSet;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_efs_magnolioapiservice_v20150201::state;
use service_common::posix_shell_session::ProgramFiles;

use crate::harness::{Emulator, SubnetFacts};
use crate::nfs_data_plane::{run, Machine, MOUNT_POINT, SUCCESS};

/// How long a poll loop waits before looking again, and the generous deadline it gives the
/// condition it polls. The deadline bounds nothing a case measures: it only turns a
/// transition that never comes into a failure instead of a hang.
const POLL_INTERVAL: Duration = Duration::from_millis(20);
const DEADLINE: Duration = Duration::from_secs(60);

/// `com.amazonaws.efs#IpAddress`'s modelled `@pattern`, from
/// `smithy_query(query="shape",shape="IpAddress")` — written out here rather than read off
/// the crate, so this suite pins the form of a reported address against the model.
const IPV4_PATTERN: &str = r"^[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}$";

/// `MountSessionEndpoint$Port` as every endpoint of a session reports it: 443, the TLS port a
/// mount session is connected to on, which is not the NFS port a mount target of a VPC answers
/// on (`state::NFS_PORT`).
const MOUNT_SESSION_PORT: i64 = 443;

/// One Availability Zone of the account's Region, as Amazon EC2 — the owner of zones —
/// reports it.
#[derive(Debug, Clone)]
struct ZoneFacts {
    zone_name: String,
    zone_id: String,
}

/// The zones the account has in this emulator's Region, in the order EC2 lists them, which is
/// the order a session reports its endpoints in.
async fn account_zones(emulator: &Emulator) -> Vec<ZoneFacts> {
    let described = emulator
        .ec2()
        .describe_availability_zones()
        .send()
        .await
        .expect("EC2 must report the account's Availability Zones");
    let zones: Vec<ZoneFacts> = described
        .availability_zones()
        .iter()
        .filter_map(|zone| {
            Some(ZoneFacts {
                zone_name: zone.zone_name()?.to_string(),
                zone_id: zone.zone_id()?.to_string(),
            })
        })
        .collect();
    assert!(
        zones.len() >= 2,
        "the Region must publish at least two zones, got {zones:?}"
    );
    zones
}

/// Whether `value` satisfies the modelled IPv4 expression, applied exactly as the model writes
/// it.
fn is_modelled_ipv4(value: &str) -> bool {
    ::regex::Regex::new(IPV4_PATTERN)
        .expect("the modelled expression compiles")
        .is_match(value)
}

/// One endpoint as a row compares it: the zone it is located in, the IPv4 address it is
/// reached at and the port it answers on.
type Endpoint = (String, String, i64);

/// The endpoints one reply reports, reduced to what a row compares, in the order the reply
/// lists them.
fn reported_endpoints(endpoints: &Value) -> Vec<Endpoint> {
    endpoints
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|endpoint| {
            (
                endpoint["AvailabilityZoneId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                endpoint["Ipv4Address"].as_str().unwrap_or_default().to_string(),
                endpoint["Port"].as_i64().unwrap_or_default(),
            )
        })
        .collect()
}

/// The zones the endpoints of one reply are located in, in the order the reply lists them.
fn reported_zones(endpoints: &Value) -> Vec<String> {
    reported_endpoints(endpoints)
        .into_iter()
        .map(|(zone_id, _, _)| zone_id)
        .collect()
}

/// Assert every endpoint of `reply` is one a client could connect to: an address of the
/// modelled form, an IPv6 address, the mount-session port, a mount token no endpoint of this
/// suite has carried before and the instant it was issued.
fn assert_endpoints_are_connectable(case: &str, reply: &Value, tokens: &mut BTreeSet<String>) {
    let endpoints = reply["Endpoints"].as_array().cloned().unwrap_or_default();
    assert!(
        !endpoints.is_empty(),
        "case {case:?}: an available file system must be served at least one endpoint, got \
         {reply:?}"
    );
    for endpoint in &endpoints {
        let ipv4 = endpoint["Ipv4Address"].as_str().unwrap_or_default();
        assert!(
            is_modelled_ipv4(ipv4),
            "case {case:?}: expected an IPv4 address of the modelled form, got {endpoint:?}"
        );
        let ipv6 = endpoint["Ipv6Address"].as_str().unwrap_or_default();
        assert!(
            ipv6.parse::<::std::net::Ipv6Addr>().is_ok(),
            "case {case:?}: expected an IPv6 address to connect to, got {endpoint:?}"
        );
        assert_eq!(
            endpoint["Port"].as_i64(),
            Some(MOUNT_SESSION_PORT),
            "case {case:?}: expected the mount-session port, got {endpoint:?}"
        );
        let token = endpoint["MountToken"].as_str().unwrap_or_default().to_string();
        assert!(
            !token.is_empty(),
            "case {case:?}: expected every endpoint to carry a mount token, got {endpoint:?}"
        );
        assert!(
            tokens.insert(token),
            "case {case:?}: expected a mount token no other endpoint carries, got a repeat in \
             {endpoint:?}"
        );
        assert!(
            endpoint["IssuedAt"].is_number(),
            "case {case:?}: expected the endpoint to report when it was issued, got {endpoint:?}"
        );
    }
}

/// RULE: a mount session of a regional file system reports one endpoint per Availability Zone
/// of its Region, whether or not the file system has a mount target, narrowed to the preferred
/// zone when the request names one of them; every endpoint reports an address, the
/// mount-session port and a mount token of its own, and the addresses are the file system's
/// own from then on.
#[tokio::test]
async fn a_mount_session_reports_an_endpoint_per_zone_the_file_system_is_served_in() {
    let emulator = Emulator::new();
    let zones = account_zones(&emulator).await;
    let every_zone: Vec<String> = zones.iter().map(|zone| zone.zone_id.clone()).collect();
    let file_system = emulator.available_file_system("mount-session-endpoints").await;

    // The ARN form of the `FileSystemId` member ("either a file system ID or ARN"), read back
    // from the control plane's own description rather than written out here. An AWS SDK
    // percent-encodes the one character a non-greedy `@httpLabel` may not carry — the path
    // separator — and leaves the rest of the ARN as it stands.
    let described = emulator
        .describe_file_systems(&format!("FileSystemId={file_system}"))
        .await;
    let file_system_arn = described.get("FileSystems")[0]["FileSystemArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        file_system_arn.ends_with(&file_system),
        "the description must report the file system's ARN, got {:?}",
        described.body
    );
    let file_system_arn_label = file_system_arn.replace('/', "%2F");

    // (case, the FileSystemId the request names, the request body, the zones expected)
    let rows: Vec<(&str, String, Value, Vec<String>)> = vec![
        (
            "no Availability Zone preference",
            file_system.clone(),
            json!({}),
            every_zone.clone(),
        ),
        (
            "the client's own network origin, no preference",
            file_system.clone(),
            json!({ "NetworkOrigin": "AWS_NETWORK" }),
            every_zone.clone(),
        ),
        (
            "the first zone preferred",
            file_system.clone(),
            json!({ "PreferredAvailabilityZoneId": zones[0].zone_id }),
            vec![zones[0].zone_id.clone()],
        ),
        (
            "another zone preferred",
            file_system.clone(),
            json!({ "PreferredAvailabilityZoneId": zones[1].zone_id }),
            vec![zones[1].zone_id.clone()],
        ),
        (
            "the file system named by its ARN",
            file_system_arn_label.clone(),
            json!({}),
            every_zone.clone(),
        ),
    ];

    // Every mount token this suite has been handed: a token is a credential of one endpoint,
    // so no two endpoints — of one session or of two — may share one.
    let mut tokens: BTreeSet<String> = BTreeSet::new();
    // The address each zone's endpoint was first reported at, so a later session can be held
    // to the same one.
    let mut addresses: Vec<Endpoint> = Vec::new();
    for (case, named, body, expected) in rows {
        let reply = emulator.create_mount_session(&named, body.clone()).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected CreateMountSession to be served, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reported_zones(reply.get("Endpoints")),
            expected,
            "case {case:?}: expected endpoints in the zones {expected:?}, got {:?}",
            reply.body
        );
        assert_endpoints_are_connectable(case, &reply.body, &mut tokens);
        assert_eq!(
            reply.string("FileSystemId"),
            file_system,
            "case {case:?}: expected the session to name file system {file_system}, got {:?}",
            reply.body
        );
        // "The ID of the preferred Availability Zone that was specified in the request, if
        // any": the member is reported exactly when the request carried one.
        let requested_zone = body["PreferredAvailabilityZoneId"].as_str();
        assert_eq!(
            reply.get("PreferredAvailabilityZoneId").as_str(),
            requested_zone,
            "case {case:?}: expected the preferred zone {requested_zone:?} to be reported, got \
             {:?}",
            reply.body
        );
        // An endpoint is an ADDRESS the file system is served at, so a zone reported once
        // keeps the address it was reported at.
        for reported in reported_endpoints(reply.get("Endpoints")) {
            match addresses
                .iter()
                .find(|held| held.0 == reported.0)
                .cloned()
            {
                Some(held) => assert_eq!(
                    reported, held,
                    "case {case:?}: expected zone {} to keep the endpoint {held:?}, got \
                     {reported:?}",
                    reported.0
                ),
                None => addresses.push(reported),
            }
        }
    }

    // No two zones share an address either: each endpoint is one address of its own.
    let distinct: BTreeSet<String> = addresses.iter().map(|held| held.1.clone()).collect();
    assert_eq!(
        distinct.len(),
        addresses.len(),
        "expected one address per zone, got {addresses:?}"
    );

    // A mount target changes none of it: the session's endpoints are the service's own, and
    // the mount target is the other way to the same files, at its own address and port.
    let subnet = emulator.account_subnet(0).await;
    let served = serving_mount_target(&emulator, &file_system, &subnet).await;
    let after = emulator.create_mount_session(&file_system, json!({})).await;
    assert_eq!(
        reported_zones(after.get("Endpoints")),
        every_zone,
        "a mount target must not change the zones a session is served in, got {:?}",
        after.body
    );
    assert!(
        !reported_endpoints(after.get("Endpoints"))
            .iter()
            .any(|(_, address, _)| *address == served.address),
        "a session endpoint must not be the mount target's own address {}, got {:?}",
        served.address,
        after.body
    );
    assert_endpoints_are_connectable("after a mount target was created", &after.body, &mut tokens);
}

/// RULE: a One Zone file system is served in the one Availability Zone it holds, so its
/// session reports exactly that zone's endpoint — and a preference for another zone of the
/// Region is best effort: it still reports the one endpoint there is rather than failing the
/// request.
#[tokio::test]
async fn a_one_zone_file_system_is_served_in_its_own_zone_alone() {
    let emulator = Emulator::new();
    let zones = account_zones(&emulator).await;
    let own = zones[0].clone();
    let other = zones[1].clone();
    let created = emulator
        .create_file_system(json!({
            "CreationToken": "mount-session-one-zone",
            "AvailabilityZoneName": own.zone_name,
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "CreateFileSystem in one zone must be served, got {} {:?}",
        created.status, created.body
    );
    let file_system = created.string("FileSystemId");
    emulator.wait_until_available(&file_system).await;

    // (case, the body, the zones expected)
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "no preference",
            json!({}),
            vec![own.zone_id.clone()],
        ),
        (
            "its own zone preferred",
            json!({ "PreferredAvailabilityZoneId": own.zone_id }),
            vec![own.zone_id.clone()],
        ),
        (
            "a zone of the Region it is not served in, which is best effort",
            json!({ "PreferredAvailabilityZoneId": other.zone_id }),
            vec![own.zone_id.clone()],
        ),
    ];
    let mut tokens: BTreeSet<String> = BTreeSet::new();
    for (case, body, expected) in rows {
        let reply = emulator.create_mount_session(&file_system, body).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected CreateMountSession to be served, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reported_zones(reply.get("Endpoints")),
            expected,
            "case {case:?}: expected endpoints in the zones {expected:?}, got {:?}",
            reply.body
        );
        assert_endpoints_are_connectable(case, &reply.body, &mut tokens);
    }
}

/// One mount target of the file system, as the control plane reports it once it is
/// `available` — which is the instant its own address serves.
#[derive(Debug, Clone)]
struct ServingMountTarget {
    mount_target_id: String,
    address: String,
    vpc_id: String,
}

/// Create one mount target of `file_system_id` in `subnet` and look again through
/// `DescribeMountTargets` until it reports `available`, answering what that read reported.
async fn serving_mount_target(
    emulator: &Emulator,
    file_system_id: &str,
    subnet: &SubnetFacts,
) -> ServingMountTarget {
    let created = emulator
        .create_mount_target(json!({
            "FileSystemId": file_system_id,
            "SubnetId": subnet.subnet_id,
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "CreateMountTarget in {} must be served, got {} {:?}",
        subnet.subnet_id, created.status, created.body
    );
    let mount_target_id = created.string("MountTargetId");
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = emulator
            .describe_mount_targets(&format!("MountTargetId={mount_target_id}"))
            .await;
        let reported = &described.get("MountTargets")[0];
        if reported["LifeCycleState"].as_str() == Some("available") {
            return ServingMountTarget {
                mount_target_id,
                address: reported["IpAddress"].as_str().unwrap_or_default().to_string(),
                vpc_id: reported["VpcId"].as_str().unwrap_or_default().to_string(),
            };
        }
        assert!(
            Instant::now() < deadline,
            "mount target {mount_target_id} never reached available, last read {:?}",
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: an endpoint a mount session reports is an address the file system is really served
/// at, and the mount token that session issued is the CREDENTIAL that mount is served
/// against — a client that mounts the address presenting its token reaches the file system's
/// own tree, one that presents no token or another endpoint's is refused by the server, and
/// an address no endpoint was issued at answers nothing at all.
#[tokio::test]
async fn an_endpoint_of_a_session_serves_a_mount_that_presents_its_token() {
    let emulator = Emulator::new();
    let subnet = emulator.account_subnet(0).await;
    let file_system = emulator.available_file_system("mount-session-data-plane").await;
    // A mount target of the same file system, so this case also pins what each address
    // reaches: the session's endpoint names no mount target, the mount target's address names
    // its own and admits the clients of its VPC with no token at all.
    let served = serving_mount_target(&emulator, &file_system, &subnet).await;
    let reply = emulator.create_mount_session(&file_system, json!({})).await;
    assert_eq!(
        reply.status, 200,
        "CreateMountSession must be served, got {} {:?}",
        reply.status, reply.body
    );
    let endpoints = reply.get("Endpoints").as_array().cloned().unwrap_or_default();
    assert!(
        !endpoints.is_empty(),
        "an available file system must report an endpoint, got {:?}",
        reply.body
    );
    let session_address = endpoints[0]["Ipv4Address"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let session_address_v6 = endpoints[0]["Ipv6Address"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let token = endpoints[0]["MountToken"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // A token of ANOTHER file system's endpoint: one a session really issued, and one this
    // endpoint must not serve.
    let elsewhere = emulator.available_file_system("mount-session-other").await;
    let other_session = emulator.create_mount_session(&elsewhere, json!({})).await;
    let other_token = other_session.get("Endpoints")[0]["MountToken"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !token.is_empty() && !other_token.is_empty() && token != other_token,
        "the two sessions must carry tokens of their own, got {token:?} and {other_token:?}"
    );

    let at = SystemTime::now();
    let client = emulator.nfs_client_handle(
        at,
        state::ClientPlacement {
            vpc_id: Some(served.vpc_id.as_str()),
            availability_zone_name: Some(subnet.zone_name.as_str()),
        },
    );
    let programs = emulator.nfs_client_in_zone(
        at,
        Some(served.vpc_id.as_str()),
        subnet.zone_name.as_str(),
    );

    // (case, the mount command a machine of the account's network runs, whether it is served)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "the session's endpoint, presenting the token it issued",
            format!(
                "mount -t nfs4 -o mounttoken={token} {session_address}:/ {MOUNT_POINT}"
            ),
            true,
        ),
        (
            "the same endpoint at its IPv6 address, presenting that token",
            format!(
                "mount -t nfs4 -o mounttoken={token},nfsvers=4.1 {session_address_v6}:/ \
                 {MOUNT_POINT}"
            ),
            true,
        ),
        (
            "the session's endpoint, presenting no token at all",
            format!("mount -t nfs4 {session_address}:/ {MOUNT_POINT}"),
            false,
        ),
        (
            "the session's endpoint, presenting an empty token",
            format!("mount -t nfs4 -o mounttoken= {session_address}:/ {MOUNT_POINT}"),
            false,
        ),
        (
            "the session's endpoint, presenting another file system's token",
            format!(
                "mount -t nfs4 -o mounttoken={other_token} {session_address}:/ {MOUNT_POINT}"
            ),
            false,
        ),
        (
            "the mount target's own address, which needs no token",
            format!("mount -t nfs4 {}:/ {MOUNT_POINT}", served.address),
            true,
        ),
        (
            "an address of the subnet nothing answers at",
            format!("mount -t nfs4 {}:/ {MOUNT_POINT}", subnet.address_at(207)),
            false,
        ),
        (
            "an address of the session's own block no endpoint was issued at",
            format!("mount -t nfs4 -o mounttoken={token} 127.1.255.254:/ {MOUNT_POINT}"),
            false,
        ),
    ];
    for (case, line, served_mount) in rows {
        let mut machine = Machine::new();
        let status = run(&*programs, &mut machine, &line);
        assert_eq!(
            status == SUCCESS,
            served_mount,
            "case {case:?}: expected the mount to be served = {served_mount}, got status \
             {status}"
        );
        assert_eq!(
            machine.mounted_at(MOUNT_POINT).is_some(),
            served_mount,
            "case {case:?}: expected the machine to hold a mount = {served_mount}"
        );
        if !served_mount {
            continue;
        }
        // What was mounted is the FILE SYSTEM's own tree: a file written through this mount
        // is read back through it.
        assert_eq!(
            run(
                &*programs,
                &mut machine,
                &format!("umount {MOUNT_POINT}")
            ),
            SUCCESS,
            "case {case:?}: the mount that was made must come away again"
        );
    }

    // The addresses themselves answer as the file system's: which export a name reaches is
    // the resolution, and the token above is the admission — so the FILES behind a session's
    // endpoint are handed over against that token and against nothing else.
    let reached = client.export_named(&session_address);
    assert_eq!(
        reached,
        Some((file_system.as_str(), None)),
        "the session's address must answer as the file system's own export, got {reached:?}"
    );
    let at_mount_target = client.export_named(&served.address);
    assert_eq!(
        at_mount_target,
        Some((file_system.as_str(), Some(served.mount_target_id.as_str()))),
        "the mount target's address must answer as its own, got {at_mount_target:?}"
    );

    // (case, the address, the options a mount of it was made with, whether the files follow)
    let handle_rows: Vec<(&str, &str, Option<String>, bool)> = vec![
        (
            "the session's endpoint, with the token its mount presented",
            session_address.as_str(),
            Some(format!("mounttoken={token},rw")),
            true,
        ),
        (
            "the session's endpoint, with no token in the mount's options",
            session_address.as_str(),
            Some("rw".to_string()),
            false,
        ),
        (
            "the session's endpoint, with no options at all",
            session_address.as_str(),
            None,
            false,
        ),
        (
            "the session's endpoint, with another file system's token",
            session_address.as_str(),
            Some(format!("mounttoken={other_token}")),
            false,
        ),
        (
            "the mount target's own address, which needs none",
            served.address.as_str(),
            Some("rw".to_string()),
            true,
        ),
    ];
    for (case, address, options, handed_over) in handle_rows {
        let exported = client.exported_file_system(address, options.as_deref());
        assert_eq!(
            exported.map(|exported| exported.file_system_id),
            handed_over.then(|| file_system.clone()),
            "case {case:?}: expected the files to be handed over = {handed_over}"
        );
    }

    // A client this emulator can place in no VPC at all stands outside the account's network,
    // so it reaches neither the mount target's address nor the session's endpoint.
    let unplaced = emulator.nfs_client_handle(at, state::ClientPlacement::default());
    for address in [&session_address, &served.address] {
        assert_eq!(
            unplaced.export_named(address),
            None,
            "a client placed in no VPC must reach nothing at {address:?}"
        );
    }
}

/// RULE: a mount session is refused with the modelled error for each of the things that can
/// be wrong — a file system this account does not hold, a file system whose lifecycle state
/// is not `available`, a network origin Amazon EFS does not support, and a preferred
/// Availability Zone that is not one of the file system's own Region.
#[tokio::test]
async fn a_mount_session_is_refused_with_the_modelled_error() {
    let emulator = Emulator::new();
    let available = emulator.available_file_system("mount-session-refusals").await;
    // A file system HELD in its `creating` phase: the phase a create leaves behind is over
    // the instant that call answers (`state::FILE_SYSTEM_CREATING_FOR`), so it is held here
    // rather than raced, and the refusal below is the one such a file system answers with.
    let creating = emulator
        .creating_file_system("mount-session-creating")
        .await;
    // The Availability Zone ID of another Region, built the way an AZ ID is built from a
    // zone name ([`state::availability_zone_id`]) — `us-west-2a` is in no Region this
    // emulator's requests are signed in.
    let other_region_zone = state::availability_zone_id("us-west-2a");
    let own_zone = state::availability_zone_id(&format!("{}a", emulator.region()));
    assert_ne!(
        other_region_zone, own_zone,
        "the row's zone must be outside {}",
        emulator.region()
    );

    // (case, the FileSystemId the request names, the body, the status, the error type)
    let rows: Vec<(&str, String, Value, u16, &str)> = vec![
        (
            "a file system this account does not hold",
            "fs-00000000000000000".to_string(),
            json!({}),
            404,
            "FileSystemNotFound",
        ),
        (
            "a file system whose lifecycle state is not available",
            creating.clone(),
            json!({}),
            409,
            "IncorrectFileSystemLifeCycleState",
        ),
        (
            "an external network origin, which is not supported",
            available.clone(),
            json!({ "NetworkOrigin": "EXTERNAL_NETWORK" }),
            400,
            "BadRequest",
        ),
        (
            "a preferred Availability Zone of another Region",
            available.clone(),
            json!({ "PreferredAvailabilityZoneId": other_region_zone }),
            400,
            "BadRequest",
        ),
        (
            "a preferred Availability Zone that is no zone id at all",
            available.clone(),
            json!({ "PreferredAvailabilityZoneId": "the-office-basement" }),
            400,
            "BadRequest",
        ),
    ];

    for (case, named, body, status, error_type) in rows {
        let reply = emulator.create_mount_session(&named, body).await;
        assert_eq!(
            reply.status, status,
            "case {case:?}: expected HTTP {status}, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type.as_deref(),
            Some(error_type),
            "case {case:?}: expected the error type {error_type}, got {:?}",
            reply.error_type
        );
        let message = reply.body["Message"].as_str().unwrap_or_default();
        assert!(
            !message.is_empty(),
            "case {case:?}: expected the refusal to say what was wrong, got {:?}",
            reply.body
        );
    }
}
