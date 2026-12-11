// SPDX-License-Identifier: CC0-1.0

//! `ListSchemas` over the wire, as a table rather than a single call.
//!
//! RULE: a `List*` of this service REPORTS what the account holds — it answers HTTP 200
//! with the summary of every resource of its kind, writes nothing, and never refuses
//! because the account holds none. `maxResults` bounds ONE page, the `nextToken` a page
//! hands back resumes after the item that page ended on, the last page carries no token,
//! and a `nextToken` the listing did not itself issue is `InvalidNextTokenException`
//! (400).
//!
//! The rows vary what the rule generalises over: how many schemas exist (none through
//! several), the page size (absent, each published bound, and sizes between), the shape of
//! each schema (its name, its Avro document, whether it belongs to a domain), and the
//! form of the `nextToken` offered. The bundled issue's own step — `ListSchemas` with no
//! parameters at all — is one row among them.

use serde_json::{json, Number, Value};

use crate::dataset_group_lifecycle::{
    avro_schema, create_active_group, create_dataset, create_schema, error_code, list_all, Emulator,
    ACCOUNT, REGION,
};

/// One schema a row creates: its name, its Avro document, and the `Domain` it is created
/// with (`None` for a schema outside a Domain dataset group).
///
/// The domains are the model's own `Domain` enum values (`DOMAIN_VALUES` in
/// `src/ops/types/shared_types.rs`), and `ECOMMERCE` is the entry the issue never cited.
const SCHEMA_CATALOG: &[(&str, &str, Option<&str>)] = &[
    ("A", "Interactions", None),
    ("items9", "Items", Some("ECOMMERCE")),
    ("vod_users", "Users", Some("VIDEO_ON_DEMAND")),
    ("my-actions-schema", "Actions", None),
    ("action_interactions-1", "Action_Interactions", None),
];

/// The ARN this service mints for the schema `name`, as `src/state.rs::schema_arn` builds
/// it — so a row can predict the key the listing orders by.
fn expected_schema_arn(name: &str) -> String {
    format!("arn:aws:personalize:{REGION}:{ACCOUNT}:schema/{name}")
}

/// Create the catalog's schemas and return their ARNs in the order the listing must
/// report them (the store is keyed by ARN, so that order is the ARNs' own).
async fn create_catalog(emulator: &Emulator) -> Vec<String> {
    let mut arns: Vec<String> = Vec::new();
    for (name, dataset_type, domain) in SCHEMA_CATALOG {
        let arn = match domain {
            // `create_schema` covers the domain-less form; a domain schema is created
            // here, with the `domain` the row names.
            None => create_schema(emulator, name, &avro_schema(dataset_type), name).await,
            Some(domain) => {
                let (status, body) = emulator
                    .call(
                        "CreateSchema",
                        json!({
                            "name": name,
                            "schema": avro_schema(dataset_type),
                            "domain": domain,
                        }),
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {name:?}: expected CreateSchema to answer 200, got {status} {body:?}"
                );
                body["schemaArn"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {name:?}: expected a schemaArn, got {body:?}"))
                    .to_string()
            }
        };
        assert_eq!(
            arn,
            expected_schema_arn(name),
            "case {name:?}: expected the ARN this service mints for the name"
        );
        arns.push(arn);
    }
    arns.sort();
    arns
}

/// The `schemaArn` of each listed summary.
fn listed_arns(listed: &[Value]) -> Vec<String> {
    listed
        .iter()
        .map(|summary| summary["schemaArn"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[tokio::test]
async fn list_schemas_reports_every_schema_at_every_page_size() {
    let emulator = Emulator::new();

    // An account holding no schema at all: a 200 with an empty list, never an error —
    // and that is true of the issue's own step, `ListSchemas` with no parameters.
    for max_results in [None, Some(1), Some(100)] {
        let case = format!("an empty account at maxResults {max_results:?}");
        let listed = list_all(&emulator, "ListSchemas", "schemas", None, max_results).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: expected no schema, got {listed:?}"
        );
    }

    let expected = create_catalog(&emulator).await;

    // `maxResults` is modelled 1..100: every size inside the range reports exactly the
    // catalog, as does an absent `maxResults`, and both published bounds are accepted.
    for max_results in [None, Some(1), Some(2), Some(3), Some(5), Some(100)] {
        let case = format!("maxResults {max_results:?}");
        let listed = list_all(&emulator, "ListSchemas", "schemas", None, max_results).await;
        assert_eq!(
            listed_arns(&listed),
            expected,
            "case {case:?}: expected every created schema exactly once, in ARN order"
        );

        for summary in &listed {
            let arn = summary["schemaArn"].as_str().unwrap_or_default();
            let name = summary["name"].as_str().unwrap_or_default();
            let created_with = SCHEMA_CATALOG
                .iter()
                .find(|(candidate, _, _)| *candidate == name)
                .unwrap_or_else(|| panic!("case {case:?}: unexpected schema {summary:?}"));
            assert_eq!(
                arn,
                expected_schema_arn(name),
                "case {case:?}: expected {name:?}'s own ARN, got {summary:?}"
            );
            assert!(
                summary["creationDateTime"].is_number()
                    && summary["lastUpdatedDateTime"].is_number(),
                "case {case:?}: expected {name:?} to carry both timestamps, got {summary:?}"
            );
            assert_eq!(
                summary["domain"].as_str(),
                created_with.2,
                "case {case:?}: expected {name:?}'s domain as created, got {summary:?}"
            );
            // "Provides a SUMMARY of the properties of a dataset schema. For a complete
            // listing, call the DescribeSchema API": the Avro document is the describe's
            // answer, not the listing's.
            assert!(
                summary["schema"].is_null(),
                "case {case:?}: expected {name:?}'s summary to carry no schema document, got \
                 {summary:?}"
            );
        }
    }

    // A listing REPORTS: two listings a call apart agree, and the document each schema was
    // created with is still served by the describe the summary points at.
    let again = list_all(&emulator, "ListSchemas", "schemas", None, None).await;
    assert_eq!(
        listed_arns(&again),
        expected,
        "case \"a second listing\": expected a read to change nothing"
    );
    for (name, dataset_type, _) in SCHEMA_CATALOG {
        let (status, body) = emulator
            .call_with_arn("DescribeSchema", "schemaArn", &expected_schema_arn(name))
            .await;
        assert_eq!(
            (status, body["schema"]["schema"].as_str()),
            (200, Some(avro_schema(dataset_type).as_str())),
            "case {name:?}: expected DescribeSchema to still serve the document it was created \
             with, got {status} {body:?}"
        );
    }
}

#[tokio::test]
async fn list_schemas_refuses_a_page_size_outside_the_modelled_range() {
    let emulator = Emulator::new();
    create_catalog(&emulator).await;

    // The modelled range is 1..100, so each value just outside it — and a negative one —
    // is refused before the handler runs.
    for max_results in [0, 101, -1] {
        let case = format!("maxResults {max_results}");
        let (status, body) = emulator
            .call("ListSchemas", json!({"maxResults": max_results}))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a maxResults outside 1..100, got {status} \
             {body:?}"
        );
    }
}

#[tokio::test]
async fn list_schemas_resumes_only_from_a_token_it_issued() {
    let emulator = Emulator::new();
    let expected = create_catalog(&emulator).await;

    // A real page of this listing, and a real page of a SIBLING listing: the first is the
    // only thing `ListSchemas` resumes from.
    let (status, body) = emulator
        .call("ListSchemas", json!({"maxResults": 1}))
        .await;
    assert_eq!(
        status, 200,
        "case \"a real page\": expected HTTP 200, got {status} {body:?}"
    );
    let own_token = body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case \"a real page\": expected a nextToken, got {body:?}"))
        .to_string();

    create_active_group(&emulator, "schema-token-dsg", "tokens").await;
    let (status, body) = emulator
        .call("ListDatasetGroups", json!({"maxResults": 1}))
        .await;
    assert_eq!(
        status, 200,
        "case \"a sibling listing's page\": expected HTTP 200, got {status} {body:?}"
    );
    let sibling_token = body["nextToken"].as_str().map(ToString::to_string);

    // Every form of token this listing did not issue.
    let mut refused: Vec<(String, String)> = vec![
        ("an arbitrary string".to_string(), "bogus".to_string()),
        (
            "an ARN pasted in raw".to_string(),
            expected[0].clone(),
        ),
        (
            "hex that decodes to no tagged key".to_string(),
            "6e6f742d612d746f6b656e".to_string(),
        ),
        ("the empty string".to_string(), String::new()),
    ];
    if let Some(sibling_token) = sibling_token {
        refused.push(("another listing's token".to_string(), sibling_token));
    }

    for (case, token) in refused {
        let (status, body) = emulator
            .call("ListSchemas", json!({"nextToken": token}))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
        assert!(
            error_code(&body).contains("InvalidNextTokenException"),
            "case {case:?}: expected InvalidNextTokenException, got {body:?}"
        );
    }

    // The token this listing issued resumes it, after the item its page ended on.
    let (status, body) = emulator
        .call("ListSchemas", json!({"nextToken": own_token}))
        .await;
    assert_eq!(
        status, 200,
        "case \"its own token\": expected HTTP 200, got {status} {body:?}"
    );
    let resumed = listed_arns(
        body["schemas"]
            .as_array()
            .unwrap_or_else(|| panic!("case \"its own token\": expected a schemas list, got {body:?}")),
    );
    assert_eq!(
        resumed,
        expected[1..].to_vec(),
        "case \"its own token\": expected the listing to resume after the first schema"
    );
}

// ---------------------------------------------------------------------------
// The resolution a reported timestamp carries
// ---------------------------------------------------------------------------
//
// RULE: every `Date` member of this service's outputs is an epoch-seconds timestamp with no
// `timestampFormat` override (`smithy_query(query="shape", shape="DatasetSchemaSummary")`),
// and such a value is reported at no finer than millisecond resolution — the sub-millisecond
// remainder of the instant the host clock handed out is not part of the modelled value. The
// rows below are each `Describe*`/`List*` of this crate that reports one; the helper every
// one of them funnels through is tabled in `src/state/reported_timestamps.rs`.

/// The most fractional digits an epoch-seconds timestamp of this service may carry: the
/// three of a millisecond.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// The number of fractional digits `number` spells on the wire, trailing zeros ignored.
///
/// `serde_json` reprints a parsed number as the shortest decimal that round-trips to it, so
/// these are the digits the response body carried.
fn fractional_digits(number: &Number, case: &str) -> usize {
    let rendered = number.to_string();
    assert!(
        !rendered.contains(['e', 'E']),
        "case {case:?}: expected a plain decimal epoch-seconds number, got {rendered:?}"
    );
    rendered
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.trim_end_matches('0').len())
}

/// Every `*DateTime` member `value` carries, as `(path, number)` pairs.
fn reported_timestamps(value: &Value, path: &str, found: &mut Vec<(String, Number)>) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                let child = format!("{path}.{name}");
                if name.ends_with("DateTime") && !member.is_null() {
                    match member {
                        Value::Number(number) => found.push((child.clone(), number.clone())),
                        other => panic!(
                            "expected {child} to be an epoch-seconds number, got {other:?}"
                        ),
                    }
                }
                reported_timestamps(member, &child, found);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                reported_timestamps(item, &format!("{path}[{index}]"), found);
            }
        }
        _ => {}
    }
}

/// The dataset types a row creates a schema and a dataset for. Source: this crate's own
/// `DATASET_TYPE_VALUES` / `REQUIRED_SCHEMA_FIELDS` in `src/state.rs`, which spell the types
/// Amazon Personalize publishes.
const TIMESTAMP_DATASET_TYPES: &[&str] = &["Interactions", "Items", "Users"];

#[tokio::test]
async fn every_reported_timestamp_carries_at_most_millisecond_resolution() {
    let emulator = Emulator::new();

    // One schema and one dataset of each type, inside one dataset group: between them the
    // resources cover every record this crate reports a created resource's timestamps from.
    let group = create_active_group(&emulator, "reported-timestamps-dsg", "timestamps").await;
    let mut schema_arns: Vec<String> = Vec::new();
    let mut dataset_arns: Vec<String> = Vec::new();
    for dataset_type in TIMESTAMP_DATASET_TYPES {
        let name = format!("reported-timestamps-{}", dataset_type.to_ascii_lowercase());
        let schema_arn = create_schema(
            &emulator,
            &name,
            &avro_schema(dataset_type),
            "timestamps",
        )
        .await;
        dataset_arns.push(
            create_dataset(&emulator, &group, &schema_arn, dataset_type, "timestamps").await,
        );
        schema_arns.push(schema_arn);
    }

    // A published recipe's catalog timestamps are reported through the same helper, so a
    // recipe read is a row too.
    let (status, body) = emulator.call("ListRecipes", json!({})).await;
    assert_eq!(
        status, 200,
        "case \"the recipe catalog\": expected HTTP 200, got {status} {body:?}"
    );
    let recipe_arn = body["recipes"][0]["recipeArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case \"the recipe catalog\": expected a recipe, got {body:?}"))
        .to_string();

    // Each row is one read: the listings at two page sizes, the catalog reads, and each
    // describe of a created resource. The issue's own step — `ListSchemas` with no
    // parameters — is the first row.
    let mut rows: Vec<(String, &str, Value)> = vec![
        ("ListSchemas".to_string(), "ListSchemas", json!({})),
        (
            "ListSchemas one page at a time".to_string(),
            "ListSchemas",
            json!({"maxResults": 1}),
        ),
        (
            "ListDatasetGroups".to_string(),
            "ListDatasetGroups",
            json!({}),
        ),
        ("ListDatasets".to_string(), "ListDatasets", json!({})),
        (
            "ListDatasets in a group".to_string(),
            "ListDatasets",
            json!({"datasetGroupArn": group}),
        ),
        ("ListRecipes".to_string(), "ListRecipes", json!({})),
        (
            "DescribeDatasetGroup".to_string(),
            "DescribeDatasetGroup",
            json!({"datasetGroupArn": group}),
        ),
        (
            "DescribeRecipe".to_string(),
            "DescribeRecipe",
            json!({"recipeArn": recipe_arn}),
        ),
    ];
    for schema_arn in &schema_arns {
        rows.push((
            format!("DescribeSchema {schema_arn}"),
            "DescribeSchema",
            json!({"schemaArn": schema_arn}),
        ));
    }
    for dataset_arn in &dataset_arns {
        rows.push((
            format!("DescribeDataset {dataset_arn}"),
            "DescribeDataset",
            json!({"datasetArn": dataset_arn}),
        ));
    }

    for (case, operation, request) in rows {
        let (status, body) = emulator.call(operation, request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer HTTP 200, got {status} {body:?}"
        );
        let mut found: Vec<(String, Number)> = Vec::new();
        reported_timestamps(&body, "$", &mut found);
        assert!(
            !found.is_empty(),
            "case {case:?}: expected the response to report a timestamp, got {body:?}"
        );
        for (path, number) in &found {
            let digits = fractional_digits(number, &case);
            assert!(
                digits <= MAX_FRACTIONAL_DIGITS,
                "case {case:?}: expected {path} to carry at most {MAX_FRACTIONAL_DIGITS} \
                 fractional digits, got {digits} in {number}"
            );
        }
    }
}

#[tokio::test]
async fn a_listed_timestamp_is_the_describes_and_neither_moves_between_reads() {
    let emulator = Emulator::new();
    let schema_arn = create_schema(
        &emulator,
        "reported-timestamps-stable",
        &avro_schema("Interactions"),
        "stable timestamps",
    )
    .await;

    /// The `(creationDateTime, lastUpdatedDateTime)` pair a read reports, as rendered.
    fn pair(resource: &Value, case: &str) -> (String, String) {
        let mut found: Vec<(String, Number)> = Vec::new();
        reported_timestamps(resource, "$", &mut found);
        let rendered = |member: &str| {
            found
                .iter()
                .find(|(path, _)| path.ends_with(member))
                .map(|(_, number)| number.to_string())
                .unwrap_or_else(|| panic!("case {case:?}: expected {member}, got {resource:?}"))
        };
        (rendered("creationDateTime"), rendered("lastUpdatedDateTime"))
    }

    let (status, body) = emulator
        .call_with_arn("DescribeSchema", "schemaArn", &schema_arn)
        .await;
    assert_eq!(
        status, 200,
        "case \"the describe\": expected HTTP 200, got {status} {body:?}"
    );
    let described = body["schema"].clone();
    let expected = pair(&described, "the describe");

    // Two listings and a second describe, a call apart: a read reports, so every one of
    // them spells the number the record was stored with.
    for case in ["the first listing", "the second listing"] {
        let listed = list_all(&emulator, "ListSchemas", "schemas", None, None).await;
        let summary = listed
            .iter()
            .find(|summary| summary["schemaArn"].as_str() == Some(schema_arn.as_str()))
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected the schema, got {listed:?}"));
        assert_eq!(
            pair(&summary, case),
            expected,
            "case {case:?}: expected the summary to report the describe's timestamps"
        );
    }
    let (status, body) = emulator
        .call_with_arn("DescribeSchema", "schemaArn", &schema_arn)
        .await;
    assert_eq!(
        status, 200,
        "case \"a second describe\": expected HTTP 200, got {status} {body:?}"
    );
    assert_eq!(
        pair(&body["schema"], "a second describe"),
        expected,
        "case \"a second describe\": expected a read to report the same instant"
    );

    // And the value is an instant of this run rather than a constant: past the epoch, and
    // a number rather than a string.
    let creation = described["creationDateTime"]
        .as_f64()
        .unwrap_or_else(|| panic!("case \"the describe\": expected a number, got {described:?}"));
    assert!(
        creation > 0.0,
        "case \"the describe\": expected an epoch-seconds instant, got {creation}"
    );
}
