// SPDX-License-Identifier: CC0-1.0

//! The ONE page-size rule every operation that takes `MaxResults` serves.
//!
//! Autocomplete, Geocode, ReverseGeocode, SearchNearby, SearchText and Suggest all
//! size a page the same way: the `MaxResults` the caller named, that operation's
//! documented "Default value" where the caller named none, held inside the modelled
//! `range` of its own `MaxResults` member — which is also the bound a value outside
//! it is REFUSED against, so the ceiling a page is sized by and the ceiling a
//! request is held to are one ceiling per operation.
//!
//! Each test is a TABLE spanning what the rule generalises over: the operation the
//! limit arrived at (every operation that declares the member), the default/ceiling
//! pair that operation publishes, and the limit asked for — none, the bottom of the
//! range, sizes between, the documented default, the ceiling, and one past each
//! published bound. Every expected count is derived from what the same operation
//! answers at its ceiling, so no row asserts a figure typed out by hand.
//!
//! SOURCE of each pair below: the `MaxResults` member of that operation's request
//! shape (`smithy_query` query="shape"
//! shape="AutocompleteRequest,GeocodeRequest,ReverseGeocodeRequest,SearchNearbyRequest,SearchTextRequest,SuggestRequest").

use serde_json::{json, Value};

use crate::places_catalog::{
    assert_member_refusal, assert_success, items, with_world_search_area, Emulator,
};

/// One operation that takes `MaxResults`, and the pair its page size is computed
/// from.
#[derive(Clone)]
struct PagedOperation {
    /// The operation, as a case name spells it.
    case: &'static str,
    /// Its route, from this crate's `OPERATIONS.md`.
    path: &'static str,
    /// The request every row drives it with, minus `MaxResults`: a query that
    /// matches several catalog places, which is what makes a page size observable.
    request: Value,
    /// "Default value" in this operation's `MaxResults` documentation: what a
    /// request that names no limit is served.
    default: usize,
    /// The inclusive top of this operation's modelled `MaxResults` range.
    ceiling: i64,
    /// Whether this operation's answer to the request above holds MORE matches
    /// than its own default, so the DEFAULT — not the size of the answer — is what
    /// bounds the page of a request that names no limit.
    default_binds: bool,
}

/// Every operation that declares `MaxResults`, with the pair it publishes.
fn paged_operations() -> Vec<PagedOperation> {
    vec![
        PagedOperation {
            // `AutocompleteRequest$MaxResults`: "Default value: 5", `range 1..20`.
            case: "autocomplete",
            path: "/v2/autocomplete",
            request: json!({"QueryText": "Seattle"}),
            default: 5,
            ceiling: 20,
            default_binds: true,
        },
        PagedOperation {
            // `GeocodeRequest$MaxResults`: "Default value: 20", `range 1..100`.
            case: "geocode",
            path: "/v2/geocode",
            request: json!({"QueryText": "Seattle"}),
            default: 20,
            ceiling: 100,
            default_binds: false,
        },
        PagedOperation {
            // `ReverseGeocodeRequest$MaxResults`: "Default value: 1",
            // `range 1..100` — the one operation of the group whose default is not
            // its siblings'. The anchor is a city the catalog holds no street
            // crossings in, because a reverse geocode reports the crossings near
            // each place it RESOLVES beside them: `MaxResults` sizes the places a
            // position is resolved to, which is what this rule reads.
            case: "reverse-geocode",
            path: "/v2/reverse-geocode",
            request: json!({"QueryPosition": [-118.243_7, 34.052_2], "QueryRadius": 50_000}),
            default: 1,
            ceiling: 100,
            default_binds: true,
        },
        PagedOperation {
            // `SearchNearbyRequest$MaxResults`: "Default value: 20",
            // `range 1..100`.
            case: "search-nearby",
            path: "/v2/search-nearby",
            request: json!({"QueryPosition": [-122.330_062, 47.603_832], "QueryRadius": 20_000}),
            default: 20,
            ceiling: 100,
            default_binds: false,
        },
        PagedOperation {
            // `SearchTextRequest$MaxResults`: "Default value: 20", `range 1..100`.
            // The harness adds the search area SearchText requires.
            case: "search-text",
            path: "/v2/search-text",
            request: json!({"QueryText": "coffee"}),
            default: 20,
            ceiling: 100,
            default_binds: false,
        },
        PagedOperation {
            // `SuggestRequest$MaxResults`: "Default value: 20", `range 1..100`.
            case: "suggest",
            path: "/v2/suggest",
            request: json!({"QueryText": "Seattle"}),
            default: 20,
            ceiling: 100,
            default_binds: false,
        },
    ]
}

/// `operation`'s request with `max_results` added when the row names one.
fn body(operation: &PagedOperation, max_results: Option<i64>) -> Value {
    let mut body = operation.request.clone();
    if let Some(max_results) = max_results {
        body["MaxResults"] = json!(max_results);
    }
    with_world_search_area(operation.path, body)
}

/// How many results `operation` serves for `max_results`.
async fn page_length(
    emulator: &Emulator,
    case: &str,
    operation: &PagedOperation,
    max_results: Option<i64>,
) -> usize {
    let call = emulator
        .post(operation.path, &body(operation, max_results))
        .await;
    assert_success(case, &call);
    items(&call.json()).len()
}

/// A page holds the `MaxResults` the caller named, the operation's documented
/// default where the caller named none, and never more results than the query
/// matched.
#[tokio::test]
async fn every_page_is_the_limit_asked_for_or_the_documented_default() {
    let emulator = Emulator::new();
    for operation in paged_operations() {
        // What the operation has to serve, read from the operation itself at its
        // own ceiling: every row's expectation is bounded by this rather than by a
        // count written out here.
        let available = page_length(
            &emulator,
            &format!("{}-at-the-ceiling", operation.case),
            &operation,
            Some(operation.ceiling),
        )
        .await;
        assert!(
            available >= 3,
            "case {}: this request must match at least three places for a page size to \
             be observable, got {available}",
            operation.case
        );
        if operation.default_binds {
            assert!(
                available > operation.default,
                "case {}: this request must match more than the documented default of {} \
                 for the default to be what bounds an unlimited request, got {available}",
                operation.case,
                operation.default
            );
        }

        for asked in [
            None,
            Some(1),
            Some(2),
            Some(3),
            Some(operation.default as i64),
            Some(operation.ceiling),
        ] {
            let wanted = asked.unwrap_or(operation.default as i64) as usize;
            let expected = wanted.min(available);
            let case = match asked {
                Some(asked) => format!("{}-max-results-{asked}", operation.case),
                None => format!("{}-no-max-results", operation.case),
            };
            let served = page_length(&emulator, &case, &operation, asked).await;
            assert_eq!(
                served, expected,
                "case {case}: expected {expected} results for MaxResults {asked:?} \
                 over {available} matches, got {served}"
            );
        }
    }
}

/// The ceiling a page is SIZED by is the ceiling a request is REFUSED against: a
/// limit at an operation's ceiling is served, and one past either published bound
/// is refused naming that same bound.
#[tokio::test]
async fn the_ceiling_a_page_is_sized_by_is_the_ceiling_a_request_is_held_to() {
    let emulator = Emulator::new();
    for operation in paged_operations() {
        let at_the_ceiling = page_length(
            &emulator,
            &format!("{}-at-the-ceiling", operation.case),
            &operation,
            Some(operation.ceiling),
        )
        .await;
        assert!(
            at_the_ceiling >= 1,
            "case {}: a limit at the ceiling of {} is inside the modelled range and must \
             be served, got {at_the_ceiling} results",
            operation.case,
            operation.ceiling
        );

        for (suffix, asked, rule) in [
            (
                "above-the-ceiling",
                operation.ceiling + 1,
                format!(
                    "'MaxResults' must not be greater than {}",
                    operation.ceiling
                ),
            ),
            (
                "below-the-floor",
                0,
                "'MaxResults' must not be less than 1".to_string(),
            ),
        ] {
            let case = format!("{}-{suffix}", operation.case);
            let call = emulator
                .post(operation.path, &body(&operation, Some(asked)))
                .await;
            assert_member_refusal(&case, &call, "MaxResults", &rule);
        }
    }
}
