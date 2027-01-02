// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a refusal, driven end to end over HTTP.
//!
//! Three rules are under test, each asserted over a TABLE whose rows differ along what
//! the rule generalises over (the member, the operation, the constraint class, the
//! value's form and size, the number of offending elements) — the cases a recording
//! pins are one row each:
//!
//! 1. a `ValidationException` reports the member path, the constraint it failed and —
//!    for a `@pattern` — the expression the service APPLIES: unanchored, with the ARN
//!    partition grammar in place of the model's wildcard, and with the offending value
//!    left out when the model marks that member `@sensitive`;
//! 2. violations on the scalar elements of a list member are reported ONCE, at the list
//!    member, with the whole constraint set its element shape declares — while a
//!    violation inside a STRUCT element keeps its own deeper path;
//! 3. a `ResourceNotFoundException` and a `ConflictException` carry the fixed message of
//!    the resource class / uniqueness claim, with nothing of the request and no id of a
//!    resource the caller did not name in it — and a not-found echoes no identifier in
//!    its typed members either, whether the missing resource was named by the
//!    operation's own resource id or through another member such as `MemberId`, while
//!    the identity-store class names the `IdentityStoreId` the request sent, as AWS
//!    words that one.
//!
//! The harness is the lifecycle suite's: every case goes through `MultiServiceRouter`
//! as a client's `POST /` with `X-Amz-Target: AWSIdentityStore.<Operation>`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};
use service_com_amazonaws_identitystore_awsidentitystore as identitystore;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, emulator, ok, refused, string, CONFLICT, MISSING_STORE, NOT_FOUND, REVISION_MAX_LEN,
    STORE,
};
use crate::identity_store_lifecycle::{contains, create_group, create_user};

/// A `ResourceId` the modelled pattern admits but that no create ever minted.
const UNKNOWN_ID: &str = "11111111-2222-3333-4444-555555555555";

/// A second well-formed-but-unused `ResourceId`, so a case can name two.
const OTHER_UNKNOWN_ID: &str = "22222222-3333-4444-5555-666666666666";

// The expressions the service reports for the model's constrained string shapes: each
// is that shape's `@pattern` with the `^`/`$` anchors dropped (Smithy pattern semantics
// are a find, so the anchors are not part of the expression applied) and nothing else — an
// ARN pattern reports the partition GRAMMAR because that is the expression the service
// applies. Source:
// `smithy_query(query="shape",shape="ResourceId,IdentityStoreId,AttributePath,UserName,ExtensionName")`
// and `smithy_query(query="shape",shape="ListUsersRequest")` for `NextToken`.
const RESOURCE_ID_PATTERN: &str = r"(arn:aws(-[a-z]{1,5}){0,3}:identitystore:::(user|group|membership)/)?([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}";
const IDENTITY_STORE_ID_PATTERN: &str = r"(arn:aws(-[a-z]{1,5}){0,3}:identitystore::\d{12}:identitystore/)?(d-[0-9a-f]{10}|[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})";
const ATTRIBUTE_PATH_PATTERN: &str =
    r"(?:\p{L}+:\p{L}+:\p{L}+(?:\.\p{L}+){0,3}|\p{L}+(?:\.\p{L}+){0,2})";
const USER_NAME_PATTERN: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";
const EXTENSION_NAME_PATTERN: &str = r"aws:identitystore:[a-z]{1,20}";
const NEXT_TOKEN_PATTERN: &str = r"[-a-zA-Z0-9+=/:_]*";

/// The same for the two interchangeable sensitive text shapes, `GroupDisplayName` and
/// `SensitiveStringType`, which declare one `@pattern`
/// (`smithy_query(query="shape",shape="GroupDisplayName,SensitiveStringType")`). The model's
/// text spells the three space characters it admits LITERALLY — U+0020, U+00A0 (no-break
/// space) and U+3000 (ideographic space) — so they are written here as escapes the compiler
/// turns back into those characters, and the class names keep the single backslash the model
/// gives them.
///
/// The MODEL SNAPSHOT's class, which this API applies to the one value it SEARCHES records
/// by — a listing filter's — and states there; the text this API STORES is held to
/// [`SENSITIVE_TEXT_PATTERN`], the same class widened by the Unicode FORMAT category, which
/// is the class its refusal of such a member names.
const MODEL_TEXT_PATTERN: &str = "[\\p{L}\\p{M}\\p{S}\\p{N}\\p{P}\\t\\n\\r \u{a0}\u{3000}]+";

/// That class as this API APPLIES it to the text it stores: the model's class and the
/// Unicode FORMAT category. A value outside THIS class is refused at the request boundary,
/// and the clause states this expression; a value it admits is stored verbatim, except at
/// the one member a listing SEARCHES by, where the narrower [`MODEL_TEXT_PATTERN`] is applied
/// a second time.
const SENSITIVE_TEXT_PATTERN: &str =
    "[\\p{L}\\p{M}\\p{S}\\p{N}\\p{P}\\p{Cf}\\t\\n\\r \u{a0}\u{3000}]+";

/// The modelled `UserName` length maximum (1..128) and the `GroupDisplayName` /
/// `SensitiveStringType` maximum (1..1024).
const USER_NAME_MAX_LEN: usize = 128;
const DISPLAY_NAME_MAX_LEN: usize = 1024;

/// The length MINIMUM every constrained text shape of this model declares: 1, so the empty
/// string is a value none of them admits.
const TEXT_MIN_LEN: usize = 1;

/// The separator the validation envelope puts between a clause's two halves. A test
/// value spells it to prove the renderer never parses its own rendered sentence.
const CONSTRAINT_SEPARATOR: &str = " failed to satisfy constraint: ";

/// This service's Smithy model, so a test can derive a model fact the renderer restates
/// (its `@sensitive` member set, its operation count) instead of trusting the copy.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-identitystore-awsidentitystore.json"
));

/// An extension name that fails BOTH element constraints the list declares: past the
/// 50-character maximum and outside the pattern.
fn over_long_extension() -> String {
    "not-an-extension-".repeat(4)
}

/// The error message of a refusal, whichever casing the envelope carries: a framework
/// refusal renders `message`, a modelled error the model's own `Message` member.
fn message_of(body: &Value, case: &str) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a message in {body}"))
        .to_string()
}

/// Call `operation` expecting `status` and an error code naming `error`, and return the
/// message it was refused with.
async fn refusal_message(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    status: u16,
    error: &str,
    case: &str,
) -> String {
    let (actual_status, code, parsed) = call(router, operation, body).await;
    assert_eq!(
        actual_status, status,
        "case {case:?}: expected {operation} to answer {status} {error}, \
         got {actual_status} {code:?} with {parsed}"
    );
    assert!(
        code.contains(error),
        "case {case:?}: expected {operation} to answer {error}, got {code:?} with {parsed}"
    );
    message_of(&parsed, case)
}

/// The envelope a single-violation refusal carries.
fn one_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause for a value the service shows, at `path`, that failed `requirement`.
fn clause(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The clause for a value the service does NOT show — a `@sensitive` member's.
fn redacted_clause(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement that reports a `@pattern`.
fn pattern_requirement(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The composite requirement a list member carries: everything its element shape
/// declares, then that an element must not be null.
fn element_requirement(max_len: usize, min_len: usize, pattern: &str) -> String {
    format!(
        "Member must satisfy constraint: [Member must have length less than or equal to {max_len}, \
         Member must have length greater than or equal to {min_len}, \
         Member must satisfy regular expression pattern: {pattern}, Member must not be null]"
    )
}

/// The whole message a value past the maximum of the ATTRIBUTE TEXT shape its member
/// targets is refused with: a sentence about the attribute's size rather than a constraint
/// clause, naming the attribute by its path with no list position in it.
///
/// `<path>: The attribute value of <path> is larger than max size <max>.`
fn attribute_size(path: &str, max_len: usize) -> String {
    format!("{path}: The attribute value of {path} is larger than max size {max_len}.")
}

#[tokio::test]
async fn a_constraint_violation_reports_the_expression_the_service_applies() {
    let router = emulator();
    let long_user_name = "u".repeat(USER_NAME_MAX_LEN + 1);
    let long_display_name = "g".repeat(DISPLAY_NAME_MAX_LEN + 1);

    // (case, operation, request, expected message)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a resource id at the operation's own member",
            "DescribeGroup",
            json!({ "IdentityStoreId": STORE, "GroupId": "not-a-valid-resource-id!!" }),
            one_error(&clause(
                "not-a-valid-resource-id!!",
                "groupId",
                &pattern_requirement(RESOURCE_ID_PATTERN),
            )),
        ),
        (
            "the same shape through another operation's member",
            "DescribeUser",
            json!({ "IdentityStoreId": STORE, "UserId": "nope!" }),
            one_error(&clause(
                "nope!",
                "userId",
                &pattern_requirement(RESOURCE_ID_PATTERN),
            )),
        ),
        (
            "an identity store id on a reporting operation",
            "DescribeGroup",
            json!({ "IdentityStoreId": "not-a-valid-identity-store-id", "GroupId": UNKNOWN_ID }),
            one_error(&clause(
                "not-a-valid-identity-store-id",
                "identityStoreId",
                &pattern_requirement(IDENTITY_STORE_ID_PATTERN),
            )),
        ),
        (
            "an identity store id on a mutating operation",
            "CreateUser",
            json!({ "IdentityStoreId": "d-NOTAVALIDSTORE", "UserName": "alice" }),
            one_error(&clause(
                "d-NOTAVALIDSTORE",
                "identityStoreId",
                &pattern_requirement(IDENTITY_STORE_ID_PATTERN),
            )),
        ),
        (
            "an attribute path inside a union inside a structure",
            "GetUserId",
            json!({
                "IdentityStoreId": STORE,
                "AlternateIdentifier": {
                    "UniqueAttribute": { "AttributePath": "userName123", "AttributeValue": "x" },
                },
            }),
            one_error(&clause(
                "userName123",
                "alternateIdentifier.uniqueAttribute.attributePath",
                &pattern_requirement(ATTRIBUTE_PATH_PATTERN),
            )),
        ),
        (
            "an attribute path inside a structure element of a list",
            "UpdateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserId": UNKNOWN_ID,
                "Operations": [{ "AttributePath": "1bad", "AttributeValue": "x" }],
            }),
            one_error(&clause(
                "1bad",
                "operations.1.member.attributePath",
                &pattern_requirement(ATTRIBUTE_PATH_PATTERN),
            )),
        ),
        (
            "a pagination token, whose pattern carries no ARN",
            "ListUsers",
            json!({ "IdentityStoreId": STORE, "NextToken": "not a token!" }),
            one_error(&clause(
                "not a token!",
                "nextToken",
                &pattern_requirement(NEXT_TOKEN_PATTERN),
            )),
        ),
        (
            "a sensitive member's pattern: the value is not echoed",
            "CreateUser",
            json!({ "IdentityStoreId": STORE, "UserName": "alice example" }),
            one_error(&redacted_clause(
                "userName",
                &pattern_requirement(USER_NAME_PATTERN),
            )),
        ),
        (
            "a sensitive member's length: the value is not echoed either",
            "CreateUser",
            json!({ "IdentityStoreId": STORE, "UserName": long_user_name.clone() }),
            one_error(&redacted_clause(
                "userName",
                &format!("Member must have length less than or equal to {USER_NAME_MAX_LEN}"),
            )),
        ),
        (
            "a sensitive member of another operation",
            "CreateGroup",
            json!({ "IdentityStoreId": STORE, "DisplayName": long_display_name.clone() }),
            attribute_size("displayName", DISPLAY_NAME_MAX_LEN),
        ),
        (
            "a numeric range, which quotes no pattern at all",
            "ListGroupMemberships",
            json!({ "IdentityStoreId": STORE, "GroupId": UNKNOWN_ID, "MaxResults": 0 }),
            one_error(&clause(
                "0",
                "maxResults",
                "Member must have value greater than or equal to 1",
            )),
        ),
        (
            "an absent required member still states its absence",
            "DescribeGroup",
            json!({ "IdentityStoreId": STORE }),
            one_error("Value null at 'groupId' failed to satisfy constraint: Member must not be null"),
        ),
    ];

    for (case, operation, request, expected) in rows {
        let message =
            refusal_message(&router, operation, request, 400, "ValidationException", case).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
        // The two rules the whole table shares: no anchor from the model trait, and no
        // partition wildcard, reaches a caller.
        assert!(
            !message.contains("pattern: ^") && !message.ends_with('$'),
            "case {case:?}: expected the reported pattern to be unanchored, got {message:?}"
        );
        assert!(
            !message.contains("aws[a-z-]*"),
            "case {case:?}: expected the partition grammar, got {message:?}"
        );
    }

    // And no sensitive value the table sent appears in any answer.
    for (case, operation, request, value) in [
        (
            "a rejected sensitive user name",
            "CreateUser",
            json!({ "IdentityStoreId": STORE, "UserName": "alice example" }),
            "alice example".to_string(),
        ),
        (
            "a rejected oversized sensitive user name",
            "CreateUser",
            json!({ "IdentityStoreId": STORE, "UserName": long_user_name.clone() }),
            long_user_name.clone(),
        ),
        (
            "a rejected oversized sensitive display name",
            "CreateGroup",
            json!({ "IdentityStoreId": STORE, "DisplayName": long_display_name.clone() }),
            long_display_name.clone(),
        ),
    ] {
        let message =
            refusal_message(&router, operation, request, 400, "ValidationException", case).await;
        assert!(
            !message.contains(&value),
            "case {case:?}: expected the sensitive value to stay out of the message, got {message:?}"
        );
    }
}

/// The requirement a `@length` maximum states.
fn max_length_requirement(max_len: usize) -> String {
    format!("Member must have length less than or equal to {max_len}")
}

/// The requirement a `@length` minimum states.
fn min_length_requirement(min_len: usize) -> String {
    format!("Member must have length greater than or equal to {min_len}")
}

/// The envelope for the clauses one refused value produced, counting the CLAUSES: a value
/// that fails two of its member's constraints is two errors.
fn errors(clauses: &[String]) -> String {
    match clauses.len() {
        1 => one_error(&clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// Rule 1 and rule 2 hold for a violation whichever CODE PATH noticed it.
///
/// An `AttributeOperation`'s `AttributeValue` is modelled as a `document`
/// (`smithy_query(query="shape",shape="AttributeOperation")`), so the request boundary
/// applies no modelled constraint to it: the `@length` and the `@pattern` of the member an
/// operation WRITES are applied where the value is decoded, inside the operation. That
/// refusal is still this service's `ValidationException`, so it is worded by the service's
/// one renderer — the clause names the member the value was written to and the constraint
/// class it failed, reports a `@pattern` as the expression the service APPLIES (unanchored),
/// and states no value fragment at all for a member the model marks `@sensitive`.
///
/// The rows differ along the operation, the attribute written, the modelled shape it
/// targets, the constraint class the value fails, and the value's form and size.
#[tokio::test]
async fn an_attribute_value_is_refused_in_the_same_words_as_the_member_it_writes() {
    let router = emulator();
    let case = "the resources an attribute-value case needs";
    let group = create_group(&router, STORE, "attribute value wording", case).await;
    let user = create_user(&router, STORE, "attribute-value-wording", case).await;

    // U+0007 BELL is a control character neither class admits; U+2000 EN QUAD is a space
    // character, but not one of the three the sensitive text class lists.
    let bell = format!("bell{}value", '\u{7}');
    let en_quad = format!("en{}quad", '\u{2000}');
    let long_text = "d".repeat(DISPLAY_NAME_MAX_LEN + 1);
    let long_user_name = "u".repeat(USER_NAME_MAX_LEN + 1);

    // (case, operation, attribute path, value, the message the service answers). The empty
    // string fails two of its member's constraints — the pattern, which admits no empty
    // value, and the length minimum — so those rows carry two clauses; a value past the
    // maximum of the attribute text class is the attribute-size statement instead.
    let rows: Vec<(&str, &str, &str, String, String)> = vec![
        (
            "a group description outside the sensitive text class",
            "UpdateGroup",
            "description",
            bell.clone(),
            errors(&[redacted_clause(
                "description",
                &pattern_requirement(SENSITIVE_TEXT_PATTERN),
            )]),
        ),
        (
            "a group display name carrying a space the class omits",
            "UpdateGroup",
            "displayName",
            en_quad,
            errors(&[redacted_clause(
                "displayName",
                &pattern_requirement(SENSITIVE_TEXT_PATTERN),
            )]),
        ),
        (
            "a group description past the modelled maximum length",
            "UpdateGroup",
            "description",
            long_text.clone(),
            attribute_size("description", DISPLAY_NAME_MAX_LEN),
        ),
        (
            "a group display name below the modelled minimum length",
            "UpdateGroup",
            "displayName",
            String::new(),
            errors(&[
                redacted_clause("displayName", &min_length_requirement(TEXT_MIN_LEN)),
                redacted_clause("displayName", &pattern_requirement(SENSITIVE_TEXT_PATTERN)),
            ]),
        ),
        (
            "a user name carrying a space, which its own class excludes",
            "UpdateUser",
            "userName",
            "ada lovelace".to_string(),
            errors(&[redacted_clause(
                "userName",
                &pattern_requirement(USER_NAME_PATTERN),
            )]),
        ),
        (
            // `UserName` is no attribute of the text class: a value past ITS maximum is
            // stated as the constraint clause the class's own members keep for a minimum.
            "a user name past its own, shorter maximum length",
            "UpdateUser",
            "userName",
            long_user_name,
            errors(&[redacted_clause(
                "userName",
                &max_length_requirement(USER_NAME_MAX_LEN),
            )]),
        ),
        (
            "a user locale outside the sensitive text class",
            "UpdateUser",
            "locale",
            bell.clone(),
            errors(&[redacted_clause(
                "locale",
                &pattern_requirement(SENSITIVE_TEXT_PATTERN),
            )]),
        ),
        (
            "a sub-attribute of a user's name past the modelled maximum length",
            "UpdateUser",
            "name.familyName",
            long_text.clone(),
            attribute_size("name.familyName", DISPLAY_NAME_MAX_LEN),
        ),
        (
            "a user title below the modelled minimum length",
            "UpdateUser",
            "title",
            String::new(),
            errors(&[
                redacted_clause("title", &min_length_requirement(TEXT_MIN_LEN)),
                redacted_clause("title", &pattern_requirement(SENSITIVE_TEXT_PATTERN)),
            ]),
        ),
    ];

    for (case, operation, path, value, expected) in rows {
        let mut request = json!({
            "IdentityStoreId": STORE,
            "Operations": [{ "AttributePath": path, "AttributeValue": value }],
        });
        if operation == "UpdateGroup" {
            request["GroupId"] = json!(group);
        } else {
            request["UserId"] = json!(user);
        }
        let message =
            refusal_message(&router, operation, request, 400, "ValidationException", case).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains("pattern: ^") && !message.ends_with('$'),
            "case {case:?}: expected the reported pattern to be unanchored, got {message:?}"
        );
        // Every attribute either update writes targets a `@sensitive` shape, so no clause
        // of theirs opens with a value fragment — neither the value nor a stand-in for it.
        assert!(
            !message.contains("Value '"),
            "case {case:?}: expected no value fragment for a sensitive member, got {message:?}"
        );
        assert!(
            value.is_empty() || !message.contains(value.as_str()),
            "case {case:?}: expected the rejected value to stay out of the message, \
             got {message:?}"
        );
    }

    // The same wording from the other side: a value an attribute operation is refused for
    // is refused in the SAME words when a create carries it in that member's modelled
    // string, which is the path the boundary validator walks.
    for (index, (case, member, path, value)) in [
        (
            "a user name outside its class",
            "UserName",
            "userName",
            "ada lovelace".to_string(),
        ),
        ("a locale outside its class", "Locale", "locale", bell),
        (
            "a title past the modelled maximum length",
            "Title",
            "title",
            long_text,
        ),
        (
            "a nick name below the modelled minimum length",
            "NickName",
            "nickName",
            String::new(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut created = json!({
            "IdentityStoreId": STORE,
            "UserName": format!("wording-parity-{index}"),
        });
        created[member] = json!(value);
        let on_create =
            refusal_message(&router, "CreateUser", created, 400, "ValidationException", case).await;
        let on_update = refusal_message(
            &router,
            "UpdateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserId": user,
                "Operations": [{ "AttributePath": path, "AttributeValue": value }],
            }),
            400,
            "ValidationException",
            case,
        )
        .await;
        assert_eq!(
            on_update, on_create,
            "case {case:?}: expected the update to be refused in the create's words, \
             {on_create:?}, got {on_update:?}"
        );
    }
}

#[tokio::test]
async fn list_element_violations_are_reported_once_at_the_list_member() {
    let router = emulator();
    let case = "a user to describe";
    let user = create_user(&router, STORE, "list-element-rules", case).await;

    // (case, operation, request, expected message)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "one bad extension name",
            "ListUsers",
            json!({ "IdentityStoreId": STORE, "Extensions": ["not:a:real:extension"] }),
            one_error(&clause(
                "[not:a:real:extension]",
                "extensions",
                &element_requirement(50, 1, EXTENSION_NAME_PATTERN),
            )),
        ),
        (
            "two bad extension names fold into ONE error",
            "ListUsers",
            json!({ "IdentityStoreId": STORE, "Extensions": ["bad:one", "bad:two"] }),
            one_error(&clause(
                "[bad:one, bad:two]",
                "extensions",
                &element_requirement(50, 1, EXTENSION_NAME_PATTERN),
            )),
        ),
        (
            // One element failing TWO of the element constraints (over the 50-character
            // bound AND outside the pattern) is still one element: the clause lists it
            // once.
            "one element that fails two element constraints",
            "ListUsers",
            json!({ "IdentityStoreId": STORE, "Extensions": [over_long_extension()] }),
            one_error(&clause(
                &format!("[{}]", over_long_extension()),
                "extensions",
                &element_requirement(50, 1, EXTENSION_NAME_PATTERN),
            )),
        ),
        (
            "the same list member on another operation",
            "DescribeUser",
            json!({ "IdentityStoreId": STORE, "UserId": user, "Extensions": ["nope"] }),
            one_error(&clause(
                "[nope]",
                "extensions",
                &element_requirement(50, 1, EXTENSION_NAME_PATTERN),
            )),
        ),
        (
            "a list of ids, whose element shape declares other bounds",
            "IsMemberInGroups",
            json!({
                "IdentityStoreId": STORE,
                "MemberId": { "UserId": UNKNOWN_ID },
                "GroupIds": ["not-a-uuid"],
            }),
            one_error(&clause(
                "[not-a-uuid]",
                "groupIds",
                &element_requirement(100, 1, RESOURCE_ID_PATTERN),
            )),
        ),
        (
            "a violation inside a STRUCTURE element keeps its own path",
            "ListUsers",
            json!({
                "IdentityStoreId": STORE,
                "Filters": [{ "AttributePath": "1bad", "AttributeValue": "x" }],
            }),
            one_error(&clause(
                "1bad",
                "filters.1.member.attributePath",
                &pattern_requirement(ATTRIBUTE_PATH_PATTERN),
            )),
        ),
    ];

    for (case, operation, request, expected) in rows {
        let message =
            refusal_message(&router, operation, request, 400, "ValidationException", case).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_resource_that_is_not_there_is_reported_with_its_classs_fixed_message() {
    let router = emulator();
    let case = "the resources a not-found case needs";
    let user = create_user(&router, STORE, "not-found-rules", case).await;
    let group = create_group(&router, STORE, "not-found-rules", case).await;

    // (case, operation, request, expected message, the ids the request named)
    let rows: Vec<(&str, &str, Value, &str, Vec<String>)> = vec![
        (
            "a group id no create minted, in a store that exists",
            "DescribeGroup",
            json!({ "IdentityStoreId": STORE, "GroupId": UNKNOWN_ID }),
            "Group not found",
            vec![UNKNOWN_ID.to_string()],
        ),
        (
            "a group named by its ARN",
            "DescribeGroup",
            json!({
                "IdentityStoreId": STORE,
                "GroupId": format!("arn:aws:identitystore:::group/{UNKNOWN_ID}"),
            }),
            "Group not found",
            vec![UNKNOWN_ID.to_string()],
        ),
        (
            "a user id no create minted",
            "DescribeUser",
            json!({ "IdentityStoreId": STORE, "UserId": UNKNOWN_ID }),
            "User not found",
            vec![UNKNOWN_ID.to_string()],
        ),
        (
            "a membership's member end is missing",
            "CreateGroupMembership",
            json!({
                "IdentityStoreId": STORE,
                "GroupId": group.clone(),
                "MemberId": { "UserId": UNKNOWN_ID },
            }),
            "User with provided member ID not found",
            vec![UNKNOWN_ID.to_string(), group.clone()],
        ),
        (
            "a membership's group end is missing",
            "CreateGroupMembership",
            json!({
                "IdentityStoreId": STORE,
                "GroupId": UNKNOWN_ID,
                "MemberId": { "UserId": user.clone() },
            }),
            "Group not found",
            vec![UNKNOWN_ID.to_string(), user.clone()],
        ),
        (
            // The membership class's constant is the recorded sentence that names the
            // identity store ("pool") and the request member, not the id probed.
            "a membership id no create minted",
            "DescribeGroupMembership",
            json!({ "IdentityStoreId": STORE, "MembershipId": UNKNOWN_ID }),
            identitystore::state::MEMBERSHIP_NOT_FOUND_MESSAGE,
            vec![UNKNOWN_ID.to_string()],
        ),
        (
            "a listing of a group that is not there",
            "ListGroupMemberships",
            json!({ "IdentityStoreId": STORE, "GroupId": UNKNOWN_ID }),
            "Group not found",
            vec![UNKNOWN_ID.to_string()],
        ),
        (
            // An operation that RESOLVES an identifier states the class's resolve
            // constant — the modelled `ResourceType` token — not the sentence a read by
            // resource id answers, and nothing of the identifier it could not resolve.
            "a display name no group holds",
            "GetGroupId",
            json!({
                "IdentityStoreId": STORE,
                "AlternateIdentifier": {
                    "UniqueAttribute": {
                        "AttributePath": "displayName",
                        "AttributeValue": "no-group-holds-this",
                    },
                },
            }),
            "GROUP not found.",
            vec!["no-group-holds-this".to_string()],
        ),
        (
            "an external id no group carries",
            "GetGroupId",
            json!({
                "IdentityStoreId": STORE,
                "AlternateIdentifier": {
                    "ExternalId": { "Issuer": "scim.example", "Id": "nobody" },
                },
            }),
            "GROUP not found.",
            vec!["scim.example".to_string(), "nobody".to_string()],
        ),
        (
            "a (group, member) pair no membership joins",
            "GetGroupMembershipId",
            json!({
                "IdentityStoreId": STORE,
                "GroupId": group.clone(),
                "MemberId": { "UserId": user.clone() },
            }),
            "GROUP_MEMBERSHIP not found.",
            vec![group.clone(), user.clone()],
        ),
        (
            // Named through `MemberId` rather than through a user id of its own, so it
            // is the member end's constant, as `CreateGroupMembership` answers.
            "a member id no user carries, on a membership query",
            "IsMemberInGroups",
            json!({
                "IdentityStoreId": STORE,
                "MemberId": { "UserId": UNKNOWN_ID },
                "GroupIds": [group.clone()],
            }),
            "User with provided member ID not found",
            vec![UNKNOWN_ID.to_string(), group.clone()],
        ),
        (
            // Named through `MemberId` on a listing too: one member end, one constant,
            // whichever operation asks.
            "a member id no user carries, on a membership listing",
            "ListGroupMembershipsForMember",
            json!({
                "IdentityStoreId": STORE,
                "MemberId": { "UserId": UNKNOWN_ID },
            }),
            "User with provided member ID not found",
            vec![UNKNOWN_ID.to_string()],
        ),
    ];

    for (case, operation, request, expected, named) in rows {
        let message = refusal_message(
            &router,
            operation,
            request,
            NOT_FOUND,
            "ResourceNotFoundException",
            case,
        )
        .await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
        for id in named {
            assert!(
                !message.contains(&id),
                "case {case:?}: expected the probed id to stay out of the message, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_not_found_by_resource_id_carries_only_its_class_and_no_probed_identifier() {
    let router = emulator();
    let case = "the resources a typed-member case needs";
    let user = create_user(&router, STORE, "typed-members", case).await;
    let group = create_group(&router, STORE, "typed-members", case).await;

    // Rows are the reads BY RESOURCE ID, each named in every form the modelled
    // `ResourceId` admits (the bare UUID, the resource's ARN, the id in upper case —
    // `smithy_query(query="shape",shape="ResourceId")`), plus a live id read through the
    // wrong resource class. Whatever the row, the refusal reports the resource CLASS and
    // its fixed message and echoes no identifier: `ResourceId` and `Reason` are absent.
    type IdForm = fn(&str, &str) -> String;
    let forms: [(&str, IdForm); 3] = [
        ("the bare id", |_kind, id| id.to_string()),
        ("the resource ARN", |kind, id| {
            format!("arn:aws:identitystore:::{kind}/{id}")
        }),
        ("the id in upper case", |_kind, id| {
            id.to_ascii_uppercase()
        }),
    ];
    // (operation, the id member, the resource segment of the ARN form, the
    // `ResourceType` the class reports, its fixed message, the ids to probe)
    type NotFoundClass = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        [&'static str; 2],
    );
    let classes: [NotFoundClass; 3] = [
        (
            "DescribeUser",
            "UserId",
            "user",
            "USER",
            "User not found",
            [UNKNOWN_ID, OTHER_UNKNOWN_ID],
        ),
        (
            "DescribeGroup",
            "GroupId",
            "group",
            "GROUP",
            "Group not found",
            [UNKNOWN_ID, OTHER_UNKNOWN_ID],
        ),
        (
            "DescribeGroupMembership",
            "MembershipId",
            "membership",
            "GROUP_MEMBERSHIP",
            identitystore::state::MEMBERSHIP_NOT_FOUND_MESSAGE,
            [UNKNOWN_ID, OTHER_UNKNOWN_ID],
        ),
    ];

    for (operation, member, segment, resource_type, message, unknown_ids) in classes {
        // A live id of ANOTHER class is a row too: the resource that class does not hold
        // is still reported without the identifier that was probed.
        let live_of_another_class = if operation == "DescribeUser" {
            group.clone()
        } else {
            user.clone()
        };
        let probes: Vec<String> = unknown_ids
            .iter()
            .map(|id| (*id).to_string())
            .chain(std::iter::once(live_of_another_class))
            .collect();
        for probe in probes {
            for (form_case, form) in forms {
                let case = format!("{operation} by {form_case} ({probe})");
                let (status, code, body) = call(
                    &router,
                    operation,
                    json!({ "IdentityStoreId": STORE, member: form(segment, &probe) }),
                )
                .await;
                assert_eq!(
                    (status, code.ends_with("ResourceNotFoundException")),
                    (NOT_FOUND, true),
                    "case {case:?}: expected {NOT_FOUND} ResourceNotFoundException, \
                     got {status} {code} with {body}"
                );
                assert_eq!(
                    body["ResourceType"].as_str().unwrap_or_default(),
                    resource_type,
                    "case {case:?}: expected ResourceType {resource_type:?}, got {body}"
                );
                assert_eq!(
                    crate::harness::error_message(&body),
                    message,
                    "case {case:?}: expected the class's fixed message {message:?}, \
                     got {body}"
                );
                assert!(
                    body.get("ResourceId").unwrap_or(&Value::Null).is_null(),
                    "case {case:?}: expected no ResourceId on a not-found by resource \
                     id, got {body}"
                );
                assert!(
                    body.get("Reason").unwrap_or(&Value::Null).is_null(),
                    "case {case:?}: expected no Reason outside the KMS case, got {body}"
                );
            }
        }
    }
}

/// The MEMBER end of a membership is refused the same way: a `MemberId.UserId` that
/// names no user of the store reports the resource CLASS and the member end's fixed
/// message and echoes no identifier in a typed member, whichever operation named the
/// user through `MemberId` and whichever form the identifier was written in.
#[tokio::test]
async fn a_not_found_for_a_membership_member_carries_no_probed_identifier() {
    let router = emulator();
    let case = "the resources a member-end case needs";
    let user = create_user(&router, STORE, "member-end", case).await;
    let group = create_group(&router, STORE, "member-end", case).await;

    // The member end's fixed message, written out here rather than read from the
    // implementation, so a change in the wording fails this suite.
    const MEMBER_NOT_FOUND_MESSAGE: &str = "User with provided member ID not found";

    // Every form the modelled `MemberId$UserId` (a `ResourceId`) admits: the bare id, the
    // user's ARN and the id in either letter case
    // (`smithy_query(query="shape",shape="MemberId")`).
    type MemberForm = fn(&str) -> String;
    let forms: [(&str, MemberForm); 3] = [
        ("the bare id", |id| id.to_string()),
        ("the user ARN", |id| {
            format!("arn:aws:identitystore:::user/{id}")
        }),
        ("the id in upper case", |id| id.to_ascii_uppercase()),
    ];
    // The members probed: two ids no create ever minted, and a LIVE group id — a resource
    // this store does hold, but not a user, so it is no member of a group either.
    let probes: [(&str, &str); 3] = [
        ("an id no create minted", UNKNOWN_ID),
        ("a second id no create minted", OTHER_UNKNOWN_ID),
        ("a live group id, which is no user", group.as_str()),
    ];
    // The operations that name a user through `MemberId` rather than through a user id of
    // their own, each with the other members its request needs.
    let operations = [
        "CreateGroupMembership",
        "IsMemberInGroups",
        "ListGroupMembershipsForMember",
    ];

    /// The typed members a refusal of this class carries, so two refusals of one missing
    /// resource are compared as a whole.
    fn typed_members(body: &Value) -> (Value, Value, Value) {
        let member = |name: &str| body.get(name).cloned().unwrap_or(Value::Null);
        (
            member("ResourceType"),
            member("ResourceId"),
            member("Reason"),
        )
    }

    for operation in operations {
        for (probe_case, probe) in probes {
            for (form_case, form) in forms {
                let case = format!("{operation}, {probe_case}, as {form_case}");
                let mut request = json!({
                    "IdentityStoreId": STORE,
                    "MemberId": { "UserId": form(probe) },
                });
                match operation {
                    "CreateGroupMembership" => request["GroupId"] = json!(group.clone()),
                    "IsMemberInGroups" => request["GroupIds"] = json!([group.clone()]),
                    _ => {}
                }
                let (status, code, body) = call(&router, operation, request).await;
                assert_eq!(
                    (status, code.ends_with("ResourceNotFoundException")),
                    (NOT_FOUND, true),
                    "case {case:?}: expected {NOT_FOUND} ResourceNotFoundException, \
                     got {status} {code} with {body}"
                );
                assert_eq!(
                    body["ResourceType"].as_str().unwrap_or_default(),
                    "USER",
                    "case {case:?}: expected the member to be reported as a missing USER, \
                     got {body}"
                );
                assert_eq!(
                    crate::harness::error_message(&body),
                    MEMBER_NOT_FOUND_MESSAGE,
                    "case {case:?}: expected the member end's fixed message \
                     {MEMBER_NOT_FOUND_MESSAGE:?}, got {body}"
                );
                assert_eq!(
                    typed_members(&body),
                    (json!("USER"), Value::Null, Value::Null),
                    "case {case:?}: expected the refusal to echo no probed identifier in a \
                     typed member, got {body}"
                );
            }
        }
    }

    // The refusals above come from STATE, not from always refusing a member: the live
    // user is a member the same operations serve, in every form its id is written in.
    for (form_case, form) in forms {
        let member = form(&user);
        for operation in ["IsMemberInGroups", "ListGroupMembershipsForMember"] {
            let case = format!("{operation}, the live user as {form_case}");
            let mut request = json!({
                "IdentityStoreId": STORE,
                "MemberId": { "UserId": member.clone() },
            });
            if operation == "IsMemberInGroups" {
                request["GroupIds"] = json!([group.clone()]);
            }
            ok(&router, operation, request, &case).await;
        }
    }

    // One missing user, ONE answer: a request that names it through `MemberId` reports
    // the same typed members as a read BY user id, and only the message tells the two
    // apart.
    let (_, _, by_member) = call(
        &router,
        "ListGroupMembershipsForMember",
        json!({ "IdentityStoreId": STORE, "MemberId": { "UserId": UNKNOWN_ID } }),
    )
    .await;
    let (_, _, by_id) = call(
        &router,
        "DescribeUser",
        json!({ "IdentityStoreId": STORE, "UserId": UNKNOWN_ID }),
    )
    .await;
    assert_eq!(
        typed_members(&by_member),
        typed_members(&by_id),
        "case {case:?}: expected one missing user to be reported with the same typed \
         members whichever member named it, got {by_member} and {by_id}"
    );
    assert_eq!(
        (
            crate::harness::error_message(&by_member),
            crate::harness::error_message(&by_id),
        ),
        (
            MEMBER_NOT_FOUND_MESSAGE.to_string(),
            "User not found".to_string()
        ),
        "case {case:?}: expected the message to be the only difference between the two \
         refusals, got {by_member} and {by_id}"
    );
}

/// An identity store the account does not have is named in its own refusal: the recorded
/// fixed text followed by the `IdentityStoreId` the request sent, verbatim.
#[tokio::test]
async fn an_identity_store_the_account_does_not_have_is_named_in_its_refusal() {
    let router = emulator();

    // The FIXED text of this class's recorded message, written out here rather than read
    // from the implementation, so a change in the wording fails this suite. The variable
    // part is the `IdentityStoreId` of the request each row makes.
    const RECORDED_PREFIX: &str = "IdentityStore not present for IdentityStoreId: ";

    // Rows differ along the FORM of an identifier that names a store outside this
    // account — the partition spelling, the owning account, and whether the id is the
    // `d-` or the UUID form the modelled pattern admits — and along which operation is
    // addressed to it.
    let identifiers: Vec<(&str, String)> = vec![
        ("another account's d- store", MISSING_STORE.to_string()),
        (
            "another account's store in UUID form",
            "arn:aws:identitystore::210987654321:identitystore/11111111-2222-3333-4444-555555555555"
                .to_string(),
        ),
        (
            "another account's store in another partition",
            format!("arn:aws-cn:identitystore::555555555555:identitystore/{STORE}"),
        ),
    ];
    let requests: [(&str, &str); 4] = [
        ("ListUsers", "{}"),
        ("ListGroups", "{}"),
        ("DescribeUser", UNKNOWN_ID),
        ("CreateGroup", "a group never stored"),
    ];

    for (identifier_case, identifier) in &identifiers {
        for (operation, argument) in requests {
            let case = format!("{identifier_case} / {operation}");
            let mut request = json!({ "IdentityStoreId": identifier });
            match operation {
                "DescribeUser" => request["UserId"] = json!(argument),
                "CreateGroup" => request["DisplayName"] = json!(argument),
                _ => {}
            }
            let (status, code, body) = call(&router, operation, request).await;
            assert_eq!(
                (status, code.ends_with("ResourceNotFoundException")),
                (NOT_FOUND, true),
                "case {case:?}: expected {NOT_FOUND} ResourceNotFoundException, \
                 got {status} {code} with {body}"
            );
            assert_eq!(
                body["ResourceType"].as_str().unwrap_or_default(),
                "IDENTITY_STORE",
                "case {case:?}: expected the identity store to be the missing resource, \
                 got {body}"
            );
            assert_eq!(
                crate::harness::error_message(&body),
                format!("{RECORDED_PREFIX}{identifier}"),
                "case {case:?}: expected the store class's recorded message to name the \
                 requested IdentityStoreId, got {body}"
            );
            assert_eq!(
                crate::harness::error_message(&body),
                identitystore::state::identity_store_not_found_message(identifier),
                "case {case:?}: expected the handler and the crate's one renderer of that \
                 message to agree, got {body}"
            );
            assert!(
                body.get("ResourceId").unwrap_or(&Value::Null).is_null(),
                "case {case:?}: expected no ResourceId: an IdentityStoreId is not a \
                 modelled ResourceId, got {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_duplicate_create_is_refused_with_its_claims_fixed_message() {
    let router = emulator();

    // Rows differ along the form and size of the value whose uniqueness collides: the
    // message is the same constant for every one of them.
    let display_names: Vec<(&str, String)> = vec![
        ("an ascii name", "engineering".to_string()),
        ("a unicode name", "équipe-日本-🙂".to_string()),
        ("a single-character name", "g".to_string()),
        (
            "a name at the modelled maximum",
            "n".repeat(DISPLAY_NAME_MAX_LEN),
        ),
    ];

    for (case, display_name) in &display_names {
        let group = create_group(&router, STORE, display_name, case).await;
        let message = refusal_message(
            &router,
            "CreateGroup",
            json!({ "IdentityStoreId": STORE, "DisplayName": display_name }),
            CONFLICT,
            "ConflictException",
            case,
        )
        .await;
        // The message EQUALS the claim's constant, which is itself the proof that
        // nothing of the request — the `@sensitive` name included — reached it; the
        // assertion below adds that the winning record's id did not either.
        assert_eq!(
            message, "Duplicate GroupDisplayName",
            "case {case:?}: expected the claim's fixed message, got {message:?}"
        );
        assert!(
            !message.contains(&group),
            "case {case:?}: expected no id of the group that already holds the name in \
             the message, got {message:?}"
        );
    }

    // `UserName` is bounded at 128 rather than 1024, so its rows carry their own
    // maximum; every row is whitespace-free, which its pattern demands.
    let user_names: Vec<(&str, String)> = vec![
        ("an ascii name", "alice".to_string()),
        ("a unicode name", "élodie-日本-🙂".to_string()),
        ("a single-character name", "u".to_string()),
        (
            "a name at the modelled maximum",
            "n".repeat(USER_NAME_MAX_LEN),
        ),
    ];

    for (case, user_name) in &user_names {
        let user = create_user(&router, STORE, user_name, case).await;
        let message = refusal_message(
            &router,
            "CreateUser",
            json!({ "IdentityStoreId": STORE, "UserName": user_name }),
            CONFLICT,
            "ConflictException",
            case,
        )
        .await;
        assert_eq!(
            message, "Duplicate UserName",
            "case {case:?}: expected the claim's fixed message, got {message:?}"
        );
        assert!(
            !message.contains(&user),
            "case {case:?}: expected no id of the user that already holds the name in \
             the message, got {message:?}"
        );
    }

    // The claim is the NAME's, not the create's: an update that renames a user onto a
    // name another user holds violates the same claim and states the same constant.
    let case = "an update onto a taken user name";
    let taken = "rename-target";
    let holder = create_user(&router, STORE, taken, case).await;
    let renamed = create_user(&router, STORE, "rename-source", case).await;
    let message = refusal_message(
        &router,
        "UpdateUser",
        json!({
            "IdentityStoreId": STORE,
            "UserId": renamed,
            "Operations": [{ "AttributePath": "userName", "AttributeValue": taken }],
        }),
        CONFLICT,
        "ConflictException",
        case,
    )
    .await;
    assert_eq!(
        message, "Duplicate UserName",
        "case {case:?}: expected the claim's fixed message, got {message:?}"
    );
    assert!(
        !message.contains(&holder) && !message.contains(taken),
        "case {case:?}: expected neither the taken name nor its holder's id in the \
         message, got {message:?}"
    );

    // A membership is a claim on the (group, member) PAIR, so the rows differ along the
    // pair: a second member of one group, and a second group of one member.
    let case = "a repeated membership";
    let group = create_group(&router, STORE, "membership-claim", case).await;
    let other_group = create_group(&router, STORE, "membership-claim-other", case).await;
    let user = create_user(&router, STORE, "membership-claim", case).await;
    let other_user = create_user(&router, STORE, "membership-claim-other", case).await;

    for (case, group_id, user_id) in [
        ("one pair", group.clone(), user.clone()),
        ("another member of the same group", group.clone(), other_user),
        ("another group for the same member", other_group, user),
    ] {
        let request = json!({
            "IdentityStoreId": STORE,
            "GroupId": group_id,
            "MemberId": { "UserId": user_id },
        });
        let created = ok(&router, "CreateGroupMembership", request.clone(), case).await;
        let membership = string(&created, "MembershipId", case);
        let message = refusal_message(
            &router,
            "CreateGroupMembership",
            request,
            CONFLICT,
            "ConflictException",
            case,
        )
        .await;
        assert_eq!(
            message, "Member and Group relationship already exists",
            "case {case:?}: expected the claim's fixed message, got {message:?}"
        );
        assert!(
            !message.contains(&membership) && !message.contains(&group_id),
            "case {case:?}: expected no id of the existing membership in the message, \
             got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_rejected_value_cannot_word_the_clause_it_is_rejected_by() {
    let router = emulator();
    let case = "a sensitive value spelling the envelope's own separator";
    // Both halves of a clause are the service's own words: the member path and the
    // requirement of the constraint CLASS that failed. A value that spells the
    // separator between them would, if the renderer read back its own rendered
    // sentence, have its tail handed to the caller as the requirement — and on a
    // `@sensitive` member that is the very value the clause withholds. This value
    // carries the separator and is over its length bound, so it fails BOTH the length
    // and the pattern (whitespace is outside `UserName`'s pattern): two clauses, one
    // envelope, nothing of the value in either.
    let crafted = format!(
        "a' at 'x'{CONSTRAINT_SEPARATOR}zzz{}",
        "z".repeat(USER_NAME_MAX_LEN)
    );
    let message = refusal_message(
        &router,
        "CreateUser",
        json!({ "IdentityStoreId": STORE, "UserName": crafted.clone() }),
        400,
        "ValidationException",
        case,
    )
    .await;

    let expected = format!(
        "2 validation errors detected: {}; {}",
        redacted_clause(
            "userName",
            &format!("Member must have length less than or equal to {USER_NAME_MAX_LEN}")
        ),
        redacted_clause("userName", &pattern_requirement(USER_NAME_PATTERN)),
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected message {expected:?}, got {message:?}"
    );    assert!(
        !message.contains("zzz") && !message.contains("at 'x'"),
        "case {case:?}: expected no fragment of the rejected value in the message, \
         got {message:?}"
    );
}

#[test]
fn the_renderer_reads_every_operations_input_schema() {
    // The element constraint set rule 3 composes is read off the operation input
    // schemas, which the renderer enumerates by hand because a refusal does not say
    // which operation it came from. An operation missing from that enumeration loses the
    // rule silently, so the model's own operation count pins it.
    let model: Value = serde_json::from_str(MODEL).expect("the service's model parses");
    let operations = model["shapes"]
        .as_object()
        .expect("the model carries a shape map")
        .values()
        .filter(|shape| shape["type"] == "operation")
        .count();
    let enumerated = identitystore::service::validation::input_schemas().len();
    assert_eq!(
        enumerated, operations,
        "expected the renderer to read every operation's input schema: it enumerates \
         {enumerated} of the model's {operations} operations"
    );
}

#[test]
fn the_redacted_member_set_is_the_models_own_sensitive_set() {
    // `@sensitive` is a model fact the generated runtime schema does not carry, so the
    // renderer restates it as a list of member names. This derives the same set from the
    // model itself — every member whose target shape carries `smithy.api#sensitive` —
    // so the restatement cannot drift from the model without a failing test.
    let model: Value = serde_json::from_str(MODEL).expect("the service's model parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model carries a shape map");

    let sensitive_shapes: BTreeSet<&str> = shapes
        .iter()
        .filter(|(_, shape)| shape["traits"].get("smithy.api#sensitive").is_some())
        .map(|(id, _)| id.as_str())
        .collect();
    assert!(
        !sensitive_shapes.is_empty(),
        "expected the model to mark some shape @sensitive"
    );

    let mut from_model: BTreeSet<String> = BTreeSet::new();
    for shape in shapes.values() {
        let Some(members) = shape["members"].as_object() else {
            continue;
        };
        for (name, member) in members {
            let target = member["target"].as_str().unwrap_or_default();
            // A member is sensitive when its target shape is, or when the member itself
            // carries the trait.
            if sensitive_shapes.contains(target)
                || member["traits"].get("smithy.api#sensitive").is_some()
            {
                let mut chars = name.chars();
                let lower_camel = match chars.next() {
                    Some(first) => first.to_lowercase().chain(chars).collect(),
                    None => String::new(),
                };
                from_model.insert(lower_camel);
            }
        }
    }

    let restated: BTreeSet<String> = identitystore::service::validation::SENSITIVE_MEMBERS
        .iter()
        .map(|member| (*member).to_string())
        .collect();
    assert_eq!(
        restated, from_model,
        "expected the redacted member set to be the model's own @sensitive set: \
         missing {:?}, extra {:?}",
        from_model.difference(&restated).collect::<Vec<_>>(),
        restated.difference(&from_model).collect::<Vec<_>>()
    );
}

// ---------------------------------------------------------------------------------------
// Rule 4, 5 and 6: the attribute-size statement, the order a member's constraint classes
// are stated in, and the clauses that quote a COLLECTION member or the parts of a request
// the boundary walk does not visit. Each is asserted over a TABLE whose rows differ along
// what the rule generalises over — the member, the operation, the shape it targets, the
// constraint class, the form of the value — rather than over the one case a recording
// pins.
// ---------------------------------------------------------------------------------------

/// A `UserName` for a row that has to carry one, distinct per row so no row collides with
/// another row's uniqueness claim.
fn row_user_name(case: &str) -> String {
    format!(
        "row-{}",
        case.chars()
            .map(|letter| if letter.is_alphanumeric() { letter } else { '-' })
            .collect::<String>()
    )
}

/// A value one character past the maximum the attribute text class declares.
fn over_long_text() -> String {
    "a".repeat(DISPLAY_NAME_MAX_LEN + 1)
}

/// Rule 4: a value past the maximum of the ATTRIBUTE TEXT shape its member targets is
/// refused as the attribute's SIZE, naming the attribute by its path with no list position
/// in it — and only a MAXIMUM, and only for that class.
///
/// Rows span the member's position (a top-level member, a sub-attribute of a structure
/// member, a member inside a list element), the resource (a user, a group), the list the
/// element belongs to, and the code path that noticed it (the request boundary for a
/// modelled member, the attribute reader for an `AttributeOperation`'s value).
#[tokio::test]
async fn an_attribute_value_past_its_maximum_is_refused_as_the_attributes_size() {
    let router = emulator();
    let over = over_long_text();
    let case = "a user to update";
    let user = create_user(&router, STORE, "attribute-size", case).await;

    // (case, operation, the member the request carries the value in, the attribute path the
    // statement names)
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a top-level member of a user",
            "CreateUser",
            json!({ "Locale": over }),
            "locale",
        ),
        (
            "another top-level member, whose shape is the same",
            "CreateUser",
            json!({ "Website": over }),
            "website",
        ),
        (
            "a sub-attribute of a structure member",
            "CreateUser",
            json!({ "Name": { "GivenName": over } }),
            "name.givenName",
        ),
        (
            "another sub-attribute of the same structure",
            "CreateUser",
            json!({ "Name": { "HonorificSuffix": over } }),
            "name.honorificSuffix",
        ),
        (
            "a member inside a list element, which names no position",
            "CreateUser",
            json!({ "Addresses": [{ "Formatted": over }] }),
            "addresses.formatted",
        ),
        (
            "a member of another list's element",
            "CreateUser",
            json!({ "Emails": [{ "Type": over }] }),
            "emails.type",
        ),
        (
            "a required member of a list element",
            "CreateUser",
            json!({ "Photos": [{ "Value": over }] }),
            "photos.value",
        ),
        (
            "a group's description",
            "CreateGroup",
            json!({ "Description": over }),
            "description",
        ),
        (
            "a group's display name, whose shape is the other text shape",
            "CreateGroup",
            json!({ "DisplayName": over }),
            "displayName",
        ),
    ];

    for (case, operation, members, path) in rows {
        let mut request = json!({ "IdentityStoreId": STORE });
        if operation == "CreateUser" {
            request["UserName"] = json!(row_user_name(case));
        } else if members.get("DisplayName").is_none() {
            request["DisplayName"] = json!(row_user_name(case));
        }
        for (member, value) in members.as_object().expect("an object") {
            request[member] = value.clone();
        }
        let message =
            refusal_message(&router, operation, request, 400, "ValidationException", case).await;
        let expected = attribute_size(path, DISPLAY_NAME_MAX_LEN);
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
    }

    // The same statement from the other code path: the value of an `AttributeOperation`,
    // which the model types as a document the boundary walks nothing of.
    let case = "an attribute an update writes";
    let message = refusal_message(
        &router,
        "UpdateUser",
        json!({
            "IdentityStoreId": STORE,
            "UserId": user,
            "Operations": [{ "AttributePath": "nickName", "AttributeValue": over }],
        }),
        400,
        "ValidationException",
        case,
    )
    .await;
    let expected = attribute_size("nickName", DISPLAY_NAME_MAX_LEN);
    assert_eq!(
        message, expected,
        "case {case:?}: expected message {expected:?}, got {message:?}"
    );

    // The statement is about the BOUND: the same members at exactly the maximum are stored.
    let at_bound = "a".repeat(DISPLAY_NAME_MAX_LEN);
    for (case, member) in [
        ("a locale at the maximum", "Locale"),
        ("a website at the maximum", "Website"),
    ] {
        let mut request = json!({
            "IdentityStoreId": STORE,
            "UserName": row_user_name(case),
        });
        request[member] = json!(at_bound.clone());
        ok(&router, "CreateUser", request, case).await;
    }

    // And only for that class: a member whose shape is not the attribute text class keeps
    // the constraint clause for its own maximum, whichever operation carries it.
    for (case, operation, request, expected) in [
        (
            "a user name, whose shape bounds it shorter",
            "CreateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserName": "u".repeat(USER_NAME_MAX_LEN + 1),
            }),
            one_error(&redacted_clause(
                "userName",
                &max_length_requirement(USER_NAME_MAX_LEN),
            )),
        ),
        (
            "an attribute path, which is no attribute value at all",
            "UpdateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserId": "a1b2c3d4-5678-90ab-cdef-aaaa11112222",
                "Operations": [{
                    "AttributePath": "p".repeat(256),
                    "AttributeValue": "x",
                }],
            }),
            one_error(&clause(
                &"p".repeat(256),
                "operations.1.member.attributePath",
                &max_length_requirement(255),
            )),
        ),
    ] {
        let message =
            refusal_message(&router, operation, request, 400, "ValidationException", case).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
    }
}

/// Rule 5: a member that failed several of its own constraints reports every one of them,
/// in the order this API states the classes in — the `@length` bound first for the
/// attribute text of a user or a group, the `@pattern` first for every other member.
///
/// Rows span the shape (a resource id, a pagination-free attribute path, the attribute text
/// class), the bound that was broken (the minimum, the maximum) and the operation.
#[tokio::test]
async fn a_member_reports_every_constraint_it_failed_in_the_order_the_service_states_them() {
    let router = emulator();
    // An id past the `ResourceId` maximum whose ARN partition is outside the partition
    // grammar too, so it fails the pattern as well as the length.
    let over_long_id = format!(
        "arn:aws{}:identitystore:::user/a1b2c3d4-5678-90ab-cdef-aaaa11112222",
        "x".repeat(37)
    );

    // (case, operation, request, member path, the requirements in the order they are stated)
    let rows: Vec<(&str, &str, Value, &str, Vec<String>)> = vec![
        (
            "a resource id past its maximum and outside its pattern",
            "DeleteUser",
            json!({ "IdentityStoreId": STORE, "UserId": over_long_id.clone() }),
            "userId",
            vec![
                pattern_requirement(RESOURCE_ID_PATTERN),
                max_length_requirement(100),
            ],
        ),
        (
            "the same shape on another operation, empty",
            "DescribeGroup",
            json!({ "IdentityStoreId": STORE, "GroupId": "" }),
            "groupId",
            vec![
                pattern_requirement(RESOURCE_ID_PATTERN),
                min_length_requirement(TEXT_MIN_LEN),
            ],
        ),
        (
            "an attribute path that is empty",
            "UpdateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserId": "a1b2c3d4-5678-90ab-cdef-aaaa11112222",
                "Operations": [{ "AttributePath": "", "AttributeValue": "x" }],
            }),
            "operations.1.member.attributePath",
            vec![
                pattern_requirement(ATTRIBUTE_PATH_PATTERN),
                min_length_requirement(TEXT_MIN_LEN),
            ],
        ),
    ];

    for (case, operation, request, path, requirements) in rows {
        let message =
            refusal_message(&router, operation, request, 400, "ValidationException", case).await;
        let clauses: Vec<String> = requirements
            .iter()
            .map(|requirement| {
                if SENSITIVE_MEMBER_PATHS.contains(&path) {
                    redacted_clause(path, requirement)
                } else {
                    clause(&value_of(&message, path), path, requirement)
                }
            })
            .collect();
        let expected = errors(&clauses);
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
    }

    // The attribute text class states its length bound FIRST, which is the other half of
    // the same rule: the empty value of one of its members fails the minimum and the
    // pattern, and the minimum is stated first.
    let case = "an empty member of the attribute text class";
    let message = refusal_message(
        &router,
        "CreateUser",
        json!({ "IdentityStoreId": STORE, "UserName": "order-empty-text", "NickName": "" }),
        400,
        "ValidationException",
        case,
    )
    .await;
    let expected = errors(&[
        redacted_clause("nickName", &min_length_requirement(TEXT_MIN_LEN)),
        redacted_clause("nickName", &pattern_requirement(SENSITIVE_TEXT_PATTERN)),
    ]);
    assert_eq!(
        message, expected,
        "case {case:?}: expected message {expected:?}, got {message:?}"
    );
}

/// The member paths whose value this service never echoes, for the rows above.
const SENSITIVE_MEMBER_PATHS: &[&str] = &["nickName", "userName"];

/// The value a clause of `message` quoted at `path`, so a row can assert the rest of the
/// clause without restating a value the request built.
fn value_of(message: &str, path: &str) -> String {
    message
        .split_once(&format!("' at '{path}'"))
        .and_then(|(head, _)| head.rsplit_once("Value '"))
        .map(|(_, value)| value.to_string())
        .unwrap_or_default()
}

/// Rule 6, first half: a clause about a COLLECTION member quotes the collection the caller
/// sent — rendered as its entries, with a `@sensitive` member of an entry withheld — and
/// not the number of entries it held.
///
/// Rows span the collection (a list of structures, a list of ids), the constraint class
/// (the list's own `@length`, its elements' constraints), the element shape and the
/// operation.
#[tokio::test]
async fn a_refused_collection_member_quotes_the_collection_the_caller_sent() {
    let router = emulator();
    let case = "the resources a collection case needs";
    let group = create_group(&router, STORE, "collection wording", case).await;
    let user = create_user(&router, STORE, "collection-wording", case).await;

    // A photo as the clause renders one: every member the model declares, in its order,
    // with the text ones withheld.
    let photo = "Photo(value=*** REDACTED ***, type=*** REDACTED ***, display=*** REDACTED ***, \
                 primary=true)";
    let photos: Vec<Value> = (0..4)
        .map(|index| {
            json!({
                "Value": format!("https://example.invalid/{index}.png"),
                "Type": "photo",
                "Display": "a photo",
                "Primary": true,
            })
        })
        .collect();
    // An email, whose shape declares one member fewer, and whose list is bounded at one.
    let emails = json!([
        { "Value": "ada@example.invalid", "Type": "Work", "Primary": true },
        { "Value": "ada@example.test" },
    ]);

    // (case, operation, request, expected message)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a list of structures past its maximum",
            "CreateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserName": "collection-photos",
                "Photos": photos,
            }),
            one_error(&clause(
                &format!("[{photo}, {photo}, {photo}, {photo}]"),
                "photos",
                &max_length_requirement(3),
            )),
        ),
        (
            "another list of structures, with a member absent from one entry",
            "CreateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserName": "collection-emails",
                "Emails": emails,
            }),
            one_error(&clause(
                "[Email(value=*** REDACTED ***, type=*** REDACTED ***, primary=true, \
                 verificationStatus=null), \
                 Email(value=*** REDACTED ***, type=null, primary=false, \
                 verificationStatus=null)]",
                "emails",
                &max_length_requirement(1),
            )),
        ),
        (
            "a list of ids whose ELEMENTS failed, quoted as the caller sent it",
            "IsMemberInGroups",
            json!({
                "IdentityStoreId": STORE,
                "MemberId": { "UserId": user.clone() },
                "GroupIds": [group.clone(), "a1b2c3d4-5678-90ab-cdef-aaaa1111222g"],
            }),
            one_error(&clause(
                &format!("[{group}, a1b2c3d4-5678-90ab-cdef-aaaa1111222g]"),
                "groupIds",
                &element_requirement(100, 1, RESOURCE_ID_PATTERN),
            )),
        ),
    ];

    for (case, operation, request, expected) in rows {
        let message =
            refusal_message(&router, operation, request, 400, "ValidationException", case).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(" items'"),
            "case {case:?}: expected the collection rather than its size, got {message:?}"
        );
    }

    // The entries of a list of DOCUMENTS are rendered the same way, and the list bounded at
    // 100 is quoted whole: one row with the entries the request sent.
    let case = "a list of attribute operations past its maximum";
    let operations: Vec<Value> = (0..101)
        .map(|index| json!({ "AttributePath": "description", "AttributeValue": format!("v{index}") }))
        .collect();
    let rendered: Vec<String> = (0..101)
        .map(|index| format!("AttributeOperation(attributePath=description, attributeValue=v{index})"))
        .collect();
    let message = refusal_message(
        &router,
        "UpdateGroup",
        json!({
            "IdentityStoreId": STORE,
            "GroupId": group,
            "Operations": operations,
        }),
        400,
        "ValidationException",
        case,
    )
    .await;
    let expected = one_error(&clause(
        &format!("[{}]", rendered.join(", ")),
        "operations",
        &max_length_requirement(100),
    ));
    assert_eq!(
        message, expected,
        "case {case:?}: expected message {expected:?}, got {message:?}"
    );

    // How large the entries are is the caller's too, so the quoted collection stops at a
    // ceiling and states how many entries there were instead of the rest: the message a
    // request can produce is bounded by this service and not by the request.
    let case = "a list whose entries are longer than the quoted value may be";
    let long_operations: Vec<Value> = (0..101)
        .map(|index| {
            json!({
                "AttributePath": "description",
                "AttributeValue": format!("{index}-{}", "v".repeat(1024)),
            })
        })
        .collect();
    let message = refusal_message(
        &router,
        "UpdateGroup",
        json!({
            "IdentityStoreId": STORE,
            "GroupId": group,
            "Operations": long_operations,
        }),
        400,
        "ValidationException",
        case,
    )
    .await;
    assert!(
        message.len() < 32 * 1024 && message.contains("... [101 entries]"),
        "case {case:?}: expected the quoted collection to stop at its ceiling and state \
         the entry count, got a {}-byte message",
        message.len()
    );
    assert!(
        message.ends_with(&format!(
            "at 'operations'{CONSTRAINT_SEPARATOR}{}",
            max_length_requirement(100)
        )),
        "case {case:?}: expected the clause to state the bound it broke, got {message:?}"
    );
}

/// Rule 6, second half: the parts of a request the boundary walk does not visit are
/// checked by this service and stated as the constraint SET they must satisfy — a map's
/// KEYS, a union's member, and an element shape whose applied expression is narrower than
/// the model snapshot's trait.
#[tokio::test]
async fn the_parts_the_boundary_does_not_walk_are_checked_and_stated_as_their_set() {
    let router = emulator();
    let case = "the resources a part case needs";
    let group = create_group(&router, STORE, "unwalked parts", case).await;
    let user = create_user(&router, STORE, "unwalked-parts", case).await;

    // The key constraints `Extensions` declares, in the order a service states them; a map
    // carries no null key, so no "must not be null" closes the set
    // (`smithy_query(query="shape",shape="Extensions,ExtensionName")`).
    let key_requirement = format!(
        "Map keys must satisfy constraint: [Member must have length less than or equal to 50, \
         Member must have length greater than or equal to 1, \
         Member must satisfy regular expression pattern: {EXTENSION_NAME_PATTERN}]"
    );
    // (case, the extension key, the entries it maps to)
    let keys: Vec<(&str, String, Value)> = vec![
        (
            "a key one character past the maximum",
            format!("aws:identitystore:{}", "z".repeat(33)),
            json!({ "employeeNumber": "40917" }),
        ),
        ("an empty key", String::new(), json!({})),
        (
            "a key outside the key shape's pattern",
            "not:an:extension".to_string(),
            json!({ "department": "research" }),
        ),
    ];
    for (case, key, entries) in keys {
        let user_name = row_user_name(case);
        let message = refusal_message(
            &router,
            "CreateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserName": user_name.clone(),
                "Extensions": { key.clone(): entries.clone() },
            }),
            400,
            "ValidationException",
            case,
        )
        .await;
        let rendered_entries: Vec<String> = entries
            .as_object()
            .expect("an object")
            .iter()
            .map(|(member, value)| {
                format!("{member}={}", value.as_str().unwrap_or_default())
            })
            .collect();
        let expected = one_error(&clause(
            &format!("{{{key}={{{}}}}}", rendered_entries.join(", ")),
            "extensions",
            &key_requirement,
        ));
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
        // Nothing was created, so the name the refused request claimed is still free.
        ok(
            &router,
            "CreateUser",
            json!({ "IdentityStoreId": STORE, "UserName": user_name }),
            case,
        )
        .await;
    }

    // The key the model's own pattern admits is stored.
    let case = "the extension name the model admits";
    ok(
        &router,
        "CreateUser",
        json!({
            "IdentityStoreId": STORE,
            "UserName": row_user_name(case),
            "Extensions": { "aws:identitystore:enterprise": { "department": "research" } },
        }),
        case,
    )
    .await;

    // A `MemberId` is a UNION whose member targets `ResourceId`, which the walk does not
    // visit: a value outside that shape is a bad REQUEST on every operation that names a
    // member by one, not a member that is missing.
    let over_long_id = format!("{}x", "a1b2c3d4-5678-90ab-cdef-aaaa11112222".repeat(3));
    for (case, member_id, requirements) in [
        (
            "a member id past the maximum and outside the pattern",
            over_long_id.clone(),
            vec![
                pattern_requirement(RESOURCE_ID_PATTERN),
                max_length_requirement(100),
            ],
        ),
        (
            "an empty member id",
            String::new(),
            vec![
                pattern_requirement(RESOURCE_ID_PATTERN),
                min_length_requirement(1),
            ],
        ),
    ] {
        for operation in [
            "CreateGroupMembership",
            "GetGroupMembershipId",
            "IsMemberInGroups",
            "ListGroupMembershipsForMember",
        ] {
            let case = format!("{operation}, {case}");
            let mut request = json!({
                "IdentityStoreId": STORE,
                "MemberId": { "UserId": member_id.clone() },
            });
            match operation {
                "IsMemberInGroups" => request["GroupIds"] = json!([group.clone()]),
                "CreateGroupMembership" | "GetGroupMembershipId" => {
                    request["GroupId"] = json!(group.clone());
                }
                _ => {}
            }
            let message =
                refusal_message(&router, operation, request, 400, "ValidationException", &case)
                    .await;
            let clauses: Vec<String> = requirements
                .iter()
                .map(|requirement| clause(&member_id, "memberId.userId", requirement))
                .collect();
            let expected = errors(&clauses);
            assert_eq!(
                message, expected,
                "case {case:?}: expected message {expected:?}, got {message:?}"
            );
        }
    }

    // The same operations serve the live user, so the refusals above come from the VALUE
    // and not from always refusing a member.
    for operation in ["IsMemberInGroups", "ListGroupMembershipsForMember"] {
        let case = format!("{operation}, a member id inside its shape");
        let mut request = json!({
            "IdentityStoreId": STORE,
            "MemberId": { "UserId": user.clone() },
        });
        if operation == "IsMemberInGroups" {
            request["GroupIds"] = json!([group.clone()]);
        }
        ok(&router, operation, request, &case).await;
    }
}

/// The element constraints `ApiRestrictSourceVpcs` applies, in the order a service states
/// them: the entries are VPC ARNs (`smithy_query(query="shape",shape="VpcArn")` for the
/// bounds, and the member's own documentation for the ARN form).
fn vpc_arn_requirement() -> String {
    element_requirement(
        128,
        12,
        r"arn:aws(-[a-z]{1,5}){0,3}:ec2:[a-z]{2,4}(-[a-z]{1,10}){1,3}-[0-9]{1,2}:[0-9]{12}:vpc/vpc-([0-9a-f]){8}(([0-9a-f]){9})?",
    )
}

/// A VPC the network configuration does not restrict access to: an entry that names a VPC
/// but is no ARN is refused with the constraint set its elements must satisfy, over the
/// list as the caller sent it, and the store stays under the configuration it was already
/// under.
///
/// Rows span the form and the position of the offending entry: a bare VPC id of either
/// length the id form admits, two of them, and one beside a valid ARN.
#[tokio::test]
async fn a_vpc_entry_that_is_not_an_arn_is_refused_with_its_element_constraints() {
    let router = emulator();
    let valid = format!(
        "arn:aws:ec2:us-east-1:{}:vpc/vpc-0123abcd",
        engine::emulator_account_id()
    );
    let rows: Vec<(&str, Vec<String>)> = vec![
        ("a bare VPC id", vec!["vpc-0123abcd".to_string()]),
        (
            "a bare id in the longer form the id admits",
            vec!["vpc-0123456789abcdef0".to_string()],
        ),
        (
            "two bare ids",
            vec![
                "vpc-0123abcd".to_string(),
                "vpc-0123456789abcdef0".to_string(),
            ],
        ),
        (
            "a valid ARN beside a bare id",
            vec![valid.clone(), "vpc-0123abcd".to_string()],
        ),
    ];

    for (case, entries) in rows {
        let message = refusal_message(
            &router,
            "UpdateIdentityStore",
            json!({
                "IdentityStoreId": STORE,
                "NetworkConfiguration": {
                    "VpceAccessRequired": false,
                    "ApiRestrictSourceVpcs": entries.clone(),
                },
            }),
            400,
            "ValidationException",
            case,
        )
        .await;
        let expected = one_error(&clause(
            &format!("[{}]", entries.join(", ")),
            "networkConfiguration.apiRestrictSourceVpcs",
            &vpc_arn_requirement(),
        ));
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
        // Nothing was configured: the store is still under the unrestricted configuration.
        let described = ok(
            &router,
            "DescribeIdentityStore",
            json!({ "IdentityStoreId": STORE }),
            case,
        )
        .await;
        assert_eq!(
            described["NetworkConfiguration"],
            json!({ "VpceAccessRequired": false }),
            "case {case:?}: expected the refused configuration to change nothing, got {described}"
        );
    }

    // The ARN form of the same VPC is a value the member holds.
    let case = "the ARN form of a VPC";
    ok(
        &router,
        "UpdateIdentityStore",
        json!({
            "IdentityStoreId": STORE,
            "NetworkConfiguration": {
                "VpceAccessRequired": false,
                "ApiRestrictSourceVpcs": [valid],
            },
        }),
        case,
    )
    .await;
}

/// An `AlternateIdentifier` naming an attribute the resource is not uniquely identified by
/// is refused as that attribute's uniqueness, whichever operation resolves by one and
/// whatever the path's shape.
///
/// Rows span the operation, the resource class, and the form of the path: a multi-segment
/// path the modelled `AttributePath` admits, another resource's unique attribute, and an
/// attribute neither resolves by.
#[tokio::test]
async fn a_unique_attribute_the_resource_has_none_of_is_refused_as_that_attribute() {
    let router = emulator();

    for (operation, paths) in [
        (
            "GetGroupId",
            ["displayName.value.text", "userName", "description"],
        ),
        (
            "GetUserId",
            ["userName.value.text", "displayName", "title"],
        ),
    ] {
        for path in paths {
            let case = format!("{operation} by {path}");
            let message = refusal_message(
                &router,
                operation,
                json!({
                    "IdentityStoreId": STORE,
                    "AlternateIdentifier": {
                        "UniqueAttribute": { "AttributePath": path, "AttributeValue": "x" },
                    },
                }),
                400,
                "ValidationException",
                &case,
            )
            .await;
            let expected = format!("The attribute {path} is not a unique attribute");
            assert_eq!(
                message, expected,
                "case {case:?}: expected message {expected:?}, got {message:?}"
            );
        }
    }
}

#[test]
fn the_attribute_text_member_set_is_the_models_own() {
    // The attribute-size statement is stated of the members whose target is one of the
    // model's two attribute TEXT shapes, which the renderer restates as a list of member
    // names. This derives the same set from the model itself, so the restatement cannot
    // drift from the model without a failing test.
    let model: Value = serde_json::from_str(MODEL).expect("the service's model parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model carries a shape map");

    // The two shapes are the ones that declare the attribute text class: length 1..1024 and
    // the one pattern they share.
    let text_shapes: BTreeSet<&str> = shapes
        .iter()
        .filter(|(_, shape)| {
            shape["traits"]["smithy.api#length"]["max"].as_i64() == Some(1024)
                && shape["traits"]
                    .get("smithy.api#pattern")
                    .and_then(Value::as_str)
                    .is_some_and(|pattern| pattern.contains("\\p{L}"))
        })
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(
        text_shapes.len(),
        2,
        "expected the model to declare the two attribute text shapes, got {text_shapes:?}"
    );

    let mut from_model: BTreeSet<String> = BTreeSet::new();
    for shape in shapes.values() {
        let Some(members) = shape["members"].as_object() else {
            continue;
        };
        for (name, member) in members {
            if text_shapes.contains(member["target"].as_str().unwrap_or_default()) {
                from_model.insert(lower_camel_member(name));
            }
        }
    }

    let restated: BTreeSet<String> =
        identitystore::service::validation::ATTRIBUTE_TEXT_MEMBERS
            .iter()
            .map(|member| (*member).to_string())
            .collect();
    assert_eq!(
        restated, from_model,
        "expected the attribute text member set to be the model's own: missing {:?}, \
         extra {:?}",
        from_model.difference(&restated).collect::<Vec<_>>(),
        restated.difference(&from_model).collect::<Vec<_>>()
    );
}

#[test]
fn the_rendered_element_shapes_are_the_models_own() {
    // A clause quotes a collection as its entries, which needs each element structure's
    // members and the model's `@sensitive` answer for each — facts the runtime schema of a
    // list member does not carry, so the renderer restates them. This derives the same
    // facts from the model, so the restatement cannot drift from it silently.
    let model: Value = serde_json::from_str(MODEL).expect("the service's model parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model carries a shape map");
    let sensitive_shapes: BTreeSet<&str> = shapes
        .iter()
        .filter(|(_, shape)| shape["traits"].get("smithy.api#sensitive").is_some())
        .map(|(id, _)| id.as_str())
        .collect();

    for (member, shape_name, members) in
        identitystore::service::refused_request::element_shapes()
    {
        let declared = shape(&model, shape_name)["members"]
            .as_object()
            .unwrap_or_else(|| panic!("expected the model to declare the members of {shape_name}"));
        let from_model: BTreeSet<(String, bool)> = declared
            .iter()
            .map(|(name, member)| {
                let sensitive = sensitive_shapes
                    .contains(member["target"].as_str().unwrap_or_default())
                    || member["traits"].get("smithy.api#sensitive").is_some();
                (name.clone(), sensitive)
            })
            .collect();
        let restated: BTreeSet<(String, bool)> = members
            .iter()
            .map(|(name, sensitive)| ((*name).to_string(), *sensitive))
            .collect();
        assert_eq!(
            restated, from_model,
            "case {member:?}: expected the rendering of {shape_name} to state the model's \
             own members: missing {:?}, extra {:?}",
            from_model.difference(&restated).collect::<Vec<_>>(),
            restated.difference(&from_model).collect::<Vec<_>>()
        );
    }
}

/// Rule 1's other half: the expression a clause reports is the one that was APPLIED, so a
/// value the model's looser trait admits and this API does not is refused — and refused
/// with that expression.
///
/// The model spells the partition of an ARN as a wildcard admitting any string of
/// lower-case letters after `aws`; what this API applies to the id it resolves a resource
/// by is the partition grammar. Rows span the member (every scalar id member of this
/// model's operations), the operation, and what the value breaks: the partition alone, the
/// partition and the length together, and a partition the grammar does admit.
#[tokio::test]
async fn an_id_outside_the_applied_partition_grammar_is_refused_with_that_expression() {
    let router = emulator();
    let case = "the resources an applied-expression case needs";
    let user = create_user(&router, STORE, "applied-expression", case).await;
    let group = create_group(&router, STORE, "applied expression", case).await;

    // An ARN of the live resource whose partition only the model's wildcard admits: every
    // other segment of it is the form the pattern declares.
    let in_wildcard_partition = |kind: &str, id: &str| {
        format!("arn:awsxxxxxxxx:identitystore:::{kind}/{id}")
    };

    // (case, operation, the id member, the resource segment of an ARN, the live id)
    let members: [(&str, &str, &str, &str, &str); 3] = [
        ("DescribeUser", "DescribeUser", "UserId", "user", user.as_str()),
        (
            "DescribeGroup",
            "DescribeGroup",
            "GroupId",
            "group",
            group.as_str(),
        ),
        (
            "DescribeGroupMembership",
            "DescribeGroupMembership",
            "MembershipId",
            "membership",
            UNKNOWN_ID,
        ),
    ];

    for (case, operation, member, segment, id) in members {
        let path = lower_camel_member(member);
        // A partition the model's wildcard admits and the grammar does not: refused, with
        // the expression that refused it.
        let outside = in_wildcard_partition(segment, id);
        let case_outside = format!("{case}: a partition only the model's wildcard admits");
        let message = refusal_message(
            &router,
            operation,
            json!({ "IdentityStoreId": STORE, member: outside.clone() }),
            400,
            "ValidationException",
            &case_outside,
        )
        .await;
        let expected = one_error(&clause(
            &outside,
            &path,
            &pattern_requirement(RESOURCE_ID_PATTERN),
        ));
        assert_eq!(
            message, expected,
            "case {case_outside:?}: expected message {expected:?}, got {message:?}"
        );

        // The same value past the length maximum states both clauses, the pattern first.
        let over = format!("arn:aws{}:identitystore:::{segment}/{UNKNOWN_ID}", "x".repeat(37));
        let case_over = format!("{case}: past the maximum and outside the pattern");
        let message = refusal_message(
            &router,
            operation,
            json!({ "IdentityStoreId": STORE, member: over.clone() }),
            400,
            "ValidationException",
            &case_over,
        )
        .await;
        let expected = errors(&[
            clause(&over, &path, &pattern_requirement(RESOURCE_ID_PATTERN)),
            clause(&over, &path, &max_length_requirement(100)),
        ]);
        assert_eq!(
            message, expected,
            "case {case_over:?}: expected message {expected:?}, got {message:?}"
        );

        // And the ARN in a partition the grammar admits is a value this API resolves: the
        // refusals above come from the EXPRESSION and not from refusing an ARN.
        let case_inside = format!("{case}: a partition the grammar admits");
        let (status, code, body) = call(
            &router,
            operation,
            json!({
                "IdentityStoreId": STORE,
                member: format!("arn:aws-us-gov:identitystore:::{segment}/{id}"),
            }),
        )
        .await;
        assert!(
            status == 200 || code.ends_with("ResourceNotFoundException"),
            "case {case_inside:?}: expected the id to be resolved rather than refused, \
             got {status} {code} with {body}"
        );
    }
}

/// A filter's value is held to the two classes this API checks a SEARCHED value with, and
/// each refusal states the class whose stage refused it, at the path that stage names the
/// member by.
///
/// Rows span the character that puts the value outside a class — a control character and a
/// space character the class omits, outside both; a format character, which only the model's
/// own class excludes — and the space character both admit, which is searched for rather
/// than refused, and both listings, because the rule belongs to the filter and not to one
/// operation.
#[tokio::test]
async fn a_filter_value_is_refused_by_the_class_it_is_outside_of() {
    let router = emulator();

    for operation in ["ListUsers", "ListGroups"] {
        let path = if operation == "ListUsers" {
            "userName"
        } else {
            "displayName"
        };

        // (case, the value, the class whose stage refuses it, the member path that stage
        // names)
        for (case, value, expression, member) in [
            (
                "a control character",
                "a\u{b}b",
                SENSITIVE_TEXT_PATTERN,
                BOUNDARY_FILTER_PATH,
            ),
            (
                "an em space",
                "ada\u{2003}lovelace",
                SENSITIVE_TEXT_PATTERN,
                BOUNDARY_FILTER_PATH,
            ),
            (
                "a zero-width space",
                "ada\u{200b}",
                MODEL_TEXT_PATTERN,
                SEARCH_FILTER_PATH,
            ),
            (
                "a zero-width joiner",
                "a\u{200d}b",
                MODEL_TEXT_PATTERN,
                SEARCH_FILTER_PATH,
            ),
        ] {
            let case = format!("{operation}: {case}");
            let message = refusal_message(
                &router,
                operation,
                json!({
                    "IdentityStoreId": STORE,
                    "Filters": [{ "AttributePath": path, "AttributeValue": value }],
                }),
                400,
                "ValidationException",
                &case,
            )
            .await;
            let expected = one_error(&redacted_clause(member, &pattern_requirement(expression)));
            assert_eq!(
                message, expected,
                "case {case:?}: expected message {expected:?}, got {message:?}"
            );
        }

        // A value both classes admit is searched for: the refusals above come from the
        // VALUE, not from refusing a filter.
        let case = format!("{operation}: a value both classes admit");
        ok(
            &router,
            operation,
            json!({
                "IdentityStoreId": STORE,
                "Filters": [{ "AttributePath": path, "AttributeValue": "ada lovelace" }],
            }),
            &case,
        )
        .await;

        // How many filters a request carries is the caller's, so the clauses one refusal
        // states are held to the ceiling the framework's own walk collects under: a request
        // carrying far more than that is answered with at most that many.
        let case = format!("{operation}: more filters than one refusal states clauses");
        let filters: Vec<Value> = (0..5 * MAX_VIOLATIONS)
            .map(|_| json!({ "AttributePath": path, "AttributeValue": "ada\u{200b}" }))
            .collect();
        let message = refusal_message(
            &router,
            operation,
            json!({ "IdentityStoreId": STORE, "Filters": filters }),
            400,
            "ValidationException",
            &case,
        )
        .await;
        let clauses = message.matches(CONSTRAINT_SEPARATOR).count();
        assert!(
            clauses > 0 && clauses <= MAX_VIOLATIONS,
            "case {case:?}: expected at most {MAX_VIOLATIONS} clauses, got {clauses}"
        );
    }
}

/// The most clauses one refusal of this service states, which is the ceiling the
/// framework's own walk collects violations under
/// (`service_common::validation::MAX_VIOLATIONS`).
const MAX_VIOLATIONS: usize = 100;

/// The member path the request BOUNDARY names the first filter's value by: the path the
/// validating walk spells for a member of a list element, the step from the list into the
/// element included.
const BOUNDARY_FILTER_PATH: &str = "filters.1.member.attributeValue";

/// The member path the SEARCH stage names that same member by: the path the request forms —
/// the list member, the element's 1-based position and the member's own name — with no step
/// into the element in it.
const SEARCH_FILTER_PATH: &str = "filters.1.attributeValue";

#[test]
fn the_applied_id_members_are_the_models_own_resource_ids() {
    // The expression this API applies to the id it resolves a resource by is applied to
    // the members the renderer's table names, which it restates from the model. This
    // derives the same set from the model — every member whose target is `ResourceId` —
    // so a member a refreshed model adds is not left holding the model's looser trait.
    // The two the table leaves out are the ones another layer holds to the same
    // expression: the list member, whose elements the walk reports at the list member
    // with its whole element constraint set, and the union's member, which the walk
    // visits no value of (`crate::state::member_id_message`).
    let model: Value = serde_json::from_str(MODEL).expect("the service's model parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model carries a shape map");
    let resource_id = shapes
        .keys()
        .find(|id| short_name(id) == "ResourceId")
        .expect("the model declares ResourceId")
        .clone();

    let mut from_model: BTreeSet<String> = BTreeSet::new();
    for shape in shapes.values() {
        // An exception's members are what a RESPONSE carries, and no request names a
        // resource by one: `ResourceNotFoundException$ResourceId` reports the resource a
        // call could not find.
        if shape["traits"].get("smithy.api#error").is_some() {
            continue;
        }
        let Some(members) = shape["members"].as_object() else {
            continue;
        };
        for (name, member) in members {
            if member["target"].as_str() == Some(resource_id.as_str()) {
                from_model.insert(lower_camel_member(name));
            }
        }
    }
    // The list of ids: its ELEMENT targets `ResourceId`, which is the member the walk
    // reports at.
    from_model.insert("groupIds".to_string());

    let mut restated: BTreeSet<String> = identitystore::state::APPLIED_ID_MEMBERS
        .iter()
        .map(|member| (*member).to_string())
        .collect();
    restated.insert("groupIds".to_string());
    restated.insert("userId".to_string());
    assert_eq!(
        restated, from_model,
        "expected the applied-expression members to be the model's own ResourceId \
         members: missing {:?}, extra {:?}",
        from_model.difference(&restated).collect::<Vec<_>>(),
        restated.difference(&from_model).collect::<Vec<_>>()
    );
}

// ---------------------------------------------------------------------------------------
// The SURFACE this service's model declares, read the same way the checks above read it:
// every expectation derived from the model file the crate is built from, then driven over
// the front door this crate's harness opens. A model refresh that adds an operation or a
// member, or moves a bound, fails here instead of leaving the emulator serving the previous
// model's surface. These three rules address this service alone, so they are read in its own
// crate; the one half of the same reading that needs IAM Identity Center to have answered
// which stores the account holds — the identity store itself reported as the missing
// resource — is read over the assembled router in
// `core/router/tests/all/identitystore_model_surface.rs`.
// ---------------------------------------------------------------------------------------

/// The marker line a handler carries while it is an unimplemented scaffold: the
/// machine-readable record of which operations are still stubs, which is why a case can read
/// it to know whether an operation's own answer is the scaffold's 501.
const SCAFFOLD_MARKER: &str = "//! SCAFFOLDED, NOT IMPLEMENTED:";

/// The attribute extension a full profile carries: `Extensions`'s key shape admits
/// `^aws:identitystore:[a-z]{1,20}$`, and its own documentation says
/// `aws:identitystore:enterprise` is the only supported extension name
/// (`smithy_query(query="shape",shape="CreateUserRequest",member="Extensions")`).
const EXTENSION_NAME: &str = "aws:identitystore:enterprise";

/// The model, parsed.
fn model() -> Value {
    serde_json::from_str(MODEL).expect("the identity store's model parses")
}

/// A shape's short name: what follows the `#` of its absolute id.
fn short_name(shape_id: &str) -> &str {
    shape_id.rsplit('#').next().unwrap_or(shape_id)
}

/// The shape the model declares under the short name `name`.
fn shape<'a>(model: &'a Value, name: &str) -> &'a Value {
    model["shapes"]
        .as_object()
        .expect("the model carries a shape map")
        .iter()
        .find(|(id, _)| short_name(id) == name)
        .map(|(_, shape)| shape)
        .unwrap_or_else(|| panic!("expected the model to declare the shape {name:?}"))
}

/// Every operation shape the model declares, by short name, sorted.
fn modeled_operations(model: &Value) -> Vec<String> {
    let mut operations: Vec<String> = model["shapes"]
        .as_object()
        .expect("the model carries a shape map")
        .iter()
        .filter(|(_, shape)| shape["type"] == "operation")
        .map(|(id, _)| short_name(id).to_string())
        .collect();
    operations.sort();
    operations
}

/// The input members `operation` marks `@required`, as the model names them.
fn required_input_members(model: &Value, operation: &str) -> Vec<String> {
    let input = shape(model, operation)["input"]["target"]
        .as_str()
        .map(|target| short_name(target).to_string())
        .unwrap_or_else(|| panic!("expected {operation} to declare an input shape"));
    let mut members: Vec<String> = shape(model, &input)["members"]
        .as_object()
        .map(|members| {
            members
                .iter()
                .filter(|(_, member)| member["traits"].get("smithy.api#required").is_some())
                .map(|(name, _)| name.clone())
                .collect()
        })
        .unwrap_or_default();
    members.sort();
    members
}

/// The members an operation's input shape declares, as the model names them.
fn input_members(model: &Value, operation: &str) -> BTreeSet<String> {
    let input = short_name(
        shape(model, operation)["input"]["target"]
            .as_str()
            .unwrap_or_else(|| panic!("expected {operation} to declare an input shape")),
    )
    .to_string();
    shape(model, &input)["members"]
        .as_object()
        .map(|members| members.keys().cloned().collect())
        .unwrap_or_default()
}

/// A member name as the wire and the validation paths spell it: lower camel case.
fn lower_camel_member(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// An operation name as its handler file is named: `ListGroupMemberships` ->
/// `list_group_memberships`.
fn snake_case(name: &str) -> String {
    let mut snake = String::new();
    for (index, letter) in name.chars().enumerate() {
        if letter.is_ascii_uppercase() && index > 0 {
            snake.push('_');
        }
        snake.extend(letter.to_lowercase());
    }
    snake
}

/// The source of the handler file that owns `operation`, which is also where the stub census
/// lives.
fn handler_source(operation: &str) -> String {
    let path = format!(
        "{}/src/ops/{}.rs",
        env!("CARGO_MANIFEST_DIR"),
        snake_case(operation)
    );
    std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "expected the operation {operation:?} the model declares to have a handler at \
             {path}: {error}"
        )
    })
}

/// The HTTP status the model's own `@httpError` declares for the error shape `name`.
fn modeled_http_error(model: &Value, name: &str) -> u16 {
    shape(model, name)["traits"]["smithy.api#httpError"]
        .as_u64()
        .unwrap_or_else(|| panic!("expected the model to declare an @httpError for {name:?}"))
        as u16
}

/// Every `@paginated` operation's `MaxResults` bounds as the model states them: the inclusive
/// range, and the page size its member declares by default where it declares one.
fn page_size_bounds(model: &Value) -> BTreeMap<String, (i64, i64, Option<i64>)> {
    let mut bounds = BTreeMap::new();
    for operation in modeled_operations(model) {
        let shape_of_operation = shape(model, &operation);
        if shape_of_operation["traits"]
            .get("smithy.api#paginated")
            .is_none()
        {
            continue;
        }
        let input = short_name(
            shape_of_operation["input"]["target"]
                .as_str()
                .unwrap_or_default(),
        )
        .to_string();
        let Some(member) = shape(model, &input)["members"].get("MaxResults").cloned() else {
            continue;
        };
        let target = short_name(member["target"].as_str().unwrap_or_default()).to_string();
        let range = &shape(model, &target)["traits"]["smithy.api#range"];
        let min = range["min"].as_i64().unwrap_or_else(|| {
            panic!("expected {operation}'s MaxResults to declare a range minimum")
        });
        let max = range["max"].as_i64().unwrap_or_else(|| {
            panic!("expected {operation}'s MaxResults to declare a range maximum")
        });
        bounds.insert(
            operation,
            (min, max, member["traits"]["smithy.api#default"].as_i64()),
        );
    }
    assert!(
        !bounds.is_empty(),
        "expected the model to declare a paginated operation with a MaxResults member"
    );
    bounds
}

/// Every operation the model declares is routed to a handler of this crate, and answers that
/// operation's own modelled outcome rather than the protocol's routing failure.
///
/// The table is the model's whole operation surface, one row per operation shape, and each
/// row's expectation is derived from that operation's own input: an operation with a
/// `@required` member refuses a body that carries none with the modelled
/// `ValidationException`, naming a member it is missing, and one with no required member
/// reaches its handler — answering the scaffold's 501 while its file still carries the stub
/// marker, and 200 once it does not.
#[tokio::test]
async fn every_operation_the_model_declares_is_routed_to_a_handler_of_this_crate() {
    let model = model();
    let router = emulator();
    let operations = modeled_operations(&model);
    let validation_status = modeled_http_error(&model, "ValidationException");

    for operation in &operations {
        let source = handler_source(operation);
        assert!(
            source.contains(&format!("@op {operation}")),
            "case {operation:?}: expected the handler file to declare it with an @op header"
        );

        let required = required_input_members(&model, operation);
        let (status, code, body) = call(&router, operation, json!({})).await;

        assert!(
            status != 404 && !code.ends_with("UnknownOperationException"),
            "case {operation:?}: expected the operation the model declares to be routed, \
             got {status} {code} with {body}"
        );

        if required.is_empty() {
            let expected = if source.contains(SCAFFOLD_MARKER) { 501 } else { 200 };
            assert_eq!(
                status, expected,
                "case {operation:?}: expected the handler to answer {expected}, \
                 got {status} {code} with {body}"
            );
            continue;
        }

        assert_eq!(
            (status, code.ends_with("ValidationException")),
            (validation_status, true),
            "case {operation:?}: expected a request missing every required member to be \
             refused with {validation_status} ValidationException, got {status} {code} \
             with {body}"
        );
        // The validating walk reports the members it found missing; the clause it states
        // names one of this operation's own required members and nothing else.
        let message = message_of(&body, operation);
        assert!(
            required
                .iter()
                .any(|member| message.contains(&lower_camel_member(member))),
            "case {operation:?}: expected the refusal to name one of the missing required \
             members {required:?}, got {message:?}"
        );
    }
}

/// The page-size bounds every listing applies are the model's own, and the crate's shared
/// constants are the values the model states.
///
/// The rows span the listings and, for each, both published bounds of the modelled range and
/// one past either: a size inside the range is served, one outside it is a
/// `ValidationException` — whichever listing was asked, because the bound belongs to the
/// member and not to the operation.
#[tokio::test]
async fn the_page_size_bounds_every_listing_applies_are_the_models_own() {
    let model = model();
    let bounds = page_size_bounds(&model);
    let validation_status = modeled_http_error(&model, "ValidationException");

    let (min, max) = {
        let ranges: BTreeSet<(i64, i64)> =
            bounds.values().map(|(min, max, _)| (*min, *max)).collect();
        assert_eq!(
            ranges.len(),
            1,
            "expected every listing's MaxResults to carry one range, got {ranges:?}"
        );
        *ranges.iter().next().expect("one range")
    };
    assert_eq!(
        i64::from(identitystore::state::MAX_MAX_RESULTS),
        max,
        "expected the largest page the service answers to be the modelled maximum, got {}",
        identitystore::state::MAX_MAX_RESULTS
    );
    for (operation, (_, _, declared_default)) in &bounds {
        let Some(declared_default) = declared_default else {
            continue;
        };
        assert_eq!(
            i64::from(identitystore::state::DEFAULT_MAX_RESULTS),
            *declared_default,
            "case {operation:?}: expected the default page size to be the one its \
             MaxResults member declares, got {}",
            identitystore::state::DEFAULT_MAX_RESULTS
        );
    }

    let router = emulator();
    // One request per listing that is addressed by nothing but the store, so every row
    // reaches a handler: the bound is the member's, so the rows differ in the listing and in
    // the size, not in what else the request carries.
    let listings: [(&str, Value); 3] = [
        ("ListIdentityStores", json!({})),
        ("ListGroups", json!({ "IdentityStoreId": STORE })),
        ("ListUsers", json!({ "IdentityStoreId": STORE })),
    ];
    for (operation, request) in &listings {
        for size in [min, max] {
            let mut body = request.clone();
            body["MaxResults"] = json!(size);
            let case = format!("{operation} at MaxResults {size}");
            ok(&router, operation, body, &case).await;
        }
        for size in [min - 1, max + 1] {
            let mut body = request.clone();
            body["MaxResults"] = json!(size);
            let case = format!("{operation} at MaxResults {size}");
            refused(
                &router,
                operation,
                body,
                validation_status,
                "ValidationException",
                &case,
            )
            .await;
        }
    }
}

/// One value for every member `CreateUser` declares except the store it is addressed to, each
/// inside the constraints its own shape states
/// (`smithy_query(query="closure",operation="CreateUser")`): the strings admit letters,
/// marks, symbols, numbers, punctuation and blanks; `Emails`, `Addresses`, `PhoneNumbers` and
/// `Roles` hold exactly one element (length 1..1); `Photos` holds up to three, each with the
/// `Value` its shape requires; and `Extensions` maps an extension name to a document.
///
/// The member set is asserted against the model's own, so a refreshed model that declares one
/// more profile member fails the case rather than leaving it untested.
fn full_profile_request() -> Map<String, Value> {
    let full = json!({
        "UserName": "model-surface-full-profile",
        "Name": {
            "Formatted": "Dr. Ada G. Lovelace M.D.",
            "FamilyName": "Lovelace",
            "GivenName": "Ada",
            "MiddleName": "Gordon",
            "HonorificPrefix": "Dr.",
            "HonorificSuffix": "M.D."
        },
        "DisplayName": "Ada Lovelace",
        "NickName": "Ada",
        "ProfileUrl": "https://example.invalid/ada",
        "Emails": [{ "Value": "ada@example.invalid", "Type": "Work", "Primary": true }],
        "Addresses": [{
            "StreetAddress": "12 Analytical Engine Way",
            "Locality": "London",
            "Region": "England",
            "PostalCode": "NW1",
            "Country": "GB",
            "Formatted": "12 Analytical Engine Way, London",
            "Type": "Home",
            "Primary": true
        }],
        "PhoneNumbers": [{ "Value": "+1 (800) 123-4567", "Type": "Mobile", "Primary": true }],
        "UserType": "Employee",
        "Title": "Analyst",
        "PreferredLanguage": "en-us",
        "Locale": "en-GB",
        "Timezone": "Europe/London",
        "Photos": [
            { "Value": "https://example.invalid/ada.png", "Type": "photo", "Display": "Ada", "Primary": true },
            { "Value": "https://example.invalid/ada-2.png" }
        ],
        "Website": "https://example.invalid/blog",
        "Birthdate": "1815-12-10",
        "Roles": [{ "Value": "Researcher", "Type": "Work", "Primary": true }]
    });
    let mut members = full.as_object().cloned().expect("an object");
    let mut extensions = Map::new();
    extensions.insert(
        EXTENSION_NAME.to_string(),
        json!({ "Department": "Research", "Headcount": 12 }),
    );
    members.insert("Extensions".to_string(), Value::Object(extensions));
    members
}

/// Every member the model declares on a user profile is stored by `CreateUser` and reported
/// by `DescribeUser`.
///
/// The request fills the model's whole `CreateUserRequest` member set — asserted equal to it,
/// so the case covers the refreshed model rather than the members it was written against —
/// and every value sent must come back from the read, beside every member
/// `DescribeUserResponse` marks `@required`. So a member a model refresh adds is served end
/// to end, not dropped on the way into or out of the store.
#[tokio::test]
async fn every_user_profile_member_the_model_declares_round_trips() {
    let model = model();
    let case = "a full user profile";

    let mut declared = input_members(&model, "CreateUser");
    assert!(
        declared.remove("IdentityStoreId"),
        "expected CreateUser to be addressed by an IdentityStoreId, got {declared:?}"
    );
    let sent = full_profile_request();
    let filled: BTreeSet<String> = sent.keys().cloned().collect();
    assert_eq!(
        filled, declared,
        "case {case:?}: expected the request to fill every profile member the model \
         declares: missing {:?}, extra {:?}",
        declared.difference(&filled).collect::<Vec<_>>(),
        filled.difference(&declared).collect::<Vec<_>>()
    );

    let router = emulator();
    let mut request = Map::new();
    request.insert("IdentityStoreId".to_string(), json!(STORE));
    for (member, value) in &sent {
        request.insert(member.clone(), value.clone());
    }
    let created = ok(&router, "CreateUser", Value::Object(request), case).await;
    let user_id = string(&created, "UserId", case);

    // The extensions a read reports are the ones it ASKS for, which is what that member is
    // for, so the read names the extension the create stored.
    let described = ok(
        &router,
        "DescribeUser",
        json!({
            "IdentityStoreId": STORE,
            "UserId": user_id,
            "Extensions": [EXTENSION_NAME],
        }),
        case,
    )
    .await;

    for (member, value) in &sent {
        let actual = described.get(member).unwrap_or(&Value::Null);
        assert!(
            contains(value, actual),
            "case {case:?}: expected {member} to come back as {value}, got {actual}"
        );
    }
    for member in shape(&model, "DescribeUserResponse")["members"]
        .as_object()
        .expect("the response shape carries members")
        .iter()
        .filter(|(_, member)| member["traits"].get("smithy.api#required").is_some())
        .map(|(name, _)| name.clone())
    {
        assert!(
            described.get(&member).is_some_and(|value| !value.is_null()),
            "case {case:?}: expected the read to report the required member {member:?}, \
             got {described}"
        );
    }
}

/// A `@pattern` WITHOUT the anchors the model writes around it: Smithy pattern semantics
/// are a find, so `^` and `$` are not part of the expression a check applies.
fn unanchored(pattern: &str) -> String {
    let body = pattern.strip_prefix('^').unwrap_or(pattern);
    body.strip_suffix('$').unwrap_or(body).to_string()
}

/// The expression the shape `name` declares, as a clause about a member of that shape
/// reports it: the model's own `@pattern`, unanchored, with the one substitution this API
/// makes — an ARN pattern's partition WILDCARD stated as the partition grammar this API
/// applies to the ids it resolves a resource by, which
/// [`an_id_outside_the_applied_partition_grammar_is_refused_with_that_expression`] pins on
/// its own.
fn modeled_pattern(model: &Value, name: &str) -> String {
    let declared = shape(model, name)["traits"]["smithy.api#pattern"]
        .as_str()
        .unwrap_or_else(|| panic!("expected the shape {name:?} to declare a @pattern"));
    unanchored(declared).replace("aws[a-z-]*", "aws(-[a-z]{1,5}){0,3}")
}

/// The shape the model declares under the short name `name`, or `None` for a name it does
/// not declare — a primitive of the prelude, say, which a member may target.
fn declared_shape<'a>(model: &'a Value, name: &str) -> Option<&'a Value> {
    model["shapes"]
        .as_object()
        .expect("the model carries a shape map")
        .iter()
        .find(|(id, _)| short_name(id) == name)
        .map(|(_, shape)| shape)
}

/// Rule 1: the expression a clause reports is the one the stage that REFUSED the value
/// applied, and the member its text is stated in is that stage's too — the request boundary
/// holds a text member to the class this API names, the modelled one widened by the Unicode
/// format category, and states its text in the framework's own message member, while a
/// filter's value, which is matched against records rather than stored, is refused by this
/// service's SEARCH stage against the narrower class the member's own shape declares and
/// stated in the member the model declares.
///
/// Each row's expected expression is derived from the MODEL rather than written out, so the
/// case asserts the rule and not a transcription of it. Rows span the stage that refuses,
/// the shape (`SensitiveStringType`, `GroupDisplayName`, `ExternalIdIssuer`), the member's
/// position (a top-level member, a sub-attribute of a structure member, a member of a
/// structure inside a list, a member inside a union inside a structure), the operation, and
/// the class of character that put the value outside the expression (a control character, a
/// space character the class omits, a format character — which only a filter's value is held
/// to a class excluding, the text this API STORES being admitted to carry one, as
/// `update_user_attributes` and `list_groups` assert).
#[tokio::test]
async fn a_refused_modelled_member_reports_the_expression_that_refused_it() {
    let router = emulator();
    let model = model();
    // U+0007 BELL is a control character no class of this model admits; U+2000 EN QUAD is a
    // space character, but not one of the three the text class lists; U+200D ZERO WIDTH
    // JOINER is a FORMAT character, which only the class a filter's value is SEARCHED under
    // excludes.
    let bell = format!("bell{}value", '\u{7}');
    let en_quad = format!("en{}quad", '\u{2000}');
    let joiner = format!("ada{}lovelace", '\u{200d}');

    // (case, operation, request, the refused member's path, the shape it targets, the stage)
    let rows: Vec<(&str, &str, Value, &str, &str, Layer)> = vec![
        (
            "a display name holding a control character",
            "CreateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserName": "pattern-display-name",
                "DisplayName": bell.clone(),
            }),
            "displayName",
            "SensitiveStringType",
            Layer::Framework,
        ),
        (
            "a timezone holding a space the class omits",
            "CreateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserName": "pattern-timezone",
                "Timezone": en_quad.clone(),
            }),
            "timezone",
            "SensitiveStringType",
            Layer::Framework,
        ),
        (
            "a sub-attribute of the user's name",
            "CreateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserName": "pattern-formatted",
                "Name": { "Formatted": bell.clone() },
            }),
            "name.formatted",
            "SensitiveStringType",
            Layer::Framework,
        ),
        (
            "a member of a structure inside a list",
            "CreateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserName": "pattern-email-value",
                "Emails": [{ "Value": bell.clone(), "Type": "work" }],
            }),
            "emails.1.member.value",
            "SensitiveStringType",
            Layer::Framework,
        ),
        (
            "another list's element member",
            "CreateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserName": "pattern-postal-code",
                "Addresses": [{ "PostalCode": en_quad.clone() }],
            }),
            "addresses.1.member.postalCode",
            "SensitiveStringType",
            Layer::Framework,
        ),
        (
            "a group's display name, which targets the other text shape",
            "CreateGroup",
            json!({ "IdentityStoreId": STORE, "DisplayName": bell.clone() }),
            "displayName",
            "GroupDisplayName",
            Layer::Framework,
        ),
        (
            "an external id's issuer, inside a union inside a structure",
            "GetUserId",
            json!({
                "IdentityStoreId": STORE,
                "AlternateIdentifier": {
                    "ExternalId": { "Issuer": bell.clone(), "Id": "external-id" },
                },
            }),
            "alternateIdentifier.externalId.issuer",
            "ExternalIdIssuer",
            Layer::Framework,
        ),
        (
            "a filter's value, outside the class the boundary admits",
            "ListUsers",
            json!({
                "IdentityStoreId": STORE,
                "Filters": [{ "AttributePath": "userName", "AttributeValue": bell.clone() }],
            }),
            BOUNDARY_FILTER_PATH,
            "SensitiveStringType",
            Layer::Framework,
        ),
        (
            "a filter's value holding a format character, which the search stage refuses",
            "ListGroups",
            json!({
                "IdentityStoreId": STORE,
                "Filters": [{ "AttributePath": "displayName", "AttributeValue": joiner }],
            }),
            SEARCH_FILTER_PATH,
            "SensitiveStringType",
            Layer::Service,
        ),
    ];

    for (case, operation, request, path, target, layer) in rows {
        let (status, code, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {operation} to answer 400 ValidationException, \
             got {status} {code} with {body}"
        );
        assert!(
            code.ends_with("ValidationException"),
            "case {case:?}: expected a ValidationException, got {code:?} with {body}"
        );
        let expected = one_error(&redacted_clause(
            path,
            &pattern_requirement(&layer.expression(&model, target)),
        ));
        let stated = body
            .get(layer.message_member())
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the text in the {:?} member, got {body}",
                    layer.message_member()
                )
            });
        assert_eq!(
            stated, expected,
            "case {case:?}: expected message {expected:?}, got {stated:?}"
        );
    }
}

/// Which stage of this service refused a value, which decides both the expression its clause
/// states and the member of the exception body the text is stated in.
#[derive(Debug, Clone, Copy)]
enum Layer {
    /// The request BOUNDARY: the class it holds a text member to is the one this API names,
    /// the modelled class widened by the Unicode format category, and it states its text in
    /// the framework's own message member.
    Framework,
    /// The SEARCH stage a listing applies to a filter's value after the boundary admitted
    /// it: it holds that value to the class the member's own shape declares and states its
    /// text in the member the model declares.
    Service,
}

impl Layer {
    /// The member of the exception body this stage states a refusal's text in.
    fn message_member(self) -> &'static str {
        match self {
            Self::Framework => "message",
            Self::Service => "Message",
        }
    }

    /// The expression a clause from this stage states for a member targeting `shape`.
    fn expression(self, model: &Value, shape: &str) -> String {
        let modeled = modeled_pattern(model, shape);
        match self {
            Self::Framework => modeled.replace(MODEL_TEXT_PATTERN, SENSITIVE_TEXT_PATTERN),
            Self::Service => modeled,
        }
    }
}

/// Rule 6: a clause that quotes a list of structures states EVERY member of the service's
/// own structure, an unset one as `null` and a `@sensitive` one as withheld — so a member
/// the service carries and the model snapshot omits is stated too.
///
/// Rows span which members each entry carries: all of them, only the one the service
/// renders first, none at all, and the boolean the model defaults.
#[tokio::test]
async fn a_quoted_structure_states_every_member_the_service_renders() {
    let router = emulator();

    // (case, the two emails the request sends, the rendering the clause quotes)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "two entries carrying every modelled member",
            json!([
                { "Value": "ada@example.invalid", "Type": "work", "Primary": true },
                { "Value": "ada@example.test", "Type": "home", "Primary": false },
            ]),
            "[Email(value=*** REDACTED ***, type=*** REDACTED ***, primary=true, \
             verificationStatus=null), Email(value=*** REDACTED ***, type=*** REDACTED ***, \
             primary=false, verificationStatus=null)]",
        ),
        (
            "an entry carrying only its value",
            json!([{ "Value": "ada@example.invalid" }, { "Value": "ada@example.test" }]),
            "[Email(value=*** REDACTED ***, type=null, primary=false, \
             verificationStatus=null), Email(value=*** REDACTED ***, type=null, \
             primary=false, verificationStatus=null)]",
        ),
        (
            "entries carrying nothing at all",
            json!([{}, {}]),
            "[Email(value=null, type=null, primary=false, verificationStatus=null), \
             Email(value=null, type=null, primary=false, verificationStatus=null)]",
        ),
        (
            "an entry carrying the member the snapshot does not declare",
            json!([
                { "Value": "ada@example.invalid", "VerificationStatus": "VERIFIED" },
                { "Value": "ada@example.test", "Primary": true },
            ]),
            "[Email(value=*** REDACTED ***, type=null, primary=false, \
             verificationStatus=VERIFIED), Email(value=*** REDACTED ***, type=null, \
             primary=true, verificationStatus=null)]",
        ),
    ];

    for (case, emails, rendered) in rows {
        // `Emails` is `length 1..1`, so two entries are one too many: the clause quotes the
        // list the caller sent, which is what carries the rendering under test.
        let message = refusal_message(
            &router,
            "CreateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserName": row_user_name(case),
                "Emails": emails,
            }),
            400,
            "ValidationException",
            case,
        )
        .await;
        let expected = one_error(&clause(rendered, "emails", &max_length_requirement(1)));
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
    }
}

/// Rule 5: a member that failed several of its own constraints states its `@length` bound
/// before a `@pattern` that is a character CLASS, and after a `@pattern` that is a
/// structural grammar.
///
/// Rows span the shape (the two text classes, an external identifier, a resource id, an
/// attribute path), the bound that was broken (the minimum, the maximum), the member's
/// position and the operation.
#[tokio::test]
async fn a_member_states_its_length_before_a_character_class_and_after_a_grammar() {
    let router = emulator();
    let model = model();
    // A user name past its maximum that its class refuses too: the space is outside the
    // class, and the value is one character over.
    let over_long_user_name = format!("{} ", "x".repeat(USER_NAME_MAX_LEN));
    // An id past the `ResourceId` maximum whose ARN partition is outside the applied
    // partition grammar as well.
    let over_long_id = format!(
        "arn:aws{}:identitystore:::user/a1b2c3d4-5678-90ab-cdef-aaaa11112222",
        "x".repeat(37)
    );

    // (case, operation, request, member path, the requirements in the order they are stated)
    let rows: Vec<(&str, &str, Value, &str, Vec<String>)> = vec![
        (
            "an empty external identifier: the class comes after the minimum",
            "GetGroupId",
            json!({
                "IdentityStoreId": STORE,
                "AlternateIdentifier": { "ExternalId": { "Issuer": "idp", "Id": "" } },
            }),
            "alternateIdentifier.externalId.id",
            vec![
                min_length_requirement(TEXT_MIN_LEN),
                pattern_requirement(&modeled_pattern(&model, "ExternalIdIdentifier")),
            ],
        ),
        (
            "a user name past its maximum that its class refuses too: the class comes
             after the bound",
            "CreateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserName": over_long_user_name.clone(),
            }),
            "userName",
            vec![
                max_length_requirement(USER_NAME_MAX_LEN),
                pattern_requirement(USER_NAME_PATTERN),
            ],
        ),
        (
            "an empty user name, whose class admits no whitespace",
            "CreateUser",
            json!({ "IdentityStoreId": STORE, "UserName": "" }),
            "userName",
            vec![
                min_length_requirement(TEXT_MIN_LEN),
                pattern_requirement(USER_NAME_PATTERN),
            ],
        ),
        (
            "an empty member of the attribute text class",
            "CreateUser",
            json!({ "IdentityStoreId": STORE, "UserName": "order-nick-name", "NickName": "" }),
            "nickName",
            vec![
                min_length_requirement(TEXT_MIN_LEN),
                pattern_requirement(SENSITIVE_TEXT_PATTERN),
            ],
        ),
        (
            "a resource id outside its grammar: the grammar comes first",
            "DeleteUser",
            json!({ "IdentityStoreId": STORE, "UserId": over_long_id.clone() }),
            "userId",
            vec![
                pattern_requirement(RESOURCE_ID_PATTERN),
                max_length_requirement(100),
            ],
        ),
        (
            "an empty resource id, on another operation",
            "DescribeGroup",
            json!({ "IdentityStoreId": STORE, "GroupId": "" }),
            "groupId",
            vec![
                pattern_requirement(RESOURCE_ID_PATTERN),
                min_length_requirement(TEXT_MIN_LEN),
            ],
        ),
        (
            "an empty attribute path, whose expression is a grammar too",
            "UpdateUser",
            json!({
                "IdentityStoreId": STORE,
                "UserId": UNKNOWN_ID,
                "Operations": [{ "AttributePath": "", "AttributeValue": "x" }],
            }),
            "operations.1.member.attributePath",
            vec![
                pattern_requirement(ATTRIBUTE_PATH_PATTERN),
                min_length_requirement(TEXT_MIN_LEN),
            ],
        ),
    ];

    for (case, operation, request, path, requirements) in rows {
        let message =
            refusal_message(&router, operation, request, 400, "ValidationException", case).await;
        let clauses: Vec<String> = requirements
            .iter()
            .map(|requirement| {
                if message.contains(&format!("Value at '{path}'")) {
                    redacted_clause(path, requirement)
                } else {
                    clause(&value_of(&message, path), path, requirement)
                }
            })
            .collect();
        let expected = errors(&clauses);
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
    }

    // The bound itself: a value AT the maximum its shape declares is one the member holds,
    // so the request is resolved — and answered as the resource class it names none of —
    // rather than refused. The clauses above come from the VALUE being outside the bound,
    // not from the member being read at all.
    let case = "an external identifier at the modelled maximum";
    refused(
        &router,
        "GetGroupId",
        json!({
            "IdentityStoreId": STORE,
            "AlternateIdentifier": {
                "ExternalId": { "Issuer": "idp", "Id": "x".repeat(EXTERNAL_ID_MAX_LEN) },
            },
        }),
        NOT_FOUND,
        "ResourceNotFoundException",
        case,
    )
    .await;
}

/// The modelled `ExternalIdIdentifier` / `ExternalIdIssuer` length maximum: 1..256
/// (`smithy_query(query="shape",shape="ExternalIdIdentifier,ExternalIdIssuer")`).
const EXTERNAL_ID_MAX_LEN: usize = 256;

/// The composite requirement the elements of the list shape `list` must satisfy, as the
/// model declares them: its element shape's bounds and expression, in the order a service
/// states them.
fn model_element_requirement(model: &Value, list: &str) -> String {
    let element = short_name(
        shape(model, list)["member"]["target"]
            .as_str()
            .unwrap_or_else(|| panic!("expected the list {list:?} to declare an element")),
    )
    .to_string();
    let traits = &shape(model, &element)["traits"];
    let length = &traits["smithy.api#length"];
    element_requirement(
        length["max"].as_u64().unwrap_or_default() as usize,
        length["min"].as_u64().unwrap_or_default() as usize,
        &modeled_pattern(model, &element),
    )
}

/// Rule 3: violations on the scalar ELEMENTS of a list member are ONE error at that
/// member's own path — the whole constraint set its element shape declares, over the list
/// as the caller sent it — however deeply inside the request that member sits.
///
/// Rows span the member (the two IP-range lists of a network configuration, the VPC list
/// beside them), how the entry breaks the set (past the maximum length, below the minimum,
/// outside the expression alone), how many entries fail, and where the failing entry sits
/// in the list.
#[tokio::test]
async fn element_violations_of_a_nested_list_are_one_error_at_the_list_member() {
    let router = emulator();
    let model = model();
    let cidr_requirement = model_element_requirement(&model, "IpCidrList");
    let vpc_requirement = model_element_requirement(&model, "VpcArnList");

    // (case, the configuration member, the entries sent, the requirement they must satisfy)
    let rows: Vec<(&str, &str, Vec<&str>, &String)> = vec![
        (
            "an address past the element maximum",
            "ApiAllowSourceIps",
            vec!["2001:0db8:0000:0000:0000:0000:0000:00001/128"],
            &cidr_requirement,
        ),
        (
            "an address below the element minimum",
            "ApiAllowSourceIps",
            vec!["1"],
            &cidr_requirement,
        ),
        (
            "an entry inside both bounds and outside the expression",
            "ApiAllowSourceIps",
            vec!["not-a-cidr"],
            &cidr_requirement,
        ),
        (
            "a failing entry after a valid one",
            "ApiAllowSourceIps",
            vec!["10.0.0.0/8", "not-a-cidr"],
            &cidr_requirement,
        ),
        (
            "two failing entries",
            "ApiAllowSourceIps",
            vec!["not-a-cidr", "also-not-a-cidr"],
            &cidr_requirement,
        ),
        (
            "the same list on the SCIM side of the configuration",
            "ScimAllowSourceIps",
            vec!["not-a-cidr"],
            &cidr_requirement,
        ),
        (
            "the VPC list beside them, whose elements carry other bounds",
            "ApiRestrictSourceVpcs",
            vec!["not-a-valid-vpc"],
            &vpc_requirement,
        ),
    ];

    for (case, member, entries, requirement) in rows {
        let message = refusal_message(
            &router,
            "UpdateIdentityStore",
            json!({
                "IdentityStoreId": STORE,
                "NetworkConfiguration": {
                    "VpceAccessRequired": false,
                    member: entries.clone(),
                },
            }),
            400,
            "ValidationException",
            case,
        )
        .await;
        let expected = one_error(&clause(
            &format!("[{}]", entries.join(", ")),
            &format!("networkConfiguration.{}", lower_camel_member(member)),
            requirement,
        ));
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
        // Nothing was configured: the store is still under the unrestricted configuration.
        let described = ok(
            &router,
            "DescribeIdentityStore",
            json!({ "IdentityStoreId": STORE }),
            case,
        )
        .await;
        assert_eq!(
            described["NetworkConfiguration"],
            json!({ "VpceAccessRequired": false }),
            "case {case:?}: expected the refused configuration to change nothing, got {described}"
        );
    }

    // Entries every element constraint admits are configured: the refusals above come from
    // the VALUES and not from refusing the member.
    let case = "address ranges the element constraints admit";
    ok(
        &router,
        "UpdateIdentityStore",
        json!({
            "IdentityStoreId": STORE,
            "NetworkConfiguration": {
                "VpceAccessRequired": false,
                "ApiAllowSourceIps": ["10.0.0.0/8", "2001:db8::/32"],
                "ScimAllowSourceIps": ["192.168.0.0/16"],
            },
        }),
        case,
    )
    .await;
    let described = ok(
        &router,
        "DescribeIdentityStore",
        json!({ "IdentityStoreId": STORE }),
        case,
    )
    .await;
    assert_eq!(
        described["NetworkConfiguration"]["ApiAllowSourceIps"],
        json!(["10.0.0.0/8", "2001:db8::/32"]),
        "case {case:?}: expected the configured ranges to be reported, got {described}"
    );
}

/// Every list member of a request whose ELEMENTS the model constrains, with the list shape
/// it targets: the members rule 3 has to compose a constraint set for.
///
/// Walked from the operation inputs through the structures and unions they carry, so a
/// member nested inside a structure is found the way the renderer has to find it.
fn constrained_list_members(model: &Value) -> BTreeMap<String, String> {
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut pending: Vec<String> = modeled_operations(model)
        .iter()
        .filter_map(|operation| shape(model, operation)["input"]["target"].as_str())
        .map(|target| short_name(target).to_string())
        .collect();
    while let Some(name) = pending.pop() {
        if !visited.insert(name.clone()) {
            continue;
        }
        let Some(members) = declared_shape(model, &name).and_then(|shape| shape["members"].as_object())
        else {
            continue;
        };
        for (member_name, member) in members {
            let Some(target) = member["target"].as_str().map(short_name) else {
                continue;
            };
            let Some(target_shape) = declared_shape(model, target) else {
                continue;
            };
            match target_shape["type"].as_str().unwrap_or_default() {
                "structure" | "union" => pending.push(target.to_string()),
                "list" => {
                    let Some(element) = target_shape["member"]["target"].as_str().map(short_name)
                    else {
                        continue;
                    };
                    let Some(element_shape) = declared_shape(model, element) else {
                        continue;
                    };
                    let traits = &element_shape["traits"];
                    if traits.get("smithy.api#length").is_some()
                        || traits.get("smithy.api#pattern").is_some()
                    {
                        found.insert(lower_camel_member(member_name), target.to_string());
                    } else {
                        pending.push(element.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    found
}

#[test]
fn the_error_shapes_the_message_member_rule_names_are_the_models_own() {
    // A refusal this service's own checks raise states its text in the member the model
    // declares, which `service-common` renames on an error body whose `__type` names one of
    // this model's error shapes. That shape set is restated in the crate, so a shape the
    // model gains and the restatement does not would keep reporting its text in the
    // framework's member. This derives the same set from the model itself.
    let model = model();
    let from_model: BTreeSet<String> = model["shapes"]
        .as_object()
        .expect("the model carries a shape map")
        .iter()
        .filter(|(_, shape)| shape["traits"].get("smithy.api#error").is_some())
        .map(|(id, _)| short_name(id).to_string())
        .collect();
    let restated: BTreeSet<String> = identitystore::service::stated_message::MODELLED_ERROR_SHAPES
        .iter()
        .map(|shape| (*shape).to_string())
        .collect();
    assert_eq!(
        restated, from_model,
        "expected the restated error shapes to be the model's own: missing {:?}, extra {:?}",
        from_model.difference(&restated).collect::<Vec<_>>(),
        restated.difference(&from_model).collect::<Vec<_>>()
    );
}

#[test]
fn every_constrained_list_member_the_model_declares_composes_its_element_set() {
    // Rule 3 reads the element constraint set off the schemas the renderer enumerates, and
    // a list member reachable through a structure is reachable only through that
    // structure's own schema. A member missing from that enumeration loses the rule
    // silently, so the model's own list members pin it.
    let model = model();
    let members = constrained_list_members(&model);
    assert!(
        members.len() >= 2,
        "expected the model to declare list members with constrained elements, got {members:?}"
    );
    for (member, list) in &members {
        let clauses = identitystore::service::validation::element_constraint_clauses(member)
            .unwrap_or_else(|| {
                panic!(
                    "case {member:?}: expected the renderer to compose the element set of \
                     {list}, it composed none"
                )
            });
        let composed = format!("Member must satisfy constraint: [{}]", clauses.join(", "));
        let expected = model_element_requirement(&model, list);
        assert_eq!(
            composed, expected,
            "case {member:?}: expected the element set {expected:?}, got {composed:?}"
        );
    }
}

/// The four operations that take the `Revision` precondition, with the resource class each
/// of them names in a refusal.
///
/// `Revision` is declared on both updates and both deletes, of users and of groups
/// (`smithy_query(query="operation",operation="UpdateGroup,DeleteGroup,UpdateUser,DeleteUser")`),
/// so every rule about the member is driven over all four rather than over the one an
/// example happened to use.
const CONDITIONAL_OPERATIONS: [(&str, &str); 4] = [
    ("DeleteGroup", "Group"),
    ("UpdateGroup", "Group"),
    ("DeleteUser", "User"),
    ("UpdateUser", "User"),
];

/// The request `operation` is given, naming the row's resource and carrying `revision`.
///
/// An update needs an operation to apply, which is one the resource HAS, so the only
/// reason any of these calls can be refused is the precondition under test.
fn conditional_request(operation: &str, group: &str, user: &str, revision: &str) -> Value {
    match operation {
        "DeleteGroup" => json!({
            "IdentityStoreId": STORE,
            "GroupId": group,
            "Revision": revision,
        }),
        "UpdateGroup" => json!({
            "IdentityStoreId": STORE,
            "GroupId": group,
            "Revision": revision,
            "Operations": [{ "AttributePath": "description", "AttributeValue": "never applied" }],
        }),
        "DeleteUser" => json!({
            "IdentityStoreId": STORE,
            "UserId": user,
            "Revision": revision,
        }),
        "UpdateUser" => json!({
            "IdentityStoreId": STORE,
            "UserId": user,
            "Revision": revision,
            "Operations": [{ "AttributePath": "title", "AttributeValue": "never applied" }],
        }),
        other => panic!("{other} does not take the Revision precondition"),
    }
}

/// A `Revision` that denotes no revision this store could have issued is a malformed
/// REQUEST, refused with the sentence AWS states for it — not the stale-read conflict.
///
/// Rows span the value's form and size (the longest runs of digits the modelled length
/// admits, in two digits; the first number past the revision counter's range; a run one
/// digit wider than that number) and the four operations that take the member. The rule's
/// BOUND is asserted too, in both directions: the largest value that IS a revision is
/// answered as a precondition, and the current revision padded to the longest value the
/// length admits still applies — so it is what the digits DENOTE that decides, never how
/// many of them there are.
#[tokio::test]
async fn a_revision_that_denotes_no_revision_is_refused_as_a_malformed_request() {
    let router = emulator();
    let case = "revision validity";
    let group = create_group(&router, STORE, "revision-validity", case).await;
    let user = create_user(&router, STORE, "revision-validity", case).await;

    // The largest revision the store's counter can hold, and the first value past it.
    let largest_revision = u64::MAX.to_string();
    let past_the_counter = (u128::from(u64::MAX) + 1).to_string();

    let rows: Vec<(&str, String)> = vec![
        (
            "the longest run of digits the length admits",
            "1".repeat(REVISION_MAX_LEN),
        ),
        (
            "the largest run of digits the length admits",
            "9".repeat(REVISION_MAX_LEN),
        ),
        (
            "the first number past the revision counter's range",
            past_the_counter,
        ),
        (
            "a run one digit wider than that number",
            "9".repeat(largest_revision.len() + 1),
        ),
    ];

    for (row, revision) in &rows {
        for (operation, _) in CONDITIONAL_OPERATIONS {
            let case = format!("{operation}: {row}");
            let message = refusal_message(
                &router,
                operation,
                conditional_request(operation, &group, &user, revision),
                400,
                "ValidationException",
                &case,
            )
            .await;
            let expected = format!("The provided resource revision [ {revision} ] is invalid.");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // The BOUND: the largest value the counter can hold is a revision, so it is answered as
    // a precondition against the revision the resource is at.
    for (operation, noun) in CONDITIONAL_OPERATIONS {
        let case = format!("{operation}: the largest revision the counter holds");
        let message = refusal_message(
            &router,
            operation,
            conditional_request(operation, &group, &user, &largest_revision),
            CONFLICT,
            "ConflictException",
            &case,
        )
        .await;
        assert_eq!(
            message,
            format!("{noun} updated by another request"),
            "case {case:?}: expected the stale-read sentence, got {message:?}"
        );
    }

    // And the other direction: the revision each resource IS at, padded to the longest value
    // the length admits, applies — the digits denote revision 1.
    let padded = format!("{:0>width$}", 1, width = REVISION_MAX_LEN);
    for (operation, resource) in [("UpdateGroup", &group), ("UpdateUser", &user)] {
        let case = format!("{operation}: the current revision padded to the longest value");
        let applied = ok(
            &router,
            operation,
            conditional_request(operation, resource, resource, &padded),
            &case,
        )
        .await;
        assert_eq!(
            string(&applied, "Revision", &case),
            "2",
            "case {case:?}: expected the padded current revision to apply, got {applied}"
        );
    }
}

/// A `Revision` that names a revision the resource is no longer at is the stale read the
/// member documents: the fixed sentence of the resource's CLASS, with nothing of the
/// request or of the record in it.
///
/// Rows span the four operations that take the member — so both resource classes and both
/// kinds of conditional call — and the values that are not the current revision (the one
/// before it, one past it, and zero, which no created resource carries).
#[tokio::test]
async fn a_stale_revision_is_refused_with_its_resource_classs_fixed_sentence() {
    let router = emulator();
    let case = "stale revisions";
    let group = create_group(&router, STORE, "stale-revision", case).await;
    let user = create_user(&router, STORE, "stale-revision", case).await;
    // One update each, so every resource has a revision it was at and is not at now.
    for (operation, resource) in [("UpdateGroup", &group), ("UpdateUser", &user)] {
        ok(
            &router,
            operation,
            conditional_request(operation, resource, resource, "1"),
            case,
        )
        .await;
    }

    for (row, revision) in [
        ("the revision before the last update", "1"),
        ("one revision past the current", "3"),
        ("a revision no created resource carries", "0"),
    ] {
        for (operation, noun) in CONDITIONAL_OPERATIONS {
            let case = format!("{operation}: {row}");
            let (status, code, body) = call(
                &router,
                operation,
                conditional_request(operation, &group, &user, revision),
            )
            .await;
            assert_eq!(
                (status, code.ends_with("ConflictException")),
                (CONFLICT, true),
                "case {case:?}: expected the conflict class, got {status} {code:?} with {body}"
            );
            let message = message_of(&body, &case);
            assert_eq!(
                message,
                format!("{noun} updated by another request"),
                "case {case:?}: expected the class's fixed sentence, got {message:?}"
            );
            assert_eq!(
                body.get("Reason").and_then(Value::as_str),
                Some("CONCURRENT_MODIFICATION"),
                "case {case:?}: expected the modelled ConflictExceptionReason, got {body}"
            );
            // Neither the revision sent nor the one the resource is at is in the sentence:
            // the store's counter is not something a refusal discloses.
            for withheld in [revision, "2"] {
                assert!(
                    !message.contains(withheld),
                    "case {case:?}: expected no revision in the sentence, got {withheld:?} \
                     in {message:?}"
                );
            }
        }
    }
}

/// A `Filters` entry naming an attribute a listing does not search states the ONE
/// attribute that listing filters on, and nothing of the request.
///
/// Rows span both listings — so both supported attributes — and the form of the rejected
/// path (another resource's attribute, a dotted path, a three-colon path, the longest the
/// modelled `AttributePath` admits), because the sentence is the same for every one of
/// them.
#[tokio::test]
async fn a_rejected_filter_states_only_the_attribute_its_listing_searches() {
    let router = emulator();

    for (operation, supported) in [("ListGroups", "DisplayName"), ("ListUsers", "UserName")] {
        let expected =
            format!("Only filter with value '{supported}' is allowed for this operation");
        let longest_path = "p".repeat(ATTRIBUTE_PATH_MAX_LEN);
        for path in [
            "Description",
            "name.formatted",
            "urn:ietf:params",
            longest_path.as_str(),
        ] {
            let case = format!("{operation}: the path {}", &path[..path.len().min(24)]);
            let message = refusal_message(
                &router,
                operation,
                json!({
                    "IdentityStoreId": STORE,
                    "Filters": [{ "AttributePath": path, "AttributeValue": "alpha" }],
                }),
                400,
                "ValidationException",
                &case,
            )
            .await;
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// The modelled `AttributePath` length maximum: 1..255
/// (`smithy_query(query="shape",shape="Filter",member="AttributePath")`). A path of that
/// many letters satisfies the member's expression too, so it reaches the listing's own
/// check.
const ATTRIBUTE_PATH_MAX_LEN: usize = 255;

/// An `AlternateIdentifier` this store holds no resource for is a MISS — the not-found of
/// the resource class, with its `ResourceType` — however long the identifier is: the
/// maximum the model declares for an external identifier is not one this API holds a
/// lookup value to.
///
/// Rows span both resolvers (so both resource classes and both `ResourceType` values) and
/// the identifier's size: inside the modelled maximum, at it, one character past it, and
/// far past it. The BOUND in the other direction is the minimum, which IS applied: an empty
/// identifier is refused as a bad request instead.
#[tokio::test]
async fn an_alternate_identifier_is_a_miss_whatever_its_length() {
    let router = emulator();
    let model = model();
    // Resources the store DOES hold, so the miss is the identifier's and not the store's.
    let case = "alternate identifier lengths";
    create_group(&router, STORE, "alternate-identifier-lengths", case).await;
    create_user(&router, STORE, "alternate-identifier-lengths", case).await;

    for (operation, resource_type) in [("GetGroupId", "GROUP"), ("GetUserId", "USER")] {
        for (row, length) in [
            ("inside the modelled maximum", EXTERNAL_ID_MAX_LEN / 2),
            ("at the modelled maximum", EXTERNAL_ID_MAX_LEN),
            ("one character past it", EXTERNAL_ID_MAX_LEN + 1),
            ("far past it", EXTERNAL_ID_MAX_LEN * 4),
        ] {
            let case = format!("{operation}: an identifier {row}");
            let (status, code, body) = call(
                &router,
                operation,
                json!({
                    "IdentityStoreId": STORE,
                    "AlternateIdentifier": {
                        "ExternalId": { "Issuer": "idp", "Id": "x".repeat(length) },
                    },
                }),
            )
            .await;
            assert_eq!(
                (status, code.ends_with("ResourceNotFoundException")),
                (NOT_FOUND, true),
                "case {case:?}: expected the not-found class, got {status} {code:?} with {body}"
            );
            assert_eq!(
                (
                    message_of(&body, &case).as_str(),
                    body.get("ResourceType").and_then(Value::as_str),
                ),
                (
                    format!("{resource_type} not found.").as_str(),
                    Some(resource_type),
                ),
                "case {case:?}: expected the class's fixed sentence and its ResourceType, \
                 got {body}"
            );
        }

        // The minimum IS applied: an identifier carrying no value at all is a bad request,
        // stated as the boundary states one.
        let case = format!("{operation}: an empty identifier");
        let message = refusal_message(
            &router,
            operation,
            json!({
                "IdentityStoreId": STORE,
                "AlternateIdentifier": { "ExternalId": { "Issuer": "idp", "Id": "" } },
            }),
            400,
            "ValidationException",
            &case,
        )
        .await;
        let path = "alternateIdentifier.externalId.id";
        let expected = format!(
            "2 validation errors detected: {}; {}",
            redacted_clause(path, &min_length_requirement(TEXT_MIN_LEN)),
            redacted_clause(
                path,
                &pattern_requirement(&modeled_pattern(&model, "ExternalIdIdentifier")),
            ),
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// Every member that holds the free TEXT of a user or a group is held to its whole applied
/// set before any handler runs — the class this API applies and the `@length` the member's
/// shape declares — whichever operation carries it and wherever in the request it sits.
///
/// The set is the member's, so taking such a member out of the walk that applies the model
/// snapshot's narrower class cannot leave it unchecked: the rows below are the members the
/// cases above do not cite, spanning the position each sits at (a top-level member, a member
/// of a structure inside a list), the shape it targets and the constraint broken (a control
/// character the class excludes, a value past the maximum, the empty string below the
/// minimum) — and the same members carrying a value the set admits are stored.
#[tokio::test]
async fn every_text_member_is_held_to_the_set_this_api_applies_to_it() {
    let router = emulator();
    // A control character the applied class excludes, and a value one past the maximum.
    let bell = format!("bell{}value", '\u{7}');
    let over = "d".repeat(DISPLAY_NAME_MAX_LEN + 1);
    let photo = "https://example.invalid/1.png";

    // (case, the CreateUser/CreateGroup members the request carries, the operation, the
    // message the service answers)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a profile url outside the applied class",
            "CreateUser",
            json!({ "ProfileUrl": bell }),
            one_error(&redacted_clause(
                "profileUrl",
                &pattern_requirement(SENSITIVE_TEXT_PATTERN),
            )),
        ),
        (
            "a birthdate past the maximum",
            "CreateUser",
            json!({ "Birthdate": over }),
            attribute_size("birthdate", DISPLAY_NAME_MAX_LEN),
        ),
        (
            "a photo's display text outside the applied class",
            "CreateUser",
            json!({ "Photos": [{ "Value": photo, "Display": bell }] }),
            one_error(&redacted_clause(
                "photos.1.member.display",
                &pattern_requirement(SENSITIVE_TEXT_PATTERN),
            )),
        ),
        (
            "an address's country below the minimum",
            "CreateUser",
            json!({ "Addresses": [{ "Country": "" }] }),
            errors(&[
                redacted_clause(
                    "addresses.1.member.country",
                    &min_length_requirement(TEXT_MIN_LEN),
                ),
                redacted_clause(
                    "addresses.1.member.country",
                    &pattern_requirement(SENSITIVE_TEXT_PATTERN),
                ),
            ]),
        ),
        (
            "a role's type past the maximum",
            "CreateUser",
            json!({ "Roles": [{ "Value": "Researcher", "Type": over }] }),
            attribute_size("roles.type", DISPLAY_NAME_MAX_LEN),
        ),
        (
            "a group's description outside the applied class",
            "CreateGroup",
            json!({ "Description": bell }),
            one_error(&redacted_clause(
                "description",
                &pattern_requirement(SENSITIVE_TEXT_PATTERN),
            )),
        ),
    ];

    for (case, operation, members, expected) in rows {
        let mut request = json!({ "IdentityStoreId": STORE });
        if operation == "CreateUser" {
            request["UserName"] = json!(row_user_name(case));
        } else {
            request["DisplayName"] = json!(row_user_name(case));
        }
        for (member, value) in members.as_object().expect("an object") {
            request[member] = value.clone();
        }
        let message =
            refusal_message(&router, operation, request, 400, "ValidationException", case).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
    }

    // The same members carrying a value the applied set admits are stored: the refusals
    // above come from the VALUE and not from the member being checked at all.
    let case = "every one of those members, inside the applied set";
    ok(
        &router,
        "CreateUser",
        json!({
            "IdentityStoreId": STORE,
            "UserName": row_user_name(case),
            "ProfileUrl": "https://example.invalid/ada",
            "Birthdate": "1815-12-10",
            "Photos": [{ "Value": photo, "Display": "a photo" }],
            "Addresses": [{ "Country": "United Kingdom" }],
            "Roles": [{ "Value": "Researcher", "Type": "work" }],
        }),
        case,
    )
    .await;
}
