// SPDX-License-Identifier: CC0-1.0

//! `ListControlMappings`: which rows a control whose published mapping set the catalog
//! records answers with.
//!
//! The rule these tests pin is one sentence: for a `Filter.ControlArns` naming a control
//! whose published mapping set the catalog records, the response carries exactly the rows
//! that publication carries — each FRAMEWORK row naming the designator the catalog
//! publishes the framework under together with that framework's own identifier for the
//! requirement, each COMMON_CONTROL row naming the common control the publication names it
//! against, under the identifier the CATALOG assigns that common control — in the order the
//! publication gives them, and NO row the publication does not carry for that control.
//!
//! So a row the catalog publishes for one control cannot be served for another, and a
//! COMMON_CONTROL row cannot be served under an identifier derived here, which would name
//! no entry a client can read in the catalog at all.
//!
//! The table is one row per control the catalog records a published mapping set for,
//! spanning what the rule generalises over: the kinds of row a set carries (FRAMEWORK,
//! COMMON_CONTROL), a set whose publication places a row nothing can be served in the
//! place of (a related control the catalog does not publish) and so carries rows past that
//! place, a set whose COMMON_CONTROL target this crate holds no entry of the published
//! ontology for and which therefore carries the identifier the catalog publishes that entry
//! under, the two spellings a baseline and a control catalogue write one control
//! enhancement with (`SC-7 (3)` and `SC-7(3)`), and a framework read at each edition the
//! catalog cross-walked the control at.
//!
//! The harness (`Emulator`, `drain`, `at_path`) is the one `control_catalog.rs` already
//! drives the service through, and `MAPPINGS_PATH` / `MAPPINGS_KEY` are
//! `control_mappings.rs`' declarations of the route.

use std::collections::BTreeSet;

use serde_json::Value;
use service_com_amazonaws_controlcatalog_controlcatalog::state::mapping_only_common_control_arns;

use crate::control_catalog::{at_path, catalog_arn, catalog_kind_arn, drain, Emulator};
use crate::control_mappings::{MAPPINGS_KEY, MAPPINGS_PATH};

/// The route `ListCommonControls` is bound to, and the member carrying its items
/// (`POST /common-controls`, `CommonControls`).
const COMMON_CONTROLS_PATH: &str = "/common-controls";
const COMMON_CONTROLS_KEY: &str = "CommonControls";

/// The resource segment a common control's ARN carries, as the modeled `CommonControlArn`
/// pattern spells it.
const COMMON_CONTROL: &str = "common-control";

/// One row of a control's published mapping set, as the wire reports it.
#[derive(Debug, PartialEq, Eq)]
enum Row {
    /// A FRAMEWORK row: the published designator and that framework's own identifier for
    /// the requirement.
    Framework(&'static str, &'static str),
    /// A COMMON_CONTROL row, by the opaque identifier the catalog publishes the common
    /// control under.
    CommonControl(&'static str),
}

impl Row {
    /// Is `mapping` this row, as `ListControlMappings` serialises it?
    fn is(&self, mapping: &Value) -> bool {
        match self {
            Self::Framework(name, item) => {
                at_path(mapping, &["MappingType"]) == Some("FRAMEWORK")
                    && at_path(mapping, &["Mapping", "Framework", "Name"]) == Some(*name)
                    && at_path(mapping, &["Mapping", "Framework", "Item"]) == Some(*item)
            }
            Self::CommonControl(identifier) => {
                at_path(mapping, &["MappingType"]) == Some("COMMON_CONTROL")
                    && at_path(mapping, &["Mapping", "CommonControl", "CommonControlArn"])
                        == Some(catalog_kind_arn(COMMON_CONTROL, identifier).as_str())
            }
        }
    }
}

/// One control the catalog records a published mapping set for.
#[derive(Debug)]
struct PublishedSet {
    /// The opaque identifier the catalog publishes the control's ARN under.
    control: &'static str,
    /// The catalog designator the control is published under, for the failure message.
    designator: &'static str,
    /// The rows the publication gives the first places of the set, in that order.
    prefix: &'static [Row],
    /// Further rows the publication carries for the control, wherever the set serves them.
    carries: &'static [Row],
    /// Every COMMON_CONTROL row the set carries, by the identifier the catalog publishes
    /// its target under — and nothing else of that kind, so a row naming a common control
    /// the publication does not name for this control fails the row.
    common_controls: &'static [&'static str],
}

/// The published mapping sets, by the identity the catalog publishes for each control.
///
/// Source: the Control Catalog's own published control-mapping table — the rows
/// `ListControlMappings` answers for each of these control ARNs, and the identifiers the
/// catalog publishes their COMMON_CONTROL targets under (the ones
/// `ListCommonControls` serves those entries under).
const PUBLISHED_SETS: &[PublishedSet] = &[
    // The Cognito user-pool advanced-security control: the publication places a related
    // control the catalog does not publish in the middle of the set, and carries framework
    // rows and the COMMON_CONTROL row over the authentication-risk common control after
    // that place. The requirement each PCI DSS edition states is a row of its own, so the
    // 4.0.1 edition's restatement of 8.2.5 is served beside the 4.0 edition's.
    PublishedSet {
        control: "1038h7d21e6g8i10g6v3xsssi",
        designator: "CONFIG.COGNITO-IDP.DT.1",
        prefix: &[
            Row::Framework("NIST-CSF-v1.1", "PR.AC-4"),
            Row::Framework("PCI-DSS-v4.0.1", "8.2.5"),
            Row::Framework("CIS-v7.1", "16.3"),
        ],
        carries: &[
            Row::Framework("NIST-SP-800-53-r5", "AC-3"),
            Row::Framework("NIST-SP-800-53-r5", "AC-12"),
            Row::Framework("FedRAMP-r5", "AC-3"),
            Row::Framework("ISO-IEC-27001:2013-Annex-A", "A.9.2.3"),
            Row::Framework("PCI-DSS-v3.2.1", "8.2"),
            Row::Framework("PCI-DSS-v4.0", "8.2.5"),
            Row::Framework("PCI-DSS-v4.0.1", "8.2.1"),
            Row::Framework("PCI-DSS-v4.0.1", "8.3.3"),
            Row::Framework("CMMC-Level2", "AC.L2-3.1.1"),
            Row::Framework("CMMC-Level2", "AC.L2-3.1.2"),
            Row::Framework("NIST-SP-800-171-r2", "3.1.1"),
            Row::Framework("AWS-WAF-v10", "SEC02-BP01"),
            Row::Framework("AWS-WAF-v10", "SEC08-BP04"),
            Row::Framework("CRI-Profile-v2.2", "PR.AA-01.01"),
            Row::CommonControl("8vtkbmh266wkjbvuxcy20tfa2"),
        ],
        common_controls: &["8vtkbmh266wkjbvuxcy20tfa2"],
    },
    // The Redshift Serverless public-access control: its publication names the common
    // control it implements by the identifier the catalog publishes that common control
    // under, which this crate holds no entry of the published ontology for, and it names
    // the one boundary-protection enhancement in the two spellings its two publications
    // write enhancements with.
    PublishedSet {
        control: "1ks6hwrtiiia8t2djn1iys62x",
        designator: "SH.REDSHIFT-SERVERLESS.DT.3",
        prefix: &[
            Row::Framework("CRI-Profile-v2.2", "PR.IR-01.03"),
            Row::Framework("CRI-Profile-v2.2", "PR.AA-03.02"),
            Row::Framework("ISO-IEC-27001:2022-Annex-A", "8.22"),
        ],
        carries: &[
            Row::Framework("NIST-SP-800-53-r5", "SC-7(3)"),
            Row::Framework("CCCS-Medium-Cloud-Control-May-2019", "SC-7(3)"),
            Row::Framework("FedRAMP-r5", "SC-7 (3)"),
            Row::Framework("ACSC-ISM-02-Mar-2023", "ISM-1181"),
            Row::Framework("CRI-Profile-v2.2", "PR.AA-01.02"),
            Row::Framework("CRI-Profile-v2.2", "PR.AA-05.01"),
            Row::Framework("ACSC-Essential-Eight-Nov-2022", "ACSC-EE-ML3-5.4"),
            Row::Framework("PCI-DSS-v4.0.1", "1.3.1"),
            Row::Framework("PCI-DSS-v4.0.1", "1.4.2"),
            Row::CommonControl("1d01qjgc798y7qvapb22amb3a"),
            Row::CommonControl("epec2gl08tc9h34eje10vywyo"),
        ],
        common_controls: &["1d01qjgc798y7qvapb22amb3a", "epec2gl08tc9h34eje10vywyo"],
    },
    // The EC2 detailed-monitoring control: its publication names one COMMON_CONTROL row for
    // it, over a common control this crate holds no entry of the published ontology for, so
    // the row carries the identifier the catalog publishes that common control under — and
    // in particular not the asset-maintenance common control the catalog publishes a
    // DIFFERENT control against.
    PublishedSet {
        control: "27lgd3oknluio5kzcl324kr0d",
        designator: "CONFIG.EC2.DT.1",
        prefix: &[
            Row::Framework("PCI-DSS-v4.0.1", "10.4.2"),
            Row::Framework("ISO-IEC-27001:2022-Annex-A", "8.9"),
            Row::CommonControl("be13otgkbmy60qc52qmdvq7ko"),
        ],
        carries: &[
            Row::Framework("PCI-DSS-v4.0", "10.4.2"),
            Row::Framework("CRI-Profile-v2.2", "PR.PS-04.02"),
            Row::Framework("CRI-Profile-v2.2", "DE.AE-03.01"),
            Row::Framework("ISO-IEC-27001:2022-Annex-A", "8.15"),
            Row::Framework("ISO-IEC-27001:2022-Annex-A", "8.16"),
            Row::Framework("CRI-Profile-v2.2", "PR.IR-04.01"),
        ],
        common_controls: &["be13otgkbmy60qc52qmdvq7ko"],
    },
    // The Kinesis retention control: the COMMON_CONTROL row is published after the
    // framework rows, naming the data-retention common control under the identifier the
    // catalog publishes it under, and the set carries the retention requirement at the
    // control catalogue, at both baselines read from it and at each PCI DSS edition that
    // states it.
    PublishedSet {
        control: "45du52gha9l59sznumimptmcj",
        designator: "CONFIG.KINESIS.DT.1",
        prefix: &[
            Row::Framework("CRI-Profile-v2.2", "PR.PS-04.01"),
            Row::Framework("CRI-Profile-v2.2", "PR.PS-04.03"),
            Row::Framework("NIST-CSF-v1.1", "PR.IP-6"),
        ],
        carries: &[
            Row::CommonControl("cka0tukunopu3vqts04wqfq2z"),
            Row::Framework("FedRAMP-r4", "SI-12"),
            Row::Framework("NIST-SP-800-53-r5", "SI-12"),
            Row::Framework("FedRAMP-r5", "SI-12"),
            Row::Framework("PCI-DSS-v4.0", "3.2.1"),
            Row::Framework("PCI-DSS-v4.0.1", "3.2.1"),
            Row::Framework("PCI-DSS-v3.2.1", "3.1"),
        ],
        common_controls: &["cka0tukunopu3vqts04wqfq2z"],
    },
    // The proactive control over a security group opening a remote administration port:
    // its set opens with a control enhancement, carries the CIS benchmark at the edition
    // the catalog cross-walked the control at, and carries its COMMON_CONTROL row under the
    // identifier the catalog publishes that common control under.
    PublishedSet {
        control: "39o509cq5imkyls30q7qc6ynd",
        designator: "CT.EC2.PR.4",
        prefix: &[
            Row::Framework("FedRAMP-r5", "SC-7 (5)"),
            Row::Framework("NIST-CSF-v1.1", "PR.AC-5"),
            Row::Framework("CIS-AWS-Benchmark-v1.2", "4.2"),
            Row::Framework("FedRAMP-r5", "SC-7"),
            Row::Framework("FedRAMP-r4", "SC-7 (5)"),
            Row::Framework("PCI-DSS-v4.0", "1.3.1"),
            Row::Framework("PCI-DSS-v4.0.1", "1.3.2"),
        ],
        carries: &[
            Row::Framework("CIS-v8.0", "12.2"),
            Row::Framework("FedRAMP-r5", "AC-4"),
            Row::Framework("CIS-v7.1", "12.4"),
            Row::Framework("FedRAMP-r4", "SC-7"),
            Row::Framework("CIS-v8.0", "4.4"),
            Row::Framework("NIST-SP-800-53-r5", "SC-7"),
            Row::Framework("ACSC-ISM-02-Mar-2023", "ISM-1627"),
            Row::Framework("CIS-AWS-Benchmark-v1.2", "4.1"),
            Row::CommonControl("9vdb29o7zzu3aiwpqh5m35gvq"),
            Row::CommonControl("9b2ix5ogwa1b85c81k028juod"),
        ],
        common_controls: &["9vdb29o7zzu3aiwpqh5m35gvq", "9b2ix5ogwa1b85c81k028juod"],
    },
];

/// Every row of the table is served for its control, in the published order where the
/// publication fixes it, and no COMMON_CONTROL row other than the published one.
#[tokio::test]
async fn a_published_set_serves_the_rows_the_catalog_publishes_for_that_control() {
    let emulator = Emulator::new();

    for set in PUBLISHED_SETS {
        let arn = catalog_arn(set.control);
        let case = set.designator;
        let body = format!(r#"{{"Filter":{{"ControlArns":["{arn}"]}}}}"#);
        let reported = drain(&emulator, MAPPINGS_PATH, MAPPINGS_KEY, None, &body).await;
        assert!(
            reported.len() >= set.prefix.len() + set.carries.len(),
            "case {case}: expected at least {} published row(s), got {reported:?}",
            set.prefix.len() + set.carries.len()
        );

        // The places the publication fixes: the row published at a place is the row served
        // there, whatever its kind — a FRAMEWORK row published first is not served after
        // the COMMON_CONTROL rows.
        for (position, expected) in set.prefix.iter().enumerate() {
            let mapping = &reported[position];
            assert!(
                expected.is(mapping),
                "case {case} row {position}: expected the published row {expected:?}, got \
                 {mapping:?}"
            );
        }

        // The rows the publication carries past a place nothing can be served in: each is
        // served somewhere in the set rather than dropped with the place.
        for expected in set.carries {
            assert!(
                reported.iter().any(|mapping| expected.is(mapping)),
                "case {case}: expected the published row {expected:?} among the served set, \
                 got {reported:?}"
            );
        }

        // Which common controls the set names, exactly: a row naming one the publication
        // does not name for this control attributes the control to a common control the
        // catalog never published it against.
        let served: BTreeSet<&str> = reported
            .iter()
            .filter(|mapping| at_path(mapping, &["MappingType"]) == Some("COMMON_CONTROL"))
            .map(|mapping| {
                at_path(mapping, &["Mapping", "CommonControl", "CommonControlArn"])
                    .unwrap_or_else(|| panic!("case {case}: a COMMON_CONTROL row names an ARN"))
            })
            .collect();
        let published: BTreeSet<String> = set
            .common_controls
            .iter()
            .map(|identifier| catalog_kind_arn(COMMON_CONTROL, identifier))
            .collect();
        let published: BTreeSet<&str> = published.iter().map(String::as_str).collect();
        assert_eq!(
            served, published,
            "case {case}: expected the published COMMON_CONTROL target(s) {published:?}, got \
             {served:?}"
        );
    }
}

/// Every COMMON_CONTROL row the catalog serves names a common control by the identifier the
/// CATALOG publishes it under: one `ListCommonControls` returns, so a client can join a
/// mapping to the common-control taxonomy, or — for a common control this crate holds no
/// entry of the published ontology for — the identifier the catalog publishes that entry
/// under, recorded verbatim.
///
/// This is what a row served under an identifier derived locally fails: such an identifier
/// names no entry the catalog publishes at all, so the join yields nothing wherever the
/// client reads the catalog. The rows are every COMMON_CONTROL mapping the catalog serves,
/// read through the kind's own filter, rather than the table above alone.
#[tokio::test]
async fn every_common_control_row_names_a_common_control_the_catalog_serves() {
    let emulator = Emulator::new();

    let taxonomy: BTreeSet<String> = drain(
        &emulator,
        COMMON_CONTROLS_PATH,
        COMMON_CONTROLS_KEY,
        None,
        "{}",
    )
    .await
    .iter()
    .map(|entry| {
        at_path(entry, &["Arn"])
            .unwrap_or_else(|| panic!("case taxonomy: a common control names an Arn: {entry:?}"))
            .to_string()
    })
    .collect();
    assert!(
        !taxonomy.is_empty(),
        "case taxonomy: expected the catalog to publish common controls, got none"
    );
    let published_elsewhere: BTreeSet<String> =
        mapping_only_common_control_arns().into_iter().collect();
    assert!(
        !published_elsewhere.is_empty(),
        "case table: expected the catalog to publish mapping rows naming a common control by \
         its published identifier, got none"
    );

    let rows = drain(
        &emulator,
        MAPPINGS_PATH,
        MAPPINGS_KEY,
        None,
        r#"{"Filter":{"MappingTypes":["COMMON_CONTROL"]}}"#,
    )
    .await;
    assert!(
        !rows.is_empty(),
        "case catalog: expected the catalog to serve COMMON_CONTROL mappings, got none"
    );
    for row in &rows {
        let target = at_path(row, &["Mapping", "CommonControl", "CommonControlArn"])
            .unwrap_or_else(|| panic!("case row {row:?}: a COMMON_CONTROL row names an ARN"));
        assert!(
            taxonomy.contains(target) || published_elsewhere.contains(target),
            "case row {row:?}: {target} is neither a common control ListCommonControls serves \
             nor an identifier the catalog publishes a common control under"
        );
    }
}
