// SPDX-License-Identifier: CC0-1.0

//! How LONG a SageMaker resource reference `BatchGetMetrics` resolves may be.
//!
//! RULE: a reference longer than this service resolves one
//! (`MAX_RESOURCE_ARN_CHARS` characters, which is the width of a name this store keys a
//! series by plus the room a reference spends addressing it) resolves nothing this store
//! could hold, so it refuses the WHOLE call exactly as a reference outside the member's
//! modelled expression does — `400 ValidationException` with the one constant sentence —
//! while a reference at or below that length is served, answering the query it belongs to
//! positionally.
//!
//! The bound is on the reference's CHARACTERS, which is what a Smithy `@length` over a
//! string counts, so the rows below exercise it in single-byte and in three-byte characters
//! alike, at the bound, one past it, and far past it — including the member's own modelled
//! maximum and one past that, both of which are past this bound.
//!
//! A reference the bound admits still has to be addressable: the longest name the ingest
//! side stores is written and read back through a reference of that name here, so the two
//! widths cannot drift apart into accepting a point no query can reach.
//!
//! Every test drives the real wire path (`MultiServiceRouter::dispatch` with a restJson1
//! request).

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::ops::batch_get_metrics::{
    INVALID_RESOURCE_ARN_CODE, INVALID_RESOURCE_ARN_MESSAGE, MAX_RESOURCE_ARN_CHARS,
};
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::state::MAX_NAME_BYTES;
use service_com_amazonaws_sagemakermetrics_sagemakermetricsservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// Everything a trial-component reference spends on addressing the name that follows it.
const ARN_PREFIX: &str = "arn:aws:sagemaker:us-east-1:123456789012:experiment-trial-component/";

/// One emulator with this service mounted on a single shared engine, exactly as the router
/// mounts it in production.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are the framework's business and are not what this suite pins.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What one call answered: the status, the restJson1 error code and the parsed body.
struct Answer {
    status: u16,
    error_type: Option<String>,
    body: Value,
}

impl Answer {
    /// The `message` member of an error body, or the empty string for a success body.
    fn message(&self) -> &str {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
    }
}

/// Dispatch one restJson1 request.
async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: &Value) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://metrics.sagemaker.us-east-1.amazonaws.com{path}"
        ))
        .header("host", "metrics.sagemaker.us-east-1.amazonaws.com")
        .header("content-type", "application/json")
        // The SigV4 credential scope is how the router picks the service; the signature
        // itself is not verified here (authentication is off above).
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20261129/us-east-1/sagemaker/aws4_request, \
             SignedHeaders=host, Signature=not-verified",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("serialize the request body"),
        ))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{method} {path}: response body is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    Answer {
        status,
        error_type: parsed
            .get("__type")
            .and_then(Value::as_str)
            .map(str::to_string),
        body: parsed,
    }
}

/// A well-formed trial-component reference of exactly `chars` characters, padded with
/// repetitions of `filler` — every one of which the modelled expression admits, so length is
/// the only thing that can refuse it.
fn reference_of(chars: usize, filler: char) -> String {
    let prefix_chars = ARN_PREFIX.chars().count();
    assert!(
        chars >= prefix_chars,
        "a reference of {chars} characters cannot carry the prefix"
    );
    let mut reference = String::from(ARN_PREFIX);
    reference.extend(std::iter::repeat_n(filler, chars - prefix_chars));
    reference
}

/// One `MetricQuery` over `resource_arn`, every other member well inside its constraints.
fn query(resource_arn: &str, metric_name: &str) -> Value {
    json!({
        "MetricName": metric_name,
        "ResourceArn": resource_arn,
        "MetricStat": "Last",
        "Period": "IterationNumber",
        "XAxisType": "IterationNumber",
    })
}

/// `POST /BatchGetMetrics` over `queries`.
async fn get_metrics(router: &MultiServiceRouter, queries: Vec<Value>) -> Answer {
    call(
        router,
        "POST",
        "/BatchGetMetrics",
        &json!({ "MetricQueries": queries }),
    )
    .await
}

/// RULE: the length of a reference decides whether the WHOLE call is refused — at the bound
/// it is served, past the bound it is refused with the one constant sentence — whatever
/// characters the reference is made of and whatever else the batch carries.
#[tokio::test]
async fn a_reference_past_the_length_this_service_resolves_refuses_the_whole_call() {
    let router = emulator();
    // A reference of the same prefix and form, far inside every bound: the sibling query in
    // each batch, which must be served when the batch is served and answered with nothing
    // when the batch is refused.
    let short = reference_of(228, 'a');

    // (case, the reference's character count, the character it is padded with, served)
    let rows: Vec<(&str, usize, char, bool)> = vec![
        ("a short reference", 228, 'a', true),
        ("at the bound", MAX_RESOURCE_ARN_CHARS, 'a', true),
        ("one character past the bound", MAX_RESOURCE_ARN_CHARS + 1, 'a', false),
        ("far past the bound", 1_601, 'a', false),
        // `SageMakerResourceArn` is modelled `@length 0..2048`: this bound sits below that
        // maximum, so the maximum itself and one past it are both refused.
        ("at the member's modelled maximum", 2_048, 'a', false),
        ("one character past the modelled maximum", 2_049, 'a', false),
        // The bound counts characters, not bytes: the same counts in three-byte characters
        // are answered the same way.
        ("multi-byte at the bound", MAX_RESOURCE_ARN_CHARS, '\u{640d}', true),
        (
            "multi-byte one character past the bound",
            MAX_RESOURCE_ARN_CHARS + 1,
            '\u{640d}',
            false,
        ),
    ];

    for (case, chars, filler, served) in rows {
        let reference = reference_of(chars, filler);
        assert_eq!(
            reference.chars().count(),
            chars,
            "case {case:?}: the row's reference is {chars} characters long"
        );
        // The same reference alone, and beside a short one, at either position: neither the
        // position nor the batch's size changes the answer.
        let layouts: Vec<(&str, Vec<Value>)> = vec![
            ("alone", vec![query(&reference, "loss")]),
            (
                "before a short reference",
                vec![query(&reference, "loss"), query(&short, "loss")],
            ),
            (
                "after a short reference",
                vec![query(&short, "loss"), query(&reference, "loss")],
            ),
        ];
        for (layout, queries) in layouts {
            let expected_results = queries.len();
            let answer = get_metrics(&router, queries).await;
            if served {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}/{layout}: a reference within the bound is served, got {} \
                     ({:?})",
                    answer.status, answer.body
                );
                let results = answer.body["MetricQueryResults"]
                    .as_array()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}/{layout}: expected results, got {:?}", answer.body)
                    });
                assert_eq!(
                    results.len(),
                    expected_results,
                    "case {case:?}/{layout}: expected one result per query, got {results:?}"
                );
                for (index, result) in results.iter().enumerate() {
                    assert_eq!(
                        (
                            result["Status"].as_str(),
                            result["XAxisValues"].as_array().map(Vec::len),
                            result["MetricValues"].as_array().map(Vec::len),
                        ),
                        (Some("Complete"), Some(0), Some(0)),
                        "case {case:?}/{layout}: query {index} names a series nothing was \
                         stored under, got {result:?}"
                    );
                }
            } else {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}/{layout}: a reference past the bound refuses the whole \
                     call, got {} ({:?})",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.error_type.as_deref(),
                    Some(INVALID_RESOURCE_ARN_CODE),
                    "case {case:?}/{layout}: expected __type {INVALID_RESOURCE_ARN_CODE}, got \
                     {:?}",
                    answer.error_type
                );
                assert_eq!(
                    answer.message(),
                    INVALID_RESOURCE_ARN_MESSAGE,
                    "case {case:?}/{layout}: expected the one constant sentence, got {:?}",
                    answer.message()
                );
                // The sentence states only that the reference is not one: no length, no
                // bound and nothing of the submitted value is quoted back.
                for leak in [
                    MAX_RESOURCE_ARN_CHARS.to_string(),
                    chars.to_string(),
                    ARN_PREFIX.to_string(),
                ] {
                    assert!(
                        !answer.message().contains(&leak),
                        "case {case:?}/{layout}: the message must not carry {leak:?}, got {:?}",
                        answer.message()
                    );
                }
                assert!(
                    answer.body.get("MetricQueryResults").is_none(),
                    "case {case:?}/{layout}: a refused call answers no result at all, got {:?}",
                    answer.body
                );
            }
        }
    }
}

/// RULE (the half that keeps the two widths reconciled): every name the ingest side accepts
/// is addressable, so the longest one it stores reads back through a reference of that name
/// — which is a reference the length bound admits.
#[tokio::test]
async fn the_longest_name_this_store_accepts_is_addressable_by_a_reference() {
    let router = emulator();
    let longest_name = "c".repeat(MAX_NAME_BYTES);
    let reference = format!("{ARN_PREFIX}{longest_name}");
    assert!(
        reference.chars().count() <= MAX_RESOURCE_ARN_CHARS,
        "the longest name this store holds has to fit a reference this service resolves: \
         {} characters against {MAX_RESOURCE_ARN_CHARS}",
        reference.chars().count()
    );

    let answer = call(
        &router,
        "PUT",
        "/BatchPutMetrics",
        &json!({
            "TrialComponentName": longest_name,
            "MetricData": [{
                "MetricName": "loss",
                "Timestamp": crate::ingestion_window::recent_epoch_second(),
                "Step": 3,
                "Value": 2.5,
            }],
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "the longest name this store holds is ingested under, got {} ({:?})",
        answer.status, answer.body
    );
    assert_eq!(
        answer.body["Errors"].as_array().map(Vec::len),
        Some(0),
        "nothing is reported for a point under the longest name, got {:?}",
        answer.body["Errors"]
    );

    let answer = get_metrics(&router, vec![query(&reference, "loss")]).await;
    assert_eq!(
        answer.status, 200,
        "a reference carrying that name is resolved, got {} ({:?})",
        answer.status, answer.body
    );
    let result = &answer.body["MetricQueryResults"][0];
    assert_eq!(
        (
            result["Status"].as_str(),
            result["XAxisValues"].as_array().cloned(),
        ),
        (Some("Complete"), Some(vec![json!(3)])),
        "the point stored under the longest name reads back through its own reference, got \
         {result:?}"
    );
}
