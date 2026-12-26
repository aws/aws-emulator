// SPDX-License-Identifier: CC0-1.0

//! The ORDER the clauses of ONE offending input take inside a `400 ValidationException`
//! message, asserted end-to-end over the wire.
//!
//! The envelope and the clause text are pinned by `tests/all/constraint_message_rules.rs`;
//! what this suite is about is the one property those rows leave implicit — that the order of
//! an input's clauses is decided by the KIND of requirement each clause states, never by the
//! order the validating walk happened to evaluate the requirements in:
//!
//! 1. the requirement that says what the value IS — the one this service judges a package
//!    group's identifier against, which the model cannot express — OPENS that input's clauses;
//! 2. then the `@length` bound, whichever bound the value broke, because a bound MEASURES the
//!    value;
//! 3. then the `@pattern` expression, which is read over the value the bound measured;
//! 4. and last this service's own restatement of a bound, which is behind the bound it
//!    restates.
//!
//! So two inputs of one request can carry their clauses in opposite orders — a bound ahead of
//! an expression at one and a service requirement ahead of a bound at the other — and neither
//! order is the walk's.
//!
//! Every row drives a real `restJson1` request through the `MultiServiceRouter` the production
//! emulator serves with, so what is pinned is the status, the error code and the `message` a
//! CodeArtifact client reads.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, emulator, Answer};
use crate::resource_tags::encode_query;

/// The status and error code every row here must answer. Source:
/// `smithy_query(query="operation", operation="DescribePackage,DeleteDomain,TagResource,
/// GetPackageVersionAsset,ListAllowedRepositoriesForGroup,
/// UpdatePackageGroupOriginConfiguration")` — each lists `ValidationException`,
/// `errorKind=client`, `@httpError 400`.
const INVALID: (u16, &str) = (400, "ValidationException");

// The declared constraints each row below breaks, as a clause must state them. Source:
// `smithy_query(query="shape", shape="PackageNamespace,AccountId,TagKey,AssetName,
// PackageGroupPattern")` — `PackageNamespace` @length 1..255 @pattern `^[^#/\s]+$`,
// `AccountId` @length 12..12 @pattern `^[0-9]{12}$`, `TagKey` @length 1..128 @pattern
// `^\P{C}+$`, `AssetName` @length 1..255 @pattern `^\P{C}+$`, `PackageGroupPattern`
// @length 2..520 @pattern `^[^\p{C}\p{IsWhitespace}]+$`.
//
// A clause quotes the expression without the whole-value anchors, and at a member naming a
// PACKAGE COORDINATE — which `namespace` is — with the abbreviated whitespace class written
// out (`tests/all/advertised_expression_rules.rs` pins which members those are).
const NAMESPACE_PATTERN: &str = r"[^#/\p{C}\p{IsWhitespace}]+";
const ACCOUNT_ID_PATTERN: &str = r"[0-9]{12}";
const TAG_KEY_PATTERN: &str = r"\P{C}+";
const ASSET_NAME_PATTERN: &str = r"\P{C}+";
const PACKAGE_GROUP_PATTERN: &str = r"[^\p{C}\p{IsWhitespace}]+";

const NAMESPACE_MAX: usize = 255;
const ACCOUNT_ID_MIN: usize = 12;
const TAG_KEY_MAX: usize = 128;
const ASSET_NAME_MAX: usize = 255;
const PACKAGE_GROUP_MIN: usize = 2;

// The two requirements this service judges a package group's identifier by that say what the
// value IS: a group's identifier is a PATH from the domain root whose first segment names the
// package format the group covers (or `*` for every format). Neither is modelled, so neither
// reaches the validating walk at all.
const NOT_A_PATH: &str = "Pattern must start with '/'.";
const NAMES_NO_FORMAT: &str =
    "Pattern must specify a package format or * to match all package formats.";

/// A control character: outside every `\P{C}`-style expression of this model, and the one way
/// to break those expressions without also changing the value's length.
const CONTROL: char = '\u{1}';

/// One row: a request, and the message the rule requires its 400 to carry.
struct Case {
    label: String,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    clauses: Vec<String>,
}

/// The one clause a broken requirement contributes.
fn clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement half of a `@pattern` clause.
fn pattern_requirement(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The requirement half of a `@length` ceiling clause.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement half of a `@length` floor clause.
fn at_least(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The counted envelope over `clauses`, joined the way AWS joins them.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// Assert one row: the status, the error code and the whole message, naming the case and the
/// actual answer on every failure.
fn assert_case(case: &Case, answer: &Answer) {
    let label = &case.label;
    assert_eq!(
        (answer.status, answer.code()),
        (INVALID.0, INVALID.1.to_string()),
        "case {label:?}: expected {INVALID:?}, got {} {:?} ({:?})",
        answer.status,
        answer.code(),
        answer.body
    );
    let expected = envelope(&case.clauses);
    assert_eq!(
        answer.message(),
        expected,
        "case {label:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
}

/// Drive every row and assert it.
async fn run(router: &MultiServiceRouter, cases: &[Case]) {
    for case in cases {
        let answer = call(router, case.method, &case.uri, case.body.clone()).await;
        assert_case(case, &answer);
    }
}

/// RULE 2 then 3: where one input breaks a `@length` bound and its `@pattern`, the BOUND clause
/// opens that input's clauses and the expression follows it.
///
/// Rows differ along the operation and its method (GET, DELETE, POST), where the offending
/// input travels (a query parameter and a body member nested in a list), which input carries it
/// (`namespace`, `domainOwner`, `tags.1.member.key`, `asset`), the shape it targets
/// (`PackageNamespace`, `AccountId`, `TagKey`, `AssetName`), which bound the value broke (the
/// ceiling and the floor) and how the expression is broken (a character the class excludes, a
/// length the expression cannot admit, and a control character).
#[tokio::test]
async fn a_modelled_bound_opens_an_inputs_clauses_and_its_expression_follows() {
    let router = emulator();

    // 256 characters with a `#` in them: past `PackageNamespace`'s 255-character ceiling AND
    // outside its expression, which admits no `#`.
    let hashed_namespace = format!("n#{}", "s".repeat(254));
    // 11 digits: under `AccountId`'s floor of 12, and outside its expression, which admits
    // exactly twelve.
    let short_account = "1".repeat(11);
    // 129 characters one of which is a control character: past `TagKey`'s 128-character ceiling
    // AND outside `\P{C}+`.
    let over_long_key = format!("{CONTROL}{}", "k".repeat(128));
    // The same for `AssetName`'s 255-character ceiling.
    let over_long_asset = format!("{}{CONTROL}", "a".repeat(255));

    let cases = vec![
        Case {
            label: "DescribePackage, namespace past its ceiling and outside its class"
                .to_string(),
            method: "GET",
            uri: format!(
                "/v1/package?domain=ok-domain&repository=ok-repo&format=npm&package=ok-package\
                 &namespace={}",
                encode_query(&hashed_namespace)
            ),
            body: None,
            clauses: vec![
                clause(&hashed_namespace, "namespace", &at_most(NAMESPACE_MAX)),
                clause(
                    &hashed_namespace,
                    "namespace",
                    &pattern_requirement(NAMESPACE_PATTERN),
                ),
            ],
        },
        Case {
            label: "DeleteDomain, domainOwner one digit under its floor".to_string(),
            method: "DELETE",
            uri: format!("/v1/domain?domain=ok-domain&domain-owner={short_account}"),
            body: None,
            clauses: vec![
                clause(&short_account, "domainOwner", &at_least(ACCOUNT_ID_MIN)),
                clause(
                    &short_account,
                    "domainOwner",
                    &pattern_requirement(ACCOUNT_ID_PATTERN),
                ),
            ],
        },
        Case {
            label: "TagResource, a tag key past its ceiling carrying a control character"
                .to_string(),
            method: "POST",
            uri: format!(
                "/v1/tag?resourceArn={}",
                encode_query("arn:aws:codeartifact:us-east-1:123456789012:domain/ok-domain")
            ),
            body: Some(json!({ "tags": [{ "key": over_long_key, "value": "v" }] })),
            clauses: vec![
                clause(&over_long_key, "tags.1.member.key", &at_most(TAG_KEY_MAX)),
                clause(
                    &over_long_key,
                    "tags.1.member.key",
                    &pattern_requirement(TAG_KEY_PATTERN),
                ),
            ],
        },
        Case {
            label: "GetPackageVersionAsset, asset past its ceiling carrying a control character"
                .to_string(),
            method: "GET",
            uri: format!(
                "/v1/package/version/asset?domain=ok-domain&repository=ok-repo&format=npm\
                 &package=ok-package&version=1.0.0&asset={}",
                encode_query(&over_long_asset)
            ),
            body: None,
            clauses: vec![
                clause(&over_long_asset, "asset", &at_most(ASSET_NAME_MAX)),
                clause(
                    &over_long_asset,
                    "asset",
                    &pattern_requirement(ASSET_NAME_PATTERN),
                ),
            ],
        },
    ];

    run(&router, &cases).await;
}

/// RULE 1: the requirement this service judges a package group's identifier against says what
/// the value IS, so it OPENS that input's clauses — ahead of the modelled bound that measures
/// the value and ahead of the modelled expression read over it.
///
/// Rows differ along the operation and its method (GET, PUT), which requirement the value
/// breaks (the leading separator and the format the path under it has to name), and which
/// modelled requirements it breaks beside it (a `@length` floor, a `@pattern`, and both at
/// once) — so the clause behind the opening one is a bound in one row and an expression in
/// another.
#[tokio::test]
async fn a_service_requirement_about_the_value_opens_an_inputs_clauses() {
    let router = emulator();

    // A value carrying a space: inside `PackageGroupPattern`'s length bounds, outside its
    // expression, and no path from the domain root.
    let spaced_group = "x y";
    // One control character: under the floor of 2, outside the expression, and no path either —
    // so one input earns three clauses of three different kinds.
    let control_group = CONTROL.to_string();

    let cases = vec![
        Case {
            label: "ListAllowedRepositoriesForGroup, the root separator alone".to_string(),
            method: "GET",
            uri: format!(
                "/v1/package-group-allowed-repositories?domain=ok-domain&package-group={}\
                 &originRestrictionType=EXTERNAL_UPSTREAM",
                encode_query("/")
            ),
            body: None,
            clauses: vec![
                clause("/", "packageGroup", NAMES_NO_FORMAT),
                clause("/", "packageGroup", &at_least(PACKAGE_GROUP_MIN)),
            ],
        },
        Case {
            label: "UpdatePackageGroupOriginConfiguration, a value that is no path".to_string(),
            method: "PUT",
            uri: "/v1/package-group-origin-configuration?domain=ok-domain&package-group=x"
                .to_string(),
            body: Some(json!({})),
            clauses: vec![
                clause("x", "packageGroup", NOT_A_PATH),
                clause("x", "packageGroup", &at_least(PACKAGE_GROUP_MIN)),
            ],
        },
        Case {
            label: "UpdatePackageGroupOriginConfiguration, a long enough value that is no path \
                    and outside its class"
                .to_string(),
            method: "PUT",
            uri: format!(
                "/v1/package-group-origin-configuration?domain=ok-domain&package-group={}",
                encode_query(spaced_group)
            ),
            body: Some(json!({})),
            clauses: vec![
                clause(spaced_group, "packageGroup", NOT_A_PATH),
                clause(
                    spaced_group,
                    "packageGroup",
                    &pattern_requirement(PACKAGE_GROUP_PATTERN),
                ),
            ],
        },
        Case {
            label: "ListAllowedRepositoriesForGroup, a control character under the floor and \
                    outside the class"
                .to_string(),
            method: "GET",
            uri: format!(
                "/v1/package-group-allowed-repositories?domain=ok-domain&package-group={}\
                 &originRestrictionType=EXTERNAL_UPSTREAM",
                encode_query(&control_group)
            ),
            body: None,
            clauses: vec![
                clause(&control_group, "packageGroup", NOT_A_PATH),
                clause(
                    &control_group,
                    "packageGroup",
                    &at_least(PACKAGE_GROUP_MIN),
                ),
                clause(
                    &control_group,
                    "packageGroup",
                    &pattern_requirement(PACKAGE_GROUP_PATTERN),
                ),
            ],
        },
    ];

    run(&router, &cases).await;
}

/// Both orders in ONE envelope: a request breaking a requirement of each kind at TWO inputs
/// carries each input's clauses in that input's own order — the service requirement ahead of
/// the bound at the package group, the bound ahead of the expression at the tag key — so
/// neither order can be the order the validating walk reported the violations in.
///
/// Asserted by the POSITION of each clause rather than on the whole message, because the order
/// BETWEEN inputs is the walk's and is no part of this rule.
#[tokio::test]
async fn each_input_keeps_its_own_clause_order_in_one_envelope() {
    let router = emulator();

    let over_long_key = format!("{CONTROL}{}", "k".repeat(128));
    let answer = call(
        &router,
        "POST",
        "/v1/package-group?domain=ok-domain",
        Some(json!({
            "packageGroup": "/",
            "tags": [{ "key": over_long_key, "value": "v" }],
        })),
    )
    .await;

    assert_eq!(
        (answer.status, answer.code()),
        (INVALID.0, INVALID.1.to_string()),
        "expected {INVALID:?}, got {} {:?} ({:?})",
        answer.status,
        answer.code(),
        answer.body
    );
    let message = answer.message();

    // (the case, the clause that must come first, the clause that must follow it)
    let ordered: Vec<(&str, String, String)> = vec![
        (
            "the package group states what the value is before the bound that measures it",
            clause("/", "packageGroup", NAMES_NO_FORMAT),
            clause("/", "packageGroup", &at_least(PACKAGE_GROUP_MIN)),
        ),
        (
            "the tag key states the bound that measures it before the expression read over it",
            clause(&over_long_key, "tags.1.member.key", &at_most(TAG_KEY_MAX)),
            clause(
                &over_long_key,
                "tags.1.member.key",
                &pattern_requirement(TAG_KEY_PATTERN),
            ),
        ),
    ];

    for (case, first, second) in &ordered {
        let opening = message.find(first.as_str());
        let following = message.find(second.as_str());
        match (opening, following) {
            (Some(opening), Some(following)) => assert!(
                opening < following,
                "case {case:?}: expected {first:?} before {second:?}, got {message:?}"
            ),
            _ => panic!("case {case:?}: expected both {first:?} and {second:?}, got {message:?}"),
        }
    }

    // One envelope over all four clauses, counted: every requirement the request broke is
    // stated once, whichever input and whichever kind it is.
    assert!(
        message.starts_with("4 validation errors detected: "),
        "expected one counted envelope over four clauses, got {message:?}"
    );
}
