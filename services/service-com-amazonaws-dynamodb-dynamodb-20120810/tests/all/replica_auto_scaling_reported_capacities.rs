// SPDX-License-Identifier: CC0-1.0

//! WHAT a replica auto scaling report states for a capacity nothing has configured, and for
//! a replica that carries no global secondary index.
//!
//! The rule this suite pins:
//!
//! > a replica auto scaling report ANSWERS every capacity of every replica of the group —
//! > the replica's own read and write capacity, and the read and write capacity of each
//! > global secondary index it carries — and a capacity no update has configured is
//! > answered as scaling turned off with no scaling policies rather than left out; the
//! > replica's index list is answered for every replica too, empty where the table carries
//! > no global secondary index.
//!
//! The rows span what the rule generalises over: how many global secondary indexes the
//! table carries (none, one, two), which capacity an update configured (none, the group's
//! write capacity, one replica's index read capacity), which Region a capacity is read back
//! in, and which member carries it. Both operations of the pair answer the same projection,
//! so the update's own answer is held to the rule as well.
//!
//! Every call is driven over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<OperationName>`) through the same `MultiServiceRouter`
//! the emulator's front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, emulator, ok_in, table_when, REGION};

/// The Region every table below is replicated into, so its group spans two Regions.
const REPLICA_REGION: &str = "eu-west-1";

/// The members that carry one capacity's settings, as the model names them
/// (`ReplicaAutoScalingDescription` and
/// `ReplicaGlobalSecondaryIndexAutoScalingDescription`).
const REPLICA_READ: &str = "ReplicaProvisionedReadCapacityAutoScalingSettings";
const REPLICA_WRITE: &str = "ReplicaProvisionedWriteCapacityAutoScalingSettings";
const INDEX_READ: &str = "ProvisionedReadCapacityAutoScalingSettings";
const INDEX_WRITE: &str = "ProvisionedWriteCapacityAutoScalingSettings";

/// What the report states for a capacity NOTHING has configured: scaling is off for it, and
/// no policy steers it.
fn unscaled() -> Value {
    json!({"AutoScalingDisabled": true, "ScalingPolicies": []})
}

/// One provisioned global table carrying `indexes`, created in [`REGION`] and replicated
/// into [`REPLICA_REGION`], with both the table and the replica settled.
async fn global_table(router: &MultiServiceRouter, case: &str, name: &str, indexes: &[&str]) {
    let mut attributes = vec![json!({"AttributeName": "Id", "AttributeType": "S"})];
    let mut secondary_indexes = Vec::new();
    for (position, index) in indexes.iter().enumerate() {
        let attribute = format!("Key{position}");
        attributes.push(json!({"AttributeName": attribute, "AttributeType": "S"}));
        secondary_indexes.push(json!({
            "IndexName": index,
            "KeySchema": [{"AttributeName": attribute, "KeyType": "HASH"}],
            "Projection": {"ProjectionType": "ALL"},
            "ProvisionedThroughput": {"ReadCapacityUnits": 5, "WriteCapacityUnits": 5},
        }));
    }
    let mut request = json!({
        "TableName": name,
        "KeySchema": [{"AttributeName": "Id", "KeyType": "HASH"}],
        "AttributeDefinitions": attributes,
        "BillingMode": "PROVISIONED",
        "ProvisionedThroughput": {"ReadCapacityUnits": 5, "WriteCapacityUnits": 5},
    });
    if !secondary_indexes.is_empty() {
        request["GlobalSecondaryIndexes"] = Value::Array(secondary_indexes);
    }
    ok_in(router, REGION, "CreateTable", request).await;
    describe_when_active(router, case, name).await;
    ok_in(
        router,
        REGION,
        "UpdateTable",
        json!({
            "TableName": name,
            "ReplicaUpdates": [{"Create": {"RegionName": REPLICA_REGION}}],
        }),
    )
    .await;
    // Wait for the CONDITION the rest of the row needs — the replica reported ACTIVE — in
    // the Region the group's record is held in.
    table_when(router, case, REGION, name, |table| {
        table["Replicas"].as_array().is_some_and(|replicas| {
            replicas.iter().any(|replica| {
                replica["RegionName"] == json!(REPLICA_REGION)
                    && replica["ReplicaStatus"] == json!("ACTIVE")
            })
        })
    })
    .await;
}

/// The `TableAutoScalingDescription` the describing operation reports for `name`.
async fn described(router: &MultiServiceRouter, name: &str) -> Value {
    ok_in(
        router,
        REGION,
        "DescribeTableReplicaAutoScaling",
        json!({"TableName": name}),
    )
    .await["TableAutoScalingDescription"]
        .clone()
}

/// The `Replicas` entry a report carries for `region`, or `Null` when it carries none.
fn replica_in(description: &Value, region: &str) -> Value {
    description["Replicas"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|replica| replica["RegionName"] == json!(region))
        .unwrap_or(Value::Null)
}

/// The settings one replica reports for one capacity: the replica's own under `member`, or
/// the named index's.
fn reported(description: &Value, region: &str, index: Option<&str>, member: &str) -> Value {
    let replica = replica_in(description, region);
    match index {
        None => replica[member].clone(),
        Some(index) => replica["GlobalSecondaryIndexes"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|entry| entry["IndexName"] == json!(index))
            .map_or(Value::Null, |entry| entry[member].clone()),
    }
}

/// The index names one replica of a report lists, in the order the report states them.
fn listed_indexes(description: &Value, region: &str) -> Option<Vec<String>> {
    Some(
        replica_in(description, region)["GlobalSecondaryIndexes"]
            .as_array()?
            .iter()
            .map(|entry| entry["IndexName"].as_str().unwrap_or_default().to_string())
            .collect(),
    )
}

/// One capacity of a replica: the Region it is read in, the index it belongs to (or the
/// replica's own capacity) and the member that carries it.
type Capacity = (&'static str, Option<&'static str>, &'static str);

/// One global table as a row of the table below: the indexes it carries, the auto scaling
/// update applied to it, which capacities that update configured and the ceiling it gave
/// them.
struct Group {
    case: &'static str,
    name: &'static str,
    indexes: &'static [&'static str],
    update: Option<Value>,
    configured: Vec<Capacity>,
    maximum_units: i64,
}

/// Every capacity the report of a group carrying `indexes` has to answer: each replica's own
/// read and write capacity, and each index's.
fn capacities(indexes: &'static [&'static str]) -> Vec<Capacity> {
    let mut all = Vec::new();
    for region in [REGION, REPLICA_REGION] {
        all.push((region, None, REPLICA_READ));
        all.push((region, None, REPLICA_WRITE));
        for index in indexes.iter().copied() {
            all.push((region, Some(index), INDEX_READ));
            all.push((region, Some(index), INDEX_WRITE));
        }
    }
    all
}

#[tokio::test]
async fn every_capacity_of_every_replica_is_answered() {
    let router = emulator();
    let scaled = |minimum: i64, maximum: i64, target: f64| {
        json!({
            "MinimumUnits": minimum,
            "MaximumUnits": maximum,
            "ScalingPolicyUpdate": {
                "TargetTrackingScalingPolicyConfiguration": {"TargetValue": target},
            },
        })
    };
    let rows = vec![
        Group {
            case: "a group with no index that nothing has scaled",
            name: "Reported.none",
            indexes: &[],
            update: None,
            configured: Vec::new(),
            maximum_units: 0,
        },
        Group {
            case: "a group with one index whose write capacity is scaled for the group",
            name: "Reported.one",
            indexes: &["ByStatus"],
            update: Some(json!({
                "TableName": "Reported.one",
                "ProvisionedWriteCapacityAutoScalingUpdate": scaled(1, 10, 60.0),
            })),
            configured: vec![
                (REGION, None, REPLICA_WRITE),
                (REPLICA_REGION, None, REPLICA_WRITE),
            ],
            maximum_units: 10,
        },
        Group {
            case: "a group with two indexes, one index's read capacity scaled in one Region",
            name: "Reported.two",
            indexes: &["ByStatus", "ByOwner"],
            update: Some(json!({
                "TableName": "Reported.two",
                "ReplicaUpdates": [{
                    "RegionName": REPLICA_REGION,
                    "ReplicaGlobalSecondaryIndexUpdates": [{
                        "IndexName": "ByOwner",
                        "ProvisionedReadCapacityAutoScalingUpdate": scaled(2, 20, 55.0),
                    }],
                }],
            })),
            configured: vec![(REPLICA_REGION, Some("ByOwner"), INDEX_READ)],
            maximum_units: 20,
        },
    ];

    for Group {
        case,
        name,
        indexes,
        update,
        configured,
        maximum_units,
    } in rows
    {
        global_table(&router, case, name, indexes).await;
        if let Some(update) = update.clone() {
            let answered = ok_in(&router, REGION, "UpdateTableReplicaAutoScaling", update).await
                ["TableAutoScalingDescription"]
                .clone();
            // The UPDATE answers the same projection the describe does: a capacity it did
            // not configure is answered as turned off there too.
            assert_eq!(
                reported(&answered, REGION, None, REPLICA_READ),
                unscaled(),
                "case {case:?}: the update must answer an unscaled capacity as turned off, got \
                 {answered}"
            );
        }

        let report = described(&router, name).await;
        for capacity in capacities(indexes) {
            let (region, index, member) = capacity;
            let settings = reported(&report, region, index, member);
            if configured.contains(&capacity) {
                assert_eq!(
                    (
                        settings["MaximumUnits"].clone(),
                        settings["ScalingPolicies"].as_array().map(Vec::len),
                    ),
                    (json!(maximum_units), Some(1)),
                    "case {case:?}: {region} {index:?} {member} was configured, got {settings}"
                );
            } else {
                assert_eq!(
                    settings,
                    unscaled(),
                    "case {case:?}: {region} {index:?} {member} was configured by nothing, so it \
                     is answered as turned off, got {settings}"
                );
            }
        }

        // The index list is answered for every replica, holding exactly the indexes the
        // table carries — the empty list where it carries none.
        for region in [REGION, REPLICA_REGION] {
            let mut listed = listed_indexes(&report, region)
                .unwrap_or_else(|| panic!("case {case:?}: {region} must list its indexes, got {report}"));
            listed.sort();
            let mut expected: Vec<String> = indexes.iter().map(ToString::to_string).collect();
            expected.sort();
            assert_eq!(
                listed, expected,
                "case {case:?}: {region} must list the indexes the table carries, got {report}"
            );
        }
    }
}
