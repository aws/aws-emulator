// SPDX-License-Identifier: CC0-1.0

//! Cover for what a ROW of the read-only reference catalogue carries, driven over HTTP
//! through the same router the production emulator serves with.
//!
//! RULE: a reference catalogue the API only reads publishes, per entry, EVERY deployment
//! pattern the service publishes for that entry — every deployment model it offers, not
//! the family one of them belongs to — and, per row, the text and metadata the service
//! publishes WITH that row, held on the row itself: so a published pattern name is served
//! by every read that takes one, and a per-row member (a description, a document address)
//! is reported as published rather than withheld, restated from a sibling row or composed
//! from a template.
//!
//! The rows of both tables below span the catalogue rather than one cited entry: the
//! applications Launch Wizard deploys itself and the AWS Solutions Library solutions it
//! deploys for their owners, deployment models from single-instance to multi-zone
//! availability group and failover cluster, entry-level and pattern-level text, addresses
//! inside a guide and at a guide's own root, and a published sentence whose only
//! difference from its neighbour's is the publisher's trailing space.
//!
//! The tables are stated here, not read off another suite's, because this suite is about
//! the text of a row down to its whitespace. Source: the catalogue these same reads answer
//! from, as the service publishes it — the pattern names a client takes from
//! `ListWorkloadDeploymentPatterns` into `GetWorkloadDeploymentPattern` and
//! `CreateDeployment`, and the per-row text `ListWorkloads` and that listing carry.
//! `tests/all/catalogue_published_metadata.rs` holds the whole catalogue as one table;
//! this suite drives the rule over the rows that tell it apart.

use serde_json::{json, Value};

use crate::deployment_lifecycle::{create, get};
use crate::harness::Harness;

/// The routes the model binds the catalogue reads to.
const WORKLOADS_PATH: &str = "/listWorkloads";
/// See [`WORKLOADS_PATH`].
const PATTERNS_PATH: &str = "/listWorkloadDeploymentPatterns";
/// See [`WORKLOADS_PATH`].
const PATTERN_PATH: &str = "/getWorkloadDeploymentPattern";

/// The `WorkloadDeploymentPatternStatus` a published pattern is in
/// (`smithy_query(query="shape", shape="WorkloadDeploymentPatternStatus")`).
const ACTIVE: &str = "ACTIVE";

/// One deployment model a catalogue entry publishes: the entry, the
/// `deploymentPatternName` it publishes that model under, and what the model deploys.
///
/// The rows differ along the dimensions a client selects a pattern by — how many instances
/// the deployment places (one or several), how the database is made highly available (an
/// availability group or a failover cluster instance), which shared file system the cluster
/// attaches, which operating system and edition it installs, which network it deploys into,
/// and whether the entry is an application or a solution — so the rule is asserted over the
/// published models of several entries rather than over one family of one entry.
const PUBLISHED_MODELS: &[(&str, &str, &str)] = &[
    ("SQL", "SQLWindowsSingleNode", "one Windows instance"),
    ("SQL", "SQLLinuxSingleNode", "one Linux instance"),
    (
        "SQL",
        "SQLWindowsDeveloperEditionSingleNode",
        "one non-production Windows instance of the Developer edition",
    ),
    (
        "SQL",
        "SQLHAWindowsFCI",
        "a failover cluster instance on an FSx Windows file system",
    ),
    (
        "SQL",
        "SQLHAFCIONTAP",
        "a failover cluster instance on an FSx ONTAP file system",
    ),
    (
        "SQL",
        "SQLHAAlwaysOn",
        "an availability group across zones on Windows",
    ),
    (
        "SQL",
        "SQLHALinuxRhel",
        "an availability group across zones on RHEL",
    ),
    (
        "SAP",
        "SapNWOnHanaSingle",
        "an application and its database on one instance",
    ),
    (
        "SAP",
        "SapNWOnHanaHA",
        "an application and its database across two zones",
    ),
    (
        "MicrosoftActiveDirectory",
        "adAwsManagedNewVpc",
        "a managed directory in a network the deployment creates",
    ),
    (
        "RDGW",
        "RDGWExistingVpc",
        "gateway hosts in a network the caller already has",
    ),
    ("SO0310", "Default", "the one architecture a solution offers"),
];

/// One published member of one published row: the entry, the deployment pattern when the
/// row is a pattern of that entry (`None` for the entry's own row), the member, and the
/// value published for it.
struct PublishedMember {
    workload: &'static str,
    pattern: Option<&'static str>,
    member: &'static str,
    published: &'static str,
}

/// The per-row text and metadata the catalogue publishes, row by row.
///
/// The rows span both LEVELS the catalogue publishes text at (an entry and a deployment
/// pattern of it), the members it publishes per row (what the row deploys, the name it is
/// published under, and where it is documented), both kinds of publisher, both forms a
/// document address takes (a page inside a guide and a guide's own root), and both ends of
/// the whitespace question: a published blank, and two rows whose sentences differ by the
/// publisher's trailing space alone.
const PUBLISHED_MEMBERS: &[PublishedMember] = &[
    // The entry whose published description says what the component does, rather than the
    // guided-deployment formula the other application entries carry.
    PublishedMember {
        workload: "RDGW",
        pattern: None,
        member: "description",
        published: "AWS Launch Wizard Remote Desktop Gateway (RDGW) uses the Remote \
                    Desktop Protocol (RDP) over HTTPS to establish a secure, encrypted \
                    connection between remote users and EC2 instances running Microsoft \
                    Windows, without a virtual private network (VPN). RDP connections \
                    that use an RDGW help reduce the attack surface on your Windows-based \
                    instances while providing a remote administration solution for \
                    administrators.",
    },
    PublishedMember {
        workload: "RDGW",
        pattern: None,
        member: "documentationUrl",
        published: "https://docs.aws.amazon.com/launchwizard/latest/userguide/\
                    launch-wizard-remote-desktop-gateway.html",
    },
    // A document address published at the root of a solution's own guide, beside the
    // addresses that name a page inside one.
    PublishedMember {
        workload: "SO0310",
        pattern: None,
        member: "documentationUrl",
        published: "https://docs.aws.amazon.com/solutions/latest/deepracer-on-aws/",
    },
    PublishedMember {
        workload: "SQL",
        pattern: None,
        member: "documentationUrl",
        published: "https://docs.aws.amazon.com/launchwizard/latest/userguide/\
                    launch-wizard-sql.html",
    },
    // The entry's sentence and its one pattern's are the same words with ONE difference:
    // the pattern row's ends in the publisher's trailing space.
    PublishedMember {
        workload: "SO0310",
        pattern: None,
        member: "description",
        published: "DeepRacer on AWS is the latest evolution of AWS DeepRacer, delivering \
                    a self-hosted reinforcement learning solution you can deploy to your \
                    AWS account to train and evaluate autonomous-driving models in a 3D \
                    simulated environment.",
    },
    PublishedMember {
        workload: "SO0310",
        pattern: Some("Default"),
        member: "description",
        published: "DeepRacer on AWS is the latest evolution of AWS DeepRacer, delivering \
                    a self-hosted reinforcement learning solution you can deploy to your \
                    AWS account to train and evaluate autonomous-driving models in a 3D \
                    simulated environment. ",
    },
    // Two single-instance rows of one entry, published with the noun each one's publisher
    // uses for what it deploys and for the database under it.
    PublishedMember {
        workload: "SAP",
        pattern: Some("SapNWOnHanaSingle"),
        member: "description",
        published: "Deploy an SAP NetWeaver system on the same Amazon EC2 instance as \
                    your SAP HANA database.",
    },
    PublishedMember {
        workload: "SAP",
        pattern: Some("SapNWOnAseSingle"),
        member: "description",
        published: "Deploy an SAP application on the same Amazon EC2 instance as your \
                    SAP ASE Database.",
    },
    PublishedMember {
        workload: "SQL",
        pattern: Some("SQLHAWindowsFCI"),
        member: "description",
        published: "Builds a new AWS environment including VPC and other infrastructure \
                    components (optional), and then deploys SQL Server using Windows \
                    Server Failover Clustering (WSFC) with FSx Windows storage options.",
    },
    PublishedMember {
        workload: "SQL",
        pattern: Some("SQLWindowsDeveloperEditionSingleNode"),
        member: "displayName",
        published: "SQL Server Developer Edition - Single Node - Windows",
    },
    // A row the catalogue publishes BLANK text for carries that blank, which is a
    // published value like any other.
    PublishedMember {
        workload: "RDGW",
        pattern: Some("RDGWExistingVpc"),
        member: "description",
        published: " ",
    },
];

/// The `workloads` the catalogue listing reports, keyed by `workloadName`.
async fn listed_entries(harness: &Harness) -> Vec<Value> {
    let body = harness.ok("listWorkloads", WORKLOADS_PATH, json!({})).await;
    body["workloads"]
        .as_array()
        .unwrap_or_else(|| panic!("ListWorkloads must report a workloads list, got {body}"))
        .clone()
}

/// The `workloadDeploymentPatterns` the per-workload listing reports for `workload`.
async fn listed_patterns(harness: &Harness, workload: &str) -> Vec<Value> {
    let body = harness
        .ok(workload, PATTERNS_PATH, json!({"workloadName": workload}))
        .await;
    body["workloadDeploymentPatterns"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {workload:?}: the listing reported no workloadDeploymentPatterns: {body}")
        })
        .clone()
}

/// The summary the listing reports for one published row, found by the member that names
/// it.
fn row_named<'a>(case: &str, listed: &'a [Value], member: &str, name: &str) -> &'a Value {
    listed
        .iter()
        .find(|summary| summary[member].as_str() == Some(name))
        .unwrap_or_else(|| {
            let reported: Vec<&str> = listed
                .iter()
                .map(|summary| summary[member].as_str().unwrap_or_default())
                .collect();
            panic!("case {case:?}: expected the listing to publish {name:?}, got {reported:?}")
        })
}

#[tokio::test]
async fn every_deployment_model_the_catalogue_publishes_is_served_through_the_whole_chain() {
    let harness = Harness::new();
    for (row, (workload, pattern, model)) in PUBLISHED_MODELS.iter().enumerate() {
        let case = format!("{workload}/{pattern} deploying {model}");

        // The listing publishes the model under its own name, exactly once: membership is
        // what a client enumerating an entry's patterns selects from.
        let listed = listed_patterns(&harness, workload).await;
        let matching = listed
            .iter()
            .filter(|summary| summary["deploymentPatternName"].as_str() == Some(*pattern))
            .count();
        assert_eq!(
            matching, 1,
            "case {case:?}: expected the entry's listing to publish this model once, got \
             {matching} of {} reported patterns",
            listed.len()
        );
        let summary = row_named(&case, &listed, "deploymentPatternName", pattern);
        for (member, published) in [("workloadName", *workload), ("status", ACTIVE)] {
            let got = summary[member].as_str().unwrap_or_default();
            assert_eq!(
                got, published,
                "case {case:?}: expected {member} {published:?}, got {got:?}"
            );
        }

        // The name the listing handed out resolves in the read that takes one, and reports
        // the same row: the listing's membership and the row's text are one record.
        let read = harness
            .ok(
                &case,
                PATTERN_PATH,
                json!({"workloadName": workload, "deploymentPatternName": pattern}),
            )
            .await;
        let data = read["workloadDeploymentPattern"].clone();
        for member in [
            "workloadName",
            "deploymentPatternName",
            "displayName",
            "description",
            "workloadVersionName",
            "deploymentPatternVersionName",
            "status",
        ] {
            assert_eq!(
                data[member], summary[member],
                "case {case:?}: the pattern read's {member} must be the listing's, got {} vs {}",
                data[member], summary[member]
            );
        }

        // And the published row backs a deployment rather than a listing alone: a create
        // naming it is accepted and reads back under the workload and pattern it named.
        let id = create(&harness, &case, workload, pattern, &format!("model-{row}")).await;
        let deployment = get(&harness, &case, &id).await;
        for (member, named) in [("workloadName", *workload), ("patternName", *pattern)] {
            let got = deployment[member].as_str().unwrap_or_default();
            assert_eq!(
                got, named,
                "case {case:?}: the deployment must read back under {member} {named:?}, got \
                 {got:?}"
            );
        }
    }
}

#[tokio::test]
async fn every_row_reports_the_text_and_metadata_published_with_that_row() {
    let harness = Harness::new();
    let entries = listed_entries(&harness).await;

    for row in PUBLISHED_MEMBERS {
        let case = match row.pattern {
            Some(pattern) => format!("{}/{pattern} {}", row.workload, row.member),
            None => format!("{} {}", row.workload, row.member),
        };
        // Entry-level members are read off the workload listing, pattern-level ones off
        // that entry's pattern listing — the two reads a client discovers the catalogue
        // through.
        let reported = match row.pattern {
            Some(pattern) => {
                let listed = listed_patterns(&harness, row.workload).await;
                row_named(&case, &listed, "deploymentPatternName", pattern)[row.member].clone()
            }
            None => row_named(&case, &entries, "workloadName", row.workload)[row.member].clone(),
        };
        let reported = reported.as_str().unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the published member to be reported as text, got \
                 {reported}"
            )
        });
        // Byte for byte: a catalogue's prose is data of the row that states it, so its
        // wording, its capitalisation and its whitespace are all published values.
        assert_eq!(
            reported, row.published,
            "case {case:?}: expected the published {} {:?}, got {reported:?}",
            row.member, row.published
        );
    }

    // No row's value is the one held for another row: the two rows of the table that
    // publish the same words differ by the publisher's trailing space, and the entries
    // documented in different guides each report their own address.
    let same_words: Vec<&PublishedMember> = PUBLISHED_MEMBERS
        .iter()
        .filter(|row| row.workload == "SO0310" && row.member == "description")
        .collect();
    assert_eq!(
        same_words.len(),
        2,
        "the table must hold the entry row and the pattern row of the entry that publishes \
         one sentence at both levels, got {}",
        same_words.len()
    );
    assert_ne!(
        same_words[0].published, same_words[1].published,
        "the entry's sentence and its pattern's are separate published values, got {:?}",
        same_words[0].published
    );

    // And the whole catalogue, not only the rows above, reports each entry's document as
    // the entry's own: no two entries report one address, so no row's document is filled
    // in from another's.
    let mut addresses: Vec<String> = Vec::new();
    for summary in &entries {
        let workload = summary["workloadName"].as_str().unwrap_or_default();
        if let Some(document) = summary["documentationUrl"].as_str() {
            assert!(
                document.starts_with("https://") && !document.contains(char::is_whitespace),
                "case {workload:?}: a published document must be an absolute https address, \
                 got {document:?}"
            );
            addresses.push(document.to_string());
        }
    }
    let mut distinct_addresses = addresses.clone();
    distinct_addresses.sort_unstable();
    distinct_addresses.dedup();
    assert_eq!(
        distinct_addresses.len(),
        addresses.len(),
        "every entry must report the document published with IT, got {addresses:?}"
    );
}
