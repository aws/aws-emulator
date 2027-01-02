// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule: what a single-zone projection's `Features` container
//! reports is, member by member, the status THAT ZONE is in for each feature of the
//! container that applies to a zone of ITS KIND — read off the zone's stored state, never
//! off a built-in table.
//!
//! Which features a kind of zone has, the service documents per member:
//!
//! * accelerated recovery lets a caller "update DNS records in your public hosted zone even
//!   when the us-east-1 region is unavailable" (`UpdateHostedZoneFeatures`), the only
//!   operation that can configure it, so a zone reports a status of it only once a request
//!   has — and no row of the table below configures it, so none of them reports one;
//! * public DNS fallback retries a name the zone does not answer against public DNS and is
//!   "supported only for private hosted zones"
//!   (`CreateHostedZone$EnablePublicDNSFallback`), so every PRIVATE zone reports the status
//!   it is in — on where its create asked for the feature, off where nothing has — and a
//!   public one has none;
//! * Change History is a feature of every zone, whose status is the one the zone's TIER
//!   decides: on while the zone is in a tier that includes it and off while it is not;
//! * the Change Guardrails check what a change does to the records a zone publishes, so every
//!   zone reports one entry per published guardrail that applies to a zone of its kind — a
//!   private zone, answered only inside its own VPCs, reporting none for the
//!   delegation-authority check, which "applies only to public hosted zones"
//!   (`ChangeGuardrail$Name`).
//!
//! The statuses themselves are the zone's own state: the guardrails Route 53 turns on for a
//! new zone of that kind, the list the create asks for applied over them, and the public-DNS
//! fallback setting the create carries — all read back through every projection of the zone.
//!
//! One zone read by one operation is ONE row of that class, so the table below spans it:
//! public and private zones, one to three labels, with and without a comment, with a
//! trailing dot and without, with the fallback feature asked for and not, and with a
//! guardrail asked on, asked off and not named at all — each asserted on the create's own
//! answer, the single read, the comment update and the read after it, because the rule is
//! about the projection of the zone rather than about one operation.
//!
//! Every test drives the service through the real router, using the SAME harness the
//! sibling hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a
//! Route 53 client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::change_history::{
    CHANGE_HISTORY_DISABLED, CHANGE_HISTORY_ENABLED,
};
use service_com_amazonaws_route53_awsdnsv20130401::state::{
    CHANGE_GUARDRAIL_DISABLED, CHANGE_GUARDRAIL_ENABLED,
    HOSTED_ZONE_TIER_ADVANCED, PUBLIC_DNS_FALLBACK_DISABLED, PUBLIC_DNS_FALLBACK_ENABLED,
};

// The published guardrail set, the set a new zone of each kind starts in, the request
// bodies and the readers all come from the sibling hosted-zone suites, so no copy of any of
// them lives here.
use crate::hosted_zone_change_guardrails::{guardrails_block, reported_set};
use crate::hosted_zone_features_envelope::{
    expected_guardrail_set, guardrails_on_a_new_zone, update_comment,
};
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::vpc_associations::{bare_zone_id, get_zone, vpc_block, HOME_REGION};

/// The VPC a private row's zone is visible in — one the account HOLDS, because Route 53
/// resolves the VPC a private-zone create names against the account's own inventory.
const PRIVATE_ZONE_VPC: &str = "vpc-1a2b3c4d";

/// A guardrail the entry tier carries for a zone of either kind, so a create may turn it on.
const CONFIGURABLE_GUARDRAIL: &str = "NS_OCCLUSION_CHECK";

/// The guardrail that "applies only to public hosted zones" (`ChangeGuardrail$Name`): a
/// public zone's create may name it, a private zone's may not.
const PUBLIC_ZONE_ONLY_GUARDRAIL: &str = "NS_DELEGATION_AUTHORITY_CHECK";

/// One zone of the table: how it is created, what it asks for, and what it must then report.
struct Row {
    case: &'static str,
    name: &'static str,
    /// The `HostedZoneConfig` block the create carries, if any.
    config: &'static str,
    /// Whether the zone is PRIVATE, which also names the VPC it is visible in.
    private: bool,
    /// Whether the create asks for public DNS fallback.
    fallback: bool,
    /// The guardrail statuses the create's own `ChangeGuardrails` list asks for.
    requested: &'static [(&'static str, &'static str)],
    /// The guardrails that must then be reported ON, besides the ones Route 53 turns on for
    /// a new zone of this kind.
    turned_on: &'static [&'static str],
}

impl Row {
    /// The `HostedZoneConfig`, `VPC`, fallback and guardrail elements this row's create
    /// carries.
    fn request(&self) -> String {
        let mut body = String::from(self.config);
        if self.private {
            body.push_str(&vpc_block(Some(PRIVATE_ZONE_VPC), Some(HOME_REGION)));
        }
        if self.fallback {
            body.push_str("<EnablePublicDNSFallback>true</EnablePublicDNSFallback>");
        }
        if !self.requested.is_empty() {
            body.push_str(&guardrails_block(self.requested));
        }
        body
    }

    /// The public-DNS fallback status every projection of this zone must report: the status
    /// a PRIVATE zone is in — the kind of zone the feature is supported for — on where the
    /// create asked for it and off where it did not, and nothing at all on a public zone,
    /// which has no status of the feature.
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

    /// The accelerated-recovery status every projection of this zone must report: none at
    /// all, the member reporting the status of a setting the zone holds and no row of this
    /// table configuring the feature — on a public zone, which a request could still
    /// configure it on, as much as on a private one, which the update refuses to configure it
    /// on.
    fn expected_accelerated(&self) -> Option<&'static str> {
        None
    }

    /// The Change History status every single-zone projection of this zone must report:
    /// the feature belongs to the richer tier ("`ADVANCED` is a tier that includes Change
    /// History", `HostedZoneTier`), so a zone created in that tier reports it on and a zone
    /// created in the default one reports it off, whichever kind of zone it is.
    fn expected_change_history(&self) -> Option<&'static str> {
        if self.config.contains(HOSTED_ZONE_TIER_ADVANCED) {
            Some(CHANGE_HISTORY_ENABLED)
        } else {
            Some(CHANGE_HISTORY_DISABLED)
        }
    }

    /// The guardrail set every projection of this zone must report: one entry per published
    /// guardrail that applies to a zone of its kind, carrying the status the zone holds it
    /// in — the set Route 53 turns on for a new zone of this kind, with the create's own
    /// list applied over it.
    fn expected_guardrails(&self) -> Vec<(String, String)> {
        let mut on: Vec<&str> = guardrails_on_a_new_zone(self.private).to_vec();
        for guardrail in self.turned_on {
            if !on.contains(guardrail) {
                on.push(guardrail);
            }
        }
        for (name, status) in self.requested {
            if *status == CHANGE_GUARDRAIL_DISABLED {
                on.retain(|held| held != name);
            }
        }
        expected_guardrail_set(self.private, &on)
    }
}

/// The zones the table spans.
fn rows() -> [Row; 6] {
    [
        Row {
            case: "a public zone created with no config at all",
            name: "kind-public-plain.example.com",
            config: "",
            private: false,
            fallback: false,
            requested: &[],
            turned_on: &[],
        },
        Row {
            case: "a three-label public zone with a comment, one guardrail asked on",
            name: "zone.sub.kind-public.example.net",
            config: "<HostedZoneConfig><Comment>commented</Comment></HostedZoneConfig>",
            private: false,
            fallback: false,
            requested: &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
            turned_on: &[CONFIGURABLE_GUARDRAIL],
        },
        Row {
            case: "a public zone named with a trailing dot, an opt-in guardrail asked off",
            name: "kind-public-dotted.example.org.",
            config: "",
            private: false,
            fallback: false,
            requested: &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED)],
            turned_on: &[],
        },
        Row {
            case: "a private zone with one VPC",
            name: "kind-private.example.com",
            config: "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>",
            private: true,
            fallback: false,
            requested: &[],
            turned_on: &[],
        },
        Row {
            case: "a private zone with a comment, created in the richer tier with public DNS \
                   fallback on",
            name: "kind-private-fallback.example.co.uk",
            config: "<HostedZoneConfig><Comment>private</Comment>\
                     <PrivateZone>true</PrivateZone>\
                     <HostedZoneTier>ADVANCED</HostedZoneTier></HostedZoneConfig>",
            private: true,
            fallback: true,
            requested: &[],
            turned_on: &[],
        },
        Row {
            case: "a private zone with one guardrail asked on",
            name: "kind-private-guardrail.example.net",
            config: "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>",
            private: true,
            fallback: false,
            requested: &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
            turned_on: &[CONFIGURABLE_GUARDRAIL],
        },
    ]
}

/// `CreateHostedZone` for one row.
async fn create_zone(router: &MultiServiceRouter, row: &Row, reference: &str) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(row.name, reference, &row.request()),
    )
    .await
}

/// Assert one projection of one row's zone reports exactly the feature statuses that zone
/// holds for the features a zone of its kind has.
fn assert_features(row: &Row, reader: &str, reply: &Reply) {
    let case = format!("{} projected by {reader}", row.case);
    let fallback = reply.first("Features/PublicDNSFallbackStatus");
    assert_eq!(
        fallback,
        row.expected_fallback(),
        "case {case:?}: expected the public-DNS fallback status {:?}, got {fallback:?} with \
         body {}",
        row.expected_fallback(),
        reply.body
    );
    let accelerated = reply.first("Features/AcceleratedRecoveryStatus");
    assert_eq!(
        accelerated,
        row.expected_accelerated(),
        "case {case:?}: expected the accelerated-recovery status {:?}, got {accelerated:?} \
         with body {}",
        row.expected_accelerated(),
        reply.body
    );
    let change_history = reply.first("ChangeHistory/Status");
    assert_eq!(
        change_history,
        row.expected_change_history(),
        "case {case:?}: expected the Change History status {:?}, got {change_history:?} with \
         body {}",
        row.expected_change_history(),
        reply.body
    );
    let reported: Vec<(String, String)> = reported_set(reply)
        .into_iter()
        .map(|(name, status)| (name.to_string(), status.to_string()))
        .collect();
    assert_eq!(
        reported,
        row.expected_guardrails(),
        "case {case:?}: expected one entry per guardrail a zone of this kind has, each with \
         the status the zone holds it in, got {reported:?} with body {}",
        reply.body
    );
}

#[tokio::test]
async fn every_projection_reports_the_features_of_the_kind_of_zone_it_projects() {
    // The rule: the container carries the status the zone is in for each feature a zone of
    // its KIND has, so a private zone reports the fallback posture and the guardrails that
    // apply to it while a public zone reports every published guardrail — and each status is
    // the one the zone's own state holds, the accelerated-recovery member reporting nothing
    // on any zone here because none of them holds a setting of it. The rows span the
    // zones and what their creates ask for; the readers span every single-zone projection.
    let router = router();
    for (index, row) in rows().iter().enumerate() {
        let created = create_zone(&router, row, &format!("features-kind-{index}")).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        assert_features(row, "CreateHostedZone", &created);

        // The create's answer is only the first reader: the same statuses are read back
        // through the zone's own read and through the update that answers with the zone.
        let zone_id = bare_zone_id(&created);
        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_features(row, "GetHostedZone", &read);

        let updated = update_comment(&router, &zone_id, "a later comment").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
            row.case, updated.status, updated.body
        );
        assert_features(row, "UpdateHostedZoneComment", &updated);

        // A read is a report: reading the zone again reports the same statuses, so nothing
        // above moved what a later caller sees.
        assert_features(
            row,
            "GetHostedZone, read again",
            &get_zone(&router, &zone_id).await,
        );
    }
}

#[tokio::test]
async fn a_private_zone_create_naming_a_public_only_guardrail_is_refused() {
    // Where the rule stops: a guardrail that applies only to public hosted zones has no
    // subject on a private one, so a create naming it for a private zone is refused as
    // invalid input and no zone is created — while the SAME list is served for a public
    // zone, which the guardrail does apply to.
    let router = router();
    let private = Row {
        case: "a private zone asked for the public-only guardrail",
        name: "kind-private-refused.example.com",
        config: "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>",
        private: true,
        fallback: false,
        requested: &[(PUBLIC_ZONE_ONLY_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
        turned_on: &[],
    };
    let refusal = create_zone(&router, &private, "features-kind-refused").await;
    assert_eq!(
        refusal.status, 400,
        "case {:?}: expected HTTP 400 from CreateHostedZone, got {} with body {}",
        private.case, refusal.status, refusal.body
    );
    assert_eq!(
        refusal.error_code(),
        "InvalidInput",
        "case {:?}: expected error code InvalidInput, got {:?} with body {}",
        private.case,
        refusal.error_code(),
        refusal.body
    );
    let message = refusal.first("Error/Message").unwrap_or_default();
    assert!(
        message.contains(PUBLIC_ZONE_ONLY_GUARDRAIL)
            && message.ends_with("applies only to public hosted zones"),
        "case {:?}: the refusal names the guardrail it is about and why, got {message:?} with \
         body {}",
        private.case,
        refusal.body
    );

    // Nothing was created: the account holds no zone under that name.
    let listed = call(&router, "GET", "/2013-04-01/hostedzone", "").await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListHostedZones, got {} with body {}",
        listed.status, listed.body
    );
    assert!(
        !listed.body.contains(private.name),
        "case {:?}: a refused create leaves no zone behind, got body {}",
        private.case,
        listed.body
    );

    // The same list against a PUBLIC zone is refused too, but by the OTHER rule and in the
    // other sentence: the guardrail applies to a public zone, and Route 53 manages it for
    // every hosted zone, so it is not that zone's to configure either.
    let public_named = Row {
        case: "a public zone asked for the same guardrail",
        name: "kind-public-guardrail.example.com",
        config: "",
        private: false,
        fallback: false,
        requested: &[(PUBLIC_ZONE_ONLY_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
        turned_on: &[],
    };
    let refused_public = create_zone(&router, &public_named, "features-kind-public-named").await;
    assert_eq!(
        refused_public.status, 400,
        "case {:?}: expected 400 from CreateHostedZone, got {} with body {}",
        public_named.case, refused_public.status, refused_public.body
    );
    let message = refused_public.first("Error/Message").unwrap_or_default();
    assert!(
        message.contains(PUBLIC_ZONE_ONLY_GUARDRAIL)
            && message.ends_with("is managed by Route 53 and cannot be enabled or disabled for a \
                                  hosted zone"),
        "case {:?}: the refusal names the guardrail it is about and why, got {message:?} with \
         body {}",
        public_named.case,
        refused_public.body
    );

    // A guardrail that IS the zone's to configure, against the same public zone, is served
    // and read back — so what the two refusals above rest on is the guardrail, not the create.
    let public = Row {
        case: "a public zone asked for a guardrail it configures",
        name: "kind-public-guardrail.example.com",
        config: "",
        private: false,
        fallback: false,
        requested: &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
        turned_on: &[CONFIGURABLE_GUARDRAIL],
    };
    let created = create_zone(&router, &public, "features-kind-public-guardrail").await;
    assert_eq!(
        created.status, 201,
        "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
        public.case, created.status, created.body
    );
    assert_features(&public, "CreateHostedZone", &created);
    assert_features(
        &public,
        "GetHostedZone",
        &get_zone(&router, &bare_zone_id(&created)).await,
    );
}
