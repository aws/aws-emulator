// SPDX-License-Identifier: CC0-1.0

//! The per-workload ROUTING another Amazon Web Services service puts on a load balancer it
//! manages: the target group one workload's traffic is forwarded to, the listener rule that
//! picks that workload out by the host it is reached at, and the certificate the listener
//! presents for that host.
//!
//! The load balancer itself is [`super::service_managed_load_balancers`]; this is what a
//! managing service adds to it for EACH workload behind it. The reasoning is the same: "for
//! the current state of a resource, describe it with the corresponding Amazon Web Services
//! service", so a rule, a target group or a certificate whose ARN a managing service reports
//! has to be the resource THIS service (or AWS Certificate Manager) holds — `DescribeRules`
//! and `DescribeTargetGroups` are what answer for it, and a second copy kept by the managing
//! service would be a resource no reader of this store can see.
//!
//! What the managing service supplies is what its own configuration decides: which listener
//! the rule goes on, the host a request for that workload carries, the port the workload
//! receives traffic on, the network it runs in and the certificate the listener is to present
//! for that host. Everything else — the ids, the ARNs, the rule's priority and the defaults a
//! target group's health check carries — is derived HERE, by the service that owns these
//! resources, so a managed rule differs from a caller's own only in who asked for it.
//!
//! LOCKING. This takes THIS store's lock for the one write and drops it before returning. The
//! managing service calls in with no guard of its own store held, so no cycle exists.

use ::std::time::SystemTime;

use crate::ops::types::{Action, HostHeaderConditionConfig, RuleCondition};

use super::{
    HealthCheckConfig, RuleRecord, TargetGroupRecord, IPV4_ADDRESS_TYPE, RULES_PER_LOAD_BALANCER,
    TARGET_GROUP_QUOTA, TRAFFIC_PORT,
};

/// The `Action$Type` of the action such a rule carries, from the modelled `ActionTypeEnum`: the
/// rule hands every request it matches to the workload's own target group.
const FORWARD_ACTION: &str = "forward";

/// The `RuleCondition$Field` the rule matches on, from that member's documented list: a
/// managed load balancer routes by HOST, which is what lets the workloads behind one share it.
const HOST_HEADER_FIELD: &str = "host-header";

/// The `Protocol` of the target group a managing service's rule forwards to, from the modelled
/// `ProtocolEnum`: the listeners such a service puts on its load balancers speak HTTPS, and the
/// connection to the workload behind it is an HTTP one.
const MANAGED_TARGET_GROUP_PROTOCOL: &str = "HTTP";

/// Its `ProtocolVersion`: "The protocol version. Specify `GRPC` to send requests to targets
/// using gRPC… The default is `HTTP1`" (`CreateTargetGroupInput$ProtocolVersion`).
const MANAGED_TARGET_GROUP_PROTOCOL_VERSION: &str = "HTTP1";

/// Its `TargetType`, from the modelled `TargetTypeEnum`: "`ip` - Targets are specified by IP
/// address", which is how a workload on an address of its own network is registered.
const MANAGED_TARGET_TYPE: &str = "ip";

/// What a managing service asks this seam for: the TARGET GROUP one workload's traffic is
/// forwarded to.
#[derive(Debug, Clone)]
pub struct ServiceManagedTargetGroupSpec {
    /// The `Name` the group is held under. The managing service derives it from the resource
    /// it manages the routing FOR, so two of them never collide.
    pub name: String,
    /// The Region the group is created in.
    pub region: String,
    /// The port the workload receives traffic on, which is the group's own port.
    pub port: i32,
    /// The `Protocol` the group speaks, from the modelled `ProtocolEnum`, and `None` to
    /// leave it at [`MANAGED_TARGET_GROUP_PROTOCOL`].
    pub protocol: Option<String>,
    /// Its `TargetType`, from the modelled `TargetTypeEnum`, and `None` to leave it at
    /// [`MANAGED_TARGET_TYPE`].
    pub target_type: Option<String>,
    /// The VPC the workload runs in, and `None` where the managing service could not resolve
    /// one — the target group then reports no `VpcId`, exactly as one created for a workload
    /// in no resolvable network does.
    pub vpc_id: Option<String>,
    /// The path the group's health check asks for, and `None` to leave it at the default
    /// every member of a managed group's health check carries
    /// ([`TargetGroupRecord::settle_health_check_http_members`]).
    pub health_check_path: Option<String>,
}

/// What a managing service asks this seam for: ONE host-based rule on a listener of a load
/// balancer it routes a workload over.
#[derive(Debug, Clone)]
pub struct ServiceManagedHostRuleSpec {
    /// The listener the rule is added to, as this service minted its ARN.
    pub listener_arn: String,
    /// The host a request for this workload carries, which is what the rule matches on.
    pub host: String,
    /// The target group the rule hands every request it matches to, as this seam minted its
    /// ARN ([`provision_service_managed_target_group`]).
    pub target_group_arn: String,
    /// The certificate the listener is to present for that host, as AWS Certificate Manager
    /// minted its ARN, and `None` for a managing service that holds none.
    pub certificate_arn: Option<String>,
}

/// What a managing service asks this seam for: the routing of ONE workload on a load balancer
/// it manages.
#[derive(Debug, Clone)]
pub struct ServiceManagedListenerRuleSpec {
    /// The listener the rule is added to, as this service minted its ARN.
    pub listener_arn: String,
    /// The Region the rule's resources are created in.
    pub region: String,
    /// The `Name` the workload's target group is held under. The managing service derives it
    /// from the resource it manages the routing FOR, so two of them never collide.
    pub target_group_name: String,
    /// The host a request for this workload carries, which is what the rule matches on.
    pub host: String,
    /// The port the workload receives traffic on, which is the target group's own port.
    pub target_port: i32,
    /// The VPC the workload runs in, and `None` where the managing service could not resolve
    /// one — the target group then reports no `VpcId`, exactly as one created for a workload
    /// in no resolvable network does.
    pub vpc_id: Option<String>,
    /// The certificate the listener is to present for that host, as AWS Certificate Manager
    /// minted its ARN, and `None` for a managing service that holds none.
    pub certificate_arn: Option<String>,
    /// The path the workload's target group is health-checked at, and `None` to leave it at the
    /// default every member of a managed group's health check carries
    /// ([`TargetGroupRecord::settle_health_check_http_members`]) — the same member
    /// [`ServiceManagedTargetGroupSpec::health_check_path`] carries, so a managing service that
    /// states a path for the workload it routes has that path on the group this creates.
    pub health_check_path: Option<String>,
}

/// What the account now holds for such a request: the two ARNs the managing service reports.
#[derive(Debug, Clone)]
pub struct ServiceManagedListenerRule {
    pub rule_arn: String,
    pub target_group_arn: String,
}

/// Create the target group and the listener rule `spec` asks for, present `spec`'s certificate
/// on that listener, and answer what the account holds for them — or `None` when this store
/// could take none of it (no Elastic Load Balancing is mounted, the listener is gone, or the
/// store already holds its quota of target groups or of that load balancer's rules), in which
/// case the managing service reports no routing rather than an ARN nothing resolves.
///
/// IDEMPOTENT over the target group's name: a spec naming a target group this store already
/// holds answers with that group and the rule already forwarding to it, so a managing service
/// that asks twice does not end up with two.
pub fn provision_service_managed_listener_rule<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    spec: &ServiceManagedListenerRuleSpec,
    now: SystemTime,
) -> Option<ServiceManagedListenerRule> {
    let state = super::service_state(engine)?;
    {
        let guard = state.lock();
        // The target group this name already stands for, if any: the managing service asked
        // for routing it has already been given.
        if let Some(arn) = guard.name_to_tg_arn.get(&spec.target_group_name).cloned() {
            let rule_arn = guard.listeners.get(&spec.listener_arn).and_then(|listener| {
                listener
                    .rules
                    .iter()
                    .find(|rule| forwards_to(rule, &arn))
                    .map(|rule| rule.arn.clone())
            })?;
            return Some(ServiceManagedListenerRule {
                rule_arn,
                target_group_arn: arn,
            });
        }
    }
    let target_group_arn = provision_service_managed_target_group(
        engine,
        &ServiceManagedTargetGroupSpec {
            name: spec.target_group_name.clone(),
            region: spec.region.clone(),
            port: spec.target_port,
            protocol: None,
            target_type: None,
            vpc_id: spec.vpc_id.clone(),
            health_check_path: spec.health_check_path.clone(),
        },
    )?;
    let rule_arn = provision_service_managed_host_rule(
        engine,
        &ServiceManagedHostRuleSpec {
            listener_arn: spec.listener_arn.clone(),
            host: spec.host.clone(),
            target_group_arn: target_group_arn.clone(),
            certificate_arn: spec.certificate_arn.clone(),
        },
        now,
    );
    let Some(rule_arn) = rule_arn else {
        // The rule the target group was created FOR could not be held, so the group routes
        // nothing: it goes back rather than being left in the account with no rule naming it.
        release_service_managed_target_group(engine, &target_group_arn);
        return None;
    };
    Some(ServiceManagedListenerRule {
        rule_arn,
        target_group_arn,
    })
}

/// Create the target group `spec` asks for and answer its ARN — or `None` when this store
/// could not take it (no Elastic Load Balancing is mounted, or it already holds its quota of
/// target groups), in which case the managing service reports no target group rather than an
/// ARN nothing resolves.
///
/// IDEMPOTENT over the name: a spec naming a group this store already holds answers with that
/// group, exactly as `CreateTargetGroup` answers a repeat of itself.
pub fn provision_service_managed_target_group<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    spec: &ServiceManagedTargetGroupSpec,
) -> Option<String> {
    let state = super::service_state(engine)?;
    let mut guard = state.lock();
    if let Some(arn) = guard.name_to_tg_arn.get(&spec.name) {
        return Some(arn.clone());
    }
    // The store's own bound, enforced before anything is stored, exactly as the create
    // enforces it: past it this account holds no further target group, whoever asked for one.
    if guard.target_groups.len() >= TARGET_GROUP_QUOTA {
        return None;
    }
    let protocol = spec
        .protocol
        .clone()
        .unwrap_or_else(|| MANAGED_TARGET_GROUP_PROTOCOL.to_string());
    let target_group_id = guard.mint_id();
    let target_group_arn = ::emulator_server::emulator_arn(
        super::SERVICE_NAMESPACE,
        &spec.region,
        &format!("targetgroup/{}/{target_group_id}", spec.name),
    );
    let mut group = TargetGroupRecord {
        arn: target_group_arn.clone(),
        name: spec.name.clone(),
        protocol: Some(protocol.clone()),
        protocol_version: Some(MANAGED_TARGET_GROUP_PROTOCOL_VERSION.to_string()),
        port: Some(spec.port),
        vpc_id: spec.vpc_id.clone(),
        target_type: spec
            .target_type
            .clone()
            .unwrap_or_else(|| MANAGED_TARGET_TYPE.to_string()),
        ip_address_type: Some(IPV4_ADDRESS_TYPE.to_string()),
        health_check: HealthCheckConfig {
            protocol: Some(protocol),
            path: spec.health_check_path.clone(),
            ..managed_health_check()
        },
        ..TargetGroupRecord::default()
    };
    // Every member a create fills in for a request that named none is filled in here too, so a
    // managed target group reads back exactly as a caller's own does.
    group.settle_health_check_http_members();
    guard
        .name_to_tg_arn
        .insert(spec.name.clone(), target_group_arn.clone());
    guard
        .target_groups
        .insert(target_group_arn.clone(), group);
    Some(target_group_arn)
}

/// Add the host-based rule `spec` asks for to its listener, present `spec`'s certificate on
/// that listener, and answer the rule's ARN — or `None` when this store could not take it (no
/// Elastic Load Balancing is mounted, the listener is gone, or its load balancer already holds
/// its quota of rules).
pub fn provision_service_managed_host_rule<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    spec: &ServiceManagedHostRuleSpec,
    now: SystemTime,
) -> Option<String> {
    let state = super::service_state(engine)?;
    let mut guard = state.lock();
    let load_balancer_arn = guard
        .listeners
        .get(&spec.listener_arn)
        .map(|listener| listener.load_balancer_arn.clone())?;
    // The rule this host and this target group already stand for, if any: the managing service
    // asked for routing it has already been given.
    if let Some(held) = guard.listeners.get(&spec.listener_arn).and_then(|listener| {
        listener
            .rules
            .iter()
            .find(|rule| forwards_to(rule, &spec.target_group_arn) && matches_host(rule, &spec.host))
            .map(|rule| rule.arn.clone())
    }) {
        return Some(held);
    }
    // The store's own bound, enforced before anything is stored, exactly as `CreateRule`
    // enforces it: past it this load balancer holds no further rule, whoever asked for one.
    if guard.rule_count_of_load_balancer(&load_balancer_arn) >= RULES_PER_LOAD_BALANCER {
        return None;
    }
    let rule_id = guard.mint_id();
    let listener = guard.listeners.get_mut(&spec.listener_arn)?;
    // "Rules are evaluated in priority order, from the lowest value to the highest value": each
    // workload's rule is added after the ones already on the listener, so the order they were
    // created in is the order requests are matched in.
    let priority = i32::try_from(listener.rules.len()).unwrap_or_default() + 1;
    let rule_arn = listener.rule_arn(&rule_id);
    listener.rules.push(RuleRecord {
        arn: rule_arn.clone(),
        priority,
        conditions: vec![host_header_condition(&spec.host)],
        actions: vec![forward_action(&spec.target_group_arn)],
        ..RuleRecord::default()
    });
    // The certificate the listener presents for that host sits in its certificate LIST, which
    // is where a listener serving several hosts under several certificates carries them: the
    // default certificate is the one a create or a modification set, and a managed listener
    // was created with none.
    if let Some(certificate_arn) = spec.certificate_arn.clone() {
        if !listener.list_certificate_arns.contains(&certificate_arn) {
            listener.list_certificate_arns.push(certificate_arn);
        }
    }
    // A load balancer routes to every target group one of its rules forwards to, so the
    // association that target group reports follows this rule — and with it the start of its
    // health checks, exactly as `CreateRule` records it.
    guard.associate_target_group(&spec.target_group_arn, &load_balancer_arn, now);
    Some(rule_arn)
}

/// Release the routing `rule_arn` and `target_group_arn` name, and take `certificate_arn` off
/// the listener's certificate list — the exact reverse of the provision above, for a managing
/// service whose workload is no longer behind the load balancer.
///
/// Answers whether this store held the rule.
pub fn release_service_managed_listener_rule<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    rule_arn: &str,
    target_group_arn: &str,
    certificate_arn: Option<&str>,
) -> bool {
    let released = release_service_managed_host_rule(engine, rule_arn, certificate_arn);
    release_service_managed_target_group(engine, target_group_arn);
    released
}

/// Take the rule `rule_arn` names off the listener holding it, with `certificate_arn` off that
/// listener's certificate list, and answer whether this store held the rule.
pub fn release_service_managed_host_rule<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    rule_arn: &str,
    certificate_arn: Option<&str>,
) -> bool {
    let Some(state) = super::service_state(engine) else {
        return false;
    };
    let mut guard = state.lock();
    let mut released = false;
    for listener in guard.listeners.values_mut() {
        let before = listener.rules.len();
        listener.rules.retain(|rule| rule.arn != rule_arn);
        released |= listener.rules.len() != before;
        if let Some(certificate_arn) = certificate_arn {
            listener
                .list_certificate_arns
                .retain(|held| held != certificate_arn);
        }
    }
    if released {
        // The rule is the caller's own to delete no longer: a delete of it afterwards asks for
        // something this release already performed ([`super::cascaded_releases`]).
        guard.cascaded_releases.record(rule_arn);
    }
    released
}

/// Release the target group `target_group_arn` names, and answer whether this store held it.
///
/// Called once nothing forwards to it any more — the rule or the listener naming it having
/// been released first — so no reader is left with an action naming a group that is gone.
pub fn release_service_managed_target_group<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    target_group_arn: &str,
) -> bool {
    let Some(state) = super::service_state(engine) else {
        return false;
    };
    let mut guard = state.lock();
    match guard.target_groups.remove(target_group_arn) {
        Some(group) => {
            guard.name_to_tg_arn.remove(&group.name);
            true
        }
        None => false,
    }
}

/// Whether `rule` hands the requests it matches to the target group `target_group_arn`.
fn forwards_to(rule: &RuleRecord, target_group_arn: &str) -> bool {
    rule.actions
        .iter()
        .any(|action| action.target_group_arn.as_deref() == Some(target_group_arn))
}

/// Whether `rule` matches on the host `host`.
fn matches_host(rule: &RuleRecord, host: &str) -> bool {
    rule.conditions.iter().any(|condition| {
        condition
            .values
            .as_ref()
            .is_some_and(|values| values.iter().any(|value| value == host))
    })
}

/// The action a managed rule or a managed listener's default hands every request it matches
/// to: the workload's own target group.
pub(super) fn forward_action(target_group_arn: &str) -> Action {
    Action {
        r#type: FORWARD_ACTION.to_string(),
        target_group_arn: Some(target_group_arn.to_string()),
        ..Action::default()
    }
}

/// The one condition such a rule matches on: the host the workload is reached at, under both
/// spellings the model gives that field, so a read of the rule answers it as `CreateRule`
/// would have stored it.
fn host_header_condition(host: &str) -> RuleCondition {
    RuleCondition {
        field: Some(HOST_HEADER_FIELD.to_string()),
        values: Some(vec![host.to_string()]),
        host_header_config: Some(HostHeaderConditionConfig {
            values: Some(vec![host.to_string()]),
            regex_values: None,
        }),
        ..RuleCondition::default()
    }
}

/// The health check a managed target group carries: the documented default of every member for
/// an HTTP target group whose request named none, which is what a managing service — which
/// names none of them — leaves the group at.
///
/// The spans and counts are the sentences `CreateTargetGroupInput` carries for an HTTP target
/// group (`smithy_query(query="doc",shape="CreateTargetGroupInput",member="<Member>")`): the
/// probe speaks the group's own protocol at its traffic port, every 30 seconds, and the two
/// thresholds are 5 — the path and the matcher being filled in by
/// [`TargetGroupRecord::settle_health_check_http_members`] beside them.
fn managed_health_check() -> HealthCheckConfig {
    HealthCheckConfig {
        // "Indicates whether health checks are enabled. … The default is `true`."
        enabled: true,
        protocol: Some(MANAGED_TARGET_GROUP_PROTOCOL.to_string()),
        // "If the protocol is HTTP, HTTPS, … the default is `traffic-port`."
        port: Some(TRAFFIC_PORT.to_string()),
        path: None,
        // "If the target group protocol is … HTTP or HTTPS, the default is 30 seconds."
        //
        // A default the service itself materialised rather than a cadence a caller asked for,
        // so the checks of this group's registrations come at the span this emulator settles a
        // transition of its own in ([`crate::state::target_health::health_check_interval`]).
        interval_asked_for: false,
        interval_seconds: 30,
        // A recorded `CreateTargetGroup` of an HTTP target group answers 5, which is the
        // contract where the member's own sentence disagrees with it — the same reading
        // [`crate::ops::create_target_group`] takes of this default.
        timeout_seconds: 5,
        // "The number of consecutive health check successes required before considering a
        // target healthy. … the default is 5."
        healthy_threshold: 5,
        // "The number of consecutive health check failures required before considering a
        // target unhealthy. … the default is 5."
        unhealthy_threshold: 5,
        matcher: None,
    }
}
