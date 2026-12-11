Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.esm-empty-kms-key-arn-stops-filter-criteria-encryption
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.esm-empty-kms-key-arn-stops-filter-criteria-encryption|run#33|Timeout|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: b80f306c9cc98891b5199aaceb2c1745be279c4b

# lambda: the KMS-encrypted FilterCriteria event-source-mapping flow reaches no verdict — the mapping never becomes readable/settled and ListEventSourceMappings never reveals the criteria after KMSKeyArn is cleared (check killed at its 60 s budget)

> _Note: this issue was identified against the code base at commit `b80f306c9cc98891b5199aaceb2c1745be279c4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventSourceMapping

## Description
Cause 1 of 1: the control-plane flow "create a Disabled SQS event source mapping whose FilterCriteria are encrypted with a customer managed KMS key, then clear the key with UpdateEventSourceMapping(KMSKeyArn=\"\") and watch ListEventSourceMappings start showing those criteria" never completes against the emulator. Failing check: lambda.esm-empty-kms-key-arn-stops-filter-criteria-encryption.

AWS: Smithy (lambda, com-amazonaws-lambda-awsgirapiservice) — UpdateEventSourceMapping, HTTP PUT /2015-03-31/event-source-mappings/{UUID}, success code 202, output shape EventSourceMappingConfiguration carrying State, StateTransitionReason, FilterCriteria, FilterCriteriaError and KMSKeyArn; UpdateEventSourceMapping.KMSKeyArn targets KMSKeyArn with @length min 0 / max 10000 and pattern ^(arn:(aws[a-zA-Z-]*)?:[a-z0-9-.]+:.*)|()$ — the empty alternative is part of the pattern, so KMSKeyArn="" is a legal value whose meaning is "stop encrypting the filter criteria with a customer key". ListEventSourceMappings is GET /2015-03-31/event-source-mappings (paginated on Marker/NextMarker, items EventSourceMappings) and returns the same EventSourceMappingConfiguration members. Recorded behavior only for the two sequencing facts the check asserts (they are prose in the Lambda event-filtering guide, not in the model): (a) a mapping created with Enabled=false leaves its transient State (Creating/Updating/Disabling) and settles on State "Disabled"; (b) while a customer key encrypts the criteria, the list form omits FilterCriteria (null) while GetEventSourceMapping still returns them, and once the key is dropped the list form shows them again.

Emulator: the check never reaches any assertion — the replay reports `Error: Check timed out after 60.0s` with no AWS error code, no non-2xx response and no assertion message. Every bounded wait in the check is a poll over emulator responses: GetEventSourceMapping polled until State == "Disabled" (asserting meanwhile that State stays in Creating/Updating/Disabling), and after the KMSKeyArn="" update a ListEventSourceMappings loop polled until the entry's FilterCriteria stops being null. One of those predicates is never satisfied, so the flow makes no progress and the harness kills the check. Hypothesis (neither the model nor the recording states which): either the mapping never leaves its transient State so the first settle poll spins, or UpdateEventSourceMapping does not drop the key / ListEventSourceMappings keeps redacting FilterCriteria, so the second poll spins.

Why: a client that creates a mapping and waits for it to settle before using it — which is the documented way to use CreateEventSourceMapping/UpdateEventSourceMapping, since both answer 202 with a transient State — waits forever. A client that reads filter criteria back through ListEventSourceMappings after removing the customer key sees them permanently reported as absent, and cannot distinguish "no filter configured" from "filter present but redacted".

Fix: the lambda event-source-mapping state machine (the transition that must land on Disabled for an Enabled=false mapping) plus the UpdateEventSourceMapping handler's KMSKeyArn clearing and the FilterCriteria redaction rule shared by the GetEventSourceMapping and ListEventSourceMappings serializers. No open issue carries this check: the nearest neighbours are 20261209T095639Z-lambda-control-plane-10-net-new-causes-capacity.md (which owns the sibling check lambda.update-event-source-mapping-empty-kms-key-arn-stops-filter-criteria-encryption) and 20261201T132456Z-lambda-an-event-source-mapping-has-no-mid.md (mid-transition conflict window); neither covers this flow's failure to settle or the list-side redaction.

Traces: lambda.esm-empty-kms-key-arn-stops-filter-criteria-encryption.

## Evidence
Expected (AWS): CreateEventSourceMapping(FunctionName=<fn>, EventSourceArn=<queue arn>, Enabled=false, BatchSize=1, FilterCriteria={"Filters":[{"Pattern":"{\"body\":{\"tier\":[\"gold\"]}}"}]}, KMSKeyArn=<cmk arn>) → 202; GetEventSourceMapping polled a bounded number of times reports State "Disabled" with KMSKeyArn = the key and FilterCriteria = the filter, while ListEventSourceMappings(FunctionName=<fn>) reports that UUID with FilterCriteria absent/null. Then UpdateEventSourceMapping(UUID=<uuid>, KMSKeyArn="") → 202; the mapping settles again on State "Disabled" with no KMSKeyArn and the same FilterCriteria, and ListEventSourceMappings now reports FilterCriteria equal to the filter.

Actual (emulator): the check produces no verdict at all — replay detail is exactly `Error: Check timed out after 60.0s`. No ClientError was raised and no assertion fired, so one of the emulator-driven polls above never satisfied its predicate within the harness budget: the mapping never reported State "Disabled", or the post-update ListEventSourceMappings entry never stopped reporting FilterCriteria as null.

## Steps to Reproduce
1. CreateKey (KMS) with a policy allowing kms:Decrypt to lambda.<region>.amazonaws.com for the account; CreateQueue (SQS); CreateRole (IAM) trusting lambda.amazonaws.com and granting sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the queue.
2. CreateFunction (runtime python3.13, handler app.handler, a trivial zip).
3. CreateEventSourceMapping(FunctionName=<fn>, EventSourceArn=<queue arn>, Enabled=false, BatchSize=1, FilterCriteria={"Filters":[{"Pattern":"{\"body\":{\"tier\":[\"gold\"]}}"}]}, KMSKeyArn=<key arn>).
4. Poll GetEventSourceMapping(UUID) until State leaves Creating/Updating/Disabling — observe that it never reaches "Disabled".
5. Call ListEventSourceMappings(FunctionName=<fn>) and check whether the entry omits FilterCriteria while the key is set.
6. Call UpdateEventSourceMapping(UUID=<uuid>, KMSKeyArn=""), then poll ListEventSourceMappings(FunctionName=<fn>) and observe whether FilterCriteria ever becomes non-null.
7. Replay the behavioral check lambda.esm-empty-kms-key-arn-stops-filter-criteria-encryption to reproduce the 60 s timeout.
