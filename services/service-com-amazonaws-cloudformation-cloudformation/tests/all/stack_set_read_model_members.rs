// SPDX-License-Identifier: CC0-1.0

//! The members a StackSet READ MODEL reports, end to end over the awsQuery wire.
//!
//! The rule every case here holds the service to: **a StackSet read reports the members the
//! service always reports, with a value the record has none of reported EMPTY rather than
//! left out** — which is what the recorded responses of these reads carry:
//!
//! * `DescribeStackSet` reports `Regions`, `Capabilities`, `Parameters` and
//!   `OrganizationalUnitIds` as empty lists for a StackSet that carries no entry, and
//!   `AdministrationRoleARN` as the role its deployments run as;
//! * `DescribeStackSetOperation` and the `ListStackSetOperations` summaries report
//!   `AdministrationRoleARN`, `OperationPreferences` — with the empty `RegionOrder` of an
//!   operation whose request asked for no particular order — and
//!   `StatusDetails.TotalAccountsCount`, which is 0 for an operation that targeted no
//!   account;
//! * a `ListStackInstances` summary reports `OrganizationalUnitId`, empty for an instance
//!   deployed with self-managed permissions, which target no organizational unit.
//!
//! The rows span the class the rule generalises over: a StackSet carrying none of those
//! values, one carrying capabilities, parameters, a role of its own and instances in two
//! Regions, and — seeded, since no wire call of this emulator deploys to an organization yet
//! — one whose instance belongs to an organizational unit. So each list is asserted both
//! empty and populated, and each scalar both at its default and as the request stated it.
//!
//! Every call goes through the real request path (form-encoded body in, XML envelope out), so
//! what is asserted is what a client sees.

use service_com_amazonaws_cloudformation_cloudformation::state::stack_sets::{
    permission_model, StoredStackInstance, StoredStackSet,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, member, router, router_with_engine, store, xml_blocks, xml_text, REGION,
    SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::{iam, list_members, ACCOUNT_ID};

/// A template declaring one parameter with a `Default` and one topic, so a StackSet created
/// from it carries `Parameters` and its instances really deploy something.
const PARAMETERISED_TEMPLATE: &str = concat!(
    r#"{"Parameters":{"Stage":{"Type":"String","Default":"dev"}},"#,
    r#""Resources":{"Topic":{"Type":"AWS::SNS::Topic","#,
    r#""Properties":{"DisplayName":"read-model"}}}}"#
);

/// A template with no parameters at all.
const PLAIN_TEMPLATE: &str =
    r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic","Properties":{"DisplayName":"plain"}}}}"#;

/// A target Region beside [`REGION`].
const WEST: &str = "us-west-2";

/// An `OrganizationalUnitId`,
/// `@pattern("^(ou-[a-z0-9]{4,32}-[a-z0-9]{8,32}|r-[a-z0-9]{4,32})$")`.
const ORGANIZATIONAL_UNIT: &str = "ou-abcd-12345678";

/// The documented default administration role of a self-managed StackSet, spelled out here
/// rather than read from the crate: the role is the requirement.
const DEFAULT_ADMIN_ROLE_ARN: &str =
    "arn:aws:iam::000000000000:role/AWSCloudFormationStackSetAdministrationRole";

/// A trust policy that lets CloudFormation assume the role carrying it.
const TRUSTS_CLOUDFORMATION: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","#,
    r#""Principal":{"Service":"cloudformation.amazonaws.com"},"#,
    r#""Action":"sts:AssumeRole"}]}"#
);

/// One row: the StackSet to create, how to deploy it, and what the reads must then report.
struct Row {
    case: &'static str,
    stack_set: &'static str,
    /// The `CreateStackSet` members beyond `StackSetName` and `TemplateBody`.
    create: Vec<(String, String)>,
    template: &'static str,
    /// The accounts and Regions the row deploys to: its targets are the product.
    accounts: &'static [&'static str],
    regions: &'static [&'static str],
    /// The `RegionOrder` the deployment's `OperationPreferences` ask for.
    region_order: &'static [&'static str],
    /// `AdministrationRoleARN` every read of this StackSet and of its operations reports.
    administration_role_arn: &'static str,
    /// The role name the row creates in IAM first, where it names a role of its own: a
    /// deployment runs as a role the administrator account really holds
    /// (`stack_set_administration_role.rs` is the suite that pins what happens when it does
    /// not).
    creates_role: Option<&'static str>,
    capabilities: &'static [&'static str],
    parameter_keys: &'static [&'static str],
    /// The Regions the StackSet reports being deployed in, in first-seen order.
    deployed_regions: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a StackSet carrying none of the values these reads report",
            stack_set: "members-minimal",
            create: vec![],
            template: PLAIN_TEMPLATE,
            accounts: &[],
            regions: &[],
            region_order: &[],
            administration_role_arn: DEFAULT_ADMIN_ROLE_ARN,
            creates_role: None,
            capabilities: &[],
            parameter_keys: &[],
            deployed_regions: &[],
        },
        Row {
            case: "a StackSet with capabilities, parameters, a role of its own and two Regions",
            stack_set: "members-populated",
            create: vec![
                member("Capabilities.member.1", "CAPABILITY_IAM"),
                member(
                    "AdministrationRoleARN",
                    "arn:aws:iam::000000000000:role/Fleet",
                ),
            ],
            template: PARAMETERISED_TEMPLATE,
            accounts: &[ACCOUNT_ID],
            regions: &[REGION, WEST],
            region_order: &[WEST, REGION],
            administration_role_arn: "arn:aws:iam::000000000000:role/Fleet",
            creates_role: Some("Fleet"),
            capabilities: &["CAPABILITY_IAM"],
            parameter_keys: &["Stage"],
            deployed_regions: &[REGION, WEST],
        },
    ]
}

/// The entries one list member of a response carries, as text.
fn entries(body: &str, tag: &str) -> Vec<String> {
    list_members(body, tag)
        .iter()
        .map(|entry| entry.trim().to_string())
        .collect()
}

/// `DescribeStackSetOperation` for one operation, once it has reached a terminal status.
///
/// An operation's conclusion is due at an instant this service records, so what this waits
/// for is that conclusion appearing — never a span of time
/// ([`crate::harness::SETTLE_DEADLINE`] is the generous ceiling that calls it stuck).
async fn settled_operation(
    router: &MultiServiceRouter,
    case: &str,
    stack_set_name: &str,
    operation_id: &str,
) -> String {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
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
        let reported = xml_text(&body, "Status").unwrap_or_default();
        if !service_com_amazonaws_cloudformation_cloudformation::state::stack_sets::operation_status::is_in_flight(&reported)
        {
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

/// What one operation read must report: which operation it is, the role it ran under, its
/// preferences' Region order and the accounts it targeted.
struct OperationExpectation<'a> {
    case: &'a str,
    /// Which operation of the row this is, named in every assertion it makes.
    which: &'a str,
    stack_set: &'a str,
    operation_id: &'a str,
    administration_role_arn: &'a str,
    region_order: &'a [&'a str],
    accounts: usize,
}

/// Assert the three members every read of a StackSet operation reports, on the detailed read
/// and on the summary alike.
async fn assert_operation_members(
    router: &MultiServiceRouter,
    expected: &OperationExpectation<'_>,
) {
    let OperationExpectation {
        case,
        which,
        stack_set,
        operation_id,
        administration_role_arn,
        region_order,
        accounts,
    } = *expected;
    let expected_order: Vec<String> = region_order
        .iter()
        .map(|region| region.to_string())
        .collect();
    let operation = settled_operation(router, case, stack_set, operation_id).await;
    assert_eq!(
        xml_text(&operation, "AdministrationRoleARN").as_deref(),
        Some(administration_role_arn),
        "case {case:?}/{which}: expected the role the operation ran under, got {operation}"
    );
    assert!(
        !xml_blocks(&operation, "OperationPreferences").is_empty(),
        "case {case:?}/{which}: expected OperationPreferences, got {operation}"
    );
    assert_eq!(
        entries(&operation, "RegionOrder"),
        expected_order,
        "case {case:?}/{which}: expected the Region order it ran in, got {operation}"
    );
    assert_eq!(
        xml_text(&operation, "TotalAccountsCount").as_deref(),
        Some(accounts.to_string().as_str()),
        "case {case:?}/{which}: expected {accounts} targeted account(s), got {operation}"
    );

    // The summary read reports the same three members off the same record.
    let (status, listed) = call(
        router,
        "ListStackSetOperations",
        &[member("StackSetName", stack_set)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}/{which}: expected the operations to be listed, got {status} {listed}"
    );
    let summary = list_members(&listed, "Summaries")
        .into_iter()
        .find(|entry| xml_text(entry, "OperationId").as_deref() == Some(operation_id))
        .unwrap_or_else(|| {
            panic!("case {case:?}/{which}: expected a summary for {operation_id}, got {listed}")
        });
    assert!(
        !xml_blocks(&summary, "OperationPreferences").is_empty(),
        "case {case:?}/{which}: expected the summary's preferences, got {summary}"
    );
    assert_eq!(
        entries(&summary, "RegionOrder"),
        expected_order,
        "case {case:?}/{which}: expected the summary's Region order, got {summary}"
    );
    assert_eq!(
        xml_text(&summary, "TotalAccountsCount").as_deref(),
        Some(accounts.to_string().as_str()),
        "case {case:?}/{which}: expected the summary's account total, got {summary}"
    );
}

#[tokio::test]
async fn every_stack_set_read_reports_the_members_it_always_reports() {
    for row in rows() {
        let case = row.case;
        let router = router();
        if let Some(role_name) = row.creates_role {
            let (status, created) = iam(
                &router,
                "CreateRole",
                &[
                    ("RoleName", role_name),
                    ("AssumeRolePolicyDocument", TRUSTS_CLOUDFORMATION),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected CreateRole to persist the role, got {status} {created}"
            );
        }
        let mut create = vec![
            member("StackSetName", row.stack_set),
            member("TemplateBody", row.template),
        ];
        create.extend(row.create.clone());
        let (status, body) = call(&router, "CreateStackSet", &create).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateStackSet to succeed, got {status} {body}"
        );

        // The deployment, where the row has one, and the Region order its preferences ask
        // for. Its conclusion is waited for before the update below, since a StackSet
        // performs "one operation at a time in request order".
        if !row.regions.is_empty() {
            let mut members = vec![member("StackSetName", row.stack_set)];
            for (index, account) in row.accounts.iter().enumerate() {
                members.push(member(&format!("Accounts.member.{}", index + 1), account));
            }
            for (index, region) in row.regions.iter().enumerate() {
                members.push(member(&format!("Regions.member.{}", index + 1), region));
            }
            for (index, region) in row.region_order.iter().enumerate() {
                members.push(member(
                    &format!("OperationPreferences.RegionOrder.member.{}", index + 1),
                    region,
                ));
            }
            let (status, body) = call(&router, "CreateStackInstances", &members).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the deployment to be accepted, got {status} {body}"
            );
            let id = xml_text(&body, "OperationId")
                .unwrap_or_else(|| panic!("case {case:?}: no OperationId in {body}"));
            assert_operation_members(
                &router,
                &OperationExpectation {
                    case,
                    which: "the deployment",
                    stack_set: row.stack_set,
                    operation_id: &id,
                    administration_role_arn: row.administration_role_arn,
                    region_order: row.region_order,
                    accounts: row.accounts.len(),
                },
            )
            .await;
        }

        // An UPDATE of the StackSet alone, which rolls over the instances it holds — none at
        // all for a StackSet with no instance, whose `TotalAccountsCount` is then 0 — with
        // preferences carrying nothing but the empty Region order.
        let (status, body) = call(
            &router,
            "UpdateStackSet",
            &[
                member("StackSetName", row.stack_set),
                member("UsePreviousTemplate", "true"),
                member("Description", "members under test"),
                member("OperationId", "membersUpdate-1"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be accepted, got {status} {body}"
        );
        assert_operation_members(
            &router,
            &OperationExpectation {
                case,
                which: "the update",
                stack_set: row.stack_set,
                operation_id: "membersUpdate-1",
                administration_role_arn: row.administration_role_arn,
                region_order: &[],
                accounts: row.accounts.len(),
            },
        )
        .await;

        // `DescribeStackSet`: the five members every read of a StackSet reports.
        let (status, described) = call(
            &router,
            "DescribeStackSet",
            &[member("StackSetName", row.stack_set)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the StackSet to be described, got {status} {described}"
        );
        assert_eq!(
            xml_text(&described, "AdministrationRoleARN").as_deref(),
            Some(row.administration_role_arn),
            "case {case:?}: expected the administration role in force, got {described}"
        );
        for (tag, expected) in [
            ("Capabilities", row.capabilities),
            ("Regions", row.deployed_regions),
        ] {
            assert!(
                !xml_blocks(&described, tag).is_empty(),
                "case {case:?}: expected {tag} to be reported, got {described}"
            );
            let reported = entries(&described, tag);
            let expected: Vec<String> =
                expected.iter().map(|entry| entry.to_string()).collect();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {tag} {expected:?}, got {reported:?} in {described}"
            );
        }
        // A self-managed StackSet's instances belong to no organizational unit, so the list
        // is reported EMPTY rather than left out.
        assert_eq!(
            xml_blocks(&described, "OrganizationalUnitIds"),
            vec![String::new()],
            "case {case:?}: expected an empty OrganizationalUnitIds, got {described}"
        );
        assert!(
            !xml_blocks(&described, "Parameters").is_empty(),
            "case {case:?}: expected Parameters to be reported, got {described}"
        );
        let parameter_keys: Vec<String> = list_members(&described, "Parameters")
            .iter()
            .filter_map(|entry| xml_text(entry, "ParameterKey"))
            .collect();
        let expected_keys: Vec<String> = row
            .parameter_keys
            .iter()
            .map(|key| key.to_string())
            .collect();
        assert_eq!(
            parameter_keys, expected_keys,
            "case {case:?}: expected the parameters in force, got {described}"
        );

        // The INSTANCE summaries: every one reports an `OrganizationalUnitId`, which is the
        // empty id of a self-managed deployment.
        if !row.regions.is_empty() {
            let (status, listed) = call(
                &router,
                "ListStackInstances",
                &[member("StackSetName", row.stack_set)],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the instances to be listed, got {status} {listed}"
            );
            let summaries = list_members(&listed, "Summaries");
            assert_eq!(
                summaries.len(),
                row.accounts.len() * row.regions.len(),
                "case {case:?}: expected one summary per target, got {listed}"
            );
            for summary in &summaries {
                assert_eq!(
                    xml_text(summary, "OrganizationalUnitId").as_deref(),
                    Some(""),
                    "case {case:?}: expected an empty OrganizationalUnitId, got {summary}"
                );
            }
        }
    }
}

#[tokio::test]
async fn an_instance_of_an_organizational_unit_reports_the_unit_it_belongs_to() {
    const STACK_SET: &str = "members-service-managed";
    let case = "a service-managed StackSet whose instance belongs to an organizational unit";
    let (router, engine) = router_with_engine();
    {
        let state = store(&engine);
        let mut held = state.lock();
        let mut seeded = StoredStackSet::new(STACK_SET, REGION);
        seeded.permission_model = permission_model::SERVICE_MANAGED.to_string();
        seeded.template_body = Some(PLAIN_TEMPLATE.to_string());
        let mut instance = StoredStackInstance::new(ACCOUNT_ID, REGION, "seeded-1");
        instance.organizational_unit_id = Some(ORGANIZATIONAL_UNIT.to_string());
        seeded.record_instance(instance);
        held.record_stack_set(seeded);
    }

    let (status, described) = call(
        &router,
        "DescribeStackSet",
        &[member("StackSetName", STACK_SET)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the StackSet to be described, got {status} {described}"
    );
    assert_eq!(
        entries(&described, "OrganizationalUnitIds"),
        vec![ORGANIZATIONAL_UNIT.to_string()],
        "case {case:?}: expected the unit its instance belongs to, got {described}"
    );
    assert_eq!(
        entries(&described, "Regions"),
        vec![REGION.to_string()],
        "case {case:?}: expected the Region it is deployed in, got {described}"
    );
    // "StackSets automatically creates the IAM roles required to deploy": a service-managed
    // StackSet that named no administration role reports none.
    assert_eq!(
        xml_text(&described, "AdministrationRoleARN"),
        None,
        "case {case:?}: expected no administration role, got {described}"
    );

    let (status, listed) = call(
        &router,
        "ListStackInstances",
        &[member("StackSetName", STACK_SET)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the instances to be listed, got {status} {listed}"
    );
    assert_eq!(
        xml_text(&listed, "OrganizationalUnitId").as_deref(),
        Some(ORGANIZATIONAL_UNIT),
        "case {case:?}: expected the instance's own unit, got {listed}"
    );
}
