Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.classic-load-balancer-named-at-create-reads-back-as-an-elb-traffic-source autoscaling.create-group-naming-zones-by-both-name-and-id-rejected autoscaling.update-group-naming-zones-by-both-name-and-id-rejected autoscaling.create-group-with-an-unknown-zone-id-rejected autoscaling.desired-capacity-type-outside-its-three-values-rejected autoscaling.memory-mib-desired-capacity-launches-instances-summing-to-the-mebibytes-asked autoscaling.root-volume-refresh-with-an-override-lacking-an-image-rejected
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.classic-load-balancer-named-at-create-reads-back-as-an-elb-traffic-source|_poll#31|AssertionError|raise AssertionError(f"{what}: not reached in {budget:.0f}s, last read {value!r}")
Issue-Key: autoscaling.create-group-naming-zones-by-both-name-and-id-rejected|run#17|AssertionError|assert got == ("ValidationError", "AvailabilityZones and AvailabilityZoneIds can't be used "
Issue-Key: autoscaling.update-group-naming-zones-by-both-name-and-id-rejected|run#15|AssertionError|assert got == ("ValidationError", "AvailabilityZones and AvailabilityZoneIds can't be used "
Issue-Key: autoscaling.create-group-with-an-unknown-zone-id-rejected|run#16|AssertionError|assert got == ("ValidationError", f"The availability zone ID [{absent_id}] is not legal"), (
Issue-Key: autoscaling.desired-capacity-type-outside-its-three-values-rejected|run#22|AssertionError|assert got == ("ValidationError", f"Invalid DesiredCapacityType value '{_BAD_UNIT}', it should be one of "
Issue-Key: auto-scaling|CreateAutoScalingGroup|LimitExceeded
Issue-Key: autoscaling.root-volume-refresh-with-an-override-lacking-an-image-rejected|_error#13|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# autoscaling: 7 net-new causes — DescribeTrafficSources omits an ELB named at create, four validation refusals are re-worded or mis-routed, memory-mib DesiredCapacity is counted as instances, and a ReplaceRootVolume refresh with an image-less override is accepted

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoScalingGroup

## Description
Seven independent defects in the Auto Scaling emulator, all reached by the replayed behavioral checks. Each must be closed before this issue is submitted.

Cause 1 of 7 — DescribeTrafficSources never reports a classic load balancer attached by CreateAutoScalingGroup.LoadBalancerNames.
AWS: recorded behavior only (AWS docs: Auto Scaling unifies ELB/ALB/NLB/VPC Lattice attachments under traffic sources). A group created with LoadBalancerNames=[<name>] registers an equivalent traffic source, so DescribeTrafficSources(AutoScalingGroupName=<group>) returns one entry with Identifier=<the classic load balancer's name> and Type="elb"; DescribeLoadBalancers reports the same balancer.
Emulator: DescribeTrafficSources returns an empty TrafficSources list indefinitely — the check polls for 5 s and the last read is [].
Why: a client that reads a group's attachments through the modern traffic-source API sees no load balancer at all for every classic-ELB group, so it concludes the group is unattached and will attach a duplicate or treat the deployment as broken.
Fix: CreateAutoScalingGroup's handler must project LoadBalancerNames into the group's traffic-source state, and DescribeTrafficSources' handler must read it (including the TrafficSourceType="elb" filter).
Traces: autoscaling.classic-load-balancer-named-at-create-reads-back-as-an-elb-traffic-source

Cause 2 of 7 — CreateAutoScalingGroup's both-zones-forms refusal is re-worded.
AWS: recorded behavior only. Naming both AvailabilityZones and AvailabilityZoneIds in one CreateAutoScalingGroup is refused with HTTP 400, Error.Code "ValidationError" and the message "AvailabilityZones and AvailabilityZoneIds can't be used together. Specify only one of these parameters." — this message is entirely fixed text, it interpolates nothing from the request.
Emulator: the call is refused with the right code, but the message is "You cannot specify both AvailabilityZones and AvailabilityZoneIds in the same request".
Why: clients and test suites that match the documented sentence (or surface it to operators) do not recognise the refusal, and the emulator's text omits AWS's remediation clause.
Fix: the CreateAutoScalingGroup validation that detects the mutually exclusive zone members must emit AWS's sentence verbatim.
Traces: autoscaling.create-group-naming-zones-by-both-name-and-id-rejected

Cause 3 of 7 — UpdateAutoScalingGroup's both-zones-forms refusal is re-worded the same way.
AWS: recorded behavior only. UpdateAutoScalingGroup naming both AvailabilityZones and AvailabilityZoneIds is refused with 400 / "ValidationError" / "AvailabilityZones and AvailabilityZoneIds can't be used together. Specify only one of these parameters." (all fixed text), and the group is left exactly as it was.
Emulator: message is "You cannot specify both AvailabilityZones and AvailabilityZoneIds in the same request".
Why: same as Cause 2, on the update path, so a client cannot distinguish the two request shapes by message either.
Fix: UpdateAutoScalingGroup's validation must emit AWS's sentence verbatim (share it with the create path).
Traces: autoscaling.update-group-naming-zones-by-both-name-and-id-rejected

Cause 4 of 7 — an unknown AvailabilityZoneIds value is refused by the wrong rule, with a launch-template message.
AWS: recorded behavior only. CreateAutoScalingGroup with an AvailabilityZoneIds entry that is not a real zone ID is refused with 400 / "ValidationError" / "The availability zone ID [<zone-id>] is not legal" — fixed text "The availability zone ID [" ... "] is not legal", with the bracketed value taken verbatim from the request's AvailabilityZoneIds member.
Emulator: refuses with "ValidationError" but the message "You must use a valid fully-formed launch template. Invalid availability zone: [<zone-id>]", i.e. the refusal is produced by the launch-template validator rather than by zone-ID resolution, and blames the template for a zone-ID defect.
Why: the message points a client at the wrong request member — an operator debugging a bad zone ID is told the launch template is malformed, and automation keyed on the zone sentence never matches.
Fix: CreateAutoScalingGroup's zone resolution must validate AvailabilityZoneIds before the launch-template check and raise its own refusal with AWS's sentence.
Traces: autoscaling.create-group-with-an-unknown-zone-id-rejected

Cause 5 of 7 — the DesiredCapacityType out-of-enum refusal message is re-worded and lists the values in the wrong form and order.
AWS: recorded behavior only. CreateAutoScalingGroup with a DesiredCapacityType outside its three values is refused with 400 / "ValidationError" / "Invalid DesiredCapacityType value '<value>', it should be one of vcpu, memory-mib, units" — fixed text with the offending value single-quoted from the request, and the allowed set rendered bare and comma-separated in the order vcpu, memory-mib, units.
Emulator: "The DesiredCapacityType value <value> is not valid: it must be one of [\"units\", \"vcpu\", \"memory-mib\"]" — a different sentence, the value unquoted, and the set rendered as a JSON-style bracketed list in a different order.
Why: the sentence shape, the quoting of the value and the rendering/order of the allowed set are all part of the error contract; a client parsing the permitted values out of the message gets a different list format than AWS gives.
Fix: the DesiredCapacityType validation in CreateAutoScalingGroup's handler must emit AWS's sentence and value ordering.
Traces: autoscaling.desired-capacity-type-outside-its-three-values-rejected

Cause 6 of 7 — with DesiredCapacityType "memory-mib", DesiredCapacity is treated as an instance count and hits the group-size limit.
AWS: recorded behavior only. When DesiredCapacityType is "memory-mib" (or "vcpu"), DesiredCapacity is expressed in those units, not in instances: Auto Scaling launches as many instances as needed for their memory to sum to the requested mebibytes. The 1000-instances-per-group limit applies to the instance count, never to the unit figure, so a memory-mib DesiredCapacity far above 1000 is a normal request.
Emulator: CreateAutoScalingGroup refuses with HTTP 400 and Error.Code "LimitExceeded" (LimitExceededFault), message "The group size <desired> exceeds the limit of 1000 instances per Auto Scaling group" — it compared the unit figure against the instance-count limit, so every attribute-based group sized in mebibytes above 1000 is unreachable.
Why: attribute-based capacity in memory-mib/vcpu units is unusable; a client cannot create the group at all, and the error it gets names an instance limit that its request never approached.
Fix: the group-size limit check in CreateAutoScalingGroup's validation must be applied to the resolved instance count, not to DesiredCapacity, whenever DesiredCapacityType is not "units"; the capacity reconciliation must size the fleet by summing the unit per instance type.
Traces: autoscaling.memory-mib-desired-capacity-launches-instances-summing-to-the-mebibytes-asked

Cause 7 of 7 — StartInstanceRefresh accepts a ReplaceRootVolume refresh whose DesiredConfiguration has a mixed-instances override without an ImageId.
AWS: recorded behavior only. StartInstanceRefresh with Strategy="ReplaceRootVolume" and a DesiredConfiguration.MixedInstancesPolicy in which any override lacks ImageId is refused with HTTP 400 / Error.Code "ValidationError" / "The request isn't valid. All overrides in the mixed instances policy specified in the desired configuration must contain an image ID. Specify image IDs for each override and try again." (entirely fixed text), no refresh is recorded, and the group's overrides are unchanged.
Emulator: the call succeeds with HTTP 200 and returns an InstanceRefreshId, so a refresh that AWS refuses is started.
Why: a client gets a refresh that AWS would never have begun; a root-volume replacement proceeds for instance types that have no image to replace onto, and the refusal a caller handles (and the DescribeInstanceRefreshes emptiness it asserts) never happens.
Fix: StartInstanceRefresh's validation must reject a ReplaceRootVolume strategy whose DesiredConfiguration mixed-instances overrides are not all image-bearing, before any refresh record is created.
Traces: autoscaling.root-volume-refresh-with-an-override-lacking-an-image-rejected

Open issues 20261022T112459Z-autoscaling-group-round-trip-create-skips-min-max.md and 20261223T034536Z-autoscaling-3-net-new-causes-an-instance-refresh--r2.md touch neighbouring areas (create size validation, refresh preferences) but cover none of the seven causes above.

## Evidence
Cause 1: AssertionError: DescribeTrafficSources lists the balancer named at create: not reached in 5s, last read []
Cause 2: expected ('ValidationError', "AvailabilityZones and AvailabilityZoneIds can't be used together. Specify only one of these parameters."); got ('ValidationError', 'You cannot specify both AvailabilityZones and AvailabilityZoneIds in the same request')
Cause 3: same expected pair on UpdateAutoScalingGroup; got ('ValidationError', 'You cannot specify both AvailabilityZones and AvailabilityZoneIds in the same request')
Cause 4: expected ('ValidationError', 'The availability zone ID [<zone-id>] is not legal'); got ('ValidationError', 'You must use a valid fully-formed launch template. Invalid availability zone: [<zone-id>]')
Cause 5: expected ('ValidationError', "Invalid DesiredCapacityType value '<value>', it should be one of vcpu, memory-mib, units"); got ('ValidationError', 'The DesiredCapacityType value <value> is not valid: it must be one of [\"units\", \"vcpu\", \"memory-mib\"]')
Cause 6: botocore.errorfactory.LimitExceededFault: An error occurred (LimitExceeded) when calling the CreateAutoScalingGroup operation: The group size <desired-mebibytes> exceeds the limit of 1000 instances per Auto Scaling group — expected the create to succeed and launch instances whose memory sums to the requested MiB
Cause 7: AssertionError: the call was expected to be refused but succeeded: {'InstanceRefreshId': <uuid>, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}} — expected ('ValidationError', "The request isn't valid. All overrides in the mixed instances policy specified in the desired configuration must contain an image ID. Specify image IDs for each override and try again.")

## Steps to Reproduce
Replay the behavioral suite and run the seven checks listed in trace_ids against the emulator.
Cause 1: CreateAutoScalingGroup with LoadBalancerNames=[<classic elb>], then poll DescribeTrafficSources(AutoScalingGroupName=<group>).
Causes 2/3: Create/UpdateAutoScalingGroup passing both AvailabilityZones and AvailabilityZoneIds; compare Error.Code and Error.Message.
Cause 4: CreateAutoScalingGroup with AvailabilityZoneIds=[<nonexistent zone id>]; compare Error.Message.
Cause 5: CreateAutoScalingGroup with DesiredCapacityType="memory-gib"; compare Error.Message.
Cause 6: CreateAutoScalingGroup with DesiredCapacityType="memory-mib" and a DesiredCapacity in mebibytes above 1000.
Cause 7: StartInstanceRefresh(Strategy="ReplaceRootVolume", DesiredConfiguration={MixedInstancesPolicy with one override carrying no ImageId}); the call returns 200 instead of a ValidationError.
