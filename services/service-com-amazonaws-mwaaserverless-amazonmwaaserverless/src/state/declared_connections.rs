// SPDX-License-Identifier: CC0-1.0

//! The CONNECTIONS one workflow run executes with, and which of them carry a credential at all.
//!
//! An Apache Airflow task reaches another service through a CONNECTION: the connection names the
//! kind of endpoint the task's operator talks to and carries what that operator authenticates
//! with, which for a connection of the Amazon Web Services type is the credential provider the
//! worker resolves — on this service, the session of the execution role the workflow was created
//! with ("the IAM role that Amazon Managed Workflows for Apache Airflow Serverless assumes to
//! execute your workflow", `smithy_query(query="doc", shape="CreateWorkflowRequest",
//! member="RoleArn")`).
//!
//! So the connections the execution environment PROVIDES ([`PROVIDED_AWS_CONNECTIONS`]) are of
//! that type, and a task using one of them makes its calls with the run's own credential. A
//! definition may OVERRIDE a connection ([`workflow_definition::declared_connections`]), and an
//! override states the type the connection then has: an override of another type carries no
//! Amazon Web Services credential provider at all, so a task using it has nothing to sign a call
//! with and the work it declares cannot be carried out
//! ([`crate::state::workflow_execution`] is where a task that cannot be carried out fails its
//! run).
//!
//! Nothing here invents a credential and nothing here reads one: what a connection decides is
//! only WHETHER the calls of a task using it carry the run's credential
//! ([`crate::state::run_object_cli`] makes them) or none.
//!
//! The same stored value states the connection's own FIELDS ([`ConnectionFields`]) — the host,
//! login, schema and port the endpoint it addresses is reached at — which is what a task's
//! template reads through `{{ conn.<id>.<field> }}`
//! ([`crate::state::airflow_variables::rendered_command`]). One reading of that value serves
//! both, so the type a connection states and the fields it carries cannot be read two ways.

use std::collections::BTreeMap;

use super::workflow_definition;
/// The connection TYPES that carry Amazon Web Services credentials: Apache Airflow's own Amazon
/// connection type (`aws`, the type its Amazon provider's hooks resolve a credential chain
/// through) and the type the analytics engine's AWS-backed connection carries
/// (`duckdb_aws`, which is what the provided [`ANALYTICS_DEFAULT_CONNECTION`] is of) — the two a
/// definition may override one of these connections with and still have the run's credential.
///
/// A connection of any other type carries no Amazon Web Services credential provider at all, so
/// a task using it has nothing to sign a call with.
pub const AWS_CREDENTIAL_CONNECTION_TYPES: &[&str] = &["aws", "duckdb_aws"];

/// The connections the execution environment PROVIDES, each of the Amazon Web Services type and
/// each carrying the session of the run's execution role: Apache Airflow's own default Amazon
/// connection ([`AWS_DEFAULT_CONNECTION`], the one its Amazon provider's operators take as the
/// default `aws_conn_id`) and the default connection of the analytics engine a definition's SQL
/// tasks run on ([`ANALYTICS_DEFAULT_CONNECTION`]), which reaches Amazon S3 with the same
/// credential.
///
/// A definition that overrides one of these with a connection of another type leaves the run
/// with no credential source of its own ([`RunConnections::provides_aws_credentials`]).
pub const PROVIDED_AWS_CONNECTIONS: &[&str] =
    &[AWS_DEFAULT_CONNECTION, ANALYTICS_DEFAULT_CONNECTION];

/// The connection Apache Airflow's Amazon provider takes by default (`aws_conn_id`).
pub const AWS_DEFAULT_CONNECTION: &str = "aws_default";

/// The connection the analytics operators take by default, named after the engine they run on.
pub const ANALYTICS_DEFAULT_CONNECTION: &str = "duckdb_default";

/// The prefix an environment variable carrying ONE connection is named with: an Apache Airflow
/// deployment stores a connection in `AIRFLOW_CONN_` and the connection's own identifier in
/// upper case, which is how a workflow's `Environment$Variables` overrides one here.
pub const CONNECTION_VARIABLE_PREFIX: &str = "AIRFLOW_CONN_";

/// The TYPE a stored connection states, read out of the value the variable carries.
///
/// Apache Airflow stores a connection either as a URI, whose SCHEME is the connection's type
/// (`aws://`, `duckdb://`), or as a JSON object carrying `conn_type` — both of which state the
/// type ([`ConnectionFields`]). `None` for a value that states none, which is an override with
/// no credential provider of its own.
fn stated_connection_type(value: &str) -> Option<String> {
    ConnectionFields::of(value).conn_type
}

/// The FIELDS one stored Apache Airflow connection carries, as the value storing it spells
/// them.
///
/// Apache Airflow stores a connection in ONE value — the `AIRFLOW_CONN_<ID>` variable a
/// deployment carries it in ([`CONNECTION_VARIABLE_PREFIX`]) and the secret a secrets backend
/// holds it under are the same document — written either as a connection URI
/// (`<conn_type>://<login>:<password>@<host>:<port>/<schema>?<extra>`) or as a JSON object
/// whose members are the connection's own fields, and a value that begins with `{` is read as
/// the JSON form. Both state the same fields, so both are read into this one reading of them.
///
/// A field the value does not carry is `None`: nothing here supplies a value the stored
/// connection does not state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectionFields {
    /// The kind of endpoint the connection addresses — a URI's scheme, a document's
    /// `conn_type`.
    pub conn_type: Option<String>,
    /// The host the connection addresses.
    pub host: Option<String>,
    /// The user the connection authenticates as.
    pub login: Option<String>,
    /// The secret it authenticates with.
    pub password: Option<String>,
    /// The schema (the database, the path) it addresses on that host.
    pub schema: Option<String>,
    /// The port it addresses, as the value writes it.
    pub port: Option<String>,
    /// The connection's extra configuration, as the text the value carries for it.
    pub extra: Option<String>,
}

/// The names a connection's fields are read under — the attributes an Apache Airflow
/// template reads a connection's own fields with (`{{ conn.<id>.host }}`).
pub const CONNECTION_FIELD_NAMES: &[&str] = &[
    "conn_type",
    "host",
    "login",
    "password",
    "schema",
    "port",
    "extra",
];

impl ConnectionFields {
    /// The fields the stored value `value` carries.
    #[must_use]
    pub fn of(value: &str) -> Self {
        let value = value.trim();
        if value.starts_with(DOCUMENT_OPENING) {
            return Self::of_document(value);
        }
        Self::of_uri(value)
    }

    /// The value of the field `name`, and `None` both for a field this connection does not
    /// carry and for a name that is not one of [`CONNECTION_FIELD_NAMES`].
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&str> {
        match name {
            "conn_type" => self.conn_type.as_deref(),
            "host" => self.host.as_deref(),
            "login" => self.login.as_deref(),
            "password" => self.password.as_deref(),
            "schema" => self.schema.as_deref(),
            "port" => self.port.as_deref(),
            "extra" => self.extra.as_deref(),
            _ => None,
        }
    }

    /// The fields a connection stored as a JSON document states: one member per field, with a
    /// value written as a number (a port) read as the number it writes and one written as a
    /// document (the extra configuration) as that document's own text.
    fn of_document(value: &str) -> Self {
        let Ok(::serde_json::Value::Object(members)) =
            ::serde_json::from_str::<::serde_json::Value>(value)
        else {
            return Self::default();
        };
        let stated = |name: &str| -> Option<String> {
            match members.get(name)? {
                ::serde_json::Value::String(text) => Some(text.clone()),
                ::serde_json::Value::Null => None,
                other => Some(other.to_string()),
            }
        };
        Self {
            conn_type: stated("conn_type"),
            host: stated("host"),
            login: stated("login"),
            password: stated("password"),
            schema: stated("schema"),
            port: stated("port"),
            extra: stated("extra"),
        }
    }

    /// The fields a connection stored as a URI states.
    ///
    /// The URI is read by the workspace's URL parser ([`::url`]) rather than by anything
    /// that takes the syntax apart here: the authority, the path and the query are that
    /// parser's to read, and each component is percent-decoded through the one reading of
    /// that encoding this workspace takes
    /// ([`::service_common::sigv4_sent_bytes::percent_decoded`]), because a stored connection
    /// escapes the characters the syntax itself uses.
    ///
    /// The SCHEME is split off ahead of the parse and kept exactly as the value wrote it: an
    /// Apache Airflow connection type is an identifier that may carry an underscore
    /// (`duckdb_aws`), which the URL standard's own scheme grammar does not admit, so the
    /// parser is handed a scheme it accepts and the type is the text the value carries.
    fn of_uri(value: &str) -> Self {
        let decoded = ::service_common::sigv4_sent_bytes::percent_decoded;
        let Some((scheme, rest)) = value.split_once(SCHEME_SEPARATOR) else {
            return Self::default();
        };
        let Ok(parsed) = ::url::Url::parse(&format!("{PARSED_SCHEME}{SCHEME_SEPARATOR}{rest}"))
        else {
            return Self::default();
        };
        // The path states the schema the connection addresses on its host, under the one
        // separator a URI writes it after.
        let schema = parsed.path().trim_start_matches('/');
        Self {
            conn_type: (!scheme.is_empty()).then(|| decoded(scheme)),
            host: parsed
                .host_str()
                .filter(|host| !host.is_empty())
                .map(decoded),
            login: Some(parsed.username())
                .filter(|login| !login.is_empty())
                .map(decoded),
            password: parsed.password().map(decoded),
            schema: (!schema.is_empty()).then(|| decoded(schema)),
            port: parsed.port().map(|port| port.to_string()),
            extra: parsed.query().filter(|query| !query.is_empty()).map(decoded),
        }
    }
}

/// What separates a stored connection's TYPE from the rest of the URI it is written as.
const SCHEME_SEPARATOR: &str = "://";

/// What a stored connection written as a JSON document opens with, which is how Apache
/// Airflow tells the two stored forms apart.
const DOCUMENT_OPENING: char = '{';

/// The scheme the URL parser is handed in place of the connection's own (see
/// [`ConnectionFields::of_uri`]): one the URL standard's scheme grammar admits, and which
/// nothing reads back — the type reported is the one the stored value carries.
const PARSED_SCHEME: &str = "airflow-connection";

/// The connections ONE run executes with: the overrides its definition declared, over the
/// connections the execution environment provides.
#[derive(Debug, Clone, Default)]
pub struct RunConnections {
    /// The type each overridden connection declares, by the identifier it was declared under —
    /// `None` for an override that declares no type at all, which is an override that states no
    /// credential provider either.
    overridden: BTreeMap<String, Option<String>>,
}

impl RunConnections {
    /// The connections a run of `definition` executing with `variables` executes with.
    ///
    /// TWO places declare an override, and both are read: the definition's own `connections`
    /// collection ([`workflow_definition::declared_connections`]), and the environment the run
    /// executes with — an Apache Airflow deployment stores a connection in an environment
    /// variable named `AIRFLOW_CONN_` and the connection's own identifier in upper case
    /// ([`CONNECTION_VARIABLE_PREFIX`]), whose value states the connection's type, which is what
    /// `Environment$Variables` carries one with here. A run whose environment names neither
    /// overrides nothing: every connection is then the one the execution environment provides.
    #[must_use]
    pub fn of(definition: Option<&str>, variables: &BTreeMap<String, String>) -> Self {
        let mut overridden = BTreeMap::new();
        if let Some(definition) = definition {
            for declared in workflow_definition::declared_connections(definition) {
                let Some(connection_id) = declared.connection_id else {
                    continue;
                };
                overridden.insert(connection_id, declared.connection_type);
            }
        }
        for (name, value) in variables {
            let Some(connection_id) = name.strip_prefix(CONNECTION_VARIABLE_PREFIX) else {
                continue;
            };
            if connection_id.is_empty() {
                continue;
            }
            overridden.insert(
                connection_id.to_ascii_lowercase(),
                stated_connection_type(value),
            );
        }
        Self { overridden }
    }

    /// Whether the connection `connection_id` names carries Amazon Web Services credentials.
    ///
    /// A connection the definition did not override is one the environment provides, which
    /// carries them; an override carries them only where it declares the Amazon Web Services type
    /// itself.
    #[must_use]
    pub fn carries_aws_credentials(&self, connection_id: &str) -> bool {
        match self.overridden.get(connection_id) {
            Some(declared) => declared.as_deref().is_some_and(|declared| {
                AWS_CREDENTIAL_CONNECTION_TYPES
                    .iter()
                    .any(|carrying| declared.eq_ignore_ascii_case(carrying))
            }),
            None => true,
        }
    }

    /// Whether the run's OWN credential source is still in place: every connection the
    /// environment provides is either untouched or overridden with one of the Amazon Web Services
    /// type.
    ///
    /// A definition that overrode one of them with another type left the run without the
    /// credential provider its tasks' calls are made with, so those calls locate none
    /// ([`crate::state::run_object_cli`]).
    #[must_use]
    pub fn provides_aws_credentials(&self) -> bool {
        PROVIDED_AWS_CONNECTIONS
            .iter()
            .all(|provided| self.carries_aws_credentials(provided))
    }

    /// The connection a task USES: the one it names, else the one its operator takes by default.
    ///
    /// An Apache Airflow operator takes its connection in a parameter with a default of its own —
    /// the analytics operators' `duckdb_conn_id` defaults to `duckdb_default` and the Amazon
    /// provider's `aws_conn_id` to `aws_default` — so a task that names none still uses one, and
    /// a definition that overrode THAT connection decides what its calls carry.
    #[must_use]
    pub fn connection_of_task(
        connection_id: Option<&str>,
        operator: Option<&str>,
    ) -> String {
        if let Some(named) = connection_id {
            return named.to_string();
        }
        let analytics = operator.is_some_and(super::declared_operators::is_analytics_operator);
        if analytics {
            ANALYTICS_DEFAULT_CONNECTION.to_string()
        } else {
            AWS_DEFAULT_CONNECTION.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ConnectionFields, RunConnections, ANALYTICS_DEFAULT_CONNECTION, AWS_DEFAULT_CONNECTION,
        CONNECTION_FIELD_NAMES, CONNECTION_VARIABLE_PREFIX,
    };
    use std::collections::BTreeMap;

    /// RULE: a connection a definition did not override carries the run's Amazon Web Services
    /// credentials, and an override carries them only where it declares the Amazon Web Services
    /// type itself.
    ///
    /// The rows span what the rule generalises over: the FORM the override is written in (a
    /// mapping of fields, a sequence entry naming its own identifier, a mapping straight to the
    /// type), which connection it overrides (each of the provided ones, and one the environment
    /// does not provide), and the type it declares (the Amazon Web Services one in either case,
    /// another type, none at all).
    #[test]
    fn only_an_override_of_the_aws_type_carries_the_runs_credentials() {
        // (case, the definition, the connection asked about, whether it carries credentials,
        //  whether the run's own credential source is still in place).
        let rows: &[(&str, &str, &str, bool, bool)] = &[
            (
                "a definition declaring no connection at all",
                "tasks:\n  - id: only\n",
                "duckdb_default",
                true,
                true,
            ),
            (
                "the default analytics connection overridden without the aws type",
                "connections:\n  duckdb_default:\n    conn_type: duckdb\ntasks:\n  - id: only\n",
                "duckdb_default",
                false,
                false,
            ),
            (
                "the same override written as the type itself",
                "connections:\n  duckdb_default: duckdb\ntasks:\n  - id: only\n",
                "duckdb_default",
                false,
                false,
            ),
            (
                "the same override written as a sequence entry",
                "connections:\n  - conn_id: duckdb_default\n    conn_type: duckdb\ntasks:\n  \
                 - id: only\n",
                "duckdb_default",
                false,
                false,
            ),
            (
                "an override that declares no type at all",
                "connections:\n  duckdb_default:\n    host: localhost\ntasks:\n  - id: only\n",
                "duckdb_default",
                false,
                false,
            ),
            (
                "the same connection overridden WITH the aws type",
                "connections:\n  duckdb_default:\n    conn_type: aws\ntasks:\n  - id: only\n",
                "duckdb_default",
                true,
                true,
            ),
            (
                "the same connection overridden with the engine's own aws-backed type",
                "connections:\n  duckdb_default:\n    conn_type: duckdb_aws\ntasks:\n  \
                 - id: only\n",
                "duckdb_default",
                true,
                true,
            ),
            (
                "the aws type spelled in another case",
                "connections:\n  duckdb_default:\n    conn_type: AWS\ntasks:\n  - id: only\n",
                "duckdb_default",
                true,
                true,
            ),
            (
                "the default Amazon connection overridden without the aws type",
                "connections:\n  aws_default:\n    conn_type: http\ntasks:\n  - id: only\n",
                "aws_default",
                false,
                false,
            ),
            (
                "a connection the environment does not provide, overridden",
                "connections:\n  warehouse:\n    conn_type: postgres\ntasks:\n  - id: only\n",
                "warehouse",
                false,
                true,
            ),
            (
                "the connections declared one mapping in, under the DAG's own id",
                "pipeline:\n  connections:\n    duckdb_default:\n      conn_type: duckdb\n  \
                 tasks:\n    - id: only\n",
                "duckdb_default",
                false,
                false,
            ),
        ];
        for (case, definition, connection_id, carries, provides) in rows {
            let connections = RunConnections::of(Some(definition), &BTreeMap::new());
            let answered = connections.carries_aws_credentials(connection_id);
            assert_eq!(
                answered, *carries,
                "case {case:?}: expected {connection_id:?} to carry credentials = {carries}, got \
                 {answered} from {connections:?}"
            );
            let in_place = connections.provides_aws_credentials();
            assert_eq!(
                in_place, *provides,
                "case {case:?}: expected the run's own credential source in place = {provides}, \
                 got {in_place} from {connections:?}"
            );
        }
    }

    /// One row of the table below: the case, the definition, the connection the task names, the
    /// operator it declares, and whether its calls carry a credential.
    type TaskConnectionRow<'a> = (&'static str, &'a str, Option<&'a str>, Option<&'a str>, bool);

    /// RULE: a task that names no connection uses the one its OPERATOR takes by default, so
    /// what its calls carry is what that connection carries.
    #[test]
    fn a_task_carries_the_credential_its_connection_does() {
        let overridden = format!(
            "connections:\n  {ANALYTICS_DEFAULT_CONNECTION}:\n    conn_type: duckdb\ntasks:\n  \
             - id: only\n"
        );
        // (case, the definition, the connection the task names, the operator it declares,
        //  whether its calls carry a credential).
        let rows: &[TaskConnectionRow] = &[
            (
                "no override, no named connection",
                "tasks:\n  - id: only\n",
                None,
                Some("BashOperator"),
                true,
            ),
            (
                "no override, a named provided connection",
                "tasks:\n  - id: only\n",
                Some(AWS_DEFAULT_CONNECTION),
                None,
                true,
            ),
            (
                "the analytics connection overridden, an analytics operator naming none",
                &overridden,
                None,
                Some("airflow.providers.duckdb.operators.duckdb.DuckDBExecuteQueryOperator"),
                false,
            ),
            (
                "the analytics connection overridden, a command-line operator naming none",
                &overridden,
                None,
                Some("BashOperator"),
                true,
            ),
            (
                "the analytics connection overridden and named",
                &overridden,
                Some(ANALYTICS_DEFAULT_CONNECTION),
                Some("BashOperator"),
                false,
            ),
        ];
        for (case, definition, connection_id, operator, expected) in rows {
            let connections = RunConnections::of(Some(definition), &BTreeMap::new());
            let used = RunConnections::connection_of_task(*connection_id, *operator);
            let answered = connections.carries_aws_credentials(&used);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected a task using {used:?} to carry a credential = \
                 {expected}, got {answered}"
            );
        }
    }

    /// RULE: the environment a run executes with declares a connection too — an Apache Airflow
    /// deployment stores one in `AIRFLOW_CONN_<ID>`, whose value states the connection's type —
    /// so a workflow whose `Environment` carries one of those overrides that connection exactly
    /// as the definition does.
    ///
    /// The rows span what the rule generalises over: the FORM the value states the type in (a
    /// connection URI, a JSON document, a value that states none), the type it states (the
    /// Amazon Web Services one and another), and the case the variable's own name is written in.
    #[test]
    fn a_connection_stored_in_the_environment_overrides_the_provided_one() {
        // (case, the variable's name, its value, the connection asked about, whether it carries
        //  Amazon Web Services credentials).
        let rows: &[(&str, &str, &str, &str, bool)] = &[
            (
                "the analytics connection stored as a plain URI",
                "AIRFLOW_CONN_DUCKDB_DEFAULT",
                "duckdb://",
                ANALYTICS_DEFAULT_CONNECTION,
                false,
            ),
            (
                "the same connection stored with the aws type",
                "AIRFLOW_CONN_DUCKDB_DEFAULT",
                "aws://",
                ANALYTICS_DEFAULT_CONNECTION,
                true,
            ),
            (
                "the connection stored with the engine's own aws-backed type",
                "AIRFLOW_CONN_DUCKDB_DEFAULT",
                "duckdb_aws://",
                ANALYTICS_DEFAULT_CONNECTION,
                true,
            ),
            (
                "a connection stored as a JSON document",
                "AIRFLOW_CONN_DUCKDB_DEFAULT",
                "{\"conn_type\": \"duckdb\", \"host\": \"memory\"}",
                ANALYTICS_DEFAULT_CONNECTION,
                false,
            ),
            (
                "a JSON document of the aws type",
                "AIRFLOW_CONN_AWS_DEFAULT",
                "{\"conn_type\": \"aws\", \"extra\": {}}",
                AWS_DEFAULT_CONNECTION,
                true,
            ),
            (
                "a value that states no type at all",
                "AIRFLOW_CONN_DUCKDB_DEFAULT",
                "memory",
                ANALYTICS_DEFAULT_CONNECTION,
                false,
            ),
            (
                "a URI with a host and a path after the scheme",
                "AIRFLOW_CONN_DUCKDB_DEFAULT",
                "duckdb:///tmp/warehouse.db",
                ANALYTICS_DEFAULT_CONNECTION,
                false,
            ),
            (
                "a variable naming another connection entirely",
                "AIRFLOW_CONN_WAREHOUSE",
                "postgres://host/db",
                ANALYTICS_DEFAULT_CONNECTION,
                true,
            ),
        ];
        for (case, name, value, connection_id, expected) in rows {
            assert!(
                name.starts_with(CONNECTION_VARIABLE_PREFIX),
                "case {case:?}: the rows name variables of the connection family"
            );
            let variables =
                BTreeMap::from([((*name).to_string(), (*value).to_string())]);
            let connections = RunConnections::of(None, &variables);
            let answered = connections.carries_aws_credentials(connection_id);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {connection_id:?} to carry credentials = {expected}, \
                 got {answered} from {connections:?}"
            );
        }
    }

    /// RULE: the value a connection is stored in states its fields — a connection URI states
    /// them in its authority, path and query, a JSON document in its members — and a field
    /// the value does not carry is none.
    ///
    /// The rows span what the rule generalises over: the FORM the value takes (a URI, a
    /// document), which components it carries (user info with and without a password, a port,
    /// a schema, a query), how a value is written (percent-escaped, a number, a nested
    /// document), and values that state no fields at all. The field names asked about are
    /// [`CONNECTION_FIELD_NAMES`], the attributes an Apache Airflow template reads a
    /// connection's own fields with.
    #[test]
    fn the_stored_value_states_a_connections_fields() {
        // (case, the stored value, the field, what it states for it)
        let rows: &[(&str, &str, &str, Option<&str>)] = &[
            (
                "a URI's host",
                "postgres://reader:secret@db.internal:5432/analytics?sslmode=require",
                "host",
                Some("db.internal"),
            ),
            (
                "the same URI's type",
                "postgres://reader:secret@db.internal:5432/analytics?sslmode=require",
                "conn_type",
                Some("postgres"),
            ),
            (
                "its login",
                "postgres://reader:secret@db.internal:5432/analytics?sslmode=require",
                "login",
                Some("reader"),
            ),
            (
                "its password",
                "postgres://reader:secret@db.internal:5432/analytics?sslmode=require",
                "password",
                Some("secret"),
            ),
            (
                "its port",
                "postgres://reader:secret@db.internal:5432/analytics?sslmode=require",
                "port",
                Some("5432"),
            ),
            (
                "its schema",
                "postgres://reader:secret@db.internal:5432/analytics?sslmode=require",
                "schema",
                Some("analytics"),
            ),
            (
                "its extra configuration",
                "postgres://reader:secret@db.internal:5432/analytics?sslmode=require",
                "extra",
                Some("sslmode=require"),
            ),
            (
                "a URI carrying a host alone",
                "https://api.example.com",
                "host",
                Some("api.example.com"),
            ),
            (
                "the port of a URI that states none",
                "https://api.example.com",
                "port",
                None,
            ),
            (
                "the login of a URI that states none",
                "https://api.example.com",
                "login",
                None,
            ),
            (
                "user info without a password",
                "mysql://reader@db.internal/sales",
                "login",
                Some("reader"),
            ),
            (
                "the password of that same value",
                "mysql://reader@db.internal/sales",
                "password",
                None,
            ),
            (
                "a percent-escaped password",
                "postgres://reader:p%40ss%3Aword@db.internal/sales",
                "password",
                Some("p@ss:word"),
            ),
            (
                "the host of that same value, read past the escaped separator",
                "postgres://reader:p%40ss%3Aword@db.internal/sales",
                "host",
                Some("db.internal"),
            ),
            (
                "a host written as a port-less address with a path",
                "duckdb:///tmp/warehouse.db",
                "schema",
                Some("tmp/warehouse.db"),
            ),
            (
                "a document's host",
                "{\"conn_type\":\"postgres\",\"host\":\"json.internal\",\"port\":5432}",
                "host",
                Some("json.internal"),
            ),
            (
                "a document's numeric port",
                "{\"conn_type\":\"postgres\",\"host\":\"json.internal\",\"port\":5432}",
                "port",
                Some("5432"),
            ),
            (
                "a document's nested extra configuration",
                "{\"conn_type\":\"aws\",\"extra\":{\"region_name\":\"us-west-2\"}}",
                "extra",
                Some("{\"region_name\":\"us-west-2\"}"),
            ),
            (
                "a member the document sets to null",
                "{\"conn_type\":\"aws\",\"host\":null}",
                "host",
                None,
            ),
            ("a value that is no connection at all", "memory", "host", None),
            (
                "a name that is not one of the fields",
                "https://api.example.com",
                "region_name",
                None,
            ),
        ];
        for (case, value, field, expected) in rows {
            let fields = ConnectionFields::of(value);
            let actual = fields.field(field);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the {field:?} of {value:?} to be {expected:?}, got \
                 {actual:?}"
            );
        }

        // Every name the rows ask about beside the one outside the rule is a field a
        // template reads off a connection.
        for (case, _, field, _) in rows {
            assert!(
                CONNECTION_FIELD_NAMES.contains(field) || *field == "region_name",
                "case {case:?}: {field:?} is not one of the connection's own fields"
            );
        }
    }
}
