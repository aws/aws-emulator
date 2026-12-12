// SPDX-License-Identifier: CC0-1.0

//! The ORDER the clauses about ONE member of one constraint refusal are stated in, which this
//! endpoint states per OPERATION and MEMBER.
//!
//! One value can break two requirements of the member carrying it at once — a `@length` bound
//! and the `@pattern` beside it — and the refusal then carries a clause about each, joined in
//! one counted envelope ([`super`] owns the words, this module owns only their order). Which
//! of the two comes FIRST is a property of the OPERATION that was called TOGETHER WITH the
//! member the clause names, and of neither the constraint classes nor the shape that member
//! targets: the SAME member of the same shape, submitted the same empty value, is recorded
//! both ways on two operations — a pool name's refusal states its EXPRESSION first on the
//! create of a pool and its `@length` FLOOR first on the update of one, an app client id's
//! states the floor first on the reads of a client and the expression first on the add of a
//! further client secret, and a username's states the floor first on the self-service
//! registration and the expression first on the administrative delete, though
//! `UserPoolNameType`, `ClientIdType` and `UsernameType` each declare the very same two
//! constraint classes wherever they are carried
//! (`smithy_query(query="shape",shape="UserPoolNameType,ClientIdType,UsernameType")`). One
//! operation is recorded both ways too, over two of its own members, so the operation alone
//! cannot be the key.
//!
//! So the operation a request named and the member a clause names are the key, held here as
//! data ([`EXPRESSION_STATED_BEFORE_THE_BOUNDS`]) with the floor-first order as what every
//! pair not listed keeps — the same keying this endpoint's other per-operation rendering
//! takes, the grammar one operation's validation publishes for a member
//! ([`super::published_constraints`]), down to reading the member as a validation path's last
//! segment. A pair is listed only where its OWN refusals are recorded expression-first;
//! nothing is inferred from a neighbouring operation or a neighbouring member, and a key that
//! explains both orders from the model would replace this table rather than extend it.
//!
//! What is NOT decided here: the clauses themselves, their member paths, the value each
//! quotes and their requirements, which stay the ones the framework's walk and
//! [`super::quoting_the_submitted_value`] wrote; the two orders a member's clauses are stated
//! in, which are the fleet's own
//! (`service_common::validation_message::in_pattern_first_order` and
//! `in_length_floor_first_order`); and the order of the MEMBERS of one message, which stays
//! the order the walk found them in. Only WHICH operations state WHICH member's expression
//! ahead of its bounds is decided here, so a listed pair cannot word a clause differently from
//! an unlisted one.

use ::aws_smithy_schema_server::constraints::Violation;
use ::service_common::validation_message::{in_length_floor_first_order, in_pattern_first_order};

/// One member of one operation whose recorded refusals state that member's `@pattern` clause
/// BEFORE the `@length` clause the same value broke.
#[derive(Debug)]
struct ExpressionFirst {
    /// The operation, as the model names it and the routing table keys it.
    operation: &'static str,
    /// The member, as a validation path's last segment spells it (lowerCamel) — so a member
    /// nested in a list element is matched by the member it is, whatever position the element
    /// sat at.
    member: &'static str,
}

/// Every member of every operation whose recorded refusals state a member's `@pattern` clause
/// BEFORE the `@length` clause the same value broke.
///
/// Each row comes from a recorded refusal of that operation's member:
///
/// * the add of a further client secret to an app client, whose refusal of an empty `ClientId`
///   states the expression `ClientIdType` declares and then the floor of 1;
/// * the administrative delete of a user, whose refusal of an empty `Username` states the
///   expression that operation publishes for the member
///   ([`super::published_constraints`]) and then the floor of 1;
/// * the administrative listing of a user's devices, whose refusal of an empty
///   `PaginationToken` states `SearchPaginationTokenType`'s expression and then the floor of 1;
/// * the create of a resource server, whose refusal of an empty `ScopeName` inside a submitted
///   scope states `ResourceServerScopeNameType`'s expression and then the floor of 1;
/// * the create of a user pool, whose refusal of an empty `PoolName` states
///   `UserPoolNameType`'s expression and then the floor of 1;
/// * the listing of a pool's resource servers, whose refusal of an empty `NextToken` states
///   `PaginationKeyType`'s expression and then the floor of 1;
/// * the write of a pool's log delivery configuration, whose refusal of an `S3Configuration`
///   bucket ARN shorter than `S3ArnType`'s floor of 3 states that shape's expression and then
///   the floor.
///
/// Every other member of every other operation states the floor first, which is what this
/// endpoint's other recorded refusals carry — the update of a pool's own `PoolName` and the
/// self-service registration's `Username` among them.
const EXPRESSION_STATED_BEFORE_THE_BOUNDS: &[ExpressionFirst] = &[
    ExpressionFirst {
        operation: "AddUserPoolClientSecret",
        member: "clientId",
    },
    ExpressionFirst {
        operation: "AdminDeleteUser",
        member: "username",
    },
    ExpressionFirst {
        operation: "AdminListDevices",
        member: "paginationToken",
    },
    ExpressionFirst {
        operation: "CreateResourceServer",
        member: "scopeName",
    },
    ExpressionFirst {
        operation: "CreateUserPool",
        member: "poolName",
    },
    ExpressionFirst {
        operation: "ListResourceServers",
        member: "nextToken",
    },
    ExpressionFirst {
        operation: "SetLogDeliveryConfiguration",
        member: "bucketArn",
    },
];

/// The member a validation path names: its LAST segment, so a member at any depth is decided
/// by the member it is rather than by the position it sat at — the reading
/// [`super::published_constraints`] applies to a path.
fn member_of(path: &str) -> &str {
    path.split('.').next_back().unwrap_or(path)
}

/// Whether a refusal of `operation` states the expression clause of the member at `path` ahead
/// of the bounds the same value broke.
fn states_the_expression_first(operation: &str, path: &str) -> bool {
    let member = member_of(path);
    EXPRESSION_STATED_BEFORE_THE_BOUNDS
        .iter()
        .any(|listed| listed.operation == operation && listed.member == member)
}

/// `violations` in the order one refusal of `operation` states them: within one member the
/// expression ahead of every other requirement on the pairs recorded that way, and the
/// `@length` floor ahead of the expression with everything else behind it on every other pair,
/// with the members themselves left where the walk found them.
///
/// Neither order is written here — both are the fleet's own
/// (`service_common::validation_message::in_pattern_first_order`,
/// `in_length_floor_first_order`), which is what makes this a GATE on those orders rather
/// than a third copy of either. Both state the MEMBERS in the order the walk first reported
/// each and keep one member's clauses together, so the two readings agree on which member each
/// position belongs to, and a position is answered from the reading its own member takes. A
/// refusal the framework made before any operation was resolved names none, and is stated in
/// the floor-first order every unlisted pair takes.
#[must_use]
pub(super) fn in_recorded_clause_order<'v>(
    operation: &str,
    violations: &'v [Violation],
) -> Vec<&'v Violation> {
    let expression_first = in_pattern_first_order(violations);
    let floor_first = in_length_floor_first_order(violations);
    expression_first
        .iter()
        .zip(floor_first.iter())
        .map(|(stated_expression_first, stated_floor_first)| {
            if states_the_expression_first(operation, &stated_expression_first.path) {
                *stated_expression_first
            } else {
                *stated_floor_first
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_schema_server::constraints::ViolationKind;

    /// A violation of the length FLOOR of `path`.
    fn floor(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MinLength(1),
            value: Some(String::new()),
            sensitive: false,
        }
    }

    /// A violation of the length CEILING of `path`.
    fn ceiling(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(128),
            value: Some("over long".to_string()),
            sensitive: false,
        }
    }

    /// A violation of the expression of `path`.
    fn expression(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern(r"^[\w+]+$".to_string()),
            value: Some(String::new()),
            sensitive: false,
        }
    }

    /// The member path and whether the clause is the expression's, for each clause in the
    /// order stated.
    fn stated(violations: &[&Violation]) -> Vec<(String, bool)> {
        violations
            .iter()
            .map(|violation| {
                (
                    violation.path.clone(),
                    matches!(violation.kind, ViolationKind::Pattern(_)),
                )
            })
            .collect()
    }

    /// One row of the table below: the case, the operation, the clauses as collected, and the
    /// paths and constraint classes in the order stated.
    type Row = (
        &'static str,
        &'static str,
        Vec<Violation>,
        Vec<(&'static str, bool)>,
    );

    /// RULE: a recorded operation/member pair states that member's expression clause ahead of
    /// every other requirement on it, whichever bound the value also broke; every other pair
    /// states the length floor first and keeps each other requirement behind the expression;
    /// and the members themselves stay where the walk reported them.
    #[test]
    fn only_a_recorded_operation_and_member_states_the_expression_clause_first() {
        // (case, operation, the clauses as collected, the paths and classes as stated)
        let rows: Vec<Row> = vec![
            (
                "an empty client id on the add of a client secret: the expression leads",
                "AddUserPoolClientSecret",
                vec![floor("clientId"), expression("clientId")],
                vec![("clientId", true), ("clientId", false)],
            ),
            (
                "the same member and value on a read of the client: the floor leads",
                "DescribeUserPoolClient",
                vec![floor("clientId"), expression("clientId")],
                vec![("clientId", false), ("clientId", true)],
            ),
            (
                "an empty username on the administrative delete: the expression leads",
                "AdminDeleteUser",
                vec![floor("username"), expression("username")],
                vec![("username", true), ("username", false)],
            ),
            (
                "the same member and value on the registration: the floor leads",
                "SignUp",
                vec![floor("username"), expression("username")],
                vec![("username", false), ("username", true)],
            ),
            (
                "an empty pool name on the create of a pool: the expression leads",
                "CreateUserPool",
                vec![floor("poolName"), expression("poolName")],
                vec![("poolName", true), ("poolName", false)],
            ),
            (
                "the same member and value on the update of a pool: the floor leads",
                "UpdateUserPool",
                vec![floor("poolName"), expression("poolName")],
                vec![("poolName", false), ("poolName", true)],
            ),
            (
                "ANOTHER member of the operation whose pool name leads with its expression: \
                 the floor leads, the pair being what is recorded and not the operation",
                "CreateUserPool",
                vec![
                    floor("verificationMessageTemplate.emailSubject"),
                    expression("verificationMessageTemplate.emailSubject"),
                ],
                vec![
                    ("verificationMessageTemplate.emailSubject", false),
                    ("verificationMessageTemplate.emailSubject", true),
                ],
            ),
            (
                "an empty scope name inside the second submitted scope of a resource server: \
                 the expression leads, whatever position the element sat at",
                "CreateResourceServer",
                vec![
                    floor("scopes.2.member.scopeName"),
                    expression("scopes.2.member.scopeName"),
                ],
                vec![
                    ("scopes.2.member.scopeName", true),
                    ("scopes.2.member.scopeName", false),
                ],
            ),
            (
                "an empty page token on the listing of resource servers: the expression leads",
                "ListResourceServers",
                vec![floor("nextToken"), expression("nextToken")],
                vec![("nextToken", true), ("nextToken", false)],
            ),
            (
                "an empty pagination token on the administrative device listing: the \
                 expression leads",
                "AdminListDevices",
                vec![floor("paginationToken"), expression("paginationToken")],
                vec![("paginationToken", true), ("paginationToken", false)],
            ),
            (
                "a bucket ARN under its floor inside the second log configuration: the \
                 expression leads",
                "SetLogDeliveryConfiguration",
                vec![
                    floor("logConfigurations.2.member.s3Configuration.bucketArn"),
                    expression("logConfigurations.2.member.s3Configuration.bucketArn"),
                ],
                vec![
                    ("logConfigurations.2.member.s3Configuration.bucketArn", true),
                    (
                        "logConfigurations.2.member.s3Configuration.bucketArn",
                        false,
                    ),
                ],
            ),
            (
                "a value past its ceiling on a recorded pair: the expression leads too",
                "AdminDeleteUser",
                vec![ceiling("username"), expression("username")],
                vec![("username", true), ("username", false)],
            ),
            (
                "a value past its ceiling on an unlisted pair: the expression leads, as it \
                 always did",
                "GetGroup",
                vec![ceiling("groupName"), expression("groupName")],
                vec![("groupName", true), ("groupName", false)],
            ),
            (
                "clauses already collected expression-first on a recorded pair: unchanged",
                "AddUserPoolClientSecret",
                vec![expression("clientId"), floor("clientId")],
                vec![("clientId", true), ("clientId", false)],
            ),
            (
                "a recorded member beside an unlisted one of the same operation: each in its \
                 own order, where it was found",
                "CreateUserPool",
                vec![
                    floor("verificationMessageTemplate.emailSubject"),
                    expression("verificationMessageTemplate.emailSubject"),
                    floor("poolName"),
                    expression("poolName"),
                ],
                vec![
                    ("verificationMessageTemplate.emailSubject", false),
                    ("verificationMessageTemplate.emailSubject", true),
                    ("poolName", true),
                    ("poolName", false),
                ],
            ),
            (
                "two members of a recorded operation: each in that order, where it was found",
                "AdminDeleteUser",
                vec![
                    expression("userPoolId"),
                    floor("username"),
                    expression("username"),
                ],
                vec![
                    ("userPoolId", true),
                    ("username", true),
                    ("username", false),
                ],
            ),
            (
                "two members of an unlisted operation: each floor-first, where it was found",
                "SignUp",
                vec![
                    expression("userPoolId"),
                    floor("username"),
                    expression("username"),
                ],
                vec![
                    ("userPoolId", true),
                    ("username", false),
                    ("username", true),
                ],
            ),
            (
                "the same member and value on the self-service device listing: the floor \
                 leads",
                "ListDevices",
                vec![floor("paginationToken"), expression("paginationToken")],
                vec![("paginationToken", false), ("paginationToken", true)],
            ),
            (
                "one clause on a recorded operation: nothing to order",
                "SetLogDeliveryConfiguration",
                vec![floor("userPoolId")],
                vec![("userPoolId", false)],
            ),
        ];

        for (case, operation, collected, expected) in rows {
            let actual = stated(&in_recorded_clause_order(operation, &collected));
            let expected: Vec<(String, bool)> = expected
                .into_iter()
                .map(|(path, pattern)| (path.to_string(), pattern))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
