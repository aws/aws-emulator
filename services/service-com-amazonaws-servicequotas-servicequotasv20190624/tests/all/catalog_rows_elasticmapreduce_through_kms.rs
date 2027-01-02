// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows the `elasticmapreduce`, `elemental-inference`, `entityresolution`,
//! `frauddetector`, `gameliftstreams`, `healthlake`, `iotdeviceadvisor`, `iotevents`,
//! `iotthingsgraph` and `kms` catalogs publish, over the wire.
//!
//! THE RULE: a row published under a `QuotaCode` carries the `QuotaName`, `Value`, `Unit`,
//! `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and `Description` of the quota AWS
//! publishes UNDER THAT CODE, and every code a service's catalog publishes answers a row. A
//! code that resolves to nothing makes a limit a client looks up by code look nonexistent; a
//! row whose `Adjustable` is inverted tells a client an increase is possible where AWS offers
//! none (or hides one AWS does offer); a row whose `Description` or `UsageMetric` is absent
//! leaves a client unable to read what the limit means or to wire the CloudWatch usage alarm
//! for it. Those are the faults these rows close.
//!
//! The table below spans what the rule generalises over rather than one recorded response: ten
//! service codes; per-API request rates beside counted resource planes, sizes, per-location
//! capacity counts and a rate shared by two operations for one key spec; the `None` unit
//! beside `Count`, `Count/Second` and `Megabytes`; adjustable rows beside hard limits; rows
//! published over a one-second window, over the five-minute window a resource count is
//! reported on and over none; rows metered by an `AWS/Usage` `CallCount`, by a
//! `ResourceCount` and by nothing; limits from zero to 30,000; and rows that publish AWS's own
//! sentence beside one whose own sentence no source available here states.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the ten
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability,
//! window, metric and text it states — which is where `src/state/quota_rows/<code>.rs` takes
//! each row from, with the per-row sources in its doc comments.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for the
//! `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `published_row`,
//! `pinned_sentence`, `served_facts`, `call_count`, `resource_count`) is the one
//! `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, default_quotas_by_code, emulator, pinned_sentence, published_row,
    resource_count, served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The ten catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "elasticmapreduce",
    "elemental-inference",
    "entityresolution",
    "frauddetector",
    "gameliftstreams",
    "healthlake",
    "iotdeviceadvisor",
    "iotevents",
    "iotthingsgraph",
    "kms",
];

/// The `AWS/Usage` display names these services publish their usage under, which are the
/// `Service` dimension of every metered row below. Each is the dimension VALUE a client puts
/// in the query that reads the usage, never the `ServiceCode`.
const EMR_USAGE: &str = "Amazon EMR";
const GAMELIFTSTREAMS_USAGE: &str = "GameLift Streams";
const KMS_USAGE: &str = "KMS";

/// The window a resource count is reported on, which a metered capacity row publishes as its
/// `Period`.
const RESOURCE_COUNT_WINDOW: (i64, &str) = (5, "MINUTE");

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // elasticmapreduce — the per-API throttle class, which this service words as the
        // sentence that states the allowance: published over the one-second window, metered by
        // its own operation's `AWS/Usage` call count and described by the sentence that names
        // the account and the Region the calls are performed in.
        published_row(
            "elasticmapreduce",
            "L-F0B1A0AC",
            "The maximum number of DeleteSecurityConfiguration API requests that you can make \
             per second.",
            5.0,
        )
        .period(1, "SECOND")
        .metered(call_count(EMR_USAGE, "DeleteSecurityConfiguration"))
        .describe(
            "The maximum number of DeleteSecurityConfiguration requests per second that you can \
             perform in this account in the current Region. DeleteSecurityConfiguration deletes \
             a security configuration.",
        ),
        // elemental-inference — the SUSTAINED rate class, published in this service's rate unit
        // as a hard limit with the per-second allowance worded before the sending, beside the
        // ACTIVE FEED plane of the account, counted in this service's count unit and published
        // as adjustable.
        published_row(
            "elemental-inference",
            "L-36DF5DC2",
            "Request rate for CreateFeed",
            5.0,
        )
        .fixed()
        .unit("Count/Second")
        .describe(
            "The maximum number of CreateFeed requests per second that you can send in this \
             account in the current AWS Region.",
        ),
        published_row(
            "elemental-inference",
            "L-6EB09740",
            "Request rate for AssociateFeed",
            5.0,
        )
        .fixed()
        .unit("Count/Second")
        .describe(
            "The maximum number of AssociateFeed requests per second that you can send in this \
             account in the current AWS Region.",
        ),
        published_row(
            "elemental-inference",
            "L-EB1E4A1B",
            "Active feeds per account",
            2.0,
        )
        .unit("Count")
        .describe(
            "The maximum number of feeds that can be actively running simultaneously in this \
             account in the current AWS Region.",
        ),
        // entityresolution — the RECORD VOLUME class, whose sentence scopes the volume to this
        // account and to the Region plane the workflow is offered on, beside the rate of the
        // match-id read.
        published_row(
            "entityresolution",
            "L-C5007B10",
            "Records per rule-based matching workflow",
            100_000_000.0,
        )
        .describe(
            "The maximum number of records that can be processed by a rule-based matching \
             workflow in this account in the current AWS Region.",
        ),
        published_row(
            "entityresolution",
            "L-1E6F8596",
            "Rate of GetMatchId API requests",
            50.0,
        )
        .describe("The maximum number of GetMatchId API requests per second."),
        // frauddetector — the TOTAL concurrency of the account, published as adjustable with
        // the sentence that class carries, beside one more row of the counted class, published
        // as a hard limit.
        published_row(
            "frauddetector",
            "L-71AAD453",
            "Total concurrent Event Type statistics update operations",
            1.0,
        )
        .describe(
            "Maximum total number of concurrent Event Type statistics update operations per \
             account.",
        ),
        published_row("frauddetector", "L-2A06444E", "Deployed model versions", 5.0)
            .fixed()
            .describe("Maximum number of deployed model versions per account."),
        // One more row of the same class, whose own published sentence no source available
        // here states, so nothing about its text is pinned: the LABELS of the account, at the
        // figure this service publishes its account-wide entity planes at.
        published_row("frauddetector", "L-D3D8860F", "Labels per account", 100.0).fixed(),
        // gameliftstreams — two more locations of the per-location GPU capacity class, each
        // metered by that location's own `AWS/Usage` resource count, published over the window
        // those counts are reported on and described by the class's two sentences.
        published_row("gameliftstreams", "L-76A9DAF1", "Gen4n GPUs, us-east-2", 0.0)
            .period(RESOURCE_COUNT_WINDOW.0, RESOURCE_COUNT_WINDOW.1)
            .metered(resource_count(GAMELIFTSTREAMS_USAGE, "Gen4nGPU-US-East-2"))
            .describe(
                "The maximum number of Gen4n GPUs you can configure for streaming in the \
                 us-east-2 location across all stream groups in this account. Multi-tenant \
                 stream classes, such as \"Gen4n_high\", support streaming more than one session \
                 per GPU.",
            ),
        published_row(
            "gameliftstreams",
            "L-6A5970BF",
            "Gen6n GPUs, ap-southeast-2",
            0.0,
        )
        .period(RESOURCE_COUNT_WINDOW.0, RESOURCE_COUNT_WINDOW.1)
        .metered(resource_count(GAMELIFTSTREAMS_USAGE, "Gen6nGPU-AP-Southeast-2"))
        .describe(
            "The maximum number of Gen6n GPUs you can configure for streaming in the \
             ap-southeast-2 location across all stream groups in this account. Multi-tenant \
             stream classes, such as \"Gen6n_high\", support streaming more than one session per \
             GPU.",
        ),
        // healthlake — the CSV planes of one transformation job, one measured in megabytes and
        // one counted as a hard limit, both described as the CSV source files of a bulk
        // transformation job, beside one more row of the rate class worded by the plane the
        // calls are counted on, which its own name states.
        published_row(
            "healthlake",
            "L-6E92BF8D",
            "Size per CSV file in a transformation job",
            50.0,
        )
        .unit("Megabytes")
        .describe(
            "The maximum size of an individual CSV source file in a bulk transformation job.",
        ),
        published_row(
            "healthlake",
            "L-D5D18989",
            "CSV files per transformation job",
            20.0,
        )
        .fixed()
        .describe("The maximum number of CSV source files in a single bulk transformation job."),
        published_row(
            "healthlake",
            "L-65C26560",
            "Rate of GetDataTransformationProfile requests per account",
            1.0,
        )
        .describe(
            "The maximum number of GetDataTransformationProfile requests that you can make per \
             second per account.",
        ),
        // iotdeviceadvisor — the suite-definition CREATE, published at the lower allowance this
        // service publishes a write path at, beside the connections one test endpoint may take:
        // both hard limits, like every row of that catalog.
        published_row(
            "iotdeviceadvisor",
            "L-72BB0AC2",
            "Rate of CreateSuiteDefinition API requests",
            1.0,
        )
        .fixed()
        .describe(
            "The maximum number of CreateSuiteDefinition API requests you can make per second.",
        ),
        published_row(
            "iotdeviceadvisor",
            "L-F9A7549C",
            "Connections per test endpoint",
            5.0,
        )
        .fixed()
        .describe("The maximum number of connections to an account-specific test endpoint."),
        // iotevents — the actions of one alarm model and the detector model versions of the
        // account, beside the alarm MESSAGE rate, which this service publishes as a hard limit:
        // `Adjustable` is the member a client decides whether an increase can be asked for at
        // all by, so it is served as AWS publishes it rather than as the adjustable most rows
        // carry.
        published_row(
            "iotevents",
            "L-EB687A61",
            "Maximum actions per alarm model",
            10.0,
        )
        .describe("The maximum number of actions allowed in an alarm model."),
        published_row("iotevents", "L-1B3BA3EE", "Detector model versions", 500.0)
            .describe("The maximum number of versions of a single detector model for this account."),
        published_row(
            "iotevents",
            "L-C4A5E0B8",
            "Maximum messages per alarm per second",
            10.0,
        )
        .fixed()
        .describe("The maximum number of messages sent in 1 second to an alarm."),
        // iotthingsgraph — two more operations of the TPS class, each published over the
        // one-second window with the terse sentence that IS the quota's own name, beside the
        // size one upload request may carry, published as a hard limit.
        published_row(
            "iotthingsgraph",
            "L-9FF7971D",
            "TPS limit for ListMappingPaths",
            10.0,
        )
        .period(1, "SECOND")
        .describe("TPS limit for ListMappingPaths"),
        published_row(
            "iotthingsgraph",
            "L-2AA3EB03",
            "TPS limit for DeleteSystemInstance",
            10.0,
        )
        .period(1, "SECOND")
        .describe("TPS limit for DeleteSystemInstance"),
        published_row("iotthingsgraph", "L-EB21B17C", "Upload request size", 1.0)
            .unit("Megabytes")
            .fixed()
            .describe("Size of a single entity upload request"),
        // kms — two more operations of the per-operation request-rate class, each metered by
        // its own call count and described by the sentence that names the interval KMS rejects
        // the rest of, beside the data-key-pair rate of one key spec: a rate SHARED by two
        // operations, so its name parenthesises the spec, its series joins the spec to the
        // operations with a hyphen, and its sentence states that the quota applies to requests
        // of that TYPE.
        published_row("kms", "L-705B9E79", "ConnectCustomKeyStore request rate", 5.0)
            .period(1, "SECOND")
            .metered(call_count(KMS_USAGE, "ConnectCustomKeyStore"))
            .describe(
                "Maximum ConnectCustomKeyStore requests per second. When you reach this quota, \
                 KMS rejects requests for this operation for the remainder of the interval.",
            ),
        published_row("kms", "L-BF3F8F1D", "ListAliases request rate", 500.0)
            .period(1, "SECOND")
            .metered(call_count(KMS_USAGE, "ListAliases"))
            .describe(
                "Maximum ListAliases requests per second. When you reach this quota, KMS rejects \
                 requests for this operation for the remainder of the interval.",
            ),
        published_row(
            "kms",
            "L-7851D255",
            "GenerateDataKeyPair (ECC_NIST_EDWARDS25519) request rate",
            100.0,
        )
        .period(1, "SECOND")
        .metered(call_count(
            KMS_USAGE,
            "GenerateDataKeyPair-ECC_NIST_EDWARDS25519",
        ))
        .describe(
            "Maximum requests per second to generate ECC_NIST_EDWARDS25519 data key pairs. This \
             shared quota applies to GenerateDataKeyPair and GenerateDataKeyPairWithoutPlaintext \
             requests for ECC_NIST_EDWARDS25519 data key pairs. When you reach this quota, KMS \
             rejects this type of request for the remainder of the interval.",
        ),
    ]
}

/// RULE: every quota these catalogs publish is served under AWS's own `QuotaCode`, with that
/// quota's own published members, from both the listing and the single default read.
#[tokio::test]
async fn each_published_row_is_served_under_its_own_quota_code() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here are
    // the service's rather than one Region's.
    for region in ["us-west-2", "ap-southeast-2"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in rows().iter().filter(|row| &row.service_code == service_code) {
                let case = format!("{region} {service_code}/{}", row.quota_code);
                let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
                    panic!(
                        "case {case}: a code this service publishes resolves to a row, got none \
                         among {:?}",
                        catalog.keys().collect::<Vec<_>>()
                    )
                });
                let wanted = row.expected_facts();
                assert_eq!(
                    served_facts(listed),
                    wanted,
                    "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
                );
                assert_eq!(
                    listed["QuotaArn"],
                    json!(format!(
                        "arn:aws:servicequotas:{region}::{service_code}/{}",
                        row.quota_code
                    )),
                    "case {case}: an AWS-default quota's ARN names the Region, the service code \
                     and the quota code, got {listed}"
                );
                match pinned_sentence(row) {
                    Some(sentence) => {
                        assert_eq!(
                            listed["Description"],
                            json!(sentence),
                            "case {case}: expected the text published under this code \
                             {sentence:?}, got {listed}"
                        );
                        assert!(
                            sentence.chars().count() <= DESCRIPTION_MAX_LENGTH,
                            "case {case}: a published text fits the modelled bound, got {} \
                             characters",
                            sentence.chars().count()
                        );
                    }
                    // No source available here states this row's own sentence, so nothing about
                    // its text is pinned beyond the modelled bound it must fit if the row
                    // publishes one at all.
                    None => {
                        let served = listed["Description"].as_str().unwrap_or_default();
                        assert!(
                            served.chars().count() <= DESCRIPTION_MAX_LENGTH,
                            "case {case}: a served sentence fits the modelled bound, got {} \
                             characters",
                            served.chars().count()
                        );
                    }
                }

                let single = caller
                    .ok(
                        "GetAWSDefaultServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": row.quota_code}),
                    )
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, listed,
                    "case {case}: the single default read returns the record the listing \
                     carries, got {single}"
                );
            }
        }
    }
}

/// RULE over the WHOLE `elasticmapreduce` catalog rather than the pinned rows: every row of
/// its per-API throttle class names ONE operation, and that row is metered by THAT operation's
/// `AWS/Usage` call count over the one-second window and opens on the sentence the class is
/// published with around the same operation — so a row added to the class later is held to the
/// same members, and no row carries a neighbouring operation's series or sentence.
#[tokio::test]
async fn every_emr_rate_row_is_metered_and_described_by_its_own_operation() {
    let engine = emulator();
    let caller = client(&engine, "eu-central-1");
    let catalog = default_quotas_by_code(&caller, "elasticmapreduce").await;

    let mut operations: Vec<String> = Vec::new();
    for (quota_code, quota) in &catalog {
        let case = format!("elasticmapreduce/{quota_code}");
        let name = quota["QuotaName"].as_str().unwrap_or_default();
        // A row of this class states the allowance as a sentence with its own operation named
        // in it; the counted planes of the same catalog are not what this invariant is about,
        // and the breadth assertion below is what keeps the class covered.
        let Some(api_name) = name
            .strip_prefix("The maximum number of ")
            .and_then(|rest| rest.strip_suffix(" API requests that you can make per second."))
        else {
            continue;
        };

        assert_eq!(
            quota["UsageMetric"],
            json!({
                "MetricNamespace": "AWS/Usage",
                "MetricName": "CallCount",
                "MetricStatisticRecommendation": "Sum",
                "MetricDimensions": {
                    "Service": EMR_USAGE,
                    "Resource": api_name,
                    "Type": "API",
                    "Class": "None",
                },
            }),
            "case {case}: expected the AWS/Usage call count of this row's own operation, got \
             {quota}"
        );
        assert_eq!(
            quota["Period"],
            json!({"PeriodValue": 1, "PeriodUnit": "SECOND"}),
            "case {case}: a request rate is published over a one-second window, got {quota}"
        );
        let sentence = quota["Description"].as_str().unwrap_or_default();
        assert!(
            sentence.starts_with(&format!(
                "The maximum number of {api_name} requests per second that you can perform in \
                 this account in the current Region."
            )),
            "case {case}: expected the class's sentence around this row's own operation, got \
             {sentence:?}"
        );
        operations.push(api_name.to_string());
    }

    operations.sort_unstable();
    operations.dedup();
    assert!(
        operations.len() >= 3,
        "expected the class to be asserted over several throttled operations, got {operations:?}"
    );
}

/// The pinned table spans the classes the rule generalises over, so a row cannot quietly drop
/// out of it.
#[test]
fn the_pinned_table_spans_the_class() {
    let table = rows();
    let mut services: Vec<&str> = table.iter().map(|row| row.service_code).collect();
    services.sort_unstable();
    services.dedup();
    let mut units: Vec<&str> = table.iter().map(|row| row.unit).collect();
    units.sort_unstable();
    units.dedup();
    let mut codes: Vec<&str> = table.iter().map(|row| row.quota_code).collect();
    codes.sort_unstable();
    codes.dedup();
    let mut windows: Vec<String> = table
        .iter()
        .filter_map(|row| row.period)
        .map(|(value, unit)| format!("{value} {unit}"))
        .collect();
    windows.sort_unstable();
    windows.dedup();

    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a pinned row from each covered catalog, got {services:?}"
    );
    assert_eq!(
        codes.len(),
        table.len(),
        "expected each pinned row to name its own quota code, got {codes:?}"
    );
    assert!(
        units.len() == 4
            && windows.len() == 2
            && table.iter().any(|row| row.period.is_none())
            && table.iter().any(|row| row.metric.is_some())
            && table.iter().any(|row| row.metric.is_none())
            && table.iter().any(|row| row.adjustable)
            && table.iter().any(|row| !row.adjustable)
            && table.iter().any(|row| pinned_sentence(row).is_some())
            && table.iter().any(|row| pinned_sentence(row).is_none())
            && table.iter().any(|row| row.value <= 0.0)
            && table.iter().any(|row| row.value >= 30_000.0),
        "expected the table to span the published row classes, got {} units and {} windows over \
         {} rows",
        units.len(),
        windows.len(),
        table.len()
    );
}
