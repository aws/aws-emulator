// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch series this front door publishes about the requests it SERVES: how long
//! serving one took.
//!
//! A client watching this service has nothing in a response to tell it how long a call took —
//! no operation of this model reports a duration — so the only reading of that is the series
//! the service publishes about itself: [`LATENCY_METRIC`] of the [`NAMESPACE`] namespace, in
//! [`MILLISECONDS_UNIT`], dimensioned on the workflow definition the request addressed
//! ([`WORKFLOW_DEFINITION_NAME_DIMENSION`]) and the operation it named
//! ([`OPERATION_DIMENSION`]). That is the series the Amazon Nova Act User Guide's monitoring
//! reference publishes for this service, and what an alarm or a latency dashboard over one
//! workflow's calls reads.
//!
//! ONE observation per served request, so a window's `SampleCount` is how many requests that
//! window served and its `Minimum` / `Maximum` bound the slowest and the fastest of them:
//!
//! * the observation is the duration MEASURED for serving that request, from the moment the
//!   front door took it to the moment its response was rendered, reported at the granularity
//!   [`latency_ms`] rounds to — so the number is the call that was actually served rather than
//!   a figure attached to it;
//! * a request this service did NOT serve publishes nothing: a refusal is not a served
//!   request, so the series carries no observation of one, whether the refusal came from the
//!   authorization gate in front of the handler or from the handler itself;
//! * a request that addresses no single workflow definition — an enumeration of the account's
//!   definitions, a create whose body names none, the model catalog — publishes nothing
//!   either: the definition is part of the metric's IDENTITY, so there is no series for such a
//!   call to observe rather than a share of an aggregate.
//!
//! The datapoints are appended to the CloudWatch store directly rather than sent through
//! `PutMetricData`: CloudWatch reserves the `AWS/` namespaces for the services that own them
//! ("you should not specify a namespace that begins with `AWS/`", `PutMetricData$Namespace`),
//! so a service's own metric never travels over that API. They go into the very store
//! `ListMetrics` and `GetMetricStatistics` read, through CloudWatch's own bounded append, so
//! one metric and its reader cannot disagree.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The namespace Amazon Nova Act publishes its own metrics to.
pub const NAMESPACE: &str = "AWS/NovaAct";

/// The metric carrying how long serving one request took.
pub const LATENCY_METRIC: &str = "Latency";

/// The dimension naming the workflow definition a request addressed.
pub const WORKFLOW_DEFINITION_NAME_DIMENSION: &str = "WorkflowDefinitionName";

/// The dimension naming the operation the request asked for, spelled as the model names that
/// operation (`smithy_query(query="digest")`) — which is also the key the request was routed
/// under and the action it was authorized for.
pub const OPERATION_DIMENSION: &str = "Operation";

/// The unit a latency is observed in: `Milliseconds`, the `StandardUnit` member for a duration
/// at that granularity (`smithy_query(query="shape",shape="StandardUnit")`, read against the
/// CloudWatch model).
pub const MILLISECONDS_UNIT: &str = "Milliseconds";

/// Milliseconds in a second, the conversion from the measured duration to the unit the
/// observation is published in.
const MILLIS_PER_SECOND: f64 = 1_000.0;

/// The smallest latency a SERVED request can honestly report: serving one takes a nonzero
/// amount of time, and a millisecond is the granularity this series is published at.
const ONE_MILLISECOND: f64 = 1.0;

/// How many observations one served request contributes: one.
const ONE_REQUEST: f64 = 1.0;

/// The `StorageResolution` the datapoint is published at, in seconds: regular resolution,
/// "which CloudWatch stores at 1-minute resolution" (`MetricDatum$StorageResolution`).
const STANDARD_STORAGE_RESOLUTION_SECONDS: i32 = 60;

/// The milliseconds a served request took, as this series reports them: `elapsed` rounded UP to
/// the next whole millisecond, and never less than [`ONE_MILLISECOND`].
///
/// Serving a request takes a nonzero amount of time, so the measurement is reported as the
/// smallest duration this granularity can state rather than as no time at all — the rounding a
/// latency measured finer than the unit it is published in takes.
#[must_use]
pub fn latency_ms(elapsed: Duration) -> f64 {
    (elapsed.as_secs_f64() * MILLIS_PER_SECOND)
        .ceil()
        .max(ONE_MILLISECOND)
}

/// Publish the one observation a served request contributes: `latency_ms` milliseconds under
/// `definition_name` and `operation`.
///
/// Best effort, the way every cross-service publication in this tree is: an emulator with no
/// CloudWatch mounted has nowhere to publish, and a CloudWatch store at its series capacity
/// keeps what it holds — the request itself was served either way, and the failure is logged
/// rather than reported to a caller that asked for a workflow and not for a metric. Call it
/// with no store of this service locked, so the two services' stores are never held at once.
pub fn publish_served_request<Eng: Send + Sync + 'static>(
    engine: &Eng,
    definition_name: &str,
    operation: &str,
    latency_ms: f64,
) {
    let Some(store) = cloudwatch::service_state(engine) else {
        return;
    };
    let key = cloudwatch::MetricKey {
        namespace: NAMESPACE.to_string(),
        metric_name: LATENCY_METRIC.to_string(),
        dimensions: [
            (
                WORKFLOW_DEFINITION_NAME_DIMENSION.to_string(),
                definition_name.to_string(),
            ),
            (OPERATION_DIMENSION.to_string(), operation.to_string()),
        ]
        .into_iter()
        .collect(),
    };
    let datum = cloudwatch::StoredDatum {
        timestamp_secs: cloudwatch::now_secs(),
        // One observation: this request's own contribution to the series.
        sample_count: ONE_REQUEST,
        sum: latency_ms,
        minimum: latency_ms,
        maximum: latency_ms,
        unit: Some(MILLISECONDS_UNIT.to_string()),
        storage_resolution: STANDARD_STORAGE_RESOLUTION_SECONDS,
    };
    if store.lock().append_datapoints(key, vec![datum]).is_err() {
        ::tracing::warn!(
            // Debug-rendered rather than Display-rendered: the name came from the request, so
            // it is escaped before it reaches a log sink.
            workflow_definition = ?definition_name,
            operation = %operation,
            metric = LATENCY_METRIC,
            "the CloudWatch store is at capacity; a served request could not be timed"
        );
    }
}

/// One modelled operation, served through the measurement this front door publishes about it.
///
/// It wraps the layer that actually serves the request and carries the one shared engine, which
/// is what the observation is published through, plus the operation's own name, which is one of
/// the two dimensions it is published under. Every request reaches the delegate: the
/// measurement is taken AROUND serving the request and changes nothing about how it is served.
///
/// The delegate is held ERASED rather than as a type parameter, so this wrapper is ONE compiled
/// body for all sixteen operations of this service instead of a copy per operation; the name it
/// needs is a value, not a type.
pub(crate) struct Measured<Eng> {
    /// The layer that serves the request — the whole stack this one measures.
    inner: Box<dyn ErasedOperation>,
    /// The shared engine the observation is published through.
    engine: Arc<Eng>,
    /// The operation this wrapper stands in front of, as the model names it.
    operation: &'static str,
}

impl<Eng> Measured<Eng> {
    /// Wrap `inner`, the layer serving `operation`'s requests.
    pub(crate) fn new(
        engine: Arc<Eng>,
        operation: &'static str,
        inner: Box<dyn ErasedOperation>,
    ) -> Self {
        Self {
            inner,
            engine,
            operation,
        }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for Measured<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition the REQUEST addresses, read before it is served: the create's
            // definition is named in a body the handler consumes, and the series is dimensioned
            // on the workflow the caller asked about either way.
            let definition_name =
                super::authorization::addressed_definition_name(self.operation, req);
            let started = Instant::now();
            let response = self.inner.run(svc, req, ctx).await;
            let elapsed = started.elapsed();
            // A response that is not a success answers a request this service did not serve, so
            // there is nothing for it to observe.
            if let (Some(definition_name), true) =
                (definition_name, response.status().is_success())
            {
                publish_served_request(
                    &*self.engine,
                    &definition_name,
                    self.operation,
                    latency_ms(elapsed),
                );
            }
            response
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapper is not an operation of its own: the request is signed (or not) as the
        // MODEL says for the operation it names.
        self.inner.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The workflow definition the observations below are published under.
    const DEFINITION: &str = "timed-workflow";

    /// The series one observation of `operation` under [`DEFINITION`] belongs to.
    fn series(operation: &str) -> cloudwatch::MetricKey {
        cloudwatch::MetricKey {
            namespace: NAMESPACE.to_string(),
            metric_name: LATENCY_METRIC.to_string(),
            dimensions: [
                (
                    WORKFLOW_DEFINITION_NAME_DIMENSION.to_string(),
                    DEFINITION.to_string(),
                ),
                (OPERATION_DIMENSION.to_string(), operation.to_string()),
            ]
            .into_iter()
            .collect(),
        }
    }

    /// RULE: a served request's latency is reported in whole milliseconds, rounded UP, and is
    /// never reported as no time at all — serving a request takes time.
    ///
    /// The rows span what the rule generalises over: a measurement below the published
    /// granularity, one exactly at it, each side of a rounding boundary, and measurements
    /// orders of magnitude apart.
    #[test]
    fn a_served_requests_latency_is_whole_milliseconds_rounded_up() {
        let rows: &[(&str, Duration, f64)] = &[
            ("a measurement of no time at all", Duration::ZERO, 1.0),
            ("a measurement finer than a microsecond", Duration::from_nanos(7), 1.0),
            ("a measurement below the granularity", Duration::from_micros(250), 1.0),
            ("a measurement exactly at it", Duration::from_millis(1), 1.0),
            ("just past a whole millisecond", Duration::from_micros(1_001), 2.0),
            ("halfway between two", Duration::from_micros(1_500), 2.0),
            ("two whole milliseconds", Duration::from_millis(2), 2.0),
            ("a quarter of a second", Duration::from_millis(250), 250.0),
            ("a whole second", Duration::from_secs(1), 1_000.0),
            ("a minute", Duration::from_secs(60), 60_000.0),
        ];
        for (case, elapsed, expected) in rows {
            let actual = latency_ms(*elapsed);
            assert!(
                (actual - expected).abs() < f64::EPSILON,
                "case {case:?}: expected {expected} ms, got {actual}"
            );
            assert!(
                actual > 0.0,
                "case {case:?}: a served request took time, got {actual} ms"
            );
        }
    }

    /// RULE: one served request is ONE observation of its own series — the metric, the unit and
    /// both dimensions are the publication's, and two calls of different operations on the same
    /// workflow are two series rather than one aggregate.
    #[test]
    fn each_served_request_is_one_observation_of_its_own_series() {
        let engine = ::engine::InMemoryEngine::new();
        publish_served_request(&engine, DEFINITION, "GetWorkflowDefinition", 3.0);
        publish_served_request(&engine, DEFINITION, "GetWorkflowDefinition", 5.0);
        publish_served_request(&engine, DEFINITION, "CreateWorkflowRun", 11.0);

        let store = cloudwatch::service_state(&engine).expect("the engine holds the metric store");
        let metrics = &store.lock().metrics;
        let rows: &[(&str, &str, Vec<f64>)] = &[
            (
                "two reads of the same definition",
                "GetWorkflowDefinition",
                vec![3.0, 5.0],
            ),
            (
                "one run created under it",
                "CreateWorkflowRun",
                vec![11.0],
            ),
        ];
        for (case, operation, expected) in rows {
            let held = metrics
                .get(&series(operation))
                .unwrap_or_else(|| panic!("case {case:?}: the series holds no datapoints"));
            let values: Vec<f64> = held.iter().map(|datum| datum.sum).collect();
            assert_eq!(
                &values, expected,
                "case {case:?}: expected the observations {expected:?}, got {values:?}"
            );
            for datum in held {
                assert!(
                    (datum.sample_count - ONE_REQUEST).abs() < f64::EPSILON,
                    "case {case:?}: one request is one observation, got {}",
                    datum.sample_count
                );
                assert_eq!(
                    datum.unit.as_deref(),
                    Some(MILLISECONDS_UNIT),
                    "case {case:?}: a latency is published in {MILLISECONDS_UNIT}, got {:?}",
                    datum.unit
                );
            }
        }
        assert_eq!(
            metrics.len(),
            2,
            "the two operations name two series, got {:?}",
            metrics.keys().collect::<Vec<_>>()
        );
    }
}
