// SPDX-License-Identifier: CC0-1.0

//! The refusal IAM states for a managed-policy ARN whose IDENTIFIER is longer than the
//! length IAM publishes for a policy's path and friendly name, end to end over the awsQuery
//! wire.
//!
//! The rule under test: a `PolicyArn` is read by IAM's ARN parser before any policy is
//! resolved, and what that parser reads is the resource the ARN addresses — a policy's path
//! (`policyPathType`, @length 1..512) followed by its friendly name (`policyNameType`,
//! @length 1..128). A value stating an identifier past either published length names no
//! policy that could ever exist, so it is refused HTTP 400 `ValidationError` with the fixed
//! sentence `Invalid ARN:  Could not be parsed!` — the ARN IAM managed to read, which is
//! nothing, rendered between the template's two spaces — rather than carried into the lookup
//! and reported as a policy the account does not hold (HTTP 404 `NoSuchEntity`). Three
//! consequences the rows read back:
//!
//! 1. the refusal is the same for every operation addressed by that member — the attach and
//!    detach writes, the policy and version writes, the reads, the listings and the tag
//!    writes alike — because it is the ARN that cannot be read, not the operation that
//!    cannot be served;
//! 2. the sentence quotes nothing of the value, so it neither grows with the value nor
//!    echoes the over-long identifier back, and it states no per-constraint clause and no
//!    `N validation error(s) detected:` envelope;
//! 3. the refusal precedes every resolution, so a refused request reads nothing and writes
//!    nothing.
//!
//! The rule is bounded on three sides, and the rows sit on each published bound and one past
//! it:
//!
//! * a name or path AT its published maximum is a policy that CAN exist, so it is read: such
//!   an ARN reaches the lookup, and a policy created under a name of exactly that length
//!   reads back through it;
//! * the whole value stays inside `arnType`'s own 20..2048 bound throughout, so it is this
//!   rule and not the model-level walk that refuses the rows — and a value past THAT bound
//!   keeps the walk's own clause, which states the length and is a different answer;
//! * a value that is no ARN at all, or an ARN naming another resource type, keeps its own
//!   refusal: the identifier is only read once the ARN addresses a policy.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does. The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{account_id, call, element, elements, error_code, router};

/// AWS's sentence for a value it cannot read as an ARN, written out here rather than read
/// from the implementation's constant: what this suite pins is the SENTENCE AWS answers, so a
/// reworded constant has to fail here rather than agree with itself. The two spaces after the
/// colon belong to the template — the slot it states the ARN it read in, rendered empty.
const ARN_NOT_PARSEABLE: &str = "Invalid ARN:  Could not be parsed!";

/// The wire code the query protocol names a refused value with: a client branches on the
/// code, so the sentence is not the only thing a row pins.
const VALUE_REFUSAL_CODE: &str = "ValidationError";

/// The published maximum of a managed policy's friendly NAME: "`PolicyName`
/// (policyNameType, len 1..128)" (`smithy_query(query="shape", shape="policyNameType")`).
const MAX_POLICY_NAME_CHARACTERS: usize = 128;

/// The published maximum of a managed policy's PATH, counted with the `/` that opens and
/// closes it: "`policyPathType`, len 1..512" (`smithy_query(query="shape",
/// shape="policyPathType")`).
const MAX_POLICY_PATH_CHARACTERS: usize = 512;

/// The published maximum of the member itself, which every row below stays inside: "`arnType`,
/// len 20..2048" (`smithy_query(query="operation", operation="AttachGroupPolicy")`).
const MAX_ARN_CHARACTERS: usize = 2048;

/// A managed policy document with a single statement — the form `CreatePolicy` documents.
const POLICY_DOCUMENT: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#;

/// A version id inside `policyVersionIdType`'s pattern (`^v[1-9][0-9]*(\.[A-Za-z0-9-]*)?$`),
/// so a row carrying one is refused for its ARN rather than for the version.
const A_VERSION_ID: &str = "v1";

/// A managed-policy ARN of this account whose friendly name is `characters` long, filed under
/// `path` (`/` for the account root).
fn policy_arn_with_name_of(path: &str, characters: usize) -> String {
    let arn = format!(
        "arn:aws:iam::{}:policy{path}{}",
        account_id(),
        "n".repeat(characters)
    );
    assert!(
        arn.chars().count() <= MAX_ARN_CHARACTERS,
        "a row must stay inside arnType's own bound, got {} characters",
        arn.chars().count()
    );
    arn
}

/// A managed-policy ARN of this account whose PATH is `characters` long, counted with the `/`
/// that opens and closes it, carrying the shortest friendly name the model admits.
fn policy_arn_with_path_of(characters: usize) -> String {
    let arn = format!(
        "arn:aws:iam::{}:policy/{}/n",
        account_id(),
        "p".repeat(characters - 2)
    );
    assert!(
        arn.chars().count() <= MAX_ARN_CHARACTERS,
        "a row must stay inside arnType's own bound, got {} characters",
        arn.chars().count()
    );
    arn
}

/// One row of the operation table: what the row is about, the operation to call, and the
/// other members its request has to carry.
type PolicyArnOperation = (
    &'static str,
    &'static str,
    Vec<(&'static str, &'static str)>,
);

/// Every operation this service serves that is addressed by a `PolicyArn`, with the other
/// members its request has to carry so a row reaches the reading under test rather than
/// another member's refusal.
fn policy_arn_operations() -> Vec<PolicyArnOperation> {
    vec![
        (
            "a group attachment",
            "AttachGroupPolicy",
            vec![("GroupName", "a-group")],
        ),
        (
            "a role attachment",
            "AttachRolePolicy",
            vec![("RoleName", "a-role")],
        ),
        (
            "a user attachment",
            "AttachUserPolicy",
            vec![("UserName", "a-user")],
        ),
        (
            "a version create",
            "CreatePolicyVersion",
            vec![("PolicyDocument", POLICY_DOCUMENT)],
        ),
        ("a policy delete", "DeletePolicy", Vec::new()),
        (
            "a version delete",
            "DeletePolicyVersion",
            vec![("VersionId", A_VERSION_ID)],
        ),
        (
            "a group detachment",
            "DetachGroupPolicy",
            vec![("GroupName", "a-group")],
        ),
        (
            "a role detachment",
            "DetachRolePolicy",
            vec![("RoleName", "a-role")],
        ),
        (
            "a user detachment",
            "DetachUserPolicy",
            vec![("UserName", "a-user")],
        ),
        (
            "a default-version move",
            "SetDefaultPolicyVersion",
            vec![("VersionId", A_VERSION_ID)],
        ),
        ("a policy read", "GetPolicy", Vec::new()),
        (
            "a version read",
            "GetPolicyVersion",
            vec![("VersionId", A_VERSION_ID)],
        ),
        ("a version listing", "ListPolicyVersions", Vec::new()),
        ("an entity listing", "ListEntitiesForPolicy", Vec::new()),
        ("a tag listing", "ListPolicyTags", Vec::new()),
        (
            "a tag write",
            "TagPolicy",
            vec![("Tags.member.1.Key", "team"), ("Tags.member.1.Value", "eng")],
        ),
        (
            "a tag removal",
            "UntagPolicy",
            vec![("TagKeys.member.1", "team")],
        ),
    ]
}

/// The call `action` describes with `policy_arn` and the row's other members, answered with
/// the HTTP status and the XML body.
async fn send(
    router: &MultiServiceRouter,
    action: &str,
    policy_arn: &str,
    others: &[(&str, &str)],
) -> (u16, String) {
    let mut params: Vec<(&str, &str)> = vec![("PolicyArn", policy_arn)];
    params.extend_from_slice(others);
    call(router, action, &params).await
}

/// RULE (consequences 1 and 2): a policy ARN whose friendly name is one character past the
/// published maximum is refused as an ARN that could not be parsed, by every operation
/// addressed by that member, with no envelope, no clause and nothing of the value.
#[tokio::test]
async fn an_identifier_past_the_published_length_is_refused_as_an_unparseable_arn() {
    let router = router();

    let over_long = policy_arn_with_name_of("/", MAX_POLICY_NAME_CHARACTERS + 1);
    for (case, action, others) in policy_arn_operations() {
        let (status, body) = send(&router, action, &over_long, &others).await;
        assert_eq!(
            status, 400,
            "case {case:?} ({action}): expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            VALUE_REFUSAL_CODE,
            "case {case:?} ({action}): expected the query protocol's refusal code \
             {VALUE_REFUSAL_CODE:?}, got {:?}: {body}",
            error_code(&body)
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, ARN_NOT_PARSEABLE,
            "case {case:?} ({action}): expected {ARN_NOT_PARSEABLE:?}, got {message:?}"
        );
        assert!(
            !message.contains("validation error"),
            "case {case:?} ({action}): expected no model-level envelope, got {message:?}"
        );
        assert!(
            !body.contains(&over_long),
            "case {case:?} ({action}): the refusal must quote nothing of the value, got {body}"
        );
    }
}

/// RULE (the bounds of the identifier): the lengths the refusal is drawn at are the published
/// ones — a name or a path AT its maximum is read, and anything past either, wherever it sits
/// and however far past it goes, is refused with the one sentence.
#[tokio::test]
async fn the_refusal_is_drawn_at_the_published_identifier_lengths() {
    let router = router();

    // At each bound: the value is READ, so the account not holding that policy is reported by
    // the operation itself rather than by the parser.
    let at_the_bounds = [
        (
            "a name at the published maximum",
            policy_arn_with_name_of("/", MAX_POLICY_NAME_CHARACTERS),
        ),
        (
            "a name at the published maximum under a path",
            policy_arn_with_name_of("/team/", MAX_POLICY_NAME_CHARACTERS),
        ),
        (
            "a path at the published maximum",
            policy_arn_with_path_of(MAX_POLICY_PATH_CHARACTERS),
        ),
    ];
    for (case, value) in &at_the_bounds {
        for action in ["GetPolicy", "DeletePolicy", "ListPolicyVersions"] {
            let (status, body) = send(&router, action, value, &[]).await;
            assert_eq!(
                status, 404,
                "case {case:?} ({action}): a published bound must reach the lookup, got \
                 {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "NoSuchEntity",
                "case {case:?} ({action}): expected the lookup's own refusal, got {:?}: {body}",
                error_code(&body)
            );
            let message = element(&body, "Message");
            assert!(
                message != ARN_NOT_PARSEABLE,
                "case {case:?} ({action}): a value at a published bound is parseable, got \
                 {message:?}"
            );
        }
    }

    // Past a bound: rows differing in WHICH part of the identifier is over-long, how far past
    // its length it goes, and whether the policy sits at the root or under a path.
    let past_the_bounds = [
        (
            "a name one past the published maximum",
            policy_arn_with_name_of("/", MAX_POLICY_NAME_CHARACTERS + 1),
        ),
        (
            "a name far past the published maximum",
            policy_arn_with_name_of("/", MAX_POLICY_NAME_CHARACTERS * 4),
        ),
        (
            "a name one past the published maximum under a path",
            policy_arn_with_name_of("/team/west/", MAX_POLICY_NAME_CHARACTERS + 1),
        ),
        (
            "a path one past the published maximum",
            policy_arn_with_path_of(MAX_POLICY_PATH_CHARACTERS + 1),
        ),
        (
            "a path far past the published maximum",
            policy_arn_with_path_of(MAX_POLICY_PATH_CHARACTERS * 2),
        ),
    ];
    for (case, value) in &past_the_bounds {
        for action in ["GetPolicy", "AttachGroupPolicy"] {
            let others: Vec<(&str, &str)> = if action == "AttachGroupPolicy" {
                vec![("GroupName", "a-group")]
            } else {
                Vec::new()
            };
            let (status, body) = send(&router, action, value, &others).await;
            assert_eq!(
                status, 400,
                "case {case:?} ({action}): expected HTTP 400, got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                VALUE_REFUSAL_CODE,
                "case {case:?} ({action}): expected {VALUE_REFUSAL_CODE:?}, got {:?}: {body}",
                error_code(&body)
            );
            let message = element(&body, "Message");
            assert_eq!(
                message, ARN_NOT_PARSEABLE,
                "case {case:?} ({action}): expected {ARN_NOT_PARSEABLE:?}, got {message:?}"
            );
        }
    }
}

/// RULE (the member's own bound): the identifier's lengths are not the member's. A value past
/// `arnType`'s published maximum is outside the MEMBER's declared bound, which the
/// model-level walk states as its own clause — naming the member and the length — so the two
/// refusals stay different answers.
#[tokio::test]
async fn a_value_past_the_members_own_bound_keeps_the_model_level_clause() {
    let router = router();

    let prefix = format!("arn:aws:iam::{}:policy/", account_id());
    let past_the_member = format!(
        "{prefix}{}",
        "n".repeat(MAX_ARN_CHARACTERS + 1 - prefix.chars().count())
    );
    assert_eq!(
        past_the_member.chars().count(),
        MAX_ARN_CHARACTERS + 1,
        "the row must be one past the member's published maximum"
    );
    for (case, action, others) in policy_arn_operations() {
        let (status, body) = send(&router, action, &past_the_member, &others).await;
        assert_eq!(
            status, 400,
            "case {case:?} ({action}): expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            VALUE_REFUSAL_CODE,
            "case {case:?} ({action}): expected {VALUE_REFUSAL_CODE:?}, got {:?}: {body}",
            error_code(&body)
        );
        let message = element(&body, "Message");
        let expected = format!(
            "1 validation error detected: Value at 'policyArn' failed to satisfy constraint: \
             Member must have length less than or equal to {MAX_ARN_CHARACTERS}"
        );
        assert_eq!(
            message, expected,
            "case {case:?} ({action}): expected the member's own clause {expected:?}, got \
             {message:?}"
        );
    }
}

/// RULE (the other side of the reading): the identifier is read only once the ARN addresses a
/// policy, so a value that is no ARN at all and an ARN naming another resource type keep
/// their own refusals however long the identifier they carry is.
#[tokio::test]
async fn a_value_that_addresses_no_policy_keeps_its_own_refusal() {
    let router = router();

    let long_name = "n".repeat(MAX_POLICY_NAME_CHARACTERS + 1);
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a value that is no ARN at all, past the policy name's length",
            long_name.clone(),
            VALUE_REFUSAL_CODE,
        ),
        (
            "a role ARN past the policy name's length",
            format!("arn:aws:iam::{}:role/{long_name}", account_id()),
            "InvalidInput",
        ),
        (
            "a user ARN past the policy name's length",
            format!("arn:aws:iam::{}:user/{long_name}", account_id()),
            "InvalidInput",
        ),
    ];
    for (case, value, expected_code) in rows {
        let (status, body) = send(&router, "GetPolicy", &value, &[]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected the code {expected_code:?}, got {:?}: {body}",
            error_code(&body)
        );
    }
}

/// RULE (consequence 3, and that the bound is REAL state): the refusal precedes every
/// resolution, so a refused request leaves the account exactly as it was — while a policy
/// whose name is exactly as long as the published maximum is created, read back and attached
/// through the same member.
#[tokio::test]
async fn a_refused_request_changes_nothing_and_the_bound_itself_is_served() {
    let router = router();

    let (status, body) = call(&router, "CreateGroup", &[("GroupName", "engineering")]).await;
    assert_eq!(status, 200, "CreateGroup must succeed, got {status}: {body}");

    // A policy name of exactly the published maximum: the length the refusal is drawn one
    // past is a name IAM accepts, so it round-trips through the create and the read.
    let longest_name = "n".repeat(MAX_POLICY_NAME_CHARACTERS);
    let (status, body) = call(
        &router,
        "CreatePolicy",
        &[
            ("PolicyName", longest_name.as_str()),
            ("PolicyDocument", POLICY_DOCUMENT),
        ],
    )
    .await;
    assert_eq!(status, 200, "CreatePolicy must succeed, got {status}: {body}");
    let held = element(&body, "Arn");
    let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", held.as_str())]).await;
    assert_eq!(
        status, 200,
        "a policy named at the published maximum must read back, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "PolicyName"),
        longest_name,
        "the read must report the name the create carried, got {body}"
    );

    // One character more in the same member names no policy, so the attach is refused and
    // the group is left without attachments.
    let over_long = policy_arn_with_name_of("/", MAX_POLICY_NAME_CHARACTERS + 1);
    let (status, body) = call(
        &router,
        "AttachGroupPolicy",
        &[
            ("GroupName", "engineering"),
            ("PolicyArn", over_long.as_str()),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "the attachment must be refused, got {status}: {body}"
    );
    let (status, body) = call(
        &router,
        "ListAttachedGroupPolicies",
        &[("GroupName", "engineering")],
    )
    .await;
    assert_eq!(
        status, 200,
        "the group must still be readable, got {status}: {body}"
    );
    assert!(
        elements(&body, "PolicyArn").is_empty(),
        "a refused attachment must leave the group without attachments, got {body}"
    );

    // The held policy is untouched, and the SAME member serves it: the attach of the name at
    // the bound succeeds and the group reports it.
    let (status, body) = call(
        &router,
        "AttachGroupPolicy",
        &[("GroupName", "engineering"), ("PolicyArn", held.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "attaching the held policy must succeed, got {status}: {body}"
    );
    let (status, body) = call(
        &router,
        "ListAttachedGroupPolicies",
        &[("GroupName", "engineering")],
    )
    .await;
    assert_eq!(status, 200, "the listing must succeed, got {status}: {body}");
    assert_eq!(
        elements(&body, "PolicyArn"),
        vec![held],
        "the group must report the attachment the accepted ARN made, got {body}"
    );
}
