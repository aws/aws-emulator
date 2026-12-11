// SPDX-License-Identifier: CC0-1.0

//! What a TRANSACTION whose `TransactItems` list is past the 100-action cap is refused
//! with, driven end to end.
//!
//! RULE under test: a list member past the `@length` MAXIMUM the model declares for it is
//! refused 400 `ValidationException` whose message is the framework's constraint envelope
//! over ONE clause that QUOTES THE REJECTED LIST — in the object form this service's request
//! validator renders a structure in, every value of it taken from the request as the request
//! sent it — names the member by the path that validator builds (`transactItems`), and states
//! the bound that was broken. Nothing the emulator computed about the request reaches the
//! clause: not the element count, not the walk's summary of the collection, not the operation
//! that refused it.
//!
//! Both transaction operations declare that bound on the same member
//! (`smithy_query(query="operation", operation="TransactGetItems,TransactWriteItems")`:
//! `TransactItems` is `@required`, and `smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#TransactGetItemList")` and `TransactWriteItemList` are both
//! `@length{min:1,max:100}`), so both quote their own actions back under the same member and
//! the same bound. The EMPTY case is the OTHER end of that bound and keeps the clause that
//! echoes nothing (`tests/all/collection_cap_constraint_reports.rs` pins both ends), exactly
//! as the PartiQL transaction's own statement list does
//! (`tests/all/partiql_transaction_statement_cap.rs`).
//!
//! The members of one action are the model's own, in its order (`smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#TransactGetItem")`, `…#TransactWriteItem`, `…#Get`,
//! `…#ConditionCheck`, `…#Put`, `…#Delete` and `…#Update`), so a member the request left out
//! is quoted as the unset field it is. The rendering is written out HERE rather than read
//! from the crate, so this suite pins the form instead of the crate's own copy of it.
//!
//! The rows differ along what the rule generalises over: the operation (the transactional
//! read and the transactional write), the ACTION its elements state (`Get`, `Put`, `Delete`,
//! `Update`, `ConditionCheck`, and a list mixing two of them), how far past the bound the
//! list went (one past it and half again as many), how many tables the actions name, and what
//! the items carry (a bare key, attributes of several datatypes, a substitution map). The
//! bound itself is driven AT the bound, where the call is served, and one past it.
//!
//! Every call goes over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<Operation>`) through the same `MultiServiceRouter` the
//! emulator's front doors use.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The tables the rows address, each keyed on one string attribute.
const TABLE: &str = "TransactCap";

/// The second table, so a list naming two tables is quoted the same way.
const OTHER: &str = "TransactCapOther";

/// That key attribute.
const KEY: &str = "pk";

/// The cap both transactional lists declare.
const CAP: usize = 100;

/// The member path the request validator reports those lists under.
const MEMBER_PATH: &str = "transactItems";

/// How the rendering writes a field the request left unset.
const UNSET: &str = "null";

/// The field the service's own request objects carry BESIDE the item or key an action
/// addresses: a workload-profile field this model does not declare, which no request this
/// emulator is sent can set, so it renders unset.
const TRAILING_FIELD: &str = "workloadProfileName=null";

/// The most of a rejected collection ONE clause quotes, in bytes — the ceiling this
/// service's renderings are bounded by (64 KiB). A clause quotes the value the request
/// carried, so the quoting is clamped BEFORE it is produced rather than growing with the
/// request.
const QUOTED_CEILING: usize = 64 * 1024;

/// The fields the service's own attribute-value object states, in the order it states them,
/// as the recorded refusals of a quoted list render them — six of them belong to no member
/// this model declares (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#AttributeValue")` gives `S N B SS NS BS M L NULL BOOL`),
/// and they are part of the frame all the same.
const CORAL_FIELDS: [&str; 16] = [
    "s", "n", "b", "iNT", "dECIMAL", "dOUBLE", "sS", "nS", "bS", "iNTSET", "dECIMALSET",
    "dOUBLESET", "m", "l", "nULL", "bOOL",
];

/// One attribute value in that rendering: every field of the frame, with `field` carrying
/// `rendered` and every other one unset.
fn coral_value(field: &str, rendered: &str) -> String {
    let fields: Vec<String> = CORAL_FIELDS
        .iter()
        .map(|declared| {
            if *declared == field {
                format!("{declared}={rendered}")
            } else {
                format!("{declared}={UNSET}")
            }
        })
        .collect();
    format!("AttributeValue({})", fields.join(", "))
}

/// One attribute value of the submitted JSON in that frame: the field its datatype stands in
/// carries the value the request sent, and the composites are walked into.
fn rendered_attribute_value(value: &Value) -> String {
    let Some((datatype, held)) = value
        .as_object()
        .and_then(|members| members.iter().next())
    else {
        panic!("case the rendering: an attribute value states one datatype, got {value}");
    };
    let text = |held: &Value| held.as_str().unwrap_or_default().to_string();
    let (field, rendered) = match datatype.as_str() {
        "S" => ("s", text(held)),
        "N" => ("n", text(held)),
        // A blob renders as the base64 the wire carries it as, which is the value the
        // request sent.
        "B" => ("b", text(held)),
        "BOOL" => ("bOOL", held.to_string()),
        "NULL" => ("nULL", held.to_string()),
        "SS" => ("sS", rendered_text_list(held)),
        "NS" => ("nS", rendered_text_list(held)),
        "BS" => ("bS", rendered_text_list(held)),
        "M" => ("m", rendered_value_map(held)),
        "L" => (
            "l",
            format!(
                "[{}]",
                held.as_array()
                    .map(|values| values
                        .iter()
                        .map(rendered_attribute_value)
                        .collect::<Vec<String>>()
                        .join(", "))
                    .unwrap_or_default()
            ),
        ),
        other => panic!("case the rendering: no row carries the datatype {other:?}"),
    };
    coral_value(field, &rendered)
}

/// One `SS`/`NS` value: the texts the request listed, in the order it listed them.
fn rendered_text_list(held: &Value) -> String {
    let texts: Vec<String> = held
        .as_array()
        .map(|members| {
            members
                .iter()
                .map(|member| member.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    format!("[{}]", texts.join(", "))
}

/// An item, a key or a substitution-value map in that rendering: `{<name>=<the value>}`, the
/// entries in NAME order — a map does not keep the order the request wrote it in.
fn rendered_value_map(entries: &Value) -> String {
    let ordered: BTreeMap<&str, &Value> = entries
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, value)| (name.as_str(), value))
        .collect();
    let members: Vec<String> = ordered
        .into_iter()
        .map(|(name, value)| format!("{name}={}", rendered_attribute_value(value)))
        .collect();
    format!("{{{}}}", members.join(", "))
}

/// The same for a member the request may leave out, which renders as the unset field it is.
fn rendered_optional_value_map(entries: Option<&Value>) -> String {
    entries.map_or_else(|| UNSET.to_string(), rendered_value_map)
}

/// A substitution-NAME map: `{<placeholder>=<name>}` in placeholder order, and the unset
/// field for a member the request left out.
fn rendered_name_map(entries: Option<&Value>) -> String {
    let Some(entries) = entries else {
        return UNSET.to_string();
    };
    let ordered: BTreeMap<&str, &str> = entries
        .as_object()
        .into_iter()
        .flatten()
        .map(|(placeholder, name)| (placeholder.as_str(), name.as_str().unwrap_or_default()))
        .collect();
    let members: Vec<String> = ordered
        .into_iter()
        .map(|(placeholder, name)| format!("{placeholder}={name}"))
        .collect();
    format!("{{{}}}", members.join(", "))
}

/// One text member of an action: the text the request sent, or the unset field where it sent
/// none.
fn rendered_text(member: Option<&Value>) -> String {
    member
        .and_then(Value::as_str)
        .map_or_else(|| UNSET.to_string(), str::to_string)
}

/// The fields every WRITE action carries after the table it names, in the model's order.
fn rendered_action_fields(action: &Value) -> String {
    format!(
        ", conditionExpression={}, expressionAttributeNames={}, expressionAttributeValues={}, \
         returnValuesOnConditionCheckFailure={}, {TRAILING_FIELD}",
        rendered_text(action.get("ConditionExpression")),
        rendered_name_map(action.get("ExpressionAttributeNames")),
        rendered_optional_value_map(action.get("ExpressionAttributeValues")),
        rendered_text(action.get("ReturnValuesOnConditionCheckFailure")),
    )
}

/// One `Get` as the quoted list renders it.
fn rendered_get(get: &Value) -> String {
    format!(
        "Get(key={}, tableName={}, projectionExpression={}, expressionAttributeNames={}, \
         {TRAILING_FIELD})",
        rendered_optional_value_map(get.get("Key")),
        rendered_text(get.get("TableName")),
        rendered_text(get.get("ProjectionExpression")),
        rendered_name_map(get.get("ExpressionAttributeNames")),
    )
}

/// One `ConditionCheck`.
fn rendered_condition_check(check: &Value) -> String {
    format!(
        "ConditionCheck(key={}, tableName={}{})",
        rendered_optional_value_map(check.get("Key")),
        rendered_text(check.get("TableName")),
        rendered_action_fields(check),
    )
}

/// One `Put`.
fn rendered_put(put: &Value) -> String {
    format!(
        "Put(item={}, tableName={}{})",
        rendered_optional_value_map(put.get("Item")),
        rendered_text(put.get("TableName")),
        rendered_action_fields(put),
    )
}

/// One `Delete`.
fn rendered_delete(delete: &Value) -> String {
    format!(
        "Delete(key={}, tableName={}{})",
        rendered_optional_value_map(delete.get("Key")),
        rendered_text(delete.get("TableName")),
        rendered_action_fields(delete),
    )
}

/// One `Update`, whose expression the model declares between the key and the table.
fn rendered_update(update: &Value) -> String {
    format!(
        "Update(key={}, updateExpression={}, tableName={}{})",
        rendered_optional_value_map(update.get("Key")),
        rendered_text(update.get("UpdateExpression")),
        rendered_text(update.get("TableName")),
        rendered_action_fields(update),
    )
}

/// One element of the submitted list as the clause quotes it: the transactional READ's
/// element carries the one action it declares, and the WRITE's element carries all four
/// fields with the one it states rendered and the rest unset.
fn rendered_element(element: &Value) -> String {
    match element.get("Get") {
        Some(get) => format!("TransactGetItem(get={})", rendered_get(get)),
        None => format!(
            "TransactWriteItem(conditionCheck={}, put={}, delete={}, update={})",
            element
                .get("ConditionCheck")
                .map_or_else(|| UNSET.to_string(), rendered_condition_check),
            element
                .get("Put")
                .map_or_else(|| UNSET.to_string(), rendered_put),
            element
                .get("Delete")
                .map_or_else(|| UNSET.to_string(), rendered_delete),
            element
                .get("Update")
                .map_or_else(|| UNSET.to_string(), rendered_update),
        ),
    }
}

/// The submitted list as the clause quotes it: the elements in the order the request listed
/// them.
pub fn rendered_transact_items(elements: &[Value]) -> String {
    let rendered: Vec<String> = elements.iter().map(rendered_element).collect();
    format!("[{}]", rendered.join(", "))
}

/// `rendered` as far as one clause may quote it ([`QUOTED_CEILING`]): a rendering inside the
/// ceiling is quoted whole, and a larger one as far as it goes.
fn clamped(rendered: String) -> String {
    if rendered.len() <= QUOTED_CEILING {
        return rendered;
    }
    let mut end = QUOTED_CEILING;
    while !rendered.is_char_boundary(end) {
        end -= 1;
    }
    rendered[..end].to_string()
}

/// The WHOLE message a `TransactItems` list past the cap earns, on either transaction
/// operation: the envelope over one clause quoting that list, naming the member by the
/// validator's path and stating the bound it broke.
///
/// Shared with the sibling suites that drive the same refusal from their own tables, so the
/// wording is stated once.
pub fn expected_cap_message(elements: &[Value]) -> String {
    format!(
        "1 validation error detected: Value '{}' at '{MEMBER_PATH}' failed to satisfy \
         constraint: Member must have length less than or equal to {CAP}",
        clamped(rendered_transact_items(elements))
    )
}

/// The key of element `index` of this row's table, as a `Key` map.
fn key(index: usize) -> Value {
    json!({KEY: {"S": format!("k{index}")}})
}

/// The table element `index` names: every third one addresses the second table, so a list
/// spanning two tables is quoted by the same clause.
fn table_of(index: usize) -> &'static str {
    if index.is_multiple_of(3) {
        OTHER
    } else {
        TABLE
    }
}

/// An item carrying the key of `index` and one further attribute, so what the elements carry
/// is quoted as the request sent it.
fn item(index: usize) -> Value {
    json!({
        KEY: {"S": format!("k{index}")},
        "tally": {"N": index.to_string()},
    })
}

/// An item carrying attributes of several datatypes — the shapes a quoted item has to render,
/// and far more than one clause may quote of a list past the cap.
fn wide_item(index: usize) -> Value {
    json!({
        KEY: {"S": format!("k{index}")},
        "note": {"S": format!("note {index}")},
        "tally": {"N": index.to_string()},
        "flag": {"BOOL": index.is_multiple_of(2)},
        "tags": {"SS": ["a", "b"]},
        "scores": {"NS": ["1", "2"]},
        "doc": {"M": {"leaf": {"S": "deep"}}},
        "listed": {"L": [{"S": "one"}, {"N": "2"}]},
        "nothing": {"NULL": true},
    })
}

/// The action kinds a row's elements state, each as it builds element `index`.
#[derive(Clone, Copy)]
enum Action {
    Get,
    Put,
    WidePut,
    Delete,
    Update,
    ConditionCheck,
    /// A `Put` at an even position and a `Delete` at an odd one.
    PutAndDelete,
}

impl Action {
    /// Element `index` of a list of this kind.
    fn element(self, index: usize) -> Value {
        let table = table_of(index);
        match self {
            Self::Get => json!({"Get": {"TableName": table, "Key": key(index)}}),
            Self::Put => json!({"Put": {"TableName": table, "Item": item(index)}}),
            Self::WidePut => json!({"Put": {"TableName": table, "Item": wide_item(index)}}),
            Self::Delete => json!({"Delete": {"TableName": table, "Key": key(index)}}),
            Self::Update => json!({"Update": {
                "TableName": table,
                "Key": key(index),
                "UpdateExpression": "SET tally = :n",
                "ExpressionAttributeValues": {":n": {"N": index.to_string()}},
            }}),
            Self::ConditionCheck => json!({"ConditionCheck": {
                "TableName": table,
                "Key": key(index),
                "ConditionExpression": "attribute_not_exists(#n)",
                "ExpressionAttributeNames": {"#n": "note"},
            }}),
            Self::PutAndDelete => {
                if index.is_multiple_of(2) {
                    Self::Put.element(index)
                } else {
                    Self::Delete.element(index)
                }
            }
        }
    }

    /// `count` elements of this kind.
    fn elements(self, count: usize) -> Vec<Value> {
        (0..count).map(|index| self.element(index)).collect()
    }

    /// The operation a list of actions of this kind belongs to.
    fn operation(self) -> &'static str {
        match self {
            Self::Get => "TransactGetItems",
            _ => "TransactWriteItems",
        }
    }
}

/// The rows: the case, the action its elements state, and the element count.
fn rows() -> Vec<(String, Action, usize)> {
    let actions: [(&str, Action); 6] = [
        ("gets", Action::Get),
        ("puts", Action::Put),
        ("deletes", Action::Delete),
        ("updates", Action::Update),
        ("condition checks", Action::ConditionCheck),
        ("puts and deletes", Action::PutAndDelete),
    ];
    let counts = [CAP + 1, CAP + CAP / 2];
    actions
        .into_iter()
        .flat_map(|(named, action)| {
            counts
                .into_iter()
                .map(move |count| (format!("{count} {named}"), action, count))
        })
        .collect()
}

#[tokio::test]
async fn a_transaction_past_the_action_cap_is_refused_quoting_the_list_it_carried() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    for (case, action, count) in rows() {
        let operation = action.operation();
        let elements = action.elements(count);
        let (status, answered) = call(
            &router,
            operation,
            json!({"TransactItems": Value::Array(elements.clone())}),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?} ({operation}): expected 400 ValidationException, got {status} with \
             {answered}"
        );
        let expected = expected_cap_message(&elements);
        let stated = message(&answered);
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected the message {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_list_larger_than_one_clause_may_quote_is_quoted_as_far_as_the_ceiling() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // Items of every datatype a quoted item renders, past the cap: their rendering is far
    // larger than one clause may quote, so the clause states as much of it as the ceiling
    // holds — which is what keeps one request from amplifying into a message of its own
    // choosing.
    let elements = Action::WidePut.elements(CAP + 1);
    let whole = rendered_transact_items(&elements);
    assert!(
        whole.len() > QUOTED_CEILING,
        "case the ceiling: the row must render past the ceiling, got {} bytes",
        whole.len()
    );

    let (status, answered) = call(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": Value::Array(elements)}),
    )
    .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "ValidationException"),
        "case the ceiling: expected 400 ValidationException, got {status} with {answered}"
    );
    let stated = message(&answered);
    let opening = "1 validation error detected: Value '";
    let closing = format!(
        "' at '{MEMBER_PATH}' failed to satisfy constraint: Member must have length less than \
         or equal to {CAP}"
    );
    let quoted = stated
        .strip_prefix(opening)
        .and_then(|tail| tail.strip_suffix(closing.as_str()));
    let Some(quoted) = quoted else {
        panic!("case the ceiling: expected {opening:?} … {closing:?}, got {stated:?}");
    };
    assert!(
        whole.starts_with(quoted),
        "case the ceiling: expected the quoted list to be the rendering of what the request \
         carried, got {quoted:?}"
    );
    assert_eq!(
        quoted.len(),
        QUOTED_CEILING,
        "case the ceiling: expected {QUOTED_CEILING} bytes of the list quoted, got {}",
        quoted.len()
    );
}

#[tokio::test]
async fn the_refusal_states_nothing_the_emulator_computed_about_the_request() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // Nothing the emulator computed about the request may reach the message — not the
    // walk's summary of the collection, not a byte total, not the operation that refused it.
    // What the request CARRIED is quoted, which is the rule the table above pins.
    let computed = [
        " items",
        " entries",
        " bytes",
        "emulator",
        "TransactGetItems",
        "TransactWriteItems",
    ];
    for (case, action, count) in rows() {
        let operation = action.operation();
        let (_, answered) = call(
            &router,
            operation,
            json!({"TransactItems": Value::Array(action.elements(count))}),
        )
        .await;
        let stated = message(&answered);
        for leaked in computed {
            assert!(
                !stated.contains(leaked),
                "case {case:?} ({operation}): the clause must not state {leaked:?}, got {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_refused_transaction_writes_nothing_and_the_list_at_the_cap_is_applied() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // One past the cap: refused, and no item of either table was written.
    let (status, answered) = call(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": Value::Array(Action::Put.elements(CAP + 1))}),
    )
    .await;
    assert_eq!(
        status, 400,
        "a list past the cap is refused, got {status} with {answered}"
    );
    for table in [TABLE, OTHER] {
        let scanned = ok(
            &router,
            "Scan",
            json!({"TableName": table, "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            scanned["Count"], json!(0),
            "the refused transaction must write nothing to {table}, got {scanned}"
        );
    }

    // AT the cap the transaction is served and applied in full, which is what makes the
    // rows above about the bound and not an off-by-one.
    ok(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": Value::Array(Action::Put.elements(CAP))}),
    )
    .await;
    let mut written = 0_i64;
    for table in [TABLE, OTHER] {
        let scanned = ok(
            &router,
            "Scan",
            json!({"TableName": table, "ConsistentRead": true}),
        )
        .await;
        written += scanned["Count"].as_i64().unwrap_or_default();
    }
    assert_eq!(
        written,
        i64::try_from(CAP).unwrap_or_default(),
        "a transaction at the cap must apply every one of its actions, got {written} items"
    );

    // And the transactional READ at the cap is served too, over the items just written.
    let read = ok(
        &router,
        "TransactGetItems",
        json!({"TransactItems": Value::Array(Action::Get.elements(CAP))}),
    )
    .await;
    assert_eq!(
        read["Responses"].as_array().map(Vec::len),
        Some(CAP),
        "a read transaction at the cap reports one ItemResponse per element, got {read}"
    );
}
