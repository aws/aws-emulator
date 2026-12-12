// SPDX-License-Identifier: CC0-1.0

//! The URLs a reported action carries: the deep link an action's state names for the
//! resource the action acts on.
//!
//! # The rule this module implements
//!
//! An action type publishes URL TEMPLATES rather than URLs
//! (`ActionTypeSettings$entityUrlTemplate` is "[t]he URL returned to the CodePipeline
//! console that provides a deep link to the resources of the external system"), and a
//! template refers to the action's own configuration by name: `CreateCustomActionType`
//! documents "[y]ou can refer to a name in the configuration properties of the custom
//! action within the URL templates by following the format of {Config:name}".
//! `ActionState$entityUrl` is the other end of that: "[a] URL link for more information
//! about the state of the action, such as a deployment group details page". So the URL a
//! state reports is the template of the action type the action NAMES, with every
//! `{Config:<property>}` reference replaced by the value that action's configuration
//! gives that property — a fact about the stored declaration, which is why it is reported
//! for a declared action whether or not an execution has run it yet.
//!
//! # Which HOST the reported URL names
//!
//! A reported link is an address this service HANDS A CALLER to follow, so it is published
//! on the `host[:port]` this emulator announces and answers on
//! ([`super::announced_address`], the reading every URL this service publishes takes): the
//! console substitution point a template of the service's own catalog carries
//! ([`super::CATALOG_CONSOLE_PLACEHOLDER`]) resolves, for a LINK, to that address
//! ([`reported_link_base`]), and the template's own fixed path, query and fragment — the
//! Region point among them — follow it unchanged, so the link a caller receives is the
//! published template's own text on an address that answers. A client on the machine this
//! process runs on resolves no console hostname, so a link naming one announces an address
//! nothing serves: following it leaves this emulator altogether.
//!
//! A template that names its OWN host — a partner's page, or one a caller registered with a
//! custom action type — keeps that host, because that text is the partner's or the caller's
//! own and this service reports it rather than composing it. The console point is the one
//! substitution point a reported link resolves onto this emulator.
//!
//! The CATALOG read is the other caller of the same expander, and that point is the one
//! place the two ends differ: a published `ActionTypeSettings` member is a TEMPLATE for a
//! client to resolve, not a link anybody can dial — it still carries the per-action
//! substitution points `{Config:<property>}`, `{RevisionId}` and `{ExternalExecutionId}`,
//! because only the reader of ONE action's state can resolve those — and it names the
//! console base of the partition the Region read for belongs to ([`console_base`]), as the
//! service publishes it. Both ends go through [`resolve_catalog_placeholders`], which takes
//! the base its caller publishes, so neither the Region nor the per-action points can drift
//! apart between a published template and the link resolved from it.
//!
//! Nothing here opens a connection or resolves a name: the template is a response string
//! and the result is one too.

use super::*;

/// The reference an action type's URL template names one of the action's configuration
/// properties with, as `CreateCustomActionTypeInput$configurationProperties` documents
/// it (`{Config:<property>}`).
const CONFIG_REFERENCE_PREFIX: &str = "{Config:";

/// The most characters a reported URL carries: `ActionState$entityUrl` targets `Url`,
/// `@length(min: 1, max: 2048)` (`smithy_query query="shape" shape="ActionState"`).
const MAX_URL: usize = 2_048;

/// The settings the action type `id` publishes for a read in `region`, with its console
/// substitution point resolved onto `console`, or `None` when this account can reach no
/// action type with that identity, or that action type publishes none.
///
/// A registration of the identity wins over the catalog the service provides itself,
/// exactly as the listing's own view of both does
/// ([`ComAmazonawsCodepipelineCodepipeline20150709State::action_type_catalog`]), so one
/// action type cannot publish two different sets of URLs.
pub fn action_type_settings(
    store: &ComAmazonawsCodepipelineCodepipeline20150709State,
    id: &ActionTypeId,
    console: &str,
    region: &str,
) -> Option<ActionTypeSettings> {
    let settings = match store.registered_action_type(&ActionTypeKey::from_id(id)) {
        Some(record) => record.settings.clone(),
        None => built_in_action_type(id)?.record().settings,
    }?;
    Some(resolve_settings_placeholders(&settings, console, region))
}

/// The `ActionState$entityUrl` of the declared action `action`, or `None` when its action
/// type publishes no `entityUrlTemplate` or the template names a configuration property
/// the action does not configure.
///
/// `execution` is the execution whose run of the action is being reported, when one has
/// run it: its variables are what the action's configuration placeholders resolve to
/// ([`execution::resolved_configuration`]), so the link names the resource the action
/// really acted on rather than the unresolved `#{namespace.key}` text.
///
/// `console` is the base the link is PUBLISHED on — the address this emulator announces and
/// answers on ([`reported_link_base`]) — and `region` is the Region the state is being read
/// for, which is what the template's own Region point carries
/// ([`resolve_catalog_placeholders`]).
pub fn action_entity_url(
    store: &ComAmazonawsCodepipelineCodepipeline20150709State,
    action: &ActionDeclaration,
    execution: Option<&PipelineExecutionRecord>,
    console: &str,
    region: &str,
) -> Option<String> {
    let template =
        action_type_settings(store, &action.action_type_id, console, region)?.entity_url_template?;
    let variables = execution
        .map(PipelineExecutionRecord::resolution_variables)
        .unwrap_or_default();
    let configuration = execution::resolved_configuration(action, &variables);
    resolve_url_template(&template, &configuration)
}

/// `template` with the two placeholders the catalog table writes for the console a deep
/// link opens in and the Region that console is read in
/// ([`super::CATALOG_CONSOLE_PLACEHOLDER`], [`super::CATALOG_REGION_PLACEHOLDER`])
/// resolved for this read.
///
/// This is the ONE expander both ends of a settings template go through — the catalog a
/// listing publishes ([`super::built_in_catalog`]) and the link an action's state reports —
/// so the Region and the per-action points a reader is served are the same text in both. The
/// console placeholder resolves to `console`, which is what each end publishes a deep link
/// on (the partition's AWS console for a published template, [`console_base`]; the address
/// this emulator answers on for a link it hands a caller, [`reported_link_base`]), and the
/// Region placeholder to `region`; the per-action substitution points
/// (`{Config:<property>}`, `{RevisionId}`, `{ExternalExecutionId}`) are left as they stand,
/// because only a reader of one action can resolve those. A template naming neither
/// placeholder — a partner's own page, or one a caller registered — resolves to itself, host
/// and all.
///
/// `region` is a Region label (`super::request_region` admits nothing else) and `console` is
/// an address of this emulator's or a console base of the stated hosts, so no text a request
/// chose is written into the result.
#[must_use]
pub fn resolve_catalog_placeholders(template: &str, console: &str, region: &str) -> String {
    template
        .replace(super::CATALOG_CONSOLE_PLACEHOLDER, console)
        .replace(super::CATALOG_REGION_PLACEHOLDER, region)
}

/// `settings` with every member's console and Region substitution points resolved for a read
/// in `region`, onto the base `console` ([`resolve_catalog_placeholders`]), member by member:
/// the four members are four links into the same read, so one of them cannot be resolved
/// without the others.
#[must_use]
pub fn resolve_settings_placeholders(
    settings: &ActionTypeSettings,
    console: &str,
    region: &str,
) -> ActionTypeSettings {
    let resolved = |template: &Option<String>| {
        template
            .as_deref()
            .map(|template| resolve_catalog_placeholders(template, console, region))
    };
    ActionTypeSettings {
        third_party_configuration_url: resolved(&settings.third_party_configuration_url),
        entity_url_template: resolved(&settings.entity_url_template),
        execution_url_template: resolved(&settings.execution_url_template),
        revision_url_template: resolved(&settings.revision_url_template),
    }
}

/// The scheme a console base is reached over: the AWS console is served over HTTPS and
/// nothing else, so a link into it carries that scheme whatever the template's own text is.
/// Every listener of this process presents the core's certificate, so an address this
/// emulator publishes a link on carries the same scheme.
const CONSOLE_SCHEME: &str = "https://";

/// The base a link this service hands a caller to FOLLOW opens at: `authority`, the
/// `host[:port]` this emulator announces and answers on ([`super::announced_authority`],
/// the reading every URL this service publishes takes), with no trailing slash, so a
/// template appends its own path, query and fragment to it exactly as it would to a console
/// base.
///
/// See the module note for why a reported link is published here rather than on the console
/// host a published template names: this is the only endpoint a client of this emulator can
/// resolve and dial.
#[must_use]
pub fn reported_link_base(authority: &str) -> String {
    format!("{CONSOLE_SCHEME}{authority}")
}

/// The AWS console base a PUBLISHED template's deep link into `region`'s console opens at:
/// the scheme and host of the console the Region's PARTITION is administered through, with
/// no trailing slash, so a template appends its own path, query and fragment to it.
///
/// This is the catalog end's base ([`resolve_settings_placeholders`] for a listing of the
/// action types the service publishes); a link this service RESOLVES and hands a caller is
/// published on [`reported_link_base`] instead, for the reason the module note states.
///
/// A console base is the partition's ([`PARTITION_CONSOLE_HOSTS`]) rather than one host per
/// Region: a template that opens on the console placeholder names the Region in its own
/// `{Region}` query or fragment ([`super::CATALOG_REGION_PLACEHOLDER`]), which is where the
/// console reads which Region's page to show. So a Region decides the console HOST only
/// where its partition has a console of its own.
///
/// `region` is a Region label (`super::request_region` admits nothing else), so the result
/// is one of the stated console hosts and never a host a request chose.
#[must_use]
pub fn console_base(region: &str) -> String {
    let host = PARTITION_CONSOLE_HOSTS
        .into_iter()
        .find_map(|(prefix, host)| region.starts_with(prefix).then_some(host))
        .unwrap_or(DEFAULT_CONSOLE_HOST);
    format!("{CONSOLE_SCHEME}{host}")
}

/// The console host of each partition whose Regions carry a label prefix of their own: the
/// China Regions (`cn-`) are administered through `console.amazonaws.cn` and the GovCloud
/// Regions (`us-gov-`) through `console.amazonaws-us-gov.com`. The prefixes are the ones AWS
/// partitions its Region labels by, read here as the partition of a Region is read
/// everywhere.
const PARTITION_CONSOLE_HOSTS: [(&str, &str); 2] = [
    ("cn-", "console.amazonaws.cn"),
    ("us-gov-", "console.amazonaws-us-gov.com"),
];

/// The console host of every Region that belongs to no partition of its own: the commercial
/// partition's, which is the partition every ARN this emulator mints names.
const DEFAULT_CONSOLE_HOST: &str = "console.aws.amazon.com";

/// `template` with every `{Config:<property>}` reference replaced by `configuration`'s
/// value for that property.
///
/// `None` — the action reports no URL of this kind at all — when a reference names a
/// property the action does not configure (the link would carry template text where a
/// resource name belongs) or when the result would pass [`MAX_URL`], the length the
/// member carrying it is modelled for. A template with no reference in it resolves to
/// itself.
///
/// A replacement's own text is never re-scanned: a configuration value that itself looks
/// like a reference is substituted literally, so no chain of configuration values can
/// expand one template beyond the single pass this makes.
///
/// The walk is [`references::substitute_references`], the one scanner both reference forms
/// of this service are walked by, under the
/// [`Unresolved::NoResolution`](references::Unresolved::NoResolution) policy: a URL is
/// either the resource's or absent.
pub fn resolve_url_template(
    template: &str,
    configuration: &BTreeMap<String, String>,
) -> Option<String> {
    references::substitute_references(
        template,
        CONFIG_REFERENCE_PREFIX,
        MAX_URL,
        references::Unresolved::NoResolution,
        &references::value_in(configuration),
    )
}
