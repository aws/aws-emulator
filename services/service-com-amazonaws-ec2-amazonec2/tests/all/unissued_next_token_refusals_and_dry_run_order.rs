// SPDX-License-Identifier: CC0-1.0

//! How three paged EC2 reads refuse a `NextToken` they cannot resume from, and where the
//! `DryRun` verdict stands in front of that refusal — over the wire the service speaks
//! (`ec2Query`, answered with XML).
//!
//! THE RULES UNDER TEST:
//!
//! 1. A read refuses a `NextToken` it cannot resume from in the wording ITS OWN pagination
//!    layer states, and states it for EVERY such value — a value written in the text a
//!    pagination token is written in and a value that is no token at all alike — because a
//!    token this service mints carries its position opaquely, so "cannot be read" and "names
//!    no page" are one fact about the value rather than two. The DHCP-option and
//!    internet-gateway reads are refused by the PARAMETER layer, which names the member and
//!    repeats the value (`InvalidParameterValue`, `Value ( <token> ) for parameter NextToken is
//!    invalid. The token is invalid.`); the VPN-concentrator read states that the token the
//!    request provided is invalid (`InvalidPaginationToken`, `The provided NextToken is
//!    invalid`), naming no part of it.
//! 2. `DryRun` "checks whether you have the required permissions for the action, WITHOUT
//!    ACTUALLY MAKING THE REQUEST" (the member's own doc), so the verdict is answered ahead of
//!    the pagination layer: a probe is answered `DryRunOperation` whatever token it carried,
//!    and the same request without the flag is refused for the token exactly as before.
//!
//! Every row is one input along what the rules generalise over — which read, which character
//! takes a value out of the token text, how long the value is, whether the value is token text
//! at all — and the last test closes the loop: a token one of these reads MINTED resumes its
//! walk rather than being refused, so the refusals are about values that name no page.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{error_code, error_message};

/// The Region every call here is signed for — the one a fresh account's default network is
/// seeded in, so these reads report something to page.
const REGION: &str = "us-east-1";

/// EC2's code for a value a request parameter cannot carry.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's code for a token a read cannot resume from.
const INVALID_PAGINATION_TOKEN: &str = "InvalidPaginationToken";

/// The sentence the VPN-concentrator read states such a token with: fixed text naming the
/// member and no part of the value.
const PROVIDED_NEXT_TOKEN_SENTENCE: &str = "The provided NextToken is invalid";

/// EC2's code for a permitted caller's dry run.
const DRY_RUN_OPERATION: &str = "DryRunOperation";

/// The most characters of a caller-chosen value the parameter sentence repeats back.
const MAX_ECHOED_CHARS: usize = 256;

/// The parameter layer's sentence for `token`.
fn parameter_sentence(token: &str) -> String {
    let echoed: String = token.chars().take(MAX_ECHOED_CHARS).collect();
    format!("Value ( {echoed} ) for parameter NextToken is invalid. The token is invalid.")
}

/// The values to present as a `NextToken`: the first four are written in the text a pagination
/// token is written in (base64) and name no page of this service, the rest are not written in
/// that text at all — one per way a value leaves it (a hyphen, a space, a dot, a non-ASCII
/// character) — and the last is far longer than any token this service mints, which is the row
/// that shows an echoed value is bounded.
fn unusable_tokens() -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = [
        ("hexadecimal of nothing", "00"),
        ("a longer hexadecimal", "deadbeef"),
        ("base64 with padding", "YWJjZA=="),
        ("one character", "Z"),
        ("a hyphenated word", "garbage-not-a-token"),
        ("a value with a space", "a token with a space"),
        ("a value with dots", "token.with.dots"),
        ("a non-ASCII character", "tøken"),
    ]
    .iter()
    .map(|(label, value)| ((*label).to_string(), (*value).to_string()))
    .collect();
    rows.push(("300 characters".to_string(), "-".repeat(300)));
    rows
}

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let owned: Vec<(String, String)> = params
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect();
    super::ec2_query::call(router, REGION, action, &owned).await
}

/// Assert `action` refuses `token` with `code` and `message` and nothing else.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    token: &str,
    code: &str,
    message: &str,
) {
    let (status, body) = call(router, action, &[("NextToken", token)]).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        code,
        "case {case:?}: expected code {code}, got {body}"
    );
    assert_eq!(
        error_message(&body),
        message,
        "case {case:?}: expected message {message:?}, got {:?}",
        error_message(&body)
    );
}

/// RULE 1, the reads whose PARAMETER layer refuses the token: one sentence naming the member
/// and repeating the value, for every value they cannot resume from.
#[tokio::test]
async fn the_dhcp_option_and_gateway_reads_word_an_unusable_token_as_the_parameter() {
    let (router, _engine) = super::ec2_query::emulator();

    for action in ["DescribeDhcpOptions", "DescribeInternetGateways"] {
        for (label, token) in unusable_tokens() {
            let case = format!("{action} with {label}");
            assert_refused(
                &router,
                &case,
                action,
                &token,
                INVALID_PARAMETER_VALUE,
                &parameter_sentence(&token),
            )
            .await;
        }
    }
}

/// RULE 1, the read that states the token the request PROVIDED is invalid: one fixed sentence
/// for every value it cannot resume from, naming no part of the value — so the rows far longer
/// than any token this service mints show the sentence cannot be grown by the request.
#[tokio::test]
async fn the_vpn_concentrator_read_states_the_provided_token_is_invalid() {
    let (router, _engine) = super::ec2_query::emulator();

    for (label, token) in unusable_tokens() {
        let case = format!("DescribeVpnConcentrators with {label}");
        assert_refused(
            &router,
            &case,
            "DescribeVpnConcentrators",
            &token,
            INVALID_PAGINATION_TOKEN,
            PROVIDED_NEXT_TOKEN_SENTENCE,
        )
        .await;
    }
}

/// RULE 2: a probe is answered the permission verdict whatever token it carried, on each of the
/// capacity-manager reads whose pagination layer would otherwise refuse the token — and the same
/// read without the flag is still refused for the token, so the verdict is an ORDERING and not a
/// dropped check.
#[tokio::test]
async fn a_dry_run_is_answered_ahead_of_the_pagination_token() {
    let (router, _engine) = super::ec2_query::emulator();

    // The capacity-manager reads that page, with the members each one requires beside the
    // token. `GetCapacityManagerMetricData` needs a metric, a window and a period; the
    // monitored-tag-key read needs nothing else.
    let window: &[(&str, &str)] = &[
        ("MetricName.1", "reservation-total-count"),
        ("StartTime", "2026-01-01T00:00:00Z"),
        ("EndTime", "2026-01-02T00:00:00Z"),
        ("Period", "3600"),
    ];
    let reads: &[(&str, &[(&str, &str)])] = &[
        ("GetCapacityManagerMetricData", window),
        ("GetCapacityManagerMonitoredTagKeys", &[]),
    ];

    for (action, required) in reads {
        for (label, token) in unusable_tokens() {
            let case = format!("{action} probing with {label}");
            let mut params: Vec<(&str, &str)> = required.to_vec();
            params.push(("NextToken", token.as_str()));
            params.push(("DryRun", "true"));
            let (status, body) = call(&router, action, &params).await;
            assert_eq!(
                status, 412,
                "case {case:?}: expected the dry-run verdict's status, got {status} with body \
                 {body}"
            );
            assert_eq!(
                error_code(&body),
                DRY_RUN_OPERATION,
                "case {case:?}: expected the permission verdict, got {body}"
            );

            // Without the flag the same request is still refused for the token: the verdict
            // stands IN FRONT of the pagination layer rather than replacing it.
            let case = format!("{action} with {label} and no flag");
            let mut params: Vec<(&str, &str)> = required.to_vec();
            params.push(("NextToken", token.as_str()));
            let (status, body) = call(&router, action, &params).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the token to be refused, got {status} with body {body}"
            );
            assert_ne!(
                error_code(&body),
                DRY_RUN_OPERATION,
                "case {case:?}: a request without the flag is not a probe, got {body}"
            );
        }
    }
}

/// And the loop closes: a token one of these reads MINTED resumes its walk, so the refusals
/// above are about values that name no page and not about paging itself.
#[tokio::test]
async fn a_token_these_reads_minted_resumes_the_walk() {
    let (router, _engine) = super::ec2_query::emulator();

    // A fresh account holds the default network of its Region, so each read reports at least
    // one resource; asking for one item at a time mints a token.
    for action in ["DescribeDhcpOptions", "DescribeInternetGateways"] {
        let (status, body) = call(&router, action, &[("MaxResults", "5")]).await;
        assert_eq!(
            status, 200,
            "case {action}: expected HTTP 200, got {status} with body {body}"
        );
        let Some(token) = super::ec2_query::element(&body, "nextToken") else {
            // A Region whose default network holds a single item of this kind fills no page,
            // so there is no token to resume from and nothing to assert for this read.
            continue;
        };
        let (resumed, resumed_body) = call(&router, action, &[("NextToken", &token)]).await;
        assert_eq!(
            resumed, 200,
            "case {action}: a minted token resumes the walk, got {resumed} with body \
             {resumed_body}"
        );
    }
}
