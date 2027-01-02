// SPDX-License-Identifier: CC0-1.0

//! The environment ONE workflow run executes with: the variables its version's
//! `Environment` froze, the Apache Airflow variables its tasks look up, and which names a
//! request may put in that map at all.
//!
//! `Environment` "contains the environment variables that tasks in a workflow use during
//! execution" and `Environment$Variables` is "a map of environment variable names to
//! values. Your workflow tasks use these variables while they run"
//! (`smithy_query(query="shape", shape="Environment")`). Two different things follow from
//! that, and both are served here.
//!
//! # Which names the map may carry
//!
//! "Names that start with `AWS_` or `AIRFLOW__` are reserved. You can use the following
//! Apache Airflow secrets backend settings, which are exceptions" — the three the member's
//! own documentation lists ([`SECRETS_BACKEND_KEY`], [`SECRETS_BACKEND_KWARGS_KEY`] and the
//! [`SECRETS_BACKEND_KWARG_PREFIX`] family). A request naming any other reserved key asks
//! for a configuration the service does not deploy, so it is refused with the modelled
//! `ValidationException` and nothing is created or appended
//! ([`check_environment_variables`]), by every operation that accepts the member.
//!
//! # What the variables DO while a run executes
//!
//! A task's declared command line is the program its execution performs
//! ([`super::declared_runtime`]), so the variables the version froze are the ENVIRONMENT
//! that program is given: a command reading `$NAME` reads the value the map holds under
//! `NAME`.
//!
//! An Apache Airflow task also reaches a VARIABLE through its command's own template
//! (`{{ var.value.<name> }}`), which is rendered by a Jinja engine ([`rendered_command`])
//! rather than by anything that reads the template language here, and where a run's workers
//! are configured with a secrets backend that name is looked up in the store the backend
//! names. The one this service serves is Secrets Manager
//! ([`SECRETS_MANAGER_BACKEND_CLASS`]): the lookup is a `GetSecretValue` for the secret the
//! backend's `variables_prefix` and `sep` address ([`SecretsBackend::secret_id_of`]), made
//! per run over the in-process callback into this same emulator, so a value that changes
//! between two runs reaches the second one with no update of the workflow. A name the
//! backend's `variables_lookup_pattern` excludes is not asked for at all, and a lookup the
//! store answers nothing for falls back to the value the version's own `Environment` carries
//! for that name — the order Apache Airflow resolves a variable in.
//!
//! A CONNECTION (`{{ conn.<id>.<field> }}`) is resolved exactly the same way, because it is
//! the same backend: the lookup is a `GetSecretValue` under that backend's
//! `connections_prefix` ([`SecretsBackend::connection_secret_id_of`]), an identifier its
//! `connections_lookup_pattern` excludes is not asked for, and a connection the store serves
//! nothing for falls back to the one the version's own `Environment` carries under the
//! `AIRFLOW_CONN_<ID>` spelling a deployment stores a connection in
//! ([`RunEnvironment::connection_values`]). The fields a template then reads off it are the
//! ones that stored value states ([`super::declared_connections::ConnectionFields`]).
//!
//! Nothing is invented: a value is one Secrets Manager served or one the caller's own
//! `Environment` carries, and a name neither answers is left in the command exactly as the
//! definition wrote it.

use std::collections::{BTreeMap, BTreeSet};

use crate::ops::types::{Environment, ValidationException, ValidationExceptionField};

/// `AIRFLOW__WORKERS__SECRETS_BACKEND` — "the secrets backend class that workers use", the
/// first of the three reserved-prefix exceptions `Environment$Variables` documents.
pub const SECRETS_BACKEND_KEY: &str = "AIRFLOW__WORKERS__SECRETS_BACKEND";

/// `AIRFLOW__WORKERS__SECRETS_BACKEND_KWARGS` — "the keyword arguments for the secrets
/// backend, as a JSON string".
pub const SECRETS_BACKEND_KWARGS_KEY: &str = "AIRFLOW__WORKERS__SECRETS_BACKEND_KWARGS";

/// `AIRFLOW__WORKERS__SECRETS_BACKEND_KWARG__*` — "names with this prefix, for additional
/// secrets backend configuration": each such name supplies ONE keyword argument, the name
/// after the prefix.
pub const SECRETS_BACKEND_KWARG_PREFIX: &str = "AIRFLOW__WORKERS__SECRETS_BACKEND_KWARG__";

/// The prefixes `Environment$Variables` reserves: "names that start with `AWS_` or
/// `AIRFLOW__` are reserved".
const RESERVED_NAME_PREFIXES: &[&str] = &["AWS_", "AIRFLOW__"];

/// The names the service reserves beside those prefixes, as its refusal lists them.
///
/// Recorded behaviour: a `CreateWorkflow` carrying a reserved key is refused with a
/// `ValidationException` whose sentence states this list verbatim, so the list is the
/// refusal's own fixed text and the names in it are what the service holds back for the
/// run environment it builds itself.
pub const RESERVED_VARIABLE_NAMES: &[&str] = &[
    "PYTHONPATH",
    "PATH",
    "HOME",
    "TMPDIR",
    "AIRFLOW_HOME",
    "PYTHONUNBUFFERED",
    "LC_CTYPE",
    "OVERDRIVE__CMK__CUSTOMER_KMS_KEY_ARN",
    "OVERDRIVE__CMK__WORKFLOW_ARN",
    "OVERDRIVE__CMK__CUSTOMER_ACCOUNT",
];

/// The secrets backend class this service RESOLVES a variable through: the Apache Airflow
/// Amazon provider's Secrets Manager backend, which is the store this emulator holds
/// secrets in.
pub const SECRETS_MANAGER_BACKEND_CLASS: &str =
    "airflow.providers.amazon.aws.secrets.secrets_manager.SecretsManagerBackend";

/// The keyword argument naming where in Secrets Manager the backend looks a VARIABLE up,
/// and the prefix Apache Airflow's own backend defaults it to.
const VARIABLES_PREFIX_KWARG: &str = "variables_prefix";
const DEFAULT_VARIABLES_PREFIX: &str = "airflow/variables";

/// The keyword argument naming what goes between the prefix and the variable name, and the
/// separator the backend defaults it to.
const SEPARATOR_KWARG: &str = "sep";
const DEFAULT_SEPARATOR: &str = "/";

/// The keyword argument naming which variables are looked up in the store at all: a name
/// the pattern does not match is never asked for.
const VARIABLES_LOOKUP_PATTERN_KWARG: &str = "variables_lookup_pattern";

/// The keyword argument naming where in Secrets Manager the backend looks a CONNECTION up,
/// and the prefix Apache Airflow's own backend defaults it to.
const CONNECTIONS_PREFIX_KWARG: &str = "connections_prefix";
const DEFAULT_CONNECTIONS_PREFIX: &str = "airflow/connections";

/// The keyword argument naming which connections are looked up in the store at all, which is
/// to a connection identifier what [`VARIABLES_LOOKUP_PATTERN_KWARG`] is to a variable name.
const CONNECTIONS_LOOKUP_PATTERN_KWARG: &str = "connections_lookup_pattern";

/// How large the automaton compiled from that pattern may be.
///
/// The ceiling is the emulator's own: the pattern is caller-supplied, so what compiling it
/// may hold is bounded as well as what it matches. It is set well past any pattern naming a
/// prefix or a handful of alternatives.
const MAX_LOOKUP_PATTERN_PROGRAM_BYTES: usize = 64 * 1024;

/// How many distinct variable names ONE run resolves through the backend.
///
/// The ceiling is the emulator's own, not a published service limit: a run's lookups are
/// driven by a caller-supplied definition, and each one is a call into another service, so
/// what one definition can ask for is bounded. It is set well past the handful of variables
/// a task's command line reads.
pub const MAX_RESOLVED_VARIABLES: usize = 64;

/// How many distinct connections ONE run resolves through the backend, bounded for the same
/// reason and set the same way: a definition's tasks read a handful of connections.
pub const MAX_RESOLVED_CONNECTIONS: usize = 64;

/// How many bytes of ONE resolved value a run carries into its tasks' commands. A longer
/// value is cut to fit on a character boundary rather than dropped, so what the store
/// served still reaches the command.
pub const MAX_RESOLVED_VALUE_BYTES: usize = 4 * 1024;

/// The opening and closing delimiters of a template expression in a task's command.
/// The prefix an Apache Airflow worker reads a variable from its ENVIRONMENT under, which is
/// the name the variable itself has, uppercased.
const AIRFLOW_VAR_PREFIX: &str = "AIRFLOW_VAR_";

/// What the refusal of a reserved variable name is keyed by: the wire path of the member
/// the offending names arrived in.
pub const ENVIRONMENT_VARIABLES_MEMBER: &str = "Environment.Variables";

/// Whether `name` is one of the names `Environment$Variables` reserves.
///
/// The three secrets backend settings the member documents as exceptions are NOT reserved,
/// however they are spelled relative to the prefixes: that is what the exception means.
pub fn is_reserved_variable_name(name: &str) -> bool {
    if name == SECRETS_BACKEND_KEY
        || name == SECRETS_BACKEND_KWARGS_KEY
        || name.starts_with(SECRETS_BACKEND_KWARG_PREFIX)
    {
        return false;
    }
    RESERVED_VARIABLE_NAMES.contains(&name)
        || RESERVED_NAME_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

/// Refuse an `Environment` whose `Variables` name a key this service reserves.
///
/// What the refusal STATES is the condition it refuses on: the offending names, taken from
/// the request, and then the rule itself — the reserved prefixes, the secrets backend
/// exception, and the names reserved beside the prefixes. The names are listed in one
/// total order, because the map they came in is unordered on the wire and two reads of one
/// request must state the same sentence.
///
/// Judged by every operation that ACCEPTS the member, before anything is minted or
/// appended, so a refused request leaves the store exactly as it was.
pub fn check_environment_variables(
    environment: Option<&Environment>,
) -> Result<(), ValidationException> {
    let refused: Vec<&str> = environment
        .and_then(|environment| environment.variables.as_ref())
        .map(|variables| {
            let mut names: Vec<&str> = variables
                .keys()
                .map(String::as_str)
                .filter(|name| is_reserved_variable_name(name))
                .collect();
            names.sort_unstable();
            names
        })
        .unwrap_or_default();
    if refused.is_empty() {
        return Ok(());
    }
    let message = reserved_keys_message(&refused);
    Err(ValidationException {
        message: message.clone(),
        reason: super::REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: ENVIRONMENT_VARIABLES_MEMBER.to_string(),
            message,
        }]),
    })
}

/// The sentence a reserved variable name is refused with: the names the request carried,
/// then the rule, both bracketed the way the service states them.
fn reserved_keys_message(refused: &[&str]) -> String {
    format!(
        "Environment contains reserved keys: [{}]. Keys starting with 'AWS_' or 'AIRFLOW__' \
         are reserved, except for secrets backend configuration. The following keys are also \
         reserved: [{}].",
        refused.join(", "),
        RESERVED_VARIABLE_NAMES.join(", ")
    )
}

/// The environment ONE run executes with: the variables its version froze and the Apache
/// Airflow variables resolved for this run.
#[derive(Debug, Clone, Default)]
pub struct RunEnvironment {
    /// `Environment$Variables` as the run's version froze them — the environment each of
    /// its tasks' programs is given.
    variables: BTreeMap<String, String>,
    /// What the configured secrets backend served for each variable name this run's tasks
    /// look up. Empty for a run whose version configures no backend this service resolves,
    /// and for one whose lookups the store answered nothing for.
    resolved: BTreeMap<String, String>,
    /// The same for each CONNECTION its tasks read: the value the backend served for that
    /// connection identifier, which the value the version's own `Environment` carries for it
    /// is the fallback to ([`Self::connection_values`]).
    resolved_connections: BTreeMap<String, String>,
    /// WHICH RUN this is, once the run it belongs to has been recorded ([`RunContext`]) —
    /// `None` while the environment describes no particular run, whose tasks then read no run
    /// of their own.
    run_context: Option<RunContext>,
}

impl RunEnvironment {
    /// The environment a version's `Environment` alone describes: the variables it froze,
    /// with nothing resolved through a backend.
    pub fn of(environment: Option<&Environment>) -> Self {
        Self {
            variables: environment_variables(environment),
            resolved: BTreeMap::new(),
            resolved_connections: BTreeMap::new(),
            run_context: None,
        }
    }

    /// The same environment, executing THE RUN `run_id` names: what its tasks read as the run
    /// they belong to ([`RunContext`]).
    #[must_use]
    pub fn for_run(mut self, run_id: &str) -> Self {
        self.run_context = Some(RunContext {
            run_id: run_id.to_string(),
        });
        self
    }

    /// The environment ONE task's program is given: the variables the version froze, and the
    /// values an Apache Airflow worker puts in a task's own environment before it runs the
    /// command ([`RunContext::task_environment`]).
    #[must_use]
    pub fn task_variables(&self, task_id: &str) -> BTreeMap<String, String> {
        let mut variables = self.variables.clone();
        if let Some(context) = self.run_context.as_ref() {
            variables.extend(context.task_environment(task_id));
        }
        variables
    }

    /// WHICH RUN this environment executes, and `None` for one that describes no particular
    /// run.
    #[must_use]
    pub fn run_context(&self) -> Option<&RunContext> {
        self.run_context.as_ref()
    }

    /// The environment each task's program is given.
    pub fn variables(&self) -> &BTreeMap<String, String> {
        &self.variables
    }

    /// The value every Apache Airflow variable this run can read has, keyed by the name a
    /// template reads it under: what the secrets backend served, over what this version's own
    /// `Environment` carries for that name — under the name itself, which is the spelling a
    /// recorded run falls back to (a recorded workflow carries each looked-up name as an
    /// `Environment.Variables` entry and its task reads that value once Secrets Manager holds
    /// none), and under the [`AIRFLOW_VAR_PREFIX`] spelling an Apache Airflow worker reads a
    /// variable from its environment by.
    pub fn variable_values(&self) -> BTreeMap<String, String> {
        let mut values: BTreeMap<String, String> = BTreeMap::new();
        for (name, value) in &self.variables {
            if let Some(variable) = name.strip_prefix(AIRFLOW_VAR_PREFIX) {
                values.insert(variable.to_string(), value.clone());
                values.insert(variable.to_lowercase(), value.clone());
            }
            values.insert(name.clone(), value.clone());
        }
        // What the backend served is the variable's value; the environment is the FALLBACK.
        values.extend(
            self.resolved
                .iter()
                .map(|(name, value)| (name.clone(), value.clone())),
        );
        values
    }

    /// Record what the backend served for `name`, cut to [`MAX_RESOLVED_VALUE_BYTES`].
    fn record(&mut self, name: &str, value: &str) {
        if self.resolved.len() >= MAX_RESOLVED_VARIABLES {
            return;
        }
        self.resolved
            .insert(name.to_string(), clipped(value).to_string());
    }

    /// The value every Apache Airflow CONNECTION this run can read is stored as, keyed by the
    /// identifier a template reads it under: what the secrets backend served for that
    /// identifier, over what this version's own `Environment` carries for it under the
    /// `AIRFLOW_CONN_<ID>` spelling an Apache Airflow deployment stores a connection in
    /// ([`super::declared_connections::CONNECTION_VARIABLE_PREFIX`]) — the order Apache
    /// Airflow resolves a connection in.
    ///
    /// An identifier is read in lower case, which is the spelling the environment's own
    /// upper-case variable name stands for.
    pub fn connection_values(&self) -> BTreeMap<String, String> {
        let mut values: BTreeMap<String, String> = BTreeMap::new();
        for (name, value) in &self.variables {
            let Some(connection_id) =
                name.strip_prefix(super::declared_connections::CONNECTION_VARIABLE_PREFIX)
            else {
                continue;
            };
            if connection_id.is_empty() {
                continue;
            }
            values.insert(connection_id.to_ascii_lowercase(), value.clone());
        }
        // What the backend served is the connection; the environment is the FALLBACK.
        values.extend(
            self.resolved_connections
                .iter()
                .map(|(connection_id, value)| (connection_id.clone(), value.clone())),
        );
        values
    }

    /// Record what the backend served for the connection `connection_id`, cut the same way a
    /// resolved variable's value is.
    fn record_connection(&mut self, connection_id: &str, value: &str) {
        if self.resolved_connections.len() >= MAX_RESOLVED_CONNECTIONS {
            return;
        }
        self.resolved_connections
            .insert(connection_id.to_ascii_lowercase(), clipped(value).to_string());
    }
}

/// WHICH RUN a task executes in, as its command's template and its own environment read it.
///
/// An Apache Airflow task's fields are rendered with the context of the run executing them, and
/// `run_id` is "the run_id of the current DAG run" in Apache Airflow's templates reference —
/// which is how a definition writes a command whose output is the run's own
/// (`s3://bucket/out/{{ run_id }}.csv`). The same worker puts that context in the task's
/// environment before it runs the command, under the `AIRFLOW_CTX_` names Apache Airflow's own
/// `BashOperator` exports ([`Self::task_environment`]), which is how a command reads it as a
/// shell variable instead.
///
/// It holds the run's own identity alone: every other value of that context belongs to a
/// schedule, a try or a map index this service does not report, and a template naming one is
/// left as the definition wrote it rather than given a value nothing here resolved.
#[derive(Debug, Clone)]
pub struct RunContext {
    /// `RunId`: the run this task executes in, as this service minted it.
    run_id: String,
}

/// The name Apache Airflow's `BashOperator` exports the run's identifier under in the task's
/// own environment.
const RUN_ID_ENVIRONMENT_NAME: &str = "AIRFLOW_CTX_DAG_RUN_ID";

/// The same for the identifier of the task being executed.
const TASK_ID_ENVIRONMENT_NAME: &str = "AIRFLOW_CTX_TASK_ID";

impl RunContext {
    /// The run this context is of.
    #[must_use]
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// What an Apache Airflow worker puts in the environment of the task `task_id` before it
    /// runs that task's command: the run and the task it is executing.
    #[must_use]
    fn task_environment(&self, task_id: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            (
                RUN_ID_ENVIRONMENT_NAME.to_string(),
                self.run_id.clone(),
            ),
            (TASK_ID_ENVIRONMENT_NAME.to_string(), task_id.to_string()),
        ])
    }
}

/// `value`, cut to [`MAX_RESOLVED_VALUE_BYTES`] on a character boundary.
fn clipped(value: &str) -> &str {
    if value.len() <= MAX_RESOLVED_VALUE_BYTES {
        return value;
    }
    let mut end = MAX_RESOLVED_VALUE_BYTES;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

/// `Environment$Variables` as a map in one total order, so what a run's tasks are given is
/// the same whichever order the request's own map iterates in.
fn environment_variables(environment: Option<&Environment>) -> BTreeMap<String, String> {
    environment
        .and_then(|environment| environment.variables.as_ref())
        .map(|variables| {
            variables
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The secrets backend a run's workers are configured with: where in Secrets Manager a
/// variable or a connection is looked up, and which names are looked up at all.
#[derive(Debug, Clone)]
pub struct SecretsBackend {
    /// `variables_prefix`: what the secret a variable lookup reads is addressed under.
    variables_prefix: String,
    /// `connections_prefix`: the same for the secret a connection lookup reads.
    connections_prefix: String,
    /// `sep`: what goes between a prefix and the variable's or connection's own name.
    separator: String,
    /// `variables_lookup_pattern`: the variable names that are looked up in the store at
    /// all, and `None` when the configuration names no pattern, in which case every name is.
    lookup_pattern: Option<::regex::Regex>,
    /// `connections_lookup_pattern`: the same over connection identifiers.
    connections_lookup_pattern: Option<::regex::Regex>,
}

impl SecretsBackend {
    /// The secret id the variable `name` is looked up under, and `None` for a name this
    /// backend's `variables_lookup_pattern` excludes — which is never asked for.
    pub fn secret_id_of(&self, name: &str) -> Option<String> {
        Self::addressed(
            &self.variables_prefix,
            self.lookup_pattern.as_ref(),
            &self.separator,
            name,
        )
    }

    /// The secret id the connection `connection_id` is looked up under, and `None` for an
    /// identifier this backend's `connections_lookup_pattern` excludes.
    pub fn connection_secret_id_of(&self, connection_id: &str) -> Option<String> {
        Self::addressed(
            &self.connections_prefix,
            self.connections_lookup_pattern.as_ref(),
            &self.separator,
            connection_id,
        )
    }

    /// The secret id a lookup of `name` under `prefix` addresses, and `None` for a name
    /// `pattern` excludes.
    ///
    /// A lookup pattern is matched at the START of the name, which is how the backend
    /// applies it: a pattern naming a prefix admits the names carrying that prefix, and a
    /// name that merely holds the pattern somewhere inside it is excluded like any other the
    /// pattern does not begin.
    fn addressed(
        prefix: &str,
        pattern: Option<&::regex::Regex>,
        separator: &str,
        name: &str,
    ) -> Option<String> {
        if pattern.is_some_and(|pattern| !pattern.is_match(name)) {
            return None;
        }
        if prefix.is_empty() {
            return Some(name.to_string());
        }
        Some(format!("{prefix}{separator}{name}"))
    }
}

/// The secrets backend the variables `variables` configure, and `None` when they configure
/// none this service resolves a variable through.
pub fn configured_backend(variables: &BTreeMap<String, String>) -> Option<SecretsBackend> {
    let class = variables.get(SECRETS_BACKEND_KEY)?;
    if class != SECRETS_MANAGER_BACKEND_CLASS {
        return None;
    }
    let kwargs = backend_kwargs(variables);
    Some(SecretsBackend {
        variables_prefix: kwargs
            .get(VARIABLES_PREFIX_KWARG)
            .cloned()
            .unwrap_or_else(|| DEFAULT_VARIABLES_PREFIX.to_string()),
        connections_prefix: kwargs
            .get(CONNECTIONS_PREFIX_KWARG)
            .cloned()
            .unwrap_or_else(|| DEFAULT_CONNECTIONS_PREFIX.to_string()),
        separator: kwargs
            .get(SEPARATOR_KWARG)
            .cloned()
            .unwrap_or_else(|| DEFAULT_SEPARATOR.to_string()),
        lookup_pattern: lookup_pattern(kwargs.get(VARIABLES_LOOKUP_PATTERN_KWARG)),
        connections_lookup_pattern: lookup_pattern(kwargs.get(CONNECTIONS_LOOKUP_PATTERN_KWARG)),
    })
}

/// The engine a configured lookup pattern compiles to, ANCHORED at the start of the name the
/// backend matches it against, and `None` for a configuration naming no pattern — in which
/// case every name is looked up.
fn lookup_pattern(configured: Option<&String>) -> Option<::regex::Regex> {
    let pattern = configured?;
    // The pattern is a value of the request's own map, so what it may COMPILE to is
    // bounded here as well as in length by the member's own `@length`: the engine is
    // held to a compiled size, and a pattern past it configures no lookup filter
    // rather than a large automaton.
    ::regex::RegexBuilder::new(&format!("\\A(?:{pattern})"))
        .size_limit(MAX_LOOKUP_PATTERN_PROGRAM_BYTES)
        .build()
        .ok()
}

/// The keyword arguments the configuration hands the backend: the JSON document
/// [`SECRETS_BACKEND_KWARGS_KEY`] carries, plus one argument per
/// [`SECRETS_BACKEND_KWARG_PREFIX`] name, which the member documents as the way to supply
/// "additional secrets backend configuration".
///
/// Only the string-valued members of the document are read: every argument this service
/// acts on names a prefix, a separator or a pattern.
fn backend_kwargs(variables: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut kwargs: BTreeMap<String, String> = BTreeMap::new();
    if let Some(document) = variables.get(SECRETS_BACKEND_KWARGS_KEY) {
        if let Ok(::serde_json::Value::Object(members)) =
            ::serde_json::from_str::<::serde_json::Value>(document)
        {
            for (name, value) in members {
                if let Some(text) = value.as_str() {
                    kwargs.insert(name, text.to_string());
                }
            }
        }
    }
    for (name, value) in variables {
        if let Some(argument) = name.strip_prefix(SECRETS_BACKEND_KWARG_PREFIX) {
            kwargs.insert(argument.to_lowercase(), value.clone());
        }
    }
    kwargs
}

/// The variable names the templates of `definition`'s tasks look up, in one total order.
///
/// What a run has to resolve before it executes: a name no template names is never asked
/// for, so a definition that reads no variable makes no call at all.
pub fn referenced_variable_names(definition: Option<&str>) -> BTreeSet<String> {
    referenced(definition, VARIABLE_ACCESSOR, MAX_RESOLVED_VARIABLES)
}

/// The connection identifiers those same templates read, in one total order — which is to a
/// connection what [`referenced_variable_names`] is to a variable.
pub fn referenced_connection_ids(definition: Option<&str>) -> BTreeSet<String> {
    referenced(definition, CONNECTION_ACCESSOR, MAX_RESOLVED_CONNECTIONS)
        .into_iter()
        .map(|connection_id| connection_id.to_ascii_lowercase())
        .collect()
}

/// The names the templates of `definition`'s tasks read under `accessor`, at most `ceiling`
/// of them.
fn referenced(definition: Option<&str>, accessor: &[&str], ceiling: usize) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for template in declared_templates(definition) {
        for name in accessed_names(&template, accessor, ceiling) {
            if names.len() >= ceiling {
                return names;
            }
            names.insert(name);
        }
    }
    names
}

/// The TEMPLATES a definition's tasks declare: every field of a task whose execution renders
/// one ([`super::workflow_execution`] renders the declared command line and the declared
/// statements alike), in the order the definition writes them.
fn declared_templates(definition: Option<&str>) -> Vec<String> {
    let Some(definition) = definition else {
        return Vec::new();
    };
    super::workflow_definition::declared_tasks(definition)
        .tasks
        .into_iter()
        .flat_map(|task| [task.command, task.sql])
        .flatten()
        .collect()
}

/// How an Apache Airflow template reads a VARIABLE: the `var` and `value` identifiers,
/// followed by the variable's own name.
const VARIABLE_ACCESSOR: &[&str] = &["var", "value"];

/// How one reads a CONNECTION: the `conn` identifier, followed by the connection's own
/// identifier.
const CONNECTION_ACCESSOR: &[&str] = &["conn"];

/// The names the template `template` reads under `accessor`, read off the ENGINE's own token
/// stream rather than by reading the template language a second time: the forms a template
/// names an entry with are `<accessor>.<name>`, `<accessor>['<name>']` and
/// `<accessor>.get('<name>', …)`, each of which is the accessor's own identifiers followed by
/// the name.
///
/// A template the tokenizer cannot read at all names nothing here; the render below reports
/// what the engine makes of it.
fn accessed_names(template: &str, accessor: &[&str], ceiling: usize) -> Vec<String> {
    use ::minijinja::machinery::{tokenize, Token};

    /// How far into the accessor expression — and then into the name that follows it — the
    /// token stream has come.
    #[derive(Clone, Copy)]
    enum At {
        /// `matched` of the accessor's identifiers have been read and the next one is due.
        Identifier(usize),
        /// The same, with the dot between two of them still to come.
        Dot(usize),
        /// The whole accessor has been read: a dot or a subscript opens the name after it.
        Accessor,
        /// That dot has been read: the identifier after it names the entry, or is the
        /// accessor's own `get`.
        Member,
        /// The accessor's `get` has been read: its `(` opens the name.
        Getter,
        /// A subscript, or that `(`, has been opened: the string in it names the entry.
        Quoted,
    }

    // A token that is not the one the walk was waiting for starts the walk again — at the
    // accessor's first identifier when that is what the token itself is.
    let restart = |token: &Token<'_>| match token {
        Token::Ident(first) if Some(first) == accessor.first() => {
            if accessor.len() == 1 {
                At::Accessor
            } else {
                At::Dot(1)
            }
        }
        _ => At::Identifier(0),
    };

    let mut names = Vec::new();
    let mut at = At::Identifier(0);
    let mut tokens = tokenize(template, false, Default::default(), Default::default());
    while let Some(Ok((token, _span))) = tokens.next() {
        at = match (at, &token) {
            (At::Identifier(matched), Token::Ident(name))
                if accessor.get(matched) == Some(name) =>
            {
                if matched + 1 == accessor.len() {
                    At::Accessor
                } else {
                    At::Dot(matched + 1)
                }
            }
            (At::Dot(matched), Token::Dot) => At::Identifier(matched),
            // The attribute form names the entry with the identifier after the dot; the
            // accessor form names it with the first string argument of `get`.
            (At::Accessor, Token::Dot) => At::Member,
            (At::Member, Token::Ident("get")) => At::Getter,
            (At::Member, Token::Ident(name)) => {
                names.push((*name).to_string());
                At::Identifier(0)
            }
            // The subscript form names it with the string inside the brackets, and so does
            // the accessor's first argument.
            (At::Accessor, Token::BracketOpen) | (At::Getter, Token::ParenOpen) => At::Quoted,
            (At::Quoted, Token::Str(name)) => {
                names.push(name.to_string());
                At::Identifier(0)
            }
            // An expression that is not a lookup: nothing is named, and the walk starts
            // looking again.
            _ => restart(&token),
        };
        if names.len() >= ceiling {
            break;
        }
    }
    names
}

/// How many steps ONE render of a task's command may take.
///
/// The budget is the emulator's own ceiling, not a published service limit: a command is
/// caller-supplied and the engine's own fuel is what bounds a template that would otherwise
/// render without end. It is set well past the handful of substitutions a command line makes.
const RENDER_FUEL: u64 = 10_000;

/// How deep one render follows a template's own nesting, for the same reason.
const RENDER_RECURSION_LIMIT: usize = 16;

/// How many bytes ONE rendered command may come to: the program a task declares, with the
/// values its template substituted. A render past it is not the command the task declares, so
/// the command is kept as the definition wrote it.
const MAX_RENDERED_COMMAND_BYTES: usize = 64 * 1024;

/// `command` as THIS run renders it: the Apache Airflow template a task's declared command is,
/// rendered over the variables this run resolved ([`RunEnvironment`]) and the run it executes in
/// ([`RunContext`]).
///
/// An Apache Airflow task's fields are Jinja templates, so the rendering is a Jinja engine's
/// ([`::minijinja`]) rather than something scanned out of the text: every form a template reads
/// a variable with — the attribute, the subscript, the accessor and the filters over them — is
/// the engine's, under this module's own step, depth and size bounds, with nothing of the
/// engine's own surface registered beyond the variables themselves.
///
/// A template the engine cannot render — one that is not a template at all (a command line's
/// own braces), or one naming anything this service does not resolve — leaves the command
/// EXACTLY as the definition wrote it: a command is never given a value this service did not
/// read.
///
/// `task_id` is the task whose command this is, which is what the run context reports as the
/// task being executed.
pub fn rendered_command(command: &str, environment: &RunEnvironment, task_id: &str) -> String {
    // The engine with its own builtin filters and tests, which an Apache Airflow template
    // renders through (`default`, the one a template states its own value for an unheld name
    // with, is one of them), and nothing of this service's own registered beside them.
    let mut engine = ::minijinja::Environment::new();
    // A command line is text a shell reads, so nothing is escaped on its way out, and a name
    // this service does not hold a value for is not rendered as nothing: it fails the render,
    // which keeps the command as written.
    engine.set_auto_escape_callback(|_name| ::minijinja::AutoEscape::None);
    engine.set_undefined_behavior(::minijinja::UndefinedBehavior::Strict);
    engine.set_fuel(Some(RENDER_FUEL));
    engine.set_recursion_limit(RENDER_RECURSION_LIMIT);
    let Ok(template) = engine.template_from_str(command) else {
        return command.to_string();
    };
    // `var.value` is how an Apache Airflow template reads a variable, so the resolved
    // variables are handed over under that name and nothing else is.
    let variables = ::minijinja::Value::from_object(AirflowVariables(environment.variable_values()));
    let mut context: BTreeMap<String, ::minijinja::Value> = BTreeMap::new();
    context.insert(
        "var".to_string(),
        ::minijinja::context! { value => variables },
    );
    context.insert(
        "task".to_string(),
        ::minijinja::context! { task_id => task_id },
    );
    // `conn.<id>` is how an Apache Airflow template reads a CONNECTION, whose own fields it
    // then reads as that value's attributes ([`AirflowConnections`]).
    context.insert(
        "conn".to_string(),
        ::minijinja::Value::from_object(AirflowConnections(environment.connection_values())),
    );
    // The MACROS an Apache Airflow template computes with: `macros.uuid` is "the standard lib's
    // uuid package" in Apache Airflow's templates reference, whose `uuid4()` is a random
    // identifier — which is how a definition writes a command whose output is its own
    // ([`AirflowMacros`]). Only the ones this service can answer are handed over; a template
    // naming any other is left exactly as the definition wrote it.
    context.insert(
        "macros".to_string(),
        ::minijinja::Value::from_object(AirflowMacros),
    );
    // The RUN this task executes in, under the names Apache Airflow's templates reference gives
    // them: `run_id` ("the run_id of the current DAG run"), the `dag_run` whose run it is, and
    // the task instance executing it. An environment that describes no particular run hands
    // over NONE of them, so such a template is left exactly as the definition wrote it rather
    // than rendered with a run nothing here knows.
    if let Some(run) = environment.run_context() {
        let run_id = ::minijinja::Value::from(run.run_id());
        let instance = ::minijinja::context! { run_id => run_id, task_id => task_id };
        context.insert(
            "dag_run".to_string(),
            ::minijinja::context! { run_id => run_id },
        );
        context.insert("run_id".to_string(), run_id);
        context.insert("ti".to_string(), instance.clone());
        context.insert("task_instance".to_string(), instance);
    }
    match template.render(&context) {
        Ok(rendered) if rendered.len() <= MAX_RENDERED_COMMAND_BYTES => rendered,
        _ => command.to_string(),
    }
}

/// The Apache Airflow variables a run resolved, as a template reads them: `var.value.<name>`
/// and `var.value['<name>']` read the value that name has, and `var.value.get('<name>', …)`
/// reads it with the value the template itself states for a name the run holds none for —
/// the accessor an Apache Airflow template defaults a variable through.
///
/// Nothing else is reachable through it: a name the run holds no value for is UNDEFINED, which
/// is what keeps a command the service cannot render whole as the definition wrote it.
#[derive(Debug)]
struct AirflowVariables(BTreeMap<String, String>);

impl ::minijinja::value::Object for AirflowVariables {
    fn get_value(self: &::std::sync::Arc<Self>, key: &::minijinja::Value) -> Option<::minijinja::Value> {
        let name = key.as_str()?;
        self.0
            .get(name)
            .map(|value| ::minijinja::Value::from(value.as_str()))
    }

    fn call_method(
        self: &::std::sync::Arc<Self>,
        _state: &::minijinja::State<'_, '_>,
        method: &str,
        args: &[::minijinja::Value],
    ) -> Result<::minijinja::Value, ::minijinja::Error> {
        if method != ACCESSOR_METHOD {
            return Err(::minijinja::Error::from(
                ::minijinja::ErrorKind::UnknownMethod,
            ));
        }
        let (name, stated): (&str, Option<::minijinja::Value>) =
            ::minijinja::value::from_args(args)?;
        Ok(self
            .0
            .get(name)
            .map(|value| ::minijinja::Value::from(value.as_str()))
            .or(stated)
            .unwrap_or_default())
    }
}

/// The one method the variables answer: the accessor an Apache Airflow template reads a
/// variable through when it states its own value for a name nothing holds.
const ACCESSOR_METHOD: &str = "get";

/// The Apache Airflow connections a run can read, as a template reads them: `conn.<id>` and
/// `conn['<id>']` are the connection stored under that identifier, and `conn.get('<id>')` the
/// same through the accessor — each of them a value whose own attributes are that
/// connection's fields ([`AirflowConnection`]).
///
/// An identifier the run holds no connection for is UNDEFINED, exactly as an unheld variable
/// name is, which keeps a command this service cannot render whole as the definition wrote
/// it.
#[derive(Debug)]
struct AirflowConnections(BTreeMap<String, String>);

impl AirflowConnections {
    /// The connection stored under `connection_id`, as a template reads it.
    fn connection(&self, connection_id: &str) -> Option<::minijinja::Value> {
        let stored = self.0.get(&connection_id.to_ascii_lowercase())?;
        Some(::minijinja::Value::from_object(AirflowConnection {
            connection_id: connection_id.to_ascii_lowercase(),
            fields: super::declared_connections::ConnectionFields::of(stored),
        }))
    }
}

impl ::minijinja::value::Object for AirflowConnections {
    fn get_value(
        self: &::std::sync::Arc<Self>,
        key: &::minijinja::Value,
    ) -> Option<::minijinja::Value> {
        self.connection(key.as_str()?)
    }

    fn call_method(
        self: &::std::sync::Arc<Self>,
        _state: &::minijinja::State<'_, '_>,
        method: &str,
        args: &[::minijinja::Value],
    ) -> Result<::minijinja::Value, ::minijinja::Error> {
        if method != ACCESSOR_METHOD {
            return Err(::minijinja::Error::from(
                ::minijinja::ErrorKind::UnknownMethod,
            ));
        }
        let (connection_id, stated): (&str, Option<::minijinja::Value>) =
            ::minijinja::value::from_args(args)?;
        Ok(self
            .connection(connection_id)
            .or(stated)
            .unwrap_or_default())
    }
}

/// ONE connection a run reads, as a template reads its fields: `conn.<id>.<field>` is the
/// value that connection's own stored document carries for that field
/// ([`super::declared_connections::ConnectionFields`]), and `conn.<id>.conn_id` the
/// identifier it is stored under.
///
/// A field the stored connection does not carry is UNDEFINED rather than given a value of
/// this service's own.
#[derive(Debug)]
struct AirflowConnection {
    /// The identifier the connection is stored under, which is one of the fields a template
    /// reads off it.
    connection_id: String,
    /// The fields the stored value states.
    fields: super::declared_connections::ConnectionFields,
}

/// The name a connection's own identifier is read under.
const CONNECTION_ID_FIELD: &str = "conn_id";

impl ::minijinja::value::Object for AirflowConnection {
    fn get_value(
        self: &::std::sync::Arc<Self>,
        key: &::minijinja::Value,
    ) -> Option<::minijinja::Value> {
        let field = key.as_str()?;
        if field == CONNECTION_ID_FIELD {
            return Some(::minijinja::Value::from(self.connection_id.as_str()));
        }
        self.fields.field(field).map(::minijinja::Value::from)
    }
}

/// The MACROS an Apache Airflow template computes with, as a template reaches them:
/// `macros.uuid` is "the standard lib's `uuid` package" in Apache Airflow's templates reference.
///
/// Only that one is reachable through it, because it is the one this service can answer without
/// inventing anything: `uuid4()` is a random identifier, which is what the standard library's
/// own function answers. Every other name is UNDEFINED, which keeps a command this service
/// cannot render whole exactly as the definition wrote it.
#[derive(Debug)]
struct AirflowMacros;

impl ::minijinja::value::Object for AirflowMacros {
    fn get_value(
        self: &::std::sync::Arc<Self>,
        key: &::minijinja::Value,
    ) -> Option<::minijinja::Value> {
        (key.as_str()? == UUID_MACRO).then(|| ::minijinja::Value::from_object(UuidMacros))
    }
}

/// The name the `uuid` package is reached under, and the function of it a template calls.
const UUID_MACRO: &str = "uuid";
const UUID4_FUNCTION: &str = "uuid4";

/// The `uuid` package, as a template reaches it: `macros.uuid.uuid4()` answers one random
/// identifier, minted per render the way the function itself does.
#[derive(Debug)]
struct UuidMacros;

impl ::minijinja::value::Object for UuidMacros {
    fn call_method(
        self: &::std::sync::Arc<Self>,
        _state: &::minijinja::State<'_, '_>,
        method: &str,
        args: &[::minijinja::Value],
    ) -> Result<::minijinja::Value, ::minijinja::Error> {
        if method != UUID4_FUNCTION || !args.is_empty() {
            return Err(::minijinja::Error::from(
                ::minijinja::ErrorKind::UnknownMethod,
            ));
        }
        Ok(::minijinja::Value::from(
            ::uuid::Uuid::new_v4().to_string(),
        ))
    }
}

/// The environment ONE run of the version described by `environment` and `definition`
/// executes with: the variables that version froze, plus what the secrets backend it
/// configures serves for each variable and each connection its tasks read.
///
/// Resolved PER RUN, which is what makes a value that changed in the store since the last
/// run reach this one with no update of the workflow: a version freezes the configuration
/// of the backend, never the values read through it.
///
/// Each lookup is a `GetSecretValue` for the secret the backend addresses that name under,
/// made over the in-process callback into this same emulator — the framework's documented
/// seam for calling another emulated service — so the value a run's tasks see is the one
/// that service serves, and a name it serves nothing for keeps the value the version's own
/// `Environment` carries. Call it with NO store of this service held: it awaits.
///
/// The lookups are made AS THE RUN'S EXECUTION ROLE (`role_arn`, the role the version froze):
/// a workflow's workers resolve a secret with that role's credential
/// ([`super::execution_role_session`]), so which secrets a run may read is the called
/// service's decision over the documents in force on it, and the account's event history
/// attributes each lookup to that role's session.
pub async fn resolve_run_environment<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: Option<&str>,
    environment: Option<&Environment>,
    definition: Option<&str>,
) -> RunEnvironment {
    let mut resolved = RunEnvironment::of(environment);
    let Some(backend) = configured_backend(resolved.variables()) else {
        return resolved;
    };
    let names = referenced_variable_names(definition);
    let connection_ids = referenced_connection_ids(definition);
    if names.is_empty() && connection_ids.is_empty() {
        return resolved;
    }
    // The session this run's lookups are made in, where one can be opened of its execution
    // role; with none, they carry the credential every other in-process call of this
    // emulator presents.
    let session = super::execution_role_session::open(engine, ctx, role_arn);
    let client = secrets_manager_client(ctx, region, session.as_ref());
    for name in names {
        // A name the backend's own lookup pattern excludes is not asked for at all.
        let Some(secret_id) = backend.secret_id_of(&name) else {
            continue;
        };
        if let Some(text) = served_secret(&client, &secret_id).await {
            resolved.record(&name, &text);
        }
    }
    // A CONNECTION is resolved the same way and under the backend's own connections prefix:
    // the store's value for it, else the one the version's `Environment` carries under the
    // `AIRFLOW_CONN_<ID>` spelling ([`RunEnvironment::connection_values`]).
    for connection_id in connection_ids {
        let Some(secret_id) = backend.connection_secret_id_of(&connection_id) else {
            continue;
        };
        if let Some(text) = served_secret(&client, &secret_id).await {
            resolved.record_connection(&connection_id, &text);
        }
    }
    // The session was opened for these lookups alone: it is forgotten as soon as they are
    // made.
    if let Some(session) = session.as_ref() {
        super::execution_role_session::close(engine, ctx, session);
    }
    resolved
}

/// The string value Secrets Manager serves for the secret `secret_id`, and `None` for a
/// lookup it served no such value for.
///
/// "SecretString: the decrypted secret value, if the secret value was originally provided as
/// a string" — a variable and a stored connection are both strings, so a version holding only
/// binary bytes holds no value for either. The store ANSWERING that it holds no such secret,
/// refusing the read, or not being there to ask is no value either, so the lookup falls back
/// to what this version's own `Environment` carries for that name.
async fn served_secret(
    client: &::aws_sdk_secretsmanager::Client,
    secret_id: &str,
) -> Option<String> {
    match client.get_secret_value().secret_id(secret_id).send().await {
        Ok(answer) => answer.secret_string().map(str::to_string),
        Err(error) => {
            ::tracing::debug!(
                secret_id = %secret_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "no secret value was served for an Airflow lookup"
            );
            None
        }
    }
}

/// A Secrets Manager client over the in-process callback into this same emulator, at the
/// endpoint of the REQUEST's own Region — a secret is identified within one Region, and a
/// workflow reads the secrets of the endpoint it was created through.
///
/// Built exactly as this crate's other cross-service client is
/// (`super::workflow_definition`): no network client is configured, and there is nothing to
/// retry, time out or watch for a stalled stream.
///
/// `session` is the session of the run's execution role the calls are signed with
/// ([`super::execution_role_session`]), so the called service decides them over the documents
/// in force on that role and the account's event history attributes them to it. With none,
/// they carry the emulator's own credentials, like every other in-process call.
fn secrets_manager_client(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    session: Option<&super::execution_role_session::ExecutionRoleSession>,
) -> ::aws_sdk_secretsmanager::Client {
    let mut config = ::aws_sdk_secretsmanager::Config::builder()
        .behavior_version(::aws_sdk_secretsmanager::config::BehaviorVersion::latest())
        .region(::aws_sdk_secretsmanager::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://secretsmanager.{region}.amazonaws.com"))
        .http_client(ctx.callback().http_client())
        .retry_config(::aws_sdk_secretsmanager::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_secretsmanager::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_secretsmanager::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_secretsmanager::config::StalledStreamProtectionConfig::disabled(),
        );
    config = match session {
        Some(session) => config.credentials_provider(
            ::aws_sdk_secretsmanager::config::Credentials::new(
                session.access_key_id.clone(),
                session.secret_access_key.clone(),
                Some(session.session_token.clone()),
                None,
                EXECUTION_ROLE_CREDENTIAL_SOURCE,
            ),
        ),
        None => config.credentials_provider(ctx.callback().aws_credentials_provider()),
    };
    ::aws_sdk_secretsmanager::Client::from_conf(config.build())
}

/// What the credential a run's lookups are signed with is named by, as the client's own
/// provider name: the session of the execution role this service opened for the run.
const EXECUTION_ROLE_CREDENTIAL_SOURCE: &str = "MWAAServerlessWorkflowRunExecutionRole";

#[cfg(test)]
mod tests;
