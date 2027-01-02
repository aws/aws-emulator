// SPDX-License-Identifier: CC0-1.0

//! AWS HealthLake's published default-quota catalog.

use super::*;

/// One REQUEST-RATE quota of this service: the requests of one operation that may be made
/// per second against one plane.
///
/// Every member of such a row but its name, the operation, the plane and the limit is the
/// same across the class — counted with the `None` unit, published as adjustable, and
/// described by the sentence this service words a rate with ([`per_plane_rate_description`],
/// which is shared with the other service whose recorded rows word a rate by the plane it is
/// counted on) — so one constructor fills them and two rows of the class cannot drift apart.
/// The WINDOW AWS publishes these rates over is not among the data available here, so the
/// rows publish none rather than one named in this file.
fn healthlake_rate(
    code: &str,
    quota_name: &str,
    api_name: &str,
    counted_plane: &str,
    per_second: f64,
) -> QuotaRow {
    quota(quota_name, per_second)
        .code(code)
        .describe(&per_plane_rate_description(api_name, counted_plane))
}

/// AWS HealthLake's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `healthlake` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code healthlake` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with, its limit, the unit it is measured in and
/// the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This
/// service's catalog runs far past these rows, and the rest of it names no code this catalog
/// can cite for the quota it names — the code is the only thing that says which request rate
/// or which plane a row is for — so those rows are left to the default-quota-set gap rather
/// than published under a code guessed at here.
pub(in crate::state) fn healthlake_quotas() -> Vec<QuotaRow> {
    vec![
        // The input SIZE of one transformation job, which this service publishes measured
        // in gigabytes rather than counted, with the sentence the recorded listing states
        // for it.
        quota("Total input size per transformation job", 1.0)
            .code("L-037097B2")
            .unit("Gigabytes")
            .describe(
                "The maximum combined size of all source files in a single bulk \
                 transformation job.",
            ),
        // The per-DATA-STORE rates: the bulk-delete path and the resource-validation path.
        // The validation row's sentence carries a second one, which states the rate the
        // data stores created before this service raised it are held to.
        healthlake_rate(
            "L-2CB9F0B5",
            "Rate of StartFHIRBulkDeleteJob requests per data store",
            "StartFHIRBulkDeleteJob",
            DATA_STORE_PLANE,
            10.0,
        ),
        // The C-CDA input one SYNCHRONOUS conversion request may carry, which this service
        // publishes MEASURED in megabytes rather than counted, at the limit and with the
        // sentence a source available here states for this code — which words what is measured
        // as the conversion request's INPUT.
        quota("Maximum C-CDA file size for sync conversion", 1.0)
            .code("L-89013F06")
            .unit("Megabytes")
            .describe("The maximum size of a C-CDA input in a synchronous conversion request."),
        quota("Rate of ValidateResource requests per data store", 1000.0)
            .code("L-A7AC6F3E")
            .describe(&format!(
                "{} Data stores created prior to 8/21/2023 will be limited to 300 requests \
                 per second.",
                per_plane_rate_description("ValidateResource", DATA_STORE_PLANE)
            )),
        // The per-ACCOUNT planes: the transformation PROFILES an account may hold, and the
        // rates of the transformation-profile listing path and the synchronous conversion
        // path. The profile count is published at the limit, as the hard limit and with the
        // sentence a source available here states for its code: `Adjustable` is the member a
        // client decides whether an increase can be asked for at all by, so it is published
        // as that source states it rather than as the adjustable most rows of this catalog
        // are.
        quota("Number of transformation profiles per account", 20.0)
            .code("L-BDA4CDD8")
            .fixed()
            .describe("The maximum number of transformation profiles per account."),
        // The per-data-store rate of the bulk-delete READ path, one more row of the rate
        // class above, published under the code, for the operation and at the limit a source
        // available here states for it.
        healthlake_rate(
            "L-D16BCD46",
            "Rate of DescribeFHIRBulkDeleteJob requests per data store",
            "DescribeFHIRBulkDeleteJob",
            DATA_STORE_PLANE,
            10.0,
        ),
        // The remaining per-ACCOUNT rates. The limit AWS publishes for the listing path and
        // for the synchronous conversion path is not among the data available here, so each
        // carries the per-second allowance this service publishes an account-wide rate at —
        // the figure its recorded account-wide row states — rather than a number chosen
        // here, and each is replaced the moment its own figure can be sourced.
        healthlake_rate(
            "L-D236652C",
            "Rate of ListDataTransformationProfiles requests per account",
            "ListDataTransformationProfiles",
            ACCOUNT_PLANE,
            ACCOUNT_RATE,
        ),
        healthlake_rate(
            "L-E5116CDE",
            "Rate of sync (real-time) conversion requests (TransformData) per account",
            "TransformData",
            ACCOUNT_PLANE,
            ACCOUNT_RATE,
        ),
        // The transformation-profile READ and the transformation-job listing, two more rows
        // of the rate class, each published under the code and with the name a source
        // available here states for it — a name that states the ACCOUNT the calls are counted
        // on, which is the plane each row is therefore described by, and each carries that
        // plane's figure.
        healthlake_rate(
            "L-65C26560",
            "Rate of GetDataTransformationProfile requests per account",
            "GetDataTransformationProfile",
            ACCOUNT_PLANE,
            ACCOUNT_RATE,
        ),
        healthlake_rate(
            "L-DD07DA73",
            "Rate of ListDataTransformationJobs requests per account",
            "ListDataTransformationJobs",
            ACCOUNT_PLANE,
            ACCOUNT_RATE,
        ),
        // The CSV planes of one transformation job: the size of one file it takes in, which
        // this service publishes measured in megabytes, and the files that job may carry —
        // each published under the code, with the name, in the unit, at the limit and with the
        // sentence a source available here states for it. Both sentences name what is counted
        // or measured as a CSV source file of a bulk transformation job: the size row measures
        // an INDIVIDUAL such file, and the count row counts the files of a SINGLE job. The
        // count row is published as a HARD limit — `Adjustable` is the member a client decides
        // whether an increase can be asked for at all by, so it is published as that source
        // states it rather than as the adjustable most rows of this catalog are.
        quota("Size per CSV file in a transformation job", 50.0)
            .code("L-6E92BF8D")
            .unit("Megabytes")
            .describe(
                "The maximum size of an individual CSV source file in a bulk transformation \
                 job.",
            ),
        quota("CSV files per transformation job", 20.0)
            .code("L-D5D18989")
            .fixed()
            .describe(
                "The maximum number of CSV source files in a single bulk transformation job.",
            ),
    ]
}

/// The plane a per-data-store rate is counted on, as this service's sentences name it.
const DATA_STORE_PLANE: &str = "data store";

/// The plane an account-wide rate is counted on, as this service's sentences name it.
const ACCOUNT_PLANE: &str = "account";

/// The requests of one operation an account may make per second.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes this
/// per-second allowance for the account-wide rate the evidence behind this catalog cites, so
/// it is the figure the CLASS is published at rather than one row's own limit.
const ACCOUNT_RATE: f64 = 1.0;
