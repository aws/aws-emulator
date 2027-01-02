// SPDX-License-Identifier: CC0-1.0

//! `GetAuthorizationToken`, driven end to end over the wire.
//!
//! The rule under test: every call MINTS a `docker login` credential for the registry the
//! caller reaches, reported as ONE `authorizationData` entry PER ENTRY of the request's
//! `registryIds` — the member the answer "correspond[s] to" — and as exactly one entry for
//! the default registry when the request names none. Each entry's
//! `authorizationToken` is the base64 of `AWS:<freshly minted password>`, its
//! `expiresAt` is the call's instant plus the documented 12-hour validity STATED IN THE
//! UNIT the member documents — "the Unix time in seconds and milliseconds", so a whole
//! number of milliseconds and nothing finer, whatever precision the host clock carries —
//! and its
//! `proxyEndpoint` is the registry URL a `docker login` is pointed at
//! ("The registry URL to use for this authorization token in a `docker login` command"):
//! `https://` followed by the AUTHORITY the registry the token was issued for is PUBLISHED at,
//! which is the address this emulator answers that registry's registry API on and the same
//! authority `Repository$repositoryUri` carries — a client DIALS the value as it stands, so a
//! name composed by writing the registry's documented labels over a zone would resolve nowhere
//! off this process and AWS's own zone resolves at genuine Amazon ECR
//! (`service/registry_v2.rs` is what serves a registry request at the published address).
//! Which registry the token speaks FOR is recorded with the issue — a pull presenting it
//! reaches that Region's registry.
//! An entry's `registryIds` VALUE changes nothing about what is issued for it, because the
//! member is `@deprecated` — "specifying a registry ID doesn't change the permissions scope
//! of the authorization token" — so what the list decides is HOW MANY entries come back,
//! not what any of them authorizes.
//!
//! The class the rule generalises over is therefore the `registryIds` value — absent, and
//! then every COUNT from one entry to the modelled maximum of ten, with the entries being
//! this registry's own id, another account's id, a repeated id or ids of neither — crossed
//! with the Region the call is signed for, plus the state of the registry the call is made
//! against. Each row below is one member of that class, not a recorded request; the
//! recorded case (no `registryIds` at all) is the first row.

use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    assert_login_registry_url, call, emulator, ok, ok_in_region, registry_get, REGION, REGISTRY_ID,
};


/// The user half of the `user:password` pair the token decodes to, as the handler's
/// `AUTHORIZATION_TOKEN_USER` documents it from `AuthorizationData$authorizationToken`:
/// "When the string is decoded, it is presented in the format `user:password` for private
/// registry authentication using `docker login`".
const EXPECTED_USER: &str = "AWS";

/// The documented validity of an issued token, in seconds: `AuthorizationData$expiresAt`
/// — "Authorization tokens are valid for 12 hours."
const LIFETIME_SECONDS: f64 = 12.0 * 60.0 * 60.0;

/// How far `expiresAt` may sit from `now + 12h` and still be the same instant: the slack
/// covers only the wall-clock time the call itself takes.
const CLOCK_SLACK_SECONDS: f64 = 120.0;

/// How many milliseconds one second carries, which is the resolution `expiresAt` is stated
/// to: `AuthorizationData$expiresAt` is "the Unix time in seconds and milliseconds when the
/// authorization token expires", so the value is a whole number of milliseconds and carries
/// nothing finer.
const MILLISECONDS_PER_SECOND: f64 = 1000.0;

/// How far the value may sit from a whole millisecond and still be one: only the rounding of
/// the multiplication above, which for an instant of this magnitude is far below a
/// thousandth of a millisecond. A value carrying sub-millisecond precision misses a whole
/// millisecond by a fraction of one, so nothing in between is admitted.
const MILLISECOND_SLACK: f64 = 0.001;

/// The modelled member names of `AuthorizationData`, as the awsJson1_1 wire carries them.
const MEMBER_TOKEN: &str = "authorizationToken";
const MEMBER_EXPIRY: &str = "expiresAt";
const MEMBER_PROXY: &str = "proxyEndpoint";

/// An account id that is NOT this emulator's registry.
const OTHER_REGISTRY_ID: &str = "123456789012";

/// Ten distinct 12-digit account ids — the modelled maximum of
/// `GetAuthorizationTokenRegistryIdList` (`@length(min: 1, max: 10)`), every entry
/// matching `RegistryId`'s `^[0-9]{12}$`.
fn ten_registry_ids() -> Vec<String> {
    (0..10).map(|n| format!("{:012}", 900_000_000_000u64 + n)).collect()
}

/// Seconds since the Unix epoch, the unit `expiresAt` is carried in.
fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the Unix epoch")
        .as_secs_f64()
}

/// Calls `GetAuthorizationToken` with `request` against `region`, asserts the answer
/// carries `expected` entries — one per registry id the request named, one for the default
/// registry when it named none — and asserts everything the rule says about each of them,
/// bar uniqueness (which only a set of them shows). Answers, in the order they were
/// reported, each entry's encoded token and the authority of the registry URL it was
/// reported beside — so a caller can collect the tokens and dial what they were issued for.
///
/// The decoded password is a secret, so nothing here ever prints it — only its length.
async fn issue(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    request: &Value,
    expected: usize,
) -> Vec<(String, String)> {
    let before = unix_now();
    let body = ok_in_region(router, case, region, "GetAuthorizationToken", request).await;
    let after = unix_now();

    // `GetAuthorizationTokenResponse$authorizationData` targets a LIST that "correspond[s]
    // to the registryIds values in the request", so its length is the request's.
    let entries = body["authorizationData"].as_array().unwrap_or_else(|| {
        panic!("case {case:?}: expected authorizationData to be a list, got {body}")
    });
    assert_eq!(
        entries.len(),
        expected,
        "case {case:?}: expected {expected} authorizationData entries, got {}: {entries:?}",
        entries.len()
    );

    entries
        .iter()
        .enumerate()
        .map(|(index, data)| {
            assert_one_entry(&format!("{case} (entry {index})"), &body, data, before, after)
        })
        .collect()
}

/// Asserts everything the rule says about ONE reported `authorizationData` object, and
/// answers the encoded token it carries together with the authority of the registry URL it
/// names. `before` and `after` bracket the call's own instant, in seconds since the Unix
/// epoch.
fn assert_one_entry(
    case: &str,
    body: &Value,
    data: &Value,
    before: f64,
    after: f64,
) -> (String, String) {
    let members: BTreeSet<&str> = data
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected an AuthorizationData object, got {data}"))
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        members,
        BTreeSet::from([MEMBER_TOKEN, MEMBER_EXPIRY, MEMBER_PROXY]),
        "case {case:?}: expected authorizationData to carry exactly the modelled \
         members, got {members:?}"
    );

    let token = data[MEMBER_TOKEN]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string authorizationToken in {body}"))
        .to_string();
    // `Base64`'s modelled pattern is `^\S+$`: no whitespace anywhere, and never empty.
    assert!(
        !token.is_empty() && !token.chars().any(char::is_whitespace),
        "case {case:?}: expected a non-empty whitespace-free token, got one of length {}",
        token.len()
    );

    let decoded = ::aws_smithy_types::base64::decode(&token).unwrap_or_else(|error| {
        panic!("case {case:?}: expected a base64 authorizationToken, got {error}")
    });
    let decoded = String::from_utf8(decoded)
        .unwrap_or_else(|_| panic!("case {case:?}: expected the token to decode to text"));
    let (user, password) = decoded
        .split_once(':')
        .unwrap_or_else(|| panic!("case {case:?}: expected a `user:password` pair once decoded"));
    assert_eq!(
        user, EXPECTED_USER,
        "case {case:?}: expected the decoded user to be {EXPECTED_USER:?}, got {user:?}"
    );
    assert!(
        !password.is_empty() && !password.chars().any(char::is_whitespace),
        "case {case:?}: expected a non-empty whitespace-free password, got one of length {}",
        password.len()
    );

    let expires_at = data[MEMBER_EXPIRY]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a numeric expiresAt in {body}"));
    let earliest = before + LIFETIME_SECONDS - CLOCK_SLACK_SECONDS;
    let latest = after + LIFETIME_SECONDS + CLOCK_SLACK_SECONDS;
    assert!(
        (earliest..=latest).contains(&expires_at),
        "case {case:?}: expected expiresAt in {earliest}..={latest} \
         (the call's instant plus 12 hours), got {expires_at}"
    );
    // The unit the value is stated in: seconds AND MILLISECONDS, so a whole number of
    // milliseconds. A host clock carries nanoseconds, and an instant reported with that
    // precision is one no seconds-and-milliseconds reader can take.
    let in_milliseconds = expires_at * MILLISECONDS_PER_SECOND;
    assert!(
        (in_milliseconds - in_milliseconds.round()).abs() < MILLISECOND_SLACK,
        "case {case:?}: expected expiresAt to be a whole number of milliseconds, got \
         {expires_at} ({in_milliseconds} ms)"
    );

    let proxy_endpoint = data[MEMBER_PROXY]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string proxyEndpoint in {body}"));
    // The registry URL is the address this emulator publishes the registry this call was
    // signed for at (`crate::wire`'s one reading of the member).
    let authority = assert_login_registry_url(case, proxy_endpoint);

    (token, authority)
}

#[tokio::test]
async fn every_call_mints_one_aws_user_token_per_requested_registry() {
    // (case, request body, Region the call is signed for, entries the answer must carry).
    // The rows differ along the `registryIds` value — the only member the operation models
    // — in its COUNT and in what its entries name, and along the Region, whose endpoint
    // host is what `proxyEndpoint` names.
    let rows: [(&str, Value, &str, usize); 7] = [
        ("no registryIds", json!({}), REGION, 1),
        ("no registryIds, another Region", json!({}), "us-east-1", 1),
        (
            "this registry's own id",
            json!({"registryIds": [REGISTRY_ID]}),
            REGION,
            1,
        ),
        (
            "another account's id",
            json!({"registryIds": [OTHER_REGISTRY_ID]}),
            "ap-southeast-2",
            1,
        ),
        (
            "two ids, this registry and another account",
            json!({"registryIds": [REGISTRY_ID, OTHER_REGISTRY_ID]}),
            "us-west-2",
            2,
        ),
        (
            "the same id twice",
            json!({"registryIds": [OTHER_REGISTRY_ID, OTHER_REGISTRY_ID]}),
            REGION,
            2,
        ),
        (
            "ten ids, the modelled maximum",
            json!({"registryIds": ten_registry_ids()}),
            "eu-central-1",
            10,
        ),
    ];

    // Across the whole table: an issued credential is never repeated, not within one
    // answer, not within one registry and not between two of them.
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut issued = 0usize;

    for (case, request, region, expected) in rows {
        // A fresh emulator per row, plus a second call on the same one: the registry's
        // state before the call is part of the class, and nothing an earlier call wrote
        // may change what a later one answers.
        let router = emulator();
        for round in 0..2 {
            let tokens = issue(
                &router,
                &format!("{case} (call {round})"),
                region,
                &request,
                expected,
            )
            .await;
            for (token, _) in tokens {
                assert!(
                    seen.insert(token),
                    "case {case:?}: call {round} repeated an already issued token"
                );
                issued += 1;
            }
        }
    }

    assert_eq!(
        seen.len(),
        issued,
        "expected every issued token across the table to be distinct, got {} distinct \
         of {issued} issued",
        seen.len()
    );
}

#[tokio::test]
async fn the_registry_state_a_later_caller_sees_is_unchanged_by_issuing_a_token() {
    let router = emulator();
    ok(
        &router,
        "seed",
        "CreateRepository",
        &json!({"repositoryName": "team/app"}),
    )
    .await;

    let before = ok(&router, "before", "DescribeRepositories", &json!({})).await;
    for round in 0..3 {
        issue(
            &router,
            &format!("issuing token {round}"),
            REGION,
            &json!({}),
            1,
        )
        .await;
    }
    let after = ok(&router, "after", "DescribeRepositories", &json!({})).await;

    assert_eq!(
        before, after,
        "expected issuing an authorization token to leave the registry's repositories \
         untouched, got {before} then {after}"
    );
}

#[tokio::test]
async fn a_registry_ids_value_outside_its_modelled_constraints_is_refused() {
    // Each row violates a constraint the model declares for
    // `GetAuthorizationTokenRegistryIdList`: `@length(min: 1, max: 10)` on the list, and
    // `RegistryId`'s `^[0-9]{12}$` on each entry. Modelled constraints are refused before
    // the handler runs, as this operation's own `InvalidParameterException` ("The
    // specified parameter is invalid. Review the available parameters for the API
    // request.") — never with a token.
    let rows: [(&str, Value); 4] = [
        ("the empty list, one below the minimum", json!([])),
        (
            "eleven ids, one past the maximum",
            json!(ten_registry_ids()
                .into_iter()
                .chain(std::iter::once("111111111111".to_string()))
                .collect::<Vec<_>>()),
        ),
        ("an eleven-digit id", json!(["12345678901"])),
        ("an id that is not all digits", json!(["01234567890a"])),
    ];

    let router = emulator();
    for (case, registry_ids) in rows {
        let answer = call(
            &router,
            "GetAuthorizationToken",
            &json!({"registryIds": registry_ids}),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "InvalidParameterException",
            "case {case:?}: expected an InvalidParameterException, got {:?}",
            answer.body
        );
        assert!(
            answer.body.get("authorizationData").is_none(),
            "case {case:?}: a refused call must not report authorization data, got {:?}",
            answer.body
        );
    }
}

#[tokio::test]
async fn two_independent_registries_issue_different_tokens() {
    // The token is a credential this call mints, so two emulators that share nothing must
    // not hand out the same one.
    let first = issue(&emulator(), "first registry", REGION, &json!({}), 1).await;
    let second = issue(&emulator(), "second registry", REGION, &json!({}), 1).await;
    assert_ne!(
        first, second,
        "expected two registries to issue different tokens"
    );
}

/// The registry URL a token names is the address this emulator publishes the registry it was
/// issued for at, whatever Region the call was signed for — so a client dials the value as it
/// was handed over and reaches the registry API by it. The rows span the published Region
/// naming forms rather than one recorded Region, and each one's URL is then dialled with the
/// credential that token carries — so the value is proved to be served rather than merely well
/// shaped.
#[tokio::test]
async fn the_proxy_endpoint_names_the_registry_the_token_was_issued_for() {
    // Regions spanning the naming forms AWS publishes: a classic three-part name, a
    // numbered one, a four-part one, and a non-`aws` partition's.
    let regions = ["us-east-1", "ap-southeast-2", "us-gov-west-1", "cn-north-1"];
    let router = emulator();
    for region in regions {
        let body = ok_in_region(
            &router,
            region,
            region,
            "GetAuthorizationToken",
            &json!({}),
        )
        .await;
        let endpoint = body["authorizationData"][0][MEMBER_PROXY]
            .as_str()
            .unwrap_or_else(|| panic!("case {region:?}: expected a string proxyEndpoint in {body}"))
            .to_string();
        let authority = assert_login_registry_url(region, &endpoint);
        let token = body["authorizationData"][0][MEMBER_TOKEN]
            .as_str()
            .unwrap_or_else(|| panic!("case {region:?}: expected a token in {body}"))
            .to_string();
        // The one thing the URL is FOR: a `docker login` at it is answered by this
        // registry's own API, with the credential the token carries.
        let (status, served) = registry_get(&router, &authority, "/v2/", &token, None).await;
        assert_eq!(
            status, 200,
            "case {region:?}: the registry API must answer at {endpoint:?}, got HTTP \
             {status} with {served:?}"
        );
    }
}

/// The answer CORRESPONDS to the request's `registryIds`:
/// `GetAuthorizationTokenResponse$authorizationData` is "A list of authorization token data
/// objects that correspond to the registryIds values in the request", so a request naming N
/// registry ids is answered with N objects and a request naming none with exactly one, for
/// the default registry ("If you do not specify a registry, the default registry is
/// assumed", `GetAuthorizationTokenRequest$registryIds`).
///
/// The rows span every count the member admits — its modelled `@length(min: 1, max: 10)`
/// (`smithy_query(query="shape",shape="GetAuthorizationTokenRegistryIdList")`), each bound
/// included, with the absent member beside them — and each is driven on a fresh emulator,
/// so the count comes from the request rather than from anything an earlier call left
/// behind. A count one past the maximum is refused rather than answered, which
/// [`a_registry_ids_value_outside_its_modelled_constraints_is_refused`] pins.
#[tokio::test]
async fn one_authorization_data_object_is_reported_per_requested_registry_id() {
    // (case, the request body, the entries the answer must carry).
    let mut rows: Vec<(String, Value, usize)> = vec![(
        "no registryIds, the default registry".to_string(),
        json!({}),
        1,
    )];
    let ids = ten_registry_ids();
    for count in 1..=ids.len() {
        rows.push((
            format!("{count} registry id(s)"),
            json!({"registryIds": ids[..count]}),
            count,
        ));
    }

    for (case, request, expected) in rows {
        let router = emulator();
        let tokens = issue(&router, &case, REGION, &request, expected).await;
        assert_eq!(
            tokens.len(),
            expected,
            "case {case:?}: expected {expected} tokens, got {}",
            tokens.len()
        );
        // Every object reported is a credential this registry HONOURS, not a filler entry
        // padding the list to the requested count: each one opens the registry API at the
        // very URL it was reported beside.
        for (index, (token, authority)) in tokens.iter().enumerate() {
            let (status, served) = registry_get(&router, authority, "/v2/", token, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the credential reported at entry {index} must open the \
                 registry API at {authority:?}, got HTTP {status} with {served:?}"
            );
        }
    }
}
