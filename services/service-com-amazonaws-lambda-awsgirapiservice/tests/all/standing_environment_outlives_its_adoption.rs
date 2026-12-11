// SPDX-License-Identifier: CC0-1.0

//! The EXECUTION ENVIRONMENT this process keeps standing ahead of the next invocation, and
//! what happens to it once one is taken.
//!
//! The rule under test: **the half of an execution environment that reads no function's
//! configuration is this emulator's own work, stood up ahead of the invocation that needs one,
//! and the pool that keeps those is REFILLED as it is drawn from — so an invocation that needs
//! an environment of its own is served in one that was already standing, whether it is the
//! first invocation after a create or a later one this process was given no create to stand an
//! environment up in.**
//!
//! The sibling suites [`crate::pre_provisioned_execution_environments`] and
//! [`crate::chain_latency_probe`] pin the FIRST half of that — the create's own provisioning
//! window standing one up — for a caller's `Invoke` and for a mapping's own delivery. What only
//! this suite reaches is what the pool does AFTERWARDS: a pool filled by provisionings alone is
//! empty from the first invocation that takes its blank until some function is created or
//! changed again, so an invocation arriving in between pays for an interpreter on its own path.
//! The rows below are two invocations that each need an environment of their own, with no
//! create and no update between them, which is exactly that gap.
//!
//! Nothing here asserts a SPAN: what is read is WHICH environment served each invocation
//! ([`warm_pool::adopted_blanks`], [`warm_pool::joined_blank_builds`]) and what the handler
//! answered, both of which are facts rather than timings, and every wait is on a condition with
//! a generous deadline.
//!
//! The suite RUNS handlers, so it takes this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::execution::warm_pool;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call, router_on};
use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::synchronous_invoke_run::package;

/// Where the function operations of this suite are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The execution role the function names. IAM holds no role under it here, which is a role
/// provisioned out of band as far as this service is concerned, so the create is served.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/standing-environment";

/// The runtime and handler of the function, which is the interpreter this pool stands
/// environments up for.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The handler: it answers a value out of the event, so a row only passes if the run really
/// happened in whatever environment served it.
const SOURCE: &str = "def lambda_handler(event, context):\n    return {\"echo\": event[\"probe\"]}\n";

/// How long a row waits for the pool to have an environment standing, and how often it looks.
/// Generous: standing one up is this process's own work on a host shared with the rest of this
/// test target, and nothing here asserts how long it took.
const STANDS_WITHIN: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// Wait until this process has a blank execution environment STANDING, which is what the next
/// invocation that needs one adopts.
///
/// The condition is STRICTLY that one stands, which is why this is not
/// [`crate::first_run_joins_its_environment_build`]'s own wait or
/// [`crate::pre_provisioned_execution_environments`]'s: those are satisfied by one having been
/// SERVED as well, because their rule is about what a run did not do, while the rule here is
/// that the pool holds one again once an invocation has taken one.
async fn stands_ready(case: &str) {
    let give_up = Instant::now() + STANDS_WITHIN;
    loop {
        let standing = warm_pool::standing_blanks();
        if standing > 0 {
            return;
        }
        assert!(
            Instant::now() < give_up,
            "case {case:?}: expected this process to keep an execution environment standing for \
             the next invocation that needs one, got {standing} standing"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One invocation of `reference` (optionally at `qualifier`), answering what it was served by:
/// how many standing environments had been adopted and how many invocations had been handed to
/// a build still in flight, before and after it, and the answer itself.
async fn invoked(
    router: &MultiServiceRouter,
    case: &str,
    reference: &str,
    qualifier: Option<&str>,
) -> (u64, u64, Value) {
    let query = qualifier.map_or_else(String::new, |value| format!("?Qualifier={value}"));
    let adopted_before = warm_pool::adopted_blanks();
    let joined_before = warm_pool::joined_blank_builds();
    let answered = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{reference}/invocations{query}"),
        &json!({ "probe": case }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected the invocation to be served, got {} {}",
        answered.status,
        answered.text()
    );
    assert_eq!(
        answered.header("x-amz-function-error"),
        None,
        "case {case:?}: expected the handler to run to completion, got {}",
        answered.text()
    );
    (
        warm_pool::adopted_blanks().saturating_sub(adopted_before),
        warm_pool::joined_blank_builds().saturating_sub(joined_before),
        answered.json(),
    )
}

/// Create the function this suite invokes, out of [`SOURCE`].
async fn given_function(router: &MultiServiceRouter, case: &str, name: &str) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Code": { "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(SOURCE)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction to answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(router, case, name).await;
}

/// RULE: every invocation that needs an execution environment of its own is served in one that
/// was already standing, because the pool is refilled as it is drawn from — the invocation
/// after a create included, and one this process was given no create to stand an environment up
/// in included.
#[tokio::test]
async fn an_invocation_that_needs_an_environment_finds_one_standing() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "standing-environment-probe";
    given_function(&router, "setup", function).await;

    // ROW 1: the first invocation of the created function. The create's own provisioning asked
    // for an environment, so one stands for it.
    let case = "the first invocation after a create";
    stands_ready(case).await;
    let (adopted, joined, answered) = invoked(&router, case, function, None).await;
    assert_eq!(
        (adopted, joined),
        (1, 0),
        "case {case:?}: expected the invocation to adopt an environment that was already \
         standing, got {adopted} adopted and {joined} handed to a build in flight"
    );
    assert_eq!(
        answered["echo"],
        json!(case),
        "case {case:?}: expected the handler's own value, got {answered}"
    );

    // ROW 2: an invocation of a PUBLISHED VERSION, which is an environment of its own and which
    // no create or update stood one up for — only the refill after row 1 took one can have.
    let published = call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/versions"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "case {case:?}: expected PublishVersion to answer 201, got {} {}",
        published.status,
        published.text()
    );
    let version = published.string("Version").unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the publish to report the version, got {}",
            published.text()
        )
    });
    let case = "an invocation with no create or update since the last one";
    stands_ready(case).await;
    let (adopted, joined, answered) = invoked(&router, case, function, Some(&version)).await;
    assert_eq!(
        (adopted, joined),
        (1, 0),
        "case {case:?}: expected the invocation to adopt an environment that was already \
         standing, got {adopted} adopted and {joined} handed to a build in flight"
    );
    assert_eq!(
        answered["echo"],
        json!(case),
        "case {case:?}: expected the handler's own value, got {answered}"
    );

    // And the pool is standing again for whatever arrives next.
    stands_ready("the pool after both invocations").await;
}
