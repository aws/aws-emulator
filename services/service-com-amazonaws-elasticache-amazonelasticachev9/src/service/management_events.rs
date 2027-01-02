// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves — served and REFUSED alike — is a
//! management event of `elasticache.amazonaws.com`, recorded in the account's event history
//! where CloudTrail's `LookupEvents` reads it, and published from that same record onto the
//! account's default event bus while a trail of the Region is logging management calls.
//!
//! Every control-plane API call of an account is a management event — event history holds the
//! management calls of every service whether or not a trail exists, read-only calls included —
//! which makes the recording a property of SERVING a call and not of any one operation. So it
//! is not written per handler: an operation that records its own call records the same facts as
//! its neighbour, and an operation nobody remembered to edit records nothing at all. The shared
//! wrapper ([`service_common::audited_operation`]) is handed the deserialized input before the
//! handler runs, the handler's own `Result` after, and the rendered response last, and this
//! module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was signed for and the account it was served for;
//! * the request members whose values its records WITHHOLD, which for this API is the
//!   credential material a call carries ([`SENSITIVE_MEMBERS`]);
//! * the document a record carries as `responseElements`, which for this wire is the RESULT the
//!   call answered rather than the per-operation element that carries it
//!   ([`the_result_it_answered`]); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read off
//!   a request, so it is stated per operation in [`audited_table`].
//!
//! The table below is the one this service's definition ROUTES from
//! ([`AuditedDefinition`], nested inside this service's own error-envelope definition), so
//! every request that resolves a modelled operation of this service is served by a path that
//! records it — the envelope wrapper this service hands back from `Service::override_operation`
//! resolves the operation from that same table.
//!
//! Two classes of call are deliberately NOT event history here:
//!
//! * a call this emulator has not implemented, which answers 501 and is dropped by the wrapper,
//!   because event history is the record of the calls an account's APIs actually served; and
//! * a request refused before any handler ran — a body the modelled request walk could not
//!   read, or one the gates ahead of every operation turned away — which reached no operation
//!   to be dispatched with its parameters.
//!
//! A cache's own clients speak to it over its published endpoint and name no modelled operation
//! of this API at all: such traffic is not served through this table and nothing is recorded in
//! event history for it.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and by
//! the age window `LookupEvents` serves — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, RecordedAnswer};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries, and the value the published event's
/// `source` is derived from (`aws.elasticache`,
/// [`service_common::api_call_events::event_source_of`]).
///
/// Model-derived: this service's shape states it itself
/// (`smithy_query(query="service_info")` -> `awsService.cloudTrailEventSource:
/// elasticache.amazonaws.com`), which is also its endpoint prefix in the
/// `<prefix>.amazonaws.com` form CloudTrail stamps on every event.
pub const EVENT_SOURCE: &str = "elasticache.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: the CREDENTIAL material a call to this API carries.
///
/// Held by member NAME, so the set answers for every operation and every nested shape that
/// carries a member of that name:
///
/// * `AuthToken` — the password a cache's own clients authenticate with, which four operations
///   take (`smithy_query(query="operation",operation="CreateCacheCluster,CreateReplicationGroup,
///   ModifyCacheCluster,ModifyReplicationGroup")`);
/// * `Passwords` — the passwords of a user of the engine's role-based access control, on the
///   two user writes and inside the authentication mode they carry
///   (`smithy_query(query="operation",operation="CreateUser,ModifyUser")`,
///   `smithy_query(query="shape",shape="AuthenticationMode")`).
///
/// This model marks no member `@sensitive` at all — the shapes behind both members are plain
/// strings — so the set is not read off the trait here: what decides it is that the value IS a
/// credential, and a record carrying one would put a password a caller sent into the account's
/// event history and onto every event published from it. A value held at one of them is
/// replaced by CloudTrail's own redaction literal before anything is stored
/// ([`service_common::management_events::HIDDEN_SENSITIVE_VALUE`], the default mask), so the
/// record still shows that the member was carried and never what it carried.
pub const SENSITIVE_MEMBERS: &[&str] = &["AuthToken", "Passwords"];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct ElastiCacheAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> ElastiCacheAudit<Eng> {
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

/// The document a record of this front door carries as `responseElements`: the RESULT the call
/// answered.
///
/// This wire wraps what an operation answers in a per-operation result element whose only member
/// is the resource the call acted on (`CreateCacheParameterGroupResult` holds
/// `CacheParameterGroup`, `CreateCacheClusterResult` holds `CacheCluster`, and so on —
/// `smithy_query(query="digest")` lists one such output per write). That element belongs to the
/// PROTOCOL, not to the answer: a record of such a call reports the resource's own members, so
/// `responseElements` of a parameter-group create carries `cacheParameterGroupName`,
/// `cacheParameterGroupFamily`, `description`, `isGlobal` and `aRN` rather than one member
/// holding them.
///
/// So a document holding exactly one member whose value is a structure is reported as that
/// structure, once — the wrapper is one element deep, and a structure nested INSIDE the resource
/// (a cluster's parameter-group status, say) is part of what the call answered and stays where
/// it is. Everything else is reported as rendered: an answer that carries a list
/// (`tagList`), a scalar (`cacheParameterGroupName`) or several members at once (a user) is not
/// a wrapper around a resource and reads as the document it is.
fn the_result_it_answered(rendered: serde_json::Value) -> serde_json::Value {
    match rendered {
        serde_json::Value::Object(members)
            if members.len() == 1
                && members
                    .values()
                    .next()
                    .is_some_and(serde_json::Value::is_object) =>
        {
            members
                .into_iter()
                .next()
                .map_or(serde_json::Value::Null, |(_, held)| held)
        }
        rendered => rendered,
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for ElastiCacheAudit<Eng> {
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

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of this
        // service reads it: a cluster, a replication group, a parameter group and a user are one
        // account's in one Region, so a record belongs to the Region its call was signed for.
        crate::state::request_region(ctx.parts())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in an
    // event's `Resources` name a resource by ARN, and a record naming a resource nothing
    // resolved would be reported to a lookup by `ResourceName` as fact — so a record of a call
    // to this service carries the call, its parameters and its outcome, and no resource list.

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_answer(&self, answer: RecordedAnswer<'_>) -> Option<serde_json::Value> {
        // What the call answered, as this wire's records report it: the RESULT, without the
        // per-operation element the protocol carries it in (see [`the_result_it_answered`]).
        // `answered` is already `None` for a read and for a call that was refused, so those
        // records carry no `responseElements` either way.
        answer.answered.map(the_result_it_answered)
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is recorded
        // as that session — and as the role that issued it: the shared store the minting
        // service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `awsQuery` (`smithy_query(query="service_info")` -> the one protocol
/// `awsQuery`, not the EC2 dialect), which is the same value the generated per-operation shim
/// passes and the one this service's own envelope states
/// ([`crate::service::query_error_envelope::QUERY_ENVELOPE`]).
const QUERY_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Query { ec2: false };

/// Serve one operation of this service audited, as a call of the stated kind: `reports` for an
/// operation that only REPORTS state, `mutates` for one that CHANGES what the account holds —
/// which is the event's `readOnly`, and what a lookup can filter on.
///
/// The kind per row names the shared table's own method for it ([`AuditedTable::reports`] /
/// [`AuditedTable::mutates`]), so nothing about what a kind means is restated here.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.$kind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and served
/// behind the audit recorder.
///
/// EVERY one is here — the 77 operations `smithy_query(query="list_operations")` lists, one file
/// per operation in `src/ops/` — because the recording is the SERVICE's and not one operation's;
/// the table is what the service's definition routes from, so a key missing from it would be a
/// request this service could no longer serve at all.
///
/// This model declares no `@readonly` operation, so the kind per row is the operation's own
/// documented semantics: `reports` for the `Describe*` readers, for `ListTagsForResource` and
/// for `ListAllowedNodeTypeModifications` ("Lists all available node types that you can scale
/// your cluster's or replication group's current node type to"), which answer what the account
/// holds and change none of it; `mutates` for every operation that creates, deletes, copies,
/// modifies, tags, reboots, fails over, resizes, migrates, purchases or otherwise changes
/// something the account then holds — the update-action batches and the migration calls
/// included, each of which starts work a resource then carries.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(ElastiCacheAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, QUERY_ENVELOPE);
    audited!(
        table, engine,
        add_tags_to_resource::AddTagsToResource => mutates,
        authorize_cache_security_group_ingress::AuthorizeCacheSecurityGroupIngress => mutates,
        batch_apply_update_action::BatchApplyUpdateAction => mutates,
        batch_stop_update_action::BatchStopUpdateAction => mutates,
        complete_migration::CompleteMigration => mutates,
        copy_serverless_cache_snapshot::CopyServerlessCacheSnapshot => mutates,
        copy_snapshot::CopySnapshot => mutates,
        create_cache_cluster::CreateCacheCluster => mutates,
        create_cache_parameter_group::CreateCacheParameterGroup => mutates,
        create_cache_security_group::CreateCacheSecurityGroup => mutates,
        create_cache_subnet_group::CreateCacheSubnetGroup => mutates,
        create_global_replication_group::CreateGlobalReplicationGroup => mutates,
        create_replication_group::CreateReplicationGroup => mutates,
        create_serverless_cache::CreateServerlessCache => mutates,
        create_serverless_cache_snapshot::CreateServerlessCacheSnapshot => mutates,
        create_snapshot::CreateSnapshot => mutates,
        create_user::CreateUser => mutates,
        create_user_group::CreateUserGroup => mutates,
        decrease_node_groups_in_global_replication_group::DecreaseNodeGroupsInGlobalReplicationGroup
            => mutates,
        decrease_replica_count::DecreaseReplicaCount => mutates,
        delete_cache_cluster::DeleteCacheCluster => mutates,
        delete_cache_parameter_group::DeleteCacheParameterGroup => mutates,
        delete_cache_security_group::DeleteCacheSecurityGroup => mutates,
        delete_cache_subnet_group::DeleteCacheSubnetGroup => mutates,
        delete_global_replication_group::DeleteGlobalReplicationGroup => mutates,
        delete_replication_group::DeleteReplicationGroup => mutates,
        delete_serverless_cache::DeleteServerlessCache => mutates,
        delete_serverless_cache_snapshot::DeleteServerlessCacheSnapshot => mutates,
        delete_snapshot::DeleteSnapshot => mutates,
        delete_user::DeleteUser => mutates,
        delete_user_group::DeleteUserGroup => mutates,
        describe_cache_clusters::DescribeCacheClusters => reports,
        describe_cache_engine_versions::DescribeCacheEngineVersions => reports,
        describe_cache_parameter_groups::DescribeCacheParameterGroups => reports,
        describe_cache_parameters::DescribeCacheParameters => reports,
        describe_cache_security_groups::DescribeCacheSecurityGroups => reports,
        describe_cache_subnet_groups::DescribeCacheSubnetGroups => reports,
        describe_engine_default_parameters::DescribeEngineDefaultParameters => reports,
        describe_events::DescribeEvents => reports,
        describe_global_replication_groups::DescribeGlobalReplicationGroups => reports,
        describe_replication_groups::DescribeReplicationGroups => reports,
        describe_reserved_cache_nodes::DescribeReservedCacheNodes => reports,
        describe_reserved_cache_nodes_offerings::DescribeReservedCacheNodesOfferings => reports,
        describe_serverless_cache_snapshots::DescribeServerlessCacheSnapshots => reports,
        describe_serverless_caches::DescribeServerlessCaches => reports,
        describe_service_updates::DescribeServiceUpdates => reports,
        describe_snapshots::DescribeSnapshots => reports,
        describe_update_actions::DescribeUpdateActions => reports,
        describe_user_groups::DescribeUserGroups => reports,
        describe_users::DescribeUsers => reports,
        disassociate_global_replication_group::DisassociateGlobalReplicationGroup => mutates,
        export_serverless_cache_snapshot::ExportServerlessCacheSnapshot => mutates,
        failover_global_replication_group::FailoverGlobalReplicationGroup => mutates,
        increase_node_groups_in_global_replication_group::IncreaseNodeGroupsInGlobalReplicationGroup
            => mutates,
        increase_replica_count::IncreaseReplicaCount => mutates,
        list_allowed_node_type_modifications::ListAllowedNodeTypeModifications => reports,
        list_tags_for_resource::ListTagsForResource => reports,
        modify_cache_cluster::ModifyCacheCluster => mutates,
        modify_cache_parameter_group::ModifyCacheParameterGroup => mutates,
        modify_cache_subnet_group::ModifyCacheSubnetGroup => mutates,
        modify_global_replication_group::ModifyGlobalReplicationGroup => mutates,
        modify_replication_group::ModifyReplicationGroup => mutates,
        modify_replication_group_shard_configuration::ModifyReplicationGroupShardConfiguration
            => mutates,
        modify_serverless_cache::ModifyServerlessCache => mutates,
        modify_user::ModifyUser => mutates,
        modify_user_group::ModifyUserGroup => mutates,
        prepare_migration::PrepareMigration => mutates,
        purchase_reserved_cache_nodes_offering::PurchaseReservedCacheNodesOffering => mutates,
        rebalance_slots_in_global_replication_group::RebalanceSlotsInGlobalReplicationGroup
            => mutates,
        reboot_cache_cluster::RebootCacheCluster => mutates,
        remove_tags_from_resource::RemoveTagsFromResource => mutates,
        reset_cache_parameter_group::ResetCacheParameterGroup => mutates,
        revoke_cache_security_group_ingress::RevokeCacheSecurityGroupIngress => mutates,
        start_migration::StartMigration => mutates,
        stop_migration::StopMigration => mutates,
        test_failover::TestFailover => mutates,
        test_migration::TestMigration => mutates,
    );
    table.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The document a record reports for what a call answered: the per-operation result element
    /// this wire wraps a resource in is not part of the answer, and every other shape of answer
    /// is reported as it was rendered.
    #[test]
    fn a_record_reports_the_result_a_call_answered() {
        for (case, rendered, expected) in [
            (
                "a create whose result wraps the resource it made",
                json!({ "cacheParameterGroup": {
                    "cacheParameterGroupName": "audited",
                    "cacheParameterGroupFamily": "redis7",
                    "description": "the audited group",
                    "isGlobal": false,
                    "aRN": "arn:aws:elasticache:us-east-1:000000000000:parametergroup:audited",
                }}),
                json!({
                    "cacheParameterGroupName": "audited",
                    "cacheParameterGroupFamily": "redis7",
                    "description": "the audited group",
                    "isGlobal": false,
                    "aRN": "arn:aws:elasticache:us-east-1:000000000000:parametergroup:audited",
                }),
            ),
            (
                // One element deep: a structure held INSIDE the resource is part of what the
                // call answered and stays where the resource carries it.
                "a create whose resource carries a structure of its own",
                json!({ "cacheCluster": {
                    "cacheClusterId": "audited",
                    "cacheParameterGroup": { "cacheParameterGroupName": "default.redis7" },
                }}),
                json!({
                    "cacheClusterId": "audited",
                    "cacheParameterGroup": { "cacheParameterGroupName": "default.redis7" },
                }),
            ),
            (
                "an answer carrying a list rather than a resource",
                json!({ "tagList": [{ "key": "owner", "value": "audit-suite" }] }),
                json!({ "tagList": [{ "key": "owner", "value": "audit-suite" }] }),
            ),
            (
                "an answer carrying a scalar",
                json!({ "cacheParameterGroupName": "audited" }),
                json!({ "cacheParameterGroupName": "audited" }),
            ),
            (
                "an answer that is the resource itself",
                json!({ "userId": "audited", "status": "active" }),
                json!({ "userId": "audited", "status": "active" }),
            ),
            (
                "an answer that declares no member at all",
                json!({}),
                json!({}),
            ),
        ] {
            let actual = the_result_it_answered(rendered.clone());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual} (from {rendered})"
            );
        }
    }
}
