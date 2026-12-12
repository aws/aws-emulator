// SPDX-License-Identifier: CC0-1.0

//! Which identifiers this API RESOLVES instead of refusing for their form, over the wire
//! (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! Two rules, both about an identifier a request carries that can name no stored resource.
//!
//! * The `UserPoolId` of an operation addressed by the PAIR `UserPoolId` + `ClientId` is
//!   RESOLVED rather than held to the `@length` and `@pattern` `UserPoolIdType` declares: a
//!   value outside that form is not a request this endpoint reads as malformed, so the
//!   operation performs its lookup, finds nothing, and answers that lookup's own
//!   `ResourceNotFoundException` — HTTP 400, `__type` and `x-amzn-errortype` naming that
//!   shape, and the sentence the asking operation words for the resource it could not
//!   resolve. That is the error class an SDK caller branches on to mean "absent", where the
//!   constraint report is classified as a non-retryable caller bug.
//! * The `ClientId` of the operations that publish a HYPHEN-admitting class for it is
//!   decided by that published class (`published_constraint_grammar.rs` holds the rule
//!   itself): a hyphen-bearing app client id is answered by the client lookup each of them
//!   performs, and a value outside the published class is refused for its form with the
//!   clause quoting that class.
//!
//! The rows differ along what the rules generalise over: the OPERATION (an app client's
//! read, update and delete, its two secret operations, the branding create and the branding
//! read, the two UI-customization operations and the self-service password reset), WHICH
//! identifier can name nothing (the pool's and the client's), HOW it can name nothing
//! (outside the expression — a missing separator, a space, a hyphen — and past the declared
//! maximum), whether the OTHER half of the pair names a live resource or nothing, and so the
//! SENTENCE each lookup is worded with (both ids, the client id alone, the fixed sentence
//! that quotes neither, and the pair sentence of the operation that models no pool id). The
//! recorded case — a branding create whose pool id carries no separator — is one row of it.
//!
//! A further table is the rules' boundary, which is keyed by the operation AND the member:
//! the `ClientId` of a read of one app client, and the `UserPoolId` of a UI-customization
//! read, are held to their declared form as before; so is every member of an operation
//! outside the rules; a client id outside the PUBLISHED class is refused quoting that class;
//! the empty string keeps the clause that states it as the value it is; and a request
//! carrying no identifier at all keeps the null check's own sentence.
//!
//! The harness is the one `error_wire.rs` builds for this service, reached through the test
//! crate root rather than copied.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::error_wire::{call, error_code, ok, router, ERRORTYPE, REFUSED};

/// The class a lookup that resolved nothing is refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The class a request this endpoint reads as malformed is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// A `ClientId` inside `ClientIdType`'s `@length` 1..128 and its `^[\w+]+$`
/// (`smithy_query(query="shape",shape="ClientIdType")`) that no create minted.
const UNMINTED_CLIENT: &str = "1h57kf5cpq17m0eml12EXAMPLE";

/// The `ClientSecretId` the secret delete names the secret to remove in — inside
/// `ClientSecretIdType`'s `@length` 1..128, which declares no expression
/// (`smithy_query(query="shape",shape="ClientSecretIdType")`).
const UNMINTED_SECRET: &str = "notastoredsecretid";

/// A stylesheet the UI-customization write carries, so its request is decided by the
/// identifiers rather than by an absent body member.
const STYLESHEET: &str = ".label { color: #111111; }";

/// The `@pattern` a pool id has to satisfy, as a clause of this service quotes one: the
/// modelled expression (`UserPoolIdType`, `^[\w-]+_[0-9a-zA-Z]+$`) without the whole-value
/// anchors.
const POOL_ID_PATTERN: &str = r"[\w-]+_[0-9a-zA-Z]+";

/// The same for an app client id (`ClientIdType`, `^[\w+]+$`).
const CLIENT_ID_PATTERN: &str = r"[\w+]+";

/// The class this API PUBLISHES for an app client id on the operations that publish one: the
/// modelled word characters and plus sign with the HYPHEN beside them
/// (`published_constraint_grammar.rs` is where that publication's own rows live).
const CLIENT_ID_CLASS_PUBLISHED: &str = r"[\w+-]+";

/// The `message` of an error body, under either casing the protocol admits.
fn message(payload: &Value) -> &str {
    payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// `UserPoolId` values that can name no stored pool because they are outside the form
/// `UserPoolIdType` declares: one carrying no separator at all, one carrying a space, and
/// one that satisfies the expression and runs one character past the declared maximum of 55.
fn pool_ids_out_of_bounds() -> Vec<String> {
    vec![
        "edgecasewithoutseparator9".to_string(),
        "us east 1_pool".to_string(),
        format!("us-east-1_{}", "p".repeat(46)),
    ]
}

/// `ClientId` values the class this API PUBLISHES for that member admits and the modelled
/// `^[\w+]+$` refuses, so a lookup is what each of them fails: one hyphen, several, and a
/// hyphen at the published length maximum of 128.
fn client_ids_the_published_class_admits() -> Vec<String> {
    vec![
        "1h57kf5cpq17m0-EXAMPLE".to_string(),
        "not-a-client-id".to_string(),
        format!("-{}", "c".repeat(127)),
    ]
}

/// The operations addressed by the pair `UserPoolId` + `ClientId` whose pool id this API
/// resolves, each with the members its request carries BESIDE the pair so the identifier is
/// what the request is decided by.
fn pair_addressed_operations() -> Vec<(&'static str, Value)> {
    vec![
        ("CreateManagedLoginBranding", json!({})),
        ("DeleteUserPoolClient", json!({})),
        (
            "DeleteUserPoolClientSecret",
            json!({ "ClientSecretId": UNMINTED_SECRET }),
        ),
        ("DescribeManagedLoginBrandingByClient", json!({})),
        ("DescribeUserPoolClient", json!({})),
        ("ListUserPoolClientSecrets", json!({})),
        ("UpdateUserPoolClient", json!({})),
    ]
}

/// A request body: the pair, then the members `beside` carries.
fn body(user_pool_id: &str, client_id: &str, beside: &Value) -> Value {
    let mut members = Map::new();
    members.insert("UserPoolId".to_string(), json!(user_pool_id));
    members.insert("ClientId".to_string(), json!(client_id));
    for (name, value) in beside.as_object().expect("the members are an object") {
        members.insert(name.clone(), value.clone());
    }
    Value::Object(members)
}

/// One row: the call, and the refusal it owes.
struct Row {
    case: String,
    operation: &'static str,
    body: Value,
    class: &'static str,
    expected: String,
}

/// Drive every row and assert the status, the body's class, the `x-amzn-errortype` header
/// and the message.
async fn assert_rows(router: &MultiServiceRouter, rows: Vec<Row>) {
    assert!(!rows.is_empty(), "a table drives at least one row");
    for row in rows {
        let case = &row.case;
        let answered = call(router, row.operation, &row.body).await;
        assert_eq!(
            (
                answered.status,
                error_code(&answered.payload),
                message(&answered.payload)
            ),
            (REFUSED, row.class, row.expected.as_str()),
            "case {case:?}: expected HTTP {REFUSED} {} {:?}, got {} with {}",
            row.class,
            row.expected,
            answered.status,
            answered.payload
        );
        let expected_header = format!("{}:", row.class);
        assert_eq!(
            answered.errortype.as_deref(),
            Some(expected_header.as_str()),
            "case {case:?}: expected {ERRORTYPE} {expected_header:?}, got {:?}",
            answered.errortype
        );
    }
}

/// A pool named `pool_name`, and its minted id.
async fn pool(router: &MultiServiceRouter, pool_name: &str) -> String {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": pool_name })).await;
    created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id, got {created}"))
        .to_string()
}

/// An app client of `user_pool_id` named `client_name`, and its minted id.
async fn client(router: &MultiServiceRouter, user_pool_id: &str, client_name: &str) -> String {
    let created = ok(
        router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": client_name }),
    )
    .await;
    created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id, got {created}"))
        .to_string()
}

#[tokio::test]
async fn a_pool_id_out_of_bounds_fails_the_app_client_lookup_rather_than_the_request() {
    let router = router();
    let user_pool_id = pool(&router, "the pool holding the live app client").await;
    let live_client = client(&router, &user_pool_id, "the-live-client").await;

    // The pool named is not one holding the app client, whether the client id names a live
    // client of another pool or no client at all, so each row is reported with both ids the
    // request carried.
    let mut rows = Vec::new();
    for asked_pool in pool_ids_out_of_bounds() {
        for (asked_client, held) in [
            (live_client.clone(), "a live app client of another pool"),
            (UNMINTED_CLIENT.to_string(), "an app client nothing minted"),
        ] {
            for (operation, beside) in pair_addressed_operations() {
                rows.push(Row {
                    case: format!("{operation} on the pool id {asked_pool:?} with {held}"),
                    operation,
                    body: body(&asked_pool, &asked_client, &beside),
                    class: NOT_FOUND,
                    expected: format!(
                        "User pool client {asked_client} does not exist in user pool \
                         {asked_pool}."
                    ),
                });
            }
        }
    }
    assert_rows(&router, rows).await;

    // Every one of those was a refusal that stored nothing: the app client the create minted
    // is still there, under the name it was created with, with no branding style and no
    // UI customization of its own.
    let read = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": &user_pool_id, "ClientId": &live_client }),
    )
    .await;
    assert_eq!(
        read["UserPoolClient"]["ClientName"],
        json!("the-live-client"),
        "the refused calls must leave the stored app client as it was, got {read}"
    );
    let customization = ok(
        &router,
        "GetUICustomization",
        &json!({ "UserPoolId": &user_pool_id, "ClientId": &live_client }),
    )
    .await;
    assert_eq!(
        customization["UICustomization"]["CSS"],
        Value::Null,
        "the refused calls must customize nothing, got {customization}"
    );
    let branding = call(
        &router,
        "DescribeManagedLoginBrandingByClient",
        &json!({ "UserPoolId": &user_pool_id, "ClientId": &live_client }),
    )
    .await;
    assert_eq!(
        (branding.status, error_code(&branding.payload)),
        (REFUSED, NOT_FOUND),
        "the refused calls must assign no branding style, got {} with {}",
        branding.status,
        branding.payload
    );
}

#[tokio::test]
async fn a_client_id_the_published_class_admits_fails_the_app_client_lookup() {
    let router = router();
    let user_pool_id = pool(&router, "the pool the client-id rows address").await;

    // Which sentence each lookup is worded with belongs to the asking operation: the ones
    // that resolve a client on the way to another resource of it quote the id asked for, the
    // update of the client itself quotes nothing, and the self-service reset models no pool
    // id at all — it resolves the username and the client id TOGETHER and words that pair's
    // failure with one fixed sentence.
    let mut rows = Vec::new();
    for asked_client in client_ids_the_published_class_admits() {
        for (operation, beside, quotes_the_id) in [
            ("GetUICustomization", json!({}), true),
            ("SetUICustomization", json!({ "CSS": STYLESHEET }), true),
            ("CreateManagedLoginBranding", json!({}), true),
            ("DescribeManagedLoginBrandingByClient", json!({}), true),
            ("ListUserPoolClientSecrets", json!({}), true),
            (
                "DeleteUserPoolClientSecret",
                json!({ "ClientSecretId": UNMINTED_SECRET }),
                true,
            ),
            ("DeleteUserPoolClient", json!({}), true),
            ("UpdateUserPoolClient", json!({}), false),
        ] {
            rows.push(Row {
                case: format!("{operation} on the client id {asked_client:?}"),
                operation,
                body: body(&user_pool_id, &asked_client, &beside),
                class: NOT_FOUND,
                expected: if quotes_the_id {
                    format!("User pool client {asked_client} does not exist.")
                } else {
                    "User pool client does not exist.".to_string()
                },
            });
        }
        rows.push(Row {
            case: format!("ForgotPassword on the client id {asked_client:?}"),
            operation: "ForgotPassword",
            body: json!({ "ClientId": &asked_client, "Username": "alice" }),
            class: NOT_FOUND,
            expected: "Username/client id combination not found.".to_string(),
        });
    }
    assert_rows(&router, rows).await;

    // The pool-level UI customization those refused writes named no app client of is still
    // unset.
    let customization = ok(
        &router,
        "GetUICustomization",
        &json!({ "UserPoolId": &user_pool_id }),
    )
    .await;
    assert_eq!(
        customization["UICustomization"]["CSS"],
        Value::Null,
        "a refused write must customize nothing, got {customization}"
    );
}

#[tokio::test]
async fn a_pair_addressed_read_or_delete_reports_the_app_client_rather_than_the_pool() {
    let router = router();
    let user_pool_id = pool(&router, "the pool the pair rows address").await;
    let live_client = client(&router, &user_pool_id, "the-pair-client").await;

    // A pool id INSIDE the form the model declares that no create minted. The operations
    // that resolve ONE app client by the pair fail that single lookup, so each reports the
    // app client rather than the pool — with both ids the request carried, as it does for an
    // id that names an app client of another pool.
    let mut rows = Vec::new();
    for asked_pool in ["us-east-1_absentpool", "eu-west-2_0000000000", "a_b"] {
        for operation in [
            "DescribeUserPoolClient",
            "DeleteUserPoolClient",
            "DescribeManagedLoginBrandingByClient",
            "ListUserPoolClientSecrets",
        ] {
            rows.push(Row {
                case: format!("{operation} against the absent pool {asked_pool:?}"),
                operation,
                body: body(asked_pool, &live_client, &json!({})),
                class: NOT_FOUND,
                expected: format!(
                    "User pool client {live_client} does not exist in user pool {asked_pool}."
                ),
            });
        }
    }
    assert_rows(&router, rows).await;

    // The stored app client is where its create left it.
    let read = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": &user_pool_id, "ClientId": &live_client }),
    )
    .await;
    assert_eq!(
        read["UserPoolClient"]["ClientName"],
        json!("the-pair-client"),
        "a refused read must leave the stored app client as it was, got {read}"
    );
}

#[tokio::test]
async fn the_members_these_rules_do_not_name_keep_the_constraint_report() {
    let router = router();
    let user_pool_id = pool(&router, "the pool the boundary rows address").await;
    let live_client = client(&router, &user_pool_id, "the-boundary-client").await;

    let rows = vec![
        Row {
            // The same member the client-id rows resolve, on an operation that holds it to
            // the modelled class: the rules are keyed by the operation AND the member.
            case: "a hyphen-bearing client id on a read of one app client".to_string(),
            operation: "DescribeUserPoolClient",
            body: json!({ "UserPoolId": &user_pool_id, "ClientId": "has-a-hyphen" }),
            class: INVALID_PARAMETER,
            expected: format!(
                "1 validation error detected: Value 'has-a-hyphen' at 'clientId' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 {CLIENT_ID_PATTERN}"
            ),
        },
        Row {
            // A value outside the PUBLISHED class, on an operation that publishes one: the
            // clause quotes the class that refused it.
            case: "a client id carrying a full stop on the self-service reset".to_string(),
            operation: "ForgotPassword",
            body: json!({ "ClientId": "4fj2n8.p0xw6t3c", "Username": "alice" }),
            class: INVALID_PARAMETER,
            expected: format!(
                "1 validation error detected: Value '4fj2n8.p0xw6t3c' at 'clientId' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 {CLIENT_ID_CLASS_PUBLISHED}"
            ),
        },
        Row {
            // The published class decides the FORM alone: an id past the member's declared
            // maximum is still reported as the value past it that it is.
            case: "a client id past its declared maximum on a UI-customization read".to_string(),
            operation: "GetUICustomization",
            body: json!({ "UserPoolId": &user_pool_id, "ClientId": "c".repeat(129) }),
            class: INVALID_PARAMETER,
            expected: format!(
                "1 validation error detected: Value '{}' at 'clientId' failed to satisfy \
                 constraint: Member must have length less than or equal to 128",
                "c".repeat(129)
            ),
        },
        Row {
            // And the mirror of the first row: the member the pair-addressed rows resolve, on
            // an operation that holds that one to its declared form.
            case: "the pool id of a UI-customization read".to_string(),
            operation: "GetUICustomization",
            body: json!({ "UserPoolId": "nounderscore", "ClientId": &live_client }),
            class: INVALID_PARAMETER,
            expected: format!(
                "1 validation error detected: Value 'nounderscore' at 'userPoolId' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 {POOL_ID_PATTERN}"
            ),
        },
        Row {
            case: "the pool id of an operation outside these rules".to_string(),
            operation: "DescribeUserPool",
            body: json!({ "UserPoolId": "nounderscore" }),
            class: INVALID_PARAMETER,
            expected: format!(
                "1 validation error detected: Value 'nounderscore' at 'userPoolId' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 {POOL_ID_PATTERN}"
            ),
        },
        Row {
            // The empty string is a value the request DID carry, and no identifier: it is
            // stated as the value it is rather than resolved.
            case: "an empty pool id on an operation whose pool id is resolved".to_string(),
            operation: "DeleteUserPoolClient",
            body: json!({ "UserPoolId": "", "ClientId": &live_client }),
            class: INVALID_PARAMETER,
            expected: "1 validation error detected: Value '' at 'userPoolId' failed to \
                       satisfy constraint: Member must have length greater than or equal to 1"
                .to_string(),
        },
        Row {
            // No identifier at all: there is nothing to resolve, so the null check that pool
            // resolution opens with still answers it.
            case: "no pool id at all on an operation whose pool id is resolved".to_string(),
            operation: "DeleteUserPoolClient",
            body: json!({ "ClientId": &live_client }),
            class: INVALID_PARAMETER,
            expected: "UserPoolId must not be null".to_string(),
        },
    ];
    assert_rows(&router, rows).await;

    // The boundary rows refused the request outright, so the app client is still there.
    let read = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": &user_pool_id, "ClientId": &live_client }),
    )
    .await;
    assert_eq!(
        read["UserPoolClient"]["ClientName"],
        json!("the-boundary-client"),
        "a refused request must leave the stored app client as it was, got {read}"
    );
}
