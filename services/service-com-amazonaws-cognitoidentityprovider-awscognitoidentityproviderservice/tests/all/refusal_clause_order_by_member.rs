// SPDX-License-Identifier: CC0-1.0

//! WHICH member of which operation states its `@pattern` clause ahead of the `@length` bounds
//! the same value broke, over the wire, driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: **the order the clauses about ONE member are stated in is a property
//! of the OPERATION that was called TOGETHER WITH the member the clause names — the
//! operation/member pairs whose refusals state the expression ahead of every other requirement
//! on that member keep that order wherever in the request that member sits, and every other
//! pair states the `@length` FLOOR first, the expression second and each remaining requirement
//! behind it.** So the SAME member of the SAME shape carrying the SAME value earns the two
//! orders on two operations, and two members of ONE operation earn the two orders on that one
//! operation. Which clauses are stated, which member each names, whether each quotes the
//! submitted value and how each requirement is worded are not this rule's: they are the ones
//! every other clause of this service carries (`published_constraint_grammar.rs`,
//! `empty_value_constraint_clause.rs`, `sensitive_member_refusal_values.rs`).
//!
//! The rows span what the rule generalises over: the operation (a create of a pool, a create
//! of a resource server, two listings and an update), the member and the shape it targets
//! (`PoolName` -> `UserPoolNameType`, a submitted scope's `ScopeName` ->
//! `ResourceServerScopeNameType`, `NextToken` -> `PaginationKeyType`, `PaginationToken` ->
//! `SearchPaginationTokenType`, `EmailSubject` -> `EmailVerificationSubjectType`, from
//! `smithy_query(query="shape",shape="UserPoolNameType,ResourceServerScopeNameType,\
//! PaginationKeyType,SearchPaginationTokenType,EmailVerificationSubjectType")`), where the
//! member sits (a top-level member, a member of a nested structure, and a member inside each of
//! the two positions of a list), which bound the value broke (a floor and a ceiling) and how
//! many clauses the refusal carries at all.
//!
//! The boundary rows are the other half: the same member and value on an operation whose pair
//! with it is not recorded that way is stated floor-first, ANOTHER member of an operation one
//! of whose members is recorded that way is stated floor-first too, a refusal carrying ONE
//! clause has nothing to order, and a request inside every rule is served and read back.
//!
//! The harness is the one `log_delivery_configuration.rs` builds for this service, reached
//! through the test crate root rather than copied.

use serde_json::{json, Value};

use super::log_delivery_configuration::{call, error_code, error_message, ok, pool, router};

/// The error code every refusal of a bad parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// A `UserPoolId` inside `UserPoolIdType`'s `@length` 1..55 and its `^[\w-]+_[0-9a-zA-Z]+$`,
/// carried by every refusal row, whose refused member is another one.
const WELL_FORMED_POOL_ID: &str = "us-east-1_examplepool";

/// A `Username` inside `UsernameType`'s own rules.
const WELL_FORMED_USERNAME: &str = "jane.doe";

/// A resource server `Identifier` inside `ResourceServerIdentifierType`'s own rules.
const WELL_FORMED_IDENTIFIER: &str = "solar-system-data";

/// A resource server `Name` inside `ResourceServerNameType`'s own rules.
const WELL_FORMED_RESOURCE_SERVER_NAME: &str = "solar system data";

/// A `ScopeDescription` inside `ResourceServerScopeDescriptionType`'s own rules, which every
/// submitted scope carries beside the name under test.
const SCOPE_DESCRIPTION: &str = "a scope of the resource server";

/// The expression `UserPoolNameType` declares, as a clause of this service quotes one: the
/// modelled text without the whole-value anchors.
const POOL_NAME_EXPRESSION: &str = r"[\w\s+=,.@-]+";

/// The expression `ResourceServerScopeNameType` declares, quoted the same way.
const SCOPE_NAME_EXPRESSION: &str = r"[\x21\x23-\x2E\x30-\x5B\x5D-\x7E]+";

/// The expression `PaginationKeyType` and `SearchPaginationTokenType` declare, quoted the same
/// way.
const NO_WHITESPACE_EXPRESSION: &str = r"[\S]+";

/// The expression `EmailVerificationSubjectType` declares, quoted the same way.
const EMAIL_SUBJECT_EXPRESSION: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}\s]+";

/// The `@length` CEILING `ResourceServerScopeNameType` declares, from
/// `smithy_query(query="shape",shape="ResourceServerScopeNameType")`.
const SCOPE_NAME_CEILING: usize = 256;

/// The envelope the framework states SEVERAL broken constraints in: the count it announces,
/// and the clauses joined the way it joins them, in the order the refused member is stated in.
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

/// One submitted scope of a resource server: the name under test and a description inside its
/// own rules.
fn scope(name: &str) -> Value {
    json!({ "ScopeName": name, "ScopeDescription": SCOPE_DESCRIPTION })
}

/// One row: a request whose refusal carries the clauses about one member, and the whole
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
async fn a_recorded_member_states_its_expression_ahead_of_the_bound_it_also_broke() {
    refused(vec![
        Row {
            case: "a pool name submitted empty on the create of a pool",
            operation: "CreateUserPool",
            body: json!({ "PoolName": "" }),
            expected: validation_errors(&[
                clause("", "poolName", &must_match(POOL_NAME_EXPRESSION)),
                clause("", "poolName", &at_least(1)),
            ]),
        },
        Row {
            case: "a scope name submitted empty in the FIRST scope of a resource server",
            operation: "CreateResourceServer",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "Identifier": WELL_FORMED_IDENTIFIER,
                "Name": WELL_FORMED_RESOURCE_SERVER_NAME,
                "Scopes": [scope("")],
            }),
            expected: validation_errors(&[
                clause(
                    "",
                    "scopes.1.member.scopeName",
                    &must_match(SCOPE_NAME_EXPRESSION),
                ),
                clause("", "scopes.1.member.scopeName", &at_least(1)),
            ]),
        },
        Row {
            case: "a scope name submitted empty in the SECOND scope, beside a well-formed \
                   one: the position the element sat at decides nothing",
            operation: "CreateResourceServer",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "Identifier": WELL_FORMED_IDENTIFIER,
                "Name": WELL_FORMED_RESOURCE_SERVER_NAME,
                "Scopes": [scope("orbit.read"), scope("")],
            }),
            expected: validation_errors(&[
                clause(
                    "",
                    "scopes.2.member.scopeName",
                    &must_match(SCOPE_NAME_EXPRESSION),
                ),
                clause("", "scopes.2.member.scopeName", &at_least(1)),
            ]),
        },
        Row {
            case: "a page token submitted empty on the listing of a pool's resource servers",
            operation: "ListResourceServers",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "MaxResults": 1,
                "NextToken": "",
            }),
            expected: validation_errors(&[
                clause("", "nextToken", &must_match(NO_WHITESPACE_EXPRESSION)),
                clause("", "nextToken", &at_least(1)),
            ]),
        },
        Row {
            case: "a pagination token submitted empty on the administrative listing of a \
                   user's devices",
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
async fn an_unrecorded_pair_states_its_floor_first_on_the_same_member_or_the_same_operation() {
    refused(vec![
        Row {
            case: "the pool name of the UPDATE of a pool, the very same member of the very \
                   same shape carrying the very same empty value",
            operation: "UpdateUserPool",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "PoolName": "" }),
            expected: validation_errors(&[
                clause("", "poolName", &at_least(1)),
                clause("", "poolName", &must_match(POOL_NAME_EXPRESSION)),
            ]),
        },
        Row {
            case: "ANOTHER member of the create of a pool, the operation whose pool name \
                   leads with its expression",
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
    ])
    .await;
}

#[tokio::test]
async fn one_broken_rule_on_a_recorded_member_is_stated_exactly_as_it_was() {
    // A scope name one character past `ResourceServerScopeNameType`'s ceiling, inside its
    // expression: there is one clause, so there is nothing to order.
    let over_long_scope_name = "s".repeat(SCOPE_NAME_CEILING + 1);

    refused(vec![Row {
        case: "a scope name past its ceiling and inside its expression",
        operation: "CreateResourceServer",
        body: json!({
            "UserPoolId": WELL_FORMED_POOL_ID,
            "Identifier": WELL_FORMED_IDENTIFIER,
            "Name": WELL_FORMED_RESOURCE_SERVER_NAME,
            "Scopes": [scope(&over_long_scope_name)],
        }),
        expected: one_validation_error(&clause(
            &over_long_scope_name,
            "scopes.1.member.scopeName",
            &at_most(SCOPE_NAME_CEILING),
        )),
    }])
    .await;
}

#[tokio::test]
async fn a_request_inside_every_rule_is_served_and_read_back() {
    let router = router();
    let case = "a pool holding one resource server with two scopes";
    let user_pool_id = pool(&router, case, None).await;

    // The refusals above answer a broken rule and not every request: the same members, with
    // values inside both their floor and their expression, are stored and reported back.
    let scopes = json!([scope("orbit.read"), scope("orbit.write")]);
    ok(
        &router,
        "CreateResourceServer",
        &json!({
            "UserPoolId": user_pool_id,
            "Identifier": WELL_FORMED_IDENTIFIER,
            "Name": WELL_FORMED_RESOURCE_SERVER_NAME,
            "Scopes": scopes,
        }),
    )
    .await;

    let described = ok(
        &router,
        "DescribeResourceServer",
        &json!({ "UserPoolId": user_pool_id, "Identifier": WELL_FORMED_IDENTIFIER }),
    )
    .await;
    let read_back = described
        .get("ResourceServer")
        .cloned()
        .unwrap_or(Value::Null);
    for (member, expected) in [
        ("UserPoolId", json!(user_pool_id)),
        ("Identifier", json!(WELL_FORMED_IDENTIFIER)),
        ("Name", json!(WELL_FORMED_RESOURCE_SERVER_NAME)),
    ] {
        let actual = read_back.get(member).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {member} {expected}, got {actual} in {described}"
        );
    }
    // The ORDER the scopes are reported in is another rule's
    // (`resource_server_scope_order.rs`): what this one needs is that each submitted scope was
    // stored whole.
    let mut stored_scopes = read_back
        .get("Scopes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    stored_scopes.sort_by_key(|stored| stored.to_string());
    let mut submitted_scopes = scopes.as_array().cloned().unwrap_or_default();
    submitted_scopes.sort_by_key(|submitted| submitted.to_string());
    assert_eq!(
        stored_scopes, submitted_scopes,
        "case {case:?}: expected the submitted scopes, got {read_back} in {described}"
    );

    // A listing with no page token at all is served, and reports the resource server the
    // create stored.
    let listed = ok(
        &router,
        "ListResourceServers",
        &json!({ "UserPoolId": user_pool_id, "MaxResults": 1 }),
    )
    .await;
    let identifiers: Vec<&str> = listed
        .get("ResourceServers")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: a listing of resource servers, got {listed}"))
        .iter()
        .filter_map(|server| server.get("Identifier").and_then(Value::as_str))
        .collect();
    assert_eq!(
        identifiers,
        vec![WELL_FORMED_IDENTIFIER],
        "case {case:?}: expected the stored resource server, got {listed}"
    );
}
