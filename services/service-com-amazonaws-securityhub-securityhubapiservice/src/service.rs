// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-securityhub-securityhubapiservice` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. This service TAKES that seam ([`refusal_wording`]): the
//!   envelope and the clauses stay the framework's, with the two renderings AWS words
//!   differently from it applied inside a clause.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! ## A value outside a constraint the model declares
//!
//! `override_operation` is the seam this service DOES take: every modelled operation is
//! served behind this service's own VALIDATION LAYER ([`validation::Refusing`]), because a
//! request refused for a value outside a modelled constraint is answered with the
//! client-input error that operation's model declares, in the error envelope every failure
//! of this service carries — a response, not a code and a sentence, which is all
//! [`Service::override_refusal`] can choose. The layer is also what reaches such a refusal
//! at all: the framework's own walk refuses the request before any handler runs and renders
//! it from the protocol's pre-dispatch envelope, which no service seam is handed.
//!
//! [`validation`] is that answer, and it carries the two facts that are an OPERATION's
//! rather than the service's — which client-input error its model declares, and whether its
//! sentence quotes the refused value — so the layer is built per operation from the
//! operation's own name and everything a request breaks is worded in one place. A request
//! that breaks nothing the layer states reaches the very operation the generated table
//! names, untouched.
//!
//! ## An account that has not enabled the V2 service
//!
//! The one decision this service takes about the call itself ([`authorization`]) is what an
//! account that has not enabled the Security Hub V2 service reads from a V2 operation, and
//! WHICH side of the validation layer it is taken on follows from the class that operation
//! answers. The OCSF findings plane is refused for WHO is asking — the modelled
//! `AccessDeniedException` — and authorization is settled before a request is read for
//! anything, so that decision stands in FRONT of the layer. Every other V2 operation is
//! admitted, so its parameters decide first and the absent subscription is reported BEHIND the
//! layer, as the `ConflictException` its model declares.

/// What an account that has not enabled the Security Hub V2 service is refused with — the
/// decision taken in front of every V2 operation, from the one resource those operations work
/// inside.
///
/// Public so the suite that holds the decision to the model's own V2 surface reads the gated
/// sets from here rather than keeping a second copy of them.
pub mod authorization;

/// The hand-authored type module of this service, declared from here rather than from
/// `ops/types/`: a `macro_rules!` reached through the `include!` in `src/ops/mod.rs` counts
/// as macro-expanded, so its exported macros cannot be named by an absolute path
/// (rust-lang #52234), and `ops/types/mod.rs` carries `@generated`, so a model update
/// rewrites it. See `src/ops/types/date_time_wire.rs` and `src/ops/types_local/mod.rs`.
#[path = "ops/types/date_time_wire.rs"]
pub mod date_time_wire;

/// How this service answers a request refused for a value outside a constraint its model
/// declares.
///
/// `pub(crate)` because an operation that states REQUEST CHECKS of its own answers them in
/// this service's own words ([`validation::missing_parameter`]) and is registered with the
/// layer that runs them (`validation::STATING_ITS_OWN_REQUEST_CHECKS`).
pub(crate) mod validation;
/// How this service WORDS the constraint classes [`validation`] declines, which the
/// framework's own boundary walk refuses and hands back through [`Service::override_refusal`].
mod refusal_wording;

use aws_smithy_schema::Schema;
use smithy_server_runtime::{
    http, ErasedOperation, Operation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

/// Serve one `crate::ops::<module>::<Operation>` per line behind this service's validation
/// layer, keyed by its own modelled name — the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by.
///
/// Every operation of the service is listed, because the rule the layer applies is the
/// service's own and not one operation's: any operation whose input declares a constraint
/// can raise the refusal, and which members those are is read off each operation's own
/// input schema. `every_modelled_operation_is_served_behind_the_validation_layer` holds
/// this list to the model's own operation set.
macro_rules! serve_behind_the_validation_layer {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            serve(
                &mut $table,
                &$engine,
                crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
            );
        )+
    };
}

/// Add `operation` to `table` behind this service's validation layer, carrying the refusal
/// that operation states ([`validation::refusal_of`], read once here rather than per
/// request) — and, for a V2 operation that works inside the subscription, on the side of that
/// layer the class it answers states ([`authorization::precondition_of`], read once here too).
///
/// Keyed by the operation's own [`Operation::NAME`] — the model-derived shape name the
/// generated table is keyed by — so a wrapped operation cannot be filed under a key the
/// protocol never resolves.
fn serve<Eng: Send + Sync + 'static, O: Operation + ErasedOperation + 'static>(
    table: &mut OperationRoutingTable,
    engine: &Arc<Eng>,
    operation: O,
) {
    let refusal = validation::refusal_of(O::NAME);
    // Which side of the validation layer the subscription decision is taken on is the class
    // that operation answers, not a choice of this function: a call refused for WHO is asking
    // is refused before the request is read for anything, because that is where authorization
    // is settled, so the decision stands in front of the layer; a call the subscription ADMITS
    // is read first and the absent subscription reported behind the layer, so a value outside
    // a constraint the model declares is refused for THAT value. The report is handed that
    // same question for the classes the layer in front of it leaves to the framework's own
    // wording ([`validation::breaks_a_modelled_constraint`], instantiated for this operation),
    // which the framework refuses inside the operation's own walk, behind the report.
    let served: Box<dyn ErasedOperation> = match authorization::precondition_of(O::NAME) {
        Some(authorization::Precondition::Unauthorized(action)) => Box::new(
            authorization::Requiring::refusing_before_the_request_is_read(
                validation::Refusing::new(operation, refusal),
                action,
                Arc::clone(engine),
            ),
        ),
        Some(authorization::Precondition::Conflict) => {
            Box::new(validation::Refusing::<O, _>::in_front_of(
                authorization::Requiring::reporting_behind_the_requests_own_checks(
                    operation,
                    Arc::clone(engine),
                    validation::breaks_a_modelled_constraint::<O>,
                ),
                refusal,
            ))
        }
        None => Box::new(validation::Refusing::new(operation, refusal)),
    };
    table.add_operation(O::NAME, served);
}

/// The operations of this service whose model binds a `@required` member to the query
/// string, as `(the operation's name, its generated input schema)`.
///
/// A REST route is chosen by the request's METHOD and PATH. A member an operation's input
/// declares `@required` and binds to the query string is ALSO a routing discriminator to the
/// generated table — that is what tells two operations sharing one method and URI template
/// apart — so a request that leaves such a parameter out resolves to no operation there and
/// is answered as one the emulator does not implement. It names an operation perfectly well:
/// what is wrong with it is the absent parameter, which the addressed operation refuses with
/// the client-input error its own model declares.
///
/// The row holds no method and no URI pattern: both are read off that operation's own input
/// schema by the shared reader every service with such a route uses
/// ([`::service_common::addresses_modeled_http_route`]), so a row cannot fall out of step
/// with the model. Source: the model — `smithy_query(query="operation", operation="…")`
/// reports each input's `required` members and their `httpQuery` bindings — and
/// `every_required_query_binding_is_still_addressed_by_its_route` walks the model for this
/// class, so an operation that gains or loses such a member fails there rather than silently
/// answering 501 again.
const ROUTES_WITH_REQUIRED_QUERY: &[(&str, &Schema)] = &[
    (
        <crate::ops::get_security_control_definition::GetSecurityControlDefinition<()> as Operation>::NAME,
        crate::ops::types::GET_SECURITY_CONTROL_DEFINITION_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_standards_control_associations::ListStandardsControlAssociations<()> as Operation>::NAME,
        crate::ops::types::LIST_STANDARDS_CONTROL_ASSOCIATIONS_INPUT_SCHEMA,
    ),
    (
        <crate::ops::untag_resource::UntagResource<()> as Operation>::NAME,
        crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    ),
];

/// The `com-amazonaws-securityhub-securityhubapiservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each served behind this
    /// service's validation layer and built from the SAME shared engine, so the layer and
    /// the operation behind it read and write the one store. Keyed by the routing key the
    /// protocol resolves — the key the generated table uses — and held on the service
    /// because [`Service::override_operation`] hands back a borrow of `self`.
    validating: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        let mut validating = OperationRoutingTable::new();
        serve_behind_the_validation_layer!(
            validating,
            engine,
            accept_administrator_invitation::AcceptAdministratorInvitation,
            accept_invitation::AcceptInvitation,
            batch_delete_automation_rules::BatchDeleteAutomationRules,
            batch_disable_standards::BatchDisableStandards,
            batch_enable_standards::BatchEnableStandards,
            batch_get_automation_rules::BatchGetAutomationRules,
            batch_get_configuration_policy_associations::BatchGetConfigurationPolicyAssociations,
            batch_get_security_controls::BatchGetSecurityControls,
            batch_get_standards_control_associations::BatchGetStandardsControlAssociations,
            batch_import_findings::BatchImportFindings,
            batch_update_automation_rules::BatchUpdateAutomationRules,
            batch_update_findings::BatchUpdateFindings,
            batch_update_findings_v2::BatchUpdateFindingsV2,
            batch_update_standards_control_associations::BatchUpdateStandardsControlAssociations,
            cancel_export_job_v2::CancelExportJobV2,
            create_action_target::CreateActionTarget,
            create_aggregator_v2::CreateAggregatorV2,
            create_automation_rule::CreateAutomationRule,
            create_automation_rule_v2::CreateAutomationRuleV2,
            create_configuration_policy::CreateConfigurationPolicy,
            create_connector::CreateConnector,
            create_connector_v2::CreateConnectorV2,
            create_finding_aggregator::CreateFindingAggregator,
            create_insight::CreateInsight,
            create_members::CreateMembers,
            create_provider_deployment::CreateProviderDeployment,
            create_provider_tenant::CreateProviderTenant,
            create_ticket_v2::CreateTicketV2,
            decline_invitations::DeclineInvitations,
            delete_action_target::DeleteActionTarget,
            delete_aggregator_v2::DeleteAggregatorV2,
            delete_automation_rule_v2::DeleteAutomationRuleV2,
            delete_configuration_policy::DeleteConfigurationPolicy,
            delete_connector::DeleteConnector,
            delete_connector_v2::DeleteConnectorV2,
            delete_finding_aggregator::DeleteFindingAggregator,
            delete_insight::DeleteInsight,
            delete_invitations::DeleteInvitations,
            delete_members::DeleteMembers,
            delete_provider_deployment::DeleteProviderDeployment,
            delete_provider_tenant::DeleteProviderTenant,
            describe_action_targets::DescribeActionTargets,
            describe_hub::DescribeHub,
            describe_organization_configuration::DescribeOrganizationConfiguration,
            describe_products::DescribeProducts,
            describe_products_v2::DescribeProductsV2,
            describe_security_hub_v2::DescribeSecurityHubV2,
            describe_standards::DescribeStandards,
            describe_standards_controls::DescribeStandardsControls,
            disable_import_findings_for_product::DisableImportFindingsForProduct,
            disable_organization_admin_account::DisableOrganizationAdminAccount,
            disable_security_hub::DisableSecurityHub,
            disable_security_hub_feature_v2::DisableSecurityHubFeatureV2,
            disable_security_hub_v2::DisableSecurityHubV2,
            disassociate_from_administrator_account::DisassociateFromAdministratorAccount,
            disassociate_from_master_account::DisassociateFromMasterAccount,
            disassociate_members::DisassociateMembers,
            enable_import_findings_for_product::EnableImportFindingsForProduct,
            enable_organization_admin_account::EnableOrganizationAdminAccount,
            enable_security_hub::EnableSecurityHub,
            enable_security_hub_feature_v2::EnableSecurityHubFeatureV2,
            enable_security_hub_v2::EnableSecurityHubV2,
            generate_recommended_policy_v2::GenerateRecommendedPolicyV2,
            get_administrator_account::GetAdministratorAccount,
            get_aggregator_v2::GetAggregatorV2,
            get_automation_rule_v2::GetAutomationRuleV2,
            get_configuration_policy::GetConfigurationPolicy,
            get_configuration_policy_association::GetConfigurationPolicyAssociation,
            get_connector::GetConnector,
            get_connector_v2::GetConnectorV2,
            get_enabled_standards::GetEnabledStandards,
            get_export_job_v2::GetExportJobV2,
            get_finding_aggregator::GetFindingAggregator,
            get_finding_history::GetFindingHistory,
            get_finding_statistics_v2::GetFindingStatisticsV2,
            get_findings::GetFindings,
            get_findings_trends_v2::GetFindingsTrendsV2,
            get_findings_v2::GetFindingsV2,
            get_insight_results::GetInsightResults,
            get_insights::GetInsights,
            get_invitations_count::GetInvitationsCount,
            get_master_account::GetMasterAccount,
            get_members::GetMembers,
            get_provider_deployment::GetProviderDeployment,
            get_provider_tenant::GetProviderTenant,
            get_recommended_policy_v2::GetRecommendedPolicyV2,
            get_remediations_v2::GetRemediationsV2,
            get_resources_statistics_v2::GetResourcesStatisticsV2,
            get_resources_trends_v2::GetResourcesTrendsV2,
            get_resources_v2::GetResourcesV2,
            get_security_control_definition::GetSecurityControlDefinition,
            get_software_resources_v2::GetSoftwareResourcesV2,
            get_software_statistics_v2::GetSoftwareStatisticsV2,
            get_software_v2::GetSoftwareV2,
            invite_members::InviteMembers,
            list_aggregators_v2::ListAggregatorsV2,
            list_automation_rules::ListAutomationRules,
            list_automation_rules_v2::ListAutomationRulesV2,
            list_configuration_policies::ListConfigurationPolicies,
            list_configuration_policy_associations::ListConfigurationPolicyAssociations,
            list_connectors::ListConnectors,
            list_connectors_v2::ListConnectorsV2,
            list_enabled_products_for_import::ListEnabledProductsForImport,
            list_export_jobs_v2::ListExportJobsV2,
            list_exposures_by_remediation_v2::ListExposuresByRemediationV2,
            list_finding_aggregators::ListFindingAggregators,
            list_free_trial_statuses_v2::ListFreeTrialStatusesV2,
            list_invitations::ListInvitations,
            list_members::ListMembers,
            list_organization_admin_accounts::ListOrganizationAdminAccounts,
            list_provider_deployments::ListProviderDeployments,
            list_provider_tenants::ListProviderTenants,
            list_security_control_definitions::ListSecurityControlDefinitions,
            list_standards_control_associations::ListStandardsControlAssociations,
            list_tags_for_resource::ListTagsForResource,
            put_provider_parameters::PutProviderParameters,
            register_connector_v2::RegisterConnectorV2,
            start_configuration_policy_association::StartConfigurationPolicyAssociation,
            start_configuration_policy_disassociation::StartConfigurationPolicyDisassociation,
            start_export_job_v2::StartExportJobV2,
            start_provider_deployment::StartProviderDeployment,
            tag_resource::TagResource,
            untag_resource::UntagResource,
            update_action_target::UpdateActionTarget,
            update_aggregator_v2::UpdateAggregatorV2,
            update_automation_rule_v2::UpdateAutomationRuleV2,
            update_configuration_policy::UpdateConfigurationPolicy,
            update_connector::UpdateConnector,
            update_connector_v2::UpdateConnectorV2,
            update_finding_aggregator::UpdateFindingAggregator,
            update_findings::UpdateFindings,
            update_insight::UpdateInsight,
            update_organization_configuration::UpdateOrganizationConfiguration,
            update_provider_deployment::UpdateProviderDeployment,
            update_provider_tenant::UpdateProviderTenant,
            update_security_control::UpdateSecurityControl,
            update_security_hub_configuration::UpdateSecurityHubConfiguration,
            update_security_hub_v2::UpdateSecurityHubV2,
            update_standards_control::UpdateStandardsControl,
        );
        Self {
            entry: crate::ServiceDefinition::new(engine),
            validating,
        }
    }
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — behind this service's validation
        // layer, so a value outside a modelled constraint is answered with the client-input
        // error that operation's model declares rather than from the protocol's
        // pre-dispatch envelope (see the module docs and [`validation`]). A key this table
        // cannot serve is declined, so the router answers it as the unroutable request it
        // is. The layer declares the wrapped operation's own auth schemes, so wrapping
        // cannot change which schemes sign it.
        //
        // This service declares one protocol (restJson1), so the entry's
        // request-independent codec is the codec every request of it is served in.
        if let Ok(operation) = self.entry.protocol().routing_key(req) {
            return self.validating.get(operation);
        }
        // The key the generated table resolves a request by is its method, its path AND
        // every `@required` query binding of a candidate operation, so a request that
        // leaves such a parameter out names no operation there. It does name one: the
        // operation whose own `@http` trait binds that method and path, which refuses the
        // request for the parameter it left out rather than for naming nothing
        // ([`ROUTES_WITH_REQUIRED_QUERY`]). The route is read off that operation's input
        // schema, so nothing about it is written down here.
        let (operation, _) = ROUTES_WITH_REQUIRED_QUERY
            .iter()
            .find(|(_, schema)| ::service_common::addresses_modeled_http_route(req, schema))?;
        self.validating.get(operation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) — the classes
        // [`validation`] declines, which this service states in the framework's own
        // counted envelope with the two renderings AWS words differently from it: a
        // `@pattern` quoted without its whole-value anchors, and an enumerated type's
        // value set listed in the order the front door's own table of it is walked
        // ([`refusal_wording`]). The code travels with the message, as it does there.
        refusal_wording::refused(refusal)
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}

#[cfg(test)]
mod tests {
    //! That the SURFACE this service's validation layer stands in front of is the model's
    //! own.

    use super::*;

    /// The model that generated this crate, beside it.
    const MODEL_PATH: &str = "smithy-model/com-amazonaws-securityhub-securityhubapiservice.json";

    /// RULE applied to the whole surface: every operation the model declares is served
    /// behind this service's validation layer, under the same key the generated routing
    /// table is keyed by.
    ///
    /// The names come from the MODEL rather than from a second hand-written list, so an
    /// operation added to the model and not to `serve_behind_the_validation_layer!` fails
    /// here instead of silently answering a constraint refusal from the protocol's
    /// pre-dispatch envelope — and a key spelled differently from the generated table's
    /// fails here instead of silently never being reached by `override_operation`.
    #[test]
    fn every_modelled_operation_is_served_behind_the_validation_layer() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert!(
            operations.len() > 100,
            "case the model's surface: expected this service's operations, got {}",
            operations.len()
        );

        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation}: the generated table keys an operation by its shape name; \
                 this one resolved to nothing, so the wrapper's key spelling is wrong"
            );
            assert!(
                service.validating.get(operation).is_some(),
                "case {operation}: every modelled operation is served behind the validation \
                 layer; this one is missing from serve_behind_the_validation_layer!, so a \
                 value outside a modelled constraint is refused in the framework's wording \
                 instead of this service's"
            );
        }
    }

    /// RULE applied to the whole surface: every operation whose input binds a `@required`
    /// member to the query string is routed by its method and path
    /// ([`ROUTED_BY_METHOD_AND_PATH`]), so a request that leaves that parameter out reaches
    /// the operation it names and is refused for the parameter rather than answered as a
    /// request naming no operation.
    ///
    /// The set comes from the MODEL, so an operation that gains such a member fails here
    /// instead of silently answering 501 to a request that omits it, and one that loses it
    /// fails here instead of keeping a row nothing needs. Each row's method and path are
    /// the operation's own `@http` binding, read from the same place.
    #[test]
    fn every_required_query_binding_is_still_addressed_by_its_route() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");

        let mut expected: Vec<&str> = Vec::new();
        for (id, shape) in shapes {
            if shape["type"] != "operation" {
                continue;
            }
            let Some(name) = id.rsplit('#').next() else {
                continue;
            };
            let binds_a_required_query = shape["input"]["target"]
                .as_str()
                .and_then(|target| shapes.get(target))
                .and_then(|input| input["members"].as_object())
                .is_some_and(|members| {
                    members.values().any(|member| {
                        let traits = &member["traits"];
                        !traits["smithy.api#required"].is_null()
                            && !traits["smithy.api#httpQuery"].is_null()
                    })
                });
            if binds_a_required_query {
                expected.push(name);
            }
        }
        expected.sort_unstable();

        let mut addressed: Vec<&str> = ROUTES_WITH_REQUIRED_QUERY
            .iter()
            .map(|(operation, _)| *operation)
            .collect();
        addressed.sort_unstable();

        assert_eq!(
            addressed, expected,
            "case the model's required query bindings: expected the operations {expected:?}, \
             got {addressed:?}"
        );

        // Every row names an operation the validation layer serves, so the request it
        // addresses reaches the operation rather than a key nothing answers.
        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        for (operation, _) in ROUTES_WITH_REQUIRED_QUERY {
            assert!(
                service.validating.get(operation).is_some(),
                "case {operation}: a row must name an operation this service serves"
            );
        }
    }
}
