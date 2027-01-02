// SPDX-License-Identifier: CC0-1.0

//! What a RUN of a data source IMPORTS: the source its configuration names, the inventory
//! assets the run creates from what it reads there, and the activity it records for each
//! data asset it read.
//!
//! "Amazon DataZone data sources enable you to import the technical metadata of data assets
//! from AWS Glue or Amazon Redshift into the project's inventory" — so a run is the import
//! itself, and `ListDataSourceRunActivities` reports what it did with each data asset
//! ([`super::DataSourceRunActivity`]).
//!
//! # Where a run READS
//!
//! A `glueRunConfiguration` names a database of the AWS Glue Data Catalog of one account
//! and Region (`relationalFilterConfigurations[].databaseName`, smithy_query
//! shape="GlueRunConfigurationOutput"), and this emulator SERVES that Data Catalog: the
//! databases and tables Glue's own `CreateDatabase`/`CreateTable` store live in the one
//! shared engine this service is constructed from, so a run reads the real catalog in
//! process ([`read_data_source_source`]) rather than inventing a source. What it finds
//! there is what it imports, and a database the catalog does not hold is a source the run
//! cannot read at all, which is how a run FAILS.
//!
//! A `redshiftRunConfiguration` or a `sageMakerRunConfiguration` names a source this
//! emulator holds no catalog for, and a data source carrying no configuration names none at
//! all; such a run reads NO data asset, so it imports nothing, reports no activity and
//! counts zero assets in every state.
//!
//! # When the import happens
//!
//! The source is read by the call that STARTS the run — the catalog as it stood when the
//! run began — and the import of what was read is materialised when the run leaves
//! `RUNNING`, by [`ComAmazonawsDatazoneDatazoneState::record_data_source_run_imports`],
//! which every handler reaches through [`ComAmazonawsDatazoneDatazoneState::settle_clock`].
//! So the assets, the activities and the run's asset statistics all appear together, at the
//! instant the run stopped, whether or not anybody called.

use super::{
    asset_type_revision, Asset, AssetRevision, ComAmazonawsDatazoneDatazoneState, DataSource,
    DataSourceRunActivity, Domain, StoredForm, DATA_ASSET_ACTIVITY_STATUS_FAILED,
    DATA_ASSET_ACTIVITY_STATUS_SUCCEEDED_CREATED, DATA_ASSET_ACTIVITY_STATUS_UNCHANGED,
    DATA_SOURCE_RUN_STATUS_FAILED, DATA_SOURCE_RUN_STATUS_PARTIALLY_SUCCEEDED,
    DATA_SOURCE_RUN_STATUS_RUNNING, DATA_SOURCE_RUN_STATUS_SUCCESS, FIRST_REVISION,
    FIRST_REVISION_NUMBER, GLUE_TABLE_ASSET_TYPE_NAME, MAX_ASSETS_PER_DOMAIN,
};

/// How many data assets ONE run of this emulator reads from its source.
///
/// A CHOSEN ceiling, not a published quota: the source catalog is written by another
/// caller-driven surface, so what one run walks has to be bounded or a catalog with very
/// many tables grows this store's heap without limit. A run that reaches it imports the
/// first assets of the source in the catalog's own order and reads no further.
pub const MAX_IMPORTED_DATA_ASSETS_PER_RUN: usize = 100;

/// The `FilterExpressionType` members a relational filter configuration's expressions
/// carry (model enum `com.amazonaws.datazone#FilterExpressionType`: INCLUDE | EXCLUDE,
/// `crate::ops::types::FILTER_EXPRESSION_TYPE_VALUES`).
pub const FILTER_EXPRESSION_TYPE_INCLUDE: &str = "INCLUDE";
pub const FILTER_EXPRESSION_TYPE_EXCLUDE: &str = "EXCLUDE";

/// ONE data asset a run READ from the source its data source names: which source object it
/// was, and what the inventory asset imported from it describes.
#[derive(Debug, Clone)]
pub struct SourceDataAsset {
    /// The database of the source catalog the data asset lives in, as the activity reports
    /// it ([`super::DataSourceRunActivity::database`]).
    pub database: String,
    /// The name the data asset carries in that source.
    pub technical_name: String,
    /// The description it carries there, for a source object that carries one.
    pub technical_description: Option<String>,
    /// The identifier of this data asset in the system it was read FROM — the Data Catalog
    /// table's ARN — which is what identifies the inventory asset imported from it, so a
    /// later run of the same source finds the asset it already imported rather than
    /// creating a second one.
    pub external_identifier: String,
    /// The Data Catalog the source object was read from, its Region, and where its data is
    /// stored: the members of the `amazon.datazone.GlueTableFormType` metadata form the
    /// imported asset carries (`super::managed_form_types`).
    pub catalog_id: String,
    pub region: String,
    pub source_location: Option<String>,
}

/// What a run of a data source READ: the data assets of its source, or why the source
/// could not be read at all.
#[derive(Debug, Clone)]
pub enum SourceRead {
    /// The data assets the run read, in the source catalog's own order. EMPTY for a source
    /// that holds none and for a configuration naming a source this emulator holds no
    /// catalog for (this module's own documentation).
    Assets(Vec<SourceDataAsset>),
    /// The source could not be read, carrying the `DataSourceErrorMessage` the run reports:
    /// its `errorType` is one of `DataSourceErrorType`'s members and its `errorDetail` the
    /// sentence the system that holds the source answered with.
    Unreadable(crate::ops::types::DataSourceErrorMessage),
}

impl SourceRead {
    /// A read that found no data asset — what a configuration naming a source this
    /// emulator holds no catalog for reads.
    #[must_use]
    pub fn nothing() -> Self {
        Self::Assets(Vec::new())
    }
}

/// Read the source the data source `data_source` names, as the run that is starting now
/// finds it.
///
/// Call it with NO store guard of this service held: it takes the lock of the store that
/// owns the source catalog.
#[must_use]
pub fn read_data_source_source<Eng: Send + Sync + 'static>(
    engine: &Eng,
    data_source: &DataSource,
) -> SourceRead {
    match data_source.configuration.as_ref() {
        Some(crate::ops::types::DataSourceConfigurationOutput::glueRunConfiguration(glue)) => {
            read_glue_source(engine, glue)
        }
        // A source this emulator holds no catalog for, and a data source carrying no
        // configuration at all: there is nothing to read, which is a read that found no
        // data asset rather than a source that could not be read.
        _ => SourceRead::nothing(),
    }
}

/// Read the AWS Glue Data Catalog the `glueRunConfiguration` names: the tables of each
/// database it lists that its filter expressions select.
///
/// `Unreadable` for the FIRST database the catalog does not hold, reported as
/// [`unreadable_source_error`] words it: a run reads every database its configuration names,
/// so one it cannot read is a source it cannot read.
fn read_glue_source<Eng: Send + Sync + 'static>(
    engine: &Eng,
    glue: &crate::ops::types::GlueRunConfigurationOutput,
) -> SourceRead {
    use ::service_com_amazonaws_glue_awsglue::state as glue_state;

    let account = glue
        .account_id
        .clone()
        .unwrap_or_else(|| ::engine::emulator_account_id().to_string());
    let region = glue.region.clone().unwrap_or_default();
    // Which Data Catalog of that account the run reads. "The catalog name in the Amazon Web
    // Services Glue run configuration" addresses a catalog resource INSIDE the account's
    // Data Catalog, so a configuration naming one is read there; the account's own Data
    // Catalog answers for a configuration naming none, and for one whose name that account
    // holds no catalog resource under — a name that addresses no catalog of its own names
    // the Data Catalog itself.
    let catalogs: Vec<String> = match glue.catalog_name.as_deref() {
        Some(name) if !name.is_empty() => vec![
            glue_state::child_catalog_id(&account, &glue_state::fold_name(name)),
            glue_state::resolve_catalog_id(Some(&account)),
        ],
        _ => vec![glue_state::resolve_catalog_id(Some(&account))],
    };

    let Some(catalog) = glue_state::service_state(engine) else {
        // No Data Catalog in this engine to ask at all, so the run reads nothing rather
        // than reporting a source it never asked about as missing.
        ::tracing::warn!(
            "no AWS Glue Data Catalog is mounted beside DataZone, so this data source run \
             read no data asset"
        );
        return SourceRead::nothing();
    };
    let store = catalog.lock();
    let mut read: Vec<SourceDataAsset> = Vec::new();
    for filter in &glue.relational_filter_configurations {
        let resolved = catalogs.iter().find_map(|catalog_id| {
            store
                .database_in_any_region(catalog_id, &filter.database_name)
                .map(|database| (catalog_id, database))
        });
        let Some((catalog_id, database)) = resolved else {
            return SourceRead::Unreadable(unreadable_source_error(&filter.database_name));
        };
        for table in database.tables_ordered() {
            if read.len() >= MAX_IMPORTED_DATA_ASSETS_PER_RUN {
                break;
            }
            if !filter_selects(&table.name, filter.filter_expressions.as_deref()) {
                continue;
            }
            read.push(SourceDataAsset {
                database: database.name.clone(),
                technical_name: table.name.clone(),
                technical_description: table.description.clone(),
                external_identifier: glue_state::table_arn(
                    &region,
                    catalog_id,
                    &database.name,
                    &table.name,
                ),
                catalog_id: catalog_id.clone(),
                region: region.clone(),
                source_location: table
                    .storage_descriptor
                    .as_ref()
                    .and_then(|storage| storage.location.clone()),
            });
        }
    }
    SourceRead::Assets(read)
}

/// The `DataSourceErrorMessage` a run that could not READ its source reports.
///
/// A database of the Glue Data Catalog the run cannot read is a source the run cannot read,
/// and the service does not distinguish a database that is ABSENT from one it is not
/// permitted to read: both are reported as a failure to validate the run's configuration and
/// the access it was given ([`super::DATA_SOURCE_ERROR_TYPE_VALIDATION`]), with the fixed
/// remediation detail [`glue_catalog_database_error_detail`] renders. Nothing of the REQUEST
/// that started the run is in it: the database is the one the data source's own
/// configuration names.
#[must_use]
fn unreadable_source_error(database_name: &str) -> crate::ops::types::DataSourceErrorMessage {
    crate::ops::types::DataSourceErrorMessage {
        error_type: super::DATA_SOURCE_ERROR_TYPE_VALIDATION.to_string(),
        error_detail: Some(glue_catalog_database_error_detail(database_name)),
    }
}

/// The `errorDetail` a run that could not read the Glue Catalog database its configuration
/// names carries: the service's own remediation sentence, which tells the caller to check the
/// database it named and the access the data source's role was given.
///
/// RECORDED behaviour, and fixed text apart from the ONE substitution: the database name is
/// the `relationalFilterConfigurations[].databaseName` of the data source's
/// `glueRunConfiguration` that the run could not read, taken exactly as the configuration
/// states it, and nothing else about the run, the caller or the store appears in it. One
/// place builds it, so every report of such a failure — the run's own `errorMessage` and the
/// data source's `lastRunErrorMessage`, which is read off the run — words it identically.
#[must_use]
pub fn glue_catalog_database_error_detail(database_name: &str) -> String {
    format!(
        "Make sure the provided Glue Catalog Database {database_name} is correct. Amazon \
         DataZone needs IAM or LakeFormation permissions to access your AWS Glue tables. \
         Configure the dataAccessRole with appropriate permissions."
    )
}

/// Whether the filter expressions of a relational filter configuration select the source
/// object `name`.
///
/// "The filter expressions specified in the relational filter configuration" (smithy_query
/// shape="RelationalFilterConfiguration" member="filterExpressions") are `INCLUDE` and
/// `EXCLUDE` patterns over the names of the objects the run reads: a configuration that
/// states no `INCLUDE` selects every object of the database, one that states any selects an
/// object matching one of them, and an `EXCLUDE` that matches removes the object whatever
/// an include said. A configuration with no expressions at all therefore selects
/// everything.
#[must_use]
pub fn filter_selects(
    name: &str,
    expressions: Option<&[crate::ops::types::FilterExpression]>,
) -> bool {
    let expressions = expressions.unwrap_or_default();
    let matching = |kind: &str| {
        expressions
            .iter()
            .filter(|expression| expression.r#type == kind)
            .any(|expression| pattern_matches(&expression.expression, name))
    };
    let includes = expressions
        .iter()
        .any(|expression| expression.r#type == FILTER_EXPRESSION_TYPE_INCLUDE);
    (!includes || matching(FILTER_EXPRESSION_TYPE_INCLUDE))
        && !matching(FILTER_EXPRESSION_TYPE_EXCLUDE)
}

/// Whether the filter expression `pattern` matches `name`.
///
/// A filter expression is a PATTERN over the object's name: `%` and `*` each stand for any
/// run of characters (including none), `_` and `?` for exactly one, and every other
/// character for itself — so the `*` a console writes for "every table" and the `%` of a
/// SQL `LIKE` pattern select the same objects. The comparison is made as written, which for
/// a name of the AWS Glue Data Catalog is the folded (lowercase) name the catalog stores and
/// looks a name up under.
fn pattern_matches(pattern: &str, name: &str) -> bool {
    /// The characters that stand for any run of characters, and those for exactly one.
    const ANY_RUN: [char; 2] = ['%', '*'];
    const ANY_ONE: [char; 2] = ['_', '?'];

    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    // One walk of the pattern against the name, remembering the last wildcard so a mismatch
    // after one resumes from the next character of the name rather than backtracking into
    // the pattern: linear in the two lengths, so a pathological pattern cannot cost a run
    // more than the text it is matched against.
    let (mut p, mut n) = (0usize, 0usize);
    let (mut star, mut resume) = (None, 0usize);
    while n < name.len() {
        match pattern.get(p) {
            Some(character) if ANY_RUN.contains(character) => {
                star = Some(p);
                p += 1;
                resume = n;
            }
            Some(character) if ANY_ONE.contains(character) => {
                p += 1;
                n += 1;
            }
            Some(character) if *character == name[n] => {
                p += 1;
                n += 1;
            }
            _ => match star {
                Some(at) => {
                    p = at + 1;
                    resume += 1;
                    n = resume;
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|character| ANY_RUN.contains(character))
}

impl ComAmazonawsDatazoneDatazoneState {
    /// Materialise the IMPORT every data source run that has finished importing owes: the
    /// inventory assets the run created, the activity it recorded for each data asset it
    /// read, and the terminal status that import left it in.
    ///
    /// Owed at the instant the run's `RUNNING` span elapsed whether or not anybody called,
    /// so a reporting operation materialises it through [`Self::settle_clock`] and imports
    /// nothing of its own. A pass of its own, after the status pass, because a created
    /// asset needs an id from [`Self::mint_id`]. Each run is completed exactly once — the
    /// import leaves it in a terminal status, which owes the clock nothing further — so a
    /// second settle at the same instant imports nothing again.
    pub(crate) fn record_data_source_run_imports(&mut self, now: i64) {
        let domain_ids: Vec<String> = self.domains.keys().cloned().collect();
        for domain_id in domain_ids {
            // One pass per run whose import is still owed, so a domain several spans behind
            // completes its runs in the order they were started.
            loop {
                let next = self.domains.get(&domain_id).and_then(|domain| {
                    domain
                        .data_source_runs
                        .values()
                        .find(|run| {
                            run.status == DATA_SOURCE_RUN_STATUS_RUNNING
                                && run.status_due_ms.is_some_and(|due| due <= now)
                        })
                        .map(|run| (run.id.clone(), run.status_due_ms.unwrap_or(now)))
                });
                let Some((run_id, due_at)) = next else { break };
                // The ids the assets this run is the first to import need, minted from the
                // one id source this store has before the domain is borrowed to write them.
                let needed = self
                    .domains
                    .get(&domain_id)
                    .map_or(0, |domain| uncreated_asset_count(domain, &run_id));
                let minted: Vec<String> = (0..needed).map(|_| self.mint_id(now)).collect();
                let Some(domain) = self.domains.get_mut(&domain_id) else {
                    break;
                };
                // The one thing that ends this loop: the run leaves `RUNNING` here, and a
                // run whose record vanished mid-pass is not retried either.
                if !complete_data_source_run_import(domain, &run_id, due_at, minted) {
                    break;
                }
            }
        }
    }
}

/// How many assets the run `run_id` of `domain` is about to CREATE: one per data asset it
/// read that the domain's inventory holds no asset for yet.
fn uncreated_asset_count(domain: &Domain, run_id: &str) -> usize {
    let Some(run) = domain.data_source_runs.get(run_id) else {
        return 0;
    };
    let SourceRead::Assets(read) = &run.source_read else {
        return 0;
    };
    read.iter()
        .filter(|asset| imported_asset(domain, &asset.external_identifier).is_none())
        .count()
}

/// The inventory asset of `domain` that was imported from the source object
/// `external_identifier` names, when one was.
///
/// "The external identifier of the asset" is the identifier of the asset in the system it
/// was imported FROM, and it identifies at most one asset of a domain (`CreateAsset`
/// refuses a second asset carrying one it already holds), so this is what tells a RE-RUN
/// that the data asset it just read is already in the inventory.
fn imported_asset<'a>(domain: &'a Domain, external_identifier: &str) -> Option<&'a Asset> {
    domain
        .assets
        .values()
        .find(|asset| asset.external_identifier.as_deref() == Some(external_identifier))
}

/// Complete the import of the run `run_id`: write the activity of every data asset it read,
/// create the assets those activities report, and leave the run in the terminal status its
/// import earned.
///
/// `false` when the run is no longer there to complete, which is what stops the pass above
/// from looping.
fn complete_data_source_run_import(
    domain: &mut Domain,
    run_id: &str,
    due_at: i64,
    minted: Vec<String>,
) -> bool {
    let Some(run) = domain.data_source_runs.get(run_id) else {
        return false;
    };
    let project_id = run.project_id.clone();
    let created_by = run.started_by.clone();
    let source = run.source_read.clone();
    // The revision the asset type the service publishes for a Data Catalog table stands at
    // in THIS domain, so an imported asset is bound to the same revision one a caller
    // creates against that type is ([`asset_type_revision`]).
    let type_revision = asset_type_revision(domain, GLUE_TABLE_ASSET_TYPE_NAME, None, None)
        .unwrap_or_else(|_| FIRST_REVISION.to_string());

    let mut activities: Vec<DataSourceRunActivity> = Vec::new();
    let mut error_message = None;
    let mut minted = minted.into_iter();
    match source {
        SourceRead::Unreadable(error) => {
            // Nothing was read, so the run imported nothing and reports the error the
            // source answered with.
            error_message = Some(error);
        }
        SourceRead::Assets(read) => {
            for asset in read {
                let mut activity = DataSourceRunActivity {
                    data_source_run_id: run_id.to_string(),
                    project_id: project_id.clone(),
                    database: asset.database.clone(),
                    technical_name: asset.technical_name.clone(),
                    technical_description: asset.technical_description.clone(),
                    data_asset_id: None,
                    data_asset_status: DATA_ASSET_ACTIVITY_STATUS_UNCHANGED.to_string(),
                    error_message: None,
                    created_at_ms: due_at,
                    updated_at_ms: due_at,
                };
                if let Some(existing) = imported_asset(domain, &asset.external_identifier) {
                    // The inventory already holds the asset this data asset was imported
                    // into, and nothing of the source object is rewritten here, so the run
                    // leaves that asset exactly as it stands.
                    activity.data_asset_id = Some(existing.id.clone());
                    activities.push(activity);
                    continue;
                }
                let minted_id = minted
                    .next()
                    .filter(|_| domain.assets.len() < MAX_ASSETS_PER_DOMAIN);
                let Some(id) = minted_id else {
                    // The store is bounded, so an import cannot grow the emulator's heap
                    // without limit; what could not be imported is reported as the activity
                    // that failed rather than silently dropped.
                    activity.data_asset_status = DATA_ASSET_ACTIVITY_STATUS_FAILED.to_string();
                    activity.error_message = Some(crate::ops::types::DataSourceErrorMessage {
                        error_type: super::DATA_SOURCE_ERROR_TYPE_SERVICE_QUOTA_EXCEEDED
                            .to_string(),
                        error_detail: Some(format!(
                            "this emulator stores at most {MAX_ASSETS_PER_DOMAIN} assets in one domain"
                        )),
                    });
                    activities.push(activity);
                    continue;
                };
                domain.assets.insert(
                    id.clone(),
                    imported_asset_record(
                        &id,
                        &domain.id,
                        &project_id,
                        &created_by,
                        &type_revision,
                        &asset,
                        due_at,
                    ),
                );
                activity.data_asset_status =
                    DATA_ASSET_ACTIVITY_STATUS_SUCCEEDED_CREATED.to_string();
                activity.data_asset_id = Some(id);
                activities.push(activity);
            }
        }
    }

    // The terminal status the import earned: a run that could not read its source failed
    // outright, one whose every activity failed failed too, one with some failed activities
    // succeeded partially, and one with none succeeded. The members of
    // `DataSourceRunStatus` (smithy_query shape="DataSourceRunStatus").
    let failed = activities
        .iter()
        .filter(|activity| activity.data_asset_status == DATA_ASSET_ACTIVITY_STATUS_FAILED)
        .count();
    let status = if error_message.is_some() || (failed > 0 && failed == activities.len()) {
        DATA_SOURCE_RUN_STATUS_FAILED
    } else if failed > 0 {
        DATA_SOURCE_RUN_STATUS_PARTIALLY_SUCCEEDED
    } else {
        DATA_SOURCE_RUN_STATUS_SUCCESS
    };

    let Some(run) = domain.data_source_runs.get_mut(run_id) else {
        return false;
    };
    run.activities = activities;
    run.error_message = error_message;
    run.status = status.to_string();
    run.status_due_ms = None;
    run.stopped_at_ms = Some(due_at);
    run.last_updated_at_ms = due_at;
    true
}

/// The inventory asset a run creates from the data asset it read: an asset of the type the
/// service publishes for a table of the AWS Glue Data Catalog
/// ([`GLUE_TABLE_ASSET_TYPE_NAME`]), carrying that type's metadata form.
///
/// Shaped exactly like the asset a `CreateAsset` records — its own first revision, no
/// filter, no ownership transfer, no time series and no governed term — so one rule decides
/// what a stored asset is, however it came to be in the inventory.
fn imported_asset_record(
    id: &str,
    domain_id: &str,
    project_id: &str,
    created_by: &str,
    type_revision: &str,
    source: &SourceDataAsset,
    now: i64,
) -> Asset {
    let revision = AssetRevision {
        revision: FIRST_REVISION_NUMBER,
        name: source.technical_name.clone(),
        description: source.technical_description.clone(),
        type_revision: type_revision.to_string(),
        // Glossary terms are associated with an asset by a caller; an imported asset
        // carries none, and the metadata forms the data source applies are its own
        // ([`DataSource::asset_forms`]) plus the form the asset type declares.
        glossary_terms: Vec::new(),
        forms: vec![glue_table_form(source)],
        prediction_configuration: None,
        created_by: created_by.to_string(),
        created_at_ms: now,
        // The asset was imported by a run rather than created by a request, so no
        // `clientToken` created it.
        client_token: None,
    };
    Asset {
        id: id.to_string(),
        domain_id: domain_id.to_string(),
        owning_project_id: project_id.to_string(),
        external_identifier: Some(source.external_identifier.clone()),
        type_identifier: GLUE_TABLE_ASSET_TYPE_NAME.to_string(),
        revisions: [(revision.revision, revision)].into_iter().collect(),
        filters: std::collections::BTreeMap::new(),
        ownership_transfer: None,
        time_series: super::EntityTimeSeries::default(),
        governed_glossary_terms: Vec::new(),
    }
}

/// The `amazon.datazone.GlueTableForm` an imported asset carries: the source table as the
/// form type the service publishes for one describes it.
///
/// The members are the form type's own — `catalogId`, `tableName`, `tableDescription`,
/// `sourceLocation`, `region` (`super::managed_form_types`) — and each is read off the
/// source object the run read, so a member the source carries nothing for is absent rather
/// than invented.
fn glue_table_form(source: &SourceDataAsset) -> StoredForm {
    let mut content = ::serde_json::Map::new();
    content.insert(
        "catalogId".to_string(),
        ::serde_json::Value::String(source.catalog_id.clone()),
    );
    content.insert(
        "tableName".to_string(),
        ::serde_json::Value::String(source.technical_name.clone()),
    );
    if let Some(description) = &source.technical_description {
        content.insert(
            "tableDescription".to_string(),
            ::serde_json::Value::String(description.clone()),
        );
    }
    if let Some(location) = &source.source_location {
        content.insert(
            "sourceLocation".to_string(),
            ::serde_json::Value::String(location.clone()),
        );
    }
    if !source.region.is_empty() {
        content.insert(
            "region".to_string(),
            ::serde_json::Value::String(source.region.clone()),
        );
    }
    StoredForm {
        form_name: GLUE_TABLE_FORM_NAME.to_string(),
        type_name: Some(GLUE_TABLE_FORM_TYPE_NAME.to_string()),
        type_revision: Some(FIRST_REVISION.to_string()),
        content: Some(::serde_json::Value::Object(content).to_string()),
    }
}

/// The `formName` and `FormTypeName` of the metadata form an asset imported from a table of
/// the AWS Glue Data Catalog carries: the form the asset type the service publishes for such
/// a table declares (`super::MANAGED_ASSET_TYPES`), registered in every domain
/// (`super::MANAGED_FORM_TYPES`).
pub const GLUE_TABLE_FORM_NAME: &str = "GlueTableForm";
pub const GLUE_TABLE_FORM_TYPE_NAME: &str = "amazon.datazone.GlueTableFormType";

#[cfg(test)]
mod tests {
    use super::{
        filter_selects, unreadable_source_error, FILTER_EXPRESSION_TYPE_EXCLUDE,
        FILTER_EXPRESSION_TYPE_INCLUDE,
    };

    /// RULE: a run whose configured Glue Catalog database cannot be READ reports the
    /// VALIDATION member of `DataSourceErrorType` — the service does not distinguish a
    /// database that is absent from one it may not read — with the fixed remediation detail
    /// whose ONE variable part is that configured database name.
    ///
    /// The rows differ along what the rule generalises over, the database NAME: a plain
    /// name, one carrying digits and underscores the way a generated name does, a name with
    /// hyphens and dots, a single character, and a long one.
    #[test]
    fn an_unreadable_glue_database_fails_the_run_as_a_validation_error() {
        for (case, database) in [
            ("a plain name", "sales".to_string()),
            ("digits and underscores", "dzrun_db_01".to_string()),
            ("hyphens and dots", "raw-zone.v2".to_string()),
            ("a single character", "d".to_string()),
            (
                "the longest name the member admits",
                // `RelationalFilterConfiguration.databaseName` is a string of 1 to 128
                // characters (smithy_query shape="RelationalFilterConfiguration").
                "d".repeat(128),
            ),
        ] {
            let error = unreadable_source_error(&database);
            assert!(
                error.error_type == super::super::DATA_SOURCE_ERROR_TYPE_VALIDATION,
                "case {case:?}: expected errorType {:?}, got {:?}",
                super::super::DATA_SOURCE_ERROR_TYPE_VALIDATION,
                error.error_type
            );
            let detail = error.error_detail.clone().unwrap_or_default();
            assert!(
                detail
                    == format!(
                        "Make sure the provided Glue Catalog Database {database} is correct. \
                         Amazon DataZone needs IAM or LakeFormation permissions to access your \
                         AWS Glue tables. Configure the dataAccessRole with appropriate \
                         permissions."
                    ),
                "case {case:?}: expected the remediation detail naming {database:?}, got \
                 {detail:?}"
            );
        }
    }

    /// One filter expression of the kind `kind` carrying `expression`.
    fn expression(kind: &str, expression: &str) -> crate::ops::types::FilterExpression {
        crate::ops::types::FilterExpression {
            r#type: kind.to_string(),
            expression: expression.to_string(),
        }
    }

    /// RULE: a configuration stating no INCLUDE selects every object of its database, one
    /// stating any selects an object matching one of them, and an EXCLUDE that matches
    /// removes the object whatever an include said. A pattern is a SQL `LIKE` one: `%`
    /// stands for any run of characters and `_` for exactly one.
    #[test]
    fn filter_expressions_select_the_objects_they_name() {
        // (case, the expressions, the name, whether the run reads it)
        let rows: Vec<(&str, Vec<crate::ops::types::FilterExpression>, &str, bool)> = vec![
            ("no expressions at all", vec![], "orders", true),
            (
                "an include naming the object",
                vec![expression(FILTER_EXPRESSION_TYPE_INCLUDE, "orders")],
                "orders",
                true,
            ),
            (
                "an include naming another object",
                vec![expression(FILTER_EXPRESSION_TYPE_INCLUDE, "orders")],
                "shipments",
                false,
            ),
            (
                "an include with a trailing wildcard",
                vec![expression(FILTER_EXPRESSION_TYPE_INCLUDE, "ship%")],
                "shipments",
                true,
            ),
            (
                "an include with a leading wildcard",
                vec![expression(FILTER_EXPRESSION_TYPE_INCLUDE, "%ments")],
                "shipments",
                true,
            ),
            (
                "an include of a single character",
                vec![expression(FILTER_EXPRESSION_TYPE_INCLUDE, "bin_")],
                "bins",
                true,
            ),
            (
                "an include of a single character against a longer name",
                vec![expression(FILTER_EXPRESSION_TYPE_INCLUDE, "bin_")],
                "binsize",
                false,
            ),
            (
                "two includes, the second matching",
                vec![
                    expression(FILTER_EXPRESSION_TYPE_INCLUDE, "racks"),
                    expression(FILTER_EXPRESSION_TYPE_INCLUDE, "bins"),
                ],
                "bins",
                true,
            ),
            (
                "an exclude naming the object",
                vec![expression(FILTER_EXPRESSION_TYPE_EXCLUDE, "bins")],
                "bins",
                false,
            ),
            (
                "an exclude naming another object",
                vec![expression(FILTER_EXPRESSION_TYPE_EXCLUDE, "bins")],
                "racks",
                true,
            ),
            (
                "an exclude overriding an include that matches",
                vec![
                    expression(FILTER_EXPRESSION_TYPE_INCLUDE, "%s"),
                    expression(FILTER_EXPRESSION_TYPE_EXCLUDE, "bins"),
                ],
                "bins",
                false,
            ),
            (
                "an exclude whose single-character wildcard reaches the name",
                vec![expression(FILTER_EXPRESSION_TYPE_EXCLUDE, "stage_%")],
                "staged",
                false,
            ),
            (
                "the empty pattern against a named object",
                vec![expression(FILTER_EXPRESSION_TYPE_INCLUDE, "%")],
                "anything-at-all",
                true,
            ),
        ];
        for (case, expressions, name, expected) in rows {
            let selected = filter_selects(name, Some(&expressions));
            assert!(
                selected == expected,
                "case {case:?}: expected {expected:?} for {name:?}, got {selected:?}"
            );
        }
    }
}
