Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config.overly-permissive-aggregator-invalid-account-id
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config.overly-permissive-aggregator-invalid-account-id|run#12|AssertionError|assert message == (
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 025741adc71ce7ed8d77c7114ee40e9c86813c2e

# config PutConfigurationAggregator: the malformed-account-id ValidationException message appends a fourth constraint clause ("Member must not be null") AWS does not emit

> _Note: this issue was identified against the code base at commit `025741adc71ce7ed8d77c7114ee40e9c86813c2e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigurationAggregator

## Description
ONE net-new root cause on this service's request-validation rendering path, grounded in one failing behavioral check. ONE CAUSE must be closed before submitting.

Context: this is the remaining residue of cause 3 of the resolved issue 20261030T093351Z-config-6-net-new-behavioral-root-causes-putconfigrule.md. That fix landed the hard part — the message is now reported at the LIST path 'accountAggregationSources.1.member.accountIds' with the bracketed value and an aggregated bracketed constraint set, instead of the old element path with a single constraint — but the aggregated set now carries one clause too many, so the check still mismatches. The operation is correctly REFUSED with the correct status and code; only the message text diverges, so this is not an over-refusal.

--- Cause 1 of 1: the aggregated constraint list in the ValidationException message for a malformed source account id carries an extra ", Member must not be null" clause (check config.overly-permissive-aggregator-invalid-account-id).

AWS: PutConfigurationAggregator's AccountAggregationSources[].AccountIds is AccountAggregationSourceAccountList, whose member targets AccountId with @pattern ^\d{12}$ (Smithy: AccountAggregationSource.AccountIds required, @length min 1; AccountId @pattern ^\d{12}$; ValidationException client error, httpError 400 [defaulted]). A request whose AccountIds holds an id that is not 12 digits is refused 400 ValidationException whose message aggregates exactly THREE constraints in one bracketed clause (recorded behavior; the model states only the error class and the pattern): fixed text "1 validation error detected: Value '[" + the submitted ids, comma-space separated + "]' at 'accountAggregationSources." + the 1-based source index + ".member.accountIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 12, Member must have length greater than or equal to 12, Member must satisfy regular expression pattern: \\d{12}]". The bracketed value list and the source index are taken from the request; the path tail and the three-constraint bracket are fixed text. A nullability clause is NOT part of it — the member is present, so AWS reports only the length and pattern constraints it failed.

Emulator: same status (400) and same code (ValidationException), and now the same list-level path and bracketed value, but the constraint bracket holds a FOURTH clause the request did not violate: "...failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 12, Member must have length greater than or equal to 12, Member must satisfy regular expression pattern: \\d{12}, Member must not be null]". The trailing ", Member must not be null" is emulator-authored and appears in no AWS rendering of this refusal.

Why: the error code alone does not say which member or which rule was violated, so clients, SDK-based retry/repair logic and operators read the member path and the constraint set out of the message. A caller told the value "must not be null" for an id it did in fact supply is pointed at a fault that does not exist, and any parity assertion on AWS's sentence fails. The emulator also advertises a constraint AWS never attaches here, so a client that derives its own input validation from the served message will reject well-formed-but-absent-optional shapes elsewhere.

Fix: the shared ValidationException constraint renderer used by this service's boundary validation (the centralized deserialize -> validate step of the request walk, not the handler in services/service-com-amazonaws-configservice-starlingdoveservice/src/ops/put_configuration_aggregator.rs, which never reaches its own checks for this input) — when aggregating the constraints of a list member into the single bracketed clause, emit only the constraints the supplied value actually failed; a present, non-null member must not contribute a "Member must not be null" clause.

Traces (failing check ids, as examples): config.overly-permissive-aggregator-invalid-account-id.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this branch: 221/249 passed (88.8%), bootstrap_signal=false, so the emulator was serving. Service `config` answers (186/192 of its own checks pass).

config.overly-permissive-aggregator-invalid-account-id [mismatch]:
  File "check_config_overly_permissive_aggregator_invalid_account_id.py", line 64, in run
    assert message == (...)
  AssertionError: 1 validation error detected: Value '[12345]' at 'accountAggregationSources.1.member.accountIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 12, Member must have length greater than or equal to 12, Member must satisfy regular expression pattern: \d{12}, Member must not be null]

  Request: PutConfigurationAggregator ConfigurationAggregatorName=<unique name>, AccountAggregationSources=[{AccountIds: ['12345'], AllAwsRegions: true}]
  Status/code: 400 ValidationException on BOTH sides (that assertion passed).
  expected message: "1 validation error detected: Value '[12345]' at 'accountAggregationSources.1.member.accountIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 12, Member must have length greater than or equal to 12, Member must satisfy regular expression pattern: \\d{12}]"
  got message:      the same string with ", Member must not be null" inserted before the closing bracket.
  Sole difference: the extra fourth constraint clause. The value echo ('[12345]' — from the request), the path ('accountAggregationSources.1.member.accountIds' — fixed tail plus the 1-based source index from the request) and the first three constraint clauses (fixed text) all match.

  Positive controls in the same check PASSED and are not in question: a well-formed aggregator (AccountIds=[<the caller's own 12-digit account id>], AllAwsRegions=true) was created and read back by DescribeConfigurationAggregators as exactly one row. The check's follow-up assertion — that the refused aggregator does not exist afterwards (DescribeConfigurationAggregators -> NoSuchConfigurationAggregatorException "The configuration aggregator does not exist. Check the configuration aggregator name and try again.") — was never reached because the message assertion aborted first; it must hold once the message is fixed.

Model grounding (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): AccountAggregationSource.AccountIds is required, targets AccountAggregationSourceAccountList (@length min 1); AccountId is a string with @pattern ^\d{12}$ and carries no nullability trait of its own; ValidationException is a client error with httpError 400 (defaulted).

Per-run values (the generated aggregator names from ctx.unique_name, the account id of the calling identity, request ids, timestamps) are not part of the requirement. The requirement is the 400 status, the ValidationException code, and the message template above with its value echo, source index and path taken from the request.

## Steps to Reproduce
1. git_clone the repo and let the behavioral suite build and boot the emulator.
2. Replay simparity-behavioral-aws-v1 and look at check config.overly-permissive-aggregator-invalid-account-id under service `config`.
3. Or drive it directly: call PutConfigurationAggregator with ConfigurationAggregatorName=<any valid name> and AccountAggregationSources=[{"AccountIds": ["12345"], "AllAwsRegions": true}].
4. Observe the response is 400 ValidationException (correct) but its message ends "..., Member must satisfy regular expression pattern: \\d{12}, Member must not be null]" instead of "..., Member must satisfy regular expression pattern: \\d{12}]".
5. Confirm the refusal is still atomic: DescribeConfigurationAggregators for that name must answer NoSuchConfigurationAggregatorException with "The configuration aggregator does not exist. Check the configuration aggregator name and try again."
6. Re-replay config.overly-permissive-aggregator-invalid-account-id to confirm the fix.
