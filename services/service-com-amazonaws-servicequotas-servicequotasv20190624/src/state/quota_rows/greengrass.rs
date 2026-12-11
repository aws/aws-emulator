// SPDX-License-Identifier: CC0-1.0

//! AWS IoT Greengrass's published default-quota catalog.

use super::*;

/// AWS IoT Greengrass's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `greengrass` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code greengrass` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with, its limit, the unit it is measured in, its
/// adjustability and the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// this service's published catalog names no code this catalog can cite for the quota it
/// names, so those rows are left to the default-quota-set gap rather than published under
/// another quota's code.
///
/// This service's catalog spans both generations of Greengrass, and its published sentences
/// say which: a row of the first generation names the Greengrass V1 group or core it is
/// counted on, a row of the second names the Greengrass V2 resource it counts. Every row
/// below is published as a quota that cannot be raised, which is what the recorded listing
/// of this code states for them.
pub(in crate::state) fn greengrass_quotas() -> Vec<QuotaRow> {
    vec![
        // The COMPONENT plane of the account: a count of the Greengrass V2 components the
        // service holds, with the sentence the recorded listing states for it.
        quota("Components", 5000.0)
            .code("L-4676BC3D")
            .fixed()
            .describe(
                "The maximum number of Greengrass V2 components that you can create in this \
                 account in the current Region.",
            ),
        // The RESOURCE planes of the first generation: what one Greengrass V1 group may
        // hold, and what one of its Lambda functions may use. The sentence AWS publishes
        // under either code is not among the data available here, so each row carries the
        // wording of its own CLASS — a count of a plane of the V1 deployment, named with
        // the V1 group and the V1 core the recorded sentences of this service name — marked
        // here: a choice of this catalog rather than a published fact, replaced the moment
        // the row's own sentence can be sourced.
        quota("Resources per Greengrass group", 200.0)
            .code("L-56EE2BF6")
            .fixed()
            .describe("The maximum number of resources per Greengrass V1 group."),
        quota("Resources per Lambda function (V1)", 20.0)
            .code("L-966A9851")
            .fixed()
            .describe(
                "The maximum number of resources per Lambda function that runs on a \
                 Greengrass V1 core.",
            ),
        // The LENGTH a core device's thing name may run to, and the SIZE a deployment
        // document may reach with large configuration support. Both are limits of the
        // service's own formats rather than allowances of the account, which is what
        // `Unit` `Megabytes` on the second one reports: the recorded listing publishes it
        // measured in megabytes rather than counted, and words its sentence around what
        // that document carries.
        quota("Core device thing name length", 124.0)
            .code("L-AB912DF1")
            .fixed()
            .describe(
                "The maximum number of characters in a Greengrass core device thing name. \
                 Core devices are AWS IoT things.",
            ),
        quota(
            "Deployment document size (with large configuration support)",
            6.0,
        )
        .code("L-B4267AEE")
        .unit("Megabytes")
        .fixed()
        .describe(
            "The maximum size (in MB) of a deployment document with large configuration \
             support. The deployment document includes the component configurations, \
             deployment configurations, and payload overhead.",
        ),
    ]
}
