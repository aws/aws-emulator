Issue-Source: trace-sweep-divergence
Issue-Trace: rds-already-exists-conflict-class
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-already-exists-conflict-class rds-global-cluster-mutation-envelopes rds-identifier-validation-and-lowercasing rds-global-cluster-lifecycle
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|CreateGlobalCluster|2xx->2xx|$.CreateGlobalClusterResponse.CreateGlobalClusterResult.GlobalCluster.Endpoint
Issue-Key: rds|DescribeGlobalClusters|2xx->2xx|$.DescribeGlobalClustersResponse.DescribeGlobalClustersResult.GlobalClusters.GlobalClusterMember.Endpoint
Issue-Key: rds|ModifyGlobalCluster|2xx->2xx|$.ModifyGlobalClusterResponse.ModifyGlobalClusterResult.GlobalCluster.Endpoint
Issue-Key: rds|DeleteGlobalCluster|2xx->2xx|$.DeleteGlobalClusterResponse.DeleteGlobalClusterResult.GlobalCluster.Endpoint
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 6d3d0e4ee7a7fa1477516a9bd616c15e7fb8596b

# RDS GlobalCluster envelopes publish a .global.rds.localhost writer endpoint the emulator does not own

> _Note: this issue was identified against the code base at commit `6d3d0e4ee7a7fa1477516a9bd616c15e7fb8596b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGlobalCluster

## Description
Four net-new causes on one service (rds). Every operation that serialises an Aurora GlobalCluster envelope fills GlobalCluster.Endpoint (and the GlobalClusterMember writer endpoint on the read path) with a hostname in a private, emulator-local domain instead of a writer endpoint in the service's own endpoint domain, and the replay flags it host_not_own: the emulator announces an address other than the one it is reached on. The open issue 20261209T113110Z-rds-dbcluster-and-dbinstance-envelopes-publish-emulator-endpoints-and.md owns the same fault for the DBCluster/DBInstance envelopes (Endpoint/ReaderEndpoint/Port), and 20261108T233943Z-rds-db-cluster-envelopes-report-the-emulator-s-random.md owns the DBCluster port; neither covers the GlobalCluster envelope, which is a distinct serializer and a distinct set of clusters. The open stub issue 20261104T053605Z-rds-modifyglobalcluster-stub.md does not cover Cause 3 either: ModifyGlobalCluster now answers 200 and the only divergence is this endpoint.

Cause 1 of 4: CreateGlobalCluster returns a writer endpoint the emulator does not own.
AWS: Smithy: GlobalCluster.Endpoint (String) is documented as "The writer endpoint for the new global database cluster. This endpoint always points to the writer DB instance in the current primary cluster." The recording shows a name of the form <global-cluster-identifier>.global-<cluster-resource-token>.global.rds.amazonaws.com — i.e. the identifier, a generated global resource token, and the service's regional/global endpoint suffix. The identifier comes from the request; the token is generated per cluster and is not itself a requirement.
Emulator: emits the same leading identifier and a generated token but terminates the name in the emulator-private suffix .global.rds.localhost, flagged host_not_own by the replay.
Why: a client that takes the writer endpoint out of the CreateGlobalCluster response and connects to it is pointed at a name that is not the address the emulator serves on and not a name in the service's endpoint domain, so the global database is unreachable through the coordinates the API handed out, and any client that parses/validates the endpoint suffix rejects it.
Fix: the GlobalCluster serializer / the state that materialises GlobalCluster.Endpoint — the host part must be a name the emulator actually answers on, built from the endpoint domain the emulator is reached on rather than a hard-coded .localhost suffix.
Traces: rds-already-exists-conflict-class#task#5 (also rds-global-cluster-mutation-envelopes#task#2 and rds-identifier-validation-and-lowercasing#task#9 in the same cluster).

Cause 2 of 4: DescribeGlobalClusters reports the same unowned host on the GlobalClusterMember read path.
AWS: as Cause 1 — the describe envelope republishes the writer endpoint recorded for the global cluster.
Emulator: serialises the .global.rds.localhost name under DescribeGlobalClustersResult.GlobalClusters.GlobalClusterMember.Endpoint.
Why: as Cause 1, on the read-back path a client uses to discover the current primary's writer endpoint after a failover or switchover.
Fix: same component, reached from the DescribeGlobalClusters handler.
Traces: rds-global-cluster-lifecycle#task#2.

Cause 3 of 4: ModifyGlobalCluster returns the same unowned host in its response envelope.
AWS: as Cause 1 — the modify response carries the unchanged writer endpoint.
Emulator: emits the .global.rds.localhost name in ModifyGlobalClusterResult.GlobalCluster.Endpoint.
Why: as Cause 1, on the modify path.
Fix: same component, reached from the ModifyGlobalCluster handler.
Traces: rds-global-cluster-lifecycle#task#4 (also rds-global-cluster-lifecycle#task#5, rds-global-cluster-mutation-envelopes#task#5 and #task#7 in the same cluster).

Cause 4 of 4: DeleteGlobalCluster returns the same unowned host in its terminal envelope.
AWS: as Cause 1 — the delete response echoes the global cluster as it was, including the writer endpoint.
Emulator: emits the .global.rds.localhost name in DeleteGlobalClusterResult.GlobalCluster.Endpoint.
Why: as Cause 1, on the delete path; a client that logs or diffs the deleted resource records an endpoint in a domain AWS never serves.
Fix: same component, reached from the DeleteGlobalCluster handler.
Traces: rds-global-cluster-mutation-envelopes#task#10.

## Evidence
rds-already-exists-conflict-class#task#5 CreateGlobalCluster (200/200): $.CreateGlobalClusterResponse.CreateGlobalClusterResult.GlobalCluster.Endpoint flagged host_not_own — expected a writer endpoint under the service's own domain (recording: '<id>.global-<token>.global.rds.amazonaws.com'), got '<id>.global-<token>.global.rds.localhost'. Cluster also covers rds-global-cluster-mutation-envelopes#task#2 and rds-identifier-validation-and-lowercasing#task#9.
rds-global-cluster-lifecycle#task#2 DescribeGlobalClusters (200/200): ...GlobalClusters.GlobalClusterMember.Endpoint host_not_own, same .global.rds.localhost suffix.
rds-global-cluster-lifecycle#task#4 ModifyGlobalCluster (200/200): ...ModifyGlobalClusterResult.GlobalCluster.Endpoint host_not_own, same suffix; cluster also covers rds-global-cluster-lifecycle#task#5, rds-global-cluster-mutation-envelopes#task#5 and #task#7.
rds-global-cluster-mutation-envelopes#task#10 DeleteGlobalCluster (200/200): ...DeleteGlobalClusterResult.GlobalCluster.Endpoint host_not_own, same suffix.
In every case only the host suffix (and the per-run generated token) differs; the identifier prefix matches, so the defect is the endpoint-domain derivation, not the naming of the cluster.

## Steps to Reproduce
Replay fixtures rds-already-exists-conflict-class (task#5), rds-global-cluster-lifecycle (task#2, task#4) and rds-global-cluster-mutation-envelopes (task#10) against the emulator and compare GlobalCluster.Endpoint / GlobalClusterMember.Endpoint in the CreateGlobalCluster, DescribeGlobalClusters, ModifyGlobalCluster and DeleteGlobalCluster envelopes with the recorded responses: the emulator returns a host in a domain it does not serve (.global.rds.localhost) instead of a writer endpoint under the service's own endpoint domain.
