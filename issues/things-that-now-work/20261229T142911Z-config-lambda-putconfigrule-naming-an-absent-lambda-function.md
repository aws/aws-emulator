Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__lambda.custom-rule-naming-an-absent-function-is-rejected
Issue-Key: config__lambda.custom-rule-naming-an-absent-function-is-rejected|run#22|AssertionError|assert got == ("InsufficientPermissionsException",
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# config__lambda: PutConfigRule naming an absent Lambda function is refused NoAvailableConfigurationRecorderException instead of InsufficientPermissionsException

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigRule

## Description
Cause 1 of 1: a custom Config rule whose SourceIdentifier is a Lambda function ARN that does not exist is refused for the wrong reason.
AWS: Smithy (config): PutConfigRule declares both InsufficientPermissionsException and NoAvailableConfigurationRecorderException (each client, HTTP 400). A rule whose Lambda source cannot be resolved/invoked is refused with InsufficientPermissionsException — the message's fixed text names the failing function and tells the caller the rule's Lambda function could not be invoked (variable part: the function ARN taken from the request). NoAvailableConfigurationRecorderException is reserved for an account with no configuration recorder at all and is not what AWS answers for an unresolvable rule source.
Emulator: the call is refused with ('NoAvailableConfigurationRecorderException', 'You must create a configuration recorder before you can create or update a Config rule.'), i.e. the recorder precondition is evaluated first (and is applied even though the scenario's rule source is the defect under test), so the Lambda-source validation never runs.
Why: a client that handles InsufficientPermissionsException to repair a rule's Lambda grant never sees it; it is told to create a recorder instead, which does not fix the rule. Error-code-driven retry/repair logic takes the wrong branch.
Fix: PutConfigRule's validation order in the config rule handler — resolve and check the rule's Lambda SourceIdentifier (raising InsufficientPermissionsException with AWS's wording when the function is absent or not invokable) with the correct precedence relative to the configuration-recorder precondition.
Traces: config__lambda.custom-rule-naming-an-absent-function-is-rejected. (The open/fixed config__lambda issues about recorder bring-up and recorder listing cover a different cause — recorder availability — not the refusal code PutConfigRule picks for an unresolvable Lambda source.)

## Evidence
AssertionError: PutConfigRule naming an absent function answered ('NoAvailableConfigurationRecorderException', 'You must create a configuration recorder before you can create or update a Config rule.'); the check requires ('InsufficientPermissionsException', <AWS's Lambda-source sentence>).

## Steps to Reproduce
1. Call PutConfigRule with a ConfigRule whose Source.Owner=CUSTOM_LAMBDA and Source.SourceIdentifier is a Lambda function ARN that does not exist.
2. Read the error code and message.
