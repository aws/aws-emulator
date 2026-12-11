// SPDX-License-Identifier: CC0-1.0

//! AWS IoT Events's published default-quota catalog.

use super::*;

/// AWS IoT Events's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `iotevents` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code iotevents` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with, its limit and the sentence published under
/// it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This
/// service's catalog runs far past these rows, and the rest of it names no code this catalog
/// can cite for the quota it names, so those rows are left to the default-quota-set gap
/// rather than published under another quota's code.
///
/// This service words a plane of the account as `for this account` and a plane of one model
/// as what is allowed IN that model, and one of its sentences carries no closing stop: the
/// rows below carry the sentence published under their own code as it is published, stop or
/// no stop.
pub(in crate::state) fn iotevents_quotas() -> Vec<QuotaRow> {
    vec![
        // The STATE plane of one detector model: what the model itself may hold.
        quota("States per detector model", 20.0)
            .code("L-0B548925")
            .describe("The maximum number of states allowed in a detector model."),
        // The ALARM MODEL and DETECTOR MODEL planes of the account, and the analyses of a
        // detector model that may be running at once.
        quota("Maximum alarm models per account", 200.0)
            .code("L-134442DD")
            .describe("The maximum number of alarm models for this account."),
        quota("Number of detector model analyses in RUNNING status", 10.0)
            .code("L-18935129")
            .describe(
                "The maximum number of detector model analyses in RUNNING status for this \
                 account.",
            ),
        quota("Detector models", 50.0)
            .code("L-279A67DA")
            .describe("The maximum number of Detector models for this account."),
        // The recipients ONE notification action of an alarm model may name, whose
        // published sentence carries no closing stop.
        quota(
            "Maximum number of recipients per notification action in an alarm model",
            10.0,
        )
        .code("L-DE2C2CBE")
        .describe(
            "The maximum number of recipients that can be specified in a notification action \
             in an alarm model",
        ),
    ]
}
