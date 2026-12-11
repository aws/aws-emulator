// SPDX-License-Identifier: CC0-1.0

//! The ID NAMESPACE ASSOCIATIONS a membership holds, and the Entity Resolution ID
//! namespace each one references.
//!
//! An association is created FROM a reference to a resource another service owns:
//! `IdNamespaceAssociationInputReferenceConfig$inputReferenceArn` is "the Amazon Resource
//! Name (ARN) of the Entity Resolution resource that is being associated to the
//! collaboration"
//! (`smithy_query(query="shape",shape="IdNamespaceAssociationInputReferenceConfig")`), and
//! the association's `inputReferenceProperties` — its `idNamespaceType` and the ID mapping
//! workflows it supports — are PROPERTIES OF THAT NAMESPACE rather than values a caller
//! sends. So the reference is resolved where the namespace lives
//! ([`referenced_id_namespace`], over Entity Resolution's own store), and a reference that
//! resolves to nothing is refused before anything is minted: an association whose namespace
//! does not exist would report properties nothing holds.
//!
//! What is stored is the modelled [`IdNamespaceAssociation`] as-is, like every other
//! association of this service: each of its members is absolute. The one fact the modelled
//! shape has no member for is the ACCOUNT that created it, which the collaboration-scoped
//! projections report (`CollaborationIdNamespaceAssociation$creatorAccountId`), so the
//! record carries it beside the association.

use super::*;

use crate::ops::types::{
    CollaborationIdNamespaceAssociation, CollaborationIdNamespaceAssociationSummary,
    IdNamespaceAssociation, IdNamespaceAssociationInputReferenceProperties,
    IdNamespaceAssociationInputReferencePropertiesSummary,
};

/// The largest number of ID namespace associations the store holds, for the same reason as
/// [`MAX_COLLABORATIONS`]: `CreateIdNamespaceAssociation` is the only operation that adds
/// one and past the cap the service answers the `ServiceQuotaExceededException` (HTTP 402)
/// it declares. The number is the EMULATOR's own bound, not a published AWS default.
pub const MAX_ID_NAMESPACE_ASSOCIATIONS: usize = 5_000;

/// The resource type a 404 about the referenced Entity Resolution ID namespace reports,
/// named the same way as [`RESOURCE_TYPE_ANALYSIS_TEMPLATE`]:
/// `ResourceNotFoundException$resourceType` is required and the model's `ResourceType`
/// catalog (CONFIGURED_TABLE | COLLABORATION | MEMBERSHIP |
/// CONFIGURED_TABLE_ASSOCIATION) names no ID namespace, so the member reports the type of
/// the resource that was not found rather than one of the four that is not it.
pub const RESOURCE_TYPE_ID_NAMESPACE: &str = "ID_NAMESPACE";

/// The action a referenced ID namespace is resolved by — the Entity Resolution read that
/// answers whether a namespace ARN names anything — as a refusal about such a reference
/// names it.
pub const ID_NAMESPACE_READ_ACTION: &str = "entityresolution:GetIdNamespace";

/// How this service states that a resource of ANOTHER service, named by ARN in the request,
/// does not exist: the ARN that resolved to nothing and the action it was resolved by.
pub fn referenced_resource_not_found_message(resource_arn: &str, action: &str) -> String {
    format!("The resource ARN: {resource_arn} does not exist for operation: {action}.")
}

/// What the service says when the ID namespace association a request addresses is not one
/// the collaboration in its path holds.
///
/// The two variable parts are the identifiers the REQUEST carried: an association belongs to
/// exactly one collaboration, so the refusal names the pair that resolved to nothing —
/// worded like the other association-scoped miss of this service
/// ([`configured_table_association_not_found_message`]), which names the same kind of miss.
pub fn id_namespace_association_not_found_in_collaboration_message(
    association_id: &str,
    collaboration_id: &str,
) -> String {
    format!(
        "ID namespace association {association_id} not found in collaboration {collaboration_id}"
    )
}

/// `arn:aws:cleanrooms:<region>:<account>:membership/<membership id>/idnamespaceassociation/<id>`,
/// the form the model's `IdNamespaceAssociationArn` pattern declares — an association is a
/// sub-resource of the membership it was created under, so its ARN is nested in that
/// membership's.
pub fn id_namespace_association_arn(region: &str, membership_id: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("membership/{membership_id}/idnamespaceassociation/{id}"),
    )
}

/// One ID namespace association as `CreateIdNamespaceAssociation` recorded it.
#[derive(Debug, Clone)]
pub struct IdNamespaceAssociationRecord {
    /// The modelled shape, stored as-is: every one of its members is absolute, so a read
    /// reports it without deriving anything.
    pub association: IdNamespaceAssociation,
    /// The account whose call created it — the member of the collaboration that associated
    /// its own namespace, which is what the collaboration-scoped reads report.
    pub creator_account_id: String,
}

/// The message `CreateIdNamespaceAssociation` reports when the membership already holds an
/// association under the name the request carries.
///
/// The name identifies an association within its membership, so the conflict is reported as
/// the stored association already existing in that membership — in the one sentence every
/// membership-scoped create of this service reports
/// ([`resource_exists_in_membership_message`]), with the id the service minted for the
/// association that is in the way read from the store.
pub fn id_namespace_association_exists_message(association_id: &str, membership_id: &str) -> String {
    resource_exists_in_membership_message(
        &format!("ID namespace association with id: {association_id}"),
        membership_id,
    )
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The association `membership_id` holds under `name`, if any. The name is the label a
    /// membership's associations are told apart by, so two of one membership cannot share
    /// one.
    pub fn id_namespace_association_named(
        &self,
        membership_id: &str,
        name: &str,
    ) -> Option<&IdNamespaceAssociationRecord> {
        let id = self
            .id_namespace_association_by_name
            .get(&(membership_id.to_string(), name.to_string()))?;
        self.id_namespace_associations.get(id)
    }

    /// The association `id` names, scoped to `collaboration_id`: an association belongs to
    /// exactly one collaboration (through the membership it was created under), so one of
    /// another collaboration names nothing here.
    pub fn id_namespace_association_in_collaboration(
        &self,
        collaboration_id: &str,
        id: &str,
    ) -> Option<&IdNamespaceAssociationRecord> {
        self.id_namespace_associations
            .get(id)
            .filter(|held| held.association.collaboration_id == collaboration_id)
    }

    /// Every association of `collaboration_id` in creation order — the order a listing
    /// pages in.
    pub fn id_namespace_associations_of_collaboration(
        &self,
        collaboration_id: &str,
    ) -> Vec<&IdNamespaceAssociationRecord> {
        self.id_namespace_association_order
            .iter()
            .filter_map(|id| self.id_namespace_associations.get(id))
            .filter(|held| held.association.collaboration_id == collaboration_id)
            .collect()
    }

    /// Store `record` and index it by the name its membership holds it under.
    pub fn insert_id_namespace_association(&mut self, record: IdNamespaceAssociationRecord) {
        let id = record.association.id.clone();
        self.id_namespace_association_by_name.insert(
            (
                record.association.membership_id.clone(),
                record.association.name.clone(),
            ),
            id.clone(),
        );
        self.id_namespace_associations.insert(id.clone(), record);
        self.id_namespace_association_order.push(id);
    }

    /// Drop every ID namespace association of `membership_id` — the records, their order
    /// entries, their name index entries and their tags.
    ///
    /// An association is a sub-resource of ONE membership (every operation that addresses
    /// one by its membership does so under that membership), so it is not reachable once
    /// the membership is gone: it goes with it rather than staying behind, counting against
    /// the store's cap, holding its tags alive and being served by a collaboration-scoped
    /// listing. The same rule the configured table associations of a membership follow
    /// ([`Self::remove_configured_table_associations_of`]).
    pub fn remove_id_namespace_associations_of(&mut self, membership_id: &str) {
        let ids: Vec<String> = self
            .id_namespace_associations
            .values()
            .filter(|held| held.association.membership_id == membership_id)
            .map(|held| held.association.id.clone())
            .collect();
        for id in ids {
            if let Some(held) = self.id_namespace_associations.remove(&id) {
                self.tags.remove(&held.association.arn);
            }
            self.id_namespace_association_order.retain(|held| held != &id);
        }
        self.id_namespace_association_by_name
            .retain(|(membership, _), _| membership != membership_id);
    }
}

/// The modelled `CollaborationIdNamespaceAssociation` for a stored association: the same
/// resource projected onto the collaboration-scoped shape, which drops the membership
/// members and adds the account that created it.
pub fn collaboration_id_namespace_association_view(
    record: &IdNamespaceAssociationRecord,
) -> CollaborationIdNamespaceAssociation {
    let association = &record.association;
    CollaborationIdNamespaceAssociation {
        id: association.id.clone(),
        arn: association.arn.clone(),
        collaboration_id: association.collaboration_id.clone(),
        collaboration_arn: association.collaboration_arn.clone(),
        name: association.name.clone(),
        description: association.description.clone(),
        creator_account_id: record.creator_account_id.clone(),
        create_time: association.create_time,
        update_time: association.update_time,
        input_reference_config: association.input_reference_config.clone(),
        input_reference_properties: association.input_reference_properties.clone(),
        id_mapping_config: association.id_mapping_config.clone(),
    }
}

/// The modelled `CollaborationIdNamespaceAssociationSummary` for a stored association —
/// the same projection as [`collaboration_id_namespace_association_view`], onto the summary
/// shape, whose `inputReferenceProperties` carries the namespace type alone.
pub fn collaboration_id_namespace_association_summary(
    record: &IdNamespaceAssociationRecord,
) -> CollaborationIdNamespaceAssociationSummary {
    let association = &record.association;
    CollaborationIdNamespaceAssociationSummary {
        arn: association.arn.clone(),
        create_time: association.create_time,
        id: association.id.clone(),
        update_time: association.update_time,
        collaboration_arn: association.collaboration_arn.clone(),
        collaboration_id: association.collaboration_id.clone(),
        creator_account_id: record.creator_account_id.clone(),
        input_reference_config: association.input_reference_config.clone(),
        name: association.name.clone(),
        description: association.description.clone(),
        input_reference_properties: IdNamespaceAssociationInputReferencePropertiesSummary {
            id_namespace_type: association
                .input_reference_properties
                .id_namespace_type
                .clone(),
        },
    }
}

/// The properties of the Entity Resolution ID namespace `input_reference_arn` names, or
/// `None` when that ARN names no namespace Entity Resolution holds.
///
/// Asked of the service that OWNS the namespace, through its own state accessor — the same
/// records its `GetIdNamespace` serves — so a reference resolves here exactly when that read
/// would resolve it, and no second copy of the namespace catalog is kept beside it. An ARN
/// names a namespace only when it is EXACTLY the ARN Entity Resolution minted for it, so one
/// differing in any segment names nothing rather than matching the local record of the same
/// name.
///
/// The `idNamespaceType` reported is the namespace's own `type`, and one
/// `idMappingWorkflowsSupported` entry is reported per ID mapping workflow the namespace
/// declares, carrying that workflow's `idMappingType` and, where the namespace names a
/// provider service for it, that provider's ARN.
pub fn referenced_id_namespace<Eng: Send + Sync + 'static>(
    engine: &Eng,
    input_reference_arn: &str,
) -> Option<IdNamespaceAssociationInputReferenceProperties> {
    let namespaces =
        ::service_com_amazonaws_entityresolution_awsveniceservice::state::service_state(engine)?;
    let store = namespaces.lock();
    let held = store
        .id_namespaces
        .values()
        .find(|namespace| namespace.id_namespace_arn == input_reference_arn)?;
    Some(IdNamespaceAssociationInputReferenceProperties {
        id_namespace_type: held.r#type.clone(),
        id_mapping_workflows_supported: held
            .id_mapping_workflow_properties
            .iter()
            .flatten()
            .map(id_mapping_workflow_supported)
            .collect(),
    })
}

/// The member of `IdMappingWorkflowsSupported` one declared ID mapping workflow of the
/// referenced namespace is reported as.
///
/// The list's member is a `Document` (`smithy_query(query="shape",
/// shape="IdMappingWorkflowsSupported")`), so the entry carries the workflow's own fields
/// as the namespace declared them, under the names Entity Resolution's own shape gives them
/// (`IdNamespaceIdMappingWorkflowProperties`: `idMappingType`, and `providerProperties`'
/// required `providerServiceArn`).
fn id_mapping_workflow_supported(
    properties: &::service_com_amazonaws_entityresolution_awsveniceservice::ops::types::IdNamespaceIdMappingWorkflowProperties,
) -> ::aws_smithy_types::Document {
    let mut entry: HashMap<String, ::aws_smithy_types::Document> = HashMap::new();
    entry.insert(
        "idMappingType".to_string(),
        ::aws_smithy_types::Document::String(properties.id_mapping_type.clone()),
    );
    if let Some(provider) = properties.provider_properties.as_ref() {
        entry.insert(
            "providerServiceArn".to_string(),
            ::aws_smithy_types::Document::String(provider.provider_service_arn.clone()),
        );
    }
    ::aws_smithy_types::Document::Object(entry)
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::state::test_emulator::{at, error_code, error_message, Emulator};

    /// Every `IdNamespaceType` the model declares
    /// (`smithy_query(query="shape",shape="IdNamespaceType")`: SOURCE | TARGET), so the
    /// table below spans the catalog rather than the one value the issue cited.
    const ALL_ID_NAMESPACE_TYPES: [&str; 2] = ["SOURCE", "TARGET"];

    /// Every `IdMappingType` Entity Resolution declares for a namespace's ID mapping
    /// workflow (`smithy_query(query="shape",shape="IdMappingType")` on that model:
    /// PROVIDER | RULE_BASED).
    const ALL_ID_MAPPING_TYPES: [&str; 2] = ["RULE_BASED", "PROVIDER"];

    /// A collaboration and a membership in it, as every row below needs.
    async fn collaboration_and_membership(emulator: &Emulator, name: &str) -> (String, String) {
        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "namespace-owner",
                    "creatorMemberAbilities": ["CAN_QUERY", "CAN_RECEIVE_RESULTS"],
                    "members": [],
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateCollaboration({name:?}) answered {collaboration}"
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
        assert_eq!(status, 200, "CreateMembership answered {membership}");
        let membership_id = at(&membership, "/membership/id").to_string();
        (collaboration_id, membership_id)
    }

    /// Create one Entity Resolution ID namespace, in the service that owns it, and answer
    /// the ARN it minted.
    async fn id_namespace(
        emulator: &Emulator,
        name: &str,
        namespace_type: &str,
        workflows: Option<Value>,
    ) -> String {
        let mut body = json!({ "idNamespaceName": name, "type": namespace_type });
        if let Some(workflows) = workflows {
            body["idMappingWorkflowProperties"] = workflows;
        }
        let (status, created) = emulator
            .entity_resolution("POST", "/idnamespaces", Some(body))
            .await;
        assert_eq!(
            status, 200,
            "CreateIdNamespace({name:?}) answered {created}"
        );
        at(&created, "/idNamespaceArn").to_string()
    }

    /// The create request associating `arn` under `name`.
    fn association(name: &str, arn: &str) -> Value {
        json!({
            "name": name,
            "inputReferenceConfig": {
                "inputReferenceArn": arn,
                "manageResourcePolicies": true,
            },
        })
    }

    /// The associations the collaboration-scoped listing serves, by id.
    async fn listed(emulator: &Emulator, collaboration_id: &str) -> Vec<Value> {
        let (status, body) = emulator
            .cleanrooms(
                "GET",
                &format!("/collaborations/{collaboration_id}/idnamespaceassociations"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "ListCollaborationIdNamespaceAssociations answered {body}"
        );
        body.pointer("/collaborationIdNamespaceAssociationSummaries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// RULE: a create whose reference names a resource of another service that does not
    /// exist is refused with the not-found that service's read answers — HTTP 404,
    /// `ResourceNotFoundException`, naming the ARN and the read it was resolved by — and
    /// nothing is stored for it. The rows span the ways an ARN can name no namespace: a name
    /// nothing created, and the ARN of a namespace that DOES exist with another region or
    /// another account in it.
    #[tokio::test]
    async fn a_reference_to_a_namespace_that_does_not_exist_is_refused() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "missing-namespace").await;
        let held = id_namespace(&emulator, "people-held", "SOURCE", None).await;

        let rows: [(&str, String); 4] = [
            (
                "a namespace name nothing created",
                held.replace("people-held", "absent-people"),
            ),
            (
                "a mistyped namespace name",
                held.replace("people-held", "people-held-2"),
            ),
            (
                "the held namespace's ARN in another region",
                held.replace("us-east-1", "eu-west-1"),
            ),
            (
                "the held namespace's ARN in another account",
                held.replace(::engine::emulator_account_id(), "210987654321"),
            ),
        ];

        for (label, arn) in rows {
            let (status, answered) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/idnamespaceassociations"),
                    Some(association("people-link", &arn)),
                )
                .await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {label:?}: expected ResourceNotFoundException, got {code:?}"
            );
            let stated = error_message(&answered);
            let expected = super::referenced_resource_not_found_message(
                &arn,
                super::ID_NAMESPACE_READ_ACTION,
            );
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                emulator
                    .store()
                    .lock()
                    .id_namespace_associations
                    .is_empty(),
                "case {label:?}: a refused create must store nothing"
            );
            assert!(
                listed(&emulator, &collaboration_id).await.is_empty(),
                "case {label:?}: a refused create must leave the collaboration with no \
                 associations"
            );
        }
    }

    /// One row of the resolving-reference table: the namespace to create in Entity
    /// Resolution and the properties the association must then report for it.
    struct Held {
        label: &'static str,
        namespace: &'static str,
        namespace_type: &'static str,
        workflows: Option<Value>,
        supported: Vec<&'static str>,
    }

    /// RULE: a create whose reference resolves stores the association and reports the
    /// REFERENCED namespace's own properties, and every read of the collaboration serves
    /// that stored record. The rows span the namespace type catalog and the ID mapping
    /// workflow forms a namespace can declare (none, rule-based, provider-based).
    #[tokio::test]
    async fn a_reference_that_resolves_is_associated_and_read_back() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "held-namespaces").await;

        let rows = [
            Held {
                label: "a source namespace declaring no workflow",
                namespace: "people-source",
                namespace_type: ALL_ID_NAMESPACE_TYPES[0],
                workflows: None,
                supported: vec![],
            },
            Held {
                label: "a target namespace declaring a rule-based workflow",
                namespace: "people-target",
                namespace_type: ALL_ID_NAMESPACE_TYPES[1],
                workflows: Some(json!([{ "idMappingType": ALL_ID_MAPPING_TYPES[0] }])),
                supported: vec![ALL_ID_MAPPING_TYPES[0]],
            },
            Held {
                label: "a source namespace declaring a provider workflow",
                namespace: "people-provider",
                namespace_type: ALL_ID_NAMESPACE_TYPES[0],
                workflows: Some(json!([{
                    "idMappingType": ALL_ID_MAPPING_TYPES[1],
                    "providerProperties": {
                        "providerServiceArn":
                            "arn:aws:entityresolution:us-east-1::providerservice/Tester/Match",
                    },
                }])),
                supported: vec![ALL_ID_MAPPING_TYPES[1]],
            },
        ];

        let mut created: Vec<(String, String)> = Vec::new();
        for row in rows {
            let Held {
                label,
                namespace,
                namespace_type,
                workflows,
                supported,
            } = row;
            let arn = id_namespace(&emulator, namespace, namespace_type, workflows).await;
            let name = format!("link-to-{namespace}");
            let (status, answered) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/idnamespaceassociations"),
                    Some(association(&name, &arn)),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected HTTP 200, got {status}: {answered}"
            );
            for (pointer, expected) in [
                ("/idNamespaceAssociation/name", name.as_str()),
                ("/idNamespaceAssociation/membershipId", membership_id.as_str()),
                (
                    "/idNamespaceAssociation/collaborationId",
                    collaboration_id.as_str(),
                ),
                (
                    "/idNamespaceAssociation/inputReferenceConfig/inputReferenceArn",
                    arn.as_str(),
                ),
                (
                    "/idNamespaceAssociation/inputReferenceProperties/idNamespaceType",
                    namespace_type,
                ),
            ] {
                let answered_value = at(&answered, pointer);
                assert_eq!(
                    answered_value, expected,
                    "case {label:?}: expected {pointer} to be {expected:?}, got \
                     {answered_value:?}"
                );
            }
            // The supported workflows are the referenced namespace's own, one entry per
            // workflow it declares.
            let reported: Vec<String> = answered
                .pointer("/idNamespaceAssociation/inputReferenceProperties/idMappingWorkflowsSupported")
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .map(|entry| at(entry, "/idMappingType").to_string())
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                reported, supported,
                "case {label:?}: expected the supported workflows to be {supported:?}, got \
                 {reported:?}"
            );

            // Read back through the collaboration-scoped read.
            let id = at(&answered, "/idNamespaceAssociation/id").to_string();
            let (status, read) = emulator
                .cleanrooms(
                    "GET",
                    &format!(
                        "/collaborations/{collaboration_id}/idnamespaceassociations/{id}"
                    ),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: GetCollaborationIdNamespaceAssociation answered {read}"
            );
            for (pointer, expected) in [
                ("/collaborationIdNamespaceAssociation/id", id.as_str()),
                ("/collaborationIdNamespaceAssociation/name", name.as_str()),
                (
                    "/collaborationIdNamespaceAssociation/inputReferenceConfig/inputReferenceArn",
                    arn.as_str(),
                ),
                (
                    "/collaborationIdNamespaceAssociation/creatorAccountId",
                    ::engine::emulator_account_id(),
                ),
                (
                    "/collaborationIdNamespaceAssociation/arn",
                    at(&answered, "/idNamespaceAssociation/arn"),
                ),
            ] {
                let read_value = at(&read, pointer);
                assert_eq!(
                    read_value, expected,
                    "case {label:?}: expected {pointer} to be {expected:?}, got {read_value:?}"
                );
            }
            created.push((id, name));
        }

        // The listing serves every stored association of the collaboration, in creation
        // order, and nothing else.
        let summaries = listed(&emulator, &collaboration_id).await;
        let served: Vec<(String, String)> = summaries
            .iter()
            .map(|summary| (at(summary, "/id").to_string(), at(summary, "/name").to_string()))
            .collect();
        assert_eq!(
            served, created,
            "expected the listing to serve {created:?}, got {served:?}"
        );

        // The name identifies an association within its membership: a repeat create under
        // one is the conflict, not a second resource.
        let (id, name) = created[0].clone();
        let arn = at(&summaries[0], "/inputReferenceConfig/inputReferenceArn").to_string();
        let (status, answered) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idnamespaceassociations"),
                Some(association(&name, &arn)),
            )
            .await;
        assert_eq!(
            status, 409,
            "a repeat create under {name:?} must conflict, got {status}: {answered}"
        );
        let code = error_code(&answered);
        assert_eq!(
            code, "ConflictException",
            "expected ConflictException, got {code:?}"
        );
        let stated = error_message(&answered);
        let expected = super::id_namespace_association_exists_message(&id, &membership_id);
        assert_eq!(
            stated, expected,
            "expected {expected:?}, got {stated:?}"
        );
        assert_eq!(
            listed(&emulator, &collaboration_id).await.len(),
            created.len(),
            "a refused repeat create must store nothing"
        );
    }

    /// RULE: an association is a sub-resource of ONE membership, so it is not reachable
    /// once that membership is gone: deleting the membership takes its associations, their
    /// order and their tags with it, rather than leaving a record a listing would still
    /// serve.
    #[tokio::test]
    async fn the_associations_of_a_deleted_membership_go_with_it() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "deleted-membership").await;
        let arn = id_namespace(&emulator, "people-held", "SOURCE", None).await;

        let (status, created) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idnamespaceassociations"),
                Some(association("people-link", &arn)),
            )
            .await;
        assert_eq!(status, 200, "CreateIdNamespaceAssociation answered {created}");
        let association_arn = at(&created, "/idNamespaceAssociation/arn").to_string();
        assert_eq!(
            listed(&emulator, &collaboration_id).await.len(),
            1,
            "the created association must be the one listed"
        );

        // The creator's own membership cannot be deleted while its collaboration is live,
        // so the collaboration goes first.
        let (status, answered) = emulator
            .cleanrooms("DELETE", &format!("/collaborations/{collaboration_id}"), None)
            .await;
        assert_eq!(status, 204, "DeleteCollaboration answered {status}: {answered}");
        let (status, answered) = emulator
            .cleanrooms("DELETE", &format!("/memberships/{membership_id}"), None)
            .await;
        assert_eq!(status, 204, "DeleteMembership answered {status}: {answered}");

        let store = emulator.store();
        let store = store.lock();
        assert!(
            store.id_namespace_associations.is_empty()
                && store.id_namespace_association_order.is_empty()
                && store.id_namespace_association_by_name.is_empty(),
            "the association of a deleted membership must leave no record behind"
        );
        assert!(
            !store.tags.contains_key(&association_arn),
            "the association's tag entry must go with it"
        );
        assert!(
            !store.holds_resource_at_arn(&association_arn),
            "no resource may be held at {association_arn} once its membership is gone"
        );
    }

    /// RULE: a membership the caller holds no record of names no collaboration to associate
    /// into, so the create is refused with the membership not-found and stores nothing —
    /// and the collaboration-scoped reads of an association no create minted answer their
    /// own not-found.
    #[tokio::test]
    async fn an_unknown_membership_or_association_is_refused() {
        let emulator = Emulator::new();
        let (collaboration_id, _) =
            collaboration_and_membership(&emulator, "unknown-handles").await;
        let held = id_namespace(&emulator, "people-held", "TARGET", None).await;

        for membership_id in [
            "00000000-0000-0000-0000-000000000000",
            "ffffffff-ffff-ffff-ffff-ffffffffffff",
        ] {
            let (status, answered) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/idnamespaceassociations"),
                    Some(association("people-link", &held)),
                )
                .await;
            assert_eq!(
                status, 404,
                "case {membership_id:?}: expected HTTP 404, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {membership_id:?}: expected ResourceNotFoundException, got {code:?}"
            );
        }

        for association_id in [
            "00000000-0000-0000-0000-000000000000",
            "0123456f-89ab-cdef-0123-456789abcdef",
        ] {
            let (status, answered) = emulator
                .cleanrooms(
                    "GET",
                    &format!(
                        "/collaborations/{collaboration_id}/idnamespaceassociations/\
                         {association_id}"
                    ),
                    None,
                )
                .await;
            assert_eq!(
                status, 404,
                "case {association_id:?}: expected HTTP 404, got {status}: {answered}"
            );
            let stated = error_message(&answered);
            let expected = super::id_namespace_association_not_found_in_collaboration_message(
                association_id,
                &collaboration_id,
            );
            assert_eq!(
                stated, expected,
                "case {association_id:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}

