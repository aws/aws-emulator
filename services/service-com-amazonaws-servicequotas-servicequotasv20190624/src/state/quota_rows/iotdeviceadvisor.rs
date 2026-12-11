// SPDX-License-Identifier: CC0-1.0

//! AWS IoT Core Device Advisor's published default-quota catalog.

use super::*;

/// One per-API REQUEST-RATE quota of this service: the requests of one Device Advisor
/// operation that may be made per second.
///
/// Every member of such a row but the operation's own name and the limit is the same across
/// the class — counted with the `None` unit and published as a quota that cannot be raised,
/// which is what the recorded listing of this code states for every rate row — so one
/// constructor fills them and two rows of the class cannot drift apart. The WINDOW AWS
/// publishes these rates over is not among the data available here, so the rows publish none
/// rather than one named in this file.
///
/// The sentence AWS publishes under these codes is not among the data available here either,
/// so the class carries the wording Service Quotas publishes a per-API rate in
/// ([`api_rate_description`]) around the operation's own name: a choice of this catalog
/// rather than a published fact, replaced the moment a row's own sentence can be sourced.
fn iotdeviceadvisor_api_rate(code: &str, api_name: &str, per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} API requests"), per_second)
        .code(code)
        .fixed()
        .describe(&api_rate_description(api_name))
}

/// AWS IoT Core Device Advisor's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `iotdeviceadvisor` service code
/// (what `aws service-quotas list-aws-default-service-quotas --service-code
/// iotdeviceadvisor` reports), and the recorded default-quota listing of that code for
/// which `QuotaCode` each quota is published under, the name AWS words it with, its limit,
/// the unit it is measured in, its adjustability and the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This
/// service's catalog runs past these rows, and the rest of it names no code this catalog can
/// cite for the quota it names, so those rows are left to the default-quota-set gap rather
/// than published under a code guessed at here.
///
/// Every row of this catalog is published as a quota that cannot be raised, which is what
/// the recorded listing of this code states for them.
pub(in crate::state) fn iotdeviceadvisor_quotas() -> Vec<QuotaRow> {
    vec![
        // How long ONE test case may run before it fails, which this service publishes
        // MEASURED in seconds rather than counted — the unit the recorded listing carries
        // for it — and words as the time until the case fails.
        quota("Test case execution time", 10_800.0)
            .code("L-3F694CF6")
            .unit("Seconds")
            .fixed()
            .describe("The maximum time until a test case fails if not completed."),
        // The READ paths of the Device Advisor API. The limit AWS publishes for the
        // suite-definition read is not among the data available here, so it carries the
        // per-second allowance this service publishes a read path at — the figure its
        // recorded `ListTagsForResource` row states — rather than a number chosen here, and
        // it is replaced the moment its own figure can be sourced.
        iotdeviceadvisor_api_rate("L-47C420DE", "GetSuiteDefinition", READ_RATE),
        // The MQTT connection plane of one client id: the CONNECT requests a test device
        // may send per second under it.
        quota("MQTT CONNECT requests per client ID", 1.0)
            .code("L-A93693EE")
            .fixed()
            .describe(
                "The maximum number of MQTT Connect requests sent from a test device per \
                 second per client ID.",
            ),
        iotdeviceadvisor_api_rate("L-ACC4886B", "ListTagsForResource", READ_RATE),
        // The path that STARTS a suite run, which this service publishes at the lower
        // per-second allowance its run-starting path carries.
        iotdeviceadvisor_api_rate("L-D95868BC", "StartSuiteRun", 1.0),
    ]
}

/// The requests of one READ operation of this API that may be made per second.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes this
/// per-second allowance for the read path the evidence behind this catalog cites, so it is
/// the figure the READ class is published at rather than one row's own limit.
const READ_RATE: f64 = 10.0;
