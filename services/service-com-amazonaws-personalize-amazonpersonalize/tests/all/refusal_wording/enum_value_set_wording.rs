// SPDX-License-Identifier: CC0-1.0

//! What Personalize SAYS about a value outside the set an enumerated member admits.
//!
//! The refusal is the constraint envelope every AWS service states a boundary refusal in —
//! `N validation error(s) detected: ` over one clause per broken constraint — and the clause
//! about an enumerated member names the member path and the MODELLED VALUE SET alone:
//! `Value at '<member path>' failed to satisfy constraint: Member must satisfy enum value
//! set: [<the shape's values>]`. Nothing sits between `Value` and `at`: the sentence states
//! the choices the request had to make, not the one it made instead, so no token of the
//! submitted value is reflected back.
//!
//! That is a property of the CLASS and not of one member or one operation, so the rows below
//! span what the rule generalises over: the operation and what it creates, the member and its
//! depth in the request, which enumerated shape it targets and how many values that shape
//! admits, and the SHAPE of the off-set value (a plausible synonym, a value of another
//! member's set, a correctly spelled value in the wrong case, and one past the end of the
//! set). The recorded case — `CreateDatasetGroup` with a `domain` naming no domain — is one
//! row among them.
//!
//! Each value set is written out here rather than read from the model or the handler, so a
//! test asserting the emulator's own constant cannot pass itself; each comes from
//! `smithy_query(query="shape", shape="<Shape>")` on this service's model, cited per row.

use serde_json::{json, Value};

use crate::dataset_group_lifecycle::{
    error_code, error_message, list_all, Emulator, ACCOUNT, REGION,
};

/// The status AWS answers an input-constraint refusal with.
const REFUSED_STATUS: u16 = 400;

/// The error code it carries (`__type` on this service's awsJson1_1 envelope).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The two values `com.amazonaws.personalize#Domain` admits, in the order the shape
/// declares them. Source: `smithy_query(query="shape", shape="Domain")`.
const DOMAIN_VALUES: &[&str] = &["ECOMMERCE", "VIDEO_ON_DEMAND"];

/// The values `com.amazonaws.personalize#ImportMode` admits.
/// Source: `smithy_query(query="shape", shape="ImportMode")`.
const IMPORT_MODE_VALUES: &[&str] = &["FULL", "INCREMENTAL"];

/// The values `com.amazonaws.personalize#IngestionMode` admits.
/// Source: `smithy_query(query="shape", shape="IngestionMode")`.
const INGESTION_MODE_VALUES: &[&str] = &["BULK", "PUT", "ALL"];

/// The values `com.amazonaws.personalize#TrainingMode` admits.
/// Source: `smithy_query(query="shape", shape="TrainingMode")`.
const TRAINING_MODE_VALUES: &[&str] = &["FULL", "UPDATE", "AUTOTRAIN"];

/// The values `com.amazonaws.personalize#BatchInferenceJobMode` admits.
/// Source: `smithy_query(query="shape", shape="BatchInferenceJobMode")`.
const BATCH_INFERENCE_JOB_MODE_VALUES: &[&str] = &["BATCH_INFERENCE", "THEME_GENERATION"];

/// The values `com.amazonaws.personalize#ObjectiveSensitivity` admits.
/// Source: `smithy_query(query="shape", shape="ObjectiveSensitivity")`.
const OBJECTIVE_SENSITIVITY_VALUES: &[&str] = &["LOW", "MEDIUM", "HIGH", "OFF"];

/// A well-formed ARN of this service, for the members of a row that are not the one under
/// test, so each row breaks exactly one constraint.
fn personalize_arn(kind: &str, name: &str) -> String {
    format!("arn:aws:personalize:{REGION}:{ACCOUNT}:{kind}/{name}")
}

/// A well-formed IAM role ARN, which `com.amazonaws.personalize#RoleArn` admits.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// The sentence AWS states for `count` constraint violations.
fn envelope(count: usize, clauses: &[String]) -> String {
    let word = if count == 1 { "error" } else { "errors" };
    format!("{count} validation {word} detected: {}", clauses.join("; "))
}

/// The clause for one member outside its shape's value set: the member path and the set,
/// and no value at all.
fn enum_clause(member: &str, values: &[&str]) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must satisfy enum value set: \
         [{}]",
        values.join(", ")
    )
}

/// One row: a request naming a value no enumerated member of it admits.
struct EnumRow {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The member path the clause names, as the validating walk spells it.
    member: &'static str,
    /// The set that member's shape declares.
    values: &'static [&'static str],
    /// The value the request sent: the sentence may echo no part of it.
    sent: &'static str,
}

fn rows() -> Vec<EnumRow> {
    vec![
        // The recorded case: a dataset group in a domain Personalize does not have.
        EnumRow {
            case: "a dataset group in a domain the service does not have",
            operation: "CreateDatasetGroup",
            body: json!({"name": "enum-set-group", "domain": "RETAIL"}),
            member: "domain",
            values: DOMAIN_VALUES,
            sent: "RETAIL",
        },
        // The SAME enumerated shape on another operation, with a value that is one of the
        // set's own spelled in the wrong case: the set is case-sensitive, so this is off it.
        EnumRow {
            case: "a schema whose domain is a declared value in lower case",
            operation: "CreateSchema",
            body: json!({
                "name": "enum-set-schema",
                "schema": "{\"type\":\"record\",\"name\":\"Interactions\"}",
                "domain": "ecommerce",
            }),
            member: "domain",
            values: DOMAIN_VALUES,
            sent: "ecommerce",
        },
        // A two-value shape on a create whose other members are all ARNs and structures.
        EnumRow {
            case: "an import job in an import mode the service does not have",
            operation: "CreateDatasetImportJob",
            body: json!({
                "jobName": "enum-set-import",
                "datasetArn": personalize_arn("dataset", "enum-set/INTERACTIONS"),
                "dataSource": {"dataLocation": "s3://enum-set-bucket/interactions.csv"},
                "roleArn": role_arn("EnumSetImport"),
                "importMode": "PARTIAL",
            }),
            member: "importMode",
            values: IMPORT_MODE_VALUES,
            sent: "PARTIAL",
        },
        // A THREE-value shape, named with one of its own values in lower case.
        EnumRow {
            case: "an export job whose ingestion mode is a declared value in lower case",
            operation: "CreateDatasetExportJob",
            body: json!({
                "jobName": "enum-set-export",
                "datasetArn": personalize_arn("dataset", "enum-set/ITEMS"),
                "roleArn": role_arn("EnumSetExport"),
                "jobOutput": {"s3DataDestination": {"path": "s3://enum-set-bucket/export/"}},
                "ingestionMode": "bulk",
            }),
            member: "ingestionMode",
            values: INGESTION_MODE_VALUES,
            sent: "bulk",
        },
        // A value that belongs to ANOTHER member's set on this same service: off this one.
        EnumRow {
            case: "a solution version trained in another member's mode",
            operation: "CreateSolutionVersion",
            body: json!({
                "name": "enum-set-version",
                "solutionArn": personalize_arn("solution", "enum-set-solution"),
                "trainingMode": "INCREMENTAL",
            }),
            member: "trainingMode",
            values: TRAINING_MODE_VALUES,
            sent: "INCREMENTAL",
        },
        // An abbreviation of a declared value, on the create with the most members.
        EnumRow {
            case: "a batch inference job in an abbreviated mode",
            operation: "CreateBatchInferenceJob",
            body: json!({
                "jobName": "enum-set-batch",
                "solutionVersionArn": personalize_arn("solution", "enum-set-solution/1"),
                "jobInput": {"s3DataSource": {"path": "s3://enum-set-bucket/input/"}},
                "jobOutput": {"s3DataDestination": {"path": "s3://enum-set-bucket/output/"}},
                "roleArn": role_arn("EnumSetBatch"),
                "batchInferenceJobMode": "THEME",
            }),
            member: "batchInferenceJobMode",
            values: BATCH_INFERENCE_JOB_MODE_VALUES,
            sent: "THEME",
        },
        // A FOUR-value shape two levels DOWN, inside structures the request did carry: the
        // clause names the dotted path the walk spells and still states no value.
        EnumRow {
            case: "a solution whose optimization objective names a sensitivity past the set",
            operation: "CreateSolution",
            body: json!({
                "name": "enum-set-solution",
                "datasetGroupArn": personalize_arn("dataset-group", "enum-set-group"),
                "solutionConfig": {
                    "optimizationObjective": {
                        "itemAttribute": "PRICE",
                        "objectiveSensitivity": "MAXIMUM",
                    },
                },
            }),
            member: "solutionConfig.optimizationObjective.objectiveSensitivity",
            values: OBJECTIVE_SENSITIVITY_VALUES,
            sent: "MAXIMUM",
        },
    ]
}

#[tokio::test]
async fn a_value_outside_an_enumerated_set_is_stated_with_the_set_and_no_value() {
    let emulator = Emulator::new();

    for row in rows() {
        let EnumRow {
            case,
            operation,
            body,
            member,
            values,
            sent,
        } = row;
        let (status, answered) = emulator.call(operation, body).await;
        assert_eq!(
            status, REFUSED_STATUS,
            "case {case:?}: expected {operation} to answer HTTP {REFUSED_STATUS}, got {status} \
             {answered:?}"
        );
        assert!(
            error_code(&answered).contains(VALIDATION_EXCEPTION),
            "case {case:?}: expected {operation} to answer {VALIDATION_EXCEPTION}, got {answered:?}"
        );
        let message = error_message(&answered);
        let expected = envelope(1, &[enum_clause(member, values)]);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The value set names values of its own, so the check is for the submitted value
        // QUOTED the way the framework's value half quotes it.
        let quoted = format!("Value '{sent}'");
        assert!(
            !message.contains(&quoted),
            "case {case:?}: expected the sentence to quote nothing of {sent:?}, got {message:?}"
        );
    }

    // Nothing any of those refusals named was created: the set is judged at the boundary,
    // before a handler runs.
    for (collection, member) in [
        ("ListDatasetGroups", "datasetGroups"),
        ("ListSchemas", "schemas"),
        ("ListSolutions", "solutions"),
    ] {
        let listed = list_all(&emulator, collection, member, None, None).await;
        assert!(
            listed.is_empty(),
            "case \"after every off-set refusal\": expected {collection} to report nothing, got \
             {listed:?}"
        );
    }
}

#[tokio::test]
async fn an_off_set_value_is_stated_before_a_value_another_member_broke() {
    let emulator = Emulator::new();

    // A request breaking an enumerated member's set AND another member's expression is
    // stated as both clauses, each in its own rendering: the enumerated one names its set
    // without the value, and the `@pattern` one names the expression without the value too,
    // so nothing of either submitted value reaches the sentence.
    let case = "a dataset group off its domain set and outside its name expression";
    let (status, answered) = emulator
        .call(
            "CreateDatasetGroup",
            json!({"name": "-enum-set-pair", "domain": "RETAIL"}),
        )
        .await;
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} {answered:?}"
    );
    let message = error_message(&answered);
    assert!(
        message.contains(&enum_clause("domain", DOMAIN_VALUES)),
        "case {case:?}: expected the domain clause, got {message:?}"
    );
    for echoed in ["Value 'RETAIL'", "Value '-enum-set-pair'"] {
        assert!(
            !message.contains(echoed),
            "case {case:?}: expected the sentence to quote nothing of {echoed:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn every_declared_value_of_an_enumerated_member_is_still_accepted() {
    let emulator = Emulator::new();

    // The rendering above changes how a refusal READS; the CHECK still runs the value set
    // the model declares, so every value in it is served and reaches the resource a later
    // read reports. Both of `Domain`'s values are rows here, one per group.
    for (index, domain) in DOMAIN_VALUES.iter().enumerate() {
        let case = format!("a dataset group in the {domain} domain");
        let (status, created) = emulator
            .call(
                "CreateDatasetGroup",
                json!({"name": format!("enum-set-accepted-{index}"), "domain": domain}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateDatasetGroup to answer 200, got {status} {created:?}"
        );
        assert_eq!(
            created["domain"].as_str(),
            Some(*domain),
            "case {case:?}: expected the created domain, got {created:?}"
        );
        let arn = created["datasetGroupArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a datasetGroupArn, got {created:?}"))
            .to_string();

        let (status, described) = emulator
            .call("DescribeDatasetGroup", json!({"datasetGroupArn": arn}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeDatasetGroup to answer 200, got {status} \
             {described:?}"
        );
        assert_eq!(
            described["datasetGroup"]["domain"].as_str(),
            Some(*domain),
            "case {case:?}: expected the stored domain, got {described:?}"
        );
    }
}
