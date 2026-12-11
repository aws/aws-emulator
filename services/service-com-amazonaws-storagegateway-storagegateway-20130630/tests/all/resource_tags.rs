// SPDX-License-Identifier: CC0-1.0

//! What `ListTagsForResource` reports, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The rule under test: the tags of a resource are the ones the call that created it
//! stored on it, and `ListTagsForResource` reports exactly those for the resource its
//! `ResourceARN` names — whichever of this service's taggable resource kinds that ARN
//! spells — one `Limit`-sized page at a time, with a `Marker` exactly while tags remain,
//! so a walk of the pages reaches every tag of the resource once. An ARN naming no stored
//! resource of its kind is refused as a missing resource of that kind, and a value naming
//! no taggable resource of this service at all as a malformed parameter; neither is
//! answered with an empty tag list.
//!
//! The request harness (`emulator`, `call`, `Answer`, `assert_not_found` and the signing
//! constants) is the gateway suite's — see `gateway_nfs_share_lifecycle`.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_nfs_share_lifecycle::{
    assert_not_found, call, emulator, Answer, ACCOUNT_ID, INVALID_GATEWAY_REQUEST, REGION,
};

/// The `error.errorCode` a refusal carries when a member's value is one the service does
/// not accept, and the fixed half of its message. Spelled out here rather than imported,
/// so changing the implementation's wording fails this suite. `InvalidParameters` is a
/// member of this service's `ErrorCode` enum
/// (`smithy_query(query="shape",shape="ErrorCode")`).
const INVALID_PARAMETERS: &str = "InvalidParameters";
const INVALID_RESOURCE_PREFIX: &str = "Invalid resource ";

/// An IAM role ARN matching `CreateNFSFileShareInput$Role`'s pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/storage-gateway-share";

/// The S3 location an NFS file share is created against.
const LOCATION: &str = "arn:aws:s3:::amzn-s3-demo-bucket";

/// An ARN of this service, in the region and account every call below is signed for.
fn arn(resource: &str) -> String {
    format!("arn:aws:storagegateway:{REGION}:{ACCOUNT_ID}:{resource}")
}

/// One tag, as the wire carries it.
fn tag(key: &str, value: &str) -> Value {
    json!({ "Key": key, "Value": value })
}

/// The tags one `ListTagsForResource` request reports, with the answer it came in.
async fn list_tags(router: &MultiServiceRouter, request: Value) -> (Answer, Vec<Value>) {
    let answer = call(router, "ListTagsForResource", request.clone()).await;
    assert_eq!(
        answer.status, 200,
        "case {request:?}: expected HTTP 200 from ListTagsForResource, got {} with {:?}",
        answer.status, answer.body
    );
    let tags = answer.body["Tags"].as_array().cloned().unwrap_or_else(|| {
        panic!(
            "case {request:?}: ListTagsForResource must report a Tags array, got {:?}",
            answer.body
        )
    });
    (answer, tags)
}

/// Every tag `ListTagsForResource` reports for `resource_arn`, following `Marker` to the
/// end: key to value, and how many pages the walk took.
///
/// Each page is checked for what the rule says of a page: it echoes the resource it is
/// about, carries at most `Limit` tags, and reports no key twice.
async fn all_tags(
    router: &MultiServiceRouter,
    resource_arn: &str,
    limit: Option<i32>,
) -> (BTreeMap<String, String>, usize) {
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    let mut pages = 0;
    let mut marker: Option<String> = None;
    loop {
        let mut request = json!({ "ResourceARN": resource_arn });
        if let Some(limit) = limit {
            request["Limit"] = json!(limit);
        }
        if let Some(marker) = &marker {
            request["Marker"] = json!(marker);
        }
        let (answer, tags) = list_tags(router, request).await;
        pages += 1;
        assert_eq!(
            answer.string("ResourceARN"),
            resource_arn,
            "case Limit={limit:?}: every page must echo the resource it is about, got {:?}",
            answer.body
        );
        if let Some(limit) = limit {
            assert!(
                tags.len() <= limit as usize,
                "case Limit={limit}: a page carries at most {limit} tags, got {tags:?}"
            );
        }
        for entry in &tags {
            let key = entry["Key"].as_str().unwrap_or_default().to_string();
            let value = entry["Value"].as_str().unwrap_or_default().to_string();
            assert!(
                found.insert(key.clone(), value).is_none(),
                "case Limit={limit:?}: the walk must report the key {key:?} once, got it \
                 twice"
            );
        }
        match answer.body["Marker"].as_str() {
            Some(next) => marker = Some(next.to_string()),
            None => return (found, pages),
        }
        assert!(
            pages < 1_000,
            "case Limit={limit:?}: pagination did not terminate, walked {pages} pages"
        );
    }
}

/// The tags `tags` carries, as the map a reading must answer.
fn expected_tags(tags: &[Value]) -> BTreeMap<String, String> {
    tags.iter()
        .map(|entry| {
            (
                entry["Key"].as_str().unwrap_or_default().to_string(),
                entry["Value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Activate a gateway carrying `tags` and answer its ARN.
async fn activate_gateway(router: &MultiServiceRouter, name: &str, tags: &[Value]) -> String {
    let answer = call(
        router,
        "ActivateGateway",
        json!({
            "ActivationKey": format!("activation-key-{name}"),
            "GatewayName": name,
            "GatewayTimezone": "GMT",
            "GatewayRegion": REGION,
            "GatewayType": "FILE_S3",
            "Tags": tags,
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name}: expected HTTP 200 from ActivateGateway, got {} with {:?}",
        answer.status, answer.body
    );
    answer.string("GatewayARN")
}

/// Create an NFS file share on `gateway_arn` carrying `tags` and answer its ARN.
async fn create_share(
    router: &MultiServiceRouter,
    gateway_arn: &str,
    token: &str,
    tags: &[Value],
) -> String {
    let answer = call(
        router,
        "CreateNFSFileShare",
        json!({
            "ClientToken": token,
            "GatewayARN": gateway_arn,
            "Role": ROLE,
            "LocationARN": LOCATION,
            "Tags": tags,
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {token}: expected HTTP 200 from CreateNFSFileShare, got {} with {:?}",
        answer.status, answer.body
    );
    answer.string("FileShareARN")
}

/// Create a custom tape pool carrying `tags` and answer its ARN.
async fn create_pool(router: &MultiServiceRouter, name: &str, tags: &[Value]) -> String {
    let answer = call(
        router,
        "CreateTapePool",
        json!({ "PoolName": name, "StorageClass": "GLACIER", "Tags": tags }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name}: expected HTTP 200 from CreateTapePool, got {} with {:?}",
        answer.status, answer.body
    );
    answer.string("PoolARN")
}

/// The taggable resource kinds this service stores, so each row of the table below is
/// created through the operation that owns that kind.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Gateway,
    FileShare,
    TapePool,
}

/// One row: a resource of some kind, created carrying some set of tags.
struct Case {
    name: &'static str,
    kind: Kind,
    tags: Vec<Value>,
}

/// The rows the rule generalises over: every taggable resource kind this service stores,
/// and tag sets differing in COUNT (none, one, several), in VALUE (an empty value, which
/// `TagValue`'s `@length(min: 0)` admits, and the punctuation `TagKey`'s pattern
/// `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$` admits), and at the published LENGTH bounds of
/// `TagKey` (1..128) and `TagValue` (0..256). The member bounds and the pattern come from
/// `smithy_query(query="shape",shape="Tag")`.
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "a gateway carrying several tags",
            kind: Kind::Gateway,
            tags: vec![
                tag("team", "backup"),
                tag("cost-center", "4711"),
                tag("env", "prod"),
            ],
        },
        Case {
            name: "a gateway carrying no tag at all",
            kind: Kind::Gateway,
            tags: vec![],
        },
        Case {
            name: "a file share carrying one tag",
            kind: Kind::FileShare,
            tags: vec![tag("owner", "storage")],
        },
        Case {
            name: "a file share carrying a tag with an empty value",
            kind: Kind::FileShare,
            tags: vec![tag("retain", ""), tag("env", "staging")],
        },
        Case {
            name: "a custom tape pool carrying keys with the punctuation TagKey admits",
            kind: Kind::TapePool,
            tags: vec![
                tag("backup:window", "02:00"),
                tag("path/to/thing", "a b c"),
                tag("plus+minus-equals=at@", "_.:/=+-@"),
            ],
        },
        Case {
            name: "a custom tape pool carrying a tag at both published length maxima",
            kind: Kind::TapePool,
            tags: vec![
                tag(&"k".repeat(128), &"v".repeat(256)),
                // `TagKey`'s minimum length is one character.
                tag("x", ""),
            ],
        },
        Case {
            name: "a custom tape pool carrying no tag at all",
            kind: Kind::TapePool,
            tags: vec![],
        },
    ]
}

/// RULE: the tags reported for a resource are the ones the call that created it stored on
/// it, whatever kind of resource it is, and reading them changes nothing.
#[tokio::test]
async fn tags_reported_are_the_ones_stored_on_the_named_resource() {
    let router = emulator();
    let host = activate_gateway(&router, "tag-host-gw", &[tag("role", "host")]).await;

    for (index, case) in cases().into_iter().enumerate() {
        let Case { name, kind, tags } = case;
        let resource = match kind {
            Kind::Gateway => activate_gateway(&router, &format!("tagged-gw-{index}"), &tags).await,
            Kind::FileShare => {
                create_share(&router, &host, &format!("tag-token-{index}"), &tags).await
            }
            Kind::TapePool => create_pool(&router, &format!("tagged-pool-{index}"), &tags).await,
        };

        let expected = expected_tags(&tags);
        let (reported, _) = all_tags(&router, &resource, None).await;
        assert_eq!(
            reported, expected,
            "case {name}: expected the tags the create stored, got {reported:?}"
        );

        // A reporting operation changes nothing: the same request answers the same tags.
        let (again, _) = all_tags(&router, &resource, None).await;
        assert_eq!(
            again, expected,
            "case {name}: reading the tags must not change them, got {again:?}"
        );
    }

    // The resource every share was created on still reports its own tags, so no reading
    // of one resource's tags reported or disturbed another's.
    let (host_tags, _) = all_tags(&router, &host, None).await;
    assert_eq!(
        host_tags,
        expected_tags(&[tag("role", "host")]),
        "case the host gateway: each resource reports its own tags, got {host_tags:?}"
    );
}

/// RULE: `Limit` sizes a page, `Marker` walks the rest, and a walk reaches every tag of
/// the resource exactly once whatever the page size.
#[tokio::test]
async fn list_tags_for_resource_paginates_every_tag() {
    let router = emulator();
    let tags: Vec<Value> = (0..7)
        .map(|index| tag(&format!("paged-{index}"), &format!("value-{index}")))
        .collect();
    let pool = create_pool(&router, "paged-pool", &tags).await;
    let expected = expected_tags(&tags);

    // One tag per page, several pages, exactly as many as there are, more than there are,
    // and no limit at all.
    for limit in [Some(1), Some(2), Some(3), Some(7), Some(50), None] {
        let (reported, pages) = all_tags(&router, &pool, limit).await;
        assert_eq!(
            reported, expected,
            "case Limit={limit:?}: a walk must reach every tag, got {reported:?}"
        );
        let wanted_pages = match limit {
            Some(limit) if (limit as usize) < tags.len() => tags.len().div_ceil(limit as usize),
            _ => 1,
        };
        assert_eq!(
            pages, wanted_pages,
            "case Limit={limit:?}: expected {wanted_pages} pages of {} tags, got {pages}",
            tags.len()
        );
    }

    // A truncated answer carries a marker, and an answer that reported the last tag does
    // not.
    let (truncated, first_page) = list_tags(
        &router,
        json!({ "ResourceARN": &pool, "Limit": tags.len() - 1 }),
    )
    .await;
    assert_eq!(
        first_page.len(),
        tags.len() - 1,
        "case a truncated page: expected {} tags, got {first_page:?}",
        tags.len() - 1
    );
    assert!(
        truncated.body["Marker"].as_str().is_some(),
        "case a truncated page: a truncated answer must carry a Marker, got {:?}",
        truncated.body
    );
    let (whole, every_tag) = list_tags(&router, json!({ "ResourceARN": &pool })).await;
    assert_eq!(
        every_tag.len(),
        tags.len(),
        "case the whole set: expected every tag on one page, got {every_tag:?}"
    );
    assert!(
        whole.body["Marker"].as_str().is_none(),
        "case the whole set: an answer with no tag left must carry no Marker, got {:?}",
        whole.body
    );
}

/// RULE: an ARN naming no stored resource of its kind is refused as a missing resource of
/// THAT kind, and a value naming no taggable resource of this service as a malformed
/// parameter — never as a resource carrying no tags.
#[tokio::test]
async fn list_tags_for_resource_refuses_an_arn_that_names_no_stored_resource() {
    let router = emulator();
    // One resource of each kind stays stored, so the rows below are refused for naming no
    // resource rather than because the store is empty.
    let gateway = activate_gateway(&router, "kept-gw", &[tag("team", "backup")]).await;
    let share = create_share(&router, &gateway, "kept-token", &[tag("env", "prod")]).await;
    let pool = create_pool(&router, "kept-pool", &[tag("owner", "storage")]).await;

    // A pool created and deleted a moment ago: the record is gone, so its ARN names no
    // pool any more.
    let deleted = create_pool(&router, "deleted-pool", &[tag("team", "backup")]).await;
    let removed = call(&router, "DeleteTapePool", json!({ "PoolARN": &deleted })).await;
    assert_eq!(
        removed.status, 200,
        "the delete that sets up the deleted-pool row must succeed, got {} with {:?}",
        removed.status, removed.body
    );

    // (case, the ARN named, the kind's not-found code, that error class's fixed message)
    let missing: Vec<(&str, String, &str, &str)> = vec![
        (
            "a gateway ARN nothing activated",
            arn("gateway/sgw-DEADBEEF"),
            "GatewayNotFound",
            "The specified gateway was not found.",
        ),
        (
            "a file share ARN nothing created",
            arn("share/share-DEADBEEF"),
            "FileShareNotFound",
            "The specified file share was not found.",
        ),
        (
            "a custom tape pool ARN nothing created",
            arn("tapepool/pool-DEADBEEF"),
            "PoolNotFound",
            "The specified pool was not found.",
        ),
        (
            "a custom tape pool deleted a moment ago",
            deleted.clone(),
            "PoolNotFound",
            "The specified pool was not found.",
        ),
        (
            "a gateway ARN of another account",
            format!("arn:aws:storagegateway:{REGION}:111122223333:gateway/sgw-0000FFFF"),
            "GatewayNotFound",
            "The specified gateway was not found.",
        ),
    ];

    for (case, resource_arn, code, message) in &missing {
        let answer = call(
            &router,
            "ListTagsForResource",
            json!({ "ResourceARN": resource_arn }),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400 from ListTagsForResource, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            INVALID_GATEWAY_REQUEST,
            "case {case}: expected the modelled client error, got {:?}",
            answer.body
        );
        assert_not_found(&answer, case, code, message, resource_arn);
        assert!(
            answer.body["Tags"].as_array().is_none(),
            "case {case}: a refusal reports no tags, got {:?}",
            answer.body
        );
    }

    // A value that names no taggable resource of this service at all: another service's
    // ARN, a resource portion carrying no type, and a value that is no ARN. Every one is
    // inside `ResourceARN`'s modelled 50..500, so each is refused by the handler's own
    // rule rather than at the boundary.
    let malformed: Vec<(&str, String)> = vec![
        ("another service's ARN", ROLE.to_string()),
        (
            "a resource portion carrying no type",
            arn("sgw-DEADBEEFDEADBEEF"),
        ),
        (
            "a value that is no ARN at all",
            "gateway/sgw-DEADBEEF-is-not-an-amazon-resource-name".to_string(),
        ),
    ];

    for (case, resource_arn) in &malformed {
        let answer = call(
            &router,
            "ListTagsForResource",
            json!({ "ResourceARN": resource_arn }),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400 from ListTagsForResource, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.storage_gateway_error_code(),
            INVALID_PARAMETERS,
            "case {case}: expected error.errorCode {INVALID_PARAMETERS:?}, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            format!("{INVALID_RESOURCE_PREFIX}{resource_arn}"),
            "case {case}: expected the supplied value quoted back, got {:?}",
            answer.message()
        );
    }

    // Every refusal left the store alone: each kept resource still reports its own tags.
    for (case, resource, expected) in [
        ("the kept gateway", &gateway, tag("team", "backup")),
        ("the kept file share", &share, tag("env", "prod")),
        ("the kept tape pool", &pool, tag("owner", "storage")),
    ] {
        let (reported, _) = all_tags(&router, resource, None).await;
        assert_eq!(
            reported,
            expected_tags(&[expected]),
            "case {case}: a refused reading must leave the stored tags alone, got \
             {reported:?}"
        );
    }
}
