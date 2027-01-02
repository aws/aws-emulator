// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule about WHEN a hosted-zone projection carries the
//! `AcceleratedRecoveryStatus` member at all, as opposed to which value it carries.
//!
//! THE RULE: the member is "the current status of accelerated recovery for the hosted zone"
//! (`HostedZoneFeatures$AcceleratedRecoveryStatus`) — the status of a SETTING the zone holds,
//! which the model declares optional with no default and no initial value. A projection
//! therefore carries the member exactly while the zone HOLDS a setting of the feature, and a
//! zone whose accelerated recovery nothing has configured carries no such member at all. Only
//! `UpdateHostedZoneFeatures` can configure it (`CreateHostedZone` has no input for it:
//! `smithy_query(query="operation", operation="CreateHostedZone")`), so every zone starts
//! reporting no status and a PRIVATE zone never comes to report one — the update refuses to
//! configure the feature there at all, since it lets a caller "update DNS records in your
//! public hosted zone even when the us-east-1 region is unavailable"
//! (`UpdateHostedZoneFeatures`).
//!
//! The value it carries once there is one is the status that zone is IN: the moving status
//! (`ENABLING`/`DISABLING`) and then the status the update asked for (`ENABLED`/`DISABLED`)
//! (`smithy_query(query="shape", shape="com.amazonaws.route53#AcceleratedRecoveryStatus")`).
//! The WRITE path reads a zone holding no setting as one whose feature is off — which is NOT
//! the same as a zone a request settled OFF, and is why the redundant disable against such a
//! zone is refused rather than served while the read still reports nothing.
//!
//! One zone read by one operation is ONE row of that class, so the table below spans it:
//! zones differing in label count, in trailing dot, in whether they carry a comment, in
//! whether the config block names the public flag at all and in public/private, each
//! asserted on EVERY projection of a `HostedZone` — the create, the single read, the
//! comment update and both listings — before any features request and again after one.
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
use crate::hosted_zone_change_guardrails::guardrails_block;
use crate::hosted_zone_features::poll_until_status;
use crate::hosted_zone_features_envelope::{
    canonical_name, hosted_zone_blocks, update_comment, update_features,
};
use crate::hosted_zone_records::{call, router, Reply};
use crate::resource_tags::element_text;
use crate::vpc_associations::{bare_zone_id, create_zone, get_zone, vpc_block, HOME_REGION};

/// How the service words the refusal of a disable asked for on a zone whose accelerated
/// recovery is not on. Fixed text: no part of it is derived from the request or the store.
const ALREADY_DISABLED_REFUSAL: &str = "Accelerated recovery is already disabled for this hosted zone";

/// How the service words the refusal of an enable asked for on a zone whose accelerated
/// recovery is already on. Fixed text, like the sentence beside it.
const ALREADY_ENABLED_REFUSAL: &str = "Accelerated recovery is already enabled for this hosted zone";

/// How the service words the refusal of an enable asked for on a PRIVATE hosted zone, the
/// kind of zone accelerated recovery cannot be configured on. Fixed text.
const PRIVATE_ZONE_REFUSAL: &str = "Private hosted zones cannot enable accelerated recovery";

/// The VPC a private row's zone is visible in — one the account HOLDS, because Route 53
/// resolves the VPC a private-zone create names against the account's own inventory.
const PRIVATE_ZONE_VPC: &str = "vpc-1a2b3c4d";

/// One zone of the table: how it is created, and whether it is private.
struct ZoneRow {
    case: &'static str,
    name: &'static str,
    /// The `HostedZoneConfig` block a PUBLIC row's create carries, if any.
    config: &'static str,
    /// Whether the zone is PRIVATE, which also names the VPC it is visible in. The feature
    /// cannot be configured on such a zone, so it never comes to hold a setting of it.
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

}

/// The `AcceleratedRecoveryStatus` every projection of a zone must report while nothing has
/// configured the feature on it: none at all, whatever kind of zone it is, the zone holding no
/// setting to report the status of.
const UNCONFIGURED_STATUS: Option<&'static str> = None;

/// The zones the table spans: label count, trailing dot, comment, an explicit public flag
/// and public/private differ from row to row.
fn zone_rows() -> [ZoneRow; 5] {
    [
        ZoneRow {
            case: "a public zone created with no HostedZoneConfig",
            name: "presence-plain.example.com",
            config: "",
            private: false,
        },
        ZoneRow {
            case: "a public zone created with a comment",
            name: "presence-commented.example.net",
            config: "<HostedZoneConfig><Comment>a comment</Comment></HostedZoneConfig>",
            private: false,
        },
        ZoneRow {
            case: "a three-label public zone whose name carries the trailing dot",
            name: "zone.sub.presence.example.org.",
            config: "",
            private: false,
        },
        ZoneRow {
            case: "a public zone whose config names the public flag explicitly",
            name: "presence-explicit.example.com",
            config: "<HostedZoneConfig><PrivateZone>false</PrivateZone></HostedZoneConfig>",
            private: false,
        },
        ZoneRow {
            case: "a private zone, which the feature cannot be configured on",
            name: "presence-private.example.com",
            config: "",
            private: true,
        },
    ]
}

/// Whether one reply's `Features` container carries the member at all, for the ONE zone the
/// reply projects.
fn carries_member(reply: &Reply) -> bool {
    !reply.all("Features/AcceleratedRecoveryStatus").is_empty()
}

/// The `AcceleratedRecoveryStatus` a listing reports for the zone it projects under `name`,
/// read INSIDE that zone's own element so no zone can be credited with another's member.
fn listed_status(case: &str, listed: &Reply, name: &str) -> Option<String> {
    let zone = hosted_zone_blocks(&listed.body)
        .into_iter()
        .find(|zone| element_text(zone, "Name").as_deref() == Some(name))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the listing must project the zone {name:?}; body {}",
                listed.body
            )
        });
    element_text(zone, "AcceleratedRecoveryStatus")
}

/// Create one row's zone and hand back the create's reply with the zone's bare id.
async fn create_row(router: &MultiServiceRouter, row: &ZoneRow, reference: &str) -> (Reply, String) {
    let created = create_zone(router, row.name, reference, &row.config_block()).await;
    assert_eq!(
        created.status, 201,
        "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
        row.case, created.status, created.body
    );
    let id = bare_zone_id(&created);
    (created, id)
}

#[tokio::test]
async fn no_projection_of_a_zone_nothing_configured_carries_the_member() {
    // The rule: the member reports the status of a setting the zone holds, and a create
    // configures none, so no projection of a freshly created zone carries it at all — however
    // that zone was named and whether it is public or private. The
    // rows span the zone; the readers span every projection of a `HostedZone`.
    let router = router();
    let rows = zone_rows();

    for (index, row) in rows.iter().enumerate() {
        let (created, zone_id) = create_row(&router, row, &format!("presence-{index}")).await;
        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        let updated = update_comment(&router, &zone_id, "a later comment").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
            row.case, updated.status, updated.body
        );
        // A read is a report: looking again reports the same thing, so no reader above
        // recorded a setting on the way past.
        let again = get_zone(&router, &zone_id).await;

        for (reader, reply) in [
            ("CreateHostedZone", &created),
            ("GetHostedZone", &read),
            ("UpdateHostedZoneComment", &updated),
            ("GetHostedZone, read again", &again),
        ] {
            let seen = reply.first("Features/AcceleratedRecoveryStatus");
            let expected = UNCONFIGURED_STATUS;
            assert_eq!(
                seen, expected,
                "case {:?} read by {reader}: a zone that holds no setting of the feature \
                 reports no status of it, expected {expected:?}, got {seen:?}; \
                 body {}",
                row.case, reply.body
            );
            assert!(
                !carries_member(reply),
                "case {:?} read by {reader}: no projection of a zone nothing configured the \
                 feature on carries the member; body {}",
                row.case,
                reply.body
            );
            // The container itself is still opened for every zone: every zone has the
            // statuses every zone has. Looked for in the RAW body, an empty container
            // carrying no text.
            assert!(
                reply.body.contains("<Features"),
                "case {:?} read by {reader}: every projected zone carries its Features \
                 container, got body {}",
                row.case,
                reply.body
            );
        }
    }

    // Both listings fill each row from the zone it names, so each reports no status for every
    // zone of the account, none of them holding a setting.
    for (reader, uri) in [
        ("ListHostedZones", "/2013-04-01/hostedzone"),
        ("ListHostedZonesByName", "/2013-04-01/hostedzonesbyname"),
    ] {
        let listed = call(&router, "GET", uri, "").await;
        assert_eq!(
            listed.status, 200,
            "case {reader:?}: expected 200, got {} with body {}",
            listed.status, listed.body
        );
        for row in &rows {
            let seen = listed_status(reader, &listed, &canonical_name(row.name));
            let expected = UNCONFIGURED_STATUS;
            assert_eq!(
                seen.as_deref(),
                expected,
                "case {:?} read by {reader}: the row reports the status its own zone is in, \
                 expected {expected:?}, got {seen:?}; body {}",
                row.case,
                listed.body
            );
        }
    }
}

#[tokio::test]
async fn the_member_follows_the_setting_an_accepted_update_leaves() {
    // The other half of the rule, on each zone the feature can be configured on: there is no
    // member before any features request, and from each accepted request on it carries the
    // setting that request asked for — so its presence and its value are the zone's own state.
    // The rows span the public zones of the table.
    let router = router();
    for (index, row) in zone_rows().iter().filter(|row| !row.private).enumerate() {
        let (_, zone_id) = create_row(&router, row, &format!("appears-{index}")).await;
        let before = get_zone(&router, &zone_id).await;
        assert_eq!(
            before.first("Features/AcceleratedRecoveryStatus"),
            UNCONFIGURED_STATUS,
            "case {:?}: nothing configured the feature on the zone, so its read reports no \
             status of it, got {:?}; body {}",
            row.case,
            before.first("Features/AcceleratedRecoveryStatus"),
            before.body
        );

        // Each accepted setting in turn: the value the member carries is the setting that
        // was asked for, through the moving status on the way to it.
        for (asked_for, moving_to, settles_at) in [
            (
                true,
                ACCELERATED_RECOVERY_ENABLING,
                ACCELERATED_RECOVERY_ENABLED,
            ),
            (
                false,
                ACCELERATED_RECOVERY_DISABLING,
                ACCELERATED_RECOVERY_DISABLED,
            ),
        ] {
            let accepted = update_features(&router, &zone_id, asked_for).await;
            assert_eq!(
                accepted.status, 200,
                "case {:?}: expected 200 from UpdateHostedZoneFeatures(enable={asked_for}), got \
                 {} with body {}",
                row.case, accepted.status, accepted.body
            );
            // The propagation span is never zero, so the zone is reported MOVING to the
            // setting straight after the call — which is the status that tells a disable in
            // progress from a zone that never had the feature configured.
            let moving = get_zone(&router, &zone_id).await;
            assert_eq!(
                moving.first("Features/AcceleratedRecoveryStatus"),
                Some(moving_to),
                "case {:?}: a zone still moving to the setting it was asked for reports \
                 {moving_to}, got {:?}; body {}",
                row.case,
                moving.first("Features/AcceleratedRecoveryStatus"),
                moving.body
            );
            let (status, body) = poll_until_status(&router, &zone_id, settles_at).await;
            assert_eq!(
                status.as_deref(),
                Some(settles_at),
                "case {:?}: the zone must reach {settles_at}, got {status:?}; body {body}",
                row.case
            );
        }

        // Every projection of the configured zone now carries it, the listings included.
        let read = get_zone(&router, &zone_id).await;
        let updated = update_comment(&router, &zone_id, "a later comment").await;
        for (reader, reply) in [("GetHostedZone", &read), ("UpdateHostedZoneComment", &updated)] {
            assert!(
                carries_member(reply),
                "case {:?} read by {reader}: a zone holding a setting reports its status; \
                 body {}",
                row.case,
                reply.body
            );
        }
        let listed = call(&router, "GET", "/2013-04-01/hostedzone", "").await;
        let seen = listed_status(row.case, &listed, &canonical_name(row.name));
        assert_eq!(
            seen.as_deref(),
            Some(ACCELERATED_RECOVERY_DISABLED),
            "case {:?}: the listing must report the setting the accepted disable left, got \
             {seen:?}; body {}",
            row.case,
            listed.body
        );
    }
}

/// What one create can carry beside the zone's name, and whether the zone it makes is one
/// the feature could be configured on — the axis this suite's last test spans: NOTHING a
/// create carries configures accelerated recovery, because `CreateHostedZone` has no input
/// for it (`smithy_query(query="operation", operation="CreateHostedZone")`).
struct CreateInput {
    case: &'static str,
    name: &'static str,
    /// The elements the create's body carries after `CallerReference`.
    extra: String,
}

/// The creates the last test spans: no configuration at all, a comment, the explicit public
/// flag, the richer tier (which carries more features than the default one) and a change
/// guardrail asked ON — every input of this API version's create that touches the features
/// of a zone.
fn create_inputs() -> Vec<CreateInput> {
    vec![
        CreateInput {
            case: "a create carrying no HostedZoneConfig",
            name: "input-plain.example.com",
            extra: String::new(),
        },
        CreateInput {
            case: "a create carrying a comment",
            name: "input-commented.example.net",
            extra: "<HostedZoneConfig><Comment>a comment</Comment></HostedZoneConfig>".to_string(),
        },
        CreateInput {
            case: "a create naming the public flag explicitly",
            name: "input-explicit.example.org",
            extra: "<HostedZoneConfig><PrivateZone>false</PrivateZone></HostedZoneConfig>"
                .to_string(),
        },
        CreateInput {
            case: "a create putting the zone in the richer tier",
            name: "input-advanced.example.com",
            extra: "<HostedZoneConfig><HostedZoneTier>ADVANCED</HostedZoneTier></HostedZoneConfig>"
                .to_string(),
        },
        CreateInput {
            case: "a create asking a change guardrail on",
            name: "input-guardrail.example.net",
            extra: guardrails_block(&[("NS_OCCLUSION_CHECK", "ENABLED")]),
        },
    ]
}

#[tokio::test]
async fn nothing_a_create_carries_configures_the_feature() {
    // The rule along the axis a client meets first: the member reports a setting an accepted
    // `UpdateHostedZoneFeatures` left, and a create configures no feature of it at all, so a
    // zone read straight after its create reports NO status whatever that create asked
    // for — while the write path still reads the feature as off, which is why the redundant
    // disable is refused. The rows span what a create can
    // carry; each is read back through the create's own projection and the zone's own read.
    let router = router();
    for (index, input) in create_inputs().iter().enumerate() {
        let created = create_zone(
            &router,
            input.name,
            &format!("create-input-{index}"),
            &input.extra,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            input.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);
        let read = get_zone(&router, &zone_id).await;
        for (reader, reply) in [("CreateHostedZone", &created), ("GetHostedZone", &read)] {
            let seen = reply.first("Features/AcceleratedRecoveryStatus");
            assert_eq!(
                seen,
                UNCONFIGURED_STATUS,
                "case {:?} read by {reader}: a create configures no accelerated recovery, so \
                 the zone reports no status of the feature, got {seen:?}; body {}",
                input.case, reply.body
            );
        }

        // The zone's feature is OFF, so the disable that asks for that very setting is
        // refused, and the refusal leaves the read as it was.
        let refusal = update_features(&router, &zone_id, false).await;
        assert_eq!(
            (refusal.status, refusal.error_code()),
            (400, "InvalidInput"),
            "case {:?}: a disable on a zone whose feature is off must be refused 400 \
             InvalidInput, got {} {:?}; body {}",
            input.case,
            refusal.status,
            refusal.error_code(),
            refusal.body
        );
        assert_eq!(
            refusal.first("Error/Message"),
            Some(ALREADY_DISABLED_REFUSAL),
            "case {:?}: expected the message {ALREADY_DISABLED_REFUSAL:?}, got {:?}; body {}",
            input.case,
            refusal.first("Error/Message"),
            refusal.body
        );
        assert_eq!(
            get_zone(&router, &zone_id)
                .await
                .first("Features/AcceleratedRecoveryStatus"),
            UNCONFIGURED_STATUS,
            "case {:?}: a refused update configures nothing, so the read still reports no \
             status of the feature",
            input.case
        );

        // And the one request that DOES configure the feature moves the member to the status
        // the zone is moving to.
        let accepted = update_features(&router, &zone_id, true).await;
        assert_eq!(
            accepted.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneFeatures(enable=true), got {} with \
             body {}",
            input.case, accepted.status, accepted.body
        );
        let moving = get_zone(&router, &zone_id).await;
        assert_eq!(
            moving.first("Features/AcceleratedRecoveryStatus"),
            Some(ACCELERATED_RECOVERY_ENABLING),
            "case {:?}: the member carries the setting the accepted update asked for, \
             got {:?}; body {}",
            input.case,
            moving.first("Features/AcceleratedRecoveryStatus"),
            moving.body
        );
        let (settled, body) =
            poll_until_status(&router, &zone_id, ACCELERATED_RECOVERY_ENABLED).await;
        assert_eq!(
            settled.as_deref(),
            Some(ACCELERATED_RECOVERY_ENABLED),
            "case {:?}: the zone must reach {ACCELERATED_RECOVERY_ENABLED}, got {settled:?}; \
             body {body}",
            input.case
        );
    }
}

#[tokio::test]
async fn a_zone_that_holds_no_setting_is_read_as_off_by_the_write_path() {
    // What a zone reporting NO status means to the WRITE path: a zone nothing
    // configured has the feature off, so the redundant disable against it asks for no change
    // and is refused as invalid input — and the refusal records nothing, so the read still
    // reports no status of the feature afterwards.
    // The rows span the public zones of the table, which are the zones the feature applies
    // to.
    let router = router();
    for (index, row) in zone_rows().iter().filter(|row| !row.private).enumerate() {
        let (_, zone_id) = create_row(&router, row, &format!("write-path-{index}")).await;

        let refusal = update_features(&router, &zone_id, false).await;
        assert_eq!(
            refusal.status, 400,
            "case {:?}: expected HTTP 400, got {} with body {}",
            row.case, refusal.status, refusal.body
        );
        assert_eq!(
            refusal.error_code(),
            "InvalidInput",
            "case {:?}: expected error code InvalidInput, got {:?} with body {}",
            row.case,
            refusal.error_code(),
            refusal.body
        );
        assert_eq!(
            refusal.first("Error/Message"),
            Some(ALREADY_DISABLED_REFUSAL),
            "case {:?}: expected the message {ALREADY_DISABLED_REFUSAL:?}, got {:?} with body {}",
            row.case,
            refusal.first("Error/Message"),
            refusal.body
        );

        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.first("Features/AcceleratedRecoveryStatus"),
            UNCONFIGURED_STATUS,
            "case {:?}: a refused update records no setting, so the read still reports no \
             status of the feature, got {:?}; body {}",
            row.case,
            read.first("Features/AcceleratedRecoveryStatus"),
            read.body
        );
    }
}

#[tokio::test]
async fn the_status_a_read_reports_is_the_one_the_write_path_acts_on() {
    // The rule joined to the write path, over the WHOLE cycle of the feature: the status a
    // read reports is the status the zone IS IN, so asking `UpdateHostedZoneFeatures` for
    // that very setting asks for no change and is refused as "already" it, while the other
    // setting is served and the zone settles on it. The rows walk the cycle — the zone that
    // holds no setting at all, which reports none and is held to the feature being off, and
    // the on status a settled enable leaves — on every zone shape of the table, with the
    // private zone, which the feature cannot be configured on at all, as the contrast.
    let router = router();
    for (index, row) in zone_rows().iter().filter(|row| !row.private).enumerate() {
        let (_, zone_id) = create_row(&router, row, &format!("agrees-{index}")).await;

        for (stop, reported, redundant, refusal_text, settles_at) in [
            (
                "the zone as created, holding no setting",
                UNCONFIGURED_STATUS,
                false,
                ALREADY_DISABLED_REFUSAL,
                ACCELERATED_RECOVERY_ENABLED,
            ),
            (
                "the on status a settled enable leaves",
                Some(ACCELERATED_RECOVERY_ENABLED),
                true,
                ALREADY_ENABLED_REFUSAL,
                ACCELERATED_RECOVERY_DISABLED,
            ),
        ] {
            let case = format!("{} at {stop}", row.case);
            let read = get_zone(&router, &zone_id).await;
            assert_eq!(
                read.first("Features/AcceleratedRecoveryStatus"),
                reported,
                "case {case:?}: expected the read to report {reported:?}, got {:?}; body {}",
                read.first("Features/AcceleratedRecoveryStatus"),
                read.body
            );

            // The setting the read reports — the feature being off for a zone nothing
            // configured — is the one the write path holds the zone to.
            let refusal = update_features(&router, &zone_id, redundant).await;
            assert_eq!(
                (refusal.status, refusal.error_code()),
                (400, "InvalidInput"),
                "case {case:?}: asking for the setting the zone is already in must be refused \
                 400 InvalidInput, got {} {:?}; body {}",
                refusal.status,
                refusal.error_code(),
                refusal.body
            );
            assert_eq!(
                refusal.first("Error/Message"),
                Some(refusal_text),
                "case {case:?}: expected the message {refusal_text:?}, got {:?}; body {}",
                refusal.first("Error/Message"),
                refusal.body
            );

            // ... and the OTHER setting is the one it serves, moving the zone to it.
            let accepted = update_features(&router, &zone_id, !redundant).await;
            assert_eq!(
                accepted.status, 200,
                "case {case:?}: the setting the zone is not in must be served, got {} with \
                 body {}",
                accepted.status, accepted.body
            );
            let (status, body) = poll_until_status(&router, &zone_id, settles_at).await;
            assert_eq!(
                status.as_deref(),
                Some(settles_at),
                "case {case:?}: the zone must reach {settles_at}, got {status:?}; body {body}"
            );
        }
    }

    // The contrast: a private zone reports no status of the feature, and its enable is
    // refused because the feature cannot be configured there rather than as a redundant one.
    let private_row = zone_rows()
        .into_iter()
        .find(|row| row.private)
        .expect("the table spans a private zone");
    let (_, private_id) = create_row(&router, &private_row, "agrees-private").await;
    let read = get_zone(&router, &private_id).await;
    assert!(
        !carries_member(&read),
        "case {:?}: a private zone reports no accelerated-recovery status; body {}",
        private_row.case,
        read.body
    );
    let refusal = update_features(&router, &private_id, true).await;
    assert_eq!(
        (refusal.status, refusal.error_code()),
        (400, "InvalidInput"),
        "case {:?}: an enable on a private zone must be refused 400 InvalidInput, got {} {:?}; \
         body {}",
        private_row.case,
        refusal.status,
        refusal.error_code(),
        refusal.body
    );
    assert_eq!(
        refusal.first("Error/Message"),
        Some(PRIVATE_ZONE_REFUSAL),
        "case {:?}: expected the message {PRIVATE_ZONE_REFUSAL:?}, got {:?}; body {}",
        private_row.case,
        refusal.first("Error/Message"),
        refusal.body
    );
}

// ---------------------------------------------------------------------------
// A zone nothing configured is told apart from one a request settled OFF
// ---------------------------------------------------------------------------

/// One history of what has been asked of a zone's accelerated-recovery feature, and what
/// every projection of that zone must report for the member afterwards.
struct ConfigurationHistory {
    case: &'static str,
    /// The settings asked of `UpdateHostedZoneFeatures`, in order, each with the HTTP status
    /// that request must be answered with: a setting the zone is not in is served 200, and one
    /// it is already in asks for no change and is refused 400.
    asked: &'static [(bool, u16)],
    /// The `AcceleratedRecoveryStatus` every projection of the zone must report once that
    /// history has been driven and has settled: `None` while the zone holds no setting of the
    /// feature at all.
    reported: Option<&'static str>,
}

/// The histories the table spans: nothing asked at all, a refused request, and each accepted
/// setting waited out — including the accepted DISABLE, whose settled off status is what a
/// never-configured zone must be distinguishable from.
fn configuration_histories() -> [ConfigurationHistory; 4] {
    [
        ConfigurationHistory {
            case: "nothing was ever asked of the feature",
            asked: &[],
            reported: None,
        },
        ConfigurationHistory {
            case: "a redundant disable, refused",
            asked: &[(false, 400)],
            reported: None,
        },
        ConfigurationHistory {
            case: "an accepted enable, settled",
            asked: &[(true, 200)],
            reported: Some(ACCELERATED_RECOVERY_ENABLED),
        },
        ConfigurationHistory {
            case: "an accepted enable and then an accepted disable, both settled",
            asked: &[(true, 200), (false, 200)],
            reported: Some(ACCELERATED_RECOVERY_DISABLED),
        },
    ]
}

#[tokio::test]
async fn a_zone_nothing_configured_is_told_apart_from_one_a_request_settled_off() {
    // The distinction the member exists to carry: "no accelerated-recovery status" and "the
    // feature is settled off" are different answers, the first reported by a zone that holds
    // no setting of the feature (nothing asked of it, or only refused requests) and the second
    // by a zone an accepted disable settled. The rows span the configuration histories a zone
    // can have; each is asserted on every projection of a `HostedZone` — the single read, the
    // comment update and both listings.
    let rows = zone_rows();
    let public: Vec<&ZoneRow> = rows.iter().filter(|row| !row.private).collect();
    for (index, history) in configuration_histories().iter().enumerate() {
        // One zone per row, in its own store, so no row can read what another left.
        let router = router();
        // Each history is driven on a zone of a different shape, so the rule is asserted over
        // the zone axis as well as over the history axis.
        let row = public[index % public.len()];
        let (_, zone_id) = create_row(&router, row, &format!("told-apart-{index}")).await;

        for (enable, want_status) in history.asked {
            let reply = update_features(&router, &zone_id, *enable).await;
            assert_eq!(
                reply.status, *want_status,
                "case {:?}: expected HTTP {want_status} from \
                 UpdateHostedZoneFeatures(enable={enable}), got {} with body {}",
                history.case, reply.status, reply.body
            );
        }
        // A state the zone reaches only once the propagation span is up is waited for by
        // looking again until it holds, never by waiting out a span.
        if let Some(want) = history.reported {
            let (status, body) = poll_until_status(&router, &zone_id, want).await;
            assert_eq!(
                status.as_deref(),
                Some(want),
                "case {:?}: the zone must reach {want}, got {status:?}; body {body}",
                history.case
            );
        }

        let read = get_zone(&router, &zone_id).await;
        let updated = update_comment(&router, &zone_id, "a later comment").await;
        for (reader, reply) in [
            ("GetHostedZone", &read),
            ("UpdateHostedZoneComment", &updated),
        ] {
            let seen = reply.first("Features/AcceleratedRecoveryStatus");
            assert_eq!(
                seen, history.reported,
                "case {:?} read by {reader}: expected {:?}, got {seen:?}; body {}",
                history.case, history.reported, reply.body
            );
            assert_eq!(
                carries_member(reply),
                history.reported.is_some(),
                "case {:?} read by {reader}: the member is there exactly while the zone holds \
                 a setting of the feature; body {}",
                history.case,
                reply.body
            );
        }
        for (reader, uri) in [
            ("ListHostedZones", "/2013-04-01/hostedzone"),
            ("ListHostedZonesByName", "/2013-04-01/hostedzonesbyname"),
        ] {
            let listed = call(&router, "GET", uri, "").await;
            let seen = listed_status(history.case, &listed, &canonical_name(row.name));
            assert_eq!(
                seen.as_deref(),
                history.reported,
                "case {:?} read by {reader}: a listing row reports what its own zone holds, \
                 expected {:?}, got {seen:?}; body {}",
                history.case,
                history.reported,
                listed.body
            );
        }
    }
}
