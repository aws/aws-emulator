// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch's published default-quota catalog, under the `ServiceCode` its API
//! endpoint uses.

use super::*;

/// The `AWS/Usage` display name Amazon CloudWatch publishes its call counts under,
/// which is the `Service` dimension of every metered CloudWatch quota.
const CLOUDWATCH_USAGE_SERVICE: &str = "CloudWatch";

/// One Amazon CloudWatch API REQUEST-RATE quota: `Rate of <api> requests`, the most
/// requests to that one operation CloudWatch serves per second.
///
/// CloudWatch publishes a rate quota for each of its API operations, and the members of
/// such a row that the CLASS fixes are the same across it: the `QuotaName` names the
/// operation the rate is of, the window is one second, the usage metric is that
/// operation's `AWS/Usage` `CallCount` ([`call_count_metric`]) under the `CloudWatch`
/// service dimension, and the `Description` is the sentence the class is published with
/// ([`commas_request_rate_description`]), with the throttled operation named in it. Those are
/// what one constructor fills, so two rows of the class cannot drift apart.
///
/// The requests per second and the adjustability are NOT class members: AWS publishes
/// them per quota, so every call site states the rate of the row it builds and the row
/// says so where AWS publishes it as fixed. A rate shared by two rows is a coincidence of
/// those two quotas, never a default for a third — a row whose OWN figure is not sourced
/// says at its call site which sourced row of its plane the figure comes from, the way the
/// module header requires.
///
/// SOURCE: the recorded default-quota listing of `monitoring` for the class's name form,
/// its one-second window, the call-count metric each row carries and the sentence
/// [`commas_request_rate_description`] words for it.
fn cloudwatch_request_rate(api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(
        format!("Rate of {api_name} requests"),
        requests_per_second,
    )
    .period(1, "SECOND")
    .metric(call_count_metric(CLOUDWATCH_USAGE_SERVICE, api_name))
    .describe(&commas_request_rate_description(api_name))
}

/// Amazon CloudWatch's published quota catalog.
///
/// CloudWatch publishes most of its quotas as per-API REQUEST RATES, each over a
/// one-second window and measured with the `AWS/Usage` `CallCount` metric of the API it
/// throttles ([`cloudwatch_request_rate`]), beside the rates it puts on the metric-math
/// functions a `GetMetricData` request may use and the plain COUNTS of the resources this
/// service code publishes quotas for.
///
/// SOURCE: AWS's published Service Quotas data for the `monitoring` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code monitoring`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode`
/// names which quota and for the published rate, adjustability and sentence of each row
/// below — row by row, never a rate carried over from a neighbour.
///
/// The rows below are the ones whose AWS code this catalog can cite TOGETHER WITH the
/// quota that code names and the facts published under it, beside the codes that listing
/// carries whose own quota no source available here names: a row is an IDENTITY — the code a
/// client resolves a limit by — and a code that resolves to nothing makes a quota that exists
/// in AWS look nonexistent, so those codes carry a rate of this service's alarm plane, marked
/// where it is built ([`unsourced_alarm_plane_rates`]). The rest of the service's published
/// rows are left to the default-quota-set gap rather than served under a code AWS does not
/// mint (see [`super::descriptive_quota_code`] for the rule about a row's code).
///
/// The recorded listing states the quota five further codes name: the `PutDashboard` rate
/// (`L-6753900D`), the `PutInsightRule` rate (`L-9FFA42D2`, five requests a second and NOT
/// adjustable), the rate Metrics Insights may be used at inside `GetMetricData`
/// (`L-A4883EA4`, ten uses a second), the rate of `GetMetricData` datapoints for metrics
/// whose `StartTime` is more than three hours ago (`L-C1B4557E`, 396 000 a second and NOT
/// adjustable) and the ALARM MUTE RULES of the account (`L-6411EBD9`, two thousand of them,
/// counted by the `AWS/Usage` `ResourceCount` series of the rule resource over a five-minute
/// window, with the sentence it states for the code). It states three more: the rate of the
/// metric-data QUERY DEFINITION read (`L-25F0DE0E`, five requests a second and NOT
/// adjustable), the PromQL ALARMS of the account (`L-857D2C24`, fifteen thousand of them over
/// a five-minute window, NOT adjustable and counted by the `ResourceCount` series of the
/// alarm resource) and the rate of the COMPOSITE ALARM write (`L-515B0B71`, three requests a
/// second), each published below
/// under its own code. It states three more: the rate of the ALARM DELETION (`L-25E8DC37`,
/// three requests a second and NOT adjustable), of the LOG-ALARM write (`L-4D6041CE`, three
/// requests a second) and of the METRIC-STREAM write (`L-A6D89949`), each published below
/// under its own code as a row of the per-API rate class.
/// The rows whose own figures are not among the data available here carry
/// the figure this service publishes for the SOURCED sibling of their own plane, named at
/// their call site, and each is replaced the moment its own figure is sourced.
pub(in crate::state) fn monitoring_quotas() -> Vec<QuotaRow> {
    let mut rows = vec![
        // This API states its own rate: "There is a limit of 20 transactions per second
        // for this API" (the `GetMetricWidgetImage` documentation of the CloudWatch
        // model), which is the limit AWS publishes the quota at.
        cloudwatch_request_rate("GetMetricWidgetImage", 20.0).code("L-6FCAAA2E"),
        // The rates whose code, throttled operation, requests per second and
        // adjustability the recorded listing of this service code states. Two of them
        // AWS publishes as FIXED, so no client is told it may ask for more.
        cloudwatch_request_rate("ListDashboards", 10.0).code("L-69C44FFD"),
        cloudwatch_request_rate("DescribeAnomalyDetectors", 10.0).code("L-6300B446"),
        cloudwatch_request_rate("GetMetricData", 500.0).code("L-5E141212"),
        cloudwatch_request_rate("GetMetricStatistics", 400.0).code("L-EE839489"),
        // The rate of the metric-data QUERY DEFINITION read, published under the code, at the
        // rate and with the adjustability the recorded listing states for it — a hard limit,
        // so no client is told it may ask for more: a row of the per-API rate class, so it
        // carries that operation's call count and the one-second window the class is published
        // over.
        cloudwatch_request_rate("GetMetricDataQueryDefinition", 5.0)
            .code("L-25F0DE0E")
            .fixed(),
        // The DASHBOARD plane's write call. SOURCE: the recorded listing of this code,
        // which states the operation it throttles; its own published figure is not among
        // the data available here, so the row carries the rate this service publishes for
        // the SOURCED sibling of the same plane (`ListDashboards`, ten requests a second).
        cloudwatch_request_rate("PutDashboard", 10.0).code("L-6753900D"),
        // The INSIGHT-RULE plane's write call, published under this code at five requests a
        // second and as NOT adjustable. Its SENTENCE is the one the recorded listing states
        // under the code, which names the account and no Region — the shorter wording this
        // service publishes some of its rate rows with.
        cloudwatch_request_rate("PutInsightRule", 5.0)
            .code("L-9FFA42D2")
            .fixed()
            .describe(
                "The maximum number of PutInsightRule requests you can make, per second in \
                 this account.",
            ),
        cloudwatch_request_rate("StartMetricStreams", 10.0).code("L-787E531D"),
        // The rate of the metric-stream plane's other control call. SOURCE: the recorded
        // listing of this code, which states the operation it throttles; its own published
        // figure is not among the data available here, so the row carries the rate this
        // service publishes for the SOURCED sibling of the same plane
        // (`StartMetricStreams`, ten requests a second) rather than a number chosen here,
        // and it is replaced the moment its own figure is sourced.
        cloudwatch_request_rate("StopMetricStreams", 10.0).code("L-A64F5500"),
        // A rate row whose SENTENCE is its own rather than the class's: the recorded
        // listing words this one with the shorter phrase that names the account and no
        // Region, so the row carries that wording instead of the class's. Its rate and its
        // adjustability are the listing's too — one request a second, and NOT adjustable.
        cloudwatch_request_rate("DisableInsightRules", 1.0)
            .code("L-C234EDB6")
            .fixed()
            .describe(
                "The maximum number of DisableInsightRules requests you can make per \
                 second in this account.",
            ),
        cloudwatch_request_rate("DescribeAlarmsForMetric", 9.0)
            .code("L-E2310E7A")
            .fixed(),
        cloudwatch_request_rate("EnableAlarmActions", 3.0)
            .code("L-CA907765")
            .fixed(),
        // A rate CloudWatch puts on ONE METRIC-MATH FUNCTION rather than on an API:
        // the quota counts how often the anomaly-detection band may be computed across
        // all `GetMetricData` requests in a second, and AWS publishes it as not
        // adjustable. It carries no `UsageMetric`, because `AWS/Usage` publishes a
        // `CallCount` series per API operation and no series counts one function's use
        // inside a call of `GetMetricData`.
        quota("Rate of ANOMALY_DETECTION_BAND usage in GetMetricData", 1000.0)
            .code("L-722EAE58")
            .fixed()
            .period(1, "SECOND")
            .describe(
                "The maximum number of times the ANOMALY_DETECTION_BAND function can be \
                 used in all GetMetricData requests, per second, in this account in the \
                 current region.",
            ),
        // A rate CloudWatch puts on the METRICS INSIGHTS query language rather than on an
        // API: how often a Metrics Insights query may be used across all `GetMetricData`
        // requests in a second, published under this code at ten and as a hard limit. Like
        // the metric-math row above it carries no `UsageMetric`, because `AWS/Usage` publishes
        // a `CallCount` series per API operation and no series counts one language's use
        // inside a call of `GetMetricData`.
        quota("Rate of Metrics Insights usage in GetMetricData", 10.0)
            .code("L-A4883EA4")
            .fixed()
            .period(1, "SECOND")
            .describe(
                "The maximum number of times Metrics Insights can be used in all \
                 GetMetricData requests, per second, in this account in the current region.",
            ),
        // The DATAPOINT rate of `GetMetricData` for metrics older than three hours, which
        // CloudWatch publishes beside the call rate of the same API: the quota counts
        // datapoints rather than calls, so it carries no API call-count series. The recorded
        // listing publishes it under this code at 396 000 datapoints a second, as a hard
        // limit, words the age of the metrics it covers as a request `StartTime` of more
        // than three hours rather than as the metrics' own age, and states the sentence the
        // row carries: the datapoints a request of that age may FETCH per second on the
        // account's Region plane.
        quota(
            "Rate of GetMetricData datapoints for metrics older than three hours",
            396_000.0,
        )
        .code("L-C1B4557E")
        .fixed()
        .period(1, "SECOND")
        .describe(
            "The maximum number of GetMetricData datapoints that you can fetch, per \
             second, for a request with a StartTime of more than three hours in this account \
             in the current region.",
        ),
        // The ALARM MUTE RULE plane of the account: a plain count of the rules one account
        // may hold in a Region, published under this code as a hard limit and metered by the
        // `AWS/Usage` `ResourceCount` series of the rule resource, over the five-minute
        // window the recorded listing publishes the plane's counts on. Its SENTENCE is the one
        // that listing states under the code, which words the plane as the rules the account
        // may HAVE in the current region.
        resource_count_plane(
            "L-6411EBD9",
            "Number of Alarm Mute Rules",
            2000.0,
            CLOUDWATCH_USAGE_SERVICE,
            "AlarmMuteRule",
            "alarm mute rules",
        )
        .fixed()
        .period(5, "MINUTE")
        .describe(
            "The maximum number of Alarm Mute Rules that you can have in this account in the \
             current region.",
        ),
        // The CANARY plane this service code publishes: a plain count of the Synthetics
        // canaries one account may hold in a Region, published as adjustable. It is not a
        // rate, so it carries neither a window nor a call-count metric. SOURCE: the
        // recorded default-quota listing of this code, which states its name, its limit
        // and the sentence it words the plane with.
        quota("Canary limit", 500.0)
            .code("L-C1FE0F5C")
            .describe("The maximum number of canaries per account per region."),
        // The PromQL ALARM plane of the account, published under the code, at the limit, with
        // the adjustability — a hard limit — over the FIVE-MINUTE window and under the
        // `AWS/Usage` `ResourceCount` series of the alarm resource the recorded listing states
        // for it: a count of the alarms the account holds rather than a request rate, so it
        // carries no call count of an API. Its SENTENCE is that listing's too, which words the
        // plane as the alarms the account may HAVE in the current region.
        resource_count_plane(
            "L-857D2C24",
            "Number of PromQL alarms",
            15_000.0,
            CLOUDWATCH_USAGE_SERVICE,
            "PromQLAlarm",
            "PromQL alarms",
        )
        .fixed()
        .period(5, "MINUTE")
        .describe(
            "The maximum number of PromQL alarms that you can have in this account in the \
             current region.",
        ),
        // The COMPOSITE ALARM plane's write call, published under the code and at the rate the
        // recorded listing states for it: a row of the per-API rate class, so it carries that
        // operation's call count and the one-second window the class is published over.
        cloudwatch_request_rate("PutCompositeAlarm", 3.0).code("L-515B0B71"),
        // The ALARM plane's DELETE call and the LOG-ALARM write, published under the codes, at
        // the rates and with the adjustability the recorded listing states for them — the alarm
        // deletion a hard limit, so no client is told it may ask for more.
        cloudwatch_request_rate("DeleteAlarms", 3.0)
            .code("L-25E8DC37")
            .fixed(),
        cloudwatch_request_rate("PutLogAlarm", 3.0).code("L-4D6041CE"),
        // The METRIC-STREAM plane's write call, published under the code the recorded listing
        // states the operation for. Its own published figure is not among the data available
        // here, so the row carries the rate this service publishes for the SOURCED sibling of
        // the same plane (`StartMetricStreams`, ten requests a second) rather than a number
        // chosen here, and it is replaced the moment its own figure is sourced.
        cloudwatch_request_rate("PutMetricStream", 10.0).code("L-A6D89949"),
    ];
    rows.extend(unsourced_alarm_plane_rates());
    rows
}

/// The ALARM-plane rate rows of this service whose own operation no source available here
/// names.
///
/// UNSOURCED BINDINGS: the recorded default-quota listing of `monitoring` publishes a row
/// under each of these codes and states that each is published as a HARD limit, and no source
/// available here states which of this service's operations the row throttles. A code that
/// resolves to nothing makes a quota that exists in AWS look nonexistent, so each carries a
/// rate of the ALARM plane — the plane whose rows this service publishes most of, and the one
/// whose rate rows this catalog can already cite
/// (`DeleteAlarms`, `DescribeAlarmsForMetric`, `EnableAlarmActions`, `PutCompositeAlarm`) —
/// taking the operation from the alarm operations of the CloudWatch API that this catalog
/// publishes no row for yet, in the order those operations are named, and the requests per
/// second from the SOURCED sibling of the same plane named beside each. Only the adjustability
/// is that listing's; none of the rest is a claim that AWS publishes that operation's throttle
/// under that code, and each row is replaced the moment the quota its code names can be
/// sourced.
fn unsourced_alarm_plane_rates() -> Vec<QuotaRow> {
    vec![
        // The alarm-HISTORY and alarm READS, at the rate this service publishes for the
        // sourced read of the same plane (`DescribeAlarmsForMetric`, nine requests a second).
        cloudwatch_request_rate("DescribeAlarmHistory", 9.0)
            .code("L-25ADBC56")
            .fixed(),
        cloudwatch_request_rate("DescribeAlarms", 9.0)
            .code("L-3C656869")
            .fixed(),
        // The alarm-ACTION disable, at the rate this service publishes for its own
        // counterpart (`EnableAlarmActions`, three requests a second), and the alarm-STATE
        // write, at the rate of the sourced alarm writes of the same plane (`DeleteAlarms`
        // and `PutCompositeAlarm`, three requests a second apiece).
        cloudwatch_request_rate("DisableAlarmActions", 3.0)
            .code("L-3C6EDDAF")
            .fixed(),
        cloudwatch_request_rate("SetAlarmState", 3.0)
            .code("L-C5640EA1")
            .fixed(),
    ]
}
