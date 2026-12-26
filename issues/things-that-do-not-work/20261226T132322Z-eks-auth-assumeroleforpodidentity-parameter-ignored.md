Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Commit: bf5b60e1a6adf96ff51ac0ca85c39c8344e89688

# The pod identity session tags the plan carries are dropped for every association that chains into a target role

_Filed: 2026-12-26T13:23:22Z_
_Operation: AssumeRoleForPodIdentity | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `bf5b60e1a6adf96ff51ac0ca85c39c8344e89688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`role_session.rs` states, twice and in its own words, that the session this exchange vends carries the pod identity session tags unless the association's `disableSessionTags` turns them off. The handler honours exactly that: it computes `tags` from `association.disable_session_tags` and hands them to `vend_pod_identity_session` in `PodIdentitySessionPlan::tags`.

`vend_pod_identity_session` then throws that field away on one of its two branches. For an association with no `targetRoleArn` it mints with `plan.tags.clone()`; for an association that chains into a target role it mints with `Vec::new()` — unconditionally, whatever `disableSessionTags` says. So the ONE session the exchange ever mints for a chaining association carries no `eks-cluster-arn`, `eks-cluster-name`, `kubernetes-namespace`, `kubernetes-service-account`, `kubernetes-pod-name` or `kubernetes-pod-uid` tag at all, and the handler's whole `disable_session_tags` branch is dead work on that path.

The asymmetry is inside one function call: the same `mint(...)` call for the chained branch still passes `plan.inline_policy` and `plan.external_id` through (they are read off `plan` inside `mint`), so the chained session keeps the association's session policy and external id and loses only its tags. Nothing in the crate makes the two branches agree, and the field's own doc says the only reason the list is empty is `disableSessionTags`.

Consequence for the operation: the ABAC use the module doc names as the point of the tags — "an ABAC policy conditioned on `aws:PrincipalTag/kubernetes-namespace`" — cannot decide a pod whose association chains into a target role, because the credential the pod is handed carries no such principal tag. The exchange still answers 200, so nothing tells the caller the tags are missing.

The justifying comment on that line reasons about role chaining not propagating a FIRST session's tags into a second; but this code mints no first session at all (`vend_pod_identity_session` short-circuits straight to a session of the target role), so the session it does mint is the one the file's own docs say carries the pod identity tags.

Filed as `parameter-ignored` rather than `wrong-behavior` because the defect is a field that one path honours and the other silently drops, and because an unrelated `wrong-behavior` issue for this operation is already open.

## Evidence

Side A — the rule, stated unconditionally in the module doc of the file that breaks it, `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs:41-44`:
```
//! The session also carries the pod identity SESSION TAGS ([`session_tags`]) and the
//! association's session policy, so an ABAC policy conditioned on
//! `aws:PrincipalTag/kubernetes-namespace` and a policy that narrows the role both decide
//! the pod's later requests.
```

Side A again — the doc of the very field that is dropped, naming the ONLY condition under which it is empty, `role_session.rs:127-129`:
```
    /// The pod identity session tags ([`session_tags`]), empty for an association whose
    /// `disableSessionTags` turns them off.
    pub tags: Vec<(String, String)>,
```

Side A again — the handler computing it on exactly that rule, `services/service-com-amazonaws-eksauth-eksauthfrontend/src/ops/assume_role_for_pod_identity.rs:368-373`:
```
        // "EKS Pod Identity adds session tags" — unless the association turns them off:
        // "disableSessionTags" (`PodIdentityAssociation$disableSessionTags`).
        let tags = match association.disable_session_tags {
            Some(true) => Vec::new(),
            _ => crate::state::session_tags(&input.cluster_name, &cluster_arn, &identity),
        };
```

Side B — the code that empties it for every chaining association, `role_session.rs:184-190`:
```
    let Some(target_role_arn) = plan.target_role_arn.as_deref() else {
        return mint(engine, store, now, plan, &association_role, plan.tags.clone());
    };
    let target = chained_role(engine, &association_role, target_role_arn, plan)?;
    // Role chaining does not carry the first session's tags into the second: a session tag
    // travels only where it was declared transitive, and EKS Pod Identity declares none.
    mint(engine, store, now, plan, &target, Vec::new())
```

The asymmetry inside the same mint — the association's policy and external id DO survive the chain, `role_session.rs:296-307`:
```
            policies: sts_store::SessionPolicies {
                inline: plan.inline_policy.clone(),
                managed_arns: Vec::new(),
                ..sts_store::SessionPolicies::default()
            },
            external_id: plan.external_id.clone(),
            role_arn: Some(role.arn.clone()),
```

Test coverage: NO test in this crate asserts the session tags at all — every `ProgrammedAssociation` built in `tests/all` sets `disable_session_tags: None` and never reads `session.tags` (`tests/all/shared_session_arn_shaping.rs:81`, `tests/all/rejection_errors.rs:1261`, `tests/all/assumed_role_user_is_the_session_identity.rs:123`, `tests/all/assume_role_for_pod_identity.rs:1069` and `:1247`, `tests/all/association_eligibility.rs:317`, `tests/all/assumed_role_user_id.rs:366`). The only place the tags are asserted is the NON-chained path, in another crate: `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/kubernetes_api.rs:1108-1127`:
```
        let expected_tags = [
            ("eks-cluster-name", cluster.to_string()),
            ("kubernetes-namespace", case.namespace.to_string()),
            (
                "kubernetes-service-account",
                case.service_account.to_string(),
            ),
            ("kubernetes-pod-name", case.pod.to_string()),
            ("kubernetes-pod-uid", uid.clone()),
        ];
```
That suite uses an association with no `targetRoleArn`, so nothing anywhere pins the chained branch.

## Steps to Reproduce

1. Build the crate's IAM-bearing harness: `let harness = harness_with_iam();` (tests/all/assumed_role_user_id.rs).
2. Create the two roles a chain needs, as `tests/all/assumed_role_user_is_the_session_identity.rs:148-156` does: `create_role(&harness, "chain-source-role", &open_trust_policy(&format!("arn:aws:iam::{}:root", engine::emulator_account_id()))).await;` and `create_role(&harness, "chain-target-role", &open_trust_policy(&role_arn("chain-source-role"))).await;`.
3. Program ONE association that chains, with session tags NOT disabled: `state.lock().program_pod_identity_associations("tags-cluster", DEFAULT_REGION, &[ProgrammedAssociation { association_id: "a-tags0001".into(), association_arn: "arn:aws:eks:us-east-1:000000000000:podidentityassociation/tags-cluster/a-tags0001".into(), namespace: "default".into(), service_account: "chain-sa".into(), role_arn: role_arn("chain-source-role"), policy: None, target_role_arn: Some(role_arn("chain-target-role")), external_id: None, disable_session_tags: None, workload_identity_provider_arn: None }]);`
4. Mint a projected token for that pair and exchange it: `let token = harness.token_request("tags-cluster", ServiceAccountTokenRequest::for_pod("default", "chain-sa", "chain-sa-pod")); let (status, body) = harness.assume("tags-cluster", &token).await;` — the exchange answers 200.
5. Read the session the credential was minted as, the way `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/kubernetes_api.rs:1095-1102` does: `sts_state::service_state(&*harness.engine).unwrap().lock().session(body["credentials"]["accessKeyId"].as_str().unwrap()).cloned().unwrap()`.
6. Observe `session.tags` is EMPTY — no `eks-cluster-arn`, `eks-cluster-name`, `kubernetes-namespace`, `kubernetes-service-account` or `kubernetes-pod-name` — although `disable_session_tags` is `None`, which `src/state/role_session.rs:127-129` says is the only state in which the list may be empty, and although the same exchange against an association with `target_role_arn: None` carries all of them (kubernetes_api.rs:1108-1127).
7. Re-run step 3 with `disable_session_tags: Some(true)` and observe the vended session is byte-for-byte the same in this respect, so the handler's `disable_session_tags` branch (ops/assume_role_for_pod_identity.rs:370-373) decides nothing on the chained path.
