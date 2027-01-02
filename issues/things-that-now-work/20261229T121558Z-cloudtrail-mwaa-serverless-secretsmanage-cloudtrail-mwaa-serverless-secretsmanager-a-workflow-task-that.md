Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__mwaa-serverless__secretsmanager.absent-key-lookups-call-get-secret-value-unless-pattern-excludes-them
Issue-Key: cloudtrail__mwaa-serverless__secretsmanager.absent-key-lookups-call-get-secret-value-unless-pattern-excludes-them|run#21|AssertionError|assert detail["RunState"] == "SUCCESS", (
Issue-Finder-Service: com.amazonaws.mwaaserverless#AmazonMWAAServerless
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.mwaaserverless#AmazonMWAAServerless com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# cloudtrail__mwaa-serverless__secretsmanager: a workflow task that resolves Airflow variables through the Secrets Manager backend fails its run instead of calling GetSecretValue and falling back to the environment value

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartWorkflowRun

## Description
Cause 1 of 1: with AIRFLOW__WORKERS__SECRETS_BACKEND set to airflow.providers.amazon.aws.secrets.secrets_manager.SecretsManagerBackend, a run whose task resolves several Airflow variables ends FAILED instead of SUCCESS, and the execution role issues no GetSecretValue calls at all, so neither the per-lookup ResourceNotFoundException nor the environment-value fallback is observable, and the lookup-pattern exclusion cannot be distinguished from a lookup that simply never happened.
Failing check: cloudtrail__mwaa-serverless__secretsmanager.absent-key-lookups-call-get-secret-value-unless-pattern-excludes-them

AWS: Smithy (services/service-com-amazonaws-mwaaserverless-amazonmwaaserverless/smithy-model/com-amazonaws-mwaaserverless-amazonmwaaserverless.json): Environment.Variables documents AIRFLOW__WORKERS__SECRETS_BACKEND ("The secrets backend class that workers use") and AIRFLOW__WORKERS__SECRETS_BACKEND_KWARGS ("The keyword arguments for the secrets backend, as a JSON string") as the supported secrets-backend settings; WorkflowRunDetail.RunState is "The current execution state of the workflow run" and ErrorMessage "is null if the workflow run completed successfully". Beyond that the model says nothing about backend resolution semantics, so recorded behavior only: on AWS each variable lookup of a key that is absent from Secrets Manager still issues a GetSecretValue under the execution role (refused ResourceNotFoundException, visible in CloudTrail), the backend then falls back to the value carried in Environment.Variables, the task therefore succeeds, and the run reaches RunState=SUCCESS; a key excluded by the backend's lookup pattern is never requested from Secrets Manager at all.

Emulator: StartWorkflowRun is accepted (200) and the run becomes terminal, but GetWorkflowRun reports RunDetail.RunState == 'FAILED' with ErrorMessage 'Task "early_lookups" of this workflow definition did not complete successfully.' No GetSecretValue event by the execution role appears in CloudTrail for any of the absent keys, so the fallback path is not merely mis-ordered — it is not executed.

Why: a client that configures the Secrets Manager secrets backend and relies on the documented fallback (variable present in Environment.Variables, absent in Secrets Manager) sees every such run fail. It also cannot audit which secret ids its workflow requested, because the emulator produces no GetSecretValue trail; an operator tuning variables_prefix / connections_prefix has no observable signal to tune against.

Fix: the workflow-run execution path of the mwaa-serverless service crate — the component that materialises Environment.Variables into the run's Airflow configuration and resolves var.value.* lookups, which must issue a GetSecretValue to Secrets Manager per lookup (surfacing ResourceNotFoundException for an absent key), honour the backend's lookup pattern by not requesting an excluded key, fall back to the environment value, and let the task and the run reach SUCCESS.

Traces: cloudtrail__mwaa-serverless__secretsmanager.absent-key-lookups-call-get-secret-value-unless-pattern-excludes-them.

## Evidence
Expected (AWS): GetWorkflowRun(WorkflowArn, RunId).RunDetail.RunState == 'SUCCESS' once every lookup of an absent key has issued a GetSecretValue (refused ResourceNotFoundException) and fallen back to its Environment.Variables value; CloudTrail LookupEvents shows one GetSecretValue per absent secret id by the execution role and none for the key the lookup pattern excludes.

Actual (replay, StartWorkflowRun/GetWorkflowRun both HTTP 200):
  File "check_cloudtrail__mwaa_serverless__secretsmanager_absent_key_lookups_call_get_secret_value_unless_pattern_excludes_them.py", line 85, in run
    assert detail["RunState"] == "SUCCESS", (
  AssertionError: run ended 'FAILED' with 'Task "early_lookups" of this workflow definition did not complete successfully.'; expected SUCCESS once every lookup falls back to its environment value

The later assertions of the check (one GetSecretValue per absent id, each answering only ResourceNotFoundException, and the excluded key never requested) are never reached because the run failed first.

Suite context: cloudtrail__mwaa-serverless__secretsmanager 0/1 (0%).

## Steps to Reproduce
1. s3.CreateBucket(<bucket>); PutObject a one-task YAML definition whose single BashOperator task 'early_lookups' echoes several {{ var.value.<key> }} lookups.
2. secretsmanager: create NO secret for those keys (they are deliberately absent); create the lookup-prefix layout only.
3. logs.CreateLogGroup(<group>); iam.CreateRole trusting airflow-serverless.amazonaws.com with s3:GetObject, logs:PutLogEvents and secretsmanager:GetSecretValue on the prefix.
4. mwaa-serverless.CreateWorkflow(Name=<name>, DefinitionS3Location={Bucket,ObjectKey}, RoleArn, LoggingConfiguration={LogGroupName:<group>}, Environment={"Variables": {"AIRFLOW__WORKERS__SECRETS_BACKEND": "airflow.providers.amazon.aws.secrets.secrets_manager.SecretsManagerBackend", "AIRFLOW__WORKERS__SECRETS_BACKEND_KWARGS": "{...variables_prefix...}", <each looked-up key>: <fallback value>}}).
5. mwaa-serverless.StartWorkflowRun(WorkflowArn) -> RunId.
6. Poll mwaa-serverless.GetWorkflowRun(WorkflowArn, RunId) to a terminal RunState: observe 'FAILED' with ErrorMessage 'Task "early_lookups" of this workflow definition did not complete successfully.' instead of 'SUCCESS'.
7. cloudtrail.LookupEvents for GetSecretValue by the execution role: no event for any absent key.
