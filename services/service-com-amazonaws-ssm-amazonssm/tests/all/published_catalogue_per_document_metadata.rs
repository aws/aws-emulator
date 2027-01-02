// SPDX-License-Identifier: CC0-1.0

//! The metadata a read reports for a document Systems Manager PUBLISHES belongs to THAT
//! document, through `ListDocuments` and `DescribeDocument`.
//!
//! RULE under test: nobody in an account creates a document Amazon publishes, so every member
//! a read reports for one is Amazon's own published datum for that one document — the format
//! its body is authored in ("the document format, either JSON or YAML",
//! `DocumentIdentifier$DocumentFormat`), the schema version it declares ("the schema version",
//! pattern `^([0-9]+)\.([0-9]+)$`), the type its content is ("the document type", the modelled
//! `DocumentType` enum), the resource types it acts on ("the target type which defines the
//! kinds of resources the document can run on. For example, `/AWS::EC2::Instance`"), the
//! platforms it is compatible with, and the classifications it is published under. None of
//! them is a property of the FAMILY the document belongs to: two documents that do the same
//! job for two providers, or two command documents of one reference, differ on these members
//! wherever Amazon published them differently.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router. Nothing reaches into the state struct.
//!
//! The rows differ along exactly what the rule generalises over: the authored FORMAT (both the
//! model declares for a document tree), the document TYPE (a runbook, a command document, a
//! CloudFormation template, a conformance-pack template), the SCHEMA generation (the current
//! command generation and the legacy one Systems Manager still publishes documents in), the
//! presence of a TARGET TYPE and of a CLASSIFICATION, and the platform compatibility a type
//! leaves a document with — including two pairs that share a family and differ inside it.

use serde_json::{json, Value};

use crate::parameter_store::{call, router};
use crate::published_document_dates::list_documents;

/// What the catalogue publishes for ONE document, as a client reads it back.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    name: &'static str,
    /// "The document format, either JSON or YAML".
    format: &'static str,
    /// A `DocumentType` the model's enum declares.
    document_type: &'static str,
    /// "The schema version" the document's content declares.
    schema_version: &'static str,
    /// The platforms the document is reported compatible with, in the modelled enum's order.
    platforms: &'static [&'static str],
    /// "The target type which defines the kinds of resources the document can run on", or
    /// `None` for a document the catalogue names none for.
    target_type: Option<&'static str>,
    /// The classifications the document is published under, as `CategoryEnum` values, or an
    /// EMPTY slice for a document Systems Manager has not classified — which a listing reports
    /// by omitting the member rather than by an empty list.
    categories: &'static [&'static str],
}

/// The rows: each one a document of the published catalogue, chosen so that every member
/// above takes more than one value across the table and so that two pairs differ INSIDE one
/// family.
const ROWS: &[Row] = &[
    Row {
        case: "the hybrid runbook that installs the agent on a Google Cloud node",
        name: "AWS-InstallSSMAgentOnGCP",
        format: "YAML",
        document_type: "Automation",
        schema_version: "0.3",
        platforms: &["Windows", "Linux", "MacOS"],
        target_type: None,
        categories: &["ApplicationManagement"],
    },
    Row {
        case: "a child runbook of that same family",
        name: "AWS-InstallSSMAgentOnGCP-VerifyVMStatus",
        format: "YAML",
        document_type: "Automation",
        schema_version: "0.3",
        platforms: &["Windows", "Linux", "MacOS"],
        target_type: None,
        categories: &["ApplicationManagement"],
    },
    Row {
        case: "the sibling of that runbook for a Microsoft Azure node, authored in JSON",
        name: "AWS-InstallSSMAgentOnAzure",
        format: "JSON",
        document_type: "Automation",
        schema_version: "0.3",
        platforms: &["Windows", "Linux", "MacOS"],
        target_type: None,
        categories: &[],
    },
    Row {
        case: "a runbook that acts on an Amazon EBS volume, authored in YAML",
        name: "AWS-ArchiveEBSVolumeSnapshots",
        format: "YAML",
        document_type: "Automation",
        schema_version: "0.3",
        platforms: &["Windows", "Linux", "MacOS"],
        target_type: Some("/AWS::EC2::Volume"),
        categories: &["InstanceManagement"],
    },
    Row {
        case: "a runbook that acts on the same resource type, authored in JSON",
        name: "AWS-AttachEBSVolume",
        format: "JSON",
        document_type: "Automation",
        schema_version: "0.3",
        platforms: &["Windows", "Linux", "MacOS"],
        target_type: Some("/AWS::EC2::Volume"),
        categories: &["InstanceManagement"],
    },
    Row {
        case: "a runbook that acts on a snapshot rather than on the volume it was taken of",
        name: "AWS-CopySnapshot",
        format: "JSON",
        document_type: "Automation",
        schema_version: "0.3",
        platforms: &["Windows", "Linux", "MacOS"],
        target_type: Some("/AWS::EC2::Snapshot"),
        categories: &[],
    },
    Row {
        case: "a command document Systems Manager still publishes at the legacy 1.2 schema",
        name: "AWS-ApplyPatchBaseline",
        format: "JSON",
        document_type: "Command",
        schema_version: "1.2",
        platforms: &["Windows"],
        target_type: Some("/AWS::EC2::Instance"),
        categories: &["PatchManagement"],
    },
    Row {
        case: "a command document of the same reference at the 2.2 schema",
        name: "AWS-ApplyChefRecipes",
        format: "JSON",
        document_type: "Command",
        schema_version: "2.2",
        platforms: &["Windows", "Linux"],
        target_type: Some("/AWS::EC2::Instance"),
        categories: &["ConfigurationManagement"],
    },
    Row {
        case: "a Quick Start, whose content is the CloudFormation template it deploys",
        name: "AWSQuickStarts-AWS-VPC",
        format: "YAML",
        document_type: "CloudFormation",
        schema_version: "1.0",
        platforms: &[],
        target_type: None,
        categories: &[],
    },
    Row {
        case: "another Quick Start of that family",
        name: "AWSQuickStarts-Microsoft-IIS-Existing-VPC",
        format: "YAML",
        document_type: "CloudFormation",
        schema_version: "1.0",
        platforms: &[],
        target_type: None,
        categories: &[],
    },
    Row {
        case: "a runbook that creates another service's resources, authored in YAML",
        name: "AWSRefactorSpaces-CreateResources",
        format: "YAML",
        document_type: "Automation",
        schema_version: "0.3",
        platforms: &["Windows", "Linux", "MacOS"],
        target_type: None,
        categories: &[],
    },
    Row {
        case: "a conformance-pack template, which runs nothing on a node",
        name: "AWSConformancePacks-SecurityBestPracticesforEKS",
        format: "JSON",
        document_type: "ConformancePackTemplate",
        schema_version: "1.0",
        platforms: &[],
        target_type: None,
        categories: &[],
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

/// Every member a listing reports for a published document is that document's own published
/// datum, and the describe of the same document agrees with it.
#[tokio::test]
async fn a_listed_published_document_carries_its_own_published_metadata() {
    let router = router();
    let listed = list_documents(&router).await;

    for row in ROWS {
        let case = row.case;
        let identifier = listed.get(row.name).unwrap_or_else(|| {
            panic!("case {case:?}: a listing must report {}", row.name);
        });

        assert_eq!(
            (
                identifier["DocumentFormat"].as_str(),
                identifier["DocumentType"].as_str(),
                identifier["SchemaVersion"].as_str(),
                identifier["TargetType"].as_str(),
            ),
            (
                Some(row.format),
                Some(row.document_type),
                Some(row.schema_version),
                row.target_type,
            ),
            "case {case:?}: expected {} to be listed as {} {} at schema {} for {:?}, got \
             {identifier}",
            row.name,
            row.format,
            row.document_type,
            row.schema_version,
            row.target_type
        );

        let platforms = string_list(identifier, "PlatformTypes");
        assert_eq!(
            platforms,
            owned(row.platforms),
            "case {case:?}: expected PlatformTypes {:?}, got {identifier}",
            row.platforms
        );

        // A document Systems Manager has not classified carries NO `Categories` member at
        // all, rather than an empty list.
        assert_eq!(
            identifier["Categories"].is_null(),
            row.categories.is_empty(),
            "case {case:?}: a classified document lists its classifications and an \
             unclassified one carries no member, expected {:?}, got {identifier}",
            row.categories
        );
        assert_eq!(
            string_list(identifier, "Categories"),
            owned(row.categories),
            "case {case:?}: expected Categories {:?}, got {identifier}",
            row.categories
        );

        // The describe projects the same record, so no two reads of one published document
        // can disagree about what Amazon published.
        let (status, response) = call(&router, "DescribeDocument", &json!({ "Name": row.name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeDocument must resolve {} without a create, got {status} \
             {response}",
            row.name
        );
        let document = &response["Document"];
        assert_eq!(
            (
                document["DocumentFormat"].as_str(),
                document["DocumentType"].as_str(),
                document["SchemaVersion"].as_str(),
                document["TargetType"].as_str(),
            ),
            (
                Some(row.format),
                Some(row.document_type),
                Some(row.schema_version),
                row.target_type,
            ),
            "case {case:?}: the describe must report the same metadata as the listing, got \
             {document}"
        );
        assert_eq!(
            string_list(document, "CategoryEnum"),
            owned(row.categories),
            "case {case:?}: expected CategoryEnum {:?}, got {document}",
            row.categories
        );
        assert_eq!(
            string_list(document, "PlatformTypes"),
            owned(row.platforms),
            "case {case:?}: the describe must report the same PlatformTypes {:?}, got \
             {document}",
            row.platforms
        );
    }
}

/// A GUARD on the table above rather than on the service: it holds that the rows span more than
/// one value of each member and that the two pairs sharing a family differ inside it, so the
/// suite above cannot be satisfied by a catalogue filled from one template per family. The
/// behaviour itself is asserted end to end by
/// [`a_listed_published_document_carries_its_own_published_metadata`].
#[test]
fn the_catalogue_metadata_is_per_document_rather_than_per_family() {
    for (member, values) in [
        (
            "DocumentFormat",
            ROWS.iter().map(|row| row.format).collect::<Vec<_>>(),
        ),
        (
            "DocumentType",
            ROWS.iter().map(|row| row.document_type).collect::<Vec<_>>(),
        ),
        (
            "SchemaVersion",
            ROWS.iter()
                .map(|row| row.schema_version)
                .collect::<Vec<_>>(),
        ),
    ] {
        let distinct: std::collections::BTreeSet<&str> = values.iter().copied().collect();
        assert!(
            distinct.len() > 1,
            "case {member:?}: the rows must span more than one value, got {distinct:?}"
        );
    }

    // Which member of a row the pair below differs on.
    type Member = fn(&Row) -> &'static str;
    /// (case, the two entries of one family that differ, the member they differ on)
    type Pair = (&'static str, &'static str, &'static str, Member);

    let pairs: &[Pair] = &[
        (
            "the hybrid agent-install runbooks of two providers",
            "AWS-InstallSSMAgentOnGCP",
            "AWS-InstallSSMAgentOnAzure",
            |row| row.format,
        ),
        (
            "two command documents of the one reference",
            "AWS-ApplyPatchBaseline",
            "AWS-ApplyChefRecipes",
            |row| row.schema_version,
        ),
    ];
    for (case, left, right, member) in pairs {
        let find = |name: &str| {
            ROWS.iter()
                .find(|row| row.name == name)
                .unwrap_or_else(|| panic!("case {case:?}: {name} must be a row"))
        };
        let (held, other) = (member(find(left)), member(find(right)));
        assert_ne!(
            held, other,
            "case {case:?}: {left} and {right} must differ, got {held} for both"
        );
    }
}
