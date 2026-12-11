// SPDX-License-Identifier: CC0-1.0

//! `DeleteApplicationVersion$DeleteSourceBundle` acts on the Amazon S3 OBJECT the
//! version's stored `SourceBundle` names.
//!
//! The rule under test: a version delete that asks for the source bundle to go deletes
//! that object in object storage as well as the version record, leaves it exactly as it
//! stands when the flag is absent or false, and — when object storage says it does not
//! hold the object the version named — answers the modelled
//! `SourceBundleDeletionException` (HTTP 400, awsQuery code `SourceBundleDeletionFailure`)
//! while the version record stays removed.
//!
//! Every suite here mounts the S3 service beside Elastic Beanstalk on ONE engine
//! ([`Emulator::with_object_storage`]) — what the assembled emulator does — and stores and
//! reads the bundle through the S3 front door, so the object the delete acts on is one
//! object storage really holds. The rows span what the rule generalises over: the value of
//! the flag (true, false, absent), the shape of the key (flat, nested, deeply nested), and
//! what object storage holds when the delete runs (the object, no object, no bucket).

use crate::harness::Emulator;

/// The bucket the bundles under test are stored in.
const BUCKET: &str = "eb-bundle-deletion";

/// Another object in the SAME bucket, stored by every case: the delete must take the
/// object the version named and nothing else.
const SIBLING_KEY: &str = "unrelated/other-bundle.zip";

/// The first bytes of a zip archive, which is what a source bundle is.
const ARCHIVE: &[u8] = b"PK\x03\x04";

/// The HTTP status object storage answers a `HeadObject` of an object it holds with, and
/// the one it answers for an object it does not hold ("the object does not exist"), which
/// is what a client reclaiming storage reads.
const OBJECT_PRESENT: u16 = 200;
/// See [`OBJECT_PRESENT`].
const OBJECT_ABSENT: u16 = 404;

/// One source bundle a delete is driven over.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The key the version's bundle is stored under.
    key: &'static str,
    /// `DeleteSourceBundle` as the request carries it, or absent.
    flag: Option<&'static str>,
    /// Whether object storage must no longer hold the bundle afterwards.
    bundle_gone: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "DeleteSourceBundle=true on a flat key",
        key: "bundle.zip",
        flag: Some("true"),
        bundle_gone: true,
    },
    Row {
        // The shape of the recorded case: a bundle under a one-level prefix.
        case: "DeleteSourceBundle=true on a nested key",
        key: "control/bundle.zip",
        flag: Some("true"),
        bundle_gone: true,
    },
    Row {
        case: "DeleteSourceBundle=true on a deeply nested key",
        key: "builds/2026/app-1.2.3.war",
        flag: Some("true"),
        bundle_gone: true,
    },
    Row {
        case: "DeleteSourceBundle=false",
        key: "bundle.zip",
        flag: Some("false"),
        bundle_gone: false,
    },
    Row {
        case: "DeleteSourceBundle=false on a nested key",
        key: "control/bundle.zip",
        flag: Some("false"),
        bundle_gone: false,
    },
    Row {
        case: "DeleteSourceBundle absent",
        key: "bundle.zip",
        flag: None,
        bundle_gone: false,
    },
];

/// `DeleteApplicationVersion`'s parameters for `row`.
fn delete_params<'a>(application: &'a str, label: &'a str, row: &'a Row) -> Vec<(&'a str, &'a str)> {
    let mut params = vec![
        ("ApplicationName", application),
        ("VersionLabel", label),
    ];
    if let Some(flag) = row.flag {
        params.push(("DeleteSourceBundle", flag));
    }
    params
}

/// Create `application` with the version `label` whose source bundle is the object at
/// `key` in [`BUCKET`], and the sibling object beside it.
async fn given_version(emulator: &Emulator, case: &str, application: &str, label: &str, key: &str) {
    emulator.put_object(BUCKET, key, ARCHIVE).await;
    // The bucket is there now, so the sibling is stored straight through the S3 front
    // door rather than by a second create of the same bucket.
    let sibling = emulator
        .s3("PUT", &format!("/{BUCKET}/{SIBLING_KEY}"), ARCHIVE)
        .await;
    assert_eq!(
        sibling, 200,
        "case {case:?}: expected 200 storing s3://{BUCKET}/{SIBLING_KEY}, got {sibling}"
    );
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", application)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
    let version = emulator
        .call(
            "CreateApplicationVersion",
            &[
                ("ApplicationName", application),
                ("VersionLabel", label),
                ("SourceBundle.S3Bucket", BUCKET),
                ("SourceBundle.S3Key", key),
            ],
        )
        .await;
    assert_eq!(
        version.status, 200,
        "case {case:?}: expected 200 from CreateApplicationVersion, got {} and body {}",
        version.status, version.body
    );
}

/// The status object storage answers a `HeadObject` of `key` in [`BUCKET`] with.
async fn object_status(emulator: &Emulator, key: &str) -> u16 {
    emulator.s3("HEAD", &format!("/{BUCKET}/{key}"), b"").await
}

/// The version labels `DescribeApplicationVersions` reports for `application`.
async fn stored_labels(emulator: &Emulator, application: &str) -> Vec<String> {
    emulator
        .call(
            "DescribeApplicationVersions",
            &[("ApplicationName", application)],
        )
        .await
        .values_at("ApplicationVersions/member/VersionLabel")
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// RULE: the flag decides whether the version's source bundle OBJECT goes with the
/// version record — true deletes it from the bucket, false and an absent flag leave it
/// where it is — and the version record goes either way.
#[tokio::test]
async fn the_flag_decides_whether_the_source_bundle_object_goes() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::with_object_storage();
        given_version(&emulator, case, "bundle-app", "v1", row.key).await;

        // The bundle is there before the delete, which is what makes its absence
        // afterwards evidence of the delete rather than of a bundle nothing stored.
        let before = object_status(&emulator, row.key).await;
        assert_eq!(
            before, OBJECT_PRESENT,
            "case {case:?}: the bundle must be stored before the delete, HeadObject answered \
             {before}"
        );

        let deleted = emulator
            .call(
                "DeleteApplicationVersion",
                &delete_params("bundle-app", "v1", row),
            )
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteApplicationVersion, got {} and body {}",
            deleted.status, deleted.body
        );

        let expected = if row.bundle_gone {
            OBJECT_ABSENT
        } else {
            OBJECT_PRESENT
        };
        let after = object_status(&emulator, row.key).await;
        assert_eq!(
            after, expected,
            "case {case:?}: expected HeadObject to answer {expected} after the delete, got \
             {after}"
        );

        // Only the object the version named is touched: another object in the same
        // bucket is still there.
        let sibling = object_status(&emulator, SIBLING_KEY).await;
        assert_eq!(
            sibling, OBJECT_PRESENT,
            "case {case:?}: an unrelated object in the same bucket must survive, HeadObject \
             answered {sibling}"
        );

        // The version record goes whatever the flag said.
        let labels = stored_labels(&emulator, "bundle-app").await;
        assert!(
            labels.is_empty(),
            "case {case:?}: the version record must be gone, got {labels:?}"
        );
    }
}

/// What object storage holds when a delete that asks for the bundle runs, for the
/// refusal table below.
#[derive(Debug, Clone, Copy)]
enum Vanished {
    /// The object was removed out from under the registered version.
    Object,
    /// The whole bucket the version named was removed.
    Bucket,
}

/// RULE: a bundle object storage says it does not hold is reported with the operation's
/// modelled `SourceBundleDeletionException` — HTTP 400, awsQuery code
/// `SourceBundleDeletionFailure`, and the sentence that states the version WAS deleted —
/// and the version record stays removed, so its label is free again.
#[tokio::test]
async fn a_bundle_object_storage_does_not_hold_is_reported_as_a_deletion_failure() {
    for vanished in [Vanished::Object, Vanished::Bucket] {
        let case = format!("the {vanished:?} the version named is gone");
        let case = case.as_str();
        let emulator = Emulator::with_object_storage();
        given_version(&emulator, case, "bundle-app", "control", "control/bundle.zip").await;

        // Taken out from under the registered version, through the S3 front door, so
        // the delete below meets an address object storage really holds nothing at.
        let removed = emulator
            .s3("DELETE", &format!("/{BUCKET}/control/bundle.zip"), b"")
            .await;
        assert!(
            (200..300).contains(&removed),
            "case {case:?}: expected the staged object to be removable, S3 answered {removed}"
        );
        if let Vanished::Bucket = vanished {
            let emptied = emulator
                .s3("DELETE", &format!("/{BUCKET}/{SIBLING_KEY}"), b"")
                .await;
            assert!(
                (200..300).contains(&emptied),
                "case {case:?}: expected the sibling object to be removable, S3 answered \
                 {emptied}"
            );
            let dropped = emulator.s3("DELETE", &format!("/{BUCKET}"), b"").await;
            assert!(
                (200..300).contains(&dropped),
                "case {case:?}: expected the bucket to be removable, S3 answered {dropped}"
            );
        }

        let refused = emulator
            .call(
                "DeleteApplicationVersion",
                &[
                    ("ApplicationName", "bundle-app"),
                    ("VersionLabel", "control"),
                    ("DeleteSourceBundle", "true"),
                ],
            )
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 from DeleteApplicationVersion, got {} and body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "SourceBundleDeletionFailure",
            "case {case:?}: unexpected error code in body {}",
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            "Application version deleted but unable to delete S3 source bundle: Not Found",
            "case {case:?}: unexpected message in body {}",
            refused.body
        );

        // "The application version was deleted successfully": the record is gone and
        // the label can be used again.
        let labels = stored_labels(&emulator, "bundle-app").await;
        assert!(
            labels.is_empty(),
            "case {case:?}: the version record must stay removed, got {labels:?}"
        );
        let recreated = emulator
            .call(
                "CreateApplicationVersion",
                &[
                    ("ApplicationName", "bundle-app"),
                    ("VersionLabel", "control"),
                ],
            )
            .await;
        assert_eq!(
            recreated.status, 200,
            "case {case:?}: the label must be free again, got {} and body {}",
            recreated.status, recreated.body
        );
    }
}

/// An emulator assembled WITHOUT object storage cannot say the bundle is not there, so it
/// does not report a deletion failure for it.
///
/// The S3 request such an emulator answers is the router's own `UnknownService` — a
/// statement about the emulator, not about the caller's object — and reporting it as a
/// failed bundle delete would tell a client its bundle could not be removed when nothing
/// looked for it.
#[tokio::test]
async fn an_emulator_without_object_storage_reports_no_deletion_failure() {
    let case = "no object storage mounted";
    let emulator = Emulator::new();
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", "no-storage-app")])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
    let version = emulator
        .call(
            "CreateApplicationVersion",
            &[
                ("ApplicationName", "no-storage-app"),
                ("VersionLabel", "v1"),
                ("SourceBundle.S3Bucket", BUCKET),
                ("SourceBundle.S3Key", "bundle.zip"),
            ],
        )
        .await;
    assert_eq!(
        version.status, 200,
        "case {case:?}: expected 200 from CreateApplicationVersion, got {} and body {}",
        version.status, version.body
    );

    let deleted = emulator
        .call(
            "DeleteApplicationVersion",
            &[
                ("ApplicationName", "no-storage-app"),
                ("VersionLabel", "v1"),
                ("DeleteSourceBundle", "true"),
            ],
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: expected HTTP 200 from DeleteApplicationVersion, got {} and body {}",
        deleted.status, deleted.body
    );
    let labels = stored_labels(&emulator, "no-storage-app").await;
    assert!(
        labels.is_empty(),
        "case {case:?}: the version record must be gone, got {labels:?}"
    );
}

/// RULE: a version that records NO source bundle location (one created from a source-code
/// commit) names no object, so a delete that asks for the bundle still succeeds.
#[tokio::test]
async fn a_version_with_no_bundle_location_has_no_object_to_delete() {
    let case = "a version built from a source-code commit";
    let emulator = Emulator::with_object_storage();
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", "commit-app")])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
    let version = emulator
        .call(
            "CreateApplicationVersion",
            &[
                ("ApplicationName", "commit-app"),
                ("VersionLabel", "v1"),
                ("SourceBuildInformation.SourceType", "Git"),
                ("SourceBuildInformation.SourceRepository", "CodeCommit"),
                ("SourceBuildInformation.SourceLocation", "my-repo/main"),
                // A version built from a source-code commit is pre-processed, which
                // the create requires the request to ask for.
                ("Process", "true"),
            ],
        )
        .await;
    assert_eq!(
        version.status, 200,
        "case {case:?}: expected 200 from CreateApplicationVersion, got {} and body {}",
        version.status, version.body
    );

    let deleted = emulator
        .call(
            "DeleteApplicationVersion",
            &[
                ("ApplicationName", "commit-app"),
                ("VersionLabel", "v1"),
                ("DeleteSourceBundle", "true"),
            ],
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: expected HTTP 200 from DeleteApplicationVersion, got {} and body {}",
        deleted.status, deleted.body
    );
    let labels = stored_labels(&emulator, "commit-app").await;
    assert!(
        labels.is_empty(),
        "case {case:?}: the version record must be gone, got {labels:?}"
    );
}
