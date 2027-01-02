Issue-Source: trace-sweep-divergence
Issue-Trace: synthetics-associate-resource-arn-pattern
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: synthetics-associate-resource-arn-pattern synthetics-tags-arn-resource-type-grammar
Issue-Shape-Id: com.amazonaws.synthetics#Synthetics
Issue-Key: synthetics|AssociateResource|4xx->4xx|$.Message
Issue-Key: synthetics|ListTagsForResource|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.synthetics#Synthetics
Issue-Trace-Services: com.amazonaws.synthetics#Synthetics
Issue-Commit: 2372aeca9badd45d5273bcd29e356b4654e24168

# synthetics: ValidationException message quotes the @pattern with its ^ and $ anchors

> _Note: this issue was identified against the code base at commit `2372aeca9badd45d5273bcd29e356b4654e24168`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateResource

## Description
2 net-new causes, one shared fault: when a member annotated with a Smithy @pattern trait fails validation, the emulator renders the constraint message by interpolating the trait's regex VERBATIM, including the leading '^' and trailing '$' anchors. AWS renders the same message with the anchors stripped, so every pattern-constraint ValidationException the synthetics emulator serves differs from AWS in the quoted pattern text. Both causes below are the same serializer/validation bug reached through two different operations and two different patterns; neither is covered by any open synthetics issue (the open ones cover DescribeRuntimeVersions' stale catalog, DisassociateResource's wrong error class, and canary not-found status).

Cause 1 of 2: AssociateResource, ResourceArn pattern message.
AWS: Smithy: AssociateResource.ResourceArn targets CanaryArn with @pattern "^arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\\d{1}:\\d{12}:canary:[0-9a-z_\\-]{1,255}$" and @length 1..2048; modeled error ValidationException (httpError 400). The recorded AWS response is HTTP 400, x-amzn-errortype ValidationException, with Message "1 validation error detected: Value '<value>' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\\d{1}:\\d{12}:canary:[0-9a-z_\\-]{1,255}". Fixed text of that message: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the rejected value (taken from the request), the member name in lowerCamel ('resourceArn'), and the pattern itself (taken from the model, with the '^' prefix and '$' suffix removed).
Emulator: same status (400) and same error type, but Message ends with the anchored pattern "^arn:(aws[a-zA-Z-]*)?:synthetics:...{1,255}$" — the leading '^' and trailing '$' are present where AWS has none.
Why: a client that asserts on, parses, or surfaces the validation message (SDK error-message assertions, recorded-response tests, user-facing error text, tooling that extracts the advertised pattern to build its own client-side check) gets a pattern string AWS never emits, and a client-side regex derived from it is double-anchored.
Fix: the shared pattern-constraint message builder used by the synthetics input validation layer — strip a leading '^' and a trailing '$' from the @pattern before interpolating it into the "Member must satisfy regular expression pattern: " message, for every member, not just these two.
Traces: synthetics-associate-resource-arn-pattern#task#2 (cluster also covers #task#3).

Cause 2 of 2: ListTagsForResource, ResourceArn pattern message.
AWS: Smithy: ListTagsForResource.ResourceArn targets ResourceArn with @pattern "^arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\\d{1}:\\d{12}:(canary|group):[0-9a-z_\\-]+$" and @length 1..2048; httpLabel on GET /tags/{ResourceArn}. The recorded AWS response is HTTP 400 with Message "1 validation error detected: Value '<value>' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\\d{1}:\\d{12}:(canary|group):[0-9a-z_\\-]+" — again the model's pattern with the anchors removed. Same fixed text / variable parts as Cause 1; the resource-type alternation '(canary|group)' is part of this member's pattern, so an ARN naming any other resource type (e.g. a ':dashboard:' ARN) is rejected here.
Emulator: HTTP 400 as expected, but Message carries the anchored form "^arn:...[0-9a-z_\\-]+$".
Why: identical to Cause 1 — the advertised pattern is wrong in every ListTagsForResource pattern rejection, so the emulator's message can never match a recorded AWS message.
Fix: same shared pattern-constraint message builder in the synthetics validation layer; fixing it once resolves both causes.
Traces: synthetics-tags-arn-resource-type-grammar#task#4 (cluster also covers #task#5).

## Evidence
Cause 1 — fixture synthetics-associate-resource-arn-pattern step task#2 (AssociateResource), status expected 400 / actual 400, $.Message value_mismatch:
  expected: "1 validation error detected: Value 'arn:aws:synthetics:us-west-2:000000000000:canary:Sim2Real-Upper' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\\d{1}:\\d{12}:canary:[0-9a-z_\\-]{1,255}"
  actual:   "...Member must satisfy regular expression pattern: ^arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\\d{1}:\\d{12}:canary:[0-9a-z_\\-]{1,255}$"
  Difference is exactly the leading '^' and trailing '$'. affected_count 2 (task#2, task#3).

Cause 2 — fixture synthetics-tags-arn-resource-type-grammar step task#4 (ListTagsForResource), status expected 400 / actual 400, $.Message value_mismatch:
  expected: "1 validation error detected: Value 'arn:aws:synthetics:us-west-2:000000000000:dashboard:sim2real-probe-absent-17a6ca48' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\\d{1}:\\d{12}:(canary|group):[0-9a-z_\\-]+"
  actual:   "...Member must satisfy regular expression pattern: ^arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\\d{1}:\\d{12}:(canary|group):[0-9a-z_\\-]+$"
  Difference is exactly the leading '^' and trailing '$'. affected_count 2 (task#4, task#5).

The ARN values above are the recorded requests' inputs and fill the message template; they are not part of the requirement. The requirement is: the quoted pattern equals the member's @pattern with a leading '^' and trailing '$' removed.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture synthetics-associate-resource-arn-pattern, step task#2 — call AssociateResource with a GroupIdentifier and a ResourceArn that violates the canary-ARN @pattern (e.g. one containing an uppercase character in the canary name). Observe HTTP 400 ValidationException and compare $.Message's quoted pattern against the recording: the emulator includes '^' and '$'.
3. Cause 2: replay fixture synthetics-tags-arn-resource-type-grammar, step task#4 — call ListTagsForResource (GET /tags/{ResourceArn}) with an ARN whose resource type is neither 'canary' nor 'group' (e.g. ':dashboard:'). Observe HTTP 400 and the same anchored pattern in $.Message.
4. Expected in both: the message quotes the model's @pattern with the leading '^' and trailing '$' stripped.
