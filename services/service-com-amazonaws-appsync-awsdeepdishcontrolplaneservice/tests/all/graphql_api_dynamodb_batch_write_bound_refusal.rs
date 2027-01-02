// SPDX-License-Identifier: CC0-1.0

//! What a client reads when a resolver's batched WRITE asks one table for more write requests
//! than the request map's VALUE shape admits, driven over the socket an `AWS_IAM` GraphQL API
//! publishes.
//!
//! The rule these rows assert, one level above the recorded cases (a JS `ddb.batchPut` and
//! `ddb.batchDelete` over 26 entries, and a mapping-template `BatchDeleteItem` of 26 keys):
//!
//! > A data-source call Amazon DynamoDB refused because the write-request list one table was
//! > given runs past the maximum that service's request map declares for its VALUES is reported
//! > to the client as EXACTLY ONE error of the field's own path, carrying the service-qualified
//! > class of the refusal and that service's sentence WORD FOR WORD: the counting envelope, the
//! > map the call submitted quoted in that service's own request-model rendering, the member
//! > path its request validator builds for that map, and the whole requirement set the map's
//! > VALUE shape declares. So a
//! > resolver or handler reading that sentence reads the constraint clause whole; the field
//! > resolves to nothing, and the refused batch applies none of its writes.
//!
//! The bound comes from the Smithy model of the service that answers the call:
//! `smithy_query(query="shape", shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap",
//! model_path="services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json")`
//! gives a value targeting `WriteRequests`, `@length{min:1,max:25}`.
//!
//! The rows span what the rule generalises over: WHICH resolver form asked for the call (a JS
//! resolver importing the DynamoDB helper module, and one written in mapping templates), WHICH
//! batched write it asked for (a put batch and a delete batch), and HOW FAR past the maximum the
//! list went (one request past it, half again as many, and twice as many). Beside them stands
//! the batch AT the bound, served through each of the three resolver forms and read back through
//! Amazon DynamoDB's own reader — so what the rows above turn on is the bound and not the field.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::appsync;
use crate::graphql_api_endpoint_dns_records::published_authority;
use crate::graphql_api_iam_realtime_dynamodb_flow::{
    create_role, create_table, dynamodb, emulator, sigv4_material, GRAPHQL_PATH, KEY_ATTRIBUTE,
    REGION, TABLE,
};
use crate::graphql_api_mapping_template_resolvers::{install_schema, try_post_answer};

/// The name of the `AMAZON_DYNAMODB` data source every resolver of this suite is bound to.
const DATA_SOURCE: &str = "Notes";

/// The `runtime` the code-defined resolvers are stored under. Source: `AppSyncRuntime`'s own
/// values (`smithy_query(query="shape",shape="AppSyncRuntime,RuntimeName")`).
const RUNTIME: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// The most write requests one table may be given, read off the shape named in the module doc —
/// the bound the clause about a list past it names.
const MOST_REQUESTS: usize = 25;

/// The service-qualified class a refusal Amazon DynamoDB does not model for the operation is
/// reported under. Source: the service's own `service::graphql_api::dynamodb`.
const BASE_TYPE: &str = "DynamoDB:DynamoDbException";

/// The frame the refusing service's clause states its member path in.
const VALUE_FRAME: &str = " at '";

/// The envelope the SDK layer that relayed the call states around a refused one: the service
/// that answered, its status, and the attempt count. The request id inside it is that call's
/// own, a per-run value and no part of the sentence.
const RELAY_OPENS: &str = " (Service: DynamoDb, Status Code: 400, Request ID: ";
const RELAY_CLOSES: &str = ") (SDK Attempt Count: 1)";

/// The attribute the items this suite writes carry beside their key, and the two values it
/// takes: what the table was SEEDED with, and what a batch that landed would have written.
const NOTE_ATTRIBUTE: &str = "note";
const SEEDED_NOTE: &str = "seeded";
const BATCHED_NOTE: &str = "batched";

/// The keys the table is seeded under, which every refused batch addresses — a put would
/// overwrite them and a delete would remove them, so a batch that was applied at all shows.
const SEEDED: [&str; 2] = ["kept-1", "kept-2"];

/// Where the table's name is written into a resolver's own text, replaced when the resolver is
/// created: a batch names the table it writes into itself.
const TABLE_PLACEHOLDER: &str = "<table>";

/// The JS resolver that asks for the batch `helper` names over the ids the field was given, and
/// RAISES whatever the call came to as the field's own error — so what a client reads is the
/// refusing service's own sentence rather than a value this resolver chose.
fn js_code(helper: &str, entry: &str) -> String {
    let body = "import { util } from '@aws-appsync/utils';
import * as ddb from '@aws-appsync/utils/dynamodb';

export function request(ctx) {
  const entries = ctx.args.ids.map((id) => (<entry>));
  const tables = {};
  tables['<table>'] = entries;
  return ddb.<helper>({tables: tables});
}

export function response(ctx) {
  if (ctx.error) {
    util.error(ctx.error.message, ctx.error.type, ctx.result);
  }
  return JSON.stringify(ctx.result);
}
";
    body.replace("<entry>", entry)
        .replace("<helper>", helper)
        .replace(TABLE_PLACEHOLDER, TABLE)
}

/// The item a put batch writes for one id: the key the table is keyed by and one attribute
/// beside it.
fn put_entry() -> String {
    format!("{{\"{KEY_ATTRIBUTE}\": id, \"{NOTE_ATTRIBUTE}\": '{BATCHED_NOTE}'}}")
}

/// The key a delete batch addresses for one id.
fn delete_entry() -> String {
    format!("{{\"{KEY_ATTRIBUTE}\": id}}")
}

/// The request half of the resolver written in MAPPING TEMPLATES: one marshalled key per id the
/// field was given, all of them asked for in one batched delete.
fn vtl_request() -> String {
    format!(
        "#set($keys = [])\n\
         #foreach($id in $ctx.args.ids)\n\
         $util.qr($keys.add($util.dynamodb.toMapValues({{\"{KEY_ATTRIBUTE}\": $id}})))\n\
         #end\n\
         {{\"version\": \"2018-05-29\",\n \
         \"operation\": \"BatchDeleteItem\",\n \
         \"tables\": {{\"{TABLE}\": $util.toJson($keys)}}}}"
    )
}

/// Its response half: what the call came to is RAISED, exactly as the code-defined resolvers
/// raise it, and anything else is answered as the TEXT of the document the call produced.
const VTL_RESPONSE: &str = "#if($ctx.error)\n\
                            $util.error($ctx.error.message, $ctx.error.type)\n\
                            #end\n\
                            $util.toJson($util.toJson($ctx.result))";

/// The schema every API of this suite is created with: one field per resolver form, each
/// answering JSON TEXT so one scalar field can carry the whole document a call came to.
const SCHEMA: &str = "type Query {\n  \
                      ping: String\n}\n\
                      \n\
                      type Mutation {\n  \
                      jsPut(ids: [String!]!): String\n  \
                      jsDelete(ids: [String!]!): String\n  \
                      vtlDelete(ids: [String!]!): String\n}\n";

/// Every resolver of this suite: the field it is defined on, and the definition it carries —
/// `None` for the one written in mapping templates.
fn definitions() -> Vec<(&'static str, Option<String>)> {
    vec![
        ("jsPut", Some(js_code("batchPut", &put_entry()))),
        ("jsDelete", Some(js_code("batchDelete", &delete_entry()))),
        ("vtlDelete", None),
    ]
}

/// The ids a row of `count` entries addresses: the seeded keys first, so a batch that landed
/// would be visible in rows the table already holds, then as many fresh keys as the row asks
/// for.
fn addressed(count: usize) -> Vec<String> {
    let mut ids: Vec<String> = SEEDED.iter().map(|id| (*id).to_string()).collect();
    ids.truncate(count);
    while ids.len() < count {
        ids.push(format!("over-{:02}", ids.len() - SEEDED.len()));
    }
    ids
}

/// The ids the SERVED rows address, none of them a key the table was seeded under: a batch at
/// the bound is applied, so these are the rows it adds.
fn inside_the_bound(count: usize) -> Vec<String> {
    (0..count).map(|at| format!("inside-{at:02}")).collect()
}

/// The rows the table holds, read through Amazon DynamoDB's OWN reader — so what a case asserts
/// is what the service that owns the table holds and not what the endpoint answered. Each row is
/// its key and the attribute beside it, in key order.
async fn stored_rows(router: &MultiServiceRouter) -> Vec<(String, String)> {
    let scanned = dynamodb(
        router,
        "Scan",
        json!({"TableName": TABLE, "ConsistentRead": true}),
    )
    .await;
    let mut rows: Vec<(String, String)> = scanned["Items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    (
                        item[KEY_ATTRIBUTE]["S"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                        item[NOTE_ATTRIBUTE]["S"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    rows.sort();
    rows
}

/// The rows the seeding left, which every refused batch must leave exactly as they stand.
fn seeded_rows() -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = SEEDED
        .iter()
        .map(|id| ((*id).to_string(), SEEDED_NOTE.to_string()))
        .collect();
    rows.sort();
    rows
}

/// POST one mutation naming `field` over the ids it is to batch, to the address the API
/// publishes, as a signed client does, and answer the GraphQL document it was served.
async fn posted(case: &str, api: &str, field: &str, ids: &[String]) -> Value {
    let document = format!("mutation Call($ids: [String!]!) {{ {field}(ids: $ids) }}");
    let (status, _, answered) = try_post_answer(
        case,
        api,
        GRAPHQL_PATH,
        "POST",
        &json!({"query": document, "variables": {"ids": ids}}),
        &[("authorization", &sigv4_material())],
    )
    .await
    .unwrap_or_else(|| panic!("case {case:?}: the published endpoint {api:?} must answer"));
    assert_eq!(
        status, 200,
        "case {case:?}: a GraphQL request is answered 200, got {status} and {answered}"
    );
    answered
}

/// The ONE error a refused field reported — its class and its sentence — asserting that the
/// field itself resolved to nothing and that nothing else was reported beside it.
async fn refused(case: &str, api: &str, field: &str, ids: &[String]) -> (String, String) {
    let answered = posted(case, api, field, ids).await;
    let errors = answered["errors"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        (errors.len(), answered["data"][field].clone()),
        (1, Value::Null),
        "case {case:?}: expected one error of the field and nothing under it, got {answered}"
    );
    assert_eq!(
        errors[0]["path"],
        json!([field]),
        "case {case:?}: expected the error to name the field's own path, got {answered}"
    );
    (
        errors[0]["errorType"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        errors[0]["message"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

/// Create the API, its data source and its resolvers, and answer the authority its GraphQL
/// endpoint is published on.
async fn create_api(router: &MultiServiceRouter, name: &str, role_arn: &str) -> String {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({"name": name, "authenticationType": "AWS_IAM"})),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api = &created["graphqlApi"];
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql = published_authority(api, "GRAPHQL");
    install_schema(router, &api_id, SCHEMA).await;
    let (status, source) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({
            "name": DATA_SOURCE,
            "type": "AMAZON_DYNAMODB",
            "serviceRoleArn": role_arn,
            "dynamodbConfig": {"tableName": TABLE, "awsRegion": REGION},
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateDataSource must answer 200, got {source}");
    for (field, code) in definitions() {
        let mut body = json!({
            "fieldName": field,
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
        });
        match code {
            Some(code) => {
                body["code"] = json!(code);
                body["runtime"] = json!({"name": RUNTIME.0, "runtimeVersion": RUNTIME.1});
            }
            None => {
                body["requestMappingTemplate"] = json!(vtl_request());
                body["responseMappingTemplate"] = json!(VTL_RESPONSE);
            }
        }
        let (status, resolver) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/types/Mutation/resolvers"),
            Some(body),
        )
        .await;
        assert_eq!(
            status, 200,
            "CreateResolver for Mutation.{field} must answer 200, got {resolver}"
        );
    }
    graphql
}

/// The topology every case drives: the table, the role its data source is reached under, the
/// API carrying the three resolvers, and the two seeded rows.
async fn topology(name: &str) -> (MultiServiceRouter, String) {
    let router = emulator();
    let table_arn = create_table(&router).await;
    let role = create_role(&router, &format!("{name}-role"), &table_arn).await;
    let graphql = create_api(&router, name, &role).await;
    for id in SEEDED {
        dynamodb(
            &router,
            "PutItem",
            json!({
                "TableName": TABLE,
                "Item": {
                    KEY_ATTRIBUTE: {"S": id},
                    NOTE_ATTRIBUTE: {"S": SEEDED_NOTE},
                },
            }),
        )
        .await;
    }
    (router, graphql)
}

/// RULE: the refusal reaches the client as the refusing service worded it — the value echo, the
/// one member path that names no table, and both bounds of the set a map value must satisfy —
/// and the batch applies nothing.
#[tokio::test]
async fn a_batch_past_the_request_maps_value_bound_is_reported_as_that_service_worded_it() {
    let (router, graphql) = topology("appsync-batch-bound").await;

    // Each row: the case, the field whose resolver asks for the call, and how many entries the
    // one table is given — every one of them outside the bound its value shape declares.
    let rows: Vec<(&str, &str, usize)> = vec![
        (
            "a JS write batch one request past the maximum",
            "jsPut",
            MOST_REQUESTS + 1,
        ),
        (
            "a JS write batch half again past the maximum",
            "jsPut",
            MOST_REQUESTS + MOST_REQUESTS / 2,
        ),
        (
            "a JS delete batch one request past the maximum",
            "jsDelete",
            MOST_REQUESTS + 1,
        ),
        (
            "a JS delete batch twice the maximum",
            "jsDelete",
            MOST_REQUESTS * 2,
        ),
        (
            "a mapping-template delete batch one key past the maximum",
            "vtlDelete",
            MOST_REQUESTS + 1,
        ),
        (
            "a mapping-template delete batch far past the maximum",
            "vtlDelete",
            MOST_REQUESTS + 9,
        ),
    ];

    // The clause the refusing service states for a value outside that bound: the counting
    // envelope over the map the call submitted, quoted in that service's request-model
    // rendering, then the map's own member path and the whole set its value shape declares.
    let head = format!("1 validation error detected: Value '{{{TABLE}=[");
    let requirement = format!(
        "' at 'requestItems' failed to satisfy constraint: Map value must satisfy constraint: \
         [Member must have length less than or equal to {MOST_REQUESTS}, Member must have length \
         greater than or equal to 1]"
    );

    for (case, field, count) in rows {
        let ids = addressed(count);
        let (class, stated) = refused(case, &graphql, field, &ids).await;
        assert_eq!(
            class, BASE_TYPE,
            "case {case:?}: expected the refusal reported under {BASE_TYPE:?}, got \
             {class:?} with {stated:?}"
        );
        assert!(
            stated.starts_with(&head),
            "case {case:?}: expected the sentence to open with {head:?}, got {stated:?}"
        );
        assert!(
            stated.contains(&requirement),
            "case {case:?}: expected the sentence to state {requirement:?}, got {stated:?}"
        );
        // The map the call submitted is quoted in it: every entry the call asked for stands in
        // the sentence, down to the last one.
        let last = ids.last().cloned().unwrap_or_default();
        assert!(
            stated.contains(&last),
            "case {case:?}: expected the sentence to quote the submitted map, got {stated:?}"
        );
        // One `at '` frame, so the path a reader recovers from it is the one the clause names.
        assert_eq!(
            stated.matches(VALUE_FRAME).count(),
            1,
            "case {case:?}: expected exactly one {VALUE_FRAME:?} frame, got {stated:?}"
        );
        // And the envelope of the relayed call, which is what a client reads the answering
        // service and its status from.
        assert!(
            stated.contains(RELAY_OPENS) && stated.ends_with(RELAY_CLOSES),
            "case {case:?}: expected the relayed call's own envelope, got {stated:?}"
        );

        // The refused batch applied nothing: the table still holds exactly the seeded rows, so
        // neither a put that would have overwritten one nor a delete that would have removed
        // one reached it.
        let held = stored_rows(&router).await;
        assert_eq!(
            held,
            seeded_rows(),
            "case {case:?}: expected the refused batch to apply nothing, got {held:?}"
        );
    }
}

/// RULE, the other half: a batch AT the bound is SERVED through each of the three resolver
/// forms, so what the rows above turn on is the bound the value shape declares and not the
/// field, the helper or the batch's kind.
#[tokio::test]
async fn a_batch_at_the_bound_is_served_through_every_resolver_form() {
    let (router, graphql) = topology("appsync-batch-served").await;
    let ids = inside_the_bound(MOST_REQUESTS);

    // The write batch at the maximum lands whole: the rows it wrote stand beside the seeded
    // ones, carrying what the resolver's own items said.
    let case = "a write batch at the maximum";
    let answered = posted(case, &graphql, "jsPut", &ids).await;
    assert_eq!(
        answered.get("errors"),
        None,
        "case {case:?}: expected the batch to be served, got {answered}"
    );
    let mut expected = seeded_rows();
    expected.extend(ids.iter().map(|id| (id.clone(), BATCHED_NOTE.to_string())));
    expected.sort();
    let held = stored_rows(&router).await;
    assert_eq!(
        held, expected,
        "case {case:?}: expected every written row beside the seeded ones, got {held:?}"
    );

    // The delete batch at the maximum removes exactly those rows, leaving the seeded ones.
    let case = "a delete batch at the maximum";
    let answered = posted(case, &graphql, "jsDelete", &ids).await;
    assert_eq!(
        answered.get("errors"),
        None,
        "case {case:?}: expected the batch to be served, got {answered}"
    );
    let held = stored_rows(&router).await;
    assert_eq!(
        held,
        seeded_rows(),
        "case {case:?}: expected the written rows removed and the seeded ones kept, got {held:?}"
    );

    // And the mapping-template delete of the same keys is served too, although the table now
    // holds none of them: what the bound governs is how many requests the call carries.
    let case = "a mapping-template delete batch at the maximum";
    let answered = posted(case, &graphql, "vtlDelete", &ids).await;
    assert_eq!(
        answered.get("errors"),
        None,
        "case {case:?}: expected the batch to be served, got {answered}"
    );
    let held = stored_rows(&router).await;
    assert_eq!(
        held,
        seeded_rows(),
        "case {case:?}: expected the seeded rows untouched, got {held:?}"
    );
}
