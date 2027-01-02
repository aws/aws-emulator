// SPDX-License-Identifier: CC0-1.0

//! What Personalize SAYS about a `datasetType` that names none of its dataset types.
//!
//! `CreateDataset`'s `datasetType` is a plain string shape — `com.amazonaws.personalize#DatasetType`
//! carries a `@length` of 0..256 and the expression `^[A-Za-z_]+$` and nothing else
//! (`smithy_query(query="shape", shape="DatasetType")`) — so the set of types is not a
//! schema constraint the wire boundary checks: it is a lookup the SERVICE makes against the
//! types it documents ("One of the following (case insensitive) values: Interactions, Items,
//! Users, Actions, Action_Interactions"). A value that satisfies the expression and resolves
//! to no type has therefore broken no constraint, and the refusal is this service's own
//! modelled `InvalidInputException` worded for that lookup: `<the value> is not a valid
//! dataset type`, whose only variable part is the value the request wrote, in the characters
//! it wrote it in.
//!
//! The rows below span what the rule generalises over: the SHAPE of the off-list value (a
//! near-miss of a documented type, a singular of one, a plural of one, a plausible
//! Personalize word that names no type, an underscored name, and a value carrying only the
//! expression's other admitted character), and the casing it is written in. The recorded
//! case — a value naming a kind of event rather than a dataset type — is one row among them.
//!
//! The expectation is written out here rather than read from `crate::state`, so a test
//! asserting the emulator's own helper cannot pass whatever that helper says.

use serde_json::json;

use crate::dataset_group_lifecycle::{
    avro_schema, await_active, create_active_group, create_schema, error_code, error_message,
    list_all, Emulator,
};

/// The status this service answers every client error with.
const REFUSED_STATUS: u16 = 400;

/// The modelled error a `CreateDataset` whose input it cannot use answers
/// (`smithy_query(query="operation", operation="CreateDataset")`: `InvalidInputException`,
/// HTTP 400 — "Provide a valid value for the field or parameter").
const INVALID_INPUT_EXCEPTION: &str = "InvalidInputException";

/// The sentence a value naming no dataset type is refused with.
fn off_list_message(value: &str) -> String {
    format!("{value} is not a valid dataset type")
}

/// Values matching `^[A-Za-z_]+$` that name no dataset type. Each row is paired with why it
/// is interesting; none is a case-insensitive spelling of one of the documented five.
const OFF_LIST_TYPES: &[(&str, &str)] = &[
    // The recorded case: a kind of event, not a type of dataset.
    ("Clicks", "a kind of event rather than a dataset type"),
    // A documented type short of its last letter.
    ("Interaction", "a documented type missing its plural"),
    // The singular of another documented type, upper-cased.
    ("ITEM", "the singular of a documented type, upper-cased"),
    // A plural of a word the service uses for something else entirely.
    ("Schemas", "a plural of another resource of the service"),
    // An underscored name in the shape of the one documented underscored type.
    (
        "Item_Interactions",
        "an underscored name no documented type spells",
    ),
    // Only the expression's other admitted character, so the value is pattern-legal and
    // names nothing at all.
    ("_", "the expression's separator alone"),
    // A documented type with another documented type appended: neither spelling resolves.
    ("UsersItems", "two documented types run together"),
];

#[tokio::test]
async fn a_dataset_type_naming_no_type_is_refused_with_the_service_s_lookup_sentence() {
    let emulator = Emulator::new();

    // A real group and a real schema, so the refusal is about the type alone: neither
    // reference the request names resolves to nothing.
    let group_arn = create_active_group(&emulator, "off-list-type-dsg", "off-list types").await;
    let schema_arn = create_schema(
        &emulator,
        "off-list-type-schema",
        &avro_schema("Interactions"),
        "off-list types",
    )
    .await;

    for (value, why) in OFF_LIST_TYPES {
        let case = format!("datasetType {value:?} ({why})");
        let (status, answered) = emulator
            .call(
                "CreateDataset",
                json!({
                    "name": "off-list-type-ds",
                    "schemaArn": schema_arn,
                    "datasetGroupArn": group_arn,
                    "datasetType": value,
                }),
            )
            .await;
        assert_eq!(
            status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} {answered:?}"
        );
        assert!(
            error_code(&answered).contains(INVALID_INPUT_EXCEPTION),
            "case {case:?}: expected {INVALID_INPUT_EXCEPTION}, got {answered:?}"
        );
        let message = error_message(&answered);
        let expected = off_list_message(value);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The lookup is the service's and not the boundary's, so the sentence carries no
        // clause of the constraint envelope and names no member path.
        for absent in [
            "failed to satisfy constraint",
            "validation error",
            "datasetType",
        ] {
            assert!(
                !message.contains(absent),
                "case {case:?}: expected no {absent:?} in the sentence, got {message:?}"
            );
        }
    }

    // None of those refusals created anything.
    let listed = list_all(
        &emulator,
        "ListDatasets",
        "datasets",
        Some(("datasetGroupArn", &group_arn)),
        None,
    )
    .await;
    assert!(
        listed.is_empty(),
        "case \"after every off-list refusal\": expected no datasets, got {listed:?}"
    );
}

#[tokio::test]
async fn a_documented_dataset_type_is_still_created_and_read_back() {
    let emulator = Emulator::new();

    // The sentence above is how a value that resolves to NOTHING is stated; the lookup
    // itself is unchanged, so a documented type still creates the dataset it names and a
    // read reports it.
    let case = "datasetType \"Items\"";
    let group_arn = create_active_group(&emulator, "off-list-type-served", case).await;
    let schema_arn = create_schema(
        &emulator,
        "off-list-type-served-schema",
        &avro_schema("Items"),
        case,
    )
    .await;

    let (status, created) = emulator
        .call(
            "CreateDataset",
            json!({
                "name": "off-list-type-served-ds",
                "schemaArn": schema_arn,
                "datasetGroupArn": group_arn,
                "datasetType": "Items",
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateDataset to answer 200, got {status} {created:?}"
    );
    let arn = created["datasetArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a datasetArn, got {created:?}"))
        .to_string();

    let dataset = await_active(
        &emulator,
        "DescribeDataset",
        "datasetArn",
        "dataset",
        &arn,
        case,
    )
    .await;
    assert_eq!(
        dataset["datasetType"].as_str(),
        Some("ITEMS"),
        "case {case:?}: expected the stored dataset type, got {dataset:?}"
    );
}
