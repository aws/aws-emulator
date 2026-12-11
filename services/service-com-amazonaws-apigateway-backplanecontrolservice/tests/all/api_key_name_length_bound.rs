// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the length bound an API key `name` is held to.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. [`Gateway`] and friends are this crate's one
//! wire-test harness, reused from `rest_api_lifecycle` and `api_key_lifecycle`.
//!
//! The RULE under test, asserted over SETS of inputs rather than one recorded call: an
//! API key `name` is accepted up to [`MAX_NAME_CHARS`] characters and stored verbatim,
//! and one character past that bound is refused with the modelled 400
//! `BadRequestException` stating [`NAME_TOO_LONG`] — the same bound and the same sentence
//! whichever call carries the name (`CreateApiKey`, `UpdateApiKey`'s `/name` patch, or a
//! row of an `ImportApiKeys` payload), and a key created with a name at the bound is read
//! back and listed like any other.
//!
//! The tables' rows differ along what the rule generalises over: the name's LENGTH (at
//! the bound, inside it, one past it and well past it), WHICH call carries the name, and
//! — for the import — which row of the payload breaks the bound.

use serde_json::{json, Value};

use crate::api_key_import::{import, imported_ids};
use crate::rest_api_lifecycle::{page_items, string_member, Answer, Gateway};

/// AWS's bound on an API key `name`: 1024 characters. `CreateApiKey$name` carries no
/// `@length` in the model (`smithy_query(query="operation", operation="CreateApiKey")`),
/// so the bound is the service's recorded behavior — a name of exactly this many
/// characters is created, one character more is refused.
///
/// Written out here from the published bound rather than imported from the handler's own
/// constant ON PURPOSE, as in the sibling `api_key_lifecycle` and `api_key_import` suites:
/// a bound test that reads the bound from the code it is testing cannot fail.
const MAX_NAME_CHARS: usize = 1024;

/// AWS's sentence for a `name` past [`MAX_NAME_CHARS`]: entirely fixed text, with the
/// bound being the service's own rather than anything taken from the request — no name,
/// and no length, from the rejected request appears in it.
const NAME_TOO_LONG: &str = "Invalid API Key name, can be at most 1024 characters.";

/// The longest caller-supplied string this service stores for a member whose length API
/// Gateway publishes none for. A name is NOT one of those members — it has a published
/// bound of its own — so a name of this many characters is one row of the accepted table:
/// it sits well inside [`MAX_NAME_CHARS`].
const GENERIC_STRING_GUARD_CHARS: usize = 512;

/// The error code every refusal in this suite carries.
const BAD_REQUEST: &str = "BadRequestException";

/// A name of exactly `length` characters, opening with `tag` so no two cases share one
/// name and the padding is visibly padding.
fn name_of(length: usize, tag: &str) -> String {
    let mut name: String = format!("{tag}-").chars().take(length).collect();
    while name.chars().count() < length {
        name.push('n');
    }
    name
}

/// Assert `answer` is the modelled 400 refusal stating exactly [`NAME_TOO_LONG`].
fn assert_name_refused(answer: &Answer, case: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case}: expected HTTP 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error.as_deref(),
        Some(BAD_REQUEST),
        "case {case}: expected {BAD_REQUEST}, got {:?} with {:?}",
        answer.error,
        answer.body
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(NAME_TOO_LONG),
        "case {case}: expected the message {NAME_TOO_LONG:?}, got {:?}",
        answer.body["message"]
    );
}

/// The lengths the rule is asserted over: inside the bound, AT the bound, and past it —
/// one character past and well past.
fn length_rows() -> Vec<(usize, bool)> {
    vec![
        (1, true),
        (64, true),
        (GENERIC_STRING_GUARD_CHARS, true),
        (MAX_NAME_CHARS - 1, true),
        (MAX_NAME_CHARS, true),
        (MAX_NAME_CHARS + 1, false),
        (MAX_NAME_CHARS * 2, false),
    ]
}

/// The names the listing reports, read over a page large enough to hold every key this
/// suite creates.
async fn listed_names(gateway: &Gateway, case: &str) -> Vec<String> {
    let answer = gateway.call("GET", "/apikeys?limit=500", None).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected GetApiKeys to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    page_items(&answer.body, case)
        .iter()
        .map(|item| string_member(item, "name", case))
        .collect()
}

#[tokio::test]
async fn a_created_api_key_name_is_accepted_up_to_the_published_bound_and_refused_past_it() {
    let gateway = Gateway::new();
    let mut created_names: Vec<String> = Vec::new();

    for (length, accepted) in length_rows() {
        let case = format!("CreateApiKey(name of {length} characters)");
        let name = name_of(length, "create");
        let answer = gateway
            .call(
                "POST",
                "/apikeys",
                Some(json!({ "name": name, "description": "a name at the length bound" })),
            )
            .await;

        if !accepted {
            assert_name_refused(&answer, &case);
            continue;
        }

        assert_eq!(
            answer.status, 201,
            "case {case}: expected 201 inside the bound, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["name"].as_str(),
            Some(name.as_str()),
            "case {case}: expected the submitted name echoed verbatim, got {:?}",
            answer.body["name"]
        );
        // The create's answer is a STORED record, so the same name comes back from the
        // key's own read.
        let id = string_member(&answer.body, "id", &case);
        let read = gateway.call("GET", &format!("/apikeys/{id}"), None).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected GetApiKey({id}) to answer 200, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body["name"].as_str(),
            Some(name.as_str()),
            "case {case}: expected the stored name read back, got {:?}",
            read.body["name"]
        );
        created_names.push(name);
    }

    // Every accepted key is in the listing, and no refused one is.
    let listed = listed_names(&gateway, "GetApiKeys after the table").await;
    for name in &created_names {
        assert!(
            listed.contains(name),
            "case GetApiKeys: expected the listing to hold the key named with {} \
             characters, got {} keys",
            name.chars().count(),
            listed.len()
        );
    }
    assert_eq!(
        listed.len(),
        created_names.len(),
        "case GetApiKeys: expected only the accepted keys to be listed, got {} keys",
        listed.len()
    );
}

#[tokio::test]
async fn a_patched_api_key_name_is_held_to_the_same_bound() {
    let gateway = Gateway::new();
    let created = gateway
        .call("POST", "/apikeys", Some(json!({ "name": "patched-key" })))
        .await;
    assert_eq!(
        created.status, 201,
        "case CreateApiKey(for the patch table): expected 201, got {} with {:?}",
        created.status, created.body
    );
    let id = string_member(&created.body, "id", "CreateApiKey(for the patch table)");
    let uri = format!("/apikeys/{id}");
    // What the record carries now: a refused patch must leave it exactly there, and an
    // accepted one becomes what the next refused row has to find.
    let mut stored = string_member(&created.body, "name", "CreateApiKey(for the patch table)");

    for (length, accepted) in length_rows() {
        let case = format!("UpdateApiKey(/name of {length} characters)");
        let name = name_of(length, "patch");
        let answer = gateway
            .call(
                "PATCH",
                &uri,
                Some(json!({
                    "patchOperations": [
                        { "op": "replace", "path": "/name", "value": name },
                    ],
                })),
            )
            .await;

        if !accepted {
            assert_name_refused(&answer, &case);
            let read = gateway.call("GET", &uri, None).await;
            assert_eq!(
                read.body["name"].as_str(),
                Some(stored.as_str()),
                "case {case}: a refused patch must leave the name alone, got {:?}",
                read.body["name"]
            );
            continue;
        }

        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200 inside the bound, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["name"].as_str(),
            Some(name.as_str()),
            "case {case}: expected the patched name back, got {:?}",
            answer.body["name"]
        );
        let read = gateway.call("GET", &uri, None).await;
        assert_eq!(
            read.body["name"].as_str(),
            Some(name.as_str()),
            "case {case}: expected the patched name to be stored, got {:?}",
            read.body["name"]
        );
        stored = name;
    }
}

/// An API key file whose rows carry `names`, each with a distinct well-formed value —
/// 26 characters, inside the published 20-to-128 range for an API key value, and keyed on
/// `tag` so no two payloads of this suite offer a value the account already holds.
fn import_document(tag: &str, names: &[String]) -> String {
    let mut document = String::from("key,name\n");
    for (row, name) in names.iter().enumerate() {
        document.push_str(&format!("imported-api-key-name-{tag}-{row:02},{name}\n"));
    }
    document
}

#[tokio::test]
async fn an_imported_api_key_name_is_held_to_the_same_bound() {
    let gateway = Gateway::new();
    // One payload per row position of the over-long name, so the rows around the skipped
    // one are asserted to be imported either way.
    for over_long_row in [0_usize, 1] {
        let case = format!("ImportApiKeys(over-long name in row {})", over_long_row + 1);
        let names: Vec<String> = (0..2)
            .map(|row| {
                let length = if row == over_long_row {
                    MAX_NAME_CHARS + 1
                } else {
                    MAX_NAME_CHARS
                };
                name_of(length, &format!("import-{over_long_row}-{row}"))
            })
            .collect();

        let answer = import(
            &gateway,
            &import_document(&over_long_row.to_string(), &names),
            false,
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "case {case}: expected 201, got {} with {:?}",
            answer.status, answer.body
        );

        // The row at the bound is created; the row past it is skipped, with the name
        // rule's own sentence as the reason.
        let imported = imported_ids(&answer.body, &case);
        assert_eq!(
            imported.len(),
            1,
            "case {case}: expected the row at the bound to be the only key created, got {imported:?}"
        );
        let read = gateway
            .call("GET", &format!("/apikeys/{}", imported[0]), None)
            .await;
        let kept = names
            .iter()
            .find(|name| name.chars().count() == MAX_NAME_CHARS)
            .expect("the table always carries one name at the bound");
        assert_eq!(
            read.body["name"].as_str(),
            Some(kept.as_str()),
            "case {case}: expected the name at the bound stored verbatim, got {:?}",
            read.body["name"]
        );

        let warnings: Vec<&str> = answer.body["warnings"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: expected a warnings array, got {:?}",
                    answer.body
                )
            })
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(
            warnings.len(),
            1,
            "case {case}: expected one warning for the skipped row, got {warnings:?}"
        );
        assert!(
            warnings[0].ends_with(NAME_TOO_LONG)
                && warnings[0].contains(&format!("{}.", over_long_row + 1)),
            "case {case}: expected the skipped row's warning to name row {} and state \
             {NAME_TOO_LONG:?}, got {:?}",
            over_long_row + 1,
            warnings[0]
        );
    }
}
