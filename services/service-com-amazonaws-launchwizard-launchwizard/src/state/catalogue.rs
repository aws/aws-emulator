// SPDX-License-Identifier: CC0-1.0

//! The reference catalogue this service answers its read-only catalogue operations from,
//! and the specification schemas its deployment patterns publish.
//!
//! Launch Wizard's catalogue is service-owned — no operation creates a workload, a
//! deployment pattern or a version of one — so the rows of [`CATALOGUE`] ARE what the
//! catalogue reads report: the entries the service publishes, the deployment patterns each
//! entry publishes, and the text and metadata published per row. Everything that decides a
//! published row lives here, beside the table that states it, so a row cannot be seeded in
//! one file and contradicted in another.

use super::*;

/// A specification field of the seeded schema: one that takes any `ValueString`, or
/// one of `allowed_values` when that list is not empty.
///
/// A field is built UNREQUIRED here. Whether a field has to be filled in is a property
/// of the deployment PATTERN publishing it, not of the field: one pattern can read a
/// setting another pattern of the same workload insists on. Each pattern therefore
/// states its own required set once ([`SAP_HANA_SINGLE_REQUIRED`] and its siblings),
/// applied over the
/// composed schema by [`mark_required`].
pub(super) fn spec_field(
    name: &str,
    description: &str,
    allowed_values: &[&str],
) -> SpecificationField {
    SpecificationField {
        name: name.to_string(),
        description: description.to_string(),
        allowed_values: allowed_values.iter().map(|v| (*v).to_string()).collect(),
        required: false,
        conditionals: Vec::new(),
    }
}

/// [`spec_field`] for a field that is read only when another field of the same schema
/// carries a particular value.
pub(super) fn conditional_field(
    name: &str,
    description: &str,
    allowed_values: &[&str],
    conditionals: Vec<SpecificationConditional>,
) -> SpecificationField {
    SpecificationField {
        conditionals,
        ..spec_field(name, description, allowed_values)
    }
}

/// One conditional: this field is read only when the field named `on` compares
/// `comparator` to `value`.
pub(super) fn conditional(on: &str, comparator: &str, value: &str) -> SpecificationConditional {
    SpecificationConditional {
        name: on.to_string(),
        value: value.to_string(),
        comparator: comparator.to_string(),
    }
}

/// Field names other fields' conditionals read, so a conditional cannot name a field
/// the schema does not publish.
pub(super) const FIELD_CREATE_SECURITY_GROUP: &str = "CreateSecurityGroup";
/// See [`FIELD_CREATE_SECURITY_GROUP`].
pub(super) const FIELD_ENABLE_EBS_VOLUME_ENCRYPTION: &str = "EnableEbsVolumeEncryption";
/// See [`FIELD_CREATE_SECURITY_GROUP`].
pub(super) const FIELD_CLUSTER_QUORUM_TYPE: &str = "ClusterQuorumType";

/// Field names a pattern's required set names, so a required name is the same string the
/// schema publishes it under.
pub(super) const FIELD_KEY_PAIR_NAME: &str = "KeyPairName";
/// See [`FIELD_KEY_PAIR_NAME`].
pub(super) const FIELD_VPC_ID: &str = "VpcId";
/// See [`FIELD_KEY_PAIR_NAME`]: the address range a deployment that CREATES its network
/// is sized with, which stands in for the id of a VPC the caller already has.
pub(super) const FIELD_VPC_CIDR: &str = "VpcCidr";

/// The field names the required set of every seeded pattern that launches EC2 instances
/// into a VPC THE CALLER ALREADY HAS holds: such a deployment launches its instances into
/// that VPC, and they are reached with a key pair. A pattern that launches no instances of
/// its own publishes neither field, so neither is in its required set, and one that
/// creates its own network requires [`NEW_NETWORK_REQUIRED_FIELDS`] instead — see
/// [`PatternNetwork`] and [`seeded_specification_fields`].
pub(super) const COMMON_REQUIRED_FIELDS: [&str; 2] = [FIELD_KEY_PAIR_NAME, FIELD_VPC_ID];

/// The field names the required set of every seeded pattern that launches EC2 instances
/// into a VPC THE DEPLOYMENT CREATES holds: there is no VPC to name, so what the caller
/// cannot be chosen for is the address range the new network is sized with. See
/// [`COMMON_REQUIRED_FIELDS`].
pub(super) const NEW_NETWORK_REQUIRED_FIELDS: [&str; 2] = [FIELD_KEY_PAIR_NAME, FIELD_VPC_CIDR];

/// The quorum mechanisms a clustered pattern offers, and the one that needs no witness
/// instance of its own. EMULATOR-owned vocabulary (see [`sap_hana_single_fields`]).
pub(super) const CLUSTER_QUORUM_TYPES: [&str; 2] = ["FileShareWitness", "CloudWitness"];
/// See [`CLUSTER_QUORUM_TYPES`].
pub(super) const CLUSTER_QUORUM_CLOUD_WITNESS: &str = "CloudWitness";

/// The Microsoft SQL Server versions and editions the seeded SQL Server patterns offer,
/// and the Microsoft Active Directory editions the AD patterns offer. EMULATOR-owned
/// vocabularies (see [`sap_hana_single_fields`]).
pub(super) const SQL_SERVER_VERSIONS: [&str; 3] = ["2017", "2019", "2022"];
/// See [`SQL_SERVER_VERSIONS`].
pub(super) const SQL_SERVER_EDITIONS: [&str; 2] = ["Standard", "Enterprise"];
/// See [`SQL_SERVER_VERSIONS`].
pub(super) const DIRECTORY_EDITIONS: [&str; 2] = ["Standard", "Enterprise"];
/// How many nodes a scale-out or multi-controller pattern may launch. EMULATOR-owned,
/// see [`sap_hana_single_fields`].
pub(super) const NODE_COUNTS: [&str; 3] = ["2", "3", "4"];

/// The retention periods the seeded solution workload offers for the logs its deployment
/// keeps, and the task sizes and function memory sizes its two architectures offer.
/// EMULATOR-owned vocabularies (see [`sap_hana_single_fields`]); each retention period is
/// one CloudWatch Logs accepts, and each task size one Amazon ECS accepts.
pub(super) const LOG_RETENTION_DAYS: [&str; 3] = ["7", "30", "90"];
/// See [`LOG_RETENTION_DAYS`].
pub(super) const TASK_CPU_UNITS: [&str; 3] = ["512", "1024", "2048"];
/// See [`LOG_RETENTION_DAYS`].
pub(super) const FUNCTION_MEMORY_SIZES: [&str; 3] = ["512", "1024", "2048"];

/// The infrastructure fields EVERY seeded deployment pattern reads.
///
/// The names are the infrastructure keys the model's own `CreateDeployment` example
/// submits (`DisableDeploymentRollback`, `SaveDeploymentArtifacts`, `KeyPairName`,
/// `VpcId`, `CreateSecurityGroup`, `SnsTopicArn`), and each one is a valid
/// `DeploymentSpecifications` key (len 3..256, `^[a-zA-Z0-9-:]+$`), so a caller can take
/// a reported name straight to `CreateDeployment`.
///
/// The ORDER is the order that example submits those keys in, because the order a
/// pattern publishes its fields in is the order the service states what a request still
/// has to supply (see [`published_schema_findings`]) — so the schema is listed the way
/// Launch Wizard lists it rather than in whatever order this layer happened to compose.
/// `SnsTopicArn` closes the layer: the example submits it after the per-workload keys,
/// which belong to the NEXT layer ([`workload_specification_fields`]), and no pattern
/// requires it, so its position raises no clause either way.
pub(super) fn common_specification_fields() -> Vec<SpecificationField> {
    let mut fields = deployment_level_fields();
    fields.extend(instance_specification_fields());
    fields.push(notification_field());
    fields
}

/// The common layer of a pattern that launches NO EC2 instances of its own (see
/// [`SeededPattern::launches_instances`]): the deployment-level settings and the
/// notification topic, without the key pair, VPC and security-group settings that only
/// mean something for a deployment that launches instances.
///
/// Published in the same order as [`common_specification_fields`], of which this is the
/// instance-free part, so the two layers state one order between them.
pub(super) fn serverless_common_fields() -> Vec<SpecificationField> {
    let mut fields = deployment_level_fields();
    fields.push(notification_field());
    fields
}

/// The settings that belong to the DEPLOYMENT rather than to what it launches, so every
/// seeded pattern reads them whatever it provisions. The first two keys of the model's
/// own `CreateDeployment` example, in the order it submits them (see
/// [`common_specification_fields`]).
pub(super) fn deployment_level_fields() -> Vec<SpecificationField> {
    vec![
        spec_field(
            "DisableDeploymentRollback",
            "Whether the deployment keeps the resources it created when a step fails.",
            &[REQUIRED_YES, REQUIRED_NO],
        ),
        spec_field(
            "SaveDeploymentArtifacts",
            "Whether the deployment keeps the artifacts it generated after it finishes.",
            &[REQUIRED_YES, REQUIRED_NO],
        ),
    ]
}

/// The settings a pattern that launches EC2 INSTANCES reads: the key pair they are
/// reached with, the VPC they are launched into and the security group they are placed
/// in. These are the instance-level keys of the model's own `CreateDeployment` example
/// ([`common_specification_fields`]), and the pair of them a deployment cannot be created
/// without is [`COMMON_REQUIRED_FIELDS`].
pub(super) fn instance_specification_fields() -> Vec<SpecificationField> {
    vec![
        spec_field(
            FIELD_KEY_PAIR_NAME,
            "The name of the EC2 key pair used to access the instances this deployment \
             launches.",
            &[],
        ),
        spec_field(
            FIELD_VPC_ID,
            "The id of the VPC the deployment launches its resources into.",
            &[],
        ),
        spec_field(
            FIELD_CREATE_SECURITY_GROUP,
            "Whether the deployment creates a security group for the instances it launches.",
            &[REQUIRED_YES, REQUIRED_NO],
        ),
        conditional_field(
            "SecurityGroupId",
            "The id of an existing security group to attach to the instances this \
             deployment launches.",
            &[],
            // Read only when the deployment is told NOT to create a security group,
            // which is what a conditional on another field expresses.
            vec![conditional(
                FIELD_CREATE_SECURITY_GROUP,
                COMPARATOR_EQUAL,
                REQUIRED_NO,
            )],
        ),
    ]
}

/// The common layer of a pattern that launches EC2 instances into a VPC THE DEPLOYMENT
/// CREATES (see [`PatternNetwork`]): the deployment-level settings, the key pair its
/// instances are reached with, the address range the new network is sized with — there is
/// no VPC id to name — and the notification topic.
///
/// A deployment that creates the network also creates the security group its instances sit
/// in, so neither the choice of creating one nor the id of an existing one is published:
/// there is no group in the new network to attach.
///
/// Published in the same order as [`common_specification_fields`], of which this is the
/// variant for a caller that has no network yet, so the layers state one order between
/// them.
pub(super) fn new_network_common_fields() -> Vec<SpecificationField> {
    let mut fields = deployment_level_fields();
    fields.extend([
        spec_field(
            FIELD_KEY_PAIR_NAME,
            "The name of the EC2 key pair used to access the instances this deployment \
             launches.",
            &[],
        ),
        spec_field(
            FIELD_VPC_CIDR,
            "The IPv4 address range, in CIDR notation, of the VPC the deployment creates.",
            &[],
        ),
    ]);
    fields.push(notification_field());
    fields
}

/// The topic a deployment publishes its notifications to: the last key of the model's
/// own `CreateDeployment` example, and the end of the common layer whatever the pattern
/// launches (see [`common_specification_fields`]).
pub(super) fn notification_field() -> SpecificationField {
    spec_field(
        "SnsTopicArn",
        "The ARN of the Amazon SNS topic the deployment publishes its notifications to.",
        &[],
    )
}

/// The fields every pattern of `workload` reads on top of
/// [`common_specification_fields`]: the settings that belong to the application being
/// deployed rather than to one way of deploying it.
///
/// SAP's names, and the order they are published in, are the SAP-specific keys the
/// model's own `CreateDeployment` example submits (`ProxyServerAddress`, `Timezone`,
/// `EnableEbsVolumeEncryption`, `SapSysGroupId`, `SapVirtualIPOptIn`); the rest are the
/// EMULATOR's own, for the reason [`sap_hana_single_fields`] gives.
pub(super) fn workload_specification_fields(workload: &str) -> Vec<SpecificationField> {
    match workload {
        "SAP" => vec![
            spec_field(
                "ProxyServerAddress",
                "The address of the proxy server the SAP instances reach the internet \
                 through.",
                &[],
            ),
            spec_field(
                "Timezone",
                "The time zone the SAP instances are configured with.",
                &[],
            ),
            spec_field(
                FIELD_ENABLE_EBS_VOLUME_ENCRYPTION,
                "Whether the EBS volumes of the SAP instances are encrypted.",
                &[REQUIRED_YES, REQUIRED_NO],
            ),
            conditional_field(
                "EbsEncryptionKeyArn",
                "The ARN of the KMS key the EBS volumes of the SAP instances are \
                 encrypted with.",
                &[],
                vec![conditional(
                    FIELD_ENABLE_EBS_VOLUME_ENCRYPTION,
                    COMPARATOR_EQUAL,
                    REQUIRED_YES,
                )],
            ),
            spec_field(
                "SapSysGroupId",
                "The group id of the SAP system's sapsys group.",
                &[],
            ),
            spec_field(
                "SapVirtualIPOptIn",
                "Whether the SAP instances are reached through a virtual IP address.",
                &[REQUIRED_YES, REQUIRED_NO],
            ),
        ],
        SQL_SERVER_WORKLOAD => vec![
            spec_field(
                "SqlServerVersion",
                "The version of Microsoft SQL Server the deployment installs.",
                &SQL_SERVER_VERSIONS,
            ),
            spec_field(
                "SqlServerEdition",
                "The edition of Microsoft SQL Server the deployment installs.",
                &SQL_SERVER_EDITIONS,
            ),
        ],
        "MicrosoftActiveDirectory" => vec![
            spec_field(
                "DomainDNSName",
                "The fully qualified name of the Active Directory domain.",
                &[],
            ),
            spec_field(
                "DomainNetBIOSName",
                "The NetBIOS name of the Active Directory domain.",
                &[],
            ),
            spec_field(
                "DomainAdminUser",
                "The name of the account the deployment administers the domain with.",
                &[],
            ),
        ],
        SOLUTION_WORKLOAD | LOAD_TESTING_WORKLOAD | DEEP_RACER_WORKLOAD => vec![
            spec_field(
                "SolutionVersion",
                "The version of the solution the deployment installs.",
                &[],
            ),
            spec_field(
                "LogRetentionInDays",
                "How long the deployment keeps the solution's CloudWatch Logs for.",
                &LOG_RETENTION_DAYS,
            ),
        ],
        RDGW_WORKLOAD => vec![
            spec_field(
                FIELD_RDGW_INSTANCE_TYPE,
                "The EC2 instance type of the Remote Desktop Gateway hosts the \
                 deployment launches.",
                &[],
            ),
            spec_field(
                FIELD_RDGW_HOST_COUNT,
                "How many Remote Desktop Gateway hosts the deployment launches.",
                &RDGW_HOST_COUNTS,
            ),
            spec_field(
                FIELD_RDGW_ADMIN_INGRESS_CIDR,
                "The IPv4 address range, in CIDR notation, the gateway hosts accept \
                 remote administration from.",
                &[],
            ),
        ],
        _ => Vec::new(),
    }
}

/// The fields a pattern that deploys into ONE Availability Zone reads.
pub(super) fn one_zone_fields() -> Vec<SpecificationField> {
    vec![
        spec_field(
            "AvailabilityZone1",
            "The Availability Zone the deployment launches its instances into.",
            &[],
        ),
        spec_field(
            "PrivateSubnet1Id",
            "The id of the private subnet, in the first Availability Zone, the \
             deployment launches its instances into.",
            &[],
        ),
    ]
}

/// The fields a pattern that spreads across TWO Availability Zones reads: the first
/// zone's, plus the second zone's — the settings a single-zone pattern has no use for.
pub(super) fn two_zone_fields() -> Vec<SpecificationField> {
    let mut fields = one_zone_fields();
    fields.extend([
        spec_field(
            "AvailabilityZone2",
            "The second Availability Zone the deployment spreads its instances across.",
            &[],
        ),
        spec_field(
            "PrivateSubnet2Id",
            "The id of the private subnet, in the second Availability Zone, the \
             deployment launches its instances into.",
            &[],
        ),
    ]);
    fields
}

/// The fields a pattern that spreads across TWO Availability Zones of a network THE
/// DEPLOYMENT CREATES reads (see [`PatternNetwork`]): which two zones, and the address
/// range of the private subnet the deployment creates in each — those subnets do not
/// exist yet, so there is no subnet id to name.
pub(super) fn two_zone_new_network_fields() -> Vec<SpecificationField> {
    vec![
        spec_field(
            "AvailabilityZone1",
            "The Availability Zone the deployment launches its instances into.",
            &[],
        ),
        spec_field(
            FIELD_PRIVATE_SUBNET_1_CIDR,
            "The IPv4 address range, in CIDR notation, of the private subnet the \
             deployment creates in the first Availability Zone.",
            &[],
        ),
        spec_field(
            "AvailabilityZone2",
            "The second Availability Zone the deployment spreads its instances across.",
            &[],
        ),
        spec_field(
            FIELD_PRIVATE_SUBNET_2_CIDR,
            "The IPv4 address range, in CIDR notation, of the private subnet the \
             deployment creates in the second Availability Zone.",
            &[],
        ),
    ]
}

/// The subnet-range names [`two_zone_new_network_fields`] publishes, so the required set
/// of a pattern that creates its network names the same strings its schema publishes.
pub(super) const FIELD_PRIVATE_SUBNET_1_CIDR: &str = "PrivateSubnet1Cidr";
/// See [`FIELD_PRIVATE_SUBNET_1_CIDR`].
pub(super) const FIELD_PRIVATE_SUBNET_2_CIDR: &str = "PrivateSubnet2Cidr";

/// The fields every seeded pattern that installs an SAP database reads: the database's
/// identifiers and whether the deployment installs its software, stated for the database
/// `engine` that pattern deploys.
///
/// The names are the SAP deployment specifications AWS documents for a Launch Wizard
/// SAP database (`DatabaseSystemId`, `DatabaseInstanceNumber`,
/// `InstallDatabaseSoftware`), which the model links from
/// `CreateDeployment$specifications` ("SAP deployment specifications"), so a name a
/// client discovers here is the name AWS reads it under. The engine is a parameter rather
/// than this layer written out twice, because it is the only thing that differs between
/// the patterns deploying one engine and those deploying another.
pub(super) fn database_fields(engine: &str) -> Vec<SpecificationField> {
    vec![
        spec_field(
            "DatabaseSystemId",
            &format!("The system id of the {engine} database the deployment installs."),
            &[],
        ),
        spec_field(
            "DatabaseInstanceNumber",
            &format!("The instance number of the {engine} database."),
            &[],
        ),
        spec_field(
            "InstallDatabaseSoftware",
            &format!("Whether the deployment installs the {engine} database software."),
            &[REQUIRED_YES, REQUIRED_NO],
        ),
    ]
}

/// The database engines the seeded SAP patterns deploy, as the published text names them.
/// EMULATOR-owned text, like every description beside a seeded name (see
/// [`sap_hana_single_fields`]).
pub(super) const ENGINE_HANA: &str = "SAP HANA";
/// See [`ENGINE_HANA`].
pub(super) const ENGINE_ASE: &str = "SAP ASE";

/// The database layer of every seeded pattern that installs an SAP HANA database — see
/// [`database_fields`].
pub(super) fn hana_database_fields() -> Vec<SpecificationField> {
    database_fields(ENGINE_HANA)
}

/// The database layer of every seeded pattern that installs an SAP ASE database — see
/// [`database_fields`].
pub(super) fn ase_database_fields() -> Vec<SpecificationField> {
    let mut fields = database_fields(ENGINE_ASE);
    // The version of the engine is a setting of THIS engine's patterns: an SAP ASE
    // deployment installs a version of SAP ASE the caller chooses, where a HANA one
    // installs the database shipped with the HANA release it deploys. It is what makes
    // the schema of an ASE pattern differ from that of the HANA pattern of the same
    // deployment model, beyond the text beside each shared name.
    fields.push(spec_field(
        "AseDatabaseVersion",
        "The version of SAP ASE the deployment installs.",
        &[],
    ));
    fields
}

/// The fields ONE seeded pattern reads of its OWN, on top of the common and per-workload
/// ones: the settings that belong to this way of deploying the application rather than to
/// the application. Each of these is named by its pattern's row in the catalogue table
/// ([`seeded_workloads`]), so what a pattern publishes lives beside its name instead of
/// in a second list keyed by it.
///
/// This is what makes two patterns of one workload publish different schemas — a pattern
/// that spreads across two Availability Zones reads the second zone's settings and the
/// cluster's, which a single-instance pattern of the same workload has no use for.
///
/// Launch Wizard's catalogue is service-owned (no API creates a workload, a pattern or a
/// specification), so these names and vocabularies are the EMULATOR's own for the
/// patterns it seeds — like the version lines of [`catalogue_pattern_versions`] — rather
/// than a claim about
/// which settings AWS publishes for them; the ones the model's own `CreateDeployment`
/// example submits are named where they are used. Every name is a valid
/// `DeploymentSpecifications` key, so a reported name can be taken straight to
/// `CreateDeployment`.
pub(super) fn sap_hana_single_fields() -> Vec<SpecificationField> {
    let mut fields = hana_database_fields();
    fields.extend(one_zone_fields());
    fields
}

/// The scale-out SAP HANA pattern's own fields: the single-instance pattern's, plus how
/// far the database is spread and what the nodes share. See [`sap_hana_single_fields`].
pub(super) fn sap_hana_multi_node_fields() -> Vec<SpecificationField> {
    let mut fields = sap_hana_single_fields();
    fields.extend(hana_scale_out_fields());
    fields
}

/// What a pattern that spreads an SAP HANA database OVER SEVERAL NODES reads beyond a
/// single-node one: how far the database is spread and what the nodes share. One layer
/// rather than a copy per scale-out pattern, so the database engine and the application in
/// front of it are what tell those patterns apart. See [`sap_hana_single_fields`].
pub(super) fn hana_scale_out_fields() -> Vec<SpecificationField> {
    vec![
        spec_field(
            "HanaWorkerNodeCount",
            "How many worker nodes the scale-out SAP HANA database is spread over.",
            &NODE_COUNTS,
        ),
        spec_field(
            "HanaSharedFileSystemId",
            "The id of the shared file system the SAP HANA nodes mount.",
            &[],
        ),
    ]
}

/// What every seeded pattern that installs an SAP NetWeaver stack reads beyond the
/// database under it: the system it installs and the instances that system runs on. See
/// [`sap_hana_single_fields`].
pub(super) fn sap_netweaver_fields() -> Vec<SpecificationField> {
    vec![
        spec_field(
            "SapNWSid",
            "The system id of the SAP NetWeaver system the deployment installs.",
            &[],
        ),
        spec_field(
            "SapNWInstanceType",
            "The EC2 instance type of the SAP NetWeaver instances.",
            &[],
        ),
    ]
}

/// The single-node SAP NetWeaver on SAP HANA pattern's own fields: a HANA database in ONE
/// Availability Zone with the NetWeaver system scaled up on the same placement. See
/// [`sap_hana_single_fields`].
pub(super) fn sap_nw_on_hana_single_fields() -> Vec<SpecificationField> {
    let mut fields = hana_database_fields();
    fields.extend(one_zone_fields());
    fields.extend(sap_netweaver_fields());
    fields
}

/// The scale-out SAP NetWeaver on SAP HANA pattern's own fields: the single-node pattern's,
/// plus how far the database under the NetWeaver system is spread. See
/// [`sap_hana_single_fields`].
pub(super) fn sap_nw_on_hana_multi_fields() -> Vec<SpecificationField> {
    let mut fields = sap_nw_on_hana_single_fields();
    fields.extend(hana_scale_out_fields());
    fields
}

/// The single-node SAP NetWeaver on SAP ASE pattern's own fields: the same shape as the
/// HANA single-node pattern's, over the other database engine the SAP entry deploys. See
/// [`sap_hana_single_fields`].
pub(super) fn sap_nw_on_ase_single_fields() -> Vec<SpecificationField> {
    let mut fields = ase_database_fields();
    fields.extend(one_zone_fields());
    fields.extend(sap_netweaver_fields());
    fields
}

/// The distributed SAP NetWeaver on SAP ASE pattern's own fields: the single-instance
/// pattern's, plus how many database and application servers the distributed system is
/// spread over — the dimension that makes it distributed. See [`sap_hana_single_fields`].
pub(super) fn sap_nw_on_ase_multi_fields() -> Vec<SpecificationField> {
    let mut fields = sap_nw_on_ase_single_fields();
    fields.extend([
        spec_field(
            FIELD_ASE_SERVER_COUNT,
            "How many SAP ASE database servers the distributed SAP system runs.",
            &NODE_COUNTS,
        ),
        spec_field(
            FIELD_SAP_NW_APPLICATION_SERVER_COUNT,
            "How many SAP NetWeaver application servers the distributed SAP system runs \
             beside its ASCS/PAS server.",
            &NODE_COUNTS,
        ),
    ]);
    fields
}

/// The sizes of a distributed SAP NetWeaver system the scale-out patterns publish, so
/// their required sets name the same strings their schemas publish.
pub(super) const FIELD_ASE_SERVER_COUNT: &str = "AseServerCount";
/// See [`FIELD_ASE_SERVER_COUNT`].
pub(super) const FIELD_SAP_NW_APPLICATION_SERVER_COUNT: &str = "SapNWApplicationServerCount";

/// See [`FIELD_ASE_SERVER_COUNT`].
pub(super) const FIELD_ENABLE_HANA_REPLICATION: &str = "EnableHanaSystemReplication";

/// The highly available SAP HANA pattern's own fields: the database every HANA pattern
/// installs, the second instance it replicates to and the cluster that fails over
/// between them, across TWO Availability Zones.
///
/// These names are the SAP deployment specifications AWS documents for a highly
/// available Launch Wizard SAP HANA deployment — the same source
/// [`hana_database_fields`] names — so a client that discovers this pattern can build
/// the `CreateDeployment` AWS accepts for it. They are published in that order because
/// the order a pattern lists its fields in is the order the service states what a
/// request still has to supply ([`published_schema_findings`]).
pub(super) fn sap_hana_ha_fields() -> Vec<SpecificationField> {
    let mut fields = hana_database_fields();
    fields.extend([
        spec_field(
            "DatabasePrimaryHostname",
            "The hostname of the primary SAP HANA database instance.",
            &[],
        ),
        spec_field(
            "DatabaseSecondaryHostname",
            "The hostname of the secondary SAP HANA database instance.",
            &[],
        ),
        spec_field(
            "DatabasePrimarySiteName",
            "The name of the SAP HANA system replication site holding the primary \
             database instance.",
            &[],
        ),
        spec_field(
            "DatabaseSecondarySiteName",
            "The name of the SAP HANA system replication site holding the secondary \
             database instance.",
            &[],
        ),
        spec_field(
            "DatabaseVirtualIpAddress",
            "The virtual IP address the cluster moves to whichever SAP HANA database \
             instance is primary.",
            &[],
        ),
        spec_field(
            "DatabasePacemakerTag",
            "The tag the Pacemaker cluster of the SAP HANA database instances is \
             identified by.",
            &[],
        ),
    ]);
    fields.extend(two_zone_fields());
    fields
}

/// The highly available SAP NetWeaver on SAP HANA pattern's own fields: a HANA database
/// across TWO zones, plus the NetWeaver system in front of it. See
/// [`sap_hana_single_fields`].
pub(super) fn sap_nw_on_hana_ha_fields() -> Vec<SpecificationField> {
    let mut fields = hana_database_fields();
    fields.extend(two_zone_fields());
    fields.extend(sap_netweaver_fields());
    fields.push(spec_field(
        FIELD_ENABLE_HANA_REPLICATION,
        "Whether the SAP HANA database replicates to the second Availability Zone.",
        &[REQUIRED_YES, REQUIRED_NO],
    ));
    fields
}

/// The Always On availability group Microsoft SQL Server pattern's own fields: two zones,
/// the availability group, how the cluster establishes quorum and the domain its nodes
/// join. See [`sap_hana_single_fields`].
pub(super) fn sql_server_always_on_fields() -> Vec<SpecificationField> {
    let mut fields = sql_server_cluster_fields();
    fields.extend([
        spec_field(
            "AlwaysOnAvailabilityGroupName",
            "The name of the Always On availability group the deployment creates.",
            &[],
        ),
        spec_field(
            FIELD_CLUSTER_QUORUM_TYPE,
            "How the Windows Server failover cluster establishes quorum.",
            &CLUSTER_QUORUM_TYPES,
        ),
        conditional_field(
            "WitnessInstanceType",
            "The EC2 instance type of the instance hosting the cluster's file share \
             witness.",
            &[],
            vec![conditional(
                FIELD_CLUSTER_QUORUM_TYPE,
                COMPARATOR_NOT_EQUAL,
                CLUSTER_QUORUM_CLOUD_WITNESS,
            )],
        ),
        spec_field(
            "DomainDNSName",
            "The fully qualified name of the Active Directory domain the cluster nodes \
             join.",
            &[],
        ),
    ]);
    fields
}

/// What every highly available Microsoft SQL Server pattern reads for its placement and
/// its instances, whichever way it makes the database highly available: the two zones it
/// spreads across and the size of the instances it launches.
///
/// Stated once here because the dimension the entry's patterns differ along is HOW the
/// database fails over — an availability group on Windows, a failover cluster instance on
/// shared storage, an availability group on Linux — so each pattern composes this layer
/// with the settings its own mechanism reads. See [`sap_hana_single_fields`].
pub(super) fn sql_server_cluster_fields() -> Vec<SpecificationField> {
    let mut fields = two_zone_fields();
    fields.push(spec_field(
        "SqlServerInstanceType",
        "The EC2 instance type of the Microsoft SQL Server instances.",
        &[],
    ));
    fields
}

/// The failover-cluster-instance pattern's own fields: the cluster layer, plus the shared
/// file system the cluster's nodes both attach the database to — which an availability
/// group, replicating instead of sharing, has no setting for. See
/// [`sql_server_cluster_fields`].
pub(super) fn sql_server_shared_storage_fields() -> Vec<SpecificationField> {
    let mut fields = sql_server_cluster_fields();
    fields.extend([
        spec_field(
            FIELD_CLUSTER_QUORUM_TYPE,
            "How the Windows Server failover cluster establishes quorum.",
            &CLUSTER_QUORUM_TYPES,
        ),
        spec_field(
            "FileSystemStorageCapacityGiB",
            "The size, in gibibytes, of the shared file system the cluster's nodes attach \
             the database to.",
            &[],
        ),
        spec_field(
            "DomainDNSName",
            "The fully qualified name of the Active Directory domain the cluster nodes \
             join.",
            &[],
        ),
    ]);
    fields
}

/// What a Microsoft SQL Server pattern that makes the database highly available on LINUX
/// reads beyond the cluster layer: the cluster the Linux nodes form, which is a Pacemaker
/// cluster rather than a Windows Server failover cluster. See
/// [`sql_server_cluster_fields`].
pub(super) fn sql_server_linux_fields() -> Vec<SpecificationField> {
    let mut fields = sql_server_cluster_fields();
    fields.push(spec_field(
        "PacemakerClusterName",
        "The name of the Pacemaker cluster the deployment forms across the Linux nodes.",
        &[],
    ));
    fields
}

/// The Ubuntu pattern's own fields: the Linux cluster layer, plus the release of the
/// distribution it installs — the one setting that distinguishes it from its Red Hat
/// sibling, which installs releases of another distribution. See
/// [`sql_server_linux_fields`].
pub(super) fn sql_server_ubuntu_fields() -> Vec<SpecificationField> {
    let mut fields = sql_server_linux_fields();
    fields.push(spec_field(
        "UbuntuLinuxVersion",
        "The release of Ubuntu Server the deployment installs.",
        &[],
    ));
    fields
}

/// The Red Hat Linux pattern's own fields. See [`sql_server_ubuntu_fields`].
pub(super) fn sql_server_rhel_fields() -> Vec<SpecificationField> {
    let mut fields = sql_server_linux_fields();
    fields.push(spec_field(
        "RedHatLinuxVersion",
        "The release of Red Hat Enterprise Linux the deployment installs.",
        &[],
    ));
    fields
}

/// The name the shared file system's administrators group is published under, so the
/// required set of the pattern that reads it names the same string its schema publishes.
/// See [`FIELD_CLUSTER_QUORUM_TYPE`].
pub(super) const FIELD_FILE_SYSTEM_ADMINISTRATORS_GROUP: &str = "FileSystemAdministratorsGroup";

/// The failover-cluster-instance pattern on an FSx for Windows File Server file system:
/// the shared-storage layer, plus the directory group that administers that file system —
/// the setting a Windows file system joined to the domain reads and the pattern's ONTAP
/// sibling, whose file system is administered through its storage virtual machine, does
/// not. See [`sql_server_shared_storage_fields`].
pub(super) fn sql_server_fsx_windows_fields() -> Vec<SpecificationField> {
    let mut fields = sql_server_shared_storage_fields();
    fields.push(spec_field(
        FIELD_FILE_SYSTEM_ADMINISTRATORS_GROUP,
        "The Active Directory group whose members administer the shared file system the \
         cluster's nodes attach the database to.",
        &[],
    ));
    fields
}

/// What a Microsoft SQL Server pattern that deploys the database on a SINGLE instance
/// reads: the ONE zone it launches that instance into, and the size of it.
///
/// Stated once here for the same reason [`sql_server_cluster_fields`] states the highly
/// available layer once: the entry publishes single-instance patterns beside its
/// multi-zone ones, and a deployment of one instance has no second zone to place and no
/// failover mechanism to size. See [`sap_hana_single_fields`].
pub(super) fn sql_server_single_node_fields() -> Vec<SpecificationField> {
    let mut fields = one_zone_fields();
    fields.push(spec_field(
        "SqlServerInstanceType",
        "The EC2 instance type of the Microsoft SQL Server instance.",
        &[],
    ));
    fields
}

/// The single-instance pattern's own fields where the instance hosts an availability
/// group: the single-node layer, plus the group the deployment creates and the domain the
/// instance joins to host it. See [`sql_server_single_node_fields`].
pub(super) fn sql_server_windows_single_node_fields() -> Vec<SpecificationField> {
    let mut fields = sql_server_single_node_fields();
    fields.extend([
        spec_field(
            "AlwaysOnAvailabilityGroupName",
            "The name of the Always On availability group the deployment creates.",
            &[],
        ),
        spec_field(
            "DomainDNSName",
            "The fully qualified name of the Active Directory domain the instance joins.",
            &[],
        ),
    ]);
    fields
}

/// The single-instance pattern's own fields on LINUX: the single-node layer and the
/// availability group, with the Pacemaker cluster the group's resources are managed by
/// standing in for the Windows domain its Windows sibling joins — the same dimension the
/// entry's multi-zone Linux and Windows rows differ along. See
/// [`sql_server_windows_single_node_fields`].
pub(super) fn sql_server_linux_single_node_fields() -> Vec<SpecificationField> {
    let mut fields = sql_server_single_node_fields();
    fields.extend([
        spec_field(
            "AlwaysOnAvailabilityGroupName",
            "The name of the Always On availability group the deployment creates.",
            &[],
        ),
        spec_field(
            "PacemakerClusterName",
            "The name of the Pacemaker cluster the deployment manages the availability \
             group's resources with.",
            &[],
        ),
    ]);
    fields
}

/// What an AWS Directory Service MANAGED directory pattern reads beyond its placement:
/// the edition of the directory the deployment creates. See [`sap_hana_single_fields`].
///
/// The directory TYPE a pattern deploys and the NETWORK it deploys into are independent
/// dimensions of the Active Directory entry's catalogue rows, so each type states its own
/// fields once here and each row composes them with the placement layer its network calls
/// for ([`two_zone_fields`] or [`two_zone_new_network_fields`]) — rather than one function
/// per (type, network) pair, which would state the type's fields twice.
pub(super) fn aws_managed_ad_own_fields() -> Vec<SpecificationField> {
    vec![spec_field(
        "DirectoryEdition",
        "The edition of the AWS Directory Service managed directory the deployment \
         creates.",
        &DIRECTORY_EDITIONS,
    )]
}

/// What a SELF-MANAGED Active Directory pattern reads beyond its placement: the domain
/// controllers the caller administers. See [`aws_managed_ad_own_fields`].
pub(super) fn self_managed_ad_own_fields() -> Vec<SpecificationField> {
    vec![
        spec_field(
            "DomainControllerInstanceType",
            "The EC2 instance type of the domain controllers the deployment launches.",
            &[],
        ),
        spec_field(
            "DomainControllerCount",
            "How many domain controllers the deployment launches.",
            &NODE_COUNTS,
        ),
    ]
}

/// What a pattern that EXTENDS an on-premises Active Directory into AWS reads beyond its
/// placement: the controllers it launches, and where the on-premises directory they
/// replicate with is reached. See [`aws_managed_ad_own_fields`].
pub(super) fn ad_extension_own_fields() -> Vec<SpecificationField> {
    let mut fields = vec![spec_field(
        "OnPremisesDomainControllerAddresses",
        "The addresses of the on-premises domain controllers the controllers this \
         deployment launches replicate with.",
        &[],
    )];
    fields.extend(self_managed_ad_own_fields());
    fields
}

/// The AWS-managed Active Directory pattern of a network the caller already has: its
/// placement across two Availability Zones of that network, then the directory type's own
/// fields. See [`aws_managed_ad_own_fields`].
pub(super) fn aws_managed_ad_fields() -> Vec<SpecificationField> {
    let mut fields = two_zone_fields();
    fields.extend(aws_managed_ad_own_fields());
    fields
}

/// The AWS-managed Active Directory pattern of a network the DEPLOYMENT creates. See
/// [`aws_managed_ad_own_fields`].
pub(super) fn aws_managed_ad_new_network_fields() -> Vec<SpecificationField> {
    let mut fields = two_zone_new_network_fields();
    fields.extend(aws_managed_ad_own_fields());
    fields
}

/// The self-managed Active Directory pattern of a network the caller already has. See
/// [`aws_managed_ad_own_fields`].
pub(super) fn self_managed_ad_fields() -> Vec<SpecificationField> {
    let mut fields = two_zone_fields();
    fields.extend(self_managed_ad_own_fields());
    fields
}

/// The self-managed Active Directory pattern of a network the DEPLOYMENT creates. See
/// [`aws_managed_ad_own_fields`].
pub(super) fn self_managed_ad_new_network_fields() -> Vec<SpecificationField> {
    let mut fields = two_zone_new_network_fields();
    fields.extend(self_managed_ad_own_fields());
    fields
}

/// The on-premises-extension Active Directory pattern of a network the caller already
/// has. See [`aws_managed_ad_own_fields`].
pub(super) fn ad_extension_fields() -> Vec<SpecificationField> {
    let mut fields = two_zone_fields();
    fields.extend(ad_extension_own_fields());
    fields
}

/// The on-premises-extension Active Directory pattern of a network the DEPLOYMENT
/// creates. See [`aws_managed_ad_own_fields`].
pub(super) fn ad_extension_new_network_fields() -> Vec<SpecificationField> {
    let mut fields = two_zone_new_network_fields();
    fields.extend(ad_extension_own_fields());
    fields
}

/// The solution's Amazon ECS architecture pattern's own fields: how many tasks of the
/// solution's service the cluster runs, and how large each task is. See
/// [`sap_hana_single_fields`] for why a pattern's own fields are the EMULATOR's for the
/// patterns it seeds.
pub(super) fn solution_ecs_fields() -> Vec<SpecificationField> {
    vec![
        spec_field(
            "ClusterTaskCount",
            "How many tasks of the solution's service the Amazon ECS cluster runs.",
            &NODE_COUNTS,
        ),
        spec_field(
            "TaskCpuUnits",
            "The CPU units each task of the solution's service is given.",
            &TASK_CPU_UNITS,
        ),
    ]
}

/// The solution's AWS Lambda architecture pattern's own fields: the size of the
/// solution's functions and how long one invocation of them may run. See
/// [`solution_ecs_fields`].
pub(super) fn solution_lambda_fields() -> Vec<SpecificationField> {
    vec![
        spec_field(
            "FunctionMemorySizeMiB",
            "The memory each of the solution's functions is given.",
            &FUNCTION_MEMORY_SIZES,
        ),
        spec_field(
            "FunctionTimeoutSeconds",
            "How long one invocation of the solution's functions may run before it is \
             stopped.",
            &[],
        ),
    ]
}

/// The load-testing solution's AWS Fargate architecture pattern's own fields: how many
/// containers generate the load and how large each of them is. See [`solution_ecs_fields`]
/// for why a pattern's own fields are the EMULATOR's for the patterns it seeds.
pub(super) fn load_test_fargate_fields() -> Vec<SpecificationField> {
    vec![
        spec_field(
            "TestRunnerTaskCount",
            "How many AWS Fargate tasks the solution generates the load from.",
            &NODE_COUNTS,
        ),
        spec_field(
            "TaskCpuUnits",
            "The CPU units each task generating the load is given.",
            &TASK_CPU_UNITS,
        ),
    ]
}

/// The load-testing solution's existing-network architecture pattern's own fields: the
/// load generators of the Fargate architecture, run in a network the CALLER already has
/// rather than one the deployment creates. See [`load_test_fargate_fields`].
pub(super) fn load_test_existing_network_fields() -> Vec<SpecificationField> {
    let mut fields = load_test_fargate_fields();
    fields.extend([
        spec_field(
            FIELD_VPC_ID,
            "The id of the VPC the solution runs its load generators in.",
            &[],
        ),
        spec_field(
            "PrivateSubnet1Id",
            "The id of the private subnet, in the first Availability Zone, the load \
             generators run in.",
            &[],
        ),
        spec_field(
            "PrivateSubnet2Id",
            "The id of the private subnet, in the second Availability Zone, the load \
             generators run in.",
            &[],
        ),
    ]);
    fields
}

/// The load-testing solution's HEADLESS architecture pattern's own fields: the load
/// generators of the Fargate architecture, driven through the solution's API rather than
/// through a web console — so the test scenario is handed to the deployment rather than
/// composed in a console it does not deploy. See [`load_test_fargate_fields`].
pub(super) fn load_test_headless_fields() -> Vec<SpecificationField> {
    let mut fields = load_test_fargate_fields();
    fields.push(spec_field(
        "TestScenarioDocumentS3Uri",
        "The Amazon S3 location of the test scenario document the deployment runs, which \
         a headless deployment is given instead of composing it in a web console.",
        &[],
    ));
    fields
}

/// The DeepRacer solution's single architecture's own fields: how many simulations train
/// a model at once and how large each of them is. See [`solution_ecs_fields`] for why a
/// pattern's own fields are the EMULATOR's for the patterns it seeds.
pub(super) fn deep_racer_fields() -> Vec<SpecificationField> {
    vec![
        spec_field(
            "SimulationWorkerCount",
            "How many simulation workers the solution trains a model with.",
            &NODE_COUNTS,
        ),
        spec_field(
            "TaskCpuUnits",
            "The CPU units each simulation worker is given.",
            &TASK_CPU_UNITS,
        ),
    ]
}

/// What one pattern marks `required` beyond [`COMMON_REQUIRED_FIELDS`]: the settings a
/// deployment of THAT pattern cannot be created without, named by its row in the
/// catalogue table ([`seeded_workloads`]) beside the fields it publishes.
///
/// Requirement is the pattern's own statement about a field (see [`spec_field`]): a
/// pattern that spreads across Availability Zones or forms a cluster cannot make those
/// choices for the caller — which zone, which subnet, which quorum, which domain — so it
/// insists on them, while a single-instance pattern launches into whichever zone and
/// subnet of the named VPC the service picks and defaults the database identifiers, so
/// the caller only has to name the key pair and the VPC. That is also why the request the
/// model documents for the single-instance SAP HANA pattern carries nothing beyond the
/// common core and is served as written.
pub(super) const SAP_HANA_SINGLE_REQUIRED: &[&str] = &[];
/// See [`SAP_HANA_SINGLE_REQUIRED`].
pub(super) const SAP_HANA_MULTI_NODE_REQUIRED: &[&str] = &[
    "DatabaseSystemId",
    "DatabaseInstanceNumber",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "HanaWorkerNodeCount",
];
/// The settings the highly available SAP HANA pattern insists on: every database and
/// cluster setting it publishes, and the infrastructure and SAP settings a deployment
/// of it cannot be created without.
///
/// This is the set Launch Wizard reports as missing when a `CreateDeployment` for that
/// pattern supplies none of them (the clause list of [`published_schema_findings`]),
/// which is what makes it the pattern's required set rather than a choice of this
/// emulator's. See [`SAP_HANA_SINGLE_REQUIRED`] for why requirement is stated per
/// pattern; the two Availability Zone settings stay optional here, like the other
/// placement settings the service picks when the request leaves them out.
pub(super) const SAP_HANA_HA_REQUIRED: &[&str] = &[
    "DisableDeploymentRollback",
    "SaveDeploymentArtifacts",
    FIELD_CREATE_SECURITY_GROUP,
    "Timezone",
    FIELD_ENABLE_EBS_VOLUME_ENCRYPTION,
    "SapSysGroupId",
    "DatabaseSystemId",
    "DatabaseInstanceNumber",
    "InstallDatabaseSoftware",
    "DatabasePrimaryHostname",
    "DatabaseSecondaryHostname",
    "DatabasePrimarySiteName",
    "DatabaseSecondarySiteName",
    "DatabaseVirtualIpAddress",
    "DatabasePacemakerTag",
];
/// See [`SAP_HANA_SINGLE_REQUIRED`].
pub(super) const SAP_NW_ON_HANA_HA_REQUIRED: &[&str] = &[
    "DatabaseSystemId",
    "DatabaseInstanceNumber",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "AvailabilityZone2",
    "PrivateSubnet2Id",
    "SapNWSid",
    "SapNWInstanceType",
    FIELD_ENABLE_HANA_REPLICATION,
];
/// The settings the single-node SAP NetWeaver patterns insist on: the NetWeaver system
/// they install, which they cannot name for the caller. The placement of a single-node
/// deployment stays optional, like the single-node database patterns' — see
/// [`SAP_HANA_SINGLE_REQUIRED`].
pub(super) const SAP_NW_SINGLE_REQUIRED: &[&str] = &["SapNWSid", "SapNWInstanceType"];
/// The settings the scale-out SAP NetWeaver on SAP HANA pattern insists on: the
/// single-node pattern's, plus how far the database under it is spread. See
/// [`SAP_HANA_SINGLE_REQUIRED`].
pub(super) const SAP_NW_ON_HANA_MULTI_REQUIRED: &[&str] = &[
    "DatabaseSystemId",
    "DatabaseInstanceNumber",
    "SapNWSid",
    "SapNWInstanceType",
    "HanaWorkerNodeCount",
];
/// The settings the distributed SAP NetWeaver on SAP ASE pattern insists on: the
/// single-instance pattern's, plus how many database and application servers the
/// distributed system is spread over — the sizes a distributed deployment cannot choose
/// for the caller. See [`SAP_HANA_SINGLE_REQUIRED`].
pub(super) const SAP_NW_ON_ASE_MULTI_REQUIRED: &[&str] = &[
    "DatabaseSystemId",
    "DatabaseInstanceNumber",
    "SapNWSid",
    "SapNWInstanceType",
    FIELD_ASE_SERVER_COUNT,
    FIELD_SAP_NW_APPLICATION_SERVER_COUNT,
];
/// The settings the Always On availability group SQL Server pattern insists on: the zones
/// it spreads across, the instances it launches, the availability group it creates, how
/// its cluster establishes quorum and the domain its nodes join. See
/// [`SAP_HANA_SINGLE_REQUIRED`].
pub(super) const SQL_SERVER_ALWAYS_ON_REQUIRED: &[&str] = &[
    "SqlServerVersion",
    "SqlServerInstanceType",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "AvailabilityZone2",
    "PrivateSubnet2Id",
    "AlwaysOnAvailabilityGroupName",
    FIELD_CLUSTER_QUORUM_TYPE,
    "DomainDNSName",
];
/// The settings the failover-cluster-instance SQL Server pattern insists on: the cluster
/// settings of the availability group pattern, with the shared file system both nodes
/// attach the database to standing in for the group that replicates between them. See
/// [`SQL_SERVER_ALWAYS_ON_REQUIRED`].
pub(super) const SQL_SERVER_SHARED_STORAGE_REQUIRED: &[&str] = &[
    "SqlServerVersion",
    "SqlServerInstanceType",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "AvailabilityZone2",
    "PrivateSubnet2Id",
    FIELD_CLUSTER_QUORUM_TYPE,
    "FileSystemStorageCapacityGiB",
    "DomainDNSName",
];
/// The settings the Ubuntu SQL Server pattern insists on: the zones and instances of
/// every highly available pattern, the Pacemaker cluster the Linux nodes form, and the
/// release of the distribution it installs. See [`SQL_SERVER_ALWAYS_ON_REQUIRED`].
pub(super) const SQL_SERVER_UBUNTU_REQUIRED: &[&str] = &[
    "SqlServerVersion",
    "SqlServerInstanceType",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "AvailabilityZone2",
    "PrivateSubnet2Id",
    "PacemakerClusterName",
    "UbuntuLinuxVersion",
];
/// See [`SQL_SERVER_UBUNTU_REQUIRED`].
pub(super) const SQL_SERVER_RHEL_REQUIRED: &[&str] = &[
    "SqlServerVersion",
    "SqlServerInstanceType",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "AvailabilityZone2",
    "PrivateSubnet2Id",
    "PacemakerClusterName",
    "RedHatLinuxVersion",
];
/// The settings the failover-cluster-instance pattern on an FSx for Windows File Server
/// file system insists on: its ONTAP sibling's, plus the directory group that administers
/// that file system. See [`SQL_SERVER_SHARED_STORAGE_REQUIRED`].
pub(super) const SQL_SERVER_FSX_WINDOWS_REQUIRED: &[&str] = &[
    "SqlServerVersion",
    "SqlServerInstanceType",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "AvailabilityZone2",
    "PrivateSubnet2Id",
    FIELD_CLUSTER_QUORUM_TYPE,
    "FileSystemStorageCapacityGiB",
    "DomainDNSName",
    FIELD_FILE_SYSTEM_ADMINISTRATORS_GROUP,
];
/// The settings a single-instance Microsoft SQL Server pattern on WINDOWS insists on: the
/// version and the instance it installs the database on, the one zone it places that
/// instance in, and the availability group and domain it hosts the database in. See
/// [`SQL_SERVER_ALWAYS_ON_REQUIRED`]: a single-instance deployment names no second zone,
/// because it places no second instance.
pub(super) const SQL_SERVER_WINDOWS_SINGLE_NODE_REQUIRED: &[&str] = &[
    "SqlServerVersion",
    "SqlServerInstanceType",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "AlwaysOnAvailabilityGroupName",
    "DomainDNSName",
];
/// The settings a single-instance Microsoft SQL Server pattern on LINUX insists on: the
/// Windows single-instance pattern's, with the Pacemaker cluster the availability group's
/// resources are managed by in place of the Windows domain. See
/// [`SQL_SERVER_WINDOWS_SINGLE_NODE_REQUIRED`].
pub(super) const SQL_SERVER_LINUX_SINGLE_NODE_REQUIRED: &[&str] = &[
    "SqlServerVersion",
    "SqlServerInstanceType",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "AlwaysOnAvailabilityGroupName",
    "PacemakerClusterName",
];
/// The settings the Developer Edition single-instance pattern insists on: the version and
/// the instance it installs the database on, and the one zone it places that instance in —
/// a non-production deployment hosts the database in no availability group, so it has
/// neither a group to name nor a domain to join. See
/// [`SQL_SERVER_WINDOWS_SINGLE_NODE_REQUIRED`].
pub(super) const SQL_SERVER_DEVELOPER_SINGLE_NODE_REQUIRED: &[&str] = &[
    "SqlServerVersion",
    "SqlServerInstanceType",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
];
/// See [`SAP_HANA_SINGLE_REQUIRED`].
pub(super) const AWS_MANAGED_AD_REQUIRED: &[&str] = &[
    "DomainDNSName",
    "DirectoryEdition",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "AvailabilityZone2",
    "PrivateSubnet2Id",
];
/// See [`SAP_HANA_SINGLE_REQUIRED`].
pub(super) const SELF_MANAGED_AD_REQUIRED: &[&str] = &[
    "DomainDNSName",
    "DomainNetBIOSName",
    "DomainAdminUser",
    "DomainControllerInstanceType",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "AvailabilityZone2",
    "PrivateSubnet2Id",
];
/// The settings the Active Directory patterns that CREATE their network insist on: the
/// same directory settings as their existing-network counterparts, with the address range
/// of each private subnet the deployment creates standing in for the id of a subnet the
/// caller already has — a subnet that does not exist yet has no id to name. See
/// [`SAP_HANA_SINGLE_REQUIRED`] for why requirement is stated per pattern, and
/// [`PatternNetwork`] for the dimension these rows differ along.
pub(super) const AWS_MANAGED_AD_NEW_NETWORK_REQUIRED: &[&str] = &[
    "DomainDNSName",
    "DirectoryEdition",
    "AvailabilityZone1",
    FIELD_PRIVATE_SUBNET_1_CIDR,
    "AvailabilityZone2",
    FIELD_PRIVATE_SUBNET_2_CIDR,
];
/// See [`AWS_MANAGED_AD_NEW_NETWORK_REQUIRED`].
pub(super) const SELF_MANAGED_AD_NEW_NETWORK_REQUIRED: &[&str] = &[
    "DomainDNSName",
    "DomainNetBIOSName",
    "DomainAdminUser",
    "DomainControllerInstanceType",
    "AvailabilityZone1",
    FIELD_PRIVATE_SUBNET_1_CIDR,
    "AvailabilityZone2",
    FIELD_PRIVATE_SUBNET_2_CIDR,
];
/// The settings an on-premises-extension Active Directory pattern insists on: the
/// self-managed controllers' settings, plus where the on-premises directory they
/// replicate with is reached — without which there is nothing to extend. See
/// [`SAP_HANA_SINGLE_REQUIRED`].
pub(super) const AD_EXTENSION_REQUIRED: &[&str] = &[
    "DomainDNSName",
    "DomainNetBIOSName",
    "DomainAdminUser",
    "OnPremisesDomainControllerAddresses",
    "DomainControllerInstanceType",
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "AvailabilityZone2",
    "PrivateSubnet2Id",
];
/// See [`AD_EXTENSION_REQUIRED`] and [`AWS_MANAGED_AD_NEW_NETWORK_REQUIRED`].
pub(super) const AD_EXTENSION_NEW_NETWORK_REQUIRED: &[&str] = &[
    "DomainDNSName",
    "DomainNetBIOSName",
    "DomainAdminUser",
    "OnPremisesDomainControllerAddresses",
    "DomainControllerInstanceType",
    "AvailabilityZone1",
    FIELD_PRIVATE_SUBNET_1_CIDR,
    "AvailabilityZone2",
    FIELD_PRIVATE_SUBNET_2_CIDR,
];
/// The settings the solution's Amazon ECS architecture insists on, and the ones its AWS
/// Lambda architecture does.
///
/// Neither architecture launches EC2 instances, so neither publishes
/// [`COMMON_REQUIRED_FIELDS`] and each states the whole of its own required set: the size
/// of the compute it runs the solution on, which it cannot choose for the caller. See
/// [`SAP_HANA_SINGLE_REQUIRED`] for why requirement is stated per pattern.
pub(super) const SOLUTION_ECS_REQUIRED: &[&str] = &["ClusterTaskCount", "TaskCpuUnits"];
/// See [`SOLUTION_ECS_REQUIRED`].
pub(super) const SOLUTION_LAMBDA_REQUIRED: &[&str] = &["FunctionMemorySizeMiB"];
/// The settings the load-testing solution's architectures insist on: how much compute
/// generates the load, which none of them can choose for the caller, plus what each
/// architecture adds — the network the console and the generators run in for the one
/// behind a load balancer, and the test scenario document for the one that deploys no
/// console to compose it in. See [`SOLUTION_ECS_REQUIRED`].
pub(super) const LOAD_TEST_FARGATE_REQUIRED: &[&str] = &["TestRunnerTaskCount", "TaskCpuUnits"];
/// See [`LOAD_TEST_FARGATE_REQUIRED`].
pub(super) const LOAD_TEST_EXISTING_NETWORK_REQUIRED: &[&str] = &[
    "TestRunnerTaskCount",
    "TaskCpuUnits",
    FIELD_VPC_ID,
    "PrivateSubnet1Id",
    "PrivateSubnet2Id",
];
/// See [`LOAD_TEST_FARGATE_REQUIRED`].
pub(super) const LOAD_TEST_HEADLESS_REQUIRED: &[&str] = &[
    "TestRunnerTaskCount",
    "TaskCpuUnits",
    "TestScenarioDocumentS3Uri",
];
/// The settings the DeepRacer solution's architecture insists on. See
/// [`LOAD_TEST_FARGATE_REQUIRED`].
pub(super) const DEEP_RACER_REQUIRED: &[&str] = &["SimulationWorkerCount", "TaskCpuUnits"];

/// How many Remote Desktop Gateway hosts a deployment of that entry can launch: one
/// gateway, or several behind one address for a deployment that cannot lose remote access
/// with a host. The EMULATOR's own vocabulary for that setting, like every other
/// specification it seeds (see [`sap_hana_single_fields`]).
pub(super) const RDGW_HOST_COUNTS: [&str; 4] = ["1", "2", "3", "4"];

/// The names the Remote Desktop Gateway entry's settings are published under, so its
/// patterns' required sets name the same strings its schema publishes.
pub(super) const FIELD_RDGW_INSTANCE_TYPE: &str = "RDGWInstanceType";
/// See [`FIELD_RDGW_INSTANCE_TYPE`].
pub(super) const FIELD_RDGW_HOST_COUNT: &str = "NumberOfRDGWHosts";
/// See [`FIELD_RDGW_INSTANCE_TYPE`].
pub(super) const FIELD_RDGW_ADMIN_INGRESS_CIDR: &str = "AdminIngressCidr";

/// The settings a Remote Desktop Gateway pattern insists on: the gateway hosts it
/// launches, where remote administration reaches them from, and the two zones it spreads
/// them across — and, for the pattern that CREATES its network, the range of each subnet
/// it creates in place of the id of one the caller already has. See
/// [`SAP_HANA_SINGLE_REQUIRED`] and [`PatternNetwork`].
pub(super) const RDGW_REQUIRED: &[&str] = &[
    FIELD_RDGW_INSTANCE_TYPE,
    FIELD_RDGW_HOST_COUNT,
    FIELD_RDGW_ADMIN_INGRESS_CIDR,
    "AvailabilityZone1",
    "PrivateSubnet1Id",
    "AvailabilityZone2",
    "PrivateSubnet2Id",
];
/// See [`RDGW_REQUIRED`].
pub(super) const RDGW_NEW_NETWORK_REQUIRED: &[&str] = &[
    FIELD_RDGW_INSTANCE_TYPE,
    FIELD_RDGW_HOST_COUNT,
    FIELD_RDGW_ADMIN_INGRESS_CIDR,
    "AvailabilityZone1",
    FIELD_PRIVATE_SUBNET_1_CIDR,
    "AvailabilityZone2",
    FIELD_PRIVATE_SUBNET_2_CIDR,
];

/// Apply one pattern's required set over its composed schema.
///
/// Requirement is stated per pattern rather than per field, so this is where the two
/// meet: a field the pattern names is published as [`REQUIRED_YES`], every other field
/// as [`REQUIRED_NO`]. A required name the pattern does not publish could not be filled
/// in by any caller, so it is a catalogue bug rather than a schema — caught here in the
/// test build instead of leaving a pattern no `CreateDeployment` can satisfy.
pub(super) fn mark_required(fields: &mut [SpecificationField], required: &[&str]) {
    for field in fields.iter_mut() {
        field.required = required.contains(&field.name.as_str());
    }
    debug_assert!(
        required
            .iter()
            .all(|name| fields.iter().any(|field| field.name == *name)),
        "every required specification must be one the pattern publishes"
    );
}

/// The specification schema the seeded catalogue publishes for ONE deployment pattern:
/// the infrastructure fields every pattern reads, the fields its workload adds, the
/// fields the pattern itself defines, and then the pattern's own required set — all read
/// off that pattern's catalogue row.
///
/// Composed per pattern rather than per workload, because the schema a pattern publishes
/// is the contract a `CreateDeployment` for THAT pattern fills in — which is why
/// `required`, `allowedValues` and `conditionals` are modelled per field and per
/// pattern. Well inside `DeploymentSpecificationsData`'s `@length(min: 1, max: 100)`.
///
/// A field NAME is what a caller fills in, so each one is published once: a name two of
/// the three layers state (a setting that belongs to the application and that one way of
/// deploying it also reads) keeps the first layer's definition rather than being reported
/// twice, which would publish two contradictory contracts for one key.
pub(super) fn seeded_specification_fields(
    workload: &str,
    pattern: &SeededPattern,
) -> Vec<SpecificationField> {
    // Which common layer the pattern reads follows from what it provisions for itself
    // ([`PatternNetwork`]): a pattern that launches no EC2 instances publishes no key
    // pair, VPC or security-group setting, and one that creates the network it launches
    // into publishes the range that network is sized with instead of the id of a VPC the
    // caller already has — so neither requires a setting it does not publish.
    let mut fields = match pattern.network {
        PatternNetwork::NoInstances => serverless_common_fields(),
        PatternNetwork::ExistingVpc => common_specification_fields(),
        PatternNetwork::NewVpc => new_network_common_fields(),
    };
    fields.extend(workload_specification_fields(workload));
    fields.extend((pattern.own_fields)());
    let mut published = BTreeSet::new();
    fields.retain(|field| published.insert(field.name.clone()));
    let common_required: &[&str] = match pattern.network {
        PatternNetwork::NoInstances => &[],
        PatternNetwork::ExistingVpc => &COMMON_REQUIRED_FIELDS,
        PatternNetwork::NewVpc => &NEW_NETWORK_REQUIRED_FIELDS,
    };
    let required: Vec<&str> = common_required
        .iter()
        .copied()
        .chain(pattern.own_required.iter().copied())
        .collect();
    mark_required(&mut fields, &required);
    fields
}

/// What a deployment of one seeded pattern provisions FOR ITSELF, which decides the
/// common layer of that pattern's specification schema and the settings a deployment of
/// it cannot be created without — see [`seeded_specification_fields`],
/// [`COMMON_REQUIRED_FIELDS`] and [`NEW_NETWORK_REQUIRED_FIELDS`].
///
/// This is a dimension of the catalogue rather than of one entry: the Active Directory
/// entry publishes each of its directory types for a network the caller already has and
/// for one the deployment creates, and the solution entries publish architectures that
/// launch no instances at all, so the layer is selected by the row instead of assumed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PatternNetwork {
    /// Launches no EC2 instances of the caller's own, so publishes no key pair, VPC or
    /// security-group setting.
    NoInstances,
    /// Launches instances into a VPC the CALLER already has, which the request names.
    ExistingVpc,
    /// Launches instances into a VPC the DEPLOYMENT creates, which the request sizes.
    NewVpc,
}

/// One deployment pattern of the seeded catalogue, as the table in
/// [`CATALOGUE`] spells it: its `DeploymentPatternName`, its display name, its
/// description, what it provisions for itself, the fields it reads of its own and the
/// names it marks required beyond the common layer's.
///
/// Everything the catalogue states about a pattern is in ONE row, so a pattern cannot be
/// seeded with the schema or the required set of another, and one added here cannot be
/// forgotten in a second list keyed by its name.
pub(super) struct SeededPattern {
    /// `DeploymentPatternName`: len 1..256, `^[A-Za-z0-9][a-zA-Z0-9-]*$`.
    pub(super) name: &'static str,
    pub(super) display_name: &'static str,
    pub(super) description: &'static str,
    /// What a deployment of this pattern provisions for itself, which decides the common
    /// layer of its schema: see [`PatternNetwork`].
    pub(super) network: PatternNetwork,
    /// See [`sap_hana_single_fields`].
    pub(super) own_fields: fn() -> Vec<SpecificationField>,
    /// See [`SAP_HANA_SINGLE_REQUIRED`].
    pub(super) own_required: &'static [&'static str],
}

/// The `WorkloadName` of the image-transformation solution entry the catalogue publishes
/// beside its application entries.
///
/// Launch Wizard deploys AWS Solutions Library solutions as workloads of their own, and a
/// solution's catalogue name is its SOLUTION ID (`SO` followed by its number) rather than
/// an application name, with one deployment pattern per architecture the solution
/// publishes — this one offers an Amazon ECS architecture and an AWS Lambda architecture.
/// The id is inside `WorkloadName` (len 1..100, `^[A-Za-z][a-zA-Z0-9-_]*$`), so a client
/// takes it straight from the listing to the reads keyed by a workload name, which is
/// exactly what an entry missing from the catalogue made impossible.
pub(super) const SOLUTION_WORKLOAD: &str = "SO0023";

/// The `WorkloadName` of the distributed load-testing solution entry, which generates load
/// against an endpoint from containers on AWS Fargate. See [`SOLUTION_WORKLOAD`]: a
/// solution entry is published under its solution id, and a client that names a published
/// id must reach the entry rather than a refusal.
pub(super) const LOAD_TESTING_WORKLOAD: &str = "SO0062";

/// The `WorkloadName` of the Microsoft SQL Server entry, which Launch Wizard publishes
/// under the name of the DATABASE ENGINE it deploys rather than under the product's full
/// name (the product's name is the entry's `display_name`). Named here because a client
/// takes the name from the listing to every read keyed by a workload name, so the name a
/// row carries is the whole of what makes those reads resolve.
pub(super) const SQL_SERVER_WORKLOAD: &str = "SQL";

/// The `WorkloadName` of the Remote Desktop Gateway entry, which Launch Wizard publishes
/// under the ABBREVIATION of the component it deploys rather than its full name (the full
/// name is the entry's `display_name`). Named here for the reason
/// [`SQL_SERVER_WORKLOAD`] gives: the name a row carries is the whole of what makes the
/// reads keyed by a workload name resolve, and an entry missing from the catalogue is what
/// made every one of them refuse a name AWS publishes.
pub(super) const RDGW_WORKLOAD: &str = "RDGW";

/// The `WorkloadName` of the DeepRacer solution entry, which deploys a self-hosted
/// reinforcement-learning environment for training and evaluating driving models. See
/// [`SOLUTION_WORKLOAD`]: a solution entry is published under its solution id, and a
/// client that takes a published id out of the workload listing must reach the entry
/// rather than a refusal.
pub(super) const DEEP_RACER_WORKLOAD: &str = "SO0310";

/// The description the DeepRacer ENTRY carries.
///
/// Stated separately from the sentence its one deployment pattern carries
/// ([`DEEP_RACER_PATTERN_DESCRIPTION`]) because the catalogue publishes the two rows
/// separately: the sentence is the same text, and the pattern row's ends in the
/// publisher's own trailing space where this one does not — a catalogue's prose, its
/// whitespace included, is data of the row that states it (see [`CATALOGUE`]), so one row
/// cannot be filled in from another's.
pub(super) const DEEP_RACER_WORKLOAD_DESCRIPTION: &str =
    "DeepRacer on AWS is the latest evolution of AWS DeepRacer, delivering a self-hosted \
     reinforcement learning solution you can deploy to your AWS account to train and \
     evaluate autonomous-driving models in a 3D simulated environment.";

/// The description the single deployment pattern of the DeepRacer entry carries: the
/// entry's sentence with the publisher's own trailing space. See
/// [`DEEP_RACER_WORKLOAD_DESCRIPTION`].
pub(super) const DEEP_RACER_PATTERN_DESCRIPTION: &str =
    "DeepRacer on AWS is the latest evolution of AWS DeepRacer, delivering a self-hosted \
     reinforcement learning solution you can deploy to your AWS account to train and \
     evaluate autonomous-driving models in a 3D simulated environment. ";

/// The `WorkloadOwnerDisplayName` of a catalogue entry for an application Launch Wizard
/// deploys ITSELF: the team that publishes the Launch Wizard catalogue.
///
/// An entry's owner is catalogue metadata of the entry, which both workload views report,
/// and the owner differs between the applications Launch Wizard deploys itself and the
/// solutions it deploys that are published by the teams that own them — so it is stated
/// per entry rather than as one value for the catalogue, and an entry the catalogue
/// publishes no owner for states none ([`SeededWorkload::owner_display_name`]).
pub(super) const LAUNCH_WIZARD_OWNER: &str = "AWS Launch Wizard";

/// The `WorkloadOwnerDisplayName` of a solution entry — the team that publishes the AWS
/// Solutions Library solution the entry deploys. See [`LAUNCH_WIZARD_OWNER`].
pub(super) const SOLUTION_OWNER: &str = "AWS Specialist Engineering";

/// One workload of the seeded catalogue, as the table in [`CATALOGUE`] spells it.
///
/// Everything the catalogue states about a workload is in ONE row, like
/// [`SeededPattern`]: an entry cannot be seeded with the document, the version line or
/// the deployment patterns of another, and one added here cannot be forgotten in a second
/// list keyed by its name.
pub(super) struct SeededWorkload {
    /// `WorkloadName`: len 1..100, `^[A-Za-z][a-zA-Z0-9-_]*$`.
    pub(super) name: &'static str,
    /// `WorkloadDataSummary$displayName`: the name this entry is PUBLISHED under, which is
    /// what a console-like client renders for the operator choosing a workload — so it is
    /// stated per entry rather than built out of the entry's name.
    pub(super) display_name: &'static str,
    /// `WorkloadData$description`: what the workload deploys.
    pub(super) description: &'static str,
    /// What `documentationUrl` points at: the document published for THIS entry — a page
    /// of the Launch Wizard user guide for an application Launch Wizard deploys itself,
    /// and the solution's own implementation guide for a solution entry, which is
    /// documented by the team that publishes the solution. Stated per entry as the
    /// absolute URL published WITH that entry, never built out of the entry's name or out
    /// of the slug of another row: the addresses follow no one template (one application
    /// entry is documented at `launch-wizard-sap.html`, another at
    /// `launch-wizard-active-directory-landing.html`, a solution at its own guide's
    /// `solution-overview.html`), so a document derived from an entry's name addresses a
    /// page the publisher does not serve.
    ///
    /// `None` for an entry the catalogue publishes no document for — see
    /// [`Workload::documentation_url`].
    pub(super) documentation_url: Option<&'static str>,
    /// `WorkloadDataSummary$workloadOwnerDisplayName`: the team that publishes this entry,
    /// or `None` for an entry the catalogue publishes no owner for — see
    /// [`Workload::owner_display_name`].
    pub(super) owner_display_name: Option<&'static str>,
    /// The versions THIS entry is published at, newest first: the line
    /// [`catalogue_pattern_versions`] reports for it, whose first entry every one of its
    /// deployment patterns reports as both of its version members.
    pub(super) versions: &'static [&'static str],
    /// The deployment patterns this workload offers.
    pub(super) patterns: &'static [SeededPattern],
}

/// The workload catalogue the emulator serves, one row per entry.
///
/// Launch Wizard's catalogue is service-owned (there is no API to create a workload, a
/// deployment pattern or a version of one), so the emulator seeds it: the Launch Wizard
/// applications AWS documents — SAP, Microsoft SQL Server, Microsoft Active Directory and
/// Remote Desktop Gateway ([`RDGW_WORKLOAD`]) —
/// and the AWS Solutions Library solutions it deploys as workloads of their own
/// ([`SOLUTION_WORKLOAD`], [`LOAD_TESTING_WORKLOAD`], [`DEEP_RACER_WORKLOAD`]), each with
/// the deployment patterns
/// that entry offers, the version line it is published at, the specification schema each
/// of its patterns accepts and the display text it is published with. The model constrains
/// the shapes of these values: `WorkloadName` is `^[A-Za-z][a-zA-Z0-9-_]*$` (len 1..100)
/// and `DeploymentPatternName` is `^[A-Za-z0-9][a-zA-Z0-9-]*$` (len 1..256).
///
/// An entry's NAME, and the name of each of its deployment patterns, is the name AWS
/// publishes that workload or pattern under, because a name is what a client takes from
/// one catalogue read to the next call (`GetWorkload`, `ListWorkloadDeploymentPatterns`,
/// `GetWorkloadDeploymentPattern` and `CreateDeployment` all take one as input) — so a
/// name seeded here addresses the same resource on the real service, and a name AWS
/// publishes resolves here instead of being refused as unknown. A pattern's name says
/// which of its entry's dimensions it is: which application and deployment model for an
/// application entry, which directory type and network for the Active Directory entry,
/// which architecture for a solution entry — two patterns of one entry can only be told
/// apart by what their names and display text say about them.
///
/// Each row's `description`, `documentation_url`, `owner_display_name` and name are the
/// per-workload metadata the catalogue publishes about an entry, which BOTH workload views
/// report (`ListWorkloads`' summary and `GetWorkload`'s record), and each pattern row
/// carries its own display name and description.
///
/// That display text is DATA of the row that states it, taken from what the catalogue
/// publishes for that entry or pattern: it is never composed here out of another member
/// (a description restating a display name, a document slug built from an entry's name) or
/// out of a neighbouring row's, because a reference catalogue's prose and its membership
/// ARE the response a client renders, matches a pattern by and asserts on. Two rows
/// publishing the same sentence therefore each state it (the DeepRacer entry and its one
/// pattern, which differ by the publisher's trailing space alone), and the MEMBERSHIP of a
/// row's pattern table is every deployment model the catalogue publishes for that entry,
/// not the family one of them belongs to.
///
/// The specification schemas beside those
/// names are the emulator's own, as [`sap_hana_single_fields`] says. The icon the catalogue
/// publishes for an entry is addressed on this emulator's own endpoint and derived from the
/// entry's name, so it is seeded as no value at all ([`workload_icons`]).
///
/// The ROW ORDER is the order the catalogue publishes its entries in, which is what
/// `ListWorkloads` pages over ([`Workload::publication_rank`]): a catalogue publishes its
/// entries in an order of its own rather than sorted by name, and an entry's position is a
/// property of the catalogue, so it is the table's own order rather than a second list.
pub(super) static CATALOGUE: &[SeededWorkload] = &[
    SeededWorkload {
        // AWS publishes the Microsoft Active Directory entry of its catalogue under
        // this name; "Microsoft Active Directory" is the display name beside it.
        name: "MicrosoftActiveDirectory",
        display_name: "Microsoft Active Directory",
        description: "AWS Launch Wizard for Active Directory guides you through sizing, \
                      configuration, and deployment of Microsoft Active Directory (AD) \
                      workloads on EC2.",
        documentation_url: Some(
            "https://docs.aws.amazon.com/launchwizard/latest/userguide/\
             launch-wizard-active-directory-landing.html",
        ),
        owner_display_name: Some(LAUNCH_WIZARD_OWNER),
        // The first entry is the version the catalogue publishes this entry at (recorded,
        // like the pattern names and text below); the entries behind it are this entry's
        // own history in the emulator, so its version listing has versions to tell apart.
        versions: &["1.0.0", "0.9.1", "0.9.0"],
        // The patterns of this entry are the DIRECTORY TYPE each one deploys — an AWS
        // Directory Service managed directory, domain controllers the caller administers,
        // or an extension of a directory the caller runs on premises — crossed with the
        // NETWORK it deploys into: one the deployment creates, or one the caller already
        // has. Both dimensions are in each published pattern name, because the pattern is
        // how a client selects the topology it needs.
        //
        // Each row's display name and description below are the text the Active Directory
        // entry of AWS's catalogue is published with, as the recorded listing of this
        // entry carries it — verbatim, including AWS's own whitespace. The text says what
        // the pattern deploys and whether it builds the network it deploys into; it is
        // never composed out of the pattern's display name or its workload's.
        patterns: &[
            SeededPattern {
                name: "adAwsManagedExistingVpc",
                display_name: "AWS Managed Microsoft AD - existing VPC",
                description: "Deploys AD DS with AWS Directory Service into existing AWS \
                              infrastructure.",
                network: PatternNetwork::ExistingVpc,
                own_fields: aws_managed_ad_fields,
                own_required: AWS_MANAGED_AD_REQUIRED,
            },
            SeededPattern {
                name: "adAwsManagedNewVpc",
                display_name: "AWS Managed Microsoft AD - new VPC",
                description: "Builds a new AWS environment (VPC and other components), \
                              deploys  AD DS with AWS Directory Service into this new \
                              VPC.",
                network: PatternNetwork::NewVpc,
                own_fields: aws_managed_ad_new_network_fields,
                own_required: AWS_MANAGED_AD_NEW_NETWORK_REQUIRED,
            },
            SeededPattern {
                name: "adOnPremiseExistingVpc",
                display_name: "Extend on-premises AD - existing VPC",
                description: "Deploys two Windows EC2 instances into existing AWS \
                              infrastructure.",
                network: PatternNetwork::ExistingVpc,
                own_fields: ad_extension_fields,
                own_required: AD_EXTENSION_REQUIRED,
            },
            SeededPattern {
                name: "adOnPremiseNewVpc",
                display_name: "Extend on-premises AD - new VPC",
                description: "Builds a new AWS environment (VPC and other components), \
                              deploys two Windows EC2 instances into this new VPC.",
                network: PatternNetwork::NewVpc,
                own_fields: ad_extension_new_network_fields,
                own_required: AD_EXTENSION_NEW_NETWORK_REQUIRED,
            },
            SeededPattern {
                name: "adSelfManagedExistingVpc",
                display_name: "Self-managed AD - existing VPC",
                description: "Deploys AD DS into existing AWS infrastructure.",
                network: PatternNetwork::ExistingVpc,
                own_fields: self_managed_ad_fields,
                own_required: SELF_MANAGED_AD_REQUIRED,
            },
            SeededPattern {
                name: "adSelfManagedNewVpc",
                display_name: "Self-managed AD - new VPC",
                description: "Builds a new AWS environment (VPC and other components), \
                              and deploys AD DS into this new VPC.",
                network: PatternNetwork::NewVpc,
                own_fields: self_managed_ad_new_network_fields,
                own_required: SELF_MANAGED_AD_NEW_NETWORK_REQUIRED,
            },
        ],
    },
    SeededWorkload {
        name: SOLUTION_WORKLOAD,
        display_name: "Dynamic Image Transformation for Amazon CloudFront",
        description: "Dynamic Image Transformation for Amazon CloudFront is a solution to \
                      provide dynamic image handling to help you maintain high-quality \
                      images on your websites.",
        documentation_url: Some(
            "https://docs.aws.amazon.com/solutions/latest/\
             dynamic-image-transformation-for-amazon-cloudfront/solution-overview.html",
        ),
        owner_display_name: Some(SOLUTION_OWNER),
        // A solution entry is published at the SOLUTION's version, not at the Launch
        // Wizard catalogue's, which is why its line looks nothing like an application
        // entry's; the newest is the version this entry publishes (recorded) and the two
        // behind it are the emulator's line for it.
        versions: &["8.1.1", "8.0.0", "7.0.0"],
        patterns: &[
            SeededPattern {
                // The two architectures this solution publishes are an Amazon ECS one and
                // an AWS Lambda one, each under the pattern name, the display name and the
                // description the solution publishes it as: the published sentence names
                // the architecture the pattern deploys and the solution it deploys it for,
                // and is carried as published rather than restated here.
                name: "ecs-deployment",
                display_name: "ECS architecture deployment",
                description: "ECS Architecture deployment for Dynamic Image \
                              Transformation for Amazon CloudFront.",
                // A task runs on compute the cluster manages, so this pattern launches
                // no EC2 instance of the caller's own.
                network: PatternNetwork::NoInstances,
                own_fields: solution_ecs_fields,
                own_required: SOLUTION_ECS_REQUIRED,
            },
            SeededPattern {
                name: "lambda-deployment",
                display_name: "Lambda architecture deployment",
                description: "Lambda Architecture deployment for Dynamic Image \
                              Transformation for Amazon CloudFront.",
                network: PatternNetwork::NoInstances,
                own_fields: solution_lambda_fields,
                own_required: SOLUTION_LAMBDA_REQUIRED,
            },
        ],
    },
    SeededWorkload {
        name: "SAP",
        display_name: "SAP",
        description: "AWS Launch Wizard for SAP is a service that guides you through the \
                      sizing, configuration, and deployment of SAP applications on AWS.",
        // The page of the Launch Wizard user guide this entry is published with
        // (recorded, like the version line and the pattern names below). The guide's
        // page names follow no one convention across its applications — this entry's is
        // `launch-wizard-sap`, the Active Directory entry's
        // `launch-wizard-active-directory-landing` — so a row's document is the address
        // published WITH that entry and never a slug built from another row's.
        documentation_url: Some(
            "https://docs.aws.amazon.com/launchwizard/latest/userguide/\
             launch-wizard-sap.html",
        ),
        // This entry publishes NO owner: the owner is per-entry catalogue metadata and
        // the catalogue names one for some entries only, so this row states none and the
        // member is reported by being left out rather than filled in with the name of the
        // team that publishes the entries that do carry one.
        owner_display_name: None,
        // The first entry is the version Launch Wizard's own catalogue publishes for its
        // SAP deployment patterns (recorded, like the pattern names and text below); the
        // entries behind it are this entry's own history in the emulator.
        versions: &["1.0.27", "1.0.1", "1.0.0"],
        // The patterns of this entry are the SAP application each one deploys — an SAP
        // HANA database, an SAP NetWeaver stack on SAP HANA, an SAP NetWeaver stack on SAP
        // ASE — crossed with the deployment model it deploys it under: a scale-up single
        // instance, a distributed set of instances, or a highly available pair across two
        // Availability Zones. The SET of patterns is the one AWS publishes for this
        // entry's version, in the order the listing reports them, and each row's display
        // name and description are the text that pattern is published with: the SAP
        // entry's NetWeaver patterns are published in the vocabulary of an SAP deployment
        // model (an ASCS/PAS server, database servers, application servers) and its
        // database patterns in that of a HANA architecture, so the text of one is never
        // composed out of the other's.
        patterns: &[
            SeededPattern {
                name: "SapHanaHA",
                display_name: "SAP HANA database cross AZ high availability deployment",
                description: "Deploy SAP HANA with high availability configured across \
                              two Availability Zones.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sap_hana_ha_fields,
                own_required: SAP_HANA_HA_REQUIRED,
            },
            SeededPattern {
                // AWS publishes the scale-out SAP HANA pattern under this name (the
                // multi-instance pattern of its SAP catalogue entry), beside the
                // high-availability and single-instance ones.
                name: "SapHanaMulti",
                display_name: "SAP HANA database multiple instances deployment",
                description: "Deploy SAP HANA in a multi-node, scale-out architecture.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sap_hana_multi_node_fields,
                own_required: SAP_HANA_MULTI_NODE_REQUIRED,
            },
            SeededPattern {
                name: "SapHanaSingle",
                display_name: "SAP HANA database single instance deployment",
                description: "Deploy SAP HANA in a single-node, scale-up architecture.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sap_hana_single_fields,
                own_required: SAP_HANA_SINGLE_REQUIRED,
            },
            SeededPattern {
                // AWS publishes the DISTRIBUTED SAP NetWeaver on SAP ASE pattern here,
                // beside the single-instance one below — the multiple-instances deployment
                // model of that application. Its display name and description are the
                // published catalogue text for this pattern, including AWS's own
                // capitalisation of the application name in the display name.
                name: "SapNWOnAseMulti",
                display_name: "SAP Netweaver on SAP ASE database multiple instances \
                               deployment",
                description: "Deploy an SAP NetWeaver system in a distributed deployment \
                              model, which includes an ASCS/PAS server, single/multiple \
                              SAP ASE servers running SAP ASE databases, and multiple \
                              application servers.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sap_nw_on_ase_multi_fields,
                own_required: SAP_NW_ON_ASE_MULTI_REQUIRED,
            },
            SeededPattern {
                name: "SapNWOnAseSingle",
                display_name: "SAP NetWeaver on SAP ASE database single instance \
                               deployment",
                description: "Deploy an SAP application on the same Amazon EC2 instance \
                              as your SAP ASE Database.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sap_nw_on_ase_single_fields,
                own_required: SAP_NW_SINGLE_REQUIRED,
            },
            SeededPattern {
                // A NetWeaver-on-HANA row is published as a NetWeaver SYSTEM on SAP HANA —
                // the application the pattern deploys — where a row that deploys the
                // database alone is published as an SAP HANA database, so the noun is read
                // off each row rather than shared across the entry.
                name: "SapNWOnHanaHA",
                display_name: "SAP NetWeaver on SAP HANA system cross AZ high \
                               availability deployment",
                description: "Deploy an SAP NetWeaver system for ASCS/ERS and AAS \
                              servers, and SAP HANA databases across two Availability \
                              Zones.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sap_nw_on_hana_ha_fields,
                own_required: SAP_NW_ON_HANA_HA_REQUIRED,
            },
            SeededPattern {
                name: "SapNWOnHanaMulti",
                display_name: "SAP NetWeaver on SAP HANA system multiple instances \
                               deployment",
                description: "Deploy an SAP NetWeaver system in a distributed deployment \
                              model, which includes an ASCS/PAS server, single/multiple \
                              SAP HANA servers running SAP HANA databases, and multiple \
                              application servers.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sap_nw_on_hana_multi_fields,
                own_required: SAP_NW_ON_HANA_MULTI_REQUIRED,
            },
            SeededPattern {
                // The published sentence of this row names what it deploys an "SAP
                // NetWeaver system", the noun its HANA siblings above use, and names the
                // database in lower case — which is how the catalogue publishes it, and
                // not byte-identical to the sibling ASE single-instance row's sentence.
                name: "SapNWOnHanaSingle",
                display_name: "SAP NetWeaver on SAP HANA system single instance \
                               deployment",
                description: "Deploy an SAP NetWeaver system on the same Amazon EC2 \
                              instance as your SAP HANA database.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sap_nw_on_hana_single_fields,
                own_required: SAP_NW_SINGLE_REQUIRED,
            },
        ],
    },
    SeededWorkload {
        name: LOAD_TESTING_WORKLOAD,
        display_name: "Distributed Load Testing on AWS",
        description: "Distributed Load Testing on AWS automates performance testing by \
                      simulating hundreds to millions of users across AWS Regions. It \
                      helps you identify scaling, performance, and stress issues \
                      throughout your application lifecycle. You can also legitimately \
                      use it to simulate attacks on your infrastructure with bad \
                      requests.",
        documentation_url: Some(
            "https://docs.aws.amazon.com/solutions/latest/\
             distributed-load-testing-on-aws/solution-overview.html",
        ),
        owner_display_name: Some(SOLUTION_OWNER),
        // The solution's own version line, like the image-transformation row's: the
        // newest is the version this entry publishes (recorded).
        versions: &["4.3.0", "4.2.0", "4.0.0"],
        // The architectures this solution publishes differ in how the load-testing console
        // is reached — behind an Application Load Balancer, behind Amazon CloudFront, or
        // not at all for a deployment driven through the API alone — each under the
        // pattern name and display name the solution publishes it as. Each description is
        // the text published for that architecture: it says what the architecture deploys
        // and what it suits, and is never a restatement of the pattern's display name or
        // of its entry's.
        patterns: &[
            SeededPattern {
                name: "ALB-ECS",
                display_name: "Distributed Load Testing - ALB Deployed Web Console (ECS)",
                description: "Deploys the load testing infrastructure behind an \
                              Application Load Balancer with ECS-hosted web console, \
                              suitable for environments requiring private network access \
                              without CloudFront.",
                network: PatternNetwork::NoInstances,
                own_fields: load_test_existing_network_fields,
                own_required: LOAD_TEST_EXISTING_NETWORK_REQUIRED,
            },
            SeededPattern {
                name: "Default",
                display_name: "Distributed Load Testing - CloudFront Deployed Web Console",
                description: "Deploys a fully serverless load testing infrastructure \
                              using Fargate containers for JMeter, K6, and Locust test \
                              frameworks and executes tests across AWS regions to \
                              simulate millions of users.",
                network: PatternNetwork::NoInstances,
                own_fields: load_test_fargate_fields,
                own_required: LOAD_TEST_FARGATE_REQUIRED,
            },
            SeededPattern {
                // The architecture that deploys no console at all is published with the
                // qualifier that says so in its display name, and its description names
                // what a deployment without a console suits.
                name: "Headless",
                display_name: "Distributed Load Testing - Headless (API Only)",
                description: "Deploys only the load testing backend infrastructure \
                              without a web console, ideal for API-driven, CI/CD pipeline \
                              integrations, or self-hosted web console deployments.",
                network: PatternNetwork::NoInstances,
                own_fields: load_test_headless_fields,
                own_required: LOAD_TEST_HEADLESS_REQUIRED,
            },
        ],
    },
    SeededWorkload {
        // AWS publishes the Microsoft SQL Server entry of its catalogue under this name;
        // "MS SQL Server" is the display name beside it, and the entry's own description
        // names the deployment models it offers.
        name: SQL_SERVER_WORKLOAD,
        display_name: "MS SQL Server",
        description: "AWS Launch Wizard for MS SQL Server guides you through sizing, \
                      configuration, and deployment of SQL workloads with options for \
                      Windows Server Failover Clustering (WSFC) and SQL Server Always On \
                      Availability Groups on EC2.",
        // The page of the Launch Wizard user guide published for this entry. The guide's
        // page names follow no one convention across its applications (see the SAP row),
        // so this row's address is the page published for the SQL Server application
        // rather than a slug built from another row's or from this entry's name.
        documentation_url: Some(
            "https://docs.aws.amazon.com/launchwizard/latest/userguide/\
             launch-wizard-sql.html",
        ),
        // This entry publishes NO owner, like the SAP row above: an owner is per-entry
        // catalogue metadata and the catalogue names one for some entries only, so the
        // member is reported by being left out.
        owner_display_name: None,
        // The first entry is the version the catalogue publishes this entry's deployment
        // patterns at (recorded); the entries behind it are this entry's own history in
        // the emulator.
        versions: &["1.0.30", "1.0.1", "1.0.0"],
        // The patterns of this entry are the SQL Server deployment models it publishes:
        // an Always On availability group across zones on Windows and on each Linux
        // distribution SQL Server is supported on, a failover cluster instance on each
        // shared file system it supports, and the single-instance deployments — the
        // production one and the non-production Developer Edition one — the dimensions a
        // client selects between, each named as the catalogue publishes it. Each row's
        // display name and description are this entry's published text, which states what
        // the deployment builds (the network included, where that is optional) in the SQL
        // Server vocabulary of availability groups and failover clustering.
        patterns: &[
            SeededPattern {
                name: "SQLHAAlwaysOn",
                display_name: "SQL Server - Always On (AG) - Windows",
                description: "Builds a new AWS environment including VPC and other \
                              infrastructure components (optional), and then deploys SQL \
                              Server Always On Availability Groups (AG) across multiple \
                              Availability Zones on Windows instances.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sql_server_always_on_fields,
                own_required: SQL_SERVER_ALWAYS_ON_REQUIRED,
            },
            SeededPattern {
                name: "SQLHAFCIONTAP",
                display_name: "SQL Server - FCI - FSx ONTAP",
                description: "Builds a new AWS environment including VPC and other \
                              infrastructure components (optional), and then deploys SQL \
                              Server using Windows Server Failover Clustering (WSFC) \
                              with FSx ONTAP storage options.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sql_server_shared_storage_fields,
                own_required: SQL_SERVER_SHARED_STORAGE_REQUIRED,
            },
            SeededPattern {
                // A Linux row is published under the DISTRIBUTION it deploys on, named as
                // the catalogue names it, and its description states the cluster manager
                // the availability group is formed with on Linux.
                name: "SQLHALinux",
                display_name: "SQL Server - Always On (AG) - Ubuntu",
                description: "Builds a new AWS environment including VPC and other \
                              infrastructure components (optional), and then deploys SQL \
                              Server Always On Availability Groups (AG) and Pacemaker \
                              across multiple Availability Zones on Ubuntu instances.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sql_server_ubuntu_fields,
                own_required: SQL_SERVER_UBUNTU_REQUIRED,
            },
            SeededPattern {
                name: "SQLHALinuxRhel",
                display_name: "SQL Server - Always On (AG) - RHEL",
                description: "Builds a new AWS environment including VPC and other \
                              infrastructure components (optional), and then deploys SQL \
                              Server Always On Availability Groups (AG) and Pacemaker \
                              across multiple Availability Zones on RHEL instances.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sql_server_rhel_fields,
                own_required: SQL_SERVER_RHEL_REQUIRED,
            },
            SeededPattern {
                // The second failover-cluster-instance row: the same deployment model as
                // the ONTAP row above, on the other shared file system the catalogue
                // publishes it for, which is what this row's name and display text say.
                name: "SQLHAWindowsFCI",
                display_name: "SQL Server - FCI - FSx Windows",
                description: "Builds a new AWS environment including VPC and other \
                              infrastructure components (optional), and then deploys SQL \
                              Server using Windows Server Failover Clustering (WSFC) \
                              with FSx Windows storage options.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sql_server_fsx_windows_fields,
                own_required: SQL_SERVER_FSX_WINDOWS_REQUIRED,
            },
            SeededPattern {
                // The single-instance rows: the entry publishes a deployment on ONE
                // instance beside its multi-zone ones, under the operating system it
                // installs on and, for the non-production row, under the edition it
                // installs.
                name: "SQLLinuxSingleNode",
                display_name: "SQL Server - Single Node - Linux",
                description: "Builds a new AWS environment including VPC and other \
                              infrastructure components (optional), and then deploys SQL \
                              Server Always On Availability Groups (AG) on a single Linux \
                              instance.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sql_server_linux_single_node_fields,
                own_required: SQL_SERVER_LINUX_SINGLE_NODE_REQUIRED,
            },
            SeededPattern {
                name: "SQLWindowsDeveloperEditionSingleNode",
                display_name: "SQL Server Developer Edition - Single Node - Windows",
                description: "Builds a new AWS non-production environment including VPC \
                              and other infrastructure components (optional), and then \
                              deploys SQL Server Developer Edition on a single Windows \
                              instance.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sql_server_single_node_fields,
                own_required: SQL_SERVER_DEVELOPER_SINGLE_NODE_REQUIRED,
            },
            SeededPattern {
                name: "SQLWindowsSingleNode",
                display_name: "SQL Server - Single Node - Windows",
                description: "Builds a new AWS environment including VPC and other \
                              infrastructure components (optional), and then deploys SQL \
                              Server Always On Availability Groups (AG) on a single \
                              Windows instance.",
                network: PatternNetwork::ExistingVpc,
                own_fields: sql_server_windows_single_node_fields,
                own_required: SQL_SERVER_WINDOWS_SINGLE_NODE_REQUIRED,
            },
        ],
    },
    SeededWorkload {
        // AWS publishes the Remote Desktop Gateway entry of its catalogue under this
        // abbreviation; "Remote Desktop Gateway" is the display name beside it. It is a
        // published Launch Wizard workload like the Active Directory entry above, so it
        // is seeded like one: a name the catalogue publishes must resolve here instead of
        // being refused as a workload that does not exist.
        name: RDGW_WORKLOAD,
        display_name: "Remote Desktop Gateway",
        // The sentence the catalogue publishes for this entry says what the component
        // deploys and why it is deployed — the protocol the gateway carries remote
        // sessions over and what that spares the instances behind it — rather than
        // restating the guided-deployment formula the entries whose published description
        // IS that formula carry.
        description: "AWS Launch Wizard Remote Desktop Gateway (RDGW) uses the Remote \
                      Desktop Protocol (RDP) over HTTPS to establish a secure, encrypted \
                      connection between remote users and EC2 instances running Microsoft \
                      Windows, without a virtual private network (VPN). RDP connections \
                      that use an RDGW help reduce the attack surface on your \
                      Windows-based instances while providing a remote administration \
                      solution for administrators.",
        // The page of the Launch Wizard user guide published for this entry, like the SAP
        // and SQL Server rows': the guide's page names follow no one convention across
        // its applications, so this address is the one published WITH this entry rather
        // than a slug built from the entry's name or from another row's page.
        documentation_url: Some(
            "https://docs.aws.amazon.com/launchwizard/latest/userguide/\
             launch-wizard-remote-desktop-gateway.html",
        ),
        owner_display_name: Some(LAUNCH_WIZARD_OWNER),
        // The first entry is the version the catalogue publishes this entry's deployment
        // patterns at (recorded); the entries behind it are this entry's own history in
        // the emulator.
        versions: &["1.1.0", "1.0.1", "1.0.0"],
        // This entry's patterns differ along ONE dimension, the network the gateway hosts
        // are deployed into — one the deployment creates, or one the caller already has —
        // so each is published under the display name of that network alone, and the
        // description published for the existing-network pattern says nothing at all. A
        // row's text is what the catalogue publishes for it, so a row the catalogue
        // publishes blank text for carries that blank rather than prose composed here out
        // of its display name.
        patterns: &[
            SeededPattern {
                name: "RDGWExistingVpc",
                display_name: "Existing VPC",
                description: " ",
                network: PatternNetwork::ExistingVpc,
                own_fields: two_zone_fields,
                own_required: RDGW_REQUIRED,
            },
            SeededPattern {
                name: "RDGWNewVpc",
                display_name: "New VPC",
                description: "Builds a new AWS environment (VPC and other components), \
                              and deploys Remote Desktop Gateway.",
                network: PatternNetwork::NewVpc,
                own_fields: two_zone_new_network_fields,
                own_required: RDGW_NEW_NETWORK_REQUIRED,
            },
        ],
    },
    SeededWorkload {
        // The DeepRacer solution entry, published under its solution id like the other
        // solutions Launch Wizard deploys as workloads of their own
        // ([`DEEP_RACER_WORKLOAD`]): a name the catalogue publishes resolves here instead
        // of being refused as a workload that does not exist.
        name: DEEP_RACER_WORKLOAD,
        display_name: "DeepRacer on AWS",
        description: DEEP_RACER_WORKLOAD_DESCRIPTION,
        // The solution's own implementation guide, published WITH this entry: the guides
        // of the solutions follow no one page-name convention, and this one is addressed
        // at the guide itself rather than at a page inside it — so the address is the one
        // published for this entry rather than a page composed out of another row's.
        documentation_url: Some("https://docs.aws.amazon.com/solutions/latest/deepracer-on-aws/"),
        owner_display_name: Some(SOLUTION_OWNER),
        // The solution's own version line, like the other solution rows': the newest is
        // the version this entry publishes (recorded), the entries behind it are this
        // entry's own history in the emulator.
        versions: &["1.3.1", "1.3.0", "1.2.0"],
        // This solution publishes ONE architecture, under the pattern name, display name
        // and description the catalogue publishes it with — the entry's own sentence with
        // the publisher's trailing space ([`DEEP_RACER_PATTERN_DESCRIPTION`]).
        patterns: &[SeededPattern {
            name: "Default",
            display_name: "DeepRacer on AWS",
            description: DEEP_RACER_PATTERN_DESCRIPTION,
            network: PatternNetwork::NoInstances,
            own_fields: deep_racer_fields,
            own_required: DEEP_RACER_REQUIRED,
        }],
    },
];

/// The workload catalogue the emulator seeds at first touch: one [`Workload`] per row of
/// [`CATALOGUE`], keyed by its `workloadName`, with its deployment patterns keyed by
/// `deploymentPatternName`.
///
/// Every value a catalogue view reports is read off the row it is built from — the entry's
/// own display text, its own version line and each pattern's own text and schema — so no
/// reported value is derived from another entry's name.
pub(super) fn seeded_workloads() -> BTreeMap<String, Workload> {
    CATALOGUE
        .iter()
        .enumerate()
        .map(|(publication_rank, workload)| {
            let workload_name = workload.name;
            // The version this entry is published AT: the newest of its own line, which
            // every one of its patterns reports as both version members. A row with no
            // version line publishes no version at all, which is a catalogue bug rather
            // than an entry — caught in the test build like a required name no pattern
            // publishes (see `mark_required`).
            debug_assert!(
                !workload.versions.is_empty(),
                "every catalogue entry must publish at least one version"
            );
            let current_version = workload.versions.first().copied().unwrap_or_default();
            let patterns = workload
                .patterns
                .iter()
                .map(|pattern| {
                    (
                        pattern.name.to_string(),
                        DeploymentPattern {
                            workload_name: workload_name.to_string(),
                            pattern_name: pattern.name.to_string(),
                            display_name: pattern.display_name.to_string(),
                            description: pattern.description.to_string(),
                            status: PATTERN_ACTIVE.to_string(),
                            status_message: None,
                            workload_version_name: current_version.to_string(),
                            versions: seeded_pattern_versions(
                                workload.versions,
                                pattern.description,
                            ),
                            specifications: seeded_specification_fields(workload_name, pattern),
                        },
                    )
                })
                .collect();
            (
                workload_name.to_string(),
                Workload {
                    workload_name: workload_name.to_string(),
                    display_name: workload.display_name.to_string(),
                    description: workload.description.to_string(),
                    status: WORKLOAD_ACTIVE.to_string(),
                    // The document this entry publishes, read off its row. The icon it
                    // publishes is addressed on this emulator's own endpoint and so is
                    // not seeded as text at all: see `state::workload_icons`.
                    documentation_url: workload.documentation_url.map(str::to_string),
                    owner_display_name: workload.owner_display_name.map(str::to_string),
                    publication_rank,
                    patterns,
                },
            )
        })
        .collect()
}

/// The versions the catalogue publishes for one seeded deployment pattern, newest first:
/// one per entry of its workload's version line ([`catalogue_pattern_versions`]), which is
/// handed in rather than read from a value every entry shares.
///
/// A version's description is DERIVED from the pattern's own description and the
/// version's name, so it says what that version of that pattern deploys without
/// inventing per-version release notes this emulator does not have.
pub(super) fn seeded_pattern_versions(
    versions: &[&'static str],
    pattern_description: &str,
) -> Vec<PatternVersion> {
    versions
        .iter()
        .map(|version_name| PatternVersion {
            version_name: (*version_name).to_string(),
            description: format!(
                "Version {version_name} of this deployment pattern. {pattern_description}"
            ),
            // What the catalogue publishes about the version's OPTIONAL capabilities,
            // carried on the version itself (see
            // [`pattern_version_capabilities::published_capabilities`]).
            capabilities: pattern_version_capabilities::published_capabilities(),
        })
        .collect()
}
