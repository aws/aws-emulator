// SPDX-License-Identifier: CC0-1.0

//! `BatchDeleteConnection`: deleting a list of connection definitions from one Data
//! Catalog.
//!
//! RULE: `BatchDeleteConnection` "[d]eletes a list of connection definitions from the
//! Data Catalog" and reports the outcome PER ENTRY — a name the catalog held is listed
//! in `Succeeded` and is gone for every later reader, and a name it does not hold fails
//! only its own entry, under `Errors` ("a map of the names of connections that were not
//! successfully deleted to error details") carrying this batch's OWN per-entry error
//! code — `InternalException`, not the not-found code a single read answers — and this
//! batch's own miss wording: the delete's fixed text followed by the name the entry asked
//! for. A partial failure therefore
//! neither fails the whole batch nor claims a clean delete.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: how many names the request
//! carries (including the published lower bound of an empty list and the upper bound of
//! 25), which of them the catalog holds, the order they are interleaved in, and whether
//! the same name is deleted twice (within one request and across two). A request one past
//! a published bound — of the list or of one name — is refused instead, and the catalog
//! the batch addresses is the account's own whether it is named or left out.

use std::collections::BTreeMap;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// The largest list `ConnectionNameList` accepts, from the member's own length
/// (`BatchDeleteConnectionRequest$ConnectionNameList`, `DeleteConnectionNameList`
/// length 0..25, from `smithy_query` on `BatchDeleteConnection`).
const MAX_NAMES: usize = 25;

/// Create a JDBC connection under `name`.
async fn given_connection(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": name,
                "ConnectionType": "JDBC",
                "ConnectionProperties": { "JDBC_CONNECTION_URL": "jdbc:mysql://db:3306/w" },
            },
        }),
    )
    .await;
}

/// The `ErrorCode` this batch reports for an entry naming a connection the catalog does
/// not hold: the batch's own per-entry code, which is NOT the code the single-connection
/// read answers for the same miss, nor the entity-miss code this service's other per-item
/// batches report.
///
/// Source: the recorded behavioural unit
/// `glue.batch-delete-connection-per-entry-errors-and-valid-deletes-land`, whose per-entry
/// assertion rejects the entity-miss code and requires this one.
const MISS_ERROR_CODE: &str = "InternalException";

/// The wording a connection miss answers in a BATCH entry, as AWS words it: the delete's
/// fixed text and the name the entry asked for, with no account and no catalog. Spelled out
/// here rather than read from the crate, so the suite pins the sentence itself.
fn expected_miss(name: &str) -> String {
    format!("Connection not found {name}")
}

/// `(Succeeded, Errors)` of one `BatchDeleteConnection`, with `Errors` flattened to
/// `name -> (ErrorCode, ErrorMessage)` and ordered so a comparison is deterministic.
async fn batch_delete(
    router: &MultiServiceRouter,
    case: &str,
    names: &[String],
) -> (Vec<String>, BTreeMap<String, (String, String)>) {
    let (status, body) = call(
        router,
        "BatchDeleteConnection",
        &json!({ "ConnectionNameList": names }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: BatchDeleteConnection must answer 200, got {status} with {body}"
    );
    let succeeded = body["Succeeded"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: Succeeded must be a list, got {body}"))
        .iter()
        .map(|name| {
            name.as_str()
                .unwrap_or_else(|| panic!("case {case}: a name is a string, got {body}"))
                .to_string()
        })
        .collect();
    let errors = body["Errors"]
        .as_object()
        .unwrap_or_else(|| panic!("case {case}: Errors must be a map, got {body}"))
        .iter()
        .map(|(name, detail)| {
            let code = detail["ErrorCode"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: an entry carries an ErrorCode, got {body}"))
                .to_string();
            let message = detail["ErrorMessage"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case}: an entry carries an ErrorMessage, got {body}")
                })
                .to_string();
            (name.clone(), (code, message))
        })
        .collect();
    (succeeded, errors)
}

/// Whether `GetConnection` still resolves `name`.
async fn is_stored(router: &MultiServiceRouter, name: &str) -> bool {
    let (status, _) = call(router, "GetConnection", &json!({ "Name": name })).await;
    status == 200
}

/// One batch: which stored connections the catalog holds, and the names the request
/// carries.
struct Row {
    case: &'static str,
    stored: Vec<String>,
    requested: Vec<String>,
}

fn rows() -> Vec<Row> {
    let mut rows = vec![
        Row {
            case: "every name is held",
            stored: vec!["alpha".to_string(), "beta".to_string()],
            requested: vec!["alpha".to_string(), "beta".to_string()],
        },
        Row {
            case: "no name is held",
            stored: vec!["kept".to_string()],
            requested: vec!["absent-one".to_string(), "absent-two".to_string()],
        },
        Row {
            case: "a held and an absent name interleaved",
            stored: vec!["held-a".to_string(), "held-b".to_string()],
            requested: vec![
                "absent-x".to_string(),
                "held-a".to_string(),
                "absent-y".to_string(),
                "held-b".to_string(),
            ],
        },
        Row {
            case: "one name, held",
            stored: vec!["only".to_string()],
            requested: vec!["only".to_string()],
        },
        Row {
            case: "the empty list, the member's lower bound",
            stored: vec!["untouched".to_string()],
            requested: Vec::new(),
        },
        Row {
            case: "a name that differs only in case from a stored one",
            stored: vec!["cased-conn".to_string()],
            requested: vec!["CASED-CONN".to_string()],
        },
    ];
    // The member's documented upper bound: 25 names, the first half held.
    let stored: Vec<String> = (0..MAX_NAMES / 2).map(|at| format!("bulk-{at:02}")).collect();
    let requested: Vec<String> = (0..MAX_NAMES).map(|at| format!("bulk-{at:02}")).collect();
    rows.push(Row {
        case: "25 names, the member's upper bound, half of them held",
        stored,
        requested,
    });
    rows
}

/// Each entry is reported on its own: the names the catalog held land in `Succeeded` and
/// are gone afterwards, and every other name earns an `Errors` entry carrying the
/// not-found code and the connection-miss wording.
#[tokio::test]
async fn each_entry_is_reported_on_its_own() {
    for row in rows() {
        let router = emulator();
        for name in &row.stored {
            given_connection(&router, name).await;
        }

        let (succeeded, errors) = batch_delete(&router, row.case, &row.requested).await;

        let mut expected_succeeded: Vec<String> = row
            .requested
            .iter()
            .filter(|name| row.stored.contains(name))
            .cloned()
            .collect();
        let mut got_succeeded = succeeded.clone();
        expected_succeeded.sort();
        got_succeeded.sort();
        assert_eq!(
            got_succeeded, expected_succeeded,
            "case {}: Succeeded must name exactly the requested connections the catalog \
             held, got {succeeded:?}",
            row.case
        );

        let expected_failed: Vec<String> = row
            .requested
            .iter()
            .filter(|name| !row.stored.contains(name))
            .cloned()
            .collect();
        let failed: Vec<String> = errors.keys().cloned().collect();
        let mut expected_sorted = expected_failed.clone();
        expected_sorted.sort();
        expected_sorted.dedup();
        assert_eq!(
            failed, expected_sorted,
            "case {}: Errors must name exactly the requested connections the catalog did \
             not hold, got {failed:?}",
            row.case
        );
        for (name, (code, message)) in &errors {
            assert_eq!(
                code, MISS_ERROR_CODE,
                "case {}: entry {name:?} must carry this batch's per-entry code, got \
                 {code:?}",
                row.case
            );
            assert_eq!(
                message,
                &expected_miss(name),
                "case {}: entry {name:?} must carry the connection-miss wording {:?}, got \
                 {message:?}",
                row.case,
                expected_miss(name)
            );
        }

        // What was deleted is gone for the read path, and what was not asked for stays.
        for name in &row.stored {
            let still_there = is_stored(&router, name).await;
            let deleted = row.requested.contains(name);
            assert_eq!(
                still_there, !deleted,
                "case {}: after the batch, {name:?} stored={still_there} but deleted={deleted}",
                row.case
            );
        }
    }
}

/// A deleted connection is a MISS for every operation that resolves one by name, each
/// wording it the way that operation words a miss — so the batch really removed the
/// record rather than hiding it from the listing.
#[tokio::test]
async fn a_deleted_connection_is_a_miss_for_every_reader() {
    let router = emulator();
    given_connection(&router, "doomed").await;
    given_connection(&router, "survivor").await;

    let (succeeded, errors) =
        batch_delete(&router, "one of two", &["doomed".to_string()]).await;
    assert_eq!(
        succeeded,
        vec!["doomed".to_string()],
        "the held name must be reported as deleted, got {succeeded:?}"
    );
    assert!(
        errors.is_empty(),
        "nothing else was asked for, so Errors must be empty, got {errors:?}"
    );

    for (operation, request, expected) in [
        (
            "GetConnection",
            json!({ "Name": "doomed" }),
            // The single-connection READ words the same miss its own way: the name and the
            // account whose catalog was searched.
            format!("Connection with name doomed in account {ACCOUNT_ID} is not found"),
        ),
        (
            "UpdateConnection",
            json!({
                "Name": "doomed",
                "ConnectionInput": {
                    "Name": "doomed",
                    "ConnectionType": "JDBC",
                    "ConnectionProperties": { "JDBC_CONNECTION_URL": "jdbc:mysql://db:3306/w" },
                },
            }),
            // A write words the same miss its own way.
            "Connection not found: doomed".to_string(),
        ),
    ] {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 400,
            "case {operation}: a deleted connection must be a miss, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {operation}: expected EntityNotFoundException, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {operation}: expected Message {expected:?}, got {:?}",
            error_message(&body)
        );
    }

    // Deleting it again reports the same miss, per entry.
    let (succeeded, errors) =
        batch_delete(&router, "deleted twice", &["doomed".to_string()]).await;
    assert!(
        succeeded.is_empty(),
        "a second delete removes nothing, got {succeeded:?}"
    );
    assert_eq!(
        errors.get("doomed").map(|entry| entry.0.clone()),
        Some(MISS_ERROR_CODE.to_string()),
        "a second delete must report the name as a miss, got {errors:?}"
    );

    // The connection nobody asked about is untouched.
    let kept = ok(&router, "GetConnection", &json!({ "Name": "survivor" })).await;
    assert_eq!(
        kept["Connection"]["Name"].as_str(),
        Some("survivor"),
        "the connection the batch did not name must survive, got {kept}"
    );
    let listed = ok(&router, "GetConnections", &json!({})).await;
    let names: Vec<&str> = listed["ConnectionList"]
        .as_array()
        .expect("ConnectionList is a list")
        .iter()
        .filter_map(|connection| connection["Name"].as_str())
        .collect();
    assert_eq!(
        names,
        vec!["survivor"],
        "the listing must report only what survives, got {names:?}"
    );
}

/// A name repeated WITHIN one request addresses the same connection twice: the first
/// entry deletes it and the second finds nothing, so the batch reports it as deleted once
/// and as a miss once.
#[tokio::test]
async fn a_name_repeated_in_one_request_is_deleted_once_and_missed_once() {
    let router = emulator();
    given_connection(&router, "twice-named").await;

    let (succeeded, errors) = batch_delete(
        &router,
        "the same name twice",
        &["twice-named".to_string(), "twice-named".to_string()],
    )
    .await;
    assert_eq!(
        succeeded,
        vec!["twice-named".to_string()],
        "only one entry can have deleted the connection, got {succeeded:?}"
    );
    assert_eq!(
        errors.get("twice-named").map(|entry| entry.1.clone()),
        Some(expected_miss("twice-named")),
        "the second entry must report the connection-miss wording, got {errors:?}"
    );
    assert!(
        !is_stored(&router, "twice-named").await,
        "the connection must be gone after the batch"
    );
}

/// The request is bounded by the model: `ConnectionNameList` is `DeleteConnectionNameList`
/// (length 0..25) over `NameString` (length 1..255), so a list one past the published
/// maximum, or an entry outside the published name length, is refused at the request
/// boundary — and a refused batch deletes nothing, not even the entries that would have
/// been valid on their own. The bounds themselves (the empty list and 25 names) are served
/// by the table above.
///
/// Source: `smithy_query(query="shape",shape="DeleteConnectionNameList")`.
#[tokio::test]
async fn a_name_list_outside_its_published_bounds_is_refused_and_deletes_nothing() {
    let router = emulator();
    let held = "bounded-conn";
    given_connection(&router, held).await;

    // (case, the names of a request lying one past a published bound)
    let rows: Vec<(&str, Vec<String>)> = vec![
        ("one name past the list maximum", {
            let mut names: Vec<String> =
                (0..MAX_NAMES).map(|at| format!("filler-{at:02}")).collect();
            names.push(held.to_string());
            names
        }),
        (
            "a name one character past the member maximum",
            vec![held.to_string(), "n".repeat(256)],
        ),
        (
            "a name one character below the member minimum",
            vec![held.to_string(), String::new()],
        ),
    ];

    for (case, names) in rows {
        let (status, body) = call(
            &router,
            "BatchDeleteConnection",
            &json!({ "ConnectionNameList": names }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a request outside the published bounds must be refused, got \
             {status} with {body}"
        );
        assert!(
            is_stored(&router, held).await,
            "case {case:?}: a refused batch must delete nothing, but {held:?} is gone"
        );
    }
}

/// Addressing this account's own catalog EXPLICITLY is the same batch as leaving
/// `CatalogId` out: "[i]f none is provided, the Amazon Web Services account ID is used by
/// default" (`BatchDeleteConnectionRequest$CatalogId`), so both spellings delete the same
/// records and report the same per-entry outcome.
#[tokio::test]
async fn the_account_catalog_addressed_explicitly_is_the_default_catalog() {
    for (case, catalog_id) in [
        ("the catalog left out", None),
        ("the catalog named explicitly", Some(ACCOUNT_ID)),
    ] {
        let router = emulator();
        given_connection(&router, "addressed").await;

        let mut request = json!({ "ConnectionNameList": ["addressed", "never-created"] });
        if let Some(catalog_id) = catalog_id {
            request["CatalogId"] = json!(catalog_id);
        }
        let (status, body) = call(&router, "BatchDeleteConnection", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the account's own catalog is addressable, got {status} with {body}"
        );
        assert_eq!(
            body["Succeeded"],
            json!(["addressed"]),
            "case {case:?}: the held connection must be deleted from the default catalog, got \
             {body}"
        );
        assert_eq!(
            body["Errors"]["never-created"]["ErrorMessage"].as_str(),
            Some(expected_miss("never-created").as_str()),
            "case {case:?}: the absent name must report the connection-miss wording, got {body}"
        );
        assert!(
            !is_stored(&router, "addressed").await,
            "case {case:?}: the deleted connection must be gone from the default catalog"
        );
    }
}

/// The per-entry `ErrorMessage` of a name the catalog holds no connection under is the
/// delete's FIXED text plus ONE variable part — the name exactly as the request supplied it
/// — and carries nothing of the environment: neither the account whose catalog was searched
/// nor the `CatalogId` the request resolved to, whether the catalog was named explicitly or
/// left to default. A client that classifies the per-name outcome by the sentence therefore
/// reads the same sentence in every deployment.
///
/// The rows differ along the FORM of the name the entry asked for, over what the member
/// admits: `ConnectionNameList` is `DeleteConnectionNameList` over `NameString` (length
/// 1..255, pattern `^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$`, from
/// `smithy_query(query="shape",shape="DeleteConnectionNameList,NameString")`) — so the rows
/// span both published length bounds, the space and tab the pattern admits, characters past
/// ASCII, a name shaped like an account number, and the fixed text itself as a name.
#[tokio::test]
async fn a_miss_entry_echoes_the_requested_name_and_names_no_catalog() {
    // (case, the name the catalog holds no connection under)
    let names: Vec<(&str, String)> = vec![
        ("one character, the member's length floor", "c".to_string()),
        (
            "255 characters, the member's length ceiling",
            "c".repeat(255),
        ),
        (
            "inner spaces, which the member's pattern admits",
            "connection with spaces".to_string(),
        ),
        (
            "a tab, the one control character the pattern admits",
            "connection\twith\ttab".to_string(),
        ),
        (
            "characters past ASCII",
            "conexión-接続".to_string(),
        ),
        (
            "a name shaped like an account number",
            "210987654321".to_string(),
        ),
        (
            "the fixed text itself as the name",
            "Connection not found".to_string(),
        ),
    ];

    for (catalog_case, catalog_id) in [
        ("the catalog left to default", None),
        ("the catalog named explicitly", Some(ACCOUNT_ID)),
    ] {
        let router = emulator();
        for (case, name) in &names {
            let case = format!("{case} / {catalog_case}");
            let mut request = json!({ "ConnectionNameList": [name] });
            if let Some(catalog_id) = catalog_id {
                request["CatalogId"] = json!(catalog_id);
            }
            let (status, body) = call(&router, "BatchDeleteConnection", &request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: a name the catalog does not hold fails only its own entry, \
                 got {status} with {body}"
            );
            assert_eq!(
                body["Succeeded"],
                json!([]),
                "case {case:?}: nothing was deleted, got {body}"
            );
            let reported = body["Errors"]
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: Errors must be a map, got {body}"));
            let keys: Vec<&String> = reported.keys().collect();
            assert_eq!(
                keys,
                vec![name],
                "case {case:?}: Errors must be keyed by the name exactly as sent, got {keys:?}"
            );
            let message = reported[name]["ErrorMessage"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the entry carries an ErrorMessage, got {body}"))
                .to_string();
            assert_eq!(
                message,
                expected_miss(name),
                "case {case:?}: expected the connection-miss wording {:?}, got {message:?}",
                expected_miss(name)
            );
            // The ONE variable part is the requested name: what follows the fixed text is
            // the name as sent, byte for byte, and nothing of the catalog the batch
            // addressed is spliced in anywhere.
            assert_eq!(
                message.strip_prefix("Connection not found "),
                Some(name.as_str()),
                "case {case:?}: the fixed text must be followed by the requested name alone, \
                 got {message:?}"
            );
            assert!(
                !message.contains(ACCOUNT_ID),
                "case {case:?}: the entry must not name the account whose catalog was \
                 searched, got {message:?}"
            );
            assert_ne!(
                message,
                format!("Connection with name {name} in account {ACCOUNT_ID} is not found"),
                "case {case:?}: the entry must not answer the single-connection read's \
                 account-qualified sentence"
            );
        }
    }
}

/// A batch in which EVERY entry names a connection the catalog does not hold is still a
/// 200 whose `Errors` map reports each name on its own: the per-entry sentence is built
/// from THAT entry's name, so a request carrying many misses carries as many distinct
/// sentences, each the delete's fixed text plus its own name, and the body as a whole
/// names no account.
///
/// The rows differ along how many names the all-absent request carries, over the member's
/// published range: one name, a few, and the maximum of 25
/// (`DeleteConnectionNameList`, length 0..25, from
/// `smithy_query(query="shape",shape="DeleteConnectionNameList")`), with the empty list —
/// the range's other bound, which reports nothing at all — served by the table above.
#[tokio::test]
async fn every_entry_of_an_all_absent_batch_is_worded_from_its_own_name() {
    // (case, how many absent names the one request carries)
    for (case, count) in [
        ("one absent name", 1usize),
        ("three absent names", 3),
        ("25 absent names, the member's upper bound", MAX_NAMES),
    ] {
        let router = emulator();
        // A connection the batch never names, so the catalog is not empty: a miss is a
        // miss of THAT name and not of an empty catalog.
        given_connection(&router, "bystander").await;
        let requested: Vec<String> = (0..count).map(|at| format!("gone-{at:02}")).collect();

        let (succeeded, errors) = batch_delete(&router, case, &requested).await;
        assert!(
            succeeded.is_empty(),
            "case {case:?}: nothing was held, so Succeeded must be empty, got {succeeded:?}"
        );
        let mut expected_names = requested.clone();
        expected_names.sort();
        let reported: Vec<String> = errors.keys().cloned().collect();
        assert_eq!(
            reported, expected_names,
            "case {case:?}: every requested name must be reported under Errors, got \
             {reported:?}"
        );
        for (name, (code, message)) in &errors {
            assert_eq!(
                code, MISS_ERROR_CODE,
                "case {case:?}: entry {name:?} must carry this batch's per-entry code, got \
                 {code:?}"
            );
            assert_eq!(
                message,
                &expected_miss(name),
                "case {case:?}: entry {name:?} must carry the connection-miss wording {:?}, \
                 got {message:?}",
                expected_miss(name)
            );
            assert!(
                !message.contains(ACCOUNT_ID),
                "case {case:?}: entry {name:?} must not name the account whose catalog was \
                 searched, got {message:?}"
            );
        }
        // Each sentence is built from its OWN entry's name, so no two entries of one
        // response share a sentence.
        let distinct: std::collections::BTreeSet<&String> =
            errors.values().map(|(_, message)| message).collect();
        assert_eq!(
            distinct.len(),
            errors.len(),
            "case {case:?}: each entry must be worded from its own name, got {errors:?}"
        );
        assert!(
            is_stored(&router, "bystander").await,
            "case {case:?}: a batch of misses must delete nothing"
        );
    }
}

/// One batch composition an absent name can travel in: the connections the catalog holds
/// beforehand, and the names the request carries (`name` among them).
struct Composition {
    case: &'static str,
    held: Vec<String>,
    requested: Vec<String>,
}

/// The compositions `name` is asked for in: alone, interleaved with names the catalog
/// holds, and at either end of a request filled to the member's published maximum of 25.
fn compositions(name: &str) -> Vec<Composition> {
    let filler: Vec<String> = (0..MAX_NAMES - 1)
        .map(|at| format!("filler-{at:02}"))
        .collect();
    let mut first_of_max = vec![name.to_string()];
    first_of_max.extend(filler.iter().cloned());
    let mut last_of_max = filler;
    last_of_max.push(name.to_string());
    vec![
        Composition {
            case: "the name alone",
            held: Vec::new(),
            requested: vec![name.to_string()],
        },
        Composition {
            case: "interleaved between two names the catalog holds",
            held: vec!["held-before".to_string(), "held-after".to_string()],
            requested: vec![
                "held-before".to_string(),
                name.to_string(),
                "held-after".to_string(),
            ],
        },
        Composition {
            case: "the first entry of a request filled to the maximum",
            held: Vec::new(),
            requested: first_of_max,
        },
        Composition {
            case: "the last entry of a request filled to the maximum",
            held: Vec::new(),
            requested: last_of_max,
        },
    ]
}

/// The per-entry sentence is a function of THAT entry's own name alone: one absent name
/// earns the identical `ErrorMessage` whether it travels alone, interleaved with names the
/// catalog holds, or at either end of a request filled to the member's maximum — so the
/// sentence depends on nothing of the batch around it and on nothing of the deployment
/// serving it. The only account id or catalog id that can appear in such an entry is one the
/// REQUEST itself put in the name.
///
/// The rows differ along the form of the absent name, over what the member admits
/// (`DeleteConnectionNameList` length 0..25 over `NameString` length 1..255, from
/// `smithy_query(query="shape",shape="DeleteConnectionNameList,NameString")`): a plain name,
/// a name that EMBEDS this account's own id, and a name that is itself the
/// single-connection read's account-qualified sentence — each crossed with the four batch
/// compositions above.
#[tokio::test]
async fn a_miss_entry_is_worded_from_its_own_name_whatever_the_batch_carries() {
    // (case, the name the catalog holds no connection under)
    let absent_names: Vec<(&str, String)> = vec![
        ("a plain absent name", "absent-plain".to_string()),
        (
            "a name that embeds this account's own id",
            format!("conn-{ACCOUNT_ID}"),
        ),
        (
            "a name that is the read's account-qualified sentence",
            format!("Connection with name shadow in account {ACCOUNT_ID} is not found"),
        ),
    ];

    for (name_case, name) in &absent_names {
        let mut sentences: Vec<String> = Vec::new();
        for composition in compositions(name) {
            let case = format!("{name_case} / {}", composition.case);
            let router = emulator();
            for held in &composition.held {
                given_connection(&router, held).await;
            }

            let (succeeded, errors) = batch_delete(&router, &case, &composition.requested).await;
            let mut got_succeeded = succeeded.clone();
            got_succeeded.sort();
            let mut expected_succeeded = composition.held.clone();
            expected_succeeded.sort();
            assert_eq!(
                got_succeeded, expected_succeeded,
                "case {case:?}: only the names the catalog held can be deleted, got \
                 {succeeded:?}"
            );

            let (code, message) = errors
                .get(name)
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: the absent name must be reported under Errors, got {errors:?}"));
            assert_eq!(
                code, MISS_ERROR_CODE,
                "case {case:?}: the entry must carry this batch's per-entry code, got {code:?}"
            );
            assert_eq!(
                message,
                expected_miss(name),
                "case {case:?}: expected the connection-miss wording {:?}, got {message:?}",
                expected_miss(name)
            );
            // The ONE variable part is the name the entry asked for, echoed exactly as sent:
            // whatever an account id looks like in it came in with the request.
            assert_eq!(
                message.strip_prefix("Connection not found "),
                Some(name.as_str()),
                "case {case:?}: the fixed text must be followed by the requested name alone, \
                 got {message:?}"
            );
            sentences.push(message);
        }
        assert!(
            sentences.windows(2).all(|pair| pair[0] == pair[1]),
            "case {name_case:?}: the per-entry sentence must not depend on what else the \
             batch carries, got {sentences:?}"
        );
    }
}

/// The longest name `ConnectionNameList` admits, from the element's own length
/// (`DeleteConnectionNameList` over `NameString`, length 1..255, from
/// `smithy_query(query="shape",shape="DeleteConnectionNameList,NameString")`).
const NAME_MAX: usize = 255;

/// The seed the drawn batches below are generated from, printed in every case this suite
/// names so a failure is reproduced by re-running it. 32 bytes, as the generator's RNG
/// takes.
const DRAWN_SEED: &str = "glue-batch-delete-connection-mis";

/// How many batches are drawn: bounded, so the suite draws a spread of compositions
/// without turning into a long run.
const DRAWN_BATCHES: usize = 12;

/// The name forms a drawn batch is composed of, spanning what the member admits
/// (`NameString` length 1..255 over the pattern
/// `^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$`, from
/// `smithy_query(query="shape",shape="NameString")`): both published length bounds, a name
/// carrying the space the pattern admits, a name past ASCII, two names differing only in
/// case, a name that EMBEDS this account's own id, and a name that is itself the miss
/// sentence — so a drawn case covers a name whose own text could be mistaken for the
/// template or for a value read off the deployment.
fn drawn_name_pool() -> Vec<String> {
    vec![
        "c".to_string(),
        "n".repeat(NAME_MAX),
        "conn with a space".to_string(),
        "Ünicode-conn".to_string(),
        "cased-conn".to_string(),
        // Only the case differs from the name above: a different connection.
        "CASED-CONN".to_string(),
        format!("conn-{ACCOUNT_ID}"),
        expected_miss("ghost"),
    ]
}

/// The drawn cases: for each one, the entries of a single request as
/// `(index into the name pool, whether the catalog holds that name beforehand)`.
///
/// The list length is drawn over the member's published range above its floor (1..=25, the
/// empty list being the refusal-free bound the table above covers), the entries are drawn
/// WITH repetition and in any order, and each entry's name is drawn as held or absent — so
/// a drawn case covers any mixture of held and absent names, in any order, with any name
/// repeated, including a name deleted by an earlier entry of the same request. Nothing is
/// written to disk: failure persistence is off and a case is a plain vector.
fn drawn_batches() -> Vec<Vec<(usize, bool)>> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        DRAWN_SEED.len(),
        32,
        "seed {DRAWN_SEED:?}: the generator's seed is 32 bytes, got {}",
        DRAWN_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The case count is the caller's below, which draws one value tree per case;
            // what this configuration contributes is that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, DRAWN_SEED.as_bytes()),
    );

    let indices: Vec<usize> = (0..drawn_name_pool().len()).collect();
    let strategy = proptest::collection::vec(
        (proptest::sample::select(indices), proptest::bool::ANY),
        1..=MAX_NAMES,
    );
    (0..DRAWN_BATCHES)
        .map(|case| {
            strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {DRAWN_SEED:?}: case {case} could not be generated: {error}")
                })
                .current()
        })
        .collect()
}

/// Whatever a drawn batch is composed of, every entry naming a connection the catalog does
/// not hold AT THAT POINT of the request is reported under `Errors` with the delete's fixed
/// text followed by that entry's own requested name and nothing else, while every entry the
/// catalog did hold lands in `Succeeded` and is gone afterwards.
///
/// This is the invariant the per-entry wording is: a function of the entry's own name alone.
/// Nothing of the batch around it, of how often the name repeats, or of the deployment
/// serving it — the account id in particular — may enter the sentence, so the only account
/// id an entry can carry is one the REQUEST put in the name.
#[tokio::test]
async fn a_drawn_batch_words_every_miss_from_its_own_name() {
    let pool = drawn_name_pool();
    for (case_index, entries) in drawn_batches().into_iter().enumerate() {
        let case = format!("seed {DRAWN_SEED:?} case {case_index} (entries {entries:?})");
        let requested: Vec<String> = entries
            .iter()
            .map(|(index, _)| pool[*index].clone())
            .collect();
        // A name is held when ANY entry drawing it asked for it to be held: one name is one
        // connection, created once.
        let held: std::collections::BTreeSet<String> = entries
            .iter()
            .filter(|(_, is_held)| *is_held)
            .map(|(index, _)| pool[*index].clone())
            .collect();

        let router = emulator();
        // A connection the request never names, so a miss is a miss of THAT name rather
        // than of an empty catalog.
        given_connection(&router, "bystander").await;
        for name in &held {
            given_connection(&router, name).await;
        }

        // The invariant, computed from the drawn case rather than read off the emulator: an
        // entry deletes the connection if it is still there, and every later entry naming it
        // is a miss.
        let mut still_there = held.clone();
        let mut expected_succeeded: Vec<String> = Vec::new();
        let mut expected_missed: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        for name in &requested {
            if still_there.remove(name) {
                expected_succeeded.push(name.clone());
            } else {
                expected_missed.insert(name.clone());
            }
        }
        expected_succeeded.sort();

        let (succeeded, errors) = batch_delete(&router, &case, &requested).await;
        let mut got_succeeded = succeeded.clone();
        got_succeeded.sort();
        assert_eq!(
            got_succeeded, expected_succeeded,
            "case {case:?}: only the names the catalog still held can be deleted, got \
             {succeeded:?}"
        );
        let reported: std::collections::BTreeSet<String> = errors.keys().cloned().collect();
        assert_eq!(
            reported, expected_missed,
            "case {case:?}: every entry the catalog held nothing under must be reported under \
             Errors, got {errors:?}"
        );
        for (name, (code, message)) in &errors {
            assert_eq!(
                code, MISS_ERROR_CODE,
                "case {case:?}: entry {name:?} must carry this batch's per-entry code, got \
                 {code:?}"
            );
            assert_eq!(
                message,
                &expected_miss(name),
                "case {case:?}: entry {name:?} must carry the connection-miss wording {:?}, got \
                 {message:?}",
                expected_miss(name)
            );
            // The fixed text is followed by the requested name ALONE: no catalog, no
            // account, nothing of the batch around the entry.
            assert_eq!(
                message.strip_prefix("Connection not found "),
                Some(name.as_str()),
                "case {case:?}: the fixed text must be followed by the requested name alone, got \
                 {message:?}"
            );
            assert_eq!(
                message.contains(ACCOUNT_ID),
                name.contains(ACCOUNT_ID),
                "case {case:?}: entry {name:?} may name the account only where the request's own \
                 name does, got {message:?}"
            );
        }

        // What the batch reported is what the catalog now holds: a deleted name resolves for
        // nobody, a held name the request never reached is still there, and so is the
        // bystander.
        for name in &held {
            let expected_present = still_there.contains(name);
            assert_eq!(
                is_stored(&router, name).await,
                expected_present,
                "case {case:?}: connection {name:?} must {} the batch",
                if expected_present {
                    "survive"
                } else {
                    "be gone after"
                }
            );
        }
        assert!(
            is_stored(&router, "bystander").await,
            "case {case:?}: a name the request never carried must survive the batch"
        );
    }
}

/// A `CatalogId` naming ANOTHER account is refused as unauthorized, before any entry is
/// looked up: nothing of this account's catalog is deleted and no per-entry miss is
/// reported for a catalog the caller holds no grant on.
#[tokio::test]
async fn a_foreign_catalog_batch_is_refused_and_deletes_nothing() {
    let router = emulator();
    given_connection(&router, "local-conn").await;

    let (status, body) = call(
        &router,
        "BatchDeleteConnection",
        &json!({ "CatalogId": "210987654321", "ConnectionNameList": ["local-conn"] }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a foreign catalog batch must be refused, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with("AccessDeniedException"),
        "expected AccessDeniedException, got {}",
        error_code(&body)
    );
    assert!(
        is_stored(&router, "local-conn").await,
        "the refused batch must delete nothing"
    );
}
