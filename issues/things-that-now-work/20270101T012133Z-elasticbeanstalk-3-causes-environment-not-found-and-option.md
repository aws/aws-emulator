Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-environment-mutation-operations-not-found-errors
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-environment-mutation-operations-not-found-errors elasticbeanstalk-create-configuration-template-option-resource-name-length-limit
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|UpdateEnvironment|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|TerminateEnvironment|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|CreateConfigurationTemplate|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: f4c2f78c8cbff2c0c7467172311a282de996f6e6

# elasticbeanstalk: 3 causes — environment-not-found and option-validation error messages diverge from AWS wording

> _Note: this issue was identified against the code base at commit `f4c2f78c8cbff2c0c7467172311a282de996f6e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEnvironment

## Description
Three net-new causes, all refusals where the emulator gets the HTTP status and the query-protocol error code right and the Error.Message text wrong. The message is a requirement, not decoration: it is what the AWS CLI prints, what SDK exception strings carry, and what callers log and assert on.

Cause 1 of 3 — UpdateEnvironment against a nonexistent environment returns the wrong not-found message (fixture elasticbeanstalk-environment-mutation-operations-not-found-errors, step task#2).
AWS: Smithy: UpdateEnvironment (input EnvironmentName @length 4..40 / EnvironmentId) models only InsufficientPrivilegesException (403) and TooManyBucketsException (400); a missing environment is not a modelled error shape, so this is recorded behavior only. The recording answers HTTP 400 with a query-protocol ErrorResponse/Error whose Message reads "Environment not found with Name: <EnvironmentName> in account '<accountId>'". Fixed text: "Environment not found with Name: " and " in account '" … "'". Variable parts: <EnvironmentName> is the EnvironmentName taken verbatim from the request, <accountId> is the 12-digit account id of the calling credentials (the emulator's own account id, not the literal from any one recording).
Emulator: HTTP 400 with Message "No Environment found for EnvironmentName = '<name>'." — a different sentence, a different punctuation shape, and no account id at all.
Why: a caller that matches AWS's message to distinguish "the environment is gone" from other 400s (the message is the only discriminator here, since the error code is shared across Beanstalk's InvalidParameterValue refusals) does not match, and an operator loses the account id that tells them their request landed in the wrong account.
Fix: the environment-lookup not-found refusal in the elasticbeanstalk service crate — the shared error formatter that the environment mutation handlers raise when EnvironmentName/EnvironmentId resolves to nothing; it must interpolate the requested name and the caller's account id into AWS's sentence.
Traces: elasticbeanstalk-environment-mutation-operations-not-found-errors#task#2.

Cause 2 of 3 — TerminateEnvironment against a nonexistent environment returns the same wrong not-found message (same fixture, step task#3).
AWS: Smithy: TerminateEnvironment (input EnvironmentName @length 4..40 / EnvironmentId, TerminateResources, ForceTerminate) models only InsufficientPrivilegesException (403); a missing environment is again recorded behavior only. Same refusal as Cause 1: HTTP 400, ErrorResponse/Error, Message "Environment not found with Name: <EnvironmentName> in account '<accountId>'", with the same fixed text and the same two variable parts.
Emulator: HTTP 400 with Message "No Environment found for EnvironmentName = '<name>'."
Why: as Cause 1 — and because terminate is the teardown step of most test fixtures, the wrong text is what a cleanup path sees when it tries to tell an already-terminated environment apart from a genuine failure.
Fix: the same shared environment-not-found formatter; this cause confirms the refusal text is produced in one place for both mutation handlers, so one fix should close Causes 1 and 2 together, but each must be re-replayed.
Traces: elasticbeanstalk-environment-mutation-operations-not-found-errors#task#3.

Cause 3 of 3 — CreateConfigurationTemplate's multi-violation length-constraint message does not match AWS (fixture elasticbeanstalk-create-configuration-template-option-resource-name-length-limit, step task#4).
AWS: Smithy: CreateConfigurationTemplate.OptionSettings targets ConfigurationOptionSettingsList of ConfigurationOptionSetting, whose ResourceName member targets ResourceName with @length min 1 max 256. When several elements of OptionSettings carry an over-long ResourceName, the recording answers HTTP 400 with an ErrorResponse/Error whose Message is the standard AWS framework validation report: the count, then one clause per offending element, joined with "; ". Fixed text: "<N> validation errors detected: ", then per clause "Value '" … "' at '" … "' failed to satisfy constraint: Member must have length less than or equal to 256". Variable parts: <N> is the number of violating elements, the quoted value is the offending ResourceName echoed from the request, and the path is 'optionSettings.<index>.member.resourceName' with <index> the 1-based position of that element in the request's OptionSettings list — so four violating elements produce clauses for optionSettings.1 through optionSettings.4, in request order.
Emulator: HTTP 400 with the same error code and a Message that agrees on the "4 validation errors detected:" prefix and the opening of the first clause and then diverges; the replay report caps the detail field at that point, so the exact diverging suffix is not in the report — only that $.ErrorResponse.Error.Message is the sole diverging key for this step. Hypothesis: the emulator does not emit one clause per offending element in request order with the path and constraint phrase above (it enumerates, paths or terminates the remaining clauses differently); the fix must be verified by re-replaying the step and comparing the full message, not by matching the prefix.
Why: the AWS framework validation message is the contract for batch input validation — callers parse it to learn WHICH element of a list they got wrong. A message whose per-element clauses differ tells a caller the request was invalid but not where, so a client cannot correct and resubmit.
Fix: the CreateConfigurationTemplate input-validation path in the elasticbeanstalk service crate — the multi-violation message builder that renders the list of constraint violations for OptionSettings[].ResourceName into AWS's "<N> validation errors detected: …" report.
Traces: elasticbeanstalk-create-configuration-template-option-resource-name-length-limit#task#4.

None of these is covered by an open elasticbeanstalk issue. The closest open issue, 20261230T110227Z-cloudtrail-elasticbeanstalk-a-refused-elastic-beanstalk-write-is.md, is about which error CODE a refused Beanstalk write is recorded with in CloudTrail — it does not cover the message TEXT of these three refusals, and the replay report marks none of these three clusters as owned.

## Evidence
Cause 1 — fixture elasticbeanstalk-environment-mutation-operations-not-found-errors, step task#2, UpdateEnvironment, expected 400 / actual 400:
  $.ErrorResponse.Error.Message: value_mismatch
    expected: "Environment not found with Name: <env-name> in account '<account-id>'"
    actual:   "No Environment found for EnvironmentName = '<env-name>'."
  (In the recording <env-name> is the probe environment name sent in the request and <account-id> is the emulator's 12-digit account id; both are variable parts of the template, not literals to hard-code.)

Cause 2 — same fixture, step task#3, TerminateEnvironment, expected 400 / actual 400: identical message divergence, same expected template, same actual text.

Cause 3 — fixture elasticbeanstalk-create-configuration-template-option-resource-name-length-limit, step task#4, CreateConfigurationTemplate, expected 400 / actual 400:
  $.ErrorResponse.Error.Message: value_mismatch. Expected, for a request whose OptionSettings elements 1..4 each carry a ResourceName longer than 256 characters:
    "4 validation errors detected: Value '<over-long resourceName>' at 'optionSettings.1.member.resourceName' failed to satisfy constraint: Member must have length less than or equal to 256; Value '<over-long resourceName>' at 'optionSettings.2.member.resourceName' failed to satisfy constraint: Member must have length less than or equal to 256; Value '<over-long resourceName>' at 'optionSettings.3.member.resourceName' failed to satisfy constraint: Member must have length less than or equal to 256; Value '<over-long resourceName>' at 'optionSettings.4.member.resourceName' failed to satisfy constraint: Member must have length less than or equal to 256"
  Actual: begins "4 validation errors detected: Value '<over-long resourceName>' at 'optionSettings.1.member.resourceName' failed to sat…" — the replay report truncates the actual message at that point, so only the fact that the full text differs is established; Error.Message is the only diverging key, so the status and the error code agree.

Model cited: services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json — UpdateEnvironment errors {InsufficientPrivilegesException 403, TooManyBucketsException 400}; TerminateEnvironment errors {InsufficientPrivilegesException 403}; CreateConfigurationTemplate.OptionSettings -> ConfigurationOptionSettingsList -> ConfigurationOptionSetting.ResourceName -> ResourceName @length min 1 max 256. No not-found error shape is modelled for either environment operation, so those two messages are taken from the recordings.

## Steps to Reproduce
1. git_clone() and replay_wire_corpus() against trace set simparity-wire-aws-v1.
2. Causes 1 and 2: replay fixture elasticbeanstalk-environment-mutation-operations-not-found-errors. Step task#2 calls UpdateEnvironment and step task#3 calls TerminateEnvironment, both naming an environment that was never created. Both answer 400; read ErrorResponse/Error/Message out of each body and compare it to "Environment not found with Name: <the EnvironmentName sent> in account '<the emulator's account id>'".
3. Cause 3: replay fixture elasticbeanstalk-create-configuration-template-option-resource-name-length-limit and stop at step task#4. It calls CreateConfigurationTemplate with four OptionSettings elements whose ResourceName each exceed the modelled 256-character maximum. The call answers 400; compare the full ErrorResponse/Error/Message against the AWS report — a "4 validation errors detected: " prefix followed by one "Value '<value>' at 'optionSettings.<1-based index>.member.resourceName' failed to satisfy constraint: Member must have length less than or equal to 256" clause per offending element in request order, joined with "; ". Compare the whole string: the first clause's prefix already matches, so a prefix check will pass while the message is still wrong.
4. Re-run each of the three steps individually after a fix; the two not-found causes share a formatter but are separate steps.
