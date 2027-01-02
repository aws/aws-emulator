Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-generated-template-workflow
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-generated-template-workflow
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|ListGeneratedTemplates|2xx->2xx|$.ListGeneratedTemplatesResponse.ListGeneratedTemplatesResult.Summaries.member[Arn="arn:aws:cloudformation:us-west-2:000000000000:generatedtemplate/a5acbe2c-6dfe-f20e-8df5-58987a3e1d81"].StatusReason
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 0790260f2b3e8d55d6f4b455b53d6266ca08134c

# CloudFormation generated-template listing reports the wrong terminal StatusReason

> _Note: this issue was identified against the code base at commit `0790260f2b3e8d55d6f4b455b53d6266ca08134c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGeneratedTemplates

## Description
One net-new cause: the StatusReason a generated template carries once generation has finished is the wrong text.

Cause 1 of 1: ListGeneratedTemplates reports StatusReason 'Template complete' for a finished generated template instead of AWS's 'All resources complete'.
AWS: recorded behavior only for the exact wording (Smithy models only the carrier: TemplateSummary.StatusReason targets TemplateStatusReason, @length 1..256, documented as 'The reason for the current template generation status'; TemplateSummary.Status is the GeneratedTemplateStatus enum whose terminal success value is Complete). The recorded response for a generated template that has finished generating all of its resources carries the fixed text 'All resources complete' - there is no variable part in this message; it is the same string for every template that completes, and it is keyed off the resource-generation outcome, not off the template object.
Emulator: 200, with $.ListGeneratedTemplatesResponse.ListGeneratedTemplatesResult.Summaries.member[...].StatusReason = 'Template complete'.
Why: StatusReason is how a client explains a generated template's state to a user and how tooling distinguishes 'every resource was generated' from a partial or failed generation. A client that matches on AWS's wording (or asserts it) does not recognise the emulator's string, and a partial generation cannot be told apart from a complete one by the reason text.
Fix: the generated-template state machine / ListGeneratedTemplates summary serializer where the terminal StatusReason is set - it must emit the resource-generation outcome text AWS uses, and the same value must be reported by DescribeGeneratedTemplate for the same template.
Traces: cloudformation-generated-template-workflow#task#6.

Related but NOT covering this: open issue 20261029T171940Z-cloudformation-generated-template-reads-omit-modelled-members-and.md covers omitted members and template-body rendering, 20261217T013909Z-cloudformation-generated-template-reads-and-delete-resolve-only.md covers name-vs-ARN resolution, and cause 7 of 20261217T123328Z-cloudformation-8-net-new-causes-describeevents-refusals-and.md covers GeneratedTemplateId not being the ARN. None of them addresses StatusReason, and the replay report marks this cluster UNOWNED (owned_by empty, stub_path empty).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Divergence cluster (verdict mismatch, unowned): fixture_id cloudformation-generated-template-workflow, step_key task#6, service cloudformation, operation ListGeneratedTemplates, expected_status 200, actual_status 200, affected_count 1.
divergence_key: service=cloudformation|ListGeneratedTemplates|status=200->200|keys=$.ListGeneratedTemplatesResponse.ListGeneratedTemplatesResult.Summaries.member[Arn="..."].StatusReason
detail: $.ListGeneratedTemplatesResponse.ListGeneratedTemplatesResult.Summaries.member[...].StatusReason: value_mismatch (expected 'All resources complete', got 'Template complete')

Expected StatusReason: 'All resources complete' (entirely fixed text - no request- or state-derived part).
Actual StatusReason: 'Template complete'.
The generatedtemplate ARN used to select the member in the recorded path is a per-run value and is not part of the requirement.

Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json): ListGeneratedTemplates output Summaries -> TemplateSummaries -> TemplateSummary {GeneratedTemplateId, GeneratedTemplateName, Status (GeneratedTemplateStatus enum: CreatePending, CreateInProgress, DeletePending, DeleteInProgress, UpdatePending, UpdateInProgress, Failed, Complete), StatusReason (TemplateStatusReason @length 1..256), CreationTime, LastUpdatedTime, NumberOfResources}; the operation models no errors.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay trace set simparity-wire-aws-v1, fixture cloudformation-generated-template-workflow, step task#6. Equivalently: create a generated template (CreateGeneratedTemplate), wait for Status Complete, then call aws cloudformation list-generated-templates.
3. Read Summaries[].StatusReason for the completed template: the emulator returns 'Template complete' where AWS returns 'All resources complete'.
4. Cross-check DescribeGeneratedTemplate for the same template - the same StatusReason text must be reported there.
5. Re-replay cloudformation-generated-template-workflow#task#6 to confirm the fix.
