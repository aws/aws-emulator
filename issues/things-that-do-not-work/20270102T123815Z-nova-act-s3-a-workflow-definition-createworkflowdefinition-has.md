Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected
Issue-Key: nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected|run#24|AssertionError|assert control in names, f"the control definition {control!r} is missing from the listing"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.novaact#AmazonNovaAgentsDataPlane com.amazonaws.s3#AmazonS3
Issue-Commit: ab1480bb7730cfc1d3555d2ad4cb34b5100f1186

# nova-act__s3: a workflow definition CreateWorkflowDefinition has just accepted is absent from ListWorkflowDefinitions

> _Note: this issue was identified against the code base at commit `ab1480bb7730cfc1d3555d2ad4cb34b5100f1186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkflowDefinitions

## Description
Cause 1 of 1: Nova Act does not report, through ListWorkflowDefinitions, a workflow definition that CreateWorkflowDefinition accepted moments earlier in the same account and Region.

AWS: Smithy (services/service-com-amazonaws-novaact-amazonnovaagentsdataplane/smithy-model/com-amazonaws-novaact-amazonnovaagentsdataplane.json) documents ListWorkflowDefinitions as "Lists all workflow definitions in your account with optional filtering and pagination", with the required output member `workflowDefinitionSummaries` (WorkflowDefinitionSummaries) and an optional `nextToken` (NextToken, len 1..2048, pattern ^\S*$) that "retriev[es] the next page of results"; `CreateWorkflowDefinitionRequest$name` is documented "Must be unique within your account and region". So once CreateWorkflowDefinition(name, clientToken, exportConfig) has returned a definition whose `status` is ACTIVE, a ListWorkflowDefinitions walk of every page of that account and Region reports exactly one summary whose `workflowDefinitionName` equals that name — AWS answers the creating call and the listing that follows it promptly, and the recorded run reaches that listing well inside the check's budget. Recorded behavior only for the read-after-write timing itself: the model states no eventual-consistency window for this listing.

Emulator: the check creates a control definition with an exportConfig whose s3KeyPrefix the export bucket's policy does NOT deny, and that CreateWorkflowDefinition is accepted (no ClientError is raised). It then pages ListWorkflowDefinitions to exhaustion (following `nextToken` until none is returned) and the created name is not in the result: `AssertionError: the control definition 'sim2real-nvokb2a5e5cdc514' is missing from the listing` (the quoted name is the per-run generated name, not part of the requirement — the requirement is that WHATEVER name the accepted create named is listed). The earlier assertion in the same check — that a denied export prefix is refused ('ValidationException', "Failed to validate export bucket '<bucket>'. Ensure the bucket exists, is accessible, and is owned by the calling account (<account>).") — now PASSES, so the run gets past the cause that open issue 20261231T000223Z-nova-act-s3-an-export-bucket-whose-policy.md describes and fails at this later, net-new point; that issue's replay key names the earlier assertion and does not cover this one.

Hypothesis (neither the model nor the recording states this): the handler reads `state.workflow_definitions` and pages it through `crate::state::paging`, which looks correct on inspection, so the divergence may instead be that CreateWorkflowDefinition carrying an exportConfig takes so long to settle — the condition open issue 20261230T210158Z-iam-nova-act-nova-act-createworkflowdefinition-with-an-exportconfig-never-settles.md reports for that operation — that the remaining request budget is spent before the listing is issued, leaving the caller with an empty/short listing. Either way the client-visible defect is the same: an accepted create is not readable back from the listing within a normal request budget.

Why: a client that creates a workflow definition and then enumerates the account's definitions — to confirm the create landed, to render a console list, or to reconcile desired state — does not find the definition it just created, so it re-creates it (and gets the ConflictException "Workflow definition already exists") or concludes the create silently failed. Any read-after-write workflow built on ListWorkflowDefinitions is unusable.

Fix: the ListWorkflowDefinitions handler and its paging in the Nova Act service, together with the create path that must make the stored definition visible to it before the create is answered — a definition stored ACTIVE by CreateWorkflowDefinition must appear in the very next ListWorkflowDefinitions page walk for that account and Region; and CreateWorkflowDefinition's export-destination resolution must settle promptly enough that the follow-up listing is still issued.

Traces: check nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected.

## Evidence
Expected (AWS): after CreateWorkflowDefinition(name=<control>, clientToken=<token>, exportConfig={s3BucketName:<bucket>, s3KeyPrefix:<allowed prefix>}) is accepted, paging ListWorkflowDefinitions until nextToken is absent yields a summary with workflowDefinitionName == <control>.
Actual (emulator): the create is accepted, and the exhaustive ListWorkflowDefinitions walk contains no summary for <control>.
Failure detail from the replay: File "check_nova_act__s3_export_bucket_policy_deny_on_prefix_refuses_definition_rejected.py", line 161, in run -> `assert control in names, f"the control definition {control!r} is missing from the listing"` -> AssertionError: the control definition 'sim2real-nvokb2a5e5cdc514' is missing from the listing.
The preceding assertion in the same check (the ValidationException class and its exact sentence for the denied export prefix) passed, so the refusal behaviour is no longer the failing point; the listing is.

## Steps to Reproduce
1. Create an S3 bucket and attach a bucket policy with a single Deny of s3:PutObject on arn:aws:s3:::<bucket>/<blocked-prefix>/*; confirm the deny is in force by observing that the caller's own PutObject under <blocked-prefix>/ answers AccessDenied.
2. Call nova-act CreateWorkflowDefinition(name=<control>, clientToken=<64 hex chars>, exportConfig={s3BucketName:<bucket>, s3KeyPrefix:<open-prefix>}) — a prefix the policy does not deny — and observe it is accepted.
3. Call nova-act CreateWorkflowDefinition for a second name with s3KeyPrefix=<blocked-prefix> and observe the ValidationException refusal.
4. Page nova-act ListWorkflowDefinitions, following nextToken until it is absent, and collect every workflowDefinitionName.
Expected: <control> is among the collected names (and the refused name is not).
Actual: <control> is absent from the collected names.
