// SPDX-License-Identifier: CC0-1.0

//! The CLASSIFICATIONS a read reports for a document Systems Manager publishes, through
//! `ListDocuments` and `DescribeDocument`.
//!
//! RULE under test: nobody in an account creates a document Amazon publishes, so every member
//! a read reports for one is Amazon's own published datum for THAT document rather than a
//! value filled in from the family it belongs to — "the classification of a document to help
//! you identify and categorize its use" (`smithy_query(query="shape",
//! shape="DocumentDescription")`, member `Category`, with `CategoryEnum` "the value that
//! identifies a document's category", each a list of at most three values) included. So a
//! document the catalogue classifies reports its own classifications, a document it classifies
//! under none reports the member not at all, and two documents of ONE family differ wherever
//! Amazon classified them differently.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router. Nothing reaches into the state struct.
//!
//! The rows differ along what the rule generalises over: how many classifications a document
//! carries (none, one, two), which classification it is (each one the catalogue uses), the
//! document TYPE that carries it (an Automation runbook, a command document, a session
//! document, a template), what the document's USE is (putting software on a node, acting on the
//! node itself, acting on another service's resource, patching, applying a configuration
//! tool's content), and whether the document shares its family with one classified differently.

use serde_json::{json, Value};

use crate::parameter_store::{call, router};
use crate::published_document_dates::list_documents;

/// What the catalogue publishes as ONE document's classification, as a client reads it back.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    name: &'static str,
    /// The `CategoryEnum` values the document is published under, in the order a read reports
    /// them — EMPTY for a document Systems Manager classifies under none, which a listing
    /// reports by carrying no member at all.
    categories: &'static [&'static str],
    /// The human-readable `Category` spelling of each value above, which a describe reports
    /// beside them.
    labels: &'static [&'static str],
}

/// The rows: documents of the published catalogue chosen so that the classification member
/// takes more than one value across the table, including pairs inside one family that differ.
const ROWS: &[Row] = &[
    Row {
        case: "a command document that installs a package on a managed node",
        name: "AWS-ConfigureAWSPackage",
        categories: &["ApplicationManagement"],
        labels: &["Application management"],
    },
    Row {
        case: "a command document that installs an application on a Windows node",
        name: "AWS-InstallApplication",
        categories: &["ApplicationManagement"],
        labels: &["Application management"],
    },
    Row {
        case: "the hybrid runbook that installs the agent on a Google Cloud node",
        name: "AWS-InstallSSMAgentOnGCP",
        categories: &["ApplicationManagement"],
        labels: &["Application management"],
    },
    Row {
        case: "a child runbook of that same family, which activates what it installed",
        name: "AWS-InstallSSMAgentOnGCP-SetupAndActivation",
        categories: &["ApplicationManagement"],
        labels: &["Application management"],
    },
    Row {
        case: "the sibling of that runbook for a Microsoft Azure node, classified under none",
        name: "AWS-InstallSSMAgentOnAzure",
        categories: &[],
        labels: &[],
    },
    Row {
        case: "a runbook that acts on another service's resource rather than on a node",
        name: "AWS-ConfigureCloudTrailLogging",
        categories: &["ResourceManagement"],
        labels: &["Resource management"],
    },
    Row {
        case: "a command document that acts on the node itself",
        name: "AWS-JoinDirectoryServiceDomain",
        categories: &["InstanceManagement"],
        labels: &["Instance management"],
    },
    Row {
        case: "a runbook that acts on a node's snapshots",
        name: "AWS-CreateSnapshot",
        categories: &["InstanceManagement"],
        labels: &["Instance management"],
    },
    Row {
        case: "an EC2 lifecycle runbook the catalogue classifies under one category",
        name: "AWS-StartEC2Instance",
        categories: &["InstanceManagement"],
        labels: &["Instance management"],
    },
    Row {
        case: "its sibling in that same family, classified under two",
        name: "AWS-StopEC2Instance",
        categories: &["InstanceManagement", "CostManagement"],
        labels: &["Instance management", "Cost management"],
    },
    Row {
        case: "a second runbook of that family classified under two",
        name: "AWS-ResizeInstance",
        categories: &["InstanceManagement", "CostManagement"],
        labels: &["Instance management", "Cost management"],
    },
    Row {
        case: "a command document that patches a node",
        name: "AWS-ApplyPatchBaseline",
        categories: &["PatchManagement"],
        labels: &["Patch management"],
    },
    Row {
        case: "a command document that applies a configuration tool's own content",
        name: "AWS-ApplyChefRecipes",
        categories: &["ConfigurationManagement"],
        labels: &["Configuration management"],
    },
    Row {
        case: "a command document of that same reference the catalogue classifies under none",
        name: "AWS-ConfigureDocker",
        categories: &[],
        labels: &[],
    },
    Row {
        case: "a session document, which the catalogue classifies under none",
        name: "AWS-StartSSHSession",
        categories: &[],
        labels: &[],
    },
    Row {
        case: "a conformance-pack template, which the catalogue classifies under none",
        name: "AWSConformancePacks-SecurityBestPracticesforEKS",
        categories: &[],
        labels: &[],
    },
];

/// The string list `member` carries on `reported`, as owned strings — EMPTY both for a member
/// reported as an empty list and for one the report omits.
fn string_list(reported: &Value, member: &str) -> Vec<String> {
    reported[member]
        .as_array()
        .map(|values| {
            values
                .iter()
                .map(|value| value.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The row's expectation as owned strings.
fn owned(expected: &[&str]) -> Vec<String> {
    expected.iter().map(|value| (*value).to_string()).collect()
}

/// Every classification a read reports for a published document is that document's own, and
/// the listing and the describe report the same one.
#[tokio::test]
async fn a_published_documents_classifications_are_its_own_published_data() {
    let router = router();
    let listed = list_documents(&router).await;

    for row in ROWS {
        let case = row.case;
        let identifier = listed
            .get(row.name)
            .unwrap_or_else(|| panic!("case {case:?}: a listing must report {}", row.name));

        // A document Systems Manager has not classified carries NO member at all, rather than
        // an empty list.
        assert_eq!(
            identifier["Categories"].is_null(),
            row.categories.is_empty(),
            "case {case:?}: expected Categories {:?} on {}, got {identifier}",
            row.categories,
            row.name
        );
        assert_eq!(
            string_list(identifier, "Categories"),
            owned(row.categories),
            "case {case:?}: expected Categories {:?} on {}, got {identifier}",
            row.categories,
            row.name
        );

        let (status, response) = call(&router, "DescribeDocument", &json!({ "Name": row.name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeDocument must resolve {} without a create, got {status} \
             {response}",
            row.name
        );
        let document = &response["Document"];
        assert_eq!(
            string_list(document, "CategoryEnum"),
            owned(row.categories),
            "case {case:?}: the describe must report the same classifications {:?}, got \
             {document}",
            row.categories
        );
        // `Category` and `CategoryEnum` are one classification spelled two ways, so the
        // describe can never name different categories in its two members.
        assert_eq!(
            string_list(document, "Category"),
            owned(row.labels),
            "case {case:?}: expected Category {:?}, got {document}",
            row.labels
        );
    }
}

/// A GUARD on the table above rather than on the service: it holds that the rows span more
/// than one classification and that the entries sharing a family differ inside it, so the
/// suite above cannot be satisfied by a catalogue that classifies a whole family alike. The
/// behaviour itself is asserted end to end by
/// [`a_published_documents_classifications_are_its_own_published_data`].
#[test]
fn the_rows_span_more_than_one_classification_per_family() {
    let distinct: std::collections::BTreeSet<Vec<&str>> =
        ROWS.iter().map(|row| row.categories.to_vec()).collect();
    assert!(
        distinct.len() > 3,
        "the rows must span several classification sets, got {distinct:?}"
    );
    for row in ROWS {
        assert_eq!(
            row.categories.len(),
            row.labels.len(),
            "case {:?}: every classification has one spelling of each kind, got {:?} against \
             {:?}",
            row.case,
            row.categories,
            row.labels
        );
        assert!(
            row.categories.len() <= 3,
            "case {:?}: a CategoryEnumList holds at most three values, got {:?}",
            row.case,
            row.categories
        );
    }

    // (case, two entries of ONE family, which the catalogue classifies differently)
    let pairs: &[(&str, &str, &str)] = &[
        (
            "two EC2 lifecycle runbooks",
            "AWS-StartEC2Instance",
            "AWS-StopEC2Instance",
        ),
        (
            "two command documents of the one reference",
            "AWS-ApplyChefRecipes",
            "AWS-ConfigureDocker",
        ),
        (
            "a command document that puts software on a node against one that acts on the node",
            "AWS-ConfigureAWSPackage",
            "AWS-JoinDirectoryServiceDomain",
        ),
        (
            "the hybrid agent-install runbooks of two providers",
            "AWS-InstallSSMAgentOnGCP",
            "AWS-InstallSSMAgentOnAzure",
        ),
    ];
    for (case, left, right) in pairs {
        let find = |name: &str| {
            ROWS.iter()
                .find(|row| row.name == name)
                .unwrap_or_else(|| panic!("case {case:?}: {name} must be a row"))
        };
        let (held, other) = (find(left).categories, find(right).categories);
        assert_ne!(
            held, other,
            "case {case:?}: {left} and {right} must be classified differently, got {held:?} \
             for both"
        );
    }
}
