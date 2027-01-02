// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the PUBLICATIONS the AWS-managed `aws.events` catalogue is
//! made of: WHICH entries a publication wrote for an event source, and the instant it
//! wrote them at.
//!
//! Two rules are under test:
//!
//! 1. the CloudTrail-delivered family is published PER SOURCE — a source carries it only
//!    where the catalogue publishes it for that source, so a source the catalogue
//!    publishes only its own event types for carries those and nothing else, and the
//!    block one source occupies in a walk of the registry is exactly its own entries, so
//!    no later source's entries are displaced;
//! 2. `SchemaSummary$LastModified` ("The date and time that schema was modified",
//!    `smithy_query(query="shape",shape="SchemaSummary")`) is the instant the catalogue
//!    publishes for THAT ENTRY: an entry whose published instant the catalogue states
//!    reports it, every other entry reports the whole-second instant the publication
//!    reached it at, two entries of one source report two instants, two sources' entries
//!    of one event name report two instants, and no entry's instant is derived from its
//!    name — so a catalogue of many entries reports many instants rather than one for a
//!    block of them.
//!
//! Every case drives the real wire path, through the harness in
//! `registry_schema_lifecycle.rs` — nothing here touches the state struct directly.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use service_com_amazonaws_schemas_schemas::state::{
    AWS_MANAGED_REGISTRY, CLOUD_TRAIL_EVENT_FAMILY, MAX_PAGE_SIZE,
};

use crate::registry_schema_lifecycle::{schema_names, schema_uri, walk, Answer, Emulator};

/// The listing of the AWS-managed registry's schemas.
fn catalogue_uri() -> String {
    format!("/v1/registries/name/{AWS_MANAGED_REGISTRY}/schemas")
}

/// The summary the catalogue reports for one entry, selected by the entry's own name so
/// the case does not depend on which page it lands on.
async fn summary_of(emulator: &Emulator, name: &str) -> Value {
    let listed = emulator
        .call(
            "GET",
            &format!("{}?schemaNamePrefix={name}", catalogue_uri()),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "case {name:?}: expected 200 from ListSchemas, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["Schemas"]
        .as_array()
        .unwrap_or_else(|| panic!("case {name:?}: expected a Schemas array in {:?}", listed.body))
        .iter()
        .find(|item| item["SchemaName"].as_str() == Some(name))
        .unwrap_or_else(|| {
            panic!(
                "case {name:?}: the catalogue must publish it, got {:?}",
                listed.body
            )
        })
        .clone()
}

/// The `LastModified` a summary reports, as it went on the wire.
fn instant_of(summary: &Value, name: &str) -> String {
    summary["LastModified"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: expected a LastModified in {summary:?}"))
        .to_string()
}

/// The `LastModified` a read of one entry reports, as it went on the wire.
fn read_instant(described: &Answer, name: &str) -> String {
    described
        .value_at("LastModified")
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {name:?}: expected a LastModified string in {:?}",
                described.body
            )
        })
        .to_string()
}

/// What the catalogue publishes for one event source.
struct SourceRow {
    source: &'static str,
    /// The event types published for it as `<EventName>`, beside the
    /// CloudTrail-delivered family where it carries that family.
    own: &'static [&'static str],
    /// Whether the catalogue publishes the whole CloudTrail-delivered family for it.
    cloud_trail_family: bool,
}

/// The rows the membership case runs over.
///
/// Source: the recorded pages of the published `aws.events` catalogue, one source at a
/// time — which event types a source publishes is per-source data, not a template over
/// sources. `aws.tag` is a source whose page carries no CloudTrail-delivered entry at
/// all; the other rows differ along what the rule generalises over: a second source
/// that publishes no CloudTrail-delivered family at all, sources that publish the family
/// beside one, two, seven or no event types of their own, a source publishing a second
/// `detail-type` spelling of a family event, and a pair of neighbouring namespaces of
/// which only one is the namespace of an API whose calls CloudTrail records. The last
/// three rows are sources an issue reported the catalogue publishes and the emulator held
/// no entry of.
fn source_rows() -> Vec<SourceRow> {
    vec![
        SourceRow {
            source: "aws.tag",
            own: &[
                "InvalidEffectiveTagPolicy",
                "TagChangeOnResource",
                "TagChangeonResource",
            ],
            cloud_trail_family: false,
        },
        SourceRow {
            source: "aws.tagging",
            own: &[],
            cloud_trail_family: true,
        },
        SourceRow {
            source: "aws.aidevops",
            own: &[
                "InvestigationCancelled",
                "InvestigationCompleted",
                "InvestigationCreated",
                "InvestigationFailed",
                "InvestigationInProgress",
                "InvestigationLinked",
                "InvestigationPendingTriage",
            ],
            cloud_trail_family: true,
        },
        SourceRow {
            source: "aws.access-analyzer",
            own: &["AccessAnalyzerFinding", "UnusedAccessFindingforIAMentities"],
            cloud_trail_family: false,
        },
        SourceRow {
            source: "aws.a4b",
            own: &["RoomDeviceCalendarErrorStatus", "RoomStateChange"],
            cloud_trail_family: true,
        },
        SourceRow {
            source: "aws.act",
            own: &["TrustBundleAssociationVersionUpdated"],
            cloud_trail_family: true,
        },
        SourceRow {
            source: "aws.abuse",
            own: &[],
            cloud_trail_family: true,
        },
        SourceRow {
            source: "aws.application-autoscaling",
            own: &["ApplicationAutoScalingScalingActivityStateChange"],
            cloud_trail_family: false,
        },
        SourceRow {
            source: "aws.autoscaling",
            own: &["AWSAPICallViaCloudTrail", "EC2InstanceLaunchSuccessful"],
            cloud_trail_family: true,
        },
        // The source that publishes a SECOND `detail-type` spelling of a family event
        // beside the current one: its block opens with the capital-`V` spelling, which
        // collates first.
        SourceRow {
            source: "aws.ecs",
            own: &[
                "AWSAPICallViaCloudTrail",
                "ECSContainerInstanceHealthChange",
                "ECSTaskStateChange",
            ],
            cloud_trail_family: true,
        },
        // The sources the issue reports the catalogue publishes and the emulator did not
        // hold at all: one that publishes a block of its own event types and no
        // CloudTrail-delivered entry, and two whose CloudTrail records the catalogue
        // publishes the family for — one of them a namespace of two dotted words, which
        // collates between its neighbours rather than under the service's own namespace.
        SourceRow {
            source: "aws.regions",
            own: &[
                "ChainReactionAutomationUpdate",
                "EpimCollectionUpdate",
                "RegionsAddDependency",
                "RegionsCancelChange",
                "RegionsCreateAutomationApproval",
                "RegionsCreateFinding",
                "RegionsCreateMilestone",
                "RegionsCreateTask",
                "RegionsDeleteAutomationApproval",
                "RegionsDeleteDependency",
                "RegionsDeleteMilestone",
                "RegionsDeleteTask",
            ],
            cloud_trail_family: false,
        },
        SourceRow {
            source: "aws.participant-connect",
            own: &[],
            cloud_trail_family: true,
        },
        SourceRow {
            source: "aws.directory.signin",
            own: &[],
            cloud_trail_family: true,
        },
    ]
}

/// Every `<source>@<EventName>` the catalogue publishes for one row, in the order a
/// listing serves them: one source's entries share the source part of their names, so
/// the event names decide the order.
fn published_names(row: &SourceRow) -> Vec<String> {
    let mut names: Vec<String> = row
        .own
        .iter()
        .map(|event| format!("{}@{event}", row.source))
        .collect();
    if row.cloud_trail_family {
        names.extend(
            CLOUD_TRAIL_EVENT_FAMILY
                .iter()
                .map(|(_, event)| format!("{}@{event}", row.source)),
        );
    }
    names.sort();
    names
}

/// RULE: the CloudTrail-delivered family is published PER SOURCE — a source carries it
/// only where the catalogue publishes it for that source — so the block a source
/// occupies in a walk of the whole registry is exactly the entries held for it, and the
/// entry that follows the block belongs to the next source rather than to this one.
#[tokio::test]
async fn the_cloud_trail_family_is_published_only_for_the_sources_that_carry_it() {
    let emulator = Emulator::new();

    // The whole catalogue as a client reads it: one walk, so the OFFSETS a page lands on
    // are the ones the membership implies. A source that gained entries it publishes none
    // of would move every later entry of this walk.
    let walked = walk(&emulator, &catalogue_uri(), Some(MAX_PAGE_SIZE), schema_names).await;

    for row in source_rows() {
        let prefix = format!("{}@", row.source);
        let expected = published_names(&row);

        let first = walked.iter().position(|name| name.starts_with(&prefix));
        let last = walked.iter().rposition(|name| name.starts_with(&prefix));
        let (Some(first), Some(last)) = (first, last) else {
            panic!(
                "case {:?}: the catalogue must publish {expected:?}, and the walk holds \
                 none of them",
                row.source
            );
        };
        let block: Vec<String> = walked[first..=last].to_vec();
        assert_eq!(
            block, expected,
            "case {:?}: the walk must hold exactly the entries published for the source, \
             got {block:?}",
            row.source
        );

        // What follows the block is the next source's entry, so the source's membership
        // is the only thing that decides where every later entry sits.
        let after = walked.get(last + 1);
        assert!(
            after.is_none_or(|name| !name.starts_with(&prefix)),
            "case {:?}: a source's entries are one contiguous block, got {after:?} after \
             {block:?}",
            row.source
        );

        // The per-source listing agrees with the walk, and every name it reports stands
        // behind a readable schema.
        let listed = walk(
            &emulator,
            &format!("{}?schemaNamePrefix={prefix}", catalogue_uri()),
            None,
            schema_names,
        )
        .await;
        assert_eq!(
            listed, expected,
            "case {:?}: the per-source listing must report exactly the published \
             entries, got {listed:?}",
            row.source
        );
        for name in &listed {
            let described = emulator
                .call("GET", &schema_uri(AWS_MANAGED_REGISTRY, name), None)
                .await;
            assert_eq!(
                described.status, 200,
                "case {name:?}: expected 200 from DescribeSchema, got {} {:?}",
                described.status, described.body
            );
        }
    }
}

/// One publication of the catalogue: the instant it wrote its entries at, and entries it
/// wrote.
struct PublicationRow {
    /// The `date-time` every entry of this publication reports.
    published: &'static str,
    entries: &'static [&'static str],
}

/// The publications the cases below run over.
///
/// Source: the instants the recorded pages of the published catalogue report for these
/// entries (`SchemaSummary$LastModified`). They differ along what the rule generalises
/// over: a publication that wrote several entries of one source, one that wrote entries
/// of two sources, the next publication a second later, a publication of a single entry,
/// publications years apart, and several publications of ONE source's entries minutes
/// apart. The `aws.ec2fleet` and `aws.health` rows are entries the issue did not cite.
fn publication_rows() -> Vec<PublicationRow> {
    vec![
        PublicationRow {
            published: "2019-12-01T00:59:43Z",
            entries: &["aws.autoscaling@AWSAPICallViaCloudTrail"],
        },
        PublicationRow {
            published: "2019-12-01T00:59:47Z",
            entries: &["aws.ecs@AWSAPICallViaCloudTrail"],
        },
        PublicationRow {
            published: "2020-12-17T18:43:39Z",
            entries: &[
                "aws.ec2fleet@EC2FleetSpotInstanceRequestChange",
                "aws.ec2fleet@EC2FleetStateChange",
                "aws.ec2spotfleet@EC2SpotFleetError",
                "aws.ec2spotfleet@EC2SpotFleetInformation",
            ],
        },
        PublicationRow {
            published: "2020-12-17T18:43:40Z",
            entries: &[
                "aws.ec2fleet@EC2FleetError",
                "aws.ec2fleet@EC2FleetInformation",
                "aws.ec2fleet@EC2FleetInstanceChange",
            ],
        },
        PublicationRow {
            published: "2022-03-24T16:40:20Z",
            entries: &["aws.tag@TagChangeOnResource"],
        },
        // An event type one source re-published on its own, between the catalogue's
        // historic publications and the 2026 windows below.
        PublicationRow {
            published: "2025-07-19T02:19:20Z",
            entries: &["aws.a4b@RoomStateChange"],
        },
        PublicationRow {
            published: "2026-03-12T21:12:27Z",
            entries: &["aws.acm@ACMCertificateRevokedByCA"],
        },
        PublicationRow {
            published: "2026-03-12T21:12:28Z",
            entries: &["aws.health@AWSHealthEvent"],
        },
        // One source re-published later, one entry at a time: four entries of it, four
        // instants, minutes apart — two kinds of CloudTrail record among them and an
        // event type of its own.
        PublicationRow {
            published: "2026-07-08T18:03:08Z",
            entries: &["aws.a4b@AWSNetworkActivityEventviaCloudTrail"],
        },
        PublicationRow {
            published: "2026-07-08T18:06:55Z",
            entries: &["aws.a4b@RoomDeviceCalendarErrorStatus"],
        },
        PublicationRow {
            published: "2026-07-08T18:11:51Z",
            entries: &["aws.a4b@AWSConsoleActionviaCloudTrail"],
        },
        // The API-call entry of one source, and the entry of another source the step a
        // second later wrote: one second and two entries, so the instant is the ENTRY's
        // and not the API-call event's.
        PublicationRow {
            published: "2026-07-08T18:12:15Z",
            entries: &["aws.abuse@AWSAPICallviaCloudTrail"],
        },
        PublicationRow {
            published: "2026-07-08T18:12:16Z",
            entries: &["aws.waf-regional@AWSAPICallviaCloudTrail"],
        },
        // One step of the re-publication wrote entries of FOUR sources: two kinds of
        // CloudTrail-delivered record of one source and the own event types of three
        // others, all reporting that one instant.
        PublicationRow {
            published: "2026-07-08T18:16:03Z",
            entries: &[
                "aws.a4b@AWSConsoleSignInviaCloudTrail",
                "aws.a4b@AWSServiceEventviaCloudTrail",
                "aws.maester@DocumentCreated",
                "aws.regions@ChainReactionAutomationUpdate",
                "aws.tag@InvalidEffectiveTagPolicy",
            ],
        },
        // One step of it wrote an entry of three sources whose names share nothing, and
        // the entries beside them in each source's block keep their own instants.
        PublicationRow {
            published: "2026-07-08T18:19:48Z",
            entries: &[
                "aws.acm@ACMCertificateApproachingExpiration",
                "aws.acm-pca@ACMPrivateCAAuditReportGeneration",
                "aws.ds@DirectoryServiceDomainControllerDiscoveryUpdate",
            ],
        },
        // An event type of a source that publishes no CloudTrail-delivered entry at all.
        PublicationRow {
            published: "2026-07-08T18:20:56Z",
            entries: &["aws.access-analyzer@AccessAnalyzerFinding"],
        },
        PublicationRow {
            published: "2026-09-17T10:42:09Z",
            entries: &["aws.social-messaging@WhatsAppCallAccepted"],
        },
        PublicationRow {
            published: "2026-09-17T11:03:18Z",
            entries: &["aws.social-messaging@WhatsAppCallConnect"],
        },
        // The re-publication of ONE kind of CloudTrail record of a source, months after
        // the window above: the source's other entries keep the instants they were
        // written at, so a kind of record is not one instant across a source's block.
        PublicationRow {
            published: "2026-11-04T16:24:35Z",
            entries: &["aws.abuse@AWSMcpEventviaCloudTrail"],
        },
        // The later re-publications of the API-call entry of four sources, days apart:
        // each wrote THAT entry, which is why the API-call entries of these sources
        // report four instants rather than the one the 2026-07-08 window reports.
        PublicationRow {
            published: "2026-11-18T12:51:22Z",
            entries: &["aws.agent-discovery@AWSAPICallviaCloudTrail"],
        },
        PublicationRow {
            published: "2026-12-05T12:20:39Z",
            entries: &["aws.aidevops@AWSAPICallviaCloudTrail"],
        },
        PublicationRow {
            published: "2026-12-05T12:35:14Z",
            entries: &["aws.account-resolution-center@AWSConsoleActionviaCloudTrail"],
        },
        PublicationRow {
            published: "2026-12-12T13:47:35Z",
            entries: &["aws.airflow@AWSAPICallviaCloudTrail"],
        },
        PublicationRow {
            published: "2026-12-12T13:55:33Z",
            entries: &["aws.a4b@AWSAPICallviaCloudTrail"],
        },
    ]
}

/// The entries whose names another source's publication wrote, paired with the
/// publication instant that is NOT theirs.
///
/// Source: the recorded pages of the catalogue, which report the spot-fleet
/// publication's instant for the entries of the source that publishes those events and
/// not for a second source publishing events of the same names.
const ENTRIES_OF_ANOTHER_SOURCE: &[(&str, &str)] = &[
    ("aws.ec2fleet@EC2SpotFleetError", "2020-12-17T18:43:39Z"),
    (
        "aws.ec2fleet@EC2SpotFleetInformation",
        "2020-12-17T18:43:39Z",
    ),
    (
        "aws.autoscaling-plans@AWSAPICallviaCloudTrail",
        "2019-12-01T00:59:43Z",
    ),
];

/// RULE: an entry reports the instant of the PUBLICATION that wrote it — every entry of
/// one publication reports that one instant, at whole-second precision, the same from the
/// listing and from the read, in every store and on every read; two publications report
/// two instants; and an entry a publication did NOT write does not report its instant,
/// whatever its name has in common with the entries that publication wrote.
#[tokio::test]
async fn an_entry_reports_the_instant_of_the_publication_that_wrote_it() {
    let emulator = Emulator::new();
    // A SECOND store, built later in this process: an instant read off the clock, or one
    // minted per store, would differ between the two.
    let elsewhere = Emulator::new();

    let mut instants: BTreeSet<String> = BTreeSet::new();
    for row in publication_rows() {
        assert!(
            instants.insert(row.published.to_string()),
            "case {:?}: two publications must report two instants",
            row.published
        );
        for name in row.entries {
            let summary = summary_of(&emulator, name).await;
            assert_eq!(
                instant_of(&summary, name),
                row.published,
                "case {name:?}: the summary must report the instant of the publication \
                 that wrote it, got {summary:?}"
            );
            assert!(
                !row.published.contains('.'),
                "case {name:?}: a publication instant is whole-second, got {:?}",
                row.published
            );

            for (store, which) in [(&emulator, "this store"), (&elsewhere, "a second store")] {
                let described = store
                    .call("GET", &schema_uri(AWS_MANAGED_REGISTRY, name), None)
                    .await;
                assert_eq!(
                    described.status, 200,
                    "case {name:?} in {which}: expected 200, got {} {:?}",
                    described.status, described.body
                );
                assert_eq!(
                    read_instant(&described, name),
                    row.published,
                    "case {name:?} in {which}: the read must report the same instant as \
                     the listing"
                );
            }
        }
    }

    // And an entry that publication did NOT write does not report its instant: a
    // publication belongs to the entries it wrote, so a second source publishing an
    // event of the same name, or a source whose namespace merely extends the carrier's,
    // reports the instant of the publication that wrote ITS entry.
    for (name, not_its_instant) in ENTRIES_OF_ANOTHER_SOURCE {
        let summary = summary_of(&emulator, name).await;
        assert_ne!(
            instant_of(&summary, name),
            (*not_its_instant).to_string(),
            "case {name:?}: another source's publication instant is not this entry's, \
             got {summary:?}"
        );
    }
}

/// A group of entries the catalogue publishes, named by what the group is.
struct EntryGroup {
    /// What the entries of the group have in common, for the case's message.
    group: &'static str,
    entries: &'static [&'static str],
}

/// The groups the case below runs over.
///
/// Each group is a set of entries the catalogue publishes that an instant computed from
/// something OTHER than the entry would collapse onto one value: the same kind of
/// CloudTrail record published by sources whose names share nothing, and the entries one
/// source publishes of its own. The groups differ along what the rule generalises over:
/// three of the first kind (differing in the record kind and in how many sources they
/// span) and two of the second (a source that also carries the CloudTrail-delivered
/// family, and one that carries none), at two, three, five and seven entries.
fn entry_groups() -> Vec<EntryGroup> {
    vec![
        EntryGroup {
            group: "the API-call entry of five sources",
            entries: &[
                "aws.a4b@AWSAPICallviaCloudTrail",
                "aws.abuse@AWSAPICallviaCloudTrail",
                "aws.autoscaling@AWSAPICallviaCloudTrail",
                "aws.tagging@AWSAPICallviaCloudTrail",
                "aws.xray@AWSAPICallviaCloudTrail",
            ],
        },
        EntryGroup {
            group: "the Insight entry of three sources",
            entries: &[
                "aws.a4b@AWSInsightviaCloudTrail",
                "aws.tagging@AWSInsightviaCloudTrail",
                "aws.xray@AWSInsightviaCloudTrail",
            ],
        },
        EntryGroup {
            group: "the service-event entry of two sources",
            entries: &[
                "aws.a4b@AWSServiceEventviaCloudTrail",
                "aws.abuse@AWSServiceEventviaCloudTrail",
            ],
        },
        EntryGroup {
            group: "the two event types aws.a4b publishes of its own",
            entries: &[
                "aws.a4b@RoomDeviceCalendarErrorStatus",
                "aws.a4b@RoomStateChange",
            ],
        },
        EntryGroup {
            group: "the seven event types aws.aidevops publishes of its own",
            entries: &[
                "aws.aidevops@InvestigationCancelled",
                "aws.aidevops@InvestigationCompleted",
                "aws.aidevops@InvestigationCreated",
                "aws.aidevops@InvestigationFailed",
                "aws.aidevops@InvestigationInProgress",
                "aws.aidevops@InvestigationLinked",
                "aws.aidevops@InvestigationPendingTriage",
            ],
        },
    ]
}

/// RULE (the other half of it): an entry's instant is the ENTRY's own and NO function of
/// its name — the catalogue publishes one instant per entry, so entries that share the
/// event name but not the source, and entries that share the source but not the event
/// name, report instants of their own; two entries of ONE source differ; and two names a
/// letter's case apart report the instants published for them rather than two values
/// derived from the two spellings.
#[tokio::test]
async fn an_entrys_instant_is_its_own_and_no_function_of_its_name() {
    let emulator = Emulator::new();
    let elsewhere = Emulator::new();

    // Every instant the groups below report. An instant computed from the event name, or
    // from the source alone, would leave this set short of one entry per row.
    let mut instants: BTreeSet<String> = BTreeSet::new();
    for row in entry_groups() {
        for name in row.entries {
            let instant = instant_of(&summary_of(&emulator, name).await, name);
            assert!(
                !instant.contains('.'),
                "case {name:?}: a publication instant is whole-second, got {instant:?}"
            );
            assert!(
                instants.insert(instant.clone()),
                "case {name:?}: {} must report an instant of its own, got {instant:?} \
                 again in {instants:?}",
                row.group
            );
            // And the same instant in a second store: the instant is seed data, not a
            // reading of the clock this store was built at.
            assert_eq!(
                instant_of(&summary_of(&elsewhere, name).await, name),
                instant,
                "case {name:?}: a second store must report the same publication instant"
            );
        }
    }

    // Two entries of ONE source: a family entry and the source's own event type report
    // instants of their own, so one source is not one instant either.
    for (family, own) in [
        ("aws.a4b@AWSAPICallviaCloudTrail", "aws.a4b@RoomStateChange"),
        (
            "aws.aidevops@InvestigationCreated",
            "aws.a4b@RoomDeviceCalendarErrorStatus",
        ),
    ] {
        assert_ne!(
            instant_of(&summary_of(&emulator, family).await, family),
            instant_of(&summary_of(&emulator, own).await, own),
            "case {family:?}/{own:?}: two entries of the catalogue must report two instants"
        );
    }

    // Two names a letter's case apart: the one the catalogue publishes an instant for
    // reports that instant, and the other reports the instant published for IT — so the
    // two differ, and neither is derived from the spelling it shares with the other.
    let spellings = [
        (
            "aws.ecs@AWSAPICallViaCloudTrail",
            "2019-12-01T00:59:47Z",
            "aws.ecs@AWSAPICallviaCloudTrail",
        ),
        (
            "aws.tag@TagChangeOnResource",
            "2022-03-24T16:40:20Z",
            "aws.tag@TagChangeonResource",
        ),
    ];
    for (published_earlier, instant, published_with_its_own) in spellings {
        let earlier = summary_of(&emulator, published_earlier).await;
        assert_eq!(
            instant_of(&earlier, published_earlier),
            instant,
            "case {published_earlier:?}: the entry its own publication wrote must report \
             that publication's instant, got {earlier:?}"
        );
        let sibling = summary_of(&emulator, published_with_its_own).await;
        assert_ne!(
            instant_of(&earlier, published_earlier),
            instant_of(&sibling, published_with_its_own),
            "case {published_earlier:?}: two entries the catalogue publishes two instants \
             for must report two instants"
        );
    }

    // The listing and the read of one entry report one instant, so nothing about which
    // operation answered decides it.
    for name in ["aws.a4b@AWSAPICallviaCloudTrail", "aws.tag@TagChangeOnResource"] {
        let described = emulator
            .call("GET", &schema_uri(AWS_MANAGED_REGISTRY, name), None)
            .await;
        assert_eq!(
            json!(read_instant(&described, name)),
            json!(instant_of(&summary_of(&emulator, name).await, name)),
            "case {name:?}: the read and the listing must report one instant"
        );
    }
}

/// Every entry of a page as `<SchemaName> <LastModified>`, so one walk of the catalogue
/// carries both members of each summary through the shared `walk` helper.
fn names_and_instants(answer: &Answer) -> Vec<String> {
    answer.body["Schemas"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a Schemas array in {:?}", answer.body))
        .iter()
        .map(|item| {
            format!(
                "{} {}",
                item["SchemaName"].as_str().unwrap_or_default(),
                item["LastModified"].as_str().unwrap_or_default()
            )
        })
        .collect()
}

/// RULE (the whole catalogue, not one entry of it): the catalogue publishes an instant
/// per ENTRY, so a walk of it reports as many instants as it has entries bar the few an
/// entry shares with the other entries of one publication — which is what a client that
/// orders, filters or re-fetches by `LastModified` reads, and what tells it which entries
/// of a re-published catalogue are the new ones.
#[tokio::test]
async fn the_catalogue_reports_an_instant_per_entry_it_publishes() {
    let emulator = Emulator::new();

    // One walk of the whole registry: every entry a client enumerating the catalogue
    // sees, with the instant it reports.
    let walked = walk(
        &emulator,
        &catalogue_uri(),
        Some(MAX_PAGE_SIZE),
        names_and_instants,
    )
    .await;
    assert!(
        walked.len() > CLOUD_TRAIL_EVENT_FAMILY.len(),
        "the catalogue must publish more entries than one source's family, got {}",
        walked.len()
    );

    let mut entries_per_instant: BTreeMap<String, usize> = BTreeMap::new();
    for row in &walked {
        let (name, instant) = row
            .split_once(' ')
            .unwrap_or_else(|| panic!("case {row:?}: every entry reports a LastModified"));
        assert!(
            !instant.is_empty() && !instant.contains('.') && instant.ends_with('Z'),
            "case {name:?}: a publication instant is a whole-second date-time, got \
             {instant:?}"
        );
        *entries_per_instant.entry(instant.to_string()).or_default() += 1;
    }

    // An instant per entry, bar the handful of entries one publication wrote together: a
    // block of entries collapsed onto one instant would cut this count down to the number
    // of blocks.
    assert!(
        entries_per_instant.len() * 10 > walked.len() * 9,
        "the catalogue must report an instant per entry it publishes, got {} instants \
         over {} entries",
        entries_per_instant.len(),
        walked.len()
    );

    // And no instant covers a block of the catalogue: entries sharing one instant are the
    // entries of one publication, which is a handful of them, so none of them ever looks
    // newer than another while the rest of the catalogue does.
    let (largest, covered) = entries_per_instant
        .iter()
        .max_by_key(|(_, covered)| **covered)
        .map(|(instant, covered)| (instant.clone(), *covered))
        .unwrap_or_default();
    assert!(
        covered <= CLOUD_TRAIL_EVENT_FAMILY.len(),
        "case {largest:?}: only the entries of one publication share an instant, got \
         {covered} of {} entries",
        walked.len()
    );
}
