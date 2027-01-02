Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-cluster-create-unsupported-kafka-version-rejected
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-cluster-create-unsupported-kafka-version-rejected kafka-create-cluster-v2-network-type-outside-enum kafka-replicator-not-found-and-validation-errors kafka-replicator-notfound-errors kafka-replicator-notfound-paths
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|CreateClusterV2|4xx->4xx|$.invalidParameter
Issue-Key: kafka|CreateClusterV2|4xx->4xx|$.message
Issue-Key: kafka|DescribeReplicator|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 4b352a7d1cd567cf84d5ba5400b06df4855f6070

# MSK refusal bodies misattribute invalidParameter and diverge in message text (3 causes)

> _Note: this issue was identified against the code base at commit `4b352a7d1cd567cf84d5ba5400b06df4855f6070`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateClusterV2

## Description
THREE causes, one shared fault: the emulator returns the right HTTP status for these refusals but the error BODY is wrong - it blames the wrong input member in `invalidParameter`, omits it entirely, or words the `message` differently from AWS. All three must be closed.

Cause 1 of 3 - CreateClusterV2 blames brokerNodeGroupInfo for an unsupported kafkaVersion.
AWS: Smithy kafka#CreateClusterV2 (POST /api/v2/clusters) takes Provisioned: ProvisionedRequest, whose required members include KafkaVersion (jsonName 'kafkaVersion', __stringMin1Max128) and BrokerNodeGroupInfo (jsonName 'brokerNodeGroupInfo'); the refusal shape is BadRequestException (@httpError 400) with members invalidParameter ('The parameter that caused the error') and message ('The description of the error'). The set of supported Kafka versions is not in the model, so recorded behavior only: a CreateClusterV2 naming a Kafka version MSK does not support is refused with HTTP 400 / BadRequestException whose invalidParameter is the member that carried the bad value - 'kafkaVersion'. The message the emulator already produces for this case matches AWS and is not at issue.
Emulator: HTTP 400 / BadRequestException with the right message but invalidParameter 'brokerNodeGroupInfo' - the refusal is attributed to a sibling member that was well formed.
Why: invalidParameter exists precisely so a client can point at the field to correct; CDK/CloudFormation surfacing, form validation and operator tooling echo it. Blaming brokerNodeGroupInfo sends a caller to edit broker subnets/instance type when the only bad value is the Kafka version, and a parity test that asserts the blamed member fails.
Fix: the CreateClusterV2 validation path in services/service-com-amazonaws-kafka-kafka (the provisioned-request Kafka-version check) must set BadRequestException.invalidParameter to the member it actually rejected ('kafkaVersion'), not to the enclosing/neighbouring member.
Traces: kafka-cluster-create-unsupported-kafka-version-rejected#task#1.

Cause 2 of 3 - CreateClusterV2 fails the whole body parse for a NetworkType outside the enum instead of validating the member.
AWS: Smithy kafka#ConnectivityInfo.NetworkType targets the enum NetworkType with values IPV4 and DUAL; CreateClusterV2 models BadRequestException(400) as above. Recorded behavior only for the text: a CreateClusterV2 whose ConnectivityInfo.networkType is a value outside that enum is refused with HTTP 400 / BadRequestException, invalidParameter 'networkType', and message 'Invalid NetworkType value in ConnectivityInfo. When creating a cluster, only IPV4 is supported.' - that whole sentence is fixed text (no request or state values are interpolated into it), and note it is narrower than the enum: on the CREATE path even the modeled DUAL is refused.
Emulator: HTTP 400 with NO invalidParameter member at all and message 'Invalid request body' - the unknown enum token makes the request body fail deserialization wholesale, so no member-level validation ever runs and nothing names the offending field.
Why: 'Invalid request body' tells a client nothing about which of dozens of members is wrong, and the absent invalidParameter breaks any consumer that reads it. A client cannot learn from the emulator that IPV4 is the only value CreateClusterV2 accepts, which is the single most useful thing this refusal carries.
Fix: the CreateClusterV2 request deserializer/validation for ConnectivityInfo must accept an unknown enum token into member-level validation rather than rejecting the body, and emit BadRequestException with invalidParameter 'networkType' and the sentence above.
Traces: kafka-create-cluster-v2-network-type-outside-enum#task#1.

Cause 3 of 3 - DescribeReplicator's not-found message carries an 'Invalid parameter replicatorArn: ' prefix AWS does not use on this path.
AWS: Smithy kafka#DescribeReplicator (GET /replication/v1/replicators/{ReplicatorArn}, ReplicatorArn a required @httpLabel) models NotFoundException (@httpError 404) with members invalidParameter and message. The text is not modeled, so recorded behavior only: DescribeReplicator on a well-formed but never-issued replicator ARN answers HTTP 404 / NotFoundException with message exactly 'The requested resource doesn’t exist.' - the whole sentence is fixed text ending in a typographic apostrophe U+2019, with no member name interpolated.
Emulator: HTTP 404 / NotFoundException with message 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' - the status and error code are right, the message carries an extra member-attribution prefix, and it does so identically on all three fixtures that exercise the replicator not-found read path.
Why: a client that reproduces AWS's wording, matches the refusal text, or diffs it in parity tooling sees text AWS never produces for this operation; the prefix also implies the ARN was malformed ('Invalid parameter') when it was well formed and simply named nothing.
Fix: the shared replicator not-found constructor behind DescribeReplicator in services/service-com-amazonaws-kafka-kafka - on the replicator READ path it must emit this service's bare absence sentence and put any member attribution in the invalidParameter member, not in the message.
Note for the fixer: the OPEN issue 20261230T211912Z-kafka-msk-replicator-not-found-refusals-omit-the-invalid--r2.md asked for exactly the opposite (it reports the prefix as MISSING, from behavioral checks on DescribeReplicator/DeleteReplicator). The prefix is now present and the wire recording of DescribeReplicator shows the bare sentence, so that change has over-corrected on this path; reconcile the two before editing - do not simply revert, since the delete-path checks that issue cites are not what this fixture exercises.
Traces: kafka-replicator-not-found-and-validation-errors#task#1 (cluster of 3: kafka-replicator-notfound-errors#task#1, kafka-replicator-notfound-paths#task#1).

## Evidence
Replay of simparity-wire-aws-v1 (84 fixtures, 364 steps, 354 passed).

Cause 1 - fixture kafka-cluster-create-unsupported-kafka-version-rejected, step task#1, CreateClusterV2: HTTP 400 both sides; $.invalidParameter expected 'kafkaVersion', got 'brokerNodeGroupInfo'. divergence_key service=kafka|CreateClusterV2|status=400->400|keys=$.invalidParameter

Cause 2 - fixture kafka-create-cluster-v2-network-type-outside-enum, step task#1, CreateClusterV2: HTTP 400 both sides; $.invalidParameter expected 'networkType', got (member absent); $.message expected 'Invalid NetworkType value in ConnectivityInfo. When creating a cluster, only IPV4 is supported.', got 'Invalid request body'. divergence_key service=kafka|CreateClusterV2|status=400->400|keys=$.invalidParameter,$.message

Cause 3 - fixture kafka-replicator-not-found-and-validation-errors, step task#1, DescribeReplicator: HTTP 404 both sides, Code 'NotFoundException' both sides; $.message expected 'The requested resource doesn’t exist.', got 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' Same divergence in kafka-replicator-notfound-errors#task#1 and kafka-replicator-notfound-paths#task#1 (one cluster, affected_count 3). divergence_key service=kafka|DescribeReplicator|status=404->404|keys=$.message

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: CreateClusterV2(ClusterName=<name>, Provisioned={kafkaVersion:'<a version MSK does not support>', numberOfBrokerNodes:2, brokerNodeGroupInfo:{<valid subnets/instanceType>}}). Observe HTTP 400 BadRequestException with invalidParameter 'brokerNodeGroupInfo'; AWS names 'kafkaVersion'.
3. Cause 2: CreateClusterV2 with Provisioned.brokerNodeGroupInfo.connectivityInfo.networkType set to a token outside the NetworkType enum (e.g. 'IPV6'). Observe HTTP 400 with message 'Invalid request body' and no invalidParameter; AWS answers invalidParameter 'networkType' and message 'Invalid NetworkType value in ConnectivityInfo. When creating a cluster, only IPV4 is supported.'
4. Cause 3: DescribeReplicator(ReplicatorArn='arn:aws:kafka:<region>:<account>:replicator/<never-created>/00000000-0000-0000-0000-000000000000-1'). Observe HTTP 404 NotFoundException with message 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'; AWS answers the bare 'The requested resource doesn’t exist.' (U+2019 apostrophe).
5. Re-replay kafka-cluster-create-unsupported-kafka-version-rejected#task#1, kafka-create-cluster-v2-network-type-outside-enum#task#1, kafka-replicator-not-found-and-validation-errors#task#1, kafka-replicator-notfound-errors#task#1, kafka-replicator-notfound-paths#task#1.
