Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves
Issue-Key: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves|run#20|Timeout|time.sleep(5.0)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: b80f306c9cc98891b5199aaceb2c1745be279c4b

# lambda__logs__secretsmanager: RotateSecret(RotateImmediately=true) with a rotation function that raises in testSecret reaches no verdict — the rotation steps are never observable, so the failing-testSecret negative is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `b80f306c9cc98891b5199aaceb2c1745be279c4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RotateSecret

## Description
Cause 1 of 1: the four-step Secrets Manager rotation protocol is never observable against the emulator, so the negative "a rotation whose testSecret raises must never reach finishSecret and must leave AWSCURRENT on the original version" reaches no verdict. Failing check: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves.

AWS: Smithy (secretsmanager, com-amazonaws-secretsmanager-secretsmanager) — RotateSecret takes SecretId (required), RotationLambdaARN, RotationRules, ClientRequestToken (idempotency token) and RotateImmediately, and answers {ARN, Name, VersionId}; its modeled errors are InvalidParameterException (400), InvalidRequestException (400), ResourceNotFoundException (400) and InternalServiceError (500). Recorded behavior only for the protocol the check measures (it is prose in the rotation guide, not modeled): RotateImmediately=true makes Secrets Manager invoke the rotation function with Step=createSecret, then setSecret, then testSecret, then finishSecret, each with the same ClientRequestToken; if the function raises during testSecret the cycle stops there — finishSecret is never delivered, the candidate keeps AWSPENDING, AWSCURRENT stays on the pre-rotation version with its original material, and exactly one version carries AWSCURRENT. DescribeSecret's VersionIdsToStages is how a client reads that, and GetSecretValue(SecretId) keeps returning the original VersionId/SecretString.

Emulator: the check reaches none of those assertions: the replay detail is exactly `Error: Check timed out after 60.0s`, with no AWS error code and no non-2xx answer. The first emulator-driven wait after RotateSecret is a poll of the failing function's step markers (read from its CloudWatch Logs) until "testSecret" appears; only once that is seen does the check open its grace window and start asserting that finishSecret never follows and that GetSecretValue still reports the original VersionId. Because no verdict was produced, that first poll never saw the testSecret step. Hypothesis (neither the model nor the recording states it): RotateSecret is accepted but the rotation function is never invoked, so no step marker is ever logged and the check spins until the harness kills it.

Why: a client cannot tell an accepted rotation from a rotation that happened. RotateSecret answers successfully and DescribeSecret reports rotation configured, yet no candidate version is ever staged and no step is ever run — so neither the safety property (an untested credential must never become AWSCURRENT) nor the success path (a passing testSecret promotes) can be relied on, and code that waits for AWSCURRENT to move after RotateSecret hangs with no error.

Fix: the secretsmanager RotateSecret handler's rotation driver — the state that schedules and advances the createSecret/setSecret/testSecret/finishSecret cycle, its invocation of the configured RotationLambdaARN with the rotation ClientRequestToken, and the version-stage transitions it must and must not perform when a step raises. Open issues 20261024T150703Z-lambda-logs-secretsmanager-a-secrets-manager-rotation-never.md and 20261025T022656Z-lambda-logs-secretsmanager-a-rotation-never-replaces-the.md describe neighbouring rotation symptoms in this same fixture family but do not carry this check's replay key, so this negative is not covered by either.

Traces: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves.

## Evidence
Expected (AWS): after CreateSecret(Name=<n>, SecretString=<original>) and RotateSecret(SecretId=<arn>, RotationLambdaARN=<failing fn>, RotationRules={"AutomaticallyAfterDays":30}, RotateImmediately=true), the rotation function's log shows exactly the steps createSecret, setSecret, testSecret and nothing after it; GetSecretValue(SecretId=<arn>) keeps returning the original VersionId and SecretString; DescribeSecret(SecretId=<arn>).VersionIdsToStages shows the original version as the sole holder of ["AWSCURRENT"], any candidate carrying only AWSPENDING, and exactly one AWSCURRENT holder. The control rotation with the same function configured not to raise then logs all four steps including finishSecret and moves AWSCURRENT to the new version.

Actual (emulator): no verdict is produced. The replay detail is exactly `Error: Check timed out after 60.0s`; RotateSecret raised no error, but the rotation function's testSecret step marker never appeared, so the check never got past its first poll and was killed at the harness budget. The protocol steps the negative is built on are therefore not observable at all.

## Steps to Reproduce
1. CreateSecret(Name=<n>, SecretString="working-credential-that-must-survive") and record its VersionId.
2. Create one IAM role and two Lambda functions from the same AWS rotation-template source — one configured (by environment variable) to raise during Step=testSecret, one not — and AddPermission on each for Principal secretsmanager.amazonaws.com; confirm GetPolicy lists that principal.
3. RotateSecret(SecretId=<arn>, RotationLambdaARN=<failing fn arn>, RotationRules={"AutomaticallyAfterDays":30}, RotateImmediately=true).
4. Poll the failing function's CloudWatch Logs for its step markers — observe that createSecret/setSecret/testSecret never appear, so the rotation never ran.
5. Also check GetSecretValue(SecretId=<arn>) and DescribeSecret(SecretId=<arn>).VersionIdsToStages: no AWSPENDING candidate is ever staged.
6. Replay the behavioral check lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves to reproduce the 60 s timeout.
