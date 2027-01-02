// SPDX-License-Identifier: CC0-1.0

//! What the placement a `Scan` reads by is a function OF: the partition key value, and
//! nothing else about the table that holds it.
//!
//! "DynamoDB uses the partition key's value as input to an internal hash function. The
//! output value from the hash function determines the partition in which the item will be
//! stored" (the Developer Guide's "Partitions and data distribution"). A `Scan` reads that
//! placement twice over — the ORDER it walks the key space in, and, when the request carries
//! `Segment`/`TotalSegments`, WHICH share of that space the segment reads ("TotalSegments
//! represents the total number of segments into which the Scan operation will be divided",
//! `Scan$TotalSegments`) — so both readings are a function of the key value alone. That is
//! the rule this suite reads, over the things a client can change WITHOUT changing a key:
//!
//! 1. two tables holding the same partition keys are walked in the same order, whatever they
//!    are NAMED, whatever throughput they serve (which is what spreads a source over more or
//!    fewer partitions), whatever non-key attributes their rows carry, whether they declare a
//!    sort key at all, and whichever order the rows were written in;
//! 2. the same holds of segment MEMBERSHIP: for one `TotalSegments`, the segment a partition
//!    key is answered by is the same in every one of those tables, so a worker pool that
//!    pins a key to a worker reads it from that worker whichever table it scans;
//! 3. and in each of them the segments are a partition of the walk: read in segment order
//!    they concatenate to the unsegmented walk exactly, with no key answered twice and none
//!    left out.
//!
//! WHERE a given key lands is the service's own internal placement, which the model states
//! nowhere and no caller can derive, so nothing here asserts a key's position or its segment
//! NUMBER: every assertion is between two readings the emulator itself answered. The rows
//! span what rule 1 generalises over — the attribute type the key is declared with
//! ([`KEYED`]: `S`, `N` and `B`, the three `AttributeDefinition$AttributeType` admits) and
//! the table layout that holds it ([`LAYOUTS`]) — and the fan-outs of rules 2 and 3 span
//! [`TOTALS`].
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, emulator, ok_case};
// The typed key value and the reader of the partition keys a page reports are the ones the
// scan suites of this test binary already state.
use crate::scan_segment_key_types_and_fan_out::{partition_keys, typed};

/// One key set the rule is read over: the attribute type its partition key is declared with
/// and the values it holds.
struct Keyed {
    case: &'static str,
    /// The member a value of that type is carried in on the wire (`AttributeValue`).
    wire: &'static str,
    keys: &'static [&'static str],
}

/// The key sets: one per type a key attribute may be declared with ("S - the attribute is of
/// type String. N - the attribute is of type Number. B - the attribute is of type Binary",
/// `AttributeDefinition$AttributeType`), each holding enough partitions that a two- and a
/// three-way fan-out both cut the walk somewhere.
const KEYED: [Keyed; 3] = [
    Keyed {
        case: "string partition keys",
        wire: "S",
        keys: &["ada", "boole", "cantor", "dedekind", "euler", "fermat"],
    },
    Keyed {
        case: "number partition keys",
        wire: "N",
        keys: &["-7.5", "0", "3", "64", "1.5e9", "20000"],
    },
    Keyed {
        case: "binary partition keys",
        wire: "B",
        keys: &["AA==", "AQID", "Ag==", "ZGF0YQ==", "/w=="],
    },
];

/// One table layout the same key set is held in: everything a client can change about a table
/// without changing which partition keys it holds.
struct Layout {
    case: &'static str,
    /// What tells this table's name from its siblings'.
    suffix: &'static str,
    /// The throughput members `CreateTable` carries. On-demand and two provisioned
    /// capacities, because the throughput a source serves is what spreads it over more or
    /// fewer partitions ("a single partition can support a maximum of 3,000 read capacity
    /// units or 1,000 write capacity units", the Developer Guide) — and both of these are
    /// far above what a scan of a handful of rows draws, so no row here is about a rate.
    throughput: fn() -> Value,
    /// Whether the table declares a `RANGE` key, so one partition key carries several rows.
    sorted: bool,
    /// Whether the rows are written in the reverse of the listed order.
    reversed: bool,
    /// The extra, non-key attribute every row carries, or none.
    payload: Option<&'static str>,
}

/// The layouts: the same keys, held by tables that differ in every way a table can differ
/// without holding different keys.
const LAYOUTS: [Layout; 4] = [
    Layout {
        case: "on demand, one row a partition",
        suffix: "OnDemand",
        throughput: || json!({"BillingMode": "PAY_PER_REQUEST"}),
        sorted: false,
        reversed: false,
        payload: None,
    },
    Layout {
        case: "provisioned for the pre-warmed throughput, rows written backwards",
        suffix: "Provisioned",
        throughput: || {
            json!({
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {
                    "ReadCapacityUnits": 4000,
                    "WriteCapacityUnits": 1000,
                },
            })
        },
        sorted: false,
        reversed: true,
        payload: Some("written backwards"),
    },
    Layout {
        case: "provisioned for more than the pre-warmed throughput",
        suffix: "Wide",
        throughput: || {
            json!({
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {
                    "ReadCapacityUnits": 30000,
                    "WriteCapacityUnits": 6000,
                },
            })
        },
        sorted: false,
        reversed: false,
        payload: Some("a wider table"),
    },
    Layout {
        case: "a sort key, so one partition carries several rows",
        suffix: "Sorted",
        throughput: || json!({"BillingMode": "PAY_PER_REQUEST"}),
        sorted: true,
        reversed: true,
        payload: None,
    },
];

/// The fan-outs rules 2 and 3 are read over: the sequential scan `TotalSegments` starts at
/// ("ScanTotalSegments", range 1..1000000), a division into two, and one into more segments
/// than the narrowest key set has partitions, so some segment of that row answers nothing.
const TOTALS: [usize; 4] = [1, 2, 3, 7];

/// The name the key set `keyed` takes in the layout `layout`.
fn table_name(keyed: &Keyed, layout: &Layout) -> String {
    format!("ScanPlacement{}{}", keyed.wire, layout.suffix)
}

/// Create one table per [`LAYOUTS`] row for `keyed` and seed its keys. Every create is issued
/// before any of them is awaited, so the suite waits out ONE clock-owed `CREATING` ->
/// `ACTIVE` span rather than one per table.
async fn seed(router: &MultiServiceRouter, keyed: &Keyed) {
    for layout in &LAYOUTS {
        let mut schema = vec![json!({"AttributeName": "pk", "KeyType": "HASH"})];
        let mut definitions = vec![json!({"AttributeName": "pk", "AttributeType": keyed.wire})];
        if layout.sorted {
            schema.push(json!({"AttributeName": "sk", "KeyType": "RANGE"}));
            definitions.push(json!({"AttributeName": "sk", "AttributeType": "N"}));
        }
        let mut request = (layout.throughput)();
        request["TableName"] = json!(table_name(keyed, layout));
        request["KeySchema"] = json!(schema);
        request["AttributeDefinitions"] = json!(definitions);
        ok_case(router, layout.case, "CreateTable", request).await;
    }
    for layout in &LAYOUTS {
        let table = table_name(keyed, layout);
        let case = format!("{}, {}", keyed.case, layout.case);
        describe_when_active(router, &case, &table).await;
        let mut keys: Vec<&str> = keyed.keys.to_vec();
        if layout.reversed {
            keys.reverse();
        }
        for key in keys {
            // A sorted table carries two rows under each key, written high row first, so its
            // walk holds every partition twice over and the order below is the order of its
            // PARTITIONS either way.
            let rows: &[i64] = if layout.sorted { &[1, 0] } else { &[0] };
            for row in rows {
                let mut item = json!({});
                item["pk"] = typed(keyed.wire, key);
                if layout.sorted {
                    item["sk"] = json!({"N": row.to_string()});
                }
                if let Some(payload) = layout.payload {
                    item["probe"] = json!({"S": payload});
                }
                ok_case(
                    router,
                    &case,
                    "PutItem",
                    json!({"TableName": table, "Item": item}),
                )
                .await;
            }
        }
    }
}

/// The partition keys one page reports, with the repeats a sorted table's rows make
/// collapsed: the rows of one partition sit together in the walk, so the order of a table's
/// PARTITIONS is this sequence with each run of one key read once.
fn partitions_of(page: &Value, wire: &str) -> Vec<String> {
    let mut walked: Vec<String> = Vec::new();
    for key in partition_keys(page, wire) {
        if walked.last() != Some(&key) {
            walked.push(key);
        }
    }
    walked
}

/// The order one unfiltered `Scan` of `table` walks its partitions in.
async fn walk(router: &MultiServiceRouter, case: &str, table: &str, wire: &str) -> Vec<String> {
    let page = ok_case(router, case, "Scan", json!({"TableName": table})).await;
    partitions_of(&page, wire)
}

/// The partitions each segment of a `total`-way fan-out over `table` answers, in segment
/// order.
async fn fan_out(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    wire: &str,
    total: usize,
) -> Vec<Vec<String>> {
    let mut answered: Vec<Vec<String>> = Vec::new();
    for segment in 0..total {
        let page = ok_case(
            router,
            case,
            "Scan",
            json!({"TableName": table, "Segment": segment, "TotalSegments": total}),
        )
        .await;
        answered.push(partitions_of(&page, wire));
    }
    answered
}

/// Which segment of the fan-out answered each partition key.
fn owners(answered: &[Vec<String>]) -> BTreeMap<String, usize> {
    let mut owners: BTreeMap<String, usize> = BTreeMap::new();
    for (segment, keys) in answered.iter().enumerate() {
        for key in keys {
            owners.insert(key.clone(), segment);
        }
    }
    owners
}

#[tokio::test]
async fn the_walk_order_is_the_same_in_every_table_holding_those_keys() {
    let router = emulator();
    for keyed in &KEYED {
        seed(&router, keyed).await;

        let mut expected: Option<(String, Vec<String>)> = None;
        for layout in &LAYOUTS {
            let case = format!("{}, {}", keyed.case, layout.case);
            let table = table_name(keyed, layout);
            let walked = walk(&router, &case, &table, keyed.wire).await;
            assert_eq!(
                walked.len(),
                keyed.keys.len(),
                "case {case}: one page of the walk carries every partition exactly once, got \
                 {walked:?}"
            );
            match &expected {
                None => expected = Some((case, walked)),
                Some((first_case, first)) => assert_eq!(
                    &walked, first,
                    "case {case}: the same keys are walked in the same order as in {first_case:?}, \
                     got {walked:?} against {first:?}"
                ),
            }
        }
    }
}

#[tokio::test]
async fn a_key_is_answered_by_the_same_segment_in_every_one_of_them() {
    let router = emulator();
    for keyed in &KEYED {
        seed(&router, keyed).await;

        for total in TOTALS {
            let mut expected: Option<(String, BTreeMap<String, usize>)> = None;
            for layout in &LAYOUTS {
                let case = format!("{}, {}, {total} segment(s)", keyed.case, layout.case);
                let table = table_name(keyed, layout);
                let answered = fan_out(&router, &case, &table, keyed.wire, total).await;
                let held = owners(&answered);
                match &expected {
                    None => expected = Some((case, held)),
                    Some((first_case, first)) => assert_eq!(
                        &held, first,
                        "case {case}: a key is answered by the segment its own value puts it \
                         in, as in {first_case:?}, got {held:?} against {first:?}"
                    ),
                }
            }
        }
    }
}

#[tokio::test]
async fn the_segments_of_a_fan_out_concatenate_to_the_walk() {
    let router = emulator();
    for keyed in &KEYED {
        seed(&router, keyed).await;

        for layout in &LAYOUTS {
            let table = table_name(keyed, layout);
            let walked = walk(
                &router,
                &format!("{}, {}", keyed.case, layout.case),
                &table,
                keyed.wire,
            )
            .await;
            for total in TOTALS {
                let case = format!("{}, {}, {total} segment(s)", keyed.case, layout.case);
                let answered = fan_out(&router, &case, &table, keyed.wire, total).await;
                let read: Vec<String> = answered.iter().flatten().cloned().collect();
                assert_eq!(
                    read, walked,
                    "case {case}: the segments read in segment order are the unsegmented walk, \
                     got {read:?} against {walked:?}"
                );
                let mut once: Vec<String> = read.clone();
                once.sort();
                once.dedup();
                assert_eq!(
                    once.len(),
                    walked.len(),
                    "case {case}: no partition is answered by two segments, got {answered:?}"
                );
            }
        }
    }
}
