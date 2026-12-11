Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.op-contract-describe-reserved-instances-offerings
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.op-contract-describe-reserved-instances-offerings|run#9|AssertionError|assert withdrawn == [], (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 16f8a7c638580c83d2c1a6d5e56cebce400c5d0c

# ec2 DescribeReservedInstancesOfferings still serves a generated RI catalog, so instance families AWS has withdrawn from direct purchase answer a populated list instead of an empty one

> _Note: this issue was identified against the code base at commit `16f8a7c638580c83d2c1a6d5e56cebce400c5d0c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReservedInstancesOfferings

## Description
Prior-art note: the resolved issue 20261124T052905Z-ec2-describereservedinstancesofferings-serves-direct-purchase-ri-offerings-for.md described this same cause and is marked fixed, but the call is NOT refused — it answers HTTP 200 as before and the check still fails with the identical assertion and the identical shape of result, so the fix did not change the served catalog. This is filed as a net-new work item because a resolved issue never covers a live failure.

Cause 1 of 1: the Reserved Instances offering catalog is synthesized per instance type instead of mirroring the offering set AWS actually publishes, so a filtered query for an instance type whose direct-purchase Reserved Instances AWS has withdrawn returns a full generated offering set rather than an empty list. Failing check: ec2.op-contract-describe-reserved-instances-offerings.

AWS: recorded behavior only. Smithy (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json) models DescribeReservedInstancesOfferings(Filters, OfferingClass, ProductDescription, InstanceType, InstanceTenancy, OfferingType, DryRun, MaxResults, NextToken) -> DescribeReservedInstancesOfferingsResult{ReservedInstancesOfferings (xmlName reservedInstancesOfferingsSet), NextToken}, paginated on NextToken/ReservedInstancesOfferings, with errors: [] — no modeled error governs catalog content, so WHICH offerings exist is purely the catalog's data. The recording pins two outcomes of the same query shape: for an instance type AWS still offers directly, a standard / Linux/UNIX query returns at least one offering, each echoing the filtered InstanceType, OfferingClass 'standard', ProductDescription 'Linux/UNIX', a non-empty ReservedInstancesOfferingId and a Duration of either 31536000 or 94608000 seconds; for an instance type whose direct Reserved Instances purchase AWS has withdrawn, the identical query answers HTTP 200 with ReservedInstancesOfferings == [] — an empty list, never a refusal and never an error code.

Emulator: the withdrawn-family query answers HTTP 200 with a populated ReservedInstancesOfferings list (a generated offering set for the filtered instance type; the per-run count is an artifact of the generator, the divergence is that the list is non-empty at all). The positive-control query for a still-offered family passes, so the filters themselves work — the catalog behind them is generated across the whole InstanceType enum rather than taken from AWS's published offering set.

Why: a client enumerating purchasable Reserved Instances is shown offerings that do not exist, so cost and capacity-planning tooling that decides 'still sold directly' vs 'withdrawn' from the emptiness of this list reads the opposite answer, and a PurchaseReservedInstancesOffering driven from such a ReservedInstancesOfferingId buys an offering AWS does not sell. Pagination over the inflated set also reports page counts AWS never produces.

Fix: the DescribeReservedInstancesOfferings read path and the Reserved Instances offering catalog data it projects, in the ec2 service crate — the catalog must be the published offering set with withdrawn families absent, instead of one offering set derived per instance-type enum member. The filter/echo and DryRun paths are correct and need no change.

Traces: ec2.op-contract-describe-reserved-instances-offerings. Note this check carries the suite tag sweep:never (the suite does not score it), but it is grounded evidence: the emulator does answer, and answers with a catalog AWS does not have.

## Evidence
Check: ec2.op-contract-describe-reserved-instances-offerings (verdict: mismatch).

Positive control (passes): DescribeReservedInstancesOfferings(Filters=[{Name:'instance-type',Values:['a1.large']}], OfferingClass='standard', ProductDescription='Linux/UNIX') -> HTTP 200 with a non-empty ReservedInstancesOfferings, every element carrying InstanceType 'a1.large', OfferingClass 'standard', ProductDescription 'Linux/UNIX', a non-empty ReservedInstancesOfferingId and Duration in (31536000, 94608000).

Divergence: the identical query with Values=['m5.large'] (a family whose direct RI purchase AWS has withdrawn):
  Expected (AWS, from the recording): HTTP 200, ReservedInstancesOfferings == [].
  Actual (emulator): HTTP 200, ReservedInstancesOfferings populated — 24 m5.large offerings in this run (the 24 is a per-run generator artifact and is not itself the requirement; the requirement is that the list is empty).

Replay assertion text:
  AssertionError: expected AWS's direct-purchase RI catalog for m5.large to be withdrawn (empty) — the same query that finds a1.large offerings above returned 24 m5.large offering(s), which means the withdrawal this check pins has reversed

No status-code or error-code divergence: both AWS and the emulator answer 200 here, and the modeled error list for this operation is empty. The divergence is entirely in the served catalog content.

## Steps to Reproduce
1. Boot the emulator (git_clone, then replay the behavioral suite) and run check ec2.op-contract-describe-reserved-instances-offerings.
2. Equivalently, by hand against the emulator's ec2 endpoint:
   a. DescribeReservedInstancesOfferings(Filters=[{Name:'instance-type',Values:['a1.large']}], OfferingClass='standard', ProductDescription='Linux/UNIX') — expect HTTP 200 with a non-empty, correctly filtered list (this passes today).
   b. DescribeReservedInstancesOfferings(Filters=[{Name:'instance-type',Values:['m5.large']}], OfferingClass='standard', ProductDescription='Linux/UNIX') — AWS answers HTTP 200 with ReservedInstancesOfferings == []; the emulator answers HTTP 200 with a populated offering list. This is the divergence.
3. DescribeReservedInstancesOfferings(DryRun=true) must still answer error code DryRunOperation with the message 'Request would have succeeded, but DryRun flag is set.' (fixed text, no variable parts) — this part of the check is not the divergence and must stay passing.
