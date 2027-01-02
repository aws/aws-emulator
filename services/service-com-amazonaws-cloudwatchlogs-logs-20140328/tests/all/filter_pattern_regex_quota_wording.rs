// SPDX-License-Identifier: CC0-1.0

//! The WORDS CloudWatch Logs refuses a `filterPattern` that carries more regular expressions
//! than one pattern may hold.
//!
//! The rule: a request whose `filterPattern` carries more than the documented per-pattern
//! quota of regular expressions is refused `InvalidParameterException` with HTTP 400 and the
//! service's fixed sentence for that class, whose only value is the quota itself — nothing of
//! the request appears in it, whichever dialect spelled the pattern and whichever member
//! carried it.
//!
//! The sibling suite `filter_pattern_term_and_regex_limits.rs` holds the CEILING; this one
//! holds the SENTENCE, over rows that differ along the dialect (unstructured, space-delimited,
//! JSON), how far past the quota the pattern is (one past, two past), where in the pattern the
//! surplus expression sits (first, middle, last), whether literal terms sit beside the
//! expressions, and which member carried the pattern.

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, Logs};

/// The log group every search below runs over.
const GROUP: &str = "/aws/emulator/regex-quota-wording";
/// Its one stream — which stream an event sits in is not what this rule is about.
const STREAM: &str = "events";

/// The modelled client error a pattern past the quota is refused as. Source: the
/// `FilterLogEvents` error set — `InvalidParameterException`, errorKind client, httpError 400.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The regular expressions ONE filter pattern may carry. Source: `PutMetricFilter`'s own
/// documentation — "there is a quota of two regular expression patterns within a single filter
/// pattern".
const MAX_REGEX_PER_PATTERN: usize = 2;

/// The sentence the service answers a pattern past [`MAX_REGEX_PER_PATTERN`] with. Its only
/// value is the quota, so it is rendered from the quota rather than typed out twice.
fn quota_sentence() -> String {
    format!(
        "Your input has exceeded the maximum of {MAX_REGEX_PER_PATTERN} regular expressions \
         per filter pattern."
    )
}

/// The operations that take a `filterPattern`: the two that RUN one over log event messages
/// and the write that CONFIGURES one. The quota is a property of the pattern's text rather
/// than of the member carrying it, so every one of them answers the same sentence.
const OPERATIONS: [&str; 3] = ["FilterLogEvents", "TestMetricFilter", "PutMetricFilter"];

/// The messages the searches below run over: one space-delimited row and one JSON record, so
/// either dialect has something at the ceiling to select.
const MESSAGES: [&str; 3] = [
    "item9 POST /omega 404",
    "item8 GET /alpha 200",
    r#"{"zone":"east-3","tier":"silver","role":"core"}"#,
];

/// The request body each operation takes for one `filterPattern`.
fn body_for(operation: &str, pattern: &str, filter_name: &str) -> Value {
    match operation {
        "FilterLogEvents" => json!({"logGroupName": GROUP, "filterPattern": pattern}),
        "TestMetricFilter" => {
            json!({"filterPattern": pattern, "logEventMessages": ["anything at all"]})
        }
        _ => json!({
            "logGroupName": GROUP,
            "filterName": filter_name,
            "filterPattern": pattern,
            "metricTransformations": [{
                "metricName": "Events",
                "metricNamespace": "Emulator/RegexQuotaWording",
                "metricValue": "1",
            }],
        }),
    }
}

/// The group, its stream and [`MESSAGES`], stamped one millisecond apart.
async fn given_events(logs: &Logs) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": STREAM}),
    )
    .await;
    let at = base_ms();
    let events: Vec<(i64, &str)> = MESSAGES
        .iter()
        .enumerate()
        .map(|(index, message)| (at + i64::try_from(index).expect("a small offset"), *message))
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            "logEvents": batch(&events),
        }),
    )
    .await;
}

/// The messages a `filterPattern` selects, in the order the search reported them.
async fn selected(logs: &Logs, case: &str, pattern: &str) -> Vec<String> {
    let answer = logs
        .ok(
            "FilterLogEvents",
            &json!({"logGroupName": GROUP, "filterPattern": pattern}),
        )
        .await;
    answer["events"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: a search answers events, got {answer}"))
        .iter()
        .map(|event| {
            event["message"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: an event carries a message, got {event}"))
                .to_string()
        })
        .collect()
}

/// Every pattern past the per-pattern quota is refused with the service's fixed sentence for
/// the class, whichever dialect spelled it and whichever member carried it.
#[tokio::test]
async fn a_pattern_past_the_regular_expression_quota_is_refused_in_the_services_words() {
    let logs = Logs::new();
    given_events(&logs).await;

    // (case, pattern) — one past the quota and two past it, across the three dialects, with
    // the surplus expression first, in the middle and last, and with literal terms beside the
    // expressions in some rows and none in others.
    let rows: [(&str, &str); 8] = [
        ("an unstructured pattern one past the quota", "%ite% %POS% %ega%"),
        (
            "an unstructured pattern two past the quota",
            "%ite% %POS% %ega% %404%",
        ),
        (
            "an unstructured pattern whose literal terms sit between the expressions",
            "%ite% POST %ega% omega %404%",
        ),
        (
            "a space-delimited pattern whose surplus expression is last",
            "[id = %^ite%, verb = %^PO%, path, status = %^4%]",
        ),
        (
            "a space-delimited pattern whose surplus expression is first",
            "[id = %^ite%, verb = %^PO%, path = %ga$%, status]",
        ),
        (
            "a space-delimited pattern two past the quota",
            "[id = %^ite%, verb = %^PO%, path = %ga$%, status = %^4%]",
        ),
        (
            "a JSON pattern one past the quota",
            r#"{ $.zone = %^east-[0-9]$% && $.tier = %^si% && $.role = %re% }"#,
        ),
        (
            "a JSON pattern whose surplus expressions sit beside a literal condition",
            r#"{ $.zone = %^east% && $.tier = "silver" && $.role = %^co% && $.role = %re$% }"#,
        ),
    ];

    let expected = quota_sentence();
    for (index, (case, pattern)) in rows.iter().enumerate() {
        for operation in OPERATIONS {
            let body = body_for(operation, pattern, &format!("quota-words-{index}"));
            let (code, message) = logs.refusal(operation, &body).await;
            assert_eq!(
                code, INVALID_PARAMETER,
                "case {case:?} on {operation}: expected {INVALID_PARAMETER}, got {code} with \
                 {message:?}"
            );
            assert_eq!(
                message, expected,
                "case {case:?} on {operation}: expected the message {expected:?}, got \
                 {message:?}"
            );
        }
    }
}

/// The refusal states the QUOTA and nothing of the request: two patterns past the quota that
/// share no term at all are refused in exactly the same words, and neither sentence carries
/// anything the request spelled.
#[tokio::test]
async fn the_quota_refusal_carries_nothing_of_the_request() {
    let logs = Logs::new();
    given_events(&logs).await;

    // (case, pattern, the fragments of the request that must NOT appear in the refusal)
    let rows: [(&str, &str, &[&str]); 3] = [
        (
            "an unstructured pattern",
            "%alpha% %bravo% %charlie%",
            &["alpha", "bravo", "charlie"],
        ),
        (
            "a space-delimited pattern",
            "[w1 = %delta%, w2 = %echo%, w3 = %foxtrot%]",
            &["delta", "echo", "foxtrot", "w1"],
        ),
        (
            "a JSON pattern",
            r#"{ $.golf = %hotel% && $.india = %juliett% && $.kilo = %lima% }"#,
            &["golf", "hotel", "india", "juliett", "kilo", "lima"],
        ),
    ];

    let expected = quota_sentence();
    for (case, pattern, absent) in rows {
        let (code, message) = logs
            .refusal(
                "FilterLogEvents",
                &json!({"logGroupName": GROUP, "filterPattern": pattern}),
            )
            .await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {code} with {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?}"
        );
        for fragment in absent {
            assert!(
                !message.contains(fragment),
                "case {case:?}: the refusal states the quota rather than the request, but \
                 {fragment:?} appears in {message:?}"
            );
        }
    }
}

/// A pattern AT the ceiling is read rather than refused, and keeps selecting normally after a
/// pattern past the ceiling was refused — the refusal is a verdict on the request, not a state
/// the group is left in.
#[tokio::test]
async fn a_pattern_at_the_ceiling_still_selects_after_a_refusal() {
    let logs = Logs::new();
    given_events(&logs).await;

    // (case, pattern, the messages it selects) — none, one and exactly the quota of
    // expressions, across the dialects that can spell them.
    let admitted: [(&str, &str, &[&str]); 4] = [
        ("no expression at all", "POST", &[MESSAGES[0]]),
        ("one expression", "%^item9%", &[MESSAGES[0]]),
        (
            "a space-delimited pattern at the ceiling",
            "[id = %^ite%, verb = %^PO%, path, status]",
            &[MESSAGES[0]],
        ),
        (
            "a JSON pattern at the ceiling",
            r#"{ $.zone = %^east-[0-9]$% && $.tier = %^si% }"#,
            &[MESSAGES[2]],
        ),
    ];

    // Before the refusal.
    for (case, pattern, expects) in admitted {
        let found = selected(&logs, case, pattern).await;
        assert_eq!(
            found, expects,
            "case {case:?} before the refusal: expected {expects:?}, got {found:?}"
        );
    }

    // One past the ceiling, in each dialect.
    for (case, pattern) in [
        ("an unstructured pattern", "%ite% %POS% %ega%"),
        (
            "a space-delimited pattern",
            "[id = %^ite%, verb = %^PO%, path = %ga$%, status]",
        ),
        (
            "a JSON pattern",
            r#"{ $.zone = %^east% && $.tier = %^si% && $.role = %re% }"#,
        ),
    ] {
        let (code, message) = logs
            .refusal(
                "FilterLogEvents",
                &json!({"logGroupName": GROUP, "filterPattern": pattern}),
            )
            .await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {code} with {message:?}"
        );
    }

    // And after it, unchanged.
    for (case, pattern, expects) in admitted {
        let found = selected(&logs, case, pattern).await;
        assert_eq!(
            found, expects,
            "case {case:?} after the refusal: expected {expects:?}, got {found:?}"
        );
    }
}
