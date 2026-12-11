// SPDX-License-Identifier: CC0-1.0

//! Keyword configurations on an origination identity, end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rules under test:
//!
//! * a keyword configuration is a sub-resource of ONE origination identity the account
//!   holds: `PutKeyword` persists the keyword's message and action on that identity's
//!   record and answers from what it wrote, so every later read reports it and another
//!   identity reports none of it;
//! * a keyword is addressed by its text WITHOUT regard to case, so a second put of the same
//!   keyword replaces the configuration the identity held instead of adding a second one;
//! * a put against an identity the account holds no resource under is the modelled
//!   not-found, and one against a number that belongs to a pool is the modelled conflict:
//!   neither writes anything;
//! * `DescribeKeywords` reports the stored configurations of one identity, narrowed by
//!   `Keywords`, by `Filters` and by page.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::sync::Arc;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use sms_voice::ops::types::KEYWORD_ACTION_VALUES;
use sms_voice::state::{DEFAULT_KEYWORD_ACTION, MAX_KEYWORDS_PER_ORIGINATION_IDENTITY};
use smithy_server_runtime::MultiServiceRouter;

/// The region these tests sign for, so the ARNs under assertion are not the default one.
const REGION: &str = "eu-west-1";

/// The account id every emulated ARN carries.
const ACCOUNT_ID: &str = emulator_server::EMULATOR_ACCOUNT_ID;

/// One keyword as a read reports it: `(Keyword, KeywordMessage, KeywordAction)`.
type ReportedKeyword = (String, String, String);

/// One emulator: the shared engine plus a router with only this service mounted.
///
/// The engine handle is kept alongside the router so a test can write a state no modelled
/// operation of this slice reaches yet (a number's pool membership) into the same store the
/// handlers read, the way they reach it.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests assert behaviour, not signatures; the emulator verifies signatures
        // itself and a service never checks them.
        router.set_request_authentication(false);
        router.register_service(sms_voice::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Call one operation and answer `(http status, parsed JSON body)`.
    async fn call(&self, operation: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("PinpointSMSVoiceV2.{operation}"))
            // The SigV4 credential scope is what routes the request to this service and
            // what names the region its ARNs carry.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation and require HTTP 200, reporting the body when it is not.
    async fn ok(&self, operation: &str, body: serde_json::Value) -> serde_json::Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// Lease one phone number and answer the three forms that name it:
    /// `(PhoneNumberId, PhoneNumberArn, PhoneNumber)`.
    async fn lease(&self) -> (String, String, String) {
        let leased = self
            .ok(
                "RequestPhoneNumber",
                serde_json::json!({
                    "IsoCountryCode": "US",
                    "MessageType": "TRANSACTIONAL",
                    "NumberCapabilities": ["SMS"],
                    "NumberType": "SIMULATOR",
                }),
            )
            .await;
        (
            member(&leased, "PhoneNumberId"),
            member(&leased, "PhoneNumberArn"),
            member(&leased, "PhoneNumber"),
        )
    }

    /// Put one keyword on an identity, answering `(http status, body)` either way.
    async fn put(
        &self,
        identity: &str,
        keyword: &str,
        message: &str,
        action: Option<&str>,
    ) -> (u16, serde_json::Value) {
        let mut body = serde_json::json!({
            "OriginationIdentity": identity,
            "Keyword": keyword,
            "KeywordMessage": message,
        });
        if let Some(action) = action {
            body["KeywordAction"] = serde_json::json!(action);
        }
        self.call("PutKeyword", body).await
    }

    /// Put one keyword and require it to be accepted.
    async fn put_ok(
        &self,
        identity: &str,
        keyword: &str,
        message: &str,
        action: Option<&str>,
    ) -> serde_json::Value {
        let (status, body) = self.put(identity, keyword, message, action).await;
        assert_eq!(
            status, 200,
            "PutKeyword {keyword:?}: expected HTTP 200, got {status} with {body}"
        );
        body
    }

    /// Every keyword one identity holds, as a read reports them, with no narrowing.
    async fn described(&self, identity: &str) -> Vec<ReportedKeyword> {
        let described = self
            .ok(
                "DescribeKeywords",
                serde_json::json!({"OriginationIdentity": identity}),
            )
            .await;
        reported_keywords(&described)
    }

    /// Make a stored number a member of a pool, which no operation of this slice does yet:
    /// `AssociateOriginationIdentity` is still a scaffold, so the membership the refusal
    /// below weighs is written straight into the store the handler reads.
    fn join_pool(&self, phone_number_id: &str, pool_id: &str) {
        let store = sms_voice::state::service_state(&*self.engine).expect("this service's store");
        let mut state = store.lock();
        let record = state
            .phone_numbers
            .get_mut(phone_number_id)
            .unwrap_or_else(|| panic!("the store holds the leased number {phone_number_id}"));
        record.pool_id = Some(pool_id.to_string());
    }
}

/// A string member of a response body.
fn member(body: &serde_json::Value, name: &str) -> String {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {name} in {body}"))
        .to_string()
}

/// The wire error code of a failed call (`__type`, with any namespace prefix dropped).
fn error_code(body: &serde_json::Value) -> String {
    let raw = body
        .get("__type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("<no __type>");
    raw.rsplit('#').next().unwrap_or(raw).to_string()
}

/// The `Keywords` list of a `DescribeKeywords` response, in the order it reports them.
fn reported_keywords(body: &serde_json::Value) -> Vec<ReportedKeyword> {
    body.get("Keywords")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected a Keywords list in {body}"))
        .iter()
        .map(|record| {
            (
                member(record, "Keyword"),
                member(record, "KeywordMessage"),
                member(record, "KeywordAction"),
            )
        })
        .collect()
}

/// Which form of the identity a request names it in.
#[derive(Debug, Clone, Copy)]
enum NamedBy {
    Id,
    Arn,
    Number,
}

/// One row of the put table: the case, the keyword, its message, the action the request
/// names, the action that is stored, and the form the identity is named in.
type PutCase = (
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    &'static str,
    NamedBy,
);

/// A put persists the keyword on the identity it names and answers from the stored record,
/// whichever form the request names the identity in and whether or not it names an action.
///
/// The rows differ along what the rule generalises over: the keyword's text (case, spaces,
/// the longest `Keyword` the model allows), the message, the action — every value of the
/// model's `KeywordAction` enum plus the absent case — and the form the identity is named
/// in.
#[tokio::test]
async fn a_put_persists_its_keyword_and_reads_back_through_describe() {
    let cases: &[PutCase] = &[
        (
            "no action named/by id",
            "HELP",
            "Reply STOP to unsubscribe",
            None,
            DEFAULT_KEYWORD_ACTION,
            NamedBy::Id,
        ),
        (
            "opt out/lower case keyword/by arn",
            "stop",
            "You will receive no further messages",
            Some("OPT_OUT"),
            "OPT_OUT",
            NamedBy::Arn,
        ),
        (
            "opt in/mixed case keyword/by number",
            "Join",
            "Welcome back",
            Some("OPT_IN"),
            "OPT_IN",
            NamedBy::Number,
        ),
        (
            "automatic response/keyword with a space/by id",
            "HELP ME",
            "An agent will call you",
            Some("AUTOMATIC_RESPONSE"),
            "AUTOMATIC_RESPONSE",
            NamedBy::Id,
        ),
        (
            // `Keyword` is len 1..30 and `KeywordMessage` len 1..1600: the bounds of each.
            "longest keyword/shortest message/by arn",
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123",
            "k",
            Some("OPT_OUT"),
            "OPT_OUT",
            NamedBy::Arn,
        ),
        (
            "shortest keyword/by number",
            "Y",
            "Thanks for confirming",
            None,
            DEFAULT_KEYWORD_ACTION,
            NamedBy::Number,
        ),
    ];

    // The rows cover the whole catalog of actions the model declares, so no value of it is
    // left unexercised.
    let covered: std::collections::BTreeSet<&str> = cases
        .iter()
        .map(|(_, _, _, _, stored, _)| *stored)
        .collect();
    let modelled: std::collections::BTreeSet<&str> = KEYWORD_ACTION_VALUES.iter().copied().collect();
    assert_eq!(
        covered, modelled,
        "the rows must cover every modelled KeywordAction, covered {covered:?}"
    );

    for (case, keyword, message, named_action, stored_action, named_by) in cases {
        let emulator = Emulator::new();
        let (id, arn, number) = emulator.lease().await;
        let identity = match named_by {
            NamedBy::Id => id.clone(),
            NamedBy::Arn => arn.clone(),
            // `PhoneOrPoolIdOrArn` is `^[A-Za-z0-9_:/-]+$`, so the number names the
            // identity without its leading `+`.
            NamedBy::Number => number.trim_start_matches('+').to_string(),
        };

        let answered = emulator
            .put_ok(&identity, keyword, message, *named_action)
            .await;
        assert_eq!(
            (
                member(&answered, "OriginationIdentity"),
                member(&answered, "OriginationIdentityArn"),
                member(&answered, "Keyword"),
                member(&answered, "KeywordMessage"),
                member(&answered, "KeywordAction"),
            ),
            (
                id.clone(),
                arn.clone(),
                (*keyword).to_string(),
                (*message).to_string(),
                (*stored_action).to_string(),
            ),
            "case {case:?}: the put reports the identity the store holds and the record it \
             wrote, got {answered}"
        );

        // The round trip: the configuration outlives the put, and the identity reports it
        // however the read names that identity.
        let expected = vec![(
            (*keyword).to_string(),
            (*message).to_string(),
            (*stored_action).to_string(),
        )];
        for reader in [&id, &arn, &identity] {
            let reported = emulator.described(reader).await;
            assert_eq!(
                reported, expected,
                "case {case:?} read by {reader}: expected the stored keyword, got {reported:?}"
            );
        }

        // A second identity holds none of it: a keyword belongs to the identity it was put
        // on.
        let (other_id, _, _) = emulator.lease().await;
        let reported = emulator.described(&other_id).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: another identity holds no keyword, got {reported:?}"
        );
    }
}

/// A keyword is addressed without regard to case, so a second put of the same keyword
/// replaces the configuration the identity held — message, action and spelling — while a
/// different keyword is a second configuration.
///
/// The rows differ along how the two puts spell the keyword, which is what the rule
/// generalises over.
#[tokio::test]
async fn a_second_put_of_one_keyword_replaces_the_configuration_held() {
    // (case, the first put's keyword, the second put's keyword, the two name one keyword).
    let cases: &[(&str, &str, &str, bool)] = &[
        ("the same spelling", "STOP", "STOP", true),
        ("lower then upper", "stop", "STOP", true),
        ("upper then mixed", "STOP", "Stop", true),
        ("mixed then lower", "StOp", "stop", true),
        ("a different keyword", "STOP", "HALT", false),
        ("a keyword that differs by one letter", "STOP", "STOPS", false),
    ];

    for (case, first, second, one_keyword) in cases {
        let emulator = Emulator::new();
        let (id, _, _) = emulator.lease().await;

        emulator
            .put_ok(&id, first, "the first message", Some("OPT_OUT"))
            .await;
        let answered = emulator
            .put_ok(&id, second, "the second message", Some("AUTOMATIC_RESPONSE"))
            .await;
        assert_eq!(
            (
                member(&answered, "Keyword"),
                member(&answered, "KeywordMessage"),
                member(&answered, "KeywordAction"),
            ),
            (
                (*second).to_string(),
                "the second message".to_string(),
                "AUTOMATIC_RESPONSE".to_string(),
            ),
            "case {case:?}: the second put answers what it wrote, got {answered}"
        );

        let reported = emulator.described(&id).await;
        let expected: Vec<ReportedKeyword> = if *one_keyword {
            vec![(
                (*second).to_string(),
                "the second message".to_string(),
                "AUTOMATIC_RESPONSE".to_string(),
            )]
        } else {
            let mut both = vec![
                (
                    (*first).to_string(),
                    "the first message".to_string(),
                    "OPT_OUT".to_string(),
                ),
                (
                    (*second).to_string(),
                    "the second message".to_string(),
                    "AUTOMATIC_RESPONSE".to_string(),
                ),
            ];
            // A read walks the identity's keywords in their stable, case-folded order.
            both.sort_by_key(|(keyword, _, _)| keyword.to_uppercase());
            both
        };
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?} after the second put, got {reported:?}"
        );

        // The replaced configuration is gone whichever case the read asks for it in.
        for asked in [
            (*first).to_string(),
            (*second).to_string(),
            first.to_uppercase(),
            second.to_lowercase(),
        ] {
            let described = emulator
                .ok(
                    "DescribeKeywords",
                    serde_json::json!({
                        "OriginationIdentity": id,
                        "Keywords": [asked],
                    }),
                )
                .await;
            let reported = reported_keywords(&described);
            let wanted = asked.to_uppercase();
            let expected: Vec<ReportedKeyword> = expected
                .iter()
                .filter(|(keyword, _, _)| keyword.to_uppercase() == wanted)
                .cloned()
                .collect();
            assert_eq!(
                reported, expected,
                "case {case:?} asked for {asked:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}

/// `DescribeKeywords` reports one identity's stored keywords, narrowed by `Keywords`, by a
/// `keyword-action` filter and by page — and pages concatenate to the unpaged list.
#[tokio::test]
async fn describe_keywords_narrows_by_selection_filter_and_page() {
    let emulator = Emulator::new();
    let (id, _, _) = emulator.lease().await;

    // Five keywords, deliberately put out of order, with the actions spread over the
    // model's catalog so a filter selects a strict subset.
    let put: &[(&str, &str, &str)] = &[
        ("stop", "no more messages", "OPT_OUT"),
        ("HELP", "we can help", "AUTOMATIC_RESPONSE"),
        ("Join", "welcome", "OPT_IN"),
        ("quit", "goodbye", "OPT_OUT"),
        ("info", "here is the info", "AUTOMATIC_RESPONSE"),
    ];
    for (keyword, message, action) in put {
        emulator.put_ok(&id, keyword, message, Some(action)).await;
    }
    let mut all: Vec<ReportedKeyword> = put
        .iter()
        .map(|(keyword, message, action)| {
            (
                (*keyword).to_string(),
                (*message).to_string(),
                (*action).to_string(),
            )
        })
        .collect();
    all.sort_by_key(|(keyword, _, _)| keyword.to_uppercase());

    let reported = emulator.described(&id).await;
    assert_eq!(
        reported, all,
        "the unpaged read reports every stored keyword in the record's stable order, got \
         {reported:?}"
    );

    // `Keywords` SELECTS, in the order the request names them, however it spells them.
    let selections: &[&[&str]] = &[
        &["HELP"],
        &["help"],
        &["stop", "HELP"],
        &["JOIN", "quit", "Info"],
        &["Stop", "STOP"],
    ];
    for selection in selections {
        let described = emulator
            .ok(
                "DescribeKeywords",
                serde_json::json!({"OriginationIdentity": id, "Keywords": selection}),
            )
            .await;
        let expected: Vec<ReportedKeyword> = selection
            .iter()
            .map(|asked| {
                let wanted = asked.to_uppercase();
                all.iter()
                    .find(|(keyword, _, _)| keyword.to_uppercase() == wanted)
                    .cloned()
                    .unwrap_or_else(|| panic!("the store holds a keyword for {asked:?}"))
            })
            .collect();
        assert_eq!(
            reported_keywords(&described),
            expected,
            "selection {selection:?}: expected the named keywords in the order named, got \
             {described}"
        );
    }

    // A selection naming a keyword the identity does not hold is the modelled not-found.
    for absent in ["UNUSED", "stopp"] {
        let (status, body) = emulator
            .call(
                "DescribeKeywords",
                serde_json::json!({"OriginationIdentity": id, "Keywords": [absent]}),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceNotFoundException"),
            "selection {absent:?}: expected the modelled not-found, got {status} with {body}"
        );
        assert_eq!(
            (
                member(&body, "Message"),
                member(&body, "ResourceType"),
                member(&body, "ResourceId"),
            ),
            (
                format!("Resource Not Found - ResourceType=\"keyword\" ResourceId=\"{absent}\""),
                "keyword".to_string(),
                absent.to_string(),
            ),
            "selection {absent:?}: the refusal names the keyword the request named, got {body}"
        );
    }

    // `Filters` narrows on the record's own attribute; the filter name is the model's
    // `KeywordFilterName` enum value `keyword-action`
    // (`smithy_query(query="shape",shape="KeywordFilterName")`).
    for action in KEYWORD_ACTION_VALUES {
        let described = emulator
            .ok(
                "DescribeKeywords",
                serde_json::json!({
                    "OriginationIdentity": id,
                    "Filters": [{"Name": "keyword-action", "Values": [action]}],
                }),
            )
            .await;
        let expected: Vec<ReportedKeyword> = all
            .iter()
            .filter(|(_, _, stored)| stored == action)
            .cloned()
            .collect();
        assert_eq!(
            reported_keywords(&described),
            expected,
            "filter {action}: expected {expected:?}, got {described}"
        );
    }

    // Pages of any size concatenate to the unpaged list, and the last page carries no
    // cursor. `MaxResults` is modelled range 1..100.
    for page_size in [1_usize, 2, 3, 5, 100] {
        let mut walked: Vec<ReportedKeyword> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut request = serde_json::json!({
                "OriginationIdentity": id,
                "MaxResults": page_size,
            });
            if let Some(cursor) = &token {
                request["NextToken"] = serde_json::json!(cursor);
            }
            let described = emulator.ok("DescribeKeywords", request).await;
            let page = reported_keywords(&described);
            assert!(
                page.len() <= page_size,
                "page size {page_size}: a page holds at most that many, got {page:?}"
            );
            walked.extend(page);
            pages += 1;
            assert!(
                pages <= all.len() + 1,
                "page size {page_size}: paging must terminate, walked {walked:?}"
            );
            match described.get("NextToken").and_then(serde_json::Value::as_str) {
                Some(cursor) => token = Some(cursor.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, all,
            "page size {page_size}: the pages concatenate to the unpaged list, got {walked:?}"
        );
    }

    // A cursor this service did not issue is refused rather than silently driving paging.
    let (status, body) = emulator
        .call(
            "DescribeKeywords",
            serde_json::json!({"OriginationIdentity": id, "NextToken": "not-a-cursor"}),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str(), member(&body, "Reason")),
        (400, "ValidationException", "INVALID_NEXT_TOKEN".to_string()),
        "a made-up NextToken is refused, got {status} with {body}"
    );

    // An identity that holds no keyword reports an empty list, not a refusal.
    let (fresh, fresh_arn, _) = emulator.lease().await;
    let described = emulator
        .ok(
            "DescribeKeywords",
            serde_json::json!({"OriginationIdentity": fresh_arn}),
        )
        .await;
    assert_eq!(
        (
            reported_keywords(&described),
            member(&described, "OriginationIdentity"),
        ),
        (Vec::new(), fresh.clone()),
        "a fresh identity holds no keyword, got {described}"
    );
}

/// An origination identity the account holds no resource under is the modelled not-found,
/// in every form the member accepts, and the refusal writes nothing.
#[tokio::test]
async fn a_put_against_an_identity_the_account_does_not_hold_is_not_found() {
    let emulator = Emulator::new();
    // A stored number with a keyword throughout, so the refusals are about the identity
    // named rather than about an empty store.
    let (held, _, _) = emulator.lease().await;
    emulator
        .put_ok(&held, "HELP", "we can help", None)
        .await;

    let absent_number = "phone-ffffffffffffffffffffffffffffffff";
    let absent_pool = "pool-ffffffffffffffffffffffffffffffff";
    let absent_sender_id = "SENDER_ID";
    // (case, the identity the request names, the ResourceType the refusal names, the id it
    // names). An ARN says which kind of resource it addresses, and a bare identifier its
    // type prefix; every other form is a phone number's own identifier.
    let cases: &[(&str, String, &str, &str)] = &[
        (
            "a bare phone number id",
            absent_number.to_string(),
            "phone-number",
            absent_number,
        ),
        (
            "a phone number ARN",
            format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:phone-number/{absent_number}"),
            "phone-number",
            absent_number,
        ),
        (
            "a bare pool id",
            absent_pool.to_string(),
            "pool",
            absent_pool,
        ),
        (
            "a pool ARN",
            format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:pool/{absent_pool}"),
            "pool",
            absent_pool,
        ),
        (
            "a sender id, which carries no type prefix",
            absent_sender_id.to_string(),
            "phone-number",
            absent_sender_id,
        ),
    ];

    for (case, identity, resource_type, resource_id) in cases {
        for operation in ["PutKeyword", "DescribeKeywords"] {
            let body = if operation == "PutKeyword" {
                serde_json::json!({
                    "OriginationIdentity": identity,
                    "Keyword": "HELP",
                    "KeywordMessage": "we can help",
                })
            } else {
                serde_json::json!({"OriginationIdentity": identity})
            };
            let (status, body) = emulator.call(operation, body).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case:?} on {operation}: expected the modelled not-found, got {status} \
                 with {body}"
            );
            assert_eq!(
                (
                    member(&body, "Message"),
                    member(&body, "ResourceType"),
                    member(&body, "ResourceId"),
                ),
                (
                    format!(
                        "Resource Not Found - ResourceType=\"{resource_type}\" \
                         ResourceId=\"{resource_id}\""
                    ),
                    (*resource_type).to_string(),
                    (*resource_id).to_string(),
                ),
                "case {case:?} on {operation}: the refusal names the resource the request \
                 named, got {body}"
            );
        }
    }

    // Nothing the refusals touched was written: the stored identity still holds exactly the
    // one keyword it was given.
    let reported = emulator.described(&held).await;
    assert_eq!(
        reported,
        vec![(
            "HELP".to_string(),
            "we can help".to_string(),
            DEFAULT_KEYWORD_ACTION.to_string(),
        )],
        "a refused put leaves the store as it was, got {reported:?}"
    );
}

/// A number that belongs to a pool is not where its keywords live, so the put on the number
/// is the modelled conflict and writes nothing.
///
/// The rows differ along whether the keyword is one the number already holds, which is what
/// the rule generalises over: membership refuses the write either way.
#[tokio::test]
async fn a_put_on_a_number_that_belongs_to_a_pool_conflicts() {
    // (case, the keyword the put names, it is one the number already holds).
    let cases: &[(&str, &str, bool)] = &[
        ("a keyword the number does not hold", "QUIT", false),
        ("the keyword the number already holds", "HELP", true),
        ("that keyword spelled differently", "help", true),
    ];

    for (case, keyword, held_already) in cases {
        let emulator = Emulator::new();
        let (id, arn, _) = emulator.lease().await;
        // The number holds one keyword from before it joined the pool.
        emulator.put_ok(&id, "HELP", "we can help", None).await;
        let before = emulator.described(&id).await;
        emulator.join_pool(&id, "pool-00000000000000000000000000000001");

        for identity in [&id, &arn] {
            let (status, body) = emulator
                .put(identity, keyword, "a message", Some("OPT_OUT"))
                .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ConflictException"),
                "case {case:?} named by {identity}: expected the modelled conflict, got {status} \
                 with {body}"
            );
            assert_eq!(
                (
                    member(&body, "Message"),
                    member(&body, "Reason"),
                    member(&body, "ResourceType"),
                    member(&body, "ResourceId"),
                ),
                (
                    format!(
                        "Conflict Occurred - Reason=\"PHONE_NUMBER_ASSOCIATED_TO_POOL\" \
                         ResourceType=\"phone-number\" ResourceId=\"{id}\""
                    ),
                    "PHONE_NUMBER_ASSOCIATED_TO_POOL".to_string(),
                    "phone-number".to_string(),
                    id.clone(),
                ),
                "case {case:?} named by {identity}: the conflict restates its own members, got \
                 {body}"
            );
        }

        // The refusal wrote nothing, whether or not the keyword was one the number held.
        let after = emulator.described(&id).await;
        assert_eq!(
            after, before,
            "case {case:?} (keyword already held: {held_already}): a refused put leaves the \
             record as it was, got {after:?}"
        );
    }
}

/// The per-identity keyword quota bounds one record: past it a put that would add a keyword
/// is refused with the modelled quota error, while a put that REPLACES one the identity
/// already holds is still served.
#[tokio::test]
async fn the_per_identity_keyword_quota_refuses_one_more_keyword() {
    let emulator = Emulator::new();
    let (id, _, _) = emulator.lease().await;
    for index in 0..MAX_KEYWORDS_PER_ORIGINATION_IDENTITY {
        emulator
            .put_ok(&id, &format!("KEY{index}"), "a message", None)
            .await;
    }
    assert_eq!(
        emulator.described(&id).await.len(),
        MAX_KEYWORDS_PER_ORIGINATION_IDENTITY,
        "the identity holds the whole quota"
    );

    let (status, body) = emulator
        .put(&id, "ONE-MORE", "a message", Some("OPT_OUT"))
        .await;
    assert_eq!(
        (status, error_code(&body).as_str(), member(&body, "Reason")),
        (
            400,
            "ServiceQuotaExceededException",
            "KEYWORDS_PER_PHONE_NUMBER".to_string()
        ),
        "a keyword past the quota is refused, got {status} with {body}"
    );
    assert_eq!(
        member(&body, "Message"),
        format!(
            "origination identity {id} already holds \
             {MAX_KEYWORDS_PER_ORIGINATION_IDENTITY} keywords"
        ),
        "the refusal states the quota that was reached, got {body}"
    );

    // Replacing a keyword the identity holds adds nothing, so the quota does not refuse it.
    let answered = emulator
        .put_ok(&id, "key0", "a replacement", Some("OPT_IN"))
        .await;
    assert_eq!(
        (
            member(&answered, "Keyword"),
            member(&answered, "KeywordMessage"),
            member(&answered, "KeywordAction"),
        ),
        (
            "key0".to_string(),
            "a replacement".to_string(),
            "OPT_IN".to_string(),
        ),
        "a replacement at the quota is served, got {answered}"
    );
    assert_eq!(
        emulator.described(&id).await.len(),
        MAX_KEYWORDS_PER_ORIGINATION_IDENTITY,
        "a replacement leaves the record the same size"
    );
}
