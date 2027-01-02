// SPDX-License-Identifier: CC0-1.0

//! Which resources an application's INPUT SOURCES hold — asked of the component
//! that owns each one.
//!
//! An imported resource is not supplied by a caller: it is DISCOVERED by reading
//! the source it belongs to ("Imports resources to Resilience Hub application draft
//! version from different input sources",
//! `ImportResourcesToDraftAppVersion`). So an import is a reading of each source,
//! taken from the service that HOLDS it over the emulator's in-process callback
//! ([`smithy_server_runtime::EmbeddedEmulator`]): the endpoint url names the owning
//! service's public host so the request is signed and routed as that service's, but
//! no socket is opened and no name is resolved, so a resource is reached only where
//! this emulator serves it itself. A resource is therefore imported only if the
//! service that holds it returns it from its own read.
//!
//! Two kinds of `sourceArns` entry name resources a component of this emulator
//! owns:
//!
//! * a CloudFormation stack, whose resources are that stack's own, read through
//!   CloudFormation's `DescribeStackResources`;
//! * a Resource Groups group, whose resources are that group's membership, read
//!   through Resource Groups' `ListGroupResources` — a group's membership is that
//!   group's own to compute, a resource query and a static membership alike.
//!
//! The other kinds of source name resources nothing here holds: a Terraform state
//! file is a document rather than a service's record of resources, and the workloads
//! inside an Amazon EKS cluster's namespaces are Kubernetes' rather than any
//! emulated service's. Such a source is REGISTERED on the app version — it is part
//! of the application's configuration, and a later read of the application's input
//! sources reports it — while it discovers nothing, which is what "no component here
//! answered for it" means. Nothing is invented in its place.

use ::smithy_server_runtime::EmbeddedEmulator;

use crate::ops::types::{
    AppInputSource, EksSource, EksSourceClusterNamespace, LogicalResourceId, PhysicalResource,
    PhysicalResourceId, TerraformSource,
};

/// CloudFormation's ARN namespace: the vendor field a stack source carries, and the
/// host the in-process read addresses.
const CLOUDFORMATION: &str = "cloudformation";

/// Resource Groups' ARN namespace, and the host its listing is addressed at — the
/// endpoint prefix that service answers on, which is hyphenated where its ARN
/// namespace is not.
const RESOURCE_GROUPS: &str = "resource-groups";

/// The resource TYPE segment a CloudFormation stack ARN carries
/// (`…:stack/<name>/<id>`).
const STACK_RESOURCE_TYPE: &str = "stack";

/// The resource TYPE segment a Resource Groups group ARN carries
/// (`…:group/<name>`).
const GROUP_RESOURCE_TYPE: &str = "group";

/// The error code CloudFormation answers for a stack it does not hold ("Stack with
/// id <name> does not exist"), which is that service ANSWERING that there is no
/// such stack.
const STACK_DOES_NOT_EXIST_CODE: &str = "ValidationError";

/// The resource status CloudFormation reports for a resource a stack no longer
/// holds. It keeps reporting the row for as long as it reports the stack, so such a
/// row is not a resource that exists to be imported.
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// How many pages of one group's membership are read.
///
/// The listing is paged, and the pages are followed until Resource Groups stops
/// handing back a token — this is what bounds that walk, so a token that never runs
/// out cannot loop. It covers far more resources than one app version holds
/// ([`super::MAX_RESOURCES_PER_APP_VERSION`]).
const MAX_MEMBERSHIP_PAGES: usize = 32;

/// One input source an import was asked to read.
#[derive(Debug, Clone)]
pub enum ImportSource {
    /// A CloudFormation stack: what it holds is the stack's own resources.
    CfnStack {
        /// The ARN the request named the stack by.
        source_arn: String,
        /// The stack's name, the segment its ARN carries after the resource type.
        stack_name: String,
    },
    /// A Resource Groups group: what it holds is that group's membership.
    ResourceGroup {
        /// The ARN the request named the group by.
        source_arn: String,
        /// The group's name, the segment its ARN carries after the resource type.
        group_name: String,
    },
    /// A Terraform state file. See the module docs: it names resources no component
    /// of this emulator holds.
    Terraform(TerraformSource),
    /// One namespace of one Amazon EKS cluster. See the module docs.
    Eks(EksSourceClusterNamespace),
}

impl ImportSource {
    /// The key this source is stored under in an app version's input sources: what
    /// identifies the source, so importing the same stack, group, state file or
    /// cluster namespace twice registers ONE source rather than two.
    pub fn key(&self) -> String {
        match self {
            Self::CfnStack { source_arn, .. } | Self::ResourceGroup { source_arn, .. } => {
                format!("arn/{source_arn}")
            }
            Self::Terraform(source) => format!("terraform/{}", source.s3_state_file_url),
            Self::Eks(namespace) => format!(
                "eks/{}/{}",
                namespace.eks_cluster_arn, namespace.namespace
            ),
        }
    }

    /// The ARN the request named this source by, for a source named by one — a
    /// Terraform state file and an Amazon EKS cluster namespace are named by their
    /// own members instead.
    pub fn source_arn(&self) -> Option<&str> {
        match self {
            Self::CfnStack { source_arn, .. } | Self::ResourceGroup { source_arn, .. } => {
                Some(source_arn.as_str())
            }
            Self::Terraform(_) | Self::Eks(_) => None,
        }
    }

    /// This source's `AppInputSource$importType`: the `ResourceMappingType` value
    /// that says what KIND of source it is (`smithy_query query="shape"
    /// shape="ResourceMappingType"`).
    pub fn import_type(&self) -> &'static str {
        match self {
            Self::CfnStack { .. } => "CfnStack",
            Self::ResourceGroup { .. } => "ResourceGroup",
            Self::Terraform(_) => "Terraform",
            Self::Eks(_) => "EKS",
        }
    }

    /// This source's `AppInputSource$sourceName` — the name the source is known by:
    /// the stack's or the group's own name, the state file's url, and the
    /// `<cluster>/<namespace>` spelling the model documents for an Amazon EKS
    /// source's name (`smithy_query query="doc" shape="LogicalResourceId"
    /// member="eksSourceName"`).
    pub fn source_name(&self) -> String {
        match self {
            Self::CfnStack { stack_name, .. } => stack_name.clone(),
            Self::ResourceGroup { group_name, .. } => group_name.clone(),
            Self::Terraform(source) => source.s3_state_file_url.clone(),
            Self::Eks(namespace) => eks_source_name(namespace),
        }
    }

    /// The `AppInputSource` this source is registered on the app version as, with
    /// `resource_count` resources read off it.
    ///
    /// Every member comes from the source itself: the ARN for a source named by
    /// one, the state file for a Terraform source, the cluster and namespace for an
    /// Amazon EKS one, so a reader of the application's input sources is told
    /// exactly what the import was given.
    pub fn as_input_source(&self, resource_count: usize) -> AppInputSource {
        let source_name = self.source_name();
        AppInputSource {
            source_name: Some(super::elided(&source_name)),
            import_type: self.import_type().to_string(),
            source_arn: match self {
                Self::CfnStack { source_arn, .. } | Self::ResourceGroup { source_arn, .. } => {
                    Some(source_arn.clone())
                }
                _ => None,
            },
            terraform_source: match self {
                Self::Terraform(source) => Some(source.clone()),
                _ => None,
            },
            // `i32` is what the model gives the member; an app version holds at most
            // `MAX_RESOURCES_PER_APP_VERSION` resources, so the count always fits.
            resource_count: i32::try_from(resource_count).unwrap_or(i32::MAX),
            eks_source_cluster_namespace: match self {
                Self::Eks(namespace) => Some(namespace.clone()),
                _ => None,
            },
        }
    }
}

/// The `<cluster>/<namespace>` name an Amazon EKS source is known by, the spelling
/// the model documents for the members that carry it.
fn eks_source_name(namespace: &EksSourceClusterNamespace) -> String {
    let cluster = ::service_common::arn::parse(&namespace.eks_cluster_arn)
        .and_then(|arn| arn.resource.rsplit(['/', ':']).next().map(str::to_string))
        .unwrap_or_else(|| namespace.eks_cluster_arn.clone());
    format!("{cluster}/{}", namespace.namespace)
}

/// How many sources an import request names, counting the entries it carries rather
/// than the distinct sources they resolve to: one per `sourceArns` entry, one per
/// Terraform state file, and one per NAMESPACE of each Amazon EKS source, since an
/// input source is recorded per cluster namespace.
///
/// What the per-version input-source ceiling is weighed against BEFORE any source is
/// read, so the work one request can ask for — one reading per entry — is bounded by
/// that ceiling rather than by the request's own length. Counted from the lengths
/// alone, so nothing is allocated for a request that is over the ceiling.
pub fn requested_source_count(
    source_arns: &[String],
    terraform_sources: &[TerraformSource],
    eks_sources: &[EksSource],
) -> usize {
    source_arns
        .len()
        .saturating_add(terraform_sources.len())
        .saturating_add(
            eks_sources
                .iter()
                .map(|eks| eks.namespaces.len())
                .fold(0usize, usize::saturating_add),
        )
}

/// The sources an import request named, each ONCE and in the order it named them —
/// or the refusal message for a request this service cannot import from.
///
/// A `sourceArns` entry has to name a kind of source this service reads resources
/// off, and a request has to name at least one source of some kind: an import that
/// reads nothing asks for nothing to be imported.
///
/// One source is one record ([`ImportSource::key`]), so a request naming the same
/// stack, group, state file or cluster namespace more than once yields it once: it
/// is read once and registered once, and the number of readings a request costs is
/// the number of DISTINCT sources it names. The caller has already weighed the
/// request against the per-version ceiling ([`requested_source_count`]).
pub fn requested_sources(
    source_arns: &[String],
    terraform_sources: &[TerraformSource],
    eks_sources: &[EksSource],
) -> Result<Vec<ImportSource>, String> {
    if source_arns.is_empty() && terraform_sources.is_empty() && eks_sources.is_empty() {
        return Err(super::resource_imports::no_import_source_message());
    }
    let mut named: Vec<ImportSource> = Vec::new();
    for source_arn in source_arns {
        let source = source_of_arn(source_arn).ok_or_else(|| {
            super::resource_imports::unsupported_import_source_message(source_arn)
        })?;
        named.push(source);
    }
    named.extend(
        terraform_sources
            .iter()
            .cloned()
            .map(ImportSource::Terraform),
    );
    // An `EksSource` names a cluster and the namespaces on it, while an input source
    // is recorded per CLUSTER NAMESPACE (`AppInputSource$eksSourceClusterNamespace`
    // carries exactly one), so each namespace is a source of its own.
    named.extend(eks_sources.iter().flat_map(|eks| {
        eks.namespaces.iter().map(|namespace| {
            ImportSource::Eks(EksSourceClusterNamespace {
                eks_cluster_arn: eks.eks_cluster_arn.clone(),
                namespace: namespace.clone(),
            })
        })
    }));

    let mut seen: ::std::collections::BTreeSet<String> = ::std::collections::BTreeSet::new();
    let mut sources: Vec<ImportSource> = Vec::with_capacity(named.len());
    for source in named {
        if seen.insert(source.key()) {
            sources.push(source);
        }
    }
    Ok(sources)
}

/// The `sourceArns` of the sources an import REGISTERED — the distinct ARNs of
/// `sources`, in the order they were named.
///
/// What the import record keeps and the response echoes: the sources the import
/// acted on, rather than the request's own list, so neither the stored record nor
/// the answer is larger than the set of sources that were read.
pub fn registered_source_arns(sources: &[ImportSource]) -> Vec<String> {
    sources
        .iter()
        .filter_map(ImportSource::source_arn)
        .map(str::to_string)
        .collect()
}

/// The Terraform state files those sources registered; see
/// [`registered_source_arns`].
pub fn registered_terraform_sources(sources: &[ImportSource]) -> Vec<TerraformSource> {
    sources
        .iter()
        .filter_map(|source| match source {
            ImportSource::Terraform(state_file) => Some(state_file.clone()),
            _ => None,
        })
        .collect()
}

/// The Amazon EKS sources those sources registered, one entry per cluster carrying
/// the namespaces of it that were registered, in the order they were named; see
/// [`registered_source_arns`].
pub fn registered_eks_sources(sources: &[ImportSource]) -> Vec<EksSource> {
    let mut clusters: Vec<EksSource> = Vec::new();
    for source in sources {
        let ImportSource::Eks(namespace) = source else {
            continue;
        };
        match clusters
            .iter_mut()
            .find(|eks| eks.eks_cluster_arn == namespace.eks_cluster_arn)
        {
            Some(eks) => eks.namespaces.push(namespace.namespace.clone()),
            None => clusters.push(EksSource {
                eks_cluster_arn: namespace.eks_cluster_arn.clone(),
                namespaces: vec![namespace.namespace.clone()],
            }),
        }
    }
    clusters
}

/// The kind of source `source_arn` names, and `None` for an ARN that names neither
/// a CloudFormation stack nor a Resource Groups group.
///
/// Decided from the ARN's own vendor and resource type, so the source kind is read
/// off the identifier the caller supplied rather than guessed from its spelling.
fn source_of_arn(source_arn: &str) -> Option<ImportSource> {
    let arn = ::service_common::arn::parse(source_arn)?;
    let named = arn.resource.split_once('/').map(|(_, named)| named)?;
    match (arn.vendor, arn.resource_type()) {
        (CLOUDFORMATION, STACK_RESOURCE_TYPE) => Some(ImportSource::CfnStack {
            source_arn: source_arn.to_string(),
            // A stack ARN is `stack/<name>/<id>`: the name is the segment the id
            // follows, and a stack ARN carrying no id names the stack alone.
            stack_name: named
                .split_once('/')
                .map_or(named, |(name, _)| name)
                .to_string(),
        }),
        (RESOURCE_GROUPS, GROUP_RESOURCE_TYPE) => Some(ImportSource::ResourceGroup {
            source_arn: source_arn.to_string(),
            group_name: named.to_string(),
        }),
        _ => None,
    }
}

/// What ONE input source was read as: the resources it holds, and whether the
/// component that owns it answered that there is no such source.
#[derive(Debug, Clone)]
pub struct SourceReading {
    /// The source that was read.
    pub source: ImportSource,
    /// The resources it holds, as the app version stores them. Empty for a source
    /// that holds none, and for one no component of this emulator answers for.
    pub resources: Vec<PhysicalResource>,
    /// Whether the OWNING service answered that it holds no such stack or group —
    /// the one answer that says the source does not exist. Silence is never read as
    /// a refusal: an emulator with nothing mounted for that service knows nothing
    /// about the source.
    pub owner_reports_no_source: bool,
}

/// Read every source of `sources`, asking the component that owns each one.
///
/// `caller_account` is the account an imported resource belongs to where its own
/// identifier does not name one — the account of the caller that imported it.
pub async fn read_sources(
    callback: &EmbeddedEmulator,
    sources: &[ImportSource],
    caller_account: &str,
) -> Vec<SourceReading> {
    let mut readings: Vec<SourceReading> = Vec::with_capacity(sources.len());
    for source in sources {
        readings.push(read_source(callback, source, caller_account).await);
    }
    readings
}

/// Read ONE source; see [`read_sources`].
async fn read_source(
    callback: &EmbeddedEmulator,
    source: &ImportSource,
    caller_account: &str,
) -> SourceReading {
    match source {
        ImportSource::CfnStack {
            source_arn,
            stack_name,
        } => match stack_resources(callback, source_arn, stack_name, caller_account).await {
            Some(resources) => SourceReading {
                source: source.clone(),
                resources,
                owner_reports_no_source: false,
            },
            None => SourceReading {
                source: source.clone(),
                resources: Vec::new(),
                owner_reports_no_source: true,
            },
        },
        ImportSource::ResourceGroup {
            source_arn,
            group_name,
        } => match group_resources(callback, source_arn, group_name, caller_account).await {
            Some(resources) => SourceReading {
                source: source.clone(),
                resources,
                owner_reports_no_source: false,
            },
            None => SourceReading {
                source: source.clone(),
                resources: Vec::new(),
                owner_reports_no_source: true,
            },
        },
        // A source whose resources no component of this emulator holds: registered,
        // and reading it discovers nothing. See the module docs.
        ImportSource::Terraform(_) | ImportSource::Eks(_) => SourceReading {
            source: source.clone(),
            resources: Vec::new(),
            owner_reports_no_source: false,
        },
    }
}

/// The resources CloudFormation reports for the stack `source_arn` names, each as
/// this service stores a resource.
///
/// `None` means CloudFormation ANSWERED that it holds no such stack — the one
/// answer that says the source does not exist. A CloudFormation that was not asked
/// or did not answer reports no resource, which says nothing about the source, so
/// it is `Some(empty)`: nothing is refused on the strength of a question nobody
/// answered.
async fn stack_resources(
    callback: &EmbeddedEmulator,
    source_arn: &str,
    stack_name: &str,
    caller_account: &str,
) -> Option<Vec<PhysicalResource>> {
    let (arn_region, arn_account) = super::arn_region_and_account(source_arn);
    let region = arn_region.unwrap_or(super::DEFAULT_REGION);
    let account = arn_account.unwrap_or(caller_account);
    let answered = cloudformation_client(callback, region)
        .describe_stack_resources()
        .stack_name(source_arn)
        .send()
        .await;
    let described = match answered {
        Ok(described) => described,
        Err(error) => {
            let code = ::aws_sdk_cloudformation::error::ProvideErrorMetadata::code(&error);
            if code == Some(STACK_DOES_NOT_EXIST_CODE) {
                return None;
            }
            ::tracing::debug!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "no CloudFormation answered for the resources of an imported stack"
            );
            return Some(Vec::new());
        }
    };
    Some(
        described
            .stack_resources()
            .iter()
            .filter_map(|resource| {
                // CloudFormation keeps reporting a resource a stack has disposed of,
                // for as long as it reports the stack; such a row is not a resource
                // to import.
                if resource
                    .resource_status()
                    .map(::aws_sdk_cloudformation::types::ResourceStatus::as_str)
                    == Some(DELETE_COMPLETE)
                {
                    return None;
                }
                // A resource the stack declared but never materialised carries no
                // physical identifier, and a row naming no type is a resource whose
                // class nothing stated: neither is a resource to import.
                let identifier = resource.physical_resource_id()?;
                if identifier.is_empty() {
                    return None;
                }
                let resource_type = resource.resource_type()?;
                Some(imported_resource(
                    LogicalResourceId {
                        identifier: super::elided(resource.logical_resource_id()?),
                        logical_stack_name: Some(stack_name.to_string()),
                        resource_group_name: None,
                        terraform_source_name: None,
                        eks_source_name: None,
                    },
                    identifier,
                    resource_type,
                    region,
                    account,
                ))
            })
            .collect(),
    )
}

/// The resources Resource Groups reports as the membership of the group
/// `source_arn` names, each as this service stores a resource.
///
/// `None` means Resource Groups ANSWERED that it holds no such group; see
/// [`stack_resources`] for why silence is not that answer.
async fn group_resources(
    callback: &EmbeddedEmulator,
    source_arn: &str,
    group_name: &str,
    caller_account: &str,
) -> Option<Vec<PhysicalResource>> {
    let (arn_region, arn_account) = super::arn_region_and_account(source_arn);
    let region = arn_region.unwrap_or(super::DEFAULT_REGION);
    let caller_account = arn_account.unwrap_or(caller_account);
    let client = resource_groups_client(callback, region);
    let mut resources: Vec<PhysicalResource> = Vec::new();
    let mut next_token: Option<String> = None;
    for _ in 0..MAX_MEMBERSHIP_PAGES {
        let answered = client
            .list_group_resources()
            .group(source_arn)
            .set_next_token(next_token.take())
            .send()
            .await;
        let page = match answered {
            Ok(page) => page,
            Err(error) => {
                if error.as_service_error().is_some_and(
                    ::aws_sdk_resourcegroups::operation::list_group_resources::ListGroupResourcesError::is_not_found_exception,
                ) {
                    return None;
                }
                ::tracing::debug!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "no Resource Groups answered for the membership of an imported group"
                );
                break;
            }
        };
        for listed in page.resources() {
            let Some(identifier) = listed.identifier() else {
                continue;
            };
            // A membership names the resource by ARN, and the listing reports the
            // class Resource Groups resolved for it; a row naming neither is a
            // resource nothing stated enough about to import.
            let (Some(resource_arn), Some(resource_type)) =
                (identifier.resource_arn(), identifier.resource_type())
            else {
                continue;
            };
            let (member_region, member_account) = super::arn_region_and_account(resource_arn);
            resources.push(imported_resource(
                LogicalResourceId {
                    identifier: super::elided(&native_identifier(resource_arn)),
                    logical_stack_name: None,
                    // `LogicalResourceId$resourceGroupName` is an `EntityName`, so a
                    // group whose name is outside that grammar is named by no
                    // member rather than by a value the model does not admit.
                    resource_group_name: super::matches_modeled_entity_name(group_name)
                        .then(|| group_name.to_string()),
                    terraform_source_name: None,
                    eks_source_name: None,
                },
                resource_arn,
                resource_type,
                member_region.unwrap_or(region),
                member_account.unwrap_or(caller_account),
            ));
        }
        next_token = page
            .next_token()
            .map(str::to_string)
            .filter(|token| !token.is_empty());
        if next_token.is_none() {
            break;
        }
    }
    Some(resources)
}

/// One resource an import discovered, as this service stores a resource.
///
/// The members come from what the OWNING service reported — the identifier it holds
/// the resource under, the class it reported for it, and the Region and account the
/// identifier itself names — so an imported resource claims nothing its owner did
/// not say. Its `sourceType` is `Discovered` rather than `AppTemplate`: nobody
/// declared it through the application's template.
fn imported_resource(
    logical_resource_id: LogicalResourceId,
    identifier: &str,
    resource_type: &str,
    region: &str,
    account: &str,
) -> PhysicalResource {
    PhysicalResource {
        // `PhysicalResource$resourceName` is an `EntityName`, so the resource is
        // named by its logical identifier only where that identifier is one a name
        // can be spelled as.
        resource_name: super::matches_modeled_entity_name(&logical_resource_id.identifier)
            .then(|| logical_resource_id.identifier.clone()),
        logical_resource_id,
        physical_resource_id: PhysicalResourceId {
            identifier: super::elided(identifier),
            r#type: physical_identifier_type(identifier).to_string(),
            aws_region: Some(region.to_string()),
            aws_account_id: Some(account.to_string()),
        },
        resource_type: super::elided(resource_type),
        // An imported resource belongs to the application-wide Application Component
        // every app version carries until a grouping assigns it to another one: that
        // component exists in every version ([`super::app_common_component`]), so the
        // membership this reports is one a reader of the version's components finds.
        app_components: Some(vec![super::app_common_component()]),
        additional_info: None,
        // An imported resource is part of the assessment until something excludes it
        // (`UpdateAppVersionResource$excluded` is what does).
        excluded: Some(false),
        source_type: Some(super::resource_imports::DISCOVERED_SOURCE_TYPE.to_string()),
        // Nothing the owning service reported names a parent resource.
        parent_resource_name: None,
    }
}

/// Whether `identifier` is an ARN or a Resilience Hub-native id — the two values of
/// the modelled `PhysicalIdentifierType` enum, as the model's own doc for
/// `PhysicalResourceId$type` draws the line.
fn physical_identifier_type(identifier: &str) -> &'static str {
    if identifier.starts_with("arn:") {
        "Arn"
    } else {
        "Native"
    }
}

/// The id a resource's own service addresses it by, read off its ARN: the last
/// segment of the resource field, which is the resource's name for every form an
/// ARN spells one in (`bucket`, `queue`, `function:name`, `type/name`).
fn native_identifier(identifier: &str) -> String {
    let Some(arn) = ::service_common::arn::parse(identifier) else {
        return identifier.to_string();
    };
    arn.resource
        .rsplit(['/', ':'])
        .next()
        .unwrap_or(arn.resource)
        .to_string()
}

/// The CloudFormation client a stack's resources are read through, against
/// CloudFormation's endpoint in `region`.
///
/// NOTHING here opens a socket or leaves the host: the transport is the callback,
/// the framework's seam into this same emulator, so the read is served by the router
/// that serves a client's own call and the host in `endpoint_url` is only how the
/// SDK addresses it. The credentials are the emulator's own, so the caller's
/// `Authorization` header is never forwarded. The transport is in-process, so
/// retries, timeouts, stalled-stream protection and identity caching — each of which
/// needs a sleep implementation this client is not given — are disabled.
fn cloudformation_client(
    callback: &EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_cloudformation::Client {
    let config = ::aws_sdk_cloudformation::Config::builder()
        .behavior_version(::aws_sdk_cloudformation::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_cloudformation::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://{CLOUDFORMATION}.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_cloudformation::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_cloudformation::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_cloudformation::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_cloudformation::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_cloudformation::Client::from_conf(config)
}

/// The Resource Groups client a group's membership is read through; see
/// [`cloudformation_client`] for what the transport is and what it disables.
fn resource_groups_client(
    callback: &EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_resourcegroups::Client {
    let config = ::aws_sdk_resourcegroups::Config::builder()
        .behavior_version(::aws_sdk_resourcegroups::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_resourcegroups::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://{RESOURCE_GROUPS}.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_resourcegroups::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_resourcegroups::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_resourcegroups::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_resourcegroups::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_resourcegroups::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `sourceArns` entry names a source only where its own ARN names a
    /// kind of source this service reads resources off, and the source's name is
    /// the one that ARN carries.
    #[test]
    fn a_source_is_the_kind_its_own_arn_names() {
        for (case, source_arn, expected) in [
            (
                "a CloudFormation stack",
                "arn:aws:cloudformation:us-east-1:000000000000:stack/shop/5f2",
                Some(("CfnStack", "shop")),
            ),
            (
                "a CloudFormation stack ARN carrying no id",
                "arn:aws:cloudformation:eu-west-2:000000000000:stack/shop",
                Some(("CfnStack", "shop")),
            ),
            (
                "a Resource Groups group",
                "arn:aws:resource-groups:us-east-1:000000000000:group/tier-one",
                Some(("ResourceGroup", "tier-one")),
            ),
            (
                "a resource of another service",
                "arn:aws:sqs:us-east-1:000000000000:orders",
                None,
            ),
            (
                "a CloudFormation resource that is not a stack",
                "arn:aws:cloudformation:us-east-1:000000000000:stackset/shop",
                None,
            ),
            ("not an ARN at all", "shop", None),
        ] {
            let actual = source_of_arn(source_arn);
            let reported = actual
                .as_ref()
                .map(|source| (source.import_type(), source.source_name()));
            let reported = reported
                .as_ref()
                .map(|(import_type, name)| (*import_type, name.as_str()));
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// RULE: an import request has to name at least one source, and every kind of
    /// source it names becomes one input source — one per Amazon EKS cluster
    /// NAMESPACE, which is what an input source records.
    #[test]
    fn every_named_source_becomes_one_input_source() {
        let refused = requested_sources(&[], &[], &[]).err();
        let expected_refusal = super::super::resource_imports::no_import_source_message();
        assert_eq!(
            refused.as_deref(),
            Some(expected_refusal.as_str()),
            "case \"a request naming no source\": expected the no-source refusal, got \
             {refused:?}"
        );

        let group = "arn:aws:resource-groups:us-east-1:000000000000:group/tier-one".to_string();
        let cluster = "arn:aws:eks:us-east-1:000000000000:cluster/shop".to_string();
        let sources = requested_sources(
            &[group],
            &[TerraformSource {
                s3_state_file_url: "s3://bucket/state.tfstate".to_string(),
            }],
            &[EksSource {
                eks_cluster_arn: cluster,
                namespaces: vec!["default".to_string(), "payments".to_string()],
            }],
        )
        .expect("a request naming sources");
        let actual: Vec<(&str, String)> = sources
            .iter()
            .map(|source| (source.import_type(), source.source_name()))
            .collect();
        let expected: Vec<(&str, String)> = vec![
            ("ResourceGroup", "tier-one".to_string()),
            ("Terraform", "s3://bucket/state.tfstate".to_string()),
            ("EKS", "shop/default".to_string()),
            ("EKS", "shop/payments".to_string()),
        ];
        assert_eq!(
            actual, expected,
            "case \"a group, a state file and a cluster with two namespaces\": expected \
             {expected:?}, got {actual:?}"
        );
    }

    /// RULE: one source is one record, so the same source named twice is read and
    /// registered once — and two sources of the same kind are never one record —
    /// while the COUNT a request is weighed against is the entries it carries.
    #[test]
    fn a_source_is_keyed_by_what_identifies_it() {
        let named = [
            "arn:aws:resource-groups:us-east-1:000000000000:group/one".to_string(),
            "arn:aws:resource-groups:us-east-1:000000000000:group/one".to_string(),
            "arn:aws:resource-groups:us-east-1:000000000000:group/two".to_string(),
        ];
        let state_file = TerraformSource {
            s3_state_file_url: "s3://bucket/state.tfstate".to_string(),
        };
        let cluster = EksSource {
            eks_cluster_arn: "arn:aws:eks:us-east-1:000000000000:cluster/shop".to_string(),
            namespaces: vec!["default".to_string(), "default".to_string()],
        };

        // The ceiling is weighed against the ENTRIES, so a request cannot ask for
        // more readings than the ceiling allows by repeating one source.
        let counted = requested_source_count(
            &named,
            std::slice::from_ref(&state_file),
            std::slice::from_ref(&cluster),
        );
        assert_eq!(
            counted, 6,
            "case \"three ARNs, a state file and two namespaces\": expected every entry \
             counted, got {counted}"
        );

        let sources = requested_sources(&named, &[state_file], &[cluster])
            .expect("a request naming sources");
        let keys: std::collections::BTreeSet<String> =
            sources.iter().map(ImportSource::key).collect();
        assert_eq!(
            (keys.len(), sources.len()),
            (4, 4),
            "case \"one group and one namespace named twice\": expected each source once, got \
             {keys:?}"
        );

        // What the import RECORDS is the set it registered, not the request's list.
        let registered = registered_source_arns(&sources);
        assert_eq!(
            registered,
            vec![
                "arn:aws:resource-groups:us-east-1:000000000000:group/one".to_string(),
                "arn:aws:resource-groups:us-east-1:000000000000:group/two".to_string(),
            ],
            "case \"one group named twice beside another\": expected each ARN once, got \
             {registered:?}"
        );
        let clusters = registered_eks_sources(&sources);
        assert_eq!(
            clusters.len(),
            1,
            "case \"one cluster namespace named twice\": expected one cluster, got {clusters:?}"
        );
        assert_eq!(
            clusters.first().map(|eks| eks.namespaces.len()),
            Some(1),
            "case \"one cluster namespace named twice\": expected one namespace, got {clusters:?}"
        );
        assert_eq!(
            registered_terraform_sources(&sources).len(),
            1,
            "case \"one state file\": expected it registered once, got {sources:?}"
        );
    }

    /// RULE: an imported resource reports the class and the identifier its OWNER
    /// reported, is named by its logical identifier only where that is a name the
    /// model admits, and is marked as discovered rather than declared.
    #[test]
    fn an_imported_resource_reports_what_its_owner_said() {
        for (case, logical, identifier, expected_name, expected_type) in [
            (
                "a resource named by ARN",
                "orders",
                "arn:aws:sqs:us-east-1:000000000000:orders",
                Some("orders"),
                "Arn",
            ),
            (
                "a resource named by a native id",
                "shop-bucket",
                "shop-bucket",
                Some("shop-bucket"),
                "Native",
            ),
            (
                "a logical id outside the modelled name grammar",
                "orders/queue",
                "arn:aws:sqs:us-east-1:000000000000:orders",
                None,
                "Arn",
            ),
        ] {
            let resource = imported_resource(
                LogicalResourceId {
                    identifier: logical.to_string(),
                    logical_stack_name: None,
                    resource_group_name: None,
                    terraform_source_name: None,
                    eks_source_name: None,
                },
                identifier,
                "AWS::SQS::Queue",
                "us-east-1",
                "000000000000",
            );
            assert_eq!(
                resource.resource_name.as_deref(),
                expected_name,
                "case {case:?}: expected resourceName {expected_name:?}, got {:?}",
                resource.resource_name
            );
            assert_eq!(
                resource.physical_resource_id.r#type, expected_type,
                "case {case:?}: expected physical identifier type {expected_type:?}, got {:?}",
                resource.physical_resource_id.r#type
            );
            assert_eq!(
                resource.source_type.as_deref(),
                Some(super::super::resource_imports::DISCOVERED_SOURCE_TYPE),
                "case {case:?}: expected a discovered resource, got {:?}",
                resource.source_type
            );
        }
    }
}
