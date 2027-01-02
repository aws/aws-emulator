// SPDX-License-Identifier: CC0-1.0

//! @op ComposeEnvironments
//! Implemented: COMPOSES THE GROUP. "Create or update a group of environments
//! that each run a separate component of a single application. Takes a list of
//! version labels that specify application source bundles for each of the
//! environments to create or update. The name of each environment and other
//! required information must be included in the source bundles in an
//! environment manifest named `env.yaml`" — so every version label the request
//! names is resolved to the environment manifest in that version's source
//! bundle (`crate::state::environment_manifest`), and the environment that
//! manifest describes is LAUNCHED under the name it declares
//! (`crate::state::composed_environment_name`). `GroupName` is "the name of the
//! group to which the target environments belong. Specify a group name only if
//! the environment name defined in each target environment's manifest ends with
//! a + (plus) character", so a manifest name ending in that placeholder is a
//! per-group TEMPLATE the request's group completes: the same manifest set
//! composed under two groups is two sets of environments, one per group, each
//! named by its manifest with the placeholder replaced by that group. A label
//! whose manifest names an
//! environment this Region already holds UPDATES that environment instead,
//! deploying the version the label names to it — which is why composing the
//! same group twice leaves one environment per manifest rather than two. The
//! answer is the `EnvironmentDescription` of every environment the call created
//! or updated, in the order the request listed its labels.
//! The launch itself is `CreateEnvironment`'s
//! (`crate::ops::create_environment::CreateEnvironment::create_the_environment`)
//! and the deployment is `UpdateEnvironment`'s
//! (`crate::ops::update_environment::UpdateEnvironment::update_the_environment`),
//! so a composed environment is the same resource a created one is: the same
//! status it starts in, the same addresses it publishes, the same resources
//! provisioned for it and the same move to `Ready` the clock owes it. What a
//! composition adds is the one member only it writes: "a list of links to other
//! environments in the same group", read out of the manifest that declared them
//! (`crate::state::manifest_environment_links`) — and the one launch condition
//! only it has: the manifest is the whole of what configures the environment,
//! so a manifest associating no IAM instance profile leaves the launch with
//! none and that launch cannot be provisioned
//! (`crate::state::environment_launch_failure`).
//! Whether the caller may make the call at all is IAM's decision, taken first
//! (`crate::service::authorization`).
//! What the call RESOLVES before it composes anything is what the request
//! NAMES. The APPLICATION is resolved first — a request whose `ApplicationName`
//! names no application this account holds, or that names none at all, is
//! refused `400` `MissingParameter` with
//! `crate::state::COMPOSE_MISSING_APPLICATION_MESSAGE`, since there is no
//! application-less compose — and then EVERY version label is resolved against
//! that application's own versions. A label the application has no version for,
//! and a version whose bundle carries no environment manifest naming an
//! environment (`crate::state::environment_manifest`), name no source bundle a
//! composition could read an environment out of and are refused rather than
//! quietly skipped. A version whose pre-processing has not succeeded carries no
//! validated manifest either, and is refused as the configuration failure it is.
//! A request naming more labels than the account may hold environments asks for
//! more than the limit admits, which is the modelled too-many refusal. Every
//! label is resolved BEFORE the first environment is launched, so a request
//! carrying one label it cannot read composes nothing at all.
//! This is the ONLY file to touch for this operation.

//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `ComposeEnvironments::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `ComposeEnvironments`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json")
//! ```
//!
//! Create or update a group of environments that each run a separate component of a single
//! application. Takes a list of version labels that specify application source bundles for
//! each of the environments to create or update. The name of each environment and other
//! required information must be included in the source bundles in an environment manifest
//! named env.yaml. See Compose Environments for details.
//!
//! ## Input
//!
//! * `ApplicationName` (ApplicationName, len 1..100) — The name of the application to which
//!   the specified source bundles belong.
//! * `GroupName` (GroupName, len 1..19) — The name of the group to which the target
//!   environments belong. Specify a group name only if the environment name defined in each
//!   target environment's manifest ends with a + (plus) character. See Environment Manifest
//!   (env.yaml) for details.
//! * `VersionLabels` (VersionLabels) — A list of version labels, specifying one or more
//!   application source bundles that belong to the target application. Each source bundle
//!   must include an environment manifest that specifies the name of the environment and the
//!   name of the solution stack to use, and optionally can specify environment links to
//!   create.
//!
//! ## Output
//!
//! * `Environments` (EnvironmentDescriptionsList) — Returns an EnvironmentDescription list.
//! * `NextToken` (Token) — In a paginated request, the token that you can pass in a
//!   subsequent request to get the next response page.
//!
//! ## Errors
//!
//! * `InsufficientPrivilegesException` (HTTP 403) — The specified account does not have
//!   sufficient privileges for one or more Amazon Web Services services.
//! * `TooManyEnvironmentsException` (HTTP 400) — The specified account has reached its limit
//!   of environments.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ComposeEnvironmentsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ComposeEnvironmentsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.elasticbeanstalk#ComposeEnvironments")]
#[derive(Debug)]
pub enum ComposeEnvironmentsErrorModeled {
    InsufficientPrivilegesException(InsufficientPrivilegesException),
    TooManyEnvironmentsException(TooManyEnvironmentsException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::compose_environments::ComposeEnvironmentsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ComposeEnvironmentsError = crate::scaffolded::Scaffolded<ComposeEnvironmentsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ComposeEnvironmentsErrorModeled> for ComposeEnvironmentsError {
    fn from(modeled: ComposeEnvironmentsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ComposeEnvironments` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ComposeEnvironments<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ComposeEnvironments<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ComposeEnvironments<Eng>
{
    type Input = ComposeEnvironmentsInput;
    type Output = ComposeEnvironmentsOutput;
    type Error = ComposeEnvironmentsError;

    const NAME: &'static str = "ComposeEnvironments";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::COMPOSE_ENVIRONMENTS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::COMPOSE_ENVIRONMENTS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let region = crate::state::request_region(ctx);
        // Whether this caller may make the call at all is IAM's decision, taken
        // BEFORE anything is read: it is taken on the application the request
        // names, exactly as it is for every other call that acts on an
        // application.
        if let Some(message) = crate::service::authorization::refusal(
            &*self.engine,
            ctx,
            <Self as smithy_server_runtime::Operation>::NAME,
            &crate::state::application_resource(&region, input.application_name.as_deref()),
        ) {
            return Err(ComposeEnvironmentsError::access_denied(message));
        }
        // WHETHER the request is answered at all, decided under this service's
        // store and given back before the first environment is launched: the
        // application the call acts inside and the source bundle every version
        // label names ([`Self::resolve_request`]).
        let components = self.resolve_request(&input)?;
        // "Create or update a group of environments that each run a separate
        // component of a single application": one component per version label,
        // composed in the order the request listed them, and the answer is the
        // description of every one of them.
        let mut environments = Vec::with_capacity(components.len());
        for component in &components {
            environments.push(self.compose_component(&input, &region, ctx, component).await?);
        }
        Ok(ComposeEnvironmentsOutput {
            environments: Some(environments),
            // Every environment the call composed is reported, so there is no
            // further page for a continuation token to name.
            next_token: None,
        })
    }
}

/// The `MissingParameter` sentence a composition whose version label names no
/// source bundle it can compose an environment from is refused with.
///
/// "The name of each environment and other required information must be included
/// in the source bundles in an environment manifest named `env.yaml`": a version
/// the application does not have, and one whose bundle carries no manifest naming
/// an environment, are both versions this operation can take no environment out
/// of. WHOLLY FIXED text, as the recorded refusal words it: it states that no
/// usable version was found and quotes neither the label nor the application back.
const NO_VALID_APPLICATION_VERSION: &str = "No valid application version found.";

/// ONE COMPONENT of the group a composition composes: the version label that
/// names it and the environment manifest in that version's source bundle, which
/// is everything the composition knows about the environment to create or
/// update ("the name of each environment and other required information must be
/// included in the source bundles in an environment manifest named
/// `env.yaml`").
struct Component {
    version_label: String,
    manifest: crate::state::EnvironmentManifest,
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> ComposeEnvironments<Eng> {
    /// Resolve what the request names, under this service's store, into the
    /// components of the group to compose.
    ///
    /// The store is taken, read and given back BEFORE the first environment is
    /// launched: every label of the request is resolved first, so a request
    /// carrying one label it cannot read an environment out of composes nothing
    /// at all rather than half a group.
    fn resolve_request(
        &self,
        input: &ComposeEnvironmentsInput,
    ) -> Result<Vec<Component>, ComposeEnvironmentsError> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ComposeEnvironmentsError::internal_failure("the Elastic Beanstalk store is unavailable")
        })?;
        let mut store = state.lock();
        // An application whose deletion the clock has already completed is gone
        // and a version whose pre-processing it has completed carries the status
        // that pre-processing reached, so settle what the clock already made due
        // before either of them is read.
        store.materialize_due_transitions();
        self.resolve(&store, input)
    }

    /// RESOLVE what the request names, under this service's store: the
    /// application the call acts inside and the source bundle every version
    /// label names. Answers the refusal of the first label that names no source
    /// bundle a composition could read an environment out of, and the components
    /// of the group for a request every label of which resolves.
    fn resolve(
        &self,
        store: &crate::state::ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
        input: &ComposeEnvironmentsInput,
    ) -> Result<Vec<Component>, ComposeEnvironmentsError> {
        let requested = input.version_labels.as_deref().unwrap_or_default();

        // "The name of the application to which the specified source bundles
        // belong": the labels below are resolved under it, so a request that
        // names no application, or one this account does not hold, names none of
        // the source bundles a composition reads its environments out of —
        // there is no application-less compose. It is the FIRST thing the call
        // resolves, ahead of everything else the request carries, and the
        // refusal is the store's one statement of that condition
        // ([`crate::state::COMPOSE_MISSING_APPLICATION_MESSAGE`]).
        let application_name = input.application_name.clone().unwrap_or_default();
        if !store.applications.contains_key(&application_name) {
            return Err(ComposeEnvironmentsError::missing_parameter(
                crate::state::COMPOSE_MISSING_APPLICATION_MESSAGE,
            ));
        }

        // A composition asks for one environment per version label it resolves,
        // so a request naming more labels than the account may hold
        // environments asks for more environments than its limit admits — the
        // modelled too-many refusal, taken BEFORE a single source bundle is
        // read, which is also what bounds the work one request can ask of this
        // call.
        if requested.len() > crate::state::MAX_ENVIRONMENTS {
            return Err(too_many_environments());
        }
        // "A list of version labels, specifying one or more application source
        // bundles that belong to the target application": the labels are what
        // the call resolves, and two mentions of one label name one source
        // bundle — the manifest in that one bundle — so a repeated label names
        // one component and is composed once.
        let mut version_labels: Vec<&String> = Vec::new();
        for version_label in requested {
            if !version_labels.contains(&version_label) {
                version_labels.push(version_label);
            }
        }

        // A label can fail to name a source bundle in two different ways. A
        // label NO VERSION of this application carries — one of a version of
        // another application included — names no source bundle at all, and so
        // does a version whose bundle carries no environment manifest naming an
        // environment: neither is a version an environment could be composed out
        // of. A version whose PRE-PROCESSING has not succeeded is a different
        // refusal: `Process` "pre-processes and validates the environment
        // manifest (env.yaml) and configuration files in the source bundle",
        // which is exactly the file a composition reads, so a version that
        // has not passed it carries no validated configuration and the refusal
        // is the configuration one.
        let mut components = Vec::with_capacity(version_labels.len());
        let mut composed_names: Vec<String> = Vec::new();
        for version_label in version_labels {
            let Some(version) = store
                .application_versions
                .get(&(application_name.clone(), version_label.clone()))
            else {
                return Err(ComposeEnvironmentsError::missing_parameter(
                    NO_VALID_APPLICATION_VERSION,
                ));
            };
            if !version.is_successfully_processed() {
                return Err(ComposeEnvironmentsError::configuration_validation(
                    crate::state::unprocessed_version_refusal(version_label, &version.status),
                ));
            }
            let manifest = version
                .bundle
                .as_ref()
                .and_then(crate::state::environment_manifest)
                .filter(|manifest| manifest.environment_name.is_some());
            let Some(manifest) = manifest else {
                return Err(ComposeEnvironmentsError::missing_parameter(
                    NO_VALID_APPLICATION_VERSION,
                ));
            };
            // "A group of environments that each run a SEPARATE COMPONENT of a
            // single application": a component is one ENVIRONMENT, so two
            // labels whose manifests declare one environment name name one
            // component — the call composes that environment once, out of the
            // first source bundle the request listed for it, rather than
            // composing it twice or composing two environments under one name.
            let composed_name = crate::state::composed_environment_name(
                manifest.environment_name.as_deref().unwrap_or_default(),
                input.group_name.as_deref(),
            );
            if composed_names.contains(&composed_name) {
                continue;
            }
            composed_names.push(composed_name);
            components.push(Component {
                version_label: version_label.clone(),
                manifest,
            });
        }
        Ok(components)
    }

    /// COMPOSE one component of the group: create the environment its manifest
    /// describes, or update the one that already stands under the name the
    /// manifest declares.
    ///
    /// The name is the manifest's own, completed by the group where it ends in
    /// the group placeholder ([`crate::state::composed_environment_name`]) —
    /// which is what makes a composition idempotent per group: the second
    /// composition of one manifest set finds the environments the first one
    /// launched and deploys to them instead of launching a second copy.
    async fn compose_component(
        &self,
        input: &ComposeEnvironmentsInput,
        region: &str,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        component: &Component,
    ) -> Result<CreateEnvironmentOutput, ComposeEnvironmentsError> {
        let environment_name = crate::state::composed_environment_name(
            component
                .manifest
                .environment_name
                .as_deref()
                .unwrap_or_default(),
            input.group_name.as_deref(),
        );
        if let Some(standing) = self.standing_environment(region, &environment_name) {
            return self
                .compose_onto(input, region, ctx, component, &standing)
                .await;
        }
        let launch = CreateEnvironmentInput {
            application_name: input.application_name.clone().unwrap_or_default(),
            environment_name: Some(environment_name.clone()),
            // "Specify a group name only if the environment name defined in each
            // target environment's manifest ends with a + (plus) character": the
            // group the launch belongs to, which also completes the `CName` such
            // a manifest declares.
            group_name: input.group_name.clone(),
            description: None,
            // The prefix the environment is published under is the `CName` the
            // manifest declares, completed by the group exactly as the name is —
            // resolved by the launch itself, out of the same manifest, so one
            // reading of the file decides both.
            cname_prefix: None,
            // "Each source bundle must include an environment manifest that
            // specifies the name of the environment and the name of the solution
            // stack to use": the platform version this component runs is the
            // manifest's, and so is the tier it runs in and the configuration it
            // is launched with.
            tier: Some(crate::state::manifest_environment_tier(&component.manifest)),
            tags: None,
            // "Takes a list of version labels that specify application source
            // bundles for each of the environments to create or update": the
            // label is the release this component runs.
            version_label: Some(component.version_label.clone()),
            template_name: None,
            solution_stack_name: component.manifest.solution_stack.clone(),
            platform_arn: None,
            option_settings: Some(component.manifest.option_settings.clone()),
            options_to_remove: None,
            operations_role: None,
        };
        let launched = crate::ops::create_environment::CreateEnvironment::new(self.engine.clone())
            .create_the_environment(&launch, region, ctx)
            .await;
        let launched = match launched {
            Ok(launched) => launched,
            Err(refusal) => {
                // Another composition of the same group may have taken the name
                // between this call's lookup and its launch. "Create or UPDATE":
                // the environment now standing under the name is this
                // component's, so the call deploys to it rather than reporting
                // a name clash with a group it is itself composing.
                let Some(standing) = self.standing_environment(region, &environment_name) else {
                    return Err(composed_launch_failure(refusal));
                };
                return self
                    .compose_onto(input, region, ctx, component, &standing)
                    .await;
            }
        };
        // "A list of links to other environments in the same group" — a link is
        // "defined in the environment's manifest", so it is written for the
        // environment a composition launched and for no other, once the launch
        // has minted the record it belongs to
        // ([`crate::state::manifest_environment_links`]).
        let links = crate::state::manifest_environment_links(
            &component.manifest,
            input.group_name.as_deref(),
        );
        // "Environment must have instance profile associated with it": the
        // manifest is the WHOLE of what configures the environment a composition
        // launches — "the name of each environment and other required
        // information must be included in the source bundles in an environment
        // manifest" — so a manifest that associates no IAM instance profile
        // leaves this launch with none at all, and a launch with no instance
        // profile cannot be provisioned. The launch is still accepted and the
        // environment still recorded: the refusal is reported where a client
        // reads the progress of a launch, as the environment's own `ERROR` event
        // and the terminal status the clock takes it to
        // (`crate::state::environment_launch_failure`).
        let unprovisionable =
            crate::state::associated_instance_profile(&component.manifest.option_settings)
                .is_none()
                .then(crate::state::missing_instance_profile_diagnosis);
        if links.is_empty() && unprovisionable.is_none() {
            return Ok(launched);
        }
        let environment_id = launched.environment_id.clone().unwrap_or_default();
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ComposeEnvironmentsError::internal_failure("the Elastic Beanstalk store is unavailable")
        })?;
        {
            let mut store = state.lock();
            if !links.is_empty() {
                store.record_environment_links(&environment_id, links);
            }
            if let Some(diagnosis) = unprovisionable {
                store.fail_environment_launch(
                    &environment_id,
                    diagnosis,
                    &crate::state::new_request_id(),
                );
            }
        }
        // Rendered again so the composing call reports the very links every
        // later read of the environment reports.
        Ok(self.described(&environment_id).unwrap_or(launched))
    }

    /// COMPOSE onto the environment that already stands under this component's
    /// name: "create or UPDATE a group of environments", so the version the
    /// label names is DEPLOYED to it rather than a second environment being
    /// launched beside it.
    ///
    /// An environment already running that release has nothing to deploy, and
    /// one that is not `Ready` is in no state to take a deployment ("Ready:
    /// Environment is available to have an action performed on it, such as
    /// update or terminate") — the guard `UpdateEnvironment` answers in. Either
    /// way the environment is REPORTED as it stands, which is what makes a
    /// composition repeated over a group still being launched answer with that
    /// group rather than refuse it.
    async fn compose_onto(
        &self,
        input: &ComposeEnvironmentsInput,
        region: &str,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        component: &Component,
        standing: &StandingEnvironment,
    ) -> Result<CreateEnvironmentOutput, ComposeEnvironmentsError> {
        let deploys = standing.is_ready
            && standing.version_label.as_deref() != Some(component.version_label.as_str());
        if !deploys {
            return self.described(&standing.environment_id).ok_or_else(|| {
                ComposeEnvironmentsError::internal_failure(
                    "the composed environment was resolved but is gone",
                )
            });
        }
        let deployment = UpdateEnvironmentInput {
            application_name: input.application_name.clone(),
            environment_id: Some(standing.environment_id.clone()),
            environment_name: None,
            group_name: input.group_name.clone(),
            description: None,
            // An environment's tier is fixed at its launch, so a composition
            // that deploys to one states none: what the manifest declares is
            // what the environment was composed with.
            tier: None,
            version_label: Some(component.version_label.clone()),
            template_name: None,
            // The platform version and the configuration the manifest declares
            // are deployed with the release it names, exactly as they were at
            // the launch that composed this environment.
            solution_stack_name: component.manifest.solution_stack.clone(),
            platform_arn: None,
            option_settings: Some(component.manifest.option_settings.clone()),
            options_to_remove: None,
        };
        let updated = crate::ops::update_environment::UpdateEnvironment::new(self.engine.clone())
            .update_the_environment(&deployment, region, ctx)
            .await
            .map_err(composed_deployment_failure)?;
        Ok(composed_description(updated))
    }

    /// The environment that already STANDS under `environment_name` in this
    /// Region, if the account holds one that is not terminated — a terminated
    /// environment no longer holds its name, so the name is one a composition
    /// launches into.
    fn standing_environment(
        &self,
        region: &str,
        environment_name: &str,
    ) -> Option<StandingEnvironment> {
        let state = crate::state::service_state(&*self.engine)?;
        let mut store = state.lock();
        // A termination or a launch the clock has already completed is settled
        // before the name is read, so the status this reports is the one the
        // environment is really in.
        store.materialize_due_transitions();
        let environment = store
            .environment_named(region, environment_name)
            .filter(|environment| !environment.is_terminated())?;
        Some(StandingEnvironment {
            environment_id: environment.environment_id.clone(),
            is_ready: environment.is_ready(),
            version_label: environment.version_label.clone(),
        })
    }

    /// The description of the environment `environment_id` as it STANDS, read
    /// off the stored record — the same composition every read of it answers
    /// with ([`crate::state::environment_description`]).
    fn described(&self, environment_id: &str) -> Option<CreateEnvironmentOutput> {
        let state = crate::state::service_state(&*self.engine)?;
        let store = state.lock();
        let environment = store.environments.get(environment_id)?;
        Some(crate::state::environment_description!(
            CreateEnvironmentOutput,
            environment
        ))
    }
}

/// What a composition needs to know about the environment already standing
/// under one of its components' names: which record it is, whether it can take
/// a deployment, and the release it runs.
struct StandingEnvironment {
    environment_id: String,
    is_ready: bool,
    version_label: Option<String>,
}

/// The refusal a composition answers when the LAUNCH of one of its components
/// is refused.
///
/// The two errors a launch models are the two a composition models, so each is
/// carried over as itself; a refusal the service names without a modelled shape
/// (an unusable configuration, a parameter naming nothing) is the same
/// statement about the same request whichever call made it, so it is carried
/// over unchanged too.
fn composed_launch_failure(
    refusal: crate::ops::create_environment::CreateEnvironmentError,
) -> ComposeEnvironmentsError {
    use crate::ops::create_environment::CreateEnvironmentErrorModeled as Launch;
    match refusal {
        crate::scaffolded::Scaffolded::Modeled(Launch::InsufficientPrivilegesException(
            privileges,
        )) => ComposeEnvironmentsErrorModeled::InsufficientPrivilegesException(privileges).into(),
        crate::scaffolded::Scaffolded::Modeled(Launch::TooManyEnvironmentsException(limit)) => {
            ComposeEnvironmentsErrorModeled::TooManyEnvironmentsException(limit).into()
        }
        crate::scaffolded::Scaffolded::NotImplemented(signal) => {
            crate::scaffolded::Scaffolded::NotImplemented(signal)
        }
        crate::scaffolded::Scaffolded::Service(service) => {
            crate::scaffolded::Scaffolded::Service(service)
        }
        crate::scaffolded::Scaffolded::ValidationException(validation) => {
            crate::scaffolded::Scaffolded::ValidationException(validation)
        }
    }
}

/// The refusal a composition answers when the DEPLOYMENT onto one of its
/// components is refused, carried over the way [`composed_launch_failure`]
/// carries a launch's.
///
/// An update models one error a composition does not — the storage-location
/// limit, which a deployment to an existing environment does not reach — so it
/// is carried as the server failure it would be if it ever did.
fn composed_deployment_failure(
    refusal: crate::ops::update_environment::UpdateEnvironmentError,
) -> ComposeEnvironmentsError {
    use crate::ops::update_environment::UpdateEnvironmentErrorModeled as Deployment;
    match refusal {
        crate::scaffolded::Scaffolded::Modeled(Deployment::InsufficientPrivilegesException(
            privileges,
        )) => ComposeEnvironmentsErrorModeled::InsufficientPrivilegesException(privileges).into(),
        crate::scaffolded::Scaffolded::Modeled(Deployment::TooManyBucketsException(buckets)) => {
            ComposeEnvironmentsError::internal_failure(buckets.message.unwrap_or_default())
        }
        crate::scaffolded::Scaffolded::NotImplemented(signal) => {
            crate::scaffolded::Scaffolded::NotImplemented(signal)
        }
        crate::scaffolded::Scaffolded::Service(service) => {
            crate::scaffolded::Scaffolded::Service(service)
        }
        crate::scaffolded::Scaffolded::ValidationException(validation) => {
            crate::scaffolded::Scaffolded::ValidationException(validation)
        }
    }
}

/// The `EnvironmentDescription` a deployment answered with, as the element of
/// the list a composition reports.
///
/// The model binds one `EnvironmentDescription` shape to both operations and
/// the scaffold emits a struct per operation for it, with the same member list,
/// so the element is the same description under another Rust name.
fn composed_description(updated: UpdateEnvironmentOutput) -> CreateEnvironmentOutput {
    CreateEnvironmentOutput {
        environment_name: updated.environment_name,
        environment_id: updated.environment_id,
        application_name: updated.application_name,
        version_label: updated.version_label,
        solution_stack_name: updated.solution_stack_name,
        platform_arn: updated.platform_arn,
        template_name: updated.template_name,
        description: updated.description,
        endpoint_url: updated.endpoint_url,
        cname: updated.cname,
        date_created: updated.date_created,
        date_updated: updated.date_updated,
        status: updated.status,
        abortable_operation_in_progress: updated.abortable_operation_in_progress,
        health: updated.health,
        health_status: updated.health_status,
        resources: updated.resources,
        tier: updated.tier,
        environment_links: updated.environment_links,
        environment_arn: updated.environment_arn,
        operations_role: updated.operations_role,
        min_capacity_enabled: updated.min_capacity_enabled,
        alerts: updated.alerts,
    }
}

/// The modelled `TooManyEnvironmentsException`: "the specified account has
/// reached its limit of environments", as every refusal of a launch past that
/// limit states it — the limit from this service's own constant and nothing from
/// the request.
fn too_many_environments() -> ComposeEnvironmentsError {
    ComposeEnvironmentsErrorModeled::TooManyEnvironmentsException(TooManyEnvironmentsException {
        message: Some(format!(
            "The number of environments in this account has reached the limit of {}.",
            crate::state::MAX_ENVIRONMENTS
        )),
    })
    .into()
}
