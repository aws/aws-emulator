// SPDX-License-Identifier: CC0-1.0

//! AWS IoT TwinMaker's published default-quota catalog.

use super::*;

/// One HIERARCHY-DEPTH quota of this service: how deep one of its hierarchy trees may run.
///
/// Every member of such a row but the tree it measures is the same across the class — the
/// `QuotaName` names the tree whose depth is counted and the `Description` is the class's
/// own sentence with that same tree named in it — so one constructor fills them and two rows
/// of the class cannot word the same fact two ways.
///
/// SOURCE: the recorded default-quota listing of this service code, whose depth rows are
/// published under exactly that name and carry exactly this sentence around their own tree
/// (the component-type hierarchy and the entity hierarchy alike).
fn hierarchy_depth(code: &str, tree: &str, levels: f64) -> QuotaRow {
    quota(format!("Depth of {tree} hierarchy"), levels)
        .code(code)
        .describe(&format!("The maximum depth of the {tree} hierarchy tree."))
}

/// One COUNTED plane of this service: what one of its containers may hold.
///
/// Every member of such a row but the counted resource and the container is the same across
/// the class — the `QuotaName` names the resource and the container it is counted in, and
/// the `Description` is the class's own sentence around those two — so one constructor fills
/// them and two rows of the class cannot word the same fact two ways.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// entity plane of one workspace under exactly that name and sentence. The sentence AWS
/// publishes under the OTHER codes of this class is not among the data available here, so
/// those rows carry the wording of the class around their own resource and container: a
/// choice of this catalog rather than a published fact, replaced the moment a row's own
/// sentence can be sourced.
fn allowed_per_container(code: &str, counted: &str, container: &str, limit: f64) -> QuotaRow {
    quota(
        format!("{} per {container}", capitalised(counted)),
        limit,
    )
    .code(code)
    .describe(&allowed_per_container_description(counted, container))
}

/// The sentence of that class: what one container may hold, with the resource counted and
/// the container named in it.
///
/// It sits beside [`allowed_per_container`] rather than inside it so the sentence has ONE
/// construction for the class however a row's name is worded.
fn allowed_per_container_description(counted: &str, container: &str) -> String {
    format!("The maximum number of {counted} allowed per {container}.")
}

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
/// The recorded listing states the quota three further codes name — the resources one
/// TwinMaker export job (`L-43909161`) and one SiteWise export job (`L-2064CF20`) may carry,
/// and the TAGS of one resource (`L-6A666826`) — each at the limit it publishes for it, so
/// each is published below under its own code; it also states the sentence published under
/// three of the codes below, which this catalog had worded in its own voice.
///
/// It states four more: the SCENES of one workspace (`L-8E0F7923`), the resources one
/// TwinMaker IMPORT job may carry (`L-8537DB8F`), the PROPERTIES of one component type or
/// component (`L-D8DF6F6C`) — each at the limit it publishes for that code — and the COMPONENT
/// TYPES of a component type's composition tree (`L-62EFDD1A`), at the limit it publishes for
/// it, so those rows are published below too, each with the sentence that listing states
/// under its own code. It states one further plane, published below under its own code: the
/// metadata transfer jobs one account may have IN QUEUE (`L-F123ACD6`), at the limit it
/// publishes for it.
///
/// This service states a SIZE's unit in the sentence rather than in `Unit`, which is what
/// the recorded sentence of its import-file row does, so such a row is published counted.
pub(in crate::state) fn iottwinmaker_quotas() -> Vec<QuotaRow> {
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
        // How deep the ENTITY tree of a workspace may run.
        hierarchy_depth("L-019A0AE4", "entity", 30.0),
        // The SIZE a metadata transfer job's import file may reach, whose sentence states
        // the megabytes the limit is counted in.
        quota("Size of the metadata transfer job import file", 100.0)
            .code("L-09F67DF4")
            .describe("The maximum size of the imported file (in MB)."),
        // The WORKSPACE plane of the account in a Region.
        quota("Workspaces in this account in the current Region", 15.0)
            .code("L-3BCB51AD")
            .describe(
                "The maximum number of workspaces in this account in the current Region.",
            ),
        // The resources ONE SiteWise import job may carry, with the sentence the recorded
        // listing states under this code: this service words the per-job resource planes as
        // the resources of one job rather than as resources ALLOWED per job, which is the
        // voice the three export/import job rows below carry too.
        quota("Number of SiteWise import resources per job", 5_000.0)
            .code("L-56552C16")
            .describe(&job_resources_description("SiteWise import resources")),
        // How deep the COMPOSITION tree of a component type may run — a tree this service
        // names after the composition rather than after the hierarchy, and words with the
        // article its own recorded sentence carries rather than the one the hierarchy class
        // takes.
        quota("Component type composition tree depth", 5.0)
            .code("L-6B0BA854")
            .describe("The maximum depth of a component type composition tree."),
        // The entity, component-type and component planes of one container.
        allowed_per_container("L-ADB4D9B9", "entities", "workspace", 50_000.0),
        // How deep the COMPONENT TYPE tree of a workspace may run.
        hierarchy_depth("L-C511254B", "component type", 10.0),
        // The component-type and component planes of one container, each with the sentence
        // the recorded listing states under its own code: the component types are counted as
        // the UNIQUE ones a workspace holds, and the components as the ones that may be
        // DEFINED ON one entity, so neither carries the counted class's "allowed per" wording.
        allowed_per_container("L-E97A4C92", "component types", "workspace", 1_000.0).describe(
            "The maximum number of unique component types per workspace.",
        ),
        allowed_per_container("L-FE672086", "components", "entity", 30.0)
            .describe("The maximum number of components that can be defined on one entity."),
        // The three further planes the recorded listing binds to codes of this service: the
        // resources ONE TwinMaker export job and ONE SiteWise export job may carry, beside
        // the import job published under `L-56552C16` above, and the TAGS of one resource.
        // Each is published under the code and at the limit that listing states for it. Their
        // sentences are not among the data available here, so the two job planes carry the
        // voice this service's SOURCED job row is published in ([`job_resources_description`])
        // and the tag plane the counted class's own wording around its resource and
        // container; each is replaced the moment the row's own sentence can be sourced.
        quota("Number of TwinMaker export resources per job", 100_000.0)
            .code("L-43909161")
            .describe(&job_resources_description("TwinMaker export resources")),
        quota("Number of SiteWise export resources per job", 5_000.0)
            .code("L-2064CF20")
            .describe(&job_resources_description("SiteWise export resources")),
        // The TAG plane of one resource, which this service publishes as a hard limit of the
        // service rather than an allowance an account may ask to have raised. Its SENTENCE is
        // the one the recorded listing states under the code, which words the plane as the
        // tags of any resource that HAS AN ARN and names the resources that do, so it is cited
        // rather than taken from the counted class.
        allowed_per_container("L-6A666826", "tags", "resource", 50.0)
            .fixed()
            .describe(
                "The maximum number of tags that can be placed on any resource with an ARN \
                 (like workspace, entity, component type, etc.).",
            ),
        // Three further planes the recorded listing binds to codes of this service, each
        // published under its own code at the limit that listing states for it: the SCENES of
        // one workspace, the resources ONE TwinMaker IMPORT job may carry — the import half of
        // the pair whose export half is published under `L-43909161` above, so it carries that
        // class's sentence — and the PROPERTIES one component type or component may declare.
        // The scene and property planes carry the sentence that listing states under their own
        // codes: the scenes are counted as the ones WITHIN a workspace, and the properties as
        // the ones that may be DEFINED ON a component type or ADDED TO any given component
        // instance, so neither takes the counted class's "allowed per" wording.
        allowed_per_container("L-8E0F7923", "scenes", "workspace", 100.0)
            .describe("The maximum number of scenes within a workspace."),
        quota("Number of TwinMaker import resources per job", 100_000.0)
            .code("L-8537DB8F")
            .describe(&job_resources_description("TwinMaker import resources")),
        allowed_per_container(
            "L-D8DF6F6C",
            "properties",
            "component type or component",
            800.0,
        )
        .describe(
            "The maximum number of properties that can be defined on a component type or \
             added to any given component instance.",
        ),
        // The COMPONENT TYPES one component type's composition tree may hold, published under
        // the code the recorded listing binds that plane to: the plane beside the
        // composition-tree DEPTH published under `L-6B0BA854` above, at the limit and with the
        // sentence that listing states under this code — which counts the component types IN
        // the tree rather than measuring the tree itself.
        quota("Component type composition tree size", 50.0)
            .code("L-62EFDD1A")
            .describe(
                "The maximum number of component types in a component type composition tree.",
            ),
        // The metadata transfer jobs one account may have IN QUEUE, published under the code
        // and at the limit the recorded listing states for it — a count of the jobs waiting
        // rather than of what one job carries, so it takes neither the job-resource class's
        // voice nor a window or metric. Its SENTENCE is not among the data available here, so
        // it carries the counted form around the plane its own name states, replaced the
        // moment the row's own can be sourced.
        quota("Number of metadata transfer jobs in queue", 10.0)
            .code("L-F123ACD6")
            .describe(&format!(
                "{}.",
                maximum_number_phrase("metadata transfer jobs in queue")
            )),
    ]
}

/// The sentence this service publishes for the resources of ONE metadata transfer job: the
/// counted resources per job, with no "allowed" in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the SiteWise
/// import plane of a job as exactly this sentence around its own resources. It is the wording
/// of the whole job-resource class — the import job and the two export jobs alike — so one
/// constructor fills it and two rows of the class cannot word the same fact two ways.
fn job_resources_description(counted: &str) -> String {
    format!("The maximum number of {counted} per job.")
}
