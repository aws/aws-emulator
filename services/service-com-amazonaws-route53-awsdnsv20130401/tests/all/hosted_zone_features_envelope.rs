// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule: what a response that projects a
//! `HostedZone` serialises for the optional `Features` member.
//!
//! The rule under test: `HostedZone$Features` carries the zone's features
//! configuration, so every response that projects a zone opens the CONTAINER and fills it
//! with the status THAT ZONE is in for each feature of it that applies to a zone of its
//! KIND. Which statuses it carries is the zone's own state, and which members it carries
//! follows from what the zone is: the accelerated-recovery status of every PUBLIC zone, which
//! is the setting an accepted `UpdateHostedZoneFeatures` (the one operation this API version
//! configures a feature with) left and the off status until one has; the public-DNS fallback
//! posture of every PRIVATE zone, the zones that feature is "supported only for"; and the
//! ACCOUNT-WIDE listing's own rows, which report the posture of every zone they project.
//!
//! The per-guardrail set the container carries beside those statuses is the
//! guardrail tests' rule: the SERVICE's published guardrails, one entry per guardrail that
//! applies to the zone the container belongs to, each carrying that guardrail's status on
//! it.
//!
//! The LAST test is the projection's own invariant: the projection belongs to the SHAPE,
//! so a reader reports the same members of a zone as the create it follows — the container
//! among them — since a comment update writes the comment and leaves every other member
//! where it was.
//!
//! One zone read by one operation is ONE row of that class, so the tables below
//! span it: zones differing in label count, in public/private, in whether they
//! carry a comment and in whether their features were ever configured, each
//! asserted on EVERY operation that projects a `HostedZone` — the create, the
//! single read, the comment update and both listings — because the rule is
//! about the projection of the shape, not about one operation.
//!
//! On the account-wide listing the statuses are asserted zone by zone and page
//! by page: a listing projects many zones at once, so the last tests pair each
//! `HostedZone` with the container serialised INSIDE it, over page sizes, over
//! every SELECTION the listing's own filters narrow it to, and over zones whose
//! feature state differs, where a zone's held status reported as an empty
//! container, filled from another zone's state, or reported for a zone that has
//! none, would otherwise pass unnoticed. Pairing a listed zone with its own
//! statuses is an INVARIANT rather than a property of any one account, so the
//! last test holds it over DRAWN accounts too: how many zones the account holds,
//! each zone's name and which zones hold the feature on are drawn from a seeded
//! generator.
//!
//! Every test drives the service through the real router, using the SAME
//! harness the sibling hosted-zone suites use, so what is asserted is the
//! HTTP/restXml behaviour a Route 53 client sees.

use std::sync::Arc;
use std::time::{Duration, Instant};

use quick_xml::events::Event;
use quick_xml::Reader;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    ACCELERATED_RECOVERY_DISABLED, ACCELERATED_RECOVERY_DISABLING, ACCELERATED_RECOVERY_ENABLED,
    ACCELERATED_RECOVERY_ENABLING, CHANGE_GUARDRAIL_DISABLED, CHANGE_GUARDRAIL_ENABLED,
    PUBLIC_DNS_FALLBACK_DISABLED, PUBLIC_DNS_FALLBACK_ENABLED,
};

use crate::hosted_zone_records::{call, create_zone_body, escape_xml, Reply};
use crate::resource_tags::element_text;
// The reusable delegation set one of the listing's selections narrows to is seeded
// and read through the sibling suite's harness rather than a second copy of its
// request bodies.
use crate::reusable_delegation_sets::{bare_set_id, create_set, delegation_set_element, set_of};

/// How long a test keeps looking for an accepted features update to have
/// settled before it gives up. Generous: the service's own span is far shorter,
/// and the assertion waits for the CONDITION rather than for a span, so a
/// loaded host only polls more often.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long one look at a settling zone waits before the next.
const SETTLE_POLL: Duration = Duration::from_millis(25);

/// The members `HostedZoneFeatures` declares, from
/// `smithy_query(query="shape", shape="com.amazonaws.route53#HostedZoneFeatures")`:
/// the accelerated-recovery status a zone the feature applies to is in, the failure
/// reasons of a features change, the public-DNS fallback status every zone has, and the
/// Change History feature the zone's TIER decides.
///
/// `pub(crate)` so a sibling suite holding a listed zone's container to the
/// MODELLED member set names the same one rather than growing a second copy.
pub(crate) const FEATURES_MEMBERS: [&str; 4] = [
    "AcceleratedRecoveryStatus",
    "FailureReasons",
    PUBLIC_DNS_FALLBACK_STATUS,
    "ChangeHistory",
];

/// The elements the Change History feature inside the container is serialised as: the
/// container of the feature and the two members an entry of it carries. Named here for the
/// same reason [`CHANGE_GUARDRAIL_ELEMENTS`] is: they are members of the `Features`
/// container as much as the flat ones are, so a container carrying them is not carrying
/// something foreign.
///
/// `pub(crate)` so a sibling suite holding a projected zone's container to the elements it
/// may carry names the same ones rather than growing a second copy.
pub(crate) const CHANGE_HISTORY_ELEMENTS: [&str; 3] = ["ChangeHistory", "Status", "RetentionStartsAt"];

/// The elements the per-guardrail set inside the container is serialised as: the
/// container of the set, one entry, and the two elements an entry carries. The set itself
/// is the sibling suite `hosted_zone_change_guardrails`'s rule, which is why this suite
/// names only the element NAMES: they are members of the `Features` container as much as
/// the modelled ones are, so a container carrying them is not carrying something foreign.
///
/// `pub(crate)` for the same reason [`CHANGE_HISTORY_ELEMENTS`] is.
pub(crate) const CHANGE_GUARDRAIL_ELEMENTS: [&str; 4] =
    ["ChangeGuardrails", "ChangeGuardrail", "Name", "Status"];

/// The `HostedZoneFeatures` member reporting whether a zone falls back to
/// public DNS: the posture a projection carries for the zones the feature is
/// "supported only for" — the PRIVATE ones
/// (`CreateHostedZone$EnablePublicDNSFallback`).
///
/// `pub(crate)` for the same reason [`FEATURES_MEMBERS`] is.
pub(crate) const PUBLIC_DNS_FALLBACK_STATUS: &str = "PublicDNSFallbackStatus";

/// A router with just this service mounted on a fresh shared engine.
fn router() -> MultiServiceRouter {
    crate::hosted_zone_records::router()
}

/// Create a zone with an arbitrary `HostedZoneConfig`/`VPC` block.
async fn create_zone(
    router: &MultiServiceRouter,
    name: &str,
    caller_reference: &str,
    extra: &str,
) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(name, caller_reference, extra),
    )
    .await
}

/// The bare (`Z…`) id from a reply carrying a `HostedZone`.
fn bare_zone_id(reply: &Reply) -> String {
    let id = reply
        .first("HostedZone/Id")
        .unwrap_or_else(|| panic!("the reply must carry HostedZone/Id; body {}", reply.body));
    id.trim_start_matches("/hostedzone/").to_string()
}

/// The contents of every `<Features>` container in a body, in document order.
///
/// Read out of the RAW body rather than out of the flattened document, because
/// the question this file asks is whether the CONTAINER is serialised — and an
/// empty container carries no text to flatten. `<Features/>` and
/// `<Features></Features>` both count, as the empty container they are.
///
/// `pub(crate)` so a sibling suite reading the containers a reply carries reads them
/// through the SAME reader rather than growing a second copy.
pub(crate) fn features_blocks(body: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut rest = body;
    while let Some(at) = rest.find("<Features") {
        let tail = &rest[at..];
        if let Some(after) = tail.strip_prefix("<Features/>") {
            blocks.push("");
            rest = after;
        } else if let Some(inner) = tail.strip_prefix("<Features>") {
            let end = inner.find("</Features>").unwrap_or_else(|| {
                panic!("a Features container must be closed; body {body}")
            });
            blocks.push(&inner[..end]);
            rest = &inner[end + "</Features>".len()..];
        } else {
            panic!("unexpected element starting with <Features; body {body}");
        }
    }
    blocks
}

/// Assert a reply carries exactly `zones` `Features` containers — one per
/// hosted zone it projects — and hand them back.
///
/// `pub(crate)` for the same reason [`features_blocks`] is.
pub(crate) fn features_of<'a>(case: &str, reply: &'a Reply, zones: usize) -> Vec<&'a str> {
    let blocks = features_blocks(&reply.body);
    assert_eq!(
        blocks.len(),
        zones,
        "case {case:?}: expected one Features container per projected hosted zone ({zones}), \
         got {}; body {}",
        blocks.len(),
        reply.body
    );
    blocks
}

/// Assert one `Features` container reports exactly `status` for
/// `AcceleratedRecoveryStatus`, `fallback` for the zone's public-DNS fallback
/// status, and nothing for the members the zone's state does not fill.
fn assert_features(case: &str, block: &str, status: Option<&str>, fallback: Option<&str>) {
    // Reported exactly where the feature applies, with the posture the zone is in.
    let reported_fallback = element_text(block, PUBLIC_DNS_FALLBACK_STATUS);
    assert_eq!(
        reported_fallback.as_deref(),
        fallback,
        "case {case:?}: expected {PUBLIC_DNS_FALLBACK_STATUS} {fallback:?} in the Features \
         container, got {reported_fallback:?}; container {block:?}"
    );
    let reported = element_text(block, "AcceleratedRecoveryStatus");
    assert_eq!(
        reported.as_deref(),
        status,
        "case {case:?}: expected AcceleratedRecoveryStatus {status:?} in the Features \
         container, got {reported:?}; container {block:?}"
    );
    assert!(
        element_text(block, "FailureReasons").is_none(),
        "case {case:?}: a features change this service accepts reports no FailureReasons, \
         got {:?}; container {block:?}",
        element_text(block, "FailureReasons")
    );
    // Nothing but a member of the container is serialised inside it.
    for element in element_names(block) {
        assert!(
            FEATURES_MEMBERS.contains(&element)
                || CHANGE_GUARDRAIL_ELEMENTS.contains(&element)
                || CHANGE_HISTORY_ELEMENTS.contains(&element),
            "case {case:?}: {element:?} is not a HostedZoneFeatures member; container {block:?}"
        );
    }
}

/// The name of every element opened directly or indirectly inside one stretch
/// of XML, in document order.
///
/// `pub(crate)` for the same reason [`hosted_zone_blocks`] is.
pub(crate) fn element_names(block: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut rest = block;
    while let Some(at) = rest.find('<') {
        let tail = &rest[at + 1..];
        let end = tail.find('>').unwrap_or_else(|| {
            panic!("the container has an unterminated tag; container {block:?}")
        });
        let tag = tail[..end].trim_start_matches('/').trim_end_matches('/');
        if let Some(name) = tag.split_whitespace().next() {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        rest = &tail[end + 1..];
    }
    names
}

/// The contents of every `<HostedZone>` element in a body, in document order.
///
/// Read out of the RAW body for the same reason [`features_blocks`] is, but per
/// ZONE rather than per container: the statuses a listing reports for a zone are
/// the children of THAT zone's container, so pairing a zone with its own
/// statuses means reading them inside the element the zone is projected as.
///
/// `pub(crate)` so a sibling suite reading the zones a listing projects reads
/// them through the SAME reader rather than growing a second copy.
pub(crate) fn hosted_zone_blocks(body: &str) -> Vec<&str> {
    element_blocks(body, "HostedZone")
}

/// The contents of every `<name>` element in a body, in document order.
///
/// The one raw-body reader every suite that pairs a LISTED resource with its own members
/// goes through: `<HostedZone>` and the `<HostedZones>` wrapper around it — and any other
/// element and its plural wrapper — are told apart by the closing angle bracket.
///
/// `pub(crate)` so a sibling suite reading the resources a listing projects reads them
/// through the SAME reader rather than growing another copy of this scan.
pub(crate) fn element_blocks<'a>(body: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let mut blocks = Vec::new();
    let mut rest = body;
    while let Some(at) = rest.find(&open) {
        let inner = &rest[at + open.len()..];
        let end = inner
            .find(&close)
            .unwrap_or_else(|| panic!("a {name} element must be closed; body {body}"));
        blocks.push(&inner[..end]);
        rest = &inner[end..];
    }
    blocks
}

/// The `(Name, contents of Features)` pair of every hosted zone a body
/// projects, in document order — `None` where the zone carries no container.
fn zone_features(case: &str, body: &str) -> Vec<(String, Option<String>)> {
    hosted_zone_blocks(body)
        .into_iter()
        .map(|zone| {
            let name = element_text(zone, "Name").unwrap_or_else(|| {
                panic!("case {case:?}: every projected hosted zone carries its Name; zone {zone:?}")
            });
            (name, element_text(zone, "Features"))
        })
        .collect()
}

/// The form Route 53 reports a hosted zone's name in: the fully qualified name,
/// so a name given without the trailing dot is reported with one.
///
/// `pub(crate)` for the same reason [`update_features`] is.
pub(crate) fn canonical_name(requested: &str) -> String {
    if requested.ends_with('.') {
        requested.to_string()
    } else {
        format!("{requested}.")
    }
}

/// What one zone of the listing holds, and therefore what its own `Features`
/// container must report: the name it is reported under, its public-DNS
/// fallback status (`None` for a projection that reports none) and its
/// accelerated-recovery status (`None` for a zone the feature does not apply to, or a
/// projection that does not report it).
struct Held {
    name: String,
    fallback: Option<&'static str>,
    accelerated: Option<&'static str>,
}

/// Assert a reply projects NO hosted zone at all, and so opens no `Features`
/// container: an operation whose output carries no `HostedZone` carries none of
/// the shape's members either.
fn assert_no_features(case: &str, reply: &Reply) {
    let blocks = features_blocks(&reply.body);
    assert!(
        blocks.is_empty(),
        "case {case:?}: a reply that projects no hosted zone must open no Features container, \
         got {blocks:?}; body {}",
        reply.body
    );
}

/// Assert a reply projecting ONE hosted zone reports that zone's statuses: the container
/// is serialised for EVERY projected zone, carrying `accelerated` for the
/// accelerated-recovery status and `fallback` for the public-DNS fallback status — each
/// reported exactly where the zone holds that state, and absent where it does not.
fn assert_one_zone_features(
    case: &str,
    reply: &Reply,
    accelerated: Option<&str>,
    fallback: Option<&str>,
) {
    let blocks = features_of(case, reply, 1);
    assert_features(case, blocks[0], accelerated, fallback);
}

/// Assert one zone's `Features` container is a STRUCTURE carrying THAT zone's
/// statuses: the ones the projection reports for it, each a member of the container — and
/// neither status where the zone holds neither, whether the container is empty or carries
/// only the members every zone of its kind has.
fn assert_zone_features(case: &str, held: &Held, block: Option<&str>) {
    if held.fallback.is_none() && held.accelerated.is_none() {
        assert_features(case, block.unwrap_or(""), None, None);
        return;
    }
    let block = block.unwrap_or_else(|| {
        panic!(
            "case {case:?}: zone {:?} holds a feature status, so it carries its Features container",
            held.name
        )
    });
    assert!(
        !element_names(block).is_empty(),
        "case {case:?}: zone {:?} holds a feature status, so its Features container must \
         carry it as a child element, got the empty container {block:?}",
        held.name
    );
    assert_features(case, block, held.accelerated, held.fallback);
}

/// `GetHostedZone` for one zone.
async fn get_zone(router: &MultiServiceRouter, zone_id: &str) -> Reply {
    call(router, "GET", &format!("/2013-04-01/hostedzone/{zone_id}"), "").await
}

/// `UpdateHostedZoneComment` for one zone, which answers with the zone too.
///
/// `pub(crate)` so the sibling hosted-zone suites drive the comment update through the
/// SAME request body rather than growing another copy of it.
pub(crate) async fn update_comment(
    router: &MultiServiceRouter,
    zone_id: &str,
    comment: &str,
) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}"),
        &format!(
            "<UpdateHostedZoneCommentRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\"><Comment>{}</Comment>\
             </UpdateHostedZoneCommentRequest>",
            escape_xml(comment)
        ),
    )
    .await
}

/// `UpdateHostedZoneFeatures` for one zone.
///
/// `pub(crate)` so the sibling hosted-zone suites ask for a feature setting through the
/// SAME request body rather than growing another copy of it.
pub(crate) async fn update_features(
    router: &MultiServiceRouter,
    zone_id: &str,
    enable: bool,
) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/features"),
        &format!(
            "<UpdateHostedZoneFeaturesRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <EnableAcceleratedRecovery>{enable}</EnableAcceleratedRecovery>\
             </UpdateHostedZoneFeaturesRequest>"
        ),
    )
    .await
}

/// One row of the zone table: how the zone is created, and whether the feature
/// applies to it.
struct ZoneRow {
    case: &'static str,
    name: &'static str,
    /// The `HostedZoneConfig` (and, for a private zone, `VPC`) block sent.
    extra: &'static str,
    /// Whether the zone is PRIVATE — visible only in the VPCs it names, and so
    /// never answered on the public internet, which is what decides whether it
    /// has a public-DNS fallback status at all.
    private: bool,
}

impl ZoneRow {
    /// The public-DNS fallback status a projection of this zone must report: the OFF status
    /// on a PRIVATE zone, which HAS the feature — "supported only for private hosted zones"
    /// (`CreateHostedZone$EnablePublicDNSFallback`) — and whose "current status of public DNS
    /// fallback" (`HostedZoneFeatures$PublicDNSFallbackStatus`) is off until a request turns
    /// it on, which no row of this table does; and NOTHING at all on a public zone, which the
    /// feature is not supported for.
    fn expected_fallback(&self) -> Option<&'static str> {
        self.private.then_some(PUBLIC_DNS_FALLBACK_DISABLED)
    }

    /// The `AcceleratedRecoveryStatus` a projection of this zone must report while nothing
    /// has configured the feature on it: NOTHING at all, whichever kind of zone it is. The
    /// member is the status of a SETTING the zone holds, and only `UpdateHostedZoneFeatures`
    /// can give it one — it lets a caller "update DNS records in your public hosted zone even
    /// when the us-east-1 region is unavailable" (`UpdateHostedZoneFeatures`), and no row of
    /// this table asks for it.
    ///
    /// Kept a row accessor, like [`ZoneRow::expected_fallback`] beside it, so a table row
    /// names what the projection of THAT row must carry in one place.
    fn expected_accelerated(&self) -> Option<&'static str> {
        None
    }

    /// The public-DNS fallback status the ACCOUNT-WIDE listing must report for
    /// this zone: `HostedZone` is ONE shape, so a row reports what the zone's own
    /// read reports for it ([`ZoneRow::expected_fallback`]).
    fn listed_fallback(&self) -> Option<&'static str> {
        self.expected_fallback()
    }
}

/// The row of the zone table a listing reported under `name`.
fn row_named<'a>(rows: &'a [ZoneRow], name: &str) -> &'a ZoneRow {
    rows.iter()
        .find(|row| canonical_name(row.name) == name)
        .unwrap_or_else(|| panic!("a listing reported a zone {name:?} the table never created"))
}

/// The zones the tables below span: label count, public/private and comment
/// differ from row to row.
fn zone_rows() -> [ZoneRow; 6] {
    [
        ZoneRow {
            case: "a public zone created with no HostedZoneConfig",
            name: "features-plain.example.com",
            extra: "",
            private: false,
        },
        ZoneRow {
            case: "a public zone created with a comment",
            name: "features-commented.example.com",
            extra: "<HostedZoneConfig><Comment>commented</Comment></HostedZoneConfig>",
            private: false,
        },
        ZoneRow {
            case: "a three-label public zone",
            name: "zone.sub.features.example.net",
            extra: "",
            private: false,
        },
        ZoneRow {
            case: "a public zone named with a trailing dot",
            name: "features-dotted.example.org.",
            extra: "",
            private: false,
        },
        ZoneRow {
            case: "a private zone with one VPC",
            name: "features-private.example.com",
            extra: "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>\
                    <VPC><VPCRegion>us-east-1</VPCRegion><VPCId>vpc-1a2b3c4d</VPCId></VPC>",
            private: true,
        },
        ZoneRow {
            case: "a private zone with a comment, in another region",
            name: "features-private-commented.example.co.uk",
            extra: "<HostedZoneConfig><Comment>private</Comment>\
                    <PrivateZone>true</PrivateZone></HostedZoneConfig>\
                    <VPC><VPCRegion>eu-west-1</VPCRegion><VPCId>vpc-9f8e7d6c</VPCId></VPC>",
            private: true,
        },
    ]
}

#[tokio::test]
async fn every_projection_of_an_unconfigured_zone_reports_the_statuses_that_apply_to_it() {
    // The rule: the container carries the status of each feature a zone of that KIND has and
    // is serialised for every projected zone — so a zone no features update has configured
    // reports the off status for the feature it configures on a public zone, and no status at
    // all on a private one, which the feature does not apply to. The rows span
    // the zones; each one is asserted on the create, the single read and the comment
    // update, and the listings are asserted over all of them at once.
    let router = router();
    let rows = zone_rows();
    let mut ids = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        let created = create_zone(
            &router,
            row.name,
            &format!("features-envelope-{index}"),
            row.extra,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        // A zone is created with no accelerated-recovery setting whatever its config
        // block says, so no row reports a status for that feature; the fallback status is
        // reported by the private rows, the zones that feature is supported for.
        assert_one_zone_features(
            row.case,
            &created,
            row.expected_accelerated(),
            row.expected_fallback(),
        );

        let zone_id = bare_zone_id(&created);
        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_one_zone_features(
            row.case,
            &read,
            row.expected_accelerated(),
            row.expected_fallback(),
        );

        let updated = update_comment(&router, &zone_id, "a later comment").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
            row.case, updated.status, updated.body
        );
        assert_one_zone_features(
            row.case,
            &updated,
            row.expected_accelerated(),
            row.expected_fallback(),
        );

        ids.push(zone_id);
    }

    // The account-wide listing reports the fallback posture of every zone it projects and
    // the accelerated-recovery status of every zone the feature applies to; the
    // name-ordered listing projects each zone as the single-zone readers do.
    for (case, uri, reports_fallback) in [
        ("ListHostedZones", "/2013-04-01/hostedzone", true),
        (
            "ListHostedZonesByName",
            "/2013-04-01/hostedzonesbyname",
            false,
        ),
    ] {
        let listed = call(&router, "GET", uri, "").await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200, got {} with body {}",
            listed.status, listed.body
        );
        let zones = zone_features(case, &listed.body);
        assert_eq!(
            zones.len(),
            ids.len(),
            "case {case:?}: expected the {} created zones to be listed, got {}; body {}",
            ids.len(),
            zones.len(),
            listed.body
        );
        for (name, block) in &zones {
            let row = row_named(&rows, name);
            let held = Held {
                name: name.clone(),
                fallback: if reports_fallback {
                    row.listed_fallback()
                } else {
                    row.expected_fallback()
                },
                accelerated: row.expected_accelerated(),
            };
            assert_zone_features(&format!("{case} / {}", row.case), &held, block.as_deref());
        }
    }
}

#[tokio::test]
async fn the_features_container_reports_the_configured_feature_on_every_projection() {
    // The rule's other half: the container is the zone's own state, so once an
    // accepted update has configured a zone, EVERY projection of that zone
    // reports the status in it — while the zones beside it, which nothing
    // configured, report the posture they hold and no status for that feature.
    // The rows are the public zones of the table above, which are the zones
    // accelerated recovery applies to.
    let router = router();
    let rows = zone_rows();
    let mut configured = Vec::new();
    let mut untouched = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        let created = create_zone(
            &router,
            row.name,
            &format!("features-configured-{index}"),
            row.extra,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);
        if row.extra.contains("<PrivateZone>true</PrivateZone>") {
            untouched.push((row.case, zone_id));
        } else {
            configured.push((row.case, zone_id));
        }
    }
    assert!(
        !configured.is_empty() && !untouched.is_empty(),
        "the table must span both configured and unconfigured zones"
    );

    for (case, zone_id) in &configured {
        let reply = update_features(&router, zone_id, true).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
            reply.status, reply.body
        );
        // Straight after the call the zone is still moving to the setting.
        let read = get_zone(&router, zone_id).await;
        let blocks = features_of(case, &read, 1);
        assert_features(case, blocks[0], Some(ACCELERATED_RECOVERY_ENABLING), None);
    }

    // A zone nobody configured is projected with the container carrying the statuses that
    // apply to it: the private rows here are the untouched ones, so they report the one
    // feature such a zone has, off, and no status of the feature the configured rows carry.
    for (case, zone_id) in &untouched {
        let read = get_zone(&router, zone_id).await;
        assert_one_zone_features(case, &read, None, Some(PUBLIC_DNS_FALLBACK_DISABLED));
    }

    // And the listing projects both kinds: every listed zone carries its own
    // container — its fallback posture, plus the accelerated-recovery status of
    // the zones that were configured.
    let listed = call(&router, "GET", "/2013-04-01/hostedzone", "").await;
    let blocks = features_of("ListHostedZones", &listed, configured.len() + untouched.len());
    let with_status = blocks
        .iter()
        .filter(|block| element_text(block, "AcceleratedRecoveryStatus").is_some())
        .count();
    assert_eq!(
        with_status,
        configured.len(),
        "case {:?}: expected {} container(s) reporting a status, got {with_status}; \
         body {}",
        "ListHostedZones",
        configured.len(),
        listed.body
    );

    // The propagation span is the service's own, and it is never zero: a read
    // before it elapses saw the moving status above, and a read once the zone
    // has settled sees the settled status in the same container. Looked for
    // until it holds, so the assertion does not depend on how fast the host is.
    for (case, zone_id) in &configured {
        let (status, body) = settled_status(&router, zone_id).await;
        assert!(
            status
                .as_deref()
                .is_some_and(|value| value != ACCELERATED_RECOVERY_ENABLING),
            "case {case:?}: the settled zone must report a settled status in its Features \
             container, got {status:?}; body {body}"
        );
    }
}

/// Look at one zone's `AcceleratedRecoveryStatus` until it reports something
/// other than the moving status, or [`SETTLE_DEADLINE`] passes, and hand back
/// what the last read reported, with that read's body for the message.
async fn settled_status(router: &MultiServiceRouter, zone_id: &str) -> (Option<String>, String) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = get_zone(router, zone_id).await;
        let status = features_blocks(&read.body)
            .first()
            .and_then(|block| element_text(block, "AcceleratedRecoveryStatus"));
        let settled = status
            .as_deref()
            .is_some_and(|value| value != ACCELERATED_RECOVERY_ENABLING);
        if settled || Instant::now() >= deadline {
            return (status, read.body);
        }
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// The public-DNS fallback status one `Features` container reports, or `None`
/// for a container that reports none — which is what a zone the feature does not
/// apply to answers with.
fn fallback_status(block: &str) -> Option<String> {
    element_text(block, PUBLIC_DNS_FALLBACK_STATUS)
}

/// Look at one zone until its `Features` container reports `want` for
/// `AcceleratedRecoveryStatus`, or [`SETTLE_DEADLINE`] passes, and hand back
/// what the last read reported with that read's body for the message.
///
/// Waits for the CONDITION rather than for a span, so a loaded or a fast host
/// only changes how often it looks.
async fn poll_until_status(
    router: &MultiServiceRouter,
    zone_id: &str,
    want: &str,
) -> (Option<String>, String) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = get_zone(router, zone_id).await;
        let status = features_blocks(&read.body)
            .first()
            .and_then(|block| element_text(block, "AcceleratedRecoveryStatus"));
        if status.as_deref() == Some(want) || Instant::now() >= deadline {
            return (status, read.body);
        }
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// One state a zone's features configuration can be in: the settings an accepted
/// update asks for to reach it, whether the last one is waited out, and what a
/// projection then has to report.
struct FeatureState {
    case: &'static str,
    /// The settings to ask `UpdateHostedZoneFeatures` for, in order.
    updates: &'static [bool],
    /// The `AcceleratedRecoveryStatus` to wait for before asserting, for a state
    /// the zone only reaches once the propagation span is up.
    settled: Option<&'static str>,
    /// The `AcceleratedRecoveryStatus` the `Features` container must report in this state
    /// for a zone the feature was configured on, and `None` for a state in which the zone
    /// holds no setting of it at all.
    expected: Option<&'static str>,
}

/// Every state of the one feature this API version configures, from the state a
/// zone is created in to both settled settings and both moving ones.
fn feature_states() -> [FeatureState; 5] {
    [
        FeatureState {
            case: "no features configuration at all",
            updates: &[],
            settled: None,
            expected: None,
        },
        FeatureState {
            case: "an accepted enable, still moving",
            updates: &[true],
            settled: None,
            expected: Some(ACCELERATED_RECOVERY_ENABLING),
        },
        FeatureState {
            case: "an accepted enable, settled",
            updates: &[true],
            settled: Some(ACCELERATED_RECOVERY_ENABLED),
            expected: Some(ACCELERATED_RECOVERY_ENABLED),
        },
        FeatureState {
            case: "an accepted disable, still moving",
            updates: &[true, false],
            settled: None,
            expected: Some(ACCELERATED_RECOVERY_DISABLING),
        },
        FeatureState {
            case: "an accepted disable, settled",
            updates: &[true, false],
            settled: Some(ACCELERATED_RECOVERY_DISABLED),
            expected: Some(ACCELERATED_RECOVERY_DISABLED),
        },
    ]
}

#[tokio::test]
async fn every_state_of_the_feature_is_reported_in_the_zones_own_container() {
    // The rule along the axis it generalises over: a zone serialises its `Features` container
    // on every projection, and the
    // accelerated-recovery status inside it is the status of the setting the zone HOLDS — the
    // moving status while an accepted `UpdateHostedZoneFeatures` is still propagating, the
    // settled one after that, and no status at all for a zone nothing configured. The rows
    // cross
    // every zone of the table (label count, public/private, commented or not) with every
    // state the configuration can be in: none at all, both settings while they are
    // still moving and both once they have settled. A private zone cannot have
    // the feature configured, so for it every row is the no-configuration row
    // and the update is refused.
    let router = router();
    for (row_index, row) in zone_rows().iter().enumerate() {
        for (state_index, state) in feature_states().iter().enumerate() {
            let case = format!("{} with {}", row.case, state.case);
            // One zone per cell, named with its own label, so no cell can read
            // the configuration another one left.
            let created = create_zone(
                &router,
                &format!("s{row_index}x{state_index}.{}", row.name.trim_end_matches('.')),
                &format!("features-state-{row_index}-{state_index}"),
                row.extra,
            )
            .await;
            assert_eq!(
                created.status, 201,
                "case {case:?}: expected 201 from CreateHostedZone, got {} with body {}",
                created.status, created.body
            );
            let zone_id = bare_zone_id(&created);

            for enable in state.updates {
                let reply = update_features(&router, &zone_id, *enable).await;
                let expected_status = if row.private { 400 } else { 200 };
                assert_eq!(
                    reply.status, expected_status,
                    "case {case:?}: expected {expected_status} from \
                     UpdateHostedZoneFeatures(enable={enable}), got {} with body {}",
                    reply.status, reply.body
                );
                // The update answers with no hosted zone at all, so it carries
                // none of the shape's members either way.
                assert_no_features(&case, &reply);
            }

            // A private zone's update was refused, so it is still a zone with no features
            // configuration whatever the row asked for, and the feature is one no projection
            // of a private zone reports at all; a public zone reports the setting the
            // updates of its row left, and no status at all while they left none.
            let expected = if row.private { None } else { state.expected };
            if let (false, Some(want)) = (row.private, state.settled) {
                let (status, body) = poll_until_status(&router, &zone_id, want).await;
                assert_eq!(
                    status.as_deref(),
                    Some(want),
                    "case {case:?}: the zone must reach {want}, got {status:?}; body {body}"
                );
            }

            // Every single-zone projection of that zone agrees, because they
            // project the same zone.
            for (reader, reply) in [
                ("GetHostedZone", get_zone(&router, &zone_id).await),
                (
                    "UpdateHostedZoneComment",
                    update_comment(&router, &zone_id, "a later comment").await,
                ),
            ] {
                let case = format!("{case} read by {reader}");
                assert_one_zone_features(&case, &reply, expected, row.expected_fallback());
            }
        }
    }
}

#[tokio::test]
async fn the_public_dns_fallback_status_is_reported_for_the_zones_the_feature_is_supported_for() {
    // The other half of the rule: public DNS fallback is "supported only for private hosted
    // zones" (`CreateHostedZone$EnablePublicDNSFallback`), so a single-zone projection
    // reports its status for a PRIVATE zone a request configured it on and for no public one,
    // whether or not the other feature of the container was configured on it — while the
    // ACCOUNT-WIDE listing reports the status every zone's state holds. What a single-zone
    // projection carries is the status of each feature the zone HAS: the accelerated-recovery
    // one on a public zone, the fallback one on a private zone the feature is configured on.
    let (router, engine) = router_with_store();
    let rows = zone_rows();
    let mut ids = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        let created = create_zone(
            &router,
            row.name,
            &format!("features-fallback-{index}"),
            row.extra,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );

        let zone_id = bare_zone_id(&created);
        // The feature is configured on the zones it is supported for, which is what gives
        // those zones a status of it to report.
        if row.private {
            turn_fallback_on(&engine, &zone_id);
        }
        // The status the rows of this table must report: the ON status for the private zones
        // the feature was just configured on, and none for a public one, which the feature is
        // not supported for.
        let want_fallback = row.private.then_some(PUBLIC_DNS_FALLBACK_ENABLED);
        // Configuring the one feature this API version can configure is what
        // moves the status the zone reports; it is refused for a
        // private zone, which the feature is not supported for.
        let configured = update_features(&router, &zone_id, true).await;
        assert_eq!(
            configured.status,
            if row.private { 400 } else { 200 },
            "case {:?}: expected {} from UpdateHostedZoneFeatures, got {} with body {}",
            row.case,
            if row.private { 400 } else { 200 },
            configured.status,
            configured.body
        );

        for (reader, reply) in [
            ("GetHostedZone", get_zone(&router, &zone_id).await),
            (
                "UpdateHostedZoneComment",
                update_comment(&router, &zone_id, "a later comment").await,
            ),
        ] {
            let case = format!("{} read by {reader}", row.case);
            for block in features_blocks(&reply.body) {
                let seen = fallback_status(block);
                assert_eq!(
                    seen.as_deref(),
                    want_fallback,
                    "case {case:?}: a single-zone projection reports \
                     {PUBLIC_DNS_FALLBACK_STATUS} {want_fallback:?}, got {seen:?}; body {}",
                    reply.body
                );
            }
            // The public zone was configured for the other feature, so it reports that one;
            // the private zone, which that feature is not supported for, reports none of it
            // — while the container itself is opened for either kind of zone.
            let blocks = features_of(&case, &reply, 1);
            assert_eq!(
                element_text(blocks[0], "AcceleratedRecoveryStatus").is_some(),
                !row.private,
                "case {case:?}: the accelerated-recovery status is reported for a public zone \
                 and for no private one; container {:?}",
                blocks[0]
            );
        }

        ids.push(zone_id);
    }

    // The ACCOUNT-WIDE listing reports the posture of every zone it projects, from that
    // zone's own state; the name-ordered listing answers with the same single-zone
    // projection the readers above do, so it reports the posture for the zones the feature
    // is supported for. Both project every zone of the account, so both open one container
    // per zone.
    for (case, uri) in [
        ("ListHostedZones", "/2013-04-01/hostedzone"),
        ("ListHostedZonesByName", "/2013-04-01/hostedzonesbyname"),
    ] {
        let listed = call(&router, "GET", uri, "").await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200, got {} with body {}",
            listed.status, listed.body
        );
        let projected = zone_features(case, &listed.body);
        assert_eq!(
            projected.len(),
            rows.len(),
            "case {case:?}: expected the {} created zones to be listed, got {}; body {}",
            rows.len(),
            projected.len(),
            listed.body
        );
        for (name, block) in &projected {
            let row = row_named(&rows, name);
            // Both listings project the same `HostedZone` the zone's own read does, so a row
            // reports the status that zone holds: the ON status for the private zones the
            // feature was configured on, and none for a public one.
            let expected = row.private.then_some(PUBLIC_DNS_FALLBACK_ENABLED);
            let seen = block.as_deref().and_then(fallback_status);
            assert_eq!(
                seen.as_deref(),
                expected,
                "case {case:?} / {:?}: expected {PUBLIC_DNS_FALLBACK_STATUS} {expected:?} for \
                 zone {name:?}, got {seen:?}; body {}",
                row.case,
                listed.body
            );
        }
    }

    // A zone whose OTHER feature was configured reports that feature's status and nothing
    // it was not asked about: reporting one feature never invents another.
    let public = ids
        .first()
        .expect("the table creates at least one zone")
        .clone();
    let (accelerated, body) = settled_status(&router, &public).await;
    assert!(
        accelerated.is_some(),
        "the configured zone must report an AcceleratedRecoveryStatus; body {body}"
    );
    let block = features_blocks(&body)
        .first()
        .copied()
        .unwrap_or_else(|| panic!("the read must carry a Features container; body {body}"))
        .to_string();
    let seen = fallback_status(&block);
    assert_eq!(
        seen, None,
        "a configured public zone's own read reports no fallback status, got {seen:?}; \
         body {body}"
    );
}

#[tokio::test]
async fn every_page_of_the_listing_pairs_each_zone_with_its_own_feature_statuses() {
    // The same rule where a client meets it on the account-wide listing, zone by
    // zone and page by page: each projected zone's Features container reports
    // THAT zone's feature statuses as child elements, so a zone holding a status
    // can never be reported as the empty container and no zone can be handed
    // another zone's statuses. The rows span the zones of the table (label
    // count, public or private, commented or not), the page sizes the listing is
    // walked with (unpaged, and pages shorter than, equal to and longer than the
    // remainder) and the feature states a listed zone can be in: a configured
    // accelerated recovery, a fallback status the feature applies to, and a zone
    // holding neither.
    let router = router();
    let rows = zone_rows();
    // What each zone holds — the expectation every page is checked against.
    let mut expected: Vec<Held> = Vec::new();
    // The zones whose features were configured, so the test can wait for the
    // setting to have settled before the listing is asserted on.
    let mut configured_ids: Vec<(&str, String)> = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        let created = create_zone(
            &router,
            row.name,
            &format!("features-listed-{index}"),
            row.extra,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        // Both recovery features of the container serve a zone answered on the
        // public internet, so the public rows are the ones configured here and
        // the ones with a fallback status, while the private rows hold neither:
        // the table then spans the feature states a listed zone can be in.
        let public = !row.extra.contains("<PrivateZone>true</PrivateZone>");
        if public {
            let reply = update_features(&router, &bare_zone_id(&created), true).await;
            assert_eq!(
                reply.status, 200,
                "case {:?}: expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
                row.case, reply.status, reply.body
            );
            configured_ids.push((row.case, bare_zone_id(&created)));
        }
        expected.push(Held {
            name: canonical_name(row.name),
            // The listing projects the same `HostedZone` the zone's own read does: the
            // fallback feature is a PRIVATE zone's, so the private rows report the status
            // they are in — off, nothing in this table turning it on — and the public rows
            // report none.
            fallback: (!public).then_some(PUBLIC_DNS_FALLBACK_DISABLED),
            accelerated: public.then_some(ACCELERATED_RECOVERY_ENABLED),
        });
    }

    // Looked for until each configured zone has settled, so what the listing
    // must report below is one fixed status rather than whatever the propagation
    // span happens to be showing on this host.
    for (case, zone_id) in &configured_ids {
        let (status, body) = settled_status(&router, zone_id).await;
        assert_eq!(
            status.as_deref(),
            Some(ACCELERATED_RECOVERY_ENABLED),
            "case {case:?}: the configured zone must reach {ACCELERATED_RECOVERY_ENABLED}, \
             got {status:?}; body {body}"
        );
    }

    for page_size in [None, Some(1), Some(2), Some(rows.len() + 1)] {
        let case = match page_size {
            Some(size) => format!("the listing walked with maxitems={size}"),
            None => "the unpaged listing".to_string(),
        };
        let mut walked: Vec<(String, Option<String>)> = Vec::new();
        let mut marker: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut query = String::new();
            if let Some(size) = page_size {
                query.push_str(&format!("?maxitems={size}"));
            }
            if let Some(resume) = &marker {
                query.push(if query.is_empty() { '?' } else { '&' });
                query.push_str(&format!("marker={resume}"));
            }
            let page = call(
                &router,
                "GET",
                &format!("/2013-04-01/hostedzone{query}"),
                "",
            )
            .await;
            assert_eq!(
                page.status, 200,
                "case {case:?}: expected 200, got {} with body {}",
                page.status, page.body
            );
            let on_page = zone_features(&case, &page.body);
            assert!(
                page_size.is_none_or(|size| on_page.len() <= size),
                "case {case:?}: a page held {} zone(s); body {}",
                on_page.len(),
                page.body
            );
            for (name, block) in &on_page {
                let held = expected
                    .iter()
                    .find(|held| &held.name == name)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: the listing reported a zone {name:?} nothing \
                             created; body {}",
                            page.body
                        )
                    });
                assert_zone_features(&case, held, block.as_deref());
            }
            walked.extend(on_page);
            pages += 1;
            assert!(
                pages <= rows.len() + 2,
                "case {case:?}: paging did not terminate after {pages} page(s)"
            );
            if page.first("IsTruncated") != Some("true") {
                break;
            }
            marker = Some(
                page.first("NextMarker")
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: a truncated page must carry a NextMarker; body {}",
                            page.body
                        )
                    })
                    .to_string(),
            );
        }

        // Every zone of the account is reported exactly once, each with its own
        // statuses: paging neither drops a zone nor the statuses it holds.
        let mut reported: Vec<&str> = walked.iter().map(|(name, _)| name.as_str()).collect();
        reported.sort_unstable();
        let mut wanted: Vec<&str> = expected.iter().map(|held| held.name.as_str()).collect();
        wanted.sort_unstable();
        assert_eq!(
            reported, wanted,
            "case {case:?}: paging must report every zone of the account exactly once"
        );
    }
}

// ---------------------------------------------------------------------------
// The statuses every SELECTION of the listing reports
// ---------------------------------------------------------------------------

/// The one value `HostedZoneType` declares, from
/// `smithy_query(query="shape", shape="com.amazonaws.route53#HostedZoneType")`:
/// the `hostedzonetype` filter narrows the listing to the account's PRIVATE
/// zones.
const PRIVATE_HOSTED_ZONE: &str = "PrivateHostedZone";

/// One zone the selection test seeds, and what the listing has to report for it:
/// the name it is listed under, the `config` block it was created with and
/// whether it is private — which decides which selections carry it.
struct SelectedZone {
    case: &'static str,
    name: &'static str,
    config: String,
    private: bool,
    /// Whether the zone was created in the reusable delegation set the test
    /// made, which is what the `delegationsetid` selection narrows to.
    in_set: bool,
}

impl SelectedZone {
    /// What this zone's own `Features` container must report wherever the
    /// listing projects it: NO accelerated-recovery status, nothing having configured that
    /// feature on any of these zones, and the OFF fallback
    /// status on the private one, which HAS that feature and nothing turned it on for.
    fn held(&self) -> Held {
        Held {
            name: canonical_name(self.name),
            fallback: self.private.then_some(PUBLIC_DNS_FALLBACK_DISABLED),
            accelerated: None,
        }
    }
}

/// Assert one selection of the listing reports exactly `expected` (by zone name)
/// and pairs each reported zone with ITS OWN feature statuses.
async fn assert_selection_reports(
    router: &MultiServiceRouter,
    case: &str,
    query: &str,
    expected: &[&SelectedZone],
) {
    let listed = call(router, "GET", &format!("/2013-04-01/hostedzone{query}"), "").await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected 200 from ListHostedZones{query}, got {} with body {}",
        listed.status, listed.body
    );
    let reported = zone_features(case, &listed.body);
    let mut names: Vec<&str> = reported.iter().map(|(name, _)| name.as_str()).collect();
    names.sort_unstable();
    let wanted: Vec<String> = expected.iter().map(|zone| canonical_name(zone.name)).collect();
    let mut wanted_names: Vec<&str> = wanted.iter().map(String::as_str).collect();
    wanted_names.sort_unstable();
    assert_eq!(
        names, wanted_names,
        "case {case:?}: expected the selection to report {wanted_names:?}, got {names:?}; body {}",
        listed.body
    );
    for (name, block) in &reported {
        let zone = expected
            .iter()
            .find(|zone| &canonical_name(zone.name) == name)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the selection reported a zone {name:?} it was not asked \
                     for; body {}",
                    listed.body
                )
            });
        assert_zone_features(&format!("{case} / {}", zone.case), &zone.held(), block.as_deref());
    }
}

#[tokio::test]
async fn every_selection_of_the_zone_listing_pairs_each_zone_with_its_feature_statuses() {
    // The listing's rule holds for every SELECTION of it, not only for the
    // unnarrowed read: each row is projected from the zone it names, so whichever
    // zones a request selects, each of them carries its own statuses as children
    // of its `Features` container. The selections below are the ones the model
    // binds — the whole listing, the `hostedzonetype` filter, the
    // `delegationsetid` filter and a page resumed at a `marker` — over zones
    // differing in label count, in public/private, in whether they carry a
    // comment and in whether they were created in a reusable delegation set.
    let router = router();
    let created_set = create_set(&router, "features-selection-set", None).await;
    assert_eq!(
        created_set.status, 201,
        "seeding the delegation set: expected 201, got {} with body {}",
        created_set.status, created_set.body
    );
    let set_id = bare_set_id(&set_of(&created_set, "the delegation set").id).to_string();

    let zones = [
        SelectedZone {
            case: "a public zone created in the reusable delegation set",
            name: "selected-in-set.example.com",
            config: delegation_set_element(&set_id),
            private: false,
            in_set: true,
        },
        SelectedZone {
            case: "a three-label public zone with a comment, outside the set",
            name: "zone.sub.selected.example.net",
            config: "<HostedZoneConfig><Comment>selected</Comment></HostedZoneConfig>".to_string(),
            private: false,
            in_set: false,
        },
        SelectedZone {
            case: "a private zone with one VPC",
            name: "selected-private.example.com",
            config: "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>\
                     <VPC><VPCRegion>us-east-1</VPCRegion><VPCId>vpc-1a2b3c4d</VPCId></VPC>"
                .to_string(),
            private: true,
            in_set: false,
        },
    ];
    for (index, zone) in zones.iter().enumerate() {
        let created = create_zone(
            &router,
            zone.name,
            &format!("features-selection-{index}"),
            &zone.config,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            zone.case, created.status, created.body
        );
    }

    let all: Vec<&SelectedZone> = zones.iter().collect();
    let private: Vec<&SelectedZone> = zones.iter().filter(|zone| zone.private).collect();
    let in_set: Vec<&SelectedZone> = zones.iter().filter(|zone| zone.in_set).collect();
    for (case, query, expected) in [
        ("the whole listing", String::new(), all.clone()),
        (
            "the private-zone selection",
            format!("?hostedzonetype={PRIVATE_HOSTED_ZONE}"),
            private,
        ),
        (
            "the delegation-set selection",
            format!("?delegationsetid={set_id}"),
            in_set,
        ),
    ] {
        assert_selection_reports(&router, case, &query, &expected).await;
    }

    // A page RESUMED at a marker is a selection too: the zone the first page
    // reports and the zones behind the marker each carry their own statuses, and
    // the two pages together are the whole listing. The expectation comes from
    // the UNNARROWED listing's own order, which the zones are stored in, rather
    // than from the page under test.
    let whole = call(&router, "GET", "/2013-04-01/hostedzone", "").await;
    assert_eq!(
        whole.status, 200,
        "case \"the listing order\": expected 200, got {} with body {}",
        whole.status, whole.body
    );
    let order: Vec<String> = zone_features("the listing order", &whole.body)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        order.len(),
        zones.len(),
        "case \"the listing order\": expected the {} seeded zones, got {order:?}; body {}",
        zones.len(),
        whole.body
    );
    let zone_named = |name: &str| -> &SelectedZone {
        all.iter()
            .copied()
            .find(|zone| canonical_name(zone.name) == name)
            .unwrap_or_else(|| panic!("the listing reported a zone {name:?} nothing created"))
    };
    let on_first = vec![zone_named(&order[0])];
    let resumed: Vec<&SelectedZone> = order[1..].iter().map(|name| zone_named(name)).collect();

    let first = call(&router, "GET", "/2013-04-01/hostedzone?maxitems=1", "").await;
    assert_eq!(
        first.status, 200,
        "case \"the first page\": expected 200, got {} with body {}",
        first.status, first.body
    );
    let marker = first
        .first("NextMarker")
        .unwrap_or_else(|| {
            panic!(
                "case \"the first page\": a listing of {} zones served one at a time must carry \
                 a NextMarker; body {}",
                zones.len(),
                first.body
            )
        })
        .to_string();
    assert_selection_reports(&router, "the first page", "?maxitems=1", &on_first).await;
    assert_selection_reports(
        &router,
        "the page resumed at the marker",
        &format!("?marker={marker}"),
        &resumed,
    )
    .await;
}

// ---------------------------------------------------------------------------
// The fallback POSTURE the account-wide listing reports for each zone
// ---------------------------------------------------------------------------

/// A router with just this service mounted, handing back the shared engine it
/// was built on.
///
/// The posture table below has to seed a zone the fallback feature is turned ON
/// for, which is a state no operation this API version models reaches, so that
/// zone's state is written into the store the router serves from — the way the
/// sibling suites seed another service's inventory.
fn router_with_store() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // The account holds the VPCs the private rows name, exactly as the plain
    // harness does: Route 53 resolves the VPC a private-zone create names
    // against the account's own Amazon EC2 inventory.
    crate::hosted_zone_records::hold_vpcs(&engine, crate::hosted_zone_records::FIXTURE_VPCS);
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// Turn public DNS fallback ON for one zone of the store, as whatever enables
/// the feature leaves it.
fn turn_fallback_on(engine: &engine::InMemoryEngine, zone_id: &str) {
    let state = service_com_amazonaws_route53_awsdnsv20130401::state::service_state(engine)
        .expect("the shared engine must carry the Route 53 store");
    let mut store = state.lock();
    let zone = store
        .zones
        .get_mut(zone_id)
        .unwrap_or_else(|| panic!("the store must hold the zone {zone_id:?} the create minted"));
    zone.public_dns_fallback = Some(true);
}

/// One zone of the posture table: how it is created, whether it is private,
/// whether the fallback feature is turned ON in the zone's own state, and
/// whether the OTHER feature of the container is configured on it.
struct PostureRow {
    case: &'static str,
    name: &'static str,
    /// The `HostedZoneConfig` (and, for a private zone, `VPC`) block sent.
    extra: &'static str,
    /// Whether the zone is PRIVATE: "visible only in the VPCs that you specify"
    /// (`HostedZoneConfig$PrivateZone`), which is what decides whether the
    /// feature can be turned on for it at all.
    private: bool,
    /// Whether public DNS fallback is turned ON in the zone's stored state.
    fallback_on: bool,
    /// Whether an accepted `UpdateHostedZoneFeatures` configures accelerated
    /// recovery on the zone, so the row spans a container carrying one status
    /// and a container carrying two.
    configure: bool,
}

impl PostureRow {
    /// The public-DNS fallback status the listing must report for this zone: what
    /// the zone's own read reports for it, the listing projecting the same
    /// `HostedZone` ([`PostureRow::read_fallback`]).
    fn listed_fallback(&self) -> Option<&'static str> {
        self.read_fallback()
    }

    /// The public-DNS fallback status a read of this zone must
    /// report: the status a PRIVATE zone is in — the zones the feature is "supported only
    /// for" — which is on where a request turned it on and off where none did, and NOTHING
    /// for a public zone, which has no status of the feature at all.
    fn read_fallback(&self) -> Option<&'static str> {
        if !self.private {
            return None;
        }
        Some(if self.fallback_on {
            PUBLIC_DNS_FALLBACK_ENABLED
        } else {
            PUBLIC_DNS_FALLBACK_DISABLED
        })
    }

    /// The `AcceleratedRecoveryStatus` a SINGLE-ZONE read of this zone must report: the
    /// settled ON status for a zone an accepted update configured, and NOTHING for a zone
    /// holding no setting of the feature — a public one no update has configured as much as a
    /// private one, which the feature cannot be configured on at all.
    fn read_accelerated(&self) -> Option<&'static str> {
        if self.private || !self.configure {
            return None;
        }
        Some(ACCELERATED_RECOVERY_ENABLED)
    }
}

/// The zones the posture table spans: public and private, one to three labels,
/// with and without a comment, with the fallback feature on and off, and with
/// the other feature of the container configured and not.
fn posture_rows() -> [PostureRow; 6] {
    [
        PostureRow {
            case: "a public zone nothing configured",
            name: "posture-plain.example.com",
            extra: "",
            private: false,
            fallback_on: false,
            configure: false,
        },
        PostureRow {
            case: "a three-label public zone with a comment",
            name: "zone.sub.posture.example.net",
            extra: "<HostedZoneConfig><Comment>posture</Comment></HostedZoneConfig>",
            private: false,
            fallback_on: false,
            configure: false,
        },
        PostureRow {
            case: "a public zone the fallback feature is turned on for",
            name: "posture-on.example.org",
            extra: "",
            private: false,
            fallback_on: true,
            configure: false,
        },
        PostureRow {
            case: "a public zone configured for accelerated recovery too",
            name: "posture-configured.example.com",
            extra: "",
            private: false,
            fallback_on: false,
            configure: true,
        },
        PostureRow {
            case: "a public zone with both features on",
            name: "posture-both.example.co.uk",
            extra: "",
            private: false,
            fallback_on: true,
            configure: true,
        },
        PostureRow {
            case: "a private zone nothing turned the feature on for",
            name: "posture-private.example.com",
            extra: "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>\
                    <VPC><VPCRegion>us-east-1</VPCRegion><VPCId>vpc-1a2b3c4d</VPCId></VPC>",
            private: true,
            fallback_on: false,
            configure: false,
        },
    ]
}

#[tokio::test]
async fn the_zone_listing_reports_each_zones_own_fallback_posture() {
    // The rule this test exists for: the account-wide hosted-zone listing
    // reports, inside each projected zone's `Features` container, the public-DNS
    // fallback posture THAT zone's own state holds — the off status while
    // nothing has turned the feature on for it — so no listed zone is projected
    // with an empty container or with another zone's posture. The rows span the
    // zones (public and private, one to three labels, commented or not), the
    // posture each one's state holds (on and off) and whether the container also
    // carries the other feature's status; every page size the listing is walked
    // with is asserted, because a row is projected per page.
    let (router, engine) = router_with_store();
    let rows = posture_rows();
    // What each zone must report, and the zones to wait for before asserting.
    let mut expected: Vec<Held> = Vec::new();
    let mut ids: Vec<(&str, String)> = Vec::new();
    let mut configured: Vec<(&str, String)> = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        let created = create_zone(&router, row.name, &format!("posture-{index}"), row.extra).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);
        if row.fallback_on {
            turn_fallback_on(&engine, &zone_id);
        }
        if row.configure {
            let reply = update_features(&router, &zone_id, true).await;
            assert_eq!(
                reply.status, 200,
                "case {:?}: expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
                row.case, reply.status, reply.body
            );
            configured.push((row.case, zone_id.clone()));
        }
        expected.push(Held {
            name: canonical_name(row.name),
            fallback: row.listed_fallback(),
            accelerated: row.read_accelerated(),
        });
        ids.push((row.case, zone_id));
    }

    // Looked for until each configured zone has settled, so the status the
    // listing must report below is one fixed value rather than whatever the
    // propagation span happens to be showing on this host.
    for (case, zone_id) in &configured {
        let (status, body) = poll_until_status(&router, zone_id, ACCELERATED_RECOVERY_ENABLED).await;
        assert_eq!(
            status.as_deref(),
            Some(ACCELERATED_RECOVERY_ENABLED),
            "case {case:?}: the configured zone must reach {ACCELERATED_RECOVERY_ENABLED}, \
             got {status:?}; body {body}"
        );
    }

    for page_size in [None, Some(1), Some(2), Some(rows.len() + 1)] {
        let case = match page_size {
            Some(size) => format!("the listing walked with maxitems={size}"),
            None => "the unpaged listing".to_string(),
        };
        let mut reported: Vec<String> = Vec::new();
        let mut marker: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut query = String::new();
            if let Some(size) = page_size {
                query.push_str(&format!("?maxitems={size}"));
            }
            if let Some(resume) = &marker {
                query.push(if query.is_empty() { '?' } else { '&' });
                query.push_str(&format!("marker={resume}"));
            }
            let page = call(&router, "GET", &format!("/2013-04-01/hostedzone{query}"), "").await;
            assert_eq!(
                page.status, 200,
                "case {case:?}: expected 200, got {} with body {}",
                page.status, page.body
            );
            for (name, block) in zone_features(&case, &page.body) {
                let held = expected
                    .iter()
                    .find(|held| held.name == name)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: the listing reported a zone {name:?} nothing \
                             created; body {}",
                            page.body
                        )
                    });
                assert_zone_features(&case, held, block.as_deref());
                reported.push(name);
            }
            pages += 1;
            assert!(
                pages <= rows.len() + 2,
                "case {case:?}: paging did not terminate after {pages} page(s)"
            );
            if page.first("IsTruncated") != Some("true") {
                break;
            }
            marker = Some(
                page.first("NextMarker")
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: a truncated page must carry a NextMarker; body {}",
                            page.body
                        )
                    })
                    .to_string(),
            );
        }
        reported.sort_unstable();
        let mut wanted: Vec<String> = expected.iter().map(|held| held.name.clone()).collect();
        wanted.sort_unstable();
        assert_eq!(
            reported, wanted,
            "case {case:?}: paging must report every zone of the account exactly once"
        );
    }

    // The listing's rows and the zone's OWN read are projections of the same zone: the
    // listing reports the posture the zone is in for the fallback feature, the read reports
    // the status of each feature the zone's KIND has — the recovery feature on a public
    // zone, the fallback one on a private zone.
    for ((case, zone_id), row) in ids.iter().zip(rows.iter()) {
        let read = get_zone(&router, zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected 200 from GetHostedZone, got {} with body {}",
            read.status, read.body
        );
        let seen = features_blocks(&read.body)
            .first()
            .and_then(|block| fallback_status(block));
        assert_eq!(
            seen.as_deref(),
            row.read_fallback(),
            "case {case:?}: the single-zone read must report {:?} for \
             {PUBLIC_DNS_FALLBACK_STATUS}, got {seen:?}; body {}",
            row.read_fallback(),
            read.body
        );
        assert_one_zone_features(case, &read, row.read_accelerated(), row.read_fallback());
    }
}

// ---------------------------------------------------------------------------
// The listing's container as an INVARIANT over drawn accounts
// ---------------------------------------------------------------------------

/// The seed the drawn zones below — how many, their names and which hold the
/// feature on — are drawn from.
///
/// Fixed, and named in every case label, so a drawn account that fails is
/// reproduced by re-running this suite rather than guessed at. Nothing of the
/// draw leaves the process.
const DRAWN_ZONE_SEED: u64 = 0x3ab7_5e19_c204_8d6f;

/// How many accounts are drawn: a bounded count, so this test stays as quick as
/// the tables beside it.
const ACCOUNTS_DRAWN: usize = 6;

/// The most zones a drawn account holds. Small on purpose: the invariant is about
/// each container being read off the zone it is serialised inside, which a
/// handful of zones already exercises.
const MOST_ZONES_HELD: usize = 4;

/// Draw a zone name of one to three drawn labels under a fixed parent, each label
/// of the letters and digits a DNS label admits.
///
/// `index` keeps the names of ONE account apart, so each listed zone pairs with
/// exactly one drawn zone; the drawn half spans the label count and the label
/// lengths a zone name is built from.
fn drawn_zone_name(rng: &mut StdRng, index: usize) -> String {
    const CHARACTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let labels: Vec<String> = (0..rng.random_range(1..=3usize))
        .map(|_| {
            (0..rng.random_range(1..=12usize))
                .map(|_| char::from(CHARACTERS[rng.random_range(0..CHARACTERS.len())]))
                .collect()
        })
        .collect();
    format!("z{index}-{}.example.com", labels.join("."))
}

#[tokio::test]
async fn the_listing_pairs_every_drawn_zone_with_its_own_fallback_posture() {
    // The same rule as the tables above, as an INVARIANT over drawn accounts:
    // whatever zones an account holds, the account-wide listing projects each of
    // them with a `Features` container that is a STRUCTURE carrying THAT zone's
    // own statuses — the fallback posture of a zone whose kind has that feature,
    // off for a zone nothing has turned it on for — so neither an empty container
    // nor another zone's posture can pass. How many zones the account holds, each
    // name's label count and label lengths, whether a zone is private, and which
    // zones hold the feature on, are all drawn.
    let mut rng = StdRng::seed_from_u64(DRAWN_ZONE_SEED);
    for draw in 0..ACCOUNTS_DRAWN {
        let (router, engine) = router_with_store();
        let zones = rng.random_range(1..=MOST_ZONES_HELD);
        let case = format!("the {zones} drawn zone(s) of draw {draw} (seed {DRAWN_ZONE_SEED:#x})");
        let mut expected: Vec<Held> = Vec::new();
        for index in 0..zones {
            let name = drawn_zone_name(&mut rng, index);
            // The KIND of zone is drawn, because which features a zone has at all follows
            // from it: the fallback feature is a private zone's, the recovery one a public
            // zone's.
            let private = rng.random_bool(0.5);
            let extra = if private {
                "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>\
                 <VPC><VPCRegion>us-east-1</VPCRegion><VPCId>vpc-1a2b3c4d</VPCId></VPC>"
            } else {
                ""
            };
            let created =
                create_zone(&router, &name, &format!("drawn-{draw}-{index}"), extra).await;
            assert_eq!(
                created.status, 201,
                "case {case:?}: expected 201 from CreateHostedZone for {name:?}, got {} with \
                 body {}",
                created.status, created.body
            );
            // Whether the feature is on for this zone is drawn too, so the status
            // the listing reports has to be read off the zone rather than
            // answered as one constant for every row.
            let fallback_on = rng.random_bool(0.5);
            if fallback_on {
                turn_fallback_on(&engine, &bare_zone_id(&created));
            }
            expected.push(Held {
                name: canonical_name(&name),
                // The fallback feature is a PRIVATE zone's, so every drawn private zone
                // reports the status it is in — on where the draw turned it on, off where it
                // did not — and no public one reports any.
                fallback: private.then_some(if fallback_on {
                    PUBLIC_DNS_FALLBACK_ENABLED
                } else {
                    PUBLIC_DNS_FALLBACK_DISABLED
                }),
                // Nothing configures accelerated recovery on a drawn zone, so no drawn zone
                // holds a setting of it and none reports a status of it at all.
                accelerated: None,
            });
        }

        let listed = call(&router, "GET", "/2013-04-01/hostedzone", "").await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200 from ListHostedZones, got {} with body {}",
            listed.status, listed.body
        );
        let reported = zone_features(&case, &listed.body);
        assert_eq!(
            reported.len(),
            expected.len(),
            "case {case:?}: the listing must project the {} zone(s) the account holds, got {} \
             of them; body {}",
            expected.len(),
            reported.len(),
            listed.body
        );
        for (name, block) in &reported {
            let held = expected
                .iter()
                .find(|held| &held.name == name)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the listing reported a zone {name:?} nothing created; \
                         body {}",
                        listed.body
                    )
                });
            assert_zone_features(&case, held, block.as_deref());
        }
    }
}

// ---------------------------------------------------------------------------
// The listed container as a STRICT structure reader takes it apart
// ---------------------------------------------------------------------------

/// One `Features` container as an XML reader sees it.
///
/// A container a client deserialises against the modelled STRUCTURE is child
/// elements and nothing else: an element carrying text of its own deserialises as
/// a string, which is the shape a strict reader refuses where a structure is
/// declared. Both halves are kept, so the two are told apart by what was read
/// rather than by looking at the body's text.
#[derive(Debug, Default)]
struct ReadFeatures {
    /// The `(member, value)` of every element the container opens that carries a VALUE of
    /// its own, in document order — the flat members as the reader met them.
    members: Vec<(String, String)>,
    /// How many elements the container opens directly, whatever shape they are: a member
    /// carrying a value and a member that is itself a structure (the Change History feature,
    /// the guardrail set) both count, so a container is told from the EMPTY element by what
    /// the reader opened inside it rather than by which members carry text.
    children: usize,
    /// The text the container carries OUTSIDE those elements, whitespace
    /// trimmed: empty for a structure, and the whole value for a container
    /// serialised as a text node.
    own_text: String,
}

impl ReadFeatures {
    /// The value this container reports for one member, and `None` for a member
    /// it does not carry.
    fn member(&self, member: &str) -> Option<&str> {
        self.members
            .iter()
            .find(|(name, _)| name == member)
            .map(|(_, value)| value.as_str())
    }
}

/// The local name of an element the reader opened or closed.
fn local_name(name: quick_xml::name::LocalName<'_>) -> String {
    String::from_utf8_lossy(name.as_ref()).into_owned()
}

/// Every hosted zone a restXml body projects, as `(Name, its Features
/// container)` — `None` for a zone that opens no container at all.
///
/// Read with the maintained XML reader this crate reads restXml with, one event
/// at a time, rather than by looking at the body's text: what this test asks is
/// what a STRICT structure deserialiser makes of the container, so the container
/// is taken apart by a reader and each member is placed by where the reader met
/// it in the document.
fn read_listed_zones(case: &str, body: &str) -> Vec<(String, Option<ReadFeatures>)> {
    let mut reader = Reader::from_str(body);
    // The elements open at this point of the document, outermost first, so a
    // member is attributed to the container it sits INSIDE.
    let mut path: Vec<String> = Vec::new();
    let mut zones: Vec<(String, Option<ReadFeatures>)> = Vec::new();
    // The zone being read: the `Name` it is reported under and its container.
    let mut zone: Option<(Option<String>, Option<ReadFeatures>)> = None;
    loop {
        // The text the reader just read, whichever way the document spells it;
        // every other event moves the place the next text belongs to.
        let value = match reader.read_event() {
            Ok(Event::Start(start)) => {
                let name = local_name(start.local_name());
                if name == "HostedZone" {
                    zone = Some((None, None));
                } else if name == "Features" {
                    if let Some((_, features)) = zone.as_mut() {
                        *features = Some(ReadFeatures::default());
                    }
                } else if path.last().is_some_and(|open| open == "Features") {
                    if let Some((_, Some(features))) = zone.as_mut() {
                        features.children += 1;
                    }
                }
                path.push(name);
                continue;
            }
            // A self-closed element carries no text: `<Features/>` is the empty
            // container, and a self-closed member is a member with no value.
            Ok(Event::Empty(empty)) => {
                let name = local_name(empty.local_name());
                if name == "Features" {
                    if let Some((_, features)) = zone.as_mut() {
                        *features = Some(ReadFeatures::default());
                    }
                } else if path.last().is_some_and(|open| open == "Features") {
                    if let Some((_, Some(features))) = zone.as_mut() {
                        features.children += 1;
                        features.members.push((name, String::new()));
                    }
                }
                continue;
            }
            Ok(Event::Text(text)) => text
                .xml10_content()
                .ok()
                .and_then(|decoded| {
                    quick_xml::escape::unescape(&decoded)
                        .ok()
                        .map(|value| value.trim().to_string())
                })
                .unwrap_or_default(),
            // Text may be spelled as a CDATA section, whose content is the value
            // VERBATIM, so it is taken unescaped — and taken at all, because a
            // container carrying its text that way is still a container carrying
            // text of its own.
            Ok(Event::CData(cdata)) => std::str::from_utf8(cdata.as_ref())
                .map(|text| text.trim().to_string())
                .unwrap_or_default(),
            Ok(Event::End(end)) => {
                path.pop();
                if local_name(end.local_name()) == "HostedZone" {
                    let (name, features) = zone.take().unwrap_or_else(|| {
                        panic!("case {case:?}: a HostedZone ended that never opened; body {body}")
                    });
                    let name = name.unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: every projected hosted zone carries its Name; \
                             body {body}"
                        )
                    });
                    zones.push((name, features));
                }
                continue;
            }
            Ok(Event::Eof) => break,
            Err(error) => panic!(
                "case {case:?}: the listing must be XML a reader can read, got {error}; body {body}"
            ),
            _ => continue,
        };
        if value.is_empty() {
            continue;
        }
        let Some((zone_name, features)) = zone.as_mut() else {
            continue;
        };
        let inside = path.last().map(String::as_str);
        let parent = path.len().checked_sub(2).map(|at| path[at].as_str());
        match (parent, inside) {
            (Some("HostedZone"), Some("Name")) => *zone_name = Some(value),
            (Some("Features"), Some(member)) => {
                if let Some(features) = features.as_mut() {
                    features.members.push((member.to_string(), value));
                }
            }
            (_, Some("Features")) => {
                if let Some(features) = features.as_mut() {
                    features.own_text.push_str(&value);
                }
            }
            _ => {}
        }
    }
    zones
}

/// Assert one listed zone's container is the modelled STRUCTURE carrying that
/// zone's own statuses: `fallback` for the public-DNS fallback status of a zone
/// whose kind has that feature, `accelerated` for the other feature's status where the zone
/// holds one, each as a child element with a value, and no text of the
/// container's own — the shape the type of the member requires.
fn assert_read_structure(
    case: &str,
    name: &str,
    read: Option<&ReadFeatures>,
    fallback: Option<&str>,
    accelerated: Option<&str>,
) {
    let read = read.unwrap_or_else(|| {
        panic!("case {case:?}: zone {name:?} is projected with its Features container")
    });
    assert!(
        read.own_text.is_empty(),
        "case {case:?}: zone {name:?}: Features targets a structure, so the container carries no \
         text of its own, got {:?}",
        read.own_text
    );
    assert!(
        read.children > 0,
        "case {case:?}: zone {name:?}: the container carries the statuses the zone holds as \
         child elements, and every zone holds at least the features of its kind, got {} child \
         element(s) for fallback {fallback:?} and accelerated recovery {accelerated:?}",
        read.children
    );
    for (member, value) in &read.members {
        assert!(
            FEATURES_MEMBERS.contains(&member.as_str()),
            "case {case:?}: zone {name:?}: {member:?} is not a HostedZoneFeatures member; \
             container {:?}",
            read.members
        );
        assert!(
            !value.is_empty(),
            "case {case:?}: zone {name:?}: member {member:?} must carry the status it reports, \
             got an empty value; container {:?}",
            read.members
        );
    }
    let reported = read.member(PUBLIC_DNS_FALLBACK_STATUS);
    assert_eq!(
        reported,
        fallback,
        "case {case:?}: zone {name:?}: expected {PUBLIC_DNS_FALLBACK_STATUS} {fallback:?}, got \
         {reported:?}; container {:?}",
        read.members
    );
    let reported = read.member("AcceleratedRecoveryStatus");
    assert_eq!(
        reported,
        accelerated,
        "case {case:?}: zone {name:?}: expected AcceleratedRecoveryStatus {accelerated:?}, got \
         {reported:?}; container {:?}",
        read.members
    );
    // One status per member: a container that opened a member twice reports two
    // statuses for one feature.
    let mut seen: Vec<&str> = read.members.iter().map(|(name, _)| name.as_str()).collect();
    let opened = seen.len();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(
        seen.len(),
        opened,
        "case {case:?}: zone {name:?}: each member is reported once, got {:?}",
        read.members
    );
}

/// How many zones the accounts below hold: the single zone of an account with
/// one, the two the recorded listing of this rule carried, and every row of the
/// posture table at once.
const ACCOUNT_SIZES: [usize; 3] = [1, 2, 6];

#[tokio::test]
async fn every_listed_zones_features_container_reads_back_as_a_structure() {
    // The rule as the CLIENT's deserialiser meets it: `HostedZone$Features`
    // targets a structure, so each zone the account-wide listing projects
    // carries it as child elements holding THAT zone's own feature statuses —
    // never as a container with text of its own, which is what an empty element
    // deserialises as, and never as a member whose value came from another zone.
    // The rows span the zones of the posture table (public and private, one to
    // three labels, commented or not, the fallback feature on and off, the other
    // feature configured and not) and the accounts span how many zones are
    // listed at once, the two-zone listing the rule was recorded on among them.
    for zones_held in ACCOUNT_SIZES {
        let rows = posture_rows();
        let rows = &rows[..zones_held.min(rows.len())];
        let case = format!("an account holding {} zone(s)", rows.len());
        let (router, engine) = router_with_store();
        // What each zone's own container must report.
        let mut expected: Vec<(String, Option<&'static str>, Option<&'static str>)> = Vec::new();
        let mut configured: Vec<(&str, String)> = Vec::new();

        for (index, row) in rows.iter().enumerate() {
            let created =
                create_zone(&router, row.name, &format!("read-back-{index}"), row.extra).await;
            assert_eq!(
                created.status, 201,
                "case {case:?} / {:?}: expected 201 from CreateHostedZone, got {} with body {}",
                row.case, created.status, created.body
            );
            let zone_id = bare_zone_id(&created);
            if row.fallback_on {
                turn_fallback_on(&engine, &zone_id);
            }
            if row.configure {
                let reply = update_features(&router, &zone_id, true).await;
                assert_eq!(
                    reply.status, 200,
                    "case {case:?} / {:?}: expected 200 from UpdateHostedZoneFeatures, got {} \
                     with body {}",
                    row.case, reply.status, reply.body
                );
                configured.push((row.case, zone_id));
            }
            expected.push((
                canonical_name(row.name),
                row.read_accelerated(),
                row.listed_fallback(),
            ));
        }

        // Looked for until each configured zone has settled, so the status the
        // listing must report is one fixed value rather than whatever the
        // propagation span happens to be showing on this host.
        for (configured_case, zone_id) in &configured {
            let (status, body) =
                poll_until_status(&router, zone_id, ACCELERATED_RECOVERY_ENABLED).await;
            assert_eq!(
                status.as_deref(),
                Some(ACCELERATED_RECOVERY_ENABLED),
                "case {case:?} / {configured_case:?}: the configured zone must reach \
                 {ACCELERATED_RECOVERY_ENABLED}, got {status:?}; body {body}"
            );
        }

        let listed = call(&router, "GET", "/2013-04-01/hostedzone", "").await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200 from ListHostedZones, got {} with body {}",
            listed.status, listed.body
        );
        let read = read_listed_zones(&case, &listed.body);
        let mut names: Vec<&str> = read.iter().map(|(name, _)| name.as_str()).collect();
        names.sort_unstable();
        let mut wanted: Vec<&str> = expected.iter().map(|(name, _, _)| name.as_str()).collect();
        wanted.sort_unstable();
        assert_eq!(
            names, wanted,
            "case {case:?}: expected the listing to project {wanted:?}, got {names:?}; body {}",
            listed.body
        );
        for (name, features) in &read {
            let (_, accelerated, fallback) = expected
                .iter()
                .find(|(zone_name, _, _)| zone_name == name)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the listing reported a zone {name:?} nothing created; \
                         body {}",
                        listed.body
                    )
                });
            assert_read_structure(&case, name, features.as_ref(), *fallback, *accelerated);
        }
    }
}

// ---------------------------------------------------------------------------
// The per-guardrail set the container carries
// ---------------------------------------------------------------------------

/// The change guardrails Route 53 defines, in the order it reports them in.
///
/// Written out here rather than taken from the service's own catalog
/// (`service_com_amazonaws_route53_awsdnsv20130401::state::CHANGE_GUARDRAILS`), so this
/// suite pins the names and the ORDER instead of agreeing with whatever the service
/// holds. Source: the `ChangeGuardrails` container Route 53 answers a hosted-zone
/// projection with, whose entries are the values documented for `ChangeGuardrail$Name`
/// (`smithy_query(query="doc", shape="ChangeGuardrail", member="Name")`); the set is not
/// in the model, which declares no `ChangeGuardrails` member or shape at all.
///
/// `pub(crate)` so the sibling suite whose subject is the per-zone POSTURE of these
/// guardrails pins the same names in the same order rather than growing a second copy.
pub(crate) const PUBLISHED_GUARDRAILS: [&str; 6] = [
    "NS_OCCLUSION_CHECK",
    "NS_DELEGATION_AUTHORITY_CHECK",
    "NS_FORMAT_CHECK",
    "ALIAS_TARGET_CHECK",
    "ACTIVE_RECORD_CHECK",
    "ACTIVE_DELEGATION_CHECK",
];

/// The guardrails Route 53 MANAGES for every hosted zone they apply to, which no request may
/// turn on or off — the ones every tier INCLUDES, so a zone whose create named no guardrail
/// list reports them on from its first moment.
///
/// Pinned here rather than taken from the service's own set, for the same reason
/// [`PUBLISHED_GUARDRAILS`] is. Source: the `ChangeGuardrails` container Route 53 answers a
/// newly created zone's projection with, which reports these two `ENABLED` on a zone whose
/// create named no guardrail at all, together with the refusal Route 53 answers a request
/// naming either with ("... is managed by Route 53 and cannot be enabled or disabled for a
/// hosted zone"); `ChangeGuardrail$Name`
/// (`smithy_query(query="doc", shape="ChangeGuardrail", member="Name")`) describes both as
/// checks over Route 53's own name servers.
///
/// `pub(crate)` so the sibling guardrail suites expect the same two entries.
pub(crate) const ALWAYS_ON_GUARDRAILS: [&str; 2] =
    ["NS_DELEGATION_AUTHORITY_CHECK", "NS_FORMAT_CHECK"];

/// The guardrails Route 53 has turned ON for a zone it has just created: the ones the zone's
/// TIER includes ([`ALWAYS_ON_GUARDRAILS`]) that apply to a zone of that kind, over which the
/// create's own list is applied.
///
/// Pinned here rather than taken from the service's own set, for the same reason
/// [`PUBLISHED_GUARDRAILS`] is. Source: the `ChangeGuardrails` container Route 53 answers a
/// newly created zone's projection with, which reports these ON and every guardrail the caller
/// may configure OFF — "Route 53 turns on the guardrails that the tier of the hosted zone
/// includes, so you don't need to specify them" (`CreateHostedZone$ChangeGuardrails`), while
/// each of the others is the caller's to turn on ("the optional Change Guardrails to turn on
/// for the hosted zone", same member).
///
/// `pub(crate)` so the sibling guardrail suite expects the same starting set.
pub(crate) fn guardrails_on_a_new_zone(private: bool) -> &'static [&'static str] {
    if private {
        // The delegation-authority check "applies only to public hosted zones", so a private
        // zone starts with the other managed check alone.
        &["NS_FORMAT_CHECK"]
    } else {
        &ALWAYS_ON_GUARDRAILS
    }
}

/// The guardrails that apply only to PUBLIC hosted zones, which no projection of a private
/// one reports an entry for.
///
/// Pinned here for the same reason [`PUBLISHED_GUARDRAILS`] is. Source: `ChangeGuardrail$Name`
/// (`smithy_query(query="doc", shape="ChangeGuardrail", member="Name")`), whose text for the
/// delegation-authority check closes with "This guardrail applies only to public hosted
/// zones".
pub(crate) const PUBLIC_ZONE_ONLY_GUARDRAILS: [&str; 1] = ["NS_DELEGATION_AUTHORITY_CHECK"];

/// Turn one change guardrail ON for one zone of the store, as whatever enables a guardrail
/// leaves it.
///
/// Written into the store the router serves from, the way [`turn_fallback_on`] beside it
/// does, so this suite's subject stays the CONTAINER rather than the requests that set the
/// posture — those are the sibling suite `hosted_zone_change_guardrails`'s rule.
fn turn_guardrail_on(engine: &engine::InMemoryEngine, zone_id: &str, guardrail: &str) {
    let state = service_com_amazonaws_route53_awsdnsv20130401::state::service_state(engine)
        .expect("the shared engine must carry the Route 53 store");
    let mut store = state.lock();
    let zone = store
        .zones
        .get_mut(zone_id)
        .unwrap_or_else(|| panic!("the store must hold the zone {zone_id:?} the create minted"));
    zone.enabled_change_guardrails
        .insert(guardrail.to_string());
}

/// The `(Name, Status)` pair of every entry of one `Features` container's
/// `ChangeGuardrails` set, in document order — and `None` for a container that carries no
/// set at all.
///
/// Read out of the raw container for the same reason [`features_blocks`] is read out of
/// the raw body: what is asked here is which elements the answer SERIALISES, which a
/// flattened document cannot say.
///
/// `pub(crate)` so a sibling suite reading the set a container carries reads it through the
/// SAME reader rather than growing a second copy.
pub(crate) fn read_guardrail_set(block: &str) -> Option<Vec<(String, String)>> {
    let start = block.find("<ChangeGuardrails>")? + "<ChangeGuardrails>".len();
    let end = block[start..]
        .find("</ChangeGuardrails>")
        .unwrap_or_else(|| panic!("a ChangeGuardrails container must be closed; container {block:?}"))
        + start;
    let set = &block[start..end];
    let mut entries = Vec::new();
    let mut rest = set;
    while let Some(at) = rest.find("<ChangeGuardrail>") {
        let inner = &rest[at + "<ChangeGuardrail>".len()..];
        let close = inner.find("</ChangeGuardrail>").unwrap_or_else(|| {
            panic!("a ChangeGuardrail entry must be closed; container {block:?}")
        });
        let entry = &inner[..close];
        let name = element_text(entry, "Name")
            .unwrap_or_else(|| panic!("every guardrail entry carries its Name; entry {entry:?}"));
        let status = element_text(entry, "Status")
            .unwrap_or_else(|| panic!("every guardrail entry carries its Status; entry {entry:?}"));
        entries.push((name, status));
        rest = &inner[close..];
    }
    Some(entries)
}

/// The set a projection of a zone must report: one entry per published guardrail that applies
/// to a zone of its KIND — every one of them for a PUBLIC zone, and all but the public-only
/// ones ([`PUBLIC_ZONE_ONLY_GUARDRAILS`]) for a PRIVATE zone, which is answered only inside
/// its own VPCs — in the published order, each carrying that guardrail's status on the zone:
/// on for the guardrails `on` names, off for every other, a guardrail nothing has turned on
/// being reported off rather than left out.
///
/// `pub(crate)` so the sibling guardrail suite holds a projection to the same set.
pub(crate) fn expected_guardrail_set(private: bool, on: &[&str]) -> Vec<(String, String)> {
    PUBLISHED_GUARDRAILS
        .iter()
        .filter(|guardrail| !private || !PUBLIC_ZONE_ONLY_GUARDRAILS.contains(guardrail))
        .map(|guardrail| {
            let status = if on.contains(guardrail) {
                CHANGE_GUARDRAIL_ENABLED
            } else {
                CHANGE_GUARDRAIL_DISABLED
            };
            ((*guardrail).to_string(), status.to_string())
        })
        .collect()
}

/// The `ChangeGuardrails` container a projection of a zone must carry for the set
/// [`expected_guardrail_set`] describes, and `None` for a zone with no entry to report — the
/// member being a list of at least one entry.
///
/// `pub(crate)` for the same reason [`expected_guardrail_set`] is.
pub(crate) fn expected_guardrail_container(
    private: bool,
    on: &[&str],
) -> Option<Vec<(String, String)>> {
    let entries = expected_guardrail_set(private, on);
    (!entries.is_empty()).then_some(entries)
}

/// Assert the one zone a reply projects reports exactly the set `on` leaves it in, over the
/// guardrails that apply to a zone of its kind.
fn assert_guardrail_set(case: &str, reply: &Reply, private: bool, on: &[&str]) {
    let blocks = features_of(case, reply, 1);
    let reported = read_guardrail_set(blocks[0]);
    let expected = expected_guardrail_container(private, on);
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the guardrail set {expected:?}, in order, got {reported:?}; \
         container {:?}",
        blocks[0]
    );
}

#[tokio::test]
async fn every_single_zone_projection_reports_a_status_for_every_change_guardrail() {
    // The rule inside the container: the guardrails are the SERVICE's published set, so a
    // projection of a zone reports one entry per published guardrail that applies to a zone
    // of its KIND, in the published order, each carrying that guardrail's status on it — the
    // status a new zone starts the guardrail in until something changes it. A private zone
    // is answered only inside its VPCs, so the guardrail that "applies only to public hosted
    // zones" is reported for no projection of one. The rows span the zones
    // (label count, public/private, commented or not) and every single-zone projection of
    // each; the account-wide listing's rows are asserted at the end.
    let router = router();
    let rows = zone_rows();
    for (index, row) in rows.iter().enumerate() {
        let created = create_zone(
            &router,
            row.name,
            &format!("features-guardrails-{index}"),
            row.extra,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);
        let updated = update_comment(&router, &zone_id, "a later comment").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
            row.case, updated.status, updated.body
        );
        // Nothing changed a guardrail, so every entry reports the status a new zone of this
        // kind starts it in; a private zone reports no entry for the public-only guardrail.
        for (reader, reply) in [
            ("CreateHostedZone", created),
            ("GetHostedZone", get_zone(&router, &zone_id).await),
            ("UpdateHostedZoneComment", updated),
        ] {
            assert_guardrail_set(
                &format!("{} projected by {reader}", row.case),
                &reply,
                row.private,
                guardrails_on_a_new_zone(row.private),
            );
        }
    }

    // The account-wide listing is no second projection: `HostedZone` is one shape, so a row
    // reports the guardrail set of its own kind of zone, exactly as that zone's read does.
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
        let row = row_named(&rows, &name);
        let container = element_text(block, "Features")
            .unwrap_or_else(|| panic!("every listed zone carries its Features; row {block:?}"));
        let reported = read_guardrail_set(&container);
        let expected = expected_guardrail_container(
            row.private,
            guardrails_on_a_new_zone(row.private),
        );
        assert_eq!(
            reported, expected,
            "case {:?} projected by ListHostedZones: expected the guardrail set {expected:?}, \
             in order, got {reported:?}; container {container:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn the_status_of_each_guardrail_is_read_off_the_zone_it_is_turned_on_for() {
    // The same rule along the axis it generalises over: each entry's status is THAT
    // guardrail's state on THAT zone, so a zone one guardrail is turned on for reports it
    // on and every other guardrail off, and the zone beside it in the same account reports
    // them all off. The rows are the published guardrails, one per row, so no entry's
    // status is read off another entry's state.
    for (index, guardrail) in PUBLISHED_GUARDRAILS.iter().enumerate() {
        let (router, engine) = router_with_store();
        let configured = create_zone(
            &router,
            &format!("guardrail-{index}.example.com"),
            &format!("guardrail-on-{index}"),
            "",
        )
        .await;
        assert_eq!(
            configured.status, 201,
            "case {guardrail:?}: expected 201 from CreateHostedZone, got {} with body {}",
            configured.status, configured.body
        );
        let configured_id = bare_zone_id(&configured);
        let untouched = create_zone(
            &router,
            &format!("guardrail-off-{index}.example.net"),
            &format!("guardrail-off-{index}"),
            "",
        )
        .await;
        assert_eq!(
            untouched.status, 201,
            "case {guardrail:?}: expected 201 from CreateHostedZone, got {} with body {}",
            untouched.status, untouched.body
        );
        let untouched_id = bare_zone_id(&untouched);
        turn_guardrail_on(&engine, &configured_id, guardrail);
        // The zone starts with the set Route 53 turns on for a new public zone, so the set it
        // reports is that one plus the guardrail turned on here.
        let mut on: Vec<&str> = guardrails_on_a_new_zone(false).to_vec();
        if !on.contains(guardrail) {
            on.push(guardrail);
        }

        for (reader, reply) in [
            ("GetHostedZone", get_zone(&router, &configured_id).await),
            (
                "UpdateHostedZoneComment",
                update_comment(&router, &configured_id, "a later comment").await,
            ),
        ] {
            assert_guardrail_set(
                &format!("{guardrail:?} turned on, projected by {reader}"),
                &reply,
                false,
                &on,
            );
        }
        assert_guardrail_set(
            &format!("the zone beside the one {guardrail:?} is turned on for"),
            &get_zone(&router, &untouched_id).await,
            false,
            guardrails_on_a_new_zone(false),
        );
    }
}

// ---------------------------------------------------------------------------
// The members a reader keeps
// ---------------------------------------------------------------------------

/// The one `<HostedZone>` element a reply projecting a single zone carries, as raw XML —
/// the zone-block analogue of [`features_of`] beside it.
fn the_one_hosted_zone_block<'a>(case: &str, reply: &'a Reply) -> &'a str {
    let blocks = hosted_zone_blocks(&reply.body);
    assert_eq!(
        blocks.len(),
        1,
        "case {case:?}: expected exactly one projected hosted zone, got {}; body {}",
        blocks.len(),
        reply.body
    );
    blocks[0]
}

/// The SET of elements one `<HostedZone>` element opens, however deeply nested — the
/// names [`element_names`] collects, sorted, so two projections of one zone are compared
/// by what they REPORT rather than by the order the members happen to be serialised in.
fn projected_members(case: &str, block: &str) -> Vec<String> {
    let mut members: Vec<String> = element_names(block)
        .into_iter()
        .map(str::to_string)
        .collect();
    assert!(
        !members.is_empty(),
        "case {case:?}: a projected hosted zone opens at least one member element; \
         zone {block:?}"
    );
    members.sort();
    members
}

/// The members a projection of a zone reports once it holds a comment: the ones it
/// reported before, plus the `Comment` the update wrote.
fn members_plus_comment(members: &[String]) -> Vec<String> {
    let mut all = members.to_vec();
    if !all.iter().any(|member| member.as_str() == "Comment") {
        all.push("Comment".to_string());
    }
    all.sort();
    all
}

#[tokio::test]
async fn no_reader_of_a_zone_reports_fewer_members_than_the_create_it_follows() {
    // The rule, along the axis the sibling tests above do not cover: the projection of a
    // zone belongs to the SHAPE rather than to one operation, so a reader reports the same
    // members of a zone as the create it follows — the `Features` container among them —
    // and a comment update writes the comment and leaves every other member of the
    // projection where it was. The rows span the zones (label count, public/private,
    // commented or not); each is asserted on the create, on the read, on the update's echo
    // and on the read after it.
    let router = router();
    let rows = zone_rows();

    for (index, row) in rows.iter().enumerate() {
        let created = create_zone(
            &router,
            row.name,
            &format!("features-member-set-{index}"),
            row.extra,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);
        let created_members =
            projected_members(row.case, the_one_hosted_zone_block(row.case, &created));

        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        let read_members =
            projected_members(row.case, the_one_hosted_zone_block(row.case, &read));
        assert_eq!(
            read_members, created_members,
            "case {:?}: a read reports the same members of the zone as the create, expected \
             {created_members:?}, got {read_members:?}; body {}",
            row.case, read.body
        );

        let updated = update_comment(&router, &zone_id, "a later comment").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
            row.case, updated.status, updated.body
        );
        let expected = members_plus_comment(&created_members);
        let after = get_zone(&router, &zone_id).await;
        assert_eq!(
            after.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, after.status, after.body
        );
        for (reader, reply) in [
            ("UpdateHostedZoneComment", &updated),
            ("GetHostedZone after the update", &after),
        ] {
            let case = format!("{} projected by {reader}", row.case);
            let members = projected_members(&case, the_one_hosted_zone_block(&case, reply));
            assert_eq!(
                members, expected,
                "case {case:?}: a comment update writes the comment and leaves every other \
                 member where it was, expected {expected:?}, got {members:?}; body {}",
                reply.body
            );
        }

        // The comparisons above hold the readers to the create; this names the member the
        // comparison is here for, so projections that all dropped it alike would still be
        // caught. Every zone has at least the statuses every zone has, so every projected
        // zone opens the container.
        assert!(
            created_members
                .iter()
                .any(|member| member.as_str() == "Features"),
            "case {:?}: every projected hosted zone opens its Features container, got the \
             members {created_members:?}",
            row.case
        );
    }
}
