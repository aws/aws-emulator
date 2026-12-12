Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__iot.topic-rule-dynamodb-action-writes-message-into-payload-field dynamodb__iot.topic-rule-dynamodb-action-operation-template-deletes-the-keyed-item dynamodb__iot.dynamodbv2-rule-with-role-iot-cannot-assume-rejected dynamodb__iot.topic-rule-dynamodbv2-action-without-role-arn-rejected dynamodb__iot.dynamodbv2-put-item-denied-reaches-the-error-action-table
Issue-Key: dynamodb__iot.topic-rule-dynamodb-action-writes-message-into-payload-field|_deliver#23|AssertionError|raise AssertionError(f"no item for device {device!r} reached {table!r} after {sends} publishes")
Issue-Key: dynamodb__iot.topic-rule-dynamodb-action-operation-template-deletes-the-keyed-item|_publish_until#21|AssertionError|raise AssertionError(f"{what} did not happen after {sends} publishes to {topic!r}")
Issue-Key: dynamodb__iot.dynamodbv2-rule-with-role-iot-cannot-assume-rejected|_refusal#24|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {got!r}")
Issue-Key: dynamodb__iot.topic-rule-dynamodbv2-action-without-role-arn-rejected|run#13|AssertionError|assert got == ("InvalidRequestException", "1 validation error detected: Value null at "
Issue-Key: dynamodb__iot.dynamodbv2-put-item-denied-reaches-the-error-action-table|run#32|AssertionError|assert (failed.get("failedAction"), failed.get("failedResource")) == (
Issue-Commit: ba2da556a22554316b7718b395e1638812d0c5d5

# dynamodb__iot: 4 net-new causes — the dynamoDB (v1) topic-rule action never writes to the table, CreateTopicRule accepts an action whose role IoT cannot assume, the missing-roleArn message drops its 'null' value token, and the error-action failure record names the table ARN instead of the table name

> _Note: this issue was identified against the code base at commit `ba2da556a22554316b7718b395e1638812d0c5d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTopicRule

## Description
THIS BUNDLE CONTAINS 4 CAUSES.

Four independent defects in IoT's DynamoDB rule actions. They share the service token `dynamodb__iot` (the suite heading all five failing checks are listed under) and are bundled for that reason only — each must be closed on its own. The open IoT issues on file concern the data-plane/MQTT endpoint, CloudFormation resource types and unrelated message wordings; none names the DynamoDB rule actions or carries any of these replay keys.

Cause 1 of 4: the `dynamoDB` (v1) rule action delivers nothing — a published message never reaches the target table.
AWS: recorded behavior only (rule-action execution is not expressible in Smithy); the shape of the write is AWS's documented DynamoDB rule action. A topic rule with a single `dynamoDB` action writes one item per matching message, keyed by the action's `hashKeyField`/`hashKeyValue` (and `rangeKeyField`/`rangeKeyValue` when present) with the substitution templates resolved against the message and topic — e.g. `${topic(3)}`, `${timestamp()}`, or a field reference such as `${device}` — honouring `hashKeyType`/`rangeKeyType` (STRING vs NUMBER). The message itself is stored under the action's `payloadField`: a JSON message as the map of its attributes under that field name, and a non-JSON message as its bytes under that field name suffixed `_raw`. When the action's `operation` is a substitution template such as `${op}`, the resolved value selects INSERT or DELETE for the keyed item, leaving items under other keys in place.
Emulator: nothing is written. Both scenarios publish to a matched topic three times and poll the table with strongly consistent reads, and no item ever appears. Replay output: `AssertionError: no item for device 'meter-json' reached '<table>' after 3 publishes`; `AssertionError: the INSERT of 'meter-kept' did not happen after 3 publishes to '<topic>'`. The control calls in these checks succeed: the table is created and ACTIVE, the role is created, CreateTopicRule is accepted and the publish is accepted — only the delivery is missing. (The suite's `dynamoDBv2` action scenarios in this same group DO reach the table, so this is specific to the v1 `dynamoDB` action.)
Why: the v1 action is the one that keys items from templates and stores the raw payload; a rule-driven ingestion path built on it silently writes nothing. No telemetry lands, no `${op}`-driven delete is applied, and the failure is invisible — the rule exists, the publish is acknowledged, and only the absent items reveal it.
Fix: the IoT topic-rule action dispatcher in the iot service crate — implement the `dynamoDB` action beside the existing `dynamoDBv2` one: resolve the hash/range substitution templates (including `${topic(n)}`, `${timestamp()}` and message-field references) with their declared STRING/NUMBER types, resolve `operation` when it is a template (INSERT/DELETE), and store the message under `payloadField` (attribute map for JSON, `<payloadField>_raw` bytes for non-JSON).
Traces (failing check ids): dynamodb__iot.topic-rule-dynamodb-action-writes-message-into-payload-field, dynamodb__iot.topic-rule-dynamodb-action-operation-template-deletes-the-keyed-item.

Cause 2 of 4: CreateTopicRule accepts a `dynamoDBv2` action naming a role IoT cannot assume.
AWS: recorded behavior only (the trust check is not modeled). CreateTopicRule validates that the action's `roleArn` is assumable by IoT at create time. A role whose trust policy names only another service (here lambda.amazonaws.com) is refused with HTTP 400 `InvalidRequestException` and a message whose fixed head is `AWS IoT (iot.amazonaws.com) is unable to assume role (sts:AssumeRole) on resource: ` and whose fixed tail is `.  If the role was just created or updated, please try again in a few seconds.` — the only variable part is the offending role's ARN, echoed from the request between them. The refused rule must not exist: ListTopicRules must not list it. The positive control, an otherwise identical rule naming a role that DOES trust iot.amazonaws.com, is accepted, is listed, and writes published messages to the table; and after `UpdateAssumeRolePolicy` adds iot.amazonaws.com to the twin role's trust policy the previously refused rule is accepted and reads back with the same actions.
Emulator: the create succeeds. The call answers HTTP 200 with an empty body. Replay output: `AssertionError: expected a refusal, the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}`.
Why: the whole point of the create-time trust check is to fail fast on a misconfigured role instead of leaving a rule that silently drops every message at runtime. A client validated against the emulator ships a rule AWS would have refused outright, and the fault then appears only as missing data; the retry-after-propagation guidance in AWS's message (which SDK wrappers and IaC providers key on) is never exercised.
Fix: the CreateTopicRule (and UpdateTopicRule/ReplaceTopicRule) handler in the iot service crate — resolve each action's roleArn, verify its trust policy admits iot.amazonaws.com for sts:AssumeRole, and refuse with InvalidRequestException and AWS's head/tail message around the submitted role ARN, persisting no rule.
Traces (failing check id): dynamodb__iot.dynamodbv2-rule-with-role-iot-cannot-assume-rejected.

Cause 3 of 4: the missing-`roleArn` validation message omits the `null` value token.
AWS: recorded behavior only. A `dynamoDBv2` action submitted without `roleArn` is refused with HTTP 400 `InvalidRequestException` and message `1 validation error detected: Value null at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null`. Fixed text: `1 validation error detected: Value null at '`, `' failed to satisfy constraint: Member must not be null` — note that AWS renders the offending value (`null`) after `Value`, exactly as its validation framework does for any rejected value. The variable part is the member path, built from the request (`topicRulePayload.actions.<1-based action index>.member.dynamoDBv2.roleArn`). After the refusal no rule exists: GetTopicRule on the name answers `UnauthorizedException` with `Access to topic rule '<ruleName>' was denied`.
Emulator: the status, the error code, the member path and the constraint clause are all correct, but the value token is dropped — the message reads `1 validation error detected: Value at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null` (`Value at` instead of `Value null at`). Replay output: `AssertionError: a dynamoDBv2 action without roleArn was answered ('InvalidRequestException', "1 validation error detected: Value at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null")`.
Why: AWS's validation messages are a stable, parsed format — tooling, tests and support runbooks match `Value <value> at '<path>' failed to satisfy constraint: <clause>` and extract the rejected value from it. Dropping the value token breaks that parse for every null-member refusal and makes the emulator's message differ from AWS's for the same error class.
Fix: the request-validation message renderer used by the iot topic-rule handlers — emit the rejected value after `Value` (literally `null` for an absent member) when composing the `1 validation error detected: ...` sentence, keeping the already-correct member path and constraint clause.
Traces (failing check id): dynamodb__iot.topic-rule-dynamodbv2-action-without-role-arn-rejected.

Cause 4 of 4: the error-action failure record identifies the failed resource by ARN instead of by the table name the action named.
AWS: recorded behavior only. When a rule's `dynamoDBv2` action is denied by its role's policy, the rule's `errorAction` writes a failure record whose stored item carries `ruleName`, `topic`, `base64OriginalPayload` and a `failures` list of exactly one map, and that map's `failedAction` is `DynamoDBv2Action` while its `failedResource` is the TARGET TABLE NAME as the action configured it (`putItem.tableName`) — not an ARN. The denied write itself must leave the target table empty.
Emulator: `failedAction` is correct (`DynamoDBv2Action`), but `failedResource` carries the table's full ARN: `arn:<partition>:dynamodb:<region>:<account>:table/<table>`. Replay output: `AssertionError: the failure names action {'S': 'DynamoDBv2Action'} on {'S': 'arn:aws:dynamodb:us-west-2:000000000000:table/sim2real-xsvc-ioterr-5af063aea25a'}` (the region, account and table name in that line are this run's values; the requirement is that the field hold the configured table name, whatever it is).
Why: the failure record is the only machine-readable account of a dropped message. Consumers join `failedResource` against the rule's own `putItem.tableName` to decide what to replay or alert on; an ARN where a name belongs breaks that join silently, so dead-letter processing attributes the failure to no known target.
Fix: the IoT rule-action error-reporting path in the iot service crate — populate `failedResource` from the action's configured resource identifier (the `putItem.tableName` as submitted) rather than from the resolved table ARN.
Traces (failing check id): dynamodb__iot.dynamodbv2-put-item-denied-reaches-the-error-action-table.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 2500/2617 passed; 117 failures, 87 of them marked OWNED by an existing open issue. The service line reads `dynamodb__iot 4/9 (44%) 5 failed`; all five failures are listed under the `### dynamodb__iot` heading and carry no owner.

Cause 1 — the v1 dynamoDB action never delivers. Every control call answers 200; only the write is missing.
  check dynamodb__iot.topic-rule-dynamodb-action-writes-message-into-payload-field
    Rule: sql "SELECT * FROM 'sim2real/<rule>/+'", awsIotSqlVersion 2016-03-23, ruleDisabled false, actions [{"dynamoDB": {roleArn, tableName, hashKeyField "device", hashKeyValue "${topic(3)}", hashKeyType STRING, rangeKeyField "at", rangeKeyValue "${timestamp()}", rangeKeyType NUMBER, payloadField <column>}}].
    Publish a JSON message {"celsius": 21, "unit": "C"} to <root>/meter-json (3 attempts, polling the table between them).
    expected: an item keyed device="meter-json" with a numeric `at`, storing the message as a map under <payloadField>; and for a non-JSON message, its bytes under <payloadField>_raw
    actual: no item ever appears
    AssertionError: no item for device 'meter-json' reached 'sim2real-xsvc-ddb-payload-6db6c6de3772' after 3 publishes
  check dynamodb__iot.topic-rule-dynamodb-action-operation-template-deletes-the-keyed-item
    Rule: sql "SELECT celsius FROM '<topic>'", actions [{"dynamoDB": {roleArn, tableName, operation "${op}", hashKeyField "device", hashKeyValue "${device}", hashKeyType STRING, payloadField "state"}}].
    expected: a message with op=INSERT inserts the item keyed by its ${device}; a later op=DELETE removes exactly that key and leaves other keys' items in place
    actual: the INSERT never happens
    AssertionError: the INSERT of 'meter-kept' did not happen after 3 publishes to 'sim2real/sim2real_xsvc_ddb_op_34bb1ebe356d'

Cause 2 — unassumable role accepted at create.
  check dynamodb__iot.dynamodbv2-rule-with-role-iot-cannot-assume-rejected
    Positive control (role trusting iot.amazonaws.com) is accepted, listed by ListTopicRules and writes published messages — passes.
    request: CreateTopicRule with a dynamoDBv2 action whose roleArn is a twin role trusting ONLY lambda.amazonaws.com
    expected: 400 InvalidRequestException, message head "AWS IoT (iot.amazonaws.com) is unable to assume role (sts:AssumeRole) on resource: " + <role arn> + tail ".  If the role was just created or updated, please try again in a few seconds."; the rule absent from ListTopicRules
    actual:   200, empty body
    AssertionError: expected a refusal, the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}}}
    (The later legs — the refused rule not being listed, and the same rule being accepted after UpdateAssumeRolePolicy adds iot.amazonaws.com — were not reached.)

Cause 3 — missing-roleArn message.
  check dynamodb__iot.topic-rule-dynamodbv2-action-without-role-arn-rejected
    request: CreateTopicRule whose dynamoDBv2 action omits roleArn (sent through a client that does not pre-validate)
    expected: ("InvalidRequestException", "1 validation error detected: Value null at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null")
    actual:   ("InvalidRequestException", "1 validation error detected: Value at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null")
    AssertionError: a dynamoDBv2 action without roleArn was answered ('InvalidRequestException', "1 validation error detected: Value at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null")
    Status, code, member path and constraint clause all match; the literal token `null` after "Value" is missing. (The follow-on assertion — GetTopicRule answering ("UnauthorizedException", "Access to topic rule '<rule>' was denied") — was not reached.)

Cause 4 — error-action failure record.
  check dynamodb__iot.dynamodbv2-put-item-denied-reaches-the-error-action-table
    Rule: actions [{"dynamoDBv2": {roleArn, putItem: {tableName: <target>}}}], errorAction {"dynamoDBv2": {roleArn, putItem: {tableName: <errors>}}}; the role is granted PutItem on <errors> only, so the main action is denied.
    The error record is written and its ruleName, topic and base64OriginalPayload all match, and `failures` holds exactly one entry — those legs pass.
    expected: (failedAction, failedResource) == ({"S": "DynamoDBv2Action"}, {"S": <target table NAME>})
    actual:   ({"S": "DynamoDBv2Action"}, {"S": "arn:aws:dynamodb:us-west-2:000000000000:table/sim2real-xsvc-ioterr-5af063aea25a"})
    AssertionError: the failure names action {'S': 'DynamoDBv2Action'} on {'S': 'arn:aws:dynamodb:us-west-2:000000000000:table/sim2real-xsvc-ioterr-5af063aea25a'}
    (The later legs — the target table staying empty while denied, and the same payload landing once PutItem is granted — were not reached.)

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioral suite (simparity-behavioral-aws-v1). All five checks are under the `### dynamodb__iot` heading.

Cause 1 — the v1 dynamoDB action (checks dynamodb__iot.topic-rule-dynamodb-action-writes-message-into-payload-field, dynamodb__iot.topic-rule-dynamodb-action-operation-template-deletes-the-keyed-item):
1. CreateTable keyed device (S) + at (N) (and a second, keyed device (S) only, for the operation-template scenario); wait ACTIVE. Create a role trusting iot.amazonaws.com with dynamodb:PutItem/DeleteItem on the table(s).
2. CreateTopicRule with sql "SELECT * FROM 'sim2real/<rule>/+'", awsIotSqlVersion 2016-03-23, and ONE action: {"dynamoDB": {roleArn, tableName, hashKeyField "device", hashKeyValue "${topic(3)}", hashKeyType "STRING", rangeKeyField "at", rangeKeyValue "${timestamp()}", rangeKeyType "NUMBER", payloadField "<column>"}}.
3. Publish a JSON payload {"celsius": 21, "unit": "C"} to sim2real/<rule>/meter-json (qos 1). Poll the table with ConsistentRead and assert an item appears keyed device="meter-json" with a numeric `at` at/after the publish time, carrying the message as an attribute map under <column>. The emulator writes nothing.
4. Publish a NON-JSON payload to sim2real/<rule>/meter-raw and assert the item stores its bytes under "<column>_raw".
5. Second scenario: CreateTopicRule with sql "SELECT celsius FROM '<topic>'" and action {"dynamoDB": {roleArn, tableName, operation "${op}", hashKeyField "device", hashKeyValue "${device}", hashKeyType "STRING", payloadField "state"}}. Publish {op: "INSERT", device: "meter-kept", ...} and assert the item is inserted; publish the same with op "DELETE" for one device and assert ONLY that key is removed while other devices' items remain.
6. Regression guard: the dynamoDBv2 action paths that already deliver must keep delivering.

Cause 2 — unassumable role at create (check dynamodb__iot.dynamodbv2-rule-with-role-iot-cannot-assume-rejected):
7. Create role A trusting iot.amazonaws.com and role B trusting ONLY lambda.amazonaws.com, both granted PutItem on the table.
8. CreateTopicRule with a dynamoDBv2 action using role A — assert accepted, listed by ListTopicRules, and that a published message reaches the table (control).
9. CreateTopicRule (different rule name) with the identical action using role B. Assert 400 InvalidRequestException whose message starts "AWS IoT (iot.amazonaws.com) is unable to assume role (sts:AssumeRole) on resource: ", echoes role B's ARN, and ends ".  If the role was just created or updated, please try again in a few seconds." The emulator answers 200.
10. Assert ListTopicRules does NOT list the refused rule.
11. UpdateAssumeRolePolicy on role B to trust iot.amazonaws.com, re-create the same rule, assert it is accepted, that GetTopicRule reads back actions == [{"dynamoDBv2": {roleArn: <B>, putItem: {tableName: <table>}}}], and that a published message now reaches the table.

Cause 3 — missing-roleArn message (check dynamodb__iot.topic-rule-dynamodbv2-action-without-role-arn-rejected):
12. Using a client configured not to pre-validate the request, CreateTopicRule whose single dynamoDBv2 action has putItem.tableName set and NO roleArn.
13. Assert 400 InvalidRequestException with message EXACTLY "1 validation error detected: Value null at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null" — the `null` token after "Value" is part of AWS's format.
14. Assert GetTopicRule on that name answers ("UnauthorizedException", "Access to topic rule '<rule>' was denied"), i.e. the refused create persisted nothing.

Cause 4 — error-action failure record (check dynamodb__iot.dynamodbv2-put-item-denied-reaches-the-error-action-table):
15. Create two tables, <target> and <errors>, and a role trusting iot.amazonaws.com granted dynamodb:PutItem on <errors> ONLY.
16. CreateTopicRule with actions [{"dynamoDBv2": {roleArn, putItem: {tableName: <target>}}}] and errorAction {"dynamoDBv2": {roleArn, putItem: {tableName: <errors>}}}.
17. Publish a JSON message to the rule's topic. Poll <errors> for the record whose base64OriginalPayload is the published body; assert ruleName and topic match, `failures` holds exactly one map, and that map's failedAction == "DynamoDBv2Action" and failedResource == the TARGET TABLE NAME (not an ARN). The emulator stores the table ARN.
18. Assert <target> is still empty (ConsistentRead GetItem and Scan).
19. Grant PutItem on <target> as well, publish the same payload, and assert the item now lands in <target> exactly as published.

20. All four causes must pass before closing.
