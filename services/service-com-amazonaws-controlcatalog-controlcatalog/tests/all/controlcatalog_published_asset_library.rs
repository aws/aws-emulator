// SPDX-License-Identifier: CC0-1.0

//! The Control Catalog serves a common control's PUBLISHED paragraph verbatim.
//!
//! The rule under test: **the Control Catalog is an Amazon Web Services-owned PUBLICATION,
//! so a library entry carries the published `Description` TEXT — not a paraphrase of its
//! subject — wherever the library is read**. `CommonControlSummary$Description` is
//! `@required` and documented as the description of the common control
//! (`smithy_query(query="shape", shape="CommonControlSummary",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`),
//! and `ListCommonControls`'s filter only "narrows the results to a specific objective"
//! while `MaxResults`/`NextToken` only page what is published — none of the three changes
//! what an entry says.
//!
//! The sibling `published_common_control_identity.rs` pins the published ARN SET and names
//! an objective filter enumerates, and asserts only that each entry carries SOME
//! description; the paragraph itself is what this suite pins, over what the rule
//! generalises over: the entry (one row per published paragraph this project holds), the
//! listing the entry is read through (narrowed to its objective, and the whole library
//! unfiltered), and the page size the listing is walked with (its own page, one entry per
//! page so the token is resumed, and a size that splits the set unevenly).
//!
//! Every call goes through a router with this service mounted on one engine, exactly as the
//! production router mounts it, so each assertion exercises the real wire path. The suite
//! needs this service alone, so it lives in this crate's own test target rather than in the
//! router's, whose one binary links every service crate and has to stay inside the link
//! budget.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header naming `controlcatalog`: the credential scope the router
/// picks the claiming service by. The signature is never verified here.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20240101/us-east-1/controlcatalog/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// Every page size a listing is walked with: its own page, one entry at a time (so a
/// filter's `NextToken` is resumed), and a size that splits the larger sets unevenly.
///
/// `pub(crate)`: the sibling Control Catalog suite of this target walks the same listings,
/// so the page sizes, the session, the ARN form and the paginated walk below are shared
/// rather than written a second time.
pub(crate) const PAGE_SIZES: [Option<u32>; 3] = [None, Some(1), Some(3)];

/// One common control whose published paragraph this project holds: `(published identifier,
/// the ARN of the objective it is published under, the published paragraph)`.
///
/// Source: the Control Catalog's own published common-control library, which names each
/// entry `arn:{PARTITION}:controlcatalog:::common-control/{identifier}` and publishes that
/// paragraph for it (the table `src/state/published_ontology.rs` seeds, whose header carries
/// that provenance and says which entries' wording this project holds). The rows are the
/// `Asset lifecycle management` set; the entry of that set whose published wording this
/// project does NOT hold is absent here, because no paragraph is reconstructed.
const PUBLISHED_PARAGRAPHS: &[(&str, &str, &str)] = &[
    (
        "aaaq1vhzpslfrk1o4hvgk3ti4",
        "5ve4jodybrg8wnky75fp50sbf",
        "Assess potential security and compliance risks as part of the asset acquisition \
         process.",
    ),
    (
        "eboqkjlzo44e0ia5wba1770tw",
        "5ve4jodybrg8wnky75fp50sbf",
        "Configure assets securely prior to deployment in the environment. Confirm the \
         proper integration of new assets with existing systems.",
    ),
    (
        "bme9uq29isv0jdrdy4yj2c702",
        "5ve4jodybrg8wnky75fp50sbf",
        "Retire and dispose of assets, including media, that are no longer needed. Securely \
         erase or destroy any sensitive data before asset disposal.",
    ),
];

/// Every objective the catalog serves no common-control set for, by the identifier its
/// published ARN carries.
///
/// The library publishes records under every objective it publishes, and this project
/// serves the set it records for an objective. For the entries below it records none: the
/// library's own identifiers and paragraphs for the records under those objectives are not
/// held by this project, and `Arn`, `Name` and `Description` are all `@required` on a
/// common-control summary
/// (`smithy_query(query="shape", shape="CommonControlSummary",
/// model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`),
/// so no record of such a set has anything to be served with. The OBJECTIVE itself is
/// served, because its own published identity and name are known and a client joins on the
/// objective ARN a recorded page carries, so a listing narrowed to it answers with no
/// records — which is what the suites that walk every objective's set read this census for.
/// `pub(crate)`: one census for this target, so the suites agree on which objectives these
/// are.
pub(crate) const OBJECTIVES_WITH_NO_RECORDED_COMMON_CONTROL_SET: &[&str] = &[
    // Incident metrics and continuous improvement
    "710tiwdcbaqxcewwfhpfu40xx",
    // Privacy Laws
    "b6m4bg3ob2ykcngfb5w31or7t",
];

/// Does [`OBJECTIVES_WITH_NO_RECORDED_COMMON_CONTROL_SET`] name the objective `arn`?
pub(crate) fn serves_no_common_control_set(arn: &str) -> bool {
    let served = arn.rsplit('/').next().unwrap_or_default();
    OBJECTIVES_WITH_NO_RECORDED_COMMON_CONTROL_SET.contains(&served)
}

/// Every domain the catalog serves no objective set for, by the identifier its published
/// ARN carries.
///
/// The library publishes objectives under every domain it publishes, and this project
/// serves an objective under the identifier the library publishes it under — the identity
/// of a published entry is ASSIGNED by the library and derivable from nothing in a
/// request, so an objective this project cannot name that way has no ARN a client can join
/// on and is not served (see `src/state.rs`'s `published_ontology_arn`). For the domains
/// below this project holds no published objective identifier at all, so a listing
/// narrowed to one of them answers with no objectives — which is what the suites that walk
/// every domain read this census for. The DOMAINS themselves are served, because the whole
/// published domain set is known: a recorded `ListDomains` page carries it.
/// `pub(crate)`: one census for this target, so the suites agree on which domains these
/// are.
pub(crate) const DOMAINS_WITH_NO_RECORDED_OBJECTIVE_SET: &[&str] = &[
    // Vendor and supply chain management
    "22ctir35fm1yojdh1sr4iucq7",
    // Network security
    "2oc9yao2szxsquya737481hw9",
    // Risk management and security assessments
    "70qzkmyi2s3oxheokg6jqqiy7",
    // Log monitoring and accountability
    "996b3qixyfm57kat9vwwu8hy1",
    // Physical security
    "bn9ck1b74fp4b4wdysq0fanpc",
    // Security strategy, governance, and compliance
    "bqimrxnye01kph8z4lvy0ndp8",
];

/// Does [`DOMAINS_WITH_NO_RECORDED_OBJECTIVE_SET`] name the domain `arn`?
pub(crate) fn serves_no_objective_set(arn: &str) -> bool {
    let served = arn.rsplit('/').next().unwrap_or_default();
    DOMAINS_WITH_NO_RECORDED_OBJECTIVE_SET.contains(&served)
}

/// Does either census name `arn` — a domain this project holds no published objective
/// identifier under, or an objective it holds no published common-control identifier
/// under?
///
/// What a suite that walks a PARENT of either kind reads, so one rule covers both: a
/// parent the censuses name serves no child set, and every other parent serves one.
pub(crate) fn serves_no_child_set(arn: &str) -> bool {
    serves_no_objective_set(arn) || serves_no_common_control_set(arn)
}

/// A router with the Control Catalog mounted over one engine — one emulator session.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_controlcatalog_controlcatalog::EmulatedService::new(engine),
    );
    router
}

/// The ARN the catalog names an entry of `kind` and `identifier` by.
pub(crate) fn catalog_arn(kind: &str, identifier: &str) -> String {
    format!("arn:aws:controlcatalog:::{kind}/{identifier}")
}

/// POST one request to the mounted service and require the modeled 200.
///
/// `pub(crate)`: the ONE signed POST this target makes against the Control Catalog, so a
/// sibling suite reading a single entry back goes through the same front door as the
/// paginated walk below rather than building a second request of its own.
pub(crate) async fn post_ok(
    router: &MultiServiceRouter,
    uri: &str,
    body: &str,
    case: &str,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("http://localhost{uri}"))
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case}: expected 200 from {uri} with {body}, got {status} and {parsed}"
    );
    parsed
}

/// A member of a served entry, as a string, or a panic naming the case.
///
/// `pub(crate)`: the ONE reader of a served entry's member for this target's Control Catalog
/// suites, so a sibling suite that walks `/objectives` or `/domains` reports a missing
/// member the same way rather than defining a second copy of this.
pub(crate) fn member<'a>(entry: &'a Value, path: &[&str], case: &str) -> &'a str {
    let mut cursor = entry;
    for step in path {
        cursor = &cursor[*step];
    }
    cursor
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: {path:?} is missing or not a string in {entry:?}"))
}

/// The body that narrows `ListObjectives` to one domain ARN.
///
/// `pub(crate)`: the one spelling of that filter for this target's Control Catalog suites.
pub(crate) fn domain_filter(domain_arn: &str) -> String {
    format!(r#"{{"ObjectiveFilter":{{"Domains":[{{"Arn":"{domain_arn}"}}]}}}}"#)
}

/// Walk `/common-controls` to its end, following `NextToken`, and return every entry it
/// served, keyed by `Arn`.
async fn common_controls(
    router: &MultiServiceRouter,
    page_size: Option<u32>,
    body: &str,
    case: &str,
) -> BTreeMap<String, Value> {
    listed_by_arn(router, "/common-controls", "CommonControls", page_size, body, case).await
}

/// Walk the listing at `path` to its end, following `NextToken`, and return every entry it
/// served, keyed by `Arn`.
///
/// `pub(crate)`: one paginated walk of this service's listings for this target, so a sibling
/// suite reading `/domains` or `/objectives` resumes a token exactly as the walk here does.
pub(crate) async fn listed_by_arn(
    router: &MultiServiceRouter,
    path: &str,
    items_key: &str,
    page_size: Option<u32>,
    body: &str,
    case: &str,
) -> BTreeMap<String, Value> {
    /// More pages than the published library could ever hold at one entry per page: a token
    /// that failed to advance would otherwise loop forever.
    const PAGE_LIMIT: usize = 2_000;

    let mut served: BTreeMap<String, Value> = BTreeMap::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut query: Vec<String> = Vec::new();
        if let Some(size) = page_size {
            query.push(format!("maxResults={size}"));
        }
        if let Some(token) = token.as_deref() {
            query.push(format!("nextToken={token}"));
        }
        let uri = if query.is_empty() {
            path.to_string()
        } else {
            format!("{path}?{}", query.join("&"))
        };
        let page = post_ok(router, &uri, body, case).await;
        let items = page
            .get(items_key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case}: {uri} must answer a {items_key} list, got {page}")
            });
        for item in items {
            let arn = item
                .get("Arn")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case}: every entry carries its ARN, got {item}"))
                .to_string();
            served.insert(arn, item);
        }
        pages += 1;
        assert!(
            pages <= PAGE_LIMIT,
            "case {case}: {uri} did not terminate within {PAGE_LIMIT} pages"
        );
        token = page
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        match token.as_deref() {
            // The token is spliced into the query string above, so a spelling that needed
            // percent-encoding would silently turn a resumed walk into a first-page-only
            // one: it is checked here rather than assumed.
            Some(spelling) => assert!(
                !spelling.is_empty()
                    && spelling.chars().all(|character| {
                        character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | '~')
                    }),
                "case {case}: a pagination token must be safe to carry in a query string, \
                 got {spelling:?}"
            ),
            None => return served,
        }
    }
}

/// Every published paragraph is served verbatim, through the entry's objective filter and
/// through the unfiltered library, at every page size.
#[tokio::test]
async fn every_published_common_control_paragraph_is_served_verbatim() {
    let router = emulator();

    for page_size in PAGE_SIZES {
        // The whole library, walked once per page size: the filtered read below must agree
        // with it entry for entry.
        let case = format!("library maxResults={page_size:?}");
        let whole = common_controls(&router, page_size, "{}", &case).await;
        assert!(
            !whole.is_empty(),
            "case {case}: the catalog must publish its common controls"
        );

        for (identifier, objective_identifier, published) in PUBLISHED_PARAGRAPHS {
            let arn = catalog_arn("common-control", identifier);
            let objective_arn = catalog_arn("objective", objective_identifier);
            let filter = format!(
                r#"{{"CommonControlFilter":{{"Objectives":[{{"Arn":"{objective_arn}"}}]}}}}"#
            );
            let case = format!("{identifier} maxResults={page_size:?}");
            let filtered = common_controls(&router, page_size, &filter, &case).await;

            for (listing, served) in [("objective filter", &filtered), ("unfiltered", &whole)] {
                let case = format!("{case} {listing}");
                let entry = served.get(&arn).unwrap_or_else(|| {
                    panic!(
                        "case {case}: the library must publish {arn}, got {:?}",
                        served.keys()
                    )
                });
                let description = entry
                    .get("Description")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case}: Description is required, got {entry}")
                    });
                assert_eq!(
                    description, *published,
                    "case {case}: expected the catalog's published paragraph \
                     {published:?}, got {description:?}"
                );
            }

            assert_eq!(
                filtered.get(&arn),
                whole.get(&arn),
                "case {case}: the filtered and the unfiltered listing must report one record"
            );
        }
    }
}
