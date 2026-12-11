Issue-Source: trace-sweep-divergence
Issue-Trace: delete-function-event-invoke-config-name-and-qualifier-length-edges
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: delete-function-event-invoke-config-name-and-qualifier-length-edges delete-function-event-invoke-config-name-and-qualifier-pattern-edges lambda-get-event-invoke-config-length-edges lambda-get-event-invoke-config-pattern-edges delete-function-url-config-missing-config-alias-and-function-refusals get-function-url-config-name-and-qualifier-length-edges get-function-url-config-name-and-qualifier-pattern-edges function-recursion-config-rejections recursion-config-put-name-length-edge recursion-config-put-target-refusals get-function-configuration-name-and-qualifier-pattern-edges lambda-get-runtime-management-config-pattern-edges
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|DeleteFunctionEventInvokeConfig|4xx->4xx|$.Message
Issue-Key: lambda|GetFunctionEventInvokeConfig|4xx->4xx|$.Message
Issue-Key: lambda|DeleteFunctionUrlConfig|4xx->4xx|$.Message
Issue-Key: lambda|GetFunctionUrlConfig|4xx->4xx|$.Message
Issue-Key: lambda|PutFunctionRecursionConfig|4xx->4xx|$.Message
Issue-Key: lambda|GetFunctionConfiguration|4xx->4xx|$.Message
Issue-Key: lambda|GetRuntimeManagementConfig|4xx->4xx|$.Message
Issue-Commit: b88c501d2e4ace193dcff54041fddbba70b62bdd

# Lambda ResourceNotFoundException messages are the emulator's own text (7 causes)

> _Note: this issue was identified against the code base at commit `b88c501d2e4ace193dcff54041fddbba70b62bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteFunctionEventInvokeConfig

## Description
Seven net-new root causes: the HTTP status (404) and the error class (ResourceNotFoundException) are right, but each of these operations emits a message AWS does not use for that error. AWS's 404 message text is per-operation, and in several cases it is deliberately NOT a 'function not found' message.

Cause 1 of 7: DeleteFunctionEventInvokeConfig reports the function as absent instead of reporting the missing event-invoke config.
AWS: when the function exists but has no event-invoke configuration, the 404 body is {"Type":"User","Message":"The function <function ARN>:<qualifier> doesn't have an EventInvokeConfig"}. The fixed text is "The function " ... " doesn't have an EventInvokeConfig"; the variable part is the resolved function ARN plus the qualifier being addressed ($LATEST when none was given) (Smithy: DeleteFunctionEventInvokeConfig errors ResourceNotFoundException httpError 404).
Emulator: 404 with Message "The function doesn't exist." - neither AWS's sentence nor the addressed ARN.
Why: a caller cannot tell 'no config on this function' from 'no such function', which is exactly the distinction this message carries, and nothing in the body names the resource.
Fix: the not-found message in the DeleteFunctionEventInvokeConfig handler.
Traces: delete-function-event-invoke-config-name-and-qualifier-length-edges#task#1 (5 steps clustered, also delete-function-event-invoke-config-name-and-qualifier-pattern-edges)

Cause 2 of 7: GetFunctionEventInvokeConfig, same defect.
AWS: "The function <function ARN>:<qualifier> doesn't have an EventInvokeConfig" (as Cause 1).
Emulator: "The function doesn't exist."
Why: as Cause 1.
Fix: the not-found message in the GetFunctionEventInvokeConfig handler.
Traces: lambda-get-event-invoke-config-length-edges#task#2 (4 steps clustered, also lambda-get-event-invoke-config-pattern-edges)

Cause 3 of 7: DeleteFunctionUrlConfig's 404 names the function instead of using AWS's generic text.
AWS: body Message is the fixed sentence "The resource you requested does not exist." with no variable parts (Smithy: DeleteFunctionUrlConfig errors ResourceNotFoundException httpError 404).
Emulator: "Function not found: <function ARN>:<qualifier>".
Why: the message differs from AWS's wording for this error class; a caller that distinguishes the url-config 404 from a function 404 by message text draws the wrong conclusion.
Fix: the not-found message in the DeleteFunctionUrlConfig handler.
Traces: delete-function-url-config-missing-config-alias-and-function-refusals#task#7 (2 steps clustered)

Cause 4 of 7: GetFunctionUrlConfig, same defect as Cause 3.
AWS: "The resource you requested does not exist."
Emulator: "Function not found: <function ARN>:<qualifier>".
Why: as Cause 3.
Fix: the not-found message in the GetFunctionUrlConfig handler.
Traces: get-function-url-config-name-and-qualifier-length-edges#task#1 (5 steps clustered, also get-function-url-config-name-and-qualifier-pattern-edges)

Cause 5 of 7: PutFunctionRecursionConfig, same defect as Cause 3.
AWS: "The resource you requested does not exist." (Smithy: PutFunctionRecursionConfig errors ResourceNotFoundException httpError 404).
Emulator: "Function not found: <function ARN>".
Why: as Cause 3.
Fix: the not-found message in the PutFunctionRecursionConfig handler.
Traces: function-recursion-config-rejections#task#5 (4 steps clustered, also recursion-config-put-name-length-edge, recursion-config-put-target-refusals)

Cause 6 of 7: GetFunctionConfiguration's 404 message omits the qualifier it resolved.
AWS: "Function not found: <function ARN>:<qualifier>" - the fixed text is "Function not found: " and the variable part is the fully qualified ARN the request resolved to, which always carries the qualifier, defaulting to $LATEST (Smithy: GetFunctionConfiguration errors ResourceNotFoundException httpError 404).
Emulator: "Function not found: <function ARN>" with no ':$LATEST' suffix.
Why: the message no longer states which version/alias was looked up, so a caller debugging an alias-vs-$LATEST mistake cannot see it from the error.
Fix: the ARN rendering in the GetFunctionConfiguration not-found path.
Traces: get-function-configuration-name-and-qualifier-pattern-edges#task#6

Cause 7 of 7: GetRuntimeManagementConfig, same defect as Cause 6.
AWS: "Function not found: <function ARN>:$LATEST".
Emulator: "Function not found: <function ARN>".
Why: as Cause 6.
Fix: the ARN rendering in the GetRuntimeManagementConfig not-found path.
Traces: lambda-get-runtime-management-config-pattern-edges#task#3

## Evidence
Cause 1: $.Message expected "The function arn:aws:lambda:<region>:<account>:function:<name>:$LATEST doesn't have an EventInvokeConfig", got "The function doesn't exist." (status 404 on both sides).
Cause 2: $.Message expected "The function arn:aws:lambda:<region>:<account>:function:<name>:$LATEST doesn't have an EventInvokeConfig", got "The function doesn't exist."
Cause 3: $.Message expected 'The resource you requested does not exist.', got 'Function not found: arn:aws:lambda:<region>:<account>:function:<name>:<alias>'.
Cause 4: $.Message expected 'The resource you requested does not exist.', got 'Function not found: arn:aws:lambda:<region>:<account>:function:<name>:<qualifier>'.
Cause 5: $.Message expected 'The resource you requested does not exist.', got 'Function not found: arn:aws:lambda:<region>:<account>:function:<name>'.
Cause 6: $.Message expected 'Function not found: arn:aws:lambda:<region>:<account>:function:<name>:$LATEST', got the same string without ':$LATEST'.
Cause 7: identical shape to Cause 6 on GetRuntimeManagementConfig.

## Steps to Reproduce
Replay simparity-wire-aws-v1 and inspect the listed steps. By hand, against an existing function with no event-invoke config / no url config:
1. GetFunctionEventInvokeConfig and DeleteFunctionEventInvokeConfig -> 404 "The function <arn>:$LATEST doesn't have an EventInvokeConfig".
2. GetFunctionUrlConfig and DeleteFunctionUrlConfig for an absent url config -> 404 'The resource you requested does not exist.'
3. PutFunctionRecursionConfig on an absent function -> 404 'The resource you requested does not exist.'
4. GetFunctionConfiguration and GetRuntimeManagementConfig on an absent function -> 404 'Function not found: <arn>:$LATEST'.
