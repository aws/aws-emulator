// SPDX-License-Identifier: CC0-1.0

//! How a configuration bundle's component configuration documents are STORED.
//!
//! `ComponentConfiguration$configuration` is "the configuration values as a
//! flexible JSON document" (`smithy_query doc shape=ComponentConfiguration
//! member=configuration`), targeting the Smithy `document` type. A document
//! carries the caller's own JSON value tree: its structure AND the type of every
//! leaf — a number stays a JSON number, a boolean stays a JSON literal, a string
//! stays a string — because the document type defines no conversion between
//! them. So a write stores the document it was handed verbatim, and every read
//! reports it unchanged: the bundle is a store of the caller's configuration, not
//! a renderer of it.
//!
//! The one thing a write does normalise is the ORDER of the component map
//! ([`stored_components`]): the request's map arrives unordered, and the store
//! keeps it as a `BTreeMap` so repeated reads of one version report its
//! components in one order. The documents inside it are moved, never walked, so
//! no caller-chosen nesting drives recursion here.
//!
//! Whether a write may leave the components out at all is here too
//! ([`components_required`]): a commit IS its components, so the operation that
//! commits a version requires the member and states that in one sentence.

use std::collections::BTreeMap;

use crate::ops::types::{ComponentConfiguration, ValidationException};

use super::VALIDATION_REASON_FIELD_VALIDATION_FAILED;

/// The modelled validation error for a commit that carries no `components` at all
/// ("components field is required for UpdateConfigurationBundle").
///
/// `UpdateConfigurationBundle` "creates a new version of the bundle", and the
/// components are what a version IS: the model leaves the member optional on the
/// request, but the service requires it on every commit, so a body omitting it is
/// refused before anything the path names is resolved — a caller who left the
/// member out is told about the member, not about the bundle. The sentence is
/// entirely fixed: it names the member as the request spells it and the operation
/// that requires it, and quotes nothing the caller sent. The model states no
/// message text, so the wording is the recorded one.
pub fn components_required(operation: &str) -> ValidationException {
    ValidationException {
        message: format!("{COMPONENTS_MEMBER} field is required for {operation}"),
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: None,
    }
}

/// `components` as the request spells the member
/// (`smithy_query operation=UpdateConfigurationBundle`).
const COMPONENTS_MEMBER: &str = "components";

/// The components a write of a bundle stores, from the map the request carried:
/// the caller's component identifiers as the keys the store orders its map by,
/// each configuration document exactly as it arrived.
pub fn stored_components(
    submitted: impl IntoIterator<Item = (String, ComponentConfiguration)>,
) -> BTreeMap<String, ComponentConfiguration> {
    submitted.into_iter().collect()
}
