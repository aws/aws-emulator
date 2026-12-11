// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE a published default quota carries, over the wire.
//!
//! THE RULE: the `Description` a row publishes under a `QuotaCode` is the sentence AWS
//! publishes under THAT code, reproduced as AWS words it — its fixed text exactly, with only
//! the parts the text varies on (the operation it throttles, the stream class and location it
//! counts) taken from the quota itself. A sentence generated from the `QuotaName` is a
//! different sentence: a client that shows an operator the published text, or diffs it
//! against AWS's catalog, sees the emulator's wording rather than the service's.
//!
//! So the sentence is pinned verbatim for every code of these catalogs whose published text a
//! source available here states, each asserted:
//!
//! * through `ListAWSDefaultServiceQuotas`, where the code resolves to its own row;
//! * through `GetAWSDefaultServiceQuota`, which returns the SAME sentence for the same key.
//!
//! And where the text is a TEMPLATE the service publishes a whole class in — Amazon GameLift
//! Streams' per-location GPU capacity — the rule is asserted over the class as an invariant:
//! every such row's sentence is the template filled with THAT row's own stream class and
//! location, read off the row's `QuotaName`, so no row of the class can carry another row's
//! wording.
//!
//! SOURCE: the recorded `ListAWSDefaultServiceQuotas` responses of these service codes, as
//! `src/state/quota_rows/{gameliftstreams,grafana,greengrass,healthlake,inspector,internetmonitor,iotdeviceadvisor,iotevents,iotthingsgraph,iottwinmaker}.rs`
//! carry them and name the sentence of each row beside it. A row whose own published sentence
//! no source states carries the wording of its class and is NOT pinned here, which is why
//! this table is a subset of those catalogs.
//!
//! The table spans the shapes a published sentence takes rather than one recording's row: one
//! sentence and two; a sentence with a closing stop and sentences published without one; a
//! sentence that is the quota's own name; prose that states the unit the limit is counted in;
//! a sentence that names the operation it throttles and ones that name the plane they count;
//! and the per-location template over five stream-class-and-location pairs.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`) is the one
//! `quota_workflow.rs` owns.
//!
//! WHY A NARROWER ROW SHAPE THAN THE SHARED ONE. The pinned-row shape the catalog suites
//! share (`quota_workflow::PublishedRow`, whose `describe` carries a `RowSentence`) states a
//! row's WHOLE published fact set — name, limit, unit, adjustability, window and usage series
//! — and that is what the bindings suites pin, `catalog_group_w_bindings.rs` for these ten
//! catalogs. What is asserted here is the TEXT alone, over more codes than that suite pins, so
//! a row here names the code and the sentence and nothing else: restating every row's name and
//! limit to reach `describe` would put a second copy of those facts beside the suite that
//! already pins them, where the two copies disagreeing would be a defect of the tests rather
//! than of the catalog.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::quota_workflow::{client, default_quotas_by_code, emulator, Client};

/// One pinned sentence: the code it is published under, and AWS's own text.
struct Sentence {
    service_code: &'static str,
    quota_code: &'static str,
    text: &'static str,
}

/// A pinned sentence.
const fn published(
    service_code: &'static str,
    quota_code: &'static str,
    text: &'static str,
) -> Sentence {
    Sentence {
        service_code,
        quota_code,
        text,
    }
}

/// The sentence Amazon GameLift Streams publishes for the per-location GPU capacity of one
/// stream class: the capacity sentence, which names the class and the location the GPUs are
/// configured for streaming in, and then the multi-tenancy sentence, which names that
/// class's `_high` variant.
///
/// SOURCE: the recorded default-quota listing of `gameliftstreams`, whose per-location rows
/// carry these two sentences around their own class and location. It is built here from the
/// class and the location so what is asserted is the TEMPLATE over the whole class rather
/// than one row's string.
fn gpu_capacity_sentence(stream_class: &str, location: &str) -> String {
    format!(
        "The maximum number of {stream_class} GPUs you can configure for streaming in the \
         {location} location across all stream groups in this account. Multi-tenant stream \
         classes, such as \"{stream_class}_high\", support streaming more than one session \
         per GPU."
    )
}

/// The `(stream class, location)` pair a per-location capacity row counts, read off its
/// `QuotaName` — which this service publishes as `<class> GPUs, <location>`.
fn class_and_location(quota_name: &str) -> Option<(&str, &str)> {
    let (class, location) = quota_name.split_once(" GPUs, ")?;
    Some((class, location))
}

/// The sentences this suite pins, by service code.
fn sentences() -> Vec<Sentence> {
    vec![
        // grafana — the workspace plane of the account, and the rate class, whose fixed text
        // sets the per-second allowance off by commas and names the region in lower case.
        published(
            "grafana",
            "L-2C2D5119",
            "The maximum number of workspaces that you can have in this account in the \
             current region.",
        ),
        published(
            "grafana",
            "L-6A33FFDD",
            "The maximum number of UpdateWorkspaceAuthentication requests that you can make, \
             per second, in this account in the current region.",
        ),
        published(
            "grafana",
            "L-A947D66C",
            "The maximum number of AssociateLicense requests that you can make, per second, \
             in this account in the current region.",
        ),
        // greengrass — the generation each row belongs to is part of the published text, and
        // two of these rows publish a SECOND sentence: what a core device is, and what a
        // deployment document carries.
        published(
            "greengrass",
            "L-4676BC3D",
            "The maximum number of Greengrass V2 components that you can create in this \
             account in the current Region.",
        ),
        published(
            "greengrass",
            "L-AB912DF1",
            "The maximum number of characters in a Greengrass core device thing name. Core \
             devices are AWS IoT things.",
        ),
        published(
            "greengrass",
            "L-B4267AEE",
            "The maximum size (in MB) of a deployment document with large configuration \
             support. The deployment document includes the component configurations, \
             deployment configurations, and payload overhead.",
        ),
        // healthlake — the bulk transformation size, and the rate class worded per the plane
        // it is counted on, one row of which publishes the caveat of the data stores created
        // before the rate was raised.
        published(
            "healthlake",
            "L-037097B2",
            "The maximum combined size of all source files in a single bulk transformation \
             job.",
        ),
        published(
            "healthlake",
            "L-2CB9F0B5",
            "The maximum number of StartFHIRBulkDeleteJob requests that you can make per \
             second per data store.",
        ),
        published(
            "healthlake",
            "L-A7AC6F3E",
            "The maximum number of ValidateResource requests that you can make per second \
             per data store. Data stores created prior to 8/21/2023 will be limited to 300 \
             requests per second.",
        ),
        published(
            "healthlake",
            "L-E5116CDE",
            "The maximum number of TransformData requests that you can make per second per \
             account.",
        ),
        // inspector — the assessment-run row, whose second sentence states the overlapping
        // instances rule, and the instance plane of the runs in progress.
        published(
            "inspector",
            "L-12943E2F",
            "The maximum number of assessment runs that you can create per account per \
             region. You can have multiple assessment runs happening at the same time as \
             long as the assessment targets used for these runs do not contain overlapping \
             EC2 instances.",
        ),
        published(
            "inspector",
            "L-6750F872",
            "The maximum number of EC2 instances that can be included across all running \
             assessments per account per region.",
        ),
        // internetmonitor — the retention sentence, which says it is AWS that keeps the
        // information and that the event is a RESOLVED one, beside the two counted planes.
        published(
            "internetmonitor",
            "L-4C7E946E",
            "The number of days that AWS keeps information about a resolved Internet Monitor \
             health event.",
        ),
        published(
            "internetmonitor",
            "L-99A570F6",
            "The maximum number of monitors in an account in one AWS Region.",
        ),
        published(
            "internetmonitor",
            "L-D43DFC35",
            "The maximum number of resources that a monitor can have.",
        ),
        // iotdeviceadvisor — the connection row, whose text names where the requests are sent
        // from and the per-second rate, and the test-case timeout, worded as the time until
        // the case fails.
        published(
            "iotdeviceadvisor",
            "L-3F694CF6",
            "The maximum time until a test case fails if not completed.",
        ),
        published(
            "iotdeviceadvisor",
            "L-A93693EE",
            "The maximum number of MQTT Connect requests sent from a test device per second \
             per client ID.",
        ),
        // iotevents — the planes of the account and of one model, one of which is published
        // with NO closing stop.
        published(
            "iotevents",
            "L-0B548925",
            "The maximum number of states allowed in a detector model.",
        ),
        published(
            "iotevents",
            "L-134442DD",
            "The maximum number of alarm models for this account.",
        ),
        published(
            "iotevents",
            "L-18935129",
            "The maximum number of detector model analyses in RUNNING status for this \
             account.",
        ),
        published(
            "iotevents",
            "L-279A67DA",
            "The maximum number of Detector models for this account.",
        ),
        published(
            "iotevents",
            "L-DE2C2CBE",
            "The maximum number of recipients that can be specified in a notification action \
             in an alarm model",
        ),
        // iotthingsgraph — the terse texts of this service: the entity plane, and the TPS
        // rows whose sentence IS the quota's own name.
        published(
            "iotthingsgraph",
            "L-1241A2A2",
            "Total number of entities allowed in a namespace",
        ),
        published("iotthingsgraph", "L-563B2C2B", "TPS limit for CreateFlowTemplate"),
        published(
            "iotthingsgraph",
            "L-A7E96D49",
            "TPS limit for SearchSystemInstance",
        ),
        // iottwinmaker — the multi-inheritance row, whose text names the `extendsFrom`
        // relationship, the import-file row, whose prose states the megabytes the limit is
        // counted in, and the entity plane of one workspace.
        published(
            "iottwinmaker",
            "L-0169BFDB",
            "The maximum number of multi-inheritance parent component types or \
             \"extendsFrom\" relationships one component type can have.",
        ),
        published(
            "iottwinmaker",
            "L-09F67DF4",
            "The maximum size of the imported file (in MB).",
        ),
        published(
            "iottwinmaker",
            "L-ADB4D9B9",
            "The maximum number of entities allowed per workspace.",
        ),
    ]
}

/// Every service code the pinned sentences cover, plus the one whose class is asserted as a
/// template.
fn covered_services() -> BTreeSet<&'static str> {
    let mut services: BTreeSet<&'static str> =
        sentences().iter().map(|row| row.service_code).collect();
    services.insert(GPU_CAPACITY_SERVICE);
    services
}

/// The service whose per-location capacity class is asserted as a filled template.
const GPU_CAPACITY_SERVICE: &str = "gameliftstreams";

/// Each covered catalog, indexed by its rows' `QuotaCode`.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, serde_json::Value>> {
    let mut catalogs = BTreeMap::new();
    for service_code in covered_services() {
        catalogs.insert(
            service_code,
            default_quotas_by_code(caller, service_code).await,
        );
    }
    catalogs
}

/// Every pinned code publishes AWS's own sentence, in the listing and in the single read
/// alike.
#[tokio::test]
async fn a_published_code_carries_the_sentence_aws_publishes_under_it() {
    let engine = emulator();
    let caller = client(&engine, "us-west-2");
    let catalogs = catalogs(&caller).await;

    for row in sentences() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let listed = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| panic!("case {case}: a code this service publishes resolves to a row, got none"));
        assert_eq!(
            listed["Description"],
            json!(row.text),
            "case {case}: expected AWS's published sentence, got {}",
            listed["Description"]
        );

        let read = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
            )
            .await["Quota"]
            .clone();
        assert_eq!(
            read["Description"],
            json!(row.text),
            "case {case}: the single read publishes the same sentence as the listing, got {}",
            read["Description"]
        );
    }
}

/// The per-location GPU capacity class carries the published TEMPLATE filled with each row's
/// OWN stream class and location: an invariant over every row of the class, so no row can
/// carry a neighbour's wording.
#[tokio::test]
async fn the_per_location_capacity_class_fills_its_template_per_row() {
    let engine = emulator();
    let caller = client(&engine, "eu-central-1");
    let catalog = default_quotas_by_code(&caller, GPU_CAPACITY_SERVICE).await;

    let mut pairs: BTreeSet<(String, String)> = BTreeSet::new();
    for (quota_code, quota) in &catalog {
        let name = quota["QuotaName"].as_str().unwrap_or_default();
        let case = format!("{GPU_CAPACITY_SERVICE}/{quota_code}");
        // A row of this class names its class and location in its `QuotaName`; a row of any
        // other class this service may publish is not what this invariant is about, and the
        // breadth assertion below is what keeps the class covered.
        let Some((stream_class, location)) = class_and_location(name) else {
            continue;
        };

        assert_eq!(
            quota["Description"],
            json!(gpu_capacity_sentence(stream_class, location)),
            "case {case}: expected the published sentence of this row's own class and \
             location, got {}",
            quota["Description"]
        );
        pairs.insert((stream_class.to_string(), location.to_string()));
    }

    assert!(
        pairs.len() >= 5
            && pairs
                .iter()
                .map(|(stream_class, _)| stream_class)
                .collect::<BTreeSet<_>>()
                .len()
                >= 3,
        "expected the class to be asserted over several stream classes and locations, got \
         {pairs:?}"
    );
}

/// The table spans the shapes a published sentence takes rather than one recording's row.
#[test]
fn the_pinned_sentences_span_the_shapes_a_published_text_takes() {
    let sentences = sentences();

    assert_eq!(
        covered_services().len(),
        10,
        "expected a pinned sentence from each of the ten covered catalogs, got {:?}",
        covered_services()
    );

    assert!(
        sentences
            .iter()
            .any(|row| row.text.matches(". ").count() >= 1),
        "expected the table to span texts of more than one sentence"
    );
    assert!(
        sentences.iter().any(|row| !row.text.ends_with('.')),
        "expected the table to span a text AWS publishes with no closing stop"
    );
    assert!(
        sentences
            .iter()
            .any(|row| row.text.starts_with("TPS limit for")),
        "expected the table to span a text that is the quota's own name"
    );
    assert!(
        sentences.iter().any(|row| row.text.contains("(in MB)")),
        "expected the table to span prose that states the unit the limit is counted in"
    );

    // One quota, one sentence: a text pinned for two different codes would mean a row had
    // borrowed another quota's wording.
    let texts: BTreeSet<&str> = sentences.iter().map(|row| row.text).collect();
    assert_eq!(
        texts.len(),
        sentences.len(),
        "expected each pinned code to carry its own sentence, got {} texts for {} codes",
        texts.len(),
        sentences.len()
    );
}
