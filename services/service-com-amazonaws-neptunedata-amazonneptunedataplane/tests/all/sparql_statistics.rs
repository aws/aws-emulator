// SPDX-License-Identifier: CC0-1.0

//! The RDF (SPARQL) statistics endpoints end to end over HTTP: `ManageSparqlStatistics`,
//! `GetSparqlStatistics` and `DeleteSparqlStatistics`, every one of them bound to
//! `/sparql/statistics`.
//!
//! The rule under test: every operation the model binds to a route is served by this service
//! and answers one of that operation's own modelled outcomes, computed from the state the
//! service holds — never the unrouted channel's HTTP 501 `NotImplemented`, which no
//! statistics operation models. For this route family that state is the ONE statistics record
//! the engine keeps for the RDF reading of its data: a management call starts it and sets it
//! (an autocompute mode persists on it, a `refresh` records a generation run whose counts are
//! the characteristic sets of that reading), the read answers from it, and the delete removes
//! it — so a read with no record behind it is the modelled `StatisticsNotAvailableException`,
//! a delete that found nothing answers 204 instead of 200, and the property-graph family's
//! own record is untouched by any of it.
//!
//! The tables below span what the rule generalises over: which operation of the family is
//! called and by which method, which mode a management call names, how many and which calls
//! precede a delete, how often a delete is repeated, which family a delete was made on, and —
//! for a run's counts — how many subjects the graph holds, which predicates they carry and
//! whether two subjects share a set of them.
//!
//! Every case goes through the router, so it exercises routing, deserialization, the handler,
//! the persisted state and serialization — the same path a client takes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_neptunedata_amazonneptunedataplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service. `neptune-db` is neptunedata's sigv4
/// signing name, and it is what routes a request to this service.
const SIGNED_FOR_NEPTUNE_DB: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/neptune-db/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The route every RDF (SPARQL) statistics operation is reached at.
/// Source: smithy_query(query="digest") — the `http` binding of `GetSparqlStatistics`,
/// `ManageSparqlStatistics` and `DeleteSparqlStatistics`.
const SPARQL_STATISTICS: &str = "/sparql/statistics";

/// The route the property-graph statistics operations are reached at, which this suite uses
/// only to show that the two families keep their own record.
/// Source: smithy_query(query="digest") — the `http` binding of the three property-graph
/// statistics operations.
const PROPERTYGRAPH_STATISTICS: &str = "/propertygraph/statistics";

/// The route a query is executed on (`ExecuteOpenCypherQuery`), which this suite uses to put
/// data in the graph a generation run counts.
/// Source: smithy_query(query="digest") — the `http` binding of `ExecuteOpenCypherQuery`.
const OPEN_CYPHER: &str = "/opencypher";

/// The three values the model's `StatisticsAutoGenerationMode` enum carries, spelled out here
/// rather than imported so a wrong spelling in a handler fails this test.
/// Source: smithy_query(query="shape", shape="StatisticsAutoGenerationMode").
const DISABLE_AUTO_COMPUTE: &str = "disableAutoCompute";
const ENABLE_AUTO_COMPUTE: &str = "enableAutoCompute";
const REFRESH: &str = "refresh";

/// `Statistics$statisticsId` when no run has produced statistics: "A value of -1 indicates
/// that no statistics have been generated".
const NO_STATISTICS: &str = "-1";

/// The error code the framework's unrouted channel answers an absent route with, and the
/// status it carries. No statistics operation models either, so neither may ever reach a
/// client on this route.
const UNROUTED_CODE: &str = "NotImplemented";
const UNROUTED_STATUS: u16 = 501;

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`) without its shape namespace, or the empty string on a
    /// success.
    fn error_code(&self) -> &str {
        self.body["__type"]
            .as_str()
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
    }

    fn payload(&self) -> &Value {
        &self.body["payload"]
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "neptune-db.us-east-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_NEPTUNE_DB);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// Assert one answer came from the service rather than from the unrouted channel.
fn assert_served(case: &str, answer: &Answer) {
    assert_ne!(
        answer.status, UNROUTED_STATUS,
        "case {case:?}: the route must be served, got HTTP {} with body {:?}",
        answer.status, answer.body
    );
    assert_ne!(
        answer.error_code(),
        UNROUTED_CODE,
        "case {case:?}: {UNROUTED_CODE} is not a modelled error of this operation, got {:?}",
        answer.body
    );
}

/// Read the RDF statistics.
async fn read(router: &MultiServiceRouter) -> Answer {
    call(router, "GET", SPARQL_STATISTICS, None).await
}

/// Make a management call on the RDF statistics in `mode`.
async fn manage(router: &MultiServiceRouter, mode: &str) -> Answer {
    call(
        router,
        "POST",
        SPARQL_STATISTICS,
        Some(json!({ "mode": mode })),
    )
    .await
}

/// Delete the RDF statistics.
async fn delete(router: &MultiServiceRouter) -> Answer {
    call(router, "DELETE", SPARQL_STATISTICS, None).await
}

/// Put `statements` in the graph a generation run counts.
async fn seed(router: &MultiServiceRouter, statements: &[&str]) {
    for statement in statements {
        let answer = call(
            router,
            "POST",
            OPEN_CYPHER,
            Some(json!({ "query": statement })),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "the seed statement {statement:?} must be answered, got {} with body {:?}",
            answer.status, answer.body
        );
    }
}

/// One request on the RDF statistics route, and the modelled outcome it has on an engine that
/// holds no statistics record yet.
#[derive(Debug, Clone, Copy)]
struct FamilyCall {
    case: &'static str,
    method: &'static str,
    /// The `mode` a management call carries; `None` for a request with no body.
    mode: Option<&'static str>,
    /// The HTTP status the operation answers on an engine with no record behind it.
    status: u16,
    /// The modelled error code it answers there, or the empty string for a success.
    code: &'static str,
}

/// Every request the model binds to this route: the read, the delete, and a management call
/// in each mode the `StatisticsAutoGenerationMode` enum carries.
const FAMILY_CALLS: &[FamilyCall] = &[
    FamilyCall {
        case: "the read",
        method: "GET",
        mode: None,
        // A read with no record behind it has no statistics to report.
        status: 400,
        code: "StatisticsNotAvailableException",
    },
    FamilyCall {
        case: "the delete",
        method: "DELETE",
        mode: None,
        // "204 if there were no statistics to delete".
        status: 204,
        code: "",
    },
    FamilyCall {
        case: "the refresh",
        method: "POST",
        mode: Some(REFRESH),
        status: 200,
        code: "",
    },
    FamilyCall {
        case: "the enableAutoCompute",
        method: "POST",
        mode: Some(ENABLE_AUTO_COMPUTE),
        status: 200,
        code: "",
    },
    FamilyCall {
        case: "the disableAutoCompute",
        method: "POST",
        mode: Some(DISABLE_AUTO_COMPUTE),
        status: 200,
        code: "",
    },
];

/// RULE: every operation the model binds to the RDF statistics route is served by this
/// service and answers one of its own modelled outcomes — the unrouted channel's
/// `NotImplemented` reaches a client on none of them, whatever the graph holds.
#[tokio::test]
async fn every_request_on_the_rdf_statistics_route_is_served() {
    // The graph the request is made against: empty, and holding data a run can count. Neither
    // changes which operation serves the route.
    let graphs: [(&str, &[&str]); 2] = [
        ("an empty graph", &[]),
        (
            "a graph holding data",
            &["CREATE (:Person {name: 'Alice'})"],
        ),
    ];
    for (graph, statements) in graphs {
        for request in FAMILY_CALLS {
            let router = emulator();
            seed(&router, statements).await;
            let case = format!("{} against {graph}", request.case);
            let body = request.mode.map(|mode| json!({ "mode": mode }));
            let answer = call(&router, request.method, SPARQL_STATISTICS, body).await;
            assert_served(&case, &answer);
            assert_eq!(
                answer.status, request.status,
                "case {case:?}: expected HTTP {}, got {} with body {:?}",
                request.status, answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                request.code,
                "case {case:?}: expected the modelled {:?}, got {:?}",
                request.code,
                answer.body
            );
        }
    }
}

/// One graph, and the characteristic sets of its RDF reading: one signature per distinct SET
/// of predicates a subject carries (a label is an `rdf:type` statement), one instance per
/// subject, and a predicate counted once by name across the graph.
#[derive(Debug, Clone, Copy)]
struct GraphCase {
    case: &'static str,
    statements: &'static [&'static str],
    signature_count: i64,
    instance_count: i64,
    predicate_count: i64,
}

/// The rows span the shape of the counted graph: one subject, two subjects sharing a set of
/// predicates, and two subjects carrying different ones.
const GRAPH_CASES: &[GraphCase] = &[
    GraphCase {
        case: "one subject",
        statements: &["CREATE (:Person {name: 'Alice'})"],
        // {name, rdf:type}: one set, one subject, two predicates.
        signature_count: 1,
        instance_count: 1,
        predicate_count: 2,
    },
    GraphCase {
        case: "two subjects carrying the same predicates",
        statements: &[
            "CREATE (:Person {name: 'Alice'})",
            "CREATE (:Person {name: 'Bob'})",
        ],
        // One set {name, rdf:type} both subjects match, two subjects, two predicates.
        signature_count: 1,
        instance_count: 2,
        predicate_count: 2,
    },
    GraphCase {
        case: "two subjects carrying different predicates",
        statements: &[
            "CREATE (:Person {name: 'Alice'})",
            "CREATE (:City {population: 7})",
        ],
        // {name, rdf:type} and {population, rdf:type}: two sets, two subjects, and the three
        // distinct predicates name, population and rdf:type.
        signature_count: 2,
        instance_count: 2,
        predicate_count: 3,
    },
];

/// RULE: the read answers from the record a management call wrote, so a run this route
/// recorded is read back through this same route — and the record is what the delete removes,
/// which the read says afterwards.
#[tokio::test]
async fn a_recorded_run_is_read_back_and_then_deleted() {
    for graph in GRAPH_CASES {
        let router = emulator();
        seed(&router, graph.statements).await;

        let refreshed = manage(&router, REFRESH).await;
        assert_served(graph.case, &refreshed);
        assert_eq!(
            refreshed.status, 200,
            "case {:?}: a refresh must be served, got {} with body {:?}",
            graph.case, refreshed.status, refreshed.body
        );
        let statistics_id = refreshed.payload()["statisticsId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !statistics_id.is_empty() && statistics_id != NO_STATISTICS,
            "case {:?}: a run must report the id it was recorded under, got {:?}",
            graph.case,
            refreshed.body
        );

        // The round trip: the read reports that run, and the counts of the RDF reading of the
        // graph the run counted.
        let answered = read(&router).await;
        assert_served(graph.case, &answered);
        assert_eq!(
            answered.status, 200,
            "case {:?}: the recorded statistics must be reported, got {} with body {:?}",
            graph.case, answered.status, answered.body
        );
        assert_eq!(
            answered.payload()["statisticsId"].as_str(),
            Some(statistics_id.as_str()),
            "case {:?}: expected the id of the run that was recorded, got {:?}",
            graph.case,
            answered.payload()["statisticsId"]
        );
        assert_eq!(
            answered.payload()["active"].as_bool(),
            Some(true),
            "case {:?}: a run has produced statistics, so they are in use, got {:?}",
            graph.case,
            answered.payload()["active"]
        );
        for (member, expected) in [
            ("signatureCount", graph.signature_count),
            ("instanceCount", graph.instance_count),
            ("predicateCount", graph.predicate_count),
        ] {
            let counted = answered.payload()["signatureInfo"][member].as_i64();
            assert_eq!(
                counted,
                Some(expected),
                "case {:?}: expected signatureInfo.{member} {expected}, got {counted:?}",
                graph.case
            );
        }

        // The delete removes the record the read answered from, and says what it left behind.
        let deleted = delete(&router).await;
        assert_served(graph.case, &deleted);
        assert_eq!(
            deleted.status, 200,
            "case {:?}: a delete that found statistics answers 200, got {} with body {:?}",
            graph.case, deleted.status, deleted.body
        );
        assert_eq!(
            deleted.payload()["active"].as_bool(),
            Some(false),
            "case {:?}: the delete left no statistics in use, got {:?}",
            graph.case,
            deleted.body
        );
        assert_eq!(
            deleted.payload()["statisticsId"].as_str(),
            Some(NO_STATISTICS),
            "case {:?}: the delete left no generation run occurring, got {:?}",
            graph.case,
            deleted.body
        );

        let afterwards = read(&router).await;
        assert_served(graph.case, &afterwards);
        assert_eq!(
            afterwards.error_code(),
            "StatisticsNotAvailableException",
            "case {:?}: a read after a delete has no record to answer from, got {:?}",
            graph.case,
            afterwards.body
        );
    }
}

/// RULE: the delete removes whatever statistics state the engine holds and is `@idempotent`,
/// so what it answers follows from what it found — 200 where there was a record, 204 where
/// there was none — and repeating it changes nothing.
#[tokio::test]
async fn the_delete_answers_from_what_it_found_and_repeats_without_change() {
    // The calls that precede the delete, and whether they leave a record for it to remove: a
    // management call in any mode starts the record, so only an untouched engine has none.
    let rows: &[(&str, &[&str], bool)] = &[
        ("no management call at all", &[], false),
        ("one run", &[REFRESH], true),
        ("two runs", &[REFRESH, REFRESH], true),
        ("automatic generation turned on", &[ENABLE_AUTO_COMPUTE], true),
        (
            "automatic generation turned off",
            &[DISABLE_AUTO_COMPUTE],
            true,
        ),
        (
            "a run between the two modes",
            &[DISABLE_AUTO_COMPUTE, REFRESH, ENABLE_AUTO_COMPUTE],
            true,
        ),
    ];
    for (case, modes, has_record) in rows {
        let router = emulator();
        seed(&router, &["CREATE (:Person {name: 'Alice'})"]).await;
        for mode in *modes {
            let answer = manage(&router, mode).await;
            assert_served(case, &answer);
            assert_eq!(
                answer.status, 200,
                "case {case:?}: mode {mode:?} must be served, got {} with body {:?}",
                answer.status, answer.body
            );
        }

        let first = delete(&router).await;
        assert_served(case, &first);
        let expected = if *has_record { 200 } else { 204 };
        assert_eq!(
            first.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} with body {:?}",
            first.status, first.body
        );
        if !*has_record {
            assert!(
                first.payload().is_null(),
                "case {case:?}: a delete that found nothing describes no deletion, got {:?}",
                first.body
            );
        }

        // Repeating it: there is nothing left to remove, however many times it is asked.
        for round in 2..=3u32 {
            let again = delete(&router).await;
            assert_served(case, &again);
            assert_eq!(
                again.status, 204,
                "case {case:?} / delete #{round}: nothing is left to delete, got {} with \
                 body {:?}",
                again.status, again.body
            );
            assert!(
                again.payload().is_null(),
                "case {case:?} / delete #{round}: a delete that found nothing describes no \
                 deletion, got {:?}",
                again.body
            );
        }
    }
}

/// RULE: each statistics family keeps the record of its own reading of the data, so a delete
/// on one family's route leaves the other family's record to report.
#[tokio::test]
async fn a_delete_on_one_family_leaves_the_other_familys_record() {
    let rows = [
        ("the RDF delete", SPARQL_STATISTICS, PROPERTYGRAPH_STATISTICS),
        (
            "the property-graph delete",
            PROPERTYGRAPH_STATISTICS,
            SPARQL_STATISTICS,
        ),
    ];
    for (case, deleted_route, surviving_route) in rows {
        let router = emulator();
        seed(&router, &["CREATE (:Person {name: 'Alice'})"]).await;

        // A run on each family: one snapshot of the one stored graph, counted for each
        // reading of it.
        for route in [deleted_route, surviving_route] {
            let refreshed = call(&router, "POST", route, Some(json!({ "mode": REFRESH }))).await;
            assert_served(case, &refreshed);
            assert_eq!(
                refreshed.status, 200,
                "case {case:?}: a refresh on {route} must be served, got {} with body {:?}",
                refreshed.status, refreshed.body
            );
        }
        let surviving_id = call(&router, "GET", surviving_route, None)
            .await
            .payload()["statisticsId"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        let answer = call(&router, "DELETE", deleted_route, None).await;
        assert_served(case, &answer);
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a delete that found statistics answers 200, got {} with body {:?}",
            answer.status, answer.body
        );

        let deleted = call(&router, "GET", deleted_route, None).await;
        assert_eq!(
            deleted.error_code(),
            "StatisticsNotAvailableException",
            "case {case:?}: {deleted_route} has no record left to answer from, got {:?}",
            deleted.body
        );
        let surviving = call(&router, "GET", surviving_route, None).await;
        assert_eq!(
            surviving.status, 200,
            "case {case:?}: {surviving_route} keeps its own record, got {} with body {:?}",
            surviving.status, surviving.body
        );
        assert_eq!(
            surviving.payload()["statisticsId"].as_str(),
            Some(surviving_id.as_str()),
            "case {case:?}: {surviving_route} must still report its own run, got {:?}",
            surviving.payload()["statisticsId"]
        );
    }
}
