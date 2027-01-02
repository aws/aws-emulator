// SPDX-License-Identifier: CC0-1.0

//! WHICH quota the `emr-containers`, `iottwinmaker`, `ivschat`, `monitoring` and `rds`
//! default catalogs publish under each `QuotaCode`, and WHICH codes those catalogs answer a
//! row for at all.
//!
//! `QuotaCode` is the only stable key Service Quotas exposes — `GetAWSDefaultServiceQuota`,
//! `GetServiceQuota` and `RequestServiceQuotaIncrease` all take it — so the row served under
//! a code is a claim about the quota the service publishes UNDER THAT CODE. The rules driven
//! here over a TABLE of codes:
//!
//! * every `QuotaCode` a service's published catalog carries ANSWERS A ROW, through the
//!   listing and through the single read alike: a code that resolves to nothing makes a quota
//!   that exists in AWS look nonexistent, which no client can tell apart from "no such quota";
//! * the row published under a code carries that quota's own `QuotaName`, `Value`, `Unit`,
//!   `Adjustable`, `Period`, `UsageMetric` and `Description` — never a neighbouring quota's,
//!   and never a wording or a limit of this emulator's;
//! * the SHAPE of a row follows what the quota measures rather than the code it is keyed on:
//!   an API-throttle plane is metered by that operation's `AWS/Usage` `CallCount`, a counted
//!   resource plane by that plane's `ResourceCount` over the window those counts are published
//!   on, and a plane this service publishes no series for carries neither;
//! * a quota is published under ONE code, so no catalog publishes one name twice.
//!
//! SOURCE for every pinned member: the recorded `ListAWSDefaultServiceQuotas` response of each
//! of the five service codes, which states which quota each `QuotaCode` publishes and the
//! members published under it, as `src/state/quota_rows/{emr_containers,iottwinmaker,ivschat,
//! monitoring,rds}.rs` carry them with the source of each named beside it. A member no source
//! available here states is a choice of this catalog rather than a published fact, so the row
//! leaves it out of the pinning ([`Row::description`] is `None` for such a sentence) and
//! nothing is asserted about it — which is also why the codes whose whole quota is unsourced
//! are checked for RESOLVING rather than for their members. No value here is a per-run one: a
//! published catalog row reads the same for every caller and every Region.
//!
//! The table spans what the rules generalise over rather than one recorded row: five service
//! codes; per-API throttle planes (sustained and burst) beside per-API rates, counted planes
//! and metered resource planes; rows with no window, a one-second window and a one-hour
//! window; rows metered by a `CallCount`, by a `ResourceCount` and by nothing; adjustable rows
//! beside hard limits; limits from 3 to 100 000; and sentences pinned beside sentences this
//! catalog chose and pins nothing about.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `call_count`, `resource_count`) and the `Metric` shape are the ones `quota_workflow.rs`
//! owns.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, resource_count, Metric,
};

/// The `AWS/Usage` display names the metered rows pinned here are published under.
const EMR_CONTAINERS_USAGE: &str = "EMR Containers";
const CLOUDWATCH_USAGE: &str = "CloudWatch";
const RDS_USAGE: &str = "RDS";

/// One published row: the code, and the members the service publishes under it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    adjustable: bool,
    /// The window the quota is published over, for a row that states one.
    period: Option<(i32, &'static str)>,
    /// The `AWS/Usage` series the quota is metered by, for a row that publishes one.
    metric: Option<Metric>,
    /// The sentence the service publishes under the code, where a source available here
    /// states it; `None` for a sentence this catalog chose, which is pinned nowhere.
    description: Option<&'static str>,
}

/// The rows whose every pinned member a source available here states.
const ROWS: &[Row] = &[
    // emr-containers — the two planes of its API throttle class. Both are metered by the
    // throttled operation's own call count and neither publishes a window: the series names
    // where the usage is read, and the plane is named by the row.
    Row {
        service_code: "emr-containers",
        quota_code: "L-75EC5049",
        quota_name: "DescribeVirtualCluster API throttle rate quota",
        value: 5.0,
        adjustable: true,
        period: None,
        metric: Some(call_count(EMR_CONTAINERS_USAGE, "DescribeVirtualCluster")),
        description: Some(
            "The maximum number of DescribeVirtualCluster API requests can be processed per \
             second in this account in the current Region.",
        ),
    },
    Row {
        service_code: "emr-containers",
        quota_code: "L-565434BF",
        quota_name: "ListJobRuns API throttle rate quota",
        value: 5.0,
        adjustable: true,
        period: None,
        metric: Some(call_count(EMR_CONTAINERS_USAGE, "ListJobRuns")),
        description: Some(
            "The maximum number of ListJobRuns API requests can be processed per second in \
             this account in the current Region.",
        ),
    },
    Row {
        service_code: "emr-containers",
        quota_code: "L-23BD7F93",
        quota_name: "DescribeJobTemplate API throttle burst quota",
        value: 25.0,
        adjustable: true,
        period: None,
        metric: Some(call_count(EMR_CONTAINERS_USAGE, "DescribeJobTemplate")),
        description: Some(
            "The maximum number of DescribeJobTemplate API requests allowed to be processed \
             in one burst in this account in the current Region.",
        ),
    },
    // The one burst row this service publishes ABOVE the figure the rest of that class
    // carries: the limit is a fact of THIS code rather than of its class.
    Row {
        service_code: "emr-containers",
        quota_code: "L-E68AE712",
        quota_name: "DescribeVirtualCluster API throttle burst quota",
        value: 100.0,
        adjustable: true,
        period: None,
        metric: Some(call_count(EMR_CONTAINERS_USAGE, "DescribeVirtualCluster")),
        description: Some(
            "The maximum number of DescribeVirtualCluster API requests allowed to be \
             processed in one burst in this account in the current Region.",
        ),
    },
    // iottwinmaker — counted planes with neither a window nor a series, each with the
    // sentence the recording states under its own code rather than a wording of the class.
    Row {
        service_code: "iottwinmaker",
        quota_code: "L-8E0F7923",
        quota_name: "Scenes per workspace",
        value: 100.0,
        adjustable: true,
        period: None,
        metric: None,
        description: Some("The maximum number of scenes within a workspace."),
    },
    Row {
        service_code: "iottwinmaker",
        quota_code: "L-D8DF6F6C",
        quota_name: "Properties per component type or component",
        value: 800.0,
        adjustable: true,
        period: None,
        metric: None,
        description: Some(
            "The maximum number of properties that can be defined on a component type or \
             added to any given component instance.",
        ),
    },
    Row {
        service_code: "iottwinmaker",
        quota_code: "L-62EFDD1A",
        quota_name: "Component type composition tree size",
        value: 50.0,
        adjustable: true,
        period: None,
        metric: None,
        description: Some(
            "The maximum number of component types in a component type composition tree.",
        ),
    },
    // The queued-job plane of the same catalog: its name and limit are the recording's, its
    // sentence this catalog's, so nothing is pinned about the sentence.
    Row {
        service_code: "iottwinmaker",
        quota_code: "L-F123ACD6",
        quota_name: "Number of metadata transfer jobs in queue",
        value: 10.0,
        adjustable: true,
        period: None,
        metric: None,
        description: None,
    },
    // ivschat — two RATE planes published over the second they are measured on with no
    // series at all: one counted per CONNECTION and published as a hard limit, one counted
    // across the account's rooms and adjustable.
    Row {
        service_code: "ivschat",
        quota_code: "L-B96AB553",
        quota_name: "Rate of messaging requests per connection",
        value: 10.0,
        adjustable: false,
        period: Some((1, "SECOND")),
        metric: None,
        description: Some(
            "The maximum number of messaging requests that a chat connection can make per \
             second.",
        ),
    },
    Row {
        service_code: "ivschat",
        quota_code: "L-766F0845",
        quota_name: "Rate of DeleteMessage requests",
        value: 100.0,
        adjustable: true,
        period: Some((1, "SECOND")),
        metric: None,
        description: Some(
            "The maximum number of DeleteMessage requests that can be made per second across \
             all your rooms.",
        ),
    },
    // monitoring — two rows of CloudWatch's per-API rate class: the same sentence form, the
    // same window and the same call-count series around their own operation, published with
    // opposite adjustability.
    Row {
        service_code: "monitoring",
        quota_code: "L-25E8DC37",
        quota_name: "Rate of DeleteAlarms requests",
        value: 3.0,
        adjustable: false,
        period: Some((1, "SECOND")),
        metric: Some(call_count(CLOUDWATCH_USAGE, "DeleteAlarms")),
        description: Some(
            "The maximum number of DeleteAlarms requests that you can make, per second, in \
             this account in the current region.",
        ),
    },
    Row {
        service_code: "monitoring",
        quota_code: "L-4D6041CE",
        quota_name: "Rate of PutLogAlarm requests",
        value: 3.0,
        adjustable: true,
        period: Some((1, "SECOND")),
        metric: Some(call_count(CLOUDWATCH_USAGE, "PutLogAlarm")),
        description: Some(
            "The maximum number of PutLogAlarm requests that you can make, per second, in \
             this account in the current region.",
        ),
    },
    // rds — resource planes of the account over this service's ONE-HOUR window, each under
    // its own `ResourceCount` series. The first carries the sentence the recording states
    // under its code, which counts the AURORA clusters rather than the clusters of every
    // engine; the other two carry a sentence of this catalog, pinned nowhere.
    Row {
        service_code: "rds",
        quota_code: "L-952B80B8",
        quota_name: "DB clusters",
        value: 40.0,
        adjustable: true,
        period: Some((1, "HOUR")),
        metric: Some(resource_count(RDS_USAGE, "DBClusters")),
        description: Some(
            "The maximum number of Aurora clusters allowed in this account in the current \
             Region",
        ),
    },
    Row {
        service_code: "rds",
        quota_code: "L-A399AC0B",
        quota_name: "Custom engine versions",
        value: 40.0,
        adjustable: true,
        period: Some((1, "HOUR")),
        metric: Some(resource_count(RDS_USAGE, "CustomEngineVersions")),
        description: None,
    },
    Row {
        service_code: "rds",
        quota_code: "L-7ADDB58A",
        quota_name: "Total storage for all DB instances",
        value: 100_000.0,
        adjustable: true,
        period: Some((1, "HOUR")),
        metric: Some(resource_count(RDS_USAGE, "AllocatedStorage")),
        description: None,
    },
];

/// The codes these catalogs publish whose own quota no source available here names.
///
/// Each carries a plane the sourced rows leave unpublished, marked where it is built, so the
/// code ANSWERS a row. Which plane that is, and the members of it, are a choice of this
/// catalog rather than published facts, so nothing is asserted here beyond the code resolving
/// through both reads with a name, a limit and a sentence of its own.
const RESOLVING: &[(&str, &str)] = &[
    ("emr-containers", "L-049C5440"),
    ("emr-containers", "L-10C68888"),
    ("emr-containers", "L-357C187E"),
    ("emr-containers", "L-3A14F748"),
    ("emr-containers", "L-3FB59837"),
    ("emr-containers", "L-3FBDB52A"),
    ("emr-containers", "L-417184CD"),
    ("emr-containers", "L-44D0A65F"),
    ("emr-containers", "L-478B4EF8"),
    ("emr-containers", "L-62FC3F88"),
    ("emr-containers", "L-7BA9C81C"),
    ("emr-containers", "L-7E8E6AC0"),
    ("emr-containers", "L-87C5AE74"),
    ("emr-containers", "L-8C2B4C1B"),
    ("emr-containers", "L-8D61D4A3"),
    ("emr-containers", "L-9DB0BF8E"),
    ("emr-containers", "L-A8B95F18"),
    ("emr-containers", "L-C1362F1E"),
    ("emr-containers", "L-C3B42DAF"),
    ("emr-containers", "L-C3E21E6D"),
    ("emr-containers", "L-C54DE4F3"),
    ("emr-containers", "L-D039DBDA"),
    ("emr-containers", "L-D7BA7727"),
    ("emr-containers", "L-EF7EF009"),
    ("emr-containers", "L-F2A91621"),
    ("emr-containers", "L-F61EA729"),
    ("emr-containers", "L-F8831434"),
    ("monitoring", "L-25ADBC56"),
    ("monitoring", "L-3C656869"),
    ("monitoring", "L-3C6EDDAF"),
    ("monitoring", "L-A6D89949"),
    ("monitoring", "L-C5640EA1"),
    ("rds", "L-732153D0"),
];

/// The members a row publishes, as the wire renders them.
fn published(row: &Row) -> Value {
    json!({
        "ServiceCode": row.service_code,
        "QuotaCode": row.quota_code,
        "QuotaName": row.quota_name,
        "Value": row.value,
        "Unit": "None",
        "Adjustable": row.adjustable,
        "GlobalQuota": false,
        "Period": match row.period {
            Some((value, unit)) => json!({"PeriodValue": value, "PeriodUnit": unit}),
            None => Value::Null,
        },
        "UsageMetric": match &row.metric {
            Some(metric) => metric.published(),
            None => Value::Null,
        },
    })
}

/// The same members, read off a served record.
fn served(quota: &Value) -> Value {
    json!({
        "ServiceCode": quota["ServiceCode"],
        "QuotaCode": quota["QuotaCode"],
        "QuotaName": quota["QuotaName"],
        "Value": quota["Value"],
        "Unit": quota["Unit"],
        "Adjustable": quota["Adjustable"],
        "GlobalQuota": quota["GlobalQuota"],
        "Period": quota["Period"],
        "UsageMetric": quota["UsageMetric"],
    })
}

/// The table has to span the classes a row can get wrong, or the rows below prove nothing
/// about rows of another shape.
#[test]
fn the_table_spans_the_classes_a_row_can_get_wrong() {
    let services: BTreeSet<&str> = ROWS.iter().map(|row| row.service_code).collect();
    let windows: BTreeSet<Option<(i32, &str)>> = ROWS.iter().map(|row| row.period).collect();
    let series: BTreeSet<&str> = ROWS
        .iter()
        .filter_map(|row| row.metric.as_ref().map(|metric| metric.metric_name))
        .collect();
    assert_eq!(
        (
            services.len(),
            windows.len(),
            series.len(),
            ROWS.iter().any(|row| row.metric.is_none()),
            ROWS.iter().any(|row| row.adjustable),
            ROWS.iter().any(|row| !row.adjustable),
            ROWS.iter().any(|row| row.description.is_none()),
            ROWS.iter().map(|row| row.value).fold(f64::MAX, f64::min),
            ROWS.iter().map(|row| row.value).fold(0.0, f64::max),
        ),
        (5, 3, 2, true, true, true, true, 3.0, 100_000.0),
        "case table: expected five service codes, three window shapes {windows:?}, both usage \
         series {series:?} beside unmetered rows, both adjustabilities, a sentence this \
         catalog chose, and limits spanning 3 to 100 000"
    );
}

/// RULE: the row published under a code carries the published members of the quota the
/// service publishes UNDER THAT CODE — name, limit, unit, adjustability, window and usage
/// series — and the listing and the single read report the identical record.
#[tokio::test]
async fn a_code_publishes_the_members_of_its_own_quota() {
    let engine = emulator();
    // Two Regions: a binding is a fact of the published catalog rather than of one Region's
    // view of it.
    for region in ["us-east-2", "eu-west-3"] {
        let caller = client(&engine, region);
        let mut catalogs: BTreeMap<&str, BTreeMap<String, Value>> = BTreeMap::new();

        for row in ROWS {
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});
            let quota =
                caller.ok("GetAWSDefaultServiceQuota", pair.clone()).await["Quota"].clone();
            assert_eq!(
                served(&quota),
                published(row),
                "case {case}: expected the members the service publishes under this code, got \
                 {quota}"
            );
            if let Some(description) = row.description {
                assert_eq!(
                    quota["Description"],
                    json!(description),
                    "case {case}: expected the sentence the service publishes under this code, \
                     got {}",
                    quota["Description"]
                );
            }

            let catalog = match catalogs.get(row.service_code) {
                Some(catalog) => catalog,
                None => {
                    let listed = default_quotas_by_code(&caller, row.service_code).await;
                    catalogs.entry(row.service_code).or_insert(listed)
                }
            };
            let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
                panic!("case {case}: the listing must publish a row under this code")
            });
            assert_eq!(
                listed, &quota,
                "case {case}: the listing must carry the record the single read returned, got \
                 {listed}"
            );

            // The quota is published under THAT code and no other, so a client that resolved
            // the name once reads one key for it.
            let carrying = codes_publishing(catalog, row.quota_name);
            assert_eq!(
                carrying,
                vec![&row.quota_code.to_string()],
                "case {case}: the quota is published under its own code alone, got {carrying:?}"
            );

            // The applied plane resolves the same key to the same quota while nothing is
            // applied over the default.
            let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
            for member in ["QuotaName", "Value", "Unit", "Adjustable", "Description", "Period"] {
                assert_eq!(
                    applied[member], quota[member],
                    "case {case}: the applied read must report the same {member}, got {applied}"
                );
            }
        }
    }
}

/// RULE, read from the code's end: EVERY code these catalogs publish answers a row, through
/// the listing and through the single read alike — a code that resolved to nothing would make
/// a quota that exists in AWS look nonexistent.
#[tokio::test]
async fn every_published_code_answers_a_row() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");
    let mut catalogs: BTreeMap<&str, BTreeMap<String, Value>> = BTreeMap::new();

    let every_code = ROWS
        .iter()
        .map(|row| (row.service_code, row.quota_code))
        .chain(RESOLVING.iter().copied());

    for (service_code, quota_code) in every_code {
        let case = format!("{service_code}/{quota_code}");
        let pair = json!({"ServiceCode": service_code, "QuotaCode": quota_code});
        let quota = caller.ok("GetAWSDefaultServiceQuota", pair).await["Quota"].clone();

        // A row, not a husk: the code resolves to a quota with a name, a limit and a
        // sentence of its own.
        assert_eq!(
            (
                quota["QuotaCode"].as_str(),
                quota["ServiceCode"].as_str(),
                quota["QuotaName"].as_str().map(str::is_empty),
                quota["Value"].as_f64().map(|value| value > 0.0),
                quota["Description"].as_str().map(str::is_empty),
            ),
            (
                Some(quota_code),
                Some(service_code),
                Some(false),
                Some(true),
                Some(false),
            ),
            "case {case}: the code must answer a row of its own, got {quota}"
        );

        let catalog = match catalogs.get(service_code) {
            Some(catalog) => catalog,
            None => {
                let listed = default_quotas_by_code(&caller, service_code).await;
                catalogs.entry(service_code).or_insert(listed)
            }
        };
        let listed = catalog
            .get(quota_code)
            .unwrap_or_else(|| panic!("case {case}: the listing must publish a row under this code"));
        assert_eq!(
            listed, &quota,
            "case {case}: the listing must carry the record the single read returned, got \
             {listed}"
        );
    }
}
