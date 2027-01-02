// SPDX-License-Identifier: CC0-1.0

//! `ListControlMappings`: a mapping set is published per control ARN, not per control
//! record.
//!
//! The rule these tests pin is one sentence: the Control Catalog publishes a control's
//! mapping set as content about the control's ARN, so a `Filter.ControlArns` naming a
//! control the catalog publishes a set for answers that set — every row the publication
//! carries, in publication order, each naming what it maps to by the identifier the CATALOG
//! assigns it — whether or not this emulator also holds the record that DESCRIBES that
//! control. A control's descriptive record (`Name`, `Description`, `Behavior`,
//! `Implementation`, the Regions it deploys to) and its mapping set are separate published
//! content under one ARN, so how far this emulator's control table reaches neither empties
//! the set nor drops a row from it.
//!
//! `published_mapping_rows.rs` pins the sets of the controls whose record the catalog also
//! serves; this suite is the other half — the sets served for an ARN `ListControls` and
//! `GetControl` do not reach — together with the refusal on the other side of the rule: an
//! identifier the catalog publishes NOTHING for still answers an empty set, so a populated
//! set is never the answer to an unpublished ARN.
//!
//! The table below is one row per such control, spanning what the rule generalises over:
//! set sizes from six rows to eighteen, every kind of row a set carries (FRAMEWORK,
//! COMMON_CONTROL, RELATED_CONTROL) including a set carrying two of one kind and a set
//! carrying both relation types, a set whose rows are all FRAMEWORK, a COMMON_CONTROL row
//! naming a common control this emulator holds no entry of the published ontology for, and
//! the two spellings two publications write one control enhancement with (`SC-28 (1)` and
//! `SC-28(1)`).
//!
//! The harness (`Emulator`, `drain`, `at_path`) is the one `control_catalog.rs` already
//! drives the service through, and `MAPPINGS_PATH` / `MAPPINGS_KEY` are
//! `control_mappings.rs`' declarations of the route.

use serde_json::Value;
use service_com_amazonaws_controlcatalog_controlcatalog::state::{
    mapping_only_common_control_arns, mapping_only_control_arns,
};

use crate::control_catalog::{at_path, catalog_arn, catalog_kind_arn, drain, Emulator};
use crate::control_mappings::{MAPPINGS_KEY, MAPPINGS_PATH};

/// The route `ListControls` is bound to, and the member carrying its items.
const CONTROLS_PATH: &str = "/list-controls";
const CONTROLS_KEY: &str = "Controls";

/// The route `ListCommonControls` is bound to, and the member carrying its items.
const COMMON_CONTROLS_PATH: &str = "/common-controls";
const COMMON_CONTROLS_KEY: &str = "CommonControls";

/// The resource segment a common control's ARN carries, as the modeled `CommonControlArn`
/// pattern spells it.
const COMMON_CONTROL: &str = "common-control";

/// One row of a published mapping set, as the wire reports it.
///
/// `pub(crate)` so the sibling suites in this test target read a served row the one way
/// rather than each spelling the union's member paths again.
#[derive(Debug)]
pub(crate) enum Row {
    /// A FRAMEWORK row: the designator the catalog publishes the framework under, and that
    /// framework's own identifier for the requirement.
    Framework(&'static str, &'static str),
    /// A COMMON_CONTROL row, by the opaque identifier the catalog publishes the common
    /// control's ARN under.
    CommonControl(&'static str),
    /// A RELATED_CONTROL row: the identifier the catalog publishes the related control's
    /// ARN under, and the relation it publishes between the two.
    RelatedControl(&'static str, &'static str),
}

impl Row {
    /// How `ListControlMappings` serialises this row, as `(MappingType, the two values the
    /// union member carries)`.
    pub(crate) fn wire(&self) -> (&'static str, String, String) {
        match self {
            Self::Framework(name, item) => {
                ("FRAMEWORK", (*name).to_string(), (*item).to_string())
            }
            Self::CommonControl(identifier) => (
                "COMMON_CONTROL",
                catalog_kind_arn(COMMON_CONTROL, identifier),
                String::new(),
            ),
            Self::RelatedControl(identifier, relation) => (
                "RELATED_CONTROL",
                catalog_arn(identifier),
                (*relation).to_string(),
            ),
        }
    }
}

/// The same reading of a served mapping, so a row is compared value for value.
pub(crate) fn served(mapping: &Value) -> (&str, String, String) {
    let kind = at_path(mapping, &["MappingType"]).unwrap_or_default();
    let (first, second) = match kind {
        "FRAMEWORK" => (
            at_path(mapping, &["Mapping", "Framework", "Name"]),
            at_path(mapping, &["Mapping", "Framework", "Item"]),
        ),
        "COMMON_CONTROL" => (
            at_path(mapping, &["Mapping", "CommonControl", "CommonControlArn"]),
            Some(""),
        ),
        _ => (
            at_path(mapping, &["Mapping", "RelatedControl", "ControlArn"]),
            at_path(mapping, &["Mapping", "RelatedControl", "RelationType"]),
        ),
    };
    (
        kind,
        first.unwrap_or_default().to_string(),
        second.unwrap_or_default().to_string(),
    )
}

/// One control the catalog publishes a mapping set for without this emulator holding the
/// control's own published record.
#[derive(Debug)]
struct RecordedSet {
    /// The opaque identifier the catalog publishes the control's ARN under.
    control: &'static str,
    /// What the catalog publishes the control against, for the failure message.
    about: &'static str,
    /// The rows the set carries, in publication order.
    rows: &'static [Row],
}

/// The recorded sets, by the identity the catalog publishes for each control.
///
/// Source: the Control Catalog's own published control-mapping table — the rows
/// `ListControlMappings` answers for each of these control ARNs, with each COMMON_CONTROL
/// and RELATED_CONTROL target named by the identifier the catalog publishes it under.
const RECORDED_SETS: &[RecordedSet] = &[
    RecordedSet {
        control: "55i15zi1ernedla1x1ymgz3gb",
        about: "the availability of supporting infrastructure",
        rows: &[
            Row::Framework("CRI-Profile-v2.2", "PR.IR-03.01"),
            Row::Framework("CRI-Profile-v2.2", "PR.IR-04.02"),
            Row::Framework("ACSC-ISM-02-Mar-2023", "ISM-1579"),
            Row::Framework("ISO-IEC-27001:2013-Annex-A", "A.12.1.3"),
            Row::RelatedControl("keijcuz1a7n70grfn62tb2jj", "ALTERNATIVE"),
            Row::CommonControl("dchokxd0zjgz3nmih9mal12jw"),
        ],
    },
    RecordedSet {
        control: "5w9ie29h0nydz0kiqjaw8f5wg",
        about: "configuration-setting enforcement",
        rows: &[
            Row::CommonControl("30mf4xxk2johagsi97ynxz8ae"),
            Row::Framework("SSAE-18-SOC-2-Oct-2023", "A1.1"),
            Row::Framework("NIST-SP-800-171-r2", "3.4.2"),
            Row::Framework("CCCS-Medium-Cloud-Control-May-2019", "CM-6"),
            Row::Framework("NIST-CSF-v1.1", "PR.IP-3"),
            Row::Framework("FedRAMP-r5", "CM-6"),
            Row::CommonControl("ez1ccu4xkxrmlekcvjqo3jk59"),
            Row::Framework("CMMC-Level2", "CM.L2-3.4.2"),
            Row::Framework("NIST-SP-800-53-r5", "CM-6"),
            Row::Framework("CRI-Profile-v2.2", "DE.AE-03.01"),
            Row::Framework("CRI-Profile-v2.2", "PR.IR-04.01"),
            Row::Framework("ISO-IEC-27001:2013-Annex-A", "A.17.2.1"),
            Row::Framework("FedRAMP-r4", "CM-6"),
            Row::RelatedControl("d5banuw10hyj2nkvb7o95l1br", "COMPLEMENTARY"),
            Row::RelatedControl("dw4ny8jtkvna1j52wkfahm0c5", "COMPLEMENTARY"),
            Row::Framework("NIST-CSF-v1.1", "PR.DS-4"),
        ],
    },
    RecordedSet {
        control: "6m6ffltyr8ddio6ocdabw8xak",
        about: "data backup",
        rows: &[
            Row::Framework("AWS-WAF-v10", "REL09-BP01"),
            Row::Framework("NIST-SP-800-53-r5", "CP-10(2)"),
            Row::Framework("NIST-SP-800-53-r5", "CP-9"),
            Row::Framework("FedRAMP-r5", "CP-9"),
            Row::Framework("FedRAMP-r4", "CP-9"),
            Row::Framework("CRI-Profile-v2.2", "RC.RP-01.01"),
            Row::CommonControl("5nzyjix1vm9734750ghlfxew7"),
            Row::CommonControl("69j1wukdrzz7wubby8863bwed"),
            Row::Framework("FedRAMP-r4", "CP-10 (2)"),
            Row::Framework("FedRAMP-r5", "CP-10 (2)"),
            Row::Framework("ISO-IEC-27001:2013-Annex-A", "A.12.3.1"),
            Row::Framework("CRI-Profile-v2.2", "PR.DS-11.01"),
            Row::Framework("CCCS-Medium-Cloud-Control-May-2019", "CP-9"),
            Row::Framework("ACSC-ISM-02-Mar-2023", "ISM-1511"),
            Row::Framework("AWS-WAF-v10", "REL09-BP03"),
            Row::RelatedControl("kzgddlkjzudxwosju830z1r3", "ALTERNATIVE"),
            Row::Framework("CRI-Profile-v2.2", "PR.IR-03.01"),
            Row::Framework("CCCS-Medium-Cloud-Control-May-2019", "CP-10(2)"),
        ],
    },
    RecordedSet {
        control: "7e2vbhsghm8rh3nveq0kft19u",
        about: "failover capability",
        rows: &[
            Row::Framework("CRI-Profile-v2.2", "PR.IR-04.02"),
            Row::Framework("CRI-Profile-v2.2", "PR.IR-03.01"),
            Row::Framework("ACSC-ISM-02-Mar-2023", "ISM-1580"),
            Row::Framework("NIST-SP-800-53-r5", "SI-13(5)"),
            Row::Framework("AWS-WAF-v10", "REL13-BP05"),
            Row::RelatedControl("dluqcbql2n5lgummqhdfjdntg", "ALTERNATIVE"),
            Row::RelatedControl("22yu4cabtvco34emorco1lgiu", "COMPLEMENTARY"),
            Row::CommonControl("dchokxd0zjgz3nmih9mal12jw"),
            Row::CommonControl("23cq38u90eg87yoc8ctsc25qv"),
            Row::Framework("AWS-WAF-v10", "PERF05-BP04"),
            Row::Framework("CRI-Profile-v2.2", "PR.IR-01.03"),
        ],
    },
    RecordedSet {
        control: "84nv76hw5unav96w8dhvnx5pw",
        about: "the recovery of a system from its backups",
        rows: &[
            Row::Framework("CCCS-Medium-Cloud-Control-May-2019", "CP-10(2)"),
            Row::CommonControl("69j1wukdrzz7wubby8863bwed"),
            Row::RelatedControl("4docid6lj7n5tstdmm7btegt1", "COMPLEMENTARY"),
            Row::Framework("ACSC-ISM-02-Mar-2023", "ISM-1515"),
            Row::Framework("AWS-WAF-v10", "REL09-BP01"),
            Row::Framework("FedRAMP-r4", "CP-10 (2)"),
            Row::Framework("FedRAMP-r5", "CP-9"),
            Row::Framework("CRI-Profile-v2.2", "PR.DS-11.01"),
            Row::Framework("NIST-SP-800-53-r5", "CP-10(2)"),
        ],
    },
    RecordedSet {
        control: "8s5b7drmv03d0viy7kzxzzy0y",
        about: "the inventory kept of system components",
        rows: &[
            Row::Framework("FedRAMP-r5", "CM-8"),
            Row::Framework("CIS-v8.0", "1.1"),
            Row::Framework("CIS-v7.1", "1.5"),
            Row::Framework("NIST-SP-800-171-r2", "3.4.1"),
            Row::Framework("PCI-DSS-v4.0", "12.5.1"),
            Row::Framework("PCI-DSS-v3.2.1", "12.5.1"),
            Row::Framework("ACSC-ISM-02-Mar-2023", "ISM-0336"),
            Row::CommonControl("gr180qll01cux9k41amnf002"),
            Row::Framework("FedRAMP-r4", "CM-8"),
            Row::Framework("SSAE-18-SOC-2-Oct-2023", "CC6.1"),
            Row::Framework("NIST-CSF-v1.1", "ID.AM-2"),
            Row::Framework("NIST-CSF-v1.1", "ID.AM-1"),
            Row::Framework("CRI-Profile-v2.2", "ID.AM-02.01"),
            Row::Framework("AWS-WAF-v10", "COST03-BP02"),
            Row::Framework("CIS-v8.0", "2.1"),
            Row::RelatedControl("c8bwwjy1hoaj184ewfs89142i", "ALTERNATIVE"),
            Row::Framework("AWS-WAF-v10", "COST04-BP01"),
            Row::Framework("NIST-SP-800-53-r5", "CM-8"),
            Row::Framework("ISO-IEC-27001:2013-Annex-A", "A.8.1.1"),
        ],
    },
    RecordedSet {
        control: "9ie52b5sd3nrjl5lu7j0bxrwm",
        about: "cryptographic key establishment and management",
        rows: &[
            Row::Framework("SSAE-18-SOC-2-Oct-2023", "CC6.1"),
            Row::Framework("CIS-v8.0", "4.1"),
            Row::Framework("NIST-CSF-v1.1", "PR.DS-2"),
            Row::Framework("CCCS-Medium-Cloud-Control-May-2019", "SC-12"),
            Row::Framework("NIST-SP-800-53-r5", "SC-17"),
            Row::Framework("CMMC-Level2", "SC.L2-3.13.11"),
            Row::Framework("FedRAMP-r4", "SC-8 (1)"),
            Row::Framework("FedRAMP-r5", "SC-12"),
            Row::Framework("FedRAMP-r4", "SC-8"),
            Row::Framework("NIST-SP-800-171-r2", "3.13.15"),
        ],
    },
    RecordedSet {
        control: "a9mpmzqyklwdbinywnq7eyq7j",
        about: "the backups taken and retained",
        rows: &[
            Row::Framework("ACSC-Essential-Eight-Nov-2022", "ACSC-EE-ML1-8.1"),
            Row::Framework("ACSC-Essential-Eight-Nov-2022", "ACSC-EE-ML2-8.3"),
            Row::Framework("ACSC-Essential-Eight-Nov-2022", "ACSC-EE-ML3-8.1"),
            Row::Framework("PCI-DSS-v3.2.1", "9.5.1"),
            Row::Framework("FedRAMP-r4", "CP-9 (5)"),
            Row::Framework("CCCS-Medium-Cloud-Control-May-2019", "SI-12"),
            Row::RelatedControl("aoi5jz1831bcn8vt9kt40x2fi", "COMPLEMENTARY"),
            Row::CommonControl("5nzyjix1vm9734750ghlfxew7"),
            Row::Framework("ACSC-Essential-Eight-Nov-2022", "ACSC-EE-ML3-8.3"),
            Row::Framework("NIST-SP-800-53-r5", "CP-9(5)"),
            Row::CommonControl("69j1wukdrzz7wubby8863bwed"),
        ],
    },
    RecordedSet {
        control: "azjkoa34w6evavp2e88hk9tds",
        about: "encryption of data at rest",
        rows: &[
            Row::Framework("ACSC-ISM-02-Mar-2023", "ISM-0457"),
            Row::Framework("CIS-v7.1", "14.8"),
            Row::Framework("CIS-v8.0", "3.11"),
            Row::Framework("CCCS-Medium-Cloud-Control-May-2019", "SC-28(1)"),
            Row::Framework("CCCS-Medium-Cloud-Control-May-2019", "SC-13"),
            Row::Framework("SSAE-18-SOC-2-Oct-2023", "CC6.1"),
            Row::Framework("SSAE-18-SOC-2-Oct-2023", "CC6.7"),
            Row::Framework("FedRAMP-r5", "SC-28 (1)"),
            Row::Framework("CCCS-Medium-Cloud-Control-May-2019", "SC-28"),
            Row::Framework("FedRAMP-r5", "SC-28"),
        ],
    },
    RecordedSet {
        control: "bkgka7c3b9hdcd9p20oz9r3gl",
        about: "encryption of data at rest on another surface",
        rows: &[
            Row::Framework("CIS-v8.0", "3.11"),
            Row::Framework("CIS-v7.1", "14.8"),
            Row::Framework("ISO-IEC-27001:2013-Annex-A", "A.18.1.3"),
            Row::Framework("FedRAMP-r5", "SC-28 (1)"),
            Row::Framework("FedRAMP-r4", "SC-28 (1)"),
            Row::Framework("PCI-DSS-v4.0.1", "2.2.1"),
            Row::Framework("ACSC-ISM-02-Mar-2023", "ISM-1059"),
            Row::Framework("CRI-Profile-v2.2", "PR.DS-01.01"),
            Row::RelatedControl("do2podvuuqioqdro24fny7tbf", "ALTERNATIVE"),
        ],
    },
    RecordedSet {
        control: "dr2xzx1mnwnsbf8cjujdjawzl",
        about: "secure configuration of a system component",
        rows: &[
            Row::Framework("PCI-DSS-v4.0", "2.2.1"),
            Row::Framework("PCI-DSS-v4.0.1", "2.2.1"),
            Row::Framework("CRI-Profile-v2.2", "PR.PS-01.01"),
            Row::Framework("CRI-Profile-v2.2", "PR.IR-01.01"),
            Row::Framework("CRI-Profile-v2.2", "DE.CM-01.03"),
            Row::RelatedControl("5fxf0o3gudiek51oibapykn0l", "ALTERNATIVE"),
        ],
    },
];

/// The mappings `ListControlMappings` answers for one control ARN, read over the wire.
async fn mappings_of(emulator: &Emulator, control_arn: &str, page_size: Option<u32>) -> Vec<Value> {
    let body = format!(r#"{{"Filter":{{"ControlArns":["{control_arn}"]}}}}"#);
    drain(emulator, MAPPINGS_PATH, MAPPINGS_KEY, page_size, &body).await
}

/// Every recorded set is answered for the ARN the catalog publishes it under, row for row
/// and in publication order, whatever page size the caller walks it with.
#[tokio::test]
async fn a_recorded_set_is_answered_for_the_arn_the_catalog_publishes_it_under() {
    let emulator = Emulator::new();

    // The table and the service describe the same control ARNs: a set recorded for an ARN
    // this table does not name would otherwise go unchecked here.
    let recorded = mapping_only_control_arns();
    assert_eq!(
        recorded.len(),
        RECORDED_SETS.len(),
        "case catalog: the catalog records {} set(s) under a published identifier and this \
         table names {}",
        recorded.len(),
        RECORDED_SETS.len()
    );

    for set in RECORDED_SETS {
        let arn = catalog_arn(set.control);
        let case = set.about;
        assert!(
            recorded.contains(&arn),
            "case {case}: expected the catalog to record a mapping set under {arn}, it \
             records sets for {recorded:?}"
        );

        let expected: Vec<(&str, String, String)> = set.rows.iter().map(Row::wire).collect();
        // The page sizes walk the same published sequence one row at a time, three at a
        // time and in a single page: an order that only holds inside one page is not an
        // order.
        for page_size in [None, Some(1u32), Some(3)] {
            let reported = mappings_of(&emulator, &arn, page_size).await;
            assert!(
                !reported.is_empty(),
                "case {case} maxResults={page_size:?}: a control the catalog publishes a \
                 mapping set for must not answer an empty set"
            );
            for mapping in &reported {
                assert_eq!(
                    at_path(mapping, &["ControlArn"]),
                    Some(arn.as_str()),
                    "case {case}: a reported row names the control it is published for, got \
                     {mapping:?}"
                );
            }
            let reported: Vec<(&str, String, String)> = reported.iter().map(served).collect();
            assert_eq!(
                reported, expected,
                "case {case} maxResults={page_size:?}: expected the {} published row(s) in \
                 publication order, got {reported:?}",
                expected.len()
            );
        }
    }
}

/// The same set is answered whichever partition the caller writes the control's ARN in, and
/// an identifier the catalog publishes nothing for still answers an empty set.
#[tokio::test]
async fn the_set_follows_the_identifier_and_an_unpublished_one_answers_nothing() {
    let emulator = Emulator::new();

    for set in RECORDED_SETS {
        let case = set.about;
        let stored = mappings_of(&emulator, &catalog_arn(set.control), None).await;
        // The catalog is global and carries no partition in a control's identity, so the
        // same control written in another partition of the `aws` family narrows to the same
        // rows, under the ARN the catalog stores.
        for partition in ["aws-cn", "aws-us-gov"] {
            let requested = format!(
                "arn:{partition}:controlcatalog:::control/{}",
                set.control
            );
            let reported = mappings_of(&emulator, &requested, Some(2)).await;
            assert_eq!(
                reported, stored,
                "case {case} in {partition}: expected the {} row(s) the catalog publishes \
                 for the control, got {reported:?}",
                stored.len()
            );
        }
    }

    // The other side of the rule: an identifier of the same shape the catalog publishes no
    // control under answers an empty set, so a populated set is never the answer to an
    // unpublished ARN.
    for unpublished in ["0000000000000000000000000", "zzzzzzzzzzzzzzzzzzzzzzzzz"] {
        let reported = mappings_of(&emulator, &catalog_arn(unpublished), None).await;
        assert!(
            reported.is_empty(),
            "case unpublished {unpublished}: expected no mappings, got {reported:?}"
        );
    }
}

/// What a recorded row names resolves where the catalog serves it: a COMMON_CONTROL target
/// through `ListCommonControls`, a RELATED_CONTROL target as a relation the other side
/// reports back — and none of these control ARNs is a control `ListControls` returns, since
/// this emulator holds no record of them.
#[tokio::test]
async fn a_recorded_row_names_what_the_catalog_serves_for_it() {
    let emulator = Emulator::new();

    let common_controls: Vec<String> = drain(
        &emulator,
        COMMON_CONTROLS_PATH,
        COMMON_CONTROLS_KEY,
        Some(25),
        "{}",
    )
    .await
    .iter()
    .filter_map(|row| at_path(row, &["Arn"]).map(str::to_string))
    .collect();
    let controls: Vec<String> = drain(&emulator, CONTROLS_PATH, CONTROLS_KEY, None, "{}")
        .await
        .iter()
        .filter_map(|row| at_path(row, &["Arn"]).map(str::to_string))
        .collect();
    assert!(
        !common_controls.is_empty() && !controls.is_empty(),
        "case catalog: the catalog must publish its controls and common controls"
    );
    let published_common_controls: Vec<String> = mapping_only_common_control_arns();

    let mut common_control_rows = 0usize;
    let mut related_rows = 0usize;
    for set in RECORDED_SETS {
        let arn = catalog_arn(set.control);
        let case = set.about;
        assert!(
            !controls.contains(&arn),
            "case {case}: this emulator holds no published record of {arn}, so ListControls \
             must not report it"
        );
        for row in set.rows {
            match row {
                Row::CommonControl(identifier) => {
                    common_control_rows += 1;
                    let target = catalog_kind_arn(COMMON_CONTROL, identifier);
                    // A target this emulator holds the published ontology entry of reads
                    // back through `ListCommonControls`; one it does not is named by the
                    // identifier the catalog publishes that common control under, recorded
                    // verbatim, exactly as a RELATED_CONTROL row names a control whose
                    // record this emulator does not hold.
                    assert!(
                        common_controls.contains(&target)
                            || published_common_controls.contains(&target),
                        "case {case}: the COMMON_CONTROL target {target} must be one \
                         ListCommonControls serves or one the catalog publishes this \
                         identifier for, got {common_controls:?}"
                    );
                }
                Row::RelatedControl(identifier, relation) => {
                    related_rows += 1;
                    // A relation is a fact about two controls and the catalog publishes it
                    // from both sides, so the control named here reports it back.
                    let reverse = mappings_of(&emulator, &catalog_arn(identifier), None).await;
                    assert!(
                        reverse.iter().any(|mapping| {
                            served(mapping)
                                == ("RELATED_CONTROL", arn.clone(), (*relation).to_string())
                        }),
                        "case {case}: {identifier} must report the {relation} relation back \
                         to {arn}, got {reverse:?}"
                    );
                }
                Row::Framework(..) => {}
            }
        }
    }
    assert!(
        common_control_rows >= 2 && related_rows >= 2,
        "case table: expected COMMON_CONTROL and RELATED_CONTROL rows to check, got \
         {common_control_rows} and {related_rows}"
    );
}
