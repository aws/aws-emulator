// SPDX-License-Identifier: CC0-1.0

//! The ONE pairing of a batch member of this service's inputs to the ITEM shape its elements
//! are read against, read through both passes that reach inside an element.
//!
//! RULE: an element of a batch member is read against the item shape that member's list
//! targets, and a key of that element names the member of THAT shape whose wire name it
//! equals — so every pass that reaches inside a submitted element reads it against the same
//! shape: the pass that refuses a value the member it is bound to cannot be read from
//! (`src/service/envelope.rs`), and the pass that reads the resources a submitted batch
//! addresses for the IAM decision taken in front of that refusal
//! (`src/service/authorization.rs`). An element that is not an object carries no member's
//! value at all, for either pass.
//!
//! The rows span what the rule generalises over: both batch members this service's inputs
//! declare (`MetricQueries` of `BatchGetMetrics`, `MetricData` of `BatchPutMetrics`, as
//! `smithy_query(query="shape",shape="BatchGetMetricsRequest,BatchPutMetricsRequest")` spells
//! them), the modelled types an item's members carry (a string, an enum, a long, an integer, a
//! double and a timestamp, as `smithy_query(query="shape",shape="MetricQuery,RawMetricData")`
//! spells them), which element of the batch carries the value, a key naming no member of the
//! item shape, and an element that is no object.
//!
//! Every row drives the real wire path (`MultiServiceRouter::dispatch` with a restJson1
//! request) against this service mounted beside IAM and STS, so the caller's policies are the
//! ones those services wrote. The wire harness, the caller-making harness and the denial
//! wording are this crate's own (`envelope_refusal_authorization`), so this suite states only
//! what is new to it.

use serde_json::{json, Value};

use crate::envelope_refusal_authorization::{
    assumed_role, call_as, component_arn, denial, emulator_with_identity_services, statement,
    Answer, ACCESS_DENIED, ACCESS_DENIED_STATUS, ACTION_PREFIX,
};

/// The read side's path and the write side's, as the model binds them.
const GET_PATH: &str = "/BatchGetMetrics";
const PUT_PATH: &str = "/BatchPutMetrics";

/// The operation the read side's calls ask IAM about.
const GET_OPERATION: &str = "BatchGetMetrics";

/// An epoch second the data points below are written at: inside the window the ingest side
/// holds a point to (`crate::ingestion_window`), so every row is judged on what it varies
/// rather than on the instant it writes at.
fn t0() -> i64 {
    crate::ingestion_window::recent_epoch_second()
}

/// The trial component the write side's rows name — lowercase, as the modelled
/// `TrialComponentName` pattern requires.
const COMPONENT: &str = "tc-item-shape";

/// What one call answered, as a row states it: the HTTP status, and the body member its
/// sentence travels in with that sentence (`None` for an answer stating none).
type Reads = (u16, Option<(&'static str, &'static str)>);

/// The sentence each class of unreadable value earns, naming the CLASS of JSON that arrived
/// and nothing of the value itself.
const BOOLEAN_ARRIVED: &str = "BOOLEAN_VALUE is not an expected Json type";
const NUMBER_ARRIVED: &str = "NUMBER_VALUE is not an expected Json type";
const TEXT_ARRIVED: &str = "STRING_VALUE is not an expected Json type";
const OBJECT_ARRIVED: &str = "OBJECT_VALUE is not an expected Json type";

/// A value whose JSON type the member it is bound to cannot be read from: HTTP 400 with
/// `sentence` in the body member spelled `Message`.
fn unreadable(sentence: &'static str) -> Reads {
    (400, Some(("Message", sentence)))
}

/// A call this service serves: HTTP 200 and no sentence at all.
const SERVED: Reads = (200, None);

/// One well-formed query over `component`'s `loss` series, on the iteration axis.
fn query(component: &str) -> Value {
    json!({
        "MetricName": "loss",
        "ResourceArn": component_arn(component),
        "MetricStat": "Last",
        "Period": "IterationNumber",
        "XAxisType": "IterationNumber",
    })
}

/// One well-formed data point.
fn point(step: i32) -> Value {
    json!({
        "MetricName": "loss",
        "Timestamp": t0() + i64::from(step),
        "Step": step,
        "Value": 7.5,
    })
}

/// One query over `component` with `member` sent as `held` — the member under test, replacing
/// whatever the well-formed query carries there.
fn query_with(component: &str, member: &str, held: Value) -> Value {
    let mut sent = query(component);
    sent[member] = held;
    sent
}

/// One data point with `member` sent as `held`.
fn point_with(member: &str, held: Value) -> Value {
    let mut sent = point(0);
    sent[member] = held;
    sent
}

/// A `BatchPutMetrics` body carrying `data` for [`COMPONENT`].
fn put_body(data: Value) -> String {
    json!({"TrialComponentName": COMPONENT, "MetricData": data}).to_string()
}

/// Assert one answer is what the row states: the status, and the sentence in the member it
/// travels in — or no sentence in either spelling of that member.
fn assert_reads(case: &str, answer: &Answer, expected: Reads) {
    let (status, detail) = expected;
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected HTTP {status}, got {} ({:?})",
        answer.status, answer.body
    );
    match detail {
        Some((member, sentence)) => {
            let stated = answer.member(member);
            assert_eq!(
                stated,
                Some(sentence),
                "case {case:?}: expected {member} {sentence:?}, got {:?}",
                answer.body
            );
        }
        None => {
            for member in ["message", "Message"] {
                assert_eq!(
                    answer.member(member),
                    None,
                    "case {case:?}: this answer states no sentence, got {:?}",
                    answer.body
                );
            }
        }
    }
    assert_ne!(
        answer.error_type.as_deref(),
        Some(ACCESS_DENIED),
        "case {case:?}: a permitted caller reads no authorization refusal, got {:?}",
        answer.body
    );
}

/// RULE (see the module header): a value carried by an element of a batch member is judged
/// against the member of the item shape its key names, for either batch member and whatever
/// modelled type that member carries — and a key naming no member of the item shape states
/// nothing, exactly as the codec reads it.
#[tokio::test]
async fn an_elements_values_are_judged_against_the_item_shape_of_its_batch_member() {
    let router = emulator_with_identity_services();
    // One caller granted every action of this namespace on every resource, so no row's answer
    // is the IAM decision: what each row reads is what this service derives from the request.
    let every_action = format!("{ACTION_PREFIX}:*");
    let caller = assumed_role(
        &router,
        "smm-item-shape-permitted",
        &[statement("Allow", &[every_action.as_str()], "*")],
    )
    .await;

    // (case, method, path, the body as sent, what it reads)
    let rows: Vec<(&str, &str, &str, String, Reads)> = vec![
        // MetricQueries: each modelled type an element's members carry.
        (
            "get: a query's string member holds a number",
            "POST",
            GET_PATH,
            json!({"MetricQueries": [query_with(COMPONENT, "MetricName", json!(7))]}).to_string(),
            unreadable(NUMBER_ARRIVED),
        ),
        (
            "get: a query's enum member holds a boolean",
            "POST",
            GET_PATH,
            json!({"MetricQueries": [query_with(COMPONENT, "XAxisType", json!(true))]}).to_string(),
            unreadable(BOOLEAN_ARRIVED),
        ),
        (
            "get: a query's long member holds text",
            "POST",
            GET_PATH,
            json!({"MetricQueries": [query_with(COMPONENT, "Start", json!("soon"))]}).to_string(),
            unreadable(TEXT_ARRIVED),
        ),
        (
            "get: a query's long member holds an object",
            "POST",
            GET_PATH,
            json!({"MetricQueries": [query_with(COMPONENT, "End", json!({"at": 1}))]}).to_string(),
            unreadable(OBJECT_ARRIVED),
        ),
        (
            // The walk reaches EVERY element, not only the first: the pairing is the batch
            // member's, so each of its elements is read against it.
            "get: the second query carries the unreadable value",
            "POST",
            GET_PATH,
            json!({"MetricQueries": [
                query(COMPONENT),
                query_with(COMPONENT, "MetricStat", json!(7)),
            ]})
            .to_string(),
            unreadable(NUMBER_ARRIVED),
        ),
        (
            // An element that is not an object cannot be read as the shape it is bound to.
            "get: an element that is a number rather than a query",
            "POST",
            GET_PATH,
            json!({"MetricQueries": [7]}).to_string(),
            unreadable(NUMBER_ARRIVED),
        ),
        (
            // A key naming no member of the ITEM shape is ignored, whatever it holds, so the
            // call is served on the members that do name one.
            "get: a key naming no member of the query shape",
            "POST",
            GET_PATH,
            json!({"MetricQueries": [query_with(COMPONENT, "NotAMember", json!(7))]}).to_string(),
            SERVED,
        ),
        (
            // A key differing from a member's wire name only in case names no member either.
            "get: a lowercase spelling of a query's string member",
            "POST",
            GET_PATH,
            json!({"MetricQueries": [query_with(COMPONENT, "metricName", json!(7))]}).to_string(),
            SERVED,
        ),
        // MetricData: the same rule, for the other batch member and its own item shape.
        (
            "put: a point's double member holds a boolean",
            "PUT",
            PUT_PATH,
            put_body(json!([point_with("Value", json!(true))])),
            unreadable(BOOLEAN_ARRIVED),
        ),
        (
            "put: a point's timestamp member holds text no format reads",
            "PUT",
            PUT_PATH,
            put_body(json!([point_with("Timestamp", json!("yesterday"))])),
            unreadable(TEXT_ARRIVED),
        ),
        (
            "put: a point's integer member holds an object",
            "PUT",
            PUT_PATH,
            put_body(json!([point_with("Step", json!({"of": 1}))])),
            unreadable(OBJECT_ARRIVED),
        ),
        (
            "put: the third point carries the unreadable value",
            "PUT",
            PUT_PATH,
            put_body(json!([point(0), point(1), point_with("MetricName", json!(7))])),
            unreadable(NUMBER_ARRIVED),
        ),
        (
            "put: an element that is a boolean rather than a point",
            "PUT",
            PUT_PATH,
            put_body(json!([true])),
            unreadable(BOOLEAN_ARRIVED),
        ),
        (
            "put: a key naming no member of the point shape",
            "PUT",
            PUT_PATH,
            put_body(json!([point_with("NotAMember", json!(7))])),
            SERVED,
        ),
    ];

    for (case, method, path, body, expected) in rows {
        let answer = call_as(&router, &caller.access_key_id, method, path, &body).await;
        assert_reads(case, &answer, expected);
    }
}

/// What the SCOPED caller — granted the read action on ONE component only — reads for a body.
enum Decided {
    /// IAM permits the call, so the service answers it itself.
    Permitted(Reads),
    /// IAM refuses the call, naming `resource` — `None` for a request that addresses no
    /// resource of its own, which has none to name.
    Refused(Option<String>),
}

/// RULE: the resource a query references is read out of the ELEMENT against that same item
/// shape, so the IAM decision taken in front of any envelope refusal is taken on the resource
/// the element's `ResourceArn` member carries — and an element that carries none, or that is
/// no object at all, addresses no resource of its own.
#[tokio::test]
async fn the_resource_a_query_references_is_read_out_of_the_element_against_the_item_shape() {
    let router = emulator_with_identity_services();
    let granted = "tc-item-shape-granted";
    let other = "tc-item-shape-other";
    let action = format!("{ACTION_PREFIX}:{GET_OPERATION}");
    // A caller granted the read action on ONE component: what it may do depends entirely on
    // the reference read out of each element.
    let granted_arn = component_arn(granted);
    let scoped = assumed_role(
        &router,
        "smm-item-shape-scoped",
        &[statement("Allow", &[action.as_str()], &granted_arn)],
    )
    .await;
    // And one granted it on every resource, so each body's own answer is visible beside the
    // decision the scoped caller reads for it.
    let every = assumed_role(
        &router,
        "smm-item-shape-every",
        &[statement("Allow", &[action.as_str()], "*")],
    )
    .await;

    // (case, the body as sent, what the scoped caller reads, what the broad caller reads)
    let rows: Vec<(&str, String, Decided, Reads)> = vec![
        (
            "a query referencing the granted component",
            json!({"MetricQueries": [query(granted)]}).to_string(),
            Decided::Permitted(SERVED),
            SERVED,
        ),
        (
            "a query referencing another component",
            json!({"MetricQueries": [query(other)]}).to_string(),
            Decided::Refused(Some(component_arn(other))),
            SERVED,
        ),
        (
            // One body, both passes through the pairing: the reference is read out of the
            // element for the decision, and the element's unreadable value is judged against
            // the same shape for the refusal the permitted caller reads.
            "a query referencing the granted component, carrying an unreadable value",
            json!({"MetricQueries": [query_with(granted, "MetricName", json!(7))]}).to_string(),
            Decided::Permitted(unreadable(NUMBER_ARRIVED)),
            unreadable(NUMBER_ARRIVED),
        ),
        (
            "a query referencing another component, carrying an unreadable value",
            json!({"MetricQueries": [query_with(other, "MetricName", json!(7))]}).to_string(),
            Decided::Refused(Some(component_arn(other))),
            unreadable(NUMBER_ARRIVED),
        ),
        (
            // The reference of the SECOND element is read too, so a batch is permitted only
            // when every element's reference is.
            "a granted query beside one referencing another component",
            json!({"MetricQueries": [query(granted), query(other)]}).to_string(),
            Decided::Refused(Some(component_arn(other))),
            SERVED,
        ),
        (
            // No ResourceArn member in the element: it references nothing, so the decision is
            // taken on the wildcard IAM writes for a request addressing no resource of its own.
            "a query carrying no reference",
            json!({"MetricQueries": [{"MetricName": "loss"}]}).to_string(),
            Decided::Refused(None),
            (200, None),
        ),
        (
            // An element that is no object carries no reference either, exactly as one leaving
            // the member out does.
            "an element that is a number rather than a query",
            json!({"MetricQueries": [7]}).to_string(),
            Decided::Refused(None),
            unreadable(NUMBER_ARRIVED),
        ),
    ];

    for (case, body, scoped_reads, broad_reads) in rows {
        let answer = call_as(&router, &scoped.access_key_id, "POST", GET_PATH, &body).await;
        match scoped_reads {
            Decided::Permitted(expected) => {
                assert_reads(&format!("the scoped caller / {case}"), &answer, expected);
            }
            Decided::Refused(resource) => {
                assert_eq!(
                    answer.status, ACCESS_DENIED_STATUS,
                    "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {} ({:?})",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.error_type.as_deref(),
                    Some(ACCESS_DENIED),
                    "case {case:?}: expected __type {ACCESS_DENIED}, got {:?}",
                    answer.error_type
                );
                assert_eq!(
                    answer.message(),
                    denial(&scoped.arn, GET_OPERATION, resource.as_deref(), false),
                    "case {case:?}: expected IAM's sentence for the resource the element \
                     references, got {:?}",
                    answer.message()
                );
            }
        }

        let answer = call_as(&router, &every.access_key_id, "POST", GET_PATH, &body).await;
        let broad_case = format!("the broadly granted caller / {case}");
        assert_reads(&broad_case, &answer, broad_reads);
    }
}
