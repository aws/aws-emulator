// SPDX-License-Identifier: CC0-1.0

//! The pass that reconciles a stack's newly deployed template with what the stack already has.
//!
//! One concern of [`super`] — the deployment WALK itself, which creates what is new, carries
//! forward what is unchanged and deletes what the deployment replaced or removed — carried here
//! so that pass and the per-stage helpers beside it each stay inside the line bound this project
//! holds a file to. Nothing about it changes: it reads the same module's own items through the
//! glob below.

use super::*;

/// Reconcile what a stack's newly deployed template declares with what the stack already
/// has: create what is new in the service that owns it, carry forward what is unchanged,
/// and delete what the deployment replaced or removed.
///
/// `region` is the stack's own Region: the resources live there, and it is what the
/// credential scope of every call this module makes names. `previous` is the set the
/// stack's last completed deployment left (empty for a create), which is what makes a
/// re-deploy of the same template a no-op rather than a second create — and what keeps a
/// resource another deployment created from being forgotten, so the stack's deletion still
/// deletes it.
///
/// Every dynamic reference the declarations carry whose store stands OUTSIDE the deployment
/// is resolved FIRST, by CloudFormation itself
/// ([`crate::state::dynamic_references::resolve_declared`]): one it cannot honour refuses
/// the whole deployment before any owning service is asked anything, so nothing is created
/// and [`Materialised::failure`] is the resolver's own diagnostic rather than a summary of
/// resources that failed. A reference whose store can hold a value the same deployment
/// creates is resolved as the resource carrying it is deployed
/// ([`crate::state::dynamic_references::resolve_as_deployed`]), so it fails that resource rather
/// than the deployment as a whole.
///
/// `refused` is a refusal CLOUDFORMATION itself reached before this walk — the deployment's
/// template imports an export nothing publishes
/// ([`crate::state::StoredStack::unresolved_cross_stack_failure`]) — and it is answered exactly as the
/// gate above answers one of its own: the walk is not entered, nothing is asked of any
/// owning service, and [`Materialised::failure`] is that diagnostic. `None` is a deployment
/// CloudFormation has nothing against, which is every rollback and every revert.
///
/// The resources are created in the order the template declares them. The first refusal
/// from an owning service stops the walk and is reported as [`Materialised::failure`]: the
/// resources created before it are still reported (with their `materialised` flag set), so
/// the stack's deletion can clean them up, and the ones after it are reported as the
/// declaration left them.
///
/// A resource the stack already has and this deployment re-declares with DIFFERENT
/// properties is UPDATED IN PLACE, through the owning service's own update API
/// ([`crate::state::provisioner::Provisioner::update`]): the resource keeps its identity, so
/// nothing is created and nothing is deleted, and the stack records the declared
/// configuration because that is the one now in force. Only a type with no update path
/// there, and a change the owning service refuses, leave the deployment with a failure —
/// never a success that dropped the caller's change.
///
/// `stack` is the stack the resources belong to: every resource this CREATES is created
/// carrying the tags CloudFormation gives it ([`StackProvenance::tags_for`]), so the
/// owning service's own tag read on the handle the stack publishes answers with the stack's
/// tags and the `aws:cloudformation:*` ones. A resource the deployment carries FORWARD is
/// brought back into step with that same set
/// ([`crate::state::provisioner::Provisioner::retag`]), since a deployment can state the stack's
/// tags differently with no resource's declaration changing at all; nothing is called about
/// a resource whose tags already agree with it, and a resource whose configuration change
/// the owning service refused is not re-tagged either.
///
/// Every resource the walk ACTS ON is recorded as a pair of transitions
/// ([`Materialised::transitions`]) — the one that opens it and the one that ends it — which
/// is what lets the stack's event stream name the resource a deployment failed on and carry
/// the owning service's own refusal. A resource the deployment leaves exactly as it found it
/// transitions through nothing and is recorded nowhere, and neither is one the walk never
/// reached.
///
/// `removal_policies` is what this walk does with the `DeletionPolicy` of a resource it
/// REMOVES — one the stack has and this deployment no longer declares ([`Policies`]). An
/// ordinary deployment reads the attribute, which is where CloudFormation stops managing the
/// resource; a deployment that is a stack's ROLLBACK passes what the operation being rolled
/// back was asked for ([`crate::state::StoredStack::rolled_back_resource_policies`]), since
/// `RetainExceptOnCreate` is documented to override that attribute for a resource the
/// operation itself created. The OLD physical resource of a replacement is governed by
/// `UpdateReplacePolicy` instead, so that walk reads no deletion policy either way.
pub async fn reconcile(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    stack: &StackProvenance,
    declared: Vec<StoredResource>,
    previous: &[StoredResource],
    refused: Option<String>,
    removal_policies: Policies,
) -> Materialised {
    let mut outcome = Materialised {
        // A deployment CLOUDFORMATION itself refused before this walk: nothing is asked of
        // any owning service for it, and every declaration is recorded as the declaration
        // left it by the tail below — the same treatment the gate just below gives a
        // refusal of its own.
        failure: refused,
        ..Materialised::default()
    };
    // The identifiers the owning services MINTED in this walk, each against the stand-in
    // the naming rules had computed for that resource ([`repoint_references`]).
    let mut minted: Vec<Minted> = Vec::new();
    // The resources of this walk whose own attributes are NOT PUBLISHED yet: a resource the
    // owning service is still bringing up, a custom resource held for its provider's answer,
    // and every resource withheld behind one of them ([`awaits_a_dependency`]).
    let mut unpublished: BTreeSet<String> = BTreeSet::new();
    // Every resource of this walk whose own provider REFUSED to carry the declaration out,
    // in the order the walk reached them, each against the verb its failure is summarised
    // under ([`failed_resource_summary`]).
    //
    // A deployment attempts every resource whose dependencies allow it, so one broken
    // resource does not stop the walk: each of them reports its own transitions, the ones
    // that depend on a failed resource are left alone ([`depends_on_a_failure`]), and the
    // stack-level reason names the whole set rather than the first of it.
    let mut failed: Vec<(String, &'static str)> = Vec::new();
    // ...and those of them whose failure is a name conflict CLOUDFORMATION ITSELF established
    // against a resource that was already there when the operation began, which is the
    // EXISTENCE check's own finding ([`Materialised::validation_errors`]).
    let mut deferred_conflicts: Vec<String> = Vec::new();
    // The physical resources this walk took down BEFORE creating what replaced them, for a
    // type whose replacement cannot hold two resources at once
    // ([`crate::state::template::replacement_deletes_first`]): each is gone already, so the cleanup
    // phase that takes down what this deployment replaced owes no call about it.
    let mut taken_down: BTreeSet<String> = BTreeSet::new();
    // The resources this walk has STARTED and not yet asked the owning service about: a
    // level of the stack's dependency relation is brought up TOGETHER, so the question
    // "does that service report this resource ready" is put where its answer is needed
    // rather than before the walk reaches the next declaration
    // ([`level_readiness::settle`]).
    let mut coming_up: Vec<level_readiness::ComingUp> = Vec::new();
    let mut declared = declared.into_iter();
    // Every `{{resolve:...}}` DYNAMIC REFERENCE the declarations carry whose store stands
    // OUTSIDE the deployment is resolved by CLOUDFORMATION ITSELF, here, before anything is
    // asked of any owning service: a reference no store can satisfy has no value, so there
    // is nothing to ask any service for. Such a reference is therefore CloudFormation's OWN
    // refusal of the deployment — no provider is called for ANY of the resources, and the
    // reason the stack reports is the resolver's diagnostic (which reference could not be
    // honoured, and why) rather than a summary of resources that tried and failed
    // ([`super::resource_failure_summary`]).
    //
    // A reference whose store can hold a value THIS deployment creates — a secret declared
    // beside the resource configured with it — is resolved further down instead, as the
    // resource carrying it is deployed.
    //
    // A deployment already refused above is not resolved against any store at all: that
    // refusal stands, and nothing is read for a deployment nothing will deploy.
    let mut resolutions = if outcome.failure.is_some() {
        BTreeMap::new()
    } else {
        match crate::state::dynamic_references::resolve_declared(ctx, region, declared.as_slice())
            .await
        {
            Ok(resolutions) => resolutions,
            Err(reason) => {
                // CLOUDFORMATION's own refusal, reached before any owning service was asked
                // anything: the stack's own failed event is what reports it, since no
                // resource of this deployment has one.
                outcome.failure = Some(reason);
                outcome.diagnosed = true;
                BTreeMap::new()
            }
        }
    };
    // A deployment the gate above refused deploys nothing: the walk is not entered, and
    // every declaration is recorded as the declaration left it by the tail below.
    //
    // ...and the HOOKS that judge the stack OPERATION rather than one of its resources run
    // HERE, before the walk creates anything: `PRE_PROVISION` is before the operation
    // provisions, so the verdict of a Hook that judges the whole operation is in before any
    // owning service is asked for anything — which is what lets a FAIL-mode Hook veto the
    // DEPLOYMENT, leaving nothing created at all, while a WARN one lets it go ahead with the
    // refusal recorded ([`hooks::ran_before_stack`]). Nothing is asked of any owning service
    // for an operation a Hook vetoed, so its reason is CLOUDFORMATION's own diagnostic, on the
    // stack's own events, exactly as the resolver's above is.
    if let Some(operation) = stack.stack_operation.as_ref().filter(|_| outcome.failure.is_none())
    {
        let (invocations, refused) = Box::pin(hooks::ran_before_stack(
            ctx,
            region,
            stack,
            operation,
            declared.as_slice(),
            &mut outcome.invoked_hooks,
        ))
        .await;
        outcome.stack_hooks = invocations;
        if let Some(refused) = refused {
            outcome.failure = Some(refused);
            outcome.diagnosed = true;
        }
    }
    while outcome.failure.is_none() {
        let Some(mut resource) = declared.next() else {
            break;
        };
        // The resource's record carries the document the stack RECORDS — a secure
        // reference's value is never one of them — while the owning service is asked for
        // the resource with the resolved one.
        let resolved = resolutions
            .remove(&resource.logical_id)
            .unwrap_or_else(|| {
                crate::state::dynamic_references::Resolution::verbatim(&resource.properties)
            });
        resource.properties = resolved.recorded;
        let mut deployed_properties = resolved.deployed;
        // A property of this resource naming one created EARLIER in this walk carries the
        // stand-in id that resource had when the declaration was resolved, which is not the
        // id its owning service went on to mint. The reference is re-pointed at the minted
        // one before anything is asked about this resource, so the create carries the
        // identifier its service knows the dependency by — and so the comparison below
        // reads an UNCHANGED declaration as unchanged. Both documents the resolution left
        // are re-pointed, since both name that dependency.
        //
        // Only with the pairs of the resources this one READS ([`pairs_for`]): a value that
        // merely coincides with another resource's stand-in is the value this declaration
        // itself asked for.
        let pairs = pairs_for(&resource.logical_id, &stack.dependencies, &minted);
        let declaration = stack.declarations.get(&resource.logical_id);
        repoint_references(
            &mut resource.properties,
            declaration,
            &stack.dependencies,
            &pairs,
        );
        repoint_references(
            &mut deployed_properties,
            declaration,
            &stack.dependencies,
            &pairs,
        );
        // ...and so is the resource's OWN IDENTITY, for a type whose physical id is the NAME
        // its declaration states. A name the template COMPOSES out of a dependency's
        // identifier (`/aws/<service>/<kind>/${Api.ApiId}`) was computed before that
        // dependency's create had minted the identifier, so the name the naming rules
        // produced carries the stand-in. The resource has to be created — and reported — under
        // the name its declaration resolves to NOW: that is the name every other reader of
        // the same dependency builds, so a group created under the stand-in is one a child
        // resolved later (a resource withheld behind a dependency still coming up, an output,
        // a client's own call) addresses in vain.
        repoint_identity(&mut resource, &pairs);
        // THIS is where the level the walk has just started is asked about: the declaration
        // in hand READS a resource the walk started and has not had an answer about yet, and
        // "a resource that depends on another is scheduled only once that one has finished",
        // so the answers are needed now. Asking here rather than as each resource was
        // created is what makes the resources of one level come up TOGETHER — a level of
        // several costs about one coming-up window, not one each
        // ([`level_readiness::settle`]). Everything below judges the answers exactly as it
        // did when they were read inline: a resource that failed holds back what reads it,
        // and one still coming up is withheld behind a wait of its own.
        if !coming_up.is_empty()
            && awaits_a_dependency(&resource.logical_id, &stack.dependencies, &unpublished)
        {
            let reads = needed_by(&stack.dependencies, &resource.logical_id);
            Box::pin(level_readiness::settle(
                ctx,
                region,
                &mut coming_up,
                Some(&reads),
                &mut outcome,
                &mut failed,
                &mut unpublished,
            ))
            .await;
        }
        // A resource the walk could not carry out holds back every resource that DEPENDS on
        // it: what such a declaration reads is the resource that failed, so there is nothing
        // its owning service could be asked for, and CloudFormation records no transition for
        // a resource it never attempted. The record is the declaration — carried forward
        // where the stack already had the resource, which still exists in its owning service.
        if depends_on_a_failure(&resource.logical_id, &stack.dependencies, &failed) {
            if let Some(existing) = previous.iter().find(|existing| {
                already_deployed(existing) && is_same_resource(existing, &resource)
            }) {
                carry_forward(existing, &mut resource);
            }
            outcome.resources.push(resource);
            continue;
        }
        // A resource whose declaration READS something a resource it depends on has not
        // published yet is not acted on in this pass at all — whether this deployment would
        // create it or the stack already has it. A CUSTOM RESOURCE's attributes are the `Data`
        // its provider answers with, so a declaration naming one through `Fn::GetAtt` carries
        // no value until THAT request's answer is in hand: acting on it now would ask the
        // owning service for the previous answer's value, or for a document the template does
        // not describe. It is held at a wait of its own
        // ([`crate::state::stabilising::Awaited::Deferred`]) and acted on by the pass that runs when
        // those waits release ([`deferred::resume`]) — which is the order CloudFormation
        // deploys a stack's resources in: "a resource that depends on another is scheduled only
        // once that one has finished".
        //
        // The same hold covers a declaration whose read had nothing to resolve against when
        // this deployment's documents were computed — an attribute a resource of this same
        // deployment only publishes once its owning service has created it, which the resolved
        // document therefore carries no member for at all
        // ([`StackProvenance::reads_unpublished_attributes`]). Such a resource is withheld even
        // where the resource it reads is up already, because what the walk holds for it is a
        // document resolved before that value existed.
        if awaits_a_dependency(&resource.logical_id, &stack.dependencies, &unpublished)
            || stack
                .reads_unpublished_attributes
                .contains(&resource.logical_id)
        {
            unpublished.insert(resource.logical_id.clone());
            // The record the stack already has, so a withheld resource keeps its identity and
            // what its owning service reported about it while it waits; the declaration it is
            // acted on with is resolved again by the pass that resumes it
            // ([`crate::state::StoredStack::resolve_deferred_declarations`]).
            let held = previous
                .iter()
                .find(|existing| already_deployed(existing) && is_same_resource(existing, &resource));
            let reported_state = match held {
                Some(existing) => {
                    carry_forward(existing, &mut resource);
                    crate::state::resource_status::UPDATE_IN_PROGRESS
                }
                None => crate::state::resource_status::CREATE_IN_PROGRESS,
            };
            outcome.stabilising.push(Stabilising {
                awaited: crate::state::stabilising::Awaited::Deferred,
                logical_id: resource.logical_id.clone(),
                resource_type: resource.resource_type.clone(),
                physical_resource_id: resource.physical_resource_id.clone(),
                reported_state: reported_state.to_string(),
                provider_request: None,
                awaited_operation: None,
            });
            outcome.resources.push(resource);
            continue;
        }
        if let Some(existing) = previous.iter().find(|existing| {
            already_deployed(existing) && is_the_declared_resource(existing, &resource)
        }) {
            // The stack already has exactly this resource and the deployment did not change
            // its identity, so nothing is created again; what the owning service reported
            // about it, and the configuration it really has, are carried forward.
            let declared_properties = resource.properties.clone();
            // What THIS declaration publishes for the resource: the attributes it states
            // itself ([`crate::state::stack::published_from_a_declared_property`] is the one reading of
            // which those are), which are what a reference to the resource reads once the
            // owning service has applied the change below. Read before the record in force is
            // carried forward over them.
            let declared_attributes: ::std::collections::BTreeMap<String, String> = {
                let states_them = crate::state::stack::published_from_a_declared_property(&resource);
                resource
                    .attributes
                    .iter()
                    .filter(|(name, _)| states_them.contains(name.as_str()))
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect()
            };
            // What the record states is not always what the owning service holds: a change
            // that service refused PART WAY left the resource carrying some of it, and the
            // deployment that puts such a resource back declares its configuration again
            // whatever the records say ([`StackProvenance::reapplied`]).
            let changed = declared_properties != existing.properties
                || stack.reapplied.contains(&resource.logical_id)
                // ...and a resource the owning service re-deploys on EVERY deployment of the
                // stack that declares it is asked for whatever the records say about its
                // declaration: a nested stack is a stack of its own, and the update of the
                // stack that declares it is an update of that stack too
                // ([`Owner::reconciled_by_every_update`]).
                || owner_for(&resource.resource_type)
                    .is_some_and(Owner::reconciled_by_every_update);
            carry_forward(existing, &mut resource);
            if changed {
                // ...but this deployment asks for a DIFFERENT configuration of a resource
                // that already exists. CloudFormation applies such a change THROUGH the
                // owning service's own update API, and the stack completes: the resource
                // keeps its identity, so nothing is created and nothing is deleted. The
                // call that applies it is the type's own entry
                // ([`crate::state::provisioner::Provisioner::update`]); a type with no update
                // path there has nothing asked of its service, and the change is reported
                // as NOT applied rather than as a success that dropped the caller's
                // change.
                outcome.transitions.push(
                    ResourceTransition::starting(
                        &resource,
                        crate::state::resource_status::UPDATE_IN_PROGRESS,
                    )
                    .applying(&declared_properties),
                );
                // A CUSTOM RESOURCE's changed declaration is applied by its PROVIDER, not by
                // an owning service: the `Update` request carries the resource's current
                // `PhysicalResourceId` and the `OldResourceProperties` it was last declared
                // with, and the resource is held until the provider answers. An answer naming
                // a DIFFERENT physical id has REPLACED the resource, whose cleanup `Delete`
                // of the old one is sent when that answer lands
                // ([`advance_stabilisations`]).
                if custom_resource::is_custom_resource(&resource.resource_type) {
                    // The same declaration rule the create is held to: a changed
                    // declaration whose `ServiceTimeout` is outside the documented range is
                    // refused before the provider is sent the `Update`.
                    if let Some(reason) =
                        custom_resource::service_timeout_refusal(&deployed_properties)
                    {
                        failed.push((
                            resource.logical_id.clone(),
                            crate::state::failed_action::UPDATE,
                        ));
                        outcome.transitions.push(
                            ResourceTransition::finished(
                                &resource,
                                crate::state::resource_status::UPDATE_FAILED,
                                Some(reason.to_string()),
                            )
                            .applying(&declared_properties),
                        );
                        outcome.resources.push(resource);
                        continue;
                    }
                    let request_id = custom_resource::new_request_id();
                    let call = custom_resource::ProviderCall {
                        request_type: custom_resource::request_type::UPDATE,
                        request_id: &request_id,
                        stack_id: &stack.stack_id,
                        logical_resource_id: &resource.logical_id,
                        resource_type: &resource.resource_type,
                        properties: &deployed_properties,
                        physical_resource_id: Some(&resource.physical_resource_id),
                        old_properties: Some(&existing.properties),
                    };
                    let sent = custom_resource::send(ctx, region, &call).await;
                    match sent {
                        Ok(response_url) => {
                            let request = call.remembered(&response_url);
                            // The configuration the provider was asked for is the DECLARED
                            // one, which is what the stack records — exactly as it records an
                            // owning service's applied change.
                            resource.properties = declared_properties.clone();
                            outcome.stabilising.push(Stabilising {
                                awaited: crate::state::stabilising::Awaited::Updated,
                                logical_id: resource.logical_id.clone(),
                                resource_type: resource.resource_type.clone(),
                                physical_resource_id: resource.physical_resource_id.clone(),
                                reported_state: crate::state::resource_status::UPDATE_IN_PROGRESS
                                    .to_string(),
                                provider_request: Some(request),
                                awaited_operation: None,
                            });
                            // The attributes in force are the `Data` the answer to THIS
                            // request will carry, so nothing that reads one of them is
                            // asked for with the previous answer's value
                            // ([`awaits_a_dependency`]).
                            unpublished.insert(resource.logical_id.clone());
                            outcome.transitions.push(ResourceTransition::finished(
                                &resource,
                                crate::state::resource_status::UPDATE_COMPLETE,
                                None,
                            ));
                            outcome.resources.push(resource);
                            continue;
                        }
                        Err(refusal) => {
                            failed.push((
                                resource.logical_id.clone(),
                                crate::state::failed_action::UPDATE,
                            ));
                            outcome.transitions.push(
                                ResourceTransition::finished(
                                    &resource,
                                    crate::state::resource_status::UPDATE_FAILED,
                                    Some(handler_failure_reason(
                                        None,
                                        &refusal,
                                        &resource.physical_resource_id,
                                    )),
                                )
                                .applying(&declared_properties),
                            );
                            outcome.resources.push(resource);
                            continue;
                        }
                    }
                }
                // The dynamic references resolved as the resource is DEPLOYED, resolved
                // here: the document the owning service is asked to change the resource
                // with carries the value the store holds now, while the record the stack
                // keeps of it still carries the reference
                // ([`crate::state::dynamic_references::resolve_as_deployed`]). A reference that
                // cannot be honoured leaves nothing to ask that service for, so the change
                // fails carrying the resolver's own diagnostic. After the custom-resource
                // arm above, and so never applied to one, for the reason the create's own
                // call records.
                if let Err(reason) = crate::state::dynamic_references::resolve_as_deployed(
                    ctx,
                    region,
                    &resource.resource_type,
                    &mut deployed_properties,
                )
                .await
                {
                    failed.push((resource.logical_id.clone(), crate::state::failed_action::UPDATE));
                    outcome.transitions.push(
                        ResourceTransition::finished(
                            &resource,
                            crate::state::resource_status::UPDATE_FAILED,
                            Some(reason),
                        )
                        .applying(&declared_properties),
                    );
                    Box::pin(roll_back_failed_resource(
                        ctx,
                        region,
                        stack,
                        &mut resource,
                        existing,
                        &mut outcome,
                        // The owning service was asked for this change, so the revert is asked
                        // of it too — and it HOLDS the resource, since the refusal came from
                        // somewhere else entirely.
                        FailedRevert::Reapplied,
                    ))
                    .await;
                    outcome.resources.push(resource);
                    continue;
                }
                // A changed declaration may no more claim a key in the reserved namespace
                // than the one that created the resource could: the change fails carrying the
                // same sentence and the owning service is not asked to apply it, for the
                // reason the create's own gate records
                // ([`crate::state::stack_tags::declared_resource_tag_refusal`]).
                if let Some(reason) =
                    crate::state::stack_tags::declared_resource_tag_refusal(&deployed_properties)
                {
                    failed.push((resource.logical_id.clone(), crate::state::failed_action::UPDATE));
                    outcome.transitions.push(
                        ResourceTransition::finished(
                            &resource,
                            crate::state::resource_status::UPDATE_FAILED,
                            Some(reason.to_string()),
                        )
                        .applying(&declared_properties),
                    );
                    Box::pin(roll_back_failed_resource(
                        ctx,
                        region,
                        stack,
                        &mut resource,
                        existing,
                        &mut outcome,
                        // The owning service was asked for this change, so the revert is asked
                        // of it too — and it HOLDS the resource, since the refusal came from
                        // somewhere else entirely.
                        FailedRevert::Reapplied,
                    ))
                    .await;
                    outcome.resources.push(resource);
                    continue;
                }
                // ...nor under an `UpdatePolicy` CLOUDFORMATION itself refuses: a policy
                // stating a share of the group that is no share of one states what no update
                // could be carried out under, so the change fails with CloudFormation's own
                // account of it and the owning service is not asked to apply anything — the
                // group is left exactly as it is
                // ([`crate::state::group_update_policy`]).
                if let Some(reason) =
                    crate::state::provisioner::compute_fleet::instance_refresh::refused_policy(
                        stack, &resource,
                    )
                {
                    failed.push((resource.logical_id.clone(), crate::state::failed_action::UPDATE));
                    // The rollback declares this resource's previous configuration again all
                    // the same ([`Materialised::part_changed`]): its update was opened and
                    // failed, and the record still states the configuration in force — so a
                    // revert judged on the records alone would ask the owning service for
                    // nothing and report no revert at all of a resource whose update did fail.
                    outcome.part_changed.insert(resource.logical_id.clone());
                    outcome.transitions.push(
                        ResourceTransition::finished(
                            &resource,
                            crate::state::resource_status::UPDATE_FAILED,
                            Some(reason),
                        )
                        .applying(&declared_properties),
                    );
                    Box::pin(roll_back_failed_resource(
                        ctx,
                        region,
                        stack,
                        &mut resource,
                        existing,
                        &mut outcome,
                        // Nothing was asked of the owning service, so there is nothing of this
                        // change for a revert to put back — and nothing it answered says it
                        // does not hold the resource.
                        FailedRevert::Reapplied,
                    ))
                    .await;
                    outcome.resources.push(resource);
                    continue;
                }
                // ...and an Auto Scaling group whose `UpdatePolicy` carries an
                // `AutoScalingScheduledAction` asking for it has the group-size properties this
                // update does not CHANGE left out of what the owning service is asked for, so
                // the size a scaling schedule moved out of band survives a deployment that
                // changes something else of the group
                // ([`crate::state::group_update_policy::GroupUpdatePolicy::omit_unmodified_group_size`]).
                // Applied to the document that is SENT rather than to the record the stack
                // keeps, exactly as the resolved dynamic references above are: the stack goes on
                // recording the declaration the template states.
                if let Some(policy) =
                    crate::state::group_update_policy::for_resource(stack, &resource.logical_id)
                {
                    policy.omit_unmodified_group_size(
                        &existing.properties,
                        &declared_properties,
                        &mut deployed_properties,
                    );
                }
                // Which CodeDeploy DEPLOYMENT, if any, is what carries this change out: an
                // `AWS::Lambda::Alias` whose declaration hands its traffic shift to CodeDeploy
                // is moved by a deployment in the group its `UpdatePolicy` names rather than by
                // CloudFormation ([`codedeploy_alias_deployment::planned`]).
                let shifted_by_codedeploy =
                    codedeploy_alias_deployment::planned(stack, &resource, &deployed_properties);
                // ...and the deployment that was really created for it, which is the operation
                // this resource's wait asks CodeDeploy about
                // ([`Stabilising::awaited_operation`]).
                let mut awaited_operation: Option<String> = None;
                let applied = match owner_for(&resource.resource_type) {
                    Some(provisioner) => {
                        // A change that hands an IAM ROLE to this service is applied only if
                        // the principal that asked for the deployment may pass that role, for
                        // the reason the create's own gate records ([`crate::state::pass_role`]).
                        match crate::state::pass_role::refusal(&deployed_properties) {
                            Some(refused) => Err(refused),
                            None => match shifted_by_codedeploy.as_ref() {
                                // A Lambda ALIAS whose declaration hands its traffic shift to
                                // CodeDeploy is not moved by CloudFormation at all: the change
                                // is carried out by a DEPLOYMENT in the group its
                                // `UpdatePolicy` names, and the resource's update is finished
                                // when CodeDeploy reports that deployment succeeded — which is
                                // the operation this resource's wait then asks that service
                                // about ([`codedeploy_alias_deployment`]).
                                Some(shift) => {
                                    Box::pin(codedeploy_alias_deployment::start(
                                        ctx,
                                        region,
                                        &resource,
                                        &deployed_properties,
                                        shift,
                                    ))
                                    .await
                                    .map(|started| {
                                        awaited_operation = Some(started.deployment_id);
                                        Some(started.created)
                                    })
                                }
                                // The call is the stack's, made under its service role and
                                // about THIS resource ([`crate::state::service_role`]).
                                // BOXED, for the reason the create's own call below records:
                                // the call's future is the owning service's whole handler, and
                                // holding one of those inline in this walk's state machine is
                                // what takes a deployment of a wide template past the thread's
                                // stack.
                                None => Box::pin(crate::state::service_role::on_resource(
                                    crate::state::service_role::target_of(&resource),
                                    provisioner.update(
                                        ctx,
                                        region,
                                        &resource,
                                        &deployed_properties,
                                        &stack.tags_for(&resource.logical_id),
                                        &stack.capabilities,
                                        // Whether this deployment is putting a configuration
                                        // BACK, which decides what is asked of a resource that
                                        // is itself undoing its own failed operation
                                        // ([`StackProvenance::putting_back`]).
                                        stack.putting_back,
                                    ),
                                ))
                                .await,
                            },
                        }
                    }
                    // Nothing exists in any owning service for this type, so there is
                    // nothing anywhere to change: the stack's own record IS the resource,
                    // and the declared configuration is applied by recording it.
                    None => Ok(Some(Created::default())),
                };
                // ...and what the resource's own `UpdatePolicy` asks for BESIDE that change,
                // for an Auto Scaling group: a group whose declaration carries an
                // `AutoScalingInstanceRefresh` has the replacement of its instances carried out
                // by Amazon EC2 Auto Scaling, under exactly the preferences the policy states,
                // once the group's own configuration change is applied — so a preference that
                // service refuses, and a policy CloudFormation refuses, fail the resource's
                // update exactly as a refused configuration change does
                // ([`crate::state::provisioner::compute_fleet::instance_refresh`]). BOXED for
                // the reason the change's own call above is.
                let applied = {
                    use crate::state::provisioner::compute_fleet::instance_refresh;
                    match applied {
                        Ok(Some(updated)) => match instance_refresh::planned(
                            stack,
                            &resource,
                            &existing.properties,
                            &declared_properties,
                        ) {
                            None => Ok(Some(updated)),
                            Some(policy) => {
                                Box::pin(instance_refresh::start(
                                    ctx,
                                    region,
                                    &resource.physical_resource_id,
                                    &policy,
                                ))
                                .await
                                .map(|started| {
                                    // The refresh the resource's update is now held open on:
                                    // the instances the policy asked to be replaced are
                                    // replaced by that refresh, so the change this deployment
                                    // asked for is finished when the owning service reports
                                    // the refresh over
                                    // ([`Stabilising::awaited_operation`]). A STAGED refresh
                                    // is not one the deployment waits out
                                    // ([`instance_refresh::Started::held_open`]).
                                    if started.held_open {
                                        awaited_operation = Some(started.instance_refresh_id);
                                    }
                                    Some(updated)
                                })
                            }
                        },
                        applied => applied,
                    }
                };
                match applied {
                    // The owning service applied it, so the configuration in force is the
                    // DECLARED one — which is what the stack records, and what a later
                    // deployment and drift detection compare against. The transition that
                    // ENDS the resource is pushed after the tags are in step too, below, so
                    // `UPDATE_COMPLETE` means both halves of the change landed.
                    Ok(Some(updated)) => {
                        // An update that answers with a DIFFERENT physical id did not
                        // change the resource that was there: it REPLACED it. The stack
                        // publishes the id the owning service just minted, and what becomes
                        // of the resource it replaced is that resource's own
                        // `UpdateReplacePolicy` — the attribute that governs the OLD physical
                        // resource of a replacement, read here exactly as the cleanup walk of
                        // a replacement the stack itself created reads it
                        // ([`Policies::Replaced`]), whose documented default is to delete it.
                        let superseded = match &updated.physical_resource_id {
                            Some(minted) if *minted != resource.physical_resource_id => {
                                let replaced = resource.clone();
                                resource.physical_resource_id = minted.clone();
                                Some(replaced)
                            }
                            _ => None,
                        };
                        // The change is in force, so what the resource publishes follows from
                        // the declaration that was applied: "Fn::GetAtt returns the value of
                        // an attribute from a resource in the template", and an attribute
                        // whose value is one of that resource's declared properties moves with
                        // it.
                        resource.attributes.extend(declared_attributes.clone());
                        // The values the resource published BEFORE the owning service
                        // answered, which are the ones every declaration of this deployment
                        // was resolved against: the ones the declaration itself publishes,
                        // just installed, over what the record in force carried.
                        let published_before = resource.attributes.clone();
                        // ...and the values that service reports for the resource, which are
                        // the ones it decides rather than the template.
                        resource.attributes.extend(updated.attributes);
                        resource.properties = declared_properties.clone();
                        if let Some(replaced) = superseded {
                            // `Retain` "keeps the resource without deleting" it, so nothing at
                            // all is asked of the owning service about the one this update
                            // replaced: it stays exactly as it is and goes on serving its own
                            // clients, which is the whole of what the attribute asks for.
                            let retained = policy_of(&replaced, Policies::Replaced)
                                == crate::state::deletion_policy::RETAIN;
                            if let Some(owner) =
                                owner_for(&replaced.resource_type).filter(|_| !retained)
                            {
                                // What the owning service answers changes nothing about
                                // this deployment: the replacement is already in force, and
                                // a resource it could not take down is not a resource the
                                // stack still publishes.
                                let _taken_down =
                                    Box::pin(owner.delete(ctx, region, &replaced, None)).await;
                            }
                        }
                        // ...and whether the change has been CARRIED OUT is that service's
                        // to say, exactly as it is for a create: a change it accepted
                        // without having applied it yet holds the resource — and so the
                        // operation — open until it reports the resource ready again
                        // ([`crate::state::stabilising::Awaited::Updated`]). A type whose change
                        // takes effect as the call answers reports `Ready` without asking
                        // anything, so nothing waits for it.
                        let readiness = match owner_for(&resource.resource_type) {
                            Some(provisioner) => {
                                // Boxed for the reason the change's own call above is.
                                Box::pin(provisioner.readiness(
                                    ctx,
                                    region,
                                    &resource.physical_resource_id,
                                    Some(&resource.properties),
                                    // The operation of the owning service this change was
                                    // carried out as, where it was one
                                    // ([`Stabilising::awaited_operation`]).
                                    awaited_operation.as_deref(),
                                    // Whether this deployment is putting a configuration
                                    // BACK, which decides what a resource already resting in
                                    // the state its own rollback left means
                                    // ([`StackProvenance::putting_back`]).
                                    stack.putting_back,
                                ))
                                .await
                            }
                            None => Ok(Readiness::Ready),
                        };
                        match readiness {
                            // The change is in force as the call answered, so the values the
                            // owning service publishes for the resource now that it is up are
                            // read here ([`merge_published_attributes`]) — the same read the
                            // pass that releases a readiness wait makes.
                            Ok(Readiness::Ready) => {
                                Box::pin(merge_published_attributes(
                                    ctx,
                                    region,
                                    &mut resource,
                                ))
                                .await;
                            }
                            Ok(Readiness::Pending(state)) => {
                                outcome.stabilising.push(Stabilising {
                                    awaited: crate::state::stabilising::Awaited::Updated,
                                    logical_id: resource.logical_id.clone(),
                                    resource_type: resource.resource_type.clone(),
                                    physical_resource_id: resource
                                        .physical_resource_id
                                        .clone(),
                                    reported_state: state,
                                    provider_request: None,
                                    awaited_operation: awaited_operation.clone(),
                                });
                                // The change is NOT in force yet, so this resource has not
                                // published it: nothing that depends on it is acted on in this
                                // pass either, exactly as nothing depending on a resource that
                                // is still being CREATED is ([`awaits_a_dependency`], and the
                                // custom-resource change above, which holds its dependents for
                                // the same reason). "A resource that depends on another is
                                // scheduled only once that one has finished", and a change the
                                // owning service has accepted without carrying out has not
                                // finished — so a dependent acted on now would be asked for
                                // against the configuration the resource still has.
                                unpublished.insert(resource.logical_id.clone());
                            }
                            // That service says the change is not going to take effect, so
                            // waiting it out would report a resource as changed that is not:
                            // the update of this resource failed, carrying what that service
                            // reported — its own account of the resource, or the call of this
                            // provider's it refused.
                            Ok(ref failure @ (Readiness::Failed(_) | Readiness::Refused(_))) => {
                                failed.push((
                                    resource.logical_id.clone(),
                                    crate::state::failed_action::UPDATE,
                                ));
                                outcome.transitions.push(
                                    ResourceTransition::finished(
                                        &resource,
                                        crate::state::resource_status::UPDATE_FAILED,
                                        Some(provider_failure_reason(
                                            owner_for(&resource.resource_type),
                                            &resource.physical_resource_id,
                                            failure,
                                        )),
                                    )
                                    .applying(&declared_properties),
                                );
                                Box::pin(roll_back_failed_resource(
                                    ctx,
                                    region,
                                    stack,
                                    &mut resource,
                                    existing,
                                    &mut outcome,
                                    // The owning service was asked for this change, so the
                                    // revert is asked of it too: it accepted the change and
                                    // reported the resource, so it holds it.
                                    FailedRevert::Reapplied,
                                ))
                                .await;
                                outcome.resources.push(resource);
                                continue;
                            }
                            // The service could not be asked at all. One unanswered read is
                            // no evidence about the resource, and the change WAS accepted,
                            // so the wait is opened and the next read asks again — exactly
                            // as a create's is.
                            Err(_) => {
                                outcome.stabilising.push(Stabilising {
                                    awaited: crate::state::stabilising::Awaited::Updated,
                                    logical_id: resource.logical_id.clone(),
                                    resource_type: resource.resource_type.clone(),
                                    physical_resource_id: resource
                                        .physical_resource_id
                                        .clone(),
                                    reported_state: crate::state::resource_status::UPDATE_IN_PROGRESS
                                        .to_string(),
                                    provider_request: None,
                                    awaited_operation: awaited_operation.clone(),
                                });
                            }
                        }
                        // The values this resource publishes NOW are the ones a declaration
                        // that reads it has to carry: an update that MOVED one of them — a
                        // launch template's version numbers, which `CreateLaunchTemplateVersion`
                        // decides — leaves every declaration this deployment resolved against
                        // the old value out of date, so nothing that reads one of them is
                        // deployed with the value in force BEFORE this change. The resource is
                        // marked exactly as a custom resource whose own `Update` is outstanding
                        // is ([`awaits_a_dependency`]): what reads it is withheld and resolved
                        // once more against the records as they then stand
                        // ([`deferred::resume`]) — which only a deployment whose declarations
                        // can be resolved again can do
                        // ([`StackProvenance::declarations_resolve_again`]).
                        if stack.declarations_resolve_again
                            && resource.attributes != published_before
                        {
                            unpublished.insert(resource.logical_id.clone());
                        }
                    }
                    Ok(None) => {
                        let unsupported = format!(
                            "NotImplemented: this emulator does not change the properties of \
                             an existing {} in place; the resource was left as it is.",
                            resource.resource_type
                        );
                        failed.push((
                            resource.logical_id.clone(),
                            crate::state::failed_action::UPDATE,
                        ));
                        outcome.transitions.push(
                            ResourceTransition::finished(
                                &resource,
                                crate::state::resource_status::UPDATE_FAILED,
                                Some(unsupported),
                            )
                            .applying(&declared_properties),
                        );
                        Box::pin(roll_back_failed_resource(
                            ctx,
                            region,
                            stack,
                            &mut resource,
                            existing,
                            &mut outcome,
                            // Nothing was asked of the owning service at all here, so nothing
                            // it answered says the resource is not there.
                            FailedRevert::Reapplied,
                        ))
                        .await;
                        outcome.resources.push(resource);
                        continue;
                    }
                    Err(refusal) => {
                        // A change the provider itself refused because the OWNING SERVICE
                        // cannot make it at all ([`CREATE_ONLY_PROPERTY`]) changed nothing
                        // anywhere, and has no call in the other direction either: the rollback
                        // of this resource is the one that cannot be carried out, carrying the
                        // refusal its own event reports ([`Materialised::unappliable_change`]).
                        //
                        // Every other refusal is the owning service's answer to a change it WAS
                        // asked for. A change reaches it as several calls, so what it has
                        // carried out of this one is its own to say: the resource may be
                        // PART-CHANGED, and the rollback of this deployment declares its
                        // previous configuration again there rather than reading the record and
                        // concluding there is nothing to put back
                        // ([`Materialised::part_changed`]).
                        //
                        // ...with ONE exception, which is the resource that is not THERE. A
                        // refusal in the not-found class ([`HANDLER_ERROR_NOT_FOUND`]) may be
                        // about the resource itself or about something its declaration merely
                        // NAMES, and which it is decides what the rollback has to do — so it is
                        // settled by asking the owning service itself, through the read that
                        // service serves for the type ([`Owner::actual_configuration`], whose
                        // `Gone` is that service answering that it no longer holds the
                        // resource). A resource it does not hold is one no call of this change
                        // altered and one no revert can alter either
                        // ([`Materialised::absent_from_owning_service`]).
                        let unappliable = refusal.code == CREATE_ONLY_PROPERTY;
                        let absent = !unappliable
                            && handler_error_code(&refusal.code) == HANDLER_ERROR_NOT_FOUND
                            && match owner_for(&resource.resource_type) {
                                // Boxed, like every other call this walk makes from inside a
                                // future this big.
                                Some(owner) => matches!(
                                    Box::pin(owner.actual_configuration(ctx, region, &resource))
                                        .await,
                                    Ok(ActualConfiguration::Gone)
                                ),
                                None => false,
                            };
                        if unappliable {
                            // Composed here, where the refusal is: the rollback's own event
                            // carries the same provider report as this one, under the token of
                            // the resource request IT is ([`handler_failure_reason`] mints one
                            // per call).
                            outcome.unappliable_change.insert(
                                resource.logical_id.clone(),
                                handler_failure_reason(
                                    owner_for(&resource.resource_type),
                                    &refusal,
                                    &resource.physical_resource_id,
                                ),
                            );
                        } else if absent {
                            outcome
                                .absent_from_owning_service
                                .insert(resource.logical_id.clone());
                        } else {
                            outcome.part_changed.insert(resource.logical_id.clone());
                        }
                        failed.push((
                            resource.logical_id.clone(),
                            crate::state::failed_action::UPDATE,
                        ));
                        outcome.transitions.push(
                            ResourceTransition::finished(
                                &resource,
                                crate::state::resource_status::UPDATE_FAILED,
                                Some(handler_failure_reason(
                                    owner_for(&resource.resource_type),
                                    &refusal,
                                    &resource.physical_resource_id,
                                )),
                            )
                            .applying(&declared_properties),
                        );
                        // ...and what the revert of THIS resource then takes: where no call can
                        // make the change back it is reported failed rather than attempted,
                        // carrying the same provider report under a token of its own; where that
                        // service does not hold the resource there is nothing to put back and
                        // nothing to ask it for; and everything else is declared again through
                        // its own update API ([`FailedRevert`]).
                        let revert = if unappliable {
                            FailedRevert::Unappliable(handler_failure_reason(
                                owner_for(&resource.resource_type),
                                &refusal,
                                &resource.physical_resource_id,
                            ))
                        } else if absent {
                            FailedRevert::NothingToPutBack
                        } else {
                            FailedRevert::Reapplied
                        };
                        Box::pin(roll_back_failed_resource(
                            ctx,
                            region,
                            stack,
                            &mut resource,
                            existing,
                            &mut outcome,
                            revert,
                        ))
                        .await;
                        outcome.resources.push(resource);
                        continue;
                    }
                }
            }
            // The tags CloudFormation gives the resource are brought back into step AFTER
            // the configuration change, whether or not the declaration changed: a stack
            // operation's `Tags` are propagated to the resources in the stack, and a
            // deployment can state them differently with no resource's declaration changing
            // at all — while a configuration change the owning service REFUSED has already
            // left the loop, so a refused deployment does not re-tag what it could not
            // change. Only a type with a re-tagging arm has anything asked of its service
            // ([`crate::state::provisioner::Provisioner::retag`]), and that arm is idempotent, so a
            // resource whose tags already agree with the set has nothing called about it.
            //
            // A resource this deployment ADOPTS is tagged here too, and that is where its tags
            // come from at all: nothing created it, so the set CloudFormation gives a resource
            // it manages was never applied to it ([`StackProvenance::adopted`]).
            let adopting = stack.adopted.contains(&resource.logical_id);
            // ...and a deployment that states the stack's tags DIFFERENTLY is a change to this
            // resource even where its declaration is untouched: the stack's tags are the tags
            // of the resources it manages, so such a resource is UPDATED by this operation —
            // which is what its status and its events report — exactly as the plan of the same
            // deployment reports it ([`crate::state::change_plan::tag_changes`]). So is a resource
            // being ADOPTED, whatever the stack's tags are: what changes there is WHOSE the
            // resource now is — it comes under the stack's management, under this logical id,
            // which is what CloudFormation's own three records state
            // ([`StackProvenance::tags_for`]) — so adopting a resource a service tags is that
            // resource's own update, which is what the recorded adoption reports it as. Which
            // of those keys the owning service's tagging path will carry is that service's own
            // rule ([`crate::state::provisioner::Provisioner::applicable_tags`]) and says nothing
            // about whether the resource changed hands. A type no service here tags holds no
            // tags for either change to change, so nothing about it is
            // reported, which is the set that plan leaves out as well — and so does a type
            // whose owning service holds tags on no resource of it at all
            // ([`crate::state::tag_propagation::stack_tags_reach`]): a stack's tags reach no resource
            // of such a type, so a deployment that states them differently changes nothing
            // about one. The pair opens BEFORE
            // the tagging call, as every transition pair of this walk does.
            let retags_only = !changed
                && (stack.tags_changed || adopting)
                && crate::state::tag_propagation::stack_tags_reach(&resource.resource_type)
                && owner_for(&resource.resource_type).is_some();
            if retags_only {
                outcome.transitions.push(ResourceTransition::starting(
                    &resource,
                    crate::state::resource_status::UPDATE_IN_PROGRESS,
                ));
            }
            let retagged = match owner_for(&resource.resource_type) {
                Some(provisioner) => {
                    let tags = stack.tags_for(&resource.logical_id);
                    // ...and which keys that reconciliation may take AWAY: the ones
                    // CloudFormation itself gave this resource before this deployment
                    // ([`tag_keys_applied_before`]), so a key something else put on the
                    // resource is left where it is while one the stack no longer states is
                    // dropped.
                    let applied_before = tag_keys_applied_before(
                        stack,
                        &resource.logical_id,
                        &existing.properties,
                    );
                    // Boxed for the reason the configuration change's own call is.
                    Box::pin(crate::state::service_role::on_resource(
                        crate::state::service_role::target_of(&resource),
                        provisioner.retag(
                            ctx,
                            region,
                            &resource,
                            &deployed_properties,
                            &tags,
                            &applied_before,
                        ),
                    ))
                    .await
                }
                None => Ok(()),
            };
            match retagged {
                // Both halves of the change landed, which is what ends a resource this
                // deployment acted on.
                Ok(()) => {
                    if changed || retags_only {
                        outcome.transitions.push(ResourceTransition::finished(
                            &resource,
                            crate::state::resource_status::UPDATE_COMPLETE,
                            None,
                        ));
                    }
                }
                Err(refusal) => {
                    if !changed && !retags_only {
                        // A tag-only change opens the resource's transition pair here: the
                        // configuration half never asked anything of the owning service.
                        outcome.transitions.push(ResourceTransition::starting(
                            &resource,
                            crate::state::resource_status::UPDATE_IN_PROGRESS,
                        ));
                    }
                    failed.push((resource.logical_id.clone(), crate::state::failed_action::UPDATE));
                    outcome.transitions.push(ResourceTransition::finished(
                        &resource,
                        crate::state::resource_status::UPDATE_FAILED,
                        Some(handler_failure_reason(
                            owner_for(&resource.resource_type),
                            &refusal,
                            &resource.physical_resource_id,
                        )),
                    ));
                    Box::pin(roll_back_failed_resource(
                        ctx,
                        region,
                        stack,
                        &mut resource,
                        existing,
                        &mut outcome,
                        // The owning service was asked for this change, so the revert is asked
                        // of it too — and it HOLDS the resource, since what it refused was the
                        // TAGGING of a resource it answered about.
                        FailedRevert::Reapplied,
                    ))
                    .await;
                    outcome.resources.push(resource);
                    continue;
                }
            }
            outcome.resources.push(resource);
            continue;
        }
        // Whether this create REPLACES the resource the stack already has under this logical
        // id: the record did not match one it has ([`is_same_resource`]), and yet the stack
        // holds a deployed resource of the same logical id and type — so the declaration asks
        // for a value the resource that exists cannot take, and what the deployment does is
        // create a new physical resource for it. That is reported as the UPDATE's own
        // transitions rather than as a first create ([`Reporting`]).
        //
        // A deployment that PUTS BACK what a failed operation changed
        // ([`StackProvenance::putting_back`]) reads the same question of the LOGICAL resource
        // instead: the stack had that resource before the operation it is reverting, so what
        // this walk does to it is that resource's own update whether or not the instance the
        // failed operation left still exists. A replacement that DELETED the resource it
        // replaces and then failed to create the one replacing it is exactly that case — the
        // logical resource is left with no instance at all — and the revert that re-creates it
        // reports the update it is, with the create nested inside it, rather than the first
        // create of a resource the stack never had.
        let superseded = previous
            .iter()
            .find(|existing| {
                (already_deployed(existing) || stack.putting_back)
                    && existing.logical_id == resource.logical_id
                    && existing.resource_type == resource.resource_type
            })
            .cloned();
        let replacing = superseded.is_some();
        // ...and whether that replacement has to take the resource the stack HAS down before
        // creating the one that replaces it, which is the type's own rule
        // ([`crate::state::template::replacement_deletes_first`]) and decides how the whole
        // replacement is reported ([`Reporting`]) as well as what it does.
        let deletes_first_by_type =
            replacing && crate::state::template::replacement_deletes_first(&resource.resource_type);
        // A replacement created under the very identifier the resource it supersedes holds is
        // in that same position, for a reason of its own: that identifier is the ONE handle
        // CloudFormation addresses the resource it manages by, so once the create has run it
        // names the resource the stack RECORDS — there is no second resource left for a
        // clean-up delete to be addressed to. Such a replacement is therefore announced before
        // the create, like every other delete-before-create one, and the physical resource the
        // stack stops recording is RELEASED rather than deleted: it is left in the parent it
        // was created in, orphaned outside the stack
        // ([`replacement_cleanup::replacement_keeps_the_identifier`]).
        //
        // Asked only of a record that really STANDS FOR a physical resource
        // ([`StoredResource::materialised`]: one whose create produced nothing has none to
        // dispose of) and only for a type whose identity is not its owning service's to assign —
        // such a replacement is answered a fresh identifier by the create, the one the record
        // carries until then having been carried forward from the resource it replaces — and
        // never of a type whose own rule already deletes first: there the delete is made before
        // anything is created, so it is addressed to the resource the stack still has.
        //
        // And only where the replacement is NOT THE SAME RESOURCE as the one it supersedes
        // ([`is_same_resource`]): what puts one in this position is an identifier whose own
        // SCOPE moved — a child resource re-pointed at another parent, whose name space the
        // identifier is unique in — which is what leaves the owning service holding a resource
        // under it in both. Where the scope stands still as well, the two records name one
        // resource of that service: nothing of the stack's is released, and the create is made
        // beside the resource that exists like every other replacement's, for that service to
        // answer — by making the resource, or by refusing an identity it already holds.
        //
        // And only where the declaration being deployed does not RETAIN the resource it
        // supersedes: nothing is asked of the owning service about a resource that attribute
        // keeps, so there is no delete to address to anything and nothing to take down before
        // the create ([`replacement_cleanup::replacement_retains_what_it_supersedes`] records
        // the whole of that reading).
        let released = !deletes_first_by_type
            && !replacement_cleanup::replacement_retains_what_it_supersedes(&resource)
            && superseded.as_ref().is_some_and(|replaced| {
                replaced.materialised
                    && !crate::state::template::identity_is_service_assigned(&resource.resource_type)
                    && replacement_cleanup::replacement_keeps_the_identifier(replaced, &resource)
                    && !is_same_resource(replaced, &resource)
            });
        let deletes_first = deletes_first_by_type || released;
        let reporting = Reporting::of(replacing, deletes_first, stack.express);
        // The deployment is CREATING this resource: the stack records it as one it created
        // once this is through, whether the create reaches an owning service or not, so the
        // transition that opens it is recorded here.
        outcome
            .transitions
            .push(match superseded.as_ref().filter(|_| deletes_first) {
                // A replacement that deletes first opens on the instance the logical resource
                // still has, which is the one about to be taken down
                // ([`ResourceTransition::opening_on`]).
                Some(replaced) => {
                    ResourceTransition::opening_on(&resource, replaced, reporting.opening)
                }
                None => ResourceTransition::creating(
                    &resource,
                    reporting.opening,
                    reporting.opening_reason,
                ),
            });
        // ...and every HOOK of this Region that targets the CREATE of this resource at
        // PRE_PROVISION is invoked HERE: "PRE_PROVISION" is before the resource is
        // provisioned, so the Hook's verdict is in before anything is asked of the service
        // that owns the type — which is what lets a FAIL-mode Hook veto the resource, leaving
        // nothing created anywhere for it ([`hooks::ran_before_create`], which records both
        // events of each invocation it makes). A resource no Hook refuses goes on exactly as
        // it did before.
        if let Some(refused) = Box::pin(hooks::ran_before_create(
            ctx,
            region,
            stack,
            &resource,
            &deployed_properties,
            reporting.in_progress,
            &mut outcome.transitions,
            &mut outcome.invoked_hooks,
        ))
        .await
        {
            failed.push((resource.logical_id.clone(), reporting.action));
            outcome.transitions.push(ResourceTransition::failed(
                &resource,
                reporting.failed,
                refused,
            ));
            forget_uncreated_identity(&mut resource, reporting);
            outcome.resources.push(resource);
            continue;
        }
        // ...and for a type whose replacement must be DELETE-BEFORE-CREATE, the resource it
        // replaces is taken down right after that opening transition, BEFORE the create: the
        // owning service cannot hold both at once — a subnet has exactly one route-table
        // association — so a create made while the old resource is still there is one that
        // service refuses. CloudFormation deletes such a resource whatever its
        // `UpdateReplacePolicy` says, `Retain` included: there is no window in which both
        // exist, so the old physical resource cannot be kept while the new one is created
        // ([`crate::state::template::replacement_deletes_first`]). A replacement created under the
        // identifier the resource it supersedes holds is taken down here for the same reason —
        // once the create has run that identifier names the resource the stack records, so
        // there is no clean-up delete to address to the resource it superseded — and nothing is
        // asked of the owning service for it: the physical resource is RELEASED, left in the
        // parent it was created in ([`released`] above).
        //
        // Every other replacement is CREATE-before-delete, and the resource it replaced is
        // taken down in the update's cleanup phase instead, after the replacement is in force
        // ([`Policies::Replaced`]).
        //
        // That is also the replacement whose refusal leaves the resource the stack HAS exactly
        // as it was — nothing was taken down ahead of the create — so the record in force is
        // kept here for the refusal below to leave on the stack
        // ([`Materialised::blocked_replacements`] is what the rollback then reads).
        let in_force_record = superseded.clone().filter(|_| !deletes_first);
        let delete_first = superseded.filter(|_| deletes_first);
        if let Some(mut replaced) = delete_first {
            match Box::pin(replacement_cleanup::take_down_replaced_resource(
                ctx,
                region,
                &mut replaced,
                released,
                &mut outcome,
            ))
            .await
            {
                Ok(()) => {
                    // The old physical resource is gone, so the cleanup phase owes no call
                    // about it: its record is held out of the walk that takes down what this
                    // deployment replaced.
                    taken_down.insert(replaced.physical_resource_id.clone());
                }
                // The owning service would not take the old resource down, so the replacement
                // cannot be created at all: this resource fails carrying that refusal, and the
                // resource that exists is left exactly as it is.
                Err(reason) => {
                    failed.push((resource.logical_id.clone(), reporting.action));
                    outcome.transitions.push(ResourceTransition::failed(
                        &resource,
                        reporting.failed,
                        reason,
                    ));
                    outcome.resources.push(resource);
                    continue;
                }
            }
        }
        // A physical name identifies ONE resource, and CLOUDFORMATION itself holds the
        // record of which of this stack's resources holds which name: a declaration that
        // resolved to a name another resource of this stack already holds — the one the
        // stack had before this deployment, or one this very walk has just created — cannot
        // be created, so nothing is asked of the owning service and the failure is reported
        // in CloudFormation's own words rather than as a handler's refusal
        // ([`crate::state::physical_name`]). The same reason is what a create the OWNING service
        // refuses as a name already in use is reported with where this Region's stacks are
        // what hold it ([`already_managed_reason`]).
        let collision = crate::state::physical_name::taken_in_the_stack(
            &resource,
            outcome
                .resources
                .iter()
                .chain(previous.iter().filter(|existing| already_deployed(existing))),
        )
        .map(|existing| {
            crate::state::physical_name::already_exists_in_stack(
                &existing.physical_resource_id,
                &stack.stack_id,
            )
        });
        if let Some(reason) = collision {
            failed.push((resource.logical_id.clone(), reporting.action));
            // A REPLACEMENT stopped here is one nothing was asked about either: the resource the
            // stack HAS is untouched, so its rollback has nothing to put back and reports the
            // resource as back the way it was ([`Materialised::blocked_replacements`]).
            if replacing {
                outcome
                    .blocked_replacements
                    .insert(resource.logical_id.clone());
            }
            ResourceTransition::record_failed(
                &mut outcome.transitions,
                &resource,
                reporting,
                reason,
            );
            // ...and the collision is recorded as the NAME-CONFLICT VALIDATION result it is,
            // so a client reading the operation's validation events learns which declaration
            // asked for an identifier already taken and at which element of the template
            // ([`record_name_conflict`]).
            record_name_conflict(&mut outcome.transitions, &resource);
            // The name belongs to the resource that already holds it, and nothing was created
            // under it for THIS one.
            forget_uncreated_identity(&mut resource, reporting);
            outcome.resources.push(resource);
            continue;
        }
        // A CUSTOM RESOURCE is backed by no API of this emulator's: it is backed by the
        // PROVIDER its own `ServiceToken` names. CloudFormation SENDS that provider a
        // request and holds the resource until the provider answers at the request's
        // `ResponseURL` ([`custom_resource`]) — so this arm is not a create in an owning
        // service at all, and the wait it opens is released by the provider's answer rather
        // than by a service's own read.
        if custom_resource::is_custom_resource(&resource.resource_type) {
            // A property rule of the DECLARATION, applied before anything is sent: a
            // resource whose `ServiceTimeout` is outside the range the property documents
            // is one CloudFormation refuses itself, so the provider is never asked about it
            // and the resource fails with the rule as its reason.
            if let Some(reason) = custom_resource::service_timeout_refusal(&deployed_properties) {
                failed.push((resource.logical_id.clone(), reporting.action));
                ResourceTransition::record_failed(
                    &mut outcome.transitions,
                    &resource,
                    reporting,
                    reason.to_string(),
                );
                forget_uncreated_identity(&mut resource, reporting);
                outcome.resources.push(resource);
                continue;
            }
            let request_id = custom_resource::new_request_id();
            let call = custom_resource::ProviderCall {
                request_type: custom_resource::request_type::CREATE,
                request_id: &request_id,
                stack_id: &stack.stack_id,
                logical_resource_id: &resource.logical_id,
                resource_type: &resource.resource_type,
                // Asked for with the DEPLOYED document, exactly as an owning service's
                // create is: the provider is sent the resolved properties while the record
                // keeps the ones the stack reports.
                properties: &deployed_properties,
                // Nothing exists yet, so the request names no physical resource and no
                // properties the resource was declared with before.
                physical_resource_id: None,
                old_properties: None,
            };
            match custom_resource::send(ctx, region, &call).await {
                Ok(response_url) => {
                    let request = call.remembered(&response_url);
                    // The request is with the provider, so the stack is responsible for the
                    // resource from here on: the record carries `materialised`, which is what
                    // makes a later teardown send the provider the `Delete` it owes.
                    resource.materialised = true;
                    outcome.transitions.push(ResourceTransition::initiated(
                        &resource,
                        reporting.in_progress,
                    ));
                    outcome.stabilising.push(Stabilising {
                        awaited: crate::state::stabilising::Awaited::Ready,
                        logical_id: resource.logical_id.clone(),
                        resource_type: resource.resource_type.clone(),
                        physical_resource_id: resource.physical_resource_id.clone(),
                        reported_state: reporting.in_progress.to_string(),
                        provider_request: Some(request),
                        awaited_operation: None,
                    });
                    // Its attributes are the `Data` that answer will carry, so nothing that
                    // READS one of them can be created yet ([`awaits_a_dependency`]).
                    unpublished.insert(resource.logical_id.clone());
                    ResourceTransition::record_completed(
                        &mut outcome.transitions,
                        &resource,
                        reporting,
                    );
                    outcome.resources.push(resource);
                    continue;
                }
                // The provider could not be SENT the request — the declaration names none,
                // or the service its token names refused to carry it — so nothing is going
                // to answer for this resource and the deployment stops here, exactly as it
                // does on a refused create.
                Err(refusal) => {
                    failed.push((resource.logical_id.clone(), reporting.action));
                    ResourceTransition::record_failed(
                        &mut outcome.transitions,
                        &resource,
                        reporting,
                        handler_failure_reason(None, &refusal, &resource.physical_resource_id),
                    );
                    forget_uncreated_identity(&mut resource, reporting);
                    outcome.resources.push(resource);
                    continue;
                }
            }
        }
        // The dynamic references resolved as the resource is DEPLOYED, resolved here: a
        // `{{resolve:secretsmanager:…}}` reference can name a secret THIS deployment
        // created, which exists — under the ARN Secrets Manager minted for it — only now
        // that the resource it depends on has been created
        // ([`crate::state::dynamic_references::resolve_as_deployed`]). The resolved value reaches
        // only the document the owning service is asked for the resource with; the record
        // the stack keeps of it carries the reference the template wrote. A reference that
        // cannot be honoured has no value, so there is nothing to ask that service for and
        // THIS resource fails carrying the resolver's own diagnostic.
        //
        // After the custom-resource arm above, and so never applied to one: a reference of
        // this form is "not currently supported in custom resources", whose provider is
        // therefore sent the reference exactly as the template wrote it rather than a
        // secret CloudFormation resolved for it.
        if let Err(reason) = crate::state::dynamic_references::resolve_as_deployed(
            ctx,
            region,
            &resource.resource_type,
            &mut deployed_properties,
        )
        .await
        {
            failed.push((resource.logical_id.clone(), reporting.action));
            ResourceTransition::record_failed(
                &mut outcome.transitions,
                &resource,
                reporting,
                reason,
            );
            forget_uncreated_identity(&mut resource, reporting);
            outcome.resources.push(resource);
            continue;
        }
        // A tag key inside the namespace AWS reserves for its own tags is not one a
        // DECLARATION may claim either: the resource fails carrying the sentence this service
        // answers a caller-supplied reserved key with, and nothing is asked of the service
        // that owns the type — so no resource of it is created anywhere
        // ([`crate::state::stack_tags::declared_resource_tag_refusal`], which admits the three keys
        // CloudFormation records itself).
        if let Some(reason) = crate::state::stack_tags::declared_resource_tag_refusal(&deployed_properties)
        {
            failed.push((resource.logical_id.clone(), reporting.action));
            ResourceTransition::record_failed(
                &mut outcome.transitions,
                &resource,
                reporting,
                reason.to_string(),
            );
            forget_uncreated_identity(&mut resource, reporting);
            outcome.resources.push(resource);
            continue;
        }
        // Which service owns the type, resolved ONCE here: the create below and the
        // readiness read that follows it are two questions for the same provisioner, and
        // one lookup is what keeps them from ever being asked of different ones.
        let owner = owner_for(&resource.resource_type);
        // An `AWS::CloudFormation::WaitConditionHandle` is backed by no API of any service:
        // what it IS is the pre-signed URL a client signals the wait conditions declared with
        // it at, which CLOUDFORMATION itself mints and publishes as the handle's physical id
        // ([`wait_condition_handle`]). So this arm is not a create in an owning service
        // either: the handle exists once that URL is published and this service serves it
        // ([`crate::service::wait_condition_plane`]).
        if wait_condition_handle::is_handle(&resource.resource_type) {
            let published =
                wait_condition_handle::signal_url(ctx, region, &stack.stack_id, &resource.logical_id);
            // The identifier the naming rules computed for the record is only the stand-in a
            // declaration was resolved against: a wait condition naming this handle through a
            // `Ref` has to carry the URL it is really signalled at, exactly as a property
            // naming a resource whose identity its owning service minted does
            // ([`repoint_references`]).
            let computed =
                ::std::mem::replace(&mut resource.physical_resource_id, published.clone());
            if !computed.is_empty() && computed != published {
                minted.push(Minted {
                    of: resource.logical_id.clone(),
                    // The stand-in is an identifier CloudFormation COMPUTED — a handle
                    // declares no name of its own — so a longer value carrying it carries it
                    // because a reference to this handle put it there ([`Minted::composed`]).
                    composed: true,
                    tokenised: true,
                    stand_in: computed,
                    assigned: published,
                });
            }
            // Nothing was created in any owning service for it, so the record stays
            // DECLARED-ONLY exactly as every other such type's does: what makes a later
            // deployment of the same declaration keep the URL already published — rather than
            // mint a second one for a resource that was never replaced — is that the identity
            // of this type is one no deployment can recompute
            // ([`crate::state::StoredStack::deploy_template`]).
            outcome.transitions.push(ResourceTransition::initiated(
                &resource,
                reporting.in_progress,
            ));
            ResourceTransition::record_completed(&mut outcome.transitions, &resource, reporting);
            outcome.resources.push(resource);
            continue;
        }
        let created = match owner {
            // The resource is created WITH the tags CloudFormation gives it: the stack's
            // own, plus the three that name the stack and this resource's place in it.
            Some(provisioner) => {
                let tags = stack.tags_for(&resource.logical_id);
                // Asked for with the DEPLOYED document: the record keeps the one the stack
                // reports, so the create carries a resolved dynamic reference's value
                // while nothing the stack reports does.
                let asked = StoredResource {
                    properties: deployed_properties,
                    ..resource.clone()
                };
                // A declaration that hands an IAM ROLE to this service is created only if the
                // principal that asked for the deployment may pass that role: the owning
                // service refuses the call otherwise, so the refusal is answered here and the
                // call is not made at all ([`crate::state::pass_role`]).
                match crate::state::pass_role::refusal(&asked.properties) {
                    Some(refused) => Err(refused),
                    // BOXED, for the reason [`roll_back_failed_resource`]'s own call records:
                    // the call's future is the owning service's whole handler, and holding one
                    // of those inline in this walk's state machine is what takes a deployment
                    // of a wide template past the thread's stack — the more so for a walk a
                    // READ resumes, which is already several frames down
                    // ([`deferred::resume`]).
                    None => Box::pin(crate::state::service_role::on_resource(
                        crate::state::service_role::target_of(&asked),
                        provisioner.create(ctx, region, &asked, &tags, &stack.capabilities),
                    ))
                    .await,
                }
            }
            // No provisioner for this type: nothing is asked of any service, and the
            // resource stays DECLARED-ONLY — which the stack still records as a resource it
            // created, under the identifier the naming rules computed, so the completion of
            // that record is recorded too.
            None => {
                outcome.transitions.push(ResourceTransition::initiated(
                    &resource,
                    reporting.in_progress,
                ));
                ResourceTransition::record_completed(
                    &mut outcome.transitions,
                    &resource,
                    reporting,
                );
                outcome.resources.push(resource);
                continue;
            }
        };
        match created {
            // The owning service created it, and what IT answered wins over the computed
            // value: that is the resource's real identity — including the physical id
            // itself, where that service ASSIGNS the id rather than taking it from a name
            // the template or CloudFormation decided.
            Ok(created) => {
                let computed = resource.physical_resource_id.clone();
                let computed_attributes = resource.attributes.clone();
                adopt_minted_identity(&mut resource, created.physical_resource_id);
                // An EMPTY stand-in is no identifier a reference could have resolved to,
                // and matching one would rewrite every empty value — and every empty
                // segment of a longer one — so there is nothing to re-point for it, exactly
                // as for an attribute the naming rules left empty below.
                if !computed.is_empty() && resource.physical_resource_id != computed {
                    // Whether the stand-in is the NAME this declaration itself asked for, which
                    // is the one case a longer value may carry it for a reason of its own.
                    let asked_for = crate::state::declared_name(&resource).as_deref() == Some(&*computed);
                    // ...and whether the owning service KEPT that name: a value it assigned
                    // that carries the name as one whole token is the resource's real address
                    // (an Amazon Personalize dataset group's ARN is `dataset-group/<name>`), so
                    // a longer value another declaration carries it in is that address rather
                    // than a stale stand-in ([`Minted::tokenised`]).
                    let kept = ::std::iter::once(&resource.physical_resource_id)
                        .chain(created.attributes.values())
                        .any(|value| carries_token(value, &computed));
                    minted.push(Minted {
                        of: resource.logical_id.clone(),
                        // The stand-in is an identifier CloudFormation COMPUTED whenever it
                        // is not the name the declaration itself asked for, so a longer
                        // value carrying it carries it because a reference to this resource
                        // put it there — see [`Minted::composed`].
                        composed: !asked_for,
                        // A name the owning service replaced outright is in a longer value
                        // only because a reference to this resource put it there, that
                        // service's own identifier being the one every call on the resource
                        // takes — so such a pair is matched inside one too.
                        tokenised: !asked_for
                            || (!kept
                                && crate::state::template::identity_is_service_assigned(
                                    &resource.resource_type,
                                )),
                        stand_in: computed.clone(),
                        assigned: resource.physical_resource_id.clone(),
                    });
                }
                resource.attributes.extend(created.attributes);
                // An ATTRIBUTE the owning service reports differently from the value the
                // naming rules computed is re-pointed exactly as the physical id is: a
                // later resource's property that `Fn::GetAtt` resolved to the stand-in has
                // to reach its own service as the value this resource REALLY has — a key
                // ARN carrying the key id KMS minted, say — or that service is handed an
                // identifier nothing answers to.
                for (attribute, stand_in) in &computed_attributes {
                    let Some(assigned) = resource.attributes.get(attribute) else {
                        continue;
                    };
                    // An attribute whose computed value IS the identifier `Ref` resolved
                    // to is NOT re-pointed: the uniform convention gives every resource an
                    // `Id`/`<Type>Id` and a `Name`/`<Type>Name` read off its physical id,
                    // so for a type whose id is a NAME those stand-ins are that name — and
                    // another resource's property carrying it (an `AWS::IAM::ManagedPolicy`
                    // naming the role it is attached to) carries the name on purpose. Only
                    // the physical id's own pair above may rewrite it, which it does when
                    // the owning service assigned a different identity.
                    if stand_in == &computed {
                        continue;
                    }
                    if !stand_in.is_empty() && assigned != stand_in {
                        let derived = !states_value(&resource.properties, stand_in, 0);
                        minted.push(Minted {
                            of: resource.logical_id.clone(),
                            stand_in: stand_in.clone(),
                            assigned: assigned.clone(),
                            // An attribute's stand-in is matched inside a longer value for
                            // the same reason a computed identifier's is: a value this
                            // resource's own declaration does not state is one CloudFormation
                            // DERIVED, so another declaration carries it because a reference
                            // to this resource put it there — the api id a log-group name is
                            // built around, the ARN or the endpoint an `Fn::Sub` wraps in a
                            // longer string. A value the declaration itself states (a port it
                            // asked for) is a value of its own wherever it appears, so that
                            // one is matched whole only, exactly as a declared NAME is.
                            composed: derived,
                            tokenised: derived,
                        });
                    }
                }
                resource.materialised = true;
                outcome.transitions.push(ResourceTransition::initiated(
                    &resource,
                    reporting.in_progress,
                ));
                // The create was ACCEPTED; whether the resource is usable is the owning
                // service's to say. A type whose create leaves it coming up answers the
                // state it is in, and the resource's creation is held open until that
                // service reports it ready ([`crate::state::stabilising`]) — CloudFormation does
                // not report a resource created on the strength of an accepted call.
                //
                // That question is put where its ANSWER is needed — when the walk reaches a
                // declaration reading this resource, and once more when it is through
                // ([`level_readiness`]) — and not before the walk reaches the next
                // declaration: a service that answers it only once the resource has left its
                // own creation window answers for as long as that window has left to run, so
                // asking here would cost a level of several independent resources one window
                // EACH instead of one for the level.
                unpublished.insert(resource.logical_id.clone());
                coming_up.push(level_readiness::ComingUp {
                    logical_id: resource.logical_id.clone(),
                    resource_type: resource.resource_type.clone(),
                    physical_resource_id: resource.physical_resource_id.clone(),
                    declared: resource.properties.clone(),
                    reporting,
                });
                outcome.resources.push(resource);
                continue;
            }
            Err(refusal) => {
                failed.push((resource.logical_id.clone(), reporting.action));
                // ...and a REPLACEMENT the owning service refused is one this walk leaves the
                // resource that exists untouched by: the only call it made was the create of the
                // replacement, which that service would not make. Its rollback therefore has
                // nothing to put back and asks that service for nothing, and the event that says
                // the resource it had survived is recorded there
                // ([`Materialised::blocked_replacements`]).
                if replacing {
                    outcome
                        .blocked_replacements
                        .insert(resource.logical_id.clone());
                }
                // A name already in use that THIS REGION's stacks are what hold is
                // reported in CloudFormation's own words, naming the stack that manages
                // it; everything else the owning service refused is reported as that
                // service worded it.
                let held_by_a_stack = already_managed_reason(&resource, stack, &refusal);
                let reason = held_by_a_stack.clone().unwrap_or_else(
                    || handler_failure_reason(owner, &refusal, &resource.physical_resource_id),
                );
                ResourceTransition::record_failed(
                    &mut outcome.transitions,
                    &resource,
                    reporting,
                    reason,
                );
                // ...and where CLOUDFORMATION is what established the collision — its own
                // record of which stack holds which name — the operation also records the
                // NAME-CONFLICT VALIDATION result that finding is
                // ([`record_name_conflict`]). A refusal the owning service worded about its
                // own namespace is that service's report and no validation of
                // CloudFormation's, so it records none.
                if held_by_a_stack.is_some() {
                    record_name_conflict(&mut outcome.transitions, &resource);
                    // The name was held by a resource that was ALREADY THERE when this
                    // operation began, so the finding is the EXISTENCE check's own: the
                    // operation counts it among its validation errors
                    // ([`Materialised::validation_errors`]).
                    deferred_conflicts.push(resource.logical_id.clone());
                }
                // The create was ISSUED, so the identifier CloudFormation issued it under
                // stays on the record; what the refusal takes away is one the create's own
                // answer would have had to establish ([`forget_unassigned_identity`]).
                forget_unassigned_identity(&mut resource, reporting, &refusal);
                // ...and where the refusal was a REPLACEMENT's, the record this deployment
                // leaves for the logical resource is the one IN FORCE: the resource the stack
                // has was never asked about, so what it holds is still the physical resource it
                // was created as, with the configuration that resource really carries. Leaving
                // the replacement's own record instead would report the stack as holding a
                // physical resource nothing created, and the rollback would then ask the owning
                // service to create it all over again rather than finding the configuration in
                // force already stated ([`Materialised::blocked_replacements`]).
                outcome.resources.push(in_force_record.unwrap_or(resource));
                continue;
            }
        }
    }
    // The LAST level of the walk: every resource it started and has not had an answer about
    // yet is asked about here, so no resource is ever reported created without its owning
    // service having said it is ready ([`level_readiness::settle`]). This runs before the
    // stack-level reason below is composed, so a resource that level reports failed is named
    // in it exactly as one whose create was refused is.
    Box::pin(level_readiness::settle(
        ctx,
        region,
        &mut coming_up,
        None,
        &mut outcome,
        &mut failed,
        &mut unpublished,
    ))
    .await;
    // What this walk could not carry through, named in ONE stack-level reason: the field a
    // client parses to recover the set of failed logical ids reports every resource that
    // failed, not only the first of them ([`failed_resource_summary`]). A refusal
    // CloudFormation itself reached stands as it is — no resource of that deployment was
    // attempted at all.
    if outcome.failure.is_none() {
        outcome.failure = failed_resource_summary(&failed);
        // ...and whether that failure IS a validation failure: the stage that validates
        // before provisioning leaves a name one of the Region's stacks holds to the
        // deployment, so a walk every one of whose failures is such a conflict failed on
        // the checks that stage runs and nothing else
        // ([`Materialised::validation_errors`]).
        if !deferred_conflicts.is_empty() && deferred_conflicts.len() == failed.len() {
            outcome.validation_errors = deferred_conflicts.len();
        }
    }
    // Whatever the failure stopped: nothing was created for it, so it is recorded as the
    // declaration left it — except where the stack ALREADY had that resource, which still
    // exists in its owning service and keeps the record that says so, so the stack's
    // deletion still deletes it.
    for mut resource in declared {
        let pairs = pairs_for(&resource.logical_id, &stack.dependencies, &minted);
        repoint_references(
            &mut resource.properties,
            stack.declarations.get(&resource.logical_id),
            &stack.dependencies,
            &pairs,
        );
        if let Some(existing) = previous
            .iter()
            .find(|existing| already_deployed(existing) && is_same_resource(existing, &resource))
        {
            carry_forward(existing, &mut resource);
        }
        outcome.resources.push(resource);
    }

    // The exports this deployment would publish are installed as the operation COMPLETES, so
    // the two rules about them are decided at this stage — and HERE within it: the walk's own
    // changes have been made, so the question is asked over the identifiers the owning
    // services really assigned, and nothing the deployment supersedes has been taken down
    // yet. A deployment either rule stops is one CloudFormation carries nothing of through,
    // and what it would have taken down below is removed in the operation's CLEANUP phase —
    // after the change has gone through — so a deployment refused here takes nothing down and
    // its rollback has the resources that were in force to put back
    // ([`crate::state::exports::ExportPublication`] records the whole of why).
    if outcome.failure.is_none() {
        if let Some(publication) = &stack.publication {
            outcome.failure = publication.refusal(&outcome.resources);
        }
    }

    // The resources this deployment replaced or removed are ones the stack no longer records,
    // so the deployment takes them down — a resource the stack stops recording must not be
    // left behind. Judged against what the stack
    // now records (not against the walk above, which a failed create may have stopped
    // early), so one logical resource is never recorded twice.
    //
    // A resource this pass WITHHELD is not among them: its declaration was not acted on at
    // all, so whatever it would replace is still the resource in force. One whose declaration
    // asks for a new identity ([`is_same_resource`]) would otherwise be read as a resource
    // this pass superseded — on the strength of a record it only PLANS to create — and taken
    // down before anything replaced it, and then again by the pass that really carries the
    // change out ([`deferred::resume`], whose own walk supersedes it). That is the same
    // reading the signal-gated replacement below gets: taking the resource a replacement
    // replaces down belongs to the phase after the change has gone through.
    let withheld: BTreeSet<&str> = outcome
        .stabilising
        .iter()
        .filter(|waiting| waiting.awaited == crate::state::stabilising::Awaited::Deferred)
        .map(|waiting| waiting.logical_id.as_str())
        .collect();
    let replaced: Vec<StoredResource> = previous
        .iter()
        .filter(|existing| {
            // A record the stack stops holding is taken down whenever it STANDS FOR a
            // resource, which a record of a type this emulator provisions nowhere does
            // ([`records_a_resource`]): whether an owning service had one to delete is not
            // something a stack's event stream says, so the teardown reports the disposal of
            // such a record exactly as it reports a resource that exists
            // ([`teardown_walk::delete_pass`], which judges it by the same rule).
            //
            // One this walk already took down to make room for its replacement is gone
            // ([`taken_down`]), so there is nothing left to ask its owning service for — and
            // neither is there anything to take down where the replacement IS the physical
            // resource this record names and the deployment deletes it
            // ([`replacement_cleanup::replacement_keeps_the_physical_resource`], which leaves a
            // record the deployed declaration RETAINS to be reported here like every other
            // replaced one).
            records_a_resource(existing)
                && !taken_down.contains(&existing.physical_resource_id)
                && !withheld.contains(existing.logical_id.as_str())
                && !replacement_cleanup::replacement_keeps_the_physical_resource(
                    existing,
                    &outcome.resources,
                )
                && !outcome
                    .resources
                    .iter()
                    .any(|recorded| is_same_resource(existing, recorded))
        })
        .cloned()
        .collect();
    // ...except the old physical resource of a replacement whose NEW ONE IS NOT IN FORCE
    // YET: the deployment is held at a resource-signal wait of that resource's own
    // ([`StackProvenance::gated_by_signals`]), and a replacement the signals have not
    // released is one CloudFormation has not switched to. Taking the resource it replaces
    // down belongs to the phase AFTER the change has gone through — "the stack update was
    // successful, but CloudFormation is cleaning up the old resources" — so the record is
    // reported as one this deployment SUPERSEDED without taking down
    // ([`Materialised::superseded`]): the resource is still there, the stack holds it against
    // both ways the deployment can end, and a deployment the signals REJECT rolls back onto
    // it without touching it.
    //
    // The old physical resource of a replacement a WITHHELD resource DEPENDS ON is held back
    // for the same reason, and for one more: "CloudFormation deletes the resources in reverse
    // order", so what the withheld resource's own old half still uses cannot go first — a
    // renamed data source its old resolver still resolves against, the DB cluster its old
    // writer still sits in. The pass that resumes the withheld resource takes that half down
    // ([`deferred::resume`]), and what the half depended on follows in the cleanup phase
    // ([`replacement_cleanup`], which waits until nothing of the deployment is still
    // outstanding).
    let needed_by_withheld: BTreeSet<String> = withheld
        .iter()
        .flat_map(|logical_id| needed_by(&stack.dependencies, logical_id))
        .collect();
    let (held_back, replaced): (Vec<StoredResource>, Vec<StoredResource>) =
        replaced.into_iter().partition(|existing| {
            (stack.gated_by_signals.contains(&existing.logical_id)
                || needed_by_withheld.contains(&existing.logical_id))
                && outcome
                    .resources
                    .iter()
                    .any(|recorded| recorded.logical_id == existing.logical_id)
        });
    outcome.superseded = held_back;
    if replaced.is_empty() {
        return outcome;
    }
    if outcome.failure.is_some() {
        // The deployment is not being carried through — a resource failed, or the exports it
        // would publish cannot be installed — so it is not the one that replaces anything:
        // the resources it would have deleted are still there, and the stack keeps their
        // records, so the rollback of this operation puts its own record back onto them and a
        // later deletion still deletes them.
        outcome.resources.extend(replaced);
        return outcome;
    }
    // The stack held every one of these records before this deployment stopped recording
    // it, so each one's removal is reported.
    let held: BTreeSet<String> = replaced
        .iter()
        .map(|resource| resource.logical_id.clone())
        .collect();
    // WHY the stack stopped recording a resource is what decides the fate of the physical
    // resource. One whose logical id the deployment no longer declares at all is REMOVED
    // from the stack, which is the event its own `DeletionPolicy` governs; one whose logical
    // id the stack still records, under a new identity, is the OLD half of a REPLACEMENT,
    // whose fate is the separate `UpdateReplacePolicy` attribute's — so the two are taken
    // down as two walks, each reading the attribute that governs it ([`Policies`]).
    let (mut replacements, removals): (Vec<StoredResource>, Vec<StoredResource>) = replaced
        .into_iter()
        .partition(|existing| {
            outcome
                .resources
                .iter()
                .any(|recorded| recorded.logical_id == existing.logical_id)
        });
    // ...and the `UpdateReplacePolicy` the first walk reads is the one the template being
    // DEPLOYED carries, not the one the record in force was created under
    // ([`replacement_policies_as_declared`]). Applied to the set that walk CONSUMES, where the
    // removals are already apart from it: a record this deployment keeps — the superseded half
    // the stack holds against both ways the deployment can end, and every record a failure puts
    // back above — goes on carrying the attribute of the template that is still in force for
    // it.
    replacement_policies_as_declared(&mut replacements, &outcome.resources);
    // The deletions already opened, carried across the two walks: a logical id cannot be in
    // both, and sharing the set is what keeps that true of the records as well.
    let mut opened = BTreeSet::new();
    // A deployment is not a `DeleteStack`, so no `DeletionMode` chose for it. The two walks
    // are judged differently because they happen in different PHASES: the old half of a
    // REPLACEMENT is taken down in the update's cleanup phase, after the replacement is
    // already in force — "the stack update was successful, but CloudFormation is cleaning up
    // the old resources" — so a delete the owning service refuses there is reported on that
    // resource and leaves the update complete, with the old physical resource orphaned
    // ([`OnRefusal::Orphan`]); a resource the deployment no longer declares at all is part of
    // the change itself, so a refusal of its delete is this deployment's failure. The relation
    // these two walks are judged against is EMPTY: what they take down is what this deployment
    // replaced or dropped, and the dependency relation of a template being deployed is not
    // the one in force on the stack ([`Dependencies`]).
    let no_relation = Dependencies::new();
    let replacement_walk = Teardown {
        stack_id: &stack.stack_id,
        held: &held,
        needs: &no_relation,
        on_refusal: OnRefusal::Orphan,
        // ...and the two read different attributes for the same reason: what becomes of the
        // OLD physical resource of a replacement is its `UpdateReplacePolicy`
        // ([`Policies::Replaced`]), while a resource the deployment no longer declares is
        // governed by the `DeletionPolicy` the caller's own walk chose.
        policies: Policies::Replaced,
        left_alone: NOTHING_LEFT_ALONE,
    };
    let mut deleted = delete_pass(ctx, region, &replacements, &replacement_walk, &mut opened).await;
    name_no_instance_where_the_identifier_was_kept(&mut deleted.transitions, &outcome.resources);
    if deleted.failure.is_some() {
        // A refusal is the deployment's failure, so the resources the second walk would have
        // taken down are not asked about: their records are kept exactly as the stack held
        // them, so a later deletion still deletes them.
        deleted.resources.extend(removals);
    } else {
        let mut removed = delete_pass(
            ctx,
            region,
            &removals,
            &Teardown {
                policies: removal_policies,
                // A resource the deployment no longer declares is removed BY the change, not
                // after it: a delete its owning service refuses is this deployment's failure.
                on_refusal: OnRefusal::Stop,
                ..replacement_walk
            },
            &mut opened,
        )
        .await;
        deleted.resources.append(&mut removed.resources);
        deleted.transitions.append(&mut removed.transitions);
        deleted.removing.append(&mut removed.removing);
        deleted.failure = removed.failure;
    }
    // A resource an owning service refused to delete still exists there, so the stack
    // keeps its record: the deployment failed, and a later deletion is what has to delete
    // it. The ones that were deleted carry `materialised = false` and are not kept.
    outcome.resources.extend(
        deleted
            .resources
            .into_iter()
            .filter(|resource| resource.materialised),
    );
    outcome.failure = deleted.failure;
    // The removals happened after the creates above, which is the order they are reported
    // in.
    outcome.transitions.extend(deleted.transitions);
    // ...and a resource an owning service has accepted the delete of without having removed
    // it yet holds this deployment open exactly as a resource it is still bringing up does:
    // the update is not complete while the resource it replaced is still there
    // ([`crate::state::stabilising`]).
    outcome.stabilising.extend(deleted.removing);
    outcome
}
