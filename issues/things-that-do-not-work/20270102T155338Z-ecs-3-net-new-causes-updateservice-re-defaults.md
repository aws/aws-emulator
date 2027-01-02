Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair ecs-service-awsvpc-subnet-count-limit
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|UpdateService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].availabilityZoneRebalancing
Issue-Key: ecs|CreateService|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 7f3683c12b943ee20669b47ffae9b74de3824cba

# ecs: 3 net-new causes — UpdateService re-defaults availabilityZoneRebalancing to ENABLED instead of keeping the service's value, and the awsvpc subnet refusal names the wrong subnet id

> _Note: this issue was identified against the code base at commit `7f3683c12b943ee20669b47ffae9b74de3824cba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Three net-new ECS divergences, bundled because they all concern the stored/reported shape of an ECS service. Causes 1 and 2 share one root (the service's availabilityZoneRebalancing value is not the stored one after an update); cause 3 is an error-message defect on the awsvpc network configuration path. A fixer must close all three.

Cause 1 of 3 — UpdateService re-defaults availabilityZoneRebalancing instead of preserving the existing service value (operation: UpdateService).
AWS: Smithy: UpdateServiceRequest.availabilityZoneRebalancing targets the AvailabilityZoneRebalancing enum and is OPTIONAL, and its documentation states the default explicitly: "For update service requests, when no value is specified for AvailabilityZoneRebalancing, Amazon ECS defaults to the existing service's AvailabilityZoneRebalancing value. If the service never had an AvailabilityZoneRebalancing value set, Amazon ECS treats this as DISABLED." (The ENABLED default applies only to CREATE service requests.) The same wording is carried on Service.availabilityZoneRebalancing. The recorded UpdateService response for a service whose stored value is DISABLED therefore returns service.availabilityZoneRebalancing = "DISABLED", and an update that omits the member never changes it.
Emulator: the UpdateService response returns $.service.availabilityZoneRebalancing = "ENABLED" where the recording has "DISABLED" — the handler applies the CREATE-side default (ENABLED) to an update that did not carry the member, overwriting whatever the service held.
Why: a client that disabled Availability Zone rebalancing on a service, then performs any unrelated update (a desiredCount scale, a task-definition roll), silently gets rebalancing turned back ON in the emulator. Every subsequent read reports a placement policy the caller never asked for, and configuration-drift / idempotent-apply tooling (Terraform, CDK, a reconciler) sees a field it must fight to keep at DISABLED on every apply.
Fix: the UpdateService handler in the ecs service crate — the merge that builds the updated service record from the stored one. An omitted availabilityZoneRebalancing must leave the stored value untouched (and be treated as DISABLED only when the service never had one); the ENABLED default belongs in CreateService alone.
Traces: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#5 (representative; 4 steps in cluster, also task#11 and ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#15, #task#17).

Cause 2 of 3 — DescribeServices reports the re-defaulted value, so the drift is durable in state (operation: DescribeServices).
AWS: Smithy: Service.availabilityZoneRebalancing (AvailabilityZoneRebalancing enum), documented as above; a DescribeServices read after an update that omitted the member reports the value the service actually holds, which in the recording is "DISABLED".
Emulator: $.services[0].availabilityZoneRebalancing = "ENABLED" where the recording has "DISABLED" — confirming cause 1 is not a response-rendering slip but a write: the clobbered value is persisted and served back on subsequent reads.
Why: the wrong value is not transient. Any client that reads the service back to confirm its configuration — a drift detector, a console refresh, a deploy gate — is told rebalancing is enabled on a service that AWS would report as DISABLED.
Fix: same component as cause 1 (the state written by the UpdateService handler); DescribeServices' serializer should then need no change. Verify by re-replaying the DescribeServices step after the update.
Traces: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#6 (representative; 2 steps in cluster, also ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#16).

Cause 3 of 3 — the awsvpc subnet-lookup refusal names the FIRST requested subnet instead of the one that does not exist (operation: CreateService).
AWS: Smithy: CreateService.networkConfiguration -> NetworkConfiguration/AwsVpcConfiguration.subnets; CreateService models InvalidParameterException (client error, HTTP 400). The message text itself is recorded behavior only; the recording shows AWS relaying the EC2 subnet lookup as a single sentence of this shape: "Error retrieving subnet information for [<every subnet id as requested, comma-separated, in request order>]: The subnet ID '<the subnet id that does not exist>' does not exist (ErrorCode: InvalidSubnetID.NotFound)". Fixed text: "Error retrieving subnet information for [", "]: The subnet ID '", "' does not exist (ErrorCode: InvalidSubnetID.NotFound)". Variable parts taken from the request and from EC2 state: the bracketed list is the request's subnet ids verbatim and in order, and the quoted id is the specific requested subnet that EC2 could not resolve — not a fixed position in the list.
Emulator: status and error class match (400), but the quoted id is wrong: the emulator reports "The subnet ID 'subnet-00000000000000001' does not exist" — the first entry of the requested list — where the recording quotes the requested id that is actually absent (in the recorded run, the ninth of sixteen). The bracketed list is correct, so the defect is solely in which element the validator picks to name.
Why: the refusal misidentifies the faulty input. A caller with a long subnet list is told a subnet that exists is missing, so it deletes/recreates or re-checks the wrong subnet while the genuinely absent one stays unnoticed; automated remediation keyed on the quoted id repairs the wrong resource and the create keeps failing.
Fix: the CreateService awsvpc network-configuration validation in the ecs service crate — the subnet-resolution loop must carry the id of the subnet whose lookup failed into the message rather than formatting the message from the head of the requested list.
Traces: ecs-service-awsvpc-subnet-count-limit#task#4.

No already-open issue covers these: the replay report shows no owner for any of the three clusters, and the open subnet-related issues concern other services (ec2/eks/dms/redshift subnet refusals), not ECS CreateService.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (emulator_up=true, 2239/2308 steps passed):

Cause 1 — fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events, step task#5, UpdateService, expected 200 / actual 200:
  $.service.availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')
  cluster of 4: ...#task#5, ...#task#11, ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#15, #task#17

Cause 2 — fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events, step task#6, DescribeServices, expected 200 / actual 200:
  $.services[0].availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')
  cluster of 2: ...#task#6, ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#16

Cause 3 — fixture ecs-service-awsvpc-subnet-count-limit, step task#4, CreateService, expected 400 / actual 400:
  $.message: value_mismatch
    expected: "Error retrieving subnet information for [subnet-...001, ..., subnet-...010]: The subnet ID 'subnet-00000000000000009' does not exist (ErrorCode: InvalidSubnetID.NotFound)"
    actual:   "Error retrieving subnet information for [subnet-...001, ..., subnet-...010]: The subnet ID 'subnet-00000000000000001' does not exist (ErrorCode: InvalidSubnetID.NotFound)"
  (the bracketed 16-id list is identical in both; only the quoted id differs — the emulator names the first requested subnet, AWS names the absent one)

Model citations: UpdateServiceRequest.availabilityZoneRebalancing and Service.availabilityZoneRebalancing docs (create defaults to ENABLED, update defaults to the existing service's value, DISABLED when never set); CreateService errors include InvalidParameterException (400).

## Steps to Reproduce
Cause 1 & 2:
1. Create an ECS cluster and register a task definition; create an EC2-launch-type service whose availabilityZoneRebalancing is DISABLED (or was never set).
2. Call UpdateService on it WITHOUT passing availabilityZoneRebalancing (e.g. only desiredCount or taskDefinition).
3. Read $.service.availabilityZoneRebalancing in the UpdateService response: the emulator returns 'ENABLED'; AWS returns the service's existing value ('DISABLED').
4. Call DescribeServices for the same service and read $.services[0].availabilityZoneRebalancing: the emulator still reports 'ENABLED', showing the value was overwritten in state.
   Replay: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events steps task#5 (UpdateService) and task#6 (DescribeServices).

Cause 3:
1. Create a VPC with several subnets; note one subnet id that does NOT exist (never created or deleted).
2. Call CreateService with launchType FARGATE and networkConfiguration.awsvpcConfiguration.subnets listing many existing subnet ids with the nonexistent one somewhere in the middle of the list.
3. Read the 400 InvalidParameterException message: the emulator quotes the FIRST subnet id in the list as nonexistent; AWS quotes the id that actually does not exist.
   Replay: ecs-service-awsvpc-subnet-count-limit step task#4.
