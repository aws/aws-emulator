// SPDX-License-Identifier: CC0-1.0

//! Whether the service access role an ML output configuration carries may WRITE the Amazon S3
//! location that configuration points at.
//!
//! ## The rule this module implements
//!
//! An `MLOutputConfiguration` names the place ML output is stored and the role it is stored
//! UNDER: `MLOutputConfiguration$roleArn` is "the Amazon Resource Name (ARN) of the service
//! access role that is used to store the model artifacts", and
//! `CreateConfiguredAudienceModelRequest$outputConfig` states the requirement on such a role in
//! full — "the IAM Role must have s3:PutObject permission on the destination Amazon S3
//! location". So a configuration is accepted only where the permissions in force on that role
//! admit Amazon S3's own write of the objects under the destination it names, and one they do
//! not is refused with the modelled `AccessDeniedException` (HTTP 403), the error that reports
//! insufficient access, BEFORE anything is persisted — a location that can never receive output
//! is rejected at the call that assigns it rather than at the first job that tries to write.
//!
//! ## What establishes what
//!
//! TWO documents are in force on such a write — the role's own identity-based policies and the
//! destination bucket's own policy — and within one account IAM weighs them together, so both
//! are asked through the workspace's ONE reading of an Amazon S3 call made under a
//! caller-supplied role ([`::service_common::s3_object_authorization`]). Nothing here decides
//! either question itself: the role's documents are decided by the service that HOLDS them and
//! the bucket's by that crate's one evaluation of a policy document.
//!
//! Only what was ANSWERED refuses an assignment. A configuration naming no destination at all,
//! a destination that is no Amazon S3 location, a role this emulator's IAM holds nothing under,
//! a bucket with no policy and an emulator carrying no IAM to ask establish NOTHING, so the
//! assignment stands: such a service access role is routinely provisioned out of band, and
//! refusing on evidence this emulator does not have would deny a call AWS permits.
//!
//! ## The write that establishes it
//!
//! Establishing write access is not only a reading of documents: Clean Rooms ML PERFORMS the
//! write, storing one zero-byte check object under the location the configuration points at
//! ([`write_output_access_check`], over the workspace's one such write
//! [`::service_common::s3_access_check`]), so a location it accepted is a location it has written
//! to. That object is an ordinary object of the destination bucket — it is enumerated by a listing
//! of the bucket and read like any other — which is how the account sees that Clean Rooms ML
//! reached the location at all.
//!
//! Nothing here holds a store guard: every question is awaited.

use crate::ops::types::MLOutputConfiguration;

/// Amazon S3's own write of one object: the call storing ML output makes, and so the action a
/// configuration's authorization is decided for — the permission
/// `CreateConfiguredAudienceModelRequest$outputConfig` names ("the IAM Role must have
/// s3:PutObject permission on the destination Amazon S3 location").
pub const OUTPUT_WRITE_ACTION: &str = "s3:PutObject";

/// The partition an Amazon S3 ARN of the destination carries when the configuration's role ARN
/// names none this emulator can read.
const DEFAULT_PARTITION: &str = "aws";

/// The sentence Clean Rooms ML words for a role that may not write the output location a
/// configuration names: fixed text with the role ARN and the Amazon S3 URI the request carried,
/// each exactly as it spelled them.
#[must_use]
pub fn output_write_denied_message(role_arn: &str, s3_uri: &str) -> String {
    format!("Role {role_arn} does not have write access to S3 URI {s3_uri}.")
}

/// Why the output configuration `output` cannot be written under the role it carries, or `None`
/// when nothing established that it cannot (see the module docs).
///
/// Call it with NO store guard held — it awaits.
pub async fn withheld_output_write_access(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    output: &MLOutputConfiguration,
) -> Option<String> {
    // A configuration naming no destination points at no location, so there is no write to
    // decide; same for a value that names no Amazon S3 location this emulator can read, which
    // is read through the workspace's ONE reading of an `s3://` URI.
    let s3_uri = &output.destination.as_ref()?.s3_destination.s3_uri;
    let (bucket, prefix) = ::service_common::s3_uri::bucket_and_prefix(s3_uri)?;
    let document = ::service_common::s3_object_authorization::bucket_policy_document(
        ctx.callback(),
        region,
        &bucket,
    )
    .await;
    let withheld = ::service_common::s3_object_authorization::call_decision(
        ctx.callback(),
        region,
        &output.role_arn,
        // The spelling a bucket policy written to open a bucket to the SERVICE names the
        // writer by, beside the role's own ARN.
        &[super::role_authorization::SERVICE_PRINCIPAL.to_string()],
        document.as_deref(),
        OUTPUT_WRITE_ACTION,
        &output_objects_arn(&output.role_arn, &bucket, &prefix),
    )
    .await
    .is_some_and(|said| said != ::service_common::iam_authorization::Decision::Allowed);
    withheld.then(|| output_write_denied_message(&output.role_arn, s3_uri))
}

/// The name of the check object Clean Rooms ML stores under an ML output location to establish
/// that it can write there.
///
/// One object per location, directly under the path the location names, so the location an
/// assignment stored is one a write has reached — and an operator confirms that by listing the
/// destination, where the object stands like any other.
pub const OUTPUT_WRITE_CHECK_OBJECT: &str = "_CHECK";

/// The checksum algorithm the check write ASKS for, and so the one every later read of the check
/// object reports for it: the full-object CRC32 of the bytes the write carries, which the client
/// this service writes through computes and declares. A write that declared no algorithm at all
/// would leave the object store to apply its own default and report THAT as the object's
/// algorithm, which is not the one this service's write asked for.
const CHECK_WRITE_CHECKSUM: ::aws_sdk_s3::types::ChecksumAlgorithm =
    ::aws_sdk_s3::types::ChecksumAlgorithm::Crc32;

/// Perform the write that establishes the ML output location `output` can be stored to: one
/// zero-byte check object ([`OUTPUT_WRITE_CHECK_OBJECT`]) under the path it names.
///
/// Both halves are the workspace's own — where the object stands under a location's path and the
/// write itself, with the trace an object store that would not take it earns
/// ([`::service_common::s3_access_check`]) — over the one in-process hop every emulated service
/// reaches Amazon S3 through, so nothing here opens a socket or resolves a name. What this service
/// states is the object's NAME and the checksum its write asks for.
///
/// The write grounds no refusal of its own, which is why what it established is reported and not
/// acted on. WHETHER the configuration's service access role may write the location is
/// [`withheld_output_write_access`]'s question, decided against the documents in force on that
/// role; this write is made with the emulator's own credentials rather than as that role, so an
/// answer about it would say nothing about the role, and a location this emulator holds no bucket
/// under is a location the assignment stands for (see the module docs). A configuration naming no
/// Amazon S3 location has nothing to write under.
///
/// Call it with NO store guard held — it awaits.
pub async fn write_output_access_check(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    output: &MLOutputConfiguration,
) -> Option<::service_common::s3_access_check::CheckedLocation> {
    let destination = output.destination.as_ref()?;
    let (bucket, prefix) =
        ::service_common::s3_uri::bucket_and_prefix(&destination.s3_destination.s3_uri)?;
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    Some(
        ::service_common::s3_access_check::store_check_object(
            &client,
            &bucket,
            &::service_common::s3_access_check::check_object_key(
                &prefix,
                OUTPUT_WRITE_CHECK_OBJECT,
            ),
            Some(CHECK_WRITE_CHECKSUM),
        )
        .await,
    )
}

/// The ARN the objects of the destination are named by in the statement the write is decided
/// against: every object under the prefix the location names, in the partition the
/// configuration's role ARN carries.
///
/// A destination is a PLACE rather than one object — each run writes its own keys under it — so
/// the resource the permission is read for is the prefix followed by Amazon S3's own wildcard,
/// and a location naming a bucket alone is every object of that bucket.
fn output_objects_arn(role_arn: &str, bucket: &str, prefix: &str) -> String {
    let partition = ::service_common::arn::parse(role_arn)
        .map_or(DEFAULT_PARTITION, |parsed| parsed.partition);
    format!("arn:{partition}:s3:::{bucket}/{prefix}*")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The check object this service names stands directly under the PATH the location names,
    /// whatever that path is spelled with: the rows span a path written with the delimiter, one
    /// written without it, a deep path, a path whose last component looks like a file name, and a
    /// location naming the bucket root — which is the whole set of forms `S3ConfigMap$s3Uri` ("the
    /// Amazon S3 location URI") admits for a place. The key is composed the way the write composes
    /// it, so the object's name is this service's and the join is the workspace's.
    #[test]
    fn the_check_object_stands_under_the_path_the_location_names() {
        for (prefix, expected) in [
            ("runs/", "runs/_CHECK"),
            ("runs", "runs/_CHECK"),
            ("deep/path/under/it/", "deep/path/under/it/_CHECK"),
            ("deep/path/under/it", "deep/path/under/it/_CHECK"),
            ("out.d", "out.d/_CHECK"),
            ("", "_CHECK"),
        ] {
            let key = ::service_common::s3_access_check::check_object_key(
                prefix,
                OUTPUT_WRITE_CHECK_OBJECT,
            );
            assert_eq!(
                key, expected,
                "case {prefix:?}: expected the check key {expected:?}, got {key:?}"
            );
        }
    }

    /// The refusal is fixed text plus the two values the request carried, character for
    /// character. The expected sentences are spelled out rather than built from the formatter
    /// under test, so a changed template fails here. The rows differ along the partition and
    /// path of the role and along the form of the location (a prefix, a bucket root, a deep
    /// path).
    #[test]
    fn a_refusal_names_the_role_and_the_location_the_request_carried() {
        for (role_arn, s3_uri, expected) in [
            (
                "arn:aws:iam::000000000000:role/CleanRoomsMLRole",
                "s3://ml-output/runs/",
                "Role arn:aws:iam::000000000000:role/CleanRoomsMLRole does not have write \
                 access to S3 URI s3://ml-output/runs/.",
            ),
            (
                "arn:aws-us-gov:iam::210987654321:role/service-role/writer",
                "s3://ml-output",
                "Role arn:aws-us-gov:iam::210987654321:role/service-role/writer does not have \
                 write access to S3 URI s3://ml-output.",
            ),
            (
                "arn:aws:iam::000000000000:role/writer",
                "s3://bucket.with.dots/deep/path/under/it",
                "Role arn:aws:iam::000000000000:role/writer does not have write access to S3 \
                 URI s3://bucket.with.dots/deep/path/under/it.",
            ),
        ] {
            let stated = output_write_denied_message(role_arn, s3_uri);
            assert_eq!(
                stated, expected,
                "case {role_arn:?}/{s3_uri:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// The objects the permission is read for are those under the destination's prefix, named in
    /// the partition the role's own ARN carries. The rows span the forms a destination takes
    /// and the partitions a role ARN may name.
    #[test]
    fn the_decided_resource_is_every_object_under_the_destination() {
        for (role_arn, bucket, prefix, expected) in [
            (
                "arn:aws:iam::000000000000:role/writer",
                "ml-output",
                "runs/",
                "arn:aws:s3:::ml-output/runs/*",
            ),
            (
                "arn:aws:iam::000000000000:role/writer",
                "ml-output",
                "",
                "arn:aws:s3:::ml-output/*",
            ),
            (
                "arn:aws-us-gov:iam::210987654321:role/writer",
                "ml-output",
                "deep/path",
                "arn:aws-us-gov:s3:::ml-output/deep/path*",
            ),
            (
                "not-an-arn",
                "ml-output",
                "runs/",
                "arn:aws:s3:::ml-output/runs/*",
            ),
        ] {
            let built = output_objects_arn(role_arn, bucket, prefix);
            assert_eq!(
                built, expected,
                "case {role_arn:?}/{bucket:?}/{prefix:?}: expected {expected:?}, got {built:?}"
            );
        }
    }
}
