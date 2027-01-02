Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__nova-act.workflow-management-calls-land-in-event-history
Issue-Key: cloudtrail__nova-act.workflow-management-calls-land-in-event-history|run#44|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Commit: a4a4f0dec165d5a06708afb97f7ba798710166b9

# cloudtrail__nova-act: no nova-act.amazonaws.com management event ever reaches CloudTrail event history, so the audit journey never completes

> _Note: this issue was identified against the code base at commit `a4a4f0dec165d5a06708afb97f7ba798710166b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
1 cause.

Cause 1 of 1: Nova Act API calls are never recorded as CloudTrail events, so LookupEvents with LookupAttributes EventSource=nova-act.amazonaws.com returns no record for any call in the window and a poll for them never terminates (the check is cut off by its 60s cap while still polling event history). Failing check: cloudtrail__nova-act.workflow-management-calls-land-in-event-history.

AWS: every Nova Act control-plane call (CreateWorkflowDefinition, GetWorkflowDefinition, ListWorkflowDefinitions, CreateWorkflowRun, GetWorkflowRun, ListWorkflowRuns, ListSessions, ListActs, DeleteWorkflowDefinition) is a management event delivered to CloudTrail event history within about 15 minutes of the call and readable through LookupEvents in the call's own Region (Nova Act is served from us-east-1). Each record carries eventSource "nova-act.amazonaws.com", eventName equal to the API operation, eventCategory "Management", managementEvent true, readOnly true for the reads and false for CreateWorkflowDefinition/DeleteWorkflowDefinition, awsRegion equal to the call's Region, recipientAccountId equal to the caller's account, and requestID equal to the request id the call answered with, so a client can join a call to its record. A refused call is recorded too, with errorCode/errorMessage set from the refusal — here a Get of a deleted definition is recorded with errorCode "ResourceNotFoundException" and errorMessage "Workflow definition not found" (fixed text; the record's requestParameters carry the workflowDefinitionName from the request). requestParameters must name the definition for the create/get/delete records, while the @sensitive description member (Smithy: GetWorkflowDefinitionResponse$description is sensitive, length 1..4000) must NOT appear in the CreateWorkflowDefinition record. CreateSession is a data event, so it must stay OUT of event history. Smithy (com.amazonaws.novaact): GetWorkflowDefinition is @readonly, DeleteWorkflowDefinition is @idempotent with SUCCESS_STATUS 202 and status DELETING; the record shape itself is recorded behavior only.

Emulator: no Nova Act handler writes any audit record at all — services/service-com-amazonaws-novaact-amazonnovaagentsdataplane/src/ops/create_workflow_definition.rs and .../delete_workflow_definition.rs only touch the nova-act store (state lock, complete_due_deletions, definition_mut) and never emit an event into CloudTrail state, and LookupEvents therefore answers an empty Events list for EventSource=nova-act.amazonaws.com forever. The check polls LookupEvents until its whole history budget elapses and is killed at the 60s cap, so none of the downstream assertions (record shape, read-only flags, the refused Get's errorCode/errorMessage, description redaction, CreateSession staying out) can even be reached.

Why: a client that audits Nova Act usage — who created or deleted a workflow definition, which reads were refused and why, whether a run or session was started — sees an empty event history and concludes nothing happened. Correlating a call's request id with its audit record, the basis of every attribution and forensics workflow, is impossible, and a poll for an expected record never completes instead of failing fast.

Fix: event emission from the Nova Act operation handlers (services/service-com-amazonaws-novaact-amazonnovaagentsdataplane/src/ops/*.rs) into the shared CloudTrail event store — one management record per control-plane call carrying eventSource/eventName/eventCategory/managementEvent/readOnly/awsRegion/recipientAccountId/requestID and, for refusals, errorCode and errorMessage — plus the CloudTrail LookupEvents read path over those records, and the data-event classification that keeps CreateSession out of event history.

Traces: cloudtrail__nova-act.workflow-management-calls-land-in-event-history

## Evidence
Expected: after the journey (create/get/list definition, create/get/list run, create session, list sessions, list acts, delete run, delete definition, Get of the deleted definition refused ResourceNotFoundException "Workflow definition not found"), LookupEvents with LookupAttributes EventSource=nova-act.amazonaws.com in us-east-1 returns one Management record per management call, keyed by the request id each call answered with, with readOnly false for CreateWorkflowDefinition/DeleteWorkflowDefinition and true for the reads, errorCode null on the successes and "ResourceNotFoundException"/"Workflow definition not found" on the refused Get, requestParameters naming the definition, the @sensitive description absent from the CreateWorkflowDefinition record, and the CreateSession request id absent (data event).
Actual: LookupEvents returns no nova-act.amazonaws.com record at all, so the poll for the wanted request ids never satisfies and the check is cut off: "Check timed out after 60.0s". The Nova Act handlers contain no audit-record emission, so no record is ever written for any operation.

## Steps to Reproduce
1. In us-east-1, call nova-act CreateWorkflowDefinition(name, description), GetWorkflowDefinition, ListWorkflowDefinitions, CreateWorkflowRun, GetWorkflowRun, ListWorkflowRuns, CreateSession, ListSessions, ListActs, DeleteWorkflowRun, DeleteWorkflowDefinition, recording each response's ResponseMetadata.RequestId.
2. Poll GetWorkflowDefinition on the deleted name until it is refused; note its request id, error code and message.
3. Poll cloudtrail LookupEvents (paginated) with LookupAttributes=[{EventSource: nova-act.amazonaws.com}] and StartTime just before the journey, parsing each event's CloudTrailEvent.
4. Expect one Management record per management call (and no record for CreateSession); observe zero records from nova-act.amazonaws.com, so the poll never completes.
