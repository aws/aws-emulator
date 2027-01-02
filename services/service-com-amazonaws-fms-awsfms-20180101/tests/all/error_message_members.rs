// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `Message` member of this service's client-error
//! bodies: that it is THERE under the name the service's error shapes declare,
//! and that its content follows the rule the error it belongs to follows.
//!
//! Two rules, each asserted over a table rather than over one request:
//!
//! 1. Every client error this service answers carries its message under the
//!    member name the model declares for it — `Message` (every error shape in
//!    `com.amazonaws.fms` declares exactly one member, `Message`, targeting
//!    `ErrorMessage`). On awsJson1_1 the MEMBER NAME is the JSON key, so a body
//!    that spells it any other way has, to a client, no message at all. The one
//!    reader every suite in this test target calls looks there first, which
//!    [`the_shared_reader_reads_every_service_error_under_the_declared_member`]
//!    asserts over the classes of refusal those suites read — against the
//!    framework's own pre-dispatch envelope, the one body spelled otherwise
//!    because no handler of this service answered it.
//! 2. `ResourceNotFoundException`'s message is a service CONSTANT for a lookup
//!    that NAMES what it looked for: it is the same string whatever operation
//!    answered it and whatever was looked up, and it never restates the
//!    identifier, ARN or name from the request. (The one not-found that reports
//!    the caller's own administrator association missing is a different class and
//!    carries no message at all; the `administrator_slot_not_found` suite asserts
//!    that rule and the contrast with this one.) The administrator-authorization
//!    refusal is the opposite kind of message — it is
//!    composed from the request, naming the calling account and the Region the
//!    request was signed for — so it moves with the Region while the not-found
//!    text does not move at all.
//! 3. How a request refused because the caller's input is wrong is CLASSIFIED
//!    follows the KIND of defect. A value that is not an Amazon Resource Name at
//!    all is an ARN-syntax defect, and every door onto a caller-supplied ARN
//!    states it with the one code this service answers it with
//!    (`ValidationException`), whatever error union the refusing operation
//!    declares. Every OTHER defect of the caller's input — one of the operation's
//!    own input semantics, such as a page token naming no boundary — is answered
//!    with the client-input error that operation's OWN model declares
//!    (`InvalidInputException`, "The parameters of the request were invalid"),
//!    and with the synthetic shape only where that union carries no client-input
//!    error, so a client matching on an operation's generated error union never
//!    falls through to an unmodelled code for a defect that union covers.
//!
//! The tables below are the classes those rules range over: the not-found table
//! spans every operation that can answer not-found today and three kinds of
//! lookup key (a policy UUID, a list/resource-set id, a resource ARN) plus the
//! two "nothing is configured at all" lookups, with two distinct keys per key
//! kind so an invariant text can be told from an interpolated one; the
//! authorization-refusal table spans several gated operations in several
//! Regions; and the request-shape refusal table spans every operation that
//! refuses a request the model cannot refuse — seven paginated listings, over
//! four forms of unminted `NextToken`, and the four doors onto a caller-supplied
//! `ResourceArn`, over the three conditions of the ARN form — crossing operations
//! whose union declares a client-input error with operations whose union does
//! not, because rule 1 holds for every kind of client error this service answers,
//! modelled or not (the KIND of the error is what a lowercase spelling used to
//! vary with), and rule 3 is about exactly which kind each of them is.
//!
//! The wire harness is `policy_lifecycle`'s, so these assertions are about the
//! same deserialize → handle → serialize walk a client drives.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::administrator_gated_operations::error_message;
use crate::policy_lifecycle::{call, call_in, emulator, error_code, ACCOUNT, REGION};

/// The one `Message` Firewall Manager answers every `ResourceNotFoundException`
/// with.
///
/// Source: the recordings of the live service in trace set
/// `simparity-wire-aws-v1`, where this identical literal is the message of the
/// not-found error on five different operations (`ListAdminsManagingAccount`,
/// `GetPolicy`, `DeletePolicy`, `ListTagsForResource`, `TagResource`), across
/// three fixtures and across two kinds of lookup key — never the key itself. The
/// model declares the `Message` member but no literal for it.
const NOT_FOUND_MESSAGE: &str = "The referenced item does not exist.";

/// A `PolicyId` (the model's `com.amazonaws.fms#PolicyId`: 36 characters
/// matching `^[a-z0-9A-Z-]{36}$`) that names no policy.
const UNKNOWN_POLICY_ID: &str = "109c24c6-0d5e-407e-98b5-8619b6cf4907";

/// A second well-formed `PolicyId` that names no policy, so a message that
/// interpolated the id could not pass the same assertion as the first.
const OTHER_UNKNOWN_POLICY_ID: &str = "7b1f0e52-3c44-4a90-8d61-0ac5e9f2b8d3";

/// A `ListId` (`com.amazonaws.fms#ListId`: 36 characters matching
/// `^[a-z0-9A-Z-]{36}$`) that names no list.
const UNKNOWN_LIST_ID: &str = "11111111-2222-3333-4444-555555555555";

/// A second well-formed `ListId` that names no list.
const OTHER_UNKNOWN_LIST_ID: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";

/// A `Base62Id` (`com.amazonaws.fms#Base62Id`: 22 characters matching
/// `^[a-z0-9A-Z]{22}$`) that names no resource set.
const UNKNOWN_RESOURCE_SET_ID: &str = "0123456789AbCdEfGhIjKl";

/// A second well-formed `Base62Id` that names no resource set.
const OTHER_UNKNOWN_RESOURCE_SET_ID: &str = "ZyXwVuTsRqPoNmLkJiHgFe";

/// Regions the refusal is asserted in: the suite's own Region plus two others,
/// so a message composed from the request can be told from a constant.
const REGIONS: &[&str] = &[REGION, "eu-central-1", "ap-southeast-4"];

/// The message member of an awsJson1_1 error body, read under the EXACT name the
/// service's error shapes declare. Deliberately NOT tolerant of other casings:
/// the key is what a client reads the exception message from.
///
/// `pub(crate)` so a sibling suite in this test target reads an error's message
/// under the same member-name rule rather than keeping a second copy of it.
pub(crate) fn message_member(body: &Value) -> Option<&str> {
    body.get("Message").and_then(Value::as_str)
}

/// Every member of `body` whose name is "message" in ANY casing, in the order the
/// body carries them — the evidence for how a body spells the member, as opposed
/// to what it carries there.
fn message_member_names(body: &Value) -> Vec<String> {
    body.as_object()
        .map(|members| {
            members
                .keys()
                .filter(|name| name.eq_ignore_ascii_case("message"))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// A `PaginationToken` (the model's `com.amazonaws.fms#PaginationToken`: length
/// 1..4096 matching `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`) that no page class of
/// this service ever minted, in four forms the boundary validator accepts and
/// the decode rule refuses: not hex at all, hex of an odd number of digits, hex
/// of bytes that are not UTF-8, and hex of a key no page holds.
const UNMINTED_TOKENS: &[&str] = &["zzzz", "abc", "ff", "0f13c2a4"];

/// Strings the model's `ResourceArn` pattern accepts but that are not Amazon
/// Resource Names, one per condition of the ARN form (no `arn:` prefix, fewer
/// than six colon-separated fields, an empty required field).
const MALFORMED_ARNS: &[&str] = &[
    "this-is-not-an-arn-at-all",
    "arn:aws:fms",
    "arn::fms:us-east-1:123456789012:policy/x",
];

/// One row of a table: a name for the assertion messages, the operation, the
/// request, and the identifier the request looked up (if any), which must NOT
/// appear in the answer.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    lookup: Option<String>,
}

/// An `fms` ARN that names no stored resource.
fn unknown_arn(resource: &str) -> String {
    format!("arn:aws:fms:{REGION}:{ACCOUNT}:{resource}")
}

/// A policy document `PutPolicy` accepts, carrying the model's required members
/// (`PolicyName`, `SecurityServicePolicyData`, `ResourceType`,
/// `ExcludeResourceTags`, `RemediationEnabled`) plus the id and token that make
/// the call an UPDATE of an existing policy version.
fn policy_update(policy_id: &str) -> Value {
    json!({
        "PolicyId": policy_id,
        "PolicyUpdateToken": "an-update-token",
        "PolicyName": "not.a.stored.policy",
        "SecurityServicePolicyData": {
            "Type": "WAFV2",
            "ManagedServiceData": "{\"type\":\"WAFV2\"}"
        },
        "ResourceType": "AWS::ElasticLoadBalancingV2::LoadBalancer",
        "ExcludeResourceTags": false,
        "RemediationEnabled": false
    })
}

/// Not-found lookups that need NO administrator association: the one that is
/// not-found precisely BECAUSE nothing is associated, the policy-id lookups,
/// which are decided by the policy store alone, and the resource-level tagging
/// lookups, which name their target by the model's generic `ResourceArn` and are
/// answered from that ARN alone.
fn not_found_without_administrator() -> Vec<Row> {
    vec![
        Row {
            case: "ListAdminsManagingAccount when no administrator manages the caller",
            operation: "ListAdminsManagingAccount",
            body: json!({}),
            lookup: None,
        },
        // A policy lookup is decided by the policy store alone, and a resource-level
        // tagging lookup by the `ResourceArn` it names, so neither waits on an
        // administrator association.
        Row {
            case: "ListTagsForResource with a policy ARN naming no policy",
            operation: "ListTagsForResource",
            body: json!({ "ResourceArn": unknown_arn("policy/5cd98ad7-93fc-4c5c-9faf-8cd2b03b2bb8") }),
            lookup: Some(unknown_arn("policy/5cd98ad7-93fc-4c5c-9faf-8cd2b03b2bb8")),
        },
        Row {
            case: "ListTagsForResource with a resource-set ARN naming nothing",
            operation: "ListTagsForResource",
            body: json!({ "ResourceArn": unknown_arn("resource-set/0123456789AbCdEfGhIjKl") }),
            lookup: Some(unknown_arn("resource-set/0123456789AbCdEfGhIjKl")),
        },
        Row {
            case: "TagResource with a policy ARN naming no policy",
            operation: "TagResource",
            body: json!({
                "ResourceArn": unknown_arn("policy/5cd98ad7-93fc-4c5c-9faf-8cd2b03b2bb8"),
                "TagList": [{ "Key": "stage", "Value": "test" }],
            }),
            lookup: Some(unknown_arn("policy/5cd98ad7-93fc-4c5c-9faf-8cd2b03b2bb8")),
        },
        Row {
            case: "TagResource with an applications-list ARN naming nothing",
            operation: "TagResource",
            body: json!({
                "ResourceArn": unknown_arn("applications-list/11111111-2222-3333-4444-555555555555"),
                "TagList": [{ "Key": "owner", "Value": "team" }],
            }),
            lookup: Some(unknown_arn(
                "applications-list/11111111-2222-3333-4444-555555555555",
            )),
        },
        Row {
            case: "UntagResource with a protocols-list ARN naming nothing",
            operation: "UntagResource",
            body: json!({
                "ResourceArn": unknown_arn("protocols-list/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
                "TagKeys": ["owner"],
            }),
            lookup: Some(unknown_arn(
                "protocols-list/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            )),
        },
        Row {
            case: "GetPolicy with an unknown policy id",
            operation: "GetPolicy",
            body: json!({ "PolicyId": UNKNOWN_POLICY_ID }),
            lookup: Some(UNKNOWN_POLICY_ID.to_string()),
        },
        Row {
            case: "GetPolicy with a second, different unknown policy id",
            operation: "GetPolicy",
            body: json!({ "PolicyId": OTHER_UNKNOWN_POLICY_ID }),
            lookup: Some(OTHER_UNKNOWN_POLICY_ID.to_string()),
        },
        Row {
            case: "DeletePolicy with an unknown policy id",
            operation: "DeletePolicy",
            body: json!({ "PolicyId": UNKNOWN_POLICY_ID }),
            lookup: Some(UNKNOWN_POLICY_ID.to_string()),
        },
    ]
}

/// Not-found lookups the administrator gate guards: these answer the refusal
/// until an administrator is associated, and the modelled not-found after.
fn not_found_with_administrator() -> Vec<Row> {
    vec![
        // Writing a policy is organisation-scoped, so an update of an id that
        // names nothing only reaches the store once an administrator is
        // associated.
        Row {
            case: "PutPolicy updating an unknown policy id",
            operation: "PutPolicy",
            body: json!({ "Policy": policy_update(OTHER_UNKNOWN_POLICY_ID) }),
            lookup: Some(OTHER_UNKNOWN_POLICY_ID.to_string()),
        },
        Row {
            case: "DeleteAppsList with an unknown list id",
            operation: "DeleteAppsList",
            body: json!({ "ListId": UNKNOWN_LIST_ID }),
            lookup: Some(UNKNOWN_LIST_ID.to_string()),
        },
        Row {
            case: "DeleteProtocolsList with a second unknown list id",
            operation: "DeleteProtocolsList",
            body: json!({ "ListId": OTHER_UNKNOWN_LIST_ID }),
            lookup: Some(OTHER_UNKNOWN_LIST_ID.to_string()),
        },
        Row {
            case: "GetProtocolsList with an unknown list id",
            operation: "GetProtocolsList",
            body: json!({ "ListId": UNKNOWN_LIST_ID, "DefaultList": true }),
            lookup: Some(UNKNOWN_LIST_ID.to_string()),
        },
        Row {
            case: "GetResourceSet with an unknown identifier",
            operation: "GetResourceSet",
            body: json!({ "Identifier": UNKNOWN_RESOURCE_SET_ID }),
            lookup: Some(UNKNOWN_RESOURCE_SET_ID.to_string()),
        },
        Row {
            case: "DeleteResourceSet with an unknown identifier",
            operation: "DeleteResourceSet",
            body: json!({ "Identifier": OTHER_UNKNOWN_RESOURCE_SET_ID }),
            lookup: Some(OTHER_UNKNOWN_RESOURCE_SET_ID.to_string()),
        },
        Row {
            case: "BatchAssociateResource with a second unknown resource-set identifier",
            operation: "BatchAssociateResource",
            body: json!({
                "ResourceSetIdentifier": OTHER_UNKNOWN_RESOURCE_SET_ID,
                "Items": [format!("arn:aws:ec2:{REGION}:{ACCOUNT}:vpc/vpc-0123456789abcdef0")],
            }),
            lookup: Some(OTHER_UNKNOWN_RESOURCE_SET_ID.to_string()),
        },
        Row {
            case: "GetNotificationChannel with no channel configured",
            operation: "GetNotificationChannel",
            body: json!({}),
            lookup: None,
        },
    ]
}

/// Make this account the Firewall Manager default administrator, which opens the
/// gate in front of the organisation-scoped rows.
async fn associate_admin(router: &MultiServiceRouter) {
    let (status, body) = call(
        router,
        "AssociateAdminAccount",
        &json!({ "AdminAccount": ACCOUNT }),
    )
    .await;
    assert_eq!(
        status, 200,
        "AssociateAdminAccount must answer 200, got {status} with {body}"
    );
}

/// Drive one row and assert the not-found rule on it, returning the `Message` it
/// answered so the caller can assert the whole table agreed on ONE string.
async fn assert_not_found(router: &MultiServiceRouter, row: &Row) -> String {
    let (status, body) = call(router, row.operation, &row.body).await;
    assert_eq!(
        status, 400,
        "case {:?}: expected HTTP 400, got {status} with {body}",
        row.case
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "case {:?}: expected the modelled not-found error, got {body}",
        row.case
    );
    let Some(message) = message_member(&body) else {
        panic!(
            "case {:?}: the error body must carry its message under the member name the model \
             declares (`Message`), got {body}",
            row.case
        );
    };
    assert_eq!(
        message, NOT_FOUND_MESSAGE,
        "case {:?}: the not-found message is a service constant, got {message:?}",
        row.case
    );
    if let Some(lookup) = &row.lookup {
        assert!(
            !message.contains(lookup.as_str()),
            "case {:?}: the not-found message must not restate the looked-up key {lookup:?}, \
             got {message:?}",
            row.case
        );
    }
    assert!(
        body.get("message").is_none(),
        "case {:?}: the body must carry exactly one message member, named `Message`, got {body}",
        row.case
    );
    message.to_string()
}

/// `ResourceNotFoundException` answers ONE constant `Message` on every operation
/// and for every kind of lookup key, and never restates the key.
#[tokio::test]
async fn resource_not_found_answers_one_constant_message_everywhere() {
    let mut messages: BTreeSet<String> = BTreeSet::new();

    let router = emulator();
    for row in not_found_without_administrator() {
        messages.insert(assert_not_found(&router, &row).await);
    }

    let gated = emulator();
    associate_admin(&gated).await;
    for row in not_found_with_administrator() {
        messages.insert(assert_not_found(&gated, &row).await);
    }

    assert_eq!(
        messages.len(),
        1,
        "the not-found message must not vary with the operation or the key, got {messages:?}"
    );
}

/// The not-found message does not move with the Region either: the SAME lookup
/// signed for a different Region answers the same constant, which is what tells
/// this error apart from the request-composed authorization refusal below.
#[tokio::test]
async fn resource_not_found_message_does_not_vary_with_the_region() {
    let router = emulator();
    // The policy read is organisation-scoped, so the administrator association
    // is what lets the lookup reach the store at all.
    associate_admin(&router).await;
    for region in REGIONS {
        let (status, body) = call_in(
            &router,
            "GetPolicy",
            &json!({ "PolicyId": UNKNOWN_POLICY_ID }),
            region,
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceNotFoundException"),
            "region {region}: expected the modelled not-found error, got {status} with {body}"
        );
        assert_eq!(
            message_member(&body),
            Some(NOT_FOUND_MESSAGE),
            "region {region}: expected the constant not-found message, got {body}"
        );
    }
}

/// With no administrator associated, every gated operation's HTTP 400
/// `AccessDeniedException` carries a `Message` — under that member name — built
/// from the request: it names the calling account and the Region the request was
/// signed for, so it differs between Regions and agrees between operations in one
/// Region.
#[tokio::test]
async fn the_authorization_refusal_carries_a_message_built_from_the_request() {
    let gated_operations = [
        ("BatchAssociateResource", json!({
            "ResourceSetIdentifier": UNKNOWN_RESOURCE_SET_ID,
            "Items": [format!("arn:aws:ec2:{REGION}:{ACCOUNT}:vpc/vpc-0123456789abcdef0")],
        })),
        ("DeleteAppsList", json!({ "ListId": UNKNOWN_LIST_ID })),
        ("GetProtocolsList", json!({ "ListId": OTHER_UNKNOWN_LIST_ID, "DefaultList": false })),
        ("GetNotificationChannel", json!({})),
        ("GetResourceSet", json!({ "Identifier": UNKNOWN_RESOURCE_SET_ID })),
        // Writing a policy and enumerating the organisation's policies are
        // organisation-scoped as well, so each of them answers this same refusal.
        ("PutPolicy", json!({ "Policy": policy_update(UNKNOWN_POLICY_ID) })),
        ("ListPolicies", json!({})),
    ];

    let mut per_region: Vec<String> = Vec::new();
    for region in REGIONS {
        let router = emulator();
        let mut in_this_region: BTreeSet<String> = BTreeSet::new();
        for (operation, body) in &gated_operations {
            let (status, answer) = call_in(&router, operation, body, region).await;
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "AccessDeniedException"),
                "case {operation} in {region}: expected the authorization refusal, got {status} \
                 with {answer}"
            );
            let Some(message) = message_member(&answer) else {
                panic!(
                    "case {operation} in {region}: the refusal must carry its message under the \
                     member name this service's error shapes declare (`Message`), got {answer}"
                );
            };
            assert!(
                message.contains(ACCOUNT) && message.contains(region),
                "case {operation} in {region}: the refusal's message is composed from the \
                 request, so it must name the calling account and the Region the administrator \
                 was looked for in, got {message:?}"
            );
            assert!(
                answer.get("message").is_none(),
                "case {operation} in {region}: the body must carry exactly one message member, \
                 named `Message`, got {answer}"
            );
            in_this_region.insert(message.to_string());
        }
        assert_eq!(
            in_this_region.len(),
            1,
            "region {region}: the refusal says the same thing whichever gated operation was \
             called, got {in_this_region:?}"
        );
        per_region.push(
            in_this_region
                .into_iter()
                .next()
                .expect("one message per Region"),
        );
    }

    let distinct: BTreeSet<&String> = per_region.iter().collect();
    assert_eq!(
        distinct.len(),
        REGIONS.len(),
        "the refusal is composed from the request, so each Region gets its own message, got \
         {per_region:?}"
    );
}

/// The operations driven by the request-shape table whose own error union
/// declares the modelled client-input error `InvalidInputException` ("The
/// parameters of the request were invalid").
///
/// Source: `smithy_query(query="operation", operation="TagResource,
/// UntagResource,ListTagsForResource,ListResourceSets,
/// ListAdminAccountsForOrganization,ListPolicies,ListMemberAccounts,
/// ListAppsLists,ListProtocolsLists,ListComplianceStatus,
/// PutNotificationChannel")` — these four list `InvalidInputException` among
/// their errors and the rest do not.
const DECLARES_A_CLIENT_INPUT_ERROR: &[&str] = &[
    "TagResource",
    "UntagResource",
    "ListTagsForResource",
    "ListResourceSets",
];

/// The modelled client-input error of this service.
const MODELLED_CLIENT_INPUT_ERROR: &str = "InvalidInputException";

/// The synthetic shape this service's model declares for NO operation, which is
/// therefore all an operation modelling no client-input error can refuse a
/// request's shape with — and the one code every door onto a caller-supplied ARN
/// states an ARN-SYNTAX defect with, because that defect belongs to the ARN and
/// not to the operation's own input rules.
const SYNTHETIC_REFUSAL: &str = "ValidationException";

/// The error code a refusal of `operation`'s OWN input semantics carries: the
/// client-input error that operation's model declares, or the synthetic shape
/// where its model declares none. Derived from the catalog rather than written
/// per row, so the table asserts the rule and not a per-row expectation.
fn own_input_refusal_code(operation: &str) -> &'static str {
    if DECLARES_A_CLIENT_INPUT_ERROR.contains(&operation) {
        MODELLED_CLIENT_INPUT_ERROR
    } else {
        SYNTHETIC_REFUSAL
    }
}

/// One request this service refuses on its SHAPE: a name for the assertion
/// messages, the operation, the request, the code the refusal must carry, and
/// the text it must name back, which is what the caller needs to correct the
/// request.
struct ShapeRefusal {
    case: String,
    operation: &'static str,
    body: Value,
    code: &'static str,
    must_name: String,
}

impl ShapeRefusal {
    /// The error code this refusal must carry.
    fn code(&self) -> &'static str {
        self.code
    }
}

/// Every request-shape refusal this service answers, spanning both sides of the
/// channel rule and both kinds of defect: a `NextToken` naming no boundary of
/// the page it was sent to — a defect of the operation's OWN input semantics,
/// over four forms of unminted token, on six paginated listings whose model
/// declares no client-input error and on one that declares
/// `InvalidInputException` (`ListResourceSets`) — and a `ResourceArn` that is not
/// an Amazon Resource Name at all, an ARN-SYNTAX defect, over the three
/// conditions of the ARN form, on each resource-level tagging operation — all
/// three of which declare `InvalidInputException` and none of which states this
/// defect with it — and on `PutNotificationChannel`, whose union declares no
/// client-input error at all. Which code each row carries is
/// [`own_input_refusal_code`]'s to say for the token rows and the ARN rule's for
/// the ARN rows.
///
/// `policy_id` names a STORED policy: the policy-narrowed listing resolves its
/// `PolicyId` before it examines the token, so a row of that operation reaches
/// the refusal only for a policy that exists.
fn request_shape_refusals(policy_id: &str) -> Vec<ShapeRefusal> {
    let mut rows: Vec<ShapeRefusal> = Vec::new();
    // Each listing with the members it REQUIRES beside the token: `MaxResults`
    // on the two list-namespace listings and `PolicyId` on the compliance
    // listing (`smithy_query(query="operation",
    // operation="ListAppsLists,ListProtocolsLists,ListComplianceStatus")`).
    let paginated: Vec<(&'static str, Value)> = vec![
        ("ListAdminAccountsForOrganization", json!({})),
        ("ListPolicies", json!({})),
        ("ListMemberAccounts", json!({})),
        (
            "ListAppsLists",
            json!({ "MaxResults": 1, "DefaultLists": false }),
        ),
        (
            "ListProtocolsLists",
            json!({ "MaxResults": 100, "DefaultLists": true }),
        ),
        ("ListComplianceStatus", json!({ "PolicyId": policy_id })),
        // The one paginated listing here whose own union DOES declare a
        // client-input error, so the same defect on the same kind of member is
        // asserted on both sides of the rule.
        ("ListResourceSets", json!({})),
    ];
    for (operation, base) in paginated {
        for token in UNMINTED_TOKENS {
            let mut body = base.clone();
            body["NextToken"] = json!(token);
            rows.push(ShapeRefusal {
                case: format!("{operation} with the unminted NextToken {token:?}"),
                operation,
                body,
                // A defect of the operation's own input semantics, so the code
                // is the one its own model declares for that.
                code: own_input_refusal_code(operation),
                // The refusal names the member that was wrong; the token itself
                // is the caller's own value and is not echoed.
                must_name: "NextToken".to_string(),
            });
        }
    }
    for operation in ["ListTagsForResource", "TagResource", "UntagResource"] {
        for arn in MALFORMED_ARNS {
            let mut body = json!({ "ResourceArn": arn });
            // The two writers carry a required second member each; the reader
            // carries none.
            match operation {
                "TagResource" => body["TagList"] = json!([{ "Key": "stage", "Value": "test" }]),
                "UntagResource" => body["TagKeys"] = json!(["stage"]),
                _ => {}
            }
            rows.push(ShapeRefusal {
                case: format!("{operation} with the malformed ResourceArn {arn:?}"),
                operation,
                body,
                // An ARN-syntax defect: one code on every door, whatever this
                // operation's own union declares.
                code: SYNTHETIC_REFUSAL,
                must_name: (*arn).to_string(),
            });
        }
    }
    // The other door onto a caller-supplied `ResourceArn`, on an operation whose
    // union declares NO client-input error: the same defect under the same code,
    // which is what shows the code follows the defect and not the union.
    // `SnsRoleName` is well formed, so the refusal is about the member
    // under test.
    for arn in MALFORMED_ARNS {
        rows.push(ShapeRefusal {
            case: format!("PutNotificationChannel with the malformed SnsTopicArn {arn:?}"),
            operation: "PutNotificationChannel",
            body: json!({
                "SnsTopicArn": arn,
                "SnsRoleName": format!("arn:aws:iam::{ACCOUNT}:role/FMS"),
            }),
            code: SYNTHETIC_REFUSAL,
            must_name: (*arn).to_string(),
        });
    }
    rows
}

/// The HTTP 400 refusal this service answers a request it refuses on its SHAPE
/// with carries its message under `Message` — the member name this service's
/// error shapes declare, and on awsJson1_1 the JSON key a client reads an
/// exception message from — and under no other spelling, on every operation that
/// answers one, under the error code that operation's own model declares, and
/// for every form of offending value.
#[tokio::test]
async fn the_request_shape_refusal_carries_its_message_under_the_declared_member_name() {
    let router = emulator();
    // The listings are organisation-scoped, so the association is what lets a
    // request of theirs reach the token check at all.
    associate_admin(&router).await;
    let policy_id = crate::compliance_status::put_policy(
        &router,
        "request.shape.refusal.policy",
        None,
        None,
    )
    .await;

    for row in request_shape_refusals(&policy_id) {
        let (status, body) = call(&router, row.operation, &row.body).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, row.code()),
            "case {:?}: expected the request-shape refusal to carry {}, got {status} with {body}",
            row.case,
            row.code()
        );
        let Some(message) = message_member(&body) else {
            panic!(
                "case {:?}: the refusal must carry its message under the member name this \
                 service's error shapes declare (`Message`), got {body}",
                row.case
            );
        };
        assert!(
            message.contains(&row.must_name),
            "case {:?}: the refusal must say what was wrong with the request, naming {:?}, got \
             {message:?}",
            row.case,
            row.must_name
        );
        assert!(
            body.get("message").is_none(),
            "case {:?}: the body must carry exactly one message member, named `Message`, got \
             {body}",
            row.case
        );
    }
}

/// Rule 3: a request this service refuses because the caller's input is wrong is
/// classified by the KIND of defect — an ARN-syntax defect under the one code
/// every door onto a caller-supplied ARN states it with, every other defect under
/// the client-input error the refusing operation's OWN model declares, and under
/// the synthetic shape — which this service's model declares for no operation at
/// all — only where that union carries no client-input error. Asserted over the
/// whole request-shape table, whose expected code comes from the defect's own
/// rule and [`DECLARES_A_CLIENT_INPUT_ERROR`] rather than being written per row,
/// so a client matching on an operation's generated error union never falls
/// through to an unmodelled code for a defect that union covers.
#[tokio::test]
async fn a_request_shape_refusal_is_classified_by_the_kind_of_defect() {
    let router = emulator();
    associate_admin(&router).await;
    let policy_id =
        crate::compliance_status::put_policy(&router, "refusal.channel.policy", None, None).await;

    // Both codes must really occur, so a rule that collapsed to one of them
    // could not pass this table.
    let mut answered: BTreeSet<String> = BTreeSet::new();
    for row in request_shape_refusals(&policy_id) {
        let (status, body) = call(&router, row.operation, &row.body).await;
        let code = error_code(&body);
        assert_eq!(
            (status, code.as_str()),
            (400, row.code()),
            "case {:?}: a refusal of the caller's own input carries the code its KIND of defect \
             is stated with ({}), got {status} with {body}",
            row.case,
            row.code()
        );
        answered.insert(code);
    }
    assert_eq!(
        answered,
        BTreeSet::from([
            MODELLED_CLIENT_INPUT_ERROR.to_string(),
            SYNTHETIC_REFUSAL.to_string(),
        ]),
        "the table must span both sides of the rule, but it answered {answered:?}"
    );
}

/// The code belongs to the DEFECT, not to the operation: one operation answers
/// every ARN-syntax defect of its caller's input — a `ResourceArn` breaking each
/// of the three conditions of the ARN form — under the one code that defect is
/// stated with everywhere, and every defect of its own input semantics — a
/// `TagList` repeating a key, which no modelled constraint can express — under
/// the `InvalidInputException` its model declares, so a client can tell the two
/// apart from the code alone.
#[tokio::test]
async fn one_operation_classifies_each_kind_of_client_input_defect_on_its_own() {
    let router = emulator();
    associate_admin(&router).await;
    let arn = unknown_arn("policy/abc");

    let mut defects: Vec<(String, Value, &str)> = Vec::new();
    for malformed in MALFORMED_ARNS {
        defects.push((
            format!("a ResourceArn that is not an ARN at all: {malformed:?}"),
            json!({
                "ResourceArn": malformed,
                "TagList": [{ "Key": "stage", "Value": "test" }],
            }),
            SYNTHETIC_REFUSAL,
        ));
    }
    defects.push((
        "a TagList repeating a key".to_string(),
        json!({
            "ResourceArn": &arn,
            "TagList": [{ "Key": "a", "Value": "1" }, { "Key": "a", "Value": "2" }],
        }),
        MODELLED_CLIENT_INPUT_ERROR,
    ));
    defects.push((
        "a TagList repeating a key among other keys".to_string(),
        json!({
            "ResourceArn": &arn,
            "TagList": [
                { "Key": "a", "Value": "1" },
                { "Key": "b", "Value": "2" },
                { "Key": "a", "Value": "3" },
            ],
        }),
        MODELLED_CLIENT_INPUT_ERROR,
    ));

    for (case, body, expected) in &defects {
        let (status, got) = call(&router, "TagResource", body).await;
        let code = error_code(&got);
        assert_eq!(
            (status, code.as_str()),
            (400, *expected),
            "case {case:?}: expected the code that kind of defect is stated with ({expected}), got \
             {status} with {got}"
        );
    }
}

/// The member name does not vary with the KIND of client error: the modelled
/// not-found, the synthetic authorization refusal and the synthetic
/// request-shape refusal all spell it `Message`, so one client reads every
/// error of this service the same way.
#[tokio::test]
async fn the_message_member_name_does_not_vary_with_the_kind_of_client_error() {
    // The authorization refusal is answered while nothing is associated, so it
    // needs an emulator of its own.
    let ungated = emulator();
    let (denied_status, denied) = call(&ungated, "ListPolicies", &json!({})).await;

    let router = emulator();
    associate_admin(&router).await;
    let (not_found_status, not_found) =
        call(&router, "GetPolicy", &json!({ "PolicyId": UNKNOWN_POLICY_ID })).await;
    let (refused_status, refused) = call(
        &router,
        "ListAdminAccountsForOrganization",
        &json!({ "NextToken": UNMINTED_TOKENS[0] }),
    )
    .await;

    let answers = [
        ("AccessDeniedException", denied_status, denied),
        ("ResourceNotFoundException", not_found_status, not_found),
        ("ValidationException", refused_status, refused),
    ];
    let mut spellings: BTreeSet<String> = BTreeSet::new();
    for (expected_code, status, body) in &answers {
        assert_eq!(
            (*status, error_code(body).as_str()),
            (400, *expected_code),
            "case {expected_code}: expected that error, got {status} with {body}"
        );
        let named: Vec<String> = message_member_names(body);
        assert_eq!(
            named,
            vec!["Message".to_string()],
            "case {expected_code}: the body must carry exactly one message member, named \
             `Message`, got {body}"
        );
        assert!(
            message_member(body).is_some_and(|message| !message.is_empty()),
            "case {expected_code}: that member must carry the text the caller reads, got {body}"
        );
        spellings.extend(named);
    }
    assert_eq!(
        spellings.len(),
        1,
        "every kind of client error must spell the member one way, got {spellings:?}"
    );
}

/// A `PolicyId` one character short of the model's fixed length, so the boundary
/// validator refuses it and no handler of this service ever sees the request.
const UNDERSIZED_POLICY_ID: &str = "109c24c6-0d5e-407e-98b5-8619b6cf490";

/// One row of the reader table: what the refusal is, the emulator that answers
/// it, the request, and the wire error code that request earns.
struct ReaderRow<'a> {
    case: &'static str,
    router: &'a MultiServiceRouter,
    operation: &'static str,
    body: Value,
    expected_code: &'static str,
}

/// Rule 1 reaches the suites through ONE reader, and that reader looks where the
/// rule says: for every class of client error this service's handlers answer, the
/// text [`crate::administrator_gated_operations::error_message`] returns is
/// exactly the text under the declared `Message` member.
///
/// This is the only consequence of the member name a sibling suite can get wrong.
/// That reader is what every suite in this test target calls, so a reader that
/// probed a casing the serializer does not write would report a message for a
/// body that carries none, and the suites asserting what a refusal SAYS would
/// keep passing while a client read nothing.
///
/// The rows span the classes of refusal those suites read: the synthetic
/// authorization refusal (on a list, on a write and on another resource
/// namespace's list), the modelled not-found (by opaque id and by ARN), the
/// synthetic request-shape refusal, and three modelled input errors of
/// `PutPolicy` — across different operations and payload forms. The last
/// assertion is the contrast the fallback exists for: a value outside a modelled
/// constraint is refused before any handler runs, and THAT envelope is the
/// framework's, spelled the framework's way.
#[tokio::test]
async fn the_shared_reader_reads_every_service_error_under_the_declared_member() {
    // The authorization refusal is what a store with no association answers, so
    // those rows need an emulator of their own.
    let ungated = emulator();
    let router = emulator();
    associate_admin(&router).await;

    // A stored policy, so the update row below has a current version to miss.
    let (status, created) = call(
        &router,
        "PutPolicy",
        &json!({
            "Policy": crate::policy_document_validation::policy_document(
                "the-one-reader-of-an-error-message",
                "WAFV2",
                "AWS::ElasticLoadBalancingV2::LoadBalancer",
                None,
            )
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the stored policy must be created, got {status} with {created}"
    );
    let stored = created["Policy"]["PolicyId"]
        .as_str()
        .unwrap_or_else(|| panic!("PutPolicy minted no PolicyId: {created}"))
        .to_string();

    let mut stale = policy_update(&stored);
    stale["PolicyUpdateToken"] = json!("not-the-current-update-token");
    let mut unknown_resource_sets = crate::policy_document_validation::policy_document(
        "names-no-resource-set",
        "NETWORK_FIREWALL",
        "AWS::EC2::VPC",
        None,
    );
    unknown_resource_sets["ResourceSetIds"] = json!([UNKNOWN_RESOURCE_SET_ID]);

    let rows = vec![
        ReaderRow {
            case: "the authorization refusal on a list",
            router: &ungated,
            operation: "ListPolicies",
            body: json!({}),
            expected_code: "AccessDeniedException",
        },
        ReaderRow {
            case: "the authorization refusal on a write",
            router: &ungated,
            operation: "PutPolicy",
            body: json!({ "Policy": policy_update(UNKNOWN_POLICY_ID) }),
            expected_code: "AccessDeniedException",
        },
        ReaderRow {
            case: "the authorization refusal on another namespace's list",
            router: &ungated,
            operation: "ListAppsLists",
            body: json!({ "MaxResults": 1 }),
            expected_code: "AccessDeniedException",
        },
        ReaderRow {
            case: "the modelled not-found on an opaque id",
            router: &router,
            operation: "GetPolicy",
            body: json!({ "PolicyId": OTHER_UNKNOWN_POLICY_ID }),
            expected_code: "ResourceNotFoundException",
        },
        ReaderRow {
            case: "the modelled not-found on an ARN",
            router: &router,
            operation: "ListTagsForResource",
            body: json!({
                "ResourceArn": unknown_arn("applications-list/11111111-2222-3333-4444-555555555555")
            }),
            expected_code: "ResourceNotFoundException",
        },
        ReaderRow {
            case: "the synthetic request-shape refusal on an unminted page token",
            router: &router,
            operation: "ListAdminAccountsForOrganization",
            body: json!({ "NextToken": UNMINTED_TOKENS[1] }),
            expected_code: SYNTHETIC_REFUSAL,
        },
        ReaderRow {
            case: "a modelled input error: an update token that is not the current one",
            router: &router,
            operation: "PutPolicy",
            body: json!({ "Policy": stale }),
            expected_code: "InvalidOperationException",
        },
        ReaderRow {
            case: "a modelled input error: a resource type the policy type does not list",
            router: &router,
            operation: "PutPolicy",
            body: json!({
                "Policy": crate::policy_document_validation::policy_document(
                    "a-resource-type-this-policy-type-does-not-list",
                    "WAFV2",
                    "AWS::EC2::VPC",
                    None,
                )
            }),
            expected_code: "InvalidTypeException",
        },
        ReaderRow {
            case: "a modelled input error: a member naming a resource set that does not exist",
            router: &router,
            operation: "PutPolicy",
            body: json!({ "Policy": unknown_resource_sets }),
            expected_code: MODELLED_CLIENT_INPUT_ERROR,
        },
    ];

    let mut classes: BTreeSet<&'static str> = BTreeSet::new();
    for row in &rows {
        let (status, body) = call(row.router, row.operation, &row.body).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, row.expected_code),
            "case {:?}: expected HTTP 400 {}, got {status} with {body}",
            row.case,
            row.expected_code
        );
        assert_eq!(
            message_member_names(&body),
            vec!["Message".to_string()],
            "case {:?}: the body must carry exactly one message member, named `Message`, got \
             {body}",
            row.case
        );
        let declared = message_member(&body).unwrap_or_default();
        assert!(
            !declared.is_empty(),
            "case {:?}: the declared member must carry the text the caller reads, got {body}",
            row.case
        );
        let read = error_message(&body);
        assert_eq!(
            read,
            declared,
            "case {:?}: the one reader of an error's message must return the text under the \
             declared member ({declared:?}), got {read:?}",
            row.case
        );
        classes.insert(row.expected_code);
    }
    assert!(
        classes.len() >= 5,
        "the table must span the classes of client error the suites read, got {classes:?}"
    );

    // The contrast: a value the model's own constraint refuses never reaches a
    // handler, so the FRAMEWORK answers it — under its own lowercase member. That
    // envelope, and not any error of this service, is what the reader's fallback
    // is for.
    let (status, body) = call(
        &router,
        "GetPolicy",
        &json!({ "PolicyId": UNDERSIZED_POLICY_ID }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, SYNTHETIC_REFUSAL),
        "a PolicyId outside the model's constraint must be refused at the boundary, got {status} \
         with {body}"
    );
    assert_eq!(
        message_member_names(&body),
        vec!["message".to_string()],
        "the framework's own envelope spells its member lowercase, got {body}"
    );
    assert!(
        message_member(&body).is_none(),
        "that envelope is not one of this service's error shapes, so it carries no `Message`, \
         got {body}"
    );
    assert!(
        !error_message(&body).is_empty() && error_message(&body) != "<no message>",
        "the reader still reports the framework's text through its fallback, got {}",
        error_message(&body)
    );
}
