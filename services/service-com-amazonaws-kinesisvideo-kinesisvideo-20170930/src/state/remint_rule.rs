// SPDX-License-Identifier: CC0-1.0

//! Coverage for the ONE statement of the record re-mint rule this store owns:
//! [`super::ComAmazonawsKinesisvideoKinesisvideo20170930State::remint_stream_version`]
//! and its channel twin
//! [`super::ComAmazonawsKinesisvideoKinesisvideo20170930State::remint_channel_version`].
//!
//! RULE: a write of a stored record re-mints that record's `Version` — "when you update a
//! stream, Kinesis Video Streams assigns a new version number" — so the token the
//! record's own read reports after the write is a fresh one, and the token the writer
//! quoted is a stale read from then on.
//!
//! The rule is driven through an operation of EACH index — `UpdateDataRetention` for a
//! stream, `UpdateSignalingChannel` for a signaling channel, the two writers that used to
//! spell the re-mint out beside the helper — so what is exercised is the path a client
//! takes: each case reads the token back through that record's own `Describe` and then
//! hands the pre-write token back as `CurrentVersion`, which a writer that re-minted some
//! other way, or not at all, would still serve.
//!
//! It lives beside the helper it pins rather than in the crate's integration target,
//! because the helper, not one operation, is what it is about.

use std::sync::Arc;
use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

/// The emulator endpoint every call below addresses.
const ENDPOINT_HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// The `Status` a write of a stored record is served in, from [`super::STATUS_ACTIVE`].
const ACTIVE: &str = "ACTIVE";

/// How often a poll looks again. Short enough that a case does not sit on a settled
/// record, and nothing is asserted about it.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long a poll keeps looking before it gives up. Generous on purpose: the activation
/// span is not what this test asserts, only a bound a hung store trips.
const ACTIVATION_DEADLINE: Duration = Duration::from_secs(60);

/// A router carrying only this service, over its own engine, with request authentication
/// off so a case can send an unsigned-but-scoped request.
fn harness() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// POST one restJson1 call and return its status and parsed JSON body.
async fn call(
    router: &MultiServiceRouter,
    path: &str,
    body: serde_json::Value,
) -> (u16, serde_json::Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{ENDPOINT_HOST}{path}"))
        .header("host", ENDPOINT_HOST)
        .header("content-type", "application/json")
        // The SigV4 credential scope routes the request and names its region; the
        // signature itself is not checked here.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/kinesisvideo/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(&response.into_body()).unwrap_or(serde_json::Value::Null);
    (status, parsed)
}

/// The wire error code of a failure body (`__type`), with any Smithy namespace stripped.
fn error_code(body: &serde_json::Value) -> String {
    body.get("__type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The string member `name` of `value`.
fn text(case: &str, value: &serde_json::Value, name: &str) -> String {
    value
        .get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no string {name:?} in {value:?}"))
        .to_string()
}

/// The integer member `name` of `value`.
fn number(case: &str, value: &serde_json::Value, name: &str) -> i64 {
    value
        .get(name)
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| panic!("case {case:?}: no integer {name:?} in {value:?}"))
}

/// The `StreamInfo` `DescribeStream` projects for `name`.
async fn stream_info(router: &MultiServiceRouter, name: &str) -> serde_json::Value {
    let (status, body) = call(
        router,
        "/describeStream",
        serde_json::json!({ "StreamName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case describe stream {name:?}: expected HTTP 200, got {status} with {body:?}"
    );
    body.get("StreamInfo")
        .cloned()
        .unwrap_or_else(|| panic!("case describe stream {name:?}: no StreamInfo in {body:?}"))
}

/// The `ChannelInfo` `DescribeSignalingChannel` projects for `name`.
async fn channel_info(router: &MultiServiceRouter, name: &str) -> serde_json::Value {
    let (status, body) = call(
        router,
        "/describeSignalingChannel",
        serde_json::json!({ "ChannelName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case describe channel {name:?}: expected HTTP 200, got {status} with {body:?}"
    );
    body.get("ChannelInfo")
        .cloned()
        .unwrap_or_else(|| panic!("case describe channel {name:?}: no ChannelInfo in {body:?}"))
}

/// Look at the record's own read until it reports [`ACTIVE`], the status a write of a
/// stored record is served in.
///
/// The CONDITION is what this waits on rather than a stretch of the clock, so a loaded
/// host only takes longer; the deadline is a hung-store bound, not a timing assertion.
async fn poll_until_active(router: &MultiServiceRouter, record: Record<'_>) {
    let deadline = Instant::now() + ACTIVATION_DEADLINE;
    loop {
        let (info, member) = match record {
            Record::Stream(name) => (stream_info(router, name).await, "Status"),
            Record::Channel(name) => (channel_info(router, name).await, "ChannelStatus"),
        };
        let status = info
            .get(member)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        if status == ACTIVE {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {record:?}: never reached {ACTIVE}, last status {status:?} in {info:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Which index a record belongs to, so one poll serves both.
#[derive(Debug, Clone, Copy)]
enum Record<'a> {
    /// A stream, by its `StreamName`.
    Stream(&'a str),
    /// A signaling channel, by its `ChannelName`.
    Channel(&'a str),
}

/// `Version`'s modelled `@length` bounds, from
/// `smithy_query(query="shape", shape="Version")`.
const MIN_LENGTH: usize = 1;
/// See [`MIN_LENGTH`].
const MAX_LENGTH: usize = 64;

/// Assert one re-minted token still satisfies the modelled `Version` shape — `@length`
/// 1..64 over `@pattern` `^[a-zA-Z0-9]+$` — so the re-mint hands back a token the next
/// caller can quote.
fn assert_modeled_token(case: &str, token: &str) {
    assert!(
        token.chars().all(|symbol| symbol.is_ascii_alphanumeric()),
        "case {case:?}: a token must satisfy ^[a-zA-Z0-9]+$, got {token:?}"
    );
    let length = token.chars().count();
    assert!(
        (MIN_LENGTH..=MAX_LENGTH).contains(&length),
        "case {case:?}: expected a length within {MIN_LENGTH}..={MAX_LENGTH}, got {length} in \
         {token:?}"
    );
}

/// RULE: a write of a stored record re-mints that record's `Version`, on both indexes —
/// driven through `UpdateDataRetention` for a stream and `UpdateSignalingChannel` for a
/// signaling channel, so each writer's own path reaches the one re-mint.
#[tokio::test]
async fn a_write_remints_the_record_s_version_on_both_indexes() {
    let router = harness();
    let stream = "remint-rule-stream";
    let channel = "remint-rule-channel";

    // Both records are created before either is waited on, so their activation spans
    // overlap instead of running one after the other.
    let (status, body) = call(
        &router,
        "/createStream",
        serde_json::json!({ "StreamName": stream, "DataRetentionInHours": 24 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case create stream: expected HTTP 200, got {status} with {body:?}"
    );
    let (status, body) = call(
        &router,
        "/createSignalingChannel",
        serde_json::json!({
            "ChannelName": channel,
            "SingleMasterConfiguration": { "MessageTtlSeconds": 60 }
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case create channel: expected HTTP 200, got {status} with {body:?}"
    );
    let channel_arn = text("create channel", &body, "ChannelARN");
    poll_until_active(&router, Record::Stream(stream)).await;
    poll_until_active(&router, Record::Channel(channel)).await;

    // The stream's writer: the retention moves, and the token the read reported before
    // the write is replaced by a fresh one.
    let case = "UpdateDataRetention on a stream";
    let info = stream_info(&router, stream).await;
    let quoted = text(case, &info, "Version");
    let retained = number(case, &info, "DataRetentionInHours");
    let change = 6_i64;
    let (status, body) = call(
        &router,
        "/updateDataRetention",
        serde_json::json!({
            "StreamName": stream,
            "CurrentVersion": &quoted,
            "Operation": super::INCREASE_DATA_RETENTION,
            "DataRetentionChangeInHours": change,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {body:?}"
    );
    let info = stream_info(&router, stream).await;
    let reminted = text(case, &info, "Version");
    let stored = number(case, &info, "DataRetentionInHours");
    assert_eq!(
        stored,
        retained + change,
        "case {case:?}: expected the write to leave {} hours, got {stored}",
        retained + change
    );
    assert_modeled_token(case, &reminted);
    assert_ne!(
        reminted, quoted,
        "case {case:?}: the write must re-mint the token, still {reminted:?}"
    );
    // The re-mint reached the ONE record the version guard compares against, so the
    // token the writer quoted is now a stale read.
    let (status, body) = call(
        &router,
        "/updateDataRetention",
        serde_json::json!({
            "StreamName": stream,
            "CurrentVersion": &quoted,
            "Operation": super::INCREASE_DATA_RETENTION,
            "DataRetentionChangeInHours": change,
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "VersionMismatchException"),
        "case {case:?}: the pre-write token must be stale, got {status} with {body:?}"
    );

    // The channel's writer carries the same rule over the other index.
    let case = "UpdateSignalingChannel on a signaling channel";
    let info = channel_info(&router, channel).await;
    let quoted = text(case, &info, "Version");
    // Inside `MessageTtlSeconds`' modelled `@range` 5..120, and not the window the
    // create left, so the write is observable in its own right.
    let window = 45_i64;
    let configuration = serde_json::json!({ "MessageTtlSeconds": window });
    let (status, body) = call(
        &router,
        "/updateSignalingChannel",
        serde_json::json!({
            "ChannelARN": &channel_arn,
            "CurrentVersion": &quoted,
            "SingleMasterConfiguration": configuration.clone(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {body:?}"
    );
    let info = channel_info(&router, channel).await;
    let reminted = text(case, &info, "Version");
    let stored = info
        .get("SingleMasterConfiguration")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no SingleMasterConfiguration in {info:?}"));
    assert_eq!(
        number(case, &stored, "MessageTtlSeconds"),
        window,
        "case {case:?}: expected the write to leave a {window}s window, got {stored:?}"
    );
    assert_modeled_token(case, &reminted);
    assert_ne!(
        reminted, quoted,
        "case {case:?}: the write must re-mint the token, still {reminted:?}"
    );
    // The write left the channel `UPDATING`, and the version guard is read after the
    // status gate, so the stale-token refusal is asked for once the record is back in
    // the status a write is served in.
    poll_until_active(&router, Record::Channel(channel)).await;
    let (status, body) = call(
        &router,
        "/updateSignalingChannel",
        serde_json::json!({
            "ChannelARN": &channel_arn,
            "CurrentVersion": &quoted,
            "SingleMasterConfiguration": configuration,
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "VersionMismatchException"),
        "case {case:?}: the pre-write token must be stale, got {status} with {body:?}"
    );
}
