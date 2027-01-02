// SPDX-License-Identifier: CC0-1.0

//! The create-then-poll lifecycles of this service, driven end to end over HTTP the way a
//! client with a waiter drives them: a write, then the REPORTING operation polled until the
//! state it reports has advanced.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: DirectoryService_20150416.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router (the harness is `crate::harness`). Nothing a
//! RESPONSE claims is read from the state struct, so an answer that is not computed from
//! persisted state cannot pass.
//!
//! The rule under test: every transient state this service records is owed to the clock,
//! so each of these sequences CONVERGES — the reporting operation answers each poll, the
//! state it reports advances out of the transient value on its own, and the end of the
//! lifecycle is observable — and it converges within a bound a client's waiter would allow
//! ([`POLL_DEADLINE`]), rather than resting on a transient value no clock ever moves. The
//! sequences are the ones a lifecycle client drives:
//!
//! * `CreateMicrosoftAD` -> `DescribeDirectories` until the directory is in service;
//! * a create -> `DescribeDirectories` polled past the stage the create was accepted in,
//!   over a table of creates spanning every directory type this service creates: the stage
//!   the poll first reads after that one is the stage the build runs in, and only a later
//!   poll reads the one a directory in service carries;
//! * `CreateSnapshot` -> `DescribeSnapshots` until the snapshot is complete -> `DeleteSnapshot`
//!   -> the snapshot is no longer in the inventory;
//! * `AddIpRoutes` -> `ListIpRoutes` until the block is in service -> `RemoveIpRoutes` -> the
//!   block is no longer routed, over a table of blocks of both address families;
//! * `CreateLogSubscription` -> the unfiltered `ListLogSubscriptions` inventory ->
//!   `DeleteLogSubscription`;
//! * `CreateTrust` -> `DescribeTrusts` until the trust is created -> `VerifyTrust` -> the
//!   state it confirmed -> `DeleteTrust` -> the trust is no longer there;
//! * the WHOLE life of a Managed Microsoft AD placed in a VPC as one walk — `CreateMicrosoftAD`
//!   -> `DescribeDirectories` until the directory is in service -> the placement reconciled
//!   against the services that OWN its network -> `DeleteDirectory` -> the account holds
//!   nothing for the id -> the two refusal classes a gone id and a never-issued one are told
//!   apart by;
//! * and, across the directory stage chain and the trust state machine, WHEN each transition
//!   becomes observable: one the clock owes falls due a fixed span after the CALL that started
//!   it, from the instant that call stored, so a record nobody read is as far along as one
//!   whose chain started earlier and was polled — a read neither drives the chain nor
//!   postpones it — while a call that settles its own outcome (a delete, a verification) is
//!   already reported settled by the FIRST read after it, over a table of such calls and of
//!   the states their subject was in when they were made.
//!
//! Each poll of a clock-owed chain also pins that its transient state is REACHABLE: the write
//! answers while the state it starts is still the transient one, which is what a client polling
//! immediately after the call observes.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::ad_connector::minimal_connect;
use crate::certificate_functions::listed;
use crate::certificates::{certificate_pem, TYPE_CLIENT_LDAPS};
use crate::directory_build_stages::{directory_unavailable, refused_with as refused_stating};
use crate::directory_deletion::{
    await_teardown, delete, does_not_exist, invalid_directory_ids, refused_with,
    stage_in_the_inventory, TEARDOWN_STAGES,
};
use crate::directory_dns_addresses::{assert_address_in, ec2_client, network, AccountSubnet};
use crate::directory_lifecycle::{
    describe_one, descriptions, minimal_create, tag_map, PASSWORD, REGION, STAGE_ACTIVE,
    STAGE_CREATING, STAGE_REQUESTED,
};
use crate::directory_networking_and_settings::routes_of;
use crate::directory_security_group::{block_of_vpc, group_reported_by_ec2};
use crate::directory_server_interfaces::{
    addresses_of, directory_interfaces, dns_addresses, subnets_of,
};
use crate::harness::{call, ok, poll_until_reported, service, string};
use crate::microsoft_ad::{
    create_microsoft_ad, minimal_microsoft_ad, DEFAULT_EDITION, FRESH_DOMAIN_CONTROLLERS,
    TYPE_MICROSOFT_AD,
};
use crate::trust_flow_over_provisioned_dns::ENTITY_DOES_NOT_EXIST;
use crate::trusts::{
    TRUST_PASSWORD, TRUST_STATE_CREATED, TRUST_STATE_CREATING, TRUST_STATE_VERIFIED,
};

/// How long one polled state may take to advance before the case fails: far longer than
/// any span this service publishes, and well inside what a client's waiter allows.
const POLL_DEADLINE: Duration = Duration::from_secs(20);

/// How often a poll asks: a client polls at human intervals, and a test that drives the
/// same sequence asks often enough to see each state it passes through.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Poll `$probe` — an expression answering `(Option<T>, String)`, the converged value and
/// what was observed this time round — until it converges, or fail naming the case, what was
/// being waited for and the last observation.
macro_rules! poll_until {
    ($case:expr, $what:expr, $probe:expr) => {{
        let started = Instant::now();
        loop {
            let (converged, observed): (Option<_>, String) = $probe;
            if let Some(value) = converged {
                break value;
            }
            assert!(
                started.elapsed() < POLL_DEADLINE,
                "case {case:?}: expected {what} within {deadline:?}, last observed {observed}",
                case = $case,
                what = $what,
                deadline = POLL_DEADLINE,
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }};
}

/// The `Stage` `DescribeDirectories` reports for one directory.
async fn directory_stage(router: &MultiServiceRouter, directory_id: &str, case: &str) -> String {
    let answer = ok(
        router,
        "DescribeDirectories",
        json!({ "DirectoryIds": [directory_id] }),
        case,
    )
    .await;
    let described = answer["DirectoryDescriptions"]
        .as_array()
        .and_then(|page| page.first().cloned())
        .unwrap_or_else(|| panic!("case {case:?}: expected a description, got {answer}"));
    string(&described, "Stage", case)
}

/// A Managed Microsoft AD directory, polled until it is in service — the fixture every
/// lifecycle below starts from, and the first wait a lifecycle client makes.
async fn directory_in_service(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let answer = ok(router, "CreateMicrosoftAD", minimal_microsoft_ad(name), case).await;
    let directory_id = string(&answer, "DirectoryId", case);

    // The create answered while the directory was still being built, which is what a client
    // that polls immediately observes: the stage is one of the chain's transient values, not
    // the serving one.
    let first = directory_stage(router, &directory_id, case).await;
    assert!(
        first == "Requested" || first == "Creating",
        "case {case:?}: expected a create to answer before the directory is in service, got \
         stage {first:?}"
    );

    poll_until!(case, "the directory to report itself in service", {
        let stage = directory_stage(router, &directory_id, case).await;
        (
            (stage == "Active").then_some(stage.clone()),
            format!("stage {stage:?}"),
        )
    });
    directory_id
}

/// The snapshots the unfiltered `DescribeSnapshots` inventory reports, by `SnapshotId`.
async fn snapshot_inventory(router: &MultiServiceRouter, case: &str) -> BTreeMap<String, Value> {
    let answer = ok(router, "DescribeSnapshots", json!({}), case).await;
    answer["Snapshots"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected Snapshots, got {answer}"))
        .iter()
        .map(|snapshot| (string(snapshot, "SnapshotId", case), snapshot.clone()))
        .collect()
}

#[tokio::test]
async fn the_snapshot_lifecycle_converges_through_describe_snapshots() {
    let router = service();
    let case = "the snapshot lifecycle";
    let directory_id = directory_in_service(&router, "snap.example.com", case).await;

    let created = ok(
        &router,
        "CreateSnapshot",
        json!({ "DirectoryId": &directory_id, "Name": "nightly" }),
        case,
    )
    .await;
    let snapshot_id = string(&created, "SnapshotId", case);

    // The create answered while the snapshot was still being taken.
    let inventory = snapshot_inventory(&router, case).await;
    assert_eq!(
        inventory
            .get(&snapshot_id)
            .map(|snapshot| snapshot["Status"].clone()),
        Some(json!("Creating")),
        "case {case:?}: expected the fresh snapshot to be reported as still being taken, \
         got {inventory:?}"
    );

    // The inventory is what a client polls, and the status advances on the clock alone.
    poll_until!(case, "the snapshot to report itself complete", {
        let inventory = snapshot_inventory(&router, case).await;
        let status = inventory
            .get(&snapshot_id)
            .map(|snapshot| snapshot["Status"].clone())
            .unwrap_or(Value::Null);
        (
            (status == json!("Completed")).then_some(status.clone()),
            format!("status {status}"),
        )
    });

    ok(
        &router,
        "DeleteSnapshot",
        json!({ "SnapshotId": &snapshot_id }),
        case,
    )
    .await;
    let after = poll_until!(case, "the deleted snapshot to leave the inventory", {
        let inventory = snapshot_inventory(&router, case).await;
        let held = inventory.contains_key(&snapshot_id);
        (
            (!held).then_some(inventory.len()),
            format!("the inventory still holds {snapshot_id}: {held}"),
        )
    });
    assert_eq!(
        after, 0,
        "case {case:?}: expected the account to hold no snapshot after the delete, got \
         {after} of them"
    );
}

#[tokio::test]
async fn the_ip_route_lifecycle_converges_through_list_ip_routes() {
    let router = service();
    let case = "the IP route lifecycle";
    let directory_id = directory_in_service(&router, "routes.example.com", case).await;

    // The rows differ along the address family and the prefix length, so the convergence is
    // not asserted on one shape of block. The member a block is REMOVED by is the one of its
    // own family, as `RemoveIpRoutes` declares them (`CidrIps` / `CidrIpv6s`).
    let rows: [(&str, &str, &str, &str); 3] = [
        ("an IPv4 network", "CidrIp", "CidrIps", "198.51.100.0/24"),
        ("an IPv4 host route", "CidrIp", "CidrIps", "203.0.113.7/32"),
        ("an IPv6 network", "CidrIpv6", "CidrIpv6s", "2001:db8::/32"),
    ];

    for (class, member, removal_member, block) in rows {
        let case = format!("{case}: {class}");
        ok(
            &router,
            "AddIpRoutes",
            json!({ "DirectoryId": &directory_id, "IpRoutes": [{ member: block }] }),
            &case,
        )
        .await;

        // The add answered while the block was still being put in service.
        let routes = routes_of(&router, &directory_id, &case).await;
        assert_eq!(
            routes
                .get(block)
                .map(|route| route["IpRouteStatusMsg"].clone()),
            Some(json!("Adding")),
            "case {case:?}: expected the fresh block to be reported as still being added, \
             got {routes:?}"
        );

        // The listing is what a client polls, and the status advances on the clock alone.
        poll_until!(&case, "the block to report itself in service", {
            let routes = routes_of(&router, &directory_id, &case).await;
            let status = routes
                .get(block)
                .map(|route| route["IpRouteStatusMsg"].clone())
                .unwrap_or(Value::Null);
            (
                (status == json!("Added")).then_some(status.clone()),
                format!("status {status}"),
            )
        });

        ok(
            &router,
            "RemoveIpRoutes",
            json!({ "DirectoryId": &directory_id, removal_member: [block] }),
            &case,
        )
        .await;
        poll_until!(&case, "the removed block to stop being routed", {
            let routes = routes_of(&router, &directory_id, &case).await;
            let held = routes.contains_key(block);
            ((!held).then_some(()), format!("still routed: {held}"))
        });
    }

    // Every block has been through the whole lifecycle, so the directory routes nothing.
    let left = routes_of(&router, &directory_id, case).await;
    assert!(
        left.is_empty(),
        "case {case:?}: expected the directory to route nothing after the removals, got \
         {left:?}"
    );
}

#[tokio::test]
async fn the_log_subscription_lifecycle_is_reported_by_the_unfiltered_inventory() {
    let router = service();
    let case = "the log subscription lifecycle";
    let first = directory_in_service(&router, "logs-one.example.com", case).await;
    let second = directory_in_service(&router, "logs-two.example.com", case).await;

    for (directory_id, group) in [(&first, "/aws/ds/one"), (&second, "/aws/ds/two")] {
        ok(
            &router,
            "CreateLogSubscription",
            json!({ "DirectoryId": directory_id, "LogGroupName": group }),
            case,
        )
        .await;
    }

    // The unfiltered inventory is what the lifecycle client reads: both subscriptions are
    // reported, each against the directory that created it.
    let answer = ok(&router, "ListLogSubscriptions", json!({}), case).await;
    let reported: BTreeMap<String, String> = answer["LogSubscriptions"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected LogSubscriptions, got {answer}"))
        .iter()
        .map(|subscription| {
            (
                string(subscription, "DirectoryId", case),
                string(subscription, "LogGroupName", case),
            )
        })
        .collect();
    assert_eq!(
        reported,
        [
            (first.clone(), "/aws/ds/one".to_string()),
            (second.clone(), "/aws/ds/two".to_string()),
        ]
        .into_iter()
        .collect::<BTreeMap<String, String>>(),
        "case {case:?}: expected the inventory to report both subscriptions, got {reported:?}"
    );

    ok(
        &router,
        "DeleteLogSubscription",
        json!({ "DirectoryId": &first }),
        case,
    )
    .await;
    let left = ok(&router, "ListLogSubscriptions", json!({}), case).await;
    let pairs: Vec<Value> = left["LogSubscriptions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        pairs.len(),
        1,
        "case {case:?}: expected the deleted subscription to leave the inventory, got {left}"
    );
    assert_eq!(
        pairs[0]["DirectoryId"],
        json!(&second),
        "case {case:?}: expected the other directory's subscription to remain, got {left}"
    );
}

#[tokio::test]
async fn the_trust_lifecycle_converges_through_describe_trusts() {
    let router = service();
    let case = "the trust lifecycle";
    let directory_id = directory_in_service(&router, "trusted.example.com", case).await;

    let created = ok(
        &router,
        "CreateTrust",
        json!({
            "DirectoryId": &directory_id,
            "RemoteDomainName": "remote.example.com",
            "TrustPassword": TRUST_PASSWORD,
            "TrustDirection": "Two-Way",
        }),
        case,
    )
    .await;
    let trust_id = string(&created, "TrustId", case);

    // The create answered while the Amazon Web Services side was still being established.
    assert_eq!(
        held_trust_state(&router, &trust_id, case).await.as_deref(),
        Some(TRUST_STATE_CREATING),
        "case {case:?}: expected the create to answer before the trust is established"
    );
    poll_until!(case, "the trust to report itself created", {
        let state = held_trust_state(&router, &trust_id, case).await;
        (
            (state.as_deref() == Some(TRUST_STATE_CREATED)).then_some(()),
            format!("state {state:?}"),
        )
    });

    ok(
        &router,
        "VerifyTrust",
        json!({ "TrustId": &trust_id }),
        case,
    )
    .await;
    // The verification settled its own outcome, so the state it confirmed is what the first
    // read after it reports.
    assert_eq!(
        held_trust_state(&router, &trust_id, case).await.as_deref(),
        Some(TRUST_STATE_VERIFIED),
        "case {case:?}: expected the verify to report the state it confirmed"
    );

    ok(
        &router,
        "DeleteTrust",
        json!({ "TrustId": &trust_id }),
        case,
    )
    .await;
    // The teardown is finished by the delete: the relationship is gone from this service on
    // the lifecycle client's FIRST look after it.
    let gone = held_trust_state(&router, &trust_id, case).await;
    assert_eq!(
        gone, None,
        "case {case:?}: expected the deleted trust to have left the service, got {gone:?}"
    );
}

/// The member of a description `path` names: a top-level member, or a member of one of its
/// structures where the path is dotted (`VpcSettings.VpcId`).
fn member<'a>(description: &'a Value, path: &str) -> &'a Value {
    let mut value = description;
    for segment in path.split('.') {
        value = &value[segment];
    }
    value
}

/// One row of the build table: the create that starts a directory build, and what the
/// description of that directory must report WHILE the build is still running.
struct BuildCase {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The members of the description, each named by the path [`member`] reads, and the
    /// value it must carry from the build stage onwards.
    expected: Vec<(&'static str, Value)>,
}

#[tokio::test]
async fn a_polled_create_leaves_the_accepted_stage_for_the_build_stage_before_service() {
    let router = service();

    // The rows span every directory type this service creates, both Simple AD sizes and
    // both Managed Microsoft AD editions, so the chain is a rule about a directory build
    // rather than about one create.
    let rows: Vec<BuildCase> = vec![
        BuildCase {
            case: "Simple AD, Small",
            operation: "CreateDirectory",
            body: minimal_create("polled-small.example.com"),
            expected: vec![
                ("Name", json!("polled-small.example.com")),
                ("Type", json!("SimpleAD")),
                ("Size", json!("Small")),
            ],
        },
        BuildCase {
            case: "Simple AD, Large",
            operation: "CreateDirectory",
            body: json!({
                "Name": "polled-large.example.com",
                "Password": PASSWORD,
                "Size": "Large"
            }),
            expected: vec![
                ("Name", json!("polled-large.example.com")),
                ("Type", json!("SimpleAD")),
                ("Size", json!("Large")),
            ],
        },
        BuildCase {
            case: "AD Connector",
            operation: "ConnectDirectory",
            body: minimal_connect("polled-connected.example.com"),
            expected: vec![
                ("Name", json!("polled-connected.example.com")),
                ("Type", json!("ADConnector")),
            ],
        },
        BuildCase {
            case: "Managed Microsoft AD, default edition",
            operation: "CreateMicrosoftAD",
            body: minimal_microsoft_ad("polled-managed.example.com"),
            expected: vec![
                ("Name", json!("polled-managed.example.com")),
                ("Type", json!("MicrosoftAD")),
                ("Edition", json!("Enterprise")),
                // No short name in the request: the first label of the DNS name.
                ("ShortName", json!("POLLED-MANAGED")),
                ("DesiredNumberOfDomainControllers", json!(2)),
                ("VpcSettings.VpcId", json!("vpc-0a1b2c3d")),
                (
                    "VpcSettings.SubnetIds",
                    json!(["subnet-0a1b2c3d", "subnet-1a2b3c4d"]),
                ),
            ],
        },
        BuildCase {
            case: "Managed Microsoft AD, Standard, with every optional member given",
            operation: "CreateMicrosoftAD",
            body: json!({
                "Name": "polled-standard.example.com",
                "Password": PASSWORD,
                "Edition": "Standard",
                "ShortName": "POLLEDSTD",
                "Description": "polled through the build",
                "VpcSettings": {
                    "VpcId": "vpc-11223344",
                    "SubnetIds": ["subnet-11223344", "subnet-55667788"]
                }
            }),
            expected: vec![
                ("Name", json!("polled-standard.example.com")),
                ("Type", json!("MicrosoftAD")),
                ("Edition", json!("Standard")),
                ("ShortName", json!("POLLEDSTD")),
                ("Description", json!("polled through the build")),
                ("VpcSettings.VpcId", json!("vpc-11223344")),
                (
                    "VpcSettings.SubnetIds",
                    json!(["subnet-11223344", "subnet-55667788"]),
                ),
            ],
        },
    ];

    // Each row is polled past the stage its own create was accepted in BEFORE the next row
    // is created, so what each poll reads is the position of that row's own build.
    let mut created: Vec<(&str, String)> = Vec::new();
    for BuildCase {
        case,
        operation,
        body,
        expected,
    } in rows
    {
        let answer = ok(&router, operation, body, case).await;
        let directory_id = string(&answer, "DirectoryId", case);

        // A client's waiter polls past the stage the create was accepted in. The stage it
        // first reads after that one is the stage the build runs in — a directory whose
        // servers are not up yet is not one in service, so the chain cannot skip it.
        let building = poll_until_reported(
            case,
            "the create to leave the stage it was accepted in",
            POLL_DEADLINE,
            || describe_one(&router, &directory_id, case),
            |described: &Value| described["Stage"] != json!(STAGE_REQUESTED),
        )
        .await;
        assert_eq!(
            building["Stage"],
            json!(STAGE_CREATING),
            "case {case:?}: expected the first stage after the accepted one to be \
             {STAGE_CREATING}, got {building}"
        );

        // The whole record is reported from that stage onwards, not only once the build
        // ends: a client that reads the directory while it is being built reads what the
        // create persisted.
        for (path, expected_value) in &expected {
            let actual = member(&building, path);
            assert_eq!(
                actual, expected_value,
                "case {case:?}: expected {path} to be {expected_value} while the directory \
                 is {STAGE_CREATING}, got {actual}"
            );
        }

        created.push((case, directory_id));
    }

    // And every row settles on the stage a directory in service carries, on the clock
    // alone — the polls above only read.
    for (case, directory_id) in &created {
        let settled = poll_until_reported(
            case,
            "the build the create started to end",
            POLL_DEADLINE,
            || describe_one(&router, directory_id, case),
            |described: &Value| described["Stage"] == json!(STAGE_ACTIVE),
        )
        .await;
        assert_eq!(
            settled["Stage"],
            json!(STAGE_ACTIVE),
            "case {case:?}: expected the stage the chain ends on, got {settled}"
        );
        let again = describe_one(&router, directory_id, case).await;
        assert_eq!(
            again["Stage"], settled["Stage"],
            "case {case:?}: expected a second read to report the same stage, got {again}"
        );
        assert_eq!(
            again["StageLastUpdatedDateTime"], settled["StageLastUpdatedDateTime"],
            "case {case:?}: expected a second read to report the same stage timestamp, got \
             {again}"
        );
    }
}

/// The `DirectoryStage` values a build is reported in, in the order a create goes through
/// them (`smithy_query(query="shape", shape="DirectoryStage")` declares the enum they are
/// values of): the two stages a directory still being built is reported in, then the stage one
/// in service carries.
const CREATE_CHAIN: [&str; 3] = [STAGE_REQUESTED, STAGE_CREATING, STAGE_ACTIVE];

/// One row of the lifecycle table: the Managed Microsoft AD a row creates, and where.
struct ChainRow {
    case: &'static str,
    /// The fully qualified name the create asks for. Its first label is also the short name
    /// a request that names none is given.
    name: &'static str,
    edition: Option<&'static str>,
    short_name: Option<&'static str>,
    description: Option<&'static str>,
    network_type: Option<&'static str>,
    /// The subnets the create places the directory's servers in, in the order it names them.
    subnets: Vec<AccountSubnet>,
    /// A well-formed `DirectoryId` (`^d-[0-9a-f]{10}$`) no directory of this account is ever
    /// minted under, so a reporting call filtered by it reaches an id the account has never
    /// HELD beside the one whose directory is gone — the two absences this read answers alike.
    /// One per row, so no case can pass by matching a single value.
    never_issued: &'static str,
}

impl ChainRow {
    /// The `CreateMicrosoftAD` body this row sends: the three required members, plus whichever
    /// optional ones the row gives.
    fn body(&self, vpc_id: &str) -> Value {
        let mut body = json!({
            "Name": self.name,
            "Password": PASSWORD,
            "VpcSettings": {
                "VpcId": vpc_id,
                "SubnetIds": self.subnet_ids(),
            }
        });
        for (member, given) in [
            ("Edition", self.edition),
            ("ShortName", self.short_name),
            ("Description", self.description),
            ("NetworkType", self.network_type),
        ] {
            if let Some(value) = given {
                body[member] = json!(value);
            }
        }
        body
    }

    /// The identifiers of the chosen subnets, in the order the create names them.
    fn subnet_ids(&self) -> Vec<String> {
        self.subnets.iter().map(|subnet| subnet.id.clone()).collect()
    }

    /// The zones the chosen subnets sit in, as the OWNER of subnets reports them: the zones
    /// the directory's placement has to report, and two of them, since the two subnets of a
    /// Managed Microsoft AD are in different Availability Zones.
    fn zones(&self) -> BTreeSet<String> {
        self.subnets
            .iter()
            .map(|subnet| subnet.zone.clone())
            .collect()
    }

    /// The edition the directory is created with: the one the row named, or the default.
    fn edition_reported(&self) -> &'static str {
        self.edition.unwrap_or(DEFAULT_EDITION)
    }

    /// The `DirectorySize` the directory is run at. `CreateMicrosoftAD` takes no `Size`, so
    /// the size is not echoed from the request: it follows from the edition — `Standard` is
    /// the edition for small and midsize organizations, `Enterprise` the one for a large
    /// directory — which is how the two editions map onto the two values the modelled
    /// `DirectorySize` enum declares.
    fn size_reported(&self) -> &'static str {
        if self.edition_reported() == "Standard" {
            "Small"
        } else {
            "Large"
        }
    }

    /// The `ShortName` the directory reports: the one the row named, or — from
    /// `CreateMicrosoftADRequest$ShortName`'s own documentation ("If you don't specify a
    /// NetBIOS name, it will default to the first part of your directory DNS. For example,
    /// `CORP` for the directory DNS `corp.example.com`") — the first label of the DNS name,
    /// written as a NetBIOS name is: upper case.
    fn short_name_reported(&self) -> String {
        self.short_name.map_or_else(
            || {
                self.name
                    .split('.')
                    .next()
                    .unwrap_or_default()
                    .to_uppercase()
            },
            str::to_string,
        )
    }

    /// The `NetworkType` the directory reports: the one the row named, or — from
    /// `DirectoryDescription$NetworkType`'s own default, "IPv4 or IPv6 based on the provided
    /// subnet capabilities" — the families the subnets it was placed in carry, which for the
    /// IPv4-only subnets of this account's network is `IPv4`.
    fn network_type_reported(&self) -> &'static str {
        self.network_type.unwrap_or("IPv4")
    }
}

/// Assert the stages `observed` — the distinct values the reporting read gave for one
/// directory, in the order it first saw each — are a walk THROUGH `chain`: every one of them
/// a stage that chain declares, and each later in it than the one before.
fn assert_walk_of(observed: &[String], chain: &[&str], case: &str) {
    let mut previous: Option<usize> = None;
    for stage in observed {
        let at = chain
            .iter()
            .position(|declared| declared == stage)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected every stage reported to be one of {chain:?}, got \
                     {observed:?}"
                )
            });
        assert!(
            previous.is_none_or(|before| before < at),
            "case {case:?}: expected the stages to walk {chain:?} in that order, got {observed:?}"
        );
        previous = Some(at);
    }
}

/// A timestamp member of a description, in the seconds the wire carries it in.
fn instant(described: &Value, member: &str, case: &str) -> f64 {
    described[member].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected a {member} timestamp, got {described}")
    })
}

/// Assert the settled description of `directory_id` reports what the row's request fixed and
/// what the service derives from it — and no copy of the password it was created with.
fn assert_settled_description(described: &Value, row: &ChainRow, directory_id: &str) {
    let case = row.case;
    for (member, expected) in [
        ("DirectoryId", json!(directory_id)),
        ("Name", json!(row.name)),
        ("ShortName", json!(row.short_name_reported())),
        ("Type", json!(TYPE_MICROSOFT_AD)),
        ("Edition", json!(row.edition_reported())),
        ("Size", json!(row.size_reported())),
        ("Stage", json!(STAGE_ACTIVE)),
        ("Description", json!(row.description)),
        ("NetworkType", json!(row.network_type_reported())),
        // Single sign-on is not something a create turns on, so a fresh directory reports the
        // member's modelled default.
        ("SsoEnabled", json!(false)),
        // No alias was created for the directory, and the member's own documentation says what
        // it reports then: "If no alias exists, the alias is the directory identifier".
        ("Alias", json!(directory_id)),
        (
            "DesiredNumberOfDomainControllers",
            json!(FRESH_DOMAIN_CONTROLLERS),
        ),
    ] {
        assert_eq!(
            described[member], expected,
            "case {case:?}: expected {member} to be {expected}, got {described}"
        );
    }

    // "The access URL for the directory, such as `http://<alias>.awsapps.com`. If no alias
    // exists, `<alias>` is the directory identifier": a host whose leading label is the id.
    let access_url = string(described, "AccessUrl", case);
    assert_eq!(
        access_url.split('.').next().unwrap_or_default(),
        directory_id,
        "case {case:?}: expected the access URL's leading label to be the directory id, got \
         {access_url:?}"
    );
    assert!(
        access_url
            .chars()
            .all(|character| character.is_ascii_alphanumeric()
                || character == '.'
                || character == '-'),
        "case {case:?}: expected the access URL to be a host name, got {access_url:?}"
    );

    // The operating system the directory's servers run, which the service knows of its own
    // servers rather than taking from the request.
    let os_version = string(described, "OsVersion", case);
    assert!(
        !os_version.is_empty(),
        "case {case:?}: expected the directory to report the version its servers run, got \
         {described}"
    );

    // A directory created in one Region has that Region as its primary one and is replicated
    // into no other, so the replication report names it alone.
    assert_eq!(
        described["RegionsInfo"]["PrimaryRegion"],
        json!(REGION),
        "case {case:?}: expected the Region the create was made in, got {described}"
    );
    let additional = described["RegionsInfo"]["AdditionalRegions"]
        .as_array()
        .map_or(0, Vec::len);
    assert_eq!(
        additional, 0,
        "case {case:?}: expected no Region beside the primary one, got {described}"
    );

    // A directory on an IPv4-only network serves DNS at no IPv6 address, so the member for
    // them is absent or empty rather than carrying one.
    let ipv6 = described["DnsIpv6Addrs"].as_array().map_or(0, Vec::len);
    assert_eq!(
        ipv6, 0,
        "case {case:?}: expected an IPv4 directory to report no IPv6 DNS address, got \
         {described}"
    );

    // The clock's own two timestamps: both reported, and the stage was last updated no
    // earlier than the directory was created.
    let launched = instant(described, "LaunchTime", case);
    let stage_updated = instant(described, "StageLastUpdatedDateTime", case);
    assert!(
        stage_updated >= launched,
        "case {case:?}: expected the stage to have been updated no earlier than the launch, \
         got launch {launched} and stage update {stage_updated}"
    );

    // The password a create is called with is not part of the directory, so nothing the
    // reporting call answers carries it.
    let rendered = described.to_string();
    assert!(
        !rendered.contains(PASSWORD),
        "case {case:?}: expected the description to carry no copy of the password, got \
         {described}"
    );
}

/// RULE: the whole life of a Managed Microsoft AD this service places in a VPC is ONE walk
/// that a client drives with the reporting operation while the clock advances it: the create
/// is answered while the directory is still being built, so the stages the client reads before
/// it serves are the modelled create chain's, in the order that chain declares them; from the
/// stage it serves in, every member of its description is computed from the create's own
/// request and from what the services that OWN its network hold for it — one interface per
/// chosen subnet, behind the one group provisioned for its controllers; and the teardown a
/// delete starts is reported through the modelled teardown chain and ends with the account
/// holding NOTHING for the id — the reporting call filtered by it is refused as an unresolved
/// filter value exactly as one naming an id the account was never issued is, the unfiltered
/// inventory does not name it, a call whose subject has to be a live directory is refused for an
/// id that resolves to none, and the owner of network interfaces holds none of its interfaces.
///
/// The rows differ along what the create fixes and what the service derives from it: the
/// edition (and so the size), whether the short name, the description and the network type
/// were given or left to the service, and which pair of the account's subnets the servers are
/// placed in — and in which order the create names them.
#[tokio::test]
async fn the_managed_microsoft_ad_chain_from_create_to_absence_is_one_walk() {
    let network = network().await;
    let router = &network.router;
    let ec2 = ec2_client(&EmbeddedEmulator::from_router(router.clone()));
    let vpc_block = block_of_vpc(&ec2, &network.vpc).await;

    let rows = vec![
        ChainRow {
            case: "a Standard edition with every optional member given",
            name: "chainone.example.com",
            edition: Some("Standard"),
            short_name: Some("CHAINONE"),
            description: Some("the first row of the chain"),
            network_type: Some("IPv4"),
            subnets: vec![network.client[0].clone(), network.client[1].clone()],
            never_issued: "d-0000000000",
        },
        ChainRow {
            case: "an edition, short name, description and network type all left to the service",
            name: "chaintwo.example.com",
            edition: None,
            short_name: None,
            description: None,
            network_type: None,
            subnets: vec![network.client[1].clone(), network.client[2].clone()],
            never_issued: "d-ffffffffff",
        },
        ChainRow {
            case: "an Enterprise edition in a /28 and a /20 named in that order",
            name: "chainthree.example.com",
            edition: Some("Enterprise"),
            short_name: Some("CHAIN-3"),
            description: None,
            network_type: Some("IPv4"),
            subnets: vec![network.client[2].clone(), network.client[3].clone()],
            never_issued: "d-1234abcdef",
        },
    ];

    // Every create is answered BEFORE its directory is in service, which is what a client that
    // polls straight after the call observes: a stage of the chain the build runs through,
    // never the one a directory in service carries.
    let mut walked: Vec<(String, Vec<String>)> = Vec::new();
    for row in &rows {
        let directory_id = create_microsoft_ad(router, row.body(&network.vpc), row.case).await;
        let accepted = directory_stage(router, &directory_id, row.case).await;
        assert!(
            CREATE_CHAIN[..CREATE_CHAIN.len() - 1].contains(&accepted.as_str()),
            "case {case:?}: expected the create to answer while the directory was still being \
             built, got stage {accepted:?}",
            case = row.case
        );
        walked.push((directory_id, vec![accepted]));
    }

    for (row, (directory_id, walk)) in rows.iter().zip(walked.iter_mut()) {
        // The build ends on the clock alone: the reporting operation is polled the way a
        // client's waiter polls it, and every stage it reads on the way is collected.
        poll_until!(row.case, "the directory to report itself in service", {
            let stage = directory_stage(router, directory_id, row.case).await;
            if walk.last() != Some(&stage) {
                walk.push(stage.clone());
            }
            (
                (stage == STAGE_ACTIVE).then_some(stage.clone()),
                format!("stage {stage:?}"),
            )
        });
        assert_walk_of(walk, &CREATE_CHAIN, row.case);
        assert_eq!(
            walk.last().map(String::as_str),
            Some(STAGE_ACTIVE),
            "case {case:?}: expected the walk the create owes to end in service, got {walk:?}",
            case = row.case
        );
    }

    for (row, (directory_id, _)) in rows.iter().zip(walked.iter()) {
        let case = row.case;
        let described = describe_one(router, directory_id, case).await;
        assert_settled_description(&described, row, directory_id);

        // The placement is the one the create named, with the zones the OWNER of subnets
        // reports for those very subnets.
        let placement = &described["VpcSettings"];
        assert_eq!(
            placement["VpcId"],
            json!(network.vpc),
            "case {case:?}: expected the VPC the create named, got {described}"
        );
        assert_eq!(
            placement["SubnetIds"],
            json!(row.subnet_ids()),
            "case {case:?}: expected the subnets the create named, in that order, got \
             {described}"
        );
        let zones: BTreeSet<String> = placement["AvailabilityZones"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected AvailabilityZones, got {described}"))
            .iter()
            .map(|zone| zone.as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            zones,
            row.zones(),
            "case {case:?}: expected the zones the chosen subnets sit in, got {described}"
        );
        assert_eq!(
            zones.len(),
            2,
            "case {case:?}: expected a Managed Microsoft AD to span two zones, got {zones:?}"
        );

        // The addresses the directory serves DNS at are the addresses of the interfaces the
        // OWNER of network interfaces holds for it — one per chosen subnet, inside the VPC's
        // own block, each behind the group the placement reports.
        let group_id = string(placement, "SecurityGroupId", case);
        let interfaces = directory_interfaces(&ec2, directory_id, case).await;
        assert_eq!(
            interfaces.len(),
            row.subnets.len(),
            "case {case:?}: expected one interface per chosen subnet, got {interfaces:?}"
        );
        assert_eq!(
            subnets_of(&interfaces),
            row.subnet_ids().into_iter().collect::<BTreeSet<String>>(),
            "case {case:?}: expected the interfaces in the chosen subnets, got {interfaces:?}"
        );
        let addresses = addresses_of(&interfaces);
        assert_eq!(
            dns_addresses(&described, case),
            addresses,
            "case {case:?}: expected the DNS addresses to be the interfaces' own, got \
             {described} against {interfaces:?}"
        );
        for address in &addresses {
            assert_address_in(address, &vpc_block, case);
        }
        for interface in &interfaces {
            assert!(
                interface
                    .groups()
                    .iter()
                    .any(|group| group.group_id() == Some(group_id.as_str())),
                "case {case:?}: expected every interface to sit behind {group_id}, got \
                 {interface:?}"
            );
        }

        // That group is the one the owner of security groups holds for THIS directory's
        // controllers, in the VPC the subnets belong to, and every rule admitting traffic to
        // it is scoped to that VPC's block.
        let group = group_reported_by_ec2(&ec2, &group_id, case).await;
        assert_eq!(
            group.group_name(),
            Some(format!("{directory_id}_controllers").as_str()),
            "case {case:?}: expected the group to be named for the directory's controllers, \
             got {group:?}"
        );
        assert_eq!(
            group.vpc_id(),
            Some(network.vpc.as_str()),
            "case {case:?}: expected the group in the VPC the subnets belong to, got {group:?}"
        );
        assert!(
            !group.ip_permissions().is_empty(),
            "case {case:?}: expected the group to admit the directory's traffic, got {group:?}"
        );
        for permission in group.ip_permissions() {
            for range in permission.ip_ranges() {
                assert_eq!(
                    range.cidr_ip(),
                    Some(vpc_block.as_str()),
                    "case {case:?}: expected every admitted range to be the VPC's own block, \
                     got {permission:?}"
                );
            }
        }
    }

    // The delete is ACCEPTED, not finished: the account names the directory through the
    // stages its teardown owes and stops naming it once that chain has run out.
    for (row, (directory_id, _)) in rows.iter().zip(walked.iter()) {
        let case = row.case;
        delete(router, directory_id, case).await;

        // The stage the account's own inventory reports for it on the first look after the
        // delete, read through the reader the teardown suite owns: the teardown's own first
        // stage, because the record is still there while its resources are being released.
        let teardown = stage_in_the_inventory(router, directory_id, case).await;
        assert_eq!(
            teardown.as_deref(),
            Some(TEARDOWN_STAGES[0]),
            "case {case:?}: expected the account's inventory to name the teardown's first stage \
             for the deleted directory, got {teardown:?}"
        );

        // The chain then runs out, and the account stops naming the directory at all.
        await_teardown(router, directory_id, case).await;

        // Once that chain has run out the account holds no directory under the id, so the
        // reporting call filtered by it is refused as the unresolved filter value it has
        // become — in the same words as the same call filtered by an id no directory was ever
        // minted under.
        for unresolved in [directory_id, row.never_issued] {
            refused_with(
                router,
                "DescribeDirectories",
                json!({ "DirectoryIds": [unresolved] }),
                &invalid_directory_ids(&[unresolved]),
                &format!("{case}, the unresolved filter value {unresolved}"),
            )
            .await;
        }

        // And every call whose subject has to be a directory the account HOLDS is refused for
        // the gone id with the other sentence.
        for (operation, body) in [
            ("DeleteDirectory", json!({ "DirectoryId": directory_id })),
            ("GetSnapshotLimits", json!({ "DirectoryId": directory_id })),
        ] {
            refused_with(
                router,
                operation,
                body,
                &does_not_exist(directory_id),
                case,
            )
            .await;
        }

        // The unfiltered inventory does not name it either, and the interfaces its servers
        // answered on are gone from the service that owns them.
        let inventory = ok(router, "DescribeDirectories", json!({}), case).await;
        assert!(
            descriptions(&inventory, case)
                .iter()
                .all(|described| string(described, "DirectoryId", case) != *directory_id),
            "case {case:?}: expected the inventory not to name the deleted directory, got \
             {inventory}"
        );
        assert_eq!(
            directory_interfaces(&ec2, directory_id, case).await.len(),
            0,
            "case {case:?}: expected the directory's interfaces to be released"
        );
    }
}

/// How long a client's own waiter leaves between looks at a create it is waiting out.
///
/// A client polls a provisioning call at HUMAN intervals — seconds between looks, not
/// milliseconds — so a stage of the chain a create owes is reachable by that client only if
/// the stage lasts at least that long. This is the cadence the case below polls at, and it
/// is deliberately coarse against the spans this service publishes: a transient stage that
/// only a tighter poll can catch is a stage no client reads, and every refusal the service
/// states from it is unreachable.
const CLIENT_CADENCE: Duration = Duration::from_secs(1);

/// How many such looks a case takes before giving up: a generous bound on a chain that
/// never settles rather than a wait for a known duration, so no outcome depends on how fast
/// the host runs.
const CLIENT_LOOKS: usize = 120;

/// The `Type` of LDAP security a client asks for, from the modelled `LDAPSType` enum
/// (`smithy_query(query="shape", shape="LDAPSType")` answers `["Client"]`).
const LDAPS_TYPE_CLIENT: &str = "Client";

/// The administrator account a directory is created with, from
/// `CreateMicrosoftADRequest$Password`'s own documentation: "The password for the default
/// administrative user named `Admin`".
const ADMINISTRATOR: &str = "Admin";

/// A password the modelled `ResetUserPasswordRequest$NewPassword` length admits and the
/// directory's own policy accepts.
const NEW_PASSWORD: &str = "Sim2Real-Cadence-Pw1!";

/// A `CertificateData` body that is not a certificate at all, long enough to be well inside
/// the modelled `@length 1..8192` bound, so what refuses it is its CONTENT.
const NOT_A_PEM: &str = "not-a-pem-not-a-pem-not-a-pem-not-a-pem-not-a-pem-";

/// The tag every row's create carries, so a refused tag write is visible as a change to what
/// the directory already holds.
const CREATE_TIME_TAG: (&str, &str) = ("owner", "provisioning");

/// The tag a caller tries to add while the directory is still being built.
const LATE_TAG: (&str, &str) = ("late", "during-the-build");

/// Assert that every write the build stage gates is REACHABLE from `stage` — refused with
/// the modelled error class and the sentence its own family states — and that each refusal
/// left the directory exactly as it found it.
///
/// The rows are the whole gated surface of a fresh directory: its tags, its LDAP security,
/// its certificate inventory (both a body that is not a certificate, which is judged before
/// the stage is, and one that is, which the stage refuses) and its users' passwords. Each
/// family states its own sentence, so the one gate cannot be read as one message.
async fn the_gated_writes_are_refused_from(
    router: &MultiServiceRouter,
    directory_id: &str,
    stage: &str,
    pem: &str,
    case: &str,
) {
    // (the operation, its body, the modelled error class, the sentence that class states)
    let rows: [(&str, Value, &str, String); 5] = [
        (
            "AddTagsToResource",
            json!({
                "ResourceId": directory_id,
                "Tags": [{ "Key": LATE_TAG.0, "Value": LATE_TAG.1 }]
            }),
            "ClientException",
            format!(
                "The operation is not supported for directories in this state. Directory \
                 Status: {stage}"
            ),
        ),
        (
            "EnableLDAPS",
            json!({ "DirectoryId": directory_id, "Type": LDAPS_TYPE_CLIENT }),
            "DirectoryUnavailableException",
            format!("Directory: '{directory_id}' is not available for LDAPS operation."),
        ),
        (
            "RegisterCertificate",
            json!({
                "DirectoryId": directory_id,
                "CertificateData": NOT_A_PEM,
                "Type": TYPE_CLIENT_LDAPS
            }),
            "InvalidCertificateException",
            format!(
                "Certificate is not valid. Could not register the certificate with the \
                 directory {directory_id}"
            ),
        ),
        (
            "RegisterCertificate",
            json!({
                "DirectoryId": directory_id,
                "CertificateData": pem,
                "Type": TYPE_CLIENT_LDAPS
            }),
            "DirectoryUnavailableException",
            directory_unavailable(directory_id),
        ),
        (
            "ResetUserPassword",
            json!({
                "DirectoryId": directory_id,
                "UserName": ADMINISTRATOR,
                "NewPassword": NEW_PASSWORD
            }),
            "DirectoryUnavailableException",
            format!("Could not reset user password as directory: {directory_id} is not in Active state."),
        ),
    ];
    for (operation, body, code, sentence) in rows {
        refused_stating(
            router,
            operation,
            body,
            code,
            &sentence,
            &format!("{case}: {operation} from {stage}"),
        )
        .await;
    }

    // What the refusals left behind: the tag the create came with and no other, no LDAP
    // security setting, and no registration — a gate that refused and wrote would show here.
    let held = tag_map(
        &ok(
            router,
            "ListTagsForResource",
            json!({ "ResourceId": directory_id }),
            case,
        )
        .await,
        case,
    );
    let expected: BTreeMap<String, String> = [(
        CREATE_TIME_TAG.0.to_string(),
        CREATE_TIME_TAG.1.to_string(),
    )]
    .into_iter()
    .collect();
    assert_eq!(
        held, expected,
        "case {case:?}: expected the refused tag write to leave only the create-time tag \
         from {stage}, got {held:?}"
    );

    let settings = ok(
        router,
        "DescribeLDAPSSettings",
        json!({ "DirectoryId": directory_id, "Type": LDAPS_TYPE_CLIENT }),
        case,
    )
    .await;
    let reported = settings["LDAPSSettingsInfo"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        reported.is_empty(),
        "case {case:?}: expected the refused enable to leave no LDAPS setting from {stage}, \
         got {settings}"
    );

    let registrations = listed(router, directory_id, case).await;
    assert!(
        registrations.is_empty(),
        "case {case:?}: expected the refused registrations to store nothing from {stage}, \
         got {registrations:?}"
    );
}

/// RULE: each stage of the chain a create owes DWELLS one whole clock-owed transition span,
/// so a client that polls the create the way a waiter does — looking again seconds apart —
/// reads every transient stage of the chain in order instead of skipping over it, and every
/// write that stage gates is reachable from it: refused with the error class and the
/// sentence its own family states, changing nothing. Once the chain ends, the same write is
/// served.
#[tokio::test]
async fn a_create_polled_at_a_clients_cadence_reads_the_build_stage_and_its_refusals() {
    let router = service();

    // Built before the creates below, so generating a key pair cannot eat into the stage the
    // rows are asserted in.
    let (pem, _) = certificate_pem(Some("cadence.example.com"), (2035, 3, 4));

    // The rows span the directory types a fresh directory's gated surface applies to — Simple
    // AD and Managed Microsoft AD at both of its editions — so what the waiter reads is a rule
    // about a directory build rather than about one create. Each carries one tag, which is
    // what a refused tag write must leave untouched.
    let rows: [(&str, &str, Value); 3] = [
        (
            "a Simple AD directory",
            "CreateDirectory",
            minimal_create("simple.cadence.example.com"),
        ),
        (
            "a Managed Microsoft AD directory, default edition",
            "CreateMicrosoftAD",
            minimal_microsoft_ad("managed.cadence.example.com"),
        ),
        (
            "a Managed Microsoft AD directory, Standard",
            "CreateMicrosoftAD",
            {
                let mut body = minimal_microsoft_ad("standard.cadence.example.com");
                body["Edition"] = json!("Standard");
                body
            },
        ),
    ];

    let mut created: Vec<(&str, String)> = Vec::new();
    for (case, operation, mut body) in rows {
        body["Tags"] = json!([{ "Key": CREATE_TIME_TAG.0, "Value": CREATE_TIME_TAG.1 }]);
        let answer = ok(&router, operation, body, case).await;
        created.push((case, string(&answer, "DirectoryId", case)));
    }

    // What each row's waiter has read so far, consecutive repeats collapsed: the stages the
    // chain is OBSERVED in at a client's cadence, in the order it was observed in.
    let mut walked: Vec<Vec<String>> = vec![Vec::new(); created.len()];
    // Whether the row's gated writes have been exercised from the build stage yet.
    let mut gated: Vec<bool> = vec![false; created.len()];

    for _ in 0..CLIENT_LOOKS {
        for (at, (case, directory_id)) in created.iter().enumerate() {
            let stage = directory_stage(&router, directory_id, case).await;
            if walked[at].last().map(String::as_str) != Some(stage.as_str()) {
                walked[at].push(stage.clone());
            }
            // The stage the build runs in is the one a client acts on, so the gate is
            // exercised the moment that client reads it — not after a span this case would
            // have to know.
            if stage == STAGE_CREATING && !gated[at] {
                the_gated_writes_are_refused_from(&router, directory_id, &stage, &pem, case).await;
                gated[at] = true;
            }
        }
        if walked
            .iter()
            .all(|seen| seen.last().map(String::as_str) == Some(STAGE_ACTIVE))
        {
            break;
        }
        tokio::time::sleep(CLIENT_CADENCE).await;
    }

    for (at, (case, directory_id)) in created.iter().enumerate() {
        let seen: Vec<&str> = walked[at].iter().map(String::as_str).collect();
        assert_eq!(
            seen,
            vec![STAGE_REQUESTED, STAGE_CREATING, STAGE_ACTIVE],
            "case {case:?}: expected a waiter looking every {CLIENT_CADENCE:?} to read every \
             stage of the chain in order, it read {seen:?}"
        );
        assert!(
            gated[at],
            "case {case:?}: expected the build stage to be reachable at a client's cadence, \
             so its refusals could be exercised"
        );

        // The gate is the STAGE and nothing else: the tag write the build refused is served
        // once the chain has ended, and the directory reports what it stored.
        ok(
            &router,
            "AddTagsToResource",
            json!({
                "ResourceId": directory_id,
                "Tags": [{ "Key": LATE_TAG.0, "Value": LATE_TAG.1 }]
            }),
            case,
        )
        .await;
        let held = tag_map(
            &ok(
                &router,
                "ListTagsForResource",
                json!({ "ResourceId": directory_id }),
                case,
            )
            .await,
            case,
        );
        assert_eq!(
            held.get(LATE_TAG.0).map(String::as_str),
            Some(LATE_TAG.1),
            "case {case:?}: expected the tag the build refused to land once the directory is \
             in service, got {held:?}"
        );
    }
}

/// The `TrustState` `DescribeTrusts` reports for the one relationship `trust_id`, or `None`
/// once this service holds none under that id — the listing filtered by a relationship it does
/// not hold is REFUSED with the modelled `EntityDoesNotExistException` (HTTP 400) rather than
/// answered with an empty page, which is how a delete-and-wait client reads the end of a
/// teardown. THE one reader of a trust's state in this suite, so every case asks the question
/// the one way; the error CLASS is checked, so no other refusal can be read as a teardown that
/// has ended.
async fn held_trust_state(
    router: &MultiServiceRouter,
    trust_id: &str,
    case: &str,
) -> Option<String> {
    let (status, parsed) = call(router, "DescribeTrusts", json!({ "TrustIds": [trust_id] })).await;
    if status == 400 {
        let wire_type = parsed["__type"].as_str().unwrap_or_default();
        assert!(
            wire_type.contains(ENTITY_DOES_NOT_EXIST),
            "case {case:?}: expected a listing filtered by a relationship this service does not \
             hold to be refused {ENTITY_DOES_NOT_EXIST}, got {parsed}"
        );
        return None;
    }
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeTrusts to answer for {trust_id}, got {status} with \
         {parsed}"
    );
    Some(string(&parsed["Trusts"][0], "TrustState", case))
}

/// RULE: a state transition this service owes to the clock falls due a fixed span after the
/// CALL that started it and is materialised from the instant that call stored, so a read
/// neither drives the chain nor postpones it: of two records whose chains were started in
/// order, the one started FIRST reports its settled value by the time the one started second
/// does, even though nothing read it in between — and the read a client takes straight after
/// its own call still finds the transient value the chain starts in, which is what keeps that
/// value and the refusals it gates reachable.
///
/// The rows differ along the create that starts the chain, and so along the directory type
/// whose stage chain is walked.
#[tokio::test]
async fn a_directory_stage_chain_falls_due_from_the_call_and_not_from_a_read() {
    let router = service();

    // (the case, the operation that starts the chain, the body of the EARLIER create, the body
    // of the LATER one)
    let rows: [(&str, &str, Value, Value); 2] = [
        (
            "a Simple AD create",
            "CreateDirectory",
            minimal_create("earlier.simple.example.com"),
            minimal_create("later.simple.example.com"),
        ),
        (
            "a Managed Microsoft AD create",
            "CreateMicrosoftAD",
            minimal_microsoft_ad("earlier.managed.example.com"),
            minimal_microsoft_ad("later.managed.example.com"),
        ),
    ];

    for (case, operation, earlier_body, later_body) in rows {
        // The EARLIER chain is started first and then left alone: nothing reads that directory
        // until the later one has settled, so no read of it can be what advances it.
        let earlier = string(
            &ok(&router, operation, earlier_body, case).await,
            "DirectoryId",
            case,
        );
        let later = string(
            &ok(&router, operation, later_body, case).await,
            "DirectoryId",
            case,
        );

        // The span is not zero: the read a client takes straight after its own call still finds
        // a stage of the chain the build runs through.
        let accepted = directory_stage(&router, &later, case).await;
        assert!(
            CREATE_CHAIN[..CREATE_CHAIN.len() - 1].contains(&accepted.as_str()),
            "case {case:?}: expected the create to answer while the directory was still being \
             built, got stage {accepted:?}"
        );

        poll_until!(case, "the later directory to report itself in service", {
            let stage = directory_stage(&router, &later, case).await;
            (
                (stage == STAGE_ACTIVE).then_some(stage.clone()),
                format!("stage {stage:?}"),
            )
        });

        // ONE read of the earlier directory, its first since the create: that chain fell due
        // before the later one's, so it has already run to its end with no read of its own.
        let unread = directory_stage(&router, &earlier, case).await;
        assert_eq!(
            unread, STAGE_ACTIVE,
            "case {case:?}: expected the directory created FIRST to be in service by the time \
             the one created after it is, with no read of its own, got stage {unread:?}"
        );
    }
}

/// RULE: the chain a teardown owes falls due from the instant of the DELETE that started it,
/// not from a read — so of two directories deleted in order, the one deleted FIRST is further
/// along its chain than the one deleted after it, with no read of its own in between, and the
/// account stops naming each of them once its own chain has run out.
#[tokio::test]
async fn a_directory_teardown_falls_due_from_the_call_that_ordered_it() {
    let router = service();
    let case = "a directory teardown";
    let earlier = directory_in_service(&router, "earlier.teardown.example.com", case).await;
    let later = directory_in_service(&router, "later.teardown.example.com", case).await;

    // Both teardowns are started, in that order, before either record is read again.
    delete(&router, &earlier, case).await;
    delete(&router, &later, case).await;

    // The FIRST read of each, with nothing waited for and no earlier read of its own: both are
    // still named, in the first stage of the chain their deletes started.
    for (which, directory_id) in [("the later", &later), ("the earlier", &earlier)] {
        let named = stage_in_the_inventory(&router, directory_id, case).await;
        assert_eq!(
            named.as_deref(),
            Some(TEARDOWN_STAGES[0]),
            "case {case:?}: expected {which} directory to report the teardown's first stage on \
             the first read after its delete, got {named:?}"
        );
    }

    // The chain of the directory deleted FIRST runs out first: by the time it has, the one
    // deleted after it is still being taken away, with no read of its own having moved it.
    await_teardown(&router, &earlier, case).await;
    let still = stage_in_the_inventory(&router, &later, case).await;
    assert!(
        still.is_none() || still.as_deref().is_some_and(|stage| TEARDOWN_STAGES.contains(&stage)),
        "case {case:?}: expected the directory deleted second to be somewhere in its own \
         teardown, got {still:?}"
    );

    // And once each chain has run out the account holds no directory under the id at all: a
    // reporting call filtered by it is refused as an unresolved filter value.
    await_teardown(&router, &later, case).await;
    for (which, directory_id) in [("the later", &later), ("the earlier", &earlier)] {
        refused_with(
            &router,
            "DescribeDirectories",
            json!({ "DirectoryIds": [directory_id] }),
            &invalid_directory_ids(&[directory_id]),
            &format!("{case}, {which} directory"),
        )
        .await;
    }
}

/// RULE: of the trust state machine, the clock owes the ONE transition whose outcome the call
/// did not settle — the `Creating` a create answers in, which settles on `Created` once a peer
/// is resolved for the remote domain — and it falls due a fixed span after ITS OWN call, so of
/// two relationships created in order the first is settled by the time the second is, with no
/// read of its own in between, and the state the create answers in is still readable straight
/// after it. The calls that settle their own outcome leave nothing to fall due: a verification
/// and a delete are already done when they answer, so the FIRST read after each reports what
/// it settled.
///
/// The legs differ along the call that starts the transition and the state it settles on; the
/// two relationships of each leg differ along the remote domain they are established with.
#[tokio::test]
async fn the_trust_state_chain_settles_from_the_call_and_not_from_a_read() {
    let router = service();
    let case = "the trust state machine";
    let directory_id = directory_in_service(&router, "trustclock.example.com", case).await;

    // Two relationships on the one directory, each to its own remote domain, so each leg below
    // has an EARLIER and a LATER transition of the same kind to compare.
    let mut created: Vec<String> = Vec::new();
    for remote_domain_name in ["earlier.peer.example.com", "later.peer.example.com"] {
        let answer = ok(
            &router,
            "CreateTrust",
            json!({
                "DirectoryId": &directory_id,
                "RemoteDomainName": remote_domain_name,
                "TrustPassword": TRUST_PASSWORD,
                "TrustDirection": "Two-Way",
            }),
            case,
        )
        .await;
        created.push(string(&answer, "TrustId", case));
    }
    let (earlier, later) = (created[0].clone(), created[1].clone());

    // The create's own leg: the state it answers in is the transient one a client reading
    // straight afterwards finds, and the clock settles it from the instant of the call.
    let accepted = held_trust_state(&router, &later, case).await;
    assert_eq!(
        accepted.as_deref(),
        Some(TRUST_STATE_CREATING),
        "case {case:?}: expected the create to answer while the relationship was still in \
         {TRUST_STATE_CREATING}, got {accepted:?}"
    );
    poll_until!(case, "the later relationship to settle", {
        let state = held_trust_state(&router, &later, case).await;
        (
            (state.as_deref() == Some(TRUST_STATE_CREATED)).then_some(()),
            format!("state {state:?}"),
        )
    });
    // ONE read of the earlier relationship, its first since its create: that transition fell
    // due before the later one's, so it has already settled.
    let unread = held_trust_state(&router, &earlier, case).await;
    assert_eq!(
        unread.as_deref(),
        Some(TRUST_STATE_CREATED),
        "case {case:?}: expected the relationship created FIRST to have settled by the time the \
         one created after it has, with no read of its own, got {unread:?}"
    );

    // (the leg, the call that settles its own outcome, and the state the first read after it
    // reports — `None` meaning the relationship has left this service altogether)
    let legs: [(&str, &str, Option<&str>); 2] = [
        ("the verify", "VerifyTrust", Some(TRUST_STATE_VERIFIED)),
        ("the delete", "DeleteTrust", None),
    ];

    for (leg, operation, settled) in legs {
        let case = format!("{case}: {leg}");
        for started in [&earlier, &later] {
            ok(&router, operation, json!({ "TrustId": started }), &case).await;
            // The FIRST read after the call, with nothing waited for: the call settled its own
            // outcome, so there is no transient state between it and what it reports.
            let observed = held_trust_state(&router, started, &case).await;
            assert_eq!(
                observed.as_deref(),
                settled,
                "case {case:?}: expected the first read after the call to report {settled:?}, \
                 got {observed:?}"
            );
        }
    }
}

/// The instant a description reports for `member`, as the wire renders a timestamp: seconds
/// since the epoch, fraction included.
fn reported_instant(described: &Value, member: &str, case: &str) -> f64 {
    described[member]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} instant, got {described}"))
}

/// RULE: a client whose only readiness signal is `DescribeDirectories` reaches the SETTLED
/// stage of a Managed Microsoft AD by polling that read alone — the stage the create answered
/// in is transient, the walk ends on the serving one, and `StageLastUpdatedDateTime` has moved
/// past the directory's `LaunchTime` by the time it does — and the configuration behind that
/// gate keeps the ORDER of the address list it was given: `DnsIpAddrs` is a plain list with no
/// `@uniqueItems` (`smithy_query(query="shape",shape="ConditionalForwarder")`), so its member
/// order is part of the stored representation and `DescribeConditionalForwarders` reports it
/// element for element, neither sorted nor de-duplicated.
///
/// The rows differ along what the rule generalises over: how many addresses the list carries,
/// how its submitted order relates to a sorted one (unsorted, descending, ascending), whether
/// lexical and numeric order of the addresses disagree, and whether the list repeats an
/// address — none of which the representation may change.
#[tokio::test]
async fn a_polled_directory_serves_forwarders_that_keep_their_submitted_address_order() {
    let router = service();
    let case = "a forwarder configured once the polled directory settled";
    // The whole first half of the rule: the create answers in a transient stage and the poll
    // reaches the serving one ([`directory_in_service`]).
    let directory_id = directory_in_service(&router, "forwarderorder.example.com", case).await;

    let settled = describe_one(&router, &directory_id, case).await;
    assert_eq!(
        settled["Stage"],
        json!(STAGE_ACTIVE),
        "case {case:?}: expected the polled directory to report the serving stage, got {settled}"
    );
    let launched_at = reported_instant(&settled, "LaunchTime", case);
    let stage_reached_at = reported_instant(&settled, "StageLastUpdatedDateTime", case);
    assert!(
        stage_reached_at > launched_at,
        "case {case:?}: expected the stage to have been updated after the directory was \
         launched, got StageLastUpdatedDateTime {stage_reached_at} and LaunchTime {launched_at}"
    );

    // Reading again changes neither the stage nor the instant it was reached: the walk is the
    // clock's, not the reader's.
    let read_again = describe_one(&router, &directory_id, case).await;
    assert_eq!(
        (
            read_again["Stage"].clone(),
            reported_instant(&read_again, "StageLastUpdatedDateTime", case)
        ),
        (settled["Stage"].clone(), stage_reached_at),
        "case {case:?}: expected a second read of a settled directory to report the same stage \
         at the same instant, got {read_again}"
    );

    // (the row, the remote domain the forwarder points at, the addresses as the request lists
    // them). Every address is from a documentation range, and no row is sorted the same way as
    // its neighbour.
    let rows: [(&str, &str, &[&str]); 6] = [
        (
            "a list in no sorted order at all",
            "unsorted.example.com",
            &["198.51.100.11", "198.51.100.5", "198.51.100.200"],
        ),
        (
            "a list in descending order",
            "descending.example.com",
            &["203.0.113.30", "203.0.113.20", "203.0.113.10"],
        ),
        (
            "a list in ascending order",
            "ascending.example.com",
            &["192.0.2.10", "192.0.2.20", "192.0.2.30"],
        ),
        (
            "one address alone",
            "single.example.com",
            &["192.0.2.1"],
        ),
        (
            "a list whose lexical and numeric orders disagree",
            "lexical.example.com",
            &["192.0.2.9", "192.0.2.10", "192.0.2.100", "192.0.2.1"],
        ),
        (
            "a list that names one address twice",
            "repeated.example.com",
            &["192.0.2.7", "192.0.2.8", "192.0.2.7"],
        ),
    ];

    for (row, remote_domain_name, addresses) in rows {
        let row_case = format!("{case}: {row}");
        let created = ok(
            &router,
            "CreateConditionalForwarder",
            json!({
                "DirectoryId": &directory_id,
                "RemoteDomainName": remote_domain_name,
                "DnsIpAddrs": addresses,
            }),
            &row_case,
        )
        .await;
        assert_eq!(
            created,
            json!({}),
            "case {row_case:?}: expected the create to answer an empty result, got {created}"
        );

        let answer = ok(
            &router,
            "DescribeConditionalForwarders",
            json!({
                "DirectoryId": &directory_id,
                "RemoteDomainNames": [remote_domain_name],
            }),
            &row_case,
        )
        .await;
        let reported = answer["ConditionalForwarders"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {row_case:?}: expected ConditionalForwarders, got {answer}")
            })
            .clone();
        assert_eq!(
            reported.len(),
            1,
            "case {row_case:?}: expected exactly one forwarder for {remote_domain_name}, got \
             {reported:?}"
        );
        let forwarder = &reported[0];
        assert_eq!(
            forwarder["RemoteDomainName"],
            json!(remote_domain_name),
            "case {row_case:?}: expected the submitted remote domain to be reported back, got \
             {forwarder}"
        );
        let answered: Vec<String> = forwarder["DnsIpAddrs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {row_case:?}: expected DnsIpAddrs, got {forwarder}"))
            .iter()
            .map(|address| address.as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            answered,
            addresses
                .iter()
                .map(|address| (*address).to_string())
                .collect::<Vec<String>>(),
            "case {row_case:?}: expected the submitted addresses element for element in the \
             submitted order, got {answered:?}"
        );
    }
}

/// The `TrustState` of the modelled enum a relationship whose creation could not establish
/// the Amazon Web Services side settles on
/// (`smithy_query(query="shape", shape="TrustState")`).
const TRUST_STATE_FAILED: &str = "Failed";

/// What the subject of a settling call is — and so the state it was in when that call was
/// made.
///
/// Every subject here is a RELATIONSHIP: a directory's delete belongs to the other side of
/// this rule — it is ACCEPTED rather than settled, because the directory's resources are
/// still being released when it answers, and the chain it owes is pinned by
/// [`a_directory_teardown_falls_due_from_the_call_that_ordered_it`] and by the teardown's own
/// suite (`crate::directory_deletion`).
#[derive(Clone, Copy, Debug)]
enum SettlingSubject {
    /// A relationship whose create resolved a peer for its remote domain, polled until it
    /// reports the state that create settled on.
    EstablishedTrust,
    /// A relationship whose create could NOT resolve a peer, polled until it reports the
    /// failure that create settled on.
    FailedTrust,
}

/// What the FIRST reporting call after a settling call has to report.
#[derive(Clone, Copy, Debug)]
enum Settles {
    /// This `TrustState`, for the relationship the call was made about.
    TrustState(&'static str),
    /// Nothing at all: the account holds no record under the id any more.
    Gone,
}

/// One row of the settling table: the call under test, the subject it is made about, and what
/// the first look after it reports.
struct SettlingRow {
    case: &'static str,
    subject: SettlingSubject,
    operation: &'static str,
    settles: Settles,
}

/// The table: the rows differ along the call that settles its own outcome, what it settles
/// about the relationship it names, and the state that relationship was in when the call was
/// made.
fn settling_rows() -> [SettlingRow; 3] {
    [
        SettlingRow {
            case: "a verification of an established relationship",
            subject: SettlingSubject::EstablishedTrust,
            operation: "VerifyTrust",
            settles: Settles::TrustState(TRUST_STATE_VERIFIED),
        },
        SettlingRow {
            case: "a delete of an established relationship",
            subject: SettlingSubject::EstablishedTrust,
            operation: "DeleteTrust",
            settles: Settles::Gone,
        },
        SettlingRow {
            case: "a delete of a relationship whose create established nothing",
            subject: SettlingSubject::FailedTrust,
            operation: "DeleteTrust",
            settles: Settles::Gone,
        },
    ]
}

/// `CreateTrust` on `directory_id` for `remote_domain_name`, answering the minted `TrustId`.
async fn trust_on(
    router: &MultiServiceRouter,
    directory_id: &str,
    remote_domain_name: &str,
    case: &str,
) -> String {
    let answer = ok(
        router,
        "CreateTrust",
        json!({
            "DirectoryId": directory_id,
            "RemoteDomainName": remote_domain_name,
            "TrustPassword": TRUST_PASSWORD,
            "TrustDirection": "Two-Way",
        }),
        case,
    )
    .await;
    string(&answer, "TrustId", case)
}

/// RULE: this service leaves a transition to the CLOCK only where it still has work
/// outstanding whose outcome the call did not settle. A call that CONFIRMS a relationship
/// this service already holds, or that takes one away with nothing left working on it,
/// settles its whole outcome inside the call — so the FIRST reporting call after it, with
/// nothing waited for, already reports the settled result, and reading again neither moves it
/// nor brings anything back.
///
/// The counterpart is pinned beside it, because the rule is a line and not a direction: a
/// call whose outcome is still outstanding when it answers still hands a polling client the
/// transient value its chain starts in — a create
/// ([`directory_in_service`] and
/// [`the_trust_state_chain_settles_from_the_call_and_not_from_a_read`]) and a directory's
/// delete ([`a_directory_teardown_falls_due_from_the_call_that_ordered_it`]) alike.
#[tokio::test]
async fn a_call_that_settles_its_own_outcome_is_reported_settled_on_the_first_look() {
    // ONE store for the table, with one directory in service to hold the relationships: every
    // row names a subject of its own — its own remote domain, its own directory — so what a
    // row asserts is that subject's outcome and not the state of the store.
    let router = service();
    let holder = directory_in_service(&router, "corp.example.com", "the holder").await;

    for (index, row) in settling_rows().into_iter().enumerate() {
        let case = row.case;

        // The subject of the call, in the state the row is about.
        let trust_id = match row.subject {
            SettlingSubject::EstablishedTrust => {
                let trust_id =
                    trust_on(&router, &holder, &format!("peer{index}.example.com"), case).await;
                poll_until!(case, "the relationship to report itself created", {
                    let state = held_trust_state(&router, &trust_id, case).await;
                    (
                        (state.as_deref() == Some(TRUST_STATE_CREATED)).then_some(()),
                        format!("state {state:?}"),
                    )
                });
                trust_id
            }
            SettlingSubject::FailedTrust => {
                // A name the IETF reserves as never installed in the global DNS, so no peer
                // can answer for it and the create settles on the modelled failure.
                let trust_id =
                    trust_on(&router, &holder, &format!("nopeer{index}.invalid"), case).await;
                poll_until!(case, "the relationship to report its failure", {
                    let state = held_trust_state(&router, &trust_id, case).await;
                    (
                        (state.as_deref() == Some(TRUST_STATE_FAILED)).then_some(()),
                        format!("state {state:?}"),
                    )
                });
                trust_id
            }
        };

        // The settling call the row names, on that subject.
        ok(&router, row.operation, json!({ "TrustId": &trust_id }), case).await;

        // The first look after it, and a second one: the settled result is there straight
        // away, and reading again changes nothing.
        for look in ["the first look", "a later look"] {
            let case = format!("{case}: {look}");
            let observed = held_trust_state(&router, &trust_id, &case).await;
            match row.settles {
                Settles::TrustState(expected) => assert_eq!(
                    observed.as_deref(),
                    Some(expected),
                    "case {case:?}: expected the state the call settled on, got {observed:?}"
                ),
                Settles::Gone => assert_eq!(
                    observed, None,
                    "case {case:?}: expected the relationship to be gone, got {observed:?}"
                ),
            }
        }

        // The directory holding the relationships is untouched by any of it, so what each row
        // asserts is the subject's own outcome rather than the store emptying.
        let holder_stage = directory_stage(&router, &holder, case).await;
        assert_eq!(
            holder_stage, STAGE_ACTIVE,
            "case {case:?}: expected the directory that held the subject to still be in \
             service, got stage {holder_stage:?}"
        );
    }
}
