// SPDX-License-Identifier: CC0-1.0

//! The Elastic Load Balancing v2 TARGETS Amazon ECS registers for the tasks of a service
//! whose `loadBalancers` bind a target group — the registration that makes a load-balanced
//! service serve traffic, and the drain that takes a stopped task out of rotation.
//!
//! `LoadBalancer$targetGroupArn` is "the full Amazon Resource Name (ARN) of the Elastic Load
//! Balancing target group ... associated with a service or task set", and
//! `LoadBalancer$targetGroupArn`'s own note says what a task is registered AS: "If your
//! service's task definition uses the `awsvpc` network mode, you must choose `ip` as the
//! target type ... because tasks that use the `awsvpc` network mode are associated with an
//! elastic network interface, not an Amazon EC2 instance." So a RUNNING task of such a
//! service is a target of that group at the private IPv4 address of the interface it was
//! allocated, on the `containerPort` the binding names, and a task that stops leaves the
//! group — through `draining`, for the group's deregistration delay, exactly as
//! `DeregisterTargets` takes a target out (`ELBv2 state::target_health`).
//!
//! A registration also carries the ports something behind the task is LISTENING on
//! ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::task_listening_ports`], bounded
//! by [`MAX_SERVED_PORT_RANGES`]), because that is
//! what the load balancer's health check of it can get an answer on: the check connects to
//! the target group's effective health-check port, and a port nothing behind the task is
//! listening on is one the task answers nothing on. Those ports are the servers this service
//! STARTED for the task's containers and recorded under the address they listen at
//! (`::service_common::served_http_addresses`) — what a revision's `portMappings` declare is
//! what the task's NETWORKING carries, which is no statement that a server is listening behind
//! it, so a container whose program starts none answers nowhere however many ports its revision
//! declares. It carries the SECURITY GROUPS the
//! placement gave the task's interface for the same reason
//! (`AwsVpcConfiguration$securityGroups`, [`ComAmazonawsEcsAmazonec2containerservicev20141113State::placement_security_groups`]):
//! a security group admits only the traffic an inbound rule of it names, so those groups are
//! what decides whether a health check of the task ARRIVES at all (`ELBv2
//! state::health_check_firewall`).
//!
//! # Reconciled, never appended
//!
//! The registrations Amazon ECS owns in a target group are exactly the ones its live tasks
//! need, so the set is RECOMPUTED from this store ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::load_balancer_target_registrations`])
//! and the target groups are brought in line with it ([`reconcile_target_group_registrations`]):
//! a task that started is registered, a task that is stopping or gone is deregistered, and a
//! registration a `RegisterTargets` CALLER made is never touched (it carries no
//! `RegisteredTarget::registered_for`, which is what tells the two apart).
//!
//! So is what each registration DECLARES about its task's workload: the ports something behind
//! it is listening on and the groups governing its address change while the workload does, so
//! every pass re-declares them on the registrations it owns (`TargetGroupRecord::redeclare_for`),
//! which touches neither the registration's health probe nor the schedule its next check is due
//! on.
//!
//! A task of any OTHER network mode is reached at the host that runs it instead, so it is a
//! target of an `instance` group: the target is the Amazon EC2 instance of the container
//! instance the scheduler placed it on (`Task$containerInstanceArn`, "the ARN of the container
//! instance that hosts the task"), on the HOST port that task's container had the binding's
//! `containerPort` bound to ([`super::host_port_bindings`]) — the port the load balancer can
//! reach the container at, which under the `bridge` network mode is not the container's own.
//! A task placed on no container instance at all (a Fargate placement without an interface)
//! is reached through nothing this store holds, so no target is invented for it.
//!
//! LOCK ORDER: [`reconcile_target_group_registrations`] takes the Amazon EC2 store's lock
//! and then the Elastic Load Balancing v2 store's, and holds no guard of THIS service's
//! store while it does — the one-directional, guard-free discipline every other
//! cross-store access here follows, which is what keeps a cycle between the stores
//! unreachable.

use ::std::ops::RangeInclusive;

use ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::{
    GuardingGroups, ServedPorts,
};
use ::service_common::served_http_addresses::ServedAddresses;

use super::*;

/// How many declared container-port ranges the registration of ONE task carries.
///
/// A bound on the work one registration costs, not an Amazon ECS quota:
/// `PortMapping$containerPortRange` states "you can specify a maximum of 100 port ranges per
/// container", and a revision describes at most [`MAX_CONTAINER_DEFINITIONS`] containers, so
/// that product is the most a revision can legitimately declare. `portMappings` carries no
/// length of its own, so a revision past this bound has the first this many of its ranges
/// read and no more: the stored list is held to a figure this service fixes rather than to
/// one a request chose.
pub const MAX_SERVED_PORT_RANGES: usize = 100 * MAX_CONTAINER_DEFINITIONS;

/// How many DISTINCT security groups the registration of ONE task carries.
///
/// The ceiling of the Amazon VPC quota on the resource the groups are associated with:
/// "security groups per network interface" is 5 by default and adjustable "up to a maximum
/// of 16" (Amazon VPC User Guide, "Amazon VPC quotas"), and an `awsvpc` task is reached at
/// one elastic network interface, so no more than this many groups can govern its address
/// under any quota setting. `AwsVpcConfiguration$securityGroups` carries no length of its
/// own, so a placement naming more has the first this many DISTINCT ids read and no more:
/// the stored list is held to a figure this service fixes rather than to one a request chose,
/// exactly as [`MAX_SERVED_PORT_RANGES`] holds the declared ports.
pub const MAX_GUARDING_GROUPS: usize = 16;

/// What identifies ONE registration Amazon ECS has made for a task's placement: the target
/// group the binding named, the target the task is reached at, and the port the binding takes
/// it at (`None` where the binding named none and the group's own port stands).
///
/// Recorded per task ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::placed_load_balancer_registrations`])
/// so the registration a placement owes is made ONCE: it is the three values a reconcile
/// would otherwise keep re-asserting against the target group.
pub type PlacedRegistration = (String, String, Option<i32>);

/// One target an ECS service's task occupies in one ELBv2 target group.
///
/// Every field is read off the stored task and the stored binding, so a registration stands
/// for a task a `DescribeTasks` of the same instant reports and never a second, invented
/// copy of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetRegistration {
    /// The target group the binding named (`LoadBalancer$targetGroupArn`).
    pub target_group_arn: String,
    /// The `TargetType` this registration is for, which is the one the task's own placement
    /// decides: `ip` for a task reached at its own interface, `instance` for one reached at
    /// the host that runs it. A group of the other type holds no registration of it — the
    /// pairing `CreateService` itself holds a binding to
    /// ([`crate::state::required_target_type`]).
    pub target_type: &'static str,
    /// What the load balancer reaches the task at: the private IPv4 address of the elastic
    /// network interface the task was allocated, or the id of the Amazon EC2 instance that
    /// hosts it.
    pub target_id: String,
    /// The port the target receives traffic on — `LoadBalancer$containerPort`, "the port on
    /// the container to associate with the load balancer" — and `None` for a binding that
    /// names none, which takes the target group's own port.
    pub port: Option<i32>,
    /// The subnet that interface was placed in, which is what the target's Availability
    /// Zone is read from ("if the target type is `ip` and the IP address is in a subnet of
    /// the VPC for the target group, the Availability Zone is automatically detected").
    pub subnet_id: Option<String>,
    /// The task this registration stands for, which is the workload the registration is
    /// marked as owned by — so a later reconcile can take out exactly the registrations of
    /// the tasks that are gone.
    pub task_arn: String,
    /// The ports the task's containers are LISTENING on, where this service holds that fact
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::task_listening_ports`]),
    /// and `None` where it holds none of it.
    ///
    /// Carried into the registration because it is what a health check of that target can
    /// get an answer on: the load balancer connects to the target group's effective
    /// health-check port, and a port nothing behind the task is listening on is a port the
    /// task answers nothing on — which is what a target group whose `HealthCheckPort` names
    /// another port finds, and what a target whose container runs no server at all answers
    /// everywhere.
    ///
    /// SHARED: one task's ports are read once and the registrations of that task hold the
    /// same list, so a task bound to several target groups costs one allocation. The type is
    /// the Elastic Load Balancing v2 service's own alias for the shape, which is where this
    /// value is stored ([`ServedPorts`]).
    pub served_ports: Option<ServedPorts>,
    /// The security groups GOVERNING the address the load balancer reaches the task at, as
    /// the placement declares them: `AwsVpcConfiguration$securityGroups`, "the IDs of the
    /// security groups associated with the task or service".
    ///
    /// Carried into the registration because it is what decides whether a health check of
    /// that target ARRIVES at all: a security group admits only the traffic an inbound rule
    /// of it names, so a task whose groups carry no rule admitting the load balancer on the
    /// health-check port answers no check of it. The rules themselves are Amazon EC2's
    /// records and are read there.
    ///
    /// SHARED, as [`Self::served_ports`] is, and under the Elastic Load Balancing v2
    /// service's own alias for the shape, which is where this value is stored
    /// ([`GuardingGroups`]).
    pub guarding_groups: GuardingGroups,
    /// Whether Amazon ECS has ALREADY registered this target for this task's placement
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::placed_load_balancer_registrations`]).
    ///
    /// A registration this scheduler has made is not made a second time while the task runs:
    /// the registration is an event of the task's placement, so what the target group holds
    /// for it from then on is whatever the Elastic Load Balancing callers left there
    /// ([`reconcile_target_group_registrations`]). The registration is still WANTED — a
    /// reconcile does not take it out while the task is running — which is why this is a fact
    /// about the entry rather than a reason to leave it off the list.
    pub already_placed: bool,
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Every ELBv2 target registration this store's services need, as of the state it holds
    /// now.
    ///
    /// One per (RUNNING task, `loadBalancers` binding) pair of every ACTIVE service that
    /// binds a target group: Amazon ECS registers a task once it is running and takes it out
    /// again when it stops, so a task that is still provisioning or starting — and one that
    /// is stopping or stopped — is not a target traffic is sent to.
    ///
    /// WHAT each task is registered as is the target type its own placement decides: a task
    /// holding an elastic network interface is an `ip` target at that interface's address, and
    /// a task placed on a container instance is an `instance` target of that instance on the
    /// host port its container was bound to (see this module's header). A task that is neither
    /// is reached through nothing this store holds and is registered nowhere.
    ///
    /// The bindings are the PLACEMENT's: a task a task set placed registers into that task
    /// set's own `loadBalancers`, which is the configuration it was placed under, rather
    /// than into the service's.
    ///
    /// At most one entry per (target group, address, port): the list is bounded by the tasks
    /// this store holds ([`MAX_TASKS`]) times the bindings one service may carry
    /// ([`MAX_LOAD_BALANCERS`]), and it is ordered so two reconciles of the same state do
    /// the same work in the same order.
    pub fn load_balancer_target_registrations(
        &self,
        listening: Option<&ServedAddresses>,
    ) -> Vec<TargetRegistration> {
        let mut registrations = Vec::new();
        let mut seen = HashSet::new();
        for service in self.services.values() {
            if service.status != SERVICE_ACTIVE {
                continue;
            }
            for task in self.tasks.values() {
                if task.cluster_name != service.cluster_name
                    || task.service_name.as_deref() != Some(service.name.as_str())
                    || !task_receives_traffic(task)
                {
                    continue;
                }
                let interface_address = task
                    .attachments
                    .iter()
                    .find_map(AttachmentRecord::private_ipv4_address);
                // The Amazon EC2 instance of the container instance that hosts the task,
                // which is what an `instance` target names.
                let host_instance_id = task
                    .container_instance_arn
                    .as_deref()
                    .and_then(|arn| self.container_instances.get(arn))
                    .map(|held| held.ec2_instance_id.clone());
                let subnet_id = task
                    .attachments
                    .iter()
                    .find_map(AttachmentRecord::subnet_id)
                    .map(str::to_string);
                // The ports something behind this task is LISTENING on, read once for the
                // task rather than per binding.
                let served_ports = self.task_listening_ports(task, listening);
                // The security groups governing that address, read off the placement that
                // placed the task — once for the task, for the same reason.
                let guarding_groups = self.placement_security_groups(service, task);
                // The ports a target reached at the task's HOST answers on, which are the
                // host's and not the container's.
                let host_ports = self.declared_host_ports(task);
                for binding in self.placement_load_balancers(service, task) {
                    let Some(arn) = self.placement_target_group(service, task, &binding) else {
                        continue;
                    };
                    let arn = arn.as_str();
                    // One registration per binding, as the target type the task's own
                    // placement decides.
                    let placed = match (interface_address, host_instance_id.as_deref()) {
                        (Some(address), _) => Some((
                            TARGET_TYPE_IP,
                            address.to_string(),
                            binding.container_port,
                            subnet_id.clone(),
                            served_ports.clone(),
                            GuardingGroups::clone(&guarding_groups),
                        )),
                        (None, Some(instance_id)) => self
                            .bound_host_port(
                                task,
                                binding.container_name.as_deref(),
                                binding.container_port,
                            )
                            .map(|host_port| {
                                (
                                    TARGET_TYPE_INSTANCE,
                                    instance_id.to_string(),
                                    Some(host_port),
                                    // The zone of an instance target is the INSTANCE's, which
                                    // this store holds no subnet of: carried as none rather
                                    // than as a zone read off another placement's subnet.
                                    None,
                                    host_ports.clone(),
                                    // The groups governing an instance are Amazon EC2's own
                                    // records of that instance and not this placement's, so
                                    // this registration declares none.
                                    GuardingGroups::from(Vec::new()),
                                )
                            }),
                        (None, None) => None,
                    };
                    let Some((
                        target_type,
                        target_id,
                        port,
                        subnet_id,
                        served_ports,
                        guarding_groups,
                    )) = placed
                    else {
                        continue;
                    };
                    if !seen.insert((arn.to_string(), target_id.clone(), port)) {
                        continue;
                    }
                    // Whether this very registration was already made for this task's
                    // placement, read off what this store recorded when it was made.
                    let already_placed = self
                        .placed_load_balancer_registrations
                        .get(&task.task_arn)
                        .is_some_and(|made| {
                            made.contains(&(arn.to_string(), target_id.clone(), port))
                        });
                    registrations.push(TargetRegistration {
                        target_group_arn: arn.to_string(),
                        target_type,
                        target_id,
                        port,
                        subnet_id,
                        task_arn: task.task_arn.clone(),
                        served_ports,
                        guarding_groups,
                        already_placed,
                    });
                }
            }
        }
        registrations.sort_by(|left, right| {
            (&left.target_group_arn, &left.target_id, left.port).cmp(&(
                &right.target_group_arn,
                &right.target_id,
                right.port,
            ))
        });
        registrations
    }

    /// The ports something behind `task` is LISTENING on, as the servers this service STARTED
    /// for its containers record themselves ([`::service_common::served_http_addresses`]) —
    /// `None` where that fact is not held at all.
    ///
    /// A container's program is performed by this service, and a server it starts is recorded
    /// under the address and port it listens at, so for a task whose containers this emulator
    /// is performing the programs of those records are the WHOLE of what answers at its address:
    /// a revision's `portMappings` declare what the task's networking carries, which is no
    /// statement that a server is listening behind it, and a container whose program starts none
    /// answers nowhere however many ports its revision declares. The empty set is therefore a
    /// statement and not silence.    ///
    /// `None`, which declares nothing, for:
    ///
    /// * a task any container of which this emulator is performing no program for: one whose own
    ///   run has not been started yet, one the emulator holds no program of at all, one whose run
    ///   has ENDED ([`ContainerRun::is_performing_a_program`]) and one whose run produced NO
    ///   OUTCOME ([`ContainerRecord::produced_no_outcome`]) — a program that needed something this
    ///   emulator performs none of, or that was never started. A program a container behind a
    ///   load balancer runs is there to serve something, so a container whose program this
    ///   emulator is not performing may be listening on a port no record of it names: what such a
    ///   task listens on is not known, and nothing is read out of the silence;
    /// * a task this store holds no address of — one whose own interface is not attached yet and
    ///   one placed on a host that presented no address, neither of which anything reaches;
    /// * an engine vending no such records, where no server of any workload is recorded anywhere.
    ///
    /// BOUNDED by [`MAX_SERVED_PORT_RANGES`], the same figure every other port list a
    /// registration carries is held to.
    fn task_listening_ports(
        &self,
        task: &TaskRecord,
        listening: Option<&ServedAddresses>,
    ) -> Option<ServedPorts> {
        if !task
            .containers
            .iter()
            .all(|container| self.container_program_is_being_performed(container))
        {
            return None;
        }
        let address = self.task_reached_at(task)?;
        let ports: Vec<RangeInclusive<i32>> = listening?
            .listening_ports(&address)
            .into_iter()
            .map(|port| port..=port)
            .take(MAX_SERVED_PORT_RANGES)
            .collect();
        Some(ServedPorts::from(ports))
    }

    /// Whether this emulator is PERFORMING `container`'s own program right now — which is what
    /// makes the servers it has published the whole of what that container is listening with.
    ///
    /// `false` for a container whose run this store holds none of (one whose run has not been
    /// started yet, and one this emulator holds no program of at all) and for one whose run is
    /// performing no program of its own any longer
    /// ([`ContainerRun::is_performing_a_program`], which a run that only initialises the
    /// container's log driver and one that has ENDED both answer `false`), and for one whose run
    /// produced no outcome ([`ContainerRecord::produced_no_outcome`]): in each of those this
    /// emulator ran nothing, or stopped running it, so what the container listens on is whatever
    /// its image would have started and no record here is a statement about it.
    fn container_program_is_being_performed(&self, container: &ContainerRecord) -> bool {
        !container.produced_no_outcome
            && self
                .container_runs
                .get(&container.container_arn)
                .is_some_and(ContainerRun::is_performing_a_program)
    }

    /// The ports a target reached at the HOST running `task` answers on: the host ports the
    /// placement BOUND that task's container ports to ([`super::host_port_bindings`]), and `None`
    /// for a placement that bound none.
    ///
    /// A task of any network mode but `awsvpc` shares the networking of the container instance it
    /// was placed on, so what the load balancer connects to is an Amazon EC2 instance — a machine
    /// whose listening ports are that service's own record and not this one's
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::task_listening_ports`] is about
    /// the task's own address). What this service does hold about such a host is which of its
    /// ports the placement claimed for this task, which is where the load balancer reaches the
    /// container at all; a placement that claimed none says nothing about the host's ports.
    fn declared_host_ports(&self, task: &TaskRecord) -> Option<ServedPorts> {
        let bound = self.task_bound_host_ports(task);
        (!bound.is_empty()).then(|| ServedPorts::from(bound))
    }

    /// The `loadBalancers` bindings the placement that placed `task` registers it into: the
    /// TASK SET's own when a task set placed it (`Task$startedBy` carries that set's id),
    /// the service's otherwise.
    ///
    /// A service AMAZON ECS manages binds none of its own: the target group an Express service's
    /// tasks are registered in is the one Amazon ECS provisioned for it
    /// ([`super::express_infrastructure`]) rather than one a client bound to the service, so the
    /// binding it is registered under is read off that ingress — which is what makes the group
    /// behind the service's published endpoint hold the tasks serving it.
    pub(super) fn placement_load_balancers(
        &self,
        service: &ServiceRecord,
        task: &TaskRecord,
    ) -> Vec<LoadBalancer> {
        let declared = task
            .started_by
            .as_deref()
            .and_then(|started_by| {
                self.task_sets.get(&(
                    service.cluster_name.clone(),
                    service.name.clone(),
                    started_by.to_string(),
                ))
            })
            .map_or(service.load_balancers.as_slice(), |task_set| {
                task_set.load_balancers.as_slice()
            });
        if !declared.is_empty() {
            return declared.to_vec();
        }
        self.express_managed_binding(service)
            .into_iter()
            .collect()
    }

    /// The `loadBalancers` binding the ingress Amazon ECS manages for the Express service
    /// `service` is served by stands for, and `None` for any other service.
    ///
    /// The group is the one that ingress provisioned, the port the one its tasks receive traffic
    /// on, and the container the one an Express service's revision publishes that port on
    /// ([`EXPRESS_MAIN_CONTAINER_NAME`]) — so a task of the service is registered in it exactly
    /// as a task of a service a client bound a target group to is.
    fn express_managed_binding(&self, service: &ServiceRecord) -> Option<LoadBalancer> {
        if service.resource_management_type != RESOURCE_MANAGEMENT_ECS {
            return None;
        }
        let infrastructure = self
            .express_gateway_services
            .get(&(service.cluster_name.clone(), service.name.clone()))?
            .managed_infrastructure
            .as_ref()?;
        Some(LoadBalancer {
            target_group_arn: Some(infrastructure.target_group_arn.clone()),
            load_balancer_name: None,
            container_name: Some(EXPRESS_MAIN_CONTAINER_NAME.to_string()),
            container_port: Some(infrastructure.port),
            advanced_configuration: None,
        })
    }

    /// The security groups the placement that placed `task` gave its elastic network
    /// interface: `AwsVpcConfiguration$securityGroups` of the TASK SET's own network
    /// configuration when a task set placed it, and of the service's otherwise — read the
    /// same way the bindings are ([`Self::placement_load_balancers`]), because both are the
    /// configuration the task was placed under.
    ///
    /// Empty for a placement that names none, which declares nothing about the groups rather
    /// than that the task is in none.
    fn placement_security_groups(
        &self,
        service: &ServiceRecord,
        task: &TaskRecord,
    ) -> GuardingGroups {
        let configuration = task
            .started_by
            .as_deref()
            .and_then(|started_by| {
                self.task_sets.get(&(
                    service.cluster_name.clone(),
                    service.name.clone(),
                    started_by.to_string(),
                ))
            })
            .map_or(service.network_configuration.as_ref(), |task_set| {
                task_set.network_configuration.as_ref()
            });
        guarding_groups(
            configuration
                .and_then(|configuration| configuration.awsvpc_configuration.as_ref())
                .and_then(|awsvpc| awsvpc.security_groups.as_deref())
                .unwrap_or_default(),
        )
    }
}

/// The groups a registration carries for a placement that `declared` these: each DISTINCT id
/// in the order it was named, and at most [`MAX_GUARDING_GROUPS`] of them.
///
/// A group named twice governs nothing twice and a placement cannot legitimately name more
/// than the quota, so the stored list is sized by this service rather than by the request —
/// which is what keeps the work a later health check does on it independent of the length a
/// caller chose.
fn guarding_groups(declared: &[String]) -> GuardingGroups {
    let mut groups: Vec<String> = Vec::new();
    for group in declared {
        if groups.len() >= MAX_GUARDING_GROUPS {
            break;
        }
        if !groups.iter().any(|held| held == group) {
            groups.push(group.clone());
        }
    }
    GuardingGroups::from(groups)
}

/// Whether a task is one the load balancer sends requests to: Amazon ECS registers a task
/// as a target once its containers are UP — the registration is the task-level work the ECS
/// task lifecycle reports as `ACTIVATING` and finishes before the task is running
/// ([`super::load_balancer_target_health`]) — and a task that has been asked to stop is
/// draining rather than serving, so neither it nor a task that is still coming up is a
/// target.
fn task_receives_traffic(task: &TaskRecord) -> bool {
    task.desired_status != STATUS_STOPPED && task.is_up()
}

/// Bring the Elastic Load Balancing v2 target groups in line with the tasks this store now
/// holds: the ONE call a door — or the clock pump — makes for it.
///
/// Called with NO guard of this store held: it takes this store's lock to read the set its
/// services need ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::load_balancer_target_registrations`]),
/// releases it, and only then writes the other services' stores
/// ([`reconcile_target_group_registrations`]) — the lock order this module's header states.
///
/// Reconciling is idempotent, so a call that moved no task writes nothing: the set it reads
/// is the set already in place.
pub fn settle_load_balancer_targets<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(state) = service_state(engine) else {
        return;
    };
    // The records a server a container's program started is published in, resolved before this
    // store is locked: they are the LAST lock any of this taken, so reading them under this
    // store's guard keeps the one-directional order this module's header states.
    let listening = ServedAddresses::of(engine);
    // The guard this statement takes is a TEMPORARY: it is released at the end of the
    // statement, so nothing below holds it.
    let desired = state
        .lock()
        .load_balancer_target_registrations(listening.as_ref());
    reconcile_target_group_registrations(engine, &desired, SystemTime::now());
    // And the listener-rule shifts a blue/green, linear or canary rollout has reached a stage
    // of ([`super::settle_traffic_shifts`]): the same cross-store write, owed by that stage
    // rather than by this caller, made here so every door and the clock pump that settle a
    // service's load balancers settle its traffic shift with them.
    super::settle_traffic_shifts(engine);
    // And what the load balancer has DETERMINED about those registrations, which is what the
    // `ACTIVATING` of a task that owes one waits for
    // ([`super::settle_load_balancer_target_health`]). Read AFTER the reconcile above, so a
    // registration this call has just made is one this reading finds, and with no guard of
    // either store held.
    super::settle_load_balancer_target_health(engine);
}

/// Make the ELBv2 registrations Amazon ECS owns exactly `desired`, in the Elastic Load
/// Balancing v2 service's OWN store through the one shared engine — so a target this
/// registers is one that service returns from its own read (`DescribeTargetHealth`) and
/// counts against its own target quota.
///
/// A registration ECS owns that `desired` no longer holds is DEREGISTERED the way
/// `DeregisterTargets` deregisters one: it enters `draining` and leaves the group once the
/// group's `deregistration_delay.timeout_seconds` has passed, which is the contract a client
/// that drains a task before tearing it down waits on. One a `RegisterTargets` caller made
/// is left exactly as it is.
///
/// A registration this scheduler has ALREADY made for a task's placement
/// ([`TargetRegistration::already_placed`]) is not made again: registering is an event of the
/// placement — "When a task from this service is placed ... the container instance and port
/// combination is registered as a target in the target group that's specified here"
/// (`CreateService$loadBalancers`) — so from then on the membership of the group is whatever
/// the Elastic Load Balancing callers left there. A target a `DeregisterTargets` caller took
/// out therefore STAYS out while its task runs, draining and then leaving the group as that
/// call asked, rather than being put back by the next reconcile; a task placed again is
/// registered as the first placement was. The registrations this call makes are recorded on
/// the tasks they were made for, with the entries of tasks this store no longer holds dropped.
///
/// Nothing happens when the Elastic Load Balancing v2 store is unreachable (the engine is
/// not the shared in-memory one): there is then no target group to register into and none
/// Amazon ECS could have registered into, so there is nothing to add and nothing to clean
/// up — which is why this answers nothing rather than failing the request that called it.
pub fn reconcile_target_group_registrations<Eng: Send + Sync + 'static>(
    engine: &Eng,
    desired: &[TargetRegistration],
    now: SystemTime,
) {
    // The zone each address sits in, read out of Amazon EC2's own store and RELEASED before
    // the Elastic Load Balancing v2 store is locked (see this module's header).
    let zones = target_availability_zones(engine, desired);
    let Some(state) =
        ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::service_state(
            engine,
        )
    else {
        return;
    };
    let mut store = state.lock();
    // The registrations this reconcile ADDED, each as the key the target group holds it
    // under: the write that creates a registration owes it its first health check, and
    // nothing else is checked for it.
    let mut added: Vec<(
        String,
        ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::TargetKey,
    )> = Vec::new();
    // The registrations this reconcile MADE for a placement, each as the task it was made
    // for and what identifies it: recorded on that task once the store below is unlocked, so
    // no later reconcile makes it again.
    let mut placed: Vec<(String, PlacedRegistration)> = Vec::new();
    // What this reconcile did that the services' own event streams account for: the targets it
    // put in service and the ones it took out of service
    // ([`super::service_target_group_events`]). Each is collected where the write is made and
    // recorded once this store is unlocked, so the entries name exactly the work of this pass.
    let mut announced_registrations: Vec<TargetRegistrationReport> = Vec::new();
    let mut announced_deregistrations: Vec<TargetRegistrationReport> = Vec::new();
    for (arn, group) in store.target_groups.iter_mut() {
        // What the clock already owes this group: a registration whose drain is over has
        // left it, so it occupies neither a key nor the group's quota.
        group.settle_draining(now);
        // The registrations wanted in THIS group, each under the key the group would store
        // it at — a binding that names no port takes the group's own
        // (`RegisterTargets$Targets`: "you can override the port for a target when you
        // register it").
        let wanted: Vec<(::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::TargetKey, &TargetRegistration)> =
            desired
                .iter()
                .filter(|registration| &registration.target_group_arn == arn)
                .map(|registration| {
                    (
                        (
                            registration.target_id.clone(),
                            registration.port.or(group.port),
                        ),
                        registration,
                    )
                })
                .collect();
        // Every registration THIS service's scheduler owns that the set above no longer
        // holds: a registration another emulated service's scheduler owns is none of this
        // reconcile's business, which is read off the workload each one stands for
        // ([`names_a_task_of_this_service`]), and a `RegisterTargets` caller's own carries no
        // workload at all.
        for (key, workload) in group.scheduler_registrations() {
            if !names_a_task_of_this_service(&workload) {
                continue;
            }
            if !wanted.iter().any(|(held, _)| *held == key) {
                // Whether an earlier pass already took this target out of service: a
                // deregistered registration stays in the group while its drain runs
                // (`TargetGroupRecord::deregister`), so it is still answered here — and the
                // service's stream accounts for the deregistration once, where it was made.
                let in_service = group
                    .targets
                    .get(&key)
                    .is_some_and(|held| held.draining_until.is_none());
                group.deregister(&key, now);
                if in_service {
                    announced_deregistrations.push(TargetRegistrationReport {
                        task_arn: workload.clone(),
                        target_group_arn: arn.clone(),
                    });
                }
            }
        }
        for (key, registration) in wanted {
            // A registration is only ever made in a group of the type it is FOR: an address
            // is a target of an `ip` group and an instance of an `instance` one, which is the
            // pairing a binding is held to (`crate::state::required_target_type`).
            if group.target_type != registration.target_type {
                continue;
            }
            let declared = ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::SchedulerRegistration {
                id: registration.target_id.clone(),
                port: registration.port,
                availability_zone: zones.get(&registration.target_id).cloned(),
                workload: registration.task_arn.clone(),
                serves_ports: registration.served_ports.clone(),
                guarded_by: GuardingGroups::clone(&registration.guarding_groups),
            };
            // What this scheduler holds about the task's workload NOW — the ports something
            // behind it is listening on, and the groups governing its address — brought in line
            // on every pass, because both change while the workload does: a server its
            // containers start or stop is a change in what a health check of the target can get
            // an answer on. Done whether or not the registration itself is one this reconcile
            // still has to make, and it touches nothing else about the registration.
            group.redeclare_for(&declared);
            // The registration of this task's placement has been made already, so this
            // reconcile makes nothing of it: what the group holds for it now is the Elastic
            // Load Balancing callers' business, a target one of them deregistered included.
            if registration.already_placed {
                continue;
            }
            // Whether the group ALREADY holds this registration decides how to read the
            // answer below: a key that is already there is the steady state, while a key
            // that is not and still is not afterwards is a registration the group had no
            // room for.
            let held = group.targets.contains_key(&key);
            let registered = group.register_for(&declared, now);
            // A group already holding its quota of targets takes no further registration, so
            // the task is reachable through no target: said rather than left to be read as a
            // task nothing routes to.
            if !held && !registered {
                ::tracing::warn!(
                    target_group = %arn,
                    task = %registration.task_arn,
                    "an ECS task could not be registered as a target: the target group holds \
                     its quota of targets"
                );
            }
            if registered {
                added.push((arn.clone(), key));
                // The registration was MADE by this pass, which is what the service's stream
                // accounts for ([`super::service_target_group_events`]).
                announced_registrations.push(TargetRegistrationReport {
                    task_arn: registration.task_arn.clone(),
                    target_group_arn: registration.target_group_arn.clone(),
                });
            }
            // The placement's registration is MADE once this group holds it, whether this
            // call put it there or it was already in service: either way the scheduler owes
            // it no second registration. A group that had no room for it is left owing one,
            // so a later reconcile makes it where room has come free.
            if registered || held {
                placed.push((
                    registration.task_arn.clone(),
                    (
                        registration.target_group_arn.clone(),
                        registration.target_id.clone(),
                        registration.port,
                    ),
                ));
            }
        }
    }
    // The registrations this reconcile made are LOOKED AT at once, the way the Elastic Load
    // Balancing v2 write that registers a caller's own targets looks at them: a task whose
    // containers do not listen on the group's health-check port answers nothing, and the
    // condition that look finds is what the verdict its health checks later reach is worded
    // by. The checks themselves are the load balancer's own schedule, one health-check
    // interval apart, so the look decides no health. Only the registrations this call added,
    // so a reconcile that moved nothing looks at nothing and no other registration is
    // touched; with the guard this reconcile held RELEASED, so it takes the store's lock
    // itself.
    drop(store);
    record_placed_registrations(engine, placed);
    // The entries the services whose tasks those targets stand for owe their own event streams,
    // written with the guard above RELEASED: it takes THIS store's lock and no other, which is
    // the lock order this module's header states.
    super::record_target_registration_events(
        engine,
        &announced_registrations,
        &announced_deregistrations,
        now,
    );
    ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::check_registrations(
        engine,
        &added,
    );
}

/// Record on their own tasks the registrations a reconcile has just made, so none of them is
/// made a second time ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::placed_load_balancer_registrations`]).
///
/// Called with NO guard held, after the Elastic Load Balancing v2 store's has been released:
/// it takes THIS store's lock and no other, which is the lock order this module's header
/// states. A call that made nothing takes no lock at all.
///
/// The entries of tasks this store no longer holds are dropped as the new ones go in: a
/// registration is remembered only while the task it was made for is, which bounds this by
/// the tasks themselves.
fn record_placed_registrations<Eng: Send + Sync + 'static>(
    engine: &Eng,
    placed: Vec<(String, PlacedRegistration)>,
) {
    if placed.is_empty() {
        return;
    }
    let Some(state) = service_state(engine) else {
        return;
    };
    let mut store = state.lock();
    let mut recorded = ::std::mem::take(&mut store.placed_load_balancer_registrations);
    recorded.retain(|task_arn, _| store.tasks.contains_key(task_arn));
    for (task_arn, registration) in placed {
        recorded.entry(task_arn).or_default().insert(registration);
    }
    store.placed_load_balancer_registrations = recorded;
}

/// Whether `workload` names a TASK of this service — the form
/// [`crate::state::task_arn`] mints — which is what makes a scheduler-owned registration
/// one this reconcile may add and remove.
///
/// Another emulated service's scheduler registering through the same seam names its own
/// resource, so its registrations are left exactly as they are.
fn names_a_task_of_this_service(workload: &str) -> bool {
    workload.starts_with("arn:")
        && workload.contains(&format!(":{ARN_NAMESPACE}:"))
        && workload.contains(&format!(":{TASK_RESOURCE_TYPE}/"))
}

/// The Availability Zone each address in `desired` is in, read from the subnet the task's
/// interface was placed in through Amazon EC2's OWN store — the same one-directional,
/// guard-free read every other cross-store access here makes.
///
/// An address whose subnet that store does not hold is absent from the answer, and the
/// registration then carries no zone rather than one invented: the zone is the subnet's
/// property, not the registration's.
fn target_availability_zones<Eng: Send + Sync + 'static>(
    engine: &Eng,
    desired: &[TargetRegistration],
) -> HashMap<String, String> {
    let mut zones = HashMap::new();
    if desired.is_empty() {
        return zones;
    }
    let Some(state) = ::service_com_amazonaws_ec2_amazonec2::state::service_state(engine) else {
        return zones;
    };
    let store = state.lock();
    for registration in desired {
        let Some(subnet_id) = registration.subnet_id.as_deref() else {
            continue;
        };
        if let Some(zone) = store
            .subnets
            .get(subnet_id)
            .and_then(|subnet| subnet.availability_zone.clone())
        {
            zones.insert(registration.target_id.clone(), zone);
        }
    }
    zones
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the groups a registration carries are the DISTINCT ids the placement named, in
    /// the order it named them, and at most as many as may govern one interface — so no
    /// length a request chose sizes the stored list.
    ///
    /// The rows span a placement that names none, one, several, the quota, more than the
    /// quota, and the same id repeated.
    #[test]
    fn a_registration_carries_at_most_the_quota_of_distinct_declared_groups() {
        let named = |count: usize| -> Vec<String> {
            (0..count).map(|index| format!("sg-{index:017x}")).collect()
        };
        for (case, declared, expected) in [
            ("a placement naming none", Vec::new(), Vec::new()),
            ("one group", named(1), named(1)),
            ("two groups", named(2), named(2)),
            (
                "exactly the quota",
                named(MAX_GUARDING_GROUPS),
                named(MAX_GUARDING_GROUPS),
            ),
            (
                "one past the quota",
                named(MAX_GUARDING_GROUPS + 1),
                named(MAX_GUARDING_GROUPS),
            ),
            (
                "far past the quota",
                named(MAX_GUARDING_GROUPS * 400),
                named(MAX_GUARDING_GROUPS),
            ),
            (
                "the same id a thousand times",
                vec!["sg-00000000000000001".to_string(); 1_000],
                vec!["sg-00000000000000001".to_string()],
            ),
        ] {
            let carried = guarding_groups(&declared);
            assert_eq!(
                carried.as_ref(),
                expected.as_slice(),
                "case {case:?}: expected {expected:?}, got {carried:?}"
            );
        }
    }
}
