// SPDX-License-Identifier: CC0-1.0

//! @op BatchPutMetrics
//! Ingests raw training metrics for one trial component.
//!
//! Each `MetricData` entry is stored on its own: the batch is PARTIALLY successful, so a
//! point this emulator cannot store is reported as a `BatchPutMetricsError` carrying its
//! `MetricIndex` while every other point in the same call is persisted. `Errors` is on
//! EVERY answer of this operation, as the empty list when every point was ingested, so a
//! client reads one member whatever happened.
//!
//! What happens before any of that is IAM's decision on the CALLER: a principal whose
//! identity-based policies do not allow `sagemaker:BatchPutMetrics` on the trial component
//! this batch names is refused `AccessDeniedException` and nothing is ingested
//! ([`crate::service::authorization`]).
//!
//! The modelled constraints of what this operation is asked to ingest never refuse a CALL
//! of it. The request BOUNDARY judges none of them (`skip_validation` in `super::types`),
//! because one questionable point is this operation's own per-index verdict rather than a
//! refusal of the whole batch:
//!
//! * the trial component the whole batch names is an OPAQUE KEY. A request that STATES a
//!   name is served and its points are ingested under that name exactly as sent, whatever
//!   its member's modelled grammar (`ExperimentEntityName`, the member whose documentation
//!   states "The Trial Component name must be entirely lowercase.") says about the value:
//!   this operation models no error at all, so a value that grammar does not admit is not a
//!   refusal this service answers. What IS refused, in front of this handler, is a request
//!   that states NO name — it names no trial component to associate its metrics with
//!   ([`crate::service::envelope::INVALID_RESOURCE`] at HTTP 400
//!   [`crate::service::envelope::VALIDATION_EXCEPTION`]), and nothing is ingested; a name
//!   of blanks states no more than an absent member does
//!   ([`crate::service::member_text`]), so it is answered the same way.
//! * a DATA POINT that states no `MetricName` to store its value under at all failed
//!   validation, so it is reported at its own index as `VALIDATION_ERROR` and stores
//!   nothing, while every other point of the same batch is ingested. The same goes for a
//!   point stamped outside the window this service ingests at
//!   ([`outside_ingestion_window`]), which is a fault in the instant the point states rather
//!   than in a constraint its shape declares — the member declares none. Nothing else a point
//!   carries is judged against the constraints its modelled shape declares: those bounds
//!   report no point of this partial-success batch ([`crate::service::metric_name`] for
//!   what a name IS held to, and [`names_no_series`]). A point whose `Value` is no
//!   measurement at all breaks no modelled constraint — the member is a plain double — so it
//!   is the INGESTION of that point that fails, reported as `INTERNAL_ERROR` at its own
//!   index.
//!
//! What refuses a call before this handler runs at all is the envelope — a batch that names
//! no trial component or carries no data at all ([`crate::service::envelope`]).
//!
//! A stored name is ADDRESSABLE by the whole resource identifier of an ARN: a
//! `BatchGetMetrics` reference resolves to that identifier, so the trial-component ARN of
//! the name a point was ingested under reads the series back
//! ([`super::batch_get_metrics`]).
//!
//! The per-index codes this handler reports, each for the CLASS of fault the model documents
//! it for, since a client branches on the code it is handed:
//!
//! * `VALIDATION_ERROR` — "The metric data failed validation.": the point states nothing to
//!   store its value under ([`names_no_series`]), names something longer than the store
//!   holds ([`crate::state::MAX_NAME_BYTES`]), in the series name or in the trial component
//!   the batch is associated with — a name's SIZE being a fault in what was sent — or names
//!   an instant outside the window this service ingests at
//!   ([`outside_ingestion_window`]). The point stores nothing and every sibling of the same
//!   batch is ingested.
//! * `CONFLICT_ERROR` — a different `Value` at a `(MetricName, Timestamp, Step)`
//!   coordinate the series already holds. Writing the SAME value there again is accepted
//!   and stores nothing new, so a retried batch is idempotent.
//! * `METRIC_LIMIT_EXCEEDED` — "The maximum amount of metrics per resource is exceeded.":
//!   storing the point would take the store past [`crate::state::MAX_TRIAL_COMPONENTS`], the
//!   trial component past [`crate::state::MAX_METRIC_NAMES_PER_TRIAL_COMPONENT`] or the
//!   series past [`crate::state::MAX_DATA_POINTS_PER_SERIES`] — an AMOUNT of metrics held,
//!   which is the fault that sentence is about.
//! * `INTERNAL_ERROR` — "An internal error occured.": INGESTING the point failed, although
//!   nothing it carries is outside a constraint its member models. That is the shared store
//!   being unreachable, reported for every point of the batch, and a `Value` that is NOT A
//!   NUMBER (`NaN`, which the codec reads from a quoted value and from a point stating no
//!   value at all, so a request can carry one): `Value` is a plain double carrying no
//!   modelled constraint, so such a point is admitted as far as ingestion and then has no
//!   position in any ordering to be stored at. The point stores nothing and every sibling of
//!   the same batch is ingested, as for every other per-index code.
//!
//! Nothing else about a point is judged: an INFINITE `Value` is a number and is stored as
//! one; a `MetricName` that carries a character is an opaque series key, stored as sent — in
//! whatever characters, however many of them, surrounding blanks kept, a name made of nothing
//! but blanks and a name past the member's modelled `@length` maximum included — and read
//! back under that same name; a `Step` is the iteration the point names, whatever whole
//! number the member's width holds, including one below the member's modelled `@range`
//! minimum; and an instant inside the ingestion window is stored whatever instant it is — at
//! the resolution the store keeps, which is that instant quantised DOWN to the millisecond
//! (`instant` below, and [`crate::state::MetricDatum`] for why that is the stored
//! resolution). Two points of one series that differ only BELOW the millisecond therefore
//! share a coordinate, so the second is a re-write of the first (identical `Value`, accepted
//! and storing nothing new) or the `CONFLICT_ERROR` above (a different one).
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back.
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `BatchPutMetrics`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/smithy-model/com-amazonaws-sagemakermetrics-sagemakermetricsservice.json")
//! ```
//!
//! Used to ingest training metrics into SageMaker. These metrics can be visualized in
//! SageMaker Studio.
//!
//! ## Input
//!
//! * `MetricData` (RawMetricDataList, len 1..10) **required** — A list of raw metric values
//!   to put.
//! * `TrialComponentName` (ExperimentEntityName, len 1..120, pattern
//!   ^[a-z0-9](-*[a-z0-9]){0,119}$) **required** — The name of the Trial Component to
//!   associate with the metrics. The Trial Component name must be entirely lowercase.
//!
//! ## Output
//!
//! * `Errors` (BatchPutMetricsErrorList, len 1..10) — Lists any errors that occur when
//!   inserting metric data.

#[allow(unused_imports)]
use super::types::*;

use crate::state::{MetricDatum, RecordRejection};

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `BatchPutMetricsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-sagemakermetrics-sagemakermetricsservice.json");

/// `PutMetricsErrorCode` members, as `types::PUT_METRICS_ERROR_CODE_VALUES` lists them.
const CODE_METRIC_LIMIT_EXCEEDED: &str = "METRIC_LIMIT_EXCEEDED";
/// See [`CODE_METRIC_LIMIT_EXCEEDED`].
const CODE_INTERNAL_ERROR: &str = "INTERNAL_ERROR";
/// See [`CODE_METRIC_LIMIT_EXCEEDED`].
const CODE_CONFLICT_ERROR: &str = "CONFLICT_ERROR";
/// See [`CODE_METRIC_LIMIT_EXCEEDED`].
const CODE_VALIDATION_ERROR: &str = "VALIDATION_ERROR";

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `BatchPutMetricsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.sagemakermetrics#BatchPutMetrics")]
#[derive(Debug)]
pub enum BatchPutMetricsErrorModeled {
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::batch_put_metrics::BatchPutMetricsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type BatchPutMetricsError = crate::scaffolded::Scaffolded<BatchPutMetricsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<BatchPutMetricsErrorModeled> for BatchPutMetricsError {
    fn from(modeled: BatchPutMetricsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `BatchPutMetrics` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct BatchPutMetrics<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> BatchPutMetrics<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

/// One `BatchPutMetricsError` entry: the code, and the index of the data point it is about.
fn failure(code: &str, index: usize) -> BatchPutMetricsError2 {
    BatchPutMetricsError2 {
        code: Some(code.to_string()),
        // `MetricData` holds at most 10 entries, so the index always fits; saturate
        // rather than panic if a future model widens the list.
        metric_index: Some(i32::try_from(index).unwrap_or(i32::MAX)),
    }
}

/// The instant `timestamp` names, as the epoch second it falls in and the millisecond
/// within that second.
///
/// `aws_smithy_types::DateTime` owns both parts (`secs`, `subsec_nanos`), so every instant
/// it can hold is representable here; whether the point is INGESTED at that instant is
/// [`outside_ingestion_window`]'s question. The nanosecond remainder is quantised DOWN to
/// the millisecond, which is the resolution this store keeps
/// ([`crate::state::MetricDatum`]).
fn instant(timestamp: &::aws_smithy_types::DateTime) -> (i64, u32) {
    (timestamp.secs(), timestamp.subsec_nanos() / 1_000_000)
}

/// How far BEHIND the call a point's instant may sit and still be ingested.
///
/// `RawMetricData.Timestamp` models no range at all
/// (`smithy_query(query="shape",shape="RawMetricData")`), and the member's own type holds
/// instants thousands of years either side of the call, but a metric store ingests a point
/// for the series it is CURRENTLY recording: a point stamped long before the call belongs
/// to no window such a store still accepts writes into, so it fails validation for the
/// instant it names rather than being stored where no reader expects a point at all. AWS
/// publishes no number for this operation, so the span is chosen by this emulator, taken
/// from the ingestion window the metric store these points are visualised from publishes:
/// two weeks back, and [`INGESTION_WINDOW_AHEAD`] forward.
pub const INGESTION_WINDOW_BEHIND: ::std::time::Duration =
    ::std::time::Duration::from_secs(14 * 24 * 60 * 60);

/// How far AHEAD of the call a point's instant may sit and still be ingested: the small
/// tolerance a metric store keeps for a writer whose clock runs ahead of the service's, so
/// a point stamped moments in the future is still the measurement it claims to be. Chosen
/// by this emulator for the same reason and from the same window as
/// [`INGESTION_WINDOW_BEHIND`].
pub const INGESTION_WINDOW_AHEAD: ::std::time::Duration =
    ::std::time::Duration::from_secs(2 * 60 * 60);

/// The epoch second this call is being served at: the instant the batch's window is
/// measured from, read ONCE per call so every point of one batch is judged against one
/// reading of the clock.
fn call_epoch_second() -> i64 {
    ::aws_smithy_types::DateTime::from(::std::time::SystemTime::now()).secs()
}

/// Whether one data point names an instant this service does not ingest at: further behind
/// `call_second` than [`INGESTION_WINDOW_BEHIND`], or further ahead of it than
/// [`INGESTION_WINDOW_AHEAD`].
///
/// The window is a span around the CALL, not a fixed pair of instants, so the same request
/// replayed a year later is judged the same way. A point this answers `true` for is
/// reported at its own index ([`CODE_VALIDATION_ERROR`]) and stores nothing, so it is not
/// merely delayed: nothing of it is held for a later read, while every sibling of the same
/// batch inside the window is ingested.
///
/// The comparison is in whole seconds — the sub-second remainder cannot carry a point
/// across a window bounded in hours — and saturates, so an instant at the far end of what
/// the modelled timestamp holds is outside the window rather than wrapping into it.
fn outside_ingestion_window(raw: &RawMetricData, call_second: i64) -> bool {
    let at = raw.timestamp.secs();
    let behind = i64::try_from(INGESTION_WINDOW_BEHIND.as_secs()).unwrap_or(i64::MAX);
    let ahead = i64::try_from(INGESTION_WINDOW_AHEAD.as_secs()).unwrap_or(i64::MAX);
    at < call_second.saturating_sub(behind) || at > call_second.saturating_add(ahead)
}

/// Whether `name` names a trial component this service can associate metrics with: text
/// that STATES a value ([`crate::service::member_text`]).
///
/// The name is otherwise an opaque key, held to nothing its member's modelled grammar
/// declares: this operation models no error, so a value that grammar does not admit is not
/// a refusal this service answers — only a request stating no name at all is, which the
/// envelope words ahead of this handler for the absent, null and blank spellings alike
/// ([`crate::service::envelope::INVALID_RESOURCE`]). It is asked again here because this
/// handler is the layer that owns the trial component a batch is associated with, so no
/// point is ever stored under a name that states nothing whichever layer reads the request.
fn names_a_trial_component(name: &str) -> bool {
    !crate::service::member_text::states_no_value(name)
}

/// Whether one data point states NO series to store its value under: its `MetricName`
/// addresses none ([`crate::service::metric_name`], this service's one reading of what that
/// member is held to, which the sibling read side selects a query's series by).
///
/// The bounds the members of a point model — `MetricName`'s `@length 1..255` and
/// `@pattern ^.+$`, `Step`'s `@range min 0` — report no point of this batch: a point is
/// reported for what this service cannot STORE, and a name past that maximum or a step below
/// that minimum is stored and read back like any other, so a point carrying one is ingested
/// as sent. `Timestamp` carries no modelled constraint at all, so nothing about the instant
/// is judged HERE either — what it is held to instead is the window this service ingests at
/// ([`outside_ingestion_window`]), which is not one of its member's bounds.
///
/// A point this answers `true` for is reported at its own index ([`CODE_VALIDATION_ERROR`])
/// and stores nothing: there is no series for its value to belong to. Every other name is an
/// opaque series key — one made only of blanks included — ingested under exactly as sent,
/// held from here on only to what this store can hold
/// ([`crate::state::MAX_NAME_BYTES`]).
fn names_no_series(raw: &RawMetricData) -> bool {
    !crate::service::metric_name::names_a_series(&raw.metric_name)
}

/// Whether one data point states no MEASUREMENT to ingest: its `Value` is not a number.
///
/// `Value` is modelled as a plain double, so no constraint of the member is broken by one —
/// nothing about such a point failed validation. What fails is the INGESTION of it: a value
/// with no position in any ordering can be neither stored at a coordinate nor aggregated, so
/// the point is reported at its own index ([`CODE_INTERNAL_ERROR`]) and stores nothing, while
/// every sibling of the batch is ingested. A request carries one in the quoted spelling this
/// protocol's codec reads a float from, or by stating no `Value` at all.
///
/// An INFINITE value is a number — it has a position in the ordering — so it is ingested and
/// stored as the value it is.
fn states_no_measurement(raw: &RawMetricData) -> bool {
    raw.value.is_nan()
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for BatchPutMetrics<Eng>
{
    type Input = BatchPutMetricsInput;
    type Output = BatchPutMetricsOutput;
    type Error = BatchPutMetricsError;

    const NAME: &'static str = "BatchPutMetrics";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::BATCH_PUT_METRICS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::BATCH_PUT_METRICS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // IAM decides first, as AWS decides it in front of the service: the action is this
        // operation's own name under the `sagemaker` namespace, and the resource is the trial
        // component the request names. A refused call ingests nothing, so a later read of the
        // point it carried reports an empty series.
        let resources = [crate::service::authorization::trial_component_addressed(
            ctx,
            &input.trial_component_name,
        )];
        if let Some(denial) =
            crate::service::authorization::refusal(&*self.engine, ctx, Self::NAME, &resources)
        {
            return Err(crate::scaffolded::Scaffolded::access_denied(denial));
        }

        // The name the batch associates its metrics with is judged next, before any point
        // is read, and only for whether the request STATES one: a call stating none names no
        // trial component to associate its metrics with, so the WHOLE call is refused and
        // nothing is ingested — the same status, code and sentence the envelope words for a
        // call that carries no value for the member, because it is the same fact about the
        // request. A name the member's modelled grammar does not admit is still a name: it
        // is ingested under as sent, since this operation models no error to refuse it with.
        if !names_a_trial_component(&input.trial_component_name) {
            return Err(crate::scaffolded::Scaffolded::validation(
                crate::service::envelope::INVALID_RESOURCE,
            ));
        }

        let Some(state) = crate::state::service_state(&*self.engine) else {
            // No shared store, so nothing could be ingested. The model has no
            // operation-level error for that, but it has a per-datum one.
            let errors = (0..input.metric_data.len())
                .map(|index| failure(CODE_INTERNAL_ERROR, index))
                .collect();
            return Ok(BatchPutMetricsOutput {
                errors: Some(errors),
            });
        };

        let mut errors: Vec<BatchPutMetricsError2> = Vec::new();
        // One reading of the clock for the whole batch: the window every point's instant is
        // judged against is a span around THIS call.
        let call_second = call_epoch_second();
        let mut state = state.lock();
        for (index, raw) in input.metric_data.iter().enumerate() {
            // What the point itself SAYS is judged first, and the only thing it is held to
            // is naming a series at all: a point stating no `MetricName` has nothing for its
            // value to belong to, so it is reported at its own index and stores nothing.
            // Every bound the members of a point model — the name's length and expression,
            // the step's range, and the instant, which models none — reports no point of
            // this batch: such a point is stored and read back like any other.
            if names_no_series(raw) {
                errors.push(failure(CODE_VALIDATION_ERROR, index));
                continue;
            }
            // Then the instant it claims to be a measurement at: a point stamped outside
            // the window this service ingests at is reported at its own index and stores
            // nothing, so it stays unreadable however long a caller waits.
            if outside_ingestion_window(raw, call_second) {
                errors.push(failure(CODE_VALIDATION_ERROR, index));
                continue;
            }
            // Then whether there is a measurement to ingest at all. A point that breaks no
            // modelled constraint but carries no number cannot be placed in a series, so it
            // is the ingestion of that one point that fails — reported at its own index while
            // every sibling is still stored. An infinite value is a number and is stored.
            if states_no_measurement(raw) {
                errors.push(failure(CODE_INTERNAL_ERROR, index));
                continue;
            }
            let (epoch_second, subsec_millis) = instant(&raw.timestamp);

            let datum = MetricDatum {
                epoch_second,
                subsec_millis,
                step: raw.step,
                value: raw.value,
            };
            // Stored under the name as written: trimming would silently rename a
            // caller's metric, and a name carrying blanks is a key like any other.
            // The trial component is created on first write rather than
            // required to exist: this service binds no operation that can create one
            // (SageMaker's own API owns `CreateTrialComponent`), so demanding existence
            // here would make ingestion unreachable in this emulator.
            match state.record(&input.trial_component_name, &raw.metric_name, datum) {
                Ok(()) => {}
                Err(RecordRejection::MetricLimitExceeded) => {
                    errors.push(failure(CODE_METRIC_LIMIT_EXCEEDED, index));
                }
                // A name longer than the store holds is a fault in the value the caller
                // sent, not an amount of metrics held past a cap, so it earns the same code
                // as every other value this service judges for a point of its own.
                Err(RecordRejection::NameTooLong) => {
                    errors.push(failure(CODE_VALIDATION_ERROR, index));
                }
                Err(RecordRejection::Conflict) => {
                    errors.push(failure(CODE_CONFLICT_ERROR, index));
                }
            }
        }
        drop(state);

        // An audit record for a state-changing call: what was called, for which trial
        // component, and how many points were stored versus refused. No metric value and
        // nothing header-derived is logged.
        tracing::info!(
            operation = Self::NAME,
            method = %ctx.parts().method,
            trial_component = %input.trial_component_name,
            accepted = input.metric_data.len() - errors.len(),
            rejected = errors.len(),
            "ingested training metrics",
        );

        Ok(BatchPutMetricsOutput {
            // `Errors` is reported on every answer, as the empty list for a call in which
            // nothing failed: the member's presence is not conditional on a failure, so a
            // client that reads it unconditionally — the natural reading of a
            // partial-success batch API — finds it on the success path too.
            errors: Some(errors),
        })
    }
}
