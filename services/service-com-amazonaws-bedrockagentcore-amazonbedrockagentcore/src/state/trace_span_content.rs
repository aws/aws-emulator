// SPDX-License-Identifier: CC0-1.0

//! WHAT ONE SPAN OF AGENT TRACES RECORDED: what reached it, what it answered and the tool it
//! called, read out of a trace record however that record carries them.
//!
//! WHY THIS EXISTS. Three readings of this crate are of the same thing — a batch evaluation
//! measures a session by what its spans recorded ([`super::batch_evaluation_scoring`]), a dataset
//! generation writes its examples from what they recorded
//! ([`super::dataset_generation_run`]), and an on-demand evaluation decides whether a submitted
//! span carries its log event at all (`crate::ops::evaluate`) — so WHERE that content sits in a
//! span is settled here once, and a span cannot be read one way by one plane and another way by
//! the next.
//!
//! WHERE THE CONTENT SITS. The instrumentations an agent's traces come from carry one
//! interaction's content in either of two places, and an exporter writes whichever its
//! instrumentation emitted:
//!
//! * as an ATTRIBUTE of the span, named by one of the two conventions ([`REQUEST_ATTRIBUTES`],
//!   [`RESPONSE_ATTRIBUTES`], [`TOOL_NAME_ATTRIBUTES`]) — plainly (`{"gen_ai.prompt": "…"}`), as
//!   an OTLP `{key, value}` entry, and with a value that is text, an OTLP typed value
//!   (`{"stringValue": "…"}`) or a structure (the list of chat messages an input-messages
//!   attribute holds);
//! * as a LOG RECORD attached to the span ([`EVENT_MEMBERS`]), which is what the GenAI
//!   conventions emit message content as: one record per message, named for the half it is of
//!   ([`REQUEST_EVENT_NAMES`], [`RESPONSE_EVENT_NAMES`]) and carrying its content in its body or
//!   in its own attributes.
//!
//! A span that records a prompt as a log record and a span that records it as an attribute
//! recorded the same prompt, so both are read: reading only one of the two forms makes the other
//! one's spans look as though nothing happened inside them.
//!
//! The reading is BOUNDED at every turn, because a caller writes the records: at most
//! [`MAX_SPAN_LOG_RECORDS`] log records of one span, [`MAX_RECORD_ATTRIBUTES`] attributes of one
//! record, and [`MAX_VALUE_LEAVES`] pieces of text out of one value, nested at most
//! [`MAX_VALUE_DEPTH`] deep.

use ::serde_json::{Map, Value};

/// The attributes carrying the name of the tool a span invoked: `gen_ai.tool.name` from the
/// OpenTelemetry GenAI conventions and `tool.name` from the OpenInference ones. A span carrying
/// one records a tool call.
pub const TOOL_NAME_ATTRIBUTES: [&str; 2] = ["gen_ai.tool.name", "tool.name"];

/// The attributes carrying the text a span ANSWERED with, in the spellings of the same two
/// conventions — `gen_ai.task.output` among them, the spelling an agent span records the answer of
/// the TASK it ran under, which is what an `invoke_agent` span of a session carries.
pub const RESPONSE_ATTRIBUTES: [&str; 7] = [
    "gen_ai.completion",
    "gen_ai.output.messages",
    "gen_ai.content.completion",
    "gen_ai.task.output",
    "output.value",
    "llm.output_messages",
    "llm.completions",
];

/// The attributes carrying what a span was GIVEN, in the spellings of the same two conventions —
/// `gen_ai.task.input` among them, the request half of the same agent span.
pub const REQUEST_ATTRIBUTES: [&str; 7] = [
    "gen_ai.prompt",
    "gen_ai.input.messages",
    "gen_ai.content.prompt",
    "gen_ai.task.input",
    "input.value",
    "llm.input_messages",
    "llm.prompts",
];

/// The members a span states the LOG RECORDS attached to it under: OpenTelemetry's `events`, and
/// the two spellings an exporter that carries a span's log events beside it writes.
pub const EVENT_MEMBERS: [&str; 3] = ["events", "logs", "logEvents"];

/// The members one log record states its own name under.
pub const EVENT_NAME_MEMBERS: [&str; 3] = ["name", "eventName", "event.name"];

/// The members one log record states its content under, beside its attributes.
pub const EVENT_BODY_MEMBERS: [&str; 2] = ["body", "content"];

/// The log-record names the GenAI conventions emit what a span was GIVEN under: the messages of
/// the conversation that reached it.
pub const REQUEST_EVENT_NAMES: [&str; 5] = [
    "gen_ai.user.message",
    "gen_ai.system.message",
    "gen_ai.tool.message",
    "gen_ai.prompt",
    "gen_ai.content.prompt",
];

/// The log-record names the same conventions emit what a span ANSWERED under.
pub const RESPONSE_EVENT_NAMES: [&str; 4] = [
    "gen_ai.choice",
    "gen_ai.assistant.message",
    "gen_ai.completion",
    "gen_ai.content.completion",
];

/// The member a span and a log record alike state their attributes under.
const ATTRIBUTES_MEMBER: &str = "attributes";

/// How many log records attached to ONE span are read. An EMULATOR bound: a caller chooses how
/// many it attaches, and this is well above the handful of message records one interaction emits.
pub const MAX_SPAN_LOG_RECORDS: usize = 64;

/// How many attributes of ONE log record are read, for the same reason.
pub const MAX_RECORD_ATTRIBUTES: usize = 64;

/// How deeply one attribute VALUE is read for the text it holds. An EMULATOR bound, set well
/// above the two levels an OTLP typed value and a chat-message list take.
pub const MAX_VALUE_DEPTH: usize = 8;

/// How many pieces of text one attribute value contributes, for the same reason.
pub const MAX_VALUE_LEAVES: usize = 256;

/// What one span of agent traces recorded of the interaction it spans. A span that recorded none
/// of the three carries none of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordedSpanContent {
    /// What reached the span: the prompt, the input messages, the conversation so far.
    pub request: Option<String>,
    /// What it answered with.
    pub response: Option<String>,
    /// The tool it invoked, by name.
    pub tool: Option<String>,
}

impl RecordedSpanContent {
    /// Whether the span records anything of what happened inside it.
    #[must_use]
    pub fn records_anything(&self) -> bool {
        self.request.is_some() || self.response.is_some() || self.tool.is_some()
    }
}

/// What `document` — one trace record, read as the JSON document it is — RECORDED.
///
/// Both forms are read (see this module's header): the span's own attributes first, then the log
/// records attached to it, each adding what it carries to the half its name says it is of. A
/// record whose name says neither half is a record of something else that happened inside the
/// span and adds to neither.
#[must_use]
pub fn recorded_span_content(document: &Value) -> RecordedSpanContent {
    let mut content = RecordedSpanContent {
        request: super::span_attribute_text(document, &REQUEST_ATTRIBUTES),
        response: super::span_attribute_text(document, &RESPONSE_ATTRIBUTES),
        tool: super::span_attribute_text(document, &TOOL_NAME_ATTRIBUTES),
    };
    for record in log_records(document) {
        let Some(text) = record.text else {
            continue;
        };
        let name = record.name.unwrap_or_default();
        let half = if names_one_of(&name, &REQUEST_EVENT_NAMES) {
            &mut content.request
        } else if names_one_of(&name, &RESPONSE_EVENT_NAMES) {
            &mut content.response
        } else {
            continue;
        };
        match half {
            Some(held) => {
                held.push(' ');
                held.push_str(&text);
            }
            None => *half = Some(text),
        }
    }
    content
}

/// Whether a log record's stated name is one of `names`. An exporter chooses the case it writes a
/// record's name in, so the comparison ignores it; the name itself has to match, since it is what
/// says which half of the interaction the record carries.
fn names_one_of(stated: &str, names: &[&str]) -> bool {
    names.iter().any(|name| stated.eq_ignore_ascii_case(name))
}

/// One log record attached to a span: the name it states, and the content it carries.
#[derive(Debug)]
struct SpanLogRecord {
    name: Option<String>,
    text: Option<String>,
}

/// The log records attached to the span `document` describes, wherever the trace encoding nests
/// the span itself ([`EVENT_MEMBERS`]), each with the name it states and the content it carries.
fn log_records(document: &Value) -> Vec<SpanLogRecord> {
    let mut records: Vec<SpanLogRecord> = Vec::new();
    collect_records(document, super::MAX_SPAN_DEPTH, &mut records);
    records
}

/// The bounded walk behind [`log_records`].
fn collect_records(document: &Value, depth: usize, records: &mut Vec<SpanLogRecord>) {
    if depth == 0 || records.len() >= MAX_SPAN_LOG_RECORDS {
        return;
    }
    match document {
        Value::Object(members) => {
            for (name, held) in members {
                if EVENT_MEMBERS.iter().any(|member| member == name) {
                    if let Value::Array(entries) = held {
                        for entry in entries {
                            if records.len() >= MAX_SPAN_LOG_RECORDS {
                                return;
                            }
                            if let Some(record) = read_record(entry) {
                                records.push(record);
                            }
                        }
                    }
                    continue;
                }
                collect_records(held, depth.saturating_sub(1), records);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_records(item, depth.saturating_sub(1), records);
            }
        }
        _ => {}
    }
}

/// One attached log record as it is read: its name, and the content of its body or — for a record
/// that states its content as attributes of its own — of those attributes.
fn read_record(entry: &Value) -> Option<SpanLogRecord> {
    let members = entry.as_object()?;
    let name = EVENT_NAME_MEMBERS
        .iter()
        .find_map(|member| members.get(*member).and_then(Value::as_str))
        .map(ToString::to_string);
    let text = EVENT_BODY_MEMBERS
        .iter()
        .find_map(|member| members.get(*member).and_then(attribute_leaf_text))
        .or_else(|| record_attribute_text(members))
        .filter(|text| !text.trim().is_empty());
    Some(SpanLogRecord { name, text })
}

/// The content one log record states as ATTRIBUTES of its own, as one text: the values of the
/// attributes it carries, in both the OTLP `{key, value}` form and the plain object form.
fn record_attribute_text(members: &Map<String, Value>) -> Option<String> {
    let mut stated: Vec<String> = Vec::new();
    let mut read = |value: Option<&Value>| {
        if let Some(text) = value.and_then(attribute_leaf_text) {
            stated.push(text);
        }
    };
    match members.get(ATTRIBUTES_MEMBER) {
        Some(Value::Array(entries)) => {
            for entry in entries.iter().take(MAX_RECORD_ATTRIBUTES) {
                let Some(entry) = entry.as_object() else {
                    continue;
                };
                match entry.contains_key("key") {
                    true => read(entry.get("value")),
                    false => entry.values().for_each(|value| read(Some(value))),
                }
            }
        }
        Some(Value::Object(stated_members)) => {
            for value in stated_members.values().take(MAX_RECORD_ATTRIBUTES) {
                read(Some(value));
            }
        }
        _ => {}
    }
    (!stated.is_empty()).then(|| stated.join(" "))
}

/// The text one attribute value holds, whatever form it is in: a text as itself, an OTLP typed
/// value (`{"stringValue": "…"}`) as the text it wraps, and a structure (a list of chat messages)
/// as the text of its leaves, joined by a space.
///
/// This is what a span's CONTENT is read with, as against the identity attributes a span is
/// placed by ([`super::span_attribute`]), which name one value apiece.
#[must_use]
pub fn attribute_leaf_text(held: &Value) -> Option<String> {
    let mut leaves: Vec<String> = Vec::new();
    collect_leaves(held, MAX_VALUE_DEPTH, &mut leaves);
    (!leaves.is_empty()).then(|| leaves.join(" "))
}

/// The bounded walk behind [`attribute_leaf_text`]. A structure's members are read in name order,
/// which is the order `serde_json` holds them in, so one value is never read two ways.
fn collect_leaves(held: &Value, depth: usize, leaves: &mut Vec<String>) {
    if depth == 0 || leaves.len() >= MAX_VALUE_LEAVES {
        return;
    }
    match held {
        Value::Object(members) => {
            for value in members.values() {
                collect_leaves(value, depth.saturating_sub(1), leaves);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_leaves(item, depth.saturating_sub(1), leaves);
            }
        }
        scalar => {
            if let Some(text) = scalar_text(scalar) {
                leaves.push(text);
            }
        }
    }
}

/// One scalar as the text it states: a string as itself, a number or a boolean as its spelling,
/// and null as nothing. An empty string states nothing.
fn scalar_text(held: &Value) -> Option<String> {
    match held {
        Value::String(value) => (!value.is_empty()).then(|| value.clone()),
        Value::Number(value) => Some(value.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The prompt every row below records, in whichever form that row carries it.
    const PROMPT: &str = "where is my order";

    /// The answer a row records beside it.
    const ANSWER: &str = "it ships on tuesday";

    /// Rule: a span's content is read whichever of the two forms it arrived in, and whichever
    /// shape the value itself has. The rows differ along the form (a plain attribute, an OTLP
    /// `{key, value}` entry, a typed value, a structured value, a log record's body, a log
    /// record's own attributes, a record under another member), along the half it is of, and
    /// along how deeply the trace encoding nests the span.
    ///
    /// A half the row states is the text that half has to CARRY: a structured value holds the
    /// text of every leaf it nests, so the reading of one carries more than the message alone.
    #[test]
    fn a_span_is_read_in_every_form_its_content_arrives_in() {
        // (case, the record, the request text it records, the answer it records)
        type Row = (&'static str, Value, Option<&'static str>, Option<&'static str>);
        let rows: Vec<Row> = vec![
            (
                "a plain attribute object",
                ::serde_json::json!({
                    "attributes": {"session.id": "s", "gen_ai.prompt": PROMPT},
                }),
                Some(PROMPT),
                None,
            ),
            (
                "an OTLP key/value entry with a typed value",
                ::serde_json::json!({"attributes": [
                    {"key": "session.id", "value": {"stringValue": "s"}},
                    {"key": "gen_ai.prompt", "value": {"stringValue": PROMPT}},
                    {"key": "gen_ai.completion", "value": {"stringValue": ANSWER}},
                ]}),
                Some(PROMPT),
                Some(ANSWER),
            ),
            (
                "a structured input-messages attribute",
                ::serde_json::json!({"attributes": {
                    "gen_ai.input.messages": [{"role": "user", "content": PROMPT}],
                }}),
                Some(PROMPT),
                None,
            ),
            (
                "the task attributes of an agent span",
                ::serde_json::json!({"attributes": {
                    "session.id": "s",
                    "gen_ai.task.input": PROMPT,
                    "gen_ai.task.output": ANSWER,
                }}),
                Some(PROMPT),
                Some(ANSWER),
            ),
            (
                "a log record carrying the prompt in its body",
                ::serde_json::json!({
                    "attributes": {"session.id": "s"},
                    "events": [{"name": "gen_ai.user.message", "body": PROMPT}],
                }),
                Some(PROMPT),
                None,
            ),
            (
                "a log record carrying the prompt in its own attributes",
                ::serde_json::json!({
                    "attributes": {"session.id": "s"},
                    "events": [{"name": "gen_ai.user.message", "attributes": {"content": PROMPT}}],
                }),
                Some(PROMPT),
                None,
            ),
            (
                "log records of both halves, under the logs member",
                ::serde_json::json!({
                    "logs": [
                        {"name": "gen_ai.user.message", "body": {"content": PROMPT}},
                        {"name": "gen_ai.choice", "body": {"message": {"content": ANSWER}}},
                    ],
                }),
                Some(PROMPT),
                Some(ANSWER),
            ),
            (
                "a log record of another kind, which states neither half",
                ::serde_json::json!({
                    "events": [{"name": "exception", "body": "retry"}],
                }),
                None,
                None,
            ),
            (
                "a span nested in the OTLP envelope its exporter writes",
                ::serde_json::json!({"resourceSpans": [{
                    "resource": {"attributes": [
                        {"key": "service.name", "value": {"stringValue": "checkout-agent"}},
                    ]},
                    "scopeSpans": [{"spans": [{
                        "name": "invoke_agent",
                        "attributes": [
                            {"key": "session.id", "value": {"stringValue": "s"}},
                            {"key": "gen_ai.prompt", "value": {"stringValue": PROMPT}},
                        ],
                    }]}],
                }]}),
                Some(PROMPT),
                None,
            ),
        ];

        for (case, record, request, response) in rows {
            let content = recorded_span_content(&record);
            for (half, read, carried) in [
                ("request", content.request.as_deref(), request),
                ("answer", content.response.as_deref(), response),
            ] {
                match carried {
                    None => assert_eq!(
                        read, None,
                        "case {case:?}: expected no {half} read, got {read:?}"
                    ),
                    Some(carried) => assert!(
                        read.is_some_and(|read| read.contains(carried)),
                        "case {case:?}: expected the {half} to carry {carried:?}, got {read:?}"
                    ),
                }
            }
            assert_eq!(
                content.records_anything(),
                request.is_some() || response.is_some(),
                "case {case:?}: expected the span to record {:?}, got {content:?}",
                request.is_some() || response.is_some()
            );
        }
    }

    /// Rule: a tool call is read from either convention's attribute, and from nowhere else.
    #[test]
    fn a_tool_call_is_read_from_either_conventions_attribute() {
        // (case, the record, the tool it names)
        let rows: Vec<(&str, Value, Option<&str>)> = vec![
            (
                "the GenAI spelling",
                ::serde_json::json!({"attributes": {"gen_ai.tool.name": "order_lookup"}}),
                Some("order_lookup"),
            ),
            (
                "the OpenInference spelling",
                ::serde_json::json!({"attributes": {"tool.name": "order_lookup"}}),
                Some("order_lookup"),
            ),
            (
                "a span that called no tool",
                ::serde_json::json!({"attributes": {"gen_ai.prompt": PROMPT}}),
                None,
            ),
        ];
        for (case, record, tool) in rows {
            let content = recorded_span_content(&record);
            assert_eq!(
                content.tool.as_deref(),
                tool,
                "case {case:?}: expected the tool {tool:?}, got {content:?}"
            );
        }
    }

    /// Rule: the reading is bounded — a value nested past [`MAX_VALUE_DEPTH`] contributes no
    /// text, and at most [`MAX_VALUE_LEAVES`] pieces of it are read.
    #[test]
    fn the_reading_of_one_value_is_bounded() {
        let mut deep = Value::String(PROMPT.to_string());
        for _ in 0..(MAX_VALUE_DEPTH + 2) {
            deep = ::serde_json::json!([deep]);
        }
        assert_eq!(
            attribute_leaf_text(&deep),
            None,
            "a value nested past the bound must contribute no text, got {deep:?}"
        );

        let wide: Vec<Value> = (0..(MAX_VALUE_LEAVES * 2))
            .map(|at| Value::String(at.to_string()))
            .collect();
        let read = attribute_leaf_text(&Value::Array(wide)).unwrap_or_default();
        let pieces = read.split(' ').count();
        assert!(
            pieces <= MAX_VALUE_LEAVES,
            "expected at most {MAX_VALUE_LEAVES} pieces of text, got {pieces}"
        );
    }
}
