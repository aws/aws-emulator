// SPDX-License-Identifier: CC0-1.0

//! What a constraint clause of this control plane states about the VALUE it refused, and
//! the modelled operations served so it can state it.
//!
//! # What the framework's own walk cannot state
//!
//! The framework's validating walk stores, in place of the offending value, a rendering of
//! its own:
//!
//! * a COLLECTION becomes a count of what it held (`<n> items` for a list, `<n> entries`
//!   for a map), because `@length` is checked on the collection MEMBER before the walk
//!   descends into it, and a count is not a value any caller sent. AWS states the
//!   collection the request carried, rendered the way that kind of collection renders —
//!   `[<element>, …]`, `[]` for an empty list, `{<key>=<value>, …}` for a map;
//! * a value past the walk's own echo ceiling becomes a prefix plus a marker naming the
//!   whole value's byte size (`vendor/smithy-schema-server/src/constraints.rs`), where an
//!   AWS clause quotes the value the request carried however long it was.
//!
//! A constraint broken by a collection's ELEMENTS is the third: the walk reports it at the
//! element it found (`<collection>.<position>.member`) with the one requirement that
//! failed, where AWS reports it once at the COLLECTION member, quoting the collection and
//! nesting every requirement the element shape declares inside
//! `Member must satisfy constraint: [ … ]` — so one offending collection is ONE validation
//! error however many of its elements, or of one element's requirements, were broken.
//!
//! None of the three can be recovered from the violations alone, which is all
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is
//! handed, so all three are stated where the request still is: around the operation.
//!
//! One more half of a clause is this service's and needs no request: a `@pattern`
//! requirement quotes the expression a value has to satisfy, WITHOUT the `^`/`$` pair the
//! model writes around it to demand a whole-string match — that pair is how a model makes
//! the match total, and what this API publishes is the character grammar itself.
//!
//! # What is this service's, and what is not
//!
//! Nothing here re-implements a check or a sentence. The violations, the collections a
//! clause may quote and every bound on what one clause carries come from the shared
//! collecting walk (`service_common::validation`, which runs the protocol's own
//! deserializer and the framework's own `constraints::validate`); the restoring rules and
//! the grouped clause are `service_common::validation_message`'s; the element sets are read
//! off this service's own generated schemas, so they are the MODEL's constraints and not
//! the one that happened to fail; and the envelope, the member paths and every requirement
//! sentence are the framework's. This service supplies only the facts that are its own: the
//! error code its refusals carry (the modelled `BadRequestException`, restated from
//! [`super`] because a chosen message travels with its code), the shapes the element sets
//! are read off, and how far a value may be quoted.
//!
//! Every modelled operation is wired, not a chosen few: a value past the echo ceiling and a
//! bounded collection are properties of the INPUT SHAPE, and this model declares members
//! longer than that ceiling (`ResourceArn` 2048, `NextToken` 2048, `PolicyDocument` 307200,
//! `PageBody` 32768, the product and page ARNs) and bounded collections (`ManagedApiIdList`,
//! `NonEmptyDiscoverySourceList`, `RuleFilterValueList`, `ProductPageArnList`,
//! `ProductApiPageArnList`, `Tags`, `TagKeys`, `IncludedProductArns`, `ResourceArnList`, …)
//! across the whole surface — implemented operations and scaffolded ones alike, since a
//! constraint is refused before any handler runs either way. A request that breaks no
//! modelled constraint is handed to the generated operation untouched, which stays the only
//! thing that serves it.

use std::collections::HashMap;
use std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::ProtocolError;
use ::service_common::validation::{
    modelled_instant, refusing_violations_with_rendered_collections_and_echoes_up_to, unanchored,
    PrintedStructures, SubmittedEcho,
};
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating, declares_map_member, element_constraint_set,
    element_set_requirement, quoting_an_empty_submitted_collection,
    quoting_the_submitted_collection, requirement,
};
use ::service_common::validation::rendered_map;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    Refused, ServerHttpProtocol, Service, Violation, ViolationKind,
};

/// The member a tagging write carries the tags it is to write under, as the model names it
/// (`TagResource.tags`, `smithy_query(query="operation", operation="TagResource")`) — the path
/// the validating walk reports a violation of that map at.
const TAGS_MEMBER: &str = "tags";

/// The `@length` maximum of the largest collection this model declares
/// (`ProductApiPageArnList`, `@length 0..1000`, the API pages one navigation section lists).
const LARGEST_COLLECTION_MAXIMUM: usize = 1000;

/// How many members the widest ELEMENT shape of a collection this model declares has
/// (`Section`: `sectionName`, `productApiPageArns`; `RuleFilter`: `key`, `values`).
const WIDEST_ELEMENT_MEMBERS: usize = 2;

/// How many members the widest input shape of this service declares
/// (`CreatePortalRequest`: `portalContent`, `endpointConfiguration`, `authorization`,
/// `includedProductArns`, `logoUri`, `rumAppMonitorName`, `tags`).
const WIDEST_INPUT_MEMBERS: usize = 7;

/// The member positions one request is re-read over when a clause states the COLLECTION it
/// is about.
///
/// A composite renders only once every one of its children has been visited, so the ceiling
/// is read off the MODEL rather than off the request: the largest collection the model
/// declares, one element past its maximum (the smallest collection that breaks the bound),
/// each element with its own members, plus the members of the input that carries it. Stating
/// it keeps the shared walk's default — sized for the members most models declare — from
/// stopping before a collection of this service's own maximum can be rendered at all.
const MAX_ECHO_POSITIONS: usize =
    (LARGEST_COLLECTION_MAXIMUM + 1) * (WIDEST_ELEMENT_MEMBERS + 1) + WIDEST_INPUT_MEMBERS;

/// The `@length` maximum of the longest single member this model declares
/// (`PolicyDocument`, `@length 1..307200`, the sharing-policy document).
const LONGEST_DECLARED_MEMBER: usize = 307_200;

/// How much of one value a clause may quote.
///
/// Read off the MODEL and not off the request: the longest single value a request of this
/// service can carry in one member, which is the longest value a clause about one can state.
/// It covers a COLLECTION's rendering as well, up to that same length — past it the
/// framework's own count summary stands, which is the fail-safe direction. The shared walk's
/// own ceiling is sized for the members most models declare, which is shorter than this
/// model's longest member and shorter than a collection of the size it admits.
///
/// It bounds the whole MESSAGE and not one clause of it: the shared walk spends this as the
/// budget every clause of one refusal restores from together, so a request breaking many
/// members states no more than a request breaking one — and every byte of it is a value that
/// request itself carried, under the body limits the framework already applies to it.
const MAX_QUOTED_VALUE: usize = LONGEST_DECLARED_MEMBER;

/// How a clause renders a FLOATING-POINT value inside the value it quotes: as the wire
/// spells it, which is what the framework's own walk writes.
///
/// This model declares no floating-point member — `port` is an integer and every timestamp
/// is a `Timestamp` — so the choice cannot reach a clause of this service; the wire form is
/// stated because it is the one the rest of the clause is written in.
fn wire_float(value: f64) -> String {
    value.to_string()
}

/// The shapes a collection member is looked up on to decide what KIND of collection it is.
///
/// The walk spells a MAP entry's caller-chosen key exactly where a LIST element's position
/// goes, so a path alone cannot tell the two apart: what a member IS, is a property of the
/// model, and that is what is read here. `input_schema` is the shape of the operation a
/// request named, where a collection the request itself carries is declared; the rest are
/// the structures this service's inputs NEST, since a member schema carries its own traits
/// and not the members of the shape it targets, plus the tagging input, where this model's
/// one MAP collection (`Tags`) is declared
/// (`smithy_query(query="shape", shape="RuleFilter,DisplayOrder,Section,DiscoveryExclusionFilters,DiscoveryInclusionFilters,Tags")`).
fn collection_shapes(input_schema: Option<&'static Schema>) -> Vec<&'static Schema> {
    let mut shapes: Vec<&'static Schema> = Vec::with_capacity(7);
    shapes.extend(input_schema);
    shapes.extend([
        crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
        crate::ops::types::RULE_FILTER_SCHEMA,
        crate::ops::types::DISPLAY_ORDER_SCHEMA,
        crate::ops::types::SECTION_SCHEMA,
        crate::ops::types::DISCOVERY_EXCLUSION_FILTERS_SCHEMA,
        crate::ops::types::DISCOVERY_INCLUSION_FILTERS_SCHEMA,
    ]);
    shapes
}

/// The requirement a clause states at the collection member `collection` for a constraint
/// its ELEMENTS broke: every requirement the ELEMENT shape declares, nested inside
/// `Member must satisfy constraint: [ … ]` — or `None` when no shape of this service
/// declares an element constraint set for that member, in which case the violation keeps the
/// clause the framework reported it with.
///
/// The set is the MODEL's ([`element_constraint_set`]) and not the one constraint that
/// happened to fail, because the refusal carries only what failed: a caller is told
/// everything an element of that collection has to satisfy. It is read by the member's own
/// name, the last segment of the path the clause is stated at, since a collection nested in a
/// structure is declared under that name there while the path also names the structure and
/// the position the element was reached through.
///
/// A member the model declares a MAP has no element set here ([`declares_map_member`]): the
/// walk spells a map entry's caller-chosen key exactly where a list element's position goes,
/// so a constraint one of a map's VALUES broke keeps the per-entry clause the framework
/// reported it with.
fn element_set(shapes: &[&'static Schema], collection: &str) -> Option<String> {
    let member = collection.rsplit('.').next()?;
    if declares_map_member(shapes, member) {
        return None;
    }
    let declared = element_constraint_set(shapes, member)?;
    let requirements: Vec<String> = declared
        .into_iter()
        .map(|kind| {
            requirement(match kind {
                ViolationKind::Pattern(pattern) => ViolationKind::Pattern(unanchored(&pattern)),
                // An element of an enumerated type names the set that type admits in the
                // order THIS front door lists one ([`super::enum_value_sets`]), the same
                // order a clause stated at a scalar member of that type lists it in.
                ViolationKind::EnumValue(declared) => {
                    ViolationKind::EnumValue(super::enum_value_sets::listed(&declared))
                }
                kind => kind,
            })
        })
        .collect();
    Some(element_set_requirement(&requirements))
}

/// The message `stated` is refused with: the framework's own envelope over the framework's
/// own clause per violation, with the one clause this service states itself — the one a
/// constraint broken by a COLLECTION's ELEMENTS earns.
///
/// That clause is stated at the collection MEMBER rather than at the element the walk
/// reported, it quotes the collection the request carried (`collections`, keyed by the member
/// path the clause is stated at) and it nests every requirement the element shape declares
/// ([`element_set`]), so one offending collection is ONE validation error however many of its
/// elements, or of one element's requirements, broke it.
///
/// The ONE wording body of this service, reached by the per-operation layer below and by the
/// framework's own refusal seam ([`super::EmulatedService::override_refusal`]), so a refusal
/// reads the same whichever of the two answered it.
///
/// A `@pattern` requirement quotes the expression a value has to satisfy, without the
/// `^`/`$` pair the model writes around it to demand a whole-string match
/// ([`unanchored`]): that pair is the model's way of making the match total, and this
/// service publishes the expression itself. The CHECK still uses the model's pattern as
/// written.
///
/// An enumerated type's admissible values are listed in the order this front door lists one
/// ([`super::enum_value_sets`]) rather than in the order the model declares them — applied
/// here, the one wording body, so the clause stated AT such a member and the one nested for a
/// collection of that type ([`element_set`]) cannot disagree.
fn worded(
    stated: &[Violation],
    collections: &HashMap<String, String>,
    input_schema: Option<&'static Schema>,
) -> Option<String> {
    if let Some(sentence) = empty_tags_map_of_a_tagging_write(stated, input_schema) {
        return Some(sentence.to_string());
    }
    let listed: Vec<Violation> = stated
        .iter()
        .map(super::enum_value_sets::as_this_service_states_it)
        .collect();
    let shapes = collection_shapes(input_schema);
    aws_validation_refusal_over_elements_stating(
        &Refusal::Invalid(listed),
        unanchored,
        |collection| collections.get(collection).cloned(),
        |collection| element_set(&shapes, collection),
    )
    .map(|refused| refused.message)
}

/// The sentence the TAGGING WRITE states for a `tags` map that holds nothing, or `None` for
/// every other refusal of this service.
///
/// `TagResource.tags` is `@required` and `Tags` is `@length(min: 1)`, so a map holding nothing
/// asks that surface to write no tag at all, and the surface refuses it with its own fixed
/// sentence ([`crate::state::EMPTY_TAGS_MAP_MESSAGE`]) rather than with the constraint envelope
/// a value outside a bound earns. Stated HERE, in the one wording body, so the sentence cannot
/// differ between the layer that has the request and the seam that has only the violations.
///
/// Claimed only for the refusal that IS that one broken requirement, on the input the model
/// declares it on: a request that also breaks a requirement of another member is refused over the
/// envelope naming each of them, and the optional `tags` of a create — a member of this service's
/// own shapes rather than of the tagging surface — keeps that envelope too.
fn empty_tags_map_of_a_tagging_write(
    stated: &[Violation],
    input_schema: Option<&'static Schema>,
) -> Option<&'static str> {
    let tagging_write = crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA
        .shape_id()
        .shape_name();
    if input_schema?.shape_id().shape_name() != tagging_write {
        return None;
    }
    let [violation] = stated else {
        return None;
    };
    let empty = rendered_map(&[]);
    (violation.path == TAGS_MEMBER
        && matches!(violation.kind, ViolationKind::MinLength(_))
        && violation.value.as_deref() == Some(empty.as_str()))
    .then_some(crate::state::EMPTY_TAGS_MAP_MESSAGE)
}

/// How this service states a refusal: the violations as a clause states them, and the
/// message over them — or `None` when the request breaks nothing this service APPLIES.
///
/// A clause about a COLLECTION member states the collection the request carried, which the
/// walk hands over keyed by the member path it reports that collection at (`collections`);
/// the walk's own stored value there is a count of what it held, and nothing else about any
/// clause changes. A collection the walk could not render past the ceilings above keeps that
/// count, which the framework's own wording then states with no value at all.
///
/// A requirement this service does not apply on the wire is left out before anything is worded
/// ([`super::unapplied_query_collection_bounds`]), so a refusal never states a bound this
/// endpoint would have served — and a request whose every violation is such a bound earns no
/// refusal here at all.
///
/// NOT generic over the operation: everything about it is in the input schema and the
/// already-collected violations, so this body is compiled once for the whole service rather
/// than once per operation.
fn stated_refusal(
    violations: Vec<Violation>,
    echoes: &[SubmittedEcho],
    collections: &HashMap<String, String>,
    input_schema: &'static Schema,
) -> Option<(Vec<Violation>, String)> {
    if violations.is_empty() {
        return None;
    }
    let stated: Vec<Violation> = violations
        .into_iter()
        .enumerate()
        .filter(|(_at, violation)| {
            super::unapplied_query_collection_bounds::is_applied(input_schema, violation)
        })
        .map(|(at, violation)| {
            // The collection the walk rendered at this violation's own member path, where it
            // has one: that is the value a clause about a collection quotes. Everything else
            // keeps the echo the walk paired the violation with.
            let echo = collections
                .get(&violation.path)
                .cloned()
                .map(SubmittedEcho::Rendered)
                .or_else(|| echoes.get(at).cloned())
                .unwrap_or(SubmittedEcho::Unrendered);
            let stated = quoting_the_submitted_collection(violation, echo);
            // A collection the walk rendered nothing for is still determined completely by
            // its own count where that count is ZERO: an empty list renders `[]` and an
            // empty map `{}`, whichever way the walk reported it.
            quoting_an_empty_submitted_collection(stated)
        })
        .collect();
    // Every requirement the walk found is one this service does not apply
    // ([`super::unapplied_query_collection_bounds`]), so there is no refusal to word: the
    // request is the layer behind this one's to serve past that walk.
    if stated.is_empty() {
        return None;
    }
    let message = worded(&stated, collections, Some(input_schema))?;
    Some((stated, message))
}

/// How this service words a refusal it is handed WITHOUT the request it was found in — the
/// framework's own seam, which every request that named a modelled operation reaches through
/// the layer below instead.
///
/// The same wording body, asked what that seam can still answer: the one collection a clause
/// can state from the walk's own summary alone is the EMPTY one (`0 items` is `[]`,
/// `0 entries` is `{}`), since no request is in hand to read the elements of any other back
/// from. Which requirements this service APPLIES is not among them either: that is a property of
/// the operation's own input schema ([`super::unapplied_query_collection_bounds`]), which this
/// seam is not handed — so a refusal of a modelled operation is worded by the layer below, which
/// is.
pub(super) fn stated(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let stated: Vec<Violation> = violations
        .iter()
        .cloned()
        .map(quoting_an_empty_submitted_collection)
        .collect();
    if stated.is_empty() {
        return None;
    }
    Some(Refused {
        code: super::BAD_REQUEST_EXCEPTION.to_string(),
        message: worded(&stated, &HashMap::new(), None)?,
    })
}

/// The refusal one request earns against `Op`'s own modelled constraints, read through the
/// framework's own boundary walk — the ONE part of this module that is per operation, and
/// no more of it than the read itself.
fn refusal_of<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, String)> {
    // The mode that RENDERS each collection the walk reached, keyed by the member path a
    // clause about it is stated at: a collection of structures is quoted as well as one of
    // scalars, a map as the entries it holds, and the value a clause quotes is restored up
    // to this service's own ceiling rather than the shared default.
    let (violations, collections, echoes) =
        refusing_violations_with_rendered_collections_and_echoes_up_to::<Op>(
            protocol,
            req,
            MAX_ECHO_POSITIONS,
            MAX_QUOTED_VALUE,
            // A structure is printed over the members the request SET, which is the form the
            // clauses of this service are recorded quoting.
            PrintedStructures::MembersSubmitted,
            modelled_instant,
            wire_float,
        );
    stated_refusal(violations, &echoes, &collections, Op::INPUT_SCHEMA)
}

/// How a wrapper reads one request: the framework's own walk, bound to one operation's input
/// shape, and this service's wording over what it found.
type Refuse = fn(&dyn ServerHttpProtocol, &RtRequest) -> Option<(Vec<Violation>, String)>;

/// One modelled operation, served so that a constraint clause states the value the request
/// carried.
///
/// It makes no routing decision and holds no state: the operation it wraps is the one the
/// generated routing table names for the same key, built from the SAME shared engine, and a
/// request it does not refuse is handed to it untouched — so the framework still owns the
/// whole deserialize -> validate -> handle -> serialize sequence and every status, shape and
/// message it answers with.
///
/// The operation behind it is held ERASED and the walk that reads its input as a function
/// POINTER, so this is ONE type and one compiled `run` for every operation of this service
/// rather than one per operation: nothing in the body below is about which type carried the
/// request.
///
/// The cost is DELIBERATE: a refused request's body is read twice, here and in the
/// operation's own sequence, because the framework hands no already-built input to an
/// operation.
pub struct StatedRefusal {
    operation: Box<dyn ErasedOperation>,
    refuse: Refuse,
    /// Whether this operation's input binds the RESOURCE-OWNER SCOPE to the query string
    /// ([`super::resource_owner_scope`]), read off that operation's own schema when it was
    /// wired. A request of such an operation naming a scope its caller is not entitled to is
    /// refused by the door in front of this service, ahead of every member-level requirement.
    scopes_resource_owner: bool,
}

impl StatedRefusal {
    /// How this service answers `req`, or `None` when `req` breaks no modelled constraint
    /// and is the wrapped operation's to serve.
    ///
    /// The whole answer is decided — and the borrow of the definition it is rendered through
    /// taken and dropped — before any await: `&dyn ErasedServiceDefinition` is not `Sync`.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let definition = svc.definition();
        let (violations, message) = (self.refuse)(definition.protocol(), req)?;
        // Rendered through the framework's own refusal channel, so the status, the envelope
        // and the wire form are the protocol's and only the clause's value half and the
        // member a grouped clause is stated at differ from what that channel would have
        // rendered on its own.
        Some(definition.refusal_response(
            ProtocolError::Invalid(violations),
            Some(Refused {
                code: super::BAD_REQUEST_EXCEPTION.to_string(),
                message,
            }),
            req,
        ))
    }
}

impl ErasedOperation for StatedRefusal {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The stage AHEAD of what the call says: the door resolves the resource-owner scope a
        // read is addressed at before anything behind it reads the call, and a scope this
        // caller is not entitled to leaves it nothing to act for, so it is refused there
        // ([`super::resource_owner_scope`]) rather than answered about the member's own form
        // or about the resource it named.
        if self.scopes_resource_owner
            && super::resource_owner_scope::names_another_accounts_scope(req.uri())
        {
            return ::service_common::served_future::answered(
                ::service_common::front_door::unauthorized_response(),
            );
        }
        match self.refusal(svc, req) {
            Some(refused) => ::service_common::served_future::answered(refused),
            None => self.operation.run(svc, req, ctx),
        }
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// `served` — one modelled operation, or a front standing in front of one — behind this
/// service's own wording layer, with everything per-operation read off `Op` itself: the walk
/// that reads its input, and whether its input binds the resource-owner scope.
///
/// No more of this is generic than the two facts it reads off `Op`: the wrapper itself is built
/// by [`stating`], one compiled body for the whole service rather than one per operation.
fn stating_refusals<Op, Served>(served: Served) -> Box<dyn ErasedOperation>
where
    Op: Operation,
    Served: ErasedOperation + 'static,
{
    stating(
        Box::new(served),
        refusal_of::<Op>,
        super::resource_owner_scope::binds_the_scope(Op::INPUT_SCHEMA),
    )
}

/// The wrapper itself, over an operation already erased and the two facts read off its type.
fn stating(
    operation: Box<dyn ErasedOperation>,
    refuse: Refuse,
    scopes_resource_owner: bool,
) -> Box<dyn ErasedOperation> {
    Box::new(StatedRefusal {
        operation,
        refuse,
        scopes_resource_owner,
    })
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each served behind
/// [`StatedRefusal`] and keyed by its operation shape name — the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by.
macro_rules! wrap_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                stating_refusals::<crate::ops::$module::$operation<Eng>, _>(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                ),
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine and served behind
/// [`StatedRefusal`], keyed by the routing key the protocol resolves — the same key the
/// generated table is keyed by, so this resolves the operation that table would and never
/// re-routes a request.
pub fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    wrap_operations!(
        table,
        engine,
        associate_managed_apis::AssociateManagedApis,
        create_managed_api::CreateManagedApi,
        create_portal::CreatePortal,
        create_portal_preview::CreatePortalPreview,
        create_product::CreateProduct,
        create_product_api_page::CreateProductApiPage,
        create_product_page::CreateProductPage,
        delete_discovery_configuration::DeleteDiscoveryConfiguration,
        delete_managed_api::DeleteManagedApi,
        delete_organization_discovery_configuration::DeleteOrganizationDiscoveryConfiguration,
        delete_portal::DeletePortal,
        delete_product::DeleteProduct,
        delete_product_api_page::DeleteProductApiPage,
        delete_product_page::DeleteProductPage,
        delete_product_sharing_policy::DeleteProductSharingPolicy,
        disassociate_managed_apis::DisassociateManagedApis,
        get_api_inventory_item::GetApiInventoryItem,
        get_discovery_configuration::GetDiscoveryConfiguration,
        get_managed_api::GetManagedApi,
        get_organization_discovery_configuration::GetOrganizationDiscoveryConfiguration,
        get_portal::GetPortal,
        get_product::GetProduct,
        get_product_api_page::GetProductApiPage,
        get_product_page::GetProductPage,
        get_product_sharing_policy::GetProductSharingPolicy,
        list_api_inventory_items::ListApiInventoryItems,
        list_discovery_statuses::ListDiscoveryStatuses,
        list_managed_api_events::ListManagedApiEvents,
        list_managed_apis::ListManagedApis,
        list_portals::ListPortals,
        list_product_api_pages::ListProductApiPages,
        list_product_pages::ListProductPages,
        list_products::ListProducts,
        list_tags_for_resource::ListTagsForResource,
        put_discovery_configuration::PutDiscoveryConfiguration,
        put_organization_discovery_configuration::PutOrganizationDiscoveryConfiguration,
        put_product_sharing_policy::PutProductSharingPolicy,
        start_discovery::StartDiscovery,
        stop_discovery::StopDiscovery,
        tag_resource::TagResource,
        update_portal::UpdatePortal,
        update_portal_publish_status::UpdatePortalPublishStatus,
        update_product::UpdateProduct,
        update_product_api_page::UpdateProductApiPage,
        update_product_page::UpdateProductPage,
    );
    // The one operation of this model that binds a COLLECTION to the query string, served
    // behind the front that admits a collection past the `@length` this endpoint does not apply
    // to such a member ([`super::unapplied_query_collection_bounds`]) — inside the same wording
    // layer as every other operation, so a requirement this service DOES apply is still refused
    // and still worded the one way.
    table.add_operation(
        <crate::ops::untag_resource::UntagResource<Eng> as Operation>::NAME,
        stating_refusals::<crate::ops::untag_resource::UntagResource<Eng>, _>(
            super::unapplied_query_collection_bounds::WhateverTheQueryCollectionsLength::new(
                crate::ops::untag_resource::UntagResource::new(Arc::clone(engine)),
            ),
        ),
    );
    table
}
