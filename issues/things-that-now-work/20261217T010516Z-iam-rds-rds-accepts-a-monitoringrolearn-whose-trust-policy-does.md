Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__rds.create-cluster-monitoring-role-without-monitoring-trust-rejected iam__rds.modify-cluster-monitoring-role-rejected-until-trust-names-monitoring
Issue-Key: iam__rds.create-cluster-monitoring-role-without-monitoring-trust-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: iam__rds.modify-cluster-monitoring-role-rejected-until-trust-names-monitoring|_refusal#16|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# RDS accepts a MonitoringRoleArn whose trust policy does not name monitoring.rds.amazonaws.com

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBCluster

## Description
Cause 1 of 1: the Enhanced Monitoring role handed to CreateDBCluster/ModifyDBCluster is never validated against its trust policy.
AWS: when MonitoringInterval is non-zero, RDS resolves MonitoringRoleArn and requires its trust policy to admit `monitoring.rds.amazonaws.com`; a role trusting only rds.amazonaws.com is refused synchronously with HTTP 400 and an `InvalidParameterValue`-class error whose message names the role and the missing monitoring trust (fixed text per that error class; the role ARN comes from the request). The cluster is not created, and on modify its monitoring configuration is left as it was. Smithy (rds): CreateDBCluster/ModifyDBCluster model InvalidParameterValueFault but no monitoring-role-specific error — recorded behavior only for the wording.
Emulator: both calls are served. CreateDBCluster answers HTTP 200 with the new DBCluster (`'Status': 'creating'`) and ModifyDBCluster answers HTTP 200 with the cluster (`'Status': 'available'`), with the untrusting role accepted in both cases.
Why: a client gets a cluster whose Enhanced Monitoring can never publish — the role RDS would assume does not trust it — and the configuration error AWS reports at the API call surfaces only as missing metrics.
Fix: the request validation of the rds CreateDBCluster and ModifyDBCluster handlers (resolve MonitoringRoleArn in IAM and check its trust policy whenever MonitoringInterval is set).
Traces: iam__rds.create-cluster-monitoring-role-without-monitoring-trust-rejected, iam__rds.modify-cluster-monitoring-role-rejected-until-trust-names-monitoring.

## Evidence
Expected (AWS): an HTTP 400 refusal naming the monitoring role and its missing monitoring.rds.amazonaws.com trust, with no cluster created / no monitoring change applied.
Actual (emulator): `AssertionError: expected a refusal, but the call succeeded: {'DBCluster': {'DBClusterIdentifier': '<cluster>', 'Status': 'creating', 'Engine': 'aurora-postgresql', ...}}` for create, and the same with `'Status': 'available'` for modify, both at HTTP 200. Cluster identifiers, endpoints, ports and timestamps are this run's values only.

## Steps to Reproduce
1. Create an IAM role whose trust policy names only rds.amazonaws.com.
2. Call CreateDBCluster with MonitoringInterval non-zero and MonitoringRoleArn set to that role — it succeeds.
3. On an existing cluster, call ModifyDBCluster with the same role — it succeeds.
4. Both should be refused with an HTTP 400 InvalidParameterValue naming the role.
