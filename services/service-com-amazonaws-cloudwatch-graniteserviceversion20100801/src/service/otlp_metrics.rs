// SPDX-License-Identifier: CC0-1.0

//! The OTLP metric export this service takes in at `POST /v1/metrics`.
//!
//! CloudWatch's endpoint serves one route the Smithy model does not declare: the OpenTelemetry
//! protocol's own HTTP metrics export, which an OTLP exporter posts a batch of metrics to. It
//! is an HTTP endpoint rather than a modelled operation, so nothing about it comes from the
//! model and the routing table names no operation for it — which is why it is served here, at
//! the one seam a service has in front of dispatch
//! ([`crate::service::EmulatedService::override_operation`]).
//!
//! What the route IS, and what it is not:
//!
//! * it is the same ingest. An exported data point is a datapoint of a CloudWatch metric: the
//!   export is read with the protocol's own published message definitions (the
//!   `opentelemetry-proto` crate), each data point is written as the `MetricDatum` it reports,
//!   and those datums are handed to `PutMetricData` — the one ingest of this service, with its
//!   own value, namespace and batch refusals, its series store and its metric streams. So a
//!   data point an exporter sent is read back by `GetMetricStatistics` and `GetMetricData`,
//!   listed by `ListMetrics`, graded by an alarm over that series and exported by a running
//!   metric stream, exactly as a datapoint published through the API is;
//! * the action it asks for is `cloudwatch:PutMetricData`, which is the ingest it performs, so
//!   a caller whose identity-based policies do not grant that action is refused here, before
//!   anything is read or written — the same decision every other publish of this service is
//!   served behind ([`crate::service::authorization`]). An export authenticated by an API KEY
//!   asks for the use of that key besides, which is its own action ([`BEARER_TOKEN_ACTION`]);
//! * it answers in the PROTOCOL's own terms: HTTP 200 with an `ExportMetricsServiceResponse`,
//!   carrying the partial success an exporter reconciles its batch against when some of the
//!   data points were not ingested — the count of data points the ingest did not take, which is
//!   what the OTLP specification has a receiver report rather than failing the whole export —
//!   and a REFUSED export with the `google.rpc.Status` that protocol states a rejection in,
//!   carrying the canonical code of its class and the sentence stating it. An OTLP exporter
//!   decodes a rejection as that message to learn whether to retry or to re-authenticate, and
//!   an AWS JSON envelope decodes to nothing under it.
//!
//! # WHO an export speaks for
//!
//! An export carries either of the two credentials this endpoint takes ([`Credential`]).
//!
//! A BEARER credential is a CloudWatch API key, which is a long-term service-specific credential
//! IAM issued for this service's own principal
//! ([`crate::state::alarm_actions::CLOUDWATCH_SERVICE_PRINCIPAL`]) — the key an OpenTelemetry
//! exporter is configured with to export metrics without signing. IAM holds the verifier of
//! every such credential's secret, so the account itself answers whether the presented token is
//! one it issued and still holds `Active` and unexpired, and WHICH IAM user it was created for
//! (`iam::state::…::service_specific_credential_for_secret`): this service holds no second copy
//! of that credential and invents no token of its own. WHAT that user may then do is its own
//! identity-based policies' answer, taken through the same decision every operation of this
//! service is served behind ([`crate::service::authorization`]). A request presenting no bearer
//! credential this account issued, one it no longer holds `Active`, or one issued for another
//! service authenticates nobody and is refused.
//!
//! A SIGV4 SIGNATURE is the other, and it authenticates an export exactly as it authenticates
//! every modelled operation of this service: the SIGNATURE is verified by the one front door
//! every signed request of this emulator passes through, never here (a service never checks
//! signatures itself), and WHO it speaks for is the principal the request's access key id
//! resolves to.
//!
//! Because a bearer-presented export carries no SigV4 credential scope, nothing about it names
//! a target service to the front door, so this endpoint's path is claimed by the service itself
//! ([`claims_parts`]) exactly as every other emulated data plane claims its own traffic.
//!
//! # WHICH series a data point reports
//!
//! An OpenTelemetry metric carries ONE name, while "a metric is uniquely defined by a name, a
//! namespace, and zero or more dimensions" — so the series a data point reports is read from
//! what the export states about it, in the one form this service already states that mapping
//! ([`crate::state::metric_stream_export::open_telemetry`], the records its metric streams
//! export): the data point's `Namespace`, `MetricName` and `Dimensions` pairs, and the metric's
//! AWS-qualified name. An export written by an exporter that knows nothing of CloudWatch states
//! none of those, so the OpenTelemetry semantic conventions answer instead — the resource's
//! `service.namespace`, else its `service.name` — and an export that identifies no namespace at
//! all lands in [`DEFAULT_NAMESPACE`], the namespace an OpenTelemetry pipeline publishes under
//! when its configuration names none. The measurement itself is whichever of the protocol's
//! data types the metric carries ([`datums_of`]), read onto the two forms a `MetricDatum` states
//! a measurement in: one value, or the statistics of a population.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;
use opentelemetry_proto::tonic::collector::metrics::v1::{
    ExportMetricsPartialSuccess, ExportMetricsServiceRequest, ExportMetricsServiceResponse,
};
use opentelemetry_proto::tonic::common::v1::{any_value::Value as AnyValueKind, KeyValue};
use opentelemetry_proto::tonic::metrics::v1::{metric::Data, number_data_point, Metric};
use prost::Message as _;
use serde_json::{json, Value};
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};
use std::collections::BTreeMap;
use std::marker::PhantomData;

use crate::state::metric_stream_export::open_telemetry as otlp_format;

/// The method and path the protocol's HTTP metrics export is posted to (OpenTelemetry protocol,
/// OTLP/HTTP: "the default URL path for metrics is `/v1/metrics`").
const EXPORT_METHOD: &str = "POST";
const EXPORT_PATH: &str = "/v1/metrics";

/// The action an export asks for: the ingest it performs, which is this service's own publish.
const EXPORT_ACTION: &str = "PutMetricData";

/// The action an export authenticated by an API KEY asks for BESIDES the ingest: the use of the
/// bearer token itself.
///
/// Calling an endpoint with a long-term API key is a permission of its own, held by the IAM user
/// the key was issued to and spelled under this service's own action prefix; a signed request
/// presents no such key and asks for nothing of the sort.
const BEARER_TOKEN_ACTION: &str = "CallWithBearerToken";

/// The actions an export asks for, in the order the call performs them: the use of the bearer
/// token (asked for only by an export an API key authenticated, so it is the one the signed
/// dispatch skips) and then the ingest the export performs. The ORDER is what makes a refusal
/// name the permission actually missing rather than the first one listed.
const ASKED_ACTIONS: [&str; 2] = [BEARER_TOKEN_ACTION, EXPORT_ACTION];

/// The media type the OTLP/HTTP protobuf encoding is carried under.
const PROTOBUF_CONTENT_TYPE: &str = "application/x-protobuf";

/// The media type the protocol's JSON encoding is carried under, which is also the one the
/// rebuilt ingest request travels in.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The media type an `awsJson1_0` call of this service carries, and the header that protocol
/// names the operation in: the rebuilt ingest request is one such call, so the request this
/// endpoint hands to the modelled publish is read in the protocol it names.
const AWS_JSON_CONTENT_TYPE: &str = "application/x-amz-json-1.0";
const RPC_TARGET_HEADER: &str = "x-amz-target";

/// The resource attributes an exporter names the producing service with (OpenTelemetry semantic
/// conventions), read as the namespace of a series the export does not identify otherwise:
/// "`service.namespace` — a namespace for `service.name`", and the name itself beneath it.
const SERVICE_NAMESPACE_ATTRIBUTE: &str = "service.namespace";
const SERVICE_NAME_ATTRIBUTE: &str = "service.name";

/// The namespace an export that identifies none at all lands in, which is what an OpenTelemetry
/// pipeline publishing into CloudWatch uses when its configuration names no namespace.
pub const DEFAULT_NAMESPACE: &str = "default";

/// How many nanoseconds a data point's instants are counted in per second: a data point carries
/// "`time_unix_nano` … nanoseconds since the UNIX epoch" and a `MetricDatum`'s `Timestamp` is an
/// instant this protocol writes in seconds.
const NANOS_PER_SECOND: f64 = 1_000_000_000.0;

/// The quantile the smallest observation of a population sits at, and the one the largest sits
/// at — the two ends a `Summary` data point reports the distribution by, which are the minimum
/// and the maximum of the statistics a `MetricDatum` states a population with.
const MIN_QUANTILE: f64 = 0.0;
const MAX_QUANTILE: f64 = 1.0;

/// How many data points ONE export is read from.
///
/// The ingest takes at most this many metrics in one request ("Each request is also limited to
/// no more than 1000 different metrics"), so an export past it cannot be published whole however
/// it is split — which is what bounds this walk and what it builds.
const MAX_DATA_POINTS: usize = 1000;

/// The most dimensions one metric may carry: "You can assign up to 30 dimensions to a metric"
/// (`Dimension`), the same cap the `Dimensions` member's own `length` declares. A data point
/// identified by more pairs than that names no series this ingest can hold, so it is counted as
/// rejected rather than refusing the whole export.
const MAX_DIMENSIONS: usize = 30;

/// Whether `req` is the protocol's metrics export.
#[must_use]
pub fn is_export(req: &RtRequest) -> bool {
    req.method().eq_ignore_ascii_case(EXPORT_METHOD) && path_of(req) == EXPORT_PATH
}

/// Whether the request these parts came from addresses the protocol's metrics export.
///
/// The claim is the METHOD and the PATH, which are this endpoint's own: an export presenting a
/// BEARER credential carries no SigV4 credential scope, so the front door can resolve no target
/// service from it and would answer that no service serves it. A request of another method to
/// the same path is no export at all and is left to the framework's own routing refusal.
#[must_use]
pub fn claims_parts(parts: &::smithy_server_runtime::http::request::Parts) -> bool {
    parts.method == EXPORT_METHOD && parts.uri.path() == EXPORT_PATH
}

/// WHICH credential a dispatch of this endpoint authenticates, which is the one thing the two
/// differ in: an export presenting either is served by the dispatch that takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Credential {
    /// A CloudWatch API key, presented as a bearer token and verified here.
    BearerApiKey,
    /// A SigV4 signature, verified by the front door before this dispatch is reached.
    SigV4,
}

/// The bearer token `req` presents, or `None` when it presents no bearer credential.
///
/// STRICT: a credential presented to this endpoint is a bearer credential or nothing — a request
/// under any other scheme presents no credential this endpoint can authenticate. The scheme
/// itself is compared case-insensitively, as RFC 7235 §2.1 defines it, through the tree's own
/// spelling of it.
fn presented_token(req: &RtRequest) -> Option<&str> {
    let credential = req.headers().get("authorization")?.trim();
    let (scheme, token) = credential.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case(::service_common::jwt::BEARER_SCHEME)
        .then(|| token.trim())
        .filter(|token| !token.is_empty())
}

/// Whether an export is SIGV4-SIGNED: it presents a SigV4 credential in either of the two
/// presentations that protocol defines.
///
/// Read through the tree's one reading of a SigV4 presentation
/// (`service_common::sigv4_presentation`), which is the same reading the front door's own
/// refusal layer asks about a request — this one decides which dispatch serves the export, and
/// the front door then verifies the signature of a request this one called signed, so the two
/// cannot disagree about what was presented.
#[must_use]
pub fn presents_sigv4(req: &RtRequest) -> bool {
    ::service_common::sigv4_presentation::presents_a_credential(
        req.headers().get("authorization"),
        req.uri().split_once('?').map(|(_, query)| query),
    )
}

/// The NAME of the service's own Smithy service shape, which an `awsJson` call names the
/// operation under: the local part of the shape id the generated entry carries, read off the
/// model rather than restated here.
fn service_shape_name(svc: &dyn Service) -> String {
    let shape_id = svc.definition().identity().shape_id();
    shape_id.rsplit('#').next().unwrap_or(shape_id).to_string()
}

/// The path `req` addresses, without a query string.
fn path_of(req: &RtRequest) -> &str {
    let uri = req.uri();
    let path = uri.split('?').next().unwrap_or(uri);
    // An absolute-form request target carries the scheme and authority before the path.
    match path.find("://") {
        Some(scheme) => match path[scheme + 3..].find('/') {
            Some(at) => &path[scheme + 3 + at..],
            None => "/",
        },
        None => path,
    }
}

/// Whether this export's own encoding is the protocol's JSON one, which is the encoding its
/// answer is written in.
///
/// "The server MUST respond with the same `Content-Type` as the request" (OTLP/HTTP): an
/// exporter decodes the answer with the codec it sent, so the encoding of an answer is the
/// request's rather than a choice of this endpoint.
fn answers_json(req: &RtRequest) -> bool {
    req.headers()
        .get("content-type")
        .is_some_and(|media_type| media_type.to_ascii_lowercase().contains("json"))
}

/// The export `req` carries, read in whichever of the protocol's two encodings it was sent in,
/// or `None` for a body that is neither.
///
/// "OTLP/HTTP … uses Protobuf binary format in the request body … [and] MAY also use JSON
/// encoded Protobuf payloads" (OpenTelemetry protocol specification), the two keyed by the
/// request's own media type: both are read with the protocol's PUBLISHED messages, so the
/// encodings cannot be read as two different protocols here. The media type decides which is
/// tried first and the other is still tried, because an exporter that mislabels its payload has
/// still sent one of the two.
///
/// Either encoding may have TRAVELLED compressed — "the client MAY gzip the content and in that
/// case MUST include `Content-Encoding: gzip` request header" (the same specification) — so the
/// body is read with the content coding it declares undone, through the tree's one bounded
/// reading of such a body (`service_common::transport_decoded_body`).
fn decoded_export(req: &RtRequest) -> Option<ExportMetricsServiceRequest> {
    let body = ::service_common::transport_decoded_body::decoded(req)?;
    let body: &[u8] = &body;
    let as_protobuf = || ExportMetricsServiceRequest::decode(body).ok();
    let as_json = || ::serde_json::from_slice::<ExportMetricsServiceRequest>(body).ok();
    if answers_json(req) {
        return as_json().or_else(as_protobuf);
    }
    as_protobuf().or_else(as_json)
}

/// The operation this service serves the protocol's metrics export with.
///
/// An [`ErasedOperation`] rather than a response built in [`Service::override_operation`],
/// because that seam hands the router a BORROWED operation. It holds the shared engine, which is
/// what the authorization decision reads the caller's identity and its policies through, and
/// nothing else: the ingest itself is the generated `PutMetricData`, reached through the routing
/// table.
pub struct OtlpMetrics<Eng> {
    engine: ::std::sync::Arc<Eng>,
    /// The credential this dispatch authenticates ([`Credential`]).
    credential: Credential,
    served: PhantomData<Eng>,
}

impl<Eng> OtlpMetrics<Eng> {
    /// The one export endpoint a service holds for an export presenting `credential`, built from
    /// the shared engine.
    pub fn new(engine: ::std::sync::Arc<Eng>, credential: Credential) -> Self {
        Self {
            engine,
            credential,
            served: PhantomData,
        }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for OtlpMetrics<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let as_json = answers_json(req);
            // WHO the export speaks for, before anything of its body is read: a BEARER credential
            // is an API key this account issued to an IAM user and is verified here, naming that
            // user; a SIGNED export was already verified by the front door, and the principal its
            // access key id resolves to is read with the decision below.
            let presented = match self.credential {
                Credential::BearerApiKey => {
                    // An export under no credential at all, or under a scheme this endpoint does
                    // not take, presented nothing to authenticate; one that presented a bearer
                    // token the account holds no active key for presented a credential that
                    // authenticates nobody. Both are answered as the same class — the key
                    // presented did not authenticate — which is what this endpoint states about
                    // an export it cannot attribute.
                    let Some(token) = presented_token(req) else {
                        return refused(as_json, ACCESS_DENIED_STATUS, UNAUTHENTICATED_KEY_MESSAGE);
                    };
                    let Some(identity) = self.api_key_identity(token) else {
                        return refused(as_json, ACCESS_DENIED_STATUS, UNAUTHENTICATED_KEY_MESSAGE);
                    };
                    Some(identity)
                }
                Credential::SigV4 => None,
            };

            // The decision AWS takes in front of the ingest: an export is a publish, so the
            // action it asks for is the publish's, and an export authenticated by an API KEY asks
            // for the use of that key besides. Every action the call performs is decided against
            // the SAME identity-based policies, in the order the call performs them, so the
            // refusal names the permission actually missing. A refused export reads and writes
            // nothing, and is told so in the protocol's own rejection message.
            let asked = ASKED_ACTIONS.iter().skip(usize::from(presented.is_none()));
            for name in asked {
                let action = crate::service::authorization::action_for(name);
                if let Err(message) = self.authorize(ctx, presented.as_deref(), &action) {
                    return refused(as_json, ACCESS_DENIED_STATUS, &message);
                }
            }

            let Some(export) = decoded_export(req) else {
                return refused(as_json, BAD_REQUEST_STATUS, UNREADABLE_EXPORT_MESSAGE);
            };

            // Each data point as the datum it reports, grouped by the namespace of the series it
            // belongs to: a publish states ONE namespace, so one group is one call of the ingest.
            let read = match read_export(&export) {
                Ok(read) => read,
                Err(over_the_cap) => return refused(as_json, BAD_REQUEST_STATUS, &over_the_cap),
            };
            if read.published.is_empty() {
                // An export carrying no data point at all is a well-formed export of nothing,
                // which the protocol has a receiver accept; the publish of an EMPTY batch is a
                // mistake in a request that meant to submit datums, so the two are not the same
                // call.
                return accepted(as_json, read.rejected, &read.reasons);
            }
            let mut rejected = read.rejected;
            let mut reasons = read.reasons;
            let mut stored_any = false;
            let mut refusal: Option<(u16, String)> = None;
            for (namespace, datums) in read.published {
                let taken = i64::try_from(datums.len()).unwrap_or(i64::MAX);
                let Some(answered) = self.ingest(svc, req, ctx, &namespace, datums).await else {
                    return refused(as_json, UNSERVED_STATUS, UNSERVED_EXPORT_MESSAGE);
                };
                if answered.status == 200 {
                    stored_any = true;
                    continue;
                }
                // The ingest refused this namespace's datums and said why; its own status and
                // sentence are what the exporter is told, in the protocol's rejection message
                // rather than in this service's envelope, which an exporter cannot read.
                rejected = rejected.saturating_add(taken);
                reasons.push(answered.refusal.clone());
                refusal.get_or_insert((answered.status, answered.refusal));
            }
            match refusal {
                // Nothing of the export was taken: the export is refused as the ingest refused
                // it, rather than answered as a success that stored nothing.
                Some((status, message)) if !stored_any => refused(as_json, status, &message),
                _ => accepted(as_json, rejected, &reasons),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // This endpoint is no operation of the model, so there is nothing to read schemes from.
        // The dispatch that takes an API KEY declares NO scheme, which is what the router reads
        // as "served unsigned": such an export authenticates with a bearer credential rather than
        // with a SigV4 signature, and this endpoint is what verifies it
        // ([`OtlpMetrics::api_key_identity`]). The dispatch that takes a SIGNED export overrides
        // nothing, which leaves the request to be verified by whichever registered authenticator
        // recognises it, the SigV4 one; it does NOT leave the request unsigned.
        match self.credential {
            Credential::BearerApiKey => Some(&[]),
            Credential::SigV4 => None,
        }
    }
}

/// What the ingest answered: its status, and what it said when it refused.
struct Ingested {
    status: u16,
    /// The sentence the ingest refused the datums with, where it refused them.
    refusal: String,
}

/// Everything one export is read as: the datums to publish, grouped by the namespace of the
/// series each belongs to, and what was not read.
struct ReadExport {
    /// One entry per namespace, carrying the datums published into it.
    published: BTreeMap<String, Vec<Value>>,
    /// How many data points the export carried that name no series this ingest can hold.
    rejected: i64,
    /// What it is about each of them that was not read.
    reasons: Vec<String>,
}

impl<Eng: Send + Sync + 'static> OtlpMetrics<Eng> {
    /// Hand `datums` to this service's one ingest — the generated `PutMetricData`, reached
    /// through the routing table — over the SAME request this export arrived in, so the ingest
    /// reads the caller's own credential scope (the Region a published series belongs to) and
    /// answers with its own refusals.
    ///
    /// The rebuilt request is an `awsJson1_0` call of this service, which is one of the protocols
    /// its model declares, so the publish reads the batch through the generated codec rather than
    /// through a second reading written here.
    ///
    /// `None` when the request cannot be rebuilt for it, which is a request whose body cannot be
    /// replayed, or an emulator whose routing table somehow names no ingest.
    async fn ingest(
        &self,
        svc: &dyn Service,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
        namespace: &str,
        datums: Vec<Value>,
    ) -> Option<Ingested> {
        let body = json!({ "Namespace": namespace, "MetricData": datums }).to_string();
        let mut ingest = req.try_clone()?;
        ingest.set_uri("/").ok()?;
        ingest
            .headers_mut()
            .insert("content-type", AWS_JSON_CONTENT_TYPE);
        ingest.headers_mut().insert(
            RPC_TARGET_HEADER,
            format!("{}.{EXPORT_ACTION}", service_shape_name(svc)),
        );
        if ingest.headers().get("content-length").is_some() {
            ingest
                .headers_mut()
                .insert("content-length", body.len().to_string());
        }
        // The body this endpoint composed travels uncompressed, whatever coding the export it was
        // read from declared.
        ingest.headers_mut().remove("content-encoding");
        *ingest.body_mut() = SdkBody::from(body);
        let operation = svc.definition().routing_table().get(EXPORT_ACTION)?;
        let answered = operation.run(svc, &ingest, ctx).await;
        let status = answered.status().as_u16();
        let body: Option<Value> = answered
            .body()
            .bytes()
            .and_then(|bytes| ::serde_json::from_slice(bytes).ok());
        // The sentence the ingest refused with, whichever casing its envelope rendered it in.
        let refusal = body
            .as_ref()
            .and_then(|body| {
                body.get("Message")
                    .or_else(|| body.get("message"))
                    .and_then(Value::as_str)
            })
            .unwrap_or_default()
            .to_string();
        Some(Ingested { status, refusal })
    }

    /// IAM's decision about `action` for the principal this export speaks for: the IAM user a
    /// presented API KEY was issued to, or the principal the request's own credential scope
    /// resolves to for a signed export.
    ///
    /// The two differ only in how the principal is NAMED; the documents read and the sentence a
    /// refusal carries are the same decision either way
    /// ([`crate::service::authorization::action_refusal`]).
    fn authorize(
        &self,
        ctx: &OperationContext<'_>,
        presented: Option<&str>,
        action: &str,
    ) -> Result<(), String> {
        match presented {
            Some(identity) => crate::service::authorization::identity_action_refusal(
                &*self.engine,
                identity,
                action,
            ),
            None => crate::service::authorization::action_refusal(&*self.engine, ctx, action),
        }
    }

    /// The IAM USER a presented token speaks for: the ARN of the user holding the CloudWatch API
    /// key whose secret is `token`, where the account issued one it still holds `Active` and
    /// unexpired. `None` for a token the account never issued, one it no longer holds, or one of
    /// another service's credentials — none of which authenticates anything here.
    ///
    /// Asked of IAM's own store, which holds the verifier of every service-specific credential's
    /// secret and the user that holds it: this service keeps no copy of a credential and cannot
    /// mint one. An export on an engine carrying no IAM store presents a credential nothing
    /// issued, so it authenticates nobody.
    fn api_key_identity(&self, token: &str) -> Option<String> {
        use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;

        let iam = iam_store::service_state(&*self.engine)?;
        let store = iam.lock();
        #[allow(clippy::cast_possible_truncation)]
        let credential = store.service_specific_credential_for_secret(
            crate::state::alarm_actions::CLOUDWATCH_SERVICE_PRINCIPAL,
            token,
            crate::state::now_secs() as i64,
        )?;
        // The principal is the USER the credential was created for, named by the ARN the account
        // holds that user under; a credential whose user the account no longer holds speaks for
        // nobody.
        store
            .users
            .get(&iam_store::name_key(&credential.user_name))
            .map(|user| user.arn.clone())
    }
}

/// What an export this service could not read as the protocol's own message is refused with, and
/// the HTTP status that refusal carries: the request itself is at fault.
const UNREADABLE_EXPORT_MESSAGE: &str =
    "The request body is not an OTLP ExportMetricsServiceRequest";
const BAD_REQUEST_STATUS: u16 = 400;

/// The status an authorization failure is answered at.
const ACCESS_DENIED_STATUS: u16 = 403;

/// What an export whose BEARER credential authenticated nobody is refused with: no API key this
/// account issued and still holds was presented, so there is no identity to decide the export
/// for.
///
/// The whole sentence is fixed text for this class — it quotes nothing of the credential that
/// was presented, and says only that the authentication failed, never whether the account ever
/// issued such a key, so a client learns nothing about another account's keys from it.
const UNAUTHENTICATED_KEY_MESSAGE: &str = "Authentication failed: invalid API key.";

/// What an export is refused with when this emulator cannot reach its own ingest for it, which
/// is a misconfiguration of the emulator rather than anything about the request — so it is the
/// status an exporter retries, not one that blames the request.
const UNSERVED_EXPORT_MESSAGE: &str = "The metric ingest is unavailable on this emulator engine";
const UNSERVED_STATUS: u16 = 503;

/// Every data point of the export, as the datums to publish grouped by namespace, or the sentence
/// refusing an export carrying more data points than the ingest takes.
///
/// The encoding nests the data points three levels deep —
/// `resource_metrics[].scope_metrics[].metrics[].<data type>.data_points[]` — so one export ships
/// the metrics of several resources and scopes together; what is read is every data point of all
/// of them, because each one is one datum. At most ONE data point past what the ingest takes in a
/// batch is read ([`MAX_DATA_POINTS`]): an export past that maximum is refused whole, so nothing
/// past it has to be seen and no export can grow this walk, or what it builds, without bound.
fn read_export(export: &ExportMetricsServiceRequest) -> Result<ReadExport, String> {
    let mut read = ReadExport {
        published: BTreeMap::new(),
        rejected: 0,
        reasons: Vec::new(),
    };
    let mut seen = 0usize;
    for resource_metrics in &export.resource_metrics {
        let resource: &[KeyValue] = resource_metrics
            .resource
            .as_ref()
            .map_or(&[], |resource| resource.attributes.as_slice());
        for scope in &resource_metrics.scope_metrics {
            for metric in &scope.metrics {
                // What is left of the export's own cap, plus the ONE data point past it that
                // makes the export refusable: the clamp is passed INTO the reading, so no datum
                // past it is ever built, whatever count a data type of this metric carries.
                let room = MAX_DATA_POINTS.saturating_sub(seen).saturating_add(1);
                for point in datums_of(metric, resource, room) {
                    seen += 1;
                    if seen > MAX_DATA_POINTS {
                        return Err(format!(
                            "an export carries at most {MAX_DATA_POINTS} data points"
                        ));
                    }
                    match point {
                        Ok(published) => read
                            .published
                            .entry(published.namespace)
                            .or_default()
                            .push(published.datum),
                        Err(reason) => {
                            read.rejected = read.rejected.saturating_add(1);
                            if !read.reasons.contains(&reason) {
                                read.reasons.push(reason);
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(read)
}

/// One data point as everything the publish of it states: the namespace of the series it belongs
/// to, and the `MetricDatum` it reports.
struct Published {
    namespace: String,
    datum: Value,
}

/// At most `limit` data points of `metric`, each as the datum it reports or the reason it reports
/// none.
///
/// Which data points a metric carries is its DATA TYPE, and each of the protocol's types states a
/// measurement in one of the two forms a `MetricDatum` does: a `Gauge` and a `Sum` carry one
/// NUMBER each, which is the datum's `Value`, while a `Histogram`, an `ExponentialHistogram` and
/// a `Summary` carry a POPULATION — its count, its sum and the two ends of its distribution —
/// which is the datum's `StatisticValues` ("Represents a set of statistics that describes a
/// specific metric", whose four members are exactly those). A metric carrying no data type at all
/// reports nothing.
///
/// `limit` is what the caller has left of the export's own cap ([`read_export`]), and it is applied
/// to the data points of EVERY type BEFORE a datum is built from one: the count of data points one
/// metric carries is the caller's, so the clamp has to dominate the building rather than trail it.
fn datums_of(
    metric: &Metric,
    resource: &[KeyValue],
    limit: usize,
) -> Vec<Result<Published, String>> {
    let unit = otlp_format::unit_name_for_code(&metric.unit);
    let read = |attributes: &[KeyValue], at_nanos: u64, measurement: Value| {
        let Some(identity) = series_of(metric, resource, attributes) else {
            return Err(UNHOLDABLE_SERIES_MESSAGE.to_string());
        };
        let mut datum = json!({
            "MetricName": identity.metric_name,
            "Timestamp": epoch_seconds(at_nanos),
        });
        let members = datum
            .as_object_mut()
            .expect("the datum just written is a JSON object");
        if !identity.dimensions.is_empty() {
            members.insert("Dimensions".to_string(), json!(identity.dimensions));
        }
        if let Some(unit) = &unit {
            members.insert("Unit".to_string(), json!(unit));
        }
        for (member, value) in measurement
            .as_object()
            .expect("a measurement is written as a JSON object")
        {
            members.insert(member.clone(), value.clone());
        }
        Ok(Published {
            namespace: identity.namespace,
            datum,
        })
    };
    match metric.data.as_ref() {
        Some(Data::Gauge(gauge)) => gauge
            .data_points
            .iter()
            .take(limit)
            .map(|point| {
                read(
                    &point.attributes,
                    point.time_unix_nano,
                    json!({ "Value": number(point) }),
                )
            })
            .collect(),
        Some(Data::Sum(sum)) => sum
            .data_points
            .iter()
            .take(limit)
            .map(|point| {
                read(
                    &point.attributes,
                    point.time_unix_nano,
                    json!({ "Value": number(point) }),
                )
            })
            .collect(),
        Some(Data::Histogram(histogram)) => histogram
            .data_points
            .iter()
            .take(limit)
            .map(|point| {
                read(
                    &point.attributes,
                    point.time_unix_nano,
                    statistics(
                        point.count,
                        point.sum.unwrap_or_default(),
                        point.min,
                        point.max,
                    ),
                )
            })
            .collect(),
        Some(Data::ExponentialHistogram(histogram)) => histogram
            .data_points
            .iter()
            .take(limit)
            .map(|point| {
                read(
                    &point.attributes,
                    point.time_unix_nano,
                    statistics(
                        point.count,
                        point.sum.unwrap_or_default(),
                        point.min,
                        point.max,
                    ),
                )
            })
            .collect(),
        Some(Data::Summary(summary)) => summary
            .data_points
            .iter()
            .take(limit)
            .map(|point| {
                let at = |wanted: f64| {
                    point
                        .quantile_values
                        .iter()
                        .find(|quantile| (quantile.quantile - wanted).abs() < f64::EPSILON)
                        .map(|quantile| quantile.value)
                };
                read(
                    &point.attributes,
                    point.time_unix_nano,
                    statistics(point.count, point.sum, at(MIN_QUANTILE), at(MAX_QUANTILE)),
                )
            })
            .collect(),
        None => Vec::new(),
    }
}

/// What a data point identifying a series this ingest cannot hold is counted as: the pairs that
/// identify it are more than a metric may carry.
const UNHOLDABLE_SERIES_MESSAGE: &str =
    "a data point identified by more than 30 pairs names no CloudWatch metric";

/// The measurement of a POPULATION as a `MetricDatum` states one: the four statistics
/// `StatisticValues` declares, with the ends of the distribution falling back to the mean of the
/// population for a data point that reports none — the only value a single-valued population has.
fn statistics(count: u64, sum: f64, minimum: Option<f64>, maximum: Option<f64>) -> Value {
    #[allow(clippy::cast_precision_loss)]
    let sample_count = count as f64;
    let mean = if sample_count > 0.0 {
        sum / sample_count
    } else {
        0.0
    };
    json!({
        "StatisticValues": {
            "SampleCount": sample_count,
            "Sum": sum,
            "Minimum": minimum.unwrap_or(mean),
            "Maximum": maximum.unwrap_or(mean),
        }
    })
}

/// The number one numeric data point reports, in either of the two forms the protocol states one
/// in ("`as_double`", "`as_int`").
#[allow(clippy::cast_precision_loss)]
fn number(point: &opentelemetry_proto::tonic::metrics::v1::NumberDataPoint) -> f64 {
    match point.value {
        Some(number_data_point::Value::AsDouble(value)) => value,
        Some(number_data_point::Value::AsInt(value)) => value as f64,
        None => 0.0,
    }
}

/// The CloudWatch series one data point reports: its namespace, its metric name and its
/// dimensions.
struct Series {
    namespace: String,
    metric_name: String,
    /// The dimension set, as the `Dimensions` member of a datum carries it.
    dimensions: Vec<Value>,
}

/// The series a data point of `metric` reports, read from what the export states about it (see
/// the [module docs](self)), or `None` for one identified by more pairs than a metric may carry.
fn series_of(metric: &Metric, resource: &[KeyValue], attributes: &[KeyValue]) -> Option<Series> {
    let stated = |key: &str| string_attribute(attributes, key);
    let qualified = otlp_format::qualified_name_parts(&metric.name);
    let namespace = stated(otlp_format::NAMESPACE_KEY)
        .or_else(|| qualified.as_ref().map(|(namespace, _)| namespace.clone()))
        .or_else(|| string_attribute(resource, SERVICE_NAMESPACE_ATTRIBUTE))
        .or_else(|| string_attribute(resource, SERVICE_NAME_ATTRIBUTE))
        .unwrap_or_else(|| DEFAULT_NAMESPACE.to_string());
    let metric_name = stated(otlp_format::METRIC_NAME_KEY)
        .or_else(|| qualified.map(|(_, metric_name)| metric_name))
        .unwrap_or_else(|| metric.name.clone());
    let dimensions = dimensions_of(attributes);
    (dimensions.len() <= MAX_DIMENSIONS).then_some(Series {
        namespace,
        metric_name,
        dimensions,
    })
}

/// The dimension set a data point's identifying pairs state: the `Dimensions` list this service's
/// own export writes one as, where the point carries it, and otherwise every attribute of the
/// point that is not one of the pairs naming the metric itself.
///
/// An attribute whose value is no scalar names no dimension value, so it identifies nothing here;
/// a dimension's name and value are what a later read keys the series by, so both are carried as
/// the attribute stated them.
fn dimensions_of(attributes: &[KeyValue]) -> Vec<Value> {
    let listed = attributes
        .iter()
        .find(|attribute| attribute.key == otlp_format::DIMENSIONS_KEY)
        .and_then(|attribute| attribute.value.as_ref())
        .and_then(|value| value.value.as_ref())
        .and_then(|value| match value {
            AnyValueKind::KvlistValue(pairs) => Some(pairs.values.as_slice()),
            _ => None,
        });
    let named = |pairs: &[KeyValue]| -> Vec<Value> {
        pairs
            .iter()
            .filter(|attribute| {
                ![
                    otlp_format::NAMESPACE_KEY,
                    otlp_format::METRIC_NAME_KEY,
                    otlp_format::DIMENSIONS_KEY,
                ]
                .contains(&attribute.key.as_str())
            })
            .filter_map(|attribute| {
                let value = scalar_attribute(attribute)?;
                Some(json!({ "Name": attribute.key, "Value": value }))
            })
            .collect()
    };
    match listed {
        Some(pairs) => named(pairs),
        None => named(attributes),
    }
}

/// The string value `attributes` carries at `key`.
fn string_attribute(attributes: &[KeyValue], key: &str) -> Option<String> {
    let attribute = attributes.iter().find(|attribute| attribute.key == key)?;
    match attribute.value.as_ref()?.value.as_ref()? {
        AnyValueKind::StringValue(text) => (!text.is_empty()).then(|| text.clone()),
        _ => None,
    }
}

/// One attribute's value as the text a dimension carries, for the scalar values the protocol
/// states ("`string_value`", "`int_value`", "`double_value`", "`bool_value`"); `None` for a value
/// that is no scalar, and for an empty one, which no dimension value may be
/// (`DimensionValue`, `length 1..1024`).
fn scalar_attribute(attribute: &KeyValue) -> Option<String> {
    let value = match attribute.value.as_ref()?.value.as_ref()? {
        AnyValueKind::StringValue(text) => text.clone(),
        AnyValueKind::IntValue(value) => value.to_string(),
        AnyValueKind::DoubleValue(value) => value.to_string(),
        AnyValueKind::BoolValue(value) => value.to_string(),
        _ => return None,
    };
    (!value.is_empty()).then_some(value)
}

/// `nanos` nanoseconds after the epoch as the epoch seconds a `Timestamp` is written in on this
/// service's JSON wire.
#[allow(clippy::cast_precision_loss)]
fn epoch_seconds(nanos: u64) -> f64 {
    nanos as f64 / NANOS_PER_SECOND
}

/// HTTP 200 with the protocol's own `ExportMetricsServiceResponse`.
///
/// `rejected` is how many data points of the export were not ingested, and `reasons` what was
/// wrong with them: the protocol has a receiver report a partially accepted export that way —
/// "the server MUST initialize the `rejected_data_points` field with the number of the data points
/// it rejected" — rather than fail the whole export, and an export every data point of which was
/// accepted carries no partial success at all.
fn accepted(as_json: bool, rejected: i64, reasons: &[String]) -> RtResponse {
    let error_message = reasons.join("; ");
    if as_json {
        let body = if rejected > 0 {
            json!({
                "partialSuccess": {
                    "rejectedDataPoints": rejected.to_string(),
                    "errorMessage": error_message,
                }
            })
        } else {
            json!({})
        };
        return answer(200, JSON_CONTENT_TYPE, body.to_string().into_bytes());
    }
    let partial_success = (rejected > 0).then_some(ExportMetricsPartialSuccess {
        rejected_data_points: rejected,
        error_message,
    });
    let mut body = Vec::new();
    ExportMetricsServiceResponse { partial_success }
        .encode(&mut body)
        .expect("a Vec is written to without failing");
    answer(200, PROTOBUF_CONTENT_TYPE, body)
}

/// A REFUSED export, in the message the protocol states a rejection in: the HTTP status the class
/// carries, and the `google.rpc.Status` whose `code` is the canonical code of that class and
/// whose `message` is the sentence stating it.
fn refused(as_json: bool, status: u16, message: &str) -> RtResponse {
    let code = rpc_code_for_status(status);
    if as_json {
        let body = json!({ "code": code, "message": message });
        return answer(status, JSON_CONTENT_TYPE, body.to_string().into_bytes());
    }
    let body = Status {
        code,
        message: message.to_string(),
    }
    .encode_to_vec();
    answer(status, PROTOBUF_CONTENT_TYPE, body)
}

/// One answer of this endpoint: the status, the media type its body is encoded in, and the body.
fn answer(status: u16, content_type: &str, body: Vec<u8>) -> RtResponse {
    let mut response = RtResponse::new(
        StatusCode::try_from(status).expect("the status is one this module states"),
        SdkBody::from(body),
    );
    response
        .headers_mut()
        .insert("content-type", content_type.to_string());
    response
}

/// The canonical codes `google.rpc.Status$code` carries, in the numbering `google.rpc.Code`
/// assigns them: the ones the HTTP statuses this endpoint answers map onto
/// ([`rpc_code_for_status`]).
const UNKNOWN: i32 = 2;
/// See [`UNKNOWN`].
const INVALID_ARGUMENT: i32 = 3;
/// See [`UNKNOWN`].
const NOT_FOUND: i32 = 5;
/// See [`UNKNOWN`].
const PERMISSION_DENIED: i32 = 7;
/// See [`UNKNOWN`].
const RESOURCE_EXHAUSTED: i32 = 8;
/// See [`UNKNOWN`].
const UNIMPLEMENTED: i32 = 12;
/// See [`UNKNOWN`].
const UNAVAILABLE: i32 = 14;

/// The canonical code a refusal answered with the HTTP status `status` carries, by the gRPC
/// specification's own mapping of an HTTP status onto a `google.rpc.Code` ("HTTP to gRPC Status
/// Code Mapping"): a status that mapping does not name is `UNKNOWN`, which is what it states for
/// every other one.
fn rpc_code_for_status(status: u16) -> i32 {
    match status {
        400 => INVALID_ARGUMENT,
        401 | 403 => PERMISSION_DENIED,
        404 => NOT_FOUND,
        429 => RESOURCE_EXHAUSTED,
        501 => UNIMPLEMENTED,
        502..=504 => UNAVAILABLE,
        _ => UNKNOWN,
    }
}

/// `google.rpc.Status`, as the protocol's own rejection message: the canonical code of the class
/// and the sentence stating it, at the field numbers that definition assigns them. Only the two
/// members a rejection carries are declared; the codec skips every other field of the published
/// message as unknown.
///
/// Declared here rather than taken from the service that already states it
/// (`logs::state::open_telemetry`), because that crate DEPENDS on this one — a metric alarm over a
/// log query is this service's own ([`crate::state::log_alarm_evaluation`]) — so the edge back is a
/// cycle cargo refuses. What is written is the message LAYOUT, transcribed from that definition's
/// own field numbers; the codec that encodes it is the maintained one this crate already writes the
/// OpenTelemetry messages of a metric stream with ([`prost`]).
#[derive(Clone, PartialEq, ::prost::Message)]
struct Status {
    #[prost(int32, tag = "1")]
    code: i32,
    #[prost(string, tag = "2")]
    message: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValueList};
    use opentelemetry_proto::tonic::metrics::v1::{
        Gauge, NumberDataPoint, ResourceMetrics, ScopeMetrics, Summary, SummaryDataPoint,
    };
    use opentelemetry_proto::tonic::resource::v1::Resource;

    /// One string attribute.
    fn pair(key: &str, value: &str) -> KeyValue {
        KeyValue {
            key: key.to_string(),
            value: Some(AnyValue {
                value: Some(AnyValueKind::StringValue(value.to_string())),
            }),
            ..KeyValue::default()
        }
    }

    /// One export of `metric` by a resource carrying `resource` attributes.
    fn export(metric: Metric, resource: Vec<KeyValue>) -> ExportMetricsServiceRequest {
        ExportMetricsServiceRequest {
            resource_metrics: vec![ResourceMetrics {
                resource: Some(Resource {
                    attributes: resource,
                    ..Resource::default()
                }),
                scope_metrics: vec![ScopeMetrics {
                    metrics: vec![metric],
                    ..ScopeMetrics::default()
                }],
                ..ResourceMetrics::default()
            }],
        }
    }

    /// What one export is read as, where it is within the cap the ingest takes.
    fn read(export: &ExportMetricsServiceRequest) -> ReadExport {
        read_export(export).expect("the exports of these tables are within the cap")
    }

    /// One gauge metric of `name` carrying one data point with `attributes`.
    fn gauge(name: &str, unit: &str, attributes: Vec<KeyValue>) -> Metric {
        Metric {
            name: name.to_string(),
            unit: unit.to_string(),
            data: Some(Data::Gauge(Gauge {
                data_points: vec![NumberDataPoint {
                    attributes,
                    time_unix_nano: 1_700_000_100_500_000_000,
                    value: Some(number_data_point::Value::AsDouble(12.5)),
                    ..NumberDataPoint::default()
                }],
            })),
            ..Metric::default()
        }
    }

    /// RULE: the series a data point reports is read from what the export states about it — the
    /// identifying pairs this service's own metric-stream format writes, the AWS-qualified metric
    /// name, then the resource's service attributes — and an export that identifies no namespace
    /// lands in the default one.
    #[test]
    fn a_data_point_reports_the_series_the_export_identifies() {
        // (case, the metric, the resource attributes, the namespace and metric name it names)
        let rows: Vec<(&str, Metric, Vec<KeyValue>, &str, &str)> = vec![
            (
                "the identifying pairs of this service's own export format",
                gauge(
                    "amazonaws.com/Custom/Ignored/Ignored",
                    "",
                    vec![
                        pair(otlp_format::NAMESPACE_KEY, "Custom/Stated"),
                        pair(otlp_format::METRIC_NAME_KEY, "Latency"),
                    ],
                ),
                vec![pair(SERVICE_NAME_ATTRIBUTE, "checkout")],
                "Custom/Stated",
                "Latency",
            ),
            (
                "an AWS-qualified metric name",
                gauge("amazonaws.com/AWS/EC2/CPUUtilization", "", Vec::new()),
                vec![pair(SERVICE_NAME_ATTRIBUTE, "checkout")],
                "AWS/EC2",
                "CPUUtilization",
            ),
            (
                "the resource's service namespace",
                gauge("http.server.duration", "", Vec::new()),
                vec![
                    pair(SERVICE_NAMESPACE_ATTRIBUTE, "Shop"),
                    pair(SERVICE_NAME_ATTRIBUTE, "checkout"),
                ],
                "Shop",
                "http.server.duration",
            ),
            (
                "the resource's service name alone",
                gauge("http.server.duration", "", Vec::new()),
                vec![pair(SERVICE_NAME_ATTRIBUTE, "checkout")],
                "checkout",
                "http.server.duration",
            ),
            (
                "a resource that describes nothing",
                gauge("http.server.duration", "", Vec::new()),
                Vec::new(),
                DEFAULT_NAMESPACE,
                "http.server.duration",
            ),
        ];
        for (case, metric, resource, namespace, metric_name) in rows {
            let read = read(&export(metric, resource));
            let datums = read
                .published
                .get(namespace)
                .unwrap_or_else(|| panic!("case {case:?}: expected the namespace {namespace:?}, got {:?}", read.published.keys().collect::<Vec<_>>()));
            assert_eq!(
                datums[0]["MetricName"],
                json!(metric_name),
                "case {case:?}: expected the metric name {metric_name:?}, got {:?}",
                datums[0]
            );
        }
    }

    /// RULE: a data point's remaining attributes are the series' dimensions, read from the
    /// `Dimensions` list where the export carries one.
    #[test]
    fn the_identifying_attributes_become_the_dimension_set() {
        // (case, the data point's attributes, the dimensions the datum carries)
        let rows: Vec<(&str, Vec<KeyValue>, Value)> = vec![
            (
                "the attributes of an exporter that states no identity",
                vec![pair("Service", "checkout"), pair("Stage", "prod")],
                json!([
                    {"Name": "Service", "Value": "checkout"},
                    {"Name": "Stage", "Value": "prod"},
                ]),
            ),
            (
                "the Dimensions list of this service's own export format",
                vec![
                    pair(otlp_format::NAMESPACE_KEY, "Custom/Stated"),
                    pair(otlp_format::METRIC_NAME_KEY, "Latency"),
                    KeyValue {
                        key: otlp_format::DIMENSIONS_KEY.to_string(),
                        value: Some(AnyValue {
                            value: Some(AnyValueKind::KvlistValue(KeyValueList {
                                values: vec![pair("Service", "checkout")],
                            })),
                        }),
                        ..KeyValue::default()
                    },
                ],
                json!([{"Name": "Service", "Value": "checkout"}]),
            ),
            (
                "a data point identified by nothing",
                Vec::new(),
                Value::Null,
            ),
        ];
        for (case, attributes, expected) in rows {
            let read = read(&export(gauge("probe", "", attributes), Vec::new()));
            let datum = read
                .published
                .values()
                .next()
                .and_then(|datums| datums.first())
                .unwrap_or_else(|| panic!("case {case:?}: expected one datum"));
            let carried = datum.get("Dimensions").cloned().unwrap_or(Value::Null);
            assert_eq!(
                carried, expected,
                "case {case:?}: expected the dimensions {expected:?}, got {carried:?}"
            );
        }
    }

    /// RULE: each of the protocol's data types states its measurement in one of the two forms a
    /// `MetricDatum` does — one value, or the statistics of a population — and the unit is the
    /// enumerated name the exported UCUM code stands for.
    #[test]
    fn a_data_point_is_read_as_the_measurement_it_reports() {
        let numeric = read(&export(
            gauge("probe", "ms", Vec::new()),
            vec![pair(SERVICE_NAME_ATTRIBUTE, "checkout")],
        ));
        let datum = &numeric.published["checkout"][0];
        assert_eq!(
            (datum["Value"].clone(), datum["Unit"].clone()),
            (json!(12.5), json!("Milliseconds")),
            "case \"a gauge\": expected the value and the unit name, got {datum:?}"
        );
        let summary = Metric {
            name: "probe".to_string(),
            unit: "{Count}".to_string(),
            data: Some(Data::Summary(Summary {
                data_points: vec![SummaryDataPoint {
                    count: 4,
                    sum: 100.0,
                    quantile_values: vec![
                        ::opentelemetry_proto::tonic::metrics::v1::summary_data_point::ValueAtQuantile {
                            quantile: MIN_QUANTILE,
                            value: 10.0,
                        },
                        ::opentelemetry_proto::tonic::metrics::v1::summary_data_point::ValueAtQuantile {
                            quantile: MAX_QUANTILE,
                            value: 40.0,
                        },
                    ],
                    time_unix_nano: 1_700_000_100_000_000_000,
                    ..SummaryDataPoint::default()
                }],
            })),
            ..Metric::default()
        };
        let population = read(&export(
            summary,
            vec![pair(SERVICE_NAME_ATTRIBUTE, "checkout")],
        ));
        let datum = &population.published["checkout"][0];
        assert_eq!(
            datum["StatisticValues"],
            json!({"SampleCount": 4.0, "Sum": 100.0, "Minimum": 10.0, "Maximum": 40.0}),
            "case \"a summary\": expected the population's statistics, got {datum:?}"
        );
        assert_eq!(
            datum["Unit"],
            json!("Count"),
            "case \"a summary\": expected the unit name of its code, got {datum:?}"
        );
    }

    /// RULE: an export carrying more data points than the ingest takes in one batch is refused
    /// whole, rather than published in part.
    ///
    /// The rows are the published cap itself ("Each request is also limited to no more than 1000
    /// different metrics", `PutMetricData`) and one data point past it.
    #[test]
    fn an_export_past_what_the_ingest_takes_is_refused_whole() {
        // (case, how many data points the export carries, whether it is read)
        let rows: &[(&str, usize, bool)] = &[
            ("one data point", 1, true),
            ("the whole batch the ingest takes", MAX_DATA_POINTS, true),
            ("one data point past it", MAX_DATA_POINTS + 1, false),
        ];
        for (case, carried, readable) in rows {
            let points: Vec<NumberDataPoint> = (0..*carried)
                .map(|_| NumberDataPoint {
                    time_unix_nano: 1_700_000_100_000_000_000,
                    value: Some(number_data_point::Value::AsDouble(1.0)),
                    ..NumberDataPoint::default()
                })
                .collect();
            let metric = Metric {
                name: "probe".to_string(),
                data: Some(Data::Gauge(Gauge {
                    data_points: points,
                })),
                ..Metric::default()
            };
            let outcome = read_export(&export(metric, Vec::new()));
            assert_eq!(
                outcome.is_ok(),
                *readable,
                "case {case:?}: expected the export to be read {readable}, got {:?}",
                outcome.as_ref().err()
            );
            if let Ok(read) = outcome {
                let published: usize = read.published.values().map(Vec::len).sum();
                assert_eq!(
                    published, *carried,
                    "case {case:?}: expected {carried} datums, got {published}"
                );
            }
        }
    }

    /// RULE: this endpoint claims its own method and path, and nothing else.
    #[test]
    fn only_the_protocols_metrics_export_is_claimed() {
        // (case, method, uri, whether this endpoint serves it)
        let rows: &[(&str, &str, &str, bool)] = &[
            ("the protocol's path", "POST", "/v1/metrics", true),
            (
                "the same path in absolute form",
                "POST",
                "https://monitoring.us-east-1.amazonaws.com/v1/metrics",
                true,
            ),
            ("a query string beside it", "POST", "/v1/metrics?x=1", true),
            ("the trace export", "POST", "/v1/traces", false),
            ("a read of the same path", "GET", "/v1/metrics", false),
            ("the modelled surface", "POST", "/", false),
        ];
        for (case, method, uri, expected) in rows {
            let mut request = RtRequest::new(SdkBody::from(""));
            request.set_method(method).expect("a method of this table");
            request.set_uri(*uri).expect("a uri of this table");
            let claimed = is_export(&request);
            assert_eq!(
                claimed, *expected,
                "case {case:?}: expected is_export {expected}, got {claimed}"
            );
        }
    }

    /// RULE: a refused export answers the protocol's `google.rpc.Status`, in the encoding the
    /// export itself was sent in, carrying the canonical code of the class and its sentence.
    #[test]
    fn a_refusal_carries_the_canonical_code_and_the_sentence() {
        // (case, the status, the canonical code it maps onto)
        let rows: &[(&str, u16, i32)] = &[
            ("an authentication failure", ACCESS_DENIED_STATUS, 7),
            ("a bad request", BAD_REQUEST_STATUS, 3),
            ("an unserved ingest", UNSERVED_STATUS, 14),
        ];
        for (case, status, code) in rows {
            let answered = refused(true, *status, UNAUTHENTICATED_KEY_MESSAGE);
            assert_eq!(
                answered.status().as_u16(),
                *status,
                "case {case:?}: expected the status {status}"
            );
            let body: Value = ::serde_json::from_slice(
                answered.body().bytes().expect("the body is in memory"),
            )
            .expect("the JSON encoding of the status message");
            assert_eq!(
                body,
                json!({ "code": code, "message": UNAUTHENTICATED_KEY_MESSAGE }),
                "case {case:?}: expected the code {code} and the sentence, got {body}"
            );
            let protobuf = refused(false, *status, UNAUTHENTICATED_KEY_MESSAGE);
            let decoded = Status::decode(protobuf.body().bytes().expect("the body is in memory"))
                .expect("the protobuf encoding of the status message");
            assert_eq!(
                (decoded.code, decoded.message.as_str()),
                (*code, UNAUTHENTICATED_KEY_MESSAGE),
                "case {case:?}: expected the same status message in protobuf"
            );
        }
    }
}
