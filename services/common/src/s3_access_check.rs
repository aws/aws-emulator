// SPDX-License-Identifier: CC0-1.0

//! The WRITE an emulated service makes into an Amazon S3 location it has been POINTED AT, to
//! establish that it can store there what it is being asked to store.
//!
//! Several services take a destination as an input member and are documented to require the
//! write permission on it. Such a service does not take the caller's word for that destination,
//! and it does not establish it by asking whether the bucket exists: it performs the write
//! itself, with an EMPTY body — there is nothing to store yet, only access to establish — under a
//! fixed object name of its own, directly under the path the destination names. The object that
//! write leaves behind is an ordinary object of the bucket, so the account sees it in a listing
//! and reads it like any other, which is exactly how an operator confirms the service reached the
//! location at all.
//!
//! What varies per service is only the NAME of that object and whether the write asks for a
//! checksum. The two things that do not — where the object stands under a location's path
//! ([`check_object_key`]) and the write itself, with what its answer establishes
//! ([`store_check_object`]) — live here, so no two services join a path or read such an answer
//! differently. The hop is the workspace's one in-process Amazon S3 client
//! ([`crate::s3_client`]), so nothing here opens a socket or resolves a name.
//!
//! The copies that predate this module are the ones to be RETIRED onto it, each in the change
//! that owns its service: `service-com-amazonaws-databasemigrationservice-amazondmsv20160101`
//! (`state::result_location`, whose `ProbedLocation` is [`CheckedLocation`] under another name)
//! and `service-com-amazonaws-gameliftstreams-gameliftstreams`
//! (`state::log_destination`'s `access_check_key` / `store_access_check`). Nothing NEW should
//! restate either half — call this module.

/// What separates one Amazon S3 key component from the next, and so what a location's path is
/// followed by when a check object is named under it.
const PATH_DELIMITER: &str = "/";

/// The key the check object named `object` stands at under the location whose path is `prefix`:
/// that name directly UNDER that path.
///
/// A destination names a PLACE rather than one object, and the same place is written with or
/// without the trailing separator, so the separator is supplied where the value left it out. A
/// location naming the bucket alone puts the object at the bucket root.
#[must_use]
pub fn check_object_key(prefix: &str, object: &str) -> String {
    if prefix.is_empty() || prefix.ends_with(PATH_DELIMITER) {
        return format!("{prefix}{object}");
    }
    format!("{prefix}{PATH_DELIMITER}{object}")
}

/// What the check write established about the location it was made into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckedLocation {
    /// The object store TOOK the write: the location can be stored to, and the check object is in
    /// the bucket.
    Writable,
    /// The object store answered that it holds no bucket under the name the location named.
    BucketAbsent,
    /// The object store answered that the write is not permitted.
    Denied,
    /// Nothing was established: there is no object store mounted to ask, or the store answered
    /// something that says nothing about this location.
    Unestablished,
}

/// Store the check object `key` of `bucket` — an empty object, asking for `checksum` where the
/// service's own write declares one — and report what the write established.
///
/// The object carries no content: what it establishes is that the write reaches the location, not
/// anything about the output itself. It declares no media type and no storage class either, so the
/// object store records its own defaults for an object stored without them. A location checked
/// twice is checked at the same key, so the place holds the one object either way.
///
/// A store that would not take the write is traced at a level a developer sees, because an
/// emulator whose destinations cannot be written into is worth noticing; WHETHER that refusal
/// refuses the caller's own call is the calling service's question, which is why the answer is
/// reported rather than acted on here.
///
/// Call it with NO state guard held — it awaits.
pub async fn store_check_object(
    client: &::aws_sdk_s3::Client,
    bucket: &str,
    key: &str,
    checksum: Option<::aws_sdk_s3::types::ChecksumAlgorithm>,
) -> CheckedLocation {
    let mut write = client
        .put_object()
        .bucket(bucket)
        .key(key)
        // An empty body: the check stores no content, it establishes access.
        .body(::aws_sdk_s3::primitives::ByteStream::from_static(&[]));
    if let Some(checksum) = checksum {
        write = write.checksum_algorithm(checksum);
    }
    let failure = match write.send().await {
        Ok(_stored) => return CheckedLocation::Writable,
        Err(failure) => failure,
    };
    // The caller's own values are rendered in their escaped `Debug` form, so a bucket name
    // carrying a newline cannot forge a log line.
    ::tracing::warn!(
        bucket = ?bucket,
        key = ?key,
        error = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
        "this emulator's Amazon S3 did not take the object that establishes a destination can \
         be written into"
    );
    match crate::s3_object_read::answered_refusal(&failure) {
        crate::s3_object_read::ObjectRead::Absent => CheckedLocation::BucketAbsent,
        crate::s3_object_read::ObjectRead::Denied => CheckedLocation::Denied,
        // Every other answer says nothing about THIS location: the store answered something no
        // write can be made through, or nothing answered at all. `Served` cannot arise from a
        // refusal and is named rather than caught, so a further answer the shared reading grows
        // has to be placed here deliberately.
        crate::s3_object_read::ObjectRead::Served(_)
        | crate::s3_object_read::ObjectRead::Unreadable
        | crate::s3_object_read::ObjectRead::Unanswered => CheckedLocation::Unestablished,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the check object stands directly under the path a destination names, whatever that
    /// path is spelled with.
    ///
    /// The rows span the forms a destination's path takes — written with the separator, written
    /// without it, a deep path either way, a last component spelled like a file name, and the
    /// bucket root — and two object names, so the name is the caller's and the join is this
    /// module's.
    #[test]
    fn a_check_object_stands_under_the_path_a_destination_names() {
        for (prefix, object, expected) in [
            ("runs/", "_CHECK", "runs/_CHECK"),
            ("runs", "_CHECK", "runs/_CHECK"),
            ("a/b/c/", "_CHECK", "a/b/c/_CHECK"),
            ("a/b/c", "_CHECK", "a/b/c/_CHECK"),
            ("out.d", "_CHECK", "out.d/_CHECK"),
            ("", "_CHECK", "_CHECK"),
            ("logs/", "access-test-file", "logs/access-test-file"),
            ("", "access-test-file", "access-test-file"),
        ] {
            let key = check_object_key(prefix, object);
            assert_eq!(
                key, expected,
                "case {prefix:?}/{object:?}: expected the check key {expected:?}, got {key:?}"
            );
        }
    }
}
