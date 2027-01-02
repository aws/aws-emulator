// SPDX-License-Identifier: CC0-1.0

//! Amazon EMR on EKS's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name Amazon EMR on EKS publishes its call counts under, which is
/// the `Service` dimension of every metered quota of this service.
///
/// SOURCE: the `MetricDimensions` of the `UsageMetric` the recorded default-quota listing of
/// this service code carries on its throttle rows, which name the service as its two words
/// without the `Amazon` prefix. It is the dimension VALUE a client puts in the
/// `GetMetricData` query that reads the usage, so it is this string rather than the display
/// name the integrated-service inventory reports for the code.
const EMR_CONTAINERS_USAGE_SERVICE: &str = "EMR Containers";

/// The SUSTAINED plane of an API throttle: the calls of one operation this service processes
/// per second.
const RATE_PLANE: &str = "rate";

/// The BURST plane of an API throttle: the calls of one operation it processes at once.
const BURST_PLANE: &str = "burst";

/// The sentence this service publishes for one plane of an API throttle, with the operation
/// it throttles named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the burst
/// plane of its job-submission operation as exactly this sentence and the sustained plane of
/// its operations as the per-second form of it — a form this service words WITHOUT a relative
/// pronoun before the verb, which is how its own rate rows are published. The two sentences
/// differ only in the plane they name, so one constructor fills both and two rows of a plane
/// cannot drift apart.
fn api_throttle_description(api_name: &str, plane: &str) -> String {
    let bound = if plane == BURST_PLANE {
        "allowed to be processed in one burst"
    } else {
        "can be processed per second"
    };
    format!(
        "The maximum number of {api_name} API requests {bound} in this account in the current \
         Region."
    )
}

/// One API-THROTTLE plane of this service: how many calls of ONE operation it serves —
/// the rate a caller may keep up (`API throttle rate quota`), or the calls that may arrive
/// at once beside it (`API throttle burst quota`).
///
/// Every member of such a row but the operation's own name, the limit and which of the two
/// planes it is, is the same across the class — counted, published as adjustable, described
/// by the sentence that plane is published with and metered by that operation's `AWS/Usage`
/// `CallCount` under this service's display name, with no window of its own — so one
/// constructor fills them and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// burst plane of its job-run and security-configuration operations with exactly that
/// metric, those names and that sentence.
fn api_throttle(code: &str, api_name: &str, plane: &str, calls: f64) -> QuotaRow {
    quota(format!("{api_name} API throttle {plane} quota"), calls)
        .code(code)
        .metric_without_period(call_count_metric(EMR_CONTAINERS_USAGE_SERVICE, api_name))
        .describe(&api_throttle_description(api_name, plane))
}

/// Amazon EMR on EKS's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `emr-containers` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, the sentence it is published with and the `AWS/Usage` series its usage is read
/// from, in the order that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it, and EVERY code that listing
/// carries keeps a row: a code that resolves to nothing makes a quota that exists in AWS look
/// nonexistent, which is the fault the module header exists to avoid. The codes whose own
/// plane no source available here states therefore carry one of the planes the sourced rows
/// leave unpublished, marked where it is built ([`unsourced_api_throttles`]).
///
/// A PLANE left with no code of its own is published under NO row, because minting a code
/// would assert an identity AWS never assigned. The SUSTAINED plane of the job submission is
/// one of them: the listing binds `L-7A243F80` to that operation's BURST plane, and the code
/// its sustained rate is published under is not among the data available here.
///
/// That listing also binds `L-153AD8B0` to the BURST plane of the VIRTUAL CLUSTER creation,
/// at this service's burst figure, so that row is published below under its own code. It
/// binds four more: the SUSTAINED rate of the job-run read (`L-C321754F`, at the rate it
/// states for that code) and of the job-template creation (`L-DB01B55A`, likewise), and the
/// BURST allowance of the managed-endpoint creation (`L-7AA0FF83`) and of the virtual-cluster
/// read (`L-E68AE712`, at the figure it states for THAT code rather than at the burst class's).
///
/// It states three further planes, each published below under its own code at the limit it
/// states for it: the SUSTAINED rate of the virtual-cluster read (`L-75EC5049`) and of the
/// job-run listing (`L-565434BF`), and the BURST allowance of the job-template read
/// (`L-23BD7F93`). The remaining codes that listing carries name a plane no source available
/// here states, and they are published by [`unsourced_api_throttles`] rather than left to
/// resolve to nothing.
pub(in crate::state) fn emr_containers_quotas() -> Vec<QuotaRow> {
    let mut rows = vec![
        // The SUSTAINED rate of one control-plane operation, and the BURST allowance of
        // two others: this service publishes both planes of every operation it throttles,
        // each metered by that operation's own call count.
        api_throttle("L-A95AA2BC", "DeleteVirtualCluster", RATE_PLANE, 1.0),
        api_throttle("L-752AC3ED", "CancelJobRun", BURST_PLANE, BURST_CALLS),
        api_throttle(
            "L-6DDC2BC3",
            "DescribeSecurityConfiguration",
            BURST_PLANE,
            BURST_CALLS,
        ),
        // Three more SUSTAINED rates of the same class, each published under the code that
        // listing states its operation and its rate for: the managed-endpoint read and
        // creation, and the job-run cancellation. The sentence published under the
        // managed-endpoint CREATION's code is not among the data available here, so that row
        // carries the class's own per-second form and is replaced the moment its sentence can
        // be sourced (see the module header).
        api_throttle("L-BA261527", "DescribeManagedEndpoint", RATE_PLANE, 5.0),
        api_throttle("L-0E144DD3", "CreateManagedEndpoint", RATE_PLANE, 1.0),
        api_throttle("L-64915D20", "CancelJobRun", RATE_PLANE, 1.0),
        // The BURST allowance of the job SUBMISSION and of the VIRTUAL CLUSTER creation,
        // which the recorded listing publishes under these codes at the figure the burst
        // class carries.
        api_throttle("L-7A243F80", "StartJobRun", BURST_PLANE, BURST_CALLS),
        api_throttle(
            "L-153AD8B0",
            "CreateVirtualCluster",
            BURST_PLANE,
            BURST_CALLS,
        ),
        // Four more planes of the same class, each published under the code that listing
        // states its operation, its plane and its limit for: the SUSTAINED rate of the job-run
        // read (the one row of this catalog published above the class's per-second figures)
        // and of the job-template creation, beside the BURST allowance of the
        // managed-endpoint creation and of the virtual-cluster read — the one burst row this
        // service publishes above the class's figure, so it carries the allowance that listing
        // states for its own code.
        api_throttle("L-C321754F", "DescribeJobRun", RATE_PLANE, 20.0),
        api_throttle("L-DB01B55A", "CreateJobTemplate", RATE_PLANE, 1.0),
        api_throttle(
            "L-7AA0FF83",
            "CreateManagedEndpoint",
            BURST_PLANE,
            BURST_CALLS,
        ),
        api_throttle(
            "L-E68AE712",
            "DescribeVirtualCluster",
            BURST_PLANE,
            VIRTUAL_CLUSTER_READ_BURST_CALLS,
        ),
        // Three further planes the recorded listing binds to codes of this service, each
        // published under its own code at the limit it states for that code: the SUSTAINED
        // rate of the virtual-cluster and job-run READS, at this service's read rate, and the
        // BURST allowance of the job-template read, at the burst class's figure.
        api_throttle("L-75EC5049", "DescribeVirtualCluster", RATE_PLANE, READ_CALLS),
        api_throttle("L-565434BF", "ListJobRuns", RATE_PLANE, READ_CALLS),
        api_throttle(
            "L-23BD7F93",
            "DescribeJobTemplate",
            BURST_PLANE,
            BURST_CALLS,
        ),
    ];
    rows.extend(unsourced_api_throttles());
    rows
}

/// The API-throttle rows of this service whose own plane no source available here names.
///
/// UNSOURCED BINDINGS: the recorded default-quota listing of `emr-containers` publishes a row
/// under each of these codes, and no source available here states which operation and which of
/// the two throttle planes that row covers. A code that resolves to nothing makes a quota that
/// exists in AWS look nonexistent, so each code carries one plane of this service's API
/// throttle class, taken from the planes the catalog's SOURCED rows above leave unpublished —
/// the operations of the EMR on EKS API in the order they are named, each operation's
/// sustained rate before its burst allowance — paired with the codes in their own order. None
/// of it is a claim that AWS publishes that plane under that code, and each row is replaced
/// the moment the quota its code names can be sourced.
///
/// The limits are not chosen here either: a SUSTAINED rate carries the figure this service
/// publishes for the sourced sibling of its own kind of call — [`WRITE_CALLS`] for an
/// operation that changes a resource, [`READ_CALLS`] for one that reads or lists — and a BURST
/// allowance the figure [`BURST_CALLS`] the class is published at.
fn unsourced_api_throttles() -> Vec<QuotaRow> {
    vec![
        api_throttle("L-049C5440", "CreateJobTemplate", BURST_PLANE, BURST_CALLS),
        api_throttle(
            "L-10C68888",
            "CreateSecurityConfiguration",
            RATE_PLANE,
            WRITE_CALLS,
        ),
        api_throttle(
            "L-357C187E",
            "CreateSecurityConfiguration",
            BURST_PLANE,
            BURST_CALLS,
        ),
        api_throttle(
            "L-3A14F748",
            "CreateVirtualCluster",
            RATE_PLANE,
            WRITE_CALLS,
        ),
        api_throttle("L-3FB59837", "DeleteJobTemplate", RATE_PLANE, WRITE_CALLS),
        api_throttle("L-3FBDB52A", "DeleteJobTemplate", BURST_PLANE, BURST_CALLS),
        api_throttle(
            "L-417184CD",
            "DeleteManagedEndpoint",
            RATE_PLANE,
            WRITE_CALLS,
        ),
        api_throttle(
            "L-44D0A65F",
            "DeleteManagedEndpoint",
            BURST_PLANE,
            BURST_CALLS,
        ),
        api_throttle(
            "L-478B4EF8",
            "DeleteSecurityConfiguration",
            RATE_PLANE,
            WRITE_CALLS,
        ),
        api_throttle(
            "L-62FC3F88",
            "DeleteSecurityConfiguration",
            BURST_PLANE,
            BURST_CALLS,
        ),
        api_throttle(
            "L-7BA9C81C",
            "DeleteVirtualCluster",
            BURST_PLANE,
            BURST_CALLS,
        ),
        api_throttle("L-7E8E6AC0", "DescribeJobRun", BURST_PLANE, BURST_CALLS),
        api_throttle("L-87C5AE74", "DescribeJobTemplate", RATE_PLANE, READ_CALLS),
        api_throttle(
            "L-8C2B4C1B",
            "DescribeManagedEndpoint",
            BURST_PLANE,
            BURST_CALLS,
        ),
        api_throttle(
            "L-8D61D4A3",
            "DescribeSecurityConfiguration",
            RATE_PLANE,
            READ_CALLS,
        ),
        api_throttle(
            "L-9DB0BF8E",
            "GetManagedEndpointSessionCredentials",
            RATE_PLANE,
            READ_CALLS,
        ),
        api_throttle(
            "L-A8B95F18",
            "GetManagedEndpointSessionCredentials",
            BURST_PLANE,
            BURST_CALLS,
        ),
        api_throttle("L-C1362F1E", "ListJobRuns", BURST_PLANE, BURST_CALLS),
        api_throttle("L-C3B42DAF", "ListJobTemplates", RATE_PLANE, READ_CALLS),
        api_throttle("L-C3E21E6D", "ListJobTemplates", BURST_PLANE, BURST_CALLS),
        api_throttle("L-C54DE4F3", "ListManagedEndpoints", RATE_PLANE, READ_CALLS),
        api_throttle(
            "L-D039DBDA",
            "ListManagedEndpoints",
            BURST_PLANE,
            BURST_CALLS,
        ),
        api_throttle(
            "L-D7BA7727",
            "ListSecurityConfigurations",
            RATE_PLANE,
            READ_CALLS,
        ),
        api_throttle(
            "L-EF7EF009",
            "ListSecurityConfigurations",
            BURST_PLANE,
            BURST_CALLS,
        ),
        api_throttle("L-F2A91621", "ListTagsForResource", RATE_PLANE, READ_CALLS),
        api_throttle(
            "L-F61EA729",
            "ListTagsForResource",
            BURST_PLANE,
            BURST_CALLS,
        ),
        api_throttle("L-F8831434", "ListVirtualClusters", RATE_PLANE, READ_CALLS),
    ]
}

/// The calls of one operation this service processes in a burst.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this same
/// figure for the burst plane of the job-run cancellation, of the security-configuration
/// read, of the job submission and of the job-template read — so it is the figure the burst
/// class is published at.
const BURST_CALLS: f64 = 25.0;

/// The calls of the VIRTUAL CLUSTER READ this service processes in a burst.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes that one
/// operation's burst allowance ABOVE the figure the rest of the class carries
/// ([`BURST_CALLS`]), so it is stated for that row rather than shared with its siblings.
const VIRTUAL_CLUSTER_READ_BURST_CALLS: f64 = 100.0;

/// The SUSTAINED calls a second this service publishes for an operation that READS or LISTS.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this same
/// rate for the managed-endpoint read, the virtual-cluster read and the job-run listing — so
/// it is the rate this service publishes for the reads of its control plane, and the figure an
/// unsourced read row of [`unsourced_api_throttles`] carries.
const READ_CALLS: f64 = 5.0;

/// The SUSTAINED calls a second this service publishes for an operation that CHANGES a
/// resource.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this same
/// rate for the virtual-cluster deletion, the managed-endpoint creation, the job-run
/// cancellation and the job-template creation — so it is the rate this service publishes for
/// the writes of its control plane, and the figure an unsourced write row of
/// [`unsourced_api_throttles`] carries.
const WRITE_CALLS: f64 = 1.0;
