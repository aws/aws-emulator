Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pcs.cluster-delete-with-a-queue-refused-and-replayed-client-tokens-have-no-second-effect pcs.list-queues-pages-agree-with-get-queue-and-delete-replays pcs.create-cluster-same-token-replay-of-active-cluster-rejected pcs.create-compute-node-group-token-replay-rejected-and-list-pages-hold-each-group-once pcs.delete-compute-node-group-immediate-replay-empty-then-not-found pcs.update-cluster-client-token-retry-while-updating-conflict-rejected pcs.create-cluster-tag-map-over-fifty-entries-rejected pcs.list-compute-node-groups-max-results-out-of-range-rejected
Issue-Shape-Id: com.amazonaws.pcs#AWSParallelComputingService
Issue-Key: pcs|CreateQueue|ValidationException
Issue-Key: pcs.create-cluster-same-token-replay-of-active-cluster-rejected|_refusal#16|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: pcs.create-compute-node-group-token-replay-rejected-and-list-pages-hold-each-group-once|_refusal#6|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: pcs.delete-compute-node-group-immediate-replay-empty-then-not-found|run#29|AssertionError|raise AssertionError(f"a delete of the gone node group with {label} succeeded: {resp!r}")
Issue-Key: pcs.update-cluster-client-token-retry-while-updating-conflict-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: pcs.create-cluster-tag-map-over-fifty-entries-rejected|run#8|AssertionError|assert got == ("ValidationException", "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal
Issue-Key: pcs.list-compute-node-groups-max-results-out-of-range-rejected|run#13|AssertionError|assert got == ("ValidationException", "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or e
Issue-Commit: 0d02d1c2cdf633b6ee5741c448a9885279123feb

# PCS: CreateQueue rejects a queue with no node-group configurations, duplicate-name CreateCluster/CreateComputeNodeGroup are accepted instead of ConflictException, DeleteComputeNodeGroup succeeds on a gone group, UpdateCluster allows a concurrent update, and ValidationException messages interpolate the offending value

> _Note: this issue was identified against the code base at commit `0d02d1c2cdf633b6ee5741c448a9885279123feb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateQueue

## Description
Six distinct root causes in the AWS PCS emulator, all grounded in failing behavioral checks. They share one service and are bundled here; a fixer must close all six.

--- Cause 1 of 6: CreateQueue refuses a request that omits computeNodeGroupConfigurations ---
AWS: Smithy (com.amazonaws.pcs) CreateQueue input member `computeNodeGroupConfigurations` targets `ComputeNodeGroupConfigurationList` and is NOT `@required`; the list shape carries no `@length` constraint. AWS therefore accepts CreateQueue with only `clusterIdentifier` + `queueName` (plus optional clientToken/tags) and returns 200 with a queue that reaches ACTIVE holding no compute node group configurations. The recordings confirm this: both checks create a queue with no computeNodeGroupConfigurations and then poll it to ACTIVE.
Emulator: returns HTTP 400 `ValidationException` with message `1 validation error(s) detected: Value at 'computeNodeGroupConfigurations' failed to satisfy constraint: Member must have length greater than or equal to 1`. It invents a min-length-1 constraint the model does not state, and the fixed text of its envelope is wrong too — AWS writes `1 validation error detected: ` (singular, no `(s)`), as the other PCS validation messages in this suite show.
Why: a client cannot create a queue before it has any node group — the documented and modelled way to stand a queue up first and associate node groups later via UpdateQueue. Every queue-centric workflow is blocked at the first call, so two whole checks abort before reaching their real assertions.
Fix: CreateQueue's input validation — drop the fabricated min-length on `computeNodeGroupConfigurations` and default it to an empty list; and correct the shared validation-envelope text to `1 validation error detected: `.
Traces: pcs.cluster-delete-with-a-queue-refused-and-replayed-client-tokens-have-no-second-effect, pcs.list-queues-pages-agree-with-get-queue-and-delete-replays.

--- Cause 2 of 6: CreateCluster accepts a second cluster with an already-used name ---
AWS: Smithy models `ConflictException` (httpError 409) on CreateCluster, documented as "Your request has conflicting operations" with the explicit example "A cluster with the same name already exists." Replaying CreateCluster for a name already held by an ACTIVE cluster is refused with `ConflictException` and message `A cluster with the name you specified already exists.` (fixed text; no variable part). The first cluster is left byte-for-byte unchanged and only one cluster carries the name.
Emulator: returns HTTP 200 and creates a SECOND cluster with a fresh `pcs_<id>` id, ARN and ACTIVE status under the same `clusterName` — even when the replay carries the identical `clientToken` as the accepted first call. Cluster-name uniqueness is not enforced at all.
Why: a retried create silently doubles the caller's clusters and its bill; the caller believes it owns one cluster, and any later lookup by name is ambiguous.
Fix: CreateCluster's handler/state — reject a create whose `clusterName` is already held in the account+region with ConflictException(409).
Traces: pcs.create-cluster-same-token-replay-of-active-cluster-rejected.

--- Cause 3 of 6: CreateComputeNodeGroup accepts a second group with an already-used name in the same cluster ---
AWS: Smithy models `ConflictException` (httpError 409) on CreateComputeNodeGroup. A create whose `computeNodeGroupName` already exists in the target cluster is refused with `ConflictException` and message `A compute node group with the name you specified already exists in the provided cluster.` (fixed text; no variable part).
Emulator: returns HTTP 200 and creates a second ACTIVE compute node group with a new `pcs_<id>` id under the same name in the same cluster, again even when the request repeats the first call's `clientToken`.
Why: a retry duplicates node groups inside one cluster, so ListComputeNodeGroups holds the same name twice and the caller's capacity and cost double behind one logical group.
Fix: CreateComputeNodeGroup's handler/state — enforce name uniqueness within the cluster and refuse with ConflictException(409).
Traces: pcs.create-compute-node-group-token-replay-rejected-and-list-pages-hold-each-group-once.

--- Cause 4 of 6: DeleteComputeNodeGroup answers 200 for a node group that is already gone ---
AWS: Smithy models `ResourceNotFoundException` (httpError 404) on DeleteComputeNodeGroup. While the group exists, an immediate same-token replay returns the empty 200 body (the emulator gets this right). Once the group has actually disappeared — GetComputeNodeGroup is not-found and ListComputeNodeGroups no longer holds it — a further DeleteComputeNodeGroup is refused with `ResourceNotFoundException` and message `AWS PCS couldn't find the compute node group you specified.` (fixed text; no variable part), both for the token that performed the delete and for a fresh token.
Emulator: returns HTTP 200 with an empty body `{}` for the delete of the gone node group replayed with the original token. The identifier is never resolved against state (or a client-token result is cached past the resource's lifetime).
Why: a client that uses the delete call as its existence probe, or that drives teardown until it sees not-found, never terminates and cannot distinguish "deleted now" from "was never there".
Fix: DeleteComputeNodeGroup's handler — resolve the identifier in state before replying, and bound any client-token replay window to the resource's lifetime.
Traces: pcs.delete-compute-node-group-immediate-replay-empty-then-not-found.

--- Cause 5 of 6: UpdateCluster accepts a second update while the cluster is UPDATING ---
AWS: Smithy models `ConflictException` (httpError 409) on UpdateCluster, documented with the example "A cluster isn't in ACTIVE status." The first UpdateCluster returns the cluster with `status: UPDATING`; while it is UPDATING, any further UpdateCluster — the same `clientToken` retry or a new token with a different value — is refused with `ConflictException` and message `AWS PCS can't update the cluster you specified because its status is UPDATING. It must be in ACTIVE, SUSPENDED or UPDATE_FAILED state.` Fixed text apart from the status name, which is taken from the cluster's state.
Emulator: returns HTTP 200 with the cluster already back at `status: ACTIVE` and the retry's value applied (`slurmConfiguration.scaleDownIdleTimeInSeconds` overwritten). There is no status guard on UpdateCluster: it settles the transition inline, so UPDATING is never observable to a concurrent caller and no conflict is ever raised.
Why: a client retrying a timed-out update, or two clients updating one cluster, both get 200 and the last write wins silently, where AWS would have refused the second and preserved the in-flight update.
Fix: UpdateCluster's handler/state machine — hold the cluster in UPDATING until the transition settles and refuse any update whose current status is not ACTIVE, SUSPENDED or UPDATE_FAILED with ConflictException(409).
Traces: pcs.update-cluster-client-token-retry-while-updating-conflict-rejected.

--- Cause 6 of 6: ValidationException constraint messages interpolate the offending value ---
AWS: the PCS constraint-violation message names the member and the constraint only, with NO echo of the submitted value. Recorded form: `1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must have length greater than or equal to <min>` (map/list length, e.g. `tags`, whose `RequestTagMap` is `@length min 1 max 200`) and `1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must have value greater than or equal to <min>` / `... less than or equal to <max>` (integer range, e.g. `maxResults`, whose `MaxResults` shape is `@range min 1 max 100`). Fixed text: `1 validation error detected: Value at '` ... `' failed to satisfy constraint: Member must have ...`; variable parts are the member path from the request and the limit from the model. HTTP 400, code `ValidationException`.
Emulator: splices the submitted value into the same slot — `1 validation error detected: Value '0 entries' at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1` for an empty tag map on CreateCluster, and `1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1` for ListComputeNodeGroups(maxResults=0). Status and code are right; only the message's fixed text diverges. (Note the inconsistency with Cause 1, where the same emulator writes `1 validation error(s) detected` — one shared formatter should produce AWS's wording everywhere.)
Why: clients and test suites that match PCS validation messages — and anything surfacing them to users — see text AWS never emits, so the message is not a usable contract.
Fix: the shared PCS constraint-validation message formatter — emit `Value at '<member>'` without the value for every length and range violation.
Traces: pcs.create-cluster-tag-map-over-fifty-entries-rejected, pcs.list-compute-node-groups-max-results-out-of-range-rejected.

## Evidence
Cause 1 — CreateQueue(clusterIdentifier=pcs_..., queueName='sim2real-q...', clientToken=<uuid>, tags={...}) with no computeNodeGroupConfigurations.
  expected: 200, queue created, polls to status ACTIVE.
  actual:   400 ValidationException — "1 validation error(s) detected: Value at 'computeNodeGroupConfigurations' failed to satisfy constraint: Member must have length greater than or equal to 1"

Cause 2 — CreateCluster(clientToken=<same token as the accepted first call>, clusterName=<name of an ACTIVE cluster>, ...).
  expected: 409 ConflictException — "A cluster with the name you specified already exists."; exactly one cluster holds the name.
  actual:   200 with a brand-new cluster object (new pcs_<id>, new ARN, status ACTIVE) under the same name. Harness: "expected a refusal, but the call succeeded: {'cluster': {'name': 'sim2real-idem...', 'id': 'pcs_<new>', 'status': 'ACTIVE', ...}}".

Cause 3 — CreateComputeNodeGroup(clientToken=<same token>, computeNodeGroupName=<name already in the cluster>, ...).
  expected: 409 ConflictException — "A compute node group with the name you specified already exists in the provided cluster."
  actual:   200 with a second ACTIVE group (new pcs_<id>, new ARN) under the same name. Harness: "expected a refusal, but the call succeeded: {'name': 'sim2real-ng...', 'id': 'pcs_<new>', 'status': 'ACTIVE', ...}".

Cause 4 — DeleteComputeNodeGroup(clusterIdentifier, computeNodeGroupIdentifier, clientToken=<the token that deleted it>) issued after GetComputeNodeGroup already answers not-found and the group is absent from ListComputeNodeGroups.
  expected: 404 ResourceNotFoundException — "AWS PCS couldn't find the compute node group you specified."
  actual:   200 with body {}. Harness: "a delete of the gone node group with the original token succeeded: {}".

Cause 5 — UpdateCluster(clientToken=<same token as the in-flight update>, slurmConfiguration={'scaleDownIdleTimeInSeconds': 1200}) issued while the first update's response reported status UPDATING.
  expected: 409 ConflictException — "AWS PCS can't update the cluster you specified because its status is UPDATING. It must be in ACTIVE, SUSPENDED or UPDATE_FAILED state."
  actual:   200 with the cluster at status 'ACTIVE' and the retry's value applied (slurmConfiguration.scaleDownIdleTimeInSeconds=1200). Harness: "expected a refusal, but the call succeeded: {... 'status': 'ACTIVE', 'slurmConfiguration': {'scaleDownIdleTimeInSeconds': 1200, ...}}".

Cause 6 — CreateCluster(tags={}):
  expected: 400 ValidationException — "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual:   400 ValidationException — "1 validation error detected: Value '0 entries' at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1"
       ListComputeNodeGroups(maxResults=0):
  expected: 400 ValidationException — "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"
  actual:   400 ValidationException — "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"

## Steps to Reproduce
Run the behavioral suite against the emulator and replay the pcs checks listed in trace_ids. Minimal manual reproductions (any region/account; a VPC subnet + security group from ctx.network(), an /aws-pcs/ instance profile and a launch template where the check uses them):

1. Cause 1: create a SMALL SLURM cluster, wait for ACTIVE, then `aws pcs create-queue --cluster-identifier pcs_<id> --queue-name myqueue` with NO --compute-node-group-configurations. Emulator answers 400 ValidationException; AWS answers 200 and the queue reaches ACTIVE.
2. Cause 2: `aws pcs create-cluster --cluster-name dupname ... --client-token T`, wait ACTIVE, then re-issue the identical call with the same --client-token T. Emulator returns a second cluster; AWS returns 409 ConflictException.
3. Cause 3: create a compute node group named dupng with --client-token T in a cluster, wait ACTIVE, then re-issue the identical call with the same token. Emulator returns a second group; AWS returns 409 ConflictException.
4. Cause 4: delete an ACTIVE compute node group with --client-token T; poll get-compute-node-group until it is not-found; then re-issue delete-compute-node-group with --client-token T. Emulator returns 200 {}; AWS returns 404 ResourceNotFoundException.
5. Cause 5: `aws pcs update-cluster --cluster-identifier pcs_<id> --slurm-configuration scaleDownIdleTimeInSeconds=1200 --client-token T` (response reports UPDATING), then immediately re-issue it with the same token. Emulator returns 200/ACTIVE; AWS returns 409 ConflictException.
6. Cause 6: `aws pcs create-cluster ... --tags {}` and `aws pcs list-compute-node-groups --cluster-identifier pcs_<id> --max-results 0`; compare the ValidationException messages with the AWS text above.
