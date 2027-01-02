// SPDX-License-Identifier: CC0-1.0

//! What a RUN of an Amazon DataZone data source imports, through the assembled router,
//! where the source it reads is the AWS Glue Data Catalog.
//!
//! The rule under test: **a run of a data source whose configuration names a database of
//! the AWS Glue Data Catalog imports the tables that database HOLDS — one inventory asset
//! per table, recorded as one activity of that run — and a database the run cannot read is
//! a source the run cannot read, which fails the run as a VALIDATION of its configuration
//! and of the access it was given.** Every row of what `ListDataSourceRunActivities` reports therefore
//! follows from what the Data Catalog holds at the instant the run was started: a table
//! added between two runs is imported by the second, a table the inventory already holds an
//! asset for is left exactly as it stands, and a table dropped from the catalog takes
//! nothing away from the inventory.
//!
//! Two crates have to agree for that to hold (DataZone starts and reports the run, AWS Glue
//! holds the database and the tables it reads), so the suite lives here rather than in
//! either of them.
//!
//! The rows differ along what the rule generalises over: how many tables the database
//! holds, whether a table carries a description and a storage location, whether the
//! inventory already holds the asset for a table, whether a table is added or dropped
//! between two runs of one data source, and whether the database the configuration names is
//! in the catalog at all. The page bounds and the status filter the operation models are
//! asserted over the same activities.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// A GENEROUS deadline for a transition the clock owes a DataZone resource, far longer than
/// the spans the service gives one, so a loaded host still reaches it. Every wait below is
/// for the CONDITION; this only bounds how long it is looked for.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `DataAssetActivityStatus` members this suite expects of an activity: the one a data
/// asset imported for the first time carries, and the one a data asset whose inventory
/// asset is already there carries.
const SUCCEEDED_CREATED: &str = "SUCCEEDED_CREATED";
const UNCHANGED: &str = "UNCHANGED";

/// The asset type Amazon DataZone publishes for a table of the AWS Glue Data Catalog, which
/// is the type every imported asset is created against.
const GLUE_TABLE_ASSET_TYPE: &str = "amazon.datazone.GlueTableAssetType";

/// The emulator with the two services this suite exercises, on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_datazone_datazone::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what
/// routes the request and what each handler reads its Region from. The signature is never
/// checked: this router runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one AWS Glue operation over its `awsJson1_1` wire.
async fn glue(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("glue.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSGlue.{operation}"))
        .header("authorization", authorization("glue"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Call one Amazon DataZone operation over its `restJson1` wire, on the URI the operation's
/// own `@http` binding declares.
async fn datazone(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("datazone.{REGION}.amazonaws.com"))
        .header("authorization", authorization("datazone"));
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let payload = body.map(Value::to_string).unwrap_or_default();
    let request = request
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answered)
}

/// A member of a body as a string, or `"<absent>"` so an assertion says which member was
/// missing.
fn member(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string()
}

/// Create the Data Catalog database `database`, with one table per `(name, description,
/// location)` row.
async fn catalog_database(
    router: &MultiServiceRouter,
    database: &str,
    tables: &[(&str, Option<&str>, Option<&str>)],
) {
    let (status, answered) = glue(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": database } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "creating the Data Catalog database {database:?}: expected 200, got {status} {answered:?}"
    );
    for (name, description, location) in tables {
        catalog_table(router, database, name, *description, *location).await;
    }
}

/// Create ONE table of `database`.
async fn catalog_table(
    router: &MultiServiceRouter,
    database: &str,
    name: &str,
    description: Option<&str>,
    location: Option<&str>,
) {
    let mut input = json!({ "Name": name });
    if let Some(description) = description {
        input["Description"] = json!(description);
    }
    if let Some(location) = location {
        input["StorageDescriptor"] = json!({ "Location": location });
    }
    let (status, answered) = glue(
        router,
        "CreateTable",
        &json!({ "DatabaseName": database, "TableInput": input }),
    )
    .await;
    assert_eq!(
        status, 200,
        "creating the Data Catalog table {name:?}: expected 200, got {status} {answered:?}"
    );
}

/// Create a domain and wait until it reports `AVAILABLE`, which every project and data
/// source needs.
async fn available_domain(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = datazone(
        router,
        "POST",
        "/v2/domains",
        Some(&json!({
            "name": name,
            "domainExecutionRole": ::engine::emulator_arn(
                "iam",
                "",
                "role/service-role/AmazonDataZoneDomainExecution",
            ),
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "creating domain {name:?}: expected 201, got {status} {created:?}"
    );
    let domain = member(&created, "id");
    let started = Instant::now();
    loop {
        let (status, read) = datazone(router, "GET", &format!("/v2/domains/{domain}"), None).await;
        if status == 200 && member(&read, "status") == "AVAILABLE" {
            return domain;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "domain {domain:?} never became AVAILABLE: last answer {status} {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a project in `domain`.
async fn project(router: &MultiServiceRouter, domain: &str, name: &str) -> String {
    let (status, created) = datazone(
        router,
        "POST",
        &format!("/v2/domains/{domain}/projects"),
        Some(&json!({ "name": name })),
    )
    .await;
    assert_eq!(
        status, 201,
        "creating project {name:?}: expected 201, got {status} {created:?}"
    );
    member(&created, "id")
}

/// Create a GLUE data source of `project` whose configuration names `database`.
async fn glue_data_source(
    router: &MultiServiceRouter,
    domain: &str,
    project: &str,
    name: &str,
    database: &str,
) -> String {
    let (status, created) = datazone(
        router,
        "POST",
        &format!("/v2/domains/{domain}/data-sources"),
        Some(&json!({
            "name": name,
            "projectIdentifier": project,
            "type": "GLUE",
            "environmentIdentifier": "env-default",
            "configuration": {
                "glueRunConfiguration": {
                    "relationalFilterConfigurations": [{ "databaseName": database }],
                },
            },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "creating data source {name:?}: expected 201, got {status} {created:?}"
    );
    member(&created, "id")
}

/// Start a run of `data_source` and wait until the run reports a TERMINAL status — one the
/// clock owes nothing further, which is when its import has been materialised — then answer
/// that run's id and the run as it then stands.
async fn completed_run(
    router: &MultiServiceRouter,
    domain: &str,
    data_source: &str,
) -> (String, Value) {
    let (status, started) = datazone(
        router,
        "POST",
        &format!("/v2/domains/{domain}/data-sources/{data_source}/runs"),
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "starting a run of {data_source:?}: expected 200, got {status} {started:?}"
    );
    let run = member(&started, "id");
    let terminal = ["SUCCESS", "PARTIALLY_SUCCEEDED", "FAILED"];
    let began = Instant::now();
    loop {
        let (status, read) = datazone(
            router,
            "GET",
            &format!("/v2/domains/{domain}/data-source-runs/{run}"),
            None,
        )
        .await;
        if status == 200 && terminal.contains(&member(&read, "status").as_str()) {
            return (run, read);
        }
        assert!(
            began.elapsed() < DEADLINE,
            "run {run:?} never reached a terminal status: last answer {status} {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every activity of `run`, over as many pages as `max_results` takes, as
/// `(database, technicalName, dataAssetStatus, dataAssetId)` rows in the order they were
/// reported.
async fn activities(
    router: &MultiServiceRouter,
    domain: &str,
    run: &str,
    max_results: Option<i64>,
    status_filter: Option<&str>,
) -> Vec<(String, String, String, Option<String>)> {
    let mut rows = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut uri = format!("/v2/domains/{domain}/data-source-runs/{run}/activities?");
        if let Some(max) = max_results {
            uri.push_str(&format!("maxResults={max}&"));
        }
        if let Some(filter) = status_filter {
            uri.push_str(&format!("status={filter}&"));
        }
        if let Some(token) = &next {
            uri.push_str(&format!("nextToken={token}&"));
        }
        let (status, page) = datazone(router, "GET", uri.trim_end_matches(['?', '&']), None).await;
        assert_eq!(
            status, 200,
            "listing the activities of {run:?}: expected 200, got {status} {page:?}"
        );
        let items = page
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for item in items {
            assert_eq!(
                member(&item, "dataSourceRunId"),
                run,
                "an activity expected to name its own run, got {item:?}"
            );
            rows.push((
                member(&item, "database"),
                member(&item, "technicalName"),
                member(&item, "dataAssetStatus"),
                item.get("dataAssetId")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            ));
        }
        next = page
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next.is_none() {
            return rows;
        }
    }
}

/// Read the inventory asset `asset` of `domain`.
async fn asset(router: &MultiServiceRouter, domain: &str, asset: &str) -> (u16, Value) {
    datazone(
        router,
        "GET",
        &format!("/v2/domains/{domain}/assets/{asset}"),
        None,
    )
    .await
}

#[tokio::test]
async fn a_run_imports_the_tables_its_glue_database_holds() {
    let router = build_router();
    // The rows differ along what the database holds: a table with neither description nor
    // location, one carrying both, and a third so the order and the page bounds have more
    // than one row to report.
    let tables: &[(&str, Option<&str>, Option<&str>)] = &[
        ("bins", None, None),
        (
            "racks",
            Some("the racking inventory"),
            Some("s3://warehouse/racks/"),
        ),
        ("pallets", Some("pallet stock"), None),
    ];
    catalog_database(&router, "warehouse", tables).await;

    let domain = available_domain(&router, "datazone-glue-import").await;
    let project_id = project(&router, &domain, "glue import").await;
    let data_source = glue_data_source(
        &router,
        &domain,
        &project_id,
        "warehouse-source",
        "warehouse",
    )
    .await;

    let (run, completed) = completed_run(&router, &domain, &data_source).await;
    assert_eq!(
        member(&completed, "status"),
        "SUCCESS",
        "a run that read its source expected SUCCESS, got {completed:?}"
    );
    assert!(
        completed.get("errorMessage").is_none(),
        "a run that read its source expected no errorMessage, got {completed:?}"
    );

    // One activity per table the database holds, in the catalog's own name order, each
    // reporting the asset the run created for it.
    let reported = activities(&router, &domain, &run, None, None).await;
    let expected: Vec<(String, String, String)> = ["bins", "pallets", "racks"]
        .iter()
        .map(|table| {
            (
                "warehouse".to_string(),
                (*table).to_string(),
                SUCCEEDED_CREATED.to_string(),
            )
        })
        .collect();
    let seen: Vec<(String, String, String)> = reported
        .iter()
        .map(|(database, table, status, _)| {
            (database.clone(), table.clone(), status.clone())
        })
        .collect();
    assert_eq!(
        seen, expected,
        "the run's activities expected {expected:?}, got {reported:?}"
    );

    // The statistics the run reports COUNT those activities, and the data source reports
    // the same number as the assets its last run added. The run skipped no data asset, so
    // it reports no `skipped` count at all.
    assert_eq!(
        completed.get("runStatisticsForAssets"),
        Some(&json!({
            "added": 3,
            "updated": 0,
            "unchanged": 0,
            "failed": 0,
        })),
        "the run expected the assets it imported counted, got {completed:?}"
    );
    let (status, read_source) = datazone(
        &router,
        "GET",
        &format!("/v2/domains/{domain}/data-sources/{data_source}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "reading the data source expected 200, got {status} {read_source:?}"
    );
    assert_eq!(
        read_source.get("lastRunAssetCount").and_then(Value::as_i64),
        Some(3),
        "the data source expected the assets its last run added, got {read_source:?}"
    );

    // Every activity names an asset the domain's inventory really holds, of the type the
    // service publishes for a Data Catalog table, describing the table it was imported from.
    for (table, description, location) in tables {
        let row = reported
            .iter()
            .find(|(_, name, _, _)| name == table)
            .unwrap_or_else(|| panic!("the run reports an activity for {table:?}: {reported:?}"));
        let asset_id = row
            .3
            .clone()
            .unwrap_or_else(|| panic!("the activity for {table:?} names its asset: {row:?}"));
        let (status, imported) = asset(&router, &domain, &asset_id).await;
        assert_eq!(
            status, 200,
            "table {table:?}: reading the imported asset expected 200, got {status} {imported:?}"
        );
        assert_eq!(
            member(&imported, "name"),
            *table,
            "table {table:?}: the asset expected the table's own name, got {imported:?}"
        );
        assert_eq!(
            member(&imported, "typeIdentifier"),
            GLUE_TABLE_ASSET_TYPE,
            "table {table:?}: the asset expected the Glue table type, got {imported:?}"
        );
        assert_eq!(
            member(&imported, "owningProjectId"),
            project_id,
            "table {table:?}: the asset expected the data source's project, got {imported:?}"
        );
        assert_eq!(
            imported.get("description").and_then(Value::as_str),
            *description,
            "table {table:?}: the asset expected the table's description, got {imported:?}"
        );
        // The asset carries the metadata form the Glue table asset type declares, filled in
        // from the table it was imported from.
        let form = imported
            .get("formsOutput")
            .and_then(Value::as_array)
            .and_then(|forms| forms.first())
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            member(&form, "formName"),
            "GlueTableForm",
            "table {table:?}: the asset expected the Glue table form, got {imported:?}"
        );
        let content: Value = serde_json::from_str(&member(&form, "content")).unwrap_or(Value::Null);
        assert_eq!(
            content.get("tableName").and_then(Value::as_str),
            Some(*table),
            "table {table:?}: the form expected the table's name, got {content:?}"
        );
        assert_eq!(
            content.get("sourceLocation").and_then(Value::as_str),
            *location,
            "table {table:?}: the form expected the table's location, got {content:?}"
        );
    }

    // The page bounds and the status filter the operation models, over those same
    // activities: a page of one reports them one at a time and no more than once, and a
    // status no activity of this run carries narrows the result to nothing.
    let paged = activities(&router, &domain, &run, Some(1), None).await;
    assert_eq!(
        paged, reported,
        "paging one activity at a time expected the same rows, got {paged:?}"
    );
    let created_only = activities(&router, &domain, &run, None, Some(SUCCEEDED_CREATED)).await;
    assert_eq!(
        created_only, reported,
        "filtering on the status every activity carries expected the same rows, got {created_only:?}"
    );
    let unchanged_only = activities(&router, &domain, &run, None, Some(UNCHANGED)).await;
    assert!(
        unchanged_only.is_empty(),
        "filtering on a status no activity carries expected nothing, got {unchanged_only:?}"
    );
}

#[tokio::test]
async fn a_rerun_imports_only_what_the_catalog_gained_and_keeps_what_it_lost() {
    let router = build_router();
    catalog_database(&router, "depot", &[("bins", None, None)]).await;

    let domain = available_domain(&router, "datazone-glue-rerun").await;
    let project_id = project(&router, &domain, "glue rerun").await;
    let data_source =
        glue_data_source(&router, &domain, &project_id, "depot-source", "depot").await;

    let (first, _) = completed_run(&router, &domain, &data_source).await;
    let before = activities(&router, &domain, &first, None, None).await;
    assert_eq!(
        before
            .iter()
            .map(|(_, table, status, _)| (table.clone(), status.clone()))
            .collect::<Vec<_>>(),
        vec![("bins".to_string(), SUCCEEDED_CREATED.to_string())],
        "the first run expected to import the one table the database held, got {before:?}"
    );
    let bins_asset = before[0]
        .3
        .clone()
        .expect("the first run's activity names the asset it created");

    // The catalog gains a table and loses another between the two runs.
    catalog_table(&router, "depot", "pallets", None, None).await;
    let (dropped, answered) = glue(
        &router,
        "DeleteTable",
        &json!({ "DatabaseName": "depot", "Name": "bins" }),
    )
    .await;
    assert_eq!(
        dropped, 200,
        "dropping the table expected 200, got {dropped} {answered:?}"
    );

    let (second, completed) = completed_run(&router, &domain, &data_source).await;
    let after = activities(&router, &domain, &second, None, None).await;
    assert_eq!(
        after
            .iter()
            .map(|(_, table, status, _)| (table.clone(), status.clone()))
            .collect::<Vec<_>>(),
        vec![("pallets".to_string(), SUCCEEDED_CREATED.to_string())],
        "the second run expected to import only the table the catalog gained, got {after:?}"
    );
    assert_eq!(
        completed.get("runStatisticsForAssets"),
        Some(&json!({
            "added": 1,
            "updated": 0,
            "unchanged": 0,
            "failed": 0,
        })),
        "the second run expected to count the one asset it added, got {completed:?}"
    );

    // The asset imported from the table the catalog LOST is still in the inventory: a run
    // imports what its source holds and takes nothing away.
    let (status, kept) = asset(&router, &domain, &bins_asset).await;
    assert_eq!(
        status, 200,
        "the asset of the dropped table expected to still be read, got {status} {kept:?}"
    );
    assert_eq!(
        member(&kept, "name"),
        "bins",
        "the kept asset expected to still describe its table, got {kept:?}"
    );

    // And a THIRD run, with the catalog unchanged, imports nothing further: the asset the
    // second run created is already there, so that data asset is reported UNCHANGED and the
    // activity names the same asset.
    let (third, third_run) = completed_run(&router, &domain, &data_source).await;
    let again = activities(&router, &domain, &third, None, None).await;
    assert_eq!(
        again
            .iter()
            .map(|(_, table, status, id)| (table.clone(), status.clone(), id.clone()))
            .collect::<Vec<_>>(),
        vec![(
            "pallets".to_string(),
            UNCHANGED.to_string(),
            after[0].3.clone()
        )],
        "the third run expected the asset it already imported left unchanged, got {again:?}"
    );
    assert_eq!(
        third_run.get("runStatisticsForAssets"),
        Some(&json!({
            "added": 0,
            "updated": 0,
            "unchanged": 1,
            "failed": 0,
        })),
        "the third run expected to count the asset it left unchanged, got {third_run:?}"
    );
}

/// The `errorDetail` a run that could not read its Glue Catalog database carries: the
/// service's fixed remediation sentence, whose only variable part is the database name the
/// data source's configuration states. Written out here rather than read from the service's
/// own code, so the suite pins the wording and not the emulator's agreement with itself.
fn unreadable_database_detail(database: &str) -> String {
    format!(
        "Make sure the provided Glue Catalog Database {database} is correct. Amazon DataZone \
         needs IAM or LakeFormation permissions to access your AWS Glue tables. Configure the \
         dataAccessRole with appropriate permissions."
    )
}

#[tokio::test]
async fn a_run_whose_glue_database_is_unreadable_fails_as_a_validation_error() {
    let router = build_router();
    catalog_database(&router, "served", &[("shipments", None, None)]).await;

    let domain = available_domain(&router, "datazone-glue-absent").await;
    let project_id = project(&router, &domain, "glue absent").await;

    let served =
        glue_data_source(&router, &domain, &project_id, "served-source", "served").await;
    let (first, _) = completed_run(&router, &domain, &served).await;
    let imported = activities(&router, &domain, &first, None, None).await;
    assert_eq!(
        imported
            .iter()
            .map(|(database, table, status, _)| {
                (database.clone(), table.clone(), status.clone())
            })
            .collect::<Vec<_>>(),
        vec![(
            "served".to_string(),
            "shipments".to_string(),
            SUCCEEDED_CREATED.to_string()
        )],
        "the run on the database the catalog holds expected to import its table, got {imported:?}"
    );

    let (deleted, answered) = glue(
        &router,
        "DeleteDatabase",
        &json!({ "Name": "served" }),
    )
    .await;
    assert_eq!(
        deleted, 200,
        "deleting the database expected 200, got {deleted} {answered:?}"
    );

    // The rows differ along WHY the configured database cannot be read at the instant the
    // run reads it — one a delete took away after a run of the same data source had already
    // imported from it, and ones the catalog never held — and along the NAME the
    // configuration states, which is the detail's one variable part: a plain name, one with
    // digits and underscores, and one in mixed case.
    let mut cases = vec![("a database a delete took away", served, "served".to_string())];
    for (case, database) in [
        ("a database the catalog never held", "nowhere".to_string()),
        (
            "a name carrying digits and underscores",
            "raw_zone_2024".to_string(),
        ),
        ("a name in mixed case", "MixedCase_DB".to_string()),
    ] {
        let name = format!("absent-source-{}", cases.len());
        let data_source =
            glue_data_source(&router, &domain, &project_id, &name, &database).await;
        cases.push((case, data_source, database));
    }

    for (case, data_source, database) in cases {
        let (run, completed) = completed_run(&router, &domain, &data_source).await;
        assert_eq!(
            member(&completed, "status"),
            "FAILED",
            "case {case:?}: a run that could not read its source expected FAILED, got {completed:?}"
        );
        // DataZone does not distinguish a database that is absent from one it may not read:
        // both are reported as a validation of the run's configuration and of the access the
        // data source was given, with the remediation detail naming the configured database.
        let error = completed.get("errorMessage").cloned().unwrap_or(Value::Null);
        assert_eq!(
            member(&error, "errorType"),
            "VALIDATION_EXCEPTION",
            "case {case:?}: the run expected the catalog validation error type, got {completed:?}"
        );
        assert_eq!(
            member(&error, "errorDetail"),
            unreadable_database_detail(&database),
            "case {case:?}: the run expected the remediation detail naming {database:?}, got \
             {completed:?}"
        );
        let none = activities(&router, &domain, &run, None, None).await;
        assert!(
            none.is_empty(),
            "case {case:?}: a run that read nothing expected no activity, got {none:?}"
        );

        // The data source reports the SAME failure as its last run's: `lastRunErrorMessage`
        // is read off that run, so the two cannot describe one failure differently.
        let (status, source) = datazone(
            &router,
            "GET",
            &format!("/v2/domains/{domain}/data-sources/{data_source}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: reading the data source expected 200, got {status} {source:?}"
        );
        assert_eq!(
            member(&source, "lastRunStatus"),
            "FAILED",
            "case {case:?}: the data source expected its last run's status, got {source:?}"
        );
        assert_eq!(
            source.get("lastRunErrorMessage"),
            completed.get("errorMessage"),
            "case {case:?}: the data source expected its last run's errorMessage, got {source:?}"
        );
    }
}

#[tokio::test]
async fn a_run_the_domain_holds_no_record_of_is_not_found() {
    let router = build_router();
    let domain = available_domain(&router, "datazone-glue-miss").await;

    // Run identifiers no run of this domain carries, each satisfying `DataSourceRunId`'s
    // modelled pattern `^[a-zA-Z0-9_-]{1,36}$` (smithy_query shape="DataSourceRunId") so
    // that nothing refuses them before the handler runs. The rows differ along what the
    // pattern leaves open: its shortest and longest identifier, digits only and mixed case.
    for identifier in [
        "a".to_string(),
        "z".repeat(36),
        "90210".to_string(),
        "NoSuchRun".to_string(),
    ] {
        let (status, answered) = datazone(
            &router,
            "GET",
            &format!("/v2/domains/{domain}/data-source-runs/{identifier}/activities"),
            None,
        )
        .await;
        assert_eq!(
            status, 404,
            "run {identifier:?}: listing the activities expected 404, got {status} {answered:?}"
        );
        assert_eq!(
            member(&answered, "message"),
            format!(
                "Data Source Run not found with domainId = {domain} and dataSourceRunId = \
                 {identifier}"
            ),
            "run {identifier:?}: expected the recorded not-found sentence, got {answered:?}"
        );
    }
}
