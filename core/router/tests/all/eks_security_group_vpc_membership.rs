// SPDX-License-Identifier: CC0-1.0

//! Every security group an Amazon EKS cluster's `resourcesVpcConfig` names has to belong
//! to the VPC the cluster's network interfaces are created in.
//!
//! The RULE: `securityGroupIds` names the groups applied to "the cross-account elastic
//! network interfaces that Amazon EKS creates" in the cluster's subnets
//! (`VpcConfigRequest$securityGroupIds`), and a security group belongs to exactly one VPC
//! (`SecurityGroup$VpcId`), governing only interfaces of that VPC. So a group of another
//! VPC than the one those subnets sit in could never apply to the cluster, and the call is
//! refused 400 naming that group and the cluster's VPC — before any cluster exists and
//! before any update starts. It holds on both operations that carry the member:
//! `CreateCluster`, where the VPC is the one the subnets resolve to, which reports the
//! `InvalidParameterException` of a member it read the network out of; and
//! `UpdateClusterConfig`, where it is the VPC the cluster already reports ("you can't
//! change which VPC the subnets are from"), which reports `InvalidRequestException` —
//! the comparison there is against the state of the cluster being changed, not against
//! the request alone.
//!
//! The rule needs EKS and EC2 on one engine, which is why this suite lives here rather
//! than in the EKS crate: a security group is EC2's resource, so EC2 is the only thing
//! that can say which VPC one is in, and an emulator with no EC2 has nothing to ask.
//!
//! The table spans what the rule generalises over: how many groups a request names (none,
//! one, the five the member allows), WHICH VPC each group is in (two the client created
//! and the account's own default one), which VPC the cluster itself is placed in, whether
//! the offending group was created by this test or is one the account simply has, and
//! where the offender sits in the list. Each refused create is then shown to leave no
//! cluster, and each served one to report the groups it was created with.
//!
//! A SECOND table spans the same dimensions on `UpdateClusterConfig`, where the network is
//! the one the cluster already reports, and carries the boundary between the two shapes
//! that operation models: an id the account holds no group for is a fact about the
//! request's own value, so it stays the `InvalidParameterException` every operation taking
//! the member reports for it, while a group that EXISTS outside the cluster's network is
//! the `InvalidRequestException` above. Every refused update is shown to leave the
//! cluster's own groups and status as they were, and an accepted one to put the groups it
//! named on the cluster once the clock completes it.
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and
//! the requests driven — on a sized thread.
//!
//! The request harness is the test crate's own: `eks_wire` for the drivers and the answer,
//! `query_wire` for the XML readers.

use std::sync::Arc;
use std::time::Duration;

use aws_emulator_router::{build_router, InMemoryEngine};
use smithy_server_runtime::MultiServiceRouter;

use crate::eks_wire::{ec2, eks, role_arn, REGION};
use crate::query_wire::{element, elements};

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// How long one look at a cluster's status waits before looking again.
const POLL_WAIT: Duration = Duration::from_millis(100);

/// How many times a poll looks before it gives up — a deadline far above the span the
/// service owes a new cluster, so a loaded host still sees it reached.
const POLL_ATTEMPTS: usize = 300;

/// How many security groups the member allows: "You can specify up to five security
/// groups" (`CreateClusterRequest$resourcesVpcConfig`).
const MAX_SECURITY_GROUPS: usize = 5;

/// An id of EC2's security-group form that nothing in this suite mints, so the account
/// holds no security group for it. The setup checks that with EC2 itself rather than
/// assuming it.
const UNKNOWN_GROUP: &str = "sg-0c1d2e3f405162738";

/// Which of the account's networks a row draws its subnets from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Network {
    /// The first VPC this test created.
    First,
    /// A second VPC this test created, so no row is about one VPC.
    Second,
    /// The account's own default VPC, which nothing in this test created.
    Default,
}

/// Which security group a row names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    /// One of the groups this test created in the FIRST VPC, by index.
    First(usize),
    /// The group this test created in the second VPC.
    Second,
    /// The default security group of the account's default VPC — a group nothing in this
    /// test created, which the account simply has.
    AccountDefault,
    /// The id nothing holds ([`UNKNOWN_GROUP`]): the boundary of the rule, where the
    /// refusal is about the request's own value rather than about which network a group
    /// that exists governs.
    Unknown,
}

/// One row: the network a cluster is created in, the groups its `resourcesVpcConfig`
/// names, and the groups the refusal must name — EMPTY when Amazon EKS serves the create.
struct Row {
    case: &'static str,
    cluster: &'static str,
    network: Network,
    groups: &'static [Group],
    offenders: &'static [Group],
}

const ROWS: &[Row] = &[
    Row {
        case: "no security group at all",
        cluster: "sg-vpc-none",
        network: Network::First,
        groups: &[],
        offenders: &[],
    },
    Row {
        case: "one group of the cluster's own VPC",
        cluster: "sg-vpc-own-one",
        network: Network::First,
        groups: &[Group::First(0)],
        offenders: &[],
    },
    Row {
        case: "the five groups the member allows, all of the cluster's own VPC",
        cluster: "sg-vpc-own-five",
        network: Network::First,
        groups: &[
            Group::First(0),
            Group::First(1),
            Group::First(2),
            Group::First(3),
            Group::First(4),
        ],
        offenders: &[],
    },
    Row {
        case: "a group of another VPC the client created",
        cluster: "sg-vpc-other",
        network: Network::First,
        groups: &[Group::Second],
        offenders: &[Group::Second],
    },
    Row {
        case: "a group of the account's own default VPC, which this test did not create",
        cluster: "sg-vpc-account-default",
        network: Network::First,
        groups: &[Group::AccountDefault],
        offenders: &[Group::AccountDefault],
    },
    Row {
        case: "a group of the cluster's own VPC listed before one of another VPC",
        cluster: "sg-vpc-mixed",
        network: Network::First,
        groups: &[Group::First(1), Group::Second],
        offenders: &[Group::Second],
    },
    Row {
        case: "groups of TWO other VPCs, which the refusal lists in the order sent",
        cluster: "sg-vpc-two-offenders",
        network: Network::First,
        groups: &[Group::Second, Group::First(0), Group::AccountDefault],
        offenders: &[Group::Second, Group::AccountDefault],
    },
    Row {
        case: "a group of the FIRST VPC, for a cluster placed in the second",
        cluster: "sg-vpc-second-cluster",
        network: Network::Second,
        groups: &[Group::First(2)],
        offenders: &[Group::First(2)],
    },
    Row {
        case: "a created VPC's group, for a cluster placed in the account's default VPC",
        cluster: "sg-vpc-default-cluster",
        network: Network::Default,
        groups: &[Group::First(3)],
        offenders: &[Group::First(3)],
    },
    Row {
        case: "the default VPC's own group, for a cluster placed in that VPC",
        cluster: "sg-vpc-default-own",
        network: Network::Default,
        groups: &[Group::AccountDefault],
        offenders: &[],
    },
];

/// Which of the two shapes `UpdateClusterConfig` models a refused row must carry.
#[derive(Debug, Clone, Copy)]
enum Outcome {
    /// Groups that EXIST in another VPC than the one the cluster reports: the refusal
    /// names them, in the order the request listed them, and that VPC.
    OutsideVpc(&'static [Group]),
    /// An id the account holds no group for: the refusal names that id.
    Unknown(&'static str),
}

/// One row of the update table: the cluster an update is sent to (named by the network it
/// is placed in), the groups its `resourcesVpcConfig` names, and the refusal it earns.
struct UpdateRow {
    case: &'static str,
    network: Network,
    groups: &'static [Group],
    outcome: Outcome,
}

const UPDATE_ROWS: &[UpdateRow] = &[
    UpdateRow {
        case: "a group of another VPC the client created",
        network: Network::First,
        groups: &[Group::Second],
        outcome: Outcome::OutsideVpc(&[Group::Second]),
    },
    UpdateRow {
        case: "a group of the account's own default VPC, which this test did not create",
        network: Network::First,
        groups: &[Group::AccountDefault],
        outcome: Outcome::OutsideVpc(&[Group::AccountDefault]),
    },
    UpdateRow {
        case: "a group of the cluster's own VPC listed before one of another VPC",
        network: Network::First,
        groups: &[Group::First(1), Group::Second],
        outcome: Outcome::OutsideVpc(&[Group::Second]),
    },
    UpdateRow {
        case: "groups of TWO other VPCs, which the refusal lists in the order sent",
        network: Network::First,
        groups: &[Group::Second, Group::First(0), Group::AccountDefault],
        outcome: Outcome::OutsideVpc(&[Group::Second, Group::AccountDefault]),
    },
    UpdateRow {
        case: "the five groups the member allows, the last of them of another VPC",
        network: Network::First,
        groups: &[
            Group::First(0),
            Group::First(1),
            Group::First(2),
            Group::First(3),
            Group::Second,
        ],
        outcome: Outcome::OutsideVpc(&[Group::Second]),
    },
    UpdateRow {
        case: "a group of the FIRST VPC, for a cluster placed in the second",
        network: Network::Second,
        groups: &[Group::First(2)],
        outcome: Outcome::OutsideVpc(&[Group::First(2)]),
    },
    UpdateRow {
        case: "a created VPC's group, for a cluster placed in the account's default VPC",
        network: Network::Default,
        groups: &[Group::First(3)],
        outcome: Outcome::OutsideVpc(&[Group::First(3)]),
    },
    // The BOUNDARY: the same operation models both shapes, and an id the account holds no
    // group for is a fact about the request's own value, reported as the invalid parameter
    // it is — including when a group of another VPC is named beside it, because a group
    // has to exist before any network can be compared.
    UpdateRow {
        case: "an id the account holds no security group for",
        network: Network::First,
        groups: &[Group::Unknown],
        outcome: Outcome::Unknown(UNKNOWN_GROUP),
    },
    UpdateRow {
        case: "an id nothing holds, listed after a group of another VPC",
        network: Network::First,
        groups: &[Group::Second, Group::Unknown],
        outcome: Outcome::Unknown(UNKNOWN_GROUP),
    },
];

/// The cluster an update row of `network` is sent to: one cluster per network, which every
/// refused row of that network reuses because a refusal leaves the cluster as it was.
fn update_cluster(network: Network) -> &'static str {
    match network {
        Network::First => "sg-vpc-update-first",
        Network::Second => "sg-vpc-update-second",
        Network::Default => "sg-vpc-update-default",
    }
}

/// The VPC id and the subnet ids of one of the account's networks.
#[derive(Debug, Clone)]
struct Placement {
    vpc_id: String,
    subnets: Vec<String>,
}

/// The sentence Amazon EKS refuses security groups outside the cluster's VPC with: the
/// offending ids as the list the sentence brackets them as, and the VPC a group has to be
/// associated with to apply to the cluster.
fn refusal(group_ids: &[String], vpc_id: &str) -> String {
    format!(
        "Security group(s) [{}] are not (in/associated to) the same VPC as the subnets. \
         Please specify a security group that is associated with the VPC: {vpc_id}",
        group_ids.join(", ")
    )
}

/// The sentence Amazon EKS refuses an id the account holds no security group for with.
fn missing(group_id: &str) -> String {
    format!("The security group '{group_id}' does not exist")
}

/// Create a VPC with `subnet_cidrs` subnets of its own, through EC2 itself.
fn network(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    vpc_cidr: &str,
    subnet_cidrs: &[&str],
) -> Placement {
    let created = ec2(router, runtime, "CreateVpc", &[("CidrBlock", vpc_cidr)]);
    assert_eq!(
        created.status, 200,
        "setup: CreateVpc {vpc_cidr} must succeed, got {created:?}"
    );
    let vpc_id = element(&created.text, "vpcId");
    let mut subnets = Vec::new();
    // Each in its OWN Availability Zone: a control plane is placed across at least two
    // zones, so a cluster cannot be created in a VPC whose subnets share one. EC2 chooses
    // a zone for a subnet that names none and "we do not necessarily select a different
    // zone for each subnet", so the zone is named here, one per subnet in order.
    for (index, cidr_block) in subnet_cidrs.iter().enumerate() {
        let zone = format!(
            "{REGION}{}",
            char::from(b'a' + u8::try_from(index).unwrap_or(0))
        );
        let answer = ec2(
            router,
            runtime,
            "CreateSubnet",
            &[
                ("VpcId", vpc_id.as_str()),
                ("CidrBlock", cidr_block),
                ("AvailabilityZone", zone.as_str()),
            ],
        );
        assert_eq!(
            answer.status, 200,
            "setup: CreateSubnet {cidr_block} must succeed, got {answer:?}"
        );
        subnets.push(element(&answer.text, "subnetId"));
    }
    Placement { vpc_id, subnets }
}

/// Create one security group named `group_name` in `vpc_id`, through EC2 itself, and
/// answer the id EC2 minted for it.
fn security_group(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    vpc_id: &str,
    group_name: &str,
) -> String {
    let created = ec2(
        router,
        runtime,
        "CreateSecurityGroup",
        &[
            ("VpcId", vpc_id),
            ("GroupName", group_name),
            ("GroupDescription", "a security group of one VPC"),
        ],
    );
    assert_eq!(
        created.status, 200,
        "setup: CreateSecurityGroup {group_name} must succeed, got {created:?}"
    );
    element(&created.text, "groupId")
}

/// The id of the default security group of `vpc_id` — the group EC2 creates with a VPC,
/// read back from EC2 rather than built here.
fn default_security_group(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    vpc_id: &str,
) -> String {
    let described = ec2(
        router,
        runtime,
        "DescribeSecurityGroups",
        &[
            ("Filter.1.Name", "vpc-id"),
            ("Filter.1.Value.1", vpc_id),
            ("Filter.2.Name", "group-name"),
            ("Filter.2.Value.1", "default"),
        ],
    );
    assert_eq!(
        described.status, 200,
        "setup: DescribeSecurityGroups must succeed, got {described:?}"
    );
    element(&described.text, "groupId")
}

/// Wait for the `CREATING` -> `ACTIVE` move the clock owes a new cluster to be
/// materialised by a read, which is what `UpdateClusterConfig` needs before it takes a
/// change.
fn wait_until_active(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    cluster: &str,
) {
    for _ in 0..POLL_ATTEMPTS {
        let read = eks(router, runtime, "GET", &format!("/clusters/{cluster}"), None);
        assert_eq!(
            read.status, 200,
            "case {case:?}: the cluster must be readable, got {read:?}"
        );
        if read.body["cluster"]["status"] == serde_json::json!("ACTIVE") {
            return;
        }
        std::thread::sleep(POLL_WAIT);
    }
    panic!("case {case:?}: the cluster never reached ACTIVE");
}

#[test]
fn eks_refuses_a_security_group_outside_the_vpc_the_cluster_sits_in() {
    crate::sized_thread::on_a_sized_thread("eks-security-group-vpc", BOOT_STACK_SIZE, || {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("a current-thread runtime");

            // ---------------------------------------------------------------
            // Setup, all of it through EC2 itself: two VPCs with subnets of
            // their own, the five groups one row names in the first of them,
            // one group in the second, and the account's own default network
            // with the default group it came with.
            // ---------------------------------------------------------------
            let first = network(
                &router,
                &runtime,
                "10.31.0.0/16",
                &["10.31.1.0/24", "10.31.2.0/24"],
            );
            let second = network(
                &router,
                &runtime,
                "10.32.0.0/16",
                &["10.32.1.0/24", "10.32.2.0/24"],
            );
            let first_groups: Vec<String> = (0..MAX_SECURITY_GROUPS)
                .map(|index| {
                    security_group(
                        &router,
                        &runtime,
                        &first.vpc_id,
                        &format!("eks-vpc-first-{index}"),
                    )
                })
                .collect();
            let second_group =
                security_group(&router, &runtime, &second.vpc_id, "eks-vpc-second-0");

            let defaults = ec2(
                &router,
                &runtime,
                "DescribeSubnets",
                &[
                    ("Filter.1.Name", "default-for-az"),
                    ("Filter.1.Value.1", "true"),
                ],
            );
            assert_eq!(
                defaults.status, 200,
                "setup: DescribeSubnets must succeed, got {defaults:?}"
            );
            let default_subnets = elements(&defaults.text, "subnetId");
            assert!(
                default_subnets.len() >= 2,
                "setup: the account must have at least two default subnets, got \
                 {default_subnets:?}"
            );
            let default_placement = Placement {
                vpc_id: element(&defaults.text, "vpcId"),
                subnets: default_subnets,
            };
            let default_group =
                default_security_group(&router, &runtime, &default_placement.vpc_id);

            // The id the boundary rows name holds nothing: asked of EC2 itself rather than
            // assumed, so the row really is about an id the account has no group for.
            let unknown = ec2(
                &router,
                &runtime,
                "DescribeSecurityGroups",
                &[
                    ("Filter.1.Name", "group-id"),
                    ("Filter.1.Value.1", UNKNOWN_GROUP),
                ],
            );
            assert_eq!(
                unknown.status, 200,
                "setup: DescribeSecurityGroups must succeed, got {unknown:?}"
            );
            assert!(
                elements(&unknown.text, "groupId").is_empty(),
                "setup: the account must hold no group for {UNKNOWN_GROUP}, got {}",
                unknown.text
            );

            let placement = |network: Network| -> &Placement {
                match network {
                    Network::First => &first,
                    Network::Second => &second,
                    Network::Default => &default_placement,
                }
            };
            let group_id = |group: Group| -> String {
                match group {
                    Group::First(index) => first_groups
                        .get(index)
                        .expect("every row names a group the setup created")
                        .clone(),
                    Group::Second => second_group.clone(),
                    Group::AccountDefault => default_group.clone(),
                    Group::Unknown => UNKNOWN_GROUP.to_string(),
                }
            };

            // ---------------------------------------------------------------
            // RULE, on CreateCluster: a group outside the VPC the cluster's
            // subnets sit in is refused, and nothing is created for it.
            // ---------------------------------------------------------------
            for row in ROWS {
                let network = placement(row.network);
                let groups: Vec<String> =
                    row.groups.iter().map(|group| group_id(*group)).collect();
                let answer = eks(
                    &router,
                    &runtime,
                    "POST",
                    "/clusters",
                    Some(serde_json::json!({
                        "name": row.cluster,
                        "roleArn": role_arn("eksClusterRole"),
                        "resourcesVpcConfig": {
                            "subnetIds": network.subnets,
                            "securityGroupIds": groups,
                        },
                    })),
                );
                let read = eks(
                    &router,
                    &runtime,
                    "GET",
                    &format!("/clusters/{}", row.cluster),
                    None,
                );
                let offenders: Vec<String> = row
                    .offenders
                    .iter()
                    .map(|group| group_id(*group))
                    .collect();
                if offenders.is_empty() {
                    assert_eq!(
                        answer.status, 200,
                        "case {:?}: groups of the cluster's own VPC must be served, got \
                         {answer:?}",
                        row.case
                    );
                    assert_eq!(
                        read.status, 200,
                        "case {:?}: the cluster must read back, got {read:?}",
                        row.case
                    );
                    assert_eq!(
                        read.body["cluster"]["resourcesVpcConfig"]["securityGroupIds"],
                        serde_json::json!(groups),
                        "case {:?}: the cluster must report the groups it was created \
                         with, got {}",
                        row.case,
                        read.text
                    );
                    assert_eq!(
                        read.body["cluster"]["resourcesVpcConfig"]["vpcId"],
                        serde_json::json!(network.vpc_id),
                        "case {:?}: the cluster must sit in the VPC its subnets belong \
                         to, got {}",
                        row.case,
                        read.text
                    );
                } else {
                    assert_eq!(
                        (answer.status, answer.error_type.as_deref()),
                        (400, Some("InvalidParameterException")),
                        "case {:?}: a security group outside the cluster's VPC must be \
                         refused 400 InvalidParameterException, got {answer:?}",
                        row.case
                    );
                    let expected = refusal(&offenders, &network.vpc_id);
                    assert_eq!(
                        answer.message(),
                        expected,
                        "case {:?}: expected message {expected:?}, got {:?}",
                        row.case,
                        answer.message()
                    );
                    assert_eq!(
                        (read.status, read.error_type.as_deref()),
                        (404, Some("ResourceNotFoundException")),
                        "case {:?}: a refused create must leave no cluster, got {read:?}",
                        row.case
                    );
                }
            }

            // ---------------------------------------------------------------
            // The SAME rule on UpdateClusterConfig, where the network is the
            // VPC the cluster already reports: a group of another VPC is
            // refused and starts no update, one of its own VPC is taken. The
            // refusal is the one a call that the CLUSTER's own network
            // contradicts earns — `InvalidRequestException`, "the request is
            // invalid given the state of the cluster" — rather than the
            // invalid parameter a create reports, while an id the account
            // holds no group for stays that invalid parameter on this
            // operation too: both shapes are modelled on it, and which one a
            // refusal carries is what a client branches on.
            //
            // One cluster per network, created together so the spans the clock
            // owes them run at once, and every refused row of a network is sent
            // to its cluster — a refusal leaves the cluster as it was, so the
            // table costs no cluster per row.
            // ---------------------------------------------------------------
            for network in [Network::First, Network::Second, Network::Default] {
                let cluster = update_cluster(network);
                let created = eks(
                    &router,
                    &runtime,
                    "POST",
                    "/clusters",
                    Some(serde_json::json!({
                        "name": cluster,
                        "roleArn": role_arn("eksClusterRole"),
                        "resourcesVpcConfig": { "subnetIds": placement(network).subnets },
                    })),
                );
                assert_eq!(
                    created.status, 200,
                    "setup: the cluster {cluster:?} an update changes must be created, got \
                     {created:?}"
                );
            }
            for network in [Network::First, Network::Second, Network::Default] {
                let cluster = update_cluster(network);
                wait_until_active(&router, &runtime, cluster, cluster);
            }

            for row in UPDATE_ROWS {
                let network = placement(row.network);
                let cluster = update_cluster(row.network);
                let groups: Vec<String> =
                    row.groups.iter().map(|group| group_id(*group)).collect();
                let refused = eks(
                    &router,
                    &runtime,
                    "POST",
                    &format!("/clusters/{cluster}/update-config"),
                    Some(serde_json::json!({
                        "resourcesVpcConfig": { "securityGroupIds": groups },
                    })),
                );
                let (code, expected) = match row.outcome {
                    Outcome::OutsideVpc(offenders) => {
                        let ids: Vec<String> =
                            offenders.iter().map(|group| group_id(*group)).collect();
                        ("InvalidRequestException", refusal(&ids, &network.vpc_id))
                    }
                    Outcome::Unknown(group_id) => {
                        ("InvalidParameterException", missing(group_id))
                    }
                };
                assert_eq!(
                    (refused.status, refused.error_type.as_deref()),
                    (400, Some(code)),
                    "case {:?}: expected 400 {code}, got {refused:?}",
                    row.case
                );
                assert_eq!(
                    refused.message(),
                    expected,
                    "case {:?}: expected message {expected:?}, got {:?}",
                    row.case,
                    refused.message()
                );
                // A refused update started nothing: the cluster is still the ACTIVE one it
                // was, carrying the groups it already had — none, for a cluster created
                // without any.
                let read = eks(&router, &runtime, "GET", &format!("/clusters/{cluster}"), None);
                assert_eq!(
                    read.body["cluster"]["status"],
                    serde_json::json!("ACTIVE"),
                    "case {:?}: a refused update must start none, got {}",
                    row.case,
                    read.text
                );
                assert!(
                    read.body["cluster"]["resourcesVpcConfig"]["securityGroupIds"]
                        .as_array()
                        .is_none_or(Vec::is_empty),
                    "case {:?}: a refused update must leave the cluster's groups as they \
                     were, got {}",
                    row.case,
                    read.text
                );
            }

            let cluster = update_cluster(Network::First);
            let update_uri = format!("/clusters/{cluster}/update-config");

            let case = "an update naming a group of the cluster's own VPC";
            let accepted = eks(
                &router,
                &runtime,
                "POST",
                &update_uri,
                Some(serde_json::json!({
                    "resourcesVpcConfig": { "securityGroupIds": [first_groups[0]] },
                })),
            );
            assert_eq!(
                accepted.status, 200,
                "case {case:?}: must be served, got {accepted:?}"
            );
            assert!(
                accepted.body["update"]["id"].is_string(),
                "case {case:?}: the answer must carry the update it started, got {}",
                accepted.text
            );
            assert_eq!(
                accepted.body["update"]["status"],
                serde_json::json!("InProgress"),
                "case {case:?}: the accepting call reports the update it started in \
                 flight, got {}",
                accepted.text
            );
            // The read that FOLLOWS the accepted update finds the cluster in one of the two
            // statuses Amazon EKS states as ones its clients read ("During an update, the
            // cluster status moves to UPDATING... When the update is complete... the cluster
            // status moves to Active") — `UPDATING` while the change is still running, and
            // `ACTIVE` once the clock has owed it the completion. This suite is about the
            // groups rather than about that window, so it asserts neither and waits for the
            // completion by looking again.
            wait_until_active(&router, &runtime, case, cluster);
            let settled = eks(&router, &runtime, "GET", &format!("/clusters/{cluster}"), None);
            assert_eq!(
                settled.body["cluster"]["status"],
                serde_json::json!("ACTIVE"),
                "case {case:?}: the read after the update sees the cluster handed back, got {}",
                settled.text
            );
            assert_eq!(
                settled.body["cluster"]["resourcesVpcConfig"]["securityGroupIds"],
                serde_json::json!([first_groups[0]]),
                "case {case:?}: the completed update left the group it named on the \
                 cluster, got {}",
                settled.text
            );

            // And the other end of the count the member allows: the five groups of the
            // cluster's own VPC are taken just as one is, and the completed update leaves
            // all five on it.
            let case = "an update naming the five groups the member allows, all of the \
                        cluster's own VPC";
            let accepted = eks(
                &router,
                &runtime,
                "POST",
                &update_uri,
                Some(serde_json::json!({
                    "resourcesVpcConfig": { "securityGroupIds": first_groups },
                })),
            );
            assert_eq!(
                accepted.status, 200,
                "case {case:?}: must be served, got {accepted:?}"
            );
            wait_until_active(&router, &runtime, case, cluster);
            let settled = eks(&router, &runtime, "GET", &format!("/clusters/{cluster}"), None);
            assert_eq!(
                settled.body["cluster"]["resourcesVpcConfig"]["securityGroupIds"],
                serde_json::json!(first_groups),
                "case {case:?}: the completed update left every group it named on the \
                 cluster, got {}",
                settled.text
            );
    });
}
