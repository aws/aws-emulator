// SPDX-License-Identifier: CC0-1.0

//! `ListControlMappings`: what a control maps to is exactly what the catalog records
//! for it.
//!
//! The rule these tests pin is one sentence: the operation reports, for the controls a
//! filter admits, every control-mapping record the catalog holds — the common control
//! the control implements, each published compliance-framework item it satisfies and
//! each control it relates to, with the relation — and a filter that admits no control
//! reports nothing. So each test is a TABLE over the catalog the service serves (every
//! published control, every mapping kind, every ARN form) and compares the wire
//! response against the records in `crate::state`, rather than against one response
//! written out by hand: a projection that stopped reading state would fail every row.
//!
//! The harness (`Emulator`, `drain`, `error_code`) is the one `control_catalog.rs`
//! already drives the service through — the same `MultiServiceRouter` front door.
//!
//! The last two tests pin where those records come FROM: a control's mapping set is the
//! set the catalog PUBLISHES for it, so a control whose published set the catalog records
//! reports exactly those rows, in the order they are published and with each row's
//! `MappingType` the one the published row carries; every other published control reports
//! the cross-walk of the objective it implements. Their expectations are written out by
//! hand from the published mapping table, so a set regenerated from something else fails
//! them.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};
use service_com_amazonaws_controlcatalog_controlcatalog::state::{
    catalog_published_control_arns, controls_without_a_published_common_control,
    mapping_only_common_control_arns, published_mapping_control_arns,
    ComAmazonawsControlcatalogControlcatalogState as Catalog, ControlMappingRecord,
    MappingDetails, PUBLISHED_FRAMEWORKS,
};

use crate::control_catalog::{catalog_arn, catalog_kind_arn, drain, error_code, Emulator};

/// The route `ListControlMappings` is bound to, and the member carrying its items
/// (`POST /list-control-mappings`, `ControlMappings`).
///
/// `pub(crate)` so the sibling suites in this test target (see `tests/all.rs`) address
/// the operation through the one route rather than spelling it again.
pub(crate) const MAPPINGS_PATH: &str = "/list-control-mappings";
pub(crate) const MAPPINGS_KEY: &str = "ControlMappings";

/// Every value the modeled `MappingType` enum declares.
///
/// `pub(crate)` so the sibling suites in this test target (see `tests/all.rs`) read the
/// one list rather than keeping a second copy of it.
pub(crate) const MAPPING_TYPES: [&str; 3] = ["FRAMEWORK", "COMMON_CONTROL", "RELATED_CONTROL"];

/// Every value the modeled `ControlRelationType` enum declares.
///
/// `pub(crate)` so the sibling suites in this test target (see `tests/all.rs`) read the
/// one list rather than keeping a second copy of it.
pub(crate) const RELATION_TYPES: [&str; 3] = ["COMPLEMENTARY", "ALTERNATIVE", "MUTUALLY_EXCLUSIVE"];

/// Project a stored mapping record into the JSON the wire carries for the modeled
/// `ControlMapping`: the `Mapping` union is serialized as the single member naming the
/// mapping's kind, and `RelatedControl.ControlArn` is optional, so it appears only
/// when the record holds one.
fn wire(record: &ControlMappingRecord) -> Value {
    let mapping = match &record.mapping {
        MappingDetails::Framework { name, item } => {
            json!({"Framework": {"Name": name, "Item": item}})
        }
        MappingDetails::CommonControl { common_control_arn } => {
            json!({"CommonControl": {"CommonControlArn": common_control_arn}})
        }
        MappingDetails::RelatedControl {
            control_arn,
            relation_type,
        } => {
            let mut details = Map::new();
            if let Some(control_arn) = control_arn {
                details.insert("ControlArn".to_string(), json!(control_arn));
            }
            details.insert("RelationType".to_string(), json!(relation_type));
            json!({"RelatedControl": Value::Object(details)})
        }
    };
    json!({
        "ControlArn": record.control_arn,
        "MappingType": record.mapping_type(),
        "Mapping": mapping,
    })
}

/// Every mapping the catalog records, in the stable order the store keeps them in.
fn recorded(catalog: &Catalog) -> Vec<Value> {
    catalog.control_mappings.values().map(wire).collect()
}

/// Every control the catalog publishes reports the mapping set the catalog records for
/// it — the whole set, and only that control's share of it — whatever page size the
/// caller asks for.
#[tokio::test]
async fn every_published_control_reports_the_mapping_set_the_catalog_records() {
    let emulator = Emulator::new();
    let catalog = Catalog::default();
    let all = recorded(&catalog);
    assert!(
        !all.is_empty(),
        "case catalog: the catalog must record control mappings for its controls"
    );

    let mut covered = 0usize;
    let mut common_control_rows = 0usize;
    // The controls whose implemented common control the catalog publishes no identifier
    // for: each of those reports no COMMON_CONTROL row, and every other cross-walked
    // control reports one. Read from the state seam rather than restated here, so the
    // assertion below is an iff against the catalog's own census.
    let without_a_published_common_control = controls_without_a_published_common_control();
    // One row per control ARN the catalog publishes mapping content for: the controls whose
    // record it serves, the ones it publishes a set for without this emulator holding that
    // record, and the ones a published RELATED_CONTROL row names (`state::
    // catalog_published_control_arns`) — a set is published per control ARN, so the filter
    // has to answer for each. The page sizes walk the same filtered sequence one mapping at
    // a time, three at a time and in a single page.
    let mapped = catalog_published_control_arns();
    for control_arn in mapped {
        let expected: Vec<Value> = catalog
            .control_mappings
            .values()
            .filter(|record| &record.control_arn == control_arn)
            .map(wire)
            .collect();
        assert!(
            !expected.is_empty(),
            "case control {control_arn}: a control the catalog publishes mapping content for \
             must have a recorded mapping set"
        );
        let body = format!(r#"{{"Filter":{{"ControlArns":["{control_arn}"]}}}}"#);
        for page_size in [None, Some(1u32), Some(3)] {
            let reported = drain(&emulator, MAPPINGS_PATH, MAPPINGS_KEY, page_size, &body).await;
            assert_eq!(
                reported,
                expected,
                "case control {control_arn} maxResults={page_size:?}: expected the {} \
                 mapping(s) the catalog records, got {reported:?}",
                expected.len()
            );
        }
        covered += expected.len();

        // A control whose record the catalog serves reports a set spanning the kinds the
        // catalog has to answer for: a control served from the cross-walk of the objective
        // it implements reports the common control it implements WHEREVER the catalog's own
        // identifier for that common control is held — the library serves it, so the row
        // resolves — and every such control satisfies items in more than one published
        // compliance framework (a control is cross-walked into several frameworks, so a
        // single framework row cannot represent its coverage). A control whose implemented
        // common control cannot be named by the identifier the catalog publishes reports no
        // COMMON_CONTROL row at all rather than one naming an ARN the catalog never issued,
        // so the rows are counted here and the population is asserted after the loop. A
        // control whose own published set the catalog records carries whatever that
        // publication carries, which is none of a kind whose row names a resource this
        // catalog publishes no identifier for.
        if !catalog.controls.contains_key(control_arn) {
            continue;
        }
        let kinds: BTreeSet<&str> = expected
            .iter()
            .filter_map(|mapping| mapping["MappingType"].as_str())
            .collect();
        if kinds.contains("COMMON_CONTROL") {
            common_control_rows += 1;
        } else {
            assert!(
                published_mapping_control_arns().contains(control_arn)
                    || without_a_published_common_control.contains(control_arn),
                "case control {control_arn}: expected a COMMON_CONTROL mapping, got kinds \
                 {kinds:?}"
            );
        }
        let frameworks: BTreeSet<&str> = expected
            .iter()
            .filter_map(|mapping| mapping["Mapping"]["Framework"]["Name"].as_str())
            .collect();
        assert!(
            frameworks.len() >= 2,
            "case control {control_arn}: expected items in at least two published \
             frameworks, got {frameworks:?}"
        );
    }

    // The per-control filters partition the catalog's mappings: nothing is reported
    // for a control other than its own, and nothing is left unreported.
    assert_eq!(
        covered,
        all.len(),
        "case catalog: the per-control filters must account for every recorded mapping, \
         covered {covered} of {}",
        all.len()
    );
    assert!(
        common_control_rows > 0,
        "case catalog: controls served from the cross-walk of the objective they implement \
         must report the common control they implement wherever the catalog's own \
         identifier for it is held, got no COMMON_CONTROL row at all"
    );
}

/// Each mapping kind the model declares round-trips through its own filter, and every
/// relation the catalog records is a modeled `ControlRelationType`.
#[tokio::test]
async fn every_mapping_kind_round_trips_through_its_own_filter() {
    let emulator = Emulator::new();
    let catalog = Catalog::default();

    // One row per modelled MappingType: every kind the model declares must be recorded
    // by the catalog and must come back through its own filter, and only that kind.
    let mut covered = 0usize;
    for mapping_type in MAPPING_TYPES {
        let expected: Vec<Value> = catalog
            .control_mappings
            .values()
            .filter(|record| record.mapping_type() == mapping_type)
            .map(wire)
            .collect();
        let body = format!(r#"{{"Filter":{{"MappingTypes":["{mapping_type}"]}}}}"#);
        let reported = drain(&emulator, MAPPINGS_PATH, MAPPINGS_KEY, Some(2), &body).await;
        assert_eq!(
            reported,
            expected,
            "case mapping type {mapping_type}: expected the {} mapping(s) the catalog records \
             of that kind, got {reported:?}",
            expected.len()
        );
        assert!(
            !expected.is_empty(),
            "case mapping type {mapping_type}: the catalog must record mappings of every \
             kind the model declares"
        );
        covered += expected.len();
    }
    assert_eq!(
        covered,
        catalog.control_mappings.len(),
        "case catalog: the per-kind filters must account for every recorded mapping"
    );

    // One row per common control the catalog publishes: the filter admits exactly the
    // mappings to it.
    for common_control_arn in catalog.common_controls.keys() {
        let expected: Vec<Value> = catalog
            .control_mappings
            .values()
            .filter(|record| match &record.mapping {
                MappingDetails::CommonControl {
                    common_control_arn: target,
                } => target == common_control_arn,
                _ => false,
            })
            .map(wire)
            .collect();
        let body = format!(r#"{{"Filter":{{"CommonControlArns":["{common_control_arn}"]}}}}"#);
        let reported = drain(&emulator, MAPPINGS_PATH, MAPPINGS_KEY, None, &body).await;
        assert_eq!(
            reported, expected,
            "case common control {common_control_arn}: expected exactly the mappings to it, \
             got {reported:?}"
        );
    }

    // Every relation the catalog records is a modeled value, each names a control the
    // catalog publishes, and more than one relation is recorded — a catalog that only
    // ever says COMPLEMENTARY cannot express alternatives.
    let relations: BTreeSet<&str> = catalog
        .control_mappings
        .values()
        .filter_map(|record| match &record.mapping {
            MappingDetails::RelatedControl {
                control_arn,
                relation_type,
            } => {
                let target = control_arn.as_deref().unwrap_or_default();
                assert!(
                    catalog_published_control_arns().iter().any(|arn| arn == target),
                    "case relation on {}: related control {target} is named by no identifier \
                     the catalog publishes",
                    record.control_arn
                );
                Some(relation_type.as_str())
            }
            _ => None,
        })
        .collect();
    for relation in &relations {
        assert!(
            RELATION_TYPES.contains(relation),
            "case relation {relation}: not a modeled ControlRelationType {RELATION_TYPES:?}"
        );
    }
    assert!(
        relations.len() >= 2,
        "case catalog: expected more than one recorded relation type, got {relations:?}"
    );
}

/// A filter that admits no published control reports nothing, and an ARN outside the
/// modeled `ControlArn` shape is refused.
///
/// `ControlMappingFilter.ControlArns` is documented as "only mappings associated with
/// these controls are returned": the member NARROWS the recorded set, it does not
/// assert that the control exists. So a well-formed control ARN the catalog does not
/// publish selects no record and the operation answers 200 with an empty
/// `ControlMappings` list — it is `GetControl`, whose contract is to read one control,
/// that refuses such an ARN with its modeled `ResourceNotFoundException`. An ARN that
/// breaks `ControlArn`'s own `@length 34..2048` is refused by the boundary validator
/// before any filtering happens.
#[tokio::test]
async fn a_control_arn_the_catalog_does_not_publish_selects_no_mapping() {
    let emulator = Emulator::new();

    // The shortest ARN ControlArn's @length 34..2048 admits: the catalog ARN prefix
    // (33 characters) plus a one-character identifier.
    let shortest = "arn:aws:controlcatalog:::control/x";
    assert_eq!(
        shortest.len(),
        34,
        "case shortest ARN: ControlArn's modeled minimum is 34 characters"
    );

    // Rows differ in ARN form: the catalog form, another partition, the Control Tower
    // form, and the published lower length bound.
    let unpublished: [(&str, &str); 4] = [
        (
            "a catalog ARN this catalog does not publish",
            // An identifier no published control carries: an ARN the catalog DOES
            // publish resolves, so it cannot stand for the unpublished case.
            "arn:aws:controlcatalog:::control/notapublishedcontrolid001",
        ),
        (
            "a catalog ARN in another partition",
            "arn:aws-us-gov:controlcatalog:::control/9zzmjz4xlyw8nk3xb7qm5tfd1",
        ),
        (
            "a Control Tower ARN naming no control",
            "arn:aws:controltower:eu-west-1::control/AWS-GR_NOT_A_REAL_CONTROL",
        ),
        ("the shortest ARN ControlArn admits", shortest),
    ];
    for (case, arn) in unpublished {
        let body = format!(r#"{{"Filter":{{"ControlArns":["{arn}"]}}}}"#);
        let response = emulator.ok(MAPPINGS_PATH, &body).await;
        assert_eq!(
            response[MAPPINGS_KEY],
            json!([]),
            "case {case} ({arn}): expected an empty {MAPPINGS_KEY} list, got {response:?}"
        );
        assert!(
            response.get("NextToken").is_none(),
            "case {case} ({arn}): an empty page must carry no NextToken, got {response:?}"
        );

        // The same ARN read through GetControl is the modeled refusal, which is how a
        // caller tells "no such control" from "this control maps to nothing".
        let (status, read) = emulator
            .post("/get-control", &format!(r#"{{"ControlArn":"{arn}"}}"#))
            .await;
        assert_eq!(
            status, 404,
            "case {case} ({arn}): expected GetControl to answer 404, got {status} with {read:?}"
        );
        assert_eq!(
            error_code(&read),
            "ResourceNotFoundException",
            "case {case} ({arn}): expected a ResourceNotFoundException, got {read:?}"
        );
    }

    // One character past each published bound of ControlArn's @length 34..2048, and a
    // filter list past the @length 1..1 ControlMappingFilter declares.
    let too_short = &shortest[..33];
    let too_long = format!("arn:aws:controlcatalog:::control/{}", "a".repeat(2016));
    assert_eq!(
        too_long.len(),
        2049,
        "case longest ARN: ControlArn's modeled maximum is 2048 characters"
    );
    let published = Catalog::default()
        .controls
        .keys()
        .next()
        .cloned()
        .expect("the catalog publishes controls");
    let refused: [(&str, String); 3] = [
        (
            "one character short of ControlArn's minimum",
            format!(r#"{{"Filter":{{"ControlArns":["{too_short}"]}}}}"#),
        ),
        (
            "one character past ControlArn's maximum",
            format!(r#"{{"Filter":{{"ControlArns":["{too_long}"]}}}}"#),
        ),
        (
            "two ARNs where the filter admits one",
            format!(r#"{{"Filter":{{"ControlArns":["{published}","{published}"]}}}}"#),
        ),
    ];
    for (case, body) in refused {
        let (status, response) = emulator.post(MAPPINGS_PATH, &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case}: expected a ValidationException, got {response:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Where a control's mapping rows come from
// ---------------------------------------------------------------------------

/// One mapping row the Control Catalog publishes for a control.
#[derive(Debug)]
enum PublishedRow {
    /// A FRAMEWORK row: the designator the catalog publishes the framework under, and
    /// that framework's own identifier for the requirement.
    Framework(&'static str, &'static str),
    /// A COMMON_CONTROL row, by the identifier the catalog publishes the common control's
    /// ARN under — the identifier the row has to carry for a client to join the mapping to
    /// the common-control taxonomy, whether or not this emulator also holds that common
    /// control's own published entry.
    CommonControl(&'static str),
    /// A RELATED_CONTROL row: the opaque identifier the catalog publishes the related
    /// control's ARN under, and the relation it publishes between the two.
    RelatedControl(&'static str, &'static str),
}

/// The mapping rows the catalog publishes for one control, in publication order, keyed by
/// the catalog designator the control is published under.
///
/// Source: the Control Catalog's own published control-mapping table — the rows
/// `ListControlMappings` returns for each of these controls. Written out here so the
/// served sequence is compared against the publication rather than against the table the
/// service reads it from, and spanning the forms a client joins on: a framework read at a
/// current edition and at the edition before it (`PCI-DSS-v4.0` 8.2.1 and `PCI-DSS-v3.2.1`
/// 8.6), the same standard read at two parts of itself (`ISO-IEC-27001:2013-Annex-A`
/// A.9.4.1 and `ISO-IEC-27001:2022-Annex-A` 8.15), two publications composed of one
/// control catalogue naming the same control (`FedRAMP-r4` and
/// `CCCS-Medium-Cloud-Control-May-2019`, both AC-12), two requirements of one framework
/// (`FedRAMP-r4` AC-12 and AC-3), a control enhancement in the numbering the publication
/// gives its enhancements (`NIST-SP-800-53-r5` SC-7(3)), one framework stating three
/// requirements for one control (`CRI-Profile-v2.2`), and the COMMON_CONTROL row in the
/// place it is published rather than grouped with its kind.
const PUBLISHED_MAPPING_SETS: &[(&str, &[PublishedRow])] = &[
    (
        "CONFIG.COGNITO-IDP.DT.1",
        &[
            PublishedRow::Framework("NIST-CSF-v1.1", "PR.AC-4"),
            PublishedRow::Framework("PCI-DSS-v4.0.1", "8.2.5"),
            PublishedRow::Framework("CIS-v7.1", "16.3"),
            PublishedRow::Framework("PCI-DSS-v4.0", "8.2.1"),
            PublishedRow::Framework("PCI-DSS-v3.2.1", "8.6"),
            PublishedRow::Framework("FedRAMP-r4", "AC-12"),
            PublishedRow::Framework("PCI-DSS-v4.0.1", "8.3.3"),
            PublishedRow::Framework("FedRAMP-r4", "AC-3"),
            PublishedRow::Framework("ISO-IEC-27001:2013-Annex-A", "A.9.4.1"),
            PublishedRow::Framework("NIST-SP-800-171-r2", "3.1.2"),
            PublishedRow::Framework("CIS-v7.1", "14.6"),
            PublishedRow::Framework("CCCS-Medium-Cloud-Control-May-2019", "AC-3"),
            PublishedRow::Framework("PCI-DSS-v4.0", "8.3.3"),
            PublishedRow::Framework("FedRAMP-r5", "AC-12"),
            // [14] The related control the publication names in this place, which the
            // catalog publishes this control as an ALTERNATIVE to.
            PublishedRow::RelatedControl("2gs4kuel872d33kk0902oapl7", "ALTERNATIVE"),
            PublishedRow::Framework("NIST-SP-800-53-r5", "AC-3"),
            PublishedRow::Framework("NIST-SP-800-53-r5", "AC-12"),
            PublishedRow::Framework("ISO-IEC-27001:2013-Annex-A", "A.9.2.3"),
            PublishedRow::Framework("PCI-DSS-v3.2.1", "8.2"),
            PublishedRow::Framework("PCI-DSS-v4.0", "8.2.5"),
            PublishedRow::CommonControl("8vtkbmh266wkjbvuxcy20tfa2"),
            PublishedRow::Framework("PCI-DSS-v4.0.1", "8.2.1"),
            PublishedRow::Framework("AWS-WAF-v10", "SEC08-BP04"),
            PublishedRow::Framework("CCCS-Medium-Cloud-Control-May-2019", "AC-12"),
            PublishedRow::Framework("CMMC-Level2", "AC.L2-3.1.2"),
            PublishedRow::Framework("PCI-DSS-v3.2.1", "6.5.10"),
            PublishedRow::Framework("CRI-Profile-v2.2", "PR.AA-03.01"),
            PublishedRow::Framework("SSAE-18-SOC-2-Oct-2023", "CC6.1"),
            // [28] onwards: the last five rows of the publication, the
            // access-enforcement control of the control catalogue read at the revision-5
            // baseline among them.
            PublishedRow::Framework("FedRAMP-r5", "AC-3"),
            PublishedRow::Framework("AWS-WAF-v10", "SEC02-BP01"),
            PublishedRow::Framework("CRI-Profile-v2.2", "PR.AA-01.01"),
            PublishedRow::Framework("NIST-SP-800-171-r2", "3.1.1"),
            PublishedRow::Framework("CMMC-Level2", "AC.L2-3.1.1"),
        ],
    ),
    (
        "SH.REDSHIFT-SERVERLESS.DT.3",
        &[
            PublishedRow::Framework("CRI-Profile-v2.2", "PR.IR-01.03"),
            PublishedRow::Framework("CRI-Profile-v2.2", "PR.AA-03.02"),
            PublishedRow::Framework("ISO-IEC-27001:2022-Annex-A", "8.22"),
            PublishedRow::Framework("NIST-SP-800-53-r5", "SC-7"),
            PublishedRow::Framework("CIS-v8.0", "3.3"),
            // [5] The COMMON_CONTROL row the publication names in this place, over a common
            // control this emulator holds no published entry of: the row carries the
            // identifier the catalog publishes that common control under.
            PublishedRow::CommonControl("1d01qjgc798y7qvapb22amb3a"),
            PublishedRow::Framework("PCI-DSS-v4.0.1", "1.3.1"),
            PublishedRow::Framework("NIST-SP-800-53-r5", "SC-7(3)"),
            PublishedRow::Framework("AWS-WAF-v10", "SEC05-BP02"),
            PublishedRow::Framework("CMMC-Level2", "AC.L2-3.1.3"),
            PublishedRow::Framework("ACSC-ISM-02-Mar-2023", "ISM-1182"),
            // The related control the publication names in the place after it.
            PublishedRow::RelatedControl("6a9yf7cegptk35qdpp1a67h8y", "ALTERNATIVE"),
            PublishedRow::Framework("CCCS-Medium-Cloud-Control-May-2019", "SC-7(3)"),
            PublishedRow::Framework("ACSC-ISM-02-Mar-2023", "ISM-1181"),
            PublishedRow::Framework("CRI-Profile-v2.2", "PR.AA-01.02"),
            PublishedRow::Framework("FedRAMP-r5", "SC-7 (3)"),
            PublishedRow::Framework("ACSC-Essential-Eight-Nov-2022", "ACSC-EE-ML3-5.4"),
            PublishedRow::Framework("CRI-Profile-v2.2", "PR.DS-01.02"),
            PublishedRow::Framework("CRI-Profile-v2.2", "PR.DS-01.01"),
            PublishedRow::Framework("NIST-SP-800-171-r2", "3.1.3"),
            PublishedRow::Framework("NIST-SP-800-171-r2", "3.13.1"),
            PublishedRow::Framework("FedRAMP-r4", "SC-7 (5)"),
            PublishedRow::Framework("FedRAMP-r4", "SC-7 (3)"),
            PublishedRow::Framework("CCCS-Medium-Cloud-Control-May-2019", "SC-7(5)"),
            // Further rows of the publication: the CRI Profile's statement on access
            // permissions, the requirement over inbound traffic from untrusted networks as
            // the 4.0.1 edition numbers it, and a second COMMON_CONTROL row, over the
            // common control the catalog publishes this control against for the access it
            // grants to data.
            PublishedRow::Framework("CRI-Profile-v2.2", "PR.AA-05.01"),
            PublishedRow::Framework("PCI-DSS-v4.0.1", "1.4.2"),
            PublishedRow::CommonControl("epec2gl08tc9h34eje10vywyo"),
        ],
    ),
    (
        "CONFIG.EC2.DT.1",
        &[
            PublishedRow::Framework("PCI-DSS-v4.0.1", "10.4.2"),
            PublishedRow::Framework("ISO-IEC-27001:2022-Annex-A", "8.9"),
            // [2] The COMMON_CONTROL row the publication names in this place.
            PublishedRow::CommonControl("be13otgkbmy60qc52qmdvq7ko"),
            // [3] The related control the publication names in this place, which the
            // catalog publishes this control as a COMPLEMENTARY to.
            PublishedRow::RelatedControl("ywt2dac1mdoeffk216hldg2q", "COMPLEMENTARY"),
            PublishedRow::Framework("CRI-Profile-v2.2", "PR.PS-04.02"),
            PublishedRow::Framework("CRI-Profile-v2.2", "DE.AE-03.01"),
            PublishedRow::Framework("ISO-IEC-27001:2022-Annex-A", "8.15"),
            PublishedRow::Framework("ISO-IEC-27001:2022-Annex-A", "8.16"),
            PublishedRow::Framework("CRI-Profile-v2.2", "PR.IR-04.01"),
            PublishedRow::Framework("PCI-DSS-v4.0", "10.4.2"),
        ],
    ),
    // The retention a Kinesis data stream holds its records for: one framework stating two
    // of its requirements for the control (`CRI-Profile-v2.2`), a requirement read at each
    // edition the catalog publishes it under (`PCI-DSS-v4.0.1`, `PCI-DSS-v4.0` and
    // `PCI-DSS-v3.2.1`), and the COMMON_CONTROL row published after the framework rows.
    (
        "CONFIG.KINESIS.DT.1",
        &[
            PublishedRow::Framework("CRI-Profile-v2.2", "PR.PS-04.01"),
            PublishedRow::Framework("CRI-Profile-v2.2", "PR.PS-04.03"),
            PublishedRow::Framework("NIST-CSF-v1.1", "PR.IP-6"),
            PublishedRow::Framework("CIS-v8.0", "3.4"),
            PublishedRow::Framework("CCCS-Medium-Cloud-Control-May-2019", "SI-12"),
            PublishedRow::Framework("SSAE-18-SOC-2-Oct-2023", "C1.1"),
            PublishedRow::Framework("PCI-DSS-v4.0.1", "3.2.1"),
            PublishedRow::CommonControl("cka0tukunopu3vqts04wqfq2z"),
            // [8] The related control the publication names in this place.
            PublishedRow::RelatedControl("bmnq0zblbrnn2ee921xh24pn2", "ALTERNATIVE"),
            PublishedRow::Framework("FedRAMP-r4", "SI-12"),
            PublishedRow::Framework("NIST-SP-800-53-r5", "SI-12"),
            PublishedRow::Framework("FedRAMP-r5", "SI-12"),
            PublishedRow::Framework("PCI-DSS-v4.0", "3.2.1"),
            PublishedRow::Framework("PCI-DSS-v3.2.1", "3.1"),
        ],
    ),
    // The security-group rule that opens a remote administration port to the internet: a
    // control enhancement spelled as the baseline that lists it spells its enhancements
    // (`FedRAMP-r5` and `FedRAMP-r4`, both SC-7 (5)), a benchmark read at the edition the
    // catalog cross-walks the control at (`CIS-AWS-Benchmark-v1.2`), two relations the
    // publication names in places of its own, and a COMMON_CONTROL row over a common control
    // this emulator holds no published entry of.
    (
        "CT.EC2.PR.4",
        &[
            PublishedRow::Framework("FedRAMP-r5", "SC-7 (5)"),
            PublishedRow::Framework("NIST-CSF-v1.1", "PR.AC-5"),
            PublishedRow::Framework("CIS-AWS-Benchmark-v1.2", "4.2"),
            PublishedRow::Framework("FedRAMP-r5", "SC-7"),
            PublishedRow::Framework("FedRAMP-r4", "SC-7 (5)"),
            PublishedRow::Framework("PCI-DSS-v4.0", "1.3.1"),
            PublishedRow::Framework("PCI-DSS-v4.0.1", "1.3.2"),
            PublishedRow::Framework("FedRAMP-r5", "AC-4"),
            PublishedRow::Framework("CIS-v7.1", "12.4"),
            // [9] A related control the publication names in this place.
            PublishedRow::RelatedControl("df2ta5ytg2zatj1q7y5e09u32", "COMPLEMENTARY"),
            PublishedRow::Framework("CIS-v8.0", "12.2"),
            // [11] The related control the publication names in this place, which the
            // catalog publishes this proactive control as a COMPLEMENTARY to.
            PublishedRow::RelatedControl("5z82gribzptw1rdfcau8z9z7w", "COMPLEMENTARY"),
            PublishedRow::Framework("FedRAMP-r4", "SC-7"),
            PublishedRow::Framework("CIS-v8.0", "4.4"),
            PublishedRow::Framework("NIST-SP-800-53-r5", "SC-7"),
            PublishedRow::CommonControl("9vdb29o7zzu3aiwpqh5m35gvq"),
            // Further rows of the publication: a further ISM control of the dated profile,
            // the benchmark recommendation before the one at [2], and a second
            // COMMON_CONTROL row, over a common control this emulator holds no published
            // entry of.
            PublishedRow::Framework("ACSC-ISM-02-Mar-2023", "ISM-1627"),
            PublishedRow::Framework("CIS-AWS-Benchmark-v1.2", "4.1"),
            PublishedRow::CommonControl("9b2ix5ogwa1b85c81k028juod"),
        ],
    ),
];

/// A control whose published mapping set the catalog records reports exactly those rows,
/// in the order they are published, whatever page size the caller asks for.
///
/// A row's `MappingType` is the published row's kind — so a FRAMEWORK row published first
/// is reported first, rather than after every COMMON_CONTROL row — and a FRAMEWORK row
/// carries the published designator and item, not an item derived from the objective the
/// control implements.
#[tokio::test]
async fn a_control_reports_the_mapping_rows_the_catalog_publishes_for_it() {
    let emulator = Emulator::new();
    let catalog = Catalog::default();
    let common_controls: BTreeSet<&str> = catalog
        .common_controls
        .keys()
        .map(String::as_str)
        .collect();
    // The common controls a published row names by the identifier the catalog publishes them
    // under without this emulator holding their own published entry.
    let published_common_controls = mapping_only_common_control_arns();

    // The table's rows are the controls the catalog records a published mapping set for;
    // checking the two agree is what keeps a set added to the service from going
    // unchecked here.
    let recorded = published_mapping_control_arns();
    assert_eq!(
        recorded.len(),
        PUBLISHED_MAPPING_SETS.len(),
        "case catalog: the catalog records {} published mapping set(s) and this table \
         describes {}",
        recorded.len(),
        PUBLISHED_MAPPING_SETS.len()
    );

    for (designator, published) in PUBLISHED_MAPPING_SETS {
        let control = catalog
            .controls
            .values()
            .find(|control| control.aliases.iter().any(|alias| alias == designator))
            .unwrap_or_else(|| panic!("case {designator}: the catalog publishes this control"));
        assert!(
            recorded.contains(&control.arn),
            "case {designator}: {} must be served from the published mapping table, the \
             catalog records sets for {recorded:?}",
            control.arn
        );

        let body = format!(r#"{{"Filter":{{"ControlArns":["{}"]}}}}"#, control.arn);
        // The page sizes walk the same published sequence one row at a time, three at a
        // time and in a single page: an order that only holds within one page is not an
        // order.
        for page_size in [None, Some(1u32), Some(3)] {
            let reported = drain(&emulator, MAPPINGS_PATH, MAPPINGS_KEY, page_size, &body).await;
            // A relation the catalog publishes with the PAIR it holds between rather than
            // in this control's set is reported after the published rows, so the published
            // sequence is the leading rows and every row past it is one of those relations:
            // a set that served an extra FRAMEWORK or COMMON_CONTROL row, or an extra row
            // of its own publication, fails here.
            for (position, extra) in reported.iter().skip(published.len()).enumerate() {
                let case = format!(
                    "{designator} maxResults={page_size:?} row {}",
                    published.len() + position
                );
                assert_eq!(
                    extra["MappingType"].as_str(),
                    Some("RELATED_CONTROL"),
                    "case {case}: only a relation recorded with the pair it holds between \
                     is served past the published set, got {extra:?}"
                );
                // Such a pair is recorded between two controls whose records the catalog
                // serves, so the row names one of those — not a control the catalog
                // publishes only mapping content for, which would mean the published set
                // itself served a row past the publication.
                let target = extra["Mapping"]["RelatedControl"]["ControlArn"]
                    .as_str()
                    .unwrap_or_default();
                assert!(
                    catalog.controls.contains_key(target),
                    "case {case}: a relation recorded with its pair names a control the \
                     catalog publishes a record of, got {target}"
                );
            }
            let reported: Vec<&Value> = reported.iter().take(published.len()).collect();
            assert_eq!(
                reported.len(),
                published.len(),
                "case {designator} maxResults={page_size:?}: expected the {} published \
                 row(s), got {reported:?}",
                published.len()
            );
            for (position, (expected, mapping)) in published.iter().zip(&reported).enumerate() {
                let case = format!("{designator} maxResults={page_size:?} row {position}");
                assert_eq!(
                    mapping["ControlArn"].as_str(),
                    Some(control.arn.as_str()),
                    "case {case}: a reported row names the control it is published for, got \
                     {mapping:?}"
                );
                match expected {
                    PublishedRow::Framework(name, item) => assert_eq!(
                        (
                            mapping["MappingType"].as_str(),
                            mapping["Mapping"]["Framework"]["Name"].as_str(),
                            mapping["Mapping"]["Framework"]["Item"].as_str(),
                        ),
                        (Some("FRAMEWORK"), Some(*name), Some(*item)),
                        "case {case}: expected the published FRAMEWORK row {name} / {item}, \
                         got {mapping:?}"
                    ),
                    PublishedRow::CommonControl(identifier) => {
                        assert_eq!(
                            mapping["MappingType"].as_str(),
                            Some("COMMON_CONTROL"),
                            "case {case}: expected a COMMON_CONTROL row, got {mapping:?}"
                        );
                        let target = mapping["Mapping"]["CommonControl"]["CommonControlArn"]
                            .as_str()
                            .unwrap_or_default();
                        assert_eq!(
                            target,
                            catalog_kind_arn("common-control", identifier),
                            "case {case}: expected the COMMON_CONTROL row to name the common \
                             control the catalog publishes under {identifier}"
                        );
                        // A target this emulator also holds the published entry of reads
                        // back through `ListCommonControls`; one it does not carries the
                        // catalog's own identifier and nothing else, which is what the
                        // equality above pins.
                        assert!(
                            common_controls.contains(target)
                                || published_common_controls.iter().any(|arn| arn == target),
                            "case {case}: the COMMON_CONTROL target {target} is named by no \
                             identifier the catalog publishes"
                        );
                    }
                    PublishedRow::RelatedControl(identifier, relation) => assert_eq!(
                        (
                            mapping["MappingType"].as_str(),
                            mapping["Mapping"]["RelatedControl"]["ControlArn"].as_str(),
                            mapping["Mapping"]["RelatedControl"]["RelationType"].as_str(),
                        ),
                        (
                            Some("RELATED_CONTROL"),
                            Some(catalog_arn(identifier).as_str()),
                            Some(*relation)
                        ),
                        "case {case}: expected the published RELATED_CONTROL row \
                         {identifier} / {relation}, got {mapping:?}"
                    ),
                }
            }

            // The breadth of a published set is pinned here too, as the designators the
            // table records: `framework_cross_walk.rs` asserts a breadth floor only for
            // the controls the objective cross-walk serves, because a published set is as
            // broad as the publication is, so this is where a published set that lost its
            // rows is caught.
            let served: BTreeSet<&str> = reported
                .iter()
                .filter_map(|mapping| mapping["Mapping"]["Framework"]["Name"].as_str())
                .collect();
            let expected: BTreeSet<&str> = published
                .iter()
                .filter_map(|row| match row {
                    PublishedRow::Framework(name, _) => Some(*name),
                    PublishedRow::CommonControl(_) | PublishedRow::RelatedControl(..) => None,
                })
                .collect();
            assert_eq!(
                served, expected,
                "case {designator} maxResults={page_size:?}: expected the published \
                 designators {expected:?}, got {served:?}"
            );
        }
    }
}

/// Every other published control keeps the cross-walk of the objective it implements: it
/// reports the common control its record names and the framework requirements that
/// objective satisfies.
///
/// This is the other half of the rule — a control the published mapping table does not
/// record is served from the records its own row carries — and it is what catches a
/// published set that emptied the catalog's other controls instead of narrowing to its
/// own.
#[tokio::test]
async fn a_control_the_published_table_does_not_record_keeps_its_objective_cross_walk() {
    let emulator = Emulator::new();
    let catalog = Catalog::default();
    let recorded = published_mapping_control_arns();

    // One row per published control the published mapping table does not name, so the
    // fallback is checked on every control that depends on it rather than on one.
    let mut cross_walked = 0usize;
    let mut common_control_rows = 0usize;
    let without_a_published_common_control = controls_without_a_published_common_control();
    let served_common_controls: BTreeSet<String> = drain(
        &emulator,
        "/common-controls",
        "CommonControls",
        None,
        "{}",
    )
    .await
    .iter()
    .filter_map(|item| item["Arn"].as_str().map(str::to_string))
    .collect();
    for control in catalog.controls.values() {
        if recorded.contains(&control.arn) {
            continue;
        }
        cross_walked += 1;
        let body = format!(r#"{{"Filter":{{"ControlArns":["{}"]}}}}"#, control.arn);
        let reported = drain(&emulator, MAPPINGS_PATH, MAPPINGS_KEY, None, &body).await;
        let kinds: BTreeSet<&str> = reported
            .iter()
            .filter_map(|mapping| mapping["MappingType"].as_str())
            .collect();
        // The COMMON_CONTROL row is reported for exactly the controls whose implemented
        // common control the catalog publishes an identifier for; a control whose does not
        // reports none rather than one naming an ARN the catalog never issued, and the row
        // that IS reported names an entry `ListCommonControls` serves.
        assert_eq!(
            kinds.contains("COMMON_CONTROL"),
            !without_a_published_common_control.contains(&control.arn),
            "case control {}: a control served from the cross-walk reports the common \
             control it implements exactly when the catalog's own identifier for it is \
             held, got kinds {kinds:?}",
            control.arn
        );
        if kinds.contains("COMMON_CONTROL") {
            common_control_rows += 1;
            for mapping in &reported {
                let Some(named) = mapping["Mapping"]["CommonControl"]["CommonControlArn"].as_str()
                else {
                    continue;
                };
                assert!(
                    served_common_controls.contains(named),
                    "case control {}: the COMMON_CONTROL row names {named}, which \
                     ListCommonControls does not serve",
                    control.arn
                );
            }
        }
        let frameworks: BTreeSet<&str> = reported
            .iter()
            .filter_map(|mapping| mapping["Mapping"]["Framework"]["Name"].as_str())
            .collect();
        assert!(
            frameworks.len() >= 4,
            "case control {}: expected the objective's cross-walk, got items in \
             {frameworks:?}",
            control.arn
        );
        for framework in &frameworks {
            assert!(
                PUBLISHED_FRAMEWORKS.contains(framework),
                "case control {} framework {framework}: not a framework the catalog \
                 publishes ({PUBLISHED_FRAMEWORKS:?})",
                control.arn
            );
        }
    }
    assert!(
        cross_walked > 0,
        "case catalog: expected published controls served from the objective cross-walk, \
         the catalog records a published mapping set for all {} of them",
        catalog.controls.len()
    );
    assert!(
        common_control_rows > 0,
        "case catalog: a control served from the cross-walk reports the common control it \
         implements wherever the catalog's own identifier for it is held, got no \
         COMMON_CONTROL row across {cross_walked} such controls"
    );
}

/// A control's mapping set narrowed by `MappingTypes` reports the rows of that kind, in
/// the order the catalog publishes them, HOWEVER the caller pages through them —
/// narrowing selects from the published sequence, it never re-orders it, substitutes a
/// row of another kind for one of the kind asked for, or drops its tail.
///
/// `mapping_type_agreement.rs` pins the narrowed read against the unnarrowed one at the
/// default page size and checks what each row names; this test is the two facts that
/// leaves open — the narrowed sequence under a page size that cuts it in the middle, and
/// the narrowed rows of a control whose published set the catalog records being the
/// publication's own rows of that kind, in publication order. The table spans every
/// control whose published set the catalog records, every control the catalog records a
/// relation for (a published set records none, so this is what gives the RELATED_CONTROL
/// arm rows to page through), every value the modeled `MappingType` enum declares, and
/// page sizes of one row, two rows and the whole page: an order that only holds inside
/// one page is not an order. Every kind has to be reported by some row of the table,
/// which is what keeps an arm of it from passing on an empty answer.
#[tokio::test]
async fn narrowing_a_published_set_by_mapping_type_keeps_the_published_rows_in_order() {
    let emulator = Emulator::new();
    let catalog = Catalog::default();

    // The controls the table narrows over: the ones whose published mapping set the
    // catalog records, each with the publication its rows are compared against, and then
    // the ones the catalog records a relation for, whose rows come from the pair the
    // relation holds between rather than from a published set.
    let mut cases: Vec<(String, Option<&[PublishedRow]>)> = Vec::new();
    for (designator, published) in PUBLISHED_MAPPING_SETS {
        let control = catalog
            .controls
            .values()
            .find(|control| control.aliases.iter().any(|alias| alias == designator))
            .unwrap_or_else(|| panic!("case {designator}: the catalog publishes this control"));
        cases.push((control.arn.clone(), Some(*published)));
    }
    for record in catalog.control_mappings.values() {
        let related = matches!(record.mapping, MappingDetails::RelatedControl { .. });
        if related && !cases.iter().any(|(arn, _)| *arn == record.control_arn) {
            cases.push((record.control_arn.clone(), None));
        }
    }

    // How many rows of each kind the table reported, so an arm that answered nothing
    // anywhere is caught rather than passing.
    let mut reported_rows: BTreeMap<&str, usize> = BTreeMap::new();
    for (control_arn, published) in &cases {
        // The whole set first: the sequence every narrowed read has to select from.
        let whole = drain(
            &emulator,
            MAPPINGS_PATH,
            MAPPINGS_KEY,
            None,
            &format!(r#"{{"Filter":{{"ControlArns":["{control_arn}"]}}}}"#),
        )
        .await;
        assert!(
            !whole.is_empty(),
            "case control {control_arn}: expected the catalog's mapping set for the \
             control, got none"
        );

        for mapping_type in MAPPING_TYPES {
            let from_whole: Vec<&Value> = whole
                .iter()
                .filter(|mapping| mapping["MappingType"] == mapping_type)
                .collect();
            *reported_rows.entry(mapping_type).or_default() += from_whole.len();

            // For a control whose published set the catalog records, those rows are the
            // publication's rows of this kind, in publication order: a FRAMEWORK row by
            // the designator and item the publication gives it, a RELATED_CONTROL row by
            // the identifier and relation it publishes, and a COMMON_CONTROL row by its
            // kind and place (the ARN naming a common control is one the catalog assigns,
            // and `mapping_type_agreement.rs` reads it back through `ListCommonControls`).
            // A relation the catalog publishes with the pair it holds between rather than
            // in this set is reported after the published rows, so the comparison reads as
            // many rows of this kind as the publication carries.
            if let Some(published) = published {
                let expected: Vec<Option<(String, String)>> = published
                    .iter()
                    .filter_map(|row| match (row, mapping_type) {
                        (PublishedRow::Framework(name, item), "FRAMEWORK") => {
                            Some(Some(((*name).to_string(), (*item).to_string())))
                        }
                        (
                            PublishedRow::RelatedControl(identifier, relation),
                            "RELATED_CONTROL",
                        ) => Some(Some((catalog_arn(identifier), (*relation).to_string()))),
                        (PublishedRow::CommonControl(_), "COMMON_CONTROL") => Some(None),
                        _ => None,
                    })
                    .collect();
                let served: Vec<Option<(String, String)>> = from_whole
                    .iter()
                    // Only the RELATED_CONTROL arm can carry rows past the publication's —
                    // the relations recorded with the pair they hold between — so every
                    // other kind is compared whole and an extra row of it fails.
                    .take(if mapping_type == "RELATED_CONTROL" {
                        expected.len()
                    } else {
                        from_whole.len()
                    })
                    .map(|mapping| match mapping_type {
                        "RELATED_CONTROL" => Some((
                            mapping["Mapping"]["RelatedControl"]["ControlArn"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                            mapping["Mapping"]["RelatedControl"]["RelationType"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                        )),
                        _ => mapping["Mapping"]["Framework"]["Name"].as_str().map(|name| {
                            (
                                name.to_string(),
                                mapping["Mapping"]["Framework"]["Item"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_string(),
                            )
                        }),
                    })
                    .collect();
                assert_eq!(
                    served, expected,
                    "case control {control_arn} {mapping_type}: expected the {} published \
                     row(s) of this kind, in publication order, got {from_whole:?}",
                    expected.len()
                );
                // Whatever this control serves past its publication's rows of this kind is
                // a relation recorded with the PAIR it holds between — recorded between two
                // controls whose records the catalog serves, so each such row names one of
                // those. A row naming anything else would be a row of the published set
                // served past the publication.
                for extra in from_whole.iter().skip(expected.len()) {
                    let target = extra["Mapping"]["RelatedControl"]["ControlArn"]
                        .as_str()
                        .unwrap_or_default();
                    assert!(
                        mapping_type == "RELATED_CONTROL"
                            && catalog.controls.contains_key(target),
                        "case control {control_arn} {mapping_type}: only a relation recorded \
                         with its pair is served past the published rows, got {extra:?}"
                    );
                }
            }

            let body = format!(
                r#"{{"Filter":{{"ControlArns":["{control_arn}"],"MappingTypes":["{mapping_type}"]}}}}"#
            );
            for page_size in [None, Some(1u32), Some(2)] {
                let narrowed = drain(&emulator, MAPPINGS_PATH, MAPPINGS_KEY, page_size, &body).await;
                let case = format!("control {control_arn} {mapping_type} maxResults={page_size:?}");
                // Narrowing selects from the published sequence: the same rows, in the
                // same order, as the kind's rows in the whole set, whatever page size
                // the caller walks them with.
                let narrowed_rows: Vec<&Value> = narrowed.iter().collect();
                assert_eq!(
                    narrowed_rows, from_whole,
                    "case {case}: expected the {} row(s) of this kind the whole set \
                     reports, in that order, got {narrowed:?}",
                    from_whole.len()
                );
            }
        }
    }

    // Every kind the model declares was reported by some row of the table, so no arm of
    // it passed on an answer that carried nothing.
    for mapping_type in MAPPING_TYPES {
        assert!(
            reported_rows.get(mapping_type).copied().unwrap_or_default() > 0,
            "case mapping type {mapping_type}: the table must narrow to rows of every \
             kind the model declares, reported {reported_rows:?}"
        );
    }
}
