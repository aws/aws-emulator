Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-create-service-sixth-placement-strategy-rule-rejected
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-create-service-sixth-placement-strategy-rule-rejected ecs-service-binpack-placement-field-must-be-cpu-or-memory ecs-service-lifecycle-on-cluster ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive ecs-service-deployment-pause-hook-continue
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|CreateService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].availabilityZoneRebalancing
Issue-Key: ecs|DeleteService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|UpdateService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 70f3ecf0a279885f39e163a93e9739f83694300c

# ecs: service records report the inverted availabilityZoneRebalancing value on create, update, describe and delete

> _Note: this issue was identified against the code base at commit `70f3ecf0a279885f39e163a93e9739f83694300c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
FOUR net-new causes, one root behaviour: every ECS service response serves the OPPOSITE AvailabilityZoneRebalancing enum value from the one AWS reports for the same service, on the CreateService response, on the UpdateService response, and on every later DescribeServices / DeleteService read of the stored record. Where AWS reports DISABLED the emulator reports ENABLED, and where AWS reports ENABLED the emulator reports DISABLED. All four steps are HTTP 200 on both sides; only this member diverges.

AWS (shared by all four causes): Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models availabilityZoneRebalancing on CreateServiceRequest, UpdateServiceRequest and the Service output shape, targeting AvailabilityZoneRebalancing, an enum whose only values are ENABLED and DISABLED. CreateServiceRequest.availabilityZoneRebalancing's documentation states the defaulting rule exactly: "For create service requests, when no value is specified for AvailabilityZoneRebalancing, Amazon ECS defaults the value to ENABLED" and "For update service requests, when no value is specified for AvailabilityZoneRebalancing, Amazon ECS defaults to the existing service's AvailabilityZoneRebalancing value. If the service never had an AvailabilityZoneRebalancing value set, Amazon ECS treats this as DISABLED." So the requirement is: an explicitly supplied value is stored and echoed verbatim; an omitted value on create becomes ENABLED; an omitted value on update preserves the stored value. The recorded responses are consistent with that rule (a create that reports DISABLED supplied DISABLED; an update that reports ENABLED supplied or preserved ENABLED).

Cause 1 of 4: CreateService answers 200 with service.availabilityZoneRebalancing = 'ENABLED' for a service AWS reports as 'DISABLED'. Emulator: replay detail verbatim "$.service.availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')". Key service=ecs|CreateService|status=200->200|keys=$.service.availabilityZoneRebalancing; affected_count 2. Fixture ecs-create-service-sixth-placement-strategy-rule-rejected, step task#3 (cluster also covers ecs-service-binpack-placement-field-must-be-cpu-or-memory#task#4).

Cause 2 of 4: DescribeServices replays the same wrong value for the created service, so the wrong value is in the STORED service record, not only in the CreateService serializer. Emulator: "$.services[0].availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')". Key service=ecs|DescribeServices|status=200->200|keys=$.services[0].availabilityZoneRebalancing; affected_count 6. Fixture ecs-create-service-sixth-placement-strategy-rule-rejected, step task#5 (cluster also covers that fixture's task#7, ecs-service-binpack-placement-field-must-be-cpu-or-memory#task#5, ecs-service-lifecycle-on-cluster#task#12 and ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive task#12 and task#14).

Cause 3 of 4: DeleteService's returned service snapshot carries the same wrong value. Emulator: "$.service.availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')". Key service=ecs|DeleteService|status=200->200|keys=$.service.availabilityZoneRebalancing; affected_count 3. Fixture ecs-create-service-sixth-placement-strategy-rule-rejected, step task#6 (cluster also covers ecs-service-lifecycle-on-cluster#task#11 and ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#13).

Cause 4 of 4: UpdateService diverges in the OPPOSITE direction — it answers 200 with 'DISABLED' where AWS reports 'ENABLED'. Emulator: "$.service.availabilityZoneRebalancing: value_mismatch (expected 'ENABLED', got 'DISABLED')". Key service=ecs|UpdateService|status=200->200|keys=$.service.availabilityZoneRebalancing; affected_count 3. Fixture ecs-service-deployment-pause-hook-continue, step task#6 (cluster also covers ecs-service-lifecycle-on-cluster#task#5 and ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#11). That the two directions co-occur inside ONE fixture is what ties the four causes together: in ecs-service-lifecycle-on-cluster the recorded value goes ENABLED (task#5, update) then DISABLED (task#11 delete / task#12 describe) while the emulator goes DISABLED then ENABLED over the same steps. Hypothesis: the emulator negates the enum when it stores or serialises it (or applies the create/update defaulting rules unconditionally, ignoring the value the request supplied), rather than echoing the supplied value.

Why: availabilityZoneRebalancing decides whether ECS relocates tasks to rebalance them across Availability Zones. A client that sets the member and reads the service back to confirm it sees the opposite setting, so it concludes rebalancing is on when it is off (and vice versa); an IaC tool that diffs the live service against its template reports permanent spurious drift and rewrites the member on every apply; and anything reasoning about placement behaviour against the emulator draws the opposite conclusion from AWS.

Fix: the ECS service state and the CreateService/UpdateService handlers in the ecs crate — whichever step maps the request's availabilityZoneRebalancing onto the stored service record (the value DescribeServices and DeleteService replay), plus the defaulting rule for an omitted member, which must be ENABLED on create and the stored value on update.

This REOPENS behaviour previously closed: the resolved issues 20261120T005727Z-ecs-service-records-report-the-wrong-availabilityzonerebalancing-default.md, 20261208T075404Z-ecs-updateservice-re-applies-the-create-time-availabilityzonerebalancing.md, 20261212T235339Z-ecs-service-responses-default-availabilityzonerebalancing-to-disabled-and.md and 20261221T082953Z-ecs-stores-availabilityzonerebalancing-enabled-and-truncates-the-systemcontrols.md all covered this member; they are FIXED, so none of them owns these clusters, and replay reports owned_by EMPTY for all four.

Traces: ecs-create-service-sixth-placement-strategy-rule-rejected#task#3, ecs-create-service-sixth-placement-strategy-rule-rejected#task#5, ecs-create-service-sixth-placement-strategy-rule-rejected#task#6, ecs-service-deployment-pause-hook-continue#task#6.

## Evidence
Cause 1 — fixture ecs-create-service-sixth-placement-strategy-rule-rejected, step task#3, CreateService, status 200 expected / 200 actual. Detail verbatim: "$.service.availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')". divergence_key service=ecs|CreateService|status=200->200|keys=$.service.availabilityZoneRebalancing, affected_count 2 (ecs-create-service-sixth-placement-strategy-rule-rejected#task#3, ecs-service-binpack-placement-field-must-be-cpu-or-memory#task#4). owned_by: [].

Cause 2 — fixture ecs-create-service-sixth-placement-strategy-rule-rejected, step task#5, DescribeServices, 200/200. Detail verbatim: "$.services[0].availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')". divergence_key service=ecs|DescribeServices|status=200->200|keys=$.services[0].availabilityZoneRebalancing, affected_count 6. owned_by: [].

Cause 3 — fixture ecs-create-service-sixth-placement-strategy-rule-rejected, step task#6, DeleteService, 200/200. Detail verbatim: "$.service.availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')". divergence_key service=ecs|DeleteService|status=200->200|keys=$.service.availabilityZoneRebalancing, affected_count 3. owned_by: [].

Cause 4 — fixture ecs-service-deployment-pause-hook-continue, step task#6, UpdateService, 200/200. Detail verbatim: "$.service.availabilityZoneRebalancing: value_mismatch (expected 'ENABLED', got 'DISABLED')". divergence_key service=ecs|UpdateService|status=200->200|keys=$.service.availabilityZoneRebalancing, affected_count 3. owned_by: [].

No status, error code or message diverges in any of the four clusters — every step is 200/200 and the single diverging body member is availabilityZoneRebalancing. The only values quoted are the two enum members ENABLED and DISABLED, which are the complete value set of AvailabilityZoneRebalancing in the Smithy model; no per-run id, host, name or timestamp is asserted.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. replay_wire_corpus for trace set simparity-wire-aws-v1.
3. Fixture ecs-create-service-sixth-placement-strategy-rule-rejected, step task#3: CreateService with availabilityZoneRebalancing set to DISABLED and read service.availabilityZoneRebalancing from the 200 response — AWS echoes DISABLED, the emulator answers ENABLED.
4. Step task#5: DescribeServices on the same service — the stored record replays ENABLED too, so the wrong value is persisted, not just serialised.
5. Step task#6: DeleteService on that service — the returned snapshot also reports ENABLED.
6. Fixture ecs-service-deployment-pause-hook-continue, step task#6 (and ecs-service-lifecycle-on-cluster#task#5): UpdateService on a service whose effective value is ENABLED — AWS reports ENABLED, the emulator reports DISABLED, i.e. the divergence flips with the requested value rather than being a fixed default.
