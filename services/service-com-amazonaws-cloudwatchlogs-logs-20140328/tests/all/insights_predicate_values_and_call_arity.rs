// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for two rules of the CloudWatch Logs Insights query surface.
//!
//! * A PREDICATE of the query language answers the number one or the number zero, so what it
//!   answers is computed with wherever a number is read: an aggregate over a call to one totals
//!   (or averages, or takes the extreme of) those ones and zeros, and an arithmetic operator
//!   over one reads the same value. `sum(ispresent(f))` is therefore the number of records
//!   carrying `f`, which is what `count(f)` answers over the same records.
//! * A call handed a number of arguments the function's signature is not written over compiles
//!   no query: fewer than it requires, or more than it admits. `StartQuery` refuses such a
//!   query with `MalformedQueryException` and HTTP 400, starts nothing, and states which way
//!   the count is wrong together with the span of the offending command in the query it
//!   compiled.
//! * A function that computes over a GROUP — an aggregation, or one of the selections a `stats`
//!   command computes — may be called only in a `stats` command, the one command of a pipeline
//!   that folds a group: a call to one in any other command compiles no query either, and its
//!   refusal names the rule, the offending command and that command's span.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so an answer a
//! handler does not compute from the shared store cannot pass.
//!
//! The rows span what each rule generalises over rather than the one request an issue cites:
//! which predicate is called (field presence, empty text, substring, address validity), which
//! aggregate reads it (total, mean, extremes), whether the predicate stands alone or inside an
//! arithmetic expression, which field it is taken over — and, for the two compile rules, which
//! function is called, which DIRECTION the count is wrong in, whether the signature is written
//! over a fixed number of operands, over a list of them, or with a last argument that is
//! optional, and which command writes the offending call.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, compiled_offset, now_ms, without_sdk_envelope, Logs};

/// The operations under test, and the read a refused start is proved to have started nothing
/// through.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";
const DESCRIBE: &str = "DescribeQueries";

/// The status, and the modelled code, a query that does not compile is refused under
/// (`smithy_query(query="operation",operation="StartQuery")` -> `MalformedQueryException`,
/// errorKind client, httpError 400).
const REFUSAL_STATUS: u16 = 400;
/// See [`REFUSAL_STATUS`].
const MALFORMED: &str = "MalformedQueryException";

/// The two labels a call handed a count its function is not written over is refused with,
/// spelled out here rather than read from the crate so the wording itself is what the rows pin.
const TOO_FEW_ARGUMENTS: &str = "Too Few Arguments";
const TOO_MANY_ARGUMENTS: &str = "Too Many Arguments";

/// The fixed text a call to a function that computes over a group, standing in a command that
/// folds none, is refused with — the offending command following it. Spelled out for the same
/// reason.
const NO_AGGREGATE_ALLOWED: &str = "No aggregation function expression allowed: ";

/// How long a case waits, in all, for a started query to reach a terminal status: a deadline
/// generous enough for a loaded host, reached by POLLING the query rather than by sleeping for
/// a span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How far outside the events it holds a seeded window reaches, in the epoch SECONDS a query's
/// range is stated in.
const WINDOW_SLACK_SECONDS: i64 = 60;

/// Stand up `group` with one stream holding one event per message, a second apart, and answer
/// the window a query of it is started with — in the epoch SECONDS `StartQuery` documents for
/// its range.
async fn seeded(logs: &Logs, group: &str, messages: &[String]) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": "events"}),
    )
    .await;
    // Aligned on a whole second, because a query's window is stated in whole SECONDS.
    let base = base_ms() / 1_000 * 1_000;
    for (index, message) in messages.iter().enumerate() {
        logs.ok(
            "PutLogEvents",
            &json!({
                "logGroupName": group,
                "logStreamName": "events",
                "logEvents": batch(&[(base + 1_000 * (index as i64 + 1), message.as_str())]),
            }),
        )
        .await;
    }
    (
        base / 1_000 - WINDOW_SLACK_SECONDS,
        now_ms() / 1_000 + WINDOW_SLACK_SECONDS,
    )
}

/// Run `query_string` over `group` in `window`, polling until it completes, and answer its rows
/// as the field/value pairs each carries.
async fn queried(
    logs: &Logs,
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
) -> Vec<BTreeMap<String, String>> {
    let answer = logs
        .ok(
            START,
            &json!({
                "logGroupName": group,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": query_string,
            }),
        )
        .await;
    let id = answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a start answers a queryId, got {answer}"))
        .to_string();
    let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
    let results = loop {
        let results = logs.ok(RESULTS, &json!({"queryId": id})).await;
        let status = results["status"].as_str().unwrap_or_default().to_string();
        if status == "Complete" {
            break results;
        }
        assert!(
            std::time::Instant::now() < deadline && status != "Failed" && status != "Cancelled",
            "case {case:?}: the query must complete, got status {status:?} with {results}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    results["results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: results is a list, got {results}"))
        .iter()
        .map(|row| {
            row.as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a row is a list of fields, got {row}"))
                .iter()
                .map(|field| {
                    let read = |member: &str| {
                        field[member]
                            .as_str()
                            .unwrap_or_else(|| {
                                panic!(
                                    "case {case:?}: a result field's {member} is a string, got \
                                     {field}"
                                )
                            })
                            .to_string()
                    };
                    (read("field"), read("value"))
                })
                .collect()
        })
        .collect()
}

/// RULE: a predicate's value is the number one or the number zero, so an aggregate over a call
/// to one computes with those numbers.
///
/// The events are six records: three carrying `tier`, two carrying `zone`, three carrying
/// `note` (one of them empty) and one unstructured line carrying none of the three — so every
/// expectation below is a count of the SEEDED data and not of one recorded run.
#[tokio::test]
async fn an_aggregate_over_a_predicate_computes_with_its_ones_and_zeros() {
    let logs = Logs::new();
    const GROUP: &str = "/predicate-values/aggregates";

    let messages: Vec<String> = vec![
        json!({"tier": "gold", "zone": "a", "note": "one", "ip": "10.0.0.4"}).to_string(),
        json!({"tier": "silver", "zone": "b"}).to_string(),
        json!({"tier": "bronze"}).to_string(),
        json!({"note": "four"}).to_string(),
        json!({"note": ""}).to_string(),
        "a line carrying no fields at all".to_string(),
    ];
    let window = seeded(&logs, GROUP, &messages).await;

    // (case, the query, the field/value pairs its one row must carry)
    //
    // `tier` is on three records, `zone` on two, `note` on three (one of them empty), and six
    // records are in the window. `isempty` is true where the field is missing OR empty, so it
    // holds on four of them; `strcontains` finds `l` in `gold` and `silver`; `isValidIp` holds
    // on the one record carrying an address.
    type AggregateCase<'a> = (&'a str, &'a str, Vec<(&'a str, &'a str)>);
    let cases: Vec<AggregateCase> = vec![
        (
            "a total of a presence test beside the count of the same field",
            "stats sum(ispresent(tier)) as present, count(tier) as counted, count(zone) as zones",
            vec![("present", "3"), ("counted", "3"), ("zones", "2")],
        ),
        (
            "the same total over another field",
            "stats sum(ispresent(zone)) as present, count(zone) as counted",
            vec![("present", "2"), ("counted", "2")],
        ),
        (
            "the MEAN of a presence test, which is the share of records carrying the field",
            "stats avg(ispresent(tier)) as share, count(*) as records",
            vec![("share", "0.5"), ("records", "6")],
        ),
        (
            "the extremes of a presence test over records that both carry and lack the field",
            "stats max(ispresent(zone)) as any, min(ispresent(zone)) as all",
            vec![("any", "1"), ("all", "0")],
        ),
        (
            "a total of a presence test inside an arithmetic expression",
            "stats sum(ispresent(zone) * 2) as doubled",
            vec![("doubled", "4")],
        ),
        (
            "a total of an emptiness test, which holds for a missing and for an empty field",
            "stats sum(isempty(note)) as empties",
            vec![("empties", "4")],
        ),
        (
            "a total of a substring test",
            "stats sum(strcontains(tier, 'l')) as with_l",
            vec![("with_l", "2")],
        ),
        (
            "a total of an address test",
            "stats sum(isValidIp(ip)) as addressed",
            vec![("addressed", "1")],
        ),
    ];

    for (case, query_string, expected) in cases {
        let reported = queried(&logs, case, GROUP, window, query_string).await;
        let row = reported
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: an aggregation answers one row, got {reported:?}"));
        for (field, want) in expected {
            let got = row.get(field);
            assert_eq!(
                got.map(String::as_str),
                Some(want),
                "case {case:?}: expected {field} == {want:?}, got {got:?} from {reported:?}"
            );
        }
    }
}

/// RULE: a predicate's value is read the same way per RECORD — the projection of a call to one
/// carries the one or the zero it is, and an arithmetic operator over it computes with that
/// number.
#[tokio::test]
async fn a_projected_predicate_carries_the_number_it_is() {
    let logs = Logs::new();
    const GROUP: &str = "/predicate-values/projection";

    let messages: Vec<String> = vec![
        json!({"tier": "gold", "ms": "2"}).to_string(),
        json!({"ms": "5"}).to_string(),
    ];
    let window = seeded(&logs, GROUP, &messages).await;

    // (case, the query, the column it defines, the values that column carries over the two
    // records — the one carrying `tier` and the one that does not, in the order the rows are
    // sorted into)
    type ProjectionCase<'a> = (&'a str, &'a str, &'a str, Vec<&'a str>);
    let cases: Vec<ProjectionCase> = vec![
        (
            "the presence test on its own",
            "fields ispresent(tier) as present | sort ms asc",
            "present",
            vec!["1", "0"],
        ),
        (
            "the presence test multiplied",
            "fields ispresent(tier) * 10 as weighted | sort ms asc",
            "weighted",
            vec!["10", "0"],
        ),
        (
            "the presence test added to a field of the record",
            "fields ispresent(tier) + ms as bumped | sort ms asc",
            "bumped",
            vec!["3", "5"],
        ),
    ];

    for (case, query_string, column, expected) in cases {
        let reported = queried(&logs, case, GROUP, window, query_string).await;
        let got: Vec<Option<String>> = reported
            .iter()
            .map(|row| row.get(column).cloned())
            .collect();
        let want: Vec<Option<String>> = expected
            .iter()
            .map(|value| Some((*value).to_string()))
            .collect();
        assert_eq!(
            got, want,
            "case {case:?}: expected {column} to carry {want:?}, got {got:?} from {reported:?}"
        );
    }
}

/// RULE: a call handed a number of arguments its function's signature is not written over
/// compiles no query — in EITHER direction — so `StartQuery` refuses it, states which way the
/// count is wrong and the span of the offending command, and starts nothing.
#[tokio::test]
async fn a_call_outside_its_signatures_argument_count_starts_no_query() {
    let logs = Logs::new();
    const GROUP: &str = "/call-arity/refusals";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let now_secs = now_ms() / 1_000 + 1;
    let window = (now_secs - 60 * 60, now_secs);

    // (case, the query the language does not accept, the label its refusal states, the command
    // the span covers). The signatures come from the operations-and-functions list of the
    // CloudWatch Logs Insights query syntax `StartQuery` refers to:
    // `fromMillis(fieldName)`, `isEmpty(fieldName)`, `unmask(fieldName)`,
    // `isPresent(fieldName)` and `strlen(string)` are written over ONE operand,
    // `strcontains(string1, string2)` and `isIpInSubnet(fieldName, string)` over two,
    // `replace(string1, string2, string3)` over three, `substr(string1, number1[, number2])`
    // over two or three, and a trim over one or two.
    type RefusedCase<'a> = (&'a str, &'a str, &'a str, &'a str);
    let refused: Vec<RefusedCase> = vec![
        (
            "a fromMillis given two arguments",
            "fields fromMillis(ms, 1) as t",
            TOO_MANY_ARGUMENTS,
            "fields fromMillis(ms, 1) as t",
        ),
        (
            "a fromMillis given none",
            "fields fromMillis() as t",
            TOO_FEW_ARGUMENTS,
            "fields fromMillis() as t",
        ),
        (
            "an isEmpty given two fields",
            "fields isempty(note, n) as e",
            TOO_MANY_ARGUMENTS,
            "fields isempty(note, n) as e",
        ),
        (
            "a strcontains given four arguments",
            "fields strcontains(v, 'a', 'b', 1) as c",
            TOO_MANY_ARGUMENTS,
            "fields strcontains(v, 'a', 'b', 1) as c",
        ),
        (
            "a strcontains given one",
            "fields strcontains(v) as c",
            TOO_FEW_ARGUMENTS,
            "fields strcontains(v) as c",
        ),
        (
            "an unmask given two fields",
            "fields unmask(v, note) as u",
            TOO_MANY_ARGUMENTS,
            "fields unmask(v, note) as u",
        ),
        (
            "a presence test given two fields",
            "filter ispresent(v, note)",
            TOO_MANY_ARGUMENTS,
            "filter ispresent(v, note)",
        ),
        (
            "a strlen given two arguments",
            "fields strlen(v, 2) as n",
            TOO_MANY_ARGUMENTS,
            "fields strlen(v, 2) as n",
        ),
        (
            "a replace given four arguments",
            "fields replace(v, 'a', 'b', 'c') as r",
            TOO_MANY_ARGUMENTS,
            "fields replace(v, 'a', 'b', 'c') as r",
        ),
        (
            "a substring given a fourth argument",
            "fields substr(v, 0, 1, 2) as s",
            TOO_MANY_ARGUMENTS,
            "fields substr(v, 0, 1, 2) as s",
        ),
        (
            "a trim given a third argument",
            "fields trim(v, 'a', 'b') as t",
            TOO_MANY_ARGUMENTS,
            "fields trim(v, 'a', 'b') as t",
        ),
        (
            "a subnet test given three arguments",
            "fields isIpInSubnet(v, '10.0.0.0/8', 1) as i",
            TOO_MANY_ARGUMENTS,
            "fields isIpInSubnet(v, '10.0.0.0/8', 1) as i",
        ),
        (
            // The span is the command that writes the call, wherever in the pipeline it stands.
            "a call that is wrong further along the pipeline",
            "fields @message | stats sum(ispresent(v, note)) as n",
            TOO_MANY_ARGUMENTS,
            "stats sum(ispresent(v, note)) as n",
        ),
    ];

    for (case, query_string, label, clause) in refused {
        let (status, body) = logs
            .call(
                START,
                &json!({
                    "logGroupName": GROUP,
                    "startTime": window.0,
                    "endTime": window.1,
                    "queryString": query_string,
                }),
            )
            .await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with {body}"
        );
        let code = crate::harness::error_code(&body);
        assert_eq!(
            code, MALFORMED,
            "case {case:?}: expected {MALFORMED}, got {code} with {body}"
        );
        let said = body["message"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a refusal carries a message, got {body}"))
            .to_string();
        let sentence = without_sdk_envelope(case, &said, REFUSAL_STATUS, MALFORMED);
        // The clause at fault is the offending command, placed in the text the service
        // COMPILED: the clause the request's parameters stand for, then the submitted string.
        let at = query_string
            .rfind(clause)
            .unwrap_or_else(|| panic!("case {case:?}: the row's query carries {clause:?}"));
        let start = compiled_offset(&[GROUP], window.0, window.1, query_string)
            + query_string[..at].chars().count();
        let expected = format!(
            "{label} ([{start},{}])",
            start + clause.chars().count() - 1
        );
        assert_eq!(
            sentence, expected,
            "case {case:?}: expected {expected:?}, got {sentence:?}"
        );
        assert!(
            body["queryId"].is_null(),
            "case {case:?}: a refused start answers no queryId, got {body}"
        );
    }

    // A refused query was never started, so the group's report lists none of them.
    let described: Value = logs.ok(DESCRIBE, &json!({"logGroupName": GROUP})).await;
    assert!(
        described["queries"]
            .as_array()
            .is_none_or(|queries| queries.is_empty()),
        "case the refused queries: no query is recorded, got {described}"
    );
}

/// RULE: a function that computes over a GROUP — an aggregation, or one of the selections a
/// `stats` command computes — may be called only in a `stats` command, the one command of a
/// pipeline that folds a group: a call to one anywhere else compiles no query, so `StartQuery`
/// refuses it with the rule, the offending command and that command's span, and starts nothing.
#[tokio::test]
async fn an_aggregate_called_outside_a_stats_command_starts_no_query() {
    let logs = Logs::new();
    const GROUP: &str = "/call-arity/aggregate-place";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let now_secs = now_ms() / 1_000 + 1;
    let window = (now_secs - 60 * 60, now_secs);

    // (case, the query the language does not accept, the command the span covers). The rows
    // span which function is called — a selection by event time, a selection by sort order, a
    // total, a mean, a count — and which command writes it.
    let refused: Vec<(&str, &str, &str)> = vec![
        (
            "a selection by event time in a projection",
            "fields latest(amt) as newest",
            "fields latest(amt) as newest",
        ),
        (
            "a selection by sort order in a projection",
            "fields sortsFirst(v) as first_v",
            "fields sortsFirst(v) as first_v",
        ),
        (
            "a total in a projection",
            "fields sum(amt) as total",
            "fields sum(amt) as total",
        ),
        (
            "a mean in a record selection",
            "filter avg(ms) > 10",
            "filter avg(ms) > 10",
        ),
        (
            "a count in a projection further along the pipeline",
            "fields @message | fields count(*) as n",
            "fields count(*) as n",
        ),
        (
            "a selection in a display",
            "display earliest(amt)",
            "display earliest(amt)",
        ),
    ];

    for (case, query_string, clause) in refused {
        let (status, body) = logs
            .call(
                START,
                &json!({
                    "logGroupName": GROUP,
                    "startTime": window.0,
                    "endTime": window.1,
                    "queryString": query_string,
                }),
            )
            .await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with {body}"
        );
        let code = crate::harness::error_code(&body);
        assert_eq!(
            code, MALFORMED,
            "case {case:?}: expected {MALFORMED}, got {code} with {body}"
        );
        let said = body["message"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a refusal carries a message, got {body}"))
            .to_string();
        let sentence = without_sdk_envelope(case, &said, REFUSAL_STATUS, MALFORMED);
        let at = query_string
            .rfind(clause)
            .unwrap_or_else(|| panic!("case {case:?}: the row's query carries {clause:?}"));
        let start = compiled_offset(&[GROUP], window.0, window.1, query_string)
            + query_string[..at].chars().count();
        // The offending command is named with the blanks between its words taken out, which is
        // how this service names it for the other surface that can write one.
        let squeezed: String = clause.chars().filter(|c| !c.is_whitespace()).collect();
        let expected = format!(
            "{NO_AGGREGATE_ALLOWED}{squeezed} ([{start},{}])",
            start + clause.chars().count() - 1
        );
        assert_eq!(
            sentence, expected,
            "case {case:?}: expected {expected:?}, got {sentence:?}"
        );
        assert!(
            body["queryId"].is_null(),
            "case {case:?}: a refused start answers no queryId, got {body}"
        );
    }

    // A refused query was never started.
    let described: Value = logs.ok(DESCRIBE, &json!({"logGroupName": GROUP})).await;
    assert!(
        described["queries"]
            .as_array()
            .is_none_or(|queries| queries.is_empty()),
        "case the refused queries: no query is recorded, got {described}"
    );
}

/// What the rule does NOT refuse: every count each signature admits, the optional forms
/// included — so the arity check refuses no call the query language writes.
#[tokio::test]
async fn a_call_inside_its_signatures_argument_count_compiles() {
    let logs = Logs::new();
    const GROUP: &str = "/call-arity/accepted";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let now_secs = now_ms() / 1_000 + 1;
    let window = (now_secs - 60 * 60, now_secs);

    let accepted: Vec<(&str, &str)> = vec![
        ("a fromMillis over its one field", "fields fromMillis(ms) as t"),
        ("an isEmpty over its one field", "fields isempty(note) as e"),
        ("an unmask over its one field", "fields unmask(v) as u"),
        ("a strcontains over its two operands", "fields strcontains(v, 'a') as c"),
        (
            // The signature admits a third operand beside the two it needs.
            "a strcontains over three operands",
            "fields strcontains(v, 'a', 1) as c",
        ),
        ("a substring without its optional length", "fields substr(v, 0) as s"),
        ("a substring with it", "fields substr(v, 0, 2) as s"),
        ("a trim of white space", "fields trim(v) as t"),
        ("a trim of named characters", "fields trim(v, 'ab') as t"),
        ("a coalesce of two operands", "fields coalesce(v, note) as first"),
        ("a coalesce of three", "fields coalesce(v, note, ms) as first"),
        ("a row-wise greatest of two", "fields greatest(ms, 2) as most"),
        ("a row-wise greatest of three", "fields greatest(ms, 2, 3) as most"),
        ("a concatenation of three operands", "fields concat(v, '-', note) as joined"),
        (
            "a presence test inside an aggregate",
            "stats sum(ispresent(v)) as present",
        ),
    ];

    for (case, query_string) in accepted {
        let (status, body) = logs
            .call(
                START,
                &json!({
                    "logGroupName": GROUP,
                    "startTime": window.0,
                    "endTime": window.1,
                    "queryString": query_string,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the query to compile, got {status} with {body}"
        );
        assert!(
            body["queryId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: an accepted start answers a queryId, got {body}"
        );
    }
}
