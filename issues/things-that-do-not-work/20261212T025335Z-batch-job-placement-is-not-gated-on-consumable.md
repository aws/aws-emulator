Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.concurrent-consumable-resource-allocation-enforces-capacity
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.concurrent-consumable-resource-allocation-enforces-capacity|run#24|AssertionError|assert (status_a in running_statuses) != (status_b in running_statuses), (
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 8d7c7a536e873091c90beca5f31e94de03cf56f8

# batch: job placement is not gated on consumable-resource availability — two jobs each claiming the only unit of a totalQuantity=1 REPLENISHABLE resource are both admitted past RUNNABLE (1 cause)

> _Note: this issue was identified against the code base at commit `8d7c7a536e873091c90beca5f31e94de03cf56f8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: AWS Batch does not place a job whose job definition declares a consumable-resource requirement until the required quantity of that resource is actually available; the emulator places every job regardless, so a fixed-quantity consumable resource enforces no capacity at all.

AWS: Smithy (services/service-com-amazonaws-batch-awsbatchv20160810): CreateConsumableResource takes `totalQuantity` (Long) and `resourceType` (REPLENISHABLE | NON_REPLENISHABLE); RegisterJobDefinition/SubmitJob carry `consumableResourceProperties.consumableResourceList` of `ConsumableResourceRequirement` — "Information about a consumable resource required to run a job" — each naming a `consumableResource` and a `quantity`. DescribeConsumableResource returns `totalQuantity`, `inUseQuantity` ("The amount of the consumable resource that is currently in use") and `availableQuantity`. The scheduling rule AWS documents for consumable resources is that a job stays in RUNNABLE until every consumable resource it requires has the required quantity available, and the quantity is held for the duration of the job and (for REPLENISHABLE) returned when the job reaches a terminal state. Consequences a client can observe: with one resource of totalQuantity=1 and two jobs each requiring quantity 1, exactly one job progresses past RUNNABLE at a time; the other remains in SUBMITTED/PENDING/RUNNABLE; `inUseQuantity` never exceeds `totalQuantity`, `availableQuantity` always equals `totalQuantity - inUseQuantity`, and `inUseQuantity` returns to 0 once both jobs finish; the second job's `startedAt` is not earlier than the first job's `stoppedAt`. This is recorded behavior for the ordering/withholding part: the model states the members and their meaning but not the scheduling rule, and the recording is what grades it.

Emulator: with a REPLENISHABLE resource of totalQuantity=1 and a container job definition carrying consumableResourceList=[{consumableResource: <arn>, quantity: 1}], two concurrently submitted jobs are BOTH admitted — the check observes job a in SUCCEEDED while job b is already in STARTING (`AssertionError: exactly one job should have progressed past RUNNABLE, got a=SUCCEEDED b=STARTING`). Neither job was ever withheld in RUNNABLE on the resource, so the single unit was handed to two jobs. The accounting read back through DescribeConsumableResource never showed more than 1 in use while both jobs held the unit, so it also under-reports the second holder rather than exposing the over-allocation. Hypothesis: the placement path never consults or reserves consumableResourceList at all, and `inUseQuantity` is derived from something other than the set of jobs currently holding the resource.

Why: a client that sizes concurrency with a consumable resource (a license seat, a database connection pool, a throttled downstream) gets no concurrency limit from the emulator. Every job runs at once, the resource's reported in-use figure does not match the jobs actually holding it, and any test that asserts serialization, queueing behind a held resource, or the release-then-admit ordering (loser `startedAt` >= winner `stoppedAt`) passes against AWS and fails — or, worse, silently over-runs the modelled capacity — against the emulator.

Fix: the batch job-placement/scheduler component that decides when a job leaves RUNNABLE, plus the consumable-resource state it reads. Placement must, per job, resolve the effective consumableResourceList (job definition plus `consumableResourcePropertiesOverride` from SubmitJob), atomically reserve each required quantity against the resource's `availableQuantity`, and withhold placement (leave the job RUNNABLE) when any requirement cannot be satisfied; the resource's `inUseQuantity` must be the sum of the reservations currently held, with `availableQuantity = totalQuantity - inUseQuantity`, and a REPLENISHABLE resource must return the reservation when the holding job goes terminal so a withheld job is then admitted. No status code or error message is involved — AWS accepts both SubmitJob calls with HTTP 200; the divergence is entirely in the lifecycle.

Note for triage: no open issue covers this cause. 20261207T184252Z-batch-cloudformation-aws-batch-consumableresource-rejection-reason-diverges.md concerns the AWS::Batch::ConsumableResource validation wording only, and 20261109T161717Z-batch-3-net-new-causes-tag-untag-204.md concerns a Fargate job not reaching SUCCEEDED; here jobs do run, they are just never gated on the resource.

Traces: behavioral check batch.concurrent-consumable-resource-allocation-enforces-capacity (group concurrency), assertion at check_batch_concurrent_consumable_resource_allocation_enforces_capacity.py line 108.

## Evidence
Check: batch.concurrent-consumable-resource-allocation-enforces-capacity [mismatch]

Setup performed by the check: CreateConsumableResource(resourceType=REPLENISHABLE, totalQuantity=1); RegisterJobDefinition(type=container, platformCapabilities=[FARGATE], command=["sleep","40"], consumableResourceProperties={consumableResourceList:[{consumableResource:<cr-arn>, quantity:1}]}); two SubmitJob calls issued concurrently against the same ENABLED job queue / VALID FARGATE compute environment (maxvCpus=4, so vCPU is not the binding constraint).

Expected (AWS): exactly one of the two jobs in {STARTING, RUNNING, SUCCEEDED} while the other is in {SUBMITTED, PENDING, RUNNABLE}; DescribeConsumableResource.inUseQuantity <= totalQuantity and == the number of jobs holding the unit; both jobs eventually SUCCEEDED; inUseQuantity back to 0; loser.startedAt >= winner.stoppedAt.

Actual (emulator):
  File "check_batch_concurrent_consumable_resource_allocation_enforces_capacity.py", line 108, in run
    assert (status_a in running_statuses) != (status_b in running_statuses), (
  AssertionError: exactly one job should have progressed past RUNNABLE, got a=SUCCEEDED b=STARTING

Both jobs were admitted past RUNNABLE on a resource with totalQuantity=1 and per-job quantity=1. DescribeConsumableResource reported inUseQuantity of at most 1 throughout, i.e. it never reflected the second job's hold either.

## Steps to Reproduce
1. Create a VPC/subnet/SG and an ECS task execution role; create a MANAGED/FARGATE compute environment (state=ENABLED, maxvCpus=4) and an ENABLED job queue bound to it; wait for both to report VALID.
2. batch.create_consumable_resource(consumableResourceName=<name>, resourceType="REPLENISHABLE", totalQuantity=1) -> note consumableResourceArn.
3. batch.register_job_definition(type="container", platformCapabilities=["FARGATE"], containerProperties={image:..., resourceRequirements:[{type:VCPU,value:"0.25"},{type:MEMORY,value:"512"}], command:["sleep","40"], networkConfiguration:{assignPublicIp:"ENABLED"}, executionRoleArn:<role>}, consumableResourceProperties={"consumableResourceList":[{"consumableResource":<cr-arn>,"quantity":1}]}).
4. Submit two jobs concurrently against that queue and job definition.
5. Poll batch.describe_jobs for both job ids until at least one is in STARTING or RUNNING, then read both statuses.
   AWS: exactly one is in {STARTING,RUNNING,SUCCEEDED} and the other is still in {SUBMITTED,PENDING,RUNNABLE}.
   Emulator: both are past RUNNABLE (observed a=SUCCEEDED, b=STARTING).
6. Also poll batch.describe_consumable_resource(consumableResource=<cr-arn>) during the overlap: inUseQuantity must equal the number of jobs holding the unit and availableQuantity must equal totalQuantity - inUseQuantity; after both jobs go terminal inUseQuantity must be 0.
7. Finally compare winner stoppedAt against loser startedAt: the loser must not have started before the winner released the unit.
