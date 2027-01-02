// SPDX-License-Identifier: CC0-1.0

//! The one half of a constraint clause this service cannot state from the violations alone:
//! the COLLECTION a clause about a collection member is about, and a value the framework's
//! walk elided.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused before any handler runs, over
//! one clause per violation naming the rejected VALUE, the member path it sat at and the
//! requirement it failed. That value is the only place a refusal reports the request's own
//! input back, so a client comparing it against what it sent — or an operator reading which
//! entries were rejected out of a log — has to see its own input.
//!
//! A `@length` on a MAP or a LIST is checked ON THE MEMBER, before the walk descends into the
//! entries, so the only rendering the framework has for the rejected value there is a SUMMARY
//! of its size — `<n> entries` for a map, `<n> items` for a list
//! (`vendor/smithy-schema-server/src/constraints.rs`) — which is text no caller ever sent.
//! Service Catalog states the collection itself: a map as `{<key>=<value>, …}`, a list as
//! `[<element>, …]`. And a value longer than the walk's own echo ceiling is stored elided,
//! behind a marker naming the byte count, which is likewise text no service emits: the whole
//! submitted value is stated instead.
//!
//! A constraint one of a map's VALUES broke is reported by that walk per offending ENTRY, at
//! `<member>.<the caller's key>`. Service Catalog states it at the MAP MEMBER instead — the map
//! as the value and the value shape's whole declared constraint set as the requirement — so two
//! offending entries of one map are one validation error about one member.
//!
//! # Why a per-operation layer
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations ALONE and never the request they were found in, so neither the collection
//! nor the elided value can be recovered there. This layer is where they can: a per-operation
//! wrapper, which has the request and can re-read it.
//!
//! Nothing is re-implemented and no check is repeated in other words: the rule, the wrapper,
//! the collecting walk (which runs the protocol's own deserializer and the framework's own
//! `constraints::validate`, and owns every bound on what one clause may quote), each clause's
//! own sentence and the envelope over them are the tree's shared ones
//! (`service_common::submitted_collections`). This file supplies only the facts that are this
//! service's own — the error code its constraint refusals carry, and the one wording it states
//! a clause with ([`super::stated_descriptors`], which its own refusal seam states too, so no
//! descriptor a clause prints can read two ways) — and which of its
//! operations are served through the pass. A refusal with no such clause is left to the
//! framework's own channel untouched, so a request this layer changes nothing about is
//! answered exactly as before.
//!
//! # Which operations are served through it
//!
//! EVERY modelled operation, because which members can carry a collection over its bound, or a
//! value past the echo ceiling, is a property of the INPUT SHAPES at every depth — a map
//! declared on a structure the input nests is reached as readily as one declared on the input
//! itself — so an operation left out would silently keep the size summary for a member that
//! has a collection to state. The cost is the one the shared wrapper documents: such a
//! request's body is read twice, here and in the operation's own sequence.
//!
//! One of them is served behind a DOOR in front of that pass as well
//! ([`::service_common::front_door::FrontDoor`]): the self-service-action execution read,
//! whose clauses name their member at a path only the operation decides
//! ([`super::stated_descriptors`]). The pass stays behind the door, so that operation's
//! clauses are worded exactly as every other operation's are.

use std::sync::Arc;

use service_common::front_door::FrontDoor;
use service_common::submitted_collections::{
    QuotingSubmittedCollections, StatedClause, StatedClauseTable,
};
use smithy_server_runtime::{ErasedOperation, Operation, OperationRoutingTable};

/// The error code a constraint refusal of this service carries, which is the one its own
/// refusal channel picks for the class: the restated message travels with the code it would
/// have travelled with, because a client branches on the code.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The largest single value one clause of this service quotes.
///
/// The shared walk's own ceiling is sized for the members most models declare, and this model
/// declares one far above it: the engine workflow token a notification carries
/// (`smithy_query(query="shape",shape="EngineWorkflowToken")`: `@length` 1..20000). A clause
/// about a value past that maximum has to quote the value the caller sent, so the ceiling is
/// that maximum with room for the value that BREAKS it, rounded up to a whole number of
/// kibibytes. A MODEL constant, not a request-sized one: past it the framework's own elision
/// stands, which is the fail-safe direction.
const MAX_QUOTED_VALUE: usize = 24 * 1024;

/// Serve each `crate::ops::<module>::<Operation>` named through the collection pass, every one
/// built from the SAME shared engine so a wrapped operation reads and writes the one store.
///
/// Each operation files itself under its own [`smithy_server_runtime::Operation::NAME`], so a
/// wrapped operation cannot land under a key the protocol never resolves.
macro_rules! quoting_operations {
    ($table:ident, $engine:ident, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.quoting(crate::ops::$module::$operation::new(Arc::clone($engine)));
        )+
    };
}

/// The operations served so that a constraint clause states the collection, and the whole
/// value, the request carried.
pub(super) fn quoting_submitted_collections<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let stated =
        // The clause this service states for a COLLECTION member quotes the collection the
        // request carried, where the framework's own walk has only a summary of its size — and
        // every clause quotes the value the member held however long it was, because the
        // walk's elision marker is text no service emits. A constraint one of a MAP's VALUES
        // broke is stated at the MAP MEMBER, carrying the value shape's whole declared set,
        // rather than per offending entry.
        StatedClause::under(VALIDATION_EXCEPTION)
            .grouping_map_values(super::published_patterns::published_pattern)
            .restoring_elided_values()
            .quoting_up_to(MAX_QUOTED_VALUE)
            // ...and every clause is worded by the one wording this service's own refusal seam
            // words a clause with (`super::stated_descriptors`), so every descriptor a clause
            // prints — the expression a `@pattern` requirement quotes, the values an
            // enumerated member's value set lists — reads one way whichever layer answered: a
            // request refused for a malformed identifier beside an over-long value may not
            // print a descriptor differently from one refused for the identifier alone. The
            // set a grouped map clause NESTS is quoted through that same wording, for the same
            // reason.
            .stating_clauses(super::stated_descriptors::constraint_clause);
    let mut table = StatedClauseTable::new(stated);
    quoting_operations!(
        table,
        engine,
        accept_portfolio_share::AcceptPortfolioShare,
        associate_budget_with_resource::AssociateBudgetWithResource,
        associate_principal_with_portfolio::AssociatePrincipalWithPortfolio,
        associate_product_with_portfolio::AssociateProductWithPortfolio,
        associate_service_action_with_provisioning_artifact::AssociateServiceActionWithProvisioningArtifact,
        associate_tag_option_with_resource::AssociateTagOptionWithResource,
        batch_associate_service_action_with_provisioning_artifact::BatchAssociateServiceActionWithProvisioningArtifact,
        batch_disassociate_service_action_from_provisioning_artifact::BatchDisassociateServiceActionFromProvisioningArtifact,
        copy_product::CopyProduct,
        create_constraint::CreateConstraint,
        create_portfolio::CreatePortfolio,
        create_portfolio_share::CreatePortfolioShare,
        create_product::CreateProduct,
        create_provisioned_product_plan::CreateProvisionedProductPlan,
        create_provisioning_artifact::CreateProvisioningArtifact,
        create_service_action::CreateServiceAction,
        create_tag_option::CreateTagOption,
        delete_constraint::DeleteConstraint,
        delete_portfolio::DeletePortfolio,
        delete_portfolio_share::DeletePortfolioShare,
        delete_product::DeleteProduct,
        delete_provisioned_product_plan::DeleteProvisionedProductPlan,
        delete_provisioning_artifact::DeleteProvisioningArtifact,
        delete_service_action::DeleteServiceAction,
        delete_tag_option::DeleteTagOption,
        describe_constraint::DescribeConstraint,
        describe_copy_product_status::DescribeCopyProductStatus,
        describe_portfolio::DescribePortfolio,
        describe_portfolio_share_status::DescribePortfolioShareStatus,
        describe_portfolio_shares::DescribePortfolioShares,
        describe_product::DescribeProduct,
        describe_product_as_admin::DescribeProductAsAdmin,
        describe_product_view::DescribeProductView,
        describe_provisioned_product::DescribeProvisionedProduct,
        describe_provisioned_product_plan::DescribeProvisionedProductPlan,
        describe_provisioning_artifact::DescribeProvisioningArtifact,
        describe_provisioning_parameters::DescribeProvisioningParameters,
        describe_record::DescribeRecord,
        describe_service_action::DescribeServiceAction,
        describe_tag_option::DescribeTagOption,
        disable_aws_organizations_access::DisableAWSOrganizationsAccess,
        disassociate_budget_from_resource::DisassociateBudgetFromResource,
        disassociate_principal_from_portfolio::DisassociatePrincipalFromPortfolio,
        disassociate_product_from_portfolio::DisassociateProductFromPortfolio,
        disassociate_service_action_from_provisioning_artifact::DisassociateServiceActionFromProvisioningArtifact,
        disassociate_tag_option_from_resource::DisassociateTagOptionFromResource,
        enable_aws_organizations_access::EnableAWSOrganizationsAccess,
        execute_provisioned_product_plan::ExecuteProvisionedProductPlan,
        execute_provisioned_product_service_action::ExecuteProvisionedProductServiceAction,
        get_aws_organizations_access_status::GetAWSOrganizationsAccessStatus,
        get_provisioned_product_outputs::GetProvisionedProductOutputs,
        import_as_provisioned_product::ImportAsProvisionedProduct,
        list_accepted_portfolio_shares::ListAcceptedPortfolioShares,
        list_budgets_for_resource::ListBudgetsForResource,
        list_constraints_for_portfolio::ListConstraintsForPortfolio,
        list_launch_paths::ListLaunchPaths,
        list_organization_portfolio_access::ListOrganizationPortfolioAccess,
        list_portfolio_access::ListPortfolioAccess,
        list_portfolios::ListPortfolios,
        list_portfolios_for_product::ListPortfoliosForProduct,
        list_principals_for_portfolio::ListPrincipalsForPortfolio,
        list_provisioned_product_plans::ListProvisionedProductPlans,
        list_provisioning_artifacts::ListProvisioningArtifacts,
        list_provisioning_artifacts_for_service_action::ListProvisioningArtifactsForServiceAction,
        list_record_history::ListRecordHistory,
        list_resources_for_tag_option::ListResourcesForTagOption,
        list_service_actions::ListServiceActions,
        list_service_actions_for_provisioning_artifact::ListServiceActionsForProvisioningArtifact,
        list_stack_instances_for_provisioned_product::ListStackInstancesForProvisionedProduct,
        list_tag_options::ListTagOptions,
        notify_provision_product_engine_workflow_result::NotifyProvisionProductEngineWorkflowResult,
        notify_terminate_provisioned_product_engine_workflow_result::NotifyTerminateProvisionedProductEngineWorkflowResult,
        notify_update_provisioned_product_engine_workflow_result::NotifyUpdateProvisionedProductEngineWorkflowResult,
        provision_product::ProvisionProduct,
        reject_portfolio_share::RejectPortfolioShare,
        scan_provisioned_products::ScanProvisionedProducts,
        search_products::SearchProducts,
        search_products_as_admin::SearchProductsAsAdmin,
        search_provisioned_products::SearchProvisionedProducts,
        terminate_provisioned_product::TerminateProvisionedProduct,
        update_constraint::UpdateConstraint,
        update_portfolio::UpdatePortfolio,
        update_portfolio_share::UpdatePortfolioShare,
        update_product::UpdateProduct,
        update_provisioned_product::UpdateProvisionedProduct,
        update_provisioned_product_properties::UpdateProvisionedProductProperties,
        update_provisioning_artifact::UpdateProvisioningArtifact,
        update_service_action::UpdateServiceAction,
        update_tag_option::UpdateTagOption,
    );
    let mut table = table.finish();
    // ...and the ONE operation whose clauses name a member at a path the framework's own
    // refusal channel cannot place is served behind a door in front of that pass as well: the
    // channel is handed the violations alone, so the operation they were read for — which is
    // what decides that member's path — is known only here
    // ([`super::stated_descriptors::execution_parameters_refusal`]). The pass itself stays
    // behind the door, so a clause of this operation that quotes a value the walk elided still
    // quotes it whole.
    type ExecutionParameters<Eng> =
        crate::ops::describe_service_action_execution_parameters::DescribeServiceActionExecutionParameters<Eng>;
    let behind_the_door: Box<dyn ErasedOperation> = Box::new(QuotingSubmittedCollections::new(
        ExecutionParameters::new(Arc::clone(engine)),
        stated,
    ));
    table.add_operation(
        <ExecutionParameters<Eng> as Operation>::NAME,
        Box::new(FrontDoor::over_reporting::<ExecutionParameters<Eng>>(
            behind_the_door,
            super::stated_descriptors::execution_parameters_refusal,
        )),
    );
    table
}
