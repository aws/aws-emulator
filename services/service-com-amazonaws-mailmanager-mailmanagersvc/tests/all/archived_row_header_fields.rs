// SPDX-License-Identifier: CC0-1.0

//! What an archived message's `Row` reports of the ADDRESS-LIST and MESSAGE-ID header fields
//! of the document that was delivered — `Row$ReplyTo` and `Row$References` — and how a search
//! over those two attributes reads them.
//!
//! RULE: a `Row` list member read off a header field carries one entry per value the field
//! states, in the order it states them, bounded by the member's modelled `length(max 100)`, and
//! is absent for a document that states the field not at all; a `CONTAINS` condition over such
//! an attribute is evaluated against every one of those entries.
//!
//! The table spans what the rule generalises over: a field naming one value and several, a
//! display name beside an address, a field folded across continuation lines, a document naming
//! neither field, and a field naming one value past the modelled bound. The last row is then
//! driven through the wire — `StartArchiveSearch` and `GetArchiveSearchResults` over
//! `MultiServiceRouter::dispatch` — so what the search reports of those members is pinned on
//! the emulator's HTTP behaviour and not on an internal helper.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::state::received_message::{
    DeliveredMessage, ReadMessage,
};
use service_com_amazonaws_mailmanager_mailmanagersvc::state::{self, ArchivedMessageRecord};
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the suite signs for.
const REGION: &str = "eu-west-1";

/// The most entries `Row$ReplyTo` and `Row$References` carry: both are modelled
/// `length(max 100)`.
const MAX_LIST_ENTRIES: usize = 100;

/// The instant the archived message of the wire row was received, in epoch milliseconds.
const RECEIVED_AT_MILLIS: i64 = 1_761_000_000_000;

/// How long the wire row waits for the search job's completion to fall due. Generously past the
/// service's own span, since what is waited for is a CONDITION and not a duration.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How often it looks again while waiting for that condition.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `SearchState` a job reports once its completion has fallen due.
const SEARCH_STATE_COMPLETED: &str = "COMPLETED";

/// One emulator holding one MailManager service on one shared engine.
struct Harness {
    router: MultiServiceRouter,
    /// The SAME engine the service is mounted on, so the suite can place in this service's
    /// store the archived mail only a message ARRIVING would write.
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below is
        // not this process's signing key.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Call one operation and return `(http status, parsed body)`.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            json!({})
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation that must answer 200, and return its body.
    async fn served(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, out) = self.call(operation, body.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must answer 200 for {body}, got {status} {out:?}"
        );
        out
    }
}

/// The envelope of every delivery below: the fields a `Row` reads off a document are what the
/// rows differ in, so the envelope is the same for all of them.
fn delivery(raw: &str) -> DeliveredMessage {
    DeliveredMessage {
        ingress_point_id: "ingress-point-of-the-suite".to_string(),
        helo: Some("mail.example.net".to_string()),
        mail_from: "bounce@example.net".to_string(),
        recipients: vec!["ops@example.com".to_string()],
        raw: raw.as_bytes().to_vec(),
        over_tls: true,
        tls_wrapped: false,
        authenticated: false,
    }
}

/// A document carrying `fields` as its header and a one-line body.
fn document(fields: &[String]) -> String {
    format!(
        "From: alice@example.com\r\nTo: ops@example.com\r\nSubject: Threaded\r\n{}\r\n\r\nbody\r\n",
        fields
            .iter()
            .map(|field| format!("{field}\r\n"))
            .collect::<String>()
    )
}

/// One address or message id per entry, numbered so a reader can tell them apart.
fn many(template: &str, count: usize) -> Vec<String> {
    (0..count)
        .map(|index| template.replace("{}", &format!("{index:03}")))
        .collect()
}

#[test]
fn an_archived_row_reports_the_reply_to_and_references_the_document_states() {
    /// One row: `(case, the header fields the document states, the expected `ReplyTo`, the
    /// expected `References`)`.
    type Case = (
        &'static str,
        Vec<String>,
        Option<Vec<String>>,
        Option<Vec<String>>,
    );

    let hundred_addresses = many("reply-{}@example.com", MAX_LIST_ENTRIES);
    let hundred_ids = many("<ref-{}@example.com>", MAX_LIST_ENTRIES);
    let one_past_the_bound_addresses = many("reply-{}@example.com", MAX_LIST_ENTRIES + 1);
    let one_past_the_bound_ids = many("<ref-{}@example.com>", MAX_LIST_ENTRIES + 1);

    let cases: Vec<Case> = vec![
        (
            "neither field stated at all",
            vec![],
            None,
            None,
        ),
        (
            "one address and one message id",
            vec![
                "Reply-To: support@example.com".to_string(),
                "References: <first@example.com>".to_string(),
            ],
            Some(vec!["support@example.com".to_string()]),
            Some(vec!["<first@example.com>".to_string()]),
        ),
        (
            "a display name beside the address, and several message ids",
            vec![
                "Reply-To: Example Support <support@example.com>".to_string(),
                "References: <first@example.com> <second@example.com>".to_string(),
            ],
            Some(vec!["support@example.com".to_string()]),
            Some(vec![
                "<first@example.com>".to_string(),
                "<second@example.com>".to_string(),
            ]),
        ),
        (
            "several addresses in one field",
            vec![
                "Reply-To: one@example.com, Two <two@example.com>, three@example.net".to_string(),
            ],
            Some(vec![
                "one@example.com".to_string(),
                "two@example.com".to_string(),
                "three@example.net".to_string(),
            ]),
            None,
        ),
        (
            "both fields folded across continuation lines",
            vec![
                "Reply-To: one@example.com,\r\n two@example.com".to_string(),
                "References: <first@example.com>\r\n <second@example.com>".to_string(),
            ],
            Some(vec![
                "one@example.com".to_string(),
                "two@example.com".to_string(),
            ]),
            Some(vec![
                "<first@example.com>".to_string(),
                "<second@example.com>".to_string(),
            ]),
        ),
        (
            "exactly the modelled bound of entries",
            vec![
                format!("Reply-To: {}", hundred_addresses.join(", ")),
                format!("References: {}", hundred_ids.join(" ")),
            ],
            Some(hundred_addresses.clone()),
            Some(hundred_ids.clone()),
        ),
        (
            "one entry past the modelled bound keeps the bound",
            vec![
                format!("Reply-To: {}", one_past_the_bound_addresses.join(", ")),
                format!("References: {}", one_past_the_bound_ids.join(" ")),
            ],
            Some(hundred_addresses),
            Some(hundred_ids),
        ),
    ];

    for (case, fields, expected_reply_to, expected_references) in cases {
        let raw = document(&fields);
        let row = ReadMessage::read(raw.as_bytes()).row(&delivery(&raw), "arn:of:the:rule:set");
        assert_eq!(
            row.reply_to, expected_reply_to,
            "case {case:?}: expected ReplyTo {expected_reply_to:?}, got {:?}",
            row.reply_to
        );
        assert_eq!(
            row.references, expected_references,
            "case {case:?}: expected References {expected_references:?}, got {:?}",
            row.references
        );
    }
}

#[tokio::test]
async fn a_search_over_reply_to_and_references_reads_every_entry_of_the_field() {
    let harness = Harness::new();
    let out = harness
        .served("the wire row", "CreateArchive", json!({ "ArchiveName": "threaded" }))
        .await;
    let archive_id = out["ArchiveId"]
        .as_str()
        .expect("CreateArchive returns an ArchiveId")
        .to_string();

    // The one message of the archive, read off a document that states both fields with more
    // than one entry: the LAST entry of each is what the conditions below match, so a search
    // that evaluated only the first would report nothing.
    let raw = document(&[
        "Reply-To: desk@example.com, Example Support <support@example.com>".to_string(),
        "References: <first@example.com> <second@example.com>".to_string(),
    ]);
    let archived_message_id = "am-of-the-threaded-document";
    {
        let store = state::service_state(&*harness.engine).expect("this service's store");
        let mut store = store.lock();
        store.archived_messages.insert(
            archived_message_id.to_string(),
            ArchivedMessageRecord {
                archived_message_id: archived_message_id.to_string(),
                archive_id: archive_id.clone(),
                received_at_millis: RECEIVED_AT_MILLIS,
                metadata: ReadMessage::read(raw.as_bytes())
                    .row(&delivery(&raw), "arn:of:the:rule:set"),
                content: None,
            },
        );
    }

    // One row: `(case, the attribute to search, the value a condition looks for)`.
    let cases: Vec<(&str, &str, &str)> = vec![
        ("the last address of Reply-To", "REPLY_TO", "support@"),
        ("the first address of Reply-To", "REPLY_TO", "desk@"),
        ("the last message id of References", "REFERENCES", "second@"),
        ("the first message id of References", "REFERENCES", "first@"),
    ];

    for (case, attribute, wanted) in cases {
        let started = harness
            .served(
                case,
                "StartArchiveSearch",
                json!({
                    "ArchiveId": archive_id,
                    "FromTimestamp": RECEIVED_AT_MILLIS as f64 / 1000.0,
                    "ToTimestamp": RECEIVED_AT_MILLIS as f64 / 1000.0,
                    "MaxResults": 10,
                    "Filters": {
                        "Include": [{
                            "StringExpression": {
                                "Evaluate": { "Attribute": attribute },
                                "Operator": "CONTAINS",
                                "Values": [wanted],
                            }
                        }],
                    },
                }),
            )
            .await;
        let search_id = started["SearchId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: StartArchiveSearch returned no SearchId"))
            .to_string();

        let results = results_once_completed(&harness, case, &search_id).await;
        let rows = results["Rows"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: Rows must be a list, got {results:?}"));
        let reported: Vec<&str> = rows
            .iter()
            .filter_map(|row| row["ArchivedMessageId"].as_str())
            .collect();
        assert_eq!(
            reported,
            vec![archived_message_id],
            "case {case:?}: expected the threaded message to be reported, got {results:?}"
        );
        assert_eq!(
            rows[0]["ReplyTo"],
            json!(["desk@example.com", "support@example.com"]),
            "case {case:?}: the row must report every Reply-To address, got {:?}",
            rows[0]
        );
        assert_eq!(
            rows[0]["References"],
            json!(["<first@example.com>", "<second@example.com>"]),
            "case {case:?}: the row must report every References message id, got {:?}",
            rows[0]
        );
    }
}

/// `GetArchiveSearchResults` on `search_id`, looked at again until the job's completion has
/// fallen due or [`COMPLETION_DEADLINE`] passes. The CONDITION is waited for, never a fixed
/// time.
async fn results_once_completed(harness: &Harness, case: &str, search_id: &str) -> Value {
    let deadline = Instant::now() + COMPLETION_DEADLINE;
    loop {
        let read = harness
            .served(case, "GetArchiveSearch", json!({ "SearchId": search_id }))
            .await;
        if read["Status"]["State"].as_str() == Some(SEARCH_STATE_COMPLETED) {
            return harness
                .served(
                    case,
                    "GetArchiveSearchResults",
                    json!({ "SearchId": search_id }),
                )
                .await;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the search never reported {SEARCH_STATE_COMPLETED}, last read \
             {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
