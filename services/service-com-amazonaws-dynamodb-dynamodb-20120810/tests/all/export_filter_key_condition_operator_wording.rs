// SPDX-License-Identifier: CC0-1.0

//! How a FILTERED export refuses a `KeyConditionExpression` written with an operator the
//! member's grammar does not take.
//!
//! RULE: a filtered export's key condition "uses the same syntax as `KeyConditionExpression`
//! in `Query`" (`FilterSpecification$KeyConditionExpression`), whose whole vocabulary is
//! `AND`, the comparisons `= < <= > >=`, `BETWEEN` and `begins_with`
//! (`Query$KeyConditionExpression` spells exactly those forms) — so criteria written with any
//! other operator state a comparison the member has no form for and are refused with a 400
//! `ValidationException`. The SENTENCE follows the surface that states it: a filtered export
//! answers with the export surface's own request-refusal opening, the clause naming the
//! member and the rule, and the OPERATOR the expression wrote, taken from the request; a READ
//! of the same table keeps the fixed sentence the reads state for the same rule, which names
//! no operator.
//!
//! The rows differ along what the rule generalises over: which operator the criteria wrote
//! (a disjunction, a negation, a membership test, each condition function of the filter
//! language, the inequality `<>`), how it was spelled (upper case, lower case, mixed case),
//! where in the expression it sits (joining two clauses, opening the expression, applied to
//! the key), and how the key attribute is named (a literal name, a substitution token). The
//! served side of the same rule is a key condition written only in the forms the member
//! states, which takes an export that completes.
//!
//! A refused request records NOTHING: the criteria are read before any export is entered in
//! the catalogue, so the catalogue is still empty after every refusal above.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_dynamodb_dynamodb_20120810::state;

use crate::emulator::{
    call, create_bucket, describe_when_active, emulator, emulator_with_s3, error_code, export_arn,
    message, ok_case, POLL_INTERVAL, REGION,
};

/// The destination bucket every export of this suite names.
const BUCKET: &str = "export-filter-key-condition-operator";

/// The table every row reads: a composite key schema whose sort key is a string, so a key
/// condition can state every form the member takes over it.
const TABLE: &str = "ExportFilterKeyConditionOperator";

/// The items the table holds, as `(tenant, record)`: two partitions, so a request that tries
/// to select both of them with a disjunction has data on either side of it, and two sort
/// positions sharing a prefix in the first.
const ITEMS: [(&str, &str); 4] = [
    ("acme", "order#1"),
    ("acme", "order#2"),
    ("acme", "invoice#1"),
    ("globex", "order#1"),
];

/// How long a poll for the transition the clock owes a started export may take before this
/// suite calls it a hang — generous slack over the emulator's own span
/// ([`state::STATUS_TRANSITION`]), since a loaded machine is not a defect.
const SETTLED_DEADLINE: Duration = Duration::from_secs(30);

/// AWS's sentence for a filtered export whose `KeyConditionExpression` names an operator the
/// member does not take — the EXPORT surface's own wording, ending in the operator the
/// expression wrote. Spelled out here rather than called, so a change to that wording fails
/// this suite instead of passing with it.
fn export_refusal(operator: &str) -> String {
    format!(
        "Invalid Request: Invalid KeyConditionExpression: Invalid comparison operator for a \
         key condition: {operator}"
    )
}

/// The sentence a READ of the same table states for the same rule: fixed text that names the
/// member and the rule and nothing of the operator, which is the reads' own and not the
/// export's.
const READ_REFUSAL: &str =
    "Invalid KeyConditionExpression: Invalid operator used in KeyConditionExpression";

/// One row of criteria no export can be taken with: the `FilterSpecification` the request
/// states and the operator the refusal must end in.
struct Refused {
    case: &'static str,
    filter: Value,
    /// The operator token the expression wrote, which the sentence ends in — as the
    /// expression spelled it, not as this service spells the word.
    operator: &'static str,
}

/// The operators a key condition has no form for, one row each.
///
/// The catalogue is the complement of the member's own vocabulary: the comparisons
/// `Query$KeyConditionExpression` states (`= < <= > >=`, `BETWEEN`, `begins_with`, joined by
/// `AND`) against the operator words the `ConditionExpression` language adds to them — the
/// logical `OR` and `NOT`, the `IN` membership test, the condition functions `contains`,
/// `attribute_exists`, `attribute_not_exists` and `attribute_type`, and the inequality `<>`.
fn refused() -> Vec<Refused> {
    vec![
        Refused {
            // The recorded case: a disjunction asking for two partitions at once.
            case: "a disjunction between two partition-key equalities",
            filter: json!({
                "KeyConditionExpression": "#t = :a OR #t = :g",
                "ExpressionAttributeNames": {"#t": "tenant"},
                "ExpressionAttributeValues": {":a": {"S": "acme"}, ":g": {"S": "globex"}},
            }),
            operator: "OR",
        },
        Refused {
            // The sentence ends in the token as WRITTEN: the grammar reads the word
            // whatever its casing, and the refusal quotes what the request sent.
            case: "the same disjunction in lower case",
            filter: json!({
                "KeyConditionExpression": "#t = :a or #t = :g",
                "ExpressionAttributeNames": {"#t": "tenant"},
                "ExpressionAttributeValues": {":a": {"S": "acme"}, ":g": {"S": "globex"}},
            }),
            operator: "or",
        },
        Refused {
            case: "the same disjunction in mixed case",
            filter: json!({
                "KeyConditionExpression": "#t = :a Or #t = :g",
                "ExpressionAttributeNames": {"#t": "tenant"},
                "ExpressionAttributeValues": {":a": {"S": "acme"}, ":g": {"S": "globex"}},
            }),
            operator: "Or",
        },
        Refused {
            // The operator OPENS the expression here rather than joining two clauses.
            case: "a negation of a partition-key equality",
            filter: json!({
                "KeyConditionExpression": "NOT tenant = :a",
                "ExpressionAttributeValues": {":a": {"S": "acme"}},
            }),
            operator: "NOT",
        },
        Refused {
            case: "a membership test over the partition key",
            filter: json!({
                "KeyConditionExpression": "tenant IN (:a, :g)",
                "ExpressionAttributeValues": {":a": {"S": "acme"}, ":g": {"S": "globex"}},
            }),
            operator: "IN",
        },
        Refused {
            case: "the inequality the condition language writes",
            filter: json!({
                "KeyConditionExpression": "tenant <> :a",
                "ExpressionAttributeValues": {":a": {"S": "acme"}},
            }),
            operator: "<>",
        },
        Refused {
            case: "a containment test on the sort key beside an accepted equality",
            filter: json!({
                "KeyConditionExpression": "tenant = :a AND contains(record, :p)",
                "ExpressionAttributeValues": {":a": {"S": "acme"}, ":p": {"S": "order"}},
            }),
            operator: "contains",
        },
        Refused {
            case: "a presence test on the partition key",
            filter: json!({
                "KeyConditionExpression": "attribute_exists(tenant)",
            }),
            operator: "attribute_exists",
        },
        Refused {
            case: "an absence test reached through a substitution token",
            filter: json!({
                "KeyConditionExpression": "attribute_not_exists(#t)",
                "ExpressionAttributeNames": {"#t": "tenant"},
            }),
            operator: "attribute_not_exists",
        },
        Refused {
            case: "a datatype test on the partition key",
            filter: json!({
                "KeyConditionExpression": "attribute_type(tenant, :type)",
                "ExpressionAttributeValues": {":type": {"S": "S"}},
            }),
            operator: "attribute_type",
        },
    ]
}

/// One row of criteria the same rule ADMITS: a key condition written only in the forms the
/// member states, and how many of [`ITEMS`] it selects.
struct Served {
    case: &'static str,
    filter: Value,
    selects: i64,
}

fn served() -> Vec<Served> {
    vec![
        Served {
            // The positive control: one partition, narrowed by a prefix on the sort key.
            case: "an equality on the partition key and a prefix on the sort key",
            filter: json!({
                "KeyConditionExpression": "#t = :a AND begins_with(#r, :p)",
                "ExpressionAttributeNames": {"#t": "tenant", "#r": "record"},
                "ExpressionAttributeValues": {":a": {"S": "acme"}, ":p": {"S": "order"}},
            }),
            selects: 2,
        },
        Served {
            case: "an equality on the partition key alone",
            filter: json!({
                "KeyConditionExpression": "tenant = :g",
                "ExpressionAttributeValues": {":g": {"S": "globex"}},
            }),
            selects: 1,
        },
        Served {
            // The sort key is a DynamoDB reserved word, so an expression reaches it through
            // a substitution token.
            case: "an equality on the partition key and a range over the sort key",
            filter: json!({
                "KeyConditionExpression": "tenant = :a AND #r BETWEEN :low AND :high",
                "ExpressionAttributeNames": {"#r": "record"},
                "ExpressionAttributeValues": {
                    ":a": {"S": "acme"},
                    ":low": {"S": "order#1"},
                    ":high": {"S": "order#9"},
                },
            }),
            selects: 2,
        },
    ]
}

/// Create the table, turn continuous backups on — "the table must have point in time recovery
/// enabled" (the operation's doc) — and write [`ITEMS`].
async fn seeded(router: &MultiServiceRouter) {
    ok_case(
        router,
        "seed the exported table",
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [
                {"AttributeName": "tenant", "KeyType": "HASH"},
                {"AttributeName": "record", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "tenant", "AttributeType": "S"},
                {"AttributeName": "record", "AttributeType": "S"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, "seed the exported table", TABLE).await;
    ok_case(
        router,
        "seed the exported table",
        "UpdateContinuousBackups",
        json!({
            "TableName": TABLE,
            "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true},
        }),
    )
    .await;
    for (tenant, record) in ITEMS {
        ok_case(
            router,
            "seed the exported table",
            "PutItem",
            json!({
                "TableName": TABLE,
                "Item": {"tenant": {"S": tenant}, "record": {"S": record}},
            }),
        )
        .await;
    }
}

/// Poll `DescribeExport` until the export reports a status that is not `IN_PROGRESS`,
/// answering the description it reported then: the transition is one the CLOCK owes, so the
/// suite waits for the condition rather than for a span.
async fn export_when_settled(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let deadline = Instant::now() + SETTLED_DEADLINE;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        let described = ok_case(router, case, "DescribeExport", json!({"ExportArn": arn})).await;
        last = described["ExportDescription"].clone();
        if last["ExportStatus"] != json!("IN_PROGRESS") {
            return last;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the export never left IN_PROGRESS, last description {last}");
}

#[tokio::test]
async fn a_filtered_export_names_the_key_condition_operator_it_refuses() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    seeded(&router).await;

    for (at, row) in refused().into_iter().enumerate() {
        let case = row.case;
        let (status, body) = call(
            &router,
            "ExportTableToPointInTime",
            json!({
                "TableArn": state::table_arn(REGION, TABLE),
                "S3Bucket": BUCKET,
                "S3Prefix": format!("refused-{at}"),
                "ExportFormat": "DYNAMODB_JSON",
                "FilterSpecification": row.filter,
                "ClientToken": format!("export-filter-operator-refused-{at}"),
            }),
        )
        .await;
        let stated = export_refusal(row.operator);
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", stated.as_str()),
            "case {case:?}: expected the refusal {stated:?}, got {status} with {body}"
        );
    }

    // A refused request takes no export: the criteria are read before anything is recorded,
    // so the catalogue holds nothing after every refusal above.
    let listed = ok_case(
        &router,
        "the refusals recorded nothing",
        "ListExports",
        json!({"TableArn": state::table_arn(REGION, TABLE)}),
    )
    .await;
    assert_eq!(
        listed["ExportSummaries"],
        json!([]),
        "case \"the refusals recorded nothing\": expected an empty catalogue, got {listed}"
    );
}

#[tokio::test]
async fn criteria_written_in_the_members_own_forms_take_an_export_that_completes() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    seeded(&router).await;

    for (at, row) in served().into_iter().enumerate() {
        let case = row.case;
        let begun = ok_case(
            &router,
            case,
            "ExportTableToPointInTime",
            json!({
                "TableArn": state::table_arn(REGION, TABLE),
                "S3Bucket": BUCKET,
                "S3Prefix": format!("served-{at}"),
                "ExportFormat": "DYNAMODB_JSON",
                "FilterSpecification": row.filter.clone(),
                "ClientToken": format!("export-filter-operator-served-{at}"),
            }),
        )
        .await;
        let arn = export_arn(&begun);
        let settled = export_when_settled(&router, case, &arn).await;
        assert_eq!(
            (
                settled["ExportStatus"].clone(),
                settled["FailureCode"].clone(),
                settled["ItemCount"].clone(),
                settled["FilterSpecification"].clone(),
            ),
            (
                json!("COMPLETED"),
                Value::Null,
                json!(row.selects),
                row.filter.clone(),
            ),
            "case {case:?}: expected a COMPLETED export of {} items with no FailureCode, got \
             {settled}",
            row.selects
        );
    }
}

#[tokio::test]
async fn a_read_of_the_same_table_keeps_the_sentence_the_reads_state() {
    // No destination bucket: these rows are about a READ of the table, which writes nowhere.
    let router = emulator();
    seeded(&router).await;

    // The same rule over the same member, stated by a READ: fixed text that names no
    // operator, so the export's wording did not reach the reads.
    let conditions = [
        ("a query joining two partitions with a disjunction", "tenant = :a OR tenant = :g"),
        ("a query negating a partition-key equality", "NOT tenant = :a"),
        ("a query writing the condition language's inequality", "tenant <> :a"),
    ];
    for (case, condition) in conditions {
        let (status, body) = call(
            &router,
            "Query",
            json!({
                "TableName": TABLE,
                "KeyConditionExpression": condition,
                "ExpressionAttributeValues": {":a": {"S": "acme"}, ":g": {"S": "globex"}},
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", READ_REFUSAL),
            "case {case:?}: expected the read sentence {READ_REFUSAL:?}, got {status} with \
             {body}"
        );
    }
}
