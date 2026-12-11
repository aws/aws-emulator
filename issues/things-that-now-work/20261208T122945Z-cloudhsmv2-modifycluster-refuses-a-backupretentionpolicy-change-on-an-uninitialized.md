Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudhsmv2.cluster-duplicate-subnet-collapses-to-one-az-then-lifecycle
Issue-Shape-Id: com.amazonaws.cloudhsmv2#BaldrApiService
Issue-Key: cloudhsm-v2|ModifyCluster|CloudHsmInvalidRequestException
Issue-Commit: 4102c95dee59db8f4520e7e96d294fa84f1ccdd7

# ModifyCluster refuses a BackupRetentionPolicy change on an UNINITIALIZED cluster (CloudHsmInvalidRequestException) instead of applying it

> _Note: this issue was identified against the code base at commit `4102c95dee59db8f4520e7e96d294fa84f1ccdd7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyCluster

## Description
One root cause.

Cause 1 of 1: ModifyCluster gates every modification on the cluster being INITIALIZED or ACTIVE, so a backup-retention change on a freshly created, not-yet-claimed (UNINITIALIZED) cluster is refused outright. Failing check id: cloudhsmv2.cluster-duplicate-subnet-collapses-to-one-az-then-lifecycle.

AWS: ModifyCluster (Smithy: ModifyCluster, input ModifyClusterRequest{ClusterId required, pattern ^cluster-[2-7a-zA-Z]{11,16}$; BackupRetentionPolicy; HsmType}, output Cluster; modeled errors CloudHsmAccessDeniedException, CloudHsmInternalFailureException, CloudHsmInvalidRequestException, CloudHsmResourceNotFoundException, CloudHsmServiceException). The model documents the operation as "Modifies CloudHSM cluster" and BackupRetentionPolicy as "A policy that defines how the service retains backups" — it states no lifecycle-state precondition for a retention-policy change. Recorded behavior: a cluster created by CreateCluster and polled to State=UNINITIALIZED (no HSMs, BackupPolicy DEFAULT) accepts ModifyCluster(ClusterId=<id>, BackupRetentionPolicy={Type:"DAYS",Value:"200"}) with HTTP 200, returns Cluster.BackupRetentionPolicy = {Type:"DAYS",Value:"200"}, and the change persists into a later DescribeClusters(Filters={clusterIds:[<id>]}). The retention window needs no HSM and no cluster certificate, so an unclaimed cluster is modifiable in this respect.

Emulator: the call is refused with HTTP 400 CloudHsmInvalidRequestException and the message "Cluster <clusterId> is in state <state> and cannot be modified." — in the replay, "Cluster cluster-UCxsl6nLeJo is in state UNINITIALIZED and cannot be modified." (fixed text: "Cluster " … " is in state " … " and cannot be modified."; the variable parts are the ClusterId from the request and the state held in the store — the particular id and the word UNINITIALIZED are this run's values, and the refusal itself is the defect, not its wording). No change is written and DescribeClusters keeps reporting the default retention window.

Why: a client that creates a cluster and immediately sets its backup retention window — the normal order, since retention is configured before HSMs are added — gets a hard 400 against the emulator where AWS returns 200 and persists the policy. Provisioning code (including CloudFormation/IaC wrappers that set retention right after create) aborts, and any test that asserts the post-create retention window reads the default instead of the requested value. The failure also truncates the rest of the cluster lifecycle (delete, deleted-cluster not-found) so those paths go unexercised.

Fix: the cluster-state gate in this operation's precondition check — ModifyCluster's handler consults Cluster::is_modifiable(), whose allow-list omits UNINITIALIZED. A backup-retention-policy modification must be admitted for a cluster awaiting its claim (UNINITIALIZED) as well as for INITIALIZED/ACTIVE, with the modification written to state and echoed in the ModifyCluster response and in subsequent DescribeClusters. Any remaining state gate belongs to the modification that actually needs key material (an HsmType migration), not to the operation as a whole.

Traces: cloudhsmv2.cluster-duplicate-subnet-collapses-to-one-az-then-lifecycle (errored at the ModifyCluster call; earlier assertions in the same check — duplicate-subnet collapse to one AZ, UNINITIALIZED read-back, tag round-trip — passed). Code citations: services/service-com-amazonaws-cloudhsmv2-baldrapiservice/src/ops/modify_cluster.rs lines 192-202 (the is_modifiable gate and refusal) and services/service-com-amazonaws-cloudhsmv2-baldrapiservice/src/state.rs lines 185-195 (MODIFIABLE_CLUSTER_STATES = [INITIALIZED, ACTIVE]), 423-429 (is_modifiable), 630-638 (cluster_not_modifiable_text). Related but distinct, and not this cause: open issue 20261121T203054Z-cloudformation-cloudhsmv2-deleted-cloudhsm-cluster-disappears-from-describeclusters-instead-of.md (DELETED tombstone).

## Evidence
Expected (AWS, recorded): ModifyCluster(ClusterId=cluster-XXXXXXXXXXX, BackupRetentionPolicy={Type:"DAYS",Value:"200"}) on a cluster in State=UNINITIALIZED -> HTTP 200, response Cluster.BackupRetentionPolicy == {"Type":"DAYS","Value":"200"}, and DescribeClusters(Filters={clusterIds:[cluster-XXXXXXXXXXX]})[0].BackupRetentionPolicy == {"Type":"DAYS","Value":"200"}.

Actual (emulator): HTTP 400, Error.Code=CloudHsmInvalidRequestException, Error.Message="Cluster cluster-UCxsl6nLeJo is in state UNINITIALIZED and cannot be modified." (botocore.errorfactory.CloudHsmInvalidRequestException raised from client.py _make_api_call while calling ModifyCluster). Nothing is persisted; the check aborts before the delete/not-found assertions.

Message anatomy of the emulator's refusal: fixed text "Cluster ", " is in state ", " and cannot be modified."; variable parts = the ClusterId from the request and the cluster's stored State. The whole refusal is wrong for this state, so no wording change suffices.

## Steps to Reproduce
1. Boot the emulator and point boto3 cloudhsmv2 at it.
2. chv2.create_cluster(HsmType="hsm2m.medium", Mode="FIPS", SubnetIds=[subnet_a, subnet_a], TagList=[{"Key":"sim2real","Value":"cluster-duplicate-subnet-collapses-to-one-az-then-lifecycle"}]) and record Cluster.ClusterId.
3. Poll chv2.describe_clusters(Filters={"clusterIds":[cluster_id]}) until State == "UNINITIALIZED".
4. Call chv2.modify_cluster(ClusterId=cluster_id, BackupRetentionPolicy={"Type":"DAYS","Value":"200"}).
   Observed: HTTP 400 CloudHsmInvalidRequestException "Cluster <cluster_id> is in state UNINITIALIZED and cannot be modified."
   Expected: HTTP 200 with Cluster.BackupRetentionPolicy == {"Type":"DAYS","Value":"200"}.
5. Re-read chv2.describe_clusters(Filters={"clusterIds":[cluster_id]})[0]["BackupRetentionPolicy"]; expected {"Type":"DAYS","Value":"200"}.
Equivalently: replay check cloudhsmv2.cluster-duplicate-subnet-collapses-to-one-az-then-lifecycle.
