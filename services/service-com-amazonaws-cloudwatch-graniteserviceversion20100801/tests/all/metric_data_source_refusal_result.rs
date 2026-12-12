// SPDX-License-Identifier: CC0-1.0

//! What a `GetMetricData` result looks like when the Lambda DATA SOURCE a `LAMBDA()` call names
//! is one CloudWatch may not invoke.
//!
//! Driven end to end over the wire through the real `MultiServiceRouter` with CloudWatch and AWS
//! Lambda on one engine, so what is asserted is what a client sees on the result of the query
//! that named the connector.
//!
//! The RULE asserted: a `MetricDataResult` that reports a REFUSAL instead of data — `StatusCode`
//! `Forbidden`, no time stamps and no values — carries NO `Label`, because no series was served
//! for a label to be "the human-readable label associated with the data"
//! (`smithy_query(query="shape",shape="MetricDataResult")`) of, and it explains itself through
//! exactly one `MessageData` whose `Code` is that status: "A message returned by the
//! GetMetricData API, including a code and a description […] fails with a code of Forbidden and a
//! value of" the service's access-denied sentence
//! (`smithy_query(query="shape",shape="MessageData")`). So a client can tell a permission failure
//! from a series that simply has no datapoints, and never reads a result labelled with the query's
//! own `Id`.
//!
//! The rows differ along what the rule generalises over: the `Id` the request gave the query,
//! whether the request asked for a `Label` of its own, whether the call stands alone or inside a
//! larger expression, and HOW the invocation comes to be refused (a connector granting the data
//! source nothing at all, and one whose grant is scoped to another account). The GRANTED
//! connector is read in the same request as the control: its result still carries the label its
//! series was served under, so the omission belongs to the refusal and not to every result.

use serde_json::{json, Value};

use crate::lambda_alarm_actions::{emulator_with_lambda, until_active};
use crate::metric_data_source_queries::{base_time, create_connector, grant_data_source, read};

/// The modelled `StatusCode` a refused result carries, and the `Code` of the message it explains
/// itself with: one of the `StatusCode` enum's values
/// (`smithy_query(query="shape",shape="StatusCode")` -> [Complete, InternalError, PartialData,
/// Forbidden]).
const FORBIDDEN: &str = "Forbidden";

/// What AWS says on a result whose data source CloudWatch may not invoke: fixed text in its
/// entirety — it names neither the function, nor the query, nor the account — written here as AWS
/// words it rather than as the crate's own constant.
const ACCESS_DENIED: &str = "Access denied when getting data. Check that the Lambda function \
     exists and it has a policy to authorize your access";

/// The label the connector gives the series it serves, which is what the control query's result
/// is reported under.
const SERVED_LABEL: &str = "connector series";

/// One result of an answer, by the `Id` of the query that asked for it.
fn result_for(body: &Value, id: &str) -> Value {
    body.get("MetricDataResults")
        .and_then(Value::as_array)
        .and_then(|results| {
            results
                .iter()
                .find(|result| result.get("Id").and_then(Value::as_str) == Some(id))
        })
        .cloned()
        .unwrap_or_else(|| panic!("expected a result for the query {id:?}, got {body}"))
}

/// The `(Code, Value)` pairs one result's `Messages` carry, in the order the answer listed them.
fn pairs_of(result: &Value) -> Vec<(String, String)> {
    result
        .get("Messages")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|message| {
            (
                message
                    .get("Code")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                message
                    .get("Value")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// How the connector a row reads comes to refuse CloudWatch's invocation.
#[derive(Debug, Clone, Copy)]
enum Grant {
    /// No resource-based policy at all: the data source is granted nothing.
    Nothing,
    /// The grant AWS has a client scope to the account whose CloudWatch reads the source, naming
    /// ANOTHER account — so the statement is decided, and decided against this read.
    ScopedElsewhere,
}

/// One row: the query it sends, and how its connector refuses the invocation.
#[derive(Debug)]
struct Row {
    /// What the row is called in the assertions it drives.
    case: &'static str,
    /// The `Id` the request gives the query — never a label, whatever it is.
    id: &'static str,
    /// The `Label` the request asks for, when the row asks for one.
    label: Option<&'static str>,
    /// Whether the `LAMBDA()` call stands alone or inside a larger expression.
    wrapped: bool,
    /// Which refused connector the row reads.
    grant: Grant,
}

#[tokio::test]
async fn a_refused_data_source_result_is_unlabelled_and_says_access_was_denied() {
    let emulator = emulator_with_lambda();
    let base = base_time();
    let own_account = ::emulator_server::emulator_account_id().to_string();

    // One connector per way of refusing the invocation, plus the granted one every request reads
    // beside the refused query as its control.
    let ungranted = "refusal-connector-ungranted";
    create_connector(&emulator, "the ungranted connector", ungranted).await;
    until_active(&emulator, "the ungranted connector", ungranted).await;

    let elsewhere = "refusal-connector-scoped-elsewhere";
    create_connector(&emulator, "the connector granted to another account", elsewhere).await;
    grant_data_source(
        &emulator,
        "the connector granted to another account",
        elsewhere,
        Some("210987654321"),
    )
    .await;
    until_active(&emulator, "the connector granted to another account", elsewhere).await;

    let granted = "refusal-connector-granted";
    create_connector(&emulator, "the granted connector", granted).await;
    grant_data_source(
        &emulator,
        "the granted connector",
        granted,
        Some(own_account.as_str()),
    )
    .await;
    until_active(&emulator, "the granted connector", granted).await;

    let rows = [
        Row {
            case: "the call on its own, no label asked for",
            id: "q1",
            label: None,
            wrapped: false,
            grant: Grant::Nothing,
        },
        Row {
            case: "another query id",
            id: "connectorSeries",
            label: None,
            wrapped: false,
            grant: Grant::Nothing,
        },
        Row {
            case: "the request asking for a label of its own",
            id: "q1",
            label: Some("orders per minute"),
            wrapped: false,
            grant: Grant::Nothing,
        },
        Row {
            case: "the call inside a larger expression",
            id: "folded",
            label: None,
            wrapped: true,
            grant: Grant::Nothing,
        },
        Row {
            case: "a grant scoped to another account",
            id: "q1",
            label: None,
            wrapped: false,
            grant: Grant::ScopedElsewhere,
        },
        Row {
            case: "a grant scoped to another account, under another query id",
            id: "scoped",
            label: Some("${PROP('MetricName')}"),
            wrapped: true,
            grant: Grant::ScopedElsewhere,
        },
    ];

    for row in rows {
        let function = match row.grant {
            Grant::Nothing => ungranted,
            Grant::ScopedElsewhere => elsewhere,
        };
        let call = format!("LAMBDA('{function}', 'series')");
        let expression = if row.wrapped {
            format!("SUM({call}) * 2")
        } else {
            call
        };
        let mut query = json!({
            "Id": row.id,
            "Expression": expression,
            "Period": 60,
            "ReturnData": true,
        });
        if let (Some(label), Value::Object(members)) = (row.label, &mut query) {
            members.insert("Label".to_string(), json!(label));
        }
        let control = json!({
            "Id": "served",
            "Expression": format!("LAMBDA('{granted}', 'series')"),
            "Period": 60,
            "ReturnData": true,
        });
        let (status, body) = read(&emulator, base, json!([query, control])).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status} with {body}",
            row.case
        );

        let refused = result_for(&body, row.id);
        assert_eq!(
            refused.get("StatusCode"),
            Some(&json!(FORBIDDEN)),
            "case {:?}: expected the StatusCode {FORBIDDEN:?}, got {refused}",
            row.case
        );
        assert_eq!(
            refused.get("Label"),
            None,
            "case {:?}: a refused result carries no Label, got {:?} in {refused}",
            row.case,
            refused.get("Label")
        );
        for member in ["Timestamps", "Values"] {
            let listed = refused
                .get(member)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            assert!(
                listed.is_empty(),
                "case {:?}: a refused result carries no {member}, got {listed:?} in {refused}",
                row.case
            );
        }
        let found = pairs_of(&refused);
        let expected = vec![(FORBIDDEN.to_string(), ACCESS_DENIED.to_string())];
        assert_eq!(
            found, expected,
            "case {:?}: expected the messages {expected:?}, got {found:?} in {refused}",
            row.case
        );

        // The control query of the SAME request is answered: its result carries the series the
        // connector served and the label it served them under, so what the refusal drops is the
        // refused result's own.
        let served = result_for(&body, "served");
        assert_eq!(
            served.get("StatusCode"),
            Some(&json!("Complete")),
            "case {:?}: expected the control query's StatusCode Complete, got {served}",
            row.case
        );
        assert_eq!(
            served.get("Label"),
            Some(&json!(SERVED_LABEL)),
            "case {:?}: expected the control query's Label {SERVED_LABEL:?}, got {served}",
            row.case
        );
        assert_eq!(
            served.get("Values"),
            Some(&json!([1.0, 2.0])),
            "case {:?}: expected the control query's served series, got {served}",
            row.case
        );

        // A read only reports: the same request answers the same the second time.
        let (again_status, again) = read(&emulator, base, json!([query, control])).await;
        assert_eq!(
            again_status, 200,
            "case {:?}: expected HTTP 200 on the second read, got {again_status} with {again}",
            row.case
        );
        assert_eq!(
            result_for(&again, row.id),
            refused,
            "case {:?}: a read answers the same twice, got {again}",
            row.case
        );
    }
}
