// SPDX-License-Identifier: CC0-1.0

//! WHEN a cluster publishes the members that only exist once Amazon EKS has provisioned the
//! control plane behind it, and WHICH address it publishes its OIDC issuer at.
//!
//! RULE under test: a cluster's CONNECTION SURFACE — `Cluster$endpoint` ("the endpoint for
//! your Kubernetes API server"), `Cluster$certificateAuthority.data` ("the Base64-encoded
//! certificate data required to communicate with your cluster") and its `active` signer,
//! `Cluster$identity` (the OIDC provider the cluster issues tokens under) and
//! `VpcConfigResponse$clusterSecurityGroupId` ("the cluster security group that was created
//! by Amazon EKS for the cluster", `smithy_query(query="shape", shape="Cluster")`) — exists
//! only once that control plane has been provisioned. None of the members is `@required`,
//! and a cluster that has not finished provisioning carries none of them, in EVERY answer
//! that carries a Cluster: the create's own, the read path and the teardown path. Once the
//! clock owes the cluster its `ACTIVE` status the control plane is provisioned, and every one
//! of those answers carries all five.
//!
//! The second half of the rule is what `identity.oidc.issuer` then names: an address THIS
//! EMULATOR ANSWERS ON, so a relying party that appends the one path OpenID Connect
//! Discovery defines to the member and dials it is served the provider's metadata. An
//! authority composed out of a label and the serving host resolves nowhere, so such a fetch
//! fails before a request is sent; here the published URL is dialled VERBATIM, with no
//! credential, exactly as a relying party following an issuer does.
//!
//! The rows differ along what the rule generalises over: whether the control plane behind the
//! cluster has been provisioned, and WHICH operation answers with the cluster — the create,
//! the read and the delete, which is the answer a client that tears a cluster down reads its
//! identity out of. Every member is checked per row rather than one member on one call.
//!
//! Nothing here sleeps a span out or asserts on elapsed time: the clock is DRIVEN
//! (`wire::hold_cluster_activation`, `wire::not_yet_due`), so a row that reads a cluster
//! whose control plane is still being provisioned reads one the clock has not settled
//! however fast or slow the host runs.
//!
//! Amazon EC2 is mounted beside Amazon EKS because one of the five members is a group EKS
//! creates in EC2 for the cluster: the VPC and the subnets are created through EC2's own API,
//! so the group the cluster reports is one EC2 really holds.

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    CLUSTER_ACTIVATION_DELAY, OWED_MOVE_SETTLEMENT_WINDOW,
};

use crate::cluster_oidc_provider_documents::{fetch, DISCOVERY_PATH};
use crate::kubernetes_pod_exec::{ec2, ec2_element};
use crate::wire::{call, encode_label, hold_cluster_activation, not_yet_due, Answer};

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// The five members of the connection surface, as the JSON pointers a client reads them at.
///
/// Source: `smithy_query(query="shape", shape="Cluster")` — `endpoint`,
/// `certificateAuthority` (`Certificate$data` and `Certificate$active`), `identity` and
/// `resourcesVpcConfig` (`VpcConfigResponse$clusterSecurityGroupId`).
const CONNECTION_SURFACE: [&str; 5] = [
    "/endpoint",
    "/certificateAuthority/data",
    "/certificateAuthority/active",
    "/identity",
    "/resourcesVpcConfig/clusterSecurityGroupId",
];

/// The emulator under test: Amazon EKS and Amazon EC2 over ONE shared engine, because the
/// cluster security group is a resource EKS creates in EC2 for the cluster.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_eks_awswesleyfrontend::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_ec2_amazonec2::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// The network the cluster is placed in, built through Amazon EC2's own API: a VPC and the
/// two subnets in different Availability Zones a control plane is placed across.
async fn network(router: &MultiServiceRouter) -> Vec<String> {
    let vpc = ec2_element(
        &ec2(router, "CreateVpc", &[("CidrBlock", "10.80.0.0/16")]).await,
        "vpcId",
    );
    let mut subnets = Vec::new();
    for (block, zone) in [("10.80.1.0/24", "a"), ("10.80.2.0/24", "b")] {
        subnets.push(ec2_element(
            &ec2(
                router,
                "CreateSubnet",
                &[
                    ("VpcId", &vpc),
                    ("CidrBlock", block),
                    ("AvailabilityZone", &format!("{REGION}{zone}")),
                ],
            )
            .await,
            "subnetId",
        ));
    }
    subnets
}

/// `CreateCluster` for `name`, placed in `subnets`.
async fn create_cluster(router: &MultiServiceRouter, name: &str, subnets: &[String]) -> Answer {
    call(
        router,
        REGION,
        "POST",
        "/clusters",
        &json!({
            "name": name,
            "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
            "resourcesVpcConfig": { "subnetIds": subnets },
        })
        .to_string(),
    )
    .await
}

/// `DescribeCluster` — the read path a client polls a cluster's usability on.
async fn describe_cluster(router: &MultiServiceRouter, name: &str) -> Answer {
    call(
        router,
        REGION,
        "GET",
        &format!("/clusters/{}", encode_label(name)),
        "",
    )
    .await
}

/// `DeleteCluster` — the teardown path, which answers with the same Cluster projection.
async fn delete_cluster(router: &MultiServiceRouter, name: &str) -> Answer {
    call(
        router,
        REGION,
        "DELETE",
        &format!("/clusters/{}", encode_label(name)),
        "",
    )
    .await
}

/// Hold every member of the connection surface to `present`, naming the case, the operation
/// and the member that disagreed.
fn assert_surface(case: &str, what: &str, answer: &Answer, present: bool) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: {what} must be served, got {answer:?}"
    );
    for member in CONNECTION_SURFACE {
        let actual = answer.cluster().pointer(member);
        let reported = actual.is_some_and(|value| !value.is_null());
        assert_eq!(
            reported, present,
            "case {case:?}: {what} must report {member} {}, got {actual:?} in {}",
            match present {
                true => "once the control plane behind the cluster is provisioned",
                false => "nowhere while the control plane behind it is still being provisioned",
            },
            answer.cluster()
        );
    }
}

/// RULE: the span a cluster's control-plane provisioning is owed in OUTLASTS the creating
/// caller's next request — which is what makes the rule above observable at all.
///
/// The surface is withheld while the cluster is being created, so if the clock owed the
/// `ACTIVE` move at an instant the creating caller's very next request already passed, every
/// call after the create would report the whole connection surface and no client could ever
/// read the state Amazon EKS answers with while it provisions. The bound is WRITTEN OUT
/// rather than named, so changing the constant this guards cannot keep it green: the longest
/// a client takes between the create and the call after it is far less than a second.
#[test]
fn the_provisioning_span_outlasts_the_request_after_the_create() {
    /// The longest gap there can be before the creating caller's NEXT request: a client that
    /// is not waiting sends it as soon as it is answered.
    const LONGEST_GAP_BEFORE_THE_NEXT_REQUEST: std::time::Duration =
        std::time::Duration::from_millis(500);

    assert!(
        CLUSTER_ACTIVATION_DELAY > LONGEST_GAP_BEFORE_THE_NEXT_REQUEST,
        "a cluster whose control plane is provisioned inside \
         {LONGEST_GAP_BEFORE_THE_NEXT_REQUEST:?} publishes its endpoint, certificate \
         authority and identity to a caller whose cluster is still being created, got \
         {CLUSTER_ACTIVATION_DELAY:?}"
    );
    assert!(
        CLUSTER_ACTIVATION_DELAY <= OWED_MOVE_SETTLEMENT_WINDOW,
        "and every move this service owes still falls due inside one window \
         ({OWED_MOVE_SETTLEMENT_WINDOW:?}), got {CLUSTER_ACTIVATION_DELAY:?}"
    );
}

/// RULE: see the module docs — a cluster that has not finished provisioning carries none of
/// the connection surface in any answer that carries it, and one that has carries all of it.
#[tokio::test]
async fn the_connection_surface_is_reported_only_once_the_control_plane_is_provisioned() {
    // The rows: whether the control plane behind the cluster has been provisioned — the one
    // thing the rule turns on — driven by holding the instant the clock owes the cluster its
    // `ACTIVE` status either past every owed move of this service or in the past.
    //
    // (case, whether the control plane is provisioned)
    let rows: [(&str, bool); 2] = [
        ("a cluster whose control plane is still being provisioned", false),
        ("a cluster whose control plane has been provisioned", true),
    ];

    for (index, (case, provisioned)) in rows.into_iter().enumerate() {
        let (router, engine) = emulator();
        let subnets = network(&router).await;
        let cluster = format!("connection-surface-{index}");

        // The create answers from the record it has just written, where nothing of the
        // control plane exists yet — so its own answer carries none of the surface whichever
        // row this is.
        let created = create_cluster(&router, &cluster, &subnets).await;
        assert_surface(case, "CreateCluster", &created, false);

        // The clock, DRIVEN: held past the window every owed move of this service falls due
        // inside, the cluster is one no later call finds provisioned; held in the past, the
        // next call materialises the move that provisions it.
        let due = match provisioned {
            true => std::time::SystemTime::now() - std::time::Duration::from_secs(1),
            false => not_yet_due(),
        };
        hold_cluster_activation(&engine, REGION, &cluster, due);

        let described = describe_cluster(&router, &cluster).await;
        assert_surface(case, "DescribeCluster", &described, provisioned);
        // The status and the surface agree: a cluster is `ACTIVE` exactly when the control
        // plane whose members those are has been provisioned.
        assert_eq!(
            described.cluster()["status"],
            json!(match provisioned {
                true => "ACTIVE",
                false => "CREATING",
            }),
            "case {case:?}: the status and the connection surface must agree, got {}",
            described.cluster()
        );

        // And the TEARDOWN path, which is the answer a client that never waited for the
        // cluster reads its identity out of: the same five members, decided by the same fact
        // about the control plane rather than by which operation answered.
        let deleted = delete_cluster(&router, &cluster).await;
        assert_surface(case, "DeleteCluster", &deleted, provisioned);

        if !provisioned {
            continue;
        }

        // The issuer a provisioned cluster publishes is an address THIS EMULATOR ANSWERS ON:
        // dialled verbatim, with no credential, the member's own URL serves the provider's
        // discovery document, and that document names the very issuer it was fetched under.
        for (what, answer) in [
            ("DescribeCluster", &described),
            ("DeleteCluster", &deleted),
        ] {
            let issuer = answer.cluster()["identity"]["oidc"]["issuer"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {what} must publish identity.oidc.issuer, got {answer:?}")
                })
                .to_string();
            let discovery = fetch(&router, case, &format!("{issuer}{DISCOVERY_PATH}")).await;
            assert_eq!(
                discovery.status, 200,
                "case {case:?}: the issuer {what} published ({issuer}) must serve its \
                 discovery document at the authority it announces, got {discovery:?}"
            );
            assert_eq!(
                discovery.body["issuer"],
                json!(issuer),
                "case {case:?}: the document must name the issuer it was fetched under, got {:?}",
                discovery.body
            );
        }
    }
}
