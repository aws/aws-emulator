// SPDX-License-Identifier: CC0-1.0

//! How a product launched through a portfolio's `STACKSET` constraint is DEPLOYED, driven
//! end to end over the wire through a router carrying Service Catalog beside the services
//! a launch is made out of.
//!
//! The rule under test: a launch through a path whose portfolio-product pair carries a
//! `STACKSET` constraint is rolled out as a CloudFormation STACK SET with one stack
//! instance per account and Region that constraint names — narrowed by the request's own
//! `ProvisioningPreferences` where it states a list — so the provisioned product is
//! `CFN_STACKSET`, the record of the launch reports the stack set's ARN under
//! `CloudformationStackSetARN`, and `ListStackInstancesForProvisionedProduct` reports one
//! `CURRENT` instance per target. A launch through a path carrying no such constraint is
//! the single `CFN_STACK` it was before, which the control row pins.
//!
//! Every expected value is read back from the API that OWNS it rather than spelled here:
//! the stack set's ARN and its instances from CloudFormation's own wire, the provisioned
//! product's type from `DescribeProvisionedProduct`, the launch's outputs from
//! `DescribeRecord`. So an assertion can only pass if the catalogue really deployed the
//! stack set CloudFormation holds. The account's own IAM records are part of that: the
//! administration role the constraint names is created through IAM's wire before any launch
//! ([`emulator_with_stackset_roles`]), because a self-managed rollout is deployed as that
//! role and so only runs where the account holds it.
//!
//! The rows differ along what the rule generalises over: how the constraint names its
//! accounts (by id, by the `self` keyword), how many Regions it names, whether the request
//! narrows either list, and whether the path carries the constraint at all.
//!
//! A rollout runs as the ADMINISTRATION ROLE the constraint names, so every launch here is
//! driven on an emulator whose account really holds that role
//! ([`emulator_with_stackset_roles`]) — the administrator's prerequisite for a stack-set
//! launch, created through IAM's own `CreateRole` like any other record this suite seeds.
//! The account that holds no such role is its own case
//! ([`a_rollout_runs_as_the_administration_role_the_constraint_names`]).

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product_with_info, create_template_bucket,
    emulator_with_identity_services, error_code, first_provisioning_artifact_id, message,
    seed_launch_path, stage_template, staged_template_url, ACCOUNT_ID, DEFAULT_REGION,
    HARNESS_ACCESS_KEY_ID,
};

/// The `ProductType` of a CloudFormation-backed product, the only kind whose launch stands
/// a CloudFormation deployment up (`smithy_query query="shape" shape="ProductType"`).
const CFN_PRODUCT: &str = "CLOUD_FORMATION_TEMPLATE";

/// `ProvisionedProductDetail$Type`'s value for a provisioned product that is one stack set,
/// and the one for a provisioned product that is one stack ("the supported values are
/// CFN_STACK, CFN_STACKSET, TERRAFORM_OPEN_SOURCE, TERRAFORM_CLOUD, and EXTERNAL").
const CFN_STACKSET: &str = "CFN_STACKSET";
const CFN_STACK: &str = "CFN_STACK";

/// `ProvisionedProductStatus`'s stable value: "ready to perform any operation. The most
/// recent operation succeeded and completed."
const AVAILABLE: &str = "AVAILABLE";

/// `RecordStatus`'s terminal value for an operation that completed
/// (`smithy_query query="shape" shape="RecordStatus"`).
const SUCCEEDED: &str = "SUCCEEDED";

/// `StackInstanceStatus`'s value for an instance that is up to date with its stack set:
/// "CURRENT: The stack is currently up to date with the stack set."
const CURRENT: &str = "CURRENT";

/// `StackInstanceStatus`'s value for an instance whose stack is not up to date with its stack
/// set — among the documented causes, "the associated stack failed during a CreateStackSet or
/// UpdateStackSet operation", which is what a rollout nothing could run leaves behind.
const OUTDATED: &str = "OUTDATED";

/// The `OutputKey` a stack-set launch reports its stack set under, and the one a
/// single-stack launch reports its stack under.
const STACK_SET_ARN_OUTPUT: &str = "CloudformationStackSetARN";
const STACK_ARN_OUTPUT: &str = "CloudformationStackARN";

/// How long a poll keeps looking for a condition the emulator's clock owes before it gives
/// up. Far longer than any span this emulator settles on, so a loaded or slow host cannot
/// fail a case a fast one passes: the loop waits for the CONDITION, never for a fixed time.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Drive one CloudFormation request through the same router, as a client's own SDK sends
/// it: the query protocol that service speaks.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    pairs: &[(&str, &str)],
) -> (u16, String) {
    query_call(
        router,
        "cloudformation",
        &format!("https://cloudformation.{DEFAULT_REGION}.amazonaws.com/"),
        action,
        "2010-05-15",
        pairs,
    )
    .await
}

/// Drive one IAM request through the same router: the query protocol that service speaks.
async fn iam(router: &MultiServiceRouter, action: &str, pairs: &[(&str, &str)]) -> (u16, String) {
    query_call(
        router,
        "iam",
        "https://iam.amazonaws.com/",
        action,
        "2010-05-08",
        pairs,
    )
    .await
}

/// One form-encoded query-protocol request, as a client's own SDK sends it.
async fn query_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    endpoint: &str,
    action: &str,
    version: &str,
    pairs: &[(&str, &str)],
) -> (u16, String) {
    let mut form = ::form_urlencoded::Serializer::new(String::new());
    form.append_pair("Action", action);
    form.append_pair("Version", version);
    for (key, value) in pairs {
        form.append_pair(key, value);
    }
    let request = ::http::Request::builder()
        .method("POST")
        .uri(endpoint)
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={HARNESS_ACCESS_KEY_ID}/20260101/{DEFAULT_REGION}/\
                 {signing_name}/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(form.finish()))
        .expect("a well-formed query-protocol request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let read = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, read)
}

/// The name of the role a self-managed stack set is deployed as, which the `STACKSET`
/// constraint below names as its `AdminRole`
/// (`CreateStackSetInput$AdministrationRoleARN`: "if you don't specify an administration
/// role, CloudFormation uses the `AWSCloudFormationStackSetAdministrationRole` role").
const ADMINISTRATION_ROLE: &str = "AWSCloudFormationStackSetAdministrationRole";

/// One emulator carrying the services a stack-set launch is made out of, with the
/// template bucket staged and the administration role the constraint names already held by
/// the account.
///
/// Creating that role is the administrator's own preparation, and part of the setup of
/// every stack-set launch: CloudFormation deploys a self-managed stack set only as a role
/// the administrator account really holds, and fails every stack instance of a stack set
/// whose named role the account's IAM records do not show.
async fn emulator_with_stackset_roles() -> MultiServiceRouter {
    let router = emulator_with_identity_services();
    create_template_bucket(&router).await;
    let (status, created) = iam(
        &router,
        "CreateRole",
        &[
            ("RoleName", ADMINISTRATION_ROLE),
            (
                "AssumeRolePolicyDocument",
                &json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {"Service": "cloudformation.amazonaws.com"},
                        "Action": "sts:AssumeRole",
                    }],
                })
                .to_string(),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "seed iam:CreateRole({ADMINISTRATION_ROLE}): expected 200, got {status} with {created}"
    );
    router
}

/// The text of the first `<tag>` of an XML body, or `None` when it carries none.
fn xml_value(body: &str, tag: &str) -> Option<String> {
    body.split(&format!("<{tag}>"))
        .nth(1)
        .and_then(|rest| rest.split(&format!("</{tag}>")).next())
        .map(str::to_string)
}

/// A minimal product template: one bucket, whose name CloudFormation generates per stack —
/// a bucket name is global, so a template naming one could not be deployed into two
/// Regions at once, which is exactly what a stack set does here.
fn template(name: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": format!("A staged product template for {name}"),
        "Resources": {"Data": {"Type": "AWS::S3::Bucket"}}
    })
    .to_string()
}

/// The `Parameters` document of a `STACKSET` constraint, as `CreateConstraint` documents
/// its syntax: `{"Version": "String", "Properties": {"AccountList": [ "String" ],
/// "RegionList": [ "String" ], "AdminRole": "String", "ExecutionRole": "String"}}`.
fn stackset_parameters(accounts: &[&str], regions: &[&str]) -> String {
    json!({
        "Version": "2.0",
        "Properties": {
            "AccountList": accounts,
            "RegionList": regions,
            "AdminRole": format!(
                "arn:aws:iam::{ACCOUNT_ID}:role/{ADMINISTRATION_ROLE}"
            ),
            "ExecutionRole": "AWSCloudFormationStackSetExecutionRole",
        },
    })
    .to_string()
}

/// What one seeded launch path resolved to.
struct Path {
    /// The id minted for the path itself, which a launch names as its `PathId`.
    id: String,
    product_id: String,
    version: String,
}

/// Stage `name`'s template, create the portfolio and the product that give it a launch
/// path, associate them, and put `parameters` on the pair as a constraint of `constraint`
/// where the row carries one — the administrator's half of a launch.
async fn seed_path(
    router: &MultiServiceRouter,
    name: &str,
    constraint: Option<(&str, String)>,
) -> Path {
    let key = format!("{name}.template.json");
    stage_template(router, &key, &template(name)).await;
    let portfolio_id =
        create_portfolio(router, &format!("{name}-portfolio"), "acme", &[], name).await;
    let product_id = create_product_with_info(
        router,
        name,
        CFN_PRODUCT,
        &json!({"LoadTemplateFromURL": staged_template_url(&key)}),
        name,
    )
    .await;
    let version = first_provisioning_artifact_id(router, &product_id).await;
    let path_id = seed_launch_path(router, &product_id, &portfolio_id).await;
    if let Some((constraint_type, parameters)) = constraint {
        let (status, created) = call(
            router,
            "CreateConstraint",
            &json!({
                "PortfolioId": portfolio_id,
                "ProductId": product_id,
                "Type": constraint_type,
                "Parameters": parameters,
                "IdempotencyToken": format!("{name}-constraint"),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "seed CreateConstraint {constraint_type} for {name}: expected 200, got {status} with \
             {created}"
        );
    }
    Path {
        id: path_id,
        product_id,
        version,
    }
}

/// Provision `name` through `path`, with the `ProvisioningPreferences` the row states, and
/// answer the provisioned product's id and the record of the launch.
async fn provision(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    path: &Path,
    preferences: Option<Value>,
) -> (String, String) {
    let mut request = json!({
        "ProductId": path.product_id,
        "ProvisioningArtifactId": path.version,
        "PathId": path.id,
        "ProvisionedProductName": name,
        "ProvisionToken": format!("{name}-provision"),
    });
    if let Some(preferences) = preferences {
        request["ProvisioningPreferences"] = preferences;
    }
    let (status, provisioned) = call(router, "ProvisionProduct", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the launch to be served, got {status} with {provisioned}"
    );
    let record_id = provisioned["RecordDetail"]["RecordId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no RecordId in {provisioned}"))
        .to_string();
    let provisioned_product_id = provisioned["RecordDetail"]["ProvisionedProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no ProvisionedProductId in {provisioned}"))
        .to_string();
    (provisioned_product_id, record_id)
}

/// Look at `record_id` until the record it names reports `SUCCEEDED`, and answer the whole
/// `DescribeRecord` answer.
///
/// The launch's completion is owed by the clock, so this polls for the CONDITION rather
/// than waiting any fixed time.
async fn settled_record(router: &MultiServiceRouter, case: &str, record_id: &str) -> Value {
    let started = std::time::Instant::now();
    loop {
        let (status, described) = call(router, "DescribeRecord", &json!({"Id": record_id})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the record {record_id} to be described, got {status} with \
             {described}"
        );
        if described["RecordDetail"]["Status"].as_str() == Some(SUCCEEDED) {
            return described;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected record {record_id} to reach {SUCCEEDED}, last reported \
             {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The value of the output `key` of one `DescribeRecord` answer, or `None` where the record
/// reports none under that key.
fn record_output(described: &Value, key: &str) -> Option<String> {
    described["RecordOutputs"]
        .as_array()?
        .iter()
        .find(|output| output["OutputKey"].as_str() == Some(key))
        .and_then(|output| output["OutputValue"].as_str())
        .map(str::to_string)
}

/// The `(account, Region, status)` triple of every stack instance
/// `ListStackInstancesForProvisionedProduct` reports for `provisioned_product_id`, polled
/// until the rollout the launch started has reached `expected` many of them, each reporting
/// [`CURRENT`].
///
/// The instances' synchronization with their stack set is owed by the clock, so this waits
/// for the CONDITION — the rollout being complete — rather than for any fixed time.
async fn stack_instances(
    router: &MultiServiceRouter,
    case: &str,
    provisioned_product_id: &str,
    expected: usize,
) -> BTreeSet<(String, String, String)> {
    stack_instances_reporting(router, case, provisioned_product_id, expected, CURRENT).await
}

/// The same read, polled until `expected` many instances all report `instance_status`: the
/// outcome of a rollout is owed by the clock whether every target deployed or none could, so
/// a case about either waits for its CONDITION the same way.
async fn stack_instances_reporting(
    router: &MultiServiceRouter,
    case: &str,
    provisioned_product_id: &str,
    expected: usize,
    instance_status: &str,
) -> BTreeSet<(String, String, String)> {
    let started = std::time::Instant::now();
    loop {
        let (status, listed) = call(
            router,
            "ListStackInstancesForProvisionedProduct",
            &json!({"ProvisionedProductId": provisioned_product_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the stack instances to be listed, got {status} with {listed}"
        );
        let reported: BTreeSet<(String, String, String)> = listed["StackInstances"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a StackInstances list in {listed}"))
            .iter()
            .map(|instance| {
                (
                    instance["Account"].as_str().unwrap_or_default().to_string(),
                    instance["Region"].as_str().unwrap_or_default().to_string(),
                    instance["StackInstanceStatus"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect();
        let settled = reported.len() == expected
            && reported
                .iter()
                .all(|(_, _, status)| status == instance_status);
        if settled {
            return reported;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected {expected} {instance_status} stack instances, last reported \
             {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the constraint the launch path carries, what the request narrows it with, and
/// the targets the stack set must therefore be deployed into.
struct Row {
    case: &'static str,
    /// The provisioned product's name, which also names its portfolio, its product and the
    /// bucket its template declares, so two rows share nothing.
    name: &'static str,
    /// The `AccountList` the `STACKSET` constraint states, or `None` for a path carrying no
    /// such constraint.
    accounts: Option<&'static [&'static str]>,
    /// The `RegionList` it states.
    regions: &'static [&'static str],
    /// The `ProvisioningPreferences` the request states.
    preferences: Option<(&'static [&'static str], &'static [&'static str])>,
    /// The `(account, Region)` pairs one stack instance each must be deployed into; empty
    /// for a launch that deploys no stack set at all.
    targets: &'static [(&'static str, &'static str)],
}

/// The rows: how the constraint names its targets, how the request narrows them, and the
/// control row no constraint governs.
const ROWS: &[Row] = &[
    Row {
        case: "the constraint names this account by the self keyword and one Region",
        name: "stackset-self-one-region",
        accounts: Some(&["self"]),
        regions: &[DEFAULT_REGION],
        preferences: None,
        targets: &[(ACCOUNT_ID, DEFAULT_REGION)],
    },
    Row {
        case: "the constraint names the account by id and two Regions",
        name: "stackset-two-regions",
        accounts: Some(&[ACCOUNT_ID]),
        regions: &[DEFAULT_REGION, "us-west-2"],
        preferences: None,
        targets: &[(ACCOUNT_ID, DEFAULT_REGION), (ACCOUNT_ID, "us-west-2")],
    },
    Row {
        case: "the request narrows the constraint's Regions to one of them",
        name: "stackset-narrowed-regions",
        accounts: Some(&["self"]),
        regions: &[DEFAULT_REGION, "us-west-2", "eu-west-1"],
        preferences: Some((&[], &["eu-west-1"])),
        targets: &[(ACCOUNT_ID, "eu-west-1")],
    },
    Row {
        case: "the request states the accounts and the Regions itself",
        name: "stackset-requested-targets",
        accounts: Some(&["self"]),
        regions: &[DEFAULT_REGION, "us-west-2"],
        preferences: Some((&[ACCOUNT_ID], &["us-west-2"])),
        targets: &[(ACCOUNT_ID, "us-west-2")],
    },
    Row {
        case: "a launch no STACKSET constraint governs is one stack",
        name: "stackset-absent",
        accounts: None,
        regions: &[],
        preferences: None,
        targets: &[],
    },
];

/// A product launched through a `STACKSET` constraint is deployed as the stack set that
/// constraint names: the provisioned product is `CFN_STACKSET`, the launch record carries
/// the stack set's own ARN, and one `CURRENT` stack instance stands in every account and
/// Region targeted. A launch no such constraint governs stays the single stack it was.
#[tokio::test]
async fn a_stackset_constraint_launches_the_product_as_a_stack_set() {
    let router = emulator_with_stackset_roles().await;

    for Row {
        case,
        name,
        accounts,
        regions,
        preferences,
        targets,
    } in ROWS
    {
        let constraint = accounts.map(|accounts| {
            ("STACKSET".to_string(), stackset_parameters(accounts, regions))
        });
        let path = seed_path(
            &router,
            name,
            constraint
                .as_ref()
                .map(|(constraint_type, parameters)| {
                    (constraint_type.as_str(), parameters.clone())
                }),
        )
        .await;
        let requested = preferences.map(|(accounts, regions)| {
            json!({"StackSetAccounts": accounts, "StackSetRegions": regions})
        });
        let (provisioned_product_id, record_id) =
            provision(&router, case, name, &path, requested).await;

        // The launch settles on the clock, and the provisioned product it minted is then
        // AVAILABLE and of the type the constraint decided.
        let settled = settled_record(&router, case, &record_id).await;
        let (status, described) = call(
            &router,
            "DescribeProvisionedProduct",
            &json!({"Id": provisioned_product_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the provisioned product to be described, got {status} with \
             {described}"
        );
        let detail = &described["ProvisionedProductDetail"];
        let expected_type = if accounts.is_some() {
            CFN_STACKSET
        } else {
            CFN_STACK
        };
        assert_eq!(
            (detail["Type"].as_str(), detail["Status"].as_str()),
            (Some(expected_type), Some(AVAILABLE)),
            "case {case:?}: expected ({expected_type}, {AVAILABLE}), got {detail}"
        );
        // The record of the launch reports the same type, so the two cannot disagree about
        // what was provisioned.
        assert_eq!(
            settled["RecordDetail"]["ProvisionedProductType"].as_str(),
            Some(expected_type),
            "case {case:?}: expected the record to report {expected_type}, got {settled}"
        );

        if accounts.is_none() {
            // The control row: a single-stack launch reports its STACK and no stack set,
            // and has no stack instances to list.
            assert!(
                record_output(&settled, STACK_ARN_OUTPUT).is_some(),
                "case {case:?}: expected the record to report {STACK_ARN_OUTPUT}, got {settled}"
            );
            let reported = record_output(&settled, STACK_SET_ARN_OUTPUT);
            assert_eq!(
                reported, None,
                "case {case:?}: expected no {STACK_SET_ARN_OUTPUT}, got {reported:?}"
            );
            let (status, listed) = call(
                &router,
                "ListStackInstancesForProvisionedProduct",
                &json!({"ProvisionedProductId": provisioned_product_id}),
            )
            .await;
            assert_eq!(
                (status, listed["StackInstances"].as_array().map(Vec::len)),
                (200, Some(0)),
                "case {case:?}: expected no stack instances, got {status} with {listed}"
            );
            continue;
        }

        // AWS names the deployment of a provisioned product `SC-<account id>-<provisioned
        // product id>`, so the stack set is addressed by the id the launch minted — and
        // the ARN the record reports is the one CLOUDFORMATION holds for it, read from the
        // service that owns the stack set rather than composed here.
        let stack_set = format!("SC-{ACCOUNT_ID}-{provisioned_product_id}");
        let (status, held) = cloudformation(
            &router,
            "DescribeStackSet",
            &[("StackSetName", stack_set.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CloudFormation to hold the stack set {stack_set}, got \
             {status} with {held}"
        );
        let arn = xml_value(&held, "StackSetARN")
            .unwrap_or_else(|| panic!("case {case:?}: no StackSetARN in {held}"));
        // `arn:aws:cloudformation:<region>:<account>:stackset/<name>:<uuid>` is the form
        // CloudFormation addresses a stack set by; only the fixed text and the resources
        // the request named are asserted, the identifier being minted per stack set.
        let prefix =
            format!("arn:aws:cloudformation:{DEFAULT_REGION}:{ACCOUNT_ID}:stackset/{stack_set}:");
        assert!(
            arn.starts_with(&prefix),
            "case {case:?}: expected the stack set ARN to start with {prefix}, got {arn}"
        );
        let reported = record_output(&settled, STACK_SET_ARN_OUTPUT);
        assert_eq!(
            reported.as_deref(),
            Some(arn.as_str()),
            "case {case:?}: expected the record to report {STACK_SET_ARN_OUTPUT} = {arn}, got \
             {settled}"
        );
        // ...and no stack of its own: the deployment IS the stack set.
        let stack_arn = record_output(&settled, STACK_ARN_OUTPUT);
        assert_eq!(
            stack_arn, None,
            "case {case:?}: expected no {STACK_ARN_OUTPUT} for a stack-set launch, got \
             {stack_arn:?}"
        );

        // One stack instance per account and Region the launch targeted, each CURRENT with
        // its stack set.
        let expected: BTreeSet<(String, String, String)> = targets
            .iter()
            .map(|(account, region)| {
                (
                    (*account).to_string(),
                    (*region).to_string(),
                    CURRENT.to_string(),
                )
            })
            .collect();
        let reported = stack_instances(&router, case, &provisioned_product_id, expected.len()).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the stack instances {expected:?}, got {reported:?}"
        );
    }
}

/// A rollout runs as the ADMINISTRATION ROLE the `STACKSET` constraint names, so a target's
/// deployment can only stand its stack up in an account that really holds that role: the
/// stack instances of a launch whose administrator account holds it report `CURRENT`, and the
/// ones of an otherwise identical launch whose account holds no such role report `OUTDATED` —
/// the status of an instance whose stack failed during the stack-set operation.
///
/// The two rows differ along the one thing the rule turns on: whether the account's own IAM
/// records — the records `CreateRole` writes — hold the role the constraint names. Everything
/// else about the two launches is equal, so nothing but the role can explain the difference.
#[tokio::test]
async fn a_rollout_runs_as_the_administration_role_the_constraint_names() {
    /// The targets both launches below name, one stack instance each.
    const TARGET_REGIONS: [&str; 2] = [DEFAULT_REGION, "us-west-2"];
    // (the case, whether the account holds the role the constraint names, the status every
    // stack instance of that launch must report)
    let rows: [(&str, bool, &str); 2] = [
        ("the account holds the administration role", true, CURRENT),
        ("the account holds no administration role", false, OUTDATED),
    ];
    for (case, holds_the_role, expected_status) in rows {
        // The account that holds the role is the one every other launch of this suite is
        // driven on; the one that holds none is the same emulator without that one seeding
        // step, so nothing else about the two launches differs.
        let router = if holds_the_role {
            emulator_with_stackset_roles().await
        } else {
            let router = emulator_with_identity_services();
            create_template_bucket(&router).await;
            router
        };
        let name = "stackset-admin-role";
        let path = seed_path(
            &router,
            name,
            Some((
                "STACKSET",
                stackset_parameters(&["self"], &TARGET_REGIONS),
            )),
        )
        .await;
        let (provisioned_product_id, _) = provision(&router, case, name, &path, None).await;
        let expected: BTreeSet<(String, String, String)> = TARGET_REGIONS
            .iter()
            .map(|region| {
                (
                    ACCOUNT_ID.to_string(),
                    (*region).to_string(),
                    expected_status.to_string(),
                )
            })
            .collect();
        let reported = stack_instances_reporting(
            &router,
            case,
            &provisioned_product_id,
            expected.len(),
            expected_status,
        )
        .await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the stack instances {expected:?}, got {reported:?}"
        );
    }
}

/// What a caller is OFFERED for a stack-set launch is what that launch deploys into: the
/// accounts and Regions `DescribeProvisioningParameters` reports as the launch's
/// `ProvisioningArtifactPreferences` are read from the same `STACKSET` constraint the launch
/// deploys through, so the two cannot disagree — and the stack set the launch stood up is
/// what both readers of the provisioned product's outputs report.
#[tokio::test]
async fn what_a_stackset_launch_is_offered_is_what_it_deploys_into() {
    let router = emulator_with_stackset_roles().await;
    let case = "a launch governed by a STACKSET constraint";
    let name = "stackset-offered";
    let path = seed_path(
        &router,
        name,
        Some((
            "STACKSET",
            stackset_parameters(&["self"], &[DEFAULT_REGION, "us-west-2"]),
        )),
    )
    .await;

    // What the end user is OFFERED for that launch.
    let (status, offered) = call(
        &router,
        "DescribeProvisioningParameters",
        &json!({
            "ProductId": path.product_id,
            "ProvisioningArtifactId": path.version,
            "PathId": path.id,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the launch to be described, got {status} with {offered}"
    );
    let preferences = &offered["ProvisioningArtifactPreferences"];
    let offered_accounts = string_list(case, preferences, "StackSetAccounts");
    let offered_regions = string_list(case, preferences, "StackSetRegions");
    assert_eq!(
        (offered_accounts.as_slice(), offered_regions.as_slice()),
        (
            ["self".to_string()].as_slice(),
            [DEFAULT_REGION.to_string(), "us-west-2".to_string()].as_slice()
        ),
        "case {case:?}: expected the constraint's own accounts and Regions, got {offered}"
    );

    // ...and what the launch then DEPLOYS: one stack instance per Region offered, in the
    // account the `self` keyword stands for — the form a stack instance's `Account` is
    // reported in.
    let (provisioned_product_id, record_id) = provision(&router, case, name, &path, None).await;
    let settled = settled_record(&router, case, &record_id).await;
    let expected: BTreeSet<(String, String, String)> = offered_regions
        .iter()
        .map(|region| (ACCOUNT_ID.to_string(), region.clone(), CURRENT.to_string()))
        .collect();
    let reported = stack_instances(&router, case, &provisioned_product_id, expected.len()).await;
    assert_eq!(
        reported, expected,
        "case {case:?}: expected a stack instance in every Region offered, got {reported:?}"
    );

    // The outputs of that provisioned product are the stack set's, whichever reader is asked
    // for them.
    let (status, outputs) = call(
        &router,
        "GetProvisionedProductOutputs",
        &json!({"ProvisionedProductId": provisioned_product_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the outputs to be read, got {status} with {outputs}"
    );
    let read = output_value(&outputs["Outputs"], STACK_SET_ARN_OUTPUT);
    let recorded = record_output(&settled, STACK_SET_ARN_OUTPUT);
    assert!(
        read.is_some() && read == recorded,
        "case {case:?}: expected both readers to report the same {STACK_SET_ARN_OUTPUT}, got \
         {read:?} against {recorded:?}"
    );
}

/// The string entries of a JSON array member of `body`.
fn string_list(case: &str, body: &Value, member: &str) -> Vec<String> {
    body[member]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} list, got {body}"))
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: {member} carries no string: {body}"))
                .to_string()
        })
        .collect()
}

/// The value of the output `key` of an outputs list, or `None` where it carries none under
/// that key.
fn output_value(outputs: &Value, key: &str) -> Option<String> {
    outputs
        .as_array()?
        .iter()
        .find(|output| output["OutputKey"].as_str() == Some(key))
        .and_then(|output| output["OutputValue"].as_str())
        .map(str::to_string)
}

/// A launch selecting more stack instances than one stack set can hold is REFUSED, with
/// nothing provisioned for it: the two lists select one stack instance per pair, and neither
/// is length-constrained by the model, so the bound is the service's to state.
#[tokio::test]
async fn a_launch_selecting_more_instances_than_a_stack_set_can_hold_is_refused() {
    let router = emulator_with_stackset_roles().await;
    let case = "a selection past the stack-set instance bound";
    let name = "stackset-oversized";
    let path = seed_path(
        &router,
        name,
        Some((
            "STACKSET",
            stackset_parameters(&["self"], &[DEFAULT_REGION]),
        )),
    )
    .await;
    // One past the 2000 stack instances a stack set holds: 1001 accounts x 2 Regions. Each
    // account is named in the form `StackSetAccounts` takes (`^[0-9]{12}$`), so the request
    // reaches the handler rather than the modelled member constraint.
    let accounts: Vec<String> = (0..1001).map(|index| format!("{index:012}")).collect();
    let (status, refused) = call(
        &router,
        "ProvisionProduct",
        &json!({
            "ProductId": path.product_id,
            "ProvisioningArtifactId": path.version,
            "PathId": path.id,
            "ProvisionedProductName": name,
            "ProvisionToken": format!("{name}-provision"),
            "ProvisioningPreferences": {
                "StackSetAccounts": accounts,
                "StackSetRegions": [DEFAULT_REGION, "us-west-2"],
            },
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "InvalidParametersException"),
        "case {case:?}: expected the modelled parameter error, got {status} with {refused}"
    );
    assert!(
        message(&refused).contains("2000"),
        "case {case:?}: expected the refusal to name the bound, got {refused}"
    );
    // ...and nothing was provisioned under that name.
    let (status, described) = call(
        &router,
        "DescribeProvisionedProduct",
        &json!({"Name": name}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected no provisioned product for the refused launch, got {status} \
         with {described}"
    );
}

/// The stack instances of one stack-set provisioned product are PAGED by this service's own
/// `PageSize` and `PageToken`, like every other paged read of it: a page token nothing
/// issued is refused rather than answered with the first page.
#[tokio::test]
async fn the_stack_instances_of_a_provisioned_product_are_paged() {
    let router = emulator_with_stackset_roles().await;
    let name = "stackset-paged";
    let path = seed_path(
        &router,
        name,
        Some((
            "STACKSET",
            stackset_parameters(&["self"], &[DEFAULT_REGION, "us-west-2", "eu-west-1"]),
        )),
    )
    .await;
    let case = "three stack instances paged one at a time";
    let (provisioned_product_id, record_id) = provision(&router, case, name, &path, None).await;
    settled_record(&router, case, &record_id).await;
    let all = stack_instances(&router, case, &provisioned_product_id, 3).await;

    let mut walked: BTreeSet<(String, String, String)> = BTreeSet::new();
    let mut page_token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut request = json!({
            "ProvisionedProductId": provisioned_product_id,
            "PageSize": 1,
        });
        if let Some(token) = &page_token {
            request["PageToken"] = json!(token);
        }
        let (status, listed) =
            call(&router, "ListStackInstancesForProvisionedProduct", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a page, got {status} with {listed}"
        );
        let page = listed["StackInstances"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a StackInstances list in {listed}"));
        assert_eq!(
            page.len(),
            1,
            "case {case:?}: expected one instance per page, got {listed}"
        );
        walked.extend(page.iter().map(|instance| {
            (
                instance["Account"].as_str().unwrap_or_default().to_string(),
                instance["Region"].as_str().unwrap_or_default().to_string(),
                instance["StackInstanceStatus"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        }));
        pages += 1;
        assert!(
            pages <= all.len(),
            "case {case:?}: expected at most {} pages, walked {pages}",
            all.len()
        );
        page_token = listed["NextPageToken"].as_str().map(str::to_string);
        if page_token.is_none() {
            break;
        }
    }
    assert_eq!(
        walked, all,
        "case {case:?}: expected the pages to walk {all:?}, got {walked:?}"
    );

    // A token this service did not issue is no cursor of its own, and is refused.
    let (status, refused) = call(
        &router,
        "ListStackInstancesForProvisionedProduct",
        &json!({
            "ProvisionedProductId": provisioned_product_id,
            "PageToken": "not-a-token-of-this-service",
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a foreign page token\": expected 400, got {status} with {refused}"
    );

    // ...and an id nothing is provisioned under addresses no provisioned product at all.
    let (status, missing) = call(
        &router,
        "ListStackInstancesForProvisionedProduct",
        &json!({"ProvisionedProductId": "pp-nothingatall"}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"an unknown provisioned product\": expected 400, got {status} with {missing}"
    );
}

/// Terminating a stack-set provisioned product tears the stack INSTANCES down: they are the
/// stacks the provisioned product consists of, so CloudFormation stops holding them.
#[tokio::test]
async fn terminating_a_stackset_provisioned_product_removes_its_stack_instances() {
    let router = emulator_with_stackset_roles().await;
    let name = "stackset-terminated";
    let case = "a terminated stack-set provisioned product";
    let path = seed_path(
        &router,
        name,
        Some((
            "STACKSET",
            stackset_parameters(&[ACCOUNT_ID], &[DEFAULT_REGION, "us-west-2"]),
        )),
    )
    .await;
    let (provisioned_product_id, record_id) = provision(&router, case, name, &path, None).await;
    settled_record(&router, case, &record_id).await;
    let deployed = stack_instances(&router, case, &provisioned_product_id, 2).await;
    assert_eq!(
        deployed.len(),
        2,
        "case {case:?}: expected two stack instances before the termination, got {deployed:?}"
    );

    let (status, terminated) = call(
        &router,
        "TerminateProvisionedProduct",
        &json!({
            "ProvisionedProductId": provisioned_product_id,
            "TerminateToken": format!("{name}-terminate"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the termination to be served, got {status} with {terminated}"
    );

    // The deletion of the instances is owed by the clock inside CloudFormation, so this
    // polls CloudFormation's own read for the CONDITION rather than waiting a fixed time.
    let stack_set = format!("SC-{ACCOUNT_ID}-{provisioned_product_id}");
    let started = std::time::Instant::now();
    loop {
        let (status, listed) = cloudformation(
            &router,
            "ListStackInstances",
            &[("StackSetName", stack_set.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CloudFormation to list the stack set's instances, got \
             {status} with {listed}"
        );
        if !listed.contains("<member>") {
            break;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected the stack instances to be removed, last listed {listed}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
