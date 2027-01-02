Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__ssm.rule-target-starts-automation-under-the-assume-role-named-in-its-input
Issue-Key: events__ssm.rule-target-starts-automation-under-the-assume-role-named-in-its-input|run#30|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.ssm#AmazonSSM
Issue-Commit: 28b64bb40cc99bd6d8caab97667e3952919264d3

# events__ssm: an EventBridge rule whose target is an SSM automation-definition ARN never starts an Automation execution, so the check reaches no verdict

> _Note: this issue was identified against the code base at commit `28b64bb40cc99bd6d8caab97667e3952919264d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomationExecution

## Description
Cause 1 of 1: a matched EventBridge event whose rule target is an SSM Automation runbook (target Arn 'arn:<partition>:ssm:<region>:<account>:automation-definition/<document>', with a RoleArn and an InputTransformer) starts no Automation execution, and nothing is dead-lettered either, so a client polling DescribeAutomationExecutions/GetAutomationExecution never sees a run and the check is killed by the replay budget with no assertion graded.

AWS: Smithy (com-amazonaws-ssm-amazonssm) StartAutomationExecution takes DocumentName (@required, DocumentARN, pattern ^[a-zA-Z0-9_\-.:/]{3,128}$) and Parameters (AutomationParameterMap, 1..200 entries) and returns AutomationExecutionId (36 chars); GetAutomationExecution returns the AutomationExecution with its Parameters, DocumentVersion, Outputs and AutomationExecutionStatus. The EventBridge side is recorded behavior only (an automation-definition target is not in either Smithy model): EventBridge assumes the target's RoleArn and calls ssm:StartAutomationExecution on the named definition, passing the rendered InputTransformer output as the execution Parameters — so the execution's Parameters are exactly the members of the target input template (here AutomationAssumeRole and Marker, and no others), DocumentVersion is the version the definition resolves to ('1' for a freshly created document), and the runbook's assumeRole makes each step run as a session of the role named in AutomationAssumeRole (an STS caller ARN of the form arn:<partition>:sts::<account>:assumed-role/<role-name>/<session>). A delivery EventBridge cannot complete is sent to the target's DeadLetterConfig queue instead.

Emulator: the check never reaches an assertion — the suite reports 'Check timed out after 60.0s'. put_rule/put_targets are accepted (FailedEntryCount 0) and put_events reports FailedEntryCount 0, but the poll loop over ssm.describe_automation_executions filtered on DocumentNamePrefix=<document> finds no execution for the matched event, and the target's dead-letter queue is not exercised either, so no run ever becomes terminal and none of the graded properties (the Parameters set, the Marker value carried from the event, the assumed-role caller identity, DocumentVersion '1') is ever evaluated. Hypothesis: the EventBridge target dispatcher does not recognise an ssm automation-definition target ARN and silently drops the invocation instead of calling StartAutomationExecution (or dead-lettering it).

Why: the documented 'run an Automation with EventBridge' integration is inert. A client that wires event-driven remediation sees its events accepted, its rule and target accepted, and then nothing at all — no execution, no failure, no dead-letter message — so there is no signal it can act on or alarm on, and any runbook-based remediation built on the emulator silently never runs.

Fix: the EventBridge rule-target dispatch path for ssm automation-definition target ARNs — resolve the definition from the target ARN, assume the target RoleArn, render the InputTransformer output into the StartAutomationExecution Parameters map, and route a delivery that cannot be completed to the target's DeadLetterConfig; plus the ssm Automation execution state so the started run progresses to a terminal status and GetAutomationExecution reports its Parameters, DocumentVersion and step Outputs.

Traces: events__ssm.rule-target-starts-automation-under-the-assume-role-named-in-its-input.

## Evidence
Expected: after put_events onto the custom bus with Source 'app.inventory' / DetailType 'Reconcile', an SSM Automation execution of the target document exists within seconds and reaches AutomationExecutionStatus 'Success'; GetAutomationExecution reports Parameters exactly {'AutomationAssumeRole': [<the role ARN named in the target input>], 'Marker': [<the marker carried by the event>]}, DocumentVersion '1', and Outputs['whoami.CallerArn'] a single ARN beginning 'arn:<partition>:sts::<account>:assumed-role/<automation-role-name>/'.

Actual: describe_automation_executions reports no execution of the document for any of the four events the check sends, and the dead-letter queue the target declares receives no message. The suite reports 'Check timed out after 60.0s' with the check still in its poll loop, so no assertion is ever reached.

## Steps to Reproduce
1. Boot the emulator and point botocore at it.
2. iam.create_role for an ssm.amazonaws.com automation role, and a second role trusted by events.amazonaws.com allowing ssm:StartAutomationExecution on the definition and iam:PassRole on the automation role.
3. ssm.create_document(Name=D, DocumentType='Automation', Content=<schemaVersion 0.3 runbook with assumeRole '{{ AutomationAssumeRole }}' and one aws:executeAwsApi sts:GetCallerIdentity step>).
4. events.create_event_bus(Name=B); events.put_rule(Name=R, EventBusName=B, EventPattern={'source': ['app.inventory'], 'detail-type': ['Reconcile']}); events.put_targets(Rule=R, EventBusName=B, Targets=[{Id:'runbook', Arn:'arn:aws:ssm:<region>:<account>:automation-definition/D', RoleArn:<events role>, InputTransformer:{InputPathsMap:{'marker':'$.detail.marker'}, InputTemplate:'{"Marker": [<marker>], "AutomationAssumeRole": ["<automation role arn>"]}'}, DeadLetterConfig:{Arn:<dlq arn>}}]) -> FailedEntryCount 0.
5. events.put_events(Entries=[{Source:'app.inventory', DetailType:'Reconcile', EventBusName:B, Detail:'{"marker":"m-0"}'}]) -> FailedEntryCount 0.
6. Poll ssm.describe_automation_executions(Filters=[{Key:'DocumentNamePrefix', Values:[D]}]) -> expect an execution that reaches 'Success'; observe none, and no message on the dead-letter queue.
7. Re-replay the check id in trace_ids.
