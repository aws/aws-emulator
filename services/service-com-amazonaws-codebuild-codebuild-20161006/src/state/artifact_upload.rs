// SPDX-License-Identifier: CC0-1.0

//! A build's OUTPUT: which files of its working tree its artifacts are, where those go in
//! the account's object store, and what the build then reports about them.
//!
//! # The rule this module implements
//!
//! A build that produced output PUTS it at the destination it was started with, and the
//! `UPLOAD_ARTIFACTS` phase is that work: the buildspec's `artifacts` section says WHICH
//! files of the working tree the artifact is made of, and the destination's own members say
//! where the objects go —
//!
//! * `location` is "the name of the output bucket" (with any prefix written behind the
//!   bucket name kept as the first part of the key);
//! * `path` is "the path to the output artifact";
//! * `namespaceType` of `BUILD_ID` "include[s] the build ID in the location of the build
//!   output artifact", and `NONE` does not;
//! * `name` is "the name of the output artifact object", and "if you set the name to be a
//!   forward slash … the artifact is stored in the root of the output bucket";
//! * `packaging` of `ZIP` means "a ZIP file that contains the build output" — ONE object —
//!   while `NONE`, the default, means "a folder that contains the build output", so each
//!   file is its own object under that folder, at the path the build produced it under.
//!
//! AWS states the composition itself: "if path is set to MyArtifacts, namespaceType is set
//! to BUILD_ID, and name is set to MyArtifact.zip, then the output artifact is stored in
//! MyArtifacts/<build-ID>/MyArtifact.zip". The build the namespace names is named by its
//! own half of its id ([`super::uuid_half`]), the same half that names the stream its log
//! went to and the session its calls were made as — a build's id also carries the project
//! it belongs to, and the project is not part of where its output goes.
//!
//! An upload the build could not make is not reported as one it made: the phase ends in the
//! client error CodeBuild reports for it — the buildspec declaring no artifact file at all,
//! the paths it declared matching nothing the build produced, or the store not taking an
//! object — and nothing of the build's output is then at its destination. The destination a
//! build RUNS WITH is stated on its record from the instant it is started
//! ([`super::build_artifacts_of`]), so what the build put there is read off the
//! `UPLOAD_ARTIFACTS` phase rather than off the destination. The destination a PIPELINE
//! manages is the one place a
//! buildspec declaring no `artifacts` section at all is not such an error: that action's
//! output artifact exists whatever the project builds, so the empty archive is what goes
//! there ([`upload`]).
//!
//! What the build then REPORTS for its artifacts is read off the upload: `location` is the
//! S3 ARN of what was put there — the same reference the destination composed before the
//! build ran — and the checksums are stated only for the packaging AWS documents them for
//! ("This value is available only if the build project's packaging value is set to ZIP").
//!
//! # How the objects are SEALED
//!
//! A build's output artifacts are encrypted: `ProjectArtifacts$encryptionDisabled` is the
//! opt-out ("set to true if you do not want your output artifacts encrypted") and
//! `Project$encryptionKey` names the key they are encrypted with ("if you don't specify a
//! value, CodeBuild uses the managed CMK for Amazon Simple Storage Service"), with
//! `StartBuild$encryptionKeyOverride` applied over it — which is what the build's own
//! `encryptionKey` states. So each object of an upload that did not opt out is written under
//! server-side encryption with that KMS key ([`sealing_key`]), and an upload that DID opt out
//! writes its objects naming no encryption at all, which leaves the bucket's own default
//! encryption in force for them. The key TRAVELS as the build states it — a key id, a key ARN
//! or an alias are three spellings of one key, and the object store is what resolves the
//! spelling to the key the object records.
//!
//! # As whom the output is put there
//!
//! A build RUNS AS its project's service role ("the ARN of the IAM role that enables CodeBuild
//! to interact with dependent Amazon Web Services services on behalf of the Amazon Web Services
//! account"), and putting its output at the destination is such an interaction: the write of
//! one artifact object is the object store's own write action, so it is authorized against the
//! permissions in force on THAT role before anything is put anywhere — the same decision every
//! other call made for a build goes through ([`super::build_tools::withholds`], which reads the
//! role's identity-based documents together with the destination bucket's own policy). An
//! object the documents in force withhold is one the store would refuse, so nothing of the
//! upload is written and the phase ends in the refusal, carrying the store's own answer
//! ([`denied_message`]).
//!
//! And the write is MADE as that role: every object goes to the store signed with the session
//! CodeBuild assumed the role in for the build ([`upload_client`],
//! [`super::build_role_session`]), so the store resolves the principal to that session and
//! decides the write for itself — against the policies in force on the role and against the
//! destination bucket's own policy. A bucket policy that admits only the build's role is
//! therefore a policy the build's own write satisfies.

use ::smithy_server_runtime::EmbeddedEmulator;

use super::source_archive;
use super::{ArtifactDeclaration, DEFAULT_ENCRYPTION_DISABLED, ARTIFACTS_TYPE_S3};
use crate::ops::types::{BuildArtifacts, PhaseContext, ProjectArtifacts};

/// The `ArtifactNamespace` value that puts the build's id in the artifact's location:
/// "BUILD_ID: Include the build ID in the location of the build output artifact."
const NAMESPACE_TYPE_BUILD_ID: &str = "BUILD_ID";

/// The `ArtifactPackaging` value that puts the whole output in ONE object: "ZIP: CodeBuild
/// creates in the output bucket a ZIP file that contains the build output."
const PACKAGING_ZIP: &str = "ZIP";

/// The `name` that names no folder of its own: "if you set the name to be a forward slash
/// ("/"), then the artifact is stored in the root of the output bucket".
const NAME_AT_THE_ROOT: &str = "/";

/// The `PhaseContext$statusCode` CodeBuild reports when the fault is the build's own
/// declaration rather than a command's — which is how it reports an artifact upload that
/// found nothing to upload.
const CLIENT_ERROR: &str = "CLIENT_ERROR";

/// What CodeBuild states when a build whose artifacts have a destination runs a buildspec
/// that names no artifact file to put there.
pub const NO_ARTIFACT_FILES_MESSAGE: &str = "No artifact files specified";

/// What CodeBuild states when the artifact paths a buildspec names match nothing to
/// upload at the build's destination.
///
/// Recorded behaviour, worded as the build's own agent writes it — a lower-case sentence,
/// and fixed text: the patterns the caller declared are not quoted back.
pub const NO_MATCHING_ARTIFACT_PATHS_MESSAGE: &str = "no matching artifact paths found";

/// What is stated when the object store did not take an artifact object: the store's own
/// answer, around the key it was asked to put.
///
/// `pub(super)`: an object of a report run's exported raw data that the store did not take is
/// stated the same way ([`super::report_export`]).
pub(super) fn not_uploaded_message(key: &str) -> String {
    format!("The artifact {key} could not be uploaded to the output bucket")
}

/// The IAM action ONE artifact object's upload performs: "To successfully complete the
/// PutObject request, you must have the s3:PutObject in your IAM permissions"
/// (Amazon S3's own `PutObject`), taken on the object the upload writes.
const ARTIFACT_WRITE_ACTION: &str = "s3:PutObject";

/// The error class the object store refuses an unauthorized write with ("AccessDenied —
/// Access Denied", Amazon S3 "Error responses") and the HTTP status it carries (403), which is
/// what the phase that put the output reports around the refusal's own sentence.
const ACCESS_DENIED_CLASS: &str = "AccessDenied";

/// See [`ACCESS_DENIED_CLASS`]: the status an authorization refusal of the object store is
/// answered with.
const ACCESS_DENIED_STATUS: u16 = 403;

/// What the `UPLOAD_ARTIFACTS` phase states for an artifact object the permissions in force on
/// the build's service role do not let CodeBuild put at the destination: the object store's own
/// refusal — its error class, the sentence it refuses the call with, and the status that
/// refusal carries — which is what the build's agent reports for an upload the store denied.
fn denied_message(refusal: &str) -> String {
    format!("{ACCESS_DENIED_CLASS}: {refusal} status code: {ACCESS_DENIED_STATUS}")
}

/// As WHOM a build puts its output at its destination: the role CodeBuild runs the build as,
/// and the session it assumes that role in for the build ([`super::role_session_arn`]), which
/// is the principal a refusal of the upload names.
#[derive(Debug, Clone)]
pub struct UploadIdentity {
    /// `Build$serviceRole` — "the ARN of the IAM role that enables CodeBuild to interact with
    /// dependent Amazon Web Services services on behalf of the Amazon Web Services account".
    pub role_arn: String,
    /// The assumed-role session the build's calls are made in, which is what every other call
    /// made for the build is authorized and refused as ([`super::role_session_arn`]).
    pub principal: String,
    /// The ARN of the project this build belongs to, which the write carries in its condition
    /// context: a grant scoped to the project the role is granted FOR is decided against it
    /// ([`super::build_tools::BuildPrincipal`]).
    pub project_arn: String,
    /// The CREDENTIAL the write is signed with: the session CodeBuild assumed the role in for
    /// this build ([`super::build_role_session`]), so the object store resolves the principal
    /// to that session and decides the write against the policies in force on the role and
    /// against the bucket's own policy. `None` where this emulator can establish nothing about
    /// the role, in which case the write is signed with the emulator's own credential.
    pub session: Option<super::build_role_session::BuildRoleSession>,
}

/// Where the credential a build's write is signed with comes from, as the SDK records it.
const BUILD_SESSION_CREDENTIAL_SOURCE: &str = "CodeBuildBuildRoleSession";

/// The Amazon S3 client ONE object of a build's output is written through: signed as the
/// session the build acts in when this emulator minted one for its role, and with the
/// emulator's own credential otherwise.
///
/// `pub(super)`: every object a build puts in the account's object store — its artifacts, the
/// raw data of the report runs it produced ([`super::report_export`]) and its own log object
/// ([`super::build_log_object`]) — is written by the same build as the same principal, so one
/// construction serves all of them.
pub(super) fn upload_client(
    callback: &EmbeddedEmulator,
    region: &str,
    identity: Option<&UploadIdentity>,
) -> ::aws_sdk_s3::Client {
    match identity.and_then(|identity| identity.session.as_ref()) {
        Some(session) => ::service_common::s3_client::s3_client_signed_as(
            callback,
            region,
            ::aws_sdk_s3::config::Credentials::new(
                session.access_key_id.clone(),
                session.secret_access_key.clone(),
                Some(session.session_token.clone()),
                None,
                BUILD_SESSION_CREDENTIAL_SOURCE,
            ),
        ),
        None => ::service_common::s3_client::s3_client(callback, region),
    }
}

/// The `ArtifactsType` whose destination CODEPIPELINE manages: "CODEPIPELINE: The build
/// project has build output generated through CodePipeline" (`ProjectArtifacts$type`). A
/// build of a pipeline's Build action is started with such a destination naming the object the
/// pipeline assigned that action's output artifact, which is the one place its output may go.
const ARTIFACTS_TYPE_CODEPIPELINE: &str = "CODEPIPELINE";

/// Where ONE of a build's artifact destinations puts what it is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactDestination {
    /// The output bucket the destination names.
    pub bucket: String,
    /// The key the artifact is stored under: the folder the files go in for the packaging
    /// that produces a folder, and the object itself for the one that produces a ZIP file.
    pub key: String,
    /// Whether the whole output goes into ONE ZIP object.
    pub zipped: bool,
    /// Whether this destination is the one CODEPIPELINE manages — the object a pipeline
    /// assigned the build action's output artifact — rather than one a caller of CodeBuild
    /// configured a bucket of its own for ([`upload`] is where that tells them apart).
    pub pipeline_managed: bool,
}

impl ArtifactDestination {
    /// The S3 ARN of what the build put here, which is what the build reports as the
    /// `location` of its artifacts.
    #[must_use]
    pub fn location(&self) -> String {
        format!("arn:aws:s3:::{}/{}", self.bucket, self.key)
    }
}

/// Where `artifacts` put the output of the build `build_id` — `None` for artifacts that
/// name no destination of their own: the type that produces no output at all, and any
/// destination that names no bucket.
///
/// Two types DO name one. `S3` is the destination a caller configured for itself, where
/// `location` is "the name of the output bucket". `CODEPIPELINE` is the destination a
/// pipeline manages: the location is the object that pipeline assigned the build action's
/// output artifact, handed over when the build is started, so a build started with one has
/// somewhere to put its output and a project that merely declares the type (every build of it
/// outside a pipeline) has not.
pub fn destination_of(artifacts: &ProjectArtifacts, build_id: &str) -> Option<ArtifactDestination> {
    let pipeline_managed = artifacts.r#type == ARTIFACTS_TYPE_CODEPIPELINE;
    if artifacts.r#type != ARTIFACTS_TYPE_S3 && !pipeline_managed {
        return None;
    }
    let location = artifacts.location.as_deref()?.trim();
    let (bucket, prefix) = match location.split_once('/') {
        Some((bucket, prefix)) => (bucket.trim(), prefix.trim()),
        None => (location, ""),
    };
    if bucket.is_empty() {
        return None;
    }
    let namespace = artifacts
        .namespace_type
        .as_deref()
        .filter(|namespace| *namespace == NAMESPACE_TYPE_BUILD_ID)
        // The build in the artifact's location is the build itself, which is the uuid half
        // of its id: the other half names the project the build belongs to, which the
        // destination already addresses through its own members.
        .map(|_| super::uuid_half(build_id))
        .unwrap_or_default();
    let name = artifacts
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != NAME_AT_THE_ROOT)
        .unwrap_or_default();
    Some(ArtifactDestination {
        bucket: bucket.to_string(),
        key: joined(&[prefix, artifacts.path.as_deref().unwrap_or_default(), namespace, name]),
        zipped: artifacts
            .packaging
            .as_deref()
            .is_some_and(|packaging| packaging == PACKAGING_ZIP),
        pipeline_managed,
    })
}

/// The artifacts `artifacts` with the name the BUILDSPEC declares in place of the one the
/// destination was configured with, for a destination that asked for that name — and
/// `artifacts` unchanged for every other one.
///
/// `ProjectArtifacts$overrideArtifactName` is that request: "if this flag is set, a name
/// specified in the buildspec file overrides the artifact name". The name it names is the
/// `name` of the buildspec's own artifacts section for this destination, already calculated at
/// build time (`super::buildspec`), and it takes the place of the configured name in the one
/// composition that names an object ([`destination_of`]), so it is the `name` part of the key
/// the build uploads under and of the location it reports — while the `path` and
/// `namespaceType` around it, and every other member of the destination, stay as they were.
///
/// A destination that did not set the flag keeps its configured name, and so does one whose
/// buildspec declares no name for it: there is then nothing to override it with.
#[must_use]
pub fn named_as_declared<'a>(
    artifacts: &'a ProjectArtifacts,
    declared: Option<&ArtifactDeclaration>,
) -> ::std::borrow::Cow<'a, ProjectArtifacts> {
    let declared_name = declared
        .filter(|_| artifacts.override_artifact_name.unwrap_or(false))
        .and_then(|declaration| declaration.name.as_deref());
    match declared_name {
        Some(name) => ::std::borrow::Cow::Owned(ProjectArtifacts {
            name: Some(name.to_string()),
            ..artifacts.clone()
        }),
        None => ::std::borrow::Cow::Borrowed(artifacts),
    }
}

/// The KMS key the objects of one upload are SEALED under — `None` for a destination that
/// opted OUT of encryption, whose objects are written naming no encryption and so take the
/// bucket's own default.
///
/// `artifacts` is the destination as the build runs with it, whose `encryptionDisabled` is
/// the opt-out AWS documents ("set to true if you do not want your output artifacts
/// encrypted", defaulting to [`DEFAULT_ENCRYPTION_DISABLED`]) — so each destination of a
/// build decides this for itself, which is what makes a build that overrides the flag for one
/// destination leave the others as they were. `build_key` is the key that build encrypts its
/// output with, which is its own `encryptionKey`: the override applied over the project's
/// value and over the account's managed key for the object store, resolved when the build was
/// started. A build stating no key at all seals under none, there being no key to name.
#[must_use]
pub fn sealing_key<'a>(
    artifacts: &ProjectArtifacts,
    build_key: Option<&'a str>,
) -> Option<&'a str> {
    if artifacts
        .encryption_disabled
        .unwrap_or(DEFAULT_ENCRYPTION_DISABLED)
    {
        return None;
    }
    build_key
        .map(str::trim)
        .filter(|key| !key.is_empty())
}

/// WHERE one upload puts its objects and HOW they are sealed there: the destination the
/// build's artifacts resolved ([`destination_of`]) and the KMS key every object of it is
/// encrypted with ([`sealing_key`]) — `None` for a destination that opted out of encryption,
/// whose objects are written naming none and so take the bucket's own default.
#[derive(Debug, Clone, Copy)]
pub struct UploadTarget<'a> {
    /// The bucket and key the objects go to.
    pub destination: &'a ArtifactDestination,
    /// The key they are sealed under.
    pub sealed_under: Option<&'a str>,
}

/// The parts of a key, joined with the one separator a key has, with every empty part left
/// out — so a destination that names no path, no namespace and no name is the bucket's own
/// root rather than a key of empty segments.
///
/// `pub(super)`: every key this service composes for an object of a build — an artifact's and
/// a report run's exported raw data ([`super::report_export`]) — is composed the one way.
pub(super) fn joined(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim().trim_matches('/'))
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join("/")
}

/// The files `declaration` names out of `produced`, each with the path it is STORED under
/// at the destination.
///
/// The patterns are matched under the declaration's `base-directory` when it names one —
/// "CodeBuild … determine[s] which files and subdirectories to include" from there, and
/// the directory itself is not part of the artifact, so the stored path is relative to it —
/// and `discard-paths` stores every matched file at the root of the artifact under its own
/// file name instead. A pattern that names a DIRECTORY of the tree takes every file under
/// it, which is what `**/*` does for the whole tree. A file one of the declaration's
/// `exclude-paths` patterns matches is left out of the artifact, whatever `files` named.
#[must_use]
pub fn declared_files(
    declaration: &ArtifactDeclaration,
    produced: &[(String, String)],
) -> Vec<(String, String)> {
    selection(declaration, produced)
        .into_iter()
        .map(|(_, stored, contents)| (stored.to_string(), contents.to_string()))
        .collect()
}

/// The same files [`declared_files`] names out of `produced`, each with the path it was
/// PRODUCED at in the working tree rather than the path it is stored under at a destination.
///
/// What a selection stores a file under is where the destination keeps it, which a
/// `base-directory` and `discard-paths` shorten; where the file itself IS in the build's
/// working tree is the path the build produced it at, which is what a reader of the file
/// reports as the file it read ([`super::build_reports`]).
#[must_use]
pub fn declared_files_at_source(
    declaration: &ArtifactDeclaration,
    produced: &[(String, String)],
) -> Vec<(String, String)> {
    selection(declaration, produced)
        .into_iter()
        .map(|(path, _, contents)| (path.to_string(), contents.to_string()))
        .collect()
}

/// The files `declaration` names out of `produced`, each as the path it was produced at, the
/// path it is stored under at the destination and its contents.
///
/// A file is named by the declaration when one of its `files` patterns matches it and NONE of
/// its `exclude-paths` patterns does: the two members are matched against the same path — the
/// one relative to the `base-directory`, resolved before anything is flattened — so an
/// excluded file is no part of the artifact however `discard-paths` would have stored it.
fn selection<'a>(
    declaration: &ArtifactDeclaration,
    produced: &'a [(String, String)],
) -> Vec<(&'a str, &'a str, &'a str)> {
    let Some(named) = PathPatterns::of(&declaration.files) else {
        return Vec::new();
    };
    let Some(excluded) = PathPatterns::of(&declaration.exclude_paths) else {
        return Vec::new();
    };
    let base = declaration.base_directory.as_deref().unwrap_or_default();
    let mut selected: Vec<(&'a str, &'a str, &'a str)> = Vec::new();
    for (path, contents) in produced {
        // Under the base directory, the path the patterns are matched against — and the
        // path the file is stored under — is relative to it.
        let relative = if base.is_empty() {
            path.as_str()
        } else {
            match path.strip_prefix(&format!("{base}/")) {
                Some(relative) => relative,
                None => continue,
            }
        };
        if !named.matches(relative) || excluded.matches(relative) {
            continue;
        }
        let stored = if declaration.discard_paths {
            relative.rsplit_once('/').map_or(relative, |(_, name)| name)
        } else {
            relative
        };
        selected.push((path.as_str(), stored, contents.as_str()));
    }
    selected
}

/// One list of a buildspec's artifact PATH PATTERNS, as the question "does this path match
/// any of them" — the reading both `files` and `exclude-paths` are matched by.
struct PathPatterns {
    /// The patterns as globs.
    globs: ::globset::GlobSet,
    /// The same patterns as the DIRECTORIES they may name: a pattern that names a directory
    /// of the tree covers every file under it, which is what `**/*` does for the whole tree.
    directories: Vec<String>,
}

impl PathPatterns {
    /// Read `patterns`, or `None` where the set could not be built at all — a pattern this
    /// matcher could not compile is left out of it, exactly as it was before.
    fn of(patterns: &[String]) -> Option<Self> {
        let mut matchers = ::globset::GlobSetBuilder::new();
        let mut directories: Vec<String> = Vec::new();
        for pattern in patterns {
            let pattern = pattern.trim().trim_start_matches("./");
            if pattern.is_empty() {
                continue;
            }
            if let Ok(glob) = ::globset::GlobBuilder::new(pattern)
                // `*` is one path segment's worth and `**` crosses segments, which is what
                // makes `**/*` the whole tree and `dist/*` one directory of it.
                .literal_separator(true)
                .build()
            {
                matchers.add(glob);
            }
            directories.push(pattern.trim_end_matches('/').to_string());
        }
        Some(Self {
            globs: matchers.build().ok()?,
            directories,
        })
    }

    /// Whether `relative` is one of the paths these patterns name.
    fn matches(&self, relative: &str) -> bool {
        self.globs.is_match(relative)
            || self
                .directories
                .iter()
                .any(|directory| relative.starts_with(&format!("{directory}/")))
    }
}

/// What putting a build's output at its destination answered.
#[derive(Debug, Clone)]
pub enum ArtifactUpload {
    /// The objects are at the destination, and this is what the build reports about them.
    Uploaded(BuildArtifacts),
    /// Nothing was put anywhere, and this is what the `UPLOAD_ARTIFACTS` phase reports.
    Refused(PhaseContext),
}

/// Put the files `declared` names at `destination`, through this emulator's own object
/// store, and answer what the build reports about it.
///
/// `declared` is `None` for a build whose buildspec declares no `artifacts` section at
/// all, which is a different client error from one whose declared paths matched nothing.
///
/// `identity` is as WHOM the build puts its output there — the role it runs as and the session
/// it acts in — and the write of every object this upload is made of is authorized against the
/// permissions in force on that role BEFORE anything is put anywhere ([`withheld_upload`]): an
/// object those documents withhold is one the store would refuse, so the upload puts nothing
/// and the phase reports that refusal. `None` for a build that names no role, which withholds
/// nothing.
///
/// A destination the PIPELINE manages is the one exception: a pipeline's Build action
/// produces its output artifact whatever its project builds, so a buildspec that declares no
/// `artifacts` section at all puts the EMPTY artifact there — the actions after it read an
/// archive carrying nothing — rather than failing the build. A buildspec that DOES declare a
/// section names files it meant to produce, so paths that matched nothing are the client
/// error they are at any destination.
///
/// `target` is where the objects go and the KMS key they are sealed under
/// ([`UploadTarget`]).
pub async fn upload(
    callback: &EmbeddedEmulator,
    region: &str,
    target: UploadTarget<'_>,
    reported: &BuildArtifacts,
    declared: Option<&ArtifactDeclaration>,
    produced: &[(String, String)],
    identity: Option<&UploadIdentity>,
) -> ArtifactUpload {
    let UploadTarget {
        destination,
        sealed_under,
    } = target;
    let files = declared.map_or_else(Vec::new, |declaration| {
        declared_files(declaration, produced)
    });
    if files.is_empty() && !(destination.pipeline_managed && declared.is_none()) {
        // Either the buildspec declared no section at all, the section named no path, or
        // the paths it named matched nothing the build produced: CodeBuild states the
        // first two the same way and the last one separately.
        let message = if declared.is_none_or(|declaration| declaration.files.is_empty()) {
            NO_ARTIFACT_FILES_MESSAGE
        } else {
            NO_MATCHING_ARTIFACT_PATHS_MESSAGE
        };
        return ArtifactUpload::Refused(client_error(message));
    }
    let client = upload_client(callback, region, identity);
    // The objects this upload is made of: one per file for the packaging that produces a
    // folder, and the single archive for the one that produces a ZIP file.
    let objects: Vec<(String, Vec<u8>)> = if destination.zipped {
        let Some(archive) = source_archive::packed(&files) else {
            return ArtifactUpload::Refused(client_error(&not_uploaded_message(&destination.key)));
        };
        vec![(destination.key.clone(), archive)]
    } else {
        files
            .iter()
            .map(|(path, contents)| {
                (
                    joined(&[&destination.key, path]),
                    contents.as_bytes().to_vec(),
                )
            })
            .collect()
    };
    // WHETHER the build may put these objects there at all is decided before the first of
    // them is written, so an upload the permissions in force withhold leaves the destination
    // exactly as it was rather than half of this artifact.
    if let Some(identity) = identity {
        let keys: Vec<&str> = objects.iter().map(|(key, _)| key.as_str()).collect();
        if let Some(context) =
            withheld_object_writes(callback, region, &destination.bucket, &keys, identity).await
        {
            return ArtifactUpload::Refused(context);
        }
    }
    let mut digested: Vec<u8> = Vec::new();
    for (key, bytes) in &objects {
        digested.extend_from_slice(bytes);
        let mut writing = client
            .put_object()
            .bucket(&destination.bucket)
            .key(key)
            .body(::aws_sdk_s3::primitives::ByteStream::from(bytes.clone()));
        // The object is SEALED under the build's own key unless this destination opted out:
        // the key reference travels as the build states it, and the store is what resolves it
        // to the key the object records (see this module's header).
        if let Some(key_reference) = sealed_under {
            writing = writing
                .server_side_encryption(::aws_sdk_s3::types::ServerSideEncryption::AwsKms)
                .ssekms_key_id(key_reference);
        }
        let put = writing.send().await;
        if let Err(error) = put {
            ::tracing::warn!(
                bucket = %destination.bucket,
                %key,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a build's artifact object was not taken by the emulator's Amazon S3"
            );
            return ArtifactUpload::Refused(client_error(&not_uploaded_message(key)));
        }
    }
    ArtifactUpload::Uploaded(BuildArtifacts {
        location: Some(destination.location()),
        // Stated only for the packaging AWS documents them for: a folder of objects has no
        // one artifact to hash, so neither checksum is reported for it.
        md5sum: destination.zipped.then(|| md5_of(&digested)),
        sha256sum: destination.zipped.then(|| sha256_of(&digested)),
        ..reported.clone()
    })
}

/// `Some(context)` when the permissions in force on `identity`'s role do NOT let the build put
/// one of the objects `keys` in `bucket` — the context the `UPLOAD_ARTIFACTS` phase then
/// carries — and `None` when they withhold none of them.
///
/// The decision is the one every call made FOR a build goes through
/// ([`super::build_tools::withholds`]), asked of each object's own ARN — the resource an
/// object write is granted on — and decided against the role's identity-based documents
/// TOGETHER with the destination bucket's own policy, because within one account either of
/// them can allow the write and an explicit deny in either refuses it. A role this emulator
/// knows nothing about, and a bucket carrying no policy, withhold nothing: a build's service
/// role is routinely provisioned out of band, so refusing on evidence this emulator does not
/// have would deny an upload AWS performs.
/// `pub(super)`: the raw data a report run EXPORTS is put in a bucket by the same build, as
/// the same role, under the same action ([`super::report_export`]), so one decision serves
/// both.
pub(super) async fn withheld_object_writes(
    callback: &EmbeddedEmulator,
    region: &str,
    bucket: &str,
    keys: &[&str],
    identity: &UploadIdentity,
) -> Option<PhaseContext> {
    // The bucket's own policy is read ONCE, through the service that holds it: one upload
    // decides every object it writes against the same document.
    let shared =
        ::service_common::s3_object_authorization::bucket_policy_document(callback, region, bucket)
            .await
            .map(|document| {
                ::service_common::iam_authorization::PreparedDocument::read(&document)
            });
    // As whom, and for which build, each of these writes is authorized: composed ONCE for
    // the same reason the document is read once — every object of one upload is written by
    // the same build of the same project.
    let as_whom = super::build_tools::BuildPrincipal {
        role_arn: &identity.role_arn,
        principal: &identity.principal,
        project_arn: &identity.project_arn,
    };
    for key in keys {
        let object_arn = format!("arn:aws:s3:::{bucket}/{key}");
        let Some(withheld) = super::build_tools::withholds(
            callback,
            region,
            &as_whom,
            ARTIFACT_WRITE_ACTION,
            &object_arn,
            shared.as_ref(),
        )
        .await
        else {
            continue;
        };
        let refusal = ::service_common::iam_authorization::not_authorized_by_identity_policy(
            &identity.principal,
            ARTIFACT_WRITE_ACTION,
            &object_arn,
            &withheld.reason(ARTIFACT_WRITE_ACTION),
        );
        return Some(client_error(&denied_message(&refusal)));
    }
    None
}

/// The MD5 hash of the artifact's bytes, as hexadecimal.
fn md5_of(bytes: &[u8]) -> String {
    use ::md5::Digest;
    ::hex::encode(::md5::Md5::digest(bytes))
}

/// The SHA-256 hash of the artifact's bytes, as hexadecimal.
fn sha256_of(bytes: &[u8]) -> String {
    use ::sha2::Digest;
    ::hex::encode(::sha2::Sha256::digest(bytes))
}

/// A phase context carrying CodeBuild's client-error classification and `message`.
///
/// `pub(super)`: the step that exports a report run's raw data reports what it could not do
/// the same way ([`super::report_export`]).
pub(super) fn client_error(message: &str) -> PhaseContext {
    PhaseContext {
        status_code: Some(CLIENT_ERROR.to_string()),
        message: Some(message.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Artifacts of the type that stores build output in a bucket, as a row describes them.
    fn artifacts(
        location: &str,
        path: Option<&str>,
        namespace: Option<&str>,
        name: Option<&str>,
        packaging: Option<&str>,
    ) -> ProjectArtifacts {
        ProjectArtifacts {
            r#type: ARTIFACTS_TYPE_S3.to_string(),
            location: Some(location.to_string()),
            path: path.map(str::to_string),
            namespace_type: namespace.map(str::to_string),
            name: name.map(str::to_string),
            packaging: packaging.map(str::to_string),
            ..ProjectArtifacts::default()
        }
    }

    /// The id of the build the rows below compose a destination for: the
    /// `<projectName>:<uuid>` pair this service mints for every build
    /// ([`super::super::build_uuid`]), whose uuid half identifies the build itself.
    const BUILD_ID: &str = "a-project:11111111-2222-3333-4444-555555555555";

    /// The half of [`BUILD_ID`] that names the build itself, which is the segment a
    /// destination asking for the build's namespace composes through.
    const BUILD_UUID: &str = "11111111-2222-3333-4444-555555555555";

    /// RULE: an artifact's key is the destination's `path`, namespace and `name` composed
    /// in that order under the bucket its `location` names, with the parts that name
    /// nothing left out; the namespace a destination asks the build for is the build's own
    /// half of its id, never the project half it also carries. A destination is resolved for
    /// the type that stores build output in a bucket and for the one a PIPELINE manages — the
    /// object it hands the build when it starts it — and for nothing else.
    ///
    /// The rows differ along what the rule generalises over: which of the three parts the
    /// destination states, whether the location carries a prefix, which namespace type it
    /// asks for, the name that names the bucket's own root, and which artifacts type names
    /// the destination.
    #[test]
    fn an_artifacts_key_is_its_destination_composed() {
        /// One row: the case, the destination's artifacts, and the bucket, key, packaging
        /// and pipeline-managed answer it resolves to.
        type Row = (
            &'static str,
            ProjectArtifacts,
            Option<(&'static str, &'static str, bool, bool)>,
        );
        let rows: Vec<Row> = vec![
            (
                "a path, a name and no namespace",
                artifacts("out-bucket", Some("out"), None, Some("build"), None),
                Some(("out-bucket", "out/build", false, false)),
            ),
            (
                "the bucket alone",
                artifacts("out-bucket", None, None, None, None),
                Some(("out-bucket", "", false, false)),
            ),
            (
                "a prefix written behind the bucket name",
                artifacts("out-bucket/team", Some("out"), None, Some("build"), None),
                Some(("out-bucket", "team/out/build", false, false)),
            ),
            (
                "the build id in the namespace, which is the build's uuid alone",
                artifacts(
                    "out-bucket",
                    Some("MyArtifacts"),
                    Some(NAMESPACE_TYPE_BUILD_ID),
                    Some("MyArtifact.zip"),
                    Some(PACKAGING_ZIP),
                ),
                Some((
                    "out-bucket",
                    "MyArtifacts/11111111-2222-3333-4444-555555555555/MyArtifact.zip",
                    true,
                    false,
                )),
            ),
            (
                "the build id in the namespace, under nothing else",
                artifacts(
                    "out-bucket",
                    None,
                    Some(NAMESPACE_TYPE_BUILD_ID),
                    None,
                    None,
                ),
                Some(("out-bucket", BUILD_UUID, false, false)),
            ),
            (
                "a namespace type that includes nothing",
                artifacts("out-bucket", None, Some("NONE"), Some("build"), None),
                Some(("out-bucket", "build", false, false)),
            ),
            (
                "a name that is the bucket's own root",
                artifacts("out-bucket", None, None, Some(NAME_AT_THE_ROOT), None),
                Some(("out-bucket", "", false, false)),
            ),
            (
                "the object a pipeline manages, as it hands it to the build",
                ProjectArtifacts {
                    r#type: ARTIFACTS_TYPE_CODEPIPELINE.to_string(),
                    location: Some("pipeline-bucket".to_string()),
                    path: Some("pipe/line".to_string()),
                    name: Some("BuildOutput".to_string()),
                    namespace_type: Some("NONE".to_string()),
                    packaging: Some(PACKAGING_ZIP.to_string()),
                    ..ProjectArtifacts::default()
                },
                Some((
                    "pipeline-bucket",
                    "pipe/line/BuildOutput",
                    true,
                    true,
                )),
            ),
            (
                "artifacts CodePipeline manages that name no object",
                ProjectArtifacts {
                    r#type: ARTIFACTS_TYPE_CODEPIPELINE.to_string(),
                    location: None,
                    ..ProjectArtifacts::default()
                },
                None,
            ),
            (
                "artifacts of a type that names no destination",
                ProjectArtifacts {
                    r#type: "NO_ARTIFACTS".to_string(),
                    location: Some("out-bucket".to_string()),
                    ..ProjectArtifacts::default()
                },
                None,
            ),
            (
                "artifacts bound for a bucket that name none",
                ProjectArtifacts {
                    r#type: ARTIFACTS_TYPE_S3.to_string(),
                    location: None,
                    ..ProjectArtifacts::default()
                },
                None,
            ),
        ];
        for (case, artifacts, expected) in rows {
            let destination = destination_of(&artifacts, BUILD_ID);
            let read = destination
                .as_ref()
                .map(|destination| {
                    (
                        destination.bucket.as_str(),
                        destination.key.as_str(),
                        destination.zipped,
                        destination.pipeline_managed,
                    )
                });
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: a destination that asked for the buildspec to name its artifact composes its
    /// object under the name that buildspec's own artifacts section declares, in place of the
    /// name it was configured with; every other destination — one that did not ask, and one
    /// whose buildspec declares no name for it — composes its object under the configured name,
    /// and the `path` and namespace around the name are untouched either way.
    ///
    /// The rows differ along what the rule generalises over: whether the flag is set, whether
    /// the buildspec declares a name, what that name is made of (one segment, a nested prefix,
    /// a name already resolved from a variable), whether the destination carries a configured
    /// name at all, and the members composed around it.
    #[test]
    fn a_flagged_destination_is_named_by_its_buildspec() {
        /// One row: the case, the flag, the configured name, the name the buildspec declares,
        /// and the key the destination then composes.
        type Row = (
            &'static str,
            Option<bool>,
            Option<&'static str>,
            Option<&'static str>,
            &'static str,
        );
        let rows: Vec<Row> = vec![
            (
                "the flag set and a name declared",
                Some(true),
                Some("configured-name"),
                Some("renamed"),
                "out/renamed",
            ),
            (
                // The documented per-build folder: the declared name is a whole prefix, and
                // every segment of it is part of the key.
                "a declared name of several segments",
                Some(true),
                Some("configured-name"),
                Some("renamed/42/output"),
                "out/renamed/42/output",
            ),
            (
                "the flag set but no name declared",
                Some(true),
                Some("configured-name"),
                None,
                "out/configured-name",
            ),
            (
                "a name declared but the flag left off",
                Some(false),
                Some("configured-name"),
                Some("renamed"),
                "out/configured-name",
            ),
            (
                "a name declared but no flag at all",
                None,
                Some("configured-name"),
                Some("renamed"),
                "out/configured-name",
            ),
            (
                // Nothing configured the destination with a name, so the declared one is the
                // only name the artifact has.
                "the flag set on a destination that carries no name",
                Some(true),
                None,
                Some("renamed/7/output"),
                "out/renamed/7/output",
            ),
            (
                "no flag and no declaration at all",
                None,
                Some("configured-name"),
                None,
                "out/configured-name",
            ),
        ];
        for (case, flag, configured, declared, key) in rows {
            let destination = ProjectArtifacts {
                override_artifact_name: flag,
                ..artifacts("out-bucket", Some("out"), None, configured, None)
            };
            let declaration = declared.map(|name| ArtifactDeclaration {
                files: vec!["out.txt".to_string()],
                name: Some(name.to_string()),
                ..ArtifactDeclaration::default()
            });
            let named = named_as_declared(&destination, declaration.as_ref());
            let composed = destination_of(&named, BUILD_ID)
                .map(|destination| destination.key)
                .unwrap_or_default();
            assert_eq!(
                composed, key,
                "case {case:?}: expected the key {key:?}, got {composed:?}"
            );
            // Nothing but the name is taken from the buildspec: the destination the build
            // runs with keeps every other member it was configured with.
            assert_eq!(
                (
                    named.r#type.as_str(),
                    named.location.as_deref(),
                    named.path.as_deref(),
                    named.override_artifact_name,
                ),
                (
                    destination.r#type.as_str(),
                    destination.location.as_deref(),
                    destination.path.as_deref(),
                    destination.override_artifact_name,
                ),
                "case {case:?}: only the artifact's name may be overridden, got {named:?}"
            );
        }
    }

    /// RULE: the files an artifact is made of are the ones the declaration's patterns name,
    /// stored under the path they were produced at — relative to a `base-directory` when
    /// one is declared, and at the artifact's root when `discard-paths` asks for it.
    ///
    /// The rows differ along what the rule generalises over: an exact path, a pattern
    /// inside one directory, a pattern across directories, a base directory, discarded
    /// paths, a directory named on its own, and patterns that match nothing.
    #[test]
    fn an_artifact_is_made_of_the_files_its_declaration_names() {
        let produced: Vec<(String, String)> = [
            ("dist/app.js", "APP"),
            ("dist/inner/app.css", "CSS"),
            ("out.txt", "ROOT"),
        ]
        .into_iter()
        .map(|(path, contents)| (path.to_string(), contents.to_string()))
        .collect();

        /// One row: the case, the declaration, and the files it selects.
        type Row = (
            &'static str,
            ArtifactDeclaration,
            Vec<(&'static str, &'static str)>,
        );
        let rows: Vec<Row> = vec![
            (
                "one exact path",
                ArtifactDeclaration {
                    files: vec!["out.txt".to_string()],
                    ..ArtifactDeclaration::default()
                },
                vec![("out.txt", "ROOT")],
            ),
            (
                "one directory's files",
                ArtifactDeclaration {
                    files: vec!["dist/*".to_string()],
                    ..ArtifactDeclaration::default()
                },
                vec![("dist/app.js", "APP")],
            ),
            (
                "every file of the tree",
                ArtifactDeclaration {
                    files: vec!["**/*".to_string()],
                    ..ArtifactDeclaration::default()
                },
                vec![
                    ("dist/app.js", "APP"),
                    ("dist/inner/app.css", "CSS"),
                    ("out.txt", "ROOT"),
                ],
            ),
            (
                "a directory named on its own",
                ArtifactDeclaration {
                    files: vec!["dist".to_string()],
                    ..ArtifactDeclaration::default()
                },
                vec![("dist/app.js", "APP"), ("dist/inner/app.css", "CSS")],
            ),
            (
                "under a base directory",
                ArtifactDeclaration {
                    files: vec!["**/*".to_string()],
                    base_directory: Some("dist".to_string()),
                    ..ArtifactDeclaration::default()
                },
                vec![("app.js", "APP"), ("inner/app.css", "CSS")],
            ),
            (
                "with the paths discarded",
                ArtifactDeclaration {
                    files: vec!["**/*".to_string()],
                    discard_paths: true,
                    ..ArtifactDeclaration::default()
                },
                vec![("app.js", "APP"), ("app.css", "CSS"), ("out.txt", "ROOT")],
            ),
            (
                "a pattern that matches nothing produced",
                ArtifactDeclaration {
                    files: vec!["never-written.txt".to_string()],
                    ..ArtifactDeclaration::default()
                },
                vec![],
            ),
            (
                "no pattern at all",
                ArtifactDeclaration::default(),
                vec![],
            ),
        ];
        for (case, declaration, expected) in rows {
            let selected = declared_files(&declaration, &produced);
            let read: Vec<(&str, &str)> = selected
                .iter()
                .map(|(path, contents)| (path.as_str(), contents.as_str()))
                .collect();
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}
