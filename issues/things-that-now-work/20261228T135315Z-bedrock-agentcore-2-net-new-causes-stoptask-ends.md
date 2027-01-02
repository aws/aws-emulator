Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.code-interpreter-stop-task-never-issued-task-id-rejected bedrock-agentcore.session-storage-directory-depth-over-200-levels-rejected
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.code-interpreter-stop-task-never-issued-task-id-rejected|run#30|AssertionError|assert (ended["taskStatus"], ended.get("exitCode")) == ("failed", 137), (
Issue-Key: bedrock-agentcore.session-storage-directory-depth-over-200-levels-rejected|_retire#16|AssertionError|assert _runtime_gone(control, runtime_id, budget), (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 94cf1e890dac329945d8b22dacccba0af04b1301

# bedrock-agentcore: 2 net-new causes — stopTask ends a running task as 'canceled' with no exitCode instead of 'failed'/137, and DeleteAgentRuntime never retires a code-package runtime

> _Note: this issue was identified against the code base at commit `94cf1e890dac329945d8b22dacccba0af04b1301`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeCodeInterpreter

## Description
Two independent root causes in the bedrock-agentcore data plane, both grounded in failing behavioral checks. A fixer must close BOTH before submitting.

=== Cause 1 of 2: a code-interpreter task killed by the stopTask tool settles as taskStatus 'canceled' with no exitCode, where AWS settles it as 'failed' with exitCode 137. Failing check id for this cause: bedrock-agentcore.code-interpreter-stop-task-never-issued-task-id-rejected.

AWS: Smithy (com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore) — InvokeCodeInterpreter is @http(POST /code-interpreters/{codeInterpreterIdentifier}/tools/invoke, code 200) with name targeting the enum ToolName (executeCode | executeCommand | readFiles | listFiles | removeFiles | writeFiles | startCommandExecution | getTask | stopTask). A tool result's structuredContent is ToolResultStructuredContent {taskId, taskStatus (enum TaskStatus: submitted | working | completed | canceled | failed), stdout, stderr, exitCode (Integer), executionTime}. The model therefore carries BOTH a 'canceled' and a 'failed' status and an exitCode member, but does not state which a stopped task takes; recorded behavior only for the choice: a long-running shell chain started with startCommandExecution and then ended by stopTask with its own taskId is reported by getTask as taskStatus 'failed' with exitCode 137 — the shell of the chain is terminated with SIGKILL (128+9), so the task is reported as a failed execution carrying that process exit code, and the file the chain would have written after its sleep does not exist. 'canceled' is the status for a task that never ran to the point of producing a process exit.

Emulator: the refusal half of the check passes (stopTask and getTask on a never-issued task id both answer isError with 'Error executing tool stop_task: Task not found: <taskId>' / 'Error executing tool get_task: Task not found: <taskId>', and the untouched survivor task reaches 'completed' with exitCode 0 and writes its file). The divergence is the stopped task's terminal report: getTask on the stopped twin returns structuredContent {'taskStatus': 'canceled', 'stdout': '', 'stderr': ''} — the status is 'canceled' rather than 'failed' and exitCode is ABSENT entirely rather than 137.

Why: a client that classifies tasks by (taskStatus, exitCode) — retry logic, CI step reporting, an agent loop that distinguishes 'was never run' from 'was killed mid-run' — misclassifies every stopped task, and any code reading structuredContent['exitCode'] of a stopped task raises KeyError/None against the emulator while it gets an integer against AWS.

Fix: the stopTask path of the code-interpreter task state machine behind InvokeCodeInterpreter (the handler/state that records a task's terminal status) and the serializer that fills ToolResultStructuredContent for getTask: a task stopped while 'working' must settle 'failed' with exitCode 137 (the signal-derived exit code of the killed process), not 'canceled' with no exitCode.

Traces: bedrock-agentcore.code-interpreter-stop-task-never-issued-task-id-rejected (all stopTask/getTask refusal assertions and the survivor task's completion pass; the failure is the stopped twin's terminal report).

=== Cause 2 of 2: DeleteAgentRuntime does not retire a code-package (agentRuntimeArtifact.codeConfiguration) agent runtime — GetAgentRuntime keeps answering 200 with the runtime after the delete is accepted, and the runtime's create/settle phase consumes the caller's whole budget. Failing check id for this cause: bedrock-agentcore.session-storage-directory-depth-over-200-levels-rejected.

This is the same defect the open issue 20261227T012210Z-bedrock-agentcore-deleteagentruntime-does-not-retire-a-code.md describes, but that issue carries only the replay key of bedrock-agentcore.session-storage-filename-over-255-bytes-rejected, so it does not cover this check; it is filed here so the depth check is re-replayed too (see also the open issue 20261226T044405Z-bedrock-agentcore-a-code-package-codeconfiguration-agent-runtime.md for the mirror-image creation-side problem).

AWS: Smithy (bedrock-agentcore-control) — DeleteAgentRuntime is @http(code 202, DELETE /runtimes/{agentRuntimeId}/) @idempotent and returns a required status targeting AgentRuntimeStatus (CREATING | CREATE_FAILED | UPDATING | UPDATE_FAILED | READY | DELETING | DELETE_FAILED); GetAgentRuntime is @http(code 200, GET /runtimes/{agentRuntimeId}/) @readonly and models ResourceNotFoundException (httpError 404). Deletion is asynchronous and CONVERGES: after the 202 a caller polling GetAgentRuntime sees 'DELETING' for a bounded window and then receives HTTP 404 with error code ResourceNotFoundException — fixed text of that error class, with the resource identifier taken from the request as its variable part. DELETING is transient, never a resting state.

Emulator: the whole functional body of the check passes — mkdir -p of 200 nested directories under the session-storage mount returns exitCode 0/COMPLETED, the 201st level is refused with a non-zero exit and 'No space left on device' on stderr, and /tmp still creates 201 levels. What never settles is the lifecycle: the read taken immediately after delete_agent_runtime(agentRuntimeId=<id>) still returns the runtime instead of ResourceNotFoundException, and the create/settle and command phases have already consumed the run budget, so the teardown budget computes to 0 s and the check fails with 'AssertionError: the runtime was still readable 0 s after its delete'. Hypothesis: the stored runtime record is never advanced through DELETING to removal.

Why: a client following the documented lifecycle — DELETE, then poll GetAgentRuntime until 404 ResourceNotFoundException before tearing down the execution role, package bucket and log group the runtime used — never terminates; orchestration that reclaims a runtime name or cleans up its dependencies hangs or leaks, and no terminal status ever distinguishes 'still deleting' from 'stuck'.

Fix: the agent-runtime lifecycle state machine behind DeleteAgentRuntime in bedrock-agentcore-control and the state GetAgentRuntime reads — mark the record DELETING, answer 202 with that status, drive it to removal (or DELETE_FAILED with failureReason) in bounded time, and have GetAgentRuntime serve 404 ResourceNotFoundException for the removed id; bound the CREATING -> READY transition likewise.

Traces: bedrock-agentcore.session-storage-directory-depth-over-200-levels-rejected (every session-storage assertion passes; the failure is the post-delete read in _retire).

## Evidence
Cause 1 — bedrock-agentcore.code-interpreter-stop-task-never-issued-task-id-rejected
Expected (AWS, recorded behavior): after InvokeCodeInterpreter(name='stopTask', arguments={'taskId': <the task's own id>}) succeeds, getTask on that id reports structuredContent with taskStatus 'failed' and exitCode 137, and the file the killed chain would have written is absent.
Actual (emulator): getTask reports {'taskStatus': 'canceled', 'stdout': '', 'stderr': ''} — no exitCode member at all.
  AssertionError: the twin stopped by its own id ended {'taskStatus': 'canceled', 'stdout': '', 'stderr': ''}, expected failed with exit code 137
  (check_bedrock_agentcore_code_interpreter_stop_task_never_issued_task_id_rejected.py line 118, in run)
Passing in the same check (so not part of this cause): stopTask/getTask on a never-issued task id answer isError with 'Error executing tool stop_task: Task not found: <id>' and 'Error executing tool get_task: Task not found: <id>'; the untouched survivor task ends ('completed', 0) and its file holds its stamp.

Cause 2 — bedrock-agentcore.session-storage-directory-depth-over-200-levels-rejected
Expected (AWS): DeleteAgentRuntime answers 202 with status 'DELETING'; polling GetAgentRuntime(agentRuntimeId=<id>) yields 'DELETING' for a bounded window and then HTTP 404 error code ResourceNotFoundException for that id.
Actual (emulator): the GetAgentRuntime issued right after the accepted delete still answers 200 with the runtime; no 404 ResourceNotFoundException is ever served, and the create/settle phase leaves 0 s of teardown budget.
  AssertionError: the runtime was still readable 0 s after its delete
  (check_bedrock_agentcore_session_storage_directory_depth_over_200_levels_rejected.py line 260, in run -> line 209, in _retire -> _runtime_gone -> control.get_agent_runtime)
Passing in the same check: mkdir -p of 200 levels under /mnt/ws -> exitCode 0/COMPLETED; mkdir of level 201 -> non-zero exit with 'No space left on device' on stderr; /tmp creates 201 levels.

## Steps to Reproduce
Cause 1:
1. bedrock-agentcore StartCodeInterpreterSession(codeInterpreterIdentifier='aws.codeinterpreter.v1', sessionTimeoutSeconds=900).
2. InvokeCodeInterpreter(name='startCommandExecution', arguments={'command': "sleep 300 && printf x > twin.txt"}); note structuredContent.taskId.
3. Poll InvokeCodeInterpreter(name='getTask', arguments={'taskId': <taskId>}) until taskStatus == 'working'.
4. InvokeCodeInterpreter(name='stopTask', arguments={'taskId': <taskId>}) — it must succeed.
5. Poll getTask until the task settles.
   Expected: taskStatus 'failed' with exitCode 137; readFiles of twin.txt is an error (the file was never written).
   Actual: taskStatus 'canceled' with no exitCode member.

Cause 2:
1. Put a zip containing a single-file HTTP agent (200 on GET /ping, 200 JSON on POST) in S3 at code/agent.zip and create an IAM role trusted by bedrock-agentcore.amazonaws.com with s3:GetObject on it and logs write permissions on /aws/bedrock-agentcore/*.
2. bedrock-agentcore-control CreateAgentRuntime with agentRuntimeArtifact={'codeConfiguration':{'code':{'s3':{'bucket':<bucket>,'prefix':'code/agent.zip'}},'runtime':'PYTHON_3_13','entryPoint':['main.py']}}, networkConfiguration={'networkMode':'PUBLIC'}, protocolConfiguration={'serverProtocol':'HTTP'}, filesystemConfigurations=[{'sessionStorage':{'mountPath':'/mnt/ws'}}]; poll GetAgentRuntime until READY.
3. Run InvokeAgentRuntimeCommand in a session (e.g. mkdir -p of 200 nested dirs under /mnt/ws), then StopRuntimeSession.
4. DeleteAgentRuntime(agentRuntimeId=<id>) and poll GetAgentRuntime(agentRuntimeId=<id>).
   Expected: 202 with status 'DELETING', then HTTP 404 ResourceNotFoundException within the deletion window.
   Actual: GetAgentRuntime keeps answering 200 with the runtime indefinitely.
