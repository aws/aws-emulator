// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows the `elasticmapreduce`, `elemental-inference`,
//! `entityresolution`, `frauddetector`, `gameliftstreams`, `healthlake`,
//! `iotdeviceadvisor`, `iotevents`, `iotthingsgraph` and `kendra` catalogs publish for the
//! codes whose quota a source available here states, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` reports ONE row per quota AWS
//! publishes for that service, and the row served under a `QuotaCode` carries that quota's own
//! published `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`,
//! `UsageMetric` and `Description` — never a neighbouring quota's, never a paraphrase of its
//! own text, and never no row at all. A code that resolves to nothing makes a limit a client
//! looks a quota up by look nonexistent; a re-worded sentence states a different fact about
//! the limit than AWS does (what a limit is scoped to, what the operation it throttles does,
//! or what is counted); an inverted `Adjustable` tells a client an increase can be asked for
//! where AWS offers none; and a `Value` taken from another quota reports a ceiling the
//! service does not have. Those are the faults these rows close.
//!
//! The rows below span what the rule generalises over rather than one recorded response: ten
//! service codes; per-API request rates beside a replenishment rate, per-location capacity
//! counts, counted planes of an account, of one state, of one model, of one thesaurus and of
//! one test suite, and a size; the `None` unit beside `Count/Second` and `Megabytes`;
//! adjustable rows beside hard limits; rows published over a one-second window, over the
//! five-minute window a resource count is reported on and over none; rows metered by an
//! `AWS/Usage` `CallCount`, by a `ResourceCount` and by nothing; limits from zero to a
//! billion; and rows that publish AWS's own sentence beside rows whose own sentence no source
//! available here states.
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
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `call_count`, `resource_count`) is the
//! one `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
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
    "kendra",
];

/// The `AWS/Usage` display names these services publish their usage under, which are the
/// `Service` dimension of every metered row below. Each is the dimension VALUE a client puts
/// in the query that reads the usage, never the `ServiceCode`.
const EMR_USAGE: &str = "Amazon EMR";
const GAMELIFTSTREAMS_USAGE: &str = "GameLift Streams";

/// The window a resource count is reported on, which a metered capacity row publishes as its
/// `Period`.
const RESOURCE_COUNT_WINDOW: (i64, &str) = (5, "MINUTE");

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // elasticmapreduce — one more operation of the per-API throttle class, metered by its
        // own operation's call count over the one-second window, beside the REPLENISHMENT rate
        // of the same operation: a fractional per-second figure published under a terse name of
        // its own, over no window and with no metric, and whose own sentence no source
        // available here states.
        published_row(
            "elasticmapreduce",
            "L-85BA8360",
            "The maximum number of ListInstanceFleets API requests that you can make per second.",
            5.0,
        )
        .period(1, "SECOND")
        .metered(call_count(EMR_USAGE, "ListInstanceFleets"))
        .describe(
            "The maximum number of ListInstanceFleets requests per second that you can perform \
             in this account in the current Region.",
        ),
        published_row(
            "elasticmapreduce",
            "L-C0B235E1",
            "Replenishment rate of ListInstanceFleets calls",
            0.5,
        ),
        // The step read, whose published sentence closes on what the operation it throttles
        // DOES — the sentence the catalog dropped.
        published_row(
            "elasticmapreduce",
            "L-B810434D",
            "The maximum number of DescribeStep API requests that you can make per second.",
            10.0,
        )
        .period(1, "SECOND")
        .metered(call_count(EMR_USAGE, "DescribeStep"))
        .describe(
            "The maximum number of DescribeStep requests per second that you can perform in this \
             account in the current Region. DescribeStep provides more detail about the cluster \
             step.",
        ),
        // elemental-inference — two more operations of the SUSTAINED rate class, published in
        // this service's rate unit as hard limits: the media put, counted on the feed, input and
        // stream combination, and the feed update, counted for the account.
        published_row(
            "elemental-inference",
            "L-1F2F58F1",
            "Request rate for PutMedia",
            2.0,
        )
        .fixed()
        .unit("Count/Second")
        .describe(
            "The maximum number of PutMedia requests per second that you can send for each feed, \
             input, and stream combination in the current AWS Region.",
        ),
        published_row(
            "elemental-inference",
            "L-DF377F72",
            "Request rate for UpdateFeed",
            5.0,
        )
        .fixed()
        .unit("Count/Second")
        .describe(
            "The maximum number of UpdateFeed requests per second that you can send in this \
             account in the current AWS Region.",
        ),
        // The ACTIVE FEED plane of the account, whose sentence states the feeds that may be
        // RUNNING at the same time rather than the feeds a caller may create.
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
        // entityresolution — the rate of the match-id MINT, published over no window, beside the
        // largest limit pinned here: the records one rule-based ID mapping workflow takes in.
        published_row(
            "entityresolution",
            "L-B2BB98E6",
            "Rate of GenerateMatchId API requests",
            10.0,
        )
        .describe("The maximum number of GenerateMatchId API requests per second."),
        published_row(
            "entityresolution",
            "L-6FC653B7",
            "Records per rule-based ID mapping workflow",
            1_000_000_000.0,
        )
        .describe(
            "The maximum number of records that can be processed by a rule-based ID mapping \
             workflow in this account in the current AWS Region.",
        ),
        // frauddetector — three account-wide entity planes of the counted class, every one of
        // them a hard limit at the figure this service publishes that class at: the event types,
        // whose sentence states the plane in the case its own name spells it and carries no
        // closing stop, the lists, described by the class's form, and the entity types, whose
        // own sentence no source available here states.
        published_row("frauddetector", "L-6952AC52", "EventType per account", 100.0)
            .fixed()
            .describe("Maximum number of EventType per account"),
        published_row("frauddetector", "L-889822E1", "Lists per account", 100.0)
            .fixed()
            .describe("Maximum number of lists per account."),
        published_row(
            "frauddetector",
            "L-CE9FFC2E",
            "EntityType per account",
            100.0,
        )
        .fixed(),
        // gameliftstreams — two more locations of the per-location GPU capacity class, each
        // metered by that location's own `AWS/Usage` resource count over the window those counts
        // are reported on, beside the FILES one application may hold, whose sentence states the
        // files a caller may HAVE in an application.
        published_row(
            "gameliftstreams",
            "L-CBD42650",
            "Gen6n GPUs, eu-central-1",
            0.0,
        )
        .period(RESOURCE_COUNT_WINDOW.0, RESOURCE_COUNT_WINDOW.1)
        .metered(resource_count(GAMELIFTSTREAMS_USAGE, "Gen6nGPU-EU-Central-1"))
        .describe(
            "The maximum number of Gen6n GPUs you can configure for streaming in the eu-central-1 \
             location across all stream groups in this account. Multi-tenant stream classes, such \
             as \"Gen6n_high\", support streaming more than one session per GPU.",
        ),
        published_row(
            "gameliftstreams",
            "L-E29DEEE7",
            "Gen5n GPUs, us-east-2",
            0.0,
        )
        .period(RESOURCE_COUNT_WINDOW.0, RESOURCE_COUNT_WINDOW.1)
        .metered(resource_count(GAMELIFTSTREAMS_USAGE, "Gen5nGPU-US-East-2"))
        .describe(
            "The maximum number of Gen5n GPUs you can configure for streaming in the us-east-2 \
             location across all stream groups in this account. Multi-tenant stream classes, such \
             as \"Gen5n_high\", support streaming more than one session per GPU.",
        ),
        published_row(
            "gameliftstreams",
            "L-0597376F",
            "Files per application",
            30_000.0,
        )
        .describe(
            "The maximum number of files that you can have in an application, in this account.",
        ),
        // healthlake — the per-ACCOUNT rate rows, whose names state the plane the calls are
        // counted on, beside the CSV files one transformation job may carry: a hard limit whose
        // sentence counts the CSV source files of a single bulk transformation job.
        published_row(
            "healthlake",
            "L-DD07DA73",
            "Rate of ListDataTransformationJobs requests per account",
            1.0,
        )
        .describe(
            "The maximum number of ListDataTransformationJobs requests that you can make per \
             second per account.",
        ),
        published_row(
            "healthlake",
            "L-D5D18989",
            "CSV files per transformation job",
            20.0,
        )
        .fixed()
        .describe("The maximum number of CSV source files in a single bulk transformation job."),
        // iotdeviceadvisor — three more operations of the per-API rate class, each a hard limit
        // at the class's allowance described by the class's sentence around its own operation,
        // beside the test cases of ONE test suite and the suites one account may have running at
        // once, whose own sentence no source available here states.
        published_row(
            "iotdeviceadvisor",
            "L-D87936C6",
            "Rate of ListSuiteDefinitions API requests",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of ListSuiteDefinitions API requests you can make per second.",
        ),
        published_row(
            "iotdeviceadvisor",
            "L-A9BBB1E8",
            "Rate of UpdateSuiteDefinition API requests",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of UpdateSuiteDefinition API requests you can make per second.",
        ),
        published_row(
            "iotdeviceadvisor",
            "L-C0257F24",
            "Rate of DeleteSuiteDefinition API requests",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of DeleteSuiteDefinition API requests you can make per second.",
        ),
        published_row(
            "iotdeviceadvisor",
            "L-5DB0F1ED",
            "Test cases per test suite",
            50.0,
        )
        .fixed()
        .describe("The maximum number of test cases in one test suite."),
        published_row(
            "iotdeviceadvisor",
            "L-3A1E53E8",
            "Concurrent suites per account",
            1.0,
        )
        .fixed(),
        // iotevents — the detector models counted on ONE INPUT, a hard limit whose sentence names
        // the single input its models are associated with, beside three planes of one state and
        // one alarm model whose own sentences no source available here states.
        published_row(
            "iotevents",
            "L-17157277",
            "Detector models per input",
            10.0,
        )
        .fixed()
        .describe("The maximum number of Detector models associated with a single input."),
        published_row(
            "iotevents",
            "L-52F0DBB4",
            "Maximum alarms per alarm model",
            100_000.0,
        ),
        published_row("iotevents", "L-C0F716CA", "Maximum events per state", 20.0),
        published_row(
            "iotevents",
            "L-FCDB3431",
            "Maximum transition events per state",
            20.0,
        ),
        // iotthingsgraph — five more operations of the TPS class, each published over the
        // one-second window with the terse sentence that IS the quota's own name.
        published_row(
            "iotthingsgraph",
            "L-E59F5B29",
            "TPS limit for DescribeNamespace",
            10.0,
        )
        .period(1, "SECOND")
        .describe("TPS limit for DescribeNamespace"),
        published_row(
            "iotthingsgraph",
            "L-6C64452B",
            "TPS limit for DeleteNamespace",
            10.0,
        )
        .period(1, "SECOND")
        .describe("TPS limit for DeleteNamespace"),
        published_row(
            "iotthingsgraph",
            "L-FA04A690",
            "TPS limit for GetEntities",
            10.0,
        )
        .period(1, "SECOND")
        .describe("TPS limit for GetEntities"),
        published_row(
            "iotthingsgraph",
            "L-A7AA5340",
            "TPS limit for UploadEntityDefinitions",
            10.0,
        )
        .period(1, "SECOND")
        .describe("TPS limit for UploadEntityDefinitions"),
        published_row(
            "iotthingsgraph",
            "L-0B5ED49C",
            "TPS limit for SearchSystemTemplates",
            10.0,
        )
        .period(1, "SECOND")
        .describe("TPS limit for SearchSystemTemplates"),
        // kendra — the three planes whose published sentence states what the limit is SCOPED to:
        // the string list size of one ingestion attribute, the query capacity units of one index
        // and the size of a file that can be ingested, measured in megabytes. Beside them three
        // counted planes whose own sentences no source available here states: the account's FAQs,
        // the synonym rules of one thesaurus and the enterprise edition indexes.
        published_row(
            "kendra",
            "L-5D790B76",
            "Ingestion attributes string list size",
            10.0,
        )
        .describe("The maximum string list size per ingestion attribute."),
        published_row("kendra", "L-332A3A1A", "Query capacity units", 100.0)
            .describe("The maximum number of query capacity units per index."),
        published_row("kendra", "L-C108EA1B", "File size", 50.0)
            .unit("Megabytes")
            .describe("The maximum file size, in MB, that can be ingested."),
        published_row("kendra", "L-522F5A9C", "FAQs", 30.0),
        published_row(
            "kendra",
            "L-6BFC06E7",
            "Synonym rules per thesaurus",
            10_000.0,
        ),
        published_row("kendra", "L-4704867A", "Enterprise edition indexes", 10.0).describe(
            "The maximum number of enterprise edition indexes that can be created per account.",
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
    for region in ["us-east-1", "eu-west-1"] {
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
                    // its text is pinned beyond the modelled bound it must fit, and that the row
                    // publishes one at all rather than leaving a quota AWS describes undescribed.
                    None => {
                        let served = listed["Description"].as_str().unwrap_or_default();
                        assert!(
                            !served.is_empty() && served.chars().count() <= DESCRIPTION_MAX_LENGTH,
                            "case {case}: a served sentence is published and fits the modelled \
                             bound, got {served:?}"
                        );
                    }
                }

                let carriers = codes_publishing(&catalog, row.quota_name);
                assert_eq!(
                    carriers,
                    vec![&row.quota_code.to_string()],
                    "case {case}: a quota is published under one code only, got {carriers:?}"
                );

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

/// RULE over the WHOLE `iotthingsgraph` catalog rather than the pinned rows: every row of its
/// TPS class names ONE operation, and each is published at the same transactions per second
/// over the one-second window with the sentence that IS its own name — so a row added to the
/// class later is held to the same members, and no row carries a neighbouring operation's
/// figure, window or text.
#[tokio::test]
async fn every_tps_row_carries_its_own_operation_at_the_published_rate() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");
    let catalog = default_quotas_by_code(&caller, "iotthingsgraph").await;

    let mut operations: Vec<String> = Vec::new();
    for (quota_code, quota) in &catalog {
        let case = format!("iotthingsgraph/{quota_code}");
        let name = quota["QuotaName"].as_str().unwrap_or_default();
        // The counted and measured planes of the same catalog are not what this invariant is
        // about; the breadth assertion below is what keeps the class covered.
        let Some(api_name) = name.strip_prefix("TPS limit for ") else {
            continue;
        };

        assert_eq!(
            (
                quota["Value"].clone(),
                quota["Period"].clone(),
                quota["Description"].clone()
            ),
            (
                json!(10.0),
                json!({"PeriodValue": 1, "PeriodUnit": "SECOND"}),
                json!(format!("TPS limit for {api_name}"))
            ),
            "case {case}: expected this service's published TPS figure, the one-second window \
             and the sentence that is the row's own name, got {quota}"
        );
        operations.push(api_name.to_string());
    }

    operations.sort_unstable();
    operations.dedup();
    assert!(
        operations.len() >= 18,
        "expected the class to be asserted over every throttled operation the catalog publishes, \
         got {operations:?}"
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
            && table.iter().any(|row| row.value >= 1_000_000_000.0),
        "expected the table to span the published row classes, got {} units and {} windows over \
         {} rows",
        units.len(),
        windows.len(),
        table.len()
    );
}
