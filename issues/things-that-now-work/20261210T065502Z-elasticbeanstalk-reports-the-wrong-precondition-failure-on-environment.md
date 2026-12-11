Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-associate-operations-role-arn-length-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-associate-operations-role-arn-length-bounds elasticbeanstalk-create-environment-cname-prefix-length-bounds elasticbeanstalk-create-environment-options-to-remove-resource-name-length
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|AssociateEnvironmentOperationsRole|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|CreateEnvironment|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 8ce53e381f2ad5a7638f23e37997f5a7e2c6cb56

# elasticbeanstalk reports the wrong precondition failure on environment requests (2 causes)

> _Note: this issue was identified against the code base at commit `8ce53e381f2ad5a7638f23e37997f5a7e2c6cb56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateEnvironmentOperationsRole

## Description
TWO net-new causes in the elasticbeanstalk emulator, one shared fault: on a request that AWS rejects for ONE specific reason, the emulator returns HTTP 400 with a message about a DIFFERENT precondition, so the client is told the wrong thing is wrong. Both clusters were reported with stub_path empty and owned_by empty, so no open issue carries their replay keys. TWO causes must be closed before submitting.

Cause 1 of 2: AssociateEnvironmentOperationsRole reports the environment as not found instead of rejecting the malformed operations-role ARN.
AWS: Smithy: AssociateEnvironmentOperationsRole input EnvironmentName (required, @length 4..40) and OperationsRole (required, @length 1..256) — a 1-character value satisfies the modeled length, so the rejection is not a length violation; the message text is recorded behavior only. Recorded behavior (HTTP 400): the request is rejected on the OperationsRole value with the message "Operations role ARN '<value>' isn't valid. Specify an existing IAM role." The fixed text is "Operations role ARN '" ... "' isn't valid. Specify an existing IAM role."; the only variable part is the OperationsRole value taken from the request. AWS validates the role ARN before it reports anything about the named environment.
Emulator: HTTP 400 with "No Environment found for EnvironmentName = '<environment name>'." — a message about the environment member, for an environment the fixture named, while the malformed OperationsRole value is never mentioned.
Why: the client is told to fix the environment name when the fault is its role ARN. Retry logic that re-resolves or re-creates the environment loops, and a client that treats "no environment found" as a terminal lookup failure abandons an operation that would have succeeded with a well-formed role ARN; the actionable instruction AWS gives ("Specify an existing IAM role") never reaches it.
Fix: validate/resolve the OperationsRole ARN in the AssociateEnvironmentOperationsRole handler before the environment lookup, and emit AWS's operations-role message with the request's role value interpolated; belongs in that operation's handler and its validation.
Traces: elasticbeanstalk-associate-operations-role-arn-length-bounds#task#1 (representative; cluster also covers task#4).

Cause 2 of 2: CreateEnvironment reports the application as not found instead of rejecting the unknown SolutionStackName.
AWS: Smithy: CreateEnvironment takes ApplicationName (@length 1..100), EnvironmentName, CNAMEPrefix and SolutionStackName/PlatformArn; the messages are recorded behavior only. Recorded behavior (HTTP 400): a CreateEnvironment naming an application that exists and a solution stack that does not is rejected with "No Solution Stack named '<solution stack name>' found." — fixed text "No Solution Stack named '" ... "' found.", with the stack name taken from the request.
Emulator: HTTP 400 with "No Application named '<application name>' found.", naming the application the same fixture created in an earlier step, and never mentioning the unknown solution stack. Hypothesis: either the handler performs its application lookup before resolving SolutionStackName and that lookup misses the application created earlier in the session (a lookup-key/state problem), or the application record is not retained across the fixture's steps; the divergence as replayed only establishes that the wrong precondition is reported.
Why: a client creating an environment on a bad platform identifier is told its application does not exist, so it re-creates or re-names the application instead of correcting the stack name, and tooling that treats a missing application as a setup error aborts the whole deploy. If the application lookup is genuinely failing, every subsequent CreateEnvironment against a freshly created application fails for a reason AWS would never give.
Fix: in the CreateEnvironment handler, resolve and validate SolutionStackName/PlatformArn and emit AWS's solution-stack message for an unknown stack, and make the application lookup find applications created earlier in the session; belongs in the CreateEnvironment handler's precondition ordering plus the application state lookup.
Traces: elasticbeanstalk-create-environment-cname-prefix-length-bounds#task#3 (representative; cluster also covers task#4 of that fixture and elasticbeanstalk-create-environment-options-to-remove-resource-name-length#task#1 and #task#2).

## Evidence
Cause 1 — fixture elasticbeanstalk-associate-operations-role-arn-length-bounds, step task#1 (cluster also covers task#4), AssociateEnvironmentOperationsRole, expected status 400 / actual status 400, verdict mismatch:
- $.ErrorResponse.Error.Message: value_mismatch — expected "Operations role ARN 'r' isn't valid. Specify an existing IAM role.", got "No Environment found for EnvironmentName = 'sim2real-probe-eb-opsrole-ac59587f'.". The 'r' is the request's OperationsRole value (the variable part of AWS's message); the environment name in the emulator's message is a per-run generated name.

Cause 2 — fixture elasticbeanstalk-create-environment-cname-prefix-length-bounds, step task#3 (cluster also covers task#4 and elasticbeanstalk-create-environment-options-to-remove-resource-name-length#task#1, #task#2), CreateEnvironment, expected 400 / actual 400, verdict mismatch:
- $.ErrorResponse.Error.Message: value_mismatch — expected "No Solution Stack named 'sim2real-probe-missing-stack' found.", got "No Application named 'sim2real-probe-ebcname-app-ccf99361' found.". The stack name is the request's SolutionStackName; the application name is the per-run application the fixture created earlier, and the emulator reports it as absent.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at it (region us-west-2).
2. Cause 1: eb.create_application(ApplicationName=<app>); eb.associate_environment_operations_role(EnvironmentName=<any 4..40 char name>, OperationsRole='r') -> 400; the message reports the environment as not found instead of 'Operations role ARN 'r' isn't valid. Specify an existing IAM role.'.
3. Cause 2: eb.create_application(ApplicationName=<app>) -> 200; eb.create_environment(ApplicationName=<app>, EnvironmentName=<env>, CNAMEPrefix=<prefix>, SolutionStackName='sim2real-probe-missing-stack') -> 400; the message reports "No Application named '<app>' found." instead of "No Solution Stack named 'sim2real-probe-missing-stack' found.". Confirm with eb.describe_applications(ApplicationNames=[<app>]) whether the application is visible, which separates the ordering fault from a lookup/state fault.
4. Re-replay the wire corpus and confirm elasticbeanstalk-associate-operations-role-arn-length-bounds#task#1 and #task#4, elasticbeanstalk-create-environment-cname-prefix-length-bounds#task#3 and #task#4, and elasticbeanstalk-create-environment-options-to-remove-resource-name-length#task#1 and #task#2 all pass.
