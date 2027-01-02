// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows the `elasticmapreduce`, `elemental-inference`,
//! `entityresolution`, `frauddetector`, `gameliftstreams`, `healthlake`,
//! `iotdeviceadvisor`, `iotevents` and `iotthingsgraph` catalogs publish, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` reports ONE row per quota
//! AWS publishes for that service, and the row served under a `QuotaCode` carries that
//! quota's own published `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`,
//! `Period`, `UsageMetric` and `Description` — never a neighbouring quota's, and never a
//! paraphrase of its own text. A quota a service publishes that answers no code at all makes
//! a limit a client resolves by `QuotaCode` look nonexistent; a row whose sentence is
//! re-worded states a different fact about the limit than AWS does. Both are the faults
//! these rows close.
//!
//! The rows below span what the rule generalises over rather than one recorded response:
//! nine service codes; counted account planes beside planes counted on one model, one feed,
//! one detector, one data store and one namespace; per-API request rates beside burst
//! allowances, sustained rates, per-location capacity counts and sizes; the `None` unit
//! beside `Count`, `Count/Second`, `Megabytes`, `Gigabytes`, `Kilobytes` and `Seconds`;
//! adjustable rows beside hard limits; rows published over a one-second window, over the
//! five-minute window a resource count is reported on and over none; limits from zero to
//! 250,000,000; and rows that publish AWS's own sentence beside rows whose own sentence no
//! source available here states.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the nine
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability,
//! window, metric and text it states — which is where `src/state/quota_rows/<code>.rs` takes
//! each row from, with the per-row sources in its doc comments.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for the
//! `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `resource_count`) is the one
//! `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The nine catalogs this suite reads.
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
];

/// The `AWS/Usage` display name Amazon GameLift Streams publishes its capacity counts
/// under, which is the `Service` dimension of every metered row below. It is the dimension
/// VALUE a client puts in the query that reads the usage, never the `ServiceCode`.
const GAMELIFTSTREAMS_USAGE: &str = "GameLift Streams";

/// The `AWS/Usage` display name Amazon EMR publishes its call counts under, which is the
/// `Service` dimension of every metered row of that catalog.
const EMR_USAGE: &str = "Amazon EMR";

/// The window a resource count is reported on, which such a row publishes as its `Period`.
const RESOURCE_COUNT_WINDOW: (i64, &str) = (5, "MINUTE");

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // elasticmapreduce — the per-API throttle class, which this service words as the
        // SENTENCE that states the allowance with the operation named in it, published over
        // the one-second window at two different rates, beside the clusters an account may
        // have active, the one row of this catalog AWS keys on a code of its own rather than
        // in the `L-` namespace.
        published_row(
            "elasticmapreduce",
            "L-27ABC861",
            "The maximum number of ListReleaseLabels API requests that you can make per second.",
            5.0,
        )
        .period(1, "SECOND")
        .metered(call_count(EMR_USAGE, "ListReleaseLabels"))
        .describe(
            "The maximum number of ListReleaseLabels requests per second that you can perform in \
             this account in the current Region. ListReleaseLabels retrieves release labels of \
             Amazon EMR services in the region.",
        ),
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
        published_row("elasticmapreduce", "ActiveClusters", "Active clusters", 100.0),
        // elemental-inference — the SUSTAINED request rates, published in this service's
        // rate unit as hard limits, beside the burst allowance of the feed listing and the
        // OUTPUT plane of one feed, whose sentences name the plane each is counted on: the
        // account for a feed-lifecycle operation, the feed, input and output combination for
        // the metadata read, and the feed itself for the output count.
        published_row(
            "elemental-inference",
            "L-EC59C32F",
            "Request rate for DeleteFeed",
            5.0,
        )
        .fixed()
        .unit("Count/Second")
        .describe(
            "The maximum number of DeleteFeed requests per second that you can send in this \
             account in the current AWS Region.",
        ),
        published_row(
            "elemental-inference",
            "L-4B8FC9D2",
            "Request rate for GetMetadata",
            2.0,
        )
        .fixed()
        .unit("Count/Second")
        .describe(
            "The maximum number of GetMetadata requests per second that you can send for each \
             feed, input, and output combination in the current AWS Region.",
        ),
        published_row(
            "elemental-inference",
            "L-9AF5ADD6",
            "Request rate for ListFeeds, in a burst",
            30.0,
        )
        .fixed()
        .unit("Count")
        .describe(
            "The maximum number of ListFeeds requests that you can send in one burst in this \
             account in the current AWS Region.",
        ),
        published_row(
            "elemental-inference",
            "L-AEBDDE2A",
            "Request rate for GetMetadata, in a burst",
            5.0,
        )
        .fixed()
        .unit("Count")
        .describe(
            "The maximum number of GetMetadata requests that you can send in one burst for each \
             feed, input, and output combination in the current AWS Region.",
        ),
        published_row(
            "elemental-inference",
            "L-BD07C863",
            "Total outputs per feed",
            30.0,
        )
        .fixed()
        .unit("Count")
        .describe(
            "The maximum number of outputs that you can create per feed in this account in the \
             current AWS Region.",
        ),
        // entityresolution — the record volumes of the two PROVIDER workflows, the largest
        // limits pinned here: published as adjustable counts over no window.
        published_row(
            "entityresolution",
            "L-973E8499",
            "Records per provider ID mapping workflow",
            250_000_000.0,
        ),
        published_row(
            "entityresolution",
            "L-D806D7C1",
            "Records per provider service-based matching workflow",
            100_000_000.0,
        )
        .describe(
            "The maximum number of records that can be processed by a provider service-based \
             matching workflow in this account in the current AWS Region.",
        ),
        // frauddetector — the versions of ONE detector and the trainings of ONE model,
        // counted on the resource rather than on the account, the account-wide training
        // concurrency and the two SIZE planes, each with the sentence AWS publishes under its
        // own code, beside the prediction rate, the one row of this catalog AWS publishes as
        // adjustable and whose own sentence no source available here states.
        published_row("frauddetector", "L-10D6B82C", "Versions per detector", 100.0)
            .fixed()
            .describe("Maximum number of draft versions per detector."),
        published_row(
            "frauddetector",
            "L-46EB4650",
            "Concurrent training jobs per model",
            1.0,
        )
        .fixed()
        .describe("Maximum number of concurrent training jobs per model."),
        published_row(
            "frauddetector",
            "L-9729D5BB",
            "Total concurrent training jobs",
            3.0,
        )
        .fixed()
        .describe("Maximum total number of concurrent training jobs per account."),
        published_row("frauddetector", "L-FD6E2577", "Training data size", 5.0)
            .fixed()
            .unit("Gigabytes")
            .describe("Maximum size of Fraud Detector model training data."),
        published_row(
            "frauddetector",
            "L-B866C3AA",
            "Size of GetPrediction requests",
            256.0,
        )
        .fixed()
        .unit("Kilobytes")
        .describe("Maximum size of payload per GetPrediction API call."),
        published_row(
            "frauddetector",
            "L-7D855745",
            "Rate of GetPrediction requests",
            200.0,
        )
        .describe("Maximum number of GetPrediction API calls that you can make per second."),
        // gameliftstreams — the per-location GPU capacity of two stream classes, each metered
        // by that location's own `AWS/Usage` resource count and published over the window
        // those counts are reported on, beside the SIZE one application may take.
        published_row(
            "gameliftstreams",
            "L-9CFB776D",
            "Gen5n GPUs, ap-northeast-1",
            0.0,
        )
        .period(RESOURCE_COUNT_WINDOW.0, RESOURCE_COUNT_WINDOW.1)
        .metered(resource_count(
            GAMELIFTSTREAMS_USAGE,
            "Gen5nGPU-AP-Northeast-1",
        ))
        .describe(
            "The maximum number of Gen5n GPUs you can configure for streaming in the \
             ap-northeast-1 location across all stream groups in this account. Multi-tenant \
             stream classes, such as \"Gen5n_high\", support streaming more than one session per \
             GPU.",
        ),
        published_row("gameliftstreams", "L-3EEB31F4", "Gen6n GPUs, us-east-1", 0.0)
            .period(RESOURCE_COUNT_WINDOW.0, RESOURCE_COUNT_WINDOW.1)
            .metered(resource_count(GAMELIFTSTREAMS_USAGE, "Gen6nGPU-US-East-1"))
            .describe(
                "The maximum number of Gen6n GPUs you can configure for streaming in the \
                 us-east-1 location across all stream groups in this account. Multi-tenant \
                 stream classes, such as \"Gen6n_high\", support streaming more than one session \
                 per GPU.",
            ),
        published_row(
            "gameliftstreams",
            "L-3E4E3BE1",
            "Application size (GiB)",
            100.0,
        )
        .describe(
            "The maximum total size (in GiB) of an application, in this account. Note that a \
             gibibyte (GiB) equals 1024*1024*1024 bytes.",
        ),
        // The FILES one application may hold: a count of what the application contains, whose
        // own published sentence no source available here states, so nothing about its text is
        // pinned.
        published_row("gameliftstreams", "L-0597376F", "Files per application", 30_000.0),
        // healthlake — the per-DATA-STORE rate of the bulk-delete read, worded by the plane
        // the calls are counted on, beside the C-CDA file size of a synchronous conversion
        // and the transformation profiles an account may hold.
        published_row(
            "healthlake",
            "L-D16BCD46",
            "Rate of DescribeFHIRBulkDeleteJob requests per data store",
            10.0,
        )
        .describe(
            "The maximum number of DescribeFHIRBulkDeleteJob requests that you can make per \
             second per data store.",
        ),
        published_row(
            "healthlake",
            "L-89013F06",
            "Maximum C-CDA file size for sync conversion",
            1.0,
        )
        .unit("Megabytes")
        .describe("The maximum size of a C-CDA input in a synchronous conversion request."),
        published_row(
            "healthlake",
            "L-BDA4CDD8",
            "Number of transformation profiles per account",
            20.0,
        )
        .fixed()
        .describe("The maximum number of transformation profiles per account."),
        // iotdeviceadvisor — three more operations of the per-API rate class, every one of
        // them a hard limit described by the class's sentence around its own operation,
        // beside the devices one TEST SUITE RUN may have connected at once, which is the
        // plane the sentence published under that code states.
        published_row(
            "iotdeviceadvisor",
            "L-038F5083",
            "Rate of TagResource API requests",
            10.0,
        )
        .fixed()
        .describe("The maximum number of TagResource API requests you can make per second."),
        published_row(
            "iotdeviceadvisor",
            "L-AB741764",
            "Rate of ListTestCases API requests",
            10.0,
        )
        .fixed()
        .describe("The maximum number of ListTestCases API requests you can make per second."),
        published_row(
            "iotdeviceadvisor",
            "L-E1EAD877",
            "Rate of GetSuiteRunReport API requests",
            10.0,
        )
        .fixed()
        .describe("The maximum number of GetSuiteRunReport API requests you can make per second."),
        published_row(
            "iotdeviceadvisor",
            "L-814F086E",
            "Concurrently connected devices",
            1.0,
        )
        .fixed()
        .describe(
            "The maximum number of test devices that can be concurrently connected per test \
             suite run.",
        ),
        // iotevents — the INPUT plane of the account and the state variables of one detector
        // model definition, each described by the form this service words that plane with,
        // beside the trigger expressions, the alarm message rate and the shortest timer a
        // model may set, which this service publishes measured in seconds as a hard limit.
        published_row("iotevents", "L-C031B6B8", "Inputs", 50.0)
            .describe("The maximum number of inputs for this account."),
        published_row(
            "iotevents",
            "L-46EA5101",
            "State variables per detector model definition",
            50.0,
        )
        .describe("The maximum number of state variables in a detector model definition."),
        published_row("iotevents", "L-BE1D061A", "Trigger expressions", 20.0)
            .describe("The maximum number of trigger expressions per state"),
        published_row(
            "iotevents",
            "L-C4A5E0B8",
            "Maximum messages per alarm per second",
            10.0,
        )
        .fixed()
        .describe("The maximum number of messages sent in 1 second to an alarm."),
        published_row("iotevents", "L-D86BAB00", "Minimum timer duration", 60.0)
            .unit("Seconds")
            .describe("The smallest duration a detector model timer can be set (in seconds)."),
        // iotthingsgraph — four more operations of the TPS class, each published over the
        // one-second window with the terse sentence that IS the quota's own name, beside the
        // size one upload request may carry.
        published_row(
            "iotthingsgraph",
            "L-B8ACA268",
            "TPS limit for AssociateEntityToThing",
            10.0,
        )
        .period(1, "SECOND")
        .describe("TPS limit for AssociateEntityToThing"),
        published_row(
            "iotthingsgraph",
            "L-74BF2A1A",
            "TPS limit for GetNamespaceDeletionStatus",
            10.0,
        )
        .period(1, "SECOND")
        .describe("TPS limit for GetNamespaceDeletionStatus"),
        published_row(
            "iotthingsgraph",
            "L-E286E5D0",
            "TPS limit for GetSystemInstance",
            10.0,
        )
        .period(1, "SECOND")
        .describe("TPS limit for GetSystemInstance"),
        published_row(
            "iotthingsgraph",
            "L-19877104",
            "TPS limit for SearchFlowExecutions",
            10.0,
        )
        .period(1, "SECOND")
        .describe("TPS limit for SearchFlowExecutions"),
        published_row("iotthingsgraph", "L-EB21B17C", "Upload request size", 1.0)
            .unit("Megabytes")
            .fixed()
            .describe("Size of a single entity upload request"),
    ]
}

/// RULE: every quota these catalogs publish is served under AWS's own `QuotaCode`, with that
/// quota's own published members, from both the listing and the single default read, at
/// every endpoint the catalog is published at.
#[tokio::test]
async fn each_published_row_is_served_under_its_own_quota_code() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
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
                    // No source available here states this row's own sentence, so nothing
                    // about its text is pinned beyond the modelled bound it must fit if the
                    // row publishes one at all.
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

/// RULE: a code read out of the default catalog is the key the value in force resolves
/// under, and `Adjustable` governs whether an increase may be asked for it at all — the
/// client-visible consequence of the member.
#[tokio::test]
async fn the_applied_read_and_an_increase_follow_the_published_row() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});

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
            "case {case}: the applied read resolves the same quota at its published default, got \
             {applied}"
        );

        let increase = json!({
            "ServiceCode": row.service_code,
            "QuotaCode": row.quota_code,
            // Above the published default, so the only refusal under test is the
            // adjustability one.
            "DesiredValue": row.value + 1.0,
        });
        if row.adjustable {
            let recorded = caller.ok("RequestServiceQuotaIncrease", increase).await
                ["RequestedQuota"]
                .clone();
            assert_eq!(
                (
                    recorded["QuotaCode"].clone(),
                    recorded["DesiredValue"].clone()
                ),
                (json!(row.quota_code), json!(row.value + 1.0)),
                "case {case}: an adjustable quota records the increase for its own code, got \
                 {recorded}"
            );
        } else {
            let (status, error) = caller.refused("RequestServiceQuotaIncrease", increase).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota published as a hard limit refuses an increase"
            );
        }
    }
}

/// RULE over the WHOLE catalog of each of these services rather than the pinned rows: each
/// publishes a NON-EMPTY default-quota set whose every row is reachable under its own code —
/// the single default read returns the record the listing carries, the ARN names that code,
/// and no two rows of one catalog publish the same quota — so a code a client reads out of
/// the listing is a usable key rather than a label.
#[tokio::test]
async fn every_row_of_these_catalogs_is_reachable_under_its_own_code() {
    let engine = emulator();
    let region = "eu-west-1";
    let caller = client(&engine, region);

    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let mut names: Vec<&str> = Vec::new();
        for (code, quota) in &catalog {
            let case = format!("{service_code}/{code}");
            assert_eq!(
                quota["QuotaArn"],
                json!(format!(
                    "arn:aws:servicequotas:{region}::{service_code}/{code}"
                )),
                "case {case}: a row's ARN names the Region, the service code and its own quota \
                 code, got {quota}"
            );

            let pair = json!({"ServiceCode": service_code, "QuotaCode": code});
            let single = caller.ok("GetAWSDefaultServiceQuota", pair).await["Quota"].clone();
            assert_eq!(
                &single, quota,
                "case {case}: the single default read returns the record the listing carries, \
                 got {single}"
            );
            names.push(quota["QuotaName"].as_str().unwrap_or_default());
        }

        let published = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            published,
            "case {service_code}: a quota is published under one code only, got {published} rows \
             naming {} quotas",
            names.len()
        );
    }
}

/// The pinned table spans the classes the rule generalises over, so a row cannot quietly
/// drop out of it.
#[test]
fn the_pinned_table_spans_the_class() {
    let table = rows();
    let mut services: Vec<&str> = table.iter().map(|row| row.service_code).collect();
    services.sort_unstable();
    services.dedup();
    let mut units: Vec<&str> = table.iter().map(|row| row.unit).collect();
    units.sort_unstable();
    units.dedup();
    let mut names: Vec<&str> = table.iter().map(|row| row.quota_name).collect();
    names.sort_unstable();
    names.dedup();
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
        names.len(),
        table.len(),
        "expected each pinned row to name its own quota, got {names:?}"
    );
    assert!(
        units.len() == 7
            && windows.len() == 2
            && table.iter().any(|row| row.period.is_none())
            && table.iter().any(|row| row.metric.is_some())
            && table.iter().any(|row| row.metric.is_none())
            && table.iter().any(|row| row.adjustable)
            && table.iter().any(|row| !row.adjustable)
            && table.iter().any(|row| pinned_sentence(row).is_some())
            && table.iter().any(|row| pinned_sentence(row).is_none())
            && table.iter().any(|row| row.value <= 0.0)
            && table.iter().any(|row| row.value >= 250_000_000.0),
        "expected the table to span the published row classes, got {} units and {} windows over \
         {} rows",
        units.len(),
        windows.len(),
        table.len()
    );
}
