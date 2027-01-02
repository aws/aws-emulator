// SPDX-License-Identifier: CC0-1.0

//! What a read of the live sources one source location CONTAINS reports, end to
//! end over HTTP.
//!
//! Every assertion here goes through the production router with THIS service
//! mounted on it: a signed request is built, dispatched and the JSON response
//! read back — so what is checked is the emulator's wire behaviour, not a
//! handler's return value. It mounts this service alone, so it lives in this
//! crate rather than in the router's own test target, which links every service
//! crate at once.
//!
//! The rule under test is the one every paginated read of a CONTAINED resource
//! implements: the listing reports exactly the sources the container the route
//! names holds, each rendered from the record the create stored, in the one
//! order they are stored in — the name each is held under — handing out at most
//! one page at a time with an opaque token the next page resumes after, so
//! concatenating the pages of any page size yields that whole set once. Nothing
//! of another container or of the other source kind is reported, a token this
//! service never issued is refused rather than served from an invented
//! boundary, and a container the account does not hold is answered as a miss.
//!
//! The tables span what the rule generalises over: how many live sources the
//! container holds, the page size the request asks for, which container the
//! route names, and what a live source carries.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region this suite signs for, so the ARNs it builds are the ones the
/// request's SigV4 credential scope names.
const REGION: &str = "us-east-1";

/// The account every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The signature a request of this suite carries. It is never verified here
/// (this router runs with request authentication off); the `Authorization`
/// header's CREDENTIAL SCOPE is what matters, since it routes the request to
/// this service and tells the handler which Region's ARN to mint.
const SIGNATURE: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// `ListLiveSources`, the creates and the reads this suite drives all answer
/// HTTP 200
/// (`smithy_query(query="operation",operation="ListLiveSources,CreateLiveSource,CreateVodSource")`).
const OK_STATUS: u16 = 200;

/// The refusal a route answers a name the account holds no source location
/// under with: HTTP 404 under the error code `NotFoundException`.
const NOT_FOUND_STATUS: u16 = 404;
const NOT_FOUND_CODE: &str = "NotFoundException";

/// The refusal this service answers a request its model cannot constrain with:
/// `BadRequestException`, HTTP 400 — the one client error the MediaTailor model
/// declares.
const BAD_REQUEST_STATUS: u16 = 400;
const BAD_REQUEST_CODE: &str = "BadRequestException";

/// `MaxResults`' documented default: "The default value is 100"
/// (`smithy_query(query="operation",operation="ListLiveSources")`), pinned here
/// so a request that asks for no page size is checked against the figure the
/// model documents rather than against whatever the handler happens to use.
const DEFAULT_PAGE_SIZE: usize = 100;

/// The largest number of live sources any case of this suite stores, which
/// bounds the number of pages a walk of one container can take.
const MAX_SOURCES_IN_A_CASE: usize = 5;

/// One dispatched request's answer.
struct Reply {
    status: u16,
    /// The `x-amzn-errortype` header restJson1 resolves an error shape from.
    error_code: String,
    /// The parsed JSON body, or `Value::Null` for an empty one.
    body: Value,
}

impl Reply {
    fn get(&self, pointer: &str) -> &Value {
        self.body.pointer(pointer).unwrap_or(&Value::Null)
    }

    fn string(&self, pointer: &str) -> String {
        self.get(pointer).as_str().unwrap_or_default().to_string()
    }

    /// The refusal's text, read under whichever member the error shape that
    /// answered declares for it: this service's one modelled error spells it
    /// `Message`, the shapes it synthesises spell it `message`.
    fn message(&self) -> String {
        match self.get("/Message").as_str() {
            Some(text) => text.to_string(),
            None => self.get("/message").as_str().unwrap_or_default().to_string(),
        }
    }

    /// The items the listing reported, empty for a page that reported none.
    fn items(&self) -> Vec<Value> {
        self.get("/Items").as_array().cloned().unwrap_or_default()
    }

    /// The continuation token the page carried, or `None` when it carried none.
    fn next_token(&self) -> Option<String> {
        self.get("/NextToken").as_str().map(str::to_string)
    }
}

/// The emulator under test: the MediaTailor service mounted on the real router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        Self { router }
    }

    async fn request(&self, method: &str, uri: &str, body: Option<Value>) -> Reply {
        let payload = match body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("api.mediatailor.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/mediatailor/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature={SIGNATURE}"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// `CreateSourceLocation`: the container a source is addressed through
    /// (`POST /sourceLocation/{SourceLocationName}`).
    async fn create_source_location(&self, name: &str) -> Reply {
        self.request(
            "POST",
            &format!("/sourceLocation/{}", encode(name)),
            Some(json!({ "HttpConfiguration": { "BaseUrl": "https://origin.example.com" } })),
        )
        .await
    }

    async fn delete_source_location(&self, name: &str) -> Reply {
        self.request("DELETE", &format!("/sourceLocation/{}", encode(name)), None)
            .await
    }

    /// `CreateLiveSource` / `CreateVodSource`: both identifiers are
    /// `@httpLabel`s and every other member travels in the body
    /// (`POST /sourceLocation/{SourceLocationName}/<kind>/{<Kind>Name}`).
    async fn create_source(
        &self,
        kind: &str,
        source_location: &str,
        name: &str,
        body: &Value,
    ) -> Reply {
        self.request(
            "POST",
            &format!(
                "/sourceLocation/{}/{kind}/{}",
                encode(source_location),
                encode(name)
            ),
            Some(body.clone()),
        )
        .await
    }

    async fn delete_live_source(&self, source_location: &str, name: &str) -> Reply {
        self.request(
            "DELETE",
            &format!(
                "/sourceLocation/{}/liveSource/{}",
                encode(source_location),
                encode(name)
            ),
            None,
        )
        .await
    }

    /// `ListLiveSources`: the container is an `@httpLabel` and the page size and
    /// the continuation token are `@httpQuery` members
    /// (`GET /sourceLocation/{SourceLocationName}/liveSources`).
    async fn list_live_sources(
        &self,
        source_location: &str,
        page_size: Option<usize>,
        next_token: Option<&str>,
    ) -> Reply {
        let mut query: Vec<String> = Vec::new();
        if let Some(size) = page_size {
            query.push(format!("maxResults={size}"));
        }
        if let Some(token) = next_token {
            query.push(format!("nextToken={}", encode(token)));
        }
        let suffix = if query.is_empty() {
            String::new()
        } else {
            format!("?{}", query.join("&"))
        };
        self.request(
            "GET",
            &format!(
                "/sourceLocation/{}/liveSources{suffix}",
                encode(source_location)
            ),
            None,
        )
        .await
    }

    /// Every live source the container holds, walked page by page the way a
    /// paginating client does: each page's token is handed to the next request
    /// until a page carries none.
    async fn list_all_live_sources(
        &self,
        source_location: &str,
        page_size: Option<usize>,
        case: &str,
    ) -> Vec<Value> {
        let mut collected: Vec<Value> = Vec::new();
        let mut token: Option<String> = None;
        // A page reports at least one item whenever one is left, so a walk of a
        // bounded store ends in a bounded number of pages; the cap only keeps a
        // regression from looping forever.
        for _ in 0..=(MAX_SOURCES_IN_A_CASE + 1) {
            let page = self
                .list_live_sources(source_location, page_size, token.as_deref())
                .await;
            assert_eq!(
                page.status, OK_STATUS,
                "case {case:?}: expected the listing to be served, got {} {:?}",
                page.status, page.body
            );
            let items = page.items();
            if let Some(size) = page_size {
                assert!(
                    items.len() <= size,
                    "case {case:?}: expected at most {size} item(s) in a page, got {}",
                    items.len()
                );
            }
            collected.extend(items);
            match page.next_token() {
                Some(next) => token = Some(next),
                None => return collected,
            }
        }
        panic!("case {case:?}: the listing never reported its last page");
    }
}

/// Percent-encode a value bound to a URI path segment or query value, the way an
/// AWS SDK does: everything outside the RFC 3986 unreserved set is escaped, so a
/// name's reserved characters stay inside one path segment.
fn encode(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The ARN a live source stored as `name` inside `source_location` reports: the
/// kind's own resource type, then both identifiers that address it.
fn expected_live_source_arn(source_location: &str, name: &str) -> String {
    format!("arn:aws:mediatailor:{REGION}:{ACCOUNT}:liveSource/{source_location}/{name}")
}

/// `count` HTTP package configurations, so a row can differ from the others in
/// HOW MANY packages the source is fetched through rather than only in their
/// values. `Type`'s values are the model's own ("Supported values are HLS and
/// DASH", `smithy_query(query="shape",shape="HttpPackageConfiguration")`).
fn package_configurations(count: usize) -> Value {
    json!((0..count)
        .map(|index| json!({
            "Path": format!("/package-{index}/index.m3u8"),
            "SourceGroup": format!("group-{index}"),
            "Type": if index % 2 == 0 { "HLS" } else { "DASH" },
        }))
        .collect::<Vec<Value>>())
}

/// `count` tags, so a row can differ from the others in HOW MANY tags the
/// source carries rather than only in their values.
fn tag_set(count: usize) -> Value {
    let mut tags = Map::new();
    for index in 0..count {
        tags.insert(format!("key-{index}"), json!(format!("value-{index}")));
    }
    Value::Object(tags)
}

/// The names `count` live sources of a case are stored under, in the order the
/// case CREATES them — the reverse of the order they are stored in, so a listing
/// ordered by creation rather than by name cannot pass.
fn names_in_creation_order(count: usize) -> Vec<String> {
    (0..count)
        .rev()
        .map(|index| format!("live-{index:02}"))
        .collect()
}

/// Stores `count` live sources in `container`, each with its own tag, and
/// answers their names in the order the store holds them.
async fn seed_live_sources(emulator: &Emulator, container: &str, count: usize) -> Vec<String> {
    for name in names_in_creation_order(count) {
        let created = emulator
            .create_source(
                "liveSource",
                container,
                &name,
                &json!({
                    "HttpPackageConfigurations": package_configurations(1),
                    "tags": { "Name": name.clone() },
                }),
            )
            .await;
        assert_eq!(
            created.status, OK_STATUS,
            "expected {name} to be created, got {} {:?}",
            created.status, created.body
        );
    }
    let mut stored = names_in_creation_order(count);
    stored.sort();
    stored
}

/// The `LiveSourceName` of each reported item, in the order they were reported.
fn reported_names(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .map(|item| {
            item.pointer("/LiveSourceName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn every_stored_live_source_is_reported_once_in_name_order_at_every_page_size() {
    // A container holding none, one, a pair and several, read back at every page
    // size from one item to the documented default — the pages of any size
    // concatenate to the same set, in the same order.
    for count in [0_usize, 1, 2, MAX_SOURCES_IN_A_CASE] {
        for page_size in [
            None,
            Some(1),
            Some(2),
            Some(count.max(1)),
            Some(DEFAULT_PAGE_SIZE),
        ] {
            let case = format!("{count} live source(s) read in pages of {page_size:?}");
            let emulator = Emulator::new();
            let container = "listing-container";
            assert_eq!(
                emulator.create_source_location(container).await.status,
                OK_STATUS,
                "case {case:?}: expected the container of the sources to be created"
            );
            let expected = seed_live_sources(&emulator, container, count).await;

            let items = emulator
                .list_all_live_sources(container, page_size, &case)
                .await;
            let actual = reported_names(&items);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the listing to report {expected:?}, got {actual:?}"
            );

            // A listing REPORTS: reading it again reports exactly the same set,
            // so nothing the read did changed what the next caller sees.
            let again = reported_names(
                &emulator
                    .list_all_live_sources(container, page_size, &case)
                    .await,
            );
            assert_eq!(
                again, expected,
                "case {case:?}: expected a second listing to report {expected:?}, got {again:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_listed_live_source_carries_the_record_the_create_stored() {
    // What a source carries varies per row: how many packages it is fetched
    // through and how many tags it holds, including none.
    for (row, packages, tags) in [
        ("one package and no tags", 1_usize, 0_usize),
        ("one package and one tag", 1, 1),
        ("three packages and three tags", 3, 3),
    ] {
        let case = format!("a live source with {row}");
        let emulator = Emulator::new();
        let container = "projection-container";
        assert_eq!(
            emulator.create_source_location(container).await.status,
            OK_STATUS,
            "case {case:?}: expected the container of the source to be created"
        );

        let name = "projected-source";
        let packages = package_configurations(packages);
        let tags = tag_set(tags);
        let created = emulator
            .create_source(
                "liveSource",
                container,
                name,
                &json!({ "HttpPackageConfigurations": packages, "tags": tags }),
            )
            .await;
        assert_eq!(
            created.status, OK_STATUS,
            "case {case:?}: expected the create to be served, got {} {:?}",
            created.status, created.body
        );

        let items = emulator.list_all_live_sources(container, None, &case).await;
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: expected the container's one source to be listed, got {items:?}"
        );
        let item = &items[0];
        let listed = Reply {
            status: OK_STATUS,
            error_code: String::new(),
            body: item.clone(),
        };
        assert_eq!(
            (
                listed.string("/LiveSourceName"),
                listed.string("/SourceLocationName"),
                listed.string("/Arn"),
                listed.get("/HttpPackageConfigurations").clone(),
                listed.get("/tags").clone(),
            ),
            (
                name.to_string(),
                container.to_string(),
                expected_live_source_arn(container, name),
                packages.clone(),
                tags.clone(),
            ),
            "case {case:?}: expected the listed item to carry the stored record, got {item:?}"
        );
        // The two instants the service derived are reported as well, and they
        // are the ones the create answered with.
        assert_eq!(
            (
                listed.get("/CreationTime").clone(),
                listed.get("/LastModifiedTime").clone()
            ),
            (
                created.get("/CreationTime").clone(),
                created.get("/LastModifiedTime").clone()
            ),
            "case {case:?}: expected the listed item to report the create's instants, got {item:?}"
        );
    }
}

#[tokio::test]
async fn the_listing_reports_only_the_live_sources_of_the_container_the_route_names() {
    let emulator = Emulator::new();
    for container in ["container-a", "container-b"] {
        assert_eq!(
            emulator.create_source_location(container).await.status,
            OK_STATUS,
            "expected {container} to be created"
        );
    }

    // The same name in two containers is two sources, and each container reports
    // its own; a VOD source of the same container is another kind, listed
    // nowhere here.
    for (container, names) in [
        ("container-a", vec!["shared", "only-in-a"]),
        ("container-b", vec!["shared"]),
    ] {
        for name in names {
            assert_eq!(
                emulator
                    .create_source(
                        "liveSource",
                        container,
                        name,
                        &json!({ "HttpPackageConfigurations": package_configurations(1) }),
                    )
                    .await
                    .status,
                OK_STATUS,
                "expected {name} to be created in {container}"
            );
        }
    }
    assert_eq!(
        emulator
            .create_source(
                "vodSource",
                "container-a",
                "a-vod-source",
                &json!({ "HttpPackageConfigurations": package_configurations(1) }),
            )
            .await
            .status,
        OK_STATUS,
        "expected the VOD source to be created in container-a"
    );

    for (container, expected) in [
        (
            "container-a",
            vec!["only-in-a".to_string(), "shared".to_string()],
        ),
        ("container-b", vec!["shared".to_string()]),
    ] {
        let case = format!("the live sources of {container}");
        let actual = reported_names(&emulator.list_all_live_sources(container, None, &case).await);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // The ARNs are each container's own, so one container's item never reports
    // another's resource.
    let items = emulator
        .list_all_live_sources("container-b", None, "container-b's ARNs")
        .await;
    let arns: Vec<String> = items
        .iter()
        .map(|item| {
            item.pointer("/Arn")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        arns,
        vec![expected_live_source_arn("container-b", "shared")],
        "expected container-b's item to carry its own ARN, got {items:?}"
    );
}

#[tokio::test]
async fn a_pagination_token_the_service_did_not_issue_is_refused_by_the_live_source_listing() {
    // Every row is a token this service's codec cannot have issued: text that is
    // no hex at all, an odd number of hex digits, and bytes that are no UTF-8
    // name.
    for token in ["not-a-token", "abc", "zz", "ff"] {
        let case = format!("a listing resumed at {token:?}");
        let emulator = Emulator::new();
        let container = "token-container";
        assert_eq!(
            emulator.create_source_location(container).await.status,
            OK_STATUS,
            "case {case:?}: expected the container of the sources to be created"
        );
        seed_live_sources(&emulator, container, 2).await;

        let refused = emulator
            .list_live_sources(container, None, Some(token))
            .await;
        assert_eq!(
            (
                refused.status,
                refused.error_code.as_str(),
                refused.message()
            ),
            (
                BAD_REQUEST_STATUS,
                BAD_REQUEST_CODE,
                super::INVALID_PAGE_TOKEN_MESSAGE.to_string()
            ),
            "case {case:?}: expected the token to be refused, got {} {:?}",
            refused.status,
            refused.body
        );
    }
}

#[tokio::test]
async fn a_live_source_listing_through_a_container_the_account_does_not_hold_is_a_miss() {
    let emulator = Emulator::new();

    // A name no source location was ever created under, and a name whose source
    // location was created and then deleted: neither addresses a container whose
    // sources there are to report.
    let never_created = emulator
        .list_live_sources("no-such-container", None, None)
        .await;
    assert_eq!(
        (
            never_created.status,
            never_created.error_code.as_str(),
            never_created.message()
        ),
        (
            NOT_FOUND_STATUS,
            NOT_FOUND_CODE,
            super::SOURCE_LOCATION_NOT_FOUND_MESSAGE.to_string()
        ),
        "expected a listing of a container that was never created to be a miss, got {} {:?}",
        never_created.status,
        never_created.body
    );

    let container = "transient-container";
    assert_eq!(
        emulator.create_source_location(container).await.status,
        OK_STATUS,
        "expected the container of the sources to be created"
    );
    seed_live_sources(&emulator, container, 1).await;
    // The container still holds a source, so it is the source that has to go
    // first; once both are gone the listing has no container to report for.
    for name in names_in_creation_order(1) {
        assert_eq!(
            emulator.delete_live_source(container, &name).await.status / 100,
            2,
            "expected {name} to be deleted"
        );
    }
    assert_eq!(
        emulator.delete_source_location(container).await.status / 100,
        2,
        "expected the emptied container to be deleted"
    );

    let deleted = emulator.list_live_sources(container, None, None).await;
    assert_eq!(
        (
            deleted.status,
            deleted.error_code.as_str(),
            deleted.message()
        ),
        (
            NOT_FOUND_STATUS,
            NOT_FOUND_CODE,
            super::SOURCE_LOCATION_NOT_FOUND_MESSAGE.to_string()
        ),
        "expected a listing of a deleted container to be a miss, got {} {:?}",
        deleted.status,
        deleted.body
    );
}
