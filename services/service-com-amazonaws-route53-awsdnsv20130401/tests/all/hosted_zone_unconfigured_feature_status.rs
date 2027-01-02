// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule about the FEATURE STATUS a hosted-zone projection
//! reports for a zone nothing has configured: `AcceleratedRecoveryStatus` is "the current
//! status of accelerated recovery for the hosted zone"
//! (`HostedZoneFeatures$AcceleratedRecoveryStatus`) — the status of a SETTING the zone holds,
//! optional and given no default and no initial value by the model — so a zone no
//! `UpdateHostedZoneFeatures` has asked a setting of reports NO such member at all, whether
//! it is public or private.
//!
//! The WRITE path still reads a zone holding no setting as one whose feature is off: a
//! disable asked for on such a zone asks for no change and is refused as invalid input
//! rather than served as a no-op, and reporting no status is what tells that zone apart from
//! one a request settled OFF.
//!
//! One zone and one reader are ONE row of that class, so the tables below span it: zones
//! differing in label count, in trailing dot, in whether they carry a comment, in whether
//! the config block names the public flag at all and in public/private, each asserted on
//! EVERY projection of a `HostedZone` — the create, the single read, the comment update and
//! both listings — because the rule is about the projection of the zone's state, not about
//! one operation. The contrast is the zone an accepted update DID configure, which reports
//! the status every unconfigured zone reports none of.
//!
//! Every test drives the service through the real router, using the SAME harness the
//! sibling hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a
//! Route 53 client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    ACCELERATED_RECOVERY_DISABLED, ACCELERATED_RECOVERY_DISABLING, ACCELERATED_RECOVERY_ENABLED,
    ACCELERATED_RECOVERY_ENABLING,
};

// The settling zone is looked at through the sibling features suite's poll-until-condition
// helper, and the comment update and the features update are driven through the sibling
// envelope suite's request bodies, so no copy of any of them lives here.
use crate::hosted_zone_features::poll_until_status;
use crate::hosted_zone_features_envelope::{
    canonical_name, hosted_zone_blocks, update_comment, update_features,
};
use crate::hosted_zone_records::{call, router, Reply};
use crate::resource_tags::element_text;
use crate::vpc_associations::{bare_zone_id, create_zone, get_zone, vpc_block, HOME_REGION};

/// How the service words the refusal of a disable asked for on a zone whose accelerated
/// recovery is not on — the sentence a client reads when the zone holds no setting of the
/// feature at all. Fixed text: no part of it is derived from the request or from the store.
const ALREADY_DISABLED_REFUSAL: &str = "Accelerated recovery is already disabled for this hosted zone";

/// The VPC the private row's zone is visible in. Which VPC it is is immaterial to the
/// rule: a private zone names one, and the feature does not apply to it either way — but
/// it has to be one the account HOLDS, because Route 53 resolves the VPC a private-zone
/// create names against the account's own Amazon EC2 inventory.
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

    /// The `AcceleratedRecoveryStatus` any projection of this row's zone must report while
    /// nothing has configured the feature on it: none at all — the member reports the status
    /// of a setting the zone holds, and such a zone holds none, whether it is public (where a
    /// request could still configure the feature) or private (where it cannot).
    ///
    /// Kept a row accessor so a table row names what a projection of THAT row must carry
    /// in one place.
    fn expected_status(&self) -> Option<&'static str> {
        None
    }
}

/// The zones every table below spans: label count, trailing dot, comment, an explicit
/// public flag and public/private differ from row to row. None of them is ever configured
/// for the feature, which is the state the rule is about.
fn zone_rows() -> [ZoneRow; 5] {
    [
        ZoneRow {
            case: "a public zone created with no HostedZoneConfig",
            name: "unconfigured-plain.example.com",
            config: "",
            private: false,
        },
        ZoneRow {
            case: "a public zone created with a comment",
            name: "unconfigured-commented.example.net",
            config: "<HostedZoneConfig><Comment>a comment</Comment></HostedZoneConfig>",
            private: false,
        },
        ZoneRow {
            case: "a three-label public zone whose name carries the trailing dot",
            name: "zone.sub.unconfigured.example.org.",
            config: "",
            private: false,
        },
        ZoneRow {
            case: "a public zone whose config names the public flag explicitly",
            name: "unconfigured-explicit.example.com",
            config: "<HostedZoneConfig><PrivateZone>false</PrivateZone></HostedZoneConfig>",
            private: false,
        },
        ZoneRow {
            case: "a private zone, which the feature does not apply to",
            name: "unconfigured-private.example.com",
            config: "",
            private: true,
        },
    ]
}

/// Create one row's zone and return the create's reply together with the zone's bare id.
async fn create_row(
    router: &MultiServiceRouter,
    row: &ZoneRow,
    reference: &str,
) -> (Reply, String) {
    let created = create_zone(router, row.name, reference, &row.config_block()).await;
    assert_eq!(
        created.status, 201,
        "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
        row.case, created.status, created.body
    );
    let id = bare_zone_id(&created);
    (created, id)
}

/// The `AcceleratedRecoveryStatus` values a reply reports, in document order — one per
/// `Features` container that carries the member, and none at all for a reply whose
/// containers report no status for the feature.
fn reported_statuses(reply: &Reply) -> Vec<&str> {
    reply.all("Features/AcceleratedRecoveryStatus")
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

/// Assert the ONE zone `reply` projects reports `expected` for the feature — and no status
/// at all when the feature does not apply to that zone.
fn assert_status(case: &str, reader: &str, reply: &Reply, expected: Option<&str>) {
    let seen = reported_statuses(reply);
    let want: Vec<&str> = expected.into_iter().collect();
    assert_eq!(
        seen, want,
        "case {case:?} read by {reader}: expected the Features container to report \
         {expected:?} for the accelerated-recovery feature, got {seen:?} with body {}",
        reply.body
    );
}

/// Assert the reply carries the `Features` container for the zone it projects: every zone
/// has at least the statuses every zone has — its public-DNS fallback posture, the Change
/// History status its tier decides and the guardrails that apply to it — so the container
/// is opened whether or not the accelerated-recovery status is one of its children.
fn assert_container(case: &str, reader: &str, reply: &Reply) {
    // Looked for in the RAW body, because an empty container carries no text to flatten,
    // and `<Features/>` is the same empty container as `<Features></Features>`.
    assert!(
        reply.body.contains("<Features"),
        "case {case:?} read by {reader}: every projected zone carries its Features \
         container, got body {}",
        reply.body
    );
}

// ---------------------------------------------------------------------------
// While nothing configured the feature, no projection reports a status for it
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_projection_of_a_zone_nothing_configured_reports_no_status_for_the_feature() {
    // The rule: the member reports the status of a setting the zone HOLDS, so no projection
    // of a zone nothing has configured carries it — neither a public one, which a request
    // could still configure the feature on, nor a private one, which it cannot. The rows span
    // the zone; the readers span every single-zone projection of a `HostedZone`.
    let router = router();
    let rows = zone_rows();
    let mut ids = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        let (created, zone_id) = create_row(&router, row, &format!("unconfigured-{index}")).await;
        assert_status(row.case, "CreateHostedZone", &created, row.expected_status());
        assert_container(row.case, "CreateHostedZone", &created);

        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_status(row.case, "GetHostedZone", &read, row.expected_status());
        assert_container(row.case, "GetHostedZone", &read);

        let updated = update_comment(&router, &zone_id, "a later comment").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
            row.case, updated.status, updated.body
        );
        assert_status(
            row.case,
            "UpdateHostedZoneComment",
            &updated,
            row.expected_status(),
        );
        assert_container(row.case, "UpdateHostedZoneComment", &updated);

        // A read is a report: reading the zone again reports the same thing, so no reader
        // above configured anything on the way past.
        let again = get_zone(&router, &zone_id).await;
        assert_status(
            row.case,
            "GetHostedZone, read again",
            &again,
            row.expected_status(),
        );

        ids.push(zone_id);
    }
    assert_eq!(
        ids.len(),
        rows.len(),
        "every row of the table must have created its zone, got {ids:?}"
    );

    // The account-wide listing's summary ROW reports the status of the setting its own zone
    // holds, so a listing of zones none of which hold a setting reports no status at all.
    let expected_rows: Vec<&str> = rows
        .iter()
        .filter_map(|row| row.expected_status())
        .collect();
    let listed = call(&router, "GET", "/2013-04-01/hostedzone", "").await;
    assert_eq!(
        listed.status, 200,
        "ListHostedZones: expected 200, got {} with body {}",
        listed.status, listed.body
    );
    assert_eq!(
        reported_statuses(&listed),
        expected_rows,
        "ListHostedZones: no zone of the account holds a setting of the feature, so the \
         listing must report {expected_rows:?}, got {:?} with body {}",
        reported_statuses(&listed),
        listed.body
    );

    // The name-ordered listing projects each zone as the single-zone readers do, so it
    // reports the same statuses for the same zones.
    let by_name = call(&router, "GET", "/2013-04-01/hostedzonesbyname", "").await;
    assert_eq!(
        by_name.status, 200,
        "ListHostedZonesByName: expected 200, got {} with body {}",
        by_name.status, by_name.body
    );
    let reported = reported_statuses(&by_name);
    assert_eq!(
        reported, expected_rows,
        "ListHostedZonesByName: each row reports the status of its own zone, so the listing \
         must report {expected_rows:?}, got {reported:?} with body {}",
        by_name.body
    );
}

// ---------------------------------------------------------------------------
// The write path still reads such a zone as one the feature is off for
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_disable_on_a_zone_nothing_configured_is_refused_and_changes_no_read() {
    // The other half of the rule: a zone that holds no setting of the feature has it off
    // as far as the write path is concerned — so a disable against such a zone asks for no
    // change and is refused as invalid input, and the refusal leaves the read reporting no
    // status, exactly as before. The rows
    // span the zone, over the public rows of the table, which are the zones the feature
    // applies to.
    let router = router();
    for (index, row) in zone_rows().iter().filter(|row| !row.private).enumerate() {
        let (_, zone_id) = create_row(&router, row, &format!("already-disabled-{index}")).await;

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

        // Nothing was configured, so the read still reports no status of the feature, as it
        // did before.
        let read = get_zone(&router, &zone_id).await;
        assert_status(
            row.case,
            "GetHostedZone after the refusal",
            &read,
            row.expected_status(),
        );
        assert_container(row.case, "GetHostedZone after the refusal", &read);
    }
}

#[tokio::test]
async fn a_features_update_for_an_id_that_names_no_zone_is_a_not_found() {
    // The rule the same check exercises next: a zone-addressed update answers
    // NoSuchHostedZone for an id no zone carries, naming the id it was asked about, and
    // leaves every real zone's report alone. The rows span the id shapes a caller can
    // send, including the `/hostedzone/`-prefixed form a HostedZone hands back.
    let router = router();
    let row = &zone_rows()[0];
    let (_, real) = create_row(&router, row, "not-found-contrast").await;

    for (case, sent, looked_for) in [
        ("a minted shape", "Z00000000000000000000", "Z00000000000000000000"),
        ("another minted shape", "Z12345678901234567890", "Z12345678901234567890"),
        ("not an id at all", "BOGUS", "BOGUS"),
        ("one character", "Z", "Z"),
        (
            // The prefixed form, kept inside `ResourceId`'s modelled length of 32.
            "the prefixed form a HostedZone hands back",
            "%2Fhostedzone%2FZ000000000000000001",
            "Z000000000000000001",
        ),
    ] {
        for enable in [true, false] {
            let label = format!("{case}, enable={enable}");
            let refusal = update_features(&router, sent, enable).await;
            assert_eq!(
                refusal.status, 404,
                "case {label:?}: expected HTTP 404, got {} with body {}",
                refusal.status, refusal.body
            );
            assert_eq!(
                refusal.error_code(),
                "NoSuchHostedZone",
                "case {label:?}: expected error code NoSuchHostedZone, got {:?} with body {}",
                refusal.error_code(),
                refusal.body
            );
            // Fixed text plus the id the request asked about, which is what lets a caller
            // tell which id of a batch was the missing one.
            let expected = format!("No hosted zone found with ID: {looked_for}");
            assert_eq!(
                refusal.first("Error/Message"),
                Some(expected.as_str()),
                "case {label:?}: expected the message {expected:?}, got {:?} with body {}",
                refusal.first("Error/Message"),
                refusal.body
            );
        }
    }

    // The real zone is untouched by any of that.
    let read = get_zone(&router, &real).await;
    assert_status(
        row.case,
        "GetHostedZone after the not-founds",
        &read,
        row.expected_status(),
    );
}

// ---------------------------------------------------------------------------
// An update moves the zone it names and no other
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_reader_tells_a_configured_zone_from_a_never_configured_one() {
    // The rule's point: the status a reader reports is the one the zone is IN, so an
    // accepted update moves the zone it NAMED — through the moving status to the one it
    // asked for — while the zone beside it still reports the off status it was created
    // with, in the zone's own read and in the account-wide listing alike. The rows
    // are the settings an update can ask for, each read back off the zone that was asked
    // for it.
    let router = router();
    let configured = {
        let (_, id) = create_row(&router, &zone_rows()[0], "configured-zone").await;
        id
    };
    let untouched_row = &zone_rows()[3];
    let untouched = {
        let (_, id) = create_row(&router, untouched_row, "untouched-zone").await;
        id
    };

    for (case, enable, moving_to, settles_at) in [
        (
            "an accepted enable",
            true,
            ACCELERATED_RECOVERY_ENABLING,
            ACCELERATED_RECOVERY_ENABLED,
        ),
        (
            "an accepted disable",
            false,
            ACCELERATED_RECOVERY_DISABLING,
            ACCELERATED_RECOVERY_DISABLED,
        ),
    ] {
        let reply = update_features(&router, &configured, enable).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
            reply.status, reply.body
        );
        // The propagation span is never zero, so the zone is reported MOVING straight
        // after the call that started it.
        let moving = get_zone(&router, &configured).await;
        assert_eq!(
            reported_statuses(&moving),
            vec![moving_to],
            "case {case:?}: the zone must report {moving_to} straight after the update, got {:?} \
             with body {}",
            reported_statuses(&moving),
            moving.body
        );

        let (settled, body) = poll_until_status(&router, &configured, settles_at).await;
        assert_eq!(
            settled.as_deref(),
            Some(settles_at),
            "case {case:?}: the zone must reach {settles_at}, got {settled:?} with body {body}"
        );

        // The zone beside it is where it was: each zone's container is filled from that
        // zone's own state, and neither update above named this one, so it holds no setting
        // of the feature and reports no status of it.
        let other = get_zone(&router, &untouched).await;
        assert_status(
            case,
            "GetHostedZone on the untouched zone",
            &other,
            untouched_row.expected_status(),
        );

        // And the listing tells the two apart: every row is filled from its own zone, so
        // the zone the update NAMED reports what that update settled at while the zone
        // beside it reports no status at all.
        let listed = call(&router, "GET", "/2013-04-01/hostedzone", "").await;
        let configured_listed = listed_status(case, &listed, &canonical_name(zone_rows()[0].name));
        assert_eq!(
            configured_listed.as_deref(),
            Some(settles_at),
            "case {case:?}: the listing must report the configured zone's own status \
             {settles_at:?}, got {configured_listed:?} with body {}",
            listed.body
        );
        let untouched_listed = listed_status(case, &listed, &canonical_name(untouched_row.name));
        assert_eq!(
            untouched_listed.as_deref(),
            untouched_row.expected_status(),
            "case {case:?}: the listing must report the untouched zone's own status {:?}, got \
             {untouched_listed:?} with body {}",
            untouched_row.expected_status(),
            listed.body
        );
    }
}

// ---------------------------------------------------------------------------
// Only an ACCEPTED update moves the status
// ---------------------------------------------------------------------------

/// An `UpdateHostedZoneFeatures` request carrying `setting` verbatim as its body's only
/// child, so a row can send the element with either value or send none at all.
async fn features_request(
    router: &MultiServiceRouter,
    zone_id: &str,
    setting: &str,
) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/features"),
        &format!(
            "<UpdateHostedZoneFeaturesRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">{setting}\
             </UpdateHostedZoneFeaturesRequest>"
        ),
    )
    .await
}

/// The `EnableAcceleratedRecovery` element asking for `enable`.
fn accelerated_recovery_element(enable: bool) -> String {
    format!("<EnableAcceleratedRecovery>{enable}</EnableAcceleratedRecovery>")
}

#[tokio::test]
async fn only_an_accepted_update_moves_the_status() {
    // The rule stated as the status a refusal LEAVES: the member reports a setting the zone
    // holds, so a refused update — which configures nothing — leaves every zone it was
    // addressed at reporting what it was created with, while the first
    // accepted one moves the zone it named. The rows span every
    // refusal this operation answers (the setting the zone already has, a request naming no
    // setting at all, a zone the feature cannot be configured on, and an id that names no
    // zone), each followed by a read of every real zone.
    let router = router();
    let public_row = &zone_rows()[0];
    let (_, public_id) = create_row(&router, public_row, "presence-public").await;
    let private_row = zone_rows()
        .into_iter()
        .find(|row| row.private)
        .expect("the table spans a private zone");
    let (_, private_id) = create_row(&router, &private_row, "presence-private").await;

    for (case, target, setting, status, code) in [
        (
            "a disable on a zone that holds no setting",
            public_id.clone(),
            accelerated_recovery_element(false),
            400,
            "InvalidInput",
        ),
        (
            "a request that names no setting at all",
            public_id.clone(),
            String::new(),
            400,
            "InvalidInput",
        ),
        (
            "an enable on a zone the feature cannot be configured on",
            private_id.clone(),
            accelerated_recovery_element(true),
            400,
            "InvalidInput",
        ),
        (
            "an id that names no zone",
            "Z00000000000000000000".to_string(),
            accelerated_recovery_element(true),
            404,
            "NoSuchHostedZone",
        ),
    ] {
        let refusal = features_request(&router, &target, &setting).await;
        assert_eq!(
            refusal.status, status,
            "case {case:?}: expected HTTP {status}, got {} with body {}",
            refusal.status, refusal.body
        );
        assert_eq!(
            refusal.error_code(),
            code,
            "case {case:?}: expected error code {code}, got {:?} with body {}",
            refusal.error_code(),
            refusal.body
        );
        // Neither real zone was configured by the refusal, so each still reports what it
        // was created with: no status of the feature at all.
        for (reader, zone_id, expected) in [
            ("the public zone", &public_id, public_row.expected_status()),
            ("the private zone", &private_id, private_row.expected_status()),
        ] {
            let read = get_zone(&router, zone_id).await;
            assert_status(case, reader, &read, expected);
        }
    }

    // The contrast: the FIRST accepted update is what MOVES the status, and it moves the
    // zone that update named and no other.
    let accepted = features_request(&router, &public_id, &accelerated_recovery_element(true)).await;
    assert_eq!(
        accepted.status, 200,
        "an accepted enable: expected 200, got {} with body {}",
        accepted.status, accepted.body
    );
    let moving = get_zone(&router, &public_id).await;
    assert_eq!(
        reported_statuses(&moving),
        vec![ACCELERATED_RECOVERY_ENABLING],
        "the configured zone must report {ACCELERATED_RECOVERY_ENABLING} straight after the \
         accepted enable, got {:?} with body {}",
        reported_statuses(&moving),
        moving.body
    );
    let (settled, body) =
        poll_until_status(&router, &public_id, ACCELERATED_RECOVERY_ENABLED).await;
    assert_eq!(
        settled.as_deref(),
        Some(ACCELERATED_RECOVERY_ENABLED),
        "the configured zone must reach {ACCELERATED_RECOVERY_ENABLED}, got {settled:?} with \
         body {body}"
    );
    let untouched = get_zone(&router, &private_id).await;
    assert_status(
        "an accepted enable on another zone",
        "GetHostedZone on the zone it did not name",
        &untouched,
        private_row.expected_status(),
    );
}
