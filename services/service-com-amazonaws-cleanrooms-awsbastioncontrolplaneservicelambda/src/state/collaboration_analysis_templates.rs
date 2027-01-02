// SPDX-License-Identifier: CC0-1.0

//! The analysis templates of a COLLABORATION: the same stored templates the membership
//! that created them reads, projected onto the collaboration-scoped shape.
//!
//! An analysis template is created under one membership and stored once (the modelled
//! `AnalysisTemplate`, in `analysis_templates`). A collaboration-scoped read reports that
//! SAME record through `CollaborationAnalysisTemplate`, which drops the two membership
//! members — the resource is addressed through the collaboration there, not through the
//! membership — and adds the account that created it
//! (`CollaborationAnalysisTemplate$creatorAccountId`, "the identifier used to reference
//! members of the collaboration"). That account is read from the membership index
//! ([`CleanRoomsState::membership_owner`]), the one place this service records who holds a
//! membership, so nothing about the projection is stored a second time and a template read
//! through its collaboration cannot drift from the same template read through its
//! membership.
//!
//! A collaboration-scoped request addresses a template by its ARN rather than by its id
//! (`GetCollaborationAnalysisTemplate$analysisTemplateArn`), because the id alone is
//! unique only within the membership that minted it, so the lookup here is by ARN and is
//! scoped to the collaboration the request names.

use super::*;

use crate::ops::types::{
    AnalysisTemplate, CollaborationAnalysisTemplate, CollaborationAnalysisTemplateSummary,
};

/// What a collaboration-scoped analysis-template lookup reports when the ARN names no
/// template of the collaboration in the path.
///
/// One sentence in the frame this service states a missing analysis template in
/// ([`analysis_template_not_found_message`]): the resource class, the identifier that
/// resolved to nothing and the scope the lookup was taken in. Composed from the request's
/// two identifiers verbatim — a collaboration-scoped read addresses a template by ARN, so
/// the ARN is the identifier that resolved to nothing, and the collaboration is what says
/// the lookup failed in THAT collaboration rather than that the ARN names nothing
/// anywhere.
///
/// The fixed text is AWS's wording for this refusal class.
pub fn analysis_template_not_found_in_collaboration_message(
    template_arn: &str,
    collaboration_id: &str,
) -> String {
    format!(
        "No analysis template found with ARN {template_arn} for collaboration {collaboration_id}"
    )
}

/// The analysis template id an `AnalysisTemplateArn` addresses.
///
/// An ARN's resource segment is `membership/<membership id>/analysistemplate/<template
/// id>` (the model's `AnalysisTemplateArn` pattern), so the template's own id is the last
/// path segment — which is what a refusal about the addressed template reports as the id
/// of the missing resource (`ResourceNotFoundException$resourceId`, "the Id of the missing
/// resource").
pub fn analysis_template_id_of_arn(template_arn: &str) -> &str {
    template_arn.rsplit('/').next().unwrap_or(template_arn)
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The stored analysis template whose ARN is `template_arn`, if the store holds one.
    ///
    /// An ARN names a template only when it is EXACTLY the ARN this service minted for it:
    /// one differing in region, account or membership segment names another resource, so
    /// it names nothing here rather than matching the template whose id it ends with.
    pub fn analysis_template_at_arn(&self, template_arn: &str) -> Option<&AnalysisTemplate> {
        self.analysis_templates
            .get(analysis_template_id_of_arn(template_arn))
            .filter(|template| template.arn == template_arn)
    }

    /// The stored analysis template `template_arn` names, but only when it belongs to
    /// `collaboration_id`: a template reaches exactly one collaboration (through the
    /// membership it was created under), so one of another collaboration is not found
    /// under this one.
    ///
    /// This is how EVERY collaboration-scoped read resolves one template, the batched one
    /// included: paired with [`Self::collaboration_analysis_template_view`] it is the whole
    /// of one `BatchGetCollaborationAnalysisTemplate` row, so that operation reports the
    /// same resource as the single read rather than projecting it a second way.
    pub fn analysis_template_at_arn_in_collaboration(
        &self,
        collaboration_id: &str,
        template_arn: &str,
    ) -> Option<&AnalysisTemplate> {
        self.analysis_template_at_arn(template_arn)
            .filter(|template| template.collaboration_id == collaboration_id)
    }

    /// Every analysis template of `collaboration_id` in creation order — the order a
    /// listing pages in, so a token handed out by one call resumes at the same row on the
    /// next one.
    pub fn analysis_templates_of_collaboration(
        &self,
        collaboration_id: &str,
    ) -> Vec<&AnalysisTemplate> {
        self.analysis_template_order
            .iter()
            .filter_map(|id| self.analysis_templates.get(id))
            .filter(|template| template.collaboration_id == collaboration_id)
            .collect()
    }

    /// The modelled `CollaborationAnalysisTemplate` for a stored template: the same
    /// resource projected onto the collaboration-scoped shape, which drops the membership
    /// members and adds the account that created it.
    pub fn collaboration_analysis_template_view(
        &self,
        template: &AnalysisTemplate,
    ) -> CollaborationAnalysisTemplate {
        CollaborationAnalysisTemplate {
            id: template.id.clone(),
            arn: template.arn.clone(),
            collaboration_id: template.collaboration_id.clone(),
            collaboration_arn: template.collaboration_arn.clone(),
            description: template.description.clone(),
            // The member of the collaboration that created the template is the account
            // holding the membership it was created under, which is what the membership
            // index records. A template whose membership is no longer stored is still a
            // template of this account's emulated collaboration, so the one emulated
            // caller is what it reports then — the same fallback a schema's
            // `creatorAccountId` takes ([`CleanRoomsState::schema_view`]).
            creator_account_id: match self.membership_owner(&template.membership_id) {
                Some(account_id) => account_id.to_string(),
                None => caller_account_id().to_string(),
            },
            name: template.name.clone(),
            create_time: template.create_time,
            update_time: template.update_time,
            schema: template.schema.clone(),
            format: template.format.clone(),
            // `source` is OPTIONAL on the collaboration-scoped shape and required on the
            // membership-scoped one, so the stored analysis is reported as present: it is
            // the analysis the template holds, whichever way the template is addressed.
            source: Some(template.source.clone()),
            source_metadata: template.source_metadata.clone(),
            analysis_parameters: template.analysis_parameters.clone(),
            // The collaboration-scoped view of a template carries the same validation
            // detail as the membership-scoped one: it is the same template, and the
            // validation is performed on this read
            // ([`CleanRoomsState::analysis_template_validations`], stated as a READ states
            // it — this projection answers no create).
            validations: Some(
                self.analysis_template_validations(template, super::ValidationStatedBy::ARead),
            ),
            error_message_configuration: template.error_message_configuration.clone(),
            synthetic_data_parameters: template.synthetic_data_parameters.clone(),
        }
    }

    /// The modelled `CollaborationAnalysisTemplateSummary` for a stored template — the
    /// same projection as [`Self::collaboration_analysis_template_view`], onto the summary
    /// shape, which carries the template's identity and metadata without its analysis.
    ///
    /// `isSyntheticData` ("indicates if this collaboration analysis template uses
    /// synthetic data generation") is derived from whether the template carries
    /// `syntheticDataParameters`, exactly as the membership-scoped summary derives it
    /// ([`analysis_template_summary`]).
    pub fn collaboration_analysis_template_summary(
        &self,
        template: &AnalysisTemplate,
    ) -> CollaborationAnalysisTemplateSummary {
        CollaborationAnalysisTemplateSummary {
            arn: template.arn.clone(),
            create_time: template.create_time,
            id: template.id.clone(),
            name: template.name.clone(),
            update_time: template.update_time,
            collaboration_arn: template.collaboration_arn.clone(),
            collaboration_id: template.collaboration_id.clone(),
            creator_account_id: match self.membership_owner(&template.membership_id) {
                Some(account_id) => account_id.to_string(),
                None => caller_account_id().to_string(),
            },
            description: template.description.clone(),
            is_synthetic_data: Some(template.synthetic_data_parameters.is_some()),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::state::test_emulator::{at, error_code, error_message, Emulator};

    /// A `ParameterType` the model declares
    /// (`smithy_query(query="shape",shape="ParameterType")`), one per row below, so the
    /// parameters a template reports are not one recorded type.
    const PARAMETER_TYPES: [&str; 4] = ["VARCHAR", "INTEGER", "BOOLEAN", "TIMESTAMP"];

    /// A collaboration and the caller's membership in it.
    async fn collaboration_and_membership(emulator: &Emulator, name: &str) -> (String, String) {
        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "template-owner",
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

    /// `POST /memberships/{membershipIdentifier}/analysistemplates`, answering the
    /// created `analysisTemplate`.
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

    /// An ARN as ONE URI path segment, for the `@httpLabel`-bound `analysisTemplateArn`:
    /// only `/` is escaped, since RFC 3986 lets a path segment carry `:` unescaped.
    fn label(arn: &str) -> String {
        arn.replace('/', "%2F")
    }

    /// `GET /collaborations/{collaborationIdentifier}/analysistemplates/{analysisTemplateArn}`.
    async fn get_collaboration_analysis_template(
        emulator: &Emulator,
        collaboration_id: &str,
        template_arn: &str,
    ) -> (u16, Value) {
        emulator
            .cleanrooms(
                "GET",
                &format!(
                    "/collaborations/{collaboration_id}/analysistemplates/{}",
                    label(template_arn)
                ),
                None,
            )
            .await
    }

    /// `GET /collaborations/{collaborationIdentifier}/analysistemplates`, with `query` as
    /// the query string (empty for none).
    async fn list_collaboration_analysis_templates(
        emulator: &Emulator,
        collaboration_id: &str,
        query: &str,
    ) -> (u16, Value) {
        let mut path = format!("/collaborations/{collaboration_id}/analysistemplates");
        if !query.is_empty() {
            path.push('?');
            path.push_str(query);
        }
        emulator.cleanrooms("GET", &path, None).await
    }

    /// `PATCH /memberships/{membershipIdentifier}/analysistemplates/{analysisTemplateIdentifier}`.
    async fn update_analysis_template(
        emulator: &Emulator,
        membership_id: &str,
        template_id: &str,
        body: Value,
    ) -> (u16, Value) {
        emulator
            .cleanrooms(
                "PATCH",
                &format!("/memberships/{membership_id}/analysistemplates/{template_id}"),
                Some(body),
            )
            .await
    }

    /// `GET /memberships/{membershipIdentifier}/analysistemplates/{analysisTemplateIdentifier}`.
    async fn get_analysis_template(
        emulator: &Emulator,
        membership_id: &str,
        template_id: &str,
    ) -> (u16, Value) {
        emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/analysistemplates/{template_id}"),
                None,
            )
            .await
    }

    /// RULE: a collaboration-scoped read reports the stored template its ARN names,
    /// projected onto the collaboration shape — every member the membership-scoped read
    /// reports except the two membership members, plus the account that created it.
    ///
    /// The rows differ along what the rule generalises over: the analysis format and the
    /// form of its source (SQL text, PySpark artifacts), whether a description is
    /// carried, how many analysis parameters there are and of which types, and whether
    /// the caller declared the schema or the service read it out of the query.
    #[tokio::test]
    async fn a_collaboration_read_reports_the_stored_template_the_arn_names() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "cat-view-collab").await;

        let parameters: Vec<Value> = PARAMETER_TYPES
            .iter()
            .enumerate()
            .map(|(index, parameter_type)| {
                json!({
                    "name": format!("p{index}"),
                    "type": parameter_type,
                    "defaultValue": format!("{index}"),
                })
            })
            .collect();

        // (row label, the create request).
        let rows: Vec<(&str, Value)> = vec![
            (
                "SQL text, no description, no parameters",
                json!({
                    "name": "plain_sql",
                    "format": "SQL",
                    "source": { "text": "SELECT id FROM sales_source" },
                }),
            ),
            (
                "SQL text with a description and every parameter type",
                json!({
                    "name": "described_sql",
                    "format": "SQL",
                    "description": "regional filter",
                    "source": { "text": "SELECT region_code FROM sales_source WHERE region_code = :p0" },
                    "analysisParameters": parameters,
                }),
            ),
            (
                "SQL text with one caller-declared relation",
                json!({
                    "name": "declared_schema",
                    "format": "SQL",
                    "source": { "text": "SELECT 1" },
                    "schema": { "referencedTables": ["sales_source", "regions"] },
                    "analysisParameters": [parameters[0].clone()],
                }),
            ),
            (
                "PySpark artifacts",
                json!({
                    "name": "pyspark_artifacts",
                    "format": "PYSPARK_1_0",
                    "description": "artifact sourced",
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
            let arn = created["arn"].as_str().unwrap_or_default().to_string();

            let (status, body) =
                get_collaboration_analysis_template(&emulator, &collaboration_id, &arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetCollaborationAnalysisTemplate 200, got {status} with {body}"
            );
            let view = body["collaborationAnalysisTemplate"].clone();

            // Every member the collaboration shape shares with the stored template is the
            // STORED value, read back through the membership-scoped read.
            let (status, member_read) = get_analysis_template(
                &emulator,
                &membership_id,
                created["id"].as_str().unwrap_or_default(),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetAnalysisTemplate 200, got {status} with {member_read}"
            );
            let stored = member_read["analysisTemplate"].clone();
            for member in [
                "id",
                "arn",
                "collaborationId",
                "collaborationArn",
                "name",
                "description",
                "createTime",
                "updateTime",
                "schema",
                "format",
                "source",
                "analysisParameters",
            ] {
                assert_eq!(
                    view.get(member),
                    stored.get(member),
                    "case {case:?}: expected {member} to follow the stored template {stored}, got {view}"
                );
            }

            // The two members the collaboration shape does not declare are absent, and the
            // one it adds names the account holding the membership that created it.
            for dropped in ["membershipId", "membershipArn"] {
                assert!(
                    view.get(dropped).is_none(),
                    "case {case:?}: the collaboration shape declares no {dropped}, got {view}"
                );
            }
            assert_eq!(
                view["creatorAccountId"].as_str(),
                Some(::engine::emulator_account_id()),
                "case {case:?}: expected the membership's account as creatorAccountId, got {view}"
            );

            // A read reports the same resource however often it is read: nothing about the
            // template moved because it was read.
            let (status, again) =
                get_collaboration_analysis_template(&emulator, &collaboration_id, &arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected a repeat read to answer 200, got {status} with {again}"
            );
            assert_eq!(
                again["collaborationAnalysisTemplate"], view,
                "case {case:?}: expected a repeat read to report the same template, got {again}"
            );
        }
    }

    /// RULE: an ARN that is not the one this service minted for a template of the
    /// collaboration in the path names nothing there — HTTP 404
    /// `ResourceNotFoundException`, naming the requested ARN and that collaboration.
    ///
    /// The rows span the ways an ARN can name no template of the collaboration: a
    /// template of ANOTHER collaboration, an id nothing minted, and the ARN of a template
    /// that does exist with another region, another account or another membership segment
    /// in it.
    #[tokio::test]
    async fn an_arn_that_names_no_template_of_the_collaboration_is_not_found() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "cat-miss-collab").await;
        let (other_collaboration, other_membership) =
            collaboration_and_membership(&emulator, "cat-miss-collab-other").await;

        let held = create_template(
            &emulator,
            &membership_id,
            json!({
                "name": "held",
                "format": "SQL",
                "source": { "text": "SELECT id FROM sales_source" },
            }),
        )
        .await;
        let elsewhere = create_template(
            &emulator,
            &other_membership,
            json!({
                "name": "elsewhere",
                "format": "SQL",
                "source": { "text": "SELECT id FROM other_source" },
            }),
        )
        .await;

        let account = ::engine::emulator_account_id();
        let template_id = held["id"].as_str().unwrap_or_default().to_string();
        // (row label, the ARN the request addresses).
        let rows: Vec<(String, String)> = vec![
            (
                "a template of another collaboration".to_string(),
                elsewhere["arn"].as_str().unwrap_or_default().to_string(),
            ),
            (
                "an id nothing minted".to_string(),
                format!(
                    "arn:aws:cleanrooms:us-east-1:{account}:membership/{membership_id}/analysistemplate/00000000-0000-4000-8000-000000000000"
                ),
            ),
            (
                "the held template in another region".to_string(),
                format!(
                    "arn:aws:cleanrooms:eu-west-1:{account}:membership/{membership_id}/analysistemplate/{template_id}"
                ),
            ),
            (
                "the held template in another account".to_string(),
                format!(
                    "arn:aws:cleanrooms:us-east-1:000000000001:membership/{membership_id}/analysistemplate/{template_id}"
                ),
            ),
            (
                "the held template under another membership".to_string(),
                format!(
                    "arn:aws:cleanrooms:us-east-1:{account}:membership/{other_membership}/analysistemplate/{template_id}"
                ),
            ),
        ];

        for (case, addressed) in &rows {
            let (status, refused) =
                get_collaboration_analysis_template(&emulator, &collaboration_id, addressed).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected 404, got {status} with {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {refused}"
            );
            let expected = format!(
                "No analysis template found with ARN {addressed} for collaboration {collaboration_id}"
            );
            let message = error_message(&refused);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            assert_eq!(
                refused["resourceType"].as_str(),
                Some("ANALYSIS_TEMPLATE"),
                "case {case:?}: expected resourceType ANALYSIS_TEMPLATE, got {refused}"
            );
        }

        // Each addressed ARN was refused and both templates still read back where they
        // live, so no refusal moved anything.
        for (collaboration, template) in [
            (&collaboration_id, &held),
            (&other_collaboration, &elsewhere),
        ] {
            let arn = template["arn"].as_str().unwrap_or_default();
            let (status, fetched) =
                get_collaboration_analysis_template(&emulator, collaboration, arn).await;
            assert_eq!(
                status, 200,
                "the template at {arn} must survive every refusal, got {status} with {fetched}"
            );
        }
    }

    /// RULE: a collaboration the caller is not a party to is refused the same way every
    /// collaboration-scoped read of this service refuses one — HTTP 403
    /// `AccessDeniedException` — whether or not the ARN names a stored template, so the
    /// refusal says nothing about what the collaboration holds.
    #[tokio::test]
    async fn a_collaboration_the_caller_is_not_a_party_to_is_denied() {
        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "cat-denied-collab").await;
        let held = create_template(
            &emulator,
            &membership_id,
            json!({
                "name": "held",
                "format": "SQL",
                "source": { "text": "SELECT id FROM sales_source" },
            }),
        )
        .await;
        let held_arn = held["arn"].as_str().unwrap_or_default().to_string();

        // `CollaborationIdentifier` ids (len 36..36) no create in this test minted.
        for unknown in [
            "00000000-0000-0000-0000-000000000000",
            "ffffffff-ffff-ffff-ffff-ffffffffffff",
            "deadbeef-0000-4000-8000-000000000001",
        ] {
            for (case, addressed) in [
                ("a stored template", held_arn.as_str()),
                (
                    "an ARN nothing minted",
                    "arn:aws:cleanrooms:us-east-1:000000000000:membership/0eb1f0f1-0000-4000-8000-000000000000/analysistemplate/0eb1f0f1-0000-4000-8000-000000000001",
                ),
            ] {
                let case = format!("{case} in the unknown collaboration {unknown}");
                let (status, refused) =
                    get_collaboration_analysis_template(&emulator, unknown, addressed).await;
                assert_eq!(
                    status, 403,
                    "case {case:?}: expected 403, got {status} with {refused}"
                );
                assert_eq!(
                    error_code(&refused),
                    "AccessDeniedException",
                    "case {case:?}: expected AccessDeniedException, got {refused}"
                );
            }

            // The listing of the same collaboration is refused the same way, so neither
            // collaboration-scoped read says anything about what it holds.
            let (status, refused) = list_collaboration_analysis_templates(&emulator, unknown, "").await;
            assert_eq!(
                status, 403,
                "the listing of the unknown collaboration {unknown}: expected 403, got {status} with {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "AccessDeniedException",
                "the listing of the unknown collaboration {unknown}: expected AccessDeniedException, got {refused}"
            );
        }
    }

    /// RULE: a collaboration-scoped listing reports one summary per template of the
    /// collaboration in the path, in creation order, and hands out a token that resumes at
    /// the next row — so every page together is exactly the collaboration's templates and
    /// nothing of another collaboration's.
    ///
    /// The rows differ along what the rule generalises over: the page size asked for
    /// (every size from one row to more than there are, and none at all), which decides
    /// how many pages the same set is served in.
    #[tokio::test]
    async fn the_collaboration_listing_pages_the_collaborations_own_templates() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "cat-list-collab").await;
        let (other_collaboration, other_membership) =
            collaboration_and_membership(&emulator, "cat-list-collab-other").await;

        // Created in this order, which is the order the listing pages in.
        let mut expected_ids: Vec<String> = Vec::new();
        for name in ["first", "second", "third"] {
            let created = create_template(
                &emulator,
                &membership_id,
                json!({
                    "name": name,
                    "format": "SQL",
                    "description": format!("the {name} analysis"),
                    "source": { "text": format!("SELECT id FROM {name}_source") },
                }),
            )
            .await;
            expected_ids.push(created["id"].as_str().unwrap_or_default().to_string());
        }
        // A template of the OTHER collaboration, which this listing must not report.
        let elsewhere = create_template(
            &emulator,
            &other_membership,
            json!({
                "name": "elsewhere",
                "format": "SQL",
                "source": { "text": "SELECT id FROM other_source" },
            }),
        )
        .await;

        for page_size in [None, Some(1), Some(2), Some(3), Some(100)] {
            let case = format!("maxResults {page_size:?}");
            let mut seen: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0;
            loop {
                let mut query = String::new();
                if let Some(size) = page_size {
                    query.push_str(&format!("maxResults={size}"));
                }
                if let Some(token) = token.as_deref() {
                    if !query.is_empty() {
                        query.push('&');
                    }
                    query.push_str(&format!("nextToken={token}"));
                }
                let (status, body) =
                    list_collaboration_analysis_templates(&emulator, &collaboration_id, &query)
                        .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected ListCollaborationAnalysisTemplates 200, got {status} with {body}"
                );
                let page = body["collaborationAnalysisTemplateSummaries"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                if let Some(size) = page_size {
                    assert!(
                        page.len() <= size as usize,
                        "case {case:?}: a page carries at most {size} rows, got {}",
                        page.len()
                    );
                }
                for summary in &page {
                    seen.push(summary["id"].as_str().unwrap_or_default().to_string());
                }
                pages += 1;
                assert!(
                    pages <= expected_ids.len() + 1,
                    "case {case:?}: the listing served {pages} pages for {} templates",
                    expected_ids.len()
                );
                match body["nextToken"].as_str() {
                    Some(next) => token = Some(next.to_string()),
                    None => break,
                }
            }
            assert_eq!(
                seen, expected_ids,
                "case {case:?}: expected every template of the collaboration in creation order, got {seen:?}"
            );
        }

        // One summary per template, each following the template the collaboration-scoped
        // read reports for the same resource.
        let (status, body) =
            list_collaboration_analysis_templates(&emulator, &collaboration_id, "").await;
        assert_eq!(status, 200, "the whole listing answered {body}");
        let listed = body["collaborationAnalysisTemplateSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for summary in &listed {
            let arn = summary["arn"].as_str().unwrap_or_default();
            let (status, read) =
                get_collaboration_analysis_template(&emulator, &collaboration_id, arn).await;
            assert_eq!(
                status, 200,
                "the listed template at {arn} must read back, got {status} with {read}"
            );
            let view = read["collaborationAnalysisTemplate"].clone();
            for member in [
                "id",
                "arn",
                "name",
                "description",
                "createTime",
                "updateTime",
                "collaborationId",
                "collaborationArn",
                "creatorAccountId",
            ] {
                assert_eq!(
                    summary.get(member),
                    view.get(member),
                    "the summary of {arn}: expected {member} to follow {view}, got {summary}"
                );
            }
            assert_eq!(
                summary["isSyntheticData"].as_bool(),
                Some(false),
                "the summary of {arn}: a template carrying no syntheticDataParameters generates none, got {summary}"
            );
        }

        // The other collaboration's listing reports its own template alone.
        let (status, body) =
            list_collaboration_analysis_templates(&emulator, &other_collaboration, "").await;
        assert_eq!(status, 200, "the other collaboration's listing answered {body}");
        let other_ids: Vec<&str> = body["collaborationAnalysisTemplateSummaries"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|row| row["id"].as_str().unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            other_ids,
            vec![elsewhere["id"].as_str().unwrap_or_default()],
            "expected the other collaboration to list its own template alone, got {body}"
        );
    }

    /// RULE: an update of a template's metadata replaces the members the request carries,
    /// leaves the members it omits as they were, moves the template's `updateTime` and
    /// moves nothing about the analysis — and the collaboration-scoped read and listing
    /// follow the stored template rather than keeping what it said before.
    ///
    /// The rows differ along what the rule generalises over: a template that had no
    /// description and gets one, one that had one and gets another, one that is updated
    /// with no metadata at all, and a description at the longest the model admits
    /// (`ResourceDescription`, len ..255).
    #[tokio::test]
    async fn the_collaboration_view_follows_an_updated_member_template() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "cat-update-collab").await;

        // (row label, the description the create carried, the update request, the
        // description the template is expected to carry afterwards).
        let longest = "d".repeat(255);
        let rows: Vec<(&str, Option<&str>, Value, Option<String>)> = vec![
            (
                "no description, then one",
                None,
                json!({ "description": "regional filter" }),
                Some("regional filter".to_string()),
            ),
            (
                "a description, then another",
                Some("first"),
                json!({ "description": "second" }),
                Some("second".to_string()),
            ),
            (
                "a description, then an update carrying none",
                Some("kept"),
                json!({}),
                Some("kept".to_string()),
            ),
            (
                "a description at the longest the model admits",
                Some("short"),
                json!({ "description": longest }),
                Some(longest.clone()),
            ),
            (
                // A template created without a description carries the EMPTY description
                // the service substitutes, so an update that carries none keeps it.
                "no description, then an update carrying none",
                None,
                json!({}),
                Some(String::new()),
            ),
        ];

        for (index, (case, created_description, update, expected_description)) in
            rows.iter().enumerate()
        {
            let mut create = json!({
                "name": format!("updated_{index}"),
                "format": "SQL",
                "source": { "text": format!("SELECT id FROM source_{index}") },
            });
            if let Some(description) = created_description {
                create["description"] = json!(description);
            }
            let created = create_template(&emulator, &membership_id, create).await;
            let template_id = created["id"].as_str().unwrap_or_default().to_string();
            let arn = created["arn"].as_str().unwrap_or_default().to_string();

            let (status, updated) =
                update_analysis_template(&emulator, &membership_id, &template_id, update.clone())
                    .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected UpdateAnalysisTemplate 200, got {status} with {updated}"
            );
            let updated = updated["analysisTemplate"].clone();

            assert_eq!(
                updated["description"].as_str().map(str::to_string),
                *expected_description,
                "case {case:?}: expected description {expected_description:?}, got {updated}"
            );
            // The analysis and the template's identity are not metadata: an update moves
            // neither.
            for unchanged in ["id", "arn", "name", "format", "source", "schema", "createTime"] {
                assert_eq!(
                    updated.get(unchanged),
                    created.get(unchanged),
                    "case {case:?}: expected {unchanged} to stay as created {created}, got {updated}"
                );
            }
            // `updateTime` is the instant of the update, which is never before the
            // template was created.
            let create_time = created["createTime"].as_f64().unwrap_or_default();
            let update_time = updated["updateTime"].as_f64().unwrap_or_default();
            assert!(
                update_time >= create_time,
                "case {case:?}: expected updateTime {update_time} not to precede createTime {create_time}"
            );

            // The update is what a later read reports, through the membership and through
            // the collaboration alike.
            let (status, member_read) =
                get_analysis_template(&emulator, &membership_id, &template_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetAnalysisTemplate 200, got {status} with {member_read}"
            );
            assert_eq!(
                member_read["analysisTemplate"], updated,
                "case {case:?}: expected the stored template to be the updated one, got {member_read}"
            );

            let (status, body) =
                get_collaboration_analysis_template(&emulator, &collaboration_id, &arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetCollaborationAnalysisTemplate 200, got {status} with {body}"
            );
            let view = body["collaborationAnalysisTemplate"].clone();
            for member in ["description", "updateTime", "createTime", "source", "schema"] {
                assert_eq!(
                    view.get(member),
                    updated.get(member),
                    "case {case:?}: expected the collaboration view's {member} to follow the stored template {updated}, got {view}"
                );
            }

            // The listing follows the same stored template.
            let (status, body) =
                list_collaboration_analysis_templates(&emulator, &collaboration_id, "").await;
            assert_eq!(status, 200, "case {case:?}: the listing answered {body}");
            let listed = body["collaborationAnalysisTemplateSummaries"]
                .as_array()
                .and_then(|rows| {
                    rows.iter()
                        .find(|row| row["id"].as_str() == Some(template_id.as_str()))
                        .cloned()
                })
                .unwrap_or(Value::Null);
            for member in ["description", "updateTime", "createTime"] {
                assert_eq!(
                    listed.get(member),
                    updated.get(member),
                    "case {case:?}: expected the listed summary's {member} to follow the stored template {updated}, got {listed}"
                );
            }
        }
    }

    /// RULE: an update addressed through a membership that holds no such template changes
    /// nothing and is refused with the not-found every membership-scoped read of an
    /// analysis template answers.
    #[tokio::test]
    async fn an_update_of_a_template_another_membership_holds_changes_nothing() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "cat-update-miss-collab").await;
        let (_, other_membership) =
            collaboration_and_membership(&emulator, "cat-update-miss-collab-other").await;
        let held = create_template(
            &emulator,
            &membership_id,
            json!({
                "name": "held",
                "format": "SQL",
                "description": "kept",
                "source": { "text": "SELECT id FROM sales_source" },
            }),
        )
        .await;
        let template_id = held["id"].as_str().unwrap_or_default().to_string();
        let arn = held["arn"].as_str().unwrap_or_default().to_string();

        // (row label, the membership the update addresses, the template it addresses).
        let rows: Vec<(&str, &str, &str)> = vec![
            (
                "this membership's template through another membership",
                other_membership.as_str(),
                template_id.as_str(),
            ),
            (
                "an id nothing minted",
                membership_id.as_str(),
                "00000000-0000-0000-0000-000000000000",
            ),
        ];
        for (case, addressed_membership, addressed_template) in rows {
            let (status, refused) = update_analysis_template(
                &emulator,
                addressed_membership,
                addressed_template,
                json!({ "description": "moved" }),
            )
            .await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected 404, got {status} with {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {refused}"
            );
        }

        // Nothing moved: the template still reports the description it was created with,
        // through the collaboration too.
        let (status, body) =
            get_collaboration_analysis_template(&emulator, &collaboration_id, &arn).await;
        assert_eq!(status, 200, "the held template answered {body}");
        assert_eq!(
            body["collaborationAnalysisTemplate"]["description"].as_str(),
            Some("kept"),
            "expected the refused updates to have changed nothing, got {body}"
        );
    }

    /// `DELETE /memberships/{membershipIdentifier}/analysistemplates/{analysisTemplateIdentifier}`.
    async fn delete_analysis_template(
        emulator: &Emulator,
        membership_id: &str,
        template_id: &str,
    ) -> (u16, Value) {
        emulator
            .cleanrooms(
                "DELETE",
                &format!("/memberships/{membership_id}/analysistemplates/{template_id}"),
                None,
            )
            .await
    }

    /// A `SyntheticDataParameters` the model admits: `MLSyntheticDataParameters$epsilon`
    /// (range 0.0001..10), `maxMembershipInferenceAttackScore` (range 0.5..1) and the
    /// smallest `ColumnClassificationDetails$columnMapping` the model allows (len 5..1000),
    /// carrying both `SyntheticDataColumnType` values.
    fn synthetic_data_parameters() -> Value {
        let columns: Vec<Value> = ["age", "income", "region", "clicks", "converted"]
            .iter()
            .enumerate()
            .map(|(index, name)| {
                json!({
                    "columnName": name,
                    "columnType": if index < 2 { "NUMERICAL" } else { "CATEGORICAL" },
                    "isPredictiveValue": index == 4,
                })
            })
            .collect();
        json!({
            "mlSyntheticDataParameters": {
                "epsilon": 1.5,
                "maxMembershipInferenceAttackScore": 0.75,
                "columnClassification": { "columnMapping": columns },
            }
        })
    }

    /// Every template id the collaboration listing reports, in the order it pages them.
    async fn listed_collaboration_template_ids(
        emulator: &Emulator,
        case: &str,
        collaboration_id: &str,
    ) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let query = match token.as_deref() {
                // One row per page, so a deletion is walked through the tokens too.
                Some(token) => format!("maxResults=1&nextToken={token}"),
                None => "maxResults=1".to_string(),
            };
            let (status, body) =
                list_collaboration_analysis_templates(emulator, collaboration_id, &query).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected ListCollaborationAnalysisTemplates 200, got {status} with {body}"
            );
            let page = body["collaborationAnalysisTemplateSummaries"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            for summary in &page {
                ids.push(summary["id"].as_str().unwrap_or_default().to_string());
            }
            token = body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                return ids;
            }
        }
    }

    /// RULE: the collaboration listing reports exactly the templates the collaboration
    /// holds when the call is made — a template deleted through the membership that
    /// created it leaves the listing while every other row keeps its creation order — and
    /// each summary's `isSyntheticData` follows whether the template it projects carries
    /// `syntheticDataParameters`.
    ///
    /// The rows differ along what the rule generalises over: WHICH of the collaboration's
    /// templates is deleted (first, middle or last in creation order) and which position
    /// the synthetic-data template holds, so the summary flag differs within every page.
    #[tokio::test]
    async fn the_collaboration_listing_reports_what_the_collaboration_still_holds() {
        // (row label, index of the template this row deletes, index of the template
        // created with synthetic-data parameters).
        let rows: [(&str, usize, usize); 4] = [
            ("the first of three", 0, 0),
            ("the middle of three", 1, 2),
            ("the last of three", 2, 1),
            ("none of the three", 3, 0),
        ];

        for (case, deleted_index, synthetic_index) in rows {
            let emulator = Emulator::new();
            let (collaboration_id, membership_id) =
                collaboration_and_membership(&emulator, "cat-held-collab").await;

            let mut created: Vec<Value> = Vec::new();
            for index in 0..3usize {
                let mut body = json!({
                    "name": format!("held_{index}"),
                    "format": "SQL",
                    "source": { "text": format!("SELECT id FROM source_{index}") },
                });
                if index == synthetic_index {
                    body["syntheticDataParameters"] = synthetic_data_parameters();
                }
                created.push(create_template(&emulator, &membership_id, body).await);
            }

            // Before any deletion the listing is the collaboration's templates in creation
            // order, each flagged by what it carries.
            let before = listed_collaboration_template_ids(&emulator, case, &collaboration_id).await;
            let all_ids: Vec<String> = created
                .iter()
                .map(|template| template["id"].as_str().unwrap_or_default().to_string())
                .collect();
            assert_eq!(
                before, all_ids,
                "case {case:?}: expected every created template in creation order, got {before:?}"
            );

            if let Some(target) = created.get(deleted_index) {
                let target_id = target["id"].as_str().unwrap_or_default().to_string();
                let target_arn = target["arn"].as_str().unwrap_or_default().to_string();
                let (status, deleted) =
                    delete_analysis_template(&emulator, &membership_id, &target_id).await;
                assert_eq!(
                    status, 204,
                    "case {case:?}: expected DeleteAnalysisTemplate 204, got {status} with {deleted}"
                );

                // The deleted template is reachable through neither collaboration-scoped
                // read.
                let (status, refused) =
                    get_collaboration_analysis_template(&emulator, &collaboration_id, &target_arn)
                        .await;
                assert_eq!(
                    status, 404,
                    "case {case:?}: expected the deleted template to be gone, got {status} with {refused}"
                );
                assert_eq!(
                    error_code(&refused),
                    "ResourceNotFoundException",
                    "case {case:?}: expected ResourceNotFoundException, got {refused}"
                );
            }

            let expected_ids: Vec<String> = all_ids
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != deleted_index)
                .map(|(_, id)| id.clone())
                .collect();
            let after = listed_collaboration_template_ids(&emulator, case, &collaboration_id).await;
            assert_eq!(
                after, expected_ids,
                "case {case:?}: expected the surviving templates in creation order {expected_ids:?}, got {after:?}"
            );

            // Each surviving summary still projects its stored template, synthetic-data
            // flag included.
            let (status, body) =
                list_collaboration_analysis_templates(&emulator, &collaboration_id, "").await;
            assert_eq!(status, 200, "case {case:?}: the whole listing answered {body}");
            let summaries = body["collaborationAnalysisTemplateSummaries"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            for summary in &summaries {
                let id = summary["id"].as_str().unwrap_or_default();
                let index = all_ids
                    .iter()
                    .position(|created_id| created_id == id)
                    .unwrap_or_else(|| panic!("case {case:?}: unlisted id {id} in {body}"));
                assert_eq!(
                    summary["isSyntheticData"].as_bool(),
                    Some(index == synthetic_index),
                    "case {case:?}: isSyntheticData of {id} follows its syntheticDataParameters, got {summary}"
                );
                assert_eq!(
                    summary["name"].as_str(),
                    created[index]["name"].as_str(),
                    "case {case:?}: expected the summary of {id} to project the stored template {}, got {summary}",
                    created[index]
                );
            }
        }
    }

    /// RULE: a `nextToken` no call of this listing handed out resumes nothing — HTTP 400
    /// `ValidationException` naming the member it is about — and a request refused this
    /// way reports nothing about the collaboration and changes nothing, so the listing
    /// afterwards is what it was before.
    ///
    /// The rows span the ways a token can name no row of this listing: one that is not a
    /// token this service encodes at all, one naming an id nothing minted, and one handed
    /// out by the listing of ANOTHER collaboration.
    #[tokio::test]
    async fn a_next_token_this_listing_never_handed_out_is_refused() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "cat-token-collab").await;
        let (other_collaboration, other_membership) =
            collaboration_and_membership(&emulator, "cat-token-collab-other").await;

        for index in 0..2usize {
            create_template(
                &emulator,
                &membership_id,
                json!({
                    "name": format!("paged_{index}"),
                    "format": "SQL",
                    "source": { "text": format!("SELECT id FROM source_{index}") },
                }),
            )
            .await;
        }
        let elsewhere = create_template(
            &emulator,
            &other_membership,
            json!({
                "name": "elsewhere",
                "format": "SQL",
                "source": { "text": "SELECT id FROM other_source" },
            }),
        )
        .await;

        let held = listed_collaboration_template_ids(&emulator, "before", &collaboration_id).await;

        // (row label, the `nextToken` the request carries).
        let rows: Vec<(&str, String)> = vec![
            ("not a token this service encodes", "nottoken".to_string()),
            (
                "a token naming an id nothing minted",
                crate::state::encode_page_token("00000000-0000-4000-8000-000000000000"),
            ),
            (
                "a token naming a template of another collaboration",
                crate::state::encode_page_token(elsewhere["id"].as_str().unwrap_or_default()),
            ),
        ];

        for (case, token) in &rows {
            let (status, refused) = list_collaboration_analysis_templates(
                &emulator,
                &collaboration_id,
                &format!("nextToken={token}"),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {refused}"
            );
            assert_eq!(
                refused["fieldList"][0]["name"].as_str(),
                Some("nextToken"),
                "case {case:?}: the refusal must name the member it is about, got {refused}"
            );
            assert!(
                error_message(&refused).contains("nextToken"),
                "case {case:?}: expected the message to name nextToken, got {:?}",
                error_message(&refused)
            );
        }

        // The other collaboration's token resumes ITS listing, so the refusals above are
        // about the row the token names and not about the token's form.
        let (status, body) = list_collaboration_analysis_templates(
            &emulator,
            &other_collaboration,
            &format!(
                "nextToken={}",
                crate::state::encode_page_token(elsewhere["id"].as_str().unwrap_or_default())
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "the other collaboration's own token must resume its listing, got {status} with {body}"
        );

        // Every refusal left the listing as it was.
        let after = listed_collaboration_template_ids(&emulator, "after", &collaboration_id).await;
        assert_eq!(
            after, held,
            "expected the refused requests to have changed nothing, got {after:?}"
        );
    }

    /// `POST /collaborations/{collaborationIdentifier}/batch-analysistemplates`.
    async fn batch_get_collaboration_analysis_templates(
        emulator: &Emulator,
        collaboration_id: &str,
        template_arns: &[String],
    ) -> (u16, Value) {
        emulator
            .cleanrooms(
                "POST",
                &format!("/collaborations/{collaboration_id}/batch-analysistemplates"),
                Some(json!({ "analysisTemplateArns": template_arns })),
            )
            .await
    }

    /// One row of the batched-read table: the ARNs one request names, and what its answer
    /// must carry as templates and as error rows — each in the order the request names
    /// them.
    struct BatchCase {
        case: &'static str,
        requested: Vec<String>,
        templates: Vec<String>,
        errors: Vec<String>,
    }

    /// The `arn` of every row of a batched answer's list, in the order the answer carries
    /// them.
    fn arns_of(rows: &Value) -> Vec<String> {
        rows.as_array()
            .map(|rows| rows.iter().map(|row| at(row, "/arn").to_string()).collect())
            .unwrap_or_default()
    }

    /// RULE: a batched collaboration-scoped read answers EVERY ARN the request names — the
    /// template projected onto the collaboration shape for each ARN that names a template
    /// of the collaboration in the path, and an error row carrying that ARN, the HTTP
    /// status the single read of it is refused with and the same not-found sentence that
    /// refusal states, for each ARN that names none — so a row that resolves to nothing is
    /// reported beside the found templates instead of refusing the call.
    ///
    /// The rows differ along what the rule generalises over: how many ARNs are asked for
    /// (one, every held one, and the model's maximum of ten), the order they are asked in,
    /// the mix of found and missing ARNs, and the ways an ARN can name no template of the
    /// collaboration (another collaboration's template, an id nothing minted, a held
    /// template under another membership segment).
    #[tokio::test]
    async fn the_batched_collaboration_read_answers_every_requested_arn() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "cat-batch-collab").await;
        let (other_collaboration, other_membership) =
            collaboration_and_membership(&emulator, "cat-batch-collab-other").await;

        // Three templates of the collaboration in the path, differing in format, in the
        // form of their source and in whether they carry a description — so no row of the
        // answer is the same projection twice.
        let first = create_template(
            &emulator,
            &membership_id,
            json!({
                "name": "batch_first",
                "format": "SQL",
                "description": "the first of the batch",
                "source": { "text": "SELECT id FROM sales_source" },
            }),
        )
        .await;
        let second = create_template(
            &emulator,
            &membership_id,
            json!({
                "name": "batch_second",
                "format": "SQL",
                "source": { "text": "SELECT country, SUM(total) FROM sales_source GROUP BY country" },
            }),
        )
        .await;
        let third = create_template(
            &emulator,
            &membership_id,
            json!({
                "name": "batch_third",
                "format": "SQL",
                "description": "the third of the batch",
                "source": { "text": "SELECT id FROM sales_source WHERE total > :floor" },
                "analysisParameters": [{ "name": "floor", "type": "INTEGER" }],
            }),
        )
        .await;
        let elsewhere = create_template(
            &emulator,
            &other_membership,
            json!({
                "name": "batch_elsewhere",
                "format": "SQL",
                "source": { "text": "SELECT id FROM other_source" },
            }),
        )
        .await;

        let arn_of = |template: &Value| template["arn"].as_str().unwrap_or_default().to_string();
        let (held_first, held_second, held_third) =
            (arn_of(&first), arn_of(&second), arn_of(&third));
        let elsewhere_arn = arn_of(&elsewhere);

        let account = ::engine::emulator_account_id();
        // An ARN of the same form every template of this service carries, with an id no
        // create minted.
        let unminted = |suffix: &str| {
            format!(
                "arn:aws:cleanrooms:us-east-1:{account}:membership/{membership_id}/analysistemplate/00000000-0000-4000-8000-0000000000{suffix}"
            )
        };
        // The first held template's id under ANOTHER membership: a well-formed ARN this
        // service minted for nothing.
        let wrong_membership = format!(
            "arn:aws:cleanrooms:us-east-1:{account}:membership/{other_membership}/analysistemplate/{}",
            at(&first, "/id")
        );

        // Ten ARNs, the maximum `analysisTemplateArns` accepts (len 1..10): the three held
        // templates and seven that name nothing.
        let mut ten = vec![held_first.clone(), held_second.clone(), held_third.clone()];
        for suffix in ["01", "02", "03", "04", "05", "06", "07"] {
            ten.push(unminted(suffix));
        }

        let all_held = vec![held_first.clone(), held_second.clone(), held_third.clone()];
        let reversed = vec![held_third.clone(), held_second.clone(), held_first.clone()];
        let every_miss = vec![
            unminted("00"),
            elsewhere_arn.clone(),
            wrong_membership.clone(),
        ];
        let rows = vec![
            BatchCase {
                case: "one held ARN",
                requested: vec![held_second.clone()],
                templates: vec![held_second.clone()],
                errors: vec![],
            },
            BatchCase {
                case: "every held ARN",
                requested: all_held.clone(),
                templates: all_held.clone(),
                errors: vec![],
            },
            BatchCase {
                case: "the held ARNs in reverse order",
                requested: reversed.clone(),
                templates: reversed,
                errors: vec![],
            },
            BatchCase {
                case: "a held ARN and an id nothing minted",
                requested: vec![held_first.clone(), unminted("00")],
                templates: vec![held_first.clone()],
                errors: vec![unminted("00")],
            },
            BatchCase {
                case: "a template of another collaboration",
                requested: vec![elsewhere_arn.clone()],
                templates: vec![],
                errors: vec![elsewhere_arn.clone()],
            },
            BatchCase {
                case: "every way an ARN names no template of this collaboration",
                requested: every_miss.clone(),
                templates: vec![],
                errors: every_miss,
            },
            BatchCase {
                case: "the maximum of ten ARNs",
                requested: ten.clone(),
                templates: all_held.clone(),
                errors: ten[3..].to_vec(),
            },
        ];

        for BatchCase {
            case,
            requested,
            templates: expected_templates,
            errors: expected_errors,
        } in &rows
        {
            let (status, answer) =
                batch_get_collaboration_analysis_templates(&emulator, &collaboration_id, requested)
                    .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {answer}"
            );
            assert_eq!(
                &arns_of(&answer["collaborationAnalysisTemplates"]),
                expected_templates,
                "case {case:?}: expected the templates {expected_templates:?}, got {answer}"
            );
            assert_eq!(
                &arns_of(&answer["errors"]),
                expected_errors,
                "case {case:?}: expected error rows for {expected_errors:?}, got {answer}"
            );

            for (index, missing) in expected_errors.iter().enumerate() {
                let error = &answer["errors"][index];
                // The row's code is the HTTP status the SINGLE read of that same ARN is
                // refused with, in decimal — read off that single read rather than
                // restated here.
                let (refused_status, refused) =
                    get_collaboration_analysis_template(&emulator, &collaboration_id, missing).await;
                assert_eq!(
                    refused_status, 404,
                    "case {case:?}: the single read of {missing} answered {refused_status} with \
                     {refused}"
                );
                assert_eq!(
                    at(error, "/code"),
                    refused_status.to_string(),
                    "case {case:?}: expected the code {refused_status} for {missing}, got {error}"
                );
                let expected = format!(
                    "No analysis template found with ARN {missing} for collaboration {collaboration_id}"
                );
                assert_eq!(
                    at(error, "/message"),
                    expected,
                    "case {case:?}: expected {expected:?} for {missing}, got {error}"
                );
            }

            // Every reported template is the SAME projection the single read answers for
            // that ARN, so the batch reports no resource a second way.
            for (index, found) in expected_templates.iter().enumerate() {
                let (status, single) =
                    get_collaboration_analysis_template(&emulator, &collaboration_id, found).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the single read of {found} answered {status} with {single}"
                );
                assert_eq!(
                    answer["collaborationAnalysisTemplates"][index],
                    single["collaborationAnalysisTemplate"],
                    "case {case:?}: the batched row for {found} must equal the single read, got {}",
                    answer["collaborationAnalysisTemplates"][index]
                );
            }
        }

        // One ARN past the maximum the model accepts, and none at all, are refused by the
        // modelled constraint (`analysisTemplateArns`, len 1..10) rather than answered.
        let mut eleven = ten.clone();
        eleven.push(unminted("08"));
        for (case, requested) in [
            ("no ARNs at all", Vec::new()),
            ("one ARN past the maximum of ten", eleven),
        ] {
            let (status, refused) =
                batch_get_collaboration_analysis_templates(&emulator, &collaboration_id, &requested)
                    .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {refused}"
            );
        }

        // A collaboration the caller is not a party to refuses the whole batched call, the
        // same way every collaboration-scoped read of this service refuses one.
        let (status, refused) = batch_get_collaboration_analysis_templates(
            &emulator,
            "00000000-0000-0000-0000-000000000000",
            std::slice::from_ref(&held_first),
        )
        .await;
        assert_eq!(
            status, 403,
            "a collaboration the caller is not a party to: expected 403, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "AccessDeniedException",
            "a collaboration the caller is not a party to: expected AccessDeniedException, got {refused}"
        );

        // The batched reads reported the collaboration's templates and changed nothing:
        // the other collaboration still holds its own, and this one still holds three.
        let (status, listed) =
            list_collaboration_analysis_templates(&emulator, &collaboration_id, "").await;
        assert_eq!(
            status, 200,
            "the listing after the batched reads answered {status} with {listed}"
        );
        assert_eq!(
            listed["collaborationAnalysisTemplateSummaries"]
                .as_array()
                .map(Vec::len),
            Some(3),
            "expected the batched reads to have changed nothing, got {listed}"
        );
        let (status, still_there) =
            get_collaboration_analysis_template(&emulator, &other_collaboration, &elsewhere_arn)
                .await;
        assert_eq!(
            status, 200,
            "the other collaboration's template must survive every batched read, got {status} \
             with {still_there}"
        );
    }
}
