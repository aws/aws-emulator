// SPDX-License-Identifier: CC0-1.0

//! The INGRESS INFRASTRUCTURE an Express service is published behind: the Application Load
//! Balancer its cluster's Express services share, the listener on it, the target group one
//! Express service's traffic is forwarded to and the rule that picks that service out of the
//! traffic the shared balancer carries.
//!
//! # The rule this module implements
//!
//! `CreateExpressGatewayService` "provisions and configures Application Load Balancers, target
//! groups, security groups, and auto-scaling policies automatically", through the infrastructure
//! role that "grants Amazon ECS permission to create and manage Amazon Web Services resources on
//! your behalf ... to provision and manage Application Load Balancers, target groups, security
//! groups, auto-scaling policies". So creating an Express service CREATES that ingress, and a
//! client reads it back off the service revision the create released:
//! `ServiceRevision$ecsManagedResources` is "the resources created and managed by Amazon ECS when
//! you create an Express service", whose `ingressPaths` carry "the ingress paths and endpoints for
//! the Express service" — one `ManagedIngressPath` per entry point, each naming the load balancer,
//! its listener, the rule and the target groups behind it, with the `ManagedResourceStatus` each of
//! them is in.
//!
//! The balancer is SHARED: an Express service is published at a host of its own
//! ([`express_service_endpoint`]) and reached through the rule matching that host, which is what
//! lets the Express services of one cluster stand behind one balancer. So the balancer is named
//! for the CLUSTER and the target group and rule for the service — and the balancer therefore
//! outlives every service behind it but the last, which is the lifecycle a client that shares one
//! balancer between services depends on: creating another Express service of the cluster adds its
//! own group and rule to the balancer already there, and deleting one takes only its own away
//! until the last service behind the balancer is deleted and the balancer goes with it.
//!
//! # Where that infrastructure LIVES
//!
//! Not here. The ARNs a revision reports name resources the service that OWNS them answers for —
//! `DescribeLoadBalancers`, `DescribeListeners`, `DescribeRules` and `DescribeTargetGroups` — so
//! each is written through Elastic Load Balancing's own writer seam for the services that manage
//! balancers on an account's behalf
//! ([`::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::provision_service_managed_load_balancer`]),
//! exactly as a gateway's shared balancers are ([`super::gateways::infrastructure`]). Nothing is
//! created on an engine that mounts no Elastic Load Balancing: the service then reports no ingress
//! infrastructure rather than an ARN nothing resolves.
//!
//! # LOCK ORDER
//!
//! The provision and the release are made with NO guard of this store held, by the Express
//! operation that owes them, and what they created is recorded afterwards under this store's own
//! lock — so no two store locks are ever held at once here, the same contract
//! [`super::gateways::infrastructure`] has. The network those resources stand in is read through
//! the crate's one reading of that question ([`super::vpc_of_subnets`]), which takes the Amazon
//! EC2 inventory's lock and no other. What a REVISION reports is projected from the record alone
//! ([`express_managed_resources`]), so reading it takes no other store's lock at all.

use ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;

use crate::ops::types::{
    ECSManagedResources, ManagedIngressPath, ManagedListener, ManagedListenerRule,
    ManagedLoadBalancer, ManagedTargetGroup,
};

use super::*;

/// The prefix of the `Name` the load balancer the Express services of one cluster share is held
/// under in Elastic Load Balancing, with a digest of the cluster after it.
///
/// A load balancer's name is its own ("the name must be unique per Region per account", up to 32
/// characters of letters, digits and hyphens) and no request carries this one: Amazon ECS
/// allocated it, so it is derived from what identifies the cluster whose services share it.
pub const EXPRESS_LOAD_BALANCER_NAME_PREFIX: &str = "ecs-express-";

/// The prefix of the `Name` the target group of ONE Express service is held under, with a digest
/// of that service after it — derived the same way and for the same reason.
pub const EXPRESS_TARGET_GROUP_NAME_PREFIX: &str = "ecs-express-tg-";

/// How many BYTES of that digest a name carries, spelled in hexadecimal: 8, which keeps both
/// names inside the 32 characters a load balancer's and a target group's name may carry.
const EXPRESS_NAME_DIGEST_BYTES: usize = 8;

/// The ONE port the listener of an Express service's load balancer accepts connections on, and
/// the protocol it speaks: the endpoint an Express service publishes is an `https://` URL
/// ([`express_service_endpoint`]), which is HTTPS on its default port.
const EXPRESS_LISTENER_PORT: i32 = 443;
const EXPRESS_LISTENER_PROTOCOL: &str = "HTTPS";

/// The `ManagedResourceStatus` values a managed resource of an Express service is reported in:
/// `PROVISIONING` while the create that asked for it is still standing it up, and `ACTIVE` once
/// it is in service.
///
/// The other three the enum carries belong to states nothing here leaves a resource in: a
/// `DEPROVISIONING` or `DELETED` resource is one the delete has taken away with the service that
/// reported it, and `FAILED` is a provision that did not succeed — which is reported as no
/// resource at all rather than as one nothing resolves.
pub const MANAGED_RESOURCE_PROVISIONING: &str = "PROVISIONING";
pub const MANAGED_RESOURCE_ACTIVE: &str = "ACTIVE";

/// The `Name` the load balancer the Express services of the cluster `cluster_name` in `region`
/// share is held under.
#[must_use]
pub fn express_load_balancer_name(region: &str, cluster_name: &str) -> String {
    format!(
        "{EXPRESS_LOAD_BALANCER_NAME_PREFIX}{}",
        name_digest(&format!("{region}/{cluster_name}"))
    )
}

/// The `Name` the target group of the Express service `service_name` in that cluster is held
/// under.
#[must_use]
pub fn express_target_group_name(region: &str, cluster_name: &str, service_name: &str) -> String {
    format!(
        "{EXPRESS_TARGET_GROUP_NAME_PREFIX}{}",
        name_digest(&format!("{region}/{cluster_name}/{service_name}"))
    )
}

/// The digest such a name carries: the first [`EXPRESS_NAME_DIGEST_BYTES`] bytes of the SHA-256
/// of what identifies the resource the name is for, in hexadecimal — so one account's clusters
/// and services never derive one name and every read of one resource names it alike.
fn name_digest(identity: &str) -> String {
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(identity.as_bytes());
    ::hex::encode(&digest[..EXPRESS_NAME_DIGEST_BYTES])
}

/// The INGRESS Amazon ECS manages for ONE Express service: the resources it created in the
/// services that own them, and what it decided about them.
///
/// Each ARN names a resource Elastic Load Balancing's own reads answer for; the rest is what the
/// Express service's own configuration settled, kept here so a read of the revision reports it
/// without taking another store's lock.
#[derive(Debug, Clone)]
pub struct ExpressManagedInfrastructure {
    /// The load balancer the services of this cluster share, as Elastic Load Balancing minted
    /// its ARN.
    pub load_balancer_arn: String,
    /// The listener on it, and `None` where that service could hold none.
    pub listener_arn: Option<String>,
    /// The rule on that listener picking this service out by the host it is published at, and
    /// `None` where that service could hold none.
    pub rule_arn: Option<String>,
    /// This service's own target group, which the rule forwards to.
    pub target_group_arn: String,
    /// The scheme the load balancer was created with, which is the one the endpoint's own
    /// `AccessType` states: a publicly reachable service stands behind an `internet-facing`
    /// balancer and a private one behind an `internal` balancer.
    pub scheme: String,
    /// The subnets it is attached to, as the service's network configuration states them.
    pub subnet_ids: Vec<String>,
    /// The security groups attached to it, as Elastic Load Balancing reports them.
    pub security_group_ids: Vec<String>,
    /// The path the target group's health check asks for
    /// (`ExpressGatewayServiceConfiguration$healthCheckPath`).
    pub health_check_path: String,
    /// The port the service's tasks receive traffic on, which is the target group's own port —
    /// and the port its health check reaches them at, since a managed group checks its traffic
    /// port.
    pub port: i32,
    /// When the clock owes these resources their move out of [`MANAGED_RESOURCE_PROVISIONING`]:
    /// the create that asked for them stood them up, and one [`TRANSITION_SPAN`] later they are
    /// in service. Stored, never slept on — the status is read off it
    /// ([`Self::status`]).
    pub active_at: SystemTime,
    /// When these resources were most recently written, which each of them reports
    /// (`ManagedLoadBalancer$updatedAt` and its siblings).
    pub updated_at: DateTime,
}

impl ExpressManagedInfrastructure {
    /// The `ManagedResourceStatus` every one of these resources is in as of `now`.
    ///
    /// One status for all of them: they were created by one call and are in service from one
    /// instant, so a client reading the ingress never sees a balancer in service with a target
    /// group behind it that is not.
    #[must_use]
    pub fn status(&self, now: SystemTime) -> &'static str {
        match now < self.active_at {
            true => MANAGED_RESOURCE_PROVISIONING,
            false => MANAGED_RESOURCE_ACTIVE,
        }
    }

    /// The `ManagedIngressPath` a revision reports this ingress through, for the entry point
    /// `published` names.
    #[must_use]
    pub fn ingress_path(&self, published: &IngressPathSummary, now: SystemTime) -> ManagedIngressPath {
        let status = self.status(now).to_string();
        ManagedIngressPath {
            access_type: published.access_type.clone(),
            endpoint: published.endpoint.clone(),
            load_balancer: Some(ManagedLoadBalancer {
                arn: Some(self.load_balancer_arn.clone()),
                status: status.clone(),
                // `statusReason` is "information about why the load balancer is in the current
                // status"; neither status these resources take needs explaining.
                status_reason: None,
                updated_at: self.updated_at,
                scheme: self.scheme.clone(),
                subnet_ids: Some(self.subnet_ids.clone()),
                security_group_ids: Some(self.security_group_ids.clone()),
            }),
            // The groups governing the load balancer are the ACCOUNT's own — the ones the
            // service's network configuration named — so Amazon ECS manages none of them and
            // reports none here; the balancer itself names the ones it is attached to.
            load_balancer_security_groups: None,
            // The certificate a listener presents is one held in AWS Certificate Manager, issued
            // only against published proof of domain control, so Amazon ECS obtains none for the
            // host it publishes here.
            certificate: None,
            listener: self.listener_arn.clone().map(|arn| ManagedListener {
                arn: Some(arn),
                status: status.clone(),
                status_reason: None,
                updated_at: self.updated_at,
            }),
            rule: self.rule_arn.clone().map(|arn| ManagedListenerRule {
                arn: Some(arn),
                status: status.clone(),
                status_reason: None,
                updated_at: self.updated_at,
            }),
            target_groups: Some(vec![ManagedTargetGroup {
                arn: Some(self.target_group_arn.clone()),
                status,
                status_reason: None,
                updated_at: self.updated_at,
                health_check_path: self.health_check_path.clone(),
                // A managed target group's health check reaches its targets at the group's own
                // traffic port, which is the port the service's tasks receive traffic on.
                health_check_port: self.port,
                port: self.port,
            }]),
        }
    }
}

/// The `ECSManagedResources` the revisions of the Express service `record` report, as of `now` —
/// and `None` for a service whose ingress this emulator holds none of, which reports no managed
/// resources rather than ones nothing resolves.
#[must_use]
pub fn express_managed_resources(
    record: &ExpressGatewayServiceRecord,
    now: SystemTime,
) -> Option<ECSManagedResources> {
    let infrastructure = record.managed_infrastructure.as_ref()?;
    Some(ECSManagedResources {
        ingress_paths: Some(
            record
                .ingress_paths
                .iter()
                .map(|published| infrastructure.ingress_path(published, now))
                .collect(),
        ),
        // The scalable target and its policies are Application Auto Scaling's own records
        // ([`super::express_scaling`]), the alarms CloudWatch's and the log groups CloudWatch
        // Logs'; this service holds none of them, so it reports none rather than an ARN the
        // service that owns such a resource would resolve nothing for.
        auto_scaling: None,
        metric_alarms: None,
        service_security_groups: None,
        log_groups: None,
        // "The gateway-managed connections for the service revision": an Express service declares
        // no gateway connector, so no gateway manages a connection for it.
        gateway_connections: None,
    })
}

/// What ONE Express service's ingress is to be made of, read off this store before the services
/// that own those resources are written.
#[derive(Debug, Clone)]
pub struct OwedExpressInfrastructure {
    /// The service's key in this store, which is what the created resources are recorded on.
    pub service: (String, String),
    pub region: String,
    /// The `Name` the shared load balancer is held under ([`express_load_balancer_name`]).
    pub load_balancer_name: String,
    /// The `Name` this service's own target group is held under
    /// ([`express_target_group_name`]).
    pub target_group_name: String,
    /// The host a request for this service carries, which is what the rule matches on: the host
    /// of the endpoint the service is published at.
    pub host: String,
    pub scheme: String,
    pub subnets: Vec<String>,
    pub security_groups: Vec<String>,
    pub health_check_path: String,
    pub port: i32,
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// What the Express service `key` names needs its ingress made of, and `None` for a service
    /// this store no longer holds, one a delete has taken out of service, or one whose ingress
    /// has already been created.
    pub fn express_infrastructure_owed(
        &self,
        region: &str,
        key: &(String, String),
    ) -> Option<OwedExpressInfrastructure> {
        let record = self.express_gateway_services.get(key)?;
        if !record.is_active() || record.managed_infrastructure.is_some() {
            return None;
        }
        let configuration = record.target_configuration()?;
        let network = configuration.network_configuration.as_ref();
        let published = record.ingress_paths.first()?;
        Some(OwedExpressInfrastructure {
            service: key.clone(),
            region: region.to_string(),
            load_balancer_name: express_load_balancer_name(region, &record.cluster_name),
            target_group_name: express_target_group_name(region, &record.cluster_name, &record.name),
            host: published_host(&published.endpoint),
            // `AccessType` is the reading of the network the service stands in
            // ([`express_ingress_access_type`]), and that reading is what the balancer's scheme
            // has to be: a service reachable from the internet stands behind an
            // `internet-facing` balancer, and one reachable only inside its VPC behind an
            // `internal` one.
            scheme: match published.access_type.as_str() {
                ACCESS_TYPE_PUBLIC => GATEWAY_SCHEME_INTERNET_FACING.to_string(),
                _ => GATEWAY_SCHEME_INTERNAL.to_string(),
            },
            subnets: network
                .and_then(|network| network.subnets.clone())
                .unwrap_or_default(),
            security_groups: network
                .and_then(|network| network.security_groups.clone())
                .unwrap_or_default(),
            health_check_path: configuration
                .health_check_path
                .clone()
                .unwrap_or_else(|| DEFAULT_EXPRESS_HEALTH_CHECK_PATH.to_string()),
            port: self.express_service_port(region, configuration),
        })
    }

    /// The port the tasks of the Express service running `configuration` receive traffic on.
    ///
    /// `ExpressGatewayContainer$containerPort` is "the port number on the container that receives
    /// traffic from the load balancer" and "defaults to 80", which is the port of a service whose
    /// container this service renders the revision for. A service running a task definition the
    /// CALLER manages receives traffic on the port that revision's own mapping publishes — "the
    /// task definition must have a container named `Main` with a single TCP port mapping that
    /// includes a container port and port name" — which is read off the stored revision, and a
    /// revision this Region no longer holds leaves the documented default.
    fn express_service_port(
        &self,
        region: &str,
        configuration: &ExpressGatewayServiceConfiguration,
    ) -> i32 {
        if let Some(port) = configuration
            .primary_container
            .as_ref()
            .and_then(|container| container.container_port)
        {
            return port;
        }
        configuration
            .task_definition_arn
            .as_deref()
            .and_then(parse_task_definition_reference)
            .and_then(|(family, revision)| self.usable_revision(region, &family, revision).ok())
            .and_then(|record| {
                record
                    .container_definitions
                    .iter()
                    .flat_map(|container| container.port_mappings.iter().flatten())
                    .find_map(|mapping| mapping.container_port)
            })
            .unwrap_or(DEFAULT_EXPRESS_CONTAINER_PORT)
    }

    /// Record on its own Express service the ingress that was just created for it, and answer
    /// whether this store took it.
    ///
    /// Nothing is recorded for a service this store no longer holds, one a delete has taken out
    /// of service since, or one that has been given its ingress while this write was being made:
    /// the caller then releases what it created rather than leaving resources no service reports.
    pub fn record_express_infrastructure(
        &mut self,
        key: &(String, String),
        infrastructure: ExpressManagedInfrastructure,
    ) -> bool {
        let Some(record) = self.express_gateway_services.get_mut(key) else {
            return false;
        };
        if !record.is_active() || record.managed_infrastructure.is_some() {
            return false;
        }
        record.managed_infrastructure = Some(infrastructure);
        true
    }

    /// Take the ingress off the Express service `key` names and answer it for release, with
    /// whether the SHARED load balancer goes with it: it does exactly when no other Express
    /// service of this store is still published behind it.
    ///
    /// The record goes here, under this store's own lock, so a reader that follows reports the
    /// service as holding no ingress the instant its release is owed; the resources themselves
    /// are released by the caller, with this lock dropped.
    pub fn express_infrastructure_to_release(
        &mut self,
        key: &(String, String),
    ) -> Option<(ExpressManagedInfrastructure, bool)> {
        let infrastructure = self
            .express_gateway_services
            .get_mut(key)?
            .managed_infrastructure
            .take()?;
        let shared = self
            .express_gateway_services
            .iter()
            .any(|(held, service)| {
                held != key
                    && service.managed_infrastructure.as_ref().is_some_and(|other| {
                        other.load_balancer_arn == infrastructure.load_balancer_arn
                    })
            });
        Some((infrastructure, !shared))
    }
}

/// The HOST of the endpoint an Express service is published at: the authority of the URL
/// [`express_service_endpoint`] minted, which is what a request for that service carries and so
/// what its listener rule matches on.
fn published_host(endpoint: &str) -> String {
    endpoint
        .split_once("://")
        .map_or(endpoint, |(_, authority)| authority)
        .trim_end_matches('/')
        .to_string()
}

/// Create the ingress `wanted` describes — the shared load balancer and its listener, this
/// service's target group and the rule that picks it out — and answer what those services now
/// hold, or `None` when none of it could be created (no Elastic Load Balancing is mounted, or
/// its store is at a quota).
///
/// Called with NO guard of this store held, by the Express operation that owes the ingress (see
/// the module's LOCK ORDER note). IDEMPOTENT in the services it writes: a balancer of this name
/// is answered with rather than created twice, which is what makes the cluster's services share
/// one.
pub async fn provision_express_infrastructure<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    wanted: &OwedExpressInfrastructure,
    now: SystemTime,
) -> Option<ExpressManagedInfrastructure> {
    let provisioned = elb::provision_service_managed_load_balancer(
        engine,
        ctx,
        &elb::ServiceManagedLoadBalancerSpec {
            name: wanted.load_balancer_name.clone(),
            region: wanted.region.clone(),
            scheme: wanted.scheme.clone(),
            subnets: wanted.subnets.clone(),
            security_groups: wanted.security_groups.clone(),
            // An Application Load Balancer serves IPv6 only where every subnet it stands in
            // carries an IPv6 CIDR block, which an Express service's placement states nothing
            // about, so the balancer serves the family every such placement can carry.
            ip_address_type: elb::IPV4_ADDRESS_TYPE.to_string(),
            listener_port: EXPRESS_LISTENER_PORT,
            listener_protocol: EXPRESS_LISTENER_PROTOCOL.to_string(),
            lb_type: elb::SERVICE_MANAGED_LOAD_BALANCER_TYPE.to_string(),
            // The listener routes by RULE — one per Express service behind the balancer — so a
            // request whose host matches none of them is answered by the listener itself.
            default_target_group_arn: None,
        },
        now,
    )
    .await?;
    // This service's own target group and the rule that hands it the requests carrying this
    // service's host.
    let routing = provisioned.listener_arn.as_ref().and_then(|listener_arn| {
        elb::provision_service_managed_listener_rule(
            engine,
            &elb::ServiceManagedListenerRuleSpec {
                listener_arn: listener_arn.clone(),
                region: wanted.region.clone(),
                target_group_name: wanted.target_group_name.clone(),
                host: wanted.host.clone(),
                target_port: wanted.port,
                vpc_id: vpc_of_subnets(engine, &wanted.subnets),
                certificate_arn: None,
                // The path the service states its container is health-checked at, so the group
                // Elastic Load Balancing holds carries the path this service's revisions report
                // for it.
                health_check_path: Some(wanted.health_check_path.clone()),
            },
            now,
        )
    });
    // A target group the rule could not be held for routes nothing: the service is then
    // published behind no group at all, and reports none rather than one no rule forwards to.
    let routing = routing?;
    Some(ExpressManagedInfrastructure {
        load_balancer_arn: provisioned.load_balancer_arn,
        listener_arn: provisioned.listener_arn,
        rule_arn: Some(routing.rule_arn),
        target_group_arn: routing.target_group_arn,
        scheme: wanted.scheme.clone(),
        subnet_ids: wanted.subnets.clone(),
        security_group_ids: provisioned.security_groups,
        health_check_path: wanted.health_check_path.clone(),
        port: wanted.port,
        active_at: now + TRANSITION_SPAN,
        updated_at: reported_instant(now),
    })
}

/// Give back one Express service's ingress: its rule and target group, and — when
/// `release_balancer` says this was the last service behind it — the shared load balancer with
/// its listener.
///
/// Called with NO guard of this store held, for the same reason the provision is.
pub fn release_express_infrastructure<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    infrastructure: &ExpressManagedInfrastructure,
    release_balancer: bool,
    now: SystemTime,
) {
    match &infrastructure.rule_arn {
        Some(rule_arn) => {
            elb::release_service_managed_listener_rule(
                engine,
                rule_arn,
                &infrastructure.target_group_arn,
                None,
            );
        }
        // A group nothing forwards to still occupies the account's quota of target groups, so it
        // goes back whether or not a rule was ever held for it.
        None => {
            elb::release_service_managed_target_group(engine, &infrastructure.target_group_arn);
        }
    }
    if release_balancer {
        elb::release_service_managed_load_balancer(engine, &infrastructure.load_balancer_arn, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the shared balancer is named for the CLUSTER and a service's target group for the
    /// service, each inside the 32 characters such a name may carry and out of letters, digits
    /// and hyphens alone.
    #[test]
    fn the_managed_names_identify_what_they_are_for() {
        // The rows differ along what the names are derived from: the Region, the cluster and the
        // service.
        let rows = [
            ("us-east-1", "default", "web"),
            ("us-east-1", "default", "api"),
            ("us-east-1", "other", "web"),
            ("eu-west-2", "default", "web"),
        ];
        let mut balancers: Vec<String> = Vec::new();
        let mut groups: Vec<String> = Vec::new();
        for (region, cluster, service) in rows {
            let balancer = express_load_balancer_name(region, cluster);
            let group = express_target_group_name(region, cluster, service);
            for name in [&balancer, &group] {
                assert!(
                    name.len() <= 32
                        && name
                            .chars()
                            .all(|held| held.is_ascii_alphanumeric() || held == '-'),
                    "case {region}/{cluster}/{service}: expected a name of at most 32 letters, \
                     digits and hyphens, got {name:?}"
                );
            }
            balancers.push(balancer);
            groups.push(group);
        }
        // The two services of one cluster share the balancer, and the same cluster name in
        // another Region is another cluster.
        assert_eq!(
            balancers[0], balancers[1],
            "case \"two services of one cluster\": expected one shared balancer name, got \
             {balancers:?}"
        );
        assert_ne!(
            balancers[0], balancers[2],
            "case \"another cluster\": expected a balancer name of its own, got {balancers:?}"
        );
        assert_ne!(
            balancers[0], balancers[3],
            "case \"another Region\": expected a balancer name of its own, got {balancers:?}"
        );
        assert_ne!(
            groups[0], groups[1],
            "case \"two services of one cluster\": expected a target group each, got {groups:?}"
        );
    }

    /// RULE: the rule matches on the HOST of the endpoint the service is published at, whatever
    /// scheme or trailing slash the endpoint carries.
    #[test]
    fn the_matched_host_is_the_published_endpoints_authority() {
        for (case, endpoint, expected) in [
            (
                "an https endpoint",
                "https://we-0123456789abcdef.ecs.us-east-1.on.aws",
                "we-0123456789abcdef.ecs.us-east-1.on.aws",
            ),
            (
                "a trailing slash",
                "https://we-0123456789abcdef.ecs.us-east-1.on.aws/",
                "we-0123456789abcdef.ecs.us-east-1.on.aws",
            ),
            ("a bare host", "example.internal", "example.internal"),
        ] {
            let host = published_host(endpoint);
            assert_eq!(
                host, expected,
                "case {case:?}: expected {expected:?}, got {host:?}"
            );
        }
    }

    /// RULE: the resources are `PROVISIONING` until the instant the clock owes them their move
    /// into service, and `ACTIVE` from it.
    #[test]
    fn the_managed_status_moves_when_the_clock_owes_it() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let infrastructure = ExpressManagedInfrastructure {
            load_balancer_arn: "arn:aws:elasticloadbalancing:us-east-1:0:loadbalancer/app/x/1"
                .to_string(),
            listener_arn: None,
            rule_arn: None,
            target_group_arn: "arn:aws:elasticloadbalancing:us-east-1:0:targetgroup/x/1"
                .to_string(),
            scheme: GATEWAY_SCHEME_INTERNET_FACING.to_string(),
            subnet_ids: Vec::new(),
            security_group_ids: Vec::new(),
            health_check_path: DEFAULT_EXPRESS_HEALTH_CHECK_PATH.to_string(),
            port: DEFAULT_EXPRESS_CONTAINER_PORT,
            active_at: created + TRANSITION_SPAN,
            updated_at: reported_instant(created),
        };
        for (case, at, expected) in [
            ("the instant it was created", created, MANAGED_RESOURCE_PROVISIONING),
            (
                "a moment before it is due",
                created + TRANSITION_SPAN - Duration::from_millis(1),
                MANAGED_RESOURCE_PROVISIONING,
            ),
            (
                "the instant it is due",
                created + TRANSITION_SPAN,
                MANAGED_RESOURCE_ACTIVE,
            ),
            (
                "long after",
                created + TRANSITION_SPAN + Duration::from_secs(600),
                MANAGED_RESOURCE_ACTIVE,
            ),
        ] {
            let status = infrastructure.status(at);
            assert_eq!(
                status, expected,
                "case {case:?}: expected {expected:?}, got {status:?}"
            );
        }
    }
}
