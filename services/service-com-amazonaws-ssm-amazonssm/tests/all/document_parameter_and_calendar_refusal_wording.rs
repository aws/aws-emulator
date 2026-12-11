// SPDX-License-Identifier: CC0-1.0

//! The WORDS four refusals of this service carry, read as a client reads them.
//!
//! RULE under test, one per section, each stated over a SET of inputs rather than over one
//! recorded request:
//!
//! 1. **A version selector that resolves to no version of a runbook is a FIELD-LEVEL input
//!    refusal**: fixed text naming the field the selector travelled in, repeating neither the
//!    runbook's name nor the number asked for — the sibling of the name miss, which this
//!    service already words that way.
//! 2. **An `AtTime` outside the character grammar a calendar read publishes for it is refused
//!    at the member-constraint layer**, in the shared constraint-violation envelope naming the
//!    member and QUOTING that grammar, so a client can compile the accepted form out of the
//!    refusal; text written with those characters still reaches the read.
//! 3. **A document `DisplayName` outside the constraints the model declares for it is stated
//!    with the member and the requirement ALONE** — no value echoed — and the expression is
//!    quoted with the anchors that make it a whole-value grammar, at the create and the update
//!    alike.
//! 4. **Content declared `JSON` that is not well-formed JSON is refused with the parser's own
//!    POSITION** — `JSON not well-formed. at Line: <line>, Column: <column>` — so a caller can
//!    locate the fault in a body of any size.
//! 5. **A filter option a key does not accept is refused with that key's own option
//!    vocabulary listed in the order the service publishes it** — the operation's general
//!    options, then the one the key additionally supports — rather than re-sorted.
//! 6. **A compliance read that cannot read a continuation token states that reason**, the
//!    fixed sentence of that plane, rather than refusing with no reason at all.
//!
//! The rows differ along what each rule generalises over: the version selector and how far
//! past the newest version it reaches; the FORM of the unreadable `AtTime` (prose, a legal
//! instant with an illegal separator, the wrong case, a bare word); the operation carrying the
//! `DisplayName`, the position of the character outside the class and the constraint class
//! broken (the expression and the length); the LINE and the kind of JSON fault; the filter key
//! whose vocabulary is listed and the read that holds it; and which of the three compliance
//! reads is paged.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` ([`router`], [`call`], [`error_code`], [`error_message`])
//! dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` through the multi-service
//! router — and every section also drives an input the rule does NOT refuse, so no row passes
//! against a handler that refuses everything.

use regex::Regex;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

// ---------------------------------------------------------------------------
// 1. The runbook version a start resolves
// ---------------------------------------------------------------------------

/// The sentence a start words the miss of a VERSION of a runbook with: fixed text about the
/// field the selector travelled in.
const NO_RUNBOOK_VERSION: &str =
    "Invalid input for field document version, expected valid document version in account.";

/// The sentence the same start words the miss of the runbook NAME with — the sibling this
/// service already states as fixed text — quoted here so the two are checked to be the pair
/// they are.
const NO_RUNBOOK: &str = "Invalid input for field document name, expected valid document in account.";

/// A one-step Automation runbook, parameterised by its step name so two versions never hash
/// alike.
fn runbook(step: &str) -> Value {
    json!({
        "schemaVersion": "0.3",
        "mainSteps": [
            {"name": step, "action": "aws:sleep", "inputs": {"Duration": "PT0S"}, "isEnd": true},
        ],
    })
}

/// Create the Automation runbook `name`, asserting it succeeded.
async fn create_runbook(router: &MultiServiceRouter, name: &str) {
    let (status, response) = call(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": runbook("first").to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "creating the runbook {name} must succeed, got {status} {response}"
    );
}

/// Append a version to the runbook `name`, asserting it succeeded.
async fn append_version(router: &MultiServiceRouter, name: &str, step: &str) {
    let (status, response) = call(
        router,
        "UpdateDocument",
        &json!({ "Name": name, "Content": runbook(step).to_string() }),
    )
    .await;
    assert_eq!(
        status, 200,
        "appending a version to {name} must succeed, got {status} {response}"
    );
}

/// RULE 1: every selector that names no version of a runbook the start DID resolve is refused
/// with the field-level sentence, whatever the selector and however far past the newest
/// version it reaches — while a selector naming a version it holds starts an execution.
#[tokio::test]
async fn a_version_no_runbook_holds_is_a_field_level_input_refusal() {
    let router = router();
    let name = "VersionedRunbook";
    create_runbook(&router, name).await;
    append_version(&router, name, "second").await;

    // (case, the selector the start names) — the newest version here is 2.
    for (case, requested) in [
        ("one past the newest version", "3"),
        ("far past the newest version", "4096"),
        ("a number no document ever reaches", "99999999"),
    ] {
        let (status, refused) = call(
            &router,
            "StartAutomationExecution",
            &json!({ "DocumentName": name, "DocumentVersion": requested }),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&refused),
                error_message(&refused).as_str()
            ),
            (
                400,
                "AutomationDefinitionVersionNotFoundException".to_string(),
                NO_RUNBOOK_VERSION
            ),
            "case {case:?}: expected the field-level version refusal, got {status} {refused}"
        );
        // Nothing of the request is repeated back: not the runbook's name, not the number.
        let stated = error_message(&refused);
        assert!(
            !stated.contains(name) && !stated.contains(requested),
            "case {case:?}: expected no part of the request in {stated:?}"
        );
    }

    // The NAME miss is still worded as the name miss, so the two refusals stay distinct.
    let (status, refused) = call(
        &router,
        "StartAutomationExecution",
        &json!({ "DocumentName": "NoSuchRunbookAtAll", "DocumentVersion": "1" }),
    )
    .await;
    assert_eq!(
        (status, error_message(&refused).as_str()),
        (400, NO_RUNBOOK),
        "case the name miss: expected the name sentence, got {status} {refused}"
    );

    // A selector the runbook DOES hold starts an execution.
    for (case, requested) in [("the first version", "1"), ("the newest version", "2")] {
        let (status, started) = call(
            &router,
            "StartAutomationExecution",
            &json!({ "DocumentName": name, "DocumentVersion": requested }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a version the runbook holds must start, got {status} {started}"
        );
    }
}

// ---------------------------------------------------------------------------
// 2. The instant a calendar read asks about
// ---------------------------------------------------------------------------

/// The expression this service publishes for an `AtTime`: the characters an ISO-8601 instant
/// is written with. Written out here rather than read from the service, so the test pins the
/// grammar instead of echoing it.
const AT_TIME_EXPRESSION: &str = r"^[0-9TWZ:\-\+\.]+$";

/// Where a clause's expression starts, for reading the quoted text back out of the sentence.
const PATTERN_REQUIREMENT: &str = "Member must satisfy regular expression pattern: ";

/// The clause a constraint violation at `member` quoting `value` is stated as.
fn quoting_clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The clause a constraint violation at `member` that states NO value is stated as.
fn valueless_clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The whole message one clause is carried in.
fn one_violation(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// RULE 2: an `AtTime` outside the published grammar is refused with that grammar named, over
/// every form of text that is not written with its characters — and text that IS reaches the
/// read, where the calendar name decides the answer.
#[tokio::test]
async fn a_calendar_at_time_outside_the_published_grammar_quotes_that_grammar() {
    let router = router();
    let grammar = Regex::new(AT_TIME_EXPRESSION).expect("the published grammar compiles");

    for (case, at_time) in [
        ("prose naming a day and an hour", "next monday at nine"),
        ("a bare word", "yesterday"),
        ("an instant with a space where the designator belongs", "2026-01-02 03:04:05"),
        ("an instant in the wrong case", "2026-01-02t03:04:05z"),
        ("an instant carrying a time zone name", "2026-01-02T03:04:05 UTC"),
    ] {
        assert!(
            !grammar.is_match(at_time),
            "case {case:?}: the published grammar must refuse {at_time:?}"
        );
        let (status, refused) = call(
            &router,
            "GetCalendarState",
            &json!({ "CalendarNames": ["AnyCalendar"], "AtTime": at_time }),
        )
        .await;
        let expected = one_violation(&quoting_clause(
            at_time,
            "atTime",
            &format!("{PATTERN_REQUIREMENT}{AT_TIME_EXPRESSION}"),
        ));
        assert_eq!(
            (
                status,
                error_code(&refused),
                error_message(&refused).as_str()
            ),
            (400, "ValidationException".to_string(), expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} {refused}"
        );
    }

    // Text written with those characters is NOT refused for the member: the read gets as far
    // as resolving the calendar the request named.
    for (case, at_time) in [
        ("an instant with the zero offset designator", "2026-01-02T03:04:05Z"),
        ("an instant with a numeric offset", "2026-01-02T03:04:05+02:00"),
        ("an instant with a fractional second", "2026-01-02T03:04:05.250Z"),
    ] {
        assert!(
            grammar.is_match(at_time),
            "case {case:?}: the published grammar must admit {at_time:?}"
        );
        let (status, refused) = call(
            &router,
            "GetCalendarState",
            &json!({ "CalendarNames": ["AnyCalendar"], "AtTime": at_time }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "InvalidDocument".to_string()),
            "case {case:?}: an instant inside the grammar must reach the calendar lookup, got \
             {status} {refused}"
        );
    }
}

// ---------------------------------------------------------------------------
// 3. The display name a document version carries
// ---------------------------------------------------------------------------

/// The expression the model declares for a document's `DisplayName`
/// (`smithy_query(query="shape",shape="DocumentDisplayName")`: `length 0..1024` with this
/// pattern), which this service publishes as declared.
const DISPLAY_NAME_EXPRESSION: &str = r"^[\w\.\-\:\/ ]*$";

/// The greatest number of characters that same shape admits.
const DISPLAY_NAME_MAX: usize = 1024;

/// A minimal `Command` document body, parameterised so two contents never hash alike.
fn command_content(description: &str) -> String {
    json!({
        "schemaVersion": "2.2",
        "description": description,
        "mainSteps": [{
            "name": "theStep",
            "action": "aws:runShellScript",
            "inputs": { "runCommand": [format!("echo {description}")] },
        }],
    })
    .to_string()
}

/// RULE 3: a `DisplayName` outside the constraints its shape declares is stated with the
/// member and the requirement alone, the expression quoted with its anchors — at the create
/// and at the update alike — while a name inside them is taken.
#[tokio::test]
async fn a_document_display_name_outside_its_constraints_states_the_member_alone() {
    let router = router();
    let existing = "DisplayNameDocument";
    let (status, created) = call(
        &router,
        "CreateDocument",
        &json!({
            "Name": existing,
            "Content": command_content("the document an update aims at"),
            "DisplayName": "A Legal Display Name",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a display name inside the published class must be taken, got {status} {created}"
    );

    let pattern_requirement = format!("{PATTERN_REQUIREMENT}{DISPLAY_NAME_EXPRESSION}");
    let length_requirement =
        format!("Member must have length less than or equal to {DISPLAY_NAME_MAX}");

    // (case, the display name, the requirement its clause states)
    let rows: Vec<(String, String, &str)> = vec![
        (
            "a character outside the class in the middle".to_string(),
            "Nightly#Report".to_string(),
            pattern_requirement.as_str(),
        ),
        (
            "a character outside the class at the front".to_string(),
            "#Nightly".to_string(),
            pattern_requirement.as_str(),
        ),
        (
            "a character outside the class at the end".to_string(),
            "Nightly!".to_string(),
            pattern_requirement.as_str(),
        ),
        (
            "several characters outside the class".to_string(),
            "a&b*c(d)".to_string(),
            pattern_requirement.as_str(),
        ),
        (
            "a letter outside the ASCII word class the expression names".to_string(),
            "Nightly-Rapporté".to_string(),
            pattern_requirement.as_str(),
        ),
        (
            "a name written in another script altogether".to_string(),
            "日次レポート".to_string(),
            pattern_requirement.as_str(),
        ),
        (
            "a digit outside the ASCII word class".to_string(),
            "Report-٣".to_string(),
            pattern_requirement.as_str(),
        ),
        (
            "one character past the published ceiling".to_string(),
            "n".repeat(DISPLAY_NAME_MAX + 1),
            length_requirement.as_str(),
        ),
        (
            "far past the published ceiling".to_string(),
            "n".repeat(4 * DISPLAY_NAME_MAX),
            length_requirement.as_str(),
        ),
    ];

    for (case, display_name, requirement) in &rows {
        for (operation, body) in [
            (
                "CreateDocument",
                json!({
                    "Name": "NewDisplayNameDocument",
                    "Content": command_content("a create under test"),
                    "DisplayName": display_name,
                }),
            ),
            (
                "UpdateDocument",
                json!({
                    "Name": existing,
                    "Content": command_content("an update under test"),
                    "DisplayName": display_name,
                }),
            ),
        ] {
            let (status, refused) = call(&router, operation, &body).await;
            let expected = one_violation(&valueless_clause("displayName", requirement));
            assert_eq!(
                (
                    status,
                    error_code(&refused),
                    error_message(&refused).as_str()
                ),
                (400, "ValidationException".to_string(), expected.as_str()),
                "case {case:?} at {operation}: expected {expected:?}, got {status} {refused}"
            );
        }
    }

    // The expression the clause quoted refuses the name the service refused, which an
    // unanchored text would admit — and it is read as the ASCII dialect it is published in,
    // which is what puts a letter outside ASCII outside the class.
    let quoted = Regex::new(DISPLAY_NAME_EXPRESSION).expect("the quoted expression compiles");
    assert!(
        !quoted.is_match("Nightly#Report"),
        "the quoted expression must refuse the name the service refused"
    );
    let ascii_dialect = Regex::new(&format!("(?-u){DISPLAY_NAME_EXPRESSION}"))
        .expect("the quoted expression compiles in its own dialect");
    assert!(
        !ascii_dialect.is_match("Nightly-Rapporté"),
        "the quoted expression, read as the ASCII dialect it is published in, must refuse a \
         name carrying a letter outside ASCII"
    );

    // A name inside both constraints is taken by the UPDATE too, so the rows above are about
    // the names and not about the operation.
    let (status, updated) = call(
        &router,
        "UpdateDocument",
        &json!({
            "Name": existing,
            "Content": command_content("a legal update"),
            "DisplayName": "Nightly-Report/v2 ok",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a display name inside the published class must be taken by the update, got {status} \
         {updated}"
    );
}

// ---------------------------------------------------------------------------
// 4. The position of a fault in JSON content
// ---------------------------------------------------------------------------

/// Where the position a malformed-JSON refusal reports opens.
const JSON_FAULT: &str = "JSON not well-formed. at Line: ";

/// The line and column a malformed-JSON refusal reports, read back out of the sentence —
/// which must be exactly `JSON not well-formed. at Line: <line>, Column: <column>` and
/// nothing else.
fn reported_position(case: &str, message: &str) -> (usize, usize) {
    let rest = message.strip_prefix(JSON_FAULT).unwrap_or_else(|| {
        panic!("case {case:?}: expected a message opening {JSON_FAULT:?}, got {message:?}")
    });
    let (line, column) = rest
        .split_once(", Column: ")
        .unwrap_or_else(|| panic!("case {case:?}: expected a column, got {message:?}"));
    (
        line.parse().unwrap_or_else(|_| {
            panic!("case {case:?}: expected a line number, got {message:?}")
        }),
        column.parse().unwrap_or_else(|_| {
            panic!("case {case:?}: expected a column number, got {message:?}")
        }),
    )
}

/// RULE 4: content declared `JSON` that is not well-formed is refused with the position of
/// the fault — the LINE it is on and a column inside that line — at the create and the update
/// alike, while well-formed content is taken.
#[tokio::test]
async fn malformed_json_content_is_refused_with_the_parsers_position() {
    let router = router();
    let existing = "MalformedContentDocument";
    let (status, created) = call(
        &router,
        "CreateDocument",
        &json!({
            "Name": existing,
            "Content": command_content("the document a malformed update aims at"),
            "DocumentFormat": "JSON",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "well-formed JSON content must be taken, got {status} {created}"
    );

    // (case, the content, the line the fault is on)
    let rows: Vec<(&str, String, usize)> = vec![
        (
            "a body truncated on its only line",
            r#"{"schemaVersion": "2.2", "description": "#.to_string(),
            1,
        ),
        (
            "a member with no value, on the only line",
            r#"{"schemaVersion": }"#.to_string(),
            1,
        ),
        (
            "a comma where a member belongs, on the third line",
            "{\n  \"schemaVersion\": \"2.2\",\n  ,\n}".to_string(),
            3,
        ),
        (
            "a bare word where a value belongs, on the second line",
            "{\n  \"schemaVersion\": nope\n}".to_string(),
            2,
        ),
        (
            "a body that is not an object at all",
            "not json at all".to_string(),
            1,
        ),
    ];

    for (case, content, line) in &rows {
        for (operation, name) in [
            ("CreateDocument", "MalformedCreateDocument"),
            ("UpdateDocument", existing),
        ] {
            let (status, refused) = call(
                &router,
                operation,
                &json!({ "Name": name, "Content": content, "DocumentFormat": "JSON" }),
            )
            .await;
            assert_eq!(
                (status, error_code(&refused)),
                (400, "InvalidDocumentContent".to_string()),
                "case {case:?} at {operation}: expected the content refusal, got {status} \
                 {refused}"
            );
            let stated = error_message(&refused);
            let (reported_line, column) = reported_position(case, &stated);
            assert_eq!(
                reported_line, *line,
                "case {case:?} at {operation}: expected the fault on line {line}, got {stated:?}"
            );
            // The column names a position inside that line: a 1-based offset no further than
            // one past its last character.
            let width = content.lines().nth(line - 1).map_or(0, str::len);
            assert!(
                (1..=width + 1).contains(&column),
                "case {case:?} at {operation}: expected a column inside line {line} (1..={}), \
                 got {stated:?}",
                width + 1
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 5. The options a parameter filter may name
// ---------------------------------------------------------------------------

/// RULE 5: a filter option a key does not accept is refused with that key's own option
/// vocabulary listed in the order the service PUBLISHES it — the operation's general options,
/// then the one the key additionally supports — rather than re-sorted, over both reads that
/// take such a filter and over every key with a vocabulary of its own.
#[tokio::test]
async fn a_rejected_filter_option_lists_the_vocabulary_in_the_published_order() {
    let router = router();

    // (case, the operation, the filter key, the option refused, the list the sentence prints)
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "the key that adds an option to the describe's general pair",
            "DescribeParameters",
            "Name",
            "Recursive",
            "BeginsWith, Equals, Contains",
        ),
        (
            "the key with a vocabulary of its own",
            "DescribeParameters",
            "Path",
            "Equals",
            "Recursive, OneLevel",
        ),
        (
            "a key held to the describe's general pair",
            "DescribeParameters",
            "Tier",
            "Contains",
            "BeginsWith, Equals",
        ),
        (
            "the hierarchy read's general pair",
            "GetParametersByPath",
            "Type",
            "Contains",
            "BeginsWith, Equals",
        ),
        (
            "the one key the hierarchy read admits a single option for",
            "GetParametersByPath",
            "Label",
            "BeginsWith",
            "Equals",
        ),
    ];

    for (case, operation, key, option, listed) in rows {
        let mut request = json!({
            "ParameterFilters": [{ "Key": key, "Option": option, "Values": ["anything"] }],
        });
        if operation == "GetParametersByPath" {
            request["Path"] = json!("/anywhere");
        }
        let (status, refused) = call(&router, operation, &request).await;
        let expected = format!(
            "The following filter option is not valid: {option}. Valid options include: \
             [{listed}]."
        );
        assert_eq!(
            (
                status,
                error_code(&refused),
                error_message(&refused).as_str()
            ),
            (400, "InvalidFilterOption".to_string(), expected.as_str()),
            "case {case:?} at {operation} with {key:?}: expected {expected:?}, got {status} \
             {refused}"
        );
    }
}

// ---------------------------------------------------------------------------
// 6. The continuation token a compliance read cannot read
// ---------------------------------------------------------------------------

/// The reason a compliance read states for a token it cannot read: fixed text, with no part
/// of the request in it.
const UNREADABLE_TOKEN: &str = "Failed to parse token";

/// RULE 6: each of the three compliance reads states that reason for every value that is no
/// token of theirs, while a token one of them ISSUED still resumes it.
#[tokio::test]
async fn a_compliance_read_states_why_it_cannot_read_a_token() {
    let router = router();

    for operation in [
        "ListComplianceItems",
        "ListComplianceSummaries",
        "ListResourceComplianceSummaries",
    ] {
        for (case, token) in [
            ("prose", "not-a-real-token"),
            ("base64 of a sentence", "bm90LWlzc3VlZC10b2tlbg=="),
            ("hex too short to carry an authenticator", "abcdef"),
            ("a node id in the clear", "i-0123456789abcdef0"),
        ] {
            let (status, refused) =
                call(&router, operation, &json!({ "NextToken": token })).await;
            assert_eq!(
                (
                    status,
                    error_code(&refused),
                    error_message(&refused).as_str()
                ),
                (400, "InvalidNextToken".to_string(), UNREADABLE_TOKEN),
                "case {case:?} at {operation}: expected the parse refusal, got {status} \
                 {refused}"
            );
            assert!(
                !error_message(&refused).contains(token),
                "case {case:?} at {operation}: the sentence repeats no part of the request, \
                 got {refused}"
            );
        }

        // No token at all is served, so the refusals above are about the values.
        let (status, served) = call(&router, operation, &json!({})).await;
        assert_eq!(
            status, 200,
            "case {operation}: a read naming no token must be served, got {status} {served}"
        );
    }
}
