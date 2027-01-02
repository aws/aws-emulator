// SPDX-License-Identifier: CC0-1.0

//! End to end: the Apache Airflow CONNECTIONS a workflow run's tasks read, resolved through
//! the Secrets Manager secrets backend the version's `Environment` configures.
//!
//! The rule under test: a run resolves each connection its tasks read exactly as it resolves
//! a variable, because it is the same backend — a `GetSecretValue` for the secret that
//! backend's `connections_prefix` and `sep` address, an identifier its
//! `connections_lookup_pattern` excludes never requested from the store at all, and a
//! connection the store serves nothing for falling back to the one the version's own
//! `Environment` carries under the `AIRFLOW_CONN_<ID>` name an Apache Airflow deployment
//! stores a connection in. The FIELDS a task's template then reads off it
//! (`{{ conn.<id>.<field> }}`) are the ones that stored value states, in either of the two
//! forms a connection is stored in (a URI, a JSON document).
//!
//! `Environment$Variables` documents `AIRFLOW__WORKERS__SECRETS_BACKEND` ("The secrets
//! backend class that workers use") and `AIRFLOW__WORKERS__SECRETS_BACKEND_KWARGS` ("The
//! keyword arguments for the secrets backend, as a JSON string") as the settings that
//! configure that backend (`smithy_query(query="shape", shape="Environment")`), and
//! `WorkflowRunDetail$RunState` is "The current execution state of the workflow run" — so a
//! task whose command succeeds only when the connection resolved to the expected value, and
//! the state its run therefore finishes in, is what observes the rule end to end.
//!
//! The suite mounts MWAA Serverless, Amazon S3 and Secrets Manager on one shared engine
//! (`crate::airflow_secrets_backend`), so a value a task sees exists only because Secrets
//! Manager served it.

use serde_json::Value;

use service_com_amazonaws_mwaaserverless_amazonmwaaserverless::state::RUN_STATUS_SUCCESS;

use crate::airflow_secrets_backend::{
    create_secret, create_workflow_with_environment, environment, run_state,
    secrets_backend_router, start_run,
};
use crate::workflow_definition_snapshot::{create_bucket, stage};

/// One row of the connection table: what the store holds, how the backend is configured, what
/// the version's own `Environment` carries, and the field the task compares — with `{stem}`
/// standing for the row's own prefix stem wherever it appears.
struct ConnectionRow {
    case: &'static str,
    /// The secret the row stores, as `(the name it is stored under, the value)`; `None` for a
    /// row whose connection the store holds nothing for.
    stored: Option<(&'static str, &'static str)>,
    /// The keyword arguments the backend is configured with.
    kwargs: &'static str,
    /// The variables the row's `Environment` carries beside the two backend settings.
    variables: &'static [(&'static str, &'static str)],
    /// The template text the task's command carries, delimiters and all.
    reads: &'static str,
    /// What that text has to render as for the task to succeed.
    expected: &'static str,
}

/// A one-task definition whose task succeeds only when `reads` renders as `expected`.
fn comparing_definition(reads: &str, expected: &str) -> String {
    format!(
        "tasks:\n  - id: read_connection\n    operator: BashOperator\n    bash_command: test \
         \"{reads}\" = \"{expected}\"\n"
    )
}

/// RULE: a run reads a connection through the configured secrets backend under its
/// `connections_prefix`, does not request an identifier the `connections_lookup_pattern`
/// excludes, and otherwise falls back to the connection its `Environment` carries under
/// `AIRFLOW_CONN_<ID>`.
///
/// The rows differ along what the rule generalises over: where the connection comes from (the
/// store, the environment), how the backend addresses it (a configured prefix, the backend's
/// own default prefix, a configured separator), the FORM it is stored in (a URI, a JSON
/// document), the FIELD the task reads off it (host, login, port, schema, the identifier
/// itself), and whether the lookup is made at all (an identifier the pattern excludes, and
/// one the pattern only matches inside rather than at its start). Every row whose connection
/// the store holds has the environment carry a DIFFERENT value for it, so which of the two
/// the task read is observable.
#[tokio::test]
async fn a_task_reads_the_connection_the_configured_secrets_backend_serves() {
    let router = secrets_backend_router();
    create_bucket(&router).await;

    let rows: &[ConnectionRow] = &[
        ConnectionRow {
            case: "the stored connection reaches the task",
            stored: Some((
                "{stem}/connections/warehouse",
                "postgres://reader:secret@db.internal:5432/analytics",
            )),
            kwargs: "{\"connections_prefix\":\"{stem}/connections\"}",
            variables: &[("AIRFLOW_CONN_WAREHOUSE", "postgres://env.internal/envdb")],
            reads: "{{ conn.warehouse.host }}",
            expected: "db.internal",
        },
        ConnectionRow {
            case: "the login the same stored connection carries",
            stored: Some((
                "{stem}/connections/warehouse",
                "postgres://reader:secret@db.internal:5432/analytics",
            )),
            kwargs: "{\"connections_prefix\":\"{stem}/connections\"}",
            variables: &[],
            reads: "{{ conn.warehouse.login }}",
            expected: "reader",
        },
        ConnectionRow {
            case: "the port and schema of a stored connection",
            stored: Some((
                "{stem}/connections/warehouse",
                "postgres://reader:secret@db.internal:5432/analytics",
            )),
            kwargs: "{\"connections_prefix\":\"{stem}/connections\"}",
            variables: &[],
            reads: "{{ conn.warehouse.port }}:{{ conn.warehouse.schema }}",
            expected: "5432:analytics",
        },
        ConnectionRow {
            case: "a connection the store holds nothing for falls back to the environment",
            stored: None,
            kwargs: "{\"connections_prefix\":\"{stem}/connections\"}",
            variables: &[("AIRFLOW_CONN_WAREHOUSE", "https://api.example.com")],
            reads: "{{ conn.warehouse.host }}",
            expected: "api.example.com",
        },
        ConnectionRow {
            case: "an identifier the lookup pattern excludes is not read from the store",
            stored: Some((
                "{stem}/connections/warehouse",
                "postgres://stored.internal/stored",
            )),
            kwargs: "{\"connections_prefix\":\"{stem}/connections\",\
                     \"connections_lookup_pattern\":\"^other\"}",
            variables: &[("AIRFLOW_CONN_WAREHOUSE", "https://api.example.com")],
            reads: "{{ conn.warehouse.host }}",
            expected: "api.example.com",
        },
        ConnectionRow {
            case: "a pattern the identifier carries inside it but does not begin with",
            stored: Some((
                "{stem}/connections/main_warehouse",
                "postgres://stored.internal/stored",
            )),
            kwargs: "{\"connections_prefix\":\"{stem}/connections\",\
                     \"connections_lookup_pattern\":\"warehouse\"}",
            variables: &[(
                "AIRFLOW_CONN_MAIN_WAREHOUSE",
                "https://api.example.com",
            )],
            reads: "{{ conn.main_warehouse.host }}",
            expected: "api.example.com",
        },
        ConnectionRow {
            case: "an identifier the same pattern does begin with",
            stored: Some((
                "{stem}/connections/warehouse_main",
                "postgres://stored.internal/stored",
            )),
            kwargs: "{\"connections_prefix\":\"{stem}/connections\",\
                     \"connections_lookup_pattern\":\"warehouse\"}",
            variables: &[(
                "AIRFLOW_CONN_WAREHOUSE_MAIN",
                "https://api.example.com",
            )],
            reads: "{{ conn.warehouse_main.host }}",
            expected: "stored.internal",
        },
        ConnectionRow {
            case: "no connections prefix configured, so the backend's own default",
            stored: Some((
                "airflow/connections/warehouse",
                "mysql://default.internal/defaults",
            )),
            kwargs: "{}",
            variables: &[],
            reads: "{{ conn.warehouse.host }}",
            expected: "default.internal",
        },
        ConnectionRow {
            case: "a configured separator",
            stored: Some(("{stem}-warehouse", "mysql://separated.internal/db")),
            kwargs: "{\"connections_prefix\":\"{stem}\",\"sep\":\"-\"}",
            variables: &[],
            reads: "{{ conn.warehouse.host }}",
            expected: "separated.internal",
        },
        ConnectionRow {
            case: "a connection stored as a JSON document",
            stored: Some((
                "{stem}/connections/warehouse",
                "{\"conn_type\":\"postgres\",\"host\":\"json.internal\",\"port\":5432}",
            )),
            kwargs: "{\"connections_prefix\":\"{stem}/connections\"}",
            variables: &[],
            reads: "{{ conn.warehouse.host }}:{{ conn.warehouse.port }}",
            expected: "json.internal:5432",
        },
        ConnectionRow {
            case: "the identifier a connection is read under",
            stored: None,
            kwargs: "{\"connections_prefix\":\"{stem}/connections\"}",
            variables: &[("AIRFLOW_CONN_WAREHOUSE", "https://api.example.com")],
            reads: "{{ conn.warehouse.conn_id }}",
            expected: "warehouse",
        },
        ConnectionRow {
            case: "the accessor form, over a connection only the environment carries",
            stored: None,
            kwargs: "{\"connections_prefix\":\"{stem}/connections\"}",
            variables: &[("AIRFLOW_CONN_WAREHOUSE", "https://api.example.com")],
            reads: "{{ conn.get('warehouse').host }}",
            expected: "api.example.com",
        },
        ConnectionRow {
            case: "the subscript form, over a stored connection",
            stored: Some((
                "{stem}/connections/warehouse",
                "https://subscript.example.com",
            )),
            kwargs: "{\"connections_prefix\":\"{stem}/connections\"}",
            variables: &[],
            reads: "{{ conn['warehouse'].host }}",
            expected: "subscript.example.com",
        },
    ];

    // Every row is set up and STARTED first, so the runs overlap on the one clock rather
    // than being waited for one after another.
    let mut started: Vec<(&ConnectionRow, String, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let stem = format!("conn{index}");
        if let Some((name, value)) = row.stored {
            create_secret(&router, &name.replace("{stem}", &stem), value).await;
        }
        let key = format!("connection-definition-{index}.yaml");
        stage(
            &router,
            &key,
            comparing_definition(row.reads, row.expected).as_bytes(),
        )
        .await;
        let arn = create_workflow_with_environment(
            &router,
            &format!("connections{index}"),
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
            state, RUN_STATUS_SUCCESS,
            "case {:?}: expected {:?} to render as {:?}, which is what the run finishing \
             {RUN_STATUS_SUCCESS:?} reports, got {state:?}",
            row.case, row.reads, row.expected
        );
    }
}

/// RULE: a connection NOTHING resolves is not given a value of this service's own, so the
/// command reading it is left exactly as the definition wrote it — the same stance an
/// unresolved variable takes.
///
/// A task comparing such a command's unrendered text against the value it expected cannot
/// succeed, so the run finishes in the modelled `FAILED` state: the observable difference
/// between a connection that resolved and one that did not.
#[tokio::test]
async fn a_connection_nothing_resolves_is_not_rendered() {
    let router = secrets_backend_router();
    create_bucket(&router).await;

    let key = "unresolved-connection.yaml";
    stage(
        &router,
        key,
        comparing_definition("{{ conn.warehouse.host }}", "api.example.com").as_bytes(),
    )
    .await;
    let arn = create_workflow_with_environment(
        &router,
        "unresolved",
        key,
        // The backend is configured and the store holds nothing, and the environment carries
        // no connection of that identifier either.
        environment("{\"connections_prefix\":\"unresolved/connections\"}", &[]),
    )
    .await;

    let case = "a connection neither the store nor the environment carries";
    let run_id = start_run(&router, &arn, case).await;
    let state = run_state(&router, &arn, &run_id, case).await;
    assert_ne!(
        state, RUN_STATUS_SUCCESS,
        "case {case:?}: expected the run not to finish {RUN_STATUS_SUCCESS:?}, because the \
         command reading an unresolved connection is left as the definition wrote it, got \
         {state:?}"
    );
}

/// RULE: the `Environment` a workflow is created with is reported back as it was sent, so a
/// connection carried in it is part of the workflow's own configuration — read back through
/// `GetWorkflow` rather than inferred from the run that used it.
#[tokio::test]
async fn a_connection_the_environment_carries_is_reported_by_get_workflow() {
    let router = secrets_backend_router();
    create_bucket(&router).await;

    let key = "reported-connection.yaml";
    stage(
        &router,
        key,
        comparing_definition("{{ conn.warehouse.host }}", "api.example.com").as_bytes(),
    )
    .await;
    let stored = "https://api.example.com";
    let arn = create_workflow_with_environment(
        &router,
        "reported",
        key,
        environment(
            "{\"connections_prefix\":\"reported/connections\"}",
            &[("AIRFLOW_CONN_WAREHOUSE", stored)],
        ),
    )
    .await;

    let case = "a workflow whose environment carries a connection";
    let (status, answered) = crate::workflow_definition_snapshot::call(
        &router,
        "GetWorkflow",
        serde_json::json!({"WorkflowArn": arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetWorkflow to succeed, got {status} {answered:?}"
    );
    let reported = &answered["Environment"]["Variables"]["AIRFLOW_CONN_WAREHOUSE"];
    assert_eq!(
        reported,
        &Value::String(stored.to_string()),
        "case {case:?}: expected the connection to be reported as {stored:?}, got {reported:?}"
    );
}
