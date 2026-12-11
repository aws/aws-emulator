// SPDX-License-Identifier: CC0-1.0

//! The TEXT of a constraint refusal of this service beyond the one clause: how many clauses
//! one message states, in which order, what each one quotes as the value, and how it quotes
//! an expression.
//!
//! The rules under test, each a property of the refusal rather than of one request:
//!
//! * one message states every clause the request earned, counted — the ones the modelled
//!   constraints produce and the one the character class the front door holds a custom key
//!   store's name to produces, which this model does not declare
//!   (`crate::service::published_character_classes`);
//! * the clauses about DIFFERENT members are stated as the front door's own table of them is
//!   walked, which is neither the input shape's member order nor the paths sorted, and the
//!   clauses about ONE member state its expression before every bound on it
//!   (`crate::service::stated_clause_order`);
//! * the value half of a clause is the value the request carried, quoted WHOLE however long
//!   it was, and a value with no text rendering — a blob's bytes — is stated as no value at
//!   all (`crate::service::stated_value_half`);
//! * a `@pattern` requirement quotes the expression this service publishes for the member's
//!   SHAPE: the model's own text for the one shape published that way, and without the
//!   whole-value pair for every other.
//!
//! The table differs along what the rules generalise over: the operation, how many members a
//! request breaks (one and two), how many requirements of one member it breaks, the kind of
//! value (a string, a long string, a blob, an enumerated value), and which of the two
//! published expression forms the member's shape carries.

use serde_json::{json, Value};

use super::harness::{call, create_key, error_code, error_message, ok, text, REGION};

/// A custom key store id of a legal length, naming no store this account holds: every row
/// below is refused by the boundary before any store is looked up, so what the id resolves
/// to never comes into it.
const STORE_ID: &str = "cks-1234567890abcdef0";

/// One row: a request that breaks one or more constraints, and the whole message the refusal
/// states for it.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The clauses the message states, in the order it states them.
    clauses: Vec<String>,
}

/// The envelope a refusal of `clauses.len()` clauses states them in: the counted prefix and
/// the `; ` separator, which is the framework's own text.
fn envelope(clauses: &[String]) -> String {
    let count = clauses.len();
    let plural = if count == 1 { "error" } else { "errors" };
    format!(
        "{count} validation {plural} detected: {}",
        clauses.join("; ")
    )
}

/// One clause: the value half, the member and the requirement.
fn clause(value: Option<&str>, member: &str, requirement: &str) -> String {
    match value {
        Some(value) => {
            format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
        }
        None => format!("Value at '{member}' failed to satisfy constraint: {requirement}"),
    }
}

/// Every row, built against `key_id` — the key the rows about a cryptographic operation name.
fn rows(key_id: &str) -> Vec<Row> {
    // A name one character past what `CustomKeyStoreNameType` admits
    // (`smithy_query(query="shape",shape="CustomKeyStoreNameType")`: `@length(1..256)`), of
    // printable ASCII so the only requirement it breaks is that maximum. Longer than the
    // framework's own echo ceiling, so the clause can only quote it whole by restoring it.
    let long_name = "n".repeat(257);
    vec![
        Row {
            // TWO members at once: the blob's bound and the enumerated member's value set.
            // The table holds the expiration model first, where the input shape declares
            // the token first — and the blob's clause states no value, since a blob has no
            // text rendering to quote.
            case: "a blob past its bound and an enumerated member outside its set",
            operation: "ImportKeyMaterial",
            request: json!({"KeyId": key_id, "ImportToken": super::harness::b64(&vec![7; 6145]),
                            "EncryptedKeyMaterial": super::harness::b64(b"wrapped material"),
                            "ExpirationModel": "KEY_MATERIAL_NEVER_EXPIRES"}),
            clauses: vec![
                clause(
                    Some("KEY_MATERIAL_NEVER_EXPIRES"),
                    "expirationModel",
                    "Member must satisfy enum value set: [KEY_MATERIAL_DOES_NOT_EXPIRE, \
                     KEY_MATERIAL_EXPIRES]",
                ),
                clause(
                    None,
                    "importToken",
                    "Member must have length less than or equal to 6144",
                ),
            ],
        },
        Row {
            // A value the framework's walk elides: the clause quotes it whole.
            case: "a string past its bound, longer than the walk would quote",
            operation: "UpdateCustomKeyStore",
            request: json!({"CustomKeyStoreId": STORE_ID, "NewCustomKeyStoreName": &long_name}),
            clauses: vec![clause(
                Some(&long_name),
                "newCustomKeyStoreName",
                "Member must have length less than or equal to 256",
            )],
        },
        Row {
            // ONE member breaking two requirements: the class the front door holds the name
            // to, and the minimum the model declares. The expression comes first.
            case: "an empty name, outside the published class and the declared minimum",
            operation: "UpdateCustomKeyStore",
            request: json!({"CustomKeyStoreId": STORE_ID, "NewCustomKeyStoreName": ""}),
            clauses: vec![
                clause(
                    Some(""),
                    "newCustomKeyStoreName",
                    "Member must satisfy regular expression pattern: [ -~]+",
                ),
                clause(
                    Some(""),
                    "newCustomKeyStoreName",
                    "Member must have length greater than or equal to 1",
                ),
            ],
        },
        Row {
            // The class alone: a value the model's own constraints admit.
            case: "a name of a legal length that the published class refuses",
            operation: "UpdateCustomKeyStore",
            request: json!({"CustomKeyStoreId": STORE_ID, "NewCustomKeyStoreName": "a\tstore"}),
            clauses: vec![clause(
                Some("a\tstore"),
                "newCustomKeyStoreName",
                "Member must satisfy regular expression pattern: [ -~]+",
            )],
        },
        Row {
            // The same class at the OTHER member that targets the name shape.
            case: "a created store's name outside the published class",
            operation: "CreateCustomKeyStore",
            request: json!({"CustomKeyStoreName": "a st\u{f6}re"}),
            clauses: vec![clause(
                Some("a st\u{f6}re"),
                "customKeyStoreName",
                "Member must satisfy regular expression pattern: [ -~]+",
            )],
        },
        Row {
            // An expression published WITHOUT the whole-value pair, and the member's own
            // minimum behind it.
            case: "a cluster id outside its expression and below its minimum",
            operation: "UpdateCustomKeyStore",
            request: json!({"CustomKeyStoreId": STORE_ID, "CloudHsmClusterId": "cluster-0189"}),
            clauses: vec![
                clause(
                    Some("cluster-0189"),
                    "cloudHsmClusterId",
                    "Member must satisfy regular expression pattern: \
                     cluster-[2-7a-zA-Z]{11,16}",
                ),
                clause(
                    Some("cluster-0189"),
                    "cloudHsmClusterId",
                    "Member must have length greater than or equal to 19",
                ),
            ],
        },
        Row {
            // An expression published AS THE MODEL WRITES IT, pair included: the contrast
            // row, so the rendering is shown to be the shape's and not one spelling for all.
            case: "an alias name outside the expression published as declared",
            operation: "CreateAlias",
            request: json!({"AliasName": "alias/bad name!", "TargetKeyId": key_id}),
            clauses: vec![clause(
                Some("alias/bad name!"),
                "aliasName",
                "Member must satisfy regular expression pattern: ^[a-zA-Z0-9:/_-]+$",
            )],
        },
    ]
}

/// Every row is refused with `400 ValidationException` and exactly the message the rules
/// state.
#[tokio::test]
async fn a_refusal_states_its_clauses_as_this_service_states_them() {
    let router = super::harness::router();
    let key = create_key(&router, &json!({"Description": "refusal clause text"})).await;
    let key_id = text("setup", &key, "KeyId");

    for row in rows(&key_id) {
        let case = row.case;
        let (status, payload) = call(&router, REGION, row.operation, &row.request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {status} with {payload}"
        );
        let expected = envelope(&row.clauses);
        assert_eq!(
            error_message(&payload),
            expected,
            "case {case:?}: expected {expected:?}, got {payload}"
        );
    }
}

/// A request the published class refuses is refused BEFORE anything is created: the class is
/// a rule about the request, so the store the request would have created does not exist.
#[tokio::test]
async fn a_name_the_published_class_refuses_creates_no_store() {
    let router = super::harness::router();

    let (status, payload) = call(
        &router,
        REGION,
        "CreateCustomKeyStore",
        &json!({"CustomKeyStoreName": "a store\u{7f}"}),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload).as_str()),
        (400, "ValidationException"),
        "case the refusal: expected HTTP 400 ValidationException, got {status} with {payload}"
    );

    let listed = ok(&router, "DescribeCustomKeyStores", &json!({})).await;
    assert_eq!(
        listed["CustomKeyStores"],
        json!([]),
        "case after the refusal: a refused create must leave no store behind, got {listed}"
    );

    // The same request with a name the class ADMITS gets past it: whatever the create is
    // then refused for — a CloudHSM key store needs members this request does not carry —
    // no clause about that member's expression is stated, which is what shows the refusal
    // above was about the value and not about the operation.
    let (_, answered) = call(
        &router,
        REGION,
        "CreateCustomKeyStore",
        &json!({"CustomKeyStoreName": "a store"}),
    )
    .await;
    assert!(
        !error_message(&answered).contains("customKeyStoreName"),
        "case a name the class admits: expected no clause about the name, got {answered}"
    );
}
