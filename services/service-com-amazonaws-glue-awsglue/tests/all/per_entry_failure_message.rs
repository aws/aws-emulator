// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a PER-ENTRY failure message states, against what the same refusal
//! states when the call is answered with an exception document instead.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour over state the service really holds.
//!
//! The rule under test: a failure reported per entry inside a 2xx answer carries the refusal as
//! the component that RAISED it worded one — the diagnostic clause this service appends when it
//! renders a refusal as a top-level exception document (the status and the code it raised the
//! refusal with, and that document's request id) belongs to the document and not to an entry. A
//! refusal this service RELAYS for another component keeps that component's own clause, which
//! the component worded into the message it handed over. The wording itself is shared: the
//! single-call surface states the same refusal, with this service's clause around it.
//!
//! The rows differ along what the rule generalises over: which batch operation reports the
//! entry and under which member, which refusal the entry earns (a table whose type carries no
//! optimizer, an optimizer the table holds none of, a table and a database that resolve to
//! nothing, another account's catalog, an address member the entry left out), which optimizer
//! type it names, and whether the refusal this service surfaces is its own or one it relays.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages::{
    CATALOG_NOT_FOUND, PARTITION_NOT_FOUND_ON_DELETE, TABLE_ENTITY_NOT_FOUND,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::partitions::seed_table;
use crate::wire::{
    call, emulator, error_message, ok, ACCOUNT_ID, CALLER_PRINCIPAL, ERROR_DETAIL_TAG, REGION,
};

/// The database the tables of this suite live in.
const DATABASE: &str = "per_entry_message_db";

/// The open-table-format table an optimizer can be registered on: only such a table can carry
/// one, because an optimizer works on the data files of one.
const ICEBERG_TABLE: &str = "events";

/// A table of the SAME database whose type cannot be optimized, so no optimizer of any type
/// could belong to it.
const HIVE_TABLE: &str = "hive_events";

/// An account other than the one this emulator serves, whose Data Catalog is reachable only
/// through that catalog's own resource-based policy.
const OTHER_ACCOUNT_ID: &str = "999999999999";

/// The text a diagnostic clause opens with, and the text it closes with — written out here so
/// this suite pins the clause rather than restating the service's own constants.
const CLAUSE_OPENING: &str = " (Service: ";

/// See [`CLAUSE_OPENING`].
const CLAUSE_CLOSING: &str = "; Proxy: null)";

/// The per-entry message of an entry whose table or database resolves to nothing: the Data
/// Catalog raised that miss, so what the entry carries is the catalog's own refusal, clause
/// included. The status and the code are the ones the CATALOG raised it with, which are not
/// the ones this service answers the call with.
const RELAYED_TABLE_MISS: Expected = Expected::Relayed {
    sentence: TABLE_ENTITY_NOT_FOUND,
    component: "AmazonDataCatalog",
    status: 400,
    code: "EntityNotFoundException",
};

/// Create the database and the two tables every row reads through.
async fn seed(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": ICEBERG_TABLE,
                "StorageDescriptor": { "Location": "s3://lake/events/" }
            },
            "OpenTableFormatInput": { "IcebergInput": { "MetadataOperation": "CREATE" } }
        }),
    )
    .await;
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": HIVE_TABLE,
                "StorageDescriptor": { "Location": "s3://lake/hive_events/" }
            }
        }),
    )
    .await;
}

/// One address a `BatchGetTableOptimizer` entry is sent with, and what that entry must answer.
struct Row {
    /// What this row is about, named in every assertion it makes.
    case: &'static str,
    /// The catalog the entry names, or `None` for an entry that names none.
    catalog_id: Option<&'static str>,
    /// The database the entry names.
    database: &'static str,
    /// The table the entry names, or `None` for an entry that names none.
    table: Option<&'static str>,
    /// The optimizer type the entry names.
    optimizer_type: &'static str,
    /// The `ErrorDetail$ErrorCode` the entry is reported under.
    code: &'static str,
    /// The whole `ErrorMessage` the entry must carry.
    message: Expected,
    /// What the SINGLE-optimizer read of this same address answers.
    single_read: SingleRead,
}

/// The whole per-entry `ErrorMessage` a row must carry.
enum Expected {
    /// A refusal this service raised itself: its sentence, and nothing after it.
    Sentence(String),
    /// A refusal this service RELAYS for another component: that component's sentence followed
    /// by the component's own clause — the status and the code IT raised the refusal with, and
    /// a request id of its own answer.
    Relayed {
        sentence: &'static str,
        component: &'static str,
        status: u16,
        code: &'static str,
    },
}

impl Expected {
    /// The sentence the refusal states, whichever form it takes.
    fn sentence(&self) -> &str {
        match self {
            Expected::Sentence(sentence) => sentence,
            Expected::Relayed { sentence, .. } => sentence,
        }
    }
}

/// What the single-optimizer read of a row's address states, beside what the batch entry
/// states — the two renderings of ONE refusal.
enum SingleRead {
    /// The same refusal rendered as a document: the same sentence, and ONE clause more than the
    /// entry carries — this service's own.
    Document,
    /// The same message, clause for clause: not every refusal of this service is rendered with a
    /// clause, so an entry carrying none is not by itself the rule.
    Unchanged,
    /// Nothing comparable: a refusal that names the operation it refused (the IAM action, the
    /// member it required) is worded per operation, so the row states the batch's own wording.
    WordedPerOperation,
}

/// The entry as the batch models one: its members are spelled as `BatchGetTableOptimizerEntry`
/// spells them.
fn entry_of(row: &Row) -> Value {
    let mut entry = json!({ "databaseName": row.database, "type": row.optimizer_type });
    if let Some(catalog_id) = row.catalog_id {
        entry["catalogId"] = json!(catalog_id);
    }
    if let Some(table) = row.table {
        entry["tableName"] = json!(table);
    }
    entry
}

/// The same address as the single-optimizer read models one. That read requires a `CatalogId`
/// of its own, so a row whose ENTRY leaves the catalog to default names the account's own
/// catalog here — the catalog the entry resolved to either way.
fn single_read_of(row: &Row) -> Value {
    let mut request = json!({
        "CatalogId": row.catalog_id.unwrap_or(ACCOUNT_ID),
        "DatabaseName": row.database,
        "Type": row.optimizer_type,
    });
    if let Some(table) = row.table {
        request["TableName"] = json!(table);
    }
    request
}

/// Assert `message` carries no diagnostic clause at all: neither end of one, and none of the
/// fields a clause states.
fn assert_no_clause(case: &str, message: &str) {
    for fragment in [
        CLAUSE_OPENING,
        CLAUSE_CLOSING,
        "Status Code:",
        "Error Code:",
        "Request ID:",
    ] {
        assert!(
            !message.contains(fragment),
            "case {case:?}: this per-entry message states no {fragment:?}, got {message:?}"
        );
    }
}

/// How many diagnostic clauses `message` carries.
fn clauses_in(message: &str) -> usize {
    message.matches(CLAUSE_OPENING).count()
}

/// Assert the per-entry `message` is what `expected` says, and answer how many clauses it
/// carries so the document can be held to one more.
fn assert_per_entry_message(case: &str, message: &str, expected: &Expected) -> usize {
    match expected {
        Expected::Sentence(sentence) => {
            assert_eq!(
                message, sentence,
                "case {case:?}: expected the sentence {sentence:?}, got {message:?}"
            );
            assert_no_clause(case, message);
        }
        Expected::Relayed {
            sentence,
            component,
            status,
            code,
        } => {
            // The relayed clause, up to the request id its own answer was named by: that id is
            // minted per call, so what is asserted is that one is stated and nothing follows it
            // but the clause's end.
            let opening = format!(
                "{CLAUSE_OPENING}{component}; Status Code: {status}; Error Code: {code}; \
                 Request ID: "
            );
            let request_id = message
                .strip_prefix(*sentence)
                .and_then(|rest| rest.strip_prefix(opening.as_str()))
                .and_then(|rest| rest.strip_suffix(CLAUSE_CLOSING))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected {sentence:?} followed by {opening:?}<request \
                         id>{CLAUSE_CLOSING:?}, got {message:?}"
                    )
                });
            assert!(
                !request_id.is_empty() && !request_id.contains(' '),
                "case {case:?}: the relayed clause names one request id, got {request_id:?}"
            );
            assert_eq!(
                clauses_in(message),
                1,
                "case {case:?}: the relayed component's clause is the only one an entry carries, \
                 got {message:?}"
            );
        }
    }
    clauses_in(message)
}

/// The sentence an entry naming another account's Data Catalog is refused with: the calling
/// principal, the IAM action the batch read performs and the ARN of the catalog it addressed.
fn not_authorized_sentence() -> String {
    format!(
        "User: {CALLER_PRINCIPAL} is not authorized to perform: glue:BatchGetTableOptimizer on \
         resource: arn:aws:glue:{REGION}:{OTHER_ACCOUNT_ID}:catalog because no resource-based \
         policy allows the glue:BatchGetTableOptimizer action"
    )
}

/// Every per-entry failure of the batch optimizer read states the refusal as the component that
/// raised it worded one, while the single read of the same address states it with this
/// service's own clause around it — so one refusal is worded once and each surface renders it
/// the way that surface renders one.
#[tokio::test]
async fn a_per_entry_failure_carries_no_clause_of_this_services_own() {
    let router = emulator();
    seed(&router).await;

    let rows: Vec<Row> = vec![
        Row {
            case: "a table whose type carries no optimizer",
            catalog_id: Some(ACCOUNT_ID),
            database: DATABASE,
            table: Some(HIVE_TABLE),
            optimizer_type: "compaction",
            code: "InvalidInputException",
            message: Expected::Sentence(
                "Request Validation Failed: Unsupported Table type".to_string(),
            ),
            single_read: SingleRead::Document,
        },
        Row {
            // The same table under another optimizer type: the verdict is on the table, so the
            // sentence does not move with the type.
            case: "a table whose type carries no optimizer, retention",
            catalog_id: None,
            database: DATABASE,
            table: Some(HIVE_TABLE),
            optimizer_type: "retention",
            code: "InvalidInputException",
            message: Expected::Sentence(
                "Request Validation Failed: Unsupported Table type".to_string(),
            ),
            single_read: SingleRead::Document,
        },
        Row {
            case: "a type the optimizable table holds no optimizer of",
            catalog_id: Some(ACCOUNT_ID),
            database: DATABASE,
            table: Some(ICEBERG_TABLE),
            optimizer_type: "orphan_file_deletion",
            code: "EntityNotFoundException",
            message: Expected::Sentence(format!(
                "No optimizer of type orphan_file_deletion found for the table: {ICEBERG_TABLE}"
            )),
            single_read: SingleRead::Document,
        },
        Row {
            // The table is resolved THROUGH the Data Catalog, so this refusal is one the
            // service relays: the catalog's own clause travels with it, into the entry as well
            // as into the document.
            case: "a table the database does not hold",
            catalog_id: Some(ACCOUNT_ID),
            database: DATABASE,
            table: Some("no_such_table"),
            optimizer_type: "compaction",
            code: "EntityNotFoundException",
            message: RELAYED_TABLE_MISS,
            single_read: SingleRead::Document,
        },
        Row {
            case: "a database the catalog does not hold",
            catalog_id: Some(ACCOUNT_ID),
            database: "no_such_db",
            table: Some(ICEBERG_TABLE),
            optimizer_type: "compaction",
            code: "EntityNotFoundException",
            message: RELAYED_TABLE_MISS,
            single_read: SingleRead::Document,
        },
        Row {
            case: "a well-formed catalog id this account holds no catalog under",
            catalog_id: Some("no-such-catalog"),
            database: DATABASE,
            table: Some(ICEBERG_TABLE),
            optimizer_type: "compaction",
            code: "EntityNotFoundException",
            message: Expected::Sentence(CATALOG_NOT_FOUND.to_string()),
            single_read: SingleRead::Unchanged,
        },
        Row {
            case: "the Data Catalog of another account",
            catalog_id: Some(OTHER_ACCOUNT_ID),
            database: DATABASE,
            table: Some(ICEBERG_TABLE),
            optimizer_type: "compaction",
            code: "AccessDeniedException",
            message: Expected::Sentence(not_authorized_sentence()),
            single_read: SingleRead::WordedPerOperation,
        },
        Row {
            case: "an entry that names no table at all",
            catalog_id: Some(ACCOUNT_ID),
            database: DATABASE,
            table: None,
            optimizer_type: "compaction",
            code: "InvalidInputException",
            message: Expected::Sentence(
                "tableName is required for BatchGetTableOptimizer".to_string(),
            ),
            single_read: SingleRead::WordedPerOperation,
        },
    ];

    for row in &rows {
        let case = row.case;
        let (status, body) = call(
            &router,
            "BatchGetTableOptimizer",
            &json!({ "Entries": [entry_of(row)] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a per-entry failure does not fail the call, got {status} with {body}"
        );
        let failures = body["Failures"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the batch reports a Failures list, got {body}"));
        assert_eq!(
            failures.len(),
            1,
            "case {case:?}: the one entry sent is the one reported, got {body}"
        );
        let detail = &failures[0]["error"];
        assert_eq!(
            detail["__type"].as_str(),
            Some(ERROR_DETAIL_TAG),
            "case {case:?}: a nested ErrorDetail carries its own type tag, got {body}"
        );
        assert_eq!(
            detail["ErrorCode"].as_str(),
            Some(row.code),
            "case {case:?}: expected the entry under {:?}, got {body}",
            row.code
        );
        let message = detail["ErrorMessage"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the entry carries an ErrorMessage, got {body}"));
        let entry_clauses = assert_per_entry_message(case, message, &row.message);

        let renders_its_own = match row.single_read {
            SingleRead::Document => true,
            SingleRead::Unchanged => false,
            SingleRead::WordedPerOperation => continue,
        };
        // The SAME refusal answered as an exception document: the identical sentence, and
        // whatever this service renders around it.
        let (status, document) = call(&router, "GetTableOptimizer", &single_read_of(row)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the single read refuses the same address, got {status} with {document}"
        );
        let stated = error_message(&document);
        let sentence = row.message.sentence();
        assert!(
            stated.starts_with(sentence),
            "case {case:?}: the single read states the same sentence first, got {stated:?}"
        );
        if renders_its_own {
            assert!(
                stated.ends_with(CLAUSE_CLOSING),
                "case {case:?}: the document closes with a diagnostic clause, got {stated:?}"
            );
            assert_eq!(
                clauses_in(&stated),
                entry_clauses + 1,
                "case {case:?}: the document carries exactly one clause more than the entry — \
                 this service's own, got {stated:?}"
            );
        } else {
            assert_eq!(
                stated, sentence,
                "case {case:?}: the document states this refusal's sentence alone, got {stated:?}"
            );
        }
    }
}

/// The same rule over the OTHER batch surfaces that report a per-item failure: the message of
/// an entry the operation could not serve is that batch's own sentence, carrying no clause of
/// this service's own, whether the failures are reported as a map keyed by name or as a list.
///
/// The rows differ along the batch operation, how the entry is addressed (a connection name, a
/// partition value set), and how many entries the one request carries.
#[tokio::test]
async fn every_batch_surface_reports_its_entries_without_a_clause() {
    let router = emulator();
    let table = "per_entry_partitions";
    seed_table(&router, DATABASE, table, &["site", "tag"]).await;

    // A batch delete of names the catalog holds no connection under: the Errors MAP.
    let absent_names = ["absent-one", "absent-two", "absent-three"];
    let body = ok(
        &router,
        "BatchDeleteConnection",
        &json!({ "ConnectionNameList": absent_names }),
    )
    .await;
    for name in absent_names {
        let case = format!("BatchDeleteConnection / {name}");
        let message = body["Errors"][name]["ErrorMessage"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the entry carries an ErrorMessage, got {body}"));
        assert_eq!(
            message,
            format!("Connection not found {name}"),
            "case {case:?}: expected the delete's own sentence, got {message:?}"
        );
        assert_no_clause(&case, message);
    }

    // A batch delete of value sets the table never held: the Errors LIST.
    let absent_values = [["us-east-2", "curated"], ["eu-west-1", "raw"]];
    let to_delete: Vec<Value> = absent_values
        .iter()
        .map(|values| json!({ "Values": values }))
        .collect();
    let body = ok(
        &router,
        "BatchDeletePartition",
        &json!({
            "DatabaseName": DATABASE,
            "TableName": table,
            "PartitionsToDelete": to_delete,
        }),
    )
    .await;
    let reported = body["Errors"]
        .as_array()
        .unwrap_or_else(|| panic!("BatchDeletePartition reports an Errors list, got {body}"));
    assert_eq!(
        reported.len(),
        absent_values.len(),
        "every absent value set is reported, got {body}"
    );
    for entry in reported {
        let case = format!("BatchDeletePartition / {}", entry["PartitionValues"]);
        let message = entry["ErrorDetail"]["ErrorMessage"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the entry carries an ErrorMessage, got {body}"));
        assert_eq!(
            message, PARTITION_NOT_FOUND_ON_DELETE,
            "case {case:?}: expected the delete's own sentence, got {message:?}"
        );
        assert_no_clause(&case, message);
    }
}
