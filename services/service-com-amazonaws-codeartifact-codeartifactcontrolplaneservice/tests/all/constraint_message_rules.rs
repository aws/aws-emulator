// SPDX-License-Identifier: CC0-1.0

//! How this service builds the `message` of a `400 ValidationException` — the refusal the
//! boundary answers a request that breaks a modelled constraint with — asserted end-to-end
//! over the wire.
//!
//! Every case drives a real `restJson1` request through the `MultiServiceRouter` the
//! production emulator serves with, so what is pinned here is the status, the error code and
//! the `message` a CodeArtifact client reads.
//!
//! The message is fixed text — `<N> validation error[s] detected: ` over one clause per
//! offending input, joined with `; `, each clause `Value '<value>' at '<member>' failed to
//! satisfy constraint: <requirement>` — and the three rules below are about the three
//! variable parts the builder chooses, each a property of the builder rather than of one
//! operation or one member:
//!
//! 1. ORDER. Where ONE input breaks a `@length` bound and its `@pattern`, the BOUND clause opens
//!    that input's clauses and the expression follows it, whichever bound the value broke: a
//!    value past its CEILING is reported as too long and then as the wrong shape, exactly as a
//!    value under its FLOOR is reported as too short and then as the wrong shape — the bound is a
//!    measure of the value the expression is then read over. The inputs themselves stay in the
//!    order the validating walk reports them.
//! 2. MEMBER NAME. A clause names the input as this service PUBLISHES it. That is the model's
//!    member name for every input but the package name, which the model declares `package`
//!    (bound to the query parameter `package`) and the service reports as `packageName`.
//! 3. VALUE. A clause quotes the value the caller submitted, WHOLE and verbatim, however long
//!    it is — never a prefix of it, and never an elision marker in place of the rest.
//! 4. COMPLETENESS. One envelope states every requirement the request broke: the ones this
//!    service enforces itself (a package group's identifier is a path from the domain root
//!    naming a package format, and is no longer than the longest identifier a group can have)
//!    beside the ones the model declares, with the modelled clauses opening that member's
//!    clauses in rule 1's order and the requirement the service judges the value against
//!    itself closing them.
//! 5. VALUE SET. A clause refusing a value outside an enumerated type lists that type's
//!    admissible values in the order this service's own value table is walked, which is
//!    neither the model's declaration order nor a sorted one.
//!
//! Each rule is asserted over a TABLE spanning the class rather than on one recorded example:
//! the rows differ along the operation, the HTTP method, which member carries the value, which
//! length bound it breaks (floor or ceiling) and how long the value is.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, emulator, Answer};

/// The status and error code every row here must answer: `ValidationException`, which
/// `smithy_query(query="digest")` lists among this service's common errors with
/// `@httpError 400`.
const INVALID: (u16, &str) = (400, "ValidationException");

// The `@pattern` of each member these tables exercise, as a clause must state it: the
// model's expression with the anchors removed, and — at a member naming a PACKAGE
// COORDINATE, which `PackageName` is — each abbreviated whitespace class written out as the
// two Unicode classes such a member publishes it as
// (`tests/all/advertised_expression_rules.rs` pins which members those are). Source:
// `smithy_query(query="shape", shape="DomainName,RepositoryName,PackageName")` — `DomainName`
// `^[a-z][a-z0-9\-]{0,48}[a-z0-9]$` (@length 2..50), `RepositoryName`
// `^[A-Za-z0-9][A-Za-z0-9._\-]{1,99}$` (@length 2..100), `PackageName` `^[^#/\s]+$`
// (@length 1..255).
const DOMAIN_NAME_PATTERN: &str = r"[a-z][a-z0-9\-]{0,48}[a-z0-9]";
/// `AccountId` — @length(min 12, max 12), @pattern `^[0-9]{12}$`. Source:
/// `smithy_query(query="shape", shape="AccountId")`.
const ACCOUNT_ID_PATTERN: &str = r"[0-9]{12}";
const REPOSITORY_NAME_PATTERN: &str = r"[A-Za-z0-9][A-Za-z0-9._\-]{1,99}";
const PACKAGE_NAME_PATTERN: &str = r"[^#/\p{C}\p{IsWhitespace}]+";
/// `AssetName` — @length(min 1, max 255), @pattern `\P{C}+`, and `TagKey` — @length(min 1,
/// max 128), @pattern `\P{C}+`. Source: `smithy_query(query="shape",
/// shape="AssetName,TagKey")`.
const ASSET_NAME_PATTERN: &str = r"\P{C}+";
const TAG_KEY_PATTERN: &str = r"\P{C}+";

/// The declared maximum of `Description` and `PackageGroupContactInfo`, and of
/// `PolicyDocument` — the longest value one of this service's clauses has to quote. Source:
/// `smithy_query(query="shape", shape="Description,PolicyDocument")`.
const DESCRIPTION_MAX: usize = 1000;
const POLICY_DOCUMENT_MAX: usize = 7168;

/// The elision the framework's own constraint walk renders a long value as, which no AWS
/// service emits: a prefix followed by a marker naming the value's byte count. RULE 3 is that
/// no part of it reaches a message.
const ELISION_MARKER: &str = "... [";

// RULE 4: the two requirements this service enforces on a `packageGroup`, which the model
// declares no pattern for beyond "no control characters" (`smithy_query(query="shape",
// shape="PackageGroupPattern")` — @length 2..520, @pattern `^[^\p{C}\p{IsWhitespace}]+$`): a
// group's identifier is a PATH from the domain root whose first segment names the package
// format the group covers (or `*` for every format).
const NOT_A_PATH: &str = "Pattern must start with '/'.";
const NAMES_NO_FORMAT: &str =
    "Pattern must specify a package format or * to match all package formats.";

/// RULE 4: the longest identifier a package group can have, and the requirement this service
/// states about a pattern longer than that beside the modelled ceiling clause. Source:
/// `smithy_query(query="shape", shape="PackageGroupPattern")` — @length 2..520.
const PACKAGE_GROUP_MAX: usize = 520;
const PATTERN_TOO_LONG: &str = "Pattern length must be less than 520 characters.";

/// One row: a request, and the message the rule requires its 400 to carry.
struct Case {
    label: String,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    message: String,
}

/// The one clause a constraint violation contributes.
fn clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement half of a `@pattern` clause, quoting `pattern` as the caller must see it.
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

/// The two clauses ONE value that breaks both a `@length` bound and its `@pattern` earns, in
/// the order this service states them: the BOUND opens the member's clauses and the expression
/// follows it, whichever bound the value broke.
fn bound_then_pattern(value: &str, member: &str, pattern: &str, bound: &str) -> Vec<String> {
    vec![
        clause(value, member, bound),
        clause(value, member, &pattern_requirement(pattern)),
    ]
}

/// The counted envelope over `clauses`, joined the way AWS joins them.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// Assert one row, naming the case and the actual answer on every failure.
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
    let got = answer.message();
    if got != case.message {
        let at = got
            .bytes()
            .zip(case.message.bytes())
            .position(|(one, other)| one != other)
            .unwrap_or_else(|| got.len().min(case.message.len()));
        let from = at.saturating_sub(40);
        panic!(
            "case {label:?}: differ at byte {at} (expected {} bytes, got {}): expected {:?}, \
             got {:?}",
            case.message.len(),
            got.len(),
            &case.message[from..(at + 40).min(case.message.len())],
            &got[from..(at + 40).min(got.len())]
        );
    }
}

/// Drive every row and assert it.
async fn run(router: &MultiServiceRouter, cases: &[Case]) {
    for case in cases {
        let answer = call(router, case.method, &case.uri, case.body.clone()).await;
        assert_case(case, &answer);
    }
}

/// RULE 1: a member that breaks a `@length` bound and its `@pattern` is refused with the BOUND
/// clause first and the expression behind it, whichever bound the value broke.
///
/// Rows differ along the operation and its method (DELETE, GET, POST), the member that
/// carries the value (`domain`, `repository`, `repositoryPrefix`, `administratorAccount`,
/// `package`, `asset`), the shape it targets, and which bound it breaks — the ceiling (a
/// value past the longest the expression admits) and the floor (a value shorter than the
/// expression's own minimum, the empty value included).
#[tokio::test]
async fn a_members_length_bound_opens_its_clauses_and_its_expression_follows() {
    let router = emulator();

    // 51 lowercase characters: past `DomainName`'s 50-character ceiling, and so past the
    // longest value its expression admits.
    let over_long_domain = format!("d{}e", "x".repeat(49));
    // 101 characters, the same for `RepositoryName`'s 100-character ceiling.
    let over_long_repository = format!("R{}9", "n".repeat(99));
    // 256 characters with a `/` in them: past `PackageName`'s 255-character ceiling AND
    // outside its expression, which admits no `/`. Sent percent-encoded; the clause quotes
    // the decoded value the caller submitted.
    let slashed_package = format!("p/{}", "k".repeat(254));
    let encoded_package = slashed_package.replace('/', "%2F");

    // 13 digits: past `AccountId`'s 12-character ceiling, and outside its expression, which
    // admits exactly twelve. Source: `smithy_query(query="shape", shape="AccountId")` —
    // @length 12..12, @pattern `^[0-9]{12}$`.
    let over_long_account = "1".repeat(13);

    let cases = vec![
        Case {
            label: "DeleteDomainPermissionsPolicy, domain past its ceiling".to_string(),
            method: "DELETE",
            uri: format!("/v1/domain/permissions/policy?domain={over_long_domain}"),
            body: None,
            message: envelope(&bound_then_pattern(
                &over_long_domain,
                "domain",
                DOMAIN_NAME_PATTERN,
                &at_most(50),
            )),
        },
        Case {
            label: "GetDomainPermissionsPolicy, domain under its floor".to_string(),
            method: "GET",
            uri: "/v1/domain/permissions/policy?domain=q".to_string(),
            body: None,
            message: envelope(&bound_then_pattern(
                "q",
                "domain",
                DOMAIN_NAME_PATTERN,
                &at_least(2),
            )),
        },
        Case {
            label: "GetRepositoryPermissionsPolicy, repository under its floor".to_string(),
            method: "GET",
            uri: "/v1/repository/permissions/policy?domain=ok-domain&repository=r".to_string(),
            body: None,
            message: envelope(&bound_then_pattern(
                "r",
                "repository",
                REPOSITORY_NAME_PATTERN,
                &at_least(2),
            )),
        },
        Case {
            label: "DescribeRepository, repository past its ceiling".to_string(),
            method: "GET",
            uri: format!("/v1/repository?domain=ok-domain&repository={over_long_repository}"),
            body: None,
            message: envelope(&bound_then_pattern(
                &over_long_repository,
                "repository",
                REPOSITORY_NAME_PATTERN,
                &at_most(100),
            )),
        },
        Case {
            label: "ListRepositories, repositoryPrefix under its floor".to_string(),
            method: "POST",
            uri: "/v1/repositories?repository-prefix=s".to_string(),
            body: Some(json!({})),
            message: envelope(&bound_then_pattern(
                "s",
                "repositoryPrefix",
                REPOSITORY_NAME_PATTERN,
                &at_least(2),
            )),
        },
        Case {
            label: "ListRepositories, repositoryPrefix past its ceiling".to_string(),
            method: "POST",
            uri: format!("/v1/repositories?repository-prefix={over_long_repository}"),
            body: Some(json!({})),
            message: envelope(&bound_then_pattern(
                &over_long_repository,
                "repositoryPrefix",
                REPOSITORY_NAME_PATTERN,
                &at_most(100),
            )),
        },
        Case {
            label: "ListRepositoriesInDomain, administratorAccount past its ceiling".to_string(),
            method: "POST",
            uri: format!(
                "/v1/domain/repositories?domain=ok-domain\
                 &administrator-account={over_long_account}"
            ),
            body: Some(json!({})),
            message: envelope(&bound_then_pattern(
                &over_long_account,
                "administratorAccount",
                ACCOUNT_ID_PATTERN,
                &at_most(12),
            )),
        },
        Case {
            label: "ListRepositoriesInDomain, administratorAccount under its floor".to_string(),
            method: "POST",
            uri: "/v1/domain/repositories?domain=ok-domain&administrator-account=12345678901"
                .to_string(),
            body: Some(json!({})),
            message: envelope(&bound_then_pattern(
                "12345678901",
                "administratorAccount",
                ACCOUNT_ID_PATTERN,
                &at_least(12),
            )),
        },
        Case {
            label: "CreateRepository, repository one character under its floor".to_string(),
            method: "POST",
            uri: "/v1/repository?domain=ok-domain&repository=Z".to_string(),
            body: Some(json!({})),
            message: envelope(&bound_then_pattern(
                "Z",
                "repository",
                REPOSITORY_NAME_PATTERN,
                &at_least(2),
            )),
        },
        Case {
            label: "ListAllowedRepositoriesForGroup, domain past its ceiling".to_string(),
            method: "GET",
            uri: format!(
                "/v1/package-group-allowed-repositories?domain={over_long_domain}\
                 &package-group=%2Fnpm%2F*&originRestrictionType=EXTERNAL_UPSTREAM"
            ),
            body: None,
            message: envelope(&bound_then_pattern(
                &over_long_domain,
                "domain",
                DOMAIN_NAME_PATTERN,
                &at_most(50),
            )),
        },
        Case {
            label: "ListPackages, domain past its ceiling".to_string(),
            method: "POST",
            uri: format!("/v1/packages?domain={over_long_domain}&repository=ok-repo"),
            body: Some(json!({})),
            message: envelope(&bound_then_pattern(
                &over_long_domain,
                "domain",
                DOMAIN_NAME_PATTERN,
                &at_most(50),
            )),
        },
        Case {
            label: "CreateDomain, domain under its floor".to_string(),
            method: "POST",
            uri: "/v1/domain?domain=A".to_string(),
            body: Some(json!({})),
            message: envelope(&bound_then_pattern(
                "A",
                "domain",
                DOMAIN_NAME_PATTERN,
                &at_least(2),
            )),
        },
        Case {
            // The floor a value meets by being EMPTY, on a member the clause quotes as the
            // empty string: the floor opens the clauses and the expression follows it.
            label: "GetPackageVersionAsset, asset under its floor".to_string(),
            method: "GET",
            uri: "/v1/package/version/asset?domain=ok-domain&repository=ok-repo&format=npm\
                  &package=pkg&version=1.0.0&asset="
                .to_string(),
            body: None,
            message: envelope(&bound_then_pattern(
                "",
                "asset",
                ASSET_NAME_PATTERN,
                &at_least(1),
            )),
        },
        Case {
            // A floor broken inside a LIST member, so the clause names an element path
            // rather than a top-level member.
            label: "CreatePackageGroup, an empty tag key under its floor".to_string(),
            method: "POST",
            uri: "/v1/package-group?domain=ok-domain".to_string(),
            body: Some(json!({
                "packageGroup": "/npm/*",
                "tags": [{"key": "", "value": "v"}],
            })),
            message: envelope(&bound_then_pattern(
                "",
                "tags.1.member.key",
                TAG_KEY_PATTERN,
                &at_least(1),
            )),
        },
        Case {
            // RULES 1, 2 and 3 at once: the bound clause first, the package name
            // published as `packageName`, and a 256-character value quoted whole.
            label: "GetAssociatedPackageGroup, package outside its expression and past its \
                    ceiling"
                .to_string(),
            method: "GET",
            uri: format!(
                "/v1/get-associated-package-group?domain=ok-domain&format=npm\
                 &package={encoded_package}"
            ),
            body: None,
            message: envelope(&bound_then_pattern(
                &slashed_package,
                "packageName",
                PACKAGE_NAME_PATTERN,
                &at_most(255),
            )),
        },
    ];

    run(&router, &cases).await;

    // No row above reached a handler, so nothing was stored: the refusals are the
    // boundary's, before any state was touched.
    let nothing_stored = call(&router, "GET", "/v1/domain?domain=ok-domain", None).await;
    assert_eq!(
        nothing_stored.status, 404,
        "a refused request must store nothing, got {} ({:?})",
        nothing_stored.status, nothing_stored.body
    );
}

/// RULE 1 where ONE request breaks the bound and the expression of MORE THAN ONE input: each
/// input's own clauses run bound-then-expression, and the inputs themselves stay in the order
/// the validating walk reports them — so the order inside a member is a property of the
/// requirement class and the order between members is the walk's.
///
/// The rows differ along which bound each input broke, so one row has both inputs past their
/// ceiling, one has both under their floor, and one mixes a ceiling with a floor: the pairing
/// cannot be read off the row.
#[tokio::test]
async fn each_input_states_its_own_bound_before_its_own_expression() {
    let router = emulator();

    // 51 lowercase characters: past `DomainName`'s 50-character ceiling, and 101 for
    // `RepositoryName`'s 100-character ceiling. Each shape's expression admits no value longer
    // than its ceiling and none shorter than its floor, so every value below breaks both.
    let over_long_domain = format!("d{}e", "x".repeat(49));
    let over_long_repository = format!("R{}9", "n".repeat(99));

    // (case, the domain, the bound its clause states, the repository, the bound its clause
    // states)
    let rows: Vec<(&str, String, String, String, String)> = vec![
        (
            "both inputs past their ceiling",
            over_long_domain.clone(),
            at_most(50),
            over_long_repository.clone(),
            at_most(100),
        ),
        (
            "both inputs under their floor",
            "A".to_string(),
            at_least(2),
            "Z".to_string(),
            at_least(2),
        ),
        (
            "the domain past its ceiling and the repository under its floor",
            over_long_domain.clone(),
            at_most(50),
            "Z".to_string(),
            at_least(2),
        ),
    ];

    let cases: Vec<Case> = rows
        .into_iter()
        .map(|(case, domain, domain_bound, repository, repository_bound)| {
            let mut clauses = bound_then_pattern(&domain, "domain", DOMAIN_NAME_PATTERN, &domain_bound);
            clauses.extend(bound_then_pattern(
                &repository,
                "repository",
                REPOSITORY_NAME_PATTERN,
                &repository_bound,
            ));
            Case {
                label: format!("CreateRepository, {case}"),
                method: "POST",
                uri: format!("/v1/repository?domain={domain}&repository={repository}"),
                body: Some(json!({})),
                message: envelope(&clauses),
            }
        })
        .collect();

    run(&router, &cases).await;
}

/// RULE 2: the package-name input is named `packageName`, at every operation that takes it.
///
/// Rows differ along the operation and its method (GET, POST, DELETE) and the position of the
/// package coordinate in the request, and every row sends a package name one character past
/// the 255 its shape admits while satisfying that shape's expression, so the length ceiling is
/// the only constraint broken.
#[tokio::test]
async fn the_package_name_input_is_named_as_the_service_publishes_it() {
    let router = emulator();

    let over_long_package = "p".repeat(256);
    let expected = envelope(&[clause(
        &over_long_package,
        "packageName",
        &at_most(255),
    )]);
    let coordinate = format!(
        "domain=ok-domain&repository=ok-repo&format=npm&package={over_long_package}"
    );

    let cases = vec![
        Case {
            label: "GetAssociatedPackageGroup".to_string(),
            method: "GET",
            uri: format!(
                "/v1/get-associated-package-group?domain=ok-domain&format=npm\
                 &package={over_long_package}"
            ),
            body: None,
            message: expected.clone(),
        },
        Case {
            label: "GetPackageVersionReadme".to_string(),
            method: "GET",
            uri: format!("/v1/package/version/readme?{coordinate}&version=1.0.0"),
            body: None,
            message: expected.clone(),
        },
        Case {
            label: "DescribePackage".to_string(),
            method: "GET",
            uri: format!("/v1/package?{coordinate}"),
            body: None,
            message: expected.clone(),
        },
        Case {
            label: "DeletePackage".to_string(),
            method: "DELETE",
            uri: format!("/v1/package?{coordinate}"),
            body: None,
            message: expected.clone(),
        },
        Case {
            label: "ListPackageVersions".to_string(),
            method: "POST",
            uri: format!("/v1/package/versions?{coordinate}"),
            body: Some(json!({})),
            message: expected.clone(),
        },
    ];

    run(&router, &cases).await;

    // The member the MODEL declares is never the name a clause states for that input, and
    // every other member keeps the name the model gives it — `namespace`, the coordinate's
    // sibling, is reported under its own.
    for case in &cases {
        let answer = call(&router, case.method, &case.uri, case.body.clone()).await;
        assert!(
            !answer.message().contains("at 'package'"),
            "case {:?}: the package-name input is never named 'package', got {:?}",
            case.label,
            answer.message()
        );
    }
    let namespace = call(
        &router,
        "GET",
        &format!(
            "/v1/package?domain=ok-domain&repository=ok-repo&format=maven&package=ok-package\
             &namespace={}",
            "n".repeat(256)
        ),
        None,
    )
    .await;
    assert_eq!(
        namespace.message(),
        envelope(&[clause(&"n".repeat(256), "namespace", &at_most(255))]),
        "a sibling member keeps the name the model gives it, got {:?}",
        namespace.body
    );
}

/// RULE 4: one envelope states every requirement the request broke — the ones this service
/// enforces on a `packageGroup` beside the bounds the model declares — with a requirement about
/// the identifier's SHAPE opening that member's clauses and one about its SIZE closing them,
/// behind the modelled bound it restates.
///
/// Rows differ along the operation and its method (PUT, POST, GET), where the member travels
/// (a body member and a query parameter) and which requirement the value breaks: the leading
/// separator, the format the path under it has to name, and the longest identifier a group can
/// have.
#[tokio::test]
async fn a_service_requirement_is_stated_beside_the_modelled_ones() {
    let router = emulator();

    // `/` is a path from the domain root that names nothing under it, and is one character
    // short of `PackageGroupPattern`'s modelled floor of 2 — so it breaks one requirement of
    // each kind.
    let root_only = envelope(&[
        clause("/", "packageGroup", NAMES_NO_FORMAT),
        clause("/", "packageGroup", &at_least(2)),
    ]);
    // `x` is no path at all, and is also one character short.
    let not_a_path = envelope(&[
        clause("x", "packageGroup", NOT_A_PATH),
        clause("x", "packageGroup", &at_least(2)),
    ]);
    // A path that names a format and says how it matches, one character past the longest
    // identifier a group can have: it breaks the modelled ceiling AND the requirement this
    // service states about a pattern's length, and the ceiling opens the clauses.
    let over_long_group = format!("/generic/{}*", "p".repeat(PACKAGE_GROUP_MAX - 9));
    let past_the_ceiling = envelope(&[
        clause(&over_long_group, "packageGroup", &at_most(PACKAGE_GROUP_MAX)),
        clause(&over_long_group, "packageGroup", PATTERN_TOO_LONG),
    ]);

    let cases = vec![
        Case {
            label: "UpdatePackageGroup, the root separator alone".to_string(),
            method: "PUT",
            uri: "/v1/package-group?domain=ok-domain".to_string(),
            body: Some(json!({ "packageGroup": "/" })),
            message: root_only.clone(),
        },
        Case {
            label: "CreatePackageGroup, the root separator alone".to_string(),
            method: "POST",
            uri: "/v1/package-group?domain=ok-domain".to_string(),
            body: Some(json!({ "packageGroup": "/" })),
            message: root_only.clone(),
        },
        Case {
            label: "DescribePackageGroup, the root separator alone".to_string(),
            method: "GET",
            uri: "/v1/package-group?domain=ok-domain&package-group=%2F".to_string(),
            body: None,
            message: root_only,
        },
        Case {
            label: "ListSubPackageGroups, a value that is no path".to_string(),
            method: "POST",
            uri: "/v1/package-groups/sub-groups?domain=ok-domain&package-group=x".to_string(),
            body: Some(json!({})),
            message: not_a_path.clone(),
        },
        Case {
            label: "UpdatePackageGroup, a value that is no path".to_string(),
            method: "PUT",
            uri: "/v1/package-group?domain=ok-domain".to_string(),
            body: Some(json!({ "packageGroup": "x" })),
            message: not_a_path,
        },
        Case {
            label: "CreatePackageGroup, a pattern past the longest a group can have".to_string(),
            method: "POST",
            uri: "/v1/package-group?domain=ok-domain".to_string(),
            body: Some(json!({ "packageGroup": over_long_group })),
            message: past_the_ceiling.clone(),
        },
        Case {
            label: "DescribePackageGroup, a pattern past the longest a group can have"
                .to_string(),
            method: "GET",
            uri: format!(
                "/v1/package-group?domain=ok-domain&package-group={}",
                over_long_group.replace('/', "%2F")
            ),
            body: None,
            message: past_the_ceiling,
        },
    ];

    run(&router, &cases).await;

    // A value the MODEL admits breaks the same requirement in the same words, stated as the
    // one error it is: the envelope carries every requirement broken and no more. `//` is two
    // characters, so it clears the modelled floor while still naming no format.
    let domain = "shape-rules";
    assert_eq!(
        crate::harness::create_domain(&router, domain, None)
            .await
            .status,
        200,
        "setup: the domain must be created"
    );
    for (pattern, requirement) in [("//", NAMES_NO_FORMAT), ("npm/*", NOT_A_PATH)] {
        let answer = call(
            &router,
            "GET",
            &format!(
                "/v1/package-group?domain={domain}&package-group={}",
                pattern.replace('/', "%2F")
            ),
            None,
        )
        .await;
        assert_eq!(
            (answer.status, answer.code(), answer.message()),
            (
                INVALID.0,
                INVALID.1.to_string(),
                envelope(&[clause(pattern, "packageGroup", requirement)])
            ),
            "case {pattern:?}: expected the one-error envelope for the requirement it broke, \
             got {answer:?}"
        );
    }

    // And a pattern that satisfies both is served rather than refused.
    let created = call(
        &router,
        "POST",
        &format!("/v1/package-group?domain={domain}"),
        Some(json!({ "packageGroup": "/npm/*" })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "a pattern that names a format under the root is accepted, got {created:?}"
    );
}

/// RULE 3: the value a clause quotes is the one the caller submitted, whole — no prefix of it
/// and no elision marker, however long it is.
///
/// Rows differ along the member and the shape it targets (`description` and `contactInfo`,
/// 1000 characters; `policyDocument`, 7168; `domain`, 50), where the member travels (a body
/// member and a query parameter), and the length of the value — just past its bound, and far
/// past it.
#[tokio::test]
async fn a_refused_value_is_quoted_whole() {
    let router = emulator();

    let long_description = "d".repeat(DESCRIPTION_MAX + 1);
    let longer_description = "e".repeat(DESCRIPTION_MAX * 3);
    let long_policy = "p".repeat(POLICY_DOCUMENT_MAX + 1);
    let long_domain = "x".repeat(600);

    let cases = vec![
        Case {
            label: "UpdatePackageGroup, description one past its maximum".to_string(),
            method: "PUT",
            uri: "/v1/package-group?domain=ok-domain".to_string(),
            body: Some(json!({
                "packageGroup": "/npm/*",
                "description": long_description,
            })),
            message: envelope(&[clause(
                &long_description,
                "description",
                &at_most(DESCRIPTION_MAX),
            )]),
        },
        Case {
            label: "UpdatePackageGroup, contactInfo far past its maximum".to_string(),
            method: "PUT",
            uri: "/v1/package-group?domain=ok-domain".to_string(),
            body: Some(json!({
                "packageGroup": "/npm/*",
                "contactInfo": longer_description,
            })),
            message: envelope(&[clause(
                &longer_description,
                "contactInfo",
                &at_most(DESCRIPTION_MAX),
            )]),
        },
        Case {
            label: "CreateRepository, description one past its maximum".to_string(),
            method: "POST",
            uri: "/v1/repository?domain=ok-domain&repository=ok-repo".to_string(),
            body: Some(json!({ "description": long_description })),
            message: envelope(&[clause(
                &long_description,
                "description",
                &at_most(DESCRIPTION_MAX),
            )]),
        },
        Case {
            // `PutDomainPermissionsPolicy` binds neither member to the URI
            // (`smithy_query(query="operation")`), so both travel in the body.
            label: "PutDomainPermissionsPolicy, policyDocument one past its maximum".to_string(),
            method: "PUT",
            uri: "/v1/domain/permissions/policy".to_string(),
            body: Some(json!({ "domain": "ok-domain", "policyDocument": long_policy })),
            message: envelope(&[clause(
                &long_policy,
                "policyDocument",
                &at_most(POLICY_DOCUMENT_MAX),
            )]),
        },
        Case {
            label: "DescribeDomain, a query member far past its maximum".to_string(),
            method: "GET",
            uri: format!("/v1/domain?domain={long_domain}"),
            body: None,
            // The same value is quoted whole in BOTH clauses of one message.
            message: envelope(&bound_then_pattern(
                &long_domain,
                "domain",
                DOMAIN_NAME_PATTERN,
                &at_most(50),
            )),
        },
    ];

    run(&router, &cases).await;

    for case in &cases {
        let answer = call(&router, case.method, &case.uri, case.body.clone()).await;
        assert!(
            !answer.message().contains(ELISION_MARKER),
            "case {:?}: a quoted value carries no elision marker, got {:?}",
            case.label,
            answer.message()
        );
    }
}

/// The requirement half of an enum clause: the admissible values, bracketed and joined, in
/// the order this service states them.
fn enum_requirement(values: &[&str]) -> String {
    format!("Member must satisfy enum value set: [{}]", values.join(", "))
}

// RULE 5: the value sets these rows pin, each listed in the order this service states it,
// which is neither the model's declaration order nor a sorted one. The VALUES are the
// model's (`smithy_query(query="shape",
// shape="PackageVersionStatus,EndpointType,PackageFormat,PackageGroupOriginRestrictionMode")`
// — `PackageVersionStatus` declared Published, Unfinished, Unlisted, Archived, Disposed,
// Deleted; `EndpointType` dualstack, ipv4; `PackageFormat` npm, pypi, maven, nuget, generic,
// ruby, swift, cargo; `PackageGroupOriginRestrictionMode` ALLOW,
// ALLOW_SPECIFIC_REPOSITORIES, BLOCK, INHERIT); the ORDER below is the service's.
const PACKAGE_VERSION_STATUS_SET: &[&str] = &[
    "Archived",
    "Disposed",
    "Unfinished",
    "Published",
    "Unlisted",
    "Deleted",
];
const ENDPOINT_TYPE_SET: &[&str] = &["ipv4", "dualstack"];
const PACKAGE_FORMAT_SET: &[&str] = &[
    "pypi", "maven", "npm", "nuget", "swift", "generic", "ruby", "cargo",
];
const ORIGIN_RESTRICTION_MODE_SET: &[&str] =
    &["ALLOW", "BLOCK", "INHERIT", "ALLOW_SPECIFIC_REPOSITORIES"];

/// RULE 5: a value outside an enumerated type is refused with that type's values listed in
/// the order this service states them.
///
/// Rows differ along the operation and its method (POST, GET), the member carrying the value
/// (`status`, `format`, `endpointType`) and the enumerated type it targets — a six-value set,
/// an eight-value set (two of whose values share a bucket of the service's table) and a
/// two-value set.
#[tokio::test]
async fn an_enum_value_set_is_listed_in_the_order_this_service_states_it() {
    let router = emulator();

    let coordinate = "domain=ok-domain&repository=ok-repo&format=npm&package=ok-package";

    let cases = vec![
        Case {
            label: "ListPackageVersions, status outside PackageVersionStatus".to_string(),
            method: "POST",
            uri: format!("/v1/package/versions?{coordinate}&status=Hidden"),
            body: Some(json!({})),
            message: envelope(&[clause(
                "Hidden",
                "status",
                &enum_requirement(PACKAGE_VERSION_STATUS_SET),
            )]),
        },
        Case {
            label: "ListPackages, format outside PackageFormat".to_string(),
            method: "POST",
            uri: "/v1/packages?domain=ok-domain&repository=ok-repo&format=rpm".to_string(),
            body: Some(json!({})),
            message: envelope(&[clause(
                "rpm",
                "format",
                &enum_requirement(PACKAGE_FORMAT_SET),
            )]),
        },
        Case {
            label: "GetRepositoryEndpoint, endpointType outside EndpointType".to_string(),
            method: "GET",
            uri: "/v1/repository/endpoint?domain=ok-domain&repository=ok-repo&format=npm\
                  &endpointType=ipv6"
                .to_string(),
            body: None,
            message: envelope(&[clause(
                "ipv6",
                "endpointType",
                &enum_requirement(ENDPOINT_TYPE_SET),
            )]),
        },
    ];

    run(&router, &cases).await;

    // A set this service's own handler judges rather than the boundary — the mode of a
    // `restrictions` entry — is listed in that same order, so one type is stated alike
    // wherever the clause is composed.
    let domain = "enum-value-sets";
    assert_eq!(
        crate::harness::create_domain(&router, domain, None)
            .await
            .status,
        200,
        "setup: the domain must be created"
    );
    assert_eq!(
        call(
            &router,
            "POST",
            &format!("/v1/package-group?domain={domain}"),
            Some(json!({ "packageGroup": "/npm/*" })),
        )
        .await
        .status,
        200,
        "setup: the package group must be created"
    );
    let refused = call(
        &router,
        "PUT",
        &format!("/v1/package-group-origin-configuration?domain={domain}&package-group=%2Fnpm%2F*"),
        Some(json!({ "restrictions": { "PUBLISH": "DENY" } })),
    )
    .await;
    let requirement = enum_requirement(ORIGIN_RESTRICTION_MODE_SET);
    assert_eq!(
        (refused.status, refused.code()),
        (INVALID.0, INVALID.1.to_string()),
        "a mode outside the type is refused, got {refused:?}"
    );
    assert!(
        refused.message().contains(&requirement),
        "a handler-judged value set is listed in the same order: expected {requirement:?} in \
         {:?}",
        refused.message()
    );
}

/// RULE 1 over the operations that WRITE: a create, a put, an update, a batch copy and a batch
/// disposal all state the `@length` bound the offending input broke ahead of its expression,
/// exactly as the reads and the lists above do — the order is a property of the builder rather
/// than of one operation.
///
/// Rows differ along the operation and its method (POST, PUT), where the offending input
/// travels (a query parameter and a body member), which input carries it (`domain`,
/// `domainOwner`, `repository`, `destinationRepository`), the shape it targets (`DomainName`
/// @length 2..50, `AccountId` @length 12..12, `RepositoryName` @length 2..100), which bound the
/// value broke (the ceiling and the floor, each on more than one shape) and how far past that
/// bound it is (one character, and four times the ceiling). Each shape's expression admits no
/// value longer than its ceiling and none shorter than its floor, so every value below breaks
/// the bound and the expression.
#[tokio::test]
async fn the_write_operations_state_the_length_bound_before_the_expression() {
    let router = emulator();

    // 51 lowercase characters: one past `DomainName`'s ceiling, and so past the longest value
    // its expression admits.
    let over_long_domain = format!("d{}e", "x".repeat(49));
    // 200 characters, the same bound broken four times over.
    let far_longer_domain = format!("d{}e", "x".repeat(198));
    // 101 characters, the same for `RepositoryName`'s 100-character ceiling.
    let over_long_repository = format!("R{}9", "n".repeat(99));
    // 13 digits: one past `AccountId`'s 12-character ceiling, which its expression fixes too.
    let over_long_account = "1".repeat(13);
    // 11 digits: one under the same shape's 12-character floor, which its expression fixes too.
    let short_account = "1".repeat(11);

    // The two clauses a `domain` past its ceiling earns, in the order the rule requires.
    let domain_ceiling = |value: &str| {
        envelope(&bound_then_pattern(
            value,
            "domain",
            DOMAIN_NAME_PATTERN,
            &at_most(50),
        ))
    };
    // A policy document every row that needs one sends, inside `PolicyDocument`'s bounds.
    let policy = json!({ "Version": "2012-10-17", "Statement": [] }).to_string();

    let cases = vec![
        Case {
            label: "CreatePackageGroup, domain past its ceiling".to_string(),
            method: "POST",
            uri: format!("/v1/package-group?domain={over_long_domain}"),
            body: Some(json!({ "packageGroup": "/npm/*" })),
            message: domain_ceiling(&over_long_domain),
        },
        Case {
            label: "CreateRepository, domain four times past its ceiling".to_string(),
            method: "POST",
            uri: format!("/v1/repository?domain={far_longer_domain}&repository=ok-repo"),
            body: Some(json!({})),
            message: domain_ceiling(&far_longer_domain),
        },
        Case {
            // `PutDomainPermissionsPolicy` carries `domain` in the BODY rather than in the
            // query string, so the same rule is asserted on a body member too.
            label: "PutDomainPermissionsPolicy, domain past its ceiling".to_string(),
            method: "PUT",
            uri: "/v1/domain/permissions/policy".to_string(),
            body: Some(json!({ "domain": over_long_domain, "policyDocument": policy })),
            message: domain_ceiling(&over_long_domain),
        },
        Case {
            label: "PutPackageOriginConfiguration, domain past its ceiling".to_string(),
            method: "POST",
            uri: format!(
                "/v1/package?domain={over_long_domain}&repository=ok-repo&format=npm\
                 &package=ok-package"
            ),
            body: Some(json!({
                "restrictions": { "publish": "ALLOW", "upstream": "ALLOW" },
            })),
            message: domain_ceiling(&over_long_domain),
        },
        Case {
            label: "PutRepositoryPermissionsPolicy, domain past its ceiling".to_string(),
            method: "PUT",
            uri: format!(
                "/v1/repository/permissions/policy?domain={over_long_domain}&repository=ok-repo"
            ),
            body: Some(json!({ "policyDocument": policy })),
            message: domain_ceiling(&over_long_domain),
        },
        Case {
            label: "UpdateRepository, domain past its ceiling".to_string(),
            method: "PUT",
            uri: format!("/v1/repository?domain={over_long_domain}&repository=ok-repo"),
            body: Some(json!({})),
            message: domain_ceiling(&over_long_domain),
        },
        Case {
            label: "UpdatePackageVersionsStatus, domain past its ceiling".to_string(),
            method: "POST",
            uri: format!(
                "/v1/package/versions/update_status?domain={over_long_domain}\
                 &repository=ok-repo&format=npm&package=ok-package"
            ),
            body: Some(json!({ "versions": ["1.0.0"], "targetStatus": "Archived" })),
            message: domain_ceiling(&over_long_domain),
        },
        Case {
            label: "DisposePackageVersions, domain past its ceiling".to_string(),
            method: "POST",
            uri: format!(
                "/v1/package/versions/dispose?domain={over_long_domain}&repository=ok-repo\
                 &format=npm&package=ok-package"
            ),
            body: Some(json!({ "versions": ["1.0.0"] })),
            message: domain_ceiling(&over_long_domain),
        },
        Case {
            // The FLOOR of the same input at a write: too short, then the wrong shape — the
            // same order the ceiling rows above state.
            label: "UpdateRepository, domain under its floor".to_string(),
            method: "PUT",
            uri: "/v1/repository?domain=A&repository=ok-repo".to_string(),
            body: Some(json!({})),
            message: envelope(&bound_then_pattern(
                "A",
                "domain",
                DOMAIN_NAME_PATTERN,
                &at_least(2),
            )),
        },
        Case {
            // Another input and another shape at a write: a repository name past its ceiling.
            label: "UpdatePackageVersionsStatus, repository past its ceiling".to_string(),
            method: "POST",
            uri: format!(
                "/v1/package/versions/update_status?domain=ok-domain\
                 &repository={over_long_repository}&format=npm&package=ok-package"
            ),
            body: Some(json!({ "versions": ["1.0.0"], "targetStatus": "Archived" })),
            message: envelope(&bound_then_pattern(
                &over_long_repository,
                "repository",
                REPOSITORY_NAME_PATTERN,
                &at_most(100),
            )),
        },
        Case {
            label: "PutRepositoryPermissionsPolicy, repository under its floor".to_string(),
            method: "PUT",
            uri: "/v1/repository/permissions/policy?domain=ok-domain&repository=Z".to_string(),
            body: Some(json!({ "policyDocument": policy })),
            message: envelope(&bound_then_pattern(
                "Z",
                "repository",
                REPOSITORY_NAME_PATTERN,
                &at_least(2),
            )),
        },
        Case {
            // A batch COPY, whose offending input travels beside two repository inputs.
            label: "CopyPackageVersions, domain past its ceiling".to_string(),
            method: "POST",
            uri: format!(
                "/v1/package/versions/copy?domain={over_long_domain}&source-repository=ok-repo\
                 &destination-repository=other-repo&format=npm&package=ok-package"
            ),
            body: Some(json!({ "versions": ["1.0.0"] })),
            message: domain_ceiling(&over_long_domain),
        },
        Case {
            // The same operation's OTHER repository input, under its floor: the bound still
            // opens that input's clauses.
            label: "CopyPackageVersions, destinationRepository under its floor".to_string(),
            method: "POST",
            uri: "/v1/package/versions/copy?domain=ok-domain&source-repository=ok-repo\
                  &destination-repository=Z&format=npm&package=ok-package"
                .to_string(),
            body: Some(json!({ "versions": ["1.0.0"] })),
            message: envelope(&bound_then_pattern(
                "Z",
                "destinationRepository",
                REPOSITORY_NAME_PATTERN,
                &at_least(2),
            )),
        },
        Case {
            label: "UpdatePackageGroupOriginConfiguration, domain past its ceiling".to_string(),
            method: "PUT",
            uri: format!(
                "/v1/package-group-origin-configuration?domain={over_long_domain}\
                 &package-group=%2Fnpm%2F*"
            ),
            body: Some(json!({ "restrictions": { "PUBLISH": "ALLOW" } })),
            message: domain_ceiling(&over_long_domain),
        },
        Case {
            // The twelve-character shape under its FLOOR, where the last row below takes it
            // past its ceiling: whichever bound the value broke, that bound opens the clauses.
            label: "UpdatePackageGroupOriginConfiguration, domainOwner under its floor"
                .to_string(),
            method: "PUT",
            uri: format!(
                "/v1/package-group-origin-configuration?domain=ok-domain\
                 &package-group=%2Fnpm%2F*&domain-owner={short_account}"
            ),
            body: Some(json!({ "restrictions": { "PUBLISH": "ALLOW" } })),
            message: envelope(&bound_then_pattern(
                &short_account,
                "domainOwner",
                ACCOUNT_ID_PATTERN,
                &at_least(12),
            )),
        },
        Case {
            // A third shape, whose floor and ceiling are the same twelve characters.
            label: "CreateRepository, domainOwner past its ceiling".to_string(),
            method: "POST",
            uri: format!(
                "/v1/repository?domain=ok-domain&repository=ok-repo\
                 &domain-owner={over_long_account}"
            ),
            body: Some(json!({})),
            message: envelope(&bound_then_pattern(
                &over_long_account,
                "domainOwner",
                ACCOUNT_ID_PATTERN,
                &at_most(12),
            )),
        },
    ];

    run(&router, &cases).await;

    // No row above reached a handler, so nothing was written: the refusals are the boundary's,
    // before any state was touched.
    let nothing_stored = call(&router, "GET", "/v1/domain?domain=ok-domain", None).await;
    assert_eq!(
        nothing_stored.status, 404,
        "a refused write must store nothing, got {} ({:?})",
        nothing_stored.status, nothing_stored.body
    );
}
