// SPDX-License-Identifier: CC0-1.0

//! The ROLLBACK of a service deployment: what putting the previous service revision back
//! does to the rollout being undone, and the end the clock gives it.
//!
//! A rollback is asked for in three ways — a `StopServiceDeployment` with the `ROLLBACK`
//! stop type, the `ROLLBACK` action on a PAUSE lifecycle hook, and the monitor that failed
//! the rollout by itself ([`super::super::circuit_breaker`]) — and all three mean the same
//! thing: "Rolls back the deployment to the previous service revision."
//!
//! That rollback happens WITHIN the service deployment it undoes. `ServiceDeployment$rollback`
//! is "The rollback options the service deployment uses when the deployment fails" and
//! `Rollback$serviceRevisionArn` is "The ARN of the service revision deployed as part of the
//! rollback", so the revision put back is reported as part of the rolled-back deployment:
//! that deployment keeps its own identity, moves to
//! [`SERVICE_DEPLOYMENT_ROLLBACK_IN_PROGRESS`] and then to
//! [`SERVICE_DEPLOYMENT_ROLLBACK_SUCCESSFUL`], and carries the reason, the instant and the
//! revision of the rollback. No SECOND service deployment is recorded for the redeployment
//! that puts the revision back — a rollback is one rollout's ending, not another rollout's
//! release, so a listing of a service's deployments reports exactly the releases it had.
//!
//! The service itself still redeploys: the scheduler replaces the task set the undone
//! rollout placed with one of the revision going back in, under a `Deployment` of its own
//! ([`ServiceRecord::deployment_id`]), and the service deployment that rollback belongs to is
//! the one being rolled back ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::current_service_deployment`]).

use super::*;

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Materialise the end of every rollout a ROLLBACK undid, as of `now`: the previous
    /// service revision is the one the service runs again, and the rollback is CARRIED OUT
    /// once that revision is running.
    ///
    /// Putting a revision back means running it again, which is a rollout of its own
    /// ([`Self::roll_back_service_deployment_to`]), so a rollback whose redeployment has not
    /// taken the service over yet is still in progress: a client told
    /// [`SERVICE_DEPLOYMENT_ROLLBACK_SUCCESSFUL`] is told the service is back on the revision
    /// the rollback names, not that it will be. Run after the pass that settles that
    /// redeployment ([`Self::settle_services`]), so the rollback ends in the same pass the
    /// revision it put back came up in.
    pub(crate) fn finish_rolled_back_deployments(&mut self, now: SystemTime) {
        let arns: Vec<String> = self.service_deployments.keys().cloned().collect();
        for arn in arns {
            let rolled_back = self
                .service_deployments
                .get(&arn)
                .and_then(|record| record.rollback_due_at)
                .filter(|due| *due <= now);
            // The REDEPLOYMENT this rollback started, as the service stands now: the
            // rollback is carried out once that rollout has taken the service over, and a
            // rollback whose redeployment the service has itself left behind — somebody
            // released again — is over too, because the rollout that was putting the
            // revision back is not the one being made any more.
            let restored = self
                .service_deployments
                .get(&arn)
                .and_then(|record| {
                    let service = self
                        .services
                        .get(&(record.cluster_name.clone(), record.service_name.clone()))?;
                    let redeployment = record.rollback_deployment_id.as_deref()?;
                    Some(
                        service.deployment_id != redeployment
                            || service.deployment_rollout_completed,
                    )
                })
                .unwrap_or_default();
            if let Some(due) = rolled_back.filter(|_| restored) {
                if let Some(record) = self.service_deployments.get_mut(&arn) {
                    record.rollback_due_at = None;
                    if !record.is_finished() {
                        record.status = SERVICE_DEPLOYMENT_ROLLBACK_SUCCESSFUL.to_string();
                        record.finished_at = Some(reported_instant(due));
                    }
                }
            }
        }
    }

    /// Take `action` on the PAUSE lifecycle hook `hook_id` of the rollout `arn` records, as
    /// `ContinueServiceDeployment` asks: "Use this API to either continue the deployment to
    /// the next stage or roll back to the previous service revision."
    ///
    /// The action is taken on a hook that rollout is WAITING at
    /// (`ContinueServiceDeployment$hookId`: "The ID of the PAUSED lifecycle hook to act on"),
    /// and taking it is what CLOSES that hook's wait.
    ///
    /// What the rollout is held at, though, is a STAGE: reaching a lifecycle stage reaches
    /// every hook configured at it ([`super::super::lifecycle_hooks::take_next_stage_hook_stops`]),
    /// and the rollout stands there until every one of them is resolved. So while the rollout is
    /// still standing at a hook's stage, that hook's id is one of the ids the rollout reports for
    /// where it stands, and presenting it again with the action it was already closed by asks for
    /// a state the rollout is already in: the call is answered as taken and writes nothing — no
    /// status move, no stage advance, and no second hook event.
    ///
    /// What the refusal covers is every `hookId` naming none of the hooks this rollout can
    /// be acted on at: an id the rollout never issued, one issued by another rollout, one of a
    /// stage the rollout has already LEFT, one whose hook ended some other way (its wait ran
    /// out, the rollout was stopped or rolled back, a function hook that is still running), and
    /// one presented with an action other than the one its hook was closed by, which is an action
    /// this rollout can no longer take at it — the sentence that states exactly that
    /// ([`LIFECYCLE_HOOK_UNAVAILABLE_MESSAGE`], which words such a `hookId` "either completed,
    /// unavailable, or not associated with the given Resource ARN", naming the completed hook
    /// first). Every refusal changes nothing, the rollback a service has no earlier revision
    /// for included.
    ///
    /// A CONTINUE resolves only the hook it names: a stage carrying more than one hook holds
    /// the rollout until every one of them is resolved, so each of them takes an action of its
    /// own ([`super::super::lifecycle_hooks::take_next_stage_hook_stops`]).
    pub fn act_on_lifecycle_hook(
        &mut self,
        arn: &str,
        hook_id: &str,
        action: &str,
        now: SystemTime,
    ) -> Result<(), LifecycleHookRefusal> {
        let record = self
            .service_deployments
            .get(arn)
            .ok_or(LifecycleHookRefusal::NoSuchDeployment)?;
        let stood_at = record
            .lifecycle_hooks
            .iter()
            .find(|hook| hook.hook_id == hook_id)
            .ok_or(LifecycleHookRefusal::NotAwaitingAction)?;
        if stood_at.status != LIFECYCLE_HOOK_AWAITING_ACTION {
            // The hook is not waiting any more — but WHETHER this call can still be made on its
            // id is a question about the rollout's own position, not about that hook alone. The
            // rollout is HELD at a stage while any hook of that stage is unresolved
            // ([`is_unresolved_hook_status`]), and a `hookId` of the stage it is standing at is
            // one of the ids `DescribeServiceDeployments` reports for where it stands, so
            // presenting it again with the action it was already closed by asks for a state the
            // rollout is already in: the call has had its effect and is answered as taken,
            // writing nothing and announcing nothing (no status move, no stage advance, no
            // second hook event).
            //
            // Every other value names none of the hooks this call can act on and keeps the one
            // sentence that states exactly that ([`LIFECYCLE_HOOK_UNAVAILABLE_MESSAGE`]: "either
            // completed, unavailable, or not associated with the given Resource ARN", naming a
            // completed hook first): a hook of a stage the rollout has LEFT, a hook of another
            // rollout, an id nothing was minted under, and a hook presented with an action other
            // than the one it was closed by — which is an action this rollout can no longer take
            // at it. Nothing is written for any of them.
            let held_at_that_stage = record.lifecycle_hooks.iter().any(|hook| {
                hook.stage == stood_at.stage && is_unresolved_hook_status(&hook.status)
            });
            if held_at_that_stage && stood_at.taken_action.as_deref() == Some(action) {
                return Ok(());
            }
            return Err(LifecycleHookRefusal::NotAwaitingAction);
        }
        let rolling_back = action == LIFECYCLE_HOOK_ACTION_ROLLBACK;
        // A ROLLBACK is taken BEFORE the hook is marked, so a rollback that cannot be
        // carried out leaves the hook waiting for one that can.
        if rolling_back {
            self.resume_service_deployment(arn, action, now, &hook_rollback_reason())?;
        }
        // What the hook ENDS as is the action taken on it: a CONTINUE is the hook completing
        // ([`LIFECYCLE_HOOK_SUCCEEDED`]), and a ROLLBACK is the deployment being undone at it,
        // which is the hook not passing ([`LIFECYCLE_HOOK_FAILED`]).
        let status = if rolling_back {
            LIFECYCLE_HOOK_FAILED
        } else {
            LIFECYCLE_HOOK_SUCCEEDED
        };
        let mut stage = String::new();
        let mut hook_type = String::new();
        if let Some(record) = self.service_deployments.get_mut(arn) {
            if let Some(hook) = record
                .lifecycle_hooks
                .iter_mut()
                .find(|hook| hook.hook_id == hook_id)
            {
                hook.status = status.to_string();
                // The action this hook took, so the id it was taken with is spent.
                hook.taken_action = Some(action.to_string());
                stage = hook.stage.clone();
                hook_type = hook.target_type.clone();
            }
        }
        // The hook's move reaches the bus, exactly as every other move of the rollout does
        // ([`super::super::deployment_events`]): the verdict a rollback states at a hook is
        // the one thing a client gating a release on its validation hooks has to see.
        self.record_lifecycle_hook_event(
            arn,
            LifecycleHookMove {
                hook_id,
                hook_type: &hook_type,
                stage: &stage,
                status,
                reason: &hook_action_reason(action),
            },
            now,
        );
        if rolling_back {
            return Ok(());
        }
        // A CONTINUE "proceeds the deployment to the next lifecycle stage", and the stage this
        // hook holds the rollout at may carry another hook — a function hook that is still
        // running, or a second pause — so the rollout travels on only once every hook of that
        // stage has been resolved.
        let held = self
            .service_deployments
            .get(arn)
            .is_some_and(|record| record.unresolved_hook().is_some());
        if !held {
            self.resume_service_deployment(arn, action, now, &hook_rollback_reason())?;
        }
        Ok(())
    }

    /// Resume the rollout `arn` records with `action`, the hook action a caller took or a
    /// hook's own timeout fell to.
    ///
    /// [`LIFECYCLE_HOOK_ACTION_CONTINUE`] "proceeds the deployment to the next lifecycle
    /// stage" — the next stage it pauses at, or, when it has none left, its own end. Both
    /// are spans the CLOCK settles: the rollout travels on from where it stood.
    pub(crate) fn resume_service_deployment(
        &mut self,
        arn: &str,
        action: &str,
        at: SystemTime,
        rollback_reason: &str,
    ) -> Result<(), LifecycleHookRefusal> {
        if action == LIFECYCLE_HOOK_ACTION_ROLLBACK {
            return self.roll_back_service_deployment(arn, at, rollback_reason);
        }
        let record = self
            .service_deployments
            .get_mut(arn)
            .ok_or(LifecycleHookRefusal::NoSuchDeployment)?;
        if !record.pending_stages.is_empty() {
            // A traffic-shifting rollout proceeds to the next STAGE of its own plan, which is
            // where the shift that stage makes is performed ([`super::super::traffic_shift`]).
            record.stage_due_at = Some(at + TRANSITION_SPAN);
        } else if record.pending_hook_stops.is_empty() {
            record.complete_due_at = Some(at + TRANSITION_SPAN);
        } else {
            record.hook_due_at = Some(at + TRANSITION_SPAN);
        }
        Ok(())
    }

    /// Roll the rollout `arn` records back: "ROLLBACK - Rolls back the deployment to the
    /// previous service revision."
    ///
    /// The previous revision is the one the rollout just before this one released
    /// (`ServiceDeployment$sourceServiceRevisions`: "the currently deployed workload
    /// configuration"), so a service's FIRST rollout has none and the rollback is refused.
    /// What putting it back means is [`Self::roll_back_service_deployment_to`]'s, which the
    /// deployment circuit breaker reaches with the rollout IT chose to put back.
    pub(crate) fn roll_back_service_deployment(
        &mut self,
        arn: &str,
        at: SystemTime,
        rollback_reason: &str,
    ) -> Result<(), LifecycleHookRefusal> {
        let record = self
            .service_deployments
            .get(arn)
            .ok_or(LifecycleHookRefusal::NoSuchDeployment)?
            .clone();
        let source = self
            .previous_service_deployment(&record)
            .cloned()
            .ok_or(LifecycleHookRefusal::NoPreviousRevision)?;
        self.roll_back_service_deployment_to(&record, &source, at, rollback_reason)
    }

    /// Roll `record` back to the revision `source` released — the rollback itself, whichever
    /// rollout a caller or the deployment circuit breaker chose to put back.
    ///
    /// Putting that revision back means running it again: the scheduler replaces the task
    /// set this rollout placed with one from `source`'s revision, under a `Deployment` of the
    /// service's own ([`Self::redeploy_rolled_back_revision`]). That redeployment is part of
    /// THIS rollback rather than a release of its own, so no second service deployment is
    /// recorded for it: the rollout being undone keeps its own identity and ends in
    /// [`SERVICE_DEPLOYMENT_ROLLBACK_SUCCESSFUL`], carrying the `rollback` that names the
    /// revision which was deployed in its place and the reason it was.
    pub(crate) fn roll_back_service_deployment_to(
        &mut self,
        record: &ServiceDeploymentRecord,
        source: &ServiceDeploymentRecord,
        at: SystemTime,
        rollback_reason: &str,
    ) -> Result<(), LifecycleHookRefusal> {
        let arn = record.arn.as_str();
        let definition = source
            .task_definition
            .as_ref()
            .and_then(|key| self.task_definitions.get(key))
            .cloned()
            .ok_or(LifecycleHookRefusal::NoPreviousRevision)?;
        let key = (record.cluster_name.clone(), record.service_name.clone());
        let timestamp = reported_instant(at);
        let deployment_id = self.next_deployment_id();
        let redeployment_id = deployment_id.clone();
        // Whether the rollout being undone was holding the revision the rollback goes back to
        // in place: a traffic-shifting rollout runs the two revisions beside each other and
        // keeps the one production is served out of running until its clean-up
        // ([`Self::holds_unshifted_task_set`]), so the revision the rollback returns to is one
        // that is still SERVING. Read before the shift is taken off below, since taking it off
        // is what ends that hold.
        let holds_rollback_target = self
            .services
            .get(&key)
            .and_then(|service| service.traffic_shift.as_ref())
            .is_some_and(|shift| {
                shift.deployment_id == record.deployment_id && !shift.cleaned_up
            });
        // The TRAFFIC SHIFT the rollout being undone started is over: a rollback puts the
        // previous service revision back, so the revision that was being deployed is the one
        // whose task set is now replaced and the production traffic stays where it stood —
        // which is what "rolls back the deployment to the previous service revision" leaves.
        // Taken off here, with the shares it had moved put back on the revision production is
        // served out of, so the scheduler retires that task set like any other it is replacing
        // ([`Self::holds_unshifted_task_set`]) and the test path stops serving a revision the
        // service is no longer deploying.
        let undone = self.undo_traffic_shift(&key, &record.deployment_id);
        self.traffic_shift_rule_writes.extend(undone);
        // The service a rollout belongs to outlives it, but a rollout of a service that is
        // gone has nothing to put a revision back onto.
        let Some(service) = self.services.get_mut(&key) else {
            return Err(LifecycleHookRefusal::NoPreviousRevision);
        };
        // The rollout being undone is the one whose task set is now being replaced, exactly
        // as a forced redeployment replaces the one it supersedes.
        service.supersede_deployment();
        service.deployment_id = deployment_id;
        service.deployment_created_at = timestamp;
        service.deployment_updated_at = timestamp;
        service.deployment_rollout_completed = false;
        service.deployment_steady_due_at = Some(at + TRANSITION_SPAN);
        service.deployment_stable_due_at = Some(at + TRANSITION_SPAN);
        // `Service$version` does NOT move with a rollout: the member carries its modelled
        // default, which the recorded services report after every rollout they take, this
        // one included.
        service.task_definition = source.task_definition.clone();
        service.task_definition_arn = Some(definition.arn.clone());
        // A service revision IS a workload configuration, so running the previous one again
        // runs that same revision rather than minting a new one — which is the revision
        // `Rollback$serviceRevisionArn` names: "The ARN of the service revision deployed as
        // part of the rollback."
        service.service_revision_arn = source.target_service_revision_arn.clone();
        // The revision a rollback goes back to is still RUNNING when the rollout being undone
        // was holding it in place: "rolls back the deployment to the previous service revision"
        // is then a return to the task set that is already serving, so the redeployment ADOPTS
        // it rather than releasing it again ([`Self::retain_rolled_back_task_set`]).
        if holds_rollback_target {
            self.retain_rolled_back_task_set(&key, &record.deployment_id, &definition.arn);
        }
        // The scheduler brings the task set back in line with the revision the service runs
        // again — placing only what the retained tasks leave short, and retiring the tasks the
        // rollout being undone placed. A placement this emulator cannot hold leaves the task set
        // alone; the rollback itself is recorded either way, as the deployment it undoes is over.
        let _ = self.scale_service(&key, &definition, &record.region, at);
        self.redeploy_rolled_back_revision(&key, timestamp, at);
        // Written AFTER that redeployment: this rollout did not merely stop, it was rolled
        // back, and its rollback is still under way until the clock settles it.
        if let Some(record) = self.service_deployments.get_mut(arn) {
            record.status = SERVICE_DEPLOYMENT_ROLLBACK_IN_PROGRESS.to_string();
            record.status_reason = format!(
                "ECS deployment {} was rolled back to service revision {}.",
                record.deployment_id, source.target_service_revision_arn
            );
            record.finished_at = None;
            record.complete_due_at = None;
            record.hook_due_at = None;
            // A rollout that is being UNDONE waits at no lifecycle hook any more: the rollback
            // is the end it is heading for, so a hook of the stage it stood at that nobody
            // acted on — a second pause beside the one acted on, a function hook still
            // running — never gets its action or its answer, exactly as a stop leaves them
            // ([`Self::request_service_deployment_stop`]).
            //
            // No hook event is published for these: what the bus carries is a hook's OWN move
            // ([`super::super::deployment_events`], which states that boundary) — reached,
            // acted on, answered by its function, or timed out — and a hook taken off by the
            // END the ROLLOUT came to made no such move. That end is the rollout's own, and it
            // is what the rollout's own event announces; announcing it per hook as well would
            // report a verdict no hook reached.
            for hook in record
                .lifecycle_hooks
                .iter_mut()
                .filter(|hook| is_unresolved_hook_status(&hook.status))
            {
                hook.status = LIFECYCLE_HOOK_FAILED.to_string();
                hook.invoke_due_at = None;
            }
            record.pending_hook_stops.clear();
            record.pending_stages.clear();
            record.stage_due_at = None;
            record.rollback_due_at = Some(at + TRANSITION_SPAN);
            // WHICH rollout the rollback is waiting on: the redeployment that puts the
            // revision back, so a later release of the service settling is not read as this
            // rollback having been carried out
            // ([`Self::finish_rolled_back_deployments`]).
            record.rollback_deployment_id = Some(redeployment_id);
            record.rollback = Some(Rollback {
                // "The reason the rollback happened. For example, the circuit breaker
                // initiated the rollback operation" — whichever of them this rollback is,
                // as the caller of this rollback states it.
                reason: Some(rollback_reason.to_string()),
                started_at: Some(timestamp),
                service_revision_arn: Some(source.target_service_revision_arn.clone()),
            });
        }
        Ok(())
    }

    /// Hand the tasks of the revision a rollback puts back to the redeployment that puts it
    /// back: every task of `key`'s service that is still wanted running, runs the revision
    /// `revision_arn`, and was not placed by the rollout `undone_deployment_id` being rolled
    /// back.
    ///
    /// "ROLLBACK - Rolls back the deployment to the previous service revision": the rollback
    /// target is the revision the service was running BEFORE the rollout being undone, and a
    /// rollout that SHIFTS traffic keeps that revision running and serving production until its
    /// clean-up stage ("CLEAN_UP - The stage when the blue service revision has completely
    /// scaled down to 0 running tasks"). Going back to it before then is therefore a return to
    /// tasks that are already serving, not a release of new ones: the redeployment takes them
    /// over, so they keep running under their own addresses, with the load balancer
    /// registrations and the health the groups have already returned for them, and the
    /// scheduler places only what they leave the desired count short of. Replacing them instead
    /// would recycle the very capacity the rollback is protecting.
    ///
    /// Ownership of a service's task is `Task$startedBy` — "if an Amazon ECS service started
    /// the task, the `startedBy` parameter contains the deployment ID of that service" — so a
    /// task taken over carries the id of the rollout that now holds it, which is what every
    /// reader of a deployment's task set reads it by ([`Self::scale_service`]).
    fn retain_rolled_back_task_set(
        &mut self,
        key: &(String, String),
        undone_deployment_id: &str,
        revision_arn: &str,
    ) {
        let (cluster_name, service_name) = key;
        let Some(service) = self.services.get(key) else {
            return;
        };
        // Only the ECS scheduler's own rollout places the tasks of a service revision: the
        // other deployment controllers' tasks belong to a task set, which is what their
        // `startedBy` names ([`ServiceRecord::places_tasks`]).
        if !service.places_tasks() {
            return;
        }
        let deployment_id = service.deployment_id.clone();
        let retained: Vec<String> = self
            .tasks
            .values()
            .filter(|task| {
                task.cluster_name == *cluster_name
                    && task.service_name.as_deref() == Some(service_name.as_str())
                    && task.desired_status == STATUS_RUNNING
                    && task.is_active()
                    && task.task_definition_arn == revision_arn
                    && task.started_by.as_deref() != Some(undone_deployment_id)
                    && task.started_by.as_deref() != Some(deployment_id.as_str())
            })
            .map(|task| task.task_arn.clone())
            .collect();
        for arn in &retained {
            if let Some(task) = self.tasks.get_mut(arn) {
                task.started_by = Some(deployment_id.clone());
            }
        }
    }

    /// Run the revision a rollback puts back as a `Deployment` of `key`'s service, at `at`:
    /// the service's own rolling update of the revision going back in.
    ///
    /// The deployment state machine of that rollout begins here, exactly as it does for a
    /// release somebody asked for ([`Self::start_service_deployment`]), so a client watching
    /// the bus sees the service start deploying again
    /// ([`super::super::deployment_events`]). What it does NOT do is record a service
    /// deployment: the redeployment is how the rollback puts the revision back, and the
    /// service deployment it belongs to is the one being rolled back — which is also why it
    /// waits at no lifecycle hook, since a rollback that paused again would leave the service
    /// short of the revision it is going back to.
    ///
    /// The revision itself needs no capture: it was captured by the release that first rolled
    /// it out, and a revision IS a workload configuration, so running it again runs that same
    /// revision ([`Self::record_service_revision`]).
    fn redeploy_rolled_back_revision(
        &mut self,
        key: &(String, String),
        at: DateTime,
        now: SystemTime,
    ) {
        let Some(service) = self.services.get(key) else {
            return;
        };
        // Only the ECS scheduler's own rollout is a rollout of a service revision at all:
        // the other deployment controllers' tasks come from a task set
        // ([`ServiceRecord::places_tasks`]), so there is nothing here to announce.
        if !service.places_tasks() {
            return;
        }
        let service_arn = service.arn.clone();
        let deployment_id = service.deployment_id.clone();
        self.record_deployment_state_change(
            &service_arn,
            &deployment_id,
            ROLLOUT_IN_PROGRESS,
            &rollout_state_reason(&deployment_id, false),
            SystemTime::try_from(at).unwrap_or(now),
        );
    }
}
