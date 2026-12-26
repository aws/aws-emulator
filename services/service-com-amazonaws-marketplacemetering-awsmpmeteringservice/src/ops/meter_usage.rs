// SPDX-License-Identifier: CC0-1.0

//! @op MeterUsage
//!
//! Appends one metering record to this service's ledger and returns the
//! `MeteringRecordId` it stored the record under. Everything the answer depends on
//! is persisted state: the product's published dimensions and entitled customers,
//! the hour bucket the reported `Timestamp` falls in, and the `ClientToken` the
//! request arrived with.
//!
//! * The model gives this operation TWO duplicate-validation regimes, and the request's
//!   `ClientToken` is what selects between them:
//!   * With NO `ClientToken`, the same (product, customer, dimension, hour) reported
//!     again with the SAME quantity replays the stored id — "The Timestamp request
//!     parameter is rounded down to the hour and used to enforce this once-per-hour rule
//!     for idempotency" — and with a DIFFERENT quantity is a `DuplicateRequestException`.
//!   * WITH one, that token is the whole of the duplicate validation: "The Timestamp
//!     request parameter is not rounded down to the hour and is not used for duplicate
//!     validation. Requests with duplicate Timestamps are aggregated as long as the
//!     ClientToken is unique." So a token the ledger has not seen meters usage of its
//!     own even where the hour it reports already holds records: the hour is no
//!     de-duplication key in this regime, and the instant a token's request reported is
//!     compared as the VALUE it passed, never as the hour it falls in (see the
//!     `ClientToken` bullet below).
//! * `UsageQuantity` and `UsageQuantityAsDecimal` are two spellings of ONE quantity:
//!   at most one of them may be present, and it is the VALUE that is compared, never
//!   the text — "Quantities are compared by value when checking for duplicate or
//!   retried requests, so `17`, `17.0`, and `17.00` are the same quantity." Usage
//!   allocations split that quantity, so they must spell their shares in the matching
//!   member and add up to it.
//! * A `ClientToken` seen before replays its stored id when every member describing the
//!   reported usage matches, and is an `IdempotencyConflictException` (HTTP 409) when one
//!   does not — "Passing the same value to a later call to an operation requires that you
//!   also pass the same value for all other parameters. ... If you retry the operation with
//!   the same `ClientToken`, but with different parameters, the retry fails with an
//!   `IdempotencyConflictException` error." The retry is therefore compared member by
//!   member on the VALUES it passed, normalizing only what the model says carries no
//!   meaning of its own: the quantity by value ("`17`, `17.0`, and `17.00` are the same
//!   quantity") and the allocations as the set of tagged buckets they split it into. The
//!   reported instant is NOT normalized here — the once-per-hour rounding is the
//!   token-less regime's rule, and this is the regime the model says the `Timestamp` is
//!   not rounded down in — so a retry that re-stamps `now`, even inside the same hour,
//!   passed a different value for that parameter and conflicts. A retry that respells its
//!   quantity or lists the same buckets in another order replays its record. The ledger
//!   is only READ there, so the answer does not depend on whether
//!   this call goes on to write: a `DryRun` retry carrying a consumed token takes those
//!   same two answers. `DryRun` is the mode the call runs in, not part of the usage the
//!   token stands for, so it is no part of what a retry is compared against.
//! * `DryRun` validates and returns without writing anything, so no later dedup or
//!   `BatchMeterUsage` call can see the dry-run request; with nothing recorded there
//!   is no record id to report. `MeterUsageRequest$DryRun` reads "Checks whether you
//!   have the permissions required for the action, but does not make the request. If
//!   you have the permissions, the request returns `DryRunOperation`; otherwise, it
//!   returns `UnauthorizedException`", but this model declares NEITHER shape — not as
//!   an error of this operation, not anywhere in the service — and `MeterUsageResult`
//!   has only the optional `MeteringRecordId` to answer in. The emulator verifies the
//!   request's signature before a handler runs, so a dry run that reaches here has the
//!   permissions: it is reported as the success that made no request, with the one
//!   optional output member left out because no record was stored. Answering an
//!   unmodelled `DryRunOperation` code, or inventing a record id for a record that
//!   does not exist, would both be worse. What `DryRun` governs is the WRITE alone:
//!   every answer this request takes from the ledger as it already stands — what a
//!   consumed `ClientToken` stands for, and what the hour it reports already holds — is
//!   a pure read, so a dry run takes it exactly as the report that would write, and the
//!   duplicate rules above hold with no dry-run exception.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `MeterUsage::new(engine)` and drives it through the centralized request walk:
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
//! # Modeled contract for `MeterUsage`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/smithy-model/com-amazonaws-marketplacemetering-awsmpmeteringservice.json")
//! ```
//!
//! As a seller, your software hosted in the buyer's Amazon Web Services account uses this
//! API action to emit metering records directly to Amazon Web Services Marketplace. You
//! must use the following buyer Amazon Web Services account credentials to sign the API
//! request. For Amazon EC2 deployments, your software must use the IAM role for Amazon EC2
//! to sign the API call for MeterUsage API operation. For Amazon EKS deployments, your
//! software must use IAM roles for service accounts (IRSA) to sign the API call for the
//! MeterUsage API operation. Using EKS Pod Identity, the node role, or long-term access
//! keys is not supported. For Amazon ECS deployments, your software must use Amazon ECS
//! task IAM role to sign the API call for the MeterUsage API operation. Using the node role
//! or long-term access keys are not supported. For Amazon Bedrock AgentCore Runtime
//! deployments, your software must use the AgentCore Runtime execution role to sign the API
//! call for the MeterUsage API operation. Long-term access keys are not supported. The
//! handling of MeterUsage requests varies between Amazon Bedrock AgentCore Runtime and
//! non-Amazon Bedrock AgentCore deployments. For non-Amazon Bedrock AgentCore Runtime
//! deployments, you can only report usage once per hour for each dimension. For AMI-based
//! products, this is per dimension and per EC2 instance. For container products, this is
//! per dimension and per ECS task or EKS pod. You can't modify values after they're
//! recorded. If you report usage before a current hour ends, you will be unable to report
//! additional usage until the next hour begins. The Timestamp request parameter is rounded
//! down to the hour and used to enforce this once-per-hour rule for idempotency. For
//! requests that are identical after the Timestamp is rounded down, the API is idempotent
//! and returns the metering record ID. For Amazon Bedrock AgentCore Runtime deployments,
//! you can report usage multiple times per hour for the same dimension. You do not need to
//! aggregate metering records by the hour. You must include an idempotency token in the
//! ClientToken request parameter. If using an Amazon SDK or the Amazon Web Services CLI,
//! you must use the latest version which automatically includes an idempotency token in the
//! ClientToken request parameter so that the request is processed successfully. The
//! Timestamp request parameter is not rounded down to the hour and is not used for
//! duplicate validation. Requests with duplicate Timestamps are aggregated as long as the
//! ClientToken is unique. If you submit records more than six hours after events occur, the
//! records won't be accepted. The timestamp in your request determines when an event is
//! recorded. You can optionally include multiple usage allocations, to provide customers
//! with usage data split into buckets by tags that you define or allow the customer to
//! define. For Amazon Web Services Regions that support MeterUsage, see MeterUsage Region
//! support for Amazon EC2 and MeterUsage Region support for Amazon ECS and Amazon EKS.
//!
//! ## Input
//!
//! * `ClientToken` (ClientToken, len 1..64, @idempotencyToken) — Specifies a unique,
//!   case-sensitive identifier that you provide to ensure the idempotency of the request.
//!   This lets you safely retry the request without accidentally performing the same
//!   operation a second time. Passing the same value to a later call to an operation requires
//!   that you also pass the same value for all other parameters. We recommend that you use a
//!   UUID type of value. If you don't provide this value, then Amazon Web Services generates
//!   a random one for you. If you retry the operation with the same ClientToken, but with
//!   different parameters, the retry fails with an IdempotencyConflictException error.
//! * `DryRun` (Boolean) — Checks whether you have the permissions required for the action,
//!   but does not make the request. If you have the permissions, the request returns
//!   DryRunOperation; otherwise, it returns UnauthorizedException. Defaults to false if not
//!   specified.
//! * `ProductCode` (ProductCode, len 0..255, pattern ^[-a-zA-Z0-9/=:_.@]*$) **required** —
//!   Product code is used to uniquely identify a product in Amazon Web Services Marketplace.
//!   The product code should be the same as the one used during the publishing of a new
//!   product.
//! * `Timestamp` (Timestamp) **required** — Timestamp, in UTC, for which the usage is being
//!   reported. Your application can meter usage for up to six hours in the past. Make sure
//!   the timestamp value is not before the start of the software usage.
//! * `UsageAllocations` (UsageAllocations, len 1..2500) — The set of UsageAllocations to
//!   submit. The sum of all UsageAllocation quantities must equal the UsageQuantity of the
//!   MeterUsage request, and each UsageAllocation must have a unique set of tags (include no
//!   tags).
//! * `UsageDimension` (UsageDimension, len 1..255, pattern ^[\s\S]+$) **required** — It will
//!   be one of the fcp dimension name provided during the publishing of the product.
//! * `UsageQuantity` (UsageQuantity, range 0..2147483647) — Consumption value for the hour.
//!   Defaults to 0 if not specified.
//!
//! ## Output
//!
//! * `MeteringRecordId` (String) — Metering record id.
//!
//! ## Errors
//!
//! * `CustomerNotEntitledException` (HTTP 400) — Exception thrown when the customer does not
//!   have a valid subscription for the product.
//! * `DuplicateRequestException` (HTTP 400) — A metering record has already been emitted by
//!   the same EC2 instance, ECS task, or EKS pod for the given {usageDimension, timestamp}
//!   with a different usageQuantity.
//! * `IdempotencyConflictException` (HTTP 409) — The ClientToken is being used for multiple
//!   requests.
//! * `InternalServiceErrorException` (HTTP 500) — An internal error has occurred. Retry your
//!   request. If the problem persists, post a message with details on the Amazon Web Services
//!   forums.
//! * `InvalidEndpointRegionException` (HTTP 400) — The endpoint being called is in a Amazon
//!   Web Services Region different from your EC2 instance, ECS task, or EKS pod. The Region
//!   of the Metering Service endpoint and the Amazon Web Services Region of the resource must
//!   match.
//! * `InvalidProductCodeException` (HTTP 400) — The product code passed does not match the
//!   product code used for publishing the product.
//! * `InvalidTagException` (HTTP 400) — The tag is invalid, or the number of tags is greater
//!   than 5.
//! * `InvalidUsageAllocationsException` (HTTP 400) — Sum of allocated usage quantities is not
//!   equal to the usage quantity.
//! * `InvalidUsageDimensionException` (HTTP 400) — The usage dimension does not match one of
//!   the UsageDimensions associated with products.
//! * `ThrottlingException` (HTTP 400) — The calls to the API are throttled.
//! * `TimestampOutOfBoundsException` (HTTP 400) — The timestamp value passed in the
//!   UsageRecord is out of allowed range. For BatchMeterUsage, if any of the records are
//!   outside of the allowed range, the entire batch is not processed. You must remove invalid
//!   records and try again.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `MeterUsageError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-marketplacemetering-awsmpmeteringservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `MeterUsageError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.marketplacemetering#MeterUsage")]
#[derive(Debug)]
pub enum MeterUsageErrorModeled {
    CustomerNotEntitledException(CustomerNotEntitledException),
    DuplicateRequestException(DuplicateRequestException),
    IdempotencyConflictException(IdempotencyConflictException),
    InternalServiceErrorException(InternalServiceErrorException),
    InvalidEndpointRegionException(InvalidEndpointRegionException),
    InvalidProductCodeException(InvalidProductCodeException),
    InvalidTagException(InvalidTagException),
    InvalidUsageAllocationsException(InvalidUsageAllocationsException),
    InvalidUsageDimensionException(InvalidUsageDimensionException),
    ThrottlingException(ThrottlingException),
    TimestampOutOfBoundsException(TimestampOutOfBoundsException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::meter_usage::MeterUsageError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type MeterUsageError = crate::scaffolded::Scaffolded<MeterUsageErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<MeterUsageErrorModeled> for MeterUsageError {
    fn from(modeled: MeterUsageErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `MeterUsage` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct MeterUsage<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> MeterUsage<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for MeterUsage<Eng>
{
    type Input = MeterUsageInput;
    type Output = MeterUsageOutput;
    type Error = MeterUsageError;

    const NAME: &'static str = "MeterUsage";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::METER_USAGE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::METER_USAGE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // Nothing of the request is held to a requirement the model does not declare: the
        // shape `ProductCode` targets admits a value of no characters at all (`@length` floor
        // 0, and `^[-a-zA-Z0-9/=:_.@]*$` matches the empty string), so a request naming no
        // product carries a member the API accepts and is judged by what follows — the
        // caller's platform below, and the seller's catalog after it
        // ([`crate::service::product_code`]).
        //
        // One quantity, in whichever of the two members spelled it. A request that
        // names both members cannot be read as one quantity at all, and the model
        // declares no error of this operation for a member combination that cannot
        // hold together, so it is refused as invalid input — which, like every other
        // reading of the request, is answered before the caller is judged.
        let reported = crate::state::reported_quantity_or_zero(
            input.usage_quantity,
            input.usage_quantity_as_decimal.as_deref(),
            crate::state::METER_USAGE_QUANTITY_MEMBERS,
        )
        .map_err(MeterUsageError::validation)?;

        // Whether the allocations this request carries are tag sets at all is read off the
        // tags themselves, with the rest of the request: an allocation naming one key twice
        // carries an invalid tag, which is its own modelled refusal.
        if let Some(message) = crate::state::allocation_tags_problem(
            input.usage_allocations.as_deref().unwrap_or_default(),
        ) {
            return Err(MeterUsageErrorModeled::InvalidTagException(
                InvalidTagException {
                    message: Some(message),
                },
            )
            .into());
        }

        // The allocations split the quantity this SAME request reported, so whether they
        // add up — and whether they spell their shares in the matching member — is
        // arithmetic among the members the request carries and nothing else: it is read
        // with the tags above, before the caller or the seller's catalog is consulted.
        if let Some(message) = crate::state::allocations_problem(
            input.usage_allocations.as_deref().unwrap_or_default(),
            reported,
        ) {
            return Err(MeterUsageErrorModeled::InvalidUsageAllocationsException(
                InvalidUsageAllocationsException {
                    message: Some(message),
                },
            )
            .into());
        }

        // The reported instant must lie inside the window the model states for this
        // operation: no later than now, and no earlier than six hours ago. That is the
        // request's own `Timestamp` against the clock — nothing of the caller or the
        // catalog enters it — so it is answered with the readings above.
        let timestamp_secs = input.timestamp.secs();
        let now = crate::state::now_epoch_secs();
        if let Some(message) = crate::state::usage_instant_problem(
            timestamp_secs,
            now,
            crate::state::METER_USAGE_WINDOW,
        ) {
            return Err(MeterUsageErrorModeled::TimestampOutOfBoundsException(
                TimestampOutOfBoundsException {
                    message: Some(message),
                },
            )
            .into());
        }

        // Then WHO may meter at all. This operation is served only to software signing with
        // the compute platform's own role, so a caller presenting any other credential is
        // refused before the seller's catalog is consulted: the request is fine, the caller
        // cannot meter from where it is.
        if !crate::service::caller_platform::signed_by_a_platform_role(ctx) {
            return Err(MeterUsageError::access_denied(
                crate::service::caller_platform::METER_USAGE_UNSUPPORTED_CALLER_MESSAGE,
            ));
        }

        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            MeterUsageErrorModeled::InternalServiceErrorException(InternalServiceErrorException {
                message: Some("the metering store is unavailable".to_string()),
            })
        })?;
        let mut state = state.lock();

        // The buyer's credentials sign this call, so the usage is metered against the
        // caller's own account: the one canonical account this emulator vends. The buyer is
        // therefore named by its account id alone, which is the pair every decision about
        // whose usage this is — entitlement and the ledger alike — is taken over.
        let customer = ::engine::emulator_account_id().to_string();
        let caller = crate::state::CustomerIdentity::new(None, Some(&customer));
        let quantity = reported.value;
        let allocations = input.usage_allocations.clone().unwrap_or_default();

        // Whether the catalog holds the code the request named, and the sentence a code it
        // does not hold is refused with, are the service's one decision
        // ([`crate::state::ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::published_product`]).
        let product = state
            .published_product(&input.product_code)
            .map_err(MeterUsageErrorModeled::InvalidProductCodeException)?;
        // Whether a grant of this product to this caller is in force at the instant this
        // call meters, and the sentence a caller without one is refused with, are the
        // service's one decision ([`crate::state::ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::entitlement_refusal_at`]):
        // the seller's published set says who holds a grant and the granted licences say
        // when those grants are in force, so a grant that ran to its end date or has not
        // started yet entitles nobody. The buyer's own credentials sign this call, so the
        // caller is named by its account id.
        if let Some(refusal) =
            state.entitlement_refusal_at(&input.product_code, caller, timestamp_secs)
        {
            return Err(MeterUsageErrorModeled::CustomerNotEntitledException(refusal).into());
        }
        // Whether the product was published with the dimension this call reports, and the
        // sentence a dimension it was not published with is refused with, are the service's
        // one decision ([`crate::state::Product::dimension_refusal`]).
        if let Some(refusal) =
            product.dimension_refusal(&input.usage_dimension, &input.product_code)
        {
            return Err(MeterUsageErrorModeled::InvalidUsageDimensionException(refusal).into());
        }

        // What a `ClientToken` already stands for is READ from the ledger, so it answers
        // every call carrying one, whatever mode that call runs in: looking a token up
        // writes nothing, and the token stands for the usage that was reported, which is
        // what a retry is compared against. The retry has to pass "the same value for all
        // other parameters", so the comparison is over the values it passed — the instant
        // to the second, the quantity by value, the allocations as a set (see
        // `meter_usage_fingerprint`). `DryRun` only selects whether the reported usage is
        // carried out, so it is no part of that comparison — hence this runs ABOVE the
        // dry-run return, and a dry-run retry is refused or replayed exactly as the retry
        // that would write.
        let fingerprint = crate::state::meter_usage_fingerprint(
            &input.product_code,
            &input.usage_dimension,
            timestamp_secs,
            quantity,
            &allocations,
        );
        if let Some(entry) = input
            .client_token
            .as_deref()
            .and_then(|token| state.idempotency.get(token))
        {
            if entry.request_fingerprint != fingerprint {
                return Err(MeterUsageErrorModeled::IdempotencyConflictException(
                    IdempotencyConflictException {
                        message: Some(
                            "The ClientToken is being used for multiple requests".to_string(),
                        ),
                    },
                )
                .into());
            }
            return Ok(MeterUsageOutput {
                metering_record_id: Some(entry.metering_record_id.clone()),
            });
        }

        // WHICH duplicate validation this request is subject to is decided by whether it
        // carries an idempotency token, because the model gives the operation two regimes
        // and says which applies when:
        //
        // * carrying NO `ClientToken`, usage may be reported once per (dimension, hour) —
        //   "The Timestamp request parameter is rounded down to the hour and used to
        //   enforce this once-per-hour rule for idempotency" — so the hour bucket decides:
        //   the same quantity replays the id already stored for that hour, and a different
        //   one is a duplicate request, because a recorded value cannot be modified.
        // * carrying one, that token is the whole of the validation — "The Timestamp
        //   request parameter is not rounded down to the hour and is not used for
        //   duplicate validation. Requests with duplicate Timestamps are aggregated as
        //   long as the ClientToken is unique" — so a token the ledger has not seen (which
        //   is every token reaching here, the seen ones being answered above) meters usage
        //   of its own, however much the hour it reports already holds.
        //
        // What is written is stored at the instant it reports under either regime, and this
        // lookup searches the hour that instant falls in: the index answers a LATER call
        // that carries no token, and such a call may report an hour only where nothing has
        // metered it yet. A second write into an hour the index already holds — which only
        // the token regime can make — leaves the entry for its own instant naming the record
        // that instant was first metered with ("You can't modify values after they're
        // recorded"), so a token the ledger has forgotten re-reports its usage without
        // repointing what the once-per-hour rule answers.
        let already_metered = if input.client_token.is_some() {
            None
        } else {
            state
                .dedup_entry_in_hour(
                    &input.product_code,
                    // This operation's request names no agreement at all: it meters against
                    // the product code it carries.
                    "",
                    caller,
                    &input.usage_dimension,
                    timestamp_secs,
                )
                .cloned()
        };
        // What the hour already holds is READ from the ledger, so — exactly as for the
        // `ClientToken` lookup above, and for the same reason — both answers it yields are
        // given to every call reporting that hour, whatever mode that call runs in: the
        // record was there before this request arrived, looking it up writes nothing, and
        // neither answer depends on whether this call goes on to write. So a dry run of an
        // hour already metered with a different quantity is refused like the report that
        // would write, and a dry run repeating the quantity the hour holds replays the id
        // stored for it rather than claiming the hour is free.
        if let Some(entry) = already_metered {
            if entry.quantity != quantity {
                return Err(MeterUsageErrorModeled::DuplicateRequestException(
                    DuplicateRequestException {
                        message: Some(format!(
                            "A metering record has already been emitted for dimension {} in this hour with a different usage quantity",
                            input.usage_dimension
                        )),
                    },
                )
                .into());
            }
            return Ok(MeterUsageOutput {
                metering_record_id: Some(entry.metering_record_id),
            });
        }

        // `DryRun` checks the request and stops HERE — after every answer the ledger
        // already holds for it has been given, and before the only thing the mode governs,
        // the write: nothing is written, so neither this operation's de-duplication nor
        // `BatchMeterUsage` can ever see this request, and there is no stored record to
        // name a `MeteringRecordId` for.
        if input.dry_run.unwrap_or(false) {
            return Ok(MeterUsageOutput {
                metering_record_id: None,
            });
        }

        let metering_record_id = state.mint_metering_record_id();
        state.record_usage(crate::state::MeteringRecord {
            metering_record_id: metering_record_id.clone(),
            product_code: input.product_code.clone(),
            license_arn: None,
            // The caller signs as the buyer, so the record names it by the only form a
            // signed call carries: its AWS account id.
            customer_identifier: String::new(),
            customer_aws_account_id: Some(customer.clone()),
            dimension: input.usage_dimension.clone(),
            quantity,
            timestamp_secs,
            usage_allocations: allocations,
            created_at: ::std::time::SystemTime::now(),
        });

        if let Some(token) = input.client_token {
            state.idempotency.record(
                token,
                crate::state::IdempotencyEntry {
                    request_fingerprint: fingerprint,
                    metering_record_id: metering_record_id.clone(),
                },
            );
        }

        Ok(MeterUsageOutput {
            metering_record_id: Some(metering_record_id),
        })
    }
}
