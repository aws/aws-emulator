Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.invoke-recursion-depth-exceeded-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.invoke-recursion-depth-exceeded-rejected|_metrics_when_settled#30|Timeout|time.sleep(pause)
Issue-Commit: 3380d8ce27dcc13133db8100e45726018285743b

# lambda: the recursive-invocation guardrail is never observed — the self-invoking-chain check is cut off at the 60 s budget with no RecursiveInvocationException

> _Note: this issue was identified against the code base at commit `3380d8ce27dcc13133db8100e45726018285743b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: a function invoking itself synchronously past the documented depth limit never produces Lambda's recursion refusal, and the scenario does not settle inside the replay budget.

AWS: Smithy (lambda, Invoke) models RecursiveInvocationException as a client error at HTTP 400. The documented guardrail (https://docs.aws.amazon.com/lambda/latest/dg/invocation-recursion.html) is: a newly created function's RecursiveLoop setting reads "Terminate" from GetFunctionRecursionConfig; with that setting a chain of self-invocations is refused once it passes approximately 16 invocations in one chain. The refusal's error code is RecursiveInvocationException and its message is the fixed sentence "The invocation request exceeded maximum recursion depth." — fixed text only, no values from the request or state. The refused call never reaches the handler (so no log line is emitted for the level past the refusal), and CloudWatch's AWS/Lambda namespace publishes RecursiveInvocationsDropped = 1 for that function, with Invocations counting only the levels that did run. A short chain (5 levels) completes with no refusal at all.

Emulator: nothing was asserted — the replay reports only `Error: Check timed out after 60.0s`. No refusal code or message, no log-level set and no metric sums were captured. Hypothesis (neither the model nor the recording states which): the self-invocation chain is never terminated, so the 24-level descent keeps recursing (or each nested Invoke stalls) until the budget expires, rather than the guardrail refusing one call and unwinding.

Why: a client relying on Lambda's recursive-loop guardrail gets no protection — a runaway self-invoking chain is neither refused nor reported. It also cannot observe RecursiveInvocationsDropped, so the loop is invisible in metrics, and the documented default RecursiveLoop=Terminate is not honoured.

Fix: Invoke's recursion-depth accounting on nested invocations (the depth carried from the invoking execution environment into the child Invoke), its RecursiveInvocationException refusal path and that error's fixed message, and the emission of the AWS/Lambda RecursiveInvocationsDropped metric for the dropped call.

Traces: lambda.invoke-recursion-depth-exceeded-rejected.

## Evidence
Expected (AWS): GetFunctionRecursionConfig -> RecursiveLoop "Terminate" on a new function. A 5-level self-invoking chain returns {"deepest": 5, "code": null, "message": null}. A 24-level chain is refused mid-descent with Error.Code "RecursiveInvocationException" and Error.Message "The invocation request exceeded maximum recursion depth." at a level within two of 16; CloudWatch Logs holds exactly the markers for levels 1..deepest and AWS/Lambda reports Invocations = 5 + deepest with RecursiveInvocationsDropped = 1.

Actual (emulator): no refusal, no levels, no metrics — the only output is:
  Error: Check timed out after 60.0s

## Steps to Reproduce
1. CreateRole trusting lambda.amazonaws.com, attach AWSLambdaBasicExecutionRole and an inline lambda:InvokeFunction grant on the function's own ARN.
2. CreateFunction (python3.13, Timeout=120, MemorySize=512) whose handler prints a per-level marker and then Invokes itself with level+1 until a stop level or a ClientError; wait function_active_v2.
3. GetFunctionRecursionConfig and confirm RecursiveLoop == "Terminate".
4. Invoke with {"level":1,"stop":5} — the chain must complete with no error.
5. Invoke with {"level":1,"stop":24} — the chain must be refused with RecursiveInvocationException / "The invocation request exceeded maximum recursion depth." around level 16.
6. FilterLogEvents on /aws/lambda/<fn> for the level markers and GetMetricStatistics for AWS/Lambda Invocations and RecursiveInvocationsDropped.
7. Observe that the scenario never settles and the check is cut off at the 60 s budget.
8. Re-replay: lambda.invoke-recursion-depth-exceeded-rejected
