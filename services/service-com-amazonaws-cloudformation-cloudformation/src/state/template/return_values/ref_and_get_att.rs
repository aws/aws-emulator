// SPDX-License-Identifier: CC0-1.0

//! The per-type table of what `Ref` returns for a resource and what `Fn::GetAtt` reads off
//! it — one concern of [`super`], split out so each file stays readable.

use super::*;

/// The rest of the Amazon Bedrock AgentCore estate's rows, carried in a file of their own so
/// that family's rows live together and this one stays inside the line bound this project
/// holds a file to.
mod agentcore_estate;
/// The small readers the table's own rows share: a family's attribute rows, an ARN path and
/// the fallback a declared value is read with. Carried in a file of their own so this one
/// stays inside the line bound this project holds a file to.
mod attribute_helpers;
use attribute_helpers::*;
/// The values the two Amazon Kinesis Data Streams rows of this table publish, carried in a file
/// of their own for the same reason.
mod value_helpers;
use value_helpers::*;
/// The four Amazon EC2 TRANSIT GATEWAY rows, carried in a file of their own so that family's
/// rows live together and this one stays inside the line bound this project holds a file to.
mod transit_gateway;
/// The three Amazon VPC IPAM rows, carried in a file of their own for the same reason.
mod ipam;
/// The Amazon EC2 ENCLAVE CERTIFICATE IAM ROLE ASSOCIATION row, carried in a file of its own
/// for the same reason.
mod enclave_certificate_associations;
/// The two Amazon IVS Chat rows — the chat room and the logging configuration — carried in a
/// file of their own for the same reason.
mod ivschat_resources;
/// The five Clean Rooms / Clean Rooms ML ESTATE rows — the collaboration, the membership, the
/// training dataset, the configured model algorithm and its association — carried in a file of
/// their own for the same reason.
mod cleanrooms_estate_rows;
/// The four Clean Rooms COLLABORATION-CONTENT rows — the configured table, its association, the
/// analysis template and the privacy budget template — carried in a file of their own for the
/// same reason.
mod cleanrooms_tables;
/// The five Amazon IVS real-time (stages) rows, carried in a file of their own for the same
/// reason.
mod ivs_realtime;
/// The five Amazon IVS LOW-LATENCY streaming rows — the channel, its stream key, the playback
/// key pair, the recording configuration and the playback restriction policy — carried in a
/// file of their own for the same reason.
mod ivs_resources;
/// The three NAMED AWS Elemental MediaPackage v2 rows, carried in a file of their own for the
/// same reason.
mod mediapackagev2_rows;
/// The four Amazon AppStream 2.0 APPLICATION-and-IDENTITY estate rows that publish a
/// read-only value — the app block, the application, the entitlement and the user — carried in
/// a file of their own for the same reason.
mod appstream_estate;
/// The three Amazon CloudFront EDGE-ENTITY rows — the connection function, the connection
/// group and the VPC origin — carried in a file of their own for the same reason.
mod cloudfront_edge_rows;
/// The six Amazon GameLift Servers game-hosting ESTATE rows, carried in a file of their own
/// for the same reason.
mod gamelift_estate;
/// The account's own ARC Zonal Shift notification-status row, carried in a file of its own
/// for the same reason.
mod arc_zonal_shift;
/// The ARC Region Switch plan row, carried in a file of its own for the same reason.
mod arc_region_switch;
/// The two AWS CodeConnections rows — the connection and the host — carried in a file of their
/// own for the same reason.
mod codeconnections;
/// The AWS Auto Scaling scaling-plan row, carried in a file of its own for the same reason.
mod autoscaling_plans;
/// The Amazon SageMaker AI family's rows — the five types that control plane holds the
/// resources of, and the three STUDIO types — carried in a file of their own for the same
/// reason.
mod sagemaker_identities;
/// The account's own Amazon SES Virtual Deliverability Manager configuration row, carried in a
/// file of its own for the same reason.
mod ses_v2_resources;
/// The four Amazon Bedrock Agent AUTHORING rows — the prompt, its version, a flow's version and
/// a flow's alias — carried in a file of their own for the same reason.
mod bedrock_authoring;
/// The rest of the Amazon Bedrock ESTATE's rows — the guardrail, the flow, the knowledge base and
/// its data source, the session, the application inference profile and the three Amazon Bedrock
/// Data Automation resources — carried in a file of their own for the same reason.
mod bedrock_estate;
/// The seven AWS Batch rows — the compute environment, the job queue, the job definition
/// revision, the service environment, the scheduling policy, the consumable resource and the
/// quota share — carried in a file of their own for the same reason.
mod batch_identities;
/// The four AWS Backup rows beyond the vault, the plan and the selection this table carries —
/// the logically air-gapped vault, the audit report plan, the restore testing plan and the
/// tiering configuration — carried in a file of their own for the same reason.
mod backup_estate;
/// The five AWS Network Manager OBJECT rows — the global network and the site, device, link and
/// connection inside one — carried in a file of their own for the same reason.
mod network_manager;
/// The four AWS Transfer Family rows beside the server's, carried in a file of their own for
/// the same reason.
mod transfer_identities;
/// The three Amazon Managed Service for Prometheus rows that publish an ARN — the workspace,
/// the anomaly detector and the rule groups namespace — carried in a file of their own for the
/// same reason.
mod aps_resources;
/// The five AWS Resilience Hub V2 rows — the policy, the service, one function of such a
/// service, the system and one user journey of such a system — carried in a file of their own
/// for the same reason.
mod resiliencehubv2;
/// The four Amazon DataZone rows — the governance domain and the project, environment profile
/// and project profile a domain holds — carried in a file of their own for the same reason.
mod datazone;
/// The five AWS HealthOmics storage and workflow rows — the reference store, the sequence store,
/// the run cache, the workflow and one version of such a workflow — carried in a file of their own
/// for the same reason.
mod omics_resources;
/// The Amazon EMR Serverless APPLICATION row, carried in a file of its own for the same reason.
mod emr_serverless;
/// The three Security Hub V2 rows — the subscription, the aggregator and the automation rule
/// — carried in a file of their own for the same reason.
mod securityhub_v2_rows;
/// The four AWS Global Accelerator rows — the accelerator, one of its listeners, one of that
/// listener's endpoint groups and a cross-account attachment — carried in a file of their own
/// for the same reason.
mod global_accelerator_rows;
/// The four Amazon Transcribe CUSTOM-INPUT rows — the custom vocabulary, the medical custom
/// vocabulary, the vocabulary filter and the Call Analytics category — carried in a file of
/// their own for the same reason.
mod transcribe;
/// Amazon Translate's two rows — the parallel data resource and the custom terminology —
/// carried in a file of their own for the same reason.
mod translate;
/// The three Amazon Web Services Resource Explorer rows — the Region's index, one view of it
/// and the Region's default-view association — carried in a file of their own for the same
/// reason.
mod resource_explorer;
/// The three AWS License Manager rows — the license configuration, the license and the grant —
/// carried in a file of their own for the same reason.
mod license_manager;
/// The four API Portal rows — the product, one page of it, the portal that publishes the
/// products it includes and the sharing policy put on a product — carried in a file of their own
/// for the same reason.
mod apiportal;
/// The `AWS::IoT::Stream` row, carried in a file of its own for the same reason.
mod iot_streams;
/// The per-type TABLE itself — the one `match` the rows above are reached from — carried in a
/// file of its own for the same reason, and re-exported so this module stays the one path every
/// caller of it uses.
mod rows;
pub(crate) use rows::*;

// The names of the AWS Backup types those rows are for, which live beside the arms that
// provision them, so this catalogue and those arms cannot name the same type differently.
use crate::state::provisioner::backup_resources as backup;
// The AWS Backup LEGAL HOLD's own name, which lives beside the arms that provision it, for the
// same reason.
use crate::state::provisioner::backup_legal_holds as legal_holds;

use crate::state::provisioner::agentcore_estate_resource_of;
// The Amazon Bedrock AgentCore GATEWAY TARGET's property and attribute names, which live
// beside the arms that provision that type, so this catalogue and those arms cannot name the
// same member differently.
use crate::state::provisioner::bedrock_agentcore_gateways as agentcore_targets;
// The Amazon DocumentDB types' own names and the port their engine listens on, which live
// beside the arms that provision those types, so this catalogue and those arms cannot name
// the same thing differently.
use crate::state::provisioner::docdb_resources;
// The AWS Elemental MediaPackage v2 family's signing name, the properties that address one of
// its resources and the segments its hierarchy nests them under, which live beside the arms
// that provision those types, so this catalogue and those arms cannot name the same thing
// differently.
use crate::state::provisioner::mediapackagev2_resources as mediapackagev2;
// The Amazon Neptune relational types' own names, the property their cluster states its port
// in and the attributes it publishes, which live beside the arms that provision those types,
// so this catalogue and those arms cannot name the same thing differently.
use crate::state::provisioner::neptune_relational;
// The Amazon SageMaker AI family's ARN builder and the resource segments its ARNs carry,
// which live beside the arms that provision those types, so the identity this catalogue
// computes for one of them and the one those arms address it by cannot be built differently.
use crate::state::provisioner::sagemaker_resources as sagemaker;
// AWS Resource Access Manager's own type names, ARN forms and permission defaults, which live
// beside the arms that provision those types, so the identity this catalogue computes for one
// of them and the one those arms address it by cannot be built differently.
use crate::state::provisioner::ram_resource_sharing as ram;
// The Amazon Connect Cases types' own names, ARN forms, addressing properties and published
// attributes, which live beside the arms that provision those types, so the identity this
// catalogue computes for one of them and the one those arms address it by cannot be built
// differently.
use crate::state::provisioner::cases_resources as cases;
// AWS Network Manager's own type names and the property every one of them names its global
// network by, which live beside the arms that provision those types, so the identity this
// catalogue computes for one of them and the one those arms address it by cannot be built
// differently.
use crate::state::provisioner::network_manager as networkmanager;
// The four AWS Transfer Family types' own names, identifier forms, ARN paths and published
// attributes, which live beside the arms that provision them.
use crate::state::provisioner::transfer_resources as transfer;
// The other Amazon S3 Control types' own names and the identity a POLICY on a Multi-Region
// Access Point publishes, which live beside the arms that provision them, so this catalogue and
// those arms cannot name the same thing differently.
use crate::state::provisioning::s3control_resources as s3control;
