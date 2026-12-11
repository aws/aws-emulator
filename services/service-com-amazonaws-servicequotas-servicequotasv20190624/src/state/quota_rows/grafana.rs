// SPDX-License-Identifier: CC0-1.0

//! Amazon Managed Grafana's published default-quota catalog.

use super::*;

/// One per-API REQUEST-RATE quota of this service: the requests of one control-plane
/// operation an account may make per second.
///
/// Every member of such a row but the operation's own name and the limit is the same across
/// the class — counted with the `None` unit, published as a hard limit, published over the
/// one-second window and described by the sentence this service words a rate with
/// ([`commas_request_rate_description`], which is shared with the other service whose
/// recorded rows set the per-second allowance off by commas) — so one constructor fills them
/// and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the rate
/// of one of its operations under exactly that name, window, adjustability and sentence.
fn grafana_api_rate(code: &str, api_name: &str, per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} requests"), per_second)
        .code(code)
        .fixed()
        .period(1, "SECOND")
        .describe(&commas_request_rate_description(api_name))
}

/// Amazon Managed Grafana's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `grafana` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code grafana` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with, its limit, its adjustability, the window the
/// rate rows publish and the sentence published under each of them.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// this service's published catalog names no code this catalog can cite for the quota it
/// names, so those rows are left to the default-quota-set gap rather than published under a
/// code this catalog would be guessing at: a code identifies ONE quota, and a row published
/// under another quota's code resolves a limit AWS never published there.
///
/// This service publishes its API rate quotas as NOT adjustable, which the recorded
/// default-quota listing of this code states for the rate rows below.
pub(in crate::state) fn grafana_quotas() -> Vec<QuotaRow> {
    vec![
        // The WORKSPACE plane of the account, which this service publishes as adjustable,
        // with the sentence that listing states for it.
        quota("Number of workspaces", 5.0)
            .code("L-2C2D5119")
            .describe(
                "The maximum number of workspaces that you can have in this account in the \
                 current region.",
            ),
        // The request RATES of this service's control-plane operations: the licence paths,
        // the workspace delete path and the authentication path, each published under its
        // own code. Every one of them is published at the per-second allowance this service
        // publishes a control-plane operation's rate at, which is the figure the recorded
        // listing states for the `UpdateWorkspaceAuthentication` row — the class's figure
        // rather than a number chosen here, replaced the moment a row's own one can be
        // sourced.
        grafana_api_rate("L-482DE601", "DisassociateLicense", CONTROL_PLANE_RATE),
        grafana_api_rate(
            "L-6A33FFDD",
            "UpdateWorkspaceAuthentication",
            CONTROL_PLANE_RATE,
        ),
        grafana_api_rate("L-A947D66C", "AssociateLicense", CONTROL_PLANE_RATE),
        grafana_api_rate("L-DE04A994", "DeleteWorkspace", CONTROL_PLANE_RATE),
    ]
}

/// The requests of one control-plane operation an account may make per second.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes this
/// same per-second allowance for the rate row the evidence behind this catalog cites, so it
/// is the figure the CLASS is published at rather than one row's own limit.
const CONTROL_PLANE_RATE: f64 = 1.0;
