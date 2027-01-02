Issue-Source: trace-sweep-divergence
Issue-Trace: create-fleet-reserved-capacity-allocation-strategy-enum
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-fleet-reserved-capacity-allocation-strategy-enum ec2-create-fleet-allowed-instance-type-entry-over-length-refused-past-dry-run ec2-create-fleet-default-target-capacity-type-outside-enum-refused ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum ec2-create-fleet-oversized-allowed-list-answered-by-dry-run-and-template-lookup ec2-create-fleet-reservation-type-outside-allowed-values ec2-create-fleet-spot-interruption-behavior-outside-its-enum-refused ec2-create-fleet-target-capacity-unit-type-enum-refused ec2-fleet-allowed-instance-type-pattern ec2-fleet-instance-requirements-accelerator-manufacturer-outside-enum-rejected ec2-fleet-instance-requirements-local-storage-outside-enum-rejected ec2-fleet-override-placement-tenancy-unrecognized ec2-create-fleet-reserved-capacity-fallback-market-type-refused ec2-create-fleet-spot-allocation-strategy-enum ec2-create-fleet-type-outside-allowed-values-rejected ec2-fleet-on-demand-allocation-strategy-enum ec2-fleet-override-accelerator-name-outside-enum-rejected ec2-instance-requirements-allowed-type-length-limit ec2-instance-requirements-excluded-type-length-bound ec2-instance-requirements-excluded-type-pattern ec2-instance-types-from-requirements-allowed-list-size-bound ec2-instance-types-from-requirements-excluded-count-bounds ec2-recycle-bin-list-images-max-results-over-one-thousand-refused ec2-register-image-architecture-value-outside-enum-refused ec2-run-instances-placement-tenancy-enum-dry-run ec2-trajwire-deb-deb-security-group-name-passed-with-subnet r8in-large-four-interfaces-ena-queue-cap ec2-instance-connect-endpoint-ip-address-type-values
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|GetInstanceTypesFromInstanceRequirements|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|GetInstanceTypesFromInstanceRequirements|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ListImagesInRecycleBin|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ListImagesInRecycleBin|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|RegisterImage|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateInstanceConnectEndpoint|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateInstanceConnectEndpoint|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261229T034022Z-ec2-runinstances-network-interface-and-ena-queue-validation.md
Issue-Related: 20261230T143459Z-ec2-answers-dryrun-before-validating-parameters-on-three.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: f6fe29250242dfd9fce32873300f4d713820e8d5

# EC2 parameter refusals answer non-AWS error codes across seven operations

> _Note: this issue was identified against the code base at commit `f6fe29250242dfd9fce32873300f4d713820e8d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFleet

## Description
7 causes. Seven EC2 operations refuse a bad parameter with an error code and message the emulator authored rather than the code and message AWS publishes for that error class. The status (400) is right in every case; the Code element and the Message element are not. The open issues 'ec2 parameter-refusal error codes and messages do not match AWS wording (4 causes)' (20261229T034022Z) and 'EC2 refusals answer the wrong error code and skip resource lookup ordering' (20261227T074755Z) describe the same shape on other operations and carry none of the replay keys below.

Cause 1 of 7: CreateFleet with a malformed LaunchTemplateId.
  AWS: recorded behavior only — a syntactically invalid launch-template id is a malformed-identifier refusal: HTTP 400, code 'InvalidLaunchTemplateId.Malformed', message "The specified launch template ID '<id>' is malformed." The fixed text is "The specified launch template ID '" ... "' is malformed."; the only variable part is the launch-template id taken from the request.
  Emulator: HTTP 400, code 'UnsupportedOperation', message 'CreateFleet places spot and on-demand capacity; defaultTargetCapacityType <value> draws its capacity from a reservation, which this service does not place' — the identifier is never parsed, and the emulator answers a capability complaint about a different field instead.
  Why: the client sees a permanent 'operation unsupported' instead of a retriable malformed-input error, so it abandons the call rather than correcting the id; SDK error-matching on InvalidLaunchTemplateId.Malformed never fires.
  Fix: CreateFleet's validation must parse LaunchTemplateSpecification ids first and raise InvalidLaunchTemplateId.Malformed.
  Traces: create-fleet-reserved-capacity-allocation-strategy-enum#task#2 (17-step cluster, including ec2-create-fleet-default-target-capacity-type-outside-enum-refused#task#2..#4, ec2-create-fleet-spot-interruption-behavior-outside-its-enum-refused#task#1..#2, ec2-create-fleet-target-capacity-unit-type-enum-refused#task#1..#2, ec2-fleet-allowed-instance-type-pattern#task#3..#4).

Cause 2 of 7: CreateFleet with an empty AMI id list.
  AWS: recorded behavior only — HTTP 400 whose message is "Parameter 'amiIdList' cannot be empty." The fixed text names the empty parameter; the parameter name is the only variable part.
  Emulator: answers the enum complaint for a different member entirely — "The value '<value>' for BurstablePerformance is not valid. Valid values: [included, required, excluded]" — so an empty list is never detected.
  Why: the client is pointed at the wrong request member and cannot find the real defect.
  Fix: CreateFleet's validation must check list members for emptiness, and must report the first offending member rather than an unrelated one.
  Traces: ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum#task#5 (10-step cluster).

Cause 3 of 7: GetInstanceTypesFromInstanceRequirements with an AllowedInstanceTypes entry longer than the modelled maximum.
  AWS: Smithy: InstanceRequirements.AllowedInstanceTypes members carry a @length max of 30. The recording shows HTTP 400, code 'InvalidParameterValue', message 'AllowedInstanceTypes contains an instance type that has more than the maximum allowed number of characters (30).' — fixed text, with the limit (30) as its only variable part; the offending value is NOT echoed.
  Emulator: code 'ValidationError' with a generic constraint report, "1 validation error detected: Value '<value>' at 'instanceRequirements.allowedInstanceTypes.1.member' failed to satisfy constraint: Member must have length less than or equal to 30". ValidationError is not an EC2 Query error code at all.
  Why: an SDK that retries or branches on InvalidParameterValue never matches, and the message leaks an internal member path instead of AWS's sentence.
  Fix: the shared constraint-validation layer must render EC2 length violations as InvalidParameterValue with AWS's per-member sentence, not as a generic ValidationError.
  Traces: ec2-instance-requirements-allowed-type-length-limit#task#3 (7-step cluster, including ec2-instance-requirements-excluded-type-length-bound#task#4, ec2-instance-requirements-excluded-type-pattern#task#1..#2, ec2-instance-types-from-requirements-allowed-list-size-bound#task#2, ec2-instance-types-from-requirements-excluded-count-bounds#task#2).

Cause 4 of 7: ListImagesInRecycleBin with MaxResults above 1000.
  AWS: recorded behavior only — HTTP 400, code 'InvalidRequest', message "The value for 'max-results' is not valid. Specify a value between 1 and 1000." Fixed text; the parameter name and the 1..1000 bounds are the requirement.
  Emulator: code 'InvalidMaxResults', message 'Value ( 1001 ) for parameter maxResults is invalid. Expecting a value smaller than or equal to 1000.' — a code AWS does not use for this operation, and wording that echoes the submitted value.
  Why: error-code branching on InvalidRequest fails, and the client is told a different rule (no lower bound) than AWS enforces.
  Fix: the ListImagesInRecycleBin handler's MaxResults validation must raise InvalidRequest with AWS's sentence.
  Traces: ec2-recycle-bin-list-images-max-results-over-one-thousand-refused#task#2 (2-step cluster).

Cause 5 of 7: RegisterImage with an Architecture outside its enum.
  AWS: Smithy: com.amazonaws.ec2#ArchitectureValues = i386, x86_64, arm64, x86_64_mac, arm64_mac. The recording shows HTTP 400 with message "Invalid value '<value>' for architecture." — fixed text with the rejected value taken from the request; the admitted set is not listed.
  Emulator: the generic "1 validation error detected: Value '<value>' at 'architecture' failed to satisfy constraint: Member must satisfy enum value set: [i386, x86_64, arm64, x86_64_mac, arm64_mac]".
  Why: the message does not match AWS's wording for an out-of-enum architecture, so message-matching clients and human operators see a shape no AWS Region produces.
  Fix: RegisterImage's architecture validation must emit AWS's per-parameter sentence instead of the generic constraint report.
  Traces: ec2-register-image-architecture-value-outside-enum-refused#task#2 (2-step cluster).

Cause 6 of 7: RunInstances with Placement.Tenancy outside its enum.
  AWS: Smithy: com.amazonaws.ec2#Tenancy = default, dedicated, host. The recording shows HTTP 400, code 'InvalidParameterValue', message 'Value (<value>) for parameter tenancy is invalid.' — fixed text in AWS's 'Value (x) for parameter y is invalid.' form, with the rejected value from the request.
  Emulator: code 'InvalidTenancy', message "Invalid value '<value>' for Tenancy." — a code AWS does not publish for RunInstances and a differently-shaped sentence.
  Why: a client branching on InvalidParameterValue to correct the launch request does not match.
  Fix: the RunInstances placement validation must raise InvalidParameterValue with the 'Value (x) for parameter tenancy is invalid.' wording.
  Traces: ec2-run-instances-placement-tenancy-enum-dry-run#task#3 (4-step cluster, including ec2-run-instances-placement-tenancy-enum-dry-run#task#4, ec2-trajwire-deb-deb-security-group-name-passed-with-subnet#task#5, r8in-large-four-interfaces-ena-queue-cap#task#4).

Cause 7 of 7: CreateInstanceConnectEndpoint with an IpAddressType the subnet cannot carry.
  AWS: recorded behavior only — HTTP 400, code 'InvalidParameterValue', message 'The specified IP address type is not compatible with the specified subnet. Specify a valid IP address type and retry your request.' — entirely fixed text; neither the type nor the subnet id is interpolated.
  Emulator: code 'InvalidParameterCombination', message "Invalid value '<type>' for ipAddressType. The subnet '<subnet-id>' has no CIDR block for it" — wrong code, and wording that echoes the request's type and subnet id.
  Why: clients distinguishing a bad single value (InvalidParameterValue) from a bad combination of values get the wrong classification for this refusal.
  Fix: CreateInstanceConnectEndpoint's ipAddressType/subnet compatibility check must raise InvalidParameterValue with AWS's fixed sentence.
  Traces: ec2-instance-connect-endpoint-ip-address-type-values#task#6.

## Evidence
Cause 1 — create-fleet-reserved-capacity-allocation-strategy-enum#task#2, CreateFleet, 400->400. Code expected 'InvalidLaunchTemplateId.Malformed', got 'UnsupportedOperation'. Message expected "The specified launch template ID 'lt-0123456789abcdef0' is malformed.", got "CreateFleet places spot and on-demand capacity; defaultTargetCapacityType 'reserved-capacity' draws its capacity from a reservation, which this service does not place". 17 steps.
Cause 2 — ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum#task#5, CreateFleet, 400->400. Message expected "Parameter 'amiIdList' cannot be empty.", got "The value 'sometimes' for BurstablePerformance is not valid. Valid values: [included, required, excluded]". 10 steps.
Cause 3 — ec2-instance-requirements-allowed-type-length-limit#task#3, GetInstanceTypesFromInstanceRequirements, 400->400. Code expected 'InvalidParameterValue', got 'ValidationError'. Message expected 'AllowedInstanceTypes contains an instance type that has more than the maximum allowed number of characters (30).', got "1 validation error detected: Value 't3.microxxxxxxxxxxxxxxxxxxxxxxx' at 'instanceRequirements.allowedInstanceTypes.1.member' failed to satisfy constraint: Member must have length less than or equal to 30". 7 steps.
Cause 4 — ec2-recycle-bin-list-images-max-results-over-one-thousand-refused#task#2, ListImagesInRecycleBin, 400->400. Code expected 'InvalidRequest', got 'InvalidMaxResults'. Message expected "The value for 'max-results' is not valid. Specify a value between 1 and 1000.", got 'Value ( 1001 ) for parameter maxResults is invalid. Expecting a value smaller than or equal to 1000.'. 2 steps.
Cause 5 — ec2-register-image-architecture-value-outside-enum-refused#task#2, RegisterImage, 400->400. Message expected "Invalid value 'sparc64' for architecture.", got "1 validation error detected: Value 'sparc64' at 'architecture' failed to satisfy constraint: Member must satisfy enum value set: [i386, x86_64, arm64, x86_64_mac, arm64_mac]". 2 steps.
Cause 6 — ec2-run-instances-placement-tenancy-enum-dry-run#task#3, RunInstances, 400->400. Code expected 'InvalidParameterValue', got 'InvalidTenancy'. Message expected 'Value (shared) for parameter tenancy is invalid.', got "Invalid value 'shared' for Tenancy.". 4 steps.
Cause 7 — ec2-instance-connect-endpoint-ip-address-type-values#task#6, CreateInstanceConnectEndpoint, 400->400. Code expected 'InvalidParameterValue', got 'InvalidParameterCombination'. Message expected 'The specified IP address type is not compatible with the specified subnet. Specify a valid IP address type and retry your request.', got "Invalid value 'ipv6' for ipAddressType. The subnet 'subnet-0000002cf31b053b2' has no CIDR block for it".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. Cause 1: fixture create-fleet-reserved-capacity-allocation-strategy-enum, step task#2 — CreateFleet with a malformed LaunchTemplateId; expect 400/InvalidLaunchTemplateId.Malformed.
3. Cause 2: fixture ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum, step task#5 — CreateFleet with an empty amiIdList; expect the empty-parameter message.
4. Cause 3: fixture ec2-instance-requirements-allowed-type-length-limit, step task#3 — GetInstanceTypesFromInstanceRequirements with an AllowedInstanceTypes entry over 30 characters; expect 400/InvalidParameterValue.
5. Cause 4: fixture ec2-recycle-bin-list-images-max-results-over-one-thousand-refused, step task#2 — ListImagesInRecycleBin with MaxResults=1001; expect 400/InvalidRequest.
6. Cause 5: fixture ec2-register-image-architecture-value-outside-enum-refused, step task#2 — RegisterImage with Architecture outside the enum; expect AWS's "Invalid value '<value>' for architecture.".
7. Cause 6: fixture ec2-run-instances-placement-tenancy-enum-dry-run, step task#3 — RunInstances with Placement.Tenancy outside {default,dedicated,host}; expect 400/InvalidParameterValue.
8. Cause 7: fixture ec2-instance-connect-endpoint-ip-address-type-values, step task#6 — CreateInstanceConnectEndpoint with an IpAddressType the subnet cannot carry; expect 400/InvalidParameterValue.
