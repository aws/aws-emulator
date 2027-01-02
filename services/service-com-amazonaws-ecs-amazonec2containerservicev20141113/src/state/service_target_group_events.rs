// SPDX-License-Identifier: CC0-1.0

//! What the service scheduler REPORTS about the load-balancer side of a service's lifecycle:
//! the entries its event stream carries when a task of the service joins the target group its
//! `loadBalancers` bind, and when a task leaves that group again.
//!
//! # The rule this module implements
//!
//! `Service$events` is "The event stream for your service", and the scheduler's account of its
//! own work goes there. Registering a task as a target is such work — "When a task from this
//! service is placed ... the container instance and port combination is registered as a target
//! in the target group that's specified here" (`CreateService$loadBalancers`) — so a service
//! whose scheduler has registered targets in a group names that registration on its stream, and
//! one whose scheduler has taken targets out of a group names that deregistration, beside the
//! entries naming the tasks themselves ([`super::service_scheduler_task_reports`]). Taking a
//! target out also begins the load balancer's DRAIN of the connections it still holds to that
//! task ([`super::load_balancer_targets`]), which the stream names as its own entry.
//!
//! The entries are RECORDED behaviour: `ServiceEvent` models only `id`/`createdAt`/`message`,
//! so the model fixes no sentence. Each carries the service and how many targets (or tasks) it
//! accounts for, in the parenthesised resource clause this API spells every resource clause in:
//! the two target entries name the target group the registration was made in, and the draining
//! entry names the TASK SET whose tasks are draining beside the service, since the tasks that
//! leave a group together are the ones one deployment of the service placed. The registration
//! entries carry no closing full stop, which is what a recorded stream shows for them and what
//! sets them apart from the task entries beside them.
//!
//! ONE entry per group per action: a pass that registers several targets of one service in one
//! group performed one registration of that many targets, so the count is what varies and not
//! the number of entries. The entries are written where the registration is MADE
//! ([`super::load_balancer_targets::reconcile_target_group_registrations`]), so a target that
//! is registered once is announced once however many passes follow it, and a deregistration is
//! announced by the pass that takes the target out of service rather than by every pass while
//! its drain runs.

use super::*;

/// `ServiceEvent$message` for the targets of `service_name` the scheduler has REGISTERED in the
/// target group `target_group_arn`.
pub fn targets_registered_message(
    service_name: &str,
    count: usize,
    target_group_arn: &str,
) -> String {
    format!(
        "(service {service_name}) registered {count} targets in \
         (target-group {target_group_arn})"
    )
}

/// `ServiceEvent$message` for the targets of `service_name` the scheduler has taken OUT of the
/// target group `target_group_arn` — the same sentence for the other half of the work.
pub fn targets_deregistered_message(
    service_name: &str,
    count: usize,
    target_group_arn: &str,
) -> String {
    format!(
        "(service {service_name}) deregistered {count} targets in \
         (target-group {target_group_arn})"
    )
}

/// `ServiceEvent$message` for the tasks of the task set `task_set_id` of `service_name` whose
/// connections the load balancer has begun draining: the entry the deregistration of those tasks'
/// targets earns, since a deregistered target leaves its group through `draining` and not at
/// once.
///
/// The entry names the TASK SET the draining tasks belong to beside the service, in the clause
/// this stream spells such a pair in wherever it names one
/// ([`super::task_set_steady_state::task_set_steady_state_message`]): the tasks that are draining
/// are the ones ONE deployment of the service placed (`Task$startedBy`), so the entry is about
/// that set of tasks and not about every task the service runs.
pub fn connections_draining_message(
    service_name: &str,
    task_set_id: &str,
    count: usize,
) -> String {
    format!(
        "(service {service_name}, taskSet {task_set_id}) has begun draining connections on \
         {count} tasks."
    )
}

/// ONE registration or deregistration the scheduler has just made: the task whose placement it
/// was made for and the target group it was made in.
///
/// The SERVICE is not carried: it is the service that task belongs to, which this store reads
/// off the task itself, so an entry cannot name a service the task is not a task of.
#[derive(Debug, Clone)]
pub struct TargetRegistrationReport {
    /// `Task$taskArn` of the task the target stands for.
    pub task_arn: String,
    /// `LoadBalancer$targetGroupArn` of the group the target was registered in.
    pub target_group_arn: String,
}

/// Write the entries the registrations `registered` and the deregistrations `deregistered` owe
/// the event streams of the services whose tasks they stand for.
///
/// Called with NO guard of this store held, by the reconcile that made them
/// ([`super::load_balancer_targets::reconcile_target_group_registrations`]) once the Elastic
/// Load Balancing v2 store's guard has been released: it takes THIS store's lock and no other,
/// which is the lock order that module's header states. A pass that registered and deregistered
/// nothing takes no lock at all.
pub(super) fn record_target_registration_events<Eng: Send + Sync + 'static>(
    engine: &Eng,
    registered: &[TargetRegistrationReport],
    deregistered: &[TargetRegistrationReport],
    now: SystemTime,
) {
    if registered.is_empty() && deregistered.is_empty() {
        return;
    }
    let Some(state) = service_state(engine) else {
        return;
    };
    state
        .lock()
        .record_target_registration_events(registered, deregistered, now);
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Append to each service's event stream the entries the target registrations and
    /// deregistrations of this pass owe it.
    ///
    /// A report whose task this store no longer holds, or whose task belongs to no service of
    /// it, is dropped: the stream belongs to the service, so there is none to write to.
    pub(super) fn record_target_registration_events(
        &mut self,
        registered: &[TargetRegistrationReport],
        deregistered: &[TargetRegistrationReport],
        now: SystemTime,
    ) {
        // The tasks whose targets this pass took out, counted per task set of each service: the
        // drain of those connections is the load balancer's work on the TASK rather than on one
        // group, so it is announced once per set however many groups a task was a target in.
        let mut drained: BTreeMap<((String, String), String), BTreeSet<String>> = BTreeMap::new();
        for report in deregistered {
            let Some(placement) = self.drained_placement(&report.task_arn) else {
                continue;
            };
            drained
                .entry(placement)
                .or_default()
                .insert(report.task_arn.clone());
        }
        for ((key, task_set_id), tasks) in drained {
            self.record_service_event(&key, now, |name| {
                connections_draining_message(name, &task_set_id, tasks.len())
            });
        }
        for (key, target_group_arn, count) in self.tally_target_reports(registered) {
            self.record_service_event(&key, now, |name| {
                targets_registered_message(name, count, &target_group_arn)
            });
        }
        for (key, target_group_arn, count) in self.tally_target_reports(deregistered) {
            self.record_service_event(&key, now, |name| {
                targets_deregistered_message(name, count, &target_group_arn)
            });
        }
    }

    /// How many targets `reports` accounts for per (service, target group) pair, in a
    /// deterministic order so two passes over the same reports write the same entries in the
    /// same order.
    fn tally_target_reports(
        &self,
        reports: &[TargetRegistrationReport],
    ) -> Vec<((String, String), String, usize)> {
        let mut counted: BTreeMap<((String, String), String), usize> = BTreeMap::new();
        for report in reports {
            let Some(key) = self.service_of_task(&report.task_arn) else {
                continue;
            };
            *counted
                .entry((key, report.target_group_arn.clone()))
                .or_default() += 1;
        }
        counted
            .into_iter()
            .map(|((key, target_group_arn), count)| (key, target_group_arn, count))
            .collect()
    }

    /// The service the task `task_arn` belongs to, as this store keys its services, and `None`
    /// for a task it no longer holds or one no service placed.
    fn service_of_task(&self, task_arn: &str) -> Option<(String, String)> {
        let task = self.tasks.get(task_arn)?;
        let service_name = task.service_name.clone()?;
        Some((task.cluster_name.clone(), service_name))
    }

    /// That service and the TASK SET the task `task_arn` was placed by: `Task$startedBy`, "for a
    /// task the service scheduler placed, the id of the deployment that placed it" — and, for a
    /// task carrying none, the deployment the service is running now, since that is the set its
    /// tasks belong to.
    fn drained_placement(&self, task_arn: &str) -> Option<((String, String), String)> {
        let key = self.service_of_task(task_arn)?;
        let started_by = self
            .tasks
            .get(task_arn)
            .and_then(|task| task.started_by.clone())
            .or_else(|| {
                self.services
                    .get(&key)
                    .map(|service| service.deployment_id.clone())
            })?;
        Some((key, started_by))
    }

    /// Append ONE entry, worded by `message` from the service's own stored name, to the event
    /// stream of the service `key` names — and nothing at all for a service this store no
    /// longer holds.
    fn record_service_event(
        &mut self,
        key: &(String, String),
        at: SystemTime,
        message: impl FnOnce(&str) -> String,
    ) {
        let Some(name) = self.services.get(key).map(|service| service.name.clone()) else {
            return;
        };
        let event = self.mint_service_event(at, message(&name));
        if let Some(service) = self.services.get_mut(key) {
            service.record_events([event]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: each entry names the service, the number of targets or tasks it accounts for and —
    /// for the two target entries — the target group, in the parenthesised resource clause.
    ///
    /// The rows span one target, several targets and a group named by another ARN, so no one
    /// recorded count or ARN is part of the template.
    #[test]
    fn a_target_entry_names_its_service_count_and_group() {
        let group = |suffix: &str| {
            format!("arn:aws:elasticloadbalancing:us-east-1:000000000000:targetgroup/{suffix}")
        };
        // (case, targets, the group, the sentence the registration carries)
        let rows: &[(&str, usize, String)] = &[
            ("one target", 1, group("web/0123456789abcdef")),
            ("three targets", 3, group("api/fedcba9876543210")),
        ];
        for (case, count, target_group_arn) in rows {
            let registered = targets_registered_message("web", *count, target_group_arn);
            assert_eq!(
                registered,
                format!("(service web) registered {count} targets in (target-group {target_group_arn})"),
                "case {case:?}: expected the registration entry, got {registered:?}"
            );
            let deregistered = targets_deregistered_message("web", *count, target_group_arn);
            assert_eq!(
                deregistered,
                format!(
                    "(service web) deregistered {count} targets in \
                     (target-group {target_group_arn})"
                ),
                "case {case:?}: expected the deregistration entry, got {deregistered:?}"
            );
        }
        for (task_set_id, count) in [
            ("ecs-svc/0000000000000000001", 1),
            ("ecs-svc/0000000000000000002", 2),
            ("ecs-svc/9999999999999999999", 7),
        ] {
            let draining = connections_draining_message("web", task_set_id, count);
            assert_eq!(
                draining,
                format!(
                    "(service web, taskSet {task_set_id}) has begun draining connections on \
                     {count} tasks."
                ),
                "case {count:?} drained tasks: expected the draining entry, got {draining:?}"
            );
        }
    }
}
