// SPDX-License-Identifier: CC0-1.0

//! The media type an asset file's served `metadata` reports when the read names a
//! REVISION of the asset, rather than the revision the asset is at.
//!
//! THE RULE: the `mimeType` member this service maintains for a file describes that
//! individual file — the media type the name it is stored under names, and, for a name
//! that names none, the generic type of the form the content is held in — so a read of an
//! earlier revision reports the media type of the file THAT revision holds, and a file
//! whose name names a media type keeps it across a write that changes the form its
//! content is carried in.
//!
//! Every case drives `CreateAsset`, `CreateAssetFile`, `UpdateAssetFile` and the
//! version-selected `GetAssetFile` / `ListAssetFiles` reads through the same router the
//! emulator serves, so the routes, status codes, protocol envelope and state are all
//! exercised.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_devopsagent_devopsagent::state::{
    MEDIA_TYPE_MARKDOWN, MEDIA_TYPE_OCTET_STREAM,
};

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which
/// is how the router resolves which service claims a request. Signature
/// verification is switched off for these tests, so the signature is a placeholder.
const AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// One emulator: a single shared engine behind the production router.
fn new_router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(Arc::new(
            engine::InMemoryEngine::new(),
        )),
    );
    router
}

/// Send one request and return its status and parsed body (`Value::Null` for an
/// empty body).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|b| Bytes::from(serde_json::to_vec(b).expect("serialize request body")))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "aidevops.us-west-2.amazonaws.com")
        .header("authorization", AUTHORIZATION);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("build request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// Create an agent space and return its id.
async fn create_space(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(router, "POST", "/v1/agentspaces", Some(json!({"name": name}))).await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected 201 from CreateAgentSpace, got {status}: {body}"
    );
    body["agentSpace"]["agentSpaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no agentSpaceId in {body}"))
        .to_string()
}

fn asset_file_uri(space: &str, asset: &str, path: &str) -> String {
    format!("/asset/agent-space/{space}/assets/{asset}/files/{path}")
}

/// The media type `GetAssetFile` reports for one file, read at `query` (an empty string
/// for the revision the asset is at, `?assetVersion=N` for an earlier one).
async fn read_media_type(
    router: &MultiServiceRouter,
    space: &str,
    asset: &str,
    case: &str,
    path: &str,
    query: &str,
) -> Value {
    let uri = format!("{}{query}", asset_file_uri(space, asset, path));
    let (status, read) = call(router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
    );
    read["file"]["metadata"]["mimeType"].clone()
}

/// The media type `ListAssetFiles` reports for one file, read at `query`.
async fn listed_media_type(
    router: &MultiServiceRouter,
    space: &str,
    asset: &str,
    case: &str,
    path: &str,
    query: &str,
) -> Value {
    let uri = format!("/asset/agent-space/{space}/assets/{asset}/files{query}");
    let (status, listed) = call(router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListAssetFiles, got {status}: {listed}"
    );
    listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items in {listed}"))
        .iter()
        .find(|item| item["path"] == json!(path))
        .map(|item| item["metadata"]["mimeType"].clone())
        .unwrap_or_else(|| panic!("case {case:?}: no summary for {path:?} in {listed}"))
}

/// One row: a file whose content is rewritten in the other form, the media type the
/// revision that created it reports, and the one the revision after the rewrite reports.
struct RevisionRow {
    case: &'static str,
    /// The path the file is stored at.
    path: &'static str,
    /// The content the create wrote.
    created_content: Value,
    /// The media type the revision holding that content reports.
    created_media_type: &'static str,
    /// The content the update wrote, in the other form.
    updated_content: Value,
    /// The media type the revision holding THAT content reports.
    updated_media_type: &'static str,
}

/// The rows this suite pins. They differ along what the rule generalises over: whether
/// the file's own name names a media type, which form the content was created in, and
/// which form the rewrite left it in.
///
/// The media types named here are the ones the IANA media-type registry publishes for
/// those suffixes (`.json`, `.png`); the rows with no suffix name none, so they report
/// the generic type of the stored form.
fn rows() -> Vec<RevisionRow> {
    vec![
        RevisionRow {
            case: "a named file rewritten from text into bytes",
            path: "revisions/config.json",
            created_content: json!({"text": "{\"stage\": \"draft\"}"}),
            created_media_type: "application/json",
            updated_content: json!({"bytes": "AAECAw=="}),
            // The file is still the file its name names, so the form the rewrite left
            // moves nothing.
            updated_media_type: "application/json",
        },
        RevisionRow {
            case: "a named file rewritten from bytes into text",
            path: "revisions/pixels.png",
            created_content: json!({"bytes": "AAECAw=="}),
            created_media_type: "image/png",
            updated_content: json!({"text": "# not an image"}),
            updated_media_type: "image/png",
        },
        RevisionRow {
            case: "an unnamed file rewritten from text into bytes",
            path: "revisions/README",
            created_content: json!({"text": "read me"}),
            created_media_type: MEDIA_TYPE_MARKDOWN,
            updated_content: json!({"bytes": "BAUGBw=="}),
            // Nothing about this file's name types it, so the revision reports the form
            // its own content is held in.
            updated_media_type: MEDIA_TYPE_OCTET_STREAM,
        },
        RevisionRow {
            case: "an unnamed file rewritten from bytes into text",
            path: "revisions/payload",
            created_content: json!({"bytes": "BAUGBw=="}),
            created_media_type: MEDIA_TYPE_OCTET_STREAM,
            updated_content: json!({"text": "now text"}),
            updated_media_type: MEDIA_TYPE_MARKDOWN,
        },
    ]
}

/// RULE: a read that names an earlier revision of the asset reports the media type of the
/// file THAT revision holds, and the read of the revision the asset is at reports the
/// media type of the file it holds now — the same value from `GetAssetFile` and from the
/// listing either way.
#[tokio::test]
async fn a_revisions_read_reports_the_media_type_of_the_file_that_revision_holds() {
    let router = new_router();
    let space = create_space(&router, "media-types-across-revisions").await;

    for row in rows() {
        let case = row.case;
        // One asset per row, so the revision a write leaves the asset at is this row's.
        let (status, created_asset) = call(
            &router,
            "POST",
            &format!("/asset/agent-space/{space}/assets"),
            Some(json!({
                "assetType": "skill",
                "metadata": {"name": case},
                "content": {"file": {"path": "docs/guide.md", "body": {"text": "# guide"}}},
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAsset, got {status}: {created_asset}"
        );
        let asset = created_asset["asset"]["assetId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no assetId in {created_asset}"))
            .to_string();

        let uri = asset_file_uri(&space, &asset, row.path);
        let (status, created) = call(
            &router,
            "POST",
            &uri,
            Some(json!({"content": row.created_content.clone()})),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
        );
        assert_eq!(
            created["file"]["metadata"]["mimeType"],
            json!(row.created_media_type),
            "case {case:?}: CreateAssetFile reported {:?}, expected {:?}",
            created["file"]["metadata"]["mimeType"],
            row.created_media_type
        );
        let created_version = created["file"]["version"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case:?}: no version in {created}"));

        // The rewrite moves the asset to its next revision, leaving the content it held
        // readable at the revision the create wrote it in.
        let (status, updated) = call(
            &router,
            "PATCH",
            &uri,
            Some(json!({"content": row.updated_content.clone()})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateAssetFile, got {status}: {updated}"
        );
        assert_eq!(
            updated["file"]["metadata"]["mimeType"],
            json!(row.updated_media_type),
            "case {case:?}: UpdateAssetFile reported {:?}, expected {:?}",
            updated["file"]["metadata"]["mimeType"],
            row.updated_media_type
        );

        // The revision the asset is at: the file as the rewrite left it, read both with
        // no version named and with the revision the rewrite moved the asset to.
        let at = format!("?assetVersion={}", created_version + 1);
        for query in ["", at.as_str()] {
            let read = read_media_type(&router, &space, &asset, case, row.path, query).await;
            assert_eq!(
                read,
                json!(row.updated_media_type),
                "case {case:?}: GetAssetFile{query} reported {read:?}, expected {:?}",
                row.updated_media_type
            );
            let listed = listed_media_type(&router, &space, &asset, case, row.path, query).await;
            assert_eq!(
                listed,
                json!(row.updated_media_type),
                "case {case:?}: ListAssetFiles{query} reported {listed:?}, expected {:?}",
                row.updated_media_type
            );
        }

        // The revision the create wrote the file in: the content THAT revision holds, and
        // so the media type of the file as it was then.
        let query = format!("?assetVersion={created_version}");
        let read = read_media_type(&router, &space, &asset, case, row.path, &query).await;
        assert_eq!(
            read,
            json!(row.created_media_type),
            "case {case:?}: GetAssetFile{query} reported {read:?}, expected {:?}",
            row.created_media_type
        );
        let listed = listed_media_type(&router, &space, &asset, case, row.path, &query).await;
        assert_eq!(
            listed,
            json!(row.created_media_type),
            "case {case:?}: ListAssetFiles{query} reported {listed:?}, expected {:?}",
            row.created_media_type
        );
    }
}
