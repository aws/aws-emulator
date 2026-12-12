// SPDX-License-Identifier: CC0-1.0

//! `Action$dynamoDB`, "Describes an action to write to a DynamoDB table": the item one
//! selected message is written as under the KEY the action computes, and the hop the rules
//! engine writes it over.
//!
//! Where the `dynamoDBv2` action writes "each attribute in an MQTT message payload into a
//! separate DynamoDB column" ([`super::dynamodb_action`]), this one writes an item the ACTION
//! keys and carries the message in ONE attribute:
//!
//! * the key is `hashKeyField`/`hashKeyValue` (and `rangeKeyField`/`rangeKeyValue` where the
//!   action names a range key), each value a substitution template rendered against the
//!   published message — "the `hashKeyValue` and `rangeKeyvalue` fields use a substitution
//!   template syntax … You can specify any valid expression in a WHERE or SELECT clause"
//!   (`DynamoDBAction`), so `${topic(3)}` and `${timestamp()}` are what they are worth for
//!   this message ([`super::substitution_template`]) — of the DynamoDB type the matching
//!   `hashKeyType`/`rangeKeyType` declares: `STRING` writes `S` and `NUMBER` writes `N`,
//!   "valid values are \"STRING\" or \"NUMBER\"", and a key the action gives no type is a
//!   string;
//! * the message goes under "the action payload. This name can be customized"
//!   (`DynamoDBAction$payloadField`): a JSON document as the map of its own attributes under
//!   that name, and a payload that is no JSON document as its BYTES under that name suffixed
//!   [`RAW_PAYLOAD_SUFFIX`] — the one form that survives a payload with no attributes to write
//!   at all. An action naming no payload field writes it under [`DEFAULT_PAYLOAD_FIELD`].
//!
//! `operation` is "the type of operation to be performed. This follows the substitution
//! template, so it can be `${operation}`, but the substitution must result in one of the
//! following: `INSERT`, `UPDATE`, or `DELETE`" — so the operation is rendered for each message
//! like any other parameter and decides what is done to the item THAT key addresses, leaving
//! items under every other key alone ([`Operation`]). An action naming none inserts.
//!
//! What decides whether the write is made at all is the action's role, exactly as for the v2
//! action: `dynamoDB` names "the ARN of the IAM role that grants access to the DynamoDB
//! table", AWS IoT acts AS that role, and the call it makes is the one the resolved operation
//! performs ([`Operation::iam_action`], read by [`super::super::rule_action_role`]). A role
//! that does not admit this service principal or does not grant that call is a write NOT made,
//! which the rule's `errorAction` reports.
//!
//! DynamoDB's own refusal of the write — a table the account does not hold, one not yet
//! `ACTIVE`, a value the table's key schema does not take — is the action FAILING, and it is
//! reported in DynamoDB's own words ([`super::refusal_of`]) rather than in a sentence worded
//! here. The call goes over the same IN-PROCESS transport the v2 action's does
//! ([`super::dynamodb_action::dynamodb_client`]), so the table a rule names reaches only what
//! this emulator serves itself.

use ::std::collections::HashMap;

use ::aws_sdk_dynamodb::primitives::Blob;
use ::aws_sdk_dynamodb::types::AttributeValue;
use ::serde_json::Value;

use super::dynamodb_action::{attribute_value, dynamodb_client};

/// The shape of the action this engine names in a rule-failure report, as the model names it.
pub const FAILED_ACTION: &str = "DynamoDBAction";

/// The attribute a message is written under when the action names no `payloadField`: AWS IoT
/// writes the action payload under this name unless the rule customizes it.
pub const DEFAULT_PAYLOAD_FIELD: &str = "payload";

/// What the payload attribute's name carries when the message is no JSON document: its bytes
/// are written under the payload field's name with this suffix, which is how a reader tells a
/// raw payload from the attribute map a document is written as.
pub const RAW_PAYLOAD_SUFFIX: &str = "_raw";

/// The `DynamoKeyType` that writes a key value as a DynamoDB number. The type declares
/// `STRING` and `NUMBER`, and every key that is not a `NUMBER` — including one the action
/// gives no type at all — is written as a string.
const NUMBER_KEY_TYPE: &str = "NUMBER";

/// "The type of operation to be performed" by a `dynamoDB` action for one message, as the
/// resolved `operation` names it.
///
/// Each one is a different call on the item the action's key addresses, and so a different IAM
/// action the rule's role has to grant ([`Operation::iam_action`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// Write the whole item — its key and the message — replacing whatever that key held.
    /// What an action naming no operation does.
    Insert,
    /// Change the item that key addresses, leaving the attributes the message does not carry
    /// in place.
    Update,
    /// Remove the item that key addresses, leaving every other key's item alone.
    Delete,
}

impl Operation {
    /// The operation `resolved` names, or `None` for text that is none of the three the model
    /// admits ("the substitution must result in one of the following: `INSERT`, `UPDATE`, or
    /// `DELETE`"). Compared without regard to case, which is how DynamoDB's own
    /// operation names are written in a rule either way.
    #[must_use]
    pub fn of(resolved: &str) -> Option<Self> {
        let named = resolved.trim();
        if named.eq_ignore_ascii_case("INSERT") {
            Some(Self::Insert)
        } else if named.eq_ignore_ascii_case("UPDATE") {
            Some(Self::Update)
        } else if named.eq_ignore_ascii_case("DELETE") {
            Some(Self::Delete)
        } else {
            None
        }
    }

    /// The IAM action this operation performs on the table the rule names, which is the call
    /// the action's role has to grant for the write to be made: each DynamoDB write "requires
    /// permission for the `dynamodb:<Operation>` action".
    #[must_use]
    pub fn iam_action(self) -> &'static str {
        match self {
            Self::Insert => "dynamodb:PutItem",
            Self::Update => "dynamodb:UpdateItem",
            Self::Delete => "dynamodb:DeleteItem",
        }
    }
}

/// The item one selected message is written as: the KEY the action computes, and the message
/// itself under the action's payload field.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyedItem {
    /// The key attributes the action names, each of the type it declares.
    pub key: HashMap<String, AttributeValue>,
    /// The attribute the message is carried in, which is the whole of what the item holds
    /// beside its key.
    pub payload: HashMap<String, AttributeValue>,
}

/// The attribute one key value is written as: the type the action DECLARES for it, so a
/// `NUMBER` key is written as `N` and every other key — `STRING`, and a key the action gives
/// no type — as `S`.
///
/// The value is the rendered template, so what is written is what the expression was worth for
/// this message; a `NUMBER` key whose value is no number is a key DynamoDB refuses, which is
/// its answer to give rather than this engine's.
#[must_use]
pub fn key_attribute(value: &str, key_type: Option<&str>) -> AttributeValue {
    match key_type {
        Some(declared) if declared.eq_ignore_ascii_case(NUMBER_KEY_TYPE) => {
            AttributeValue::N(value.to_string())
        }
        _ => AttributeValue::S(value.to_string()),
    }
}

/// The attribute the message `message` is carried in, under the payload field `payload_field`.
///
/// A JSON DOCUMENT is written as the map of its own top-level attributes, each of the DynamoDB
/// type its value has ([`attribute_value`]), so the item read back carries the message as a
/// map. Anything else — a payload that is no JSON at all, and a JSON value that is no document
/// — has no attributes to write as a map, so its BYTES are written under the payload field's
/// name suffixed [`RAW_PAYLOAD_SUFFIX`] instead.
#[must_use]
pub fn payload_attribute(payload_field: &str, message: &[u8]) -> (String, AttributeValue) {
    match ::serde_json::from_slice::<Value>(message) {
        Ok(Value::Object(document)) => (
            payload_field.to_string(),
            AttributeValue::M(
                document
                    .iter()
                    .map(|(name, value)| (name.clone(), attribute_value(value)))
                    .collect(),
            ),
        ),
        _ => (
            format!("{payload_field}{RAW_PAYLOAD_SUFFIX}"),
            AttributeValue::B(Blob::new(message.to_vec())),
        ),
    }
}

/// Perform `operation` on the item `item` of the table `table_name`.
///
/// `Err` is why nothing was written, worded by whatever refused it — DynamoDB's own message,
/// which is what the rule's `errorAction` reports.
pub async fn write(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    table_name: &str,
    operation: Operation,
    item: &KeyedItem,
) -> Result<(), String> {
    let client = dynamodb_client(ctx, region);
    match operation {
        // The whole item: the key and the payload attribute, which is what the action writes
        // for a message it inserts.
        Operation::Insert => {
            let mut written = item.key.clone();
            written.extend(item.payload.clone());
            client
                .put_item()
                .table_name(table_name)
                .set_item(Some(written))
                .send()
                .await
                .map(|_| ())
                .map_err(|error| super::refusal_of(&error))
        }
        // The payload attribute alone, set on the item that key addresses: an update changes
        // the item rather than replacing it, so the attributes this message does not carry
        // stay as they are.
        Operation::Update => {
            let mut update = client
                .update_item()
                .table_name(table_name)
                .set_key(Some(item.key.clone()));
            let mut assignments: Vec<String> = Vec::new();
            for (index, (name, value)) in item.payload.iter().enumerate() {
                // The payload field is a name a rule chooses, so it is reached through
                // `ExpressionAttributeNames` — "to prevent special characters in an attribute
                // name from being misinterpreted in an expression" — rather than written into
                // the expression.
                let alias = format!("#p{index}");
                let placeholder = format!(":p{index}");
                assignments.push(format!("{alias} = {placeholder}"));
                update = update
                    .expression_attribute_names(alias, name.clone())
                    .expression_attribute_values(placeholder, value.clone());
            }
            update
                .update_expression(format!("SET {}", assignments.join(", ")))
                .send()
                .await
                .map(|_| ())
                .map_err(|error| super::refusal_of(&error))
        }
        // The key alone: a delete removes the item that key addresses and nothing else, so
        // items under other keys stay in the table.
        Operation::Delete => client
            .delete_item()
            .table_name(table_name)
            .set_key(Some(item.key.clone()))
            .send()
            .await
            .map(|_| ())
            .map_err(|error| super::refusal_of(&error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the operation a rule names is the one of the three the model admits that its
    /// resolved text names, whatever its casing and surrounding space, and nothing else is an
    /// operation at all.
    #[test]
    fn the_resolved_operation_names_one_of_the_three_the_model_admits() {
        // The rows differ along what the rule generalises over: which of the three is named,
        // the casing, surrounding space, and text that names none of them (including the
        // DynamoDB call names a rule might be written with by mistake).
        let rows: &[(&str, &str, Option<Operation>)] = &[
            ("INSERT", "INSERT", Some(Operation::Insert)),
            ("UPDATE", "UPDATE", Some(Operation::Update)),
            ("DELETE", "DELETE", Some(Operation::Delete)),
            ("lower case", "insert", Some(Operation::Insert)),
            ("mixed case", "Delete", Some(Operation::Delete)),
            ("surrounded by space", " UPDATE ", Some(Operation::Update)),
            ("the API call's own name", "PutItem", None),
            ("the empty text", "", None),
            ("a word that names no operation", "REMOVE", None),
        ];
        for (case, resolved, expected) in rows {
            let actual = Operation::of(resolved);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?} for {resolved:?}, got {actual:?}"
            );
        }
    }

    /// RULE: each operation performs its own DynamoDB call, which is the call the action's
    /// role has to grant.
    #[test]
    fn each_operation_performs_its_own_call() {
        for (case, operation, expected) in [
            ("an insert", Operation::Insert, "dynamodb:PutItem"),
            ("an update", Operation::Update, "dynamodb:UpdateItem"),
            ("a delete", Operation::Delete, "dynamodb:DeleteItem"),
        ] {
            let actual = operation.iam_action();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a key value is written as the DynamoDB type the action declares for it — `N` for
    /// `NUMBER`, `S` for `STRING` and for a key the action gives no type — and the value
    /// written is the rendered one as it stands.
    #[test]
    fn a_key_value_is_written_as_the_type_the_action_declares() {
        // The rows differ along the declared type (both values of `DynamoKeyType`, either
        // casing, a type the model does not declare, and none at all) and along the form of
        // the value itself (text, digits, a fraction).
        let rows: &[(&str, &str, Option<&str>, AttributeValue)] = &[
            (
                "a string key",
                "meter-json",
                Some("STRING"),
                AttributeValue::S("meter-json".to_string()),
            ),
            (
                "a number key",
                "1700000000000",
                Some("NUMBER"),
                AttributeValue::N("1700000000000".to_string()),
            ),
            (
                "a fractional number key",
                "0.25",
                Some("NUMBER"),
                AttributeValue::N("0.25".to_string()),
            ),
            (
                "a number key named in another casing",
                "7",
                Some("number"),
                AttributeValue::N("7".to_string()),
            ),
            (
                "a key the action gives no type",
                "device-1",
                None,
                AttributeValue::S("device-1".to_string()),
            ),
            (
                "a type the model does not declare",
                "42",
                Some("BINARY"),
                AttributeValue::S("42".to_string()),
            ),
        ];
        for (case, value, key_type, expected) in rows {
            let actual = key_attribute(value, *key_type);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a JSON document is carried under the payload field as the map of its attributes;
    /// anything else is carried as its bytes under that field's name suffixed `_raw`.
    #[test]
    fn the_message_is_carried_under_the_payload_field_it_names() {
        let document = r#"{"celsius":21,"unit":"C"}"#;
        let (name, value) = payload_attribute("state", document.as_bytes());
        assert_eq!(
            name, "state",
            "case \"a JSON document\": expected the payload field itself, got {name:?}"
        );
        assert_eq!(
            value,
            AttributeValue::M(
                [
                    ("celsius".to_string(), AttributeValue::N("21".to_string())),
                    ("unit".to_string(), AttributeValue::S("C".to_string())),
                ]
                .into_iter()
                .collect()
            ),
            "case \"a JSON document\": expected the message as a map, got {value:?}"
        );

        // The rows differ along what makes a payload no document: no JSON at all, and JSON
        // values that are not objects.
        for (case, payload) in [
            ("no JSON at all", "not a document"),
            ("a JSON array", "[1,2]"),
            ("a bare JSON number", "42"),
        ] {
            let (name, value) = payload_attribute("state", payload.as_bytes());
            assert_eq!(
                name, "state_raw",
                "case {case:?}: expected the raw payload field, got {name:?}"
            );
            assert_eq!(
                value,
                AttributeValue::B(Blob::new(payload.as_bytes().to_vec())),
                "case {case:?}: expected the payload's own bytes, got {value:?}"
            );
        }
    }
}
