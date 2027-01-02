// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves — served and REFUSED alike — is a
//! management event of `acm-pca.amazonaws.com`, recorded in the account's event history where
//! CloudTrail's `LookupEvents` reads it.
//!
//! Every control-plane API call of an account is a management event, read-only calls included,
//! which makes the recording a property of SERVING a call and not of any one operation — so it
//! is not written per handler: an operation that records its own call records the same facts as
//! its neighbour, and an operation nobody remembered to edit records nothing at all. The shared
//! wrapper ([`service_common::audited_operation`]) is handed the deserialized input before the
//! handler runs, the handler's own `Result` after, and the rendered response last; this module
//! is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was signed for and the account it was served for;
//! * the session a call's temporary credential belongs to, so a call made with a role session is
//!   attributed to that session and to the role that issued it;
//! * the private CA the call acted on ([`PrivateCaAudit::resources_answered`]), so a lookup by
//!   `ResourceName` over a CA's ARN reports the calls made on it;
//! * how this control plane classifies a refusal for CloudTrail
//!   ([`AuditedService::recorded_refusal`]), and which refusals it decides AHEAD of the handler
//!   ([`AuditedService::stopped_before_dispatch`]);
//! * which operations REPORT state and which CHANGE it ([`records_read_only`]), the one fact a
//!   record cannot read off a request — and one this model declares no `@readonly` trait for
//!   anywhere (`smithy_query(query="operation", operation=…)` reports none), so it is stated
//!   from each operation's own documented semantics.
//!
//! The table below is the one this service's definition ROUTES from
//! ([`service_common::audited_operation::AuditedDefinition`]), so every request that reaches a
//! modelled operation of this service is served by a path that records it, in either wire form
//! the model declares.
//!
//! A refused call is recorded as fully as a served one, under the class its own control plane
//! hands CloudTrail and with the sentence the caller was answered with as its `errorMessage`.
//! The one thing WHERE the refusal was decided changes is the parameters: a call this service's
//! permission check stopped was never dispatched, so its record states that a principal asked
//! for an action it may not perform and nothing the refused request held. Every other refusal —
//! a CA that is not there, a CA in the wrong state, a malformed certification request — was
//! answered by a dispatched call, so its record carries what that call was dispatched with.
//!
//! What no record of this service carries is the certificate MATERIAL a call submitted
//! ([`records_submitted_material`]): the request of an issuance and of an import is a document a
//! caller handed this API to act on, and event history states that the call was made rather than
//! holding a copy of it.
//!
//! Two classes of answer are deliberately NOT event history here, both for the shared wrapper's
//! own reason — event history is the record of the calls an account's APIs actually SERVED:
//!
//! * a call this emulator has not implemented, which answers 501 and reached no handler;
//! * a request refused before any handler ran — a body that does not deserialize, a member
//!   outside a modelled constraint — which reached no operation to be dispatched with its
//!   parameters.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller can
//! grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and by age
//! (the 90-day window `LookupEvents` serves) — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedRefusal, AuditedService, AuditedTable, CallKind};
use service_common::management_events::{
    recorded_member_name, AuditedResource, ManagementEventLog, RecordedSession, ServedApiCall,
};
use service_common::on_behalf_of_calls::{management_event_log, session_audit_directory};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable,
    PreDispatchProtocol, Service,
};

/// The `eventSource` every record of this service carries: the value the model itself states
/// for it (`smithy_query(query="service_info")` reports
/// `awsService.cloudTrailEventSource: acm-pca.amazonaws.com`, this service's endpoint prefix in
/// CloudTrail's `<prefix>.amazonaws.com` form).
pub const EVENT_SOURCE: &str = "acm-pca.amazonaws.com";

/// The `errorCode` a record of a call this service's PERMISSION CHECK refused carries.
///
/// Such a call is reported under the code the denial itself carries — the one AWS answers an
/// unauthorized caller of any service under — rather than under the name of the exception shape
/// the caller was answered with ([`crate::scaffolded::ACCESS_DENIED_CODE`]): what the record
/// states is that a principal asked for an action it may not perform, which is not a fault of
/// this API. A failure a HANDLER of this service answered keeps that shape's own name, whatever
/// its status, because such a call WAS dispatched.
pub const RECORDED_ACCESS_DENIED_CODE: &str = "AccessDenied";

/// The type name an event's `Resources` names a private CA by: the CloudFormation-style
/// `AWS::<cloudFormationName>::<resource>` form CloudTrail reports there, with this service's own
/// `awsService.cloudFormationName` (`smithy_query(query="service_info")` reports `ACMPCA`) and the
/// resource this service's ARNs name under their own type
/// ([`crate::state::CERTIFICATE_AUTHORITY_RESOURCE`]).
const CERTIFICATE_AUTHORITY_RESOURCE_TYPE: &str = "AWS::ACMPCA::CertificateAuthority";

/// The envelope a pre-dispatch failure of one of this service's operations renders in when
/// nothing about the request says otherwise: the first wire form the model declares is
/// `awsJson1_1` (`smithy_query(query="service_info")` reports `awsJson1_1` and `rpcv2Cbor`),
/// whose errors carry the fault shape in the body's `__type` rather than in a header.
///
/// It is not the envelope a row of the table below actually renders such a failure in: this
/// model declares TWO wire forms, so each row drives the framework's sequence with the envelope
/// of the form the REQUEST named ([`InTheFormAddressed`]), exactly as the generated
/// per-operation shim does.
pub(super) const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.1",
    // The awsJson families convey the error type in the body's `__type`, not in a header.
    errortype_header: false,
};

/// Whether the record of a call to `operation` reports it as having only REPORTED state — the
/// event's `readOnly`, which a lookup can filter on.
///
/// The operations that READ a private CA, its certificates, its certification request, its audit
/// reports, its tags, its permissions, its policy and its replicas, and change none of them.
/// Every other operation of this surface creates, imports, issues, revokes, restores, tags,
/// updates or deletes something the account then holds, which is a change
/// (`smithy_query(query="digest")` carries each operation's own documentation).
///
/// `CreateCertificateAuthorityAuditReport` is NOT one of them: it "creates an audit report"
/// (its own docs) — a report deposited in the caller's bucket under an id the call hands back —
/// so it is recorded as the change it makes rather than as a read of what the account holds.
pub(super) fn records_read_only(operation: &str) -> bool {
    matches!(
        operation,
        "DescribeCertificateAuthority"
            | "DescribeCertificateAuthorityAuditReport"
            | "GetCertificate"
            | "GetCertificateAuthorityCertificate"
            | "GetCertificateAuthorityCsr"
            | "GetPolicy"
            | "ListCertificateAuthorities"
            | "ListCertificateAuthorityAssociations"
            | "ListCertificateAuthorityReplicas"
            | "ListPermissions"
            | "ListTags"
    )
}

/// The kind the shared table serves one operation as: what [`records_read_only`] makes of it.
pub(super) fn call_kind(operation: &str) -> CallKind {
    if records_read_only(operation) {
        CallKind::Reporting
    } else {
        CallKind::Mutating
    }
}

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
#[derive(Debug)]
pub struct PrivateCaAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> PrivateCaAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    ///
    /// The SHARED reading ([`service_common::on_behalf_of_calls::management_event_log`]), so a
    /// call recorded here lands in the very log CloudTrail's own reader holds.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        management_event_log(&*self.engine)
    }

    /// The private CA ARN `member` names in `document`, or `None` when the document carries no
    /// such member or carries one that names no private CA of this service.
    ///
    /// The membership test is this service's own reading of an ARN
    /// ([`crate::state::parse_certificate_authority_arn`]): one member of this surface
    /// (`ResourceArn`) addresses the CA a policy is attached to, and a certificate ARN names no
    /// resource an event's `Resources` reports under the CA's type name.
    fn named_authority<'a>(
        document: Option<&'a serde_json::Value>,
        member: &str,
    ) -> Option<&'a str> {
        document
            .and_then(|document| document.get(member))
            .and_then(serde_json::Value::as_str)
            .filter(|arn| crate::state::parse_certificate_authority_arn(arn).is_some())
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for PrivateCaAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by definition, so
            // it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // What this API's own records hold of the call, which is everything the shared wrapper
        // built EXCEPT the document a call that submits certificate material carried
        // ([`without_submitted_material`]).
        let call = without_submitted_material(call);
        // The record, and the event the account's CloudTrail fans out for it while a trail of
        // the Region is logging calls of its kind; publishing it is the wrapper's. The guard is
        // BOUND rather than used as a temporary: a local is released before the handle it
        // borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(
            call,
            ::std::time::SystemTime::now(),
            answered_as.to_string(),
        )
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of this
        // service reads it: a private CA lives in the Region its ARN names, so a record belongs
        // to the Region its call was signed for.
        crate::state::request_region(&ctx.parts().headers)
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    fn resources_answered(
        &self,
        operation: &str,
        request_parameters: &serde_json::Value,
        response_elements: Option<&serde_json::Value>,
        region: &str,
    ) -> Vec<AuditedResource> {
        // The private CA the call acted on, which is what a client auditing a CA's
        // administration looks a record up by. The MEMBER names it, so which operation served
        // the call does not enter into it: every operation of this service that addresses one CA
        // carries its ARN in `CertificateAuthorityArn`, and the policy operations carry it in
        // `ResourceArn`.
        //
        // A call that MINTS a CA carries no ARN in its request, because this service hands the
        // ARN out: for those the record names what the call ANSWERED, which is the same CA under
        // the same ARN. Nothing else is read off the answer — a reporting call's answer is the
        // resource's own data, and a refused call answered none.
        let _ = (operation, region);
        let member = recorded_member_name("CertificateAuthorityArn");
        let addressed = Self::named_authority(Some(request_parameters), &member)
            .or_else(|| {
                Self::named_authority(
                    Some(request_parameters),
                    &recorded_member_name("ResourceArn"),
                )
            })
            .or_else(|| Self::named_authority(response_elements, &member));
        addressed
            .map(|arn| vec![AuditedResource::new(CERTIFICATE_AUTHORITY_RESOURCE_TYPE, arn)])
            .unwrap_or_default()
    }

    fn sensitive_members(&self) -> &'static [&'static str] {
        // This model declares no `@sensitive` member at all, so no value a request or a response
        // of this service carries is one its records withhold.
        &[]
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is recorded as
        // that session — and as the role that issued it: the shared store the minting service
        // wrote it to.
        session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }

    fn recorded_refusal(&self, refusal: AuditedRefusal<'_>) -> (String, String) {
        // A call this service's PERMISSION CHECK refused is classified as the denial it is
        // ([`RECORDED_ACCESS_DENIED_CODE`]); every other refusal's CLASS is propagated unchanged
        // — this control plane hands CloudTrail the fault shape it answered, as almost every
        // service does. The SENTENCE is the one the caller read, either way.
        let code = match refusal.error_code {
            crate::scaffolded::ACCESS_DENIED_CODE => RECORDED_ACCESS_DENIED_CODE,
            stated => stated,
        };
        (code.to_string(), refusal.error_message.to_string())
    }

    fn stopped_before_dispatch(
        &self,
        operation: &str,
        shape_name: &str,
        http_status: u16,
    ) -> bool {
        // The ONE refusal this service decides BEFORE the operation acts on the request: every
        // handler judges the caller against the resource the request names as the first thing it
        // does, before the store is read or written
        // ([`crate::state::authorization::authorize`]), and answers the common
        // `AccessDeniedException` for it. So such a call was never dispatched, and its record
        // carries no `requestParameters`: what it states is that a principal asked for an action
        // it may not perform, not what the refused request held. No handler of this service
        // raises that shape for anything else — this model declares no access error at all
        // (`smithy_query(query="digest")`) — so the shape name alone decides it, and a refusal
        // of any OTHER shape, whatever its status, is a dispatched call whose record carries
        // what it was dispatched with.
        let _ = (operation, http_status);
        shape_name == crate::scaffolded::ACCESS_DENIED_CODE
    }
}

/// `call` as this API's records hold it: without the document a call that SUBMITS certificate
/// material carried ([`records_submitted_material`]).
///
/// Only the PARAMETERS go: the record still states that the call was made, by whom, in which
/// Region, how it ended and which private CA it was about — the resource a reader auditing one CA
/// follows a record by, which this API resolves from the call itself rather than from the
/// document the record withholds.
fn without_submitted_material(mut call: ServedApiCall) -> ServedApiCall {
    if records_submitted_material(&call.event_name) {
        call.request_parameters = serde_json::Value::Null;
    }
    call
}

/// Whether a call to `operation` SUBMITS certificate material, which is the class of call this
/// API records without the parameters it carried.
///
/// The material a caller submits — the certification request an issuance asks a CA to sign, and
/// the certificate and chain an import presents — is the whole substance of such a request, so a
/// record of one states that the call was made and leaves the submitted document out of the
/// account's event history altogether, rather than holding a copy of every certificate and
/// certification request that passed through the API.
///
/// The class is read off the MODEL rather than listed by hand: these are exactly the operations
/// whose input declares a blob member (`smithy_query(query="operation",
/// operation="IssueCertificate,ImportCertificateAuthorityCertificate")` reports `Csr`,
/// `Certificate` and `CertificateChain` as `type: blob`; no other input of this model declares
/// one), and a blob of this surface is certificate material. Every other call's record carries
/// the parameters it was dispatched with — the CA's ARN among them, which is what a reader
/// auditing one private CA follows.
pub(super) fn records_submitted_material(operation: &str) -> bool {
    matches!(
        operation,
        "ImportCertificateAuthorityCertificate" | "IssueCertificate"
    )
}

/// One audited operation, served in the WIRE FORM the request addressed it in, and refused by
/// the layer that READS a request before the sequence that serves it runs.
///
/// A row of an audited table drives the framework's own deserialize -> validate -> handle ->
/// serialize sequence itself, and that sequence takes the envelope its framework-level failures
/// render in as a value. One fixed envelope is right for a service with one wire form; this
/// model declares two (`awsJson1_1` and `rpcv2Cbor`), so a row that rendered every pre-dispatch
/// refusal in the first form's envelope would answer a call made in the other under the wrong
/// media type. This wrapper takes the envelope off the definition the request is being served
/// through — the same reading the generated per-operation shim makes — so recording a call cannot
/// change the form its answer is stated in.
///
/// It is also where a request the READING layer cannot turn into this operation's input is
/// refused ([`super::cbor_protocol_refusal`]): that question is asked of the body against the
/// operation's own input schema, which is what this wrapper holds for every operation of this
/// service at once. Such a request reached no handler and was never dispatched, so it leaves no
/// record, exactly as the module docs above state for a request refused before any handler ran.
///
/// Nothing else about the call changes: the audited operation INSIDE is what the sequence calls,
/// so the record is still built from that operation's own input and outcome, and nothing is
/// awaited after the sequence returns (the record the handler held is taken by the layer outside
/// this one).
pub struct InTheFormAddressed<O> {
    operation: O,
}

impl<O> InTheFormAddressed<O> {
    /// Serve `operation` in the form each request addresses it in.
    pub const fn new(operation: O) -> Self {
        Self { operation }
    }
}

impl<O: Operation + ErasedOperation> ErasedOperation for InTheFormAddressed<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r ::aws_smithy_runtime_api::http::Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, ::aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            if let Some(refusal) = super::cbor_protocol_refusal::unreadable_request(
                req,
                <O as Operation>::INPUT_SCHEMA,
            ) {
                return refusal;
            }
            let envelope = svc.definition().wire_protocol(req).envelope();
            smithy_server_runtime::run_operation_http(&self.operation, svc, req, ctx, envelope)
                .await
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapped operation's modelled schemes: wrapping must not change which credentials
        // sign a call.
        self.operation.auth_schemes()
    }
}

/// Serve one `crate::ops::<module>::<Operation>` per line audited, as the call kind this
/// service's own semantics make it ([`call_kind`]), and in the wire form each request addresses
/// it in ([`InTheFormAddressed`]).
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                call_kind(
                    <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ),
                |audited, _envelope| InTheFormAddressed::new(audited),
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and served
/// behind the audit recorder — the table this service's definition routes from.
///
/// EVERY one is here — the 29 operations `smithy_query(query="digest")` lists — so an operation
/// is auditable because this service serves it and not because someone remembered to add it; the
/// ones this emulator has not implemented answer 501 and the wrapper records nothing for them,
/// so such an operation becomes auditable the moment it serves a call. The table is what the
/// service's definition routes from, so a key missing from it would be a request this service
/// could no longer serve at all.
pub(super) fn audited_table<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let recorder = Arc::new(PrivateCaAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, JSON_ENVELOPE);
    audited!(
        table, engine,
        batch_create_certificate_authority_replica::BatchCreateCertificateAuthorityReplica,
        create_certificate_authority::CreateCertificateAuthority,
        create_certificate_authority_association::CreateCertificateAuthorityAssociation,
        create_certificate_authority_audit_report::CreateCertificateAuthorityAuditReport,
        create_certificate_authority_replica::CreateCertificateAuthorityReplica,
        create_permission::CreatePermission,
        delete_certificate_authority::DeleteCertificateAuthority,
        delete_certificate_authority_association::DeleteCertificateAuthorityAssociation,
        delete_permission::DeletePermission,
        delete_policy::DeletePolicy,
        describe_certificate_authority::DescribeCertificateAuthority,
        describe_certificate_authority_audit_report::DescribeCertificateAuthorityAuditReport,
        get_certificate::GetCertificate,
        get_certificate_authority_certificate::GetCertificateAuthorityCertificate,
        get_certificate_authority_csr::GetCertificateAuthorityCsr,
        get_policy::GetPolicy,
        import_certificate_authority_certificate::ImportCertificateAuthorityCertificate,
        issue_certificate::IssueCertificate,
        list_certificate_authorities::ListCertificateAuthorities,
        list_certificate_authority_associations::ListCertificateAuthorityAssociations,
        list_certificate_authority_replicas::ListCertificateAuthorityReplicas,
        list_permissions::ListPermissions,
        list_tags::ListTags,
        put_policy::PutPolicy,
        restore_certificate_authority::RestoreCertificateAuthority,
        revoke_certificate::RevokeCertificate,
        tag_certificate_authority::TagCertificateAuthority,
        untag_certificate_authority::UntagCertificateAuthority,
        update_certificate_authority::UpdateCertificateAuthority,
    );
    table.finish()
}

#[cfg(test)]
mod tests {
    //! The three things about the table above a wire test cannot see: that it holds EVERY
    //! modelled operation of this service, that the read/write kind each row is served under
    //! follows the operation's own semantics, and that the calls recorded without their
    //! parameters are exactly the ones the MODEL says submit certificate material.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather than
    /// embedded: no non-test build needs it.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-acmpca-acmprivateca.json"
    );

    /// The model as it ships beside this crate.
    fn model() -> serde_json::Value {
        let text = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        serde_json::from_str(&text).expect("the model that generated this crate is JSON")
    }

    /// Every operation shape name the model declares.
    fn modelled_operations() -> Vec<String> {
        model()["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes")
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.split('#').nth(1).map(ToString::to_string))
            .collect()
    }

    /// RULE: every modelled operation of this service is served through the audited table, so no
    /// request this service can serve is served by a path that records nothing.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an operation added
    /// to the model and not to the table above fails here instead of being served unrecorded —
    /// or, since this table is the one the definition routes from, not served at all.
    #[test]
    fn every_modelled_operation_is_served_audited() {
        let operations = modelled_operations();
        assert!(
            !operations.is_empty(),
            "case setup: the model must declare operations, got none"
        );
        let table = audited_table(&Arc::new(::engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                table.get(&operation).is_some(),
                "case {operation:?}: every modelled operation must be served through the audited \
                 table"
            );
        }
    }

    /// RULE: the read/write kind a record reports is the operation's own semantics — an operation
    /// that only reads what the account holds is recorded as a report, and every operation that
    /// creates, changes or removes something is recorded as a change.
    #[test]
    fn the_recorded_kind_follows_the_operations_semantics() {
        // (case, the operation, whether its record reports it as read-only)
        let rows: &[(&str, &str, bool)] = &[
            ("a describe", "DescribeCertificateAuthority", true),
            ("a listing", "ListCertificateAuthorities", true),
            ("a tag read", "ListTags", true),
            ("a policy read", "GetPolicy", true),
            ("an issued-certificate read", "GetCertificate", true),
            ("a create", "CreateCertificateAuthority", false),
            ("an issuance", "IssueCertificate", false),
            ("a revocation", "RevokeCertificate", false),
            ("a tag write", "TagCertificateAuthority", false),
            ("an audit report", "CreateCertificateAuthorityAuditReport", false),
            ("an update", "UpdateCertificateAuthority", false),
            ("a delete", "DeleteCertificateAuthority", false),
        ];
        for &(case, operation, read_only) in rows {
            assert_eq!(
                records_read_only(operation),
                read_only,
                "case {case:?} ({operation}): expected readOnly {read_only}, got {:?}",
                call_kind(operation)
            );
        }
    }

    /// Whether the input shape of `operation` declares a member targeting a blob — the
    /// certificate material a caller submits to this API.
    ///
    /// Resolved through the model's own shapes: the operation's `input` target, that shape's
    /// members, and the TYPE each member targets.
    fn submits_a_blob(model: &serde_json::Value, operation: &str) -> bool {
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let Some((_, declared)) = shapes
            .iter()
            .find(|(id, shape)| shape["type"] == "operation" && id.ends_with(&format!("#{operation}")))
        else {
            panic!("case {operation:?}: the model must declare the operation");
        };
        let input = declared["input"]["target"]
            .as_str()
            .expect("an operation declares an input target");
        shapes
            .get(input)
            .and_then(|shape| shape["members"].as_object())
            .is_some_and(|members| {
                members.values().any(|member| {
                    member["target"]
                        .as_str()
                        .and_then(|target| shapes.get(target))
                        .is_some_and(|target| target["type"] == "blob")
                })
            })
    }

    /// RULE: the calls this API records WITHOUT their parameters are exactly the ones that submit
    /// certificate material — the operations whose input the model gives a blob member.
    ///
    /// Read off the model for EVERY operation rather than against a second hand list, so an
    /// operation that gains such a member, or loses one, fails here instead of recording a copy of
    /// what a caller submitted — or withholding parameters a reader needs.
    #[test]
    fn only_a_call_that_submits_material_is_recorded_without_its_parameters() {
        let model = model();
        let operations = modelled_operations();
        assert!(
            !operations.is_empty(),
            "case setup: the model must declare operations, got none"
        );
        let mut submitting = 0_usize;
        for operation in operations {
            let submits = submits_a_blob(&model, &operation);
            submitting += usize::from(submits);
            assert_eq!(
                records_submitted_material(&operation),
                submits,
                "case {operation:?}: a call is recorded without its parameters exactly when its \
                 input declares a blob member (declares one: {submits})"
            );
        }
        assert!(
            submitting >= 2,
            "case setup: the model must declare blob-carrying inputs, got {submitting}"
        );
    }
}
