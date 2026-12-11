// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-signerdata-signerdataplane` service: how it claims requests and how it words the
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
//!   services, or routing that keys on the access-key id. EDITED HERE, because the
//!   signing name IS shared: the rule this service claims by is stated at that method
//!   and nowhere else, so nothing beside it can come to say something different.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. EDITED HERE: the key and the handler stay the generated table's, but
//!   `GetRevocationStatus` — whose `signatureTimestamp` is bound to the query string —
//!   is served through [`QueryTimestampForms`], so every form the wire names an instant
//!   in binds and a value that names none is refused the way the protocol refuses one.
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
//! # The timestamp in the query string
//!
//! `GetRevocationStatus` binds `signatureTimestamp` to the query string (`@httpQuery`,
//! `@required`, target `Timestamp`, no `@timestampFormat` —
//! `smithy_query(query="operation", operation="GetRevocationStatus")`), and that member
//! decides the operation's answer: a revocation covers only signatures made at or after
//! its effective time. A client renders an instant onto a query string in more forms than
//! the schema the framework builds admits — it reads an `@httpQuery` timestamp as a
//! `Z`-zoned RFC-3339 string only — so the operation is served through the SHARED
//! [`QueryTimestampForms`] wrapper: every form the wire names an instant in (the
//! epoch-seconds number, and RFC 3339 with the numeric zone offset as well as with `Z`)
//! binds that instant, so this operation's own rules — and the modelled constraints of
//! the request's OTHER members — are what decide the answer; and a value that names no
//! instant at all is refused in the framework's envelope, since it never becomes a
//! modelled input of this service.

use service_common::query_timestamps::QueryTimestampForms;
use service_common::quoted_refusals::QuotedRefusals;
use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

use aws_smithy_schema_server::constraints::{Violation, ViolationKind};

/// This service's endpoint prefix, as the model gives it (`data-signer`) — distinct
/// from its SigV4 signing name (`signer`), which the generated identity carries.
///
/// The value a routing key is compared against, and nothing more: WHICH requests this
/// service claims is stated once, at [`Service::can_handle`] below — the code that reads
/// this constant — so an editor has one statement of that rule to read and to change.
pub const ENDPOINT_PREFIX: &str = "data-signer";

/// The `com-amazonaws-signerdata-signerdataplane` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The operations that bind a timestamp to the query string, each the generated
    /// table's own operation wrapped in [`QueryTimestampForms`] and built from the SAME
    /// shared engine, so a wrapped operation reads the one store. Keyed by the routing key
    /// the protocol resolves, which is the key the generated table uses.
    query_timestamp_forms: OperationRoutingTable,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        // The one operation this service models, and it binds a timestamp to the query
        // string (`signatureTimestamp`), so it is the whole of this table.
        let mut query_timestamp_forms = OperationRoutingTable::new();
        query_timestamp_forms.add_operation(
            "GetRevocationStatus",
            Box::new(QueryTimestampForms::over::<
                crate::ops::get_revocation_status::GetRevocationStatus<Eng>,
            >(QuotedRefusals::new(
                crate::ops::get_revocation_status::GetRevocationStatus::new(Arc::clone(&engine)),
            ))) as Box<dyn ErasedOperation>,
        );
        Self {
            entry: crate::ServiceDefinition::new(engine),
            query_timestamp_forms,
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
        // Claim a request whose resolved routing key names THIS service's ENDPOINT,
        // which the model gives as `data-signer` while the SigV4 signing name is
        // `signer`. The router resolves that key from the SigV4 credential scope
        // first and falls back to the `Host` label, so BOTH a request signed for
        // this endpoint and one addressed at this service's own endpoint host
        // (`data-signer.<region>.amazonaws.com`) resolve to it.
        //
        // WHICH service serves a request is the whole of what this seam decides;
        // whether its CALLER may make it is decided afterwards and elsewhere. The
        // router authenticates the request it has routed against the auth schemes
        // the MODEL declares for the operation it named, through the authenticators
        // the emulator registers around it — no service inspects a signature
        // itself, and being claimed here grants a caller nothing.
        //
        // The signing name itself is SHARED with AWS Signer
        // (`services/service-com-amazonaws-signer-wallabyservice`, endpoint `signer`),
        // and it is NOT claimed here: a request signed for `signer` resolves to that
        // key whichever host it was sent to, and the control plane holds the
        // revocation records such a request is answered from
        // (`RevokeSigningProfile` / `RevokeSignature` write them), so it serves the
        // signing name's traffic whole. Claiming the shared name here as well would
        // give every `signer`-signed request two claimants and the router would answer
        // `500 AmbiguousService` for all of it.
        //
        // The claim is also narrowed to the ROUTE this service's own model binds — the
        // method and the whole URI PATH of it (`GET /revocations`) — read through the
        // SHARED `service_common::claims_modeled_http_route` off that operation's own
        // `@http` binding, so neither a method nor a path literal is written out here and
        // this seam cannot drift from the model. A request addressed at this endpoint on a
        // path no route of this model binds is claimed by nobody and reaches the router's
        // own `404 UnknownService` rather than this service: a DEEPER path under the one
        // route's first segment (`/revocations/anything`) as much as the control plane's
        // profile space, and a method that route does not publish as much as either.
        //
        // The route's QUERY bindings are deliberately NOT part of the claim. The
        // framework's route LOOKUP withholds this route from a request that left one of
        // the operation's five `@required` `@httpQuery` members out, yet such a request
        // addresses exactly the method and path this model publishes: it is a
        // GetRevocationStatus missing a required parameter, so it is claimed here and
        // refused for that member ([`Self::override_routing_error`]) rather than told that
        // this endpoint does not serve `/revocations`.
        //
        // This is the ONE statement of the rule. The claim table in this file's own
        // `tests` asks the code for it per request line, and
        // `core/router/tests/all/signer_data_plane_endpoint_claim.rs` asks it with both
        // services mounted — the only way "how many services claim this request" can be
        // asked at all.
        service_common::claims_modeled_http_route(
            parts,
            &[ENDPOINT_PREFIX],
            &[crate::ops::types::GET_REVOCATION_STATUS_INPUT_SCHEMA],
        )
    }

    /// Serve the request through the operation the generated table's own protocol names,
    /// wrapped in [`QueryTimestampForms`] so the `signatureTimestamp` this service's one
    /// operation binds to the query string is read in every form the wire names an instant
    /// in (see the module docs).
    ///
    /// This is NOT a re-route: the key is the one the generated table's own protocol
    /// resolves, and the operation it names is the one served. A request the protocol can
    /// name no operation for — this service's route declares five `@required` `@httpQuery`
    /// members, so one of them absent matches no route — resolves to `None` here exactly
    /// as it does for an unedited service, leaving [`Self::override_routing_error`] to
    /// state the refusal it earns.
    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.query_timestamp_forms.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // Two classes are reworded, both of them a member the request supplied
        // nothing for, because this service's own validator refuses an absent
        // member in a voice of its own rather than in the framework's schema-fact
        // clause ("Value null at '<member>' failed to satisfy constraint: Member
        // must not be null"):
        //
        // - a LIST member, for which that clause asserts something the wire
        //   cannot support — a query-bound list that is absent and a query-bound
        //   EMPTY list are the same request, so "null" names a constraint the
        //   request may not have violated. What is stated instead is the
        //   constraint such a member actually violated, naming it
        //   ([`missing_list_member_constraint`]). Which sentence that member
        //   earns is a fact about the MEMBER, so it is stated for it however
        //   many violations the refusal carries beside it
        //   ([`absent_list_member_refusal`]).
        // - a SINGLE-VALUE member, stated in the `Invalid <member>: …` voice this
        //   service refuses its own rules in ([`absent_member_constraint`]) — the
        //   sentence states ONE rule, so it is stated for a refusal of one such
        //   member alone.
        //
        // Every other CLAUSE keeps the framework's own wording, which is accurate
        // for it: a value present but outside a bound, with the value echoed, and
        // a single-value member that is absent, whose value really was null.
        match refusal {
            Refusal::Invalid(violations) => missing_member_refusal(violations)
                .or_else(|| absent_member_refusal(violations))
                .or_else(|| absent_list_member_refusal(violations)),
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation. This service models exactly ONE operation, and every one
        // of its five input members is `@required` + `@httpQuery`, so the REST
        // router's required-binding check rejects the only route it has whenever one
        // of those query parameters is absent — and the protocol default would then
        // answer 501 `NotImplemented`, claiming nobody implemented the operation when
        // what actually happened is that the request left a required parameter out.
        //
        // A `GET /revocations` that failed to route is therefore a GetRevocationStatus
        // missing required query parameters, and the service states it the way it
        // states any other refusal of the model's own rules: 400 `ValidationException`
        // naming each absent member. Anything else (another path, another method)
        // keeps the framework's protocol-correct default.
        let missing = missing_required_query_parameters(req)?;
        let violations: Vec<Violation> = missing
            .into_iter()
            .map(|member| Violation {
                path: member.to_string(),
                kind: ViolationKind::MissingRequiredMember,
                value: None,
                sensitive: false,
            })
            .collect();
        // Rendered through the generated entry, so this refusal lands in the same
        // envelope as one the boundary validator raises for a value that was
        // present but out of bounds — and through `refusal_response` with this
        // service's own wording (`override_refusal`), so a required member the
        // ROUTER found absent and one the VALIDATOR found absent are stated
        // identically.
        let chosen = self.override_refusal(&Refusal::Invalid(violations.clone()));
        Some(self.entry.refusal_response(
            aws_smithy_schema_server::ProtocolError::Invalid(violations),
            chosen,
            req,
        ))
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

/// The error code every refusal of a request's own values carries: the modelled
/// shape that is this service's 400
/// (`smithy_query(query="operation",operation="GetRevocationStatus")` lists
/// `ValidationException` @httpError 400).
const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// Whether the input member `member_name` names is a LIST, read off the generated
/// input schema so the model stays the one source of which members are lists.
fn is_list_member(member_name: &str) -> bool {
    crate::ops::types::GET_REVOCATION_STATUS_INPUT_SCHEMA
        .members()
        .iter()
        .any(|member| {
            member.http_query().map(|query| query.value()) == Some(member_name)
                && matches!(member.shape_type(), aws_smithy_schema::ShapeType::List)
        })
}

/// The two sentences this endpoint states for an input member a request supplied
/// nothing for, re-exported from the ONE home AWS Signer's wording has: this
/// endpoint and the control plane
/// (`services/service-com-amazonaws-signer-wallabyservice`) are two views of the
/// same API, so a sentence written out in each could come to differ between them.
///
/// Every refusal of such a member on this endpoint's wire is stated from this
/// file: a required query parameter the request left out matches no route, so the
/// refusal is built here ([`Service::override_routing_error`]) and worded here
/// ([`Service::override_refusal`]) before any handler runs — and a parameter the
/// request DID supply binds at least one element, which the model's own `@length`
/// on an entry judges. No handler restates either sentence.
pub use service_common::signer_input_refusals::{
    absent_member_constraint, missing_list_member_constraint,
};

/// Whether `violation` reports a required LIST member the request supplied nothing
/// for — the one class whose clause this service's own wording replaces, because an
/// absent query-bound list and an empty one are the same request.
///
/// The ONE statement of that rule: every path below that words such a refusal asks
/// this function — [`missing_member_refusal`] for that member alone,
/// [`absent_member_refusal`] to tell the single-value class apart from it, and
/// [`absent_list_member_refusal`] for its clause beside other violations — so no two
/// of them can come to classify a violation differently.
fn absent_list_member(violation: &Violation) -> bool {
    violation.kind == ViolationKind::MissingRequiredMember && is_list_member(&violation.path)
}

/// How this service states a refusal whose ONE violation is a required LIST member
/// the request supplied nothing for: that member's own sentence alone, naming it and
/// the constraint it actually violated.
///
/// `None` for every other refusal, which is then offered to
/// [`absent_member_refusal`], then to [`absent_list_member_refusal`], and failing
/// those keeps the framework's own wording: a value present but outside a declared
/// bound is already described accurately, with the offending value echoed. A refusal
/// carrying SEVERAL violations is [`absent_list_member_refusal`]'s whether they are all
/// such members or not, so this crate never spells an envelope or a separator of its
/// own for one: there is exactly one home for stating several clauses together.
fn missing_member_refusal(violations: &[Violation]) -> Option<Refused> {
    let [violation] = violations else {
        return None;
    };
    if !absent_list_member(violation) {
        return None;
    }
    Some(Refused {
        code: VALIDATION_EXCEPTION_CODE.to_string(),
        message: missing_list_member_constraint(&violation.path),
    })
}

/// How this service states a refusal of ONE required single-value member the
/// request supplied nothing for.
///
/// `None` for anything else — a LIST member, which is the class
/// [`absent_list_member`] names and which earns its own sentence
/// ([`missing_member_refusal`] for that member alone, [`absent_list_member_refusal`]
/// beside other violations) — a
/// value that was PRESENT and outside a bound, and a request that left SEVERAL
/// members out: the sentence states ONE rule, so a refusal carrying more than
/// one violation keeps the framework's enumerating envelope rather than reading
/// as though only one rule applied — with the LIST member's clause inside that
/// envelope still its own ([`absent_list_member_refusal`]).
fn absent_member_refusal(violations: &[Violation]) -> Option<Refused> {
    let [violation] = violations else {
        return None;
    };
    if violation.kind != ViolationKind::MissingRequiredMember || absent_list_member(violation) {
        return None;
    }
    Some(Refused {
        code: VALIDATION_EXCEPTION_CODE.to_string(),
        message: absent_member_constraint(&violation.path),
    })
}

/// How this service states a refusal that reports the query-bound LIST member as
/// absent ALONGSIDE another violation: that member's own sentence, and the
/// framework's own clause for every other violation, in the framework's
/// enumerating envelope.
///
/// A request can leave that member out together with any other required query
/// parameter — [`Service::override_routing_error`] builds one violation per
/// parameter the request did not supply — and absence is the same bytes on the
/// query string whatever else the request did, so the clause asserting the
/// member's value was null is not stated for it in that refusal either.
///
/// `None` for a refusal that reports no such member, which keeps the framework's
/// own wording whole.
///
/// The clause of every OTHER violation is the framework's own
/// ([`Violation::message`]), asked of the violation rather than rebuilt here, and the
/// envelope is the framework's too — read back out of its own rendering by
/// [`service_common::validation_message::envelope_over`], so neither the count word nor
/// the separator is spelled in this crate.
fn absent_list_member_refusal(violations: &[Violation]) -> Option<Refused> {
    if !violations.iter().any(absent_list_member) {
        return None;
    }
    let clauses: Vec<String> = violations
        .iter()
        .map(|violation| {
            if absent_list_member(violation) {
                missing_list_member_constraint(&violation.path)
            } else {
                violation.message()
            }
        })
        .collect();
    Some(Refused {
        code: VALIDATION_EXCEPTION_CODE.to_string(),
        message: service_common::validation_message::envelope_over(&clauses)?,
    })
}

/// The wire names of `GetRevocationStatus`'s `@httpQuery`-bound input members, read off
/// the generated input schema rather than written out here, so the model stays the one
/// source of the names.
///
/// Every one of them is also `@required`
/// (`smithy_query(query="operation",operation="GetRevocationStatus")` shows all five
/// input members as `required` + `httpQuery`), which is exactly the set the REST
/// router's generated required-binding table holds for this route — so a name here
/// missing from a request is a name the router refused to match the route for.
///
/// `@required` itself cannot be read back at runtime, which is why the filter is on the
/// query binding alone: `aws-smithy-schema` exposes no `required` accessor, and codegen
/// does not carry the trait on a member's generic `TraitMap` either — it CONSUMES
/// `@required` at generation time, to decide whether the Rust field is `Option<T>` and
/// to build `Route::with_required` (`vendor/smithy-macros/src/lib.rs`). The model fact
/// above is therefore enforced by test rather than by the type system: the
/// `a_missing_required_query_parameter_is_a_validation_error` suite asserts a 400 for
/// each of the five members omitted on its own, and a 200 for the complete request.
fn required_query_parameters() -> impl Iterator<Item = &'static str> {
    crate::ops::types::GET_REVOCATION_STATUS_INPUT_SCHEMA
        .members()
        .iter()
        .filter_map(|member| member.http_query().map(|query| query.value()))
}

/// The required query parameters `req` leaves out, when `req` targets this service's
/// one route and leaves any out; `None` when it targets another route, or carries them
/// all (in which case it failed to route for some other reason and the framework's
/// default wording stands).
///
/// A parameter counts as present when its NAME is on the query string, whatever value
/// it carries, and the name is compared as the request spells it. That is precisely the
/// test the router's own required-binding check applies — it reads raw `key[=value]`
/// pairs (`parse_query_pairs`) and asks whether the name occurs
/// (`required_binding_score`, `vendor/smithy-schema-server/src/rest_xml.rs`), with no
/// percent-decoding of names on the routing path — so the two cannot disagree about
/// which parameters a request supplied. A present-but-invalid value is not this
/// function's business: the route then matches and the boundary validator refuses the
/// value itself.
fn missing_required_query_parameters(
    req: &aws_smithy_runtime_api::http::Request,
) -> Option<Vec<&'static str>> {
    // WHICH route `req` targets is asked of the MODEL, through the same shared reader of
    // this operation's `@http` binding that the claim is stated with
    // ([`Service::can_handle`]) — so the request this service CLAIMED on its one route is
    // exactly the request this function words a refusal for, and no method and no path
    // literal is written out in this crate.
    if !service_common::addresses_modeled_http_route(
        req,
        crate::ops::types::GET_REVOCATION_STATUS_INPUT_SCHEMA,
    ) {
        return None;
    }
    // Parsed with `http::Uri` rather than by hand, so an absolute-form URI, an
    // origin-form one, and the userinfo/port/fragment variants all yield the same query
    // the router reads. A URI that does not parse carries no parameter to report.
    let uri: http::Uri = req.uri().parse().ok()?;
    let query = uri.query().unwrap_or_default();
    let supplied: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| pair.split_once('=').map_or(pair, |(name, _)| name))
        .collect();
    let missing: Vec<&'static str> = required_query_parameters()
        .filter(|required| !supplied.contains(required))
        .collect();
    (!missing.is_empty()).then_some(missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The region every request below is addressed to and signed for.
    const REGION: &str = "us-east-1";

    /// The SigV4 signing name both AWS Signer models carry, which is the CONTROL plane's
    /// endpoint prefix: a key this service does not claim.
    const SIGNING_NAME: &str = "signer";

    /// A complete query string for the one route: a value for each of the five `@required`
    /// `@httpQuery` members, so a row carrying it differs from a routable request in its
    /// request LINE alone.
    fn complete_query() -> String {
        let arn = engine::emulator_arn("signer", REGION, "/signing-profiles/Claim_Probe/v1");
        let job = engine::emulator_arn("signer", REGION, "/signing-jobs/claim-probe");
        format!(
            "?signatureTimestamp=2023-11-14T22:13:20Z&platformId=Notation-OCI-SHA384-ECDSA\
             &profileVersionArn={arn}&jobArn={job}&certificateHashes={}",
            "ab".repeat(96)
        )
    }

    /// One request's parts: its method, its path and query, and the service its SigV4
    /// credential scope names (`None` for an anonymous request, whose `Host` label resolves
    /// the routing key). Every request is addressed at THIS endpoint's host, so an
    /// anonymous one resolves to this service's key.
    fn parts_of(
        method: &str,
        path_and_query: &str,
        signed_for: Option<&str>,
    ) -> http::request::Parts {
        let host = format!("{ENDPOINT_PREFIX}.{REGION}.amazonaws.com");
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path_and_query}"))
            .header("host", &host);
        if let Some(signing_name) = signed_for {
            builder = builder.header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=host, Signature=not-verified"
                ),
            );
        }
        builder
            .body(())
            .expect("a well-formed request")
            .into_parts()
            .0
    }

    /// This service over its own engine, as the router builds it.
    fn service() -> EmulatedService<engine::InMemoryEngine> {
        EmulatedService::new(Arc::new(engine::InMemoryEngine::new()))
    }

    /// RULE: this endpoint claims a request only when its resolved routing key names this
    /// endpoint AND the request's method and whole URI path are the route this service's
    /// own model binds — never a path that merely shares the route's first segment.
    ///
    /// The rows vary what that rule generalises over: the path's DEPTH under the route's
    /// first segment, the path's spelling (trailing and doubled separators, the root), a
    /// first segment the model does not publish, the METHOD, and which signal resolves the
    /// routing key (a credential scope naming this endpoint, the shared signing name, a
    /// service neither Signer endpoint is, and the `Host` label of an anonymous request).
    #[test]
    fn only_the_route_this_model_binds_is_claimed() {
        let service = service();
        let query = complete_query();
        let modelled = format!("/revocations{query}");
        let deeper_with_query = format!("/revocations/anything{query}");

        // (case, method, path and query, the service the credential scope names, claimed)
        let rows: Vec<(&str, &str, &str, Option<&str>, bool)> = vec![
            (
                "the modelled route, signed for this endpoint",
                "GET",
                modelled.as_str(),
                Some(ENDPOINT_PREFIX),
                true,
            ),
            (
                "the modelled route, anonymous at this endpoint's host",
                "GET",
                modelled.as_str(),
                None,
                true,
            ),
            (
                // The route's QUERY bindings are no part of the claim: the framework
                // withholds the route, and this endpoint still owns the path.
                "the modelled route with no query string at all",
                "GET",
                "/revocations",
                Some(ENDPOINT_PREFIX),
                true,
            ),
            (
                "the modelled route missing one required parameter",
                "GET",
                "/revocations?platformId=Notation-OCI-SHA384-ECDSA",
                Some(ENDPOINT_PREFIX),
                true,
            ),
            (
                // The router trims leading and trailing separators and splits the rest
                // into segments, so these spell the one route.
                "the modelled route with a trailing separator",
                "GET",
                "/revocations/",
                Some(ENDPOINT_PREFIX),
                true,
            ),
            (
                "the modelled route with doubled separators",
                "GET",
                "//revocations//",
                Some(ENDPOINT_PREFIX),
                true,
            ),
            (
                // A DEEPER path: the route's first segment, and no route of this model.
                "a path one segment deeper than the route",
                "GET",
                "/revocations/anything",
                Some(ENDPOINT_PREFIX),
                false,
            ),
            (
                "a deeper path repeating the route's own segment",
                "GET",
                "/revocations/revocations",
                Some(ENDPOINT_PREFIX),
                false,
            ),
            (
                "a deeper path carrying the route's own query string",
                "GET",
                deeper_with_query.as_str(),
                Some(ENDPOINT_PREFIX),
                false,
            ),
            (
                "a path two segments deeper than the route",
                "GET",
                "/revocations/anything/else",
                None,
                false,
            ),
            (
                "a first segment this model does not publish",
                "GET",
                "/signing-profiles/Claim_Probe",
                Some(ENDPOINT_PREFIX),
                false,
            ),
            ("the root path", "GET", "/", Some(ENDPOINT_PREFIX), false),
            (
                // The method is half of a route: the model binds this path to GET alone.
                "the modelled path on POST",
                "POST",
                modelled.as_str(),
                Some(ENDPOINT_PREFIX),
                false,
            ),
            (
                "the modelled path on PUT",
                "PUT",
                modelled.as_str(),
                Some(ENDPOINT_PREFIX),
                false,
            ),
            (
                "the modelled path on DELETE",
                "DELETE",
                modelled.as_str(),
                Some(ENDPOINT_PREFIX),
                false,
            ),
            (
                // The shared signing name's traffic belongs to the control plane, which
                // holds the revocation records, whichever host it is addressed to.
                "the modelled route signed for the shared signing name",
                "GET",
                modelled.as_str(),
                Some(SIGNING_NAME),
                false,
            ),
            (
                "the modelled route signed for a service neither endpoint is",
                "GET",
                modelled.as_str(),
                Some("s3"),
                false,
            ),
        ];

        for (case, method, path_and_query, signed_for, expected) in rows {
            let parts = parts_of(method, path_and_query, signed_for);
            let claimed = service.can_handle(&parts);
            assert_eq!(
                claimed, expected,
                "case {case:?} ({method} {path_and_query}, signed for {signed_for:?}): \
                 expected claimed={expected}, got {claimed}"
            );
        }
    }

    /// And the refusal this service words for a request that reached it but routed nowhere
    /// is offered for exactly the request lines the claim above covers: the one route's
    /// method and path, whatever its query string, and no other request line — so a
    /// claimed request is never answered "nobody implemented this" and an unclaimed one is
    /// never worded here.
    #[test]
    fn the_absent_parameter_refusal_covers_the_same_route_as_the_claim() {
        let query = complete_query();

        // (case, method, path and query, the parameters the refusal must name)
        let rows: Vec<(&str, &str, String, Option<Vec<&str>>)> = vec![
            (
                "the route with nothing on its query string",
                "GET",
                "/revocations".to_string(),
                Some(vec![
                    "signatureTimestamp",
                    "platformId",
                    "profileVersionArn",
                    "jobArn",
                    "certificateHashes",
                ]),
            ),
            (
                "the route missing one required parameter",
                "GET",
                "/revocations?platformId=Notation-OCI-SHA384-ECDSA".to_string(),
                Some(vec![
                    "signatureTimestamp",
                    "profileVersionArn",
                    "jobArn",
                    "certificateHashes",
                ]),
            ),
            (
                "the route carrying every required parameter",
                "GET",
                format!("/revocations{query}"),
                None,
            ),
            (
                "a path one segment deeper than the route",
                "GET",
                format!("/revocations/anything{query}"),
                None,
            ),
            (
                "a first segment this model does not publish",
                "GET",
                "/signing-profiles/Claim_Probe".to_string(),
                None,
            ),
            ("the root path", "GET", "/".to_string(), None),
            (
                "the modelled path on a method the route does not bind",
                "POST",
                "/revocations".to_string(),
                None,
            ),
        ];

        for (case, method, path_and_query, expected) in rows {
            let mut request = aws_smithy_runtime_api::http::Request::new(
                aws_smithy_types::body::SdkBody::empty(),
            );
            request
                .set_method(method)
                .expect("a method the runtime API accepts");
            request
                .set_uri(format!("https://{ENDPOINT_PREFIX}.{REGION}.amazonaws.com{path_and_query}").as_str())
                .expect("a URI the runtime API accepts");
            let missing = missing_required_query_parameters(&request);
            let reported = missing.map(|names| {
                let mut names: Vec<&str> = names;
                names.sort_unstable();
                names
            });
            let wanted = expected.map(|mut names| {
                names.sort_unstable();
                names
            });
            assert_eq!(
                reported, wanted,
                "case {case:?} ({method} {path_and_query}): expected the refusal to name \
                 {wanted:?}, got {reported:?}"
            );
        }
    }
}
