// SPDX-License-Identifier: CC0-1.0

//! End to end: the Apache Airflow SECRETS BACKEND a workflow's `Environment` configures, the
//! names that map may carry, and how a collection past its own bound is refused.
//!
//! Three rules, each over a table of inputs:
//!
//! 1. A run resolves each Apache Airflow variable its tasks look up through the secrets
//!    backend the version it executes configures — a `GetSecretValue` for the secret the
//!    backend's `variables_prefix` and `sep` address — and falls back to the value the
//!    version's own `Environment` carries for that name; the resolution is made PER RUN, so a
//!    value that changes in Secrets Manager reaches the next run with no `UpdateWorkflow`.
//!    `Environment$Variables` documents `AIRFLOW__WORKERS__SECRETS_BACKEND` ("the secrets
//!    backend class that workers use") and `AIRFLOW__WORKERS__SECRETS_BACKEND_KWARGS` ("the
//!    keyword arguments for the secrets backend, as a JSON string") as the settings that
//!    configure it (`smithy_query(query="shape", shape="Environment")`).
//! 2. A name `Environment$Variables` reserves — "names that start with `AWS_` or `AIRFLOW__`
//!    are reserved", minus the three secrets backend settings the member documents as
//!    exceptions — is refused with the modelled `ValidationException` at HTTP 400, and the
//!    refused workflow is not created.
//! 3. A COLLECTION outside its modelled `@length` is refused with the constraint sentence
//!    quoting the collection itself: the entries or the elements that were sent, not how many
//!    of them there were.
//!
//! The suite mounts MWAA Serverless, Amazon S3 (a definition is an object a version
//! snapshots) and Secrets Manager (which HOLDS the values a backend lookup reads) on one
//! shared engine, so a value a task sees exists only because that service served it.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_mwaaserverless_amazonmwaaserverless::state::airflow_variables::{
    RESERVED_VARIABLE_NAMES, SECRETS_BACKEND_KEY, SECRETS_BACKEND_KWARGS_KEY,
    SECRETS_MANAGER_BACKEND_CLASS,
};
use service_com_amazonaws_mwaaserverless_amazonmwaaserverless::state::workflow_execution::XCOM_RETURN_VALUE_KEY;
use service_com_amazonaws_mwaaserverless_amazonmwaaserverless::state::{
    MAX_TAGS_PER_RESOURCE, RUN_STATUS_FAILED, RUN_STATUS_SUCCESS,
};

use crate::run_execution_outcome::{instances_by_task, read_task_instance, run_to_completion};
use crate::workflow_definition_snapshot::{call, create_bucket, stage, BUCKET, REGION};
use crate::workflow_lifecycle::role_arn;

/// The most entries `Environment$Variables` admits (`@length(0..50)`,
/// `smithy_query(query="shape", shape="EnvironmentVariablesMap")`).
const MAX_ENVIRONMENT_VARIABLES: usize = 50;

/// MWAA Serverless, Amazon S3 and Secrets Manager on ONE shared engine, exactly as
/// `core/router/src/lib.rs` mounts every service.
pub(crate) fn secrets_backend_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_mwaaserverless_amazonmwaaserverless::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(engine),
    );
    router
}

/// Call one Secrets Manager operation over that service's own `awsJson1_1` wire.
async fn secrets(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://secretsmanager.{REGION}.amazonaws.com/"))
        .header("host", format!("secretsmanager.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("secretsmanager.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20240101/{REGION}/secretsmanager/\
                 aws4_request, SignedHeaders=host, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Secrets Manager request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Hands out a `ClientRequestToken` no other write in this suite uses.
///
/// A raw HTTP write to Secrets Manager has to carry one: "if you generate a raw HTTP request
/// to the Secrets Manager service endpoint, then you must generate a ClientRequestToken and
/// include it in the request" (`CreateSecretRequest$ClientRequestToken`).
static TOKENS: AtomicU64 = AtomicU64::new(0);

/// A fresh token of the length a UUID-type value has.
fn fresh_token() -> String {
    let unique = TOKENS.fetch_add(1, Ordering::Relaxed);
    let mut token = format!("token-{unique}-");
    while token.len() < 36 {
        token.push('x');
    }
    token
}

/// Store `value` under the secret `name`, through Secrets Manager's own `CreateSecret`.
pub(crate) async fn create_secret(router: &MultiServiceRouter, name: &str, value: &str) {
    let (status, created) = secrets(
        router,
        "CreateSecret",
        json!({
            "Name": name,
            "SecretString": value,
            "ClientRequestToken": fresh_token(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: the secret must be created, got {status} {created:?}"
    );
}

/// The `Environment` a row configures: the two secrets backend settings plus whatever
/// variables the row carries itself.
pub(crate) fn environment(kwargs: &str, variables: &[(&str, &str)]) -> Value {
    let mut map = serde_json::Map::new();
    map.insert(
        SECRETS_BACKEND_KEY.to_string(),
        json!(SECRETS_MANAGER_BACKEND_CLASS),
    );
    map.insert(SECRETS_BACKEND_KWARGS_KEY.to_string(), json!(kwargs));
    for (name, value) in variables {
        map.insert((*name).to_string(), json!(value));
    }
    json!({"Variables": Value::Object(map)})
}

/// Create a workflow whose definition is the object at `key`, carrying `environment`, and
/// answer its ARN.
pub(crate) async fn create_workflow_with_environment(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    environment: Value,
) -> String {
    let (status, created) = call(
        router,
        "CreateWorkflow",
        json!({
            "Name": name,
            "DefinitionS3Location": {"Bucket": BUCKET, "ObjectKey": key},
            "RoleArn": role_arn(),
            "Environment": environment,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: the workflow must be created, got {status} {created:?}"
    );
    created["WorkflowArn"]
        .as_str()
        .expect("a created workflow has an ARN")
        .to_string()
}

/// A one-task definition whose task succeeds only when the Apache Airflow variable `name`
/// resolves to `expected`.
fn comparing_definition(name: &str, expected: &str) -> String {
    format!("tasks:\n  - id: check\n    operator: BashOperator\n    bash_command: test \"{{{{ var.value.{name} }}}}\" = \"{expected}\"\n")
}

/// Start one run of `arn` and answer its `RunId`.
pub(crate) async fn start_run(router: &MultiServiceRouter, arn: &str, case: &str) -> String {
    let (status, started) = call(router, "StartWorkflowRun", json!({"WorkflowArn": arn})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected StartWorkflowRun to succeed, got {status} {started:?}"
    );
    started["RunId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a started run has a RunId"))
        .to_string()
}

/// The `RunState` a settled run of `arn` reports.
pub(crate) async fn run_state(
    router: &MultiServiceRouter,
    arn: &str,
    run_id: &str,
    case: &str,
) -> String {
    let report = run_to_completion(router, arn, run_id, case).await;
    report["RunDetail"]["RunState"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One row of the backend table: what the store holds, how the backend is configured, what
/// the task compares the variable against, and the state the run must therefore reach.
struct BackendRow {
    case: &'static str,
    /// The secret the row stores, as `(the name it is stored under, the value)`, with
    /// `{stem}` standing for the row's own prefix stem; `None` for a row whose name the
    /// store holds nothing for.
    stored: Option<(&'static str, &'static str)>,
    /// The keyword arguments the backend is configured with, with `{stem}` standing for the
    /// row's own prefix stem.
    kwargs: &'static str,
    /// The variables the row's `Environment` carries beside the two backend settings.
    variables: &'static [(&'static str, &'static str)],
    /// What the task compares `{{ var.value.tag }}` against.
    expected: &'static str,
    /// The `RunState` the run must finish in.
    state: &'static str,
}

/// RULE: a run resolves the Apache Airflow variable a task looks up through the configured
/// secrets backend, and falls back to the value its `Environment` carries for that name.
///
/// The rows differ along where the value comes from (the store, the environment), along how
/// the backend addresses the secret (a configured prefix, the backend's own default prefix, a
/// configured separator), and along whether the lookup is made at all (a name the lookup
/// pattern excludes). One row compares against a value NOTHING serves, so a run that reaches
/// `SUCCESS` cannot be doing so without reading the value.
#[tokio::test]
async fn a_task_reads_the_variable_the_configured_secrets_backend_serves() {
    let router = secrets_backend_router();
    create_bucket(&router).await;

    let rows: &[BackendRow] = &[
        BackendRow {
            case: "the stored secret reaches the task",
            stored: Some(("{stem}/variables/tag", "from-the-store")),
            kwargs: "{\"variables_prefix\":\"{stem}/variables\"}",
            variables: &[],
            expected: "from-the-store",
            state: RUN_STATUS_SUCCESS,
        },
        BackendRow {
            case: "a task comparing against another value does not succeed",
            stored: Some(("{stem}/variables/tag", "from-the-store")),
            kwargs: "{\"variables_prefix\":\"{stem}/variables\"}",
            variables: &[],
            expected: "something-else",
            state: RUN_STATUS_FAILED,
        },
        BackendRow {
            case: "a name the store holds nothing for falls back to the environment value",
            stored: None,
            kwargs: "{\"variables_prefix\":\"{stem}/variables\"}",
            variables: &[("tag", "from-the-environment")],
            expected: "from-the-environment",
            state: RUN_STATUS_SUCCESS,
        },
        BackendRow {
            case: "a name the lookup pattern excludes is not read from the store",
            stored: Some(("{stem}/variables/tag", "from-the-store")),
            kwargs: "{\"variables_prefix\":\"{stem}/variables\",\"variables_lookup_pattern\":\"^other\"}",
            variables: &[("tag", "from-the-environment")],
            expected: "from-the-environment",
            state: RUN_STATUS_SUCCESS,
        },
        BackendRow {
            case: "no prefix configured, so the backend's own default",
            stored: Some(("airflow/variables/tag", "from-the-default-prefix")),
            kwargs: "{}",
            variables: &[],
            expected: "from-the-default-prefix",
            state: RUN_STATUS_SUCCESS,
        },
        BackendRow {
            case: "a configured separator",
            stored: Some(("{stem}-tag", "from-the-separator")),
            kwargs: "{\"variables_prefix\":\"{stem}\",\"sep\":\"-\"}",
            variables: &[],
            expected: "from-the-separator",
            state: RUN_STATUS_SUCCESS,
        },
    ];

    // Every row is set up and STARTED first, so the runs overlap on the one clock rather
    // than being waited for one after another.
    let mut started: Vec<(&BackendRow, String, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let stem = format!("stem{index}");
        if let Some((name, value)) = row.stored {
            create_secret(&router, &name.replace("{stem}", &stem), value).await;
        }
        let key = format!("definition-{index}.yaml");
        stage(
            &router,
            &key,
            comparing_definition("tag", row.expected).as_bytes(),
        )
        .await;
        let arn = create_workflow_with_environment(
            &router,
            &format!("backend{index}"),
            &key,
            environment(&row.kwargs.replace("{stem}", &stem), row.variables),
        )
        .await;
        let run_id = start_run(&router, &arn, row.case).await;
        started.push((row, arn, run_id));
    }

    for (row, arn, run_id) in started {
        let state = run_state(&router, &arn, &run_id, row.case).await;
        assert_eq!(
            state, row.state,
            "case {:?}: expected the run to finish {:?}, got {state:?}",
            row.case, row.state
        );
    }
}

/// RULE: the VALUE the backend served is the one the task's execution read: an execution that
/// completed pushes the last line its program wrote to the cross-task exchange, so a task that
/// echoes its variable reports exactly the value the store holds.
#[tokio::test]
async fn the_value_the_backend_served_is_what_the_task_read() {
    let router = secrets_backend_router();
    create_bucket(&router).await;

    let value = "the-value-the-store-holds";
    create_secret(&router, "echoing/variables/tag", value).await;
    let key = "echoing.yaml";
    stage(
        &router,
        key,
        b"tasks:\n  - id: echo_tag\n    operator: BashOperator\n    bash_command: echo \"{{ var.value.tag }}\"\n",
    )
    .await;
    let arn = create_workflow_with_environment(
        &router,
        "echoing",
        key,
        environment("{\"variables_prefix\":\"echoing/variables\"}", &[]),
    )
    .await;

    let case = "a task that echoes the variable the backend serves";
    let run_id = start_run(&router, &arn, case).await;
    let state = run_state(&router, &arn, &run_id, case).await;
    assert_eq!(
        state, RUN_STATUS_SUCCESS,
        "case {case:?}: expected the run to finish {RUN_STATUS_SUCCESS:?}, got {state:?}"
    );

    let instances = instances_by_task(&router, &arn, &run_id, case).await;
    let instance = instances
        .get("echo_tag")
        .unwrap_or_else(|| panic!("case {case:?}: the run executed the declared task"));
    let read = read_task_instance(&router, &arn, &run_id, instance, case).await;
    let pushed = read["Xcom"][XCOM_RETURN_VALUE_KEY].as_str();
    assert_eq!(
        pushed,
        Some(value),
        "case {case:?}: expected the execution to have read {value:?}, got {:?}",
        read["Xcom"]
    );
}

/// RULE: the backend is read PER RUN, so a value that changes in the store reaches the next
/// run of the same, unchanged workflow.
#[tokio::test]
async fn an_updated_secret_reaches_the_next_run_with_no_workflow_update() {
    let router = secrets_backend_router();
    create_bucket(&router).await;

    let secret = "rotating/variables/tag";
    create_secret(&router, secret, "first-value").await;
    // The task succeeds only on the SECOND value, so the first run cannot succeed and the
    // second cannot fail for any reason but the value it read.
    let key = "rotating.yaml";
    stage(&router, key, comparing_definition("tag", "second-value").as_bytes()).await;
    let arn = create_workflow_with_environment(
        &router,
        "rotating",
        key,
        environment("{\"variables_prefix\":\"rotating/variables\"}", &[]),
    )
    .await;

    let first = start_run(&router, &arn, "the value before the change").await;
    let state = run_state(&router, &arn, &first, "the value before the change").await;
    assert_eq!(
        state, RUN_STATUS_FAILED,
        "case \"the value before the change\": expected the run to read the stored value and \
         finish {RUN_STATUS_FAILED:?}, got {state:?}"
    );

    let (status, put) = secrets(
        &router,
        "PutSecretValue",
        json!({
            "SecretId": secret,
            "SecretString": "second-value",
            "ClientRequestToken": fresh_token(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the stored value must be replaceable, got {status} {put:?}"
    );

    let second = start_run(&router, &arn, "the value after the change").await;
    let state = run_state(&router, &arn, &second, "the value after the change").await;
    assert_eq!(
        state, RUN_STATUS_SUCCESS,
        "case \"the value after the change\": expected the next run to read the new value and \
         finish {RUN_STATUS_SUCCESS:?} with no UpdateWorkflow, got {state:?}"
    );
}

/// The sentence a reserved variable name is refused with, for the names `refused` lists.
fn reserved_keys_message(refused: &[&str]) -> String {
    format!(
        "Environment contains reserved keys: [{}]. Keys starting with 'AWS_' or 'AIRFLOW__' \
         are reserved, except for secrets backend configuration. The following keys are also \
         reserved: [{}].",
        refused.join(", "),
        RESERVED_VARIABLE_NAMES.join(", ")
    )
}

/// One row of the reserved-name table: the case, the variables the row's `Environment`
/// carries beside the two backend settings, and the names the refusal must list.
struct ReservedRow {
    case: &'static str,
    variables: &'static [(&'static str, &'static str)],
    refused: &'static [&'static str],
}

/// RULE: a reserved variable name is refused with the modelled `ValidationException` at HTTP
/// 400, and nothing is created — while the three secrets backend settings the member
/// documents as exceptions are served.
///
/// The rows differ along WHICH rule the name breaks: each reserved prefix, a second secrets
/// backend setting under one of them, a name on the service's own reserved list, and more
/// than one offending name in the one request.
#[tokio::test]
async fn a_reserved_environment_variable_name_is_refused_and_creates_nothing() {
    let router = secrets_backend_router();
    create_bucket(&router).await;
    let key = "reserved.yaml";
    stage(&router, key, b"tasks:\n  - id: only\n").await;

    // The control: a workflow carrying only the two supported secrets backend settings is
    // created, so the refusals below are not a blanket one.
    let control = create_workflow_with_environment(
        &router,
        "control",
        key,
        environment("{\"variables_prefix\":\"control/variables\"}", &[]),
    )
    .await;

    let rows: &[ReservedRow] = &[
        ReservedRow {
            case: "a second secrets backend setting under the reserved prefix",
            variables: &[(
                "AIRFLOW__SECRETS__BACKEND",
                "airflow.providers.amazon.aws.secrets.systems_manager.SystemsManagerParameterStoreBackend",
            )],
            refused: &["AIRFLOW__SECRETS__BACKEND"],
        },
        ReservedRow {
            case: "a name under the AWS_ prefix",
            variables: &[("AWS_REGION", "us-west-2")],
            refused: &["AWS_REGION"],
        },
        ReservedRow {
            case: "a name on the service's own reserved list",
            variables: &[("PYTHONPATH", "/opt")],
            refused: &["PYTHONPATH"],
        },
        ReservedRow {
            case: "two offending names in one request",
            variables: &[("AWS_PROFILE", "default"), ("AIRFLOW__CORE__PARALLELISM", "4")],
            refused: &["AIRFLOW__CORE__PARALLELISM", "AWS_PROFILE"],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let ReservedRow {
            case,
            variables,
            refused,
        } = row;
        let name = format!("refused{index}");
        let (status, answered) = call(
            &router,
            "CreateWorkflow",
            json!({
                "Name": name,
                "DefinitionS3Location": {"Bucket": BUCKET, "ObjectKey": key},
                "RoleArn": role_arn(),
                "Environment": environment("{}", variables),
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {answered:?}"
        );
        assert_eq!(
            answered["__type"].as_str(),
            Some("ValidationException"),
            "case {case:?}: expected a ValidationException, got {answered:?}"
        );
        let expected = reserved_keys_message(refused);
        assert_eq!(
            answered["Message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {:?}",
            answered["Message"]
        );

        // Nothing was created: the refused name is not one this account holds.
        let (status, listed) = call(&router, "ListWorkflows", json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListWorkflows to succeed, got {status} {listed:?}"
        );
        let names: Vec<String> = listed["Workflows"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| entry["Name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            !names.contains(&name),
            "case {case:?}: a refused create must store nothing, got {names:?}"
        );
        assert!(
            names.iter().any(|held| held == "control"),
            "case {case:?}: the control workflow must still be held, got {names:?}"
        );

        // The same rule on the other operation that accepts the member: an update carrying
        // the name is refused too, and appends no version.
        let (status, refusal) = call(
            &router,
            "UpdateWorkflow",
            json!({
                "WorkflowArn": control,
                "DefinitionS3Location": {"Bucket": BUCKET, "ObjectKey": key},
                "RoleArn": role_arn(),
                "Environment": environment("{}", variables),
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected UpdateWorkflow to refuse the same name, got {status} \
             {refusal:?}"
        );
        assert_eq!(
            refusal["Message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected UpdateWorkflow to state {expected:?}, got {:?}",
            refusal["Message"]
        );
    }
}

/// `count` environment variables, including the two secrets backend settings — which count
/// toward the member's own entry bound like any other name.
fn variables_of(count: usize) -> Value {
    let mut map = serde_json::Map::new();
    map.insert(
        SECRETS_BACKEND_KEY.to_string(),
        json!(SECRETS_MANAGER_BACKEND_CLASS),
    );
    map.insert(
        SECRETS_BACKEND_KWARGS_KEY.to_string(),
        json!("{\"variables_prefix\":\"counted/variables\"}"),
    );
    for index in 0..count.saturating_sub(map.len()) {
        map.insert(format!("VAR_{index}"), json!(format!("value-{index}")));
    }
    Value::Object(map)
}

/// The map `variables` as this service echoes it in a constraint message: `name=value`
/// entries in one total order, wrapped in braces.
fn echoed_map(variables: &Value) -> String {
    let entries: BTreeMap<&str, &str> = variables
        .as_object()
        .expect("the row carries a map")
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str().unwrap_or_default()))
        .collect();
    let rendered: Vec<String> = entries
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// RULE: a collection outside its modelled `@length` is refused with the constraint sentence
/// quoting the COLLECTION — the entries or elements that were sent — rather than a count of
/// them.
///
/// The rows differ along the KIND of collection (a map inside a nested structure, a top-level
/// map, a list), along which bound is crossed (one past a maximum, one short of a minimum) and
/// along the operation that carries it. A collection AT its bound is served, so the refusals
/// are not a blanket one.
#[tokio::test]
async fn a_collection_outside_its_bound_is_refused_with_the_collection_echoed() {
    let router = secrets_backend_router();
    create_bucket(&router).await;
    let key = "counted.yaml";
    stage(&router, key, b"tasks:\n  - id: only\n").await;

    // One past `EnvironmentVariablesMap`'s maximum of 50 entries, the two secrets backend
    // settings among them.
    let variables = variables_of(MAX_ENVIRONMENT_VARIABLES + 1);
    // One past `Tags`' maximum of 50 entries.
    let mut tags = serde_json::Map::new();
    for index in 0..=MAX_TAGS_PER_RESOURCE {
        tags.insert(format!("key{index}"), json!(format!("v{index}")));
    }
    let tags = Value::Object(tags);

    // (case, operation, body, the path the clause names, the value it quotes, the requirement)
    let rows: Vec<(&str, &str, Value, &str, String, String)> = vec![
        (
            "Environment.Variables one past its maximum of 50 entries",
            "CreateWorkflow",
            json!({
                "Name": "tooManyVariables",
                "DefinitionS3Location": {"Bucket": BUCKET, "ObjectKey": key},
                "RoleArn": role_arn(),
                "Environment": {"Variables": variables.clone()},
            }),
            "environment.variables",
            echoed_map(&variables),
            format!("Member must have length less than or equal to {MAX_ENVIRONMENT_VARIABLES}"),
        ),
        (
            "Tags one past its maximum of 50 entries",
            "CreateWorkflow",
            json!({
                "Name": "tooManyTags",
                "DefinitionS3Location": {"Bucket": BUCKET, "ObjectKey": key},
                "RoleArn": role_arn(),
                "Tags": tags.clone(),
            }),
            "tags",
            echoed_map(&tags),
            format!("Member must have length less than or equal to {MAX_TAGS_PER_RESOURCE}"),
        ),
        (
            "TagKeys empty, one short of its minimum of 1 element",
            "UntagResource",
            json!({
                "ResourceArn": "arn:aws:airflow-serverless:us-west-2:000000000000:workflow/counted-0123456789",
                "TagKeys": Value::Array(Vec::new()),
            }),
            "tagKeys",
            "[]".to_string(),
            "Member must have length greater than or equal to 1".to_string(),
        ),
    ];

    for (case, operation, body, path, quoted, requirement) in rows {
        let (status, answered) = call(&router, operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {answered:?}"
        );
        let expected = format!(
            "1 validation error detected: Value '{quoted}' at '{path}' failed to satisfy \
             constraint: {requirement}"
        );
        assert_eq!(
            answered["Message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {:?}",
            answered["Message"]
        );
    }

    // A map AT the bound is served, which is what makes the refusals above about the bound.
    let (status, created) = call(
        &router,
        "CreateWorkflow",
        json!({
            "Name": "atTheBound",
            "DefinitionS3Location": {"Bucket": BUCKET, "ObjectKey": key},
            "RoleArn": role_arn(),
            "Environment": {"Variables": variables_of(MAX_ENVIRONMENT_VARIABLES)},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"Environment.Variables at its maximum of 50 entries\": expected the create to \
         succeed, got {status} {created:?}"
    );
}
