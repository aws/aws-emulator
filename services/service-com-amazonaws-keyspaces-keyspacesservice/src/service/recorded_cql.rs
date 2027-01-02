// SPDX-License-Identifier: CC0-1.0

//! The CQL statement a control-plane call of this service RAN, as the record of that call
//! reports it.
//!
//! Amazon Keyspaces is a Cassandra-compatible API whose control plane performs every schema
//! change by running one CQL data-definition statement, and CloudTrail records such a call with
//! that statement BESIDE the members it was dispatched with: the record's `requestParameters`
//! carries the member [`RAW_QUERY_MEMBER`] holding the statement, so a reader of event history
//! sees what the control plane ran as well as what the caller submitted. So the recorder
//! ([`super::management_events`]) hands the document rendered from the request to
//! [`statement_for`], and what comes back is added to that document — which is then what a reader
//! of event history, and any rule matching the `AWS API Call via CloudTrail` event built from
//! that same record, sees for the call.
//!
//! What is rendered, per class of call:
//!
//! * a keyspace create, alter or drop, whose statement names the keyspace and, for the two
//!   that state it, its replication;
//! * a table create, alter, drop or restore, whose statement names the keyspace-qualified
//!   table and carries the schema the request defined and the table settings it set;
//! * a type create or drop, whose statement names the keyspace-qualified type and, for the
//!   create, its field definitions.
//!
//! A call that runs no such statement — a read of what the account holds, and the two tag
//! operations, which address a resource by ARN rather than by a CQL identifier — renders nothing
//! here, and its record carries the members the request carried alone.
//!
//! Identifiers are written double-quoted, which is how Cassandra spells an identifier whose
//! case is significant and how a Keyspaces record carries one. A statement's clauses are the
//! ones the request carried: a setting the caller did not state is left out rather than
//! rendered at its default, because the statement reports what the call RAN.
//!
//! The call's NAME and its OUTCOME are reported the same way — as the CQL the control plane
//! ran rather than as the API that submitted it: [`recorded_event_name_of`] is the statement a
//! record names the call by, and [`recorded_error_code`] the Cassandra error class a record of
//! a REFUSED statement carries in place of the name of the exception shape its caller was
//! answered with. A call that ran no statement is named and classified by the API's own
//! spellings.

use serde_json::Value;

/// The member a Keyspaces record's `requestParameters` carries the statement the call ran
/// under, beside the members the call was dispatched with.
pub const RAW_QUERY_MEMBER: &str = "rawquery";

/// The replication class of a keyspace held in ONE Region, as CQL names it.
const SINGLE_REGION_CLASS: &str = "SingleRegionStrategy";

/// The replication class of a keyspace replicated across several Regions, as CQL names it:
/// Cassandra's topology-aware class, with one entry per Region.
const MULTI_REGION_CLASS: &str = "NetworkTopologyStrategy";

/// The replication factor a multi-Region keyspace carries in each of its Regions: Amazon
/// Keyspaces replicates a keyspace's data three times within every Region it is in, and the
/// CQL form of a multi-Region keyspace states that factor per Region.
const REPLICAS_PER_REGION: &str = "3";

/// The `eventName` a record of a call to `operation` carries, read off the operation alone:
/// the name of the CQL data-definition statement this control plane RUNS for that call, and
/// the operation's own modelled name for a call whose statement the operation alone does not
/// settle.
///
/// A Cassandra-compatible control plane performs each schema change by running one CQL
/// statement ([`statement_for`]), and event history names such a call after the statement
/// rather than after the API operation that submitted it: an update of a table is recorded as
/// the `ALTER TABLE` it ran, a delete as the `DROP`. So the name is the statement's own leading
/// keywords in CloudTrail's PascalCase, and a call that runs no statement of its own — every
/// read of what the account holds, whose own `SELECT` is reported as a data event of the catalog
/// it read ([`super::data_events`]) — keeps the operation's modelled name.
///
/// The two tag operations are named by [`recorded_event_name_of`] instead, which statement they
/// run being a property of the resource they addressed rather than of the operation; this
/// answers their modelled name, which is what a call that never reached the operation is
/// recorded under.
#[must_use]
pub fn recorded_event_name(operation: &str) -> &str {
    match operation {
        // `CREATE KEYSPACE`, `ALTER KEYSPACE`, `DROP KEYSPACE`.
        "UpdateKeyspace" => ALTER_KEYSPACE_EVENT,
        "DeleteKeyspace" => "DropKeyspace",
        // `CREATE TABLE`, `ALTER TABLE`, `DROP TABLE`, `RESTORE TABLE`.
        "UpdateTable" => ALTER_TABLE_EVENT,
        "DeleteTable" => "DropTable",
        // `CREATE TYPE`, `DROP TYPE` — whose records name the statement's SUBJECT as CQL's
        // own abbreviation for a user-defined type, `Udt`, rather than by the `TYPE` keyword
        // the statement spells it with.
        "CreateType" => "CreateUdt",
        "DeleteType" => "DropUdt",
        // `CreateKeyspace`, `CreateTable` and `RestoreTable` run a statement whose name is
        // already the operation's, and every read runs none.
        named => named,
    }
}

/// The name of the statement that alters a TABLE, which is also the name a table's own update
/// is recorded under.
const ALTER_TABLE_EVENT: &str = "AlterTable";

/// The name of the statement that alters a KEYSPACE.
const ALTER_KEYSPACE_EVENT: &str = "AlterKeyspace";

/// The `eventName` a record of a call to `operation` DISPATCHED with `parameters` carries:
/// every name [`recorded_event_name`] gives, and then the name of the statement a tag change
/// ran, which the resource it addressed decides.
///
/// A tag change is a change of the tagged resource's own properties, and a Cassandra-compatible
/// control plane makes one with the `ALTER` statement that states that resource's `TAGS` — so
/// which statement a tag call ran is a property of the kind of resource its `resourceArn`
/// named, not of the operation: a table, or one of that table's CDC streams, is altered by
/// `ALTER TABLE`, and a keyspace by `ALTER KEYSPACE`. A request whose ARN names no resource of
/// this service altered nothing, and keeps the operation's own name.
#[must_use]
pub fn recorded_event_name_of<'a>(operation: &'a str, parameters: &Value) -> &'a str {
    if !matches!(operation, "TagResource" | "UntagResource") {
        return recorded_event_name(operation);
    }
    match addressed_resource(parameters) {
        Some(crate::state::ResourceRef::Keyspace { .. }) => ALTER_KEYSPACE_EVENT,
        Some(crate::state::ResourceRef::Table { .. } | crate::state::ResourceRef::Stream { .. }) => {
            ALTER_TABLE_EVENT
        }
        None => operation,
    }
}

/// The resource the `resourceArn` a call carried names, or `None` for a call that carries no
/// such member or an ARN of no form this service has a resource for.
fn addressed_resource(parameters: &Value) -> Option<crate::state::ResourceRef> {
    parameters
        .get("resourceArn")
        .and_then(Value::as_str)
        .and_then(crate::state::parse_resource_arn)
}

/// The Cassandra protocol error class a REFUSED call is recorded under: the class the
/// statement the control plane ran for it failed with, which is what the record carries as its
/// `errorCode` instead of the name of the exception shape the caller was answered with.
///
/// A record of a call this control plane performed as a STATEMENT reports it as the CQL it ran
/// ([`recorded_event_name`], [`statement_for`]), and reports a failed one as CQL failed: the
/// classes below are the ones Cassandra's own protocol defines, each reached from the fault
/// this API answered its caller with.
///
/// * [`ALREADY_EXISTS`] — "the query attempted to create a keyspace or a table that was
///   already existing": the conflict an operation that CREATES a resource answers when the
///   account already holds it.
/// * [`CONFIG_ERROR`] — the class of a statement that cannot be applied to the schema as it
///   stands: a keyspace, table or type the statement names and the account does not hold, and
///   a change of the same resource that is already under way.
/// * [`INVALID`] — the class of a statement this schema will not take: a member outside what
///   this API accepts, and a limit of the account's the statement would cross.
/// * [`SERVER_ERROR`] — the class of a statement the server itself could not run.
///
/// A call that ran no statement — every read of what the account holds — was no CQL failure,
/// so its record keeps the fault shape's own name, and so does a fault no class above covers.
/// `shape_name` is the fault the caller was answered with, and `operation` its operation,
/// because both whether a statement ran and the class its conflict falls in are the
/// operation's facts: the same shape reports a name already taken on a create and a change
/// already under way everywhere else.
#[must_use]
pub fn recorded_error_code<'a>(operation: &str, shape_name: &'a str) -> &'a str {
    if !runs_a_statement(operation) {
        return shape_name;
    }
    match shape_name {
        CONFLICT_EXCEPTION => {
            if creates_a_resource(operation) {
                ALREADY_EXISTS
            } else {
                CONFIG_ERROR
            }
        }
        RESOURCE_NOT_FOUND_EXCEPTION => CONFIG_ERROR,
        VALIDATION_EXCEPTION | SERVICE_QUOTA_EXCEEDED_EXCEPTION => INVALID,
        INTERNAL_SERVER_EXCEPTION => SERVER_ERROR,
        named => named,
    }
}

/// Whether this control plane performs a call of `operation` by RUNNING a CQL statement, which
/// is what makes its refusal a CQL failure and its record a record of that statement.
///
/// The schema changes ([`statement_for`]) and the two tag operations, whose change is the
/// `ALTER` that states a resource's tags ([`recorded_event_name_of`]); every other call of
/// this service reports what the account holds and runs none.
fn runs_a_statement(operation: &str) -> bool {
    matches!(
        operation,
        "CreateKeyspace"
            | "UpdateKeyspace"
            | "DeleteKeyspace"
            | "CreateTable"
            | "UpdateTable"
            | "DeleteTable"
            | "RestoreTable"
            | "CreateType"
            | "DeleteType"
            | "TagResource"
            | "UntagResource"
    )
}

/// Whether `operation` is one whose statement CREATES the resource it names, which is what
/// makes its conflict the existence clash [`ALREADY_EXISTS`] names.
///
/// One row per `CREATE`/`RESTORE` arm of [`statement_for`]; every other operation's conflict
/// is a change of an existing resource that is already under way.
fn creates_a_resource(operation: &str) -> bool {
    matches!(
        operation,
        "CreateKeyspace" | "CreateTable" | "CreateType" | "RestoreTable"
    )
}

/// The Cassandra class of a statement that would create something the schema already holds.
pub const ALREADY_EXISTS: &str = "ALREADY_EXISTS";

/// The Cassandra class of a statement that cannot be applied to the schema as it stands.
pub const CONFIG_ERROR: &str = "CONFIG_ERROR";

/// The Cassandra class of a statement this schema will not take.
pub const INVALID: &str = "INVALID";

/// The Cassandra class of a statement the server itself could not run.
pub const SERVER_ERROR: &str = "SERVER_ERROR";

/// The modelled fault this API answers a caller whose request clashes with what the account
/// already holds, or with a change already under way, with.
const CONFLICT_EXCEPTION: &str = "ConflictException";

/// The modelled fault this API answers a caller naming a keyspace, table or type the account
/// does not hold with.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The modelled fault this API answers a request it will not take with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The modelled fault this API answers a request that would cross one of the account's limits
/// with.
const SERVICE_QUOTA_EXCEEDED_EXCEPTION: &str = "ServiceQuotaExceededException";

/// The modelled fault this API answers a caller with when it could not process the request at
/// all.
const INTERNAL_SERVER_EXCEPTION: &str = "InternalServerException";

/// The statement the call to `operation` ran, rendered from `parameters` — the document the
/// record would otherwise carry — or `None` for a call this service serves without running a
/// data-definition statement.
#[must_use]
pub fn statement_for(operation: &str, parameters: &Value) -> Option<String> {
    match operation {
        "CreateKeyspace" => Some(create_keyspace(parameters)),
        "UpdateKeyspace" => Some(alter_keyspace(parameters)),
        "DeleteKeyspace" => Some(format!("DROP KEYSPACE {}", keyspace(parameters))),
        "CreateTable" => Some(create_table(parameters)),
        "UpdateTable" => Some(alter_table(parameters)),
        "DeleteTable" => Some(format!("DROP TABLE {}", qualified_table(parameters))),
        "RestoreTable" => Some(restore_table(parameters)),
        "CreateType" => Some(create_type(parameters)),
        "DeleteType" => Some(format!("DROP TYPE {}", qualified_type(parameters))),
        _ => None,
    }
}

/// The keyspace of the catalog this control plane answers a READ of what the account holds
/// from.
///
/// Amazon Keyspaces publishes its own copy of the Cassandra schema catalog and documents reading
/// it as CQL (`SELECT * FROM system_schema_mcs.keyspaces`, `… .tables`, `… .columns` in the
/// Amazon Keyspaces Developer Guide, whose multi-Region and settings sections read that
/// keyspace's other views the same way). Its views are the ones this service publishes for that
/// keyspace (`crate::state::SYSTEM_SCHEMA_MCS_TABLES`), over the very keyspaces, tables and
/// types a control-plane read reports — so the statement rendered here names the catalog this
/// service holds rather than one assembled for a record.
pub const CATALOG_KEYSPACE: &str = "system_schema_mcs";

/// The name a record carries for the statement a read runs: CQL's `SELECT`, in the PascalCase
/// CloudTrail spells a statement name in — the same rule [`recorded_event_name`] applies to the
/// data-definition statements.
pub const SELECT_STATEMENT_NAME: &str = "Select";

/// The view of [`CATALOG_KEYSPACE`] each reporting operation's statement reads.
///
/// One row per operation that REPORTS what the account holds, and the view is the one holding
/// what that operation answers with: the keyspace catalog for a read of keyspaces, the table
/// catalog for a read of tables, the type catalog for a read of user-defined types, and the two
/// Keyspaces-specific views for the auto scaling settings and the tags of a resource. Every name
/// is a table of that keyspace's published catalog (`crate::state::SYSTEM_SCHEMA_MCS_TABLES`).
const CATALOG_VIEWS: &[(&str, &str)] = &[
    ("GetKeyspace", "keyspaces"),
    ("ListKeyspaces", "keyspaces"),
    ("GetTable", "tables"),
    ("ListTables", "tables"),
    ("GetType", "types"),
    ("ListTypes", "types"),
    ("GetTableAutoScalingSettings", "autoscaling"),
    ("ListTagsForResource", "tags"),
];

/// The catalog view a call to `operation` reads, or `None` for an operation that reads none —
/// every call that CHANGES what the account holds, which runs a data-definition statement
/// ([`statement_for`]) instead.
#[must_use]
pub fn catalog_view(operation: &str) -> Option<&'static str> {
    CATALOG_VIEWS
        .iter()
        .find(|(named, _)| *named == operation)
        .map(|(_, view)| *view)
}

/// The `SELECT` a read of what the account holds ran, rendered from `parameters` — the document
/// the record of that read carries — or `None` for a call that reads no catalog view.
///
/// The statement restricts the view to the rows the call addressed: the keyspace, table and type
/// the request named, each compared against the catalog column holding it. A read that names
/// none reads the whole view, which is what a listing does.
#[must_use]
pub fn select_statement(operation: &str, parameters: &Value) -> Option<String> {
    let view = catalog_view(operation)?;
    let restrictions: Vec<String> = addressed_rows(parameters)
        .into_iter()
        .map(|(column, value)| format!("{} = {}", quoted(column), literal(value)))
        .collect();
    let selected = format!(
        "SELECT * FROM {}.{}",
        quoted(CATALOG_KEYSPACE),
        quoted(view)
    );
    match restrictions.is_empty() {
        true => Some(selected),
        false => Some(format!("{selected} WHERE {}", restrictions.join(" AND "))),
    }
}

/// The catalog columns a read restricts the view by, each with the value the request named it
/// with: the keyspace, table and type members a request carries, and — for a call that addresses
/// its resource by ARN — the keyspace and table that ARN names.
fn addressed_rows(parameters: &Value) -> Vec<(&'static str, String)> {
    let mut addressed: Vec<(&'static str, String)> = Vec::new();
    for (member, column) in [
        ("keyspaceName", "keyspace_name"),
        ("tableName", "table_name"),
        ("typeName", "type_name"),
    ] {
        let named = text(parameters.get(member));
        if !named.is_empty() {
            addressed.push((column, named.to_string()));
        }
    }
    if !addressed.is_empty() {
        return addressed;
    }
    // A call that addresses its resource by ARN names the same rows: the ARN's own keyspace and,
    // for a table or one of its streams, that table ([`addressed_resource`]). An ARN naming no
    // resource of this service restricts nothing rather than a row nothing resolved.
    match addressed_resource(parameters) {
        Some(crate::state::ResourceRef::Keyspace { keyspace_name }) => {
            addressed.push(("keyspace_name", keyspace_name));
        }
        Some(
            crate::state::ResourceRef::Table {
                keyspace_name,
                table_name,
            }
            | crate::state::ResourceRef::Stream {
                keyspace_name,
                table_name,
                ..
            },
        ) => {
            addressed.push(("keyspace_name", keyspace_name));
            addressed.push(("table_name", table_name));
        }
        None => {}
    }
    addressed
}

/// The identifiers a record of `operation` states BESIDE the members the call carried: the
/// keyspace the call's statement names, and the table when it names one.
///
/// A call that addresses its resource by ARN — the two tag operations, whose change this
/// control plane makes as the `ALTER` statement that states a resource's tags
/// ([`recorded_event_name_of`]) — carries no CQL identifier of its own, and a consumer of its
/// record reads the subject of that statement off the same `keyspaceName`/`tableName` pair
/// every other call of this control plane carries. So those are resolved from the ARN and
/// stated too, and a record of such a call reports both what the caller submitted and which
/// resource the statement named.
///
/// Empty for every other call: one that already carries its identifiers states them itself,
/// and one that addresses a collection names no resource to state.
#[must_use]
pub fn addressed_identifiers(operation: &str, parameters: &Value) -> Vec<(&'static str, String)> {
    if !matches!(operation, "TagResource" | "UntagResource") {
        return Vec::new();
    }
    match addressed_resource(parameters) {
        Some(crate::state::ResourceRef::Keyspace { keyspace_name }) => {
            vec![("keyspaceName", keyspace_name)]
        }
        // A CDC stream follows one table's changes, so a call addressing a stream names that
        // stream's table, exactly as a call addressing the table itself does.
        Some(
            crate::state::ResourceRef::Table {
                keyspace_name,
                table_name,
            }
            | crate::state::ResourceRef::Stream {
                keyspace_name,
                table_name,
                ..
            },
        ) => vec![("keyspaceName", keyspace_name), ("tableName", table_name)],
        // An ARN of no Amazon Keyspaces resource form names nothing to state.
        None => Vec::new(),
    }
}

/// `CREATE KEYSPACE "<name>" WITH REPLICATION = {…}`, with the tags the create attached.
fn create_keyspace(parameters: &Value) -> String {
    let mut clauses = vec![replication_clause(parameters.get("replicationSpecification"))];
    clauses.extend(tags_clause(parameters.get("tags")));
    format!("CREATE KEYSPACE {}{}", keyspace(parameters), with(&clauses))
}

/// `ALTER KEYSPACE "<name>" WITH REPLICATION = {…}`: the one property of a keyspace this API
/// changes.
fn alter_keyspace(parameters: &Value) -> String {
    let clauses = vec![replication_clause(parameters.get("replicationSpecification"))];
    format!("ALTER KEYSPACE {}{}", keyspace(parameters), with(&clauses))
}

/// `CREATE TABLE "<keyspace>"."<table>"(…columns…, PRIMARY KEY(…)) WITH …`.
fn create_table(parameters: &Value) -> String {
    let schema = parameters.get("schemaDefinition");
    let mut clauses = clustering_order_clause(schema);
    clauses.extend(custom_properties_clause(parameters, ""));
    clauses.extend(default_time_to_live_clause(parameters));
    clauses.extend(tags_clause(parameters.get("tags")));
    format!(
        "CREATE TABLE {}({}){}",
        qualified_table(parameters),
        table_schema(schema),
        with(&clauses)
    )
}

/// `ALTER TABLE "<keyspace>"."<table>" ADD (…)` for a call that adds columns, and
/// `ALTER TABLE … WITH …` for one that only changes the table's settings.
///
/// One call can do both, and one statement cannot: CQL states either the columns a table gains
/// or the settings it takes, so a call that carries columns is rendered as the statement that
/// adds them.
fn alter_table(parameters: &Value) -> String {
    let table = qualified_table(parameters);
    let added = column_list(parameters.get("addColumns"), &[]);
    if !added.is_empty() {
        return format!("ALTER TABLE {table} ADD ({added})");
    }
    let mut clauses = custom_properties_clause(parameters, "");
    clauses.extend(default_time_to_live_clause(parameters));
    format!("ALTER TABLE {table}{}", with(&clauses))
}

/// `RESTORE TABLE "<target>" FROM TABLE "<source>" WITH restore_timestamp = '…'`, carrying the
/// settings the restore overrode.
fn restore_table(parameters: &Value) -> String {
    let target = format!(
        "{}.{}",
        quoted(text(parameters.get("targetKeyspaceName"))),
        quoted(text(parameters.get("targetTableName")))
    );
    let source = format!(
        "{}.{}",
        quoted(text(parameters.get("sourceKeyspaceName"))),
        quoted(text(parameters.get("sourceTableName")))
    );
    let mut clauses = Vec::new();
    if let Some(at) = parameters.get("restoreTimestamp").and_then(Value::as_str) {
        clauses.push(format!("restore_timestamp = {}", literal(at)));
    }
    // The overrides a restore states are the target table's settings, so they are the same
    // custom properties a create states — under the member names a restore carries them by.
    clauses.extend(custom_properties_clause(parameters, "Override"));
    clauses.extend(tags_clause(parameters.get("tagsOverride")));
    format!("RESTORE TABLE {target} FROM TABLE {source}{}", with(&clauses))
}

/// `CREATE TYPE "<keyspace>".<type>(…fields…)`.
fn create_type(parameters: &Value) -> String {
    format!(
        "CREATE TYPE {}({})",
        qualified_type(parameters),
        column_list(parameters.get("fieldDefinitions"), &[])
    )
}

/// The keyspace a call addressed, quoted.
fn keyspace(parameters: &Value) -> String {
    quoted(text(parameters.get("keyspaceName")))
}

/// The table a call addressed, as the keyspace-qualified identifier CQL names it by.
fn qualified_table(parameters: &Value) -> String {
    format!(
        "{}.{}",
        keyspace(parameters),
        quoted(text(parameters.get("tableName")))
    )
}

/// The user-defined type a call addressed, keyspace-qualified.
///
/// The type's name carries its OWN quoting and is written as the caller DECLARED it, while
/// the keyspace is written as the quoted identifier it is: `CreateType$typeName` is declared
/// either bare, in which case "Amazon Keyspaces converts upper case characters automatically
/// into lower case characters", or "in double quotes", which is how a caller asks for upper
/// casing and special characters to be preserved — so the name already states whether the
/// statement quotes it, and quoting it a second time would name a different type than the one
/// the call addressed. A `keyspaceName` admits no quote at all (`KeyspaceName`'s pattern), so
/// nothing about it is the caller's to state.
fn qualified_type(parameters: &Value) -> String {
    format!(
        "{}.{}",
        keyspace(parameters),
        text(parameters.get("typeName"))
    )
}

/// The table body of a create: every column with its type, the static ones marked, and the
/// primary key the schema defined.
fn table_schema(schema: Option<&Value>) -> String {
    let statics = named(schema.and_then(|schema| schema.get("staticColumns")));
    let columns = column_list(schema.and_then(|schema| schema.get("allColumns")), &statics);
    let primary_key = primary_key(schema);
    match columns.is_empty() {
        true => primary_key,
        false => format!("{columns}, {primary_key}"),
    }
}

/// `PRIMARY KEY(…)`: the partition key, parenthesised as a group when it is compound, then the
/// clustering columns in the order the schema listed them.
fn primary_key(schema: Option<&Value>) -> String {
    let partition = named(schema.and_then(|schema| schema.get("partitionKeys")));
    let clustering = named(schema.and_then(|schema| schema.get("clusteringKeys")));
    let partition = match partition.len() {
        1 => quoted(&partition[0]),
        _ => format!("({})", quoted_all(&partition)),
    };
    match clustering.is_empty() {
        true => format!("PRIMARY KEY({partition})"),
        false => format!("PRIMARY KEY({partition}, {})", quoted_all(&clustering)),
    }
}

/// `CLUSTERING ORDER BY ("c" ASC)` for a schema whose clustering columns state an order, and
/// nothing for a table that has no clustering column at all.
fn clustering_order_clause(schema: Option<&Value>) -> Vec<String> {
    let ordered: Vec<String> = schema
        .and_then(|schema| schema.get("clusteringKeys"))
        .and_then(Value::as_array)
        .map(|keys| {
            keys.iter()
                .map(|key| {
                    format!(
                        "{} {}",
                        quoted(text(key.get("name"))),
                        text(key.get("orderBy"))
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    match ordered.is_empty() {
        true => Vec::new(),
        false => vec![format!("CLUSTERING ORDER BY ({})", ordered.join(", "))],
    }
}

/// `REPLICATION = {…}`: the class of the keyspace's replication and, for a multi-Region
/// keyspace, each Region it is replicated in.
///
/// A request that states no replication at all creates a keyspace in one Region, which is the
/// single-Region class — the same default the handler applies.
fn replication_clause(specification: Option<&Value>) -> String {
    let strategy = specification
        .and_then(|specification| specification.get("replicationStrategy"))
        .and_then(Value::as_str)
        .unwrap_or(crate::state::SINGLE_REGION_STRATEGY);
    if strategy != crate::state::MULTI_REGION_STRATEGY {
        return format!("REPLICATION = {{{}}}", class_entry(SINGLE_REGION_CLASS));
    }
    let mut entries = vec![class_entry(MULTI_REGION_CLASS)];
    if let Some(regions) = specification
        .and_then(|specification| specification.get("regionList"))
        .and_then(Value::as_array)
    {
        entries.extend(
            regions
                .iter()
                .filter_map(Value::as_str)
                .map(|region| format!("{}: {}", literal(region), literal(REPLICAS_PER_REGION))),
        );
    }
    format!("REPLICATION = {{{}}}", entries.join(", "))
}

/// The `'class': '…'` entry every replication map opens with.
fn class_entry(class: &str) -> String {
    format!("{}: {}", literal("class"), literal(class))
}

/// `TAGS = {'key':'value', …}` for a call that attached tags, and nothing for one that did
/// not.
fn tags_clause(tags: Option<&Value>) -> Vec<String> {
    let pairs: Vec<String> = tags
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .map(|tag| {
                    format!(
                        "{}:{}",
                        literal(text(tag.get("key"))),
                        literal(text(tag.get("value")))
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    match pairs.is_empty() {
        true => Vec::new(),
        false => vec![format!("TAGS = {{{}}}", pairs.join(", "))],
    }
}

/// `default_time_to_live = <seconds>`, the standard table option this API's own
/// `defaultTimeToLive` member sets.
fn default_time_to_live_clause(parameters: &Value) -> Vec<String> {
    match parameters.get("defaultTimeToLive").and_then(Value::as_i64) {
        Some(seconds) => vec![format!("default_time_to_live = {seconds}")],
        None => Vec::new(),
    }
}

/// `CUSTOM_PROPERTIES = {…}`: the table settings CQL carries in that map, each under the
/// property name Amazon Keyspaces gives it, and nothing at all for a call that set none.
///
/// `suffix` is what this call's members name those settings with — empty for a create or an
/// alter, and the override suffix for a restore, whose members state the same settings for the
/// table it makes.
fn custom_properties_clause(parameters: &Value, suffix: &str) -> Vec<String> {
    let mut properties: Vec<String> = Vec::new();
    if let Some(capacity) = parameters.get(format!("capacitySpecification{suffix}")) {
        properties.push(format!("{}: {}", literal("capacity_mode"), capacity_mode(capacity)));
    }
    if let Some(encryption) = parameters.get(format!("encryptionSpecification{suffix}")) {
        properties.push(format!(
            "{}: {}",
            literal("encryption_specification"),
            encryption_properties(encryption)
        ));
    }
    if let Some(recovery) = parameters.get(format!("pointInTimeRecovery{suffix}")) {
        properties.push(status_property("point_in_time_recovery", recovery));
    }
    // The settings below are a table's own and have no override form, so they are read under
    // their plain member names whatever call carried them.
    if let Some(ttl) = parameters.get("ttl") {
        properties.push(status_property("ttl", ttl));
    }
    if let Some(timestamps) = parameters.get("clientSideTimestamps") {
        properties.push(status_property("client_side_timestamps", timestamps));
    }
    if let Some(cdc) = parameters.get("cdcSpecification") {
        properties.push(format!("{}: {}", literal("cdc_specification"), cdc_properties(cdc)));
    }
    match properties.is_empty() {
        true => Vec::new(),
        false => vec![format!("CUSTOM_PROPERTIES = {{{}}}", properties.join(", "))],
    }
}

/// `'<property>': {'status': '…'}`, the form every setting that is only on or off takes.
fn status_property(property: &str, setting: &Value) -> String {
    format!(
        "{}: {{{}}}",
        literal(property),
        status_entry(setting.get("status"))
    )
}

/// The `'status': '…'` entry of a setting, in the lower case CQL states a status in.
fn status_entry(status: Option<&Value>) -> String {
    format!(
        "{}: {}",
        literal("status"),
        literal(text(status).to_lowercase())
    )
}

/// The capacity map: the throughput mode, and the provisioned units for a table that states
/// them.
fn capacity_mode(capacity: &Value) -> String {
    let mut entries = vec![format!(
        "{}: {}",
        literal("throughput_mode"),
        literal(text(capacity.get("throughputMode")))
    )];
    for (member, property) in [
        ("readCapacityUnits", "read_capacity_units"),
        ("writeCapacityUnits", "write_capacity_units"),
    ] {
        if let Some(units) = capacity.get(member).and_then(Value::as_i64) {
            entries.push(format!("{}: {units}", literal(property)));
        }
    }
    format!("{{{}}}", entries.join(", "))
}

/// The encryption map: the key type, and the identifier of a customer managed key.
fn encryption_properties(encryption: &Value) -> String {
    let mut entries = vec![format!(
        "{}: {}",
        literal("encryption_type"),
        literal(text(encryption.get("type")))
    )];
    if let Some(key) = encryption.get("kmsKeyIdentifier").and_then(Value::as_str) {
        entries.push(format!("{}: {}", literal("kms_key_identifier"), literal(key)));
    }
    format!("{{{}}}", entries.join(", "))
}

/// The CDC map: whether the table's stream is on, and which images it records.
fn cdc_properties(cdc: &Value) -> String {
    let mut entries = vec![status_entry(cdc.get("status"))];
    if let Some(view) = cdc.get("viewType").and_then(Value::as_str) {
        entries.push(format!("{}: {}", literal("view_type"), literal(view)));
    }
    format!("{{{}}}", entries.join(", "))
}

/// A list of `"name" type` definitions, with `STATIC` appended to each column the schema
/// declared static.
fn column_list(columns: Option<&Value>, statics: &[String]) -> String {
    columns
        .and_then(Value::as_array)
        .map(|columns| {
            columns
                .iter()
                .map(|column| {
                    let name = text(column.get("name"));
                    let statically = match statics.iter().any(|held| held.as_str() == name) {
                        true => " STATIC",
                        false => "",
                    };
                    format!("{} {}{statically}", quoted(name), text(column.get("type")))
                })
                .collect::<Vec<String>>()
                .join(", ")
        })
        .unwrap_or_default()
}

/// The `name` of each entry of a list of named things, in the order the list holds them.
fn named(list: Option<&Value>) -> Vec<String> {
    list.and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| text(entry.get("name")).to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The clauses of a statement, as the `WITH … AND …` tail they are written in; empty for a
/// statement that has none.
fn with(clauses: &[String]) -> String {
    match clauses.is_empty() {
        true => String::new(),
        false => format!(" WITH {}", clauses.join(" AND ")),
    }
}

/// A string member's value, or the empty string for one the document does not hold.
fn text(member: Option<&Value>) -> &str {
    member.and_then(Value::as_str).unwrap_or_default()
}

/// `identifier` as the double-quoted, case-significant identifier CQL spells one by, with an
/// embedded quote doubled as CQL escapes it.
fn quoted(identifier: impl AsRef<str>) -> String {
    format!("\"{}\"", identifier.as_ref().replace('"', "\"\""))
}

/// Several identifiers, each quoted, in the order they were given.
fn quoted_all(identifiers: &[String]) -> String {
    identifiers
        .iter()
        .map(quoted)
        .collect::<Vec<String>>()
        .join(", ")
}

/// `value` as the single-quoted CQL string literal, with an embedded quote doubled as CQL
/// escapes it.
fn literal(value: impl AsRef<str>) -> String {
    format!("'{}'", value.as_ref().replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    /// RULE: a call that changes the account's schema is recorded as the CQL statement it ran,
    /// naming every identifier double-quoted and carrying the clauses the request stated.
    ///
    /// The rows span what the rule generalises over: each class of statement (create, alter,
    /// drop and restore, over a keyspace, a table and a type), the replication of a keyspace in
    /// one Region and in several, a primary key of one and of several partition columns with
    /// and without clustering columns, a static column, and the table settings a call can
    /// state.
    #[test]
    fn every_schema_change_renders_the_statement_it_ran() {
        let rows: Vec<(&str, &str, Value, &str)> = vec![
            (
                "a keyspace created in one Region",
                "CreateKeyspace",
                json!({"keyspaceName": "my_keyspace"}),
                "CREATE KEYSPACE \"my_keyspace\" WITH REPLICATION = \
                 {'class': 'SingleRegionStrategy'}",
            ),
            (
                "a keyspace created with tags",
                "CreateKeyspace",
                json!({
                    "keyspaceName": "Tagged9",
                    "replicationSpecification": {"replicationStrategy": "SINGLE_REGION"},
                    "tags": [{"key": "env", "value": "prod"}, {"key": "team", "value": "a"}],
                }),
                "CREATE KEYSPACE \"Tagged9\" WITH REPLICATION = \
                 {'class': 'SingleRegionStrategy'} AND TAGS = {'env':'prod', 'team':'a'}",
            ),
            (
                "a keyspace created across Regions",
                "CreateKeyspace",
                json!({
                    "keyspaceName": "wide",
                    "replicationSpecification": {
                        "replicationStrategy": "MULTI_REGION",
                        "regionList": ["us-east-1", "eu-west-1"],
                    },
                }),
                "CREATE KEYSPACE \"wide\" WITH REPLICATION = \
                 {'class': 'NetworkTopologyStrategy', 'us-east-1': '3', 'eu-west-1': '3'}",
            ),
            (
                "a Region added to a keyspace",
                "UpdateKeyspace",
                json!({
                    "keyspaceName": "wide",
                    "replicationSpecification": {
                        "replicationStrategy": "MULTI_REGION",
                        "regionList": ["us-east-1", "eu-west-1", "ap-south-1"],
                    },
                }),
                "ALTER KEYSPACE \"wide\" WITH REPLICATION = \
                 {'class': 'NetworkTopologyStrategy', 'us-east-1': '3', 'eu-west-1': '3', \
                 'ap-south-1': '3'}",
            ),
            (
                "a keyspace dropped",
                "DeleteKeyspace",
                json!({"keyspaceName": "my_keyspace"}),
                "DROP KEYSPACE \"my_keyspace\"",
            ),
            (
                "a table of one partition column",
                "CreateTable",
                json!({
                    "keyspaceName": "shop",
                    "tableName": "orders",
                    "schemaDefinition": {
                        "allColumns": [
                            {"name": "id", "type": "text"},
                            {"name": "total", "type": "int"},
                        ],
                        "partitionKeys": [{"name": "id"}],
                    },
                }),
                "CREATE TABLE \"shop\".\"orders\"(\"id\" text, \"total\" int, \
                 PRIMARY KEY(\"id\"))",
            ),
            (
                "a table of a compound key, a clustering column and a static column",
                "CreateTable",
                json!({
                    "keyspaceName": "shop",
                    "tableName": "lines",
                    "schemaDefinition": {
                        "allColumns": [
                            {"name": "order_id", "type": "text"},
                            {"name": "region", "type": "text"},
                            {"name": "line_no", "type": "int"},
                            {"name": "owner", "type": "text"},
                        ],
                        "partitionKeys": [{"name": "order_id"}, {"name": "region"}],
                        "clusteringKeys": [{"name": "line_no", "orderBy": "DESC"}],
                        "staticColumns": [{"name": "owner"}],
                    },
                }),
                "CREATE TABLE \"shop\".\"lines\"(\"order_id\" text, \"region\" text, \
                 \"line_no\" int, \"owner\" text STATIC, \
                 PRIMARY KEY((\"order_id\", \"region\"), \"line_no\")) \
                 WITH CLUSTERING ORDER BY (\"line_no\" DESC)",
            ),
            (
                "a table created with every setting a call can state",
                "CreateTable",
                json!({
                    "keyspaceName": "shop",
                    "tableName": "settings",
                    "schemaDefinition": {
                        "allColumns": [{"name": "id", "type": "text"}],
                        "partitionKeys": [{"name": "id"}],
                    },
                    "capacitySpecification": {
                        "throughputMode": "PROVISIONED",
                        "readCapacityUnits": 5,
                        "writeCapacityUnits": 7,
                    },
                    "encryptionSpecification": {
                        "type": "CUSTOMER_MANAGED_KMS_KEY",
                        "kmsKeyIdentifier": "arn:aws:kms:us-east-1:111:key/abc",
                    },
                    "pointInTimeRecovery": {"status": "ENABLED"},
                    "ttl": {"status": "ENABLED"},
                    "clientSideTimestamps": {"status": "ENABLED"},
                    "cdcSpecification": {"status": "ENABLED", "viewType": "NEW_IMAGE"},
                    "defaultTimeToLive": 3600,
                    "tags": [{"key": "env", "value": "prod"}],
                }),
                "CREATE TABLE \"shop\".\"settings\"(\"id\" text, PRIMARY KEY(\"id\")) \
                 WITH CUSTOM_PROPERTIES = \
                 {'capacity_mode': {'throughput_mode': 'PROVISIONED', \
                 'read_capacity_units': 5, 'write_capacity_units': 7}, \
                 'encryption_specification': \
                 {'encryption_type': 'CUSTOMER_MANAGED_KMS_KEY', \
                 'kms_key_identifier': 'arn:aws:kms:us-east-1:111:key/abc'}, \
                 'point_in_time_recovery': {'status': 'enabled'}, \
                 'ttl': {'status': 'enabled'}, \
                 'client_side_timestamps': {'status': 'enabled'}, \
                 'cdc_specification': {'status': 'enabled', 'view_type': 'NEW_IMAGE'}} \
                 AND default_time_to_live = 3600 AND TAGS = {'env':'prod'}",
            ),
            (
                "columns added to a table",
                "UpdateTable",
                json!({
                    "keyspaceName": "shop",
                    "tableName": "orders",
                    "addColumns": [
                        {"name": "shipped", "type": "boolean"},
                        {"name": "notes", "type": "text"},
                    ],
                }),
                "ALTER TABLE \"shop\".\"orders\" ADD (\"shipped\" boolean, \"notes\" text)",
            ),
            (
                "a table's capacity changed",
                "UpdateTable",
                json!({
                    "keyspaceName": "shop",
                    "tableName": "orders",
                    "capacitySpecification": {"throughputMode": "PAY_PER_REQUEST"},
                }),
                "ALTER TABLE \"shop\".\"orders\" WITH CUSTOM_PROPERTIES = \
                 {'capacity_mode': {'throughput_mode': 'PAY_PER_REQUEST'}}",
            ),
            (
                "a table dropped",
                "DeleteTable",
                json!({"keyspaceName": "shop", "tableName": "orders"}),
                "DROP TABLE \"shop\".\"orders\"",
            ),
            (
                "a table restored to an instant",
                "RestoreTable",
                json!({
                    "sourceKeyspaceName": "shop",
                    "sourceTableName": "orders",
                    "targetKeyspaceName": "shop",
                    "targetTableName": "orders_restored",
                    "restoreTimestamp": "2026-01-02T03:04:05Z",
                    "pointInTimeRecoveryOverride": {"status": "DISABLED"},
                }),
                "RESTORE TABLE \"shop\".\"orders_restored\" FROM TABLE \"shop\".\"orders\" \
                 WITH restore_timestamp = '2026-01-02T03:04:05Z' AND CUSTOM_PROPERTIES = \
                 {'point_in_time_recovery': {'status': 'disabled'}}",
            ),
            (
                "a type created",
                "CreateType",
                json!({
                    "keyspaceName": "shop",
                    "typeName": "address",
                    "fieldDefinitions": [
                        {"name": "street", "type": "text"},
                        {"name": "zip", "type": "int"},
                    ],
                }),
                "CREATE TYPE \"shop\".address(\"street\" text, \"zip\" int)",
            ),
            (
                "a type whose name the caller declared in double quotes",
                "CreateType",
                json!({
                    "keyspaceName": "shop",
                    "typeName": "\"PostalAddress\"",
                    "fieldDefinitions": [{"name": "street", "type": "text"}],
                }),
                "CREATE TYPE \"shop\".\"PostalAddress\"(\"street\" text)",
            ),
            (
                "a type dropped",
                "DeleteType",
                json!({"keyspaceName": "shop", "typeName": "address"}),
                "DROP TYPE \"shop\".address",
            ),
        ];

        for (case, operation, parameters, expected) in rows {
            let actual = statement_for(operation, &parameters);
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a call that runs no data-definition statement — every read, and the two calls that
    /// address a resource by its ARN — renders none, so its record carries the members the
    /// request carried alone.
    #[test]
    fn a_call_that_runs_no_statement_renders_none() {
        for operation in [
            "GetKeyspace",
            "GetTable",
            "GetTableAutoScalingSettings",
            "GetType",
            "ListKeyspaces",
            "ListTables",
            "ListTypes",
            "ListTagsForResource",
            "TagResource",
            "UntagResource",
        ] {
            let actual = statement_for(operation, &json!({"keyspaceName": "shop"}));
            assert!(
                actual.is_none(),
                "case {operation:?}: expected no statement, got {actual:?}"
            );
        }
    }

    /// RULE: a call is recorded under the CQL statement the control plane RUNS for it, and a
    /// call that runs none keeps the operation's own modelled name. Which statement a TAG change
    /// ran is the addressed resource's fact, so it is read off the request the call was
    /// dispatched with: the `ALTER` of that resource's own kind.
    ///
    /// The rows span every operation of this service — each class of statement over each kind
    /// of resource, the calls that run no statement, and each FORM an Amazon Keyspaces ARN
    /// takes, with the forms that name no resource of this service beside them.
    #[test]
    fn a_call_is_named_after_the_statement_it_ran() {
        // Every row is driven through the naming the recorder itself uses, which is the one
        // handed the parameters; the operations below that are not tag calls are named the
        // same way whatever they were dispatched with.
        let dispatched = json!({"keyspaceName": "shop"});
        let rows: [(&str, &str); 17] = [
            ("CreateKeyspace", "CreateKeyspace"),
            ("UpdateKeyspace", "AlterKeyspace"),
            ("DeleteKeyspace", "DropKeyspace"),
            ("CreateTable", "CreateTable"),
            ("UpdateTable", "AlterTable"),
            ("DeleteTable", "DropTable"),
            ("RestoreTable", "RestoreTable"),
            ("CreateType", "CreateUdt"),
            ("DeleteType", "DropUdt"),
            // The reads, which run no statement of their own, keep their own name.
            ("GetKeyspace", "GetKeyspace"),
            ("GetTable", "GetTable"),
            ("GetTableAutoScalingSettings", "GetTableAutoScalingSettings"),
            ("GetType", "GetType"),
            ("ListKeyspaces", "ListKeyspaces"),
            ("ListTables", "ListTables"),
            ("ListTypes", "ListTypes"),
            ("ListTagsForResource", "ListTagsForResource"),
        ];
        for (operation, expected) in rows {
            let actual = recorded_event_name_of(operation, &dispatched);
            assert_eq!(
                actual, expected,
                "case {operation:?}: expected the record to name the call {expected:?}, got \
                 {actual:?}"
            );
            let without_parameters = recorded_event_name(operation);
            assert_eq!(
                without_parameters, expected,
                "case {operation:?}: expected the same name for a call dispatched with \
                 nothing, got {without_parameters:?}"
            );
        }

        let keyspace_arn = crate::state::keyspace_arn("us-west-2", "shop");
        let table_arn = crate::state::table_arn("us-west-2", "shop", "orders");
        let stream_arn = format!("{table_arn}/stream/2026-01-01T00:00:00.000");
        let tag_rows: Vec<(&str, &str, Value, &str)> = vec![
            (
                "a keyspace tagged, which is altered by ALTER KEYSPACE",
                "TagResource",
                json!({"resourceArn": keyspace_arn}),
                "AlterKeyspace",
            ),
            (
                "a table untagged, which is altered by ALTER TABLE",
                "UntagResource",
                json!({"resourceArn": table_arn}),
                "AlterTable",
            ),
            (
                "a table's CDC stream tagged, which alters that table",
                "TagResource",
                json!({"resourceArn": stream_arn}),
                "AlterTable",
            ),
            (
                "an ARN of no Amazon Keyspaces resource form, which altered nothing",
                "TagResource",
                json!({"resourceArn": "arn:aws:cassandra:us-west-2:000000000000:/nothing"}),
                "TagResource",
            ),
            (
                "a tag call carrying no ARN at all",
                "UntagResource",
                json!({}),
                "UntagResource",
            ),
        ];
        for (case, operation, parameters, expected) in tag_rows {
            let actual = recorded_event_name_of(operation, &parameters);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the record to name the call {expected:?}, got {actual:?}"
            );
        }
    }

    /// One row of the identifier table below: the case, the operation, the document its record
    /// carries, and the `(member, value)` pairs that record must state.
    type IdentifierRow = (
        &'static str,
        &'static str,
        Value,
        Vec<(&'static str, &'static str)>,
    );

    /// RULE: a record of a call that addresses its resource by ARN states the identifiers the
    /// statement it was recorded as named — the keyspace, and the table when the ARN names one
    /// — resolved from that ARN; every other call states none here, carrying its own.
    ///
    /// The rows span each FORM an Amazon Keyspaces ARN takes (a keyspace, a table, a table's
    /// CDC stream), both tag operations, the calls that carry their identifiers themselves, and
    /// every way an ARN can name no resource of this service.
    #[test]
    fn a_call_addressing_an_arn_states_the_identifiers_its_statement_named() {
        let keyspace_arn = crate::state::keyspace_arn("us-west-2", "shop");
        let table_arn = crate::state::table_arn("us-west-2", "shop", "orders");
        let stream_arn = format!("{table_arn}/stream/2026-01-01T00:00:00.000");

        let rows: Vec<IdentifierRow> = vec![
            (
                "a keyspace tagged",
                "TagResource",
                json!({"resourceArn": keyspace_arn, "tags": [{"key": "k", "value": "v"}]}),
                vec![("keyspaceName", "shop")],
            ),
            (
                "a table untagged",
                "UntagResource",
                json!({"resourceArn": table_arn, "tags": [{"key": "k", "value": "v"}]}),
                vec![("keyspaceName", "shop"), ("tableName", "orders")],
            ),
            (
                "a stream tagged, which names the table it follows",
                "TagResource",
                json!({"resourceArn": stream_arn}),
                vec![("keyspaceName", "shop"), ("tableName", "orders")],
            ),
            (
                "a read of a resource's tags, which runs no statement",
                "ListTagsForResource",
                json!({"resourceArn": table_arn}),
                Vec::new(),
            ),
            (
                "a call carrying its own identifiers",
                "CreateTable",
                json!({"keyspaceName": "shop", "tableName": "orders"}),
                Vec::new(),
            ),
            (
                "an ARN of no Amazon Keyspaces resource form",
                "TagResource",
                json!({"resourceArn": "arn:aws:cassandra:us-west-2:000000000000:/nothing"}),
                Vec::new(),
            ),
            (
                "a call carrying no ARN at all",
                "TagResource",
                json!({"tags": [{"key": "k", "value": "v"}]}),
                Vec::new(),
            ),
        ];

        for (case, operation, parameters, expected) in rows {
            let actual = addressed_identifiers(operation, &parameters);
            let stated: Vec<(&str, &str)> = actual
                .iter()
                .map(|(member, value)| (*member, value.as_str()))
                .collect();
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the record to state {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a refused STATEMENT is recorded under the Cassandra error class it failed with —
    /// the existence clash on a create, the configuration error of a statement the schema
    /// cannot take as it stands, the invalid statement, the server's own failure — while a
    /// refused READ, which ran no statement, and a fault no class covers keep the shape's own
    /// name.
    ///
    /// The rows span every fault this API models, each over an operation that creates a
    /// resource and one that changes an existing one, and over the reads that run no statement
    /// — the two things the class depends on beside the fault itself.
    #[test]
    fn a_refusal_is_recorded_under_the_cassandra_class_of_its_statement() {
        let rows: [(&str, &str, &str); 14] = [
            // A create that found the name taken is the existence clash; the same shape
            // answered elsewhere reports a change already under way.
            ("CreateKeyspace", "ConflictException", ALREADY_EXISTS),
            ("CreateTable", "ConflictException", ALREADY_EXISTS),
            ("CreateType", "ConflictException", ALREADY_EXISTS),
            ("RestoreTable", "ConflictException", ALREADY_EXISTS),
            ("DeleteKeyspace", "ConflictException", CONFIG_ERROR),
            ("UpdateTable", "ConflictException", CONFIG_ERROR),
            // A keyspace, table or type the statement names and the account does not hold.
            ("UpdateKeyspace", "ResourceNotFoundException", CONFIG_ERROR),
            ("DeleteType", "ResourceNotFoundException", CONFIG_ERROR),
            ("TagResource", "ResourceNotFoundException", CONFIG_ERROR),
            // A statement this schema will not take, and one that would cross a limit.
            ("CreateTable", "ValidationException", INVALID),
            ("CreateKeyspace", "ServiceQuotaExceededException", INVALID),
            ("UpdateTable", "InternalServerException", SERVER_ERROR),
            // A READ ran no statement, so its refusal is no CQL failure and keeps the fault
            // shape the caller was answered with.
            (
                "GetKeyspace",
                "ResourceNotFoundException",
                "ResourceNotFoundException",
            ),
            // A fault no Cassandra class covers keeps its own name: the denial every service
            // records under CloudTrail's own code
            // ([`super::management_events::RECORDED_ACCESS_DENIED_CODE`]).
            ("DeleteTable", "AccessDeniedException", "AccessDeniedException"),
        ];
        for (operation, shape_name, expected) in rows {
            let actual = recorded_error_code(operation, shape_name);
            assert_eq!(
                actual, expected,
                "case {operation:?}/{shape_name:?}: expected errorCode {expected:?}, got \
                 {actual:?}"
            );
        }
    }

    /// RULE: an identifier is double-quoted and a value single-quoted, each with an embedded
    /// quote doubled, so a name carrying one cannot end the identifier it names.
    #[test]
    fn a_quote_inside_a_name_is_doubled() {
        let statement = statement_for(
            "CreateType",
            &json!({
                "keyspaceName": "shop",
                "typeName": "odd",
                "fieldDefinitions": [{"name": "we\"ird", "type": "text"}],
            }),
        );
        assert_eq!(
            statement.as_deref(),
            Some("CREATE TYPE \"shop\".odd(\"we\"\"ird\" text)"),
            "expected the embedded quote doubled, got {statement:?}"
        );
        let tagged = statement_for(
            "CreateKeyspace",
            &json!({
                "keyspaceName": "k",
                "tags": [{"key": "it's", "value": "fine"}],
            }),
        );
        assert_eq!(
            tagged.as_deref(),
            Some(
                "CREATE KEYSPACE \"k\" WITH REPLICATION = {'class': 'SingleRegionStrategy'} \
                 AND TAGS = {'it''s':'fine'}"
            ),
            "expected the embedded apostrophe doubled, got {tagged:?}"
        );
    }

    /// RULE: a call that REPORTS what the account holds runs a `SELECT` over this service's own
    /// published catalog, restricted to the rows the request addressed, and a call that changes
    /// what the account holds runs none.
    ///
    /// The rows span what the rule generalises over: each catalog view a read answers from, a
    /// read of one resource against an enumeration of many, the two forms a read addresses its
    /// resource in (by name and by ARN, including one table's stream), an ARN naming no resource
    /// of this service, and a call that runs a data-definition statement instead.
    #[test]
    fn a_read_runs_a_select_over_the_published_catalog() {
        let table_arn = crate::state::table_arn("us-west-2", "shop", "orders");
        let rows: Vec<(&str, &str, Value, Option<&str>)> = vec![
            (
                "a read of one keyspace",
                "GetKeyspace",
                json!({"keyspaceName": "shop"}),
                Some(
                    "SELECT * FROM \"system_schema_mcs\".\"keyspaces\" \
                     WHERE \"keyspace_name\" = 'shop'",
                ),
            ),
            (
                "an enumeration of every keyspace",
                "ListKeyspaces",
                json!({}),
                Some("SELECT * FROM \"system_schema_mcs\".\"keyspaces\""),
            ),
            (
                "a read of one type",
                "GetType",
                json!({"keyspaceName": "shop", "typeName": "address"}),
                Some(
                    "SELECT * FROM \"system_schema_mcs\".\"types\" \
                     WHERE \"keyspace_name\" = 'shop' AND \"type_name\" = 'address'",
                ),
            ),
            (
                "a read of one table's auto scaling settings",
                "GetTableAutoScalingSettings",
                json!({"keyspaceName": "shop", "tableName": "orders"}),
                Some(
                    "SELECT * FROM \"system_schema_mcs\".\"autoscaling\" \
                     WHERE \"keyspace_name\" = 'shop' AND \"table_name\" = 'orders'",
                ),
            ),
            (
                "the tags of a table, addressed by its ARN",
                "ListTagsForResource",
                json!({"resourceArn": table_arn}),
                Some(
                    "SELECT * FROM \"system_schema_mcs\".\"tags\" \
                     WHERE \"keyspace_name\" = 'shop' AND \"table_name\" = 'orders'",
                ),
            ),
            (
                "the tags of one table's stream, addressed by the stream's ARN",
                "ListTagsForResource",
                json!({"resourceArn": format!("{table_arn}/stream/2026-01-01T00:00:00.000")}),
                Some(
                    "SELECT * FROM \"system_schema_mcs\".\"tags\" \
                     WHERE \"keyspace_name\" = 'shop' AND \"table_name\" = 'orders'",
                ),
            ),
            (
                "an ARN naming no resource of this service",
                "ListTagsForResource",
                json!({"resourceArn": "arn:aws:s3:::a-bucket"}),
                Some("SELECT * FROM \"system_schema_mcs\".\"tags\""),
            ),
            (
                "a create, which runs a data-definition statement",
                "CreateKeyspace",
                json!({"keyspaceName": "shop"}),
                None,
            ),
            (
                "a tag attached, which runs no statement of its own",
                "TagResource",
                json!({"resourceArn": table_arn}),
                None,
            ),
        ];
        for (case, operation, parameters, expected) in rows {
            let actual = select_statement(operation, &parameters);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
        // Every view a read answers from is a table of the catalog this service publishes, and
        // every operation that reads one keeps its own name — the name [`select_of`] looks the
        // view up by ([`super::data_events`]).
        for (operation, view) in CATALOG_VIEWS {
            assert!(
                crate::state::SYSTEM_SCHEMA_MCS_TABLES.contains(view),
                "case {operation:?}: the view {view:?} must be one this service publishes, which \
                 holds {:?}",
                crate::state::SYSTEM_SCHEMA_MCS_TABLES
            );
            assert_eq!(
                recorded_event_name(operation),
                *operation,
                "case {operation:?}: a call that reads a catalog view keeps its own name"
            );
        }
    }
}
