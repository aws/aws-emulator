Issue-Source: trace-sweep-divergence
Issue-Trace: aggregate-resource-config-source-region-length-bound
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: aggregate-resource-config-source-region-length-bound stored-query-arn-length-bound conformance-pack-details-resource-id-element-length put-config-rule-policy-runtime-length-and-pattern put-config-rule-source-detail-message-type-values
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|GetAggregateResourceConfig|4xx->4xx|$.message
Issue-Key: config|PutStoredQuery|4xx->4xx|$.message
Issue-Key: config|GetConformancePackComplianceDetails|4xx->4xx|$.message
Issue-Key: config|PutConfigRule|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 91c8fad5731a2c36c81e1582f504c9613ee42ea5

# config: ValidationException messages drop violations and misname members

> _Note: this issue was identified against the code base at commit `91c8fad5731a2c36c81e1582f504c9613ee42ea5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAggregateResourceConfig

## Description
The emulator's AWS Config constraint-violation renderer diverges from AWS's framework message in three consistent ways: it reports only one violation where AWS reports every violation the member incurs, it labels list-element violations with a synthetic index path instead of AWS's aggregated list form, and it labels nested-structure members by their top-level shape name instead of their request path. The HTTP status (400) and the error class are right in every case; the `message` text is wrong, and the message is a requirement. 4 net-new causes, all on service `config`.

Cause 1 of 4: GetAggregateResourceConfig reports only the length violation of an empty ResourceIdentifier.SourceRegion.
AWS: an empty string in ResourceIdentifier.SourceRegion violates two constraints at once, and AWS's framework message enumerates BOTH, prefixed with the violation count: `2 validation errors detected: Value '<value>' at 'resourceIdentifier.sourceRegion' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '<value>' at 'resourceIdentifier.sourceRegion' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9-]+`. Fixed text: `N validation error(s) detected: `, `Value '` / `' at '` / `' failed to satisfy constraint: `, `Member must have length greater than or equal to <min>`, `Member must satisfy regular expression pattern: <pattern>`, clauses joined by `; `. Variable parts: the count N, the offending value, the member path, the bound and the pattern, all taken from the request and the member's constraints. Smithy: GetAggregateResourceConfig input ResourceIdentifier -> AggregateResourceIdentifier.SourceRegion targets AwsRegion @length min 1 max 64; the [a-z0-9-]+ pattern is not on the modelled shape, so that clause is recorded behavior only (AWS's frontend enforces it).
Emulator: emits `1 validation error detected: Value '' at 'resourceIdentifier.sourceRegion' failed to satisfy constraint: Member must have length greater than or equal to 1` — the pattern clause is missing and the count is consequently 1.
Why: a client (or an SDK test) that asserts on the full violation set, or that parses the count prefix, sees AWS's second violation disappear; a caller fixing only the reported violation still fails on AWS for the unreported one.
Fix: the request-validation layer for GetAggregateResourceConfig (the shared Config constraint renderer) — it must collect all violations a member incurs and render them as one counted, semicolon-joined message.
Traces: aggregate-resource-config-source-region-length-bound#task#4.

Cause 2 of 4: PutStoredQuery reports only the length violation of an empty QueryArn.
AWS: an empty QueryArn violates both the pattern and the length minimum, and AWS reports both, pattern first: `2 validation errors detected: Value '' at 'QueryArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-z\-]*:config:[a-z\-\d]+:\d+:stored-query/[a-zA-Z0-9-_]+/query-[a-zA-Z\d-_/]+$; Value '' at 'QueryArn' failed to satisfy constraint: Member must have length greater than or equal to 1`. Smithy: QueryArn @length 1..500, @pattern ^arn:aws[a-z\-]*:config:[a-z\-\d]+:\d+:stored-query/[a-zA-Z0-9-_]+/query-[a-zA-Z\d-_/]+$ — both clauses are modelled, and the pattern is reproduced verbatim including its anchors.
Emulator: emits `1 validation error detected: Value '' at 'QueryArn' failed to satisfy constraint: Member must have length greater than or equal to 1` — the pattern violation and the count are wrong.
Why: same as cause 1; additionally the client never learns the ARN format it must satisfy, which is the one piece of information this refusal exists to carry.
Fix: the PutStoredQuery input validation / shared renderer — evaluate @pattern as well as @length and emit both clauses in AWS's order.
Traces: stored-query-arn-length-bound#task#4.

Cause 3 of 4: GetConformancePackComplianceDetails labels an over-long resource-id list element with a per-element index path instead of AWS's aggregated list form.
AWS: for a too-long element inside Filters.ResourceIds, AWS reports the violation against the LIST member, quoting the whole list value in brackets and listing the member's constraint set: `1 validation error detected: Value '[<element>, ...]' at 'filters.resourceIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must not be null]`. Fixed text: the `Member must satisfy constraint: [...]` wrapper and its three bracketed clauses in that order; variable parts: the rendered list value and the bounds. Smithy: GetConformancePackComplianceDetails.Filters -> ConformancePackEvaluationFilters.ResourceIds targets ConformancePackComplianceResourceIds (@length 0..5) whose member targets StringWithCharLimit256 (@length 1..256).
Emulator: emits `1 validation error detected: Value '<element>' at 'filters.resourceIds.1.member' failed to satisfy constraint: Member must have length less than or equal to 256` — it quotes the bare element instead of the bracketed list, invents the path suffix `.1.member`, and emits a single bound clause instead of the bracketed constraint set.
Why: the member path a client logs, matches on, or shows a user names a path AWS never produces, and the reported constraint set is incomplete, so the refusal cannot be mapped back to the list member that caused it.
Fix: the collection-member branch of the Config validation renderer — render list-member violations against the list path with the bracketed value and the member's full constraint set.
Traces: conformance-pack-details-resource-id-element-length#task#2 (also conformance-pack-details-resource-id-element-length#task#3 in the same cluster).

Cause 4 of 4: PutConfigRule names the MaximumExecutionFrequency member by its shape name instead of its request path.
AWS: an out-of-enum MaximumExecutionFrequency inside the ConfigRule structure is reported at its request path: `1 validation error detected: Value '<value>' at 'configRule.maximumExecutionFrequency' failed to satisfy constraint: Member must satisfy enum value set: [TwentyFour_Hours, Twelve_Hours, Three_Hours, Six_Hours, One_Hour]`. Fixed text: the framework sentence and the `Member must satisfy enum value set: [...]` clause; variable parts: the rejected value, the member path, and the value set (which AWS renders in this order, not the model's declaration order). Smithy: PutConfigRule input ConfigRule (required) -> ConfigRule.MaximumExecutionFrequency targets the MaximumExecutionFrequency enum with values One_Hour, Three_Hours, Six_Hours, Twelve_Hours, TwentyFour_Hours.
Emulator: emits the same sentence but at `'MaximumExecutionFrequency'` — the nested path prefix `configRule.` is dropped and the member is spelled with its shape's initial capital rather than the lowerCamel request path AWS uses.
Why: for an operation whose input is one nested structure, the member path is the only thing telling the caller WHICH field of which structure was rejected; a client that keys remediation off the path (or asserts it) diverges, and the same defect will mislabel every other nested ConfigRule member.
Fix: the Config validation renderer's path construction — build the path from the request's member chain (lowerCamel, dotted from the top-level input member) rather than from the target shape's name.
Traces: put-config-rule-policy-runtime-length-and-pattern#task#4 (also put-config-rule-source-detail-message-type-values#task#3 in the same cluster).

No open issue covers these; searches for existing config validation-message issues returned none matching this renderer.

## Evidence
Cause 1 — aggregate-resource-config-source-region-length-bound#task#4, GetAggregateResourceConfig, status 400 both sides, $.message value_mismatch:
  expected "2 validation errors detected: Value '' at 'resourceIdentifier.sourceRegion' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'resourceIdentifier.sourceRegion' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9-]+"
  actual   "1 validation error detected: Value '' at 'resourceIdentifier.sourceRegion' failed to satisfy constraint: Member must have length greater than or equal to 1"

Cause 2 — stored-query-arn-length-bound#task#4, PutStoredQuery, status 400 both sides, $.message value_mismatch:
  expected "2 validation errors detected: Value '' at 'QueryArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-z\\-]*:config:[a-z\\-\\d]+:\\d+:stored-query/[a-zA-Z0-9-_]+/query-[a-zA-Z\\d-_/]+$; Value '' at 'QueryArn' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual   "1 validation error detected: Value '' at 'QueryArn' failed to satisfy constraint: Member must have length greater than or equal to 1"

Cause 3 — conformance-pack-details-resource-id-element-length#task#2 (cluster also covers #task#3), GetConformancePackComplianceDetails, status 400 both sides, $.message value_mismatch:
  expected "1 validation error detected: Value '[<over-long element>]' at 'filters.resourceIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must not be null]"
  actual   "1 validation error detected: Value '<over-long element>' at 'filters.resourceIds.1.member' failed to satisfy constraint: Member must have length less than or equal to 256"
  (the recorded element is a filler string of repeated characters; its literal content is not part of the requirement — the bracketed list rendering, the 'filters.resourceIds' path and the three-clause constraint set are)

Cause 4 — put-config-rule-policy-runtime-length-and-pattern#task#4 (cluster also covers put-config-rule-source-detail-message-type-values#task#3), PutConfigRule, status 400 both sides, $.message value_mismatch:
  expected "1 validation error detected: Value 'Hourly' at 'configRule.maximumExecutionFrequency' failed to satisfy constraint: Member must satisfy enum value set: [TwentyFour_Hours, Twelve_Hours, Three_Hours, Six_Hours, One_Hour]"
  actual   "1 validation error detected: Value 'Hourly' at 'MaximumExecutionFrequency' failed to satisfy constraint: Member must satisfy enum value set: [TwentyFour_Hours, Twelve_Hours, Three_Hours, Six_Hours, One_Hour]"

Model citations: AggregateResourceIdentifier.SourceRegion -> AwsRegion @length 1..64; QueryArn @length 1..500 + @pattern ^arn:aws[a-z\-]*:config:[a-z\-\d]+:\d+:stored-query/[a-zA-Z0-9-_]+/query-[a-zA-Z\d-_/]+$; ConformancePackEvaluationFilters.ResourceIds -> ConformancePackComplianceResourceIds @length 0..5, member StringWithCharLimit256 @length 1..256; MaximumExecutionFrequency enum values [One_Hour, Three_Hours, Six_Hours, Twelve_Hours, TwentyFour_Hours].

## Steps to Reproduce
1. Cause 1: replay aggregate-resource-config-source-region-length-bound, task#4 — GetAggregateResourceConfig with ResourceIdentifier.SourceRegion = "" . Expect a '2 validation errors detected' message naming both the length minimum and the [a-z0-9-]+ pattern; the emulator reports only the length violation with a count of 1.
2. Cause 2: replay stored-query-arn-length-bound, task#4 — PutStoredQuery with QueryArn = "" . Expect a '2 validation errors detected' message naming the QueryArn pattern then the length minimum; the emulator reports only the length violation.
3. Cause 3: replay conformance-pack-details-resource-id-element-length, task#2 (and task#3) — GetConformancePackComplianceDetails with Filters.ResourceIds containing an element longer than 256 characters. Expect the violation at 'filters.resourceIds' with the bracketed list value and the three-clause constraint set; the emulator reports it at 'filters.resourceIds.1.member' with a single clause.
4. Cause 4: replay put-config-rule-policy-runtime-length-and-pattern, task#4 (and put-config-rule-source-detail-message-type-values, task#3) — PutConfigRule with ConfigRule.MaximumExecutionFrequency set to a value outside the enum. Expect the path 'configRule.maximumExecutionFrequency'; the emulator emits 'MaximumExecutionFrequency'.
5. In each case compare the response's $.message against the expected text (status is 400 on both sides).
