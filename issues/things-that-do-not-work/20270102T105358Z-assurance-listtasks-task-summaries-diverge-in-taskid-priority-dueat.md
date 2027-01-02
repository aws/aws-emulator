Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-assessment-task-update-and-history
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-assessment-task-update-and-history
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|ListTasks|2xx->2xx|$.tasks[*].createdBy
Issue-Key: assurance|ListTasks|2xx->2xx|$.tasks[*].dueAt
Issue-Key: assurance|ListTasks|2xx->2xx|$.tasks[*].priority
Issue-Key: assurance|ListTasks|2xx->2xx|$.tasks[*].taskId
Issue-Key: assurance|ListTasks|2xx->2xx|$.tasks[*]
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: a0a6bbc6364fdfb16a9dc2f9444856342149b14f

# ListTasks task summaries diverge in taskId, priority, dueAt and createdBy

> _Note: this issue was identified against the code base at commit `a0a6bbc6364fdfb16a9dc2f9444856342149b14f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTasks

## Description
Replaying the wire fixture assurance-assessment-task-update-and-history against the emulator shows ListTasks serving a TaskSummary for an assessment-opened remediation task whose identity and scheduling members do not match AWS, and then continuing to serve that task after the fixture's update/close sequence has removed it from the AWS listing. Two independent causes; both must be closed.

Cause 1 of 2 - the TaskSummary of an assessment-opened remediation task carries the wrong taskId and omits priority and dueAt, and its createdBy is a service hostname (fixture assurance-assessment-task-update-and-history, step task#10, HTTP 200 vs 200).
AWS: recorded behavior only for the values; the model constrains the members but does not derive them. Smithy: ListTasks output TaskSummaryList of TaskSummary; TaskSummary$taskId (@required, TaskId, @length 1..256, @pattern ^[a-zA-Z0-9][a-zA-Z0-9._()-]*$, doc "The identifier of the task"); TaskSummary$priority (TaskPriority enum HIGH|MEDIUM|LOW, no modeled default, doc "The relative priority of the item"); TaskSummary$dueAt (Timestamp, doc "The deadline for the task"); TaskSummary$createdBy (String, doc "The identity of the principal who created the task"). The recording shows that for a leaf control whose workflowType is document, the assessment opens ONE task for the CONTROL, whose id is the request's controlId followed by the fixed literal suffix -DOC (variable part: the controlId from the request; with controlId RET-1 that is RET-1-DOC); that the task arrives with priority HIGH and with dueAt present (a deadline timestamp - its value is per-run and not asserted, only its presence); and that createdBy for a task the service itself opened is the fixed service name Assurance, with no variable part and no hostname.
Emulator: the summary comes back as taskId RET-1-R1 - the control id joined to the stored requirement id, i.e. one task per REQUIREMENT rather than one per control - with priority absent, dueAt absent, and createdBy 'assurance.amazonaws.com'. Replay detail: "$.tasks[0].taskId: value_mismatch (expected 'RET-1-DOC', got 'RET-1-R1'); $.tasks[0].priority: missing (expected 'HIGH', got None); $.tasks[0].dueAt: missing (expected '<shaped-not-asserted>', got None); $.tasks[0].createdBy: value_mismatch (expected 'Assurance', got 'assurance.amazonaws.com')".
Why: taskId is the handle every task-addressing call takes - GetTask, UpdateTask and the ListTasks task-id filter - and RequirementStatus$taskId cross-references resolve through it, so a client that recorded or derived the AWS id addresses a task that does not exist here, and one that reads the emulator's id writes it back to AWS and misses. With priority unset, any ListTasks priority filter of HIGH selects nothing, so a console or script that lists high-priority remediation work reports none; with dueAt unset a client cannot order or escalate by deadline. createdBy in a different vocabulary (a service-principal hostname instead of the service name) misclassifies every service-authored task for any equality test, grouping or display.
Fix: the assessment's task-opening state for the assurance crate - the remediation-task identity and the initial priority/dueAt/created_by stamped on the Task the settling assessment mints - not the ListTasks serializer, which passes the stored record through unchanged. The open behavioral issue 20270102T093216Z-assurance-listtasks-reports-assessment-opened-tasks-with-a-per.md describes the taskId/priority/createdBy facets from a behavioral check and cites services/service-com-amazonaws-assurance-assurance/src/state/assessments.rs (the project.tasks.entry(..).or_insert_with(|| Task { .. }) block and remediation_task_id) and src/ops/list_tasks.rs; it carries no wire replay key, it does not cover the missing dueAt, and this wire step is not owned by it, so it is filed here with its own replay binding.
Traces: assurance-assessment-task-update-and-history#task#10.

Cause 2 of 2 - after the fixture's task update/history sequence, ListTasks still reports the assessment-opened task, and the leaked summary still carries the AWS service hostname (fixture assurance-assessment-task-update-and-history, step task#16, HTTP 200 vs 200).
AWS: recorded behavior only. At this point in the recorded interaction - after the task has been updated through its lifecycle and the listing is taken again - AWS returns an EMPTY tasks list for the project selection: there is no tasks[0]. Smithy: ListTasksOutput$tasks is @required with @length max 1000, so an empty list is a well-formed response; TaskSummary$createdBy is the creating principal's identity.
Emulator: the listing still contains one element, {environment, project, framework, frameworkVersion, controlId: RET-1, taskId: RET-1-R1, title: "Remediate requirement RET-1-R1", status: OPEN, createdBy: assurance.amazonaws.com}. Replay detail: "$.tasks[0]: extra (expected None, got {...'taskId': 'RET-1-R1', 'status': 'OPEN', 'createdBy': 'assurance.amazonaws.com'})" plus "$.tasks[0].createdBy: host_not_own (expected None, got 'assurance.amazonaws.com')" - the emulator emits a hostname it does not own in a response body, announcing an address other than the one it is reached on.
Hypothesis: the task is still OPEN and still listed because the emulator minted it under a per-requirement id (Cause 1), so the recorded update/close addressed to the control-scoped task never reached this record and the selection the step makes still matches it.
Why: a client driving the documented remediation lifecycle sees work it already closed come back as OPEN, so task counts, gap dashboards and "is this project clean" gates never converge; and the embedded amazonaws.com hostname makes a client resolve or display a real AWS endpoint instead of the emulator it is talking to.
Fix: the task lifecycle and listing-selection state in the assurance crate - the UpdateTask write path must reach the record that the assessment opened and ListTasks must honour the resulting lifecycle state for this selection - together with the created_by value so no response body carries a foreign hostname.
Traces: assurance-assessment-task-update-and-history#task#16.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 975 steps, score 78.9%).

Cause 1 - fixture assurance-assessment-task-update-and-history, step task#10, operation ListTasks, verdict mismatch, expected_status 200, actual_status 200, affected_count 1:
  $.tasks[0].taskId: value_mismatch (expected 'RET-1-DOC', got 'RET-1-R1')
  $.tasks[0].priority: missing (expected 'HIGH', got None)
  $.tasks[0].dueAt: missing (expected '<shaped-not-asserted>', got None)
  $.tasks[0].createdBy: value_mismatch (expected 'Assurance', got 'assurance.amazonaws.com')
All other summary members (environment, project, framework, frameworkVersion, controlId, title, status) agree; this is a response-content divergence, not a refusal.

Cause 2 - same fixture, step task#16, operation ListTasks, verdict mismatch, expected_status 200, actual_status 200, affected_count 1:
  $.tasks[0]: extra (expected None, got {'environment': <environment id>, 'project': <project>, 'framework': <framework>, 'frameworkVersion': '1.0', 'controlId': 'RET-1', 'taskId': 'RET-1-R1', 'title': 'Remediate requirement RET-1-R1', 'status': 'OPEN', 'createdBy': 'assurance.amazonaws.com'})
  $.tasks[0].createdBy: host_not_own (expected None, got 'assurance.amazonaws.com')
AWS returned an empty tasks list at this step; the emulator returned one still-OPEN task.

Model evidence (services/service-com-amazonaws-assurance-assurance/smithy-model/com-amazonaws-assurance-assurance.json): ListTasks -> ListTasksOutput{tasks: TaskSummaryList @required @length max 1000, nextToken}; TaskSummary{taskId @required TaskId @length 1..256 @pattern ^[a-zA-Z0-9][a-zA-Z0-9._()-]*$, priority TaskPriority enum HIGH|MEDIUM|LOW, dueAt Timestamp, createdBy String "The identity of the principal who created the task"}; UpdateTask takes environmentArn/project/framework/frameworkVersion/controlId/taskId (@required) plus status/dueAt/priority and returns Task.

Per-run values (environment id, project and framework names, the deadline timestamp, request ids) are not part of the requirement; the fixed text is the -DOC taskId suffix, the HIGH priority, the presence of dueAt, and the literal createdBy value Assurance.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture assurance-assessment-task-update-and-history up to step task#10. The fixture creates a SINGLE_ACCOUNT environment and a project, publishes a one-control framework whose leaf control RET-1 has workflowType=document and one requirement R1, enables it for the project, starts an assessment of RET-1 and lets it settle, then calls ListTasks(environmentArn, project). Read the single TaskSummary: taskId is 'RET-1-R1' instead of 'RET-1-DOC', priority is absent instead of 'HIGH', dueAt is absent instead of a deadline timestamp, and createdBy is 'assurance.amazonaws.com' instead of 'Assurance'.
3. Cause 2: continue the same fixture through its UpdateTask/task-history steps to step task#16 and call ListTasks for the same selection. AWS returns tasks: []; the emulator returns one element with taskId 'RET-1-R1', status 'OPEN' and createdBy 'assurance.amazonaws.com'.
4. Re-replay assurance-assessment-task-update-and-history#task#10 and assurance-assessment-task-update-and-history#task#16 to confirm a fix; both must pass.
