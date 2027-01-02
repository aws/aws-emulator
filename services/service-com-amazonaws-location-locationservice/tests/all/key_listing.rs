// SPDX-License-Identifier: CC0-1.0

//! What `ListKeys` reports, end to end over the wire.
//!
//! RULE: the listing reports one entry per API key the account holds, in `KeyName` order, a
//! page at a time — a page carries at most the request's `MaxResults` entries and a
//! `NextToken` exactly when a further reportable key follows it — every entry repeats what
//! the create call PERSISTED, and a `Filter` narrows the listing to the keys in the state its
//! `KeyStatus` names: `Expired` the keys whose expiry has passed, `Active` the ones whose has
//! not, including a key created with no expiry at all.
//!
//! Every call goes through the shared harness (`crate::harness`), so each one is a separate
//! HTTP request against one shared engine: what the listing reports it read out of the store,
//! it did not echo back inside one request.
//!
//! The tables span what the rule generalises over: the number of keys held, the page size
//! (one entry per page, a non-divisor of the collection size, the exact size, the modelled
//! maximum and no `MaxResults` at all), the order the keys were created in against the order
//! they are listed in, which expiry form the create stated (an instant that has passed, one
//! still to come, `NoExpiry` true, and `NoExpiry` false beside no instant), whether the key
//! carries a description, how broad its restrictions are, the punctuation a `ResourceName`
//! admits
//! (`^[-._\w]+$`), each value of the `KeyStatus` filter and the request that states none, and
//! the shapes an unusable `NextToken` can take.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_location_locationservice::state;

use crate::harness::{
    call, emulator_with_engine, iso_millis, millis_of, next_token, wire_time, Answer, ACCOUNT,
    REGION,
};

/// Where the API keys of an account are bound (`CreateKey`'s own `@http` URI).
const KEYS_PATH: &str = "/metadata/v0/keys";

/// Where the listing is bound (`ListKeys`'s own `@http` URI).
const LIST_KEYS_PATH: &str = "/metadata/v0/list-keys";

/// The instant a key that never expires is reported at: the last instant the ISO 8601
/// `date-time` form this model's timestamps are rendered in can spell, which is what
/// `ListKeysResponseEntry$ExpireTime` — a REQUIRED member — answers for a key that has none.
const NO_EXPIRY_INSTANT: &str = "9999-12-31T23:59:59Z";

/// The sentence a `NextToken` this service never minted is refused with, written out as a
/// fixed string so a drift in the wording fails here.
const NEXT_TOKEN_NOT_VALID: &str = "'NextToken' must be a valid token.";

/// The members a listing entry carries for a key created without a description: the entry
/// shape's members (`smithy_query(query="shape", shape="ListKeysResponseEntry")`) less the
/// optional `Description`, which a key that carries none does not report.
const ENTRY_MEMBERS: &[&str] = &[
    "CreateTime",
    "ExpireTime",
    "KeyName",
    "Restrictions",
    "UpdateTime",
];

/// The two states a listing can be filtered on, from the model's `Status` enum
/// (`smithy_query(query="shape", shape="Status")`: "List all active API keys" /
/// "List all expired API keys").
const STATUS_ACTIVE: &str = "Active";
const STATUS_EXPIRED: &str = "Expired";

/// How a row states the instant its key stops authorizing calls.
#[derive(Debug, Clone, Copy)]
enum Expiry {
    /// An expiry instant that has already passed: the key is expired. `CreateKey` refuses
    /// an `ExpireTime` in the past, so such a key reaches that state the only way AWS
    /// produces one — the clock passing the instant its create set ([`Emulator::create_key`]).
    Past(&'static str),
    /// `ExpireTime` at an instant still to come: the key is active until then.
    Future(&'static str),
    /// `NoExpiry: true`, the member that asks for a key that never stops.
    Never,
    /// `NoExpiry: false` beside no instant at all, which is also a key that never stops.
    Unstated,
}

impl Expiry {
    /// The instant the listing must report as this key's expiry.
    fn reported(self) -> &'static str {
        match self {
            Expiry::Past(instant) | Expiry::Future(instant) => instant,
            Expiry::Never | Expiry::Unstated => NO_EXPIRY_INSTANT,
        }
    }

    /// The `KeyStatus` a key with this expiry is in.
    fn status(self) -> &'static str {
        match self {
            Expiry::Past(_) => STATUS_EXPIRED,
            _ => STATUS_ACTIVE,
        }
    }

    /// The members a `CreateKey` request states this expiry with.
    ///
    /// A row whose key must already be expired is created with [`AN_INSTANT_TO_COME`] and
    /// aged past it afterwards: the create itself is a request AWS serves.
    fn members(self) -> Vec<(&'static str, Value)> {
        match self {
            Expiry::Past(_) => vec![("ExpireTime", wire_time(AN_INSTANT_TO_COME))],
            Expiry::Future(instant) => vec![("ExpireTime", wire_time(instant))],
            Expiry::Never => vec![("NoExpiry", json!(true))],
            Expiry::Unstated => vec![("NoExpiry", json!(false))],
        }
    }
}

/// The `ExpireTime` a key that is to be aged past its expiry is created with: an instant
/// still to come, which is what `CreateKey` admits.
const AN_INSTANT_TO_COME: &str = "2031-01-02T03:04:05.678Z";

/// One key to create. The rows differ along the expiry form, the breadth of the
/// restrictions, whether a description is carried and the punctuation the name holds; they
/// are written in an order that is NOT name order, so a listing that reported insertion
/// order would fail.
struct KeyCase {
    name: &'static str,
    expiry: Expiry,
    /// `None` leaves the member out of the request, and then out of the entry too.
    description: Option<&'static str>,
    /// `ApiKeyRestrictions$AllowActions`.
    actions: &'static [&'static str],
    /// The resource part of each `ApiKeyRestrictions$AllowResources` ARN.
    resources: &'static [&'static str],
}

/// The create table, in creation order.
fn key_cases() -> &'static [KeyCase] {
    &[
        KeyCase {
            name: "zulu.key_9",
            expiry: Expiry::Future("2031-01-02T03:04:05.678Z"),
            description: Some("created first, listed last"),
            actions: &["geo:GetMap*"],
            resources: &["map/ExampleMap"],
        },
        KeyCase {
            name: "Alpha-Key",
            expiry: Expiry::Unstated,
            description: None,
            actions: &["geo:SearchPlaceIndexForText", "geo:GetPlace"],
            resources: &["place-index/ExampleIndex", "place-index/OtherIndex"],
        },
        KeyCase {
            name: "mike_3",
            expiry: Expiry::Past("2020-03-04T05:06:07.008Z"),
            description: Some(""),
            actions: &["geo-maps:GetTile"],
            resources: &["map/*"],
        },
        KeyCase {
            name: "bravo.2",
            expiry: Expiry::Never,
            description: Some("the second of the name order"),
            actions: &["geo:GetMapTile"],
            resources: &["map/ExampleMap*"],
        },
        KeyCase {
            name: "november-7",
            expiry: Expiry::Past("2024-12-31T23:59:59Z"),
            description: Some("an expired key"),
            actions: &["geo:SearchPlaceIndexForPosition"],
            resources: &["place-index/ExampleIndex"],
        },
    ]
}

/// The `Restrictions` one row states, which the listing must report back.
fn restrictions(case: &KeyCase) -> Value {
    json!({
        "AllowActions": case.actions,
        "AllowResources": case
            .resources
            .iter()
            .map(|resource| format!("arn:aws:geo:{REGION}:{ACCOUNT}:{resource}"))
            .collect::<Vec<String>>(),
    })
}

/// What one stored key must read back as, whichever page it is served on.
struct Stored {
    name: &'static str,
    expire_time: &'static str,
    status: &'static str,
    description: Option<&'static str>,
    restrictions: Value,
    create_time: i64,
}

fn create_body(case: &KeyCase) -> Value {
    let mut body = serde_json::Map::new();
    body.insert("KeyName".to_string(), json!(case.name));
    body.insert("Restrictions".to_string(), restrictions(case));
    for (member, value) in case.expiry.members() {
        body.insert(member.to_string(), value);
    }
    if let Some(description) = case.description {
        body.insert("Description".to_string(), json!(description));
    }
    Value::Object(body)
}

/// Create one key, answering the `CreateTime` it persisted.
///
/// A row whose key must already be EXPIRED is created with an instant still to come and then
/// aged: the STORED expiry is moved back to the instant the row names, which is what the
/// clock passing that instant would have left behind. `CreateKey` refuses an `ExpireTime`
/// that has already passed, so this is the only way an expired key exists at all — and the
/// store is reached for nothing else here.
async fn create_key(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    case: &KeyCase,
) -> i64 {
    let created = call(router, "POST", KEYS_PATH, Some(create_body(case))).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateKey must succeed, got {} {:?}",
        case.name, created.status, created.body
    );
    if let Expiry::Past(instant) = case.expiry {
        let stored = state::service_state(engine).expect("the service state is reachable");
        let mut guard = stored.lock();
        let key = guard
            .api_keys
            .get_mut(case.name)
            .unwrap_or_else(|| panic!("case {:?}: the create must have stored the key", case.name));
        key.expire_time = Some(iso_millis(instant));
    }
    millis_of(&created.json(), "CreateTime")
}

/// Create the first `count` rows of the table, answering what each must read back as, in NAME
/// order — the order the listing has to report them in.
async fn create_all(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    count: usize,
) -> Vec<Stored> {
    let mut stored = Vec::new();
    for case in key_cases().iter().take(count) {
        let create_time = create_key(router, engine, case).await;
        stored.push(Stored {
            name: case.name,
            expire_time: case.expiry.reported(),
            status: case.expiry.status(),
            description: case.description,
            restrictions: restrictions(case),
            create_time,
        });
    }
    stored.sort_by(|left, right| left.name.cmp(right.name));
    stored
}

/// One `ListKeys` call.
async fn list_keys(
    router: &MultiServiceRouter,
    max_results: Option<u32>,
    token: Option<&str>,
    status: Option<&str>,
) -> Answer {
    let mut body = serde_json::Map::new();
    if let Some(limit) = max_results {
        body.insert("MaxResults".to_string(), json!(limit));
    }
    if let Some(cursor) = token {
        body.insert("NextToken".to_string(), json!(cursor));
    }
    if let Some(key_status) = status {
        body.insert("Filter".to_string(), json!({ "KeyStatus": key_status }));
    }
    call(router, "POST", LIST_KEYS_PATH, Some(Value::Object(body))).await
}

/// The `Entries` of one served page.
fn page_entries(case: &str, answer: &Answer) -> Vec<Value> {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: ListKeys must be served, got {} {:?}",
        answer.status, answer.body
    );
    let body = answer.json();
    body.get("Entries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected an Entries list, got {body}"))
        .clone()
}

/// Every entry of the listing, walked across pages of `max_results`, asserting on the way
/// that no page is longer than the request allows.
async fn walk_pages(
    router: &MultiServiceRouter,
    max_results: Option<u32>,
    status: Option<&str>,
) -> Vec<Value> {
    let mut entries = Vec::new();
    let mut token: Option<String> = None;
    // A generous ceiling on the walk, so a cursor that never advances fails here instead of
    // looping forever.
    for page in 0..=(key_cases().len() + 2) {
        let case = format!("{max_results:?}/{status:?}/page {page}");
        let answer = list_keys(router, max_results, token.as_deref(), status).await;
        let served = page_entries(&case, &answer);
        if let Some(limit) = max_results {
            assert!(
                served.len() <= limit as usize,
                "case {case:?}: a page must carry at most {limit} entries, got {}",
                served.len()
            );
        }
        entries.extend(served);
        token = next_token(&answer);
        match &token {
            Some(cursor) => assert!(
                !cursor.is_empty(),
                "case {case:?}: a served cursor must be a usable token, got {cursor:?}"
            ),
            None => return entries,
        }
    }
    panic!("case {max_results:?}/{status:?}: the token chain did not end");
}

/// The member names of a JSON object.
fn members(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

/// The names a listing reported, in the order it reported them.
fn listed_names(entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| entry.get("KeyName").and_then(Value::as_str).map(str::to_string))
        .collect()
}

/// Assert one listing against what the creates persisted.
fn assert_listing(case: &str, entries: &[Value], stored: &[&Stored]) {
    assert_eq!(
        entries.len(),
        stored.len(),
        "case {case:?}: expected {} entries, got {entries:?}",
        stored.len()
    );
    for (entry, want) in entries.iter().zip(stored.iter()) {
        let row = format!("{case}/{}", want.name);
        let mut expected_members: BTreeSet<String> = ENTRY_MEMBERS
            .iter()
            .map(|member| (*member).to_string())
            .collect();
        if want.description.is_some() {
            expected_members.insert("Description".to_string());
        }
        assert_eq!(
            members(entry),
            expected_members,
            "case {row:?}: expected the entry members {expected_members:?}, got {entry}"
        );
        assert_eq!(
            entry.get("KeyName").and_then(Value::as_str),
            Some(want.name),
            "case {row:?}: the listing must report the keys in name order, got {entry}"
        );
        assert_eq!(
            entry.get("Description").and_then(Value::as_str),
            want.description,
            "case {row:?}: expected the stored Description {:?}, got {entry}",
            want.description
        );
        assert_eq!(
            entry.get("Restrictions"),
            Some(&want.restrictions),
            "case {row:?}: expected the stored Restrictions {}, got {entry}",
            want.restrictions
        );
        // `millis_of` fails unless the member is an ISO 8601 date-time STRING, so this pins
        // the wire form as well as the instant.
        assert_eq!(
            millis_of(entry, "ExpireTime"),
            iso_millis(want.expire_time),
            "case {row:?}: expected the expiry {:?}, got {entry}",
            want.expire_time
        );
        assert_eq!(
            millis_of(entry, "CreateTime"),
            want.create_time,
            "case {row:?}: expected the CreateTime the create call reported, got {entry}"
        );
        assert_eq!(
            millis_of(entry, "UpdateTime"),
            want.create_time,
            "case {row:?}: a never-updated key's UpdateTime must equal its CreateTime {}, \
             got {entry}",
            want.create_time
        );
    }
}

/// RULE: the listing reports every stored key, in name order, however the pages are cut.
#[tokio::test]
async fn a_listing_reports_every_stored_key_on_every_page_size() {
    let total = key_cases().len();
    // Collection sizes spanning none held, one held, and the whole table.
    for held in [0, 1, total] {
        let (router, engine) = emulator_with_engine();
        let stored = create_all(&router, &engine, held).await;
        let expected: Vec<&Stored> = stored.iter().collect();

        // Page sizes spanning one entry per page, a non-divisor of the collection size, the
        // exact size, the modelled maximum (`MaxResults` is `range 1..100`) and no
        // `MaxResults` at all.
        for max_results in [
            Some(1),
            Some(2),
            Some(u32::try_from(total).expect("the table fits")),
            Some(100),
            None,
        ] {
            let entries = walk_pages(&router, max_results, None).await;
            let case = format!("{held} held/{max_results:?}");
            assert_listing(&case, &entries, &expected);
        }
    }
}

/// RULE: a page carries a `NextToken` exactly when a further key follows it.
#[tokio::test]
async fn a_cursor_is_served_exactly_while_keys_remain() {
    let (router, engine) = emulator_with_engine();
    let stored = create_all(&router, &engine, key_cases().len()).await;

    // One entry per page: every page but the last names the next one.
    let mut token: Option<String> = None;
    for (index, want) in stored.iter().enumerate() {
        let case = format!("entry {index}");
        let answer = list_keys(&router, Some(1), token.as_deref(), None).await;
        let entries = page_entries(&case, &answer);
        assert_eq!(
            entries.len(),
            1,
            "case {case:?}: expected one entry per page, got {entries:?}"
        );
        assert_eq!(
            entries[0].get("KeyName").and_then(Value::as_str),
            Some(want.name),
            "case {case:?}: expected the page to start at {:?}, got {:?}",
            want.name,
            entries[0]
        );
        token = next_token(&answer);
        let last = index + 1 == stored.len();
        assert_eq!(
            token.is_none(),
            last,
            "case {case:?}: a cursor must be served exactly while keys remain, got {token:?}"
        );
    }

    // The whole account in one page: nothing follows it, so no cursor.
    let whole = list_keys(&router, Some(100), None, None).await;
    assert_eq!(
        next_token(&whole),
        None,
        "case \"one page holding everything\": expected no NextToken, got {:?}",
        whole.body
    );

    // Nothing held at all: an empty page and no cursor.
    let (empty, _) = emulator_with_engine();
    let answer = list_keys(&empty, None, None, None).await;
    let entries = page_entries("an empty account", &answer);
    assert!(
        entries.is_empty(),
        "case \"an empty account\": expected no entries, got {entries:?}"
    );
    assert_eq!(
        next_token(&answer),
        None,
        "case \"an empty account\": expected no NextToken, got {:?}",
        answer.body
    );
}

/// RULE: a `Filter` narrows the listing to the keys in the state its `KeyStatus` names — a
/// key whose expiry has passed is `Expired`, every other key is `Active`, including one
/// created with no expiry at all — and the narrowing holds however the pages are cut.
#[tokio::test]
async fn the_filter_reports_only_the_keys_in_the_state_it_names() {
    let (router, engine) = emulator_with_engine();
    let stored = create_all(&router, &engine, key_cases().len()).await;

    // The rows are the filter's own value set and the request that states no filter at all.
    for status in [None, Some(STATUS_ACTIVE), Some(STATUS_EXPIRED)] {
        let expected: Vec<&Stored> = stored
            .iter()
            .filter(|want| status.is_none_or(|asked| want.status == asked))
            .collect();
        assert!(
            !expected.is_empty(),
            "case {status:?}: the table must hold a key in every state the filter names"
        );
        // Page sizes spanning one entry per page, a non-divisor of the filtered size, and no
        // `MaxResults` at all: the filter decides which keys are reported, not which page
        // they are reported on.
        for max_results in [Some(1), Some(2), None] {
            let case = format!("{status:?}/{max_results:?}");
            let entries = walk_pages(&router, max_results, status).await;
            assert_listing(&case, &entries, &expected);
        }
    }

    // Every key is in exactly one of the two states, so the two filtered listings partition
    // the unfiltered one.
    let active = listed_names(&walk_pages(&router, Some(2), Some(STATUS_ACTIVE)).await);
    let expired = listed_names(&walk_pages(&router, Some(2), Some(STATUS_EXPIRED)).await);
    let mut together: Vec<String> = active.iter().chain(expired.iter()).cloned().collect();
    together.sort();
    let all = listed_names(&walk_pages(&router, None, None).await);
    assert_eq!(
        together, all,
        "case \"the two states together\": expected {all:?}, got {together:?}"
    );
}

/// RULE: the listing reads the store, so a key created after a page was served is listed by
/// the next call and a deleted one is listed by none — and stops being described too.
#[tokio::test]
async fn the_listing_follows_creates_and_deletes() {
    let (router, engine) = emulator_with_engine();
    let stored = create_all(&router, &engine, 3).await;
    let mut expected: Vec<String> = stored.iter().map(|row| row.name.to_string()).collect();
    let first = listed_names(&walk_pages(&router, None, None).await);
    assert_eq!(
        first, expected,
        "case \"the first listing\": expected {expected:?}, got {first:?}"
    );

    // A key created after that listing.
    let added = KeyCase {
        name: "added-after",
        expiry: Expiry::Future("2032-05-06T07:08:09.010Z"),
        description: Some("created after the first listing"),
        actions: &["geo:GetMap*"],
        resources: &["map/ExampleMap"],
    };
    create_key(&router, &engine, &added).await;
    expected.push(added.name.to_string());
    expected.sort();
    let after_create = listed_names(&walk_pages(&router, Some(2), None).await);
    assert_eq!(
        after_create, expected,
        "case \"after the create\": expected {expected:?}, got {after_create:?}"
    );

    // Deleting each key in turn takes it out of the listing and leaves the rest where they
    // were — and the deleted name no longer describes.
    while let Some(gone) = expected.first().cloned() {
        let deleted = call(&router, "DELETE", &format!("{KEYS_PATH}/{gone}"), None).await;
        assert_eq!(
            deleted.status, 200,
            "case {gone:?}: DeleteKey must succeed, got {} {:?}",
            deleted.status, deleted.body
        );
        expected.remove(0);

        let described = call(&router, "GET", &format!("{KEYS_PATH}/{gone}"), None).await;
        assert_eq!(
            described.status, 404,
            "case {gone:?}: a deleted key must stop describing, got {} {:?}",
            described.status, described.body
        );
        let remaining = listed_names(&walk_pages(&router, Some(1), None).await);
        assert_eq!(
            remaining, expected,
            "case \"after deleting {gone}\": expected {expected:?}, got {remaining:?}"
        );
    }
}

/// RULE: a `NextToken` this service did not mint is refused as a bad member rather than read
/// as a page key, so a client is never silently handed the wrong page.
#[tokio::test]
async fn a_token_this_service_never_issued_is_refused() {
    let (router, engine) = emulator_with_engine();
    create_all(&router, &engine, key_cases().len()).await;

    for (case, token) in [
        ("a client-invented token", "YXBpLWtleXM"),
        ("a bare key name", "bravo.2"),
        ("a cursor of another resource kind", "geofence-collections:bravo.2"),
        ("a cursor of the tracker listing", "trackers:bravo.2"),
        ("a cursor of the position history", "device-positions:0"),
        ("a cursor tag with no key", "api-keys:"),
        ("a cursor tag with no separator", "api-keysbravo.2"),
    ] {
        let refused = list_keys(&router, Some(2), Some(token), None).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected a 400 refusal, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?} ({:?})",
            refused.error_code(),
            refused.body
        );
        assert_eq!(
            refused.message(),
            NEXT_TOKEN_NOT_VALID,
            "case {case:?}: expected message {NEXT_TOKEN_NOT_VALID:?}, got {:?}",
            refused.message()
        );
        let body = refused.json();
        assert_eq!(
            body.get("reason").and_then(Value::as_str),
            Some("FieldValidationFailed"),
            "case {case:?}: expected reason FieldValidationFailed, got {body}"
        );
        assert_eq!(
            body.get("fieldList")
                .and_then(Value::as_array)
                .map(|entries| entries
                    .iter()
                    .map(|entry| (
                        entry.get("name").and_then(Value::as_str).unwrap_or_default(),
                        entry
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                    ))
                    .collect::<Vec<_>>()),
            Some(vec![("NextToken", NEXT_TOKEN_NOT_VALID)]),
            "case {case:?}: fieldList must name NextToken and repeat the sentence, got {body}"
        );
    }
}

/// RULE: the listing is a report, so reading it changes nothing a later caller sees.
#[tokio::test]
async fn listing_does_not_change_what_a_later_caller_sees() {
    let (router, engine) = emulator_with_engine();
    let stored = create_all(&router, &engine, key_cases().len()).await;
    let expected: Vec<&Stored> = stored.iter().collect();

    let first = list_keys(&router, None, None, None).await.json();
    for round in 1..=3 {
        // A full walk in small pages, and a filtered one, between the repeats, so neither a
        // cursor nor a filter can be what moves the store on.
        assert_listing(
            &format!("walk {round}"),
            &walk_pages(&router, Some(2), None).await,
            &expected,
        );
        walk_pages(&router, Some(1), Some(STATUS_EXPIRED)).await;

        let again = list_keys(&router, None, None, None).await;
        assert_eq!(
            again.json(),
            first,
            "round {round}: the listing must report the same page every time, got {:?}",
            again.body
        );
    }

    // And the describe read of each key still reports what the create stored.
    for want in &stored {
        let described = call(&router, "GET", &format!("{KEYS_PATH}/{}", want.name), None).await;
        assert_eq!(
            described.status, 200,
            "case {:?}: DescribeKey must still succeed, got {} {:?}",
            want.name, described.status, described.body
        );
        let described = described.json();
        assert_eq!(
            millis_of(&described, "CreateTime"),
            want.create_time,
            "case {:?}: the listing must not change the stored CreateTime, got {described}",
            want.name
        );
        assert_eq!(
            millis_of(&described, "ExpireTime"),
            iso_millis(want.expire_time),
            "case {:?}: the listing must not change the stored ExpireTime, got {described}",
            want.name
        );
    }
}
