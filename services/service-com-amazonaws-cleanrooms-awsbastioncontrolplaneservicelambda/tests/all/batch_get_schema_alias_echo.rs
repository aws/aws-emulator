// SPDX-License-Identifier: CC0-1.0

//! What a schema lookup says about the NAME the caller asked for.
//!
//! RULE: a relation of a collaboration is addressed by its alias exactly as the alias is
//! stored, so a requested name that differs from a stored one in any character — its case
//! included — resolves to nothing; and a refusal of such a lookup names the RELATION the
//! requested alias denotes, which is that alias folded to lower case, both in the row of a
//! batched read (`errors[].name` and the sentence beside it) and in the single read's own
//! `ResourceNotFoundException`.
//!
//! The rows differ along what the rule generalises over: the case of the requested alias (as
//! stored, folded down, folded up, one segment re-cased), an alias that differs in its
//! spacing, and an alias never contributed at all. Every request goes over the wire through
//! the same `MultiServiceRouter` the production router uses.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{
    account_id, error_code, error_message, minimal_collaboration, Emulator,
};
use super::cleanrooms_configured_table::create_body;

/// The alias the relation under test reaches the collaboration under, spelled in mixed case
/// with a hyphen and a space — a value the model's `TableAlias` expression admits
/// (`smithy_query(query="shape", shape="TableAlias")`).
const STORED_ALIAS: &str = "Orders-2024 Q1";

/// The sentence a schema lookup states when the collaboration holds no relation under the
/// requested name, as this API words it: the collaboration the lookup was scoped to and the
/// relation the requested alias denotes.
fn not_found_message(collaboration_id: &str, relation: &str) -> String {
    format!("No such schema with collaborationId: {collaboration_id} and name: {relation}")
}

/// A collaboration of the caller's holding ONE relation under [`STORED_ALIAS`]: the
/// collaboration id.
async fn given_the_stored_relation(emulator: &Emulator) -> String {
    let (status, created) = emulator
        .create_collaboration(minimal_collaboration("batch-schema-alias-echo"))
        .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateCollaboration 200, got {status} with {created}"
    );
    let collaboration_id = created["collaboration"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no collaboration.id in {created}"))
        .to_string();

    let (status, joined) = emulator
        .create_membership(json!({
            "collaborationIdentifier": collaboration_id,
            "queryLogStatus": "ENABLED",
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateMembership 200, got {status} with {joined}"
    );
    let membership_id = joined["membership"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no membership.id in {joined}"))
        .to_string();

    let (status, table) = emulator
        .create_configured_table(create_body(
            "alias_echo_table",
            "GLUE",
            "DIRECT_QUERY",
            None,
            2,
        ))
        .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateConfiguredTable 200, got {status} with {table}"
    );
    let table_id = table["configuredTable"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no configuredTable.id in {table}"))
        .to_string();

    let (status, associated) = emulator
        .call(
            "POST",
            &format!("/memberships/{membership_id}/configuredTableAssociations"),
            Some(json!({
                "name": STORED_ALIAS,
                "configuredTableIdentifier": table_id,
                "roleArn": format!("arn:aws:iam::{}:role/clean-rooms-alias-echo", account_id()),
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateConfiguredTableAssociation 200 for {STORED_ALIAS:?}, got {status} \
         with {associated}"
    );
    assert_eq!(
        associated["configuredTableAssociation"]["name"].as_str(),
        Some(STORED_ALIAS),
        "setup: the association must keep the alias as sent, got {associated}"
    );

    collaboration_id
}

/// The `name` of every row of one of the answer's two lists, in the order it carries them.
fn names_of(rows: &Value) -> Vec<String> {
    rows.as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| row["name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The alias as ONE URI path segment: a `TableAlias` may carry a space, which a URI states
/// percent-encoded.
fn label(alias: &str) -> String {
    alias.replace(' ', "%20")
}

/// One row of the table: the alias a request carries, whether the collaboration holds a
/// relation under exactly that name, and the relation name that alias denotes.
struct AliasCase {
    case: &'static str,
    requested: &'static str,
    resolves: bool,
    relation: &'static str,
}

/// Every row: the stored spelling resolves, every other spelling resolves to nothing, and
/// each one denotes its own folded relation name.
const ROWS: [AliasCase; 6] = [
    AliasCase {
        case: "the alias as stored",
        requested: STORED_ALIAS,
        resolves: true,
        relation: "orders-2024 q1",
    },
    AliasCase {
        case: "the alias folded to lower case",
        requested: "orders-2024 q1",
        resolves: false,
        relation: "orders-2024 q1",
    },
    AliasCase {
        case: "the alias folded to upper case",
        requested: "ORDERS-2024 Q1",
        resolves: false,
        relation: "orders-2024 q1",
    },
    AliasCase {
        case: "the alias with one segment re-cased",
        requested: "Orders-2024 q1",
        resolves: false,
        relation: "orders-2024 q1",
    },
    AliasCase {
        case: "the alias without its space",
        requested: "Orders-2024Q1",
        resolves: false,
        relation: "orders-2024q1",
    },
    AliasCase {
        case: "an alias never contributed",
        requested: "Unrelated_Relation",
        resolves: false,
        relation: "unrelated_relation",
    },
];

/// RULE: only the alias as stored resolves, and every row that answers a name that did not
/// resolve names the relation that name denotes.
#[tokio::test]
async fn a_batched_schema_read_names_the_relation_each_requested_alias_denotes() {
    let emulator = Emulator::new();
    let collaboration_id = given_the_stored_relation(&emulator).await;

    // Every row in ONE batch first: the answer partitions the requested names into the rows
    // that resolved and the rows that did not, each list in request order.
    let requested: Vec<String> = ROWS.iter().map(|row| row.requested.to_string()).collect();
    let (status, answer) = emulator
        .call(
            "POST",
            &format!("/collaborations/{collaboration_id}/batch-schema"),
            Some(json!({ "names": requested })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected 200, got {status} with {answer}",
        "every alias in one batch"
    );
    let found: Vec<String> = ROWS
        .iter()
        .filter(|row| row.resolves)
        .map(|row| row.requested.to_string())
        .collect();
    let missing: Vec<String> = ROWS
        .iter()
        .filter(|row| !row.resolves)
        .map(|row| row.relation.to_string())
        .collect();
    assert_eq!(
        names_of(&answer["schemas"]),
        found,
        "case {:?}: expected the schemas {found:?}, got {answer}",
        "every alias in one batch"
    );
    assert_eq!(
        names_of(&answer["errors"]),
        missing,
        "case {:?}: expected error rows naming {missing:?}, got {answer}",
        "every alias in one batch"
    );

    // And each alias on its own, so no row's answer depends on the company it keeps.
    for row in &ROWS {
        let case = row.case;
        let (status, answer) = emulator
            .call(
                "POST",
                &format!("/collaborations/{collaboration_id}/batch-schema"),
                Some(json!({ "names": [row.requested] })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {answer}"
        );
        if row.resolves {
            assert_eq!(
                names_of(&answer["schemas"]),
                vec![row.requested.to_string()],
                "case {case:?}: expected the stored relation, got {answer}"
            );
            assert_eq!(
                names_of(&answer["errors"]),
                Vec::<String>::new(),
                "case {case:?}: expected no error row, got {answer}"
            );
            continue;
        }
        assert_eq!(
            names_of(&answer["schemas"]),
            Vec::<String>::new(),
            "case {case:?}: expected no schema to resolve, got {answer}"
        );
        assert_eq!(
            names_of(&answer["errors"]),
            vec![row.relation.to_string()],
            "case {case:?}: expected the error row to name {:?}, got {answer}",
            row.relation
        );
        assert_eq!(
            answer["errors"][0]["message"].as_str(),
            Some(not_found_message(&collaboration_id, row.relation).as_str()),
            "case {case:?}: expected the lookup sentence naming {:?}, got {answer}",
            row.relation
        );
        assert_eq!(
            answer["errors"][0]["code"].as_str(),
            Some("404"),
            "case {case:?}: expected the status of the single read's refusal, got {answer}"
        );
    }
}

/// RULE: the single read of the same name answers the same lookup failure — a 404
/// `ResourceNotFoundException` whose sentence names the relation the requested alias denotes.
#[tokio::test]
async fn a_single_schema_read_names_the_relation_the_requested_alias_denotes() {
    let emulator = Emulator::new();
    let collaboration_id = given_the_stored_relation(&emulator).await;

    for row in &ROWS {
        let case = row.case;
        let (status, answer) = emulator
            .call(
                "GET",
                &format!(
                    "/collaborations/{collaboration_id}/schemas/{}",
                    label(row.requested)
                ),
                None,
            )
            .await;
        if row.resolves {
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetSchema 200, got {status} with {answer}"
            );
            assert_eq!(
                answer["schema"]["name"].as_str(),
                Some(row.requested),
                "case {case:?}: expected the relation as stored, got {answer}"
            );
            continue;
        }
        assert_eq!(
            status, 404,
            "case {case:?}: expected GetSchema 404, got {status} with {answer}"
        );
        assert_eq!(
            error_code(&answer),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {answer}"
        );
        assert_eq!(
            error_message(&answer),
            not_found_message(&collaboration_id, row.relation),
            "case {case:?}: expected the lookup sentence naming {:?}, got {answer}",
            row.relation
        );
    }
}
