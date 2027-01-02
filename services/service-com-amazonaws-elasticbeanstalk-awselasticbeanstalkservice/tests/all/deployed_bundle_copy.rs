// SPDX-License-Identifier: CC0-1.0

//! Deploying an environment from an application version COPIES that version's
//! source bundle into the account's Elastic Beanstalk storage bucket.
//!
//! The rule: when an environment is deployed from an application version, Elastic
//! Beanstalk puts a copy of that version's source bundle in the per-account
//! storage location `CreateStorageLocation` reports ("a bucket in Amazon S3 to
//! store application versions, logs, and other files used by Elastic Beanstalk
//! environments"), under the prefix of the environment that deploys it:
//! `resources/environments/<environment id>/_runtime/_versions/<application>/<version label>`.
//! RECORDED behaviour — the model carries the version's own `SourceBundle`
//! location and the bucket's name and says nothing about a copy between them —
//! and it is what lets a client read or audit the bundle an environment RUNS out
//! of the bucket Elastic Beanstalk owns, rather than only out of the bucket it
//! happened to upload to.
//!
//! Every suite here mounts the S3 service beside Elastic Beanstalk on ONE engine
//! ([`Emulator::with_object_storage`]) — what the assembled emulator does — and
//! asserts the copy where a client sees it: `ListObjectsV2` over the
//! environment's prefix and `GetObject` of the key it reports. The rows span what
//! the rule generalises over: the shape of the version label, the shape and the
//! bucket of the key the client uploaded to, the bundle's own bytes, and WHICH
//! call deployed the version (the launch, and the update that deploys another
//! one).

use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK, TEST_REGION};
use crate::lifecycle::account;

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every row's versions are created under.
const APPLICATION: &str = "bundle-copy-app";

/// The environment the rows are deployed to.
const ENVIRONMENT: &str = "bundle-copy-env";

/// One deploy: the version it deploys, where the client uploaded that version's
/// source bundle, and the bytes that bundle carries.
struct Row {
    case: &'static str,
    version_label: &'static str,
    /// The bucket the CLIENT uploaded to — not the storage location, which is
    /// where the copy lands.
    bucket: &'static str,
    key: &'static str,
    bundle: &'static [u8],
}

/// The versions the environment is deployed from, in order: the first by the
/// LAUNCH, each later one by an `UpdateEnvironment`. Rows differ along the
/// version label's shape, the upload bucket, the key's shape and the bundle's
/// bytes.
const ROWS: &[Row] = &[
    Row {
        case: "a flat key, deployed by the launch",
        version_label: "first",
        bucket: "eb-copy-bundles",
        key: "app.zip",
        bundle: b"PK\x03\x04 the first bundle",
    },
    Row {
        case: "a nested key under a dotted version label",
        version_label: "1.2.3-rc.1",
        bucket: "eb-copy-bundles-nested",
        key: "builds/2026/app-1.2.3.war",
        bundle: b"PK\x03\x04 the second bundle, other bytes",
    },
    Row {
        case: "another upload bucket and a long version label",
        version_label: "release-candidate-2026-03-01",
        bucket: "eb-other-copy-bundles",
        key: "deep/prefix/app.jar",
        bundle: b"PK\x03\x04",
    },
];

/// The account's Elastic Beanstalk storage bucket in [`TEST_REGION`], written out
/// in its published form rather than taken from the service's own helper.
fn storage_bucket() -> String {
    format!("elasticbeanstalk-{TEST_REGION}-{}", account())
}

/// The key the copy of `version_label` of `APPLICATION`, deployed to
/// `environment_id`, must land at — the published layout, spelled out here so the
/// expectation cannot drift with the service's own template.
fn expected_key(environment_id: &str, version_label: &str) -> String {
    format!("resources/environments/{environment_id}/_runtime/_versions/{APPLICATION}/{version_label}")
}

/// Every key the account's storage bucket holds under `prefix`, as a client's own
/// `ListObjectsV2` reports them.
async fn keys_under(emulator: &Emulator, prefix: &str, case: &str) -> Vec<String> {
    let bucket = storage_bucket();
    let listed = emulator
        .s3_in_region(
            TEST_REGION,
            "GET",
            &format!("/{bucket}?list-type=2&prefix={prefix}"),
            b"",
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected 200 from ListObjectsV2 of s3://{bucket} under {prefix:?}, got {} \
         and body {}",
        listed.status, listed.body
    );
    listed
        .values_at("Contents/Key")
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The bytes object storage hands back for `key` in the account's storage bucket.
async fn bytes_at(emulator: &Emulator, key: &str, case: &str) -> String {
    let bucket = storage_bucket();
    let read = emulator
        .s3_in_region(TEST_REGION, "GET", &format!("/{bucket}/{key}"), b"")
        .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected 200 from GetObject of s3://{bucket}/{key}, got {} and body {}",
        read.status, read.body
    );
    read.body
}

/// Upload `row`'s bundle and create the application version from it.
async fn given_version(emulator: &Emulator, row: &Row) {
    emulator.put_object(row.bucket, row.key, row.bundle).await;
    let created = emulator
        .call(
            "CreateApplicationVersion",
            &[
                ("ApplicationName", APPLICATION),
                ("VersionLabel", row.version_label),
                ("SourceBundle.S3Bucket", row.bucket),
                ("SourceBundle.S3Key", row.key),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {:?}: expected 200 from CreateApplicationVersion, got {} and body {}",
        row.case, created.status, created.body
    );
}

/// Create the application the versions belong to.
async fn given_application(emulator: &Emulator, case: &str) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
}

/// RULE: every deploy of an application version — the launch that first deploys
/// one and each update that deploys another — leaves a copy of that version's
/// source bundle in the account's storage bucket, under the environment's own
/// prefix, holding the bundle's own bytes.
#[tokio::test]
async fn every_deploy_copies_its_version_bundle_under_the_environments_prefix() {
    let case = "the bundle-copy fixture";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    for row in ROWS {
        given_version(&emulator, row).await;
    }

    let (first, _) = ROWS.split_first().expect("at least one row");

    // The LAUNCH deploys the first row's version.
    let launched = emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", ENVIRONMENT),
                ("VersionLabel", first.version_label),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
            ],
        )
        .await;
    assert_eq!(
        launched.status, 200,
        "case {:?}: expected 200 from CreateEnvironment, got {} and body {}",
        first.case, launched.status, launched.body
    );
    let environment_id = launched
        .value("EnvironmentId")
        .unwrap_or_default()
        .to_string();
    assert!(
        !environment_id.is_empty(),
        "case {:?}: the launch must report an EnvironmentId, got body {}",
        first.case,
        launched.body
    );
    let prefix = format!("resources/environments/{environment_id}/");

    // Each deploy in turn: the launch's version, then one update per later row.
    let mut deployed: Vec<&Row> = vec![first];
    for row in ROWS {
        let case = row.case;
        if row.version_label != first.version_label {
            // A deploy is a change the CLOCK carries out, so the update waits for
            // the CONDITION — the environment available again — before asking for
            // the next one.
            wait_for_status(&emulator, case, ENVIRONMENT, eb::state::STATUS_READY).await;
            let updated = emulator
                .call(
                    "UpdateEnvironment",
                    &[
                        ("EnvironmentName", ENVIRONMENT),
                        ("VersionLabel", row.version_label),
                    ],
                )
                .await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: expected 200 from UpdateEnvironment, got {} and body {}",
                updated.status, updated.body
            );
            deployed.push(row);
        }

        // The copy is there, at the key the published layout names, holding the
        // bundle's own bytes.
        let key = expected_key(&environment_id, row.version_label);
        let stored = bytes_at(&emulator, &key, case).await;
        assert_eq!(
            stored,
            String::from_utf8_lossy(row.bundle),
            "case {case:?}: s3://{}/{key} must hold the bundle's own bytes, got {stored:?}",
            storage_bucket()
        );

        // And the environment's prefix holds exactly one copy per version
        // deployed so far: a deploy copies its own bundle and touches no other.
        let mut expected: Vec<String> = deployed
            .iter()
            .map(|deployed| expected_key(&environment_id, deployed.version_label))
            .collect();
        expected.sort();
        let mut found = keys_under(&emulator, &prefix, case).await;
        found.sort();
        assert_eq!(
            found, expected,
            "case {case:?}: expected {expected:?} under {prefix:?}, got {found:?}"
        );
    }
}

/// An environment launched with NO application version deploys none, so nothing is
/// copied under its prefix: the copy is of the version a deploy NAMES, never of an
/// archive nothing deployed.
#[tokio::test]
async fn an_environment_that_deploys_no_version_copies_nothing() {
    let case = "a launch naming no VersionLabel";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    // The storage location itself, so the listing below is a bucket that EXISTS
    // and holds nothing under the prefix rather than a bucket that is not there.
    let created = emulator.call("CreateStorageLocation", &[]).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateStorageLocation, got {} and body {}",
        created.status, created.body
    );

    let launched = emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", "bundle-copy-versionless"),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
            ],
        )
        .await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
        launched.status, launched.body
    );
    let environment_id = launched
        .value("EnvironmentId")
        .unwrap_or_default()
        .to_string();
    let prefix = format!("resources/environments/{environment_id}/");

    let found = keys_under(&emulator, &prefix, case).await;
    assert!(
        found.is_empty(),
        "case {case:?}: nothing may be copied under {prefix:?}, got {found:?}"
    );
}
