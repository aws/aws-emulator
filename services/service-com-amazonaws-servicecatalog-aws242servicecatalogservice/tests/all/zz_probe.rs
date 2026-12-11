// SPDX-License-Identifier: CC0-1.0

//! What a `STACKSET` launch deploys depends on the administration role the administrator
//! account holds.
//!
//! The rule under test: a self-managed stack set's deployment RUNS AS the administration role
//! its request names, and the administrator ACCOUNT is what provides that role. So a launch
//! through a `STACKSET` constraint naming a role of this account that its IAM records do not
//! show deploys nothing: the stack instance the rollout named reports the deployment's own
//! failure — `OUTDATED`, with the reason naming the account and the role it should hold —
//! while the very same launch, made once the account holds that role, reaches `CURRENT`.
//!
//! The role the constraint names here is NOT the documented default
//! (`AWSCloudFormationStackSetAdministrationRole`), which a caller asserts nothing about the
//! account's records by naming: a launch under a role of the administrator's own choosing is
//! what makes the account's records the question.
//!
//! Every value is read back over the wire, from the service that owns it: the instance's
//! status and its reason from CloudFormation's own wire, the instances of a provisioned
//! product from Service Catalog's.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product_with_info, create_template_bucket,
    emulator_with_identity_services, first_provisioning_artifact_id, seed_launch_path,
    stage_template, staged_template_url, ACCOUNT_ID, DEFAULT_REGION, HARNESS_ACCESS_KEY_ID,
};

/// `StackInstanceStatus`'s value for an instance up to date with its stack set, and the one
/// for an instance whose deployment failed
/// (`smithy_query query="shape" shape="StackInstanceStatus"`).
const CURRENT: &str = "CURRENT";
const OUTDATED: &str = "OUTDATED";

/// `StackInstanceDetailedStatus`'s value for a target the operation failed in.
const FAILED: &str = "FAILED";

/// `RecordStatus`'s terminal value for an operation that completed.
const SUCCEEDED: &str = "SUCCEEDED";

/// The administration role the constraints below name: one of the administrator's own
/// choosing, so the account's IAM records are what decide whether a deployment can run as it.
const ADMINISTRATION_ROLE: &str = "ServiceCatalogStackSetLaunchRole";

/// The trust policy the role carries: IAM's own `CreateRole` requires the document, and
/// CloudFormation is the service that assumes this role.
const CLOUDFORMATION_TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"cloudformation.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// How long a poll keeps looking for a condition the emulator's clock owes. Far longer than
/// any span this emulator settles on, so a loaded host cannot fail a case a fast one passes:
/// the loop waits for the CONDITION, never for a fixed time.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How long one look is apart from the next.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Drive one query-protocol request through the same router, as a client's own SDK sends it.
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

/// One IAM request.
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

/// One CloudFormation request.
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

/// The text of the first `<tag>` of an XML body, or `None` when it carries none, with the
/// entities the query protocol escapes a value's text with read back.
fn xml_value(body: &str, tag: &str) -> Option<String> {
    body.split(&format!("<{tag}>"))
        .nth(1)
        .and_then(|rest| rest.split(&format!("</{tag}>")).next())
        .map(|text| {
            text.replace("&apos;", "'")
                .replace("&quot;", "\"")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&")
        })
}

/// The stack set's NAME, as CloudFormation holds it, read out of the ARN the launch reported:
/// an `arn:…:stackset/<name>:<id>`.
fn stack_set_name(arn: &str) -> String {
    arn.rsplit_once("stackset/")
        .map(|(_, tail)| tail)
        .unwrap_or(arn)
        .split(':')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// What one launch of a `STACKSET`-governed product answered: the provisioned product, and
/// the stack set CloudFormation holds for it.
struct Launched {
    provisioned_product_id: String,
    stack_set: String,
}

/// Stage `name`'s template, give it a launch path with a `STACKSET` constraint naming this
/// account, one Region and [`ADMINISTRATION_ROLE`], launch it, and answer what it deployed
/// once the record of the launch has settled.
async fn launch(router: &MultiServiceRouter, case: &str, name: &str) -> Launched {
    let key = format!("{name}.template.json");
    let template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {"Data": {"Type": "AWS::S3::Bucket"}}
    })
    .to_string();
    stage_template(router, &key, &template).await;
    let portfolio_id =
        create_portfolio(router, &format!("{name}-portfolio"), "acme", &[], name).await;
    let product_id = create_product_with_info(
        router,
        name,
        "CLOUD_FORMATION_TEMPLATE",
        &json!({"LoadTemplateFromURL": staged_template_url(&key)}),
        name,
    )
    .await;
    let version = first_provisioning_artifact_id(router, &product_id).await;
    let path_id = seed_launch_path(router, &product_id, &portfolio_id).await;
    let parameters = json!({
        "Version": "2.0",
        "Properties": {
            "AccountList": [ACCOUNT_ID],
            "RegionList": [DEFAULT_REGION],
            "AdminRole": format!("arn:aws:iam::{ACCOUNT_ID}:role/{ADMINISTRATION_ROLE}"),
            "ExecutionRole": "AWSCloudFormationStackSetExecutionRole",
        },
    })
    .to_string();
    let (status, created) = call(
        router,
        "CreateConstraint",
        &json!({
            "PortfolioId": portfolio_id,
            "ProductId": product_id,
            "Type": "STACKSET",
            "Parameters": parameters,
            "IdempotencyToken": format!("{name}-constraint"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: seed CreateConstraint: expected 200, got {status} with {created}"
    );

    let (status, provisioned) = call(
        router,
        "ProvisionProduct",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": version,
            "PathId": path_id,
            "ProvisionedProductName": name,
            "ProvisionToken": format!("{name}-provision"),
        }),
    )
    .await;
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

    // The launch's completion is owed by the clock, so this waits for the CONDITION.
    let started = Instant::now();
    let stack_set = loop {
        let (status, described) = call(router, "DescribeRecord", &json!({"Id": record_id})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the record to be described, got {status} with {described}"
        );
        if described["RecordDetail"]["Status"].as_str() == Some(SUCCEEDED) {
            let arn = described["RecordOutputs"]
                .as_array()
                .and_then(|outputs| {
                    outputs.iter().find(|output| {
                        output["OutputKey"].as_str() == Some("CloudformationStackSetARN")
                    })
                })
                .and_then(|output| output["OutputValue"].as_str())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the record must report the stack set, got {described}")
                });
            break stack_set_name(arn);
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected the record to reach {SUCCEEDED}, last reported {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };

    Launched {
        provisioned_product_id,
        stack_set,
    }
}

/// The `(status, detailed status, reason)` CloudFormation reports for the one stack instance
/// of `stack_set` in this account and Region, looked at again until its deployment reports a
/// `detailed_status` of `awaited`.
async fn instance_outcome(
    router: &MultiServiceRouter,
    case: &str,
    stack_set: &str,
    awaited: &str,
) -> (String, String, String) {
    let started = Instant::now();
    loop {
        let (status, described) = cloudformation(
            router,
            "DescribeStackInstance",
            &[
                ("StackSetName", stack_set),
                ("StackInstanceAccount", ACCOUNT_ID),
                ("StackInstanceRegion", DEFAULT_REGION),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the stack instance to be described, got {status} with \
             {described}"
        );
        let reported = (
            xml_value(&described, "Status").unwrap_or_default(),
            xml_value(&described, "DetailedStatus").unwrap_or_default(),
            xml_value(&described, "StatusReason").unwrap_or_default(),
        );
        if reported.1 == awaited {
            return reported;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected the instance's detailed status to reach {awaited}, last \
             reported {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every `(account, Region, status)` Service Catalog reports for the stack instances of
/// `provisioned_product_id`, looked at again until each one reports `CURRENT`.
async fn settled_instances(
    router: &MultiServiceRouter,
    case: &str,
    provisioned_product_id: &str,
) -> Vec<(String, String, String)> {
    let started = Instant::now();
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
        let reported: Vec<(String, String, String)> = listed["StackInstances"]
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
        if !reported.is_empty() && reported.iter().all(|(_, _, status)| status == CURRENT) {
            return reported;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected every stack instance to reach {CURRENT}, last reported \
             {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A launch deploys its stack instances only under an administration role the administrator
/// account holds: without it the instance the rollout named reports the deployment's failure,
/// with the reason naming the account and the role; with it the same launch reaches `CURRENT`.
#[tokio::test]
async fn a_stackset_launch_deploys_only_under_an_administration_role_the_account_holds() {
    let router = emulator_with_identity_services();
    create_template_bucket(&router).await;

    // No role in the account yet, so no target can be deployed into.
    let case = "an account holding no administration role";
    let launched = launch(&router, case, "roleless-stackset").await;
    let (status, detailed, reason) =
        instance_outcome(&router, case, &launched.stack_set, FAILED).await;
    assert_eq!(
        (status.as_str(), detailed.as_str()),
        (OUTDATED, FAILED),
        "case {case:?}: the instance must report the deployment's failure, got {reason:?}"
    );
    assert_eq!(
        reason,
        format!(
            "Account {ACCOUNT_ID} should have '{ADMINISTRATION_ROLE}' role with trust \
             relationship to CloudFormation service."
        ),
        "case {case:?}: unexpected StatusReason"
    );

    // The administrator sets the account up, as AWS requires for self-managed stack sets, and
    // the same launch then deploys.
    let (status, created) = iam(
        &router,
        "CreateRole",
        &[
            ("RoleName", ADMINISTRATION_ROLE),
            ("AssumeRolePolicyDocument", CLOUDFORMATION_TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "seed iam:CreateRole({ADMINISTRATION_ROLE}): expected 200, got {status} with {created}"
    );

    let case = "an account holding the administration role";
    let launched = launch(&router, case, "roled-stackset").await;
    let deployed = settled_instances(&router, case, &launched.provisioned_product_id).await;
    assert_eq!(
        deployed,
        vec![(
            ACCOUNT_ID.to_string(),
            DEFAULT_REGION.to_string(),
            CURRENT.to_string()
        )],
        "case {case:?}: the launch must deploy one CURRENT instance into the target it named"
    );
}
