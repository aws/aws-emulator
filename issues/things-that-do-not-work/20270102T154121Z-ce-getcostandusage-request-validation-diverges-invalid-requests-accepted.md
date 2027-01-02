Issue-Source: trace-sweep-divergence
Issue-Trace: ce-cost-and-usage-group-by-principal-key-variants
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ce-cost-and-usage-group-by-principal-key-variants ce-tag-filter-absent-match-option-values cost-and-usage-request-shape-validation cost-explorer-cost-and-usage-validation
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|GetCostAndUsage|4xx->2xx|$.__type
Issue-Key: ce|GetCostAndUsage|4xx->2xx|$.message
Issue-Key: ce|GetCostAndUsage|4xx->2xx|status
Issue-Key: ce|GetCostAndUsage|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Trace-Services: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Commit: 265c38a806ae4c1903c28a868390ac36f2e8efcd

# ce GetCostAndUsage request validation diverges: invalid requests accepted and refusal wording wrong

> _Note: this issue was identified against the code base at commit `265c38a806ae4c1903c28a868390ac36f2e8efcd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCostAndUsage

## Description
Two net-new causes in the Cost Explorer GetCostAndUsage request-validation path. Both are on the same operation and the same service token (ce), and both are about the emulator failing to refuse — or mis-wording its refusal of — a malformed GetCostAndUsage request.

Cause 1 of 2: a malformed GetCostAndUsage request is answered 200 with a cost result instead of 400 ValidationException.
AWS: GetCostAndUsage validates its request before it computes anything and refuses a malformed one with HTTP 400 and the JSON-1.1 error envelope {"__type": "ValidationException", "message": <sentence>}. For the representative recording the offending input is GroupBy[n] with Type=DIMENSION and a Key that is not one of the dimensions Cost Explorer can group by, and the message is the fixed sentence "Group Definition dimension is invalid. Valid values are " followed by the service's fixed list of groupable dimensions — AZ, INSTANCE_TYPE, LINKED_ACCOUNT, OPERATION, PURCHASE_TYPE, SERVICE, USAGE_TYPE, PLATFORM, TENANCY, RECORD_TYPE, LEGAL_ENTITY_NAME, INVOICING_ENTITY, DEPLOYMENT_OPTION, DATABASE_ENGINE, CACHE_ENGINE, INSTANCE_TYPE_FAMILY, REGION, BILLING_ENTITY, RESERVATION_ID, SAVINGS_PLANS_TYPE, SAVINGS_PLAN_ARN, OPERATING_SYSTEM, PAYER_ACCOUNT, PRODUCT_ATTRIBUTE. Every part of that message is fixed text: the only request-derived thing is WHICH member was rejected (the GroupBy entry), and the valid-value list is a property of the service, not of one recording. Note that this groupable set is NARROWER than the model's Dimension enum (Smithy: Dimension enum carries 39 values including RESOURCE_ID, SCOPE, SUBSCRIPTION_ID, IAM_PRINCIPAL, IDENTITY_CENTER_USER/GROUP, ANOMALY_* etc.), so validating against the full enum is not sufficient — the recordings include principal-key variants (IAM_PRINCIPAL / IDENTITY_CENTER_* style keys) that are enum members yet are still refused as group-by dimensions. Smithy: GetCostAndUsage input TimePeriod/Granularity/Metrics required, GroupBy -> GroupDefinitions of GroupDefinition{Type: GroupDefinitionType enum [DIMENSION, TAG, COST_CATEGORY, PRODUCT_ATTRIBUTE], Key: @length 0..1024 @pattern ^[\S\s]*$}; the model does not bind ValidationException to the operation, so it is a service-common error — the 400/ValidationException/message triple is recorded behavior.
Emulator: answers HTTP 200 with a normal GetCostAndUsage result body. There is no __type member and no message member at all ($.__type missing, expected 'ValidationException'; $.message missing). The same cluster covers 8 more steps across four fixtures, i.e. the whole family of shape/value validation on this operation (invalid group-by dimension, tag-filter MatchOptions values, request-shape validation, and three further validation steps in cost-explorer-cost-and-usage-validation) — every one of them is accepted with 200 rather than refused.
Why: a client that sends a bad GroupBy, a bad tag filter or an otherwise malformed request gets a 200 and a plausible-looking cost report instead of an error. SDK-level validation tests and retry/error-handling branches never fire, and worse, callers silently consume numbers that AWS would never have produced for that request — the malformed grouping is ignored rather than rejected, so the result is attributed to a grouping the caller did not get.
Fix: the GetCostAndUsage handler's input validation in the costexplorer service crate — add the pre-computation validation pass (group-definition dimension set, tag/filter match options, request shape) and have it raise the JSON-1.1 ValidationException envelope with HTTP 400 instead of falling through to the result builder.
Traces: ce-cost-and-usage-group-by-principal-key-variants#task#1 (representative), plus ce-cost-and-usage-group-by-principal-key-variants#task#2, #task#3, ce-tag-filter-absent-match-option-values#task#1, cost-and-usage-request-shape-validation#task#2, cost-explorer-cost-and-usage-validation#task#4, #task#5, #task#6.

Cause 2 of 2: the invalid-time-period refusal carries an emulator-authored sentence instead of AWS's ValidationException message.
AWS: when TimePeriod is not acceptable, GetCostAndUsage refuses with HTTP 400 ValidationException and the fixed sentence "Time period is invalid. Valid format is yyyy-MM-ddThh:mm:ssZ." That sentence has no variable parts: it is fixed text naming the accepted format, and it is what AWS returns for this refusal class regardless of which date was wrong. Smithy: DateInterval.Start/End are @required YearMonthDay, @length 0..40, @pattern ^(\d{4}-\d{2}-\d{2})(T\d{2}:\d{2}:\d{2}Z)?$; ValidationException is a service-common error, so the exact message is recorded behavior.
Emulator: status 400 and __type ValidationException are correct, but the message is 'end date past the beginning of next month' — a self-authored lower-case phrase describing the emulator's own internal check, not AWS's sentence.
Why: clients and tests that match on the error message (Cost Explorer does not give a distinct error code per validation failure, so the message is the only discriminator) fail to recognise the refusal, and a caller cannot learn the accepted timestamp format from the response as AWS intends.
Fix: the GetCostAndUsage time-period validation in the costexplorer service crate — emit AWS's fixed ValidationException sentence for every invalid-time-period refusal instead of the internal condition's own wording.
Traces: cost-explorer-cost-and-usage-validation#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health 200).

Cause 1 — fixture ce-cost-and-usage-group-by-principal-key-variants, step task#1, verdict mismatch, divergence_key service=ce|GetCostAndUsage|status=400->200|keys=$.__type,$.message,status:
  status: expected 400, got 200
  $.__type: missing (expected 'ValidationException', got None)
  $.message: missing (expected 'Group Definition dimension is invalid. Valid values are AZ, INSTANCE_TYPE, LINKED_ACCOUNT, OPERATION, PURCHASE_TYPE, SERVICE, USAGE_TYPE, PLATFORM, TENANCY, RECORD_TYPE, LEGAL_ENTITY_NAME, INVOICING_ENTITY, DEPLOYMENT_OPTION, DATABASE_ENGINE, CACHE_ENGINE, INSTANCE_TYPE_FAMILY, REGION, BILLING_ENTITY, RESERVATION_ID, SAVINGS_PLANS_TYPE, SAVINGS_PLAN_ARN, OPERATING_SYSTEM, PAYER_ACCOUNT, PRODUCT_ATTRIBUTE', got None)
  affected_count 8: ce-cost-and-usage-group-by-principal-key-variants#task#1/#task#2/#task#3, ce-tag-filter-absent-match-option-values#task#1, cost-and-usage-request-shape-validation#task#2, cost-explorer-cost-and-usage-validation#task#4/#task#5/#task#6

Cause 2 — fixture cost-explorer-cost-and-usage-validation, step task#3, verdict mismatch, divergence_key service=ce|GetCostAndUsage|status=400->400|keys=$.message:
  expected status 400, actual status 400 (status and __type agree)
  $.message: value_mismatch (expected 'Time period is invalid. Valid format is yyyy-MM-ddThh:mm:ssZ.', got 'end date past the beginning of next month')

Neither cluster carries a stub_path or an owned_by, so neither is already filed. No open issue names GetCostAndUsage (list_existing_issues query 'GetCostAndUsage' returns none); the only other open ce issue, 20270101T220306Z-ce-createanomalymonitor-over-50-user-tag-refusal-uses.md, is about CreateAnomalyMonitor tag-set wording and does not cover either cause.

## Steps to Reproduce
1. git_clone() and boot the emulator from the checkout.
2. replay_wire_corpus() over trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture ce-cost-and-usage-group-by-principal-key-variants step task#1 — POST a GetCostAndUsage (JSON-1.1, X-Amz-Target AWSInsightsIndexService.GetCostAndUsage) whose GroupBy contains {"Type":"DIMENSION","Key":<a key that is not a groupable dimension, e.g. a principal-key variant>} together with a valid TimePeriod, Granularity and Metrics. Expect HTTP 400 with {"__type":"ValidationException","message":"Group Definition dimension is invalid. Valid values are AZ, INSTANCE_TYPE, ... PRODUCT_ATTRIBUTE"}; observe HTTP 200 and a cost-result body with no __type/message. The same is observable on the other 8 steps of the cluster (tag-filter MatchOptions values, request-shape validation).
4. Cause 2: replay fixture cost-explorer-cost-and-usage-validation step task#3 — POST a GetCostAndUsage whose TimePeriod is not acceptable (end date beyond the allowed window). Expect HTTP 400 ValidationException with message 'Time period is invalid. Valid format is yyyy-MM-ddThh:mm:ssZ.'; observe HTTP 400 ValidationException with message 'end date past the beginning of next month'.
