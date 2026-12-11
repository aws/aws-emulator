// SPDX-License-Identifier: CC0-1.0

//! Two or more `ImportTable` calls that name the SAME not-yet-existing table.
//!
//! RULE under test: creating the target table is the import TASK's own work — "Parameters
//! for the table to import the data into" (`ImportTable$TableCreationParameters`), and
//! `ImportTableDescription$TableId` is "the table id corresponding to the table created by
//! the import task" — so a name the account holds no table of yet is held by nobody and
//! every request naming it is ACCEPTED, each answering an `ImportTableDescription` with its
//! own `ImportArn` and `ImportStatus` `IN_PROGRESS`. The conflict is then the losing JOB's:
//! exactly one task creates the table and ends `COMPLETED`, and every other task ends
//! `FAILED` with the `FailureCode` for a name already taken — the bare `TableAlreadyExists`,
//! "the error code corresponding to the failure that the import job ran into during
//! execution" (`$FailureCode`) — and a `FailureMessage` beside it, having created no table
//! and written no item.
//!
//! The boundary: a name the account DOES hold a table of is the modelled synchronous refusal
//! (`ResourceInUseException`, "You attempted to recreate an existing table"), which is what
//! the same name earns once the race has settled and a table stands there.
//!
//! Rows differ along what the rule generalises over: HOW MANY requests race for one name
//! (two, three), and the source each of them reads (a shared object, and one object of its
//! own per request), since what decides the outcome is the name rather than the source. Every
//! call is driven over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, with Amazon S3 mounted beside DynamoDB on ONE engine so the source really is a
//! bucket that service holds, and every status a caller must wait for is POLLED rather than
//! slept on.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_dynamodb_dynamodb_20120810::state;

use crate::emulator::{
    call, create_bucket, describe_when_active, emulator_with_s3, error_code, import_when_terminal,
    message, ok, put_object, REGION,
};

/// The bucket every import reads its source from.
const BUCKET: &str = "import-target-name-race";

/// The terminal `ImportStatus` of the one task that created the table.
const COMPLETED: &str = "COMPLETED";

/// The terminal `ImportStatus` of a task that did not.
const FAILED: &str = "FAILED";

/// The `ImportStatus` every accepted request answers with, whichever task wins.
const IN_PROGRESS: &str = "IN_PROGRESS";

/// The `FailureCode` the losing job reports: the bare condition, not an `...Exception` name.
const TABLE_ALREADY_EXISTS: &str = "TableAlreadyExists";

/// One `TableCreationParameters` declaring a single `HASH` key of type `S`: every row is
/// about the NAME, not the shape.
fn parameters(name: &str) -> Value {
    json!({
        "TableName": name,
        "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
        "BillingMode": "PAY_PER_REQUEST",
    })
}

/// One import of the objects under `prefix` into `name`, in the DynamoDB JSON form a table
/// export writes.
fn import_request(name: &str, prefix: &str) -> Value {
    json!({
        "S3BucketSource": {"S3Bucket": BUCKET, "S3KeyPrefix": prefix},
        "InputFormat": "DYNAMODB_JSON",
        "TableCreationParameters": parameters(name),
    })
}

/// The emulator with the source bucket created through Amazon S3's own API.
async fn emulator_with_source() -> MultiServiceRouter {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    router
}

/// Write one source object under `prefix` carrying the single item keyed `part`.
async fn source_object(router: &MultiServiceRouter, prefix: &str, part: &str) {
    put_object(
        router,
        BUCKET,
        &format!("{prefix}data.json"),
        format!("{}\n", json!({"Item": {"Part": {"S": part}}})).into_bytes(),
    )
    .await;
}

/// How many imports the catalogue holds for the table named `name`.
async fn imports_for(router: &MultiServiceRouter, name: &str) -> usize {
    ok(
        router,
        "ListImports",
        json!({"TableArn": state::table_arn(REGION, name)}),
    )
    .await["ImportSummaryList"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

#[tokio::test]
async fn every_import_of_a_free_name_is_accepted_and_the_losing_job_reports_the_conflict() {
    let router = emulator_with_source().await;

    // Each row: the case, the table every request of the row names, how many requests race
    // for it, and whether each request reads a source object of its own (so the rows differ
    // in the source as well as in the count).
    let rows: [(&str, &str, usize, bool); 3] = [
        ("two imports race for one name", "RacedByTwo", 2, false),
        ("three imports race for one name", "RacedByThree", 3, false),
        (
            "two imports race, each reading its own source",
            "RacedBySources",
            2,
            true,
        ),
    ];

    for (case, table, racers, own_source) in rows {
        // The sources: one object every request reads, or one per request.
        let shared = format!("{table}/shared/");
        if !own_source {
            source_object(&router, &shared, "imported").await;
        } else {
            for racer in 0..racers {
                source_object(&router, &format!("{table}/{racer}/"), "imported").await;
            }
        }

        // Every request for the free name is accepted, IN_PROGRESS, with an ARN of its own.
        let mut arns: Vec<String> = Vec::with_capacity(racers);
        for racer in 0..racers {
            let prefix = if own_source {
                format!("{table}/{racer}/")
            } else {
                shared.clone()
            };
            let (status, body) = call(&router, "ImportTable", import_request(table, &prefix)).await;
            let described = body["ImportTableDescription"].clone();
            assert_eq!(
                (status, described["ImportStatus"].clone()),
                (200, json!(IN_PROGRESS)),
                "case {case:?}: request {racer} for a name no table holds must be accepted and \
                 report {IN_PROGRESS}, got {status} with {body}"
            );
            let arn = described["ImportArn"].as_str().unwrap_or_default().to_string();
            assert!(
                !arn.is_empty() && !arns.contains(&arn),
                "case {case:?}: request {racer} must answer an ImportArn of its own, got \
                 {arn:?} beside {arns:?}"
            );
            arns.push(arn);
        }

        // Every one of them is a job the catalogue holds for that table.
        let held = imports_for(&router, table).await;
        assert_eq!(
            held, racers,
            "case {case:?}: every accepted request registers its own job, so {racers} are held \
             for {table}, got {held}"
        );

        // And each settles: exactly one COMPLETED, every other FAILED with the code for a
        // name already taken and a message beside it.
        let mut completed: Vec<String> = Vec::new();
        for arn in &arns {
            let description = import_when_terminal(&router, case, arn).await;
            let status = description["ImportStatus"].as_str().unwrap_or_default();
            if status == COMPLETED {
                completed.push(arn.clone());
                continue;
            }
            assert_eq!(
                (
                    status,
                    description["FailureCode"].clone(),
                    description["FailureMessage"].clone(),
                ),
                (
                    FAILED,
                    json!(TABLE_ALREADY_EXISTS),
                    json!(format!("Table already exists: {table}")),
                ),
                "case {case:?}: a job that did not create {table} must end {FAILED} with the \
                 taken-name code, got {description}"
            );
            // A job that failed on the name created no table of its own, so it reports no
            // table id and imported nothing.
            assert_eq!(
                (
                    description["TableId"].clone(),
                    description["ImportedItemCount"].as_i64().unwrap_or_default(),
                    description["ProcessedItemCount"].as_i64().unwrap_or_default(),
                ),
                (Value::Null, 0, 0),
                "case {case:?}: the losing job creates no table and imports nothing, got \
                 {description}"
            );
        }
        assert_eq!(
            completed.len(),
            1,
            "case {case:?}: exactly one of {racers} jobs creates {table}, got {completed:?}"
        );

        // One live table under the name, holding the source's one item once.
        let described = describe_when_active(&router, case, table).await;
        assert_eq!(
            described["ItemCount"].as_i64().unwrap_or_default(),
            1,
            "case {case:?}: the winning job's table holds the source's one item, got \
             {described}"
        );
        let read = ok(
            &router,
            "GetItem",
            json!({
                "TableName": table,
                "Key": {"Part": {"S": "imported"}},
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            read["Item"],
            json!({"Part": {"S": "imported"}}),
            "case {case:?}: the table the race created serves the imported item, got {read}"
        );

        // The boundary: once a table stands under the name, a further import of it is the
        // modelled synchronous refusal and registers nothing.
        let (status, refused) = call(
            &router,
            "ImportTable",
            import_request(table, &format!("{table}/shared/")),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&refused).as_str(),
                message(&refused).as_str()
            ),
            (
                400,
                "ResourceInUseException",
                format!("Table already exists: {table}").as_str()
            ),
            "case {case:?}: a name a table stands under is refused when the request lands, got \
             {status} with {refused}"
        );
        let still_held = imports_for(&router, table).await;
        assert_eq!(
            still_held, racers,
            "case {case:?}: a refused request registers nothing, so {racers} jobs are still \
             held for {table}, got {still_held}"
        );
    }
}
