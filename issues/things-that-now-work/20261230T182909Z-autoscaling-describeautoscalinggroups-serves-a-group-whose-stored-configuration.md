Issue-Source: trace-sweep-divergence
Issue-Trace: autoscaling-create-group-health-check-type-length
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autoscaling-create-group-health-check-type-length autoscaling-create-group-excluded-instance-types-count
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|DescribeAutoScalingGroups|2xx->2xx|$.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member.HealthCheckType
Issue-Key: autoscaling|DescribeAutoScalingGroups|2xx->2xx|$.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member.MixedInstancesPolicy.LaunchTemplate.Overrides.member.InstanceRequirements.ExcludedInstanceTypes.member[*]
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: c3f1231e9fb10e1a961e30bb97de396bd91a3ebb

# autoscaling DescribeAutoScalingGroups serves a group whose stored configuration is not the one the client created

> _Note: this issue was identified against the code base at commit `c3f1231e9fb10e1a961e30bb97de396bd91a3ebb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAutoScalingGroups

## Description
Two net-new causes on the autoscaling create-then-describe round trip. Both are read-side divergences on DescribeAutoScalingGroups: the described group carries a configuration value that is NOT the value of the CreateAutoScalingGroup request AWS accepted, so the group the emulator serves is a different group from the one AWS's recording has. Both causes must be closed before submitting.

Cause 1 of 2: a described group's HealthCheckType is not the string the accepted create submitted.
AWS: AutoScalingGroup.HealthCheckType is a free-form, comma-separated list of health check types, not an enum - Smithy: AutoScalingGroup.HealthCheckType targets com.amazonaws.autoscaling#XmlStringMaxLen32 (@length min 1 max 32, @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$), is marked required on AutoScalingGroup, and is documented as 'One or more comma-separated health check types for the Auto Scaling group.' Because there is no enum and no server-side augmentation, AWS stores and echoes the submitted string VERBATIM: the recording shows DescribeAutoScalingGroups returning exactly the comma-separated list the accepted CreateAutoScalingGroup carried, with no additional type inserted and no re-ordering. In this fixture that accepted value is the 19-character list 'EBS,ELB,VPC_LATTICE'; the longer 23-character variant that prepends 'EC2,' was submitted by an EARLIER create in the same fixture which AWS refused with 400 ValidationError.
Emulator: the describe at this binding returns HealthCheckType 'EC2,EBS,ELB,VPC_LATTICE' - i.e. the value of the create AWS refused, with the 'EC2,' element present - instead of 'EBS,ELB,VPC_LATTICE'. Status matches on both sides (200 -> 200); only the member value diverges. The emulator is serving the group left behind by the mis-gated create (it accepted the create AWS refused and refused the create AWS accepted, see the related issue named below), so the stored HealthCheckType is the wrong group's, and nothing in the read path re-derives it.
Why: a client that reads back the group to confirm its health-check configuration - or that diffs the described group before feeding it into UpdateAutoScalingGroup - is told the group checks EC2 health when the group it created does not. Round-tripping a described group back into an update therefore re-asserts a health-check type the client never set, silently changing which failures terminate instances.
Fix: CreateAutoScalingGroup input validation plus the group record in autoscaling state (services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01) - the submitted HealthCheckType string must be persisted verbatim (length-validated against XmlStringMaxLen32's max 32 and refused with 400 ValidationError when it exceeds it, never truncated and never augmented with a default 'EC2' element), and DescribeAutoScalingGroups must emit the persisted string unchanged.
Traces: autoscaling-create-group-health-check-type-length#task#9.

Cause 2 of 2: a described group's InstanceRequirements.ExcludedInstanceTypes is not the list the accepted create submitted.
AWS: Smithy - InstanceRequirements.ExcludedInstanceTypes targets com.amazonaws.autoscaling#ExcludedInstanceTypes, a list with @length min 0 max 400 whose member ExcludedInstance carries @length min 1 max 30 and @pattern ^[a-zA-Z0-9\.\*\-]+$; the docs state 'Default: No excluded instance types' and give no server-side normalisation. AWS therefore echoes, under $.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member.MixedInstancesPolicy.LaunchTemplate.Overrides.member.InstanceRequirements.ExcludedInstanceTypes.member, exactly the list of exclusion patterns the accepted CreateAutoScalingGroup carried, in submission order. In this fixture the accepted create carries a short list of single-character patterns and the over-400-entry list of concrete instance-type names was submitted by an earlier create AWS refused with 400 ValidationError (the list exceeds the list's @length max 400).
Emulator: the describe at this binding returns, element for element, the over-length concrete instance-type list from the create AWS refused ('a1.2xlarge', 'a1.4xlarge', 'a1.large', 'a1.medium', 'a1.metal', 'a1.xlarge', 'c1.medium', 'c1.xlarge', ... at member[0], member[1], ... ) where AWS returns the accepted create's patterns ('a' at member[0], 'b' at member[1], 'c' at member[2], and so on). Status matches on both sides (200 -> 200); the whole collection diverges, every index reported as a value divergence. Same shape as Cause 1: the group the emulator serves is the one created by the request AWS refused, because the over-400-entry list was never length-checked on the way in and the subsequent create that AWS accepted was refused.
Why: attribute-based instance-type selection is driven entirely by this list. A client that reads the group back sees an exclusion set it never asked for (hundreds of concrete type names rather than its own wildcard patterns), so capacity planning, cost tooling and any update built from the described group all operate on the wrong instance-type policy - and the group the client believes it created does not exist at all.
Fix: CreateAutoScalingGroup input validation plus the mixed-instances-policy branch of the group record in autoscaling state (services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01) - enforce ExcludedInstanceTypes' @length max 400 and the member constraints at create time (400 ValidationError when violated) and persist/emit the accepted list verbatim and in order through the DescribeAutoScalingGroups serializer.
Traces: autoscaling-create-group-excluded-instance-types-count#task#9.

Relationship to already-open issues: the create-side mis-gating these two reads sit downstream of is carried by the open issue 20261230T092433Z-autoscaling-createautoscalinggroup-and-updateautoscalinggroup-validation-diverges-invalid-input.md (which owns the CreateAutoScalingGroup 400<->200 and refusal-wording bindings in both of these fixtures), and the broader describe-omits-defaults round trip is carried by 20261022T112459Z-autoscaling-group-round-trip-create-skips-min-max.md. NEITHER carries the replay keys for the two bindings filed here - the replay reported owned_by: [] for both - so the read-side value divergences above are net-new and will not be exercised by re-replaying those issues' keys. A fixer closing the create-side validation must still re-replay autoscaling-create-group-health-check-type-length#task#9 and autoscaling-create-group-excluded-instance-types-count#task#9 to confirm the described group then carries the accepted create's HealthCheckType and ExcludedInstanceTypes verbatim.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout; emulator_up = true, bootstrap_signal = false, 246 fixtures replayed, 2727 steps, 2677 passed, score 98.2%, 9 divergence clusters. Both causes below were reported with stub_path = "" and owned_by = [] (verified: exactly 2 of the 9 clusters have an empty owned_by, and they are these two).

Cause 1 - DescribeAutoScalingGroups, fixture autoscaling-create-group-health-check-type-length, step task#9, verdict mismatch, expected_status 200, actual_status 200, affected_count 1:
  "$.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member.HealthCheckType: value_mismatch (expected 'EBS,ELB,VPC_LATTICE', got 'EC2,EBS,ELB,VPC_LATTICE')"
  divergence_key: service=autoscaling|DescribeAutoScalingGroups|status=200->200|keys=$.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member.HealthCheckType

Cause 2 - DescribeAutoScalingGroups, fixture autoscaling-create-group-excluded-instance-types-count, step task#9, verdict mismatch, expected_status 200, actual_status 200, affected_count 1. Every index of $.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member.MixedInstancesPolicy.LaunchTemplate.Overrides.member.InstanceRequirements.ExcludedInstanceTypes.member diverges, e.g.:
  member[0]: expected 'a', got 'a1.2xlarge'
  member[1]: expected 'b', got 'a1.4xlarge'
  member[2]: expected 'c', got 'a1.large'
  member[3]: expected 'd', got 'a1.medium'
  member[4]: expected 'e', got 'a1.metal'
  member[5]: expected 'f', got 'a1.xlarge'
  member[6]: expected 'g', got 'c1.medium'
  member[7]: expected 'h', got 'c1.xlarge'
  (the divergence_key enumerates the same path for indices 0 through 232+)

Model evidence (smithy_query on services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json):
  - shape AutoScalingGroup: member HealthCheckType targets XmlStringMaxLen32, clientOptional+required, length {min 1, max 32}, pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$, doc 'One or more comma-separated health check types for the Auto Scaling group.' - no enum, so no server-side element may be added.
  - shape XmlStringMaxLen32: string, length {min 1, max 32}.
  - shape InstanceRequirements: member ExcludedInstanceTypes targets ExcludedInstanceTypes, length {min 0, max 400}, doc 'Default: No excluded instance types'.
  - shape ExcludedInstanceTypes: list, length {min 0, max 400}, member target ExcludedInstance with length {min 1, max 30} and pattern ^[a-zA-Z0-9\.\*\-]+$.

Per-run values (group names, ARNs, launch-template ids, request ids) are not part of either requirement; the requirement is that the described member equals the member of the CreateAutoScalingGroup request AWS accepted.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout (admin /__admin/health answers 200, data listener accepting).
2. Replay fixture autoscaling-create-group-health-check-type-length end to end. At task#7 the emulator accepts a CreateAutoScalingGroup whose HealthCheckType AWS refuses with 400 ValidationError, and at task#8 it refuses with 400 the create AWS accepts (both of those bindings are owned by 20261230T092433Z-autoscaling-createautoscalinggroup-and-updateautoscalinggroup-validation-diverges-invalid-input.md).
3. Inspect step task#9 (DescribeAutoScalingGroups): the described group reports HealthCheckType 'EC2,EBS,ELB,VPC_LATTICE' instead of the accepted create's 'EBS,ELB,VPC_LATTICE'. Both sides answer 200, so only the member value diverges.
4. Replay fixture autoscaling-create-group-excluded-instance-types-count end to end. Its task#6 create (over-400-entry ExcludedInstanceTypes) is accepted with 200 where AWS answers 400 ValidationError, and its task#8 create is refused with 400 where AWS answers 200.
5. Inspect step task#9 (DescribeAutoScalingGroups): $...AutoScalingGroups.member.MixedInstancesPolicy.LaunchTemplate.Overrides.member.InstanceRequirements.ExcludedInstanceTypes.member contains the over-length concrete instance-type list from the refused create ('a1.2xlarge', 'a1.4xlarge', ...) instead of the accepted create's patterns ('a', 'b', 'c', ...), at every index.
6. After fixing, re-replay BOTH autoscaling-create-group-health-check-type-length#task#9 and autoscaling-create-group-excluded-instance-types-count#task#9 (closing only the create-side validation issue does not exercise either of these read bindings) and confirm the described group echoes the accepted create's HealthCheckType and ExcludedInstanceTypes verbatim.

## Resolution

Cause 1 is CLOSED: autoscaling-create-group-health-check-type-length replays clean end to end, so the described group carries the accepted create's HealthCheckType verbatim. The read-back rule for both members — the described group reports the accepted create's string character for character and its exclusion list element for element in submission order, and a create past either member's modelled bound stores nothing — is pinned by services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/tests/all/instance_type_exclusions_read_back.rs.

Cause 2's replay key (DescribeAutoScalingGroups 2xx->2xx, ...InstanceRequirements.ExcludedInstanceTypes.member[*]) REMAINS OPEN, and the create-side cause it sits downstream of is not the one this report states. The refused create of autoscaling-create-group-excluded-instance-types-count#task#6 carries exactly 400 exclusion expressions — the modelled maximum, which @length admits — each 4 to 13 characters, inside the element's 1..30 and its pattern, so it breaks no modelled constraint; the same fixture's #task#5, which carries 401, is refused by the emulator with AWS's exact clause and replays clean, so that bound is enforced. AWS nevertheless refuses the 400-entry create through another validation layer: the value its message quotes is the instance-requirements structure rendered as a JSON document rather than the list, and the recording is truncated after that value, so the requirement clause — and with it the rule and the bound it states — is not in the corpus. The two creates of that fixture differ in nothing but the CONTENT of a same-length list, so reproducing the refusal would mean choosing a threshold fitted to one recorded request. Re-file that create-side cause when a recording carries its requirement clause.
