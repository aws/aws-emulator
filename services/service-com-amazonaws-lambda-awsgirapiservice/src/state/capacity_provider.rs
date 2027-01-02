// SPDX-License-Identifier: CC0-1.0

//! How a capacity provider is ADDRESSED: the ARN this service mints for one, the ARN
//! resource type that ARN carries, the reading of a client-sent `CapacityProviderName` in
//! either documented form, and the refusals a value that names no provider — or an operator
//! role this service cannot manage its compute with, or may not be handed at all — is
//! answered with.
//!
//! It lives in its own module rather than in the already long [`crate::state`], which
//! re-exports every item here, so a handler still names them as `crate::state::…` and the
//! module split is invisible to it. The record itself, its clock-owed `Pending` ->
//! `Active` transition and the store that holds it stay in [`crate::state`] beside the
//! function slice, because the tagging surface and `materialize_all` reach them there.
//!
//! Minting and reading sit together ON PURPOSE: [`capacity_provider_arn`] writes the ARN
//! and [`parse_capacity_provider_name`] reads one back, both over
//! [`CAPACITY_PROVIDER_RESOURCE_TYPE`], so the two cannot drift.
//!
//! Nothing here can panic: the value a caller sends is UNTRUSTED text, and it is only ever
//! split on `:` and compared — nothing indexes, slices or does arithmetic on it.

use super::ARN_NAMESPACE;

/// The `CapacityProviderState` a provider whose compute could not be stood up reports, from the
/// model's `CapacityProviderState` enum (`Pending | Active | Failed | Deleting`).
///
/// `CreateCapacityProvider` answers it for a placement Amazon EC2 CONFIRMED whose launch still
/// produced no machine ([`instances::launch_managed_instances`]): such a provider holds no
/// compute and nothing retries the launch, so it reports the state the model gives one rather
/// than advancing to `Active` and leaving a client waiting for capacity that is not there. It
/// lives here rather than beside the other three states in [`crate::state`] because only this
/// module's launch path produces it, and [`super::CapacityProviderRecord::materialize`] leaves
/// every state but `Pending` where it is.
pub const CAPACITY_PROVIDER_STATE_FAILED: &str = "Failed";

/// The Amazon EC2 COMPUTE a provider manages — the managed instance it launches in its own VPC
/// configuration, the volumes and interfaces that launch creates with it, and the tags it
/// propagates onto all three.
///
/// A child of this module rather than a sibling of it: the launch is driven entirely off the
/// configuration the records here address and carry, and it writes into the service that OWNS
/// instances rather than into this store.
pub mod instances;

/// Whether the NETWORK a provider is created with — the subnets its compute is launched in and
/// the groups that compute comes up behind — is one Amazon EC2 can resolve at all, asked of
/// that service before anything is persisted.
///
/// A child of this module for the reason [`instances`] is: the question is about the
/// configuration the records here carry, and the answer comes from the service that owns the
/// resources rather than from this store.
pub mod subnets;

/// The ARN vendor field an IAM role ARN carries, as the modelled pattern of the operator
/// role member writes it
/// (`smithy_query(query="shape",shape="CapacityProviderPermissionsConfig")`:
/// `^arn:(aws[a-zA-Z-]*)?:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`) — the field the
/// cross-account reading below parses the operator role over.
const IAM_ARN_NAMESPACE: &str = "iam";

/// The ARN resource type of a capacity provider, as the model's `CapacityProviderArn`
/// pattern writes it (`…:lambda:<region>:<account>:capacity-provider:<name>`) — stated
/// once, for the ARN this module mints and the ARN it reads back.
pub const CAPACITY_PROVIDER_RESOURCE_TYPE: &str = "capacity-provider";

/// The ARN of a capacity provider:
/// `arn:aws:lambda:<region>:<account>:capacity-provider:<name>`, as the model's
/// `CapacityProviderArn` pattern requires.
#[must_use]
pub fn capacity_provider_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{CAPACITY_PROVIDER_RESOURCE_TYPE}:{name}"),
    )
}

/// The bare provider name a `CapacityProviderName` names.
///
/// The model's `CapacityProviderName` pattern admits two forms — a capacity-provider ARN
/// and a bare name — and both name the same record, so an ARN resolves here to the name
/// it carries. `None` when the value is an `arn:`-prefixed string that is not a
/// capacity-provider ARN of this service, which names no provider at all.
///
/// The value is UNTRUSTED request text, so the ARN form goes through the ONE shared parser
/// (`service_common::arn`, whose `parse` walks the six fields with `splitn(6, ':')` and `?`
/// on each `next()`) rather than a second ad-hoc reader, and the bare form is taken as it
/// stands: nothing here indexes, slices or does arithmetic on the value, so no input can
/// make it panic.
#[must_use]
pub fn parse_capacity_provider_name(value: &str) -> Option<String> {
    if !value.starts_with("arn:") {
        return (!value.is_empty()).then(|| value.to_string());
    }
    // arn:<partition>:lambda:<region>:<account>:capacity-provider:<name>. The resource
    // type is required, so an ARN of another Lambda resource is not read as a provider
    // named after its resource type, and an ARN of another vendor names no provider here.
    ::service_common::arn::parse_of(value, ARN_NAMESPACE)?;
    ::service_common::arn::resource_id_of_type(value, CAPACITY_PROVIDER_RESOURCE_TYPE)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

/// The capacity provider a `CapacityProviderConfig` names.
///
/// `CapacityProviderConfig` carries exactly one
/// `LambdaManagedInstancesCapacityProviderConfig`, whose required `CapacityProviderArn` is
/// the reference, so this is the one place that reads it — out of a request's member here,
/// and out of a stored configuration through [`super::configured_capacity_provider`].
#[must_use]
pub fn capacity_provider_reference(config: &super::CapacityProviderConfig) -> &str {
    config
        .lambda_managed_instances_capacity_provider_config
        .capacity_provider_arn
        .as_str()
}

/// Why a request that configures a function to run on `capacity_provider_config` cannot be
/// served: the provider it names is not one this account holds. `None` when it names one, and
/// for a request that configures no provider at all.
///
/// A `CapacityProviderArn` is a REFERENCE to a resource of this account — the model marks the
/// member as one (`CapacityProviderArn`'s `arnReference` names
/// `AWS::Lambda::CapacityProvider`) — so a function that names it runs on that provider's
/// compute. A reference the account holds nothing under describes a placement that could
/// never be made, so the write is refused with the provider's own not-found sentence
/// ([`capacity_provider_not_found_message`], stating the reference the REQUEST carried) and
/// nothing is stored. It is the one reading both write paths that accept the member — the
/// create and the configuration update — share.
///
/// The provider is the one this account holds under the ARN the request named: the ARN this
/// service minted for it ([`capacity_provider_arn`]) is compared with the reference, so a
/// reference naming the right provider name in another Region, another account or another
/// partition names no provider of this one.
#[must_use]
pub fn absent_capacity_provider_refusal(
    store: &super::ComAmazonawsLambdaAwsgirapiserviceState,
    capacity_provider_config: Option<&super::CapacityProviderConfig>,
) -> Option<String> {
    let reference = capacity_provider_reference(capacity_provider_config?);
    let held = parse_capacity_provider_name(reference)
        .and_then(|name| store.capacity_providers.get(&name))
        .is_some_and(|record| record.arn == reference);
    (!held).then(|| capacity_provider_not_found_message(reference))
}

/// The ARN an operation addressed at the provider `capacity_provider_name` names, which is
/// the resource IAM's decision about that call is made on
/// ([`crate::state::authorize_caller`]).
///
/// Built from the REQUEST alone — no store is read — and spelled exactly as the ARN this
/// module mints for a provider of that name in the Region the caller signed for, so a policy
/// written about one provider covers exactly the calls that address it, whichever documented
/// `CapacityProviderName` form the request used. A CREATE is judged on the ARN of the
/// provider it is about to create, which is the resource such a call names.
///
/// [`crate::state::invoke_authorization::ANY_RESOURCE`] for a value that names no provider at
/// all: there is no ARN of this account to decide on, and IAM writes the resource of such a
/// request that way. The decision is taken ahead of the service's own reading of the value, so
/// the refusal of a caller no policy allows does not depend on the value being well formed.
#[must_use]
pub fn judged_resource(region: &str, capacity_provider_name: &str) -> String {
    match parse_capacity_provider_name(capacity_provider_name) {
        Some(name) => capacity_provider_arn(region, &name),
        None => super::invoke_authorization::ANY_RESOURCE.to_string(),
    }
}

/// The message a `CapacityProviderName` that names no provider is refused with: a
/// validation message built from the request, naming the member and the constraint it
/// failed.
#[must_use]
pub fn capacity_provider_name_message(value: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at 'capacityProviderName' failed to \
         satisfy constraint: Member must satisfy one of the documented name formats (name \
         or capacity provider ARN)"
    )
}

/// The sentence a capacity-provider operation refuses a well-formed `CapacityProviderName`
/// that names no provider with, where that sentence's variable part is the value the REQUEST
/// named — either documented `CapacityProviderName` form, echoed exactly as the caller
/// supplied it.
///
/// WHICH form the variable part takes is RECORDED PER OPERATION, because AWS states it per
/// operation and no model records it: the two sentences are otherwise identical, and both
/// are the same two fixed clauses.
///
/// * `DeleteCapacityProvider` and `ListFunctionVersionsByCapacityProvider` echo the
///   identifier, which is this function (corpus `simparity-wire-aws-v1`, fixture
///   `lambda-capacity-provider-negative-paths` steps `task#4` and `task#5`: a request
///   naming a bare provider name is answered with that bare name);
/// * `GetCapacityProvider` and `UpdateCapacityProvider` state the capacity-provider ARN the
///   identifier names in the Region the caller signed for, which is what
///   [`super::resolve_capacity_provider`] builds for every caller of it (same corpus,
///   fixture `lambda-capacity-provider-lifecycle` steps `task#3` and `task#4`: a request
///   naming a bare provider name is answered with the full ARN).
///
/// Nothing in either form is read out of the store: the provider the request named does not
/// exist, so there is no record to report anything from.
#[must_use]
pub fn capacity_provider_not_found_message(capacity_provider_name: &str) -> String {
    format!(
        "Capacity provider not found: {capacity_provider_name}. Check that the ARN is \
         correct and the capacity provider exists in this Region."
    )
}

/// The sentence a create is refused with when this account already holds a capacity
/// provider under the name the request carried.
///
/// Two fixed sentences — the conflict, and the rule that makes it one — whose only variable
/// part is the ARN of the provider that already exists, which is the one
/// [`capacity_provider_arn`] mints for that name in the Region the caller signed for.
/// Nothing of the request is echoed: the name travels in the ARN the store holds for the
/// existing provider.
#[must_use]
pub fn capacity_provider_already_exists_message(capacity_provider_arn: &str) -> String {
    format!(
        "A capacity provider with ARN {capacity_provider_arn} already exists. Capacity \
         provider names must be unique within your account."
    )
}

/// The refusal an invocation of a function that runs on a CAPACITY PROVIDER owes when it
/// resolves to the unpublished version, and `None` for every invocation such a function can
/// serve.
///
/// A Lambda Managed Instances function — one whose resolved configuration names a capacity
/// provider — runs on that provider's compute, and what the provider runs is a PUBLISHED
/// version registered with it: the unpublished configuration of such a function is reported
/// `ActiveNonInvocable` ([`super::FunctionRecord::reported_state`]), so an invocation that
/// resolves to it is refused rather than served by a configuration no compute of the provider
/// runs.
///
/// Two conditions reach that point and AWS answers each in its own modelled error, because a
/// caller acts on them differently:
///
/// * the function has NO published version at all, so there is nothing of it to invoke —
///   `NoPublishedVersionException`, the modelled 400 whose own documentation is "the function
///   has no published versions available" ([`NO_PUBLISHED_VERSION_MESSAGE`]);
/// * the function HAS published versions and the invocation resolved to the unpublished one
///   anyway, or the call named it as its qualifier, which is a parameter of the request that
///   cannot be served — `InvalidParameterValueException` ([`LATEST_QUALIFIER_MESSAGE`], which
///   names the qualifier that cannot be served rather than one the caller may not have
///   carried).
///
/// `named_qualifier` is the qualifier the CALL named, which is what tells the two apart: a
/// call that named the unpublished version asked for a version that cannot be invoked, while
/// one that named no qualifier at all asked for the function and found it has no version to
/// invoke.
///
/// `executed_version` is the version the invocation RESOLVED (an alias resolves to the
/// version it routes to), so a call addressed through an alias of a published version is
/// served.
#[must_use]
pub fn capacity_provider_invocation_refusal(
    record: &super::FunctionRecord,
    executed_version: &str,
    named_qualifier: Option<&str>,
) -> Option<CapacityProviderInvocationRefusal> {
    if executed_version != super::VERSION_LATEST {
        return None;
    }
    let config = record
        .config_of(executed_version)
        .unwrap_or(&record.config);
    super::configured_capacity_provider(config)?;
    if named_qualifier == Some(super::VERSION_LATEST) || !record.versions.is_empty() {
        return Some(CapacityProviderInvocationRefusal::UnpublishedVersion(
            LATEST_QUALIFIER_MESSAGE.to_string(),
        ));
    }
    Some(CapacityProviderInvocationRefusal::NoPublishedVersion(
        NO_PUBLISHED_VERSION_MESSAGE.to_string(),
    ))
}

/// Which refusal [`capacity_provider_invocation_refusal`] owes, one variant per modelled
/// error AWS answers it with; each carries the sentence that error states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapacityProviderInvocationRefusal {
    /// The function has no published version to invoke: the modelled
    /// `NoPublishedVersionException` (400).
    NoPublishedVersion(String),
    /// The invocation resolved to the unpublished version of a function that has published
    /// ones: the modelled `InvalidParameterValueException` (400).
    UnpublishedVersion(String),
}

/// The sentence `NoPublishedVersionException` states for such a function: that there is no
/// published version to invoke, and the two ways a caller reaches one — publishing a version
/// to the published-version qualifier, or naming a published version itself.
///
/// Fixed text, interpolating nothing: the request already names the function, and the two
/// remedies are properties of the capacity-provider configuration rather than of this call.
pub const NO_PUBLISHED_VERSION_MESSAGE: &str = "The function can't be invoked because no \
     published version exists. For functions with capacity provider configuration, either \
     publish a version to $LATEST.PUBLISHED, or specify a published version qualifier.";

/// The sentence a call that resolved to the UNPUBLISHED version of such a function is
/// refused with.
///
/// Fixed text, naming the qualifier that cannot be served ([`super::VERSION_LATEST`] is the
/// label the model gives the unpublished configuration, whether or not the call spelled it as
/// its qualifier) and the two qualifiers that can: a published version, or the
/// published-version qualifier of the provider.
pub const LATEST_QUALIFIER_MESSAGE: &str = "Functions configured with capacity provider \
     configuration can't be invoked with $LATEST qualifier. To invoke this function, specify \
     a published version qualifier or $LATEST.PUBLISHED.";

/// The refusal a request whose `PropagateTags$ExplicitTags` map carries a key outside the
/// modelled tag-key shape gets, or `None` when the request states no such map or every key of
/// it is inside the shape.
///
/// `ExplicitTags` is "a list of tags to apply to managed resources when `Mode` is set to
/// `Explicit`" and targets the same `Tags` map as the top-level tags member
/// (`smithy_query(query="shape", shape="PropagateTags")`), so its keys carry `TagKey`'s own
/// `@length` and `@pattern`; and like every other map key, they are left unchecked by the
/// request walk ahead of a handler ([`super::tag_map_key_shape_refusal`] states why). Both
/// operations that accept the member — the create and the update — ask this, so a key AWS
/// would never store is refused on either and the refusal is worded once.
///
/// The judgement is the SHAPE of the request only. Which tag keys a caller may *store* on a
/// resource ([`super::tag_keys_are_storable_from`]) is a different rule about a different map:
/// these tags are applied to the compute resources the provider launches rather than stored
/// as the provider's own tags.
#[must_use]
pub fn propagated_tag_key_refusal(propagate_tags: Option<&super::PropagateTags>) -> Option<String> {
    let explicit = propagate_tags?.explicit_tags.as_ref()?;
    super::tag_map_key_shape_refusal(
        super::PROPAGATED_TAGS_MEMBER,
        explicit
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str())),
    )
}

/// The `PropagateTagsMode` that propagates the tags the request states, as the model spells
/// it (`smithy_query(query="shape", shape="PropagateTagsMode")`: `Explicit` propagates "the
/// tags specified in `ExplicitTags`", `None` disables propagation).
pub const PROPAGATE_TAGS_MODE_EXPLICIT: &str = "Explicit";

/// The refusal a request whose tag propagation names the EXPLICIT mode without the tags that
/// mode propagates gets, or `None` for every propagation configuration that states what it
/// propagates — and for one that states no mode at all.
///
/// `PropagateTags$Mode` is "the tag propagation mode. Set to `Explicit` to propagate the tags
/// specified in `ExplicitTags` to managed resources", and `ExplicitTags` is "a list of tags to
/// apply to managed resources when `Mode` is set to `Explicit`"
/// (`smithy_query(query="shape", shape="PropagateTags")`), so the two members are one setting:
/// the mode says the provider propagates the tags the request names, and the map is where it
/// names them. A request that asks for that mode and names no tags — the member left out, or a
/// map carrying no entry — asks for a propagation of nothing, which is a provider AWS does not
/// create: it is refused on the request, before anything is stored, so the caller learns its
/// request was incomplete instead of holding a provider that propagates nothing.
///
/// It is answered with the modelled `InvalidParameterValueException` (400) — "one of the
/// parameters in the request is not valid", which is what an incomplete pair of parameters is —
/// in the sentence AWS words it with: wholly fixed text that states the member that is empty,
/// the mode that needs it (spelled as the enum's own value is spelled in it) and what the
/// caller has to do about it ([`EXPLICIT_TAGS_REQUIRED_MESSAGE`]). It carries nothing of the
/// request, because what is wrong is only that the map holds no tag.
#[must_use]
pub fn propagate_tags_without_explicit_tags_refusal(
    propagate_tags: Option<&super::PropagateTags>,
) -> Option<&'static str> {
    let propagate_tags = propagate_tags?;
    if propagate_tags.mode.as_deref() != Some(PROPAGATE_TAGS_MODE_EXPLICIT) {
        return None;
    }
    let names_tags = propagate_tags
        .explicit_tags
        .as_ref()
        .is_some_and(|tags| !tags.is_empty());
    (!names_tags).then_some(EXPLICIT_TAGS_REQUIRED_MESSAGE)
}

/// How Lambda words the refusal of a tag propagation that asks for the explicit mode and names
/// no tags to propagate.
///
/// Wholly FIXED text — it quotes neither the map nor the mode the request spelled, so a caller
/// compares it exactly — and it names the member that is empty, the mode that needs it (as the
/// sentence itself spells that mode) and the one thing that makes the request complete.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.capacity-provider-explicit-mode-without-explicit-tags-rejected` and
/// `lambda.capacity-provider-explicit-mode-without-tags-rejected`, where
/// `CreateCapacityProvider` with `PropagateTags.Mode` `Explicit` and no `ExplicitTags` is
/// answered `400 InvalidParameterValueException` with `message` exactly this.
pub const EXPLICIT_TAGS_REQUIRED_MESSAGE: &str =
    "The ExplicitTags list can't be null or empty when PropagateTags mode is set to EXPLICIT. \
     Specify at least one tag and try again.";

/// Why a request naming an operator role this service cannot manage compute with is
/// refused.
///
/// Wholly fixed text: it names neither the role the request carried nor which half of the
/// question failed, because a caller that may not use the role is not told whether it
/// exists.
///
/// The two questions it answers are [`operator_role_is_unassumable`] — this service cannot
/// ASSUME the role — and [`operator_role_withholds_vpc_reads`] — it can assume the role but
/// the role's own permissions do not let it read the VPC configuration the provider was handed
/// — which are the two halves of "the operator role is invalid or doesn't have sufficient
/// permissions"; only this sentence is the capacity-provider surface's own.
pub const OPERATOR_ROLE_INVALID_MESSAGE: &str =
    "The operator role is invalid or doesn't have sufficient permissions. Verify the role \
     and permissions and try again.";

/// Whether IAM ANSWERED that `operator_role_arn` is a role this service cannot manage a
/// provider's compute as: this account's IAM holds NO role under the name the ARN carries,
/// or the role it does hold carries a trust policy that does not let this service assume it
/// — the create is then refused with [`OPERATOR_ROLE_INVALID_MESSAGE`] and nothing is
/// stored.
///
/// It is the reading of the ONE shared question (`service_common::iam_role`) that the
/// cross-service suite `core/router/tests/all/lambda_capacity_provider_operator_role.rs`
/// pins over its table of operator roles: the role a provider manages compute as is part of
/// what the client provisions in this account, so "this account's IAM holds no role under
/// that name" IS an answer about the role the request named. A function's EXECUTION role is
/// resolved by the SAME reading of that question
/// ([`super::execution_role_is_unassumable`]), since a role nothing holds is a role neither
/// surface can assume. They differ in the sentence each refusal carries and in the
/// cross-account arm ([`operator_role_is_of_another_account`]). Neither reading restates
/// which role of this account an ARN names, how IAM is asked, or how a trust document is
/// read.
///
/// `false` — do not refuse — for every other case, wherever nothing is KNOWN: a value that
/// names no role of THIS account (another account's IAM is not this emulator's to ask, and
/// such a value is already refused ahead of this question by
/// [`operator_role_is_of_another_account`]), an emulator with no IAM mounted to ask at all,
/// and an answer this emulator could not read. The principal that has to be admitted is the
/// one a function's execution role admits ([`super::EXECUTION_ROLE_PRINCIPAL`]): this
/// service is what assumes both.
///
/// It therefore takes the reading that refuses a role this account's IAM reports ABSENT
/// (`service_common::iam_role::role_is_unassumable`), because THIS operation is recorded
/// refusing an operator role that does not exist. The cross-service suite
/// `core/router/tests/all/lambda_capacity_provider_operator_role.rs` pins this one, so a
/// change that makes that suite fail is the change to fix.
pub async fn operator_role_is_unassumable(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operator_role_arn: &str,
) -> bool {
    ::service_common::iam_role::role_is_unassumable(
        ctx,
        region,
        operator_role_arn,
        super::EXECUTION_ROLE_PRINCIPAL,
    )
    .await
}

/// The ARN vendor field of the compute the operator role manages, which is the service the
/// reads below are actions of.
const EC2_ARN_NAMESPACE: &str = "ec2";

/// The EC2 reads this service makes UNDER the operator role before a provider is created, as
/// `(action, the resources of this account it is made on)`.
///
/// A capacity provider is handed a VPC configuration — "the network settings for compute
/// instances managed by the capacity provider", whose members are the subnets and the security
/// groups those instances are launched with (`smithy_query(query="shape",
/// shape="CapacityProviderVpcConfig")`) — and it reads that configuration AS the operator role,
/// which is "the IAM role that the capacity provider uses to manage compute instances and
/// other Amazon Web Services resources"
/// (`smithy_query(query="doc",shape="CapacityProviderPermissionsConfig",
/// member="CapacityProviderOperatorRoleArn")`). These two reads are that reading: the subnets
/// and the security groups the request named. A role whose permissions allow neither cannot
/// read what the create was handed, which is why the create is refused rather than stored.
///
/// The resource of each is the account's own resources of that type, spelled as the ARN this
/// emulator mints for one (`engine::emulator_arn`), because an EC2 describe is authorized
/// against the resources it would report.
const OPERATOR_ROLE_VPC_READS: &[(&str, &str)] = &[
    ("ec2:DescribeSubnets", "subnet/*"),
    ("ec2:DescribeSecurityGroups", "security-group/*"),
];

/// Whether IAM ANSWERED that the permissions in force on `operator_role_arn` do not let this
/// service READ the VPC configuration a capacity provider is handed — the create is then
/// refused with [`OPERATOR_ROLE_INVALID_MESSAGE`] and nothing is stored.
///
/// Being able to ASSUME the role ([`operator_role_is_unassumable`]) is only half of what makes
/// an operator role usable: the provider manages its compute UNDER that role, so every call it
/// makes for the provider is authorized against the role's own permissions rather than against
/// the caller's. A role that grants none of [`OPERATOR_ROLE_VPC_READS`] cannot read the VPC
/// configuration the request handed it, so the provider could never be stood up — and AWS
/// refuses the create rather than leaving a provider behind that is waiting on a role it
/// cannot operate with.
///
/// It is the ONE reading of what a caller-supplied role may do that this tree shares
/// (`service_common::iam_role::role_withholds_action`, the simulation of the principal's
/// policies put to the service that HOLDS them), so this module states only WHICH calls are
/// proved and on WHICH resources. A decision is read only where IAM made one: a value that
/// names no role of this account, an emulator with no IAM mounted, and an answer this emulator
/// could not read all refuse nothing, exactly as the assume half reads them.
pub async fn operator_role_withholds_vpc_reads(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operator_role_arn: &str,
) -> bool {
    for (action, resource) in OPERATOR_ROLE_VPC_READS {
        let on = ::engine::emulator_arn(EC2_ARN_NAMESPACE, region, resource);
        if ::service_common::iam_role::role_withholds_action(
            ctx,
            region,
            operator_role_arn,
            action,
            &on,
        )
        .await
        {
            return true;
        }
    }
    false
}

/// Why a request that hands this service an operator role of ANOTHER account is refused.
///
/// Wholly fixed text: the denial is about the hand-off itself rather than about any role, so
/// it names neither the role the request carried nor the account that holds it — the same
/// sentence the rest of this tree records AWS refusing a pass of another account's role with.
///
/// The question it answers is [`operator_role_is_of_another_account`]; it is answered with
/// the 403 `AccessDeniedException` channel ([`crate::scaffolded::AccessDeniedException`]),
/// not with the modelled 400 of [`OPERATOR_ROLE_INVALID_MESSAGE`], because the caller is
/// refused on the authorization to pass the role rather than on the role's own fitness.
pub const CROSS_ACCOUNT_PASS_ROLE_MESSAGE: &str = "Cross-account pass role is not allowed.";

/// Whether `operator_role_arn` names an IAM role of an account OTHER than the one whose
/// resources this emulator holds — the create is then refused with
/// [`CROSS_ACCOUNT_PASS_ROLE_MESSAGE`] and nothing is stored.
///
/// Creating a provider HANDS this service the operator role, which is an `iam:PassRole` the
/// caller has to hold, and a pass of a role is granted by the account that HOLDS that role:
/// a principal of this account can pass a role of its own account and no role of another
/// one, whatever that other role trusts. So this is decided on the REQUEST alone — the
/// account field of the ARN against [`::engine::emulator_account_id`] — and asks IAM
/// nothing: the IAM that could answer about another account's role is not this emulator's,
/// which is exactly why the pass cannot be authorized. Being grounded in the request and not
/// in an IAM answer, it stands whether or not an IAM is mounted to ask, unlike
/// [`operator_role_is_unassumable`], and it is asked FIRST, so a role of another account is
/// never the subject of a question about this account's records.
///
/// `false` for a role ARN of THIS account, which the member's modelled pattern admits only
/// with a 12-digit account, and for an EMPTY account field, which names no OTHER account —
/// both are then judged by [`operator_role_is_unassumable`]. Also `false` for a value that
/// is no IAM ARN at all: such a value violates the member's modelled pattern and is refused
/// by the constraint walk ahead of any handler, so nothing here has to invent an answer for
/// it. The ARN's fields come from the crate's ONE shared parse
/// (`service_common::arn::parse_of`), so nothing indexes or slices the untrusted value.
///
/// These answers are AWS's RECORDED behaviour for this operation, and they differ from the
/// reading a function's EXECUTION role takes — which serves a role of another account — on
/// purpose: an execution role is stored for later invocations, while the operator role is
/// handed over by this very call. The cross-service suite
/// `core/router/tests/all/lambda_capacity_provider_operator_role.rs` and this crate's
/// `tests/all/capacity_provider_operator_role.rs` pin both answers, so a fix for another
/// issue must not flip them: if those suites fail in a gate, the change under review is what
/// to fix.
#[must_use]
pub fn operator_role_is_of_another_account(operator_role_arn: &str) -> bool {
    ::service_common::arn::parse_of(operator_role_arn, IAM_ARN_NAMESPACE).is_some_and(|arn| {
        !arn.account.is_empty() && arn.account != ::engine::emulator_account_id()
    })
}
