// SPDX-License-Identifier: CC0-1.0

//! The default-quota catalogs of the `gameliftstreams`, `grafana`, `greengrass`,
//! `healthlake`, `inspector`, `internetmonitor`, `iotdeviceadvisor`, `iotevents`,
//! `iotthingsgraph` and `iottwinmaker` service codes, over the wire.
//!
//! THE RULE: a `ServiceCode` AWS publishes a default-quota set for answers
//! `ListAWSDefaultServiceQuotas` with one ROW per `QuotaCode` that set publishes, and the
//! row published under a code carries the `QuotaName`, `Value`, `Unit`, `Adjustable`,
//! `GlobalQuota`, `Period` and `UsageMetric` of the quota published UNDER THAT CODE — never
//! a neighbouring quota's — so a client that read a code out of AWS's catalog resolves the
//! same quota here. Each pinned row is therefore asserted:
//!
//! * through `ListAWSDefaultServiceQuotas`, where its code appears exactly once and its
//!   quota's NAME is published under that one code;
//! * through `GetAWSDefaultServiceQuota`, which returns the SAME record;
//! * through `GetServiceQuota`, so the value in force resolves under the same key;
//! * in two Regions, because the catalog is published per Region and only the ARN's Region
//!   segment is environment-dependent;
//! * through `RequestServiceQuotaIncrease`, the client-visible consequence of `Adjustable`.
//!
//! SOURCE: the recorded default-quota listing of each of these service codes for which
//! `QuotaCode` names which quota, the name AWS words it with, its limit, the unit it is
//! measured in, its adjustability and the window it publishes, as
//! `src/state/quota_rows/{gameliftstreams,grafana,greengrass,healthlake,inspector,internetmonitor,iotdeviceadvisor,iotevents,iotthingsgraph,iottwinmaker}.rs`
//! carry them. Every row's `Description` is pinned here only to the modelled length: the
//! sentence each of these codes publishes is pinned, verbatim, by
//! `catalog_published_sentences.rs`, which owns that rule and its text.
//!
//! The table spans the class rather than one recording's row: ten services; counted
//! resource planes beside a plane measured in MEGABYTES and one measured in SECONDS; rows
//! published over a one-second rate window, rows published over the five-minute window a
//! resource count is reported on, and rows that publish no window at all; a metered row
//! beside unmetered ones; a per-LOCATION capacity row whose name and metric name the
//! location; and limits from 0 to 50 000.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`) is the
//! one `quota_workflow.rs` owns.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{client, codes_publishing, default_quotas_by_code, emulator, Client};

/// One published row: the code, and the facts the service publishes under it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    /// `Unit`: `"None"` for a counted quota, else what the quota is measured in.
    unit: &'static str,
    /// `Adjustable`: whether this service publishes the quota as one that can be raised.
    adjustable: bool,
    /// `Period`, for a row AWS publishes a window for.
    period: Option<(i32, &'static str)>,
    /// The `Resource` dimension of the `AWS/Usage` series a METERED row's usage is read
    /// from, with the `Service` dimension it is published under.
    metric: Option<(&'static str, &'static str)>,
}

/// A counted, per-Region row with no window and no usage metric: the shape most of these
/// catalogs' rows have.
fn counted(
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
) -> Row {
    Row {
        service_code,
        quota_code,
        quota_name,
        value,
        unit: "None",
        adjustable: true,
        period: None,
        metric: None,
    }
}

/// The `AWS/Usage` display name Amazon GameLift Streams publishes its GPU counts under.
const GAMELIFTSTREAMS_USAGE: &str = "GameLift Streams";

/// The window an `AWS/Usage` resource count is published over, which a metered row carries
/// as its `Period`.
const RESOURCE_COUNT_WINDOW: (i32, &str) = (5, "MINUTE");

/// The rows this suite pins.
fn rows() -> Vec<Row> {
    vec![
        // gameliftstreams — the per-location GPU capacity of a stream class: a capacity
        // that starts at none, metered by THAT location's own `AWS/Usage` resource count
        // and published over the window those counts are reported on. Four rows of one
        // class, so the location's published casing in the metric series is asserted over
        // four different locations rather than one.
        Row {
            period: Some(RESOURCE_COUNT_WINDOW),
            metric: Some((GAMELIFTSTREAMS_USAGE, "Gen6nGPU-AP-Northeast-2")),
            ..counted(
                "gameliftstreams",
                "L-57293BF5",
                "Gen6n GPUs, ap-northeast-2",
                0.0,
            )
        },
        Row {
            period: Some(RESOURCE_COUNT_WINDOW),
            metric: Some((GAMELIFTSTREAMS_USAGE, "Gen6nGPU-AP-South-1")),
            ..counted(
                "gameliftstreams",
                "L-71AE9182",
                "Gen6n GPUs, ap-south-1",
                0.0,
            )
        },
        Row {
            period: Some(RESOURCE_COUNT_WINDOW),
            metric: Some((GAMELIFTSTREAMS_USAGE, "Gen5nGPU-EU-West-1")),
            ..counted(
                "gameliftstreams",
                "L-9DE2CD9C",
                "Gen5n GPUs, eu-west-1",
                0.0,
            )
        },
        Row {
            period: Some(RESOURCE_COUNT_WINDOW),
            metric: Some((GAMELIFTSTREAMS_USAGE, "Gen6eGPU-US-East-1")),
            ..counted(
                "gameliftstreams",
                "L-D8F36457",
                "Gen6e GPUs, us-east-1",
                0.0,
            )
        },
        // grafana — the workspace plane of the account, and the RATE of one of this
        // service's API operations, published over the one-second window and as a hard
        // limit.
        counted("grafana", "L-2C2D5119", "Number of workspaces", 5.0),
        Row {
            adjustable: false,
            period: Some((1, "SECOND")),
            ..counted(
                "grafana",
                "L-6A33FFDD",
                "Rate of UpdateWorkspaceAuthentication requests",
                1.0,
            )
        },
        // greengrass — a counted component plane this service publishes as a hard limit, a
        // LENGTH counted in characters and a deployment-document SIZE this service
        // publishes measured in megabytes.
        Row {
            adjustable: false,
            ..counted("greengrass", "L-4676BC3D", "Components", 5000.0)
        },
        Row {
            adjustable: false,
            ..counted(
                "greengrass",
                "L-AB912DF1",
                "Core device thing name length",
                124.0,
            )
        },
        Row {
            unit: "Megabytes",
            adjustable: false,
            ..counted(
                "greengrass",
                "L-B4267AEE",
                "Deployment document size (with large configuration support)",
                6.0,
            )
        },
        // healthlake — the per-data-store and per-account request planes, two limits three
        // orders of magnitude apart.
        counted(
            "healthlake",
            "L-A7AC6F3E",
            "Rate of ValidateResource requests per data store",
            1000.0,
        ),
        counted(
            "healthlake",
            "L-E5116CDE",
            "Rate of sync (real-time) conversion requests (TransformData) per account",
            1.0,
        ),
        // inspector — the whole published catalog of this service code: its assessment
        // runs, the instances of the runs in progress, and its templates and targets.
        counted("inspector", "L-12943E2F", "Assessment runs", 50_000.0),
        counted(
            "inspector",
            "L-6750F872",
            "Instances in running assessments",
            500.0,
        ),
        counted("inspector", "L-7A3AEC10", "Assessment Templates", 500.0),
        counted("inspector", "L-E1AFB5F4", "Assessment Targets", 50.0),
        // internetmonitor — a RETENTION counted in days beside the monitor plane of the
        // account and the resources of one monitor, every one of them a hard limit.
        Row {
            adjustable: false,
            ..counted(
                "internetmonitor",
                "L-4C7E946E",
                "Days that health events are retained",
                400.0,
            )
        },
        Row {
            adjustable: false,
            ..counted(
                "internetmonitor",
                "L-99A570F6",
                "Monitors per account per AWS Region",
                50.0,
            )
        },
        Row {
            adjustable: false,
            ..counted("internetmonitor", "L-D43DFC35", "Resources per monitor", 50.0)
        },
        // iotdeviceadvisor — an execution TIME this service publishes measured in seconds,
        // beside the connection plane of one client id: both hard limits.
        Row {
            unit: "Seconds",
            adjustable: false,
            ..counted(
                "iotdeviceadvisor",
                "L-3F694CF6",
                "Test case execution time",
                10_800.0,
            )
        },
        Row {
            adjustable: false,
            ..counted(
                "iotdeviceadvisor",
                "L-A93693EE",
                "MQTT CONNECT requests per client ID",
                1.0,
            )
        },
        // iotevents — the detector-model plane of the account, and the recipients one
        // alarm-model notification action may name.
        counted("iotevents", "L-279A67DA", "Detector models", 50.0),
        counted(
            "iotevents",
            "L-DE2C2CBE",
            "Maximum number of recipients per notification action in an alarm model",
            10.0,
        ),
        // iotthingsgraph — the entity plane of one namespace, and the transactions per
        // second one API operation serves.
        counted(
            "iotthingsgraph",
            "L-1241A2A2",
            "Total entities in a namespace",
            500.0,
        ),
        Row {
            period: Some((1, "SECOND")),
            ..counted(
                "iotthingsgraph",
                "L-A7E96D49",
                "TPS limit for SearchSystemInstance",
                10.0,
            )
        },
        // iottwinmaker — the workspace plane of the account in a Region, and the entities
        // one workspace may hold.
        counted(
            "iottwinmaker",
            "L-3BCB51AD",
            "Workspaces in this account in the current Region",
            15.0,
        ),
        counted(
            "iottwinmaker",
            "L-ADB4D9B9",
            "Entities per workspace",
            50_000.0,
        ),
    ]
}

/// Every `ServiceCode` the table covers, once.
fn covered_services() -> BTreeSet<&'static str> {
    rows().iter().map(|row| row.service_code).collect()
}

/// The members of `quota` this suite pins, as one comparable value: the ones the row names
/// a published fact for.
fn published_facts(quota: &Value) -> Value {
    json!({
        "QuotaName": quota["QuotaName"],
        "Value": quota["Value"],
        "Unit": quota["Unit"],
        "Adjustable": quota["Adjustable"],
        "GlobalQuota": quota["GlobalQuota"],
        "Period": quota.get("Period").cloned().unwrap_or(Value::Null),
        "UsageMetric": quota.get("UsageMetric").cloned().unwrap_or(Value::Null),
    })
}

/// What the pinned members of `row` must read.
fn expected_facts(row: &Row) -> Value {
    json!({
        "QuotaName": row.quota_name,
        "Value": row.value,
        "Unit": row.unit,
        // Every quota of these services is published as adjustable at the account level
        // except where the recorded listing states a hard limit, and every one of them is
        // counted per Region rather than account-wide.
        "Adjustable": row.adjustable,
        "GlobalQuota": false,
        "Period": row.period.map_or(Value::Null, |(value, unit)| json!({
            "PeriodValue": value,
            "PeriodUnit": unit,
        })),
        "UsageMetric": row.metric.map_or(Value::Null, |(service, resource)| json!({
            "MetricNamespace": "AWS/Usage",
            "MetricName": "ResourceCount",
            "MetricDimensions": {
                "Class": "None",
                "Resource": resource,
                "Service": service,
                "Type": "Resource",
            },
            "MetricStatisticRecommendation": "Maximum",
        })),
    })
}

/// Every catalog this suite covers, each indexed by its rows' `QuotaCode`.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, Value>> {
    let mut catalogs = BTreeMap::new();
    for service_code in covered_services() {
        catalogs.insert(
            service_code,
            default_quotas_by_code(caller, service_code).await,
        );
    }
    catalogs
}

/// Every pinned code resolves to its own quota's row in the published catalog, in every
/// Region, and the quota it publishes is published under that one code and no other.
#[tokio::test]
async fn a_published_code_resolves_to_its_own_quota_in_the_listing() {
    let engine = emulator();

    // Two Regions: the catalog is published per Region, and only the ARN's Region segment
    // depends on which one a client asks in.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        let catalogs = catalogs(&caller).await;

        for row in &rows() {
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let catalog = &catalogs[row.service_code];
            let quota = catalog.get(row.quota_code).unwrap_or_else(|| {
                panic!(
                    "case {case}: a code this service publishes resolves to a row, got none \
                     among {:?}",
                    catalog.keys().collect::<Vec<_>>()
                )
            });

            let wanted = expected_facts(row);
            assert_eq!(
                published_facts(quota),
                wanted,
                "case {case}: expected the quota published under this code, got {quota}"
            );
            assert_eq!(
                (quota["QuotaArn"].clone(), quota["ServiceCode"].clone()),
                (
                    json!(format!(
                        "arn:aws:servicequotas:{region}::{}/{}",
                        row.service_code, row.quota_code
                    )),
                    json!(row.service_code)
                ),
                "case {case}: an AWS default quota's ARN names the Region, the service code \
                 and the quota code, got {quota}"
            );

            let carriers = codes_publishing(catalog, row.quota_name);
            assert_eq!(
                carriers,
                vec![&row.quota_code.to_string()],
                "case {case}: a quota is published under one code only, got {carriers:?}"
            );

            // Every row of these catalogs publishes a sentence: AWS describes the quota a
            // code publishes, so a row that carried none would make a described quota look
            // undescribed. Its WORDING is pinned only where a source available here states
            // it; otherwise all that is asserted is that a sentence within the modelled
            // length (`ServiceQuota$Description`, @length 0..350) is published.
            let sentence = quota["Description"].as_str().unwrap_or_default();
            assert!(
                (1..=350).contains(&sentence.len()),
                "case {case}: a row publishes a sentence within the modelled length, got \
                 {quota}"
            );
        }
    }
}

/// The single read and the applied read resolve the same key: a client that read a code out
/// of the default catalog reads the record back, and reads the value in force under it.
#[tokio::test]
async fn the_single_and_applied_reads_resolve_the_same_code() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");
    let catalogs = catalogs(&caller).await;

    for row in &rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});

        let default = caller.ok("GetAWSDefaultServiceQuota", pair.clone()).await["Quota"].clone();
        assert_eq!(
            published_facts(&default),
            expected_facts(row),
            "case {case}: the single read returns the quota published under the code, got \
             {default}"
        );
        assert_eq!(
            catalogs[row.service_code].get(row.quota_code),
            Some(&default),
            "case {case}: the listing carries the record the single read returned, got {:?}",
            catalogs[row.service_code].get(row.quota_code)
        );

        let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
        assert_eq!(
            (
                applied["QuotaCode"].clone(),
                applied["QuotaName"].clone(),
                applied["Value"].clone()
            ),
            (
                json!(row.quota_code),
                json!(row.quota_name),
                json!(row.value)
            ),
            "case {case}: the applied read resolves the same quota at its default value, got \
             {applied}"
        );
    }
}

/// `Adjustable` is the client-visible consequence of the row: a quota these services
/// publish as adjustable records an increase asked for ITS OWN code, and one they publish
/// as a hard limit refuses it.
#[tokio::test]
async fn adjustability_governs_whether_an_increase_is_accepted() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    for row in &rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        // Above the value in force, so what the request exercises is the row's
        // adjustability rather than the "not above the current value" refusal.
        let desired = row.value + 10.0;
        let request = json!({
            "ServiceCode": row.service_code,
            "QuotaCode": row.quota_code,
            "DesiredValue": desired,
        });

        if row.adjustable {
            let recorded = caller.ok("RequestServiceQuotaIncrease", request).await
                ["RequestedQuota"]
                .clone();
            assert_eq!(
                (
                    recorded["QuotaCode"].clone(),
                    recorded["QuotaName"].clone(),
                    recorded["DesiredValue"].clone()
                ),
                (
                    json!(row.quota_code),
                    json!(row.quota_name),
                    json!(desired)
                ),
                "case {case}: an adjustable quota records the increase for its own code, got \
                 {recorded}"
            );
        } else {
            let (status, error) = caller.refused("RequestServiceQuotaIncrease", request).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota published as a hard limit refuses an increase"
            );
        }
    }
}

/// The table spans the class it asserts rather than one recording's row shape.
#[test]
fn the_pinned_table_spans_the_class() {
    let rows = rows();

    assert_eq!(
        covered_services().len(),
        10,
        "expected a row from each of the ten covered catalogs, got {:?}",
        covered_services()
    );

    let units: BTreeSet<&str> = rows.iter().map(|row| row.unit).collect();
    assert_eq!(
        units,
        BTreeSet::from(["None", "Megabytes", "Seconds"]),
        "expected the table to span the units these catalogs publish a limit in, got {units:?}"
    );

    let windows: BTreeSet<Option<(i32, &str)>> = rows.iter().map(|row| row.period).collect();
    assert_eq!(
        windows,
        BTreeSet::from([None, Some((1, "SECOND")), Some(RESOURCE_COUNT_WINDOW)]),
        "expected the table to span the windows a published row carries, got {windows:?}"
    );

    assert!(
        rows.iter().any(|row| row.metric.is_some()) && rows.iter().any(|row| row.metric.is_none()),
        "expected the table to span metered and unmetered rows"
    );

    assert!(
        rows.iter().any(|row| row.adjustable) && rows.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );

    let locations: BTreeSet<&str> = rows
        .iter()
        .filter_map(|row| row.metric.map(|(_, resource)| resource))
        .collect();
    assert!(
        locations.len() >= 4,
        "expected the per-location capacity class to be asserted over several locations, got \
         {locations:?}"
    );

    let limits: BTreeSet<u64> = rows.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 10 && limits.contains(&0) && limits.contains(&50_000),
        "expected the table to span the magnitudes a published limit takes, got {limits:?}"
    );
}
