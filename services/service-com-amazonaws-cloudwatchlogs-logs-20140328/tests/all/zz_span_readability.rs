// SPDX-License-Identifier: CC0-1.0

//! The agent SPANS a group holds are readable through Logs Insights, whichever way a client
//! asks for them.
//!
//! The rule under test: **a JSON log event this service ingested is readable by every form a
//! client confirms its ingestion with — a full-text match on `@message`, a regular expression
//! over it, the dotted field the JSON object's own keys are discovered under, and an aggregate
//! over that field — so a query over the group a client has just written to answers the records
//! it wrote rather than an empty result set.** A client that writes agent traces and then waits
//! for a query to return them before pointing a consumer at the group (an AgentCore batch
//! evaluation reads exactly such a group) waits forever when any one of those forms answers
//! nothing.
//!
//! The rows are the query forms themselves, over one ingested session of OpenTelemetry GenAI
//! spans: an `invoke_agent` span carrying what the task was given, and the `execute_tool` spans
//! of the tools it called. Every row drives `StartQuery`/`GetQueryResults` the way a client
//! does, and the completion of the query is POLLED for rather than slept on.

use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{now_ms, Logs};

/// How long a case waits for a started query to complete, and how often it looks again:
/// generous on purpose, so a loaded host cannot fail a row.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The rows `query` answers over `group` in the window `start..=end`, once the query completes.
async fn results_of(logs: &Logs, query: &str, start: i64, end: i64, group: &str) -> Vec<Value> {
    let started = logs
        .ok(
            "StartQuery",
            &json!({
                "logGroupName": group,
                "startTime": start,
                "endTime": end,
                "queryString": query,
            }),
        )
        .await;
    let id = started["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {query:?}: StartQuery answers a queryId, got {started}"))
        .to_string();
    let giving_up_at = std::time::Instant::now() + COMPLETION_DEADLINE;
    loop {
        let read = logs.ok("GetQueryResults", &json!({"queryId": id})).await;
        if read["status"].as_str() == Some("Complete") {
            return read["results"].as_array().cloned().unwrap_or_default();
        }
        assert!(
            std::time::Instant::now() < giving_up_at,
            "case {query:?}: expected the query to complete, got {read}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One agent span as a trace record of the group, with `extra` attributes beside the session it
/// belongs to.
fn span(name: &str, extra: Value) -> String {
    let mut attributes = json!({"session.id": "sess-1"});
    if let (Value::Object(into), Value::Object(more)) = (&mut attributes, extra) {
        into.extend(more);
    }
    json!({
        "name": name,
        "traceId": "4bf92f3577b34da6a3ce929d0e0e4736",
        "resource": {"attributes": {"service.name": "checkout-agent"}},
        "attributes": attributes,
    })
    .to_string()
}

#[tokio::test]
async fn ingested_agent_spans_are_readable_through_insights() {
    let logs = Logs::new();
    let group = "/acme/agent-traces";
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": "spans"}),
    )
    .await;
    let at = now_ms();
    let events = vec![
        json!({
            "timestamp": at,
            "message": span("invoke_agent", json!({"gen_ai.task.input": "where is my order"})),
        }),
        json!({
            "timestamp": at + 1,
            "message": span("execute_tool", json!({"gen_ai.tool.name": "search"})),
        }),
        json!({
            "timestamp": at + 2,
            "message": span("execute_tool", json!({"gen_ai.tool.name": "checkout"})),
        }),
    ];
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": group,
            "logStreamName": "spans",
            "logEvents": events,
        }),
    )
    .await;

    // The window `StartQuery` documents in epoch SECONDS, wide enough to hold the ingestion.
    let from = at / 1_000 - 3_600;
    let until = at / 1_000 + 60;
    // (the query form, how many rows it must answer): the forms a client confirms its ingestion
    // with, each over the session it just wrote — and, for each filtering form, the same filter
    // over a session NOTHING was written for, which must answer no row at all, so a reading that
    // ignored the filter and answered everything cannot pass a row.
    let rows: [(&str, usize); 9] = [
        (
            "fields @timestamp, @message | filter @message like \"sess-1\" | sort @timestamp asc \
             | limit 50",
            3,
        ),
        (
            "fields @timestamp, @message | filter @message like \"sess-9\" | limit 50",
            0,
        ),
        (
            "fields @timestamp, @message | filter @message like /sess-1/ | limit 50",
            3,
        ),
        (
            "fields @timestamp, @message | filter @message like /sess-9/ | limit 50",
            0,
        ),
        ("fields @timestamp, @message | limit 50", 3),
        (
            "fields @timestamp, @message | filter attributes.`session.id` = \"sess-1\" | limit 50",
            3,
        ),
        (
            "fields @timestamp, @message | filter attributes.`session.id` = \"sess-9\" | limit 50",
            0,
        ),
        (
            "fields @timestamp, @message | filter `attributes.session.id` = \"sess-1\" | limit 50",
            3,
        ),
        // One aggregate over the same discovered field: the session's own span count.
        ("stats count(*) as spans by attributes.session.id", 1),
    ];
    for (query, expected) in rows {
        let answered = results_of(&logs, query, from, until, group).await;
        assert_eq!(
            answered.len(),
            expected,
            "case {query:?}: expected {expected} row(s) for the ingested spans, got {answered:?}"
        );
    }

    // The field the records are discovered under carries the session it names, so what a client
    // reads back is the span it wrote rather than a row that merely exists.
    let selected = results_of(
        &logs,
        "fields @timestamp, attributes.session.id, attributes.`service.name` \
         | filter attributes.`session.id` = \"sess-1\" | limit 50",
        from,
        until,
        group,
    )
    .await;
    assert_eq!(
        selected.len(),
        3,
        "case the discovered fields: expected one row per ingested span, got {selected:?}"
    );
    for row in &selected {
        let stated = |field: &str| {
            row.as_array()
                .into_iter()
                .flatten()
                .find(|cell| cell["field"].as_str() == Some(field))
                .and_then(|cell| cell["value"].as_str())
                .unwrap_or_default()
                .to_string()
        };
        assert_eq!(
            (
                stated("attributes.session.id"),
                stated("attributes.service.name"),
            ),
            ("sess-1".to_string(), String::new()),
            "case the discovered fields: expected the row to carry the session the span names, \
             and no service attribute the span does not state on itself, got {row}"
        );
    }
}
