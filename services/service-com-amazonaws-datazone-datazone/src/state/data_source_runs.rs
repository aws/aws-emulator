// SPDX-License-Identifier: CC0-1.0

//! Data source runs: the stored record of one run of a data source, the statuses the
//! clock owes it, and the views the operations that report one render it with.
//!
//! A run belongs to a DATA SOURCE of a domain (`StartDataSourceRun` is addressed by
//! `/v2/domains/{domainIdentifier}/data-sources/{dataSourceIdentifier}/runs`), while its
//! own `DataSourceRunId` is addressed with the domain alone
//! (`/v2/domains/{domainIdentifier}/data-source-runs/{identifier}`, smithy_query
//! operation="GetDataSourceRun"). So the records are kept in one per-domain map keyed by
//! that id, each carrying the data source it ran and the project that data source
//! publishes into, and the runs OF one data source are that map filtered by it.
//!
//! A run is ASYNCHRONOUS: `DataSourceRunStatus` carries the non-terminal members
//! `REQUESTED` and `RUNNING` beside the terminal `SUCCESS` (smithy_query
//! shape="DataSourceRunStatus"), so the call that starts one answers the status the
//! service accepts a run in and the record carries the instant its next status is due;
//! [`settle_data_source_runs`] is what moves it on once that instant has passed, and no
//! handler ever sleeps for it.
//!
//! # What a run of this emulator's data source imports
//!
//! A run reads the source the data source's configuration names and imports the technical
//! metadata it finds there into the project's inventory: which source that is, what the run
//! reads from it and the inventory assets and ACTIVITIES the import leaves behind are
//! [`super::data_source_imports`]. What a run reports about that import — its
//! `runStatisticsForAssets`, its `errorMessage` and the terminal status it lands in — is
//! read off the activity it recorded, so no report of a run can describe an import the run
//! did not perform.

use super::{date_time, Domain};

/// The `DataSourceRunStatus` members this emulator uses (model enum
/// `com.amazonaws.datazone#DataSourceRunStatus`: REQUESTED | RUNNING | FAILED |
/// PARTIALLY_SUCCEEDED | SUCCESS).
///
/// `REQUESTED` is the status a run is accepted in, `RUNNING` the one it imports in, and
/// `SUCCESS` the one it lands in. `FAILED` and `PARTIALLY_SUCCEEDED` report an import that
/// went wrong for all or for some of what the run read — a source the run could not read at
/// all, and a data asset it could not import ([`super::data_source_imports`]).
pub const DATA_SOURCE_RUN_STATUS_REQUESTED: &str = "REQUESTED";
pub const DATA_SOURCE_RUN_STATUS_RUNNING: &str = "RUNNING";
pub const DATA_SOURCE_RUN_STATUS_SUCCESS: &str = "SUCCESS";
pub const DATA_SOURCE_RUN_STATUS_PARTIALLY_SUCCEEDED: &str = "PARTIALLY_SUCCEEDED";
pub const DATA_SOURCE_RUN_STATUS_FAILED: &str = "FAILED";

/// The `DataAssetActivityStatus` members this emulator records for one data asset of a run
/// (model enum `com.amazonaws.datazone#DataAssetActivityStatus`,
/// `crate::ops::types::DATA_ASSET_ACTIVITY_STATUS_VALUES`).
///
/// `SUCCEEDED_CREATED` is what a data asset the run imported for the first time records,
/// `UNCHANGED` what one the inventory already holds the asset for records, and `FAILED`
/// what one the run could not import records. The members this emulator records no activity
/// in are `SUCCEEDED_UPDATED` and `PUBLISHING_FAILED` — nothing here revises an imported
/// asset or publishes one as part of a run — and the three `SKIPPED_` members, which report
/// a data asset the service declined to read at all.
pub const DATA_ASSET_ACTIVITY_STATUS_SUCCEEDED_CREATED: &str = "SUCCEEDED_CREATED";
pub const DATA_ASSET_ACTIVITY_STATUS_UNCHANGED: &str = "UNCHANGED";
pub const DATA_ASSET_ACTIVITY_STATUS_FAILED: &str = "FAILED";
pub const DATA_ASSET_ACTIVITY_STATUS_SUCCEEDED_UPDATED: &str = "SUCCEEDED_UPDATED";

/// The `DataAssetActivityStatus` members that report a data asset the service did not
/// import, which is what a run's `skipped` statistic COUNTS.
pub const DATA_ASSET_ACTIVITY_STATUSES_SKIPPED: &[&str] = &[
    "SKIPPED_ALREADY_IMPORTED",
    "SKIPPED_ARCHIVED",
    "SKIPPED_NO_ACCESS",
];

/// The `DataSourceErrorType` members this emulator reports a failed import with (model enum
/// `com.amazonaws.datazone#DataSourceErrorType`).
///
/// A source the run cannot READ is the VALIDATION one: the service does not distinguish a
/// database that is absent from one it is not allowed to read, reporting the whole class as
/// a failure to validate the run's configuration and the access it was given (RECORDED
/// behaviour — every member of the enum is legal and the model says which applies for none
/// of them). A data asset that did not fit this store's bound is the QUOTA one.
pub const DATA_SOURCE_ERROR_TYPE_VALIDATION: &str = "VALIDATION_EXCEPTION";
pub const DATA_SOURCE_ERROR_TYPE_SERVICE_QUOTA_EXCEEDED: &str = "SERVICE_QUOTA_EXCEEDED_EXCEPTION";

/// The `DataSourceRunType` of a run a CALLER asked for (model enum
/// `com.amazonaws.datazone#DataSourceRunType`: PRIORITIZED | SCHEDULED).
///
/// `StartDataSourceRun` is the on-demand call — "Start the run of the specified data
/// source" (smithy_query operation="StartDataSourceRun") — so the run it records is the
/// prioritized one; `SCHEDULED` belongs to a run the data source's own
/// `ScheduleConfiguration` starts, and nothing in this emulator starts one, so that member
/// is not named here.
pub const DATA_SOURCE_RUN_TYPE_PRIORITIZED: &str = "PRIORITIZED";

/// The span this emulator gives one step of a data source run: how long after the call
/// that starts a run its next status is due (`REQUESTED` -> `RUNNING`, then `RUNNING` ->
/// `SUCCESS`).
///
/// AWS does not document how long a run takes, so this is a CHOSEN span. It is
/// deliberately non-zero: a caller that reads the run immediately after starting it must
/// still observe the non-terminal status the real service reports.
pub const DATA_SOURCE_RUN_SETTLE_MS: i64 = 3_000;

/// How many data source runs this emulator stores in ONE domain.
///
/// A CHOSEN ceiling, not a published quota: `StartDataSourceRun` is a caller-driven growth
/// site, so the per-domain map has to be bounded or a start loop grows the emulator's heap
/// without limit. The refusal past it is the `ServiceQuotaExceededException` the operation
/// already models.
pub const MAX_DATA_SOURCE_RUNS_PER_DOMAIN: usize = 500;

/// One stored data source run: which data source the call ran, and where that run has got
/// to.
#[derive(Debug, Clone)]
pub struct DataSourceRun {
    /// The run's own `DataSourceRunId`, minted by
    /// [`super::ComAmazonawsDatazoneDatazoneState::mint_id`].
    pub id: String,
    pub domain_id: String,
    /// The data source this run ran.
    pub data_source_id: String,
    /// The project that data source publishes into, copied off the data source when the
    /// run was started so the run reports the project the run actually belonged to.
    pub project_id: String,
    /// One of the `DataSourceRunType` members — [`DATA_SOURCE_RUN_TYPE_PRIORITIZED`] for
    /// every run this emulator records.
    pub run_type: String,
    /// One of the [`DATA_SOURCE_RUN_STATUS_REQUESTED`] … constants.
    pub status: String,
    /// When the next status of a non-terminal run is due. `None` once the run has reached
    /// a terminal status.
    pub status_due_ms: Option<i64>,
    /// "The configuration snapshot of the data source that is being run" (smithy_query
    /// operation="StartDataSourceRun"): the data source's configuration as it stood when
    /// the run was started, rendered by [`data_source_configuration_snapshot`], so a
    /// later change to the data source does not rewrite what this run ran with. `None`
    /// for a data source that carries no configuration at all.
    pub configuration_snapshot: Option<String>,
    pub created_at_ms: i64,
    pub last_updated_at_ms: i64,
    /// When the run started importing — the instant it reached
    /// [`DATA_SOURCE_RUN_STATUS_RUNNING`]. `None` while it is still only requested.
    pub started_at_ms: Option<i64>,
    /// When the run stopped — the instant it reached a terminal status. `None` until then.
    pub stopped_at_ms: Option<i64>,
    /// The `@idempotencyToken` the request that started this run carried, so a replay of
    /// that request answers with this run instead of starting a second one.
    pub client_token: Option<String>,
    /// The DataZone user that STARTED this run, as the `createdBy` of every asset the run
    /// imports: a run creates an asset on behalf of the caller that asked for the run.
    pub started_by: String,
    /// What the run READ from its source, recorded by the call that started it
    /// ([`super::read_data_source_source`]): the source as it stood when the run began,
    /// which is what the import materialises.
    pub source_read: super::SourceRead,
    /// What this run did with each data asset it read, in the order it read them: the
    /// records `ListDataSourceRunActivities` reports. Written when the run's import is
    /// materialised ([`super::ComAmazonawsDatazoneDatazoneState::record_data_source_run_imports`]),
    /// so a run that has not finished importing has none.
    pub activities: Vec<DataSourceRunActivity>,
    /// How the run went WRONG, as the modelled `errorMessage`: the error the system holding
    /// the source answered with, for a run that could not read its source at all. `None`
    /// for every run that read one.
    pub error_message: Option<crate::ops::types::DataSourceErrorMessage>,
}

impl DataSourceRun {
    /// When this run was started, as the modelled `createdAt` timestamp.
    #[must_use]
    pub fn created_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.created_at_ms)
    }

    /// When it last changed, as the modelled `updatedAt` timestamp.
    #[must_use]
    pub fn updated_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.last_updated_at_ms)
    }

    /// When it began importing, as the modelled `startedAt` timestamp, for a run that has.
    #[must_use]
    pub fn started_at(&self) -> Option<::aws_smithy_types::DateTime> {
        self.started_at_ms.map(date_time)
    }

    /// When it stopped, as the modelled `stoppedAt` timestamp, for a run that has.
    #[must_use]
    pub fn stopped_at(&self) -> Option<::aws_smithy_types::DateTime> {
        self.stopped_at_ms.map(date_time)
    }

    /// Whether this run has stopped: it owes the clock no further status.
    #[must_use]
    pub fn terminal(&self) -> bool {
        self.status_due_ms.is_none()
    }

    /// When the data source this run belongs to was last RUN, as the modelled `lastRunAt`
    /// timestamp the data source's own views report: "The timestamp that specifies when the
    /// data source was last run" (smithy_query operation="GetDataSource"
    /// member="lastRunAt"), which is the instant the run began running. A run that has only
    /// been requested has not begun yet, so it is dated by the instant it was asked for.
    #[must_use]
    pub fn last_run_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.started_at_ms.unwrap_or(self.created_at_ms))
    }

    /// What this run imported, as the modelled `RunStatisticsForAssets`: "The asset
    /// statistics from the data source run" (smithy_query shape="RunStatisticsForAssets").
    ///
    /// Every count is the real number of data assets this run put in that state, counted
    /// off the activities the import recorded ([`super::data_source_imports`]), so the
    /// statistics and the activities a listing reports cannot disagree. Reported only for a
    /// run that HAS stopped: until then the counts are not final, so there is nothing
    /// settled to report.
    ///
    /// `skipped` is reported only for a run that SKIPPED a data asset: the service's own
    /// answer for a run that skipped none carries the other four counts and no `skipped` at
    /// all (RECORDED behaviour), which is why the member is left absent rather than
    /// reported as zero.
    #[must_use]
    pub fn run_statistics_for_assets(&self) -> Option<crate::ops::types::RunStatisticsForAssets> {
        if !self.terminal() {
            return None;
        }
        let counting = |statuses: &[&str]| {
            i32::try_from(
                self.activities
                    .iter()
                    .filter(|activity| statuses.contains(&activity.data_asset_status.as_str()))
                    .count(),
            )
            .unwrap_or(i32::MAX)
        };
        let skipped = counting(DATA_ASSET_ACTIVITY_STATUSES_SKIPPED);
        Some(crate::ops::types::RunStatisticsForAssets {
            added: Some(counting(&[DATA_ASSET_ACTIVITY_STATUS_SUCCEEDED_CREATED])),
            updated: Some(counting(&[DATA_ASSET_ACTIVITY_STATUS_SUCCEEDED_UPDATED])),
            unchanged: Some(counting(&[DATA_ASSET_ACTIVITY_STATUS_UNCHANGED])),
            skipped: (skipped > 0).then_some(skipped),
            failed: Some(counting(&[DATA_ASSET_ACTIVITY_STATUS_FAILED])),
        })
    }

    /// "The number of assets created by the data source during its last run" (smithy_query
    /// operation="GetDataSource" member="lastRunAssetCount"): the `added` count of
    /// [`Self::run_statistics_for_assets`], so the two cannot disagree.
    #[must_use]
    pub fn asset_count(&self) -> Option<i32> {
        self.run_statistics_for_assets()
            .and_then(|statistics| statistics.added)
    }

    /// This run as the modelled `DataSourceRunSummary` a listing of the runs of one data
    /// source reports it with.
    ///
    /// Every member is read off the stored record — the same values `GetDataSourceRun`
    /// reports — so a listing and a read cannot describe one run differently.
    /// `lineageSummary` reports the lineage an import posted, and nothing in this emulator
    /// imports lineage for a run, so there is none to report.
    #[must_use]
    pub fn summary(&self) -> crate::ops::types::DataSourceRunSummary {
        crate::ops::types::DataSourceRunSummary {
            id: self.id.clone(),
            data_source_id: self.data_source_id.clone(),
            r#type: self.run_type.clone(),
            status: self.status.clone(),
            project_id: self.project_id.clone(),
            run_statistics_for_assets: self.run_statistics_for_assets(),
            error_message: self.error_message.clone(),
            created_at: self.created_at(),
            updated_at: self.updated_at(),
            started_at: self.started_at(),
            stopped_at: self.stopped_at(),
            lineage_summary: None,
        }
    }
}

/// One stored ACTIVITY of a data source run: what the run did with ONE data asset of the
/// source the data source names.
///
/// "The activity details of the data source run" (smithy_query
/// shape="DataSourceRunActivity"): a run reports one activity per data asset it read, and
/// the activity records which asset that was (the `database` it lives in and its
/// `technicalName`), what the run did with it (`dataAssetStatus`) and the inventory asset
/// that came of it (`dataAssetId`). The records are held on the run itself, so the
/// activities a read reports are the ones the run that imported them wrote.
#[derive(Debug, Clone)]
pub struct DataSourceRunActivity {
    /// The run this activity belongs to.
    pub data_source_run_id: String,
    /// The project the run's data source publishes into, copied off the run.
    pub project_id: String,
    /// "The database included in the data source run activity" (smithy_query
    /// shape="DataSourceRunActivity" member="database"): the database of the source
    /// catalog the data asset was read from.
    pub database: String,
    /// "The technical name included in the data source run activity": the name the data
    /// asset carries in that source.
    pub technical_name: String,
    /// "The technical description included in the data source run activity", for a source
    /// that carries one.
    pub technical_description: Option<String>,
    /// The inventory asset this activity produced, for an activity that produced or found
    /// one.
    pub data_asset_id: Option<String>,
    /// One of the `DataAssetActivityStatus` members
    /// (`crate::ops::types::DATA_ASSET_ACTIVITY_STATUS_VALUES`).
    pub data_asset_status: String,
    /// How this ONE asset's import went wrong, for an activity that failed.
    pub error_message: Option<crate::ops::types::DataSourceErrorMessage>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

impl DataSourceRunActivity {
    /// This activity as the modelled `DataSourceRunActivity` every read reports it with.
    ///
    /// Every member is read off the stored record, so two reads of one run cannot describe
    /// the same activity differently. `lineageSummary` reports the lineage event the
    /// import posted for the asset, and nothing in this emulator imports lineage for a run
    /// (this module's own documentation), so there is none to report.
    #[must_use]
    pub fn view(&self) -> crate::ops::types::DataSourceRunActivity {
        crate::ops::types::DataSourceRunActivity {
            database: self.database.clone(),
            data_source_run_id: self.data_source_run_id.clone(),
            technical_name: self.technical_name.clone(),
            data_asset_status: self.data_asset_status.clone(),
            project_id: self.project_id.clone(),
            data_asset_id: self.data_asset_id.clone(),
            technical_description: self.technical_description.clone(),
            error_message: self.error_message.clone(),
            lineage_summary: None,
            created_at: date_time(self.created_at_ms),
            updated_at: date_time(self.updated_at_ms),
        }
    }

    /// The ordering key a listing of a run's activities uses: the database the asset was
    /// read from, then its technical name within it.
    ///
    /// A run reads each data asset of a source once, so the pair is unique within one run
    /// and the key is a TOTAL order — a page's token (which carries this key) resumes after
    /// exactly one activity. The separator is a NUL, which no `Name` this service stores
    /// admits, so the key cannot be ambiguous between the two parts.
    #[must_use]
    pub fn order_key(&self) -> String {
        super::name_sort_key(&self.database, &self.technical_name)
    }
}

/// The run `StartDataSourceRun` records: accepted, with the source it READ as that call
/// found it, and with its first status change already due at `due_ms`.
///
/// The one place a run is created, so no later path can shape the record differently.
#[must_use]
pub fn accepted_data_source_run(
    id: String,
    data_source: &super::DataSource,
    started_by: String,
    source_read: super::SourceRead,
    client_token: Option<String>,
    now: i64,
    due_ms: i64,
) -> DataSourceRun {
    DataSourceRun {
        id,
        domain_id: data_source.domain_id.clone(),
        data_source_id: data_source.id.clone(),
        project_id: data_source.project_id.clone(),
        run_type: DATA_SOURCE_RUN_TYPE_PRIORITIZED.to_string(),
        status: DATA_SOURCE_RUN_STATUS_REQUESTED.to_string(),
        status_due_ms: Some(due_ms),
        configuration_snapshot: data_source_configuration_snapshot(
            data_source.configuration.as_ref(),
        ),
        created_at_ms: now,
        last_updated_at_ms: now,
        // A requested run has not begun importing and has not stopped.
        started_at_ms: None,
        stopped_at_ms: None,
        client_token,
        started_by,
        source_read,
        // A requested run has imported nothing yet, so it has no activity to report and
        // nothing has gone wrong with it.
        activities: Vec::new(),
        error_message: None,
    }
}

/// Move every data source run of `domain` to the status the clock already owes it at
/// `now`: a requested run starts importing.
///
/// Writes exactly what was already owed at this instant whether or not anybody called,
/// which is what lets a reporting operation reach it. The step OUT of `RUNNING` is the
/// run's IMPORT, which creates assets and therefore needs an id from the store itself, so
/// it is materialised by
/// [`super::ComAmazonawsDatazoneDatazoneState::record_data_source_run_imports`] in a pass
/// of its own right after this one — a run several spans behind therefore still catches up
/// within one settle.
pub fn settle_data_source_runs(domain: &mut Domain, now: i64) {
    for run in domain.data_source_runs.values_mut() {
        let Some(due_at) = run.status_due_ms.filter(|due| *due <= now) else {
            continue;
        };
        match run.status.as_str() {
            DATA_SOURCE_RUN_STATUS_REQUESTED => {
                run.status = DATA_SOURCE_RUN_STATUS_RUNNING.to_string();
                run.status_due_ms = Some(due_at + DATA_SOURCE_RUN_SETTLE_MS);
                run.started_at_ms = Some(due_at);
                run.last_updated_at_ms = due_at;
            }
            // An importing run leaves `RUNNING` through its import; no terminal status
            // owes the clock anything.
            DATA_SOURCE_RUN_STATUS_RUNNING => {}
            _ => run.status_due_ms = None,
        }
    }
}

/// The NEWEST run of the data source `data_source_id` that `domain` holds, when it holds
/// one.
///
/// The runs are keyed by a minted id, and [`super::ComAmazonawsDatazoneDatazoneState::mint_id`]
/// mints in increasing order, so the last matching key of the map is the run started last.
/// A linear scan, deliberately: the map is bounded by [`MAX_DATA_SOURCE_RUNS_PER_DOMAIN`],
/// so one lookup rule shared by every handler is worth more than a second index to keep in
/// step.
#[must_use]
pub fn latest_data_source_run<'a>(
    domain: &'a Domain,
    data_source_id: &str,
) -> Option<&'a DataSourceRun> {
    domain
        .data_source_runs
        .values()
        .rfind(|run| run.data_source_id == data_source_id)
}

/// The `ResourceNotFoundException` message answered for a DATA SOURCE RUN the request
/// addresses that the domain holds no record of.
///
/// RECORDED behaviour, and fixed text apart from the two substitutions: both are taken
/// verbatim from the request's PATH — the domain the read is scoped to and the run it
/// addressed — and nothing else about the request, the caller or the store appears in it.
/// Distinct from [`super::ResourceKind::not_found_message`], which names the kind alone:
/// this is the sentence the service words a missing run with, so every handler that
/// addresses one answers this text and they cannot drift.
#[must_use]
pub fn data_source_run_not_found_message(domain_id: &str, data_source_run_id: &str) -> String {
    format!(
        "Data Source Run not found with domainId = {domain_id} and dataSourceRunId = \
         {data_source_run_id}"
    )
}

/// A data source's configuration as the run that ran it reports having run with: the
/// stored `DataSourceConfigurationOutput` rendered as the JSON document the wire would
/// carry it as.
///
/// Rendered by the very codec this service's `restJson1` responses are serialized with, so
/// a member's wire name, its nesting and its omission when absent are the protocol's
/// rather than this module's and cannot drift from what the data source's own reads
/// report. `None` for a data source that carries no configuration, and for one whose
/// configuration the codec could not render — a snapshot is reported only when there is
/// one to report.
#[must_use]
pub fn data_source_configuration_snapshot(
    configuration: Option<&crate::ops::types::DataSourceConfigurationOutput>,
) -> Option<String> {
    use ::aws_smithy_schema::codec::Codec;
    use ::aws_smithy_schema::serde::ShapeSerializer;

    let configuration = configuration?;
    let mut serializer =
        ::aws_smithy_schema_server::json::JsonCodec::rest_json().create_serializer();
    if let Err(error) = serializer.write_struct(
        &crate::ops::types::DataSourceConfigurationOutput::SCHEMA,
        configuration,
    ) {
        ::tracing::warn!(
            %error,
            "a data source's configuration could not be rendered, so its run carries no snapshot"
        );
        return None;
    }
    Some(serializer.into_string())
}
