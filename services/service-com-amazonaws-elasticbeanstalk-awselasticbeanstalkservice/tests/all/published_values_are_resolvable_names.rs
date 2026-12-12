// SPDX-License-Identifier: CC0-1.0

//! The published `CNAME` and `EndpointURL` as values a client RESOLVES, over this
//! service's awsQuery surface.
//!
//! RULE under test: each of the two values an environment publishes to be reached
//! at is a DNS name or an address literal, so neither carries a port or a path —
//! `EnvironmentDescription$CNAME` is "the URL to the CNAME for this environment"
//! (target `DNSCname` @length 1..255) and `EndpointURL` is "for load-balanced,
//! autoscaling environments, the URL to the LoadBalancer. For single-instance
//! environments, the IP address of the instance"
//! (`smithy_query(query="operation", operation="DescribeEnvironments")`). The
//! CNAME's FIRST dot-separated label is the CNAME prefix the environment holds,
//! followed by a label of the environment's own, its Region and the service's own
//! zone, which is what makes the prefix recoverable as `CNAME.split('.')[0]` and
//! feedable straight back into
//! `CheckDNSAvailability` (whose `CNAMEPrefix` is @length 4..63 and whose
//! `FullyQualifiedCNAME` is "the fully qualified CNAME to reserve when
//! CreateEnvironment is called with the provided prefix").
//!
//! Every DNS and CNAME-swap workflow starts from that first label: a client builds
//! a DNS alias from it, sets a `Host` header, configures a health check, or hands
//! the prefix back to `CheckDNSAvailability` or `SwapEnvironmentCNAMEs`. A value
//! carrying a port separator and path separators has a host literal's first octet
//! where the label belongs, so each of those fails at its first step.
//!
//! The rows span what the rule generalises over: whether the launch supplied the
//! CNAME prefix or left it to be generated, the prefix's length at both ends of the
//! `DNSCnamePrefix` @length(4, 63) bound, its case (DNS compares labels
//! case-insensitively), the Region (the same prefix in two Regions is two names),
//! and whether the environment sits behind a load balancer or runs as a single
//! instance — which is what decides which of the `EndpointURL`'s two documented
//! forms it takes.
//!
//! WHERE this emulator answers the traffic sent to either value is the listener's
//! question and `published_host_identities.rs`'s subject; what this suite holds is
//! the FORM of the published value and the prefix a client reads back out of it.
//!
//! The HTTP harness is the one `all/lifecycle.rs` owns in this same test binary.

use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};
use crate::lifecycle::{CNAME_ZONE, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "published-form-app";

/// The modelled length bounds of `DNSCname`, the shape the `CNAME` member targets.
const DNS_CNAME_LENGTH: std::ops::RangeInclusive<usize> = 1..=255;

/// The published bounds of `DNSCnamePrefix`, the shape `CNAMEPrefix` targets, which
/// the first label of a published CNAME has to be within for a client to feed it
/// back.
const PREFIX_LENGTH: std::ops::RangeInclusive<usize> = 4..=63;

/// The configuration-option namespace and option that say whether an environment
/// sits behind a load balancer, from Elastic Beanstalk's published
/// configuration-option reference: "EnvironmentType: Set to SingleInstance to
/// launch one EC2 instance with no load balancer", whose documented default is
/// `LoadBalanced`.
const NAMESPACE_ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";
/// See [`NAMESPACE_ENVIRONMENT`].
const OPTION_ENVIRONMENT_TYPE: &str = "EnvironmentType";

/// One launch, and the prefix the name it publishes must carry.
struct FormRow {
    case: &'static str,
    region: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch supplies, or `None` for a launch that leaves it
    /// to be generated ("if not specified, the CNAME is generated automatically by
    /// appending a random alphanumeric string to the environment name").
    cname_prefix: Option<String>,
    /// The `EnvironmentType` the launch sets, or `None` to leave the documented
    /// default in force.
    environment_type: Option<&'static str>,
}

/// The rows, one per form the rule generalises over.
fn rows() -> Vec<FormRow> {
    vec![
        FormRow {
            case: "a supplied prefix, behind the default load balancer",
            region: TEST_REGION,
            environment_name: "form-supplied",
            cname_prefix: Some("form-supplied-site".to_string()),
            environment_type: None,
        },
        FormRow {
            case: "a generated prefix",
            region: TEST_REGION,
            environment_name: "form-generated",
            cname_prefix: None,
            environment_type: None,
        },
        FormRow {
            case: "a prefix at the length trait's minimum",
            region: TEST_REGION,
            environment_name: "form-shortest",
            cname_prefix: Some("abcd".to_string()),
            environment_type: None,
        },
        FormRow {
            case: "a prefix at the length trait's maximum",
            region: TEST_REGION,
            environment_name: "form-longest",
            cname_prefix: Some("q".repeat(*PREFIX_LENGTH.end())),
            environment_type: None,
        },
        FormRow {
            case: "a prefix in mixed case",
            region: TEST_REGION,
            environment_name: "form-mixed",
            cname_prefix: Some("Form-MIXED-Case".to_string()),
            environment_type: None,
        },
        FormRow {
            case: "another Region",
            region: "eu-central-1",
            environment_name: "form-elsewhere",
            cname_prefix: Some("form-supplied-site".to_string()),
            environment_type: None,
        },
        FormRow {
            case: "a single instance, with no load balancer in front of it",
            region: TEST_REGION,
            environment_name: "form-single",
            cname_prefix: Some("form-single-site".to_string()),
            environment_type: Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
        },
    ]
}

/// Call `action` signed for `region`, failing the named case unless it answered
/// 200.
async fn ok_in(
    emulator: &Emulator,
    case: &str,
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> Answer {
    let answer = emulator.call_in_region(region, action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

/// Hold `value` to being a value a client can RESOLVE: no scheme, no port and no
/// path, none of which a DNS name or an address literal carries.
fn assert_resolvable(case: &str, member: &str, value: &str) {
    for forbidden in [':', '/', ' '] {
        assert!(
            !value.contains(forbidden),
            "case {case:?}: the published {member} is resolved as given, so it carries no \
             {forbidden:?}, got {value:?}"
        );
    }
}

/// RULE: the published `CNAME` is the DNS name the environment's prefix forms —
/// that prefix as its first label, then a label of the environment's own, then the
/// Region and the service's zone — the published `EndpointURL` is the host of the
/// load balancer in front of the environment or the address of its instance,
/// neither carries a port or a path, and the prefix read back out of the first
/// label is one `CheckDNSAvailability` reports this environment holds.
#[tokio::test]
async fn the_published_pair_is_resolved_as_published() {
    let emulator = Emulator::new();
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
        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", row.environment_name),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
        ];
        if let Some(prefix) = row.cname_prefix.as_deref() {
            params.push(("CNAMEPrefix", prefix));
        }
        if let Some(environment_type) = row.environment_type {
            params.push(("OptionSettings.member.1.Namespace", NAMESPACE_ENVIRONMENT));
            params.push(("OptionSettings.member.1.OptionName", OPTION_ENVIRONMENT_TYPE));
            params.push(("OptionSettings.member.1.Value", environment_type));
        }
        ok_in(&emulator, case, row.region, "CreateEnvironment", &params).await;
        // The resources the published `EndpointURL` names are provisioned by the
        // launch, so the environment is waited on as the CONDITION it reaches,
        // never as a fixed time.
        wait_for_status(&emulator, case, row.environment_name, eb::state::STATUS_READY).await;

        let described = ok_in(
            &emulator,
            case,
            row.region,
            "DescribeEnvironments",
            &[("EnvironmentNames.member.1", row.environment_name)],
        )
        .await;
        let cname = described
            .expect("Environments/member/CNAME", case)
            .to_string();
        let endpoint = described
            .expect("Environments/member/EndpointURL", case)
            .to_string();

        // Both are values a client resolves as given.
        assert_resolvable(case, "CNAME", &cname);
        assert_resolvable(case, "EndpointURL", &endpoint);
        assert!(
            DNS_CNAME_LENGTH.contains(&cname.len()),
            "case {case:?}: expected a CNAME within the modelled {DNS_CNAME_LENGTH:?}, got {} in \
             {cname:?}",
            cname.len()
        );

        // The CNAME: the prefix as the FIRST label, the environment's own label
        // behind it, then the Region and the service's own zone.
        let prefix = row
            .cname_prefix
            .clone()
            .unwrap_or_else(|| row.environment_name.to_string());
        let label = service_common::data_plane_addressing::dns_label(&prefix);
        let environment_id = described
            .expect("Environments/member/EnvironmentId", case)
            .to_string();
        assert_eq!(
            cname,
            format!(
                "{label}.{}.{}.{CNAME_ZONE}",
                eb::state::published_name_label(&environment_id),
                row.region
            ),
            "case {case:?}: the published CNAME is the name this prefix forms in this Region \
             under this environment's own label"
        );
        let first_label = cname.split('.').next().unwrap_or_default();
        assert_eq!(
            first_label, label,
            "case {case:?}: the prefix is the first label of the published CNAME, got {cname:?}"
        );
        assert!(
            PREFIX_LENGTH.contains(&first_label.chars().count()),
            "case {case:?}: the first label is a prefix a client can send back, so it is within \
             the published {PREFIX_LENGTH:?}, got {first_label:?}"
        );

        // And that label IS a prefix this service takes back: the environment holds
        // it, so the report says the name is not available.
        let checked = ok_in(
            &emulator,
            case,
            row.region,
            "CheckDNSAvailability",
            &[("CNAMEPrefix", first_label)],
        )
        .await;
        assert_eq!(
            checked.value("Available"),
            Some("false"),
            "case {case:?}: the prefix read back out of the published CNAME is the one this \
             environment holds, got body {}",
            checked.body
        );

        // The EndpointURL: the host of the load balancer in front of this
        // environment where the inventory it is MADE of reports one, and otherwise
        // the address of the instance running its application.
        let load_balancer = ok_in(
            &emulator,
            case,
            row.region,
            "DescribeEnvironmentResources",
            &[("EnvironmentName", row.environment_name)],
        )
        .await
        .value("EnvironmentResources/LoadBalancers/member/Name")
        .map(str::to_string);
        assert_eq!(
            load_balancer.is_none(),
            row.environment_type == Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
            "case {case:?}: only a single-instance environment has no load balancer, got \
             {load_balancer:?}"
        );
        match load_balancer.as_deref() {
            Some(name) => assert_eq!(
                endpoint,
                eb::state::load_balancer_host(eb::state::LOAD_BALANCER_ZONE, row.region, name),
                "case {case:?}: a load-balanced environment publishes its balancer's own host"
            ),
            None => assert!(
                endpoint.parse::<std::net::IpAddr>().is_ok(),
                "case {case:?}: a single-instance environment publishes its instance's address, \
                 got {endpoint:?}"
            ),
        }
    }
}
