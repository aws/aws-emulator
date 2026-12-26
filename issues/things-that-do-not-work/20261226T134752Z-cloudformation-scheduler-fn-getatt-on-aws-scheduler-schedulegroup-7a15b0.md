Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__scheduler.deploy-schedule-group-ignores-a-templated-last-modification-date-and-getatt-resolves-it
Issue-Key: cloudformation__scheduler.deploy-schedule-group-ignores-a-templated-last-modification-date-and-getatt-resolves-it|run#19|AssertionError|assert outputs == want, f"GetAtt outputs {outputs!r}, Scheduler reports {want!r}"
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 0079a210a6ff887d5e76383198c3d86f7062f4df

# cloudformation__scheduler: Fn::GetAtt on AWS::Scheduler::ScheduleGroup resolves CreationDate/LastModificationDate with a trimmed millisecond fraction, so the stack output disagrees with GetScheduleGroup

> _Note: this issue was identified against the code base at commit `0079a210a6ff887d5e76383198c3d86f7062f4df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
One net-new cause in CloudFormation's attribute resolution for AWS::Scheduler::ScheduleGroup. (The open issue 20261127T123834Z-cloudformation-scheduler-fn-getatt-on-aws-scheduler-schedulegroup.md covers the EARLIER divergence on this same check — Outputs entries carrying no OutputValue at all, recorded as a KeyError. OutputValue is now present, and this is the next, distinct divergence in how its value is rendered; it is not covered by that issue's replay key.)

Cause 1 of 1: the date attributes of AWS::Scheduler::ScheduleGroup are rendered with a variable-width fractional second, dropping trailing zeros, instead of the fixed three-digit millisecond form.
AWS: AWS::Scheduler::ScheduleGroup exposes the read-only attributes CreationDate, LastModificationDate and State; a CREATE_COMPLETE stack's DescribeStacks Outputs carry each Fn::GetAtt value as {OutputKey, OutputValue}, and the two date attributes resolve to the group's own timestamps rendered in the millisecond UTC form '%Y-%m-%dT%H:%M:%S.mmmZ' — exactly three fractional digits, zero-padded — so the string equals the value the Scheduler API reports for the same instant. Smithy (scheduler): GetScheduleGroup output members CreationDate and LastModificationDate are timestamp members and are the authority for the instant; the string form is the CloudFormation template reference for AWS::Scheduler::ScheduleGroup (recorded behavior for the exact digit count). The fixed text here is the layout 'YYYY-MM-DDTHH:MM:SS.mmmZ'; the digits themselves are per-run values from the group's own clock and are NOT part of the requirement.
Emulator: the stack reaches CREATE_COMPLETE and the Outputs now carry OutputValue, but the fraction is emitted in shortest form with trailing zeros removed — a group whose creation instant Scheduler reports as '<...>:10.350Z' is published by Fn::GetAtt as '<...>:10.35Z' (two fractional digits). Both the Created and Modified outputs are affected; State is correct ('ACTIVE'). The divergence appears whenever the millisecond value ends in zero, so it is intermittent across runs rather than absent.
Why: a client that publishes a schedule group's dates as stack outputs and then joins or compares them against scheduler:GetScheduleGroup / ListScheduleGroups gets a string mismatch for one instant in ten, and strict ISO-8601 millisecond parsers that expect a fixed three-digit fraction reject the output outright.
Fix: the AWS::Scheduler::ScheduleGroup resource provider's GetAtt attribute resolution in the cloudformation crate (the component that stringifies the group's timestamps for Outputs) — format with seconds plus exactly three zero-padded millisecond digits plus 'Z', never a shortest-form fraction.
Traces: cloudformation__scheduler.deploy-schedule-group-ignores-a-templated-last-modification-date-and-getatt-resolves-it

## Evidence
Check cloudformation__scheduler.deploy-schedule-group-ignores-a-templated-last-modification-date-and-getatt-resolves-it (mismatch):
  AssertionError: GetAtt outputs {'Created': '2026-12-26T13:43:10.35Z', 'Modified': '2026-12-26T13:43:10.35Z', 'State': 'ACTIVE'}, Scheduler reports {'Created': '2026-12-26T13:43:10.350Z', 'Modified': '2026-12-26T13:43:10.350Z', 'State': 'ACTIVE'}

expected: each date Output's OutputValue equals the corresponding GetScheduleGroup timestamp rendered as '%Y-%m-%dT%H:%M:%S.' + three zero-padded millisecond digits + 'Z' (the check derives the expectation from the Scheduler read, so the instant itself is whatever that run produced)
actual:   the OutputValue's fraction is '.35' where the Scheduler read renders '.350' — the trailing zero of the three-digit millisecond fraction is trimmed, so the two strings differ for the same instant

Everything else the check asserts holds: the templated read-only LastModificationDate ('2020-01-01T00:00:00Z') is correctly ignored, LastModificationDate equals CreationDate on a fresh group, State is ACTIVE, and the group disappears with the stack.

## Steps to Reproduce
1. Boot the emulator.
2. cloudformation:CreateChangeSet(StackName=<stack>, ChangeSetName=initial, ChangeSetType=CREATE) with a template holding one AWS::Scheduler::ScheduleGroup (Properties.Name=<group>, Properties.LastModificationDate set to any value, which AWS ignores) and Outputs Created/Modified/State mapped to {"Fn::GetAtt": ["Group", "CreationDate"|"LastModificationDate"|"State"]}.
3. Poll DescribeChangeSet to CREATE_COMPLETE, then ExecuteChangeSet and poll DescribeStacks to CREATE_COMPLETE.
4. Read DescribeStacks Stacks[0].Outputs and scheduler:GetScheduleGroup(Name=<group>) side by side. Expect the Created/Modified OutputValues to equal the Scheduler timestamps rendered with exactly three zero-padded millisecond digits; observe a shortest-form fraction (e.g. '.35Z' against the Scheduler read's '.350Z'). Repeat until a group whose creation millisecond ends in 0 is produced — the mismatch is visible only on those runs.
