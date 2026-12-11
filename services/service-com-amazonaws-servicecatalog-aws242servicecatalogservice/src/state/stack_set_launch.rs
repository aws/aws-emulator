// SPDX-License-Identifier: CC0-1.0

//! The STACK SET a launch governed by a `STACKSET` constraint deploys through: its own
//! concern, in its own file, beside the single stack a plain launch stands up.
//!
//! "Products with a `STACKSET` constraint" are not deployed as one stack. The constraint
//! names the accounts and Regions the product is rolled out to and the two roles the
//! rollout runs under, so a launch through a path carrying one deploys a CloudFormation
//! STACK SET with one stack instance per account and Region — which is why such a
//! provisioned product is `CFN_STACKSET` rather than `CFN_STACK`
//! ([`PROVISIONED_PRODUCT_TYPE_CFN_STACKSET`]), why the record of the launch reports the
//! stack set's ARN among its outputs ([`STACK_SET_ARN_OUTPUT`]), and why its stack
//! instances can be listed at all.
//!
//! Like every other deployment this service asks for, the stack set is CloudFormation's
//! resource and not this service's: it is created, read and torn down by CloudFormation
//! over the in-process transport ([`super::in_process_cloudformation`]), and what it holds
//! — its ARN, its instances, their statuses — is read from CloudFormation every time rather
//! than copied here.

use std::collections::BTreeMap;

use crate::ops::types::{ProvisioningPreferences, RecordOutput, StackInstance};

use super::cloudformation::{
    answered_launch, create_launch_stack, delete_launch_stack, error_message,
    in_process_cloudformation, launch_outputs, launch_template, Launch, LaunchFailure,
    LaunchOutcome, TemplateReference, TemplateSource,
};
use super::ComAmazonawsServicecatalogAws242servicecatalogserviceState as CatalogState;

/// The `ProvisionedProductType` of a provisioned product that IS one CloudFormation stack
/// set — what a product launched through a `STACKSET` constraint provisions as.
///
/// `ProvisionedProductDetail$Type` documents the supported values as `CFN_STACK`,
/// `CFN_STACKSET`, `TERRAFORM_OPEN_SOURCE`, `TERRAFORM_CLOUD` and `EXTERNAL`, and
/// `ListStackInstancesForProvisionedProduct` is documented over "the specified
/// `CFN_STACKSET` type provisioned product", so this is the type whose stack instances
/// exist to be listed.
pub const PROVISIONED_PRODUCT_TYPE_CFN_STACKSET: &str = "CFN_STACKSET";

/// The `OutputKey` Service Catalog reports the STACK SET of a stack-set-backed provisioned
/// product under, the way a single-stack launch reports its stack under
/// [`super::STACK_ARN_OUTPUT`]: the launch stood that stack set up, so the stack set is
/// what the request produced.
pub const STACK_SET_ARN_OUTPUT: &str = "CloudformationStackSetARN";

/// The `Description` [`STACK_SET_ARN_OUTPUT`] is reported with — "the description of the
/// output", which for the stack set entry is this service's own fixed text rather than
/// anything a template declares, so every stack-set launch reports the same sentence for
/// it (the model fixes neither the description nor the position of the entry:
/// `smithy_query query="shape" shape="RecordOutput"`).
pub const STACK_SET_ARN_OUTPUT_DESCRIPTION: &str = "The ARN of the launched Cloudformation StackSet";

// The member a versioned constraint parameter document carries its values under, as the
// documented `STACKSET` syntax states them: `{"Version": "String", "Properties":
// {"AccountList": [ "String" ], "RegionList": [ "String" ], "AdminRole": "String",
// "ExecutionRole": "String"}}`.
//
// Stated once for the whole crate, in the module that holds a constraint document to that
// syntax (`super::constraint_parameters`), so the validation of a document and the reading of
// one cannot look under two different members.
use super::constraint_parameters::PROPERTIES_MEMBER;

/// The `STACKSET` parameter naming the accounts the stack set is deployed into.
const ACCOUNT_LIST_MEMBER: &str = "AccountList";

/// The `STACKSET` parameter naming the Regions it is deployed into.
const REGION_LIST_MEMBER: &str = "RegionList";

/// The `STACKSET` parameter naming the administration role the rollout is performed with.
const ADMIN_ROLE_MEMBER: &str = "AdminRole";

/// The `STACKSET` parameter naming the execution role each target assumes.
const EXECUTION_ROLE_MEMBER: &str = "ExecutionRole";

/// What a `STACKSET` constraint on a launch SAYS, as its `Parameters` document states it.
///
/// Each member is `None` for a document that states none: a list is reported as stated
/// where it is stated and defaulted only where the launch needs one
/// ([`Self::target_accounts`], [`Self::target_regions`]), so a read of the constraint and a
/// launch through it agree about what the administrator declared.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StackSetConstraint {
    /// `AccountList`: the accounts "products with a STACKSET constraint" are launched into.
    pub accounts: Option<Vec<String>>,
    /// `RegionList`: the Regions they are launched into.
    pub regions: Option<Vec<String>>,
    /// `AdminRole`: "the ARN of the IAM role to use to create this stack set", which is
    /// what CloudFormation performs the rollout as.
    pub admin_role: Option<String>,
    /// `ExecutionRole`: the NAME of the role each target account's deployment assumes.
    pub execution_role: Option<String>,
}

impl StackSetConstraint {
    /// The accounts this launch deploys a stack instance into: the ones the REQUEST named,
    /// else the ones the constraint names, else the account the catalogue lives in.
    ///
    /// `ProvisioningPreferences$StackSetAccounts` is "one or more Amazon Web Services
    /// accounts where the provisioned product will be available … if no values are
    /// specified, the default value is all accounts from the STACKSET constraint", so a
    /// request that names none deploys to the constraint's whole list. `AccountList` names
    /// each account by id, except for the one list that names the catalogue's own account
    /// with this service's `self` keyword ([`super::ACCESS_LEVEL_FILTER_SELF`]), which
    /// stands for that account's id — the form `StackInstance$Account`
    /// (`@pattern("^[0-9]{12}$")`) reports and the form CloudFormation deploys to.
    pub fn target_accounts(&self, requested: Option<&[String]>) -> Vec<String> {
        let stated = requested
            .filter(|accounts| !accounts.is_empty())
            .map(<[String]>::to_vec)
            .or_else(|| self.accounts.clone())
            .unwrap_or_default();
        let resolved = stated.into_iter().map(|account| {
            if account == super::ACCESS_LEVEL_FILTER_SELF {
                ::emulator_server::emulator_account_id().to_string()
            } else {
                account
            }
        });
        let mut accounts = distinct(resolved);
        if accounts.is_empty() {
            accounts.push(::emulator_server::emulator_account_id().to_string());
        }
        accounts
    }

    /// The Regions this launch deploys a stack instance into: the ones the REQUEST named,
    /// else the ones the constraint names, else the Region the launch itself is performed
    /// in.
    ///
    /// `ProvisioningPreferences$StackSetRegions` defaults the same way its account list
    /// does — "if no values are specified, the default value is all Regions from the
    /// STACKSET constraint" — and a constraint stating no Region leaves the launch's own
    /// Region as the one place the product was asked for.
    pub fn target_regions(&self, requested: Option<&[String]>, launch_region: &str) -> Vec<String> {
        let stated = requested
            .filter(|regions| !regions.is_empty())
            .map(<[String]>::to_vec)
            .or_else(|| self.regions.clone())
            .unwrap_or_default();
        let mut regions = distinct(stated);
        if regions.is_empty() {
            regions.push(launch_region.to_string());
        }
        regions
    }
}

/// `values` with each entry once, in the order it was first stated: one account and Region
/// pair is ONE stack instance, so a repeated entry names the same target rather than a
/// second one.
///
/// The entries seen are kept in a SET, so the cost of deduplicating a list is the length of
/// that list rather than its square: both lists come off the wire, and a caller does not get
/// to choose how much work one request does.
fn distinct(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut stated: Vec<String> = Vec::new();
    for value in values {
        if value.is_empty() {
            continue;
        }
        if seen.insert(value.clone()) {
            stated.push(value);
        }
    }
    stated
}

/// The most stack instances one stack set holds, which is the most a launch through a
/// `STACKSET` constraint deploys: the product of the accounts and the Regions it is rolled
/// out to.
///
/// The ceiling CloudFormation itself refuses a deployment past ("no more than this many
/// stack instances can exist in one StackSet"), stated here so a launch asking for more is
/// refused by Service Catalog BEFORE it resolves, deduplicates or submits any of them —
/// neither list the product is taken over is length-constrained by the model
/// (`smithy_query query="shape" shape="StackSetAccounts"`), so this is what bounds the work
/// one request can ask for.
pub const MAX_STACK_SET_INSTANCES: usize = 2_000;

/// Why the rollout `preferences` asks for is one no stack set could hold, or `None` for one
/// that could.
///
/// "One or more Amazon Web Services accounts where the provisioned product will be
/// available" and "one or more Amazon Web Services Regions" select one stack instance per
/// PAIR, so what is bounded is the product of the two lists — and each list on its own,
/// since a list longer than the ceiling cannot be deployed whatever the other one holds.
///
/// Read off the REQUEST alone, so the refusal is answered before anything is resolved or
/// stored. The sentence names the two members and the bound they broke, the shape this
/// service states a bound a request asked past with.
pub fn oversized_rollout(preferences: Option<&ProvisioningPreferences>) -> Option<String> {
    let preferences = preferences?;
    let accounts = preferences
        .stack_set_accounts
        .as_ref()
        .map_or(0, Vec::len)
        .max(1);
    let regions = preferences
        .stack_set_regions
        .as_ref()
        .map_or(0, Vec::len)
        .max(1);
    (accounts.saturating_mul(regions) > MAX_STACK_SET_INSTANCES).then(|| {
        format!(
            "StackSetAccounts and StackSetRegions select more than the {MAX_STACK_SET_INSTANCES} \
             stack instances a stack set can hold."
        )
    })
}

/// Why the targets `accounts` and `regions` resolve to are a rollout no stack set could
/// hold, or `None` for one that could.
///
/// The same bound as [`oversized_rollout`], over the targets a launch really deploys into
/// once the constraint's own lists have answered for the members the request left out: a
/// `STACKSET` constraint's `Parameters` document is the administrator's, and its two lists
/// select one stack instance per pair exactly as the request's do.
pub fn oversized_targets(accounts: &[String], regions: &[String]) -> Option<String> {
    (accounts.len().saturating_mul(regions.len()) > MAX_STACK_SET_INSTANCES).then(|| {
        format!(
            "The STACKSET constraint selects more than the {MAX_STACK_SET_INSTANCES} stack \
             instances a stack set can hold."
        )
    })
}

/// The constraints stored ON one launch: the ones of the portfolio-product pair the
/// resolved launch path IS, in constraint-id order — the one order every list over that map
/// walks.
///
/// The ONE reading of a launch's constraints, so what `DescribeProvisioningParameters`
/// reports for a launch and what `ProvisionProduct` deploys it as are derived from the same
/// set.
pub fn launch_constraints<'a>(
    state: &'a CatalogState,
    portfolio_id: &str,
    product_id: &str,
) -> Vec<&'a super::Constraint> {
    state
        .constraints
        .values()
        .filter(|constraint| {
            constraint.portfolio_id == portfolio_id && constraint.product_id == product_id
        })
        .collect()
}

/// The `STACKSET` constraint among `constraints`, as its `Parameters` document states it,
/// or `None` where none of them is one — or where its document states nothing this service
/// can act on.
///
/// The ONE reading of a stack-set constraint: `DescribeProvisioningParameters` reports the
/// accounts and Regions it names as the launch's `ProvisioningArtifactPreferences`, and a
/// launch governed by it deploys into them, so what a caller is told and what the launch
/// does cannot disagree.
///
/// The documented syntax states the values under `Properties`; a document that states them
/// at its own root states the same values, so both are read the same way rather than one of
/// them being read as stating nothing. A member that is not of the stated kind — a list
/// that is no list, a role that is no string — states nothing, and a document that states
/// NO member at all is no stack-set declaration this service can act on.
pub fn stack_set_constraint<'a>(
    constraints: impl IntoIterator<Item = &'a super::Constraint>,
) -> Option<StackSetConstraint> {
    let declared: ::serde_json::Value = constraints
        .into_iter()
        .find(|constraint| constraint.constraint_type == super::CONSTRAINT_TYPE_STACKSET)
        .and_then(|constraint| ::serde_json::from_str(&constraint.parameters).ok())?;
    let properties = declared
        .get(PROPERTIES_MEMBER)
        .filter(|properties| properties.is_object())
        .unwrap_or(&declared);
    let constraint = StackSetConstraint {
        accounts: string_list(properties, ACCOUNT_LIST_MEMBER),
        regions: string_list(properties, REGION_LIST_MEMBER),
        admin_role: string_member(properties, ADMIN_ROLE_MEMBER),
        execution_role: string_member(properties, EXECUTION_ROLE_MEMBER),
    };
    (constraint != StackSetConstraint::default()).then_some(constraint)
}

/// One list of strings a constraint's parameter document states under `member`, or `None`
/// where it states none.
fn string_list(properties: &::serde_json::Value, member: &str) -> Option<Vec<String>> {
    let values = properties.get(member)?.as_array()?;
    Some(
        values
            .iter()
            .filter_map(|value| value.as_str().map(str::to_string))
            .collect(),
    )
}

/// One string a constraint's parameter document states under `member`, or `None` where it
/// states none.
fn string_member(properties: &::serde_json::Value, member: &str) -> Option<String> {
    properties
        .get(member)?
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// The stack set one launch stands up, as CloudFormation is asked to create it and to
/// deploy its instances.
#[derive(Debug, Clone)]
pub struct StackSetLaunch {
    /// The stack set the launch stands up, named for the provisioned product it is for
    /// ([`super::provisioned_product_stack_name`]) — the same name the single stack of a
    /// plain launch carries, one deployment of one provisioned product either way.
    pub stack_set_name: String,
    /// Where the product version's template is.
    pub template: TemplateSource,
    /// The value the request gave for each provisioning parameter, `None` for a key it
    /// named with no value.
    pub parameters: BTreeMap<String, Option<String>>,
    /// The launch's tags, which the stack set carries onto every stack instance it
    /// deploys.
    pub tags: BTreeMap<String, String>,
    /// The accounts a stack instance is deployed into ([`StackSetConstraint::target_accounts`]).
    pub accounts: Vec<String>,
    /// The Regions a stack instance is deployed into ([`StackSetConstraint::target_regions`]).
    pub regions: Vec<String>,
    /// The constraint's `AdminRole`, which CloudFormation performs the rollout as.
    pub admin_role: Option<String>,
    /// The constraint's `ExecutionRole`, which each target's deployment assumes.
    pub execution_role: Option<String>,
    /// How the rollout is performed, as the request's `ProvisioningPreferences` asked for
    /// it ([`rollout_preferences`]).
    pub rollout: Option<::aws_sdk_cloudformation::types::StackSetOperationPreferences>,
    /// The ARN of the provisioned product this launch is for: the resource Service Catalog
    /// deploys ON BEHALF OF ([`super::ServicePrincipalCall`]).
    pub provisioned_product_arn: String,
}

/// How CloudFormation performs the rollout of one launch's stack instances, as the
/// request's `ProvisioningPreferences` asked for it.
///
/// Each member Service Catalog documents "applicable only to a CFN_STACKSET provisioned
/// product type" is the CloudFormation operation preference of the same meaning: the
/// failure tolerance — "the number of accounts, per Region, for which this operation can
/// fail before Service Catalog stops the operation in that Region" — and the concurrency
/// — "the maximum number of accounts in which to perform this operation at one time". A
/// request that states none asks for no preference, so the rollout is performed as
/// CloudFormation performs one nothing was stated for.
pub fn rollout_preferences(
    preferences: Option<&ProvisioningPreferences>,
) -> Option<::aws_sdk_cloudformation::types::StackSetOperationPreferences> {
    let preferences = preferences?;
    let stated = preferences.stack_set_failure_tolerance_count.is_some()
        || preferences
            .stack_set_failure_tolerance_percentage
            .is_some()
        || preferences.stack_set_max_concurrency_count.is_some()
        || preferences.stack_set_max_concurrency_percentage.is_some();
    stated.then(|| {
        ::aws_sdk_cloudformation::types::StackSetOperationPreferences::builder()
            .set_failure_tolerance_count(preferences.stack_set_failure_tolerance_count)
            .set_failure_tolerance_percentage(preferences.stack_set_failure_tolerance_percentage)
            .set_max_concurrent_count(preferences.stack_set_max_concurrency_count)
            .set_max_concurrent_percentage(preferences.stack_set_max_concurrency_percentage)
            .build()
    })
}

/// Stand `launch`'s stack set up — the stack set itself and one stack instance per account
/// and Region it names — and answer what became of it ([`LaunchOutcome`]), the id
/// CloudFormation minted for the stack set being the handle every later read of it uses.
///
/// The deployment is made as SERVICE CATALOG's own call, on behalf of the provisioned
/// product it is for, for the same reason a single stack's is
/// ([`super::create_launch_stack`]): the tags the launch records its graph under are in
/// AWS's reserved namespace, which is the service's to write and not a caller's, and a
/// deployment this service cannot make as its own principal submits the tags a caller's own
/// may carry instead ([`super::caller_owned_tags`]).
///
/// A rollout CloudFormation refuses settles the launch as a failure, exactly as a refused
/// stack does: the stack set that was created for it stays where CloudFormation put it —
/// the call that created it succeeded — and the launch reports no deployment, so nothing
/// claims a provisioned product the instances were never deployed for.
pub async fn create_launch_stack_set<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    launch: &StackSetLaunch,
) -> LaunchOutcome {
    let as_service =
        super::ServicePrincipalCall::begin(engine, ctx, &launch.provisioned_product_arn);
    let (cloudformation, tags) = match &as_service {
        Some(call) => (
            call.cloudformation(ctx, region),
            std::borrow::Cow::Borrowed(&launch.tags),
        ),
        None => (
            in_process_cloudformation(ctx, region),
            std::borrow::Cow::Owned(super::caller_owned_tags(&launch.tags)),
        ),
    };
    let mut request = cloudformation
        .create_stack_set()
        .stack_set_name(&launch.stack_set_name)
        // Service Catalog submits the product's own template on the administrator's
        // behalf — the catalogue vetted the product, not each launch — so the capabilities
        // a vetted template may declare are acknowledged here rather than asked of the end
        // user, who never sees the template.
        .capabilities(::aws_sdk_cloudformation::types::Capability::CapabilityIam)
        .capabilities(::aws_sdk_cloudformation::types::Capability::CapabilityNamedIam)
        .capabilities(::aws_sdk_cloudformation::types::Capability::CapabilityAutoExpand)
        // The two roles the constraint names: "the ARN of the IAM role to use to create
        // this stack set" and the name of the role each target assumes, which is what the
        // administrator declared the rollout runs under.
        .set_administration_role_arn(launch.admin_role.clone())
        .set_execution_role_name(launch.execution_role.clone());
    for (key, value) in tags.iter() {
        request = request.tags(
            ::aws_sdk_cloudformation::types::Tag::builder()
                .key(key)
                .value(value)
                .build(),
        );
    }
    for (key, value) in &launch.parameters {
        request = request.parameters(
            ::aws_sdk_cloudformation::types::Parameter::builder()
                .parameter_key(key)
                .set_parameter_value(value.clone())
                .build(),
        );
    }
    let request = match launch_template(&cloudformation, &launch.template).await {
        Ok(TemplateReference::Url(url)) => request.template_url(url),
        Ok(TemplateReference::Body(body)) => request.template_body(body),
        // There is nothing to submit, or nothing answered about the template there was:
        // either way no stack set is asked for, and what became of the launch is what
        // resolving its template answered.
        Err(outcome) => return outcome,
    };
    let stack_set_id = match request.send().await {
        Ok(created) => match created.stack_set_id {
            Some(stack_set_id) => stack_set_id,
            None => {
                return LaunchOutcome::Refused(LaunchFailure::unsubmitted(
                    "CloudFormation created no stack set for this launch.".to_string(),
                ))
            }
        },
        Err(error) => return answered_launch(&error),
    };

    // "Creates stack instances for the specified accounts, within the specified Amazon Web
    // Services Regions": the stack set alone deploys nothing, so the launch is the rollout
    // of one instance per account and Region the constraint named — the stacks the
    // provisioned product really consists of.
    let mut rollout = cloudformation
        .create_stack_instances()
        .stack_set_name(&stack_set_id)
        .set_operation_preferences(launch.rollout.clone());
    for account in &launch.accounts {
        rollout = rollout.accounts(account);
    }
    for target_region in &launch.regions {
        rollout = rollout.regions(target_region);
    }
    match rollout.send().await {
        Ok(_) => LaunchOutcome::Deployed(stack_set_id),
        Err(error) => answered_launch(&error),
    }
}

/// What stands BEHIND one provisioned product, as the launch that provisioned it was
/// answered: the handle CloudFormation addresses that deployment by.
///
/// A CloudFormation-backed provisioned product is one stack or one stack set, never both,
/// so every read of what a launch produced — its outputs, the teardown of it — goes through
/// this rather than through one of the two handles alone.
#[derive(Debug, Clone)]
pub enum Deployment {
    /// The id of the stack a single-stack launch stood up.
    Stack(String),
    /// The id of the stack set a stack-set launch stood up.
    StackSet(String),
}

impl Deployment {
    /// The handle CloudFormation addresses this deployment by, which is what a refusal to
    /// read it names.
    pub fn handle(&self) -> &str {
        match self {
            Self::Stack(stack) => stack,
            Self::StackSet(stack_set) => stack_set,
        }
    }
}

/// What a launch stands up for one provisioned product: the single stack of a plain launch,
/// or the stack set of a launch governed by a `STACKSET` constraint.
#[derive(Debug, Clone)]
pub enum LaunchDeployment {
    /// The stack a CloudFormation-backed launch stands up.
    Stack(Launch),
    /// The stack set a launch through a `STACKSET` constraint stands up.
    StackSet(StackSetLaunch),
}

/// Stand `deployment` up and answer what became of it: the ONE place a launch is performed,
/// so a launch of either kind is submitted, settled and logged the same way.
///
/// The future is BOXED, so what a handler awaiting a launch holds is one pointer rather
/// than the whole submission of both kinds of deployment at once: a request's work belongs
/// on the heap rather than in the size of every future the request is walked through.
pub fn create_launch<'a, 'ctx: 'a, Eng: Send + Sync + 'static>(
    engine: &'a Eng,
    ctx: &'a smithy_server_runtime::OperationContext<'ctx>,
    region: &'a str,
    deployment: &'a LaunchDeployment,
) -> ::std::pin::Pin<Box<dyn ::std::future::Future<Output = LaunchOutcome> + Send + 'a>> {
    Box::pin(async move {
        match deployment {
            LaunchDeployment::Stack(launch) => {
                create_launch_stack(engine, ctx, region, launch).await
            }
            LaunchDeployment::StackSet(launch) => {
                create_launch_stack_set(engine, ctx, region, launch).await
            }
        }
    })
}

/// The OUTPUTS of one launch: "the output for the product created as the result of a
/// request".
///
/// What a launch produced is the deployment it stood up, so a single-stack launch reports
/// its stack and the outputs that stack's template declares
/// ([`super::launch_outputs`]), and a stack-set launch reports the stack SET it stood up,
/// as the [`STACK_SET_ARN_OUTPUT`] output described by
/// [`STACK_SET_ARN_OUTPUT_DESCRIPTION`]. Its value is the ARN CloudFormation addresses that
/// stack set by, read from CloudFormation rather than composed here.
///
/// A deployment CloudFormation does not hold — nothing stood one up, or it has been torn
/// down again — has no outputs to report, which is what the error carries.
///
/// Boxed for the reason [`create_launch`] is: a read of either kind of deployment costs the
/// reader one pointer.
pub fn deployment_outputs<'a, 'ctx: 'a>(
    ctx: &'a smithy_server_runtime::OperationContext<'ctx>,
    region: &'a str,
    deployment: &'a Deployment,
) -> ::std::pin::Pin<
    Box<dyn ::std::future::Future<Output = Result<Vec<RecordOutput>, String>> + Send + 'a>,
> {
    Box::pin(async move {
        let stack_set = match deployment {
            Deployment::Stack(stack) => return launch_outputs(ctx, region, stack).await,
            Deployment::StackSet(stack_set) => stack_set,
        };
        let described = in_process_cloudformation(ctx, region)
            .describe_stack_set()
            .stack_set_name(stack_set)
            .send()
            .await
            .map_err(error_message)?;
        let arn = described
            .stack_set
            .and_then(|held| held.stack_set_arn)
            .ok_or_else(|| format!("CloudFormation holds no stack set {stack_set}."))?;
        Ok(vec![RecordOutput {
            output_key: Some(STACK_SET_ARN_OUTPUT.to_string()),
            output_value: Some(arn),
            description: Some(STACK_SET_ARN_OUTPUT_DESCRIPTION.to_string()),
        }])
    })
}

/// The stack INSTANCES of the stack set `stack_set` names, as
/// `ListStackInstancesForProvisionedProduct` reports them: "an CloudFormation stack, in a
/// specific account and Region, that's part of a stack set operation", in the order
/// CloudFormation lists them.
///
/// Every member is read off CloudFormation's own record of the instance — the account, the
/// Region and the status "of the stack instance, in terms of its synchronization with its
/// associated stack set" — so this read and CloudFormation's own cannot disagree about
/// where a stack-set product was deployed. Every page is walked, because the paging this
/// service reports is its own.
///
/// Boxed for the reason [`create_launch`] is.
pub fn stack_set_instances<'a, 'ctx: 'a>(
    ctx: &'a smithy_server_runtime::OperationContext<'ctx>,
    region: &'a str,
    stack_set: &'a str,
) -> ::std::pin::Pin<
    Box<dyn ::std::future::Future<Output = Result<Vec<StackInstance>, String>> + Send + 'a>,
> {
    Box::pin(async move {
        let cloudformation = in_process_cloudformation(ctx, region);
        let mut instances: Vec<StackInstance> = Vec::new();
        let mut next_token: Option<String> = None;
        loop {
            let listed = cloudformation
                .list_stack_instances()
                .stack_set_name(stack_set)
                .set_next_token(next_token)
                .send()
                .await
                .map_err(error_message)?;
            instances.extend(listed.summaries.unwrap_or_default().into_iter().map(|summary| {
                StackInstance {
                    account: summary.account,
                    region: summary.region,
                    stack_instance_status: summary
                        .status
                        .map(|status| status.as_str().to_string()),
                }
            }));
            next_token = listed.next_token.filter(|token| !token.is_empty());
            if next_token.is_none() || instances.len() >= MAX_LISTED_STACK_INSTANCES {
                return Ok(instances);
            }
        }
    })
}

/// The most stack instances one read of a stack set walks.
///
/// This emulator's own bound, not an AWS one: the walk follows the token CloudFormation
/// answers with, so the number of pages is what the service answering decides, and this
/// caps the work one read can do at far more instances than a stack set this emulator
/// deploys can hold.
const MAX_LISTED_STACK_INSTANCES: usize = 10_000;

/// Tear `deployment` down, which is what terminating a provisioned product does to the
/// resources behind it, and answer the reason CloudFormation gave if it could not.
///
/// For a single stack that is the deletion of that stack. For a stack set it is the
/// deletion of its stack INSTANCES — "a stack instance is a reference to an attempted or
/// actual stack in a given account within a given Region", so the instances are the
/// resources the provisioned product consists of — with `RetainStacks` false, the stacks
/// being what the termination removes. The stack set record itself outlives this call:
/// CloudFormation refuses to delete a stack set that still holds instances, and their
/// removal is only complete once the operation this call started has concluded.
///
/// Boxed for the reason [`create_launch`] is.
pub fn delete_launch<'a, 'ctx: 'a>(
    ctx: &'a smithy_server_runtime::OperationContext<'ctx>,
    region: &'a str,
    deployment: &'a Deployment,
) -> ::std::pin::Pin<Box<dyn ::std::future::Future<Output = Result<(), String>> + Send + 'a>> {
    Box::pin(async move {
        let stack_set = match deployment {
            Deployment::Stack(stack) => return delete_launch_stack(ctx, region, stack).await,
            Deployment::StackSet(stack_set) => stack_set,
        };
        // WHERE the instances are is CloudFormation's record, not this service's, so the
        // targets the deletion names are the ones it reports holding.
        let deployed = stack_set_instances(ctx, region, stack_set).await?;
        let accounts = distinct(
            deployed
                .iter()
                .filter_map(|instance| instance.account.clone()),
        );
        let regions = distinct(deployed.iter().filter_map(|instance| instance.region.clone()));
        if accounts.is_empty() || regions.is_empty() {
            return Ok(());
        }
        let mut request = in_process_cloudformation(ctx, region)
            .delete_stack_instances()
            .stack_set_name(stack_set)
            // "Removes the stack instances from the specified stack set, but doesn't delete
            // the stacks" is what retaining them means, and a termination that does not
            // retain the resources behind the provisioned product deletes the stacks.
            .retain_stacks(false);
        for account in &accounts {
            request = request.accounts(account);
        }
        for target_region in &regions {
            request = request.regions(target_region);
        }
        request.send().await.map_err(error_message).map(|_| ())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One stored constraint of `constraint_type` carrying `parameters`.
    fn constraint(constraint_type: &str, parameters: &str) -> super::super::Constraint {
        super::super::Constraint {
            id: format!("cons-{constraint_type}"),
            constraint_type: constraint_type.to_string(),
            description: None,
            parameters: parameters.to_string(),
            portfolio_id: "port-1".to_string(),
            product_id: "prod-1".to_string(),
            available_at: ::std::time::SystemTime::UNIX_EPOCH,
        }
    }

    /// RULE: the accounts, Regions and roles a launch deploys through are the ones the
    /// `STACKSET` constraint on its path states, whether the document states them under
    /// `Properties` or at its own root; a path carrying no such constraint states none.
    ///
    /// The rows differ along which constraint types the path carries, where the document
    /// states its values, and which of the four values it states.
    #[test]
    fn a_stackset_constraint_states_the_accounts_regions_and_roles() {
        let admin = "arn:aws:iam::000000000000:role/AWSCloudFormationStackSetAdministrationRole";
        struct Row {
            case: &'static str,
            constraints: Vec<super::super::Constraint>,
            expected: Option<StackSetConstraint>,
        }
        let rows = vec![
            Row {
                case: "no constraint at all",
                constraints: Vec::new(),
                expected: None,
            },
            Row {
                case: "a LAUNCH constraint alone",
                constraints: vec![constraint(
                    "LAUNCH",
                    r#"{"RoleArn":"arn:aws:iam::000000000000:role/SCLaunch"}"#,
                )],
                expected: None,
            },
            Row {
                case: "the documented document, under Properties",
                constraints: vec![constraint(
                    "STACKSET",
                    &::serde_json::json!({
                        "Version": "2.0",
                        "Properties": {
                            "AccountList": ["self"],
                            "RegionList": ["us-east-1", "eu-west-1"],
                            "AdminRole": admin,
                            "ExecutionRole": "AWSCloudFormationStackSetExecutionRole",
                        },
                    })
                    .to_string(),
                )],
                expected: Some(StackSetConstraint {
                    accounts: Some(vec!["self".to_string()]),
                    regions: Some(vec!["us-east-1".to_string(), "eu-west-1".to_string()]),
                    admin_role: Some(admin.to_string()),
                    execution_role: Some("AWSCloudFormationStackSetExecutionRole".to_string()),
                }),
            },
            Row {
                case: "the same values stated at the document's root",
                constraints: vec![constraint(
                    "STACKSET",
                    &::serde_json::json!({
                        "AccountList": ["123456789012"],
                        "RegionList": ["us-west-2"],
                    })
                    .to_string(),
                )],
                expected: Some(StackSetConstraint {
                    accounts: Some(vec!["123456789012".to_string()]),
                    regions: Some(vec!["us-west-2".to_string()]),
                    admin_role: None,
                    execution_role: None,
                }),
            },
            Row {
                case: "a document stating only the Regions",
                constraints: vec![
                    constraint("TEMPLATE", "{}"),
                    constraint(
                        "STACKSET",
                        &::serde_json::json!({"Properties": {"RegionList": ["ap-south-1"]}})
                            .to_string(),
                    ),
                ],
                expected: Some(StackSetConstraint {
                    accounts: None,
                    regions: Some(vec!["ap-south-1".to_string()]),
                    admin_role: None,
                    execution_role: None,
                }),
            },
            Row {
                case: "a document stating nothing of a stack set",
                constraints: vec![constraint("STACKSET", r#"{"Version":"2.0"}"#)],
                expected: None,
            },
            Row {
                case: "a document that is no JSON object",
                constraints: vec![constraint("STACKSET", "not json")],
                expected: None,
            },
        ];
        for Row {
            case,
            constraints,
            expected,
        } in rows
        {
            let read = stack_set_constraint(constraints.iter());
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: a launch deploys one stack instance per account and Region — the request's
    /// own lists where it states them, the constraint's otherwise, and the catalogue's
    /// account and the launch's Region where neither states any; the `self` keyword stands
    /// for the account the catalogue lives in, and a repeated entry names one target.
    #[test]
    fn the_targets_of_a_launch_are_the_request_then_the_constraint_then_the_launch_itself() {
        let own = ::emulator_server::emulator_account_id().to_string();
        let constraint = StackSetConstraint {
            accounts: Some(vec!["self".to_string(), "123456789012".to_string()]),
            regions: Some(vec!["us-east-1".to_string(), "eu-west-1".to_string()]),
            admin_role: None,
            execution_role: None,
        };
        struct Row {
            case: &'static str,
            requested_accounts: Option<Vec<String>>,
            requested_regions: Option<Vec<String>>,
            constraint: StackSetConstraint,
            accounts: Vec<String>,
            regions: Vec<String>,
        }
        let launch_region = "us-west-2";
        let rows = vec![
            Row {
                case: "the constraint's own lists",
                requested_accounts: None,
                requested_regions: None,
                constraint: constraint.clone(),
                accounts: vec![own.clone(), "123456789012".to_string()],
                regions: vec!["us-east-1".to_string(), "eu-west-1".to_string()],
            },
            Row {
                case: "the request narrows both lists",
                requested_accounts: Some(vec!["123456789012".to_string()]),
                requested_regions: Some(vec!["eu-west-1".to_string()]),
                constraint: constraint.clone(),
                accounts: vec!["123456789012".to_string()],
                regions: vec!["eu-west-1".to_string()],
            },
            Row {
                case: "an empty requested list asks for the constraint's",
                requested_accounts: Some(Vec::new()),
                requested_regions: Some(Vec::new()),
                constraint: constraint.clone(),
                accounts: vec![own.clone(), "123456789012".to_string()],
                regions: vec!["us-east-1".to_string(), "eu-west-1".to_string()],
            },
            Row {
                case: "a constraint stating neither list",
                requested_accounts: None,
                requested_regions: None,
                constraint: StackSetConstraint::default(),
                accounts: vec![own.clone()],
                regions: vec![launch_region.to_string()],
            },
            Row {
                case: "a repeated account and Region names one target",
                requested_accounts: Some(vec![
                    "123456789012".to_string(),
                    "123456789012".to_string(),
                ]),
                requested_regions: Some(vec!["eu-west-1".to_string(), "eu-west-1".to_string()]),
                constraint: constraint.clone(),
                accounts: vec!["123456789012".to_string()],
                regions: vec!["eu-west-1".to_string()],
            },
            Row {
                case: "the keyword alone stands for the catalogue's account",
                requested_accounts: Some(vec!["self".to_string()]),
                requested_regions: None,
                constraint: StackSetConstraint::default(),
                accounts: vec![own.clone()],
                regions: vec![launch_region.to_string()],
            },
        ];
        for Row {
            case,
            requested_accounts,
            requested_regions,
            constraint,
            accounts,
            regions,
        } in rows
        {
            let resolved_accounts = constraint.target_accounts(requested_accounts.as_deref());
            assert_eq!(
                resolved_accounts, accounts,
                "case {case:?}: expected the accounts {accounts:?}, got {resolved_accounts:?}"
            );
            let resolved_regions =
                constraint.target_regions(requested_regions.as_deref(), launch_region);
            assert_eq!(
                resolved_regions, regions,
                "case {case:?}: expected the Regions {regions:?}, got {resolved_regions:?}"
            );
        }
    }

    /// RULE: a launch selects one stack instance per account and Region pair, so a request
    /// or a constraint selecting more pairs than one stack set can hold is refused — and one
    /// at the bound is not.
    ///
    /// The rows differ along which list is long, whether the other one is stated at all, and
    /// whether the selection is at the bound or one past it. The bound is this service's
    /// stated ceiling ([`MAX_STACK_SET_INSTANCES`]), so each row is written against it
    /// rather than against a number spelled twice.
    #[test]
    fn a_selection_larger_than_one_stack_set_can_hold_is_refused() {
        fn accounts(count: usize) -> Vec<String> {
            (0..count).map(|index| format!("{index:012}")).collect()
        }
        fn regions(count: usize) -> Vec<String> {
            (0..count).map(|index| format!("us-east-{index}")).collect()
        }
        struct Row {
            case: &'static str,
            accounts: Option<Vec<String>>,
            regions: Option<Vec<String>>,
            refused: bool,
        }
        let bound = MAX_STACK_SET_INSTANCES;
        let rows = vec![
            Row {
                case: "no preferences at all",
                accounts: None,
                regions: None,
                refused: false,
            },
            Row {
                case: "one account and one Region",
                accounts: Some(accounts(1)),
                regions: Some(regions(1)),
                refused: false,
            },
            Row {
                case: "a selection at the bound",
                accounts: Some(accounts(bound / 2)),
                regions: Some(regions(2)),
                refused: false,
            },
            Row {
                case: "a selection one past the bound",
                accounts: Some(accounts(bound / 2 + 1)),
                regions: Some(regions(2)),
                refused: true,
            },
            Row {
                case: "accounts past the bound with no Region stated",
                accounts: Some(accounts(bound + 1)),
                regions: None,
                refused: true,
            },
            Row {
                case: "Regions past the bound with no account stated",
                accounts: None,
                regions: Some(regions(bound + 1)),
                refused: true,
            },
        ];
        for Row {
            case,
            accounts,
            regions,
            refused,
        } in rows
        {
            let preferences = ProvisioningPreferences {
                stack_set_accounts: accounts.clone(),
                stack_set_regions: regions.clone(),
                ..ProvisioningPreferences::default()
            };
            let violation = oversized_rollout(Some(&preferences));
            assert_eq!(
                violation.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {violation:?}"
            );
            if refused {
                let violation = violation.unwrap_or_default();
                assert!(
                    violation.contains(&bound.to_string()),
                    "case {case:?}: expected the refusal to name the bound {bound}, got \
                     {violation:?}"
                );
            }
            // The same bound holds over the targets a launch really resolves, whichever of
            // the two lists the constraint contributed.
            let resolved = oversized_targets(
                &accounts.unwrap_or_else(accounts_of_one),
                &regions.unwrap_or_else(regions_of_one),
            );
            assert_eq!(
                resolved.is_some(),
                refused,
                "case {case:?}: expected the resolved targets to be refused={refused}, got \
                 {resolved:?}"
            );
        }
    }

    /// The one account a row that states none resolves to.
    fn accounts_of_one() -> Vec<String> {
        vec![::emulator_server::emulator_account_id().to_string()]
    }

    /// The one Region a row that states none resolves to.
    fn regions_of_one() -> Vec<String> {
        vec!["us-east-1".to_string()]
    }

    /// RULE: the rollout preferences of a launch are the ones its `ProvisioningPreferences`
    /// state, and a request stating none asks for no preference at all.
    #[test]
    fn the_rollout_preferences_are_the_ones_the_request_stated() {
        let none = rollout_preferences(None);
        assert!(
            none.is_none(),
            "case \"no preferences at all\": expected none, got {none:?}"
        );
        let targets_only = rollout_preferences(Some(&ProvisioningPreferences {
            stack_set_accounts: Some(vec!["123456789012".to_string()]),
            stack_set_regions: Some(vec!["us-east-1".to_string()]),
            ..ProvisioningPreferences::default()
        }));
        assert!(
            targets_only.is_none(),
            "case \"accounts and Regions alone\": expected no rollout preference, got \
             {targets_only:?}"
        );
        let stated = rollout_preferences(Some(&ProvisioningPreferences {
            stack_set_failure_tolerance_count: Some(2),
            stack_set_max_concurrency_count: Some(3),
            ..ProvisioningPreferences::default()
        }))
        .expect("a request stating a failure tolerance states a rollout preference");
        assert_eq!(
            (
                stated.failure_tolerance_count,
                stated.max_concurrent_count,
                stated.failure_tolerance_percentage
            ),
            (Some(2), Some(3), None),
            "case \"a stated failure tolerance and concurrency\": expected them relayed, got \
             {stated:?}"
        );
    }
}
