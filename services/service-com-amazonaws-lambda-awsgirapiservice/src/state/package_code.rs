// SPDX-License-Identifier: CC0-1.0

//! How a request names a function's deployment package, and what package types admit.

use super::*;

/// Where the code of a function came from.
///
/// `zip_bytes` holds the deployment package's own bytes whenever this emulator has them:
/// the ones a caller uploaded inline, and the ones Amazon S3 handed over for a package
/// named by an S3 location ([`super::s3_source`]). They are what `code_size` and
/// `code_sha256` are computed from; a container image is a reference this emulator does not
/// pull, and an S3 object nothing could be shown about holds no bytes either, so nothing is
/// reported for one that was not computed.
#[derive(Debug, Clone, Default)]
pub struct CodeRecord {
    /// The deployment package bytes, when the caller uploaded them inline or Amazon S3
    /// handed them over for the location the package names.
    pub zip_bytes: Option<Vec<u8>>,
    /// The S3 bucket holding the deployment package, when the caller named one.
    pub s3_bucket: Option<String>,
    /// The S3 key of the deployment package.
    pub s3_key: Option<String>,
    /// The S3 object version of the deployment package.
    pub s3_object_version: Option<String>,
    /// How the deployment package is stored, when the caller said: `COPY` (the default,
    /// "Uploads a copy of your deployment package to Lambda") or `REFERENCE` ("Lambda
    /// references the deployment package from the specified Amazon S3 bucket"). See
    /// [`S3_OBJECT_STORAGE_MODE_COPY`] and [`S3_OBJECT_STORAGE_MODE_REFERENCE`].
    pub s3_object_storage_mode: Option<String>,
    /// The ARN of the customer managed KMS key the .zip deployment package is encrypted
    /// with, when the caller named one; `FunctionCodeLocation$SourceKMSKeyArn` reports
    /// it back.
    pub source_kms_key_arn: Option<String>,
    /// The container image URI, for an `Image` package.
    pub image_uri: Option<String>,
    /// The manifest digest the Amazon ECR registry holds for [`Self::image_uri`], as the
    /// call that stored this package resolved it (see [`super::image_source`]). It is what
    /// `FunctionCodeLocation$ResolvedImageUri` pins the repository to, so the function
    /// reports the digest the registry minted for the image it runs. `None` when no
    /// registry could be asked, which is evidence of nothing.
    pub resolved_image_digest: Option<String>,
}

/// The `CodeSha256` a stored package reports: "The SHA256 hash of the function's
/// deployment package."
///
/// For a .zip package it is the digest of the bytes this emulator holds, base64-encoded as
/// the member documents. For a CONTAINER IMAGE the deployment package is the image, and
/// what identifies it is the manifest digest the registry minted for it (see
/// [`super::image_source`]), so the hash reported is that digest's own hexadecimal — the
/// value a client compares against `DescribeImages`. A package whose content this emulator
/// holds nothing for reports no hash at all rather than one of something else.
#[must_use]
pub fn reported_code_sha256(code: &CodeRecord) -> Option<String> {
    if let Some(bytes) = &code.zip_bytes {
        return Some(code_sha256(bytes));
    }
    let image_uri = code.image_uri.as_deref()?;
    match code
        .resolved_image_digest
        .as_deref()
        .and_then(|digest| digest.split_once(':'))
    {
        Some((_, hexadecimal)) => Some(hexadecimal.to_string()),
        // No registry could be asked for this package, so the content it is frozen to is
        // the reference itself.
        None => Some(image_code_sha256(image_uri)),
    }
}

/// The refusal AWS words for a container-image function a request asks to mount layers
/// on: a fixed sentence with no part taken from the request.
///
/// "A list of function layers to add to the function's EXECUTION ENVIRONMENT"
/// (`CreateFunction$Layers`) — a layer is unpacked into the environment Lambda builds
/// around a .zip package, and a container image brings its own whole filesystem, so there
/// is nowhere in it for one to be mounted.
pub const LAYERS_UNSUPPORTED_FOR_IMAGE_MESSAGE: &str =
    "Lambda layers are not supported for functions created with container images.";

impl CodeRecord {
    /// Whether this package is a container image.
    #[must_use]
    pub fn is_image(&self) -> bool {
        self.image_uri.is_some()
    }
}

/// The refusal an archive uploaded INLINE past the account's zipped-size limit gets, or
/// `None` for one inside it.
///
/// "`AccountLimit$CodeSizeZipped`: The maximum size of a deployment package when it's
/// uploaded directly to Lambda" ([`CODE_SIZE_ZIPPED_LIMIT`], reported to a caller by
/// `GetAccountSettings`) — so the ceiling is on the archive the request carried, and the
/// sentence states that limit and nothing of the request: every caller past it has the same
/// thing to do about it, which is to upload the package from Amazon S3 instead.
///
/// It is the quantity the limit is MEASURED on that decides where the refusal is answered: the
/// archive is too big to accept in ONE call, so this is a refusal on the request's size — a
/// `413 RequestEntityTooLargeException`, the status and the code every size refusal of this
/// service carries ([`crate::scaffolded::RequestEntityTooLargeException`]) — rather than a 400
/// about what the request would have stored. It is asked by each write that carries an archive
/// inline (`CreateFunction`, `UpdateFunctionCode`, `PublishLayerVersion`) before the package is
/// resolved or anything is stored, which is why a deployment package and a layer archive are
/// held to it through this ONE reading.
#[must_use]
pub fn direct_upload_size_refusal(zip_file: Option<&[u8]>) -> Option<String> {
    let length = i64::try_from(zip_file?.len()).unwrap_or(i64::MAX);
    (length > CODE_SIZE_ZIPPED_LIMIT)
        .then(|| format!("Zipped size must be smaller than {CODE_SIZE_ZIPPED_LIMIT} bytes"))
}

/// The members of a request that name a deployment package.
///
/// `CreateFunction` carries them on its `Code` member and `UpdateFunctionCode` carries
/// them on the request itself, but they name the same package in the same forms, so both
/// resolve them through [`resolve_package_code`] rather than each deciding for itself
/// what a package may be.
#[derive(Debug, Default, Clone, Copy)]
pub struct PackageMembers<'a> {
    /// `ZipFile` — the deployment package bytes, uploaded inline.
    pub zip_file: Option<&'a [u8]>,
    /// `S3Bucket` — the bucket holding the deployment package.
    pub s3_bucket: Option<&'a str>,
    /// `S3Key` — the key of the deployment package.
    pub s3_key: Option<&'a str>,
    /// `S3ObjectVersion` — "For versioned objects, the version of the deployment package
    /// object to use."
    pub s3_object_version: Option<&'a str>,
    /// `S3ObjectStorageMode` — `COPY` or `REFERENCE`.
    pub s3_object_storage_mode: Option<&'a str>,
    /// `ImageUri` — the container image in the Amazon ECR registry.
    pub image_uri: Option<&'a str>,
    /// `SourceKMSKeyArn` — the customer managed key the .zip package is encrypted with.
    pub source_kms_key_arn: Option<&'a str>,
}

impl PackageMembers<'_> {
    /// Whether any member that LOCATES the archive in Amazon S3 was named: the bucket and the
    /// key, which identify the object, and the object version, which picks one of its
    /// revisions.
    ///
    /// These are the members that name WHERE the archive is, so they are the ones the inline
    /// bytes exclude: "you can specify either an Amazon S3 location, or upload a layer archive
    /// directly" (`LayerVersionContentInput`; `FunctionCode` states the same of a deployment
    /// package), and a request naming one of them beside `ZipFile` has named two archives
    /// ([`ZIP_FILE_WITH_OTHER_MEMBERS_MESSAGE`]). `S3ObjectStorageMode` is NOT one of them: it
    /// states HOW the archive is stored rather than where it is — "`COPY` (default) – Uploads a
    /// copy of your deployment package to Lambda" is exactly what an inline upload is — so it
    /// names no second archive and qualifies whichever one the request did name.
    #[must_use]
    pub fn names_s3_location(&self) -> bool {
        self.s3_bucket.is_some() || self.s3_key.is_some() || self.s3_object_version.is_some()
    }

    /// Whether any member that only an archive held in Amazon S3 has was named: its location
    /// ([`Self::names_s3_location`]) or how that object is stored.
    ///
    /// This is what says a request named an Amazon S3 SOURCE at all, so a request carrying one
    /// of these members without the two that identify the object is told which two the location
    /// needs ([`INCOMPLETE_S3_SOURCE_MESSAGE`], "required for uploading with S3 parameters")
    /// rather than that it named no source ([`NO_CODE_SOURCE_MESSAGE`]).
    #[must_use]
    pub fn names_s3_object(&self) -> bool {
        self.names_s3_location() || self.s3_object_storage_mode.is_some()
    }
}

/// How the call that names a package describes itself in a refusal: the verb Lambda puts
/// in `Please don't provide <Member> when <verb> a function with packageType <Type>.`
///
/// A package member the function's package type does not use is refused the same way by
/// whichever write named it, so the only part that differs between the two is this word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageCall {
    /// `CreateFunction`, which names the package of a function it is creating.
    Creating,
    /// `UpdateFunctionCode`, which names a new package for a function that exists.
    Updating,
}

impl PackageCall {
    /// The verb this call reads as in a package refusal.
    fn verb(self) -> &'static str {
        match self {
            Self::Creating => "creating",
            Self::Updating => "updating",
        }
    }
}

/// The refusal a request that names NO deployment package at all gets: AWS's fixed sentence
/// for a .zip function whose write states neither the inline bytes nor an Amazon S3 location.
///
/// Wholly fixed text with no variable part — it names neither the member, nor the package type,
/// nor the call — because what the caller has to do about it is the same either way: name a
/// source for the code. A layer version's `Content` is a .zip archive named over the same
/// members ([`INCOMPLETE_S3_SOURCE_MESSAGE`]), so the publish of one states this sentence from
/// here as well.
pub const NO_CODE_SOURCE_MESSAGE: &str = "Please provide a source for function code.";

/// The refusal a request that names SOME of the Amazon S3 location's members and not the two
/// that identify an object gets.
///
/// "Enter the Amazon S3 bucket and key of the code .zip file location" (`FunctionCode`): a
/// package named in Amazon S3 is identified by the bucket AND the key, and the rest of the
/// members — the object version and how the package is stored — only qualify that object. So a
/// request carrying any S3 member while leaving either of the two out HAS named a source, just
/// not a whole one, and is told which two the location needs rather than that it named no source
/// at all ([`NO_CODE_SOURCE_MESSAGE`], which is the refusal of a request that named nothing).
///
/// Wholly fixed text: the caller sent the members, so naming them back adds nothing, and the two
/// it has to send are the same two whichever of them it left out.
///
/// Every write that names an archive held in Amazon S3 states it: a function's deployment package
/// (`FunctionCode`, and `UpdateFunctionCode`'s own members) and a layer version's `Content`
/// (`LayerVersionContentInput`), which carry the same location members and are refused by the same
/// sentences — the recorded refusal of a `Content` naming the inline bytes beside a location words
/// the rest as "other FunctionCode parameters" ([`ZIP_FILE_WITH_OTHER_MEMBERS_MESSAGE`]).
pub const INCOMPLETE_S3_SOURCE_MESSAGE: &str =
    "S3 Bucket and Key are required for uploading with S3 parameters.";

/// The refusal a request that names the inline bytes AND another package member gets.
///
/// "You can specify either an Amazon S3 location, or upload a layer archive directly"
/// (`LayerVersionContentInput`; `FunctionCode` states the same of a deployment package), so
/// the inline bytes name a WHOLE package and anything else named beside them names a second
/// one. The sentence is fixed text naming the member that was honoured, and carries nothing
/// of the request.
///
/// Recorded behaviour: corpus `simparity-wire-aws-v1`, fixture
/// `lambda-lls-s3-source-publish-mistakes-then-valid-publish`, step `task#7`, where a
/// `PublishLayerVersion` whose `Content` names both is answered
/// `400 InvalidParameterValueException` with `message` exactly this — worded for
/// "FunctionCode parameters" even for a layer's content, which is why both writes state it
/// from here.
pub const ZIP_FILE_WITH_OTHER_MEMBERS_MESSAGE: &str =
    "Please do not provide other FunctionCode parameters when providing a ZipFile.";

/// The refusal a request that names a member the function's package type does not use
/// gets: `The <Member> parameter is not supported for functions created with <packaging>.`
///
/// Fixed text around the MEMBER the request named, with the packaging the function's own
/// `PackageType` is: a container-image function is "created with container images" and a
/// .zip one "created with deployment packages". Nothing else of the request is carried.
///
/// The members this stands for are the ones each packaging has no use for: the managed
/// `Runtime` and `Handler` of a function that brings its own image ("You do not need to
/// specify the handler and runtime properties" for a container image, and "Specifying a
/// runtime results in an error if you're deploying a function using a container image"),
/// and the `ImageConfig` overrides of one that has no image to override ("Configuration
/// values that override the container image Dockerfile settings").
///
/// Recorded behaviour: corpus `simparity-wire-aws-v1`, fixtures
/// `lambda-container-image-handler-and-runtime-rejected`, where a `CreateFunction` naming
/// `Handler` on a container-image package is answered `400
/// InvalidParameterValueException` with this sentence, and
/// `lambda-create-function-imageconfig-on-zip-package-rejected`, step `task#4`, where a
/// `CreateFunction` carrying `ImageConfig` with a .zip package is answered the same
/// sentence for the other packaging, and no function created. The sentence states what the
/// FUNCTION is rather than what the call is, so every write that accepts these members
/// states it from here.
#[must_use]
pub fn unsupported_package_member_message(member: &str, package_type: &str) -> String {
    let packaging = if package_type == PACKAGE_TYPE_IMAGE {
        "container images"
    } else {
        "deployment packages"
    };
    format!("The {member} parameter is not supported for functions created with {packaging}.")
}

/// The refusal for a package member the function's package type does not use.
///
/// Fixed text around two names the request and the record already carry: the member that
/// was provided and the package type it does not belong to.
fn unexpected_package_member(call: PackageCall, member: &str, package_type: &str) -> String {
    format!(
        "Please don't provide {member} when {verb} a function with packageType {package_type}.",
        verb = call.verb()
    )
}

/// The refusal for the package member the function's package type requires and the
/// request left out.
fn missing_package_member(call: PackageCall, member: &str, package_type: &str) -> String {
    format!(
        "Please provide {member} when {verb} a function with packageType {package_type}.",
        verb = call.verb()
    )
}

/// The refusal a request that left out a member its function's packaging REQUIRES gets, where that
/// member is one of the MANAGED ones a .zip function carries rather than part of the package
/// location itself: "you must also specify the handler and runtime properties" for such a package
/// (`CreateFunction`), so the request is short of a required value.
///
/// `member` is the member as this service's validation messages spell one — the member name with
/// its first letter lowered, the way every other clause of that family quotes a path ("Value '128'
/// at 'memorySize' …") — and it is the only variable part: the request supplied no value for the
/// member, so there is none to quote back.
///
/// Recorded behaviour: corpus `simparity-wire-aws-v1`, fixture
/// `lambda-create-function-missing-members-and-absent-network-refusals`, step `task#2`, where a
/// `CreateFunction` with a .zip package and no `Runtime` is answered `400` with `message` exactly
/// this.
#[must_use]
pub fn required_member_message(member: &str) -> String {
    format!("Value '{member}' is required, none supplied")
}

/// The refusal a .zip create that named a runtime and NO handler gets: that both of the managed
/// members such a package needs are mandatory for it.
///
/// Fixed text, naming neither the member left out nor anything else of the request: a request that
/// states one of the pair and not the other is told the pair is mandatory, while one that states
/// no `Runtime` at all is short of a required value and told so
/// ([`required_member_message`]) — two different sentences for the two different requests, which
/// is what the recording shows.
///
/// Recorded behaviour: the same fixture as [`required_member_message`], step `task#4`, where a
/// `CreateFunction` with a .zip package, a `Runtime` and no `Handler` is answered `400` with
/// `message` exactly this.
pub const RUNTIME_AND_HANDLER_MANDATORY_MESSAGE: &str =
    "Runtime and Handler are mandatory parameters for functions created with deployment packages.";

/// The refusal a CREATE that states `PackageType` `Image` and names no `ImageUri` gets:
/// AWS's fixed sentence for the member such a request is REQUIRED to carry.
///
/// "If the function's package type is Image, then you must specify the code package in
/// ImageUri as the URI of a container image in the Amazon ECR registry": on a create the
/// caller states the package type in the same request, so `ImageUri` is a member of that
/// request that it must carry, and the sentence states the requirement on its own — it names
/// neither the call nor the type nor anything else the request carried, because what the
/// caller has to do about it is the same whatever else it named.
pub const IMAGE_URI_REQUIRED_MESSAGE: &str = "ImageUri is required.";

/// The [`CodeRecord`] `package_type` admits for `members`, or the message of the refusal.
///
/// The model states the rule on both operations: "If the function's package type is
/// Image, then you must specify the code package in ImageUri as the URI of a container
/// image in the Amazon ECR registry. If the function's package type is Zip, then you must
/// specify the deployment package as a .zip file archive. Enter the Amazon S3 bucket and
/// key of the code .zip file location. You can also provide the function code inline
/// using the ZipFile field."
///
/// A member the package type does not use, and the one it requires and the request left
/// out, are each refused by naming that member, the call's verb and the package type —
/// see [`unexpected_package_member`] and [`missing_package_member`].
pub fn resolve_package_code(
    package_type: &str,
    call: PackageCall,
    members: PackageMembers<'_>,
) -> Result<CodeRecord, String> {
    if package_type == PACKAGE_TYPE_IMAGE {
        // The member that package type REQUIRES is judged first, so a request short of it is
        // told what it has to provide rather than what it may not: a container-image function
        // is named by its `ImageUri`, and a request that names none names no package at all,
        // whatever else it brought. On a CREATE the caller states `PackageType` in the same
        // request, so this is a required member of that request and AWS states the
        // requirement on its own ([`IMAGE_URI_REQUIRED_MESSAGE`]). On an UPDATE the package
        // type is the stored FUNCTION's — the request names none — so such a request is
        // reported short of the member that function's packaging requires, naming the call and
        // the type (recorded behaviour: the `UpdateFunctionCode` of a container-image function
        // carrying `ZipFile` is answered that missing-`ImageUri` sentence).
        let Some(image_uri) = members.image_uri else {
            return Err(match call {
                PackageCall::Creating => IMAGE_URI_REQUIRED_MESSAGE.to_string(),
                PackageCall::Updating => missing_package_member(call, "ImageUri", package_type),
            });
        };
        // The package type is named and so is its own member, so anything NAMED BESIDE it
        // names a second package the type does not use.
        if members.zip_file.is_some() {
            return Err(unexpected_package_member(call, "ZipFile", package_type));
        }
        if members.names_s3_object() {
            return Err(unexpected_package_member(call, "S3Bucket", package_type));
        }
        return Ok(CodeRecord {
            image_uri: Some(image_uri.to_string()),
            ..CodeRecord::default()
        });
    }

    // WHERE the package type came from decides what a request naming an `ImageUri` under the
    // .zip packaging is told, exactly as it does for the mirror-image case above. On an UPDATE the
    // package type is the stored FUNCTION's — the request names none — so the `ImageUri` is a
    // member that function's packaging has no use for, and the request is told to drop it. On a
    // CREATE the caller states the packaging in the same request, so an `ImageUri` beside no .zip
    // source of any kind means the request named NO source for the packaging it asked for, and it
    // is told to provide one (recorded behaviour: corpus `simparity-wire-aws-v1`, fixture
    // `lambda-create-function-missing-members-and-absent-network-refusals`, step `task#6`, where
    // such a create is answered [`NO_CODE_SOURCE_MESSAGE`]) — which is why the member is judged
    // after the source for that call and before it for this one.
    if members.image_uri.is_some() && call == PackageCall::Updating {
        return Err(unexpected_package_member(call, "ImageUri", package_type));
    }
    let resolved = match (members.zip_file, members.s3_bucket, members.s3_key) {
        // The inline bytes are a WHOLE package on their own, and the storage mode named beside
        // them is not a second one ([`PackageMembers::names_s3_location`]): a caller that uploads
        // directly and states how the package is stored has named one package, which is stored
        // with the mode it stated.
        (Some(zip_file), None, None) if !members.names_s3_location() => {
            // `AccountLimit$CodeSizeZipped` — "The maximum size of a deployment package when
            // it's uploaded directly to Lambda" — is the ceiling on these bytes, and a
            // package past it is refused on its SIZE rather than for what it would have
            // stored: that refusal is a `413` the caller acts on by sending less in one
            // call, so it is answered where every size refusal of this service is
            // ([`direct_upload_size_refusal`], asked by each write that carries an archive
            // inline before it resolves the package at all) and not from here.
            //
            // `AccountLimit$CodeSizeUnzipped` is the other ceiling the same package is
            // held to — "The maximum size of your function's code and layers when
            // they're extracted" ([`CODE_SIZE_UNZIPPED_LIMIT`]) — and it is measured on
            // what the archive EXPANDS to, which the stored length says nothing about: a
            // small archive whose entries declare more than the ceiling is a function
            // that could never run, so it is refused here and nothing is stored (see
            // [`super::archive`]).
            if is_over_the_unzipped_limit(Some(zip_file)) {
                return Err(unzipped_limit_message());
            }
            Ok(CodeRecord {
                zip_bytes: Some(zip_file.to_vec()),
                // What the caller said about HOW the package is stored, kept as stated: there
                // is no Amazon S3 object of the caller's behind an inline upload, so
                // `FunctionCodeLocation$ResolvedS3Object` reports none whichever mode it is
                // ([`super::FunctionRecord::code_location`], which reports the caller's object
                // only for a package that names one).
                s3_object_storage_mode: members.s3_object_storage_mode.map(str::to_string),
                source_kms_key_arn: members.source_kms_key_arn.map(str::to_string),
                ..CodeRecord::default()
            })
        }
        (None, Some(bucket), Some(key)) => Ok(CodeRecord {
            s3_bucket: Some(bucket.to_string()),
            s3_key: Some(key.to_string()),
            s3_object_version: members.s3_object_version.map(str::to_string),
            s3_object_storage_mode: members.s3_object_storage_mode.map(str::to_string),
            source_kms_key_arn: members.source_kms_key_arn.map(str::to_string),
            ..CodeRecord::default()
        }),
        // The inline bytes and the S3 object each name a whole package, so a request
        // carrying members of both names no single one
        // ([`ZIP_FILE_WITH_OTHER_MEMBERS_MESSAGE`]).
        (Some(_), _, _) => Err(ZIP_FILE_WITH_OTHER_MEMBERS_MESSAGE.to_string()),
        // An Amazon S3 location missing either of the two members that IDENTIFY the object did
        // name a source, so it is told which two it needs
        // ([`INCOMPLETE_S3_SOURCE_MESSAGE`]); a request that named no member of any form names
        // no package at all ([`NO_CODE_SOURCE_MESSAGE`]).
        _ if members.names_s3_object() => Err(INCOMPLETE_S3_SOURCE_MESSAGE.to_string()),
        _ => Err(NO_CODE_SOURCE_MESSAGE.to_string()),
    }?;
    if members.image_uri.is_some() {
        return Err(unexpected_package_member(call, "ImageUri", package_type));
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an archive uploaded inline is refused once it passes the account's zipped-size
    /// limit, in a sentence that states that limit and nothing of the request — and the limit
    /// itself is inside it.
    ///
    /// The rows span the size, at and around the published bound ([`CODE_SIZE_ZIPPED_LIMIT`],
    /// the figure `GetAccountSettings` reports as `AccountLimit$CodeSizeZipped`), plus the two
    /// sizes that carry no archive to measure. The sentence is written out, so a row cannot
    /// agree with the formatter that built it.
    #[test]
    fn an_inline_archive_is_refused_past_the_accounts_zipped_size_limit() {
        let limit = usize::try_from(CODE_SIZE_ZIPPED_LIMIT).expect("a positive limit");
        const REFUSED: &str = "Zipped size must be smaller than 52428800 bytes";
        // (case, the length of the inline archive, the sentence it is refused with)
        let cases: &[(&str, Option<usize>, Option<&str>)] = &[
            ("no inline archive at all", None, None),
            ("an empty inline archive", Some(0), None),
            ("a small archive", Some(1_024), None),
            ("one byte under the limit", Some(limit - 1), None),
            ("exactly the limit", Some(limit), None),
            ("one byte over the limit", Some(limit + 1), Some(REFUSED)),
            ("far over the limit", Some(limit + 4_096), Some(REFUSED)),
        ];
        for (case, length, expected) in cases {
            let archive = length.map(|length| vec![0u8; length]);
            let stated = direct_upload_size_refusal(archive.as_deref());
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
