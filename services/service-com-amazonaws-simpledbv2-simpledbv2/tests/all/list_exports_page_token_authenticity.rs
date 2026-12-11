// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for which `nextToken` values the export enumeration honours.
//!
//! The rule under test: a paginated read resumes an enumeration only at a position it
//! itself offered, which it establishes by authenticating the cursor the token carries
//! under a secret the serving store holds and never discloses. So the token a page handed
//! back continues that page's stream exactly where it stopped, while EVERY value a caller
//! can assemble — a cursor of its own, a cursor behind an authenticator it made up, an
//! issued token with a character changed, a token another store issued for the same
//! enumeration — is the modelled `InvalidNextTokenException` rather than a page.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_simpledbv2_simpledbv2::state::simpledb_domains::{
    MAX_DOMAIN_NAME_LEN, MIN_DOMAIN_NAME_LEN,
};
use service_common::page_tokens::{scope_digest, AUTHENTICATOR_BYTES};

use crate::domain_export_lifecycle::{
    call, emulator_with_domains, error_code, member, ok_call, summary_arns,
};

/// The bucket every export below is pointed at — a name the modelled `S3BucketName`
/// pattern `^[a-z0-9A-Z]+[\.\-\w]*[a-z0-9A-Z]+$` admits, so no start is refused on it.
const BUCKET: &str = "page-token-bucket";

/// The `@length` bounds of the modelled `NextToken` (1..2048, source:
/// `smithy_query(query="shape",shape="NextToken")`), which an ISSUED token has to fall
/// inside: a token past them is one this service's own request walk would refuse on the
/// next call, so the page it names could never be fetched.
const MIN_NEXT_TOKEN_LEN: usize = 1;
/// See [`MIN_NEXT_TOKEN_LEN`].
const MAX_NEXT_TOKEN_LEN: usize = 2048;

/// Start one export of `domain` and hand back the ARN it minted.
async fn start_export(router: &MultiServiceRouter, domain: &str) -> String {
    let started = ok_call(
        router,
        "StartDomainExport",
        &json!({ "domainName": domain, "s3Bucket": BUCKET }),
    )
    .await;
    member(&started, "exportArn")
        .unwrap_or_else(|| panic!("the start of {domain} minted no exportArn: {started:?}"))
}

/// The first page of `request` at one record a page, and the token it hands back.
async fn first_page_token(router: &MultiServiceRouter, request: &Value) -> String {
    let mut body = request.clone();
    body.as_object_mut()
        .expect("a JSON object")
        .insert("maxResults".to_string(), json!(1));
    let listed = ok_call(router, "ListExports", &body).await;
    member(&listed, "nextToken")
        .unwrap_or_else(|| panic!("expected a nextToken from {body:?}, got {listed:?}"))
}

/// One `ListExports` call carrying `token`, at one record a page.
async fn page_with_token(
    router: &MultiServiceRouter,
    request: &Value,
    token: &str,
) -> (u16, Value) {
    let mut body = request.clone();
    let object = body.as_object_mut().expect("a JSON object");
    object.insert("maxResults".to_string(), json!(1));
    object.insert("nextToken".to_string(), json!(token));
    call(router, "ListExports", &body).await
}

/// The unauthenticated token form a caller can compute for itself: hex of
/// `"<offset>.<the first 8 hex characters of SHA-256 over the enumeration's name>"`.
///
/// Spelled out here because a value only a caller's own arithmetic produces is exactly the
/// case the rule is about — a well-formed position nobody was offered — and nothing of the
/// service is consulted to build it.
fn self_minted_digest_token(offset: usize, domain_filter: Option<&str>) -> String {
    use ::sha2::Digest as _;
    let mut hasher = ::sha2::Sha256::new();
    match domain_filter {
        Some(domain) => {
            hasher.update(b"domain:");
            hasher.update(domain.as_bytes());
        }
        None => hasher.update(b"all"),
    }
    let digest = ::hex::encode(hasher.finalize());
    ::hex::encode(format!("{offset}.{}", &digest[..8]))
}

/// A cursor a caller might guess the service carries, and the same cursor behind an
/// authenticator the caller made up — base64, the rendering an opaque token is handed back
/// in.
fn self_minted_cursor_tokens(offset: usize, domain_filter: Option<&str>) -> Vec<(String, String)> {
    let scope = match domain_filter {
        Some(domain) => format!("exports:domain:{domain}"),
        None => "exports:all".to_string(),
    };
    let cursor = format!("{offset}\u{1f}{}", scope_digest(&scope));
    let mut tokens = vec![(
        "a cursor with no authenticator at all".to_string(),
        ::aws_smithy_types::base64::encode(cursor.as_bytes()),
    )];
    for (what, byte) in [("all-zero", 0_u8), ("all-ones", 0xff_u8)] {
        tokens.push((
            format!("a cursor behind an {what} authenticator"),
            ::aws_smithy_types::base64::encode(
                [&vec![byte; AUTHENTICATOR_BYTES][..], cursor.as_bytes()].concat(),
            ),
        ));
    }
    tokens
}

/// `token` with the character at `index` changed, keeping it a character every opaque
/// rendering of a token uses — so the value still has an issued token's shape and differs
/// from the issued one in a single place.
fn token_with_one_character_changed(token: &str, index: usize) -> String {
    token
        .chars()
        .enumerate()
        .map(|(position, character)| match (position == index, character) {
            (false, character) => character,
            (true, 'a') => 'b',
            (true, _) => 'a',
        })
        .collect()
}

/// Values a caller can assemble at the boundary after `offset` records of the enumeration
/// `domain_filter` selects, none of which this store issued: its own cursor, forged
/// authenticators, the issued token with one character changed, a token another store
/// issued for the same enumeration, and plain nonsense.
fn forgeries(
    issued: &str,
    offset: usize,
    domain_filter: Option<&str>,
    issued_by_another_store: &str,
) -> Vec<(String, String)> {
    let mut rows = vec![(
        "a self-minted offset behind a digest of the enumeration's name".to_string(),
        self_minted_digest_token(offset, domain_filter),
    )];
    rows.extend(self_minted_cursor_tokens(offset, domain_filter));
    // The first character, the last, and one in the middle: a token differs from an issued
    // one in its authenticator or in its cursor, and neither may be honoured.
    for index in [0, issued.chars().count() / 2, issued.chars().count() - 1] {
        rows.push((
            format!("the issued token with character {index} changed"),
            token_with_one_character_changed(issued, index),
        ));
    }
    rows.push((
        "a token another store issued for the same enumeration".to_string(),
        issued_by_another_store.to_string(),
    ));
    for nonsense in ["garbage", "!!!!", "abc", "zzzz", "30", "39393939"] {
        rows.push((format!("the nonsense value {nonsense:?}"), nonsense.to_string()));
    }
    rows
}

/// At every page boundary the token the page handed back is the ONLY value that continues
/// the enumeration; the whole walk reports each record exactly once in creation order.
#[tokio::test]
async fn only_the_token_a_page_issued_continues_the_enumeration() {
    let domains = ["alpha", "beta"];
    let order = ["alpha", "beta", "alpha", "alpha", "beta"];

    let router = emulator_with_domains(&domains);
    let mut created: Vec<(&str, String)> = Vec::new();
    for domain in order {
        created.push((domain, start_export(&router, domain).await));
    }

    // A SECOND emulator holding the same records, standing for another store — another
    // process, or a restarted one. Its tokens are well-formed and name real positions of
    // the same enumeration, and are still positions THIS store never offered.
    let other = emulator_with_domains(&domains);
    for domain in order {
        start_export(&other, domain).await;
    }

    // The enumerations this operation offers: the records as a whole, and the ones each
    // `domainName` filter selects.
    let enumerations: Vec<(&str, Option<&str>, Value)> = vec![
        ("the unfiltered enumeration", None, json!({})),
        (
            "the alpha filter",
            Some("alpha"),
            json!({ "domainName": "alpha" }),
        ),
        (
            "the beta filter",
            Some("beta"),
            json!({ "domainName": "beta" }),
        ),
    ];

    for (case, domain_filter, request) in enumerations {
        let expected: Vec<String> = created
            .iter()
            .filter(|(domain, _)| domain_filter.is_none_or(|filter| *domain == filter))
            .map(|(_, arn)| arn.clone())
            .collect();
        let from_another_store = first_page_token(&other, &request).await;

        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let listed = match &token {
                Some(value) => {
                    let (status, answered) = page_with_token(&router, &request, value).await;
                    assert_eq!(
                        status, 200,
                        "case {case}: the token this enumeration issued must continue it, \
                         expected HTTP 200, got {status} with {answered:?}"
                    );
                    answered
                }
                None => {
                    let mut body = request.clone();
                    body.as_object_mut()
                        .expect("a JSON object")
                        .insert("maxResults".to_string(), json!(1));
                    ok_call(&router, "ListExports", &body).await
                }
            };
            seen.extend(summary_arns(&listed));
            let Some(issued) = member(&listed, "nextToken") else {
                break;
            };

            // At this boundary, every value a caller could offer instead of the issued
            // token is refused — and refusing it changes nothing about the enumeration,
            // which the issued token goes on to continue on the next turn of this loop.
            for (what, forged) in forgeries(&issued, seen.len(), domain_filter, &from_another_store)
            {
                let (status, answered) = page_with_token(&router, &request, &forged).await;
                assert_eq!(
                    status, 400,
                    "case {case} after {} records, {what}: expected HTTP 400 for nextToken \
                     {forged:?}, got {status} with {answered:?}",
                    seen.len()
                );
                assert_eq!(
                    error_code(&answered),
                    "InvalidNextTokenException",
                    "case {case} after {} records, {what}: expected InvalidNextTokenException \
                     for nextToken {forged:?}, got {answered:?}",
                    seen.len()
                );
            }

            assert!(
                (MIN_NEXT_TOKEN_LEN..=MAX_NEXT_TOKEN_LEN).contains(&issued.chars().count()),
                "case {case}: an issued token must stay inside the modelled NextToken \
                 bounds, got {} characters",
                issued.chars().count()
            );
            assert!(
                seen.len() <= expected.len(),
                "case {case}: the walk reported {} records of {}",
                seen.len(),
                expected.len()
            );
            token = Some(issued);
        }

        assert_eq!(
            seen, expected,
            "case {case}: following only the issued tokens must report every record exactly \
             once in creation order, got {seen:?}"
        );
    }
}

/// A `domainName` the model leaves unbounded does not grow the token the service issues
/// past the bound the `NextToken` member declares, and the token is honoured whatever the
/// filter's length.
#[tokio::test]
async fn an_issued_token_is_bounded_whatever_the_filter_holds() {
    // The published domain-name length range, at both ends and inside it: what travels in
    // the cursor is a stand-in for the enumeration, so the issued token is one width
    // whatever the filter holds.
    let names: Vec<String> = [MIN_DOMAIN_NAME_LEN, 64, MAX_DOMAIN_NAME_LEN]
        .iter()
        .map(|length| "d".repeat(*length))
        .collect();
    let domains: Vec<&str> = names.iter().map(String::as_str).collect();
    let router = emulator_with_domains(&domains);

    let mut widths: Vec<usize> = Vec::new();
    for domain in &domains {
        let first = start_export(&router, domain).await;
        let second = start_export(&router, domain).await;
        let request = json!({ "domainName": domain });

        let token = first_page_token(&router, &request).await;
        assert!(
            (MIN_NEXT_TOKEN_LEN..=MAX_NEXT_TOKEN_LEN).contains(&token.chars().count()),
            "case a filter of {} characters: an issued token must stay inside the modelled \
             NextToken bounds, got {} characters",
            domain.len(),
            token.chars().count()
        );
        widths.push(token.chars().count());

        let (status, answered) = page_with_token(&router, &request, &token).await;
        assert_eq!(
            status, 200,
            "case a filter of {} characters: expected HTTP 200 continuing its own \
             enumeration, got {status} with {answered:?}",
            domain.len()
        );
        assert_eq!(
            summary_arns(&answered),
            vec![second.clone()],
            "case a filter of {} characters: expected the record after {first}, got \
             {answered:?}",
            domain.len()
        );
    }

    assert!(
        widths.windows(2).all(|pair| pair[0] == pair[1]),
        "an issued token must be one width whatever the filter holds, got {widths:?}"
    );
}
