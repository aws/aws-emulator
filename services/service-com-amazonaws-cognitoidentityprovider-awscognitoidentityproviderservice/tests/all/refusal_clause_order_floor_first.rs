// SPDX-License-Identifier: CC0-1.0

//! The ORDER the clauses of one constraint refusal name a member's broken requirements in,
//! over the wire, driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: **a refusal carrying more than one clause about the SAME member
//! states the `@length` FLOOR the value falls short of FIRST, then the `@pattern` expression
//! it does not match, then every other requirement** — the order every member of every
//! operation of this endpoint takes but the few whose own refusals are recorded the other way
//! round, which are
//! `refusal_clause_order_by_operation.rs`'s rows. Which clauses are stated, which member each
//! names, whether
//! each quotes the submitted value and how each requirement is worded are not this rule's:
//! they are the ones every other clause of this service carries
//! (`empty_value_constraint_clause.rs`, `sensitive_member_refusal_values.rs`,
//! `published_constraint_grammar.rs`).
//!
//! The rows span what the rule generalises over: the member and the shape it targets
//! (`GroupName` -> `GroupNameType`, `JobId` -> `UserImportJobIdType`, `EmailSubject` ->
//! `EmailVerificationSubjectType`, a schema attribute's `Name` -> `CustomAttributeNameType`,
//! `Code` -> `ConfirmationCodeType`, `PaginationToken` -> `PaginationKeyType`, `PoolName` ->
//! `UserPoolNameType`, `SmsVerificationMessage` -> `SmsVerificationMessageType`,
//! `SecretHash` -> `SecretHashType`, from
//! `smithy_query(query="shape",shape="GroupNameType,UserImportJobIdType,\
//! EmailVerificationSubjectType,CustomAttributeNameType,ConfirmationCodeType,\
//! PaginationKeyType,UserPoolNameType,SmsVerificationMessageType,SecretHashType")`), the
//! floor each declares
//! (1 and 6), whether the submitted value is EMPTY or carries text under that floor, where
//! the member sits (a top-level member, a member of a nested structure, and a member inside
//! the second element of a list), the operation carrying it (a read, a delete, a create, an
//! update, a listing and a verification), and whether the clause quotes the value at all.
//!
//! The boundary table is the other half: the floor is the ONE requirement lifted ahead of the
//! expression, so a value past its `@length` CEILING and outside its expression is still
//! stated the other way round (`clause_order_states_the_expression_first.rs` is that half's
//! own suite), and a request inside every rule is served and read back unchanged. No row here
//! is one of the operation/member pairs that state the expression first
//! (`refusal_clause_order_by_operation.rs`).
//!
//! The harness is the one `log_delivery_configuration.rs` builds for this service, reached
//! through the test crate root rather than copied.

use serde_json::{json, Value};

use super::log_delivery_configuration::{call, error_code, error_message, ok, router};

/// The error code every refusal of a bad parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// A `UserPoolId` inside `UserPoolIdType`'s `@length` 1..55 and its `^[\w-]+_[0-9a-zA-Z]+$`,
/// carried by every row whose refused member is another one.
const WELL_FORMED_POOL_ID: &str = "us-east-1_examplepool";

/// An `AccessToken` inside `TokenModelType`'s `^[A-Za-z0-9-_=.]+$`.
const WELL_FORMED_ACCESS_TOKEN: &str = "header.payload.signature";

/// A `ClientId` inside `ClientIdType`'s `@length` 1..128 and its `^[\w+]+$`.
const WELL_FORMED_CLIENT_ID: &str = "1h57kf5cpq17m0eml12EXAMPLE";

/// A `Username` inside `UsernameType`'s own rules.
const WELL_FORMED_USERNAME: &str = "jane.doe";

/// The expression `GroupNameType` and `CustomAttributeNameType` declare, as a clause of this
/// service quotes one: the modelled text without the whole-value anchors.
const NAME_EXPRESSION: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";

/// The expression `EmailVerificationSubjectType` declares, quoted the same way.
const EMAIL_SUBJECT_EXPRESSION: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}\s]+";

/// The expression `UserImportJobIdType` declares, quoted the same way.
const JOB_ID_EXPRESSION: &str = "import-[0-9a-zA-Z-]+";

/// The expression `ConfirmationCodeType` and `PaginationKeyType` declare, quoted the same
/// way.
const NO_WHITESPACE_EXPRESSION: &str = r"[\S]+";

/// The expression `UserPoolNameType` declares, quoted the same way.
const POOL_NAME_EXPRESSION: &str = r"[\w\s+=,.@-]+";

/// The expression `SmsVerificationMessageType` declares, which the model writes with no
/// whole-value anchors to drop.
const SMS_MESSAGE_EXPRESSION: &str = r"\{####\}";

/// The expression `SecretHashType` declares, quoted the same way.
const SECRET_HASH_EXPRESSION: &str = r"[\w+=/]+";

/// The envelope the framework states SEVERAL broken constraints in: the count it announces,
/// and the clauses joined the way it joins them, in the order this endpoint states them.
fn validation_errors(clauses: &[String]) -> String {
    format!(
        "{} validation errors detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// The clause a refused member earns: the value the request carried, the member, the
/// requirement.
fn clause(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The clause a refused member whose value this service WITHHOLDS earns: the member and the
/// requirement, and no value at all.
fn withheld_clause(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement half of a `@pattern` clause.
fn must_match(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The requirement half of a length MINIMUM clause.
fn at_least(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// The requirement half of a length MAXIMUM clause.
fn at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// One row: a request whose refusal carries two clauses about one member, and the whole
/// message those clauses are stated in.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    expected: String,
}

/// Drive each row through the router and hold its refusal to the whole message it states.
async fn refused(rows: Vec<Row>) {
    let router = router();
    for row in rows {
        let (status, payload) = call(&router, row.operation, &row.body).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, INVALID_PARAMETER),
            "case {:?}: expected a 400 {INVALID_PARAMETER}, got {status} with {payload}",
            row.case
        );
        let message = error_message(&payload);
        assert_eq!(
            message, row.expected,
            "case {:?}: expected {:?}, got {message:?}",
            row.case, row.expected
        );
    }
}

#[tokio::test]
async fn a_members_length_floor_clause_precedes_the_expression_it_also_broke() {
    refused(vec![
        Row {
            case: "a group name submitted empty on the delete of one group",
            operation: "DeleteGroup",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "GroupName": "" }),
            expected: validation_errors(&[
                clause("", "groupName", &at_least(1)),
                clause("", "groupName", &must_match(NAME_EXPRESSION)),
            ]),
        },
        Row {
            case: "an import job id submitted empty on a read of one job",
            operation: "DescribeUserImportJob",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "JobId": "" }),
            expected: validation_errors(&[
                clause("", "jobId", &at_least(1)),
                clause("", "jobId", &must_match(JOB_ID_EXPRESSION)),
            ]),
        },
        Row {
            case: "a verification email subject submitted empty inside the message template \
                   of a create",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "clause-order-pool",
                "VerificationMessageTemplate": { "EmailSubject": "" },
            }),
            expected: validation_errors(&[
                clause(
                    "",
                    "verificationMessageTemplate.emailSubject",
                    &at_least(1),
                ),
                clause(
                    "",
                    "verificationMessageTemplate.emailSubject",
                    &must_match(EMAIL_SUBJECT_EXPRESSION),
                ),
            ]),
        },
        Row {
            case: "a schema attribute name submitted empty in the SECOND declared attribute",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "clause-order-pool",
                "Schema": [
                    { "Name": "department", "AttributeDataType": "String" },
                    { "Name": "", "AttributeDataType": "String" },
                ],
            }),
            expected: validation_errors(&[
                clause("", "schema.2.member.name", &at_least(1)),
                clause("", "schema.2.member.name", &must_match(NAME_EXPRESSION)),
            ]),
        },
        Row {
            case: "a confirmation code submitted empty on the verification of an attribute, \
                   beside a well-formed token",
            operation: "VerifyUserAttribute",
            body: json!({
                "AccessToken": WELL_FORMED_ACCESS_TOKEN,
                "AttributeName": "email",
                "Code": "",
            }),
            expected: validation_errors(&[
                clause("", "code", &at_least(1)),
                clause("", "code", &must_match(NO_WHITESPACE_EXPRESSION)),
            ]),
        },
        Row {
            case: "a pagination token submitted empty on a listing of import jobs",
            operation: "ListUserImportJobs",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "MaxResults": 10,
                "PaginationToken": "",
            }),
            expected: validation_errors(&[
                clause("", "paginationToken", &at_least(1)),
                clause("", "paginationToken", &must_match(NO_WHITESPACE_EXPRESSION)),
            ]),
        },
        Row {
            case: "a pool name submitted empty on the update of a pool",
            operation: "UpdateUserPool",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "PoolName": "" }),
            expected: validation_errors(&[
                clause("", "poolName", &at_least(1)),
                clause("", "poolName", &must_match(POOL_NAME_EXPRESSION)),
            ]),
        },
        Row {
            case: "an SMS verification message carrying TEXT under its floor of six, which is \
                   no empty value at all",
            operation: "UpdateUserPool",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "SmsVerificationMessage": "code" }),
            expected: validation_errors(&[
                clause("code", "smsVerificationMessage", &at_least(6)),
                clause(
                    "code",
                    "smsVerificationMessage",
                    &must_match(SMS_MESSAGE_EXPRESSION),
                ),
            ]),
        },
        Row {
            case: "a secret hash submitted empty on a registration, whose member the model \
                   marks, so neither of its clauses quotes a value",
            operation: "SignUp",
            body: json!({
                "ClientId": WELL_FORMED_CLIENT_ID,
                "Username": WELL_FORMED_USERNAME,
                "SecretHash": "",
            }),
            expected: validation_errors(&[
                withheld_clause("secretHash", &at_least(1)),
                withheld_clause("secretHash", &must_match(SECRET_HASH_EXPRESSION)),
            ]),
        },
    ])
    .await;
}

#[tokio::test]
async fn every_requirement_other_than_the_floor_stays_behind_the_expression() {
    // A value past a `@length` CEILING is the other direction of the same member's bound,
    // and it is stated BEHIND the expression: the lift is the floor's alone.
    let over_long_group_name = format!("the group {}", "g".repeat(120));
    // A control character no class of the subject's expression admits — not a letter, mark,
    // symbol, number or punctuation, and no whitespace either.
    let over_long_subject = format!("Verify\u{1}{}", "s".repeat(140));

    refused(vec![
        Row {
            case: "a group name past its ceiling and outside its expression",
            operation: "DeleteGroup",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "GroupName": over_long_group_name.clone(),
            }),
            expected: validation_errors(&[
                clause(
                    &over_long_group_name,
                    "groupName",
                    &must_match(NAME_EXPRESSION),
                ),
                clause(&over_long_group_name, "groupName", &at_most(128)),
            ]),
        },
        Row {
            case: "a verification email subject past its ceiling and outside its expression",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "clause-order-pool",
                "VerificationMessageTemplate": { "EmailSubject": over_long_subject.clone() },
            }),
            expected: validation_errors(&[
                clause(
                    &over_long_subject,
                    "verificationMessageTemplate.emailSubject",
                    &must_match(EMAIL_SUBJECT_EXPRESSION),
                ),
                clause(
                    &over_long_subject,
                    "verificationMessageTemplate.emailSubject",
                    &at_most(140),
                ),
            ]),
        },
    ])
    .await;
}

#[tokio::test]
async fn a_request_inside_every_rule_is_served_and_read_back() {
    let router = router();

    // The refusals above answer a broken rule and not every request: the same members, with
    // values inside both their floor and their expression, are stored and reported back.
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "clause-order-pool",
            "SmsVerificationMessage": "Your code is {####}",
            "VerificationMessageTemplate": { "EmailSubject": "Verify your email" },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string();

    let described = ok(
        &router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    for (case, pointer, expected) in [
        (
            "the SMS verification message the create carried",
            "/UserPool/SmsVerificationMessage",
            json!("Your code is {####}"),
        ),
        (
            "the email subject the create carried",
            "/UserPool/VerificationMessageTemplate/EmailSubject",
            json!("Verify your email"),
        ),
    ] {
        let actual = described.pointer(pointer).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?} in {described}"
        );
    }
}
