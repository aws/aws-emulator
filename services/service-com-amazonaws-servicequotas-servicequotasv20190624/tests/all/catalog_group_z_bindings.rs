// SPDX-License-Identifier: CC0-1.0

//! The rows the `sns`, `timestream`, `vpc`, `vpc-lattice`, `wafv2` and `workspaces`
//! catalogs publish, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` answers with ONE row per
//! quota AWS publishes for that service, under the `QuotaCode` AWS mints for THAT quota,
//! and that row carries the `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`,
//! `Period`, `UsageMetric`, `QuotaContext` and `Description` AWS publishes under that code
//! and never another quota's — the published sentence being AWS's own words, with every
//! clause it publishes in them. A code bound to a neighbouring quota answers a plausible
//! but wrong limit, and a quota that answers no code at all looks nonexistent.
//!
//! SOURCE: AWS's published Service Quotas data for each of these six service codes (what
//! `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports) and
//! the recorded default-quota listing of each code, which states which quota a `QuotaCode`
//! publishes and the members published under it, as `src/state/quota_rows/<code>.rs` and
//! `src/state/quota_rows.rs` carry them. A member no source available here states is not
//! guessed: [`Sentence::CatalogWording`] marks a row whose published sentence no source
//! states — such a row carries a wording of its own CLASS, so this suite asserts only that
//! it publishes one, and pins every other member as usual.
//!
//! The table spans the class rather than one recorded row: six service codes; per-API call
//! rates beside counted planes of an account, of one table, of one route table, of one
//! security group, of one listener, of one target group, of one web ACL, of one rule group
//! and of one directory; limits from 0 to 200 000; adjustable rows beside fixed ones; rows
//! published over a one-second rate window, over the five-minute window a resource count is
//! published at and over no window at all; rows metered by an `AWS/Usage` call count, by a
//! resource count and by nothing; rows counted per RESOURCE at both levels an increase is
//! asked for at; and rows that publish AWS's own sentence beside rows that publish a
//! wording of their class.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `call_count`, `resource_count`, `Metric`) is the one `quota_workflow.rs` owns, so this
//! suite keeps no second copy of it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, resource_count,
    Client, Metric,
};

/// The six catalogs this suite covers.
const SERVICE_CODES: &[&str] = &[
    "sns",
    "timestream",
    "vpc",
    "vpc-lattice",
    "wafv2",
    "workspaces",
];

/// What a row publishes for `Description`.
#[derive(Debug)]
enum Sentence {
    /// AWS's own published sentence, verbatim.
    Published(&'static str),
    /// No source available here states the sentence AWS publishes under this code, so the
    /// row carries a sentence of its own CLASS as the service words that class. That
    /// wording is a choice of the catalog rather than a published fact, so this suite
    /// asserts only that the row publishes one.
    CatalogWording,
}

/// The `QuotaContextInfo` a row published as a quota OF A RESOURCE carries.
struct Context {
    scope_type: &'static str,
    adjustable_at_level: &'static str,
}

/// One published row: the code, and the facts the service publishes under it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    sentence: Sentence,
    /// `(PeriodValue, PeriodUnit)`, for a row published over a window.
    period: Option<(i64, &'static str)>,
    /// The `AWS/Usage` series the row is metered by, where it publishes one.
    metric: Option<Metric>,
    /// The resource context, for a row published as a quota of a resource.
    context: Option<Context>,
}

/// A countable, adjustable, per-Region row with no window, no usage series and no resource
/// context: the shape most published quotas have.
const fn row(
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
        sentence: Sentence::CatalogWording,
        period: None,
        metric: None,
        context: None,
    }
}

impl Row {
    /// AWS publishes this quota as NOT adjustable.
    const fn fixed(mut self) -> Self {
        self.adjustable = false;
        self
    }

    /// The sentence AWS publishes under this code.
    const fn describe(mut self, sentence: &'static str) -> Self {
        self.sentence = Sentence::Published(sentence);
        self
    }

    /// The window AWS publishes this quota over, for a row published as a RATE.
    const fn period(mut self, value: i64, unit: &'static str) -> Self {
        self.period = Some((value, unit));
        self
    }

    /// The `AWS/Usage` series this quota's usage is read from, for a row that states its
    /// own window (a rate) or none.
    const fn metered(mut self, metric: Metric) -> Self {
        self.metric = Some(metric);
        self
    }

    /// The `AWS/Usage` resource count this quota is metered by, and the five-minute window
    /// those counts are published over.
    const fn counted(mut self, metric: Metric) -> Self {
        self.metric = Some(metric);
        self.period = Some((5, "MINUTE"));
        self
    }

    /// AWS publishes this quota as one counted on a RESOURCE of the named type, with an
    /// increase asked for at `level`.
    const fn of_resource(mut self, scope_type: &'static str, level: &'static str) -> Self {
        self.context = Some(Context {
            scope_type,
            adjustable_at_level: level,
        });
        self
    }
}

/// The `AWS/Usage` display names these services publish their usage under.
const SNS_USAGE: &str = "SNS";
const TIMESTREAM_USAGE: &str = "Timestream";
/// Amazon VPC's counts sit under the EC2 dimension: the VPC API is served by EC2.
const VPC_USAGE: &str = "EC2";
const WORKSPACES_USAGE: &str = "WorkSpaces";

/// The sentence Amazon SNS publishes for one of its per-API transaction-rate quotas.
macro_rules! sns_rate_sentence {
    ($api:literal) => {
        concat!(
            "The maximum number of times the ",
            $api,
            " action can be called per second.",
        )
    };
}

/// The sentence Amazon Timestream publishes for one of its per-API request-rate quotas.
macro_rules! timestream_rate_sentence {
    ($api:literal) => {
        concat!("Maximum number of ", $api, " requests per second.")
    };
}

/// The rows this suite pins, service by service.
const ROWS: &[Row] = &[
    // sns — two per-API rates published under the codes that listing keys them on, one of
    // them at the 900 calls a second this service serves its endpoint reads at, beside the
    // account's FILTER POLICY plane, which is a counted plane rather than a call rate: it
    // is metered by the service's resource count over the window those counts are published
    // over and described by the sentence that states one subscription carries at most one
    // policy.
    row(
        "sns",
        "L-038DA0E0",
        "GetEndpointAttributes Transactions per Second",
        900.0,
    )
    .period(1, "SECOND")
    .metered(call_count(SNS_USAGE, "GetEndpointAttributes"))
    .describe(sns_rate_sentence!("GetEndpointAttributes")),
    row(
        "sns",
        "L-4659BFC2",
        "ListEndpointsByPlatformApplication Transactions per Second",
        30.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(SNS_USAGE, "ListEndpointsByPlatformApplication"))
    .describe(sns_rate_sentence!("ListEndpointsByPlatformApplication")),
    row("sns", "L-4126E74A", "Filter Policies per Account", 200_000.0)
        .counted(resource_count(
            SNS_USAGE,
            "ApproximateNumberOfFilterPolicies",
        ))
        .describe(
            "The maximum number of Amazon SNS filter policies that an AWS account can \
             assign to Amazon SNS subscriptions (one subscription can have a maximum of \
             one filter policy).",
        ),
    // timestream — the unique measures of one table, a counted plane with neither window
    // nor series; the `UpdateTable` rate, a row of this service's rate class; and the
    // account's scheduled-query and database planes, each metered by its own resource count
    // and described as a count the account MAY CREATE.
    row(
        "timestream",
        "L-71D80F70",
        "Unique measures across multi-measure records per table",
        1024.0,
    )
    .fixed(),
    row("timestream", "L-8FD9593E", "UpdateTable request rate", 1.0)
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(TIMESTREAM_USAGE, "UpdateTable"))
        .describe(timestream_rate_sentence!("UpdateTable")),
    row(
        "timestream",
        "L-F1AC16A2",
        "Scheduled queries per account",
        10_000.0,
    )
    .fixed()
    .counted(resource_count(TIMESTREAM_USAGE, "ScheduledQuery"))
    .describe("The maximum number of scheduled queries you can create per AWS account."),
    row("timestream", "L-FD5A0C1A", "Databases per account", 500.0)
        .fixed()
        .counted(resource_count(TIMESTREAM_USAGE, "Database"))
        .describe("The maximum number of databases you can create per AWS account."),
    // vpc — the route plane of one route table and the rule plane of one security group,
    // both counted ON the resource with an increase asked for at the ACCOUNT level and
    // metered by the count CloudWatch publishes for them, beside the rule plane of one
    // network ACL and the PEERED Network Address Usage. Each sentence carries every clause
    // AWS publishes in it: the total the two directions come to, that the quota is enforced
    // separately for IPv4 and IPv6, and the ceiling an increase may take it to.
    row("vpc", "L-93826ACB", "Routes per route table", 500.0)
        .counted(resource_count(VPC_USAGE, "RoutesPerRouteTable"))
        .of_resource("AWS::EC2::RouteTable", "ACCOUNT")
        .describe(
            "The maximum number of non-propagated routes per route table. This quota can \
             be increased up to a maximum of 1000; however, network performance might be \
             impacted. This quota is enforced separately for IPv4 and IPv6 routes.",
        ),
    row(
        "vpc",
        "L-0EA8095F",
        "Inbound or outbound rules per security group",
        60.0,
    )
    .counted(resource_count(VPC_USAGE, "RulesPerSecurityGroup"))
    .of_resource("AWS::EC2::SecurityGroup", "ACCOUNT")
    .describe(
        "The maximum number of inbound or outbound rules per VPC security group (120 rules \
         in total). This quota is enforced separately for IPv4 and IPv6 rules. A rule that \
         references a security group or prefix list ID counts as one rule each for IPv4 and \
         IPv6. This quota multiplied by the security groups per network interface quota \
         cannot exceed 1000.",
    ),
    row("vpc", "L-2AEEBF1A", "Rules per network ACL", 20.0).describe(
        "The maximum number of inbound rules or outbound rules per network ACL (a total of \
         40 rules). This includes both IPv4 and IPv6 rules, and the default deny rules. \
         This quota can be increased up to a maximum of 40; however, network performance \
         might be impacted.",
    ),
    row("vpc", "L-CD17FD4B", "Peered Network Address Usage", 128_000.0)
        .describe("The maximum Network Address Usage for a VPC and its peers."),
    // vpc-lattice — the rules of one listener, published with the support-request clause
    // this service closes such a sentence on, beside the listeners of one service, the
    // targets of one target group and the VPC associations of one service network: three
    // planes the recording keys on these codes, two orders of magnitude apart in limit.
    row("vpc-lattice", "L-CF78395E", "Rules per listener", 10.0).describe(
        "The maximum number of rules that you can define for your service listener. For \
         additional capacity and limit increases, contact AWS Support.",
    ),
    row("vpc-lattice", "L-D64E952E", "Listeners per service", 2.0),
    row("vpc-lattice", "L-D71303F3", "Targets per target group", 1000.0),
    row(
        "vpc-lattice",
        "L-EF6E2D62",
        "VPC associations per service network",
        500.0,
    ),
    // wafv2 — the RATE-BASED STATEMENTS of one web ACL and of one RULE GROUP, the second
    // counted on the rule group rather than on a web ACL; the patterns of one regex pattern
    // set, counted for the account; and the token domains and App Runner associations of one
    // web ACL, raised per web ACL as well as account-wide. Every sentence is the regional
    // class worded as AWS publishes it, down to which of them opens on `The number of`.
    row(
        "wafv2",
        "L-B1635397",
        "Maximum number of rate-based statements per web ACL in WAF for regional",
        10.0,
    )
    .fixed()
    .of_resource("AWS::WAFv2::WebACL", "ACCOUNT")
    .describe("The maximum number of rate-based statements allowed in a web ACL for regional."),
    row(
        "wafv2",
        "L-9E6FF091",
        "Maximum number of rate-based statements per rule group in WAF for regional",
        4.0,
    )
    .fixed()
    .of_resource("AWS::WAFv2::RuleGroup", "ACCOUNT")
    .describe(
        "The maximum number of rate-based statements allowed in a rule group for regional.",
    ),
    row(
        "wafv2",
        "L-291AF103",
        "Maximum number of patterns in a regex pattern set per account in WAF for regional",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of patterns in a regex pattern set you can create in your \
         account for regional.",
    ),
    row(
        "wafv2",
        "L-11D00F38",
        "Number of token domains per web ACL for regional",
        10.0,
    )
    .of_resource("AWS::WAFv2::WebACL", "ALL")
    .describe("The number of token domains per web ACL for regional."),
    row(
        "wafv2",
        "L-3D6A3ADF",
        "Maximum number of AWS App Runner service associations per web ACL in WAF for \
         regional",
        100.0,
    )
    .of_resource("AWS::WAFv2::WebACL", "ALL")
    .describe(
        "The maximum number of AWS App Runner service associations per web ACL for regional.",
    ),
    // workspaces — a streaming-instance plane of the account's pools and a hardware-bundle
    // plane that starts at zero, both metered by that plane's own resource count over the
    // window those counts are published at, beside the IP access control groups of ONE
    // DIRECTORY, which is counted on a directory and therefore metered by no account-level
    // series and published over no window.
    row(
        "workspaces",
        "L-2F7BEDD3",
        "General Purpose Performance streaming instances for WorkSpaces Pools",
        50.0,
    )
    .counted(resource_count(
        WORKSPACES_USAGE,
        "GeneralPurposePerformanceStreamingInstancesForWorkSpacesPool",
    )),
    row(
        "workspaces",
        "L-337DA39D",
        "Graphics.gr6.8xlarge WorkSpaces",
        0.0,
    )
    .counted(resource_count(
        WORKSPACES_USAGE,
        "GraphicsGr68xlargeWorkSpace",
    )),
    row(
        "workspaces",
        "L-F61D0B79",
        "IP access control groups per directory",
        25.0,
    )
    .fixed()
    .describe(
        "The maximum number of IP access control groups per directory in this account in \
         the current Region.",
    ),
];

/// `(ServiceCode, the code a binding above took, the quota that code used to carry)`: the
/// displaced plane answers ONE code of its own — the code the binding vacated — and never
/// the code it moved off.
const DISPLACED: &[(&str, &str, &str)] = &[
    (
        "sns",
        "L-038DA0E0",
        "CheckIfPhoneNumberIsOptedOut Transactions per Second",
    ),
    (
        "sns",
        "L-4659BFC2",
        "GetDataProtectionPolicy Transactions per Second",
    ),
    ("timestream", "L-71D80F70", "DescribeEndpoints request rate"),
    ("timestream", "L-8FD9593E", "Measure name length"),
    ("vpc-lattice", "L-D64E952E", "Targets per target group"),
    (
        "vpc-lattice",
        "L-D71303F3",
        "VPC associations per service network",
    ),
];

/// The quota NAMES these catalogs publish under NO code: the planes a binding above
/// displaced that no source available here gives a code for. Minting one would publish a
/// quota under an identity AWS never assigned it.
const UNCITED: &[(&str, &str)] = &[
    ("sns", "ListSubscriptions Transactions per Second"),
    ("timestream", "Unique measure names per table"),
    ("vpc-lattice", "Weighted target groups per rule"),
    ("wafv2", "Challenge immunity time"),
    ("wafv2", "Web ACLs per Firewall Manager policy"),
    ("workspaces", "Image copy requests in progress"),
    ("workspaces", "IP access control groups per Region"),
];

/// The modelled bound on `ServiceQuota$Description`
/// (`smithy_query(query="shape", shape="ServiceQuota")`: `QuotaDescription` length 0..350).
const MAX_DESCRIPTION_LENGTH: usize = 350;

/// The facts a pinned row expects, in the shape [`facts`] reads off a served record.
fn expected_facts(row: &Row) -> Value {
    json!({
        "QuotaName": row.quota_name,
        "Value": row.value,
        "Unit": row.unit,
        "Adjustable": row.adjustable,
        "GlobalQuota": false,
        "Period": row.period.map_or(Value::Null, |(value, unit)| json!({
            "PeriodValue": value,
            "PeriodUnit": unit,
        })),
        "UsageMetric": row
            .metric
            .as_ref()
            .map_or(Value::Null, |metric| metric.published()),
        "QuotaContext": row.context.as_ref().map_or(Value::Null, |context| json!({
            "ContextScope": "RESOURCE",
            "ContextScopeType": context.scope_type,
            "AdjustableAtLevel": context.adjustable_at_level,
        })),
    })
}

/// The same facts, read off a served record. `Description` is asserted separately, because
/// a row whose published sentence no source states carries a wording of its class.
fn facts(record: &Value) -> Value {
    json!({
        "QuotaName": record["QuotaName"],
        "Value": record["Value"],
        "Unit": record["Unit"],
        "Adjustable": record["Adjustable"],
        "GlobalQuota": record["GlobalQuota"],
        "Period": record.get("Period").cloned().unwrap_or(Value::Null),
        "UsageMetric": record.get("UsageMetric").cloned().unwrap_or(Value::Null),
        "QuotaContext": record.get("QuotaContext").cloned().unwrap_or(Value::Null),
    })
}

/// The `Description` a served record carries, or the empty string where it carries none.
fn sentence_of(record: &Value) -> &str {
    record["Description"].as_str().unwrap_or_default()
}

/// Every catalog this suite covers, each indexed by its rows' `QuotaCode`.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, Value>> {
    let mut catalogs = BTreeMap::new();
    for service_code in SERVICE_CODES {
        catalogs.insert(
            *service_code,
            default_quotas_by_code(caller, service_code).await,
        );
    }
    catalogs
}

/// RULE: a quota AWS publishes answers a row of its service's catalog, and that row carries
/// the facts published under its OWN code — through the listing and through the single
/// default read alike.
#[tokio::test]
async fn a_published_code_reports_the_facts_of_its_own_quota() {
    let engine = emulator();
    let region = "us-west-2";
    let caller = client(&engine, region);
    let catalogs = catalogs(&caller).await;

    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let wanted = expected_facts(row);

        let listed = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: expected the quota published under this code, got the codes \
                     {:?}",
                    catalogs[row.service_code].keys().collect::<Vec<_>>()
                )
            });
        assert_eq!(
            facts(listed),
            wanted,
            "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
        );
        match row.sentence {
            Sentence::Published(sentence) => assert_eq!(
                sentence_of(listed),
                sentence,
                "case {case}: expected the sentence AWS publishes under this code, got {listed}"
            ),
            Sentence::CatalogWording => assert!(
                !sentence_of(listed).is_empty(),
                "case {case}: a quota AWS describes must publish a sentence, got {listed}"
            ),
        }
        assert_eq!(
            listed["QuotaArn"],
            json!(format!(
                "arn:aws:servicequotas:{region}::{}/{}",
                row.service_code, row.quota_code
            )),
            "case {case}: a default quota's ARN names the Region and no account, got {listed}"
        );

        let single = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
            )
            .await["Quota"]
            .clone();
        assert_eq!(
            facts(&single),
            wanted,
            "case {case} in GetAWSDefaultServiceQuota: expected {wanted}, got {single}"
        );
        assert_eq!(
            sentence_of(&single),
            sentence_of(listed),
            "case {case}: both reads of a code publish the same sentence, got {single}"
        );
    }
}

/// RULE: a plane whose code a binding took answers ONE code of its own or none at all — it
/// never goes on answering the code it moved off — and a plane this catalog can cite no
/// code for is published under no row rather than under a neighbour's.
#[tokio::test]
async fn a_displaced_plane_leaves_the_code_it_moved_off() {
    let engine = emulator();
    let caller = client(&engine, "eu-central-1");
    let catalogs = catalogs(&caller).await;

    for (service_code, vacated, quota_name) in DISPLACED {
        let holders = codes_publishing(&catalogs[service_code], quota_name);
        assert_eq!(
            holders.len(),
            1,
            "case {service_code} {quota_name:?}: expected the plane under exactly one code, \
             got {holders:?}"
        );
        assert!(
            holders.iter().all(|code| code.as_str() != *vacated),
            "case {service_code} {quota_name:?}: the plane must not answer {vacated}, which \
             now names another quota, got {holders:?}"
        );
    }

    for (service_code, quota_name) in UNCITED {
        let holders = codes_publishing(&catalogs[service_code], quota_name);
        assert!(
            holders.is_empty(),
            "case {service_code} {quota_name:?}: a plane with no code of its own is published \
             under no row, got {holders:?}"
        );
    }
}

/// RULE: a sentence a row publishes belongs to the row that carries it — it fits the
/// modelled bound, and no two rows of one catalog share one — so a code bound to its own
/// quota cannot be told apart from a neighbour's by its code alone.
#[tokio::test]
async fn a_published_sentence_belongs_to_the_row_that_carries_it() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");
    let catalogs = catalogs(&caller).await;

    let mut published = 0_usize;
    for service_code in SERVICE_CODES {
        let mut by_sentence: BTreeMap<&str, &str> = BTreeMap::new();
        for (code, quota) in &catalogs[service_code] {
            let Some(sentence) = quota["Description"].as_str() else {
                continue;
            };
            published += 1;
            assert!(
                (1..=MAX_DESCRIPTION_LENGTH).contains(&sentence.chars().count()),
                "case {service_code}/{code}: a published sentence must fit the modelled \
                 bound, got {} characters",
                sentence.chars().count()
            );
            if let Some(held) = by_sentence.insert(sentence, code) {
                panic!(
                    "case {service_code}/{code}: a sentence describes one quota, got it on \
                     both {held} and {code}: {sentence:?}"
                );
            }
        }
    }

    assert!(
        published >= 100,
        "case catalog: the rule must be asserted over the sentences these catalogs publish, \
         got {published}"
    );
}

/// RULE: a code one of these services publishes resolves its own row THERE and nothing at
/// all under the next service: the quota a client reads a limit by is identified by the
/// pair.
#[tokio::test]
async fn a_pinned_code_resolves_under_its_own_service_only() {
    let engine = emulator();
    let caller = client(&engine, "us-east-2");
    let catalogs = catalogs(&caller).await;

    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        assert!(
            catalogs[row.service_code].contains_key(row.quota_code),
            "case {case}: expected the service to publish this code"
        );
        for other in SERVICE_CODES.iter().filter(|code| **code != row.service_code) {
            assert!(
                !catalogs[*other].contains_key(row.quota_code),
                "case {other}/{}: a quota belongs to one service, got it published here too",
                row.quota_code
            );
        }
    }
}

/// The table spans the class it asserts: all six catalogs, both adjustabilities, the windows
/// a row is published over, metered and unmetered rows, rows counted per resource at both
/// levels an increase is asked for at, limits orders of magnitude apart, and rows that
/// publish AWS's own sentence beside rows that publish a wording of their class — so the
/// rule cannot pass by matching one row's shape.
#[test]
fn the_pinned_table_spans_the_class() {
    let services: BTreeSet<&str> = ROWS.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    let windows: BTreeSet<Option<(i64, &str)>> = ROWS.iter().map(|row| row.period).collect();
    assert!(
        windows.len() == 3 && windows.contains(&None),
        "expected the table to span the windows a row is published over, got {windows:?}"
    );

    assert!(
        ROWS.iter().any(|row| row.adjustable) && ROWS.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );

    let metrics: BTreeSet<&str> = ROWS
        .iter()
        .filter_map(|row| row.metric.as_ref())
        .map(|metric| metric.metric_name)
        .collect();
    assert!(
        metrics.len() == 2 && ROWS.iter().any(|row| row.metric.is_none()),
        "expected the table to span the metric shapes a row publishes, got {metrics:?}"
    );

    let levels: BTreeSet<&str> = ROWS
        .iter()
        .filter_map(|row| row.context.as_ref())
        .map(|context| context.adjustable_at_level)
        .collect();
    assert!(
        levels.len() == 2,
        "expected the table to carry rows counted on a resource at both levels an increase \
         is asked for at, got {levels:?}"
    );

    let cited = ROWS
        .iter()
        .filter(|row| matches!(row.sentence, Sentence::Published(_)))
        .count();
    assert!(
        cited >= 15 && cited < ROWS.len(),
        "expected rows that publish AWS's sentence beside rows that publish a wording of \
         their class, got {cited} of {}",
        ROWS.len()
    );

    let limits: BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 10 && limits.contains(&0) && limits.contains(&200_000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );
}
