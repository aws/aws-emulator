// SPDX-License-Identifier: CC0-1.0

//! This control plane's AUDIT leg: every call it serves — answered and REFUSED alike — is a
//! management event of `databrew.amazonaws.com`, recorded in the account's shared
//! management-event log, which is the one store CloudTrail's `LookupEvents` reports and the
//! one each LOGGING trail of the call's Region is delivered a log file from.
//!
//! Every control-plane API call of an account is a management event — event history holds the
//! management calls of every service whether or not a trail exists, read-only calls included —
//! which makes the recording a property of SERVING a call and not of any one operation. So it
//! is not written per handler: an operation that records its own call records the same facts
//! as its neighbour, and an operation nobody remembered to edit records nothing at all. The
//! shared wrapper ([`service_common::audited_operation`]) is handed the deserialized input
//! before the handler runs, the handler's own `Result` after, and the rendered response last;
//! this module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]), which the model itself states
//!   (`smithy_query(query="service_info")` -> `awsService.cloudTrailEventSource`);
//! * the Region the call was signed for and the account it was served for;
//! * the NAME each member of a recorded document carries
//!   ([`DataBrewAudit::recorded_document_form`]) — this API's own, the one its JSON wire
//!   puts on the request;
//! * the request members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]);
//! * the session a call's temporary credential belongs to, so a call made with a role session
//!   is attributed to that session and to the role that issued it; and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, so it is stated per operation in [`audited_table`].
//!
//! Every request this service claims for a modelled operation reaches that table: it is the
//! table `Service::override_operation` resolves every modelled operation from, so no modelled
//! request can be served by a path that records nothing. Each row keeps the layer this service
//! already served every operation behind — the one that quotes the value half of a constraint
//! clause in full ([`super::quoted_values`]) — with the audited call INSIDE it, so a record
//! reports the operation's own input and outcome whatever the wire did with the response.
//!
//! A call this emulator has not implemented answers 501 and is NOT recorded: the wrapper drops
//! it, because event history is the record of the calls an account's APIs actually served.
//! Neither is a request refused before any handler ran — a body that does not deserialize, a
//! member outside a modelled constraint — which is answered without the typed call a record is
//! built from ever happening.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and by
//! age, the window `LookupEvents` serves — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{
    ManagementEventLog, RecordedDocumentForm, RecordedSession, ServedApiCall,
};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

use super::quoted_values::quoting_refused_values;
use super::tag_plane_front_door::TagPlaneFrontDoor;

/// The `eventSource` every record of this service carries.
///
/// The model's own answer and not a name assembled here:
/// `smithy_query(query="service_info")` reports
/// `awsService.cloudTrailEventSource: databrew.amazonaws.com` — the same
/// `<endpointPrefix>.amazonaws.com` form CloudTrail stamps on every event.
pub const EVENT_SOURCE: &str = "databrew.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: every member whose target this model marks `@sensitive`.
///
/// ONE member name: the id of an interactive project session (`ClientSessionId`, reported by
/// `smithy_query(query="shape", shape="ClientSessionId")` as `sensitive: true`), which
/// `StartProjectSession` hands out and `SendProjectSessionAction` presents back. The set holds
/// MODELLED member names, so it answers for every operation and every nested shape carrying a
/// member of that name — the value a session action sends and the value a session start
/// answers alike.
pub const SENSITIVE_MEMBERS: &[&str] = &["ClientSessionId"];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct DataBrewAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> DataBrewAudit<Eng> {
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

impl<Eng: Send + Sync + 'static> AuditedService for DataBrewAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by definition,
            // so it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail of
        // the Region is logging calls of its kind; publishing it is the wrapper's. The guard
        // is BOUND rather than used as a temporary: a local is released before the handle it
        // borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(call, ::std::time::SystemTime::now(), answered_as.to_string())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of
        // this service reads it: a dataset, a job and a project each live in the Region their
        // create was signed for, so a record belongs to that same Region.
        crate::state::request_region(ctx)
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_document_form(&self) -> RecordedDocumentForm {
        // A record of a call to this service names each member the way THIS API's own
        // document names it: its wire is `restJson1` and this model renames no member
        // (`smithy_query(query="closure", operation="CreateProfileJob")` reports no
        // `jsonName` anywhere), so the name a record carries is the member's own modelled
        // name — `Name`, `DatasetName`, `OutputLocation` and the `Bucket`/`Key` inside it, as
        // the request carried them. The alternative the shared walk defaults to spells the
        // same members with a lower-case first letter, which this API's records do not.
        RecordedDocumentForm::JsonMembers
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is recorded
        // as that session — and as the role that issued it: the shared store the minting
        // service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in an
    // event's `Resources` name a resource by ARN, and a record naming a resource nothing
    // resolved would be reported to a lookup by `ResourceName` as fact — so a record of a call
    // to this service carries the call, its parameters and its outcome, and no resource list.
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `restJson1` (`smithy_query(query="service_info")`), which is the same value
/// the generated per-operation shim passes.
const RESTJSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/json",
    // restJson1 is the one protocol family that resolves an error shape from
    // `x-amzn-errortype`.
    errortype_header: true,
};

/// A call that only REPORTS state, as the table's rows name that kind.
const fn reports() -> CallKind {
    CallKind::Reporting
}

/// A call that CHANGES what the account holds.
const fn mutates() -> CallKind {
    CallKind::Mutating
}

/// Serve one operation of this service audited, as a call of the stated kind: `reports` for an
/// operation that only REPORTS state, `mutates` for one that CHANGES what the account holds —
/// which is the event's `readOnly`, and what a lookup can filter on.
///
/// The audited call stays INSIDE the layer this service serves every modelled operation behind
/// ([`super::quoted_values`]), so a record reports the operation's own input and outcome while
/// a refused request is still worded with the value the caller submitted in full.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                $kind(),
                |audited, _envelope| {
                    quoting_refused_values::<crate::ops::$module::$operation<Eng>>(
                        ::std::boxed::Box::new(audited),
                    )
                },
            );
        )*
    }};
}

/// Serve one TAG-PLANE operation of this service audited, as the row above does, with the
/// served call additionally fronted by the stack those operations are addressed through
/// ([`super::tag_plane_front_door`]): a not-found refusal of an ARN this account holds no
/// resource under names that front door's own identity rather than the shape this model
/// declares. Every other answer of the operation passes through untouched.
macro_rules! audited_behind_the_tag_plane {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                $kind(),
                |audited, _envelope| {
                    TagPlaneFrontDoor::new(::std::boxed::Box::new(quoting_refused_values::<
                        crate::ops::$module::$operation<Eng>,
                    >(
                        ::std::boxed::Box::new(audited)
                    )))
                },
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here — the operations `smithy_query(query="list_operations")` lists, one per
/// file in `src/ops/` — because the recording is the SERVICE's and not one operation's; the
/// suite below reads the operation names off the model, so an operation missing from this list
/// fails there rather than silently answering a call nothing records.
///
/// The kind per row is the operation's own documented semantics: `reports` for the `Describe*`
/// / `List*` readers, which answer what the account holds and change none of it; `mutates` for
/// every operation that creates, deletes, publishes, tags, reconfigures, starts or stops
/// something the account then holds — `StartProjectSession` and `SendProjectSessionAction`
/// included, because each of them changes the session the account holds for a project.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(DataBrewAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, RESTJSON_ENVELOPE);
    audited!(
        table, engine,
        batch_delete_recipe_version::BatchDeleteRecipeVersion => mutates,
        create_dataset::CreateDataset => mutates,
        create_profile_job::CreateProfileJob => mutates,
        create_project::CreateProject => mutates,
        create_recipe::CreateRecipe => mutates,
        create_recipe_job::CreateRecipeJob => mutates,
        create_ruleset::CreateRuleset => mutates,
        create_schedule::CreateSchedule => mutates,
        delete_dataset::DeleteDataset => mutates,
        delete_job::DeleteJob => mutates,
        delete_project::DeleteProject => mutates,
        delete_recipe_version::DeleteRecipeVersion => mutates,
        delete_ruleset::DeleteRuleset => mutates,
        delete_schedule::DeleteSchedule => mutates,
        describe_dataset::DescribeDataset => reports,
        describe_job::DescribeJob => reports,
        describe_job_run::DescribeJobRun => reports,
        describe_project::DescribeProject => reports,
        describe_recipe::DescribeRecipe => reports,
        describe_ruleset::DescribeRuleset => reports,
        describe_schedule::DescribeSchedule => reports,
        list_datasets::ListDatasets => reports,
        list_job_runs::ListJobRuns => reports,
        list_jobs::ListJobs => reports,
        list_projects::ListProjects => reports,
        list_recipe_versions::ListRecipeVersions => reports,
        list_recipes::ListRecipes => reports,
        list_rulesets::ListRulesets => reports,
        list_schedules::ListSchedules => reports,
        publish_recipe::PublishRecipe => mutates,
        send_project_session_action::SendProjectSessionAction => mutates,
        start_job_run::StartJobRun => mutates,
        start_project_session::StartProjectSession => mutates,
        stop_job_run::StopJobRun => mutates,
        update_dataset::UpdateDataset => mutates,
        update_profile_job::UpdateProfileJob => mutates,
        update_project::UpdateProject => mutates,
        update_recipe::UpdateRecipe => mutates,
        update_recipe_job::UpdateRecipeJob => mutates,
        update_ruleset::UpdateRuleset => mutates,
        update_schedule::UpdateSchedule => mutates,
    );
    // The three operations the model binds at `/tags/{ResourceArn}`: audited exactly as every
    // other row is, and fronted by the stack that answers for them.
    audited_behind_the_tag_plane!(
        table, engine,
        list_tags_for_resource::ListTagsForResource => reports,
        tag_resource::TagResource => mutates,
        untag_resource::UntagResource => mutates,
    );
    table.finish()
}

#[cfg(test)]
mod tests {
    use super::audited_table;
    use std::sync::Arc;

    /// Every operation the service shape BINDS, read off this service's own Smithy model
    /// rather than written out here, so the enumeration above cannot drift from the model: an
    /// operation left out of it fails this test instead of silently being served by a path
    /// that records nothing.
    fn modelled_operations() -> Vec<String> {
        let path = ::std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("smithy-model/com-amazonaws-databrew-awsgluedatabrew.json");
        let text = ::std::fs::read_to_string(&path).expect("this service's own Smithy model");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&text).expect("a Smithy JSON AST model");
        let shapes = model["shapes"].as_object().expect("the model's shapes");
        let service = shapes
            .values()
            .find(|shape| shape["type"] == "service")
            .expect("the model's service shape");
        service["operations"]
            .as_array()
            .expect("the operations the service binds")
            .iter()
            .filter_map(|bound| bound["target"].as_str())
            // The routing key the protocol resolves is the operation's shape NAME, the last
            // segment of its shape id.
            .filter_map(|target| target.split('#').next_back())
            .map(::std::string::ToString::to_string)
            .collect()
    }

    /// RULE over the whole surface: every operation this service models is served through the
    /// AUDITED table, under the key the protocol resolves — its modelled operation name — so
    /// every call of this service is recorded as a management event of it, and nothing else is
    /// filed there.
    #[test]
    fn every_modelled_operation_is_served_audited() {
        let table = audited_table(&Arc::new(()));
        let modelled = modelled_operations();
        assert!(
            modelled.len() > 40,
            "expected the model to bind this service's whole surface, got {} operation(s)",
            modelled.len()
        );
        for name in &modelled {
            assert!(
                table.get(name).is_some(),
                "case {name:?}: expected the operation to be served through the audited table, \
                 so its calls reach event history"
            );
        }
        for name in ["Nonesuch", "DescribeJobRuns", "CreateJob"] {
            assert!(
                table.get(name).is_none(),
                "case {name:?}: expected no row for a name this service does not model"
            );
        }
    }
}
