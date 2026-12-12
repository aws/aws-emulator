// SPDX-License-Identifier: CC0-1.0

//! The order DMS states an enum's value set in when it refuses a value outside it.
//!
//! A constraint clause about an enum member states WHICH values the enum admits
//! (`Member must satisfy enum value set: [<values>]`). The values are the model's, but the
//! ORDER they are listed in is the service's own: it is neither the order the model
//! declares them in nor a sort of them, so it cannot be derived from the model and is
//! carried here, one row per enum DMS publishes an order for.
//!
//! The rows are DATA and nothing else: matching a refused member's value set against them,
//! and re-stating the clause, is the workspace's shared reading of such a table
//! (`::service_common::validation_message::in_stated_enum_order` over
//! [`::service_common::validation_message::StatedEnumValueSets`]), which this service's
//! refusal wording reaches ([`super::refusals`]). A row holds the values as the MODEL
//! declares them beside the values as DMS STATES them, matched as sets, so every member
//! targeting one enum — of any operation, at any depth — states that enum's set in the one
//! order. An enum this service publishes no order for is stated in the order it was
//! presented in, which is the only order the emulator has a source for.

use ::service_common::validation_message::StatedEnumValueSets;

/// `OriginTypeValue` as the model declares it
/// (`smithy_query(query="shape",shape="OriginTypeValue")` -> `["SOURCE", "TARGET"]`), which
/// is the set `crate::ops::types::ORIGIN_TYPE_VALUE_VALUES` holds.
const ORIGIN_TYPE_VALUE_DECLARED: [&str; 2] = ["SOURCE", "TARGET"];

/// The order DMS states `OriginTypeValue`'s value set in: neither the declaration order
/// above nor a sort of the values, but the order DMS's own refusal of an `Origin` outside
/// the set lists them in.
const ORIGIN_TYPE_VALUE_STATED: [&str; 2] = ["TARGET", "SOURCE"];

/// `AssessmentReportType` as the model declares it
/// (`smithy_query(query="shape",shape="AssessmentReportType")` -> `["pdf", "csv"]`), the
/// enum `AssessmentReportTypesList`'s elements target.
const ASSESSMENT_REPORT_TYPE_DECLARED: [&str; 2] = ["pdf", "csv"];

/// The order DMS states `AssessmentReportType`'s value set in, which is the order its own
/// refusal of an `AssessmentReportTypes` element outside the set lists them in rather than
/// the declaration order above.
const ASSESSMENT_REPORT_TYPE_STATED: [&str; 2] = ["csv", "pdf"];

/// Every enum value set this service publishes an order for.
///
/// One row per enum whose stated order is known to differ from the order it reaches a
/// clause in; a value set absent from this table is stated as presented, because this
/// service has shown no other order for it.
pub(crate) const STATED_ENUM_VALUE_SETS: &StatedEnumValueSets<'static> = &[
    (&ORIGIN_TYPE_VALUE_DECLARED, &ORIGIN_TYPE_VALUE_STATED),
    (
        &ASSESSMENT_REPORT_TYPE_DECLARED,
        &ASSESSMENT_REPORT_TYPE_STATED,
    ),
];
