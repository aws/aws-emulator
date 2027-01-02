// SPDX-License-Identifier: CC0-1.0

//! What a channel namespace's INTEGRATED `onPublish` handler sees when the data source it
//! calls REFUSES the call, driven end to end over the Event API's own HTTP endpoint.
//!
//! The rule these cases assert, one level above the three recorded refusals:
//!
//! > A data-source call an integrated CODE handler's `request` half asked for that the
//! > service owning the resource REFUSED is handed to that handler's `response` half as
//! > `ctx.error` — `ctx.error.type` the service-qualified class of the refusal and
//! > `ctx.error.message` the sentence that service worded it with, inside the envelope the
//! > SDK layer states around a relayed call — and what the response half returns is what the
//! > publish reports for each event. So an application turns such a refusal into its own
//! > per-event answer, the publish still answers HTTP 200, the refusal is never re-classed
//! > as a fault of the publish itself, and nothing the refused call asked for is written.
//!
//! The rows span what the rule generalises over: WHICH refusal the call came to — a condition
//! the stored item does not satisfy, an update expression reading an attribute no item
//! carries, an update of a key the table holds nothing under, and a batched write past the
//! number of requests one such call carries — which covers both an error the called service
//! MODELS for the operation (reported under its own class) and one it does not (reported
//! under that service's base class), and both a refusal of one item and of a whole batch.
//! The companion case spans the other half of the rule: the same handler over a call that
//! was SERVED sees no error at all, and a handler that returns the events unmarked over a
//! refused call publishes them — the response half decides, not the refusal.
//!
//! Every row goes through the production router over real sockets, and what the table holds
//! is read back through Amazon DynamoDB's own API, so a row passes only when the service that
//! OWNS the resource reports it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::{create_namespace_body, publish, EventApi};
use crate::event_api_handler_integration::{
    create_dynamodb_data_source, created_api, emulator, stored_row, table_arn, DATA_SOURCE,
    HANDLER_ERROR_CODE,
};
use crate::graphql_api_dynamodb_conditional_and_delta_log::create_table;
use crate::graphql_api_iam_realtime_dynamodb_flow::{create_role, dynamodb};

/// The table every row of this suite calls through the integration.
const TABLE: &str = "handler-refusal-orders";

/// The item one row's condition is weighed against, and the owner it is stored under.
const HELD_ID: &str = "held";
const HELD_OWNER: &str = "alice";

/// The item one row increments an attribute of, which it does not carry.
const COUNTED_ID: &str = "counted";

/// The key one row addresses that the table holds nothing under.
const ABSENT_ID: &str = "absent";

/// The prefix the batched row's items are keyed from, and how many it writes — one past the
/// number of write requests one `BatchWriteItem` call may carry for a table
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap",
/// model_path="services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json")`
/// gives its value `@length` 1..25).
const BATCH_PREFIX: &str = "over-";
const BATCH_SIZE: usize = 26;

/// The two service-qualified classes a refusal of a DynamoDB data source is reported under:
/// an error that service MODELS for the operation keeps its own name, and anything else is
/// its base exception. Source: the service's own
/// `service::graphql_api::dynamodb::answered_error_type`.
const CONDITION_FAILED_TYPE: &str = "DynamoDB:ConditionalCheckFailedException";
const BASE_TYPE: &str = "DynamoDB:DynamoDbException";

/// The envelope the SDK layer states around a relayed refusal: which service answered, with
/// what status, under which request id and after how many attempts. Source:
/// `service_common::relayed_refusal::relay_envelope_of`.
const RELAY_OPENS: &str = " (Service: DynamoDb, Status Code: 400, Request ID: ";
const RELAY_CLOSES: &str = ") (SDK Attempt Count: 1)";

/// An integrated handler whose `request` half asks for `requested` and whose `response` half
/// MAPS whatever went wrong onto every event it was given — the one place an application can
/// turn a data source's refusal into its own answer.
fn mapping_handler(requested: &str) -> String {
    format!(
        "import * as ddb from '@aws-appsync/utils/dynamodb';\n\
         export const onPublish = {{\n\
         \x20   request(ctx) {{\n\
         {requested}\n\
         \x20   }},\n\
         \x20   response(ctx) {{\n\
         \x20       if (ctx.error) {{\n\
         \x20           return ctx.events.map((event) => (\n\
         \x20               {{id: event.id, error: 'ERR ' + ctx.error.type + ' | ' + \
         ctx.error.message}}\n\
         \x20           ));\n\
         \x20       }}\n\
         \x20       return ctx.events;\n\
         \x20   }},\n\
         }};\n"
    )
}

/// An integrated handler whose `response` half IGNORES what went wrong and publishes the
/// events it was given.
fn swallowing_handler(requested: &str) -> String {
    format!(
        "import * as ddb from '@aws-appsync/utils/dynamodb';\n\
         export const onPublish = {{\n\
         \x20   request(ctx) {{\n\
         {requested}\n\
         \x20   }},\n\
         \x20   response(ctx) {{\n\
         \x20       return ctx.events;\n\
         \x20   }},\n\
         }};\n"
    )
}

/// The `request` half body of a delete whose condition the stored item does not satisfy.
fn remove_with_a_failing_condition() -> String {
    format!(
        "        return ddb.remove({{key: {{id: '{HELD_ID}'}}, \
         condition: {{owner: {{eq: 'mallory'}}}}}});"
    )
}

/// The `request` half body of an update incrementing an attribute of the item `id`.
fn increment_of(id: &str) -> String {
    format!(
        "        return ddb.update({{key: {{id: '{id}'}}, \
         update: {{hits: ddb.operations.increment(3)}}}});"
    )
}

/// The `request` half body of a batched put of [`BATCH_SIZE`] items.
fn oversized_batch_put() -> String {
    format!(
        "        const items = [];\n\
         \x20       for (let at = 0; at < {BATCH_SIZE}; at++) {{\n\
         \x20           items.push({{id: '{BATCH_PREFIX}' + at}});\n\
         \x20       }}\n\
         \x20       return ddb.batchPut({{tables: {{'{TABLE}': items}}}});"
    )
}

/// Create the namespace a row publishes to, carrying `code` and pointing `onPublish` at the
/// suite's data source with the `CODE` behavior.
async fn create_integrated_namespace(router: &MultiServiceRouter, api_id: &str, name: &str, code: &str) {
    create_namespace_body(
        router,
        api_id,
        json!({
            "name": name,
            "codeHandlers": code,
            "handlerConfigs": {
                "onPublish": {
                    "behavior": "CODE",
                    "integration": {"dataSourceName": DATA_SOURCE},
                },
            },
        }),
    )
    .await;
}

/// The topology every case of this suite drives: the table, the data source's role, the API,
/// its DynamoDB data source and the two seeded rows.
async fn topology(name: &str) -> (MultiServiceRouter, EventApi) {
    let router = emulator();
    create_table(&router, TABLE, &[("id", "HASH")]).await;
    let arn = table_arn(&router, TABLE).await;
    let role = create_role(&router, &format!("{name}-role"), &arn).await;
    let api = created_api(&router, name).await;
    create_dynamodb_data_source(&router, &api.api_id, TABLE, &role).await;
    dynamodb(
        &router,
        "PutItem",
        json!({
            "TableName": TABLE,
            "Item": {"id": {"S": HELD_ID}, "owner": {"S": HELD_OWNER}},
        }),
    )
    .await;
    dynamodb(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"id": {"S": COUNTED_ID}, "title": {"S": "t"}}}),
    )
    .await;
    (router, api)
}

/// The one `failed` entry a publish reported, asserted to be the only one and to carry no
/// accepted event beside it.
fn only_failure(case: &str, status: u16, answered: &Value) -> Value {
    assert_eq!(
        (
            status,
            answered["successful"].as_array().map(Vec::len),
            answered["failed"].as_array().map(Vec::len),
        ),
        (200, Some(0), Some(1)),
        "case {case:?}: expected HTTP 200 accepting no event and reporting the one it was \
         given as failed, got {status} and {answered}"
    );
    answered["failed"][0].clone()
}

/// One row of the refusal table: the request the handler asks for, the class and wording its
/// refusal must be reported under, and what the table must still hold afterwards.
struct Row {
    case: &'static str,
    /// The channel namespace the row publishes to, whose handler asks for [`Row::requested`].
    namespace: &'static str,
    /// The `request` half body the row's handler carries.
    requested: String,
    /// The service-qualified class `ctx.error.type` must carry.
    error_type: &'static str,
    /// The fixed text the refusing service's own sentence opens with.
    opens_with: &'static str,
    /// The fixed frames the rest of that sentence carries, in no particular order, or empty
    /// for a sentence that is fixed text all through.
    carries: &'static [&'static str],
    /// The rows the table must still hold afterwards, `Value::Null` for a key it must hold
    /// nothing under.
    unchanged: Vec<(String, Value)>,
}

/// RULE: a refused data-source call reaches the handler's `response` half as `ctx.error`, and
/// the per-event text that half returns is what the publish reports — never a fault class of
/// the publish itself.
#[tokio::test]
async fn a_refused_data_source_call_reaches_the_handlers_response_half() {
    let (router, api) = topology("Events_refused").await;

    // The rows span WHICH refusal the call came to: an error the called service models for
    // the operation, two the same expression earns over different stored state, and a
    // constraint on the whole batch a call carried.
    let rows: Vec<Row> = vec![
        Row {
            case: "a delete whose condition the stored item does not satisfy",
            namespace: "conditioned",
            requested: remove_with_a_failing_condition(),
            error_type: CONDITION_FAILED_TYPE,
            // Source: that service's own fixed text for a condition that did not hold
            // (`state::expressions::CONDITION_FAILED_MESSAGE`).
            opens_with: "The conditional request failed",
            carries: &[],
            unchanged: vec![(
                HELD_ID.to_string(),
                json!({"id": {"S": HELD_ID}, "owner": {"S": HELD_OWNER}}),
            )],
        },
        Row {
            case: "an update incrementing an attribute the stored item does not carry",
            namespace: "incremented",
            requested: increment_of(COUNTED_ID),
            error_type: BASE_TYPE,
            // Source: that service's own fixed text for an operand reading an attribute the
            // item has none of (`state::expressions::MISSING_OPERAND_ATTRIBUTE_MESSAGE`).
            opens_with: "The provided expression refers to an attribute that does not exist \
                         in the item",
            carries: &[],
            unchanged: vec![(
                COUNTED_ID.to_string(),
                json!({"id": {"S": COUNTED_ID}, "title": {"S": "t"}}),
            )],
        },
        Row {
            case: "an update incrementing an attribute of a key the table holds nothing under",
            namespace: "absent",
            requested: increment_of(ABSENT_ID),
            error_type: BASE_TYPE,
            opens_with: "The provided expression refers to an attribute that does not exist \
                         in the item",
            carries: &[],
            unchanged: vec![(ABSENT_ID.to_string(), Value::Null)],
        },
        Row {
            case: "a batched put past the number of write requests one call carries",
            namespace: "batched",
            requested: oversized_batch_put(),
            error_type: BASE_TYPE,
            // The envelope that service states every refusal about a value an input member
            // carried in.
            opens_with: "1 validation error detected: ",
            // The frames the rest of that sentence is fixed by. The bound the batch broke is
            // declared on the write-request list one table was given — the map's VALUE SHAPE
            // (`smithy_query(query="shape",
            // shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap")` gives its value
            // `WriteRequests`, `@length` 1..25) — so what it constrains is the MAP MEMBER: that
            // service states one clause at the map's own member path, quoting the map the call
            // submitted in its request-model rendering, over the whole requirement set that
            // value shape declares.
            carries: &[
                "Value '{handler-refusal-orders=[WriteRequest(putRequest=PutRequest(item=",
                "' at 'requestItems' failed to satisfy constraint: Map value must satisfy \
                 constraint: [Member must have length less than or equal to 25, Member must \
                 have length greater than or equal to 1]",
            ],
            unchanged: (0..BATCH_SIZE)
                .map(|at| (format!("{BATCH_PREFIX}{at}"), Value::Null))
                .collect(),
        },
    ];

    for row in rows {
        let Row {
            case,
            namespace,
            requested,
            error_type,
            opens_with,
            carries,
            unchanged,
        } = row;
        create_integrated_namespace(&router, &api.api_id, namespace, &mapping_handler(&requested))
            .await;
        let events = [json!({"name": case})];
        let (status, answered) = publish(
            case,
            &api,
            &format!("/{namespace}/feed"),
            &events,
            Some(&api.api_key),
        )
        .await;
        let failure = only_failure(case, status, &answered);
        assert_eq!(
            failure["code"].as_str(),
            Some(HANDLER_ERROR_CODE),
            "case {case:?}: expected the event to be reported under the code a handler's own \
             error carries, got {failure}"
        );
        let message = failure["message"].as_str().unwrap_or_default().to_string();
        let opens = format!("ERR {error_type} | {opens_with}");
        assert!(
            message.starts_with(&opens),
            "case {case:?}: expected the handler's mapping of the refusal to open with \
             {opens:?}, got {message:?}"
        );
        // And the sentence it mapped carries the relayed call's own envelope, which is what a
        // client recovers the answering service and its status from.
        assert!(
            message.contains(RELAY_OPENS) && message.ends_with(RELAY_CLOSES),
            "case {case:?}: expected the refusal's sentence to carry {RELAY_OPENS:?} and to \
             end with {RELAY_CLOSES:?}, got {message:?}"
        );
        for frame in carries {
            assert!(
                message.contains(frame),
                "case {case:?}: expected the refusal's sentence to carry {frame:?}, got \
                 {message:?}"
            );
        }

        // Nothing the refused call asked for was written: the service that owns the table
        // reports every addressed row exactly as it stood.
        for (id, expected) in unchanged {
            let row = stored_row(&router, TABLE, &id).await;
            assert_eq!(
                row, expected,
                "case {case:?}: expected the table to still hold {expected} under {id:?}, got \
                 {row}"
            );
        }
    }
}

/// RULE, the other half: the response half DECIDES. The same handler over a call that was
/// SERVED is handed no error and publishes normally, and a handler that returns the events
/// unmarked over a REFUSED call publishes them all the same.
#[tokio::test]
async fn the_response_half_decides_what_a_refused_call_publishes() {
    let (router, api) = topology("Events_decided").await;

    // Each row: the case, the namespace, the handler the namespace carries, and how many
    // events the publish must report as accepted and as failed. The rows span whether the
    // call was served or refused and whether the handler maps the refusal or ignores it.
    let served = format!(
        "        return ddb.put({{key: {{id: '{HELD_ID}'}}, \
         item: {{owner: '{HELD_OWNER}'}}}});"
    );
    let rows: Vec<(&str, &str, String, usize, usize)> = vec![
        (
            "a call the data source served, over the mapping handler",
            "served",
            mapping_handler(&served),
            1,
            0,
        ),
        (
            "a refused call, over a handler that ignores what went wrong",
            "swallowed",
            swallowing_handler(&remove_with_a_failing_condition()),
            1,
            0,
        ),
    ];

    for (case, namespace, code, accepted, failed) in rows {
        create_integrated_namespace(&router, &api.api_id, namespace, &code).await;
        let events = [json!({"name": case})];
        let (status, answered) = publish(
            case,
            &api,
            &format!("/{namespace}/feed"),
            &events,
            Some(&api.api_key),
        )
        .await;
        assert_eq!(
            (
                status,
                answered["successful"].as_array().map(Vec::len),
                answered["failed"].as_array().map(Vec::len),
            ),
            (200, Some(accepted), Some(failed)),
            "case {case:?}: expected HTTP 200 accepting {accepted} event(s) and failing \
             {failed}, got {status} and {answered}"
        );
    }

    // The refused delete left the item it addressed exactly as the served put wrote it: a
    // handler that ignores a refusal publishes events, it does not make the write happen.
    let row = stored_row(&router, TABLE, HELD_ID).await;
    assert_eq!(
        row,
        json!({"id": {"S": HELD_ID}, "owner": {"S": HELD_OWNER}}),
        "expected the item the refused delete addressed to stand as it was written, got {row}"
    );
}
