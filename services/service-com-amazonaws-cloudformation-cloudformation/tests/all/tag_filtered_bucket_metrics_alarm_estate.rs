// SPDX-License-Identifier: CC0-1.0

//! A bucket carrying tag-filtered CloudWatch request-metrics configurations, and the alarm over
//! those filtered metrics, deployed as ONE stack in whichever Region the caller addressed — and
//! torn down again there.
//!
//! RULE: every call a resource provider makes to the service that OWNS the resource — the create,
//! each sub-resource configuration applied behind it, and the calls the teardown makes again — is
//! addressed at, and signed for, the endpoint of the Region the STACK belongs to, so a stack
//! reaches `CREATE_COMPLETE` in whichever Region its caller addressed and its estate is readable
//! in that Region. A provider that signed for a Region other than the one it addressed would be
//! answered about the address its call reached rather than about the resource — Amazon S3 answers
//! exactly that with HTTP 400 `AuthorizationHeaderMalformed` ("The authorization header is
//! malformed; the region '<signed>' is wrong; expecting '<expected>'") or redirects it to the
//! Region the bucket is served at — the resource would end `CREATE_FAILED`, the stack would roll
//! back, and the resources ordered behind the bucket (its metrics configurations, the alarm over
//! them) would never be created at all.
//!
//! The reported case deployed such an estate from a non-`us-east-1` endpoint and got
//! `ROLLBACK_COMPLETE`, the `AWS::S3::Bucket` `CREATE_FAILED` with that refusal on the create and
//! on the rollback's delete, so the bucket metrics, the alarm over them and the teardown were all
//! unreachable.
//!
//! What the rows span is what the rule generalises over: the REGION the stack is deployed in (the
//! one whose bucket location constraint is implicit — the control, which could never show the
//! defect — the Region of the reported case, and two on other continents) and, beside it, the
//! FILTER form each declared metrics configuration amounts to, since "a filter must have exactly
//! one prefix, one tag, one access point ARN, or one conjunction (MetricsAndOperator)"
//! (`smithy_query(query="shape",shape="MetricsFilter")`) whose operator needs at least two
//! predicates: one tag, a tag beside a prefix, two tags, a prefix alone, and no scope at all.
//!
//! Every expected value is computed from what the row declares, never read back out of the answer
//! under test. Nothing is waited out: each stack is polled to the status it settles on.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{
    call_in, member, router, settled_stack, stack_event_reasons, xml_blocks, xml_text,
};
use crate::stack_region_reaches_every_resource_provider::{json_at, s3_at};

/// The awsJson version Amazon CloudWatch's model declares (`awsJson1_0`) and the service shape
/// (`GraniteServiceVersion20100801`) its `X-Amz-Target` names an operation under.
const CLOUDWATCH_JSON: &str = "application/x-amz-json-1.0";
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";

/// The two answers Amazon S3 gives a request that reached a Region other than the one serving the
/// bucket it addressed: the refusal naming the credential scope it was signed under, and the
/// redirect to the Region the bucket is served at. Neither may appear in the events of a
/// deployment whose providers reached the stack's own Region.
const WRONG_REGION_ANSWERS: [&str; 2] = ["AuthorizationHeaderMalformed", "PermanentRedirect"];

/// The series the alarm watches and the statistic over it: the request metrics Amazon S3 publishes
/// per metrics configuration are dimensioned by the bucket and by the configuration's own `Id`
/// (`FilterId`), which is what makes the alarm an alarm over the FILTERED metrics.
const ALARM_NAMESPACE: &str = "AWS/S3";
const ALARM_METRIC_NAME: &str = "AllRequests";
const ALARM_STATISTIC: &str = "Sum";
const BUCKET_DIMENSION: &str = "BucketName";
const FILTER_DIMENSION: &str = "FilterId";

/// The alarm's cadence, look-back and threshold, inside the ranges `PutMetricAlarm` publishes for
/// them (`Period` a multiple of 60).
const ALARM_PERIOD: i64 = 300;
const ALARM_EVALUATION_PERIODS: i64 = 1;
const ALARM_THRESHOLD: f64 = 1000.0;
const ALARM_COMPARISON: &str = "GreaterThanThreshold";

/// The tag the bucket itself declares, so the deployment makes Amazon S3's follow-on tagging call
/// in the stack's Region too.
const BUCKET_TAG: (&str, &str) = ("Purpose", "request-metrics");

/// One metrics configuration a row declares: the `Id` it is addressed under and the object scope
/// it narrows by, spelled FLAT the way the template does.
struct Configuration {
    id: &'static str,
    prefix: Option<&'static str>,
    tags: &'static [(&'static str, &'static str)],
}

/// One row: the Region the estate is deployed in and the metrics configurations its bucket
/// declares. The alarm watches the FIRST of them.
struct Row {
    case: &'static str,
    region: &'static str,
    configurations: &'static [Configuration],
}

const ROWS: &[Row] = &[
    Row {
        case: "the Region a bucket's location constraint is implicit in, filtered by one tag",
        region: "us-east-1",
        configurations: &[Configuration {
            id: "AnalyticsObjects",
            prefix: None,
            tags: &[("Audience", "analytics")],
        }],
    },
    Row {
        case: "the Region of the reported deployment, a tag beside a prefix and a whole-bucket \
               configuration",
        region: "us-west-2",
        configurations: &[
            Configuration {
                id: "AnalyticsReports",
                prefix: Some("reports/"),
                tags: &[("Audience", "analytics")],
            },
            Configuration {
                id: "WholeBucket",
                prefix: None,
                tags: &[],
            },
        ],
    },
    Row {
        case: "a Region on another continent, filtered by two tags",
        region: "eu-central-1",
        configurations: &[Configuration {
            id: "ArchivedAnalytics",
            prefix: None,
            tags: &[("Audience", "analytics"), ("Retention", "archive")],
        }],
    },
    Row {
        case: "a Region south of the equator, filtered by a prefix alone",
        region: "ap-southeast-2",
        configurations: &[Configuration {
            id: "IncomingObjects",
            prefix: Some("incoming/"),
            tags: &[],
        }],
    },
];

/// The names one row's records are declared under, each carrying the row's Region so no two rows
/// read each other's.
struct Names {
    stack: String,
    bucket: String,
    alarm: String,
}

impl Names {
    fn of(region: &str) -> Self {
        Self {
            stack: format!("tag-filtered-metrics-{region}"),
            bucket: format!("tag-filtered-metrics-{region}"),
            alarm: format!("tag-filtered-requests-{region}"),
        }
    }
}

/// The template one row deploys: the bucket with its declared metrics configurations, and the
/// alarm over the filtered series of the first of them, dimensioned on the bucket the same stack
/// creates.
fn template(row: &Row, names: &Names) -> String {
    let configurations: Vec<Value> = row
        .configurations
        .iter()
        .map(|configuration| {
            let mut declared = json!({"Id": configuration.id});
            if let Some(prefix) = configuration.prefix {
                declared["Prefix"] = json!(prefix);
            }
            if !configuration.tags.is_empty() {
                declared["TagFilters"] = configuration
                    .tags
                    .iter()
                    .map(|(key, value)| json!({"Key": key, "Value": value}))
                    .collect();
            }
            declared
        })
        .collect();
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Reports": {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": names.bucket,
                    "Tags": [{"Key": BUCKET_TAG.0, "Value": BUCKET_TAG.1}],
                    "MetricsConfigurations": configurations,
                },
            },
            "FilteredRequests": {
                "Type": "AWS::CloudWatch::Alarm",
                "Properties": {
                    "AlarmName": names.alarm,
                    "Namespace": ALARM_NAMESPACE,
                    "MetricName": ALARM_METRIC_NAME,
                    "Statistic": ALARM_STATISTIC,
                    "Dimensions": [
                        {"Name": BUCKET_DIMENSION, "Value": {"Ref": "Reports"}},
                        {"Name": FILTER_DIMENSION, "Value": row.configurations[0].id},
                    ],
                    "Period": ALARM_PERIOD,
                    "EvaluationPeriods": ALARM_EVALUATION_PERIODS,
                    "Threshold": ALARM_THRESHOLD,
                    "ComparisonOperator": ALARM_COMPARISON,
                },
            },
        },
    })
    .to_string()
}

/// The object scope of one metrics configuration, in the one shape both the declaration and the
/// answer are read into.
#[derive(Debug, Default, PartialEq, Eq)]
struct Scope {
    prefix: Option<String>,
    tags: Vec<(String, String)>,
    /// Whether the predicates arrived inside the `And` conjunction: a scope naming ONE predicate
    /// is that predicate's own member, so this is what tells the two apart.
    conjunction: bool,
    /// Whether the `Filter` container is there at all.
    present: bool,
}

/// The scope a declaration AMOUNTS to: no container for a configuration that narrows nothing, the
/// predicate's own member for one predicate, and the conjunction of them for several.
fn declared_scope(configuration: &Configuration) -> Scope {
    let predicates = usize::from(configuration.prefix.is_some()) + configuration.tags.len();
    Scope {
        prefix: configuration.prefix.map(str::to_string),
        tags: configuration
            .tags
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect(),
        conjunction: predicates > 1,
        present: predicates > 0,
    }
}

/// The scope one reported configuration carries, read off its `Filter` block.
fn reported_scope(reported: &str) -> Scope {
    let Some(block) = xml_blocks(reported, "Filter").into_iter().next() else {
        return Scope::default();
    };
    // `And` is the conjunction's own element, so its PRESENCE is what tells a conjunction from the
    // single-predicate members.
    let (inside, conjunction) = match xml_blocks(&block, "And").into_iter().next() {
        Some(conjunction) => (conjunction, true),
        None => (block, false),
    };
    Scope {
        prefix: xml_text(&inside, "Prefix"),
        tags: xml_blocks(&inside, "Tag")
            .iter()
            .map(|tag| {
                (
                    xml_text(tag, "Key").unwrap_or_default(),
                    xml_text(tag, "Value").unwrap_or_default(),
                )
            })
            .collect(),
        conjunction,
        present: true,
    }
}

/// `GET /<bucket>?metrics&id=<id>` at `region`'s own Amazon S3 endpoint, signed for it —
/// `GetBucketMetricsConfiguration`.
async fn metrics_configuration(
    router: &MultiServiceRouter,
    region: &str,
    bucket: &str,
    id: &str,
) -> (u16, String) {
    let (code, _headers, body) = s3_at(
        router,
        region,
        "GET",
        &format!("/{bucket}?metrics&id={id}"),
        b"",
    )
    .await;
    (code, body)
}

/// The metric alarms Amazon CloudWatch reports for `name` at `region`'s own endpoint.
async fn metric_alarms(router: &MultiServiceRouter, region: &str, name: &str) -> (u16, Vec<Value>) {
    let (code, answered) = json_at(
        router,
        region,
        "monitoring",
        CLOUDWATCH_JSON,
        &format!("{CLOUDWATCH_TARGET_PREFIX}.DescribeAlarms"),
        &json!({"AlarmNames": [name], "AlarmTypes": ["MetricAlarm"]}),
    )
    .await;
    let held = answered
        .get("MetricAlarms")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    (code, held)
}

/// The `(Name, Value)` pairs a reported alarm carries as its dimensions.
fn reported_dimensions(alarm: &Value) -> Vec<(String, String)> {
    alarm
        .get("Dimensions")
        .and_then(Value::as_array)
        .map(|dimensions| {
            dimensions
                .iter()
                .map(|dimension| {
                    (
                        dimension
                            .get("Name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        dimension
                            .get("Value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The whole rule over one row.
async fn the_estate_is_deployed_in(row: &Row) {
    let case = row.case;
    let region = row.region;
    let names = Names::of(region);
    let router = router();

    let (code, created) = call_in(
        &router,
        region,
        "CreateStack",
        &[
            member("StackName", &names.stack),
            member("TemplateBody", &template(row, &names)),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack in {region} must answer 200, got {code} {created}"
    );

    // THE OBSERVABLE: the stack completes, and no resource was answered about the address its
    // provider's call reached.
    let described = settled_stack(case, &router, region, &names.stack).await;
    let reasons = stack_event_reasons(&router, region, &names.stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: the estate deployed at {region}'s endpoint must reach {}, got {described} \
         because {reasons:?}",
        status::CREATE_COMPLETE
    );
    for reason in &reasons {
        for answer in WRONG_REGION_ANSWERS {
            assert!(
                !reason.contains(answer),
                "case {case:?}: no resource of a stack deployed in {region} may be answered \
                 {answer}, got {reason:?}"
            );
        }
    }

    // EVERY declared metrics configuration is held by Amazon S3, in the stack's Region, under the
    // `Id` its entry named and narrowing by the scope that entry declared.
    for configuration in row.configurations {
        let id = configuration.id;
        let (code, reported) = metrics_configuration(&router, region, &names.bucket, id).await;
        assert_eq!(
            code, 200,
            "case {case:?}: GetBucketMetricsConfiguration({id:?}) at {region}'s endpoint must \
             answer 200, got {code} {reported}"
        );
        assert_eq!(
            xml_text(&reported, "Id").as_deref(),
            Some(id),
            "case {case:?}: expected the configuration to be held under {id:?}, got {reported}"
        );
        let scope = reported_scope(&reported);
        assert_eq!(
            scope,
            declared_scope(configuration),
            "case {case:?}: expected {id:?} to narrow by what the template declared, got \
             {reported}"
        );
    }

    // THE ALARM over the first configuration's filtered series, held by Amazon CloudWatch in the
    // stack's Region with the dimensions that make it an alarm over those metrics.
    let (code, held) = metric_alarms(&router, region, &names.alarm).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeAlarms in {region} must answer 200, got {code} {held:?}"
    );
    assert_eq!(
        held.len(),
        1,
        "case {case:?}: CloudWatch in {region} must hold exactly the declared alarm, got {held:?}"
    );
    let alarm = held.into_iter().next().unwrap_or(Value::Null);
    assert_eq!(
        reported_dimensions(&alarm),
        vec![
            (BUCKET_DIMENSION.to_string(), names.bucket.clone()),
            (
                FILTER_DIMENSION.to_string(),
                row.configurations[0].id.to_string()
            ),
        ],
        "case {case:?}: expected the alarm to watch the filtered series of {:?}, got {alarm}",
        row.configurations[0].id
    );
    assert_eq!(
        (
            alarm.get("Namespace").and_then(Value::as_str),
            alarm.get("MetricName").and_then(Value::as_str),
            alarm.get("Period").and_then(Value::as_i64),
        ),
        (
            Some(ALARM_NAMESPACE),
            Some(ALARM_METRIC_NAME),
            Some(ALARM_PERIOD)
        ),
        "case {case:?}: expected the declared series and cadence, got {alarm}"
    );
    let arn = alarm
        .get("AlarmArn")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert_eq!(
        arn.split(':').nth(3),
        Some(region),
        "case {case:?}: expected the alarm's AlarmArn to name {region}, got {arn:?}"
    );

    // THE TEARDOWN makes those same calls again, so a Region that cannot be deployed in cannot be
    // torn down in either.
    let (code, deleted) = call_in(
        &router,
        region,
        "DeleteStack",
        &[member("StackName", &names.stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DeleteStack must answer 200, got {code} {deleted}"
    );
    let redescribed = settled_stack(case, &router, region, &names.stack).await;
    let settled = xml_text(&redescribed, "StackStatus");
    assert!(
        redescribed.is_empty() || settled.as_deref() == Some(status::DELETE_COMPLETE),
        "case {case:?}: the stack must be deleted, got {settled:?} because {:?}",
        stack_event_reasons(&router, region, &names.stack).await
    );
    let first = row.configurations[0].id;
    let (code, gone) = metrics_configuration(&router, region, &names.bucket, first).await;
    assert_eq!(
        code, 404,
        "case {case:?}: the deleted stack's bucket must be gone from Amazon S3, got {code} {gone}"
    );
    let (code, remaining) = metric_alarms(&router, region, &names.alarm).await;
    assert_eq!(
        (code, remaining.len()),
        (200, 0),
        "case {case:?}: the deleted stack's alarm must be gone from CloudWatch, got {code} \
         {remaining:?}"
    );
}

#[tokio::test]
async fn a_tag_filtered_bucket_metrics_alarm_estate_deploys_in_the_callers_region() {
    for row in ROWS {
        the_estate_is_deployed_in(row).await;
    }
}
