// SPDX-License-Identifier: CC0-1.0

//! Amazon Inspector Classic's published default-quota catalog.

use super::*;

/// Amazon Inspector Classic's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `inspector` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code inspector` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with, its limit and the sentence published under
/// it.
///
/// Every row is published under the `L-` code AWS mints for it, in the order that listing
/// publishes them: the assessment RUNS of the account, the instances of the runs that are
/// in progress, and the assessment TEMPLATES and TARGETS the account holds. All four are
/// counts of a plane of the account in a Region, which is the shape this service publishes
/// its whole catalog in, and its sentences word that plane as `per account per region`.
pub(in crate::state) fn inspector_quotas() -> Vec<QuotaRow> {
    // The two rows whose own sentence no source available here states are described in the
    // wording of their CLASS — a plane the account may CREATE per Region, as the recorded
    // sentence of the assessment-run row opens it — built once here with the counted phrase
    // of the row: a choice of this catalog rather than a published fact, replaced the
    // moment the row's own sentence can be sourced.
    let created_plane = |code: &str, name: &str, counted: &str, value: f64| {
        quota(name, value).code(code).describe(&format!(
            "The maximum number of {counted} that you can create per account per region."
        ))
    };
    vec![
        quota("Assessment runs", 50_000.0)
            .code("L-12943E2F")
            .describe(
                "The maximum number of assessment runs that you can create per account per \
                 region. You can have multiple assessment runs happening at the same time as \
                 long as the assessment targets used for these runs do not contain \
                 overlapping EC2 instances.",
            ),
        quota("Instances in running assessments", 500.0)
            .code("L-6750F872")
            .describe(
                "The maximum number of EC2 instances that can be included across all running \
                 assessments per account per region.",
            ),
        created_plane(
            "L-7A3AEC10",
            "Assessment Templates",
            "assessment templates",
            500.0,
        ),
        created_plane(
            "L-E1AFB5F4",
            "Assessment Targets",
            "assessment targets",
            50.0,
        ),
    ]
}
