Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.gateway-load-balancer-target-reads-initial-with-registration-reasons-before-unhealthy elbv2.nlb-target-reports-administrative-override-only-while-in-service elbv2.target-health-reason-and-description-present-unless-healthy elbv2.nlb-failed-target-holds-unhealthy-draining-and-recovers-to-healthy elbv2.nlb-alb-target-turns-healthy-without-a-reason-and-follows-the-alb-answer elbv2.ip-target-health-reason-tracks-backend-answer elbv2.gateway-target-not-in-use-until-attached-and-outside-enabled-zones elbv2.gateway-target-leaves-and-reenters-service-with-backend-answer
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.gateway-load-balancer-target-reads-initial-with-registration-reasons-before-unhealthy|run#15|AssertionError|raise AssertionError(f"the target never failed its health checks: {reads[-3:]!r}")
Issue-Key: elbv2.nlb-target-reports-administrative-override-only-while-in-service|_until#16|AssertionError|raise AssertionError(f"{what} did not happen; the last reads were {seen[-3:]!r}")
Issue-Key: elbv2.target-health-reason-and-description-present-unless-healthy|_wait_state#37|AssertionError|raise AssertionError(f"target never reached {want!r}; last rows {rows!r}")
Issue-Key: elbv2.nlb-failed-target-holds-unhealthy-draining-and-recovers-to-healthy|_until#31|AssertionError|raise AssertionError(f"{what} not seen within {budget_s:.0f}s; last read {value!r}")
Issue-Key: elbv2.nlb-alb-target-turns-healthy-without-a-reason-and-follows-the-alb-answer|_poll#35|AssertionError|raise AssertionError(f"{what} did not happen in time; last read {value!r}")
Issue-Key: elbv2.ip-target-health-reason-tracks-backend-answer|_until#48|AssertionError|raise AssertionError(f"{what} not reached within {cap:.0f}s; last read {value!r}")
Issue-Key: elbv2.gateway-target-not-in-use-until-attached-and-outside-enabled-zones|run#33|AssertionError|assert attached[_OFF_ZONE]["TargetHealth"] == {
Issue-Key: elbv2.gateway-target-leaves-and-reenters-service-with-backend-answer|run#44|AssertionError|assert out.get("Description") == _OUT_OF_SERVICE[reason], (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: f4c2f78c8cbff2c0c7467172311a282de996f6e6

# elbv2: 4 net-new causes — target health never leaves 'initial' for a target whose checks fail, never returns to 'healthy' once it has failed, Target.NotInUse is described with the wrong of its two AWS descriptions, and Target.ResponseCodeMismatch renders the code list in brackets for a GENEVE group

> _Note: this issue was identified against the code base at commit `f4c2f78c8cbff2c0c7467172311a282de996f6e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Four net-new root causes in the ELBv2 target-health state machine, all observed through DescribeTargetHealth. They are grouped because one service owns them; each is a separate defect and must be closed separately. Related open issues that do NOT cover these checks (none of these checks is marked OWNED/ALREADY FILED in the replay report): 20261221T015400Z-ec2-elbv2-ip-type-target-health-never-settles.md (same stuck-'initial' symptom, but filed under ec2__elbv2 and carrying that suite's checks) and 20261228T162313Z-elbv2-an-alb-attached-ip-target-is-verdicted.md (the opposite timing defect — a verdict reached too early).

=== Cause 1 of 4: a target whose health checks never succeed stays in 'initial'/Elb.InitialHealthChecking forever instead of reaching 'unhealthy' ===
AWS: Smithy (TargetHealth$Reason, this service's model) — 'If the target state is initial, the reason code can be one of Elb.RegistrationInProgress ... Elb.InitialHealthChecking - The load balancer is still sending the target the minimum number of health checks required to determine its health status.' 'initial' is therefore a BOUNDED span: after UnhealthyThresholdCount consecutive failed checks, spaced HealthCheckIntervalSeconds apart, the target moves to State 'unhealthy' with one of the unhealthy reason codes the same member documents — Target.Timeout ('The health check requests timed out', Description 'Connection to target timed out' for a connection-only probe / 'Request timed out' for an HTTP probe), Target.FailedHealthChecks ('The load balancer received an error while establishing a connection to the target or the target response was malformed', Description 'Health checks failed'), or Target.ResponseCodeMismatch. The emulator's own design agrees: services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/src/state/target_health.rs says 'unhealthy once the group's UnhealthyThresholdCount consecutive checks failed'.
Emulator: the target is reported as {'State': 'initial', 'Reason': 'Elb.InitialHealthChecking', 'Description': 'Initial health checks in progress'} on every read, for the whole observation window, and never reaches 'unhealthy'. Seen for an ip target of a GENEVE group behind a gateway load balancer with nothing listening on HealthCheckPort 80 (expected unhealthy/Target.Timeout/'Connection to target timed out'); for an ip target of a TCP group behind an internal NLB with nothing answering on port 8443 (expected unhealthy/Target.FailedHealthChecks); and for an `alb`-type target whose registered ALB answers 200 against Matcher HttpCode 202 (expected unhealthy/Target.FailedHealthChecks/'Health checks failed'). The same read also blocks the later legs of those checks (the draining/override legs, and the recovery leg once the Matcher is widened). Hypothesis: the probe's observation is folded in without ever being counted toward the unhealthy threshold for these registrations (state/target_health.rs `TargetGroupRecord::observed_check` returns without counting when the look observed nothing, and the probe then stays undetermined), or the periodic check is never driven for a group whose target this emulator holds nothing behind. Note the emulator DOES reach 'unhealthy' quickly for a comparable silent in-zone GENEVE ip target in elbv2.gateway-target-not-in-use-until-attached-and-outside-enabled-zones, so the window is not the limit — the state simply does not advance in these paths.
Why: a client cannot distinguish 'the load balancer has not decided yet' from 'the target is failing'. Deployment gates, ECS/ASG rollbacks, zonal-shift tooling and unhealthy-host remediation all wait for 'unhealthy' and instead wait forever; nothing ever reports a reason for a target that never serves.
Fix: the target-health state machine — the verdict counting in state/target_health.rs (the probe/threshold path feeding DescribeTargetHealth) and the observation it is fed from in state/host_counts.rs. The read handler itself is fine.
Traces: elbv2.gateway-load-balancer-target-reads-initial-with-registration-reasons-before-unhealthy (last 3 reads all Elb.InitialHealthChecking; 'the target never failed its health checks'); elbv2.nlb-target-reports-administrative-override-only-while-in-service ('the target failing its health checks did not happen'); elbv2.target-health-reason-and-description-present-unless-healthy ('target never reached unhealthy'); elbv2.nlb-failed-target-holds-unhealthy-draining-and-recovers-to-healthy (last read still initial). Handler: services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/src/ops/describe_target_health.rs:222 (`health_description_of`); state machine: src/state/target_health.rs:1019 (`observed_check`); observation: src/state/host_counts.rs:1707 (`observe`).

=== Cause 2 of 4: a target that has gone 'unhealthy' never returns to 'healthy' after the backend answers acceptably again ===
AWS: health is re-evaluated continuously; Smithy (TargetHealth$Reason) — 'If the target state is healthy, a reason code is not provided' and (TargetHealth$Description) 'If the state is healthy, a description is not provided'. After HealthyThresholdCount consecutive successful checks the target goes back to State 'healthy' with NO Reason and NO Description, whatever it failed with before. Recovery is symmetric with failure: removing the cause (the target's listener answering the matcher again, or a server starting to listen on the health-check port) brings exactly that target back.
Emulator: the target stays 'unhealthy' indefinitely once failed. An `alb`-type NLB target whose ALB default action is changed 503 -> 200 keeps {'State': 'unhealthy', 'Reason': 'Target.FailedHealthChecks', 'Description': 'Health checks failed'}; ip targets whose health-check port (81) only starts being served after the failure keep {'State': 'unhealthy', 'Reason': 'Target.FailedHealthChecks', 'Description': 'Health checks failed'}. The downward transitions in the same checks (healthy -> unhealthy, and matcher-widening in one case) do work, so only the repair direction is missing.
Why: every repair-and-verify workflow breaks — a blue/green rollback, a restarted task, a reopened port or a widened Matcher never shows the target back in service, so a client sees a permanently condemned target and an empty healthy set.
Fix: the same verdict path as cause 1 — the probe must count successful checks toward HealthyThresholdCount for a registration already verdicted unhealthy, and drop Reason/Description when it returns to healthy (state/target_health.rs).
Traces: elbv2.nlb-alb-target-turns-healthy-without-a-reason-and-follows-the-alb-answer ('the ALB target turning healthy again did not happen in time'); elbv2.ip-target-health-reason-tracks-backend-answer ('refused targets healthy once 81 listens not reached'). Same files as cause 1.

=== Cause 3 of 4: Target.NotInUse for a target in a zone the load balancer does not enable carries the other AWS description ===
AWS: Smithy (TargetHealth$Reason) gives Target.NotInUse two distinct causes — 'The target group is not used by any load balancer OR the target is in an Availability Zone that is not enabled for its load balancer' — and AWS words the Description for each: while no load balancer forwards to the group it is 'Target group is not configured to receive traffic from the load balancer'; once a load balancer DOES forward to the group but the target's Availability Zone is not one the load balancer enabled, it is 'Target is in an Availability Zone that is not enabled for the load balancer'. State stays 'unused' and Reason stays 'Target.NotInUse' in both; only the Description distinguishes them. The fixed text is the whole sentence — it carries no value from the request.
Emulator: after the GENEVE group is attached to a gateway load balancer created in only the first zone's subnet, the target registered in the second zone still reads {'State': 'unused', 'Reason': 'Target.NotInUse', 'Description': 'Target group is not configured to receive traffic from the load balancer'} — the unattached wording — instead of the zone wording. (The in-zone sibling of the same group transitions correctly in this check, so only the off-zone description is wrong.)
Why: a client diagnosing 'why does this target get no traffic' is told the group is wired to nothing, when in fact the group is wired and the remedy is to enable that Availability Zone on the load balancer; the two causes need opposite fixes.
Fix: the unused-state description selection in the target-health state machine (state/target_health.rs) — it must branch on whether a load balancer forwards to the group but does not enable the target's zone, using the registration's Availability Zone that the same module already resolves.
Traces: elbv2.gateway-target-not-in-use-until-attached-and-outside-enabled-zones ('the target outside the enabled zone reads ...').

=== Cause 4 of 4: Target.ResponseCodeMismatch on a GENEVE/gateway target group describes the code as a bracketed list ===
AWS: Smithy (TargetHealth$Reason) — 'Target.ResponseCodeMismatch - The health checks did not return an expected HTTP code'. Recorded behavior for a GENEVE group with an HTTP health check whose appliance answers 503 against a 200 matcher: Description 'Health checks failed with these codes: 503' — fixed text 'Health checks failed with these codes: ' followed by the status code(s) the probe actually observed, with no brackets. (The bracketed rendering IS correct for an ALB ip target group — elbv2.ip-target-health-reason-tracks-backend-answer accepts 'Health checks failed with these codes: [404]' — so the emulator is applying one rendering everywhere instead of the per-family wording.)
Emulator: 'Health checks failed with these codes: [503]' — the observed-code collection is formatted with its container's debug/list brackets, so the gateway wording never matches.
Why: the message is a requirement; clients and runbooks that parse or match the reason text for a gateway load balancer see a code that is not a code ('[503]') and cannot attribute the failure to the appliance's status.
Fix: the unhealthy-description formatting for Target.ResponseCodeMismatch in the target-health state machine (state/target_health.rs) — render the observed code(s) in the form the checking load balancer's family publishes, not one bracketed list form for all families.
Traces: elbv2.gateway-target-leaves-and-reenters-service-with-backend-answer ('an appliance out of service with Target.ResponseCodeMismatch described as 'Health checks failed with these codes: [503]'').

## Evidence
Replayed against the emulator; all eight checks are listed under '### elbv2' in the behavioral suite report and none is marked ALREADY FILED or OWNED.

Cause 1 — expected vs actual:
  expected {'State': 'unhealthy', 'Reason': 'Target.Timeout', 'Description': 'Connection to target timed out'} (silent ip target of a GENEVE group, TCP check on port 80, interval 10s, UnhealthyThresholdCount 2)
  actual   {'State': 'initial', 'Reason': 'Elb.InitialHealthChecking', 'Description': 'Initial health checks in progress'} on every read
  expected {'State': 'unhealthy', 'Reason': 'Target.FailedHealthChecks', ...} (ip target 10.x.x.x:8443 behind an internal NLB; and `alb`-type target answering 200 against Matcher 202)
  actual   'initial'/'Elb.InitialHealthChecking' on every read, e.g. 'the target failing its health checks did not happen; the last reads were [{... 'TargetHealth': {'State': 'initial', 'Reason': 'Elb.InitialHealthChecking', 'Description': 'Initial health checks in progress'}, 'AdministrativeOverride': {'State': 'no_override', ...}} x3]'

Cause 2 — expected vs actual:
  expected after the ALB default action returns to 200: TargetHealth == {'State': 'healthy'} only (no Reason, no Description)
  actual   {'State': 'unhealthy', 'Reason': 'Target.FailedHealthChecks', 'Description': 'Health checks failed'} (AdministrativeOverride no_override beside it), permanently
  expected after a listener starts serving health-check port 81: both ip targets {'State': 'healthy'} with (Reason, Description) == (None, None)
  actual   {'10.72.0.4': {'State': 'unhealthy', 'Reason': 'Target.FailedHealthChecks', 'Description': 'Health checks failed'}, '10.72.1.4': {...same...}}

Cause 3 — expected vs actual (attached group, target in a non-enabled AZ):
  expected {'State': 'unused', 'Reason': 'Target.NotInUse', 'Description': 'Target is in an Availability Zone that is not enabled for the load balancer'}
  actual   {'State': 'unused', 'Reason': 'Target.NotInUse', 'Description': 'Target group is not configured to receive traffic from the load balancer'}

Cause 4 — expected vs actual (GENEVE group, HTTP check, appliance answering 503 against matcher 200):
  expected Description 'Health checks failed with these codes: 503'
  actual   Description 'Health checks failed with these codes: [503]'

Model citations: Smithy TargetHealth$Reason / $Description and TargetHealthReasonEnum ('Elb.InitialHealthChecking', 'Target.Timeout', 'Target.FailedHealthChecks', 'Target.ResponseCodeMismatch', 'Target.NotInUse') from services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json.

## Steps to Reproduce
Cause 1 (stuck 'initial'):
1. Create a VPC and a subnet; CreateTargetGroup(Protocol='GENEVE', Port=6081, TargetType='ip', HealthCheckProtocol='TCP', HealthCheckPort='80', HealthCheckIntervalSeconds=10, UnhealthyThresholdCount=2).
2. CreateLoadBalancer(Type='gateway') in that subnet, wait for active, CreateListener forwarding to the group.
3. RegisterTargets with an address in the VPC that nothing listens at.
4. Poll DescribeTargetHealth: AWS reports 'initial' (Elb.RegistrationInProgress then Elb.InitialHealthChecking) and then 'unhealthy'/Target.Timeout/'Connection to target timed out'; the emulator reports 'initial'/Elb.InitialHealthChecking forever.
   The same stall reproduces with a TCP group behind an internal NLB (expected unhealthy/Target.FailedHealthChecks) and with an `alb`-type group whose registered ALB answers 200 against Matcher {'HttpCode': '202'}.

Cause 2 (no recovery):
1. Register an ALB as an `alb`-type target of a TCP group behind an NLB; wait for 'healthy'.
2. ModifyListener on the registered ALB to a fixed response 503; wait for 'unhealthy'/Target.FailedHealthChecks.
3. ModifyListener back to 200 and poll DescribeTargetHealth: AWS returns {'State': 'healthy'} with no Reason/Description; the emulator stays unhealthy.
   Equivalent: ip targets failing because nothing serves health-check port 81, then CreateListener on port 81 — AWS brings exactly those targets back to healthy.

Cause 3 (off-zone description):
1. Create a VPC with one subnet in each of two AZs; CreateTargetGroup(Protocol='GENEVE', TargetType='ip'); RegisterTargets with one address from each subnet — both read unused/Target.NotInUse/'Target group is not configured to receive traffic from the load balancer'.
2. CreateLoadBalancer(Type='gateway') with ONLY the first subnet, then CreateListener forwarding to the group.
3. DescribeTargetHealth: the target in the second AZ must read unused/Target.NotInUse/'Target is in an Availability Zone that is not enabled for the load balancer'; the emulator still returns the unattached wording.

Cause 4 (bracketed codes):
1. CreateTargetGroup(Protocol='GENEVE', Port=6081, TargetType='ip', HealthCheckProtocol='HTTP', HealthCheckPort='80', HealthCheckPath='/') behind a gateway load balancer whose appliance address is served by a backend answering 200; wait for 'healthy'.
2. Make that backend answer 503 and poll DescribeTargetHealth until 'unhealthy'.
3. Read the Description: expected 'Health checks failed with these codes: 503', emulator returns 'Health checks failed with these codes: [503]'.
