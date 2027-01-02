Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 43fd97e5eef5432a5864f42033636c8a29c1ca6a

# Collapse the five hand-rolled copies of the ARN-list admission rule onto the crate's stated-once helper

_Filed: 2026-12-30T22:43:12Z_
_Operation: GetRDSDatabaseRecommendations | Class: maintainability_

> _Note: this issue was identified against the code base at commit `43fd97e5eef5432a5864f42033636c8a29c1ca6a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states the admission rule for a request's resource-ARN list exactly once, in `src/state/requested_identifiers.rs`, and three readers (GetEC2InstanceRecommendations, GetEBSVolumeRecommendations, GetLambdaFunctionRecommendations) call it. Five other readers of the same service re-implement the same three steps of that rule inline — the length bound (`too_many_identifiers`), the per-entry ARN parse with the surface's refusal sentence, and the per-entry `arn_names_other_account` cross-account refusal, in that order — instead of calling it: GetRDSDatabaseRecommendations, GetLicenseRecommendations, GetIdleRecommendations, GetAutoScalingGroupRecommendations and GetECSServiceRecommendations. Three of those copies (RDS, License, Idle) are byte-identical, down to the refusal sentence, because all three members are named `resourceArns`. The helper's own documentation states the point of stating it once — "so no two of those readers can resolve the same list into different selections or refuse a list another answers" — yet five of the eight readers it describes do not go through it, so those copies can drift from it and from each other (one already differs in ordering: GetLicenseRecommendations builds its selection before validating the entries, every sibling after). The fix is a shared rule for a reader whose selection is the ARN set (`selected_arns_in`) matching the existing one for a reader whose selection is the resolved-identifier set, leaving every response and every existing test unchanged.

## Evidence

The rule, stated once — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/requested_identifiers.rs:6-17:
"Every reader that takes a list of resource ARNs and selects by the identifiers they resolve to answers the same four questions about it: whether the list names anything at all ([`super::named_identifiers`]), whether it names more resources than one request may name ([`super::too_many_identifiers`]), whether each entry is an ARN of the resource the member documents — and, when it is, whether it names an account other than the one the request is about ([`super::arn_names_other_account`]) — and which of the surviving entries this regional endpoint could report a resource for at all. Stated here ONCE ([`requested_identifiers`]), so no two of those readers can resolve the same list into different selections or refuse a list another answers"

Copy 1 — src/ops/get_rds_database_recommendations.rs:235-260:
```
        if let Some(reason) = crate::state::too_many_identifiers(
            "resourceArns",
            input.resource_arns.as_deref().unwrap_or_default().len(),
        ) {
            return Err(invalid_parameter(reason));
        }
        let resource_arns = input.resource_arns.clone().unwrap_or_default();
        for value in &resource_arns {
            let Some(parsed) = crate::state::parse_arn(value) else {
                return Err(invalid_parameter(format!(
                    "The value supplied for parameter resourceArns is not valid: {value} is not \
                     an Amazon Resource Name (ARN)."
                )));
            };
            if crate::state::arn_names_other_account(parsed.account_id, &account_id) {
                return Err(foreign_account());
            }
        }
```

Copy 2 — src/ops/get_license_recommendations.rs:220-249: the same three steps with the same sentence (`"The value supplied for parameter resourceArns is not valid: {value} is not an Amazon Resource Name (ARN)."`, lines 238-241), differing only in that `crate::state::selected_arns_in(...)` is computed at line 234, before the loop.

Copy 3 — src/ops/get_idle_recommendations.rs:363-385: the same three steps with the same sentence (lines 372-375).

Copies 4 and 5 — src/ops/get_auto_scaling_group_recommendations.rs:244-267 (`too_many_identifiers("autoScalingGroupArns", ...)`, `parse_resource_arn` + `"Invalid Auto Scaling group ARN."`, `arn_names_other_account`) and src/ops/get_ecs_service_recommendations.rs:282-305 (`too_many_identifiers("serviceArns", ...)`, `parse_ecs_service_arn` + its sentence, `arn_names_other_account`): the same rule again, differing only in the member name, the ARN parser and the sentence — exactly the four things `requested_identifiers` already takes as parameters (requested_identifiers.rs:71-78).

Test coverage that must stay unchanged: tests/all/requested_identifier_lists.rs (`an_arn_list_longer_than_the_bound_is_refused_by_every_reader`:364, `an_entry_of_the_wrong_kind_or_of_another_account_is_refused_by_every_reader`:316) and tests/all/cross_account_resource_arns.rs, whose census carries rows for `GetIdleRecommendations` (:200), `GetLicenseRecommendations` (:207), `GetRDSDatabaseRecommendations` (:214/:221), `GetAutoScalingGroupRecommendations` (:172) and `GetECSServiceRecommendations` (:193).

## Steps to Reproduce

1. Read services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/requested_identifiers.rs:6-17 and :71-97 — the ARN-list admission rule, stated once, parameterised by member name, refusal sentence, ARN parser and resolved identifier.
2. Grep the handlers for the helper: `grep -n 'requested_identifiers(' src/ops/*.rs` — only get_ec2_instance_recommendations.rs:481, get_ebs_volume_recommendations.rs:443 and get_lambda_function_recommendations.rs:458 call it.
3. Grep for the inline copies: `grep -n 'too_many_identifiers' src/ops/*.rs` — get_rds_database_recommendations.rs:235, get_license_recommendations.rs:220, get_idle_recommendations.rs:363, get_auto_scaling_group_recommendations.rs:244, get_ecs_service_recommendations.rs:282, each followed by its own parse/cross-account loop.
4. Diff get_rds_database_recommendations.rs:235-260 against get_license_recommendations.rs:220-249 and get_idle_recommendations.rs:363-385: the three blocks are the same logic with the same refusal sentence, so a change to the rule has to be made in five places and can drift in four.
