// SPDX-License-Identifier: CC0-1.0

//! What a TRANSACTION whose `TransactItems` list is past the 100-action cap is refused
//! with, driven end to end.
//!
//! RULE under test: a transactional action list past the `@length` maximum the model declares
//! for it is refused 400 `ValidationException` whose message is the
//! `<N> validation error(s) detected: ` envelope over ONE clause that QUOTES THE REJECTED
//! LIST — in the object form this service's request validator renders a structure value in,
//! every value of it taken from the request as the request sent it — names the member by the
//! path that validator builds, and states the bound that was broken. Nothing the emulator
//! computed about the request reaches the clause: not the element count, not a summary of the
//! collection, no byte total and not the operation that refused it.
//!
//! Both transaction operations declare that bound on the same member
//! (`smithy_query(query="operation", operation="TransactGetItems,TransactWriteItems")`:
//! `TransactItems` is `@required`, and `smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#TransactGetItemList")` and `TransactWriteItemList` are both
//! `@length{min:1,max:100}`), so both state the same member and the same bound, and the
//! members one element may carry are the model's own, in its order — a member the request
//! left out is quoted as the unset field it is.
//!
//! The MINIMUM of the same bound is a different clause, for a reason about the value and not
//! about the member: the empty list has no element to quote, so it states the member by the
//! spelling the API puts on the wire and the bound alone, the form those surfaces state every
//! other bound of their own input in (`tests/all/capped_list_refusal_forms.rs` stands the two
//! ends side by side and `tests/all/collection_cap_constraint_reports.rs` pins both of them).
//!
//! The rows differ along what the rule generalises over: the operation (the transactional
//! read and the transactional write), the ACTION its elements state (`Get`, `Put`, `Delete`,
//! `Update`, `ConditionCheck`, and a list mixing two of them), which optional members those
//! actions carry, how far past the bound the list went (one past it and half again as many),
//! how many tables the actions name, and what the items carry (a bare key, attributes of
//! every datatype a value comes in, substitution tables). The bound itself is driven AT the
//! bound, where the call is served, and one past it.
//!
//! Every call goes over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<Operation>`) through the same `MultiServiceRouter` the
//! emulator's front doors use.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, ok};
// The attribute-value frame is the sibling suite's to state — it pins that rendering over the
// parameters of a PartiQL statement — so this suite quotes a value through it rather than
// keeping a second copy that could drift.
use crate::partiql_transaction_statement_cap::coral_value;
use crate::table_items::create_active_table;
// How much of a rejected collection one clause quotes at most, read from the crate that states
// that ceiling: a rendering that reaches it is quoted as far as it goes, so the rows whose
// actions are wide enough to reach it expect exactly that much of the list.
use service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_RENDERED_VALUE_BYTES;

/// The tables the rows address, each keyed on one string attribute.
const TABLE: &str = "TransactCap";

/// The second table, so a list naming two tables is refused the same way.
const OTHER: &str = "TransactCapOther";

/// That key attribute.
const KEY: &str = "pk";

/// The cap both transactional lists declare.
pub const CAP: usize = 100;

/// The member path the request validator reports either list under (the lowerCamel path that
/// validator builds), which is the path the clause that quotes the list names it by.
pub const MEMBER_PATH: &str = "transactItems";

/// How the rendering writes a member the request left out.
const UNSET: &str = "null";

/// The WHOLE message a `TransactItems` list past the cap earns, on either transaction
/// operation: the envelope over one clause quoting `elements`, naming the member by the
/// validator's path and stating the bound it broke.
///
/// The quoted list is clamped at the ceiling the crate states for a quoted collection, so a
/// list of wide actions is quoted as far as that ceiling goes and no further.
///
/// Shared with the sibling suites that stand this form beside another member's, so the
/// wording is stated once.
pub fn quoted_cap_message(elements: &[String]) -> String {
    let mut quoted = format!("[{}]", elements.join(", "));
    quoted.truncate(MAX_RENDERED_VALUE_BYTES.min(quoted.len()));
    format!(
        "1 validation error detected: Value '{quoted}' at '{MEMBER_PATH}' failed to satisfy \
         constraint: Member must have length less than or equal to {CAP}"
    )
}

/// Whether `stated` is that refusal, asked of its FIXED text alone: the envelope and the open
/// quote, then the list the request sent, then the member and the bound it broke.
///
/// For the sibling suites that drive a list of their own and assert the refusal rather than
/// restate the rendering of every element in it.
pub fn states_the_quoted_cap_refusal(stated: &str) -> bool {
    stated.starts_with("1 validation error detected: Value '[")
        && stated.ends_with(&format!(
            "' at '{MEMBER_PATH}' failed to satisfy constraint: Member must have length less \
             than or equal to {CAP}"
        ))
}

/// A map as the quoted list renders one — an item, a key, or a substitution table:
/// `{<name>=<value>}` with the entries in NAME order, which is the order a submitted map
/// renders in whatever order its JSON arrived in.
fn coral_map(entries: &[(&str, String)]) -> String {
    let mut ordered: Vec<&(&str, String)> = entries.iter().collect();
    ordered.sort_by_key(|(name, _)| *name);
    let rendered: Vec<String> = ordered
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// The members every WRITE action states AFTER the table it names, as the quoted list renders
/// them — the order the model declares them in (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#Put")` gives `Item TableName ConditionExpression
/// ExpressionAttributeNames ExpressionAttributeValues ReturnValuesOnConditionCheckFailure`,
/// and `…#Delete`, `…#Update` and `…#ConditionCheck` declare the same members after the item
/// or key they address), followed by the workload-profile field the service's own request
/// object carries that no member of this model can fill.
fn write_action_tail(
    condition: Option<&str>,
    names: Option<&str>,
    values: Option<&str>,
    returns: Option<&str>,
) -> String {
    format!(
        "conditionExpression={}, expressionAttributeNames={}, expressionAttributeValues={}, \
         returnValuesOnConditionCheckFailure={}, workloadProfileName={UNSET}",
        condition.unwrap_or(UNSET),
        names.unwrap_or(UNSET),
        values.unwrap_or(UNSET),
        returns.unwrap_or(UNSET),
    )
}

/// One element of a transactional WRITE's list as the quoted list renders it: the four
/// members one element may state, in the model's order (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#TransactWriteItem")` gives `ConditionCheck Put Delete
/// Update`), with the one action it states rendered and the other three the unset fields they
/// are.
pub fn coral_write_element(
    check: Option<&str>,
    put: Option<&str>,
    delete: Option<&str>,
    update: Option<&str>,
) -> String {
    format!(
        "TransactWriteItem(conditionCheck={}, put={}, delete={}, update={})",
        check.unwrap_or(UNSET),
        put.unwrap_or(UNSET),
        delete.unwrap_or(UNSET),
        update.unwrap_or(UNSET),
    )
}

/// One `Put` action as the quoted list renders it.
pub fn coral_put(item: &str, table: &str) -> String {
    format!(
        "Put(item={item}, tableName={table}, {})",
        write_action_tail(None, None, None, None)
    )
}

/// One `Delete` action as the quoted list renders it.
fn coral_delete(key: &str, table: &str) -> String {
    format!(
        "Delete(key={key}, tableName={table}, {})",
        write_action_tail(None, None, None, None)
    )
}

/// One `Update` action as the quoted list renders it: the model declares its update
/// expression between the key it addresses and the table it names
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#Update")` gives `Key
/// UpdateExpression TableName …`).
fn coral_update(key: &str, table: &str, expression: &str, values: &str) -> String {
    format!(
        "Update(key={key}, updateExpression={expression}, tableName={table}, {})",
        write_action_tail(None, None, Some(values), None)
    )
}

/// One `ConditionCheck` action as the quoted list renders it.
fn coral_condition_check(key: &str, table: &str, condition: &str, names: &str) -> String {
    format!(
        "ConditionCheck(key={key}, tableName={table}, {})",
        write_action_tail(Some(condition), Some(names), None, None)
    )
}

/// One element of a transactional READ's list as the quoted list renders it: the one member
/// an element of that list states (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#TransactGetItem")` gives `Get`, `@required`) over the
/// members that action declares (`…#Get` gives `Key TableName ProjectionExpression
/// ExpressionAttributeNames`).
pub fn coral_get_element(
    key: &str,
    table: &str,
    projection: Option<&str>,
    names: Option<&str>,
) -> String {
    format!(
        "TransactGetItem(get=Get(key={key}, tableName={table}, projectionExpression={}, \
         expressionAttributeNames={}, workloadProfileName={UNSET}))",
        projection.unwrap_or(UNSET),
        names.unwrap_or(UNSET),
    )
}

/// The key of element `index` of this row's table, as a `Key` map.
fn key(index: usize) -> Value {
    json!({KEY: {"S": format!("k{index}")}})
}

/// That same key as the quoted list renders it.
fn quoted_key(index: usize) -> String {
    coral_map(&[(KEY, coral_value("s", &format!("k{index}")))])
}

/// The table element `index` names: every third one addresses the second table, so a list
/// spanning two tables is driven too.
fn table_of(index: usize) -> &'static str {
    if index.is_multiple_of(3) {
        OTHER
    } else {
        TABLE
    }
}

/// An item carrying the key of `index` and one further attribute.
fn item(index: usize) -> Value {
    json!({
        KEY: {"S": format!("k{index}")},
        "tally": {"N": index.to_string()},
    })
}

/// That same item as the quoted list renders it.
fn quoted_item(index: usize) -> String {
    coral_map(&[
        (KEY, coral_value("s", &format!("k{index}"))),
        ("tally", coral_value("n", &index.to_string())),
    ])
}

/// An item carrying attributes of every datatype a value comes in, so the refusal is driven
/// over every shape a quoted value takes rather than over one string.
fn wide_item(index: usize) -> Value {
    json!({
        KEY: {"S": format!("k{index}")},
        "note": {"S": format!("note {index}")},
        "tally": {"N": index.to_string()},
        "bin": {"B": "YWJj"},
        "flag": {"BOOL": index.is_multiple_of(2)},
        "tags": {"SS": ["a", "b"]},
        "scores": {"NS": ["1", "2"]},
        "blobs": {"BS": ["YWJj", "ZGVm"]},
        "doc": {"M": {"leaf": {"S": "deep"}}},
        "listed": {"L": [{"S": "one"}, {"N": "2"}]},
        "nothing": {"NULL": true},
    })
}

/// That same item as the quoted list renders it: one frame per value, a composite holding the
/// frames of what it carries.
fn quoted_wide_item(index: usize) -> String {
    let flag = if index.is_multiple_of(2) {
        "true"
    } else {
        "false"
    };
    coral_map(&[
        (KEY, coral_value("s", &format!("k{index}"))),
        ("note", coral_value("s", &format!("note {index}"))),
        ("tally", coral_value("n", &index.to_string())),
        ("bin", coral_value("b", "YWJj")),
        ("flag", coral_value("bOOL", flag)),
        ("tags", coral_value("sS", "[a, b]")),
        ("scores", coral_value("nS", "[1, 2]")),
        ("blobs", coral_value("bS", "[YWJj, ZGVm]")),
        (
            "doc",
            coral_value("m", &coral_map(&[("leaf", coral_value("s", "deep"))])),
        ),
        (
            "listed",
            coral_value(
                "l",
                &format!("[{}, {}]", coral_value("s", "one"), coral_value("n", "2")),
            ),
        ),
        ("nothing", coral_value("nULL", "true")),
    ])
}

/// The update expression the update rows state.
const UPDATE_EXPRESSION: &str = "SET tally = :n";

/// The condition the check rows state, and the substitution token it dereferences.
const CONDITION_EXPRESSION: &str = "attribute_not_exists(#n)";

/// The action kinds a row's elements state, each as it builds element `index`.
#[derive(Clone, Copy)]
enum Action {
    Get,
    ProjectedGet,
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
            Self::ProjectedGet => json!({"Get": {
                "TableName": table,
                "Key": key(index),
                "ProjectionExpression": "#n",
                "ExpressionAttributeNames": {"#n": "note"},
            }}),
            Self::Put => json!({"Put": {"TableName": table, "Item": item(index)}}),
            Self::WidePut => json!({"Put": {"TableName": table, "Item": wide_item(index)}}),
            Self::Delete => json!({"Delete": {"TableName": table, "Key": key(index)}}),
            Self::Update => json!({"Update": {
                "TableName": table,
                "Key": key(index),
                "UpdateExpression": UPDATE_EXPRESSION,
                "ExpressionAttributeValues": {":n": {"N": index.to_string()}},
            }}),
            Self::ConditionCheck => json!({"ConditionCheck": {
                "TableName": table,
                "Key": key(index),
                "ConditionExpression": CONDITION_EXPRESSION,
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

    /// That element as the clause quotes it.
    fn quoted(self, index: usize) -> String {
        let table = table_of(index);
        match self {
            Self::Get => coral_get_element(&quoted_key(index), table, None, None),
            Self::ProjectedGet => coral_get_element(
                &quoted_key(index),
                table,
                Some("#n"),
                Some(&coral_map(&[("#n", "note".to_string())])),
            ),
            Self::Put => {
                coral_write_element(None, Some(&coral_put(&quoted_item(index), table)), None, None)
            }
            Self::WidePut => coral_write_element(
                None,
                Some(&coral_put(&quoted_wide_item(index), table)),
                None,
                None,
            ),
            Self::Delete => coral_write_element(
                None,
                None,
                Some(&coral_delete(&quoted_key(index), table)),
                None,
            ),
            Self::Update => coral_write_element(
                None,
                None,
                None,
                Some(&coral_update(
                    &quoted_key(index),
                    table,
                    UPDATE_EXPRESSION,
                    &coral_map(&[(":n", coral_value("n", &index.to_string()))]),
                )),
            ),
            Self::ConditionCheck => coral_write_element(
                Some(&coral_condition_check(
                    &quoted_key(index),
                    table,
                    CONDITION_EXPRESSION,
                    &coral_map(&[("#n", "note".to_string())]),
                )),
                None,
                None,
                None,
            ),
            Self::PutAndDelete => {
                if index.is_multiple_of(2) {
                    Self::Put.quoted(index)
                } else {
                    Self::Delete.quoted(index)
                }
            }
        }
    }

    /// `count` elements of this kind.
    fn elements(self, count: usize) -> Vec<Value> {
        (0..count).map(|index| self.element(index)).collect()
    }

    /// The whole message a list of `count` elements of this kind earns.
    fn expected_message(self, count: usize) -> String {
        let quoted: Vec<String> = (0..count).map(|index| self.quoted(index)).collect();
        quoted_cap_message(&quoted)
    }

    /// The operation a list of actions of this kind belongs to.
    fn operation(self) -> &'static str {
        match self {
            Self::Get | Self::ProjectedGet => "TransactGetItems",
            _ => "TransactWriteItems",
        }
    }
}

/// The rows: the case, the action its elements state, and the element count.
fn rows() -> Vec<(String, Action, usize)> {
    let actions: [(&str, Action); 8] = [
        ("gets", Action::Get),
        ("projected gets", Action::ProjectedGet),
        ("puts", Action::Put),
        ("wide puts", Action::WidePut),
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
async fn a_transaction_past_the_action_cap_quotes_the_list_it_rejected() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    for (case, action, count) in rows() {
        let operation = action.operation();
        let (status, answered) = call(
            &router,
            operation,
            json!({"TransactItems": Value::Array(action.elements(count))}),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?} ({operation}): expected 400 ValidationException, got {status} with \
             {answered}"
        );
        let expected = action.expected_message(count);
        let stated = message(&answered);
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected the rejected list quoted back, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn the_clause_states_nothing_the_emulator_counted_about_the_request() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // What the clause quotes is the request's own list and nothing the emulator COUNTED about
    // it: no element count, no summary of the collection, no byte total and not the operation
    // that refused it.
    let withheld = [
        "101 items",
        "150 items",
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
        for leaked in withheld {
            assert!(
                !stated.contains(leaked),
                "case {case:?} ({operation}): the clause must not state {leaked:?}, got {stated:?}"
            );
        }
        assert!(
            states_the_quoted_cap_refusal(&stated),
            "case {case:?} ({operation}): expected the quoted-list cap refusal, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn the_empty_list_at_the_other_end_of_the_bound_quotes_nothing() {
    let router = emulator();

    // There is no element to quote below the minimum, so that end of the bound states the
    // member by the spelling the API puts on the wire and the bound alone.
    for (case, operation) in [
        ("an empty transactional read", "TransactGetItems"),
        ("an empty transactional write", "TransactWriteItems"),
    ] {
        let (status, answered) = call(&router, operation, json!({"TransactItems": []})).await;
        let stated = message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {answered}"
        );
        assert_eq!(
            stated,
            "1 validation error detected: Value at 'TransactItems' failed to satisfy \
             constraint: Member must have length greater than or equal to 1",
            "case {case:?}: expected the minimum's own clause, got {stated:?}"
        );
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
