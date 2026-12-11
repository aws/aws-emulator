// SPDX-License-Identifier: CC0-1.0

//! WHICH change of a sharded collection moves a stored document between shards, and what the
//! cluster answers it with outside a write it can replay.
//!
//! RULE: the shard a stored document belongs to is the hash of its shard key, so a statement
//! that would leave a document with another VALUE at that key moves it from one shard to
//! another, and an elastic cluster carries such a statement out only as a write it can replay (a
//! retryable write or a statement of a multi-statement transaction). What decides it is the
//! value the statement would leave at the key — not whether the change mentions the key — so one
//! and the same change is answered the same way whether it is written with modifiers or as a
//! whole-document replacement: a replacement is applied when the value it carries at the key is
//! the value its filter pins there, and refused when it carries another value, no value, or one
//! its filter pins nowhere.
//!
//! The rows span what the rule generalises over: the form of the change (a whole-document
//! replacement, modifiers), the value it would leave at the key (the one the filter pins, another
//! value of the same type, the same number in another type, another number, none at all), where
//! the stored value comes from (a filter pinning the key, one pinning it nowhere), the form of
//! the key itself (a plain field, a path, a numeric field) and whether the write can be replayed.
//!
//! Every assertion goes over a real socket the core opened for the cluster, dialled at the
//! address the control plane published; nothing reaches into the service's state.

use ::bson::{doc, Bson, Document};

use crate::cluster_mongo_data_plane::{
    first_batch, member, ok, write_error_sentences, write_errors, Emulator, Session,
    ADMIN_PASSWORD, ADMIN_USER, SCRAM_SHA_1,
};

/// The database the suite's collections live in.
const DATABASE: &str = "shop";

/// The code a write the cluster will not carry out as the write it was sent as is refused with.
const ILLEGAL_OPERATION: i32 = 20;

/// The sentence such a refusal carries — fixed text naming the write the client has to send
/// instead, and carrying no part of the request.
const NOT_REPLAYABLE: &str = "Must run update to shard key field in a multi-statement \
                              transaction or with retryWrites: true.";

/// One row: the case, the field the collection is sharded on, the document it holds, the
/// statement's filter, its change, whether the write can be replayed, the code the statement is
/// refused with, and the values the document carries afterwards.
type Row = (
    &'static str,
    &'static str,
    Document,
    Document,
    Document,
    bool,
    Option<i32>,
    Document,
);

/// RULE as the module doc states it: whether a statement moves a stored document's shard key is
/// read off the VALUE it would leave there, so the same change of the key is refused outside a
/// replayable write and carried out inside one, whichever form it is written in.
#[::tokio::test(flavor = "multi_thread")]
async fn a_change_of_the_shard_key_value_is_judged_by_the_value_whatever_form_it_takes() {
    let emulator = Emulator::new();
    let created = emulator
        .create_cluster("moved keys", "moved-elastic", ADMIN_USER, ADMIN_PASSWORD)
        .await;
    let endpoint = member("moved keys", &created, "clusterEndpoint");
    let mut session = Session::open(&emulator, "moved keys", &endpoint).await;
    session
        .authenticate("moved keys", SCRAM_SHA_1, ADMIN_USER, ADMIN_PASSWORD)
        .await;
    let rows: Vec<Row> = vec![
        (
            "a replacement carrying another value at the key",
            "tenant",
            doc! { "tenant": "acme", "total": 1_i32 },
            doc! { "tenant": "acme" },
            doc! { "tenant": "globex", "total": 2_i32 },
            false,
            Some(ILLEGAL_OPERATION),
            doc! { "tenant": "acme", "total": 1_i32 },
        ),
        (
            "the same change written with modifiers",
            "tenant",
            doc! { "tenant": "acme", "total": 1_i32 },
            doc! { "tenant": "acme" },
            doc! { "$set": { "tenant": "globex" } },
            false,
            Some(ILLEGAL_OPERATION),
            doc! { "tenant": "acme", "total": 1_i32 },
        ),
        (
            "a replacement carrying the value its filter pins at the key",
            "tenant",
            doc! { "tenant": "acme", "total": 1_i32 },
            doc! { "tenant": "acme" },
            doc! { "tenant": "acme", "total": 2_i32 },
            false,
            None,
            doc! { "tenant": "acme", "total": 2_i32 },
        ),
        (
            "a replacement dropping the key",
            "tenant",
            doc! { "tenant": "acme", "total": 1_i32 },
            doc! { "tenant": "acme" },
            doc! { "total": 2_i32 },
            false,
            Some(ILLEGAL_OPERATION),
            doc! { "tenant": "acme", "total": 1_i32 },
        ),
        (
            "a replacement whose filter pins the key nowhere",
            "tenant",
            doc! { "tenant": "acme", "total": 1_i32 },
            doc! { "total": 1_i32 },
            doc! { "tenant": "acme", "total": 2_i32 },
            false,
            Some(ILLEGAL_OPERATION),
            doc! { "tenant": "acme", "total": 1_i32 },
        ),
        (
            "a replacement carrying another value on a write the cluster can replay",
            "tenant",
            doc! { "tenant": "acme", "total": 1_i32 },
            doc! { "tenant": "acme" },
            doc! { "tenant": "globex", "total": 2_i32 },
            true,
            None,
            doc! { "tenant": "globex", "total": 2_i32 },
        ),
        (
            "the same change written with modifiers on a write the cluster can replay",
            "tenant",
            doc! { "tenant": "acme", "total": 1_i32 },
            doc! { "tenant": "acme" },
            doc! { "$set": { "tenant": "globex" } },
            true,
            None,
            doc! { "tenant": "globex", "total": 1_i32 },
        ),
        (
            "a replacement carrying another value at a key named by a path",
            "owner.tenant",
            doc! { "owner": { "tenant": "acme" }, "total": 1_i32 },
            doc! { "owner.tenant": "acme" },
            doc! { "owner": { "tenant": "globex" }, "total": 2_i32 },
            false,
            Some(ILLEGAL_OPERATION),
            doc! { "owner": { "tenant": "acme" }, "total": 1_i32 },
        ),
        (
            "a replacement carrying the same value at a key named by a path",
            "owner.tenant",
            doc! { "owner": { "tenant": "acme" }, "total": 1_i32 },
            doc! { "owner.tenant": "acme" },
            doc! { "owner": { "tenant": "acme" }, "total": 2_i32 },
            false,
            None,
            doc! { "owner": { "tenant": "acme" }, "total": 2_i32 },
        ),
        (
            "a replacement carrying the same number in another type",
            "line",
            doc! { "line": 7_i32, "total": 1_i32 },
            doc! { "line": 7_i32 },
            doc! { "line": 7.0_f64, "total": 2_i32 },
            false,
            None,
            doc! { "line": 7.0_f64, "total": 2_i32 },
        ),
        (
            "a replacement carrying another number at the key",
            "line",
            doc! { "line": 7_i32, "total": 1_i32 },
            doc! { "line": 7_i32 },
            doc! { "line": 8_i32, "total": 2_i32 },
            false,
            Some(ILLEGAL_OPERATION),
            doc! { "line": 7_i32, "total": 1_i32 },
        ),
    ];
    for (index, (case, field, stored, filter, change, retryable, refused, afterwards)) in
        rows.into_iter().enumerate()
    {
        // Each row has a sharded collection of its own, so what one statement wrote is never what
        // the next row is judged against.
        let collection = format!("moved{index}");
        let sharded = session
            .command(
                case,
                "admin",
                doc! {
                    "shardCollection": format!("{DATABASE}.{collection}"),
                    "key": { field: "hashed" },
                },
            )
            .await;
        assert_eq!(
            ok(&sharded),
            1.0,
            "case {case}: the collection under test must be sharded on {field}, got {sharded:?}"
        );
        let inserted = session
            .command(
                case,
                DATABASE,
                doc! {
                    "insert": collection.clone(),
                    "documents": [ Bson::Document(stored.clone()) ],
                },
            )
            .await;
        assert_eq!(
            inserted.get_i32("n").ok(),
            Some(1),
            "case {case}: the document the statement is applied to must be stored, got \
             {inserted:?}"
        );
        let mut command = doc! {
            "update": collection.clone(),
            "updates": [ doc! { "q": filter.clone(), "u": change.clone() } ],
        };
        if retryable {
            // What a driver sends a write it may send again under: the number that identifies it
            // within its session, which a retryable write and a transaction statement both carry.
            command.insert("txnNumber", 1_i64);
        }
        let reply = session.command(case, DATABASE, command).await;
        assert_eq!(
            ok(&reply),
            1.0,
            "case {case}: expected the update command to be served, got {reply:?}"
        );
        let expected: Vec<(i32, i32)> = refused.map(|code| vec![(0, code)]).unwrap_or_default();
        assert_eq!(
            write_errors(&reply),
            expected,
            "case {case}: expected write errors {expected:?}, got {reply:?}"
        );
        let sentences: Vec<String> = refused
            .map(|_| vec![NOT_REPLAYABLE.to_string()])
            .unwrap_or_default();
        assert_eq!(
            write_error_sentences(&reply),
            sentences,
            "case {case}: expected the write errors to say {sentences:?}, got {reply:?}"
        );
        // What the collection HOLDS afterwards: the document the refused statement left alone, or
        // the one the admitted statement wrote — which is where the shard key now points.
        let found = session
            .command(case, DATABASE, doc! { "find": collection.clone() })
            .await;
        let held = first_batch(case, &found);
        assert_eq!(
            held.len(),
            1,
            "case {case}: expected the collection to hold the one document, got {held:?}"
        );
        for (name, value) in &afterwards {
            assert_eq!(
                held[0].get(name),
                Some(value),
                "case {case}: expected the stored document to carry {name} as {value:?}, got \
                 {held:?}"
            );
        }
    }
}
