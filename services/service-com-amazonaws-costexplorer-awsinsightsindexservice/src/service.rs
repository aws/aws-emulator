// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-costexplorer-awsinsightsindexservice` service: how it claims requests and how it words the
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
//!   correctly. Cost Explorer takes two decisions here: a request carrying a value
//!   the modelled member it is bound to cannot be read from is the protocol's
//!   serialization failure rather than any operation's own refusal (see
//!   [`unreadable_values`]), and every other request is served by the operation the
//!   generated table names for its key, wrapped in [`StatedPerOperation`] so a
//!   refused request is worded with the request's own values in hand.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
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
//! ## This service's edited seam: how a broken constraint is stated
//!
//! A constraint refusal is worded from the REQUEST, and two parts of the sentence AWS
//! states cannot be produced from the violations alone:
//!
//! * the value a clause states at a COLLECTION member. A list's own `@length` is checked on
//!   the member, so the only rendering the boundary walk has for one is its element count —
//!   wire text no caller sent — where AWS echoes the list itself;
//! * the clause a constraint broken by one of a list's ELEMENTS earns. The walk reports one
//!   violation per offending element, at that element's position; AWS states ONE error at
//!   the list member, over the whole set the element shape declares, and echoes the value
//!   that member held.
//!
//! [`StatedPerOperation`] is where both come from: every modelled operation is served
//! wrapped in it, the wrapper asks `service_common::validation` for the framework's OWN
//! violations against that operation's input schema — together with the request's own lists
//! — and [`refusal_wording::request_refusal`] turns them into the sentence. `override_refusal`
//! states a refusal that reaches the centralized walk anyway through that SAME module, so
//! the wording lives in one place and cannot differ between the two paths.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    Refused, ServerHttpProtocol, Service, Violation,
};
use std::sync::Arc;

/// How this service words the requests the framework refuses before any handler runs.
/// Kept in its own module because that wording is a table over members and constraints,
/// not part of how the service claims and routes a request.
mod refusal_wording;

/// The dimension keys this service admits, and the refusal a key outside them earns. Kept
/// in its own module because the SET is the service's own data rather than the model
/// snapshot's, and the judgement runs over the request's own leaves instead of over the
/// violations the boundary walk found.
pub mod dimension_keys;

/// The modelled `@pattern` the boundary walk declares and cannot apply, applied. Kept beside
/// [`dimension_keys`] because it is the other judgement that runs over the request's own
/// leaves rather than over the violations that walk found, and for the same reason: the
/// member it is about sits at any depth of a filter expression.
mod unapplied_patterns;

/// The request-DESERIALIZATION layer `override_operation` runs in front of every
/// operation: a value the modelled member it is bound to cannot be READ from is the
/// protocol's serialization failure rather than a constraint refusal, so it is answered
/// in a different error class.
mod unreadable_values;

/// WHICH sentences follow the OPERATION a request named rather than the member the refusal
/// is about. Kept beside the wording table because it is the one part of it that no member
/// path or shape decides.
mod served_operation;

pub use refusal_wording::{
    missing_time_period_end_refusal, BILLING_VIEW_ARN_REFUSAL, EMPTY_TAG_KEY_REFUSAL,
    GRANULARITY_REFUSAL, GROUP_DEFINITION_TYPE_REFUSAL, MISSING_METRICS_REFUSAL,
    MISSING_TIME_PERIOD_REFUSAL, SORT_ORDER_REFUSAL, TAG_CHARACTER_SET_REFUSAL,
};

/// The `com-amazonaws-costexplorer-awsinsightsindexservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each wrapped in
    /// [`StatedPerOperation`] so a refused request is worded the way this service words it,
    /// with the request's own values in hand. Keyed by the routing key the protocol
    /// resolves — the key the generated table uses — and built from the SAME shared engine,
    /// so a wrapped operation reads and writes the one store.
    stated: OperationRoutingTable,
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each wrapped in
/// [`StatedPerOperation`] and keyed by the operation's own modelled name — the routing key
/// `ServerProtocol::routing_key` resolves and the generated table is keyed by, read off the
/// operation rather than spelled again here.
macro_rules! stated_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(StatedPerOperation::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // The one engine every crate that mounts this service names, spelled once so the
        // operation list below reads as it did when this constructor was generic.
        type Eng = ::engine::InMemoryEngine;
        let mut stated = OperationRoutingTable::new();
        // EVERY modelled operation (one per file in `src/ops/`), because the rule is the
        // SERVICE's and not one operation's: an operation whose input declares no
        // constrained collection simply never has such a violation to state, which the
        // wrapper reads off that operation's own input schema. An operation added later is
        // added here as well, or it answers a refusal without the request's own values in
        // hand; `tests` below fails when one is missing.
        stated_operations!(
            stated,
            engine,
            create_anomaly_monitor::CreateAnomalyMonitor,
            create_anomaly_subscription::CreateAnomalySubscription,
            create_cost_category_definition::CreateCostCategoryDefinition,
            delete_anomaly_monitor::DeleteAnomalyMonitor,
            delete_anomaly_subscription::DeleteAnomalySubscription,
            delete_cost_category_definition::DeleteCostCategoryDefinition,
            describe_cost_category_definition::DescribeCostCategoryDefinition,
            get_anomalies::GetAnomalies,
            get_anomaly_monitors::GetAnomalyMonitors,
            get_anomaly_subscriptions::GetAnomalySubscriptions,
            get_approximate_usage_records::GetApproximateUsageRecords,
            get_commitment_purchase_analysis::GetCommitmentPurchaseAnalysis,
            get_cost_and_usage::GetCostAndUsage,
            get_cost_and_usage_comparisons::GetCostAndUsageComparisons,
            get_cost_and_usage_with_resources::GetCostAndUsageWithResources,
            get_cost_categories::GetCostCategories,
            get_cost_comparison_drivers::GetCostComparisonDrivers,
            get_cost_forecast::GetCostForecast,
            get_dimension_values::GetDimensionValues,
            get_reservation_coverage::GetReservationCoverage,
            get_reservation_purchase_recommendation::GetReservationPurchaseRecommendation,
            get_reservation_utilization::GetReservationUtilization,
            get_rightsizing_recommendation::GetRightsizingRecommendation,
            get_savings_plan_purchase_recommendation_details::GetSavingsPlanPurchaseRecommendationDetails,
            get_savings_plans_coverage::GetSavingsPlansCoverage,
            get_savings_plans_purchase_recommendation::GetSavingsPlansPurchaseRecommendation,
            get_savings_plans_utilization::GetSavingsPlansUtilization,
            get_savings_plans_utilization_details::GetSavingsPlansUtilizationDetails,
            get_tags::GetTags,
            get_usage_forecast::GetUsageForecast,
            list_commitment_purchase_analyses::ListCommitmentPurchaseAnalyses,
            list_cost_allocation_tag_backfill_history::ListCostAllocationTagBackfillHistory,
            list_cost_allocation_tags::ListCostAllocationTags,
            list_cost_category_definitions::ListCostCategoryDefinitions,
            list_cost_category_resource_associations::ListCostCategoryResourceAssociations,
            list_savings_plans_purchase_recommendation_generation::ListSavingsPlansPurchaseRecommendationGeneration,
            list_tags_for_resource::ListTagsForResource,
            provide_anomaly_feedback::ProvideAnomalyFeedback,
            start_commitment_purchase_analysis::StartCommitmentPurchaseAnalysis,
            start_cost_allocation_tag_backfill::StartCostAllocationTagBackfill,
            start_savings_plans_purchase_recommendation_generation::StartSavingsPlansPurchaseRecommendationGeneration,
            tag_resource::TagResource,
            untag_resource::UntagResource,
            update_anomaly_monitor::UpdateAnomalyMonitor,
            update_anomaly_subscription::UpdateAnomalySubscription,
            update_cost_allocation_tags_status::UpdateCostAllocationTagsStatus,
            update_cost_category_definition::UpdateCostCategoryDefinition,
        );
        Self {
            entry: crate::ServiceDefinition::new(engine),
            stated,
        }
    }
}

/// One modelled operation, served so that a refused request is stated the way this service
/// states it: the list a clause quotes, and an element failure reported at the member that
/// carried it.
///
/// Nothing else is re-implemented. A request this wrapper does not refuse is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error. The violations come from the framework's
/// own machinery ([`stated_refusal`]), so this cannot refuse a request the framework's own
/// walk would accept, nor accept one it would refuse. The cost is that a request this
/// wrapper does not refuse is read twice, once here and once in the operation's own
/// sequence, because the framework hands no already-built input to an operation. The
/// structurally right place for the collecting half is the frozen crate — handing a handler,
/// or `override_refusal`, the input it already built — which
/// `services/common/src/validation.rs` records as the core seam this re-read exists only
/// until.
/// How ONE operation's refusal is read from the request, held as the one function pointer
/// that is per operation.
///
/// The wrapper below is NOT generic over the operation: the deciding in its `run` is the
/// SERVICE's, identical for every operation it serves, so it is one compiled body holding
/// this pointer rather than a copy per operation — a binary that links every service of this
/// workspace carries one copy of each generic body per operation of every service.
type StateRefusal =
    fn(&dyn ServerHttpProtocol, &RtRequest) -> Option<(Vec<Violation>, Refused)>;

struct StatedPerOperation {
    operation: Box<dyn ErasedOperation>,
    state: StateRefusal,
}

impl StatedPerOperation {
    /// Wrap one operation, already constructed from the shared engine, beside the statement
    /// of a refusal read against its own input.
    fn new<O: Operation + ErasedOperation + 'static>(operation: O) -> Self {
        Self {
            operation: Box::new(operation),
            state: stated_refusal::<O>,
        }
    }
}

/// This service's answer to every modelled constraint `req` breaks, for the operation `O`:
/// the violations the framework's own walk finds, the one judgement that walk no longer
/// makes ([`dimension_keys`]), and the wording [`refusal_wording`] gives them. `None` when
/// the request breaks none — and for a failure that is NOT a refusal (a
/// body the codec cannot read at all, a member of the wrong type), which the framework's own
/// walk answers in its own envelope.
///
/// The collecting half is the tree's shared one,
/// `service_common::validation`'s
/// `refusing_violations_with_mapped_echoes_and_leaves_rendering_up_to`: ONE read
/// of the request yields the framework's own violations (the protocol's deserializer for an
/// absent `@required` member, `constraints::validate` over the built input), each paired with
/// how a clause can state the value it is about, plus the request's own lists — the value a
/// clause stated at a list member needs and no violation carries — and its own leaves, the
/// value a member this service judges itself carried. Nothing is re-checked here, and
/// no second copy of that walk lives in this crate: both halves are bounded where those
/// bounds are stated, under the two ceilings this service states from its own model
/// ([`MAX_RENDERED_POSITIONS`], [`MAX_RENDERED_COLLECTION`]).
///
/// Only the READ is about the operation: everything done with what it yields is
/// [`stated_from_the_request`], one body for all of this service's operations rather than one
/// per operation, because the one integration-test binary of this workspace links every
/// service crate at once and its compiled code has to stay inside the link budget.
fn stated_refusal<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, Refused)> {
    let (echoed, lists, leaves) =
        ::service_common::validation::refusing_violations_with_mapped_echoes_and_leaves_rendering_up_to::<O>(
            protocol,
            req,
            MAX_RENDERED_POSITIONS,
            MAX_RENDERED_COLLECTION,
        );
    stated_from_the_request(echoed, &lists, &leaves, O::INPUT_SCHEMA, O::NAME)
}

/// The elements the largest collection of this model admits
/// (`smithy_query(query="shape", shape="ProductAttributeValueList")`: a list of `Value` with
/// `@length(1, 6000)`, the largest maximum any collection of this model declares).
const MAX_COLLECTION_ELEMENTS: usize = 6_000;

/// The characters the element of that collection admits (`Value`, `@length(0, 1024)` — the
/// shape every filter value of this model targets).
const MAX_COLLECTION_ELEMENT: usize = 1_024;

/// The member POSITIONS the collecting walk may reach while rendering the value a clause of
/// this service quotes, stated here rather than taken from the shared walk's own default.
///
/// A COLLECTION renders only from the children the walk reached, so the ceiling covers the
/// largest collection this MODEL admits plus the one element a refused request carries past
/// that maximum ([`MAX_COLLECTION_ELEMENTS`] + 1), and the members such a request carries
/// beside that list occupy the rest — rounded up to leave that room. A MODEL constant, not a
/// request-sized one: past it the shared walk keeps the framework's own count summary, which
/// is the fail-safe direction.
const MAX_RENDERED_POSITIONS: usize = 8_192;

/// The bytes ONE collection's rendering — and with it one value a clause of this service
/// quotes — is kept up to, stated here rather than taken from the shared walk's own default.
///
/// A clause of this service about a collection member quotes the collection the request
/// carried, rendered `[<element>, <element>, …]`, so the ceiling is that rendering of the
/// largest collection this model admits past its own maximum: one element more than
/// [`MAX_COLLECTION_ELEMENTS`], each of [`MAX_COLLECTION_ELEMENT`] characters, each separated
/// by two more, inside the two brackets. A MODEL constant for the same reason the position
/// count is, and past it the framework's own count summary stands.
const MAX_RENDERED_COLLECTION: usize =
    (MAX_COLLECTION_ELEMENTS + 1) * (MAX_COLLECTION_ELEMENT + 2) + 2;

/// [`stated_refusal`] over what one read of the request yielded: the violations with their
/// echoes, the collections a clause may quote, and the request's own leaves — none of which
/// is about the TYPE that carried the request, so this is compiled once for this service
/// rather than once per operation.
fn stated_from_the_request(
    mut echoed: Vec<(Violation, ::service_common::validation::SubmittedEcho)>,
    lists: &std::collections::HashMap<String, String>,
    leaves: &[(String, String)],
    input_schema: &'static aws_smithy_schema::Schema,
    operation: &'static str,
) -> Option<(Vec<Violation>, Refused)> {
    // The one judgement the boundary walk no longer makes: a dimension key is admitted
    // against the set this SERVICE accepts rather than the set this model revision declares
    // ([`dimension_keys`], whose members carry `skip_validation`). Stated as the same
    // out-of-set violation the walk would have raised, so the clause, the member path and
    // the envelope are the shared ones and a key refused here reads exactly like any other
    // enumerated value refused at the boundary. The leaves it judges come from the SAME read
    // the violations did, so this service reads a request once; what the walk already found
    // is what it has left of the bound every refusal of this tree is held to, so one refusal
    // states no more clauses than the walk itself stops at.
    let room = ::service_common::validation::MAX_VIOLATIONS.saturating_sub(echoed.len());
    echoed.extend(dimension_keys::violations_in(leaves, room));
    // The other judgement over those same leaves: the one modelled `@pattern` of this model
    // the boundary walk DECLARES and cannot compile, so a value outside it would otherwise
    // reach a handler and be refused there in another error class
    // ([`unapplied_patterns`]). Held to the room the refusal has left for the same reason.
    let room = ::service_common::validation::MAX_VIOLATIONS.saturating_sub(echoed.len());
    echoed.extend(unapplied_patterns::violations_in(leaves, room));
    let violations: Vec<Violation> = echoed
        .iter()
        .map(|(violation, _)| violation.clone())
        .collect();
    let stated = refusal_wording::request_refusal(echoed, lists, input_schema, operation)?;
    Some((violations, stated))
}

impl ErasedOperation for StatedPerOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition is read, used and dropped inside each statement:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let refused = (self.state)(svc.definition().protocol(), req);
            if let Some((violations, stated)) = refused {
                return svc
                    .definition()
                    .refusal_response(ProtocolError::Invalid(violations), Some(stated), req);
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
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
        // A value whose JSON class the modelled type of its member cannot hold never
        // becomes a value at all, so no operation can answer it with one of its own
        // modelled errors, and no constraint of it was ever weighed: it is the protocol's
        // serialization failure, a different error class and a different remediation for
        // the caller ([`unreadable_values`]). It is decided FIRST, before the operation
        // whose refusals [`StatedPerOperation`] words, because that layer states a
        // constraint over values the request did carry.
        if unreadable_values::refuses(self.definition(), req) {
            return Some(&unreadable_values::UNREADABLE_VALUES);
        }
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — wrapped in [`StatedPerOperation`]
        // so a refused request is worded with the request's own values in hand. A key the
        // model does not name resolves to `None` here exactly as it does in the generated
        // table, so the router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.stated.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. Cost Explorer keeps the framework's generic
        // `ValidationException` report for almost everything — see
        // [`refusal_wording`] for the members it states in its own words and for the
        // enum whose value set it reports in an order of its own.
        //
        // This path is handed the violations ALONE — no request — so it can state neither
        // the list a clause quotes nor the member a failing element belongs to;
        // [`StatedPerOperation`] answers a modelled operation's refusals before this walk
        // is reached, with both in hand. A refusal that gets here anyway is still stated by
        // this service, through the same module.
        match refusal {
            Refusal::Invalid(violations) => refusal_wording::service_refusal(violations),
            // Authentication refusals, and any refusal kind added later, keep the
            // framework's wording.
            _ => None,
        }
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
    //! The one thing about the wiring above that a wire test cannot see: that the
    //! hand-maintained `stated_operations!` list is the WHOLE surface.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-costexplorer-awsinsightsindexservice.json"
    );

    /// How many operations the model declares (`smithy_query(query="list_operations")`),
    /// stated so a model that gains one fails here rather than silently leaving the new
    /// operation out of the list above.
    const MODELLED_OPERATIONS: usize = 47;

    /// RULE applied to the whole surface: every operation the model declares is served
    /// behind [`StatedPerOperation`], under the same key the generated routing table is
    /// keyed by.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an operation
    /// added to the model and not to `stated_operations!` fails here instead of silently
    /// answering a refusal without the request's own values — and a key spelled differently
    /// from the generated table's fails here instead of silently never being reached by
    /// `override_operation`.
    #[test]
    fn every_modelled_operation_is_served_with_this_services_refusal_wording() {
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
        assert_eq!(
            operations.len(),
            MODELLED_OPERATIONS,
            "case the model's surface: expected this service's {MODELLED_OPERATIONS} \
             operations, got {operations:?}"
        );

        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation}: the generated table keys an operation by its shape name; \
                 this one resolved to nothing, so the wrapper's key spelling is wrong"
            );
            assert!(
                service.stated.get(operation).is_some(),
                "case {operation}: every modelled operation is served behind \
                 StatedPerOperation; this one is missing from stated_operations!, so it \
                 answers a refusal without the request's own values in hand"
            );
        }
    }
}

