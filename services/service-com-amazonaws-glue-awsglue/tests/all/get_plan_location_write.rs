// SPDX-License-Identifier: CC0-1.0

//! `GetPlan`: the write a plan whose destination is a `Location` rather than a target table
//! generates.
//!
//! RULE: a generated Glue script carries one annotated frame per step its DESTINATION calls
//! for — the mapped fields are selected and their types resolved against a catalog TABLE's
//! stored schema, which a frame written to a table has to match, while a `Location` holds no
//! schema of its own, so the frame the mapping produced is the frame that is written and the
//! write stands directly on it. The write names the location's own parameters as the
//! writer's arguments: the connection type the addressing member names, the location's other
//! arguments as the connection options it is handed, and the format it is written in — the
//! `format` argument of the location, or, for a file target that names none, the format the
//! service's own codegen writes files in — as the writer's own `format` argument. A location
//! reached through a driver is written through that driver, which is named a format only
//! where the location itself states one.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: which member of `Location`
//! addresses the destination (`S3`, `Jdbc`, `DynamoDB`), how many arguments it carries,
//! whether it names a format and which one, how many fields the mapping maps, and which
//! language the code is asked in. The last test contrasts the same mapping sent to a catalog
//! TABLE, whose pipeline keeps the frames that conform it to the stored schema.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::get_plan::{generated, script_body};
use crate::wire::{emulator, ok};

/// The database each case stores its source table in; the catalog folds the name, which is
/// the spelling the generated script names.
const DATABASE: &str = "plan_location_db";

/// The source table each case reads.
const SOURCE_TABLE: &str = "orders";

/// One case: the `Location` the request states, the language it asks the code in, and the
/// node blocks the generated script must carry, in order.
struct Case {
    case: &'static str,
    /// `Language`, or `None` for a request asking for none.
    language: Option<&'static str>,
    /// The `Mapping` list the request carries.
    mapping: Vec<Value>,
    location: Value,
    /// Every line of the script's node blocks, annotations included, in order.
    blocks: Vec<&'static str>,
}

/// The mapping entry every single-field case maps: the stored `id` column onto itself.
fn id_entry() -> Vec<Value> {
    vec![json!({ "SourcePath": "id" })]
}

/// The cases: one per shape of location the rule covers.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a file location naming no format is written in the default one",
            language: None,
            mapping: id_entry(),
            location: json!({ "S3": [{ "Name": "path", "Value": "s3://bucket/out/" }] }),
            blocks: vec![
                "## @type: DataSource",
                "## @args: [database = \"plan_location_db\", table_name = \"orders\", \
                 transformation_ctx = \"datasource0\"]",
                "## @return: datasource0",
                "## @inputs: []",
                "datasource0 = glueContext.create_dynamic_frame.from_catalog(database = \
                 \"plan_location_db\", table_name = \"orders\", transformation_ctx = \
                 \"datasource0\")",
                "## @type: ApplyMapping",
                "## @args: [mapping = [(\"id\", \"string\", \"id\", \"string\")], \
                 transformation_ctx = \"applymapping1\"]",
                "## @return: applymapping1",
                "## @inputs: [frame = datasource0]",
                "applymapping1 = ApplyMapping.apply(frame = datasource0, mappings = \
                 [(\"id\", \"string\", \"id\", \"string\")], transformation_ctx = \
                 \"applymapping1\")",
                "## @type: DataSink",
                "## @args: [connection_type = \"s3\", connection_options = {\"path\": \
                 \"s3://bucket/out/\"}, format = \"csv\", transformation_ctx = \
                 \"datasink2\"]",
                "## @return: datasink2",
                "## @inputs: [frame = applymapping1]",
                "datasink2 = glueContext.write_dynamic_frame.from_options(frame = \
                 applymapping1, connection_type = \"s3\", connection_options = {\"path\": \
                 \"s3://bucket/out/\"}, format = \"csv\", transformation_ctx = \
                 \"datasink2\")",
            ],
        },
        Case {
            case: "a file location is written in the format it names, with its other \
                   arguments the write's connection options",
            language: Some("PYTHON"),
            mapping: vec![
                json!({ "SourcePath": "id" }),
                json!({ "SourcePath": "name", "TargetPath": "customer" }),
            ],
            location: json!({
                "S3": [
                    { "Name": "path", "Value": "s3://bucket/orc/" },
                    { "Name": "format", "Value": "orc" },
                    { "Name": "compression", "Value": "snappy" },
                ],
            }),
            blocks: vec![
                "## @type: DataSource",
                "## @args: [database = \"plan_location_db\", table_name = \"orders\", \
                 transformation_ctx = \"datasource0\"]",
                "## @return: datasource0",
                "## @inputs: []",
                "datasource0 = glueContext.create_dynamic_frame.from_catalog(database = \
                 \"plan_location_db\", table_name = \"orders\", transformation_ctx = \
                 \"datasource0\")",
                "## @type: ApplyMapping",
                "## @args: [mapping = [(\"id\", \"string\", \"id\", \"string\"), (\"name\", \
                 \"string\", \"customer\", \"string\")], transformation_ctx = \
                 \"applymapping1\"]",
                "## @return: applymapping1",
                "## @inputs: [frame = datasource0]",
                "applymapping1 = ApplyMapping.apply(frame = datasource0, mappings = \
                 [(\"id\", \"string\", \"id\", \"string\"), (\"name\", \"string\", \
                 \"customer\", \
                 \"string\")], transformation_ctx = \"applymapping1\")",
                "## @type: DataSink",
                "## @args: [connection_type = \"s3\", connection_options = {\"path\": \
                 \"s3://bucket/orc/\", \"compression\": \"snappy\"}, format = \"orc\", \
                 transformation_ctx = \"datasink2\"]",
                "## @return: datasink2",
                "## @inputs: [frame = applymapping1]",
                "datasink2 = glueContext.write_dynamic_frame.from_options(frame = \
                 applymapping1, connection_type = \"s3\", connection_options = {\"path\": \
                 \"s3://bucket/orc/\", \"compression\": \"snappy\"}, format = \"orc\", \
                 transformation_ctx = \"datasink2\")",
            ],
        },
        Case {
            case: "a JDBC location is written through its driver and names no format",
            language: None,
            mapping: id_entry(),
            location: json!({
                "Jdbc": [
                    { "Name": "connectionName", "Value": "warehouse" },
                    { "Name": "dbtable", "Value": "public.orders" },
                ],
            }),
            blocks: vec![
                "## @type: DataSource",
                "## @args: [database = \"plan_location_db\", table_name = \"orders\", \
                 transformation_ctx = \"datasource0\"]",
                "## @return: datasource0",
                "## @inputs: []",
                "datasource0 = glueContext.create_dynamic_frame.from_catalog(database = \
                 \"plan_location_db\", table_name = \"orders\", transformation_ctx = \
                 \"datasource0\")",
                "## @type: ApplyMapping",
                "## @args: [mapping = [(\"id\", \"string\", \"id\", \"string\")], \
                 transformation_ctx = \"applymapping1\"]",
                "## @return: applymapping1",
                "## @inputs: [frame = datasource0]",
                "applymapping1 = ApplyMapping.apply(frame = datasource0, mappings = \
                 [(\"id\", \"string\", \"id\", \"string\")], transformation_ctx = \
                 \"applymapping1\")",
                "## @type: DataSink",
                "## @args: [connection_type = \"jdbc\", connection_options = \
                 {\"connectionName\": \"warehouse\", \"dbtable\": \"public.orders\"}, \
                 transformation_ctx = \"datasink2\"]",
                "## @return: datasink2",
                "## @inputs: [frame = applymapping1]",
                "datasink2 = glueContext.write_dynamic_frame.from_options(frame = \
                 applymapping1, connection_type = \"jdbc\", connection_options = \
                 {\"connectionName\": \"warehouse\", \"dbtable\": \"public.orders\"}, \
                 transformation_ctx = \"datasink2\")",
            ],
        },
        Case {
            case: "a JDBC location that states a format is written in it too",
            language: None,
            mapping: id_entry(),
            location: json!({
                "Jdbc": [
                    { "Name": "connectionName", "Value": "warehouse" },
                    { "Name": "format", "Value": "avro" },
                ],
            }),
            blocks: vec![
                "## @type: DataSource",
                "## @args: [database = \"plan_location_db\", table_name = \"orders\", \
                 transformation_ctx = \"datasource0\"]",
                "## @return: datasource0",
                "## @inputs: []",
                "datasource0 = glueContext.create_dynamic_frame.from_catalog(database = \
                 \"plan_location_db\", table_name = \"orders\", transformation_ctx = \
                 \"datasource0\")",
                "## @type: ApplyMapping",
                "## @args: [mapping = [(\"id\", \"string\", \"id\", \"string\")], \
                 transformation_ctx = \"applymapping1\"]",
                "## @return: applymapping1",
                "## @inputs: [frame = datasource0]",
                "applymapping1 = ApplyMapping.apply(frame = datasource0, mappings = \
                 [(\"id\", \"string\", \"id\", \"string\")], transformation_ctx = \
                 \"applymapping1\")",
                "## @type: DataSink",
                "## @args: [connection_type = \"jdbc\", connection_options = \
                 {\"connectionName\": \"warehouse\"}, format = \"avro\", \
                 transformation_ctx = \"datasink2\"]",
                "## @return: datasink2",
                "## @inputs: [frame = applymapping1]",
                "datasink2 = glueContext.write_dynamic_frame.from_options(frame = \
                 applymapping1, connection_type = \"jdbc\", connection_options = \
                 {\"connectionName\": \"warehouse\"}, format = \"avro\", \
                 transformation_ctx = \"datasink2\")",
            ],
        },
        Case {
            case: "a DynamoDB location is written through its driver and names no format",
            language: None,
            mapping: id_entry(),
            location: json!({
                "DynamoDB": [{ "Name": "dynamodb.output.tableName", "Value": "orders_out" }],
            }),
            blocks: vec![
                "## @type: DataSource",
                "## @args: [database = \"plan_location_db\", table_name = \"orders\", \
                 transformation_ctx = \"datasource0\"]",
                "## @return: datasource0",
                "## @inputs: []",
                "datasource0 = glueContext.create_dynamic_frame.from_catalog(database = \
                 \"plan_location_db\", table_name = \"orders\", transformation_ctx = \
                 \"datasource0\")",
                "## @type: ApplyMapping",
                "## @args: [mapping = [(\"id\", \"string\", \"id\", \"string\")], \
                 transformation_ctx = \"applymapping1\"]",
                "## @return: applymapping1",
                "## @inputs: [frame = datasource0]",
                "applymapping1 = ApplyMapping.apply(frame = datasource0, mappings = \
                 [(\"id\", \"string\", \"id\", \"string\")], transformation_ctx = \
                 \"applymapping1\")",
                "## @type: DataSink",
                "## @args: [connection_type = \"dynamodb\", connection_options = \
                 {\"dynamodb.output.tableName\": \"orders_out\"}, transformation_ctx = \
                 \"datasink2\"]",
                "## @return: datasink2",
                "## @inputs: [frame = applymapping1]",
                "datasink2 = glueContext.write_dynamic_frame.from_options(frame = \
                 applymapping1, connection_type = \"dynamodb\", connection_options = \
                 {\"dynamodb.output.tableName\": \"orders_out\"}, transformation_ctx = \
                 \"datasink2\")",
            ],
        },
        Case {
            case: "the Scala code writes the same three frames through the formatted sink",
            language: Some("SCALA"),
            mapping: id_entry(),
            location: json!({
                "S3": [
                    { "Name": "path", "Value": "s3://bucket/out/" },
                    { "Name": "format", "Value": "parquet" },
                ],
            }),
            blocks: vec![
                "// @type: DataSource",
                "// @args: [database = \"plan_location_db\", table_name = \"orders\", \
                 transformation_ctx = \"datasource0\"]",
                "// @return: datasource0",
                "// @inputs: []",
                "val datasource0 = glueContext.getCatalogSource(database = \
                 \"plan_location_db\", tableName = \"orders\", redshiftTmpDir = \"\", \
                 transformationContext = \"datasource0\").getDynamicFrame()",
                "// @type: ApplyMapping",
                "// @args: [mapping = [(\"id\", \"string\", \"id\", \"string\")], \
                 transformation_ctx = \"applymapping1\"]",
                "// @return: applymapping1",
                "// @inputs: [frame = datasource0]",
                "val applymapping1 = datasource0.applyMapping(mappings = Seq((\"id\", \
                 \"string\", \"id\", \"string\")), caseSensitive = false, transformationContext = \
                 \"applymapping1\")",
                "// @type: DataSink",
                "// @args: [connection_type = \"s3\", connection_options = {\"path\": \
                 \"s3://bucket/out/\"}, format = \"parquet\", transformation_ctx = \
                 \"datasink2\"]",
                "// @return: datasink2",
                "// @inputs: [frame = applymapping1]",
                "val datasink2 = glueContext.getSinkWithFormat(connectionType = \"s3\", \
                 options = JsonOptions(\"\"\"{\"path\": \"s3://bucket/out/\"}\"\"\"), \
                 format = \"parquet\", transformationContext = \
                 \"datasink2\").writeDynamicFrame(applymapping1)",
            ],
        },
    ]
}

/// Store the database and the source table every case reads.
async fn given_source(router: &MultiServiceRouter) {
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
                "Name": SOURCE_TABLE,
                "StorageDescriptor": {
                    "Location": "s3://bucket/orders/",
                    "Columns": [
                        { "Name": "id", "Type": "int" },
                        { "Name": "name", "Type": "string" },
                    ],
                },
            },
        }),
    )
    .await;
}

/// Every case's generated script writes the mapped frame straight to the location it names.
#[tokio::test]
async fn a_location_is_written_from_the_mapped_frame_with_its_own_parameters() {
    for case in &cases() {
        // One store per case, so no case can see another's tables.
        let router = emulator();
        given_source(&router).await;

        let mut request = json!({
            "Source": { "DatabaseName": DATABASE, "TableName": SOURCE_TABLE },
            "Mapping": case.mapping.clone(),
            "Location": case.location.clone(),
        });
        if let Some(language) = case.language {
            request["Language"] = json!(language);
        }
        let answered = ok(&router, "GetPlan", &request).await;
        let scala = case.language == Some("SCALA");
        let script = generated(case.case, &answered, scala);
        let expected: Vec<String> = case.blocks.iter().map(|line| line.to_string()).collect();
        assert_eq!(
            script_body(&script, scala),
            expected,
            "case {case:?}: expected the node blocks {expected:?}, got the script {script:?}",
            case = case.case,
        );
    }
}

/// The format the service's own codegen writes a FILE target in when the plan states no
/// other, which is the one value every file location naming no `format` argument resolves
/// to. Not the emulator's pick: it is the format the recorded plan of such a location is
/// written in.
const DEFAULT_FILE_FORMAT: &str = "csv";

/// One row of the format rule: the `Location` the request states, and the `format` argument
/// the generated write carries for it — the location's own format where it names one, the
/// codegen's own where a FILE location names none, and no format argument at all for a
/// location reached through a driver.
struct FormatRow {
    case: &'static str,
    /// `Language`, or `None` for a request asking for none.
    language: Option<&'static str>,
    location: Value,
    /// The value of the write's `format` argument, or `None` where the write carries none.
    format: Option<&'static str>,
}

/// The rows: a file location with no format, with the default's own value stated, and with
/// another format; a driver-reached location with and without one; in both languages.
fn format_rows() -> Vec<FormatRow> {
    vec![
        FormatRow {
            case: "a file location naming no format is written in the codegen's own",
            language: None,
            location: json!({ "S3": [{ "Name": "path", "Value": "s3://bucket/out/" }] }),
            format: Some(DEFAULT_FILE_FORMAT),
        },
        FormatRow {
            case: "the same file location asked for as Scala code",
            language: Some("SCALA"),
            location: json!({ "S3": [{ "Name": "path", "Value": "s3://bucket/out/" }] }),
            format: Some(DEFAULT_FILE_FORMAT),
        },
        FormatRow {
            case: "a file location carrying other options and no format",
            language: Some("PYTHON"),
            location: json!({
                "S3": [
                    { "Name": "path", "Value": "s3://bucket/out/" },
                    { "Name": "compression", "Value": "gzip" },
                ],
            }),
            format: Some(DEFAULT_FILE_FORMAT),
        },
        FormatRow {
            case: "a file location naming a format of its own is written in that one",
            language: None,
            location: json!({
                "S3": [
                    { "Name": "path", "Value": "s3://bucket/out/" },
                    { "Name": "format", "Value": "parquet" },
                ],
            }),
            format: Some("parquet"),
        },
        FormatRow {
            case: "a file location naming a format the codegen does not default to",
            language: None,
            location: json!({
                "S3": [
                    { "Name": "path", "Value": "s3://bucket/out/" },
                    { "Name": "format", "Value": "json" },
                ],
            }),
            format: Some("json"),
        },
        FormatRow {
            case: "a driver-reached location naming no format carries none",
            language: None,
            location: json!({ "Jdbc": [{ "Name": "connectionName", "Value": "warehouse" }] }),
            format: None,
        },
        FormatRow {
            case: "a driver-reached location naming one carries that one",
            language: Some("SCALA"),
            location: json!({
                "Jdbc": [
                    { "Name": "connectionName", "Value": "warehouse" },
                    { "Name": "format", "Value": "avro" },
                ],
            }),
            format: Some("avro"),
        },
        FormatRow {
            case: "a DynamoDB location naming no format carries none",
            language: None,
            location: json!({
                "DynamoDB": [{ "Name": "dynamodb.output.tableName", "Value": "orders_out" }],
            }),
            format: None,
        },
    ]
}

/// The `format` arguments of a script's write, as its annotation and its statement spell
/// them: one entry per `format = <value>` the script's sink lines carry.
fn written_formats(script: &str, scala: bool) -> Vec<String> {
    script_body(script, scala)
        .into_iter()
        .filter(|line| line.contains("datasink"))
        .filter_map(|line| {
            line.split_once("format = \"").map(|(_, rest)| {
                rest.split_once('"')
                    .map_or_else(|| rest.to_string(), |(value, _)| value.to_string())
            })
        })
        .collect()
}

/// The write of a location names the format the plan states, and a file location that states
/// none is written in the format the codegen itself writes files in — on both the node's
/// annotation and its statement, so the two cannot disagree.
#[tokio::test]
async fn a_file_location_that_names_no_format_is_written_in_the_codegens_own() {
    for row in &format_rows() {
        // One store per row, so no row can see another's tables.
        let router = emulator();
        given_source(&router).await;

        let mut request = json!({
            "Source": { "DatabaseName": DATABASE, "TableName": SOURCE_TABLE },
            "Mapping": id_entry(),
            "Location": row.location.clone(),
        });
        if let Some(language) = row.language {
            request["Language"] = json!(language);
        }
        let answered = ok(&router, "GetPlan", &request).await;
        let scala = row.language == Some("SCALA");
        let script = generated(row.case, &answered, scala);
        let written = written_formats(&script, scala);
        // The annotation and the statement of the one sink node, each naming the format.
        let expected: Vec<String> = row
            .format
            .map(|format| vec![format.to_string(), format.to_string()])
            .unwrap_or_default();
        assert_eq!(
            written, expected,
            "case {case:?}: expected the write's format arguments {expected:?}, got {written:?} \
             in the script {script:?}",
            case = row.case,
        );
    }
}

/// The same mapping sent to a catalog TABLE keeps the frames that conform the mapped data to
/// the stored schema, which is what a location has none of: the contrast the rule turns on.
#[tokio::test]
async fn a_catalog_target_still_conforms_the_mapped_frame_to_its_stored_schema() {
    let router = emulator();
    given_source(&router).await;
    ok(
        &router,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": "orders_copy",
                "StorageDescriptor": { "Columns": [{ "Name": "id", "Type": "bigint" }] },
            },
        }),
    )
    .await;

    let answered = ok(
        &router,
        "GetPlan",
        &json!({
            "Source": { "DatabaseName": DATABASE, "TableName": SOURCE_TABLE },
            "Sinks": [{ "DatabaseName": DATABASE, "TableName": "orders_copy" }],
            "Mapping": id_entry(),
        }),
    )
    .await;
    let script = generated("a catalog target", &answered, false);
    let annotated: Vec<String> = script
        .lines()
        .filter_map(|line| line.strip_prefix("## @type: "))
        .map(str::to_string)
        .collect();
    let expected = [
        "DataSource",
        "ApplyMapping",
        "SelectFields",
        "ResolveChoice",
        "DataSink",
    ];
    assert_eq!(
        annotated, expected,
        "case {case:?}: expected the node types {expected:?}, got the script {script:?}",
        case = "a catalog target",
    );
    assert!(
        script.contains(
            "datasink4 = glueContext.write_dynamic_frame.from_catalog(frame = resolvechoice3, \
             database = \"plan_location_db\", table_name = \"orders_copy\", \
             transformation_ctx = \"datasink4\")"
        ),
        "case {case:?}: expected the catalog write to stand on the resolved frame, got \
         {script:?}",
        case = "a catalog target",
    );
}
