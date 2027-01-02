Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 39f33d547d8639a0a352d8b9b48acf5e135bbc51

# eks: the add-on configurationValues → in-cluster workload flow still reaches no verdict — CreateAddon/DescribeAddon/UpdateAddon/DeleteAddon never settle inside a client session (check killed at its 60 s budget)

> _Note: this issue was identified against the code base at commit `39f33d547d8639a0a352d8b9b48acf5e135bbc51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
One net-new root cause, grounded in the single behavioral check the replay report lists under '### eks' that it marks neither ALREADY FILED nor OWNED by an open issue's replay key. It is not a REOPENS: no call here is refused that a fixed issue claimed to fix.

Cause 1 of 1: the managed add-on configurationValues flow (CreateAddon -> DescribeAddon -> the kube-system Deployment the add-on controller writes -> UpdateAddon -> DeleteAddon(preserve=false)) never settles — the check is killed at its process budget with no assertion graded at all, so no status, error code or message is produced for any step of the flow.

AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json) models CreateAddon as POST /clusters/{clusterName}/addons -> 200 {addon} taking configurationValues (String) and resolveConflicts (ResolveConflicts enum); DescribeAddon as GET /clusters/{clusterName}/addons/{addonName} -> 200 {addon}, with ResourceNotFoundException (404) while the add-on is not installed; UpdateAddon as POST /clusters/{clusterName}/addons/{addonName}/update -> 200 {update}; DeleteAddon as DELETE /clusters/{clusterName}/addons/{addonName}?preserve -> 200 {addon}; DescribeAddonVersions and DescribeAddonConfiguration supply the compatibility catalogue and the JSON configurationSchema whose own integer replica property and default the value under test is derived from. The in-cluster half is recorded behavior only (no Smithy shape covers a Kubernetes Deployment): CreateAddon(metrics-server, configurationValues={'<the schema's replica property>': N}, resolveConflicts=OVERWRITE) leaves CREATING for addon.status 'ACTIVE' inside a client session; the add-on controller writes kube-system/metrics-server with spec.replicas == N and converges status.readyReplicas to N; UpdateAddon back to the schema's own default MOVES both values; DeleteAddon(preserve=false) removes the object so GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server answers 404, and a further UpdateAddon on the deleted add-on is refused ResourceNotFoundException (404). The requirement is the general one — the Deployment's replica count EQUALS whatever configurationValues named, and it follows a later UpdateAddon; N, the add-on version, the cluster name and the node count are per-run values, not part of the requirement.

Emulator: 'the check timed out: its process outlived its 60s budget and was killed'. There is no HTTP status, no error code and no message — the flow produces no answer at all. Nothing is observed for the add-on leaving CREATING, for spec.replicas/readyReplicas, for the UpdateAddon move, or for DeleteAddon(preserve=false) removing the object. Hypothesis (neither the model nor the recording states where it stalls): the shared cluster/node-group activation prefix, or the add-on's progression out of CREATING, never converges, so calls hang rather than answer and the terminal data-plane reads are never attempted.

Why: configurationValues is the only supported way to configure a managed add-on. A client that sets it can never observe whether the configuration reached the cluster, and because the emulator hangs instead of answering or failing, no client-side timeout/retry or pipeline wait-for-ACTIVE logic ever fires — an automation waiting on DescribeAddon waits forever instead of getting a terminal status.

Fix: the eks crate's add-on lifecycle handlers (CreateAddon, DescribeAddon, UpdateAddon, DeleteAddon) and the state they project, together with the served cluster data plane: an add-on must settle out of CREATING/UPDATING inside a client session, render configurationValues into the kube-system Deployment it manages, reconcile readyReplicas, follow a subsequent UpdateAddon, and remove the object on DeleteAddon(preserve=false) — and nothing unserved may hang instead of answering. Note the open issues that describe this same flow but whose recorded replay keys no longer join, so the report leaves the check unowned: 20261229T170903Z-eks-2-net-new-causes-the-add-on-10d2f7.md, 20261228T050623Z-eks-4-net-new-causes-the-published-oidc.md, 20261227T033547Z-eks-2-causes-a-cluster-created-with-accessconfig.md, 20261226T140521Z-eks-an-add-on-s-configurationvalues-never-reach-db61fa.md, 20261226T073425Z-eks-an-add-on-s-configurationvalues-never-reach-0f8c43.md, 20261221T123150Z-eks-2-causes-an-add-on-s-configurationvalues-19c3fb.md, 20261220T035535Z-eks-3-causes-the-add-on-configurationvalues-flow.md and 20261218T015133Z-eks-2-net-new-causes-the-add-on.md — close this together with them rather than treating it as a separate flow.

Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Cause 1 — [mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload:
  Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — no HTTP status, no error code, no error message; the flow is cut off with no assertion graded, so neither the add-on's status progression nor any in-cluster object is ever observed.
  Expected (AWS): CreateAddon(clusterName=<cluster>, addonName=metrics-server, addonVersion=<a version DescribeAddonVersions declares compatible with the cluster's version>, configurationValues=JSON naming the configurationSchema's own integer replica property with value N, resolveConflicts=OVERWRITE) returns 200 {addon} and DescribeAddon leaves 'CREATING' for 'ACTIVE' inside a client session; GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server then returns 200 with spec.replicas == N and converges status.readyReplicas == N; UpdateAddon with configurationValues set to the schema's default returns 200 {update}, DescribeAddon returns to 'ACTIVE', and spec.replicas MOVES to that default; DeleteAddon(preserve=false) returns 200 {addon}, DescribeAddon then answers ResourceNotFoundException (404), that Deployment GET answers 404, and a further UpdateAddon on the deleted add-on is refused with error code 'ResourceNotFoundException' (404). Fixed text in that refusal is the error code and its not-found sentence; the cluster name and add-on name in the message are values from the request.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite; the check eks.addon-configuration-values-reach-the-in-cluster-workload is killed at its budget with no verdict.
2. By hand: adopt or create the shared cluster and a two-node managed node group and poll both to ACTIVE.
3. Read a compatible addonVersion for 'metrics-server' from DescribeAddonVersions(addonName='metrics-server', kubernetesVersion=<the cluster's version>), then read the configurationSchema from DescribeAddonConfiguration for that version and take its single integer replica property and default.
4. CreateAddon(clusterName=<cluster>, addonName='metrics-server', addonVersion=<that version>, configurationValues=json({'<property>': N}) with N != the schema default and N <= the Ready node count, resolveConflicts='OVERWRITE'), then poll DescribeAddon for status ACTIVE. Observe the flow does not answer inside a client session.
5. GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server through the cluster endpoint with an aws-iam-authenticator bearer token and compare spec.replicas and status.readyReplicas with N.
6. UpdateAddon with configurationValues=json({'<property>': <schema default>}) and re-read the Deployment, expecting spec.replicas to move.
7. DeleteAddon(preserve=false), expect DescribeAddon -> ResourceNotFoundException, the Deployment GET -> 404, and a further UpdateAddon -> ResourceNotFoundException.
8. Re-replay eks.addon-configuration-values-reach-the-in-cluster-workload to confirm the fix.
