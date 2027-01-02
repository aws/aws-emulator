Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-c9gd-m5zn
Issue-Step: task#27
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-c9gd-m5zn ec2-catalog-describe-instance-types-p5e-r8id
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i9g.metal-48xl"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i9ge.metal-48xl"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r8gd.metal-24xl"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r8gd.metal-48xl"].networkInfo.flexibleEnaQueuesSupport
Issue-Related: 20261222T081152Z-ec2-describeinstancetypes-catalog-rows-diverge-from-recorded-aws.md
Issue-Related: 20261224T112456Z-ec2-instance-type-catalog-rows-and-offerings-diverge.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: f6fe29250242dfd9fce32873300f4d713820e8d5

# EC2 DescribeInstanceTypes hardware facts wrong for i9g i9ge r8gd

> _Note: this issue was identified against the code base at commit `f6fe29250242dfd9fce32873300f4d713820e8d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
3 causes, one per diverging catalog page. DescribeInstanceTypes answers 200 but the hardware facts it publishes for several newer instance families do not match the catalog AWS serves. The open issue 'EC2 DescribeInstanceTypes hardware attributes diverge for c8a t2 t4g and t8i rows' (20261227T074755Z-ec2-describeinstancetypes-hardware-attributes-diverge-for-c8a-t2.md) records the same fault for different families and carries none of the replay keys below, so it does not cover them; 'ec2 published-catalog reads diverge...' (20261228T103709Z) likewise covers other catalog operations.

AWS (all three causes): recorded behavior only — DescribeInstanceTypes is a published catalog read; for a given instanceType AWS returns fixed, per-type hardware facts. The requirement is that every member the recording asserts for a type matches it exactly: ebsInfo.attachmentLimitType, ebsInfo.maximumEbsAttachments and the whole ebsInfo.ebsOptimizedInfo block (baseline/maximum bandwidth, IOPS and throughput); instanceStorageInfo.disks.item.count/sizeInGB and totalSizeInGB; networkInfo (networkPerformance, maximumNetworkInterfaces, maximumNetworkCards, ipv4AddressesPerSecondaryInterface, flexibleEnaQueuesSupport, secondaryNetworkSupported, trafficMirroringSupport, enaSrdSupported, efaSupported/efaInfo, bandwidthWeightings and every networkCards entry's baseline/peak bandwidth, networkPerformance, defaultEnaQueueCountPerInterface, maximumNetworkInterfaces and interfaceTypeSet); processorInfo.sustainedClockSpeedInGhz; hibernationSupported; rebootMigrationSupport; and vCpuInfo.validCores. These are catalog constants, not per-run values.

Emulator (all three causes): the rows are synthesised from a generic per-size formula rather than from the published per-type facts, so whole blocks are wrong at once — EBS attachment limits and attachmentLimitType, EBS-optimized bandwidth/IOPS/throughput, instance-store disk count and size, network card bandwidth and ENA queue defaults, EFA support and efaInfo, bandwidthWeightings, clock speed, hibernation support and the validCores list all diverge for the affected types.

Why: a client that sizes storage, network or EFA capacity from DescribeInstanceTypes — including the emulator's own RunInstances interface/ENA-queue limit checks, which must read the same catalog — computes from facts no AWS Region publishes, so capacity and placement decisions taken against the emulator do not hold against AWS.

Fix: the instance-type catalog backing DescribeInstanceTypes must carry the published per-type rows for these families instead of deriving them, and RunInstances' limit checks must read that same catalog.

Cause 1 of 3: the i9g family page (i9g.2xlarge, i9g.12xlarge, i9g.16xlarge, i9g.24xlarge, i9g.48xlarge).
  Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#27.
Cause 2 of 3: the i9ge family page (i9ge.xlarge, i9ge.2xlarge, i9ge.3xlarge, i9ge.12xlarge, i9ge.18xlarge, i9ge.24xlarge, i9ge.48xlarge).
  Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#28.
Cause 3 of 3: the r8gd family page (r8gd.2xlarge, r8gd.12xlarge, r8gd.16xlarge, r8gd.24xlarge, r8gd.48xlarge).
  Traces: ec2-catalog-describe-instance-types-p5e-r8id#task#30.

## Evidence
Cause 1 — ec2-catalog-describe-instance-types-c9gd-m5zn#task#27, 200->200. i9g.12xlarge: ebsInfo.attachmentLimitType expected 'dedicated', got 'shared'; ebsOptimizedInfo.baselineBandwidthInMbps expected '15000', got '10200'; baselineIops expected '60000', got '45000'; baselineThroughputInMBps expected '1875.0', got '1275.0'; maximumBandwidthInMbps expected '15000', got '10200'; maximumIops expected '60000', got '45000'; maximumThroughputInMBps expected '1875.0', got '1275.0'; maximumEbsAttachments expected '32', got '21'; instanceStorageInfo.disks.item.count expected '2', got '6'; disks.item.sizeInGB expected '5625', got '1900'; totalSizeInGB expected '11250', got '11400'; plus networkInfo, processorInfo.sustainedClockSpeedInGhz, rebootMigrationSupport and vCpuInfo.validCores divergences across i9g.16xlarge/24xlarge/2xlarge/48xlarge.
Cause 2 — ec2-catalog-describe-instance-types-c9gd-m5zn#task#28, 200->200. i9ge.xlarge: attachmentLimitType expected 'dedicated', got 'shared'; baselineBandwidthInMbps expected '1250', got '1150'; baselineIops expected '5000', got '6000'; baselineThroughputInMBps expected '156.25', got '143.75'; maximumBandwidthInMbps expected '10000', got '4750'; maximumIops expected '40000', got '18750'; maximumThroughputInMBps expected '1250.0', got '593.75'; maximumEbsAttachments expected '32', got '26'; hibernationSupported expected 'true', got 'false'; instanceStorageInfo.disks.item.sizeInGB and totalSizeInGB expected '2500', got '950'; plus networkInfo/validCores divergences across the rest of the i9ge page.
Cause 3 — ec2-catalog-describe-instance-types-p5e-r8id#task#30, 200->200. r8gd.48xlarge: attachmentLimitType expected 'dedicated', got 'shared'; baselineBandwidthInMbps expected '40000', got '40800'; baselineIops expected '240000', got '180000'; baselineThroughputInMBps expected '5000.0', got '5100.0'; maximumEbsAttachments expected '128', got '21'; networkInfo.bandwidthWeightings expected {item:[default, ebs-1, vpc-1]}, got None; networkInfo.efaInfo expected {maximumEfaInterfaces '1'}, got None; efaSupported expected 'true', got 'false'; plus flexibleEnaQueuesSupport, networkCards and validCores divergences across the r8gd page.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture ec2-catalog-describe-instance-types-c9gd-m5zn, step task#27 — DescribeInstanceTypes for the i9g family; compare ebsInfo, instanceStorageInfo, networkInfo, processorInfo, rebootMigrationSupport and vCpuInfo.validCores against the recorded rows.
3. Cause 2: same fixture, step task#28 — the i9ge family page.
4. Cause 3: replay fixture ec2-catalog-describe-instance-types-p5e-r8id, step task#30 — the r8gd family page, including bandwidthWeightings, efaInfo/efaSupported and maximumEbsAttachments.
5. Every asserted catalog member must equal the recorded value for that instanceType.
