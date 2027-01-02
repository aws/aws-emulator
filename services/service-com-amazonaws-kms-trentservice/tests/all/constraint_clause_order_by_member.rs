// SPDX-License-Identifier: CC0-1.0

//! The ORDER an aggregated constraint refusal of this service states the two clauses ONE
//! member earned, across the members of this model that declare both an expression and a
//! `@length` bound — the rule `tests/all/custom_key_store_constraint_clause_order.rs` pins for
//! the custom-key-store family alone, asserted here over the rest of the surface.
//!
//! # The rule under test
//!
//! When one submitted value breaks BOTH the expression its member is held to and a `@length`
//! bound that member declares, the request is refused with ONE `ValidationException` counting
//! every clause it earned, and within that message the clause about the EXPRESSION is stated
//! AHEAD of the clause about the bound — whatever operation carries the member, whichever
//! bound the value broke (the floor or the ceiling) and whether the expression is the model's
//! own `@pattern` or a character class the front door publishes. The members whose recorded
//! refusals state a bound first are the exception the front door holds as data
//! (`crate::service::stated_clause_order`), and those are asserted here too, so the table
//! separates the rule from its exceptions rather than asserting one side of it.
//!
//! The rows differ along what the rule generalises over: the operation, the member and the
//! shape it targets, the bound the value broke, the expression's rendering (the model's text
//! as declared, the model's text without the whole-value pair, and a published class), and
//! the length of the value a clause quotes back. Each member's constraints are the model's
//! (`smithy_query(query="operation",operation="CreateAlias,UpdateAlias,CreateGrant,\
//! ListRetirableGrants,ReplicateKey,UpdatePrimaryRegion,CreateKey,ImportKeyMaterial,\
//! DeleteImportedKeyMaterial,UpdateCustomKeyStore,GetKeyPolicy,DescribeKey")`).

use serde_json::{json, Value};

use super::harness::{b64, call, create_key, error_code, error_message, principal, text, REGION};

/// A custom key store id of a legal length naming no store this account holds: the rows whose
/// subject member is another member of an update carry it, so the refusal under test is the
/// row's own and nothing is looked up.
const STORE_ID: &str = "cks-1234567890abcdef0";

/// One row: a request breaking one member's expression and one of its `@length` bounds, and
/// the two clauses the refusal states for that member.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The member path both clauses name.
    member: &'static str,
    /// The value the clauses quote back, which is the value the request carried.
    value: String,
    /// The expression the refusal quotes for that member, as this service publishes it.
    expression: &'static str,
    /// The requirement the bound clause states.
    requirement: &'static str,
    /// Whether this member states its bound clause AHEAD of its expression clause — true only
    /// for the members the front door holds as the recorded exceptions.
    bound_leads: bool,
}

/// The clause a refusal states for a value outside an expression.
fn pattern_clause(value: &str, member: &str, expression: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {expression}"
    )
}

/// The clause a refusal states for a value outside one of its member's `@length` bounds.
fn length_clause(value: &str, member: &str, requirement: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must have \
         {requirement}"
    )
}

/// Every row, built against `key_id` — the key the rows that must name an existing key carry.
fn rows(key_id: &str) -> Vec<Row> {
    // An alias name one character past the 256 `AliasNameType` admits, of characters its
    // expression refuses as well — so it breaks the CEILING and the expression at once.
    let long_alias = "!".repeat(257);
    // A key material description one character past the 256 `KeyMaterialDescriptionType`
    // admits, outside its expression too. That shape's floor is 0, so the ceiling is the only
    // bound a value of it can break.
    let long_description = "!".repeat(257);
    // A policy name one character past the 128 `PolicyNameType` admits, outside its expression
    // too.
    let long_policy_name = "!".repeat(129);
    // A key material id far under the 64 characters `BackingKeyIdType` admits, holding
    // characters its hexadecimal expression refuses.
    let short_material_id = "zz";
    // An endpoint two characters under the 10 `XksProxyUriEndpointType` admits, whose host
    // part is empty — so its expression refuses it as well.
    let short_endpoint = "https://";
    let grantee = principal("user/a-grantee");

    vec![
        Row {
            case: "an empty alias name: the model's expression, then its floor",
            operation: "CreateAlias",
            request: json!({"AliasName": "", "TargetKeyId": key_id}),
            member: "aliasName",
            value: String::new(),
            expression: "^[a-zA-Z0-9:/_-]+$",
            requirement: "length greater than or equal to 1",
            bound_leads: false,
        },
        Row {
            // The same member at the OTHER operation that carries it: the order belongs to
            // the member, not to the operation.
            case: "an empty alias name on an update",
            operation: "UpdateAlias",
            request: json!({"AliasName": "", "TargetKeyId": key_id}),
            member: "aliasName",
            value: String::new(),
            expression: "^[a-zA-Z0-9:/_-]+$",
            requirement: "length greater than or equal to 1",
            bound_leads: false,
        },
        Row {
            // The CEILING of that same member falls behind the expression as well, so the
            // order is the member's and not the bound's.
            case: "an alias name past its ceiling",
            operation: "CreateAlias",
            request: json!({"AliasName": &long_alias, "TargetKeyId": key_id}),
            member: "aliasName",
            value: long_alias.clone(),
            expression: "^[a-zA-Z0-9:/_-]+$",
            requirement: "length less than or equal to 256",
            bound_leads: false,
        },
        Row {
            case: "an empty grant name",
            operation: "CreateGrant",
            request: json!({"KeyId": key_id, "GranteePrincipal": &grantee,
                            "Operations": ["Encrypt"], "Name": ""}),
            member: "name",
            value: String::new(),
            expression: "^[a-zA-Z0-9:/_-]+$",
            requirement: "length greater than or equal to 1",
            bound_leads: false,
        },
        Row {
            case: "an empty retiring principal on a grant",
            operation: "CreateGrant",
            request: json!({"KeyId": key_id, "GranteePrincipal": &grantee,
                            "Operations": ["Encrypt"], "RetiringPrincipal": ""}),
            member: "retiringPrincipal",
            value: String::new(),
            expression: r"^[\w+=,.@:/-]+$",
            requirement: "length greater than or equal to 1",
            bound_leads: false,
        },
        Row {
            // The same shape at a listing, which names the principal it lists by.
            case: "an empty retiring principal on a listing",
            operation: "ListRetirableGrants",
            request: json!({"RetiringPrincipal": ""}),
            member: "retiringPrincipal",
            value: String::new(),
            expression: r"^[\w+=,.@:/-]+$",
            requirement: "length greater than or equal to 1",
            bound_leads: false,
        },
        Row {
            case: "an empty replica Region",
            operation: "ReplicateKey",
            request: json!({"KeyId": key_id, "ReplicaRegion": ""}),
            member: "replicaRegion",
            value: String::new(),
            expression: r"^([a-z]+-){2,3}\d+$",
            requirement: "length greater than or equal to 1",
            bound_leads: false,
        },
        Row {
            case: "an empty primary Region",
            operation: "UpdatePrimaryRegion",
            request: json!({"KeyId": key_id, "PrimaryRegion": ""}),
            member: "primaryRegion",
            value: String::new(),
            expression: r"^([a-z]+-){2,3}\d+$",
            requirement: "length greater than or equal to 1",
            bound_leads: false,
        },
        Row {
            case: "an empty external key id",
            operation: "CreateKey",
            request: json!({"XksKeyId": ""}),
            member: "xksKeyId",
            value: String::new(),
            expression: "^[a-zA-Z0-9-_.]+$",
            requirement: "length greater than or equal to 1",
            bound_leads: false,
        },
        Row {
            case: "a key material id under its floor",
            operation: "ImportKeyMaterial",
            request: json!({"KeyId": key_id, "ImportToken": b64(&[7; 32]),
                            "EncryptedKeyMaterial": b64(b"wrapped material"),
                            "KeyMaterialId": short_material_id}),
            member: "keyMaterialId",
            value: short_material_id.to_string(),
            expression: "^[a-f0-9]+$",
            requirement: "length greater than or equal to 64",
            bound_leads: false,
        },
        Row {
            // The same member at the operation that deletes the material it names.
            case: "a key material id under its floor on a delete",
            operation: "DeleteImportedKeyMaterial",
            request: json!({"KeyId": key_id, "KeyMaterialId": short_material_id}),
            member: "keyMaterialId",
            value: short_material_id.to_string(),
            expression: "^[a-f0-9]+$",
            requirement: "length greater than or equal to 64",
            bound_leads: false,
        },
        Row {
            case: "a key material description past its ceiling",
            operation: "ImportKeyMaterial",
            request: json!({"KeyId": key_id, "ImportToken": b64(&[7; 32]),
                            "EncryptedKeyMaterial": b64(b"wrapped material"),
                            "KeyMaterialDescription": &long_description}),
            member: "keyMaterialDescription",
            value: long_description.clone(),
            expression: r"^[a-zA-Z0-9:/_\s.-]+$",
            requirement: "length less than or equal to 256",
            bound_leads: false,
        },
        Row {
            case: "an external key store endpoint under its floor",
            operation: "UpdateCustomKeyStore",
            request: json!({"CustomKeyStoreId": STORE_ID, "XksProxyUriEndpoint": short_endpoint}),
            member: "xksProxyUriEndpoint",
            value: short_endpoint.to_string(),
            expression: "^https://[a-zA-Z0-9.-]+$",
            requirement: "length greater than or equal to 10",
            bound_leads: false,
        },
        Row {
            // A key policy, whose expression is published WITHOUT the whole-value pair: the
            // recorded refusal of an EMPTY policy states that expression and then the floor.
            case: "an empty key policy",
            operation: "CreateKey",
            request: json!({"Policy": ""}),
            member: "policy",
            value: String::new(),
            // The model spells this expression's control characters as escapes, and the
            // clause quotes the expression exactly as the model writes it, pair aside.
            expression: r"[\u0009\u000A\u000D\u0020-\u00FF]+",
            requirement: "length greater than or equal to 1",
            bound_leads: false,
        },
        Row {
            case: "an empty retiring service principal",
            operation: "CreateGrant",
            request: json!({"KeyId": key_id, "GranteePrincipal": &grantee,
                            "Operations": ["Encrypt"], "RetiringServicePrincipal": ""}),
            member: "retiringServicePrincipal",
            value: String::new(),
            expression: r"([A-Za-z0-9\-]+)\.([A-Za-z0-9\-]+)(\.[A-Za-z0-9\-]+)+",
            requirement: "length greater than or equal to 1",
            bound_leads: false,
        },
        Row {
            // An expression that anchors its own BRANCHES, so it is published exactly as the
            // model declares it — the third rendering, on the same side of the bound.
            case: "an external key store path under its floor",
            operation: "UpdateCustomKeyStore",
            request: json!({"CustomKeyStoreId": STORE_ID, "XksProxyUriPath": "/kms"}),
            member: "xksProxyUriPath",
            value: "/kms".to_string(),
            expression: r"^(/[a-zA-Z0-9\/_-]+/kms/xks/v\d{1,2})$|^(/kms/xks/v\d{1,2})$",
            requirement: "length greater than or equal to 10",
            bound_leads: false,
        },
        Row {
            // A member held to a character class the model does NOT declare: the class is
            // stated on the same side of the bounds a declared expression would be.
            case: "an empty key identifier, held to a published class",
            operation: "DescribeKey",
            request: json!({"KeyId": ""}),
            member: "keyId",
            value: String::new(),
            expression: r"^\p{ASCII}+$",
            requirement: "length greater than or equal to 1",
            bound_leads: false,
        },
        Row {
            // THE EXCEPTIONS. A policy name's recorded refusal states its bound first, and
            // its expression is published without the whole-value pair.
            case: "an empty policy name: its floor, then the expression",
            operation: "GetKeyPolicy",
            request: json!({"KeyId": key_id, "PolicyName": ""}),
            member: "policyName",
            value: String::new(),
            expression: r"[\w]+",
            requirement: "length greater than or equal to 1",
            bound_leads: true,
        },
        Row {
            // ... and its CEILING leads as well, which is what makes the exception the
            // member's rather than one bound's.
            case: "a policy name past its ceiling: its ceiling, then the expression",
            operation: "GetKeyPolicy",
            request: json!({"KeyId": key_id, "PolicyName": &long_policy_name}),
            member: "policyName",
            value: long_policy_name.clone(),
            expression: r"[\w]+",
            requirement: "length less than or equal to 128",
            bound_leads: true,
        },
        Row {
            // The other recorded exception: an alias's target key, held to the same
            // published class as every other key identifier yet stating its bound first.
            case: "an empty alias target: its floor, then the published class",
            operation: "CreateAlias",
            request: json!({"AliasName": "alias/a-key", "TargetKeyId": ""}),
            member: "targetKeyId",
            value: String::new(),
            expression: r"^\p{ASCII}+$",
            requirement: "length greater than or equal to 1",
            bound_leads: true,
        },
    ]
}

/// Every row is refused `400 ValidationException`, states both of the member's clauses exactly
/// once, and states them in that member's own order.
#[tokio::test]
async fn one_members_two_clauses_are_stated_in_that_members_order() {
    let router = super::harness::router();
    let key = create_key(&router, &json!({"Description": "clause order by member"})).await;
    let key_id = text("setup", &key, "KeyId");

    for row in rows(&key_id) {
        let case = row.case;
        let (status, payload) = call(&router, REGION, row.operation, &row.request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {status} with {payload}"
        );

        let message = error_message(&payload);
        let clauses: Vec<&str> = message
            .split_once(" detected: ")
            .map(|(_, body)| body.split("; ").collect())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a counted constraint envelope, got {message:?}")
            });
        let expression = pattern_clause(&row.value, row.member, row.expression);
        let bound = length_clause(&row.value, row.member, row.requirement);
        let at = |clause: &str| {
            let found: Vec<usize> = clauses
                .iter()
                .enumerate()
                .filter(|(_, stated)| **stated == clause)
                .map(|(position, _)| position)
                .collect();
            assert_eq!(
                found.len(),
                1,
                "case {case:?}: expected the clause {clause:?} exactly once, got it at \
                 {found:?} in {clauses:?}"
            );
            found[0]
        };
        let (expression_at, bound_at) = (at(&expression), at(&bound));
        assert_eq!(
            bound_at < expression_at,
            row.bound_leads,
            "case {case:?}: expected the bound clause to lead: {}, got the expression at \
             {expression_at} and the bound at {bound_at} in {clauses:?}",
            row.bound_leads
        );
    }
}
