Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds.deploy-cfn-rds-group-resource-types-provision-and-deprovision
Issue-Key: cloudformation__rds.deploy-cfn-rds-group-resource-types-provision-and-deprovision|run#46|AssertionError|assert endpoint_label == names["global_cluster"], (
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19
Issue-Commit: b28c1fa036febfd47dd812d065b671005cbb699b

# RDS GlobalCluster.Endpoint is again a bare IP (127.0.0.1) instead of a writer endpoint whose leading DNS label is the global cluster identifier

> _Note: this issue was identified against the code base at commit `b28c1fa036febfd47dd812d065b671005cbb699b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeGlobalClusters

## Description
Regression of the resolved issue 20261129T054559Z-cloudformation-rds-rds-global-cluster-endpoint-is-minted-as-a.md (status: fixed), which carried this exact check id and Issue-Key; its fix does not hold at the current commit — the endpoint is a bare IP once more. The resolved issue 20261211T091615Z-rds-globalcluster-envelopes-publish-a-global-rds-localhost.md records an intermediate state of the same value (a `<id>.global-<token>.global.rds.localhost` host), so the derivation has regressed past that too. A resolved issue does not cover a failing check, so this is filed net-new.

Cause 1 of 1: the Endpoint RDS publishes for an Aurora global cluster is not a DNS name derived from the cluster's identifier.

AWS: Smithy (com.amazonaws.rds#AmazonRDSv19) models GlobalCluster.Endpoint as a String documented "The writer endpoint for the new global database cluster. This endpoint always points to the writer DB instance in the current primary cluster." The model states no pattern, so the shape of the name is recorded behavior only: AWS mints a DNS hostname whose FIRST label is the GlobalClusterIdentifier taken from the request, followed by a generated per-cluster token and the service's global endpoint suffix (recorded form `<global-cluster-identifier>.global-<resource-token>.global.rds.amazonaws.com`). The requirement is the derivation — leading label == the identifier supplied in the request — and that the host be one the emulator actually answers on; the generated token, the concrete domain, and any one run's host/port are environment-specific and are NOT requirements. The same value is republished on the read path under DescribeGlobalClustersResult.GlobalClusters[].Endpoint (and the member writer endpoint), and in the Create/Modify/Delete envelopes.

Emulator: for a global cluster provisioned by a CloudFormation stack (AWS::RDS::GlobalCluster with an explicit GlobalClusterIdentifier), DescribeGlobalClusters returns 200 with Endpoint set to the literal address `127.0.0.1` — a bare IPv4 address with no identifier-derived label at all (its leading label is `127`). No status or error code diverges; the divergence is the success-path value.

Why: a client that takes the writer endpoint out of the API and builds a connection string, or failover/routing tooling that matches endpoints back to the cluster that owns them, cannot tell one global cluster's endpoint from another's — every global cluster appears to live at the same address — and anything that parses or validates the endpoint as a hostname in the service's endpoint domain rejects it.

Fix: the RDS global-cluster endpoint minting in the service's global-cluster state / the GlobalCluster serializer shared by CreateGlobalCluster, DescribeGlobalClusters, ModifyGlobalCluster and DeleteGlobalCluster — the host must be built from the request's identifier plus the endpoint domain the emulator is reached on, not a hard-coded loopback literal.

Traces: cloudformation__rds.deploy-cfn-rds-group-resource-types-provision-and-deprovision.

## Evidence
Failing check cloudformation__rds.deploy-cfn-rds-group-resource-types-provision-and-deprovision (verdict: mismatch), at check_cloudformation__rds_deploy_cfn_rds_group_resource_types_provision_and_deprovision.py line 297:

  assert endpoint_label == names["global_cluster"], (
  AssertionError: RDS minted global cluster endpoint '127.0.0.1' whose leading label '127' does not match the identifier 'sim2real-cfnrds-gc-<suffix>'

The check reads `gc = rds.describe_global_clusters(GlobalClusterIdentifier=<id>)["GlobalClusters"][0]` after the stack reaches CREATE_COMPLETE and takes `gc["Endpoint"].split(".", 1)[0]`.

Expected: Endpoint is a hostname whose first label is the GlobalClusterIdentifier from the stack (recorded form `<identifier>.global-<token>.global.rds.amazonaws.com`); the identifier is a value from the request, the token and domain are per-environment.
Actual: Endpoint == `127.0.0.1`, first label `127`.

Everything else the check asserts about the global cluster passes (identifier matches the stack Ref, DeletionProtection False, Engine aurora-mysql, empty GlobalClusterMembers), so the defect is isolated to the endpoint derivation.

## Steps to Reproduce
1. CreateStack with the RDS group resource-types template (DB parameter group, DB cluster parameter group, option group and an AWS::RDS::GlobalCluster with an explicit GlobalClusterIdentifier, Engine aurora-mysql) and wait for CREATE_COMPLETE.
2. Call rds:DescribeGlobalClusters(GlobalClusterIdentifier=<the stack's identifier>).
3. Split GlobalClusters[0].Endpoint on '.': the first label must equal the GlobalClusterIdentifier and the host must be one the emulator serves. The emulator returns the bare address '127.0.0.1'.
4. Equivalent re-replay: run the behavioral check cloudformation__rds.deploy-cfn-rds-group-resource-types-provision-and-deprovision.
