// SPDX-License-Identifier: CC0-1.0

//! What the FORM an asset file's content is stored in does to the media type its served
//! `metadata` reports: it completes the document for a file whose own name names no media
//! type, and nothing more.
//!
//! THE RULE: `AssetFile$metadata` is an open `Document`, and the one member this service
//! maintains in it — `mimeType` — is the media type of the individual file: the one the
//! name it is stored under names. A name that names none — no suffix at all, a suffix
//! nothing publishes a media type for, or a name that is all suffix — says nothing about
//! the file, so what completes the document then is the generic type of the form the
//! content is held in: text is the markdown this plane's assets are authored in, opaque
//! bytes are a binary stream. So the stored form moves the reported value only for such a
//! file, never for one whose name names a type, and a media type the caller wrote into the
//! file's own metadata document is reported instead of either.
//!
//! Every row drives `CreateAssetFile`, `GetAssetFile`, `ListAssetFiles` and
//! `UpdateAssetFile` through the same router the emulator serves, so the routes, status
//! codes, protocol envelope and state are all exercised. The rows differ along what the
//! rule generalises over: the body variant the content arrived in, what the content would
//! parse as (a JSON object, a JSON array, a bare scalar, prose, nothing at all), its size,
//! and the shape of the path it is stored at (flat, nested, a suffix naming a media type, a
//! suffix naming none, a name that is all suffix, no suffix at all).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_devopsagent_devopsagent::state::{
    MEDIA_TYPE_MARKDOWN, MEDIA_TYPE_OCTET_STREAM,
};

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which is how
/// the router resolves which service claims a request. Signature verification is switched
/// off for these tests, so the signature is a placeholder.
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

/// Send one request and return its status and parsed body (`Value::Null` for an empty
/// body).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|value| Bytes::from(serde_json::to_vec(value).expect("serialize request body")))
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
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "response body is not JSON ({error}): {}",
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

/// Create an asset that holds a SET of files, so every row's file can be added to it, and
/// return its id.
async fn create_multi_file_asset(router: &MultiServiceRouter, space: &str, name: &str) -> String {
    let (status, created) = call(
        router,
        "POST",
        &format!("/asset/agent-space/{space}/assets"),
        Some(json!({
            "assetType": "skill",
            "metadata": {"name": name},
            "content": {"file": {"path": "docs/guide.md", "body": {"text": "# guide"}}},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected 201 from CreateAsset, got {status}: {created}"
    );
    created["asset"]["assetId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no assetId in {created}"))
        .to_string()
}

fn asset_file_uri(space: &str, asset: &str, path: &str) -> String {
    format!("/asset/agent-space/{space}/assets/{asset}/files/{path}")
}

/// The `metadata` document `ListAssetFiles` reports for the file stored at `path`.
async fn listed_metadata(
    router: &MultiServiceRouter,
    space: &str,
    asset: &str,
    case: &str,
    path: &str,
) -> Value {
    let (status, listed) = call(
        router,
        "GET",
        &format!("/asset/agent-space/{space}/assets/{asset}/files"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListAssetFiles, got {status}: {listed}"
    );
    listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items in {listed}"))
        .iter()
        .find(|item| item["path"] == json!(path))
        .map(|item| item["metadata"].clone())
        .unwrap_or_else(|| panic!("case {case:?}: no summary for {path:?} in {listed}"))
}

/// The document `described` with `mimeType` set to `media_type` where it names none: the
/// expectation the rule states, written out independently of the service's own helper.
fn completed_with(described: Option<&Value>, media_type: &str) -> Value {
    let mut members: Map<String, Value> = match described {
        Some(Value::Object(members)) => members.clone(),
        _ => Map::new(),
    };
    members
        .entry("mimeType".to_string())
        .or_insert_with(|| json!(media_type));
    Value::Object(members)
}

/// One row: the file a case stores, and the media type it is reported as.
struct FormRow {
    case: &'static str,
    /// The path the file is stored at.
    path: &'static str,
    /// The `AssetFileBody` the content travels in.
    content: Value,
    /// The `metadata` document the caller described the file with, if any.
    described: Option<Value>,
    /// The media type the stored file is reported as.
    media_type: &'static str,
}

/// A media type a CALLER may declare for a file of their own (IANA `application/json`),
/// which this service maintains for no file stored under the name this row uses.
const DECLARED_JSON: &str = "application/json";

/// The rows this suite pins. The media types the named rows expect are the ones the IANA
/// media-type registry publishes for those suffixes (`.css`, `.png`, `.json`, `.md`,
/// `.gif`); the rest of the rows carry names that name none, so they expect the generic
/// type of the form their content is held in.
fn rows() -> Vec<FormRow> {
    vec![
        FormRow {
            case: "prose text at a path that names markdown",
            path: "docs/notes.md",
            content: json!({"text": "# notes\n\nread me"}),
            described: None,
            media_type: MEDIA_TYPE_MARKDOWN,
        },
        FormRow {
            case: "a JSON object held as text at a path that names JSON",
            path: "config/data.json",
            content: json!({"text": "{\"stage\": \"published\", \"replicas\": 2}"}),
            described: None,
            media_type: "application/json",
        },
        FormRow {
            case: "a JSON array held as text at a path that names a stylesheet",
            path: "rows.css",
            content: json!({"text": "[1, 2, 3]"}),
            described: None,
            media_type: "text/css",
        },
        FormRow {
            case: "a bare scalar held as text at a path whose suffix names nothing",
            path: "count.not-a-media-type",
            content: json!({"text": "42"}),
            described: None,
            media_type: MEDIA_TYPE_MARKDOWN,
        },
        FormRow {
            case: "empty text at a path with no suffix at all",
            path: "deeply/nested/README",
            content: json!({"text": ""}),
            described: None,
            media_type: MEDIA_TYPE_MARKDOWN,
        },
        FormRow {
            case: "text at a name that is all suffix",
            path: "docs/.gitignore",
            content: json!({"text": "target"}),
            described: None,
            media_type: MEDIA_TYPE_MARKDOWN,
        },
        FormRow {
            case: "opaque bytes at a path that names an image",
            path: "pixels.png",
            content: json!({"bytes": "AAECAw=="}),
            described: None,
            media_type: "image/png",
        },
        FormRow {
            case: "bytes at a path whose suffix names nothing",
            path: "packed/manifest.not-a-media-type",
            content: json!({"bytes": "eyJwYWNrZWQiOiB0cnVlfQ=="}),
            described: None,
            media_type: MEDIA_TYPE_OCTET_STREAM,
        },
        FormRow {
            case: "bytes at a path with no suffix at all",
            path: "packed/payload",
            content: json!({"bytes": "IyBub3QgdGV4dCBoZXJl"}),
            described: None,
            media_type: MEDIA_TYPE_OCTET_STREAM,
        },
        FormRow {
            case: "text whose caller declared a media type of its own",
            path: "declared/notes.md",
            content: json!({"text": "# declared"}),
            described: Some(json!({"mimeType": DECLARED_JSON, "reviewed": true})),
            media_type: DECLARED_JSON,
        },
        FormRow {
            case: "bytes whose caller described other members only",
            path: "described/payload.gif",
            content: json!({"bytes": "BAUGBw=="}),
            described: Some(json!({"owner": "team"})),
            media_type: "image/gif",
        },
    ]
}

/// RULE: the `mimeType` this service maintains for a stored asset file is the media type
/// the file's own name names, and the generic type of the FORM its content is held in — a
/// text body is markdown, an opaque byte body is a binary stream — only where that name
/// names no media type at all; a media type the caller wrote into the file's own metadata
/// document is reported instead, and every operation that serves the document reports the
/// same value.
#[tokio::test]
async fn the_stored_form_completes_the_document_of_a_file_whose_name_names_no_media_type() {
    let router = new_router();
    let space = create_space(&router, "media-type-by-stored-form").await;
    let asset = create_multi_file_asset(&router, &space, "media type by stored form").await;

    for row in rows() {
        let case = row.case;
        let uri = asset_file_uri(&space, &asset, row.path);
        let expected = completed_with(row.described.as_ref(), row.media_type);

        let mut request = json!({"content": row.content.clone()});
        if let Some(described) = &row.described {
            request["metadata"] = described.clone();
        }
        let (status, created) = call(&router, "POST", &uri, Some(request)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
        );
        assert_eq!(
            created["file"]["metadata"], expected,
            "case {case:?}: CreateAssetFile served {:?}, expected {expected:?}",
            created["file"]["metadata"]
        );

        // READ BACK: the stored file reports the document the create served.
        let (status, read) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
        );
        assert_eq!(
            read["file"]["metadata"], expected,
            "case {case:?}: GetAssetFile served {:?}, expected {expected:?}",
            read["file"]["metadata"]
        );

        // The listing of the asset's files carries the same document for the same file.
        let listed = listed_metadata(&router, &space, &asset, case, row.path).await;
        assert_eq!(
            listed, expected,
            "case {case:?}: ListAssetFiles served {listed:?}, expected {expected:?}"
        );
    }
}

/// RULE (where the form moves the value, and where it does not): a write that leaves the
/// content of a file whose name names NO media type in the other form reports the generic
/// type of the form it left, while a file whose name names one keeps it across the same
/// write — at the same path and with the same described members.
#[tokio::test]
async fn a_write_that_changes_the_form_moves_only_an_unnamed_files_media_type() {
    let router = new_router();
    let space = create_space(&router, "media-type-follows-the-form").await;
    let asset = create_multi_file_asset(&router, &space, "media type follows the form").await;

    // Each case writes the file in one form and then rewrites it in the other: the first
    // two under names that name no media type, so the form is what completes the document,
    // and the last two under names that name one, which the form cannot move.
    let cases = [
        (
            "text then bytes, under a name that names nothing",
            "turned/into-bytes",
            json!({"text": "{\"first\": true}"}),
            MEDIA_TYPE_MARKDOWN,
            json!({"bytes": "AAECAw=="}),
            MEDIA_TYPE_OCTET_STREAM,
        ),
        (
            "bytes then text, under a name that names nothing",
            "turned/into-text.not-a-media-type",
            json!({"bytes": "AAECAw=="}),
            MEDIA_TYPE_OCTET_STREAM,
            json!({"text": "# now text"}),
            MEDIA_TYPE_MARKDOWN,
        ),
        (
            "text then bytes, under a name that names JSON",
            "kept/as-json.json",
            json!({"text": "{\"first\": true}"}),
            "application/json",
            json!({"bytes": "AAECAw=="}),
            "application/json",
        ),
        (
            "bytes then text, under a name that names an image",
            "kept/as-png.png",
            json!({"bytes": "AAECAw=="}),
            "image/png",
            json!({"text": "# now text"}),
            "image/png",
        ),
    ];

    for (case, path, first, first_media_type, second, second_media_type) in cases {
        let uri = asset_file_uri(&space, &asset, path);
        let (status, created) = call(&router, "POST", &uri, Some(json!({"content": first}))).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
        );
        assert_eq!(
            created["file"]["metadata"],
            json!({"mimeType": first_media_type}),
            "case {case:?}: CreateAssetFile served {:?}, expected mimeType {first_media_type:?}",
            created["file"]["metadata"]
        );

        let (status, updated) = call(
            &router,
            "PATCH",
            &uri,
            Some(json!({"content": second.clone()})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateAssetFile, got {status}: {updated}"
        );
        assert_eq!(
            updated["file"]["metadata"],
            json!({"mimeType": second_media_type}),
            "case {case:?}: UpdateAssetFile served {:?}, expected mimeType {second_media_type:?}",
            updated["file"]["metadata"]
        );

        let (status, read) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
        );
        assert_eq!(
            read["file"]["metadata"],
            json!({"mimeType": second_media_type}),
            "case {case:?}: GetAssetFile served {:?}, expected mimeType {second_media_type:?}",
            read["file"]["metadata"]
        );
    }
}
