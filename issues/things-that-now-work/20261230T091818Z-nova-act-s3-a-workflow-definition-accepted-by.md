Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected
Issue-Key: nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected|run#24|AssertionError|assert control in names, f"the control definition {control!r} is missing from the listing"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.novaact#AmazonNovaAgentsDataPlane com.amazonaws.s3#AmazonS3
Issue-Commit: c9eddc96c64a4d19b210b075158450f62031b555

# nova-act__s3: a workflow definition accepted by CreateWorkflowDefinition is absent from ListWorkflowDefinitions

> _Note: this issue was identified against the code base at commit `c9eddc96c64a4d19b210b075158450f62031b555`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkflowDefinitions

## Description
Cause 1 of 1 — a workflow definition that CreateWorkflowDefinition accepted (201) is not enumerated by ListWorkflowDefinitions. Failing check id: nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected.

AWS: Smithy (nova-act): CreateWorkflowDefinition is PUT /workflow-definitions with code 201, takes name (@required, @length 1..40, @pattern ^[a-zA-Z0-9_-]{1,40}$), optional exportConfig and an idempotencyToken clientToken, and returns a @required status (WorkflowDefinitionStatus). ListWorkflowDefinitions is POST /workflow-definitions with code 200 and returns a @required workflowDefinitionSummaries list, paginated over nextToken/maxResults (items: workflowDefinitionSummaries). A definition whose create was accepted is a live resource, so its name appears in workflowDefinitionSummaries[].workflowDefinitionName on the pages ListWorkflowDefinitions returns until it is deleted; the operation is @readonly and models no error for this case.

Emulator: the check creates a control definition with an exportConfig the bucket policy does not deny; that create is accepted (the subsequent, denied create is correctly refused with ValidationException "Failed to validate export bucket '<bucket>'. Ensure the bucket exists, is accessible, and is owned by the calling account (<account>).", so the handler ran and the control resource exists). Paging ListWorkflowDefinitions then yields a set of workflowDefinitionName values that does not contain the control name: AssertionError "the control definition '<name>' is missing from the listing" (the name is a per-run generated value; the requirement is that the created name be present). The emulator thus either does not record the created definition in the state ListWorkflowDefinitions reads, or that listing does not project it.

Why: a client cannot discover the definitions it just created. Listing is the only enumeration surface for workflow definitions, so anything built on it — console-style listings, reconciliation, "does this name already exist" checks before a create, cleanup of definitions by name — sees an empty or incomplete inventory while the resources are live and still addressable by GetWorkflowDefinition, and a caller can conclude a definition does not exist when it does.

Fix: the ListWorkflowDefinitions handler and the nova-act state it reads — the workflow-definition store CreateWorkflowDefinition writes must be the one ListWorkflowDefinitions projects into workflowDefinitionSummaries (including its pagination over nextToken).

Note: open issue 20261229T143122Z-iam-nova-act-nova-act-createworkflowdefinition-accepts-an-export-config-but.md covers a different cause in the same scenario (nothing is written to the export prefix); the resolved issue 20261229T145018Z-nova-act-s3-nova-act-accepts-an-export-definition-whose-s3.md fixed the export-prefix refusal this check also asserts, and that refusal now matches — the listing omission is a separate, later assertion, not a refusal, so this is not a reopen of it.

Traces: nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected.

## Evidence
Expected: after CreateWorkflowDefinition(name=<control>, exportConfig={s3BucketName:<bucket>, s3KeyPrefix:<allowed prefix>}) is accepted, paging ListWorkflowDefinitions returns workflowDefinitionSummaries containing an entry whose workflowDefinitionName equals <control> (and no entry for the name whose create was refused).
Actual: the paged set of workflowDefinitionName values does not contain <control> — AssertionError: "the control definition 'sim2real-nvok426c06a19995' is missing from the listing" (that name is this run's generated value; the fixed requirement is that an accepted name be listed). The denied-prefix create in the same check was correctly refused with ValidationException and the documented sentence, so the control create was reached and accepted.

## Steps to Reproduce
Replay nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected: create a bucket, put a bucket policy denying s3:PutObject under arn:aws:s3:::<bucket>/<prefix>/*, confirm the caller's own PutObject under <prefix> is AccessDenied, call nova-act CreateWorkflowDefinition with an exportConfig naming an unrelated open prefix (accepted), call it again with the denied prefix (refused ValidationException), then page ListWorkflowDefinitions and look for the accepted definition's name.
