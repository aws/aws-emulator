// SPDX-License-Identifier: CC0-1.0

//! The CLAUSES this service states when it refuses a request's arguments: what each one
//! quotes, where it is stated, and how a `@pattern` is written into it.
//!
//! # The rule
//!
//! An AWS constraint-validation message is a strict template built from the REQUEST and the
//! MODEL — `N validation error(s) detected: Value '<value>' at '<member path>' failed to
//! satisfy constraint: <requirement>` — and everything but the value, the member path and
//! the limit numbers is fixed text. Four renderings inside it are not the ones the
//! framework's own constraint walk writes, and each is applied here:
//!
//! * the value is the caller's own bytes, in FULL, and a COLLECTION over its own `@length`
//!   is quoted as the collection, `[<element>, …]`. The walk writes something else at both
//!   positions — an elision of a long value, and a summary of a collection's size — which
//!   is wire text AWS never emits ([`crate::service::quoted_values`]).
//! * a constraint broken by one of a list's ELEMENTS is stated once at the LIST MEMBER —
//!   the whole list as the value, the member named with no position and no collection step,
//!   and the element shape's WHOLE declared constraint set nested inside
//!   `Member must satisfy constraint: [ … ]`. The walk states it at the offending element
//!   instead (`<list>.<position>.member`), naming only the constraint that happened to fail.
//! * a `@pattern` requirement prints the expression's BODY, without the `^`/`$` PAIR a
//!   whole-value pattern wraps it in ([`unanchored`]) — a reader copies the printed
//!   expression into their own validator, where an anchored one behaves differently. The
//!   CHECK still ran the model's expression exactly as written; only the rendering drops
//!   them.
//! * a clause whose value half the answer's own document cannot carry states NO value
//!   ([`crate::service::quoted_values`]), which is what the recorded refusal of a value
//!   outside a member's modelled character class shows: the clause names the member and the
//!   requirement alone.
//!
//! and one member PATH is not the walk's either: the group name a callback is AUTHORIZED
//! against is held to the LENGTH the identifier of the authorization resource built from it
//! carries, so that clause is stated there ([`stated_at`]).
//!
//! # The requirements the walk declares and cannot apply
//!
//! A `@pattern` the engine behind the framework's walk cannot COMPILE is treated there as
//! satisfied, so the requirement the model states for such a member reaches no request at all
//! and a value AWS refuses as invalid input travels into a handler instead, where it is
//! answered from a state lookup — a different error class, and a diagnostic naming the wrong
//! thing. This model's string shapes carry exactly such an expression: the printable range of
//! XML, whose planes above the Basic Multilingual Plane are written as a UTF-16
//! surrogate-pair range. Those violations are collected here beside the walk's own
//! ([`service_common::unapplied_patterns`], which reads which members carry one off the
//! operation's input schema and evaluates the model's own expression text) and stated as ONE
//! refusal with them.
//!
//! None of that is this service's own invention: each rendering lives in `service_common`
//! ([`service_common::validation_message`]), shared with every other emulated service whose
//! recordings show it, so the envelope, the member paths, every requirement sentence and
//! the element sets read off the model cannot drift per crate. What is this service's own is
//! the error CODE those clauses travel under ([`crate::service::VALIDATION_ERROR_CODE`]) and
//! the value set an enumerated member's clause STATES
//! ([`crate::service::enum_value_sets`]).
//!
//! # Why a per-operation wrapper
//!
//! Two of the renderings need the REQUEST, and
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations ALONE: by then the value the walk elided is gone, the list a clause should
//! quote was never carried on a violation at all, and nothing says which operation's input
//! the element sets are to be read off. [`StatedConstraintClauses`] is the layer that has
//! all three: a per-operation wrapper, which re-reads the request through the framework's
//! OWN deserializer and constraint walk
//! ([`service_common::validation::refusing_violations_with_mapped_echoes`], which owns every
//! bound on what one clause may quote), so it cannot find a different set of violations from
//! the walk behind it. A request it does not refuse is handed to the operation untouched, so
//! the framework still owns the whole deserialize -> validate -> handle -> serialize
//! sequence and every status, shape and message it answers with.
//!
//! The request is read with the codec this service SERVES it in — its own
//! `Service::override_protocol` ([`crate::service::xsd_boolean`]) — rather than the
//! model-derived one, so a request spelling a boolean the numeric way is read here exactly
//! as the walk behind this wrapper reads it, and the two cannot disagree about which
//! violations one request has.
//!
//! [`refused`] is the same wording minus what only the request can answer, for the refusal
//! that reaches `Service::override_refusal` without having come through this wrapper: it
//! states no collection and reads no element set, so such a clause names the member and the
//! requirement, which is the fail-safe direction.
//!
//! # Which operations are served through it
//!
//! EVERY modelled operation. The renderings reach a clause wherever the model puts a
//! constrained member, and this model's constrained strings and bounded lists —
//! `XmlStringMaxLen255`, `AsciiStringMaxLen255`, `LifecycleHookNames`,
//! `TerminationInstanceIds` and the rest — are spread across the whole surface, so there is
//! no operation whose refusals none of them could reach. An operation whose input declares
//! no constrained member pays nothing for the row: the walk finds no violation and the
//! wrapper hands the request straight to the operation behind it.
//!
//! The three operations whose response can carry a floating-point member are served behind
//! BOTH wrappers ([`crate::service::decimal_floats`] inside this one), because the two rules
//! are about opposite halves of a call: one about how a refused request's values are stated,
//! the other about how an answered response's number is written.

use std::collections::HashMap;
use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use service_common::unapplied_patterns::{stated_together, unapplied_violations};
use service_common::validation::{
    element_member_path, refusing_violations_with_mapped_echoes, unanchored, SubmittedEcho,
};
use service_common::validation_message::
    aws_validation_refusal_over_elements_quoting_withholding_violations;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    Refused, ServerHttpProtocol, Service, Violation, ViolationKind,
};

/// The member path the framework's walk reports a constraint broken by an Auto Scaling
/// group's name at — the request member the name arrives on, in the spelling the walk uses.
const GROUP_NAME_MEMBER: &str = "autoScalingGroupName";

/// The list member the authorization resources of one call sit at, as the service's own
/// validation layer names it in a clause.
const AUTHORIZATION_RESOURCES_MEMBER: &str = "authorizationResources";

/// The member of one authorization resource that names the resource the call is authorized
/// against.
const RESOURCE_IDENTIFIER_MEMBER: &str = "resourceIdentifier";

/// The operation whose clause about the group name's own BOUND is stated at the AUTHORIZATION
/// RESOURCE built from that name rather than at the request member it arrived on.
///
/// `CompleteLifecycleAction` is the one: a callback is authorized against the Auto Scaling
/// group it addresses, and the group name the request carried is the IDENTIFIER of that
/// resource, so the service holds the name to the identifier's own length there — its recorded
/// refusal of an over-long `AutoScalingGroupName` reports the submitted value at the first
/// authorization resource's own identifier member. Every other operation of this service
/// reports such a value at the request member, which is why this is a row rather than a rule
/// over all of them.
const AUTHORIZED_BY_GROUP_NAME: &str = "CompleteLifecycleAction";

/// The member path a clause of `operation` is stated at, for a violation the framework's
/// walk reports at `path` — and `None` wherever the two agree, which is every other
/// operation, every other member and every other CLASS of clause.
///
/// Only a clause about the identifier's own BOUND moves: what the authorization resource
/// carries is a length, so a value outside the member's modelled character class is refused by
/// the layer that reads the REQUEST and is stated at the request member, as this service's
/// recorded refusals of each show.
///
/// The path is spelled by the shared reading of a list element's member path
/// ([`element_member_path`]), so a path this service states reads exactly like one the
/// framework's walk builds.
fn stated_at(operation: &str, path: &str, kind: &ViolationKind) -> Option<String> {
    let bound = matches!(
        kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    );
    (bound && operation == AUTHORIZED_BY_GROUP_NAME && path == GROUP_NAME_MEMBER).then(|| {
        element_member_path(AUTHORIZATION_RESOURCES_MEMBER, 0, RESOURCE_IDENTIFIER_MEMBER)
    })
}

/// `violation` at the member path `operation` states it at ([`stated_at`]), and untouched
/// where that is the path the walk already reported.
fn at_stated_path(operation: &str, violation: Violation) -> Violation {
    match stated_at(operation, &violation.path, &violation.kind) {
        Some(path) => Violation { path, ..violation },
        None => violation,
    }
}

/// The refusal `violations` earn, under this service's own error code — the ONE place the
/// renderings above are asked for, whether the clauses were built from the request or in the
/// seam that holds none.
///
/// `input_schemas` are the operation input shapes a grouped clause's element set is read off
/// (empty where the operation is not known, which states no set and so groups nothing), and
/// `quoted_collection` is asked for the list a grouped clause quotes by the member path it is
/// stated at (`None` stating no value at all). Everything else — the envelope, the member
/// paths, the requirement sentences and the grouping itself — is
/// [`aws_validation_refusal_over_elements_quoting`]'s.
fn stated(
    violations: &[Violation],
    input_schemas: &[&'static Schema],
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    // The value set an enumerated member's clause states is this service's own, and is
    // restated on the VIOLATION so the clause, the member path and the echoed value stay
    // with the one layer that writes them.
    let published = Refusal::Invalid(super::enum_value_sets::in_published_order(violations));
    let refused = aws_validation_refusal_over_elements_quoting_withholding_violations(
        &published,
        input_schemas,
        unanchored,
        quoted_collection,
        super::quoted_values::withholds_unquotable_value,
    )?;
    Some(Refused {
        // The message travels with the code this service answers EVERY problem with a
        // request's arguments under: a client branches on the code.
        code: super::VALIDATION_ERROR_CODE.to_string(),
        message: refused.message,
    })
}

/// The whole `Service::override_refusal` body for a constraint refusal of this service: the
/// clauses above, minus what only the request and the operation it was read for can answer.
///
/// A refusal reaching that seam was raised by the walk BEHIND this wrapper, so neither is in
/// reach: the clause of a collection over its own `@length` states no value, a constraint one
/// of a list's elements broke keeps the member path the walk reported it at, and so does the
/// group name of a callback. The `@pattern` rendering and the published value set need
/// neither and are applied.
pub(crate) fn refused(violations: &[Violation]) -> Option<Refused> {
    stated(violations, &[], &|_| None)
}

/// How this layer reads one request: the shared collecting walk, bound to ONE operation's
/// input schema.
///
/// Held as a function POINTER rather than reached through a type parameter, exactly as the
/// shared quoting wrapper holds its own
/// ([`service_common::quoted_refusals::QuotedRefusals`]): everything else about stating a
/// refusal is the same work for every operation, so the body below is compiled ONCE instead
/// of once per operation this service serves — which is what keeps the test binary that
/// links every service inside the size an x86-64 release can link.
type Collect = fn(
    &dyn ServerHttpProtocol,
    &RtRequest,
) -> (
    Vec<(Violation, SubmittedEcho)>,
    HashMap<String, String>,
);

/// How this layer reads one request for the expressions the framework's own walk DECLARES and
/// cannot APPLY, bound to ONE operation's input schema.
///
/// Held as a function pointer for the same reason [`Collect`] is: the body behind it is the
/// same work for every operation.
type CollectUnapplied = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// What one operation this layer serves contributes to stating its own refusals: its
/// modelled name, its input schema and the two walks bound to that schema.
///
/// Read off the operation's own [`Operation`] impl when it is filed ([`serve`]), so none of
/// them can drift from the operation behind the wrapper.
#[derive(Debug, Clone, Copy)]
struct ServedOperation {
    name: &'static str,
    input_schema: &'static Schema,
    collect: Collect,
    unapplied: CollectUnapplied,
}

impl ServedOperation {
    /// The four facts about `O`.
    fn of<O: Operation>() -> Self {
        Self {
            name: O::NAME,
            input_schema: O::INPUT_SCHEMA,
            collect: refusing_violations_with_mapped_echoes::<O>,
            unapplied: unapplied_violations::<O>,
        }
    }
}

/// The refusal `req` earns from `served`'s own modelled constraints, worded as [`stated`]
/// words one — or `None` when the request breaks none of them, which leaves it to the
/// operation behind this wrapper.
///
/// The violations and the lists come from one walk over one built input
/// ([`refusing_violations_with_mapped_echoes`]), so the request's body is read once here
/// however many clauses the refusal states — and the expressions that walk DECLARES and
/// cannot APPLY are collected beside them ([`unapplied_violations`], whose own reading is
/// skipped entirely for an operation declaring no such expression), so a member's modelled
/// character class is a fact of the REQUEST here rather than something a handler meets as a
/// state miss. The two sets are stated as ONE refusal
/// ([`stated_together`], which places each clause where its member is declared), so a request
/// breaking an expression this layer applies and a bound the walk applies is one counted
/// refusal.
fn refusal(svc: &dyn Service, req: &RtRequest, served: &ServedOperation) -> Option<RtResponse> {
    // The codec this request is SERVED in: this service's own where it replaces the
    // model-derived one (see the module docs), so this walk and the one behind it read one
    // request the same way.
    let protocol = svc
        .override_protocol()
        .unwrap_or_else(|| svc.definition().protocol());
    let (refusing, lists) = (served.collect)(protocol, req);
    let unapplied = (served.unapplied)(protocol, req);
    if refusing.is_empty() && unapplied.is_empty() {
        return None;
    }
    let walked: Vec<Violation> = refusing
        .into_iter()
        .map(|(violation, echo)| {
            at_stated_path(served.name, super::quoted_values::quoted(violation, echo))
        })
        .collect();
    let violations = stated_together(served.input_schema, walked, unapplied);
    let stated = stated(&violations, &[served.input_schema], &|member| {
        lists.get(member).cloned()
    })?;
    // The status and the wire envelope stay with the framework's own refusal channel, which
    // is what the walk behind this wrapper would have answered through.
    Some(svc.definition().refusal_response(
        aws_smithy_schema_server::ProtocolError::Invalid(violations),
        Some(stated),
        req,
    ))
}

/// One modelled operation, served with every constraint clause of its refusals stated the
/// way AWS states one.
///
/// It makes no routing decision and holds no state of its own: the operation it wraps is the
/// one the generated routing table names for the same key, built from the SAME shared
/// engine.
///
/// The cost is DELIBERATE: a REFUSED request's body is read twice, here and in the
/// operation's own sequence, because the framework hands no already-built input to an
/// operation. A request that satisfies the model is read once more here and then served
/// untouched.
///
/// The operation behind it is held ERASED, for the reason [`ServedOperation`] is read once
/// per operation rather than through a type parameter: nothing this wrapper does is about
/// which type carried the request, so it is ONE type and its body is compiled once rather
/// than once for each of this service's operations.
struct StatedConstraintClauses {
    operation: Box<dyn ErasedOperation>,
    served: ServedOperation,
}

impl StatedConstraintClauses {
    /// Wrap one operation, already constructed from the shared engine.
    fn new<Op: Operation + ErasedOperation + 'static>(operation: Op) -> Self {
        Self {
            operation: Box::new(operation),
            served: ServedOperation::of::<Op>(),
        }
    }
}

impl ErasedOperation for StatedConstraintClauses {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The whole refusal is decided — and the borrow of the definition it is rendered
            // through taken and dropped — BEFORE the await below:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding one across that await
            // would make this future non-`Send`.
            if let Some(response) = refusal(svc, req, &self.served) {
                return response;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// Serve one already-constructed operation behind the wrapper, filed under the operation's
/// own [`Operation::NAME`] — the model-derived key the generated routing table uses, so a
/// wrapped operation cannot land under a key the protocol never resolves.
fn serve<O: Operation + ErasedOperation + 'static>(table: &mut OperationRoutingTable, operation: O) {
    table.add_operation(O::NAME, Box::new(StatedConstraintClauses::new(operation)));
}

/// File each named operation, constructed from the shared engine, through [`serve`].
macro_rules! stating_constraint_clauses {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            serve(
                $table,
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
            );
        )*
    }};
}

/// The same, for an operation whose response is also written through the decimal renderer:
/// the two wrappers compose, the decimal one inside, and the composition is still the one
/// operation's own input schema the clauses are stated from.
macro_rules! stating_constraint_clauses_of_decimal_responses {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            serve(
                $table,
                crate::service::decimal_floats::rendering_decimals(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                ),
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the wrapper above.
///
/// A COMPLETE table: the generated routing table stays the fallback (see
/// [`crate::service::query_error_envelope`]), so an operation this list does not name is
/// still served — unwrapped — rather than unreachable.
pub fn table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    stating_constraint_clauses!(
        &mut table, engine,
        attach_instances::AttachInstances,
        attach_load_balancer_target_groups::AttachLoadBalancerTargetGroups,
        attach_load_balancers::AttachLoadBalancers,
        attach_traffic_sources::AttachTrafficSources,
        batch_delete_scheduled_action::BatchDeleteScheduledAction,
        batch_put_scheduled_update_group_action::BatchPutScheduledUpdateGroupAction,
        cancel_instance_refresh::CancelInstanceRefresh,
        complete_lifecycle_action::CompleteLifecycleAction,
        create_auto_scaling_group::CreateAutoScalingGroup,
        create_launch_configuration::CreateLaunchConfiguration,
        create_or_update_tags::CreateOrUpdateTags,
        delete_auto_scaling_group::DeleteAutoScalingGroup,
        delete_launch_configuration::DeleteLaunchConfiguration,
        delete_lifecycle_hook::DeleteLifecycleHook,
        delete_notification_configuration::DeleteNotificationConfiguration,
        delete_policy::DeletePolicy,
        delete_scheduled_action::DeleteScheduledAction,
        delete_tags::DeleteTags,
        delete_warm_pool::DeleteWarmPool,
        describe_account_limits::DescribeAccountLimits,
        describe_account_settings::DescribeAccountSettings,
        describe_adjustment_types::DescribeAdjustmentTypes,
        describe_auto_scaling_instances::DescribeAutoScalingInstances,
        describe_auto_scaling_notification_types::DescribeAutoScalingNotificationTypes,
        describe_instance_refreshes::DescribeInstanceRefreshes,
        describe_launch_configurations::DescribeLaunchConfigurations,
        describe_lifecycle_hook_types::DescribeLifecycleHookTypes,
        describe_lifecycle_hooks::DescribeLifecycleHooks,
        describe_load_balancer_target_groups::DescribeLoadBalancerTargetGroups,
        describe_load_balancers::DescribeLoadBalancers,
        describe_metric_collection_types::DescribeMetricCollectionTypes,
        describe_notification_configurations::DescribeNotificationConfigurations,
        describe_scaling_activities::DescribeScalingActivities,
        describe_scaling_process_types::DescribeScalingProcessTypes,
        describe_scheduled_actions::DescribeScheduledActions,
        describe_tags::DescribeTags,
        describe_termination_policy_types::DescribeTerminationPolicyTypes,
        describe_traffic_sources::DescribeTrafficSources,
        describe_warm_pool::DescribeWarmPool,
        detach_instances::DetachInstances,
        detach_load_balancer_target_groups::DetachLoadBalancerTargetGroups,
        detach_load_balancers::DetachLoadBalancers,
        detach_traffic_sources::DetachTrafficSources,
        disable_metrics_collection::DisableMetricsCollection,
        enable_metrics_collection::EnableMetricsCollection,
        enter_standby::EnterStandby,
        execute_policy::ExecutePolicy,
        exit_standby::ExitStandby,
        launch_instances::LaunchInstances,
        put_account_setting::PutAccountSetting,
        put_lifecycle_hook::PutLifecycleHook,
        put_notification_configuration::PutNotificationConfiguration,
        put_scaling_policy::PutScalingPolicy,
        put_scheduled_update_group_action::PutScheduledUpdateGroupAction,
        put_warm_pool::PutWarmPool,
        record_lifecycle_action_heartbeat::RecordLifecycleActionHeartbeat,
        resume_processes::ResumeProcesses,
        rollback_instance_refresh::RollbackInstanceRefresh,
        set_desired_capacity::SetDesiredCapacity,
        set_instance_health::SetInstanceHealth,
        set_instance_protection::SetInstanceProtection,
        start_instance_refresh::StartInstanceRefresh,
        suspend_processes::SuspendProcesses,
        terminate_instance_in_auto_scaling_group::TerminateInstanceInAutoScalingGroup,
        update_auto_scaling_group::UpdateAutoScalingGroup,
    );
    stating_constraint_clauses_of_decimal_responses!(
        &mut table, engine,
        describe_auto_scaling_groups::DescribeAutoScalingGroups,
        describe_policies::DescribePolicies,
        get_predictive_scaling_forecast::GetPredictiveScalingForecast,
    );
    table
}

#[cfg(test)]
mod tests {
    use super::{at_stated_path, refused, stated, table};
    use service_common::validation::element_member_path;
    use smithy_server_runtime::{Operation, Violation, ViolationKind};
    use std::sync::Arc;

    /// Every operation the service shape BINDS, read off this service's own Smithy model
    /// rather than written out here, so the enumeration above cannot drift from the model: an
    /// operation left out of it fails this test instead of silently falling back to the
    /// generated table.
    fn modelled_operations() -> Vec<String> {
        let path = ::std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json");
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

    /// Every operation this service models is filed under the key the protocol resolves —
    /// its modelled operation name — including the three that are also served behind the
    /// decimal renderer, and nothing else is.
    #[test]
    fn every_modelled_operation_is_served_behind_the_wrapper() {
        let table = table(&Arc::new(()));
        let modelled = modelled_operations();
        assert!(
            modelled.len() > 60,
            "expected the model to bind this service's whole surface, got {} operation(s)",
            modelled.len()
        );
        for name in &modelled {
            assert!(
                table.get(name).is_some(),
                "case {name:?}: expected the operation to be served behind the clause wrapper"
            );
        }
        for name in ["Nonesuch", "DescribeAutoScalingGroup", "CreateTags"] {
            assert!(
                table.get(name).is_none(),
                "case {name:?}: expected no row for a name this service does not model"
            );
        }
    }

    /// One `@pattern` violation at `path` over the expression `regex`, as the validating walk
    /// reports one.
    fn pattern_violation(path: &str, value: &str, regex: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern(regex.to_string()),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE: the requirement prints the `@pattern` with the anchor PAIR a whole-value
    /// expression wraps it in removed, and an expression that does not carry that pair is
    /// printed as the model writes it — the member path, the echoed value and the envelope
    /// staying the framework's.
    ///
    /// The rows differ in WHICH ends the expression anchors, because that is what the
    /// rendering keys on: both ends (the pair this model's name members carry), one end, and
    /// neither.
    #[test]
    fn a_pattern_requirement_prints_the_expression_without_its_anchor_pair() {
        // (case, the expression as a model writes it, the expression a clause prints)
        let rows: [(&str, &str, &str); 4] = [
            (
                "both ends anchored, as this model's name members are",
                r"^[A-Za-z0-9\-_\/]+$",
                r"[A-Za-z0-9\-_\/]+",
            ),
            (
                "only the open anchored, which is no whole-value pair",
                "^arn:aws:autoscaling:",
                "^arn:aws:autoscaling:",
            ),
            (
                "only the close anchored, which is no whole-value pair",
                "[0-9]{12}$",
                "[0-9]{12}$",
            ),
            ("neither end anchored", "[a-z]+", "[a-z]+"),
        ];
        for (case, declared, printed) in rows {
            let refusal = refused(&[pattern_violation("lifecycleHookName", "launch.wait", declared)])
                .unwrap_or_else(|| panic!("case {case:?}: expected a refusal"));
            let expected = format!(
                "1 validation error detected: Value 'launch.wait' at 'lifecycleHookName' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: {printed}"
            );
            assert_eq!(
                (refusal.code.as_str(), refusal.message.as_str()),
                (crate::service::VALIDATION_ERROR_CODE, expected.as_str()),
                "case {case:?}: expected the expression printed as {printed:?}, got {:?}",
                refusal.message
            );
        }
    }

    /// RULE: a constraint broken by a list's ELEMENTS is stated at the LIST member, with the
    /// list the request carried as the value and the element shape's whole declared set
    /// nested in the collection form — and two offending elements of one list are ONE
    /// validation error.
    #[test]
    fn an_element_constraint_is_stated_once_at_the_list_member() {
        let schema = <crate::ops::describe_lifecycle_hooks::DescribeLifecycleHooks<()> as Operation>::INPUT_SCHEMA;
        let submitted = "[launch.wait, terminate.wait]";
        let violations = [
            pattern_violation(
                "lifecycleHookNames.1.member",
                "launch.wait",
                r"^[A-Za-z0-9\-_\/]+$",
            ),
            pattern_violation(
                "lifecycleHookNames.2.member",
                "terminate.wait",
                r"^[A-Za-z0-9\-_\/]+$",
            ),
        ];
        let refusal = stated(&violations, &[schema], &|member| {
            (member == "lifecycleHookNames").then(|| submitted.to_string())
        })
        .expect("a refusal over the two offending elements");
        let expected = format!(
            "1 validation error detected: Value '{submitted}' at 'lifecycleHookNames' failed to \
             satisfy constraint: Member must satisfy constraint: [Member must have length less \
             than or equal to 255, Member must have length greater than or equal to 1, Member \
             must satisfy regular expression pattern: {}]",
            r"[A-Za-z0-9\-_\/]+"
        );
        assert_eq!(
            refusal.message, expected,
            "expected one clause at the list member, got {:?}",
            refusal.message
        );
    }

    /// RULE: the group name a callback is AUTHORIZED against is held to the LENGTH the
    /// identifier of the authorization resource built from it carries, so THAT clause is
    /// stated at that resource's own member — and every other operation's group name, every
    /// other member of the callback, and every clause about a requirement the identifier does
    /// not carry, keep the path the framework's walk reported.
    #[test]
    fn the_authorized_group_name_is_stated_at_its_authorization_resource() {
        let restated = element_member_path("authorizationResources", 0, "resourceIdentifier");
        let class = r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$";
        // (case, the operation, the path the walk reported, the clause's own class, the path
        //  a clause states)
        let rows: [(&str, &str, &str, ViolationKind, &str); 6] = [
            (
                "the group name of the callback, over the identifier's maximum",
                "CompleteLifecycleAction",
                "autoScalingGroupName",
                ViolationKind::MaxLength(1600),
                restated.as_str(),
            ),
            (
                "the group name of the callback, under the identifier's minimum",
                "CompleteLifecycleAction",
                "autoScalingGroupName",
                ViolationKind::MinLength(1),
                restated.as_str(),
            ),
            (
                "the group name of the callback, outside its character class",
                "CompleteLifecycleAction",
                "autoScalingGroupName",
                ViolationKind::Pattern(class.to_string()),
                "autoScalingGroupName",
            ),
            (
                "another member of the callback",
                "CompleteLifecycleAction",
                "lifecycleHookName",
                ViolationKind::MaxLength(255),
                "lifecycleHookName",
            ),
            (
                "the group name of another operation",
                "DeleteLifecycleHook",
                "autoScalingGroupName",
                ViolationKind::MaxLength(255),
                "autoScalingGroupName",
            ),
            (
                "a group name nested under another member",
                "CompleteLifecycleAction",
                "someMember.autoScalingGroupName",
                ViolationKind::MaxLength(1600),
                "someMember.autoScalingGroupName",
            ),
        ];
        for (case, operation, reported, kind, expected) in rows {
            let stated = at_stated_path(
                operation,
                Violation {
                    path: reported.to_string(),
                    kind,
                    value: Some("asg".to_string()),
                    sensitive: false,
                },
            );
            assert_eq!(
                stated.path, expected,
                "case {case:?}: expected the clause stated at {expected:?}, got {:?}",
                stated.path
            );
        }
    }
}
