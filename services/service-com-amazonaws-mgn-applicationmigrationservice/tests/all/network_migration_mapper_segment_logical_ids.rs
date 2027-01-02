// SPDX-License-Identifier: CC0-1.0

//! The LOGICAL IDENTIFIER a network-migration mapping run assigns each segment it translates,
//! end to end over HTTP and through the emulator's own Amazon S3.
//!
//! RULE under test. A mapping run assigns every segment it translates one logical identifier
//! of the modelled `LogicalID` form (@length 1..255, @pattern `^[a-zA-Z][a-zA-Z0-9-]*$`,
//! "The logical identifier for the segment in the infrastructure code"); that identifier is
//! the segment's OWN — no two segments of one run share it — it is fixed once the run has
//! translated the segment, so every later read of that segment reports the same one, and it
//! is the name the segment's artifact object carries within the key the listing reports, so a
//! client that composes the artifact's location out of the reported identifier reads an object
//! the object store really holds. The model states no composition for the identifier's text
//! and the service MINTS it per run — nothing the caller supplied determines it, so two runs
//! over identically named constructs carry identifiers of their own — so what this suite pins
//! is the identifier's form and those invariants rather than one run's text.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and the object store is MOUNTED
//! beside this service on one engine — what the assembled emulator does — so the artifact the
//! reported location names is fetched from Amazon S3 itself. The store is reached directly
//! only to carry a stored instant into the past, because waiting for one would make the
//! outcome depend on how fast the host runs.
//!
//! The harness is the one `inventory_import.rs` defines (`Imports`) and the mapping helpers
//! are the ones `network_migration_mapper_segment_artifacts.rs` defines; what that suite pins
//! is the artifact itself (its location, its bytes and its checksum), and
//! `network_migration_mapper_segment_scope_tags.rs` pins what an update to a segment leaves
//! untouched.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::inventory_import::{Imports, BUCKET};
use crate::network_migration_mapper_segment_artifacts::{
    definition_request, mapped_run, member, segments, ARTIFACT_EXTENSION, MAPPER_STAGE,
};

/// The bounds of the modelled `LogicalID`. Source:
/// `smithy_query(query="shape",shape="LogicalID")` → @length 1..255, @pattern
/// `^[a-zA-Z][a-zA-Z0-9-]*$`.
const LOGICAL_ID_MIN: usize = 1;
const LOGICAL_ID_MAX: usize = 255;

/// Whether `value` is one name of the modelled `LogicalID` form: 1 to 255 characters, opening
/// on a letter, and nothing but letters, digits and the one separator that form admits.
///
/// The one place the modelled bounds are stated for a test: every suite that reads a
/// `logicalID` back asks this.
pub(crate) fn is_logical_id(value: &str) -> bool {
    (LOGICAL_ID_MIN..=LOGICAL_ID_MAX).contains(&value.chars().count())
        && value.starts_with(|character: char| character.is_ascii_alphabetic())
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
}

/// The logical identifiers a listing of `definition_id`/`execution_id` reports, in the order
/// the runs translated the segments.
async fn logical_ids(
    emulator: &Imports,
    case: &str,
    definition_id: &str,
    execution_id: &str,
) -> Vec<String> {
    segments(emulator, case, definition_id, execution_id)
        .await
        .iter()
        .map(|item| member(case, item, "logicalID").to_string())
        .collect()
}

/// RULE: every translated segment carries a logical identifier of the modelled form, distinct
/// from every other segment's of its run, the same on every later read, and carried as the
/// name of the segment's artifact object within the reported key — an object the store serves.
///
/// The rows span what the identifier must hold over: how many constructs the plan maps, how
/// those constructs are named (names already of the `LogicalID` form, names carrying
/// characters it does not admit at all, names opening on digits, names of one character), and
/// whether the plan maps a block for a construct.
#[tokio::test]
async fn every_translated_segment_carries_its_own_logical_identifier() {
    /// One row: the case, the source exports the definition names, and the blocks its plan
    /// maps.
    type Row = (
        &'static str,
        &'static [&'static str],
        &'static [(&'static str, &'static str)],
    );

    let rows: [Row; 5] = [
        (
            "one construct, the plan maps the block it covers",
            &["dvs-edge"],
            &[("10.52.0.0/18", "10.60.0.0/18")],
        ),
        (
            "one construct, the plan maps no block for it",
            &["core-switch"],
            &[],
        ),
        (
            "three constructs named alike but for their place",
            &["transit", "transit", "transit"],
            &[],
        ),
        (
            "constructs named with characters the LogicalID form does not admit",
            &["dvs edge", "10-net.core"],
            &[("10.53.0.0/18", "10.61.0.0/18"), ("10.54.0.0/18", "10.62.0.0/18")],
        ),
        ("a construct named by one character", &["n"], &[]),
    ];

    for (case, exports, mappings) in rows {
        let emulator = Imports::new().await;
        let request = definition_request("mapper-logical-id-plan", exports, mappings);
        let (definition_id, execution_id) = mapped_run(&emulator, case, &request).await;

        let listed = segments(&emulator, case, &definition_id, &execution_id).await;
        assert_eq!(
            listed.len(),
            exports.len(),
            "case {case:?}: the run must translate one segment per construct it mapped, got \
             {listed:?}"
        );

        let mut assigned: BTreeSet<String> = BTreeSet::new();
        for item in &listed {
            let logical = member(case, item, "logicalID").to_string();
            assert!(
                is_logical_id(&logical),
                "case {case:?}: expected a logicalID of the modelled form (@length 1..255, \
                 @pattern ^[a-zA-Z][a-zA-Z0-9-]*$), got {logical:?}"
            );
            assert!(
                assigned.insert(logical.clone()),
                "case {case:?}: every segment of a run carries its own logicalID, {logical:?} \
                 repeats in {listed:?}"
            );

            // The artifact the run wrote for this segment is named after the identifier the
            // listing reports for it, under the mapping stage's own prefix: a client composes
            // the artifact's location out of what the listing reports.
            let key = member(case, &item["outputS3Configuration"], "s3Key").to_string();
            let job_id = member(case, item, "jobID");
            assert_eq!(
                key,
                format!(
                    "{definition_id}/{execution_id}/{MAPPER_STAGE}/{job_id}/\
                     {logical}{ARTIFACT_EXTENSION}"
                ),
                "case {case:?}: the artifact key must name the stage, the run and the \
                 segment's own logicalID, got {item:?}"
            );
            let (status, served) = emulator.object_in(BUCKET, &key).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetObject s3://{BUCKET}/{key} expected 200, got {status} with \
                 {served:?}"
            );
        }

        // Reading the listing again reports the same identifiers: the run ASSIGNED them when
        // it translated the segments, so no read mints or moves one.
        let read_again = logical_ids(&emulator, case, &definition_id, &execution_id).await;
        assert_eq!(
            read_again,
            listed
                .iter()
                .map(|item| member(case, item, "logicalID").to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: a later read must report the identifiers the run assigned, got \
             {read_again:?}"
        );
    }
}

/// The words of `names` that a fold of those names would have carried and that a minted
/// identifier could not spell anyway: the runs of two or more letters and digits, in lower
/// case, less those written in the `[0-9a-f]` alphabet a minted body is written in.
fn words_of(names: &[&str]) -> Vec<String> {
    names
        .iter()
        .flat_map(|name| name.split(|character: char| !character.is_ascii_alphanumeric()))
        .filter(|word| word.chars().count() > 1 && !word.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|word| word.to_ascii_lowercase())
        .collect()
}

/// RULE: the identifier a run assigns a segment is MINTED per run — nothing the caller
/// supplied determines it, so two runs over identically named constructs report identifiers
/// of their own, no reported identifier carries the name of the construct the segment was
/// translated from, and neither does the artifact key composed from it.
///
/// The rows span what the construct's name generalises over: a name already of the
/// `LogicalID` form, one carrying characters that form does not admit at all, several
/// constructs named alike, and a name of one character.
#[tokio::test]
async fn a_segments_identifier_is_minted_rather_than_folded_out_of_the_constructs_name() {
    /// One row: the case and the source exports each definition names.
    type Row = (&'static str, &'static [&'static str]);

    let rows: [Row; 4] = [
        ("one construct named as the form writes one", &["dvs-edge"]),
        (
            "a construct named with characters the form does not admit",
            &["dvs edge"],
        ),
        (
            "three constructs named alike",
            &["transit", "transit", "transit"],
        ),
        ("a construct named by one character", &["n"]),
    ];

    for (case, exports) in rows {
        let emulator = Imports::new().await;
        // Two definitions naming the SAME constructs: what tells their segments' identifiers
        // apart can only be the minting, since every value the caller supplied is the same.
        let first = mapped_run(
            &emulator,
            case,
            &definition_request("mapper-minted-first", exports, &[]),
        )
        .await;
        let second = mapped_run(
            &emulator,
            case,
            &definition_request("mapper-minted-second", exports, &[]),
        )
        .await;

        let folded = words_of(exports);
        let mut reported: Vec<Vec<String>> = Vec::new();
        for (definition_id, execution_id) in [&first, &second] {
            let listed = segments(&emulator, case, definition_id, execution_id).await;
            assert_eq!(
                listed.len(),
                exports.len(),
                "case {case:?}: the run must translate one segment per construct it mapped, \
                 got {listed:?}"
            );
            for item in &listed {
                let logical = member(case, item, "logicalID").to_string();
                assert!(
                    is_logical_id(&logical),
                    "case {case:?}: expected a logicalID of the modelled form, got {logical:?}"
                );
                let key = member(case, &item["outputS3Configuration"], "s3Key").to_string();
                for word in &folded {
                    assert!(
                        !logical.to_ascii_lowercase().contains(word),
                        "case {case:?}: expected a minted logicalID carrying nothing of the \
                         construct's name {word:?}, got {logical:?}"
                    );
                    assert!(
                        !key.to_ascii_lowercase().contains(word),
                        "case {case:?}: expected an artifact key composed of minted values \
                         alone, carrying nothing of the construct's name {word:?}, got {key:?}"
                    );
                }
            }
            reported.push(
                listed
                    .iter()
                    .map(|item| member(case, item, "logicalID").to_string())
                    .collect(),
            );
        }

        let shared: Vec<&String> = reported[0]
            .iter()
            .filter(|logical| reported[1].contains(logical))
            .collect();
        assert!(
            shared.is_empty(),
            "case {case:?}: two runs over the same constructs must each report identifiers of \
             their own, {shared:?} is reported for both {:?} and {:?}",
            reported[0],
            reported[1]
        );
    }
}

/// RULE: the identifiers one run assigns are its own — a second run of a second definition
/// over the same constructs reports identifiers of the same form for its own segments, and
/// each run's artifact keys are named after the identifiers that run reports.
#[tokio::test]
async fn a_second_run_reports_the_identifiers_of_its_own_segments() {
    let case = "two definitions mapping the same constructs";
    let emulator = Imports::new().await;
    let exports: [&str; 2] = ["dvs-edge", "core-switch"];

    let first = mapped_run(
        &emulator,
        case,
        &definition_request("mapper-logical-id-first", &exports, &[]),
    )
    .await;
    let second = mapped_run(
        &emulator,
        case,
        &definition_request("mapper-logical-id-second", &exports, &[]),
    )
    .await;
    assert_ne!(
        first.0, second.0,
        "case {case:?}: the two definitions must be distinct, got {first:?} and {second:?}"
    );

    for (definition_id, execution_id) in [&first, &second] {
        let listed = segments(&emulator, case, definition_id, execution_id).await;
        assert_eq!(
            listed.len(),
            exports.len(),
            "case {case:?}: each run translates one segment per construct, got {listed:?}"
        );
        for item in &listed {
            let logical = member(case, item, "logicalID");
            assert!(
                is_logical_id(logical),
                "case {case:?}: expected a logicalID of the modelled form, got {logical:?}"
            );
            let key = member(case, &item["outputS3Configuration"], "s3Key");
            assert!(
                key.ends_with(&format!("{logical}{ARTIFACT_EXTENSION}"))
                    && key.starts_with(&format!("{definition_id}/{execution_id}/{MAPPER_STAGE}/")),
                "case {case:?}: the artifact key of a segment of {definition_id}/{execution_id} \
                 must name that run and the segment's own logicalID, got {key:?}"
            );
            let (status, served) = emulator.object_in(BUCKET, key).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetObject s3://{BUCKET}/{key} expected 200, got {status} with \
                 {served:?}"
            );
        }
    }

    // Nothing the second run translated is reported for the first: one run's identifiers name
    // one run's segments.
    let listing = json!({
        "networkMigrationDefinitionID": first.0,
        "networkMigrationExecutionID": second.1,
    });
    let (status, body): (u16, Value) = emulator
        .call(
            "network-migration/ListNetworkMigrationMapperSegments",
            &listing,
        )
        .await;
    assert_eq!(
        status, 404,
        "case {case:?}: an execution of another definition is no execution of this one, got \
         {status} with {body:?}"
    );
}
