Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sns.sns-topic-display-name-too-long-rejected
Issue-Key: cloudformation__sns.sns-topic-display-name-too-long-rejected|run#11|AssertionError|assert got_error == want_error, f"CREATE_FAILED reason: expected {want_error!r}, got {got_error!r}"
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 7b5be6294b5ed39e758e6338d06d58a8f28393dd

# sns: a too-long topic DisplayName is refused with "Invalid parameter: DisplayName" even when the write arrived in the Attributes map, where SNS says "Invalid parameter: Attributes Reason: DisplayName"

> _Note: this issue was identified against the code base at commit `7b5be6294b5ed39e758e6338d06d58a8f28393dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTopic

## Description
One net-new root cause, surfaced through a CloudFormation AWS::SNS::Topic deploy whose DisplayName exceeds SNS's 100-character limit.

Related, but NOT covering this: 20261111T063459Z-cloudformation-sns-2-net-new-causes-a-refused.md (open) carried this same check under its Cause 2, which bundled TWO things — the missing '(Service: …, Status Code: …, Request ID: …)' segment of the resource-handler reason, and the quoted SNS message. The wrapper half is now behind us: the CREATE_FAILED reason parses cleanly as 'Resource handler returned message: "<message> (Service: Sns, Status Code: 400, Request ID: <id>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)', which is why this check's replay key moved and it is no longer owned. What remains, and what this issue is about, is the SNS message inside the quotes.

Cause 1 of 1: SNS's DisplayName length refusal is not framed by the input member the value arrived in, so a CreateTopic that carries DisplayName in its Attributes MAP gets the sentence SNS reserves for a write given the attribute BY NAME.
AWS: Smithy: sns#CreateTopic models InvalidParameterException (awsQueryError code "InvalidParameter", httpError 400) — "Indicates that a request parameter does not comply with the associated constraints" — and CreateTopicInput$Attributes is the TopicAttributesMap that carries DisplayName ("DisplayName – The display name to use for a topic with SMS, email, and email-json subscriptions"). The 100-character ceiling itself and the wording of the refusal are recorded behavior only: a DisplayName longer than 100 characters is refused with HTTP 400, Error.Code "InvalidParameter", and the message framed by the member the value arrived in — "Invalid parameter: Attributes Reason: <AttributeName>" when the value came in the Attributes map (CreateTopic, SetTopicAttributes with an Attributes map), and "Invalid parameter: <AttributeName>" when the attribute was given by name. In both forms "Invalid parameter: ", "Attributes Reason: " and the colons are fixed text; the only value is the attribute name taken from the request (here "DisplayName"). The emulator already encodes exactly this member framing for its sibling attributes — the repo's own recorded evidence, cited in services/service-com-amazonaws-sns-amazonsimplenotificationservice/src/state/topic_attributes.rs, is that a bad TracingConfig answers "Invalid parameter: Attributes Reason: Invalid tracing config value: Sampled" through CreateTopic and "Invalid parameter: Invalid tracing config value: Sampled" through SetTopicAttributes, and that a MaximumMessageSize of 1023 through CreateTopic answers "Invalid parameter: Attributes Reason: MaximumMessageSize: 1023 is not an integer between 1024 and 1048576 bytes". DisplayName is the one attribute left out of that framing.
Emulator: a CreateTopic whose Attributes map sets DisplayName to 101 characters is refused 400 InvalidParameter with the message "Invalid parameter: DisplayName" — the "Attributes Reason: " frame is missing. Through CloudFormation this reaches the caller as the CREATE_FAILED ResourceStatusReason 'Resource handler returned message: "Invalid parameter: DisplayName" (Service: Sns, Status Code: 400, Request ID: <id>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)', so the parsed tuple is ('Invalid parameter: DisplayName', 'Sns', '400', 'InvalidRequest') where AWS serves ('Invalid parameter: Attributes Reason: DisplayName', 'Sns', '400', 'InvalidRequest').
Why: the status (400) and the code (InvalidParameter / HandlerErrorCode InvalidRequest) are right, but the message is not the one SNS serves. A client that distinguishes an Attributes-map fault from a named-attribute fault by that frame — and CDK/CLI users, CloudFormation rollback diagnostics and any automation that matches on the handler reason string all read exactly this text — sees a sentence AWS never emits, and cannot tell which request member holds the offending value. It is also internally inconsistent with every other topic attribute in the same emulator, which do carry the frame.
Fix: the DisplayName branch of the shared topic-attribute value validator in SNS's state module — it must build its sentence through the same member framing the other attributes use (AttributeMember::whole_sentence_refusal) instead of formatting "Invalid parameter: {name}" unconditionally, so CreateTopic/SetTopicAttributes-with-a-map get the "Attributes Reason: " frame and a by-name write keeps the bare form. No change is needed in the CloudFormation handler: it already wraps whatever SNS says verbatim.
Traces: cloudformation__sns.sns-topic-display-name-too-long-rejected (file and line citations: services/service-com-amazonaws-sns-amazonsimplenotificationservice/src/state/topic_attributes.rs lines 333-334, the DISPLAY_NAME_ATTRIBUTE arm of value_refusal, contrasted with lines 335-337 and 399-412 which do frame by member; the map-member call site is services/service-com-amazonaws-sns-amazonsimplenotificationservice/src/ops/create_topic.rs lines 343-351, which passes state::AttributeMember::Map).

## Evidence
Check cloudformation__sns.sns-topic-display-name-too-long-rejected, [mismatch]:

AssertionError: CREATE_FAILED reason: expected ('Invalid parameter: Attributes Reason: DisplayName', 'Sns', '400', 'InvalidRequest'), got ('Invalid parameter: DisplayName', 'Sns', '400', 'InvalidRequest')

The tuple is (inner message, Service, Status Code, HandlerErrorCode) parsed out of the CREATE_FAILED ResourceStatusReason of logical id "Topic". Service "Sns", status "400" and HandlerErrorCode "InvalidRequest" all match; only SNS's own message diverges.

Expected (AWS):  Invalid parameter: Attributes Reason: DisplayName
Actual (emulator): Invalid parameter: DisplayName

Fixed text: "Invalid parameter: " + "Attributes Reason: " (present only when the value arrived in the Attributes map). Value from the request: the attribute name, "DisplayName". Nothing else in the sentence is derived from the request or from state.

Everything else in the check passes: the stack does settle at ROLLBACK_COMPLETE, the never-created topic is NotFound "Topic does not exist", and the positive-control stack with DisplayName "ok" reaches CREATE_COMPLETE and its topic is real.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. Direct reproduction against SNS: call CreateTopic with Name=<any valid topic name> and Attributes={"DisplayName": "x" * 101}. The call is refused 400 InvalidParameter; read Error.Message. AWS serves "Invalid parameter: Attributes Reason: DisplayName"; the emulator serves "Invalid parameter: DisplayName".
3. Contrast, same emulator: CreateTopic with Attributes={"TracingConfig": "Sampled"} — that refusal DOES carry the frame ("Invalid parameter: Attributes Reason: Invalid tracing config value: Sampled"), showing DisplayName is the inconsistent branch.
4. Through CloudFormation (the failing check's path): CreateStack with a single AWS::SNS::Topic whose Properties are {"TopicName": <name>, "DisplayName": "x" * 101}; wait for ROLLBACK_COMPLETE, then DescribeStackEvents and read the ResourceStatusReason of the CREATE_FAILED event for LogicalResourceId "Topic".
5. Replay check cloudformation__sns.sns-topic-display-name-too-long-rejected.
