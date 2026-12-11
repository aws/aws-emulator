// SPDX-License-Identifier: CC0-1.0

//! What a function the create configures for DURABLE EXECUTION starts at, over HTTP.
//!
//! The RULE pinned here: **`DurableConfig$ExecutionTimeout` is "the maximum time (in seconds)
//! that a durable execution can run before timing out. This timeout applies to the entire
//! durable execution, not individual function invocations"
//! (`smithy_query(query="shape", shape="DurableConfig")`, `@range(min: 1, max: 31622400)`),
//! and the invocations such an execution is made of are its steps — so a durable function
//! whose create states no `Timeout` of its own starts at the span its whole execution may
//! take, held to AWS's published function-timeout quota of 900 seconds, and one whose create
//! states no `LoggingConfig` starts on the structured JSON format, whose two level filters
//! then report their own documented `INFO` default. A function the create does not configure
//! for durable execution starts at the documented 3-second `Timeout` and on the plain-text
//! format. Either member the create STATES is stored as stated, and neither is re-derived
//! afterwards: an update changes exactly the members its own request names, so a later change
//! to the execution timeout leaves the per-invocation timeout and the log format where they
//! stand.**
//!
//! Why it matters to a client: a durable function's steps are invocations, so one created with
//! a per-invocation timeout of three seconds could not run a step of a ten-minute execution at
//! all, and a client that reads the function back to diff it against the desired state sees
//! settings it never asked for. The log format is read the same way, and it is what the
//! runtime delivers records under.
//!
//! The rows span what the rule generalises over: whether the function is configured for
//! durable execution at all, where its execution timeout sits against the published quota
//! (each published bound of the member, a value below the quota, the quota itself and one
//! second past it), and whether the create states a `Timeout` or a `LoggingConfig` of its own.
//! Every row reads the function back through `GetFunctionConfiguration`, so a value that was
//! answered but never stored fails here.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, make_update_due, package_bytes, router_on,
    zip_file, ROLE,
};

/// Where the function operations are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// AWS's published Lambda quota "Function timeout: 900 seconds (15 minutes)", in seconds,
/// which is the ceiling a durable function's own timeout is held to.
const QUOTA_TIMEOUT_SECONDS: i64 = 900;

/// The documented default `Timeout` of a function that runs no durable execution ("The
/// default is 3 seconds").
const DEFAULT_TIMEOUT_SECONDS: i64 = 3;

/// The published bounds of `DurableConfig$ExecutionTimeout` (`@range(min: 1, max: 31622400)`).
const EXECUTION_TIMEOUT_MIN: i64 = 1;
/// See [`EXECUTION_TIMEOUT_MIN`].
const EXECUTION_TIMEOUT_MAX: i64 = 31_622_400;

/// The `LogFormat` values the model's enum declares (`JSON | Text`), the second of which is
/// the documented default.
const LOG_FORMAT_JSON: &str = "JSON";
/// See [`LOG_FORMAT_JSON`].
const LOG_FORMAT_TEXT: &str = "Text";

/// The documented default of `LoggingConfig$ApplicationLogLevel` and
/// `LoggingConfig$SystemLogLevel`, the two filters the JSON format carries.
const LOG_LEVEL_INFO: &str = "INFO";

/// One row: what the create states, and the two settings the created function must then
/// report.
struct Row {
    /// Names the row, and names its function so no two rows share state.
    case: &'static str,
    /// The `DurableConfig` the create states, when it states one.
    durable: Option<Value>,
    /// The `Timeout` the create states, when it states one.
    timeout: Option<i64>,
    /// The `LoggingConfig` the create states, when it states one.
    logging: Option<Value>,
    /// The `Timeout` every read of the function must report.
    expected_timeout: i64,
    /// The `LogFormat` every read of the function must report.
    expected_format: &'static str,
    /// The two level filters every read must report, as `(ApplicationLogLevel,
    /// SystemLogLevel)` — and `None` for the plain-text format, which carries neither.
    expected_levels: Option<(&'static str, &'static str)>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "durable-absent",
            durable: None,
            timeout: None,
            logging: None,
            expected_timeout: DEFAULT_TIMEOUT_SECONDS,
            expected_format: LOG_FORMAT_TEXT,
            expected_levels: None,
        },
        Row {
            case: "durable-absent-timeout-stated",
            durable: None,
            timeout: Some(7),
            logging: None,
            expected_timeout: 7,
            expected_format: LOG_FORMAT_TEXT,
            expected_levels: None,
        },
        Row {
            case: "durable-naming-no-member",
            durable: Some(json!({})),
            timeout: None,
            logging: None,
            expected_timeout: QUOTA_TIMEOUT_SECONDS,
            expected_format: LOG_FORMAT_JSON,
            expected_levels: Some((LOG_LEVEL_INFO, LOG_LEVEL_INFO)),
        },
        Row {
            case: "durable-retention-only",
            durable: Some(json!({ "RetentionPeriodInDays": 3 })),
            timeout: None,
            logging: None,
            expected_timeout: QUOTA_TIMEOUT_SECONDS,
            expected_format: LOG_FORMAT_JSON,
            expected_levels: Some((LOG_LEVEL_INFO, LOG_LEVEL_INFO)),
        },
        Row {
            case: "durable-execution-timeout-at-its-floor",
            durable: Some(json!({ "ExecutionTimeout": EXECUTION_TIMEOUT_MIN })),
            timeout: None,
            logging: None,
            expected_timeout: EXECUTION_TIMEOUT_MIN,
            expected_format: LOG_FORMAT_JSON,
            expected_levels: Some((LOG_LEVEL_INFO, LOG_LEVEL_INFO)),
        },
        Row {
            case: "durable-execution-timeout-below-the-quota",
            durable: Some(json!({ "RetentionPeriodInDays": 3, "ExecutionTimeout": 600 })),
            timeout: None,
            logging: None,
            expected_timeout: 600,
            expected_format: LOG_FORMAT_JSON,
            expected_levels: Some((LOG_LEVEL_INFO, LOG_LEVEL_INFO)),
        },
        Row {
            case: "durable-execution-timeout-at-the-quota",
            durable: Some(json!({ "ExecutionTimeout": QUOTA_TIMEOUT_SECONDS })),
            timeout: None,
            logging: None,
            expected_timeout: QUOTA_TIMEOUT_SECONDS,
            expected_format: LOG_FORMAT_JSON,
            expected_levels: Some((LOG_LEVEL_INFO, LOG_LEVEL_INFO)),
        },
        Row {
            case: "durable-execution-timeout-one-second-past-the-quota",
            durable: Some(json!({ "ExecutionTimeout": QUOTA_TIMEOUT_SECONDS + 1 })),
            timeout: None,
            logging: None,
            expected_timeout: QUOTA_TIMEOUT_SECONDS,
            expected_format: LOG_FORMAT_JSON,
            expected_levels: Some((LOG_LEVEL_INFO, LOG_LEVEL_INFO)),
        },
        Row {
            case: "durable-execution-timeout-at-its-ceiling",
            durable: Some(json!({ "ExecutionTimeout": EXECUTION_TIMEOUT_MAX })),
            timeout: None,
            logging: None,
            expected_timeout: QUOTA_TIMEOUT_SECONDS,
            expected_format: LOG_FORMAT_JSON,
            expected_levels: Some((LOG_LEVEL_INFO, LOG_LEVEL_INFO)),
        },
        Row {
            case: "durable-with-a-stated-timeout",
            durable: Some(json!({ "ExecutionTimeout": 600 })),
            timeout: Some(30),
            logging: None,
            expected_timeout: 30,
            expected_format: LOG_FORMAT_JSON,
            expected_levels: Some((LOG_LEVEL_INFO, LOG_LEVEL_INFO)),
        },
        Row {
            case: "durable-with-a-stated-log-format",
            durable: Some(json!({ "ExecutionTimeout": 600 })),
            timeout: None,
            logging: Some(json!({ "LogFormat": LOG_FORMAT_TEXT })),
            expected_timeout: 600,
            expected_format: LOG_FORMAT_TEXT,
            expected_levels: None,
        },
        Row {
            case: "durable-with-both-members-stated",
            durable: Some(json!({ "ExecutionTimeout": EXECUTION_TIMEOUT_MAX })),
            timeout: Some(QUOTA_TIMEOUT_SECONDS),
            logging: Some(json!({ "LogFormat": LOG_FORMAT_JSON, "SystemLogLevel": "WARN" })),
            expected_timeout: QUOTA_TIMEOUT_SECONDS,
            expected_format: LOG_FORMAT_JSON,
            // The level the create STATED stands, and the one it left out still reports its
            // own documented default.
            expected_levels: Some((LOG_LEVEL_INFO, "WARN")),
        },
    ]
}

/// The create request a row drives, built from the members it states.
fn create_request(row: &Row) -> Value {
    let mut body = json!({
        "FunctionName": row.case,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if let Some(durable) = row.durable.clone() {
        body["DurableConfig"] = durable;
    }
    if let Some(timeout) = row.timeout {
        body["Timeout"] = json!(timeout);
    }
    if let Some(logging) = row.logging.clone() {
        body["LoggingConfig"] = logging;
    }
    body
}

/// `UpdateFunctionConfiguration` on the function `name`, carrying `patch`.
async fn update_configuration(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    patch: &Value,
) -> (u16, Value) {
    let answer = json_call(
        router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        patch,
    )
    .await;
    (answer.status, body_of(&answer.body))
}

/// `GetFunctionConfiguration` on the function `name`.
async fn read_configuration(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
) -> (u16, Value) {
    let answer = json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &Value::Null,
    )
    .await;
    (answer.status, body_of(&answer.body))
}

/// A response body as JSON, with an empty body read as null.
fn body_of(body: &[u8]) -> Value {
    if body.is_empty() {
        return Value::Null;
    }
    serde_json::from_slice(body).unwrap_or_else(|error| {
        panic!(
            "expected a JSON body, got {error}: {}",
            String::from_utf8_lossy(body)
        )
    })
}

/// The member of `body` at `pointer`, or null when it is absent.
fn member(body: &Value, pointer: &str) -> Value {
    body.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// Assert the settings `body` reports are the ones the row says the function holds: its
/// `Timeout`, its `LogFormat`, and the two level filters — `levels` as `(ApplicationLogLevel,
/// SystemLogLevel)` for a function on the structured format, and `None` for one on the
/// plain-text format, which filters by no level at all and so reports neither member.
fn assert_settings(
    case: &str,
    label: &str,
    body: &Value,
    expected_timeout: i64,
    format: &str,
    levels: Option<(&str, &str)>,
) {
    assert_eq!(
        member(body, "/Timeout"),
        json!(expected_timeout),
        "case {case:?}: {label} must report Timeout {expected_timeout}, got {}",
        member(body, "/Timeout")
    );
    assert_eq!(
        member(body, "/LoggingConfig/LogFormat"),
        json!(format),
        "case {case:?}: {label} must report LogFormat {format}, got {}",
        member(body, "/LoggingConfig/LogFormat")
    );
    let (application, system) = (
        member(body, "/LoggingConfig/ApplicationLogLevel"),
        member(body, "/LoggingConfig/SystemLogLevel"),
    );
    match levels {
        Some((expected_application, expected_system)) => {
            assert_eq!(
                (&application, &system),
                (&json!(expected_application), &json!(expected_system)),
                "case {case:?}: {label} must report the level filters \
                 ({expected_application}, {expected_system}), got ({application}, {system})"
            );
        }
        None => {
            assert_eq!(
                (&application, &system),
                (&Value::Null, &Value::Null),
                "case {case:?}: {label} on the plain-text format must report no level filter, \
                 got {application} and {system}"
            );
        }
    }
}

/// RULE: the `Timeout` and the `LoggingConfig` a created function holds are the ones the
/// create stated, else the ones a durable configuration gives it, else the documented
/// defaults — and `GetFunctionConfiguration` reports what was stored.
#[tokio::test]
async fn a_durable_function_starts_at_its_execution_timeout_and_structured_logs() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for row in rows() {
        let case = row.case;
        let created = create_function(&router, &create_request(&row)).await;
        let body = body_of(&created.body);
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreateFunction must succeed, got {} {body}",
            created.status
        );
        assert_settings(
            case,
            "the create's own answer",
            &body,
            row.expected_timeout,
            row.expected_format,
            row.expected_levels,
        );

        // A function is readable while it is still being created; the row brings the
        // activation forward anyway, so the read is of the settled record a caller that
        // waited would see.
        make_activation_due(&engine);
        let (status, read) = read_configuration(&router, case).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetFunctionConfiguration must succeed, got {status} {read}"
        );
        assert_settings(
            case,
            "GetFunctionConfiguration",
            &read,
            row.expected_timeout,
            row.expected_format,
            row.expected_levels,
        );
    }
}

/// RULE (the other half): neither setting is re-derived by an update — a change to the durable
/// execution timeout leaves both where they stand, and an update that STATES them replaces
/// exactly what it named.
#[tokio::test]
async fn an_update_of_the_execution_timeout_leaves_the_started_settings_alone() {
    let case = "a durable function whose execution timeout is raised to its ceiling";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "durable-execution-timeout-raised";
    let created = create_function(
        &router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "DurableConfig": { "RetentionPeriodInDays": 3, "ExecutionTimeout": 600 },
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction must succeed, got {} {}",
        created.status,
        body_of(&created.body)
    );
    make_activation_due(&engine);

    let (status, raised) = update_configuration(
        &router,
        name,
        &json!({ "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT_MAX } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateFunctionConfiguration must succeed, got {status} {raised}"
    );
    assert_eq!(
        member(&raised, "/DurableConfig/ExecutionTimeout"),
        json!(EXECUTION_TIMEOUT_MAX),
        "case {case:?}: the update must store the execution timeout it stated, got {}",
        member(&raised, "/DurableConfig/ExecutionTimeout")
    );
    // The two level filters the structured format carries, each at its own documented
    // default, which is what this function started on.
    let started_levels = Some((LOG_LEVEL_INFO, LOG_LEVEL_INFO));
    assert_settings(
        case,
        "the update's own answer",
        &raised,
        600,
        LOG_FORMAT_JSON,
        started_levels,
    );
    let (status, read) = read_configuration(&router, name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetFunctionConfiguration must succeed, got {status} {read}"
    );
    assert_settings(
        case,
        "GetFunctionConfiguration",
        &read,
        600,
        LOG_FORMAT_JSON,
        started_levels,
    );

    // And an update that STATES the two settings replaces them, which is what makes the rule
    // a default rather than a value the service holds the caller to.
    make_update_due(&engine);
    let (status, restated) = update_configuration(
        &router,
        name,
        &json!({ "Timeout": 30, "LoggingConfig": { "LogFormat": LOG_FORMAT_TEXT } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the restating update must succeed, got {status} {restated}"
    );
    assert_settings(
        case,
        "the restating update's answer",
        &restated,
        30,
        LOG_FORMAT_TEXT,
        None,
    );
    let (status, read) = read_configuration(&router, name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetFunctionConfiguration must succeed, got {status} {read}"
    );
    assert_settings(case, "the read after it", &read, 30, LOG_FORMAT_TEXT, None);
}
