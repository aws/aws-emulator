// SPDX-License-Identifier: CC0-1.0

//! AWS IoT TwinMaker's published default-quota catalog.

use super::*;

/// AWS IoT TwinMaker's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `iottwinmaker` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code iottwinmaker`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit, its adjustability and
/// the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// this service's published catalog names no code this catalog can cite for the quota it
/// names, so those rows are left to the default-quota-set gap rather than published under
/// another quota's code.
///
/// This service states a SIZE's unit in the sentence rather than in `Unit`, which is what
/// the recorded sentence of its import-file row does, so such a row is published counted.
pub(in crate::state) fn iottwinmaker_quotas() -> Vec<QuotaRow> {
    // The two structural DEPTH limits of a component type whose own sentence no source
    // available here states are described in the wording of their CLASS — how deep one of
    // this service's component-type trees may run — built once here with the tree of the
    // row: a choice of this catalog rather than a published fact, replaced the moment the
    // row's own sentence can be sourced.
    let tree_depth = |code: &str, name: &str, tree: &str, levels: f64| {
        quota(name, levels)
            .code(code)
            .describe(&format!("The maximum depth of a component type {tree}."))
    };
    vec![
        // The multi-inheritance plane of ONE component type, which this service publishes
        // as a quota that cannot be raised, with the sentence the recorded listing states
        // for it — the one that names the `extendsFrom` relationship the parents are
        // declared through.
        quota("Parent component types per child component type", 10.0)
            .code("L-0169BFDB")
            .fixed()
            .describe(
                "The maximum number of multi-inheritance parent component types or \
                 \"extendsFrom\" relationships one component type can have.",
            ),
        // The SIZE a metadata transfer job's import file may reach, whose sentence states
        // the megabytes the limit is counted in.
        quota("Size of the metadata transfer job import file", 100.0)
            .code("L-09F67DF4")
            .describe("The maximum size of the imported file (in MB)."),
        // The WORKSPACE plane of the account in a Region, and the entities ONE workspace
        // may hold.
        quota("Workspaces in this account in the current Region", 15.0)
            .code("L-3BCB51AD")
            .describe(
                "The maximum number of workspaces in this account in the current Region.",
            ),
        tree_depth(
            "L-6B0BA854",
            "Component type composition tree depth",
            "composition tree",
            5.0,
        ),
        quota("Entities per workspace", 50_000.0)
            .code("L-ADB4D9B9")
            .describe("The maximum number of entities allowed per workspace."),
        tree_depth(
            "L-C511254B",
            "Depth of component type hierarchy",
            "hierarchy",
            10.0,
        ),
    ]
}
