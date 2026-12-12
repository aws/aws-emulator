Issue-Source: trace-sweep-divergence
Issue-Trace: asg-terminate-instance-xml-character-range
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: asg-terminate-instance-xml-character-range complete-lifecycle-action-name-length-edges complete-lifecycle-action-name-pattern-edges
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|TerminateInstanceInAutoScalingGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|CompleteLifecycleAction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Related: 20261209T103655Z-autoscaling-member-validation-ordered-after-state-lookup-yields-wrong.md
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: c2f67654aee5b734f347a5b741bfb2dc625065ab

# autoscaling: group-name validation runs after lifecycle/terminate state lookup

> _Note: this issue was identified against the code base at commit `c2f67654aee5b734f347a5b741bfb2dc625065ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TerminateInstanceInAutoScalingGroup

## Description
Three net-new causes share ONE defect: on TerminateInstanceInAutoScalingGroup and CompleteLifecycleAction the request's AutoScalingGroupName is never evaluated against its modeled constraints (character class, and ARN form for the ResourceName target) before the handler goes looking for state. The handler performs its lookup first, misses, and returns its own 'not found' / 'no active lifecycle action' prose — in one case under the wrong Error.Code — for a request AWS never admits at all.

Shared requirement. AWS validates every input member against the model and reports the FIRST failing member BEFORE any state resolution, so the existence of the group, the instance or a pending lifecycle action is irrelevant. A character-class failure is HTTP 400, Type=Sender, Code=ValidationError, Message="1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*". In that message the ONLY variable part is the member path (lower-camel wire name of the member that failed); '1 validation error detected: Value at ', ' failed to satisfy constraint: Member must satisfy regular expression pattern: ' and the printed character class are fixed text, the class is the model pattern body WITHOUT its ^...$ anchors, and the offending scalar value is NOT echoed.

Cause 1 of 3: TerminateInstanceInAutoScalingGroup with a control-character AutoScalingGroupName.
  AWS: Smithy (com.amazonaws.autoscaling#AutoScaling_2011_01_01) TerminateInstanceInAutoScalingGroup.AutoScalingGroupName -> XmlStringMaxLen255, @length(min:1,max:255), @pattern "^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*$"; a C0 control character is outside that class, so AWS answers 400 ValidationError with the template above and memberPath 'autoScalingGroupName'.
  Emulator: HTTP 400 with Code ValidationError but Message 'AutoScalingGroup name not found - null' — it skipped validation, attempted a group lookup and interpolated a null group into its own prose.
  Why: a client that distinguishes 'malformed request' from 'resource absent' is told the group does not exist, so provisioning/retry logic re-creates groups in response to what AWS calls a client validation fault; a client that surfaces the service's constraint to its user gets no member name and no pattern.
  Fix: the shared request-validation layer of the autoscaling query protocol, applied ahead of the TerminateInstanceInAutoScalingGroup handler's group/instance resolution.
  Traces: asg-terminate-instance-xml-character-range#task#3 (and task#4).

Cause 2 of 3: CompleteLifecycleAction with a malformed ARN-shaped AutoScalingGroupName (length edge).
  AWS: Smithy CompleteLifecycleAction.AutoScalingGroupName -> ResourceName, @length(min:1,max:1600) — the member accepts a group name OR a group ARN, and the model declares no dedicated client error for it (only ResourceContentionFault), so the error contract here is recorded behavior only: HTTP 400, Code=InvalidParameterValue, Message='Invalid ARN specified' (entirely fixed text — no request or state values appear in it). ARN parsing is part of admitting the request and therefore precedes any lifecycle-action lookup.
  Emulator: HTTP 400 with Code ValidationError and Message 'No active Lifecycle Action found with instance ID <instanceId>', where <instanceId> is the InstanceId value from the request — i.e. it never parsed the ARN and searched state instead.
  Why: Error.Code is the branch key of every SDK error handler, so InvalidParameterValue -> ValidationError sends the caller down the wrong handler, and the message tells it a lifecycle action is missing (a transient, state-dependent condition it will poll or retry) when the request is permanently malformed.
  Fix: CompleteLifecycleAction's input validation — parse/validate the ResourceName member before resolving the hook or the pending lifecycle action, and emit InvalidParameterValue/'Invalid ARN specified'.
  Traces: complete-lifecycle-action-name-length-edges#task#4.

Cause 3 of 3: CompleteLifecycleAction with a control-character AutoScalingGroupName (pattern edge).
  AWS: same ResourceName @pattern "^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*$" as Cause 1, so 400 ValidationError with the validation template and memberPath 'autoScalingGroupName'.
  Emulator: HTTP 400, Code ValidationError (correct) but Message 'No active Lifecycle Action found with instance ID <instanceId>' — the lifecycle-action lookup again runs ahead of member validation.
  Why: the response is indistinguishable from the legitimate 'no action pending' answer, so a caller waiting for a hook to arm keeps polling a request that can never succeed.
  Fix: same ordering fix inside CompleteLifecycleAction's validation; its state-miss branches should only be reachable for a well-formed group name.
  Traces: complete-lifecycle-action-name-pattern-edges#task#3.

Related open issues that do NOT carry these clusters' replay keys: 20261209T103655Z-autoscaling-member-validation-ordered-after-state-lookup-yields-wrong.md (its CompleteLifecycleAction cause is keyed on Error.Code alone and its TerminateInstanceInAutoScalingGroup cause is the instanceId member at task#1) and 20261209T103655Z-autoscaling-xmlstring-charset-validation-on-autoscalinggroupname-skipped-before-group.md (ten other write paths). The three causes here are reported un-owned by the replay and need their own gate.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (196 fixtures, 103 mismatched steps).

Cause 1 — asg-terminate-instance-xml-character-range#task#3 (affected: task#3, task#4), TerminateInstanceInAutoScalingGroup, expected 400 / actual 400: $.ErrorResponse.Error.Message expected "1 validation error detected: Value at 'autoScalingGroupName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*", got 'AutoScalingGroup name not found - null'.

Cause 2 — complete-lifecycle-action-name-length-edges#task#4, CompleteLifecycleAction, expected 400 / actual 400: $.ErrorResponse.Error.Code expected 'InvalidParameterValue', got 'ValidationError'; $.ErrorResponse.Error.Message expected 'Invalid ARN specified', got 'No active Lifecycle Action found with instance ID i-0123456789abcdef0' (the instance id is a per-request value filling the emulator's template, not part of the contract).

Cause 3 — complete-lifecycle-action-name-pattern-edges#task#3, CompleteLifecycleAction, expected 400 / actual 400: $.ErrorResponse.Error.Message expected the same '1 validation error detected: Value at \'autoScalingGroupName\' ...' pattern text, got 'No active Lifecycle Action found with instance ID i-0123456789abcdef0'.

Model: smithy_query query=operation, model_path=services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json -> TerminateInstanceInAutoScalingGroup.AutoScalingGroupName = XmlStringMaxLen255 {length 1..255, pattern ^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*$}; CompleteLifecycleAction.AutoScalingGroupName = ResourceName {length 1..1600, same pattern}, InstanceId = XmlStringMaxLen19; modeled errors: ResourceContentionFault (500), ScalingActivityInProgressFault (400) — no modeled validation error, so the 400 status, Code and Message of the refusals above are taken from the recorded responses.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture asg-terminate-instance-xml-character-range, step task#3 (TerminateInstanceInAutoScalingGroup with a C0 control character in AutoScalingGroupName): observe HTTP 400 with Error.Message 'AutoScalingGroup name not found - null' instead of the "1 validation error detected: Value at 'autoScalingGroupName' failed to satisfy constraint: Member must satisfy regular expression pattern: [...]" text. Step task#4 of the same fixture is the same cause.
2. Replay complete-lifecycle-action-name-length-edges, step task#4 (CompleteLifecycleAction with a malformed ARN-shaped group name): observe Error.Code 'ValidationError' + 'No active Lifecycle Action found with instance ID <id>' instead of Code 'InvalidParameterValue' + 'Invalid ARN specified'.
3. Replay complete-lifecycle-action-name-pattern-edges, step task#3 (CompleteLifecycleAction with a control-character group name): observe the same lifecycle-action-not-found message instead of the 'autoScalingGroupName' pattern ValidationError.
4. After the fix, all three steps must answer before any state lookup, so they must diverge identically whether or not the named group, instance or pending lifecycle action exists.
