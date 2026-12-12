// SPDX-License-Identifier: CC0-1.0

//! What a list page's ELEMENTS carry: the members this service always materialises are
//! on every element of every page, not only on the first.
//!
//! The rule under test: a member the service always populates is serialized even when
//! its value is a default or an empty container, on every response and on every element
//! of a list page —
//!
//! * a record's `tags` is its tag container, reported as the empty map when the record
//!   holds no tags (`smithy_query(query="shape",shape="com.amazonaws.mgn#TagsMap")`:
//!   a map of `@length` 0..50, so no entries is a legal container rather than none);
//! * an aggregated status reports its `healthStatus`
//!   (`…shape="com.amazonaws.mgn#ApplicationAggregatedStatus"` /
//!   `…#WaveAggregatedStatus`, whose `healthStatus` targets `ApplicationHealthStatus` /
//!   `WaveHealthStatus` → `HEALTHY`, `LAGGING`, `ERROR`);
//! * a connector reports its `ssmCommandConfig`
//!   (`…shape="com.amazonaws.mgn#ConnectorSsmCommandConfig"`: `s3OutputEnabled` and
//!   `cloudWatchOutputEnabled` are both `@required`, the two destinations optional), so
//!   a connector created without one is reported with both flags `false`.
//!
//! Every row drives the operations over HTTP through the router's `dispatch`, so it
//! exercises the restJson1 deserialize → handle → serialize path a client drives. The
//! harness (`Mgn`, the region and account constants) is the one `application_lifecycle.rs`
//! defines.

use serde_json::{json, Map, Value};

use crate::application_lifecycle::{Mgn, EMULATOR_ACCOUNT};

/// The health of a resource none of whose source servers reports a replication problem.
/// Source: `smithy_query(query="shape",shape="com.amazonaws.mgn#ApplicationHealthStatus")`
/// and `…#WaveHealthStatus` → `HEALTHY`, `LAGGING`, `ERROR`.
const HEALTHY: &str = "HEALTHY";

/// The `ssmCommandConfig` of a connector whose create named none: both `@required`
/// booleans off, neither optional destination named.
fn defaulted_ssm_command_config() -> Value {
    json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": false})
}

/// The tag container a create request asks for: the map it named, or the empty one.
fn requested_tags(request: &Value) -> Value {
    request.get("tags").cloned().unwrap_or_else(|| json!({}))
}

/// The items of a 200 list answer, asserting the status.
async fn page(mgn: &Mgn, case: &str, operation: &str, request: &Value) -> Vec<Value> {
    let (status, body) = mgn.call(operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} expected 200, got {status} with {body:?}"
    );
    body["items"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: {operation} answered no items: {body:?}"))
}

/// Every page of `operation`, following the `nextToken` it issues, at page size
/// `max_results`. Answers the items in the order the pages reported them.
async fn every_page(
    mgn: &Mgn,
    case: &str,
    operation: &str,
    filters: &Value,
    max_results: usize,
) -> Vec<Value> {
    let mut seen = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = json!({"maxResults": max_results});
        if let Some(filters) = filters.as_object().filter(|filters| !filters.is_empty()) {
            request["filters"] = Value::Object(filters.clone());
        }
        if let Some(token) = token.as_deref() {
            request["nextToken"] = json!(token);
        }
        let (status, body) = mgn.call(operation, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} expected 200, got {status} with {body:?}"
        );
        let items = body["items"].as_array().cloned().unwrap_or_default();
        assert!(
            items.len() <= max_results,
            "case {case:?}: a page of {max_results} carries at most that many items, got {}",
            items.len()
        );
        seen.extend(items);
        token = body["nextToken"].as_str().map(ToString::to_string);
        if token.is_none() {
            return seen;
        }
    }
}

/// The class a page of applications spans: how many applications it carries (one, two,
/// several), and tag sets differing in count and in text (none at all, an explicit empty
/// map, one pair, several pairs). The recorded two-application page is one row.
fn application_rows() -> Vec<(&'static str, Vec<Value>)> {
    vec![
        (
            "one application, no tags",
            vec![json!({"name": "solo-app"})],
        ),
        (
            "two applications, neither tagged — the recorded page's shape",
            vec![
                json!({"name": "billing-app"}),
                json!({"name": "payments-app"}),
            ],
        ),
        (
            "two applications, the first tagged and the second not",
            vec![
                json!({"name": "tagged-app", "tags": {"env": "dev"}}),
                json!({"name": "untagged-app"}),
            ],
        ),
        (
            "four applications: no tags, an explicit empty map, one pair, several pairs",
            vec![
                json!({"name": "first-app", "description": "no tags"}),
                json!({"name": "second-app", "tags": {}}),
                json!({"name": "third-app", "tags": {"env": "prod"}}),
                json!({
                    "name": "fourth-app",
                    "tags": {"env": "prod", "team": "migration", "cost-center": "4711"},
                }),
            ],
        ),
    ]
}

/// Every element of a `ListApplications` page carries `applicationAggregatedStatus`
/// with its `healthStatus`, and the `tags` container — the empty map for an application
/// created with no tags — whatever the page's size, the filter that selected it and the
/// position of the element on it.
#[tokio::test]
async fn every_listed_application_carries_health_status_and_the_tag_container() {
    for (case, requests) in application_rows() {
        let mgn = Mgn::new();
        mgn.initialize().await;

        // Create the row's applications and remember the tags each was created with,
        // keyed by the ARN the answer reported — the ARN a client addresses the element
        // of the page by.
        let mut owed_tags: Map<String, Value> = Map::new();
        for request in &requests {
            let (status, created) = mgn.call("CreateApplication", request).await;
            assert_eq!(
                status, 201,
                "case {case:?}: CreateApplication expected 201, got {status} with {created:?}"
            );
            let arn = created["arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no arn in {created:?}"))
                .to_string();
            assert_eq!(
                created["tags"],
                requested_tags(request),
                "case {case:?}: the create must report the tag container, got {:?}",
                created["tags"]
            );
            owed_tags.insert(arn, requested_tags(request));
        }

        // Every way of reaching the page: the whole inventory, the archival filter the
        // console-style enumeration uses, and one page per size from one item up to more
        // than the inventory holds.
        let mut pages: Vec<(String, Vec<Value>)> = vec![
            (
                "unfiltered".to_string(),
                page(&mgn, case, "ListApplications", &json!({})).await,
            ),
            (
                "isArchived=false".to_string(),
                page(
                    &mgn,
                    case,
                    "ListApplications",
                    &json!({"filters": {"isArchived": false}}),
                )
                .await,
            ),
        ];
        for size in [1usize, 2, requests.len(), requests.len() + 1] {
            pages.push((
                format!("pages of {size}"),
                every_page(
                    &mgn,
                    case,
                    "ListApplications",
                    &json!({"isArchived": false}),
                    size,
                )
                .await,
            ));
        }

        for (how, items) in pages {
            assert_eq!(
                items.len(),
                requests.len(),
                "case {case:?} ({how}): the page must carry every created application, got \
                 {items:?}"
            );
            for (index, item) in items.iter().enumerate() {
                let arn = item["arn"].as_str().unwrap_or("<absent>");
                assert_eq!(
                    item["applicationAggregatedStatus"]["healthStatus"].as_str(),
                    Some(HEALTHY),
                    "case {case:?} ({how}): item {index} ({arn}) must report its aggregated \
                     health, got {item:?}"
                );
                assert_eq!(
                    item.get("tags"),
                    owed_tags.get(arn),
                    "case {case:?} ({how}): item {index} ({arn}) must report its tag \
                     container, got {:?}",
                    item.get("tags")
                );
            }
        }
    }
}

/// The class a page of connectors spans: how many connectors it carries, both modelled
/// `ssmInstanceID` forms, and command configurations from none at all through both
/// destinations named. The recorded two-connector page (neither carrying a command
/// config) is one row.
fn connector_rows() -> Vec<(&'static str, Vec<Value>)> {
    vec![
        (
            "one connector, no command config",
            vec![json!({"name": "solo", "ssmInstanceID": "mi-00000000000000000"})],
        ),
        (
            "two connectors, neither with a command config — the recorded page's shape",
            vec![
                json!({"name": "first", "ssmInstanceID": "mi-00000000000000001"}),
                json!({"name": "second", "ssmInstanceID": "i-0123456789abcdefg"}),
            ],
        ),
        (
            "three connectors: none, both flags off explicitly, both destinations named",
            vec![
                json!({"name": "implicit", "ssmInstanceID": "mi-00000000000000002"}),
                json!({
                    "name": "explicit_off",
                    "ssmInstanceID": "mi-00000000000000003",
                    "ssmCommandConfig": {
                        "s3OutputEnabled": false,
                        "cloudWatchOutputEnabled": false,
                    },
                }),
                json!({
                    "name": "both-on",
                    "ssmInstanceID": "i-A1b2C3d4E5f6G7h8I",
                    "ssmCommandConfig": {
                        "s3OutputEnabled": true,
                        "outputS3BucketName": "migration-logs",
                        "cloudWatchOutputEnabled": true,
                        "cloudWatchLogGroupName": "/mgn/connector",
                    },
                    "tags": {"env": "prod"},
                }),
            ],
        ),
    ]
}

/// Every element of a `ListConnectors` page carries `ssmCommandConfig` — the
/// configuration the create named, and the defaulted one with both `@required` booleans
/// `false` when it named none — plus the `tags` container.
#[tokio::test]
async fn every_listed_connector_carries_its_ssm_command_config() {
    for (case, requests) in connector_rows() {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let mut owed: Map<String, Value> = Map::new();
        for request in &requests {
            let (status, created) = mgn.call("CreateConnector", request).await;
            assert_eq!(
                status, 201,
                "case {case:?}: CreateConnector expected 201, got {status} with {created:?}"
            );
            let arn = created["arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no arn in {created:?}"))
                .to_string();
            let config = request
                .get("ssmCommandConfig")
                .cloned()
                .unwrap_or_else(defaulted_ssm_command_config);
            assert_eq!(
                created["ssmCommandConfig"], config,
                "case {case:?}: the create must report the effective command config, got {:?}",
                created["ssmCommandConfig"]
            );
            owed.insert(
                arn,
                json!({"ssmCommandConfig": config, "tags": requested_tags(request)}),
            );
        }

        let mut pages: Vec<(String, Vec<Value>)> = vec![(
            "unfiltered".to_string(),
            page(&mgn, case, "ListConnectors", &json!({})).await,
        )];
        for size in [1usize, 2, requests.len(), requests.len() + 1] {
            pages.push((
                format!("pages of {size}"),
                every_page(&mgn, case, "ListConnectors", &json!({}), size).await,
            ));
        }

        for (how, items) in pages {
            assert_eq!(
                items.len(),
                requests.len(),
                "case {case:?} ({how}): the page must carry every created connector, got \
                 {items:?}"
            );
            for (index, item) in items.iter().enumerate() {
                let arn = item["arn"].as_str().unwrap_or("<absent>");
                let owed = owed
                    .get(arn)
                    .unwrap_or_else(|| panic!("case {case:?}: unknown connector {arn:?}"));
                assert_eq!(
                    item["ssmCommandConfig"], owed["ssmCommandConfig"],
                    "case {case:?} ({how}): item {index} ({arn}) must report its command \
                     config, got {:?}",
                    item["ssmCommandConfig"]
                );
                assert_eq!(
                    item["tags"], owed["tags"],
                    "case {case:?} ({how}): item {index} ({arn}) must report its tag \
                     container, got {:?}",
                    item["tags"]
                );
            }
        }
    }
}

/// Every element of a `ListWaves` page carries `waveAggregatedStatus.healthStatus` and
/// the `tags` container, under the same rule the application page follows — the two
/// aggregated statuses declare the same health values.
#[tokio::test]
async fn every_listed_wave_carries_health_status_and_the_tag_container() {
    let requests = vec![
        json!({"name": "first-wave"}),
        json!({"name": "second-wave", "tags": {}}),
        json!({"name": "third-wave", "tags": {"env": "dev", "team": "migration"}}),
    ];

    let mgn = Mgn::new();
    mgn.initialize().await;

    let mut owed_tags: Map<String, Value> = Map::new();
    for request in &requests {
        let (status, created) = mgn.call("CreateWave", request).await;
        assert_eq!(
            status, 201,
            "CreateWave expected 201, got {status} with {created:?}"
        );
        let arn = created["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("no arn in {created:?}"))
            .to_string();
        assert!(
            arn.starts_with("arn:aws:mgn:") && arn.contains(EMULATOR_ACCOUNT),
            "the wave ARN must name this emulator's account, got {arn:?}"
        );
        owed_tags.insert(arn, requested_tags(request));
    }

    let case = "three waves: no tags, an explicit empty map, several pairs";
    let mut pages: Vec<(String, Vec<Value>)> = vec![(
        "unfiltered".to_string(),
        page(&mgn, case, "ListWaves", &json!({})).await,
    )];
    for size in [1usize, 2, 3, 4] {
        pages.push((
            format!("pages of {size}"),
            every_page(&mgn, case, "ListWaves", &json!({}), size).await,
        ));
    }

    for (how, items) in pages {
        assert_eq!(
            items.len(),
            requests.len(),
            "case {case:?} ({how}): the page must carry every created wave, got {items:?}"
        );
        for (index, item) in items.iter().enumerate() {
            let arn = item["arn"].as_str().unwrap_or("<absent>");
            assert_eq!(
                item["waveAggregatedStatus"]["healthStatus"].as_str(),
                Some(HEALTHY),
                "case {case:?} ({how}): item {index} ({arn}) must report its aggregated \
                 health, got {item:?}"
            );
            assert_eq!(
                item.get("tags"),
                owed_tags.get(arn),
                "case {case:?} ({how}): item {index} ({arn}) must report its tag container, \
                 got {:?}",
                item.get("tags")
            );
        }
    }
}
