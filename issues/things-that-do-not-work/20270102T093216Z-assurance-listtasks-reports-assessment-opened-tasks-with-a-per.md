Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: assurance.assessment-gap-lists-open-task-in-project
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance.assessment-gap-lists-open-task-in-project|run#8|AssertionError|assert got == want, f"task summary fields were {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 80f45c04fa34a44b8ff255aed1bf6d8f4da4dc22

# ListTasks reports assessment-opened tasks with a per-requirement taskId, no priority and a service-hostname createdBy

> _Note: this issue was identified against the code base at commit `80f45c04fa34a44b8ff255aed1bf6d8f4da4dc22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTasks

## Description
An assessment of a `document`-workflow leaf control that the project holds no evidence for opens one remediation task in the project, and `ListTasks` reports it as a `TaskSummary`. Three of that summary's members diverge from AWS. All three are produced where the settling of a due assessment mints the `Task` record (services/service-com-amazonaws-assurance-assurance/src/state/assessments.rs, the `project.tasks.entry(...).or_insert_with(|| Task { ... })` block around lines 645-674, plus `remediation_task_id`/`remediation_task_title` around lines 145-153 and 506-510), and they are surfaced unchanged by `ListTasks` (services/service-com-amazonaws-assurance-assurance/src/ops/list_tasks.rs:222 via `crate::state::tasks::page_of_tasks`). They are three independent causes and each must be closed.

Cause 1 of 3 — taskId of a document control's remediation task.
AWS: recorded behavior only. The Smithy model constrains `TaskSummary$taskId` only as `TaskId` (@required, len 1..256, pattern ^[a-zA-Z0-9][a-zA-Z0-9._()-]*$) and says nothing about how an assessment derives it; `Requirement` documents only that "findings, assessment results, and remediation tasks reference the requirement by id". The recording shows that for a control whose `workflowType` is `document`, the gap the assessment finds opens a SINGLE task for the control whose id is the control identifier followed by the literal suffix `-DOC` — fixed text `-DOC`, variable part the request's `controlId`. With `controlId` = `RET-1` that is `RET-1-DOC`.
Emulator: the task is named per REQUIREMENT, from the stored requirement identifier, yielding `RET-1-R1` (`controlId` joined to the requirement's `id`) instead of `RET-1-DOC`.
Why: `taskId` is the handle a client addresses a task by — `GetTask`, `UpdateTask` and the `task-id` `ListTasks` filter all take it, and a `RequirementStatus$taskId` cross-reference resolves through it. A client that recorded or derived the AWS id addresses a task that does not exist here and gets `ResourceNotFoundException`, and one that reads the emulator's id writes it back to AWS and misses.
Fix: the remediation-task identity in the assessment state (`remediation_task_id` and its call site in src/state/assessments.rs), which must key a document-workflow control's task on the control rather than on each requirement.
Traces: assurance.assessment-gap-lists-open-task-in-project.

Cause 2 of 3 — priority is omitted from an assessment-opened task.
AWS: recorded behavior only. `TaskSummary$priority` targets the `TaskPriority` enum (HIGH | MEDIUM | LOW); the model declares no default and documents it only as "the relative priority of the item". The recording shows an assessment-opened task for an unmet document requirement arrives with `priority` = `HIGH`.
Emulator: `priority` is `None` — the member is absent from the summary. src/state/assessments.rs sets `priority: None` on the minted `Task` with the comment that neither a deadline nor a priority "is a value an assessment decides".
Why: a caller cannot triage open remediation work. Worse, `ListTasks` filtering is exact-equality on the task record, so a `priority` criterion of `HIGH` selects nothing: the check's `status OPEN|PENDING` + `priority HIGH` query returns an empty list where AWS returns the task, so a console or script that lists high-priority gaps reports none.
Fix: the assessment's task-opening state (src/state/assessments.rs), which must assign the priority AWS assigns a newly opened remediation task rather than leaving the member unset.
Traces: assurance.assessment-gap-lists-open-task-in-project.

Cause 3 of 3 — createdBy carries a service hostname instead of the service's principal name.
AWS: recorded behavior only. `TaskSummary$createdBy` is documented as "the identity of the principal who created the task" (target `String`, no constraints). For a task the service itself opened from an assessment, the recording shows the literal value `Assurance` — fixed text, no variable part.
Emulator: `created_by` is set to `crate::state::SERVICE_PRINCIPAL`, serialized as `assurance.amazonaws.com`.
Why: `createdBy` is how a client distinguishes service-authored remediation tasks from operator-authored ones; any equality test, grouping or display keyed on the AWS value misclassifies every emulator task, and the value is not even in the same vocabulary (a service principal hostname vs. a service name).
Fix: the value the assessment state stamps on a task it opens (src/state/assessments.rs, the `created_by` initializer), not the serializer.
Traces: assurance.assessment-gap-lists-open-task-in-project.

## Evidence
Check assurance.assessment-gap-lists-open-task-in-project builds a single-account environment, a project, and a published one-control framework whose leaf control `RET-1` has `workflowType="document"` and one requirement `R1`, enables it for the project, starts an assessment of `RET-1`, waits for it to settle to NEEDS_ATTENTION, then calls ListTasks for the project.

Expected (AWS): the project lists exactly one task with
  {'environment': <environment id>, 'project': <project>, 'framework': <framework>, 'frameworkVersion': '1.0', 'controlId': 'RET-1', 'taskId': 'RET-1-DOC', 'status': 'OPEN', 'priority': 'HIGH', 'createdBy': 'Assurance'}

Actual (emulator):
  {'environment': <same>, 'project': <same>, 'framework': <same>, 'frameworkVersion': '1.0', 'controlId': 'RET-1', 'taskId': 'RET-1-R1', 'status': 'OPEN', 'priority': None, 'createdBy': 'assurance.amazonaws.com'}

AssertionError: task summary fields were {... 'taskId': 'RET-1-R1', 'priority': None, 'createdBy': 'assurance.amazonaws.com'}, expected {... 'taskId': 'RET-1-DOC', 'priority': 'HIGH', 'createdBy': 'Assurance'}

The environment, project, framework, frameworkVersion, controlId and status members agree; only taskId, priority and createdBy diverge. HTTP status is 200 in both cases — this is a response-content divergence, not a refusal. Because the summary's priority is unset, the downstream ListTasks assertions in the same check (filters status OPEN|PENDING + priority HIGH expecting exactly this task) also cannot pass.

## Steps to Reproduce
1. CreateEnvironment (environmentScope=SINGLE_ACCOUNT) and capture environmentArn.
2. CreateProject in that environment.
3. CreateFramework <fw>/1.0, CreateControlGroup controlId=RET, CreateControl controlId=RET-1 parentControlId=RET with requirements=[{id: R1, description: ...}] and workflowType="document".
4. PublishFramework, then EnableFramework for the project with assessmentMode=CONTINUOUS.
5. StartAssessment for environmentArn/project/framework/frameworkVersion/controlId=RET-1 and poll GetAssessment until status leaves SCHEDULED/IN_PROGRESS (it settles to NEEDS_ATTENTION, correctly, since the document control has no evidence).
6. ListTasks(environmentArn, project) and read the single TaskSummary: taskId is 'RET-1-R1' instead of 'RET-1-DOC', priority is absent instead of 'HIGH', createdBy is 'assurance.amazonaws.com' instead of 'Assurance'.
7. ListTasks(environmentArn, project, filters=[{name: 'status', values: ['OPEN','PENDING']}, {name: 'priority', values: ['HIGH']}]) returns an empty list instead of that task.
