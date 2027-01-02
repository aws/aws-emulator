// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every control-plane call it serves is a management event of
//! `workspaces.amazonaws.com`, recorded in the account's event history where CloudTrail's
//! `LookupEvents` reads it.
//!
//! Every control-plane API call of an account is a management event — event history holds the
//! management calls of every service whether or not a trail exists, read-only calls included —
//! which makes the recording a property of SERVING a call and not of any one operation. So it
//! is not written per handler: the shared wrapper ([`service_common::audited_operation`]) is
//! handed the deserialized input before the handler runs, the handler's own `Result` after,
//! and the rendered response last, and this module is only what THIS service contributes to
//! each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]), which the model itself states;
//! * the Region the call was served in and the account it was served for;
//! * the request members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]);
//! * the session a call's temporary credential belongs to, so a call made with a role session
//!   is attributed to that session and to the role that issued it; and
//! * which operations REPORT state and which CHANGE it — the event's `readOnly`, the one fact
//!   a record cannot read off a request, stated per operation in [`audited_table_in`].
//!
//! The record carries as its `requestID` the id the CALLER was answered under, read off the
//! rendered response by that same layer, so a client holding a response can find the record of
//! that very call rather than guessing which record of an operation is its own.
//!
//! Every request this service claims for a modelled operation reaches one of these tables,
//! because they are the routing tables this service's definition and its
//! `Service::override_operation` seam answer with (see [`super::EmulatedService`]) — so no
//! request can be served by a path that records nothing. The six account-link operations are
//! served INSIDE the audited call behind that API's own refusal wording
//! ([`super::AccountLinkRefusal`]), so a record still reports the operation's own input and
//! outcome.
//!
//! # What is NOT recorded
//!
//! A call this emulator has not implemented answers 501 and is NOT recorded: event history is
//! the record of the calls an account's APIs actually served. Neither is a request refused
//! BEFORE it was dispatched — a member outside a modelled constraint, a body that does not
//! deserialize, a caller the IAM policies in force do not permit ([`super::authorization`]) —
//! which is answered without the typed call a record is built from ever happening.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and by
//! age, the window `LookupEvents` serves — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries.
///
/// The model's own answer and not a name assembled here: `smithy_query(query="service_info")`
/// reports `awsService.cloudTrailEventSource: workspaces.amazonaws.com` — the same
/// `<endpointPrefix>.amazonaws.com` form CloudTrail stamps on every event.
pub const EVENT_SOURCE: &str = "workspaces.amazonaws.com";

/// The Region a record names when the request carries no SigV4 credential scope to read one
/// off (an anonymous or host-routed request).
///
/// The authorization leg reads it too ([`super::authorization`]): the Region a call was signed
/// for is the Region of the resources it addresses, so one reading serves both.
pub(crate) const DEFAULT_REGION: &str = "us-east-1";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: every member whose target this model marks `@sensitive`.
///
/// Two string shapes carry that trait — `smithy_query(query="shape",
/// shape="AgenticContextBody,EnforcedPolicyBody")` reports `sensitive: true` for both — and
/// two member names target them: the document of an agentic context (`ContextBody`) and the
/// document of an enforced policy (`PolicyBody`).
///
/// The set holds MODELLED member names, so it answers for every operation and every nested
/// shape carrying a member of that name: the value on a create and the same value on the read
/// that reports it back alike.
///
/// Held to the model by `the_withheld_members_are_the_models_own_sensitive_shapes` below, so
/// a member that becomes secret later is withheld rather than recorded.
pub const SENSITIVE_MEMBERS: &[&str] = &["ContextBody", "PolicyBody"];

/// The envelope a pre-dispatch failure renders in for a request that arrived over this
/// service's `awsJson1_1` protocol, whose errors convey the fault shape in the body's
/// `__type` rather than in a header.
pub const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.1",
    errortype_header: false,
};

/// The envelope a pre-dispatch failure renders in for a request that arrived over the
/// `rpcv2Cbor` protocol this model declares beside `awsJson1_1`
/// (`smithy_query(query="service_info")` reports both).
pub const CBOR_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::RpcV2Cbor;

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
#[derive(Debug)]
pub struct WorkspacesAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> WorkspacesAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    ///
    /// The SHARED reading ([`service_common::on_behalf_of_calls::management_event_log`]), so a
    /// call recorded here lands in the very log CloudTrail's own reader serves.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for WorkspacesAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by definition,
            // so it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail of
        // the Region is logging calls of its kind; publishing it is the wrapper's. The guard
        // is BOUND rather than used as a temporary: a local is released before the handle it
        // borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(call, ::std::time::SystemTime::now(), answered_as.to_string())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the credential scope the request was
        // signed for: a directory, a WorkSpace and an IP access control group each live in
        // one Region, so a record belongs to the Region its call was signed for.
        ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
            .map_or_else(|| DEFAULT_REGION.to_string(), |scope| scope.region)
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is recorded
        // as that session — and as the role that issued it: the shared store the minting
        // service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in an
    // event's `Resources` name a resource by ARN, and a record naming a resource nothing
    // resolved would be reported to a lookup by `ResourceName` as fact — so a record of a call
    // to this service carries the call, its parameters and its outcome, and no resource list.
}

/// The kind of call one row of [`audited_table_in`] states: `reports` for an operation that
/// only REPORTS state, `mutates` for one that CHANGES what the account holds — which is the
/// event's `readOnly`, and what a lookup can filter on.
macro_rules! call_kind {
    (reports) => {
        CallKind::Reporting
    };
    (mutates) => {
        CallKind::Mutating
    };
}

/// Serve one operation of this service audited, as a call of the stated kind, behind the
/// AUTHORIZATION gate ([`super::authorization::Authorized`]).
///
/// The gate is OUTSIDE the audited call, because IAM decides a call before the service looks at
/// what the request named: a call it refuses reaches neither the operation nor the record the
/// audited wrapper writes, exactly as every other request this service refuses before dispatch.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            {
                let for_iam = ::std::sync::Arc::clone($engine);
                $table.serve_behind(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                    call_kind!($kind),
                    move |audited, _envelope| {
                        super::authorization::Authorized::new(
                            stringify!($operation),
                            super::authorization::read_document::<
                                crate::ops::$module::$operation<Eng>,
                            >,
                            for_iam,
                            ::std::boxed::Box::new(audited)
                                as ::std::boxed::Box<dyn ::smithy_server_runtime::ErasedOperation>,
                        )
                    },
                );
            }
        )*
    }};
}

/// Serve one account-link operation audited, with the audited call served INSIDE that API's
/// own refusal wording ([`super::AccountLinkRefusal`]), and both behind the AUTHORIZATION gate
/// ([`super::authorization::Authorized`]).
///
/// The wrapper stays OUTSIDE the audited call for the reason it exists: it answers a request
/// that breaks a modelled constraint before the operation runs, and such a request reached no
/// operation, so — exactly as for every other operation of this service — nothing is recorded
/// for it. A request it does not refuse is served by the audited operation, whose record
/// reports that operation's own input and outcome.
macro_rules! wire_account_link {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            {
                let for_iam = ::std::sync::Arc::clone($engine);
                $table.serve_behind(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                    call_kind!($kind),
                    move |audited, _envelope| {
                        // The AUTHORIZATION gate is outermost for these rows too: IAM decides a
                        // call before the service reads the request at all, so a caller the
                        // policies in force do not permit is told that rather than which member
                        // of its request breaks a modelled constraint.
                        super::authorization::Authorized::new(
                            stringify!($operation),
                            super::authorization::read_document::<
                                crate::ops::$module::$operation<Eng>,
                            >,
                            for_iam,
                            ::std::boxed::Box::new(super::AccountLinkRefusal::new(audited))
                                as ::std::boxed::Box<dyn ::smithy_server_runtime::ErasedOperation>,
                        )
                    },
                );
            }
        )*
    }};
}

/// The six rows of the account-link family as a list of modelled names.
macro_rules! account_link_names {
    ( $( $module:ident :: $operation:ident => $kind:ident ),* $(,)? ) => {
        &[ $( stringify!($operation) ),* ]
    };
}

/// The account-link API's operations, named ONCE: `$mac` is invoked with this list after any
/// arguments the caller passes it, so the wiring in [`audited_table_in`] and the name list
/// [`ACCOUNT_LINK_FAMILY`] that the test in `super` holds to the model are the same six rows.
macro_rules! account_link_family {
    ( $mac:ident $(, $arg:expr )* ) => {
        $mac!(
            $( $arg, )*
            accept_account_link_invitation::AcceptAccountLinkInvitation => mutates,
            create_account_link_invitation::CreateAccountLinkInvitation => mutates,
            delete_account_link_invitation::DeleteAccountLinkInvitation => mutates,
            get_account_link::GetAccountLink => reports,
            list_account_links::ListAccountLinks => reports,
            reject_account_link_invitation::RejectAccountLinkInvitation => mutates,
        )
    };
}

/// The operations served behind [`super::AccountLinkRefusal`], by modelled name — the very
/// list [`audited_table_in`] wires, read through the same macro.
pub const ACCOUNT_LINK_FAMILY: &[&str] = account_link_family!(account_link_names);

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder, rendering a pre-dispatch failure in `envelope`.
///
/// EVERY one is here — all 129 the model binds (`smithy_query(query="list_operations")`) —
/// the ones this emulator has not implemented included: a stub answers 501 and the wrapper
/// records nothing for it, so an operation implemented later is auditable the moment it
/// serves a call rather than when someone remembers to add it. The
/// `every_modelled_operation_is_served_audited` test below names every operation the model
/// declares and is what catches an omission.
///
/// The kind per row is the operation's own documented semantics, because this model marks no
/// operation `@readonly` at all (`smithy_query(query="operation",operation="DescribeIpGroups")`
/// reports no such trait): `reports` for the `Describe*`, `Get*`, `List*` and `BatchGet*`
/// readers, which answer what the account holds and change none of it, and `mutates` for every
/// operation that creates, associates, imports, migrates, modifies, registers, reboots,
/// rebuilds, restores, starts, stops, terminates, tags or removes something the account then
/// holds.
///
/// One API, two wire protocols: this service answers the same operations as `awsJson1_1` and
/// as `rpcv2Cbor`, and a request the framework refuses BEFORE a handler runs is rendered from
/// the envelope the operation was filed with. So the table is built once per protocol, from
/// the same operations and the same recorder — a call is audited identically whichever
/// protocol it arrived in, and only the envelope its pre-dispatch failures render in differs.
pub fn audited_table_in<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    envelope: PreDispatchProtocol<'static>,
) -> OperationRoutingTable {
    let recorder = Arc::new(WorkspacesAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, envelope);
    // The account-link family, served behind that API's own refusal wording.
    account_link_family!(wire_account_link, table, engine);
    audited!(
        table, engine,
        associate_account_models::AssociateAccountModels => mutates,
        associate_agent_enforced_policy::AssociateAgentEnforcedPolicy => mutates,
        associate_connection_alias::AssociateConnectionAlias => mutates,
        associate_ip_groups::AssociateIpGroups => mutates,
        associate_workspace_agentic_connectors::AssociateWorkspaceAgenticConnectors => mutates,
        associate_workspace_agentic_contexts::AssociateWorkspaceAgenticContexts => mutates,
        associate_workspace_application::AssociateWorkspaceApplication => mutates,
        associate_workspace_enforced_policy::AssociateWorkspaceEnforcedPolicy => mutates,
        associate_workspace_models::AssociateWorkspaceModels => mutates,
        authorize_ip_rules::AuthorizeIpRules => mutates,
        batch_get_agent_enforced_policy::BatchGetAgentEnforcedPolicy => reports,
        batch_get_agent_runtime::BatchGetAgentRuntime => reports,
        batch_get_agentic_connector::BatchGetAgenticConnector => reports,
        batch_get_agentic_context_metadata::BatchGetAgenticContextMetadata => reports,
        batch_get_agentic_persona_configuration::BatchGetAgenticPersonaConfiguration => reports,
        batch_get_model::BatchGetModel => reports,
        batch_get_workspace_enforced_policy::BatchGetWorkspaceEnforcedPolicy => reports,
        copy_workspace_image::CopyWorkspaceImage => mutates,
        create_agent_enforced_policy::CreateAgentEnforcedPolicy => mutates,
        create_agentic_context::CreateAgenticContext => mutates,
        create_agentic_persona_configuration::CreateAgenticPersonaConfiguration => mutates,
        create_connect_client_add_in::CreateConnectClientAddIn => mutates,
        create_connection_alias::CreateConnectionAlias => mutates,
        create_ip_group::CreateIpGroup => mutates,
        create_standby_workspaces::CreateStandbyWorkspaces => mutates,
        create_tags::CreateTags => mutates,
        create_updated_workspace_image::CreateUpdatedWorkspaceImage => mutates,
        create_workspace_bundle::CreateWorkspaceBundle => mutates,
        create_workspace_enforced_policy::CreateWorkspaceEnforcedPolicy => mutates,
        create_workspace_image::CreateWorkspaceImage => mutates,
        create_workspaces::CreateWorkspaces => mutates,
        create_workspaces_pool::CreateWorkspacesPool => mutates,
        delete_agent_enforced_policy::DeleteAgentEnforcedPolicy => mutates,
        delete_agentic_context::DeleteAgenticContext => mutates,
        delete_agentic_persona_configuration::DeleteAgenticPersonaConfiguration => mutates,
        delete_client_branding::DeleteClientBranding => mutates,
        delete_connect_client_add_in::DeleteConnectClientAddIn => mutates,
        delete_connection_alias::DeleteConnectionAlias => mutates,
        delete_ip_group::DeleteIpGroup => mutates,
        delete_tags::DeleteTags => mutates,
        delete_workspace_bundle::DeleteWorkspaceBundle => mutates,
        delete_workspace_enforced_policy::DeleteWorkspaceEnforcedPolicy => mutates,
        delete_workspace_image::DeleteWorkspaceImage => mutates,
        deploy_workspace_applications::DeployWorkspaceApplications => mutates,
        deregister_workspace_directory::DeregisterWorkspaceDirectory => mutates,
        describe_account::DescribeAccount => reports,
        describe_account_modifications::DescribeAccountModifications => reports,
        describe_application_associations::DescribeApplicationAssociations => reports,
        describe_applications::DescribeApplications => reports,
        describe_bundle_associations::DescribeBundleAssociations => reports,
        describe_client_branding::DescribeClientBranding => reports,
        describe_client_properties::DescribeClientProperties => reports,
        describe_connect_client_add_ins::DescribeConnectClientAddIns => reports,
        describe_connection_alias_permissions::DescribeConnectionAliasPermissions => reports,
        describe_connection_aliases::DescribeConnectionAliases => reports,
        describe_custom_workspace_image_import::DescribeCustomWorkspaceImageImport => reports,
        describe_image_associations::DescribeImageAssociations => reports,
        describe_ip_groups::DescribeIpGroups => reports,
        describe_tags::DescribeTags => reports,
        describe_workspace_associations::DescribeWorkspaceAssociations => reports,
        describe_workspace_bundles::DescribeWorkspaceBundles => reports,
        describe_workspace_directories::DescribeWorkspaceDirectories => reports,
        describe_workspace_image_permissions::DescribeWorkspaceImagePermissions => reports,
        describe_workspace_images::DescribeWorkspaceImages => reports,
        describe_workspace_snapshots::DescribeWorkspaceSnapshots => reports,
        describe_workspaces::DescribeWorkspaces => reports,
        describe_workspaces_connection_status::DescribeWorkspacesConnectionStatus => reports,
        describe_workspaces_pool_sessions::DescribeWorkspacesPoolSessions => reports,
        describe_workspaces_pools::DescribeWorkspacesPools => reports,
        disassociate_account_models::DisassociateAccountModels => mutates,
        disassociate_connection_alias::DisassociateConnectionAlias => mutates,
        disassociate_ip_groups::DisassociateIpGroups => mutates,
        disassociate_workspace_agentic_connectors::DisassociateWorkspaceAgenticConnectors => mutates,
        disassociate_workspace_agentic_contexts::DisassociateWorkspaceAgenticContexts => mutates,
        disassociate_workspace_application::DisassociateWorkspaceApplication => mutates,
        disassociate_workspace_models::DisassociateWorkspaceModels => mutates,
        get_agentic_account_setup::GetAgenticAccountSetup => reports,
        get_agentic_context::GetAgenticContext => reports,
        get_agentic_workspace_configuration::GetAgenticWorkspaceConfiguration => reports,
        import_client_branding::ImportClientBranding => mutates,
        import_custom_workspace_image::ImportCustomWorkspaceImage => mutates,
        import_workspace_image::ImportWorkspaceImage => mutates,
        list_account_models::ListAccountModels => reports,
        list_agent_enforced_policies::ListAgentEnforcedPolicies => reports,
        list_agentic_connectors::ListAgenticConnectors => reports,
        list_agentic_contexts::ListAgenticContexts => reports,
        list_agentic_persona_configurations::ListAgenticPersonaConfigurations => reports,
        list_available_management_cidr_ranges::ListAvailableManagementCidrRanges => reports,
        list_supported_models::ListSupportedModels => reports,
        list_workspace_enforced_policies::ListWorkspaceEnforcedPolicies => reports,
        migrate_workspace::MigrateWorkspace => mutates,
        modify_account::ModifyAccount => mutates,
        modify_certificate_based_auth_properties::ModifyCertificateBasedAuthProperties => mutates,
        modify_client_properties::ModifyClientProperties => mutates,
        modify_endpoint_encryption_mode::ModifyEndpointEncryptionMode => mutates,
        modify_saml_properties::ModifySamlProperties => mutates,
        modify_selfservice_permissions::ModifySelfservicePermissions => mutates,
        modify_streaming_properties::ModifyStreamingProperties => mutates,
        modify_workspace_access_properties::ModifyWorkspaceAccessProperties => mutates,
        modify_workspace_creation_properties::ModifyWorkspaceCreationProperties => mutates,
        modify_workspace_iam_properties::ModifyWorkspaceIamProperties => mutates,
        modify_workspace_properties::ModifyWorkspaceProperties => mutates,
        modify_workspace_state::ModifyWorkspaceState => mutates,
        reboot_workspaces::RebootWorkspaces => mutates,
        rebuild_workspaces::RebuildWorkspaces => mutates,
        register_workspace_directory::RegisterWorkspaceDirectory => mutates,
        restore_workspace::RestoreWorkspace => mutates,
        revoke_ip_rules::RevokeIpRules => mutates,
        start_agentic_account_setup::StartAgenticAccountSetup => mutates,
        start_workspaces::StartWorkspaces => mutates,
        start_workspaces_pool::StartWorkspacesPool => mutates,
        stop_workspaces::StopWorkspaces => mutates,
        stop_workspaces_pool::StopWorkspacesPool => mutates,
        terminate_workspaces::TerminateWorkspaces => mutates,
        terminate_workspaces_pool::TerminateWorkspacesPool => mutates,
        terminate_workspaces_pool_session::TerminateWorkspacesPoolSession => mutates,
        update_agentic_connector_activation_status::UpdateAgenticConnectorActivationStatus => mutates,
        update_connect_client_add_in::UpdateConnectClientAddIn => mutates,
        update_connection_alias_permission::UpdateConnectionAliasPermission => mutates,
        update_rules_of_ip_group::UpdateRulesOfIpGroup => mutates,
        update_workspace_bundle::UpdateWorkspaceBundle => mutates,
        update_workspace_image_permission::UpdateWorkspaceImagePermission => mutates,
        update_workspaces_pool::UpdateWorkspacesPool => mutates,
    );
    table.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is JSON no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-workspaces-workspacesservice.json"
    );

    /// The trait the model marks a shape whose values are secret with.
    const SENSITIVE_TRAIT: &str = "smithy.api#sensitive";

    /// This service's model as a document.
    fn model() -> ::serde_json::Value {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        ::serde_json::from_str(&model).expect("the model that generated this crate is JSON")
    }

    /// Every operation the model binds, by short name.
    fn modelled_operations(model: &::serde_json::Value) -> Vec<String> {
        let mut names: Vec<String> = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes")
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next().map(str::to_string))
            .collect();
        names.sort();
        assert!(
            !names.is_empty(),
            "the model binds operations; found none in {MODEL_PATH}"
        );
        names
    }

    /// RULE: every control-plane call this service serves is recorded, so EVERY operation the
    /// model binds is served through the audited table — whichever of this service's two wire
    /// protocols the request arrived over.
    ///
    /// The names come from the model rather than from a second hand-written list, so an
    /// operation left out of [`audited_table_in`] fails here instead of being served by the
    /// generated row, which records nothing.
    #[test]
    fn every_modelled_operation_is_served_audited() {
        let engine = Arc::new(::engine::InMemoryEngine::new());
        for (case, table) in [
            ("awsJson1_1", audited_table_in(&engine, JSON_ENVELOPE)),
            ("rpcv2Cbor", audited_table_in(&engine, CBOR_ENVELOPE)),
        ] {
            for operation in modelled_operations(&model()) {
                assert!(
                    table.get(&operation).is_some(),
                    "case {case} {operation}: every modelled operation is served audited, but \
                     this one resolved to nothing in the audited table"
                );
            }
        }
    }

    /// RULE held to the model: a record withholds exactly the members the model marks
    /// `@sensitive`, so a value the serving API keeps secret is never stored in event history.
    #[test]
    fn the_withheld_members_are_the_models_own_sensitive_shapes() {
        let model = model();
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let sensitive: std::collections::BTreeSet<&String> = shapes
            .iter()
            .filter(|(_, shape)| shape["traits"].get(SENSITIVE_TRAIT).is_some())
            .map(|(id, _)| id)
            .collect();
        // Every member of any shape whose target the model marks sensitive, by member name.
        let mut withheld: Vec<String> = shapes
            .values()
            .filter_map(|shape| shape["members"].as_object())
            .flat_map(::serde_json::Map::iter)
            .filter(|(_, member)| {
                member["target"]
                    .as_str()
                    .is_some_and(|target| sensitive.contains(&target.to_string()))
            })
            .map(|(name, _)| name.clone())
            .collect();
        withheld.sort();
        withheld.dedup();
        assert_eq!(
            withheld,
            SENSITIVE_MEMBERS
                .iter()
                .map(|member| (*member).to_string())
                .collect::<Vec<String>>(),
            "case the model's surface: a record must withhold exactly the members targeting a \
             @sensitive shape, and SENSITIVE_MEMBERS holds {SENSITIVE_MEMBERS:?}"
        );
    }
}
