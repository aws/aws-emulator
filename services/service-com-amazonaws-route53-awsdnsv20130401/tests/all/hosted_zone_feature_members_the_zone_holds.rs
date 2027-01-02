// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule: a hosted zone's `Features` container reports a status
//! for every feature the zone HOLDS a setting of, so a member that is NOT there is a feature
//! that zone holds nothing of — either because a zone of its kind does not have the feature,
//! or because nothing has configured it yet — where `DISABLED` is a feature the zone holds
//! turned off.
//!
//! Which features a zone holds a status of follows from the KIND of zone it is and from what
//! has been configured on it:
//!
//! * accelerated recovery lets a caller "update DNS records in your public hosted zone even
//!   when the us-east-1 region is unavailable" (`UpdateHostedZoneFeatures`), the only
//!   operation that can configure it, so a zone reports its status only once a request has
//!   — and a create configures none, so no zone of this table reports one;
//! * a PRIVATE zone, "visible only in the VPCs that you specify"
//!   (`HostedZoneConfig$PrivateZone`), reports the public-DNS fallback status, off until a
//!   request turns it on, and a PUBLIC zone reports none, that feature being "supported only
//!   for private hosted zones" (`CreateHostedZone$EnablePublicDNSFallback`);
//! * EITHER kind reports the Change History status its tier decides and one entry per published
//!   Change Guardrail that applies to a zone of its kind — every one of them OFF on a zone
//!   whose create turned none on, because "Route 53 turns on the guardrails that the tier of
//!   the hosted zone includes, so you don't need to specify them"
//!   (`CreateHostedZone$ChangeGuardrails`) names none and each published guardrail is "the
//!   optional Change Guardrails to turn on for the hosted zone".
//!
//! One zone read by one operation is ONE row of that class, so the table below spans it:
//! both kinds of zone, one to three labels, with and without a comment, with a trailing dot
//! and without, both tiers, the fallback feature asked for and not, and a guardrail turned
//! on at create and not — each asserted on the create's own answer, on the single read, on
//! the comment update that echoes the zone and on the account-wide listing's row, because
//! the rule is about the PROJECTION of the zone rather than about one operation.
//!
//! Every test drives the service through the real router, using the SAME harness the
//! sibling hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a
//! Route 53 client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::change_history::{
    CHANGE_HISTORY_DISABLED, CHANGE_HISTORY_ENABLED,
};
use service_com_amazonaws_route53_awsdnsv20130401::state::{
    CHANGE_GUARDRAIL_ENABLED, PUBLIC_DNS_FALLBACK_DISABLED, PUBLIC_DNS_FALLBACK_ENABLED,
};

// The published guardrail set and the readers come from the sibling hosted-zone suites, so
// no copy of either lives here.
use crate::hosted_zone_change_guardrails::guardrails_block;
use crate::hosted_zone_features_envelope::{
    expected_guardrail_container, features_blocks, guardrails_on_a_new_zone, hosted_zone_blocks,
    read_guardrail_set, update_comment,
};
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::resource_tags::element_text;
use crate::vpc_associations::{bare_zone_id, get_zone, vpc_block};

/// A guardrail the entry tier carries and the caller configures, so a create of either kind
/// of zone may turn it on.
const CONFIGURABLE_GUARDRAIL: &str = "NS_OCCLUSION_CHECK";

/// The members of `HostedZoneFeatures` that carry a status of their own, from
/// `smithy_query(query="shape", shape="com.amazonaws.route53#HostedZoneFeatures")`: the
/// accelerated-recovery status and the public-DNS fallback status. `ChangeHistory` and
/// `ChangeGuardrails` are structures of their own and are read apart below, and
/// `FailureReasons` is the member no projection of this store carries.
const FLAT_MEMBERS: [&str; 2] = ["AcceleratedRecoveryStatus", "PublicDNSFallbackStatus"];

/// One zone of the table: how it is created, and the statuses its container must then
/// report.
///
/// A private row's VPC is one the account HOLDS (`hosted_zone_records::FIXTURE_VPCS`),
/// because Route 53 resolves the VPC a private-zone create names against the account's own
/// inventory before associating it.
struct Row {
    case: &'static str,
    name: &'static str,
    /// The `HostedZoneConfig` block the create carries, if any.
    config: &'static str,
    /// Whether the zone is PRIVATE, which also gives it the VPC it is visible in.
    private: bool,
    /// The VPC and Region a private row's create names.
    vpc: Option<(&'static str, &'static str)>,
    /// Whether the create asks for public DNS fallback.
    fallback: bool,
    /// The guardrails the create's own `ChangeGuardrails` list turns on.
    requested: &'static [&'static str],
    /// The accelerated-recovery status every projection must report, and `None` where the
    /// zone has no status of the feature.
    accelerated: Option<&'static str>,
    /// The public-DNS fallback status every projection must report.
    fallback_status: Option<&'static str>,
    /// The Change History status every projection must report.
    history: Option<&'static str>,
}

impl Row {
    /// The elements this row's create carries beside `Name` and `CallerReference`.
    fn request(&self) -> String {
        let mut body = String::from(self.config);
        if let Some((vpc_id, region)) = self.vpc {
            body.push_str(&vpc_block(Some(vpc_id), Some(region)));
        }
        if self.fallback {
            body.push_str("<EnablePublicDNSFallback>true</EnablePublicDNSFallback>");
        }
        if !self.requested.is_empty() {
            let entries: Vec<(&str, &str)> = self
                .requested
                .iter()
                .map(|guardrail| (*guardrail, CHANGE_GUARDRAIL_ENABLED))
                .collect();
            body.push_str(&guardrails_block(&entries));
        }
        body
    }

    /// The status this row's container must report for one flat member.
    fn flat(&self, member: &str) -> Option<&'static str> {
        match member {
            "AcceleratedRecoveryStatus" => self.accelerated,
            "PublicDNSFallbackStatus" => self.fallback_status,
            other => panic!("the table names only the flat members, not {other:?}"),
        }
    }

    /// Whether this row's zone has no feature status at all to report, and so reports the
    /// EMPTY container — which no zone of this table does, every zone having at least the
    /// status of a feature its kind has.
    fn reports_nothing(&self) -> bool {
        self.accelerated.is_none()
            && self.fallback_status.is_none()
            && self.history.is_none()
            && self.guardrails().is_none()
    }

    /// The guardrail entries this row's container must carry, in the published order: the
    /// guardrails the zone's tier includes with the create's own list applied over them.
    fn guardrails(&self) -> Option<Vec<(String, String)>> {
        let mut on: Vec<&str> = guardrails_on_a_new_zone(self.private).to_vec();
        for guardrail in self.requested {
            if !on.contains(guardrail) {
                on.push(guardrail);
            }
        }
        expected_guardrail_container(self.private, &on)
    }
}

/// The zones the table spans.
fn rows() -> [Row; 6] {
    [
        Row {
            case: "a public zone created with no configuration at all",
            name: "held-public-plain.example.com",
            config: "",
            private: false,
            vpc: None,
            fallback: false,
            requested: &[],
            accelerated: None,
            fallback_status: None,
            history: Some(CHANGE_HISTORY_DISABLED),
        },
        Row {
            case: "a three-label public zone with a comment, one guardrail turned on",
            name: "zone.sub.held-public.example.net",
            config: "<HostedZoneConfig><Comment>commented</Comment></HostedZoneConfig>",
            private: false,
            vpc: None,
            fallback: false,
            requested: &[CONFIGURABLE_GUARDRAIL],
            accelerated: None,
            fallback_status: None,
            history: Some(CHANGE_HISTORY_DISABLED),
        },
        Row {
            case: "a public zone created in the richer tier, named with a trailing dot",
            name: "held-public-advanced.example.org.",
            config: "<HostedZoneConfig><HostedZoneTier>ADVANCED</HostedZoneTier>\
                     </HostedZoneConfig>",
            private: false,
            vpc: None,
            fallback: false,
            requested: &[],
            accelerated: None,
            fallback_status: None,
            history: Some(CHANGE_HISTORY_ENABLED),
        },
        Row {
            case: "a private zone with one VPC, nothing configured on it",
            name: "held-private-plain.example.com",
            config: "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>",
            private: true,
            vpc: Some(("vpc-1a2b3c4d", "us-east-1")),
            fallback: false,
            requested: &[],
            accelerated: None,
            fallback_status: Some(PUBLIC_DNS_FALLBACK_DISABLED),
            history: Some(CHANGE_HISTORY_DISABLED),
        },
        Row {
            case: "a private zone with a comment, in another Region, one guardrail turned on",
            name: "held-private-guardrail.example.co.uk",
            config: "<HostedZoneConfig><Comment>private</Comment>\
                     <PrivateZone>true</PrivateZone></HostedZoneConfig>",
            private: true,
            vpc: Some(("vpc-9f8e7d6c", "eu-west-1")),
            fallback: false,
            requested: &[CONFIGURABLE_GUARDRAIL],
            accelerated: None,
            fallback_status: Some(PUBLIC_DNS_FALLBACK_DISABLED),
            history: Some(CHANGE_HISTORY_DISABLED),
        },
        Row {
            case: "a private zone created in the richer tier with public DNS fallback on",
            name: "held-private-fallback.example.net",
            config: "<HostedZoneConfig><PrivateZone>true</PrivateZone>\
                     <HostedZoneTier>ADVANCED</HostedZoneTier></HostedZoneConfig>",
            private: true,
            vpc: Some(("vpc-0a1b2c3d", "us-west-2")),
            fallback: true,
            requested: &[],
            accelerated: None,
            fallback_status: Some(PUBLIC_DNS_FALLBACK_ENABLED),
            history: Some(CHANGE_HISTORY_ENABLED),
        },
    ]
}

/// `CreateHostedZone` for one row.
async fn create_row(router: &MultiServiceRouter, row: &Row, caller_reference: &str) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(row.name, caller_reference, &row.request()),
    )
    .await
}

/// A copy of one row of the table, so a test can create the same KIND of zone under a name
/// of its own: a zone and a VPC are associated per domain, so two zones in one VPC carry two
/// names.
fn private_row(row: &Row) -> Row {
    Row {
        case: row.case,
        name: row.name,
        config: row.config,
        private: row.private,
        vpc: row.vpc,
        fallback: row.fallback,
        requested: row.requested,
        accelerated: row.accelerated,
        fallback_status: row.fallback_status,
        history: row.history,
    }
}

/// The one `Features` container a reply projecting a single zone carries.
fn container_of<'a>(case: &str, reply: &'a Reply) -> &'a str {
    let blocks = features_blocks(&reply.body);
    assert_eq!(
        blocks.len(),
        1,
        "case {case:?}: a reply projecting one hosted zone opens exactly one Features \
         container, got {}; body {}",
        blocks.len(),
        reply.body
    );
    blocks[0]
}

/// Assert one `Features` container reports exactly the statuses one row's zone holds.
fn assert_container(case: &str, row: &Row, container: &str) {
    for member in FLAT_MEMBERS {
        let reported = element_text(container, member);
        let expected = row.flat(member);
        assert_eq!(
            reported.as_deref(),
            expected,
            "case {case:?}: expected {member} {expected:?}, got {reported:?}; container \
             {container:?}"
        );
    }
    let history = element_text(container, "ChangeHistory")
        .and_then(|feature| element_text(&feature, "Status"));
    assert_eq!(
        history.as_deref(),
        row.history,
        "case {case:?}: expected the Change History status {:?}, got {history:?}; container \
         {container:?}",
        row.history
    );
    assert!(
        element_text(container, "FailureReasons").is_none(),
        "case {case:?}: no features change this store accepts fails, so no projection \
         reports FailureReasons; container {container:?}"
    );
    let reported = read_guardrail_set(container);
    assert_eq!(
        reported,
        row.guardrails(),
        "case {case:?}: expected the guardrail entries {:?}, in the published order, got \
         {reported:?}; container {container:?}",
        row.guardrails()
    );
    // The container a zone with no status at all reports: the EMPTY one, which is what tells
    // a client the zone has no feature configuration rather than one that is off.
    assert_eq!(
        container.trim().is_empty(),
        row.reports_nothing(),
        "case {case:?}: a zone with no feature status reports the empty container and a zone \
         holding one reports it as a child element, got {container:?}"
    );
}

#[tokio::test]
async fn every_projection_reports_a_status_for_exactly_the_features_the_zone_has() {
    // The rule: each member is the status of a setting the zone HOLDS, and no member at all
    // stands for a feature the zone holds nothing of — so a private zone reports the fallback
    // status and no zone of this table reports an accelerated-recovery status, nothing having
    // configured that feature on any of them, each beside the Change History its tier decides
    // and every published guardrail of its kind, off
    // until a request turns one on. The
    // rows span the zones and what their creates ask for; the readers span every projection
    // of a `HostedZone`, the comment update that echoes the zone included.
    let router = router();
    let rows = rows();
    let mut ids = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        let created = create_row(&router, row, &format!("held-features-{index}")).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);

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
        // A read is a report: reading the zone again reports the same statuses, so no reader
        // above moved what a later caller sees.
        let again = get_zone(&router, &zone_id).await;

        for (reader, reply) in [
            ("CreateHostedZone", &created),
            ("GetHostedZone", &read),
            ("UpdateHostedZoneComment", &updated),
            ("GetHostedZone, read again", &again),
        ] {
            let case = format!("{} projected by {reader}", row.case);
            assert_container(&case, row, container_of(&case, reply));
        }

        ids.push(zone_id);
    }

    // The account-wide listing is no second projection: `HostedZone` is one shape, so each
    // row carries the statuses of its own zone, exactly as that zone's read does. Each row is
    // paired with its table row by the Name it is listed under, so the assertion does not
    // depend on the order the listing serves the account in.
    let listed = call(&router, "GET", "/2013-04-01/hostedzone", "").await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListHostedZones, got {} with body {}",
        listed.status, listed.body
    );
    let projected = hosted_zone_blocks(&listed.body);
    assert_eq!(
        projected.len(),
        rows.len(),
        "expected one row per zone of the account ({}), got {}; body {}",
        rows.len(),
        projected.len(),
        listed.body
    );
    for block in projected {
        let name = element_text(block, "Name")
            .unwrap_or_else(|| panic!("every listed zone carries its Name; row {block:?}"));
        let row = rows
            .iter()
            .find(|row| name == format!("{}.", row.name.trim_end_matches('.')))
            .unwrap_or_else(|| {
                panic!("the listing reported a zone {name:?} the table never created")
            });
        let container = element_text(block, "Features").unwrap_or_else(|| {
            panic!("every listed zone carries its Features container; row {block:?}")
        });
        assert_container(
            &format!("{} projected by ListHostedZones", row.case),
            row,
            &container,
        );
    }
}

#[tokio::test]
async fn a_feature_configured_on_a_zone_is_what_its_projection_then_reports() {
    // The rule along the axis it generalises over: the status a projection reports for a
    // guardrail is the one the ZONE holds, so a request that turns one on moves the entry of
    // that guardrail from off to on in the container — and the zone
    // beside it in the same account, which nothing configured, still reports what it
    // started with. The rows are the private zones of the table, the kind whose container
    // carries the fewest members.
    let router = router();
    let rows = rows();
    // Two private zones of the same kind, under names of their own: a zone and a VPC are
    // associated per DOMAIN, so two zones in one VPC carry two names.
    let contrast = Row {
        case: "the zone beside the configured one",
        name: "held-contrast-untouched.example.com",
        ..private_row(&rows[3])
    };
    let subject = Row {
        case: "the zone the guardrail is turned on for",
        name: "held-contrast-configured.example.com",
        ..private_row(&rows[3])
    };
    let untouched = {
        let created = create_row(&router, &contrast, "held-contrast-untouched").await;
        assert_eq!(
            created.status, 201,
            "the contrast zone: expected 201 from CreateHostedZone, got {} with body {}",
            created.status, created.body
        );
        bare_zone_id(&created)
    };

    // One guardrail turned on through the features update is a feature the zone then HAS, so
    // the container reports exactly that entry beside the ones it already carried.
    let created = create_row(&router, &subject, "held-contrast-configured").await;
    assert_eq!(
        created.status, 201,
        "the configured zone: expected 201 from CreateHostedZone, got {} with body {}",
        created.status, created.body
    );
    let zone_id = bare_zone_id(&created);
    assert_container(
        "the configured zone before the update",
        &subject,
        container_of("the configured zone before the update", &created),
    );

    let configured = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/features"),
        &format!(
            "<UpdateHostedZoneFeaturesRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">{}\
             </UpdateHostedZoneFeaturesRequest>",
            guardrails_block(&[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)])
        ),
    )
    .await;
    assert_eq!(
        configured.status, 200,
        "expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
        configured.status, configured.body
    );

    // The zone the update configured now carries that guardrail's entry too — the row it was
    // created as, with the guardrail the update turned on.
    let after = Row {
        requested: &[CONFIGURABLE_GUARDRAIL],
        ..private_row(&subject)
    };
    for (reader, reply) in [
        ("GetHostedZone", get_zone(&router, &zone_id).await),
        (
            "UpdateHostedZoneComment",
            update_comment(&router, &zone_id, "a later comment").await,
        ),
    ] {
        let case = format!("the zone the guardrail was turned on for, projected by {reader}");
        assert_container(&case, &after, container_of(&case, &reply));
    }

    // The zone beside it reports only what it started with, so the member tracks the zone and
    // not the account.
    let read = get_zone(&router, &untouched).await;
    assert_container(
        "the zone beside the configured one",
        &contrast,
        container_of("the zone beside the configured one", &read),
    );
}
