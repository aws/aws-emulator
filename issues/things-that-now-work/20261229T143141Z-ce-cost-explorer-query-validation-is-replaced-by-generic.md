Issue-Source: trace-sweep-divergence
Issue-Trace: cost-and-usage-cost-category-key-length
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cost-and-usage-cost-category-key-length cost-explorer-cost-and-usage-tag-value-length cost-explorer-cost-categories-sort-order-values
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|GetCostAndUsage|2xx->4xx|$.DimensionValueAttributes
Issue-Key: ce|GetCostAndUsage|2xx->4xx|$.ResultsByTime
Issue-Key: ce|GetCostAndUsage|2xx->4xx|status
Issue-Key: ce|GetCostAndUsage|4xx->4xx|$.message
Issue-Key: ce|GetCostCategories|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Trace-Services: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# Cost Explorer query validation is replaced by generic Smithy constraint checks, refusing a valid filter key and mis-wording two refusals

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCostAndUsage

## Description
Three net-new causes, one fault: Cost Explorer validates query-shaped request members (Expression filters, SortBy) with its OWN query validation, which both accepts values the model's constraints would reject and refuses others with a service-authored sentence. The emulator instead runs the generic modeled-constraint check over those members, so it refuses requests AWS accepts and, where both refuse, serves the generic "1 validation error detected: ..." sentence where AWS serves a service-specific one.

Cause 1 of 3: GetCostAndUsage refuses a Filter.CostCategories key that AWS accepts.
AWS: Smithy: GetCostAndUsage.Filter -> Expression; Expression.CostCategories -> CostCategoryValues, whose Key targets CostCategoryName (@length 1..50, @pattern ^(?! )[\\p{L}\\p{N}\\p{Z}-_]*(?<! )$). The recording shows Cost Explorer does NOT apply those shape constraints to a filter key: the request is accepted and answered 200 with an empty result set for the window - ResultsByTime: [{Estimated: true, Groups: [], TimePeriod: {Start, End}, Total: {UnblendedCost: {Amount: "0", Unit: "USD"}}}] and DimensionValueAttributes: []. A key that matches no cost category simply matches no cost, giving a zero-amount total rather than a refusal (model: GetCostAndUsage declares no ValidationException at all; its modeled errors are BillExpiration/BillingViewHealthStatus/DataUnavailable/InvalidNextToken/LimitExceeded/RequestChanged/ResourceNotFound).
Emulator: answers 400 with a ValidationException body; ResultsByTime and DimensionValueAttributes are absent.
Why: a client filtering cost by a cost-category key the account does not define (a perfectly legal query) gets an error instead of the zero-cost result, so cost dashboards and reconciliation jobs fail outright instead of reporting zero.
Fix: GetCostAndUsage's handler/validation - the Expression filter members must not be gated by the CostCategoryName shape constraints; an unmatched key resolves to an empty result set.
Traces: cost-and-usage-cost-category-key-length#task#3.

Cause 2 of 3: the empty-key Expression rule is reported as a modeled min-length violation.
AWS: an empty-string CostCategories key is NOT rejected as a length violation; it is rejected by Cost Explorer's own Expression rule with 400, __type ValidationException and the fixed sentence "When CostCategories expression's key is empty string, values should be empty too" (no variable parts; the whole sentence is fixed text). This matches the CostCategoryValues documentation, which states that a Key without Values, or ABSENT combined with Values, fails with a ValidationException - i.e. the key/values combination is the rule, not the key's length.
Emulator: 400/ValidationException with "1 validation error detected: Value '' at 'filter.costCategories.key' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: the client is told the key is too short when the service's actual complaint is that a non-empty Values list accompanied an empty key - the remediation implied by the message is wrong.
Fix: GetCostAndUsage's filter validation - implement the Expression key/values rule and emit its sentence, instead of applying CostCategoryName @length to the filter key.
Traces: cost-and-usage-cost-category-key-length#task#4 (cluster of 2, also cost-explorer-cost-and-usage-tag-value-length#task#1).

Cause 3 of 3: GetCostCategories refuses an out-of-set SortBy.SortOrder with the generic enum sentence.
AWS: Smithy: GetCostCategories.SortBy -> SortDefinitions of SortDefinition{Key, SortOrder: SortOrder enum [ASCENDING, DESCENDING]}. Recorded: 400, __type ValidationException, message "Metrics sorting order is not valid, valid value is ASCENDING or DESCENDING" - a fixed sentence with no variable parts: it names neither the rejected value nor the member path.
Emulator: 400/ValidationException with "1 validation error detected: Value 'UPWARD' at 'sortBy.1.member.sortOrder' failed to satisfy constraint: Member must satisfy enum value set: [DESCENDING, ASCENDING]".
Why: a client matching the documented sorting-order refusal text never sees it, and the emulator's sentence leaks an element path ('.1.member.') that is not part of the AWS API.
Fix: GetCostCategories' validation - validate SortBy.SortOrder as a service-level query check that emits the sorting-order sentence, ahead of (and instead of) the generic enum constraint check.
Traces: cost-explorer-cost-categories-sort-order-values#task#3 (cluster of 2, also #task#4).

## Evidence
Cause 1 - fixture cost-and-usage-cost-category-key-length step task#3, GetCostAndUsage: status expected 200, got 400; $.ResultsByTime missing (expected [{'Estimated': True, 'Groups': [], 'TimePeriod': {'End': '<window end>', 'Start': '<window start>'}, 'Total': {'UnblendedCost': {'Amount': '0', 'Unit': 'USD'}}}], got None); $.DimensionValueAttributes missing (expected [], got None). Cluster service=ce|GetCostAndUsage|status=200->400|keys=$.DimensionValueAttributes,$.ResultsByTime,status.

Cause 2 - fixture cost-and-usage-cost-category-key-length step task#4, GetCostAndUsage, 400 expected and got, $.message value_mismatch.
  expected: "When CostCategories expression's key is empty string, values should be empty too"
  actual:   "1 validation error detected: Value '' at 'filter.costCategories.key' failed to satisfy constraint: Member must have length greater than or equal to 1"
  (2 steps; also cost-explorer-cost-and-usage-tag-value-length#task#1)

Cause 3 - fixture cost-explorer-cost-categories-sort-order-values step task#3, GetCostCategories, 400 expected and got, $.message value_mismatch.
  expected: "Metrics sorting order is not valid, valid value is ASCENDING or DESCENDING"
  actual:   "1 validation error detected: Value 'UPWARD' at 'sortBy.1.member.sortOrder' failed to satisfy constraint: Member must satisfy enum value set: [DESCENDING, ASCENDING]"
  (2 steps; also #task#4)

Model evidence: smithy_query query=operation - GetCostAndUsage and GetCostCategories declare NO ValidationException (errors are BillExpiration/BillingViewHealthStatus/DataUnavailable/InvalidNextToken/LimitExceeded/RequestChanged/ResourceNotFound), so every ValidationException here is framework-level and its wording is recorded behavior only. CostCategoryValues.Key -> CostCategoryName @length 1..50; SortOrder enum [ASCENDING, DESCENDING]; the CostCategoryValues doc states the Key/Values combination (not its length) is what fails with ValidationException.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture cost-and-usage-cost-category-key-length step task#3: GetCostAndUsage with a Filter.CostCategories key outside the CostCategoryName length bound. Expect 200 with a zero-amount ResultsByTime entry; the emulator answers 400.
3. Replay the same fixture's step task#4: GetCostAndUsage with Filter.CostCategories Key = "" and a non-empty Values list. Compare $.message with "When CostCategories expression's key is empty string, values should be empty too".
4. Replay cost-explorer-cost-categories-sort-order-values step task#3: GetCostCategories with SortBy[].SortOrder outside [ASCENDING, DESCENDING]. Compare $.message with "Metrics sorting order is not valid, valid value is ASCENDING or DESCENDING".
