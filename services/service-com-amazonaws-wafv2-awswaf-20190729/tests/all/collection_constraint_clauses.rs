// SPDX-License-Identifier: CC0-1.0

//! What a validation clause about a COLLECTION member states, end to end over the wire.
//!
//! The rule asserted here: a clause names the value of the MEMBER it is stated at, so a
//! clause about a collection member quotes the COLLECTION the request carried —
//! `[<element>, …]`, and `[]` for a list with no element — and a constraint broken by one
//! of a list's ELEMENTS is stated ONCE at that list member, quoting the same collection
//! and listing every constraint the element shape declares inside
//! `Member must satisfy constraint: [ … ]`. So one list whose elements are at fault is
//! one validation error about one member, however many of its elements broke however many
//! of its rules, and a caller is never shown a count (`<n> items`) where a value belongs.
//!
//! The rows differ along what the rule generalises over: which collection carries the
//! fault (a list of structures, a list of strings, a list nested under a structure, a list
//! bound to a top-level member), how deep in the request it sits, which OPERATION carries
//! it, which bound is broken (the element-count floor, the element-count ceiling, an
//! element's own `@length` ceiling, its floor and its `@pattern`), and how many elements
//! the list holds.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::parameter_validation::{error_code, error_message};
use crate::web_acl_lifecycle::{create_web_acl, visibility, Waf};

/// The awsJson error code of the request validator's own refusal.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A logging destination WAF delivers to, so no row turns on the destination rule.
const DESTINATION: &str = "arn:aws:s3:::aws-waf-logs-collection-clauses";

/// `FieldToMatchData`'s constraint set as a clause lists it — every constraint of the
/// element shape, in the order the clause states them
/// (`smithy_query(query="shape",shape="HeaderNames,FieldToMatchData")`: `@length(1..64)`
/// and `@pattern(\S)`, the expression stated as the full match it is).
const HEADER_NAME_CONSTRAINTS: &str = "Member must have length less than or equal to 64, \
     Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: .*\\S.*";

/// `JsonPointerPath`'s constraint set as a clause lists it
/// (`smithy_query(query="shape",shape="JsonPointerPaths,JsonPointerPath")`:
/// `@length(1..512)` and
/// `@pattern(^([/])|([/](([^~])|(~[01]))+)$)`, stated as the whole-match expression with
/// its top-level alternation grouped).
const JSON_POINTER_PATH_CONSTRAINTS: &str = "Member must have length less than or equal to 512, \
     Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: ^(([/])|([/](([^~])|(~[01]))+))$";

/// `TagKey`'s constraint set as a clause lists it
/// (`smithy_query(query="shape",shape="TagKeyList,TagKey")`: `@length(1..128)` and
/// `@pattern(^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$)`, which is anchored at both ends and so is
/// stated as declared).
const TAG_KEY_CONSTRAINTS: &str = "Member must have length less than or equal to 128, \
     Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$";

/// The element-count ceiling `HeaderNames` publishes
/// (`smithy_query(query="shape",shape="HeaderNames")`: `@length(1..199)`).
const MAX_HEADER_NAMES: usize = 199;

/// A `ByteMatchStatement` inspecting the headers `pattern` selects.
fn header_inspection(pattern: Value) -> Value {
    json!({
        "ByteMatchStatement": {
            "SearchString": "YQ==",
            "FieldToMatch": {
                "Headers": {
                    "MatchPattern": pattern,
                    "MatchScope": "ALL",
                    "OversizeHandling": "MATCH",
                }
            },
            "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
            "PositionalConstraint": "CONTAINS",
        }
    })
}

/// The `PutLoggingConfiguration` body for `acl_arn` with `redacted` kept out of the logs
/// and `destinations` as the logging destination list.
fn logging_request(acl_arn: &str, destinations: Value, redacted: Option<Value>) -> Value {
    let mut configuration = json!({
        "ResourceArn": acl_arn,
        "LogDestinationConfigs": destinations,
    });
    if let Some(redacted) = redacted {
        configuration["RedactedFields"] = redacted;
    }
    json!({ "LoggingConfiguration": configuration })
}

/// A JSON-pointer path of `characters` characters, which is a legal pointer up to the
/// element shape's ceiling and one character past it beyond.
fn json_pointer(characters: usize) -> String {
    format!("/{}", "a".repeat(characters.saturating_sub(1)))
}

/// A clause about a COLLECTION member quotes the collection: the empty list and the empty
/// map AWS writes as `[]` and `{}`, whatever member carries it and whatever operation it
/// reached.
#[tokio::test]
async fn an_empty_collections_clause_quotes_the_collection_and_never_a_count() {
    let waf = Waf::new();
    let (_id, acl_arn, _lock) =
        create_web_acl(&waf, "REGIONAL", "collection-clause-acl", json!([])).await;

    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "a list of structures nested three members deep",
            "CreateWebACL",
            json!({
                "Name": "empty-response-headers",
                "Scope": "REGIONAL",
                "DefaultAction": {
                    "Block": {
                        "CustomResponse": {
                            "ResponseCode": 403,
                            "ResponseHeaders": [],
                        }
                    }
                },
                "VisibilityConfig": visibility("empty-response-headers"),
                "Rules": [],
            }),
            "defaultAction.block.customResponse.responseHeaders",
            "Member must have length greater than or equal to 1",
        ),
        (
            "a list of strings nested under the configuration it belongs to",
            "PutLoggingConfiguration",
            logging_request(&acl_arn, json!([]), None),
            "loggingConfiguration.logDestinationConfigs",
            "Member must have length greater than or equal to 1",
        ),
        (
            "a list of strings bound to a top-level member",
            "UntagResource",
            json!({ "ResourceARN": &acl_arn, "TagKeys": [] }),
            "tagKeys",
            "Member must have length greater than or equal to 1",
        ),
    ];

    for (case, operation, request, path, requirement) in rows {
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
        let expected = format!(
            "1 validation error detected: Value '[]' at '{path}' failed to satisfy \
             constraint: {requirement}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&body)
        );
    }
}

/// A list past its element-count ceiling is quoted as the list the request carried, not
/// as how many elements it held.
#[tokio::test]
async fn a_collections_clause_quotes_the_elements_the_request_carried() {
    let waf = Waf::new();
    let names: Vec<String> = (0..=MAX_HEADER_NAMES).map(|at| format!("h{at}")).collect();
    let (status, body) = waf
        .call(
            "CheckCapacity",
            json!({
                "Scope": "REGIONAL",
                "Rules": [crate::web_acl_lifecycle::rule(
                    "too-many-headers",
                    header_inspection(json!({ "IncludedHeaders": names })),
                )],
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "a header list past its ceiling must be refused, got status {status} and body {body}"
    );
    let expected = format!(
        "1 validation error detected: Value '[{}]' at \
         'rules.1.member.statement.byteMatchStatement.fieldToMatch.headers.matchPattern.\
         includedHeaders' failed to satisfy constraint: Member must have length less than \
         or equal to {MAX_HEADER_NAMES}",
        names.join(", ")
    );
    assert_eq!(
        error_message(&body),
        expected,
        "expected {expected:?}, got {:?}",
        error_message(&body)
    );
}

/// One row: a request whose list holds an element outside the element shape's own
/// constraints.
struct Elements {
    case: &'static str,
    operation: &'static str,
    /// The list the request carries, as the clause must quote it.
    elements: Vec<String>,
    /// The member path the clause is stated at.
    path: &'static str,
    /// The element shape's whole constraint set, as the clause lists it.
    constraints: &'static str,
}

/// A constraint broken by one of a list's ELEMENTS is stated once at the LIST member,
/// quoting the whole list and listing the element shape's whole constraint set.
#[tokio::test]
async fn an_element_constraint_is_stated_at_the_list_member_with_the_whole_set() {
    let waf = Waf::new();
    let (_id, acl_arn, _lock) =
        create_web_acl(&waf, "REGIONAL", "element-clause-acl", json!([])).await;

    let rows = vec![
        Elements {
            case: "one header name past the element ceiling",
            operation: "CheckCapacity",
            elements: vec!["a".repeat(65)],
            path: "rules.1.member.statement.byteMatchStatement.fieldToMatch.headers.\
                   matchPattern.includedHeaders",
            constraints: HEADER_NAME_CONSTRAINTS,
        },
        Elements {
            case: "two header names, each breaking a different constraint",
            operation: "CheckCapacity",
            elements: vec!["a".repeat(65), " ".to_string()],
            path: "rules.1.member.statement.byteMatchStatement.fieldToMatch.headers.\
                   matchPattern.includedHeaders",
            constraints: HEADER_NAME_CONSTRAINTS,
        },
        Elements {
            case: "a legal header name beside an illegal one",
            operation: "CheckCapacity",
            elements: vec!["user-agent".to_string(), " ".to_string()],
            path: "rules.1.member.statement.byteMatchStatement.fieldToMatch.headers.\
                   matchPattern.includedHeaders",
            constraints: HEADER_NAME_CONSTRAINTS,
        },
        Elements {
            case: "one JSON pointer past the element ceiling, kept out of the logs",
            operation: "PutLoggingConfiguration",
            elements: vec![json_pointer(513)],
            path: "loggingConfiguration.redactedFields.1.member.jsonBody.matchPattern.\
                   includedPaths",
            constraints: JSON_POINTER_PATH_CONSTRAINTS,
        },
        Elements {
            case: "a JSON pointer carrying no pointer step at all",
            operation: "PutLoggingConfiguration",
            elements: vec!["dogs".to_string()],
            path: "loggingConfiguration.redactedFields.1.member.jsonBody.matchPattern.\
                   includedPaths",
            constraints: JSON_POINTER_PATH_CONSTRAINTS,
        },
        Elements {
            case: "one tag key past the element ceiling, at a top-level member",
            operation: "UntagResource",
            elements: vec!["k".repeat(129)],
            path: "tagKeys",
            constraints: TAG_KEY_CONSTRAINTS,
        },
    ];

    for row in &rows {
        let request = match row.operation {
            "CheckCapacity" => json!({
                "Scope": "REGIONAL",
                "Rules": [crate::web_acl_lifecycle::rule(
                    "element-clause",
                    header_inspection(json!({ "IncludedHeaders": row.elements })),
                )],
            }),
            "PutLoggingConfiguration" => logging_request(
                &acl_arn,
                json!([DESTINATION]),
                Some(json!([{
                    "JsonBody": {
                        "MatchPattern": { "IncludedPaths": row.elements },
                        "MatchScope": "ALL",
                    }
                }])),
            ),
            _ => json!({ "ResourceARN": &acl_arn, "TagKeys": row.elements }),
        };
        let (status, body) = waf.call(row.operation, request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected 400, got status {status} and body {body}",
            row.case
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {:?}: expected {VALIDATION_EXCEPTION}, got {body}",
            row.case
        );
        let expected = format!(
            "1 validation error detected: Value '[{}]' at '{}' failed to satisfy \
             constraint: Member must satisfy constraint: [{}]",
            row.elements.join(", "),
            row.path,
            row.constraints
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {:?}: expected {expected:?}, got {:?}",
            row.case,
            error_message(&body)
        );
    }
}

/// `AttributeValue`'s constraint set as a clause lists it
/// (`smithy_query(query="shape",shape="ApplicationAttribute,AttributeValues,AttributeValue")`:
/// the list bounds its element COUNT `1..50` and its element carries `@length(1..64)`, so a
/// clause about an element lists both element bounds, whichever of them was broken).
const ATTRIBUTE_VALUE_CONSTRAINTS: &str = "Member must have length less than or equal to 64, \
     Member must have length greater than or equal to 1";

/// `FieldToProtectKeyName`'s constraint set as a clause lists it
/// (`smithy_query(query="shape",shape="FieldToProtectKeys,FieldToProtectKeyName")`:
/// `@length(1..64)` and `@pattern(\S)`, the expression stated as the full match it is).
const FIELD_KEY_CONSTRAINTS: &str = "Member must have length less than or equal to 64, \
     Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: .*\\S.*";

/// A `CreateWebACL` body for `name` carrying `member` beside the members every save needs.
fn create_carrying(name: &str, member: &str, value: Value) -> Value {
    let mut request = json!({
        "Name": name,
        "Scope": "REGIONAL",
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": [],
    });
    request[member] = value;
    request
}

/// The `UpdateWebACL` body of the same save, addressed at a stored web ACL.
fn update_carrying(
    name: &str,
    id: &str,
    lock_token: &str,
    member: &str,
    value: Value,
) -> Value {
    let mut request = create_carrying(name, member, value);
    request["Id"] = json!(id);
    request["LockToken"] = json!(lock_token);
    request
}

/// An `ApplicationConfig` whose attributes are `attributes`, each a name and its values.
fn application_config(attributes: &[(&str, Vec<String>)]) -> Value {
    let attributes: Vec<Value> = attributes
        .iter()
        .map(|(name, values)| json!({ "Name": name, "Values": values }))
        .collect();
    json!({ "Attributes": attributes })
}

/// A `DataProtectionConfig` protecting the single header keys `keys`.
fn data_protection_config(keys: &[String]) -> Value {
    json!({
        "DataProtections": [{
            "Field": { "FieldType": "SINGLE_HEADER", "FieldKeys": keys },
            "Action": "SUBSTITUTION",
        }]
    })
}

/// One row: a list DECLARED BY A NESTED STRUCTURE, holding an element outside the element
/// shape's own constraints.
struct NestedElements {
    case: &'static str,
    operation: &'static str,
    /// The request the row sends.
    request: Value,
    /// The list the request carries at `path`, as the clause must quote it.
    elements: Vec<String>,
    /// The member path the clause is stated at.
    path: &'static str,
    /// The element shape's whole constraint set, as the clause lists it.
    constraints: &'static str,
}

/// The rows, over the web ACL `(name, id, lock_token)` an update addresses.
///
/// They differ along what the rule generalises over: which STRUCTURE declares the list (the
/// application attribute, the field to protect), whether that structure is itself carried in
/// a list, which bound the element broke (the element `@length` floor, its ceiling, its
/// `@pattern`), which POSITION in the enclosing list carries the fault, how many elements the
/// list holds, and which OPERATION the save reached.
fn nested_rows(name: &str, id: &str, lock_token: &str) -> Vec<NestedElements> {
    let over_long = "v".repeat(65);
    vec![
        NestedElements {
            case: "an attribute value below the element floor, on a create",
            operation: "CreateWebACL",
            request: create_carrying(
                name,
                "ApplicationConfig",
                application_config(&[("app", vec![String::new()])]),
            ),
            elements: vec![String::new()],
            path: "applicationConfig.attributes.1.member.values",
            constraints: ATTRIBUTE_VALUE_CONSTRAINTS,
        },
        NestedElements {
            case: "an attribute value past the element ceiling, on a create",
            operation: "CreateWebACL",
            request: create_carrying(
                name,
                "ApplicationConfig",
                application_config(&[("app", vec![over_long.clone()])]),
            ),
            elements: vec![over_long.clone()],
            path: "applicationConfig.attributes.1.member.values",
            constraints: ATTRIBUTE_VALUE_CONSTRAINTS,
        },
        NestedElements {
            case: "an admitted value beside an over-long one",
            operation: "CreateWebACL",
            request: create_carrying(
                name,
                "ApplicationConfig",
                application_config(&[("app", vec!["shop".to_string(), over_long.clone()])]),
            ),
            elements: vec!["shop".to_string(), over_long.clone()],
            path: "applicationConfig.attributes.1.member.values",
            constraints: ATTRIBUTE_VALUE_CONSTRAINTS,
        },
        NestedElements {
            case: "the fault in the SECOND attribute of the request",
            operation: "CreateWebACL",
            request: create_carrying(
                name,
                "ApplicationConfig",
                application_config(&[
                    ("app", vec!["shop".to_string()]),
                    ("tier", vec![String::new()]),
                ]),
            ),
            elements: vec![String::new()],
            path: "applicationConfig.attributes.2.member.values",
            constraints: ATTRIBUTE_VALUE_CONSTRAINTS,
        },
        NestedElements {
            case: "an attribute value past the element ceiling, on an update",
            operation: "UpdateWebACL",
            request: update_carrying(
                name,
                id,
                lock_token,
                "ApplicationConfig",
                application_config(&[("app", vec![over_long.clone()])]),
            ),
            elements: vec![over_long],
            path: "applicationConfig.attributes.1.member.values",
            constraints: ATTRIBUTE_VALUE_CONSTRAINTS,
        },
        NestedElements {
            case: "an attribute value below the element floor, on an update",
            operation: "UpdateWebACL",
            request: update_carrying(
                name,
                id,
                lock_token,
                "ApplicationConfig",
                application_config(&[("app", vec![String::new()])]),
            ),
            elements: vec![String::new()],
            path: "applicationConfig.attributes.1.member.values",
            constraints: ATTRIBUTE_VALUE_CONSTRAINTS,
        },
        NestedElements {
            case: "a protected header key carrying only whitespace",
            operation: "CreateWebACL",
            request: create_carrying(
                name,
                "DataProtectionConfig",
                data_protection_config(&[" ".to_string()]),
            ),
            elements: vec![" ".to_string()],
            path: "dataProtectionConfig.dataProtections.1.member.field.fieldKeys",
            constraints: FIELD_KEY_CONSTRAINTS,
        },
        NestedElements {
            case: "a protected header key past the element ceiling, on an update",
            operation: "UpdateWebACL",
            request: update_carrying(
                name,
                id,
                lock_token,
                "DataProtectionConfig",
                data_protection_config(&["k".repeat(65)]),
            ),
            elements: vec!["k".repeat(65)],
            path: "dataProtectionConfig.dataProtections.1.member.field.fieldKeys",
            constraints: FIELD_KEY_CONSTRAINTS,
        },
    ]
}

/// A constraint broken by one of a list's ELEMENTS is stated once at that LIST member even
/// when the list is declared by a structure the request NESTS — at the list's own path, never
/// descending to the element, and with the element shape's whole constraint set.
#[tokio::test]
async fn an_element_constraint_of_a_nested_list_is_stated_at_the_list_member() {
    let waf = Waf::new();
    let name = "nested-element-acl";
    let (id, _arn, lock_token) = create_web_acl(&waf, "REGIONAL", name, json!([])).await;

    for row in nested_rows(name, &id, &lock_token) {
        let (status, body) = waf.call(row.operation, row.request.clone()).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected 400, got status {status} and body {body}",
            row.case
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {:?}: expected {VALIDATION_EXCEPTION}, got {body}",
            row.case
        );
        let expected = format!(
            "1 validation error detected: Value '[{}]' at '{}' failed to satisfy \
             constraint: Member must satisfy constraint: [{}]",
            row.elements.join(", "),
            row.path,
            row.constraints
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {:?}: expected {expected:?}, got {:?}",
            row.case,
            error_message(&body)
        );
    }

    // The clause is about the element being at fault and nothing else: an application
    // configuration every value of which the element shape admits is saved and reads back.
    let admitted = "nested-element-admitted";
    let config = application_config(&[("app", vec!["shop".to_string(), "v".repeat(64)])]);
    let created = waf
        .ok(
            "CreateWebACL",
            create_carrying(admitted, "ApplicationConfig", config.clone()),
        )
        .await;
    let stored = created["Summary"]["Id"].as_str().unwrap_or_default().to_string();
    let read = waf
        .ok(
            "GetWebACL",
            json!({ "Name": admitted, "Scope": "REGIONAL", "Id": &stored }),
        )
        .await;
    assert_eq!(
        read["WebACL"]["ApplicationConfig"], config,
        "an application configuration the element shape admits must read back as \
         configured, got {read}"
    );
}

/// The clause is about the list being at fault and nothing else: a list every element of
/// which the element shape admits reaches the operation.
#[tokio::test]
async fn a_list_the_element_shape_admits_reaches_the_operation() {
    let waf = Waf::new();
    let (_id, acl_arn, _lock) =
        create_web_acl(&waf, "REGIONAL", "admitted-elements-acl", json!([])).await;

    for admitted in [
        vec!["/dogs/0/name".to_string()],
        vec![json_pointer(512)],
        vec!["/a".to_string(), "/b~0c".to_string()],
    ] {
        let (status, body) = waf
            .call(
                "PutLoggingConfiguration",
                logging_request(
                    &acl_arn,
                    json!([DESTINATION]),
                    Some(json!([{
                        "JsonBody": {
                            "MatchPattern": { "IncludedPaths": admitted },
                            "MatchScope": "ALL",
                        }
                    }])),
                ),
            )
            .await;
        assert_ne!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {admitted:?}: a list the element shape admits must not be refused by the \
             request validator, got status {status} and body {body}"
        );
    }
}
