// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows the `cloudtrail`, `directconnect`, `emr-containers`,
//! `iottwinmaker`, `ivschat`, `monitoring`, `rds` and `ses` catalogs publish under the
//! `QuotaCode`s their recorded listings bind, over the wire.
//!
//! THE RULE: for one `ServiceCode`, `ListAWSDefaultServiceQuotas` publishes the set of
//! `QuotaCode`s AWS publishes, and the row served under a code carries the `QuotaName`,
//! `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and `Description`
//! AWS publishes UNDER THAT CODE — never a neighbouring quota's, never a paraphrase of the
//! sentence AWS publishes, and never nothing at all for a code AWS publishes a quota under.
//! A row's measurement block follows the row's CLASS: an API-rate row is published over the
//! window the rate is measured on and metered by that API's `AWS/Usage` `CallCount`, summed,
//! under the `API` usage type, while a counted plane is metered by that plane's
//! `ResourceCount`, at its `Maximum`, under the `Resource` usage type and over the window
//! those counts are published over — and the `Resource` dimension of either is the series
//! CloudWatch publishes that usage under, which is the value a client puts in the
//! `GetMetricData` query it builds from the row.
//!
//! The rows below span what the rule generalises over rather than one recorded response:
//! eight service codes; rate rows beside counted planes beside measured quotas; four windows
//! (one second, one hour, five minutes, and none at all); adjustable rows beside hard limits;
//! rows metered by a call count beside rows metered by a resource count beside rows metered
//! by nothing; a row published in `Milliseconds` and one in `Megabytes` beside plain counts;
//! limits from 1 to 100 000; and rows whose own published sentence no source available here
//! states, which pin nothing about their text beyond the modelled bound.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the eight
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability,
//! window, metric and text it states — which is where `src/state/quota_rows/<code>.rs` takes
//! each row from. `smithy_query(query="shape", shape="ServiceQuota")` for the modelled
//! members and for the `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `call_count`, `resource_count`) is the
//! one `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The eight catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "cloudtrail",
    "directconnect",
    "emr-containers",
    "iottwinmaker",
    "ivschat",
    "monitoring",
    "rds",
    "ses",
];

/// The `AWS/Usage` DISPLAY names these services' usage is published under, which are the
/// `Service` dimension of every metered row of their catalogs.
const CLOUDTRAIL_USAGE: &str = "CloudTrail";
const DIRECT_CONNECT_USAGE: &str = "Direct Connect";
const EMR_CONTAINERS_USAGE: &str = "EMR Containers";
const IVSCHAT_USAGE: &str = "IVSChat";
const CLOUDWATCH_USAGE: &str = "CloudWatch";
const RDS_USAGE: &str = "RDS";
const SES_USAGE: &str = "SES";

/// The sentence CloudTrail publishes on every row of its per-API throttle class, which names
/// the throttle rather than the operation it throttles.
const CLOUDTRAIL_THROTTLE_SENTENCE: &str =
    "The maximum number of operation requests you can make per second without being throttled.";

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // cloudtrail — the EVENT DATA STORE plane of the Region, a counted plane metered by
        // the resource count of the store resource over the window those counts are published
        // on, beside two rows of this service's per-API throttle class whose `Resource`
        // dimension names the same operation their name does, and the CHANNEL plane at the
        // limit the recording states for its code.
        published_row("cloudtrail", "L-FAC66D2D", "Event data stores", 10.0)
            .fixed()
            .period(5, "MINUTE")
            .metered(resource_count(CLOUDTRAIL_USAGE, "EventDataStore"))
            .describe(
                "The maximum number of event data stores per region. This includes \
                 single-Region event data stores for the Region, multi-Region event data \
                 stores across all AWS Regions, and organization event data stores. In \
                 shadow regions, to get the latest resource count metric, call the \
                 ListEventDataStores API.",
            ),
        published_row(
            "cloudtrail",
            "L-D0872747",
            "Transactions per second (TPS) for the ListQueries API",
            10.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(CLOUDTRAIL_USAGE, "ListQueries"))
        .describe(CLOUDTRAIL_THROTTLE_SENTENCE),
        published_row(
            "cloudtrail",
            "L-82338BB4",
            "Transactions per second (TPS) for the UpdateEventDataStore API",
            1.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(CLOUDTRAIL_USAGE, "UpdateEventDataStore"))
        .describe(CLOUDTRAIL_THROTTLE_SENTENCE),
        published_row("cloudtrail", "L-422D51DD", "Channels", 25.0)
            .fixed()
            .period(5, "MINUTE")
            .metered(resource_count(CLOUDTRAIL_USAGE, "Channel"))
            .describe(
                "This quota applies to channels used for CloudTrail Lake integrations with \
                 event sources outside of AWS, and does not apply to service-linked channels.",
            ),
        // The TRAIL plane of the Region: a counted plane of the same class, published over the
        // window those counts are reported on. Its own sentence and series no source available
        // here states, so the row carries the class's and this suite pins neither the text nor
        // more of the series than the class fixes.
        published_row("cloudtrail", "L-1568E18E", "Trails", 5.0)
            .fixed()
            .period(5, "MINUTE")
            .metered(resource_count(CLOUDTRAIL_USAGE, "Trail")),
        // directconnect — the Direct Connect GATEWAY plane of the account, metered by the
        // resource count of the gateway resource with the sentence the recording states under
        // the code, which names the service in full.
        published_row(
            "directconnect",
            "L-62B7491E",
            "Direct Connect gateways per account",
            200.0,
        )
        .fixed()
        .period(5, "MINUTE")
        .metered(resource_count(DIRECT_CONNECT_USAGE, "DirectConnectGateway"))
        .describe("The maximum number of AWS Direct Connect gateways per account."),
        // emr-containers — the two planes of this service's API throttle, each metered by that
        // operation's own call count and published over no window: the SUSTAINED rate, at the
        // rate the recording states per operation, and the BURST allowance at the figure the
        // class carries.
        published_row(
            "emr-containers",
            "L-C321754F",
            "DescribeJobRun API throttle rate quota",
            20.0,
        )
        .metered(call_count(EMR_CONTAINERS_USAGE, "DescribeJobRun"))
        .describe(
            "The maximum number of DescribeJobRun API requests can be processed per second in \
             this account in the current Region.",
        ),
        published_row(
            "emr-containers",
            "L-DB01B55A",
            "CreateJobTemplate API throttle rate quota",
            1.0,
        )
        .metered(call_count(EMR_CONTAINERS_USAGE, "CreateJobTemplate"))
        .describe(
            "The maximum number of CreateJobTemplate API requests can be processed per second \
             in this account in the current Region.",
        ),
        published_row(
            "emr-containers",
            "L-7AA0FF83",
            "CreateManagedEndpoint API throttle burst quota",
            25.0,
        )
        .metered(call_count(EMR_CONTAINERS_USAGE, "CreateManagedEndpoint"))
        .describe(
            "The maximum number of CreateManagedEndpoint API requests allowed to be processed \
             in one burst in this account in the current Region.",
        ),
        // The one burst row this service publishes ABOVE the figure the rest of its burst
        // class carries, so the limit pinned here is the one the recording states under THIS
        // code rather than the class's.
        published_row(
            "emr-containers",
            "L-E68AE712",
            "DescribeVirtualCluster API throttle burst quota",
            100.0,
        )
        .metered(call_count(EMR_CONTAINERS_USAGE, "DescribeVirtualCluster"))
        .describe(
            "The maximum number of DescribeVirtualCluster API requests allowed to be \
             processed in one burst in this account in the current Region.",
        ),
        // iottwinmaker — three per-container planes and one per-job plane, published with
        // neither a window nor a series, beside the TAG plane with the sentence the recording
        // states under its code.
        published_row("iottwinmaker", "L-8E0F7923", "Scenes per workspace", 100.0),
        published_row(
            "iottwinmaker",
            "L-8537DB8F",
            "Number of TwinMaker import resources per job",
            100_000.0,
        )
        .describe("The maximum number of TwinMaker import resources per job."),
        published_row(
            "iottwinmaker",
            "L-D8DF6F6C",
            "Properties per component type or component",
            800.0,
        ),
        published_row("iottwinmaker", "L-6A666826", "Tags per resource", 50.0)
            .fixed()
            .describe(
                "The maximum number of tags that can be placed on any resource with an ARN \
                 (like workspace, entity, component type, etc.).",
            ),
        // ivschat — the CONCURRENT CONNECTION plane at the limit, under the series and with
        // the sentence the recording states for its code; the handler TIMEOUT, the one row of
        // this catalog measured in milliseconds; and two RATE planes, published over the second
        // they are measured on with no series at all.
        published_row("ivschat", "L-2D7A45DA", "Concurrent chat connections", 50_000.0)
            .period(5, "MINUTE")
            .metered(resource_count(IVSCHAT_USAGE, "ConcurrentChatConnections"))
            .describe(
                "The maximum number of concurrent chat connections per account, across all \
                 your rooms in the current AWS region.",
            ),
        published_row(
            "ivschat",
            "L-12580D29",
            "Message review handler timeout period",
            200.0,
        )
        .unit("Milliseconds")
        .fixed()
        .describe(
            "Timeout period in milliseconds for all your message review handlers in the \
             current AWS Region. If this is exceeded, the message is allowed or denied \
             depending on the value of the fallbackResult field you configured for the \
             message review handler.",
        ),
        published_row("ivschat", "L-B11841BF", "Rate of SendMessage requests", 1_000.0)
            .period(1, "SECOND")
            .describe(
                "The maximum number of SendMessage requests that can be made per second \
                 across all your rooms.",
            ),
        published_row(
            "ivschat",
            "L-B96AB553",
            "Rate of messaging requests per connection",
            10.0,
        )
        .fixed()
        .period(1, "SECOND"),
        // monitoring — the PromQL ALARM plane and the ALARM MUTE RULE plane, counted planes
        // published as hard limits and metered by the resource count of their own resource,
        // beside two rows of CloudWatch's per-API rate class.
        published_row("monitoring", "L-857D2C24", "Number of PromQL alarms", 15_000.0)
            .fixed()
            .period(5, "MINUTE")
            .metered(resource_count(CLOUDWATCH_USAGE, "PromQLAlarm"))
            .describe(
                "The maximum number of PromQL alarms that you can have in this account in the \
                 current region.",
            ),
        published_row(
            "monitoring",
            "L-6411EBD9",
            "Number of Alarm Mute Rules",
            2_000.0,
        )
        .fixed()
        .period(5, "MINUTE")
        .metered(resource_count(CLOUDWATCH_USAGE, "AlarmMuteRule"))
        .describe(
            "The maximum number of Alarm Mute Rules that you can have in this account in the \
             current region.",
        ),
        published_row(
            "monitoring",
            "L-25F0DE0E",
            "Rate of GetMetricDataQueryDefinition requests",
            5.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(CLOUDWATCH_USAGE, "GetMetricDataQueryDefinition"))
        .describe(
            "The maximum number of GetMetricDataQueryDefinition requests that you can make, \
             per second, in this account in the current region.",
        ),
        published_row(
            "monitoring",
            "L-515B0B71",
            "Rate of PutCompositeAlarm requests",
            3.0,
        )
        .period(1, "SECOND")
        .metered(call_count(CLOUDWATCH_USAGE, "PutCompositeAlarm"))
        .describe(
            "The maximum number of PutCompositeAlarm requests that you can make, per second, \
             in this account in the current region.",
        ),
        // rds — the DB CLUSTER plane over this service's ONE-HOUR window, the DB SHARD GROUP
        // plane over the five-minute window the recording states for it, the JSON response
        // SIZE in megabytes, and the per-security-group AUTHORIZATION plane with neither a
        // window nor a series.
        published_row("rds", "L-952B80B8", "DB clusters", 40.0)
            .period(1, "HOUR")
            .metered(resource_count(RDS_USAGE, "DBClusters")),
        published_row("rds", "L-75AC651F", "DB shard groups", 5.0)
            .period(5, "MINUTE")
            .metered(resource_count(RDS_USAGE, "DBShardGroup"))
            .describe(
                "The maximum number of DB shard groups for Aurora Limitless Database in this \
                 account in the current Region",
            ),
        published_row(
            "rds",
            "L-C0506D15",
            "Data API maximum size of JSON response string",
            10.0,
        )
        .unit("Megabytes")
        .fixed()
        .describe(
            "The maximum size of the simplified JSON response string returned by the RDS Data \
             API.",
        ),
        published_row(
            "rds",
            "L-AA8B1026",
            "Authorizations per DB security group",
            20.0,
        )
        .fixed()
        .period(1, "HOUR")
        .metered(resource_count(
            RDS_USAGE,
            "AuthorizationsPerDBSecurityGroup",
        ))
        .describe("Number of security group authorizations per DB security group"),
        // ses — the EMAIL IDENTITY plane of the Region, a counted plane metered by the
        // identity type's own series with the sentence the recording states under its code,
        // which scopes the limit to this account in the current Region.
        published_row("ses", "L-5C01A92C", "Email identity count", 10_000.0)
            .period(5, "MINUTE")
            .metered(resource_count(SES_USAGE, "EmailIdentity"))
            .describe(
                "The maximum number of email identities that can exist for this account in \
                 the current Region.",
            ),
    ]
}

/// `(ServiceCode, the code a sourced binding vacated, the quota published under it now)`: a
/// quota a sourced binding displaced is published under the code that binding left, so the
/// code goes on answering a row — a code AWS publishes a quota under that resolved to nothing
/// would make a quota that exists in AWS look nonexistent.
const VACATED: &[(&str, &str, &str)] = &[
    (
        "cloudtrail",
        "L-08352D4A",
        "Transactions per second (TPS) for the RemoveTags API",
    ),
    (
        "cloudtrail",
        "L-88C956C4",
        "Transactions per second (TPS) for the GetResourcePolicy API",
    ),
    (
        "cloudtrail",
        "L-F5FAD268",
        "Transactions per second (TPS) for the ListDashboards API",
    ),
    (
        "cloudtrail",
        "L-9387CED7",
        "Transactions per second (TPS) for the GetTrailStatus API",
    ),
];

/// RULE: a quota one of these services publishes answers its OWN code, carrying that quota's
/// published facts and text — through the listing and through the single default read alike —
/// and it is published under that one code only.
#[tokio::test]
async fn every_rebound_row_answers_its_own_code() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
    let table = rows();
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in table.iter().filter(|row| &row.service_code == service_code) {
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
                    // No source available here states this row's own text, so it carries a
                    // wording of its class and only the modelled bound is asserted.
                    None => {
                        let served = listed["Description"].as_str().unwrap_or_default();
                        assert!(
                            (1..=DESCRIPTION_MAX_LENGTH).contains(&served.chars().count()),
                            "case {case}: a quota the service describes publishes a sentence \
                             within the modelled bound, got {listed}"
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

                // And the APPLIED read resolves the same quota at the same default, because
                // the value in force for a code with no increase behind it is the published
                // default of THAT code.
                let applied = caller
                    .ok(
                        "GetServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": row.quota_code}),
                    )
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    (
                        applied["QuotaCode"].clone(),
                        applied["QuotaName"].clone(),
                        applied["Value"].clone(),
                        applied["Unit"].clone(),
                    ),
                    (
                        json!(row.quota_code),
                        json!(row.quota_name),
                        json!(row.value),
                        json!(row.unit),
                    ),
                    "case {case}: the applied read resolves the same quota at its published \
                     default, got {applied}"
                );
            }
        }
    }
}

/// RULE: a code a sourced binding moved a quota OFF goes on publishing a row — the quota that
/// binding displaced — and within one catalog a quota is published under exactly one code, so
/// no row answers two codes and no code answers two quotas.
#[tokio::test]
async fn a_vacated_code_keeps_a_row_of_its_own() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;

        for (_, quota_code, quota_name) in
            VACATED.iter().filter(|(code, _, _)| code == service_code)
        {
            let case = format!("{service_code}/{quota_code}");
            let quota = catalog
                .get(*quota_code)
                .unwrap_or_else(|| panic!("case {case}: the published catalog carries this code"));
            assert_eq!(
                quota["QuotaName"],
                json!(quota_name),
                "case {case}: expected the quota the binding displaced onto this code, got \
                 {quota}"
            );
        }

        let mut names: Vec<&str> = Vec::new();
        for (code, quota) in &catalog {
            let name = quota["QuotaName"].as_str().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "case {service_code}/{code}: expected the quota's own name, got {quota}"
            );
            names.push(name);
        }
        let published = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            published,
            "case {service_code}: a quota is published under one code only, got {published} \
             rows naming {} quotas",
            names.len()
        );
    }
}

/// The `AWS/Usage` call-count series of these catalogs that count a WHOLE API's usage rather
/// than one operation's: the RDS Data API's own series, and the 24-hour send series Amazon SES
/// publishes its daily quota against. A row metered by one of them names no operation, so the
/// agreement between a row's name and its series is asserted over the per-operation series.
const WHOLE_API_SERIES: &[&str] = &["All", "SendLast24Hours"];

/// RULE over the WHOLE of these catalogs rather than the pinned rows: a row's measurement
/// block follows its CLASS, and the `Resource` dimension of a per-operation call count names
/// the operation the row's own name names — so a capacity plane is never published as an API
/// call rate, nor one operation's rate under another operation's series.
#[tokio::test]
async fn a_rows_metric_follows_its_class_and_names_its_own_operation() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    let mut call_counts = 0_usize;
    let mut resource_counts = 0_usize;
    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        for (code, quota) in &catalog {
            let case = format!("{service_code}/{code}");
            let Some(metric) = quota.get("UsageMetric") else {
                continue;
            };
            // A service that publishes a quota's usage in its OWN metric namespace identifies
            // the series by that metric's name alone, so the `AWS/Usage` dimension rules below
            // are asserted over the series published in `AWS/Usage`.
            if metric["MetricNamespace"] != json!("AWS/Usage") {
                continue;
            }
            let dimensions = &metric["MetricDimensions"];
            match metric["MetricName"].as_str() {
                Some("CallCount") => {
                    call_counts += 1;
                    assert_eq!(
                        dimensions["Type"],
                        json!("API"),
                        "case {case}: a call count is an API's usage, got {quota}"
                    );
                    let name = quota["QuotaName"].as_str().unwrap_or_default();
                    let series = dimensions["Resource"].as_str().unwrap_or_default();
                    assert!(
                        WHOLE_API_SERIES.contains(&series) || name.contains(series),
                        "case {case}: a rate row is metered by the series of the operation its \
                         name states, got the series {series:?} under {name:?}"
                    );
                }
                Some("ResourceCount") => {
                    resource_counts += 1;
                    assert_eq!(
                        (
                            metric["MetricStatisticRecommendation"].clone(),
                            dimensions["Type"].clone()
                        ),
                        (json!("Maximum"), json!("Resource")),
                        "case {case}: a counted plane reports the largest count of the plane \
                         over the window those counts are published on, got {quota}"
                    );
                }
                other => panic!("case {case}: expected a published usage series, got {other:?}"),
            }
        }
    }

    assert!(
        call_counts >= 10 && resource_counts >= 10,
        "expected the rule asserted over both classes of these catalogs, got {call_counts} \
         call-count rows and {resource_counts} resource-count rows"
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
    let mut codes: Vec<&str> = table.iter().map(|row| row.quota_code).collect();
    codes.sort_unstable();
    codes.dedup();

    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a pinned row from each covered catalog, got {services:?}"
    );
    assert_eq!(
        codes.len(),
        table.len(),
        "expected each pinned row to name its own code, got {codes:?}"
    );
    assert!(
        table.iter().any(|row| row.adjustable)
            && table.iter().any(|row| !row.adjustable)
            && table.iter().any(|row| row.period == Some((1, "SECOND")))
            && table.iter().any(|row| row.period == Some((5, "MINUTE")))
            && table.iter().any(|row| row.period == Some((1, "HOUR")))
            && table.iter().any(|row| row.period.is_none())
            && table
                .iter()
                .any(|row| row.metric.as_ref().is_some_and(|m| m.metric_name == "CallCount"))
            && table.iter().any(|row| row
                .metric
                .as_ref()
                .is_some_and(|m| m.metric_name == "ResourceCount"))
            && table.iter().any(|row| row.metric.is_none())
            && table.iter().any(|row| pinned_sentence(row).is_some())
            && table.iter().any(|row| pinned_sentence(row).is_none())
            && table.iter().any(|row| row.unit == "Milliseconds")
            && table.iter().any(|row| row.unit == "Megabytes")
            && table.iter().any(|row| row.value == 1.0)
            && table.iter().any(|row| row.value >= 100_000.0),
        "expected the table to span the published row classes, got {} rows",
        table.len()
    );
}
