// SPDX-License-Identifier: CC0-1.0

//! @op BatchAssociateResource
//!
//! Associates resource URIs with a Firewall Manager resource set. A MUTATING
//! operation: the set's membership is a SET of URIs, so associating the same URI
//! twice is the same association.
//!
//! Which resources a set holds is part of the set, so a call that really adds a
//! member changed the set and the `LastUpdateTime` every reader reports moves to
//! that instant, while one that adds nothing leaves it exactly where it was
//! ([`crate::state::ResourceSetRecord::set_resources`]).
//!
//! Administrator-gated, like every organisation-scoped Firewall Manager
//! operation: with no Firewall Manager default administrator association in this
//! account/Region the call is refused by [`crate::state::require_administrator`]
//! BEFORE the `ResourceSetIdentifier` is looked up and before any item is
//! examined, so a nonexistent resource-set id AND a malformed item ARN both get
//! the authorization refusal rather than `ResourceNotFoundException` or a
//! per-item `FailedItems` result.
//!
//! The administrative scope governing the resource set decides whether its
//! membership may be changed at all: changing which resources a set holds is
//! editing the set, and one reported `OUT_OF_ADMIN_SCOPE` is a set the
//! administrator "can view … but they can't edit or delete", so the whole batch
//! is refused with the modelled `InvalidOperationException`
//! ([`crate::state::ComAmazonawsFmsAwsfms20180101State::resource_set_mutation_refusal`])
//! and the membership is left as it was.
//!
//! With an administrator associated, an identifier that names no stored resource
//! set is `ResourceNotFoundException`, and each item is classified
//! INDEPENDENTLY: one that cannot be associated is reported in `FailedItems`
//! with the `FailedItemReason` it failed on, while the rest of the batch is
//! associated — a batch is not all-or-nothing. Which accounts a resource may
//! belong to is the organization's membership as
//! [`crate::state::organization_member_accounts`] defines it: the accounts AWS
//! Organizations records as belonging to the caller's organization — membership
//! is that service's own state — together with the ones this service records as
//! the organization's
//! ([`crate::state::ComAmazonawsFmsAwsfms20180101State::member_accounts`], the
//! same definition `ListMemberAccounts` reports), which is the SAME set
//! `ListDiscoveredResources` weighs a `MemberAccountIds` account against.
//!
//! An item the set ALREADY holds is a member, and is classified no further: it
//! became a member when it was associated, and what the set admits can be
//! rewritten afterwards (`PutResourceSet` replaces the `ResourceTypeList` and
//! keeps the membership, and which accounts belong to the organization changes
//! on its own), so a member weighed against the current classification could be
//! reported as having failed to associate while staying associated — a
//! `FailedItems` entry contradicting what `GetResourceSet` and
//! `ListResourceSetResources` report. Associating a URI the set holds is the
//! same association, so such an item fails nothing and changes nothing. That is
//! the reading [`crate::state::resource_set_batch_item`] makes for BOTH halves
//! of this membership API, so the associating and the disassociating sides
//! cannot read the same held member differently.
//!
//! An item is judged on the ARN fields it CARRIES, which is what keeps the
//! resources `ListDiscoveredResources` reports as available to be associated
//! associable: a global service's ARN carries no Region and an account-less
//! service's carries no account, and an empty field names nothing to disagree
//! with, while the resource type is read off the ARN as its owning service
//! spells it — under that service's own ARN namespace, since a declared resource
//! type names the one service that owns resources of it
//! (see [`crate::state::resource_set_item_failure_reason`]).
//!
//! The Region those fields are judged against is the resource SET's own — the
//! Region its ARN names, which its `ResourceSetStatus` and the mutation gate
//! above are derived from — and not the Region the request was signed for: a
//! resource set is a regional resource holding the resources of its Region, so
//! the same stored set admits and refuses the same items whichever Region the
//! call that edits it addresses, and no call can accept a resource of one Region
//! into the membership of a set that belongs to another.
//!
//! Both sizes a caller controls here are BOUNDED: how many items one call may
//! carry ([`crate::state::MAX_RESOURCE_SET_ITEMS_PER_CALL`]) and how many
//! resources one resource set may hold ([`MAX_RESOURCES_PER_RESOURCE_SET`]), so
//! neither the per-call work nor the stored membership can grow without limit.
//! The membership bound is weighed against the membership the call would LEAVE,
//! which is the value the write stores: that membership is a set, so what the
//! call adds is the DISTINCT URIs it names that the set does not already hold,
//! however many times it names each of them.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `BatchAssociateResource::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `BatchAssociateResource`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-fms-awsfms-20180101/smithy-model/com-amazonaws-fms-awsfms-20180101.json")
//! ```
//!
//! Associate resources to a Firewall Manager resource set.
//!
//! ## Input
//!
//! * `Items` (IdentifierList) **required** — The uniform resource identifiers (URIs) of
//!   resources that should be associated to the resource set. The URIs must be Amazon
//!   Resource Names (ARNs).
//! * `ResourceSetIdentifier` (Identifier, len 1..2048, pattern
//!   ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$) **required** — A unique identifier for the resource
//!   set, used in a request to refer to the resource set.
//!
//! ## Output
//!
//! * `FailedItems` (FailedItemList) **required** — The resources that failed to associate to
//!   the resource set.
//! * `ResourceSetIdentifier` (Identifier, len 1..2048, pattern
//!   ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$) **required** — A unique identifier for the resource
//!   set, used in a request to refer to the resource set.
//!
//! ## Errors
//!
//! * `InternalErrorException` (HTTP 400) — The operation failed because of a system problem,
//!   even though the request was valid. Retry your request.
//! * `InvalidInputException` (HTTP 400) — The parameters of the request were invalid.
//! * `InvalidOperationException` (HTTP 400) — The operation failed because there was nothing
//!   to do or the operation wasn't possible. For example, you might have submitted an
//!   AssociateAdminAccount request for an account ID that was already set as the Firewall
//!   Manager administrator. Or you might have tried to access a Region that's disabled by
//!   default, and that you need to enable for the Firewall Manager administrator account and
//!   for Organizations before you can access it.
//! * `LimitExceededException` (HTTP 400) — The operation exceeds a resource limit, for
//!   example, the maximum number of policy objects that you can create for an Amazon Web
//!   Services account. For more information, see Firewall Manager Limits in the WAF Developer
//!   Guide.
//! * `ResourceNotFoundException` (HTTP 400) — The specified resource was not found.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `BatchAssociateResourceError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-fms-awsfms-20180101.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `BatchAssociateResourceError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.fms#BatchAssociateResource")]
#[derive(Debug)]
pub enum BatchAssociateResourceErrorModeled {
    InternalErrorException(InternalErrorException),
    InvalidInputException(InvalidInputException),
    InvalidOperationException(InvalidOperationException),
    LimitExceededException(LimitExceededException),
    ResourceNotFoundException(ResourceNotFoundException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::batch_associate_resource::BatchAssociateResourceError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type BatchAssociateResourceError = crate::scaffolded::Scaffolded<BatchAssociateResourceErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<BatchAssociateResourceErrorModeled> for BatchAssociateResourceError {
    fn from(modeled: BatchAssociateResourceErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The number of resources one resource set may hold.
///
/// An EMULATOR-CHOSEN bound, not an AWS-documented quota number (Firewall
/// Manager's published resource-set quotas are adjustable), and the membership
/// twin of `PutResourceSet`'s bound on how many resource sets exist: what is
/// modelled is the BEHAVIOUR — the service bounds how much an account can
/// accumulate and answers `LimitExceededException` once the bound is reached,
/// the condition that error's own documentation names — so repeated calls
/// cannot grow one set's stored membership without limit.
///
/// `pub` so this crate's test suite weighs a batch against the bound the handler
/// applies rather than against a second copy of the number.
pub const MAX_RESOURCES_PER_RESOURCE_SET: usize = 500;

/// The `BatchAssociateResource` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct BatchAssociateResource<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> BatchAssociateResource<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for BatchAssociateResource<Eng>
{
    type Input = BatchAssociateResourceInput;
    type Output = BatchAssociateResourceOutput;
    type Error = BatchAssociateResourceError;

    const NAME: &'static str = "BatchAssociateResource";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::BATCH_ASSOCIATE_RESOURCE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::BATCH_ASSOCIATE_RESOURCE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(BatchAssociateResourceErrorModeled::InternalErrorException(
                InternalErrorException {
                    message: Some("the Firewall Manager store is unavailable".to_string()),
                },
            )
            .into());
        };

        let now = ::std::time::SystemTime::now();
        // The Region the REQUEST addresses, which is what the authorization gate
        // names in its refusal. It is NOT what decides which resources the set
        // may hold: that is the set's own Region, read off the stored record
        // below (`crate::state::ResourceSetBatchBasis::region`).
        let request_region = crate::state::request_region(ctx.parts());
        // The accounts the discoverable inventory reports resources in, read
        // BEFORE this service's store is locked: that read locks the stores of
        // the services that own those resources, and this service holds no lock
        // of its own while it does (see `crate::state::discoverable_accounts`).
        let discoverable = crate::state::discoverable_accounts(&*self.engine, &request_region);
        // The accounts AWS Organizations records as belonging to the caller's
        // organization, read here for the same lock-order reason: that read takes
        // the Organizations store's lock, so it is made before this store's guard
        // is (see `crate::state::caller_organization_accounts`).
        let roster = crate::state::caller_organization_accounts(&*self.engine);
        let mut store = state.lock();
        // The authorization gate, BEFORE the resource set is looked up and before
        // any item is examined.
        crate::state::require_administrator_at(&store, &request_region, now)?;

        // The batch is bounded before anything is classified: the model declares
        // no length for `Items`, so this is where the per-call work is capped.
        if input.items.len() > crate::state::MAX_RESOURCE_SET_ITEMS_PER_CALL {
            return Err(BatchAssociateResourceErrorModeled::InvalidInputException(
                InvalidInputException {
                    message: Some(format!(
                        "Items must name at most {} resources in one call; {} were sent",
                        crate::state::MAX_RESOURCE_SET_ITEMS_PER_CALL,
                        input.items.len()
                    )),
                },
            )
            .into());
        }

        let Some(id) = crate::state::resolve_resource_set_id(&store, &input.resource_set_identifier)
        else {
            return Err(
                BatchAssociateResourceErrorModeled::ResourceNotFoundException(
                    crate::state::resource_not_found(),
                )
                .into(),
            );
        };

        // Changing which resources a set holds is editing the set, so it is the
        // administrator's to do only while the administrative scope governing
        // that set covers it: a set reported `OUT_OF_ADMIN_SCOPE` is one "the
        // administrator can view … but they can't edit or delete"
        // ([`crate::state::ComAmazonawsFmsAwsfms20180101State::resource_set_mutation_refusal`]),
        // so the whole batch is refused before any item is classified and the
        // membership is left exactly as it was.
        if let Some(refusal) = store
            .resource_sets
            .get(&id)
            .and_then(|existing| store.resource_set_mutation_refusal(existing, now))
        {
            return Err(
                BatchAssociateResourceErrorModeled::InvalidOperationException(refusal).into(),
            );
        }

        // The set's own Region, its `ResourceTypeList` and its current
        // membership, all read ONCE before anything is written, through the step
        // both batch membership operations share
        // ([`crate::state::resource_set_batch_basis`]) — including its not-found
        // channel, so no change here can classify a batch against an empty
        // `ResourceTypeList`. The Region is the SET's, read from the same record
        // under the same held lock as the mutation gate above: a resource set is
        // a regional resource holding the resources of ITS Region, so which items
        // it can hold cannot depend on the Region the editing call was signed
        // for.
        let basis = crate::state::resource_set_batch_basis(&store, &id)
            .map_err(BatchAssociateResourceErrorModeled::ResourceNotFoundException)?;
        let partition = crate::state::emulator_partition();
        let accounts = crate::state::organization_member_accounts(
            roster,
            crate::state::organization_accounts(&store, discoverable, now),
        );
        let mut failed_items = Vec::new();
        let mut associated = Vec::new();
        for uri in &input.items {
            match crate::state::resource_set_batch_item(uri, &basis, &partition, &accounts) {
                // A resource the set ALREADY holds is associated: it became a
                // member when it was associated, and the set's
                // `ResourceTypeList` — and the organization's accounts — can
                // change afterwards, so re-reading a member against the current
                // classification would report a resource this very service
                // holds associated as one that "failed to associate" while
                // leaving it a member. Associating it again is the same
                // association, so the call changed nothing for it
                // ([`crate::state::ResourceSetBatchItem::Held`], the reading the
                // disassociating half makes of the same item).
                crate::state::ResourceSetBatchItem::Held => {}
                crate::state::ResourceSetBatchItem::Associable => associated.push(uri.clone()),
                crate::state::ResourceSetBatchItem::Failed(reason) => {
                    failed_items.push(FailedItem {
                        uri: Some(uri.clone()),
                        reason: Some(reason.to_string()),
                    });
                }
            }
        }

        // The stored membership is bounded too, and the bound is weighed against
        // the membership this call would LEAVE — the very value written below,
        // built here so the arithmetic and the write cannot disagree. That
        // membership is a SET, so what the call ADDS is the DISTINCT URIs it
        // names that the set does not already hold: re-associating a resource the
        // set holds changes nothing, and naming one resource twice in one call is
        // the same association as naming it once, so neither can be refused for
        // crossing the bound.
        let holding = basis.held.len();
        let mut membership = basis.held;
        membership.extend(associated);
        let added = membership.len() - holding;
        if membership.len() > MAX_RESOURCES_PER_RESOURCE_SET {
            return Err(BatchAssociateResourceErrorModeled::LimitExceededException(
                LimitExceededException {
                    message: Some(format!(
                        "resource set {id} holds {holding} of the maximum \
                         {MAX_RESOURCES_PER_RESOURCE_SET} resources, so {added} more cannot be \
                         associated"
                    )),
                },
            )
            .into());
        }

        // The membership is written through the record's own single writer, so
        // the set's `LastUpdateTime` moves to the instant its membership changed
        // and its `UpdateToken` rotates with it, and both stay put when a call
        // changed nothing — re-associating a resource the set already holds is
        // the same association
        // ([`crate::state::ResourceSetRecord::set_resources`]), reached through
        // the shared writer so the write cannot be dropped silently.
        crate::state::write_resource_set_resources(&mut store, &id, membership, now)
            .map_err(BatchAssociateResourceErrorModeled::ResourceNotFoundException)?;
        Ok(BatchAssociateResourceOutput {
            resource_set_identifier: id,
            failed_items,
        })
    }
}
