// SPDX-License-Identifier: CC0-1.0

//! AWS IoT Things Graph's published default-quota catalog.

use super::*;

/// One per-API TPS quota of this service: the transactions per second one API operation
/// serves.
///
/// Every member of such a row but the operation's own name is the same across the class —
/// counted with the `None` unit, published as adjustable, published over the one-second
/// window, limited to the transactions this service publishes for every one of its
/// operations, and described by the terse sentence that IS the quota's own name — so one
/// constructor fills them and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes one such
/// row per API operation under exactly that name, window, limit and sentence. The sentence
/// of this class is not the sentence other services word a rate with
/// ([`request_rate_description`], [`api_rate_description`]): this service publishes the TPS
/// phrase itself, with no closing stop.
fn tps_limit(code: &str, api_name: &str) -> QuotaRow {
    let name = format!("TPS limit for {api_name}");
    quota(name.clone(), API_TPS)
        .code(code)
        .period(1, "SECOND")
        .describe(&name)
}

/// AWS IoT Things Graph's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `iotthingsgraph` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code iotthingsgraph`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit, the window it publishes
/// and the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This service
/// publishes one TPS row per API operation beside its namespace planes, and the code is the
/// only thing that says which operation a row is for, so the rows whose code no source
/// available here names are left to the default-quota-set gap rather than bound to an
/// operation guessed at here.
pub(in crate::state) fn iotthingsgraph_quotas() -> Vec<QuotaRow> {
    vec![
        // The ENTITY plane of one namespace: a count of what the namespace holds, worded
        // the way this service words it — the total allowed, with no closing stop.
        quota("Total entities in a namespace", 500.0)
            .code("L-1241A2A2")
            .describe("Total number of entities allowed in a namespace"),
        // The transactions per second each API operation whose code a source available here
        // names serves, published over the one-second window the recorded listing states
        // for the class.
        tps_limit("L-19877104", "SearchFlowExecutions"),
        tps_limit("L-5403F04A", "GetUploadStatus"),
        tps_limit("L-563B2C2B", "CreateFlowTemplate"),
        tps_limit("L-74BF2A1A", "GetNamespaceDeletionStatus"),
        tps_limit("L-972FA3D1", "UpdateSystemTemplate"),
        tps_limit("L-A6120C65", "UndeploySystemInstance"),
        tps_limit("L-A7E96D49", "SearchSystemInstance"),
        tps_limit("L-B8ACA268", "AssociateEntityToThing"),
        tps_limit("L-E286E5D0", "GetSystemInstance"),
        // Four more operations of the same TPS class, each published under the code a source
        // available here names its operation for: the mapping-path listing, the
        // configuration deployment, the flow-template search and the system-instance
        // deletion.
        tps_limit("L-9FF7971D", "ListMappingPaths"),
        tps_limit("L-833ED17B", "DeployConfigurationToTarget"),
        tps_limit("L-E935AE5C", "SearchFlowTemplates"),
        tps_limit("L-2AA3EB03", "DeleteSystemInstance"),
        // Five more operations of the same class, each published under the code a source
        // available here names its operation for: the namespace read and the namespace
        // delete, the entity read and the entity upload, and the system-template search.
        tps_limit("L-0B5ED49C", "SearchSystemTemplates"),
        tps_limit("L-6C64452B", "DeleteNamespace"),
        tps_limit("L-A7AA5340", "UploadEntityDefinitions"),
        tps_limit("L-E59F5B29", "DescribeNamespace"),
        tps_limit("L-FA04A690", "GetEntities"),
        // The SIZE one upload request may carry, which this service publishes measured in
        // megabytes rather than counted, at the limit, as the HARD limit and with the
        // sentence a source available here states for its code: `Adjustable` is the member a
        // client decides whether an increase can be asked for at all by, so the row publishes
        // it as that source states it rather than as the adjustable the TPS class is.
        quota("Upload request size", 1.0)
            .code("L-EB21B17C")
            .unit("Megabytes")
            .fixed()
            .describe("Size of a single entity upload request"),
    ]
}

/// The transactions per second one API operation of this service serves.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes this
/// same figure for every per-API TPS row it states one for, so it is the limit the CLASS is
/// published at rather than one row's own.
const API_TPS: f64 = 10.0;
