// SPDX-License-Identifier: CC0-1.0

//! The AgentCore policy plane's state: one [`PolicyEngineRecord`] per
//! `policyEngineId`, each holding the policies created in it
//! ([`PolicyRecord`]), the ARNs both carry, the `CREATING` -> `ACTIVE`
//! transition the clock owes each, and the refusals a missing one is reported
//! with.
//!
//! The policies live inside the engine record rather than in a map of their own,
//! because a policy is addressed only THROUGH the engine that evaluates it
//! (`/policy-engines/{policyEngineId}/policies/{policyId}`) and is gone when the
//! engine is — the same reason a gateway target lives inside its gateway.

use std::collections::BTreeMap;
use std::str::FromStr;
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    ConflictException, CreatePolicyEngineInput, CreatePolicyEngineOutput, CreatePolicyInput,
    CreatePolicyOutput, CreatePolicyInformationProviderConfiguration, DeletePolicyEngineOutput,
    DeletePolicyOutput, GetPolicyEngineOutput, GetPolicyEngineSummaryOutput, GetPolicyOutput,
    GetPolicySummaryOutput, Policy,
    PolicyDefinition, PolicyEngine, PolicyEngineSummary, PolicyInformationProviderConfiguration,
    PolicyInformationProviderCredentialProvider, PolicySummary, ResourceNotFoundException,
    UpdatePolicyEngineOutput, UpdatePolicyOutput, UpdatedDescription,
    UpdatedPolicyInformationProviderConfiguration, ValidationException,
};

use super::policy_information_providers::{
    built_in_policy_information_provider, policy_information_provider_is_built_in,
    BUILT_IN_POLICY_INFORMATION_PROVIDER,
};
use super::{sorted_map, timestamp, VALIDATION_REASON_FIELD_VALIDATION_FAILED};

/// The ARN resource type a policy engine carries (`PolicyEngineArn`'s
/// `…:policy-engine/{policyEngineId}`), and the one a policy nests under it
/// (`PolicyArn`'s `…:policy-engine/{policyEngineId}/policy/{policyId}`).
pub const ARN_TYPE_POLICY_ENGINE: &str = "policy-engine";
pub const ARN_TYPE_POLICY: &str = "policy";

/// `PolicyEngineStatus` / `PolicyStatus` members this service drives. Both
/// enums' full value list is `CREATING | ACTIVE | UPDATING | DELETING |
/// CREATE_FAILED | UPDATE_FAILED | DELETE_FAILED` (`smithy_query
/// shape=PolicyEngineStatus,PolicyStatus`).
pub const POLICY_STATUS_CREATING: &str = "CREATING";
pub const POLICY_STATUS_ACTIVE: &str = "ACTIVE";
pub const POLICY_STATUS_UPDATING: &str = "UPDATING";
pub const POLICY_STATUS_DELETING: &str = "DELETING";

/// The URL a guardrail provider is called at when the request names none.
///
/// "If you omit it, `CheckPoint`, `PromptSecurity`, and `Zscaler` use their
/// default URL" (`smithy_query doc
/// shape=CreatePolicyInformationProviderConfiguration member=url`), which also
/// states each default, so the table below is that sentence and not a choice of
/// this emulator's. A provider the sentence gives no default for answers `None`;
/// [`resolved_policy_information_provider_url`] is what every caller reaches for.
pub fn default_policy_information_provider_url(provider: &str) -> Option<&'static str> {
    match provider {
        "CheckPoint" => Some("https://api.lakera.ai"),
        "PromptSecurity" => Some("https://useast.prompt.security"),
        "Zscaler" => Some("https://api.zseclipse.net"),
        _ => None,
    }
}

/// The modelled refusal of a guardrail provider registered with no URL that the
/// provider has no default for: the member the request got wrong is that
/// provider's `url`, named through the service's own field-validation sentence.
pub fn policy_information_provider_url_required(provider: &str) -> ValidationException {
    super::field_validation_failed(
        &format!("policyInformationProviderConfiguration.{provider}.url"),
        &format!("{provider} has no default URL, so a URL must be specified for it"),
    )
}

/// The URL a guardrail provider is REGISTERED at: the one the request named, or
/// the provider's own default when the request named none, and `None` when neither
/// names an endpoint the engine could call.
///
/// "If you omit it, `CheckPoint`, `PromptSecurity`, and `Zscaler` use their
/// default URL. Netskope and Rubrik have no default URL, so you must specify it"
/// (`smithy_query doc shape=CreatePolicyInformationProviderConfiguration
/// member=url`), so a `None` here is the request the create and the update both
/// refuse ([`policy_information_provider_url_required`]) rather than a URL this
/// service invents.
pub fn resolved_policy_information_provider_url(
    provider: &str,
    named: Option<&str>,
) -> Option<String> {
    named
        .map(ToString::to_string)
        .or_else(|| default_policy_information_provider_url(provider).map(ToString::to_string))
}

/// The providers a create registers on the engine, keyed as the request keyed
/// them, each with the URL the engine will call it at — or the refusal the first
/// provider that names no callable endpoint earns.
///
/// A request that registers none leaves the engine with an empty registry, which
/// every read of it reports as the built-in provider alone
/// ([`PolicyEngineRecord::policy_information_provider_configuration`]).
fn registered_policy_information_providers(
    requested: Option<
        std::collections::HashMap<String, CreatePolicyInformationProviderConfiguration>,
    >,
) -> Result<BTreeMap<String, PolicyInformationProviderRecord>, ValidationException> {
    let mut registered = BTreeMap::new();
    for (provider, configuration) in requested.unwrap_or_default() {
        if provider == BUILT_IN_POLICY_INFORMATION_PROVIDER {
            return Err(policy_information_provider_is_built_in(&provider));
        }
        let url = resolved_policy_information_provider_url(&provider, configuration.url.as_deref())
            .ok_or_else(|| policy_information_provider_url_required(&provider))?;
        registered.insert(
            provider,
            PolicyInformationProviderRecord {
                credential_provider: configuration.credential_provider,
                url,
            },
        );
    }
    Ok(registered)
}

/// The entry a policy resource's `statusReasons` carries while a deletion the
/// CALLER asked for is under way: "Additional information about the deletion
/// status" (`smithy_query doc shape=DeletePolicyResponse member=statusReasons`)
/// for a `DELETING` resource is that the deletion was initiated by the user,
/// which is what distinguishes it from a resource the service itself is
/// retiring.
///
/// Fixed text: nothing of the request or of the state is interpolated, because
/// the reason does not depend on which resource was deleted. Shared by the engine
/// and the policies it holds, so the one transition is reported in one sentence
/// by every response that describes it.
pub const POLICY_DELETION_INITIATED_REASON: &str = "Deletion initiated by user";

/// The entry a policy resource's `statusReasons` carries while a MODIFICATION the
/// caller asked for is under way, beside the deletion's own
/// ([`POLICY_DELETION_INITIATED_REASON`]): "additional information about the
/// policy status" for an `UPDATING` resource is that the update was initiated by
/// the user, which is what distinguishes an update in flight from a status the
/// service reached by failing.
///
/// Fixed text, for the same reason the deletion's is: the reason does not depend
/// on which resource was updated or on what the update changed.
pub const POLICY_UPDATE_INITIATED_REASON: &str = "Update initiated by user";

/// How long a freshly created policy engine or policy stays `CREATING` before
/// the clock owes it `ACTIVE`, and how long a policy whose deletion was accepted
/// stays readable in `DELETING` before the clock owes its removal.
///
/// The creates and the delete are all asynchronous — "This is an asynchronous
/// operation. Use the GetPolicy operation to poll the status field to track
/// completion" (`smithy_query doc shape=CreatePolicy,DeletePolicy`) — and AWS
/// documents no duration for either transition, so the span is chosen: long
/// enough that a caller polling straight after the call still observes
/// `CREATING` or `DELETING`, short enough to keep a client script quick.
pub const POLICY_SETTLE_DELAY: Duration = Duration::from_secs(3);

/// How many policy engines this emulator will hold, and how many policies one
/// engine will hold.
///
/// `CreatePolicyEngine` and `CreatePolicy` both model
/// `ServiceQuotaExceededException` (HTTP 402) for exceeding the real service's
/// quota. Neither number is a fidelity claim about a published quota: each is
/// the emulator's own ceiling, set generously so no realistic workflow meets it,
/// so that a caller looping on create cannot grow this process's memory without
/// bound.
pub const MAX_POLICY_ENGINES: usize = 1_000;
pub const MAX_POLICIES_PER_POLICY_ENGINE: usize = 1_000;

/// The modelled not-found error for a policy engine this account does not hold:
/// the id the request's path carried, in the sentence this plane words it with
/// ("Policy engine with ID <policyEngineId> not found").
///
/// The text around the id is fixed; the id is the one the request named, so
/// every operation that resolves an engine reports a missing one identically.
pub fn policy_engine_not_found(policy_engine_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!(
            "Policy engine with ID {policy_engine_id} not found"
        )),
    }
}

/// The modelled conflict for a change asked of a policy engine whose own
/// asynchronous work is still under way: the engine is not `ACTIVE`, so the
/// request collides with the operation already running on it.
///
/// The text around the id is fixed and tells the caller what to wait for; the id
/// is the one the request's path carried.
pub fn policy_engine_concurrent_modification(policy_engine_id: &str) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Concurrent modification on policy engine with ID {policy_engine_id} detected, \
             please try again once the policy engine status is ACTIVE"
        )),
    }
}

/// The modelled conflict for a change asked of a policy whose own asynchronous
/// work is still under way: the policy is not `ACTIVE`, so the request collides
/// with the operation already running on it, exactly as a change asked of a busy
/// engine does ([`policy_engine_concurrent_modification`]).
///
/// The text around the id is fixed and tells the caller what to wait for; the id
/// is the one the request's path carried.
pub fn policy_concurrent_modification(policy_id: &str) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Concurrent modification on policy with ID {policy_id} detected, \
             please try again once the policy status is ACTIVE"
        )),
    }
}

/// The modelled conflict for a policy whose `name` this account already holds
/// one under: "The customer-assigned immutable name for the policy. Must be
/// unique within the account" (`smithy_query doc shape=CreatePolicy
/// member=name`), so a repeated name is a conflict rather than a second policy a
/// caller reading by name could not tell apart.
///
/// Fixed text: neither the name nor the policy already holding it is
/// interpolated, because the remedy — choose another name — does not depend on
/// either.
pub fn policy_name_conflict() -> ConflictException {
    ConflictException {
        message: Some("Policy with the same name already exists".to_string()),
    }
}

/// How this service words the refusal of a `DeletePolicyEngine` for an engine
/// that still holds policies: what the engine still contains, counted off this
/// service's own state, and the fact that it cannot be deleted like that.
///
/// "The policy engine must not have any associated policies before deletion"
/// (`smithy_query doc shape=DeletePolicyEngine`), so a policy is never silently
/// cascaded away with the engine that evaluates it. The text around the count is
/// fixed; the count is the number of policies the engine still holds.
pub fn policy_engine_has_policies(policies: usize) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Policy engine still contains {policies} policy and cannot be deleted"
        )),
    }
}

/// The modelled not-found error for a policy an engine of this account does not
/// hold, worded as [`policy_engine_not_found`] words a missing engine: the
/// resource and the id the request carried for it.
///
/// Reported by every route addressed TO one policy — its read, its summary, its
/// update and its delete — whatever part of that path fails to resolve: the
/// `policyEngineId` in the path routes the lookup to the engine that evaluates the
/// policy, so an engine this account holds none under and an engine that carries no
/// policy of that id are one absence, reported as the POLICY the request asked for.
/// A route addressed to the engine or to its policy COLLECTION reports the engine
/// instead ([`policy_engine_not_found`]).
pub fn policy_not_found(policy_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!("Policy with ID {policy_id} not found")),
    }
}

/// `arn:aws:bedrock-agentcore:{region}:{account}:policy-engine/{policyEngineId}`
/// — `PolicyEngineArn`'s pattern.
pub fn policy_engine_arn(region: &str, policy_engine_id: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_SERVICE,
        region,
        &format!("{ARN_TYPE_POLICY_ENGINE}/{policy_engine_id}"),
    )
}

/// `…:policy-engine/{policyEngineId}/policy/{policyId}` — `PolicyArn`'s pattern,
/// which nests the policy under the engine that evaluates it.
pub fn policy_arn(region: &str, policy_engine_id: &str, policy_id: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_SERVICE,
        region,
        &format!("{ARN_TYPE_POLICY_ENGINE}/{policy_engine_id}/{ARN_TYPE_POLICY}/{policy_id}"),
    )
}

/// The characters an ARN is written out of, which is what separates the ARNs a
/// policy statement NAMES from the rest of its text ([`policy_applies_to_scope`]).
///
/// Every `*Arn` pattern of this model spells an ARN out of alphanumerics and
/// `:`, `/`, `-`, `_`, `.` and the wildcard `*`
/// (`smithy_query shape=PolicyArn,GatewayArn,AgentRuntimeArn`), so a character
/// outside this set — a quote, a bracket, a comma, `=` or whitespace, which is
/// what a policy statement puts around the resources it names — ends one ARN.
fn is_arn_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, ':' | '/' | '-' | '_' | '.' | '*')
}

/// The statement a policy definition carries, or `None` for a definition that
/// carries none.
///
/// `PolicyDefinition` is a union of a Cedar policy, a Dogwood policy statement
/// and a reference to a GENERATED asset (`smithy_query shape=PolicyDefinition`):
/// the first two carry the statement text itself, while the third names the
/// generation and the asset it came from and so carries no statement of its own.
fn definition_statement(definition: &PolicyDefinition) -> Option<&str> {
    match definition {
        PolicyDefinition::Cedar(cedar) => Some(cedar.statement.as_str()),
        PolicyDefinition::Policy(statement) => Some(statement.statement.as_str()),
        PolicyDefinition::policyGeneration(_) => None,
    }
}

/// The entity type an AgentCore policy's resource scope is constrained TO, as the
/// refusal below names it.
///
/// A policy of this plane governs "agentic interactions with AgentCore Gateway"
/// and is "validated during creation against the Cedar schema generated from the
/// Gateway's tools' input schemas"
/// (`smithy_query doc shape=CreatePolicy`): the resources such a policy decides
/// about are the gateways of this control plane, so that schema declares the one
/// entity type a statement's resource position can be constrained to, and it is
/// the type the refusal tells a caller to constrain the resource to.
pub const POLICY_RESOURCE_ENTITY_TYPE: &str = "AgentCore::Gateway";

/// The modelled validation error for a policy statement whose RESOURCE position
/// is left unconstrained, in the words AWS answers it with ("When parsing the
/// policy statement, a wildcard resource was detected. To avoid unexpected
/// behavior changes, please constrain the resource either to a specific
/// <type> resource or to the <type> resource type.").
///
/// The sentence pair is fixed and the entity type is the one a statement of this
/// plane can be constrained to ([`POLICY_RESOURCE_ENTITY_TYPE`]); nothing of the
/// caller's statement is quoted, because the remedy — constrain the resource —
/// does not depend on what the statement said about the principal or the action.
/// `reason` says a field failed validation (the `definition` the request carried
/// is what has to change) and there is no `fieldList`: no value broke a MODELLED
/// constraint, which is what that list reports.
pub fn policy_wildcard_resource(resource_type: &str) -> ValidationException {
    ValidationException {
        message: format!(
            "When parsing the policy statement, a wildcard resource was detected. To avoid \
             unexpected behavior changes, please constrain the resource either to a specific \
             {resource_type} resource or to the {resource_type} resource type."
        ),
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: None,
    }
}

/// The modelled validation error for a policy statement the Cedar language cannot
/// parse, in the words AWS answers it with: the fixed head, and then one line per
/// error the parser reported.
///
/// The head is fixed for the class; the lines after it are the parser's own account
/// of what is wrong with the statement the caller sent, which is the only part of
/// the sentence that can depend on the statement — a caller repairs the text by
/// reading them. `reason` says a field failed validation (the `definition` the
/// request carried is what has to change) and there is no `fieldList`: no value
/// broke a MODELLED constraint, which is what that list reports.
pub fn policy_statement_unparseable(stated: &[String]) -> ValidationException {
    let listed: String = stated
        .iter()
        .map(|error| format!("\n* {error}"))
        .collect();
    ValidationException {
        message: format!(
            "When parsing the policy statement, the following errors occurred:{listed}"
        ),
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: None,
    }
}

/// The refusal a policy `definition` owes when the Cedar statement it carries
/// cannot be read as a policy at all, or leaves the RESOURCE position
/// unconstrained — and `None` when the statement parses and every statement in it
/// constrains that position.
///
/// A statement the Cedar language cannot PARSE is refused before anything else is
/// asked of it: nothing can be stored, evaluated or analysed, so the caller is told
/// what the parser found ([`policy_statement_unparseable`]).
///
/// A Cedar statement's scope states what the policy decides about in three
/// positions, and a position written as the bare variable matches every entity
/// there is. A policy of this plane whose resource position is that bare variable
/// therefore decides about every resource the engine evaluates, which this
/// service does not accept: the statement has to name a resource
/// (`resource == …`, `resource in …`) or restrict the position to a type
/// (`resource is …`, `resource is … in …`), and the caller is told so
/// ([`policy_wildcard_resource`]). The guard is on the PARSE of the statement
/// rather than on an analyzer finding, so it holds whichever
/// `PolicyValidationMode` the request asked for.
///
/// The scope is read off the PARSED form by the Cedar language's own
/// implementation (`cedar_policy`), the same parser this project's Cedar service
/// reads a statement's scope with, so the positions are those of the language
/// rather than of a reading of the text: a `resource` mentioned in a `when`
/// condition, inside a string or in a comment constrains nothing and is not
/// mistaken for a constraint. The statement reaches here already bounded by the
/// model's own length constraint on it (`CedarPolicy$statement` is 35..10000
/// characters, `smithy_query shape=CedarPolicy`), so no text larger than that is
/// ever parsed.
///
/// Only the CEDAR member of the union is read. The Dogwood member carries a
/// language of its own — "temporal conditions and information providers such as
/// guardrails" (`smithy_query doc shape=PolicyDefinition member=policy`) — whose
/// statements are not Cedar policies, and the generated-asset member carries no
/// statement at all ([`definition_statement`]).
pub fn policy_definition_defect(definition: &PolicyDefinition) -> Option<ValidationException> {
    let PolicyDefinition::Cedar(cedar) = definition else {
        return None;
    };
    let parsed = match cedar_policy::PolicySet::from_str(&cedar.statement) {
        Ok(parsed) => parsed,
        // A statement the language itself cannot read is no policy at all: there is
        // nothing to store, nothing to evaluate and no finding an analyzer could
        // soften, so it is refused whichever `PolicyValidationMode` the request asked
        // for, carrying the parser's own account of what is wrong with it
        // ([`policy_statement_unparseable`]).
        Err(errors) => {
            // The parser's own account, one line per error it reported: its rendering
            // separates them by lines, and each becomes one line of the sentence.
            let stated: Vec<String> = errors
                .to_string()
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect();
            return Some(policy_statement_unparseable(&stated));
        }
    };
    let wildcard_resource = parsed.policies().any(|policy| {
        matches!(
            policy.resource_constraint(),
            cedar_policy::ResourceConstraint::Any
        )
    });
    wildcard_resource.then(|| policy_wildcard_resource(POLICY_RESOURCE_ENTITY_TYPE))
}

/// Whether `policy` applies to the resource scope `scope` names — the question
/// `ListPolicies$targetResourceScope` filters a listing by: "Optional filter to
/// list policies that apply to a specific resource scope or resource type"
/// (`smithy_query doc shape=ListPoliciesRequest member=targetResourceScope`).
///
/// A policy states the resources it governs in its own statement and nowhere
/// else: `CreatePolicy` takes a name, a description, the two modes and the
/// `definition` (`smithy_query operation=CreatePolicy`), so the statement is the
/// only place a resource ARN of a policy is stored. A policy therefore applies to
/// a scope exactly when its statement NAMES that resource, and a policy whose
/// definition carries no statement at all ([`definition_statement`]) names no
/// resource and so matches no scope.
///
/// The statement is matched on the ARNs it carries ([`is_arn_character`]) rather
/// than on a substring of its text, so a scope naming one resource does not match
/// a statement naming another whose ARN merely begins with it.
pub fn policy_applies_to_scope(policy: &PolicyRecord, scope: &str) -> bool {
    definition_statement(&policy.definition).is_some_and(|statement| {
        statement
            .split(|character: char| !is_arn_character(character))
            .any(|named| named == scope)
    })
}

/// The `statusReasons` a policy resource in `status` reports: the CALLER-REQUESTED
/// change the resource is in the middle of — the deletion while it is `DELETING`,
/// the modification while it is `UPDATING` — and nothing for a status that is not
/// one of those, because a resource at rest and one this emulator brought into
/// being have failed in no way and so carry no reason beside the status itself.
///
/// Shared by the engine and by the policies it holds, so one transition is
/// reported in one sentence whichever resource is in it.
fn status_reasons_for(status: &str) -> Vec<String> {
    match status {
        POLICY_STATUS_DELETING => vec![POLICY_DELETION_INITIATED_REASON.to_string()],
        POLICY_STATUS_UPDATING => vec![POLICY_UPDATE_INITIATED_REASON.to_string()],
        _ => Vec::new(),
    }
}

/// What one policy engine's customer managed key fences: the key its policies are wrapped
/// under and the engine ARN every cryptographic operation on that key is performed for.
///
/// `None` for an engine that names no key of the caller's — its policies are wrapped under a
/// key AWS manages, whose policy AWS writes for the service that uses it, so there is no
/// statement of the caller's to judge a read of them against.
///
/// Read off the stored record and carried OUT of the store, so the question the key service
/// answers about it is asked with no guard of this service held.
#[must_use]
pub fn policy_engine_key_fence(engine: &PolicyEngineRecord) -> Option<(String, String)> {
    engine
        .encryption_key_arn
        .clone()
        .filter(|key_arn| !key_arn.trim().is_empty())
        .map(|key_arn| (key_arn, engine.policy_engine_arn.clone()))
}

/// One policy engine: what `CreatePolicyEngine` stored, the policies created in
/// it, and the transition to `ACTIVE` the clock owes it.
#[derive(Debug, Clone)]
pub struct PolicyEngineRecord {
    pub policy_engine_id: String,
    pub policy_engine_arn: String,
    /// The Region the create was signed for: the one the ARN above was built with,
    /// kept as its own field because this record is also read for the endpoint the
    /// engine calls its built-in guardrail provider at, and parsing a Region back out
    /// of an ARN to answer that would make every read depend on the ARN's grammar.
    /// Both are written once, by the create, from this one value.
    pub region: String,
    pub name: String,
    pub description: Option<String>,
    pub encryption_key_arn: Option<String>,
    /// The KMS grants this engine holds on the customer managed key its policies are
    /// wrapped under: empty for an engine that names no such key, and what
    /// `DeletePolicyEngine` retires
    /// ([`super::policy_engine_key_grants`]). Recorded because an authorization taken
    /// for one resource is withdrawn when that resource goes, and retiring it names the
    /// grant KMS minted.
    pub key_grants: Vec<super::policy_engine_key_grants::PolicyEngineKeyGrant>,
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// The status until [`settles_at`](Self::settles_at) passes.
    pub transient_status: String,
    /// The status from [`settles_at`](Self::settles_at) onwards.
    pub settled_status: String,
    /// The instant the transient status is owed its transition. Stored, never
    /// slept on: a read materialises the transition the clock already made due.
    pub settles_at: SystemTime,
    /// The instant an accepted deletion removes this record, once
    /// `DeletePolicyEngine` has accepted one; `None` for an engine nobody has
    /// deleted. Stored, never slept on: the removal is the clock's, materialised
    /// by
    /// [`expire_deleted_policy_engines_and_policies`](crate::state::ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState::expire_deleted_policy_engines_and_policies)
    /// on the next call that reads the policy plane.
    pub removal_due_at: Option<SystemTime>,
    /// Every policy created in this engine, keyed by `policyId`. The key order
    /// is the deterministic list order a policy listing pages over.
    pub policies: BTreeMap<String, PolicyRecord>,
    /// Every policy generation started in this engine, keyed by
    /// `policyGenerationId`. A generation is addressed only THROUGH the engine
    /// that provides its context, exactly as a policy is, so it lives here and
    /// goes when the engine does. The key order is the deterministic list order a
    /// generation listing pages over.
    pub policy_generations: BTreeMap<String, super::policy_generations::PolicyGenerationRecord>,
    /// The guardrail providers registered on this engine, keyed by provider name
    /// exactly as the request keyed them.
    pub policy_information_providers: BTreeMap<String, PolicyInformationProviderRecord>,
}

/// One guardrail provider registered on a policy engine: the credential provider
/// the engine calls it through and the URL it is called at.
///
/// The URL is RESOLVED where the provider is registered rather than where it is
/// read, so every later read reports the address the engine actually calls: the
/// one the request named, or the provider's own default when the request named
/// none ([`default_policy_information_provider_url`]).
#[derive(Debug, Clone)]
pub struct PolicyInformationProviderRecord {
    pub credential_provider: PolicyInformationProviderCredentialProvider,
    pub url: String,
}

impl PolicyEngineRecord {
    /// The engine a create stores for the request `requested` in `region`, under
    /// the id that create minted: `CREATING`, with the transition to `ACTIVE`
    /// owed by the clock rather than by the call.
    ///
    /// Answers the modelled refusal instead when a guardrail provider the request
    /// registers names no endpoint the engine could call, so no engine is ever
    /// stored holding one.
    pub fn created(
        region: &str,
        policy_engine_id: String,
        requested: CreatePolicyEngineInput,
        now: SystemTime,
    ) -> Result<Self, ValidationException> {
        let policy_information_providers = registered_policy_information_providers(
            requested.policy_information_provider_configuration,
        )?;
        Ok(Self {
            policy_engine_arn: policy_engine_arn(region, &policy_engine_id),
            policy_engine_id,
            region: region.to_string(),
            name: requested.name,
            description: requested.description,
            encryption_key_arn: requested.encryption_key_arn,
            // The grant this engine needs on a customer managed key is taken by the create
            // itself, with no store held, and recorded on the engine it was taken for.
            key_grants: Vec::new(),
            tags: sorted_map(requested.tags),
            created_at: now,
            updated_at: now,
            transient_status: POLICY_STATUS_CREATING.to_string(),
            settled_status: POLICY_STATUS_ACTIVE.to_string(),
            settles_at: now + POLICY_SETTLE_DELAY,
            removal_due_at: None,
            policies: BTreeMap::new(),
            policy_generations: BTreeMap::new(),
            policy_information_providers,
        })
    }

    /// Whether a deletion has been accepted for this engine: it reports
    /// `DELETING` and the clock owes its removal.
    pub fn is_deleting(&self) -> bool {
        self.removal_due_at.is_some()
    }

    /// Accept a deletion at `now`: the engine reports `DELETING` from this
    /// instant on and the clock owes its removal one settle span later, exactly
    /// as a policy's own accepted deletion is owed
    /// ([`PolicyRecord::accept_deletion`]).
    ///
    /// Idempotent, as `DeletePolicyEngine` is (`@idempotent`): a repeat while the
    /// deletion is still under way leaves the record and the instant it is owed
    /// alone rather than re-arming the clock.
    pub fn accept_deletion(&mut self, now: SystemTime) {
        if self.is_deleting() {
            return;
        }
        self.transient_status = POLICY_STATUS_DELETING.to_string();
        self.settled_status = POLICY_STATUS_DELETING.to_string();
        self.settles_at = now;
        self.removal_due_at = Some(now + POLICY_SETTLE_DELAY);
        self.updated_at = now;
    }

    /// The status this engine reports at `now`: the transient one until the
    /// transition the clock owes comes due, the settled one afterwards.
    pub fn status_at(&self, now: SystemTime) -> &str {
        if now < self.settles_at {
            &self.transient_status
        } else {
            &self.settled_status
        }
    }

    /// The reasons this engine's status at `now` carries: the change the caller
    /// asked for while that is what the engine is doing, and nothing otherwise
    /// — an engine at rest has failed in no way, so there is nothing to report
    /// beside the status itself.
    pub fn status_reasons_at(&self, now: SystemTime) -> Vec<String> {
        status_reasons_for(self.status_at(now))
    }

    /// Apply an accepted modification at `now`: the change is applied in full by
    /// this call and the engine stays `ACTIVE`, so the update's own answer and
    /// every later read report the settled status and no transition is owed.
    ///
    /// An update of this resource rewrites stored metadata only — the
    /// description and the guardrail-provider registry are the only members the
    /// request has — so there is nothing for the service to provision or retire
    /// and nothing for a caller to poll for. Only the engine's create and its
    /// deletion, which bring it into being and take it away, leave a transient
    /// status behind ([`Self::created`], [`Self::accept_deletion`]). Keeping the
    /// engine `ACTIVE` is also what lets the next write through: a change asked
    /// for straight after this one is not a concurrent modification, because
    /// this one is already done.
    ///
    /// `description` is the request's `UpdatedDescription` wrapper, applied as
    /// [`UpdatedDescription::patched`] applies one: a value sent for it replaces
    /// the description, and a wrapper carrying no value leaves the description
    /// the engine already held. Every other member of the engine — its name, its
    /// id, its ARN, its key — is not modifiable by this operation and is left as
    /// the create stored it.
    ///
    /// Answers the modelled refusal instead when a provider the request would
    /// register names no endpoint the engine could call — the same rule the create
    /// applies — and applies NOTHING in that case, so a refused update leaves the
    /// engine exactly as it was.
    pub fn accept_update(
        &mut self,
        description: Option<&UpdatedDescription>,
        providers: Option<
            &std::collections::HashMap<String, UpdatedPolicyInformationProviderConfiguration>,
        >,
        now: SystemTime,
    ) -> Result<(), ValidationException> {
        // The provider map is a PATCH of the registry, keyed by provider name: an
        // entry whose `providerConfiguration` is present registers or
        // re-configures that provider, and one that omits it unregisters it —
        // "to remove the provider from the policy engine, send an empty object"
        // (`smithy_query doc shape=UpdatedPolicyInformationProviderConfiguration`),
        // which is a removal this plane does serve, unlike the description's own
        // empty wrapper. A provider the request does not name is left as it was.
        //
        // Resolved in full BEFORE anything is applied, so a request this engine
        // refuses leaves no half-applied registry behind.
        let mut registrations: Vec<(String, Option<PolicyInformationProviderRecord>)> = Vec::new();
        for (provider, entry) in providers.into_iter().flatten() {
            if provider == BUILT_IN_POLICY_INFORMATION_PROVIDER {
                // "You can't include the built-in `BedrockGuardrails` provider in
                // this map": neither registering it nor removing it is a change
                // this engine can be asked for.
                return Err(policy_information_provider_is_built_in(provider));
            }
            let Some(configuration) = entry.provider_configuration.as_ref() else {
                registrations.push((provider.clone(), None));
                continue;
            };
            let registered = self.policy_information_providers.get(provider);
            let credential_provider = configuration
                .credential_provider
                .clone()
                .or_else(|| registered.map(|held| held.credential_provider.clone()));
            let Some(credential_provider) = credential_provider else {
                // There is nothing to register the provider with: the create's own
                // member is `@required`, so a provider that was never registered
                // and whose update names no credential provider stays unregistered.
                continue;
            };
            let url = match configuration.url.as_ref() {
                // The wrapper present with a value replaces the URL; present
                // without one puts the provider back on the default it has, which
                // a provider without one cannot be put back on.
                Some(wrapper) => resolved_policy_information_provider_url(
                    provider,
                    wrapper.optional_value.as_deref(),
                )
                .ok_or_else(|| policy_information_provider_url_required(provider))?,
                None => match registered {
                    Some(held) => held.url.clone(),
                    None => resolved_policy_information_provider_url(provider, None)
                        .ok_or_else(|| policy_information_provider_url_required(provider))?,
                },
            };
            registrations.push((
                provider.clone(),
                Some(PolicyInformationProviderRecord {
                    credential_provider,
                    url,
                }),
            ));
        }

        if let Some(wrapper) = description {
            self.description = wrapper.patched(self.description.take());
        }
        for (provider, registration) in registrations {
            match registration {
                Some(record) => {
                    self.policy_information_providers.insert(provider, record);
                }
                None => {
                    self.policy_information_providers.remove(&provider);
                }
            }
        }
        self.transient_status = POLICY_STATUS_ACTIVE.to_string();
        self.settled_status = POLICY_STATUS_ACTIVE.to_string();
        self.settles_at = now;
        self.updated_at = now;
        Ok(())
    }

    /// The guardrail providers registered on this engine, as every read of it
    /// reports them: the built-in provider this account's every engine carries,
    /// beside the credential provider and the URL the engine calls each
    /// request-registered provider through.
    ///
    /// "The guardrail providers registered on this policy engine, keyed by
    /// provider ID, including the built-in `BedrockGuardrails` provider", which is
    /// why the map is never empty and never absent: the built-in provider belongs
    /// to the engine rather than to any request, so it is projected here (see
    /// [`super::policy_information_providers`]) rather than stored on the record a
    /// create wrote.
    ///
    /// `settings` and `providerCapabilities` are the provider's own published
    /// catalogs — "the provider settings, keyed by setting name" and "the checks
    /// that the provider offers, keyed by check name". The built-in provider's are
    /// the ones that module publishes; a third-party provider of this emulator
    /// offers no check of its own, so its catalogs stay empty (both maps are
    /// modelled with a minimum length of zero) rather than being filled with
    /// entries nothing offers.
    /// `parts` and `served_base` are the request this map is reported to: the
    /// built-in provider's URL names the endpoint this emulator answers Amazon
    /// Bedrock's runtime on for THAT caller (see
    /// [`super::policy_information_providers`]), so the address a read reports is one
    /// its reader can reach.
    pub fn policy_information_provider_configuration(
        &self,
        parts: &::http::request::Parts,
        served_base: &str,
    ) -> Option<std::collections::HashMap<String, PolicyInformationProviderConfiguration>> {
        let mut reported = std::collections::HashMap::from([(
            BUILT_IN_POLICY_INFORMATION_PROVIDER.to_string(),
            built_in_policy_information_provider(parts, served_base, &self.region),
        )]);
        reported.extend(self.policy_information_providers.iter().map(
            |(provider, held)| {
                (
                    provider.clone(),
                    PolicyInformationProviderConfiguration {
                        credential_provider: held.credential_provider.clone(),
                        url: held.url.clone(),
                        settings: std::collections::HashMap::new(),
                        provider_capabilities: std::collections::HashMap::new(),
                    },
                )
            },
        ));
        Some(reported)
    }

    /// This engine as `CreatePolicyEngine`'s response envelope.
    pub fn create_output(
        &self,
        now: SystemTime,
        parts: &::http::request::Parts,
        served_base: &str,
    ) -> CreatePolicyEngineOutput {
        CreatePolicyEngineOutput {
            policy_engine_id: self.policy_engine_id.clone(),
            name: self.name.clone(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            policy_engine_arn: self.policy_engine_arn.clone(),
            status: self.status_at(now).to_string(),
            encryption_key_arn: self.encryption_key_arn.clone(),
            description: self.description.clone(),
            // "Additional information about the policy status. This provides
            // details about any failures or the current state": what the engine
            // is doing, which is the change the caller asked for while one is
            // under way and nothing for an engine at rest, which has failed in
            // no way.
            status_reasons: self.status_reasons_at(now),
            policy_information_provider_configuration: self
                .policy_information_provider_configuration(parts, served_base),
        }
    }

    /// This engine as `GetPolicyEngineSummary`'s response envelope: the metadata-only read,
    /// which "returns resource identifiers, status, timestamps, and the encryption key ARN,
    /// but does not include the description or status reasons" (`smithy_query doc
    /// shape=GetPolicyEngineSummary`), and which names no policy information provider either
    /// — the output shape declares none. It is rendered off the same stored record
    /// [`Self::create_output`] renders, with the excluded members dropped: a member the
    /// summary reported differently from the read of the same engine would be a difference no
    /// stored state justifies.
    ///
    /// It needs neither the request nor the served base, because the members it drops are the
    /// only ones that did.
    pub fn summary_output(&self, now: SystemTime) -> GetPolicyEngineSummaryOutput {
        GetPolicyEngineSummaryOutput {
            policy_engine_id: self.policy_engine_id.clone(),
            name: self.name.clone(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            policy_engine_arn: self.policy_engine_arn.clone(),
            status: self.status_at(now).to_string(),
            encryption_key_arn: self.encryption_key_arn.clone(),
        }
    }

    /// This engine as a `ListPolicyEngineSummaries` row: the METADATA-ONLY projection of a
    /// listing, which reports "resource identifiers, status, and timestamps for each policy
    /// engine, but does not include descriptions or status reasons"
    /// (`smithy_query doc shape=ListPolicyEngineSummaries`).
    ///
    /// `PolicyEngineSummary` declares the same members `GetPolicyEngineSummaryResponse` does
    /// (`smithy_query shape=PolicyEngineSummary`), so a summary listing's rows are rendered off
    /// the summary read of the same engine: a row that reported a member differently from the
    /// summary read of that engine would be a difference no stored state justifies.
    pub fn summary_entry(&self, now: SystemTime) -> PolicyEngineSummary {
        let summary = self.summary_output(now);
        PolicyEngineSummary {
            policy_engine_id: summary.policy_engine_id,
            name: summary.name,
            created_at: summary.created_at,
            updated_at: summary.updated_at,
            policy_engine_arn: summary.policy_engine_arn,
            status: summary.status,
            encryption_key_arn: summary.encryption_key_arn,
        }
    }

    /// This engine as `GetPolicyEngine`'s response envelope — the same members
    /// [`Self::create_output`] renders, read off the same record.
    pub fn get_output(
        &self,
        now: SystemTime,
        parts: &::http::request::Parts,
        served_base: &str,
    ) -> GetPolicyEngineOutput {
        let created = self.create_output(now, parts, served_base);
        GetPolicyEngineOutput {
            policy_engine_id: created.policy_engine_id,
            name: created.name,
            created_at: created.created_at,
            updated_at: created.updated_at,
            policy_engine_arn: created.policy_engine_arn,
            status: created.status,
            encryption_key_arn: created.encryption_key_arn,
            description: created.description,
            status_reasons: created.status_reasons,
            policy_information_provider_configuration: created
                .policy_information_provider_configuration,
        }
    }

    /// This engine as a `ListPolicyEngines` entry — `PolicyEngine` declares the
    /// same members as `CreatePolicyEngineResponse`
    /// (`smithy_query shape=PolicyEngine`), so a listing's entries are rendered
    /// from the one stored record here as well: an entry that reported a member
    /// differently from the read of the same engine would be a difference no
    /// stored state justifies.
    pub fn list_entry(
        &self,
        now: SystemTime,
        parts: &::http::request::Parts,
        served_base: &str,
    ) -> PolicyEngine {
        let created = self.create_output(now, parts, served_base);
        PolicyEngine {
            policy_engine_id: created.policy_engine_id,
            name: created.name,
            created_at: created.created_at,
            updated_at: created.updated_at,
            policy_engine_arn: created.policy_engine_arn,
            status: created.status,
            encryption_key_arn: created.encryption_key_arn,
            description: created.description,
            status_reasons: created.status_reasons,
            policy_information_provider_configuration: created
                .policy_information_provider_configuration,
        }
    }

    /// This engine as `DeletePolicyEngine`'s response envelope —
    /// `DeletePolicyEngineResponse` declares the same members as
    /// `CreatePolicyEngineResponse`, so it too is rendered from the one stored
    /// record: what the deletion reports about the engine is the engine, with the
    /// status the accepted deletion left on it.
    pub fn delete_output(
        &self,
        now: SystemTime,
        parts: &::http::request::Parts,
        served_base: &str,
    ) -> DeletePolicyEngineOutput {
        let created = self.create_output(now, parts, served_base);
        DeletePolicyEngineOutput {
            policy_engine_id: created.policy_engine_id,
            name: created.name,
            created_at: created.created_at,
            updated_at: created.updated_at,
            policy_engine_arn: created.policy_engine_arn,
            status: created.status,
            encryption_key_arn: created.encryption_key_arn,
            description: created.description,
            status_reasons: created.status_reasons,
            policy_information_provider_configuration: created
                .policy_information_provider_configuration,
        }
    }

    /// This engine as `UpdatePolicyEngine`'s response envelope —
    /// `UpdatePolicyEngineResponse` declares the same members as
    /// `CreatePolicyEngineResponse`, so it too is rendered from the one stored
    /// record: what the update reports about the engine is the engine, with the
    /// status and the timestamps the accepted change left on it.
    pub fn update_output(
        &self,
        now: SystemTime,
        parts: &::http::request::Parts,
        served_base: &str,
    ) -> UpdatePolicyEngineOutput {
        let created = self.create_output(now, parts, served_base);
        UpdatePolicyEngineOutput {
            policy_engine_id: created.policy_engine_id,
            name: created.name,
            created_at: created.created_at,
            updated_at: created.updated_at,
            policy_engine_arn: created.policy_engine_arn,
            status: created.status,
            encryption_key_arn: created.encryption_key_arn,
            description: created.description,
            status_reasons: created.status_reasons,
            policy_information_provider_configuration: created
                .policy_information_provider_configuration,
        }
    }
}

/// One policy created in a policy engine: the definition and modes the caller
/// supplied, and the transition to `ACTIVE` the clock owes it.
#[derive(Debug, Clone)]
pub struct PolicyRecord {
    pub policy_id: String,
    pub policy_arn: String,
    pub policy_engine_id: String,
    pub name: String,
    pub definition: PolicyDefinition,
    pub description: Option<String>,
    /// As the request carried it, with the model's own `ACTIVE` default already
    /// applied by the boundary walk.
    pub enforcement_mode: String,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// The status until [`settles_at`](Self::settles_at) passes.
    pub transient_status: String,
    /// The status from [`settles_at`](Self::settles_at) onwards.
    pub settled_status: String,
    /// The instant the transient status is owed its transition. Stored, never
    /// slept on: a read materialises the transition the clock already made due.
    pub settles_at: SystemTime,
    /// The instant an accepted deletion removes this record, once `DeletePolicy`
    /// has accepted one; `None` for a policy nobody has deleted. Stored, never
    /// slept on: the removal is the clock's, materialised by
    /// [`expire_deleted_policy_engines_and_policies`](crate::state::ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState::expire_deleted_policy_engines_and_policies)
    /// on the next call that reads the policy plane.
    pub removal_due_at: Option<SystemTime>,
}

impl PolicyRecord {
    /// The policy a create stores in the engine `policy_engine_id`, under the id
    /// that create minted, from the request `requested`.
    ///
    /// `enforcementMode` is taken as the request carries it, with the model's own
    /// `ACTIVE` default already applied by the boundary walk, so the policy is
    /// stored under the mode it will be enforced in. The engine id is the one the
    /// lookup resolved rather than the raw path member, so the stored policy and
    /// its ARN name the engine that actually holds it.
    pub fn created(
        region: &str,
        policy_engine_id: String,
        policy_id: String,
        requested: CreatePolicyInput,
        now: SystemTime,
    ) -> Self {
        Self {
            policy_arn: policy_arn(region, &policy_engine_id, &policy_id),
            policy_id,
            policy_engine_id,
            name: requested.name,
            definition: requested.definition,
            description: requested.description,
            enforcement_mode: requested.enforcement_mode,
            created_at: now,
            updated_at: now,
            transient_status: POLICY_STATUS_CREATING.to_string(),
            settled_status: POLICY_STATUS_ACTIVE.to_string(),
            settles_at: now + POLICY_SETTLE_DELAY,
            removal_due_at: None,
        }
    }

    /// Whether a deletion has been accepted for this policy: it reports
    /// `DELETING` and the clock owes its removal.
    pub fn is_deleting(&self) -> bool {
        self.removal_due_at.is_some()
    }

    /// Accept a deletion at `now`: the policy reports `DELETING` from this
    /// instant on and the clock owes its removal one settle span later.
    ///
    /// Idempotent, as `DeletePolicy` is (`@idempotent`): a repeat while the
    /// deletion is still under way leaves the record and the instant it is owed
    /// alone rather than re-arming the clock.
    pub fn accept_deletion(&mut self, now: SystemTime) {
        if self.is_deleting() {
            return;
        }
        self.transient_status = POLICY_STATUS_DELETING.to_string();
        self.settled_status = POLICY_STATUS_DELETING.to_string();
        self.settles_at = now;
        self.removal_due_at = Some(now + POLICY_SETTLE_DELAY);
        self.updated_at = now;
    }

    /// The status this policy reports at `now`, on the same clock-owed rule the
    /// engine that holds it follows.
    pub fn status_at(&self, now: SystemTime) -> &str {
        if now < self.settles_at {
            &self.transient_status
        } else {
            &self.settled_status
        }
    }

    /// The reasons this policy's status at `now` carries, on the same rule the
    /// engine that holds it follows ([`PolicyEngineRecord::status_reasons_at`]).
    pub fn status_reasons_at(&self, now: SystemTime) -> Vec<String> {
        status_reasons_for(self.status_at(now))
    }

    /// Apply an accepted modification at `now`: the policy reports `UPDATING`
    /// until the clock owes it `ACTIVE` one settle span later, as the create's
    /// own transition is owed.
    ///
    /// Each member follows the PATCH rule the model states for it. `description`
    /// is the request's `UpdatedDescription` wrapper, applied as
    /// [`UpdatedDescription::patched`] applies one: a value sent for it replaces
    /// the description, and a wrapper carrying no value leaves the description the
    /// policy already held. `definition` "replaces the existing policy
    /// definition with new logic while maintaining the policy's identity", and
    /// `enforcement_mode` is taken from the request when it carries one — "If you
    /// omit this field, the policy's existing enforcement mode is unchanged"
    /// (`smithy_query doc shape=UpdatePolicy member=definition,enforcementMode`).
    /// Every other member — the policy's name, its id, its ARN, the engine that
    /// holds it and its creation instant — is not modifiable by this operation
    /// and is left as the create stored it.
    pub fn accept_update(
        &mut self,
        description: Option<&UpdatedDescription>,
        definition: Option<PolicyDefinition>,
        enforcement_mode: Option<&str>,
        now: SystemTime,
    ) {
        if let Some(wrapper) = description {
            self.description = wrapper.patched(self.description.take());
        }
        if let Some(definition) = definition {
            self.definition = definition;
        }
        if let Some(enforcement_mode) = enforcement_mode {
            self.enforcement_mode = enforcement_mode.to_string();
        }
        self.transient_status = POLICY_STATUS_UPDATING.to_string();
        self.settled_status = POLICY_STATUS_ACTIVE.to_string();
        self.settles_at = now + POLICY_SETTLE_DELAY;
        self.updated_at = now;
    }

    /// This policy as `CreatePolicy`'s response envelope.
    ///
    /// `CreatePolicyResponse` and `GetPolicyResponse` declare the SAME members,
    /// so both envelopes are rendered from the one stored record here rather
    /// than in either handler: a member the create reports and the read does not
    /// would be a difference no stored state justifies.
    pub fn create_output(&self, now: SystemTime) -> CreatePolicyOutput {
        CreatePolicyOutput {
            policy_id: self.policy_id.clone(),
            name: self.name.clone(),
            policy_engine_id: self.policy_engine_id.clone(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            policy_arn: self.policy_arn.clone(),
            status: self.status_at(now).to_string(),
            enforcement_mode: self.enforcement_mode.clone(),
            definition: self.definition.clone(),
            description: self.description.clone(),
            // What the policy is doing: the change the caller asked for while
            // one is under way, and nothing otherwise — nothing failed, so the
            // status carries no reason of its own.
            status_reasons: self.status_reasons_at(now),
        }
    }

    /// This policy as `DeletePolicy`'s response envelope — `DeletePolicyResponse`
    /// declares the same members as `CreatePolicyResponse`, so it too is
    /// rendered from the one stored record: what the deletion reports about the
    /// policy is the policy, with the status the accepted deletion left on it.
    pub fn delete_output(&self, now: SystemTime) -> DeletePolicyOutput {
        let created = self.create_output(now);
        DeletePolicyOutput {
            policy_id: created.policy_id,
            name: created.name,
            policy_engine_id: created.policy_engine_id,
            created_at: created.created_at,
            updated_at: created.updated_at,
            policy_arn: created.policy_arn,
            status: created.status,
            enforcement_mode: created.enforcement_mode,
            definition: created.definition,
            description: created.description,
            status_reasons: created.status_reasons,
        }
    }

    /// This policy as `UpdatePolicy`'s response envelope — `UpdatePolicyResponse`
    /// declares the same members as `CreatePolicyResponse`, so it too is rendered
    /// from the one stored record: what the update reports about the policy is the
    /// policy, with the definition, the modes, the status and the timestamps the
    /// accepted change left on it.
    pub fn update_output(&self, now: SystemTime) -> UpdatePolicyOutput {
        let created = self.create_output(now);
        UpdatePolicyOutput {
            policy_id: created.policy_id,
            name: created.name,
            policy_engine_id: created.policy_engine_id,
            created_at: created.created_at,
            updated_at: created.updated_at,
            policy_arn: created.policy_arn,
            status: created.status,
            enforcement_mode: created.enforcement_mode,
            definition: created.definition,
            description: created.description,
            status_reasons: created.status_reasons,
        }
    }

    /// This policy as the `Policy` a listing of its engine's policies reports —
    /// "an array of policy objects that match the specified criteria", each
    /// carrying "the policy metadata, status, and key identifiers"
    /// (`smithy_query doc shape=ListPoliciesResponse member=policies`).
    ///
    /// `Policy` declares the same members `CreatePolicyResponse` does
    /// (`smithy_query shape=Policy`), so a listing's entries are rendered from
    /// the one stored record here as well: an entry that reported a member
    /// differently from the read of the same policy would be a difference no
    /// stored state justifies.
    pub fn list_entry(&self, now: SystemTime) -> Policy {
        let created = self.create_output(now);
        Policy {
            policy_id: created.policy_id,
            name: created.name,
            policy_engine_id: created.policy_engine_id,
            created_at: created.created_at,
            updated_at: created.updated_at,
            policy_arn: created.policy_arn,
            status: created.status,
            enforcement_mode: created.enforcement_mode,
            definition: created.definition,
            description: created.description,
            status_reasons: created.status_reasons,
        }
    }

    /// This policy as `GetPolicySummary`'s response envelope: the METADATA-ONLY
    /// projection of the very record the full read reports.
    ///
    /// `GetPolicySummaryResponse` declares the identifiers, the name, the status,
    /// the enforcement mode and the two instants, and no `definition`,
    /// `description` or `statusReasons` — the summary "returns resource
    /// identifiers, status, and timestamps, but does not include the policy
    /// definition, description, or status reasons" (`smithy_query doc
    /// shape=GetPolicySummary`). So it is rendered off the same stored record
    /// [`Self::create_output`] renders, with the three excluded members dropped:
    /// a member the summary reported differently from the read of the same
    /// policy would be a difference no stored state justifies.
    pub fn summary_output(&self, now: SystemTime) -> GetPolicySummaryOutput {
        let created = self.create_output(now);
        GetPolicySummaryOutput {
            policy_id: created.policy_id,
            name: created.name,
            policy_engine_id: created.policy_engine_id,
            created_at: created.created_at,
            updated_at: created.updated_at,
            policy_arn: created.policy_arn,
            status: created.status,
            enforcement_mode: created.enforcement_mode,
        }
    }

    /// This policy as the `PolicySummary` a summary listing of its engine's
    /// policies reports — "an array of policy summary objects … Each summary
    /// contains resource identifiers, status, and timestamps without
    /// customer-encrypted content" (`smithy_query doc
    /// shape=ListPolicySummariesResponse member=policies`).
    ///
    /// `PolicySummary` declares the same members `GetPolicySummaryResponse` does
    /// (`smithy_query shape=PolicySummary`), so a summary listing's rows are
    /// rendered from the one stored record through [`Self::summary_output`]: a
    /// row that reported a member differently from the summary read of the same
    /// policy would be a difference no stored state justifies.
    pub fn summary_entry(&self, now: SystemTime) -> PolicySummary {
        let summary = self.summary_output(now);
        PolicySummary {
            policy_id: summary.policy_id,
            name: summary.name,
            policy_engine_id: summary.policy_engine_id,
            created_at: summary.created_at,
            updated_at: summary.updated_at,
            policy_arn: summary.policy_arn,
            status: summary.status,
            enforcement_mode: summary.enforcement_mode,
        }
    }

    /// This policy as `GetPolicy`'s response envelope — the same members
    /// [`Self::create_output`] renders, read off the same record.
    pub fn get_output(&self, now: SystemTime) -> GetPolicyOutput {
        let created = self.create_output(now);
        GetPolicyOutput {
            policy_id: created.policy_id,
            name: created.name,
            policy_engine_id: created.policy_engine_id,
            created_at: created.created_at,
            updated_at: created.updated_at,
            policy_arn: created.policy_arn,
            status: created.status,
            enforcement_mode: created.enforcement_mode,
            definition: created.definition,
            description: created.description,
            status_reasons: created.status_reasons,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{CedarPolicy, PolicyStatement};

    /// A Cedar definition carrying `statement`.
    fn cedar(statement: &str) -> PolicyDefinition {
        PolicyDefinition::Cedar(CedarPolicy {
            statement: statement.to_string(),
        })
    }

    /// RULE: a policy definition is refused when the statement it carries is not a policy the
    /// Cedar language can read at all, and when a statement it CAN read leaves the resource
    /// position unconstrained; every other statement is accepted.
    ///
    /// The rows differ along what the rule generalises over: how the text fails to parse
    /// (a scope left open, a keyword the language does not have, an empty tail), how the
    /// resource position is constrained (by type, by entity, `in`, or not at all), how many
    /// statements the text carries, and which member of the union the definition is.
    #[test]
    fn a_definition_is_refused_when_its_statement_cannot_be_read_or_decides_about_everything() {
        let parse_head = "When parsing the policy statement, the following errors occurred:";
        let wildcard = policy_wildcard_resource(POLICY_RESOURCE_ENTITY_TYPE).message;
        let rows: Vec<(&str, PolicyDefinition, Option<&str>)> = vec![
            (
                "a scope left open",
                cedar("permit(principal, action, resource is AgentCore::Gateway"),
                Some(parse_head),
            ),
            (
                "a keyword the language does not have",
                cedar("allow(principal, action, resource is AgentCore::Gateway);"),
                Some(parse_head),
            ),
            (
                "a second statement that cannot be read",
                cedar(
                    "permit(principal, action, resource is AgentCore::Gateway);\npermit(principal",
                ),
                Some(parse_head),
            ),
            (
                "a resource position left as the bare variable",
                cedar("permit(principal, action, resource);"),
                Some(wildcard.as_str()),
            ),
            (
                "a resource constrained to the type",
                cedar("permit(principal, action, resource is AgentCore::Gateway);"),
                None,
            ),
            (
                "a resource named outright",
                cedar(
                    "permit(principal, action, resource == AgentCore::Gateway::\"gw-0123456789\");",
                ),
                None,
            ),
            (
                "two statements, both constrained",
                cedar(
                    "permit(principal, action, resource is AgentCore::Gateway);\nforbid(principal, action, resource in AgentCore::Gateway::\"gw-0123456789\");",
                ),
                None,
            ),
            (
                "a statement of the other language",
                PolicyDefinition::Policy(PolicyStatement {
                    statement: "permit(principal".to_string(),
                }),
                None,
            ),
        ];
        for (case, definition, expected) in rows {
            let refusal = policy_definition_defect(&definition);
            match expected {
                None => assert!(
                    refusal.is_none(),
                    "case {case:?}: expected the definition to be accepted, got {refusal:?}"
                ),
                Some(expected) => {
                    let refusal = refusal
                        .unwrap_or_else(|| panic!("case {case:?}: expected the definition to be refused"));
                    assert!(
                        refusal.message.starts_with(expected),
                        "case {case:?}: expected a message opening {expected:?}, got {:?}",
                        refusal.message
                    );
                    assert_eq!(
                        refusal.reason,
                        VALIDATION_REASON_FIELD_VALIDATION_FAILED,
                        "case {case:?}: a refused definition is a member that failed validation"
                    );
                }
            }
        }
    }

    /// RULE: the sentence a statement the language cannot read is refused with is the fixed
    /// head followed by one line per error the parser reported, each opening with `* ` — and
    /// a statement whose scope is left open reports the parser's own account of a text that
    /// ends too early.
    #[test]
    fn an_unreadable_statement_reports_what_the_parser_found() {
        let refused = policy_definition_defect(&cedar(
            "permit(principal, action, resource is AgentCore::Gateway",
        ))
        .expect("an unclosed scope is refused");
        assert_eq!(
            refused.message,
            "When parsing the policy statement, the following errors occurred:\n* unexpected end \
             of input",
            "expected the parse refusal AWS words, got {:?}",
            refused.message
        );
        assert!(
            refused.field_list.is_none(),
            "no modelled constraint was broken, so nothing is reported per field, got {:?}",
            refused.field_list
        );
    }
}
