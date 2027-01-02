Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types
Issue-Key: config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it|run#17|AssertionError|raise AssertionError(f"{window:.0f}s absence window does not fit the time left")
Issue-Key: config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types|run#33|AssertionError|raise AssertionError(f"{window:.0f}s absence window does not fit the time left")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 51dd0ac4e6f4f3de28b4b6c3da0477bca3b78291

# config: the Config recorder + custom-rule setup path consumes the whole run budget, so both custom-rule evaluation scenarios abort before reaching their assertions

> _Note: this issue was identified against the code base at commit `51dd0ac4e6f4f3de28b4b6c3da0477bca3b78291`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigRule

## Description
Cause 1 of 1.

AWS: recorded behavior only — the Smithy model says nothing about latency. On AWS both of these scenarios complete the same setup sequence (stop/delete any pre-existing recorder and delivery channel, create the delivery bucket and recorder role, PutConfigurationRecorder with recordingGroup allSupported, PutDeliveryChannel, StartConfigurationRecorder, create the evaluator Lambda function and wait for it to become Active, then PutConfigRule for each custom rule) and still have more than 310 s of their run budget left when they reach the point where they hold a steady-state absence window open. Neither check observed any wrong status code, error code or response value from the emulator up to that point.

Emulator: both checks abort with AssertionError "10s absence window does not fit the time left" at exactly that budget check. The window itself stayed at its 10 s floor, which means the measured evaluation filing latency after PutConfigRule was at most ~3.3 s — the evaluations themselves arrived promptly. The budget was therefore consumed in the Config/Lambda setup that precedes them, leaving under 310 s of the run budget and making the steady-state phase unreachable. The consequence is that everything the two checks actually grade is never exercised: that a PutEvaluations result filed with a rule's own ResultToken lands only under that rule (and that DescribeComplianceByConfigRule then reports COMPLIANT for each), and that a custom rule scoped to a resource-type list never evaluates a recorded resource outside those types.

Why: a client driving AWS Config custom rules cannot complete the documented setup-then-evaluate flow inside a normal client timeout; the portion of the Config surface behind a started recorder and a registered custom rule is effectively untestable and unverified.

Fix: whichever call in the Config recorder/delivery-channel/config-rule setup path (or the evaluator function's path to Active) is responsible for the latency — the Config recorder and delivery-channel handlers and the ConfigRule registration, in the config service's state. This cause is grounded only in the two failing checks below and in no response-level divergence; it is filed at LOW severity because the emulator's share of the elapsed time is not isolated by the replay output, and it should be re-measured per setup call before any change.

Traces: config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it, config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types

## Evidence
Expected: after the Config recorder/delivery-channel/custom-rule setup and the first successful evaluation poll, more than (window + 300) s of run budget remain, so the check can hold its absence window open and then assert per-rule result isolation / out-of-scope non-evaluation.

Actual, both checks:
  config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it
    File "check_config__lambda_evaluation_lands_only_under_the_rule_whose_result_token_carried_it.py", line 342, in run
    AssertionError: 10s absence window does not fit the time left
  config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types
    File "check_config__lambda_scoped_custom_rule_never_evaluates_a_recorded_resource_outside_its_types.py", line 377, in run
    AssertionError: 10s absence window does not fit the time left

The 10 s window is the check's own floor (max(3 x measured filing latency, 10.0)), so the evaluation-filing latency itself was under ~3.3 s; the elapsed time was spent earlier, in setup.

## Steps to Reproduce
1. Stop and delete any existing configuration recorder and delivery channel in the region.
2. Create an S3 delivery bucket with the Config service bucket policy and an IAM role for the recorder.
3. PutConfigurationRecorder (recordingGroup allSupported, includeGlobalResourceTypes false), PutDeliveryChannel against that bucket, StartConfigurationRecorder.
4. Create a Python evaluator Lambda function with config:PutEvaluations and wait for it to become Active.
5. PutConfigRule for two custom rules backed by that function, then poll GetComplianceDetailsByConfigRule until each rule holds its own evaluation.
6. Measure the run time elapsed to this point. Observe that it leaves under ~310 s of a normal run budget, so the steady-state absence window cannot be held and the per-rule isolation / scope assertions are never reached.
