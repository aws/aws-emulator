// SPDX-License-Identifier: CC0-1.0

//! How the operations that take ONE `GroupId` refuse a value that is not a security group id —
//! over the wire the service speaks (`ec2Query`, answered with XML).
//!
//! THE RULE UNDER TEST: a value a request states for a resource-id member that is not an id of
//! that resource names no resource in ANY account, so it is refused as a MALFORMED id before
//! the store is searched for one — never as a resource that does not exist, which would send a
//! client that retries or creates on "not found" round a loop it can never leave. The code is
//! the kind's own `InvalidGroupId.Malformed`, and WHICH of the two sentences it carries follows
//! the reading the value failed: a value in the PRINTED shape of a group id (the prefix, one of
//! the two widths EC2 prints, EC2's id alphabet) is one the service read and could not resolve,
//! so it is refused with `The security-group ID '<id>' is malformed`; a value outside that
//! shape is one the request boundary could not read at all, `Invalid id: "<id>"`.
//!
//! The refusal is answered by the resolver every operation that takes the member reads it
//! through, so the rows below span the operations that read one — the delete, the authorize and
//! the revoke — and, for the delete, the state the refusal left behind: the group the account
//! holds is still there.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// EC2's code for a value that is not a security group id.
const INVALID_GROUP_ID_MALFORMED: &str = "InvalidGroupId.Malformed";

/// One form field.
fn p(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One `action` call carrying `params`.
async fn call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One call that must be served, as its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {action} to be served, got {status} with body {body}"
    );
    body
}

/// The service's own sentence for a value it read as this kind's id and could not resolve.
fn service_sentence(group_id: &str) -> String {
    format!("The security-group ID '{group_id}' is malformed")
}

/// The request boundary's sentence for a value it could not read as an id at all.
fn boundary_sentence(group_id: &str) -> String {
    format!("Invalid id: \"{group_id}\"")
}

/// The values that are not security group ids, each with the sentence its reading earns: the
/// first rows are in the PRINTED shape of a group id — the two widths EC2 prints, written in
/// EC2's id alphabet rather than in hexadecimal — and the rest are outside that shape (the
/// prefix alone, a width EC2 never prints, another resource's prefix, no prefix at all, a
/// value carrying an upper-case letter, a value carrying a character no id carries).
fn unreadable_group_ids() -> Vec<(String, String, String)> {
    let rows: &[(&str, &str, bool)] = &[
        ("a long value of letters", "sg-zzzzzzzzzzzzzzzzz", true),
        ("another long value of letters", "sg-qqqqqqqqqqqqqqqqq", true),
        ("a long value mixing letters and digits", "sg-0a1b2c3d4e5f6g7h8", true),
        ("a short value of letters", "sg-zzzzzzzz", true),
        ("the prefix with no digits", "sg-", false),
        ("a width EC2 never prints", "sg-0a1b2c", false),
        ("another resource's id", "vpc-0a1b2c3d4e5f60718", false),
        ("no prefix at all", "not-a-group-id", false),
        ("a character no id carries", "sg-0a1b2c3d4e5f6071!", false),
    ];
    rows.iter()
        .map(|(label, value, in_the_printed_shape)| {
            let message = match in_the_printed_shape {
                true => service_sentence(value),
                false => boundary_sentence(value),
            };
            ((*label).to_string(), (*value).to_string(), message)
        })
        .collect()
}

/// Assert `action` refuses `group_id` as a malformed id carrying `message`.
async fn assert_malformed(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
    message: &str,
) {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_GROUP_ID_MALFORMED,
        "case {case:?}: expected {INVALID_GROUP_ID_MALFORMED}, got {body}"
    );
    assert_eq!(
        error_message(&body),
        message,
        "case {case:?}: expected {message:?}, got {:?}",
        error_message(&body)
    );
}

/// RULE: every operation that takes one `GroupId` refuses a value that is not a group id as a
/// MALFORMED id, in the sentence the reading it failed earns — never as a group that does not
/// exist.
#[tokio::test]
async fn a_group_id_that_is_no_group_id_is_malformed_on_every_operation_that_reads_one() {
    let (router, _engine) = super::ec2_query::emulator();

    // (the operation, the members it needs beside the group id)
    let operations: &[(&str, &[(&str, &str)])] = &[
        ("DeleteSecurityGroup", &[]),
        (
            "AuthorizeSecurityGroupIngress",
            &[
                ("IpProtocol", "tcp"),
                ("FromPort", "22"),
                ("ToPort", "22"),
                ("CidrIp", "10.0.0.0/16"),
            ],
        ),
        (
            "RevokeSecurityGroupIngress",
            &[
                ("IpProtocol", "tcp"),
                ("FromPort", "22"),
                ("ToPort", "22"),
                ("CidrIp", "10.0.0.0/16"),
            ],
        ),
    ];

    for (action, required) in operations {
        for (label, group_id, message) in unreadable_group_ids() {
            let case = format!("{action} with {label}");
            let mut params: Vec<(String, String)> =
                required.iter().map(|(name, value)| p(name, value)).collect();
            params.push(p("GroupId", &group_id));
            assert_malformed(&router, &case, action, &params, &message).await;
        }
    }
}

/// RULE: the refusal happens BEFORE the store is searched, so nothing it would have acted on
/// changes — the account's own group is still there to be read and still holds the rules it
/// held.
#[tokio::test]
async fn the_group_the_account_holds_survives_a_malformed_delete() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "a group the account holds";
    let vpc = ok(
        &router,
        case,
        "CreateVpc",
        &[p("CidrBlock", "10.57.0.0/16")],
    )
    .await;
    let vpc_id =
        element(&vpc, "vpcId").unwrap_or_else(|| panic!("case {case:?}: no vpcId in {vpc}"));
    let created = ok(
        &router,
        case,
        "CreateSecurityGroup",
        &[
            p("GroupName", "survivor"),
            p("GroupDescription", "a group a malformed delete must not touch"),
            p("VpcId", &vpc_id),
        ],
    )
    .await;
    let group_id = element(&created, "groupId")
        .unwrap_or_else(|| panic!("case {case:?}: no groupId in {created}"));

    for (label, malformed, message) in unreadable_group_ids() {
        let case = format!("deleting {label}");
        assert_malformed(
            &router,
            &case,
            "DeleteSecurityGroup",
            &[p("GroupId", &malformed)],
            &message,
        )
        .await;

        // The group the account holds is still readable, by the id it was minted with.
        let described = ok(
            &router,
            &case,
            "DescribeSecurityGroups",
            &[p("GroupId.1", &group_id)],
        )
        .await;
        assert!(
            described.contains(&group_id),
            "case {case:?}: expected the group {group_id} to survive, got {described}"
        );
    }

    // And the id that IS a group id still deletes it, so the refusals above are about the
    // values and not about the operation.
    let (status, deleted) = call(&router, "DeleteSecurityGroup", &[p("GroupId", &group_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the group's own id to delete it, got {status} with body {deleted}"
    );
}

/// RULE: a well-formed id the account holds no group for is a group that does not EXIST — the
/// other half of the classification, which is what keeps the malformed refusal from being a
/// blanket answer for everything a lookup cannot resolve.
#[tokio::test]
async fn a_readable_group_id_the_account_holds_nothing_under_is_not_found() {
    let (router, _engine) = super::ec2_query::emulator();

    // The SHORT printed form, which carries no identifier to decode, so it is read and looked
    // up rather than refused for its form.
    let absent = "sg-9f8e7d6c";
    let (status, body) = call(&router, "DeleteSecurityGroup", &[p("GroupId", absent)]).await;
    let case = "a readable group id no group has";
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidGroup.NotFound",
        "case {case:?}: expected the not-found class, got {body}"
    );
    assert_eq!(
        error_message(&body),
        format!("The security group '{absent}' does not exist"),
        "case {case:?}: expected EC2's not-found sentence, got {:?}",
        error_message(&body)
    );
}
