// SPDX-License-Identifier: CC0-1.0

//! `ListNetworkMigrationMapperSegments`, end to end over HTTP.
//!
//! The rule under test: the listing reports the mapper segments the mapping runs of ONE
//! execution of ONE network migration definition of the caller's account HAVE translated —
//! one grouping of network resources per source configuration the definition names, of the
//! kind that source environment gives it, each named after the network construct it was
//! translated from — in the order the runs translated them. A run
//! whose work is still in flight has translated nothing and is reported no segments;
//! `filters.segmentIDs` narrows the selection to the ids it names; `maxResults`/`nextToken`
//! page it without repeating or dropping a segment; a token this service never issued is
//! refused with 400 `ValidationException`; a definition or an execution the account holds no
//! record of is refused with 404 `ResourceNotFoundException` rather than answered with an
//! empty page; and reading changes nothing a later caller sees.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and the translated segments are
//! read back through the listing's own operation. The store is reached directly only to
//! carry a stored instant into the past — waiting for one would make the outcome depend on
//! how fast the host runs.
//!
//! The harness (`Mgn`, `error_code`, the account constant) is the one
//! `application_lifecycle.rs` defines; the execution helpers are the ones
//! `network_migration_mapping_start.rs` defines.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};
use crate::network_migration_mapping_start::{
    execution_id_of, is_uuid_shaped, job_id_of, staged_execution, start_mapping, uuid_shaped,
    START_MAPPING_SUCCESS,
};

/// The modelled `http.uri` of each operation this suite drives
/// (`smithy_query(query="operation",operation="…")`), without the leading slash the harness
/// adds.
const CREATE_DEFINITION: &str = "network-migration/CreateNetworkMigrationDefinition";
const LIST_SEGMENTS: &str = "network-migration/ListNetworkMigrationMapperSegments";

/// The `NetworkMigrationMapperSegmentType` values. Source:
/// `smithy_query(query="shape",shape="NetworkMigrationMapperSegmentType")` → `values`
/// (`WORKLOAD` | `APPLIANCE`).
const SEGMENT_TYPE_WORKLOAD: &str = "WORKLOAD";
const SEGMENT_TYPE_APPLIANCE: &str = "APPLIANCE";

/// Every `SourceEnvironment` the model declares. Source:
/// `smithy_query(query="shape",shape="SourceEnvironment")` → `values`.
const SOURCE_ENVIRONMENTS: [&str; 10] = [
    "NSX",
    "VSPHERE",
    "FORTIGATE_FIREWALL",
    "PALO_ALTO_FIREWALL",
    "CISCO_ACI",
    "LOGICAL_MODEL",
    "MODELIZE_IT",
    "AWS_DISCOVERY_COLLECTOR",
    "MIGRATION_PLANNING_ARTIFACTS",
    "F5_BIGIP",
];

/// The `SourceEnvironment` values that describe a network appliance rather than an
/// inventory of workloads, so the grouping translated out of such a source is an appliance.
const APPLIANCE_ENVIRONMENTS: [&str; 3] = ["FORTIGATE_FIREWALL", "PALO_ALTO_FIREWALL", "F5_BIGIP"];

/// The source network's own block every definition below names, which is the block a
/// construct the mapping translates covers while the plan maps no other for it.
const INBOUND_CIDR: &str = "10.0.0.0/16";

/// The name of the source export object the definitions below name for the source
/// configuration at `index`, which is how a definition names the network construct that
/// source exports.
fn source_export_name(index: usize) -> String {
    format!("source-{index}")
}

/// A `CreateNetworkMigrationDefinition` body naming one source configuration per entry of
/// `environments`, each a `SourceEnvironment` the model declares.
fn definition_request(name: &str, environments: &[&str]) -> Value {
    let mut request = json!({
        "name": name,
        "targetS3Configuration": {
            "s3Bucket": "migration-artifacts",
            "s3BucketOwner": EMULATOR_ACCOUNT,
        },
        "targetNetwork": {
            "topology": "HUB_AND_SPOKE",
            "inboundCidr": INBOUND_CIDR,
        },
    });
    if !environments.is_empty() {
        request["sourceConfigurations"] = json!(environments
            .iter()
            .enumerate()
            .map(|(index, environment)| json!({
                "sourceEnvironment": environment,
                "sourceS3Configuration": {
                    "s3Bucket": "source-exports",
                    "s3BucketOwner": EMULATOR_ACCOUNT,
                    "s3Key": format!("exports/{}.json", source_export_name(index)),
                },
            }))
            .collect::<Vec<Value>>());
    }
    request
}

/// A definition naming `environments`, answering its minted `networkMigrationDefinitionID`.
async fn create_definition(mgn: &Mgn, case: &str, name: &str, environments: &[&str]) -> String {
    let (status, created) = mgn
        .call(CREATE_DEFINITION, &definition_request(name, environments))
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateNetworkMigrationDefinition expected 201, got {status} with \
         {created:?}"
    );
    created["networkMigrationDefinitionID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no networkMigrationDefinitionID in {created:?}"))
        .to_string()
}

/// Carry a stored instant into the past, so what the clock owes at it is already due.
fn settled() -> SystemTime {
    SystemTime::now() - Duration::from_secs(1)
}

/// Carry a mapping run to the instant its completion is owed at, so what it translated is
/// translated.
fn finish_mapping_run(mgn: &Mgn, job_id: &str, execution_id: &str) {
    let store = mgn.store();
    let mut guard = store.lock();
    let instant = settled();
    guard
        .network_migration_mapping_jobs
        .get_mut(job_id)
        .expect("the started mapping run is in the store")
        .completes_at = instant;
    if let Some(execution) = guard.network_migration_executions.get_mut(execution_id) {
        execution.work_due_at = Some(instant);
    }
}

/// The staged execution of `definition_id` with a mapping run started on it: the ids of that
/// execution and of the run.
async fn started_mapping(mgn: &Mgn, case: &str, definition_id: &str) -> (String, String) {
    let execution_id = execution_id_of(case, &staged_execution(mgn, case, definition_id).await);
    let (status, started) = start_mapping(mgn, definition_id, &execution_id, None).await;
    assert_eq!(
        status, START_MAPPING_SUCCESS,
        "case {case:?}: the mapping start expected {START_MAPPING_SUCCESS}, got {status} with \
         {started:?}"
    );
    let job_id = job_id_of(case, &started);
    (execution_id, job_id)
}

/// A definition naming `environments` whose one execution has run the mapping stage to
/// completion: the ids of the definition, that execution and the run.
pub(crate) async fn mapped_run(
    mgn: &Mgn,
    case: &str,
    name: &str,
    environments: &[&str],
) -> (String, String, String) {
    let definition_id = create_definition(mgn, case, name, environments).await;
    let (execution_id, job_id) = started_mapping(mgn, case, &definition_id).await;
    finish_mapping_run(mgn, &job_id, &execution_id);
    (definition_id, execution_id, job_id)
}

/// `ListNetworkMigrationMapperSegments` with whatever members `extra` carries beyond the two
/// required ids.
async fn list_segments(
    mgn: &Mgn,
    definition_id: &str,
    execution_id: &str,
    extra: Value,
) -> (u16, Value) {
    let mut request = json!({
        "networkMigrationDefinitionID": definition_id,
        "networkMigrationExecutionID": execution_id,
    });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            request[member] = value.clone();
        }
    }
    mgn.call(LIST_SEGMENTS, &request).await
}

/// The `items` of a listing that must succeed.
pub(crate) async fn segments(
    mgn: &Mgn,
    case: &str,
    definition_id: &str,
    execution_id: &str,
    extra: Value,
) -> Vec<Value> {
    let (status, body) = list_segments(mgn, definition_id, execution_id, extra).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationMapperSegments expected 200, got {status} with \
         {body:?}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
        .clone()
}

pub(crate) fn member<'a>(case: &str, item: &'a Value, name: &str) -> &'a str {
    item[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no {name} in {item:?}"))
}

/// Whether a reported `smithy.api#Timestamp` member is the epoch-seconds number restJson1
/// carries one as.
fn is_reported_instant(reported: &Value) -> bool {
    reported.as_f64().is_some_and(|seconds| seconds > 0.0)
}

/// What the mapping run translates a definition naming `environments` into: one grouping per
/// source configuration, of the kind that source environment gives it, named after the
/// network construct it was translated from — the source export the definition names for it,
/// joined to the block that construct covers.
///
/// The logical name is no part of this: the service MINTS it per run rather than folding it
/// out of anything the definition names, so what the test pins for it is the modelled form
/// (`is_logical_id`) and that no two segments share one.
fn expected_groupings(environments: &[&str]) -> Vec<(&'static str, String, String)> {
    environments
        .iter()
        .enumerate()
        .map(|(index, environment)| {
            let segment_type = if APPLIANCE_ENVIRONMENTS.contains(environment) {
                SEGMENT_TYPE_APPLIANCE
            } else {
                SEGMENT_TYPE_WORKLOAD
            };
            let construct = source_export_name(index);
            (
                segment_type,
                format!("{construct}-{INBOUND_CIDR}"),
                format!("Generated using: {construct}"),
            )
        })
        .collect()
}

/// A finished mapping run is reported one segment per source configuration its definition
/// names, with the kind and the name that source gives it and a logical name of the modelled
/// form the run minted for it.
///
/// The rows span what the rule generalises over — how many source configurations the
/// definition names, up to the three the modelled `SourceConfigurationList` allows, and
/// which source environments they name, appliance and workload sources alike.
#[tokio::test]
async fn the_listing_reports_one_segment_per_source_configuration_the_run_translated() {
    let rows: [(&str, &[&str]); 5] = [
        ("no source configuration at all", &[]),
        ("one workload source", &["VSPHERE"]),
        ("one appliance source", &["PALO_ALTO_FIREWALL"]),
        ("two workload sources", &["NSX", "MODELIZE_IT"]),
        (
            "the three sources the model allows",
            &["AWS_DISCOVERY_COLLECTOR", "F5_BIGIP", "CISCO_ACI"],
        ),
    ];

    for (case, environments) in rows {
        let mgn = Mgn::new();
        let (definition_id, execution_id, job_id) =
            mapped_run(&mgn, case, "mapper-segments-plan", environments).await;

        let listed = segments(&mgn, case, &definition_id, &execution_id, json!({})).await;
        let expected = expected_groupings(environments);
        assert_eq!(
            listed
                .iter()
                .map(|item| (
                    member(case, item, "segmentType").to_string(),
                    member(case, item, "name").to_string(),
                    member(case, item, "description").to_string(),
                ))
                .collect::<Vec<_>>(),
            expected
                .iter()
                .map(|(segment_type, name, description)| (
                    (*segment_type).to_string(),
                    name.clone(),
                    description.clone(),
                ))
                .collect::<Vec<_>>(),
            "case {case:?}: the run must translate one grouping per source configuration, named \
             after the construct it was translated from, got {listed:?}"
        );

        let mut logical_names: BTreeSet<String> = BTreeSet::new();
        for item in &listed {
            let logical = member(case, item, "logicalID").to_string();
            assert!(
                crate::network_migration_mapper_segment_logical_ids::is_logical_id(&logical),
                "case {case:?}: the run mints every segment a logicalID of the modelled form, \
                 got {logical:?}"
            );
            assert!(
                logical_names.insert(logical.clone()),
                "case {case:?}: every translated segment carries its own logicalID, \
                 {logical:?} repeats in {listed:?}"
            );
        }

        let mut ids: BTreeSet<String> = BTreeSet::new();
        for item in &listed {
            let segment_id = member(case, item, "segmentID").to_string();
            assert!(
                is_uuid_shaped(&segment_id),
                "case {case:?}: segmentID must match the modelled SegmentID pattern, got \
                 {segment_id:?}"
            );
            assert!(
                ids.insert(segment_id.clone()),
                "case {case:?}: every translated segment must carry its own id, {segment_id:?} \
                 repeats in {listed:?}"
            );
            assert_eq!(
                (
                    item["networkMigrationDefinitionID"].as_str(),
                    item["networkMigrationExecutionID"].as_str(),
                    item["jobID"].as_str(),
                ),
                (
                    Some(definition_id.as_str()),
                    Some(execution_id.as_str()),
                    Some(job_id.as_str()),
                ),
                "case {case:?}: the segment must name the run, its execution and its \
                 definition, got {item:?}"
            );
            assert!(
                item["targetAccount"].is_null(),
                "case {case:?}: a segment of a plan with no cross-account target names no \
                 targetAccount, got {item:?}"
            );
            assert!(
                is_reported_instant(&item["createdAt"])
                    && item["updatedAt"] == item["createdAt"],
                "case {case:?}: createdAt must be an epoch-seconds number, and updatedAt that \
                 same instant while nothing changed the segment, got {item:?}"
            );
            // No object store is mounted beside this service here, so the run stored no
            // artifact and claims neither a location nor a hash of one; what a run whose
            // artifacts the store DID take reports is
            // `network_migration_mapper_segment_artifacts.rs`. Nothing scoped or linked the
            // grouping either.
            for absent in [
                "checksum",
                "outputS3Configuration",
                "scopeTags",
                "referencedSegments",
            ] {
                assert!(
                    item[absent].is_null(),
                    "case {case:?}: {absent} must be absent, got {item:?}"
                );
            }
        }

        // A read changes nothing a later caller sees.
        let again = segments(&mgn, case, &definition_id, &execution_id, json!({})).await;
        assert_eq!(
            again, listed,
            "case {case:?}: a second listing must answer the same page, got {again:?}"
        );
    }
}

/// The kind of grouping a source is translated into follows from its source environment: an
/// appliance for the environments that describe one, a workload grouping for every other.
///
/// The rows are the whole modelled `SourceEnvironment` catalogue, so no entry is left to the
/// one the recorded call happened to use.
#[tokio::test]
async fn each_source_environment_gives_its_segment_the_kind_the_catalogue_draws() {
    let mgn = Mgn::new();

    for (index, environment) in SOURCE_ENVIRONMENTS.into_iter().enumerate() {
        let case = format!("source environment {environment}");
        let case = case.as_str();
        let (definition_id, execution_id, _) = mapped_run(
            &mgn,
            case,
            &format!("mapper-segments-environment-{index}"),
            &[environment],
        )
        .await;

        let listed = segments(&mgn, case, &definition_id, &execution_id, json!({})).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: one source configuration is one grouping, got {listed:?}"
        );
        let expected = if APPLIANCE_ENVIRONMENTS.contains(&environment) {
            SEGMENT_TYPE_APPLIANCE
        } else {
            SEGMENT_TYPE_WORKLOAD
        };
        assert_eq!(
            member(case, &listed[0], "segmentType"),
            expected,
            "case {case:?}: expected segmentType {expected}, got {:?}",
            listed[0]["segmentType"]
        );
    }
}

/// A run translates its segments at the instant its completion is owed: until then it has
/// translated nothing, and a run of ANOTHER execution's or another definition's plan is
/// never this one's.
#[tokio::test]
async fn the_listing_reports_a_runs_segments_only_once_it_has_translated_them() {
    let case = "a run in flight and then translated";
    let mgn = Mgn::new();
    let definition_id =
        create_definition(&mgn, case, "mapper-segments-timing", &["VSPHERE", "NSX"]).await;
    let (execution_id, job_id) = started_mapping(&mgn, case, &definition_id).await;

    assert!(
        segments(&mgn, case, &definition_id, &execution_id, json!({}))
            .await
            .is_empty(),
        "case {case:?}: a run still translating has translated no segment"
    );

    finish_mapping_run(&mgn, &job_id, &execution_id);
    let listed = segments(&mgn, case, &definition_id, &execution_id, json!({})).await;
    assert_eq!(
        listed.len(),
        2,
        "case {case:?}: the finished run must report the groupings it translated, got {listed:?}"
    );
    assert!(
        listed
            .iter()
            .all(|item| member(case, item, "jobID") == job_id),
        "case {case:?}: every segment must name the run that translated it, got {listed:?}"
    );

    // Another definition's run is not this one's, however many segments it translated.
    let other_case = "another definition's run";
    let (other_definition, other_execution, _) = mapped_run(
        &mgn,
        other_case,
        "mapper-segments-other",
        &["NSX", "F5_BIGIP", "VSPHERE"],
    )
    .await;
    let other = segments(
        &mgn,
        other_case,
        &other_definition,
        &other_execution,
        json!({}),
    )
    .await;
    assert_eq!(
        other.len(),
        3,
        "case {other_case:?}: the other run reports its own groupings, got {other:?}"
    );
    let mine: BTreeSet<String> = listed
        .iter()
        .map(|item| member(case, item, "segmentID").to_string())
        .collect();
    assert!(
        other
            .iter()
            .all(|item| !mine.contains(member(other_case, item, "segmentID"))),
        "case {other_case:?}: one run's segments are never another's, got {other:?}"
    );
}

/// `filters.segmentIDs` narrows the selection to the ids it names; an absent filter, and a
/// present-but-empty list, select everything.
#[tokio::test]
async fn the_listing_honours_the_modelled_segment_id_filter() {
    let case = "filters";
    let mgn = Mgn::new();
    let (definition_id, execution_id, _) = mapped_run(
        &mgn,
        case,
        "mapper-segments-filters",
        &["VSPHERE", "F5_BIGIP", "NSX"],
    )
    .await;
    let all: Vec<String> = segments(&mgn, case, &definition_id, &execution_id, json!({}))
        .await
        .iter()
        .map(|item| member(case, item, "segmentID").to_string())
        .collect();
    assert_eq!(
        all.len(),
        3,
        "case {case:?}: the run translated one grouping per source, got {all:?}"
    );

    // Source of the filter member: `smithy_query(query="shape",
    // shape="ListNetworkMigrationMapperSegmentsFilters")` → `segmentIDs`.
    let rows: Vec<(String, Value, Vec<String>)> = vec![
        ("no filters".to_string(), json!({}), all.clone()),
        (
            "an empty filter structure".to_string(),
            json!({"filters": {}}),
            all.clone(),
        ),
        (
            "an empty segmentIDs list".to_string(),
            json!({"filters": {"segmentIDs": []}}),
            all.clone(),
        ),
        (
            "one segment named".to_string(),
            json!({"filters": {"segmentIDs": [all[1]]}}),
            vec![all[1].clone()],
        ),
        (
            "two segments named, in the other order".to_string(),
            json!({"filters": {"segmentIDs": [all[2], all[0]]}}),
            vec![all[0].clone(), all[2].clone()],
        ),
        (
            "a segment no run translated".to_string(),
            json!({"filters": {"segmentIDs": [uuid_shaped(0xfeed)]}}),
            Vec::new(),
        ),
    ];

    for (case, extra, expected) in rows {
        let case = case.as_str();
        let listed = segments(&mgn, case, &definition_id, &execution_id, extra).await;
        assert_eq!(
            listed
                .iter()
                .map(|item| member(case, item, "segmentID").to_string())
                .collect::<Vec<_>>(),
            expected,
            "case {case:?}: the filter must select exactly the named segments, in translation \
             order, got {listed:?}"
        );
    }
}

/// Following `nextToken` sees every segment exactly once, whatever page size the caller asks
/// for, and a token this service never issued is refused with the modelled 400.
#[tokio::test]
async fn the_listing_pages_without_repeating_or_dropping_segments() {
    let case = "paging";
    let mgn = Mgn::new();
    // Three source configurations in the first run, three more in a second run of the same
    // execution, so the selection is larger than one page of the sizes below.
    let (definition_id, execution_id, _) = mapped_run(
        &mgn,
        case,
        "mapper-segments-paging",
        &["VSPHERE", "NSX", "FORTIGATE_FIREWALL"],
    )
    .await;
    let (status, started) = start_mapping(&mgn, &definition_id, &execution_id, None).await;
    assert_eq!(
        status, START_MAPPING_SUCCESS,
        "case {case:?}: a second mapping run expected {START_MAPPING_SUCCESS}, got {status} with \
         {started:?}"
    );
    finish_mapping_run(&mgn, &job_id_of(case, &started), &execution_id);

    let all: Vec<String> = segments(&mgn, case, &definition_id, &execution_id, json!({}))
        .await
        .iter()
        .map(|item| member(case, item, "segmentID").to_string())
        .collect();
    assert_eq!(
        all.len(),
        6,
        "case {case:?}: both runs' groupings are reported, got {all:?}"
    );

    for page_size in 1..=7usize {
        let case = format!("maxResults {page_size}");
        let case = case.as_str();
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One request per page plus one: a page size that covers the selection answers no
        // token at all, so the loop cannot run away.
        for _ in 0..=all.len() {
            let mut extra = json!({"maxResults": page_size});
            if let Some(token) = token.as_deref() {
                extra["nextToken"] = json!(token);
            }
            let (status, body) = list_segments(&mgn, &definition_id, &execution_id, extra).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {body:?}"
            );
            let page = body["items"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
                .clone();
            assert!(
                page.len() <= page_size,
                "case {case:?}: a page must hold at most maxResults segments, got {page:?}"
            );
            seen.extend(
                page.iter()
                    .map(|item| member(case, item, "segmentID").to_string()),
            );
            token = body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}: following the tokens must end, got {token:?}"
        );
        assert_eq!(
            seen, all,
            "case {case:?}: paging must see every segment exactly once, in translation order, \
             got {seen:?}"
        );
    }

    // Each published bound of the modelled `MaxResultsType` range (1..1000) is accepted: the
    // lower one is a page of one, the upper one more than the selection holds, so it answers
    // every segment at once with no token.
    for page_size in [1usize, 1000] {
        let case = format!("published bound maxResults {page_size}");
        let case = case.as_str();
        let (status, body) = list_segments(
            &mgn,
            &definition_id,
            &execution_id,
            json!({"maxResults": page_size}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a maxResults on a published bound must be accepted, got {status} \
             with {body:?}"
        );
        let page = body["items"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            page.len(),
            page_size.min(all.len()),
            "case {case:?}: the page must hold as many segments as the smaller of the page size \
             and the selection, got {page:?}"
        );
        assert_eq!(
            body["nextToken"].as_str().is_some(),
            page_size < all.len(),
            "case {case:?}: a token is issued exactly when segments remain, got {:?}",
            body["nextToken"]
        );
    }

    // A value past a published bound is refused by the modelled constraint rather than
    // served as some other page size.
    for page_size in [0usize, 1001] {
        let case = format!("maxResults {page_size} past a published bound");
        let case = case.as_str();
        let (status, body) = list_segments(
            &mgn,
            &definition_id,
            &execution_id,
            json!({"maxResults": page_size}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body:?}"
        );
    }

    // A string this service never issued is not a cursor, and neither is one another
    // listing of this service issued.
    for token in [
        "not-a-token",
        "mgn-network-migration-code-generation-segments-whatever",
        "mgn-network-migration-mapper-segments-00000000-0000-4000-8000-000000000000",
    ] {
        let (status, body) = list_segments(
            &mgn,
            &definition_id,
            &execution_id,
            json!({"nextToken": token}),
        )
        .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException"),
            "case {token:?}: an unresumable token must be refused, got {status} with {body:?}"
        );
    }
}

/// A listing that names a definition or an execution the account holds no record of is
/// refused with 404 `ResourceNotFoundException`, naming the kind and the id that was
/// missing — the execution of ANOTHER definition included, which is an execution this
/// definition does not hold.
#[tokio::test]
async fn the_listing_refuses_a_definition_or_execution_no_record_is_held_of() {
    let mgn = Mgn::new();
    let (first, first_execution, _) = mapped_run(
        &mgn,
        "first definition",
        "mapper-segments-a",
        &["VSPHERE"],
    )
    .await;
    let second = create_definition(
        &mgn,
        "second definition",
        "mapper-segments-b",
        &["VSPHERE"],
    )
    .await;
    let second_execution = execution_id_of(
        "second definition",
        &staged_execution(&mgn, "second definition", &second).await,
    );

    let unknown_definition = "nmd-zzzzzzzzzzzzzzzzz";
    let unknown_execution = uuid_shaped(0xbeef);
    let rows = [
        (
            "a definition no account holds",
            unknown_definition.to_string(),
            first_execution.clone(),
            "NetworkMigrationDefinition",
            unknown_definition.to_string(),
        ),
        (
            "an execution no definition holds",
            first.clone(),
            unknown_execution.clone(),
            "NetworkMigrationExecution",
            unknown_execution.clone(),
        ),
        (
            "an execution of another definition of this account",
            first.clone(),
            second_execution.clone(),
            "NetworkMigrationExecution",
            second_execution.clone(),
        ),
    ];

    for (case, definition_id, execution_id, resource_type, resource_id) in rows {
        let (status, body) = list_segments(&mgn, &definition_id, &execution_id, json!({})).await;
        assert_eq!(
            (status, error_code(&body)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected a 404 ResourceNotFoundException, got {status} with {body:?}"
        );
        assert_eq!(
            body["resourceType"].as_str(),
            Some(resource_type),
            "case {case:?}: resourceType must name the missing kind, got {:?}",
            body["resourceType"]
        );
        assert_eq!(
            body["message"].as_str(),
            Some(format!("{resource_type} with Id: '{resource_id}' was not found").as_str()),
            "case {case:?}: message must name the kind and the id, got {:?}",
            body["message"]
        );
    }
}
