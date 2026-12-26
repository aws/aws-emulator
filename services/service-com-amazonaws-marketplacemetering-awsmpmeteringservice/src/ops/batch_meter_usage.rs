// SPDX-License-Identifier: CC0-1.0

//! @op BatchMeterUsage
//!
//! Processes a seller's usage records against the SAME ledger `MeterUsage` writes to,
//! and answers one `UsageRecordResult` per input record, in input order, with a
//! `Status` computed from that ledger:
//!
//! * `Success` — the record was accepted; its `MeteringRecordId` is the id the record
//!   is stored under (the id of the earlier record when this one repeats it, because
//!   "Identical requests are idempotent and can be retried with the same records or a
//!   subset of records").
//! * `CustomerNotSubscribed` — the record's customer is not entitled to the product:
//!   neither of the two forms the record names its buyer by is a form the product's
//!   seller entitled.
//! * `DuplicateRecord` — "A previously metered UsageRecord had the same customer,
//!   dimension, and time, but a different quantity."
//!
//! Whose usage the ledger already holds is read off the WHOLE pair of members a record
//! names its buyer by, exactly like the entitlement decision: a stored record is indexed
//! under every form it carries, so the same buyer reported by its other form for the same
//! product, dimension and TIME is the previously metered record — not a second one. The
//! time is the instant the record reports, as `UsageRecord` defines a record ("a quantity
//! of usage for a given product, customer, dimension and time") and as the status above
//! defines a duplicate: two records this operation reports at different instants are two
//! records, whether or not they fall in one hour.
//!
//! A record spells its quantity in `Quantity` or in `QuantityAsDecimal` — never both —
//! and the ledger compares quantities by VALUE, so a retry that switches the spelling
//! repeats the stored record rather than conflicting with it. A record's usage
//! allocations split that quantity, so they spell their shares in the matching member
//! and must add up to it.
//!
//! Anything that makes the REQUEST invalid rather than one record unbillable is a
//! modelled operation error and no record is written: an unknown `ProductCode`, an
//! unresolvable `LicenseArn`, an unpublished dimension, allocations that do not add up, an
//! allocation naming one tag key twice, or a timestamp outside the window — "For
//! BatchMeterUsage, if any of the records are outside of the allowed range, the entire
//! batch is not processed."
//!
//! A record that names NO customer is not one of them: it identifies nothing the
//! operation could resolve, so it is a malformed request and takes the service's
//! framework validation refusal ([`RECORD_WITHOUT_CUSTOMER`]) rather than a modelled
//! error about a customer.
//!
//! ## Which identifier names the product
//!
//! `BatchMeterUsageRequest$ProductCode` documents two integration styles, and the
//! request's own members say which one it is on: "ProductCode is required only for
//! legacy integrations that use CustomerIdentifier. For new integrations using
//! LicenseArn (Concurrent Agreements), do NOT include ProductCode at the request level.
//! The LicenseArn in each UsageRecord identifies both the product and the specific
//! agreement."
//!
//! * A request that NAMES a `ProductCode`, whose records name no license, meters against
//!   that published product, and an unpublished code is `InvalidProductCodeException`.
//! * A request that names none, whose records carry `LicenseArn`s, meters against the
//!   single product those licenses grant — so a set of ARNs that does not resolve to
//!   one published product, for the customers the records name, inside the licenses'
//!   activation periods, is `InvalidLicenseException`.
//! * A request that names BOTH is on neither style: one call identifies its product ONE way,
//!   so a `ProductCode` named beside the licenses the records carry is the member the license
//!   integration does not take — "do NOT include `ProductCode` at the request level" — and the
//!   whole request is refused with `InvalidProductCodeException` and the fixed sentence for
//!   that member ([`crate::state::UNSUPPORTED_PRODUCT_CODE_MESSAGE`]), before the code is
//!   looked up or any license is resolved, with nothing metered. The member's duplicate-billing
//!   warning is about the migration ACROSS calls that the same sentence then tells a seller how
//!   to avoid — "stop sending `ProductCode` before you start sending `LicenseArn`" — the same
//!   usage reported in one batch under the product and in another under the agreement, which is
//!   two records in the ledger because the agreement is part of its de-duplication key.
//!   A `ProductCode` submitted EMPTY names no product, so it is not a second identifier: such a
//!   request is on the license style like one that left the member out.
//! * A request that names neither identifies no product at all: it is on the code style with
//!   the `""` the member defaults to, which no seller published, so the catalog refuses it
//!   with `InvalidProductCodeException` like any other code it does not hold.
//!
//! A license is the agreement the usage is billed under, so it is part of the ledger's
//! de-duplication key: one buyer holding two licenses for one product meters under each
//! separately.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `BatchMeterUsage::new(engine)` and drives it through the centralized request walk:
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
//! # Modeled contract for `BatchMeterUsage`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/smithy-model/com-amazonaws-marketplacemetering-awsmpmeteringservice.json")
//! ```
//!
//! The Amazon Web Services Marketplace AI Metering Agent Skill (aws-marketplace-metering)
//! helps an AI coding agent integrate your SaaS product's usage reporting with the
//! BatchMeterUsage API. The skill is a curated package of instructions and reference
//! material that guides your AI coding agent through building, deploying, and testing the
//! metering integration. To get the skill on demand without checking it out locally,
//! install the Amazon Web Services MCP Server in your coding agent; the agent then
//! discovers and loads the skill at runtime. The skill source is also available on GitHub.
//! For more information, see Get started with the Amazon Web Services Marketplace AI
//! Metering Agent Skill on the Amazon Web Services Marketplace blog. Amazon Web Services
//! Marketplace is introducing Concurrent Agreements, enabling buyers to make multiple
//! purchases per Amazon Web Services account. Starting June 1, 2026, new SaaS products must
//! use CustomerAWSAccountId (instead of CustomerIdentifier), LicenseArn (instead of
//! ProductCode) to support this feature. BatchMeterUsage does not support
//! CustomerIdentifier for new integrations. Existing integrations continue to work. Review
//! the new integration for Concurrent Agreements here. For additional implementation
//! details, see BatchMeterUsage code example with LicenseArn in the Amazon Web Services
//! Marketplace Seller Guide. To post metering records for customers, SaaS applications call
//! BatchMeterUsage, which is used for metering SaaS flexible consumption pricing (FCP).
//! Identical requests are idempotent and can be retried with the same records or a subset
//! of records. Each BatchMeterUsage request is for only one product. If you want to meter
//! usage for multiple products, you must make multiple BatchMeterUsage calls. Usage records
//! should be submitted in quick succession following a recorded event. Usage records aren't
//! accepted 24 hours or more after an event. At the end of each billing cycle, a 6-hour
//! grace period applies. We accept usage records for the previous billing month until 06:00
//! UTC on the first day of the next month. For example, you must submit March usage records
//! before 06:00 UTC on April 1. On April 1 at 05:00 UTC, you can still submit records for
//! March 31 (within the 6-hour grace period). After 06:00 UTC on April 1, March records are
//! rejected regardless of the normal 24-hour submission window. After this grace period, we
//! return a TimestampOutOfBoundsException error. BatchMeterUsage can process up to 25
//! UsageRecords at a time, and each request must be less than 1 MB in size. Vendor-metered
//! tagging BatchMeterUsage supports vendor-metered tagging. Optionally, you can split the
//! usage in a UsageRecord into buckets by including UsageAllocations, where each
//! UsageAllocation has a set of Tags that you define. Vendor-metered tagging doesn't change
//! the price, dimensions, or the total usage that you report. It gives buyers a more
//! granular view of their usage of your product so they can perform cost allocation in the
//! Amazon Web …
//!
//! ## Input
//!
//! * `ProductCode` (ProductCode, len 0..255, pattern ^[-a-zA-Z0-9/=:_.@]*$, default "") —
//!   Product code is used to uniquely identify a product in Amazon Web Services Marketplace.
//!   The product code should be the same as the one used during the publishing of a new
//!   product. ProductCode is required only for legacy integrations that use
//!   CustomerIdentifier. For new integrations using LicenseArn (Concurrent Agreements), do
//!   NOT include ProductCode at the request level. The LicenseArn in each UsageRecord
//!   identifies both the product and the specific agreement. Sending metering records with
//!   both ProductCode and LicenseArn for the same customer within the same hour will result
//!   in duplicate billing. If you are migrating from product-based metering to license-based
//!   metering, stop sending …
//! * `UsageRecords` (UsageRecordList, len 0..25) **required** — The set of UsageRecords to
//!   submit. BatchMeterUsage accepts up to 25 UsageRecords at a time.
//!
//! ## Output
//!
//! * `Results` (UsageRecordResultList) — Contains all UsageRecords processed by
//!   BatchMeterUsage. These records were either honored by Amazon Web Services Marketplace
//!   Metering Service or were invalid. Invalid records should be fixed before being
//!   resubmitted.
//! * `UnprocessedRecords` (UsageRecordList, len 0..25) — Contains all UsageRecords that were
//!   not processed by BatchMeterUsage. This is a list of UsageRecords. You can retry the
//!   failed request by making another BatchMeterUsage call with this list as input in the
//!   BatchMeterUsageRequest.
//!
//! ## Errors
//!
//! * `DisabledApiException` (HTTP 400) — The API is disabled in the Region.
//! * `InternalServiceErrorException` (HTTP 500) — An internal error has occurred. Retry your
//!   request. If the problem persists, post a message with details on the Amazon Web Services
//!   forums.
//! * `InvalidCustomerIdentifierException` (HTTP 400) — You have metered usage for a
//!   CustomerIdentifier that does not exist.
//! * `InvalidLicenseException` (HTTP 400) — Ensure the LicenseArn is valid, matches the
//!   customer, and usage is within the license activation period.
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
// `BatchMeterUsageError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-marketplacemetering-awsmpmeteringservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `BatchMeterUsageError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.marketplacemetering#BatchMeterUsage")]
#[derive(Debug)]
pub enum BatchMeterUsageErrorModeled {
    DisabledApiException(DisabledApiException),
    InternalServiceErrorException(InternalServiceErrorException),
    InvalidCustomerIdentifierException(InvalidCustomerIdentifierException),
    InvalidLicenseException(InvalidLicenseException),
    InvalidProductCodeException(InvalidProductCodeException),
    InvalidTagException(InvalidTagException),
    InvalidUsageAllocationsException(InvalidUsageAllocationsException),
    InvalidUsageDimensionException(InvalidUsageDimensionException),
    ThrottlingException(ThrottlingException),
    TimestampOutOfBoundsException(TimestampOutOfBoundsException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::batch_meter_usage::BatchMeterUsageError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type BatchMeterUsageError = crate::scaffolded::Scaffolded<BatchMeterUsageErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<BatchMeterUsageErrorModeled> for BatchMeterUsageError {
    fn from(modeled: BatchMeterUsageErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `BatchMeterUsage` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct BatchMeterUsage<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> BatchMeterUsage<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for BatchMeterUsage<Eng>
{
    type Input = BatchMeterUsageInput;
    type Output = BatchMeterUsageOutput;
    type Error = BatchMeterUsageError;

    const NAME: &'static str = "BatchMeterUsage";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::BATCH_METER_USAGE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::BATCH_METER_USAGE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            BatchMeterUsageErrorModeled::InternalServiceErrorException(
                InternalServiceErrorException {
                    message: Some("the metering store is unavailable".to_string()),
                },
            )
        })?;
        let mut state = state.lock();

        // Whole-batch validation first: a request that is invalid is not partly
        // applied, so nothing is written until every record has been checked.
        //
        // Which identifier names the product, and so which refusal an unresolvable one
        // is: the request's own `ProductCode` when it carries one (the member's `""`
        // default names no product), otherwise the licenses the records carry.
        let named_product_code = input.product_code.clone().unwrap_or_default();
        let license_named = input
            .usage_records
            .iter()
            .any(|record| record_license_arn(record).is_some());

        // A `ProductCode` is the REQUEST's own member, so it is resolved before the
        // records are read at all: a batch naming a product nobody published is refused
        // for that, not for what one of its records reports.
        //
        // A request that names BOTH identifies its product twice, and one call identifies
        // it ONE way: the member the license integration does not take is refused for being
        // named at all — "do NOT include `ProductCode` at the request level" — so this is
        // answered before the code is looked up and before any license is resolved, and the
        // sentence names no value because no value is what was rejected.
        if !named_product_code.is_empty() && license_named {
            return Err(BatchMeterUsageErrorModeled::InvalidProductCodeException(
                InvalidProductCodeException {
                    message: Some(crate::state::UNSUPPORTED_PRODUCT_CODE_MESSAGE.to_string()),
                },
            )
            .into());
        }
        // And a request naming NEITHER identifies no product at all: the licences are what
        // name it for a batch that carries them, so a batch carrying none is on the code
        // style with whatever the member holds — the `""` the model defaults it to for a
        // batch that left it out — and is answered by the catalog like any other code
        // ([`crate::service::product_code`]).
        // Past that guard exactly one style named the product: a batch whose records carry
        // licenses is on the license style, and every other batch is on the code's.
        let named_product = if license_named {
            None
        } else {
            // Whether the catalog holds the code, and the sentence a code it does not hold
            // is refused with, are the service's one decision
            // ([`crate::state::ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::published_product`]).
            // A batch that named no code at all reaches the same lookup with the `""` the
            // member defaults to, which no seller published.
            state
                .published_product(&named_product_code)
                .map_err(BatchMeterUsageErrorModeled::InvalidProductCodeException)?;
            Some(named_product_code)
        };

        // What each record REPORTS, and what it says about the usage it reports: the
        // quantity it carries and how that quantity is split are arithmetic among the
        // record's own members, the instant it falls at is its own too — a batch carrying
        // one outside the window "is not processed" at all — and so is the customer it
        // meters for. A license is read out of the same record, so all of them are
        // answered before the agreement that record names is resolved.
        let now = crate::state::now_epoch_secs();
        for record in &input.usage_records {
            // One quantity per record, in whichever of its two quantity members spelled
            // it. A record that names both reports no single quantity, and the model
            // declares no error of this operation for a member combination that cannot
            // hold together, so the batch is refused as invalid input.
            let reported = record_quantity(record).map_err(BatchMeterUsageError::validation)?;
            // Whether the record's allocations are tag sets at all is read off the tags
            // themselves, before the shares they name are added up: an allocation naming
            // one key twice carries an invalid tag, which is its own modelled refusal.
            if let Some(message) = crate::state::allocation_tags_problem(
                record.usage_allocations.as_deref().unwrap_or_default(),
            ) {
                return Err(BatchMeterUsageErrorModeled::InvalidTagException(
                    InvalidTagException {
                        message: Some(message),
                    },
                )
                .into());
            }
            // The record's allocations split the record's OWN quantity, so whether they
            // add up is arithmetic among the members it carries: a record whose allocated
            // shares do not sum to what it reported is refused as the allocation failure
            // it is, whichever identifier names the batch's product.
            if let Some(message) = crate::state::allocations_problem(
                record.usage_allocations.as_deref().unwrap_or_default(),
                reported,
            ) {
                return Err(
                    BatchMeterUsageErrorModeled::InvalidUsageAllocationsException(
                        InvalidUsageAllocationsException {
                            message: Some(message),
                        },
                    )
                    .into(),
                );
            }
            if let Some(message) = crate::state::usage_instant_problem(
                record.timestamp.secs(),
                now,
                crate::state::BATCH_METER_USAGE_WINDOW,
            ) {
                return Err(BatchMeterUsageErrorModeled::TimestampOutOfBoundsException(
                    TimestampOutOfBoundsException {
                        message: Some(message),
                    },
                )
                .into());
            }
            if record_customer(record).names_nobody() {
                return Err(BatchMeterUsageError::validation(
                    RECORD_WITHOUT_CUSTOMER,
                ));
            }
        }

        // "Each BatchMeterUsage request is for only one product": every record is
        // metered against this one published product, so a set of licenses that resolves
        // to no single published product fails the whole call. A batch whose own member
        // named the product carries no license at all — a request naming both was refused
        // above — so this is the license style's resolution alone.
        let product_code = match named_product {
            Some(product_code) => product_code,
            None => state
                .licensed_product(&licensed_usages(&input.usage_records))
                .ok_or_else(|| {
                    BatchMeterUsageErrorModeled::InvalidLicenseException(InvalidLicenseException {
                        message: Some(crate::state::INVALID_LICENSE_MESSAGE.to_string()),
                    })
                })?,
        };
        // Only what the decisions below need is taken out of the store, so the immutable
        // borrow ends before the ledger writes without copying the whole product record.
        // What the identified product decides about each record's dimension is read inside
        // that borrow, through the service's one decision
        // ([`crate::state::Product::dimension_refusal`]).
        {
            // The same lookup as above, through the same accessor: whichever member
            // identified the product, the catalog is what the code resolves against.
            let product = state
                .published_product(&product_code)
                .map_err(BatchMeterUsageErrorModeled::InvalidProductCodeException)?;
            for record in &input.usage_records {
                if let Some(refusal) = product.dimension_refusal(&record.dimension, &product_code) {
                    return Err(BatchMeterUsageErrorModeled::InvalidUsageDimensionException(
                        refusal,
                    )
                    .into());
                }
            }
        }

        let mut results = Vec::with_capacity(input.usage_records.len());
        for record in input.usage_records {
            // The buyer this record meters for, as the PAIR of members that name it —
            // already validated by the pass above, so a record naming nobody never reaches
            // here. Both the entitlement decision and the ledger lookup below read the
            // whole pair, so neither can answer "another buyer" for the buyer this record
            // names by its other form.
            let identity = record_customer(&record);
            let timestamp_secs = record.timestamp.secs();
            // Read by value, and already validated by the pass above, so a record whose
            // pair cannot be read never reaches here.
            let quantity = record_quantity(&record)
                .map(|reported| reported.value)
                .unwrap_or_default();

            // The agreement this record's usage is billed under: the license the RECORD
            // names. A record that names none is metered against the product alone, so it
            // carries no agreement — and because the agreement is part of the ledger's
            // de-duplication key, the same usage reported in one batch under an agreement
            // and in another under the product alone is two records, which is the duplicate
            // billing `BatchMeterUsageRequest$ProductCode` warns a migrating seller about.
            let license_arn = record_license_arn(&record).map(ToString::to_string);

            // Not entitled: the record is reported back unhonored, and nothing is
            // written for it. A license IS the buyer's agreement for the product it
            // grants, so a record naming one is entitled by the license the batch already
            // resolved; a record naming none is billable only for a customer who holds a
            // grant of the product that is IN FORCE at the instant the record reports —
            // `CustomerNotSubscribed` is owed when the buyer "does not have an active
            // agreement or subscription with this product" (`UsageRecordResult$Status`), so
            // a grant that ran to its end date or has not started yet honors nothing. The
            // buyer is named in EITHER of the two forms the record identifies it by, because
            // the seller's set holds buyers in either form and both name the same buyer (the
            // service's one decision,
            // [`crate::state::ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::entitles_at`]).
            if license_arn.is_none() && !state.entitles_at(&product_code, identity, timestamp_secs) {
                results.push(UsageRecordResult {
                    usage_record: Some(record),
                    metering_record_id: None,
                    status: Some(crate::state::STATUS_CUSTOMER_NOT_SUBSCRIBED.to_string()),
                });
                continue;
            }

            // What this record repeats, judged on the INSTANT it reports: a usage record
            // is "a quantity of usage for a given product, customer, dimension and time"
            // (`UsageRecord`), and the status this decides is defined by that same time —
            // "A previously metered UsageRecord had the same customer, dimension, and
            // time, but a different quantity" (`UsageRecordResult$Status`). So a second
            // record for one buyer and dimension at ANOTHER instant — inside the same hour
            // or not — repeats nothing and is metered on its own, which is what "usage
            // records should be submitted in quick succession following a recorded event"
            // asks of this operation. `MeterUsage`'s once-per-hour rounding is that
            // operation's own (see `crate::state::USAGE_BUCKET_SECS`).
            let already_metered = state
                .dedup_entry_at_instant(
                    &product_code,
                    license_arn.as_deref().unwrap_or_default(),
                    identity,
                    &record.dimension,
                    timestamp_secs,
                )
                .cloned();
            let (status, metering_record_id) = match already_metered {
                Some(entry) if entry.quantity != quantity => {
                    (crate::state::STATUS_DUPLICATE_RECORD, None)
                }
                Some(entry) => (
                    crate::state::STATUS_SUCCESS,
                    Some(entry.metering_record_id),
                ),
                None => {
                    let metering_record_id = state.mint_metering_record_id();
                    state.record_usage(crate::state::MeteringRecord {
                        metering_record_id: metering_record_id.clone(),
                        product_code: product_code.clone(),
                        license_arn,
                        customer_identifier: identity.customer_identifier.to_string(),
                        customer_aws_account_id: crate::state::stored_member(
                            identity.customer_aws_account_id,
                        ),
                        dimension: record.dimension.clone(),
                        quantity,
                        timestamp_secs,
                        usage_allocations: record.usage_allocations.clone().unwrap_or_default(),
                        created_at: ::std::time::SystemTime::now(),
                    });
                    (crate::state::STATUS_SUCCESS, Some(metering_record_id))
                }
            };
            results.push(UsageRecordResult {
                usage_record: Some(record),
                metering_record_id,
                status: Some(status.to_string()),
            });
        }

        Ok(BatchMeterUsageOutput {
            results: Some(results),
            // Every record that passed validation was attempted against the ledger in
            // this call, so none is left for the caller to retry.
            unprocessed_records: Some(Vec::new()),
        })
    }
}

/// Why a batch carrying a record that names no customer is refused.
///
/// A member combination that identifies nothing the operation needs is a malformed REQUEST,
/// not a statement about a customer: `UsageRecord$CustomerIdentifier` carries a `""`
/// `@addedDefault` (so it identifies nobody when empty) and `UsageRecord$CustomerAWSAccountId`
/// is optional, so a record supplying neither names no buyer at all. It therefore takes this
/// operation's framework validation refusal — HTTP 400 `ValidationException`, the channel an
/// absent `@required` member is refused through — and never the modelled
/// `InvalidCustomerIdentifierException`, which the model reserves for "usage for a
/// `CustomerIdentifier` that does not exist": an identifier the request PRESENTED that names
/// no buyer.
///
/// `MeterUsage` and `RegisterUsage` declare no customer member at all — they meter for the
/// account the caller signs as — so the two identifying members, and this refusal, are
/// `BatchMeterUsage`'s alone.
const RECORD_WITHOUT_CUSTOMER: &str =
    "CustomerIdentifier or CustomerAWSAccountId is required in Usage record";

/// The buyer a record meters usage for, as the PAIR of members that name it: a record may
/// carry its `CustomerIdentifier`, its `CustomerAWSAccountId`, or both, and either form
/// names the same buyer — so every decision about whose usage this is reads the whole pair
/// (see [`crate::state::CustomerIdentity`]). An identity naming nobody is a record that
/// named no customer at all.
fn record_customer(record: &UsageRecord) -> crate::state::CustomerIdentity<'_> {
    crate::state::CustomerIdentity::new(
        record.customer_identifier.as_deref(),
        record.customer_aws_account_id.as_deref(),
    )
}

/// The license one record names, `None` when it names none. An empty member names no
/// license either.
fn record_license_arn(record: &UsageRecord) -> Option<&str> {
    record
        .license_arn
        .as_deref()
        .filter(|license_arn| !license_arn.is_empty())
}

/// The claim every record of a batch makes on a license: the ARN it named (`None` when it
/// named none), the buyer it meters for, and the instant that usage falls at.
///
/// One reading for every record of a license-named batch, so the set of claims the product is
/// resolved from is the set each record was read into.
fn licensed_usages(records: &[UsageRecord]) -> Vec<crate::state::LicensedUsage<'_>> {
    records
        .iter()
        .map(|record| crate::state::LicensedUsage {
            license_arn: record_license_arn(record),
            customer: record_customer(record),
            timestamp_secs: record.timestamp.secs(),
        })
        .collect()
}

/// The quantity one record reports, in whichever of its two quantity members spelled
/// it, or why the pair cannot hold together.
///
/// `UsageRecord$QuantityAsDecimal`: "You can't specify both `Quantity` and
/// `QuantityAsDecimal` in a usage record. ... If any usage record fails these checks,
/// the entire `BatchMeterUsage` request fails and no records are processed" — so the
/// whole-batch validation pass below answers this before anything is written.
fn record_quantity(
    record: &UsageRecord,
) -> Result<crate::state::ReportedQuantity, String> {
    crate::state::reported_quantity_or_zero(
        record.quantity,
        record.quantity_as_decimal.as_deref(),
        crate::state::USAGE_RECORD_QUANTITY_MEMBERS,
    )
}
