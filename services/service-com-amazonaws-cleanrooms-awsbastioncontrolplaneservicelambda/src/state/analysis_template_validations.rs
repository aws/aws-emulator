// SPDX-License-Identifier: CC0-1.0

//! The VALIDATION an analysis template reports: the differential-privacy check Clean
//! Rooms performs on the analysis a template holds.
//!
//! `AnalysisTemplate$validations` is "information about the validations performed on the
//! analysis template", and the model states what that check is and when it runs: "Clean
//! Rooms Differential Privacy uses a general-purpose query structure to support complex
//! SQL queries and validates whether an analysis template fits that general-purpose query
//! structure. Validation is performed when analysis templates are created and fetched.
//! Because analysis templates are immutable by design, we recommend that you create
//! analysis templates after you associate the configured tables with their analysis rule
//! to your collaboration" (shape `AnalysisTemplateValidationStatusDetail`).
//!
//! Two things follow, and both are what this module implements:
//!
//! * the validation is DERIVED, never stored: it is performed on every read of a
//!   template, so it is computed here from the stored template and the state of the
//!   collaboration it belongs to rather than frozen at create time. A read computes it
//!   and writes nothing, so a later caller sees exactly what this one saw;
//! * what it needs is the template's ANALYSIS — the query text whose structure is
//!   checked, and the configured table that query names in the collaboration. A template
//!   that provides neither cannot be checked at all, which is the UNABLE_TO_VALIDATE
//!   status and the reason that names the missing half ("the reasons for the validation
//!   results").
//!
//! Every analysis-template projection runs through [`CleanRoomsState::analysis_template_view`]
//! (membership-scoped), [`CleanRoomsState::created_analysis_template_view`] (the create's own
//! answer) or [`CleanRoomsState::collaboration_analysis_template_view`]
//! (collaboration-scoped), so one template reports the same check and the same status
//! whichever way it is addressed. The one thing that is not the same is the WORDING of the
//! reason an analysis that is not a text-based SQL query earns: Clean Rooms states it of the
//! analysis the create was handed in the create's answer, and of the stored template's format
//! on a later read ([`ValidationStatedBy`]).

use super::*;

use crate::ops::types::{
    AnalysisTemplateValidationStatusDetail, AnalysisTemplateValidationStatusReason,
};

/// The one `AnalysisTemplateValidationType` the model declares
/// (`smithy_query(query="shape",shape="AnalysisTemplateValidationType")`): the validation
/// a template reports is the differential-privacy one, so every entry carries this type.
pub const ANALYSIS_TEMPLATE_VALIDATION_TYPE_DIFFERENTIAL_PRIVACY: &str = "DIFFERENTIAL_PRIVACY";

/// `AnalysisTemplateValidationStatus` values (model shape
/// `AnalysisTemplateValidationStatus`: VALID | INVALID | UNABLE_TO_VALIDATE). VALID is
/// reported once the check ran on the template's analysis.
pub const ANALYSIS_TEMPLATE_VALIDATION_STATUS_VALID: &str = "VALID";
/// See [`ANALYSIS_TEMPLATE_VALIDATION_STATUS_VALID`]. UNABLE_TO_VALIDATE is reported when
/// the check could not be performed at all, with the reason saying what it was missing.
pub const ANALYSIS_TEMPLATE_VALIDATION_STATUS_UNABLE_TO_VALIDATE: &str = "UNABLE_TO_VALIDATE";

/// The reason a template whose analysis names no relation of its collaboration reports:
/// the check is performed against a configured table of the collaboration, so without one
/// there is nothing to check the analysis against.
///
/// The fixed text is AWS's wording for this validation result; it carries no variable
/// part, and both callers state it the same way.
pub const ANALYSIS_TEMPLATE_VALIDATION_CONFIGURED_TABLE_REQUIRED_MESSAGE: &str =
    "A configured table name is required.";

/// The reason an analysis that is not a text-based SQL query earns from the check, as the
/// CREATE that was handed that analysis words it: the check reads a QUERY, so an analysis
/// given as artifacts — or as a program rather than a query — provides no query text for it
/// to read, and only a text-based source can be checked against differential-privacy tables.
///
/// The fixed text is AWS's wording for this validation result in the create's own answer; it
/// carries no variable part. A later READ of the same template words the same result
/// differently ([`ANALYSIS_TEMPLATE_VALIDATION_UNSUPPORTED_QUERY_FORMAT_MESSAGE`]), which is
/// what [`ValidationStatedBy`] decides.
pub const ANALYSIS_TEMPLATE_VALIDATION_NO_QUERY_TEXT_MESSAGE: &str =
    "The analysis template can't be validated because this analysis template does not \
     provide query text. Tables with differential privacy are only supported in analysis \
     templates using text-based source.";

/// The reason the same analysis earns as a later READ of the stored template words it: the
/// format the analysis is written in is not the SQL a query structure is checked as.
///
/// The fixed text is AWS's wording for this validation result on a read; it carries no
/// variable part.
pub const ANALYSIS_TEMPLATE_VALIDATION_UNSUPPORTED_QUERY_FORMAT_MESSAGE: &str =
    "The query format is unsupported. The query must be written in SQL.";

/// Which call is stating the validation it performed.
///
/// The check and its status are the same for both — it is one template and one analysis — and
/// so is the reason an analysis that names no relation of its collaboration earns
/// ([`ANALYSIS_TEMPLATE_VALIDATION_CONFIGURED_TABLE_REQUIRED_MESSAGE`]). What differs is how
/// the result of an analysis that is NOT a text-based SQL query is worded: the create states
/// it of the analysis it was handed, and a read states it of the stored template's format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationStatedBy {
    /// `CreateAnalysisTemplate`, answering for the analysis it has just been handed.
    TheCreate,
    /// Every later read of the stored template, whichever way it is addressed.
    ARead,
}

impl ValidationStatedBy {
    /// The reason an analysis that is not a text-based SQL query earns, as this caller words
    /// it.
    fn unsupported_query_format(self) -> &'static str {
        match self {
            Self::TheCreate => ANALYSIS_TEMPLATE_VALIDATION_NO_QUERY_TEXT_MESSAGE,
            Self::ARead => ANALYSIS_TEMPLATE_VALIDATION_UNSUPPORTED_QUERY_FORMAT_MESSAGE,
        }
    }
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The modelled `AnalysisTemplate` a membership-scoped READ reports for a stored
    /// template: the stored record with the validation performed on it for this read.
    ///
    /// The ONE membership-scoped projection — every operation that answers an
    /// `AnalysisTemplate` goes through it, so the same template read back and the same
    /// template after a metadata update report one validation. The CREATE projects the same
    /// record through [`Self::created_analysis_template_view`], which states one of the two
    /// reasons in its own words.
    pub fn analysis_template_view(&self, template: &AnalysisTemplate) -> AnalysisTemplate {
        self.analysis_template_view_stated_by(template, ValidationStatedBy::ARead)
    }

    /// [`Self::analysis_template_view`] for the CREATE's own answer.
    pub fn created_analysis_template_view(
        &self,
        template: &AnalysisTemplate,
    ) -> AnalysisTemplate {
        self.analysis_template_view_stated_by(template, ValidationStatedBy::TheCreate)
    }

    /// The membership-scoped projection, with the validation stated by `stated_by`.
    fn analysis_template_view_stated_by(
        &self,
        template: &AnalysisTemplate,
        stated_by: ValidationStatedBy,
    ) -> AnalysisTemplate {
        let mut view = template.clone();
        view.validations = Some(self.analysis_template_validations(template, stated_by));
        view
    }

    /// The validations performed on `template`: the differential-privacy check, as one
    /// `AnalysisTemplateValidationStatusDetail`, stated by `stated_by`.
    ///
    /// Shared by the membership-scoped and the collaboration-scoped projection, because
    /// both report the validation of the SAME template.
    pub fn analysis_template_validations(
        &self,
        template: &AnalysisTemplate,
        stated_by: ValidationStatedBy,
    ) -> Vec<AnalysisTemplateValidationStatusDetail> {
        let missing = self.differential_privacy_validation_blocker(template, stated_by);
        vec![AnalysisTemplateValidationStatusDetail {
            r#type: ANALYSIS_TEMPLATE_VALIDATION_TYPE_DIFFERENTIAL_PRIVACY.to_string(),
            status: match missing {
                Some(_) => ANALYSIS_TEMPLATE_VALIDATION_STATUS_UNABLE_TO_VALIDATE,
                None => ANALYSIS_TEMPLATE_VALIDATION_STATUS_VALID,
            }
            .to_string(),
            // A status with nothing to explain carries no reasons: `reasons` is "the
            // reasons for the validation results", and a check that ran and found nothing
            // to report has none.
            reasons: missing.map(|message| {
                vec![AnalysisTemplateValidationStatusReason {
                    message: message.to_string(),
                }]
            }),
        }]
    }

    /// What the differential-privacy check is missing for `template`, or `None` when it
    /// could be performed on the template's analysis.
    ///
    /// The check reads a QUERY and the configured table that query names in the
    /// collaboration, so it needs both: an analysis given as a query (SQL text, rather
    /// than artifacts in S3 or a PySpark program), and at least one relation of the
    /// template's own collaboration among the ones the analysis reads. The relation set is
    /// the template's stored `schema` — the relations the service read out of the query, or
    /// the ones the caller declared — and a name is a relation of the collaboration exactly
    /// when the collaboration holds a schema under it
    /// ([`CleanRoomsState::holds_any_relation_named`], the set form of the one place this
    /// service resolves a relation name to the configured table behind it).
    ///
    /// The work one read spends on this is bounded on BOTH factors and multiplies neither:
    /// a stored relation set holds at most [`MAX_REFERENCED_TABLES`] names
    /// ([`analysis_template_schema`] caps the declared set as well as the parsed one), and
    /// the names are resolved in ONE pass over the stored associations, each looked up in
    /// the set.
    fn differential_privacy_validation_blocker(
        &self,
        template: &AnalysisTemplate,
        stated_by: ValidationStatedBy,
    ) -> Option<&'static str> {
        let carries_query_text = matches!(template.source, AnalysisSource::Text(_))
            && template.format == ANALYSIS_FORMAT_SQL;
        if !carries_query_text {
            return Some(stated_by.unsupported_query_format());
        }
        let named: HashSet<&str> = template
            .schema
            .referenced_tables
            .iter()
            .flatten()
            .map(String::as_str)
            .collect();
        if self.holds_any_relation_named(&template.collaboration_id, &named) {
            None
        } else {
            Some(ANALYSIS_TEMPLATE_VALIDATION_CONFIGURED_TABLE_REQUIRED_MESSAGE)
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::state::test_emulator::{at, Emulator};

    /// A collaboration and the caller's membership in it.
    async fn collaboration_and_membership(emulator: &Emulator, name: &str) -> (String, String) {
        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "validation-owner",
                    "creatorMemberAbilities": ["CAN_QUERY", "CAN_RECEIVE_RESULTS"],
                    "members": [],
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateCollaboration answered {collaboration}"
        );
        let collaboration_id = at(&collaboration, "/collaboration/id").to_string();

        let (status, membership) = emulator
            .cleanrooms(
                "POST",
                "/memberships",
                Some(json!({
                    "collaborationIdentifier": collaboration_id,
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateMembership answered {membership}"
        );
        (collaboration_id, at(&membership, "/membership/id").to_string())
    }

    /// Contribute a relation named `alias` to the collaboration `membership_id` joined: a
    /// configured table of the caller's own, associated with that membership under that
    /// name.
    async fn contribute_relation(emulator: &Emulator, membership_id: &str, alias: &str) {
        let (status, table) = emulator
            .cleanrooms(
                "POST",
                "/configuredTables",
                Some(json!({
                    "name": format!("{alias}_table"),
                    "tableReference": {
                        "glue": {
                            "tableName": "sales_table",
                            "databaseName": "analytics_db",
                            "region": "us-east-2",
                        }
                    },
                    "allowedColumns": ["order_id", "amount"],
                    "analysisMethod": "DIRECT_QUERY",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {alias:?}: CreateConfiguredTable answered {table}"
        );

        let (status, association) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/configuredTableAssociations"),
                Some(json!({
                    "name": alias,
                    "configuredTableIdentifier": at(&table, "/configuredTable/id"),
                    "roleArn": format!(
                        "arn:aws:iam::{}:role/clean-rooms-table-role",
                        ::engine::emulator_account_id()
                    ),
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {alias:?}: CreateConfiguredTableAssociation answered {association}"
        );
    }

    /// `POST /memberships/{membershipIdentifier}/analysistemplates`, answering the created
    /// `analysisTemplate`.
    async fn create_template(emulator: &Emulator, membership_id: &str, body: Value) -> Value {
        let (status, created) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/analysistemplates"),
                Some(body.clone()),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateAnalysisTemplate({body}) answered {created}"
        );
        created["analysisTemplate"].clone()
    }

    /// An ARN as ONE URI path segment, for the `@httpLabel`-bound `analysisTemplateArn`.
    fn label(arn: &str) -> String {
        arn.replace('/', "%2F")
    }

    /// The one validation entry a template is expected to report.
    fn expected_entry(status: &str, reason: Option<&str>) -> Value {
        let mut entry = json!({ "type": "DIFFERENTIAL_PRIVACY", "status": status });
        if let Some(message) = reason {
            entry["reasons"] = json!([{ "message": message }]);
        }
        entry
    }

    /// RULE: the reason an analysis that is not a text-based SQL query earns is AWS's fixed
    /// sentence for that validation result, which carries no variable part — the create's own
    /// wording in the create's answer, and the read's wording in every later read — so both
    /// sentences are pinned here beside the table that asserts where each is reported.
    ///
    /// The rows are the forms of analysis that are not a SQL query: a program given as text,
    /// and one given as artifacts.
    #[tokio::test]
    async fn an_analysis_that_is_not_a_sql_query_states_the_unsupported_format_reason() {
        assert_eq!(
            super::ANALYSIS_TEMPLATE_VALIDATION_UNSUPPORTED_QUERY_FORMAT_MESSAGE,
            "The query format is unsupported. The query must be written in SQL.",
            "a read states AWS's sentence for an analysis that is not a SQL query"
        );
        assert_eq!(
            super::ANALYSIS_TEMPLATE_VALIDATION_NO_QUERY_TEXT_MESSAGE,
            "The analysis template can't be validated because this analysis template does \
             not provide query text. Tables with differential privacy are only supported in \
             analysis templates using text-based source.",
            "the create states AWS's sentence for the analysis it was handed"
        );

        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "unsupported-format-collab").await;

        // (case, the create request)
        let rows: Vec<(&str, Value)> = vec![
            (
                "a program given as text",
                json!({
                    "name": "program_text",
                    "format": "PYSPARK_2_0",
                    "source": { "text": "def entry_point(session):\n    return None\n" },
                }),
            ),
            (
                "a program given as artifacts",
                json!({
                    "name": "program_artifacts",
                    "format": "PYSPARK_1_0",
                    "source": {
                        "artifacts": {
                            "entryPoint": {
                                "location": { "bucket": "analyses", "key": "entry.py" },
                            },
                            "roleArn": format!(
                                "arn:aws:iam::{}:role/analysis-runner",
                                ::engine::emulator_account_id()
                            ),
                        },
                    },
                }),
            ),
        ];

        for (case, request) in rows {
            let created = create_template(&emulator, &membership_id, request).await;
            assert_eq!(
                created["validations"],
                json!([expected_entry(
                    super::ANALYSIS_TEMPLATE_VALIDATION_STATUS_UNABLE_TO_VALIDATE,
                    Some(super::ANALYSIS_TEMPLATE_VALIDATION_NO_QUERY_TEXT_MESSAGE),
                )]),
                "case {case:?}: expected the create's own reason, got {created}"
            );
            let id = created["id"].as_str().unwrap_or_default().to_string();

            let (status, read) = emulator
                .cleanrooms(
                    "GET",
                    &format!("/memberships/{membership_id}/analysistemplates/{id}"),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetAnalysisTemplate 200, got {status} with {read}"
            );
            assert_eq!(
                read["analysisTemplate"]["validations"],
                json!([expected_entry(
                    super::ANALYSIS_TEMPLATE_VALIDATION_STATUS_UNABLE_TO_VALIDATE,
                    Some(super::ANALYSIS_TEMPLATE_VALIDATION_UNSUPPORTED_QUERY_FORMAT_MESSAGE),
                )]),
                "case {case:?}: expected the read's reason, got {read}"
            );
        }
    }

    /// RULE: every analysis-template read reports the differential-privacy validation
    /// performed on the template — VALID once the check could run on the template's
    /// analysis, and UNABLE_TO_VALIDATE with the reason for it when the analysis is not a
    /// text-based SQL query, or names no relation of the template's collaboration.
    ///
    /// The rows differ along what the rule generalises over: the form of the analysis (SQL
    /// text, PySpark text, PySpark artifacts), whether the relation set was read out of the
    /// query or declared by the caller, how many relations it names, and whether those
    /// relations are contributed to the collaboration. Each row is asserted on all four
    /// paths that answer a template — the create, the membership-scoped read, the metadata
    /// update and the collaboration-scoped read — because one template reports one check and
    /// one status however it is addressed; the create states the reason of an analysis that
    /// is not a SQL query in its own words ([`super::ValidationStatedBy`]), which is the one
    /// expectation that differs between the create and the reads.
    #[tokio::test]
    async fn every_analysis_template_read_reports_its_differential_privacy_validation() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "validation-collab").await;
        contribute_relation(&emulator, &membership_id, "sales").await;

        let unable = super::ANALYSIS_TEMPLATE_VALIDATION_STATUS_UNABLE_TO_VALIDATE;
        let valid = super::ANALYSIS_TEMPLATE_VALIDATION_STATUS_VALID;
        let unsupported_format =
            super::ANALYSIS_TEMPLATE_VALIDATION_UNSUPPORTED_QUERY_FORMAT_MESSAGE;
        let no_query_text = super::ANALYSIS_TEMPLATE_VALIDATION_NO_QUERY_TEXT_MESSAGE;
        let table_required = super::ANALYSIS_TEMPLATE_VALIDATION_CONFIGURED_TABLE_REQUIRED_MESSAGE;

        // (row label, the create request, what the CREATE reports, what every READ reports).
        let rows: Vec<(&str, Value, Value, Value)> = vec![
            (
                "SQL text that reads no relation at all",
                json!({
                    "name": "no_relation",
                    "format": "SQL",
                    "source": { "text": "SELECT 1" },
                }),
                json!([expected_entry(unable, Some(table_required))]),
                json!([expected_entry(unable, Some(table_required))]),
            ),
            (
                "SQL text that reads a relation the collaboration does not hold",
                json!({
                    "name": "unknown_relation",
                    "format": "SQL",
                    "source": { "text": "SELECT order_id FROM warehouse_orders" },
                }),
                json!([expected_entry(unable, Some(table_required))]),
                json!([expected_entry(unable, Some(table_required))]),
            ),
            (
                "SQL text that reads the relation the collaboration holds",
                json!({
                    "name": "known_relation",
                    "format": "SQL",
                    "source": { "text": "SELECT order_id, amount FROM sales" },
                }),
                json!([expected_entry(valid, None)]),
                json!([expected_entry(valid, None)]),
            ),
            (
                "SQL text that joins the collaboration's relation with another",
                json!({
                    "name": "joined_relations",
                    "format": "SQL",
                    "source": {
                        "text": "SELECT s.order_id FROM sales s JOIN warehouse_orders w \
                                 ON s.order_id = w.order_id"
                    },
                }),
                json!([expected_entry(valid, None)]),
                json!([expected_entry(valid, None)]),
            ),
            (
                "a caller-declared relation set naming the collaboration's relation",
                json!({
                    "name": "declared_relation",
                    "format": "SQL",
                    "source": { "text": "SELECT 1" },
                    "schema": { "referencedTables": ["warehouse_orders", "sales"] },
                }),
                json!([expected_entry(valid, None)]),
                json!([expected_entry(valid, None)]),
            ),
            (
                "a PySpark program given as text",
                json!({
                    "name": "pyspark_text",
                    "format": "PYSPARK_2_0",
                    "source": { "text": "def entry_point(session):\n    return None\n" },
                }),
                json!([expected_entry(unable, Some(no_query_text))]),
                json!([expected_entry(unable, Some(unsupported_format))]),
            ),
            (
                "a PySpark analysis given as artifacts",
                json!({
                    "name": "pyspark_artifacts",
                    "format": "PYSPARK_1_0",
                    "source": {
                        "artifacts": {
                            "entryPoint": {
                                "location": { "bucket": "analyses", "key": "entry.py" },
                            },
                            "roleArn": format!(
                                "arn:aws:iam::{}:role/analysis-runner",
                                ::engine::emulator_account_id()
                            ),
                        },
                    },
                }),
                json!([expected_entry(unable, Some(no_query_text))]),
                json!([expected_entry(unable, Some(unsupported_format))]),
            ),
        ];

        for (case, request, at_create, expected) in rows {
            let created = create_template(&emulator, &membership_id, request).await;
            assert_eq!(
                created["validations"], at_create,
                "case {case:?}: expected CreateAnalysisTemplate to report {at_create}, got \
                 {created}"
            );
            let id = created["id"].as_str().unwrap_or_default().to_string();
            let arn = created["arn"].as_str().unwrap_or_default().to_string();

            let (status, read) = emulator
                .cleanrooms(
                    "GET",
                    &format!("/memberships/{membership_id}/analysistemplates/{id}"),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetAnalysisTemplate 200, got {status} with {read}"
            );
            assert_eq!(
                read["analysisTemplate"]["validations"], expected,
                "case {case:?}: expected GetAnalysisTemplate to report {expected}, got {read}"
            );

            let (status, updated) = emulator
                .cleanrooms(
                    "PATCH",
                    &format!("/memberships/{membership_id}/analysistemplates/{id}"),
                    Some(json!({ "description": "revalidated" })),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected UpdateAnalysisTemplate 200, got {status} with {updated}"
            );
            assert_eq!(
                updated["analysisTemplate"]["validations"], expected,
                "case {case:?}: expected UpdateAnalysisTemplate to report {expected}, got {updated}"
            );

            let (status, collaboration_read) = emulator
                .cleanrooms(
                    "GET",
                    &format!(
                        "/collaborations/{collaboration_id}/analysistemplates/{}",
                        label(&arn)
                    ),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetCollaborationAnalysisTemplate 200, got {status} with {collaboration_read}"
            );
            assert_eq!(
                collaboration_read["collaborationAnalysisTemplate"]["validations"], expected,
                "case {case:?}: expected GetCollaborationAnalysisTemplate to report {expected}, \
                 got {collaboration_read}"
            );
        }
    }

    /// RULE: the validation is performed on every read rather than frozen when the
    /// template was created, so a template whose analysis names a relation the
    /// collaboration does not hold YET reports UNABLE_TO_VALIDATE until that relation is
    /// contributed, and VALID afterwards — the template itself is not modified by either
    /// read.
    #[tokio::test]
    async fn the_validation_follows_the_relations_the_collaboration_holds() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "late-relation-collab").await;

        let created = create_template(
            &emulator,
            &membership_id,
            json!({
                "name": "awaits_relation",
                "format": "SQL",
                "source": { "text": "SELECT order_id FROM late_sales" },
            }),
        )
        .await;
        let id = created["id"].as_str().unwrap_or_default().to_string();
        let arn = created["arn"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            created["validations"],
            json!([expected_entry(
                super::ANALYSIS_TEMPLATE_VALIDATION_STATUS_UNABLE_TO_VALIDATE,
                Some(super::ANALYSIS_TEMPLATE_VALIDATION_CONFIGURED_TABLE_REQUIRED_MESSAGE),
            )]),
            "case {:?}: expected the create to report no configured table, got {created}",
            "before the relation is contributed"
        );

        contribute_relation(&emulator, &membership_id, "late_sales").await;

        let expected = json!([expected_entry(
            super::ANALYSIS_TEMPLATE_VALIDATION_STATUS_VALID,
            None
        )]);
        let (status, read) = emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/analysistemplates/{id}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected GetAnalysisTemplate 200, got {status} with {read}",
            "after the relation is contributed"
        );
        assert_eq!(
            read["analysisTemplate"]["validations"], expected,
            "case {:?}: expected {expected}, got {read}",
            "after the relation is contributed"
        );

        let (status, collaboration_read) = emulator
            .cleanrooms(
                "GET",
                &format!(
                    "/collaborations/{collaboration_id}/analysistemplates/{}",
                    label(&arn)
                ),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected GetCollaborationAnalysisTemplate 200, got {status} with \
             {collaboration_read}",
            "after the relation is contributed"
        );
        assert_eq!(
            collaboration_read["collaborationAnalysisTemplate"]["validations"], expected,
            "case {:?}: expected {expected}, got {collaboration_read}",
            "after the relation is contributed"
        );

        // Reading the template changed nothing about it: a second read reports the same
        // resource, and the stored record is still the one the create wrote.
        let (status, again) = emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/analysistemplates/{id}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected a repeat read to answer 200, got {status} with {again}",
            "after the relation is contributed"
        );
        assert_eq!(
            again["analysisTemplate"], read["analysisTemplate"],
            "case {:?}: expected a repeat read to report the same template, got {again}",
            "after the relation is contributed"
        );
    }

    /// RULE: the relation set a stored template carries is bounded on EVERY path, so the
    /// validation each read performs over it is bounded work: a caller-declared
    /// `referencedTables` is held to the same `MAX_REFERENCED_TABLES` relations a parsed
    /// analysis is, and one relation past it is refused with the quota this service states
    /// for that member rather than stored.
    ///
    /// The rows are the published bound and one past it; the bound itself is the
    /// emulator's own cap on the relations it reads out of one analysis, and the model
    /// declares no `@length` on `AnalysisSchema$referencedTables`.
    #[tokio::test]
    async fn a_declared_relation_set_is_held_to_the_relations_one_analysis_may_name() {
        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "bounded-relations-collab").await;

        let declared = |count: usize| -> Vec<String> {
            (0..count).map(|index| format!("relation_{index}")).collect()
        };

        // (row label, how many relations the request declares, the expected status).
        let rows: [(&str, usize, u16); 2] = [
            ("at the bound", super::MAX_REFERENCED_TABLES, 200),
            ("one past the bound", super::MAX_REFERENCED_TABLES + 1, 402),
        ];

        for (case, count, expected) in rows {
            let (status, body) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/analysistemplates"),
                    Some(json!({
                        "name": format!("declared_{count}"),
                        "format": "SQL",
                        "source": { "text": "SELECT 1" },
                        "schema": { "referencedTables": declared(count) },
                    })),
                )
                .await;
            assert_eq!(
                status, expected,
                "case {case:?}: expected CreateAnalysisTemplate to answer {expected} for \
                 {count} declared relations, got {status} with {body}"
            );
            if expected == 200 {
                assert_eq!(
                    body["analysisTemplate"]["schema"]["referencedTables"]
                        .as_array()
                        .map(Vec::len),
                    Some(count),
                    "case {case:?}: expected the stored relation set to hold {count} \
                     relations, got {body}"
                );
            }
        }
    }
}
