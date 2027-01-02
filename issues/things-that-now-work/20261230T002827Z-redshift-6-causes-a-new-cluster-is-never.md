Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.pause-creating-cluster-fails redshift.identity-center-auth-token-ttl redshift.register-namespace-invalid-state-rejected redshift.namespace-register-wrong-state-blocked redshift.namespace-invalid-state-and-namespace-errors redshift.namespace-register-deregister-lifecycle redshift.e2e-namespace-registration-cluster-visibility-flow redshift.cluster-concurrent-modify-state-conflict-blocked redshift.ra3-classic-resize-completes-and-refuses-cancel redshift.integration-concurrent-conflict-operation-blocked redshift.concurrency-integration-conflict-operation
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift.pause-creating-cluster-fails|run#5|AssertionError|assert _cluster_status(rs, cluster_id) == "creating", (
Issue-Key: redshift.identity-center-auth-token-ttl|run#9|AssertionError|assert status != "available", f"cluster unexpectedly already available: {status}"
Issue-Key: redshift.register-namespace-invalid-state-rejected|run#12|AssertionError|assert status_now != "available", f"cluster unexpectedly already available: {status_now}"
Issue-Key: redshift.namespace-register-wrong-state-blocked|_register_while_creating#6|AssertionError|raise AssertionError(
Issue-Key: redshift.namespace-invalid-state-and-namespace-errors|_register_while_initializing#10|AssertionError|raise AssertionError(
Issue-Key: redshift.namespace-register-deregister-lifecycle|_confirm_transient_modification#7|AssertionError|assert status != "available", (
Issue-Key: redshift.e2e-namespace-registration-cluster-visibility-flow|_deregister_while_register_applies#6|AssertionError|raise AssertionError(
Issue-Key: redshift.cluster-concurrent-modify-state-conflict-blocked|run#15|AssertionError|assert code == "InvalidClusterState", f"expected InvalidClusterState, got {code!r}"
Issue-Key: redshift.ra3-classic-resize-completes-and-refuses-cancel|run#20|AssertionError|assert code == "UnsupportedOperation", f"CancelResize on an RA3 classic resize gave {code!r}: {message!r}"
Issue-Key: redshift.integration-concurrent-conflict-operation-blocked|_error#39|AssertionError|raise AssertionError(f"expected the call to be rejected, but it SUCCEEDED and returned {result!r}")
Issue-Key: redshift|DescribeIntegrations|IntegrationNotFoundFault
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 441cb91ec7a9446989755e29c04c9a79a9c37f91

# redshift: 6 causes — a new cluster is never 'creating', Register/DeregisterNamespace never leave 'available', and ModifyClusterDbRevision/CancelResize/DeleteIntegration/DescribeIntegrations answer the wrong thing

> _Note: this issue was identified against the code base at commit `441cb91ec7a9446989755e29c04c9a79a9c37f91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
REOPENS 20261219T212542Z-redshift-7-net-new-causes-a-new-cluster.md: its fix left the call refused. Three of the six causes below (ModifyClusterDbRevision, CancelResize, DescribeIntegrations) still answer a refusal — a wrong error code / a 404 — on exactly the checks that issue's Issue-Trace-Ids and Issue-Keys name, and the three state-machine causes it also claimed are still observable on the same checks. Causes 1 and 2 additionally overlap the fixed issues 20261226T145018Z-redshift-createcluster-makes-a-new-cluster-available-synchronously.md and 20261227T134308Z-redshift-a-cluster-minted-by-createcluster-is-never.md. A fixer must close ALL SIX causes before submitting.

Cause 1 of 6: CreateCluster leaves a brand-new cluster immediately 'available' — there is no observable 'creating' transition, so every guard that only fires while a cluster is provisioning is unreachable. Failing checks: redshift.pause-creating-cluster-fails, redshift.identity-center-auth-token-ttl, redshift.register-namespace-invalid-state-rejected, redshift.namespace-register-wrong-state-blocked, redshift.namespace-invalid-state-and-namespace-errors.
AWS: Smithy: Cluster$ClusterStatus is "The current state of the cluster" and enumerates 'creating' among its values; InvalidClusterStateFault is a client error, HTTP 400, awsQueryError code 'InvalidClusterState', documented "The specified cluster is not in the available state." A DescribeClusters issued immediately after CreateCluster reports 'creating'; the cluster becomes 'available' only after provisioning settles.
Emulator: the DescribeClusters call made on the very next request after CreateCluster already reports ClusterStatus 'available'. Three of the five checks retried the create/read cycle three times and read 'available' every round ('statuses read: [available, available, available]').
Why: the whole provisioning window is unobservable. A client cannot reach any refusal conditioned on a still-provisioning cluster (PauseCluster, RegisterNamespace, EnableLogging), a waiter never observes a transition, and the emulator is overly permissive: calls AWS refuses during provisioning are accepted here.
Fix: the cluster lifecycle state behind the CreateCluster handler in the redshift service crate — a new cluster must enter 'creating' and reach 'available' only after a settling step, so DescribeClusters publishes the transition and the other handlers' state guards have a state to fire on.
Traces: redshift.pause-creating-cluster-fails ("expected newly created cluster <ClusterIdentifier> to be 'creating'"), redshift.identity-center-auth-token-ttl and redshift.register-namespace-invalid-state-rejected ("cluster unexpectedly already available: available"), redshift.namespace-register-wrong-state-blocked and redshift.namespace-invalid-state-and-namespace-errors ("every new cluster read 'available' right after the register call").

Cause 2 of 6: RegisterNamespace and DeregisterNamespace are applied in-line and never take the cluster out of 'available', so a second namespace call issued while the first applies is accepted instead of refused. Failing checks: redshift.namespace-register-deregister-lifecycle, redshift.e2e-namespace-registration-cluster-visibility-flow.
AWS: Smithy: RegisterNamespace returns only Status, of enum NamespaceRegistrationStatus whose values are 'Registering'/'Deregistering' — the accepted call reports work still in flight — and models ClusterNotFoundFault (404), InvalidClusterStateFault (400, code 'InvalidClusterState', "The specified cluster is not in the available state.") and InvalidNamespaceFault (400). A namespace call issued while the cluster is applying the previous one is refused 400 InvalidClusterState; AWS words this class either "There is an operation running on the Cluster. Please try again at a later time." (wholly fixed text) or "Cluster {ClusterIdentifier} is not in available state." (fixed text whose only variable part is the request's cluster identifier).
Emulator: DescribeClusters polled repeatedly within 5 s of an accepted RegisterNamespace/DeregisterNamespace reports 'available' the whole time, and a second namespace call in that window is accepted (recorded per-round pairs: [('available', None), ('available', None), ('available', None)]).
Why: a client polling DescribeClusters to learn when the registration landed never sees a transition and concludes nothing happened; two concurrent namespace mutations AWS serialises by refusing the second both proceed here, so the conflict path a client's retry logic is written against cannot be reproduced.
Fix: the RegisterNamespace/DeregisterNamespace handlers and the cluster state they mutate — the cluster must be driven through a transient non-'available' status for the duration, and the cluster-mutating handlers' state guards must refuse in that window with InvalidClusterStateFault and AWS's wording.
Traces: redshift.namespace-register-deregister-lifecycle ("expected DescribeClusters to observe the cluster leave 'available' within 5s of the call, but it stayed 'available' the whole time"), redshift.e2e-namespace-registration-cluster-visibility-flow ("RegisterNamespace never left the cluster 'modifying' long enough for a second namespace call to be refused").

Cause 3 of 6: ModifyClusterDbRevision against a cluster busy with another modification is refused with the wrong error class — the busy-state gate does not run before the revision-target comparison. Failing check: redshift.cluster-concurrent-modify-state-conflict-blocked.
AWS: Smithy: ModifyClusterDbRevision models ClusterNotFoundFault (404, code 'ClusterNotFound'), ClusterOnLatestRevisionFault (400, code 'ClusterOnLatestRevision', "Cluster is already on the latest database revision."), InvalidClusterStateFault (400, code 'InvalidClusterState', "The specified cluster is not in the available state.") and UnsupportedOperationFault (400). The cluster-state check precedes target-specific validation: while a ModifyCluster resize applies, the cluster is not available, so the call is refused 400 InvalidClusterState whatever RevisionTarget names, with the message "Cannot modify the cluster-db-revision right now because another operation is running. Check the cluster's status and retry when the cluster is available." — wholly fixed text, no variable part.
Emulator: with a single-node→2-node ModifyCluster resize in flight (the emulator's own ModifyCluster response reported a non-'available' ClusterStatus, so it knows the cluster is busy), ModifyClusterDbRevision is refused with code 'ClusterOnLatestRevision': the revision target was evaluated first and the cluster's state never consulted.
Why: a client distinguishes "retry later, the cluster is busy" (InvalidClusterState) from "nothing to do, already current" (ClusterOnLatestRevision). The latter during a resize makes a retry loop abandon a call AWS says to retry and makes a genuinely pending revision upgrade look already applied.
Fix: the ModifyClusterDbRevision handler's validation order — evaluate the cluster-busy guard (InvalidClusterStateFault with the sentence above) before comparing RevisionTarget to the current revision.
Traces: redshift.cluster-concurrent-modify-state-conflict-blocked ("expected InvalidClusterState, got 'ClusterOnLatestRevision'").

Cause 4 of 6: CancelResize against an in-progress asynchronous classic resize answers 404 ResizeNotFound with an emulator-authored sentence instead of 400 UnsupportedOperation, even though DescribeResize reports that very resize. Failing check: redshift.ra3-classic-resize-completes-and-refuses-cancel.
AWS: Smithy: CancelResize models ClusterNotFoundFault (404), InvalidClusterStateFault (400), ResizeNotFoundFault (404, code 'ResizeNotFound', "A resize operation for the specified cluster is not found.") and UnsupportedOperationFault (400, code 'UnsupportedOperation', "The requested operation isn't supported."). An async classic resize is not cancellable, so AWS refuses 400 UnsupportedOperation with "You cannot cancel resize request for Async Classic resize." — wholly fixed text, no variable part. ResizeNotFound is reserved for a cluster with no resize at all.
Emulator: for a cluster whose Classic=true resize is in flight and which DescribeResize correctly reports (ResizeType 'ClassicResize', the requested TargetNodeType/TargetNumberOfNodes/TargetClusterType), CancelResize answers code 'ResizeNotFound' with "No Resize found for Cluster <ClusterIdentifier>" — the sentence "No Resize found for Cluster " is the emulator's own wording and <ClusterIdentifier> is the request's value.
Why: the two refusals mean opposite things. 404 ResizeNotFound tells a client there is no resize to cancel, so a "cancel, else wait" loop concludes the resize finished and stops tracking it, where AWS's 400 UnsupportedOperation says the resize is running and simply cannot be cancelled. The path also contradicts DescribeResize in the same emulator, which does find the resize.
Fix: the CancelResize handler must look the in-flight resize up in the same state DescribeResize reads and refuse a classic/async resize with UnsupportedOperationFault and AWS's sentence, reserving ResizeNotFoundFault for a cluster with no resize.
Traces: redshift.ra3-classic-resize-completes-and-refuses-cancel ("CancelResize on an RA3 classic resize gave 'ResizeNotFound': 'No Resize found for Cluster <id>'").

Cause 5 of 6: DeleteIntegration is accepted against a zero-ETL integration still 'creating' instead of being refused, and the integration is moved to 'deleting'. Failing check: redshift.integration-concurrent-conflict-operation-blocked.
AWS: Smithy: DeleteIntegration models IntegrationConflictOperationFault (client error, 400, awsQueryError code 'IntegrationConflictOperationFault'), IntegrationConflictStateFault (400), IntegrationNotFoundFault (404) and UnsupportedOperationFault (400); Status is ZeroETLIntegrationStatus (creating/active/modifying/failed/deleting/syncing/needs_attention). A delete raced against the integration's own still-running create is refused 400 IntegrationConflictOperationFault with "Unable to perform delete operation on the specified zero-ETL integration because its target Redshift data warehouse is not active. Wait until the data warehouse is active and try again." — wholly fixed text — and the integration is left untouched (still present, not 'deleting').
Emulator: with CreateIntegration having just returned Status 'creating', DeleteIntegration answers HTTP 200 with the Integration body and Status 'deleting'. No refusal is produced and the effect lands.
Why: a client whose code handles IntegrationConflictOperationFault (back off until the integration settles) never exercises that path, and a create still in flight is torn down underneath itself, which on AWS cannot happen.
Fix: the DeleteIntegration handler must gate on the stored ZeroETLIntegrationStatus and refuse with IntegrationConflictOperationFault and AWS's sentence while the integration is not in a terminal/non-busy status, leaving the record unchanged.
Traces: redshift.integration-concurrent-conflict-operation-blocked ("expected the call to be rejected, but it SUCCEEDED and returned {... 'Status': 'deleting' ...}").

Cause 6 of 6: DescribeIntegrations answers 404 IntegrationNotFoundFault for an integration the emulator itself minted in the same run, so an integration is not describable across its lifecycle. Failing check: redshift.concurrency-integration-conflict-operation.
AWS: Smithy: DescribeIntegrations models IntegrationNotFoundFault (client error, HTTP 404, awsQueryError code 'IntegrationNotFoundFault') and UnsupportedOperationFault, and is paginated over Integrations with an optional IntegrationArn filter. An integration whose ARN CreateIntegration returned is describable from that moment, including while 'creating' and while 'deleting' (both ZeroETLIntegrationStatus values); the record stops resolving only once deletion finishes.
Emulator: a run that creates an integration, races ModifyIntegration against DeleteIntegration and then reads it back dies on an unhandled 404 — "An error occurred (IntegrationNotFoundFault) when calling the DescribeIntegrations operation: The requested integration doesn't exist." The two load-bearing DescribeIntegrations reads in that check that do not tolerate not-found are the post-create poll for Status 'active' and the post-race read-back of Description, so the emulator either never makes a freshly created integration describable or drops the record the instant a delete is accepted instead of publishing Status 'deleting' (recorded behavior only: the replay shows the refusal, not which of the two reads produced it — a fix must make BOTH resolve).
Why: a client drives a zero-ETL integration by polling DescribeIntegrations for Status. If the record does not resolve while creating, nothing can wait for 'active'; if it vanishes on delete instead of reporting 'deleting', nothing can confirm the teardown, and ordinary code crashes on a 404 where AWS returns 200.
Fix: the integration state in the redshift service crate must keep the record addressable by IntegrationArn from CreateIntegration until deletion completes, and DescribeIntegrations must project its current status rather than refusing.
Traces: redshift.concurrency-integration-conflict-operation (error: botocore.errorfactory.IntegrationNotFoundFault on DescribeIntegrations).

## Evidence
Cause 1 — a new cluster is never 'creating' (5 checks):
  redshift.pause-creating-cluster-fails: AssertionError "expected newly created cluster sim2real-behav-rs-pause-bad-<suffix> to be 'creating'" (the identifier is this run's value).
  redshift.identity-center-auth-token-ttl: AssertionError "cluster unexpectedly already available: available".
  redshift.register-namespace-invalid-state-rejected: AssertionError "cluster unexpectedly already available: available".
  redshift.namespace-register-wrong-state-blocked: AssertionError "every new cluster read 'available' right after the register call, so none was still creating when it landed; statuses read: ['available', 'available', 'available']" (three independent clusters).
  redshift.namespace-invalid-state-and-namespace-errors: AssertionError "every new cluster read 'available' right after the register call, so none was still initializing when it landed; statuses read: ['available', 'available', 'available']".
    expected: the first DescribeClusters after CreateCluster reports a non-'available' status ('creating'); actual: 'available' on the first read, every time.

Cause 2 — namespace registration never moves cluster state (2 checks):
  redshift.namespace-register-deregister-lifecycle: AssertionError "DeregisterNamespace (nothing registered yet): expected DescribeClusters to observe the cluster leave 'available' within 5s of the call, but it stayed 'available' the whole time -- indistinguishable from a no-op that never reached AWS".
  redshift.e2e-namespace-registration-cluster-visibility-flow: AssertionError "RegisterNamespace never left the cluster 'modifying' long enough for a second namespace call to be refused; (status read, deregister answer) per round: [('available', None), ('available', None), ('available', None)]".
    expected: 400 InvalidClusterState for the second namespace call, message "There is an operation running on the Cluster. Please try again at a later time." or "Cluster {ClusterIdentifier} is not in available state." (identifier from the request); actual: accepted, no busy state ever observed.

Cause 3 — redshift.cluster-concurrent-modify-state-conflict-blocked (mismatch): with a ModifyCluster resize in flight (that response itself reported a non-'available' ClusterStatus),
    expected: 400 'InvalidClusterState', message "Cannot modify the cluster-db-revision right now because another operation is running. Check the cluster's status and retry when the cluster is available." (all fixed text);
    actual:   AssertionError "expected InvalidClusterState, got 'ClusterOnLatestRevision'".

Cause 4 — redshift.ra3-classic-resize-completes-and-refuses-cancel (mismatch): DescribeResize already reported the in-flight resize (ResizeType 'ClassicResize', TargetNodeType ra3.large, TargetNumberOfNodes 2, TargetClusterType 'multi-node'),
    expected: 400 'UnsupportedOperation', message "You cannot cancel resize request for Async Classic resize." (all fixed text);
    actual:   AssertionError "CancelResize on an RA3 classic resize gave 'ResizeNotFound': 'No Resize found for Cluster sim2real-rs-cancel-resize-<suffix>'" — fixed part "No Resize found for Cluster " is the emulator's own wording, the identifier is the request's value.

Cause 5 — redshift.integration-concurrent-conflict-operation-blocked (mismatch): CreateIntegration returned Status 'creating'; DeleteIntegration was then issued for that IntegrationArn,
    expected: 400 'IntegrationConflictOperationFault', message "Unable to perform delete operation on the specified zero-ETL integration because its target Redshift data warehouse is not active. Wait until the data warehouse is active and try again." (all fixed text), with the integration still present and not 'deleting';
    actual:   AssertionError "expected the call to be rejected, but it SUCCEEDED and returned {'IntegrationArn': 'arn:aws:redshift:<region>:<account>:integration:<guid>', 'IntegrationName': '<name>', 'SourceArn': 'arn:aws:dynamodb:...:table/<table>', 'TargetArn': 'arn:aws:redshift-serverless:...:namespace/<guid>', 'Status': 'deleting', 'Errors': [], 'CreateTime': ..., 'Tags': []}" — HTTP 200 (ARNs, ids and timestamps are this run's values).

Cause 6 — redshift.concurrency-integration-conflict-operation (error): after CreateIntegration returned an IntegrationArn and ModifyIntegration was raced against DeleteIntegration,
    expected: 200 with the integration projected at its current status ('creating' while coming up, 'deleting' once the delete is accepted);
    actual:   botocore.errorfactory.IntegrationNotFoundFault: "An error occurred (IntegrationNotFoundFault) when calling the DescribeIntegrations operation: The requested integration doesn't exist." (HTTP 404).

## Steps to Reproduce
Cause 1:
1. Boot the emulator. CreateCluster a single-node cluster (any orderable NodeType, e.g. dc2.large/ra3.large) with a valid ClusterSubnetGroupName.
2. Immediately call DescribeClusters(ClusterIdentifier=<that id>) and read Clusters[0].ClusterStatus — it is already 'available'; AWS reports 'creating' until provisioning finishes.
3. Re-replay redshift.pause-creating-cluster-fails, redshift.identity-center-auth-token-ttl, redshift.register-namespace-invalid-state-rejected, redshift.namespace-register-wrong-state-blocked, redshift.namespace-invalid-state-and-namespace-errors.

Cause 2:
1. With an 'available' cluster, call RegisterNamespace(NamespaceIdentifier={ProvisionedIdentifier:{ClusterIdentifier:<id>}}, ConsumerIdentifiers=[<own account>]).
2. Poll DescribeClusters for 5 s: ClusterStatus stays 'available' throughout.
3. In that same window call DeregisterNamespace with the same NamespaceIdentifier — it is accepted; AWS refuses 400 InvalidClusterState. Repeat starting from DeregisterNamespace on a cluster with nothing registered.
4. Re-replay redshift.namespace-register-deregister-lifecycle and redshift.e2e-namespace-registration-cluster-visibility-flow.

Cause 3:
1. Create a single-node ra3.xlplus cluster, wait for 'available', read DescribeClusterDbRevisions for a RevisionTarget (its own CurrentDatabaseRevision is fine).
2. Start ModifyCluster(ClusterType='multi-node', NodeType='ra3.xlplus', NumberOfNodes=2) — the response's ClusterStatus is not 'available'.
3. While that applies call ModifyClusterDbRevision(ClusterIdentifier=<id>, RevisionTarget=<target>): the emulator answers 400 ClusterOnLatestRevision; expect 400 InvalidClusterState with the busy-operation sentence.
4. Re-replay redshift.cluster-concurrent-modify-state-conflict-blocked.

Cause 4:
1. Create a single-node ra3.large cluster, wait for 'available', take a manual snapshot and wait for it.
2. ResizeCluster(ClusterType='multi-node', NodeType='ra3.large', NumberOfNodes=2, Classic=true); confirm DescribeResize reports ResizeType 'ClassicResize'.
3. Call CancelResize(ClusterIdentifier=<id>): the emulator answers 404 ResizeNotFound; expect 400 UnsupportedOperation "You cannot cancel resize request for Async Classic resize.", with the resize still finishing SUCCEEDED.
4. Re-replay redshift.ra3-classic-resize-completes-and-refuses-cancel.

Causes 5 and 6:
1. Create a PITR-enabled DynamoDB table with a resource policy authorizing redshift.amazonaws.com, and a redshift-serverless namespace+workgroup with a Redshift resource policy authorizing the inbound integration.
2. CreateIntegration(SourceArn=<table arn>, TargetArn=<namespace arn>, IntegrationName=<name>); note the IntegrationArn and Status ('creating').
3. (Cause 5) While Status is 'creating', call DeleteIntegration(IntegrationArn=<arn>): it returns 200 Status 'deleting'; expect 400 IntegrationConflictOperationFault and the record left not-'deleting'.
4. (Cause 6) Call DescribeIntegrations(IntegrationArn=<arn>) right after the create and again after a DeleteIntegration is accepted: both must answer 200 with the current status; the emulator answers 404 IntegrationNotFoundFault.
5. Re-replay redshift.integration-concurrent-conflict-operation-blocked and redshift.concurrency-integration-conflict-operation.
