// SPDX-License-Identifier: CC0-1.0

//! What a flow CATALOGS: the Data Catalog tables a run of a flow carrying
//! `metadataCatalogConfig.glueDataCatalog` registers its output in, and the rule a definition
//! asking for that cataloging has to satisfy.
//!
//! Cataloging is a property of the DEFINITION and of the RUN, so both halves live here:
//!
//! * a definition that names a Data Catalog configuration is only storable when every Amazon S3
//!   destination it writes to carries the SCHEMA VERSION in its own path — the catalog holds one
//!   table per version of the flow's data schema, so a path that does not separate the versions
//!   leaves such a table no location to stand at, and a path that separates the RUNS above the
//!   versions would stand every version's data inside one run's folder
//!   ([`uncatalogable_destination_path`]);
//! * a run of such a flow registers what it just wrote: the table of the schema version it ran
//!   under, the table that always stands for the newest version, and — for a definition whose
//!   path separates the runs — the table of this one run ([`register_run_output`]).
//!
//! Nothing here keeps a copy of the catalog. The tables are created in the Amazon Web Services
//! Glue Data Catalog through that service's own entry point, over the framework's in-process
//! callback ([`::smithy_server_runtime::EmbeddedEmulator::http_connector`]) and signed with the
//! credential the framework hands this service through the tree's one in-process signer
//! (`service_common::in_process_sigv4`) — exactly as a run hands records to the service that
//! owns a Customer Profiles domain ([`super::profiles_destination`]). The catalog is another
//! service's store, so a table a run reports as registered is one that service answers for; a
//! registration the catalog refused is reported AS refused on the run, and it never turns a
//! transfer that happened into a run that failed.

use std::time::SystemTime;

use ::aws_smithy_runtime_api::client::http::HttpConnector;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::EmbeddedEmulator;

use crate::ops::types::{
    DestinationFlowConfig, GlueDataCatalogConfig, MetadataCatalogConfig, MetadataCatalogDetail,
    RegistrationOutput, S3DestinationProperties, Task,
};

/// The path elements a destination's `pathPrefixHierarchy` names
/// (`smithy_query(query="doc", shape="PrefixConfig", member="pathPrefixHierarchy")` names
/// exactly these two): the version of the flow's data schema, and the identifier AppFlow
/// assigned the run that wrote the file.
pub const PATH_PREFIX_SCHEMA_VERSION: &str = "SCHEMA_VERSION";
pub const PATH_PREFIX_EXECUTION_ID: &str = "EXECUTION_ID";

/// Why a definition asking for Data Catalog registration names a destination path no
/// registration can stand on, as the reason the refusal's envelope carries
/// ([`super::request_failed`]).
///
/// Fixed text with no variable part: both sentences are about the two path elements themselves
/// and name nothing from the request.
pub const SCHEMA_VERSION_MISSING_FROM_PATH: &str =
    "SCHEMA_VERSION must be selected if Glue Data Catalog config is present: SCHEMA_VERSION must \
     be present in the pathPrefixHierarchy";
pub const SCHEMA_VERSION_AFTER_EXECUTION_ID: &str =
    "SCHEMA_VERSION should come before EXECUTION_ID in the pathPrefixHierarchy";

/// The catalog a registration is made in, as `CatalogType` names it
/// (`smithy_query(query="shape", shape="CatalogType")` declares exactly one value).
pub const CATALOG_TYPE_GLUE: &str = "GLUE";

/// The status a registration attempt reports (`RegistrationOutput$status` is an
/// `ExecutionStatus`: `smithy_query(query="shape", shape="ExecutionStatus")`).
const REGISTRATION_SUCCESSFUL: &str = "Successful";
const REGISTRATION_FAILED: &str = "Error";

/// What a registration the catalog would not make has to say for itself
/// (`RegistrationOutput$message`: "Explains the status of the registration attempt from Amazon
/// AppFlow. If the attempt fails, the message explains why"): the role of the endpoint that
/// refused it, for the same reason every other sentence a run carries names no caller text.
const CATALOG_REFUSED_REGISTRATION: &str =
    "The Glue Data Catalog did not register the metadata table for this flow run.";

/// How many resources one table registration created or updated
/// (`RegistrationOutput$result`: "Indicates the number of resources that Amazon AppFlow created
/// or updated"): one table.
const ONE_RESOURCE: &str = "1";

/// The signing name the Data Catalog serves under, which is also its endpoint prefix
/// (`smithy_query(query="service_info")` of the Glue model: `sigv4Name` and
/// `awsService.endpointPrefix` are both `glue`).
const CATALOG_SIGNING_NAME: &str = "glue";

/// The service shape the catalog's `awsJson1_1` protocol addresses an operation under, with the
/// two operations one registration makes (`AWSGlue`/`CreateTable` and `AWSGlue`/`UpdateTable` of
/// that same model).
const CATALOG_CREATE_TABLE_TARGET: &str = "AWSGlue.CreateTable";
const CATALOG_UPDATE_TABLE_TARGET: &str = "AWSGlue.UpdateTable";

/// How long the WHOLE registration leg of one run is given to answer — every table of every
/// destination it registers, together.
///
/// CHOSEN, not documented. It is ONE allowance over the leg rather than one per call, because
/// what a client waits for is the RUN: a run reports its terminal `executionStatus` only once
/// the registration leg is over, so a per-call allowance would multiply by the tables a
/// definition registers and leave the run non-terminal for as long as that product — which is a
/// run no client can tell from one still going. Every call is made in this process, so what the
/// allowance stands for is a catalog that does not answer at all rather than one that is slow,
/// and it sits far above what an in-process call takes. A registration it elapses on is reported
/// AS a registration the catalog did not make ([`CATALOG_REFUSED_REGISTRATION`]), which is what
/// keeps a run whose catalog cannot be reached from standing in a non-terminal status: the run
/// is still the transfer it performed.
const CATALOG_REGISTRATION_BUDGET: ::std::time::Duration = ::std::time::Duration::from_secs(5);

/// The `TableType` the catalog records for a table whose data stands in an object store rather
/// than in a store the catalog manages ("Glue will create tables with the `EXTERNAL_TABLE`
/// type", `smithy_query(query="shape", shape="TableInput")`, member `TableType`).
const EXTERNAL_TABLE: &str = "EXTERNAL_TABLE";

/// The table property the format of the objects at a table's location is recorded in, which is
/// what a reader of the table resolves that format from.
const CLASSIFICATION_PROPERTY: &str = "classification";

/// The column type the catalog records for a field whose data type the flow's own `tasks`
/// declare none for.
///
/// A transferred value reaches the destination file as the text of itself unless the definition
/// says what it is, so a column nothing typed is a string column rather than one typed by
/// guessing at the data.
const DEFAULT_COLUMN_TYPE: &str = "string";

/// The task properties that declare the data type of a field, most specific first
/// (`smithy_query(query="shape", shape="OperatorPropertiesKeys")`): the type the field is
/// WRITTEN as decides the column, and `DATA_TYPE` is the one a single-typed task carries.
const DESTINATION_TYPE_PROPERTIES: [&str; 2] = ["DESTINATION_DATA_TYPE", "DATA_TYPE"];

/// The segment AppFlow's own tables carry between the caller's table prefix and the flow's name,
/// so a table this service registered stands out among the database's others.
const APPFLOW_TABLE_SEGMENT: &str = "appflow";

/// How a registration names the table of ONE schema version, and the table that always stands
/// for the newest one — the latter after the instant the flow was created, so that one table
/// keeps its name as the versions advance.
const SCHEMA_VERSION_TABLE_SEGMENT: &str = "sv";
const LATEST_TABLE_SEGMENT: &str = "latest";

/// The table properties a registration records beside the format of the data
/// ([`CLASSIFICATION_PROPERTY`]): the flow whose run registered the table, and what created it —
/// so a reader of the database can tell which of its tables Amazon AppFlow owns and which flow
/// each one belongs to (AWS AppFlow user guide, "Amazon AppFlow and the AWS Glue Data Catalog").
const FLOW_NAME_PROPERTY: &str = "appflowName";
const CREATED_BY_PROPERTY: &str = "createdBy";

/// The longest value the catalog names a table by (`NameString`, length 1..255:
/// `smithy_query(query="shape", shape="TableInput")`), so a name past it names no table there and
/// is not sent.
const MAX_TABLE_NAME: usize = 255;

/// Why a definition that asks for Data Catalog registration cannot be stored, as the reason the
/// refusal carries, or `None` when nothing about it stands in the way of a registration.
///
/// The rule is the catalog's: a flow whose `metadataCatalogConfig` names a Data Catalog registers
/// one table per version of its data schema, so every Amazon S3 destination it writes to has to
/// carry `SCHEMA_VERSION` in its `s3OutputFormatConfig.prefixConfig.pathPrefixHierarchy`, and has
/// to carry it BEFORE `EXECUTION_ID` — a path that stands the run above the version stands every
/// version's data inside one run.
///
/// A definition naming NO Data Catalog asks for no registration, and a destination that is not an
/// Amazon S3 location has no such path at all, so neither is held to the rule. Shared by the two
/// operations that store a definition (`CreateFlow`, `UpdateFlow`), so one cannot accept a flow
/// the other would refuse.
pub fn uncatalogable_destination_path(
    metadata_catalog_config: Option<&MetadataCatalogConfig>,
    destination_flow_config_list: &[DestinationFlowConfig],
) -> Option<&'static str> {
    metadata_catalog_config?.glue_data_catalog.as_ref()?;
    destination_flow_config_list
        .iter()
        .filter_map(|destination| destination.destination_connector_properties.s3.as_ref())
        .find_map(unregistrable_path)
}

/// Why the path `destination` writes under carries no registration, by the rule
/// [`uncatalogable_destination_path`] states.
fn unregistrable_path(destination: &S3DestinationProperties) -> Option<&'static str> {
    let hierarchy = path_prefix_hierarchy(destination);
    let Some(schema_version) = hierarchy
        .iter()
        .position(|element| element == PATH_PREFIX_SCHEMA_VERSION)
    else {
        return Some(SCHEMA_VERSION_MISSING_FROM_PATH);
    };
    hierarchy
        .iter()
        .position(|element| element == PATH_PREFIX_EXECUTION_ID)
        .filter(|execution_id| *execution_id < schema_version)
        .map(|_| SCHEMA_VERSION_AFTER_EXECUTION_ID)
}

/// The path elements a destination's own prefix configuration names, in the order it names them,
/// or none at all for a destination that configures no hierarchy.
pub fn path_prefix_hierarchy(destination: &S3DestinationProperties) -> &[String] {
    destination
        .s3_output_format_config
        .as_ref()
        .and_then(|config| config.prefix_config.as_ref())
        .and_then(|prefix| prefix.path_prefix_hierarchy.as_deref())
        .unwrap_or_default()
}

/// Whether the path `destination` writes under separates the RUNS, which is what gives one run a
/// table of its own in the catalog.
pub fn path_separates_runs(destination: &S3DestinationProperties) -> bool {
    path_prefix_hierarchy(destination)
        .iter()
        .any(|element| element == PATH_PREFIX_EXECUTION_ID)
}

/// The folder the files of one schema version stand in, as the destination's path hierarchy
/// names it: the Hive-compatible `name=value` form, so a reader of the table resolves the
/// version from the path it reads.
pub fn schema_version_folder(schema_version: i64) -> String {
    format!("schema_version={schema_version}")
}

/// One column of the table a run registers: the field the destination file carries, under the
/// data type the flow's own definition declares for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogColumn {
    pub name: String,
    pub data_type: String,
}

/// The columns a run's output has, as the catalog records them: the fields the destination file
/// really carries, each under the type the flow's `tasks` declare for it.
///
/// The names are the file's own columns — what the run wrote, not what the definition hoped for —
/// so a table this registers describes the data standing at its location. The TYPE is the
/// definition's: a mapping task carries the type the field is written as
/// (`DESTINATION_DATA_TYPE`, or the single `DATA_TYPE` of a task that declares one type), and a
/// field no task types is a string column.
pub fn catalog_columns(tasks: &[Task], columns: &[String]) -> Vec<CatalogColumn> {
    columns
        .iter()
        .map(|name| CatalogColumn {
            name: name.clone(),
            data_type: declared_column_type(tasks, name)
                .unwrap_or(DEFAULT_COLUMN_TYPE)
                .to_string(),
        })
        .collect()
}

/// The data type the flow's `tasks` declare for the field `column` is WRITTEN under, or `None`
/// when no task of this flow declares one.
fn declared_column_type<'tasks>(tasks: &'tasks [Task], column: &str) -> Option<&'tasks str> {
    tasks
        .iter()
        .filter(|task| task.destination_field.as_deref() == Some(column))
        .find_map(|task| {
            let properties = task.task_properties.as_ref()?;
            DESTINATION_TYPE_PROPERTIES
                .iter()
                .find_map(|key| properties.get(*key))
                .map(String::as_str)
        })
        .filter(|declared| !declared.is_empty())
}

/// One Amazon S3 location a run WROTE, as the catalog registers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogedOutput {
    /// The bucket the run wrote into.
    pub bucket: String,
    /// The path, below the bucket, the files of the flow's CURRENT schema version stand under.
    pub schema_version_prefix: String,
    /// The path, below the bucket, the files of THIS run stand under.
    pub execution_prefix: String,
    /// The format those files are written in, as the destination's `fileType` declares it.
    pub file_type: String,
    /// Whether the destination's path separates the runs ([`path_separates_runs`]), which is what
    /// gives this run a table of its own.
    pub separates_runs: bool,
}

/// What ONE run registers in the catalog its flow names: the flow it is a run of, the schema
/// version it ran under, and the output it wrote.
#[derive(Debug, Clone)]
pub struct CatalogRegistration<'run> {
    /// The Data Catalog the flow's definition names.
    pub catalog: &'run GlueDataCatalogConfig,
    pub flow_name: &'run str,
    /// When the flow was created, which is what the table standing for its newest schema version
    /// is named after, so that one table keeps its name as the versions advance.
    pub created_at: SystemTime,
    /// The version of the data schema this run transferred under.
    pub schema_version: i64,
    pub execution_id: &'run str,
    /// The columns the output carries ([`catalog_columns`]).
    pub columns: Vec<CatalogColumn>,
    /// The Amazon S3 locations the run wrote, one entry per destination.
    pub outputs: Vec<CatalogedOutput>,
}

impl CatalogRegistration<'_> {
    /// Every table this run registers, in the order AppFlow registers them: the table of the
    /// schema version it ran under, the table that stands for the newest version, and — for a
    /// destination whose path separates the runs — the table of this run.
    fn tables(&self, output: &CatalogedOutput) -> Vec<(String, String)> {
        let schema_version = format!("{SCHEMA_VERSION_TABLE_SEGMENT}{}", self.schema_version);
        let mut tables = vec![
            (
                self.table_name(&schema_version),
                output.schema_version_prefix.clone(),
            ),
            (
                self.table_name(&format!(
                    "{}_{LATEST_TABLE_SEGMENT}",
                    created_epoch(self.created_at)
                )),
                output.schema_version_prefix.clone(),
            ),
        ];
        if output.separates_runs {
            // The table of ONE run stands BELOW that run's schema version, as its location does:
            // the version the run transferred under, then the run itself.
            tables.push((
                self.table_name(&format!(
                    "{schema_version}_{}",
                    run_identifier(self.execution_id)
                )),
                output.execution_prefix.clone(),
            ));
        }
        tables
    }

    /// What the catalog names one of this flow's tables: the caller's own prefix — "Amazon
    /// AppFlow adds the prefix to the beginning of the each table name"
    /// (`smithy_query(query="doc", shape="GlueDataCatalogConfig", member="tablePrefix")`) — then
    /// this service, then the flow, then what the table stands for.
    ///
    /// The flow's name is NORMALISED to what a Hive-compatible table name carries, since that is
    /// what the catalog holds a table under and what a reader of the table queries it by
    /// ([`catalog_identifier`]).
    fn table_name(&self, stands_for: &str) -> String {
        [
            self.catalog.table_prefix.as_str(),
            APPFLOW_TABLE_SEGMENT,
            &catalog_identifier(self.flow_name),
            stands_for,
        ]
        .into_iter()
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<&str>>()
        .join("_")
    }
}

/// `value` as a table name carries it: every character a Hive-compatible identifier cannot hold —
/// the hyphens, dots, and the `!@#` a `FlowName` may carry
/// (`smithy_query(query="shape", shape="FlowName")`: `^[a-zA-Z0-9][\w!@#.-]+$`) — REPLACED by the
/// underscore such a name stands for, one for one.
///
/// Replaced rather than dropped: the name is normalised, so each segment of the caller's own name
/// stays a segment of the table's, which is how a reader finds the table of the flow it knows.
fn catalog_identifier(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

/// The run `execution_id` as the table of that one run is named after it: the identifier with its
/// HYPHENS removed, which is how AppFlow carries a run's `ExecutionId`
/// (`smithy_query(query="shape", shape="ExecutionId")`, an identifier whose hyphens group it) into
/// one table name.
fn run_identifier(execution_id: &str) -> String {
    execution_id.chars().filter(|one| *one != '-').collect()
}

/// When the flow was created, in whole seconds since the epoch — what the table standing for its
/// newest schema version is named after.
fn created_epoch(created_at: SystemTime) -> u64 {
    created_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Register what this run wrote in the Data Catalog its flow names, and report what the catalog
/// did with each table — the `metadataCatalogDetails` of the run.
///
/// One detail per table: the table of the schema version the run transferred under, the one that
/// stands for the newest version, and the one of this run for a destination whose path separates
/// the runs. A table the catalog already holds is UPDATED to what this run wrote, which is what
/// re-registering the newest-version table on every run means; a table the catalog would not take
/// at all is reported as a failed registration beside the ones it took.
///
/// Call it with NO state guard held — it awaits another service.
///
/// The calls are made over the CALLBACK rather than inside a borrowed request context, because
/// the run that registers these tables is work of this service rather than of the call that
/// started it ([`super::flow_run::perform_run`]).
pub async fn register_run_output(
    callback: &EmbeddedEmulator,
    region: &str,
    registration: &CatalogRegistration<'_>,
) -> Vec<MetadataCatalogDetail> {
    // The allowance the WHOLE leg shares, opened before the first table is registered: from here
    // the run's terminal status is at most this far away, whatever the catalog does and however
    // many tables this registration names ([`CATALOG_REGISTRATION_BUDGET`]).
    let registering_until = ::std::time::Instant::now() + CATALOG_REGISTRATION_BUDGET;
    let mut details = Vec::new();
    for output in &registration.outputs {
        for (table, prefix) in registration.tables(output) {
            let registered = register_table(
                callback,
                region,
                registration,
                &table,
                output,
                &prefix,
                registering_until,
            )
            .await
            .is_ok();
            details.push(MetadataCatalogDetail {
                catalog_type: Some(CATALOG_TYPE_GLUE.to_string()),
                table_name: Some(table),
                table_registration_output: Some(RegistrationOutput {
                    message: (!registered).then(|| CATALOG_REFUSED_REGISTRATION.to_string()),
                    result: registered.then(|| ONE_RESOURCE.to_string()),
                    status: Some(
                        if registered {
                            REGISTRATION_SUCCESSFUL
                        } else {
                            REGISTRATION_FAILED
                        }
                        .to_string(),
                    ),
                }),
                // The partitions a flow's output stands in are the folders of the path the run
                // wrote under, which the tables above already describe: nothing here registers a
                // partition of its own, so no partition registration is reported.
                partition_registration_output: None,
            });
        }
    }
    details
}

/// Create the one table `table`, or update the table the catalog already holds under that name to
/// what this run wrote. `Err` is a registration the catalog would not make.
async fn register_table(
    callback: &EmbeddedEmulator,
    region: &str,
    registration: &CatalogRegistration<'_>,
    table: &str,
    output: &CatalogedOutput,
    prefix: &str,
    registering_until: ::std::time::Instant,
) -> Result<(), ()> {
    if table.is_empty() || table.len() > MAX_TABLE_NAME {
        return Err(());
    }
    let region = ::service_common::arn::region_label(region).ok_or(())?;
    let table_input = ::serde_json::json!({
        "Name": table,
        "TableType": EXTERNAL_TABLE,
        "Parameters": {
            CLASSIFICATION_PROPERTY: output.file_type.to_lowercase(),
            // The flow whose run registered this table, under the name its own caller gave it
            // rather than the normalised one the table is named by, and the principal that
            // registered it.
            FLOW_NAME_PROPERTY: registration.flow_name,
            CREATED_BY_PROPERTY: super::APPFLOW_SERVICE_PRINCIPAL,
        },
        "StorageDescriptor": {
            "Columns": registration
                .columns
                .iter()
                .map(|column| ::serde_json::json!({
                    "Name": column.name,
                    "Type": column.data_type,
                }))
                .collect::<Vec<::serde_json::Value>>(),
            "Location": format!("s3://{}/{prefix}/", output.bucket),
        },
    });
    let payload = ::serde_json::json!({
        "DatabaseName": registration.catalog.database_name,
        "TableInput": table_input,
    });
    if catalog_call(
        callback,
        region,
        CATALOG_CREATE_TABLE_TARGET,
        &payload,
        registering_until,
    )
    .await
    .is_ok()
    {
        return Ok(());
    }
    // The catalog already holds a table under this name — which is the case on every run after
    // the first for the table that stands for the newest schema version — so the registration
    // brings that table up to what this run wrote.
    catalog_call(
        callback,
        region,
        CATALOG_UPDATE_TABLE_TARGET,
        &payload,
        registering_until,
    )
    .await
}

/// Make one call to the Data Catalog, answering whether it was served.
///
/// `registering_until` is the instant the whole leg's allowance runs out: the call is given what
/// is left of it, and a leg whose allowance is already spent makes no further call at all.
async fn catalog_call(
    callback: &EmbeddedEmulator,
    region: &str,
    target: &str,
    payload: &::serde_json::Value,
    registering_until: ::std::time::Instant,
) -> Result<(), ()> {
    let left = registering_until.saturating_duration_since(::std::time::Instant::now());
    if left.is_zero() {
        return Err(());
    }
    let host = format!("{CATALOG_SIGNING_NAME}.{region}.amazonaws.com");
    let body = ::serde_json::to_vec(payload).map_err(|_| ())?;
    let mut request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        // The media type the catalog's own protocol trait implies, read from the workspace's one
        // statement of it (`::service_common::response_media_type`).
        .header(
            "content-type",
            ::service_common::response_media_type::AWS_JSON_1_1,
        )
        .header("x-amz-target", target)
        .body(body)
        .map_err(|_| ())?;
    // The emulator verifies every request signature, so this call carries one too.
    ::service_common::in_process_sigv4::sign_callback_request(
        &mut request,
        CATALOG_SIGNING_NAME,
        region,
        callback,
    )
    .await
    .map_err(|_| ())?;
    let (parts, body) = request.into_parts();
    let request = ::aws_smithy_runtime_api::http::Request::try_from(::http::Request::from_parts(
        parts,
        SdkBody::from(::bytes::Bytes::from(body)),
    ))
    .map_err(|_| ())?;
    let connector = callback.http_connector();
    // The catalog is another service of this process, so a call that does not answer inside what
    // is left of the leg's allowance is one nothing is going to answer: the registration is
    // reported as refused rather than awaited for ever, and the run it belongs to reaches its
    // terminal status instead of standing in progress behind it.
    let answered = ::tokio::time::timeout(left, HttpConnector::call(&connector, request)).await
    .map_err(|_| ())?
    .map_err(|_| ())?;
    if (200..300).contains(&answered.status().as_u16()) {
        return Ok(());
    }
    Err(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        DestinationConnectorProperties, PrefixConfig, S3OutputFormatConfig,
    };

    /// A destination whose path hierarchy is `hierarchy`, or one that configures none at all for
    /// `None`.
    fn destination(hierarchy: Option<&[&str]>) -> DestinationFlowConfig {
        DestinationFlowConfig {
            connector_type: "S3".to_string(),
            destination_connector_properties: DestinationConnectorProperties {
                s3: Some(S3DestinationProperties {
                    bucket_name: "lake".to_string(),
                    bucket_prefix: Some("out".to_string()),
                    s3_output_format_config: hierarchy.map(|hierarchy| S3OutputFormatConfig {
                        prefix_config: Some(PrefixConfig {
                            path_prefix_hierarchy: Some(
                                hierarchy.iter().map(|element| (*element).to_string()).collect(),
                            ),
                            ..PrefixConfig::default()
                        }),
                        ..S3OutputFormatConfig::default()
                    }),
                }),
                ..DestinationConnectorProperties::default()
            },
            ..DestinationFlowConfig::default()
        }
    }

    /// A Data Catalog configuration, as a definition that asks for cataloging carries one.
    fn cataloging() -> MetadataCatalogConfig {
        MetadataCatalogConfig {
            glue_data_catalog: Some(GlueDataCatalogConfig {
                role_arn: "arn:aws:iam::000000000000:role/appflow".to_string(),
                database_name: "lakedb".to_string(),
                table_prefix: "pfx".to_string(),
            }),
        }
    }

    /// One row of the path rule's table: the case, whether the definition asks for cataloging,
    /// the path hierarchy its destination declares, and the reason a store of it is refused with.
    type PathRow = (
        &'static str,
        bool,
        Option<&'static [&'static str]>,
        Option<&'static str>,
    );

    /// RULE: a definition naming a Data Catalog is storable only when every Amazon S3 destination
    /// carries SCHEMA_VERSION in its path hierarchy, before EXECUTION_ID.
    ///
    /// The rows differ along the hierarchy the destination declares — absent, empty, each element
    /// alone, both in each order, and an unrelated element beside them — and along whether the
    /// definition asks for cataloging at all.
    #[test]
    fn a_cataloging_definition_needs_the_schema_version_above_the_run_in_its_path() {
        let rows: [PathRow; 9] = [
            ("no catalog at all", false, None, None),
            ("no catalog, no hierarchy", false, Some(&[]), None),
            (
                "cataloging with no prefix configuration",
                true,
                None,
                Some(SCHEMA_VERSION_MISSING_FROM_PATH),
            ),
            (
                "cataloging with an empty hierarchy",
                true,
                Some(&[]),
                Some(SCHEMA_VERSION_MISSING_FROM_PATH),
            ),
            (
                "cataloging with the run alone",
                true,
                Some(&[PATH_PREFIX_EXECUTION_ID]),
                Some(SCHEMA_VERSION_MISSING_FROM_PATH),
            ),
            (
                "cataloging with the schema version alone",
                true,
                Some(&[PATH_PREFIX_SCHEMA_VERSION]),
                None,
            ),
            (
                "cataloging with the schema version above the run",
                true,
                Some(&[PATH_PREFIX_SCHEMA_VERSION, PATH_PREFIX_EXECUTION_ID]),
                None,
            ),
            (
                "cataloging with the run above the schema version",
                true,
                Some(&[PATH_PREFIX_EXECUTION_ID, PATH_PREFIX_SCHEMA_VERSION]),
                Some(SCHEMA_VERSION_AFTER_EXECUTION_ID),
            ),
            (
                "cataloging with an element the hierarchy does not name",
                true,
                Some(&["FLOW_NAME"]),
                Some(SCHEMA_VERSION_MISSING_FROM_PATH),
            ),
        ];
        for (case, catalogs, hierarchy, expected) in rows {
            let config = catalogs.then(cataloging);
            let actual =
                uncatalogable_destination_path(config.as_ref(), &[destination(hierarchy)]);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: every table of a cataloging run is named for the caller's prefix, this service, the
    /// flow (normalised to a Hive-compatible identifier) and what the table stands for — the
    /// schema version the run transferred under, the flow's creation instant followed by
    /// `latest` for the newest-version table, and the version followed by the run's own
    /// identifier, hyphens removed, where the path separates the runs.
    ///
    /// The rows differ along the flow name's own spelling and along whether the path separates
    /// the runs, which is what decides how many tables a run registers at all.
    #[test]
    fn a_runs_tables_are_named_for_the_flow_the_version_and_the_run() {
        let catalog = GlueDataCatalogConfig {
            role_arn: "arn:aws:iam::000000000000:role/appflow".to_string(),
            database_name: "lakedb".to_string(),
            table_prefix: "pfx".to_string(),
        };
        let created_at = SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1_700_000_000);
        let rows: [(&str, &str, bool, Vec<String>); 5] = [
            (
                "a flow named with hyphens, path separating the runs",
                "orders-eu-1",
                true,
                vec![
                    "pfx_appflow_orders_eu_1_sv3".to_string(),
                    "pfx_appflow_orders_eu_1_1700000000_latest".to_string(),
                    "pfx_appflow_orders_eu_1_sv3_7f3a9c".to_string(),
                ],
            ),
            (
                "the same flow, path not separating the runs",
                "orders-eu-1",
                false,
                vec![
                    "pfx_appflow_orders_eu_1_sv3".to_string(),
                    "pfx_appflow_orders_eu_1_1700000000_latest".to_string(),
                ],
            ),
            (
                "a flow named with underscores",
                "orders_eu_1",
                false,
                vec![
                    "pfx_appflow_orders_eu_1_sv3".to_string(),
                    "pfx_appflow_orders_eu_1_1700000000_latest".to_string(),
                ],
            ),
            (
                "a flow named with dots and digits",
                "orders.v2",
                false,
                vec![
                    "pfx_appflow_orders_v2_sv3".to_string(),
                    "pfx_appflow_orders_v2_1700000000_latest".to_string(),
                ],
            ),
            (
                // `FlowName` admits `!@#` beside the hyphen and the dot
                // (`smithy_query(query="shape", shape="FlowName")`), and each of them is a
                // character a table name carries as the underscore it stands for.
                "a flow named with every character the name pattern admits",
                "orders!a@b#c.d-e_f",
                true,
                vec![
                    "pfx_appflow_orders_a_b_c_d_e_f_sv3".to_string(),
                    "pfx_appflow_orders_a_b_c_d_e_f_1700000000_latest".to_string(),
                    "pfx_appflow_orders_a_b_c_d_e_f_sv3_7f3a9c".to_string(),
                ],
            ),
        ];
        for (case, flow_name, separates_runs, expected) in rows {
            let registration = CatalogRegistration {
                catalog: &catalog,
                flow_name,
                created_at,
                schema_version: 3,
                execution_id: "7f-3a-9c",
                columns: Vec::new(),
                outputs: Vec::new(),
            };
            let output = CatalogedOutput {
                bucket: "lake".to_string(),
                schema_version_prefix: "out/flow/schema_version=3".to_string(),
                execution_prefix: "out/flow/schema_version=3/7f-3a-9c".to_string(),
                file_type: "CSV".to_string(),
                separates_runs,
            };
            let actual: Vec<String> = registration
                .tables(&output)
                .into_iter()
                .map(|(table, _)| table)
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a registered column carries the data type the flow's own tasks declare for the field
    /// it is written under, and a field no task types is a string column.
    #[test]
    fn a_registered_column_carries_the_type_the_definition_declares() {
        let typed = |destination: &str, key: &str, declared: &str| Task {
            task_type: "Map".to_string(),
            source_fields: vec![destination.to_string()],
            destination_field: Some(destination.to_string()),
            task_properties: Some(
                [(key.to_string(), declared.to_string())]
                    .into_iter()
                    .collect(),
            ),
            ..Task::default()
        };
        let tasks = vec![
            typed("id", "DESTINATION_DATA_TYPE", "bigint"),
            typed("name", "DATA_TYPE", "string"),
            Task {
                task_type: "Map".to_string(),
                source_fields: vec!["total".to_string()],
                destination_field: Some("total".to_string()),
                ..Task::default()
            },
        ];
        let columns = vec![
            "id".to_string(),
            "name".to_string(),
            "total".to_string(),
            "absent".to_string(),
        ];
        let expected = vec![
            CatalogColumn { name: "id".to_string(), data_type: "bigint".to_string() },
            CatalogColumn { name: "name".to_string(), data_type: "string".to_string() },
            CatalogColumn { name: "total".to_string(), data_type: "string".to_string() },
            CatalogColumn { name: "absent".to_string(), data_type: "string".to_string() },
        ];
        let actual = catalog_columns(&tasks, &columns);
        assert_eq!(
            actual, expected,
            "case {:?}: expected {expected:?}, got {actual:?}",
            "the columns a run wrote, typed by the flow's tasks"
        );
    }
}
