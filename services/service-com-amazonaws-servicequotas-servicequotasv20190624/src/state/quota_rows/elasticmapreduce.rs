// SPDX-License-Identifier: CC0-1.0

//! Amazon EMR's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name Amazon EMR publishes its call counts under, which is the
/// `Service` dimension of every metered row of this service.
///
/// SOURCE: the `MetricDimensions` of the `UsageMetric` the recorded default-quota listing of
/// this service code carries on its rate rows. It is the dimension VALUE a client puts in the
/// `GetMetricData` query that reads the usage, never the `ServiceCode`.
const EMR_USAGE_SERVICE: &str = "Amazon EMR";

/// The `Description` this service publishes for a per-API REQUEST-RATE quota: the requests of
/// the operation the row names that a caller may PERFORM each second, counted for this
/// account in the current Region.
///
/// SOURCE: the recorded default-quota listing of this service code, whose rate rows open on
/// exactly this sentence around the operation's own name. It is fixed text around that name,
/// so every row of the class is described through this one function rather than by a sentence
/// written out per row, and it is NOT the sentence other services word the same fact with
/// ([`api_rate_description`], [`request_rate_description`]): pick the one the service's own
/// recorded rows carry.
fn emr_rate_description(api_name: &str) -> String {
    format!(
        "The maximum number of {api_name} requests per second that you can perform in this \
         account in the current Region."
    )
}

/// The WHOLE `Description` this service publishes for a per-API request-rate quota: the
/// class's opening sentence ([`emr_rate_description`]) followed by the sentence that states
/// what the throttled operation DOES.
///
/// SOURCE: the recorded default-quota listing of this service code, whose rate rows carry
/// those two sentences, in that order, separated by one space — the second stating the
/// operation's own behaviour. Joining them here is what keeps one construction of the class's
/// text, so a row cannot drift from the opening the rest of the class carries.
fn emr_rate_sentence(api_name: &str, api_behaviour: &str) -> String {
    format!("{} {api_behaviour}", emr_rate_description(api_name))
}

/// One per-API REQUEST-RATE quota of this service: the requests of one EMR operation that
/// may be made per second.
///
/// Every member of such a row but the operation's own name and the limit is the same across
/// the class — counted with the `None` unit, published over the one-second window, metered by
/// that operation's `AWS/Usage` `CallCount` ([`call_count_metric`]) under this service's
/// display name and described by the class's own sentence ([`emr_rate_description`]) — so one
/// constructor fills them and two rows of the class cannot drift apart. This service
/// words such a quota as the SENTENCE that states the allowance, with the operation named in
/// it, rather than with the terse `Rate of <Api> requests` phrase other services publish, so
/// the `QuotaName` is built from that sentence around the operation's own name.
///
/// SOURCE: the recorded default-quota listing of the `elasticmapreduce` service code, which
/// states which `QuotaCode` throttles which operation, the wording each row is published
/// under, the one-second window, the usage series each row's call count is published under
/// and the sentence the class opens on.
fn emr_api_rate(code: &str, api_name: &str, per_second: f64) -> QuotaRow {
    quota(
        format!("The maximum number of {api_name} API requests that you can make per second."),
        per_second,
    )
    .code(code)
    .period(1, "SECOND")
    .metric(call_count_metric(EMR_USAGE_SERVICE, api_name))
    .describe(&emr_rate_description(api_name))
}

/// Amazon EMR's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `elasticmapreduce` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code elasticmapreduce`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the wording AWS states it with, its limit and the window it
/// publishes.
///
/// This service publishes one request-rate row per API operation beside the clusters an
/// account may have running, and the code is the only thing that says which operation a rate
/// row is for, so the rows whose code no source available here names are left to the
/// default-quota-set gap rather than bound to an operation guessed at here.
pub(in crate::state) fn elasticmapreduce_quotas() -> Vec<QuotaRow> {
    vec![
        // The CLUSTERS of one account that may be active at once, the one row of this
        // catalog AWS publishes under a code of its own rather than in the `L-` namespace:
        // the recorded default-quota listing of this code states `ActiveClusters`, which is
        // also the descriptive form of the quota's own name, so the row answers to the code
        // AWS publishes it under either way (see `super::super::descriptive_quota_code`).
        quota("Active clusters", 100.0),
        // The per-API rates whose `QuotaCode`, throttled operation and requests per second a
        // source available here states. The step read is published at the higher per-second
        // allowance that source states for it; the security-configuration deletion's and the
        // instance-fleet listing's own figures are not among that data, so each carries the
        // allowance this service publishes its other paths at — the figure of the sourced
        // `ListReleaseLabels` row — rather than a number chosen here, and each is replaced the
        // moment its own figure can be sourced (see the module header of [`super`]).
        //
        // Every row of the class closes its published sentence on a SECOND one, which states
        // what the operation the row throttles DOES: the recorded listing states that closing
        // sentence under the release-label listing's code, under the step read's and under the
        // security-configuration deletion's, so each of those rows carries it after the class's
        // own opening. The instance-fleet listing's own closing sentence is not among the data
        // available here, so it publishes the class's opening alone rather than a sentence
        // worded for it here (see the module header of [`super`]).
        emr_api_rate("L-27ABC861", "ListReleaseLabels", API_RATE).describe(&emr_rate_sentence(
            "ListReleaseLabels",
            "ListReleaseLabels retrieves release labels of Amazon EMR services in the region.",
        )),
        emr_api_rate("L-85BA8360", "ListInstanceFleets", API_RATE),
        emr_api_rate("L-B810434D", "DescribeStep", 10.0).describe(&emr_rate_sentence(
            "DescribeStep",
            "DescribeStep provides more detail about the cluster step.",
        )),
        // The REPLENISHMENT rate of the instance-fleet listing: the rate at which this
        // service refills the calls of one operation, which it publishes as a terse
        // `Replenishment rate of <Api> calls` name at a fractional per-second figure rather
        // than as the sentence its request-rate class is named with. The code, that name, the
        // figure and its adjustability are what a source available here states for the row;
        // its own sentence and window are not among that data, so it carries the sentence this
        // service words the THROTTLE of the same operation with ([`emr_rate_description`]) and
        // publishes no window, each replaced the moment the row's own fact can be sourced (see
        // the module header of [`super`]).
        quota("Replenishment rate of ListInstanceFleets calls", 0.5)
            .code("L-C0B235E1")
            .describe(&emr_rate_description("ListInstanceFleets")),
        emr_api_rate("L-F0B1A0AC", "DeleteSecurityConfiguration", API_RATE).describe(
            &emr_rate_sentence(
                "DeleteSecurityConfiguration",
                "DeleteSecurityConfiguration deletes a security configuration.",
            ),
        ),
    ]
}

/// The requests of one of this service's non-read paths that may be made per second.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this
/// per-second allowance for the release-label listing the evidence behind this catalog
/// cites, so it is the figure that CLASS is published at rather than one row's own limit.
const API_RATE: f64 = 5.0;
