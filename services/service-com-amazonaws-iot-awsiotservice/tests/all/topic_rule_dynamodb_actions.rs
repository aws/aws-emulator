// SPDX-License-Identifier: CC0-1.0

//! The DynamoDB actions of a topic rule — `Action$dynamoDB` and `Action$dynamoDBv2` — end to
//! end over the wire through the real `MultiServiceRouter`, with the IoT data plane, Amazon
//! DynamoDB and IAM mounted on the same engine, so what a rule did with a message is observed
//! where a client observes it: as the item that table's own `GetItem` serves.
//!
//! The rules asserted here:
//!
//! 1. a `dynamoDB` action writes ONE item per selected message, keyed by the action's
//!    `hashKeyField`/`hashKeyValue` and, where it names one, `rangeKeyField`/`rangeKeyValue`,
//!    each rendered from the published message and the topic and written as the DynamoDB type
//!    its `hashKeyType`/`rangeKeyType` declares; the message itself is carried under the
//!    action's `payloadField` — a JSON document as the map of its attributes, a payload that is
//!    no document as its bytes under that field's name suffixed `_raw`;
//! 2. the action's `operation`, rendered for each message like any other parameter, decides what
//!    is done to the item that key addresses — `INSERT`, `UPDATE` or `DELETE` — leaving items
//!    under every other key alone;
//! 3. a WRITE that stores a rule naming a role AWS IoT cannot assume is refused 400
//!    `InvalidRequestException` naming that role, persists nothing, and is accepted once the
//!    role's trust policy admits this service — whichever action of the rule named it;
//! 4. an action member the request leaves out is refused with AWS's validation envelope, whose
//!    clause states the `null` the framework read for it at the member path the request built;
//! 5. the rule-failure report an `errorAction` is handed names the failed resource as the ACTION
//!    configured it — the table NAME its `putItem` carries, not an ARN — and the denied write
//!    leaves the target table empty until the role grants it.
//!
//! Nothing of any of it is reported to the publisher, which is answered 200 whatever the rules
//! did, so every assertion below is made on a table. Each wait is on a CONDITION (the item is
//! there, the item is gone, the table is `ACTIVE`) under a generous deadline, never on a span.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::rules_engine::dynamodb_action::{
    FAILED_ACTION as DYNAMODB_V2_FAILED_ACTION, PUT_ITEM_ACTION,
};
use service_com_amazonaws_iot_awsiotservice::state::rules_engine::dynamodb_v1_action::{
    Operation, DEFAULT_PAYLOAD_FIELD, RAW_PAYLOAD_SUFFIX,
};
use service_com_amazonaws_iot_awsiotservice::state::SERVICE_PRINCIPAL;
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::topic_rule_kinesis_action::{encode_component, form_encode, xml_text};

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// IAM's awsQuery API version.
const IAM_API_VERSION: &str = "2010-05-08";

/// The SQL version every rule of this suite is written against.
const SQL_VERSION: &str = "2016-03-23";

/// A service principal that is NOT the one the rules engine acts as, for a role AWS IoT
/// cannot assume.
const ANOTHER_PRINCIPAL: &str = "lambda.amazonaws.com";

/// The key attributes of the tables these rules write: the device the item is about, and the
/// instant a keyed-and-ranged table orders its items by.
const DEVICE_KEY: &str = "device";
const AT_KEY: &str = "at";

/// The attribute the error-action table is keyed by: the rule a failure report is about.
const RULE_NAME_KEY: &str = "ruleName";

/// `InvalidRequestException` as this service names it in `x-amzn-errortype`: the shape name
/// qualified with AWS IoT's API doc namespace.
const INVALID_REQUEST: &str = "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// `UnauthorizedException` as the handler answers it in `x-amzn-errortype`, which is how every
/// read of a rule this account does not hold is refused.
const UNAUTHORIZED: &str = "UnauthorizedException";

/// How long one observation of a write is given, and how long between two looks. Generous
/// beside the work being waited for — each write is made in process while the publish is being
/// served — so a loaded host cannot fail a row.
const DEADLINE: Duration = Duration::from_secs(60);
/// See [`DEADLINE`].
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The emulator: the IoT control plane, the IoT data plane, Amazon DynamoDB and IAM on ONE
/// engine — the shape `core/router/src/lib.rs` mounts them in.
struct Emulator {
    router: MultiServiceRouter,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the front door's concern, not this suite's: the credential
    // scope is what routes a request here.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iotdataplane_iotmoonrakerservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    Emulator { router }
}

/// One answer, reduced to what a client branches on.
struct Answer {
    status: u16,
    error_code: Option<String>,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The `message` an error body carries.
    fn message(&self) -> String {
        self.json()
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

impl Emulator {
    /// One in-process API call through the whole router.
    async fn send(
        &self,
        method: &str,
        uri: &str,
        signing_name: &str,
        content_type: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> Answer {
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", content_type);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = self
            .router
            .dispatch(
                request
                    .body(bytes::Bytes::from(body))
                    .expect("the test request is well formed"),
            )
            .await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        Answer {
            status,
            error_code,
            body: response.into_body().to_vec(),
        }
    }

    /// `CreateTopicRule`: the restJson1 `POST /rules/{ruleName}`, whose body IS the
    /// `topicRulePayload`. Answered as it stands, since several cases below are about a refusal.
    async fn create_rule_answer(&self, rule_name: &str, payload: &Value) -> Answer {
        self.send(
            "POST",
            &format!("/rules/{rule_name}"),
            "iot",
            "application/json",
            &[],
            serde_json::to_vec(payload).expect("the payload serializes"),
        )
        .await
    }

    /// The same create, which must be accepted.
    async fn create_rule(&self, case: &str, rule_name: &str, payload: &Value) {
        let answer = self.create_rule_answer(rule_name, payload).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: CreateTopicRule({rule_name}) answered {} with {}",
            answer.status,
            answer.text()
        );
    }

    /// `ReplaceTopicRule` (`PATCH /rules/{ruleName}`), answered as it stands.
    async fn replace_rule_answer(&self, rule_name: &str, payload: &Value) -> Answer {
        self.send(
            "PATCH",
            &format!("/rules/{rule_name}"),
            "iot",
            "application/json",
            &[],
            serde_json::to_vec(payload).expect("the payload serializes"),
        )
        .await
    }

    /// `GetTopicRule` (`GET /rules/{ruleName}`), answered as it stands.
    async fn get_rule(&self, rule_name: &str) -> Answer {
        self.send(
            "GET",
            &format!("/rules/{rule_name}"),
            "iot",
            "application/json",
            &[],
            Vec::new(),
        )
        .await
    }

    /// Every rule name `ListTopicRules` (`GET /rules`) reports.
    async fn rule_names(&self, case: &str) -> Vec<String> {
        let answer = self
            .send(
                "GET",
                "/rules",
                "iot",
                "application/json",
                &[],
                Vec::new(),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: ListTopicRules answered {} with {}",
            answer.status,
            answer.text()
        );
        answer.json()["rules"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|rule| rule["ruleName"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// `Publish` of the IoT data plane (`POST /topics/{topic}` at QoS 1), the call the rules
    /// engine runs on. An accepted publish is a 200 whatever the rules did with it.
    async fn publish(&self, case: &str, topic: &str, payload: &[u8]) {
        let answer = self
            .send(
                "POST",
                &format!("/topics/{}?qos=1", encode_component(topic)),
                "iotdata",
                "application/octet-stream",
                &[],
                payload.to_vec(),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: Publish({topic}) answered {} with {}",
            answer.status,
            answer.text()
        );
    }

    /// One DynamoDB call (`awsJson1_0`) that must be served, answered with its document.
    async fn dynamodb(&self, case: &str, operation: &str, body: &Value) -> Value {
        let answer = self
            .send(
                "POST",
                "/",
                "dynamodb",
                "application/x-amz-json-1.0",
                &[("x-amz-target", &format!("DynamoDB_20120810.{operation}"))],
                serde_json::to_vec(body).expect("the request serializes"),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: DynamoDB {operation} answered {} with {}",
            answer.status,
            answer.text()
        );
        answer.json()
    }

    /// One IAM call over the `awsQuery` protocol that must be served, answered with its XML.
    async fn iam(&self, case: &str, action: &str, params: &[(&str, &str)]) -> String {
        let mut body = format!("Action={action}&Version={IAM_API_VERSION}");
        for (name, value) in params {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let answer = self
            .send(
                "POST",
                "/",
                "iam",
                "application/x-www-form-urlencoded",
                &[],
                body.into_bytes(),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: IAM {action} answered {} with {}",
            answer.status,
            answer.text()
        );
        answer.text()
    }

    /// The item `key` addresses in `table`, read with `ConsistentRead` so what is asserted is
    /// what the store holds rather than a stale read.
    async fn item(&self, case: &str, table: &str, key: &Value) -> Option<Value> {
        let read = self
            .dynamodb(
                case,
                "GetItem",
                &json!({ "TableName": table, "Key": key, "ConsistentRead": true }),
            )
            .await;
        read.get("Item").cloned()
    }

    /// The item `key` addresses once it is there, or `None` once [`DEADLINE`] passes without
    /// it: the write is made while the publish is being served, so this is what a client
    /// polling the downstream service does.
    async fn polled_item(&self, case: &str, table: &str, key: &Value) -> Option<Value> {
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(item) = self.item(case, table, key).await {
                return Some(item);
            }
            if Instant::now() >= deadline {
                return None;
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// Whether the item `key` addresses is gone, waited for the same way.
    async fn polled_absence(&self, case: &str, table: &str, key: &Value) -> bool {
        let deadline = Instant::now() + DEADLINE;
        loop {
            if self.item(case, table, key).await.is_none() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// The items `Query` serves for the device `device` of a table whose key carries a RANGE
    /// attribute as well, read consistently: the range value is the clock reading the action
    /// rendered, so an item of such a table is addressed by its partition alone.
    async fn items_of_device(&self, case: &str, table: &str, device: &str) -> Vec<Value> {
        let queried = self
            .dynamodb(
                case,
                "Query",
                &json!({
                    "TableName": table,
                    "KeyConditionExpression": "#device = :device",
                    "ExpressionAttributeNames": { "#device": DEVICE_KEY },
                    "ExpressionAttributeValues": { ":device": { "S": device } },
                    "ConsistentRead": true,
                }),
            )
            .await;
        queried["Items"].as_array().cloned().unwrap_or_default()
    }

    /// The one item the device `device` keys once it is there, or `None` once [`DEADLINE`]
    /// passes without it.
    async fn polled_item_of_device(
        &self,
        case: &str,
        table: &str,
        device: &str,
    ) -> Option<Value> {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let items = self.items_of_device(case, table, device).await;
            if let Some(item) = items.first() {
                return Some(item.clone());
            }
            if Instant::now() >= deadline {
                return None;
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// The item `key` addresses once it satisfies `holds`, or `None` once [`DEADLINE`] passes
    /// without it.
    async fn polled_until<F>(&self, case: &str, table: &str, key: &Value, holds: F) -> Option<Value>
    where
        F: Fn(&Value) -> bool,
    {
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(item) = self.item(case, table, key).await {
                if holds(&item) {
                    return Some(item);
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
}

/// A trust policy admitting one service principal, written as a client sends it.
fn trust_policy(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// An identity policy allowing `actions` on `resource`.
fn identity_policy(actions: &[&str], resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resource }],
    })
    .to_string()
}

/// A role trusting `principal`, answered with the ARN IAM persisted.
async fn given_role(emulator: &Emulator, case: &str, name: &str, principal: &str) -> String {
    let trust = trust_policy(principal);
    let created = emulator
        .iam(
            case,
            "CreateRole",
            &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
        )
        .await;
    xml_text(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole reported no Arn: {created}"))
}

/// Put the inline policy allowing `actions` on `resource` on the role `name` — the call a
/// client repairs a role with after a rule's action was refused.
async fn given_inline_policy(
    emulator: &Emulator,
    case: &str,
    name: &str,
    actions: &[&str],
    resource: &str,
) {
    let document = identity_policy(actions, resource);
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "rule-action"),
                ("PolicyDocument", &document),
            ],
        )
        .await;
}

/// A table of `name` whose key schema is `key`, as `CreateTable` takes it. The table is
/// `CREATING` when this answers; [`active_table_arn`] is the wait for the status DynamoDB
/// serves items on.
async fn given_table(emulator: &Emulator, case: &str, name: &str, key: &[(&str, &str)]) {
    let schema: Vec<Value> = key
        .iter()
        .enumerate()
        .map(|(index, (attribute, _))| {
            json!({
                "AttributeName": attribute,
                "KeyType": if index == 0 { "HASH" } else { "RANGE" },
            })
        })
        .collect();
    let definitions: Vec<Value> = key
        .iter()
        .map(|(attribute, kind)| json!({ "AttributeName": attribute, "AttributeType": kind }))
        .collect();
    emulator
        .dynamodb(
            case,
            "CreateTable",
            &json!({
                "TableName": name,
                "KeySchema": schema,
                "AttributeDefinitions": definitions,
                "BillingMode": "PAY_PER_REQUEST",
            }),
        )
        .await;
}

/// The ARN of the table `name` once DynamoDB reports it `ACTIVE` — the status it serves items
/// on — which is the value a role's grant names the table by.
async fn active_table_arn(emulator: &Emulator, case: &str, name: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = emulator
            .dynamodb(case, "DescribeTable", &json!({ "TableName": name }))
            .await;
        if described["Table"]["TableStatus"] == json!("ACTIVE") {
            return described["Table"]["TableArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: DescribeTable({name}) reported no ARN"))
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the table {name} never became ACTIVE: {described}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The key of one item of a table keyed by a device alone.
fn device_key(device: &str) -> Value {
    json!({ DEVICE_KEY: { "S": device } })
}

/// One row of the payload table: the rule that writes the item, the topic published to, the
/// payload published, and the attribute the item must then carry the message in.
struct PayloadRow {
    case: &'static str,
    /// The topic this row publishes to, which one of the rules below covers.
    topic: &'static str,
    /// The device the item is keyed by.
    device: &'static str,
    /// The payload published.
    payload: &'static str,
    /// The attribute the message must be carried in, and what it must hold.
    attribute: String,
    value: Value,
}

/// RULE 1: a `dynamoDB` action writes one item per selected message, keyed by the values its
/// hash and range templates render with the types it declares, carrying the message under its
/// payload field — as a map for a JSON document and as raw bytes for anything else.
#[tokio::test]
async fn the_v1_action_writes_the_item_its_templates_key_and_its_payload_field_carries() {
    let case = "the v1 dynamoDB action";
    let emulator = emulator();
    let table = "V1KeyedItems";
    given_table(
        &emulator,
        case,
        table,
        &[(DEVICE_KEY, "S"), (AT_KEY, "N")],
    )
    .await;
    let table_arn = active_table_arn(&emulator, case, table).await;
    let role = given_role(&emulator, case, "v1_item_writer", SERVICE_PRINCIPAL).await;
    given_inline_policy(&emulator, case, "v1_item_writer", &[PUT_ITEM_ACTION], &table_arn).await;

    // Two rules over the same table, differing in the parameters the rule generalises over:
    // the first names a payload field and declares both key types, the second names neither
    // and keys its items from a FIELD of the message instead of from the topic.
    emulator
        .create_rule(
            case,
            "v1_custom",
            &json!({
                "sql": "SELECT * FROM 'v1/custom/+'",
                "awsIotSqlVersion": SQL_VERSION,
                "ruleDisabled": false,
                "actions": [{ "dynamoDB": {
                    "roleArn": role,
                    "tableName": table,
                    "hashKeyField": DEVICE_KEY,
                    "hashKeyValue": "${topic(3)}",
                    "hashKeyType": "STRING",
                    "rangeKeyField": AT_KEY,
                    "rangeKeyValue": "${timestamp()}",
                    "rangeKeyType": "NUMBER",
                    "payloadField": "reading",
                }}],
            }),
        )
        .await;
    emulator
        .create_rule(
            case,
            "v1_plain",
            &json!({
                "sql": "SELECT * FROM 'v1/plain'",
                "awsIotSqlVersion": SQL_VERSION,
                "actions": [{ "dynamoDB": {
                    "roleArn": role,
                    "tableName": table,
                    "hashKeyField": DEVICE_KEY,
                    "hashKeyValue": "${device}",
                    "rangeKeyField": AT_KEY,
                    "rangeKeyValue": "${timestamp()}",
                    "rangeKeyType": "NUMBER",
                }}],
            }),
        )
        .await;

    let raw_payload = "21;C";
    let rows = vec![
        PayloadRow {
            case: "a JSON document under the field the action names",
            topic: "v1/custom/meter-json",
            device: "meter-json",
            payload: r#"{"celsius":21,"unit":"C"}"#,
            attribute: "reading".to_string(),
            value: json!({ "M": { "celsius": { "N": "21" }, "unit": { "S": "C" } } }),
        },
        PayloadRow {
            case: "a payload that is no JSON document at all",
            topic: "v1/custom/meter-raw",
            device: "meter-raw",
            payload: raw_payload,
            attribute: format!("reading{RAW_PAYLOAD_SUFFIX}"),
            value: json!({ "B": aws_smithy_types::base64::encode(raw_payload) }),
        },
        PayloadRow {
            case: "an action naming no payload field, keyed from a field of the message",
            topic: "v1/plain",
            device: "meter-field",
            payload: r#"{"device":"meter-field","celsius":7}"#,
            attribute: DEFAULT_PAYLOAD_FIELD.to_string(),
            value: json!({ "M": {
                "device": { "S": "meter-field" },
                "celsius": { "N": "7" },
            }}),
        },
    ];

    // The clock reading `${timestamp()}` renders is the engine's own, so what is asserted of
    // the range key is its FORM — milliseconds since the epoch, past the start of this
    // millennium — and never a literal from any one run.
    let published_after = 946_684_800_000_i64;
    for row in rows {
        emulator
            .publish(row.case, row.topic, row.payload.as_bytes())
            .await;
        let found = emulator
            .polled_item_of_device(row.case, table, row.device)
            .await;
        let item = found.unwrap_or_else(|| {
            panic!(
                "case {:?}: no item for device {:?} reached {table}",
                row.case, row.device
            )
        });
        assert_eq!(
            item[DEVICE_KEY],
            json!({ "S": row.device }),
            "case {:?}: expected the hash key the template rendered, got {item}",
            row.case
        );
        let at = item[AT_KEY]["N"]
            .as_str()
            .unwrap_or_default()
            .parse::<i64>()
            .unwrap_or_default();
        assert!(
            at > published_after,
            "case {:?}: expected a millisecond clock reading as the NUMBER range key, got \
             {item}",
            row.case
        );
        assert_eq!(
            item[&row.attribute], row.value,
            "case {:?}: expected the message under {:?}, got {item}",
            row.case, row.attribute
        );
    }
}

/// One row of the operation table: what is published, and what the keyed item must then be.
struct OperationRow {
    case: &'static str,
    /// The message published, whose `op` member the action's `operation` template renders.
    payload: Value,
    /// The device the item is keyed by.
    device: &'static str,
    /// What the item must hold under the payload field afterwards, or `None` for a key the
    /// table must hold no item for.
    state: Option<Value>,
}

/// RULE 2: the `operation` a `dynamoDB` action renders decides what is done to the item its key
/// addresses — insert, update or delete — and leaves items under other keys alone.
#[tokio::test]
async fn the_rendered_operation_decides_what_happens_to_the_keyed_item() {
    let case = "the operation template";
    let emulator = emulator();
    let table = "V1OperationItems";
    given_table(&emulator, case, table, &[(DEVICE_KEY, "S")]).await;
    let table_arn = active_table_arn(&emulator, case, table).await;
    let role = given_role(&emulator, case, "v1_operation_writer", SERVICE_PRINCIPAL).await;
    // Every call the three operations make, since the rule's own message decides which one is
    // performed for it.
    given_inline_policy(
        &emulator,
        case,
        "v1_operation_writer",
        &[
            Operation::Insert.iam_action(),
            Operation::Update.iam_action(),
            Operation::Delete.iam_action(),
        ],
        &table_arn,
    )
    .await;
    let topic = "v1/operation";
    emulator
        .create_rule(
            case,
            "v1_operation",
            &json!({
                "sql": format!("SELECT celsius FROM '{topic}'"),
                "awsIotSqlVersion": SQL_VERSION,
                "actions": [{ "dynamoDB": {
                    "roleArn": role,
                    "tableName": table,
                    "operation": "${op}",
                    "hashKeyField": DEVICE_KEY,
                    "hashKeyValue": "${device}",
                    "hashKeyType": "STRING",
                    "payloadField": "state",
                }}],
            }),
        )
        .await;

    // The rows are taken IN ORDER against one table: each one's effect is what the next is
    // judged against, which is what makes the delete's scope observable at all.
    let rows = vec![
        OperationRow {
            case: "an INSERT of the item that stays",
            payload: json!({ "op": "INSERT", "device": "meter-kept", "celsius": 1 }),
            device: "meter-kept",
            state: Some(json!({ "M": { "celsius": { "N": "1" } } })),
        },
        OperationRow {
            case: "an INSERT of the item that is then deleted",
            payload: json!({ "op": "INSERT", "device": "meter-gone", "celsius": 2 }),
            device: "meter-gone",
            state: Some(json!({ "M": { "celsius": { "N": "2" } } })),
        },
        OperationRow {
            case: "an UPDATE of the item that stays",
            payload: json!({ "op": "UPDATE", "device": "meter-kept", "celsius": 9 }),
            device: "meter-kept",
            state: Some(json!({ "M": { "celsius": { "N": "9" } } })),
        },
        OperationRow {
            case: "a DELETE of exactly the key it names",
            payload: json!({ "op": "DELETE", "device": "meter-gone", "celsius": 2 }),
            device: "meter-gone",
            state: None,
        },
    ];
    for row in rows {
        let key = device_key(row.device);
        emulator
            .publish(
                row.case,
                topic,
                row.payload.to_string().as_bytes(),
            )
            .await;
        match &row.state {
            Some(state) => {
                let found = emulator
                    .polled_until(row.case, table, &key, |item| item["state"] == *state)
                    .await;
                let item = found.unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the item keyed {:?} never carried {state}",
                        row.case, row.device
                    )
                });
                assert_eq!(
                    item["state"], *state,
                    "case {:?}: expected the selected message under the payload field, got \
                     {item}",
                    row.case
                );
            }
            None => assert!(
                emulator.polled_absence(row.case, table, &key).await,
                "case {:?}: the item keyed {:?} was not removed",
                row.case,
                row.device
            ),
        }
    }
    // The delete removed exactly the key it named: the other device's item is still there.
    let kept = emulator
        .item(case, table, &device_key("meter-kept"))
        .await;
    assert!(
        kept.is_some(),
        "case {case:?}: a DELETE of one key must leave every other key's item in place, got \
         {kept:?}"
    );

    // An operation the model does not admit performs nothing at all. The case publishes one
    // and then a SENTINEL insert whose own item is waited for, so a table without the item is
    // an assertion rather than a race.
    let unknown = "an operation the model does not admit";
    emulator
        .publish(
            unknown,
            topic,
            json!({ "op": "REMOVE", "device": "meter-unknown", "celsius": 5 })
                .to_string()
                .as_bytes(),
        )
        .await;
    emulator
        .publish(
            unknown,
            topic,
            json!({ "op": "INSERT", "device": "meter-sentinel", "celsius": 6 })
                .to_string()
                .as_bytes(),
        )
        .await;
    let sentinel = emulator
        .polled_item(unknown, table, &device_key("meter-sentinel"))
        .await;
    assert!(
        sentinel.is_some(),
        "case {unknown:?}: the sentinel insert never landed, so what the table holds says \
         nothing about this case"
    );
    let nothing = emulator
        .item(unknown, table, &device_key("meter-unknown"))
        .await;
    assert!(
        nothing.is_none(),
        "case {unknown:?}: expected no item for an operation the model does not admit, got \
         {nothing:?}"
    );
}

/// One row of the assumability table: the action a rule carries, named for the case.
struct RoleRow {
    case: &'static str,
    /// The rule name the row stores its rule under.
    rule: &'static str,
    /// The payload, built from the role ARN the row's action names.
    payload: fn(&str) -> Value,
}

/// The payload a row of [`RoleRow`] stores, one per action member that names a role.
fn dynamodb_v1_payload(role_arn: &str) -> Value {
    json!({
        "sql": "SELECT * FROM 'trust/v1'",
        "actions": [{ "dynamoDB": {
            "roleArn": role_arn,
            "tableName": "TrustTable",
            "hashKeyField": DEVICE_KEY,
            "hashKeyValue": "${topic(2)}",
        }}],
    })
}

fn dynamodb_v2_payload(role_arn: &str) -> Value {
    json!({
        "sql": "SELECT * FROM 'trust/v2'",
        "actions": [{ "dynamoDBv2": {
            "roleArn": role_arn,
            "putItem": { "tableName": "TrustTable" },
        }}],
    })
}

fn kinesis_payload(role_arn: &str) -> Value {
    json!({
        "sql": "SELECT * FROM 'trust/kinesis'",
        "actions": [{ "kinesis": { "roleArn": role_arn, "streamName": "trust-stream" }}],
    })
}

fn republish_payload(role_arn: &str) -> Value {
    json!({
        "sql": "SELECT * FROM 'trust/republish'",
        "actions": [{ "republish": { "roleArn": role_arn, "topic": "trust/elsewhere" }}],
    })
}

fn error_action_payload(role_arn: &str) -> Value {
    json!({
        "sql": "SELECT * FROM 'trust/error'",
        "actions": [{ "lambda": {
            "functionArn": "arn:aws:lambda:us-east-1:000000000000:function:trust",
        }}],
        "errorAction": { "sqs": {
            "roleArn": role_arn,
            "queueUrl": "https://sqs.us-east-1.amazonaws.com/000000000000/trust",
        }},
    })
}

/// RULE 3: a write that would store a rule naming a role AWS IoT cannot assume is refused 400
/// `InvalidRequestException` naming that role and persists nothing, whichever of the rule's
/// actions named it — and the very same rule is accepted once the role's trust policy admits
/// this service.
#[tokio::test]
async fn a_rule_naming_a_role_this_service_cannot_assume_is_refused() {
    let case = "an unassumable role";
    let emulator = emulator();
    // The twin roles: one AWS IoT may act as, and one trusting only another service.
    let trusted = given_role(&emulator, case, "rule_trusted", SERVICE_PRINCIPAL).await;
    let untrusted = given_role(&emulator, case, "rule_untrusted", ANOTHER_PRINCIPAL).await;
    // A value this account holds no role under is evidence of nothing — it may belong to
    // another account — so a rule naming one is stored.
    let foreign = "arn:aws:iam::210987654321:role/elsewhere";

    // The rows differ along WHICH member of the rule names the role: both DynamoDB actions,
    // two other action members that carry one, and the rule's own `errorAction`.
    let rows = vec![
        RoleRow {
            case: "a dynamoDB action",
            rule: "trust_v1",
            payload: dynamodb_v1_payload,
        },
        RoleRow {
            case: "a dynamoDBv2 action",
            rule: "trust_v2",
            payload: dynamodb_v2_payload,
        },
        RoleRow {
            case: "a kinesis action",
            rule: "trust_kinesis",
            payload: kinesis_payload,
        },
        RoleRow {
            case: "a republish action",
            rule: "trust_republish",
            payload: republish_payload,
        },
        RoleRow {
            case: "the rule's errorAction",
            rule: "trust_error",
            payload: error_action_payload,
        },
    ];
    let expected = format!(
        "AWS IoT ({SERVICE_PRINCIPAL}) is unable to assume role (sts:AssumeRole) on resource: \
         {untrusted}.  If the role was just created or updated, please try again in a few \
         seconds."
    );
    for row in &rows {
        let refused = emulator
            .create_rule_answer(row.rule, &(row.payload)(&untrusted))
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref(), refused.message()),
            (400, Some(INVALID_REQUEST), expected.clone()),
            "case {:?}: expected the create to be refused naming the role, got {} {:?} with {}",
            row.case,
            refused.status,
            refused.error_code,
            refused.text()
        );
        // Nothing was persisted: the rule is neither listed nor readable.
        let listed = emulator.rule_names(row.case).await;
        assert!(
            !listed.contains(&row.rule.to_string()),
            "case {:?}: the refused rule must not be listed, got {listed:?}",
            row.case
        );
        // A role naming the trusted twin, and one this account holds no role for, are both
        // stored — so the refusal is about the trust document and not about naming a role.
        for (label, role) in [("the trusted twin", trusted.as_str()), ("a foreign role", foreign)] {
            let rule = format!("{}_{}", row.rule, if label == "the trusted twin" { "ok" } else { "foreign" });
            emulator
                .create_rule(row.case, &rule, &(row.payload)(role))
                .await;
            let listed = emulator.rule_names(row.case).await;
            assert!(
                listed.contains(&rule),
                "case {:?} with {label}: expected the rule to be stored, got {listed:?}",
                row.case
            );
        }
    }

    // The trust document is what decides it, so the SAME payload is accepted once
    // `UpdateAssumeRolePolicy` adds this service to the twin role's trust policy — and a
    // replace is held to the same gate as a create.
    let row = &rows[1];
    let replaced = emulator
        .replace_rule_answer(&format!("{}_ok", row.rule), &(row.payload)(&untrusted))
        .await;
    assert_eq!(
        (replaced.status, replaced.message()),
        (400, expected.clone()),
        "case {case:?}: ReplaceTopicRule is held to the same gate, got {} with {}",
        replaced.status,
        replaced.text()
    );
    let trust = trust_policy(SERVICE_PRINCIPAL);
    emulator
        .iam(
            case,
            "UpdateAssumeRolePolicy",
            &[
                ("RoleName", "rule_untrusted"),
                ("PolicyDocument", &trust),
            ],
        )
        .await;
    emulator
        .create_rule(case, row.rule, &(row.payload)(&untrusted))
        .await;
    let read = emulator.get_rule(row.rule).await;
    assert_eq!(
        read.json()["rule"]["actions"],
        (row.payload)(&untrusted)["actions"],
        "case {case:?}: expected the accepted rule to read back with the action as written, \
         got {}",
        read.text()
    );
}

/// RULE 4: a member of a rule's action the request leaves out is refused with AWS's validation
/// envelope, whose clause states the `null` the framework read for it at the member path the
/// request built — and nothing is persisted.
#[tokio::test]
async fn a_member_the_request_leaves_out_is_refused_stating_null_at_its_path() {
    let case = "an absent member";
    let emulator = emulator();
    let role = given_role(&emulator, case, "absent_member_role", SERVICE_PRINCIPAL).await;
    let complete = json!({ "dynamoDBv2": {
        "roleArn": role,
        "putItem": { "tableName": "AbsentMemberTable" },
    }});

    // The rows differ along WHICH member is absent and WHERE in the request it sits: a member
    // of the first action, of the second action (so the index is the request's own), of a
    // nested structure, and of the payload itself.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "the roleArn of the first action",
            "topicRulePayload.actions.1.member.dynamoDBv2.roleArn",
            json!({
                "sql": "SELECT * FROM 'absent/one'",
                "actions": [{ "dynamoDBv2": { "putItem": { "tableName": "AbsentMemberTable" } }}],
            }),
        ),
        (
            "the roleArn of the second action",
            "topicRulePayload.actions.2.member.dynamoDBv2.roleArn",
            json!({
                "sql": "SELECT * FROM 'absent/two'",
                "actions": [
                    complete.clone(),
                    json!({ "dynamoDBv2": { "putItem": { "tableName": "AbsentMemberTable" } }}),
                ],
            }),
        ),
        (
            "the table name inside the action's putItem",
            "topicRulePayload.actions.1.member.dynamoDBv2.putItem.tableName",
            json!({
                "sql": "SELECT * FROM 'absent/table'",
                "actions": [{ "dynamoDBv2": { "roleArn": role, "putItem": {} }}],
            }),
        ),
        (
            "a member of the payload itself",
            "topicRulePayload.sql",
            json!({ "actions": [complete.clone()] }),
        ),
    ];
    for (index, (label, path, payload)) in rows.iter().enumerate() {
        let rule = format!("absent_member_{index}");
        let refused = emulator.create_rule_answer(&rule, payload).await;
        let expected = format!(
            "1 validation error detected: Value null at '{path}' failed to satisfy constraint: \
             Member must not be null"
        );
        assert_eq!(
            (refused.status, refused.error_code.as_deref(), refused.message()),
            (400, Some(INVALID_REQUEST), expected.clone()),
            "case {label:?}: expected {expected:?}, got {} {:?} with {}",
            refused.status,
            refused.error_code,
            refused.text()
        );
        // The refused create persisted nothing, which every read of such a rule reports as
        // this family's access refusal.
        let read = emulator.get_rule(&rule).await;
        assert_eq!(
            (read.status, read.error_code.as_deref()),
            (401, Some(UNAUTHORIZED)),
            "case {label:?}: expected the refused create to persist nothing, got {} {:?} with {}",
            read.status,
            read.error_code,
            read.text()
        );
    }
}

/// RULE 5: the rule-failure report an `errorAction` is handed names the failed resource as the
/// ACTION configured it — the table name its `putItem` carries — and the denied write leaves
/// the target table empty until the role grants it.
#[tokio::test]
async fn a_denied_write_is_reported_against_the_table_the_action_named() {
    let case = "a denied dynamoDBv2 write";
    let emulator = emulator();
    let target = "ErrorActionTarget";
    let errors = "ErrorActionFailures";
    given_table(&emulator, case, target, &[(DEVICE_KEY, "S")]).await;
    given_table(&emulator, case, errors, &[(RULE_NAME_KEY, "S")]).await;
    // Both tables must be ACTIVE before a rule writes to either; the target's ARN is not
    // needed, since the role is granted the write on the ERROR table alone to begin with.
    active_table_arn(&emulator, case, target).await;
    let errors_arn = active_table_arn(&emulator, case, errors).await;
    let role_name = "error_action_role";
    let role = given_role(&emulator, case, role_name, SERVICE_PRINCIPAL).await;
    // The write on the ERROR table alone, so the rule's own action is the one denied.
    given_inline_policy(&emulator, case, role_name, &[PUT_ITEM_ACTION], &errors_arn).await;
    let rule = "error_action_rule";
    let topic = "errors/one";
    emulator
        .create_rule(
            case,
            rule,
            &json!({
                "sql": format!("SELECT * FROM '{topic}'"),
                "awsIotSqlVersion": SQL_VERSION,
                "actions": [{ "dynamoDBv2": {
                    "roleArn": role,
                    "putItem": { "tableName": target },
                }}],
                "errorAction": { "dynamoDBv2": {
                    "roleArn": role,
                    "putItem": { "tableName": errors },
                }},
            }),
        )
        .await;

    let message = json!({ "device": "d-1", "celsius": 3 }).to_string();
    emulator.publish(case, topic, message.as_bytes()).await;
    let reported = emulator
        .polled_item(case, errors, &json!({ RULE_NAME_KEY: { "S": rule } }))
        .await;
    let report = reported.unwrap_or_else(|| {
        panic!("case {case:?}: the rule's errorAction wrote no failure record to {errors}")
    });
    assert_eq!(
        report["topic"],
        json!({ "S": topic }),
        "case {case:?}: expected the report to name the topic, got {report}"
    );
    assert_eq!(
        report["base64OriginalPayload"],
        json!({ "S": aws_smithy_types::base64::encode(message.as_str()) }),
        "case {case:?}: expected the report to carry the published payload, got {report}"
    );
    let failures = report["failures"]["L"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        failures.len(),
        1,
        "case {case:?}: expected exactly the one refused action to be reported, got {report}"
    );
    let failure = failures.first().cloned().unwrap_or(Value::Null);
    assert_eq!(
        (
            failure["M"]["failedAction"].clone(),
            failure["M"]["failedResource"].clone(),
        ),
        (
            json!({ "S": DYNAMODB_V2_FAILED_ACTION }),
            json!({ "S": target }),
        ),
        "case {case:?}: expected the failure to name the action's shape and the table the \
         action configured, got {report}"
    );
    // Nothing reached the target table while the write was denied.
    let denied = emulator.item(case, target, &device_key("d-1")).await;
    assert!(
        denied.is_none(),
        "case {case:?}: a denied write must leave the target table empty, got {denied:?}"
    );

    // Once the role grants the write on the target as well, the same payload lands there: the
    // policy of that name is replaced by one covering both tables.
    given_inline_policy(&emulator, case, role_name, &[PUT_ITEM_ACTION], "*").await;
    emulator.publish(case, topic, message.as_bytes()).await;
    let landed = emulator
        .polled_item(case, target, &device_key("d-1"))
        .await;
    let item = landed.unwrap_or_else(|| {
        panic!("case {case:?}: the granted write never reached {target}")
    });
    assert_eq!(
        item["celsius"],
        json!({ "N": "3" }),
        "case {case:?}: expected the message's own attributes as columns, got {item}"
    );
}
