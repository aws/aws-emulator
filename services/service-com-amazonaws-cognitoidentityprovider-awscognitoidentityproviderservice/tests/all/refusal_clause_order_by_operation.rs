// SPDX-License-Identifier: CC0-1.0

//! WHICH operations state a member's `@pattern` clause ahead of the `@length` bounds the same
//! value broke, over the wire, driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: **the order the clauses about ONE member are stated in is a property
//! of the OPERATION that was called TOGETHER WITH the member the clause names — the
//! operation/member pairs whose refusals state the expression ahead of every other
//! requirement on that member keep that order wherever that member sits, and every other pair
//! states the `@length` FLOOR first, the expression second and each remaining requirement
//! behind it.** The same member of the same shape, carrying
//! the same value, therefore earns the two orders on two operations. Which clauses are
//! stated, which member each names, whether each quotes the submitted value and how each
//! requirement is worded are not this rule's: they are the ones every other clause of this
//! service carries (`published_constraint_grammar.rs`,
//! `empty_value_constraint_clause.rs`, `sensitive_member_refusal_values.rs`).
//!
//! The rows span what the rule generalises over: the operation (an add of a resource, an
//! administrative delete, a write of a pool's configuration and an administrative listing),
//! the member and the shape it targets
//! (`ClientId` -> `ClientIdType`, `Username` -> `UsernameType`, an
//! `S3Configuration`'s `BucketArn` -> `S3ArnType`, `PaginationToken` ->
//! `SearchPaginationTokenType`, from
//! `smithy_query(query="shape",shape="ClientIdType,UsernameType,S3ArnType,SearchPaginationTokenType")`), the floor each
//! declares (1 and 3), whether the submitted value is EMPTY or carries text under that floor,
//! which bound the value broke (a floor and a ceiling), where the member sits (a top-level
//! member and a member of a structure inside each of the two positions of a list), whether
//! the clause quotes the value at all, and whether the expression quoted is the modelled text
//! or the one the operation publishes.
//!
//! The boundary tables are the other half: the SAME member carrying the SAME value on an
//! operation whose pair with it states no order of its own is stated floor-first
//! (`refusal_clause_order_floor_first.rs` is that order's own suite), a refusal carrying ONE
//! clause has nothing to order, and a request inside every rule is served and read back.
//!
//! The harness is the one `log_delivery_configuration.rs` builds for this service, reached
//! through the test crate root rather than copied.

use serde_json::{json, Value};

use super::log_delivery_configuration::{
    call, error_code, error_message, ok, pool, read_back, router,
};

/// The error code every refusal of a bad parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// A `UserPoolId` inside `UserPoolIdType`'s `@length` 1..55 and its `^[\w-]+_[0-9a-zA-Z]+$`,
/// carried by every row whose refused member is another one.
const WELL_FORMED_POOL_ID: &str = "us-east-1_examplepool";

/// A `ClientId` inside `ClientIdType`'s `@length` 1..128 and its `^[\w+]+$`.
const WELL_FORMED_CLIENT_ID: &str = "1h57kf5cpq17m0eml12EXAMPLE";

/// The expression a clause about an app client id quotes: `ClientIdType`'s own text without
/// the whole-value anchors.
const CLIENT_ID_EXPRESSION: &str = r"[\w+]+";

/// The expression the administrative delete publishes for a username: the modelled character
/// classes plus tab, newline and carriage return as the escapes the source spells them with,
/// then a space, a no-break space as the character itself, and an ideographic space as an
/// escape again (`published_constraint_grammar.rs` is that rendering's own suite).
const USERNAME_EXPRESSION_PUBLISHED: &str = concat!(
    r"[\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r ",
    "\u{a0}",
    r"\u3000]+"
);

/// The expression every other operation's username clause quotes: `UsernameType`'s own text
/// without the whole-value anchors.
const USERNAME_EXPRESSION_MODELLED: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";

/// A `Username` inside `UsernameType`'s own rules, for the row whose refused member is
/// another one.
const WELL_FORMED_USERNAME: &str = "jane.doe";

/// The expression a clause about a device listing's pagination token quotes:
/// `SearchPaginationTokenType`'s own text without the whole-value anchors.
const NO_WHITESPACE_EXPRESSION: &str = r"[\S]+";

/// An `AccessToken` inside `TokenModelType`'s `^[A-Za-z0-9-_=.]+$`, for the row that pairs
/// the self-service listing with it.
const WELL_FORMED_ACCESS_TOKEN: &str = "header.payload.signature";

/// The expression a clause about an Amazon S3 bucket ARN quotes: `S3ArnType`'s own text
/// without the whole-value anchors.
const BUCKET_ARN_EXPRESSION: &str =
    r"arn:[\w+=/,.@-]+:[\w+=/,.@-]+:::[\w+=/,.@-]+(:[\w+=/,.@-]+)?(:[\w+=/,.@-]+)?";

/// An Amazon S3 bucket ARN inside `S3ArnType`'s own rules, for the row that pairs a malformed
/// one with it.
const WELL_FORMED_BUCKET_ARN: &str = "arn:aws:s3:::cognito-user-pool-logs";

/// The envelope the framework states SEVERAL broken constraints in: the count it announces,
/// and the clauses joined the way it joins them, in the order the called operation states
/// them.
fn validation_errors(clauses: &[String]) -> String {
    format!(
        "{} validation errors detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// The envelope the framework states ONE broken constraint in.
fn one_validation_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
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

/// A `userAuthEvents` log configuration delivering to the Amazon S3 bucket `arn`, which is
/// where a `BucketArn` sits in a request.
fn s3_log_configuration(arn: &str) -> Value {
    json!({
        "LogLevel": "INFO",
        "EventSource": "userAuthEvents",
        "S3Configuration": { "BucketArn": arn },
    })
}

/// One row: a request whose refusal carries clauses about one member, and the whole message
/// those clauses are stated in.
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
async fn a_recorded_operation_states_a_members_expression_ahead_of_its_bounds() {
    // A username past `UsernameType`'s 128-character maximum carrying a control character,
    // which neither the modelled class nor the published one admits: the member breaks its
    // ceiling and its expression at once.
    let over_long_username = format!("jane\u{1}{}", "u".repeat(128));

    refused(vec![
        Row {
            case: "an empty app client id on the add of a further client secret",
            operation: "AddUserPoolClientSecret",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "ClientId": "" }),
            expected: validation_errors(&[
                clause("", "clientId", &must_match(CLIENT_ID_EXPRESSION)),
                clause("", "clientId", &at_least(1)),
            ]),
        },
        Row {
            case: "an empty username on the administrative delete, whose member the model \
                   marks, so neither clause quotes a value",
            operation: "AdminDeleteUser",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "Username": "" }),
            expected: validation_errors(&[
                withheld_clause("username", &must_match(USERNAME_EXPRESSION_PUBLISHED)),
                withheld_clause("username", &at_least(1)),
            ]),
        },
        Row {
            case: "a username past its ceiling on the administrative delete, which is no \
                   empty value at all: the expression leads whichever bound was broken",
            operation: "AdminDeleteUser",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "Username": over_long_username }),
            expected: validation_errors(&[
                withheld_clause("username", &must_match(USERNAME_EXPRESSION_PUBLISHED)),
                withheld_clause("username", &at_most(128)),
            ]),
        },
        Row {
            case: "a bucket ARN carrying text under its floor of three, in the FIRST log \
                   configuration of a write of the pool's log delivery",
            operation: "SetLogDeliveryConfiguration",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "LogConfigurations": [s3_log_configuration("b:")],
            }),
            expected: validation_errors(&[
                clause(
                    "b:",
                    "logConfigurations.1.member.s3Configuration.bucketArn",
                    &must_match(BUCKET_ARN_EXPRESSION),
                ),
                clause(
                    "b:",
                    "logConfigurations.1.member.s3Configuration.bucketArn",
                    &at_least(3),
                ),
            ]),
        },
        Row {
            case: "a one-character bucket ARN in the SECOND log configuration, beside a \
                   well-formed one",
            operation: "SetLogDeliveryConfiguration",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "LogConfigurations": [
                    s3_log_configuration(WELL_FORMED_BUCKET_ARN),
                    s3_log_configuration("a"),
                ],
            }),
            expected: validation_errors(&[
                clause(
                    "a",
                    "logConfigurations.2.member.s3Configuration.bucketArn",
                    &must_match(BUCKET_ARN_EXPRESSION),
                ),
                clause(
                    "a",
                    "logConfigurations.2.member.s3Configuration.bucketArn",
                    &at_least(3),
                ),
            ]),
        },
        Row {
            case: "an empty pagination token on the administrative listing of a user's \
                   devices",
            operation: "AdminListDevices",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "Username": WELL_FORMED_USERNAME,
                "Limit": 5,
                "PaginationToken": "",
            }),
            expected: validation_errors(&[
                clause("", "paginationToken", &must_match(NO_WHITESPACE_EXPRESSION)),
                clause("", "paginationToken", &at_least(1)),
            ]),
        },
    ])
    .await;
}

#[tokio::test]
async fn the_same_member_and_value_on_another_operation_states_its_floor_first() {
    // The order is the OPERATION's: these carry the very same members, targeting the very
    // same shapes, with the very same empty value, and state the floor ahead of the
    // expression.
    refused(vec![
        Row {
            case: "an empty app client id on a read of the app client",
            operation: "DescribeUserPoolClient",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "ClientId": "" }),
            expected: validation_errors(&[
                clause("", "clientId", &at_least(1)),
                clause("", "clientId", &must_match(CLIENT_ID_EXPRESSION)),
            ]),
        },
        Row {
            case: "an empty username on the self-service registration, whose member the \
                   model marks",
            operation: "SignUp",
            body: json!({ "ClientId": WELL_FORMED_CLIENT_ID, "Username": "" }),
            expected: validation_errors(&[
                withheld_clause("username", &at_least(1)),
                withheld_clause("username", &must_match(USERNAME_EXPRESSION_MODELLED)),
            ]),
        },
        Row {
            case: "the same empty pagination token on the self-service listing of the \
                   caller's own devices",
            operation: "ListDevices",
            body: json!({
                "AccessToken": WELL_FORMED_ACCESS_TOKEN,
                "Limit": 5,
                "PaginationToken": "",
            }),
            expected: validation_errors(&[
                clause("", "paginationToken", &at_least(1)),
                clause("", "paginationToken", &must_match(NO_WHITESPACE_EXPRESSION)),
            ]),
        },
    ])
    .await;
}

#[tokio::test]
async fn one_broken_rule_on_a_recorded_operation_is_stated_exactly_as_it_was() {
    // Each of these breaks ONE rule of the refused member, so there is nothing to order: the
    // clause, its member and its requirement are the ones the framework's own walk wrote.
    refused(vec![
        Row {
            case: "an app client id inside both of its bounds and outside its expression, on \
                   the add of a further client secret",
            operation: "AddUserPoolClientSecret",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "ClientId": "not a client id" }),
            expected: one_validation_error(&clause(
                "not a client id",
                "clientId",
                &must_match(CLIENT_ID_EXPRESSION),
            )),
        },
        Row {
            case: "a bucket ARN inside its bounds and outside its expression, on a write of \
                   the pool's log delivery",
            operation: "SetLogDeliveryConfiguration",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "LogConfigurations": [s3_log_configuration("not-an-arn")],
            }),
            expected: one_validation_error(&clause(
                "not-an-arn",
                "logConfigurations.1.member.s3Configuration.bucketArn",
                &must_match(BUCKET_ARN_EXPRESSION),
            )),
        },
    ])
    .await;
}

#[tokio::test]
async fn a_request_inside_every_rule_is_served_and_read_back() {
    let router = router();
    let case = "a Plus pool, whose plan includes every event source";
    let user_pool_id = pool(&router, case, Some("PLUS")).await;

    // The refusals above answer a broken rule and not every request a recorded operation is
    // asked: the same operation, carrying a collection that breaks none of its members'
    // rules, stores it and reports it back.
    ok(
        &router,
        "SetLogDeliveryConfiguration",
        &json!({ "UserPoolId": user_pool_id, "LogConfigurations": [] }),
    )
    .await;
    let configuration = read_back(&router, case, &user_pool_id).await;
    let expected = json!({ "UserPoolId": user_pool_id, "LogConfigurations": [] });
    assert_eq!(
        configuration, expected,
        "case {case:?}: expected {expected}, got {configuration}"
    );
}
