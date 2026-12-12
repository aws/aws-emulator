// SPDX-License-Identifier: CC0-1.0

//! The ADMINISTRATION ROLE a StackSet's deployments run as, end to end over the awsQuery
//! wire.
//!
//! Two rules, each asserted over a table of inputs rather than over one reported request:
//!
//! 1. **A self-managed StackSet HAS an administration role whether or not the call that
//!    created it named one**: the role the request named, or the documented default
//!    (`AWSCloudFormationStackSetAdministrationRole` in the caller's account), is what
//!    `DescribeStackSet` reports as `AdministrationRoleARN` and what every operation of that
//!    StackSet reports as the role it ran under. With service-managed permissions "StackSets
//!    automatically creates the IAM roles required", so one that named none reports none.
//! 2. **A deployment can only run as a role the administrator account holds**: when the
//!    account's own IAM records show a role the request NAMED — and thereby asserted exists —
//!    is not there, the deployment of every target fails — the stack instance reports
//!    `OUTDATED` with the detailed status `FAILED`, no stack, and the `StatusReason`
//!    CloudFormation gives that failure — and the operation concludes `FAILED` counting those
//!    targets. A role that account DOES hold deploys as normal, and so do the roles this
//!    emulator holds no records about: a role of another account, and the CONVENTIONAL
//!    administration role, which an account establishes outside the surface this emulator
//!    serves whether a request spells it out or leaves it to the convention.
//!
//! The rows span the class the rules generalise over: the conventional role left to the
//! convention, that same role spelled out by the request, and a role of the caller's own; a
//! role IAM holds and one it does not; one target and four (two accounts in two Regions); an
//! ARN naming another account; and both calls that deploy a StackSet's instances
//! (`CreateStackInstances` and `UpdateStackSet`).
//!
//! Every call goes through the real request path (form-encoded body in, XML envelope out) on
//! a router carrying IAM beside CloudFormation on one engine, so the roles these rows create
//! are the very records CloudFormation resolves.

use service_com_amazonaws_cloudformation_cloudformation::state::stack_sets::{
    detailed_status, instance_status, operation_status,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{SETTLE_DEADLINE, SETTLE_POLL_INTERVAL};
use crate::stack_lifecycle::{call, iam, member, router, xml_blocks, xml_text, ACCOUNT_ID, REGION};

/// The template every StackSet here deploys: one topic, really created in Amazon SNS by each
/// instance's stack.
const TEMPLATE: &str = r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic",
     "Properties":{"DisplayName":"administration-role"}}}}"#;

/// A second target account (`Account` is `@pattern("^[0-9]{12}$")`).
const ACCOUNT_B: &str = "222222222222";

/// A target Region beside [`REGION`]: an instance's Region is a target the deploying request
/// chooses.
const WEST: &str = "us-west-2";

/// An account that is not the one this emulator answers for.
const OTHER_ACCOUNT: &str = "111111111111";

/// The documented default administration role of a self-managed StackSet, spelled out here
/// rather than read from the crate: the name is the requirement.
const DEFAULT_ADMIN_ROLE: &str = "AWSCloudFormationStackSetAdministrationRole";

/// A trust policy that lets CloudFormation assume the role carrying it.
const TRUSTS_CLOUDFORMATION: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","#,
    r#""Principal":{"Service":"cloudformation.amazonaws.com"},"#,
    r#""Action":"sts:AssumeRole"}]}"#
);

/// An IAM role ARN of `account`.
fn role_arn(account: &str, role_name: &str) -> String {
    format!("arn:aws:iam::{account}:role/{role_name}")
}

/// The `StatusReason` a stack instance carries when the administrator account holds no
/// administration role, spelled out here rather than read from the crate: the sentence is the
/// requirement, so a reworded one must fail this suite. The account and the role name are its
/// only variable parts.
fn should_have_the_role(account: &str, role_name: &str) -> String {
    format!(
        "Account {account} should have '{role_name}' role with trust relationship to \
         CloudFormation service."
    )
}

/// `CreateStackSet` from [`TEMPLATE`], plus whatever else the row names.
async fn create_stack_set(
    router: &MultiServiceRouter,
    stack_set_name: &str,
    extra: &[(String, String)],
) -> (u16, String) {
    let mut members = vec![
        member("StackSetName", stack_set_name),
        member("TemplateBody", TEMPLATE),
    ];
    members.extend_from_slice(extra);
    call(router, "CreateStackSet", &members).await
}

/// `CreateStackInstances` over the product of `accounts` and `regions`.
async fn create_stack_instances(
    router: &MultiServiceRouter,
    stack_set_name: &str,
    accounts: &[&str],
    regions: &[&str],
) -> (u16, String) {
    let mut members = vec![member("StackSetName", stack_set_name)];
    for (index, account) in accounts.iter().enumerate() {
        members.push(member(&format!("Accounts.member.{}", index + 1), account));
    }
    for (index, region) in regions.iter().enumerate() {
        members.push(member(&format!("Regions.member.{}", index + 1), region));
    }
    call(router, "CreateStackInstances", &members).await
}

/// `CreateRole` for `role_name`, carrying a trust policy CloudFormation can assume.
async fn create_role(router: &MultiServiceRouter, case: &str, role_name: &str) {
    let (status, body) = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", TRUSTS_CLOUDFORMATION),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateRole to persist the role, got {status} {body}"
    );
}

/// The `<member>` of `Summaries` reporting the instance in `account` and `region`, once the
/// operation's work in that account and Region has CONCLUDED there.
///
/// A deployment's outcome in a target is due at an instant this service records, so what this
/// waits for is that outcome appearing — never a span of time
/// ([`crate::harness::SETTLE_DEADLINE`] is the generous ceiling that calls it stuck).
async fn instance_summary(
    router: &MultiServiceRouter,
    case: &str,
    stack_set_name: &str,
    account: &str,
    region: &str,
) -> String {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(
            router,
            "ListStackInstances",
            &[
                member("StackSetName", stack_set_name),
                member("StackInstanceAccount", account),
                member("StackInstanceRegion", region),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the instances to be listed, got {status} {body}"
        );
        let summary = xml_blocks(&body, "member")
            .into_iter()
            .next()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a summary for {account}/{region}, got {body}")
            });
        let reported = xml_text(&summary, "DetailedStatus").unwrap_or_default();
        if !detailed_status::is_unconcluded(&reported) {
            return summary;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected {account}/{region} to conclude, it reports {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// `DescribeStackSetOperation` for one operation of one StackSet, once that operation has
/// reached a terminal status — the condition, polled for, never a span of time.
async fn settled_operation(
    router: &MultiServiceRouter,
    case: &str,
    stack_set_name: &str,
    operation_id: &str,
) -> String {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let body = describe_operation(router, case, stack_set_name, operation_id).await;
        let reported = xml_text(&body, "Status").unwrap_or_default();
        if !operation_status::is_in_flight(&reported) {
            return body;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected operation {operation_id} to conclude, it reports \
             {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// `DescribeStackSetOperation` for one operation of one StackSet.
async fn describe_operation(
    router: &MultiServiceRouter,
    case: &str,
    stack_set_name: &str,
    operation_id: &str,
) -> String {
    let (status, body) = call(
        router,
        "DescribeStackSetOperation",
        &[
            member("StackSetName", stack_set_name),
            member("OperationId", operation_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the operation to be described, got {status} {body}"
    );
    body
}

/// `DescribeStackSet` for one StackSet.
async fn describe_stack_set(
    router: &MultiServiceRouter,
    case: &str,
    stack_set_name: &str,
) -> String {
    let (status, body) = call(
        router,
        "DescribeStackSet",
        &[member("StackSetName", stack_set_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the StackSet to be described, got {status} {body}"
    );
    body
}

/// One row of the deployment table.
struct Row {
    case: &'static str,
    stack_set: &'static str,
    /// The role name the request names, in [`ACCOUNT_ID`] unless the row names another
    /// account — or `None` for a request that names no administration role at all.
    names_role: Option<&'static str>,
    /// The account the named role's ARN belongs to.
    role_account: &'static str,
    /// Whether that role is created in IAM before the deployment runs.
    iam_holds_the_role: bool,
    /// The accounts and Regions the deployment targets: its targets are the product.
    accounts: &'static [&'static str],
    regions: &'static [&'static str],
    /// The role name the StackSet's deployments really run as, which a failure names.
    deploys_as: &'static str,
    /// Whether the deployment of every target must fail for the role.
    fails: bool,
}

/// The table: which role the StackSet names, whether the account holds it, and how many
/// targets the deployment has.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the default administration role, which nothing told this emulator about",
            stack_set: "admin-role-default",
            names_role: None,
            role_account: ACCOUNT_ID,
            iam_holds_the_role: false,
            accounts: &[ACCOUNT_ID],
            regions: &[REGION],
            deploys_as: DEFAULT_ADMIN_ROLE,
            fails: false,
        },
        Row {
            // The same conventional role, SPELLED OUT by the request instead of left to the
            // convention: an account establishes that role outside the surface this emulator
            // serves — a deployment made through another service of this emulator names it
            // for exactly that reason — so naming it asserts no more about its existence than
            // naming none does, and the deployment runs.
            case: "the conventional administration role, named by the request",
            stack_set: "admin-role-default-named",
            names_role: Some(DEFAULT_ADMIN_ROLE),
            role_account: ACCOUNT_ID,
            iam_holds_the_role: false,
            accounts: &[ACCOUNT_ID],
            regions: &[REGION],
            deploys_as: DEFAULT_ADMIN_ROLE,
            fails: false,
        },
        Row {
            case: "a role of the caller's own that the account holds",
            stack_set: "admin-role-held",
            names_role: Some("FleetAdministrator"),
            role_account: ACCOUNT_ID,
            iam_holds_the_role: true,
            accounts: &[ACCOUNT_ID],
            regions: &[REGION],
            deploys_as: "FleetAdministrator",
            fails: false,
        },
        Row {
            case: "a role of the caller's own that the account does not hold",
            stack_set: "admin-role-absent",
            names_role: Some("MissingAdministrator"),
            role_account: ACCOUNT_ID,
            iam_holds_the_role: false,
            accounts: &[ACCOUNT_ID],
            regions: &[REGION],
            deploys_as: "MissingAdministrator",
            fails: true,
        },
        Row {
            case: "a role the account does not hold, over four targets",
            stack_set: "admin-role-absent-fanned-out",
            names_role: Some("AbsentAdministrator"),
            role_account: ACCOUNT_ID,
            iam_holds_the_role: false,
            accounts: &[ACCOUNT_ID, ACCOUNT_B],
            regions: &[REGION, WEST],
            deploys_as: "AbsentAdministrator",
            fails: true,
        },
        Row {
            case: "a role of another account, which this emulator holds no records for",
            stack_set: "admin-role-other-account",
            names_role: Some("ForeignAdministrator"),
            role_account: OTHER_ACCOUNT,
            iam_holds_the_role: false,
            accounts: &[ACCOUNT_ID],
            regions: &[REGION],
            deploys_as: "ForeignAdministrator",
            fails: false,
        },
    ]
}

#[tokio::test]
async fn a_deployment_runs_as_the_administration_role_the_account_holds() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let named_arn = row
            .names_role
            .map(|role_name| role_arn(row.role_account, role_name));
        if row.iam_holds_the_role {
            create_role(
                &router,
                case,
                row.names_role.expect("a row that creates a role names one"),
            )
            .await;
        }
        let extra: Vec<(String, String)> = named_arn
            .as_deref()
            .map(|arn| vec![member("AdministrationRoleARN", arn)])
            .unwrap_or_default();
        let (status, body) = create_stack_set(&router, row.stack_set, &extra).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateStackSet to succeed, got {status} {body}"
        );

        // RULE 1: the StackSet reports the role in force — the one the request named, or the
        // documented default for a self-managed StackSet that named none.
        let described = describe_stack_set(&router, case, row.stack_set).await;
        let expected_arn = named_arn
            .clone()
            .unwrap_or_else(|| role_arn(ACCOUNT_ID, DEFAULT_ADMIN_ROLE));
        assert_eq!(
            xml_text(&described, "AdministrationRoleARN").as_deref(),
            Some(expected_arn.as_str()),
            "case {case:?}: expected the administration role in force, got {described}"
        );

        let (status, body) =
            create_stack_instances(&router, row.stack_set, row.accounts, row.regions).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the deployment to be accepted, got {status} {body}"
        );
        let operation_id = xml_text(&body, "OperationId")
            .unwrap_or_else(|| panic!("case {case:?}: no OperationId in {body}"));

        // The operation reports the role it ran under, whichever way the StackSet got it.
        let operation = settled_operation(&router, case, row.stack_set, &operation_id).await;
        assert_eq!(
            xml_text(&operation, "AdministrationRoleARN").as_deref(),
            Some(expected_arn.as_str()),
            "case {case:?}: expected the operation's own role, got {operation}"
        );

        let targets = row.accounts.len() * row.regions.len();
        let expected_reason = should_have_the_role(row.role_account, row.deploys_as);
        for account in row.accounts {
            for region in row.regions {
                let summary = instance_summary(&router, case, row.stack_set, account, region).await;
                if row.fails {
                    // RULE 2: every target of a deployment that could not run as the
                    // StackSet's administration role reports that failure, and no stack.
                    assert_eq!(
                        xml_text(&summary, "Status").as_deref(),
                        Some(instance_status::OUTDATED),
                        "case {case:?}: expected {account}/{region} OUTDATED, got {summary}"
                    );
                    assert_eq!(
                        xml_text(&summary, "DetailedStatus").as_deref(),
                        Some(detailed_status::FAILED),
                        "case {case:?}: expected {account}/{region} FAILED, got {summary}"
                    );
                    assert_eq!(
                        xml_text(&summary, "StatusReason").as_deref(),
                        Some(expected_reason.as_str()),
                        "case {case:?}: expected {expected_reason:?}, got {summary}"
                    );
                    assert_eq!(
                        xml_text(&summary, "StackId"),
                        None,
                        "case {case:?}: expected no stack for {account}/{region}, got {summary}"
                    );
                } else {
                    assert_eq!(
                        xml_text(&summary, "Status").as_deref(),
                        Some(instance_status::CURRENT),
                        "case {case:?}: expected {account}/{region} CURRENT, got {summary}"
                    );
                    assert_eq!(
                        xml_text(&summary, "DetailedStatus").as_deref(),
                        Some(detailed_status::SUCCEEDED),
                        "case {case:?}: expected {account}/{region} SUCCEEDED, got {summary}"
                    );
                    assert!(
                        xml_text(&summary, "StackId").is_some(),
                        "case {case:?}: expected a stack for {account}/{region}, got {summary}"
                    );
                }
            }
        }

        // ...and the operation's own outcome is what its targets reached.
        let operation = settled_operation(&router, case, row.stack_set, &operation_id).await;
        let expected_status = if row.fails {
            operation_status::FAILED
        } else {
            operation_status::SUCCEEDED
        };
        assert_eq!(
            xml_text(&operation, "Status").as_deref(),
            Some(expected_status),
            "case {case:?}: expected the operation {expected_status}, got {operation}"
        );
        let expected_failed = if row.fails { targets } else { 0 };
        assert_eq!(
            xml_text(&operation, "FailedStackInstancesCount").as_deref(),
            Some(expected_failed.to_string().as_str()),
            "case {case:?}: expected {expected_failed} failed target(s), got {operation}"
        );
    }
}

#[tokio::test]
async fn an_update_whose_administration_role_is_absent_fails_its_targets_and_still_updates() {
    let case = "an update of a StackSet whose administration role the account does not hold";
    let stack_set = "admin-role-update";
    let role_name = "UpdateAdministrator";
    let router = router();
    // The role EXISTS while the instance is deployed, so the deployment under test is the
    // UPDATE alone.
    create_role(&router, case, role_name).await;
    let arn = role_arn(ACCOUNT_ID, role_name);
    let (status, body) = create_stack_set(
        &router,
        stack_set,
        &[member("AdministrationRoleARN", &arn)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateStackSet to succeed, got {status} {body}"
    );
    let (status, body) = create_stack_instances(&router, stack_set, &[ACCOUNT_ID], &[REGION]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the deployment to be accepted, got {status} {body}"
    );
    let summary = instance_summary(&router, case, stack_set, ACCOUNT_ID, REGION).await;
    assert_eq!(
        xml_text(&summary, "DetailedStatus").as_deref(),
        Some(detailed_status::SUCCEEDED),
        "case {case:?}: expected the first deployment to succeed, got {summary}"
    );
    let deployed_stack = xml_text(&summary, "StackId")
        .unwrap_or_else(|| panic!("case {case:?}: the deployed instance has a stack: {summary}"));

    // The update names an administration role the account does not hold: its redeployment
    // cannot run, so the instance reports that failure and keeps the stack it already has,
    // while the StackSet itself takes the change the request asked for — "even if the
    // StackSet operation created by updating the StackSet fails [...] the StackSet is updated
    // with your changes".
    let absent = role_arn(ACCOUNT_ID, "NeverCreatedAdministrator");
    let (status, body) = call(
        &router,
        "UpdateStackSet",
        &[
            member("StackSetName", stack_set),
            member("UsePreviousTemplate", "true"),
            member("Description", "the revised fleet"),
            member("AdministrationRoleARN", &absent),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update to be accepted, got {status} {body}"
    );
    let operation_id = xml_text(&body, "OperationId")
        .unwrap_or_else(|| panic!("case {case:?}: no OperationId in {body}"));

    let summary = instance_summary(&router, case, stack_set, ACCOUNT_ID, REGION).await;
    let expected_reason = should_have_the_role(ACCOUNT_ID, "NeverCreatedAdministrator");
    assert_eq!(
        xml_text(&summary, "DetailedStatus").as_deref(),
        Some(detailed_status::FAILED),
        "case {case:?}: expected the redeployment to fail, got {summary}"
    );
    assert_eq!(
        xml_text(&summary, "StatusReason").as_deref(),
        Some(expected_reason.as_str()),
        "case {case:?}: expected {expected_reason:?}, got {summary}"
    );
    assert_eq!(
        xml_text(&summary, "StackId").as_deref(),
        Some(deployed_stack.as_str()),
        "case {case:?}: expected the instance to keep the stack it has, got {summary}"
    );
    let operation = settled_operation(&router, case, stack_set, &operation_id).await;
    assert_eq!(
        xml_text(&operation, "Status").as_deref(),
        Some(operation_status::FAILED),
        "case {case:?}: expected the update to conclude FAILED, got {operation}"
    );
    let described = describe_stack_set(&router, case, stack_set).await;
    assert_eq!(
        xml_text(&described, "Description").as_deref(),
        Some("the revised fleet"),
        "case {case:?}: expected the StackSet to carry the change, got {described}"
    );
    assert_eq!(
        xml_text(&described, "AdministrationRoleARN").as_deref(),
        Some(absent.as_str()),
        "case {case:?}: expected the role the update put in force, got {described}"
    );

    // The rule holds for the OTHER call that redeploys a StackSet's instances: an
    // `UpdateStackInstances` of the same instance now runs as the role the StackSet carries,
    // which the account still does not hold, so its target fails for that same reason and
    // the instance keeps its stack.
    let (status, body) = call(
        &router,
        "UpdateStackInstances",
        &[
            member("StackSetName", stack_set),
            member("Accounts.member.1", ACCOUNT_ID),
            member("Regions.member.1", REGION),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the instance update to be accepted, got {status} {body}"
    );
    let operation_id = xml_text(&body, "OperationId")
        .unwrap_or_else(|| panic!("case {case:?}: no OperationId in {body}"));
    let summary = instance_summary(&router, case, stack_set, ACCOUNT_ID, REGION).await;
    assert_eq!(
        xml_text(&summary, "DetailedStatus").as_deref(),
        Some(detailed_status::FAILED),
        "case {case:?}: expected the instance update to fail, got {summary}"
    );
    assert_eq!(
        xml_text(&summary, "StatusReason").as_deref(),
        Some(expected_reason.as_str()),
        "case {case:?}: expected {expected_reason:?}, got {summary}"
    );
    assert_eq!(
        xml_text(&summary, "StackId").as_deref(),
        Some(deployed_stack.as_str()),
        "case {case:?}: expected the instance to keep the stack it has, got {summary}"
    );
    let operation = settled_operation(&router, case, stack_set, &operation_id).await;
    assert_eq!(
        xml_text(&operation, "Status").as_deref(),
        Some(operation_status::FAILED),
        "case {case:?}: expected the instance update to conclude FAILED, got {operation}"
    );
}
