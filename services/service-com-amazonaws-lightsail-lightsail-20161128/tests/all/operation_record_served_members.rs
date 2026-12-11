// SPDX-License-Identifier: CC0-1.0

//! The members EVERY Lightsail operation-log entry serves — `operationDetails`,
//! and the `errorCode`/`errorDetails` channel the entries that have one carry —
//! driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed.
//!
//! The rule under test: every `Operation` record this service publishes reports
//! `operationDetails` — "details about the operation" — as the detail that
//! identifies what the call acted WITH beside the resource the entry names:
//!
//! * the counterpart resource's name for a call that joins or separates two
//!   resources (an attach, a detach, an alarm and the resource it watches);
//! * the firewall rule a public-ports call applied, as
//!   `<fromPort>/<protocol>(<addresses>)`;
//! * the call's own name for an object-storage (bucket) call that acts on one
//!   of the bucket's access keys, and the bucket's name for one that acts on the
//!   bucket itself — and those entries also carry `errorCode` and `errorDetails`,
//!   empty while nothing has failed;
//! * and the EMPTY STRING when the call had no second party at all — never an
//!   absent member, so a caller reading the detail of any entry gets a value to
//!   compare rather than a null.
//!
//! The entry a call answers is the entry the log HOLDS: every case reads it back
//! through `GetOperation` by its id and finds the same members.
//!
//! The rows of each table below span what the rule generalises over: which call
//! was made, which of the two resources the entry is keyed to, and — for a
//! firewall rule — the port, the protocol, the address family, the number of
//! addresses, the number of rules in one call, and whether the request named any
//! address at all.

use serde_json::{json, Value};

// The harness and the fixtures this test target already exposes: a sibling suite
// drives the service through the same front door rather than standing up a
// second one.
use crate::disk_attachment::{create_available_disk, create_running_instance, wait_for_instance_state};
use crate::instance_lifecycle::{wait_for_state, Emulator};

/// The zone every zonal resource in this suite is created in.
const ZONE: &str = "us-west-2a";

/// The Region [`ZONE`] is a zone of: a call that addresses a REGIONAL resource
/// of this suite is made there, so it lives where the zonal ones do.
const REGION: &str = "us-west-2";

/// A Linux/Unix blueprint and the smallest plan: neither selects anything about
/// the members an entry serves.
const BLUEPRINT: &str = "amazon_linux_2023";
/// See [`BLUEPRINT`].
const BUNDLE: &str = "nano_3_0";

/// The smallest disk the service accepts
/// (`crate::state::MIN_DISK_SIZE_IN_GB`).
const DISK_SIZE_IN_GB: i64 = 8;

/// The smallest bucket plan: it selects nothing about the members an entry
/// serves.
const BUCKET_BUNDLE: &str = "small_1_0";

/// The detail an entry whose call acted with no second party reports.
const NO_DETAIL: &str = "";

/// Every entry the response `answered` carries, whether the operation answers
/// one record (`operation`) or a list of them (`operations`).
fn entries(case: &str, answered: &Value) -> Vec<Value> {
    if let Some(list) = answered["operations"].as_array() {
        return list.clone();
    }
    let single = answered["operation"].clone();
    assert!(
        single.is_object(),
        "case {case}: expected an operation record in the response, got {answered:?}"
    );
    vec![single]
}

/// The one entry of `answered` whose `operationType` is `operation_type`.
fn entry_of_type(case: &str, answered: &Value, operation_type: &str) -> Value {
    let all = entries(case, answered);
    let found: Vec<&Value> = all
        .iter()
        .filter(|entry| entry["operationType"].as_str() == Some(operation_type))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case}: expected exactly one {operation_type} entry, got {all:?}"
    );
    found[0].clone()
}

/// Assert `entry` details `detail` and reports the error channel `error_channel`
/// (the empty string on both members, or neither member at all), and that
/// reading the entry back by its id through `GetOperation` reports the same.
async fn assert_served_members(
    emulator: &Emulator,
    case: &str,
    entry: &Value,
    detail: &str,
    error_channel: bool,
) {
    assert_eq!(
        entry["operationDetails"].as_str(),
        Some(detail),
        "case {case}: expected operationDetails {detail:?}, got {entry:?}"
    );
    let expected_channel = if error_channel {
        (Some(""), Some(""))
    } else {
        (None, None)
    };
    assert_eq!(
        (entry["errorCode"].as_str(), entry["errorDetails"].as_str()),
        expected_channel,
        "case {case}: expected errorCode/errorDetails {expected_channel:?}, got {entry:?}"
    );

    let id = entry["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected an id on the entry, got {entry:?}"));
    let read_back = emulator
        .ok("GetOperation", json!({"operationId": id}))
        .await["operation"]
        .clone();
    assert_eq!(
        (
            read_back["operationDetails"].as_str(),
            read_back["errorCode"].as_str(),
            read_back["errorDetails"].as_str(),
        ),
        (
            entry["operationDetails"].as_str(),
            entry["errorCode"].as_str(),
            entry["errorDetails"].as_str(),
        ),
        "case {case}: expected the log to hold the members the call reported, got \
         {read_back:?}"
    );
}

// ---------------------------------------------------------------------------
// Calls with no second party
// ---------------------------------------------------------------------------

/// What a row of the no-second-party table needs of its instance before the call
/// under test is made.
#[derive(Clone, Copy, Debug)]
enum Prepare {
    /// The instance is left running, as its create left it.
    Running,
    /// The instance is stopped first, and waited for.
    Stopped,
    /// The instance is tagged first, so there is a tag to take off it.
    Tagged,
}

/// One call that acts on the one resource its entry names, and the entry it
/// appends.
struct Lone {
    case: &'static str,
    prepare: Prepare,
    operation: &'static str,
    operation_type: &'static str,
    /// The request body, built over the instance name.
    body: fn(&str) -> Value,
}

/// The tag key a `Tagged` row puts on its instance and then takes off again.
const TAG_KEY: &str = "team";

const LONE_CALLS: &[Lone] = &[
    Lone {
        case: "stopping a running instance",
        prepare: Prepare::Running,
        operation: "StopInstance",
        operation_type: "StopInstance",
        body: |name| json!({"instanceName": name}),
    },
    Lone {
        case: "rebooting a running instance",
        prepare: Prepare::Running,
        operation: "RebootInstance",
        operation_type: "RebootInstance",
        body: |name| json!({"instanceName": name}),
    },
    Lone {
        case: "forgetting a running instance's recorded host keys",
        prepare: Prepare::Running,
        operation: "DeleteKnownHostKeys",
        operation_type: "DeleteKnownHostKeys",
        body: |name| json!({"instanceName": name}),
    },
    Lone {
        case: "starting a stopped instance",
        prepare: Prepare::Stopped,
        operation: "StartInstance",
        operation_type: "StartInstance",
        body: |name| json!({"instanceName": name}),
    },
    Lone {
        case: "taking a tag off an instance",
        prepare: Prepare::Tagged,
        operation: "UntagResource",
        operation_type: "UntagResource",
        body: |name| json!({"resourceName": name, "tagKeys": [TAG_KEY]}),
    },
];

/// RULE: the entry of a call that acted on the one resource it names details
/// NOTHING — the empty string, a served member — and carries no error channel.
#[tokio::test]
async fn an_entry_of_a_call_with_no_second_party_details_the_empty_string() {
    for row in LONE_CALLS {
        let emulator = Emulator::new();
        let case = row.case;
        let name = "served-members-instance";
        create_running_instance(&emulator, name, ZONE).await;
        match row.prepare {
            Prepare::Running => {}
            Prepare::Stopped => {
                emulator
                    .ok("StopInstance", json!({"instanceName": name}))
                    .await;
                wait_for_state(&emulator, name, "stopped").await;
            }
            Prepare::Tagged => {
                emulator
                    .ok(
                        "TagResource",
                        json!({
                            "resourceName": name,
                            "tags": [{"key": TAG_KEY, "value": "platform"}],
                        }),
                    )
                    .await;
            }
        }

        let answered = emulator.ok(row.operation, (row.body)(name)).await;
        let entry = entry_of_type(case, &answered, row.operation_type);
        assert_served_members(&emulator, case, &entry, NO_DETAIL, false).await;
    }
}

// ---------------------------------------------------------------------------
// The firewall-rule table
// ---------------------------------------------------------------------------

/// One public-ports call, and the rule its entry has to detail.
///
/// The rows differ along everything the rendering generalises over: the call
/// (`PutInstancePublicPorts`, `OpenInstancePublicPorts`,
/// `CloseInstancePublicPorts`), the port and protocol, the address family, the
/// number of addresses, the number of rules one call applies, whether the
/// request names an address at all, and whether the instance has an IPv6 address
/// for one.
struct Ports {
    case: &'static str,
    /// The `ipAddressType` the instance is created with, which decides the
    /// families a rule naming no address admits.
    ip_address_type: &'static str,
    operation: &'static str,
    operation_type: &'static str,
    /// The request body, built over the instance name.
    body: fn(&str) -> Value,
    /// The detail the entry reports: the rule the call applied.
    detail: &'static str,
}

const PORT_CALLS: &[Ports] = &[
    Ports {
        case: "a put of one TCP rule open to one IPv4 block",
        ip_address_type: "dualstack",
        operation: "PutInstancePublicPorts",
        operation_type: "PutInstancePublicPorts",
        body: |name| {
            json!({
                "instanceName": name,
                "portInfos": [{
                    "fromPort": 22,
                    "toPort": 22,
                    "protocol": "tcp",
                    "cidrs": ["192.0.2.0/24"],
                }],
            })
        },
        detail: "22/tcp(192.0.2.0/24)",
    },
    Ports {
        case: "a put of two rules, each its own port, protocol and address",
        ip_address_type: "dualstack",
        operation: "PutInstancePublicPorts",
        operation_type: "PutInstancePublicPorts",
        body: |name| {
            json!({
                "instanceName": name,
                "portInfos": [
                    {
                        "fromPort": 80,
                        "toPort": 80,
                        "protocol": "tcp",
                        "cidrs": ["0.0.0.0/0"],
                    },
                    {
                        "fromPort": 8080,
                        "toPort": 8090,
                        "protocol": "udp",
                        "cidrs": ["203.0.113.0/24", "198.51.100.7"],
                    },
                ],
            })
        },
        detail: "80/tcp(0.0.0.0/0),8080/udp(203.0.113.0/24,198.51.100.7)",
    },
    Ports {
        case: "an open of a rule naming no address on an IPv4-only instance",
        ip_address_type: "ipv4",
        operation: "OpenInstancePublicPorts",
        operation_type: "OpenInstancePublicPorts",
        body: |name| {
            json!({
                "instanceName": name,
                "portInfo": {"fromPort": 9000, "toPort": 9000, "protocol": "tcp"},
            })
        },
        detail: "9000/tcp(0.0.0.0/0)",
    },
    Ports {
        case: "an open of a rule naming no address on a dualstack instance",
        ip_address_type: "dualstack",
        operation: "OpenInstancePublicPorts",
        operation_type: "OpenInstancePublicPorts",
        body: |name| {
            json!({
                "instanceName": name,
                "portInfo": {"fromPort": 9100, "toPort": 9100, "protocol": "tcp"},
            })
        },
        detail: "9100/tcp(0.0.0.0/0,::/0)",
    },
    Ports {
        case: "an open of an IPv6-only rule",
        ip_address_type: "dualstack",
        operation: "OpenInstancePublicPorts",
        operation_type: "OpenInstancePublicPorts",
        body: |name| {
            json!({
                "instanceName": name,
                "portInfo": {
                    "fromPort": 7000,
                    "toPort": 7000,
                    "protocol": "tcp",
                    "ipv6Cidrs": ["2001:db8::/32"],
                },
            })
        },
        detail: "7000/tcp(2001:db8::/32)",
    },
    Ports {
        case: "an open of a rule reachable from the published address list alone",
        ip_address_type: "dualstack",
        operation: "OpenInstancePublicPorts",
        operation_type: "OpenInstancePublicPorts",
        body: |name| {
            json!({
                "instanceName": name,
                "portInfo": {
                    "fromPort": 3389,
                    "toPort": 3389,
                    "protocol": "tcp",
                    "cidrListAliases": ["lightsail-connect"],
                },
            })
        },
        detail: "3389/tcp(lightsail-connect)",
    },
    Ports {
        case: "an open of an ICMP rule, whose fromPort is the ICMP type",
        ip_address_type: "ipv4",
        operation: "OpenInstancePublicPorts",
        operation_type: "OpenInstancePublicPorts",
        body: |name| {
            json!({
                "instanceName": name,
                "portInfo": {
                    "fromPort": 8,
                    "toPort": -1,
                    "protocol": "icmp",
                    "cidrs": ["0.0.0.0/0"],
                },
            })
        },
        detail: "8/icmp(0.0.0.0/0)",
    },
    Ports {
        case: "a close of the management port",
        ip_address_type: "ipv4",
        operation: "CloseInstancePublicPorts",
        operation_type: "CloseInstancePublicPorts",
        body: |name| {
            json!({
                "instanceName": name,
                "portInfo": {
                    "fromPort": 22,
                    "toPort": 22,
                    "protocol": "tcp",
                    "cidrs": ["0.0.0.0/0"],
                },
            })
        },
        detail: "22/tcp(0.0.0.0/0)",
    },
];

/// RULE: the entry of a public-ports call details the rule it applied, as
/// `<fromPort>/<protocol>(<addresses>)` — the addresses the rule ends up
/// admitting, including the whole-family block substituted for a request that
/// named none.
#[tokio::test]
async fn a_public_ports_entry_details_the_rule_the_call_applied() {
    for row in PORT_CALLS {
        let emulator = Emulator::new();
        let case = row.case;
        let name = "served-members-firewall";
        emulator
            .ok(
                "CreateInstances",
                json!({
                    "instanceNames": [name],
                    "availabilityZone": ZONE,
                    "blueprintId": BLUEPRINT,
                    "bundleId": BUNDLE,
                    "ipAddressType": row.ip_address_type,
                }),
            )
            .await;
        wait_for_instance_state(&emulator, name, "running").await;

        let answered = emulator.ok(row.operation, (row.body)(name)).await;
        let entry = entry_of_type(case, &answered, row.operation_type);
        assert_served_members(&emulator, case, &entry, row.detail, false).await;
    }
}

// ---------------------------------------------------------------------------
// Calls that act with a second resource
// ---------------------------------------------------------------------------

/// RULE: the entry of a call that joins or separates two resources details the
/// COUNTERPART resource by name, beside the resource the entry is keyed to.
#[tokio::test]
async fn an_attachment_entry_details_the_counterpart_resource() {
    let emulator = Emulator::new();
    let instance = "served-members-host";
    let disk = "served-members-disk";
    create_running_instance(&emulator, instance, ZONE).await;
    create_available_disk(&emulator, disk, ZONE, DISK_SIZE_IN_GB).await;

    // A disk attached to an instance: the disk's entry details the instance.
    let attached = emulator
        .ok(
            "AttachDisk",
            json!({"diskName": disk, "instanceName": instance, "diskPath": "/dev/xvdf"}),
        )
        .await;
    let entry = entry_of_type("attaching a disk", &attached, "AttachDisk");
    assert_served_members(&emulator, "attaching a disk", &entry, instance, false).await;

    // A disk comes off a STOPPED instance, so the detach is reached through the
    // stop — whose own entry details nothing.
    emulator
        .ok("StopInstance", json!({"instanceName": instance}))
        .await;
    wait_for_state(&emulator, instance, "stopped").await;
    let detached = emulator
        .ok("DetachDisk", json!({"diskName": disk}))
        .await;
    let entry = entry_of_type("detaching a disk", &detached, "DetachDisk");
    assert_served_members(&emulator, "detaching a disk", &entry, instance, false).await;

    // A reserved address attached to the instance, and released from it: the
    // static IP's entry details the instance either way. The reservation is
    // made in the instance's own Region, because an address can only serve an
    // instance of the Region it is reserved in.
    let static_ip = "served-members-address";
    emulator
        .ok_at(
            None,
            Some(REGION),
            "AllocateStaticIp",
            json!({"staticIpName": static_ip}),
        )
        .await;
    let attached = emulator
        .ok_at(
            None,
            Some(REGION),
            "AttachStaticIp",
            json!({"staticIpName": static_ip, "instanceName": instance}),
        )
        .await;
    let entry = entry_of_type("attaching a static IP", &attached, "AttachStaticIp");
    assert_served_members(&emulator, "attaching a static IP", &entry, instance, false).await;
    let detached = emulator
        .ok_at(
            None,
            Some(REGION),
            "DetachStaticIp",
            json!({"staticIpName": static_ip}),
        )
        .await;
    let entry = entry_of_type("detaching a static IP", &detached, "DetachStaticIp");
    assert_served_members(&emulator, "detaching a static IP", &entry, instance, false).await;
}

/// RULE: an alarm and the resource it watches are the two parties of an alarm
/// call — the entry of the put details the resource the alarm watches, and the
/// entry of the delete the alarm it removed. Which of the two a call details is
/// the call's own: the recorded entries carry the watched resource for a put and
/// the alarm for a delete, so neither is derived from the other.
#[tokio::test]
async fn an_alarm_entry_details_the_other_party_of_the_call() {
    let emulator = Emulator::new();
    let instance = "served-members-watched";
    create_running_instance(&emulator, instance, ZONE).await;

    for alarm in ["served-members-cpu", "served-members-network"] {
        let metric = if alarm.ends_with("cpu") {
            "CPUUtilization"
        } else {
            "NetworkIn"
        };
        let put = emulator
            .ok(
                "PutAlarm",
                json!({
                    "alarmName": alarm,
                    "monitoredResourceName": instance,
                    "metricName": metric,
                    "comparisonOperator": "GreaterThanThreshold",
                    "threshold": 10.0,
                    "evaluationPeriods": 2,
                }),
            )
            .await;
        let entry = entry_of_type(alarm, &put, "PutAlarm");
        assert_served_members(&emulator, alarm, &entry, instance, false).await;

        let deleted = emulator
            .ok("DeleteAlarm", json!({"alarmName": alarm}))
            .await;
        let entry = entry_of_type(alarm, &deleted, "DeleteAlarm");
        assert_served_members(&emulator, alarm, &entry, alarm, false).await;
    }
}

/// RULE: the entry of a call that enabled or disabled an add-on details the
/// add-on it acted on, as `<operationType> - <addOnType>`.
#[tokio::test]
async fn an_add_on_entry_details_the_add_on_the_call_acted_on() {
    let emulator = Emulator::new();
    let instance = "served-members-add-on";
    create_running_instance(&emulator, instance, ZONE).await;

    let enabled = emulator
        .ok(
            "EnableAddOn",
            json!({
                "resourceName": instance,
                "addOnRequest": {
                    "addOnType": "AutoSnapshot",
                    "autoSnapshotAddOnRequest": {"snapshotTimeOfDay": "06:00"},
                },
            }),
        )
        .await;
    let entry = entry_of_type("enabling automatic snapshots", &enabled, "EnableAddOn");
    assert_served_members(
        &emulator,
        "enabling automatic snapshots",
        &entry,
        "EnableAddOn - AutoSnapshot",
        false,
    )
    .await;

    let disabled = emulator
        .ok(
            "DisableAddOn",
            json!({"resourceName": instance, "addOnType": "AutoSnapshot"}),
        )
        .await;
    let entry = entry_of_type("disabling automatic snapshots", &disabled, "DisableAddOn");
    assert_served_members(
        &emulator,
        "disabling automatic snapshots",
        &entry,
        "DisableAddOn - AutoSnapshot",
        false,
    )
    .await;
}

// ---------------------------------------------------------------------------
// The object-storage calls
// ---------------------------------------------------------------------------

/// RULE: every entry an object-storage (bucket) call appends details what it
/// acted on in the bucket plane — the bucket by name, and the CALL by name where
/// the call acted on one of the bucket's access keys — and reports `errorCode`
/// and `errorDetails` as the empty string while nothing has failed.
#[tokio::test]
async fn an_object_storage_entry_details_what_it_acted_on_and_reports_an_empty_error_channel() {
    let emulator = Emulator::new();
    let bucket = "served-members-bucket";

    let created = emulator
        .ok(
            "CreateBucket",
            json!({"bucketName": bucket, "bundleId": BUCKET_BUNDLE}),
        )
        .await;
    let entry = entry_of_type("creating a bucket", &created, "CreateBucket");
    assert_served_members(&emulator, "creating a bucket", &entry, bucket, true).await;

    let key = emulator
        .ok("CreateBucketAccessKey", json!({"bucketName": bucket}))
        .await;
    let entry = entry_of_type("creating an access key", &key, "CreateBucketAccessKey");
    assert_served_members(
        &emulator,
        "creating an access key",
        &entry,
        "CreateBucketAccessKey",
        true,
    )
    .await;
    let access_key_id = key["accessKey"]["accessKeyId"]
        .as_str()
        .unwrap_or_else(|| panic!("case creating an access key: expected an id, got {key:?}"))
        .to_string();

    let deleted_key = emulator
        .ok(
            "DeleteBucketAccessKey",
            json!({"bucketName": bucket, "accessKeyId": access_key_id}),
        )
        .await;
    let entry = entry_of_type(
        "deleting an access key",
        &deleted_key,
        "DeleteBucketAccessKey",
    );
    assert_served_members(
        &emulator,
        "deleting an access key",
        &entry,
        "DeleteBucketAccessKey",
        true,
    )
    .await;

    let deleted = emulator
        .ok("DeleteBucket", json!({"bucketName": bucket}))
        .await;
    let entry = entry_of_type("deleting a bucket", &deleted, "DeleteBucket");
    assert_served_members(&emulator, "deleting a bucket", &entry, bucket, true).await;
}
