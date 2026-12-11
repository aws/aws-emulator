// SPDX-License-Identifier: CC0-1.0

//! WHICH stored kinds of this service release their `clientToken` mapping, and what this
//! store's prose is allowed to say about it.
//!
//! The RULE under test: a kind's `clientToken` mapping is released with the record it
//! names for every kind this service models a DELETE of, so such a kind's token map cannot
//! outlive its records; a kind no delete removes releases nothing, and its own quota bounds
//! its map through the one entry each create remembers. So every prose statement of that
//! rule which generalises it over the store's kinds has to carry the carve-out — a reader
//! of the general statement is otherwise told a map is released that nothing releases, and
//! the two levels of one rule disagree.
//!
//! Both halves are DERIVED from this crate rather than written out here:
//!
//! * which kinds keep a token map, off the `pub <kind>_tokens: ClientTokens` fields of the
//!   state struct;
//! * which of them RELEASE it, off the code that hands that field to the removal routine or
//!   calls `release` on it.
//!
//! So a kind added to the store, or a delete added for the kind that has none, moves both
//! lists and the cases below follow, instead of a hand-kept list going quietly short — the
//! derivation `sibling_census_completeness.rs` and `miss_rule_prose_census.rs` apply to the
//! other censuses of this crate.
//!
//! The last case closes the loop on the wire, so the derived classification is the
//! emulator's behaviour and not just its prose: every kind replays its token, the kinds the
//! derivation calls released lose the mapping with the record a delete removes, and the
//! carve-out kind — the one the service serves no delete of — still answers from the record
//! its token named. `client_token_release_under_the_quota.rs` owns the counting half of the
//! same rule (one entry per surviving record, at the quota); each suite in this crate
//! carries its own request harness, so this one does too.
//!
//! The prose this suite reads is the STORE's, not the handlers': `miss_rule_prose_census.rs`
//! derives the handlers' and suites' statements of the miss rule, and holds every suite that
//! takes its readings to censusing by that derivation and to embedding no source of its own,
//! which is the opposite of what this suite does — so its readings are not taken here. Its
//! `module_doc_paragraphs` also stops at the first `##` heading, while the statement under
//! test stands BELOW one, so the reading below is of sections and `///` blocks, and
//! [`the_reading_finds_a_section_an_item_doc_and_nothing_quoted_in_the_code`] pins it.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The store under test, pinned at COMPILE time rather than read from disk when the test
/// runs, so the suite checks the source it was built from and touches no filesystem.
const STATE_SOURCE: &str = include_str!("../../src/state.rs");

/// The path the assertions name, so a failure says which file to edit.
const STATE_PATH: &str = "src/state.rs";

/// The tail of the state-struct field that holds one kind's client-token map. The kind is
/// what stands in front of it.
const TOKEN_FIELD_TAIL: &str = "_tokens: ClientTokens,";

/// The heading of the module-doc section that states this rule at the file's top level: the
/// general statement the per-type one has to agree with.
const RULE_SECTION: &str = "## The idempotency token";

/// The type the rule lives on, as its declaration spells it: the per-type statement.
const RULE_TYPE: &str = "pub struct ClientTokens(";

/// What the reading calls the module doc above its first `##` heading.
const MODULE_SUMMARY: &str = "the module doc's summary";

/// The phrasings that mark a doc as being about the `clientToken` rule rather than about
/// another map of this store (the third-party token sessions keep their own). Compared
/// against the doc lowercased, so `clientToken` is matched by its lowercase form.
const CLIENT_TOKEN_MARKERS: [&str; 3] = ["clienttoken", "client token", "token map"];

/// The phrasings that mark a doc as stating the RELEASE half of the rule: that a mapping is
/// given up with the record, and so cannot outlive it.
const RELEASE_MARKERS: [&str; 3] = ["releas", "forgotten", "outlive"];

/// The phrasings this store's prose generalises a rule over its KINDS with. A doc that uses
/// none of them states the rule for the one kind it documents, which no carve-out is owed
/// for; a doc that uses one states it for the family, and the family has an exception.
const KIND_UNIVERSALS: [&str; 6] = [
    "every create",
    "every stored kind",
    "every kind",
    "no kind",
    "every remove",
    "every resource of this service",
];

/// One documented thing of the store: what it documents (a module-doc heading, or the line
/// of the item the doc stands above) and the prose itself.
#[derive(Debug)]
struct DocBlock {
    about: String,
    text: String,
}

impl DocBlock {
    /// Whether this doc states the release half of the token rule and generalises it over
    /// the store's kinds — the one criterion the census below is derived by.
    fn generalises_the_release_rule(&self) -> bool {
        let lowercase = self.text.to_lowercase();
        let names = |markers: &[&str]| markers.iter().any(|marker| lowercase.contains(marker));
        names(&CLIENT_TOKEN_MARKERS) && names(&RELEASE_MARKERS) && names(&KIND_UNIVERSALS)
    }
}

/// Every doc block of `source`: the sections of its module doc (split at the `## ` headings
/// it is written in), and every `///` block with the item line it stands above.
///
/// A doc block ends at the first line that is neither another doc line nor an attribute nor
/// blank; that line is what the block documents. The module doc ends at the first line of
/// code, so a doc line quoted inside a string literal further down the file is code.
fn doc_blocks(source: &str) -> Vec<DocBlock> {
    let mut blocks: Vec<DocBlock> = Vec::new();
    let mut module_heading = String::from(MODULE_SUMMARY);
    let mut module_text = String::new();
    let mut in_module_doc = false;
    let mut module_doc_done = false;
    let mut item_doc: Vec<&str> = Vec::new();

    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some(text) = trimmed.strip_prefix("//!") {
            if module_doc_done {
                continue;
            }
            in_module_doc = true;
            let text = text.trim();
            if let Some(heading) = text.strip_prefix("## ") {
                blocks.push(DocBlock {
                    about: std::mem::replace(&mut module_heading, format!("## {heading}")),
                    text: std::mem::take(&mut module_text),
                });
                continue;
            }
            if text.is_empty() {
                // A blank doc line separates paragraphs; a section is read as one statement,
                // so nothing is kept for it.
                continue;
            }
            if !module_text.is_empty() {
                module_text.push(' ');
            }
            module_text.push_str(text);
            continue;
        }
        if in_module_doc && !module_doc_done && !trimmed.is_empty() {
            blocks.push(DocBlock {
                about: std::mem::take(&mut module_heading),
                text: std::mem::take(&mut module_text),
            });
            module_doc_done = true;
        }
        if let Some(text) = trimmed.strip_prefix("///") {
            let text = text.trim();
            if !text.is_empty() {
                item_doc.push(text);
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("#[") {
            continue;
        }
        if !item_doc.is_empty() {
            blocks.push(DocBlock {
                about: trimmed.to_string(),
                text: item_doc.join(" "),
            });
            item_doc.clear();
        }
    }
    blocks
}

/// Every line of a file that is CODE: a comment or doc line is dropped, so prose that NAMES
/// a field is never read as code that writes it.
fn code_lines(source: &str) -> impl Iterator<Item = &str> {
    source
        .lines()
        .map(str::trim_start)
        .filter(|line| !line.starts_with("//"))
}

/// Every stored kind that keeps a client-token map, as the store spells the kind: read off
/// the state struct's `pub <kind>_tokens: ClientTokens,` fields.
fn token_kinds(source: &str) -> Vec<String> {
    let mut kinds: Vec<String> = code_lines(source)
        .filter_map(|line| {
            let field = line.strip_prefix("pub ")?;
            let kind = field.strip_suffix(TOKEN_FIELD_TAIL)?;
            (!kind.is_empty()).then(|| kind.to_string())
        })
        .collect();
    kinds.sort();
    assert!(
        kinds.len() >= 2,
        "{STATE_PATH}: expected the state struct to hold a client-token map per stored \
         kind (`pub <kind>{TOKEN_FIELD_TAIL}`), got {kinds:?}"
    );
    kinds
}

/// Whether anything in the store RELEASES one kind's token map: the field is handed to the
/// removal routine, or `release` is called on it. A kind this service models no delete of
/// does neither.
fn releases_its_tokens(source: &str, kind: &str) -> bool {
    let markers = [
        format!("&mut self.{kind}_tokens,"),
        format!("self.{kind}_tokens.release("),
    ];
    code_lines(source).any(|line| markers.iter().any(|marker| line.contains(marker)))
}

/// The kinds that keep a token map, split by whether anything releases it.
fn released_and_carved_out() -> (Vec<String>, Vec<String>) {
    let (released, carved_out): (Vec<String>, Vec<String>) = token_kinds(STATE_SOURCE)
        .into_iter()
        .partition(|kind| releases_its_tokens(STATE_SOURCE, kind));
    assert!(
        !released.is_empty(),
        "{STATE_PATH}: expected the kinds a delete removes to release their token maps, \
         found none"
    );
    (released, carved_out)
}

/// The words this store's prose names one kind by: the field's name with its underscores
/// spoken as spaces (`codegen_job` is "codegen job").
fn kind_phrase(kind: &str) -> String {
    kind.replace('_', " ")
}

/// One row of the reading's table: the case it stands for, the source to read, and the doc
/// blocks the reading must find in it — what each documents, and its prose.
type ReadingRow = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// The READING the census is derived by, over synthetic sources, so the derivation cannot
/// go short and report a vacuous pass.
///
/// The rows differ along what the reading generalises over: where a doc stands (the module
/// doc's summary, a section under a `##` heading, above an item), what stands between an item
/// doc and its item, whether a `//!` line is prose or text quoted inside the code, and a file
/// that documents nothing at all.
#[test]
fn the_reading_finds_a_section_an_item_doc_and_nothing_quoted_in_the_code() {
    let rows: [ReadingRow; 5] = [
        (
            "the module doc's summary",
            "//! What the store holds.\n\nuse std::fmt;\n",
            &[(MODULE_SUMMARY, "What the store holds.")],
        ),
        (
            "a statement in a section under a heading",
            "//! What the store holds.\n//!\n//! ## The idempotency token\n//!\n\
             //! A token names\n//! the record it created.\n\nuse std::fmt;\n",
            &[
                (MODULE_SUMMARY, "What the store holds."),
                (RULE_SECTION, "A token names the record it created."),
            ],
        ),
        (
            "an item doc, with an attribute between it and its item",
            "/// The map.\n#[derive(Debug, Default)]\npub struct ClientTokens(Map);\n",
            &[("pub struct ClientTokens(Map);", "The map.")],
        ),
        (
            "a doc line quoted inside the code below the module doc",
            "//! The summary.\n\n\
             const EXAMPLE: &str = \"//! every kind releases its client token map\";\n",
            &[(MODULE_SUMMARY, "The summary.")],
        ),
        ("a file that documents nothing", "fn main() {}\n", &[]),
    ];

    for (case, source, expected) in rows {
        let read: Vec<(String, String)> = doc_blocks(source)
            .into_iter()
            .map(|block| (block.about, block.text))
            .collect();
        let want: Vec<(String, String)> = expected
            .iter()
            .map(|(about, text)| (about.to_string(), text.to_string()))
            .collect();
        assert_eq!(
            read, want,
            "case {case:?}: expected the reading to find {want:?}, got {read:?}"
        );
    }
}

/// The criterion counts a general statement of the RELEASE rule and nothing else. The rows
/// differ along what it generalises over: whether the release half is stated at all, whether
/// the statement reaches over the store's kinds or covers the one kind it documents, and
/// whether it is about the `clientToken` maps or another map of this store.
#[test]
fn the_criterion_counts_a_general_statement_of_the_release_rule_and_nothing_else() {
    let rows: [(&str, bool, &str); 6] = [
        (
            "the rule, generalised over every create",
            true,
            "Every create of this service that carries a `clientToken` remembers it the \
             same way, and the mapping is released with the record.",
        ),
        (
            "the rule, generalised over every stored kind",
            true,
            "The one shape every stored kind holds the mapping in: it is forgotten when \
             the record is removed, so a token map cannot outlive the records its entries \
             name.",
        ),
        (
            "the release rule stated for ONE kind's records",
            false,
            "Every record it bounds is released by `DeleteForm`, which also forgets that \
             form's client tokens.",
        ),
        (
            "a statement over the kinds that is not about releasing",
            false,
            "Every kind's map is one of these, and the map it holds is private to this \
             module.",
        ),
        (
            "a release stated over another map of this store",
            false,
            "Each entry is released by `expire_provider_token_sessions` as soon as its \
             access token has run out.",
        ),
        (
            "the replay half alone",
            false,
            "The record one `clientToken` already created in the app environment the \
             create addressed, if that token has been seen there.",
        ),
    ];

    for (case, expected, text) in rows {
        let block = DocBlock {
            about: case.to_string(),
            text: text.to_string(),
        };
        let counted = block.generalises_the_release_rule();
        assert_eq!(
            counted, expected,
            "case {case:?}: expected the criterion to count this doc as a general \
             statement of the release rule = {expected}, got {counted} for {text:?}"
        );
    }
}

/// Every prose statement that generalises the release rule over the store's kinds names the
/// kind nothing releases — so the general statement and the per-kind one cannot disagree
/// about which maps a removal releases.
///
/// The two levels the rule is written at are both held to it: the module-doc section that
/// states it for the file, and the doc on the type the rule lives on. Which statements those
/// are is derived by the criterion above, so a third one written later is held too.
#[test]
fn every_general_statement_of_the_release_rule_names_the_kind_nothing_releases() {
    let (released, carved_out) = released_and_carved_out();
    let blocks = doc_blocks(STATE_SOURCE);
    let general: Vec<&DocBlock> = blocks
        .iter()
        .filter(|block| block.generalises_the_release_rule())
        .collect();
    let stating: Vec<&str> = general.iter().map(|block| block.about.as_str()).collect();

    assert!(
        general.len() >= 2,
        "{STATE_PATH}: this store states the token rule at more than one level, so the \
         derivation must find those statements, got {stating:?}"
    );
    for level in [RULE_SECTION, RULE_TYPE] {
        assert!(
            stating.iter().any(|about| about.starts_with(level)),
            "{STATE_PATH}: the statement at {level:?} generalises this rule over the \
             store's kinds, so the derivation must hold it, got {stating:?}"
        );
    }

    for block in general {
        let case = &block.about;
        for kind in &carved_out {
            let phrase = kind_phrase(kind);
            assert!(
                block.text.to_lowercase().contains(&phrase),
                "case {case:?}: nothing releases the {phrase} token map, so a statement of \
                 the release rule over every kind must name the {phrase} as the carve-out; \
                 got {:?}",
                block.text
            );
        }
        for kind in &released {
            let phrase = kind_phrase(kind);
            let denial = format!("nothing releases its {phrase}");
            assert!(
                !block.text.to_lowercase().contains(&denial),
                "case {case:?}: a delete of the {phrase} releases its tokens, so no \
                 statement may carve it out; got {:?}",
                block.text
            );
        }
    }
}

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app environment every case addresses. The app id is spelled for `AppId`'s
/// `^d[a-z0-9]+$` pattern, which this service's `appId` labels are constrained by.
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The record id the answer carries, or the empty string: every create and every read
    /// of these kinds binds its record to `@httpPayload`, so the body IS the record.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "amplifyuibuilder.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_AMPLIFYUIBUILDER);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// The collection element a kind is addressed under, from the kind as the store spells it:
/// its name with underscores as hyphens, pluralised the way this service's REST URIs spell
/// it (`codegen_job` is `codegen-jobs`; see this crate's `OPERATIONS.md`).
fn collection_of(kind: &str) -> String {
    format!("{}s", kind.replace('_', "-"))
}

fn collection_uri(kind: &str) -> String {
    format!(
        "/app/{APP_ID}/environment/{ENVIRONMENT}/{}",
        collection_of(kind)
    )
}

/// The smallest payload a kind's create accepts: every member its `...ToCreate` (or
/// `StartCodegenJobData`) shape requires and nothing a case is not about. A codegen job
/// carries no name.
fn payload(kind: &str, name: &str) -> Value {
    match kind {
        "component" => json!({
            "name": name,
            "componentType": "View",
            "properties": {},
            "variants": [],
            "overrides": {},
            "bindingProperties": {},
        }),
        "form" => json!({
            "name": name,
            "formActionType": "create",
            "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
            "fields": {},
            "style": {},
            "sectionalElements": {},
            "schemaVersion": "1.0",
        }),
        "theme" => json!({"name": name, "values": []}),
        "codegen_job" => json!({"renderConfig": {"react": {}}}),
        other => panic!(
            "the derivation named the kind {other:?}, which this harness must be able to \
             create: add its create payload"
        ),
    }
}

async fn create(router: &MultiServiceRouter, kind: &str, name: &str, token: &str) -> Answer {
    let uri = format!("{}?clientToken={token}", collection_uri(kind));
    call(router, "POST", &uri, Some(payload(kind, name))).await
}

async fn create_ok(
    router: &MultiServiceRouter,
    case: &str,
    kind: &str,
    name: &str,
    token: &str,
) -> String {
    let answer = create(router, kind, name, token).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: a create of a {kind} under token {token:?} must answer HTTP 200, \
         got {} with {:?}",
        answer.status, answer.body
    );
    let id = answer.id();
    assert!(
        !id.is_empty(),
        "case {case:?}: a create of a {kind} must report the id it minted, got {:?}",
        answer.body
    );
    id
}

async fn read(router: &MultiServiceRouter, kind: &str, id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("{}/{id}", collection_uri(kind)),
        None,
    )
    .await
}

async fn delete(router: &MultiServiceRouter, kind: &str, id: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("{}/{id}", collection_uri(kind)),
        None,
    )
    .await
}

/// The derived classification IS the emulator's behaviour. Every kind that keeps a token
/// map answers a retry from the record the token named; a kind the derivation calls
/// released gives that mapping up with the record its delete removes, so the same token
/// mints a new record afterwards; and the carved-out kind — the one this service serves no
/// delete of — keeps answering from the record its token named.
#[tokio::test]
async fn a_kind_releases_its_token_only_where_a_delete_removes_its_record() {
    let (released, carved_out) = released_and_carved_out();
    let token = "a-token-this-case-reuses";

    for kind in released.iter().chain(carved_out.iter()) {
        let releases = released.contains(kind);
        let case = format!("{kind}: a token reused after the record it named was deleted");
        let router = emulator();

        let created = create_ok(&router, &case, kind, "Named", token).await;
        let replayed = create_ok(&router, &case, kind, "Named", token).await;
        assert_eq!(
            replayed, created,
            "case {case:?}: a retry under the same token must answer from the record it \
             named ({created:?}), got {replayed:?}"
        );

        let removal = delete(&router, kind, &created).await;
        if !releases {
            // Nothing releases this kind's map because nothing removes its records: the
            // service models no delete of it, so the request reaches no operation.
            assert_ne!(
                removal.status, 200,
                "case {case:?}: this service models no delete of a {kind}, so the request \
                 must not be served, got {:?}",
                removal.body
            );
            let still_there = read(&router, kind, &created).await;
            assert_eq!(
                still_there.status, 200,
                "case {case:?}: the record must still be stored, got {} with {:?}",
                still_there.status, still_there.body
            );
            let after = create_ok(&router, &case, kind, "Named", token).await;
            assert_eq!(
                after, created,
                "case {case:?}: nothing released the mapping, so the token must still \
                 answer from {created:?}, got {after:?}"
            );
            continue;
        }

        assert_eq!(
            removal.status, 200,
            "case {case:?}: the delete of {created:?} must answer HTTP 200, got {} with {:?}",
            removal.status, removal.body
        );
        let gone = read(&router, kind, &created).await;
        assert_eq!(
            gone.status, 404,
            "case {case:?}: the deleted record must answer HTTP 404, got {} with {:?}",
            gone.status, gone.body
        );
        let reminted = create_ok(&router, &case, kind, "Named", token).await;
        assert_ne!(
            reminted, created,
            "case {case:?}: the mapping was released with the record, so the token must \
             mint a new one rather than report {created:?}"
        );
        let readable = read(&router, kind, &reminted).await;
        assert_eq!(
            readable.status, 200,
            "case {case:?}: the re-minted {reminted:?} must read back, got {} with {:?}",
            readable.status, readable.body
        );
    }
}
