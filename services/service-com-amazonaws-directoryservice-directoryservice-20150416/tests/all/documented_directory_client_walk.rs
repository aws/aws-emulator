// SPDX-License-Identifier: CC0-1.0

//! EVERY POLL A DOCUMENTED DIRECTORY CLIENT RUNS TERMINATES, driven end to end over HTTP the
//! way such a client drives it: create, poll the directory read until the stage settles,
//! configure the settled directory, delete, poll that same read until the directory is gone,
//! and then act on the id once more.
//!
//! Directory Service answers a create with a `DirectoryId` and nothing else and a delete with
//! the id it accepted, so the ONLY readiness signal either end of a directory's life has is
//! `DescribeDirectories` filtered by that id
//! (`smithy_query(query="operation",operation="CreateMicrosoftAD")` /
//! `smithy_query(query="operation",operation="DeleteDirectory")`). A client therefore polls
//! that one read at both ends, and both polls have to reach an answer that MEANS something
//! settled.
//!
//! RULE: `DescribeDirectories` resolves every id its `DirectoryIds` filter carries against the
//! directories the account HOLDS. So the poll a create starts ends on the settled stage of the
//! record, and the poll a delete starts ends on the modelled `EntityDoesNotExistException` —
//! the account holds no directory under the id once the teardown chain has run out, so every
//! call naming it from then on, the reads scoped by it included, is refused in exactly the words
//! an id no directory was ever minted under draws.
//!
//! The rows differ along what the rule generalises over: the create that persisted the
//! directory (and so its type, size, edition and placement), the kind of absence the id
//! reaches (a directory deleted versus one never minted), and, for the write the settled stage
//! gates, the address list a conditional forwarder carries.
//!
//! Neighbours, so no rule is pinned twice: `crate::directory_build_stages` owns the spans of
//! the create chain, `crate::directory_deletion` owns what a teardown takes with it,
//! `crate::refusal_classification_rules` owns which filter values a refusal names, and
//! `crate::managed_ad_client_path` owns the placement a create resolves. What is this suite's
//! own is the JOIN: that a client which only ever polls the directory read gets to the END of
//! BOTH chains, and that what it does in between is served.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::directory_lifecycle::minimal_create;
use crate::harness::{
    call, ok, poll_until_in_service, poll_until_reported, refused, service, string, POLL_DEADLINE,
    STAGE_ACTIVE,
};
use crate::microsoft_ad::minimal_microsoft_ad;

/// The modelled error both ends of a directory's life are refused with once the account holds
/// no directory under the id (`smithy_query(query="operation",operation="DescribeDirectories")`
/// lists it, as does `DeleteDirectory`).
const NOT_FOUND: &str = "EntityDoesNotExistException";

/// Well-formed `DirectoryId`s (`^d-[0-9a-f]{10}$`) no directory of this account is ever minted
/// under, varied along their digits so no case can pass by matching one value.
const NEVER_MINTED: [&str; 3] = ["d-0000000000", "d-ffffffffff", "d-5e9207cba4"];

/// One row of the directory table: the create that persists the directory the row walks.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
}

/// The table: rows differing along the create that persisted the directory, and so along the
/// type, size, edition and placement the record carries.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Simple AD directory",
            operation: "CreateDirectory",
            body: minimal_create("walk-simple.example.com"),
        },
        Row {
            case: "a large Simple AD directory",
            operation: "CreateDirectory",
            body: json!({
                "Name": "walk-large.example.com",
                "Password": crate::directory_lifecycle::PASSWORD,
                "Size": "Large"
            }),
        },
        Row {
            case: "a Managed Microsoft AD directory",
            operation: "CreateMicrosoftAD",
            body: minimal_microsoft_ad("walk-corp.example.com"),
        },
    ]
}

/// What ONE look at the directory read answers: the stage the record reports, or the absence
/// the refusal states.
#[derive(Debug, PartialEq, Eq)]
enum Look {
    Stage(String),
    /// The page was SERVED and reports nothing under the id: an answer no id settles on, kept
    /// so a served empty page cannot pass for the refusal.
    Nothing,
    /// The account holds no directory under the id: the modelled not-found refusal.
    Absent,
}

/// Take that look, asserting the answer is one of the two the rule admits.
async fn look(router: &MultiServiceRouter, directory_id: &str, case: &str) -> Look {
    let (status, parsed) = call(
        router,
        "DescribeDirectories",
        json!({ "DirectoryIds": [directory_id] }),
    )
    .await;
    if status == 400 {
        assert_eq!(
            parsed["__type"],
            json!(NOT_FOUND),
            "case {case:?}: expected the modelled not-found refusal for {directory_id}, got \
             {parsed}"
        );
        return Look::Absent;
    }
    assert_eq!(
        status, 200,
        "case {case:?}: expected the read of {directory_id} to be served or refused as absent, \
         got {status} with {parsed}"
    );
    let page: Vec<Value> = parsed["DirectoryDescriptions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        page.len() <= 1,
        "case {case:?}: expected a served read of {directory_id} to report at most the one \
         directory the filter names, got {page:?}"
    );
    match page.first() {
        None => Look::Nothing,
        Some(described) => Look::Stage(string(described, "Stage", case)),
    }
}

/// The address lists the conditional forwarder the settled directory is configured with
/// carries: deliberately unsorted, with a repetition and with a single entry, since
/// `DnsIpAddrs` is a plain list with no `@uniqueItems`
/// (`smithy_query(query="operation",operation="CreateConditionalForwarder")`) and so keeps the
/// order and the repetitions the caller sent.
fn forwarder_addresses() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        (
            "three addresses, deliberately unsorted",
            vec!["198.51.100.11", "198.51.100.5", "198.51.100.200"],
        ),
        (
            "an address the list repeats",
            vec!["203.0.113.7", "203.0.113.2", "203.0.113.7"],
        ),
        ("a single address", vec!["192.0.2.44"]),
    ]
}

/// RULE (above): a client that only polls the directory read reaches the END of the create
/// chain and the END of the teardown chain, what the settled stage gates is served in between,
/// and the id's absence is one answer however it came about.
#[tokio::test]
async fn both_polls_of_a_documented_directory_client_terminate() {
    let router = service();
    let rows = rows();

    // A control directory, created first and never deleted, so every absence below is about
    // the row's own id rather than about the account emptying.
    let control = crate::directory_lifecycle::create_directory(
        &router,
        minimal_create("walk-control.example.com"),
        "the control directory",
    )
    .await;

    // Every row's directory is created before any of them is polled, so the create chains run
    // side by side and the poll costs one chain rather than one per row.
    let mut ids: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let answer = ok(&router, row.operation, row.body.clone(), row.case).await;
        ids.push((row, string(&answer, "DirectoryId", row.case)));
    }

    // END OF THE CREATE CHAIN: the poll a client runs after a create settles on the serving
    // stage, and reading again leaves it there.
    for (row, id) in &ids {
        poll_until_in_service(&router, id, row.case).await;
        let settled = look(&router, id, row.case).await;
        assert_eq!(
            settled,
            Look::Stage(STAGE_ACTIVE.to_string()),
            "case {:?}: expected the settled stage to stay put for {id}, got {settled:?}",
            row.case
        );
    }
    poll_until_in_service(&router, &control, "the control directory").await;

    // WHAT THE SETTLED STAGE GATES: the forwarder write the first row's directory is
    // configured with is served from here, and the representation it round-trips is the one the
    // request sent — the submitted order, repetitions and all.
    let (configured_row, configured) = &ids[0];
    for (index, (addresses_case, addresses)) in forwarder_addresses().into_iter().enumerate() {
        let case = format!("{}, {addresses_case}", configured_row.case);
        let remote_domain = format!("zone{index}.remote.example.net");
        let answered = ok(
            &router,
            "CreateConditionalForwarder",
            json!({
                "DirectoryId": configured,
                "RemoteDomainName": &remote_domain,
                "DnsIpAddrs": addresses,
            }),
            &case,
        )
        .await;
        assert_eq!(
            answered,
            json!({}),
            "case {case:?}: expected the forwarder create to answer an empty body, got {answered}"
        );
        let reported = ok(
            &router,
            "DescribeConditionalForwarders",
            json!({ "DirectoryId": configured, "RemoteDomainNames": [&remote_domain] }),
            &case,
        )
        .await;
        let forwarders = reported["ConditionalForwarders"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            forwarders.len(),
            1,
            "case {case:?}: expected exactly the one forwarder the filter names, got {reported}"
        );
        assert_eq!(
            forwarders[0]["RemoteDomainName"],
            json!(&remote_domain),
            "case {case:?}: expected the submitted remote domain to be echoed, got {reported}"
        );
        assert_eq!(
            forwarders[0]["DnsIpAddrs"],
            json!(addresses),
            "case {case:?}: expected the submitted addresses element for element in the \
             submitted order, got {reported}"
        );
    }

    // END OF THE TEARDOWN CHAIN: each delete is ordered first, so the chains run side by side,
    // and the poll after it settles on the modelled not-found refusal.
    for (row, id) in &ids {
        let case = row.case;
        let deleted = ok(
            &router,
            "DeleteDirectory",
            json!({ "DirectoryId": id }),
            case,
        )
        .await;
        assert_eq!(
            deleted["DirectoryId"],
            json!(id),
            "case {case:?}: expected the delete to report the id it accepted, got {deleted}"
        );
    }
    for (row, id) in &ids {
        let case = row.case;
        let settled = poll_until_reported(
            case,
            &format!("the poll of {id} after its delete to settle on an answer that is not a stage"),
            POLL_DEADLINE,
            || look(&router, id, case),
            |observed| matches!(observed, Look::Nothing | Look::Absent),
        )
        .await;
        assert_eq!(
            settled,
            Look::Absent,
            "case {case:?}: expected the poll after the delete to settle on the modelled \
             not-found refusal for {id}"
        );

        // ...and every later call naming the id is refused, the second delete a client that
        // retries makes among them, and every listing scoped by it with them.
        for (operation, body) in [
            ("DeleteDirectory", json!({ "DirectoryId": id })),
            (
                "DescribeConditionalForwarders",
                json!({ "DirectoryId": id }),
            ),
            ("DescribeDirectories", json!({ "DirectoryIds": [id] })),
            ("ListSchemaExtensions", json!({ "DirectoryId": id })),
        ] {
            refused(
                &router,
                operation,
                body,
                NOT_FOUND,
                &format!("{case}, {operation} after the teardown ran out"),
            )
            .await;
        }
    }

    // AN ID NO DIRECTORY WAS EVER MINTED UNDER IS ANSWERED THE SAME WAY: neither id names an
    // entity of this account, so the same read refuses both.
    for never in NEVER_MINTED {
        let case = format!("an id no directory was ever minted under, {never}");
        let observed = look(&router, never, &case).await;
        assert_eq!(
            observed,
            Look::Absent,
            "case {case:?}: expected the read of {never} to be refused as absent"
        );
        for (operation, body) in [
            ("DeleteDirectory", json!({ "DirectoryId": never })),
            ("ListSchemaExtensions", json!({ "DirectoryId": never })),
        ] {
            refused(
                &router,
                operation,
                body,
                NOT_FOUND,
                &format!("{case}, {operation}"),
            )
            .await;
        }
    }

    // The control directory went through none of it: what both polls above settled on is the
    // row's own id, and this one is still held and still in service.
    let still_there = look(&router, &control, "the control directory").await;
    assert_eq!(
        still_there,
        Look::Stage(STAGE_ACTIVE.to_string()),
        "case \"the control directory\": expected the untouched directory to still be in service"
    );
}
