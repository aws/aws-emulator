// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `S3ObjectStorageMode` stated beside an archive uploaded DIRECTLY.
//!
//! The rule under test: the members that name an Amazon S3 location are the ones that say WHERE
//! the archive is — the bucket and the key that identify the object, and the object version that
//! picks one of its revisions — and those are what the inline bytes exclude ("you can specify
//! either an Amazon S3 location, or upload a layer archive directly",
//! `smithy_query(query="shape", shape="LayerVersionContentInput,FunctionCode")`).
//! `S3ObjectStorageMode` says HOW the archive is stored rather than where it is
//! (`smithy_query(query="shape", shape="S3ObjectStorageMode")`: `COPY`, "the default storage
//! mode", which "uploads a copy of your deployment package to Lambda", and `REFERENCE`, which
//! references it "from the specified Amazon S3 bucket"), so a write that uploads an archive and
//! also states the storage mode has named ONE archive and is served. A value outside that
//! enumerated type's set is refused by the type's own validation — `ValidationException` naming
//! the value, the member path and the whole set — and stores nothing.
//!
//! Why it matters to a client: a deploy tool that always emits the storage mode, as the member's
//! own documentation invites, can otherwise never upload an archive at all.
//!
//! The rows differ along what the rule generalises over: WHICH write carries the member (the
//! `Content` of a layer publish, the `Code` of a function create, the top-level members of a code
//! update — the three places the model declares it on), WHICH mode is stated (neither value,
//! each of the two the type admits), the SIZE of the archive uploaded, and — for the control
//! group — WHICH member is named beside the bytes (each of the three that locate the object,
//! against the storage mode that does not).

use std::sync::Arc;

use serde_json::{json, Value};

use crate::function_lifecycle::{
    create_function, expected_code_sha256, json_call, make_activation_due, package_bytes,
    router_on, zip_file, Answer, ROLE,
};

/// Where `CreateFunction` and the function writes are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PublishLayerVersion` and the layer-version reads are bound.
fn layer_versions_uri(layer: &str) -> String {
    format!("/2018-10-31/layers/{layer}/versions")
}

/// The runtime and handler every function below is created with.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "index.handler";

/// The sentence a request that names the inline bytes AND a member that LOCATES the object is
/// refused with.
const ZIP_FILE_WITH_OTHERS: &str =
    "Please do not provide other FunctionCode parameters when providing a ZipFile.";

/// The modelled 400 an archive this service will not store is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The modelled 400 a value outside an enumerated type's set is refused with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The body of an answer, for a failing assertion to report.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// The `message` of a wire error, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| text(answer))
}

/// A `Content`/`Code` member uploading `bytes` inline, with `mode` stated when the row states
/// one.
fn uploading(bytes: &[u8], mode: Option<&str>) -> Value {
    let mut members = json!({ "ZipFile": zip_file(bytes) });
    if let Some(mode) = mode {
        members["S3ObjectStorageMode"] = Value::String(mode.to_string());
    }
    members
}

/// The storage modes a row may state: neither value, and each of the two
/// `S3ObjectStorageMode` admits (`smithy_query(query="shape", shape="S3ObjectStorageMode")`).
/// The archive length differs per row, so no two rows share a digest.
const MODES: &[(&str, Option<&str>, usize)] = &[
    ("no storage mode at all", None, 64),
    ("the mode that uploads a copy", Some("COPY"), 128),
    ("the mode that references the archive", Some("REFERENCE"), 192),
];

/// RULE: a layer publish that uploads an archive and states the storage mode mints the layer's
/// version, and the version reports the archive this emulator stored — its measured size and its
/// computed digest, read back through `GetLayerVersion`.
#[tokio::test]
async fn a_layer_publish_uploads_an_archive_beside_the_storage_mode() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, (case, mode, length)) in MODES.iter().enumerate() {
        // A layer name of its own per row, so the version number the row reads is this row's.
        let layer = format!("upload-storage-mode-{index}");
        let bytes = package_bytes(*length);
        let published = json_call(
            &router,
            "POST",
            &layer_versions_uri(&layer),
            &json!({
                "Content": uploading(&bytes, *mode),
                "Description": "an archive uploaded directly",
            }),
        )
        .await;

        assert_eq!(
            published.status,
            201,
            "case {case:?}: expected 201 from PublishLayerVersion, got {} {}",
            published.status,
            text(&published)
        );
        assert_eq!(
            published.json().get("Version").and_then(Value::as_i64),
            Some(1),
            "case {case:?}: expected the layer's first version, got {}",
            text(&published)
        );

        // Read the version back through the real GetLayerVersion: what the publish answered has
        // to be what the store holds.
        let read = json_call(
            &router,
            "GET",
            &format!("{}/1", layer_versions_uri(&layer)),
            &Value::Null,
        )
        .await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected 200 from GetLayerVersion, got {} {}",
            read.status,
            text(&read)
        );
        let content = read.json().get("Content").cloned().unwrap_or(Value::Null);
        assert_eq!(
            content.get("CodeSize").and_then(Value::as_i64),
            Some(i64::try_from(*length).expect("a length inside i64")),
            "case {case:?}: expected CodeSize {length}, got {content}"
        );
        assert_eq!(
            content.get("CodeSha256").and_then(Value::as_str),
            Some(expected_code_sha256(&bytes).as_str()),
            "case {case:?}: expected the digest of the uploaded bytes, got {content}"
        );
        // An archive uploaded directly has no Amazon S3 object of the caller's behind it,
        // whichever mode the request stated, so none is reported as the resolved one.
        assert_eq!(
            content.get("ResolvedS3Object"),
            None,
            "case {case:?}: an uploaded archive has no caller object to resolve, got {content}"
        );

        let listed = json_call(&router, "GET", &layer_versions_uri(&layer), &Value::Null).await;
        let versions: Vec<i64> = listed
            .json()
            .get("LayerVersions")
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| entry.get("Version").and_then(Value::as_i64))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            versions,
            vec![1],
            "case {case:?}: expected the layer to hold version 1 alone, got {}",
            text(&listed)
        );
    }
}

/// RULE: the same member on a function's deployment package reads the same way — a create that
/// uploads a package beside the storage mode serves the function, and a code update that does
/// likewise deploys the package it uploaded.
#[tokio::test]
async fn a_function_write_uploads_a_package_beside_the_storage_mode() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, (case, mode, length)) in MODES.iter().enumerate() {
        let name = format!("upload-storage-mode-{index}");
        let bytes = package_bytes(*length);
        let created = create_function(
            &router,
            &json!({
                "FunctionName": name,
                "Role": ROLE,
                "Runtime": RUNTIME,
                "Handler": HANDLER,
                "Code": uploading(&bytes, *mode),
            }),
        )
        .await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: expected 201 from CreateFunction, got {} {}",
            created.status,
            text(&created)
        );
        assert_eq!(
            created.string("CodeSha256"),
            Some(expected_code_sha256(&bytes)),
            "case {case:?}: expected the digest of the uploaded package, got {}",
            text(&created)
        );

        // The same members on the UPDATE, which carries them on the request itself: a package
        // of another size, so the digest the function reports afterwards can only be the one
        // this call uploaded.
        make_activation_due(&engine);
        let replacement = package_bytes(length + 32);
        let updated = json_call(
            &router,
            "PUT",
            &format!("{FUNCTIONS_URI}/{name}/code"),
            &uploading(&replacement, *mode),
        )
        .await;
        assert_eq!(
            updated.status,
            200,
            "case {case:?}: expected 200 from UpdateFunctionCode, got {} {}",
            updated.status,
            text(&updated)
        );

        let read = json_call(
            &router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            read.string("CodeSha256"),
            Some(expected_code_sha256(&replacement)),
            "case {case:?}: expected the function to serve the uploaded package, got {}",
            text(&read)
        );
    }
}

/// One control row: a member named beside the inline bytes, and whether the write is served.
struct Beside {
    case: &'static str,
    member: &'static str,
    value: &'static str,
    /// `None` when the member does not name a second archive and the write is served.
    refusal: Option<&'static str>,
}

/// The members a write may carry beside the inline bytes: the three that LOCATE the object in
/// Amazon S3, against the one that states how the archive is stored.
fn beside_the_bytes() -> Vec<Beside> {
    vec![
        Beside {
            case: "the bucket, which locates the object",
            member: "S3Bucket",
            value: "layer-archives",
            refusal: Some(ZIP_FILE_WITH_OTHERS),
        },
        Beside {
            case: "the key, which locates the object",
            member: "S3Key",
            value: "helpers.zip",
            refusal: Some(ZIP_FILE_WITH_OTHERS),
        },
        Beside {
            case: "the object version, which picks one revision of it",
            member: "S3ObjectVersion",
            value: "3HL4kqtJlcpXroDTDmjVBH40Nrjfkd",
            refusal: Some(ZIP_FILE_WITH_OTHERS),
        },
        Beside {
            case: "the storage mode, which states how the archive is stored",
            member: "S3ObjectStorageMode",
            value: "COPY",
            refusal: None,
        },
    ]
}

/// RULE: the inline bytes exclude the members that LOCATE the archive and nothing else, and both
/// writes that read an archive's members judge them alike.
#[tokio::test]
async fn only_a_member_that_locates_the_object_names_a_second_archive() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in beside_the_bytes().iter().enumerate() {
        let case = row.case;
        let bytes = package_bytes(96);
        let mut members = json!({ "ZipFile": zip_file(&bytes) });
        members[row.member] = Value::String(row.value.to_string());

        let layer = format!("beside-the-bytes-{index}");
        let published = json_call(
            &router,
            "POST",
            &layer_versions_uri(&layer),
            &json!({ "Content": members }),
        )
        .await;
        let created = create_function(
            &router,
            &json!({
                "FunctionName": format!("beside-the-bytes-{index}"),
                "Role": ROLE,
                "Runtime": RUNTIME,
                "Handler": HANDLER,
                "Code": members,
            }),
        )
        .await;

        match row.refusal {
            Some(sentence) => {
                for (write, answer) in [("a layer publish", &published), ("a create", &created)] {
                    assert_eq!(
                        (answer.status, answer.error_code()),
                        (400, INVALID_PARAMETER.to_string()),
                        "case {case:?}: expected 400 {INVALID_PARAMETER} from {write}, got {} {}",
                        answer.status,
                        text(answer)
                    );
                    assert_eq!(
                        message(answer),
                        sentence,
                        "case {case:?}: expected {sentence:?} from {write}, got {:?}",
                        message(answer)
                    );
                }
                let read = json_call(
                    &router,
                    "GET",
                    &format!("{}/1", layer_versions_uri(&layer)),
                    &Value::Null,
                )
                .await;
                assert_eq!(
                    read.status,
                    404,
                    "case {case:?}: a refused publish must mint no version, got {}",
                    text(&read)
                );
            }
            None => {
                assert_eq!(
                    published.status,
                    201,
                    "case {case:?}: expected 201 from the layer publish, got {} {}",
                    published.status,
                    text(&published)
                );
                assert_eq!(
                    created.status,
                    201,
                    "case {case:?}: expected 201 from the create, got {} {}",
                    created.status,
                    text(&created)
                );
            }
        }
    }
}

/// RULE: a storage mode outside the type's value set is refused by the type's own validation —
/// `ValidationException` naming the value, the member path and the whole set — and stores
/// nothing, so the layer's next accepted publish is still its FIRST version.
#[tokio::test]
async fn a_storage_mode_outside_the_set_mints_no_version() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // Values the enumerated type does not admit: another word for the same idea, a declared
    // value in the wrong case, a declared value with something appended.
    let refused: &[(&str, &str)] = &[
        ("another word for the same idea", "MOVE"),
        ("a declared value in the wrong case", "Copy"),
        ("a declared value with a suffix", "COPY_ONLY"),
    ];

    for (index, (case, value)) in refused.iter().enumerate() {
        let layer = format!("unknown-storage-mode-{index}");
        let bytes = package_bytes(64);
        let answer = json_call(
            &router,
            "POST",
            &layer_versions_uri(&layer),
            &json!({ "Content": uploading(&bytes, Some(value)) }),
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (400, VALIDATION_EXCEPTION.to_string()),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {} {}",
            answer.status,
            text(&answer)
        );
        let expected = format!(
            "1 validation error detected: Value '{value}' at 'content.s3ObjectStorageMode' \
             failed to satisfy constraint: Member must satisfy enum value set: [REFERENCE, COPY]"
        );
        assert_eq!(
            message(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&answer)
        );

        // Nothing was stored, so the next accepted publish of the same layer is version 1.
        let published = json_call(
            &router,
            "POST",
            &layer_versions_uri(&layer),
            &json!({ "Content": uploading(&bytes, Some("COPY")) }),
        )
        .await;
        assert_eq!(
            (
                published.status,
                published.json().get("Version").and_then(Value::as_i64)
            ),
            (201, Some(1)),
            "case {case:?}: expected the next publish to mint version 1, got {} {}",
            published.status,
            text(&published)
        );
    }
}
