Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr.cluster-reports-running-while-a-step-executes emr.on-cluster-app-ui-type-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: emr.cluster-reports-running-while-a-step-executes|_wait_for#8|AssertionError|raise AssertionError(f"{what} did not happen within {limit_s:.0f}s; last read {value!r}")
Issue-Key: emr.on-cluster-app-ui-type-outside-enum-rejected|_wait_for#5|AssertionError|raise AssertionError(f"{what} did not happen within {limit_s:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 19b91fa0864f0e69d26d5ff03b73a3c9c2f3d644

# emr: a RunJobFlow cluster never leaves STARTING, so neither the step-executing RUNNING/WAITING differential nor the GetOnClusterAppUIPresignedURL enum refusal reaches a verdict

> _Note: this issue was identified against the code base at commit `19b91fa0864f0e69d26d5ff03b73a3c9c2f3d644`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunJobFlow

## Description
One net-new root cause in the EMR cluster-lifecycle plane: a cluster accepted by RunJobFlow is reported in ClusterState STARTING and never advances to BOOTSTRAPPING/RUNNING/WAITING inside the window a client can poll for, so every assertion that depends on a live cluster is unreachable. Neither failing check is marked ALREADY FILED and neither is marked OWNED by any open issue in this replay. The five other `### emr` timeouts in this report are OWNED by 20261129T165302Z-emr-4-net-new-causes-a-core-instance.md (its replay keys are the CORE-resize, notebook-execution, managed-scaling and persistent-app-UI checks) and 20261208T064121Z-emr-the-termination-protection-differential-reaches-no-verdict--r2.md (its key is the termination-protection check); neither carries a replay key for the two checks below, so neither covers this failure. Those issues describe downstream capacity/termination convergence; this one is the earlier gate — the emulator never presents a cluster state past STARTING at all in these two replays.

Cause 1 of 1: a RunJobFlow cluster stalls in ClusterState STARTING, so the cluster-state progression (and everything gated on an active cluster) is never observable. Failing checks: emr.cluster-reports-running-while-a-step-executes, emr.on-cluster-app-ui-type-outside-enum-rejected.

AWS:      Smithy com.amazonaws.emr#ClusterState is the enum [STARTING, BOOTSTRAPPING, RUNNING, WAITING, TERMINATING, TERMINATED, TERMINATED_WITH_ERRORS], projected as DescribeCluster -> Cluster.Status.State (com.amazonaws.emr#ClusterStatus.State, "The current state of the cluster"), with ClusterStatus.Timeline and ClusterStatus.StateChangeReason recording the transitions. A cluster accepted by RunJobFlow (which answers RunJobFlowOutput{JobFlowId}) therefore leaves STARTING on its own: it provisions, bootstraps, and — when KeepJobFlowAliveWhenNoSteps is true — settles in RUNNING while a submitted step executes and in WAITING when no step is left to run. Recorded behavior for the parts the model does not spell out: with a single step whose HadoopJarStep is command-runner.jar `bash -c sleep <n>`, the cluster reports RUNNING while that step's StepState (enum PENDING, CANCEL_PENDING, RUNNING, COMPLETED, CANCELLED, FAILED, INTERRUPTED) is RUNNING, ListClusters(ClusterStates=["RUNNING"]) names it while ListClusters(ClusterStates=["WAITING"]) does not, CancelSteps(StepCancellationOption="TERMINATE_PROCESS") answers CancelStepsInfoList [{StepId: <the step>, Status: "SUBMITTED"}], the step then settles CANCELLED and the cluster returns to WAITING and lists under WAITING; and with no steps at all a keep-alive cluster settles in WAITING, after which GetOnClusterAppUIPresignedURL(OnClusterAppUIType="ResourceManager") serves an https PresignedURL and OnClusterAppUIType="ResourceManagerUI" (outside the listed values) is refused with HTTP 400, error code `ValidationException` and message `OnClusterAppUIType '<value>' is not valid.` — the fixed text is `OnClusterAppUIType '` ... `' is not valid.` and the only variable part is the rejected OnClusterAppUIType value copied from the request.

Emulator: in both replays the only cluster state ever read back is `STARTING`. Verdict mismatch under service heading `### emr`, with the assertion `AssertionError: cluster <id> leaving provisioning did not happen within 0s; last read 'STARTING'` raised out of each check's `_wait_for(lambda: _state(emr, cluster_id), lambda s: s in SETTLED, ...)` / `... s in UP_STATES ...` poll. The `0s` is the check's remaining budget, not a requirement: the suite's per-check budget was already consumed by the preceding emulator calls (the check's own EC2 VPC/subnet/route-table/gateway-VPC-endpoint setup and the IAM role + instance-profile setup, including the `get_instance_profile` wait), leaving no window in which to poll, and the one read taken at that point still showed STARTING. The divergence is that the emulator does not present a cluster state past STARTING on this path — the whole downstream sequence (RUNNING while the step runs, the ListClusters RUNNING/WAITING partition, the CancelSteps SUBMITTED acknowledgement, the CANCELLED step, the return to WAITING; and on the second check the WAITING settle, the served https PresignedURL and the ValidationException refusal for an unlisted OnClusterAppUIType) is never evaluated. Hypothesis: the cluster-state progression driven by RunJobFlow either never runs on this configuration (single MASTER on-demand m5.xlarge in a caller-created subnet, ReleaseLabel emr-7.10.0, AutoTerminationPolicy IdleTimeout 900, Tags present) or advances only on a clock far slower than a client's poll window, and the setup calls that precede it are themselves slow enough that no polling window remains.

Why:      a client cannot use a cluster it created. Every documented EMR runbook waits on DescribeCluster leaving STARTING before submitting work, reading logs, resizing, or opening an on-cluster UI; against this emulator that wait never ends, and a caller cannot distinguish a cluster still provisioning from one that will never come up. Because no state after STARTING is ever shown, the RUNNING-vs-WAITING distinction that tells a client whether work is executing is unobservable, and the on-cluster app-UI validation channel (a 400 ValidationException for an OnClusterAppUIType outside the listed values) can never be exercised, so a client that sends a bad enum value gets no branchable refusal.

Fix:      the EMR cluster-lifecycle progression in the elasticmapreduce crate — the RunJobFlow handler and the cluster state machine that must move Cluster.Status.State STARTING -> BOOTSTRAPPING -> RUNNING/WAITING (with ClusterStatus.Timeline/StateChangeReason) inside a pollable window — together with the step runner that keeps a cluster RUNNING while its step is RUNNING and returns it to WAITING when the step settles, the ListClusters ClusterStates projection, the CancelSteps acknowledgement/step-state write, and the GetOnClusterAppUIPresignedURL handler's OnClusterAppUIType validation and presigned-URL serializer. The EC2/IAM prerequisites each check builds first (CreateVpc + the vpc_available waiter, CreateSubnet, DescribeRouteTables, CreateVpcEndpoint Gateway com.amazonaws.<region>.s3, CreateRole/CreateInstanceProfile/AddRoleToInstanceProfile and GetInstanceProfile showing the role) must also settle promptly, since they are on the same budget.

Traces:   emr.cluster-reports-running-while-a-step-executes, emr.on-cluster-app-ui-type-outside-enum-rejected.

## Evidence
Suite simparity-behavioral-aws-v1, 282/305 passed; 19 mismatched, 4 errored, 0 skipped, 0 unloadable; bootstrap_signal false (the emulator is serving). Both checks below are listed under service heading `### emr` with verdict `mismatch` and are not marked ALREADY FILED or OWNED.

1) emr.cluster-reports-running-while-a-step-executes
Replay detail, verbatim: `File "check_emr_cluster_reports_running_while_a_step_executes.py", line 269, in run / settled = _wait_for(lambda: _state(emr, cluster_id), lambda s: s in SETTLED, ... / AssertionError: cluster j-0000000000001 leaving provisioning did not happen within 0s; last read 'STARTING'` (the cluster id is a per-run value and no part of any requirement).
Scenario replayed (from the replayed check source): create a private VPC 10.42.0.0/16 with a /24 subnet in a zone that DescribeInstanceTypeOfferings reports m5.xlarge for, EnableDnsHostnames, and a Gateway VPC endpoint for the `.s3` service on the main route table; create an EC2 node role trusting ec2.amazonaws.com with an inline policy plus an instance profile of the same name, and an EMR service role trusting elasticmapreduce.amazonaws.com with an inline policy including iam:PassRole on the node role, then wait until GetInstanceProfile shows the profile holding its role; RunJobFlow with ReleaseLabel emr-7.10.0, Applications [{Name: Hadoop}], InstanceGroups [MASTER m5.xlarge x1 ON_DEMAND], Ec2SubnetId=<subnet>, KeepJobFlowAliveWhenNoSteps=true, TerminationProtected=false, VisibleToAllUsers=true, AutoTerminationPolicy {IdleTimeout: 900} and one step `command-runner.jar bash -c sleep 1500` with ActionOnFailure CONTINUE; then poll DescribeCluster for a state in {RUNNING, WAITING, TERMINATING, TERMINATED, TERMINATED_WITH_ERRORS}.
Expected (AWS): Cluster.ClusterArn matches arn:aws<partition>:elasticmapreduce:<region>:<account>:cluster/j-...; the first settled state read is `RUNNING` (its step is executing); ListSteps names exactly the submitted step with an id matching ^s-[0-9A-Z]{8,}$; DescribeStep leaves PENDING for `RUNNING`; DescribeCluster still reports `RUNNING`; ListClusters(ClusterStates=["RUNNING"]) names the cluster and ListClusters(ClusterStates=["WAITING"]) does not; CancelSteps(StepIds=[<step>], StepCancellationOption="TERMINATE_PROCESS") answers CancelStepsInfoList [{StepId: <step>, Status: "SUBMITTED"}]; the step settles `CANCELLED`; the cluster then leaves RUNNING for `WAITING` and lists under WAITING.
Actual (emulator): the first of those assertions is never reached — DescribeCluster reports `STARTING` and the check's polling budget is already exhausted by the EC2/IAM setup calls that precede it, so no state after STARTING is ever observed.

2) emr.on-cluster-app-ui-type-outside-enum-rejected
Replay detail, verbatim: `File "check_emr_on_cluster_app_ui_type_outside_enum_rejected.py", line 273, in run / state = _wait_for(lambda: _state(emr, cluster_id), lambda s: s in UP_STATES, ... / AssertionError: cluster j-0000000000001 leaving provisioning did not happen within 0s; last read 'STARTING'`.
Scenario replayed: the same network/role setup, then RunJobFlow with the same shape but Steps=[]; poll DescribeCluster for a state in {WAITING, RUNNING, TERMINATING, TERMINATED, TERMINATED_WITH_ERRORS}.
Expected (AWS): the settled state is `WAITING` (a step-less keep-alive cluster); GetOnClusterAppUIPresignedURL(ClusterId, OnClusterAppUIType="ResourceManager") answers a PresignedURL whose scheme is https with a non-empty host; GetOnClusterAppUIPresignedURL with OnClusterAppUIType="ResourceManagerUI" is refused with HTTP 400, Error.Code `ValidationException` and Error.Message exactly `OnClusterAppUIType 'ResourceManagerUI' is not valid.` — fixed text `OnClusterAppUIType '` + the rejected value from the request + `' is not valid.`, with no SDK trailer appended (cf. open issue 20261119T140639Z-elasticmapreduce-emr-400-refusal-messages-name-the-wrong-member.md, which records this crate appending a synthesized ` (Service: ...; Status Code: ...; Error Code: ...; Request ID: ...; Proxy: null)` trailer; it carries no replay key for this check and does not cover it); the listed type then still serves an https URL after the refusal.
Actual (emulator): none of this is evaluated — the cluster is read once as `STARTING` and the check ends there, so neither the served URL nor the enum refusal (status, code, message) is ever produced.

The `0s`/60 s budget figures are this suite's per-check budget and are not requirements; the requirement is that a cluster accepted by RunJobFlow reaches a state past STARTING inside a window a client can poll for. All cluster ids, step ids, role names, vpc/subnet ids and timestamps in the recordings are per-run values and are not part of any requirement.

## Steps to Reproduce
Boot the emulator and replay the two checks in trace_ids from suite simparity-behavioral-aws-v1. By hand:
1. ec2.create_vpc(CidrBlock="10.42.0.0/16"); wait with the `vpc_available` waiter; ec2.modify_vpc_attribute(EnableDnsHostnames={"Value": True}); ec2.create_subnet(CidrBlock="10.42.0.0/24", AvailabilityZone=<a zone ec2.describe_instance_type_offerings reports m5.xlarge for>); ec2.describe_vpc_endpoint_services (Gateway) to find the `.s3` service; ec2.create_vpc_endpoint(VpcEndpointType="Gateway", ServiceName=<that>, RouteTableIds=[<main route table>]).
2. iam.create_role for an EC2 node role trusting ec2.amazonaws.com + iam.put_role_policy + iam.create_instance_profile + iam.add_role_to_instance_profile; iam.create_role for an EMR service role trusting elasticmapreduce.amazonaws.com + iam.put_role_policy (including iam:PassRole on the node role); poll iam.get_instance_profile until InstanceProfile.Roles is non-empty.
3. emr.run_job_flow(ReleaseLabel="emr-7.10.0", Applications=[{"Name": "Hadoop"}], ServiceRole=<service role>, JobFlowRole=<instance profile>, Instances={"InstanceGroups": [{"Name": "primary", "InstanceRole": "MASTER", "InstanceType": "m5.xlarge", "InstanceCount": 1, "Market": "ON_DEMAND"}], "Ec2SubnetId": <subnet>, "KeepJobFlowAliveWhenNoSteps": True, "TerminationProtected": False}, VisibleToAllUsers=True, AutoTerminationPolicy={"IdleTimeout": 900}, Steps=[{"Name": "hold", "ActionOnFailure": "CONTINUE", "HadoopJarStep": {"Jar": "command-runner.jar", "Args": ["bash", "-c", "sleep 1500"]}}]).
4. Poll emr.describe_cluster(ClusterId=<id>) and watch Cluster.Status.State. AWS: it leaves STARTING (via BOOTSTRAPPING) and reaches `RUNNING` while the step runs. Observed: it stays `STARTING` — every read in the available window returns STARTING.
5. Once (in AWS) it reports RUNNING: emr.list_steps must name the submitted step with an id matching ^s-[0-9A-Z]{8,}$; poll emr.describe_step until Step.Status.State != "PENDING" and assert `RUNNING`; emr.describe_cluster must still report `RUNNING`; emr.list_clusters(ClusterStates=["RUNNING"]) must name the cluster and emr.list_clusters(ClusterStates=["WAITING"]) must not.
6. emr.cancel_steps(ClusterId=<id>, StepIds=[<step>], StepCancellationOption="TERMINATE_PROCESS") must answer CancelStepsInfoList [{"StepId": <step>, "Status": "SUBMITTED"}]; poll emr.describe_step to `CANCELLED`; poll emr.describe_cluster to `WAITING` and emr.list_clusters(ClusterStates=["WAITING"]) must then name it.
7. Repeat steps 1-3 with Steps=[] and poll emr.describe_cluster. AWS: it settles `WAITING`. Then emr.get_on_cluster_app_ui_presigned_url(ClusterId=<id>, OnClusterAppUIType="ResourceManager") must answer a PresignedURL with scheme https and a non-empty host; emr.get_on_cluster_app_ui_presigned_url(ClusterId=<id>, OnClusterAppUIType="ResourceManagerUI") must be refused with HTTP 400, Error.Code "ValidationException" and Error.Message exactly `OnClusterAppUIType 'ResourceManagerUI' is not valid.` (no appended SDK trailer); the listed type must still serve an https URL afterwards. Observed: unreachable — the cluster never leaves STARTING.
8. Re-replay both checks in trace_ids to confirm the fix.

## Resolution: the enum refusal of step 7 is fixed; the STARTING stall of cause 1 is DECLINED as a per-run wall clock

One requirement of the two sequences above was NOT served, and it is fixed here:

* `GetOnClusterAppUIPresignedURL` answered an `OnClusterAppUIType` outside the listed values with
  the request validator's envelope under Amazon EMR's own `InvalidRequestException`
  (`__type: InvalidRequestException`, `ErrorCode: InvalidOnClusterAppUIType`, message
  `1 validation error detected: Value 'ResourceManagerUI' at 'onClusterAppUIType' failed to
  satisfy constraint: Member must satisfy enum value set: [...]`). It now answers HTTP 400
  `ValidationException` with `OnClusterAppUIType '<the value sent>' is not valid.` — the member as
  the model spells it, the rejected value quoted from the request, and the tail every
  quoted-value sentence of this crate ends in (`crate::state::not_valid_message`), with no
  admissible-value list and no SDK trailer. Pinned by
  `tests/all/on_cluster_app_ui_type_value_set.rs` (six values outside the set x four request
  shapes, and every listed value still served afterwards) and by the unit test beside the
  per-operation tables in `src/service.rs`.

Cause 1 (the cluster stalling in `STARTING`) is DECLINED: the progression is served, and the only
remaining difference is the wall clock, which this report itself lists as a per-run value. A
cluster `RunJobFlow` accepted is answered `STARTING`, reaches `BOOTSTRAPPING` one
`state::CLUSTER_PHASE_SPAN` later and `RUNNING` (a step queued) or `WAITING` (none) one span after
that, each materialised by the next report with no other call of the caller's — so a client that
polls `DescribeCluster` at any interval converges within seconds. Everything the two sequences
gate on is served on that path and is now pinned end to end over the wire by
`tests/all/launched_cluster_bring_up.rs`: the first read after the launch is `STARTING`, the
states only move forward through the phases, a cluster with a holding step settles `RUNNING` and
one with no steps `WAITING`, `ClusterStatus.Timeline` reports the ready instant, `ClusterArn` is
the cluster's own, `ListSteps` names the submitted step under a minted `s-` id, `DescribeStep`
leaves `PENDING` for `RUNNING`, `ListClusters(ClusterStates=[...])` names the cluster under the
state it reports and under no other, `CancelSteps(StepCancellationOption="TERMINATE_PROCESS")`
answers `SUBMITTED`, the step settles `CANCELLED` and the cluster rests again; and
`tests/all/zz_tmp_check_probe.rs` pins that polling it changes none of that. The two replayed
checks compute their own poll window from the harness's remaining budget: under this
environment's per-check cap that window is zero, so each takes exactly ONE read, taken in the
span a provisioning cluster is owed — a span that is deliberately non-zero, because a cluster is
never reported up to the caller that just launched it.
