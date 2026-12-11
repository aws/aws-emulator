// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule about the `Features` container every SINGLE-ZONE
//! projection of a hosted zone carries: the container is the ZONE's, not the operation's,
//! so the create, the single read and the comment update all report the same container for
//! the same zone — and what it carries is the status of each feature that APPLIES to that
//! zone, which for accelerated recovery is every PUBLIC zone, off until an accepted update
//! moves it.
//!
//! Two halves follow from that:
//!
//! 1. Every public zone's projection reports `AcceleratedRecoveryStatus` — the OFF status
//!    while nothing has configured the feature, the moving status while an accepted
//!    `UpdateHostedZoneFeatures` is propagating and the settled one afterwards — so a
//!    client can read the feature's state off any of the three readers instead of having
//!    to tell "off" from "not reported".
//! 2. The optional container is serialised exactly where there IS such a status: a private
//!    hosted zone is "visible only in the VPCs that you specify", the feature cannot be
//!    configured on one and no other feature of the container applies to it either, so its
//!    projections carry no container at all rather than an empty one.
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
    ACCELERATED_RECOVERY_ENABLING,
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
    /// `state`: the status of the setting the zone is in for a zone the feature applies to,
    /// and NOTHING for a private zone, whose updates are all refused.
    fn expected_status(&self, state: &FeatureState) -> Option<&'static str> {
        if self.private {
            return None;
        }
        Some(state.reported)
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
    /// The status every single-zone projection of a zone the feature applies to must then
    /// report. The values are `AcceleratedRecoveryStatus`'s own
    /// (`smithy_query(query="shape", shape="AcceleratedRecoveryStatus")`).
    reported: &'static str,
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
            reported: ACCELERATED_RECOVERY_DISABLED,
        },
        FeatureState {
            case: "an accepted enable that just started",
            updates: &[true],
            settles_at: None,
            reported: ACCELERATED_RECOVERY_ENABLING,
        },
        FeatureState {
            case: "an accepted enable that settled",
            updates: &[true],
            settles_at: Some(ACCELERATED_RECOVERY_ENABLED),
            reported: ACCELERATED_RECOVERY_ENABLED,
        },
        FeatureState {
            case: "an accepted disable that just started",
            updates: &[true, false],
            settles_at: None,
            reported: ACCELERATED_RECOVERY_DISABLING,
        },
        FeatureState {
            case: "an accepted enable and then an accepted disable, both settled",
            updates: &[true, false],
            settles_at: Some(ACCELERATED_RECOVERY_DISABLED),
            reported: ACCELERATED_RECOVERY_DISABLED,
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
async fn the_container_is_serialised_exactly_where_the_zone_has_a_feature_status() {
    // The rule's other half: `HostedZone$Features` is OPTIONAL, and an optional member
    // reports state that exists — so every projection of a zone a feature applies to
    // carries the container, and a zone none applies to (a private hosted zone) carries no
    // container at all rather than an empty one. The rows span the zones; the readers span
    // every single-zone projection of a `HostedZone`.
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
            let carries = features_container(reply).is_some();
            assert_eq!(
                carries,
                !row.private,
                "case {:?} read by {reader}: the Features container is serialised exactly \
                 where a feature of it applies to the zone, got carries={carries} with body {}",
                row.case, reply.body
            );
            // Looked for in the RAW body too, because an empty container carries no text
            // and `<Features/>` is the same empty container as `<Features></Features>`.
            assert_eq!(
                reply.body.contains("<Features"),
                !row.private,
                "case {:?} read by {reader}: a zone no feature of the container applies to \
                 opens no container at all, got body {}",
                row.case, reply.body
            );
        }
    }
}
