Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 4663fb415e8a32686a709b187bfe91f02b5bc69b

# UpdateMonitor lets localResourcesToRemove empty a monitor's localResources, the one list the crate's siblings refuse to empty

_Filed: 2026-12-08T22:53:03Z_
_Operation: UpdateMonitor | Class: validation_

> _Note: this issue was identified against the code base at commit `4663fb415e8a32686a709b187bfe91f02b5bc69b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Monitor::apply_update` — the function `UpdateMonitor` applies a request through — checks only the MAXIMUM of each merged resource list. It has no minimum, so a request whose `localResourcesToRemove` names every entry the monitor holds succeeds and leaves the stored record with `localResources: []`, which the next `GetMonitor` reports.

That is a monitor `CreateMonitor` could not have minted: the model gives `CreateMonitorInput.localResources` `@length(min 1)` on top of `@required`, and the member's own documentation says the list IS where the agent runs ("A local resource in a workload is the location of the host, or hosts, where the Network Flow Monitor agent is installed"). The update path therefore produces a state the create path forbids.

This is the ONE such invariant the crate does not keep. Its two sibling update paths both keep theirs, in the state module right next to this one:
* `PerformanceMonitor::apply_update` refuses a removal that would leave no target, under a constant whose doc states exactly the rule this handler is missing ("A monitor tracking nothing is not a monitor the create could have minted, so an update that would remove its last target is refused").
* `UpdateScope` refuses a `resourcesToDelete` that would empty `targets` ("a scope must keep at least one target").

The remote list is a different case and must stay as it is: `remoteResources` carries no `@length` minimum in the model (it is optional on the create), and an existing test pins that emptying it is allowed — so only the LOCAL list needs the floor.

## Evidence

Model (smithy_query query="operation" operation="CreateMonitor"): `"localResources": {"target": "MonitorLocalResources", "length": {"min": 1}, "required": true, "type": "list"}` — and the list shape itself carries no length (smithy_query query="shape" shape="MonitorLocalResources": `{"type": "list", "member": "MonitorLocalResource"}`), so nothing before the handler can hold the UPDATE path to it. Member doc, quoted in the handler's own header, src/ops/create_monitor.rs:62-67: "`localResources` (MonitorLocalResources) **required** — The local resources to monitor. A local resource in a workload is the location of the host, or hosts, where the Network Flow Monitor agent is installed."

The path that skips the floor — src/state.rs:414-421, reached from src/ops/update_monitor.rs:268 (`monitor.apply_update(&input)`):
```
let local = merged_resources(&self.local_resources, local_to_remove, local_to_add);
if local.len() > MAX_MONITOR_RESOURCES {
    return Err(("localResourcesToAdd", too_many_resources(local.len())));
}
let remote = merged_resources(&self.remote_resources, remote_to_remove, remote_to_add);
if remote.len() > MAX_MONITOR_RESOURCES {
    return Err(("remoteResourcesToAdd", too_many_resources(remote.len())));
}
```
Its own doc names only the ceiling — src/state.rs:393-398: "A request that would leave a stored list past [`MAX_MONITOR_RESOURCES`] is refused ... The request's own list lengths are refused earlier, by [`request_overflow`]".

The sibling that keeps the floor — src/state/performance_monitors.rs:53-56:
```
/// The fewest resources a performance monitor tracks — `targets`' own `@length`
/// minimum. A monitor tracking nothing is not a monitor the create could have
/// minted, so an update that would remove its last target is refused.
pub const MIN_PERFORMANCE_MONITOR_TARGETS: usize = 1;
```
enforced at src/state/performance_monitors.rs:165-167:
```
if targets.len() < MIN_PERFORMANCE_MONITOR_TARGETS {
    return Err(("targetsToRemove", no_performance_targets_left()));
}
```
and the scope sibling, src/ops/update_scope.rs:265-273:
```
if targets.is_empty() {
    return Err(UpdateScopeErrorModeled::ValidationException(
        crate::state::field_validation(
            "resourcesToDelete",
            "a scope must keep at least one target",
        ),
    )
    .into());
}
```

Test coverage: tests/all/monitor_update.rs drives the update table over removals, but no row removes the LAST local resource — the closest row is :149-163 `case: "every remote resource removed: the list empties"`, which empties the REMOTE list (`expect_local: vec![("AWS::EC2::VPC", "vpc-1")]`, `expect_remote: vec![]`) and is the case the model does allow. Row :135-148 ("one of three local resources removed") keeps two local entries. So adding the local floor leaves every existing row green.

## Steps to Reproduce

1. CreateScope with one target for the request's own account and Region; keep `scopeArn`.
2. CreateMonitor(monitorName='last-local', scopeArn=<that ARN>, localResources=[{"type":"AWS::EC2::VPC","identifier":"vpc-1"}]) — 200.
3. UpdateMonitor('last-local', {"localResourcesToRemove":[{"type":"AWS::EC2::VPC","identifier":"vpc-1"}]}) — answers 200 with `localResources: []` and moves `modifiedAt`.
4. GetMonitor('last-local') — reports `localResources: []`, a monitor CreateMonitor cannot mint (`@length(min 1)`).
5. Compare the same removal on the two sibling planes: CreatePerformanceMonitor(targets=[{"type":"AWS::EC2::VPC","identifier":"vpc-1"}]) then UpdatePerformanceMonitor(targetsToRemove=[that target]) is refused 400 ('a performance monitor tracks at least 1 target, so its last one cannot be removed'), and UpdateScope(resourcesToDelete=[the scope's only target]) is refused 400 ('a scope must keep at least one target').
