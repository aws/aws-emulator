// SPDX-License-Identifier: CC0-1.0

//! What a client that WAITS on this control plane spends per transition, driven over the real
//! wire path: a `restJson1` request through the multi-service router into the mounted service,
//! so what is asserted is what a polling client sees.
//!
//! ONE rule:
//!
//! > a transition this control plane owes the clock is dated so that a client waiting for it
//! > spends at most ONE of its own poll gaps on it — the transition is still in flight for the
//! > call that client takes straight after the one that started it, so the non-terminal status
//! > and the refusals that depend on it are observable at all, and it has already fallen due
//! > before the NEXT poll that client issues, at the cadences such clients poll on.
//!
//! The sequence a client that maintains a node runs waits on two of them: the provisioning a
//! `CreateDomain` starts — before which the domain publishes neither an address nor a node
//! census — and the run a `StartDomainMaintenance` starts. Each row drives that whole sequence
//! and reads the span each call WROTE off the record it wrote it on ([`Emulator::store`],
//! reached exactly as a handler reaches it) and relative to that record's own stamped instant,
//! so no span asserted here is measured by the host's clock: the wait for a settled domain and
//! the wait for a finished action both poll the CONDITION until it holds, and nothing sleeps for
//! a span. The ONE assertion that spans two calls is the read taken right after the create,
//! which is the rule's own lower bound — it holds while the provisioning window outlasts a
//! single round trip, which is the tripwire it exists to be, and its failure message reports the
//! gap it measured so a stalled host is told apart from a collapsed window.
//!
//! [`super::maintenance_walk_observability`] owns the statuses the maintenance walk reports —
//! and the cadences these clients poll on, and the reader of the run a start owed, both of which
//! this suite takes from it rather than keeping a second copy — while
//! [`super::provisioning_is_observable_after_a_create`] owns what each reader answers while a
//! domain is still coming up. What this suite adds is the COST of waiting, across BOTH
//! transitions of the sequence rather than the maintenance walk alone.
//!
//! The rows span what the rule generalises over — the cluster a create asks for, and the action
//! the client maintains a node with, since the span a transition is owed is a property of the
//! transition and not of the configuration it is applied to — and every row is asserted against
//! every cadence a client of that transition polls on.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    MAINTENANCE_STATUS_PENDING, MAINTENANCE_STATUS_SUCCESS, NODE_TYPE_DATA,
    PROCESSING_STATUS_CREATING,
};

use super::domain_lifecycle::{
    poll_until, publishes_an_address, settled_domain, string_member, Emulator,
};
use super::domain_maintenance::{list, node_of, start, status};
use super::maintenance_walk_observability::{owed_run, CLIENT_POLL_GAPS};

/// The gaps between two polls of a client waiting for a DOMAIN's lifecycle to settle.
///
/// The rows span the cadences such clients wait on: the recorded clients sample a domain's
/// readiness every 30 s and the progress of a configuration change on it every 4 s, which is
/// the tightest cadence any recorded client of this service polls a domain's lifecycle on —
/// provisioning a cluster is work this service takes minutes over, so none polls it tighter.
/// The maintenance walk, which the same clients poll far more tightly, is measured against
/// [`CLIENT_POLL_GAPS`] instead.
const DOMAIN_POLL_GAPS: [Duration; 3] = [
    Duration::from_secs(4),
    Duration::from_secs(15),
    Duration::from_secs(30),
];

/// One client's domain: what a failure reports the case by, the domain it creates, the cluster
/// it asks for — three data nodes at least, so a node of it can be taken out of service — and
/// the `MaintenanceType` it then maintains one of those nodes with.
struct Row {
    case: &'static str,
    domain: &'static str,
    cluster: Value,
    action: &'static str,
}

/// The rows: the cluster the create asks for and the action the client starts, which is what
/// the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a single-zone cluster of three data nodes",
            domain: "poll-cost-single-zone",
            cluster: json!({ "InstanceType": "t3.small.search", "InstanceCount": 3 }),
            action: "RESTART_SEARCH_PROCESS",
        },
        Row {
            case: "a zone-aware cluster with dedicated master nodes",
            domain: "poll-cost-zone-aware",
            cluster: json!({
                "InstanceType": "r6g.large.search",
                "InstanceCount": 4,
                "DedicatedMasterEnabled": true,
                "DedicatedMasterType": "m5.large.search",
                "DedicatedMasterCount": 3,
                "ZoneAwarenessEnabled": true,
                "ZoneAwarenessConfig": { "AvailabilityZoneCount": 2 },
            }),
            action: "REBOOT_NODE",
        },
    ]
}

/// Assert the span a call that started a transition wrote, `run`, measured from the instant
/// that call stamped on the record: the transition is owed a span at all, and that span falls
/// due inside the gap between two polls of a client waiting on it.
fn owed_inside_one_poll_gap(case: &str, run: Duration, gaps: &[Duration]) {
    assert!(
        run > Duration::ZERO,
        "case {case}: expected the transition to be owed a span, so the non-terminal status and \
         the refusals that depend on it are observable to the call a client takes next, got \
         {run:?}"
    );
    for gap in gaps {
        assert!(
            run <= *gap,
            "case {case}: expected the transition to fall due inside the gap between two polls \
             of a client polling every {gap:?}, so it reads the settled value on the next poll \
             it issues instead of spending one of its own intervals, got {run:?}"
        );
    }
}

/// The provisioning the create of `domain` owed it, read off the stored record that call wrote:
/// how long after the instant it stamped the clock owes the domain its settled configuration.
fn provisioning_run(emulator: &Emulator, domain: &str, case: &str) -> Duration {
    let store = emulator.store();
    let guard = store.lock();
    let record = guard
        .domains
        .get(domain)
        .unwrap_or_else(|| panic!("case {case}: expected the store to hold the domain {domain}"));
    record
        .processing_until
        .unwrap_or_else(|| {
            panic!("case {case}: expected the create to owe {domain} its provisioning")
        })
        .duration_since(record.created_at)
        .unwrap_or_default()
}

/// RULE: each transition the sequence a maintenance client runs waits on — the provisioning a
/// create starts, and the run a start starts — is owed a span that outlasts the call taken
/// right after the one that started it and falls due inside the gap between two of that
/// client's polls, so the client reads the value it waits for on the next poll it issues.
#[tokio::test]
async fn each_transition_of_the_maintenance_sequence_costs_a_waiter_one_poll_gap() {
    let emulator = Emulator::new();
    for row in rows() {
        // The provisioning a create starts. The create answers the domain in the non-terminal
        // status, publishing no address, and the record it wrote says when the cluster behind
        // that address is owed.
        let case = format!("{}: CreateDomain({})", row.case, row.domain);
        let answer = emulator
            .create(json!({ "DomainName": row.domain, "ClusterConfig": row.cluster }))
            .await;
        let answered = SystemTime::now();
        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        let created = answer.body["DomainStatus"].clone();
        assert_eq!(
            (
                created["Processing"].as_bool(),
                created["DomainProcessingStatus"].as_str(),
                publishes_an_address(&created),
            ),
            (Some(true), Some(PROCESSING_STATUS_CREATING), false),
            "case {case}: expected the create to answer a domain being provisioned, with no \
             address published, got {created:?}"
        );
        owed_inside_one_poll_gap(
            &case,
            provisioning_run(&emulator, row.domain, &case),
            &DOMAIN_POLL_GAPS,
        );
        // The span outlasts the call the client takes NEXT: the domain was still being
        // provisioned when the create answered, so that call reads it in flight.
        let still_provisioning = emulator.describe(row.domain).await;
        assert_eq!(
            (
                still_provisioning.body["DomainStatus"]["Processing"].as_bool(),
                still_provisioning.body["DomainStatus"]["DomainProcessingStatus"].as_str(),
            ),
            (Some(true), Some(PROCESSING_STATUS_CREATING)),
            "case {case}: expected the call taken right after the create ({:?} later) to still \
             read the domain being provisioned, got {:?}",
            SystemTime::now().duration_since(answered).unwrap_or_default(),
            still_provisioning.body
        );

        // The client polls the condition it waits for. The provisioned domain publishes its
        // address, and the census it needs a node id from is readable by then.
        let settled = settled_domain(&emulator, row.domain).await;
        assert!(
            publishes_an_address(&settled),
            "case {case}: expected the provisioned domain to publish an address, got {settled:?}"
        );
        let node_id = node_of(&emulator, row.domain, NODE_TYPE_DATA).await;

        // The run a start starts, on a node that census published.
        let case = format!("{}: StartDomainMaintenance({})", row.case, row.action);
        let answer = start(&emulator, row.domain, row.action, Some(&node_id)).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        let maintenance_id = string_member(&answer.body, "MaintenanceId", &case);
        // Read through the sibling suite's reader, so the run this start owed is measured the
        // one way: off the record, relative to the instant the start stamped on it.
        let (written, begins, completes) = owed_run(&emulator, row.domain, &maintenance_id);
        assert_eq!(
            written, MAINTENANCE_STATUS_PENDING,
            "case {case}: expected the accepted action to be written in the status an action \
             that has not begun is reported in, got {written:?}"
        );
        // Both ends of the run: the step the action begins with is owed a span of its own — so
        // the statuses it is under way in are observable — and the WHOLE run falls due inside
        // the gap between two of that client's polls.
        owed_inside_one_poll_gap(&format!("{case} beginning"), begins, &CLIENT_POLL_GAPS);
        owed_inside_one_poll_gap(&format!("{case} completion"), completes, &CLIENT_POLL_GAPS);

        // Nothing but the status read carries the action to its terminal status: the client
        // issues no further step, and waits for the CONDITION rather than for a span.
        poll_until(&case, || async {
            let answer = status(&emulator, row.domain, &maintenance_id).await;
            assert_eq!(
                answer.status, 200,
                "case {case}: expected 200 from every poll, got {} with {:?}",
                answer.status, answer.body
            );
            answer.body["Status"].as_str() == Some(MAINTENANCE_STATUS_SUCCESS)
        })
        .await;

        // And the listing carries that same action under that same terminal status.
        let listed = list(&emulator, row.domain, "").await;
        assert_eq!(
            listed.status, 200,
            "case {case}: expected 200 from ListDomainMaintenances, got {} with {:?}",
            listed.status, listed.body
        );
        let row_listed = listed.body["DomainMaintenances"]
            .as_array()
            .and_then(|rows| {
                rows.iter()
                    .find(|listed| listed["MaintenanceId"].as_str() == Some(maintenance_id.as_str()))
                    .cloned()
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: expected the started action to be listed, got {:?}",
                    listed.body
                )
            });
        assert_eq!(
            (
                row_listed["Status"].as_str(),
                row_listed["Action"].as_str(),
                row_listed["NodeId"].as_str(),
            ),
            (
                Some(MAINTENANCE_STATUS_SUCCESS),
                Some(row.action),
                Some(node_id.as_str()),
            ),
            "case {case}: expected the listing to carry the finished action the client started, \
             got {row_listed:?}"
        );
    }
}
