// SPDX-License-Identifier: CC0-1.0

//! A default-quota row is published under the `QuotaCode` the service publishes that quota
//! under, and carries THAT quota's `QuotaName`, `Value`, `Unit`, `Adjustable`, `Period`,
//! `UsageMetric` and `Description` — never a neighbouring quota's — and every code the
//! service's catalog publishes answers a row.
//!
//! The rule is a property of the catalog rather than of one service code, so it is asserted
//! here over the eight catalogs whose bindings this change sourced (`application-signals`,
//! `cassandra`, `chime`, `cloudtrail`, `codedeploy`, `codepipeline`, `monitoring` and
//! `quicksight`), in three shapes:
//!
//! * BINDING — each pinned code reports its own quota's facts, through
//!   `ListAWSDefaultServiceQuotas` and through the single `GetAWSDefaultServiceQuota` read
//!   alike, in more than one Region.
//! * IDENTITY — within one catalog a code carries ONE quota: a plane whose code a sourced
//!   binding took answers that code no longer, and no quota is published twice.
//! * ADJUSTABILITY — the flag is the client-visible consequence of the row, so an increase
//!   request is accepted for an adjustable row and refused for a row published as a hard
//!   limit.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each
//! of those service codes, which states which quota a `QuotaCode` publishes and the members
//! published under it, as `src/state/quota_rows/<code>.rs` carries them. A published member
//! no source available here states is a choice of this catalog rather than a published fact,
//! so a row leaves it out of the pinning ([`Row::value`], [`Row::unit`] and
//! [`Row::description`] are `None` for such a member) and nothing is asserted about it.
//!
//! The table spans what the rule generalises over rather than the one row each cause cited:
//! eight service codes; per-API request rates and per-API throttles beside counted planes,
//! measured sizes, character lengths and a span in hours; `None` beside `Kilobytes`,
//! `Megabytes`, `Gigabytes` and `Terabytes` units; adjustable rows beside hard limits; limits
//! from 1 to 396 000; the one-second window beside rows with no window at all; and rows
//! metered by a `CallCount` beside rows metered by nothing.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `call_count`) is the one `quota_workflow.rs` owns.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, Client, Metric,
};

/// The eight catalogs this suite covers.
const SERVICE_CODES: &[&str] = &[
    "application-signals",
    "cassandra",
    "chime",
    "cloudtrail",
    "codedeploy",
    "codepipeline",
    "monitoring",
    "quicksight",
];

/// The `AWS/Usage` display names the metered rows of these catalogs are published under.
const APPLICATION_SIGNALS_USAGE: &str = "CloudWatch Application Signals";
const CLOUDTRAIL_USAGE: &str = "CloudTrail";

/// The sentence CloudTrail publishes on every row of its per-second throttle class.
const CLOUDTRAIL_THROTTLE: &str =
    "The maximum number of operation requests you can make per second without being throttled.";

/// The sentence Amazon CloudWatch Application Signals words a per-API request-rate row with.
macro_rules! application_signals_rate {
    ($api:literal) => {
        concat!(
            "The maximum number of ",
            $api,
            " requests you can make per second in this Region."
        )
    };
}

/// One published row: the code, and the facts the service publishes under it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    /// The published `Value`, where a source available here states it; `None` for a row whose
    /// quota is sourced but whose limit is not.
    value: Option<f64>,
    /// The published `Unit`, where a source available here states it.
    unit: Option<&'static str>,
    adjustable: bool,
    /// The published `Description`, where a source available here states it; `None` for a row
    /// the catalog words in its service's own voice.
    description: Option<&'static str>,
    /// `(PeriodValue, PeriodUnit)`, for a row published over a window.
    period: Option<(i32, &'static str)>,
    /// The `AWS/Usage` series the row is metered by, where it publishes one.
    metric: Option<Metric>,
}

/// One per-API request-rate row of Amazon CloudWatch Application Signals.
fn application_signals_rate_row(
    quota_code: &'static str,
    api: &'static str,
    quota_name: &'static str,
    description: &'static str,
    value: Option<f64>,
) -> Row {
    Row {
        service_code: "application-signals",
        quota_code,
        quota_name,
        value,
        unit: Some("None"),
        adjustable: true,
        description: Some(description),
        period: Some((1, "SECOND")),
        metric: Some(call_count(APPLICATION_SIGNALS_USAGE, api)),
    }
}

/// One per-API throttle row of AWS CloudTrail.
fn cloudtrail_throttle_row(
    quota_code: &'static str,
    api: &'static str,
    quota_name: &'static str,
    value: Option<f64>,
) -> Row {
    Row {
        service_code: "cloudtrail",
        quota_code,
        quota_name,
        value,
        unit: Some("None"),
        adjustable: false,
        description: Some(CLOUDTRAIL_THROTTLE),
        period: Some((1, "SECOND")),
        metric: Some(call_count(CLOUDTRAIL_USAGE, api)),
    }
}

/// The rows this suite pins, service by service.
fn rows() -> Vec<Row> {
    vec![
        // application-signals — the per-API rates the recording binds to these codes. The
        // tagging write states its own rate; the other two carry the rate of the sourced
        // sibling of their plane, so their limit is not pinned.
        application_signals_rate_row(
            "L-FCC0FB4B",
            "TagResource",
            "Rate of TagResource requests",
            application_signals_rate!("TagResource"),
            Some(5.0),
        ),
        application_signals_rate_row(
            "L-E65D4614",
            "ListTagsForResource",
            "Rate of ListTagsForResource requests",
            application_signals_rate!("ListTagsForResource"),
            None,
        ),
        application_signals_rate_row(
            "L-EA133927",
            "DeleteServiceLevelObjective",
            "Rate of DeleteServiceLevelObjective requests",
            application_signals_rate!("DeleteServiceLevelObjective"),
            None,
        ),
        // cassandra — the data point-in-time recovery may restore, in TERABYTES, beside the
        // import source size published under the code the static-data plane vacated.
        Row {
            service_code: "cassandra",
            quota_code: "L-4C49F3DB",
            quota_name: "Max amount of data restored using Point-in-time Recovery (PITR)",
            value: Some(5.0),
            unit: Some("Terabytes"),
            adjustable: true,
            description: Some(
                "The maximum size of data that can be restored using PITR within 24 hours.",
            ),
            period: None,
            metric: None,
        },
        Row {
            service_code: "cassandra",
            quota_code: "L-50DCCF0B",
            quota_name: "Max total import source size from Amazon S3",
            value: Some(15.0),
            unit: Some("Terabytes"),
            adjustable: true,
            description: Some(
                "The maximum total size of source data across all concurrent import \
                 operations per account per region.",
            ),
            period: None,
            metric: None,
        },
        // chime — a meetings-plane API rate beside two counted planes of the SDK, and the
        // media-pipeline row whose own sentence the recording states.
        Row {
            service_code: "chime",
            quota_code: "L-E79A53C7",
            quota_name: "Amazon Chime SDK meetings - ListTagsForResource API rate in requests \
                         per second",
            value: Some(20.0),
            unit: Some("None"),
            adjustable: false,
            // The recorded listing words THIS code's sentence as the requests one BURST may
            // carry rather than as the steady rate the rest of this plane's rate rows are
            // worded with, so the row carries its own published text.
            description: Some(
                "The maximum number of ListTagsForResource requests that you can send in one \
                 burst in this account in the current Region.",
            ),
            period: None,
            metric: None,
        },
        Row {
            service_code: "chime",
            quota_code: "L-9F286451",
            quota_name: "Amazon Chime SDK meetings - Concurrent meeting quota",
            value: Some(250.0),
            unit: Some("None"),
            adjustable: true,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "chime",
            quota_code: "L-32405DBA",
            quota_name: "Amazon Chime SDK SIP trunking and voice - provisioned phone numbers",
            value: Some(5.0),
            unit: Some("None"),
            adjustable: true,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "chime",
            quota_code: "L-83E6B280",
            quota_name: "Amazon Chime SDK media pipeline - Maximum Amazon Kinesis Video Stream \
                         pools",
            value: None,
            unit: Some("None"),
            adjustable: true,
            description: Some(
                "The maximum number of Amazon Kinesis Video Stream (KVS) pools that you can \
                 create. A pool contains multiple KVS streams. The total number of KVS \
                 streams that can be created is governed by the KVS service quota: Number of \
                 video streams.",
            ),
            period: None,
            metric: None,
        },
        // cloudtrail — the plane WRITES the recording publishes at ONE transaction a second,
        // each metered by its own operation's call count, beside the organization
        // deregistration whose own rate is not sourced.
        cloudtrail_throttle_row(
            "L-4964C79E",
            "StopEventDataStoreIngestion",
            "Transactions per second (TPS) for the StopEventDataStoreIngestion API",
            Some(1.0),
        ),
        cloudtrail_throttle_row(
            "L-961309DE",
            "CreateDashboard",
            "Transactions per second (TPS) for the CreateDashboard API",
            Some(1.0),
        ),
        cloudtrail_throttle_row(
            "L-865ADF4E",
            "UpdateTrail",
            "Transactions per second (TPS) for the UpdateTrail API",
            Some(1.0),
        ),
        cloudtrail_throttle_row(
            "L-9B1A1B4A",
            "UpdateChannel",
            "Transactions per second (TPS) for the UpdateChannel API",
            Some(1.0),
        ),
        cloudtrail_throttle_row(
            "L-BEA14027",
            "DeregisterOrganizationDelegatedAdmin",
            "Transactions per second (TPS) for the DeregisterOrganizationDelegatedAdmin API",
            None,
        ),
        // codedeploy — the account's applications, the in-place deployment span in HOURS and
        // the concurrent deployments of an account, each under the code the recording
        // publishes it under. Only the span's own limit is sourced.
        Row {
            service_code: "codedeploy",
            quota_code: "L-3F19B6A5",
            quota_name: "Applications associated per account per region",
            value: None,
            unit: Some("None"),
            adjustable: true,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "codedeploy",
            quota_code: "L-F0A94AA0",
            quota_name: "EC2/On-Premises in-place deployment run in hours",
            value: Some(12.0),
            unit: Some("None"),
            adjustable: false,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "codedeploy",
            quota_code: "L-AB125F0B",
            quota_name: "Concurrent deployments per account",
            value: None,
            unit: Some("None"),
            adjustable: true,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "codedeploy",
            quota_code: "L-A58C473C",
            quota_name: "Hours between the completion of a deployment and the termination of \
                         the original instances during an EC2/On-Premises blue/green \
                         deployment",
            value: Some(48.0),
            unit: Some("None"),
            adjustable: false,
            description: None,
            period: None,
            metric: None,
        },
        // codepipeline — the two action-configuration LENGTHS, counted in characters, beside
        // the four measured artifact sizes whose published sentences the recording states.
        Row {
            service_code: "codepipeline",
            quota_code: "L-182AE5D8",
            quota_name: "Action configuration key length",
            value: Some(50.0),
            unit: Some("None"),
            adjustable: false,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "codepipeline",
            quota_code: "L-6F95DA01",
            quota_name: "Action configuration value length",
            value: Some(1000.0),
            unit: Some("None"),
            adjustable: false,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "codepipeline",
            quota_code: "L-1E23CE75",
            quota_name: "Total AWS CodeCommit or GitHub source artifact size",
            value: Some(1.0),
            unit: Some("Gigabytes"),
            adjustable: false,
            description: Some(
                "The maximum size (in GB) of artifacts in a source stage that uses AWS \
                 CodeCommit or GitHub repositories",
            ),
            period: None,
            metric: None,
        },
        Row {
            service_code: "codepipeline",
            quota_code: "L-F2AD11A6",
            quota_name: "Total source artifact size for Amazon EBS deployments",
            value: Some(512.0),
            unit: Some("Megabytes"),
            adjustable: false,
            description: Some(
                "The maximum size (in MB) of artifacts in a source stage for a pipeline that \
                 uses Amazon EBS to deploy applications",
            ),
            period: None,
            metric: None,
        },
        Row {
            service_code: "codepipeline",
            quota_code: "L-F8F56C9F",
            quota_name: "Total JSON object size for Parameter Overrides",
            value: Some(1.0),
            unit: Some("Kilobytes"),
            adjustable: false,
            description: Some(
                "The maximum size (in KB) of the JSON object that can be stored in the \
                 ParameterOverrides property",
            ),
            period: None,
            metric: None,
        },
        Row {
            service_code: "codepipeline",
            quota_code: "L-DCBA35EE",
            quota_name: "Total image definitions JSON file size",
            value: Some(100.0),
            unit: Some("Kilobytes"),
            adjustable: false,
            description: Some(
                "The maximum size (in KB) of the image definitions file JSON file used in \
                 pipelines that deploy Amazon ECS containers and images",
            ),
            period: None,
            metric: None,
        },
        // monitoring — the GetMetricData datapoint rate for a request reaching further back
        // than three hours, whose published sentence states what a request may FETCH.
        Row {
            service_code: "monitoring",
            quota_code: "L-C1B4557E",
            quota_name: "Rate of GetMetricData datapoints for metrics older than three hours",
            value: Some(396_000.0),
            unit: Some("None"),
            adjustable: false,
            description: Some(
                "The maximum number of GetMetricData datapoints that you can fetch, per \
                 second, for a request with a StartTime of more than three hours in this \
                 account in the current region.",
            ),
            period: Some((1, "SECOND")),
            metric: None,
        },
        // quicksight — two rows whose published sentence the recording states: the group ARNs
        // an approval policy's configuration may name, and the size of one skill BUNDLE.
        Row {
            service_code: "quicksight",
            quota_code: "L-04458D9F",
            quota_name: "Maximum applicable groups per approval policy",
            value: Some(5.0),
            unit: Some("None"),
            adjustable: true,
            description: Some(
                "The maximum number of group ARNs that can be specified in an approval \
                 policy's ApplicableTo configuration (the groups the policy applies to).",
            ),
            period: None,
            metric: None,
        },
        Row {
            service_code: "quicksight",
            quota_code: "L-F73CB479",
            quota_name: "Maximum skill size",
            value: Some(6.0),
            unit: Some("Megabytes"),
            adjustable: false,
            description: Some("The maximum size in megabytes (MBs) of a single skill bundle."),
            period: None,
            metric: None,
        },
    ]
}

/// The planes a sourced binding took to another code, with the code they left: the row a
/// client reads there is the quota the service publishes under it, never the displaced plane.
///
/// SOURCE: none for the displaced plane's own code — that is why it is published under no row
/// or under the code the binding vacated. What is asserted is that the code it LEFT no longer
/// answers it.
const DISPLACED: &[(&str, &str, &str)] = &[
    ("cassandra", "L-4C49F3DB", "Max number of tables per AWS Region"),
    ("cassandra", "L-5823D982", "Max number of columns per table"),
    (
        "cloudtrail",
        "L-4964C79E",
        "Transactions per second (TPS) for the DescribeTrails API",
    ),
    (
        "cloudtrail",
        "L-961309DE",
        "Transactions per second (TPS) for the PutAuditEvents API",
    ),
    (
        "cloudtrail",
        "L-865ADF4E",
        "Transactions per second (TPS) for the RemoveTags API",
    ),
    (
        "cloudtrail",
        "L-9B1A1B4A",
        "Transactions per second (TPS) for the GetResourcePolicy API",
    ),
    (
        "cloudtrail",
        "L-BEA14027",
        "Transactions per second (TPS) for the StartDashboardRefresh API",
    ),
    (
        "codedeploy",
        "L-3F19B6A5",
        "Concurrent deployments in an AWS account",
    ),
    ("codedeploy", "L-F0A94AA0", "Revisions kept for an application"),
    ("codedeploy", "L-AB125F0B", "Hours a deployment can run"),
    ("codepipeline", "L-182AE5D8", "Total V2 type pipelines"),
    ("codepipeline", "L-6F95DA01", "Total conditions per stage"),
];

/// Every catalog this suite covers, each indexed by its rows' `QuotaCode`.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, Value>> {
    let mut catalogs = BTreeMap::new();
    for service_code in SERVICE_CODES {
        catalogs.insert(*service_code, default_quotas_by_code(caller, service_code).await);
    }
    catalogs
}

/// The members of `record` a pinned row states a published value for, as one comparable value.
fn facts(record: &Value, row: &Row) -> Value {
    let mut facts = json!({
        "QuotaName": record["QuotaName"],
        "Adjustable": record["Adjustable"],
        "GlobalQuota": record["GlobalQuota"],
        "Period": record.get("Period").cloned().unwrap_or(Value::Null),
        "UsageMetric": record.get("UsageMetric").cloned().unwrap_or(Value::Null),
    });
    if row.unit.is_some() {
        facts["Unit"] = record["Unit"].clone();
    }
    if row.value.is_some() {
        facts["Value"] = record["Value"].clone();
    }
    if row.description.is_some() {
        facts["Description"] = record.get("Description").cloned().unwrap_or(Value::Null);
    }
    facts
}

/// What those members must read for `row`.
fn expected_facts(row: &Row) -> Value {
    let mut facts = json!({
        "QuotaName": row.quota_name,
        "Adjustable": row.adjustable,
        // Every quota of these catalogs is published per Region, never account-wide.
        "GlobalQuota": false,
        "Period": row.period.map_or(Value::Null, |(value, unit)| json!({
            "PeriodValue": value,
            "PeriodUnit": unit,
        })),
        "UsageMetric": row
            .metric
            .as_ref()
            .map_or(Value::Null, |metric| metric.published()),
    });
    if let Some(unit) = row.unit {
        facts["Unit"] = json!(unit);
    }
    if let Some(value) = row.value {
        facts["Value"] = json!(value);
    }
    if let Some(description) = row.description {
        facts["Description"] = json!(description);
    }
    facts
}

/// A code the service publishes resolves to its OWN quota's row, in the listing and in the
/// single read alike, in every Region the catalog is published at.
#[tokio::test]
async fn a_rebound_code_resolves_to_its_own_quota() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region and only the ARN's Region
    // segment may differ between them.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        let catalogs = catalogs(&caller).await;

        for row in &rows() {
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let wanted = expected_facts(row);

            let listed = catalogs[row.service_code]
                .get(row.quota_code)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case}: a code this service publishes resolves to a row, got none \
                         among {:?}",
                        catalogs[row.service_code].keys().collect::<Vec<_>>()
                    )
                });
            assert_eq!(
                facts(listed, row),
                wanted,
                "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
            );
            assert_eq!(
                listed["QuotaArn"],
                json!(format!(
                    "arn:aws:servicequotas:{region}::{}/{}",
                    row.service_code, row.quota_code
                )),
                "case {case}: an AWS default quota's ARN names the Region, the service code \
                 and the quota code, got {listed}"
            );

            let single = caller
                .ok(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
                )
                .await["Quota"]
                .clone();
            assert_eq!(
                facts(&single, row),
                wanted,
                "case {case} in GetAWSDefaultServiceQuota: expected {wanted}, got {single}"
            );
        }
    }
}

/// One code carries one quota and one quota is published under one code: a plane a sourced
/// binding moved answers its old code no longer, and no catalog publishes a name twice.
#[tokio::test]
async fn a_displaced_plane_leaves_the_code_it_moved_off() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");
    let catalogs = catalogs(&caller).await;

    for (service_code, quota_code, displaced) in DISPLACED {
        let case = format!("{service_code}/{quota_code}");
        let row = catalogs[service_code]
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the published catalog must carry this code"));
        assert_ne!(
            row["QuotaName"].as_str(),
            Some(*displaced),
            "case {case}: expected the quota this service publishes under this code rather \
             than the displaced {displaced:?}, got {row}"
        );
    }

    for service_code in SERVICE_CODES {
        for (code, quota) in &catalogs[service_code] {
            let name = quota["QuotaName"].as_str().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "case {service_code}/{code}: expected the quota's own name, got {quota}"
            );
            let carriers = codes_publishing(&catalogs[service_code], name);
            assert_eq!(
                carriers,
                vec![code],
                "case {service_code} {name:?}: one quota is published under one code, got \
                 {carriers:?}"
            );
        }
    }
}

/// `Adjustable` is the client-visible consequence of a row: an adjustable quota records an
/// increase for its own code, a row published as a hard limit refuses one.
#[tokio::test]
async fn adjustability_governs_whether_an_increase_is_accepted() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");
    let catalogs = catalogs(&caller).await;

    for row in &rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let served = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| panic!("case {case}: the published catalog must carry this code"));
        // Above the value in force, so the refusal under test is the adjustability one rather
        // than the "not above the value in force" one.
        let desired = served["Value"].as_f64().unwrap_or(1.0) * 2.0;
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
                    recorded["DesiredValue"].clone()
                ),
                (json!(row.quota_code), json!(desired)),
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

/// A guard on the TABLE rather than on the emulator: it must span the class the rule is
/// about, or the assertions over it would be one shape of row repeated. It fails only if a
/// later edit narrows the table.
#[test]
fn the_pinned_table_spans_the_class() {
    let rows = rows();

    let services: BTreeSet<&str> = rows.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    let units: BTreeSet<Option<&str>> = rows.iter().map(|row| row.unit).collect();
    assert!(
        units.len() >= 5,
        "expected the table to span the units a measured plane is published in, got {units:?}"
    );

    let windows: BTreeSet<Option<(i32, &str)>> = rows.iter().map(|row| row.period).collect();
    assert!(
        windows.len() >= 2,
        "expected the table to span the one-second window and no window at all, got {windows:?}"
    );

    assert!(
        rows.iter()
            .any(|row| row.metric.as_ref().is_some_and(|m| m.metric_name == "CallCount"))
            && rows.iter().any(|row| row.metric.is_none()),
        "expected the table to span the series a row is metered by"
    );

    assert!(
        rows.iter().any(|row| row.adjustable) && rows.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );

    let limits: BTreeSet<u64> = rows
        .iter()
        .filter_map(|row| row.value.map(|value| value as u64))
        .collect();
    assert!(
        limits.len() >= 8 && limits.contains(&1) && limits.contains(&396_000),
        "expected the table to span the magnitudes a published limit takes, got {limits:?}"
    );

    let sourced_sentences = rows.iter().filter(|row| row.description.is_some()).count();
    assert!(
        sourced_sentences >= 10,
        "expected the table to pin the published sentence of at least ten rows, got \
         {sourced_sentences}"
    );
}
