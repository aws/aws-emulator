// SPDX-License-Identifier: CC0-1.0

//! `ClusterDbRevision`: the database revision a cluster RUNS, as
//! `DescribeClusterDbRevisions` reports it.
//!
//! It is declared here rather than beside the operation's other shapes because
//! Amazon Redshift answers with a member the published model snapshot does not
//! declare, and that snapshot is kept as shipped (see
//! `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `CurrentDatabasePatchRevision` — the patch revision of the engine build the
//!   cluster is on, reported beside the `CurrentDatabaseRevision` the snapshot
//!   does declare, so a client comparing a cluster's patch level against a
//!   target revision has a patch number to compare.
//!
//! So the type is generated, like every other modelled shape, from a model file —
//! the small overlay `smithy-model/local-additions.json`, which restates the
//! members the snapshot declares, with their own targets so the list's item
//! element name and every scalar's type are captured exactly as the snapshot
//! spells them, and adds the one. Nothing about the wire is hand-written: the
//! member names, the shape id and the traits all come from that file.
//!
//! The values are derived from the cluster's own stored record by
//! [`crate::state::cluster_db_revision`], the one rule every path that reports a
//! revision runs.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`], for the reason stated there — `types/mod.rs`
//! carries `@generated` and a model update rewrites it with only the modules the
//! generator rendered.
#![allow(unused_imports)]

// The shape this one's member targets — `RevisionTarget` — is the MODELLED one,
// rendered from the snapshot beside the other generated types, so this shape's
// members read and write exactly the types every other shape of this crate
// does.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

#[smithy_macros::smithy(shape = "com.amazonaws.redshift#ClusterDbRevision")]
#[derive(Debug, Clone, Default)]
pub struct ClusterDbRevision {
    pub cluster_identifier: Option<String>,
    pub current_database_revision: Option<String>,
    pub current_database_patch_revision: Option<String>,
    pub database_revision_release_date: Option<::aws_smithy_types::DateTime>,
    pub revision_targets: Option<Vec<RevisionTarget>>,
}
