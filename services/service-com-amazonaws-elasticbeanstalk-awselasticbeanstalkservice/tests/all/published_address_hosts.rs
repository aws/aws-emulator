// SPDX-License-Identifier: CC0-1.0

//! Whose HOST an environment's published value sits on.
//!
//! RULE: every value this service publishes for a client to reach an environment —
//! `EnvironmentDescription$CNAME` ("the URL to the CNAME for this environment")
//! and the `EndpointURL` beside it ("the URL to the LoadBalancer", "the IP address
//! of the instance") — is the NAME or the ADDRESS of the resource it names, as
//! Amazon Web Services publishes it: the name the environment holds for the CNAME,
//! in Elastic Beanstalk's own zone, and the host of the load balancer in front of
//! the environment or the address of its instance for the `EndpointURL`. Never an
//! address of this emulator's own with a port and a path on it, which no DNS name
//! and no address literal can carry.
//!
//! So every published value is RESOLVED to this emulator and stated exactly as the
//! API reported it, and has to be answered for the environment that published it:
//! WHERE the traffic is answered is the listener's question, not the published
//! value's.
//!
//! `published_environment_name.rs` holds the published CNAME to its FORM — the
//! prefix it names in its Region, over the prefix lengths and cases
//! `DNSCnamePrefix` admits — so this suite does not repeat that table. What it
//! spans is what THIS rule adds: whether the launch supplied the CNAME prefix or
//! left it to be generated, the Region, whether an application is deployed behind
//! the address, and whether the value is read from the launch's own answer or from
//! a later `DescribeEnvironments`. `CreateEnvironment` is the operation that mints
//! the value, being the launch this service performs.
//!
//! The HTTP harness (the router, the form encoder, the XML element reader, the
//! object-storage upload and the poll for a settled status) is the one
//! `lifecycle.rs` owns in this same test binary; the archive writer is
//! `application_version_processing.rs`'s, and the real connection to a published
//! address is `published_environment_name.rs`'s `dialled`.

use crate::application_version_processing::zip_of;
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};
use crate::lifecycle::{assert_published_address, TEST_REGION};
use crate::published_environment_name::{dialled, ok_in};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application the launches below are made under.
const APPLICATION: &str = "published-address-app";

/// The bucket each source bundle is uploaded into, one per version label.
const BUNDLE_BUCKET_PREFIX: &str = "eb-published-address-bundles";

/// The key every source bundle is uploaded under in its own bucket.
const BUNDLE_KEY: &str = "bundles/app.zip";

/// The document the deployed row serves as its root document: a bundle with no
/// runnable entry point serves the file a request addresses, so a client dialling
/// the published address reads this back.
const LAUNCH_DOCUMENT: &[u8] = b"<!doctype html><title>launched</title><p>the launch answers\n";

/// The zone a CNAME prefix forms its fully qualified DNS NAME in, as Elastic
/// Beanstalk publishes it (`CheckDNSAvailability$FullyQualifiedCNAME`, "the fully
/// qualified CNAME to reserve when CreateEnvironment is called with the provided
/// prefix") — spelled out here rather than read off the crate, so the expectation
/// holds the service to the published form.
const PUBLISHED_CNAME_ZONE: &str = "elasticbeanstalk.com";

/// The DNS label the load-balancing service's own names carry, as AWS publishes a
/// load balancer's host (`<load balancer>.<region>.elb.<domain>`) — which is what
/// a load-balanced environment's `EndpointURL` sits under.
const LOAD_BALANCER_SEGMENT: &str = "elb";

/// The status line this emulator answers a client at an address it serves for an
/// environment running no application: the status a proxy answers for a request
/// it has no upstream for, which is where this emulator's environment plane
/// renders that case (`src/service/environment_plane.rs`,
/// `NO_APPLICATION_STATUS`). An answer from this emulator, which is what the rule
/// is about, and not the one an address serving no environment of this service at
/// all would get.
const NO_APPLICATION_STATUS_LINE: &str = "HTTP/1.1 502";

/// One launch, and what a client dialling the address it publishes must then be
/// served.
struct AddressRow {
    case: &'static str,
    /// The Region the launch is signed for: the same prefix in two Regions is two
    /// addresses, so a launch elsewhere publishes another address on this same
    /// host.
    region: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch supplies, or `None` for a launch that leaves
    /// it to be generated ("if not specified, the CNAME is generated
    /// automatically by appending a random alphanumeric string to the environment
    /// name").
    cname_prefix: Option<&'static str>,
    /// The version label whose bundle this launch deploys, for the row that puts
    /// an application behind the address; `None` for a launch that deploys none.
    version_label: Option<&'static str>,
}

/// The rows, one per form this rule generalises over.
fn rows() -> Vec<AddressRow> {
    vec![
        AddressRow {
            case: "a supplied prefix, with an application deployed",
            region: TEST_REGION,
            environment_name: "addr-deployed",
            cname_prefix: Some("addr-deployed-site"),
            version_label: Some("v-addr"),
        },
        AddressRow {
            case: "a generated prefix",
            region: TEST_REGION,
            environment_name: "addr-generated",
            cname_prefix: None,
            version_label: None,
        },
        AddressRow {
            case: "another Region",
            region: "eu-central-1",
            environment_name: "addr-other-region",
            cname_prefix: Some("addr-elsewhere"),
            version_label: None,
        },
    ]
}

/// Hold one published value to this rule: the NAME or the ADDRESS of what it names,
/// and nothing else.
///
/// What is asserted is the value itself: the shared assertion spells out that it is
/// a resolvable name or address of this service's, and this adds what the rule
/// requires of each member — the CNAME sits in Elastic Beanstalk's own zone, and the
/// `EndpointURL` is the load balancer's host under the load-balancing service's
/// label or the address literal of an instance. Which environment each member
/// addresses is `published_host_identities.rs`'s subject, not this one's.
fn published_value(case: &str, member: &str, value: &str) {
    assert_published_address(case, member, value);
    let in_the_cname_zone = value.ends_with(&format!(".{PUBLISHED_CNAME_ZONE}"));
    let of_the_load_balancing_service = value
        .split('.')
        .any(|label| label == LOAD_BALANCER_SEGMENT);
    let an_address_literal = value.parse::<std::net::IpAddr>().is_ok();
    match member {
        "CNAME" => assert!(
            in_the_cname_zone,
            "case {case:?}: the published {member} is a name in Elastic Beanstalk's own zone, \
             got {value:?}"
        ),
        _ => assert!(
            of_the_load_balancing_service || an_address_literal,
            "case {case:?}: the published {member} is the host of this environment's load \
             balancer or the address of its instance, got {value:?}"
        ),
    }
}

/// The whole HTTP/1.1 answer a client gets for the published address `address`,
/// named for the `member` that published it.
///
/// One dial for the whole target: `published_environment_name::dialled` opens the
/// connection to the published address itself, which is all a client that read the
/// member has, so nothing but the published value decides which environment
/// answers; [`published_value`] is what holds that value to the form the member
/// publishes.
async fn answer_at(emulator: &Emulator, case: &str, member: &str, host: &str) -> String {
    dialled(emulator, &format!("{case}, the published {member}"), host).await
}

/// Upload a bundle carrying [`LAUNCH_DOCUMENT`] as its root document and create
/// the application version `version_label` of [`APPLICATION`] from it.
async fn given_bundle(emulator: &Emulator, case: &str, version_label: &str) {
    let bucket = format!("{BUNDLE_BUCKET_PREFIX}-{version_label}");
    emulator
        .put_object(
            &bucket,
            BUNDLE_KEY,
            &zip_of(&[("index.html", LAUNCH_DOCUMENT)]),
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

/// RULE: every value an environment publishes for a client to reach it is the name
/// or the address of what it names — the name the environment holds in Elastic
/// Beanstalk's own zone, the host of its load balancer or the address of its
/// instance, with no port and no path — and this emulator answers a client that
/// resolves it here and states it.
#[tokio::test]
async fn every_published_value_is_an_address_this_emulator_answers_for() {
    let emulator = Emulator::with_object_storage();
    ok_in(
        &emulator,
        "setup",
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    for row in rows() {
        let case = row.case;
        if let Some(version_label) = row.version_label {
            given_bundle(&emulator, case, version_label).await;
        }
        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", row.environment_name),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
        ];
        if let Some(prefix) = row.cname_prefix {
            params.push(("CNAMEPrefix", prefix));
        }
        if let Some(version_label) = row.version_label {
            params.push(("VersionLabel", version_label));
        }
        let launched = ok_in(&emulator, case, row.region, "CreateEnvironment", &params).await;
        let environment_id = launched.expect("EnvironmentId", case).to_string();
        // The launch reports BOTH addresses from the start: the address of the
        // name its prefix holds, and the address of the environment itself.
        let launched_cname = launched.expect("CNAME", case).to_string();
        let endpoint_url = launched.expect("EndpointURL", case).to_string();
        wait_for_status(&emulator, case, row.environment_name, eb::state::STATUS_READY).await;
        let cname = ok_in(
            &emulator,
            case,
            row.region,
            "DescribeEnvironments",
            &[("EnvironmentIds.member.1", environment_id.as_str())],
        )
        .await
        .expect("Environments/member/CNAME", case)
        .to_string();
        assert_eq!(
            launched_cname, cname,
            "case {case:?}: the launch must publish the name the environment reads back as, got \
             {launched_cname:?}"
        );

        // Both published values obey the rule …
        published_value(case, "CNAME", &cname);
        published_value(case, "EndpointURL", &endpoint_url);
        // … and they are different values: the address of the NAME the environment
        // answers at, and the address of the environment itself.
        assert_ne!(
            cname, endpoint_url,
            "case {case:?}: the EndpointURL addresses the environment itself, not the name it \
             holds"
        );

        // The prefix the published name carries — its first label, the documented
        // route back to it — is what the name `CheckDNSAvailability` reports is
        // formed from. The environment HOLDS that prefix, so the report says the
        // name is not available and reserves none for this caller.
        let (_region, prefix) = eb::state::environment_address_parts(&cname).unwrap_or_else(|| {
            panic!("case {case:?}: expected the published name to name a prefix, got {cname:?}")
        });
        let prefix = prefix.to_string();
        let checked = ok_in(
            &emulator,
            case,
            row.region,
            "CheckDNSAvailability",
            &[("CNAMEPrefix", prefix.as_str())],
        )
        .await;
        assert_eq!(
            checked.expect("Available", case),
            "false",
            "case {case:?}: the launched environment holds that prefix, got body {}",
            checked.body
        );
        let reported_name = format!(
            "{}.{}.{}.{PUBLISHED_CNAME_ZONE}",
            service_common::data_plane_addressing::dns_label(&prefix),
            eb::state::published_name_label(&environment_id),
            row.region
        );
        assert_eq!(
            cname, reported_name,
            "case {case:?}: the value a client resolves is the name that prefix forms in Elastic \
             Beanstalk's zone, under this environment's own label"
        );

        // A later read publishes values the rule holds for too: the rule is about
        // every value this service hands a client, not only the one the launch
        // answered with.
        let described = ok_in(
            &emulator,
            case,
            row.region,
            "DescribeEnvironments",
            &[("EnvironmentIds.member.1", environment_id.as_str())],
        )
        .await;
        for member in ["CNAME", "EndpointURL"] {
            let read_back = described
                .expect(&format!("Environments/member/{member}"), case)
                .to_string();
            published_value(case, member, &read_back);
        }

        // And the client the published value exists for: a request stating that
        // value exactly as it was published. The application behind it is deployed
        // by the launch, which has finished above — waited for as a CONDITION,
        // never as a fixed time.
        let expected = row
            .version_label
            .map(|_| String::from_utf8_lossy(LAUNCH_DOCUMENT).to_string());
        for (member, address) in [("CNAME", &cname), ("EndpointURL", &endpoint_url)] {
            let answered = answer_at(&emulator, case, member, address).await;
            match expected.as_deref() {
                Some(document) => assert!(
                    answered.starts_with("HTTP/1.1 200") && answered.contains(document),
                    "case {case:?}: a client resolving the published {member} must be served the \
                     deployed application, got {answered:?}"
                ),
                // Nothing is deployed behind this address, so what answers is
                // this emulator's own answer for an address it SERVES whose
                // environment runs no application — not the status an address
                // serving no environment of this service would get.
                None => assert!(
                    answered.starts_with(NO_APPLICATION_STATUS_LINE),
                    "case {case:?}: a client resolving the published {member} must be answered by \
                     this emulator for an address it serves, got {answered:?}"
                ),
            }
        }
    }
}


