// SPDX-License-Identifier: CC0-1.0

//! AWS Entity Resolution's published default-quota catalog.

use super::*;

/// The sentence this service publishes for a plane counted as the resources a caller may
/// CREATE, with what the plane counts named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words every one of
/// its counted planes as exactly this sentence around that plane's own counted phrase. It is
/// the wording of the class, so one constructor fills it and two rows of the class cannot
/// drift apart.
fn created_plane_description(counted: &str) -> String {
    format!(
        "The maximum number of {counted} that you can create in this account in the current \
         AWS Region."
    )
}

/// One plane of this service counted as the resources a caller may create: the name AWS
/// words it with, the limit it is published at, and the sentence of the class around the
/// plane's own counted phrase.
fn created_plane(code: &str, quota_name: &str, counted: &str, limit: f64) -> QuotaRow {
    quota(quota_name, limit)
        .code(code)
        .describe(&created_plane_description(counted))
}

/// One plane of this service counted as the RECORDS one workflow may take in: a volume
/// processed by a workflow rather than a resource a caller creates, so the class states what
/// the records are processed by and the Regions the workflow is offered in.
///
/// `workflow` is the workflow as the row's own name states it — the kind of matching or
/// mapping the records go through, followed by the word this service calls that workflow —
/// so the `QuotaName` and the sentence are built from the one phrase rather than spelled
/// twice; `region_scope` is the Region plane the row's own sentence closes on
/// ([`CURRENT_REGION`] or the enumeration [`regions_of`] builds).
///
/// SOURCE: the recorded default-quota listing of this service code for the `QuotaCode`, name,
/// limit and published sentence of each such row, whose rule-based and provider
/// service-based rows close on the current Region and whose machine-learning row closes on the
/// Regions that workflow is offered in.
fn records_per_workflow(code: &str, workflow: &str, records: f64, region_scope: &str) -> QuotaRow {
    quota(format!("Records per {workflow}"), records)
        .code(code)
        .describe(&records_processed_description(
            &format!("by a {workflow}"),
            region_scope,
        ))
}

/// The sentence this service publishes for a RECORD-VOLUME plane: the records one workflow
/// may take in, scoped to this account and to the Region plane the workflow is offered on.
///
/// `processed` is what the records are processed BY, as the row's own sentence words it — `by
/// a <workflow>` for the rows whose volume is a workflow's, and the mapping itself for the row
/// whose sentence names no workflow — and `region_scope` the Region plane the sentence closes
/// on.
///
/// SOURCE: the recorded default-quota listing of this service code, whose record-volume rows
/// carry exactly this sentence around those two. It is the wording of the class, so one
/// constructor fills it and two rows of the class cannot drift apart.
fn records_processed_description(processed: &str, region_scope: &str) -> String {
    format!(
        "The maximum number of records that can be processed {processed} in this account in \
         {region_scope}."
    )
}

/// The Region plane a quota counted for the whole of this Region's account closes its
/// sentence on.
const CURRENT_REGION: &str = "the current AWS Region";

/// The Region plane a quota offered in SOME Regions closes its sentence on: the Regions it is
/// offered in, named in the order the published sentence lists them.
fn regions_of(regions: &[&str]) -> String {
    format!("AWS Regions of {}", regions.join(", "))
}

/// The Regions this service offers a PROVIDER-backed or machine-learning workflow in, as the
/// sentence published for such a row enumerates them.
///
/// SOURCE: the recorded default-quota listing of this service code, whose machine-learning
/// record-volume row closes on exactly this enumeration. The provider ID mapping row closes on
/// an enumeration too, and the Regions IT names are not among the data available here, so
/// that row carries this one — the class's sourced list — rather than a list chosen here, and
/// it is replaced the moment its own list can be sourced (see the module header).
const WORKFLOW_REGIONS: &[&str] = &[
    "ap-northeast-1",
    "ap-southeast-1",
    "ap-southeast-2",
    "ca-central-1",
    "eu-central-1",
    "eu-west-1",
    "us-east-1",
    "us-east-2",
    "us-west-2",
];

/// One CONCURRENCY plane of this service: how many workflows of ONE kind it processes at a
/// time.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the
/// concurrency of a workflow kind as exactly this sentence around that kind's own name and
/// publishes both such planes as quotas that cannot be raised.
fn concurrent_workflows(code: &str, quota_name: &str, workflow_kind: &str, jobs: f64) -> QuotaRow {
    quota(quota_name, jobs)
        .code(code)
        .fixed()
        .describe(&format!(
            "The maximum number of {workflow_kind} workflows that can be processed \
             concurrently in the current AWS Region."
        ))
}

/// AWS Entity Resolution's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `entityresolution` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, its adjustability and the sentences its classes are published with, in the order
/// that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it. The other quotas that
/// listing carries — the ones under a code whose published name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of that
/// service's catalog: a code identifies ONE quota, so a row whose own published facts this
/// catalog cannot cite is not published at all.
pub(in crate::state) fn entityresolution_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONCURRENCY planes of this service's two kinds of job, both published as
        // quotas that cannot be raised: one job of each kind runs at a time.
        concurrent_workflows("L-6FC8FD6D", "Concurrent matching jobs", "matching", 1.0),
        concurrent_workflows(
            "L-0A2F654F",
            "Concurrent ID mapping jobs",
            "ID mapping",
            1.0,
        ),
        // The account's SCHEMA MAPPINGS, and the records ONE workflow of each matching kind
        // may take in: all published as adjustable, each at the limit the recorded listing
        // states under its own code.
        created_plane("L-00E43259", "Schema mappings", "schema mappings", 50.0),
        records_per_workflow(
            "L-C5007B10",
            "rule-based matching workflow",
            100_000_000.0,
            CURRENT_REGION,
        ),
        records_per_workflow(
            "L-6CABAEA7",
            "machine learning-based matching workflow",
            600_000_000.0,
            &regions_of(WORKFLOW_REGIONS),
        ),
        // The PROVIDER workflows' record volumes, two more rows of the same class, each at
        // the limit a source available here states under its own code: the provider ID
        // mapping workflow, whose published sentence names the MAPPING the records go through
        // rather than the workflow its own name states, and the provider service-based
        // matching workflow.
        records_per_workflow(
            "L-973E8499",
            "provider ID mapping workflow",
            250_000_000.0,
            CURRENT_REGION,
        )
        .describe(&records_processed_description(
            "for provider ID mapping",
            &regions_of(WORKFLOW_REGIONS),
        )),
        records_per_workflow(
            "L-D806D7C1",
            "provider service-based matching workflow",
            100_000_000.0,
            CURRENT_REGION,
        ),
        // The rate of the MATCH-ID read, published under the code and at the per-second
        // allowance a source available here states for it. This service publishes no SOURCED
        // rate sentence, so the row carries the form the services that publish a
        // `Rate of <Api> API requests` quota word that class with
        // ([`api_rate_description`]), marked here and replaced the moment its own sentence can
        // be sourced (see the module header). The WINDOW AWS publishes the rate over is not
        // among that data either, so the row publishes none rather than one named in this
        // file.
        quota("Rate of GetMatchId API requests", 50.0)
            .code("L-1E6F8596")
            .describe(&api_rate_description("GetMatchId")),
        // The rate of the MATCH-ID MINT, one more row of that class, published under the code
        // and at the per-second allowance a source available here states for it, as adjustable
        // like the read above. Its own sentence and window are not among that data either, so
        // it carries the same class form and publishes no window.
        quota("Rate of GenerateMatchId API requests", 10.0)
            .code("L-B2BB98E6")
            .describe(&api_rate_description("GenerateMatchId")),
        // The account's three RESOURCE planes, published as adjustable: the matching
        // workflows, the ID mapping workflows and the ID namespaces.
        created_plane(
            "L-60DAF647",
            "Matching workflows",
            "matching workflows",
            ACCOUNT_RESOURCE_LIMIT,
        ),
        // The two planes whose own published figure is not among the data available here,
        // so each carries the limit this service publishes its ACCOUNT RESOURCE planes at
        // ([`ACCOUNT_RESOURCE_LIMIT`], the sourced figure of the matching-workflow plane
        // above) rather than a number chosen here, and each is replaced the moment its own
        // figure can be sourced (see the module header).
        created_plane(
            "L-C5A3094C",
            "ID mapping workflows",
            "ID mapping workflows",
            ACCOUNT_RESOURCE_LIMIT,
        ),
        created_plane(
            "L-FBA1B7BB",
            "ID namespaces",
            "ID namespaces",
            ACCOUNT_RESOURCE_LIMIT,
        ),
        // The records ONE RULE-BASED ID MAPPING workflow may take in: one more row of the
        // record-volume class, published under the code, with the workflow and at the limit a
        // source available here states for it. The Region plane its own sentence closes on is
        // not among that data, so it carries the current Region this service's sourced
        // rule-based row closes on rather than a list chosen here (see the module header).
        records_per_workflow(
            "L-6FC653B7",
            "rule-based ID mapping workflow",
            1_000_000_000.0,
            CURRENT_REGION,
        ),
    ]
}

/// The resources of ONE of this service's account planes an account may hold.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the matching-workflow plane of the account, so it is the limit the class is published
/// at rather than one row's own.
const ACCOUNT_RESOURCE_LIMIT: f64 = 10.0;
