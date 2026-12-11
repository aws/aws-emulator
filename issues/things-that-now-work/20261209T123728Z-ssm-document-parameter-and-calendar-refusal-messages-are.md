Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-automation-start-unknown-runbook-version-refused
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-automation-start-unknown-runbook-version-refused ssm-automation-typed-parameters-resolve-into-script-and-refuse-malformed ssm-change-calendar-default-closed-weekly-recurrence ssm-compliance-items-unparsable-next-token ssm-describe-parameters-filter-option-refusals ssm-describe-parameters-unissued-next-token ssm-document-display-name-character-grammar ssm-document-display-name-length-bound ssm-update-document-content-refusals
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|GetCalendarState|4xx->4xx|$.message
Issue-Key: ssm|DescribeParameters|4xx->4xx|$.message
Issue-Key: ssm|DescribeParameters|4xx->4xx|$.Message
Issue-Key: ssm|CreateDocument|4xx->4xx|$.message
Issue-Key: ssm|UpdateDocument|4xx->4xx|$.message
Issue-Related: 20261209T123728Z-ssm-refusals-carry-the-wrong-error-code-so.md
Issue-Commit: bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445

# SSM document, parameter and calendar refusal messages are emulator-authored

> _Note: this issue was identified against the code base at commit `bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDocument

## Description
Eight net-new causes: status and error code match, but the error MESSAGE is the emulator's own wording rather than AWS's. The message is a requirement - operators and tests read it, and some of these messages carry the only diagnostic (line/column, member path, filter key).

Cause 1 of 8: StartAutomationExecution's unknown-document-version message.
AWS: recorded Message 'Invalid input for field document version, expected valid document version in account.' - entirely fixed text (no ids interpolated).
Emulator: 'Document <name> version <n> does not exist.'
Why: the emulator states a per-resource not-found where AWS states a field-level input refusal; message assertions and operator runbooks diverge.
Fix: StartAutomationExecution document-version validation message.
Traces: ssm-automation-start-unknown-runbook-version-refused#task#3 (cluster also covers ssm-automation-typed-parameters-resolve-into-script-and-refuse-malformed#task#5)

Cause 2 of 8: GetCalendarState's AtTime refusal message.
AWS: recorded message "1 validation error detected: Value 'next monday at nine' at 'atTime' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9TWZ:\-\+\.]+$" - the standard constraint-violation template: fixed text with the submitted value, the member name 'atTime' and the modeled pattern as its variable parts.
Emulator: "AtTime 'next monday at nine' isn't a time stated in ISO 8601 format".
Why: AWS refuses this at the member-constraint layer and names the pattern; the emulator substitutes a prose sentence, so a client cannot learn the accepted grammar from the refusal.
Fix: GetCalendarState input validation (report the member's @pattern through the standard validation-error renderer).
Traces: ssm-change-calendar-default-closed-weekly-recurrence#task#8

Cause 3 of 8: ListComplianceItems' unparsable-token refusal has no message.
AWS: recorded Message 'Failed to parse token' (entirely fixed text) beside the 400.
Emulator: the Message member is absent.
Why: the refusal gives no reason, so a client cannot distinguish an unparsable token from an expired one.
Fix: ListComplianceItems NextToken validation (emit the modeled Message).
Traces: ssm-compliance-items-unparsable-next-token#task#2

Cause 4 of 8: DescribeParameters' invalid-filter-option message lists the valid options in the wrong order.
AWS: Smithy: DescribeParameters models InvalidFilterOption; recorded message 'The following filter option is not valid: OneLevel. Valid options include: [BeginsWith, Equals, Contains].' - fixed text with the submitted option interpolated and the option list in AWS's documented order (BeginsWith, Equals, Contains).
Emulator: '...Valid options include: [BeginsWith, Contains, Equals].' (alphabetically sorted).
Why: the message's fixed part differs, so byte-exact message checks fail and documentation copied from the emulator misstates AWS's list.
Fix: DescribeParameters filter validation message (emit the fixed option list, not a sorted set).
Traces: ssm-describe-parameters-filter-option-refusals#task#3 (cluster also covers task#4)

Cause 5 of 8: DescribeParameters' unissued-token refusal adds a message AWS does not send.
AWS: recorded 400 with NO Message member for a NextToken the service did not issue.
Emulator: adds Message 'The following token is invalid: <token>.'
Why: the response carries a member AWS omits; clients that assert on the absence (or echo the body) see an extra field, and the token value is echoed back.
Fix: the DescribeParameters NextToken refusal serializer (omit Message for this error).
Traces: ssm-describe-parameters-unissued-next-token#task#3

Cause 6 of 8: CreateDocument's DisplayName constraint message drops the pattern anchors.
AWS: Smithy: CreateDocument.DisplayName @pattern ^[\w\.\-\:\/ ]*$; recorded message "1 validation error detected: Value at 'displayName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\w\.\-\:\/ ]*$" - the pattern reproduced exactly as modeled, including the ^...$ anchors.
Emulator: emits the same template but with the pattern as '[\w\.\-\:\/ ]*' (anchors stripped).
Why: the message is the only statement of the accepted grammar; an unanchored pattern describes a different (weaker) rule than the one enforced.
Fix: the validation-error renderer for document DisplayName (quote the modeled pattern verbatim).
Traces: ssm-document-display-name-character-grammar#task#1

Cause 7 of 8: UpdateDocument's DisplayName constraint message adds a value AWS omits.
AWS: recorded message "1 validation error detected: Value at 'displayName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\w\.\-\:\/ ]*$" - for this error AWS does NOT interpolate the submitted value.
Emulator: "1 validation error detected: Value 'Nightly#Report' at 'displayName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w\.\-\:\/ ]*" - inserts the value and again drops the anchors.
Why: the fixed text differs from AWS's for this member, so the refusal is not the one AWS words.
Fix: the UpdateDocument validation-error renderer (same renderer as Cause 6; the value-interpolating variant must not be used for displayName).
Traces: ssm-document-display-name-character-grammar#task#5 (cluster also covers ssm-document-display-name-length-bound#task#4)

Cause 8 of 8: UpdateDocument's malformed-JSON message loses the parse position.
AWS: recorded Message 'JSON not well-formed. at Line: 1, Column: 40' - fixed text 'JSON not well-formed. at Line: <line>, Column: <column>' with the position taken from the submitted content.
Emulator: "Content isn't a valid JSON document".
Why: the position is the diagnostic; without it a caller cannot locate the fault in a large document body.
Fix: UpdateDocument content parsing (surface the parser's line/column in the InvalidDocumentContent message).
Traces: ssm-update-document-content-refusals#task#6

## Evidence
Replay of simparity-wire-aws-v1, expected -> actual message:
1. 'Invalid input for field document version, expected valid document version in account.' -> 'Document sim2real-probe-ssm-rb-5fcffa3a version 2 does not exist.' (2 steps).
2. "1 validation error detected: Value 'next monday at nine' at 'atTime' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9TWZ:\-\+\.]+$" -> "AtTime 'next monday at nine' isn't a time stated in ISO 8601 format".
3. 'Failed to parse token' -> Message member missing.
4. '...Valid options include: [BeginsWith, Equals, Contains].' -> '...[BeginsWith, Contains, Equals].' (2 steps).
5. no Message -> 'The following token is invalid: bm90LWlzc3VlZC10b2tlbg==.' (unexpected_present).
6. pattern '^[\w\.\-\:\/ ]*$' -> '[\w\.\-\:\/ ]*'.
7. value-free template -> value-interpolating template with unanchored pattern (2 steps).
8. 'JSON not well-formed. at Line: 1, Column: 40' -> "Content isn't a valid JSON document".

## Steps to Reproduce
Replay the corpus and inspect ssm-automation-start-unknown-runbook-version-refused#task#3, ssm-change-calendar-default-closed-weekly-recurrence#task#8, ssm-compliance-items-unparsable-next-token#task#2, ssm-describe-parameters-filter-option-refusals#task#3, ssm-describe-parameters-unissued-next-token#task#3, ssm-document-display-name-character-grammar#task#1 and #task#5, ssm-update-document-content-refusals#task#6.
