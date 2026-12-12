// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `UpdateIntegrationTableProperties`, the second write of the Glue
//! integration table property slice, read back through the
//! `GetIntegrationTableProperties` that serves the record it wrote.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is the HTTP behaviour and not a direct call into a handler. A record is addressed
//! the way the create suite addresses one ([`crate::integration_table_properties`]).
//!
//! The rule under test: an update applies an OVERRIDE to the record the pair it names
//! addresses, so each MEMBER of the side it states replaces the stored one while every member
//! it leaves out — and the whole side it leaves out — is left as stored. That is what
//! separates it from the create, which restates the side it names and so drops a member
//! missing from it.
//!
//! Beside it, the two rules an update shares with the rest of the slice: the record is reached
//! through the ARN of an integration LEG and the table it overrides, so a pair this account
//! holds no record for is refused in the wording the read and the delete of a missing record
//! carry and nothing is written; and a rule decided on the REQUEST BODY alone — the two sides
//! being exclusive, a `SourceTableConfig` member the service does not process yet, a
//! `TargetTableName` that is no table identifier — is answered before the `ResourceArn` is
//! read, leaving the record exactly as stored.
//!
//! The rows differ along what the rule generalises over: which side of the integration the
//! configuration belongs to, which resource kind the ARN names, which members the update
//! states and which it omits, the type of each member (a string, an enumerated value, a list
//! of structures), the length of its strings, the number of partitions a list carries, and
//! whether the update states a side at all.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    ComAmazonawsGlueAwsglueState, UNSUPPORTED_SOURCE_TABLE_CONFIG_MEMBERS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    assert_echoed, call, emulator, emulator_on, error_code, error_message, ok, ACCOUNT_ID, REGION,
};

/// The longest `TableName` or `TargetTableName` the model admits: "len 1..128" on `String128`
/// (`smithy_query operation=UpdateIntegrationTableProperties`,
/// `shape=SourceTableConfig,TargetTableConfig`).
const MAX_NAME_LENGTH: usize = 128;

/// The sentence a write stating both table configurations is refused with.
const BOTH_TABLE_CONFIGS: &str = "Source and Target config can't both be set.";

/// The sentence a `SourceTableConfig` member the service does not process yet is refused
/// with.
const UNSUPPORTED_SOURCE_MEMBERS: &str = "Unsupported source table properties are provided.";

/// The sentence a target table name carrying anything but identifier characters is refused
/// with.
const TARGET_TABLE_NAME_INVALID: &str = "Target Table Name contains invalid characters.";

/// The ARN of the Glue connection `name`, as this emulator mints a connection's ARN.
fn connection_arn(name: &str) -> String {
    format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:connection/{name}")
}

/// The ARN of the Glue database `name`, the same way.
fn database_arn(name: &str) -> String {
    format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:database/{name}")
}

/// The ARN of the catalog table `table` of `database`, whose resource portion carries both
/// names.
fn table_arn(database: &str, table: &str) -> String {
    format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:table/{database}/{table}")
}

/// Register a Glue connection, the resource a source leg's properties belong to.
async fn create_connection(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": name,
                "ConnectionType": "SAPODATA",
                "ConnectionProperties": { "HOST": "sap.internal" },
            },
        }),
    )
    .await;
}

/// Register a Glue database, the resource a target leg's properties belong to.
async fn create_database(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": name } }),
    )
    .await;
}

/// The sentence a write that reaches no record carries, written here independently of the
/// handler so the suite pins the wording and not the code.
///
/// A Glue DATABASE ARN addresses the integration's TARGET — "the same API need to be invoked
/// with the Glue connection ARN as ResourceArn with SourceTableConfig, and the Glue database
/// ARN as ResourceArn with TargetTableConfig respectively" — and its miss reports that target
/// resource; every other kind earns the miss of the stored record, named by the two members
/// the request addressed it by.
fn miss_message(resource_arn: &str, table: &str) -> String {
    if resource_arn.contains(":database/") {
        return format!("The target resource {resource_arn} is not found.");
    }
    format!(
        "Failed to find the sourceTableProperties with sourceArn {resource_arn} and tableName \
         {table}"
    )
}

/// The sentence a refusal carries for a `ResourceArn` this service can interpret as none of
/// its resources, around its one variable part — the value the request sent.
fn invalid_resource_arn_message(resource_arn: &str) -> String {
    format!("Encountered invalid resource arn {resource_arn}")
}

/// A string of exactly `length` characters starting with `prefix`, for the rows that sit on a
/// modelled length bound.
fn padded(prefix: &str, length: usize) -> String {
    let mut value = prefix.to_string();
    while value.chars().count() < length {
        value.push('x');
    }
    value
}

/// Write one record through `CreateIntegrationTableProperties`.
async fn create_properties(router: &MultiServiceRouter, body: &Value) {
    let created = ok(router, "CreateIntegrationTableProperties", body).await;
    assert_eq!(
        created,
        json!({}),
        "the create must answer an empty body, got {created}"
    );
}

/// The `GetIntegrationTableProperties` response for one pair.
async fn get_properties(router: &MultiServiceRouter, resource_arn: &str, table: &str) -> Value {
    ok(
        router,
        "GetIntegrationTableProperties",
        &json!({ "ResourceArn": resource_arn, "TableName": table }),
    )
    .await
}

/// The status and body of one `UpdateIntegrationTableProperties` call.
async fn update(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "UpdateIntegrationTableProperties", body).await
}

/// The request body of a write of one pair, the configuration under test merged onto the two
/// members that address the record.
fn write_for(resource_arn: &str, table: &str, config: &Value) -> Value {
    let mut request = config.clone();
    request["ResourceArn"] = json!(resource_arn);
    request["TableName"] = json!(table);
    request
}

/// A partition spec of `fields`, each partitioned by `identity` — a list of STRUCTURES, the
/// member whose stored value an update that omits it has to keep.
fn partition_spec(fields: &[&str]) -> Value {
    Value::Array(
        fields
            .iter()
            .map(|field| json!({ "FieldName": field, "FunctionSpec": "identity" }))
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// The override an update applies
// ---------------------------------------------------------------------------

/// An update applies an override to the record its pair addresses: each member of the side it
/// states replaces the stored one, and every member it omits — like the side it omits
/// entirely — is read back exactly as stored.
#[tokio::test]
async fn an_update_overrides_the_members_it_states_and_keeps_the_rest() {
    let router = emulator();

    // (case, whether the ARN names a connection, what the create stored, what the update
    //  states, what the read must then report)
    let cases: Vec<(&str, bool, Value, Value, Value)> = vec![
        (
            // The member whose stored value a restated side must keep: the update changes
            // the enumerated member and says nothing about the partitions.
            "a target restated without its partition spec keeps the stored spec",
            false,
            json!({
                "TargetTableConfig": {
                    "UnnestSpec": "TOPLEVEL",
                    "TargetTableName": "orders_replica",
                    "PartitionSpec": partition_spec(&["created_at", "region"]),
                },
            }),
            json!({ "TargetTableConfig": { "UnnestSpec": "FULL" } }),
            json!({
                "TargetTableConfig": {
                    "UnnestSpec": "FULL",
                    "TargetTableName": "orders_replica",
                    "PartitionSpec": partition_spec(&["created_at", "region"]),
                },
            }),
        ),
        (
            "a partition spec the update states replaces the stored list",
            false,
            json!({
                "TargetTableConfig": {
                    "TargetTableName": "invoices_replica",
                    "PartitionSpec": partition_spec(&["created_at", "region", "tenant"]),
                },
            }),
            json!({ "TargetTableConfig": { "PartitionSpec": partition_spec(&["tenant"]) } }),
            json!({
                "TargetTableConfig": {
                    "TargetTableName": "invoices_replica",
                    "PartitionSpec": partition_spec(&["tenant"]),
                },
            }),
        ),
        (
            "a member the create never stated is added and the stored ones are kept",
            false,
            json!({ "TargetTableConfig": { "TargetTableName": "events_replica" } }),
            json!({
                "TargetTableConfig": {
                    "IntegrationArn": format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:integration/zero-etl"),
                    "UnnestSpec": "NOUNNEST",
                },
            }),
            json!({
                "TargetTableConfig": {
                    "TargetTableName": "events_replica",
                    "IntegrationArn": format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:integration/zero-etl"),
                    "UnnestSpec": "NOUNNEST",
                },
            }),
        ),
        (
            "a target table name at the modelled length bound replaces the stored one",
            false,
            json!({
                "TargetTableConfig": {
                    "TargetTableName": "short",
                    "PartitionSpec": partition_spec(&["created_at"]),
                },
            }),
            json!({
                "TargetTableConfig": { "TargetTableName": padded("long_target_", MAX_NAME_LENGTH) },
            }),
            json!({
                "TargetTableConfig": {
                    "TargetTableName": padded("long_target_", MAX_NAME_LENGTH),
                    "PartitionSpec": partition_spec(&["created_at"]),
                },
            }),
        ),
        (
            "a target configuration stating no member at all changes nothing",
            false,
            json!({
                "TargetTableConfig": {
                    "UnnestSpec": "TOPLEVEL",
                    "TargetTableName": "kept_replica",
                    "PartitionSpec": partition_spec(&["created_at"]),
                },
            }),
            json!({ "TargetTableConfig": {} }),
            json!({
                "TargetTableConfig": {
                    "UnnestSpec": "TOPLEVEL",
                    "TargetTableName": "kept_replica",
                    "PartitionSpec": partition_spec(&["created_at"]),
                },
            }),
        ),
        (
            "an update stating neither side leaves the record as stored",
            false,
            json!({ "TargetTableConfig": { "TargetTableName": "untouched" } }),
            json!({}),
            json!({ "TargetTableConfig": { "TargetTableName": "untouched" } }),
        ),
        (
            // The source leg, addressed by the Glue connection's ARN: the one source member
            // the service processes, restated.
            "a source primary key the update states replaces the stored one",
            true,
            json!({ "SourceTableConfig": { "PrimaryKey": ["tenant", "id"] } }),
            json!({ "SourceTableConfig": { "PrimaryKey": ["line_item"] } }),
            json!({
                "SourceTableConfig": { "PrimaryKey": ["line_item"] },
                "TargetTableConfig": null,
            }),
        ),
        (
            "a source configuration stating no member keeps the stored primary key",
            true,
            json!({ "SourceTableConfig": { "PrimaryKey": ["id"] } }),
            json!({ "SourceTableConfig": {} }),
            json!({ "SourceTableConfig": { "PrimaryKey": ["id"] } }),
        ),
        (
            // The side the update does not state at all: written by the other leg's call, so
            // this one says nothing about it.
            "an update stating only the source side leaves the target side stored",
            false,
            json!({
                "TargetTableConfig": {
                    "TargetTableName": "both_sides",
                    "PartitionSpec": partition_spec(&["region"]),
                },
            }),
            json!({ "SourceTableConfig": { "PrimaryKey": ["id"] } }),
            json!({
                "SourceTableConfig": { "PrimaryKey": ["id"] },
                "TargetTableConfig": {
                    "TargetTableName": "both_sides",
                    "PartitionSpec": partition_spec(&["region"]),
                },
            }),
        ),
    ];

    let mut stored: Vec<(&str, String, String, Value)> = Vec::new();
    for (index, (case, is_connection, created, override_sent, expected)) in
        cases.iter().enumerate()
    {
        let name = format!("updated-table-{index}");
        let resource_arn = if *is_connection {
            create_connection(&router, &name).await;
            connection_arn(&name)
        } else {
            create_database(&router, &name).await;
            database_arn(&name)
        };
        // One row carries a table name at the modelled length bound, so the address itself
        // varies along the member's declared range too.
        let table = if index == 3 {
            padded("long-", MAX_NAME_LENGTH)
        } else {
            format!("sap/orders/{index}")
        };

        create_properties(&router, &write_for(&resource_arn, &table, created)).await;
        let request = write_for(&resource_arn, &table, override_sent);
        let (status, answered) = update(&router, &request).await;
        assert_eq!(
            status, 200,
            "case {case}: the update must be served, got {status} with {answered}"
        );
        // `UpdateIntegrationTablePropertiesResponse` models no member at all, so the write
        // reports the 200 and nothing else.
        assert_eq!(
            answered,
            json!({}),
            "case {case}: the update must answer an empty body, got {answered}"
        );

        let read = get_properties(&router, &resource_arn, &table).await;
        assert_eq!(
            read.get("ResourceArn").and_then(Value::as_str),
            Some(resource_arn.as_str()),
            "case {case}: the read must report the resource it was asked for, got {read}"
        );
        assert_eq!(
            read.get("TableName").and_then(Value::as_str),
            Some(table.as_str()),
            "case {case}: the read must report the table it was asked for, got {read}"
        );
        assert_echoed(case, expected, &read);

        stored.push((*case, resource_arn, table, expected.clone()));
    }

    // Each pair still reads back as its own row expects after every update has landed, so no
    // update reached another pair's record.
    for (case, resource_arn, table, expected) in &stored {
        let read = get_properties(&router, resource_arn, table).await;
        assert_echoed(case, expected, &read);
    }
}

// ---------------------------------------------------------------------------
// The record an update reaches
// ---------------------------------------------------------------------------

/// An update reaches the record through the ARN of an integration LEG and the table it
/// overrides: a pair this account holds no record for is refused in the wording the read and
/// the delete of a missing record carry, and nothing is written for it.
#[tokio::test]
async fn an_update_of_a_pair_with_no_record_is_refused_and_writes_nothing() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine.clone());

    create_connection(&router, "misses").await;
    create_database(&router, "misses").await;
    crate::integration_table_properties::create_table(&router, "misses", "orders").await;
    // One record exists, against the connection leg: every row below addresses a pair this
    // store holds no record for.
    create_properties(
        &router,
        &write_for(
            &connection_arn("misses"),
            "sap-orders",
            &json!({ "SourceTableConfig": { "PrimaryKey": ["id"] } }),
        ),
    )
    .await;
    // A record against a replicated table's OWN ARN, which only the create takes: the update
    // must not reach it through that ARN either.
    create_properties(
        &router,
        &write_for(
            &table_arn("misses", "orders"),
            "sap-orders",
            &json!({ "TargetTableConfig": { "TargetTableName": "orders_replica" } }),
        ),
    )
    .await;
    let records_before = engine
        .state::<ComAmazonawsGlueAwsglueState>()
        .lock()
        .integration_table_properties
        .len();

    // (case, the ARN the update addresses, the table it names)
    let rows = [
        (
            "a leg this account holds no record for",
            database_arn("misses"),
            "sap-orders".to_string(),
        ),
        (
            "a table the leg has no record for",
            connection_arn("misses"),
            "sap-invoices".to_string(),
        ),
        (
            "a table name differing only in case",
            connection_arn("misses"),
            "SAP-ORDERS".to_string(),
        ),
        (
            "a replicated table's own ARN, which no record is reachable through",
            table_arn("misses", "orders"),
            "sap-orders".to_string(),
        ),
        (
            "a leg this account holds no resource for at all",
            connection_arn("never-registered"),
            "sap-orders".to_string(),
        ),
        (
            "a table name at the modelled length bound",
            connection_arn("misses"),
            padded("long-", MAX_NAME_LENGTH),
        ),
    ];

    for (case, resource_arn, table) in rows {
        let (status, body) = update(
            &router,
            &write_for(
                &resource_arn,
                &table,
                &json!({ "TargetTableConfig": { "TargetTableName": "written" } }),
            ),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: the update of a pair with no record must be refused, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).contains("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            miss_message(&resource_arn, &table),
            "case {case}: expected the wording this miss earns, got {body}"
        );
    }

    // No refused update opened a record, and the record that does exist is as the create
    // stored it.
    let records_after = engine
        .state::<ComAmazonawsGlueAwsglueState>()
        .lock()
        .integration_table_properties
        .len();
    assert_eq!(
        records_after, records_before,
        "case the record namespace: a refused update must write nothing, expected \
         {records_before} records, got {records_after}"
    );
    let read = get_properties(&router, &connection_arn("misses"), "sap-orders").await;
    assert_echoed(
        "the leg's own record",
        &json!({
            "SourceTableConfig": { "PrimaryKey": ["id"] },
            "TargetTableConfig": null,
        }),
        &read,
    );
}

// ---------------------------------------------------------------------------
// The rules read before the record is reached
// ---------------------------------------------------------------------------

/// A rule decided on the REQUEST BODY alone, and a `ResourceArn` this service can interpret
/// as no resource, are answered with the modelled `ValidationException` the create answers
/// them with — and the record the request named is left exactly as stored.
#[tokio::test]
async fn an_update_refused_before_the_record_leaves_it_as_stored() {
    let router = emulator();
    create_database(&router, "refusals").await;
    let resource_arn = database_arn("refusals");
    let table = "sap-orders";
    let created = json!({
        "TargetTableConfig": {
            "UnnestSpec": "TOPLEVEL",
            "TargetTableName": "orders_replica",
            "PartitionSpec": partition_spec(&["created_at"]),
        },
    });
    create_properties(&router, &write_for(&resource_arn, table, &created)).await;

    // (case, the ARN the update addresses, the configuration it states, the sentence it is
    //  refused with)
    let mut rows: Vec<(String, String, Value, String)> = vec![
        (
            "both sides in one call".to_string(),
            resource_arn.clone(),
            json!({
                "SourceTableConfig": { "PrimaryKey": ["id"] },
                "TargetTableConfig": { "TargetTableName": "both" },
            }),
            BOTH_TABLE_CONFIGS.to_string(),
        ),
        (
            "a target table name that is no table identifier".to_string(),
            resource_arn.clone(),
            json!({ "TargetTableConfig": { "TargetTableName": "orders-replica" } }),
            TARGET_TABLE_NAME_INVALID.to_string(),
        ),
        (
            "a target table name carrying a qualified path".to_string(),
            resource_arn.clone(),
            json!({ "TargetTableConfig": { "TargetTableName": "schema.orders" } }),
            TARGET_TABLE_NAME_INVALID.to_string(),
        ),
        (
            // A value outside Glue's own namespace names no resource these properties could
            // belong to, so it is read as no resource at all.
            "a ResourceArn in another service's namespace".to_string(),
            format!("arn:aws:redshift:{REGION}:{ACCOUNT_ID}:namespace/zero-etl"),
            json!({ "TargetTableConfig": { "TargetTableName": "elsewhere" } }),
            invalid_resource_arn_message(&format!(
                "arn:aws:redshift:{REGION}:{ACCOUNT_ID}:namespace/zero-etl"
            )),
        ),
        (
            "a ResourceArn naming a Glue resource kind these properties never belong to"
                .to_string(),
            format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:crawler/nightly"),
            json!({ "TargetTableConfig": { "TargetTableName": "elsewhere" } }),
            invalid_resource_arn_message(&format!(
                "arn:aws:glue:{REGION}:{ACCOUNT_ID}:crawler/nightly"
            )),
        ),
        (
            "a ResourceArn that is no ARN at all".to_string(),
            "not-an-arn".to_string(),
            json!({ "TargetTableConfig": { "TargetTableName": "elsewhere" } }),
            invalid_resource_arn_message("not-an-arn"),
        ),
    ];
    // One row per `SourceTableConfig` member the service documents as not yet supported, so
    // the refusal is asserted over the whole published set rather than one member of it.
    for member in UNSUPPORTED_SOURCE_TABLE_CONFIG_MEMBERS {
        // `Fields` is a list of names, the other two are single values
        // (`smithy_query shape=SourceTableConfig`).
        let value = if member == "Fields" {
            json!(["id"])
        } else {
            json!("id")
        };
        rows.push((
            format!("the unsupported source member {member}"),
            resource_arn.clone(),
            json!({ "SourceTableConfig": { member: value } }),
            UNSUPPORTED_SOURCE_MEMBERS.to_string(),
        ));
    }

    for (case, addressed, config, message) in &rows {
        let (status, body) = update(&router, &write_for(addressed, table, config)).await;
        assert_eq!(
            status, 400,
            "case {case}: the update must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("ValidationException"),
            "case {case}: expected ValidationException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            &error_message(&body),
            message,
            "case {case}: expected the wording this refusal earns, got {body}"
        );

        // Nothing was written: the record the request named still reads back as the create
        // stored it.
        let read = get_properties(&router, &resource_arn, table).await;
        assert_echoed(case, &created, &read);
    }
}
