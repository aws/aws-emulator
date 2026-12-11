Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pi.get-resource-metrics-answers-every-query-whatever-the-token pi.list-available-resource-dimensions-metric-other-than-db-load-rejected pi.list-available-resource-metrics-answers-one-page-whatever-the-token
Issue-Shape-Id: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Key: pi.get-resource-metrics-answers-every-query-whatever-the-token|_source_instance#1|AssertionError|raise AssertionError(f"the source instance was still {state!r} at its deadline")
Issue-Key: pi.list-available-resource-dimensions-metric-other-than-db-load-rejected|_source_instance#1|AssertionError|raise AssertionError(f"the source instance was still {state!r} at its deadline")
Issue-Key: pi.list-available-resource-metrics-answers-one-page-whatever-the-token|_source_instance#2|AssertionError|raise AssertionError(f"the source instance was still {state!r} at its deadline")
Issue-Finder-Service: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Trace-Services: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Commit: f0075947f923c7190acbc035bec27fdc79b38862

# pi: a PI-enabled MySQL DB instance created with a VpcSecurityGroupIds/subnet-group network never leaves DBInstanceStatus 'creating', so three pi checks never reach a single pi call

> _Note: this issue was identified against the code base at commit `f0075947f923c7190acbc035bec27fdc79b38862`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
Cause 1 of 1: the DB instance the pi checks provision as their Performance Insights data source is stuck in 'creating' forever, so none of the pi operations under test is ever exercised.

Failing checks: pi.get-resource-metrics-answers-every-query-whatever-the-token, pi.list-available-resource-dimensions-metric-other-than-db-load-rejected, pi.list-available-resource-metrics-answers-one-page-whatever-the-token.

AWS: CreateDBInstance is asynchronous. The instance is returned with DBInstance$DBInstanceStatus = 'creating' and then transitions, unattended, to 'available' (Smithy: DBInstance$DBInstanceStatus — "The current state of this database", see "Viewing DB instance status" in the Amazon RDS User Guide; the modelled terminal-failure states are 'failed', 'incompatible-parameters', 'incompatible-network', 'storage-full'). A single-AZ db.t3.medium mysql instance with AllocatedStorage=20, StorageType='gp2', BackupRetentionPeriod=0, PubliclyAccessible=false, EnablePerformanceInsights=true, PerformanceInsightsRetentionPeriod=7, a DBSubnetGroupName created over the VPC's subnets and VpcSecurityGroupIds naming one no-ingress security group is a valid, orderable configuration: AWS accepts it and reports 'available', with PerformanceInsightsEnabled=true and a DbiResourceId, well inside the checks' provisioning budget. Recorded behavior: all three checks then go on to make real pi calls against that DbiResourceId, so the recording has the instance available.

Emulator: CreateDBInstance is accepted (no error is raised) and DescribeDBInstances(DBInstanceIdentifier=<name>) keeps answering DBInstanceStatus 'creating' for the whole wait — the checks poll with exponential backoff up to their deadline and abort with "the source instance was still 'creating' at its deadline". No terminal-failure status is ever reported either, so the instance is neither provisioned nor failed; it simply never advances. Note this is NOT the already-filed pi/rds endpoint-reachability defect (20261120T153000Z-pi-rds-the-published-db-instance-endpoint-is-unreachable-from-the-replay-client): that check's instance DOES reach 'available' and dies later at the MySQL connect. The difference here is that the instance never becomes available at all. It is also not the Aurora-cluster poll issue (20261209T125049Z-rds-aurora-cluster-setup-poll-describedbclusters-never-settles-to), which concerns DescribeDBClusters answering DBClusterNotFoundFault; here the instance exists and reads back, only never as 'available'. Hypothesis (not stated by model or recording): the creating→available transition is skipped or blocked for this input combination — a DB instance created with VpcSecurityGroupIds plus a DBSubnetGroupName over the VPC's subnets, StorageType 'gp2', PerformanceInsightsRetentionPeriod 7 and no DatabaseInsightsMode — since the pi vocabulary check that creates an otherwise identical instance WITHOUT VpcSecurityGroupIds (gp3, PerformanceInsightsRetentionPeriod=465, DatabaseInsightsMode='advanced') does observe 'available' and reaches its pi assertions.

Why: a client that creates a PI-enabled DB instance in its own VPC and waits for it (the documented and SDK-waiter-standard way to use RDS — boto3's db_instance_available waiter, every CDK/Terraform provisioning path) never returns. The wait burns its whole budget and then fails, and every downstream use of the instance — Performance Insights (GetResourceMetrics, ListAvailableResourceMetrics, ListAvailableResourceDimensions, DescribeDimensionKeys), connecting to the engine, tagging, deleting — is unreachable. Three pi behavioral checks are graded on nothing because the data source never exists; the pi operations they target are not observed at all.

Fix: the DB-instance lifecycle state in the RDS service crate (services/service-com-amazonaws-rds-amazonrdsv19) — the creating→available progression driven for records minted by the CreateDBInstance handler, specifically the path taken when VpcSecurityGroupIds and a DBSubnetGroupName are supplied. Whatever precondition that progression waits on (security-group/subnet-group resolution, ENI allocation, the engine listener for the instance) must either be satisfied so the record reaches 'available' with PerformanceInsightsEnabled=true and a DbiResourceId, or be reported as one of the modelled terminal states rather than leaving the record in 'creating' indefinitely.

Traces: pi.get-resource-metrics-answers-every-query-whatever-the-token (AssertionError: the source instance was still 'creating' at its deadline, raised from _source_instance), pi.list-available-resource-dimensions-metric-other-than-db-load-rejected (same), pi.list-available-resource-metrics-answers-one-page-whatever-the-token (same).

## Evidence
Expected (AWS): after CreateDBInstance(DBInstanceIdentifier=<name>, Engine='mysql', DBInstanceClass='db.t3.medium', AllocatedStorage=20, StorageType='gp2', BackupRetentionPeriod=0, MultiAZ=false, PubliclyAccessible=false, EnablePerformanceInsights=true, PerformanceInsightsRetentionPeriod=7, DBSubnetGroupName=<sng over the VPC subnets>, VpcSecurityGroupIds=[<no-ingress sg>]), DescribeDBInstances(DBInstanceIdentifier=<name>) reports DBInstanceStatus 'creating' and then 'available', with PerformanceInsightsEnabled=true and a DbiResourceId usable as the pi Identifier.

Actual (emulator): DescribeDBInstances reports DBInstanceStatus 'creating' on every poll until the check's deadline; no terminal-failure status ('failed', 'incompatible-parameters', 'incompatible-network', 'storage-full') is ever reported.

[mismatch] pi.get-resource-metrics-answers-every-query-whatever-the-token
  File "check_pi_get_resource_metrics_answers_every_query_whatever_the_token.py", line 20, in run
    dbi = _source_instance(ctx)
  File "...", line 122, in _source_instance
    raise AssertionError(f"the source instance was still {state!r} at its deadline")
  AssertionError: the source instance was still 'creating' at its deadline

[mismatch] pi.list-available-resource-dimensions-metric-other-than-db-load-rejected
  AssertionError: the source instance was still 'creating' at its deadline

[mismatch] pi.list-available-resource-metrics-answers-one-page-whatever-the-token
  AssertionError: the source instance was still 'creating' at its deadline

Contrast, same suite run: pi.instance-metric-and-dimension-vocabulary-rejected creates an otherwise identical PI-enabled mysql instance WITHOUT VpcSecurityGroupIds (StorageType='gp3', PerformanceInsightsRetentionPeriod=465, DatabaseInsightsMode='advanced'), observes 'available', and fails later inside the pi body — so the status machine does advance for that shape of create.

## Steps to Reproduce
1. ec2.CreateSecurityGroup in the run's VPC with no ingress rules; note its GroupId.
2. rds.CreateDBSubnetGroup(DBSubnetGroupName='<name>-sng', SubnetIds=<the VPC's subnet ids>).
3. rds.CreateDBInstance(DBInstanceIdentifier='<name>', DBInstanceClass='db.t3.medium', Engine='mysql', MasterUsername='piadmin', MasterUserPassword=<random>, AllocatedStorage=20, StorageType='gp2', BackupRetentionPeriod=0, MultiAZ=False, PubliclyAccessible=False, EnablePerformanceInsights=True, PerformanceInsightsRetentionPeriod=7, DBSubnetGroupName='<name>-sng', VpcSecurityGroupIds=[<GroupId>]).
4. Poll rds.DescribeDBInstances(DBInstanceIdentifier='<name>') and read DBInstances[0].DBInstanceStatus (equivalently, run the boto3 'db_instance_available' waiter).
5. Observe the status stays 'creating' indefinitely — it never becomes 'available' and never reports a terminal-failure status, so DbiResourceId can never be used as a Performance Insights Identifier.
