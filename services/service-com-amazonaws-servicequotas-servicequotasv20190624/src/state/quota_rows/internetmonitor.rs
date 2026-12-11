// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch Internet Monitor's published default-quota catalog.

use super::*;

/// Amazon CloudWatch Internet Monitor's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `internetmonitor` service code
/// (what `aws service-quotas list-aws-default-service-quotas --service-code
/// internetmonitor` reports), and the recorded default-quota listing of that code for which
/// `QuotaCode` each quota is published under, the name AWS words it with, its limit, its
/// adjustability and the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. A row of
/// this service's catalog whose code no source available here names is left to the
/// default-quota-set gap rather than published under another quota's code.
///
/// Every one of these rows is published as a quota that cannot be raised, which is what the
/// recorded listing of this code states for all three.
pub(in crate::state) fn internetmonitor_quotas() -> Vec<QuotaRow> {
    vec![
        // The DAYS a resolved health event's information is kept for, which is a retention
        // of what AWS holds rather than a count of the account's own resources — this
        // service publishes it counted in days, so the row is published with the countable
        // `None` unit the recorded listing carries for it.
        quota("Days that health events are retained", 400.0)
            .code("L-4C7E946E")
            .fixed()
            .describe(
                "The number of days that AWS keeps information about a resolved Internet \
                 Monitor health event.",
            ),
        // The MONITOR plane of the account in a Region, and the resources ONE monitor may
        // watch.
        quota("Monitors per account per AWS Region", 50.0)
            .code("L-99A570F6")
            .fixed()
            .describe("The maximum number of monitors in an account in one AWS Region."),
        quota("Resources per monitor", 50.0)
            .code("L-D43DFC35")
            .fixed()
            .describe("The maximum number of resources that a monitor can have."),
    ]
}
