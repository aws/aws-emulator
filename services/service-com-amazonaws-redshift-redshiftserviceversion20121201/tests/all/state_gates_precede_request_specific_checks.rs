// SPDX-License-Identifier: CC0-1.0

//! A resource this service has accepted asynchronous work on is GATED on its own
//! state before anything about the racing request's values is judged.
//!
//! The RULE under test: **while a resource is not in the status a change is made
//! from, a call Amazon Redshift serialises against the work already in flight is
//! refused on the resource's STATE — whatever else that request names — the
//! refusal carries the state class and the sentence Amazon Redshift words it
//! with, and the resource is left exactly as it stands, readable in the status it
//! is in; the request's own target-specific classes are reached only once the
//! resource is back in that status.**
//!
//! Which half of the rule each test takes:
//!
//! * the ORDER the two checks run in, over a table of `RevisionTarget` values: a
//!   value that would earn "already on the latest revision" and values that would
//!   earn "that revision is not offered" all earn the busy-state refusal while a
//!   resize applies, and each earns its own class once the cluster is available,
//!   so the order is pinned from both sides rather than by one value;
//! * that a namespace registration CHANGE is such work — whether it registered a
//!   namespace, released one, or released nothing because there was nothing to
//!   release — so the cluster leaves its serving status for the window and the
//!   next namespace call in that window is refused;
//! * that a zero-ETL integration is REPORTED at every status it passes through,
//!   including the one a refused delete left it in, so a client can poll one from
//!   its create to the end of its teardown.
//!
//! Every window is held open by the clock it is measured against: this emulator's
//! clock is STOPPED before any work starts, so the due instants the calls record
//! stay in the future however long the host takes over the calls inside the
//! window, and the window is crossed by ADVANCING the clock by the span, never by
//! waiting for it. Nothing here sleeps for a span or measures elapsed time.
//!
//! The harness is shared with [`crate::cluster_lifecycle`], which owns it.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{assert_refusal, Answer, Emulator, HARNESS_MASTER_PASSWORD, REGION};

/// The sentence Amazon Redshift refuses a revision change against a cluster it is
/// already working on with — wholly fixed text, spelled out here independently of
/// the handler so this suite pins the wording rather than reading it back.
const REVISION_CHANGE_WHILE_BUSY: &str =
    "Cannot modify the cluster-db-revision right now because another operation is running. Check \
     the cluster's status and retry when the cluster is available.";

/// The sentence a revision change the cluster has nothing to do about is refused
/// with — the class reserved for the revision the cluster already runs.
const REVISION_ALREADY_CURRENT: &str =
    "Modification of cluster-db-revision was skipped. The cluster is already on the requested \
     db-revision.";

/// The sentence a revision this service offers the cluster no path to is refused
/// with.
const REVISION_NOT_OFFERED: &str =
    "The requested database revision requires an intermediate upgrade. Use \
     DescribeClusterDbRevisions to get the next available revision target.";

/// The sentence a namespace RELEASE against a cluster that is not available is
/// refused with: fixed text whose only variable part is the cluster identifier
/// the request carried.
fn cluster_not_available(cluster: &str) -> String {
    format!("Cluster {cluster} is not in available state.")
}

/// The sentence a namespace REGISTRATION against a cluster that is not available
/// is refused with: wholly fixed text, carrying nothing from the request.
const REGISTRATION_NOT_SUPPORTED: &str = "This cluster version doesn't support Register Namespace \
                                          operation. Please upgrade to the latest cluster version.";

/// The sentence a delete of an integration whose data warehouse has not finished
/// taking it is refused with — wholly fixed text.
const INTEGRATION_DELETE_WHILE_BUSY: &str =
    "Unable to perform delete operation on the specified zero-ETL integration because its target \
     Redshift data warehouse is not active. Wait until the data warehouse is active and try \
     again.";

/// The sentence an integration ARN this service holds no integration for is
/// refused with.
const INTEGRATION_ABSENT: &str = "The requested integration doesn't exist.";

/// The consumer account a namespace row registers its namespace to: the
/// twelve-digit account identifier form the member takes.
const CONSUMER: &str = "111122223333";

/// Create a cluster with the members a create cannot leave out, plus whatever
/// shape the case asks for, and answer what the create itself reported.
///
/// Every create is asserted to announce the cluster in the transient status a
/// brand-new cluster is admitted in, and the read a client takes straight
/// afterwards is asserted to still report it: a cluster that were serving from
/// its create would leave every gate below unreachable.
async fn create_provisioning_cluster(
    emulator: &Emulator,
    case: &str,
    identifier: &str,
    shape: &[(&str, &str)],
) -> Answer {
    let mut params: Vec<(&str, &str)> = vec![
        ("ClusterIdentifier", identifier),
        ("MasterUsername", "admin"),
        ("MasterUserPassword", HARNESS_MASTER_PASSWORD),
    ];
    params.extend_from_slice(shape);
    let created = emulator.call("CreateCluster", &params).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected CreateCluster 200, got {} with body {}",
        created.status, created.body
    );
    assert_eq!(
        created.text("ClusterStatus").as_deref(),
        Some(state::STATUS_CREATING),
        "case {case:?}: expected the create to announce the cluster in {}, got {:?} with body {}",
        state::STATUS_CREATING,
        created.text("ClusterStatus"),
        created.body
    );
    let read = emulator
        .call("DescribeClusters", &[("ClusterIdentifier", identifier)])
        .await;
    assert_eq!(
        read.text("ClusterStatus").as_deref(),
        Some(state::STATUS_CREATING),
        "case {case:?}: expected the read taken straight after the create to still report {}, got \
         {:?} with body {}",
        state::STATUS_CREATING,
        read.text("ClusterStatus"),
        read.body
    );
    created
}

/// Cross the span the cluster's bring-up falls due after and confirm it is
/// serving — by advancing the clock the due instant was taken from, never by
/// waiting for it.
async fn settle_cluster(emulator: &Emulator, case: &str, identifier: &str) {
    emulator.advance_clock(state::PROVISIONING_SPAN);
    emulator
        .poll_until(
            case,
            "DescribeClusters",
            &[("ClusterIdentifier", identifier)],
            |answer| answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE),
        )
        .await;
}

/// The revision the cluster RUNS, read back through the operation a
/// `RevisionTarget` is taken from ("you can retrieve this value from the response
/// to the DescribeClusterDbRevisions request").
async fn current_revision(emulator: &Emulator, case: &str, identifier: &str) -> String {
    let published = emulator
        .call(
            "DescribeClusterDbRevisions",
            &[("ClusterIdentifier", identifier)],
        )
        .await;
    assert_eq!(
        published.status, 200,
        "case {case:?}: expected DescribeClusterDbRevisions 200, got {} with body {}",
        published.status, published.body
    );
    published
        .text("CurrentDatabaseRevision")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the revision {identifier} runs, got body {}",
                published.body
            )
        })
}

/// One `RevisionTarget` the racing call names, and the class it earns once the
/// cluster is available again.
struct TargetRow {
    case: &'static str,
    /// Whether the row names the revision the cluster RUNS, read back off the
    /// cluster rather than written here.
    current: bool,
    /// The value the row names when it is not the cluster's own revision.
    target: &'static str,
    /// The awsQuery `Code` and whole `Message` the same request earns on a
    /// cluster that is available.
    settled: (&'static str, &'static str),
}

/// The targets, spanning what the revision check generalises over: the revision
/// the cluster runs (the one value that earns the already-current class), a
/// revision later than it, one earlier than it, and one carrying a patch part —
/// none of which this service offers a provisioned cluster, because a cluster is
/// created on its latest revision and `RevisionTargets` is therefore empty
/// (`smithy_query(query="shape", shape="ClusterDbRevision")` -> RevisionTargets,
/// "a list of RevisionTarget objects, where each object describes the database
/// revision that a cluster can be updated to").
const TARGET_ROWS: &[TargetRow] = &[
    TargetRow {
        case: "the revision the cluster runs",
        current: true,
        target: "",
        settled: ("ClusterOnLatestRevision", REVISION_ALREADY_CURRENT),
    },
    TargetRow {
        case: "a revision later than the one the cluster runs",
        current: false,
        target: "99999",
        settled: ("InvalidParameterValue", REVISION_NOT_OFFERED),
    },
    TargetRow {
        case: "a revision earlier than the one the cluster runs",
        current: false,
        target: "1",
        settled: ("InvalidParameterValue", REVISION_NOT_OFFERED),
    },
    TargetRow {
        case: "a revision written with a patch part",
        current: false,
        target: "1.0.12345",
        settled: ("InvalidParameterValue", REVISION_NOT_OFFERED),
    },
];

/// While a resize applies, EVERY `RevisionTarget` earns the busy-state refusal —
/// including the one that would earn "already on the latest revision" if the
/// revision were compared first — and each earns its own class once the cluster
/// is available again.
#[tokio::test]
async fn the_busy_cluster_gate_precedes_the_revision_target_comparison() {
    let emulator = Emulator::new();
    // Stopped BEFORE any work starts, so every window below is this clock's and
    // stays open however long the host takes over the calls inside it.
    emulator.stop_clock();

    let cluster = "gate-order-revision";
    let case = "a multi-node cluster moving onto another node type";
    create_provisioning_cluster(
        &emulator,
        case,
        cluster,
        &[
            ("NodeType", "ra3.xlplus"),
            ("ClusterType", "multi-node"),
            ("NumberOfNodes", "2"),
        ],
    )
    .await;
    // The window under test is the RESIZE's, so the create's own is crossed first.
    settle_cluster(&emulator, case, cluster).await;
    let revision = current_revision(&emulator, case, cluster).await;

    let resized = emulator
        .call(
            "ModifyCluster",
            &[
                ("ClusterIdentifier", cluster),
                ("NodeType", "ra3.4xlarge"),
            ],
        )
        .await;
    assert_eq!(
        (resized.status, resized.text("ClusterStatus").as_deref()),
        (200, Some(state::STATUS_MODIFYING)),
        "case {case:?}: expected the resize to be accepted and report the work in flight, got {} \
         with body {}",
        resized.status,
        resized.body
    );

    for row in TARGET_ROWS {
        let target = if row.current {
            revision.clone()
        } else {
            row.target.to_string()
        };
        let refused = emulator
            .call(
                "ModifyClusterDbRevision",
                &[
                    ("ClusterIdentifier", cluster),
                    ("RevisionTarget", target.as_str()),
                ],
            )
            .await;
        assert_refusal(
            row.case,
            &refused,
            400,
            "InvalidClusterState",
            REVISION_CHANGE_WHILE_BUSY,
        );
        assert_eq!(
            current_revision(&emulator, row.case, cluster).await,
            revision,
            "case {:?}: expected the refused call to leave the cluster's revision alone",
            row.case
        );
    }

    // Once the resize's span has passed the cluster is serving again, and the very
    // same requests reach the checks about the target they name.
    settle_cluster(&emulator, case, cluster).await;
    for row in TARGET_ROWS {
        let target = if row.current {
            revision.clone()
        } else {
            row.target.to_string()
        };
        let refused = emulator
            .call(
                "ModifyClusterDbRevision",
                &[
                    ("ClusterIdentifier", cluster),
                    ("RevisionTarget", target.as_str()),
                ],
            )
            .await;
        let (code, message) = row.settled;
        assert_refusal(row.case, &refused, 400, code, message);
        assert_eq!(
            current_revision(&emulator, row.case, cluster).await,
            revision,
            "case {:?}: expected the refused call to leave the cluster's revision alone",
            row.case
        );
    }
}

/// The namespace identifier of a provisioned cluster, as the awsQuery form
/// carries the modelled union's provisioned arm.
fn provisioned_namespace(cluster: &str) -> Vec<(&'static str, &str)> {
    vec![
        (
            "NamespaceIdentifier.ProvisionedIdentifier.ClusterIdentifier",
            cluster,
        ),
        ("ConsumerIdentifiers.member.1", CONSUMER),
    ]
}

/// One namespace row: which call opens the window, and whether the cluster
/// already held a registration for that call to act on.
struct NamespaceRow {
    case: &'static str,
    cluster: &'static str,
    /// The shape the row's cluster is created with, so the rule is asserted over
    /// more than one kind of cluster.
    shape: &'static [(&'static str, &'static str)],
    /// Whether a registration is made and settled BEFORE the row's own call, so
    /// the opener has something to release.
    registered_first: bool,
    /// The call that opens the window, and the `Status` it answers.
    opener: (&'static str, &'static str),
}

/// The rows, spanning what the rule generalises over: which of the two namespace
/// calls opens the window, whether there was a registration for it to act on, and
/// the shape of the cluster whose namespace it is.
const NAMESPACE_ROWS: &[NamespaceRow] = &[
    NamespaceRow {
        case: "a registration of a single-node cluster's namespace",
        cluster: "gate-order-register",
        shape: &[("NodeType", "ra3.xlplus"), ("ClusterType", "single-node")],
        registered_first: false,
        opener: ("RegisterNamespace", state::NAMESPACE_REGISTERING),
    },
    NamespaceRow {
        case: "a release with nothing registered to release",
        cluster: "gate-order-release-empty",
        shape: &[
            ("NodeType", "ra3.xlplus"),
            ("ClusterType", "multi-node"),
            ("NumberOfNodes", "2"),
        ],
        registered_first: false,
        opener: ("DeregisterNamespace", state::NAMESPACE_DEREGISTERING),
    },
    NamespaceRow {
        case: "a release of a registration the cluster holds",
        cluster: "gate-order-release-held",
        shape: &[("NodeType", "dc2.large"), ("ClusterType", "single-node")],
        registered_first: true,
        opener: ("DeregisterNamespace", state::NAMESPACE_DEREGISTERING),
    },
];

/// A namespace registration change takes the cluster out of its serving status
/// for the window it applies in — whether it registered, released, or released
/// nothing at all — so the next namespace call in that window is refused and a
/// client polling the cluster can tell the call reached the service.
#[tokio::test]
async fn a_namespace_change_makes_the_cluster_busy_whatever_it_released() {
    let emulator = Emulator::new();
    emulator.stop_clock();

    for row in NAMESPACE_ROWS {
        let case = row.case;
        let cluster = row.cluster;
        create_provisioning_cluster(&emulator, case, cluster, row.shape).await;
        settle_cluster(&emulator, case, cluster).await;

        if row.registered_first {
            let registered = emulator
                .call("RegisterNamespace", &provisioned_namespace(cluster))
                .await;
            assert_eq!(
                (
                    registered.status,
                    registered.text("Status").as_deref()
                ),
                (200, Some(state::NAMESPACE_REGISTERING)),
                "case {case:?}: expected the seeding registration accepted, got {} with body {}",
                registered.status,
                registered.body
            );
            // That registration opened a window of its own: cross it, so the row's
            // own call starts from a serving cluster.
            emulator.advance_clock(state::NAMESPACE_REGISTRATION_SPAN);
            emulator
                .poll_until(case, "DescribeClusters", &[("ClusterIdentifier", cluster)], |answer| {
                    answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE)
                })
                .await;
        }

        // The call that opens the window reports the work it started, never a
        // finished state.
        let (action, announced) = row.opener;
        let opened = emulator.call(action, &provisioned_namespace(cluster)).await;
        assert_eq!(
            (opened.status, opened.text("Status").as_deref()),
            (200, Some(announced)),
            "case {case:?}: expected {action} to answer 200 and {announced}, got {} with body {}",
            opened.status,
            opened.body
        );

        // A client polling the cluster reads the change in flight, which is what
        // tells a no-op apart from a call that reached the service.
        let during = emulator
            .call("DescribeClusters", &[("ClusterIdentifier", cluster)])
            .await;
        assert_eq!(
            during.text("ClusterStatus").as_deref(),
            Some(state::STATUS_MODIFYING),
            "case {case:?}: expected the cluster to leave {} while the change applies, got {:?} \
             with body {}",
            state::STATUS_AVAILABLE,
            during.text("ClusterStatus"),
            during.body
        );

        // And the next namespace call in that window is refused on the cluster's
        // state: the release as the modelled cluster-state fault naming the
        // cluster, the registration as the capability this cluster does not have
        // while it is busy.
        let released = emulator
            .call("DeregisterNamespace", &provisioned_namespace(cluster))
            .await;
        assert_refusal(
            case,
            &released,
            400,
            "InvalidClusterState",
            &cluster_not_available(cluster),
        );
        let registered = emulator
            .call("RegisterNamespace", &provisioned_namespace(cluster))
            .await;
        assert_refusal(
            case,
            &registered,
            400,
            "InvalidParameterValue",
            REGISTRATION_NOT_SUPPORTED,
        );

        // The window closes on the CLOCK, and the cluster takes a namespace change
        // again once it has.
        emulator.advance_clock(state::NAMESPACE_REGISTRATION_SPAN);
        let (settled, _polls) = emulator
            .poll_until(case, "DescribeClusters", &[("ClusterIdentifier", cluster)], |answer| {
                answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE)
            })
            .await;
        assert_eq!(
            settled.text("ClusterStatus").as_deref(),
            Some(state::STATUS_AVAILABLE),
            "case {case:?}: expected the cluster serving past the window, got {:?} with body {}",
            settled.text("ClusterStatus"),
            settled.body
        );
        let again = emulator
            .call("DeregisterNamespace", &provisioned_namespace(cluster))
            .await;
        assert_eq!(
            (again.status, again.text("Status").as_deref()),
            (200, Some(state::NAMESPACE_DEREGISTERING)),
            "case {case:?}: expected a namespace call accepted once the window closed, got {} \
             with body {}",
            again.status,
            again.body
        );
    }
}

/// A zero-ETL integration resolves by its own ARN at every status it passes
/// through — `creating`, the `creating` a refused delete left it in, `active` and
/// `deleting` — and stops resolving only once the teardown has finished, so a
/// client can poll one from its create to the end of its delete.
#[tokio::test]
async fn an_integration_is_reported_at_every_status_it_passes_through() {
    let emulator = Emulator::new();
    emulator.stop_clock();

    let cluster = "gate-order-integration";
    let case = "the data warehouse the integration replicates into";
    let created = create_provisioning_cluster(
        &emulator,
        case,
        cluster,
        &[("NodeType", "ra3.xlplus"), ("ClusterType", "single-node")],
    )
    .await;
    let namespace = created
        .text("ClusterNamespaceArn")
        .unwrap_or_else(|| panic!("case {case:?}: expected the cluster's namespace ARN in body {}", created.body));
    settle_cluster(&emulator, case, cluster).await;
    // The data warehouse is what AUTHORIZES an integration into it; WHICH grants a
    // policy has to state is the subject of [`crate::zero_etl_integration_authorization`].
    crate::zero_etl_integration_targets::authorize_target(&emulator, case, &namespace).await;

    let name = "gate-order-integration-flow";
    let arn = state::integration_arn(name, REGION);
    let integration = emulator
        .call(
            "CreateIntegration",
            &[
                ("IntegrationName", name),
                ("SourceArn", "arn:aws:s3:::gate-order-landing-zone"),
                ("TargetArn", namespace.as_str()),
            ],
        )
        .await;
    assert_eq!(
        (integration.status, integration.text("Status").as_deref()),
        (200, Some(state::INTEGRATION_STATUS_CREATING)),
        "case create the integration: expected 200 and {}, got {} with body {}",
        state::INTEGRATION_STATUS_CREATING,
        integration.status,
        integration.body
    );

    // Every status the record passes through, read back by the ARN the create
    // minted: what the record reports, and what a delete issued at that status
    // answers.
    let while_creating = emulator
        .call("DescribeIntegrations", &[("IntegrationArn", arn.as_str())])
        .await;
    assert_eq!(
        (
            while_creating.status,
            while_creating.text("Status").as_deref()
        ),
        (200, Some(state::INTEGRATION_STATUS_CREATING)),
        "case read the integration while it is coming up: expected 200 and {}, got {} with body {}",
        state::INTEGRATION_STATUS_CREATING,
        while_creating.status,
        while_creating.body
    );

    // A delete of an integration its data warehouse has not finished taking is
    // refused, and leaves the record exactly as it stands.
    let refused = emulator
        .call("DeleteIntegration", &[("IntegrationArn", arn.as_str())])
        .await;
    assert_refusal(
        "a delete while the integration is still coming up",
        &refused,
        400,
        "IntegrationConflictOperationFault",
        INTEGRATION_DELETE_WHILE_BUSY,
    );
    let after_refusal = emulator
        .call("DescribeIntegrations", &[("IntegrationArn", arn.as_str())])
        .await;
    assert_eq!(
        (
            after_refusal.status,
            after_refusal.text("Status").as_deref()
        ),
        (200, Some(state::INTEGRATION_STATUS_CREATING)),
        "case read the integration after the refused delete: expected it untouched in {}, got {} \
         with body {}",
        state::INTEGRATION_STATUS_CREATING,
        after_refusal.status,
        after_refusal.body
    );

    // Past its own span the integration is active, and the delete is taken.
    emulator.advance_clock(state::PROVISIONING_SPAN);
    let active = emulator
        .call("DescribeIntegrations", &[("IntegrationArn", arn.as_str())])
        .await;
    assert_eq!(
        (active.status, active.text("Status").as_deref()),
        (200, Some(state::INTEGRATION_STATUS_ACTIVE)),
        "case read the integration past its span: expected 200 and {}, got {} with body {}",
        state::INTEGRATION_STATUS_ACTIVE,
        active.status,
        active.body
    );
    let deleting = emulator
        .call("DeleteIntegration", &[("IntegrationArn", arn.as_str())])
        .await;
    assert_eq!(
        (deleting.status, deleting.text("Status").as_deref()),
        (200, Some(state::INTEGRATION_STATUS_DELETING)),
        "case delete the active integration: expected 200 and {}, got {} with body {}",
        state::INTEGRATION_STATUS_DELETING,
        deleting.status,
        deleting.body
    );
    let draining = emulator
        .call("DescribeIntegrations", &[("IntegrationArn", arn.as_str())])
        .await;
    assert_eq!(
        (draining.status, draining.text("Status").as_deref()),
        (200, Some(state::INTEGRATION_STATUS_DELETING)),
        "case read the integration while its delete drains: expected 200 and {}, got {} with body \
         {}",
        state::INTEGRATION_STATUS_DELETING,
        draining.status,
        draining.body
    );

    // The record stops resolving only once the teardown has finished — on the
    // clock, not on the call that asked for it.
    emulator.advance_clock(state::PROVISIONING_SPAN);
    let gone = emulator
        .call("DescribeIntegrations", &[("IntegrationArn", arn.as_str())])
        .await;
    assert_refusal(
        "read the integration once its teardown finished",
        &gone,
        404,
        "IntegrationNotFoundFault",
        INTEGRATION_ABSENT,
    );
}
