// SPDX-License-Identifier: CC0-1.0

//! Reaching an environment's application with NOTHING but the value the API
//! published for it.
//!
//! RULE under test: every value this service publishes for a client to reach an
//! environment — `EnvironmentDescription$CNAME` ("the URL to the CNAME for this
//! environment") and the `EndpointURL` beside it ("for load-balanced, autoscaling
//! environments, the URL to the LoadBalancer. For single-instance environments, the
//! IP address of the instance"), both from
//! `smithy_query(query="operation", operation="DescribeEnvironments")` — names what
//! answers for that environment, and a client that RESOLVES it to this emulator and
//! states it is served the application the environment's deployed version runs —
//! which is the only published way to that application.
//!
//! The dial here is a REAL TCP connection, to the socket this emulator serves the
//! environment plane on, stating the published value as the request's `Host` and
//! nothing else about the environment: no plane path, no rewriting of the value.
//! WHERE the traffic is answered is the listener's question; WHICH environment
//! answers is decided by the published value alone.
//!
//! The table spans what the rule generalises over: WHICH member published the value
//! (the name's address and the environment's own), whether the launch supplied the
//! CNAME prefix or left it to be generated, the Region the environment was launched
//! in, and the request path asked for under the published value (the bundle's root
//! document, a second file of it, and a file the bundle does not carry, which the
//! application itself answers for).
//!
//! `published_address_hosts.rs` holds the FORM of the two members and
//! `dialled_published_address.rs` what a swap does to them; what this suite adds is
//! the reachability of the value as published, from a client holding nothing else.
//! The dial itself, the HTTP harness, the archive writer and the object-storage
//! upload are the ones `dialled_published_address.rs`, `lifecycle.rs` and
//! `application_version_processing.rs` own in this same test binary.

use std::time::Instant;

use crate::application_version_processing::zip_of;
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};
use crate::lifecycle::{assert_published_address, POLL_INTERVAL, TEST_REGION};
use crate::published_environment_name::{ok_in, plane_port};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "dialable-endpoint-app";

/// The bucket each source bundle is uploaded into, one per version label.
const BUNDLE_BUCKET_PREFIX: &str = "eb-dialable-endpoint-bundles";

/// The key every source bundle is uploaded under in its own bucket.
const BUNDLE_KEY: &str = "bundles/app.zip";

/// The two files the deployed bundle carries: a bundle with no runnable entry point
/// serves the file a request addresses, so what a dial reads back is the content of
/// the archive the launch deployed.
const ROOT_DOCUMENT: &[u8] = b"<!doctype html><title>root</title><p>the root answers\n";
/// See [`ROOT_DOCUMENT`].
const SECOND_DOCUMENT: &[u8] = b"<!doctype html><title>second</title><p>the second answers\n";
/// The path of [`SECOND_DOCUMENT`] inside that bundle.
const SECOND_PATH: &str = "/second.html";
/// A path the bundle does NOT carry, which the application answers as a file it
/// does not have.
const MISSING_PATH: &str = "/nowhere.html";

/// Which member published the value a row dials.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Member {
    /// `EnvironmentDescription$CNAME`.
    Cname,
    /// `EnvironmentDescription$EndpointURL`.
    Endpoint,
}

impl Member {
    /// The element name `DescribeEnvironments` reports this member as.
    fn element(self) -> &'static str {
        match self {
            Self::Cname => "CNAME",
            Self::Endpoint => "EndpointURL",
        }
    }
}

/// One launch whose published values are dialled.
struct LaunchRow {
    case: &'static str,
    region: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch supplies, or `None` for a launch that leaves it
    /// to be generated from the environment's own name.
    cname_prefix: Option<&'static str>,
    version_label: &'static str,
}

/// The launches, one per form the rule generalises over.
fn launch_rows() -> Vec<LaunchRow> {
    vec![
        LaunchRow {
            case: "a supplied prefix",
            region: TEST_REGION,
            environment_name: "dialable-supplied",
            cname_prefix: Some("dialable-supplied-site"),
            version_label: "v-dialable-supplied",
        },
        LaunchRow {
            case: "a generated prefix",
            region: TEST_REGION,
            environment_name: "dialable-generated",
            cname_prefix: None,
            version_label: "v-dialable-generated",
        },
        LaunchRow {
            // The same application in another Region: the published address names
            // that Region, and the dial still reaches the application.
            case: "another Region",
            region: "eu-central-1",
            environment_name: "dialable-elsewhere",
            cname_prefix: Some("dialable-elsewhere-site"),
            version_label: "v-dialable-elsewhere",
        },
    ]
}

/// One request a row makes under a published value, and what the application must
/// answer it with.
struct RequestRow {
    case: &'static str,
    member: Member,
    path: &'static str,
    status: u16,
    /// The body the application answers with, or `None` where only the status is
    /// the application's own statement.
    body: Option<&'static [u8]>,
}

/// The requests, made under every published value of every launch.
const REQUEST_ROWS: &[RequestRow] = &[
    RequestRow {
        case: "the root document",
        member: Member::Cname,
        path: "/",
        status: 200,
        body: Some(ROOT_DOCUMENT),
    },
    RequestRow {
        case: "a second file of the bundle",
        member: Member::Cname,
        path: SECOND_PATH,
        status: 200,
        body: Some(SECOND_DOCUMENT),
    },
    RequestRow {
        case: "a file the bundle does not carry",
        member: Member::Cname,
        path: MISSING_PATH,
        status: 404,
        body: None,
    },
    RequestRow {
        case: "the root document at the environment's own address",
        member: Member::Endpoint,
        path: "/",
        status: 200,
        body: Some(ROOT_DOCUMENT),
    },
    RequestRow {
        case: "a second file of the bundle at the environment's own address",
        member: Member::Endpoint,
        path: SECOND_PATH,
        status: 200,
        body: Some(SECOND_DOCUMENT),
    },
];

/// Upload the bundle for `version_label` and create that application version.
async fn given_version(emulator: &Emulator, case: &str, version_label: &str) {
    let bucket = format!("{BUNDLE_BUCKET_PREFIX}-{version_label}");
    emulator
        .put_object(
            &bucket,
            BUNDLE_KEY,
            &zip_of(&[
                ("index.html", ROOT_DOCUMENT),
                (SECOND_PATH.trim_start_matches('/'), SECOND_DOCUMENT),
            ]),
        )
        .await;
    ok_in(
        emulator,
        case,
        TEST_REGION,
        "CreateApplicationVersion",
        &[
            ("ApplicationName", APPLICATION),
            ("VersionLabel", version_label),
            ("SourceBundle.S3Bucket", &bucket),
            ("SourceBundle.S3Key", BUNDLE_KEY),
        ],
    )
    .await;
}

/// The value `member` publishes for the environment `environment_name`, read back
/// through `DescribeEnvironments`.
async fn published(
    emulator: &Emulator,
    case: &str,
    region: &str,
    environment_name: &str,
    member: Member,
) -> String {
    ok_in(
        emulator,
        case,
        region,
        "DescribeEnvironments",
        &[("EnvironmentNames.member.1", environment_name)],
    )
    .await
    .expect(
        &format!("Environments/member/{}", member.element()),
        case,
    )
    .to_string()
}

/// The status and the body a client gets for `path` under the published value
/// `value`, stated exactly as published: a connection to the socket this emulator
/// serves the environment plane on, with that value as the request's `Host`.
///
/// The dial itself is the one this binary already owns
/// (`dialled_published_address::dialled_read`), so there is one statement of how a
/// published value is reached and of which answers are the application's.
async fn answered(
    emulator: &Emulator,
    case: &str,
    value: &str,
    path: &str,
) -> (u16, String) {
    let port = plane_port(emulator, case);
    crate::dialled_published_address::dialled_read(case, port, value, path).await
}

/// RULE: a client holding nothing but a value this service published reaches the
/// environment's deployed application by resolving it here and stating it.
#[tokio::test]
async fn a_published_value_is_dialled_as_published_and_answered_by_the_application() {
    let emulator = Emulator::with_object_storage();
    ok_in(
        &emulator,
        "setup",
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // Every environment is launched first and waited on afterwards, so each
    // transition the clock owes is waited for as a CONDITION rather than once per
    // row in turn.
    for row in launch_rows() {
        given_version(&emulator, row.case, row.version_label).await;
        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", row.environment_name),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
            ("VersionLabel", row.version_label),
        ];
        if let Some(prefix) = row.cname_prefix {
            params.push(("CNAMEPrefix", prefix));
        }
        ok_in(&emulator, row.case, row.region, "CreateEnvironment", &params).await;
    }

    for row in launch_rows() {
        let case = row.case;
        // "Ready: Environment is available to have an action performed on it" — the
        // CONDITION the environment reaches, never a fixed wait.
        wait_for_status_in(&emulator, case, row.region, row.environment_name).await;

        for request in REQUEST_ROWS {
            let case = format!("{case}, {}", request.case);
            let value =
                published(&emulator, &case, row.region, row.environment_name, request.member)
                    .await;
            // The value names what answers for this environment, which is what the
            // dial below then holds it to for real.
            assert_published_address(&case, request.member.element(), &value);
            let (status, body) = answered(&emulator, &case, &value, request.path).await;
            assert_eq!(
                status, request.status,
                "case {case:?}: expected {} from {value}{}, got {status} and body {body:?}",
                request.status, request.path
            );
            if let Some(expected) = request.body {
                let expected = String::from_utf8_lossy(expected).to_string();
                assert_eq!(
                    body, expected,
                    "case {case:?}: expected the deployed application's own file at \
                     {value}{}, got {body:?}",
                    request.path
                );
            }
        }
    }
}

/// [`wait_for_status`] for an environment of `region`, which the shared poll signs
/// for this suite's Region alone.
async fn wait_for_status_in(emulator: &Emulator, case: &str, region: &str, name: &str) {
    if region == TEST_REGION {
        wait_for_status(emulator, case, name, eb::state::STATUS_READY).await;
        return;
    }
    let deadline = Instant::now() + crate::lifecycle::STATUS_DEADLINE;
    loop {
        let described = emulator
            .call_in_region(
                region,
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", name)],
            )
            .await;
        if described.value("Environments/member/Status") == Some(eb::state::STATUS_READY) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: environment {name:?} never became ready, got body {}",
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
