// SPDX-License-Identifier: CC0-1.0

//! The NAMES a Service Connect namespace publishes, and the workload a request one of its
//! tasks makes to such a name is answered by.
//!
//! # The rule this module implements
//!
//! `ServiceConnectConfiguration` is "the configuration for this service to discover and
//! connect to services, and be discovered by, and connected from, other services within a
//! namespace", and `ServiceConnectClientAlias` is what the connecting side addresses: "each
//! alias (\"endpoint\") is a fully-qualified name and port number that other tasks
//! (\"clients\") can use to connect to this service", whose `port` is "the listening port
//! number for the Service Connect proxy. This port is available inside of all of the tasks
//! within the same namespace". So the namespace is what makes a name reachable: a task of a
//! service that uses Service Connect resolves every name the services of ITS namespace publish
//! — "tasks can connect to services across all of the clusters in the namespace" — and a
//! request to one arrives at a task of the service that published it, on the port the named
//! `portMapping` of that task's own containers listens on.
//!
//! WHICH names a service publishes is read off its configuration alone:
//!
//! * each `services[]` entry's `clientAliases[].dnsName` — "the name that you use in the
//!   applications of client tasks to connect to this service" — dialled on that alias's own
//!   `port`;
//! * where an alias states no `dnsName`, "the default value of `discoveryName.namespace` is
//!   used. If the `discoveryName` isn't specified, the port mapping name from the task
//!   definition is used in `portName.namespace`" — which is the name an entry that lists no
//!   alias at all publishes as well, dialled on the port the named mapping declares, since
//!   there is no alias port to dial;
//! * and the SHORT form of such a name, because "tasks that run in a namespace can use short
//!   names to connect to services in the namespace": the namespace is a search domain inside
//!   the task, so a name of the form `<label>.<namespace>` answers for `<label>` too, and a
//!   name that is one label answers for its qualified form.
//!
//! A namespace named by ARN is the same namespace as one named by name
//! ([`namespace_key`]), so services that spell it either way publish into one namespace; the
//! name a default `dnsName` is qualified with is only known for a reference that IS a name,
//! and for an ARN the short form is what the name resolves by.
//!
//! # What answers, and why that is real
//!
//! The request is forwarded to a task of the publishing service that is RUNNING — a task that
//! is still provisioning or has stopped serves nothing, the same reading a service-discovery
//! registration is made under ([`super::service_discovery`]) — at the address that task is
//! reached at ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::task_reached_at`])
//! and on the port the named mapping of its own revision declares. What answers there is the
//! server that task's container program really started ([`super::container_servers`]), so a
//! client reaches the server's own document and a service whose tasks are not up yet, or whose
//! program listens on nothing, answers nothing. Nothing of the request is synthesised here:
//! this module only says WHERE the request goes.
//!
//! The packet then travels the account's own network exactly as one addressed at the
//! workload's address does ([`super::task_reachability`]): the security groups on the two
//! interfaces decide whether it arrives, which is what a client that has to allow Service
//! Connect traffic between its tasks is holding those rules for.
//!
//! A READ: resolving a name moves nothing of either service and nothing of the tasks.

use super::*;
use crate::ops::types::{ServiceConnectClientAlias, ServiceConnectService};

/// How many `clientAliases` of one `services[]` entry are read.
///
/// The member documents its own maximum — "the maximum number of client aliases that you can
/// have in this list is 1" — and this ceiling is the EMULATOR's, stated above it so a
/// configuration carrying more than the member allows cannot size the work a client's name
/// lookup does.
const MAX_CLIENT_ALIASES: usize = 10;

/// How many `services[]` entries of one configuration are read, for the same reason: the work
/// one lookup does is bounded by this service rather than by the length of a list a caller
/// sent. EMULATOR-CHOSEN.
const MAX_SERVICE_CONNECT_SERVICES: usize = 100;

/// WHERE a request to a Service Connect name is forwarded: the workload that answers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConnectEndpoint {
    /// The address of the task that answers — the one it is reached at
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::task_reached_at`]).
    pub address: String,
    /// The port that task answers on: the port the named `portMapping` of its containers
    /// listens on, and the host port that mapping was bound to for a task that shares its
    /// host's networking ([`super::host_port_bindings`]).
    pub port: i32,
}

/// ONE name a namespace publishes: the name a client addresses, the port it dials it on and
/// the service that answers there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConnectName {
    /// The name as the configuration states it, lower-cased — DNS names are case-insensitive.
    pub name: String,
    /// The port a client dials that name on: the alias's own `port`, and the port the named
    /// mapping declares for an entry that lists no alias.
    pub port: i32,
    /// The name of the namespace it is published in, where the reference naming that namespace
    /// is a NAME rather than an ARN — what the short form of this name is read against.
    pub namespace_name: Option<String>,
    /// `ServiceConnectService$portName`: "must match the name of one of the `portMappings`
    /// from all the containers in the task definition of this Amazon ECS service" — which is
    /// what decides the port the request arrives on.
    pub port_name: String,
    /// The cluster and the service whose tasks answer there.
    pub cluster_name: String,
    pub service_name: String,
}

impl ServiceConnectName {
    /// Whether a client that addressed `host` addressed THIS name
    /// ([`service_connect_name_answers`]).
    #[must_use]
    pub fn answers(&self, host: &str) -> bool {
        service_connect_name_answers(host, &self.name, self.namespace_name.as_deref())
    }
}

/// Whether the host a client wrote addresses `name`, a name published in the namespace
/// `namespace_name`.
///
/// The name itself, and — because "tasks that run in a namespace can use short names to
/// connect to services in the namespace", so the namespace is a search domain inside the task
/// — the first label of a name whose remainder IS that namespace, and the qualified form of a
/// name that is a single label. A trailing root label names the same host, and the comparison
/// is case-insensitive, as DNS is.
#[must_use]
pub fn service_connect_name_answers(
    host: &str,
    name: &str,
    namespace_name: Option<&str>,
) -> bool {
    let host = dns_key(host);
    let name = dns_key(name);
    if host.is_empty() || name.is_empty() {
        return false;
    }
    if host == name {
        return true;
    }
    let namespace = namespace_name.map(dns_key).filter(|key| !key.is_empty());
    match (name.split_once('.'), namespace) {
        // `<label>.<namespace>` answers for `<label>`: the namespace is the search domain.
        (Some((label, rest)), Some(namespace)) if rest == namespace => host == label,
        // A name of one label answers for the form that search domain qualifies it to.
        (None, Some(namespace)) => host == format!("{name}.{namespace}"),
        _ => false,
    }
}

/// One host name as it is compared: trimmed, without the root label a fully qualified name
/// ends in, and lower-cased.
fn dns_key(name: &str) -> String {
    name.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// The `(name, port)` pairs one `services[]` entry publishes for clients, given the namespace
/// name its service named (where it named one rather than an ARN) and the port the entry's
/// named mapping declares.
///
/// The names are the ones this module's header states: each alias's `dnsName`, else the
/// `discoveryName.namespace` default — with the port mapping's own name standing in for a
/// `discoveryName` the entry left out — dialled on each alias's `port`, and on the port the
/// mapping declares for an entry that lists no alias at all. An entry naming neither a
/// discovery name nor a port mapping publishes nothing, and so does one whose only name would
/// be dialled on no port.
#[must_use]
pub fn service_connect_client_endpoints(
    entry: &ServiceConnectService,
    namespace_name: Option<&str>,
    declared_port: Option<i32>,
) -> Vec<(String, i32)> {
    let discovery = entry
        .discovery_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| entry.port_name.trim());
    if discovery.is_empty() {
        return Vec::new();
    }
    let default_name = match namespace_name.map(dns_key).filter(|key| !key.is_empty()) {
        Some(namespace) => format!("{}.{namespace}", dns_key(discovery)),
        None => dns_key(discovery),
    };
    let aliases: Vec<&ServiceConnectClientAlias> = entry
        .client_aliases
        .iter()
        .flatten()
        .take(MAX_CLIENT_ALIASES)
        .collect();
    if aliases.is_empty() {
        // No alias states a port to dial, so the name is reached on the port the named
        // mapping declares — the port the containers of the service listen on.
        return declared_port
            .map(|port| vec![(default_name, port)])
            .unwrap_or_default();
    }
    aliases
        .into_iter()
        .map(|alias| {
            let name = alias
                .dns_name
                .as_deref()
                .map(dns_key)
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| default_name.clone());
            (name, alias.port)
        })
        .collect()
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Every name the services of the namespace `namespace_reference` publish, in a stable
    /// order.
    ///
    /// One entry per (name, dialled port) a Service Connect service of the namespace states
    /// ([`service_connect_client_endpoints`]), over the ACTIVE services whose own
    /// configuration — or whose cluster's Service Connect default — puts them in that
    /// namespace ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::service_namespace`]).
    /// A service that uses Service Connect without publishing a `services[]` entry is a
    /// CLIENT of the namespace and publishes nothing.
    ///
    /// Bounded by this store: at most [`MAX_SERVICE_CONNECT_SERVICES`] entries of one
    /// configuration and [`MAX_CLIENT_ALIASES`] aliases of one entry are read.
    pub fn service_connect_names(&self, namespace_reference: &str) -> Vec<ServiceConnectName> {
        let mut published = Vec::new();
        self.each_service_connect_name(namespace_reference, |name| {
            published.push(name);
            // Every name, so a reader of the namespace's whole membership gets it.
            true
        });
        published.sort_by(|left, right| {
            (&left.name, left.port, &left.cluster_name, &left.service_name).cmp(&(
                &right.name,
                right.port,
                &right.cluster_name,
                &right.service_name,
            ))
        });
        published
    }

    /// Hand each name the services of `namespace_reference` publish to `visit`, in the order
    /// this store holds those services, and stop as soon as it answers `false`.
    ///
    /// The ONE walk of a namespace's membership: [`Self::service_connect_names`] collects it
    /// whole and orders it, while a LOOKUP stops at the name it was asked for rather than
    /// building the rest ([`Self::service_connect_endpoint`]).
    fn each_service_connect_name(
        &self,
        namespace_reference: &str,
        mut visit: impl FnMut(ServiceConnectName) -> bool,
    ) {
        let wanted = namespace_key(namespace_reference);
        for service in self.services.values() {
            if service.status != SERVICE_ACTIVE {
                continue;
            }
            let Some(reference) = self.service_namespace(service) else {
                continue;
            };
            if namespace_key(&reference) != wanted {
                continue;
            }
            // The NAME of the namespace, which a default `dnsName` is qualified with and which
            // a short name is read against — known for a reference that is a name, and not for
            // one that is an ARN of the namespace.
            let namespace_name = (!is_namespace_arn(&reference)).then_some(reference);
            let Some(configuration) = service.service_connect_configuration.as_ref() else {
                continue;
            };
            for entry in configuration
                .services
                .iter()
                .flatten()
                .take(MAX_SERVICE_CONNECT_SERVICES)
            {
                let declared = self.service_connect_declared_port(service, &entry.port_name);
                for (name, port) in service_connect_client_endpoints(
                    entry,
                    namespace_name.as_deref(),
                    declared,
                ) {
                    if !visit(ServiceConnectName {
                        name,
                        port,
                        namespace_name: namespace_name.clone(),
                        port_name: entry.port_name.trim().to_string(),
                        cluster_name: service.cluster_name.clone(),
                        service_name: service.name.clone(),
                    }) {
                        return;
                    }
                }
            }
        }
    }

    /// WHERE the request a container of the task `client_task_arn` makes to `host` on `port`
    /// is answered — `None` for a host no name of that task's own namespace answers, and for a
    /// name whose service has no task answering yet.
    ///
    /// The names a task can resolve are the ones published in ITS namespace, which is the
    /// namespace of the SERVICE whose scheduler placed it: "only the tasks that Amazon ECS
    /// services create are supported with Service Connect", and a task of a service that does
    /// not use it is in no namespace and resolves none of these names.
    pub fn service_connect_endpoint(
        &self,
        client_task_arn: &str,
        host: &str,
        port: i32,
    ) -> Option<ServiceConnectEndpoint> {
        let task = self.tasks.get(client_task_arn)?;
        let service = self
            .services
            .get(&(task.cluster_name.clone(), task.service_name.clone()?))?;
        let namespace = self.service_namespace(service)?;
        // The LOOKUP stops at the name it was asked for: the rest of the namespace's membership
        // is not built ([`Self::each_service_connect_name`]).
        let mut answered = None;
        self.each_service_connect_name(&namespace, |published| {
            if published.port != port || !published.answers(host) {
                return true;
            }
            answered = self.service_connect_target(&published);
            // A name that answers but has no task answering YET leaves the walk going: another
            // service of the namespace may publish the same name on the same port.
            answered.is_none()
        });
        answered
    }

    /// The port the mapping `port_name` of the revision `service` deploys DECLARES — the port
    /// the containers of its tasks listen on, which is what a client dials a name published
    /// with no alias port on.
    fn service_connect_declared_port(
        &self,
        service: &ServiceRecord,
        port_name: &str,
    ) -> Option<i32> {
        let definition = self.task_definitions.get(service.task_definition.as_ref()?)?;
        named_port_mapping(definition, port_name).map(|(_, port)| port)
    }

    /// The task of `published`'s service that answers a request to it, and the port it answers
    /// on — the first RUNNING task of that service, by task id, that this store holds an
    /// address and a declared mapping for.
    ///
    /// A task that is still provisioning or has stopped answers nothing, exactly as it is
    /// discovered by nothing ([`super::service_discovery`]).
    fn service_connect_target(
        &self,
        published: &ServiceConnectName,
    ) -> Option<ServiceConnectEndpoint> {
        let mut answering: Vec<&TaskRecord> = self
            .tasks
            .values()
            .filter(|task| {
                task.cluster_name == published.cluster_name
                    && task.service_name.as_deref() == Some(published.service_name.as_str())
                    && task.desired_status != STATUS_STOPPED
                    && task.last_status == STATUS_RUNNING
            })
            .collect();
        answering.sort_by(|left, right| left.task_id.cmp(&right.task_id));
        answering.into_iter().find_map(|task| {
            let address = self.task_reached_at(task)?;
            let definition = self.revision_of_arn(&task.task_definition_arn)?;
            let (container_name, container_port) =
                named_port_mapping(definition, &published.port_name)?;
            // A task holding an elastic network interface of its own is reached at the
            // container port itself; one that shares its host's networking is reached at the
            // host port that mapping was bound to, which is where its server is published
            // ([`super::host_port_bindings`]).
            let own_interface = task
                .attachments
                .iter()
                .any(|attachment| attachment.private_ipv4_address().is_some());
            let port = if own_interface {
                container_port
            } else {
                self.bound_host_port(task, container_name.as_deref(), Some(container_port))?
            };
            Some(ServiceConnectEndpoint { address, port })
        })
    }
}

/// The container and the `containerPort` of the mapping NAMED `port_name` in `definition`, and
/// `None` for a revision that declares no mapping by that name (or one declaring no container
/// port).
///
/// `PortMapping$name` is "the name that you use in the `serviceConnectConfiguration` ... of a
/// service", so this is the one place a Service Connect entry's `portName` is resolved to a
/// port.
fn named_port_mapping(
    definition: &TaskDefinitionRecord,
    port_name: &str,
) -> Option<(Option<String>, i32)> {
    let wanted = port_name.trim();
    if wanted.is_empty() {
        return None;
    }
    definition.container_definitions.iter().find_map(|container| {
        container
            .port_mappings
            .iter()
            .flatten()
            .find(|mapping| {
                mapping
                    .name
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|name| name == wanted)
            })
            .and_then(|mapping| Some((container.name.clone(), mapping.container_port?)))
    })
}

/// The Service Connect names a container's own task can resolve: a handle on this store,
/// scoped to the task the client belongs to.
///
/// Clone-cheap and `'static`, so a container's run can keep one beside the session it performs
/// — which outlives the request that launched the task — exactly as the task's own metadata
/// endpoint is kept ([`super::task_metadata_endpoint`]).
#[derive(Clone)]
pub struct ServiceConnectNames {
    /// This service's own store, where the namespace, its services and their tasks are held.
    store: ::engine::ServiceState<ComAmazonawsEcsAmazonec2containerservicev20141113State>,
    /// The task whose namespace the names are resolved in.
    task_arn: String,
}

/// Written by hand rather than derived: the store behind the handle carries no `Debug`, and
/// what is diagnosable about this handle is the task it belongs to.
impl ::std::fmt::Debug for ServiceConnectNames {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("ServiceConnectNames")
            .field("task_arn", &self.task_arn)
            .finish()
    }
}

impl ServiceConnectNames {
    /// The names the task `task_arn` can resolve, read out of `store`.
    #[must_use]
    pub fn new(
        store: ::engine::ServiceState<ComAmazonawsEcsAmazonec2containerservicev20141113State>,
        task_arn: String,
    ) -> Self {
        Self { store, task_arn }
    }

    /// WHERE a request this task makes to `host` on `port` is answered
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::service_connect_endpoint`]),
    /// and `None` for a host its namespace publishes nothing for.
    ///
    /// The guard is taken and released inside the call, so nothing of this store is held while
    /// the server at the endpoint answers.
    #[must_use]
    pub fn endpoint(&self, host: &str, port: i32) -> Option<ServiceConnectEndpoint> {
        self.store
            .lock()
            .service_connect_endpoint(&self.task_arn, host, port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One client alias, as a configuration carries it.
    fn alias(dns_name: Option<&str>, port: i32) -> ServiceConnectClientAlias {
        ServiceConnectClientAlias {
            port,
            dns_name: dns_name.map(str::to_string),
            test_traffic_rules: None,
        }
    }

    /// One `services[]` entry.
    fn entry(
        port_name: &str,
        discovery_name: Option<&str>,
        aliases: Vec<ServiceConnectClientAlias>,
    ) -> ServiceConnectService {
        ServiceConnectService {
            port_name: port_name.to_string(),
            discovery_name: discovery_name.map(str::to_string),
            client_aliases: (!aliases.is_empty()).then_some(aliases),
            ..ServiceConnectService::default()
        }
    }

    /// One ROW of the table below: the case, the `services[]` entry it publishes, the name of
    /// its namespace (and none for a namespace named by ARN), the port the named mapping
    /// declares, and the `(name, dialled port)` pairs it must publish.
    type PublishedRow = (
        &'static str,
        ServiceConnectService,
        Option<&'static str>,
        Option<i32>,
        &'static [(&'static str, i32)],
    );

    /// RULE: the names a Service Connect service publishes are each alias's `dnsName` on that
    /// alias's own `port`, and otherwise `discoveryName.namespace` — with the port mapping's
    /// name standing in for a discovery name the entry left out — on the port the named
    /// mapping declares.
    ///
    /// The rows span what the rule generalises over: an entry with an alias naming a name and
    /// a port, one whose alias names only a port, one with two aliases, one with no alias at
    /// all, an entry naming no discovery name, an entry in a namespace named by ARN (whose
    /// name is therefore unknown), a name written in another case, and an entry whose mapping
    /// declares no port.
    #[test]
    fn a_service_publishes_the_names_its_configuration_states() {
        let rows: &[PublishedRow] = &[
            (
                "an alias naming both a name and a port",
                entry("web", Some("server"), vec![alias(Some("store"), 3000)]),
                Some("mesh"),
                Some(8080),
                &[("store", 3000)],
            ),
            (
                "an alias naming only a port, which takes the discoveryName.namespace default",
                entry("web", Some("server"), vec![alias(None, 3000)]),
                Some("mesh"),
                Some(8080),
                &[("server.mesh", 3000)],
            ),
            (
                "two aliases, each on its own port",
                entry(
                    "web",
                    Some("server"),
                    vec![alias(Some("store"), 3000), alias(Some("shop"), 3001)],
                ),
                Some("mesh"),
                Some(8080),
                &[("store", 3000), ("shop", 3001)],
            ),
            (
                "no alias at all, which is the default name on the port the mapping declares",
                entry("web", Some("server"), Vec::new()),
                Some("mesh"),
                Some(8080),
                &[("server.mesh", 8080)],
            ),
            (
                "no discoveryName, which the port mapping's own name stands in for",
                entry("web", None, Vec::new()),
                Some("mesh"),
                Some(8080),
                &[("web.mesh", 8080)],
            ),
            (
                "a namespace named by an ARN, whose name the default cannot be qualified with",
                entry("web", Some("server"), Vec::new()),
                None,
                Some(8080),
                &[("server", 8080)],
            ),
            (
                "a name written in another case, which answers lower-cased",
                entry("web", Some("Server"), vec![alias(Some("STORE"), 3000)]),
                Some("Mesh"),
                Some(8080),
                &[("store", 3000)],
            ),
            (
                "no alias and no port declared by the named mapping, which publishes nothing",
                entry("web", Some("server"), Vec::new()),
                Some("mesh"),
                None,
                &[],
            ),
            (
                "an entry naming neither a discovery name nor a port mapping",
                entry("", None, vec![alias(Some("store"), 3000)]),
                Some("mesh"),
                Some(8080),
                &[],
            ),
        ];
        for (case, entry, namespace, declared, expected) in rows {
            let published = service_connect_client_endpoints(entry, *namespace, *declared);
            let expected: Vec<(String, i32)> = expected
                .iter()
                .map(|(name, port)| ((*name).to_string(), *port))
                .collect();
            assert_eq!(
                published, expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
        }
    }

    /// RULE: a published name answers for the name itself, for its first label where the rest
    /// of it is the namespace (the search domain inside the task), and for the qualified form
    /// of a name that is one label — case-insensitively and whether or not the host carries
    /// the root label.
    ///
    /// The rows span what the reading generalises over: the exact name, its short form, the
    /// qualified form of a short name, another case, a trailing root label, a label of another
    /// service, a name qualified with another namespace, the short form of a name whose
    /// remainder is not the namespace, and a namespace that is not known.
    #[test]
    fn a_name_answers_for_itself_and_for_its_short_form_in_its_namespace() {
        let rows: &[(&str, &str, &str, Option<&str>, bool)] = &[
            ("the name as published", "server.mesh", "server.mesh", Some("mesh"), true),
            ("its short form", "server", "server.mesh", Some("mesh"), true),
            (
                "the qualified form of a name of one label",
                "store.mesh",
                "store",
                Some("mesh"),
                true,
            ),
            ("the same name in another case", "SERVER.MESH", "server.mesh", Some("mesh"), true),
            (
                "the fully qualified form, carrying the root label",
                "server.mesh.",
                "server.mesh",
                Some("mesh"),
                true,
            ),
            ("another service's label", "other", "server.mesh", Some("mesh"), false),
            (
                "the name qualified with another namespace",
                "server.other",
                "server.mesh",
                Some("mesh"),
                false,
            ),
            (
                "the short form of a name whose remainder is not the namespace",
                "db",
                "db.internal.example",
                Some("mesh"),
                false,
            ),
            (
                "a short form where the namespace's name is not known",
                "server",
                "server",
                None,
                true,
            ),
            (
                "a qualified host where the namespace's name is not known",
                "server.mesh",
                "server",
                None,
                false,
            ),
            ("an empty host", "", "server.mesh", Some("mesh"), false),
        ];
        for (case, host, name, namespace, expected) in rows {
            let answered = service_connect_name_answers(host, name, *namespace);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
