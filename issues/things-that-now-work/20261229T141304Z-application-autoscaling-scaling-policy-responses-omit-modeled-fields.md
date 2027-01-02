Issue-Source: trace-sweep-divergence
Issue-Trace: application-autoscaling-policy-type-outside-its-three-values-rejected
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-autoscaling-policy-type-outside-its-three-values-rejected application-autoscaling-target-tracking-metric-query-id-length-bounds application-autoscaling-target-tracking-metric-query-name-and-stat-character-grammar applicationautoscaling-target-tracking-metric-math-expression-character-grammar applicationautoscaling-scaling-policy-service-namespace-outside-enum
Issue-Shape-Id: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Key: application-autoscaling|DescribeScalingPolicies|2xx->2xx|$.ScalingPolicies[*].TargetTrackingScalingPolicyConfiguration.CustomizedMetricSpecification.Dimensions
Issue-Key: application-autoscaling|PutScalingPolicy|2xx->2xx|$.Alarms[*]
Issue-Key: application-autoscaling|DescribeScalingPolicies|2xx->2xx|$.ScalingPolicies[*].Alarms[*]
Issue-Related: 20261229T141304Z-application-autoscaling-putscalingpolicy-skips-metric-query-grammar-and.md
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Commit: 1b9141039065f1dec25a3839dc0bc7321450b856

# application-autoscaling: scaling-policy responses omit modeled fields and emit a stale policyType enum set

> _Note: this issue was identified against the code base at commit `1b9141039065f1dec25a3839dc0bc7321450b856`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
Four causes in how the emulator builds scaling-policy responses: the policyType validation message carries the wrong enum value set, an empty Dimensions list is dropped instead of serialized, and the CloudWatch alarm set a DynamoDB target-tracking policy creates is one alarm short — both on the PutScalingPolicy response and on the DescribeScalingPolicies view of the same policy.

Cause 1 of 4 — the policyType ValidationException message lists the wrong enum value set, in the wrong order (fixture application-autoscaling-policy-type-outside-its-three-values-rejected, step task#6).
AWS: Smithy models PutScalingPolicy.PolicyType as enum PolicyType; the on-disk model lists values [StepScaling, TargetTrackingScaling, PredictiveScaling], but the recording shows the live service enumerating four values in sorted order. Recorded behavior: HTTP 400, __type ValidationException, message "1 validation error detected: Value '<value>' at 'policyType' failed to satisfy constraint: Member must satisfy enum value set: [PredictiveScaling, RightSizing, StepScaling, TargetTrackingScaling]". Fixed text: "1 validation error detected: Value '", "' at 'policyType' failed to satisfy constraint: Member must satisfy enum value set: " and the bracketed value set itself, which is a property of the service (all four members, lexicographically ordered) and not of the request; the only request-derived part is the rejected value.
Emulator: returns HTTP 400 with the right shape but the set "[StepScaling, PredictiveScaling, TargetTrackingScaling]" — RightSizing missing and the members unordered.
Why: the enum set in the message is how a client (or a human reading a log) learns which policy types the service accepts; an emulator that omits RightSizing teaches the client that a value AWS accepts is invalid, and the differing order breaks any assertion on the message text.
Fix: PutScalingPolicy's validation — the policyType enum value set used to render the message (add RightSizing, emit members lexicographically sorted).
Traces: application-autoscaling-policy-type-outside-its-three-values-rejected#task#6 and #task#7.

Cause 2 of 4 — DescribeScalingPolicies drops an empty CustomizedMetricSpecification.Dimensions list (fixture application-autoscaling-target-tracking-metric-query-id-length-bounds, step task#10).
AWS: Smithy — CustomizedMetricSpecification.Dimensions targets MetricDimensions, a list with no @sparse and no default; AWS serializes the member as a present, empty JSON array for a policy created without dimensions, so the response contains "Dimensions": [].
Emulator: omits the member entirely — the key is absent from the returned TargetTrackingScalingPolicyConfiguration.CustomizedMetricSpecification.
Why: a client that reads the field unconditionally (or round-trips the described configuration straight back into PutScalingPolicy) gets a null where AWS gives an empty collection, which either throws on dereference or silently changes the policy on the way back.
Fix: DescribeScalingPolicies' serializer for CustomizedMetricSpecification — emit the empty list rather than suppressing an empty collection.
Traces: application-autoscaling-target-tracking-metric-query-id-length-bounds#task#10; application-autoscaling-target-tracking-metric-query-name-and-stat-character-grammar#task#10; applicationautoscaling-target-tracking-metric-math-expression-character-grammar#task#9.

Cause 3 of 4 — PutScalingPolicy creates one alarm too few for a DynamoDB table target-tracking policy (fixture applicationautoscaling-scaling-policy-service-namespace-outside-enum, step task#6).
AWS: recorded behavior only (the model types the response member Alarms as a list of Alarm with required AlarmName/AlarmARN but does not state how many alarms a policy creates). The recording shows a target-tracking policy on a dynamodb:table:*CapacityUnits dimension returning three alarms, the third being the ProvisionedCapacityLow alarm, named TargetTracking-<resourceId>-ProvisionedCapacityLow-<uuid> with the matching arn:aws:cloudwatch:<region>:<account>:alarm:<that name>. The name's fixed parts are the "TargetTracking-" prefix and the "-ProvisionedCapacityLow-" role token; the resource id comes from the request and the uuid suffix and region/account are per-run values, so only the presence of the third alarm and its role token are the requirement.
Emulator: returns only two alarms — $.Alarms[2] is absent.
Why: a client that enumerates the returned Alarms to tag, mute or clean up the alarms backing a policy misses one alarm entirely, and any count assertion on the provisioned-capacity alarm pair fails.
Fix: PutScalingPolicy's handler/state — the alarm set synthesized for DynamoDB-dimension target-tracking policies must include the ProvisionedCapacityLow alarm alongside the two it already creates.
Traces: applicationautoscaling-scaling-policy-service-namespace-outside-enum#task#6.

Cause 4 of 4 — the same alarm is missing from the DescribeScalingPolicies view (fixture applicationautoscaling-scaling-policy-service-namespace-outside-enum, step task#7).
AWS: DescribeScalingPolicies reports the policy's full alarm set, so ScalingPolicies[0].Alarms contains the same three alarms the create call returned, including the ProvisionedCapacityLow one.
Emulator: ScalingPolicies[0].Alarms[2] is absent, mirroring Cause 3.
Why: the gap is durable rather than only in the create response, so a client that discovers alarms by describing existing policies never sees the third alarm either.
Fix: the policy state that records the created alarms, read back by DescribeScalingPolicies — it clears with Cause 3 once the alarm set is complete at creation time.
Traces: applicationautoscaling-scaling-policy-service-namespace-outside-enum#task#7.

The open issue 20261228T213237Z-application-autoscaling-scalabledimension-enum-validation-message-emits-the.md covers only the scalableDimension enum set's member order; Cause 1 here is a different member (policyType) with a missing value as well as an order defect, and causes 2-4 are response-payload faults it does not touch.

## Evidence
Cause 1 (application-autoscaling-policy-type-outside-its-three-values-rejected#task#6, PutScalingPolicy): both sides status 400; expected $.message "1 validation error detected: Value 'SimpleScaling' at 'policyType' failed to satisfy constraint: Member must satisfy enum value set: [PredictiveScaling, RightSizing, StepScaling, TargetTrackingScaling]"; actual "... enum value set: [StepScaling, PredictiveScaling, TargetTrackingScaling]". 2 steps in the cluster.

Cause 2 (application-autoscaling-target-tracking-metric-query-id-length-bounds#task#10, DescribeScalingPolicies): both sides status 200; $.ScalingPolicies[0].TargetTrackingScalingPolicyConfiguration.CustomizedMetricSpecification.Dimensions expected [] , actual missing (None). 3 steps in the cluster.

Cause 3 (applicationautoscaling-scaling-policy-service-namespace-outside-enum#task#6, PutScalingPolicy): both sides status 200; $.Alarms[2] expected {AlarmName: 'TargetTracking-table/<table>-ProvisionedCapacityLow-<uuid>', AlarmARN: 'arn:aws:cloudwatch:<region>:<account>:alarm:<same name>'}, actual missing (None).

Cause 4 (applicationautoscaling-scaling-policy-service-namespace-outside-enum#task#7, DescribeScalingPolicies): both sides status 200; $.ScalingPolicies[0].Alarms[2] expected the same ProvisionedCapacityLow alarm, actual missing (None).

## Steps to Reproduce
1. Replay application-autoscaling-policy-type-outside-its-three-values-rejected and compare step task#6 (PutScalingPolicy with PolicyType outside the enum): the message's enum value set omits RightSizing and is unsorted.
2. Replay application-autoscaling-target-tracking-metric-query-id-length-bounds step task#10 (DescribeScalingPolicies for a target-tracking policy whose CustomizedMetricSpecification has no dimensions): the Dimensions member is absent instead of an empty array.
3. Replay applicationautoscaling-scaling-policy-service-namespace-outside-enum steps task#6 and task#7 (PutScalingPolicy then DescribeScalingPolicies for a DynamoDB table target-tracking policy): only two alarms are returned; the ProvisionedCapacityLow alarm is missing from both responses.
