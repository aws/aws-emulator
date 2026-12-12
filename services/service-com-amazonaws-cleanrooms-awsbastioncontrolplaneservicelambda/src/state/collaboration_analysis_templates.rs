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
            validations: template.validations.clone(),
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
                "no description, then an update carrying none",
                None,
                json!({}),
                None,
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
}
