// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves is recorded as a CloudTrail management
//! event of `cassandra.amazonaws.com` in the account's event history, where `LookupEvents`
//! reads it — and, while a trail of the Region is logging management events, published onto the
//! account's default event bus as `AWS API Call via CloudTrail` with the source
//! `aws.cassandra`, carrying that very record as the event's `detail`.
//!
//! Every control-plane API call of an account is a management event, which makes the recording
//! a property of SERVING a call and not of any one operation — so it is not written per
//! handler: an operation that records its own call records the same facts as its neighbour, and
//! an operation nobody remembered to edit records nothing at all. The shared wrapper
//! ([`service_common::audited_operation`]) is handed the deserialized input before the handler
//! runs, the handler's own `Result` after and the rendered response last, and this module is
//! only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]), from which the published event's `source` is
//!   derived ([`service_common::api_call_events::event_source_of`]);
//! * the Region the call was signed for and the account it was served for;
//! * the session a call's temporary credential belongs to, so a call made with a role session
//!   is attributed to that session and to the role that issued it;
//! * what its `requestParameters` are: this API's control plane performs each schema change by
//!   running one CQL statement, and its records report that statement BESIDE the members the
//!   call was dispatched with ([`super::recorded_cql`]);
//! * the `eventName` it records a call under, which is the CQL statement the control plane ran
//!   for it rather than the operation that submitted it ([`super::recorded_cql`]);
//! * the `errorCode` a record of a REFUSED call carries, which is the Cassandra error class
//!   that statement failed with rather than the name of the exception shape its caller was
//!   answered with ([`super::recorded_cql::recorded_error_code`]);
//! * the RESOURCE a record names, by the ARN this API reports for it
//!   ([`super::audited_resources`]);
//! * that its records report nothing a call ANSWERED (see [`KeyspacesAudit::recorded_answer`]);
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read off
//!   a request, so it is stated per operation in [`audited_table_in`], which is also where a
//!   READ is served so that the `SELECT` it ran reaches the trails that log data events
//!   ([`super::data_events`]).
//!
//! Every request this service serves reaches that table, because it is the routing table this
//! service's definition answers with
//! ([`service_common::audited_operation::AuditedDefinition`]) — and a request that arrived over
//! this service's second wire protocol is served from the table built for that protocol's
//! envelope (`super::EmulatedService::override_operation`), so no request can be served by a
//! path that records nothing.
//!
//! Two kinds of answer are NOT records, both for the shared wrapper's own reason — event
//! history is the record of the calls an account's APIs actually SERVED:
//!
//! * a call the scaffold refused as not implemented (answered 501), which reached no handler;
//! * a request refused before any handler ran — a body that does not deserialize, a member
//!   outside a modelled constraint — which is answered without the typed call a record is built
//!   from ever happening.
//!
//! An Amazon Keyspaces DATA plane statement (the CQL a client runs over this service's
//! Cassandra endpoint, `crate::state::cql_plane`) names no modelled operation of this API and
//! is not served through this table, so nothing is recorded in event history for one.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and by
//! the age window `LookupEvents` serves — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries: Amazon Keyspaces's endpoint prefix
/// in CloudTrail's `<prefix>.amazonaws.com` form.
///
/// The model's own answer and not a name assembled here — `smithy_query(query="service_info")`
/// reports `cassandra` as this service's endpoint prefix and signing name — and so the
/// `aws.cassandra` the default event bus publishes its calls under. The sibling streams API
/// records its own calls under the same source, because a stream is a property of a Keyspaces
/// table.
pub const EVENT_SOURCE: &str = "cassandra.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: NONE. This model declares no `@sensitive` member at all, so nothing a
/// request carries is withheld from its record.
pub const SENSITIVE_MEMBERS: &[&str] = &[];

/// The name of the exception shape this service answers a caller it has no permission for with
/// (`crate::ops::types::AccessDeniedException`), as the recorder is handed it.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// The `errorCode` a record of a call this service's PERMISSION CHECK refused carries.
///
/// Such a call is reported under the code a denial itself carries — the one AWS answers an
/// unauthorized caller of any service under — rather than under the Cassandra error class a
/// failed statement carries ([`super::recorded_cql::recorded_error_code`]): a principal asking
/// for an action it may not perform is refused at this API's door, so no statement of the
/// control plane ran for it to have failed.
pub const RECORDED_ACCESS_DENIED_CODE: &str = "AccessDenied";

/// The envelope a pre-dispatch failure of one of this service's operations renders in over its
/// JSON wire: `awsJson1_0` (`smithy_query(query="digest")` reports it first of the two
/// protocols this service binds), whose errors carry the fault shape in the body's `__type`
/// rather than in a header.
pub const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.0",
    // The awsJson families convey the error type in the body's `__type`, not in a header.
    errortype_header: false,
};

/// The envelope a pre-dispatch failure renders in over this service's second wire protocol,
/// `rpcv2Cbor` (the other protocol `smithy_query(query="digest")` reports).
pub const CBOR_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::RpcV2Cbor;

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct KeyspacesAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> KeyspacesAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    ///
    /// The SHARED reading ([`service_common::on_behalf_of_calls::management_event_log`]), so a
    /// call recorded here lands in the very log CloudTrail's own reader holds.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for KeyspacesAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        // A read of what the account holds was answered by RUNNING a statement over this
        // service's own catalog, and that statement is a data event of the catalog table it read
        // — held here for the layer that delivers it, so the two records of one call carry the
        // same caller, Region, account and request id ([`super::data_events`]). A call that ran
        // no such statement holds nothing.
        super::data_events::hold_select_of(&call);
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by definition, so
            // it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail of
        // the Region is logging calls of its kind; publishing it is the wrapper's. The guard is
        // BOUND rather than used as a temporary: a local is released before the handle it
        // borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(call, ::std::time::SystemTime::now(), answered_as.to_string())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn event_name(&self, operation: &'static str) -> String {
        // The statement the call RAN rather than the operation that submitted it — the one
        // spelling this Cassandra-compatible control plane's records use
        // ([`super::recorded_cql::recorded_event_name`]).
        super::recorded_cql::recorded_event_name(operation).to_string()
    }

    fn event_name_of(
        &self,
        operation: &'static str,
        request_parameters: &serde_json::Value,
    ) -> String {
        // The same statement, for a call the operation DID reach: which `ALTER` a tag change
        // ran is the addressed resource's fact rather than the operation's, and the resource
        // is the one the request named
        // ([`super::recorded_cql::recorded_event_name_of`]).
        super::recorded_cql::recorded_event_name_of(operation, request_parameters).to_string()
    }

    fn recorded_refusal(
        &self,
        refusal: ::service_common::audited_operation::AuditedRefusal<'_>,
    ) -> (String, String) {
        // A call this service's PERMISSION CHECK refused is classified as the denial it is
        // ([`RECORDED_ACCESS_DENIED_CODE`]), the code AWS records an unauthorized caller of any
        // service under. A refused STATEMENT is classified as the CQL failure it is: this
        // control plane performs each change as a Cassandra statement, and its records report a
        // failed one under that protocol's own error class rather than under the name of the
        // exception shape the caller was answered with
        // ([`super::recorded_cql::recorded_error_code`], which leaves a call that ran no
        // statement under that shape's name). The SENTENCE is the caller's own either way.
        let code = match refusal.error_code {
            ACCESS_DENIED_EXCEPTION => RECORDED_ACCESS_DENIED_CODE,
            stated => super::recorded_cql::recorded_error_code(refusal.operation, stated),
        };
        (code.to_string(), refusal.error_message.to_string())
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of this
        // service reads it: a keyspace, a table and a type are one account's in one Region, so
        // a record belongs to the Region its call was signed for.
        crate::state::request_region(ctx)
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    fn resources(
        &self,
        operation: &str,
        request_parameters: &serde_json::Value,
        region: &str,
    ) -> Vec<::service_common::management_events::AuditedResource> {
        // The resource the call acted on, named by the ARN this API reports for it
        // ([`super::audited_resources`]) — which is what joins the record to the thing the call
        // changed. Read off the document the record carries, so a call that addressed a
        // collection, or that named no resource at all, names none.
        super::audited_resources::audited_resources(operation, request_parameters, region)
    }

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_parameters(
        &self,
        operation: &str,
        rendered: serde_json::Value,
        _ctx: &OperationContext<'_>,
    ) -> serde_json::Value {
        // A Cassandra-compatible control plane performs each schema change by RUNNING a CQL
        // statement, and its records report that statement beside the members the call was
        // dispatched with ([`super::recorded_cql`]) — so a consumer can read both what the
        // caller submitted and what the control plane ran. A call that addresses its resource
        // by ARN states the identifiers that statement named instead
        // ([`super::recorded_cql::addressed_identifiers`]), so one `keyspaceName` member names
        // the keyspace of every call of this control plane whichever form the request took. A
        // call that neither runs a statement nor resolves an identifier keeps the rendered
        // document alone, as every other service's record does; the `SELECT` a READ runs is
        // reported on the data event of the catalog table it read ([`super::data_events`])
        // rather than on this record.
        let statement = super::recorded_cql::statement_for(operation, &rendered);
        let identifiers = super::recorded_cql::addressed_identifiers(operation, &rendered);
        if statement.is_none() && identifiers.is_empty() {
            return rendered;
        }
        let mut reported = rendered;
        let stated: Vec<(String, serde_json::Value)> = statement
            .map(|statement| {
                (
                    super::recorded_cql::RAW_QUERY_MEMBER.to_string(),
                    serde_json::Value::String(statement),
                )
            })
            .into_iter()
            .chain(identifiers.into_iter().map(|(member, value)| {
                (
                    ::service_common::management_events::recorded_member_name(member).to_string(),
                    serde_json::Value::String(value),
                )
            }))
            .collect();
        match reported.as_object_mut() {
            Some(members) => {
                for (member, value) in stated {
                    members.insert(member, value);
                }
                reported
            }
            // An input that rendered to no document at all carries what is stated here alone:
            // there are no members to add it to.
            None => serde_json::Value::Object(stated.into_iter().collect()),
        }
    }

    fn recorded_answer(
        &self,
        answer: ::service_common::audited_operation::RecordedAnswer<'_>,
    ) -> Option<serde_json::Value> {
        // NOTHING. A record of this service reports the statement the call ran and the outcome
        // it had, and carries no `responseElements` for any call — the identifier a create
        // answers with is the ARN of the resource its statement names, so such a record states
        // nothing a reader cannot already read off the statement.
        let _ = answer;
        None
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is recorded
        // as that session — and as the role that issued it: the shared store the minting
        // service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }
}

/// The kind of call one row of [`audited_table_in`] states: `reports` for an operation that
/// only REPORTS state, `mutates` for one that CHANGES what the account holds — which is the
/// event's `readOnly`, and what a lookup can filter on.
macro_rules! call_kind {
    (reports) => {
        CallKind::Reporting
    };
    (mutates) => {
        CallKind::Mutating
    };
}

/// Serve one operation of this service audited, as a call of the stated kind.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                call_kind!($kind),
            );
        )*
    }};
}

/// Serve one READ of this service: audited as a management call exactly as every row above,
/// with the `SELECT` it ran over this service's catalog DELIVERED to the trails whose selectors
/// admit it ([`super::data_events`]).
macro_rules! audited_read {
    (
        $table:expr, $engine:expr, $delivery:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_also_delivering_data_events(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                CallKind::Reporting,
                $delivery,
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and served
/// behind the audit recorder, rendering a pre-dispatch failure in `envelope`.
///
/// EVERY one is here — the 19 operations `smithy_query(query="digest")` lists, one file per
/// operation in `src/ops/` — because the recording is the SERVICE's and not one operation's;
/// the table is what this service's definition routes from, so a key missing from it would be a
/// request this service could no longer serve at all.
///
/// The kind per row is the operation's own documented semantics, this model marking no
/// operation `@readonly`: `reports` for the `Get*` and `List*` readers, which "return" what the
/// account holds and change none of it, and `mutates` for every operation that creates,
/// deletes, updates, restores, tags or untags something the account then holds.
///
/// One API, two wire protocols: this service answers the same operations as `awsJson1_0` and as
/// `rpcv2Cbor`, and a request the framework refuses BEFORE a handler runs is rendered from the
/// envelope the operation was filed with. So the table is built once per protocol, from the
/// same operations and the same recorder — a call is audited identically whichever protocol it
/// arrived in, and only the envelope its pre-dispatch failures render in differs.
pub fn audited_table_in<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    envelope: PreDispatchProtocol<'static>,
) -> OperationRoutingTable {
    let recorder = Arc::new(KeyspacesAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, envelope);
    audited!(
        table, engine,
        create_keyspace::CreateKeyspace => mutates,
        create_table::CreateTable => mutates,
        create_type::CreateType => mutates,
        delete_keyspace::DeleteKeyspace => mutates,
        delete_table::DeleteTable => mutates,
        delete_type::DeleteType => mutates,
        restore_table::RestoreTable => mutates,
        tag_resource::TagResource => mutates,
        untag_resource::UntagResource => mutates,
        update_keyspace::UpdateKeyspace => mutates,
        update_table::UpdateTable => mutates,
    );
    // The operations that REPORT what the account holds. Each one is the same management event
    // every row above is — a control-plane call of the account, recorded in event history — and
    // each was answered by running a `SELECT` over this service's own published catalog, which is
    // a DATA event of the catalog table it read: delivered into the bucket of every trail whose
    // advanced event selectors admit it, and into no event history
    // ([`super::data_events`]).
    let data_events = Arc::new(super::data_events::KeyspacesDataEvents::new(Arc::clone(
        engine,
    )));
    audited_read!(
        table, engine, &data_events,
        get_keyspace::GetKeyspace,
        get_table::GetTable,
        get_table_auto_scaling_settings::GetTableAutoScalingSettings,
        get_type::GetType,
        list_keyspaces::ListKeyspaces,
        list_tables::ListTables,
        list_tags_for_resource::ListTagsForResource,
        list_types::ListTypes,
    );
    table.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::{json, Value};
    use service_common::api_call_events::event_source_of;
    use service_common::management_events::{ManagementEvent, ManagementEventLog};
    use smithy_server_runtime::MultiServiceRouter;

    use super::super::audited_resources::{KEYSPACE_RESOURCE_TYPE, TABLE_RESOURCE_TYPE};

    /// The Region every call below is signed for, and so the Region its record belongs to.
    const REGION: &str = "us-west-2";

    /// The `source` the account's CloudTrail publishes this service's management events under
    /// on the default event bus, spelled here independently of the crate under test.
    const BUS_SOURCE: &str = "aws.cassandra";

    /// A SigV4 credential scope naming this service's signing name, so the calls below are
    /// served exactly as a signed client's are. The router under test runs with authentication
    /// off, as the emulator does unless started with it on, so nothing here is verified — only
    /// the scope is read.
    fn authorization() -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/cassandra/aws4_request, \
             SignedHeaders=host;x-amz-target, Signature=not-verified"
        )
    }

    /// The emulator under test: one shared engine, this service mounted on the production
    /// router.
    fn emulator() -> (Arc<::engine::InMemoryEngine>, MultiServiceRouter) {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        (engine, router)
    }

    /// What one dispatched request answered.
    struct Answer {
        status: u16,
        body: Value,
    }

    /// One awsJson1_0 call, as a client addresses this service, and the id the response named
    /// the request by — the id the record of that call must carry.
    async fn call(router: &MultiServiceRouter, target: &str, body: &Value) -> (Answer, String) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("cassandra.{REGION}.amazonaws.com"))
            .header("authorization", authorization())
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("KeyspacesService.{target}"))
            .body(::bytes::Bytes::from(body.to_string()))
            .expect("the test request must build");
        let (parts, body) = router.dispatch(request).await.into_parts();
        let request_id = parts
            .headers
            .get("x-amzn-requestid")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
            .unwrap_or_default();
        (
            Answer {
                status: parts.status.as_u16(),
                body: serde_json::from_slice(&body).unwrap_or(Value::Null),
            },
            request_id,
        )
    }

    /// Every record in the account's shared event history, as the CloudTrail event document a
    /// lookup reports — and the document the fan-out publishes as the event's `detail`.
    fn event_history(engine: &::engine::InMemoryEngine) -> Vec<Value> {
        let log = engine.state::<ManagementEventLog>();
        let held = log.lock();
        held.iter()
            .map(ManagementEvent::to_cloudtrail_event_json)
            .collect()
    }

    /// One call under test and what its record must carry.
    struct Audited {
        case: &'static str,
        target: &'static str,
        /// The `eventName` the record must carry: the CQL statement the call ran, and the
        /// operation's own name for a call that runs none.
        event_name: &'static str,
        body: Value,
        status: u16,
        /// The event's `readOnly`: the operation's own property, whatever the call answered.
        read_only: bool,
        /// The document the record's `requestParameters` must be, in full.
        parameters: Value,
        /// The `errorCode` the record must carry, and `None` for a call that was served.
        error_code: Option<&'static str>,
        /// The `(type, ARN)` pairs the record's `resources` must name, in full.
        resources: Vec<(&'static str, String)>,
    }

    /// RULE: every control-plane call this service serves — served and refused alike — is a
    /// management event of `cassandra.amazonaws.com` in the account's event history, carrying
    /// the operation's name, the Region and the account the call was served for, the
    /// operation's own `readOnly`, the members the call was dispatched with together with the
    /// CQL statement a schema change ran, the resource it acted on, the id the caller was
    /// answered under, and, for a refusal, the Cassandra class of the statement that failed.
    /// That record is the `detail` of the event the account's CloudTrail publishes on the
    /// default bus, under the source derived from its `eventSource`.
    ///
    /// The rows span what the rule generalises over: a create, a read of one resource, a
    /// listing that names none, a change, a delete, a tag, each class of CQL statement, the two
    /// outcomes a call can have, and the two kinds of call — one that only REPORTS what the
    /// account holds and one that CHANGES it.
    #[tokio::test]
    async fn every_control_plane_call_is_recorded_as_a_management_event() {
        let (engine, router) = emulator();
        let keyspace_arn = crate::state::keyspace_arn(REGION, "audited");
        let table_arn = crate::state::table_arn(REGION, "audited", "orders");
        let keyspace_resource = vec![(KEYSPACE_RESOURCE_TYPE, keyspace_arn.clone())];
        let table_resource = vec![(TABLE_RESOURCE_TYPE, table_arn.clone())];

        let rows = vec![
            Audited {
                case: "a keyspace created with tags",
                target: "CreateKeyspace",
                event_name: "CreateKeyspace",
                body: json!({
                    "keyspaceName": "audited",
                    "tags": [{"key": "env", "value": "prod"}],
                }),
                status: 200,
                read_only: false,
                parameters: json!({
                    "keyspaceName": "audited",
                    "tags": [{"key": "env", "value": "prod"}],
                    "rawquery": "CREATE KEYSPACE \"audited\" WITH REPLICATION = \
                                 {'class': 'SingleRegionStrategy'} AND TAGS = {'env':'prod'}",
                }),
                error_code: None,
                resources: keyspace_resource.clone(),
            },
            Audited {
                case: "a create of a keyspace the account already holds, which was refused",
                target: "CreateKeyspace",
                event_name: "CreateKeyspace",
                body: json!({"keyspaceName": "audited"}),
                status: 400,
                read_only: false,
                parameters: json!({
                    "keyspaceName": "audited",
                    "rawquery": "CREATE KEYSPACE \"audited\" WITH REPLICATION = \
                                 {'class': 'SingleRegionStrategy'}",
                }),
                // A create that found the name taken is Cassandra's existence clash.
                error_code: Some("ALREADY_EXISTS"),
                resources: keyspace_resource.clone(),
            },
            Audited {
                case: "a table created in it",
                target: "CreateTable",
                event_name: "CreateTable",
                body: json!({
                    "keyspaceName": "audited",
                    "tableName": "orders",
                    "schemaDefinition": {
                        "allColumns": [
                            {"name": "id", "type": "text"},
                            {"name": "total", "type": "int"},
                        ],
                        "partitionKeys": [{"name": "id"}],
                    },
                }),
                status: 200,
                read_only: false,
                parameters: json!({
                    "keyspaceName": "audited",
                    "tableName": "orders",
                    "schemaDefinition": {
                        "allColumns": [
                            {"name": "id", "type": "text"},
                            {"name": "total", "type": "int"},
                        ],
                        "partitionKeys": [{"name": "id"}],
                    },
                    "rawquery": "CREATE TABLE \"audited\".\"orders\"(\"id\" text, \
                                 \"total\" int, PRIMARY KEY(\"id\"))",
                }),
                error_code: None,
                resources: table_resource.clone(),
            },
            Audited {
                case: "a read of the keyspace, which runs no statement",
                target: "GetKeyspace",
                event_name: "GetKeyspace",
                body: json!({"keyspaceName": "audited"}),
                status: 200,
                read_only: true,
                parameters: json!({"keyspaceName": "audited"}),
                error_code: None,
                resources: keyspace_resource.clone(),
            },
            Audited {
                case: "a read of a keyspace the account does not hold",
                target: "GetKeyspace",
                event_name: "GetKeyspace",
                body: json!({"keyspaceName": "never_created"}),
                status: 400,
                read_only: true,
                parameters: json!({"keyspaceName": "never_created"}),
                // A READ ran no statement, so its refusal keeps the fault shape's own name.
                error_code: Some("ResourceNotFoundException"),
                resources: vec![(
                    KEYSPACE_RESOURCE_TYPE,
                    crate::state::keyspace_arn(REGION, "never_created"),
                )],
            },
            Audited {
                case: "a listing that names no resource at all",
                target: "ListKeyspaces",
                event_name: "ListKeyspaces",
                body: json!({}),
                status: 200,
                read_only: true,
                parameters: json!({}),
                error_code: None,
                resources: Vec::new(),
            },
            Audited {
                case: "a tag attached to a keyspace addressed by its ARN",
                target: "TagResource",
                // The `ALTER` of the resource the ARN named, which for a keyspace ARN is the
                // keyspace's own.
                event_name: "AlterKeyspace",
                body: json!({
                    "resourceArn": keyspace_arn,
                    "tags": [{"key": "team", "value": "a"}],
                }),
                status: 200,
                read_only: false,
                parameters: json!({
                    "resourceArn": keyspace_arn,
                    "keyspaceName": "audited",
                    "tags": [{"key": "team", "value": "a"}],
                    // Resolved from the ARN: the keyspace the `ALTER` this call was recorded
                    // as named, which is what a consumer filters every record of this control
                    // plane by.
                    "keyspaceName": "audited",
                }),
                error_code: None,
                resources: keyspace_resource.clone(),
            },
        ];

        // The rows that address the table the create made, which take it as it is once the
        // create has settled.
        let settled = vec![
            Audited {
                case: "a column added to the table",
                target: "UpdateTable",
                event_name: "AlterTable",
                body: json!({
                    "keyspaceName": "audited",
                    "tableName": "orders",
                    "addColumns": [{"name": "shipped", "type": "boolean"}],
                }),
                status: 200,
                read_only: false,
                parameters: json!({
                    "keyspaceName": "audited",
                    "tableName": "orders",
                    "addColumns": [{"name": "shipped", "type": "boolean"}],
                    "rawquery": "ALTER TABLE \"audited\".\"orders\" ADD \
                                 (\"shipped\" boolean)",
                }),
                error_code: None,
                resources: table_resource.clone(),
            },
            Audited {
                case: "a tag attached to the TABLE by its ARN, which alters that table",
                target: "TagResource",
                event_name: "AlterTable",
                body: json!({
                    "resourceArn": table_arn,
                    "tags": [{"key": "team", "value": "b"}],
                }),
                status: 200,
                read_only: false,
                parameters: json!({
                    "resourceArn": table_arn,
                    "tags": [{"key": "team", "value": "b"}],
                    // Resolved from the ARN: the resource the `ALTER` named.
                    "keyspaceName": "audited",
                    "tableName": "orders",
                }),
                error_code: None,
                resources: table_resource.clone(),
            },
            Audited {
                case: "a table dropped",
                target: "DeleteTable",
                event_name: "DropTable",
                body: json!({"keyspaceName": "audited", "tableName": "orders"}),
                status: 200,
                read_only: false,
                parameters: json!({
                    "keyspaceName": "audited",
                    "tableName": "orders",
                    "rawquery": "DROP TABLE \"audited\".\"orders\"",
                }),
                error_code: None,
                resources: table_resource.clone(),
            },
        ];

        for row in &rows {
            audited_record(&engine, &router, row).await;
        }

        // The two rows below address the table the create made, and a table is ALTERED or
        // DROPPED only once the clock has settled the change it owes — so each waits on that
        // condition rather than on a span of time.
        for row in &settled {
            wait_until_active(&router, "audited", "orders").await;
            audited_record(&engine, &router, row).await;
        }
    }

    /// Poll the table until the create the clock owes it has settled, or a deadline far beyond
    /// that span has passed: a loaded host takes more turns of this loop, never a different
    /// answer.
    async fn wait_until_active(router: &MultiServiceRouter, keyspace: &str, table: &str) {
        let deadline = ::std::time::Instant::now() + ::std::time::Duration::from_secs(60);
        loop {
            let (answer, _) = call(
                router,
                "GetTable",
                &json!({"keyspaceName": keyspace, "tableName": table}),
            )
            .await;
            if answer.body["status"] == json!(crate::state::TABLE_STATUS_ACTIVE) {
                return;
            }
            assert!(
                ::std::time::Instant::now() < deadline,
                "the table must settle into ACTIVE, last read {}",
                answer.body
            );
            ::tokio::time::sleep(::std::time::Duration::from_millis(50)).await;
        }
    }

    /// Drive one row, assert the caller's own answer, and hold the ONE record the call appended
    /// to the account's log to everything the rule says it carries.
    async fn audited_record(
        engine: &::engine::InMemoryEngine,
        router: &MultiServiceRouter,
        row: &Audited,
    ) {
        {
            let before = event_history(engine).len();
            let (answer, request_id) = call(router, row.target, &row.body).await;
            assert_eq!(
                answer.status, row.status,
                "case {:?}: expected HTTP {}, got {} with body {}",
                row.case, row.status, answer.status, answer.body
            );
            let history = event_history(engine);
            assert_eq!(
                history.len(),
                before + 1,
                "case {:?}: expected the call to append exactly one management event, got {} \
                 new record(s)",
                row.case,
                history.len() - before
            );
            let record = history.last().expect("the record just appended");
            for (member, expected) in [
                ("eventSource", json!(EVENT_SOURCE)),
                ("eventName", json!(row.event_name)),
                ("awsRegion", json!(REGION)),
                ("recipientAccountId", json!(::engine::emulator_account_id())),
                ("readOnly", json!(row.read_only)),
                ("eventCategory", json!("Management")),
                ("eventType", json!("AwsApiCall")),
                ("managementEvent", json!(true)),
                ("requestID", json!(request_id)),
                ("requestParameters", row.parameters.clone()),
            ] {
                assert_eq!(
                    record[member], expected,
                    "case {:?}: expected {member} {expected}, got {record}",
                    row.case
                );
            }
            assert_eq!(
                event_source_of(EVENT_SOURCE),
                BUS_SOURCE,
                "case {:?}: expected the published source {BUS_SOURCE}, got {}",
                row.case,
                event_source_of(EVENT_SOURCE)
            );
            let answered = record.get("responseElements").unwrap_or(&Value::Null);
            assert!(
                answered.is_null(),
                "case {:?}: expected no responseElements, got {record}",
                row.case
            );
            let code = record.get("errorCode").unwrap_or(&Value::Null);
            match row.error_code {
                Some(expected) => assert_eq!(
                    code,
                    &json!(expected),
                    "case {:?}: expected errorCode {expected:?}, got {record}",
                    row.case
                ),
                None => assert!(
                    code.is_null(),
                    "case {:?}: expected no errorCode on a served call, got {record}",
                    row.case
                ),
            }
            let named: Vec<(String, String)> = record
                .get("resources")
                .and_then(Value::as_array)
                .map(|resources| {
                    resources
                        .iter()
                        .map(|resource| {
                            (
                                resource["type"].as_str().unwrap_or_default().to_string(),
                                resource["ARN"].as_str().unwrap_or_default().to_string(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let expected: Vec<(String, String)> = row
                .resources
                .iter()
                .map(|(resource_type, arn)| ((*resource_type).to_string(), arn.clone()))
                .collect();
            assert_eq!(
                named, expected,
                "case {:?}: expected the record to name {expected:?}, got {record}",
                row.case
            );
        }
    }

    /// RULE: a user-defined type's calls are recorded under the UDT statements this control
    /// plane runs for them — `CreateUdt` for the create and `DropUdt` for the drop — and each
    /// names the keyspace this API reports for a type.
    ///
    /// Driven end to end, because the names a consumer looks events up by are the ones the
    /// served call writes: the create is made and then the drop, each once the resource it
    /// addresses has settled.
    #[tokio::test]
    async fn a_types_calls_are_recorded_under_their_udt_statements() {
        let (engine, router) = emulator();
        let keyspace_arn = crate::state::keyspace_arn(REGION, "udt_audited");
        let (created, _) = call(
            &router,
            "CreateKeyspace",
            &json!({"keyspaceName": "udt_audited"}),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "setup: the keyspace must be created, got {} with {}",
            created.status, created.body
        );

        for row in [
            Audited {
                case: "a type created",
                target: "CreateType",
                event_name: "CreateUdt",
                body: json!({
                    "keyspaceName": "udt_audited",
                    "typeName": "address",
                    "fieldDefinitions": [{"name": "street", "type": "text"}],
                }),
                status: 200,
                read_only: false,
                parameters: json!({
                    "keyspaceName": "udt_audited",
                    "typeName": "address",
                    "fieldDefinitions": [{"name": "street", "type": "text"}],
                    "rawquery": "CREATE TYPE \"udt_audited\".address(\"street\" text)",
                }),
                error_code: None,
                resources: vec![(KEYSPACE_RESOURCE_TYPE, keyspace_arn.clone())],
            },
            Audited {
                case: "the same type dropped",
                target: "DeleteType",
                event_name: "DropUdt",
                body: json!({"keyspaceName": "udt_audited", "typeName": "address"}),
                status: 200,
                read_only: false,
                parameters: json!({
                    "keyspaceName": "udt_audited",
                    "typeName": "address",
                    "rawquery": "DROP TYPE \"udt_audited\".address",
                }),
                error_code: None,
                resources: vec![(KEYSPACE_RESOURCE_TYPE, keyspace_arn.clone())],
            },
        ] {
            if row.target == "DeleteType" {
                wait_until_type_is_active(&router, "udt_audited", "address").await;
            }
            audited_record(&engine, &router, &row).await;
        }
    }

    /// Poll the type until the create the clock owes it has settled, or a deadline far beyond
    /// that span has passed: a loaded host takes more turns of this loop, never a different
    /// answer.
    async fn wait_until_type_is_active(
        router: &MultiServiceRouter,
        keyspace: &str,
        type_name: &str,
    ) {
        let deadline = ::std::time::Instant::now() + ::std::time::Duration::from_secs(60);
        loop {
            let (answer, _) = call(
                router,
                "GetType",
                &json!({"keyspaceName": keyspace, "typeName": type_name}),
            )
            .await;
            if answer.body["status"] == json!(crate::state::TYPE_STATUS_ACTIVE) {
                return;
            }
            assert!(
                ::std::time::Instant::now() < deadline,
                "the type must settle into ACTIVE, last read {}",
                answer.body
            );
            ::tokio::time::sleep(::std::time::Duration::from_millis(50)).await;
        }
    }

    /// RULE: a refused call records the very sentence the caller was answered with, so a reader
    /// of event history and the client that made the call see one failure.
    #[tokio::test]
    async fn a_refused_call_records_the_sentence_the_caller_was_answered_with() {
        let (engine, router) = emulator();
        let (answer, _) = call(
            &router,
            "GetKeyspace",
            &json!({"keyspaceName": "never_created"}),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "setup: the read must be refused, got {} with {}",
            answer.status, answer.body
        );
        let record = event_history(&engine)
            .pop()
            .expect("the refused call appended a record");
        assert_eq!(
            record["errorMessage"],
            answer.body["message"],
            "expected the record to carry the caller's own sentence, got {record}"
        );
    }
}
