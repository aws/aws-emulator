// SPDX-License-Identifier: CC0-1.0

//! Enum-valued request members, end to end over HTTP.
//!
//! The rule under test: every input member this service models as a string enum —
//! a member that targets an enum, and every ELEMENT of a list whose member targets
//! one — admits exactly the values the model spells and nothing else, matched
//! case-sensitively and without trimming; a value outside that set is never served
//! a success, whatever else the request carries, and an admitted value always
//! reaches the handler.
//!
//! HOW such a value is refused depends on what the member names. A member that
//! merely carries data is refused at the request boundary: HTTP 400
//! `ValidationException` whose message is this service's schema finding for the
//! value — `[instance value ("<value>") not found in enum (possible values:
//! ["…",…])]`, the offending value and the type's whole value set, naming neither
//! the member nor its path. A member that names WHAT the call acts on is refused
//! before that, where the call's authorization is decided: HTTP 403
//! `AccessDeniedException` naming the signing identity and the action, closed with
//! the note that the request named no such target.
//!
//! This service models three such members
//! (`smithy_query(query="operation", operation="…")` over its twenty-one
//! operations): `AlternateContactType`, which targets the `AlternateContactType`
//! enum (`BILLING | OPERATIONS | SECURITY`) on `GetAlternateContact`,
//! `PutAlternateContact` and `DeleteAlternateContact` and NAMES the contact each
//! of them acts on, `RegionOptStatusContains`, which targets `RegionOptStatusList`
//! whose member is the `RegionOptStatus` enum (`ENABLED | ENABLING | DISABLING |
//! DISABLED | ENABLED_BY_DEFAULT`) on `ListRegions`, and `ProtectedActionsVersion`,
//! which targets the `ProtectedActionsVersion` enum (`V1`) on
//! `PutMpaConfiguration`.
//! The tables below span all three: their rows differ along the member, the
//! operation carrying it, the enum behind it, the number of values that enum
//! admits, the form of the inadmissible value (an unknown token, an admitted
//! value in the wrong case, one padded with spaces, the empty string, a
//! near-miss spelling, an admitted value with a character appended, a value
//! belonging to ANOTHER enum this service models, and a token past the length
//! any enum value has) and — for the list-valued member — the number of elements
//! and the position of the offending one.
//!
//! Nothing about the rest of the request changes the answer, and nothing about
//! the operation does either: the member on `PutMpaConfiguration` is `@required`
//! on an `@idempotent` operation whose success is a `202`, and a value outside
//! its value set is still refused rather than recorded as a pending
//! configuration request and reported back by `GetMpaConfiguration`.
//!
//! Each value set is spelled out here rather than imported from the crate, so an
//! implementation that admits the wrong set cannot make this suite pass. The
//! message clauses are likewise spelled out: they are what the request itself
//! determines (the value sent, the modelled value set, the action addressed), not
//! a recorded sentence.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_account_account::state::default_account_id;
use service_com_amazonaws_account_account::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request to
/// the `account` service (its sigv4 signing name).
const SIGNED_FOR_US_EAST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/account/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The values `RegionOptStatus` admits, in the order the model declares them,
/// from `smithy_query(query="shape", shape="RegionOptStatus")`.
const REGION_OPT_STATUSES: [&str; 5] = [
    "ENABLED",
    "ENABLING",
    "DISABLING",
    "DISABLED",
    "ENABLED_BY_DEFAULT",
];

/// The values `AlternateContactType` admits, in the order the model declares
/// them, from `smithy_query(query="shape", shape="AlternateContactType")`.
const ALTERNATE_CONTACT_TYPES: [&str; 3] = ["BILLING", "OPERATIONS", "SECURITY"];

/// The values `ProtectedActionsVersion` admits, in the order the model declares
/// them, from `smithy_query(query="shape", shape="ProtectedActionsVersion")` —
/// a single-valued enum, which is still a value SET and not a free string.
const PROTECTED_ACTIONS_VERSIONS: [&str; 1] = ["V1"];

/// Approval team ARNs the `MpaApprovalTeamArn` `@pattern`
/// (`^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+$`,
/// from `smithy_query(query="operation", operation="PutMpaConfiguration")`)
/// admits, so a refusal of a request carrying one is a refusal of the
/// protected-actions version alone.
const APPROVAL_TEAMS: [&str; 3] = [
    "arn:aws:mpa:us-east-1:000000000000:approval-team/root-access",
    "arn:aws:mpa:eu-west-2:123456789012:approval-team/Team.One_2",
    "arn:aws-us-gov:mpa:us-gov-west-1:999999999999:approval-team/a",
];

/// The wire error code `ValidationException` renders under, from
/// `smithy_query(query="operation", operation="ListRegions")`
/// (`errorKind: client`, `httpError: 400`).
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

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
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    /// The error `message`, or the empty string when there is none.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    /// The `Regions` list as `(RegionName, RegionOptStatus)` pairs, in the order
    /// the response carries them.
    fn regions(&self) -> Vec<(String, String)> {
        self.body["Regions"]
            .as_array()
            .unwrap_or_else(|| panic!("a ListRegions success carries Regions, got {:?}", self.body))
            .iter()
            .map(|region| {
                (
                    region["RegionName"].as_str().unwrap_or_default().to_string(),
                    region["RegionOptStatus"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect()
    }
}

async fn call(router: &MultiServiceRouter, uri: &str, body: Value) -> Answer {
    let payload = body.to_string();
    let request = ::http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", "account.us-east-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_US_EAST_1)
        .header("content-type", "application/json")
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
                "POST {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// A `PutAlternateContact` request whose every member but the contact type is
/// valid, so a refusal of it is a refusal of `AlternateContactType` alone.
fn contact_request(contact_type: &str) -> Value {
    json!({
        "AlternateContactType": contact_type,
        "Name": "Ada",
        "Title": "CFO",
        "EmailAddress": "ada@example.com",
        "PhoneNumber": "+1 206-555-0100",
    })
}

/// A `PutMpaConfiguration` request whose every member but the protected-actions
/// version is valid, so a refusal of it is a refusal of `ProtectedActionsVersion`
/// alone.
fn configuration_request(team_arn: &str, version: &str) -> Value {
    json!({
        "MpaApprovalTeamArn": team_arn,
        "ProtectedActionsVersion": version,
    })
}

/// Values no string enum admits, derived from the enum's OWN value set plus a
/// value of ANOTHER enum this service models: the forms a client gets wrong.
///
/// Returns `(case label, the value)` pairs, each `(label, value)` a row of the
/// class "a value outside the modelled value set". A form that an enum happens to
/// admit — a value set with no underscore to hyphenate, say — is dropped rather
/// than asserted on, so every row really is outside the set.
fn inadmissible_values(admitted: &[&str], foreign: &str) -> Vec<(String, String)> {
    let first = admitted[0];
    let last = admitted[admitted.len() - 1];
    let title_cased = {
        let mut lowered = first.to_lowercase();
        lowered.replace_range(0..1, &first[0..1]);
        lowered
    };
    let mut forms = vec![
        ("an unknown token".to_string(), "BOGUS".to_string()),
        (format!("{first:?} lower-cased"), first.to_lowercase()),
        (format!("{first:?} title-cased"), title_cased),
        (format!("{last:?} padded with spaces"), format!(" {last} ")),
        ("the empty string".to_string(), String::new()),
        (
            format!("{last:?} spelled with hyphens"),
            last.replace('_', "-"),
        ),
        (
            format!("{first:?} with a character appended"),
            format!("{first}X"),
        ),
        (
            format!("{foreign:?}, a value of another enum in this service"),
            foreign.to_string(),
        ),
        // Longer than the framework echoes verbatim, so this row checks the
        // constraint clause and not the echo.
        ("a token of 300 characters".to_string(), "X".repeat(300)),
    ];
    forms.retain(|(_, value)| !admitted.contains(&value.as_str()));
    assert!(
        forms.len() >= 7,
        "the table must span the forms of an inadmissible value, got {forms:?}"
    );
    forms
}

/// The finding this service states for a value outside `admitted`: the value the
/// request carried and every value the type admits, each double-quoted and
/// separated by a bare comma, in the order the model declares them.
fn not_found_in_enum(value: &str, admitted: &[&str]) -> String {
    let quoted: Vec<String> = admitted
        .iter()
        .map(|value| format!("\"{value}\""))
        .collect();
    format!(
        "instance value (\"{value}\") not found in enum (possible values: [{}])",
        quoted.join(",")
    )
}

/// The findings of one refusal, as the message carries them: a bracketed list.
fn bracketed(findings: &[String]) -> String {
    format!("[{}]", findings.join(", "))
}

/// One request refused at the boundary for a value outside an enumerated type: it
/// must answer 400 `ValidationException` whose message is exactly this service's
/// finding for that value — which names neither the member nor its position.
fn assert_refused(case: &str, answer: &Answer, value: &str, admitted: &[&str]) {
    assert_eq!(
        answer.status, VALIDATION_STATUS,
        "case {case:?}: expected {VALIDATION_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        VALIDATION_EXCEPTION,
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.message(),
        bracketed(&[not_found_in_enum(value, admitted)]),
        "case {case:?}: expected the schema finding for the value, got {:?}",
        answer.message()
    );
}

/// The modelled error code and HTTP status of this service's authorization
/// refusal, from `smithy_query(query="service_info")`: `AccessDeniedException` is
/// a common error of every operation, at HTTP 403.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The IAM principal this emulator's credential speaks for, which an
/// authorization refusal names as the caller: the identity `GetCallerIdentity`
/// reports for it — an IAM user of the emulator's account.
fn caller_arn() -> String {
    format!("arn:aws:iam::{}:user/emulator", default_account_id())
}

/// The sentence this service refuses a call with whose target the request did not
/// name: the caller, the action asked for — the service's action namespace and
/// the operation — and the note saying which target was not named.
fn not_authorized(operation: &str, note: &str) -> String {
    format!(
        "User: {} is not authorized to perform: account:{operation} ({note})",
        caller_arn()
    )
}

/// The note closing the refusal of a call whose `AlternateContactType` names no
/// contact type.
const INVALID_CONTACT_TYPE_NOTE: &str = "You specified an invalid Alternate Contact type.";

/// What an operation name is replaced by when one refusal's sentence is compared
/// against another's: a string no operation name contains, so masking cannot hide
/// a difference.
const MASKED_OPERATION: &str = "\u{0}";

/// One request refused because the contact type it named is no contact type at
/// all: the modelled 403 `AccessDeniedException` naming the action the request
/// addressed.
fn assert_denied(case: &str, answer: &Answer, operation: &str) {
    assert_eq!(
        answer.status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected {ACCESS_DENIED_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        ACCESS_DENIED_EXCEPTION,
        "case {case:?}: expected {ACCESS_DENIED_EXCEPTION}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.message(),
        not_authorized(operation, INVALID_CONTACT_TYPE_NOTE),
        "case {case:?}: expected the authorization refusal naming {operation}, got {:?}",
        answer.message()
    );
}

/// `RegionOptStatusContains` refuses an element the `RegionOptStatus` enum does
/// not admit — at any position, in a list of any length, and whatever else the
/// request carries: never a 200 with an empty `Regions` list, which a client
/// could not tell from "no Region currently has that status".
#[tokio::test]
async fn the_region_status_filter_refuses_a_value_the_enum_does_not_admit() {
    let router = emulator();
    let forms = inadmissible_values(&REGION_OPT_STATUSES, ALTERNATE_CONTACT_TYPES[0]);

    for (index, (label, value)) in forms.iter().enumerate() {
        // The offending element moves through the list and the list grows with it,
        // so neither the position nor the element count can be what is refused.
        let leading = index % 3;
        let trailing = index % 2;
        let mut statuses: Vec<String> = REGION_OPT_STATUSES
            .iter()
            .take(leading)
            .map(|status| (*status).to_string())
            .collect();
        statuses.push(value.clone());
        statuses.extend(
            REGION_OPT_STATUSES
                .iter()
                .rev()
                .take(trailing)
                .map(|status| (*status).to_string()),
        );
        let position = leading + 1;
        let case = format!(
            "ListRegions filtered by {label} at position {position} of {}",
            statuses.len()
        );

        let answer = call(
            &router,
            "/listRegions",
            json!({"RegionOptStatusContains": statuses}),
        )
        .await;
        assert_refused(&case, &answer, value, &REGION_OPT_STATUSES);
        assert!(
            answer.body["Regions"].is_null(),
            "case {case:?}: a refused filter must list nothing, got {:?}",
            answer.body
        );
    }

    // The refusal does not depend on the rest of the request: a page size, a named
    // account and an account this emulator holds no record of (which an admitted
    // filter is answered 403 for) all still answer the 400.
    for (case, request) in [
        (
            "paged and filtered by an unknown status",
            json!({"MaxResults": 3, "RegionOptStatusContains": ["BOGUS"]}),
        ),
        (
            "a named account, filtered by an unknown status",
            json!({"AccountId": "123456789012", "RegionOptStatusContains": ["BOGUS"]}),
        ),
        (
            "an unknown account, filtered by an unknown status",
            json!({"AccountId": "210987654321", "RegionOptStatusContains": ["BOGUS"]}),
        ),
        (
            "an unissued NextToken and an unknown status",
            json!({"NextToken": "6e6f742061207265616c20746f6b656e", "RegionOptStatusContains": ["BOGUS"]}),
        ),
    ] {
        let answer = call(&router, "/listRegions", request).await;
        assert_refused(case, &answer, "BOGUS", &REGION_OPT_STATUSES);
    }
}

/// `AlternateContactType` NAMES the contact each of the three operations that
/// carry it acts on, so a value the enum does not admit names no contact at all
/// and the call's authorization cannot be decided: every one of the three answers
/// the modelled `AccessDeniedException` (HTTP 403) naming the action it was asked
/// to perform, rather than a complaint about the value's form.
#[tokio::test]
async fn the_alternate_contact_type_denies_a_value_the_enum_does_not_admit() {
    let router = emulator();
    let forms = inadmissible_values(&ALTERNATE_CONTACT_TYPES, REGION_OPT_STATUSES[0]);

    for (label, value) in &forms {
        for (operation, uri, request) in [
            (
                "GetAlternateContact",
                "/getAlternateContact",
                json!({"AlternateContactType": value}),
            ),
            (
                "DeleteAlternateContact",
                "/deleteAlternateContact",
                json!({"AlternateContactType": value}),
            ),
            (
                "PutAlternateContact",
                "/putAlternateContact",
                contact_request(value),
            ),
        ] {
            let case = format!("{operation} for {label}");
            let answer = call(&router, uri, request).await;
            assert_denied(&case, &answer, operation);
        }
    }
}

/// `ProtectedActionsVersion` refuses a value the enum does not admit — the same
/// rule as the two members above, for the service's third enum-valued input
/// member, the one on an `@idempotent` operation whose success is a `202`. A
/// refused value is never recorded as a configuration request, so
/// `GetMpaConfiguration` never reports it back; the one value the enum does admit
/// is accepted on the very same request.
#[tokio::test]
async fn the_protected_actions_version_refuses_a_value_the_enum_does_not_admit() {
    let router = emulator();
    let forms = inadmissible_values(&PROTECTED_ACTIONS_VERSIONS, ALTERNATE_CONTACT_TYPES[0]);

    for (index, (label, value)) in forms.iter().enumerate() {
        // Each row asks for a different team and carries a different rest of the
        // request — an idempotency token, a requester comment — so none of those
        // can be what the refusal is about.
        let mut request = configuration_request(APPROVAL_TEAMS[index % APPROVAL_TEAMS.len()], value);
        if index % 2 == 0 {
            request["ClientToken"] = json!(format!("client-token-{index}"));
        }
        if index % 3 == 0 {
            request["RequesterComment"] = json!("enabling multi-party approval");
        }
        let case = format!("PutMpaConfiguration for {label}");

        let answer = call(&router, "/putMpaConfiguration", request).await;
        assert_refused(&case, &answer, value, &PROTECTED_ACTIONS_VERSIONS);
        assert!(
            answer.body["NewTeamSessionArn"].is_null()
                && answer.body["CurrentTeamSessionArn"].is_null(),
            "case {case:?}: a refused request starts no approval session, got {:?}",
            answer.body
        );
    }

    // None of those refusals was recorded: the configuration still reports no
    // team, no version and no request, so no inadmissible value can be read back.
    let reported = call(&router, "/getMpaConfiguration", json!({})).await;
    assert_eq!(
        reported.status, 200,
        "case \"after the refusals\": GetMpaConfiguration must answer 200, got {} with {:?}",
        reported.status, reported.body
    );
    assert!(
        reported.body["MpaApprovalTeamArn"].is_null()
            && reported.body["ProtectedActionsVersion"].is_null()
            && reported.body["ConfigurationRequest"].is_null(),
        "case \"after the refusals\": a refused version must leave no configuration and no \
         request behind, got {:?}",
        reported.body
    );

    // And the value set is what is enforced, not the operation: every value the
    // enum admits is accepted on the same request, answered the modelled 202 with
    // the new team's approval session started, and reported back by
    // `GetMpaConfiguration` as the version the request asks for.
    for (index, version) in PROTECTED_ACTIONS_VERSIONS.iter().enumerate() {
        // One emulator per row: an account holds one configuration request.
        let fresh = emulator();
        let team = APPROVAL_TEAMS[index % APPROVAL_TEAMS.len()];
        let accepted = call(
            &fresh,
            "/putMpaConfiguration",
            configuration_request(team, version),
        )
        .await;
        assert_eq!(
            accepted.status, 202,
            "case {version:?}: an admitted version must answer 202, got {} with {:?}",
            accepted.status, accepted.body
        );
        assert!(
            accepted.body["NewTeamSessionArn"]
                .as_str()
                .is_some_and(|arn| arn.contains(":mpa:") && arn.contains(":session/")),
            "case {version:?}: an accepted request starts the new team's session, got {:?}",
            accepted.body
        );

        let recorded = call(&fresh, "/getMpaConfiguration", json!({})).await;
        assert_eq!(
            recorded.body["ConfigurationRequest"]["RequestedProtectedActionsVersion"].as_str(),
            Some(*version),
            "case {version:?}: the request must report the version it asked for, got {:?}",
            recorded.body
        );
    }
}

/// The refusals above are the modelled value set and not a blanket rejection:
/// every value each enum admits reaches the handler, and the Region status filter
/// still keeps exactly the Regions carrying the listed statuses.
#[tokio::test]
async fn every_value_the_enum_admits_reaches_the_handler() {
    let router = emulator();

    for status in REGION_OPT_STATUSES {
        let answer = call(
            &router,
            "/listRegions",
            json!({"RegionOptStatusContains": [status]}),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {status:?}: an admitted RegionOptStatus must answer 200, got {} with {:?}",
            answer.status, answer.body
        );
        for (region, reported) in answer.regions() {
            assert_eq!(
                reported, status,
                "case {status:?}: the filter must keep only that status, got {reported:?} \
                 for {region:?}"
            );
        }
    }

    // Every admitted status at once keeps the whole catalog: the set the filter
    // admits is exactly the complement of the set refused above.
    let filtered = call(
        &router,
        "/listRegions",
        json!({"RegionOptStatusContains": REGION_OPT_STATUSES}),
    )
    .await;
    let unfiltered = call(&router, "/listRegions", json!({})).await;
    assert_eq!(
        filtered.regions(),
        unfiltered.regions(),
        "case \"every admitted status at once\": expected the whole list, got {:?}",
        filtered.body
    );

    // An admitted `AlternateContactType` reaches the handler too: with no contact
    // stored the answer is the modelled 404, never the 400 above.
    for contact_type in ALTERNATE_CONTACT_TYPES {
        let answer = call(
            &router,
            "/getAlternateContact",
            json!({"AlternateContactType": contact_type}),
        )
        .await;
        assert_eq!(
            answer.status, 404,
            "case {contact_type:?}: an admitted contact type must reach the handler \
             (404 with nothing stored), got {} with {:?}",
            answer.status, answer.body
        );
    }

    // And a contact stored under an admitted value reads back under it, so the
    // admitted set is what the store round-trips.
    for contact_type in ALTERNATE_CONTACT_TYPES {
        let put = call(&router, "/putAlternateContact", contact_request(contact_type)).await;
        assert_eq!(
            put.status, 200,
            "case {contact_type:?}: storing a contact under an admitted type must answer \
             200, got {} with {:?}",
            put.status, put.body
        );
        let stored = call(
            &router,
            "/getAlternateContact",
            json!({"AlternateContactType": contact_type}),
        )
        .await;
        assert_eq!(
            stored.body["AlternateContact"]["AlternateContactType"].as_str(),
            Some(contact_type),
            "case {contact_type:?}: the stored contact must report the type it was \
             stored under, got {:?}",
            stored.body
        );
    }
}

/// A refused value changes nothing a later caller sees: the Region list an
/// inadmissible filter was refused for is the list an unfiltered call still
/// reports, and a refused contact write stores no contact.
#[tokio::test]
async fn a_refused_enum_value_changes_nothing() {
    let router = emulator();
    let before = call(&router, "/listRegions", json!({})).await;
    assert_eq!(
        before.status, 200,
        "case \"the whole list\": expected 200, got {} with {:?}",
        before.status, before.body
    );

    for value in ["BOGUS", "enabled", ""] {
        let refused = call(
            &router,
            "/listRegions",
            json!({"RegionOptStatusContains": [value]}),
        )
        .await;
        assert_eq!(
            refused.status, VALIDATION_STATUS,
            "case {value:?}: expected {VALIDATION_STATUS}, got {} with {:?}",
            refused.status, refused.body
        );
    }
    for value in ["MARKETING", "billing", ""] {
        let refused = call(&router, "/putAlternateContact", contact_request(value)).await;
        assert_eq!(
            refused.status, ACCESS_DENIED_STATUS,
            "case {value:?}: expected {ACCESS_DENIED_STATUS}, got {} with {:?}",
            refused.status, refused.body
        );
    }
    for value in ["V2", "v1", ""] {
        let refused = call(
            &router,
            "/putMpaConfiguration",
            configuration_request(APPROVAL_TEAMS[0], value),
        )
        .await;
        assert_eq!(
            refused.status, VALIDATION_STATUS,
            "case {value:?}: expected {VALIDATION_STATUS}, got {} with {:?}",
            refused.status, refused.body
        );
    }

    let after = call(&router, "/listRegions", json!({})).await;
    assert_eq!(
        after.regions(),
        before.regions(),
        "case \"after the refusals\": a refused read must leave the Region list untouched"
    );
    for contact_type in ALTERNATE_CONTACT_TYPES {
        let answer = call(
            &router,
            "/getAlternateContact",
            json!({"AlternateContactType": contact_type}),
        )
        .await;
        assert_eq!(
            answer.status, 404,
            "case {contact_type:?}: a refused put must store no contact, got {} with {:?}",
            answer.status, answer.body
        );
    }
    let configuration = call(&router, "/getMpaConfiguration", json!({})).await;
    assert!(
        configuration.body["MpaApprovalTeamArn"].is_null()
            && configuration.body["ProtectedActionsVersion"].is_null()
            && configuration.body["ConfigurationRequest"].is_null(),
        "case \"after the refusals\": a refused version must record no configuration request, \
         got {:?}",
        configuration.body
    );
}

// --- the one decision behind the contact-type member -------------------------
//
// `AlternateContactType` names which contact a call acts on, and that decision is
// taken in ONE place for the three operations carrying the member. The two suites
// below drive it over HTTP, like every other case in this file: through an
// operation from each of the three for every value the enum admits, and over the
// whole table of values it does not for the answer all three must share.

/// The modelled status of the refusal an alternate-contact operation answers for
/// a type nothing is stored under (`ResourceNotFoundException`, `httpError: 404`
/// on `GetAlternateContact` and `DeleteAlternateContact`).
const NOT_FOUND_STATUS: u16 = 404;

/// The same decision driven end to end through an operation from each of the
/// three that take it: every value the enum admits is stored by
/// `PutAlternateContact`, reported by `GetAlternateContact` under the type it was
/// stored under, and removed by `DeleteAlternateContact` — after which that type
/// is unset again.
#[tokio::test]
async fn an_admitted_contact_type_round_trips_through_all_three_operations() {
    let router = emulator();

    for contact_type in ALTERNATE_CONTACT_TYPES {
        let absent = call(
            &router,
            "/getAlternateContact",
            json!({"AlternateContactType": contact_type}),
        )
        .await;
        assert_eq!(
            absent.status, NOT_FOUND_STATUS,
            "case {contact_type:?}: with nothing stored the read must answer \
             {NOT_FOUND_STATUS}, got {} with {:?}",
            absent.status, absent.body
        );

        let put = call(&router, "/putAlternateContact", contact_request(contact_type)).await;
        assert_eq!(
            put.status, 200,
            "case {contact_type:?}: storing a contact of an admitted type must answer 200, \
             got {} with {:?}",
            put.status, put.body
        );

        let stored = call(
            &router,
            "/getAlternateContact",
            json!({"AlternateContactType": contact_type}),
        )
        .await;
        assert_eq!(
            stored.body["AlternateContact"]["AlternateContactType"].as_str(),
            Some(contact_type),
            "case {contact_type:?}: the stored contact must report the type it was stored \
             under, got {:?}",
            stored.body
        );

        // A type the call did NOT name holds nothing: the decision selects one
        // contact, so the three admitted values are three records.
        for other in ALTERNATE_CONTACT_TYPES {
            if other == contact_type {
                continue;
            }
            let answer = call(
                &router,
                "/getAlternateContact",
                json!({"AlternateContactType": other}),
            )
            .await;
            assert_eq!(
                answer.status, NOT_FOUND_STATUS,
                "case {contact_type:?} stored, {other:?} read: expected \
                 {NOT_FOUND_STATUS}, got {} with {:?}",
                answer.status, answer.body
            );
        }

        let deleted = call(
            &router,
            "/deleteAlternateContact",
            json!({"AlternateContactType": contact_type}),
        )
        .await;
        assert_eq!(
            deleted.status, 200,
            "case {contact_type:?}: removing the stored contact must answer 200, got {} \
             with {:?}",
            deleted.status, deleted.body
        );

        let gone = call(
            &router,
            "/getAlternateContact",
            json!({"AlternateContactType": contact_type}),
        )
        .await;
        assert_eq!(
            gone.status, NOT_FOUND_STATUS,
            "case {contact_type:?}: the removed contact must be gone, got {} with {:?}",
            gone.status, gone.body
        );
    }
}

/// And a value the enum does not admit is refused by all three through the SAME
/// decision: the same status and the same code, and one sentence whose only
/// varying part is the action the request addressed — so none of the three words
/// that refusal its own way.
#[tokio::test]
async fn an_inadmissible_contact_type_is_refused_the_same_way_on_all_three_operations() {
    let router = emulator();

    for (label, value) in inadmissible_values(&ALTERNATE_CONTACT_TYPES, REGION_OPT_STATUSES[0]) {
        let answers = [
            (
                "PutAlternateContact",
                call(&router, "/putAlternateContact", contact_request(&value)).await,
            ),
            (
                "GetAlternateContact",
                call(
                    &router,
                    "/getAlternateContact",
                    json!({"AlternateContactType": value}),
                )
                .await,
            ),
            (
                "DeleteAlternateContact",
                call(
                    &router,
                    "/deleteAlternateContact",
                    json!({"AlternateContactType": value}),
                )
                .await,
            ),
        ];

        let mut masked: BTreeSet<String> = BTreeSet::new();
        for (operation, answer) in &answers {
            let case = format!("{operation} for {label}");
            // The refusal itself, with its sentence spelled out here as every
            // other case in this file spells them: the caller, the action and the
            // note naming the target the request did not name.
            assert_denied(&case, answer, operation);
            masked.insert(answer.message().replace(operation, MASKED_OPERATION));
        }

        // One decision, so the three sentences differ in the action alone:
        // masking it leaves one and the same sentence.
        assert_eq!(
            masked.len(),
            1,
            "case {label:?}: masking the action must leave one sentence, got {masked:?}"
        );
        assert_eq!(
            masked.iter().next(),
            Some(&not_authorized(MASKED_OPERATION, INVALID_CONTACT_TYPE_NOTE)),
            "case {label:?}: unexpected fixed text, got {masked:?}"
        );
    }
}

// --- the census the tables above are driven over -----------------------------
//
// Every table above names its member by hand. What makes those members the WHOLE
// set of this service's enum-valued input members is the MODEL, so the set is
// derived from the shipped model here and both pinned against the census this file
// states and driven over HTTP for the refusal each member earns. A member the model
// gains, or an enum whose value set changes, fails these two tests rather than
// quietly escaping every table above and leaving a handler's note to claim a
// smaller service than the one that ships.

/// One enum-valued input member of one operation: the operation carrying it, the
/// member as the model declares it, and the values its enum admits in the order the
/// model declares them.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct EnumMember {
    operation: String,
    member: String,
    admitted: Vec<String>,
}

/// How many operations this service models, from `smithy_query(query="digest")`
/// (`operation_count: 21`) and the crate's generated `OPERATIONS.md`: the surface
/// the census below is taken over, so a shrunken or grown model is not mistaken for
/// a service with no further enum-valued member.
const MODELLED_OPERATIONS: usize = 21;

/// The enum-valued member that names WHAT its call acts on, per
/// `src/service/target_authorization.rs`: `AlternateContactType` selects the contact
/// the call reads, writes or removes, so a value outside its set names no contact
/// and the call's authorization cannot be decided. (`RegionName` names a target too,
/// but it is modelled `@length`-constrained rather than enumerated, so the rule at
/// the top of this file does not reach it.)
const NAMES_ITS_TARGET: [&str; 1] = ["AlternateContactType"];

/// This crate's shipped Smithy model — the one `build.rs` and
/// `smithy_macros::smithy_model!` read — parsed from the crate's own directory at
/// run time, so no test binary carries a second copy of it.
fn shipped_model() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("smithy-model/com-amazonaws-account-account.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("the shipped model must be readable at {path:?}: {error}"));
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("the shipped model at {path:?} must be JSON: {error}"))
}

/// A shape id's short name (`com.amazonaws.account#ListRegions` → `ListRegions`).
fn short_name(shape_id: &str) -> &str {
    shape_id.split('#').next_back().unwrap_or(shape_id)
}

/// The values `target` admits when it is a string enum, and `None` when it is no
/// enum at all.
///
/// Smithy spells such a shape two ways — a `string` shape carrying the
/// `smithy.api#enum` trait, which is what this model uses, and a 2.0 `enum` shape
/// whose members carry `smithy.api#enumValue` — and both are read here, so neither
/// spelling can hide a member from the census.
fn admitted_values(shapes: &Value, target: &str) -> Option<Vec<String>> {
    let shape = shapes.get(target)?;
    match shape["type"].as_str()? {
        "string" => Some(
            shape["traits"]
                .get("smithy.api#enum")?
                .as_array()?
                .iter()
                .map(|entry| entry["value"].as_str().unwrap_or_default().to_string())
                .collect(),
        ),
        "enum" => Some(
            shape["members"]
                .as_object()?
                .iter()
                .map(|(name, member)| {
                    member["traits"]["smithy.api#enumValue"]
                        .as_str()
                        .unwrap_or(name)
                        .to_string()
                })
                .collect(),
        ),
        _ => None,
    }
}

/// Every operation `shape` binds, collected into `into`: one bound directly, one
/// bound through a resource lifecycle (`create`, `read`, `update`, `delete`,
/// `list`, `put`), and one bound to a resource the shape carries — this service
/// binds all twenty-one of its operations to resources rather than to the service
/// shape itself.
fn bound_operations(shapes: &Value, shape: &Value, into: &mut BTreeSet<String>) {
    for bound in ["operations", "collectionOperations"] {
        for operation in shape[bound].as_array().into_iter().flatten() {
            if let Some(target) = operation["target"].as_str() {
                into.insert(target.to_string());
            }
        }
    }
    for lifecycle in ["create", "read", "update", "delete", "list", "put"] {
        if let Some(target) = shape[lifecycle]["target"].as_str() {
            into.insert(target.to_string());
        }
    }
    for child in shape["resources"].as_array().into_iter().flatten() {
        if let Some(target) = child["target"].as_str() {
            bound_operations(shapes, &shapes[target].clone(), into);
        }
    }
}

/// Every enum-valued input member of every operation bound to this service: a
/// member whose own target is a string enum, and a member targeting a LIST whose
/// ELEMENT target is one — the two shapes the rule at the top of this file covers.
fn modelled_enum_members() -> Vec<EnumMember> {
    let model = shipped_model();
    let shapes = model["shapes"].clone();
    let service = shapes
        .as_object()
        .expect("the model carries a shape map")
        .values()
        .find(|shape| shape["type"] == "service")
        .expect("the model declares this service")
        .clone();
    let mut operations: BTreeSet<String> = BTreeSet::new();
    bound_operations(&shapes, &service, &mut operations);
    assert_eq!(
        operations.len(),
        MODELLED_OPERATIONS,
        "case \"the modelled surface\": expected {MODELLED_OPERATIONS} bound operations, got {}",
        operations.len()
    );

    let mut members = Vec::new();
    for operation in &operations {
        let operation = operation.as_str();
        let Some(input) = shapes[operation]["input"]["target"].as_str() else {
            continue;
        };
        let Some(declared) = shapes[input]["members"].as_object() else {
            continue;
        };
        for (member, declaration) in declared {
            let target = declaration["target"].as_str().unwrap_or_default();
            let admitted = match admitted_values(&shapes, target) {
                Some(values) => Some(values),
                None if shapes[target]["type"] == "list" => {
                    let element = shapes[target]["member"]["target"]
                        .as_str()
                        .unwrap_or_default();
                    admitted_values(&shapes, element)
                }
                None => None,
            };
            if let Some(admitted) = admitted {
                members.push(EnumMember {
                    operation: short_name(operation).to_string(),
                    member: member.clone(),
                    admitted,
                });
            }
        }
    }
    members.sort();
    members
}

/// The census stated at the top of this file, as rows — the members the tables
/// above are written for, with the value set each was written against.
fn stated_census() -> Vec<EnumMember> {
    let row = |operation: &str, member: &str, admitted: &[&str]| EnumMember {
        operation: operation.to_string(),
        member: member.to_string(),
        admitted: admitted.iter().map(|value| (*value).to_string()).collect(),
    };
    let mut census = vec![
        row(
            "GetAlternateContact",
            "AlternateContactType",
            &ALTERNATE_CONTACT_TYPES,
        ),
        row(
            "PutAlternateContact",
            "AlternateContactType",
            &ALTERNATE_CONTACT_TYPES,
        ),
        row(
            "DeleteAlternateContact",
            "AlternateContactType",
            &ALTERNATE_CONTACT_TYPES,
        ),
        row("ListRegions", "RegionOptStatusContains", &REGION_OPT_STATUSES),
        row(
            "PutMpaConfiguration",
            "ProtectedActionsVersion",
            &PROTECTED_ACTIONS_VERSIONS,
        ),
    ];
    census.sort();
    census
}

/// A request for `operation` whose only inadmissible part is its enum-valued
/// member, so a refusal of it is a refusal of that member alone: the URI the model
/// binds the operation to, and the body.
///
/// An operation with no row here is an enum-valued member this file does not span —
/// the panic is what keeps the census and the tables above in step.
fn request_carrying(operation: &str, value: &str) -> (&'static str, Value) {
    match operation {
        "GetAlternateContact" => (
            "/getAlternateContact",
            json!({"AlternateContactType": value}),
        ),
        "DeleteAlternateContact" => (
            "/deleteAlternateContact",
            json!({"AlternateContactType": value}),
        ),
        "PutAlternateContact" => ("/putAlternateContact", contact_request(value)),
        "ListRegions" => ("/listRegions", json!({"RegionOptStatusContains": [value]})),
        "PutMpaConfiguration" => (
            "/putMpaConfiguration",
            configuration_request(APPROVAL_TEAMS[0], value),
        ),
        other => panic!(
            "case {other:?}: this file spans no request for that operation's enum-valued member"
        ),
    }
}

/// The members the tables above are written for are ALL the enum-valued input
/// members this service models: the set derived from the shipped model, operation
/// by operation and member by member, is exactly the census stated at the top of
/// this file — same operations, same members, same value sets in the same order.
#[test]
fn the_model_names_exactly_the_enum_valued_members_this_file_spans() {
    let derived = modelled_enum_members();
    let stated = stated_census();
    assert_eq!(
        derived, stated,
        "case \"the enum-valued member census\": expected {stated:#?}, got {derived:#?}"
    );

    // And how many DISTINCT members that is, which is what a note elsewhere in the
    // crate cites when it says which members the centralized walk refuses.
    let distinct: BTreeSet<&str> = derived.iter().map(|row| row.member.as_str()).collect();
    assert_eq!(
        distinct.len(),
        3,
        "case \"distinct enum-valued members\": expected 3, got {distinct:?}"
    );
}

/// WHICH refusal each of those members earns is decided by what the member NAMES,
/// not by its being enum-valued: a member that merely carries data is refused at the
/// request boundary with the modelled `ValidationException` (HTTP 400), and the one
/// that names what the call acts on is refused ahead of the request walk with the
/// modelled `AccessDeniedException` (HTTP 403). Driven over the model-derived census
/// rather than a hand-written list, so every member the model declares is answered
/// under one of the two classes and none is left unasserted.
#[tokio::test]
async fn every_modelled_enum_member_is_refused_under_the_class_its_role_decides() {
    let router = emulator();
    let census = modelled_enum_members();

    for row in &census {
        let admitted: Vec<&str> = row.admitted.iter().map(String::as_str).collect();
        // A value of ANOTHER enum of this same service, picked from the census
        // itself: one of the forms a client gets wrong.
        let foreign = census
            .iter()
            .filter_map(|other| other.admitted.first())
            .find(|value| !row.admitted.contains(value))
            .expect("the service models more than one enum");
        let names_its_target = NAMES_ITS_TARGET.contains(&row.member.as_str());

        for (label, value) in inadmissible_values(&admitted, foreign) {
            let (uri, request) = request_carrying(&row.operation, &value);
            let case = format!("{}${} for {label}", row.operation, row.member);
            let answer = call(&router, uri, request).await;
            match names_its_target {
                true => assert_denied(&case, &answer, &row.operation),
                false => assert_refused(&case, &answer, &value, &admitted),
            }
        }

        // The class is the member's role and not a blanket refusal of the
        // operation: every value the enum admits is answered something other than
        // the refusal above by the very same request.
        for value in &row.admitted {
            let (uri, request) = request_carrying(&row.operation, value);
            let case = format!("{}${} for {value:?}", row.operation, row.member);
            let answer = call(&router, uri, request).await;
            assert!(
                answer.status != VALIDATION_STATUS && answer.status != ACCESS_DENIED_STATUS,
                "case {case:?}: an admitted value must reach the handler, got {} with {:?}",
                answer.status,
                answer.body
            );
        }
    }
}
