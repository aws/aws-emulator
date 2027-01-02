// SPDX-License-Identifier: CC0-1.0

//! Unit tests for the run environment: which variable names a request may carry, and how a
//! task's command reads a variable through its template.

use std::collections::HashMap;

use super::*;

/// An `Environment` carrying `variables`.
fn environment(variables: &[(&str, &str)]) -> Environment {
    Environment {
        variables: Some(
            variables
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect::<HashMap<String, String>>(),
        ),
    }
}

/// The two settings a Secrets Manager backend is configured with, for a prefix.
fn backend_settings(kwargs: &str) -> Vec<(&'static str, String)> {
    vec![
        (SECRETS_BACKEND_KEY, SECRETS_MANAGER_BACKEND_CLASS.to_string()),
        (SECRETS_BACKEND_KWARGS_KEY, kwargs.to_string()),
    ]
}

/// RULE: a name that starts with one of the reserved prefixes, and a name on the list the
/// service reserves beside them, is reserved — except the three secrets backend settings
/// the member documents as exceptions.
///
/// The rows span what the rule generalises over: each reserved prefix, each documented
/// exception (including a name under the `KWARG__` family the issue's example does not
/// cite), an entry of the fixed list, and names outside the rule altogether.
#[test]
fn the_reserved_names_are_the_prefixes_and_the_listed_keys_minus_the_backend_settings() {
    // The catalog is `Environment$Variables`'s own documentation
    // (`smithy_query(query="shape", shape="Environment")`) plus the names the refusal
    // lists ([`RESERVED_VARIABLE_NAMES`]).
    let rows: &[(&str, &str, bool)] = &[
        ("a name under the AWS_ prefix", "AWS_REGION", true),
        ("a name under the AIRFLOW__ prefix", "AIRFLOW__CORE__PARALLELISM", true),
        (
            "a second secrets backend setting under that prefix",
            "AIRFLOW__SECRETS__BACKEND",
            true,
        ),
        ("the backend class setting", SECRETS_BACKEND_KEY, false),
        ("the backend kwargs setting", SECRETS_BACKEND_KWARGS_KEY, false),
        (
            "an additional backend keyword argument",
            "AIRFLOW__WORKERS__SECRETS_BACKEND_KWARG__CONNECTIONS_PREFIX",
            false,
        ),
        ("a listed key", "PYTHONUNBUFFERED", true),
        ("another listed key", "OVERDRIVE__CMK__WORKFLOW_ARN", true),
        ("a name outside the rule", "DATA_BUCKET", false),
        // A single underscore is not the reserved prefix, which is a double one.
        ("a name the prefix does not cover", "AIRFLOW_VAR_TAG", false),
    ];
    for (case, name, reserved) in rows {
        let actual = is_reserved_variable_name(name);
        assert_eq!(
            actual, *reserved,
            "case {case:?}: expected is_reserved_variable_name({name:?}) to be {reserved}, \
             got {actual}"
        );
    }
}

/// RULE: a request whose `Environment.Variables` name a reserved key is refused, and the
/// sentence states the offending names from the request followed by the rule's own fixed
/// text.
#[test]
fn a_reserved_name_is_refused_with_the_names_the_request_carried() {
    let refused = environment(&[
        (SECRETS_BACKEND_KEY, SECRETS_MANAGER_BACKEND_CLASS),
        ("AIRFLOW__SECRETS__BACKEND", "another.Backend"),
        ("AWS_REGION", "us-west-2"),
        ("DATA_BUCKET", "bucket"),
    ]);
    let refusal = check_environment_variables(Some(&refused))
        .expect_err("a reserved name is refused")
        .message;
    let expected = format!(
        "Environment contains reserved keys: [AIRFLOW__SECRETS__BACKEND, AWS_REGION]. Keys \
         starting with 'AWS_' or 'AIRFLOW__' are reserved, except for secrets backend \
         configuration. The following keys are also reserved: [{}].",
        RESERVED_VARIABLE_NAMES.join(", ")
    );
    assert_eq!(
        refusal, expected,
        "case \"two reserved names beside the backend settings\": expected {expected:?}, got \
         {refusal:?}"
    );

    // The rows that carry no reserved name at all are served.
    let served: &[(&str, Option<Environment>)] = &[
        ("no environment", None),
        ("an empty variables map", Some(environment(&[]))),
        (
            "the two supported backend settings alone",
            Some(environment(&[
                (SECRETS_BACKEND_KEY, SECRETS_MANAGER_BACKEND_CLASS),
                (SECRETS_BACKEND_KWARGS_KEY, "{\"variables_prefix\":\"stem\"}"),
            ])),
        ),
        ("a variable outside the rule", Some(environment(&[("TAG", "v")]))),
    ];
    for (case, environment) in served {
        let answered = check_environment_variables(environment.as_ref());
        assert!(
            answered.is_ok(),
            "case {case:?}: expected the environment to be served, got {:?}",
            answered.err().map(|refusal| refusal.message)
        );
    }
}

/// RULE: the secret a variable lookup reads is addressed under the backend's own
/// `variables_prefix` and `sep`, with the Apache Airflow defaults where the configuration
/// names neither, and a name its `variables_lookup_pattern` excludes is not addressed at
/// all.
#[test]
fn the_backend_addresses_a_variable_under_its_configured_prefix() {
    // (case, the kwargs document, the variable name, the secret id it is looked up under)
    let rows: &[(&str, &str, &str, Option<&str>)] = &[
        (
            "a configured prefix",
            "{\"variables_prefix\":\"stem/variables\"}",
            "tag",
            Some("stem/variables/tag"),
        ),
        (
            "no prefix configured, so the backend's own default",
            "{}",
            "tag",
            Some("airflow/variables/tag"),
        ),
        (
            "a configured separator",
            "{\"variables_prefix\":\"stem\",\"sep\":\"-\"}",
            "tag",
            Some("stem-tag"),
        ),
        (
            "an empty prefix, so the name alone",
            "{\"variables_prefix\":\"\"}",
            "tag",
            Some("tag"),
        ),
        (
            "a name the lookup pattern admits",
            "{\"variables_prefix\":\"stem\",\"variables_lookup_pattern\":\"^keep\"}",
            "keep_me",
            Some("stem/keep_me"),
        ),
        (
            "a name the lookup pattern excludes",
            "{\"variables_prefix\":\"stem\",\"variables_lookup_pattern\":\"^keep\"}",
            "skip_me",
            None,
        ),
        (
            "kwargs that are not a JSON document at all",
            "not json",
            "tag",
            Some("airflow/variables/tag"),
        ),
    ];
    for (case, kwargs, name, expected) in rows {
        let variables: BTreeMap<String, String> = backend_settings(kwargs)
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect();
        let backend = configured_backend(&variables)
            .unwrap_or_else(|| panic!("case {case:?}: the Secrets Manager backend is configured"));
        let actual = backend.secret_id_of(name);
        assert_eq!(
            actual.as_deref(),
            *expected,
            "case {case:?}: expected the lookup of {name:?} to address {expected:?}, got \
             {actual:?}"
        );
    }

    // A configuration naming no backend, and one naming a class this service resolves no
    // variable through, configure none.
    let rows: &[(&str, Vec<(&str, String)>)] = &[
        ("no backend configured at all", vec![("TAG", "v".to_string())]),
        (
            "a backend class this service does not resolve through",
            vec![(
                SECRETS_BACKEND_KEY,
                "airflow.providers.amazon.aws.secrets.systems_manager.SystemsManagerParameterStoreBackend"
                    .to_string(),
            )],
        ),
    ];
    for (case, settings) in rows {
        let variables: BTreeMap<String, String> = settings
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect();
        assert!(
            configured_backend(&variables).is_none(),
            "case {case:?}: expected no backend to be configured"
        );
    }

    // An additional keyword argument supplied through the documented `KWARG__` family is
    // read like one from the JSON document.
    let variables: BTreeMap<String, String> = [
        (SECRETS_BACKEND_KEY.to_string(), SECRETS_MANAGER_BACKEND_CLASS.to_string()),
        (
            format!("{SECRETS_BACKEND_KWARG_PREFIX}VARIABLES_PREFIX"),
            "stem/vars".to_string(),
        ),
    ]
    .into_iter()
    .collect();
    let backend = configured_backend(&variables).expect("the backend is configured");
    let actual = backend.secret_id_of("tag");
    assert_eq!(
        actual.as_deref(),
        Some("stem/vars/tag"),
        "case \"a prefix supplied as an additional keyword argument\": expected \
         stem/vars/tag, got {actual:?}"
    );
}

/// RULE: a task's command is an Apache Airflow Jinja template, and what a variable lookup in
/// it renders as is the value the backend served for that name, else the value the version's
/// own `Environment` carries for it, else what the template itself states — and the command as
/// the definition wrote it when the engine cannot render it at all.
#[test]
fn a_command_template_renders_the_value_the_variable_has_for_the_run() {
    let mut run = RunEnvironment::of(Some(&environment(&[
        ("fallback", "from-environment"),
        ("AIRFLOW_VAR_WORKER", "from-worker-spelling"),
    ])));
    run.record("tag", "from-the-store");

    // The rows differ along the FORM the template reads the variable with and where the
    // value comes from.
    let rows: &[(&str, &str, &str)] = &[
        (
            "the attribute form, served by the store",
            "echo \"{{ var.value.tag }}\"",
            "echo \"from-the-store\"",
        ),
        (
            "the subscript form",
            "echo '{{ var.value[\"tag\"] }}'",
            "echo 'from-the-store'",
        ),
        (
            "the accessor form",
            "echo {{ var.value.get('tag') }}",
            "echo from-the-store",
        ),
        (
            "a name only the environment carries",
            "echo {{ var.value.fallback }}",
            "echo from-environment",
        ),
        (
            "a name the environment carries under the worker spelling",
            "echo {{ var.value.worker }}",
            "echo from-worker-spelling",
        ),
        (
            "the accessor's own stated value for a name nothing holds",
            "echo {{ var.value.get('missing', 'unset') }}",
            "echo unset",
        ),
        (
            "a default filter for a name nothing holds",
            "echo {{ var.value.missing | default('unset') }}",
            "echo unset",
        ),
        (
            // A name the run holds no value for is UNDEFINED, so an expression that would
            // combine it with something else is one this service does not render at all.
            "an alternative for a name nothing holds",
            "echo {{ var.value.get('missing') or 'unset' }}",
            "echo {{ var.value.get('missing') or 'unset' }}",
        ),
        (
            "whitespace control around the lookup",
            "echo {{- var.value.tag -}} .",
            "echofrom-the-store.",
        ),
        (
            "a name nothing holds and nothing states",
            "echo {{ var.value.missing }}",
            "echo {{ var.value.missing }}",
        ),
        (
            "two lookups in one command",
            "test \"{{ var.value.tag }}\" = \"{{ var.value.fallback }}\"",
            "test \"from-the-store\" = \"from-environment\"",
        ),
        (
            "an expression that is not a variable lookup",
            "echo {{ ds }}",
            "echo {{ ds }}",
        ),
        ("a command with no template at all", "echo plain", "echo plain"),
        (
            "a command line's own braces, which are not a template",
            "echo {{a,b}}",
            "echo {{a,b}}",
        ),
        (
            "a lookup over several lines of one program",
            "echo {{ var.value.tag }}\necho {{ var.value.fallback }}",
            "echo from-the-store\necho from-environment",
        ),
    ];
    for (case, command, expected) in rows {
        let actual = rendered_command(command, &run, "only");
        assert_eq!(
            actual, *expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: the names a run resolves are the ones its definition's task commands look up, and
/// no others.
#[test]
fn the_names_a_run_resolves_are_the_ones_its_commands_look_up() {
    let definition = "tasks:\n  - id: first\n    command: echo {{ var.value.alpha }}\n  \
                      - id: second\n    command: |\n      echo {{ var.value.beta }}\n      \
                      echo {{ var.value.alpha }}\n  - id: third\n    command: echo plain\n";
    let names = referenced_variable_names(Some(definition));
    let expected: BTreeSet<String> = ["alpha".to_string(), "beta".to_string()]
        .into_iter()
        .collect();
    assert_eq!(
        names, expected,
        "case \"a definition whose commands look two variables up\": expected {expected:?}, \
         got {names:?}"
    );

    for (case, definition) in [
        ("no definition at all", None),
        ("a definition declaring no command", Some("tasks:\n  - id: only\n")),
    ] {
        let names = referenced_variable_names(definition);
        assert!(
            names.is_empty(),
            "case {case:?}: expected no variable to be looked up, got {names:?}"
        );
    }
}

/// RULE: the secret a CONNECTION lookup reads is addressed under the backend's own
/// `connections_prefix` and `sep`, with the Apache Airflow default where the configuration
/// names none, and an identifier its `connections_lookup_pattern` excludes is not addressed
/// at all — which is what [`the_backend_addresses_a_variable_under_its_configured_prefix`]
/// states for a variable.
#[test]
fn the_backend_addresses_a_connection_under_its_configured_prefix() {
    // (case, the kwargs document, the connection identifier, the secret id it reads)
    let rows: &[(&str, &str, &str, Option<&str>)] = &[
        (
            "a configured prefix",
            "{\"connections_prefix\":\"stem/connections\"}",
            "warehouse",
            Some("stem/connections/warehouse"),
        ),
        (
            "no prefix configured, so the backend's own default",
            "{}",
            "warehouse",
            Some("airflow/connections/warehouse"),
        ),
        (
            "a configured separator, which both prefixes share",
            "{\"connections_prefix\":\"stem\",\"sep\":\"-\"}",
            "warehouse",
            Some("stem-warehouse"),
        ),
        (
            "an identifier the lookup pattern admits",
            "{\"connections_prefix\":\"stem\",\"connections_lookup_pattern\":\"^keep\"}",
            "keep_me",
            Some("stem/keep_me"),
        ),
        (
            "an identifier the lookup pattern excludes",
            "{\"connections_prefix\":\"stem\",\"connections_lookup_pattern\":\"^keep\"}",
            "skip_me",
            None,
        ),
        (
            // The variables pattern governs variables alone, so a connection is still read.
            "a variables pattern, which says nothing about a connection",
            "{\"connections_prefix\":\"stem\",\"variables_lookup_pattern\":\"^keep\"}",
            "skip_me",
            Some("stem/skip_me"),
        ),
    ];
    for (case, kwargs, connection_id, expected) in rows {
        let variables: BTreeMap<String, String> = backend_settings(kwargs)
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect();
        let backend = configured_backend(&variables)
            .unwrap_or_else(|| panic!("case {case:?}: the Secrets Manager backend is configured"));
        let actual = backend.connection_secret_id_of(connection_id);
        assert_eq!(
            actual.as_deref(),
            *expected,
            "case {case:?}: expected the lookup of {connection_id:?} to address {expected:?}, \
             got {actual:?}"
        );
    }
}

/// RULE: a lookup pattern is matched at the START of the name the backend looks up, so a name
/// that merely carries the pattern somewhere inside it is excluded like any other the pattern
/// does not begin.
///
/// The rows span what the rule generalises over: where in the name the pattern occurs (at the
/// start, inside, at the end), a pattern written with its own anchor, one written as
/// alternatives, and a pattern matching every name.
#[test]
fn a_lookup_pattern_is_matched_at_the_start_of_the_name() {
    // (case, the pattern, the name, whether the name is looked up)
    let rows: &[(&str, &str, &str, bool)] = &[
        ("the pattern the name starts with", "keep", "keep_me", true),
        ("the pattern inside the name", "keep", "please_keep_me", false),
        ("the pattern at the end of the name", "keep", "please_keep", false),
        ("the pattern as the whole name", "keep", "keep", true),
        ("a pattern written with its own anchor", "^keep", "keep_me", true),
        (
            "that same anchored pattern inside the name",
            "^keep",
            "please_keep",
            false,
        ),
        ("alternatives, the first of them", "keep|hold", "keep_me", true),
        ("alternatives, the second of them", "keep|hold", "hold_me", true),
        ("alternatives, neither of them", "keep|hold", "drop_me", false),
        ("a pattern matching anything", ".*", "anything", true),
        (
            "a pattern anchored at both ends",
            "^keep$",
            "keep_me",
            false,
        ),
    ];
    for (case, pattern, name, looked_up) in rows {
        let document = format!(
            "{{\"variables_prefix\":\"stem\",\"variables_lookup_pattern\":\"{pattern}\"}}"
        );
        let variables: BTreeMap<String, String> = backend_settings(&document)
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect();
        let backend = configured_backend(&variables)
            .unwrap_or_else(|| panic!("case {case:?}: the Secrets Manager backend is configured"));
        let actual = backend.secret_id_of(name);
        assert_eq!(
            actual.is_some(),
            *looked_up,
            "case {case:?}: expected the pattern {pattern:?} to look {name:?} up = {looked_up}, \
             got {actual:?}"
        );
    }
}

/// RULE: the connections a run resolves are the ones its definition's templates read, and no
/// others — the same rule [`the_names_a_run_resolves_are_the_ones_its_commands_look_up`]
/// states for a variable, over every template a task declares.
#[test]
fn the_connections_a_run_resolves_are_the_ones_its_templates_read() {
    let definition = "tasks:\n  - id: first\n    command: echo {{ conn.warehouse.host }}\n  \
                      - id: second\n    command: echo {{ conn['api'].login }}\n    \
                      sql: SELECT '{{ conn.get('reports').schema }}'\n  \
                      - id: third\n    command: echo {{ var.value.alpha }}\n";
    let connections = referenced_connection_ids(Some(definition));
    let expected: BTreeSet<String> = ["api".to_string(), "reports".to_string(), "warehouse".to_string()]
        .into_iter()
        .collect();
    assert_eq!(
        connections, expected,
        "case \"a definition whose templates read three connections\": expected {expected:?}, \
         got {connections:?}"
    );

    for (case, definition) in [
        ("no definition at all", None),
        ("a definition reading no connection", Some("tasks:\n  - id: only\n    command: echo {{ var.value.alpha }}\n")),
    ] {
        let connections = referenced_connection_ids(definition);
        assert!(
            connections.is_empty(),
            "case {case:?}: expected no connection to be looked up, got {connections:?}"
        );
    }
}

/// RULE: a task's command reads a CONNECTION's fields through its template, over the
/// connection the backend served for that identifier, else the one the version's own
/// `Environment` carries under `AIRFLOW_CONN_<ID>`.
#[test]
fn a_command_template_renders_the_fields_of_the_connection_it_reads() {
    let mut run = RunEnvironment::of(Some(&environment(&[
        ("AIRFLOW_CONN_WAREHOUSE", "postgres://env.internal/envdb"),
        ("AIRFLOW_CONN_API", "https://api.example.com"),
    ])));
    run.record_connection("warehouse", "postgres://reader:secret@db.internal:5432/analytics");

    // The rows differ along the FORM the template reads the connection with, the field it
    // reads, and where the connection came from.
    let rows: &[(&str, &str, &str)] = &[
        (
            "a field of the connection the store served",
            "echo {{ conn.warehouse.host }}",
            "echo db.internal",
        ),
        (
            "another field of it",
            "echo {{ conn.warehouse.login }}",
            "echo reader",
        ),
        (
            "a connection only the environment carries",
            "echo {{ conn.api.host }}",
            "echo api.example.com",
        ),
        (
            "the subscript form",
            "echo '{{ conn[\"warehouse\"].schema }}'",
            "echo 'analytics'",
        ),
        (
            "the accessor form",
            "echo {{ conn.get('api').conn_type }}",
            "echo https",
        ),
        (
            "a field the stored connection does not carry",
            "echo {{ conn.api.port }}",
            "echo {{ conn.api.port }}",
        ),
        (
            "a connection nothing resolved",
            "echo {{ conn.missing.host }}",
            "echo {{ conn.missing.host }}",
        ),
    ];
    for (case, command, expected) in rows {
        let actual = rendered_command(command, &run, "only");
        assert_eq!(
            actual, *expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}
