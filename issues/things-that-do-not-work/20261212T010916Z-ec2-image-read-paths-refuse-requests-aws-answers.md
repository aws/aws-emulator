Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-images-amazon-linux-2
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-images-amazon-linux-2 ec2-catalog-describe-images-amazon-linux-2023 ec2-catalog-describe-images-deep-learning ec2-catalog-describe-images-ecs-optimized ec2-catalog-describe-images-eks-optimized ec2-catalog-describe-images-windows-server-2025-base ec2-catalog-describe-images-windows-server-base ec2-catalog-get-image-ancestry ec2-image-usage-report-describes
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeImages|2xx->4xx|$.DescribeImagesResponse
Issue-Key: ec2|DescribeImages|2xx->4xx|status
Issue-Key: ec2|GetImageAncestry|2xx->4xx|$.GetImageAncestryResponse
Issue-Key: ec2|GetImageAncestry|2xx->4xx|status
Issue-Related: 20261129T051558Z-ec2-image-and-ipam-token-paths-diverge-on.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7f5cff2ae8d00c44f33956df717460c6100b785f

# ec2 image read paths refuse requests AWS answers with 200

> _Note: this issue was identified against the code base at commit `7f5cff2ae8d00c44f33956df717460c6100b785f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImages

## Description
Three net-new causes, all on ec2 AMI read paths that answer HTTP 400 where the recorded service answers 200. They are bundled because they share one fault: the image read paths treat an image lookup that resolves to AWS-owned/no rows as a refusal instead of returning a (possibly empty) result set.

Cause 1 of 3: DescribeImages over the AWS-owned public AMI catalog is refused outright.
AWS: Smithy: DescribeImages input Owners (OwnerStringList, xmlName "Owner"), Filters (FilterList, xmlName "Filter"), ImageIds (ImageIdStringList); output Images -> xmlName "imagesSet"; the operation models NO errors at all and is paginated (MaxResults/NextToken). A request that selects AWS-owned public AMIs (owner alias amazon plus name/architecture/root-device filters) is therefore answered 200 with a populated imagesSet whose items carry imageId, imageLocation, imageState, imageOwnerId, creationDate, isPublic, architecture, imageType, sriovNetSupport, imageOwnerAlias "amazon", name, description, rootDeviceType, rootDeviceName, blockDeviceMapping, virtualizationType, hypervisor, enaSupport, platformDetails, usageOperation, deprecationTime, freeTierEligible and publicSsmParameterName. Recorded behavior: 200 with such an imagesSet (an Amazon Linux 2 kernel-5.10 HVM gp2 row owned by the amazon alias).
Emulator: 400, and the entire response document is absent -- the replay reports "$.DescribeImagesResponse: missing ... got None". The cluster covers 33 steps across the ec2-catalog-describe-images-amazon-linux-2, -amazon-linux-2023, -deep-learning, -ecs-optimized and -eks-optimized fixtures, i.e. every page of the public AMI catalog.
Why: any client that resolves a base AMI by owner+name filter -- launch templates, ASG/ECS/EKS bootstrap, Packer/CDK image lookups -- fails hard instead of receiving the catalog, so nothing downstream of an AMI lookup can run.
Fix: the DescribeImages handler and the AWS-owned public AMI catalog it reads (an owner/filter-only query must resolve against that catalog rather than being rejected).
Traces: ec2-catalog-describe-images-amazon-linux-2#task#1 (representative of the 33-step cluster).

Cause 2 of 3: GetImageAncestry is refused for every image in the catalog walk.
AWS: Smithy: GetImageAncestry input ImageId (target ImageId, required) and DryRun; output ImageAncestryEntries -> xmlName "imageAncestryEntrySet"; the operation models NO errors. Recorded behavior: 200 with an imageAncestryEntrySet whose items carry creationDate, imageId and imageOwnerAlias ("amazon" for an AWS-published image).
Emulator: 400 with no GetImageAncestryResponse body ($.GetImageAncestryResponse: missing, got None), for all 11 steps task#1..task#11 of the fixture.
Why: a client tracing an AMI's provenance chain (compliance/lineage checks on a derived image) gets a refusal, so the ancestry of any image is unreadable.
Fix: the GetImageAncestry handler plus the ancestry records of the image catalog it must read.
Traces: ec2-catalog-get-image-ancestry#task#1 (cluster of 11 steps, task#1..task#11).

Cause 3 of 3: DescribeImages for an AMI id that no longer resolves is refused with InvalidAMIID.NotFound instead of answering 200 with an empty imagesSet.
AWS: recorded behavior only -- DescribeImages models no errors, and the fixture's teardown polls DescribeImages for the AMI it has just deregistered, expecting status 200 with imagesSet empty. In that recording the id resolving to no image is an empty result, not a refusal.
Emulator: 400 with error code "InvalidAMIID.NotFound" and message "The image id '[ami-00000010034cdb840]' does not exist". In that message the fixed text is "The image id '[" ... "]' does not exist"; the only variable part is the AMI id taken from the request's ImageId list (the recorded ami-00000010034cdb840 is one run's value, not part of the template). Because the refusal never clears, the teardown poll exhausted 21 attempts and was capped at its 60 s budget.
Why: a client that polls DescribeImages to observe deregistration completing -- the standard teardown/`wait` idiom -- never sees the image disappear; it sees a terminal failure, so cleanup loops and idempotent teardown code break.
Fix: the DescribeImages handler's id-resolution path (an id that resolves to no visible image must drop out of the result set rather than raise), and the state transition that retires a deregistered image.
Traces: ec2-image-usage-report-describes#teardown#13.

## Evidence
Cause 1 -- ec2-catalog-describe-images-amazon-linux-2#task#1, DescribeImages: expected status 200, got 400; expected $.DescribeImagesResponse.imagesSet populated with the amazon-alias AMI row, got None (no response document). affected_count 33 across the five ec2-catalog-describe-images-* fixtures.
Cause 2 -- ec2-catalog-get-image-ancestry#task#1, GetImageAncestry: expected status 200, got 400; expected $.GetImageAncestryResponse.imageAncestryEntrySet with items {creationDate, imageId, imageOwnerAlias: 'amazon'}, got None. affected_count 11 (task#1..task#11).
Cause 3 -- ec2-image-usage-report-describes#teardown#13, DescribeImages: expected status 200 with $.DescribeImagesResponse.imagesSet empty, got 400 with {'Code': 'InvalidAMIID.NotFound', 'Message': "The image id '[ami-00000010034cdb840]' does not exist"}; the poll was capped at 60 s after 21 attempts.
No open issue owns any of these three replay keys (owned_by was empty for all three clusters in the replay report).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture ec2-catalog-describe-images-amazon-linux-2 step task#1 -- DescribeImages with an amazon-owner + name/architecture/root-device filter selection; observe 400 with no DescribeImagesResponse instead of 200 with the imagesSet row.
3. Cause 2: replay fixture ec2-catalog-get-image-ancestry step task#1 -- GetImageAncestry with the ImageId of an AWS-published AMI; observe 400 with no GetImageAncestryResponse instead of 200 with imageAncestryEntrySet.
4. Cause 3: replay fixture ec2-image-usage-report-describes step teardown#13 -- after DeregisterImage, poll DescribeImages with that ImageId; observe 400 InvalidAMIID.NotFound instead of 200 with an empty imagesSet.
