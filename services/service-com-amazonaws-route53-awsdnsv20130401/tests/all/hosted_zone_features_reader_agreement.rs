// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule about the `Features` container every SINGLE-ZONE
//! projection of a hosted zone carries: the container is the ZONE's, not the operation's,
//! so the create, the single read and the comment update all report the same container for
//! the same zone — and what it carries is the status of each feature the zone HOLDS one of,
//! which for accelerated recovery is the status an accepted `UpdateHostedZoneFeatures` left,
//! and no status at all until one has asked for a setting.
//!
//! Two halves follow from that:
//!
//! 1. The three readers agree about `AcceleratedRecoveryStatus` — no status while
//!    nothing has configured the feature, the moving status while an accepted
//!    `UpdateHostedZoneFeatures` is propagating and the settled one afterwards — so a
//!    client reads the same feature state off any of them.
//! 2. The optional container is serialised for EVERY zone, because "the features
//!    configuration for the hosted zone" is something every zone has: every zone's
//!    carries the Change History status its tier decides and the guardrails that apply to it,
//!    a PRIVATE
//!    zone's carries the public-DNS fallback status — the feature "supported only for private
//!    hosted zones" — and none of them carries an accelerated-recovery status, nothing having
//!    configured that feature on any of them.
//!
//! One zone read by one operation is ONE row of that class, so the tables below span it:
//! zones differing in label count, in trailing dot, in whether they carry a comment, in
//! whether the config block names the public flag at all and in public/private, crossed
//! with every state the feature can be in, each asserted on EVERY single-zone projection
//! of a `HostedZone`.
//!
//! Every test drives the service through the real router, using the SAME harness the
//! sibling hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a
//! Route 53 client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    ACCELERATED_RECOVERY_DISABLED, ACCELERATED_RECOVERY_DISABLING, ACCELERATED_RECOVERY_ENABLED,
    ACCELERATED_RECOVERY_ENABLING, PUBLIC_DNS_FALLBACK_DISABLED,
};

// The poll-until-condition loop, the request bodies and the zone harness all come from the
// sibling hosted-zone suites, so no copy of any of them lives here.
use crate::hosted_zone_features::poll_until_status;
use crate::hosted_zone_features_envelope::{update_comment, update_features};
use crate::hosted_zone_records::{router, Reply};
use crate::resource_tags::element_text;
use crate::vpc_associations::{bare_zone_id, create_zone, get_zone, vpc_block, HOME_REGION};

/// The VPC the private row's zone is visible in. Which VPC it is is immaterial to the
/// rule, but it has to be one the account HOLDS, because Route 53 resolves the VPC a
/// private-zone create names against the account's own Amazon EC2 inventory.
const PRIVATE_ZONE_VPC: &str = "vpc-1a2b3c4d";

/// One zone of the table: how it is created, and whether it is private.
struct ZoneRow {
    case: &'static str,
    name: &'static str,
    /// The `HostedZoneConfig` block a PUBLIC row's create carries, if any.
    config: &'static str,
    /// Whether the zone is PRIVATE, which also names the VPC it is visible in.
    private: bool,
}

impl ZoneRow {
    /// The `HostedZoneConfig` (and, for a private zone, `VPC`) block this row's create
    /// carries.
    fn config_block(&self) -> String {
        if self.private {
            return format!(
                "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>{}",
                vpc_block(Some(PRIVATE_ZONE_VPC), Some(HOME_REGION))
            );
        }
        self.config.to_string()
    }

    /// The status every single-zone projection of this row's zone must report once it is in
    /// `state`: the status of the setting the zone HOLDS — the one an accepted update left,
    /// and NOTHING while nothing has configured one — and nothing at all for a private zone,
    /// whose updates are refused because the feature cannot be configured there.
    fn expected_status(&self, state: &FeatureState) -> Option<&'static str> {
        if self.private {
            return None;
        }
        state.reported
    }
}

/// The zones every table below spans: label count, trailing dot, comment, an explicit
/// public flag and public/private differ from row to row.
fn zone_rows() -> [ZoneRow; 5] {
    [
        ZoneRow {
            case: "a public zone created with no HostedZoneConfig",
            name: "agree-plain.example.com",
            config: "",
            private: false,
        },
        ZoneRow {
            case: "a public zone created with a comment",
            name: "agree-commented.example.net",
            config: "<HostedZoneConfig><Comment>a comment</Comment></HostedZoneConfig>",
            private: false,
        },
        ZoneRow {
            case: "a three-label public zone whose name carries the trailing dot",
            name: "zone.sub.agree.example.org.",
            config: "",
            private: false,
        },
        ZoneRow {
            case: "a public zone whose config names the public flag explicitly",
            name: "agree-explicit.example.com",
            config: "<HostedZoneConfig><PrivateZone>false</PrivateZone></HostedZoneConfig>",
            private: false,
        },
        ZoneRow {
            case: "a private zone, which the feature cannot be configured on",
            name: "agree-private.example.com",
            config: "",
            private: true,
        },
    ]
}

/// One state the accelerated-recovery feature can be in for a zone: the settings an
/// accepted update is asked for to reach it, whether the zone is waited out before it is
/// read, and the status a projection then reports.
struct FeatureState {
    case: &'static str,
    /// The settings to ask `UpdateHostedZoneFeatures` for, in order.
    updates: &'static [bool],
    /// The status to wait for before reading, for a state the zone only reaches once the
    /// propagation span is up.
    settles_at: Option<&'static str>,
    /// The status every single-zone projection of a zone that holds this state must
    /// report, and `None` for a state in which the zone holds no setting of the feature.
    /// The values are `AcceleratedRecoveryStatus`'s own
    /// (`smithy_query(query="shape", shape="AcceleratedRecoveryStatus")`).
    reported: Option<&'static str>,
}

/// Every state of the feature a zone can be driven to through the API: the state it is
/// CREATED in, both settings while they are still propagating, and both once they have
/// settled.
fn feature_states() -> [FeatureState; 5] {
    [
        FeatureState {
            case: "nothing ever configured the feature",
            updates: &[],
            settles_at: None,
            reported: None,
        },
        FeatureState {
            case: "an accepted enable that just started",
            updates: &[true],
            settles_at: None,
            reported: Some(ACCELERATED_RECOVERY_ENABLING),
        },
        FeatureState {
            case: "an accepted enable that settled",
            updates: &[true],
            settles_at: Some(ACCELERATED_RECOVERY_ENABLED),
            reported: Some(ACCELERATED_RECOVERY_ENABLED),
        },
        FeatureState {
            case: "an accepted disable that just started",
            updates: &[true, false],
            settles_at: None,
            reported: Some(ACCELERATED_RECOVERY_DISABLING),
        },
        FeatureState {
            case: "an accepted enable and then an accepted disable, both settled",
            updates: &[true, false],
            settles_at: Some(ACCELERATED_RECOVERY_DISABLED),
            reported: Some(ACCELERATED_RECOVERY_DISABLED),
        },
    ]
}

/// The `Features` container one reply's hosted zone carries, as the raw XML inside it, and
/// `None` for a projection that carries no container at all.
fn features_container(reply: &Reply) -> Option<String> {
    element_text(&reply.body, "Features")
}

/// The `AcceleratedRecoveryStatus` one reply's hosted zone reports, and `None` where the
/// projection reports none — whether because the container carries no such member or
/// because there is no container.
fn reported_status(reply: &Reply) -> Option<String> {
    features_container(reply)
        .as_deref()
        .and_then(|block| element_text(block, "AcceleratedRecoveryStatus"))
}

/// Drive one zone to `state` through the API alone, asserting each update on the way was
/// answered as it must be: served for a zone the feature applies to, refused as invalid
/// input for a private one.
async fn drive_to(
    router: &MultiServiceRouter,
    row: &ZoneRow,
    zone_id: &str,
    state: &FeatureState,
    case: &str,
) {
    for enable in state.updates {
        let reply = update_features(router, zone_id, *enable).await;
        let expected = if row.private { 400 } else { 200 };
        assert_eq!(
            reply.status, expected,
            "case {case:?}: expected {expected} from UpdateHostedZoneFeatures(enable={enable}), \
             got {} with body {}",
            reply.status, reply.body
        );
    }
    // A state the zone reaches only once the propagation span is up is waited for by
    // looking again until it holds, never by waiting out a span.
    if let (false, Some(want)) = (row.private, state.settles_at) {
        let (status, body) = poll_until_status(router, zone_id, want).await;
        assert_eq!(
            status.as_deref(),
            Some(want),
            "case {case:?}: the zone must reach {want}, got {status:?}; body {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// The three single-zone readers report ONE container, the zone's own
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_single_zone_reader_reports_the_same_container_for_one_zone() {
    // The rule: the container belongs to the zone, so for one zone in one state the single
    // read and the comment update report the SAME container, carrying the status of the
    // feature that applies to it — and for a zone nothing configured, so does the create
    // that minted it, because the create projects the zone it just made. The rows cross
    // every zone of the table with every state the feature can be in.
    for state in feature_states() {
        for (index, row) in zone_rows().iter().enumerate() {
            // One zone per cell, in its own store, so no cell reads what another left.
            let router = router();
            let case = format!("{} with {}", row.case, state.case);
            let created = create_zone(
                &router,
                row.name,
                &format!("agree-{index}"),
                &row.config_block(),
            )
            .await;
            assert_eq!(
                created.status, 201,
                "case {case:?}: expected 201 from CreateHostedZone, got {} with body {}",
                created.status, created.body
            );
            let zone_id = bare_zone_id(&created);
            // The create projects a zone nothing has configured yet, so its container is
            // the one every reader reports for that state.
            let fresh = row.expected_status(&feature_states()[0]);
            let created_status = reported_status(&created);
            assert_eq!(
                created_status.as_deref(),
                fresh,
                "case {case:?}: CreateHostedZone must report {fresh:?} for the newly created \
                 zone, got {created_status:?} with body {}",
                created.body
            );

            drive_to(&router, row, &zone_id, &state, &case).await;

            let expected = row.expected_status(&state);
            let read = get_zone(&router, &zone_id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected 200 from GetHostedZone, got {} with body {}",
                read.status, read.body
            );
            let updated = update_comment(&router, &zone_id, "a later comment").await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
                updated.status, updated.body
            );

            for (reader, reply) in [
                ("GetHostedZone", &read),
                ("UpdateHostedZoneComment", &updated),
            ] {
                let seen = reported_status(reply);
                assert_eq!(
                    seen.as_deref(),
                    expected,
                    "case {case:?} read by {reader}: expected the projection to report \
                     {expected:?} for the accelerated-recovery feature, got {seen:?} with body {}",
                    reply.body
                );
            }
            // The whole container, not only that one member: a comment update writes the
            // comment and leaves the features configuration exactly where the read saw it.
            let from_read = features_container(&read);
            let from_update = features_container(&updated);
            assert_eq!(
                from_read, from_update,
                "case {case:?}: the single read and the comment update must report one \
                 container for one zone, got {from_read:?} then {from_update:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The optional container is serialised exactly where a feature applies
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_container_is_serialised_for_every_projected_zone() {
    // The rule's other half: `HostedZone$Features` is OPTIONAL, and "the features
    // configuration for the hosted zone" is something every zone has — so every projection
    // of every zone carries the container, a private hosted zone included, filled with the
    // statuses the zone HOLDS: a private zone's
    // fallback posture, no accelerated-recovery status at all — nothing having
    // configured that feature on any of these zones — and for either kind the guardrail set
    // and the Change History status. The rows
    // span
    // the zones; the
    // readers span every single-zone projection of a `HostedZone`.
    let router = router();
    for (index, row) in zone_rows().iter().enumerate() {
        let created = create_zone(
            &router,
            row.name,
            &format!("container-{index}"),
            &row.config_block(),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);
        let read = get_zone(&router, &zone_id).await;
        let updated = update_comment(&router, &zone_id, "a later comment").await;

        for (reader, reply) in [
            ("CreateHostedZone", &created),
            ("GetHostedZone", &read),
            ("UpdateHostedZoneComment", &updated),
        ] {
            // Looked for in the RAW body, because an empty container carries no text and
            // `<Features/>` is the same empty container as `<Features></Features>`.
            assert!(
                reply.body.contains("<Features"),
                "case {:?} read by {reader}: every projected zone opens the container, got \
                 body {}",
                row.case,
                reply.body
            );
            // What is inside it is the zone's own: the accelerated-recovery member reports
            // the status of a setting the zone holds, and no zone here holds one, so no
            // projection carries that member at all.
            let inside = features_container(reply).unwrap_or_default();
            assert!(
                !inside.contains("<AcceleratedRecoveryStatus>"),
                "case {:?} read by {reader}: a zone no features request has configured reports \
                 no accelerated-recovery status, got {inside:?}",
                row.case
            );
            // The guardrails check what a change does to the records a zone publishes:
            // every projected public zone reports the whole set, and a private zone reports
            // the entries that apply to it, so the set is reported for either kind.
            assert!(
                inside.contains("<ChangeGuardrails>"),
                "case {:?} read by {reader}: the guardrail set is reported for every projected \
                 zone, got {inside:?}",
                row.case
            );
            // Public DNS fallback is "supported only for private hosted zones", so a private
            // zone reports the status it is in — off, nothing having turned it on for these
            // zones — and a public one reports no status of it at all.
            assert_eq!(
                inside.contains(&format!(
                    "<PublicDNSFallbackStatus>{PUBLIC_DNS_FALLBACK_DISABLED}"
                )),
                row.private,
                "case {:?} read by {reader}: a private zone reports the fallback feature off \
                 until a request turns it on, and a public zone reports no status of it, got \
                 {inside:?}",
                row.case
            );
        }
    }
}
