// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule about the `Features` block every projection of a hosted
//! zone carries: it reports, for EVERY feature a zone of that KIND has, the status the
//! ZONE's own state holds it in — and it leaves out only the members a zone of that kind has
//! no feature for.
//!
//! `HostedZone$Features` is "the features configuration for the hosted zone"
//! (`smithy_query(query="shape", shape="com.amazonaws.route53#HostedZoneFeatures")`), and the
//! kind of zone decides which of its members exist:
//!
//! * `AcceleratedRecoveryStatus` is "the current status of accelerated recovery for the
//!   hosted zone", the status of a setting only `UpdateHostedZoneFeatures` can establish \u2014 the
//!   feature lets a caller "update DNS records in your public hosted zone even when the
//!   us-east-1 region is unavailable" (same operation) \u2014 so a zone reports the member once a
//!   request has configured the feature on it and no such member before that, a PRIVATE zone
//!   never, the update refusing to configure it there;
//! * `PublicDNSFallbackStatus` is the mirror image, the feature being "supported only for
//!   private hosted zones" (`CreateHostedZone$EnablePublicDNSFallback`);
//! * `ChangeHistory` carries a `Status` that "Route 53 turns … on or off when the hosted zone
//!   moves to or from a tier that includes it" (`ChangeHistoryFeature$Status`), so EVERY zone
//!   reports the status its tier leaves the feature in;
//! * `ChangeGuardrails` is a list of `ChangeGuardrail`, each carrying a required `Name` and a
//!   required `Status` of `ENABLED`|`DISABLED`
//!   (`smithy_query(query="shape", shape="com.amazonaws.route53#ChangeGuardrail")`),
//!   `CreateHostedZone$ChangeGuardrails` is "the optional Change Guardrails to turn on for the
//!   hosted zone" and "Route 53 turns on the guardrails that the tier of the hosted zone
//!   includes, so you don't need to specify them" (same member) — so every zone reports one
//!   entry per published guardrail that applies to a zone of its kind, each at the status the
//!   zone HOLDS it in: the ones its tier included on, the ones a request turned on on, and the
//!   rest off. The published set and the set a new zone starts with are the sibling envelope
//!   suite's, so this suite holds its rows to the same expectation the others do.
//!
//! One zone read by one operation is ONE row of that class, so the table below spans what the
//! rule generalises over: both kinds of zone, both tiers, a create that names no guardrail,
//! one that names a guardrail ON and one that names one OFF, the private zone's own feature
//! asked for and not, and a zone an accepted `UpdateHostedZoneFeatures` configured the other
//! feature on — each asserted on all three single-zone projections of a `HostedZone`: the
//! create's own answer, the single read and the comment update, which must agree because they
//! project one zone.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a Route 53 client
//! sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::change_history::{
    CHANGE_HISTORY_DISABLED, CHANGE_HISTORY_ENABLED,
};
use service_com_amazonaws_route53_awsdnsv20130401::state::{
    ACCELERATED_RECOVERY_ENABLED, CHANGE_GUARDRAIL_DISABLED,
    CHANGE_GUARDRAIL_ENABLED, HOSTED_ZONE_TIER_ADVANCED, HOSTED_ZONE_TIER_STANDARD,
    PUBLIC_DNS_FALLBACK_DISABLED, PUBLIC_DNS_FALLBACK_ENABLED,
};
// The request bodies, the readers, the published guardrail set and the set a new zone starts
// with all come from the sibling hosted-zone suites, so no copy of any of them lives here.
use crate::hosted_zone_change_guardrails::guardrails_block;
use crate::hosted_zone_features::poll_until_status;
use crate::hosted_zone_features_envelope::{
    expected_guardrail_set, features_of, guardrails_on_a_new_zone, read_guardrail_set,
    update_comment, update_features,
};
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::resource_tags::element_text;
use crate::vpc_associations::{bare_zone_id, get_zone, vpc_block, HOME_REGION};

/// A VPC the account HOLDS in [`HOME_REGION`]: Route 53 resolves the VPC a private-zone
/// create names against the account's own inventory before associating it.
const HELD_VPC: &str = "vpc-1a2b3c4d";

/// A guardrail the entry tier leaves to the caller, so a create of either kind of zone may
/// name it: the occlusion check, which judges the zone's own name tree
/// (`ChangeGuardrail$Name`).
const ENTRY_TIER_GUARDRAIL: &str = "NS_OCCLUSION_CHECK";

/// A guardrail only the richer tier offers, so only a create that names that tier may turn it
/// on: the alias-target check, which "rejects deleting a record that an alias record in the
/// same hosted zone points to" (`ChangeGuardrail$Name`).
const RICHER_TIER_GUARDRAIL: &str = "ALIAS_TARGET_CHECK";

/// One zone of the table: how it is created, what a later request configures on it, and
/// therefore what every projection of it must report.
struct Row {
    case: &'static str,
    name: &'static str,
    /// Whether the zone is PRIVATE, which also names the VPC it is visible in.
    private: bool,
    /// The tier the create names, or `None` for a create that names none.
    tier: Option<&'static str>,
    /// Whether the create asks for the private zone's own feature, public DNS fallback.
    fallback: bool,
    /// The guardrail statuses the create's own `ChangeGuardrails` list asks for.
    requested: &'static [(&'static str, &'static str)],
    /// Whether an accepted `UpdateHostedZoneFeatures` turns accelerated recovery on after the
    /// create.
    configure_accelerated: bool,
}

impl Row {
    /// The elements this row's create carries beside `Name` and `CallerReference`.
    fn request(&self) -> String {
        let mut config = String::from("<HostedZoneConfig>");
        if self.private {
            config.push_str("<PrivateZone>true</PrivateZone>");
        }
        if let Some(tier) = self.tier {
            config.push_str(&format!("<HostedZoneTier>{tier}</HostedZoneTier>"));
        }
        config.push_str("</HostedZoneConfig>");
        let mut body = config;
        if self.private {
            body.push_str(&vpc_block(Some(HELD_VPC), Some(HOME_REGION)));
        }
        if self.fallback {
            body.push_str("<EnablePublicDNSFallback>true</EnablePublicDNSFallback>");
        }
        if !self.requested.is_empty() {
            body.push_str(&guardrails_block(self.requested));
        }
        body
    }

    /// The tier the zone is in: the one its create named, and the default one for a create
    /// that named none — "if you don't specify a tier when you create a hosted zone, Route 53
    /// uses `STANDARD`" (`HostedZoneConfig$HostedZoneTier`).
    fn tier_in(&self) -> &'static str {
        self.tier.unwrap_or(HOSTED_ZONE_TIER_STANDARD)
    }

    /// The `AcceleratedRecoveryStatus` a projection of this zone must report: the status of
    /// the setting the zone HOLDS, so a zone reports the member only once an accepted update
    /// has configured the feature on it and no member at all before that — a private zone
    /// never, the update refusing to configure the feature there.
    ///
    /// `configured` is whether the accepted update has run yet, so the create's own answer and
    /// a later read are held to the state of the zone at that moment.
    fn expected_accelerated(&self, configured: bool) -> Option<&'static str> {
        if self.private || !(configured && self.configure_accelerated) {
            return None;
        }
        Some(ACCELERATED_RECOVERY_ENABLED)
    }

    /// The `PublicDNSFallbackStatus` a projection of this zone must report: the feature is a
    /// PRIVATE zone's, so such a zone reports the setting its create left and a public zone
    /// reports no member at all.
    fn expected_fallback(&self) -> Option<&'static str> {
        if !self.private {
            return None;
        }
        Some(if self.fallback {
            PUBLIC_DNS_FALLBACK_ENABLED
        } else {
            PUBLIC_DNS_FALLBACK_DISABLED
        })
    }

    /// The `ChangeHistory` status a projection of this zone must report: the feature belongs
    /// to the richer tier ("`ADVANCED` is a tier that includes Change History",
    /// `HostedZoneTier`), so a zone in that tier reports it on and a zone outside it reports
    /// it off — whichever kind of zone it is.
    fn expected_change_history(&self) -> &'static str {
        if self.tier_in() == HOSTED_ZONE_TIER_ADVANCED {
            CHANGE_HISTORY_ENABLED
        } else {
            CHANGE_HISTORY_DISABLED
        }
    }

    /// The guardrail entries a projection of this zone must report: one per published
    /// guardrail that applies to a zone of its kind, in the published order, each at the
    /// status the zone's own create left it in — the guardrails every tier includes on, the
    /// ones the create's list turns on on, and the rest off.
    ///
    /// The published set, the set a new zone starts with and the entries the pair makes are
    /// the sibling envelope suite's ([`expected_guardrail_set`],
    /// [`guardrails_on_a_new_zone`]), so this suite holds its rows to the same expectation
    /// every other hosted-zone suite does.
    fn expected_guardrails(&self) -> Vec<(String, String)> {
        let mut on: Vec<&str> = guardrails_on_a_new_zone(self.private).to_vec();
        for (name, status) in self.requested {
            if *status == CHANGE_GUARDRAIL_ENABLED && !on.contains(name) {
                on.push(name);
            }
        }
        expected_guardrail_set(self.private, &on)
    }
}

/// The zones the table spans: both kinds, both tiers, a create that names no guardrail, one
/// that names one ON and one that names one OFF, the private feature asked for and not, and a
/// zone the other feature is configured on afterwards.
fn rows() -> [Row; 6] {
    [
        Row {
            case: "a public zone created with no feature configuration",
            name: "full-public-plain.example.com",
            private: false,
            tier: None,
            fallback: false,
            requested: &[],
            configure_accelerated: false,
        },
        Row {
            case: "a three-label public zone whose create turns the entry-tier guardrail on",
            name: "zone.sub.full-public.example.net",
            private: false,
            tier: Some(HOSTED_ZONE_TIER_STANDARD),
            fallback: false,
            requested: &[(ENTRY_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
            configure_accelerated: false,
        },
        Row {
            case: "a public zone in the richer tier whose create names one guardrail on and \
                   one off",
            name: "full-public-advanced.example.org.",
            private: false,
            tier: Some(HOSTED_ZONE_TIER_ADVANCED),
            fallback: false,
            requested: &[
                (RICHER_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED),
                (ENTRY_TIER_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED),
            ],
            configure_accelerated: false,
        },
        Row {
            case: "a public zone an accepted features update turns accelerated recovery on for",
            name: "full-public-configured.example.com",
            private: false,
            tier: None,
            fallback: false,
            requested: &[],
            configure_accelerated: true,
        },
        Row {
            case: "a private zone with one VPC and no feature configuration",
            name: "full-private-plain.example.com",
            private: true,
            tier: None,
            fallback: false,
            requested: &[],
            configure_accelerated: false,
        },
        Row {
            case: "a private zone in the richer tier with public DNS fallback and one \
                   guardrail on",
            name: "full-private-advanced.example.co.uk",
            private: true,
            tier: Some(HOSTED_ZONE_TIER_ADVANCED),
            fallback: true,
            requested: &[(ENTRY_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
            configure_accelerated: false,
        },
    ]
}

/// `CreateHostedZone` for one row.
async fn create_row(router: &MultiServiceRouter, row: &Row, reference: &str) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(row.name, reference, &row.request()),
    )
    .await
}

/// Assert the ONE `Features` container `reply` carries reports every status this row's zone
/// holds, and hand the container back so two readers can be compared.
///
/// `configured` is whether the accepted features update has run yet for this row.
fn assert_features<'a>(row: &Row, reader: &str, reply: &'a Reply, configured: bool) -> &'a str {
    let case = format!("{} projected by {reader}", row.case);
    let container = features_of(&case, reply, 1)[0];

    let accelerated = element_text(container, "AcceleratedRecoveryStatus");
    let expected = row.expected_accelerated(configured);
    assert_eq!(
        accelerated.as_deref(),
        expected,
        "case {case:?}: expected the accelerated-recovery status {expected:?}, got \
         {accelerated:?}; container {container:?}"
    );

    let fallback = element_text(container, "PublicDNSFallbackStatus");
    let expected = row.expected_fallback();
    assert_eq!(
        fallback.as_deref(),
        expected,
        "case {case:?}: expected the public-DNS fallback status {expected:?}, got {fallback:?}; \
         container {container:?}"
    );

    let history = element_text(container, "ChangeHistory")
        .and_then(|feature| element_text(&feature, "Status"));
    let expected = row.expected_change_history();
    assert_eq!(
        history.as_deref(),
        Some(expected),
        "case {case:?}: every zone reports the Change History status its tier leaves it in, so \
         expected {expected:?}, got {history:?}; container {container:?}"
    );

    let reported = read_guardrail_set(container).unwrap_or_else(|| {
        panic!("case {case:?}: every zone reports its guardrail set; container {container:?}")
    });
    let expected = row.expected_guardrails();
    assert_eq!(
        reported, expected,
        "case {case:?}: expected one entry per guardrail a zone of this kind has, each at the \
         status the zone holds it in, so {expected:?}, got {reported:?}; container {container:?}"
    );

    assert!(
        element_text(container, "FailureReasons").is_none(),
        "case {case:?}: no features change this store accepts fails, so no projection reports \
         FailureReasons; container {container:?}"
    );
    container
}

#[tokio::test]
async fn every_single_zone_projection_reports_the_full_feature_state_of_its_zone() {
    // The rule over all three single-zone projections: each reports, for every feature a zone
    // of that kind has, the status the zone's own state holds — the accelerated-recovery
    // status of a public zone, the fallback status of a private one, the Change History status
    // the tier decides, and one entry per applicable guardrail at the status the zone holds it
    // in: the ones its tier includes on, the ones the create turned on on, the rest off. The
    // rows span both kinds of zone, both tiers, the guardrail lists a create can
    // carry and a zone a later features update configures.
    let router = router();
    for (index, row) in rows().iter().enumerate() {
        let created = create_row(&router, row, &format!("full-projection-{index}")).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        // What the create's own answer reports: the state the zone was created in, before any
        // later request configures anything on it.
        assert_features(row, "CreateHostedZone", &created, false);

        let zone_id = bare_zone_id(&created);
        if row.configure_accelerated {
            let accepted = update_features(&router, &zone_id, true).await;
            assert_eq!(
                accepted.status, 200,
                "case {:?}: expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
                row.case, accepted.status, accepted.body
            );
            // Looked for until the setting has settled, so what the readers below are held to
            // is one fixed status rather than whatever the propagation span is showing.
            let (status, body) =
                poll_until_status(&router, &zone_id, ACCELERATED_RECOVERY_ENABLED).await;
            assert_eq!(
                status.as_deref(),
                Some(ACCELERATED_RECOVERY_ENABLED),
                "case {:?}: the zone must reach {ACCELERATED_RECOVERY_ENABLED}, got {status:?}; \
                 body {body}",
                row.case
            );
        }

        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        let from_read = assert_features(row, "GetHostedZone", &read, true);

        let updated = update_comment(&router, &zone_id, "a later comment").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
            row.case, updated.status, updated.body
        );
        let from_update = assert_features(row, "UpdateHostedZoneComment", &updated, true);

        // The block belongs to the ZONE, so the reader that echoes the zone after writing its
        // comment reports the same container the read did, element for element.
        assert_eq!(
            from_read, from_update,
            "case {:?}: the single read and the comment update must report one Features block \
             for one zone",
            row.case
        );

        // A read is a report: reading the zone again reports the same state, so no reader
        // above moved what a later caller sees.
        let again = get_zone(&router, &zone_id).await;
        assert_features(row, "GetHostedZone, read again", &again, true);
    }
}
