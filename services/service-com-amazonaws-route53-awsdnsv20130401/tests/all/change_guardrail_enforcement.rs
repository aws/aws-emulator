// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule: a Change Guardrail a hosted zone has turned ON is
//! EVALUATED — `ChangeResourceRecordSets` checks every change in the batch against it and
//! refuses the whole batch when a check fails — and which guardrails a zone may turn on at
//! all is decided by the zone's tier.
//!
//! `ChangeGuardrail`'s own documentation: "A Change Guardrail checks each change to the
//! records in a hosted zone, and rejects the change if the check fails. … When you submit a
//! `ChangeResourceRecordSets` request, Route 53 checks each change against every guardrail
//! that is turned on. If a check fails, Route 53 rejects the whole request and returns an
//! error that identifies the guardrail. If every check passes, Route 53 applies the
//! changes." So the decision is driven by the zone's own guardrail state, both ways: the
//! same batch is refused on a zone that has armed the guardrail and applied on a zone that
//! has not. `ChangeGuardrail$Name` closes with "The tier of the hosted zone determines which
//! guardrails it includes and which ones you can turn on", which is the other half tested
//! here.
//!
//! `NS_OCCLUSION_CHECK` — "this guardrail rejects a change that leaves records under a
//! delegated subdomain, where resolvers never use them" — is the guardrail the batch tables
//! below drive, because an NS record set at a name other than the zone's apex hands that name
//! and everything below it to another zone's name servers.
//!
//! One batch is one row of that class, so the tables span it: the two sides of an occlusion
//! written in one batch and in separate ones, the delegation created above existing records
//! and a record created under an existing delegation, several labels of depth, a name that
//! merely shares the delegation's text prefix, both write actions, the deletes that leave no
//! occlusion behind, and the zone's own apex NS, which is its authority rather than a
//! delegation. Every assertion is on the HTTP/restXml answer a Route 53 client sees, through
//! the SAME harness the sibling hosted-zone suites use.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    CHANGE_GUARDRAIL_DISABLED, CHANGE_GUARDRAIL_ENABLED, HOSTED_ZONE_TIER_ADVANCED,
    HOSTED_ZONE_TIER_STANDARD,
};

use crate::hosted_zone_change_guardrails::{
    create_zone_with_guardrails, reported_set, update_guardrails,
};
use crate::hosted_zone_change_history::update_tier;
use crate::hosted_zone_features_envelope::PUBLISHED_GUARDRAILS;
use crate::hosted_zone_records::{
    call, change_batch_body, change_element, create_zone_ok, router, RecordRow, Reply,
};
use crate::vpc_associations::{bare_zone_id, get_zone};

/// The guardrail the change-batch tables drive.
const NS_OCCLUSION_CHECK: &str = "NS_OCCLUSION_CHECK";

/// Submit a batch of already-rendered `<Change>` elements to one zone.
async fn submit(router: &MultiServiceRouter, zone_id: &str, changes: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(changes, None),
    )
    .await
}

/// The `<Change>` elements of one table row.
fn changes_of(rows: &[(&str, RecordRow)]) -> String {
    rows.iter()
        .map(|(action, row)| change_element(action, row))
        .collect()
}

/// The per-RRSet message a guardrail refusal carries, as Route 53 words it: the RRSet it is
/// about, the guardrail that refused it, and the guardrail's own explanation.
///
/// Written out here rather than taken from the service's own helper, so this suite pins the
/// WORDING instead of agreeing with whatever the service formats.
fn guardrail_message(name: &str, rr_type: &str, explanation: &str) -> String {
    format!("RRSet with DNS name {name}, type {rr_type}. {NS_OCCLUSION_CHECK}: {explanation}")
}

/// What the refusal of the NS record set that would occlude a record says.
fn occluding_message(delegation: &str, occluded_name: &str, occluded_type: &str) -> String {
    guardrail_message(
        delegation,
        "NS",
        &format!(
            "The NS record at '{delegation}' cannot be created because it would occlude \
             existing record '{occluded_name}' ({occluded_type}). This record would become \
             unreachable as queries would be delegated to the new nameservers. Verify intended \
             records to keep exist in the delegation target zone and delete the records in this \
             change batch or opt out once you are sure it is safe."
        ),
    )
}

/// What the refusal of a record set standing under a delegation says.
fn occluded_message(name: &str, rr_type: &str, delegation: &str) -> String {
    guardrail_message(
        name,
        rr_type,
        &format!(
            "The {rr_type} record '{name}' cannot be created because it would be occluded by \
             the NS delegation at '{delegation}'. Records below an NS delegation are served by \
             the delegated nameservers, not this hosted zone. Create the records in the child \
             zone or remove the parent NS in the same batch if safe."
        ),
    )
}

/// One RRSet a guardrail refuses, and which side of the occlusion it stands on.
#[derive(Debug, Clone, Copy)]
enum Refused {
    /// The NS record set that would occlude a record: its own name, and the name and type of
    /// the record it would occlude.
    Delegation(&'static str, &'static str, &'static str),
    /// A record set that would stand under a delegation: its own name and type, and the name
    /// of the delegation above it.
    Occluded(&'static str, &'static str, &'static str),
}

impl Refused {
    fn message(self) -> String {
        match self {
            Self::Delegation(delegation, occluded_name, occluded_type) => {
                occluding_message(delegation, occluded_name, occluded_type)
            }
            Self::Occluded(name, rr_type, delegation) => occluded_message(name, rr_type, delegation),
        }
    }
}

/// One row of the change-batch table.
struct BatchCase {
    case: &'static str,
    /// The zone the row drives, so the rows cannot disturb each other.
    zone: &'static str,
    /// Changes applied BEFORE the guardrail is armed, which is how a row reaches a zone that
    /// already holds a delegation or a record below one.
    setup: &'static [(&'static str, RecordRow)],
    /// The batch submitted with the guardrail armed.
    batch: &'static [(&'static str, RecordRow)],
    /// The RRSets the refusal must name, in the order it reports them; empty when the batch
    /// must be applied.
    refused: &'static [Refused],
}

/// The `ResourceRecordSetCount` a hosted-zone read reports.
async fn record_set_count(router: &MultiServiceRouter, zone_id: &str) -> i64 {
    let reply = get_zone(router, zone_id).await;
    reply
        .first("ResourceRecordSetCount")
        .unwrap_or_else(|| {
            panic!(
                "a hosted-zone read reports ResourceRecordSetCount, got body {}",
                reply.body
            )
        })
        .parse()
        .expect("ResourceRecordSetCount is an integer")
}

/// Arm one guardrail on one zone through the API, requiring the request to be served.
async fn arm(router: &MultiServiceRouter, case: &str, zone_id: &str, guardrail: &str) {
    let reply = update_guardrails(router, zone_id, &[(guardrail, CHANGE_GUARDRAIL_ENABLED)]).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from UpdateHostedZoneFeatures arming {guardrail}, got {} \
         with body {}",
        reply.status, reply.body
    );
}

/// The table: one batch per way a change can stand on either side of a delegation, and the
/// ways it cannot.
fn batch_cases() -> [BatchCase; 9] {
    [
        BatchCase {
            case: "both sides of the occlusion created in one batch",
            zone: "one-batch.example.com",
            setup: &[],
            batch: &[
                (
                    "CREATE",
                    RecordRow {
                        name: "delegated.one-batch.example.com",
                        rr_type: "NS",
                        ttl: 172_800,
                        values: &["ns1.example.net."],
                    },
                ),
                (
                    "CREATE",
                    RecordRow {
                        name: "host.delegated.one-batch.example.com",
                        rr_type: "A",
                        ttl: 300,
                        values: &["192.0.2.10"],
                    },
                ),
            ],
            refused: &[
                Refused::Delegation(
                    "delegated.one-batch.example.com.",
                    "host.delegated.one-batch.example.com.",
                    "A",
                ),
                Refused::Occluded(
                    "host.delegated.one-batch.example.com.",
                    "A",
                    "delegated.one-batch.example.com.",
                ),
            ],
        },
        BatchCase {
            case: "a record created under a delegation the zone already holds",
            zone: "existing-ns.example.com",
            setup: &[(
                "CREATE",
                RecordRow {
                    name: "delegated.existing-ns.example.com",
                    rr_type: "NS",
                    ttl: 172_800,
                    values: &["ns1.example.net."],
                },
            )],
            batch: &[(
                "CREATE",
                RecordRow {
                    name: "host.delegated.existing-ns.example.com",
                    rr_type: "A",
                    ttl: 300,
                    values: &["192.0.2.11"],
                },
            )],
            refused: &[Refused::Occluded(
                "host.delegated.existing-ns.example.com.",
                "A",
                "delegated.existing-ns.example.com.",
            )],
        },
        BatchCase {
            case: "a delegation created above a record the zone already holds",
            zone: "existing-record.example.com",
            setup: &[(
                "CREATE",
                RecordRow {
                    name: "host.sub.existing-record.example.com",
                    rr_type: "A",
                    ttl: 300,
                    values: &["192.0.2.12"],
                },
            )],
            batch: &[(
                "CREATE",
                RecordRow {
                    name: "sub.existing-record.example.com",
                    rr_type: "NS",
                    ttl: 172_800,
                    values: &["ns1.example.net."],
                },
            )],
            refused: &[Refused::Delegation(
                "sub.existing-record.example.com.",
                "host.sub.existing-record.example.com.",
                "A",
            )],
        },
        BatchCase {
            case: "an UPSERT under a delegation, which writes the record set just as a CREATE \
                   does",
            zone: "upsert.example.com",
            setup: &[(
                "CREATE",
                RecordRow {
                    name: "delegated.upsert.example.com",
                    rr_type: "NS",
                    ttl: 172_800,
                    values: &["ns1.example.net."],
                },
            )],
            batch: &[(
                "UPSERT",
                RecordRow {
                    name: "host.delegated.upsert.example.com",
                    rr_type: "TXT",
                    ttl: 60,
                    values: &["\"owned\""],
                },
            )],
            refused: &[Refused::Occluded(
                "host.delegated.upsert.example.com.",
                "TXT",
                "delegated.upsert.example.com.",
            )],
        },
        BatchCase {
            case: "a record several labels below the delegation",
            zone: "deep.example.com",
            setup: &[(
                "CREATE",
                RecordRow {
                    name: "delegated.deep.example.com",
                    rr_type: "NS",
                    ttl: 172_800,
                    values: &["ns1.example.net."],
                },
            )],
            batch: &[(
                "CREATE",
                RecordRow {
                    name: "a.b.host.delegated.deep.example.com",
                    rr_type: "A",
                    ttl: 300,
                    values: &["192.0.2.13"],
                },
            )],
            refused: &[Refused::Occluded(
                "a.b.host.delegated.deep.example.com.",
                "A",
                "delegated.deep.example.com.",
            )],
        },
        BatchCase {
            case: "a name that only shares the delegation's text prefix, which is no label of \
                   it",
            zone: "sibling.example.com",
            setup: &[(
                "CREATE",
                RecordRow {
                    name: "delegated.sibling.example.com",
                    rr_type: "NS",
                    ttl: 172_800,
                    values: &["ns1.example.net."],
                },
            )],
            batch: &[(
                "CREATE",
                RecordRow {
                    name: "delegated-host.sibling.example.com",
                    rr_type: "A",
                    ttl: 300,
                    values: &["192.0.2.14"],
                },
            )],
            refused: &[],
        },
        BatchCase {
            case: "a batch that deletes the record under the delegation leaves nothing occluded",
            zone: "deleting.example.com",
            setup: &[
                (
                    "CREATE",
                    RecordRow {
                        name: "delegated.deleting.example.com",
                        rr_type: "NS",
                        ttl: 172_800,
                        values: &["ns1.example.net."],
                    },
                ),
                (
                    "CREATE",
                    RecordRow {
                        name: "host.delegated.deleting.example.com",
                        rr_type: "A",
                        ttl: 300,
                        values: &["192.0.2.15"],
                    },
                ),
            ],
            batch: &[(
                "DELETE",
                RecordRow {
                    name: "host.delegated.deleting.example.com",
                    rr_type: "A",
                    ttl: 300,
                    values: &["192.0.2.15"],
                },
            )],
            refused: &[],
        },
        BatchCase {
            case: "the delegation removed in the same batch that writes a record below it",
            zone: "freeing.example.com",
            setup: &[(
                "CREATE",
                RecordRow {
                    name: "delegated.freeing.example.com",
                    rr_type: "NS",
                    ttl: 172_800,
                    values: &["ns1.example.net."],
                },
            )],
            batch: &[
                (
                    "DELETE",
                    RecordRow {
                        name: "delegated.freeing.example.com",
                        rr_type: "NS",
                        ttl: 172_800,
                        values: &["ns1.example.net."],
                    },
                ),
                (
                    "CREATE",
                    RecordRow {
                        name: "host.delegated.freeing.example.com",
                        rr_type: "A",
                        ttl: 300,
                        values: &["192.0.2.16"],
                    },
                ),
            ],
            refused: &[],
        },
        BatchCase {
            case: "the zone's own apex NS, which is its authority rather than a delegation",
            zone: "apex.example.com",
            setup: &[(
                "CREATE",
                RecordRow {
                    name: "host.apex.example.com",
                    rr_type: "A",
                    ttl: 300,
                    values: &["192.0.2.17"],
                },
            )],
            batch: &[(
                "UPSERT",
                RecordRow {
                    name: "apex.example.com",
                    rr_type: "NS",
                    ttl: 172_800,
                    values: &["ns1.example.net."],
                },
            )],
            refused: &[],
        },
    ]
}

// ---------------------------------------------------------------------------
// An armed guardrail decides the batch
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_armed_occlusion_guardrail_refuses_the_changes_that_would_leave_records_under_a_delegation(
) {
    let router = router();
    for (index, row) in batch_cases().iter().enumerate() {
        let zone_id = create_zone_ok(&router, row.zone, &format!("occlusion-{index}")).await;
        // The row's starting point is reached BEFORE the guardrail is armed, so what the
        // guardrail judges is the CHANGES of the batch below rather than the state the zone
        // was already in.
        if !row.setup.is_empty() {
            let seeded = submit(&router, &zone_id, &changes_of(row.setup)).await;
            assert_eq!(
                seeded.status, 200,
                "case {:?}: expected 200 seeding the zone, got {} with body {}",
                row.case, seeded.status, seeded.body
            );
        }
        arm(&router, row.case, &zone_id, NS_OCCLUSION_CHECK).await;
        let before = record_set_count(&router, &zone_id).await;

        let reply = submit(&router, &zone_id, &changes_of(row.batch)).await;
        if row.refused.is_empty() {
            assert_eq!(
                reply.status, 200,
                "case {:?}: the armed guardrail refuses nothing here, so expected 200, got {} \
                 with body {}",
                row.case, reply.status, reply.body
            );
            continue;
        }

        assert_eq!(
            reply.status, 400,
            "case {:?}: expected 400 from the armed guardrail, got {} with body {}",
            row.case, reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            "InvalidChangeBatch",
            "case {:?}: expected error code InvalidChangeBatch, got {:?} with body {}",
            row.case,
            reply.error_code(),
            reply.body
        );
        let expected = format!(
            "[{}]",
            row.refused
                .iter()
                .map(|refused| refused.message())
                .collect::<Vec<String>>()
                .join(", ")
        );
        let reported = reply.first("Error/Message").unwrap_or_default();
        assert_eq!(
            reported, expected,
            "case {:?}: expected the refusal to carry one message per offending RRSet \
             ({expected:?}), got {reported:?}",
            row.case
        );
        // "Route 53 validates the changes in the request and then either makes all or none
        // of the changes": a refused batch leaves the zone exactly as it was.
        let after = record_set_count(&router, &zone_id).await;
        assert_eq!(
            after, before,
            "case {:?}: a refused batch changes nothing, so the zone must still hold \
             {before} record sets, got {after}",
            row.case
        );
    }
}

// ---------------------------------------------------------------------------
// The decision follows the zone's guardrail state, both ways
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_batch_an_armed_guardrail_refuses_is_applied_once_the_guardrail_is_turned_off() {
    // The other half of the rule: the accept/refuse decision is driven by the zone's CURRENT
    // guardrail state, so a caller that opts out to make a deliberate delegation change can
    // make it — and a caller that opts back in is protected again.
    let router = router();
    let zone = "toggle.example.com";
    let zone_id = create_zone_ok(&router, zone, "occlusion-toggle").await;
    let delegation = [
        (
            "CREATE",
            RecordRow {
                name: "delegated.toggle.example.com",
                rr_type: "NS",
                ttl: 172_800,
                values: &["ns1.example.net."],
            },
        ),
        (
            "CREATE",
            RecordRow {
                name: "host.delegated.toggle.example.com",
                rr_type: "A",
                ttl: 300,
                values: &["192.0.2.20"],
            },
        ),
    ];
    let batch = changes_of(&delegation);

    arm(&router, "armed", &zone_id, NS_OCCLUSION_CHECK).await;
    let refused = submit(&router, &zone_id, &batch).await;
    assert_eq!(
        refused.status, 400,
        "armed: expected 400, got {} with body {}",
        refused.status, refused.body
    );
    let seeded_count = record_set_count(&router, &zone_id).await;

    // Opt out: "delete the records in this change batch or opt out once you are sure it is
    // safe" — the guardrail the zone turns off checks nothing.
    let off = update_guardrails(
        &router,
        &zone_id,
        &[(NS_OCCLUSION_CHECK, CHANGE_GUARDRAIL_DISABLED)],
    )
    .await;
    assert_eq!(
        off.status, 200,
        "expected 200 turning the guardrail off, got {} with body {}",
        off.status, off.body
    );

    let applied = submit(&router, &zone_id, &batch).await;
    assert_eq!(
        applied.status, 200,
        "opted out: expected 200, got {} with body {}",
        applied.status, applied.body
    );
    let status = applied.first("ChangeInfo/Status").unwrap_or_default();
    assert!(
        status == "PENDING" || status == "INSYNC",
        "opted out: the accepted batch must answer a change a caller can poll, got \
         {status:?} with body {}",
        applied.body
    );
    // BACKED: the records the accepted batch wrote are in the zone, read back through the
    // list the zone answers with.
    let listed = call(
        &router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        "",
    )
    .await;
    for (_, row) in &delegation {
        let canonical = format!("{}.", row.name);
        assert!(
            listed.all("ResourceRecordSet/Name").contains(&&*canonical),
            "opted out: the zone must hold {canonical:?} after the accepted batch, got body {}",
            listed.body
        );
    }
    let after = record_set_count(&router, &zone_id).await;
    assert_eq!(
        after,
        seeded_count + 2,
        "opted out: the accepted batch adds its two record sets, expected {}, got {after}",
        seeded_count + 2
    );

    // Opt back in: the same change at another name is refused again, so the decision is the
    // zone's state rather than anything the first refusal left behind.
    arm(&router, "re-armed", &zone_id, NS_OCCLUSION_CHECK).await;
    let again = submit(
        &router,
        &zone_id,
        &changes_of(&[
            (
                "CREATE",
                RecordRow {
                    name: "second.toggle.example.com",
                    rr_type: "NS",
                    ttl: 172_800,
                    values: &["ns1.example.net."],
                },
            ),
            (
                "CREATE",
                RecordRow {
                    name: "host.second.toggle.example.com",
                    rr_type: "A",
                    ttl: 300,
                    values: &["192.0.2.21"],
                },
            ),
        ]),
    )
    .await;
    assert_eq!(
        again.status, 400,
        "re-armed: expected 400, got {} with body {}",
        again.status, again.body
    );
}

#[tokio::test]
async fn a_zone_that_never_armed_the_guardrail_applies_the_same_batch() {
    // The guardrail is per-ZONE state, and every zone starts with it off: the batch the
    // armed zone above is refused is applied here unchanged.
    let router = router();
    let zone_id = create_zone_ok(&router, "unarmed.example.com", "occlusion-unarmed").await;
    let reply = submit(
        &router,
        &zone_id,
        &changes_of(&[
            (
                "CREATE",
                RecordRow {
                    name: "delegated.unarmed.example.com",
                    rr_type: "NS",
                    ttl: 172_800,
                    values: &["ns1.example.net."],
                },
            ),
            (
                "CREATE",
                RecordRow {
                    name: "host.delegated.unarmed.example.com",
                    rr_type: "A",
                    ttl: 300,
                    values: &["192.0.2.30"],
                },
            ),
        ]),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "expected 200 on a zone with no guardrail armed, got {} with body {}",
        reply.status, reply.body
    );
}

// ---------------------------------------------------------------------------
// The tier decides which guardrails a zone may turn on
// ---------------------------------------------------------------------------

/// One row of the tier table: a guardrail, and whether only the `ADVANCED` tier offers it.
///
/// Written out here rather than taken from the service's own split
/// (`…state::change_guardrails::ADVANCED_TIER_GUARDRAILS`), so this suite pins which
/// guardrails each tier offers instead of agreeing with whatever the service holds. Source:
/// `ChangeGuardrail$Name` (`smithy_query(query="doc", shape="ChangeGuardrail",
/// member="Name")`), whose per-guardrail text gives the split — the three `NS_…` checks
/// judge the NS record a change carries, while the three that "reject deleting" a record
/// something else still relies on need the per-zone usage knowledge the `ADVANCED` tier is
/// the tier of ("a tier that includes Change History and offers more optional features",
/// `HostedZoneTier`).
const ADVANCED_ONLY: [(&str, bool); 6] = [
    ("NS_OCCLUSION_CHECK", false),
    ("NS_DELEGATION_AUTHORITY_CHECK", false),
    ("NS_FORMAT_CHECK", false),
    ("ALIAS_TARGET_CHECK", true),
    ("ACTIVE_RECORD_CHECK", true),
    ("ACTIVE_DELEGATION_CHECK", true),
];

/// The status a hosted-zone read reports for one guardrail of one zone.
async fn reported_status(router: &MultiServiceRouter, zone_id: &str, guardrail: &str) -> String {
    let reply = get_zone(router, zone_id).await;
    reported_set(&reply)
        .into_iter()
        .find(|(name, _)| *name == guardrail)
        .map(|(_, status)| status.to_string())
        .unwrap_or_else(|| {
            panic!(
                "a hosted-zone read reports every guardrail, {guardrail} among them; body {}",
                reply.body
            )
        })
}

#[tokio::test]
async fn a_guardrail_outside_the_zones_tier_is_refused_whichever_request_asks_for_it() {
    // The rule: "the tier of the hosted zone determines which guardrails it includes and
    // which ones you can turn on", so a request naming a guardrail the zone's tier does not
    // offer asks for a feature the zone cannot have — whichever status it asks for, and
    // whether it is the create or the features update that names it. The rows span every
    // published guardrail, so the ones each tier offers are pinned rather than sampled.
    let router = router();
    for (index, (guardrail, advanced_only)) in ADVANCED_ONLY.into_iter().enumerate() {
        assert!(
            PUBLISHED_GUARDRAILS.contains(&guardrail),
            "case {guardrail:?}: the table names the published guardrails"
        );
        let zone_id = create_zone_ok(
            &router,
            "tier-gate.example.com",
            &format!("tier-gate-{index}"),
        )
        .await;
        let refusal = format!("Feature {guardrail} is not available for tier {HOSTED_ZONE_TIER_STANDARD}");

        for status in [CHANGE_GUARDRAIL_ENABLED, CHANGE_GUARDRAIL_DISABLED] {
            let reply = update_guardrails(&router, &zone_id, &[(guardrail, status)]).await;
            if advanced_only {
                assert_eq!(
                    reply.status, 400,
                    "case {guardrail:?} asked for {status}: expected 400 on a \
                     {HOSTED_ZONE_TIER_STANDARD} zone, got {} with body {}",
                    reply.status, reply.body
                );
                assert_eq!(
                    reply.error_code(),
                    "InvalidInput",
                    "case {guardrail:?} asked for {status}: expected error code InvalidInput, \
                     got {:?} with body {}",
                    reply.error_code(),
                    reply.body
                );
                let message = reply.first("Error/Message").unwrap_or_default();
                assert_eq!(
                    message, refusal,
                    "case {guardrail:?} asked for {status}: expected the refusal {refusal:?}, \
                     got {message:?}"
                );
            } else {
                assert_eq!(
                    reply.status, 200,
                    "case {guardrail:?} asked for {status}: the tier offers it, so expected \
                     200, got {} with body {}",
                    reply.status, reply.body
                );
            }
        }

        // A guardrail outside the tier is reported OFF: the refusals above left the zone's
        // set as it was. One the tier offers is off too, because the last request that named
        // it asked for OFF.
        let held = reported_status(&router, &zone_id, guardrail).await;
        assert_eq!(
            held, CHANGE_GUARDRAIL_DISABLED,
            "case {guardrail:?}: expected the zone to report it {CHANGE_GUARDRAIL_DISABLED}, \
             got {held:?}"
        );

        // The create names the same list and is held to the same tier, because every new
        // zone is created in the STANDARD tier.
        let created = create_zone_with_guardrails(
            &router,
            "tier-gate-create.example.com",
            &format!("tier-gate-create-{index}"),
            &[(guardrail, CHANGE_GUARDRAIL_ENABLED)],
        )
        .await;
        if advanced_only {
            assert_eq!(
                created.status, 400,
                "case {guardrail:?}: expected 400 from CreateHostedZone, got {} with body {}",
                created.status, created.body
            );
            let message = created.first("Error/Message").unwrap_or_default();
            assert_eq!(
                message, refusal,
                "case {guardrail:?}: expected the create to be refused with {refusal:?}, got \
                 {message:?}"
            );
        } else {
            assert_eq!(
                created.status, 201,
                "case {guardrail:?}: expected 201 from CreateHostedZone, got {} with body {}",
                created.status, created.body
            );
            let held = reported_status(&router, &bare_zone_id(&created), guardrail).await;
            assert_eq!(
                held, CHANGE_GUARDRAIL_ENABLED,
                "case {guardrail:?}: the create turned it on, so the zone must report it \
                 {CHANGE_GUARDRAIL_ENABLED}, got {held:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_zone_moved_to_the_advanced_tier_may_turn_on_every_guardrail_and_loses_them_on_the_way_back(
) {
    // The same rule from the other side: the tier is what decides, so a zone that moves to
    // the tier offering a guardrail may turn it on — and "Route 53 also disables any enabled
    // features that the new tier doesn't include" (`UpdateHostedZoneTier`), so moving back
    // leaves the guardrails that tier does not offer off.
    let router = router();
    let zone_id = create_zone_ok(&router, "tier-move.example.com", "tier-move").await;
    let moved = update_tier(&router, &zone_id, HOSTED_ZONE_TIER_ADVANCED, false).await;
    assert_eq!(
        moved.status, 200,
        "expected 200 from UpdateHostedZoneTier, got {} with body {}",
        moved.status, moved.body
    );

    for (guardrail, _) in ADVANCED_ONLY {
        let reply = update_guardrails(&router, &zone_id, &[(guardrail, CHANGE_GUARDRAIL_ENABLED)])
            .await;
        assert_eq!(
            reply.status, 200,
            "case {guardrail:?}: the {HOSTED_ZONE_TIER_ADVANCED} tier offers every guardrail, \
             so expected 200, got {} with body {}",
            reply.status, reply.body
        );
        let held = reported_status(&router, &zone_id, guardrail).await;
        assert_eq!(
            held, CHANGE_GUARDRAIL_ENABLED,
            "case {guardrail:?}: expected the zone to report it {CHANGE_GUARDRAIL_ENABLED}, got \
             {held:?}"
        );
    }

    let back = update_tier(&router, &zone_id, HOSTED_ZONE_TIER_STANDARD, false).await;
    assert_eq!(
        back.status, 200,
        "expected 200 moving back to {HOSTED_ZONE_TIER_STANDARD}, got {} with body {}",
        back.status, back.body
    );
    for (guardrail, advanced_only) in ADVANCED_ONLY {
        let held = reported_status(&router, &zone_id, guardrail).await;
        let expected = if advanced_only {
            CHANGE_GUARDRAIL_DISABLED
        } else {
            CHANGE_GUARDRAIL_ENABLED
        };
        assert_eq!(
            held, expected,
            "case {guardrail:?}: after the move back to {HOSTED_ZONE_TIER_STANDARD} the zone \
             must report it {expected}, got {held:?}"
        );
    }
}
