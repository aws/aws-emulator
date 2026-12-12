Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-managed-prefix-lists
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-managed-prefix-lists ec2-catalog-describe-prefix-lists ec2-vpc-attributes-and-account-settings ec2-catalog-get-managed-prefix-list-entries ec2-sshp-traj-eic-managed-prefix-list-lookup-and-ownership ec2-catalog-describe-snapshots ec2-catalog-describe-vpc-endpoint-services
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeManagedPrefixLists|2xx->2xx|$.DescribeManagedPrefixListsResponse.prefixListSet.item[*]
Issue-Key: ec2|DescribePrefixLists|2xx->2xx|$.DescribePrefixListsResponse.prefixListSet.item[*]
Issue-Key: ec2|DescribePrefixLists|2xx->2xx|$.DescribePrefixListsResponse.prefixListSet.item.cidrSet.item[*]
Issue-Key: ec2|GetManagedPrefixListEntries|2xx->2xx|$.GetManagedPrefixListEntriesResponse.entrySet.item[*]
Issue-Key: ec2|GetManagedPrefixListEntries|2xx->2xx|$.GetManagedPrefixListEntriesResponse.entrySet.item
Issue-Key: ec2|DescribeSnapshots|2xx->2xx|$.DescribeSnapshotsResponse.snapshotSet.item[*]
Issue-Key: ec2|DescribeSnapshots|2xx->2xx|$.DescribeSnapshotsResponse.snapshotSet
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.baseEndpointDnsNameSet.item
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.serviceId
Issue-Related: 20261128T004145Z-ec2-describevpcendpointservices-serves-a-divergent-aws-managed-endpoint.md
Issue-Related: 20261207T145149Z-ec2-describevpcendpointservices-answers-a-non-aws-dns-suffix.md
Issue-Related: 20261208T104503Z-ec2-region-and-endpoint-service-rows-advertise-hosts.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7f5cff2ae8d00c44f33956df717460c6100b785f

# ec2 published reference-data catalogs serve synthesized prefix-list, snapshot and endpoint-service rows

> _Note: this issue was identified against the code base at commit `7f5cff2ae8d00c44f33956df717460c6100b785f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeManagedPrefixLists

## Description
Five net-new causes (10 replay clusters) sharing one fault: ec2's read-only AWS reference-data catalogs are generated locally at boot instead of being served from AWS's published values, so the rows answer 200 with the wrong identity, the wrong membership or no rows at all. These catalogs are account- and run-independent published data: their contents ARE the requirement, unlike a minted resource id.

Cause 1 of 5: the AWS-managed prefix list catalog (DescribeManagedPrefixLists) is a locally generated set.
AWS: Smithy: DescribeManagedPrefixLists output PrefixLists -> ManagedPrefixListSet, xmlName "prefixListSet"; MaxResults @range min 1 max 100; models no errors. AWS-managed entries carry ownerId "AWS", prefixListArn arn:aws:ec2:<region>:aws:prefix-list/<prefixListId>, state create-complete, an empty tagSet, addressFamily IPv4|IPv6 and prefixListName com.amazonaws.<region>[.ipv6].<service>, and the prefixListId of an AWS-managed list is a published, stable identifier. Recorded us-west-2 set begins with com.amazonaws.us-west-2.route53-healthchecks (IPv4) and includes com.amazonaws.us-west-2.ipv6.ec2-instance-connect and com.amazonaws.us-west-2.ec2-instance-connect.
Emulator: 200, but every row at indices 0..15 differs -- it serves a different membership and ordering built from locally minted ids (com.amazonaws.us-west-2.ipv6.vpc-lattice, com.amazonaws.global.ipv6.cloudfront.origin-facing, com.amazonaws.global.cloudfront.origin-facing, ...), so no published list name resolves at its published id.
Why: a client that looks up an AWS-managed prefix list by name to reference it in a security-group rule gets a different list, or none; the ArnS it stores point at ids AWS does not publish.
Fix: the AWS-managed prefix-list catalog seed the DescribeManagedPrefixLists handler reads.
Traces: ec2-catalog-describe-managed-prefix-lists#task#1.

Cause 2 of 5: the DescribePrefixLists (gateway-endpoint) view serves a different catalog with documentation/benchmark CIDRs.
AWS: Smithy: DescribePrefixLists output PrefixLists -> PrefixListSet, xmlName "prefixListSet", each row carrying prefixListId, prefixListName and cidrSet; models no errors. Recorded us-west-2 rows include pl-38846151 com.amazonaws.us-west-2.ipv6.s3express, pl-2f866346 com.amazonaws.us-west-2.ipv6.dynamodb, pl-14bc597d com.amazonaws.us-west-2.s3express, pl-35ba5f5c com.amazonaws.us-west-2.ipv6.s3 and pl-68a54001 com.amazonaws.us-west-2.s3, whose cidrSet holds that service's published ranges in that Region.
Emulator: 200 with a different ordering, different short ids (pl-00a54069, pl-47428f6c, pl-3e8e0e65, pl-f2acbebd) and placeholder ranges -- IPv6 rows are filled with 2001:db8:*::/50 documentation prefixes and IPv4 rows with 198.18.0.0/15 benchmark /23 blocks. On the second trace the S3 row's cidrSet is 198.18.100.0/23, 198.18.102.0/23, 198.18.96.0/23, 198.18.98.0/23 where the recording has ten published S3 ranges (3.5.76.0/22, 16.12.96.0/20, 16.12.112.0/21, 3.5.80.0/21, 16.15.32.0/20, 18.34.48.0/20, 18.34.244.0/22, 16.12.88.0/21, 52.92.128.0/17, 52.218.128.0/17).
Why: route tables and security groups built from a gateway-endpoint prefix list are populated with documentation/benchmark space, so reachability decisions derived from them are wrong in both directions.
Fix: the prefix-list catalog seed plus the DescribePrefixLists projection over it.
Traces: ec2-catalog-describe-prefix-lists#task#1; ec2-vpc-attributes-and-account-settings#task#8.

Cause 3 of 5: GetManagedPrefixListEntries returns synthesized entries, with the wrong cardinality.
AWS: Smithy: GetManagedPrefixListEntries input PrefixListId (target PrefixListResourceId, required), TargetVersion, MaxResults @range 1..100; output Entries -> PrefixListEntrySet, xmlName "entrySet"; PrefixListEntry = {cidr, description}. The entries of an AWS-managed list are that service's published CIDRs for the Region, so both membership and count are fixed by AWS.
Emulator: 200 with exactly four locally generated 198.18.0.0/15 benchmark /23 blocks per list -- 198.18.96.0/23, 198.18.98.0/23, 198.18.100.0/23, 198.18.102.0/23 for the S3 list (the recording has ten published entries, so entries 4..9 are missing and 0..3 are wrong), and 198.18.16.0/23, 198.18.18.0/23, 198.18.20.0/23, 198.18.22.0/23 for the EC2 Instance Connect list where the recording has a single entry. Because the count is wrong, entrySet.item is also serialized as a list where the recording has one item, so the response shape changes too.
Why: a client that reads a managed prefix list's entries to compute allowed source ranges (the documented EC2 Instance Connect pattern) authorizes benchmark space and omits the real ranges.
Fix: the managed-prefix-list entry store the handler reads, and the entrySet serializer's single-entry cardinality.
Traces: ec2-catalog-get-managed-prefix-list-entries#task#15; ec2-sshp-traj-eic-managed-prefix-list-lookup-and-ownership#task#6.

Cause 4 of 5: DescribeSnapshots serves no amazon-owned public snapshots.
AWS: Smithy: DescribeSnapshots input OwnerIds (xmlName "Owner"), RestorableByUserIds, SnapshotIds, Filters; output Snapshots -> xmlName "snapshotSet"; models no errors. A query for amazon-owned snapshots is answered 200 with snapshotSet items carrying snapshotId, volumeId, status completed, startTime, progress "100%", ownerId, volumeSize, description, ownerAlias "amazon", encrypted, storageTier standard, transferType standard, completionTime and fullSnapshotSizeInBytes.
Emulator: 200 with an empty snapshotSet -- all 42 recorded items (item[0]..item[41]) come back as None on the first trace, and on the second trace snapshotSet is reported as a type mismatch against the recording's list of items, i.e. nothing of the public snapshot catalog is served.
Why: a client that resolves a public/AMI-backing snapshot (to copy it, to size a volume, or to verify an image's backing snapshot) finds no rows and concludes the snapshot does not exist.
Fix: the public (amazon-owned) snapshot catalog seed behind the DescribeSnapshots handler, and the snapshotSet serializer's empty/single-item shape.
Traces: ec2-catalog-describe-snapshots#task#1; ec2-catalog-describe-snapshots#task#2.

Cause 5 of 5: DescribeVpcEndpointServices publishes base endpoint DNS names under a .vpce.localhost suffix.
AWS: Smithy: ServiceDetail.BaseEndpointDnsNames, xmlName "baseEndpointDnsNameSet" -- "The DNS names for the service"; ServiceDetail.ServiceId -- "The ID of the endpoint service". AWS publishes base endpoint DNS names for an AWS-owned endpoint service under <service>.<region>.vpce.amazonaws.com.
Emulator: serves <service>.<region>.vpce.localhost -- cassandra-streams.us-west-2.vpce.localhost, codecatalyst.us-west-2.vpce.localhost, emr-service-cell01.us-west-2.vpce.localhost -- a .localhost name that is neither AWS's published name nor an address the emulator answers on; the replay classifies each as host_not_own.
Why: a client that builds an interface-endpoint hostname from BaseEndpointDnsNames (the documented way to address a VPC endpoint) resolves a loopback-TLD name and reaches nothing.
Fix: the DNS-name builder in the DescribeVpcEndpointServices response serializer / its endpoint-service catalog, so the suffix is the AWS domain rather than the local one.
Note on ServiceId: the same three clusters also show serviceId drift (e.g. recorded vpce-svc-0ee30985e06084f10 vs emulator vpce-svc-4d8f2eab55353b3c3). The emulator's value does match AWS's vpce-svc-<17 hex> shape. Hypothesis: for AWS-owned endpoint services the serviceId is a published, environment-independent value and should come from the catalog rather than being minted; it is recorded here but the filed requirement is the DNS suffix.
Traces: ec2-catalog-describe-vpc-endpoint-services#task#1, #task#2, #task#3.

Related open issues describing the same shape of fault but NOT carrying any of these replay keys (owned_by was empty for all ten clusters): 20261207T145149Z-ec2-describevpcendpointservices-answers-a-non-aws-dns-suffix.md, 20261208T104503Z-ec2-region-and-endpoint-service-rows-advertise-hosts.md, 20261211T223901Z-ec2-static-aws-catalogs-are-synthesized-rather-than.md.

## Evidence
Cause 1 -- ec2-catalog-describe-managed-prefix-lists#task#1, DescribeManagedPrefixLists, 200 vs 200: $.DescribeManagedPrefixListsResponse.prefixListSet.item[0] expected {addressFamily IPv4, ownerId AWS, prefixListArn arn:aws:ec2:us-west-2:aws:prefix-list/pl-0068613c321dee54b, prefixListId pl-0068613c321dee54b, prefixListName com.amazonaws.us-west-2.route53-healthchecks, state create-complete}, got {prefixListId pl-0010e48fbe3f16acd, addressFamily IPv6, prefixListName com.amazonaws.us-west-2.ipv6.vpc-lattice, ...}; all indices 0..15 diverge.
Cause 2 -- ec2-catalog-describe-prefix-lists#task#1: item[0] expected {cidrSet.item 2600:1f68:4000::/39, prefixListId pl-38846151, prefixListName com.amazonaws.us-west-2.ipv6.s3express}, got {cidrSet.item [35.71.64.0/22, 52.94.10.0/24, 52.94.28.0/23], prefixListId pl-00a54069, ...}; item[1] got cidrSet 2001:db8:5:*::/50. ec2-vpc-attributes-and-account-settings#task#8: cidrSet.item[0..3] expected 3.5.76.0/22, 16.12.96.0/20, 16.12.112.0/21, 3.5.80.0/21, got 198.18.100.0/23, 198.18.102.0/23, 198.18.96.0/23, 198.18.98.0/23; item[4..9] missing.
Cause 3 -- ec2-catalog-get-managed-prefix-list-entries#task#15: entrySet.item[0..9] expected the ten published S3 ranges, got four 198.18.9x/10x.0/23 blocks (items 4..9 None, 0..3 wrong and flagged extra). ec2-sshp-traj-eic-managed-prefix-list-lookup-and-ownership#task#6: entrySet.item type_mismatch -- expected {cidr 203.0.113.10/29}, got [{198.18.16.0/23},{198.18.18.0/23},{198.18.20.0/23},{198.18.22.0/23}].
Cause 4 -- ec2-catalog-describe-snapshots#task#1: snapshotSet.item[0..41] all missing (got None) where the recording has amazon-alias snapshots with status completed / progress 100% / transferType standard. ec2-catalog-describe-snapshots#task#2: $.DescribeSnapshotsResponse.snapshotSet type_mismatch against the recorded item list.
Cause 5 -- ec2-catalog-describe-vpc-endpoint-services#task#1/#2/#3: baseEndpointDnsNameSet.item host_not_own -- expected cassandra-streams.us-west-2.vpce.amazonaws.com / codecatalyst.us-west-2.vpce.amazonaws.com / emr-service-cell01.us-west-2.vpce.amazonaws.com, got the same names under .vpce.localhost; serviceId value_mismatch on each.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay ec2-catalog-describe-managed-prefix-lists step task#1 and compare prefixListSet rows 0..15 against the recorded AWS-managed catalog.
3. Cause 2: replay ec2-catalog-describe-prefix-lists step task#1 and ec2-vpc-attributes-and-account-settings step task#8; inspect each row's prefixListId/prefixListName and cidrSet for 2001:db8::/198.18.0.0/15 placeholders.
4. Cause 3: replay ec2-catalog-get-managed-prefix-list-entries step task#15 and ec2-sshp-traj-eic-managed-prefix-list-lookup-and-ownership step task#6; count entrySet entries and check the CIDRs.
5. Cause 4: replay ec2-catalog-describe-snapshots steps task#1 and task#2 -- DescribeSnapshots scoped to amazon-owned snapshots returns an empty snapshotSet.
6. Cause 5: replay ec2-catalog-describe-vpc-endpoint-services steps task#1, task#2 and task#3 and read serviceDetailSet.item.baseEndpointDnsNameSet.
