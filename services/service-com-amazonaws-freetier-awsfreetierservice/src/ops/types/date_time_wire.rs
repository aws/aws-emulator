// SPDX-License-Identifier: CC0-1.0

//! WHY the shapes beside this module need a correction for a TIMESTAMP, and where that
//! correction itself lives.
//!
//! RULE: a structure member whose model declares `@timestampFormat("date-time")` is
//! written to, and read from, the JSON wire as an RFC 3339 / ISO 8601 date-time STRING
//! naming the instant, never as the epoch-seconds NUMBER the `awsJson` protocols default
//! to.
//!
//! WHY A CORRECTION IS NEEDED AT ALL. The JSON codec resolves a timestamp's wire form from
//! the MEMBER schema alone (`vendor/smithy-schema-server/src/json.rs`'s `write_timestamp`
//! and `read_timestamp` read `Schema::timestamp_format()`) and falls back to the protocol
//! default when that schema reports no format. The schemas `#[smithy_macros::smithy(shape
//! = ...)]` builds from a model carry no member-level format at all (grep
//! `vendor/smithy-macros`: it emits no `with_timestamp_format`), so a declared `date-time`
//! member went out as a bare number — a JSON type no generated client of the modelled API
//! can read for that member.
//!
//! WHICH MEMBERS OF THIS MODEL ARE IN THE CLASS. Every `Timestamp` member of this service
//! declares `date-time`, and none declares another form:
//! `smithy_query(query="operation",operation="GetAccountPlanState")` reports
//! `"timestampFormat": "date-time"` on `accountPlanExpirationDate`, and
//! `smithy_query(query="operation",operation="GetAccountActivity")` the same on
//! `expiresAt`, `startedAt` and `completedAt`; no other operation of this service reports
//! a timestamp, and no INPUT shape or error shape of it carries one. That is the condition
//! for the whole-service correction below, and
//! `tests/all/date_time_wire_form.rs` re-derives it from the model file so a member added
//! in another form fails a test instead of being answered in the wrong one.
//!
//! WHERE IT LIVES: [`::service_common::date_time_json`], the tree's one reading of this
//! rule — the same module every other service of this class takes it from, so two services
//! cannot answer one instant differently. This service's own choice is only the
//! constructor re-exported below, taken at `crate::service::EmulatedService`'s
//! `override_protocol`: the structures in the sibling modules therefore keep the derived
//! schema and the derived codec, and no member list is maintained by hand here.

/// The `awsJson` codec this service answers in, with each format-less timestamp member
/// written and read in the `date-time` form the model declares. Which version of that
/// codec is wrapped is the constructor's choice, and this service's is `awsJson1_1` — the
/// media type every recorded response of it announces (see `crate::service`'s header).
/// See this module's own documentation for why this service takes the correction, and
/// `crate::service::EmulatedService::new` for where.
pub use ::service_common::date_time_json::DateTimeAwsJson;
