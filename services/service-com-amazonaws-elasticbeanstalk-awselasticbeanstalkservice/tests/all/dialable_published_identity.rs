// SPDX-License-Identifier: CC0-1.0

//! Whether the NAME an environment publishes can be reached by the client that
//! was handed it, over the service's own HTTP surface.
//!
//! RULE: every value this service publishes as an environment's reachable identity
//! — `EnvironmentDescription$CNAME` ("the URL to the CNAME for this environment")
//! and the `EndpointURL` beside it ("for load-balanced, autoscaling environments,
//! the URL to the LoadBalancer. For single-instance environments, the IP address of
//! the instance") — is the name or the address of what it names, and a client that
//! RESOLVES it to this emulator and states it exactly as published reaches the
//! deployed application of the environment that value names now. WHERE the traffic
//! is answered is the listener's question: the plane serves a request stating the
//! published value, whichever socket it arrived on.
//!
//! The NAME a CNAME prefix forms is the other half of the same identity, and it is
//! what `CheckDNSAvailability$FullyQualifiedCNAME` reports ("the fully qualified
//! CNAME to reserve when CreateEnvironment is called with the provided prefix"):
//! the ONE bare name this service publishes for that prefix, which leads the name
//! the environment taking it publishes as its own `CNAME`. `SwapEnvironmentCNAMEs`
//! ("swaps the CNAMEs of two
//! environments") moves each name between the two
//! environments — so the application answering at a name a client holds
//! changes, while each environment's own address goes on reaching its own — and it
//! transfers neither prefix's RESERVATION, so afterwards `CheckDNSAvailability`
//! reports both prefixes available.
//!
//! The rows span what the rule generalises over: which member published the
//! address, whether the launch supplied the CNAME prefix or left it to be
//! generated, and whether the environment sits behind a load balancer or runs as a
//! single instance — and, for the name, the prefix's length at both ends of the
//! `DNSCnamePrefix` `@length(4, 63)` bound, its case, and the Region.
//!
//! The bundle, its probe server, the upload and the launch are
//! `running_application_process.rs`'s, which owns one copy of each in this same
//! test binary; the real connection to a published address is
//! `published_environment_name.rs`'s.

use crate::lifecycle::{
    assert_published_address, assert_reserved_cname, wait_for_status, Emulator, SOLUTION_STACK,
    TEST_REGION,
};
use crate::published_environment_name::{dialled_request, plane_port};
use crate::running_application_process::{launched, published};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application the environments below are launched under, which is the one
/// the shared bundle fixture creates
/// (`running_application_process.rs`'s `published`).
const APPLICATION: &str = "running-process-app";

/// The configuration-option namespace and option that say whether an environment
/// sits behind a load balancer, from Elastic Beanstalk's published
/// configuration-option reference: "EnvironmentType: Set to SingleInstance to
/// launch one EC2 instance with no load balancer", whose documented default is
/// `LoadBalanced`.
const NAMESPACE_ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";
/// See [`NAMESPACE_ENVIRONMENT`].
const OPTION_ENVIRONMENT_TYPE: &str = "EnvironmentType";

/// The statuses this emulator renders ITSELF for an address whose environment has
/// no application answering yet — a request it had no run slot for — rather than
/// answers of the application's.
const NOT_THE_APPLICATIONS: &[u16] = &[502, 504];

/// How long a dial is given to be answered by the application, and how often it is
/// tried again. GENEROUS: it bounds nothing this suite asserts, it only stops a
/// published address that never answers from hanging the target, and the wait is
/// for the CONDITION (an answer of the application's) rather than for a duration.
const ANSWER_DEADLINE: std::time::Duration = std::time::Duration::from_secs(180);

/// WHICH published member a row dials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Member {
    /// `CNAME`, the address a swap MOVES between two environments.
    Cname,
    /// `EndpointURL`, the environment's own address, which no swap moves.
    Endpoint,
}

impl Member {
    /// The member's name on the wire.
    fn member(self) -> &'static str {
        match self {
            Self::Cname => "CNAME",
            Self::Endpoint => "EndpointURL",
        }
    }
}

/// One environment the rule is asserted over.
struct EnvironmentRow {
    case: &'static str,
    /// The environment's name, which is also its CNAME prefix where the launch
    /// supplies one.
    name: &'static str,
    /// Whether the launch supplies `CNAMEPrefix` at all: a launch that supplies
    /// none is published under the environment's own name.
    supplies_prefix: bool,
    /// The `EnvironmentType` the launch sets, or `None` to leave the documented
    /// default (`LoadBalanced`) in force.
    environment_type: Option<&'static str>,
}

/// The environments, one per form the rule generalises over.
const ENVIRONMENT_ROWS: &[EnvironmentRow] = &[
    EnvironmentRow {
        case: "a supplied prefix, behind the default load balancer",
        name: "dialable-supplied",
        supplies_prefix: true,
        environment_type: None,
    },
    EnvironmentRow {
        case: "a generated prefix",
        name: "dialable-generated",
        supplies_prefix: false,
        environment_type: None,
    },
    EnvironmentRow {
        case: "a single instance with no load balancer in front of it",
        name: "dialable-single",
        supplies_prefix: true,
        environment_type: Some("SingleInstance"),
    },
];

/// Launch the environment `row` names, deploying `version`, and wait out the launch
/// the clock owes it.
async fn launch(emulator: &Emulator, row: &EnvironmentRow, version: &str) {
    let mut params: Vec<(&str, &str)> = vec![
        ("ApplicationName", APPLICATION),
        ("EnvironmentName", row.name),
        ("SolutionStackName", SOLUTION_STACK.as_str()),
        ("VersionLabel", version),
    ];
    if row.supplies_prefix {
        params.push(("CNAMEPrefix", row.name));
    }
    if let Some(environment_type) = row.environment_type {
        params.push(("OptionSettings.member.1.Namespace", NAMESPACE_ENVIRONMENT));
        params.push(("OptionSettings.member.1.OptionName", OPTION_ENVIRONMENT_TYPE));
        params.push(("OptionSettings.member.1.Value", environment_type));
    }
    let launched = emulator.call("CreateEnvironment", &params).await;
    assert_eq!(
        launched.status, 200,
        "case {:?}: expected 200 from CreateEnvironment, got {} and body {}",
        row.case, launched.status, launched.body
    );
    wait_for_status(emulator, row.case, row.name, eb::state::STATUS_READY).await;
}

/// The value `member` publishes for the environment `name`, read back through
/// `DescribeEnvironments` — the only thing the dials below know.
async fn published_address(
    emulator: &Emulator,
    case: &str,
    name: &str,
    member: Member,
) -> String {
    let described = emulator
        .call("DescribeEnvironments", &[("EnvironmentNames.member.1", name)])
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
        described.status, described.body
    );
    described
        .expect(&format!("Environments/member/{}", member.member()), case)
        .to_string()
}

/// The identity the process answering at `address` minted when it STARTED, read at
/// the probe's `/boot`: a value a later request sees again only if it reached the
/// same process, which is what says WHICH environment's application answered.
///
/// The published value is stated exactly as the API published it, on a connection
/// to the socket this emulator serves the environment plane on — which is what a
/// client that resolved the name here does — with no credential, and looked at
/// again until the APPLICATION has answered or [`ANSWER_DEADLINE`] has passed.
async fn boot_at(emulator: &Emulator, case: &str, address: &str) -> String {
    assert_published_address(case, "address", address);
    let port = plane_port(emulator, case);
    let target = "/boot";
    let deadline = std::time::Instant::now() + ANSWER_DEADLINE;
    loop {
        let answered = dialled_request(case, port, address, target).await;
        let status: u16 = answered
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a status line from {address}, got {answered:?}")
            });
        let body = answered
            .split_once("\r\n\r\n")
            .map_or_else(String::new, |(_headers, body)| body.to_string());
        if !NOT_THE_APPLICATIONS.contains(&status) || std::time::Instant::now() >= deadline {
            assert_eq!(
                status, 200,
                "case {case:?}: expected {address}/boot to be answered by the deployed \
                 application, got {status} and body {body}"
            );
            let reported: serde_json::Value =
                serde_json::from_str(&body).unwrap_or_else(|failure| {
                    panic!(
                        "case {case:?}: expected the probe's own report at {address}/boot, got \
                         {body:?} ({failure})"
                    )
                });
            return reported
                .get("boot")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a process identity, got {reported}")
                })
                .to_string();
        }
        tokio::time::sleep(crate::lifecycle::POLL_INTERVAL).await;
    }
}

/// RULE: both values an environment publishes name what reaches it, and a client
/// that knows nothing but the published value resolves it here and is answered by
/// that environment's own deployed application.
#[tokio::test]
async fn every_published_identity_is_dialled_as_published_and_answered() {
    let case = "a dialled published identity";
    let emulator = Emulator::with_object_storage();
    published(&emulator, case, "v-dialable", &[]).await;

    let mut dialled: Vec<String> = Vec::new();
    for row in ENVIRONMENT_ROWS {
        launch(&emulator, row, "v-dialable").await;
        // The identity of the process THIS environment's launch started, reached
        // through its own address, so the two members below are held to answering
        // the same application.
        let mut answered_by: Vec<(Member, String)> = Vec::new();
        for member in [Member::Cname, Member::Endpoint] {
            let address = published_address(&emulator, row.case, row.name, member).await;
            // A name or an address of what it names, and nothing else: a value
            // carrying a scheme, a port or a path could not be resolved at all.
            assert_published_address(row.case, member.member(), &address);
            let boot = boot_at(&emulator, row.case, &address).await;
            answered_by.push((member, boot));
            dialled.push(address);
        }
        let (first_member, first_boot) = &answered_by[0];
        for (member, boot) in &answered_by[1..] {
            assert_eq!(
                boot, first_boot,
                "case {:?}: the {} and the {} must reach the one application this environment \
                 runs",
                row.case,
                member.member(),
                first_member.member()
            );
        }
    }
    // No two of the published values across the rows are the same: each names one
    // thing, which is what says which environment a client reached.
    for (at, address) in dialled.iter().enumerate() {
        assert!(
            dialled
                .iter()
                .enumerate()
                .all(|(other, beside)| other == at || beside != address),
            "case {case:?}: every published value names one thing, got {dialled:?}"
        );
    }
}

/// One `CheckDNSAvailability` the NAME rule is asserted over.
struct NameRow {
    case: &'static str,
    prefix: &'static str,
    region: &'static str,
}

/// The rows: the prefix's length at both published bounds of `DNSCnamePrefix`
/// (@length 4..63), its case, and the Region the name is asked about — the same
/// prefix in two Regions is two names.
const NAME_ROWS: &[NameRow] = &[
    NameRow {
        case: "a free prefix",
        prefix: "dialable-free",
        region: TEST_REGION,
    },
    NameRow {
        case: "the shortest prefix the model admits",
        prefix: "abcd",
        region: TEST_REGION,
    },
    NameRow {
        case: "a prefix in mixed case",
        prefix: "Dialable-MIXED",
        region: TEST_REGION,
    },
    NameRow {
        case: "another Region",
        prefix: "dialable-free",
        region: "eu-central-1",
    },
    NameRow {
        case: "a Region whose name has three parts",
        prefix: "dialable-free",
        region: "ap-southeast-2",
    },
];

/// RULE: the value a prefix is reported to reserve — what
/// `CheckDNSAvailability$FullyQualifiedCNAME` names — is the ONE value this
/// service publishes for that prefix in that Region: the bare DNS name it forms in
/// Elastic Beanstalk's own zone, which leads the name the environment taking it
/// then publishes as its own `CNAME`.
#[tokio::test]
async fn the_name_a_prefix_reserves_is_the_prefix_then_the_region() {
    let emulator = Emulator::new();
    // The longest prefix the model admits, bound here so the rows stay literal.
    let longest = "z".repeat(63);
    let rows = NAME_ROWS.iter().map(|row| (row.case, row.prefix.to_string(), row.region)).chain([(
        "the longest prefix the model admits",
        longest,
        TEST_REGION,
    )]);
    for (case, prefix, region) in rows {
        let answer = emulator
            .call_in_region(region, "CheckDNSAvailability", &[("CNAMEPrefix", &prefix)])
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from CheckDNSAvailability, got {} and body {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.expect("Available", case),
            "true",
            "case {case:?}: nothing reserves {prefix:?} in {region}, got {}",
            answer.body
        );
        let reported = answer.expect("FullyQualifiedCNAME", case);
        assert_reserved_cname(case, reported, region, &prefix);
    }
}

/// RULE: a swap moves each NAME between the two environments — so the application
/// answering at a name a client holds is the other environment's, while each
/// environment's own address still reaches its own — and it transfers neither
/// prefix's reservation, so both prefixes report available afterwards.
#[tokio::test]
async fn a_swap_moves_each_address_and_releases_both_prefixes() {
    let case = "a blue/green cut-over";
    let emulator = Emulator::with_object_storage();
    published(&emulator, case, "v-blue", &[]).await;
    published(&emulator, case, "v-green", &[]).await;
    launched(&emulator, case, "cutover-blue", "v-blue", &[]).await;
    launched(&emulator, case, "cutover-green", "v-green", &[]).await;

    // What each environment publishes, and which application answers there.
    let blue = published_address(&emulator, case, "cutover-blue", Member::Cname).await;
    let green = published_address(&emulator, case, "cutover-green", Member::Cname).await;
    let blue_own = published_address(&emulator, case, "cutover-blue", Member::Endpoint).await;
    assert_ne!(
        blue, green,
        "case {case:?}: the two environments must publish different names"
    );
    let blue_boot = boot_at(&emulator, case, &blue).await;
    let green_boot = boot_at(&emulator, case, &green).await;
    assert_ne!(
        blue_boot, green_boot,
        "case {case:?}: the two environments must run two applications"
    );
    assert_eq!(
        boot_at(&emulator, case, &blue_own).await,
        blue_boot,
        "case {case:?}: an environment's own address reaches its own application"
    );

    let swapped = emulator
        .call(
            "SwapEnvironmentCNAMEs",
            &[
                ("SourceEnvironmentName", "cutover-blue"),
                ("DestinationEnvironmentName", "cutover-green"),
            ],
        )
        .await;
    assert_eq!(
        swapped.status, 200,
        "case {case:?}: expected 200 from SwapEnvironmentCNAMEs, got {} and body {}",
        swapped.status, swapped.body
    );

    // Each environment now publishes the name the other was reached at …
    assert_eq!(
        published_address(&emulator, case, "cutover-blue", Member::Cname).await,
        green,
        "case {case:?}: the swap must hand blue the name green was reached at"
    );
    assert_eq!(
        published_address(&emulator, case, "cutover-green", Member::Cname).await,
        blue,
        "case {case:?}: the swap must hand green the name blue was reached at"
    );
    // … and the traffic follows: the name that was blue's is answered by
    // green's application and the other way round, which is the whole point of
    // the operation.
    assert_eq!(
        boot_at(&emulator, case, &blue).await,
        green_boot,
        "case {case:?}: after the swap the name blue published must be answered by green's \
         application"
    );
    assert_eq!(
        boot_at(&emulator, case, &green).await,
        blue_boot,
        "case {case:?}: after the swap the name green published must be answered by blue's \
         application"
    );
    // Only the names moved: blue's own address is where it was and still reaches
    // blue's application.
    assert_eq!(
        published_address(&emulator, case, "cutover-blue", Member::Endpoint).await,
        blue_own,
        "case {case:?}: the swap must leave blue's own address where it was"
    );
    assert_eq!(
        boot_at(&emulator, case, &blue_own).await,
        blue_boot,
        "case {case:?}: blue's own address still reaches blue's application"
    );

    // And neither prefix's RESERVATION travelled with the name: both report
    // available, each naming the name it forms.
    for prefix in ["cutover-blue", "cutover-green"] {
        let answer = emulator
            .call("CheckDNSAvailability", &[("CNAMEPrefix", prefix)])
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from CheckDNSAvailability, got {} and body {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.expect("Available", case),
            "true",
            "case {case:?}: the swap released {prefix:?}, got {}",
            answer.body
        );
        assert_reserved_cname(
            case,
            answer.expect("FullyQualifiedCNAME", case),
            TEST_REGION,
            prefix,
        );
    }
}
