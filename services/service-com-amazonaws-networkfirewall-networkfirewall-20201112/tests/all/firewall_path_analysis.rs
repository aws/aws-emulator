// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FIREWALL a Reachability Analyzer analysis reports on the path.
//!
//! RULE under test: a path whose route is resolved to a firewall endpoint crosses that
//! firewall, so the analysis of it reports the firewall as a component of the forward path —
//! named by the firewall's own ARN — carrying the rule of the attached policy that decided the
//! packet and, as an additional detail, the rule groups the analysis could not evaluate against
//! it and that would have been evaluated first; a packet the firewall stops makes the path
//! unreachable and names that firewall as the component a feasible path goes through
//! (`AlternatePathHints`), and a path whose route names no firewall endpoint reports no
//! firewall at all.
//!
//! A path analysis offers a firewall a five-tuple and no application-layer request, because a
//! path states none: a rule group whose criteria are the DOMAINS a flow names therefore states
//! nothing the analysed packet can be held to, which is exactly the group the detail reports.
//!
//! Amazon EC2 is mounted beside Network Firewall on ONE engine, as the assembled emulator mounts
//! them: the VPC, the subnets, the interfaces, the route tables and the analysis itself are all
//! EC2's resources, while the firewall, its policy and its rule groups are this service's — the
//! verdict on the path is computed off those live records through the shared register of
//! firewall-endpoint decisions, so nothing of the rules is copied into the analysis.
//!
//! The suite is a table: each row is one packet in the class the rule covers, and every
//! assertion names its row and the actual value.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::harness::{availability_zones, string_at, Harness, REGION};

/// How long a test waits for a CONDITION the clock owes before giving up. Far above the spans
/// the emulator owes a firewall and an analysis, because what each wait below loops on is the
/// state the emulator reports, never an elapsed time.
const CONDITION_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The address range the test's VPC holds.
const VPC_CIDR: &str = "10.77.0.0/16";

/// The subnet the firewall's own endpoint is instantiated in.
const FIREWALL_CIDR: &str = "10.77.0.0/28";

/// The subnet the analysed packet leaves from, and the address its interface answers at.
const SOURCE_CIDR: &str = "10.77.1.0/24";
const SOURCE_ADDRESS: &str = "10.77.1.10";

/// The subnet it is addressed to, and the address of the interface there.
const DESTINATION_CIDR: &str = "10.77.2.0/24";
const DESTINATION_ADDRESS: &str = "10.77.2.10";

/// A pair of subnets whose route tables name NO firewall endpoint, which is the control for the
/// rule: a path between them crosses no firewall.
const BYPASS_SOURCE_CIDR: &str = "10.77.3.0/24";
const BYPASS_SOURCE_ADDRESS: &str = "10.77.3.10";
const BYPASS_DESTINATION_CIDR: &str = "10.77.4.0/24";
const BYPASS_DESTINATION_ADDRESS: &str = "10.77.4.10";

/// The port the policy's own PASS rule names, and a port it does not.
const PASSED_PORT: i32 = 443;
const UNPASSED_PORT: i32 = 8443;

/// The `Protocol` a stateful rule header names TCP by
/// (`smithy_query(query="shape",shape="StatefulRuleProtocol")`).
const TCP: &str = "TCP";

/// The `AdditionalDetail$AdditionalDetailType` the rule groups an analysis could not evaluate
/// are reported under, and the `RuleGroupTypePair$RuleGroupType` of a domain list group: "the
/// rule group type. The possible values are `Domain List` and `Suricata`"
/// (`com.amazonaws.ec2#RuleGroupTypePair`).
const UNSUPPORTED_HIGHER_PRIORITY: &str = "FIREWALL_UNSUPPORTED_HIGHER_PRIORITY_RULE_GROUP_TYPE";
const DOMAIN_LIST: &str = "Domain List";

/// The analysis status tokens a start and its end report
/// (`com.amazonaws.ec2#AnalysisStatus`).
const RUNNING: &str = "running";
const SUCCEEDED: &str = "succeeded";

/// One network the test builds, as Amazon EC2 minted it.
struct Network {
    vpc_id: String,
    firewall_subnet: String,
    subnets: Vec<String>,
}

/// Create the test's network in `ec2`: the VPC and its five subnets, the firewall's own first.
///
/// Every subnet is placed in the SAME Availability Zone: a firewall takes one subnet per zone
/// and this one takes a single subnet, while which zone an analysed interface sits in decides
/// nothing about the path.
async fn create_network(ec2: &::aws_sdk_ec2::Client, case: &str) -> Network {
    let created = ec2
        .create_vpc()
        .cidr_block(VPC_CIDR)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EC2 must create the VPC: {error:?}"));
    let vpc_id = created
        .vpc()
        .and_then(::aws_sdk_ec2::types::Vpc::vpc_id)
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must report the VPC it minted"))
        .to_string();
    let zones = availability_zones(ec2, case).await;
    let zone = zones
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: {REGION} must have an Availability Zone"))
        .clone();
    let mut subnets: Vec<String> = Vec::new();
    for cidr in [
        FIREWALL_CIDR,
        SOURCE_CIDR,
        DESTINATION_CIDR,
        BYPASS_SOURCE_CIDR,
        BYPASS_DESTINATION_CIDR,
    ] {
        let created = ec2
            .create_subnet()
            .vpc_id(&vpc_id)
            .cidr_block(cidr)
            .availability_zone(&zone)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: EC2 must create the subnet {cidr}: {error:?}")
            });
        subnets.push(
            created
                .subnet()
                .and_then(::aws_sdk_ec2::types::Subnet::subnet_id)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: CreateSubnet must report the subnet it minted")
                })
                .to_string(),
        );
    }
    Network {
        vpc_id,
        firewall_subnet: subnets[0].clone(),
        subnets,
    }
}

/// A network interface of `subnet_id` answering at `address`, as the id EC2 minted.
async fn create_interface(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    subnet_id: &str,
    address: &str,
) -> String {
    let created = ec2
        .create_network_interface()
        .subnet_id(subnet_id)
        .private_ip_address(address)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must create an interface at {address}: {error:?}")
        });
    created
        .network_interface()
        .and_then(::aws_sdk_ec2::types::NetworkInterface::network_interface_id)
        .unwrap_or_else(|| {
            panic!("case {case:?}: CreateNetworkInterface must report the interface it minted")
        })
        .to_string()
}

/// Create a STATEFUL DOMAIN LIST rule group named `name` — a denylist over the domains
/// `targets`, matched in the `Host` header of HTTP traffic and in the name a client states in a
/// TLS handshake — and answer its ARN.
async fn create_domain_list_group(harness: &Harness, case: &str, name: &str) -> String {
    let (status, body) = harness
        .call(
            "CreateRuleGroup",
            &json!({
                "RuleGroupName": name,
                "Type": "STATEFUL",
                "Capacity": 100,
                "RuleGroup": {
                    "RulesSource": {
                        "RulesSourceList": {
                            "Targets": [".example.com"],
                            "TargetTypes": ["TLS_SNI", "HTTP_HOST"],
                            "GeneratedRulesType": "DENYLIST",
                        },
                    },
                    "StatefulRuleOptions": { "RuleOrder": "STRICT_ORDER" },
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRuleGroup must be served for the domain list, got {status} {body:?}"
    );
    string_at(&body, &["RuleGroupResponse", "RuleGroupArn"]).to_string()
}

/// Create a STATEFUL five-tuple rule group named `name` whose only rule PASSES TCP traffic from
/// `source` to `destination` on `port`, and answer its ARN.
async fn create_five_tuple_group(
    harness: &Harness,
    case: &str,
    name: &str,
    source: &str,
    destination: &str,
    port: i32,
) -> String {
    let (status, body) = harness
        .call(
            "CreateRuleGroup",
            &json!({
                "RuleGroupName": name,
                "Type": "STATEFUL",
                "Capacity": 100,
                "RuleGroup": {
                    "RulesSource": {
                        "StatefulRules": [{
                            "Action": "PASS",
                            "Header": {
                                "Protocol": TCP,
                                "Source": source,
                                "SourcePort": "ANY",
                                "Direction": "FORWARD",
                                "Destination": destination,
                                "DestinationPort": port.to_string(),
                            },
                            "RuleOptions": [{ "Keyword": "sid", "Settings": ["1"] }],
                        }],
                    },
                    "StatefulRuleOptions": { "RuleOrder": "STRICT_ORDER" },
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRuleGroup must be served for the five-tuple group, got {status} \
         {body:?}"
    );
    string_at(&body, &["RuleGroupResponse", "RuleGroupArn"]).to_string()
}

/// The firewall the test analyses through: a STRICT_ORDER policy whose stateless default actions
/// are `stateless_defaults`, which references `groups` at the priority each entry carries and
/// drops what no stateful rule passed. Answers `(firewall ARN, endpoint id)` once the firewall is
/// `READY`.
async fn create_firewall(
    harness: &Harness,
    case: &str,
    name: &str,
    vpc_id: &str,
    subnet_id: &str,
    stateless_defaults: &[&str],
    groups: &[(i32, String)],
) -> (String, String) {
    let references: Vec<Value> = groups
        .iter()
        .map(|(priority, arn)| json!({ "ResourceArn": arn, "Priority": priority }))
        .collect();
    let (status, body) = harness
        .call(
            "CreateFirewallPolicy",
            &json!({
                "FirewallPolicyName": name,
                "FirewallPolicy": {
                    "StatelessDefaultActions": stateless_defaults,
                    "StatelessFragmentDefaultActions": stateless_defaults,
                    "StatefulEngineOptions": { "RuleOrder": "STRICT_ORDER" },
                    "StatefulDefaultActions": ["aws:drop_strict"],
                    "StatefulRuleGroupReferences": references,
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateFirewallPolicy must be served, got {status} {body:?}"
    );
    let policy_arn = string_at(&body, &["FirewallPolicyResponse", "FirewallPolicyArn"]).to_string();
    let (status, body) = harness
        .call(
            "CreateFirewall",
            &json!({
                "FirewallName": name,
                "FirewallPolicyArn": policy_arn,
                "VpcId": vpc_id,
                "SubnetMappings": [{ "SubnetId": subnet_id }],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateFirewall must be served, got {status} {body:?}"
    );
    let firewall_arn = string_at(&body, &["Firewall", "FirewallArn"]).to_string();
    let endpoint_id = ready_endpoint(harness, case, &firewall_arn).await;
    (firewall_arn, endpoint_id)
}

/// Poll `DescribeFirewall` until the firewall reports `READY`, and answer the endpoint id its
/// one attachment carries.
///
/// The condition is looked at AGAIN in a loop rather than waited out, so nothing here depends on
/// how fast the host runs.
async fn ready_endpoint(harness: &Harness, case: &str, firewall_arn: &str) -> String {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let (status, body) = harness
            .call("DescribeFirewall", &json!({ "FirewallArn": firewall_arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeFirewall must be served, got {status} {body:?}"
        );
        let state = body
            .get("FirewallStatus")
            .and_then(|status| status.get("Status"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if state == "READY" {
            let endpoint = body
                .get("FirewallStatus")
                .and_then(|status| status.get("SyncStates"))
                .and_then(Value::as_object)
                .unwrap_or_else(|| panic!("case {case:?}: a READY firewall reports SyncStates"))
                .values()
                .filter_map(|sync_state| sync_state.get("Attachment"))
                .filter_map(|attachment| attachment.get("EndpointId"))
                .filter_map(Value::as_str)
                .next()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a READY attachment reports its EndpointId")
                });
            return endpoint.to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the firewall never reported READY, it reports {state:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a route table for `subnet_id` and, where `through_endpoint` names one, a route sending
/// `destination_cidr` through that firewall endpoint.
async fn route_subnet(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    vpc_id: &str,
    subnet_id: &str,
    destination_cidr: &str,
    through_endpoint: Option<&str>,
) {
    let created = ec2
        .create_route_table()
        .vpc_id(vpc_id)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EC2 must create a route table: {error:?}"));
    let route_table_id = created
        .route_table()
        .and_then(::aws_sdk_ec2::types::RouteTable::route_table_id)
        .unwrap_or_else(|| {
            panic!("case {case:?}: CreateRouteTable must report the table it minted")
        })
        .to_string();
    ec2.associate_route_table()
        .route_table_id(&route_table_id)
        .subnet_id(subnet_id)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must associate {subnet_id} with its table: {error:?}")
        });
    if let Some(endpoint_id) = through_endpoint {
        ec2.create_route()
            .route_table_id(&route_table_id)
            .destination_cidr_block(destination_cidr)
            .vpc_endpoint_id(endpoint_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: EC2 must route {destination_cidr} through {endpoint_id}: \
                     {error:?}"
                )
            });
    }
}

/// The stateful rule ONE firewall component reports, as the assertions below read it: the rule
/// group it is in, the action it states, and the destination ports it names.
type ReportedRule = (Option<String>, Option<String>, Vec<(i32, i32)>);

/// What one analysis reported about the firewall on its path.
#[derive(Debug, Default, PartialEq, Eq)]
struct FirewallOnPath {
    /// Every forward-path component whose `Component.Arn` names the firewall, as the rule it
    /// carries ([`ReportedRule`]).
    crossings: Vec<ReportedRule>,
    /// The `(rule group ARN, action)` of the STATELESS rule each of those components reports —
    /// empty where the stateful stage is what decided the packet.
    stateless_verdicts: Vec<(Option<String>, Option<String>)>,
    /// The `(detail type, rule group ARN, rule group type)` triples the firewall component
    /// reports as additional details.
    details: Vec<(String, String, String)>,
    /// The `(component id, component ARN)` pairs the analysis names as alternate path hints.
    hints: Vec<(String, String)>,
}

/// Analyse the path from `source` to `destination` for TCP `port`, and answer
/// `(status, NetworkPathFound, what it reported about `firewall_arn`)`.
///
/// The analysis's end is a transition the CLOCK owes, so the describe is looked at again in a
/// loop until the analysis is no longer running.
async fn analyse(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    source: &str,
    destination: &str,
    port: i32,
    firewall_arn: &str,
) -> (String, Option<bool>, FirewallOnPath) {
    let path = ec2
        .create_network_insights_path()
        .source(source)
        .destination(destination)
        .protocol(::aws_sdk_ec2::types::Protocol::Tcp)
        .destination_port(port)
        .client_token(format!("path-{case}-{port}"))
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EC2 must create the path: {error:?}"));
    let path_id = path
        .network_insights_path()
        .and_then(::aws_sdk_ec2::types::NetworkInsightsPath::network_insights_path_id)
        .unwrap_or_else(|| {
            panic!("case {case:?}: CreateNetworkInsightsPath must report the path it minted")
        })
        .to_string();
    let started = ec2
        .start_network_insights_analysis()
        .network_insights_path_id(&path_id)
        .client_token(format!("analysis-{case}-{port}"))
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EC2 must start the analysis: {error:?}"));
    let analysis_id = started
        .network_insights_analysis()
        .and_then(::aws_sdk_ec2::types::NetworkInsightsAnalysis::network_insights_analysis_id)
        .unwrap_or_else(|| {
            panic!("case {case:?}: StartNetworkInsightsAnalysis must report the analysis it minted")
        })
        .to_string();

    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let described = ec2
            .describe_network_insights_analyses()
            .network_insights_analysis_ids(&analysis_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: EC2 must describe the analysis: {error:?}")
            });
        let analysis = described
            .network_insights_analyses()
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the describe must report the analysis"))
            .clone();
        let status = analysis
            .status()
            .map(|status| status.as_str().to_string())
            .unwrap_or_default();
        if status != RUNNING {
            let mut reported = FirewallOnPath::default();
            for component in analysis.forward_path_components() {
                let names_the_firewall = component
                    .component()
                    .and_then(::aws_sdk_ec2::types::AnalysisComponent::arn)
                    == Some(firewall_arn);
                if !names_the_firewall {
                    continue;
                }
                let rule = component.firewall_stateful_rule();
                reported.crossings.push((
                    rule.and_then(::aws_sdk_ec2::types::FirewallStatefulRule::rule_group_arn)
                        .map(str::to_string),
                    rule.and_then(::aws_sdk_ec2::types::FirewallStatefulRule::rule_action)
                        .map(str::to_string),
                    rule.map(|rule| {
                        rule.destination_ports()
                            .iter()
                            .map(|range| (range.from().unwrap_or(-1), range.to().unwrap_or(-1)))
                            .collect()
                    })
                    .unwrap_or_default(),
                ));
                if let Some(stateless) = component.firewall_stateless_rule() {
                    reported.stateless_verdicts.push((
                        stateless.rule_group_arn().map(str::to_string),
                        stateless.rule_action().map(str::to_string),
                    ));
                }
                for detail in component.additional_details() {
                    for pair in detail.rule_group_type_pairs() {
                        reported.details.push((
                            detail.additional_detail_type().unwrap_or_default().to_string(),
                            pair.rule_group_arn().unwrap_or_default().to_string(),
                            pair.rule_group_type().unwrap_or_default().to_string(),
                        ));
                    }
                }
            }
            reported.hints = analysis
                .alternate_path_hints()
                .iter()
                .map(|hint| {
                    (
                        hint.component_id().unwrap_or_default().to_string(),
                        hint.component_arn().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            return (status, analysis.network_path_found(), reported);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the analysis {analysis_id} never ended, it reports {status:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the packet analysed, and what the analysis has to report about the firewall.
struct Row {
    case: &'static str,
    /// Whether the path runs between the interfaces whose subnets route each other through the
    /// firewall endpoint, or between the pair whose tables name no endpoint at all.
    through_the_firewall: bool,
    /// The destination port of the analysed packet.
    port: i32,
    /// Whether the destination has to be reachable.
    reachable: bool,
    /// Whether the firewall has to report the policy's PASS rule as what decided the packet.
    passed_by_a_rule: bool,
}

/// RULE, end to end: the firewall a route resolves to is a component of the forward path,
/// carrying the verdict of its own policy and the groups the analysis could not evaluate; a
/// packet it stops makes the path unreachable and names the firewall as the component to look
/// at; and a path routed through no endpoint crosses no firewall.
///
/// The rows differ along what the rule generalises over: the port the policy's rule does and
/// does not name — the one the lower-priority five-tuple group passes and one only the policy's
/// own default action decides — and whether the path's route names the firewall endpoint at all.
#[tokio::test]
async fn the_forward_path_reports_the_firewall_its_route_resolves_to() {
    let case = "a path routed through a firewall endpoint";
    let harness = Harness::with_ec2();
    let ec2 = harness.ec2();
    let network = create_network(&ec2, case).await;
    // Priority 1 states its criteria over the DOMAINS a flow names, which a path states none of;
    // priority 2 states a five-tuple, which every analysed packet carries.
    let domain_list = create_domain_list_group(&harness, case, "blocked-domains").await;
    let five_tuple = create_five_tuple_group(
        &harness,
        case,
        "passes-443",
        SOURCE_CIDR,
        DESTINATION_CIDR,
        PASSED_PORT,
    )
    .await;
    let (firewall_arn, endpoint_id) = create_firewall(
        &harness,
        case,
        "analysed",
        &network.vpc_id,
        &network.firewall_subnet,
        &["aws:forward_to_sfe"],
        &[(1, domain_list.clone()), (2, five_tuple.clone())],
    )
    .await;

    // The analysed pair's subnets route each other's block through the endpoint; the control
    // pair's tables name no endpoint, so the VPC's own local route carries their packets.
    for (subnet, destination) in [
        (&network.subnets[1], DESTINATION_CIDR),
        (&network.subnets[2], SOURCE_CIDR),
    ] {
        route_subnet(
            &ec2,
            case,
            &network.vpc_id,
            subnet,
            destination,
            Some(&endpoint_id),
        )
        .await;
    }
    for subnet in [&network.subnets[3], &network.subnets[4]] {
        route_subnet(&ec2, case, &network.vpc_id, subnet, VPC_CIDR, None).await;
    }

    let source = create_interface(&ec2, case, &network.subnets[1], SOURCE_ADDRESS).await;
    let destination =
        create_interface(&ec2, case, &network.subnets[2], DESTINATION_ADDRESS).await;
    let bypass_source =
        create_interface(&ec2, case, &network.subnets[3], BYPASS_SOURCE_ADDRESS).await;
    let bypass_destination =
        create_interface(&ec2, case, &network.subnets[4], BYPASS_DESTINATION_ADDRESS).await;

    let rows = [
        Row {
            case: "the port the policy's own rule passes",
            through_the_firewall: true,
            port: PASSED_PORT,
            reachable: true,
            passed_by_a_rule: true,
        },
        Row {
            case: "a port no rule of the policy passes",
            through_the_firewall: true,
            port: UNPASSED_PORT,
            reachable: false,
            passed_by_a_rule: false,
        },
        Row {
            case: "a path whose route names no firewall endpoint",
            through_the_firewall: false,
            port: PASSED_PORT,
            reachable: true,
            passed_by_a_rule: false,
        },
    ];

    for row in rows {
        let (from, to) = if row.through_the_firewall {
            (&source, &destination)
        } else {
            (&bypass_source, &bypass_destination)
        };
        let (status, found, reported) =
            analyse(&ec2, row.case, from, to, row.port, &firewall_arn).await;
        assert_eq!(
            (status.as_str(), found),
            (SUCCEEDED, Some(row.reachable)),
            "case {case:?}/{row:?}: expected a succeeded analysis whose verdict follows the \
             firewall, got {status:?} / {found:?} with {reported:?}",
            row = row.case
        );

        if !row.through_the_firewall {
            assert_eq!(
                (reported.crossings.len(), reported.details.len()),
                (0, 0),
                "case {row:?}: a path routed through no endpoint crosses no firewall, got \
                 {reported:?}",
                row = row.case
            );
            continue;
        }

        // The firewall is on the path exactly ONCE: the route of the source's own subnet is what
        // sends the packet to it, however many tables name the endpoint.
        assert_eq!(
            reported.crossings.len(),
            1,
            "case {row:?}: expected the path to cross the firewall once, got {reported:?}",
            row = row.case
        );
        let expected_rule = row.passed_by_a_rule.then(|| {
            (
                Some(five_tuple.clone()),
                Some("pass".to_string()),
                vec![(PASSED_PORT, PASSED_PORT)],
            )
        });
        assert_eq!(
            reported.crossings.first().cloned(),
            Some(expected_rule.unwrap_or((None, None, Vec::new()))),
            "case {row:?}: expected the rule that decided the packet on the firewall component, \
             got {reported:?}",
            row = row.case
        );

        // The higher-priority domain list could not be evaluated against a packet that carries
        // no request, so the component reports it as the group whose verdict is unknown.
        assert_eq!(
            reported.details,
            vec![(
                UNSUPPORTED_HIGHER_PRIORITY.to_string(),
                domain_list.clone(),
                DOMAIN_LIST.to_string(),
            )],
            "case {row:?}: expected the unevaluated domain list reported once, got {reported:?}",
            row = row.case
        );

        // A packet the firewall stopped names that firewall as the component a feasible path
        // goes through; one it passed leaves nothing to point a client at.
        let expected_hints = if row.reachable {
            Vec::new()
        } else {
            vec![("analysed".to_string(), firewall_arn.clone())]
        };
        assert_eq!(
            reported.hints, expected_hints,
            "case {row:?}: expected the alternate path hints {expected_hints:?}, got {reported:?}",
            row = row.case
        );

        // The STAGE that decided is the one reported: this policy forwards every packet to the
        // stateful engine, so no stateless rule decided any of these packets.
        assert_eq!(
            reported.stateless_verdicts,
            Vec::new(),
            "case {row:?}: expected the stateful stage to be what decided, got {reported:?}",
            row = row.case
        );
    }
}

/// RULE, the other stage: a packet the STATELESS stage decides is reported by that stage's own
/// rule on the firewall component — and a packet the policy's stateless DEFAULT actions decided
/// names no rule group and no criteria, only the action that decided it.
///
/// The rows differ along the stateless default the policy states: the one that permits a packet
/// and the one that blocks it, which is what the verdict of the path follows.
#[tokio::test]
async fn the_forward_path_reports_the_stateless_verdict_that_decided_the_packet() {
    // (case, the policy's stateless default actions, the action reported, whether the path is
    //  reachable)
    let rows: [(&str, &str, &str, bool); 2] = [
        ("a policy whose stateless default permits", "aws:pass", "pass", true),
        ("a policy whose stateless default blocks", "aws:drop", "drop", false),
    ];

    for (case, default_action, reported_action, reachable) in rows {
        // One emulator per row, so each row's network, firewall and analysis are its own.
        let harness = Harness::with_ec2();
        let ec2 = harness.ec2();
        let network = create_network(&ec2, case).await;
        let (firewall_arn, endpoint_id) = create_firewall(
            &harness,
            case,
            "stateless",
            &network.vpc_id,
            &network.firewall_subnet,
            &[default_action],
            &[],
        )
        .await;
        for (subnet, destination) in [
            (&network.subnets[1], DESTINATION_CIDR),
            (&network.subnets[2], SOURCE_CIDR),
        ] {
            route_subnet(
                &ec2,
                case,
                &network.vpc_id,
                subnet,
                destination,
                Some(&endpoint_id),
            )
            .await;
        }
        let source = create_interface(&ec2, case, &network.subnets[1], SOURCE_ADDRESS).await;
        let destination =
            create_interface(&ec2, case, &network.subnets[2], DESTINATION_ADDRESS).await;

        let (status, found, reported) = analyse(
            &ec2,
            case,
            &source,
            &destination,
            PASSED_PORT,
            &firewall_arn,
        )
        .await;
        assert_eq!(
            (status.as_str(), found),
            (SUCCEEDED, Some(reachable)),
            "case {case:?}: expected a succeeded analysis whose verdict follows the stateless \
             default, got {status:?} / {found:?} with {reported:?}"
        );
        assert_eq!(
            reported.stateless_verdicts,
            vec![(None, Some(reported_action.to_string()))],
            "case {case:?}: expected the stateless verdict reported once, with no rule group, \
             got {reported:?}"
        );
        // The stage that did NOT decide reports nothing: the firewall's one component carries
        // the stateless verdict and no stateful rule.
        assert_eq!(
            reported.crossings,
            vec![(None, None, Vec::new())],
            "case {case:?}: expected no stateful rule beside the stateless verdict, got \
             {reported:?}"
        );
    }
}
