Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.update-cluster-config-partial-auto-mode-rejected
Issue-Key: ec2__eks.update-cluster-config-partial-auto-mode-rejected|_poll#39|AssertionError|raise AssertionError(f"{what} not reached in time; last read {value!r}")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 29c5ade93056e2e6bb48d1f499d885ecdd37e258

# ec2__eks: an UpdateClusterConfig AccessConfigUpdate never leaves status InProgress, so the partial-Auto-Mode refusal flow behind it is never reached

> _Note: this issue was identified against the code base at commit `29c5ade93056e2e6bb48d1f499d885ecdd37e258`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateClusterConfig

## Description
Cause 1 of 1: the Update record UpdateClusterConfig creates for an access-configuration change stays `InProgress` forever.

AWS: recorded behavior only (EKS models UpdateClusterConfig returning an `Update` with `status`, `type` and `params`). An UpdateClusterConfig that changes `accessConfig.authenticationMode` returns an Update of type `AccessConfigUpdate` with params [{type: AuthenticationMode, value: "<mode>"}] in status `InProgress`, and that update reaches the terminal status `Successful` (DescribeUpdate / ListUpdates) within the cluster's normal settle time; the cluster then serves the new authentication mode. A terminal status is the documented way a client learns the config change landed.
Emulator: DescribeUpdate keeps answering `{'status': 'InProgress', 'type': 'AccessConfigUpdate', 'params': [{'type': 'AuthenticationMode', 'value': '"API_AND_CONFIG_MAP"'}], 'errors': []}` until the check's poll deadline, so the update never becomes `Successful` (or `Failed`). Everything sequenced after it — here the refusal of a partial EKS Auto Mode update — is never exercised.
Why: every client that changes cluster configuration waits on the returned update id reaching a terminal status (the AWS CLI's `eks wait`, CDK/Terraform, and any polling SDK loop). Against this emulator that wait never ends, so cluster reconfiguration appears to hang indefinitely and no subsequent call in the workflow is made. Note also that the param value is serialized as a JSON-quoted string (`'"API_AND_CONFIG_MAP"'`) rather than the bare mode name.
Fix: the update state machine behind UpdateClusterConfig / DescribeUpdate / ListUpdates in the EKS handlers and state — an AccessConfigUpdate must reach `Successful` and apply the new authenticationMode to the cluster.

Note: open issue 20261229T170903Z-ec2-eks-updateclusterconfig-looks-the-cluster-up-before.md and 20261230T222750Z-ec2-eks-2-net-new-causes-no-eks.md concern UpdateClusterConfig's refusal ordering and its refusal message for a partial Auto Mode update; neither covers the Update record failing to reach a terminal status, and the replay report does not mark this check as owned by either.
Traces: ec2__eks.update-cluster-config-partial-auto-mode-rejected.

## Evidence
ec2__eks.update-cluster-config-partial-auto-mode-rejected [mismatch]:
  File "check_ec2__eks_update_cluster_config_partial_auto_mode_rejected.py", line 250, in run -> _poll(...)
  AssertionError: access config update on <cluster> not reached in time; last read {'id': '<update-id>', 'status': 'InProgress', 'type': 'AccessConfigUpdate', 'params': [{'type': 'AuthenticationMode', 'value': '"API_AND_CONFIG_MAP"'}], 'createdAt': <ts>, 'errors': []}

Expected: the AccessConfigUpdate reaches the terminal status 'Successful' and the cluster serves authenticationMode API_AND_CONFIG_MAP; the param value is the bare mode name.
Actual: status stays 'InProgress' on every DescribeUpdate poll to the deadline; the param value is JSON-quoted ('"API_AND_CONFIG_MAP"').
(The cluster name, update id and timestamp above are this run's values, not requirements.)

## Steps to Reproduce
1. Create a VPC with subnets and an EKS cluster role carrying arn:aws:iam::aws:policy/AmazonEKSClusterPolicy, then CreateCluster and wait for ACTIVE.
2. Call UpdateClusterConfig with accessConfig={authenticationMode: 'API_AND_CONFIG_MAP'} and keep the returned update id.
3. Poll DescribeUpdate(name=<cluster>, updateId=<id>) — status remains 'InProgress' indefinitely and never reaches 'Successful'.
4. The partial-Auto-Mode UpdateClusterConfig refusal that the check makes after this step is therefore never issued.
