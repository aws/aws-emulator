Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-s3-export-without-destination-rejected
Issue-Key: codebuild|BatchGetReportGroups|InvalidInputException
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 471132eb520a51ab5f5cab978c10a41a4d5bfa3e

# cloudformation__codebuild: an AWS::CodeBuild::ReportGroup's PhysicalResourceId is still the report group NAME, and CodeBuild now refuses that value with InvalidInputException 'Invalid report group ARN' (1 cause)

> _Note: this issue was identified against the code base at commit `471132eb520a51ab5f5cab978c10a41a4d5bfa3e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackResource

## Description
ONE net-new root cause (one net-new FAILURE MODE of a cause whose replay key has drifted). This re-reports the condition described as Cause 1 of open issue 20261109T181128Z-cloudformation-codebuild-resources-reportgroup-physical-id-is-the.md, which lists this check in its Issue-Trace-Ids but whose replay key for it (`run#12|AssertionError|assert batch_resp["reportGroupsNotFound"] == [], (`) no longer matches: the check no longer reaches that assertion at all, it now dies earlier with a CodeBuild refusal, so the suite reports it as an un-owned failure. The file above therefore does NOT carry this check's current replay key and a fixer re-replaying that issue's key will not exercise it.

Cause 1 of 1: the PhysicalResourceId CloudFormation reports for an AWS::CodeBuild::ReportGroup is the report group's Name, not its ARN, and feeding that physical id back to the CodeBuild API — the only thing a Ref/GetAtt consumer can do with it — is now refused outright instead of merely reading as absent.
AWS: recorded behavior only for the CFN resource provider; the CodeBuild API addresses a report group by ARN and by nothing else — Smithy BatchGetReportGroups(reportGroupArns: ReportGroupArns, @length 1..100, required) -> {reportGroups, reportGroupsNotFound}, errors InvalidInputException (HTTP 400); CreateReportGroup returns ReportGroup with its `arn`. AWS sets the resource's PhysicalResourceId (and therefore Ref and Fn::GetAtt Arn) to that ARN, of the form arn:<partition>:codebuild:<region>:<account>:report-group/<name> — the fixed text is the ARN template, the variable parts are the partition of the stack id, the request's region and account, and the resource's Name property. Passing that physical id to BatchGetReportGroups while the stack is CREATE_COMPLETE returns the report group in `reportGroups` with an empty `reportGroupsNotFound`, HTTP 200.
Emulator: DescribeStackResource(LogicalResourceId='ReportGroup') still answers the bare Name (the sibling check cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-resource-lifecycle still fails on exactly that comparison). Handing that value to BatchGetReportGroups no longer returns 200 with the value in reportGroupsNotFound — the handler (services/service-com-amazonaws-codebuild-codebuild-20161006/src/ops/batch_get_report_groups.rs, the crate::state::arn_region_violation / crate::state::report_group_arn_violation pre-checks) now refuses the whole call with HTTP 400 InvalidInputException and the message 'Invalid report group ARN' (that text is wholly fixed: it interpolates neither the offending value nor the member name). So the check errors out with botocore.errorfactory.InvalidInputException instead of reaching its assertion, and nothing in the stack's report group is reachable at all.
Why: every consumer of a CFN-managed report group — Ref in a policy Resource, Fn::GetAtt Arn passed to BatchGetReportGroups/PutResourcePolicy, a cross-stack export — receives a value that is not an ARN. A client that round-trips a successfully deployed report group through CodeBuild used to see a false 'not found'; it now sees a 400 client error on a request it built entirely out of CloudFormation's own output, so the deployed resource is both unusable and undiagnosable, and a caller cannot distinguish a malformed request of its own making from CloudFormation handing it a non-ARN.
Fix: the AWS::CodeBuild::ReportGroup resource provider in the CloudFormation emulation — set the resource's physical id to the ARN CodeBuild's CreateReportGroup returns and derive Ref/GetAtt Arn from it, so the id a template consumer reads is an address the CodeBuild handlers accept. (No change is asserted here about batch_get_report_groups.rs's own ARN pre-check: this check never deliberately passes a non-ARN, so the recording says nothing about that refusal; the divergence exercised is the physical id.)
Traces: cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-s3-export-without-destination-rejected (its positive control reads the physical id of a CREATE_COMPLETE stack's ReportGroup back through BatchGetReportGroups).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout. Per-service line: cloudformation__codebuild 3/6 (50%), 3 failed; the other two are OWNED by 20261109T181128Z-cloudformation-codebuild-resources-reportgroup-physical-id-is-the.md, this one is reported un-owned.

[error] cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-s3-export-without-destination-rejected:
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.InvalidInputException: An error occurred (InvalidInputException) when calling the BatchGetReportGroups operation: Invalid report group ARN

The failing call is the check's positive control:
  good_id = CreateStack(<AWS::CodeBuild::ReportGroup Name=<name> Type=TEST ExportConfig={ExportConfigType: NO_EXPORT} DeleteReports=true>, DisableRollback=True) -> CREATE_COMPLETE
  arn = DescribeStackResource(StackName=good_id, LogicalResourceId='ReportGroup')['StackResourceDetail']['PhysicalResourceId']
  codebuild.batch_get_report_groups(reportGroupArns=[arn])
Expected: HTTP 200, reportGroupsNotFound == [], one entry in reportGroups whose (name, type, exportConfig.exportConfigType) == (<name>, 'TEST', 'NO_EXPORT').
Observed: HTTP 400 InvalidInputException, message 'Invalid report group ARN', because `arn` is the bare report-group name rather than arn:<partition>:codebuild:<region>:<account>:report-group/<name>.

Corroboration from the same replay: cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-resource-lifecycle still fails on `assert physical_id == want_arn`, i.e. the physical id is still the name in this checkout.

Smithy model consulted: services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json — BatchGetReportGroups(reportGroupArns: ReportGroupArns required, @length 1..100) -> {reportGroups, reportGroupsNotFound}, error InvalidInputException (HTTP 400); CreateReportGroup -> ReportGroup (carries `arn`). Emulator handler read: services/service-com-amazonaws-codebuild-codebuild-20161006/src/ops/batch_get_report_groups.rs lines 141-180 (the ARN pre-checks that produce the refusal).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. CreateStack (DisableRollback=true) with a template whose single resource is:
   {"Type": "AWS::CodeBuild::ReportGroup", "Properties": {"Name": "<name>", "Type": "TEST", "ExportConfig": {"ExportConfigType": "NO_EXPORT"}, "DeleteReports": true}}
   and poll DescribeStacks(StackName=<stack id>) to CREATE_COMPLETE.
3. DescribeStackResource(StackName=<stack id>, LogicalResourceId='ReportGroup') and read StackResourceDetail.PhysicalResourceId. Expect arn:<partition of the stack id>:codebuild:<region>:<account>:report-group/<name>; observe the bare <name>.
4. Call codebuild BatchGetReportGroups(reportGroupArns=[<that physical id>]). Expect HTTP 200 with reportGroupsNotFound == [] and one reportGroups entry for the deployed group; observe HTTP 400 InvalidInputException 'Invalid report group ARN', so the check aborts before its assertions.
5. Re-replay the behavioral check listed in trace_ids to confirm the fix (note that the replay key recorded on 20261109T181128Z-cloudformation-codebuild-resources-reportgroup-physical-id-is-the.md for this same check no longer matches, so that issue's key alone does not re-exercise it).
