Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-host-reservation-offerings
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-host-reservation-offerings ec2-dedicated-host-lifecycle ec2-describe-principal-id-format-contract ec2-dhcp-options-lifecycle
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeHostReservationOfferings|2xx->2xx|$.DescribeHostReservationOfferingsResponse.offeringSet.item[*]
Issue-Key: ec2|DescribeHosts|2xx->2xx|$.DescribeHostsResponse.hostSet.item.availableCapacity.availableInstanceCapacity.item.availableCapacity
Issue-Key: ec2|DescribeHosts|2xx->2xx|$.DescribeHostsResponse.hostSet.item.availableCapacity.availableInstanceCapacity.item.totalCapacity
Issue-Key: ec2|DescribeHosts|2xx->2xx|$.DescribeHostsResponse.hostSet.item.availableCapacity.availableVCpus
Issue-Key: ec2|DescribeHosts|2xx->2xx|$.DescribeHostsResponse.hostSet.item.hostMaintenance
Issue-Key: ec2|DescribeHosts|2xx->2xx|$.DescribeHostsResponse.hostSet.item.hostProperties.cores
Issue-Key: ec2|DescribeHosts|2xx->2xx|$.DescribeHostsResponse.hostSet.item.hostProperties.totalVCpus
Issue-Key: ec2|DescribeHosts|2xx->2xx|$.DescribeHostsResponse.hostSet.item.rebootMigration
Issue-Key: ec2|DescribePrincipalIdFormat|2xx->2xx|$.DescribePrincipalIdFormatResponse.principalSet.item.statusSet.item[*]
Issue-Key: ec2|DescribeDhcpOptions|2xx->2xx|$.DescribeDhcpOptionsResponse.dhcpOptionsSet.item.type
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: a7a3f20cc30d5da5751411c475f910a3cd3bb648

# ec2 dedicated-host, ID-format and DHCP read paths publish synthesized reference data (4 causes)

> _Note: this issue was identified against the code base at commit `a7a3f20cc30d5da5751411c475f910a3cd3bb648`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeHostReservationOfferings

## Description
Four ec2 read paths answer 200 with bodies the emulator authored itself instead of the reference data AWS serves: a Dedicated Host reservation offering catalog, the hardware/maintenance projection of an allocated Dedicated Host, the long-ID resource table, and the DHCP options set row. All four are value-level divergences on a schema-valid 200, so only a comparison against the recording exposes them. Four causes, each with its own fixture and step.

Cause 1 of 4: DescribeHostReservationOfferings serves a minted offering set (fixture ec2-catalog-describe-host-reservation-offerings, step task#1).
AWS: Smithy com.amazonaws.ec2#HostOffering models currencyCode, duration, hourlyPrice, instanceFamily, offeringId, paymentOption and upfrontPrice. AWS returns the published Dedicated Host reservation catalog: one offering per (instance family, payment option) with the family's real price points and an AWS-minted 17-character offeringId (hro-<hex>). Recorded behavior for this step: offerings for the p3dn and i3en families, duration 31536000, the AllUpfront/NoUpfront/PartialUpfront triple per family with that family's prices, and NO currencyCode element on the items.
Emulator: 200 with a synthesized offeringSet — offeringIds minted sequentially from a counter (hro-00000000000000001, hro-00000000000000002, ...), instance families a1 and c1 instead of the families the recorded catalog holds, placeholder prices (upfrontPrice 8760.000/4380.000, hourlyPrice 1.000/0.500/0.000 derived from the duration rather than per family), and an extra currencyCode 'USD' element on every item. Hypothesis: the handler generates offerings from a fixed family list and an arithmetic price rule rather than reading a seeded catalog, which is also why the offering set does not follow the requested filter.
Why: a client pricing or purchasing a host reservation gets offerings for instance families it did not ask about and prices that are not AWS's, and PurchaseHostReservation then has to be driven with an offeringId that cannot exist in AWS. The surplus currencyCode member also makes the item shape differ from the recorded wire body.
Fix: the DescribeHostReservationOfferings handler and its seed offering catalog (and the offering-set filter it applies).
Traces: ec2-catalog-describe-host-reservation-offerings#task#1 (the cluster also covers step task#2 of the same fixture).

Cause 2 of 4: DescribeHosts reports the wrong host hardware and maintenance state (fixture ec2-dedicated-host-lifecycle, step task#2).
AWS: Smithy com.amazonaws.ec2#HostProperties models cores, sockets, totalVCpus, instanceType and instanceFamily; com.amazonaws.ec2#AvailableCapacity models availableInstanceCapacity[].availableCapacity/totalCapacity and availableVCpus; Host.hostMaintenance targets the HostMaintenance enum (on|off) and documents it as 'whether host maintenance is enabled or disabled for the Dedicated Host'. The host's cores/vCPU figures are facts of the physical host AWS allocates for the requested instance family, and the per-instance-type capacity is derived from them; an allocation that did not ask for host maintenance comes back 'off'. The recording additionally carries a rebootMigration element valued 'off' on the host — that member is not in the checked-in Smithy model, so for it this is recorded behavior only.
Emulator: 200, but hostProperties.cores and the availableInstanceCapacity item's totalCapacity/availableCapacity report a larger host than AWS allocated (48 where the recording pins 36), hostProperties.totalVCpus and availableCapacity.availableVCpus likewise (96 where the recording pins 72), hostMaintenance comes back 'on' where the recording pins 'off', and rebootMigration is absent from the hostSet item.
Why: the figures a client uses to decide how many instances fit on a Dedicated Host are inflated, so placement planning overcommits the host; the maintenance flag reports the opposite of the host's state; and a member AWS always returns for an allocated host is missing.
Fix: the AllocateHosts/DescribeHosts host-properties projection (the per-instance-family core/vCPU table it allocates from), the hostMaintenance default, and the DescribeHosts serializer for rebootMigration.
Traces: ec2-dedicated-host-lifecycle#task#2.

Cause 3 of 4: DescribePrincipalIdFormat serves a different long-ID table and renders deadlines in a non-AWS form (fixture ec2-describe-principal-id-format-contract, step task#1).
AWS: Smithy com.amazonaws.ec2#IdFormat models deadline (target DateTime, a timestamp), resource and useLongIds, and documents deadline as 'the date in UTC at which you are permanently switched over to using longer IDs'. AWS returns one statusSet entry per long-ID-capable resource type, in its published order, with the deadline rendered as an ISO-8601 UTC instant with milliseconds at midnight (the recording pins '<date>T00:00:00.000Z') for the resource types the recording holds at those positions — vpc-cidr-block-association, vpc-ipv6-cidr-block-association, subnet-ipv6-cidr-block-association and conversion-task.
Emulator: same 200, but the statusSet membership and order diverge at the recorded positions — it serves reservation, route-table, prefix-list and subnet-cidr-block-association there instead — and renders every deadline without milliseconds and not at midnight ('2018-08-13T02:00:00Z', '2016-12-15T00:00:00Z').
Why: a client enumerating long-ID support sees resource types AWS does not list at those positions and does not see ones it does, so a type that is long-ID-enabled on AWS looks unsupported here; and the deadline string differs in format from AWS's timestamp rendering, so byte- or parse-sensitive clients and recorded-response comparisons both break. The date values themselves are AWS's published switchover deadlines, not per-run values.
Fix: the DescribePrincipalIdFormat seed table (membership and order) and the ec2Query DateTime serializer used for IdFormat.deadline.
Traces: ec2-describe-principal-id-format-contract#task#1.

Cause 4 of 4: DescribeDhcpOptions omits the DHCP option set's type (fixture ec2-dhcp-options-lifecycle, step task#3).
AWS: the checked-in Smithy com.amazonaws.ec2#DhcpOptions models only ownerId, tagSet, dhcpOptionsId and dhcpConfigurationSet, so for this element it is recorded behavior only: AWS's dhcpOptionsSet item carries a type element valued 'vpc' for a VPC DHCP options set, and the recording pins it on the set created and then described in this fixture.
Emulator: the same 200 body with no type element on the dhcpOptionsSet item at all.
Why: a client that reads the option set's type to tell VPC option sets from other kinds gets nothing back, and a response diffed against AWS's is short one element on every DHCP options set.
Fix: the DescribeDhcpOptions response serializer / the DhcpOptions projection in state, which must carry and emit the option set's type.
Traces: ec2-dhcp-options-lifecycle#task#3.

No open issue carries these four clusters' replay keys (the sweep reports owned_by empty and stub_path empty for all four). The nearest open issues are about other ec2 reference catalogs — 20261129T051558Z-ec2-static-reference-catalogs-serve-synthesized-rows-instead.md and 20261127T205235Z-ec2-aws-owned-ami-snapshot-and-prefix-list.md — and closing them does not close these steps.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200; 4870 steps, 491 mismatched). All four clusters: expected status 200, actual status 200, verdict mismatch, service ec2, stub_path empty, owned_by empty.

Cause 1 — ec2-catalog-describe-host-reservation-offerings#task#1, DescribeHostReservationOfferings (cluster also covers task#2):
  $.DescribeHostReservationOfferingsResponse.offeringSet.item[0]: expected {'duration': '31536000', 'hourlyPrice': '0.000', 'instanceFamily': 'p3dn', 'offeringId': 'hro-0857fcd5e88207a49', 'paymentOption': 'AllUpfront', 'upfrontPrice': '172808.000'}, got {'currencyCode': 'USD', 'duration': '31536000', 'hourlyPrice': '0.000', 'instanceFamily': 'a1', 'offeringId': 'hro-00000000000000001', 'paymentOption': 'AllUpfront', 'upfrontPrice': '8760.000'}
  item[1]: expected instanceFamily 'p3dn', hourlyPrice '21.136', offeringId 'hro-07e491239d3baa906' (NoUpfront), got instanceFamily 'a1', hourlyPrice '1.000', offeringId 'hro-00000000000000002' plus currencyCode 'USD'
  item[2]: expected instanceFamily 'p3dn', hourlyPrice '10.065', upfrontPrice '88167.000' (PartialUpfront), got instanceFamily 'a1', hourlyPrice '0.500', upfrontPrice '4380.000'
  item[3]: expected instanceFamily 'i3en', upfrontPrice '66445.000' (AllUpfront), got instanceFamily 'c1', upfrontPrice '8760.000'
  (the whole offeringSet diverges the same way: synthetic sequential offeringIds, wrong families, duration-derived prices, surplus currencyCode)

Cause 2 — ec2-dedicated-host-lifecycle#task#2, DescribeHosts:
  $.DescribeHostsResponse.hostSet.item.hostProperties.cores: expected '36', got '48'
  $...hostProperties.totalVCpus: expected '72', got '96'
  $...availableCapacity.availableInstanceCapacity.item.availableCapacity: expected '36', got '48'
  $...availableCapacity.availableInstanceCapacity.item.totalCapacity: expected '36', got '48'
  $...availableCapacity.availableVCpus: expected '72', got '96'
  $...hostMaintenance: expected 'off', got 'on'
  $...rebootMigration: expected 'off', got None (element absent)

Cause 3 — ec2-describe-principal-id-format-contract#task#1, DescribePrincipalIdFormat:
  $.DescribePrincipalIdFormatResponse.principalSet.item.statusSet.item[17]: expected {'deadline': '2018-08-13T00:00:00.000Z', 'resource': 'vpc-ipv6-cidr-block-association', 'useLongIds': 'true'}, got {'deadline': '2016-12-15T00:00:00Z', 'resource': 'reservation', 'useLongIds': 'true'}
  item[18]: expected resource 'subnet-ipv6-cidr-block-association' deadline '2018-08-13T00:00:00.000Z', got resource 'route-table' deadline '2018-08-13T02:00:00Z'
  item[16]: expected resource 'vpc-cidr-block-association', got resource 'prefix-list' (reported extra)
  item[23]: expected resource 'conversion-task', got resource 'subnet-cidr-block-association' (reported extra)
  Note both faults: the resource membership/order at those positions, and the deadline rendering ('...T00:00:00.000Z' with milliseconds at midnight vs '...T02:00:00Z').

Cause 4 — ec2-dhcp-options-lifecycle#task#3, DescribeDhcpOptions:
  $.DescribeDhcpOptionsResponse.dhcpOptionsSet.item.type: expected 'vpc', got None (element absent)

Instance families, offering ids, core counts and dates above are the recordings' examples; the requirement is that each value match what AWS serves for the same request and state, not these literals.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay ec2-catalog-describe-host-reservation-offerings step task#1 and compare $.DescribeHostReservationOfferingsResponse.offeringSet against the recorded body — the emulator's items carry sequential hro-0000...N offeringIds, a1/c1 families, duration-derived prices and a surplus currencyCode element.
4. Cause 2: replay ec2-dedicated-host-lifecycle through step task#2 (AllocateHosts then DescribeHosts) and compare hostSet.item.hostProperties, availableCapacity, hostMaintenance and rebootMigration.
5. Cause 3: replay ec2-describe-principal-id-format-contract step task#1 and compare principalSet.item.statusSet entry-by-entry — check both the resource membership/order and the deadline timestamp rendering.
6. Cause 4: replay ec2-dhcp-options-lifecycle through step task#3 (CreateDhcpOptions then DescribeDhcpOptions) and check for the type element on the dhcpOptionsSet item.
7. All four steps answer 200 with schema-valid bodies, so the divergence shows only on a value-level comparison with the recording.
