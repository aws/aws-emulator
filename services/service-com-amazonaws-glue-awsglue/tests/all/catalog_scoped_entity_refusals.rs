// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the step every Data Catalog operation that addresses an entity
//! INSIDE a catalog takes first: resolving and judging the `CatalogId`.
//!
//! RULE under test: the catalog a request addresses is resolved and judged BEFORE the
//! database and the table inside it are looked up, so a catalog-scoped fault is reported
//! about the CATALOG and never as a missing database — an id that is not spelled the way a
//! Data Catalog id is earns the operation's `InvalidInputException` stating the id grammar, a
//! well-formed id this account holds no catalog under earns the operation's
//! `EntityNotFoundException` stating the catalog miss, and an id naming another account's
//! Data Catalog earns the authorization refusal naming that catalog's ARN. An operation whose
//! modelled error set cannot carry one of those classes answers the nearest class it models —
//! the catalog miss — and still refuses the request, so nothing is read, written or removed
//! under a catalog id that is not this account's.
//!
//! A second rule, for the reads of a CONNECTION's entities: those are served only for an
//! account-level Data Catalog, so a `CatalogId` naming a catalog held INSIDE one is refused
//! as invalid input naming the catalog that id resolved to.
//!
//! Each suite is a TABLE: the rows differ along the operation addressed and along what the
//! rule generalises over in an id — whether it carries an account prefix, which characters
//! its path carries, how many path segments it has, whose account it names, and whether the
//! catalog exists.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages;
use smithy_server_runtime::MultiServiceRouter;

use crate::connection_entity_listing::given_connection;
use crate::partitions::seed_table;
use crate::wire::{call, emulator, error_code, error_message, ACCOUNT_ID, REGION};

/// The database every row addresses, created on the emulator so that a refusal below is
/// about the CATALOG and not about a database that happens to be absent.
const DATABASE: &str = "catalog_scope_db";

/// The table in it, partitioned by one key, so every partition-addressed operation has a
/// table to name.
const TABLE: &str = "catalog_scope_tbl";

/// The partition key of that table, and the column the statistics rows address.
const KEY: &str = "day";

/// One partition value, the one the partition-addressed rows send.
const VALUE: &str = "2026-01-01";

/// An account number that is not the one this emulator serves, so an id carrying it
/// addresses another account's Data Catalog.
const OTHER_ACCOUNT: &str = "999999999999";

/// `body` with every member of `extra` written onto it.
fn with(mut body: Value, extra: Value) -> Value {
    if let (Some(target), Some(source)) = (body.as_object_mut(), extra.as_object()) {
        for (member, value) in source {
            target.insert(member.clone(), value.clone());
        }
    }
    body
}

/// The member one operation carries its catalog id under: the Data Catalog operations spell
/// it `CatalogId`, while the column-statistics TASK operations spell it `CatalogID`
/// (`smithy_query(query="operation", operation="GetColumnStatisticsTaskSettings")`), so a row
/// addressing one of those has to name the member that operation declares.
fn catalog_member(operation: &str) -> &'static str {
    match operation {
        "GetColumnStatisticsTaskSettings"
        | "DeleteColumnStatisticsTaskSettings"
        | "StopColumnStatisticsTaskRun" => "CatalogID",
        _ => "CatalogId",
    }
}

/// A request for `operation` that addresses the staged table in the catalog `catalog_id`
/// names, carrying every member that operation requires.
///
/// Source for each member list: `smithy_query(query="operation", operation="<Operation>")` on
/// this crate's model.
fn request_for(operation: &str, catalog_id: &str) -> Value {
    let mut base = json!({
        "DatabaseName": DATABASE,
        "TableName": TABLE,
    });
    base[catalog_member(operation)] = json!(catalog_id);
    let values = json!([VALUE]);
    let partition_input = json!({ "Values": values });
    match operation {
        "BatchDeletePartition" => with(
            base,
            json!({ "PartitionsToDelete": [{ "Values": values }] }),
        ),
        "BatchCreatePartition" => with(base, json!({ "PartitionInputList": [partition_input] })),
        "BatchUpdatePartition" => with(
            base,
            json!({
                "Entries": [{
                    "PartitionValueList": values,
                    "PartitionInput": partition_input,
                }],
            }),
        ),
        "BatchGetPartition" => with(base, json!({ "PartitionsToGet": [{ "Values": values }] })),
        "CreatePartition" => with(base, json!({ "PartitionInput": partition_input })),
        "UpdatePartition" => with(
            base,
            json!({
                "PartitionValueList": values,
                "PartitionInput": partition_input,
            }),
        ),
        "DeletePartition" | "GetPartition" => with(base, json!({ "PartitionValues": values })),
        "GetPartitions" | "GetPartitionIndexes" | "GetColumnStatisticsTaskSettings"
        | "DeleteColumnStatisticsTaskSettings" | "StopColumnStatisticsTaskRun" => base,
        "CreatePartitionIndex" => with(
            base,
            json!({ "PartitionIndex": { "Keys": [KEY], "IndexName": "by-day" } }),
        ),
        "DeletePartitionIndex" => with(base, json!({ "IndexName": "by-day" })),
        "GetColumnStatisticsForTable" => with(base, json!({ "ColumnNames": [KEY] })),
        "DeleteColumnStatisticsForTable" => with(base, json!({ "ColumnName": KEY })),
        "UpdateColumnStatisticsForTable" => with(
            base,
            json!({
                "ColumnStatisticsList": [{
                    "ColumnName": KEY,
                    "ColumnType": "string",
                    "AnalyzedTime": 1_672_000_000.0,
                    "StatisticsData": {
                        "Type": "STRING",
                        "StringColumnStatisticsData": {
                            "MaximumLength": 10,
                            "AverageLength": 10.0,
                            "NumberOfNulls": 0,
                            "NumberOfDistinctValues": 1,
                        },
                    },
                }],
            }),
        ),
        other => panic!("no request is maintained for {other}"),
    }
}

/// Every operation that addresses an entity inside the catalog its `CatalogId` names and can
/// report BOTH the grammar verdict and the catalog miss.
const CATALOG_SCOPED_OPERATIONS: &[&str] = &[
    "BatchDeletePartition",
    "BatchCreatePartition",
    "BatchUpdatePartition",
    "BatchGetPartition",
    "CreatePartition",
    "UpdatePartition",
    "DeletePartition",
    "GetPartition",
    "GetPartitions",
    "CreatePartitionIndex",
    "DeletePartitionIndex",
    "GetPartitionIndexes",
    "GetColumnStatisticsForTable",
    "UpdateColumnStatisticsForTable",
    "DeleteColumnStatisticsForTable",
    "GetColumnStatisticsTaskSettings",
    "DeleteColumnStatisticsTaskSettings",
];

/// Those of them whose modelled error set carries `AccessDeniedException`, and so can state
/// the authorization refusal a catalog of another account earns
/// (`smithy_query(query="operation", operation="<Operation>")`, plus the
/// `AccessDeniedException` each handler widens in).
const OPERATIONS_REPORTING_AUTHORIZATION: &[&str] = &[
    "BatchDeletePartition",
    "BatchCreatePartition",
    "BatchUpdatePartition",
    "BatchGetPartition",
    "CreatePartition",
    "UpdatePartition",
    "DeletePartition",
    "GetPartition",
    "GetPartitions",
];

/// Those whose modelled error set carries NO `AccessDeniedException`, and so cannot state that
/// refusal (`smithy_query(query="operation", operation="<Operation>")`).
const OPERATIONS_WITHOUT_AUTHORIZATION: &[&str] = &[
    "CreatePartitionIndex",
    "DeletePartitionIndex",
    "GetPartitionIndexes",
    "GetColumnStatisticsForTable",
    "UpdateColumnStatisticsForTable",
    "DeleteColumnStatisticsForTable",
    "GetColumnStatisticsTaskSettings",
    "DeleteColumnStatisticsTaskSettings",
    "StopColumnStatisticsTaskRun",
];

/// Stage the database and table every row addresses.
async fn given_table(router: &MultiServiceRouter) {
    seed_table(router, DATABASE, TABLE, &[KEY]).await;
}

// ---------------------------------------------------------------------------
// An id that is no Data Catalog id at all
// ---------------------------------------------------------------------------

/// A `CatalogId` that is not spelled the way an id selecting a Data Catalog is addresses no
/// catalog any account could hold, so every operation that resolves one refuses it as invalid
/// input stating the id grammar — never as the database the request also named.
///
/// The rows differ along HOW the spelling fails: a prefix that is no number, upper case in the
/// path (with and without an account prefix), a character no id is written with, an empty path
/// after the separator, and a whole catalog ARN.
#[tokio::test]
async fn an_id_that_is_no_data_catalog_id_is_refused_as_invalid_input() {
    let router = emulator();
    given_table(&router).await;

    for (case, catalog_id) in [
        (
            "a prefix that is no number",
            "account:analytics".to_string(),
        ),
        (
            "a path carrying upper case",
            format!("{ACCOUNT_ID}:Analytics"),
        ),
        ("a bare path carrying upper case", "Analytics".to_string()),
        (
            "a path carrying a character no id is written with",
            format!("{ACCOUNT_ID}:analytics!"),
        ),
        (
            "an empty path after the separator",
            format!("{ACCOUNT_ID}:"),
        ),
        (
            "a whole catalog ARN",
            format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:catalog"),
        ),
    ] {
        for operation in CATALOG_SCOPED_OPERATIONS {
            let (status, body) = call(&router, operation, &request_for(operation, &catalog_id)).await;
            assert_eq!(
                status, 400,
                "case {case} / {operation}: expected 400 for {catalog_id:?}, got {status} with \
                 {body}"
            );
            assert!(
                error_code(&body).ends_with("InvalidInputException"),
                "case {case} / {operation}: expected InvalidInputException for {catalog_id:?}, \
                 got {}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                messages::CATALOG_ID_INVALID,
                "case {case} / {operation}: expected the catalog-id grammar refusal, got {:?}",
                error_message(&body)
            );
            assert!(
                !error_message(&body).contains(DATABASE),
                "case {case} / {operation}: a catalog-scoped refusal must not name the \
                 database, got {:?}",
                error_message(&body)
            );
        }
    }
}

// ---------------------------------------------------------------------------
// A well-formed id naming no catalog
// ---------------------------------------------------------------------------

/// A WELL-FORMED `CatalogId` this account holds no catalog under names nothing, so the same
/// operations answer the catalog's own miss — the database they also named is never the
/// subject, because the catalog it would live in does not exist.
///
/// The rows differ along the number of path segments, the characters the path carries and
/// whether the account prefix is there at all: an id carrying none is the path of a catalog in
/// the Data Catalog of the account the request is served for, which is the catalog a request
/// naming no id resolves to.
#[tokio::test]
async fn a_well_formed_id_naming_no_catalog_is_the_catalog_miss() {
    let router = emulator();
    given_table(&router).await;

    for (case, catalog_id) in [
        ("one segment", format!("{ACCOUNT_ID}:never-created")),
        (
            "a nested path, as the Data Catalog publishes one",
            format!("{ACCOUNT_ID}:s3tablescatalog/analytics"),
        ),
        (
            "the nesting separator after the account",
            format!("{ACCOUNT_ID}/never-created"),
        ),
        (
            "a path of underscores and digits",
            format!("{ACCOUNT_ID}:catalog_2026"),
        ),
        ("a bare path, carrying no account prefix", "analytics".to_string()),
        (
            "a bare nested path",
            "s3tablescatalog/analytics".to_string(),
        ),
    ] {
        for operation in CATALOG_SCOPED_OPERATIONS {
            let (status, body) = call(&router, operation, &request_for(operation, &catalog_id)).await;
            assert_eq!(
                status, 400,
                "case {case} / {operation}: expected 400 for {catalog_id:?}, got {status} with \
                 {body}"
            );
            assert!(
                error_code(&body).ends_with("EntityNotFoundException"),
                "case {case} / {operation}: expected EntityNotFoundException for \
                 {catalog_id:?}, got {}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                messages::CATALOG_NOT_FOUND,
                "case {case} / {operation}: expected the catalog miss, got {:?}",
                error_message(&body)
            );
            assert!(
                !error_message(&body).contains(DATABASE),
                "case {case} / {operation}: a catalog-scoped refusal must not name the \
                 database, got {:?}",
                error_message(&body)
            );
        }
    }
}

// ---------------------------------------------------------------------------
// An id of another account
// ---------------------------------------------------------------------------

/// A `CatalogId` naming ANOTHER account's Data Catalog is refused as unauthorized by every
/// one of these operations whose modelled error set can state it: such a catalog is reachable
/// on the real service only through its own resource policy, and the refusal names the IAM
/// action and that catalog's ARN.
#[tokio::test]
async fn an_id_of_another_account_is_the_authorization_refusal() {
    let router = emulator();
    given_table(&router).await;

    for operation in OPERATIONS_REPORTING_AUTHORIZATION {
        let (status, body) = call(&router, operation, &request_for(operation, OTHER_ACCOUNT)).await;
        assert_eq!(
            status, 400,
            "case {operation}: expected 400 for another account's catalog, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).ends_with("AccessDeniedException"),
            "case {operation}: expected AccessDeniedException, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::not_authorized_on_catalog(
                operation,
                &format!("arn:aws:glue:{REGION}:{OTHER_ACCOUNT}:catalog")
            ),
            "case {operation}: expected the authorization refusal naming the catalog, got {:?}",
            error_message(&body)
        );
    }
}

/// An operation whose modelled error set carries no `AccessDeniedException` cannot state that
/// refusal either, so a `CatalogId` of ANOTHER account earns the catalog's own miss — and
/// nothing of this account's catalog is read, written or removed under that id: the records the
/// same request names here are still served afterwards.
#[tokio::test]
async fn an_id_of_another_account_is_the_catalog_miss_where_authorization_is_unmodelled() {
    let router = emulator();
    given_table(&router).await;
    // Stage what the mutating rows below would remove if the foreign id reached the store: the
    // column statistics of the staged table.
    let (status, body) = call(
        &router,
        "UpdateColumnStatisticsForTable",
        &request_for("UpdateColumnStatisticsForTable", ACCOUNT_ID),
    )
    .await;
    assert_eq!(status, 200, "the staged statistics must be written, got {body}");

    for operation in OPERATIONS_WITHOUT_AUTHORIZATION {
        let (status, body) = call(&router, operation, &request_for(operation, OTHER_ACCOUNT)).await;
        assert_eq!(
            status, 400,
            "case {operation}: expected 400 for another account's catalog, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {operation}: expected EntityNotFoundException, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::CATALOG_NOT_FOUND,
            "case {operation}: expected the catalog miss, got {:?}",
            error_message(&body)
        );
    }

    // Nothing of this account's catalog was touched by any of those requests.
    let read = call(
        &router,
        "GetColumnStatisticsForTable",
        &request_for("GetColumnStatisticsForTable", ACCOUNT_ID),
    )
    .await;
    assert_eq!(
        read.0, 200,
        "the staged statistics must still be served, got {:?}",
        read.1
    );
    assert_eq!(
        read.1["ColumnStatisticsList"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        1,
        "a refused cross-account request must leave this account's statistics alone, got {:?}",
        read.1
    );
}

// ---------------------------------------------------------------------------
// The operation that models no invalid-input error
// ---------------------------------------------------------------------------

/// An operation whose modelled error set carries no `InvalidInputException` cannot state the
/// grammar verdict — an error code outside an operation's modelled set is one no strongly
/// typed client can map — so it answers the catalog's own miss for an id that is no catalog id
/// as well as for a well-formed id naming none. Either way the subject is the CATALOG and not
/// the database the request named.
#[tokio::test]
async fn an_operation_modelling_no_invalid_input_answers_the_catalog_miss() {
    let router = emulator();
    given_table(&router).await;

    for (case, catalog_id) in [
        ("an id that is no catalog id", "Analytics".to_string()),
        (
            "a well-formed id naming none",
            format!("{ACCOUNT_ID}:absent"),
        ),
    ] {
        let (status, body) = call(
            &router,
            "StopColumnStatisticsTaskRun",
            &request_for("StopColumnStatisticsTaskRun", &catalog_id),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400 for {catalog_id:?}, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::CATALOG_NOT_FOUND,
            "case {case}: expected the catalog miss, got {:?}",
            error_message(&body)
        );
    }
}

// ---------------------------------------------------------------------------
// The catalog every one of them is served for
// ---------------------------------------------------------------------------

/// The guard refuses IDS, not requests: addressed to the account's own Data Catalog — named
/// explicitly or left to default to it — none of these operations answers a catalog-scoped
/// refusal, so a refusal above is about the id the request carried.
///
/// What each of them answers for the staged table is its own business (a partition miss
/// reported per item, settings nothing configured), and is pinned by that operation's own
/// suite; what is asserted here is that no answer is the catalog grammar refusal, the catalog
/// miss or the catalog authorization refusal.
#[tokio::test]
async fn the_accounts_own_catalog_earns_no_catalog_scoped_refusal() {
    let router = emulator();
    given_table(&router).await;

    for operation in CATALOG_SCOPED_OPERATIONS {
        for (case, request) in [
            ("named", request_for(operation, ACCOUNT_ID)),
            ("defaulted", {
                let mut request = request_for(operation, ACCOUNT_ID);
                request
                    .as_object_mut()
                    .expect("the request is a structure")
                    .remove(catalog_member(operation));
                request
            }),
        ] {
            let (status, body) = call(&router, operation, &request).await;
            if status == 200 {
                continue;
            }
            assert_ne!(
                error_message(&body),
                messages::CATALOG_ID_INVALID,
                "case {case} / {operation}: the account's own catalog must not earn the \
                 catalog-id grammar refusal, got {body}"
            );
            assert_ne!(
                error_message(&body),
                messages::CATALOG_NOT_FOUND,
                "case {case} / {operation}: the account's own catalog must not miss, got {body}"
            );
            assert!(
                !error_code(&body).ends_with("AccessDeniedException"),
                "case {case} / {operation}: the account's own catalog must not be refused as \
                 unauthorized, got {body}"
            );
        }
    }
}

/// And the served catalog is reached through the guard: a partition written through one of
/// these operations with the account's own id named explicitly is read back through another
/// that lets the id default, so the two address ONE catalog.
#[tokio::test]
async fn a_partition_written_in_the_served_catalog_is_read_back_through_it() {
    let router = emulator();
    given_table(&router).await;

    for (case, catalog_id) in [("named", Some(ACCOUNT_ID)), ("defaulted", None)] {
        let value = format!("2026-02-0{}", case.len() % 9);
        let mut write = json!({
            "DatabaseName": DATABASE,
            "TableName": TABLE,
            "PartitionInput": { "Values": [&value] },
        });
        let mut read = json!({
            "DatabaseName": DATABASE,
            "TableName": TABLE,
            "PartitionValues": [&value],
        });
        if let Some(catalog_id) = catalog_id {
            write["CatalogId"] = json!(catalog_id);
        } else {
            read["CatalogId"] = json!(ACCOUNT_ID);
        }

        let (status, body) = call(&router, "CreatePartition", &write).await;
        assert_eq!(
            status, 200,
            "case {case}: the write must be served, got {status} with {body}"
        );
        let (status, body) = call(&router, "GetPartition", &read).await;
        assert_eq!(
            status, 200,
            "case {case}: the read must be served, got {status} with {body}"
        );
        assert_eq!(
            body["Partition"]["Values"],
            json!([value]),
            "case {case}: expected the written partition back, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// The reads of a connection's entities
// ---------------------------------------------------------------------------

/// A connection lives in an account's own Data Catalog, so the reads of a connection's
/// entities are served only for such a catalog: a `CatalogId` naming a catalog held INSIDE one
/// is refused as invalid input, and the refusal names the id the request submitted — whether
/// or not that id satisfies the Data Catalog id grammar, and whether or not a catalog of that
/// name exists.
///
/// The rows differ along the form of the custom id (a bare catalog name, an account-qualified
/// one, a nested path, a name carrying upper case) and along whether the catalog was created.
#[tokio::test]
async fn a_custom_catalog_is_not_supported_by_the_entity_reads() {
    let router = emulator();
    // One of the custom catalogs below EXISTS, so the refusal turns on the id addressing a
    // custom catalog and not on the catalog being absent; the connection the reads name
    // exists too, so the refusal is not the connection's own miss.
    let created = format!("{ACCOUNT_ID}:entity-catalog");
    let (status, body) = call(
        &router,
        "CreateCatalog",
        &json!({
            "Name": "entity-catalog",
            "CatalogInput": { "FederatedCatalog": { "ConnectionName": "aws:s3tables" } },
        }),
    )
    .await;
    assert_eq!(status, 200, "the staged catalog must be created, got {body}");
    given_connection(&router, "store", "DYNAMODB").await;

    for (case, catalog_id, qualified) in [
        (
            "a catalog that exists inside the account",
            created.clone(),
            created,
        ),
        (
            "a catalog nothing created",
            format!("{ACCOUNT_ID}:never-created"),
            format!("{ACCOUNT_ID}:never-created"),
        ),
        (
            // A request may address a catalog of the account it is served for by path alone,
            // and the refusal names the id that path RESOLVED to.
            "a bare catalog name",
            "analytics".to_string(),
            format!("{ACCOUNT_ID}:analytics"),
        ),
        (
            "a nested path",
            format!("{ACCOUNT_ID}:s3tablescatalog/analytics"),
            format!("{ACCOUNT_ID}:s3tablescatalog/analytics"),
        ),
        (
            "a name carrying upper case, which no catalog id grammar admits",
            format!("{ACCOUNT_ID}:Analytics"),
            format!("{ACCOUNT_ID}:Analytics"),
        ),
    ] {
        for (operation, request) in [
            (
                "DescribeEntity",
                json!({
                    "ConnectionName": "store",
                    "EntityName": "orders",
                    "CatalogId": &catalog_id,
                }),
            ),
            (
                "ListEntities",
                json!({ "ConnectionName": "store", "CatalogId": &catalog_id }),
            ),
        ] {
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case} / {operation}: expected 400 for {catalog_id:?}, got {status} with \
                 {body}"
            );
            assert!(
                error_code(&body).ends_with("InvalidInputException"),
                "case {case} / {operation}: expected InvalidInputException for {catalog_id:?}, \
                 got {}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                messages::custom_catalog_not_supported(&qualified),
                "case {case} / {operation}: the refusal must name the catalog the id resolved \
                 to, got {:?}",
                error_message(&body)
            );
        }
    }
}
