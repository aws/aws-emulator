// SPDX-License-Identifier: CC0-1.0

//! The infrastructure a gateway manages FOR ONE ROUTE: the listener rule that picks the
//! route's service out of the traffic its gateway's load balancer carries, the target group
//! that rule forwards to, the certificate the listener presents for the host the route is
//! reached at, the ingress rule the gateway manages on the service's own security group, and
//! the URL all of it is reached at.
//!
//! # What a route owes
//!
//! `GatewayRoute` is "the association between a service and a gateway and the service-specific
//! infrastructure that the gateway manages for the service's revisions", and
//! `GatewayRouteAlbResources` is "the Application Load Balancer resources that a gateway
//! manages for a route": beside the load balancer the whole gateway shares
//! ([`super::infrastructure`]) each route has resources of its OWN —
//!
//! * `listenerRuleArn`, "the ARN of the listener rule for production traffic", which is what
//!   sends the requests for this route's service to that service and not to another behind the
//!   same shared load balancer;
//! * `acmCertificateArn`, "the ARN of the Amazon Web Services Certificate Manager
//!   certificate", which is what the gateway's HTTPS listener presents for the host this route
//!   is reached at — the LOAD BALANCER's own, since that host is the name it publishes, so the
//!   certificate is obtained and released with it ([`super::infrastructure`]) and every route
//!   carried over it reports that one;
//! * `serviceSecurityGroupArn`, "the ARN of the service security group in which the gateway
//!   manages the ingress rule for this route" — the group the service's own tasks run under,
//!   with the rule that admits the load balancer's traffic to the port the route targets;
//!
//! and the route itself reports `serviceUrl`, "the URL for accessing the service, including the
//! `https://` scheme".
//!
//! # Where those resources LIVE
//!
//! Not here, for the same reason the load balancer does not: "for the current state of a
//! resource, describe it with the corresponding Amazon Web Services service (Elastic Load
//! Balancing, Amazon EC2, or Amazon Web Services Certificate Manager)". So each one is created
//! through the writer seam of the service that OWNS it — the listener rule and its target group
//! through Elastic Load Balancing's
//! ([`::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::provision_service_managed_listener_rule`])
//! and the ingress rule through Amazon EC2's own rule writer — so every ARN a route reports is
//! one that service's own read answers for. Nothing is created on an engine that holds none of
//! those stores: the route then reports the resources that do exist and no ARN nothing
//! resolves.
//!
//! # The HOST the route is reached at
//!
//! A gateway of this type routes by HOST ("shared Application Load Balancers with host-based
//! routing"). This emulator publishes ONE name per load balancer — the name Elastic Load
//! Balancing's own form gives it, beside the address a client dials it at
//! (`LoadBalancer$DNSName`) — so that one name is the host every route of a gateway is reached
//! at: each route's rule matches it and the load balancer's certificate covers it. So the routes
//! of ONE gateway are NOT told apart by host here, and the rules on its listener are evaluated in
//! priority order, the first match winning; what each route's own rule gives it is the target
//! group its traffic is forwarded to and the ARN the route reports for it.
//!
//! `serviceUrl` is a different question from either, because it is the one value a CLIENT is
//! handed and dialled: "the URL for accessing the service, including the `https://` scheme". A URL
//! this emulator hands a caller to come back to has to lead back to this emulator, so the host it
//! carries is an address this process ANSWERS ON — the `host:port` of the socket Elastic Load
//! Balancing opened for the gateway's load balancer where it has one
//! ([`::service_common::data_plane_addressing::authority_names_a_bound_socket`], the workspace's
//! one reading of that question), and otherwise the address this emulator itself is reached at
//! ([`route_service_url`]). A name minted over a zone of this emulator's own is never published
//! here: nothing of this process answers at it, so a client that read it and opened a connection
//! would reach nothing at all.
//!
//! # LOCK ORDER
//!
//! The pass takes THIS store's lock, releases it, writes the other services' stores through
//! their own seams, and then takes this one's again to record what they created — so no two
//! store locks are ever held at once here, the same contract [`super::infrastructure`] keeps.

use ::std::time::SystemTime;

use ::service_com_amazonaws_ec2_amazonec2::state as ec2;
use ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;

use super::super::GATEWAY_ROUTE_ACTIVE;
use super::{ComAmazonawsEcsAmazonec2containerservicev20141113State, GATEWAY_LISTENER_PORT};

/// The scheme `GatewayRoute$serviceUrl` carries — "the URL for accessing the service, including
/// the `https://` scheme" — which is the one protocol a gateway of this type serves
/// (`HostSharedAlbConfiguration$protocol`: "The protocol for the load balancer listener is
/// `HTTPS`. No other protocol is supported").
const SERVICE_URL_SCHEME: &str = "https://";

/// The prefix of the `Name` the target group a gateway manages for one route is held under in
/// Elastic Load Balancing, with the route's own id after it.
///
/// A target group's name is its own ("the name must be unique per Region per account"), and this
/// one is not a value any request carries: the gateway allocated the group, so the name is
/// derived from the ROUTE it carries traffic for.
const ROUTE_TARGET_GROUP_NAME_PREFIX: &str = "ecs-gwr-";

/// How many characters of the route's id that name carries: the first group of the identifier
/// this service mints for a route, which is the group its counter is spelled in, so two routes
/// of one account never derive one name.
const ROUTE_ID_NAME_WIDTH: usize = 8;

/// The protocol the gateway's own ingress rule on a service's security group names, as Amazon
/// EC2 spells TCP in `IpPermission$IpProtocol`.
const TCP_PROTOCOL: &str = "tcp";

/// The resources a gateway has created for ONE route, each held as the ARN or the id the
/// service that owns it minted — so a route read reports what those services hold.
#[derive(Debug, Clone, Default)]
pub struct GatewayRouteManagedResources {
    /// The load balancer of the gateway these resources sit on, so a route whose gateway has
    /// since allocated another is told from one that has not.
    pub load_balancer_arn: String,
    /// `GatewayRoute$serviceUrl`: the URL the route's service is reached at, published at an
    /// address this emulator answers on ([`route_service_url`]).
    pub service_url: String,
    /// `GatewayRouteAlbResources$listenerRuleArn`, and `None` where Elastic Load Balancing
    /// could hold no rule for the route.
    pub listener_rule_arn: Option<String>,
    /// The target group that rule forwards to, held so it is released with the rule. A route
    /// reports it through no member of its own — `GatewayRouteAlbResources` declares none — but
    /// it is the resource the rule's own action names.
    pub target_group_arn: Option<String>,
    /// `GatewayRouteAlbResources$serviceSecurityGroupArn`: the ARN of the group the gateway
    /// manages this route's ingress rule in, and `None` where the service runs under no group
    /// Amazon EC2 holds.
    pub service_security_group_arn: Option<String>,
    /// The ingress rules the gateway created in that group, held so they are revoked with the
    /// route.
    pub service_ingress_rule_ids: Vec<String>,
}

/// A route's resources the state OWES: which route it is for and everything this store holds
/// about what has to be created, read off this store before the services that own those
/// resources are written.
#[derive(Debug, Clone)]
struct OwedRouteResources {
    key: super::super::GatewayRouteKey,
    region: String,
    /// The load balancer the gateway has allocated, and the listener on it the rule goes on.
    load_balancer_arn: String,
    listener_arn: Option<String>,
    /// The group the load balancer's traffic leaves, which is what the service's own ingress
    /// rule admits.
    load_balancer_security_group: Option<String>,
    /// The certificate that load balancer's listener presents, which the rule's own host is
    /// covered by ([`super::GatewayManagedAlb::certificate_arn`]).
    certificate_arn: Option<String>,
    /// The `Name` the route's target group is held under.
    target_group_name: String,
    /// The groups the route's service runs its tasks under, the first of which is the one the
    /// gateway manages the ingress rule in.
    service_security_groups: Vec<String>,
    /// The subnets those tasks run in, which is what the target group's VPC is read off.
    service_subnets: Vec<String>,
    /// The port the route targets on the service — the container port the connector's named
    /// port mapping declares — and the gateway's own listener port for a service whose revision
    /// declares no such mapping.
    target_port: i32,
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// The routes this account holds that are carrying traffic and have no resources of their
    /// own yet, in route-key order so a pass over several of them is deterministic.
    ///
    /// A route is owed its resources from the instant it reports itself created
    /// ([`GATEWAY_ROUTE_ACTIVE`]) — the gateway creates them as part of that work, which is
    /// what the route's `CREATE_IN_PROGRESS` status is — and a route whose gateway has
    /// allocated no load balancer yet is owed none, since there is no listener to rule on. A
    /// route whose record names a load balancer its gateway no longer has was taken off by
    /// [`Self::gateway_route_resources_to_release`] before this is read, so it is owed its
    /// resources on the gateway's current one.
    fn gateway_route_resources_owed(&self) -> Vec<OwedRouteResources> {
        let mut owed: Vec<OwedRouteResources> = Vec::new();
        for ((gateway_name, _, port_name), route) in &self.gateway_routes {
            if route.status != GATEWAY_ROUTE_ACTIVE {
                continue;
            }
            if route.managed_resources.is_some() {
                continue;
            }
            let Some(gateway) = self.gateways.get(gateway_name) else {
                continue;
            };
            let Some(alb) = gateway.managed_albs.first() else {
                continue;
            };
            let service = self
                .services
                .values()
                .find(|service| service.arn == route.service_arn);
            let network = service.and_then(|service| service.network_configuration.clone());
            let awsvpc = network.and_then(|network| network.awsvpc_configuration);
            owed.push(OwedRouteResources {
                key: (
                    gateway_name.clone(),
                    route.service_arn.clone(),
                    port_name.clone(),
                ),
                region: super::super::cluster_region_of_arn(&route.cluster_arn).to_string(),
                load_balancer_arn: alb.load_balancer_arn.clone(),
                listener_arn: alb.listener_arn.clone(),
                load_balancer_security_group: alb.security_group.clone(),
                certificate_arn: alb.certificate_arn.clone(),
                target_group_name: route_target_group_name(&route.arn),
                service_security_groups: awsvpc
                    .as_ref()
                    .and_then(|configuration| configuration.security_groups.clone())
                    .unwrap_or_default(),
                service_subnets: awsvpc
                    .map(|configuration| configuration.subnets)
                    .unwrap_or_default(),
                // The port the connector named on the service, as the revision it deploys
                // declares it: `GatewayRouteSummary$serviceContainerPortName` is "the task
                // definition container port name that the route targets on the service", so
                // the port the gateway forwards to is that mapping's own container port.
                target_port: service
                    .and_then(|service| {
                        let revision = self.task_definitions.get(service.task_definition.as_ref()?)?;
                        super::super::named_port_mapping(revision, port_name)
                            .map(|(_, port)| port)
                    })
                    .unwrap_or(GATEWAY_LISTENER_PORT),
            });
        }
        owed.sort_by(|left, right| left.key.cmp(&right.key));
        owed
    }

    /// Take off this store the resources of every route that no longer reports them, and answer
    /// them for release: the ones a route that is GONE left behind, and the ones a route still
    /// here holds on a load balancer its gateway no longer has.
    ///
    /// The records go here, under this store's own lock, so a reader that follows reports the
    /// route as having none the instant the release is owed; the resources themselves are
    /// released by the pass below, with this lock dropped. A route whose record is taken off
    /// here is owed resources on the gateway's current load balancer by
    /// [`Self::gateway_route_resources_owed`], which is read after this.
    fn gateway_route_resources_to_release(&mut self) -> Vec<GatewayRouteManagedResources> {
        let mut released = ::std::mem::take(&mut self.gateway_route_resources_awaiting_release);
        let stale: Vec<super::super::GatewayRouteKey> = self
            .gateway_routes
            .iter()
            .filter(|((gateway_name, _, _), route)| {
                let Some(held) = route.managed_resources.as_ref() else {
                    return false;
                };
                self.gateways
                    .get(gateway_name)
                    .and_then(|gateway| gateway.managed_albs.first())
                    .is_none_or(|alb| alb.load_balancer_arn != held.load_balancer_arn)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in stale {
            if let Some(route) = self.gateway_routes.get_mut(&key) {
                if let Some(held) = route.managed_resources.take() {
                    released.push(held);
                }
            }
        }
        released
    }

    /// Record on its route the resources that were just created for it.
    ///
    /// Nothing is recorded for a route this store no longer holds, or one that has been given
    /// resources while this write was being made: the caller then releases what it created
    /// rather than leaving resources no route reports.
    fn record_gateway_route_resources(
        &mut self,
        key: &super::super::GatewayRouteKey,
        resources: GatewayRouteManagedResources,
    ) -> bool {
        let Some(route) = self.gateway_routes.get_mut(key) else {
            return false;
        };
        if route.managed_resources.is_some() {
            return false;
        }
        route.managed_resources = Some(resources);
        true
    }

    /// Queue for release the resources the route `removed` had, for a route whose own record
    /// has just been taken away ([`super::super::GatewayRouteRecord`]).
    ///
    /// The route is gone, so this is what is left to release them by: the entries are held here
    /// until the pass below releases the resources themselves.
    pub(crate) fn release_gateway_route_resources_of(
        &mut self,
        removed: &mut super::super::GatewayRouteRecord,
    ) {
        if let Some(resources) = removed.managed_resources.take() {
            self.gateway_route_resources_awaiting_release.push(resources);
        }
    }
}

/// The `Name` the target group a gateway manages for the route `route_arn` is held under.
fn route_target_group_name(route_arn: &str) -> String {
    let id: String = route_arn
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(ROUTE_ID_NAME_WIDTH)
        .collect();
    format!("{ROUTE_TARGET_GROUP_NAME_PREFIX}{id}")
}

/// Create and release the per-route infrastructure the gateways of this account owe, as of
/// `now`.
///
/// Called with NO guard of this store held, by the pass that creates the load balancers those
/// resources sit on ([`super::settle_gateway_infrastructure`]): it takes this store's lock
/// itself and releases it before the other services' stores are written (see the module's LOCK
/// ORDER note).
///
/// Both halves are owed to the CLOCK rather than to the caller: the resources are owed from the
/// instant the route reports itself created, and the release from the instant the route is
/// gone — each of them true at this instant whether or not anybody called.
///
/// `reached` is the address this emulator is REACHED at, read by the caller that holds the
/// request ([`super::settle_gateway_infrastructure`]): the address a route is published at for a
/// gateway whose load balancer this emulator could open no socket of its own for (see the
/// module's note on the host a route is reached at).
pub async fn settle_gateway_route_resources<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    reached: &str,
    now: SystemTime,
) {
    let Some(state) = super::super::service_state(engine) else {
        return;
    };
    let (released, owed) = {
        let mut store = state.lock();
        // The release is read FIRST: it takes off a route the record of resources that are no
        // longer the gateway's, which is what leaves that route owed resources below.
        let released = store.gateway_route_resources_to_release();
        (released, store.gateway_route_resources_owed())
    };
    if owed.is_empty() && released.is_empty() {
        return;
    }
    // What nothing routes to any more goes FIRST, so an account at a quota can allocate for the
    // route that has just come into being.
    for resources in &released {
        release_route_resources(engine, resources);
    }
    for wanted in &owed {
        let Some(created) = provision_route_resources(engine, wanted, reached, now) else {
            continue;
        };
        let recorded = state
            .lock()
            .record_gateway_route_resources(&wanted.key, created.clone());
        if !recorded {
            // The route it was created for is gone, or has been given resources since: what was
            // created is released rather than left with nothing reporting it.
            release_route_resources(engine, &created);
        }
    }
}

/// Create ONE route's resources — its target group and listener rule in Elastic Load Balancing
/// and its ingress rule in Amazon EC2's inventory — and answer what those services now hold, or
/// `None` when there is no load balancer of this emulator's to publish the route at.
///
/// The CERTIFICATE is not among them: it covers the host the load balancer publishes, so it is
/// obtained and released with that load balancer ([`super::infrastructure`]) and merely presented
/// on the listener here.
///
/// `reached` is the address this emulator is reached at, which is the address the route is
/// published at for a load balancer this emulator could open no socket of its own for
/// ([`route_service_url`]).
fn provision_route_resources<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    wanted: &OwedRouteResources,
    reached: &str,
    now: SystemTime,
) -> Option<GatewayRouteManagedResources> {
    let published = published_load_balancer_address(engine, &wanted.load_balancer_arn)?;
    // The rule that picks this route's service out of the traffic the shared load balancer
    // carries, and the target group it forwards to.
    let routing = wanted.listener_arn.as_ref().and_then(|listener_arn| {
        elb::provision_service_managed_listener_rule(
            engine,
            &elb::ServiceManagedListenerRuleSpec {
                listener_arn: listener_arn.clone(),
                region: wanted.region.clone(),
                target_group_name: wanted.target_group_name.clone(),
                host: published.name.clone(),
                target_port: wanted.target_port,
                vpc_id: super::super::vpc_of_subnets(engine, &wanted.service_subnets),
                certificate_arn: wanted.certificate_arn.clone(),
                // A gateway states no health-check path for the routes it carries, so the group
                // it creates keeps the default every member of a managed group's health check
                // carries.
                health_check_path: None,
            },
            now,
        )
    });
    // The ingress rule the gateway manages in the service's own security group, which is what
    // lets the load balancer reach the port the route targets.
    let (service_security_group_arn, service_ingress_rule_ids) =
        manage_service_ingress(engine, wanted);
    Some(GatewayRouteManagedResources {
        load_balancer_arn: wanted.load_balancer_arn.clone(),
        service_url: route_service_url(&published.dialled, reached),
        listener_rule_arn: routing.as_ref().map(|routing| routing.rule_arn.clone()),
        target_group_arn: routing.map(|routing| routing.target_group_arn),
        service_security_group_arn,
        service_ingress_rule_ids,
    })
}

/// Give back one route's resources: the listener rule with its target group, and the ingress rule
/// the gateway managed on the service's own group.
///
/// The certificate the listener presents stays: it is the LOAD BALANCER's, covering the host that
/// load balancer publishes, and the other routes carried over it are still reached under it — so
/// it goes when the load balancer does ([`super::infrastructure`]) and not when one route over it
/// does.
fn release_route_resources<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    resources: &GatewayRouteManagedResources,
) {
    if let Some(rule_arn) = &resources.listener_rule_arn {
        elb::release_service_managed_listener_rule(
            engine,
            rule_arn,
            resources.target_group_arn.as_deref().unwrap_or_default(),
            None,
        );
    }
    if !resources.service_ingress_rule_ids.is_empty() {
        if let Some(state) = ec2::service_state(engine) {
            let _revoked = state
                .lock()
                .remove_security_group_rules(&resources.service_ingress_rule_ids);
        }
    }
}

/// The two forms of the address a load balancer of this account publishes: the NAME it is
/// published under and the value a client DIALS.
pub(super) struct PublishedLoadBalancer {
    /// `LoadBalancer$DNSName` as Elastic Load Balancing's own form spells it — a name, which is
    /// what a host-based rule matches and what a certificate covers.
    pub(super) name: String,
    /// The value the control plane publishes for it, which is the address a client opens a
    /// connection to.
    pub(super) dialled: String,
}

/// What Elastic Load Balancing publishes for the load balancer `load_balancer_arn` names, and
/// `None` where that service holds none — there is then no host to publish the route at.
pub(super) fn published_load_balancer_address<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    load_balancer_arn: &str,
) -> Option<PublishedLoadBalancer> {
    let state = elb::service_state(engine)?;
    let store = state.lock();
    let held = store.load_balancers.get(load_balancer_arn)?;
    let dialled = if held.dns_name.is_empty() {
        held.published_host.clone()
    } else {
        held.dns_name.clone()
    };
    let name = if held.published_host.is_empty() {
        dialled.clone()
    } else {
        held.published_host.clone()
    };
    Some(PublishedLoadBalancer { name, dialled })
}

/// `GatewayRoute$serviceUrl` for a route carried over a load balancer published at
/// `published_address`, on an emulator reached at `reached`.
///
/// The member is "the URL for accessing the service, including the `https://` scheme": the one
/// value a client is handed for the service behind the gateway, which that client OPENS A
/// CONNECTION to. So the host it carries is an address THIS PROCESS answers on:
///
/// * the address the gateway's load balancer is published at, where that address is the
///   `host:port` of a socket of this emulator
///   ([`::service_common::data_plane_addressing::authority_names_a_bound_socket`], the one reading
///   of whether a published address is dialable, applied here exactly as it is wherever such a
///   value is read back) — the socket Elastic Load Balancing opened for it, which is where that
///   load balancer's listeners answer;
/// * else the address this emulator itself is REACHED at, for a load balancer this emulator could
///   open no socket for: its published `DNSName` is then the name Elastic Load Balancing's own
///   form minted for it, and no listener of this process answers at that name, so publishing it
///   would hand the client an address that resolves to nothing of this emulator's.
///
/// An emulator that is reached at no address of its own leaves the published address standing:
/// there is then no address of this process to hand out at all.
fn route_service_url(published_address: &str, reached: &str) -> String {
    let dialable = ::service_common::data_plane_addressing::authority_names_a_bound_socket(
        published_address,
    );
    let host = match dialable || reached.is_empty() {
        true => published_address,
        false => reached,
    };
    format!("{SERVICE_URL_SCHEME}{host}")
}

/// Manage the gateway's ingress rule in the security group the route's service runs under, and
/// answer that group's ARN with the rules the gateway created in it.
///
/// `GatewayRouteAlbResources$serviceSecurityGroupArn` is "the ARN of the service security group
/// in which the gateway manages the ingress rule for this route", so the group is the SERVICE's
/// own: the one its `awsvpcConfiguration` names, and — for a service whose configuration names
/// none — the default group of the VPC its tasks run in, which is the group an elastic network
/// interface with no group of its own is placed in. What the gateway manages in it is the rule
/// admitting its load balancer's traffic to the port the route targets. A service that runs in
/// no network the inventory holds leaves both halves empty: the gateway manages a rule in no
/// group, so the route reports no ARN for one.
fn manage_service_ingress<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    wanted: &OwedRouteResources,
) -> (Option<String>, Vec<String>) {
    let Some(state) = ec2::service_state(engine) else {
        return (None, Vec::new());
    };
    let mut store = state.lock();
    let named = wanted
        .service_security_groups
        .iter()
        .find(|group| store.security_groups.contains_key(group.as_str()))
        .cloned();
    let Some(group_id) = named.or_else(|| {
        let vpc_id = wanted.service_subnets.iter().find_map(|subnet| {
            store
                .subnets
                .get(subnet.as_str())
                .and_then(|held| held.vpc_id.clone())
        })?;
        store.security_group_id_for_name(&vpc_id, ec2::DEFAULT_SECURITY_GROUP_NAME)
    }) else {
        return (None, Vec::new());
    };
    let arn = store
        .security_groups
        .get(group_id.as_str())
        .and_then(|held| held.security_group_arn.clone());
    // The rule names the load balancer's own group as the source where the gateway created one,
    // so only that load balancer's traffic is admitted; where the account supplied the group the
    // load balancer runs under, the gateway still admits it by naming it.
    let Some(source) = wanted.load_balancer_security_group.clone() else {
        return (arn, Vec::new());
    };
    let rule_ids = store.insert_security_group_rules(
        &group_id,
        false,
        &gateway_ingress_permission(&source, wanted.target_port),
        &[],
        // The gateway asked for this rule, not the account: the bytes a request brought are
        // what this store charges a caller for, and nothing here came from one.
        false,
        &wanted.region,
    );
    (arn, rule_ids)
}

/// The inbound rule the gateway manages in a service's security group: the port the route
/// targets, admitted from the group the gateway's load balancer runs under.
fn gateway_ingress_permission(
    source_group: &str,
    target_port: i32,
) -> ::service_com_amazonaws_ec2_amazonec2::ops::types::IpPermission {
    use ::service_com_amazonaws_ec2_amazonec2::ops::types as ec2_types;

    ec2_types::IpPermission {
        ip_protocol: Some(TCP_PROTOCOL.to_string()),
        from_port: Some(target_port),
        to_port: Some(target_port),
        user_id_group_pairs: Some(vec![ec2_types::UserIdGroupPair {
            description: Some("Managed by Amazon ECS for a gateway route".to_string()),
            group_id: Some(source_group.to_string()),
            ..ec2_types::UserIdGroupPair::default()
        }]),
        ..ec2_types::IpPermission::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address this emulator is reached at in the rows below — the front door a caller of
    /// this process addressed, which is what a route is published at where the gateway's load
    /// balancer has no socket of its own.
    const REACHED: &str = "127.0.0.1:9297";

    /// RULE: `GatewayRoute$serviceUrl` is the `https://` URL of an address THIS PROCESS answers
    /// on — the `host:port` of the socket the gateway's load balancer is served at where its
    /// published address names one, and otherwise the address this emulator itself is reached
    /// at. A host nothing of this emulator listens at is never published, because a client that
    /// reads the member opens a connection to it.
    ///
    /// The rows differ along what the rule generalises over: the FORM of the address Elastic
    /// Load Balancing publishes for the load balancer — a socket of this emulator in each of the
    /// spellings its bind takes (an IPv4 loopback literal, another address of that interface, the
    /// loopback name, a bracketed IPv6 literal), a name this emulator minted over a zone of its
    /// own for either scheme, a name in the zone Elastic Load Balancing publishes its own
    /// addresses in, an address of this interface carrying NO port (which a client would dial on
    /// the scheme's default rather than on the load balancer's own socket), and no published
    /// address at all — plus the one deployment that has no address of its own to publish.
    #[test]
    fn a_route_is_published_at_an_address_this_emulator_answers_on() {
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a loopback socket",
                "127.0.0.1:41234",
                REACHED,
                "https://127.0.0.1:41234",
            ),
            (
                "another address of the loopback interface",
                "127.0.0.9:38112",
                REACHED,
                "https://127.0.0.9:38112",
            ),
            (
                "the loopback name with the socket's port",
                "localhost:39355",
                REACHED,
                "https://localhost:39355",
            ),
            (
                "a bracketed IPv6 loopback socket",
                "[::1]:8443",
                REACHED,
                "https://[::1]:8443",
            ),
            (
                "the name minted for an internal load balancer",
                "internal-ecs-gw-00000001-7796352623.us-west-2.elb.localhost",
                REACHED,
                "https://127.0.0.1:9297",
            ),
            (
                "the name minted for an internet-facing load balancer",
                "ecs-gw-00000002-1831204657.eu-west-1.elb.localhost",
                "198.51.100.7:8443",
                "https://198.51.100.7:8443",
            ),
            (
                "a name in the zone Elastic Load Balancing publishes its own addresses in",
                "ecs-gw-00000003-99.us-west-2.elb.amazonaws.com",
                REACHED,
                "https://127.0.0.1:9297",
            ),
            (
                "an address of this interface carrying no port",
                "127.0.0.1",
                REACHED,
                "https://127.0.0.1:9297",
            ),
            ("no published address at all", "", REACHED, "https://127.0.0.1:9297"),
            (
                "an emulator with no address of its own to publish",
                "internal-ecs-gw-00000004-5120.us-west-2.elb.localhost",
                "",
                "https://internal-ecs-gw-00000004-5120.us-west-2.elb.localhost",
            ),
        ];
        for (case, published, reached, expected) in rows {
            let answered = route_service_url(published, reached);
            assert_eq!(
                &answered, expected,
                "case {case:?}: expected the route published at {published:?} on an emulator \
                 reached at {reached:?} to report {expected:?}, got {answered:?}"
            );
            assert!(
                answered.starts_with(SERVICE_URL_SCHEME),
                "case {case:?}: expected the URL to carry the https:// scheme, got {answered:?}"
            );
        }
    }
}
