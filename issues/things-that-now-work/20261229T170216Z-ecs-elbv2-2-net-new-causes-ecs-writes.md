Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__elbv2.fargate-service-behind-a-target-group-logs-started-and-registered-target-events ecs__elbv2.fargate-service-scaled-to-zero-logs-deregistered-draining-and-stopped-events ecs__elbv2.express-shared-load-balancer-outlives-all-but-the-last-service
Issue-Key: ecs__elbv2.fargate-service-behind-a-target-group-logs-started-and-registered-target-events|run#10|AssertionError|assert [e for e in events if " registered " in e] == [registered], (
Issue-Key: ecs__elbv2.fargate-service-scaled-to-zero-logs-deregistered-draining-and-stopped-events|run#13|AssertionError|assert [e for e in new if " deregistered " in e] == [deregistered], (
Issue-Key: ecs__elbv2.express-shared-load-balancer-outlives-all-but-the-last-service|_until#20|AssertionError|raise AssertionError(f"{what}: not reached in {cap_s:.0f}s, last read {value!r}")
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 6dd8c415b7c6c1662cda403bd0952b754e616442

# ecs__elbv2: 2 net-new causes — ECS writes no target registration/deregistration service events for a load-balanced service, and an Express service's shared load balancer and target group never become observable

> _Note: this issue was identified against the code base at commit `6dd8c415b7c6c1662cda403bd0952b754e616442`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Two net-new root causes under the `### ecs__elbv2` heading of this replay. Neither of the listed failing checks carried an ALREADY FILED or an OWNED by marker.

=== Cause 1 of 2: a load-balanced ECS service logs no target registration or deregistration events. Failing checks: ecs__elbv2.fargate-service-behind-a-target-group-logs-started-and-registered-target-events, ecs__elbv2.fargate-service-scaled-to-zero-logs-deregistered-draining-and-stopped-events.
AWS:      recorded behavior only (Smithy models Service.events: ServiceEvents of ServiceEvent{id, createdAt, message}; the message text is not modeled). Recorded behavior: when a service with a loadBalancers entry starts a task and registers it in its target group, DescribeServices reports an event whose message is `(service <service-name>) registered <n> targets in (target-group <target-group ARN>)`, beside the `(service <service-name>) has started <n> tasks: (task <task id>).` event; when the service is scaled to zero, it reports `(service <service-name>) deregistered <n> targets in (target-group <target-group ARN>)` and the draining event, beside `(service <service-name>) has stopped <n> running tasks: (task <task id>).`. The fixed text is `(service ` ... `) registered ` / ` targets in (target-group ` ... `)` (and the `deregistered` twin); the service name, the count and the target-group ARN come from the service's own state. Exactly one such event is written per registration/deregistration.
Emulator: DescribeServices reports the task-lifecycle and deployment events only — `has started 1 tasks: (task ...)`, `(deployment ecs-svc/...) deployment completed.`, `has reached a steady state.` on the scale-up, and `has stopped 1 running tasks: (task ...)`, `deployment completed.`, `has reached a steady state.` on the scale-down — and NO event containing ` registered ` or ` deregistered `. The target-group side of the service's lifecycle is never recorded.
Why:      these events are how an operator (and every ECS/ALB runbook) confirms that a task actually joined or left its target group, and the only ECS-side record that the load-balancer wiring took effect. With them missing, a client cannot distinguish 'task running but never registered behind the ALB' from a healthy rollout, and any automation that waits for the registration event waits forever.
Fix:      the ECS service-event state in the ecs service — emit the registered/deregistered (and draining) service events, with the service name, target count and target-group ARN of the registration, at the same points the task started/stopped events are emitted.
Traces:   the two checks above.

=== Cause 2 of 2: an Express service's shared load balancer and target group never become ACTIVE/observable. Failing check: ecs__elbv2.express-shared-load-balancer-outlives-all-but-the-last-service.
AWS:      recorded behavior only. Recorded behavior: an Express ECS service provisions, through its infrastructure role, a load balancer, listener and target group, and the service revision reports them so a client can read the ingress off DescribeServiceRevisions — the load balancer and target group reach ACTIVE and the revision carries the resolved ingress for the revision ARN.
Emulator: polling the service revision for its load balancer and target group returns an EMPTY mapping (`{}`) for the whole budget: `service one's load balancer and target group ACTIVE: not reached in 30s, last read {}`. Nothing is ever published for the revision, so the shared-load-balancer lifecycle this check exercises (the balancer outliving every service but the last) is never reachable.
Why:      the ingress of an Express service is the only way a client learns the URL/target group fronting it; an empty read means the service is reported as created while nothing is serving it, and a client's readiness gate never opens.
Fix:      the Express service provisioning path in the ecs service — populate the service revision's load balancer and target group (and their ACTIVE status) when the service's infrastructure is provisioned, and keep the shared balancer's lifecycle tied to the last service referencing it.
Traces:   ecs__elbv2.express-shared-load-balancer-outlives-all-but-the-last-service.

## Evidence
Cause 1 — [mismatch] ecs__elbv2.fargate-service-behind-a-target-group-logs-started-and-registered-target-events
  expected exactly one event: '(service <service-name>) registered 1 targets in (target-group <target-group ARN>)'
  actual (the whole event list): ['(service <s>) (deployment ecs-svc/0000000000000000001) deployment completed.', '(service <s>) has reached a steady state.', '(service <s>) has started 1 tasks: (task <id>).'] — no ' registered ' event at all
  [mismatch] ecs__elbv2.fargate-service-scaled-to-zero-logs-deregistered-draining-and-stopped-events
  expected exactly one event: '(service <service-name>) deregistered 1 targets in (target-group <target-group ARN>)' after the scale-down
  actual: ['(service <s>) has stopped 1 running tasks: (task <id>).', '(service <s>) (deployment ecs-svc/0000000000000000001) deployment completed.', '(service <s>) has reached a steady state.'] — no ' deregistered ' event
  (The service names, task ids and target-group ARNs in the recording are this run's generated values; the requirement is the event's fixed text with the service's own name, count and target-group ARN.)

Cause 2 — [mismatch] ecs__elbv2.express-shared-load-balancer-outlives-all-but-the-last-service
  AssertionError: service one's load balancer and target group ACTIVE: not reached in 30s, last read {}
  (the ingress read off the service revision ARN is empty for the whole poll)

## Steps to Reproduce
1. Cause 1: create a VPC/subnets, an ALB target group and listener; CreateService(launchType='FARGATE', desiredCount=1, loadBalancers=[{targetGroupArn:<tg>, containerName:<c>, containerPort:<p>}]); wait for steady state, then DescribeServices and assert the events contain exactly one '(service <name>) registered 1 targets in (target-group <tg ARN>)' beside the 'has started 1 tasks' event. Then UpdateService(desiredCount=0); after the tasks stop, assert the new events contain exactly one '(service <name>) deregistered 1 targets in (target-group <tg ARN>)' and the draining event beside 'has stopped 1 running tasks'.
2. Cause 2: create an Express ECS service with an infrastructure role permitted the elasticloadbalancing Create*/Modify*/Register*/Deregister*/Delete* actions, then poll the service revision (DescribeServiceRevisions on serviceRevisionArn) until its load balancer and target group are reported ACTIVE -> the ingress must be non-empty; create a second service sharing the balancer, delete the first, and confirm the balancer survives until the last service referencing it is deleted.
3. Re-replay the three checks listed in trace_ids.
