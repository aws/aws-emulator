// SPDX-License-Identifier: CC0-1.0

//! The control mappings the Control Catalog publishes, as data: one entry per control,
//! carrying that control's published mapping rows in the order the catalog publishes
//! them.
//!
//! ## Why a control's mapping set is content rather than a derivation
//!
//! `ListControlMappings` "[r]eturns a paginated list of control mappings from the Control
//! Catalog", each row carrying the control's ARN, a `MappingType` and the matching
//! `Mapping` union member
//! (`smithy_query(query="operation", operation="ListControlMappings",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`).
//! Which rows a control has — which compliance-framework requirement, under which
//! framework designator, and which common control — is a fact the catalog PUBLISHES about
//! that control, exactly as its name and its description are: it is not a function of the
//! control's row, of the objective the control implements or of anything in the request,
//! and the catalog is account- and Region-independent, so one control ARN carries one
//! mapping set for every caller and on every run. So a control whose published rows this
//! crate records is served from them, in the order they are published, rather than from
//! the cross-walk of the objective it implements.
//!
//! A control this table does not name keeps that cross-walk
//! (`super::published_controls::framework_mappings`, plus the common control its row says
//! it implements), which is all a control whose published mapping set is not recorded here
//! can be served under. The relations between two controls the catalog's control table
//! publishes are recorded with the pair they hold between
//! (`super::published_controls::RELATED_CONTROLS`) rather than per control, because such a
//! relation is reported from both sides; a control's RELATED_CONTROL rows therefore come
//! from there as well as from the place its published set gives them.
//!
//! ## A mapping set is published per control ARN, not per control record
//!
//! What the catalog publishes about a control is more than one fact: the record that
//! DESCRIBES it (`Name`, `Description`, `Behavior`, `Severity`, `Implementation`, the
//! Regions it deploys to — `super::published_controls`) and the mapping set that says what
//! it satisfies, implements and relates to (this table). They are published under one ARN
//! but they are separate content, and this crate holds the second for controls it holds no
//! record of: an entry below therefore names its control either by the `slug` of its row in
//! `super::published_controls` or, for a control whose record this crate does not hold, by
//! the opaque identifier the catalog publishes that control's ARN under
//! ([`PublishedControlRef`]). A set recorded under an identifier is served exactly as a set
//! recorded under a slug, because `ListControlMappings` reports what the catalog publishes
//! for the ARN the caller filtered on; which of the catalog's other operations this
//! emulator can also answer for that ARN is a property of how far its control table reaches,
//! not of the published mapping, so it neither empties the set nor drops a row from it.
//!
//! ## Where the values come from
//!
//! Source: the Control Catalog's own published control-mapping table — the rows
//! `ListControlMappings` returns for the control. A FRAMEWORK row names a published
//! framework by the designator the catalog publishes it under, paired with that
//! framework's own identifier for the requirement (the designators are the ones
//! `super::published_controls` declares); a COMMON_CONTROL row names the common control
//! the control implements, written here as that entry's slug in
//! `super::published_ontology` so the row is served under the ARN the catalog serves that
//! entry under and resolves through `ListCommonControls`.
//!
//! An entry carries the published rows this crate HOLDS for its control, which for a
//! control the catalog publishes many rows for is part of that control's published set:
//! a row this crate does not hold is left out rather than minted, because a
//! framework/item pair the catalog never published for a control is invented evidence in
//! a compliance report. A row is served under the identifier the catalog PUBLISHES for what
//! it names and under no other: a COMMON_CONTROL row names its target by the identifier the
//! catalog assigns that common control and a RELATED_CONTROL row names the related control
//! by the identifier the catalog assigns it, so each joins to the catalog a client reads
//! rather than to an identifier derived here. An identifier is never DERIVED for a target
//! ([`super::catalog_id`]), which would name nothing the catalog publishes; but holding no
//! record of what a row names is not such a case, for either kind of target: a row whose
//! target this crate holds no record of is recorded by the identifier the catalog publishes
//! that target under ([`PublishedControlRef::Identifier`],
//! [`PublishedCommonControlRef::Identifier`]) and served from it, because the published
//! identifier is what the row carries and the catalog publishes the row whether or not this
//! crate records the target's own entry. Dropping such a row would report a control as
//! implementing no common control the catalog publishes it against, which is the same
//! fabrication the other way round.
//!
//! Each row below is one the catalog's own answer for that control carries. Where that
//! answer also fixes the row's PLACE in the set, the row is recorded in that place, so a
//! client reading the set in order reads it in the order the catalog publishes it. A row
//! whose place this crate does not hold takes the first place the publication leaves free,
//! after every row whose place it does hold.

use super::published_controls::{
    FrameworkItem, ACSC_ESSENTIAL_EIGHT_NOV_2022, ACSC_ISM_02_MAR_2023, AWS_WAF_V10,
    CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, CIS_AWS_BENCHMARK_V1_2, CIS_CONTROLS_V7_1,
    CIS_CONTROLS_V8_0, CMMC_LEVEL_2, CRI_PROFILE_V2_2, FEDRAMP_R4, FEDRAMP_R5,
    ISO_IEC_27001_2013_ANNEX_A, ISO_IEC_27001_2022_ANNEX_A, NIST_CSF_V1_1, NIST_SP_800_53_R5,
    NIST_SP_800_171_R2, PCI_DSS_V3_2_1, PCI_DSS_V4_0, PCI_DSS_V4_0_1, SSAE_18_SOC_2_OCT_2023,
};

/// `ControlRelationType`, as the modeled enum spells its values
/// (`smithy_query(query="shape", shape="ControlRelationType",
/// model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`):
/// ALTERNATIVE where either control satisfies what the pair is published against, and
/// COMPLEMENTARY where each reinforces the other.
const ALTERNATIVE: &str = "ALTERNATIVE";
const COMPLEMENTARY: &str = "COMPLEMENTARY";

/// How a published mapping names a control — the control a set belongs to, or the control a
/// RELATED_CONTROL row points at.
///
/// Both forms name the SAME thing, the control the catalog publishes under one ARN; they
/// differ only in how far this crate's own tables reach. The identifier is published
/// content either way: it is read from the control's published record where this crate holds
/// one, and otherwise recorded here exactly as the catalog publishes it. Neither form is
/// derived from a slug by [`super::catalog_id`], which is what keeps a mapping from naming
/// an ARN the catalog never assigned.
#[derive(Debug)]
pub(super) enum PublishedControlRef {
    /// A control whose published record this crate holds, by the `slug` of its row in
    /// [`super::published_controls`].
    Slug(&'static str),
    /// A control whose published record this crate does not hold, by the opaque identifier
    /// the catalog publishes its ARN under.
    Identifier(&'static str),
}

/// How a published mapping names a common control — the entry a COMMON_CONTROL row maps
/// the control to.
///
/// Both forms name the SAME thing, the common control the catalog publishes under one ARN,
/// exactly as [`PublishedControlRef`]'s two forms do for a control; they differ only in how
/// far this crate's own tables reach. The identifier is published content either way: it is
/// read from the published ontology where this crate holds that entry, and otherwise
/// recorded here exactly as the catalog publishes it. Neither form is derived from a slug by
/// [`super::catalog_id`], which is what keeps a mapping from naming an ARN the catalog never
/// assigned.
///
/// It is a type of its own rather than one shared with [`PublishedControlRef`] because a
/// slug resolves against a different table for each: a control slug in a COMMON_CONTROL row
/// would then compile and serve an ARN of the wrong kind.
#[derive(Debug)]
pub(super) enum PublishedCommonControlRef {
    /// A common control the published ontology names, by its slug in
    /// [`super::published_ontology`].
    Slug(&'static str),
    /// A common control the published ontology does not name, by the opaque identifier the
    /// catalog publishes its ARN under.
    Identifier(&'static str),
}

/// One row of a control's published mapping set.
///
/// The variant names the `Mapping` union member the row carries, which is also what names
/// its `MappingType` (see [`super::MappingDetails::mapping_type`]), so a recorded row
/// cannot be published under a type its details do not match.
#[derive(Debug)]
pub(super) enum PublishedMapping {
    /// A published compliance-framework requirement the control satisfies:
    /// `(the framework's designator, that framework's own identifier for it)`.
    Framework(FrameworkItem),
    /// A common control the control implements, named as the catalog publishes it.
    CommonControl(PublishedCommonControlRef),
    /// Another control the catalog publishes this control against, with the relation it
    /// publishes between the two.
    RelatedControl {
        control: PublishedControlRef,
        relation_type: &'static str,
    },
}

/// One control's published mapping set: the control it is published for, and its rows in
/// the order the catalog publishes them.
#[derive(Debug)]
pub(super) struct PublishedMappingSet {
    pub(super) control: PublishedControlRef,
    pub(super) mappings: &'static [PublishedMapping],
}

/// The published mapping set of every control this crate records one for.
///
/// A `[n]` in a row's comment is the place the publication gives that row in the
/// control's set; a row with no such mark is one of the set whose place this crate does
/// not hold, and it takes the first place the publication leaves free (see the module
/// header).
pub(super) const PUBLISHED_CONTROL_MAPPINGS: &[PublishedMappingSet] = &[
    // The control over advanced security on an Amazon Cognito user pool: the catalog
    // publishes it against the authentication-strength requirements of the frameworks it
    // cross-walks into, at each edition it publishes those frameworks at — the two
    // FedRAMP baselines, the three PCI DSS editions, the 2013 Annex A numbering of
    // ISO/IEC 27001 and the dated CCCS cloud-control profile.
    PublishedMappingSet {
        control: PublishedControlRef::Slug("cognito-user-pool-advanced-security-enabled"),
        mappings: &[
            // [0] "Access permissions and authorizations are managed".
            PublishedMapping::Framework((NIST_CSF_V1_1, "PR.AC-4")),
            // [1] "Strong authentication for users and administrators is established and
            // managed", as the 4.0.1 edition states it. The catalog cross-walks a control
            // into each EDITION of a framework it publishes the control at, so an edition
            // that restates a requirement carries its own row beside the edition before it.
            PublishedMapping::Framework((PCI_DSS_V4_0_1, "8.2.5")),
            // [2] "Require multi-factor authentication".
            PublishedMapping::Framework((CIS_CONTROLS_V7_1, "16.3")),
            // [3] "Strong authentication for users and administrators is established and
            // managed".
            PublishedMapping::Framework((PCI_DSS_V4_0, "8.2.1")),
            // [4] The same requirement at the edition before it, which numbered it 8.6.
            PublishedMapping::Framework((PCI_DSS_V3_2_1, "8.6")),
            // [5] "Session termination", in the revision-4 baseline.
            PublishedMapping::Framework((FEDRAMP_R4, "AC-12")),
            // [6] "Multi-factor authentication is implemented", as the 4.0.1 edition states
            // it.
            PublishedMapping::Framework((PCI_DSS_V4_0_1, "8.3.3")),
            // "Access enforcement", in the revision-4 baseline.
            PublishedMapping::Framework((FEDRAMP_R4, "AC-3")),
            // [8] "Information access restriction", in the 2013 Annex A numbering.
            PublishedMapping::Framework((ISO_IEC_27001_2013_ANNEX_A, "A.9.4.1")),
            // [9] "Limit system access to the types of transactions and functions
            // authorized users are permitted to execute".
            PublishedMapping::Framework((NIST_SP_800_171_R2, "3.1.2")),
            // [10] "Protect information through access control lists".
            PublishedMapping::Framework((CIS_CONTROLS_V7_1, "14.6")),
            // [11] "Access enforcement", in the dated CCCS profile.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "AC-3")),
            // [12] "Multi-factor authentication is implemented".
            PublishedMapping::Framework((PCI_DSS_V4_0, "8.3.3")),
            // [13] "Session termination", in the revision-5 baseline.
            PublishedMapping::Framework((FEDRAMP_R5, "AC-12")),
            // [14] The control the catalog publishes this one as an ALTERNATIVE to: the
            // same authentication-strength check published on another surface, named by
            // the identifier the catalog assigns that control.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("2gs4kuel872d33kk0902oapl7"),
                relation_type: ALTERNATIVE,
            },
            // [15] to [20]: the two identifiers the control catalogue the baselines above
            // are composed of gives the access-enforcement and session-termination
            // controls, the 2013 Annex A control over access provisioning, and the
            // identifier each of the two PCI DSS editions gives the authentication
            // requirement it states.
            PublishedMapping::Framework((NIST_SP_800_53_R5, "AC-3")),
            PublishedMapping::Framework((NIST_SP_800_53_R5, "AC-12")),
            PublishedMapping::Framework((ISO_IEC_27001_2013_ANNEX_A, "A.9.2.3")),
            PublishedMapping::Framework((PCI_DSS_V3_2_1, "8.2")),
            PublishedMapping::Framework((PCI_DSS_V4_0, "8.2.5")),
            // The common control this control is published against: advanced security on
            // a user pool IS the authentication-risk evaluation that common control
            // states, and the catalog serves it under the identifier it publishes for it.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(
                "risk-based-authentication",
            )),
            // [21] "Strong authentication for users and administrators is established and
            // managed" at the 4.0.1 edition — the third of the three requirements this
            // control satisfies at that edition.
            PublishedMapping::Framework((PCI_DSS_V4_0_1, "8.2.1")),
            // [22] "Rely on a centralized identity provider".
            PublishedMapping::Framework((AWS_WAF_V10, "SEC08-BP04")),
            // [23] "Session termination", in the dated CCCS profile — the publication the
            // revision-4 baseline at [5] is composed of the same control catalogue as,
            // each naming the control by its own identifier for it.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "AC-12")),
            // [24] "Limit system access to authorized users, processes and devices".
            PublishedMapping::Framework((CMMC_LEVEL_2, "AC.L2-3.1.2")),
            // The rows below are further rows of the publication whose place this crate
            // does not hold: the authentication requirement of the edition that numbers it
            // 6.5.10, the CRI Profile's statement on authentication, and the common
            // criterion over logical access in the dated edition of SOC 2.
            PublishedMapping::Framework((PCI_DSS_V3_2_1, "6.5.10")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.AA-03.01")),
            PublishedMapping::Framework((SSAE_18_SOC_2_OCT_2023, "CC6.1")),
            // [28] to [32]: the last five rows of the publication — "access enforcement"
            // in the revision-5 baseline, which publishes the control catalogue's
            // access-enforcement control at [15] under its own identifier for it; the
            // best practice over strong sign-in mechanisms; the CRI Profile's statement on
            // identity and credential management; and the requirement over the users a
            // system admits in the controlled-unclassified-information publication, which
            // the Level 2 practice beside it states under its own designation.
            PublishedMapping::Framework((FEDRAMP_R5, "AC-3")),
            PublishedMapping::Framework((AWS_WAF_V10, "SEC02-BP01")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.AA-01.01")),
            PublishedMapping::Framework((NIST_SP_800_171_R2, "3.1.1")),
            PublishedMapping::Framework((CMMC_LEVEL_2, "AC.L2-3.1.1")),
        ],
    },
    // The Security Hub-implemented control over public access to a Redshift Serverless
    // workgroup: the catalog publishes it against the network-boundary and data-protection
    // requirements, and against the common control over network segmentation it implements,
    // which it names by the identifier it publishes that common control under.
    PublishedMappingSet {
        control: PublishedControlRef::Slug("securityhub-redshift-serverless-3"),
        mappings: &[
            // [0] "Network segmentation is implemented".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.IR-01.03")),
            // [1] "Access to assets is authorized".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.AA-03.02")),
            // [2] "Security of network services".
            PublishedMapping::Framework((ISO_IEC_27001_2022_ANNEX_A, "8.22")),
            // [3] "Boundary protection".
            PublishedMapping::Framework((NIST_SP_800_53_R5, "SC-7")),
            // "Configure data access control lists".
            PublishedMapping::Framework((CIS_CONTROLS_V8_0, "3.3")),
            // [5] The common control the control implements, named by the identifier the
            // catalog publishes it under: this crate holds no entry of the published
            // ontology for it, which is no part of what the mapping row carries.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Identifier(
                "1d01qjgc798y7qvapb22amb3a",
            )),
            // [6] "Inbound traffic to the trusted network is restricted", as the 4.0.1
            // edition states it.
            PublishedMapping::Framework((PCI_DSS_V4_0_1, "1.3.1")),
            // [7] "Boundary protection | access points", a control enhancement of the
            // boundary-protection control, numbered as the publication numbers its
            // enhancements.
            PublishedMapping::Framework((NIST_SP_800_53_R5, "SC-7(3)")),
            // [8] "Control traffic at all network layers".
            PublishedMapping::Framework((AWS_WAF_V10, "SEC05-BP02")),
            // [9] "Control the flow of CUI in accordance with approved authorizations".
            PublishedMapping::Framework((CMMC_LEVEL_2, "AC.L2-3.1.3")),
            // [10] "Network segmentation", in the dated ISM profile.
            PublishedMapping::Framework((ACSC_ISM_02_MAR_2023, "ISM-1182")),
            // [11] The control the catalog publishes this one as an ALTERNATIVE to.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("6a9yf7cegptk35qdpp1a67h8y"),
                relation_type: ALTERNATIVE,
            },
            // [12] to [16]: the boundary-protection enhancement in the dated CCCS profile
            // and in the revision-5 baseline — each publication writes an enhancement
            // number the way it writes its own, so the item is that publication's spelling
            // of it — the ISM control over network access, the CRI Profile's statement on
            // authorized access, and the Essential Eight requirement at the maturity level
            // that model states it at.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "SC-7(3)")),
            PublishedMapping::Framework((ACSC_ISM_02_MAR_2023, "ISM-1181")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.AA-01.02")),
            PublishedMapping::Framework((FEDRAMP_R5, "SC-7 (3)")),
            PublishedMapping::Framework((ACSC_ESSENTIAL_EIGHT_NOV_2022, "ACSC-EE-ML3-5.4")),
            // [17], [18] "Data at rest is protected" and "Data is protected in transit".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.DS-01.02")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.DS-01.01")),
            // Further rows of the publication whose place this crate does not hold: the two
            // controlled-unclassified-information requirements over the flow of CUI and the
            // monitoring of communications, the boundary-protection control and its
            // remote-device enhancement in the revision-4 baseline, and the
            // access-points enhancement in the dated CCCS profile.
            PublishedMapping::Framework((NIST_SP_800_171_R2, "3.1.3")),
            PublishedMapping::Framework((NIST_SP_800_171_R2, "3.13.1")),
            PublishedMapping::Framework((FEDRAMP_R4, "SC-7 (5)")),
            PublishedMapping::Framework((FEDRAMP_R4, "SC-7 (3)")),
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "SC-7(5)")),
            // Further rows of the publication this crate now holds: the CRI Profile's
            // statement on access permissions, the requirement over inbound traffic from
            // untrusted networks as the 4.0.1 edition numbers it, and the common control
            // over data access the catalog publishes the control against.
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.AA-05.01")),
            PublishedMapping::Framework((PCI_DSS_V4_0_1, "1.4.2")),
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug("data-access-control")),
        ],
    },
    // The control over detailed monitoring of an EC2 instance: the catalog publishes it
    // against the monitoring and event-detection requirements, and against the common
    // control its publication names it implements, which it names by the identifier it
    // publishes that common control under.
    PublishedMappingSet {
        control: PublishedControlRef::Slug("ec2-instance-detailed-monitoring-enabled"),
        mappings: &[
            // [0] "Audit logs are reviewed", as the 4.0.1 edition states it.
            PublishedMapping::Framework((PCI_DSS_V4_0_1, "10.4.2")),
            // [1] "Monitoring activities".
            PublishedMapping::Framework((ISO_IEC_27001_2022_ANNEX_A, "8.9")),
            // [2] The common control the control implements, named by the identifier the
            // catalog publishes it under.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Identifier(
                "be13otgkbmy60qc52qmdvq7ko",
            )),
            // [3] The control the catalog publishes this one as a COMPLEMENTARY to: a
            // control that reinforces instance monitoring rather than replacing it.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("ywt2dac1mdoeffk216hldg2q"),
                relation_type: COMPLEMENTARY,
            },
            // [4] "Computing resources are monitored".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.PS-04.02")),
            // [5] "Adverse events are analysed".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "DE.AE-03.01")),
            // [6] "Logging".
            PublishedMapping::Framework((ISO_IEC_27001_2022_ANNEX_A, "8.15")),
            // [7] "Monitoring activities", the clause after it.
            PublishedMapping::Framework((ISO_IEC_27001_2022_ANNEX_A, "8.16")),
            // The rows below are rows of the publication whose place this crate does not
            // hold: "Networks and network services are monitored", and the audit-log
            // requirement at the 4.0 edition the row at [0] restates.
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.IR-04.01")),
            PublishedMapping::Framework((PCI_DSS_V4_0, "10.4.2")),
        ],
    },
    // The control over the data-record retention an Amazon Kinesis data stream is
    // configured with: the catalog publishes it against the data-retention and
    // records-disposal requirements of the frameworks it cross-walks into, and against the
    // common control over data retention and records management that its row names.
    PublishedMappingSet {
        control: PublishedControlRef::Slug("kinesis-stream-backup-retention-check"),
        mappings: &[
            // [0] The first of the two requirements of the CRI Profile's records practice
            // the catalog cross-walks this control into.
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.PS-04.01")),
            // The second of them.
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.PS-04.03")),
            // "Data is destroyed according to policy".
            PublishedMapping::Framework((NIST_CSF_V1_1, "PR.IP-6")),
            // "Enforce data retention".
            PublishedMapping::Framework((CIS_CONTROLS_V8_0, "3.4")),
            // "Information handling and retention", in the dated CCCS profile.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "SI-12")),
            // The confidentiality criterion over the information an entity identifies as
            // confidential and retains, in the dated edition of SOC 2.
            PublishedMapping::Framework((SSAE_18_SOC_2_OCT_2023, "C1.1")),
            // "Keep cardholder data storage to a minimum by implementing data retention
            // and disposal policies", as the 4.0.1 edition numbers it.
            PublishedMapping::Framework((PCI_DSS_V4_0_1, "3.2.1")),
            // The common control the control implements.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(
                "data-retention-and-records-management-policies",
            )),
            // [8] The control the catalog publishes this one as an ALTERNATIVE to.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("bmnq0zblbrnn2ee921xh24pn2"),
                relation_type: ALTERNATIVE,
            },
            // [9] onwards: "Information handling and retention" at the three publications
            // composed of one control catalogue that state it — the catalogue itself and
            // the two baselines read from it — and the retention requirement of the 4.0
            // edition of PCI DSS.
            PublishedMapping::Framework((FEDRAMP_R4, "SI-12")),
            PublishedMapping::Framework((NIST_SP_800_53_R5, "SI-12")),
            PublishedMapping::Framework((FEDRAMP_R5, "SI-12")),
            PublishedMapping::Framework((PCI_DSS_V4_0, "3.2.1")),
            // A row of the publication whose place this crate does not hold: the same
            // retention requirement as the edition that numbers it 3.1 states it.
            PublishedMapping::Framework((PCI_DSS_V3_2_1, "3.1")),
        ],
    },
    // The proactive control over a security-group rule that opens a remote administration
    // port to the internet: the catalog publishes it against the boundary-protection,
    // flow-enforcement and network-architecture requirements, at both FedRAMP baselines
    // and at the edition of the CIS Amazon Web Services benchmark it cross-walks the
    // control at, against the two controls it publishes the control against, and against
    // the common control it implements.
    PublishedMappingSet {
        control: PublishedControlRef::Slug("require-ec2-security-group-no-public-admin-ingress"),
        mappings: &[
            // [0] The boundary-protection enhancement over the remote devices a network
            // boundary admits, in the revision-5 baseline, which writes an enhancement
            // number with a space before the parenthesis.
            PublishedMapping::Framework((FEDRAMP_R5, "SC-7 (5)")),
            // [1] "Network integrity is protected".
            PublishedMapping::Framework((NIST_CSF_V1_1, "PR.AC-5")),
            // [2] The benchmark recommendation over a security group admitting remote
            // administration traffic from anywhere, numbered as the 1.2 edition numbers
            // its recommendations.
            PublishedMapping::Framework((CIS_AWS_BENCHMARK_V1_2, "4.2")),
            // [3] "Boundary protection", in the revision-5 baseline.
            PublishedMapping::Framework((FEDRAMP_R5, "SC-7")),
            // [4] The enhancement at [0], in the revision-4 baseline.
            PublishedMapping::Framework((FEDRAMP_R4, "SC-7 (5)")),
            // [5] "Inbound traffic to the trusted network is restricted".
            PublishedMapping::Framework((PCI_DSS_V4_0, "1.3.1")),
            // [6] "Outbound traffic from the trusted network is restricted", as the 4.0.1
            // edition states it.
            PublishedMapping::Framework((PCI_DSS_V4_0_1, "1.3.2")),
            // [7] "Information flow enforcement", in the revision-5 baseline.
            PublishedMapping::Framework((FEDRAMP_R5, "AC-4")),
            // [8] The sub-control over communication on unauthorized ports, numbered as
            // the 7.1 edition numbered it.
            PublishedMapping::Framework((CIS_CONTROLS_V7_1, "12.4")),
            // [9] A control the catalog publishes this one as a COMPLEMENTARY to.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("df2ta5ytg2zatj1q7y5e09u32"),
                relation_type: COMPLEMENTARY,
            },
            // [10] "Establish and maintain a secure network architecture".
            PublishedMapping::Framework((CIS_CONTROLS_V8_0, "12.2")),
            // [11] The control the catalog publishes this one as a COMPLEMENTARY to: the
            // detective control that reports the ingress rule this proactive control
            // rejects at deployment.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("5z82gribzptw1rdfcau8z9z7w"),
                relation_type: COMPLEMENTARY,
            },
            // Further rows of the publication whose place this crate does not hold:
            // "boundary protection" in the revision-4 baseline and in the control catalogue
            // the baselines are composed of, the benchmark safeguard over network traffic
            // filtering between network segments, and the common control the control
            // implements, named by the identifier the catalog publishes it under.
            PublishedMapping::Framework((FEDRAMP_R4, "SC-7")),
            PublishedMapping::Framework((CIS_CONTROLS_V8_0, "4.4")),
            PublishedMapping::Framework((NIST_SP_800_53_R5, "SC-7")),
            PublishedMapping::CommonControl(PublishedCommonControlRef::Identifier(
                "9vdb29o7zzu3aiwpqh5m35gvq",
            )),
            // Further rows of the publication this crate now holds: a further ISM control
            // of the dated profile, the benchmark recommendation the 1.2 edition numbers
            // 4.1 — the recommendation before the one at [2] — and a second common control
            // the catalog publishes the control against, named by the identifier the
            // catalog publishes that common control under.
            PublishedMapping::Framework((ACSC_ISM_02_MAR_2023, "ISM-1627")),
            PublishedMapping::Framework((CIS_AWS_BENCHMARK_V1_2, "4.1")),
            PublishedMapping::CommonControl(PublishedCommonControlRef::Identifier(
                "9b2ix5ogwa1b85c81k028juod",
            )),
        ],
    },
    // ---------------------------------------------------------------------
    // The published mapping sets of controls whose own published record this crate does
    // not hold, each named by the identifier the catalog publishes its ARN under (see the
    // module header). Every row below is one the catalog's own answer for that ARN carries;
    // the rows of those answers this crate does not hold stay absent rather than minted, so
    // a set here is no longer than the published one.
    // ---------------------------------------------------------------------
    //
    // The control the catalog publishes against the availability of a service's
    // supporting infrastructure: the two CRI Profile requirements over infrastructure
    // resilience, the ISM control over availability planning, the 2013 Annex A control over
    // capacity management, the control it is published as an ALTERNATIVE to, and the common
    // control over fault tolerance and redundancy it implements.
    PublishedMappingSet {
        control: PublishedControlRef::Identifier("55i15zi1ernedla1x1ymgz3gb"),
        mappings: &[
            // [0], [1] The two requirements of the CRI Profile's infrastructure-resilience
            // practice the catalog cross-walks this control into.
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.IR-03.01")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.IR-04.02")),
            // [2] The ISM control the dated profile states on availability.
            PublishedMapping::Framework((ACSC_ISM_02_MAR_2023, "ISM-1579")),
            // [3] "Capacity management", in the 2013 Annex A numbering.
            PublishedMapping::Framework((ISO_IEC_27001_2013_ANNEX_A, "A.12.1.3")),
            // [4] The control either of which satisfies what the pair is published
            // against.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("keijcuz1a7n70grfn62tb2jj"),
                relation_type: ALTERNATIVE,
            },
            // [5] The common control the control implements.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(
                "fault-tolerance-and-redundancy",
            )),
        ],
    },
    // The control the catalog publishes against configuration-setting enforcement: the
    // configuration-settings requirement of each framework edition that states it, the
    // control it is published against, and the two common controls it implements — the one
    // over asset performance its own entry of the published ontology names, and the one the
    // catalog names by the identifier it publishes that common control under.
    PublishedMappingSet {
        control: PublishedControlRef::Identifier("5w9ie29h0nydz0kiqjaw8f5wg"),
        mappings: &[
            // [0] A common control the control implements, named by the identifier the
            // catalog publishes it under.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Identifier(
                "30mf4xxk2johagsi97ynxz8ae",
            )),
            // [1] The availability criterion over the capacity an entity maintains, in the
            // dated edition of SOC 2.
            PublishedMapping::Framework((SSAE_18_SOC_2_OCT_2023, "A1.1")),
            // [2] The change-control requirement in the
            // controlled-unclassified-information publication.
            PublishedMapping::Framework((NIST_SP_800_171_R2, "3.4.2")),
            // [3], [5] "Configuration settings", in the dated CCCS profile and in the
            // revision-5 baseline — two publications composed of one control catalogue.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "CM-6")),
            // [4] "Configuration change control processes are in place".
            PublishedMapping::Framework((NIST_CSF_V1_1, "PR.IP-3")),
            PublishedMapping::Framework((FEDRAMP_R5, "CM-6")),
            // [6] The common control over asset performance the control implements.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(
                "asset-performance-management",
            )),
            // [7] "Track, review, approve or disapprove, and log changes to organizational
            // systems".
            PublishedMapping::Framework((CMMC_LEVEL_2, "CM.L2-3.4.2")),
            // Further rows of the publication whose place this crate does not hold:
            // "configuration settings" in the control catalogue the baselines above are
            // composed of and in the revision-4 baseline, the CRI Profile's statements on
            // adverse events and on network monitoring, the 2013 Annex A control over
            // redundancy, and the control that reinforces this one.
            PublishedMapping::Framework((NIST_SP_800_53_R5, "CM-6")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "DE.AE-03.01")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.IR-04.01")),
            PublishedMapping::Framework((ISO_IEC_27001_2013_ANNEX_A, "A.17.2.1")),
            PublishedMapping::Framework((FEDRAMP_R4, "CM-6")),
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("d5banuw10hyj2nkvb7o95l1br"),
                relation_type: COMPLEMENTARY,
            },
            // [14], [15] The last two rows of the publication: a second control that
            // reinforces this one, and "adequate capacity to ensure availability is
            // maintained", the framework-core outcome the availability criterion at [1]
            // states as well.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("dw4ny8jtkvna1j52wkfahm0c5"),
                relation_type: COMPLEMENTARY,
            },
            PublishedMapping::Framework((NIST_CSF_V1_1, "PR.DS-4")),
        ],
    },
    // The control the catalog publishes against data backup: the backup requirements of the
    // frameworks it cross-walks into, the control it is published against, and the two
    // common controls over backup procedures and over backup and recovery testing it
    // implements.
    PublishedMappingSet {
        control: PublishedControlRef::Identifier("6m6ffltyr8ddio6ocdabw8xak"),
        mappings: &[
            // "Identify and back up all data that needs to be backed up".
            PublishedMapping::Framework((AWS_WAF_V10, "REL09-BP01")),
            // "System recovery and reconstitution | transaction recovery" and "system
            // backup", in the control catalogue the baselines below are composed of.
            PublishedMapping::Framework((NIST_SP_800_53_R5, "CP-10(2)")),
            PublishedMapping::Framework((NIST_SP_800_53_R5, "CP-9")),
            // The same backup control in the two baselines read from that catalogue.
            PublishedMapping::Framework((FEDRAMP_R5, "CP-9")),
            PublishedMapping::Framework((FEDRAMP_R4, "CP-9")),
            // "Recovery plans are executed".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "RC.RP-01.01")),
            // The two common controls the control implements.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(
                "backup-and-recovery-procedures-and-testing",
            )),
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(
                "data-backup-procedures",
            )),
            // [8] onwards: the system-recovery enhancement in the two baselines read from
            // the catalogue above, the 2013 Annex A control over backup, the CRI Profile's
            // statement on backup protection, "system backup" in the dated CCCS profile,
            // the ISM control over backup, the reliability best practice over recovery
            // testing, and the control either of which satisfies what the pair is published
            // against.
            PublishedMapping::Framework((FEDRAMP_R4, "CP-10 (2)")),
            PublishedMapping::Framework((FEDRAMP_R5, "CP-10 (2)")),
            PublishedMapping::Framework((ISO_IEC_27001_2013_ANNEX_A, "A.12.3.1")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.DS-11.01")),
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "CP-9")),
            PublishedMapping::Framework((ACSC_ISM_02_MAR_2023, "ISM-1511")),
            PublishedMapping::Framework((AWS_WAF_V10, "REL09-BP03")),
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("kzgddlkjzudxwosju830z1r3"),
                relation_type: ALTERNATIVE,
            },
            // [16], [17] The last two rows of the publication: the CRI Profile's statement
            // on infrastructure resilience, and the system-recovery enhancement at [1] as
            // the dated CCCS profile writes an enhancement number, without a space before
            // the parenthesis.
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.IR-03.01")),
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "CP-10(2)")),
        ],
    },
    // The control the catalog publishes against failover capability: the CRI Profile's
    // infrastructure-resilience and network-segmentation requirements, the ISM control over
    // availability, the failover enhancement of the predictable-failure-prevention control,
    // the reliability and performance best practices over failover, the two controls it is
    // published against, and the common controls over fault tolerance and over
    // high-availability architecture it implements.
    PublishedMappingSet {
        control: PublishedControlRef::Identifier("7e2vbhsghm8rh3nveq0kft19u"),
        mappings: &[
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.IR-04.02")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.IR-03.01")),
            // The ISM control the dated profile states after the one the control above
            // carries.
            PublishedMapping::Framework((ACSC_ISM_02_MAR_2023, "ISM-1580")),
            // "Predictable failure prevention | failover capability", numbered as the
            // catalogue numbers its enhancements.
            PublishedMapping::Framework((NIST_SP_800_53_R5, "SI-13(5)")),
            // "Automate recovery".
            PublishedMapping::Framework((AWS_WAF_V10, "REL13-BP05")),
            // The control either of which satisfies what the pair is published against, and
            // the control that reinforces it.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("dluqcbql2n5lgummqhdfjdntg"),
                relation_type: ALTERNATIVE,
            },
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("22yu4cabtvco34emorco1lgiu"),
                relation_type: COMPLEMENTARY,
            },
            // [7] The common control over fault tolerance the control implements.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(
                "fault-tolerance-and-redundancy",
            )),
            // [8] to [10]: the common control over high-availability architecture the
            // control also implements, the performance best practice over failover
            // testing, and the CRI Profile's statement on network segmentation.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(
                "high-availability-architecture",
            )),
            PublishedMapping::Framework((AWS_WAF_V10, "PERF05-BP04")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.IR-01.03")),
        ],
    },
    // The control the catalog publishes against the inventory an organization keeps of its
    // system components: the asset-inventory requirement of each framework edition that
    // states it, the control it is published against, and the common control over asset
    // labeling it implements.
    PublishedMappingSet {
        control: PublishedControlRef::Identifier("8s5b7drmv03d0viy7kzxzzy0y"),
        mappings: &[
            // "System component inventory", in the revision-5 baseline.
            PublishedMapping::Framework((FEDRAMP_R5, "CM-8")),
            // "Establish and maintain detailed enterprise asset inventory", and the
            // sub-control the 7.1 edition numbered it.
            PublishedMapping::Framework((CIS_CONTROLS_V8_0, "1.1")),
            PublishedMapping::Framework((CIS_CONTROLS_V7_1, "1.5")),
            // "Establish and maintain baseline configurations and inventories of
            // organizational systems".
            PublishedMapping::Framework((NIST_SP_800_171_R2, "3.4.1")),
            // "An inventory of system components is maintained", at both PCI DSS editions
            // that number it 12.5.1.
            PublishedMapping::Framework((PCI_DSS_V4_0, "12.5.1")),
            PublishedMapping::Framework((PCI_DSS_V3_2_1, "12.5.1")),
            // The ISM control over an asset register, in the dated profile.
            PublishedMapping::Framework((ACSC_ISM_02_MAR_2023, "ISM-0336")),
            // The common control the control implements.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug("asset-labeling")),
            // [8] onwards: "system component inventory" in the revision-4 baseline, the
            // common criterion over logical access in the dated edition of SOC 2, the two
            // inventory outcomes of the framework core, the CRI Profile's statement on
            // asset inventories, the cost best practice over resource inventory, the
            // benchmark safeguard over an inventory of authorized software, and the control
            // either of which satisfies what the pair is published against.
            PublishedMapping::Framework((FEDRAMP_R4, "CM-8")),
            PublishedMapping::Framework((SSAE_18_SOC_2_OCT_2023, "CC6.1")),
            PublishedMapping::Framework((NIST_CSF_V1_1, "ID.AM-2")),
            PublishedMapping::Framework((NIST_CSF_V1_1, "ID.AM-1")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "ID.AM-02.01")),
            PublishedMapping::Framework((AWS_WAF_V10, "COST03-BP02")),
            PublishedMapping::Framework((CIS_CONTROLS_V8_0, "2.1")),
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("c8bwwjy1hoaj184ewfs89142i"),
                relation_type: ALTERNATIVE,
            },
            // Further rows of the publication this crate now holds: the cost best practice
            // over decommissioning resources, "system component inventory" in the control
            // catalogue the two baselines above are composed of, and the 2013 Annex A
            // control over an inventory of assets.
            PublishedMapping::Framework((AWS_WAF_V10, "COST04-BP01")),
            PublishedMapping::Framework((NIST_SP_800_53_R5, "CM-8")),
            PublishedMapping::Framework((ISO_IEC_27001_2013_ANNEX_A, "A.8.1.1")),
        ],
    },
    // The control the catalog publishes against the recovery of a system from its backups:
    // the system-recovery enhancement at the publications that state it, the backup
    // requirements of the frameworks it cross-walks into, the control that reinforces it,
    // and the common control over backup procedures it implements.
    PublishedMappingSet {
        control: PublishedControlRef::Identifier("84nv76hw5unav96w8dhvnx5pw"),
        mappings: &[
            // [0] "System recovery and reconstitution | transaction recovery", in the dated
            // CCCS profile, which writes an enhancement number without a space before the
            // parenthesis.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "CP-10(2)")),
            // [1] The common control over backup procedures the control implements.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(
                "data-backup-procedures",
            )),
            // [2] The control that reinforces this one rather than replacing it.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("4docid6lj7n5tstdmm7btegt1"),
                relation_type: COMPLEMENTARY,
            },
            // [3] The ISM control the dated profile states on backup restoration.
            PublishedMapping::Framework((ACSC_ISM_02_MAR_2023, "ISM-1515")),
            // [4] "Identify and back up all data that needs to be backed up".
            PublishedMapping::Framework((AWS_WAF_V10, "REL09-BP01")),
            // [5] The same system-recovery enhancement as [0], in the revision-4 baseline,
            // which writes an enhancement number with a space before the parenthesis.
            PublishedMapping::Framework((FEDRAMP_R4, "CP-10 (2)")),
            // [6] "System backup", in the revision-5 baseline.
            PublishedMapping::Framework((FEDRAMP_R5, "CP-9")),
            // [7] "Backups of data are created, protected, maintained and tested".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.DS-11.01")),
            // A further row of the publication this crate now holds: the same
            // system-recovery enhancement as [0] and [5], in the control catalogue those
            // two publications are composed of, which writes an enhancement number without
            // a space before the parenthesis.
            PublishedMapping::Framework((NIST_SP_800_53_R5, "CP-10(2)")),
        ],
    },
    // The control the catalog publishes against cryptographic key establishment and
    // management: the key-management and certificate requirements of the frameworks it
    // cross-walks into. It is the largest set this fixture reads, and the rows below are
    // those this crate holds of it.
    PublishedMappingSet {
        control: PublishedControlRef::Identifier("9ie52b5sd3nrjl5lu7j0bxrwm"),
        mappings: &[
            // The common criterion over logical access, in the dated edition of SOC 2.
            PublishedMapping::Framework((SSAE_18_SOC_2_OCT_2023, "CC6.1")),
            // "Establish and maintain a secure configuration process".
            PublishedMapping::Framework((CIS_CONTROLS_V8_0, "4.1")),
            // "Data-at-rest is protected".
            PublishedMapping::Framework((NIST_CSF_V1_1, "PR.DS-2")),
            // "Cryptographic key establishment and management", in the dated CCCS profile
            // and in the revision-5 baseline.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "SC-12")),
            // "Public key infrastructure certificates", in the control catalogue those
            // publications are composed of.
            PublishedMapping::Framework((NIST_SP_800_53_R5, "SC-17")),
            // "Establish and manage cryptographic keys for cryptography employed in
            // organizational systems".
            PublishedMapping::Framework((CMMC_LEVEL_2, "SC.L2-3.13.11")),
            // "Transmission confidentiality and integrity | cryptographic protection", as
            // the revision-4 baseline writes an enhancement number.
            PublishedMapping::Framework((FEDRAMP_R4, "SC-8 (1)")),
            PublishedMapping::Framework((FEDRAMP_R5, "SC-12")),
            // Further rows of the publication this crate now holds: "transmission
            // confidentiality and integrity", the control the enhancement at [6] belongs
            // to, in the revision-4 baseline; and the requirement over the authenticity of
            // communications sessions in the controlled-unclassified-information
            // publication.
            PublishedMapping::Framework((FEDRAMP_R4, "SC-8")),
            PublishedMapping::Framework((NIST_SP_800_171_R2, "3.13.15")),
        ],
    },
    // The control the catalog publishes against the backups an organization takes and
    // retains: the backup requirements of the frameworks it cross-walks into, including the
    // Essential Eight requirement at each maturity level that model states it at, the
    // control that reinforces it, and the common control over backup and recovery
    // procedures and testing it implements.
    PublishedMappingSet {
        control: PublishedControlRef::Identifier("a9mpmzqyklwdbinywnq7eyq7j"),
        mappings: &[
            // The Essential Eight requirement over regular backups, at the three maturity
            // levels that model states it at — an item names the level and the requirement
            // within it.
            PublishedMapping::Framework((ACSC_ESSENTIAL_EIGHT_NOV_2022, "ACSC-EE-ML1-8.1")),
            PublishedMapping::Framework((ACSC_ESSENTIAL_EIGHT_NOV_2022, "ACSC-EE-ML2-8.3")),
            PublishedMapping::Framework((ACSC_ESSENTIAL_EIGHT_NOV_2022, "ACSC-EE-ML3-8.1")),
            // "Store media backups in a secure location", as the edition that numbers it
            // 9.5.1 states it.
            PublishedMapping::Framework((PCI_DSS_V3_2_1, "9.5.1")),
            // "System backup | transfer to alternate storage site", as the revision-4
            // baseline writes an enhancement number.
            PublishedMapping::Framework((FEDRAMP_R4, "CP-9 (5)")),
            // "Information handling and retention", in the dated CCCS profile.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "SI-12")),
            // The control that reinforces this one rather than replacing it.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("aoi5jz1831bcn8vt9kt40x2fi"),
                relation_type: COMPLEMENTARY,
            },
            // The common control the control implements.
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(
                "backup-and-recovery-procedures-and-testing",
            )),
            // Further rows of the publication this crate now holds: the Essential Eight
            // requirement the maturity level at [2] also states at 8.3, the
            // transfer-to-alternate-storage enhancement in the control catalogue the
            // baseline at [4] is composed of, and the common control over data backup
            // procedures the control also implements.
            PublishedMapping::Framework((ACSC_ESSENTIAL_EIGHT_NOV_2022, "ACSC-EE-ML3-8.3")),
            PublishedMapping::Framework((NIST_SP_800_53_R5, "CP-9(5)")),
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(
                "data-backup-procedures",
            )),
        ],
    },
    // The control the catalog publishes against encryption of data at rest: the
    // protection-of-information-at-rest requirement of each framework edition that states
    // it, with each publication's own spelling of the cryptographic-protection enhancement.
    PublishedMappingSet {
        control: PublishedControlRef::Identifier("azjkoa34w6evavp2e88hk9tds"),
        mappings: &[
            // The ISM control over encryption of data at rest, in the dated profile.
            PublishedMapping::Framework((ACSC_ISM_02_MAR_2023, "ISM-0457")),
            // "Encrypt sensitive data at rest", and the sub-control the 7.1 edition
            // numbered it.
            PublishedMapping::Framework((CIS_CONTROLS_V7_1, "14.8")),
            PublishedMapping::Framework((CIS_CONTROLS_V8_0, "3.11")),
            // "Protection of information at rest | cryptographic protection" and
            // "cryptographic protection", in the dated CCCS profile, which writes an
            // enhancement number without a space before the parenthesis.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "SC-28(1)")),
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "SC-13")),
            // The common criteria over logical access and over the disposal of
            // confidential information, in the dated edition of SOC 2.
            PublishedMapping::Framework((SSAE_18_SOC_2_OCT_2023, "CC6.1")),
            PublishedMapping::Framework((SSAE_18_SOC_2_OCT_2023, "CC6.7")),
            // The same enhancement in the revision-5 baseline, which writes an enhancement
            // number with a space before the parenthesis.
            PublishedMapping::Framework((FEDRAMP_R5, "SC-28 (1)")),
            // Further rows of the publication this crate now holds: "protection of
            // information at rest", the control the two enhancements above belong to, in
            // the dated CCCS profile and in the revision-5 baseline.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "SC-28")),
            PublishedMapping::Framework((FEDRAMP_R5, "SC-28")),
        ],
    },
    // A second control the catalog publishes against encryption of data at rest, over
    // another surface: the same requirements at the editions it cross-walks them at, the
    // 2013 Annex A control over cryptographic regulation, the configuration requirement of
    // the two latest PCI DSS editions, and the control it is published as an ALTERNATIVE to.
    PublishedMappingSet {
        control: PublishedControlRef::Identifier("bkgka7c3b9hdcd9p20oz9r3gl"),
        mappings: &[
            PublishedMapping::Framework((CIS_CONTROLS_V8_0, "3.11")),
            PublishedMapping::Framework((CIS_CONTROLS_V7_1, "14.8")),
            // "Regulation of cryptographic controls", in the 2013 Annex A numbering.
            PublishedMapping::Framework((ISO_IEC_27001_2013_ANNEX_A, "A.18.1.3")),
            // The protection-of-information-at-rest enhancement in the two baselines, each
            // writing the enhancement number the way it writes its own.
            PublishedMapping::Framework((FEDRAMP_R5, "SC-28 (1)")),
            PublishedMapping::Framework((FEDRAMP_R4, "SC-28 (1)")),
            // "System components are configured and managed securely", as the 4.0.1
            // edition states it.
            PublishedMapping::Framework((PCI_DSS_V4_0_1, "2.2.1")),
            // The ISM control over the cryptographic protection of data at rest, in the
            // dated profile.
            PublishedMapping::Framework((ACSC_ISM_02_MAR_2023, "ISM-1059")),
            // "Data at rest is protected".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.DS-01.01")),
            // The control either of which satisfies what the pair is published against.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("do2podvuuqioqdro24fny7tbf"),
                relation_type: ALTERNATIVE,
            },
        ],
    },
    // The control the catalog publishes against secure configuration of a system
    // component: the configuration requirement of the two latest PCI DSS editions, the CRI
    // Profile's requirements over platform security, infrastructure protection and
    // configuration monitoring, and the control it is published as an ALTERNATIVE to. Its
    // published set also carries two COMMON_CONTROL rows naming common controls this catalog
    // publishes no identifier for, so neither is served.
    PublishedMappingSet {
        control: PublishedControlRef::Identifier("dr2xzx1mnwnsbf8cjujdjawzl"),
        mappings: &[
            // "System components are configured and managed securely", at the two editions
            // that number it 2.2.1.
            PublishedMapping::Framework((PCI_DSS_V4_0, "2.2.1")),
            PublishedMapping::Framework((PCI_DSS_V4_0_1, "2.2.1")),
            // "Configuration management practices are established", "Networks and
            // environments are protected" and "The computing environment is monitored".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.PS-01.01")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.IR-01.01")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "DE.CM-01.03")),
            // The control either of which satisfies what the pair is published against.
            PublishedMapping::RelatedControl {
                control: PublishedControlRef::Identifier("5fxf0o3gudiek51oibapykn0l"),
                relation_type: ALTERNATIVE,
            },
        ],
    },
];

/// The published mapping rows the catalog records for the control `slug` names, or `None`
/// when this crate records none for it — in which case the control reports the cross-walk
/// of the objective it implements.
pub(super) fn published_mappings(slug: &str) -> Option<&'static [PublishedMapping]> {
    PUBLISHED_CONTROL_MAPPINGS
        .iter()
        .find(|set| matches!(set.control, PublishedControlRef::Slug(recorded) if recorded == slug))
        .map(|set| set.mappings)
}

/// Every recorded mapping set of a control whose own published record this crate does NOT
/// hold: `(the identifier the catalog publishes that control's ARN under, its rows)`.
///
/// These are the sets the seed serves under the catalog's own identifier rather than under
/// a control row of [`super::published_controls`]; the rows are served exactly as the rows
/// of a set recorded by slug are (see the module header).
pub(super) fn mapping_only_sets() -> impl Iterator<Item = (&'static str, &'static [PublishedMapping])>
{
    PUBLISHED_CONTROL_MAPPINGS
        .iter()
        .filter_map(|set| match set.control {
            PublishedControlRef::Identifier(identifier) => Some((identifier, set.mappings)),
            PublishedControlRef::Slug(_) => None,
        })
}

/// Does every mapping set recorded by slug name a control the catalog publishes?
///
/// A renamed slug would otherwise leave its control served from the objective cross-walk
/// with no signal, which is the defect this table exists to close. A set recorded by
/// identifier names a control this crate holds no row for by construction, so there is no
/// slug to check.
pub(super) fn every_recorded_set_names_a_published_control() -> bool {
    PUBLISHED_CONTROL_MAPPINGS
        .iter()
        .all(|set| match set.control {
            PublishedControlRef::Slug(slug) => {
                super::published_controls::published_controls().any(|control| control.slug == slug)
            }
            PublishedControlRef::Identifier(_) => true,
        })
}

/// Does every recorded COMMON_CONTROL row name a common control by an identifier the
/// catalog publishes?
///
/// A mapping row names its target by the identifier the CATALOG assigns it, which is what a
/// client joins the row to the common-control taxonomy by. A row recorded by slug therefore
/// has to name an entry the published ontology holds the catalog's own identifier for: were
/// it served under one derived from its slug ([`super::catalog_id`]), it would name no entry
/// the catalog publishes at all. A row recorded by identifier carries that identifier
/// verbatim, so there is no slug to resolve.
pub(super) fn every_recorded_common_control_row_names_a_published_entry() -> bool {
    PUBLISHED_CONTROL_MAPPINGS.iter().all(|set| {
        set.mappings.iter().all(|mapping| match mapping {
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(slug)) => {
                super::published_ontology::published_catalog_identifier(
                    super::published_ontology::COMMON_CONTROL,
                    slug,
                )
                .is_some()
            }
            PublishedMapping::CommonControl(PublishedCommonControlRef::Identifier(_))
            | PublishedMapping::Framework(_)
            | PublishedMapping::RelatedControl { .. } => true,
        })
    })
}

/// Every opaque common-control identifier this table records as published content: the
/// identifier each COMMON_CONTROL row recorded under one names its target by.
///
/// These are identifiers the CATALOG assigns, recorded verbatim for a common control whose
/// own published entry this crate does not hold. Reading them out is what lets the seed and
/// its tests tell such a published identifier from one derived from a slug.
pub(super) fn recorded_common_control_identifiers() -> impl Iterator<Item = &'static str> {
    PUBLISHED_CONTROL_MAPPINGS.iter().flat_map(|set| {
        set.mappings.iter().filter_map(|mapping| match mapping {
            PublishedMapping::CommonControl(PublishedCommonControlRef::Identifier(identifier)) => {
                Some(*identifier)
            }
            PublishedMapping::CommonControl(PublishedCommonControlRef::Slug(_))
            | PublishedMapping::Framework(_)
            | PublishedMapping::RelatedControl { .. } => None,
        })
    })
}

/// Every opaque control identifier this table records as published content: the identifier
/// of each set recorded under one, and the identifier each RELATED_CONTROL row names its
/// target by.
///
/// These are identifiers the CATALOG assigns, recorded verbatim; the seed names a control in
/// a mapping through one of them or through the published record of a control row, and never
/// by deriving one ([`super::catalog_id`]). Reading them out is what lets the seed and its
/// tests tell a published identifier from a derived one.
pub(super) fn recorded_control_identifiers() -> impl Iterator<Item = &'static str> {
    PUBLISHED_CONTROL_MAPPINGS.iter().flat_map(|set| {
        let own = match set.control {
            PublishedControlRef::Identifier(identifier) => Some(identifier),
            PublishedControlRef::Slug(_) => None,
        };
        own.into_iter()
            .chain(set.mappings.iter().filter_map(|mapping| match mapping {
                PublishedMapping::RelatedControl {
                    control: PublishedControlRef::Identifier(identifier),
                    ..
                } => Some(*identifier),
                PublishedMapping::RelatedControl { .. }
                | PublishedMapping::Framework(_)
                | PublishedMapping::CommonControl(_) => None,
            }))
    })
}

/// Does every recorded RELATED_CONTROL row carry a relation the model declares?
///
/// `ControlRelationType` is a modeled enum, so a row recorded with any other word would
/// serialise a value no client can read.
pub(super) fn every_recorded_relation_is_modeled() -> bool {
    PUBLISHED_CONTROL_MAPPINGS.iter().all(|set| {
        set.mappings.iter().all(|mapping| match mapping {
            PublishedMapping::RelatedControl { relation_type, .. } => {
                [ALTERNATIVE, COMPLEMENTARY].contains(relation_type)
            }
            PublishedMapping::Framework(_) | PublishedMapping::CommonControl(_) => true,
        })
    })
}
