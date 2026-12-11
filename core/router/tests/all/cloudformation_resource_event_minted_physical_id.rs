// SPDX-License-Identifier: CC0-1.0

//! The PHYSICAL RESOURCE ID a CloudFormation "Resource Status Change" event carries, observed
//! where a client observes it: on the Amazon SQS queue a rule on the account's default
//! EventBridge bus delivers to, and then in the service that OWNS the resource.
//!
//! The rule pinned here: **every status change CloudFormation records on a stack's resource is
//! published onto the account's default event bus as `source` `aws.cloudformation` /
//! `detail-type` "CloudFormation Resource Status Change", naming the stack in the envelope's
//! `resources` and in `detail.stack-id`, and the `detail.physical-resource-id` of a completed
//! create is the identifier the create really MINTED in the service that owns the resource —
//! so a client driven only by the bus can address the resource with it and that service
//! answers for it.** A resource the template gives no name is the case that distinguishes a
//! real id from a composed one: nothing in the request states the id, so an event carrying one
//! the owning service does not hold could not be told from a correct one by any assertion made
//! inside CloudFormation alone.
//!
//! Why it matters: capturing a physical id off the bus is how a pipeline learns the handle for
//! what a deployment just created — a queue url to poll, a key id to encrypt under, a table
//! name to write. An id that resolves nowhere makes every such consumer fail at its first call
//! on the resource, long after the deployment reported success.
//!
//! What this suite OWNS, beside the sibling CloudFormation event suites
//! (`cloudformation_stack_status_change_events.rs` pins WHICH transitions reach the bus and
//! under which detail-type; `cloudformation_status_changes_reach_the_bus_without_a_read.rs`
//! pins that they arrive with nobody polling the stack, over resources whose names the
//! template STATES): this one pins the id itself, for resources whose id only the owning
//! service can have decided, by taking the id off the event and resolving it THERE.
//!
//! Four crates have to agree for that to hold — CloudFormation deploys and publishes,
//! EventBridge matches the event against the rules of the bus and hands it to their targets,
//! Amazon SQS holds what was delivered, and the service that owns each declared resource mints
//! and resolves its id — so the suite lives here rather than in any one of them, and every
//! observation is a client call.
//!
//! The rows differ along what the rule generalises over: WHICH service owns the resource and
//! how its identifier is formed — a queue url Amazon SQS answered, an opaque key id AWS KMS
//! assigned, and a table name the deployment generated and Amazon DynamoDB created the table
//! under.
//!
//! Nothing here waits on the wall clock: the queue is drained again until the event the row
//! waits for is on it, under a deadline that is a safety net rather than a measurement. The
//! emulator mount, the awsQuery caller, the queue-and-rule wiring and the drain loop are
//! reused from the sibling CloudFormation event suite rather than written again.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_stackset_failed_instance_events::{
    cloudformation, collect_until, member, router, sqs, status_of, wired_queue, ACCOUNT, REGION,
    SOURCE,
};
use crate::query_wire::{opt_element, physical_ids_of};

/// The `detail-type` one RESOURCE's status changes are published under.
const RESOURCE_CHANGE: &str = "CloudFormation Resource Status Change";

/// The status a resource reports once its create has carried through, which is the one event
/// each row reads: that is where the resource HAS an identifier.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The logical id every row declares its one resource under.
const LOGICAL_ID: &str = "Minted";

/// The partition key the declared table is keyed on.
const KEY_ATTRIBUTE: &str = "pk";

/// WHICH service owns a row's resource, and so which read resolves the published id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    /// Amazon SQS, which answers the queue url a create made ("Ref returns the queue URL").
    Sqs,
    /// AWS KMS, which assigns a key's id itself: `CreateKey` takes no identifier and answers
    /// the `KeyMetadata` carrying the `KeyId` it assigned.
    Kms,
    /// Amazon DynamoDB, which holds the table the deployment created under the name it
    /// generated for it.
    DynamoDb,
}

/// One row: the stack, the queue its rule delivers to, and the one unnamed resource it
/// declares.
struct Row {
    case: &'static str,
    stack: &'static str,
    queue: &'static str,
    resource_type: &'static str,
    /// The properties the declaration carries — never a name, which is the point of the row.
    properties: Value,
    owner: Owner,
}

/// The class the rule covers: three services, three forms of identifier, none of them stated
/// by the template that declared the resource.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a queue the template does not name, addressed by the url Amazon SQS answered",
            stack: "cfnminted-queue",
            queue: "cfnminted-queue-bus",
            resource_type: "AWS::SQS::Queue",
            properties: json!({}),
            owner: Owner::Sqs,
        },
        Row {
            case: "a key whose id AWS KMS assigns itself",
            stack: "cfnminted-key",
            queue: "cfnminted-key-bus",
            resource_type: "AWS::KMS::Key",
            properties: json!({}),
            owner: Owner::Kms,
        },
        Row {
            case: "a table the template does not name, created under the generated name",
            stack: "cfnminted-table",
            queue: "cfnminted-table-bus",
            resource_type: "AWS::DynamoDB::Table",
            properties: json!({
                "KeySchema": [{ "AttributeName": KEY_ATTRIBUTE, "KeyType": "HASH" }],
                "AttributeDefinitions": [
                    { "AttributeName": KEY_ATTRIBUTE, "AttributeType": "S" },
                ],
                // "ReadCapacityUnits and WriteCapacityUnits must both be specified when
                // BillingMode is PROVISIONED" (`CreateTable`), which is the mode a declaration
                // that states none is created in.
                "ProvisionedThroughput": {
                    "ReadCapacityUnits": 1,
                    "WriteCapacityUnits": 1,
                },
            }),
            owner: Owner::DynamoDb,
        },
    ]
}

/// The pattern of a rule that observes every RESOURCE status change this service publishes.
fn only_resource_changes() -> Value {
    json!({ "source": [SOURCE], "detail-type": [RESOURCE_CHANGE] })
}

/// The template a row deploys: its one resource, declared with the row's properties and no
/// name at all.
fn template(resource_type: &str, properties: &Value) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            LOGICAL_ID: { "Type": resource_type, "Properties": properties },
        },
    })
    .to_string()
}

/// One `X-Amz-Target` RPC call of `signing_name` that must answer 200, as its parsed body.
///
/// Written here because the two owning services this suite reads are read in the Region the
/// stack was created in, which the shared callers of other suites each pin to their own.
async fn rpc(
    router: &MultiServiceRouter,
    case: &str,
    signing_name: &str,
    target_prefix: &str,
    json_version: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .header(
            "content-type",
            format!("application/x-amz-json-{json_version}"),
        )
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).into_owned();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {signing_name} {operation}, got {status} with \
         {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// The identifier the service that OWNS the row's resource reports for `physical`, read with
/// that service's own API.
///
/// Each read addresses the resource BY the published id, so a service holding no such resource
/// refuses the call (it is `ResourceNotFoundException` and its siblings that these reads are
/// bounded by) and the row fails before any comparison is made.
async fn held_identifier(
    router: &MultiServiceRouter,
    case: &str,
    owner: Owner,
    physical: &str,
) -> String {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    match owner {
        Owner::Sqs => {
            // A queue is named by the last segment of its url, and the url that name resolves
            // to is Amazon SQS's own answer for the queue.
            let name = physical.split('/').next_back().unwrap_or_default();
            let answered = sqs(
                router,
                case,
                "GetQueueUrl",
                &json!({ "QueueName": name }),
            )
            .await;
            text(&answered["QueueUrl"])
        }
        Owner::Kms => {
            let answered = rpc(
                router,
                case,
                "kms",
                "TrentService",
                "1.1",
                "DescribeKey",
                &json!({ "KeyId": physical }),
            )
            .await;
            text(&answered["KeyMetadata"]["KeyId"])
        }
        Owner::DynamoDb => {
            let answered = rpc(
                router,
                case,
                "dynamodb",
                "DynamoDB_20120810",
                "1.0",
                "DescribeTable",
                &json!({ "TableName": physical }),
            )
            .await;
            text(&answered["Table"]["TableName"])
        }
    }
}

/// The one event reporting the declared resource's completed create, or `None` while the bus
/// has not delivered it yet.
fn completed_create(seen: &[Value]) -> Option<&Value> {
    seen.iter().find(|event| {
        event["detail-type"] == json!(RESOURCE_CHANGE)
            && event["detail"]["logical-resource-id"] == json!(LOGICAL_ID)
            && status_of(event) == CREATE_COMPLETE
    })
}

/// A resource's completed create reaches the bus naming the id its owning service minted, and
/// that service resolves the resource by exactly that id.
#[tokio::test]
async fn each_resource_event_names_the_physical_id_its_owning_service_minted() {
    for row in rows() {
        let case = row.case;
        // One emulator per row, so a name one row's deployment generates cannot decide
        // another's.
        let router = router();
        // The rule is created BEFORE the stack: an event published while the bus carries no
        // matching rule reaches no target.
        let url = wired_queue(&router, case, row.queue, &only_resource_changes()).await;

        let created = cloudformation(
            &router,
            case,
            "CreateStack",
            &[
                member("StackName", row.stack),
                member(
                    "TemplateBody",
                    &template(row.resource_type, &row.properties),
                ),
            ],
        )
        .await;
        // The stack's id comes off the create's own answer, which is what the envelope and the
        // detail must both name.
        let stack_id = opt_element(&created, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: expected a StackId, got {created}"));

        let mut seen: Vec<Value> = Vec::new();
        collect_until(&router, case, &url, &mut seen, |seen| {
            completed_create(seen).is_some()
        })
        .await;
        let event = completed_create(&seen)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected {LOGICAL_ID}'s {CREATE_COMPLETE} on the bus, got \
                     {seen:?}"
                )
            })
            .clone();

        // The envelope names this service, this account and Region, and the stack the change is
        // about.
        for (part, expected) in [
            ("source", json!(SOURCE)),
            ("detail-type", json!(RESOURCE_CHANGE)),
            ("account", json!(ACCOUNT)),
            ("region", json!(REGION)),
            ("resources", json!([stack_id.clone()])),
        ] {
            assert_eq!(
                event[part], expected,
                "case {case:?}: expected {part} {expected}, got {event}"
            );
        }
        for part in ["version", "id", "time"] {
            assert!(
                !event[part].as_str().unwrap_or_default().is_empty(),
                "case {case:?}: the envelope must carry a {part}, got {event}"
            );
        }
        for (part, expected) in [
            ("stack-id", json!(stack_id.clone())),
            ("resource-type", json!(row.resource_type)),
        ] {
            assert_eq!(
                event["detail"][part], expected,
                "case {case:?}: expected detail.{part} {expected}, got {event}"
            );
        }

        // The id the event carries is an identifier of its own: nothing in the request stated
        // it, and it is neither the logical id nor the stack it belongs to.
        let physical = event["detail"]["physical-resource-id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !physical.is_empty(),
            "case {case:?}: a completed create must name the resource it created, got {event}"
        );
        for not_this in [LOGICAL_ID, row.stack, stack_id.as_str()] {
            assert_ne!(
                physical, not_this,
                "case {case:?}: the physical id must be the resource's own, got {event}"
            );
        }

        // ...and the service that OWNS the resource resolves it by that very id, and reports
        // that same id back for it.
        let held = held_identifier(&router, case, row.owner, &physical).await;
        assert_eq!(
            held, physical,
            "case {case:?}: {:?} must hold the resource under {physical:?}, got {held:?}",
            row.owner
        );

        // ...and the control plane reports the same id for the same resource, so a client that
        // listens and one that reads cannot disagree about what was created.
        let resources = cloudformation(
            &router,
            case,
            "DescribeStackResources",
            &[member("StackName", row.stack)],
        )
        .await;
        let reported = physical_ids_of(&resources)
            .remove(LOGICAL_ID)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a physical id for {LOGICAL_ID}, got {resources}")
            });
        assert_eq!(
            reported, physical,
            "case {case:?}: DescribeStackResources must report the published id {physical:?}, got \
             {reported:?}"
        );
    }
}
