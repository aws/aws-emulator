// SPDX-License-Identifier: CC0-1.0

//! `GetProfileInput`: the request `GetProfile` reads one version of a profile with
//! (`GET /profiles/{ProfileArn}?ProfileVersion=…`).
//!
//! It is declared here rather than beside the other modelled shapes because the version
//! AWS puts a profile at is a dotted `<major>.<minor>.<patch>` string
//! ([`crate::state::INITIAL_PROFILE_VERSION`]), which the upstream snapshot's
//! `ProfileVersion` `@pattern("^[A-Za-z0-9-]+$")` cannot carry — so a request asking for
//! the very version the service just answered a create with would be refused at the
//! boundary before this operation ran, and no caller could read a profile at a version at
//! all. The snapshot is kept exactly as the model update wrote it (see
//! `smithy-model/LOCAL-ADDITIONS.md`), so the request shape is generated, like every other
//! modelled shape, from the small overlay `smithy-model/local-additions.json`: it restates
//! the two members the snapshot declares with their own bindings — `ProfileArn` as the
//! `@required` `@httpLabel`, `ProfileVersion` as the `@httpQuery` member — and targets a
//! `ProfileVersion` carrying the published `@length(1, 32)` without that pattern. Nothing
//! about the wire is hand-written.
//!
//! `types/mod.rs` re-exports this `GetProfileInput` EXPLICITLY, for the reason
//! [`super::workload_projection_types`] gives for its own shape.
//!
//! `tests/all/profile_listing_scope.rs` pins that the version a create answers resolves
//! through this read, `tests/all/profile_lifecycle.rs` that the same holds for the version
//! the create of each row answered, and `tests/all/profile_revisions.rs` that the version a
//! revision moves the profile to resolves while the one it moved off does not.
#![allow(unused_imports)]

// The overlay model is read at compile time by the macro below.
use super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

#[smithy_macros::smithy(shape = "com.amazonaws.wellarchitected#GetProfileInput")]
#[derive(Debug, Clone, Default)]
pub struct GetProfileInput {
    pub profile_arn: String,
    pub profile_version: Option<String>,
}
