// SPDX-License-Identifier: CC0-1.0

//! The ARTIFACTS of one stored hub content version: the files a caller downloads in order to
//! use the content, where each file lives, and the local path a download writes it to.
//!
//! `CreateHubContentPresignedUrls` answers "time-limited, secure URLs that allow direct
//! download of model artifacts and associated files from Amazon SageMaker hub content", one
//! per file. The files a content HAS are the locations its own document declares: "the
//! location of any dependencies that the hub content has, such as scripts, model artifacts,
//! datasets, or notebooks"
//! (`smithy_query(query="doc",shape="DescribeHubContentResponse",member="HubContentDependencies")`).
//! So the artifact set is READ OFF the stored record ([`hub_content_artifacts`]) rather than
//! composed per answer: a describe of the content and a presigned-URL call over it report the
//! same files, and a content whose document declares no location has no artifact to hand out.
//!
//! WHERE such a URL points: at the endpoint THIS emulator is reached on, carrying the
//! object the location names ([`hub_content_artifact_url`]). A URL whose whole point is that
//! the caller FETCHES it has to lead back to the emulator — an address in a bucket only the
//! real Amazon S3 serves resolves to nothing a client of the emulator can reach — so the
//! address is signed for the object store this emulator mounts, path-style, exactly as every
//! other service of this workspace reports a location of its own. The caller holds no
//! credential of the hub's own store, so the signature the URL carries is the only authority
//! its fetch presents, and it is good for [`HUB_CONTENT_ARTIFACT_URL_VALIDITY`] — the window
//! the model itself publishes for these URLs.
//!
//! Re-exported by [`super`], so a handler names each of these as `crate::state::…` like every
//! other slice.

use super::*;

use crate::ops::types::HubContentDependency;

/// How long one of these URLs stays valid: "URLs expire within 15 minutes for security
/// purposes" (`smithy_query(query="doc",shape="AuthorizedUrl",member="Url")`).
pub const HUB_CONTENT_ARTIFACT_URL_VALIDITY: Duration = Duration::from_secs(15 * 60);

/// How many URLs one page carries when the request names no `MaxResults`: "The maximum number
/// of presigned URLs to return in the response. Default value is 100."
/// (`smithy_query(query="doc",shape="CreateHubContentPresignedUrlsRequest",member="MaxResults")`),
/// capped — as every page of this service is — by [`MAX_PAGE_SIZE`].
pub const DEFAULT_PRESIGNED_URL_PAGE_SIZE: i32 = 100;

/// The signing name of the store a hub content's artifacts live in, which is the store a fetch
/// of one of these URLs has to reach.
const ARTIFACT_STORE_SIGNING_NAME: &str = "s3";

/// The member of a hub content document that declares the end-user licence agreement reading
/// the content's artifacts is subject to.
///
/// This operation serves "gated models that require end-user license agreement acceptance",
/// and what makes one content gated and another not is a fact of the CONTENT: a document that
/// declares where its agreement is published is the document of content whose artifacts may be
/// downloaded only once that agreement is accepted. Read off the document for the same reason
/// the dependencies are ([`hub_content_dependencies`]): it is the one place the content states
/// what it is.
const DOCUMENT_HOSTING_EULA: &str = "HostingEulaUri";

/// ONE file of one hub content version: where it lives, and where a download puts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubContentArtifact {
    /// The location the content's document declares the file at, verbatim as stored.
    pub location: String,
    /// "The recommended local file path where the downloaded file should be stored to
    /// maintain proper directory structure and file organization" (`AuthorizedUrl$LocalPath`),
    /// rooted at `/` as that member's own pattern (`^\/`) requires.
    pub local_path: String,
}

/// Every artifact `content` holds, in the order its document declares them.
///
/// ONE artifact per DISTINCT location: a document that declares the same file twice names one
/// file, so it is handed out once rather than twice under two signatures. A declaration that
/// names no location at all — a copy path with no origin — is no file to download and is left
/// out, and so is one whose location names no object this emulator can address
/// ([`addressable_artifact_location`]).
#[must_use]
pub fn hub_content_artifacts(content: &HubContent) -> Vec<HubContentArtifact> {
    let mut artifacts: Vec<HubContentArtifact> = Vec::new();
    for dependency in &content.dependencies {
        let Some(location) = addressable_artifact_location(dependency) else {
            continue;
        };
        if artifacts
            .iter()
            .any(|held| held.location == location.as_str())
        {
            continue;
        }
        let local_path = artifact_local_path(dependency, &location);
        artifacts.push(HubContentArtifact {
            location,
            local_path,
        });
    }
    artifacts
}

/// The location `dependency` declares its file at, when that location names a file a client
/// can be sent to: an object of the object store (`s3://bucket/key`), or an address that is
/// already one a client can fetch (`https://…`). Both are the forms the modelled location
/// members admit (`^(https|s3)://([^/]+)/?(.*)$`).
///
/// `None` for a declaration that names no origin, and for one whose origin names a bucket
/// without an object under it: a prefix is not a file to hand a URL out for.
fn addressable_artifact_location(dependency: &HubContentDependency) -> Option<String> {
    let declared = dependency
        .dependency_origin_path
        .as_deref()
        .filter(|location| !location.is_empty())?;
    if let Some(object) = S3Location::parse(declared) {
        return (!object.key.is_empty()).then(|| declared.to_string());
    }
    let web = declared.strip_prefix("https://")?;
    web.split_once('/')
        .filter(|(host, path)| !host.is_empty() && !path.is_empty())
        .map(|_| declared.to_string())
}

/// Where a download writes the file `dependency` declares: the copy path the document states
/// for it ("DependencyCopyPath"), rooted at `/` as `LocalPath`'s own pattern requires, and —
/// for a declaration that states none — the file's own name under the root, which is the one
/// name the location itself states.
fn artifact_local_path(dependency: &HubContentDependency, location: &str) -> String {
    let declared = dependency
        .dependency_copy_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty() && *path != "/")
        .map(str::to_string)
        .unwrap_or_else(|| artifact_file_name(location));
    match declared.strip_prefix('/') {
        Some(_) => declared,
        None => format!("/{declared}"),
    }
}

/// The file name `location` states: its last non-empty path segment, and the empty string for
/// a location that states none.
fn artifact_file_name(location: &str) -> String {
    location
        .split('/')
        .rfind(|segment| !segment.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// Whether `document` declares an end-user licence agreement over the content's artifacts
/// ([`DOCUMENT_HOSTING_EULA`]), i.e. whether the content is gated.
#[must_use]
pub fn hub_content_is_gated(document: &str) -> bool {
    let Ok(parsed) = ::serde_json::from_str::<::serde_json::Value>(document) else {
        return false;
    };
    parsed
        .get(DOCUMENT_HOSTING_EULA)
        .and_then(|member| member.as_str())
        .is_some_and(|agreement| !agreement.is_empty())
}

/// Why a request that did not accept the agreement gets no URL for gated content: the content
/// it addressed, and the member that accepts the agreement
/// (`PresignedUrlAccessConfig$AcceptEula`, "Set to true to acknowledge acceptance of the
/// license terms required for accessing gated content").
pub fn hub_content_eula_not_accepted(content_name: &str) -> String {
    format!(
        "Hub content with name {content_name} is gated: set AccessConfig.AcceptEula to true to \
         acknowledge acceptance of its end user license agreement."
    )
}

/// Whether a presigned-URL request may address hub content through `hub_name` at
/// `content_type`.
///
/// A presigned URL is handed out over the MODEL artifacts the catalogue Amazon Web Services
/// publishes holds ("For public content, use SageMakerPublicHub",
/// `CreateHubContentPresignedUrlsRequest$HubName`), and a hub of the account holds those
/// models as REFERENCES to them ([`HUB_CONTENT_TYPE_MODEL_REFERENCE`], "the only supported
/// type of hub content reference"). So exactly two addressings name artifacts this operation
/// serves — the published hub at `Model`, and a hub of the account at `ModelReference` — and
/// recorded wire behaviour refuses every other pairing of the two members
/// ([`PRESIGNED_URL_HUB_CONTENT_TYPE_COMBINATION`]) before it resolves either the hub or the
/// content.
#[must_use]
pub fn presigned_urls_address_servable_content(hub_name: &str, content_type: &str) -> bool {
    if is_public_hub(hub_name) {
        return content_type == HUB_CONTENT_TYPE_MODEL;
    }
    content_type == HUB_CONTENT_TYPE_MODEL_REFERENCE
}

/// How a presigned-URL request pairing the two members any other way is refused: the members
/// that disagree and the two pairings the operation serves
/// ([`presigned_urls_address_servable_content`]).
///
/// Fixed text, carrying nothing from the request — the same sentence answers whatever hub and
/// content type arrived, so it states the RULE rather than the values that broke it.
pub const PRESIGNED_URL_HUB_CONTENT_TYPE_COMBINATION: &str =
    "Invalid combination of HubName and HubContentType arguments, either use SageMakerPublicHub \
     with Model type, or a private hub with ModelReference type.";

/// Why a request whose `ExpectedS3Url` does not cover the content's artifacts gets no URL:
/// the prefix the request stated and the location it does not cover.
///
/// `ExpectedS3Url` is "the expected S3 URL prefix for validation purposes. This parameter
/// helps ensure consistency between the resolved S3 URIs and the deployment configuration", so
/// a request that states one and a content whose files are published somewhere else disagree
/// about which artifacts are being downloaded, and the call is refused rather than served from
/// the other location.
pub fn hub_content_artifact_outside_expected_url(expected: &str, location: &str) -> String {
    format!(
        "The resolved S3 URI {location} is not under the expected S3 URL {expected} stated in \
         AccessConfig.ExpectedS3Url."
    )
}

/// The URL one artifact at `location` is downloaded from: a `GET` of the object that location
/// names, pre-signed for [`HUB_CONTENT_ARTIFACT_URL_VALIDITY`] against the endpoint this
/// emulator is reached on (see this module's header).
///
/// A location that is already an address a client can fetch (`https://…`) is reported as the
/// document declares it: it is not an object of this emulator's store, and this service signs
/// nothing for a store it does not own.
pub fn hub_content_artifact_url(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    location: &str,
) -> String {
    let Some(object) = S3Location::parse(location) else {
        return location.to_string();
    };
    let path = format!("/{}/{}", object.bucket, object.key);
    let request = smithy_server_runtime::SignedUrlRequest::new(
        smithy_server_runtime::http::Method::GET,
        ARTIFACT_STORE_SIGNING_NAME,
        &path,
    );
    match ctx
        .url_signer()
        .sign(request, HUB_CONTENT_ARTIFACT_URL_VALIDITY)
    {
        Ok(signed) => signed.as_str().to_string(),
        // Nothing about a stored bucket name, a stored key or this emulator's own endpoint
        // makes a `GET` unsignable, so this is unreachable in practice. The file IS at that
        // address either way, so the address is what is reported rather than no URL at all.
        // The endpoint is `scheme://host[:port]` with no path of its own; a trailing separator
        // is dropped so the object's path is the only one the URL carries.
        Err(error) => {
            ::tracing::warn!(
                %error,
                path = %path,
                "a SageMaker hub content artifact location could not be signed"
            );
            format!(
                "{}{path}",
                ctx.endpoint().as_str().trim_end_matches('/')
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dependency declaring `origin` and `copy_path`, as a stored document's own list holds
    /// one.
    fn dependency(origin: Option<&str>, copy_path: Option<&str>) -> HubContentDependency {
        HubContentDependency {
            dependency_origin_path: origin.map(str::to_string),
            dependency_copy_path: copy_path.map(str::to_string),
        }
    }

    /// One row of the table below: the case name, the dependency the document declares, and
    /// the location and local path the artifact it becomes carries — `None` where the
    /// declaration names no file at all.
    type ArtifactCase = (&'static str, HubContentDependency, Option<(&'static str, &'static str)>);

    /// RULE: one artifact per distinct location a content's document declares, each carrying
    /// the copy path the document states for it rooted at `/`, and nothing for a declaration
    /// that names no file.
    #[test]
    fn an_artifact_is_one_declared_location_and_the_path_it_is_written_to() {
        // Rows differ along what the rule generalises over: the form the copy path arrives in
        // (rooted, unrooted, nested, absent, the bare root), the form of the location (an
        // object, a web address, a bucket with no object under it) and a declaration carrying
        // no location at all.
        let cases: [ArtifactCase; 8] = [
            (
                "a rooted copy path",
                dependency(Some("s3://cache/model/infer.tar.gz"), Some("/infer.tar.gz")),
                Some(("s3://cache/model/infer.tar.gz", "/infer.tar.gz")),
            ),
            (
                "an unrooted copy path",
                dependency(Some("s3://cache/model/code.tar.gz"), Some("code.tar.gz")),
                Some(("s3://cache/model/code.tar.gz", "/code.tar.gz")),
            ),
            (
                "a nested copy path",
                dependency(Some("s3://cache/model/script.py"), Some("code/script.py")),
                Some(("s3://cache/model/script.py", "/code/script.py")),
            ),
            (
                "no copy path at all",
                dependency(Some("s3://cache/model/config.json"), None),
                Some(("s3://cache/model/config.json", "/config.json")),
            ),
            (
                "the bare root as a copy path",
                dependency(Some("s3://cache/model/weights.bin"), Some("/")),
                Some(("s3://cache/model/weights.bin", "/weights.bin")),
            ),
            (
                "a web address",
                dependency(Some("https://example.test/model/card.md"), None),
                Some(("https://example.test/model/card.md", "/card.md")),
            ),
            (
                "a bucket with no object under it",
                dependency(Some("s3://cache"), Some("/anything")),
                None,
            ),
            ("no location at all", dependency(None, Some("/orphan")), None),
        ];
        for (case, declared, expected) in cases {
            let content = content_declaring(vec![declared]);
            let artifacts = hub_content_artifacts(&content);
            let reported: Option<(&str, &str)> = artifacts
                .first()
                .map(|artifact| (artifact.location.as_str(), artifact.local_path.as_str()));
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {artifacts:?}"
            );
        }

        // The same location declared twice is ONE file.
        let twice = content_declaring(vec![
            dependency(Some("s3://cache/model/infer.tar.gz"), Some("/infer.tar.gz")),
            dependency(Some("s3://cache/model/infer.tar.gz"), Some("/again.tar.gz")),
            dependency(Some("s3://cache/model/other.tar.gz"), None),
        ]);
        let locations: Vec<String> = hub_content_artifacts(&twice)
            .into_iter()
            .map(|artifact| artifact.location)
            .collect();
        assert_eq!(
            locations,
            vec![
                "s3://cache/model/infer.tar.gz".to_string(),
                "s3://cache/model/other.tar.gz".to_string()
            ],
            "case \"one location declared twice\": expected it once, got {locations:?}"
        );
    }

    /// RULE: a content is gated exactly when its document declares where its end-user licence
    /// agreement is published.
    #[test]
    fn gating_is_what_the_document_declares() {
        // Rows differ along what the document states about the agreement.
        for (case, document, expected) in [
            ("an agreement location", r#"{"HostingEulaUri":"s3://cache/eula.txt"}"#, true),
            ("an empty agreement location", r#"{"HostingEulaUri":""}"#, false),
            ("no agreement member", r#"{"ModelId":"meta-textgeneration-llama"}"#, false),
            ("a member that is not text", r#"{"HostingEulaUri":true}"#, false),
            ("a document that is not an object", "[]", false),
            ("a document that is not JSON at all", "not a document", false),
        ] {
            assert_eq!(
                hub_content_is_gated(document),
                expected,
                "case {case:?}: expected gated={expected}, got {:?}",
                hub_content_is_gated(document)
            );
        }
    }

    /// A stored content version declaring `dependencies`, with every other member at the value
    /// a record written by an import carries.
    fn content_declaring(dependencies: Vec<HubContentDependency>) -> HubContent {
        HubContent {
            name: "a-model".to_string(),
            arn: "arn:aws:sagemaker:us-east-1:123456789012:hub-content/h/Model/a-model/1.0.0"
                .to_string(),
            content_type: HUB_CONTENT_TYPE_MODEL.to_string(),
            version: HUB_CONTENT_FIRST_VERSION.to_string(),
            document_schema_version: HUB_CONTENT_FIRST_VERSION.to_string(),
            display_name: None,
            description: None,
            document: String::new(),
            markdown: None,
            dependencies,
            support_status: None,
            search_keywords: None,
            status: HUB_CONTENT_STATUS_AVAILABLE.to_string(),
            creation_time: SystemTime::UNIX_EPOCH,
            original_creation_time: SystemTime::UNIX_EPOCH,
            last_modified_time: SystemTime::UNIX_EPOCH,
            available_at: SystemTime::UNIX_EPOCH,
            sage_maker_public_hub_content_arn: None,
            reference_min_version: None,
            tags: Vec::new(),
            created_by: ambient_user_context(),
            last_modified_by: ambient_user_context(),
        }
    }
}
