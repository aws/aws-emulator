Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.concurrent-apply-same-managed-action-id-race elasticbeanstalk.e2e-operations-role-gates-managed-action-apply elasticbeanstalk.managed-action-scheduled-then-becomes-pending-after-window
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk.concurrent-apply-same-managed-action-id-race|run#8|AssertionError|raise AssertionError(
Issue-Key: elasticbeanstalk.e2e-operations-role-gates-managed-action-apply|_pick_old_platform_arn#8|AssertionError|raise AssertionError(
Issue-Key: elasticbeanstalk.managed-action-scheduled-then-becomes-pending-after-window|_pick_old_platform_arn#4|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 2a691aaff8afa441aec5bdca5cbebc469b34be7c

# elasticbeanstalk: every platform branch in the catalog has exactly one Ready version, so no environment can be launched on a superseded version and no managed PlatformUpdate can ever be available

> _Note: this issue was identified against the code base at commit `2a691aaff8afa441aec5bdca5cbebc469b34be7c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPlatformVersions

## Description
One net-new root cause, reached by three independent behavioral checks.

Cause 1 of 1: the emulator's platform-version catalog publishes at most ONE PlatformStatus=Ready version per platform branch, so the query "give me a platform version of a supported branch that has a newer Ready sibling" — the only deterministic way to stand an environment up on a not-the-newest platform and thereby make a minor PlatformUpdate managed action available — has no answer at all. Failing checks: elasticbeanstalk.concurrent-apply-same-managed-action-id-race, elasticbeanstalk.e2e-operations-role-gates-managed-action-apply, elasticbeanstalk.managed-action-scheduled-then-becomes-pending-after-window.

AWS: Smithy: ListPlatformBranches -> PlatformBranchSummaryList of PlatformBranchSummary{PlatformName, BranchName, LifecycleState (beta | supported | deprecated | retired), BranchOrder, SupportedTierList}; ListPlatformVersions (Filters/MaxRecords @range min 1/NextToken; paginated items=PlatformSummaryList) -> PlatformSummaryList of PlatformSummary{PlatformArn, PlatformOwner, PlatformStatus (enum Creating|Failed|Ready|Deleting|Deleted), PlatformCategory, OperatingSystemName, OperatingSystemVersion, SupportedTierList, SupportedAddonList, PlatformLifecycleState, PlatformVersion, PlatformBranchName, PlatformBranchLifecycleState}. PlatformSummary.PlatformLifecycleState is documented "Possible values: recommended | empty — If an empty value is returned, the platform version is supported but isn't the recommended one for its branch." That sentence is only meaningful because a branch normally carries MORE THAN ONE simultaneously-Ready version: the recommended (newest) one plus its still-supported predecessors, which remain Ready and creatable until their deprecation window elapses. Filtering ListPlatformVersions by Filters=[{Type: PlatformBranchName, Operator: '=', Values: ['<branch>']}] on real AWS therefore returns several Ready PlatformSummary entries per supported branch, differing in PlatformVersion, with exactly one of them marked PlatformLifecycleState=recommended. Which concrete version strings exist is recorded behavior only and is not a requirement; the structural rule — a supported branch exposes its predecessor version(s) as Ready alongside the recommended one — is. That rule is what makes the managed-platform-update surface reachable: create an environment on a non-recommended Ready version with aws:elasticbeanstalk:managedactions ManagedActionsEnabled=true and aws:elasticbeanstalk:managedactions:platformupdate UpdateLevel=minor, and the service discovers a PlatformUpdate ManagedAction (ActionType=PlatformUpdate, Status Scheduled -> Pending -> Running, per ManagedAction/ActionStatus/ActionType in the model) that DescribeEnvironmentManagedActions reports and ApplyEnvironmentManagedAction can act on.

Emulator: the catalog answers ListPlatformBranches with 42 supported branches, and for EVERY one of them ListPlatformVersions filtered to that BranchName returns a single entry whose PlatformStatus is Ready — the recommended version only, with no superseded-but-Ready predecessor. The three checks each enumerate all supported branches, fetch every branch's version list (following NextToken), and fail their setup with no AWS call having misbehaved on the wire: "none of 42 supported platform branches currently has two or more Ready versions"; "no Elastic Beanstalk platform branch has 2+ Ready versions ... every branch's ListPlatformVersions entry today shows exactly one (Recommended) version"; "no platform branch in this account/region currently has two or more Ready versions". The catalog is emulator-owned, deterministic seed data, so this is not a transient property of an account: the premise can never become true against this emulator and the entire managed-platform-update behavior behind it (scheduled-to-pending window transition, apply, apply-race refusal with ManagedActionInvalidStateException, managed-action history) is unreachable.

Why: a client that resolves a platform branch to a version cannot distinguish "supported but not recommended" from "does not exist", because no such version is ever listed; PlatformLifecycleState's documented empty value is unobservable. Worse, every client workflow built on managed platform updates — launch on the branch's previous version, wait for the service to schedule the PlatformUpdate, apply it inside or outside the maintenance window, and read the result from DescribeEnvironmentManagedActionHistory — cannot even be set up, so a customer porting that workflow sees it silently do nothing rather than fail loudly.

Fix: the elasticbeanstalk platform-catalog seed data and the ListPlatformVersions handler that projects it into PlatformSummary — each supported branch's version set must include its superseded predecessor version(s) as PlatformStatus=Ready with an empty/absent PlatformLifecycleState alongside the single recommended entry, and those predecessor PlatformArns must be accepted by CreateEnvironment's PlatformArn so the managed-action machinery that consumes them (DescribeEnvironmentManagedActions/ApplyEnvironmentManagedAction) is reachable. Related but NOT covering: the open wire issue 20270101T225206Z-elasticbeanstalk-3-causes-the-platform-version-catalog-and.md reports that ListPlatformVersions serves a stale version per branch and omits PlatformLifecycleState; it is about the contents and serialization of the entries that ARE returned, not about the branch carrying only one Ready version, and closing it would not make a second Ready version appear. 20261226T045957Z-elasticbeanstalk-listplatformbranches-reports-a-currently-supported-platform-branch.md covers a branch's LifecycleState only.

Traces: the three failing checks listed above, all three failing in their platform-selection helper before any environment is created.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 217/251 passed; elasticbeanstalk 179/191, 12 failed, of which 9 are marked OWNED by open issues and these 3 are not.

1) [mismatch] elasticbeanstalk.managed-action-scheduled-then-becomes-pending-after-window
   File check_elasticbeanstalk_managed_action_scheduled_then_becomes_pending_after_window.py, line 226 in _create_ready_environment -> line 91 in _pick_old_platform_arn:
   AssertionError: none of 42 supported platform branches currently has two or more Ready versions, so there is no way to guarantee a minor platform update is available to schedule right now; ...
   The helper does: list_platform_branches(Filters=[{Attribute: LifecycleState, Operator: '=', Values: ['supported']}], MaxRecords=100) paged to exhaustion -> 42 branches; then for each branch list_platform_versions(Filters=[{Type: PlatformBranchName, Operator: '=', Values: [branch]}]) and counts entries with PlatformStatus == 'Ready'. Expected: at least one branch with len(ready) >= 2. Actual: every branch yields len(ready) == 1.

2) [mismatch] elasticbeanstalk.e2e-operations-role-gates-managed-action-apply
   File check_elasticbeanstalk_e2e_operations_role_gates_managed_action_apply.py, line 28 in run -> line 261 in _pick_old_platform_arn:
   AssertionError: no Elastic Beanstalk platform branch has 2+ Ready versions in this account/region right now to construct a genuine 'not the newest' update opportunity -- every branch's ListPlatformVersions entry today shows exactly one (Recommended) version; ...

3) [mismatch] elasticbeanstalk.concurrent-apply-same-managed-action-id-race
   File check_elasticbeanstalk_concurrent_apply_same_managed_action_id_race.py, line 33 in run:
   AssertionError: no platform branch in this account/region currently has two or more Ready versions, so there is no way to guarantee a platform update is available to schedule; ...
   Here _pick_old_platform_arn additionally accepts any version older than the newest Ready one (not only Ready ones) and still returns None, i.e. no branch exposes ANY version below its newest Ready version.

All three abort in setup, before create_environment, so no downstream managed-action behavior was exercised and none of the three reports a bad status, error code or body on any call — the divergence is the shape of the catalog the emulator serves.

Model cited: services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json — ListPlatformVersions{Filters, MaxRecords @range min 1, NextToken} -> PlatformSummaryList -> PlatformSummary{..., PlatformStatus: enum [Creating, Failed, Ready, Deleting, Deleted], PlatformLifecycleState: "recommended | empty ... the platform version is supported but isn't the recommended one for its branch", PlatformVersion, PlatformBranchName, PlatformBranchLifecycleState}; ListPlatformBranches -> PlatformBranchSummary{PlatformName, BranchName, LifecycleState, BranchOrder, SupportedTierList}; ManagedAction{ActionId, ActionDescription, ActionType: enum [InstanceRefresh, PlatformUpdate, Unknown], Status: enum [Scheduled, Pending, Running, Unknown], WindowStartTime}.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Reproduce directly against the booted emulator:
   a. eb.list_platform_branches(Filters=[{'Attribute': 'LifecycleState', 'Operator': '=', 'Values': ['supported']}], MaxRecords=100), following NextToken — note the branch names (42 today).
   b. For each BranchName, eb.list_platform_versions(Filters=[{'Type': 'PlatformBranchName', 'Operator': '=', 'Values': [BranchName]}]), following NextToken, and count PlatformSummaryList entries with PlatformStatus == 'Ready'.
   c. Observe every branch returns exactly one Ready entry (and no entry with a lower PlatformVersion). Expected on AWS: at least one — in practice most — supported branch exposes two or more Ready versions, exactly one of which carries PlatformLifecycleState=recommended while the predecessor's PlatformLifecycleState is empty/absent.
3. After the catalog is fixed, re-replay the three checks in trace_ids individually; each then proceeds past its _pick_old_platform_arn helper and exercises the managed-action surface (create_environment with PlatformArn = the non-recommended Ready version plus aws:elasticbeanstalk:managedactions ManagedActionsEnabled=true / PreferredStartTime / platformupdate UpdateLevel=minor; then describe_environment_managed_actions must report a PlatformUpdate ManagedAction with Status Scheduled, it must become Pending when its window opens, apply_environment_managed_action must succeed exactly once for one ActionId with the loser getting ManagedActionInvalidStateException, and describe_environment_managed_action_history must hold exactly one entry for that ActionId). Those downstream assertions were never reached in this run and may surface further causes once the catalog unblocks them.
