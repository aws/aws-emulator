// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of `GetMetricDataV2`, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test, in six halves:
//!
//! * THE VOCABULARY. The filter keys a request may narrow by, the ones that authorize it, the
//!   dimensions it may aggregate by and the metrics it may ask for are the sets this operation's
//!   own input members publish — so each of the four is checked against the published model this
//!   crate is generated from rather than against a list a case names.
//! * THE WINDOW. The end follows the start and is no later than the call, the range is no longer
//!   than the interval period asked for admits, and the start reaches back no further than the
//!   history this endpoint keeps — each refused in the sentence Amazon Connect states for THAT
//!   rule.
//! * THE INSTANTS. A request names either that window or the instants to report the value AT —
//!   never both, never an interval beside them, and only the metrics that support being reported
//!   at one — and each instant it names is answered with the value at that one timestamp.
//! * THE INTERVALS AND DIMENSIONS. One result per combination of dimension values the CONTACTS of
//!   an interval carry for the request's groupings, narrowed by its filters, with the interval
//!   each result reports: a request about resources that saw no contact is answered with an empty
//!   result list, never with a row of zeroes per resource.
//! * THE VALUES. Each requested metric is reported back exactly as the request named it, with the
//!   value counted off the contacts of that row — the ones that arrived, the ones disconnected
//!   before any agent answered, and how long those waited — every other metric of the catalog is
//!   zero, and a ratio with nothing to divide by carries no value at all.
//! * THE PAGE. `MaxResults` cuts the report into pages with a `NextToken` handed back exactly
//!   while rows remain, and a token issued for a request carrying other parameters names no
//!   position in THIS report.
//!
//! Each suite is driven over a TABLE spanning what its rule generalises over (the window and the
//! period it is asked for, the grouping and the dimension it names, the filter and what it admits,
//! the metric and what it measures), rather than over one recorded call.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::ops::types::SegmentAttributeValue;
use service_com_amazonaws_connect_amazonconnectservice::state::{
    self as connect_state, ChatContactRecord, AUTHORIZING_FILTER_KEYS, CHANNEL_KEY,
    CONTACT_SUBTYPE_SEGMENT_ATTRIBUTE, DEFAULT_INTERVAL_PERIOD, END_TIME_AFTER_START_TIME_MESSAGE,
    FILTER_KEYS, GROUPING_KEYS, HISTORICAL_REACH,
    INTERVAL_WINDOW_MAXIMUM, INVALID_FILTER_LIST_MESSAGE, INVALID_NEXT_TOKEN_MESSAGE, METRIC_NAMES,
    METRICS_PER_REQUEST_MAXIMUM, NOT_EXISTS_COMPARISON, QUEUE_KEY, SHORT_INTERVAL_WINDOW_MAXIMUM,
    SUBTYPE_KEY, TIME_RANGE_EXCEEDS_LIMIT_MESSAGE, TIME_RANGE_NOT_VALID_MESSAGE,
    TOO_MANY_GROUPINGS_V2_MESSAGE,
};

use super::harness::{connect_managed, Answer, Connect};

/// The modelled errors this operation answers.
const INVALID_PARAMETER_SHAPE: &str = "InvalidParameterException";
/// See [`INVALID_PARAMETER_SHAPE`].
const INVALID_REQUEST_SHAPE: &str = "InvalidRequestException";
/// See [`INVALID_PARAMETER_SHAPE`].
const NOT_FOUND_SHAPE: &str = "ResourceNotFoundException";

/// The published model snapshot this crate is generated from, embedded at compile time so the
/// vocabulary below is checked against the model rather than against a copy of it.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-connect-amazonconnectservice.json"
));

/// One chat contact the store is seeded with: the second it arrived, the second its own window
/// closes, and the channel subtype it carries, if any.
type SeededContact = (u64, u64, Option<&'static str>);

/// One row of the dimension table: how a request groups and filters, and the results it must be
/// answered with — each the `Dimensions` map of a result and the contacts that result queued.
type DimensionCase = (&'static str, Value, Value, Vec<(Value, f64)>);

/// One row of the interval table: the period a request asks for, and the interval each of its
/// results reports with the contacts that result queued.
type IntervalCase = (
    &'static str,
    Option<&'static str>,
    Vec<(&'static str, u64, u64, f64)>,
);

/// One row of the window table: the bounds a request asks about, the period it asks for, and the
/// error shape and the sentence the refusal states when the window is one this endpoint cannot
/// report over.
type WindowCase = (
    &'static str,
    u64,
    u64,
    Option<&'static str>,
    Option<(&'static str, String)>,
);

/// Whole seconds since the epoch.
fn epoch_seconds(at: SystemTime) -> u64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs()
}

/// The second the suite is anchored at: every window and every seeded contact below is placed
/// relative to it, so no case depends on when it runs. It is in the past by the time the emulator
/// answers, which is what the window's own rule asks of an `EndTime`.
fn anchor() -> u64 {
    epoch_seconds(SystemTime::now())
}

/// The instant `seconds` since the epoch names.
fn instant(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

/// The contacts every report below is counted off: one that waited ten minutes before its window
/// closed, one that waited five, and one still waiting when the window ends — each with the
/// channel subtype it carries.
fn seeded_contacts(anchor: u64) -> Vec<SeededContact> {
    vec![
        (anchor - 3000, anchor - 2400, Some("connect:Chat")),
        (anchor - 1800, anchor - 1500, None),
        (anchor - 600, anchor + 600, Some("connect:SMS")),
    ]
}

/// One chat contact record: started at `started`, its own window closing at `ends`, carrying
/// `subtype` as its `connect:Subtype` segment attribute when it has one.
fn seeded_chat(id: &str, started: u64, ends: u64, subtype: Option<&str>) -> ChatContactRecord {
    let mut segment_attributes = BTreeMap::new();
    if let Some(subtype) = subtype {
        segment_attributes.insert(
            CONTACT_SUBTYPE_SEGMENT_ATTRIBUTE.to_string(),
            SegmentAttributeValue {
                value_string: Some(subtype.to_string()),
                ..SegmentAttributeValue::default()
            },
        );
    }
    ChatContactRecord {
        id: id.to_string(),
        initial_contact_id: id.to_string(),
        continued_from_contact_id: None,
        related_contact_id: None,
        participant_id: format!("{id}-participant"),
        participant_token: format!("{id}-token"),
        display_name: "Seeded Customer".to_string(),
        // Seeded with no flow of its own: a contact this service recorded no flow for waits in
        // its instance's default queue, which is the queue every report below narrows by.
        contact_flow_id: None,
        attributes: BTreeMap::new(),
        segment_attributes,
        customer_id: None,
        disconnect_on_customer_exit: Vec::new(),
        participant_response_mode: None,
        supported_messaging_content_types: vec!["text/plain".to_string()],
        streaming: Vec::new(),
        client_token: None,
        started_at: instant(started),
        ends_at: instant(ends),
        last_updated_at: instant(started),
        stopped: None,
        media_processing_stopped: false,
        media_processing: None,
    }
}

impl Connect {
    /// `GetMetricDataV2`: `POST /metrics/data`.
    async fn metric_data_v2(&self, body: Value) -> Answer {
        self.send_answer("POST", "/metrics/data", Some(body)).await
    }

    /// Put `contacts` in `instance_id`'s store, replacing whatever it held.
    ///
    /// The contacts a metric is counted off are what `StartChatContact` records, and placing them
    /// at instants of this suite's own choosing is what lets a case assert on contacts the clock
    /// has already moved past without waiting for it.
    fn seed_chat_contacts(&self, instance_id: &str, contacts: &[SeededContact]) {
        let store = connect_state::service_state(self.engine()).expect("the Amazon Connect store");
        let mut state = store.lock();
        let instance = state
            .instances
            .get_mut(instance_id)
            .expect("the created instance");
        instance.chat_contacts.clear();
        for (serial, (started, ends, subtype)) in contacts.iter().enumerate() {
            let id = format!("seeded-contact-{serial}");
            instance
                .chat_contacts
                .insert(id.clone(), seeded_chat(&id, *started, *ends, *subtype));
        }
    }
}

/// A `Metrics` entry naming one metric of the published catalog.
fn metric(name: &str) -> Value {
    json!({ "Name": name })
}

/// A `Filters` entry naming `key` and the values it narrows by.
fn filter(key: &str, values: &[&str]) -> Value {
    json!({ "FilterKey": key, "FilterValues": values })
}

/// A `GetMetricDataV2` body: the window, the filters, the groupings and the metrics, with whatever
/// `extra` members a case adds on top.
fn body(start: u64, end: u64, filters: Value, groupings: Value, metrics: Value) -> Value {
    json!({
        "ResourceArn": "",
        "StartTime": start,
        "EndTime": end,
        "Filters": filters,
        "Groupings": groupings,
        "Metrics": metrics,
    })
}

/// The body above addressed to `resource_arn`.
fn addressed(mut request: Value, resource_arn: &str) -> Value {
    request["ResourceArn"] = json!(resource_arn);
    request
}

/// The results of a report, in the order it reported them.
fn results(answer: &Answer) -> Vec<Value> {
    answer.body["MetricResults"]
        .as_array()
        .unwrap_or_else(|| panic!("MetricResults is always a list, got {}", answer.body))
        .clone()
}

/// The value of the metric `name` in one result row, which is absent for a calculation the row
/// holds no data to perform.
fn value_of_row(row: &Value, name: &str) -> Option<f64> {
    row["Collections"]
        .as_array()?
        .iter()
        .find(|collection| collection["Metric"]["Name"] == json!(name))
        .and_then(|collection| collection["Value"].as_f64())
}

/// The text of a refusal.
fn message(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The documentation the model carries for one member of one shape.
fn member_doc(shape: &str, member: &str) -> String {
    let model: Value = serde_json::from_str(SNAPSHOT).expect("the model snapshot parses");
    model["shapes"][format!("com.amazonaws.connect#{shape}")]["members"][member]["traits"]
        ["smithy.api#documentation"]
        .as_str()
        .unwrap_or_else(|| panic!("the model documents {shape}${member}"))
        .to_string()
}

/// The `<code>` terms of the paragraph that follows `marker` in `doc`: how the published
/// documentation spells a set of keys.
fn code_terms(doc: &str, marker: &str) -> Vec<String> {
    let at = doc
        .find(marker)
        .unwrap_or_else(|| panic!("the published doc states {marker:?}"));
    let tail = &doc[at + marker.len()..];
    let mut rest = &tail[..tail.find("</p>").unwrap_or(tail.len())];
    let mut terms = Vec::new();
    while let Some(open) = rest.find("<code>") {
        rest = &rest[open + "<code>".len()..];
        let close = rest
            .find("</code>")
            .unwrap_or_else(|| panic!("the published doc closes every term of {marker:?}"));
        terms.push(rest[..close].trim().to_string());
        rest = &rest[close + "</code>".len()..];
    }
    terms
}

/// The `<dt>` terms of `doc`: how the published documentation spells the catalog of metrics.
fn described_terms(doc: &str) -> Vec<String> {
    let mut rest = doc;
    let mut terms = Vec::new();
    while let Some(open) = rest.find("<dt>") {
        rest = &rest[open + "<dt>".len()..];
        let close = rest
            .find("</dt>")
            .unwrap_or_else(|| panic!("the published doc closes every term"));
        terms.push(rest[..close].trim().to_string());
        rest = &rest[close + "</dt>".len()..];
    }
    terms
}

/// Terms in ascending order, so a published set and the one this crate carries are compared as
/// sets rather than as two transcriptions of one order.
fn sorted(terms: &[String]) -> Vec<String> {
    let mut sorted = terms.to_vec();
    sorted.sort();
    sorted
}

/// The published set `keys` spells, in the same form.
fn published(keys: &[&str]) -> Vec<String> {
    sorted(
        &keys
            .iter()
            .map(|key| (*key).to_string())
            .collect::<Vec<String>>(),
    )
}

/// RULE: the vocabulary one request may narrow, aggregate and measure by is the set this
/// operation's own input member publishes — every key and every metric of it, not a sample.
#[test]
fn the_published_vocabulary_is_the_one_the_model_documents() {
    let filters = member_doc("GetMetricDataV2Request", "Filters");
    let groupings = member_doc("GetMetricDataV2Request", "Groupings");
    let metrics = member_doc("GetMetricDataV2Request", "Metrics");

    // (case, the set this crate carries, the set the model documents)
    let rows: Vec<(&str, Vec<String>, Vec<String>)> = vec![
        (
            "the filter keys",
            published(FILTER_KEYS),
            sorted(&code_terms(
                &filters,
                "valid filter keys for a <code>GetMetricDataV2</code> request:</p>",
            )),
        ),
        (
            "the filter keys that authorize a request",
            published(AUTHORIZING_FILTER_KEYS),
            sorted(&code_terms(
                &filters,
                "requires at least one of these filters:</p>",
            )),
        ),
        (
            "the grouping keys",
            published(GROUPING_KEYS),
            sorted(&code_terms(&groupings, "Valid grouping keys:")),
        ),
        (
            "the metrics",
            published(METRIC_NAMES),
            sorted(&described_terms(&metrics)),
        ),
    ];
    for (case, carried, documented) in rows {
        assert_eq!(
            carried, documented,
            "case {case:?}: expected the published set, got {carried:?} against {documented:?}"
        );
    }
}

/// RULE: a report is cut into one result per combination of dimension values the contacts of an
/// interval carry for the request's groupings, narrowed by its filters — and a scope no contact
/// falls in is answered with an empty report rather than with a row of zeroes.
#[tokio::test]
async fn the_rows_are_the_dimension_values_contacts_carry() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect
        .create_instance(connect_managed("metric-data-v2-rows"))
        .await;
    let (queue_id, queue_arn) = connect.born_queue(&instance_id).await;
    let anchor = anchor();
    connect.seed_chat_contacts(&instance_id, &seeded_contacts(anchor));
    let queue_filter = json!([filter(QUEUE_KEY, &[queue_id.as_str()])]);

    // (case, filters, groupings, the rows it must answer with: each the Dimensions map and the
    // contacts that row queued)
    let rows: Vec<DimensionCase> = vec![
        (
            "no grouping at all",
            queue_filter.clone(),
            json!([]),
            vec![(Value::Null, 3.0)],
        ),
        (
            "grouped by queue",
            queue_filter.clone(),
            json!([QUEUE_KEY]),
            vec![(json!({ QUEUE_KEY: queue_id }), 3.0)],
        ),
        (
            "grouped by channel",
            queue_filter.clone(),
            json!([CHANNEL_KEY]),
            vec![(json!({ CHANNEL_KEY: "CHAT" }), 3.0)],
        ),
        (
            // Only the contacts carrying a subtype fill a row of this report, so the contact
            // started without one is accounted for by no result of it.
            "grouped by queue and channel subtype",
            queue_filter.clone(),
            json!([QUEUE_KEY, SUBTYPE_KEY]),
            vec![
                (
                    json!({ QUEUE_KEY: queue_id, SUBTYPE_KEY: "connect:Chat" }),
                    1.0,
                ),
                (
                    json!({ QUEUE_KEY: queue_id, SUBTYPE_KEY: "connect:SMS" }),
                    1.0,
                ),
            ],
        ),
        (
            // A dimension no contact of this service carries fills no row.
            "grouped by agent",
            queue_filter.clone(),
            json!(["AGENT"]),
            Vec::new(),
        ),
        (
            "narrowed by the queue's ARN",
            json!([filter(QUEUE_KEY, &[queue_arn.as_str()])]),
            json!([QUEUE_KEY]),
            vec![(json!({ QUEUE_KEY: queue_id }), 3.0)],
        ),
        (
            "narrowed by another queue",
            json!([filter(QUEUE_KEY, &["not-this-queue"])]),
            json!([QUEUE_KEY]),
            Vec::new(),
        ),
        (
            "narrowed by the channel these contacts arrived on",
            json!([
                filter(QUEUE_KEY, &[queue_id.as_str()]),
                filter(CHANNEL_KEY, &["CHAT"]),
            ]),
            json!([QUEUE_KEY]),
            vec![(json!({ QUEUE_KEY: queue_id }), 3.0)],
        ),
        (
            "narrowed by a channel none of them arrived on",
            json!([
                filter(QUEUE_KEY, &[queue_id.as_str()]),
                filter(CHANNEL_KEY, &["VOICE"]),
            ]),
            json!([QUEUE_KEY]),
            Vec::new(),
        ),
        (
            // The one comparison a filter may carry selects the records holding NO value for its
            // key, which is the one contact started without a subtype.
            "narrowed to the contacts carrying no subtype",
            json!([
                filter(QUEUE_KEY, &[queue_id.as_str()]),
                json!({
                    "FilterKey": SUBTYPE_KEY,
                    "StringCondition": { "Comparison": NOT_EXISTS_COMPARISON },
                }),
            ]),
            json!([QUEUE_KEY]),
            vec![(json!({ QUEUE_KEY: queue_id }), 1.0)],
        ),
        (
            // A key the endpoint publishes and no contact of this service carries narrows the
            // report to nothing.
            "narrowed by an AI agent",
            json!([
                filter(QUEUE_KEY, &[queue_id.as_str()]),
                filter("AI_AGENT", &["an-ai-agent"]),
            ]),
            json!([QUEUE_KEY]),
            Vec::new(),
        ),
    ];

    for (case, filters, groupings, expected) in rows {
        let answer = connect
            .metric_data_v2(addressed(
                body(
                    anchor - 3600,
                    anchor,
                    filters,
                    groupings,
                    json!([metric("CONTACTS_QUEUED")]),
                ),
                &instance_arn,
            ))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: got {} {}",
            answer.status, answer.body
        );
        let answered = results(&answer);
        assert_eq!(
            answered.len(),
            expected.len(),
            "case {case:?}: expected {} result(s), got {}",
            expected.len(),
            answer.body
        );
        for (row, (dimensions, queued)) in answered.iter().zip(expected) {
            assert_eq!(
                row["Dimensions"], dimensions,
                "case {case:?}: expected the dimensions {dimensions}, got {row}"
            );
            assert_eq!(
                value_of_row(row, "CONTACTS_QUEUED"),
                Some(queued),
                "case {case:?}: expected {queued} contacts queued, got {row}"
            );
        }
    }
}

/// RULE: the results of a window are cut into one row per interval of the period the request asked
/// for, each reporting the interval it accounts for, and into the one row of the whole window for
/// the period this endpoint applies by default.
#[tokio::test]
async fn the_results_are_cut_into_the_intervals_the_request_asks_for() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect
        .create_instance(connect_managed("metric-data-v2-intervals"))
        .await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;
    let anchor = anchor();
    connect.seed_chat_contacts(&instance_id, &seeded_contacts(anchor));
    let request = |period: Option<&str>| {
        let mut request = addressed(
            body(
                anchor - 3600,
                anchor,
                json!([filter(QUEUE_KEY, &[queue_id.as_str()])]),
                json!([QUEUE_KEY]),
                json!([metric("CONTACTS_QUEUED")]),
            ),
            &instance_arn,
        );
        if let Some(period) = period {
            request["Interval"] = json!({ "IntervalPeriod": period });
        }
        request
    };

    // (case, the period asked for, the interval each row reports with the contacts it queued)
    let rows: Vec<IntervalCase> = vec![
        (
            "no interval at all",
            None,
            vec![("TOTAL", anchor - 3600, anchor, 3.0)],
        ),
        (
            "the whole window",
            Some("TOTAL"),
            vec![("TOTAL", anchor - 3600, anchor, 3.0)],
        ),
        (
            // The hour is cut into two halves: the contact that arrived 50 minutes before the
            // anchor falls in the first, the two later ones in the second.
            "half an hour",
            Some("THIRTY_MIN"),
            vec![
                ("THIRTY_MIN", anchor - 3600, anchor - 1800, 1.0),
                ("THIRTY_MIN", anchor - 1800, anchor, 2.0),
            ],
        ),
    ];

    for (case, period, expected) in rows {
        let answer = connect.metric_data_v2(request(period)).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: got {} {}",
            answer.status, answer.body
        );
        let answered = results(&answer);
        assert_eq!(
            answered.len(),
            expected.len(),
            "case {case:?}: expected {} result(s), got {}",
            expected.len(),
            answer.body
        );
        for (row, (interval, start, end, queued)) in answered.iter().zip(expected) {
            assert_eq!(
                row["MetricInterval"]["Interval"],
                json!(interval),
                "case {case:?}: expected the interval {interval}, got {row}"
            );
            assert_eq!(
                (
                    row["MetricInterval"]["StartTime"].as_f64(),
                    row["MetricInterval"]["EndTime"].as_f64()
                ),
                (Some(start as f64), Some(end as f64)),
                "case {case:?}: expected the interval [{start}, {end}), got {row}"
            );
            assert_eq!(
                value_of_row(row, "CONTACTS_QUEUED"),
                Some(queued),
                "case {case:?}: expected {queued} contacts queued, got {row}"
            );
        }
    }
}

/// RULE: each requested metric is reported back as the request named it, with the value counted
/// off the contacts of that row — arrivals, disconnections and how long those waited — while a
/// metric no record of this service accounts for is zero and a ratio with nothing to divide by
/// carries no value at all.
#[tokio::test]
async fn a_metric_is_worth_what_the_records_account_for() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect
        .create_instance(connect_managed("metric-data-v2-values"))
        .await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;
    let anchor = anchor();
    connect.seed_chat_contacts(&instance_id, &seeded_contacts(anchor));

    // (case, metric, the value the three seeded contacts give it). Two of them were disconnected
    // inside the window after waiting ten and five minutes; the third is still waiting.
    let rows: Vec<(&str, &str, Option<f64>)> = vec![
        ("the contacts queued", "CONTACTS_QUEUED", Some(3.0)),
        ("the contacts created", "CONTACTS_CREATED", Some(3.0)),
        ("the contacts abandoned", "CONTACTS_ABANDONED", Some(2.0)),
        (
            "the contacts disconnected",
            "SUM_CONTACTS_DISCONNECTED",
            Some(2.0),
        ),
        ("how long those waited", "AVG_ABANDON_TIME", Some(450.0)),
        ("the longest of those waits", "MAX_QUEUED_TIME", Some(600.0)),
        (
            "the share of them abandoned",
            "ABANDONMENT_RATE",
            Some(200.0 / 3.0),
        ),
        ("a contact an agent handled", "CONTACTS_HANDLED", Some(0.0)),
        (
            "an AI agent's invocations",
            "AI_AGENT_INVOCATIONS",
            Some(0.0),
        ),
        ("the messages of a chat", "AVG_MESSAGES", Some(0.0)),
        ("how long an agent held one", "AVG_HOLD_TIME", Some(0.0)),
    ];

    let answer = connect
        .metric_data_v2(addressed(
            body(
                anchor - 3600,
                anchor,
                json!([filter(QUEUE_KEY, &[queue_id.as_str()])]),
                json!([QUEUE_KEY]),
                json!(rows
                    .iter()
                    .map(|(_, name, _)| metric(name))
                    .collect::<Vec<Value>>()),
            ),
            &instance_arn,
        ))
        .await;
    assert_eq!(
        answer.status, 200,
        "the report is served: got {} {}",
        answer.status, answer.body
    );
    let answered = results(&answer);
    let row = answered
        .first()
        .unwrap_or_else(|| panic!("one row per queue: got {}", answer.body));
    for (case, name, expected) in rows {
        let value = value_of_row(row, name);
        let matches = match (value, expected) {
            (Some(value), Some(expected)) => (value - expected).abs() < 1e-9,
            (None, None) => true,
            _ => false,
        };
        assert!(
            matches,
            "case {case:?} ({name}): expected {expected:?}, got {value:?}"
        );
    }

    // The same rate over an interval holding no arrival at all: the calculation cannot be
    // performed, so the metric carries no value.
    connect.seed_chat_contacts(&instance_id, &[]);
    let empty = connect
        .metric_data_v2(addressed(
            body(
                anchor - 3600,
                anchor,
                json!([filter(QUEUE_KEY, &[queue_id.as_str()])]),
                json!([QUEUE_KEY]),
                json!([metric("ABANDONMENT_RATE")]),
            ),
            &instance_arn,
        ))
        .await;
    assert_eq!(
        (empty.status, results(&empty).len()),
        (200, 0),
        "an instance holding no contact reports no row at all, got {}",
        empty.body
    );
}

/// RULE: the window's bounds are held to the rules their own members publish — the end after the
/// start and no later than the call, the range no longer than the interval period asked for
/// admits, and the start no earlier than the history this endpoint keeps — and each of the four is
/// refused in the sentence Amazon Connect states for THAT rule, never in a sentence naming a
/// member whose value the service could read perfectly well.
#[tokio::test]
async fn the_window_is_held_to_the_rules_its_own_members_publish() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect
        .create_instance(connect_managed("metric-data-v2-window"))
        .await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;
    let anchor = anchor();
    let day = 24 * 60 * 60;
    let request = |start: u64, end: u64, period: Option<&str>| {
        let mut request = addressed(
            body(
                start,
                end,
                json!([filter(QUEUE_KEY, &[queue_id.as_str()])]),
                json!([QUEUE_KEY]),
                json!([metric("CONTACTS_QUEUED")]),
            ),
            &instance_arn,
        );
        if let Some(period) = period {
            request["Interval"] = json!({ "IntervalPeriod": period });
        }
        request
    };
    // The one sentence of the four that states anything the request chose: the period it selected
    // and that period's own ceiling, in whole days. The fixed text is written once, here, and the
    // ceiling comes off the published constant rather than off a second copy of the figure.
    let too_long = |period: &str, maximum: Duration| {
        (
            INVALID_REQUEST_SHAPE,
            format!(
                "The time range specified is too long for the interval selected. The maximum time \
                 range for the {period} interval is {} days.",
                maximum.as_secs() / day
            ),
        )
    };
    let refused = |sentence: &str| Some((INVALID_PARAMETER_SHAPE, sentence.to_string()));

    // (case, start, end, the period asked for, the shape and sentence the refusal states)
    let rows: Vec<WindowCase> = vec![
        ("the hour before the call", anchor - 3600, anchor, None, None),
        (
            "an end at the start",
            anchor,
            anchor,
            None,
            refused(END_TIME_AFTER_START_TIME_MESSAGE),
        ),
        (
            "an end before the start",
            anchor,
            anchor - 3600,
            None,
            refused(END_TIME_AFTER_START_TIME_MESSAGE),
        ),
        (
            "an end an hour after the call",
            anchor - 3600,
            anchor + 3600,
            None,
            refused(TIME_RANGE_NOT_VALID_MESSAGE),
        ),
        (
            "a window wholly after the call",
            anchor + 3600,
            anchor + 7200,
            None,
            refused(TIME_RANGE_NOT_VALID_MESSAGE),
        ),
        (
            "the longest range the default period admits",
            anchor - INTERVAL_WINDOW_MAXIMUM.as_secs(),
            anchor,
            None,
            None,
        ),
        (
            "a day past that range",
            anchor - INTERVAL_WINDOW_MAXIMUM.as_secs() - day,
            anchor,
            None,
            Some(too_long(DEFAULT_INTERVAL_PERIOD, INTERVAL_WINDOW_MAXIMUM)),
        ),
        (
            // The period is named as the REQUEST selected it, so a request naming the period this
            // endpoint applies by default is refused in the same sentence as one naming none.
            "a day past the range the default period names explicitly",
            anchor - INTERVAL_WINDOW_MAXIMUM.as_secs() - day,
            anchor,
            Some(DEFAULT_INTERVAL_PERIOD),
            Some(too_long(DEFAULT_INTERVAL_PERIOD, INTERVAL_WINDOW_MAXIMUM)),
        ),
        (
            "a day past the range a daily period admits",
            anchor - INTERVAL_WINDOW_MAXIMUM.as_secs() - day,
            anchor,
            Some("DAY"),
            Some(too_long("DAY", INTERVAL_WINDOW_MAXIMUM)),
        ),
        (
            "the longest range an hourly period admits",
            anchor - SHORT_INTERVAL_WINDOW_MAXIMUM.as_secs(),
            anchor,
            Some("HOUR"),
            None,
        ),
        (
            "a day past the hourly period's range",
            anchor - SHORT_INTERVAL_WINDOW_MAXIMUM.as_secs() - day,
            anchor,
            Some("HOUR"),
            Some(too_long("HOUR", SHORT_INTERVAL_WINDOW_MAXIMUM)),
        ),
        (
            "a day past a quarter-hourly period's range",
            anchor - SHORT_INTERVAL_WINDOW_MAXIMUM.as_secs() - day,
            anchor,
            Some("FIFTEEN_MIN"),
            Some(too_long("FIFTEEN_MIN", SHORT_INTERVAL_WINDOW_MAXIMUM)),
        ),
        (
            "a start an hour inside the history kept",
            anchor - HISTORICAL_REACH.as_secs() + 3600,
            anchor - HISTORICAL_REACH.as_secs() + 7200,
            None,
            None,
        ),
        (
            "a start a day past it",
            anchor - HISTORICAL_REACH.as_secs() - day,
            anchor - HISTORICAL_REACH.as_secs(),
            None,
            refused(TIME_RANGE_EXCEEDS_LIMIT_MESSAGE),
        ),
    ];

    for (case, start, end, period, refusal) in rows {
        let answer = connect.metric_data_v2(request(start, end, period)).await;
        match refusal {
            None => assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the window served, got {} {}",
                answer.status, answer.body
            ),
            Some((shape, sentence)) => {
                assert_eq!(
                    (answer.status, answer.error_code.as_str()),
                    (400, shape),
                    "case {case:?}: got {} {} {}",
                    answer.status,
                    answer.error_code,
                    answer.body
                );
                assert_eq!(
                    message(&answer),
                    sentence,
                    "case {case:?}: expected {sentence:?}, got {}",
                    answer.body
                );
            }
        }
    }
}

/// RULE: a request outside the vocabulary or the scope this operation publishes is refused by
/// naming what it got wrong, and the resource it is ADDRESSED to decides the class of the refusal:
/// an ARN naming an instance identifier this account does not hold is the 404 of a resource that
/// did not resolve, while an ARN naming no instance of this service names nothing this caller
/// could be authorized to report on and is the 400 of an invalid request that discloses nothing
/// about it.
#[tokio::test]
async fn a_request_is_refused_by_naming_what_it_got_wrong() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect
        .create_instance(connect_managed("metric-data-v2-refusals"))
        .await;
    let (queue_id, queue_arn) = connect.born_queue(&instance_id).await;
    let anchor = anchor();
    let queue = filter(QUEUE_KEY, &[queue_id.as_str()]);
    let queued = json!([metric("CONTACTS_QUEUED")]);

    // (case, filters, groupings, metrics, the status, shape and sentence the refusal states)
    let rows: Vec<(&str, Value, Value, Value, u16, &str, String)> = vec![
        (
            "a metric no catalog of this endpoint holds",
            json!([queue.clone()]),
            json!([]),
            json!([metric("NOT_A_METRIC")]),
            400,
            INVALID_REQUEST_SHAPE,
            "Invalid metric name: NOT_A_METRIC".to_string(),
        ),
        (
            "no metric at all",
            json!([queue.clone()]),
            json!([]),
            json!([]),
            400,
            INVALID_REQUEST_SHAPE,
            "Missing required parameter Metrics".to_string(),
        ),
        (
            // One entry past the bound this emulator counts a metric list up to, which sits above
            // the whole published catalog: the list is refused rather than expanded into every row
            // of the page.
            "one metric more than the report counts",
            json!([queue.clone()]),
            json!([]),
            json!((0..=METRICS_PER_REQUEST_MAXIMUM)
                .map(|_| metric("CONTACTS_QUEUED"))
                .collect::<Vec<Value>>()),
            400,
            INVALID_PARAMETER_SHAPE,
            "Invalid parameter: Metrics".to_string(),
        ),
        (
            "a filter key the endpoint does not publish",
            json!([queue.clone(), filter("NOT_A_FILTER", &["anything"])]),
            json!([]),
            queued.clone(),
            400,
            INVALID_REQUEST_SHAPE,
            INVALID_FILTER_LIST_MESSAGE.to_string(),
        ),
        (
            "no filter key that authorizes the request",
            json!([filter(CHANNEL_KEY, &["CHAT"])]),
            json!([]),
            queued.clone(),
            400,
            INVALID_REQUEST_SHAPE,
            INVALID_FILTER_LIST_MESSAGE.to_string(),
        ),
        (
            "one filter key named twice",
            json!([queue.clone(), queue.clone()]),
            json!([]),
            queued.clone(),
            400,
            INVALID_REQUEST_SHAPE,
            format!("Invalid request with duplicate filter: {QUEUE_KEY}"),
        ),
        (
            "a filter key naming no value to narrow by",
            json!([queue.clone(), json!({ "FilterKey": CHANNEL_KEY })]),
            json!([]),
            queued.clone(),
            400,
            INVALID_REQUEST_SHAPE,
            "Missing required parameter FilterValues".to_string(),
        ),
        (
            "a grouping key the endpoint does not publish",
            json!([queue.clone()]),
            json!(["NOT_A_GROUPING"]),
            queued.clone(),
            400,
            INVALID_PARAMETER_SHAPE,
            "Invalid parameter: Groupings".to_string(),
        ),
        (
            "one grouping more than the endpoint admits",
            json!([queue.clone()]),
            json!([QUEUE_KEY, CHANNEL_KEY, "AGENT", "ROUTING_PROFILE", "CAMPAIGN"]),
            queued.clone(),
            400,
            INVALID_PARAMETER_SHAPE,
            TOO_MANY_GROUPINGS_V2_MESSAGE.to_string(),
        ),
    ];

    for (case, filters, groupings, metrics, status, shape, sentence) in rows {
        let answer = connect
            .metric_data_v2(addressed(
                body(anchor - 3600, anchor, filters, groupings, metrics),
                &instance_arn,
            ))
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (status, shape),
            "case {case:?}: got {} {} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
        assert_eq!(
            message(&answer),
            sentence,
            "case {case:?}: expected {sentence:?}, got {}",
            answer.body
        );
    }

    // The resource the report is ADDRESSED to: an ARN naming an instance identifier this account
    // does not hold is the resource that did not resolve, named by its owner, while an ARN naming
    // no instance of this service at all names nothing this caller could be authorized to report
    // on and is refused as the invalid request it is — in a sentence that discloses nothing about
    // what the ARN named.
    let unowned = connect_state::instance_arn("us-west-2", "4fbc0c3a-0000-4000-8000-000000000000");
    let no_access = (
        400,
        INVALID_REQUEST_SHAPE,
        connect_state::NO_ACCESS_TO_RESOURCE_MESSAGE.to_string(),
    );
    // (case, the ARN the report is addressed to, the status, shape and sentence of the refusal)
    let addresses: Vec<(&str, String, (u16, &str, String))> = vec![
        (
            "an instance ARN this account never held",
            unowned.clone(),
            (
                404,
                NOT_FOUND_SHAPE,
                format!(
                    "AWS account: {} doesn't own instance 4fbc0c3a-0000-4000-8000-000000000000",
                    ::engine::emulator_account_id()
                ),
            ),
        ),
        (
            "an ARN that names another resource of the instance",
            queue_arn.clone(),
            no_access.clone(),
        ),
        (
            "an ARN of another vendor",
            "arn:aws:s3:::a-bucket".to_string(),
            no_access.clone(),
        ),
        (
            "an instance ARN carrying no identifier at all",
            connect_state::instance_arn("us-west-2", ""),
            no_access.clone(),
        ),
        (
            "a value that is no ARN at all",
            "4fbc0c3a-0000-4000-8000-000000000000".to_string(),
            no_access.clone(),
        ),
    ];
    for (case, resource_arn, (status, shape, expected)) in addresses {
        let answer = connect
            .metric_data_v2(addressed(
                body(
                    anchor - 3600,
                    anchor,
                    json!([queue.clone()]),
                    json!([]),
                    queued.clone(),
                ),
                &resource_arn,
            ))
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (status, shape),
            "case {case:?}: got {} {} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
        assert_eq!(
            message(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {}",
            answer.body
        );
    }
}

/// RULE: `MaxResults` cuts the report into pages with a `NextToken` handed back exactly while rows
/// remain, and a token issued for a request carrying other parameters names no position in THIS
/// report.
#[tokio::test]
async fn a_page_is_resumed_only_by_a_token_of_its_own_report() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect
        .create_instance(connect_managed("metric-data-v2-pages"))
        .await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;
    let anchor = anchor();
    connect.seed_chat_contacts(&instance_id, &seeded_contacts(anchor));
    let page = |max_results: u32, token: Option<&str>, metrics: Value| {
        let mut request = addressed(
            body(
                anchor - 3600,
                anchor,
                json!([filter(QUEUE_KEY, &[queue_id.as_str()])]),
                json!([QUEUE_KEY, SUBTYPE_KEY]),
                metrics,
            ),
            &instance_arn,
        );
        request["MaxResults"] = json!(max_results);
        if let Some(token) = token {
            request["NextToken"] = json!(token);
        }
        request
    };
    let queued = json!([metric("CONTACTS_QUEUED")]);

    let first = connect.metric_data_v2(page(1, None, queued.clone())).await;
    assert_eq!(
        first.status, 200,
        "the first page is served: got {} {}",
        first.status, first.body
    );
    assert_eq!(
        results(&first).len(),
        1,
        "case a page of one: got {}",
        first.body
    );
    let token = first.body["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a token while rows remain, got {}", first.body))
        .to_string();
    assert_eq!(
        results(&first)[0]["Dimensions"][SUBTYPE_KEY],
        json!("connect:Chat"),
        "case a page of one: the first row of the report, got {}",
        first.body
    );

    let second = connect
        .metric_data_v2(page(1, Some(&token), queued.clone()))
        .await;
    assert_eq!(
        (second.status, results(&second).len()),
        (200, 1),
        "case the page after it: got {} {}",
        second.status,
        second.body
    );
    assert_eq!(
        results(&second)[0]["Dimensions"][SUBTYPE_KEY],
        json!("connect:SMS"),
        "case the page after it: the row beyond the first, got {}",
        second.body
    );
    assert_eq!(
        second.body["NextToken"],
        Value::Null,
        "case the last page: no token beyond it, got {}",
        second.body
    );

    // The same token against a report built from other parameters names no position in it.
    let elsewhere = connect
        .metric_data_v2(page(1, Some(&token), json!([metric("CONTACTS_ABANDONED")])))
        .await;
    assert_eq!(
        (elsewhere.status, elsewhere.error_code.as_str()),
        (400, INVALID_PARAMETER_SHAPE),
        "case a token of another report: got {} {} {}",
        elsewhere.status,
        elsewhere.error_code,
        elsewhere.body
    );
    assert_eq!(
        message(&elsewhere),
        INVALID_NEXT_TOKEN_MESSAGE,
        "case a token of another report: got {}",
        elsewhere.body
    );
}

/// A `GetMetricDataV2` body asking for values AT instants: `SnapshotTimes` in place of the window,
/// the interval and everything else about time.
fn snapshot_body(times: Value, filters: Value, groupings: Value, metrics: Value) -> Value {
    json!({
        "ResourceArn": "",
        "SnapshotTimes": times,
        "Filters": filters,
        "Groupings": groupings,
        "Metrics": metrics,
    })
}

/// RULE: a request naming instants is answered with one result per instant it named — each carrying
/// the result type of a value at one timestamp, both of whose interval bounds equal that timestamp
/// and which reports no interval period at all — with the instants taken in ascending order and
/// each counted once; a request naming a window is answered with the results of a RANGE instead.
#[tokio::test]
async fn a_snapshot_request_reports_the_value_at_each_instant_it_names() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect
        .create_instance(connect_managed("metric-data-v2-snapshots"))
        .await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;
    let anchor = anchor();
    connect.seed_chat_contacts(&instance_id, &seeded_contacts(anchor));
    let queue_filter = json!([filter(QUEUE_KEY, &[queue_id.as_str()])]);
    let in_queue = "CONTACTS_IN_QUEUE_OBSERVED";

    // The instants a request may ask about, listed out of order and with one of them repeated:
    // "Duplicate timestamps are removed", and each instant reports the contacts waiting AT it. Of
    // the three seeded contacts, the first waits from 3000 to 2400 seconds before the anchor, the
    // second from 1800 to 1500, and the third from 600 seconds before it onwards — so an instant
    // between two of those waits accounts for no contact and fills no row of the report.
    let asked = json!([
        anchor - 100,
        anchor - 2500,
        anchor - 100,
        anchor - 1600,
        anchor - 2000,
    ]);
    // (case, the instant a row reports, the contacts waiting at it)
    let expected: Vec<(&str, u64, f64)> = vec![
        ("the earliest instant named", anchor - 2500, 1.0),
        ("the instant inside the second wait", anchor - 1600, 1.0),
        ("the repeated instant, counted once", anchor - 100, 1.0),
    ];

    let answer = connect
        .metric_data_v2(addressed(
            snapshot_body(
                asked,
                queue_filter.clone(),
                json!([]),
                json!([metric(in_queue)]),
            ),
            &instance_arn,
        ))
        .await;
    assert_eq!(
        answer.status, 200,
        "case a request naming instants: got {} {}",
        answer.status, answer.body
    );
    let answered = results(&answer);
    assert_eq!(
        answered.len(),
        expected.len(),
        "case a request naming instants: expected {} result(s), got {}",
        expected.len(),
        answer.body
    );
    for (row, (case, at, waiting)) in answered.iter().zip(expected) {
        assert_eq!(
            row["MetricResultType"],
            json!(connect_state::SNAPSHOT_RESULT_TYPE),
            "case {case:?}: expected the snapshot result type, got {row}"
        );
        assert_eq!(
            (
                row["MetricInterval"]["StartTime"].as_f64(),
                row["MetricInterval"]["EndTime"].as_f64()
            ),
            (Some(at as f64), Some(at as f64)),
            "case {case:?}: expected both bounds at {at}, got {row}"
        );
        assert_eq!(
            row["MetricInterval"]["Interval"],
            Value::Null,
            "case {case:?}: a value at one instant is aggregated by no period, got {row}"
        );
        assert_eq!(
            value_of_row(row, in_queue),
            Some(waiting),
            "case {case:?}: expected {waiting} contact(s) waiting, got {row}"
        );
    }

    // The same report asked about a WINDOW instead carries the other result type and the period it
    // was aggregated by.
    let over_a_window = connect
        .metric_data_v2(addressed(
            body(
                anchor - 3600,
                anchor - 60,
                queue_filter,
                json!([]),
                json!([metric(in_queue)]),
            ),
            &instance_arn,
        ))
        .await;
    let rows = results(&over_a_window);
    assert_eq!(
        (over_a_window.status, rows.len()),
        (200, 1),
        "case the same report over a window: got {} {}",
        over_a_window.status,
        over_a_window.body
    );
    assert_eq!(
        (
            rows[0]["MetricResultType"].clone(),
            rows[0]["MetricInterval"]["Interval"].clone()
        ),
        (
            json!(connect_state::INTERVAL_RESULT_TYPE),
            json!(connect_state::DEFAULT_INTERVAL_PERIOD)
        ),
        "case the same report over a window: expected a result covering the range, got {}",
        over_a_window.body
    );
}

/// RULE: the instants a request may name are held to the rules their own member publishes — none
/// ahead of the call, none further back than the reach it keeps, and none beside a window, an
/// interval or a metric that does not support being reported at one — while a request naming no
/// instant has to name both bounds of a window instead, since each is required unless it does.
#[tokio::test]
async fn the_time_a_request_asks_about_is_one_form_or_the_other() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect
        .create_instance(connect_managed("metric-data-v2-snapshot-rules"))
        .await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;
    let anchor = anchor();
    connect.seed_chat_contacts(&instance_id, &seeded_contacts(anchor));
    let queue_filter = json!([filter(QUEUE_KEY, &[queue_id.as_str()])]);
    let snapshot = |extra: Vec<(&str, Value)>, times: Value, metrics: Value| {
        let mut request = addressed(
            snapshot_body(times, queue_filter.clone(), json!([]), metrics),
            &instance_arn,
        );
        for (member, value) in extra {
            request[member] = value;
        }
        request
    };
    let in_queue = json!([metric("CONTACTS_IN_QUEUE_OBSERVED")]);
    let reach = connect_state::SNAPSHOT_REACH.as_secs();

    // (case, the request, the member a refusal names, the error shape it answers under). A `None`
    // expects the report instead.
    let rows: Vec<(&str, Value, Option<&str>, &str)> = vec![
        (
            "an instant and an interval",
            snapshot(
                vec![("Interval", json!({ "IntervalPeriod": "HOUR" }))],
                json!([anchor - 100]),
                in_queue.clone(),
            ),
            Some("Interval"),
            INVALID_PARAMETER_SHAPE,
        ),
        (
            "an instant and a start",
            snapshot(
                vec![("StartTime", json!(anchor - 3600))],
                json!([anchor - 100]),
                in_queue.clone(),
            ),
            Some("StartTime"),
            INVALID_PARAMETER_SHAPE,
        ),
        (
            "an instant and an end",
            snapshot(
                vec![("EndTime", json!(anchor - 60))],
                json!([anchor - 100]),
                in_queue.clone(),
            ),
            Some("EndTime"),
            INVALID_PARAMETER_SHAPE,
        ),
        (
            "an instant ahead of the call",
            snapshot(Vec::new(), json!([anchor + 3600]), in_queue.clone()),
            Some("SnapshotTimes"),
            INVALID_PARAMETER_SHAPE,
        ),
        (
            "one instant inside the reach and one past it",
            snapshot(
                Vec::new(),
                json!([anchor - 100, anchor - reach - 60]),
                in_queue.clone(),
            ),
            Some("SnapshotTimes"),
            INVALID_PARAMETER_SHAPE,
        ),
        (
            "an instant at the far end of the reach",
            snapshot(Vec::new(), json!([anchor - reach + 600]), in_queue.clone()),
            None,
            "",
        ),
        (
            "a metric that does not support being reported at an instant",
            snapshot(
                Vec::new(),
                json!([anchor - 100]),
                json!([metric("CONTACTS_QUEUED")]),
            ),
            Some("Metrics"),
            INVALID_PARAMETER_SHAPE,
        ),
        (
            "a metric referenced by identifier",
            snapshot(
                Vec::new(),
                json!([anchor - 100]),
                json!([{ "MetricId": "6c0d1d4e-2bbd-4f1f-9b1e-7f1f0e9b2c3d" }]),
            ),
            Some("Metrics"),
            INVALID_PARAMETER_SHAPE,
        ),
        (
            "a window with no start",
            json!({
                "ResourceArn": instance_arn,
                "EndTime": anchor - 60,
                "Filters": queue_filter,
                "Groupings": [],
                "Metrics": [metric("CONTACTS_QUEUED")],
            }),
            Some("StartTime"),
            INVALID_REQUEST_SHAPE,
        ),
        (
            "a window with no end",
            json!({
                "ResourceArn": instance_arn,
                "StartTime": anchor - 3600,
                "Filters": queue_filter,
                "Groupings": [],
                "Metrics": [metric("CONTACTS_QUEUED")],
            }),
            Some("EndTime"),
            INVALID_REQUEST_SHAPE,
        ),
    ];

    for (case, request, member, shape) in rows {
        let answer = connect.metric_data_v2(request).await;
        let Some(member) = member else {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the report, got {} {}",
                answer.status, answer.body
            );
            continue;
        };
        let expected = if shape == INVALID_REQUEST_SHAPE {
            format!("Missing required parameter {member}")
        } else {
            format!("Invalid parameter: {member}")
        };
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, shape),
            "case {case:?}: expected HTTP 400 {shape}, got {} {} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
        assert_eq!(
            message(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {}",
            answer.body
        );
    }

    // Every metric the member admits at an instant is reported at one, whichever of them a request
    // asks for ([`connect_state::SNAPSHOT_METRIC_NAMES`]).
    for name in connect_state::SNAPSHOT_METRIC_NAMES {
        let answer = connect
            .metric_data_v2(snapshot(
                Vec::new(),
                json!([anchor - 100]),
                json!([metric(name)]),
            ))
            .await;
        assert_eq!(
            answer.status, 200,
            "case the metric {name}: expected the report, got {} {}",
            answer.status, answer.body
        );
    }
}

