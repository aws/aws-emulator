// SPDX-License-Identifier: CC0-1.0

//! A create whose Amazon S3 archive object storage will not HAND OVER is refused,
//! and the refusal names the archive it was not given.
//!
//! The rule: Elastic Beanstalk builds a resource FROM the archive a create names
//! (`CreateApplicationVersion$SourceBundle`, `CreatePlatformVersion$PlatformDefinitionBundle`),
//! so it reads that archive while serving the create; an answer about the OBJECT
//! that is not the archive refuses the create with HTTP 400, under the message
//! `Unable to download from S3 location (Bucket: <bucket>  Key: <key>). Reason: <reason>`.
//! An answer that WITHHELD the object from this read — one object storage would
//! not permit (`Forbidden`), and one it could not carry out against that object at
//! all (`Bad Request`) — states the Amazon S3 location after the reason phrase,
//! which is what tells a client WHICH object was withheld.
//!
//! The archive this suite stores is sealed with a CUSTOMER-PROVIDED key: "the
//! object was stored using a form of Server Side Encryption. The correct
//! parameters must be provided to retrieve the object" is exactly such an answer —
//! the plaintext comes of the caller's own key, which this service holds none of —
//! so the version is refused rather than stored `Unprocessed` forever with nothing
//! to act on.
//!
//! Every suite here mounts the S3 service beside Elastic Beanstalk on ONE engine
//! ([`Emulator::with_object_storage`]) and seals the archive through object
//! storage's own front door, so the object a create reads is one object storage
//! really holds sealed. The rows span what the rule generalises over: the shape of
//! the key, the key MATERIAL the object was sealed with, the archive's bytes, and
//! the control — the same archive stored unsealed, which is accepted.

use crate::harness::{Emulator, TEST_REGION};

use base64::Engine as _;

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application the versions are created under.
const APPLICATION: &str = "sealed-bundle-app";

/// The bytes every row's archive carries where the row does not say otherwise.
const ARCHIVE: &[u8] = b"PK\x03\x04 a source bundle";

/// One archive a create names: where it sits, whether it was SEALED with a
/// customer-provided key, and with which key material.
struct Row {
    case: &'static str,
    version_label: &'static str,
    bucket: &'static str,
    key: &'static str,
    /// The 32 bytes of the customer-provided key the archive was sealed with, or
    /// `None` for an archive stored unsealed — the control.
    sealed_with: Option<&'static [u8; 32]>,
    archive: &'static [u8],
}

/// The rows: a sealed archive under a flat key, one under a nested key sealed with
/// other key material, one in another bucket, and the control stored unsealed.
const ROWS: &[Row] = &[
    Row {
        case: "a sealed archive under a flat key",
        version_label: "sealed-flat",
        bucket: "eb-sealed-bundles",
        key: "sealed.zip",
        sealed_with: Some(b"0123456789abcdef0123456789abcdef"),
        archive: ARCHIVE,
    },
    Row {
        case: "a sealed archive under a nested key, other key material",
        version_label: "sealed-nested",
        bucket: "eb-sealed-bundles",
        key: "builds/2026/app-1.2.3.war",
        sealed_with: Some(b"ZZZZzzzz111122223333444455556666"),
        archive: b"PK\x03\x04 another bundle entirely",
    },
    Row {
        case: "a sealed archive in another bucket",
        version_label: "sealed-elsewhere",
        bucket: "eb-other-sealed-bundles",
        key: "deep/prefix/app.jar",
        sealed_with: Some(b"--------________--------________"),
        archive: b"PK\x03\x04",
    },
    Row {
        case: "the control: the same archive stored unsealed",
        version_label: "unsealed-control",
        bucket: "eb-unsealed-bundles",
        key: "plain.zip",
        sealed_with: None,
        archive: ARCHIVE,
    },
];

/// The bucket default-encryption configuration that blocks NO upload type, so a
/// client may seal an object in the bucket with its own key: one rule naming the
/// default algorithm and the blocked set that contains only `NONE`
/// (`smithy_query(query="shape",shape="EncryptionType")` publishes `[NONE, SSE-C]`;
/// `ServerSideEncryptionConfiguration$Rules` is `xmlFlattened` with `xmlName`
/// `Rule`).
const UNBLOCKED_ENCRYPTION: &str = concat!(
    "<ServerSideEncryptionConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">",
    "<Rule>",
    "<ApplyServerSideEncryptionByDefault><SSEAlgorithm>AES256</SSEAlgorithm>",
    "</ApplyServerSideEncryptionByDefault>",
    "<BlockedEncryptionTypes><EncryptionType>NONE</EncryptionType></BlockedEncryptionTypes>",
    "</Rule>",
    "</ServerSideEncryptionConfiguration>",
);

/// The refusal message the create that names this row's archive must carry: the
/// published sentence, spelled out here rather than taken from the service's own
/// template, with the reason phrase of the answer object storage gave and the
/// location it withheld stated after it.
fn expected_message(row: &Row) -> String {
    format!(
        "Unable to download from S3 location (Bucket: {}  Key: {}). \
         Reason: Bad Request: S3Bucket={}, S3Key={}",
        row.bucket, row.key, row.bucket, row.key
    )
}

/// Store `row`'s archive in object storage, sealed with the customer-provided key
/// the row names or stored plainly when it names none.
async fn seed(emulator: &Emulator, row: &Row) {
    let Some(material) = row.sealed_with else {
        emulator.put_object(row.bucket, row.key, row.archive).await;
        return;
    };
    // The bucket first, through the same front door, so the sealed write below has
    // somewhere to land.
    emulator
        .put_object(row.bucket, "an-unsealed-object", b"PK\x03\x04")
        .await;
    // A general purpose bucket blocks uploads that supply their own key by
    // default ("currently, this parameter only supports blocking or unblocking
    // server-side encryption with customer-provided keys (SSE-C)",
    // `ServerSideEncryptionRule$BlockedEncryptionTypes`), so the bucket is
    // configured to block none of them — which is what lets a client seal a bundle
    // in it at all.
    let configured = emulator
        .s3(
            "PUT",
            &format!("/{}?encryption", row.bucket),
            UNBLOCKED_ENCRYPTION.as_bytes(),
        )
        .await;
    assert_eq!(
        configured, 200,
        "case {:?}: expected 200 from PutBucketEncryption of {}, got {configured}",
        row.case, row.bucket
    );

    // The three members a write supplies its own key in: the algorithm, the key
    // itself and the digest the integrity check is made against
    // (`PutObjectRequest$SSECustomerKey` and the two beside it).
    let standard = base64::engine::general_purpose::STANDARD;
    let key_material = standard.encode(material);
    let key_digest = standard.encode(<::md5::Md5 as ::md5::Digest>::digest(material));
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTEXAMPLE/20261021/{TEST_REGION}/s3/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    );
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("/{}/{}", row.bucket, row.key))
        .header("authorization", authorization)
        .header("x-amz-server-side-encryption-customer-algorithm", "AES256")
        .header("x-amz-server-side-encryption-customer-key", key_material)
        .header("x-amz-server-side-encryption-customer-key-MD5", key_digest)
        .body(bytes::Bytes::copy_from_slice(row.archive))
        .expect("a well-formed request");
    let sealed = emulator.dispatch(request).await;
    assert_eq!(
        sealed.status, 200,
        "case {:?}: expected 200 sealing s3://{}/{}, got {} and body {}",
        row.case, row.bucket, row.key, sealed.status, sealed.body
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

/// RULE: `CreateApplicationVersion` reads the source bundle it names and refuses
/// the create — 400 `InvalidParameterCombination`, naming the archive — when
/// object storage will not hand that archive over, rather than recording a version
/// whose status never moves off `Unprocessed`.
#[tokio::test]
async fn a_source_bundle_object_storage_withholds_refuses_the_version() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::with_object_storage();
        given_application(&emulator, case).await;
        seed(&emulator, row).await;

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

        if row.sealed_with.is_none() {
            // The CONTROL: the same archive, stored so that object storage can
            // hand it over, is accepted.
            assert_eq!(
                created.status, 200,
                "case {case:?}: expected 200 from CreateApplicationVersion, got {} and body {}",
                created.status, created.body
            );
            continue;
        }

        assert_eq!(
            created.status, 400,
            "case {case:?}: expected 400 from CreateApplicationVersion, got {} and body {}",
            created.status, created.body
        );
        assert_eq!(
            created.error_code(),
            "InvalidParameterCombination",
            "case {case:?}: unexpected error code, got body {}",
            created.body
        );
        let expected = expected_message(row);
        assert_eq!(
            created.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            created.error_message()
        );

        // Refused BEFORE anything is recorded: no version sits waiting for a
        // pre-processing that could never read its bundle.
        let described = emulator
            .call(
                "DescribeApplicationVersions",
                &[("ApplicationName", APPLICATION)],
            )
            .await;
        assert!(
            described
                .values_at("ApplicationVersions/member/VersionLabel")
                .is_empty(),
            "case {case:?}: no application version may have been recorded, got body {}",
            described.body
        );
    }
}

/// The same rule on the other create that builds a resource from a caller-named
/// archive: `CreatePlatformVersion` refuses a platform definition bundle object
/// storage withholds, with the error code that create's own recorded refusal
/// carries.
#[tokio::test]
async fn a_platform_definition_bundle_object_storage_withholds_refuses_the_version() {
    for row in ROWS {
        let case = row.case;
        let Some(_) = row.sealed_with else {
            continue;
        };
        let emulator = Emulator::with_object_storage();
        seed(&emulator, row).await;

        let created = emulator
            .call(
                "CreatePlatformVersion",
                &[
                    ("PlatformName", "sealed-bundle-platform"),
                    ("PlatformVersion", "1.0.0"),
                    ("PlatformDefinitionBundle.S3Bucket", row.bucket),
                    ("PlatformDefinitionBundle.S3Key", row.key),
                ],
            )
            .await;
        assert_eq!(
            created.status, 400,
            "case {case:?}: expected 400 from CreatePlatformVersion, got {} and body {}",
            created.status, created.body
        );
        assert_eq!(
            created.error_code(),
            "InvalidParameterValue",
            "case {case:?}: unexpected error code, got body {}",
            created.body
        );
        let expected = expected_message(row);
        assert_eq!(
            created.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            created.error_message()
        );

        // Nothing recorded for it either.
        let arn = eb::state::platform_version_arn(TEST_REGION, "sealed-bundle-platform", "1.0.0");
        let described = emulator
            .call("DescribePlatformVersion", &[("PlatformArn", &arn)])
            .await;
        assert_eq!(
            described.status, 400,
            "case {case:?}: no platform version may have been recorded, got {} and body {}",
            described.status, described.body
        );
    }
}
