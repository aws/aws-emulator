// SPDX-License-Identifier: CC0-1.0

//! What a validation clause quotes when the collection at fault holds STRUCTURES, end to
//! end over the wire.
//!
//! The rule asserted here: a clause names the value of the MEMBER it is stated at, so a
//! clause about a collection member quotes the collection the request carried WHATEVER its
//! elements are — a list of structures included, each element printed as
//! `<ShapeName>(<member>=<value>, …)` over every member its shape declares, in declaration
//! order, with a nested structure printed the same way and a nested list of scalars as
//! `[<element>, …]`. A caller is never shown a count (`<n> items`) where a value belongs,
//! and never a clause with no value at all.
//!
//! The rows differ along what the rule generalises over: which collection holds the
//! structures, how deep it sits, which operation carries it, and how many elements it holds.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::parameter_validation::{error_code, error_message};
use crate::web_acl_lifecycle::{create_web_acl, visibility, Waf};

/// The awsJson error code of the request validator's own refusal.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The element-count ceiling `DataProtections` publishes
/// (`smithy_query(query="shape",shape="DataProtections")`: `@length(1..26)`).
const MAX_DATA_PROTECTIONS: usize = 26;

/// The element-count ceiling `ApplicationAttributes` publishes
/// (`smithy_query(query="shape",shape="ApplicationAttributes")`: `@length(1..10)`).
const MAX_APPLICATION_ATTRIBUTES: usize = 10;

/// One data protection of a web ACL, protecting the single header `key`.
fn protection(key: &str) -> Value {
    json!({
        "Field": { "FieldType": "SINGLE_HEADER", "FieldKeys": [key] },
        "Action": "SUBSTITUTION",
        "ExcludeRuleMatchDetails": false,
        "ExcludeRateBasedDetails": false,
    })
}

/// That same protection as a clause prints it: every member the shape declares, in
/// declaration order (`smithy_query(query="shape",shape="DataProtection,FieldToProtect")`).
fn printed_protection(key: &str) -> String {
    format!(
        "DataProtection(field=FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[{key}]), \
         action=SUBSTITUTION, excludeRuleMatchDetails=false, excludeRateBasedDetails=false)"
    )
}

/// One application attribute, and how a clause prints it
/// (`smithy_query(query="shape",shape="ApplicationAttribute")`).
fn attribute(at: usize) -> (Value, String) {
    let name = format!("app-{at:02}");
    (
        json!({ "Name": &name, "Values": ["shop"] }),
        format!("ApplicationAttribute(name={name}, values=[shop])"),
    )
}

/// A list past its element-count ceiling whose elements are STRUCTURES is quoted as those
/// structures, printed over every member their shape declares — never as a count.
#[tokio::test]
async fn a_clause_quotes_the_structures_a_collection_held() {
    let waf = Waf::new();
    let name = "structure-clause-acl";
    let (id, _arn, lock_token) = create_web_acl(&waf, "REGIONAL", name, json!([])).await;

    // One past the ceiling, so the member's own `@length` is what refuses each row.
    let keys: Vec<String> = (0..=MAX_DATA_PROTECTIONS)
        .map(|at| format!("x-field-{at:02}"))
        .collect();
    let protections: Vec<Value> = keys.iter().map(|key| protection(key)).collect();
    let printed: Vec<String> = keys.iter().map(|key| printed_protection(key)).collect();
    let protections_clause = format!(
        "1 validation error detected: Value '[{}]' at 'dataProtectionConfig.dataProtections' \
         failed to satisfy constraint: Member must have length less than or equal to \
         {MAX_DATA_PROTECTIONS}",
        printed.join(", ")
    );

    let attributes: Vec<(Value, String)> =
        (0..=MAX_APPLICATION_ATTRIBUTES).map(attribute).collect();
    let attribute_values: Vec<Value> =
        attributes.iter().map(|(value, _)| value.clone()).collect();
    let attribute_printed: Vec<String> = attributes
        .iter()
        .map(|(_, printed)| printed.clone())
        .collect();
    let attributes_clause = format!(
        "1 validation error detected: Value '[{}]' at 'applicationConfig.attributes' failed \
         to satisfy constraint: Member must have length less than or equal to \
         {MAX_APPLICATION_ATTRIBUTES}",
        attribute_printed.join(", ")
    );

    let rows: Vec<(&str, &str, Value, &String)> = vec![
        (
            "a list of structures at a create",
            "CreateWebACL",
            json!({
                "Name": "structure-clause-create",
                "Scope": "REGIONAL",
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility("structure-clause-create"),
                "Rules": [],
                "DataProtectionConfig": { "DataProtections": protections.clone() },
            }),
            &protections_clause,
        ),
        (
            "the same list at an update",
            "UpdateWebACL",
            json!({
                "Name": name,
                "Scope": "REGIONAL",
                "Id": &id,
                "LockToken": &lock_token,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "Rules": [],
                "DataProtectionConfig": { "DataProtections": protections },
            }),
            &protections_clause,
        ),
        (
            "a list of structures whose own elements hold a list of scalars",
            "CreateWebACL",
            json!({
                "Name": "structure-clause-attributes",
                "Scope": "REGIONAL",
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility("structure-clause-attributes"),
                "Rules": [],
                "ApplicationConfig": { "Attributes": attribute_values },
            }),
            &attributes_clause,
        ),
    ];

    for (case, operation, request, expected) in rows {
        let (status, body) = waf.call(operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {operation} must answer 400, got status {status} and body {body}"
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected.as_str(),
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&body)
        );
    }
}

/// A collection whose element count the member admits reaches the operation, and the
/// structures it holds read back as configured: the clause above is about the count, nothing
/// else.
#[tokio::test]
async fn a_collection_of_structures_within_its_count_reaches_the_operation() {
    let waf = Waf::new();
    for held in [1usize, 2, MAX_DATA_PROTECTIONS] {
        let acl = format!("structure-admitted-{held}");
        let protections: Vec<Value> = (0..held)
            .map(|at| protection(&format!("x-field-{at:02}")))
            .collect();
        let created = waf
            .ok(
                "CreateWebACL",
                json!({
                    "Name": &acl,
                    "Scope": "REGIONAL",
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": visibility(&acl),
                    "Rules": [],
                    "DataProtectionConfig": { "DataProtections": &protections },
                }),
            )
            .await;
        let id = created["Summary"]["Id"].as_str().unwrap_or_default().to_string();
        let read = waf
            .ok(
                "GetWebACL",
                json!({ "Name": &acl, "Scope": "REGIONAL", "Id": &id }),
            )
            .await;
        assert_eq!(
            read["WebACL"]["DataProtectionConfig"]["DataProtections"],
            json!(protections),
            "case {held}: the protections must read back as configured, got {read}"
        );
    }
}
