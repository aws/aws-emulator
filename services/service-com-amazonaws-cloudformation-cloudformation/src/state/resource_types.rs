// SPDX-License-Identifier: CC0-1.0

//! Which resource TYPES a template may declare.
//!
//! ## The rule this module implements
//!
//! CloudFormation deploys only the resource types it KNOWS. A template whose `Resources`
//! section declares a type that is neither one of the resource types Amazon Web Services
//! publishes, nor a custom resource, nor an extension this account activated or
//! registered, is refused when the template is submitted — HTTP 400 with the wire error
//! code `ValidationError` and the recorded message `Template format error: Unrecognized
//! resource types: [<types>]` ([`unrecognized_message`]) — and nothing is created: the
//! stack never reaches `CREATE_IN_PROGRESS`, let alone `CREATE_COMPLETE`.
//!
//! That refusal is the whole point of the check. The dangerous direction for an emulator
//! is the permissive one: a template declaring a type that does not exist (a service's
//! resource CloudFormation has no resource type for at all, a misspelled type, a
//! third-party extension nobody activated) must not deploy here and then be refused in a
//! real account, and a stack that "succeeded" here must not report outputs for a resource
//! no service was ever asked to create.
//!
//! ## What the recognised set is
//!
//! Four disjoint cases, in the order [`is_recognized`] decides them:
//!
//! 1. **A type CloudFormation itself serves** — [`BUILT_IN_RESOURCE_TYPES`]: a type whose
//!    deployment calls no owning service at all, because CloudFormation is the service that
//!    owns it. Such a type is recognised without being registered or activated and without
//!    being published in the resource reference, so it is decided before the catalogue is
//!    consulted.
//! 2. **`AWS::<Namespace>::<Resource>`** — a resource type Amazon Web Services publishes,
//!    which is [`AWS_RESOURCE_TYPES`] below: the catalogue of type names, taken from the
//!    "AWS resource and property types reference" of the CloudFormation User Guide, which
//!    is where the set of types a template may declare is published (the service's Smithy
//!    model enumerates no resource types at all — `smithy_query(query="shape",
//!    shape="ResourceTypes")` is a list of plain `ResourceType` strings). A namespace a
//!    template spells here but that publishes no resource types — Amazon Simple Workflow
//!    Service creates its domains only through its own `RegisterDomain` API — simply has
//!    no entry, which is what makes every type under it unrecognised.
//! 3. **A custom resource** — `Custom::<Name>` ("Custom::*String*. The resource type name
//!    can be up to 60 characters and can include alphanumeric characters and these
//!    characters: `_@-`") or the generic `AWS::CloudFormation::CustomResource`. A custom
//!    resource names no registered type: it is backed by the `ServiceToken` its own
//!    properties carry, so CloudFormation accepts any such name.
//! 4. **Anything else** — `<Org>::<Service>::<Resource>`, a third-party public extension
//!    or a private one — is recognised only once this account's registry holds it, and no
//!    registry WRITER exists yet: `RegisterType`, `ActivateType` and
//!    `PublishType` are all still scaffold stubs with their own issues
//!    (`src/ops/register_type.rs`, `src/ops/activate_type.rs`), so nothing can put such an
//!    extension in [`super::registry`] and a template declaring one is refused. When those
//!    writers land, this is the one place that has to consult the stored registry.
//!
//! The catalogue is NOT the list of types this emulator deploys. A catalogued type with no
//! provisioner is still declared-only (see [`super::provisioning`]), and a catalogued type
//! whose published return values this emulator carries is in
//! [`super::template::IMPLEMENTED_RESOURCE_TYPES`] — a subset of this catalogue. What this
//! module answers is only whether a template may declare the type at all.
//!
//! ## Which operations are held to it
//!
//! The ones that submit a template for DEPLOYMENT: `CreateStack`, `UpdateStack` and
//! `CreateChangeSet`. `ValidateTemplate` is NOT one of them — its documented scope is the
//! body's form ("CloudFormation first checks if the template is valid JSON. If it isn't,
//! CloudFormation checks if the template is valid YAML. If both these checks fail,
//! CloudFormation returns a template validation error"), and a template declaring a type
//! CloudFormation does not recognise is still well-formed JSON or YAML.
//!
//! ## What is NOT held to the catalogue
//!
//! A template that declares a `Transform` this emulator does not process. "CloudFormation
//! processes the template fragments" a macro is given and validates the PROCESSED template,
//! so the types such a template spells may be a macro's input rather than what
//! CloudFormation ends up validating. The familiar case — `AWS::Serverless::*` under the
//! `AWS::Serverless-2016-10-31` transform — IS processed ([`super::sam`] expands it before
//! [`super::template`] reads a resource, so what reaches this catalogue is the concrete
//! types that expansion produced), but every other macro is still unexpanded and
//! [`super::template`] leaves a `Fn::Transform` unevaluated, so holding a transformed
//! template to this catalogue would refuse types the expansion would have produced. Such a
//! template is admitted, and its resources are recorded as declared.

use super::provisioner::appflow_connector_profiles::APPFLOW_CONNECTOR_PROFILE;
use super::provisioner::appflow_connectors::APPFLOW_CONNECTOR;
use super::provisioner::agent_registry_resources::{
    AGENT_REGISTRY_REGISTRY, AGENT_REGISTRY_REGISTRY_RECORD,
};
use super::provisioner::devops_agent_resources::{
    DEVOPSAGENT_AGENT_SPACE, DEVOPSAGENT_ASSOCIATION, DEVOPSAGENT_PRIVATE_CONNECTION,
};
use super::provisioner::apigatewayv2_managed_overrides::APIGATEWAYV2_MANAGED_OVERRIDES;
use super::provisioner::apigatewayv2_portal_products::APIGATEWAYV2_PORTAL_PRODUCT;
use super::provisioner::appflow_flows::APPFLOW_FLOW;
use super::provisioner::appintegrations_data_integrations::APPINTEGRATIONS_DATA_INTEGRATION;
use super::provisioner::appintegrations_resources::{
    APPINTEGRATIONS_APPLICATION, APPINTEGRATIONS_EVENT_INTEGRATION,
};
use super::provisioner::arc_zonal_shift::{
    ARC_ZONAL_SHIFT_AUTOSHIFT_OBSERVER_NOTIFICATION_STATUS,
    ARC_ZONAL_SHIFT_ZONAL_AUTOSHIFT_CONFIGURATION,
};
use super::provisioner::access_analyzer::{
    ACCESSANALYZER_ANALYZER, ACCESSANALYZER_ARCHIVE_RULE,
};
use super::provisioner::client_vpn::{
    EC2_CLIENT_VPN_AUTHORIZATION_RULE, EC2_CLIENT_VPN_ENDPOINT,
};
use super::provisioner::enclave_certificate_associations::EC2_ENCLAVE_CERTIFICATE_IAM_ROLE_ASSOCIATION;
// The four AWS Global Accelerator type names, under the module they live in beside the arms
// that provision each resource.
use super::provisioner::global_accelerator;
use super::provisioner::ec2_instance_connect_endpoints::EC2_INSTANCE_CONNECT_ENDPOINT;
use super::provisioner::ec2_placement_groups::EC2_PLACEMENT_GROUP;
use super::provisioner::neptune_relational::{
    NEPTUNE_DB_CLUSTER, NEPTUNE_DB_CLUSTER_PARAMETER_GROUP, NEPTUNE_DB_PARAMETER_GROUP,
    NEPTUNE_DB_SUBNET_GROUP, NEPTUNE_GLOBAL_CLUSTER,
};
use super::provisioner::lake_formation_data_cells_filters::LAKEFORMATION_DATA_CELLS_FILTER;
use super::provisioner::kinesisanalyticsv2_applications::{
    KINESISANALYTICSV2_APPLICATION, KINESISANALYTICSV2_SNAPSHOT,
};
use super::provisioner::fis_target_account_configurations::FIS_TARGET_ACCOUNT_CONFIGURATION;
// The two AWS Deadline Cloud licensing type names, under the module they live in beside the
// arms that provision each resource.
use super::provisioner::deadline_resources::{
    DEADLINE_LICENSE_ENDPOINT, DEADLINE_METERED_PRODUCT,
};
use super::provisioner::inspectorv2_resources::{
    INSPECTORV2_CODE_SECURITY_SCAN_CONFIGURATION, INSPECTORV2_FILTER,
};
use super::provisioner::imagebuilder_resources::{
    IMAGEBUILDER_COMPONENT, IMAGEBUILDER_CONTAINER_RECIPE,
    IMAGEBUILDER_DISTRIBUTION_CONFIGURATION, IMAGEBUILDER_IMAGE_PIPELINE,
    IMAGEBUILDER_INFRASTRUCTURE_CONFIGURATION,
};
use super::provisioner::appstream_resources::{
    APPSTREAM_FLEET, APPSTREAM_IMAGE_BUILDER, APPSTREAM_STACK,
    APPSTREAM_STACK_FLEET_ASSOCIATION,
};
use super::provisioner::appstream_estate::{
    APPSTREAM_APPLICATION, APPSTREAM_APPLICATION_ENTITLEMENT_ASSOCIATION, APPSTREAM_APP_BLOCK,
    APPSTREAM_DIRECTORY_CONFIG, APPSTREAM_ENTITLEMENT, APPSTREAM_STACK_USER_ASSOCIATION,
    APPSTREAM_USER,
};
use super::provisioner::redshift_event_subscriptions::REDSHIFT_EVENT_SUBSCRIPTION;
use super::provisioner::redshift_cluster_snapshots::REDSHIFT_SNAPSHOT;
use super::provisioner::redshift_scheduled_actions::REDSHIFT_SCHEDULED_ACTION;
use super::provisioner::redshift_snapshot_schedules::REDSHIFT_SNAPSHOT_SCHEDULE;
use super::provisioner::redshift_usage_limits::REDSHIFT_USAGE_LIMIT;
use super::provisioner::redshift_snapshot_copy_grants::REDSHIFT_SNAPSHOT_COPY_GRANT;
use super::provisioner::redshift_serverless::{
    REDSHIFT_SERVERLESS_NAMESPACE, REDSHIFT_SERVERLESS_SNAPSHOT, REDSHIFT_SERVERLESS_WORKGROUP,
};
use super::provisioner::ssm_maintenance_windows::{
    SSM_MAINTENANCE_WINDOW_TARGET, SSM_MAINTENANCE_WINDOW_TASK,
};
use super::provisioner::ssm_ops_items::SSM_OPS_ITEM;
use super::provisioner::ssm_resource_policies::SSM_RESOURCE_POLICY;
use super::provisioner::ssm_service_settings::SSM_SERVICE_SETTING;
use super::provisioner::ses_v2_resources::{
    SES_CONFIGURATION_SET_EVENT_DESTINATION, SES_CONTACT_LIST, SES_DEDICATED_IP_POOL,
    SES_MULTI_REGION_ENDPOINT, SES_TENANT, SES_VDM_ATTRIBUTES,
};
use super::provisioner::synthetics_resources::{SYNTHETICS_CANARY, SYNTHETICS_GROUP};
use super::provisioner::service_catalog::{
    SERVICECATALOG_CLOUDFORMATION_PRODUCT, SERVICECATALOG_PORTFOLIO,
    SERVICECATALOG_PORTFOLIO_PRODUCT_ASSOCIATION,
};
use super::provisioner::service_catalog_constraints::{
    SERVICECATALOG_LAUNCH_NOTIFICATION_CONSTRAINT, SERVICECATALOG_LAUNCH_ROLE_CONSTRAINT,
    SERVICECATALOG_LAUNCH_TEMPLATE_CONSTRAINT, SERVICECATALOG_RESOURCE_UPDATE_CONSTRAINT,
    SERVICECATALOG_STACK_SET_CONSTRAINT,
};
use super::provisioner::service_catalog_service_actions::{
    SERVICECATALOG_SERVICE_ACTION, SERVICECATALOG_SERVICE_ACTION_ASSOCIATION,
};
use super::provisioner::service_catalog_tag_options::{
    SERVICECATALOG_PORTFOLIO_PRINCIPAL_ASSOCIATION, SERVICECATALOG_TAG_OPTION,
    SERVICECATALOG_TAG_OPTION_ASSOCIATION,
};
use super::provisioning::sagemaker_studio::SAGEMAKER_SPACE;
use super::provisioning::sagemaker_ai_entities::{
    SAGEMAKER_ACTION, SAGEMAKER_AI_WORKLOAD_CONFIG, SAGEMAKER_ALGORITHM,
    SAGEMAKER_APP_IMAGE_CONFIG, SAGEMAKER_ARTIFACT, SAGEMAKER_CODE_REPOSITORY, SAGEMAKER_CONTEXT,
    SAGEMAKER_EXPERIMENT, SAGEMAKER_FEATURE_GROUP, SAGEMAKER_HUB, SAGEMAKER_MODEL_CARD,
    SAGEMAKER_MODEL_PACKAGE, SAGEMAKER_STUDIO_LIFECYCLE_CONFIG, SAGEMAKER_TRIAL_COMPONENT,
};
use super::provisioning::ec2_ipam::{EC2_IPAM, EC2_IPAM_POOL, EC2_IPAM_SCOPE};
use super::provisioning::ec2_vpn_connection::EC2_VPN_CONNECTION;
use super::provisioning::s3files_resources::{
    S3FILES_ACCESS_POINT, S3FILES_FILE_SYSTEM, S3FILES_FILE_SYSTEM_POLICY, S3FILES_MOUNT_TARGET,
};
use super::template::{
    DeclaredResource, Template, ACMPCA_CERTIFICATE, ACMPCA_CERTIFICATE_AUTHORITY,
    ACMPCA_CERTIFICATE_AUTHORITY_ACTIVATION, ACMPCA_PERMISSION, AIOPS_INVESTIGATION_GROUP,
    AMPLIFYUIBUILDER_COMPONENT,
    AMPLIFYUIBUILDER_FORM, AMPLIFYUIBUILDER_THEME, AMPLIFY_APP, AMPLIFY_BRANCH,
    APIGATEWAY_ACCOUNT,
    APIGATEWAY_BASE_PATH_MAPPING, APIGATEWAY_DOCUMENTATION_PART,
    APIGATEWAY_DOCUMENTATION_VERSION, APIGATEWAY_DOMAIN_NAME, APIGATEWAY_GATEWAY_RESPONSE,
    APIGATEWAYV2_ROUTING_RULE,
    APPLICATION_SIGNALS_GROUPING_CONFIGURATION, APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG,
    APPLICATION_SIGNALS_SERVICE_LEVEL_OBJECTIVE, BACKUP_GATEWAY_HYPERVISOR,
    BCM_DASHBOARD, BCM_SCHEDULED_REPORT,
    BEDROCK_RETRIEVAL_INSTRUCTION,
    BEDROCK_SESSION,
    BEDROCK_PROMPT, BEDROCK_PROMPT_VERSION, BEDROCK_FLOW_ALIAS, BEDROCK_FLOW_VERSION,
    BEDROCK_APPLICATION_INFERENCE_PROFILE,
    BEDROCK_AUTOMATED_REASONING_POLICY, BEDROCK_AUTOMATED_REASONING_POLICY_VERSION,
    BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION, BEDROCK_GUARDRAIL_VERSION,
    BEDROCK_INTELLIGENT_PROMPT_ROUTER, BEDROCK_RESOURCE_POLICY,
    BEDROCK_BLUEPRINT, BEDROCK_DATA_AUTOMATION_LIBRARY, BEDROCK_DATA_AUTOMATION_PROJECT,
    BRAKET_SPENDING_LIMIT,
    CLEANROOMSML_TRAINING_DATASET,
    CLOUDFRONT_CONNECTION_FUNCTION, CLOUDFRONT_CONNECTION_GROUP, CLOUDFRONT_FUNCTION,
    CLOUDFRONT_KEY_VALUE_STORE, CLOUDFRONT_MONITORING_SUBSCRIPTION,
    CLOUDFRONT_REALTIME_LOG_CONFIG, CLOUDFRONT_TRUST_STORE, CLOUDFRONT_VPC_ORIGIN,
    CLOUDHSM_CLUSTER,
    CUSTOMER_PROFILES_DOMAIN, DETECTIVE_GRAPH,
    CODEGURUPROFILER_PROFILING_GROUP,
    CHATBOT_CUSTOM_ACTION,
    DIRECT_CONNECT_GATEWAY, DIRECT_CONNECT_RESILIENCY_GROUP,
    DIRECTORY_SERVICE_MICROSOFT_AD, DIRECTORY_SERVICE_SIMPLE_AD,
    DLM_LIFECYCLE_POLICY, ECR_PULL_TIME_UPDATE_EXCLUSION,
    ECR_REGISTRY_POLICY, ECR_REGISTRY_SCANNING_CONFIGURATION,
    ECR_REPLICATION_CONFIGURATION, ECR_SIGNING_CONFIGURATION,
    GAMELIFT_ALIAS, GAMELIFT_BUILD, GAMELIFT_FLEET, GAMELIFT_GAME_SESSION_QUEUE,
    GAMELIFT_LOCATION, GAMELIFT_MATCHMAKING_CONFIGURATION, GAMELIFT_MATCHMAKING_RULE_SET,
    GAMELIFT_SCRIPT,
    GLUE_TABLE_OPTIMIZER,
    HEALTHLAKE_DATA_TRANSFORMATION_PROFILE, HEALTHLAKE_FHIR_DATASTORE,
    IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION, MEDIACONVERT_CERTIFICATE_ASSOCIATION,
    IOTSITEWISE_ASSET_MODEL,
    IVS_ENCODER_CONFIGURATION, IVS_INGEST_CONFIGURATION, IVS_PUBLIC_KEY, IVS_STAGE,
    IVS_STORAGE_CONFIGURATION,
    IVS_CHANNEL, IVS_PLAYBACK_KEY_PAIR, IVS_PLAYBACK_RESTRICTION_POLICY,
    IVS_RECORDING_CONFIGURATION, IVS_STREAM_KEY,
    IVSCHAT_LOGGING_CONFIGURATION, IVSCHAT_ROOM,
    KINESIS_CHANNEL, KINESIS_RESOURCE_POLICY, KINESIS_STREAM_CONSUMER,
    KINESISVIDEO_SIGNALING_CHANNEL, KINESISVIDEO_STREAM,
    LOCATION_API_KEY, LOCATION_GEOFENCE_COLLECTION, LOCATION_MAP, LOCATION_PLACE_INDEX,
    LOCATION_ROUTE_CALCULATOR, LOCATION_TRACKER, LOCATION_TRACKER_CONSUMER,
    MEDIAPACKAGEV2_CHANNEL, MEDIAPACKAGEV2_CHANNEL_GROUP, MEDIAPACKAGEV2_CHANNEL_POLICY,
    MEDIAPACKAGEV2_ORIGIN_ENDPOINT, MEDIAPACKAGEV2_ORIGIN_ENDPOINT_POLICY,
    MSK_CLUSTER_POLICY,
    MWAA_ENVIRONMENT, NEPTUNE_GRAPH_GRAPH,
    NEPTUNE_GRAPH_GRAPH_SNAPSHOT,
    NETWORK_SECURITY_MANAGER_POLICY, NETWORK_SECURITY_MANAGER_RULE,
    NETWORK_SECURITY_MANAGER_SCOPE, NETWORK_SECURITY_MANAGER_TEMPLATE,
    OMICS_RUN_GROUP,
    POLLY_LEXICON,
    RBIN_RULE,
    ROUTE53RESOLVER_CONFIG, ROUTE53RESOLVER_DNSSEC_CONFIG, ROUTE53RESOLVER_ENDPOINT,
    ROUTE53RESOLVER_FIREWALL_DOMAIN_LIST, ROUTE53RESOLVER_FIREWALL_RULE_GROUP,
    ROUTE53RESOLVER_FIREWALL_RULE_GROUP_ASSOCIATION, ROUTE53RESOLVER_OUTPOST_RESOLVER,
    ROUTE53RESOLVER_QUERY_LOGGING_CONFIG, ROUTE53RESOLVER_QUERY_LOGGING_CONFIG_ASSOCIATION,
    ROUTE53RESOLVER_RULE, ROUTE53RESOLVER_RULE_ASSOCIATION,
    SES_EMAIL_IDENTITY, SSM_QUICKSETUP_CONFIGURATION_MANAGER,
    SES_MAILMANAGER_ADDRESS_LIST, SES_MAILMANAGER_ARCHIVE, SES_MAILMANAGER_RELAY,
    SES_MAILMANAGER_RULE_SET, SES_MAILMANAGER_TRAFFIC_POLICY,
    SMSVOICE_CONFIGURATION_SET, SMSVOICE_OPT_OUT_LIST, SMSVOICE_PROTECT_CONFIGURATION,
    SMSVOICE_RCS_AGENT, SMSVOICE_REGISTRATION, SMSVOICE_REGISTRATION_ATTACHMENT,
    SMSVOICE_RESOURCE_POLICY,
    SUPPORTAUTHZ_SUPPORT_PERMIT,
    VPCLATTICE_ACCESS_LOG_SUBSCRIPTION, VPCLATTICE_RESOURCE_CONFIGURATION,
    VPCLATTICE_RESOURCE_GATEWAY, VPCLATTICE_SERVICE_NETWORK,
    VPCLATTICE_SERVICE_NETWORK_RESOURCE_ASSOCIATION,
    VPCLATTICE_SERVICE_NETWORK_VPC_ASSOCIATION,
};

/// The namespace Amazon Web Services' own resource types live under: a type spelled with
/// it is recognised exactly when [`AWS_RESOURCE_TYPES`] carries it.
const AWS_NAMESPACE_PREFIX: &str = "AWS::";

/// The namespace of a custom resource: "Custom::*String*", where the name is the author's
/// own.
const CUSTOM_NAMESPACE_PREFIX: &str = "Custom::";

/// The inert record the AWS Cloud Development Kit writes a synthesized stack's version
/// report into: "the CDK collects…the versions of…libraries used…by adding a resource of
/// type `AWS::CDK::Metadata` to the stack" (AWS CDK Developer Guide, "Version reporting"),
/// whose only property is the `Analytics` string that report is encoded into.
pub const CDK_METADATA: &str = "AWS::CDK::Metadata";

/// The resource types CloudFormation SERVES ITSELF: a deployment of one calls no owning
/// service, so there is nothing to register or activate and the resource reference does not
/// publish it among a service's types.
///
/// `AWS::CDK::Metadata` is one: the CDK adds it to every stack it synthesizes unless version
/// reporting is turned off, and CloudFormation accepts and deploys it in any account, which
/// is what lets a stack the CDK produced deploy at all. There is no resource outside the
/// stack for it to be — the version report IS the resource — so it is left declared-only
/// like a catalogued type this emulator provisions nothing for
/// ([`super::provisioning`]): it is recorded under the type the template declared, reaches
/// the deployment's own terminal resource status, takes an `Analytics` change in place and
/// is removed with the stack.
///
/// A LIST, so a further type CloudFormation serves itself is one entry rather than another
/// branch, and [`is_recognized`] is the one place the case is decided.
pub const BUILT_IN_RESOURCE_TYPES: &[&str] = &[CDK_METADATA];

/// The generic spelling of a custom resource, documented beside `Custom::String`: "The
/// resource type name you specify … `AWS::CloudFormation::CustomResource`".
const CLOUDFORMATION_CUSTOM_RESOURCE: &str = "AWS::CloudFormation::CustomResource";

/// How long a custom resource's own name may be: "The resource type name can be up to 60
/// characters" (custom resource reference, `Custom::String`).
const MAX_CUSTOM_RESOURCE_NAME_CHARS: usize = 60;

/// The non-alphanumeric characters a custom resource's name admits: "can include
/// alphanumeric characters and these characters: `_@-`".
const CUSTOM_RESOURCE_NAME_PUNCTUATION: [char; 3] = ['_', '@', '-'];

/// What CloudFormation prefixes a refusal of the template BODY with, as recorded:
/// `Template format error: Unrecognized resource types: [AWS::SWF::Domain]`.
const TEMPLATE_FORMAT_ERROR_PREFIX: &str = "Template format error: ";

/// The resource types a template may declare under the `AWS::` namespace.
///
/// Source: the "AWS resource and property types reference" in the CloudFormation User
/// Guide, which publishes one page per type under its service's namespace; the entries are
/// grouped by that namespace below and spelled exactly as that reference spells them (an
/// `AWS::ECR::PublicRepository` lives in the `ECR` namespace rather than under the ECR
/// Public model's own `cloudFormationName`, because the type is what a template spells —
/// see [`super::template::ECR_PUBLIC_REPOSITORY`]).
///
/// Lookup is a linear scan over `&'static str`s ([`is_published`]), which is what a
/// template's declarations can afford: a template declares at most
/// [`super::template::MAX_RESOURCES_PER_TEMPLATE`] resources, each checked once per
/// submitted body.
///
/// A namespace with no entry here, and an entry this list does not carry, are both
/// unrecognised — the refusal, not the silence, is the point. Adding a type is a one-line
/// change, and a type this emulator grows a provisioner for must be here before a template
/// can declare it.
///
/// The catalogue is a LIST, so it is only as complete as its entries: a type the reference
/// publishes and this list does not carry is refused, which is the restrictive direction of
/// the same rule. That is the deliberate trade — the permissive direction deploys resources
/// real CloudFormation refuses outright — and the remedy for a missing published type is to
/// add it here, in its namespace's group, rather than to weaken the check to a shape test
/// (`AWS::<anything>::<anything>`), which would admit `AWS::SWF::Domain` again.
pub const AWS_RESOURCE_TYPES: &[&str] = &[
    // IAM Access Analyzer. The analyzer the account or the organization is monitored with and
    // the archive rule of one are both created in the owning service (`super::provisioner`):
    // `CreateAnalyzer` and `CreateArchiveRule`.
    ACCESSANALYZER_ANALYZER,
    ACCESSANALYZER_ARCHIVE_RULE,
    // Amazon Web Services Private CA. The certificate authority itself, a certificate one
    // of its CAs issues, the activation of a CA with such a certificate and the permission a
    // CA grants to a service principal are all created in the owning service
    // (`super::provisioner`).
    ACMPCA_CERTIFICATE,
    ACMPCA_CERTIFICATE_AUTHORITY,
    ACMPCA_CERTIFICATE_AUTHORITY_ACTIVATION,
    ACMPCA_PERMISSION,
    // Amazon CloudWatch investigations. An investigation group is the per-Region group that
    // service's own `CreateInvestigationGroup` makes, which `super::provisioner` creates
    // there.
    AIOPS_INVESTIGATION_GROUP,
    // Amazon Web Services Agent Registry. A registry is the catalog that service's own
    // `CreateRegistry` makes, and a registry record the entry inside one its
    // `CreateRegistryRecord` makes; both are created there (`super::provisioner`).
    AGENT_REGISTRY_REGISTRY,
    AGENT_REGISTRY_REGISTRY_RECORD,
    // Amazon Web Services DevOps Agent. An agent space is the control-plane resource that
    // service's own `CreateAgentSpace` makes, an association the binding inside one its
    // `AssociateService` makes, and a private connection the connection to a target resource
    // its `CreatePrivateConnection` makes; all three are created there
    // (`super::provisioner`). The namespace segment is that model's own `sdkId` (`DevOps
    // Agent`) written as one word, which is neither its signing name (`aidevops`) nor that
    // name initial-capped.
    DEVOPSAGENT_AGENT_SPACE,
    DEVOPSAGENT_ASSOCIATION,
    DEVOPSAGENT_PRIVATE_CONNECTION,
    // Amazon MQ
    "AWS::AmazonMQ::Broker",
    "AWS::AmazonMQ::Configuration",
    "AWS::AmazonMQ::ConfigurationAssociation",
    // AWS Amplify
    AMPLIFY_APP,
    AMPLIFY_BRANCH,
    "AWS::Amplify::Domain",
    // Amplify UI Builder. The three UI entities of an Amplify app environment are each
    // created in that service (`super::provisioner`), which is also where the middle segment
    // of the type name comes from: its model's own `awsService.cloudFormationName`
    // (`AmplifyUIBuilder`), with the resource segment each entity's own `@cfnResource` name.
    AMPLIFYUIBUILDER_COMPONENT,
    AMPLIFYUIBUILDER_FORM,
    AMPLIFYUIBUILDER_THEME,
    // API Portal. The product, one page of it, the portal that publishes the products it
    // includes and the sharing policy put on a product are each created in the owning service
    // (`super::provisioner::apiportal_resources`), through that service's own `CreateProduct`,
    // `CreateProductPage`, `CreatePortal` and `PutProductSharingPolicy`, and removed by its
    // matching `Delete…`; all four type names live beside those arms. The namespace segment is
    // the one that service's own model names these types by, each `@arnReference` on the ARN of
    // a resource of this family naming the type it belongs to.
    crate::state::provisioner::apiportal_resources::APIPORTAL_PORTAL,
    crate::state::provisioner::apiportal_resources::APIPORTAL_PRODUCT,
    crate::state::provisioner::apiportal_resources::APIPORTAL_PRODUCT_PAGE,
    crate::state::provisioner::apiportal_resources::APIPORTAL_PRODUCT_SHARING_POLICY,
    // Amazon API Gateway
    APIGATEWAY_ACCOUNT,
    "AWS::ApiGateway::ApiKey",
    "AWS::ApiGateway::Authorizer",
    APIGATEWAY_BASE_PATH_MAPPING,
    "AWS::ApiGateway::ClientCertificate",
    "AWS::ApiGateway::Deployment",
    APIGATEWAY_DOCUMENTATION_PART,
    APIGATEWAY_DOCUMENTATION_VERSION,
    APIGATEWAY_DOMAIN_NAME,
    APIGATEWAY_GATEWAY_RESPONSE,
    "AWS::ApiGateway::Method",
    "AWS::ApiGateway::Model",
    "AWS::ApiGateway::RequestValidator",
    "AWS::ApiGateway::Resource",
    "AWS::ApiGateway::RestApi",
    "AWS::ApiGateway::Stage",
    "AWS::ApiGateway::UsagePlan",
    "AWS::ApiGateway::UsagePlanKey",
    "AWS::ApiGateway::VpcLink",
    // Amazon API Gateway V2
    "AWS::ApiGatewayV2::Api",
    // The overrides a template states for the stage, route and integration API Gateway
    // MANAGES for such an api, applied to each of them in the owning service
    // (`super::provisioner`) through that resource's own patch.
    APIGATEWAYV2_MANAGED_OVERRIDES,
    "AWS::ApiGatewayV2::ApiMapping",
    "AWS::ApiGatewayV2::Authorizer",
    "AWS::ApiGatewayV2::Deployment",
    "AWS::ApiGatewayV2::DomainName",
    "AWS::ApiGatewayV2::Integration",
    "AWS::ApiGatewayV2::IntegrationResponse",
    "AWS::ApiGatewayV2::Model",
    // The PRODUCT a published developer portal of that control plane presents, created in the
    // owning service (`super::provisioner`) like every other resource of it.
    APIGATEWAYV2_PORTAL_PRODUCT,
    "AWS::ApiGatewayV2::Route",
    "AWS::ApiGatewayV2::RouteResponse",
    // The routing rule of a custom domain name of that control plane, created in the owning
    // service (`super::provisioner`) like the api and the domain name it sits between.
    APIGATEWAYV2_ROUTING_RULE,
    "AWS::ApiGatewayV2::Stage",
    "AWS::ApiGatewayV2::VpcLink",
    // AWS AppConfig
    "AWS::AppConfig::Application",
    "AWS::AppConfig::ConfigurationProfile",
    "AWS::AppConfig::Deployment",
    "AWS::AppConfig::DeploymentStrategy",
    "AWS::AppConfig::Environment",
    "AWS::AppConfig::ExperimentDefinition",
    // One RUN of such a definition — the delivery of the experiment's treatments to its audience
    // — started in the owning service (`super::provisioning::appconfig_experiment_run`):
    // `StartExperimentRun` POST /applications/{ApplicationIdentifier}/experimentdefinitions/
    // {ExperimentDefinitionIdentifier}/experimentruns.
    crate::state::template::APPCONFIG_EXPERIMENT_RUN,
    "AWS::AppConfig::Extension",
    "AWS::AppConfig::ExtensionAssociation",
    "AWS::AppConfig::HostedConfigurationVersion",
    // Amazon AppFlow. The CONNECTOR is a custom connector this account registered, the CONNECTOR
    // PROFILE is the instance of a connector a flow reads from or writes to, and the FLOW is the
    // transfer itself; each is created in the owning service (`super::provisioner`):
    // `RegisterConnector` POST /register-connector, `CreateConnectorProfile` POST
    // /create-connector-profile and `CreateFlow` POST /create-flow.
    APPFLOW_CONNECTOR,         // RegisterConnector
    APPFLOW_CONNECTOR_PROFILE, // CreateConnectorProfile
    APPFLOW_FLOW,              // CreateFlow
    // Amazon AppIntegrations. The APPLICATION is the third-party application a Connect agent
    // workspace loads, the DATA INTEGRATION is the record of a source an application pulls data
    // from, and the EVENT INTEGRATION is the record of a partner event source an EventBridge bus
    // receives events on; each is created in the owning service (`super::provisioner`):
    // `CreateApplication` POST /applications, `CreateDataIntegration` POST /dataIntegrations and
    // `CreateEventIntegration` POST /eventIntegrations. The namespace's other published types
    // have no entry yet — a catalogued type with no provisioner deploys as declared-only,
    // which would report a stack resource nothing created.
    APPINTEGRATIONS_APPLICATION,      // CreateApplication
    APPINTEGRATIONS_DATA_INTEGRATION, // CreateDataIntegration
    APPINTEGRATIONS_EVENT_INTEGRATION, // CreateEventIntegration
    // Amazon AppStream 2.0. The eleven types this emulator creates in that service itself
    // (`super::provisioner::appstream_resources` and
    // `super::provisioner::appstream_estate`): the streaming FLEET its `CreateFleet` makes,
    // the STACK users connect through its `CreateStack` makes, the ASSOCIATION between the
    // two its `AssociateFleet` records, the IMAGE BUILDER its `CreateImageBuilder` launches,
    // the APP BLOCK its `CreateAppBlock` stores a virtual hard disk as, the APPLICATION its
    // `CreateApplication` makes, the DIRECTORY CONFIG its `CreateDirectoryConfig` records, the
    // ENTITLEMENT its `CreateEntitlement` makes, the USER its `CreateUser` adds to the
    // account's pool, the APPLICATION/ENTITLEMENT binding its
    // `AssociateApplicationToEntitlement` records and the USER/STACK binding its
    // `BatchAssociateUserStack` records. The namespace's other published types have no entry
    // yet — a catalogued type with no provisioner deploys as declared-only, which would report
    // a stack resource nothing created.
    APPSTREAM_APPLICATION,
    APPSTREAM_APPLICATION_ENTITLEMENT_ASSOCIATION,
    APPSTREAM_APP_BLOCK,
    APPSTREAM_DIRECTORY_CONFIG,
    APPSTREAM_ENTITLEMENT,
    APPSTREAM_FLEET,
    APPSTREAM_IMAGE_BUILDER,
    APPSTREAM_STACK,
    APPSTREAM_STACK_FLEET_ASSOCIATION,
    APPSTREAM_STACK_USER_ASSOCIATION,
    APPSTREAM_USER,
    // AWS App Mesh
    "AWS::AppMesh::GatewayRoute",
    "AWS::AppMesh::Mesh",
    "AWS::AppMesh::Route",
    "AWS::AppMesh::VirtualGateway",
    "AWS::AppMesh::VirtualNode",
    "AWS::AppMesh::VirtualRouter",
    "AWS::AppMesh::VirtualService",
    // AWS App Runner
    "AWS::AppRunner::AutoScalingConfiguration",
    "AWS::AppRunner::ObservabilityConfiguration",
    "AWS::AppRunner::Service",
    "AWS::AppRunner::VpcConnector",
    // Application Auto Scaling
    "AWS::ApplicationAutoScaling::ScalableTarget",
    "AWS::ApplicationAutoScaling::ScalingPolicy",
    // Amazon CloudWatch Application Insights: the APPLICATION this emulator creates in that
    // service itself (`super::provisioner`), over the resource group the declaration names.
    crate::state::template::APPLICATION_INSIGHTS_APPLICATION,
    // Amazon CloudWatch Application Signals. The three types this emulator creates in that
    // service itself (`super::provisioner`): the service level objective its
    // `CreateServiceLevelObjective` makes, the one grouping configuration per account its
    // `PutGroupingConfiguration` keeps, and the dynamic instrumentation point its
    // `CreateInstrumentationConfiguration` records. The namespace's other published types have
    // no entry yet — a catalogued type with no provisioner deploys as declared-only, which
    // would report a stack resource nothing created.
    APPLICATION_SIGNALS_SERVICE_LEVEL_OBJECTIVE,
    APPLICATION_SIGNALS_GROUPING_CONFIGURATION,
    APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG,
    // AWS AppSync
    crate::state::template::APPSYNC_API,
    crate::state::template::APPSYNC_API_CACHE,
    "AWS::AppSync::ApiKey",
    crate::state::template::APPSYNC_CHANNEL_NAMESPACE,
    "AWS::AppSync::DataSource",
    crate::state::provisioning::appsync_domain_names::APPSYNC_DOMAIN_NAME,
    crate::state::provisioning::appsync_domain_names::APPSYNC_DOMAIN_NAME_API_ASSOCIATION,
    "AWS::AppSync::FunctionConfiguration",
    "AWS::AppSync::GraphQLApi",
    "AWS::AppSync::GraphQLSchema",
    "AWS::AppSync::Resolver",
    crate::state::template::APPSYNC_SOURCE_API_ASSOCIATION,
    crate::state::template::APPSYNC_TYPE,
    // Amazon Application Recovery Controller's ZONAL SHIFT plane. Both types this emulator
    // applies through that service itself (`super::provisioner`): the practice run
    // configuration and zonal autoshift status it holds for one managed resource, and the one
    // autoshift observer notification setting an account and Region hold.
    ARC_ZONAL_SHIFT_ZONAL_AUTOSHIFT_CONFIGURATION,
    ARC_ZONAL_SHIFT_AUTOSHIFT_OBSERVER_NOTIFICATION_STATUS,
    // The same service's REGION SWITCH plane. The PLAN is the definition of a switch between
    // two Regions, created in that service itself (`super::provisioner`): `CreatePlan`, which
    // answers the ARN it minted for it.
    crate::state::provisioner::arc_region_switch_plans::ARC_REGION_SWITCH_PLAN,
    // Amazon Managed Service for Prometheus. The WORKSPACE is the container metrics are
    // ingested into and queried from, and the ANOMALY DETECTOR, the RESOURCE POLICY and the
    // RULE GROUPS NAMESPACE each live on one; all four are created in the owning service
    // (`super::provisioner::aps_resources`) by its own `CreateWorkspace`,
    // `CreateAnomalyDetector`, `PutResourcePolicy` and `CreateRuleGroupsNamespace`.
    crate::state::template::APS_WORKSPACE,
    crate::state::template::APS_ANOMALY_DETECTOR,
    crate::state::template::APS_RESOURCE_POLICY,
    crate::state::template::APS_RULE_GROUPS_NAMESPACE,
    // Amazon Athena
    crate::state::provisioning::athena_resources::ATHENA_CAPACITY_RESERVATION,
    "AWS::Athena::DataCatalog",
    "AWS::Athena::NamedQuery",
    // The statement a stack prepares for the queries of one workgroup, created in Amazon
    // Athena itself (`crate::state::provisioning::athena_resources`):
    // `CreatePreparedStatement`.
    crate::state::provisioning::athena_resources::ATHENA_PREPARED_STATEMENT,
    "AWS::Athena::WorkGroup",
    // Amazon EC2 Auto Scaling
    "AWS::AutoScaling::AutoScalingGroup",
    "AWS::AutoScaling::LaunchConfiguration",
    "AWS::AutoScaling::LifecycleHook",
    "AWS::AutoScaling::ScalingPolicy",
    "AWS::AutoScaling::ScheduledAction",
    "AWS::AutoScaling::WarmPool",
    // AWS Auto Scaling. The SCALING PLAN is the predictive and dynamic scaling configuration
    // that service holds for an application source, created in it by its own
    // `CreateScalingPlan` (`super::provisioner::autoscaling_plans`) — the only way to bind a
    // plan to a stack, which `ApplicationSource$CloudFormationStackARN` names.
    crate::state::provisioner::autoscaling_plans::AUTOSCALING_PLANS_SCALING_PLAN,
    // AWS Backup
    "AWS::Backup::BackupPlan",
    "AWS::Backup::BackupSelection",
    "AWS::Backup::BackupVault",
    // The other five AWS Backup resources, each created in that service itself
    // (`super::provisioner::backup_resources`): the logically air-gapped vault, the audit
    // report plan, the restore testing plan and one of its selections, and the tiering
    // configuration.
    crate::state::provisioner::backup_resources::BACKUP_LOGICALLY_AIR_GAPPED_BACKUP_VAULT,
    crate::state::provisioner::backup_resources::BACKUP_REPORT_PLAN,
    crate::state::provisioner::backup_resources::BACKUP_RESTORE_TESTING_PLAN,
    crate::state::provisioner::backup_resources::BACKUP_RESTORE_TESTING_SELECTION,
    crate::state::provisioner::backup_resources::BACKUP_TIERING_CONFIGURATION,
    // The LEGAL HOLD, placed in that service itself by its own `CreateLegalHold` and released by
    // its own `CancelLegalHold` (`super::provisioner::backup_legal_holds`).
    crate::state::provisioner::backup_legal_holds::BACKUP_LEGAL_HOLD,
    // AWS Backup Gateway. A hypervisor is the on-premises host that service's own
    // `ImportHypervisorConfiguration` connects to, which `super::provisioner` imports there.
    BACKUP_GATEWAY_HYPERVISOR,
    // AWS Batch
    "AWS::Batch::ComputeEnvironment",
    "AWS::Batch::ConsumableResource",
    "AWS::Batch::JobDefinition",
    "AWS::Batch::JobQueue",
    "AWS::Batch::QuotaShare",
    "AWS::Batch::SchedulingPolicy",
    "AWS::Batch::ServiceEnvironment",
    // Billing and Cost Management Dashboards. The dashboard and the scheduled report on one
    // are both created in the owning service (`super::provisioner`): `CreateDashboard` and
    // `CreateScheduledReport`.
    BCM_DASHBOARD,
    BCM_SCHEDULED_REPORT,
    // Amazon Bedrock
    "AWS::Bedrock::Agent",
    "AWS::Bedrock::AgentAlias",
    "AWS::Bedrock::DataSource",
    "AWS::Bedrock::Flow",
    "AWS::Bedrock::Guardrail",
    "AWS::Bedrock::KnowledgeBase",
    // The rest of Amazon Bedrock Agent's AUTHORING surface, each created in that build-time
    // control plane by its own API (`super::provisioner`): the prompt of the prompt library
    // (`CreatePrompt`), an immutable version of one (`CreatePromptVersion`), a version of a flow
    // (`CreateFlowVersion`) and the alias that points at one (`CreateFlowAlias`).
    BEDROCK_PROMPT,
    BEDROCK_PROMPT_VERSION,
    BEDROCK_FLOW_VERSION,
    BEDROCK_FLOW_ALIAS,
    // The three resources of Amazon Bedrock DATA AUTOMATION's build-time control plane, each
    // created there by its own API (`super::provisioner`): `CreateBlueprint`,
    // `CreateDataAutomationProject` and `CreateDataAutomationLibrary`.
    BEDROCK_BLUEPRINT,
    BEDROCK_DATA_AUTOMATION_LIBRARY,
    BEDROCK_DATA_AUTOMATION_PROJECT,
    // The RETRIEVAL INSTRUCTION of Amazon Bedrock Agent's build-time control plane, which a
    // stack's deployment creates there through that service's own
    // `CreateRetrievalInstruction` (`super::provisioner`).
    BEDROCK_RETRIEVAL_INSTRUCTION,
    // The SESSION of the Bedrock Agent RUNTIME plane, whose `CreateSession` a stack's
    // deployment mints one through (`super::provisioner`).
    BEDROCK_SESSION,
    // The APPLICATION INFERENCE PROFILE of Amazon Bedrock's own control plane, which a
    // stack's deployment creates there through that service's own `CreateInferenceProfile`
    // (`super::provisioner`).
    BEDROCK_APPLICATION_INFERENCE_PROFILE,
    // The rest of Amazon Bedrock's OWN control-plane estate, each really created there by its
    // own API (`super::provisioner`): the immutable VERSION of a guardrail
    // (`CreateGuardrailVersion`), the account-level ENFORCED guardrail configuration
    // (`PutEnforcedGuardrailConfiguration`), the RESOURCE POLICY attached to one of that
    // service's resources (`PutResourcePolicy`), an AUTOMATED REASONING POLICY
    // (`CreateAutomatedReasoningPolicy`), an immutable VERSION of one
    // (`CreateAutomatedReasoningPolicyVersion`) and an INTELLIGENT PROMPT ROUTER
    // (`CreatePromptRouter`).
    BEDROCK_GUARDRAIL_VERSION,
    BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION,
    BEDROCK_RESOURCE_POLICY,
    BEDROCK_AUTOMATED_REASONING_POLICY,
    BEDROCK_AUTOMATED_REASONING_POLICY_VERSION,
    BEDROCK_INTELLIGENT_PROMPT_ROUTER,
    // Amazon Bedrock AgentCore — every type that control plane's own CloudFormation registry
    // publishes, each really created there by its own API (`super::provisioner`), and each
    // carrying the published return values this emulator computes
    // (`super::template::IMPLEMENTED_RESOURCE_TYPES`) bar the RESOURCE POLICY, which is a
    // document attached to another resource and publishes none.
    "AWS::BedrockAgentCore::Browser",
    crate::state::provisioner::BEDROCK_AGENTCORE_BROWSER_CUSTOM,
    crate::state::provisioner::BEDROCK_AGENTCORE_BROWSER_PROFILE,
    "AWS::BedrockAgentCore::CodeInterpreter",
    crate::state::provisioner::BEDROCK_AGENTCORE_CONFIGURATION_BUNDLE,
    crate::state::provisioner::BEDROCK_AGENTCORE_CONSENT_PORTAL,
    crate::state::provisioner::BEDROCK_AGENTCORE_DATASET,
    crate::state::provisioner::BEDROCK_AGENTCORE_EVALUATOR,
    "AWS::BedrockAgentCore::Gateway",
    crate::state::provisioner::BEDROCK_AGENTCORE_GATEWAY_RATE_LIMIT,
    crate::state::provisioner::BEDROCK_AGENTCORE_GATEWAY_RULE,
    crate::state::provisioner::BEDROCK_AGENTCORE_GATEWAY_TARGET,
    "AWS::BedrockAgentCore::Memory",
    crate::state::provisioner::BEDROCK_AGENTCORE_OAUTH2_CREDENTIAL_PROVIDER,
    crate::state::provisioner::BEDROCK_AGENTCORE_ONLINE_EVALUATION_CONFIG,
    crate::state::provisioner::BEDROCK_AGENTCORE_POLICY,
    crate::state::provisioner::BEDROCK_AGENTCORE_POLICY_ENGINE,
    crate::state::provisioner::BEDROCK_AGENTCORE_RESOURCE_POLICY,
    "AWS::BedrockAgentCore::Runtime",
    crate::state::provisioner::BEDROCK_AGENTCORE_RUNTIME_ENDPOINT,
    "AWS::BedrockAgentCore::WorkloadIdentity",
    // Amazon Braket. A spending limit is the cost control that service's own
    // `CreateSpendingLimit` makes for a quantum device, which `super::provisioner` creates
    // there.
    BRAKET_SPENDING_LIMIT,
    // AWS Budgets. A BUDGET is the cost or usage control that service's own `CreateBudget`
    // makes under the name the declaration states, and a BUDGETS ACTION is the APPLY_IAM_POLICY,
    // SCP or SSM action `CreateBudgetAction` attaches to one; `super::provisioner::budgets`
    // creates each in the service that owns it.
    crate::state::provisioner::budgets::BUDGETS_BUDGET,
    crate::state::provisioner::budgets::BUDGETS_ACTION,
    // Amazon Keyspaces (for Apache Cassandra)
    "AWS::Cassandra::Keyspace",
    "AWS::Cassandra::Table",
    // Amazon Connect Cases. The case DOMAIN is the container every other resource of that
    // service hangs off, and the template, the case and the related item each live beneath
    // it; all four are created in the owning service
    // (`super::provisioner::cases_resources`) by its own `CreateDomain`, `CreateTemplate`,
    // `CreateCase` and `CreateRelatedItem`. The namespace's other published types have no
    // entry yet — a catalogued type with no provisioner deploys as declared-only, which
    // would report a stack resource nothing created.
    crate::state::provisioner::cases_resources::CASES_DOMAIN,
    crate::state::provisioner::cases_resources::CASES_TEMPLATE,
    crate::state::provisioner::cases_resources::CASES_CASE,
    crate::state::provisioner::cases_resources::CASES_RELATED_ITEM,
    // AWS Cost Explorer
    "AWS::CE::AnomalyMonitor",
    "AWS::CE::AnomalySubscription",
    // AWS Certificate Manager
    "AWS::CertificateManager::Account",
    "AWS::CertificateManager::AcmeEndpoint",
    // The DOMAIN VALIDATION of such an endpoint: the validation that service's own
    // `CreateAcmeDomainValidation` makes, which authorizes the endpoint to issue certificates
    // for one domain name, and which `super::provisioner` creates there.
    crate::state::provisioner::acm_resources::ACM_ACME_DOMAIN_VALIDATION,
    // The EXTERNAL ACCOUNT BINDING of such an endpoint: the binding that service's own
    // `CreateAcmeExternalAccountBinding` makes, which `super::provisioner` creates there.
    crate::state::provisioner::acm_resources::ACM_ACME_EXTERNAL_ACCOUNT_BINDING,
    "AWS::CertificateManager::Certificate",
    // AWS Chatbot. A CUSTOM ACTION is the parameterized command that service's own
    // `CreateCustomAction` makes — invokable as an alias or as a button on a notification —
    // which `super::provisioner` creates there. (The namespace's other published types have no
    // entry yet: a catalogued type with no provisioner deploys as declared-only, and a client
    // that deployed one would read nothing back from the service that is supposed to own it.)
    CHATBOT_CUSTOM_ACTION,
    // Clean Rooms ML. A training dataset is the metadata record that service's own
    // `CreateTrainingDataset` makes for a Glue table, which `super::provisioner` creates
    // there; a configured model algorithm is the container configuration a custom model is
    // trained with, and its ASSOCIATION makes one available inside a collaboration through a
    // membership — both created in that service by `super::provisioner` too.
    CLEANROOMSML_TRAINING_DATASET,
    crate::state::provisioner::cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM,
    crate::state::provisioner::cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM_ASSOCIATION,
    // AWS Clean Rooms. A collaboration is "the multi-party data share environment" that
    // service's own `CreateCollaboration` makes, and a MEMBERSHIP is one account's
    // participation in one; a CONFIGURED TABLE is a table configured for use in a
    // collaboration, its ASSOCIATION makes one queryable inside a membership, and an ANALYSIS
    // TEMPLATE and a PRIVACY BUDGET TEMPLATE are what a membership publishes and budgets its
    // analyses with. `super::provisioner` creates each in that service. (The other published
    // types of this namespace are not here yet: a catalogued type with no provisioner would
    // deploy as declared-only, and a client that deployed one would read nothing back from
    // the service that is supposed to own it.)
    crate::state::provisioner::cleanrooms_tables::CLEANROOMS_ANALYSIS_TEMPLATE,
    crate::state::provisioner::cleanrooms_estate::CLEANROOMS_COLLABORATION,
    crate::state::provisioner::cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE,
    crate::state::provisioner::cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE_ASSOCIATION,
    crate::state::provisioner::cleanrooms_estate::CLEANROOMS_MEMBERSHIP,
    crate::state::provisioner::cleanrooms_tables::CLEANROOMS_PRIVACY_BUDGET_TEMPLATE,
    // AWS CloudFormation's own types, including the generic custom resource and the
    // registry's own records.
    CLOUDFORMATION_CUSTOM_RESOURCE,
    // The two Hook types a template may declare a Hook itself with, beside the registry
    // records below: a Guard Hook, which evaluates CloudFormation Guard rules against a
    // stack operation's targets, and a Lambda Hook, which hands those targets to a function
    // (the two Hook kinds the CloudFormation Hooks documentation publishes, and the two this
    // registry's own public catalogue holds —
    // [`crate::state::registry::PUBLIC_EXTENSION_CATALOG`]).
    "AWS::CloudFormation::GuardHook",
    "AWS::CloudFormation::HookDefaultVersion",
    "AWS::CloudFormation::HookTypeConfig",
    "AWS::CloudFormation::HookVersion",
    "AWS::CloudFormation::LambdaHook",
    "AWS::CloudFormation::Macro",
    "AWS::CloudFormation::ModuleDefaultVersion",
    "AWS::CloudFormation::ModuleVersion",
    "AWS::CloudFormation::PublicTypeVersion",
    "AWS::CloudFormation::Publisher",
    "AWS::CloudFormation::ResourceDefaultVersion",
    "AWS::CloudFormation::ResourceVersion",
    "AWS::CloudFormation::Stack",
    "AWS::CloudFormation::StackSet",
    "AWS::CloudFormation::TypeActivation",
    "AWS::CloudFormation::WaitCondition",
    "AWS::CloudFormation::WaitConditionHandle",
    // Amazon CloudFront
    "AWS::CloudFront::CachePolicy",
    "AWS::CloudFront::CloudFrontOriginAccessIdentity",
    CLOUDFRONT_CONNECTION_FUNCTION,
    CLOUDFRONT_CONNECTION_GROUP,
    "AWS::CloudFront::Distribution",
    CLOUDFRONT_FUNCTION,
    "AWS::CloudFront::KeyGroup",
    CLOUDFRONT_KEY_VALUE_STORE,
    CLOUDFRONT_MONITORING_SUBSCRIPTION,
    "AWS::CloudFront::OriginAccessControl",
    "AWS::CloudFront::OriginRequestPolicy",
    "AWS::CloudFront::PublicKey",
    CLOUDFRONT_REALTIME_LOG_CONFIG,
    "AWS::CloudFront::ResponseHeadersPolicy",
    CLOUDFRONT_TRUST_STORE,
    CLOUDFRONT_VPC_ORIGIN,
    // AWS CloudHSM
    CLOUDHSM_CLUSTER,
    // AWS CloudTrail
    "AWS::CloudTrail::EventDataStore",
    "AWS::CloudTrail::Trail",
    // Amazon CloudWatch
    "AWS::CloudWatch::Alarm",
    "AWS::CloudWatch::AnomalyDetector",
    "AWS::CloudWatch::CompositeAlarm",
    "AWS::CloudWatch::Dashboard",
    "AWS::CloudWatch::MetricStream",
    // AWS CodeArtifact
    "AWS::CodeArtifact::Domain",
    crate::state::provisioner::codeartifact_package_groups::CODEARTIFACT_PACKAGE_GROUP,
    "AWS::CodeArtifact::Repository",
    // AWS CodeBuild
    "AWS::CodeBuild::Fleet",
    "AWS::CodeBuild::Project",
    "AWS::CodeBuild::ReportGroup",
    "AWS::CodeBuild::SourceCredential",
    // AWS CodeCommit
    "AWS::CodeCommit::Repository",
    // AWS CodeConnections. A CONNECTION is the link to a third-party source provider that
    // service's own `CreateConnection` makes, and a HOST the infrastructure one installed
    // provider runs on, which `CreateHost` makes — `super::provisioner` creates each there.
    // (The namespace's other published types have no entry yet: a catalogued type with no
    // provisioner deploys as declared-only, and a client that deployed one would read nothing
    // back from the service that is supposed to own it.)
    crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_CONNECTION,
    crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_HOST,
    // The same API's EARLIER namespace, which CloudFormation publishes a CONNECTION type of its
    // own under: a connection declared there is created at that endpoint
    // (`super::provisioner::codestarconnections_resources`), which holds its own resources. (That
    // namespace's other published types have no entry yet, for the reason the renamed namespace's
    // have none.)
    crate::state::provisioner::codestarconnections_resources::CODESTARCONNECTIONS_CONNECTION,
    // AWS CodeDeploy
    "AWS::CodeDeploy::Application",
    "AWS::CodeDeploy::DeploymentConfig",
    "AWS::CodeDeploy::DeploymentGroup",
    // Amazon CodeGuru Profiler. The PROFILING GROUP the profiling agents of one application
    // report into is created in the owning service
    // (`super::provisioner::codeguruprofiler_profiling_groups`): that service's own
    // `CreateProfilingGroup` makes it under the name the declaration states and
    // `DeleteProfilingGroup` removes it.
    CODEGURUPROFILER_PROFILING_GROUP,
    // AWS CodePipeline
    "AWS::CodePipeline::CustomActionType",
    "AWS::CodePipeline::Pipeline",
    "AWS::CodePipeline::Webhook",
    // Amazon Cognito: the whole published group. Each entry is followed by the operation
    // of the owning service's own model in this checkout that deploying it calls — the
    // cross-check that the type names a resource one of the two Amazon Cognito APIs really
    // creates (`cognito-identity` for the three identity-pool types, `cognito-idp` for the
    // user-pool ones).
    "AWS::Cognito::IdentityPool", // CreateIdentityPool
    "AWS::Cognito::IdentityPoolPrincipalTag", // SetPrincipalTagAttributeMap
    "AWS::Cognito::IdentityPoolRoleAttachment", // SetIdentityPoolRoles
    "AWS::Cognito::LogDeliveryConfiguration", // SetLogDeliveryConfiguration
    "AWS::Cognito::ManagedLoginBranding", // CreateManagedLoginBranding
    "AWS::Cognito::Terms",          // CreateTerms
    "AWS::Cognito::UserPool",       // CreateUserPool
    "AWS::Cognito::UserPoolClient", // CreateUserPoolClient
    "AWS::Cognito::UserPoolDomain", // CreateUserPoolDomain
    "AWS::Cognito::UserPoolGroup",  // CreateGroup
    "AWS::Cognito::UserPoolIdentityProvider", // CreateIdentityProvider
    "AWS::Cognito::UserPoolResourceServer", // CreateResourceServer
    "AWS::Cognito::UserPoolRiskConfigurationAttachment", // SetRiskConfiguration
    "AWS::Cognito::UserPoolUICustomizationAttachment", // SetUICustomization
    "AWS::Cognito::UserPoolUser",   // AdminCreateUser
    "AWS::Cognito::UserPoolUserToGroupAttachment", // AdminAddUserToGroup
    // Amazon Comprehend. The custom document classifier is trained in the owning service
    // (`super::provisioner::comprehend_document_classifier`), through that service's own
    // `CreateDocumentClassifier`, and removed by its `DeleteDocumentClassifier`; the type name
    // lives beside those arms.
    crate::state::provisioner::comprehend_document_classifier::COMPREHEND_DOCUMENT_CLASSIFIER,
    // Amazon Connect
    "AWS::Connect::ContactFlow",
    "AWS::Connect::HoursOfOperation",
    "AWS::Connect::Instance",
    "AWS::Connect::Queue",
    "AWS::Connect::QuickConnect",
    "AWS::Connect::RoutingProfile",
    "AWS::Connect::User",
    "AWS::Connect::UserHierarchyGroup",
    // AWS Config
    "AWS::Config::AggregationAuthorization",
    "AWS::Config::ConfigRule",
    "AWS::Config::ConfigurationAggregator",
    "AWS::Config::ConfigurationRecorder",
    "AWS::Config::ConformancePack",
    "AWS::Config::DeliveryChannel",
    // Amazon Connect Customer Profiles. The DOMAIN is the container every other resource of
    // that service hangs off, and it is created in the owning service
    // (`super::provisioner`): `CreateDomain` POST /domains/{DomainName}. The namespace's
    // other published types have no entry yet — a catalogued type with no provisioner deploys
    // as declared-only, which would report a stack resource nothing created.
    CUSTOMER_PROFILES_DOMAIN, // CreateDomain
    // AWS Glue DataBrew
    "AWS::DataBrew::Dataset",
    "AWS::DataBrew::Job",
    "AWS::DataBrew::Project",
    "AWS::DataBrew::Recipe",
    "AWS::DataBrew::Ruleset",
    "AWS::DataBrew::Schedule",
    // Amazon DataZone. The governance DOMAIN and the three resources a domain holds — the
    // PROJECT, the ENVIRONMENT PROFILE an environment is created from and the PROJECT PROFILE
    // a project is created from — are each created in the owning control plane
    // (`super::provisioner::datazone_resources`), through that service's own `CreateDomain`,
    // `CreateProject`, `CreateEnvironmentProfile` and `CreateProjectProfile`, and removed by
    // its matching `Delete…`.
    crate::state::provisioner::datazone_resources::DATAZONE_DOMAIN,
    crate::state::provisioner::datazone_resources::DATAZONE_ENVIRONMENT_PROFILE,
    crate::state::provisioner::datazone_resources::DATAZONE_PROJECT,
    crate::state::provisioner::datazone_resources::DATAZONE_PROJECT_PROFILE,
    // AWS DataSync
    "AWS::DataSync::Agent",
    "AWS::DataSync::LocationEFS",
    "AWS::DataSync::LocationFSxWindows",
    "AWS::DataSync::LocationNFS",
    "AWS::DataSync::LocationS3",
    "AWS::DataSync::LocationSMB",
    "AWS::DataSync::Task",
    // Amazon DynamoDB Accelerator
    "AWS::DAX::Cluster",
    "AWS::DAX::ParameterGroup",
    "AWS::DAX::SubnetGroup",
    // AWS Deadline Cloud. The LICENCE ENDPOINT and the METERED PRODUCT of one are created in
    // the owning service (`super::provisioner::deadline_resources`): `CreateLicenseEndpoint`
    // stands the endpoint up and `PutMeteredProduct` binds one published product to it.
    DEADLINE_LICENSE_ENDPOINT,
    DEADLINE_METERED_PRODUCT,
    // Amazon Detective. The behavior graph itself is created in the owning service
    // (`super::provisioner::detective_graphs`): Detective's own `CreateGraph` makes it and
    // draws the ARN the stack publishes.
    DETECTIVE_GRAPH,
    "AWS::Detective::MemberInvitation",
    // AWS Direct Connect. The gateway that connects a set of virtual interfaces to virtual
    // private gateways, and the resiliency group that manages a set of connections as one
    // unit, are both created in the owning service (`super::provisioner`).
    DIRECT_CONNECT_GATEWAY,
    DIRECT_CONNECT_RESILIENCY_GROUP,
    // AWS Directory Service. Both directory types are created in the owning service
    // (`super::provisioner`): `CreateMicrosoftAD` makes an AWS Managed Microsoft AD directory
    // and `CreateDirectory` a Simple AD one.
    DIRECTORY_SERVICE_MICROSOFT_AD,
    DIRECTORY_SERVICE_SIMPLE_AD,
    // Amazon Data Lifecycle Manager. The lifecycle policy itself is created in the owning
    // service (`super::provisioner::dlm_lifecycle_policies`).
    DLM_LIFECYCLE_POLICY,
    // AWS Database Migration Service
    "AWS::DMS::Certificate",
    "AWS::DMS::Endpoint",
    "AWS::DMS::EventSubscription",
    "AWS::DMS::ReplicationInstance",
    "AWS::DMS::ReplicationSubnetGroup",
    "AWS::DMS::ReplicationTask",
    // Amazon DocumentDB. The DB CLUSTER, its member instance, the subnet group, the cluster
    // parameter group, the event notification subscription and the global cluster are created
    // in the owning control plane (`super::provisioner::docdb_resources`), which is served by
    // the one relational front door this emulator mounts for the `rds` signing name:
    // `CreateDBCluster`, `CreateDBInstance`, `CreateDBSubnetGroup`,
    // `CreateDBClusterParameterGroup`, `CreateEventSubscription` and `CreateGlobalCluster`.
    "AWS::DocDB::DBCluster",
    "AWS::DocDB::DBClusterParameterGroup",
    "AWS::DocDB::DBInstance",
    "AWS::DocDB::DBSubnetGroup",
    crate::state::provisioner::docdb_resources::DOCDB_EVENT_SUBSCRIPTION,
    crate::state::provisioner::docdb_resources::DOCDB_GLOBAL_CLUSTER,
    // Amazon DynamoDB
    "AWS::DynamoDB::GlobalTable",
    "AWS::DynamoDB::Table",
    // Amazon EC2
    // The two Client VPN types are the endpoint AWS Client VPN terminates sessions at and an
    // ingress authorization rule of one, both created in that service
    // (`super::provisioner::client_vpn`).
    EC2_CLIENT_VPN_AUTHORIZATION_RULE,
    EC2_CLIENT_VPN_ENDPOINT,
    "AWS::EC2::CustomerGateway",
    "AWS::EC2::DHCPOptions",
    "AWS::EC2::EC2Fleet",
    "AWS::EC2::EIP",
    "AWS::EC2::EIPAssociation",
    "AWS::EC2::EgressOnlyInternetGateway",
    // The access an ACM for Nitro Enclaves application's IAM role is given to an AWS
    // Certificate Manager certificate, granted in Amazon EC2 itself
    // (`super::provisioner::enclave_certificate_associations`).
    EC2_ENCLAVE_CERTIFICATE_IAM_ROLE_ASSOCIATION,
    "AWS::EC2::FlowLog",
    "AWS::EC2::Host",
    // Amazon VPC IPAM: the IPAM, a scope of one and a pool in a scope, all three created in
    // Amazon EC2 itself (`super::provisioning::ec2_ipam`).
    EC2_IPAM,
    EC2_IPAM_POOL,
    EC2_IPAM_SCOPE,
    "AWS::EC2::Instance",
    // The EC2 INSTANCE CONNECT ENDPOINT a stack declares, created in Amazon EC2 itself
    // (`super::provisioner::ec2_instance_connect_endpoints`) through its own
    // `CreateInstanceConnectEndpoint`.
    EC2_INSTANCE_CONNECT_ENDPOINT,
    "AWS::EC2::InternetGateway",
    "AWS::EC2::KeyPair",
    "AWS::EC2::LaunchTemplate",
    "AWS::EC2::NatGateway",
    "AWS::EC2::NetworkAcl",
    "AWS::EC2::NetworkAclEntry",
    "AWS::EC2::NetworkInterface",
    "AWS::EC2::NetworkInterfaceAttachment",
    // The PLACEMENT GROUP a stack declares, created in Amazon EC2 itself
    // (`super::provisioner::ec2_placement_groups`) through its own `CreatePlacementGroup`.
    EC2_PLACEMENT_GROUP,
    "AWS::EC2::PrefixList",
    "AWS::EC2::Route",
    "AWS::EC2::RouteTable",
    "AWS::EC2::SecurityGroup",
    "AWS::EC2::SecurityGroupEgress",
    "AWS::EC2::SecurityGroupIngress",
    "AWS::EC2::SpotFleet",
    "AWS::EC2::Subnet",
    "AWS::EC2::SubnetNetworkAclAssociation",
    "AWS::EC2::SubnetRouteTableAssociation",
    "AWS::EC2::TransitGateway",
    "AWS::EC2::TransitGatewayAttachment",
    "AWS::EC2::TransitGatewayConnect",
    "AWS::EC2::TransitGatewayMulticastDomain",
    "AWS::EC2::TransitGatewayMulticastDomainAssociation",
    "AWS::EC2::TransitGatewayMulticastGroupMember",
    "AWS::EC2::TransitGatewayMulticastGroupSource",
    "AWS::EC2::TransitGatewayPeeringAttachment",
    "AWS::EC2::TransitGatewayRoute",
    "AWS::EC2::TransitGatewayRouteTable",
    "AWS::EC2::TransitGatewayRouteTableAssociation",
    "AWS::EC2::TransitGatewayRouteTablePropagation",
    "AWS::EC2::TransitGatewayVpcAttachment",
    "AWS::EC2::VPC",
    "AWS::EC2::VPCCidrBlock",
    "AWS::EC2::VPCDHCPOptionsAssociation",
    "AWS::EC2::VPCEndpoint",
    "AWS::EC2::VPCEndpointService",
    "AWS::EC2::VPCGatewayAttachment",
    "AWS::EC2::VPCPeeringConnection",
    // The Site-to-Site VPN connection a stack declares, created in Amazon EC2 itself
    // (`super::provisioning::ec2_vpn_connection`).
    EC2_VPN_CONNECTION,
    "AWS::EC2::VPNGateway",
    "AWS::EC2::Volume",
    "AWS::EC2::VolumeAttachment",
    // Amazon ECR, private registry and public gallery
    "AWS::ECR::PublicRepository",
    "AWS::ECR::PullThroughCacheRule",
    // ONE entry of the private registry's pull-time-update exclusion list: the IAM principal
    // Amazon ECR records no image pull time for, registered in that registry itself
    // (`super::provisioner`).
    ECR_PULL_TIME_UPDATE_EXCLUSION,
    // The resource-based POLICY of that private registry, written in Amazon ECR itself
    // (`super::provisioner`) through the one call that writes it.
    ECR_REGISTRY_POLICY,
    // The SCANNING configuration of that private registry, written in Amazon ECR itself
    // (`super::provisioner`) through the call documented to create or update it.
    ECR_REGISTRY_SCANNING_CONFIGURATION,
    // ...and its REPLICATION configuration, written there through the one call that writes it.
    ECR_REPLICATION_CONFIGURATION,
    "AWS::ECR::Repository",
    // The standing instruction that configures every repository that registry creates for
    // itself under one namespace prefix, registered there through that registry's own create
    // (`super::provisioner`).
    super::provisioner::ECR_REPOSITORY_CREATION_TEMPLATE,
    // The signing configuration of that private registry, which this emulator creates in
    // Amazon ECR itself (`super::provisioner`) through the call documented to create or update
    // it.
    ECR_SIGNING_CONFIGURATION,
    // Amazon ECS
    "AWS::ECS::CapacityProvider",
    "AWS::ECS::Cluster",
    "AWS::ECS::ClusterCapacityProviderAssociations",
    "AWS::ECS::PrimaryTaskSet",
    "AWS::ECS::Service",
    "AWS::ECS::TaskDefinition",
    "AWS::ECS::TaskSet",
    // Amazon EFS
    "AWS::EFS::AccessPoint",
    "AWS::EFS::FileSystem",
    "AWS::EFS::MountTarget",
    // Amazon EKS
    "AWS::EKS::AccessEntry",
    "AWS::EKS::Addon",
    // The managed CAPABILITY a cluster runs one piece of Amazon EKS-managed software as
    // ("Capabilities provide fully managed capabilities to build and scale with Kubernetes…
    // Amazon EKS provisions and manages the infrastructure required to run the capability
    // outside of your cluster", `CreateCapability`), and the cluster CERTIFICATE AUTHORITY a
    // template appends as the successor signer of its control plane
    // ([`super::provisioner::eks_capabilities`] provisions both).
    "AWS::EKS::Capability",
    "AWS::EKS::CertificateAuthority",
    "AWS::EKS::Cluster",
    "AWS::EKS::FargateProfile",
    "AWS::EKS::IdentityProviderConfig",
    "AWS::EKS::Nodegroup",
    "AWS::EKS::PodIdentityAssociation",
    // Amazon EMR
    "AWS::EMR::Cluster",
    "AWS::EMR::InstanceFleetConfig",
    "AWS::EMR::InstanceGroupConfig",
    "AWS::EMR::SecurityConfiguration",
    "AWS::EMR::Step",
    "AWS::EMR::Studio",
    "AWS::EMR::StudioSessionMapping",
    // Amazon EMR on EKS. The virtual cluster is created in the owning service
    // (`super::provisioner::emr_containers_virtual_clusters`), which mints the id every later
    // call on one takes.
    crate::state::provisioner::emr_containers_virtual_clusters::EMRCONTAINERS_VIRTUAL_CLUSTER,
    // ...and the two TEMPLATES a stack declares beside one, each created in the owning service
    // too (`super::provisioner::emr_containers_estate`): the job template a job run is started
    // from, and the security configuration a virtual cluster runs under.
    crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_JOB_TEMPLATE,
    crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_SECURITY_CONFIGURATION,
    // Amazon EMR Serverless
    "AWS::EMRServerless::Application",
    // Amazon ElastiCache
    "AWS::ElastiCache::CacheCluster",
    "AWS::ElastiCache::ParameterGroup",
    "AWS::ElastiCache::ReplicationGroup",
    "AWS::ElastiCache::SecurityGroup",
    "AWS::ElastiCache::ServerlessCache",
    "AWS::ElastiCache::SubnetGroup",
    "AWS::ElastiCache::User",
    "AWS::ElastiCache::UserGroup",
    // AWS Elastic Beanstalk
    "AWS::ElasticBeanstalk::Application",
    "AWS::ElasticBeanstalk::ApplicationVersion",
    "AWS::ElasticBeanstalk::ConfigurationTemplate",
    "AWS::ElasticBeanstalk::Environment",
    // Elastic Load Balancing, classic and v2
    "AWS::ElasticLoadBalancing::LoadBalancer",
    "AWS::ElasticLoadBalancingV2::Listener",
    "AWS::ElasticLoadBalancingV2::ListenerCertificate",
    "AWS::ElasticLoadBalancingV2::ListenerRule",
    "AWS::ElasticLoadBalancingV2::LoadBalancer",
    "AWS::ElasticLoadBalancingV2::TargetGroup",
    "AWS::ElasticLoadBalancingV2::TrustStore",
    // The REVOCATION FILE a template adds to one of those trust stores, added in Elastic Load
    // Balancing itself (`super::provisioning`): `AddTrustStoreRevocations` puts the certificate
    // revocation list the declaration names in Amazon S3 into the trust store, and
    // `RemoveTrustStoreRevocations` takes it out again.
    crate::state::provisioning::elbv2_trust_store_revocation::ELB_TRUST_STORE_REVOCATION,
    // Amazon OpenSearch Service's predecessor
    "AWS::Elasticsearch::Domain",
    // Amazon EventBridge
    "AWS::Events::ApiDestination",
    "AWS::Events::Archive",
    "AWS::Events::Connection",
    // The GLOBAL ENDPOINT a pair of event buses is published behind, created in EventBridge
    // itself (`super::provisioner`): `CreateEndpoint` makes it, and `Fn::GetAtt` reads the
    // address and the state that service reports for it.
    "AWS::Events::Endpoint",
    "AWS::Events::EventBus",
    "AWS::Events::EventBusPolicy",
    "AWS::Events::Rule",
    // AWS Fault Injection Service: the experiment template, and the configuration one target
    // account takes part in a multi-account experiment under
    // (`super::provisioner::fis_target_account_configurations`).
    "AWS::FIS::ExperimentTemplate",
    FIS_TARGET_ACCOUNT_CONFIGURATION,
    // Amazon FSx
    "AWS::FSx::FileSystem",
    // Amazon GameLift Servers. The custom game server BUILD and the Realtime SCRIPT a
    // template ships game code as are both created in the owning service
    // (`super::provisioner`), from the Amazon S3 storage location the declaration names; the
    // six game-hosting ESTATE types beside them — the routing ALIAS, a custom LOCATION, a
    // hosting FLEET, a game session QUEUE, a matchmaking RULE SET and a matchmaking
    // CONFIGURATION — are created there too (`super::provisioner::gamelift_estate`).
    GAMELIFT_ALIAS,
    GAMELIFT_BUILD,
    GAMELIFT_FLEET,
    GAMELIFT_GAME_SESSION_QUEUE,
    GAMELIFT_LOCATION,
    GAMELIFT_MATCHMAKING_CONFIGURATION,
    GAMELIFT_MATCHMAKING_RULE_SET,
    GAMELIFT_SCRIPT,
    // AWS Global Accelerator
    global_accelerator::GLOBALACCELERATOR_ACCELERATOR,
    global_accelerator::GLOBALACCELERATOR_CROSS_ACCOUNT_ATTACHMENT,
    global_accelerator::GLOBALACCELERATOR_ENDPOINT_GROUP,
    global_accelerator::GLOBALACCELERATOR_LISTENER,
    // AWS Glue
    "AWS::Glue::Classifier",
    "AWS::Glue::Connection",
    "AWS::Glue::Crawler",
    "AWS::Glue::Database",
    "AWS::Glue::Job",
    "AWS::Glue::Partition",
    "AWS::Glue::Registry",
    "AWS::Glue::Schema",
    "AWS::Glue::SecurityConfiguration",
    "AWS::Glue::Table",
    // The eight further AWS Glue types a template declares, each created in AWS Glue itself
    // (`super::provisioner`): the ONE encryption configuration of a Data Catalog, a connector
    // registration, the pattern sensitive-data detection recognises an entity by, the rules a
    // data-quality run checks a table against, a Hive-compatible function of a catalog
    // database, the processing properties of an integration resource, and a version of a
    // registered schema with the metadata pairs put on it.
    crate::state::provisioner::glue_catalog_encryption::GLUE_DATA_CATALOG_ENCRYPTION_SETTINGS,
    crate::state::provisioner::glue_connections::GLUE_CONNECTION_TYPE,
    crate::state::provisioner::glue_data_quality::GLUE_CUSTOM_ENTITY_TYPE,
    crate::state::provisioner::glue_data_quality::GLUE_DATA_QUALITY_RULESET,
    crate::state::provisioner::glue_integration_properties::GLUE_INTEGRATION_RESOURCE_PROPERTY,
    crate::state::provisioner::glue_schema_registry::GLUE_SCHEMA_VERSION,
    crate::state::provisioner::glue_schema_registry::GLUE_SCHEMA_VERSION_METADATA,
    crate::state::provisioner::glue_user_defined_functions::GLUE_USER_DEFINED_FUNCTION,
    // The optimizer of one of those tables, created in AWS Glue itself
    // (`super::provisioner`): the compaction, retention or orphan-file-deletion optimizer a
    // template declares on an open-table-format table.
    GLUE_TABLE_OPTIMIZER,
    "AWS::Glue::Trigger",
    "AWS::Glue::Workflow",
    // Amazon Managed Grafana — the type a workspace is declared as
    // (`super::provisioner` creates it in that service).
    "AWS::Grafana::Workspace",
    // Amazon GuardDuty
    "AWS::GuardDuty::Detector",
    "AWS::GuardDuty::Filter",
    "AWS::GuardDuty::IPSet",
    "AWS::GuardDuty::Master",
    "AWS::GuardDuty::Member",
    "AWS::GuardDuty::ThreatIntelSet",
    // AWS HealthImaging. The medical-imaging data store is created in the owning service
    // (`super::provisioner::health_imaging_datastores`), which mints the `DatastoreId` every
    // later call on a store takes.
    crate::state::provisioner::health_imaging_datastores::HEALTH_IMAGING_DATASTORE,
    // AWS HealthLake. The FHIR data store and the data transformation profile are both
    // created in the owning service (`super::provisioner::healthlake_resources`), which mints
    // each resource's own identifier.
    HEALTHLAKE_DATA_TRANSFORMATION_PROFILE,
    HEALTHLAKE_FHIR_DATASTORE,
    // AWS IAM — the catalogue the capability rule draws on too
    // (`super::template::required_capabilities`).
    "AWS::IAM::AccessKey",
    "AWS::IAM::Group",
    "AWS::IAM::GroupPolicy",
    "AWS::IAM::InstanceProfile",
    "AWS::IAM::ManagedPolicy",
    "AWS::IAM::OIDCProvider",
    "AWS::IAM::Policy",
    "AWS::IAM::Role",
    "AWS::IAM::RolePolicy",
    "AWS::IAM::SAMLProvider",
    "AWS::IAM::ServerCertificate",
    "AWS::IAM::ServiceLinkedRole",
    "AWS::IAM::User",
    "AWS::IAM::UserPolicy",
    "AWS::IAM::UserToGroupAddition",
    "AWS::IAM::VirtualMFADevice",
    // Amazon Inspector. The finding FILTER and the code-security SCAN CONFIGURATION are both
    // created in the owning service (`super::provisioner::inspectorv2_resources`), which mints
    // each resource's own ARN: `CreateFilter` POST /filters/create and
    // `CreateCodeSecurityScanConfiguration` POST /codesecurity/scan-configuration/create. The
    // namespace is spelled as the resource reference publishes it (`InspectorV2`) rather than
    // as that model's own `cloudFormationName` (`Inspector2`), because the type is what a
    // template spells.
    INSPECTORV2_CODE_SECURITY_SCAN_CONFIGURATION,
    INSPECTORV2_FILTER,
    // EC2 Image Builder. The COMPONENT a recipe installs, the CONTAINER RECIPE that describes
    // the image, the INFRASTRUCTURE CONFIGURATION the build runs on, the DISTRIBUTION
    // CONFIGURATION the output is published through and the IMAGE PIPELINE that ties them
    // together are each created in the owning service
    // (`super::provisioner::imagebuilder_resources`) by its own `CreateComponent`,
    // `CreateContainerRecipe`, `CreateInfrastructureConfiguration`,
    // `CreateDistributionConfiguration` and `CreateImagePipeline`. The namespace is spelled as
    // the resource reference publishes it (`ImageBuilder`) rather than as that model's own
    // `cloudFormationName` (`Imagebuilder`), because the type is what a template spells. The
    // namespace's other published types have no entry yet — a catalogued type with no
    // provisioner deploys as declared-only, which would report a stack resource nothing
    // created.
    IMAGEBUILDER_COMPONENT,
    IMAGEBUILDER_CONTAINER_RECIPE,
    IMAGEBUILDER_DISTRIBUTION_CONFIGURATION,
    IMAGEBUILDER_IMAGE_PIPELINE,
    IMAGEBUILDER_INFRASTRUCTURE_CONFIGURATION,
    // IAM Identity Center's IDENTITY STORE. The GROUP and the MEMBERSHIP that puts a member in
    // one are both created in the owning service
    // (`super::provisioning::identitystore_resources`), whose `CreateGroup` and
    // `CreateGroupMembership` mint the identifier each resource is addressed by. The
    // namespace's other published type (the identity store's USER) has no entry yet — a
    // catalogued type with no provisioner deploys as declared-only, which would report a stack
    // resource nothing created.
    crate::state::provisioning::identitystore_resources::IDENTITYSTORE_GROUP,
    crate::state::provisioning::identitystore_resources::IDENTITYSTORE_GROUP_MEMBERSHIP,
    // AWS IoT
    "AWS::IoT::Authorizer",
    "AWS::IoT::Certificate",
    // The STREAM that delivers a file to a device in chunks and the over-the-air UPDATE
    // deployed from one are each created in the owning service
    // (`super::provisioning::iot_ota_resources`) by its own `CreateStream` and
    // `CreateOTAUpdate`.
    crate::state::provisioning::iot_ota_resources::IOT_OTA_UPDATE,
    "AWS::IoT::Policy",
    "AWS::IoT::PolicyPrincipalAttachment",
    "AWS::IoT::ProvisioningTemplate",
    "AWS::IoT::RoleAlias",
    crate::state::provisioning::iot_ota_resources::IOT_STREAM,
    "AWS::IoT::Thing",
    "AWS::IoT::ThingPrincipalAttachment",
    "AWS::IoT::TopicRule",
    // AWS IoT Core Device Advisor. A suite definition is the test suite that service's own
    // `CreateSuiteDefinition` records, which `super::provisioner` creates there.
    IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION,
    // AWS IoT SiteWise. An asset model is the standardized definition every asset of a kind is
    // created from, which `super::provisioner` creates in that service itself through its own
    // `CreateAssetModel`. The namespace's other published types have no entry yet — a
    // catalogued type with no provisioner deploys as declared-only, which would report a stack
    // resource nothing created.
    IOTSITEWISE_ASSET_MODEL,
    // Amazon CloudWatch Internet Monitor. A monitor is the observation of an application's
    // city-networks that service's own `CreateMonitor` makes, which `super::provisioner` creates
    // there. The namespace publishes no other resource type.
    crate::state::provisioner::internetmonitor_monitors::INTERNETMONITOR_MONITOR,
    // AWS Key Management Service
    "AWS::KMS::Alias",
    "AWS::KMS::Key",
    "AWS::KMS::ReplicaKey",
    // Amazon Interactive Video Service
    // Amazon Interactive Video Service low-latency streaming. The channel, the stream key a
    // publisher presents for it, the playback key pair a private channel's tokens are checked
    // against, the recording configuration its recordings are written through and the playback
    // restriction policy its playback is constrained by are each created in the owning service
    // (`super::provisioner`), which publishes these resource types under the `IVS` namespace
    // its model's own `awsService.cloudFormationName` fixes — the same namespace the real-time
    // types below are published under.
    IVS_CHANNEL,
    IVS_PLAYBACK_KEY_PAIR,
    IVS_RECORDING_CONFIGURATION,
    IVS_STREAM_KEY,
    IVS_PLAYBACK_RESTRICTION_POLICY,
    // Amazon IVS real-time streaming (stages). The encoder configuration, the public key, the
    // stage, the ingest configuration and the storage configuration are each created in the
    // owning service (`super::provisioner`), which is the real-time control plane that
    // publishes resource types under this same `IVS` namespace (its model's own
    // `awsService.cloudFormationName`).
    IVS_ENCODER_CONFIGURATION,
    IVS_PUBLIC_KEY,
    IVS_STAGE,
    IVS_INGEST_CONFIGURATION,
    IVS_STORAGE_CONFIGURATION,
    // Amazon IVS Chat. The chat room and the logging configuration chat activity is written
    // to are each created in the owning service (`super::provisioner`), which publishes its
    // resource types under the `IVSChat` namespace its model's own
    // `awsService.cloudFormationName` fixes.
    IVSCHAT_ROOM,
    IVSCHAT_LOGGING_CONFIGURATION,
    // Amazon Kendra
    "AWS::Kendra::DataSource",
    "AWS::Kendra::Faq",
    "AWS::Kendra::Index",
    // Amazon Kinesis Data Streams and Managed Service for Apache Flink. The data stream, the
    // delivery channel, the enhanced-fan-out consumer and the resource-based policy are each
    // created in the owning service (`super::provisioner`), which publishes resource types
    // under this namespace.
    "AWS::Kinesis::Stream",
    KINESIS_CHANNEL,
    KINESIS_RESOURCE_POLICY,
    KINESIS_STREAM_CONSUMER,
    // The Managed Service for Apache Flink application and the ENHANCED SNAPSHOT of one, both
    // created in the owning service (`super::provisioner::kinesisanalyticsv2_applications`).
    KINESISANALYTICSV2_APPLICATION,
    KINESISANALYTICSV2_SNAPSHOT,
    // Amazon Kinesis Video Streams. The video stream and the WebRTC signaling channel are both
    // created in the owning service (`super::provisioner`), which is what that namespace
    // publishes resource types for.
    KINESISVIDEO_STREAM,
    KINESISVIDEO_SIGNALING_CHANNEL,
    // Amazon Data Firehose
    "AWS::KinesisFirehose::DeliveryStream",
    // AWS Lake Formation
    "AWS::LakeFormation::DataLakeSettings",
    // The cell-level filter on a Data Catalog table, created in the owning service
    // (`super::provisioner`), which keys one by the catalog, the database, the table and the
    // filter's own name.
    LAKEFORMATION_DATA_CELLS_FILTER,
    "AWS::LakeFormation::Permissions",
    "AWS::LakeFormation::PrincipalPermissions",
    "AWS::LakeFormation::Resource",
    // AWS Lambda
    "AWS::Lambda::Alias",
    "AWS::Lambda::CodeSigningConfig",
    "AWS::Lambda::EventInvokeConfig",
    "AWS::Lambda::EventSourceMapping",
    "AWS::Lambda::Function",
    "AWS::Lambda::LayerVersion",
    "AWS::Lambda::LayerVersionPermission",
    "AWS::Lambda::Permission",
    "AWS::Lambda::ResourcePolicy",
    "AWS::Lambda::Url",
    "AWS::Lambda::Version",
    // Amazon Lex
    "AWS::Lex::Bot",
    "AWS::Lex::BotAlias",
    "AWS::Lex::BotVersion",
    "AWS::Lex::ResourcePolicy",
    // AWS License Manager. The license configuration, the license and the grant are each
    // created in the owning service (`super::provisioner::license_manager`), through that
    // service's own `CreateLicenseConfiguration`, `CreateLicense` and `CreateGrant`, and removed
    // by its matching `Delete…`; all three type names live beside those arms. The namespace
    // segment is that model's own `awsService.cloudFormationName` (`LicenseManager`).
    crate::state::provisioner::license_manager::LICENSEMANAGER_GRANT,
    crate::state::provisioner::license_manager::LICENSEMANAGER_LICENSE,
    crate::state::provisioner::license_manager::LICENSEMANAGER_LICENSE_CONFIGURATION,
    // Amazon Location Service. Every one of these is created in the owning service
    // (`super::provisioner::location_resources`), which keys a resource by the name its
    // declaration states; the API KEY is the credential a browser client presents instead of
    // signing its calls, and the TRACKER CONSUMER is the association between a tracker and the
    // geofence collection that evaluates the positions written to it.
    LOCATION_API_KEY,
    LOCATION_GEOFENCE_COLLECTION,
    LOCATION_MAP,
    LOCATION_PLACE_INDEX,
    LOCATION_ROUTE_CALCULATOR,
    LOCATION_TRACKER,
    LOCATION_TRACKER_CONSUMER,
    // Amazon CloudWatch Logs
    "AWS::Logs::Destination",
    "AWS::Logs::LogGroup",
    "AWS::Logs::LogStream",
    "AWS::Logs::MetricFilter",
    "AWS::Logs::QueryDefinition",
    "AWS::Logs::ResourcePolicy",
    "AWS::Logs::SubscriptionFilter",
    // Amazon MSK
    "AWS::MSK::BatchScramSecret",
    "AWS::MSK::Cluster",
    // The resource-based policy on such a cluster, attached in the owning service
    // (`super::provisioner`), which keys it by the cluster its declaration names.
    MSK_CLUSTER_POLICY,
    "AWS::MSK::Configuration",
    "AWS::MSK::Replicator",
    "AWS::MSK::ServerlessCluster",
    "AWS::MSK::VpcConnection",
    // Amazon Managed Workflows for Apache Airflow. The environment itself is created in the
    // owning service (`super::provisioner`), which is the one resource type that namespace
    // publishes.
    MWAA_ENVIRONMENT,
    // Amazon Macie
    "AWS::Macie::AllowList",
    "AWS::Macie::CustomDataIdentifier",
    "AWS::Macie::FindingsFilter",
    "AWS::Macie::Session",
    // AWS Elemental MediaConnect. The flow and the entitlements, outputs, sources, media
    // streams and VPC interfaces of one, the bridges and gateways of a hybrid deployment, and
    // the router network interfaces, inputs, outputs and source endpoints of the router estate:
    // the types the CloudFormation resource and property type reference lists under
    // `AWS::MediaConnect::`. Ten of them are created in the owning service
    // (`super::provisioning::mediaconnect_resources`): the flow and the four resources attached
    // to one, the gateway, and the whole router estate.
    "AWS::MediaConnect::Bridge",
    "AWS::MediaConnect::BridgeOutput",
    "AWS::MediaConnect::BridgeSource",
    crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_FLOW,
    "AWS::MediaConnect::FlowEntitlement",
    crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_FLOW_MEDIA_STREAM,
    crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_FLOW_OUTPUT,
    crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_FLOW_SOURCE,
    crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_FLOW_VPC_INTERFACE,
    crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_GATEWAY,
    crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_ROUTER_INPUT,
    crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_ROUTER_NETWORK_INTERFACE,
    crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_ROUTER_OUTPUT,
    crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_SOURCE_ENDPOINT,
    // AWS Elemental MediaConvert, MediaLive and MediaPackage. The certificate association
    // is the trust between an ACM certificate and the account's MediaConvert service, made
    // in the owning service (`super::provisioner`).
    MEDIACONVERT_CERTIFICATE_ASSOCIATION,
    "AWS::MediaConvert::JobTemplate",
    "AWS::MediaConvert::Preset",
    "AWS::MediaConvert::Queue",
    // Eleven of the MediaLive types are created in the owning service
    // (`super::provisioning::medialive_resources`): the two monitoring template families and the
    // signal map over them, the MediaLive Anywhere network, cluster and channel placement group,
    // the SDI source an SDI input reads, and the INPUT and the CHANNEL a live-video workflow is
    // made of.
    crate::state::provisioning::medialive_resources::MEDIALIVE_CHANNEL,
    crate::state::provisioning::medialive_resources::MEDIALIVE_CHANNEL_PLACEMENT_GROUP,
    crate::state::provisioning::medialive_resources::MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE,
    crate::state::provisioning::medialive_resources::MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP,
    crate::state::provisioning::medialive_resources::MEDIALIVE_CLUSTER,
    crate::state::provisioning::medialive_resources::MEDIALIVE_EVENTBRIDGE_RULE_TEMPLATE,
    crate::state::provisioning::medialive_resources::MEDIALIVE_EVENTBRIDGE_RULE_TEMPLATE_GROUP,
    crate::state::provisioning::medialive_resources::MEDIALIVE_INPUT,
    "AWS::MediaLive::InputSecurityGroup",
    crate::state::provisioning::medialive_resources::MEDIALIVE_NETWORK,
    crate::state::provisioning::medialive_resources::MEDIALIVE_SDI_SOURCE,
    crate::state::provisioning::medialive_resources::MEDIALIVE_SIGNAL_MAP,
    "AWS::MediaPackage::Channel",
    "AWS::MediaPackage::OriginEndpoint",
    // AWS Elemental MediaPackage v2. All five are created in the owning service
    // (`super::provisioner`): `CreateChannelGroup`, `CreateChannel`, `PutChannelPolicy`,
    // `CreateOriginEndpoint` and `PutOriginEndpointPolicy`.
    MEDIAPACKAGEV2_CHANNEL_GROUP,
    MEDIAPACKAGEV2_CHANNEL,
    MEDIAPACKAGEV2_CHANNEL_POLICY,
    MEDIAPACKAGEV2_ORIGIN_ENDPOINT,
    MEDIAPACKAGEV2_ORIGIN_ENDPOINT_POLICY,
    // AWS Elemental MediaTailor: the channel assembly resources — a channel, the access policy
    // of one channel, a source location and the live and VOD sources under it — and the
    // playback configuration an ad-insertion session is served from. The handler block each of
    // their providers declares is the workspace's one record of it
    // (`::service_common::cfn_provisioning`), so the registry that REPORTS a type's `handlers`
    // and the API that acts through them cannot disagree about one of these types.
    "AWS::MediaTailor::Channel",
    "AWS::MediaTailor::ChannelPolicy",
    "AWS::MediaTailor::LiveSource",
    "AWS::MediaTailor::PlaybackConfiguration",
    "AWS::MediaTailor::SourceLocation",
    "AWS::MediaTailor::VodSource",
    // Amazon MemoryDB
    "AWS::MemoryDB::ACL",
    "AWS::MemoryDB::Cluster",
    "AWS::MemoryDB::ParameterGroup",
    "AWS::MemoryDB::SubnetGroup",
    "AWS::MemoryDB::User",
    // Amazon Neptune. The DB CLUSTER, the parameter groups of either level, the subnet group,
    // the event notification subscription and the global database are created in the owning
    // control plane (`super::provisioner`), which is served by the one relational front door
    // this emulator mounts for the `rds` signing name: `CreateDBCluster`,
    // `CreateDBClusterParameterGroup`, `CreateDBParameterGroup`, `CreateDBSubnetGroup`,
    // `CreateEventSubscription` and `CreateGlobalCluster`.
    NEPTUNE_DB_CLUSTER,
    NEPTUNE_DB_CLUSTER_PARAMETER_GROUP,
    "AWS::Neptune::DBInstance",
    NEPTUNE_DB_PARAMETER_GROUP,
    NEPTUNE_DB_SUBNET_GROUP,
    crate::state::provisioner::neptune_relational::NEPTUNE_EVENT_SUBSCRIPTION,
    NEPTUNE_GLOBAL_CLUSTER,
    // Neptune Analytics — a different service from Amazon Neptune above, reached by the
    // `neptune-graph` signing name. Both types are created in the owning service
    // (`super::provisioner`): `CreateGraph` POST /graphs and `CreateGraphSnapshot` POST
    // /snapshots.
    NEPTUNE_GRAPH_GRAPH,          // CreateGraph
    NEPTUNE_GRAPH_GRAPH_SNAPSHOT, // CreateGraphSnapshot
    // AWS Network Firewall
    "AWS::NetworkFirewall::Firewall",
    "AWS::NetworkFirewall::FirewallPolicy",
    "AWS::NetworkFirewall::LoggingConfiguration",
    "AWS::NetworkFirewall::RuleGroup",
    // AWS Network Manager. The global network, the site, the device and the link are created in
    // the owning service (`super::provisioner::network_manager`) — `CreateGlobalNetwork` POST
    // /global-networks and its matching `Create…` under that global network — as are the
    // device-to-device CONNECTION and the three bindings a template declares over them:
    // `AssociateLink`, `RegisterTransitGateway` and `AssociateCustomerGateway`.
    crate::state::provisioner::network_manager::NETWORKMANAGER_DEVICE,
    crate::state::provisioner::network_manager::NETWORKMANAGER_GLOBAL_NETWORK,
    crate::state::provisioner::network_manager::NETWORKMANAGER_LINK,
    crate::state::provisioner::network_manager::NETWORKMANAGER_SITE,
    crate::state::provisioner::network_manager::NETWORKMANAGER_CONNECTION,
    crate::state::provisioner::network_manager::NETWORKMANAGER_CUSTOMER_GATEWAY_ASSOCIATION,
    crate::state::provisioner::network_manager::NETWORKMANAGER_LINK_ASSOCIATION,
    crate::state::provisioner::network_manager::NETWORKMANAGER_TRANSIT_GATEWAY_REGISTRATION,
    // AWS Network Security Manager. All four entities are created in the owning service
    // (`super::provisioner`): `CreateRule` POST /rules, `CreateTemplate` POST /templates,
    // `CreatePolicy` POST /policies and `CreateScope` POST /scopes.
    NETWORK_SECURITY_MANAGER_RULE,
    NETWORK_SECURITY_MANAGER_TEMPLATE,
    NETWORK_SECURITY_MANAGER_POLICY,
    NETWORK_SECURITY_MANAGER_SCOPE,
    // AWS HealthOmics. The RUN GROUP is the quota a set of workflow runs shares, and it is
    // created in the owning service (`super::provisioner`): `CreateRunGroup` POST /runGroup.
    OMICS_RUN_GROUP, // CreateRunGroup
    // The two HealthOmics STORES, the run cache and the workflow and workflow VERSION, each
    // created in the owning service (`super::provisioner::omics_resources`):
    // `CreateReferenceStore` POST /referencestore, `CreateSequenceStore` POST /sequencestore,
    // `CreateRunCache` POST /runCache, `CreateWorkflow` POST /workflow and
    // `CreateWorkflowVersion` POST /workflow/{workflowId}/version. The namespace's other
    // published types have no entry yet — a catalogued type with no provisioner deploys as
    // declared-only, which would report a stack resource nothing created.
    crate::state::provisioner::omics_resources::OMICS_REFERENCE_STORE,
    crate::state::provisioner::omics_resources::OMICS_SEQUENCE_STORE,
    crate::state::provisioner::omics_resources::OMICS_RUN_CACHE,
    crate::state::provisioner::omics_resources::OMICS_WORKFLOW,
    crate::state::provisioner::omics_resources::OMICS_WORKFLOW_VERSION,
    // Amazon OpenSearch Serverless
    "AWS::OpenSearchServerless::AccessPolicy",
    "AWS::OpenSearchServerless::Collection",
    "AWS::OpenSearchServerless::SecurityConfig",
    "AWS::OpenSearchServerless::SecurityPolicy",
    "AWS::OpenSearchServerless::VpcEndpoint",
    // Amazon OpenSearch Service
    "AWS::OpenSearchService::Domain",
    // AWS Organizations
    "AWS::Organizations::Account",
    "AWS::Organizations::Organization",
    "AWS::Organizations::OrganizationalUnit",
    "AWS::Organizations::Policy",
    // Amazon Personalize. The dataset group, the schema, the dataset and the event tracker are
    // created in the owning service (`super::provisioner::personalize_resources`) through that
    // service's own `CreateDatasetGroup`, `CreateSchema`, `CreateDataset` and
    // `CreateEventTracker`; a SOLUTION is catalogued but left declared-only, that service's own
    // `DeleteSolution` being a scaffold stub, so a stack that created one could not take it
    // down again.
    crate::state::provisioner::personalize_resources::PERSONALIZE_DATASET,
    crate::state::provisioner::personalize_resources::PERSONALIZE_DATASET_GROUP,
    crate::state::provisioner::personalize_resources::PERSONALIZE_EVENT_TRACKER,
    crate::state::provisioner::personalize_resources::PERSONALIZE_SCHEMA,
    "AWS::Personalize::Solution",
    // Amazon Pinpoint
    "AWS::Pinpoint::App",
    "AWS::Pinpoint::Campaign",
    "AWS::Pinpoint::Segment",
    // Amazon EventBridge Pipes
    "AWS::Pipes::Pipe",
    // Amazon Polly. A lexicon is the PLS pronunciation document that service's own
    // `PutLexicon` stores under a name, which `super::provisioner` stores there.
    POLLY_LEXICON,
    // Amazon QLDB
    "AWS::QLDB::Ledger",
    "AWS::QLDB::Stream",
    // Amazon QuickSight
    "AWS::QuickSight::Analysis",
    "AWS::QuickSight::Dashboard",
    "AWS::QuickSight::DataSet",
    "AWS::QuickSight::DataSource",
    "AWS::QuickSight::Template",
    "AWS::QuickSight::Theme",
    // AWS Resource Access Manager. The resource share, the customer managed permission and
    // the attachment of one to the other are all created in the owning service
    // (`super::provisioner`), through that service's own `CreateResourceShare`,
    // `CreatePermission` and `AssociateResourceSharePermission`.
    crate::state::provisioner::ram_resource_sharing::RAM_RESOURCE_SHARE,
    crate::state::provisioner::ram_resource_sharing::RAM_PERMISSION,
    crate::state::provisioner::ram_resource_sharing::RAM_PERMISSION_ASSOCIATION,
    // Amazon RDS
    "AWS::RDS::ClusterSnapshot",
    "AWS::RDS::DBCluster",
    "AWS::RDS::DBClusterEndpoint",
    "AWS::RDS::DBClusterParameterGroup",
    "AWS::RDS::DBInstance",
    "AWS::RDS::DBParameterGroup",
    "AWS::RDS::DBProxy",
    "AWS::RDS::DBProxyTargetGroup",
    "AWS::RDS::DBSecurityGroup",
    "AWS::RDS::DBSnapshot",
    "AWS::RDS::DBSubnetGroup",
    // The event notification subscription is created in the owning service
    // (`super::provisioner`), through that service's own `CreateEventSubscription`.
    crate::state::provisioner::rds_event_subscriptions::RDS_EVENT_SUBSCRIPTION,
    "AWS::RDS::GlobalCluster",
    "AWS::RDS::OptionGroup",
    // Amazon CloudWatch RUM
    "AWS::RUM::AppMonitor",
    // Recycle Bin. The retention rule is created in the owning service
    // (`super::provisioner`), through that service's own `CreateRule`.
    RBIN_RULE,
    // Amazon Redshift. The snapshot copy grant, the event notification subscription, the
    // snapshot schedule, the usage limit, the scheduled action and the manual cluster snapshot
    // are created in the owning service (`super::provisioner`), through that service's own
    // `CreateSnapshotCopyGrant`, `CreateEventSubscription`, `CreateSnapshotSchedule`,
    // `CreateUsageLimit`, `CreateScheduledAction` and `CreateClusterSnapshot`.
    "AWS::Redshift::Cluster",
    "AWS::Redshift::ClusterParameterGroup",
    "AWS::Redshift::ClusterSecurityGroup",
    "AWS::Redshift::ClusterSubnetGroup",
    REDSHIFT_EVENT_SUBSCRIPTION,
    REDSHIFT_SCHEDULED_ACTION,
    REDSHIFT_SNAPSHOT,
    REDSHIFT_SNAPSHOT_COPY_GRANT,
    REDSHIFT_SNAPSHOT_SCHEDULE,
    REDSHIFT_USAGE_LIMIT,
    // Amazon Redshift Serverless — a different service from Amazon Redshift above, reached by
    // the `redshift-serverless` signing name. All three types are created in the owning
    // service (`super::provisioner`), through that service's own `CreateNamespace`,
    // `CreateWorkgroup` and `CreateSnapshot`.
    REDSHIFT_SERVERLESS_NAMESPACE,
    REDSHIFT_SERVERLESS_WORKGROUP,
    REDSHIFT_SERVERLESS_SNAPSHOT,
    // Amazon Rekognition
    "AWS::Rekognition::Collection",
    crate::state::provisioner::rekognition_resources::REKOGNITION_DATASET,
    "AWS::Rekognition::Project",
    "AWS::Rekognition::StreamProcessor",
    // AWS Resilience Hub, V2 surface. The resilience POLICY, the SERVICE, one FUNCTION of such
    // a service, the SYSTEM and one USER JOURNEY of such a system are each created in the
    // owning control plane (`super::provisioner::resiliencehubv2`), through that service's own
    // `CreatePolicy`, `CreateService`, `CreateServiceFunction`, `CreateSystem` and
    // `CreateUserJourney`, and removed by its matching `Delete…`.
    crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_POLICY,
    crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_SERVICE,
    crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_SERVICE_FUNCTION,
    crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_SYSTEM,
    crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_USER_JOURNEY,
    // AWS Resource Groups
    "AWS::ResourceGroups::Group",
    // Amazon Web Services Resource Explorer. The Region's INDEX, one VIEW of that index and the
    // Region's DEFAULT-VIEW ASSOCIATION are each created in the owning service
    // (`super::provisioner::resource_explorer`), through that service's own `CreateIndex`,
    // `CreateView` and `AssociateDefaultView`, and removed by its `DeleteIndex`, `DeleteView`
    // and `DisassociateDefaultView`.
    crate::state::provisioner::resource_explorer::RESOURCE_EXPLORER_INDEX,
    crate::state::provisioner::resource_explorer::RESOURCE_EXPLORER_VIEW,
    crate::state::provisioner::resource_explorer::RESOURCE_EXPLORER_DEFAULT_VIEW_ASSOCIATION,
    // Amazon Route 53 and Route 53 Resolver
    "AWS::Route53::CidrCollection",
    "AWS::Route53::DelegationSet",
    "AWS::Route53::HealthCheck",
    "AWS::Route53::HostedZone",
    "AWS::Route53::KeySigningKey",
    "AWS::Route53::RecordSet",
    "AWS::Route53::RecordSetGroup",
    "AWS::Route53::TrafficPolicy",
    // Amazon Route 53 Resolver: every type of the namespace is named by the constant the
    // return values carry for it, so the catalogue and the provisioner cannot spell one
    // differently.
    ROUTE53RESOLVER_FIREWALL_DOMAIN_LIST,
    ROUTE53RESOLVER_FIREWALL_RULE_GROUP,
    ROUTE53RESOLVER_FIREWALL_RULE_GROUP_ASSOCIATION,
    // The Resolver that runs on an Outpost, the two per-VPC behaviour configurations and the
    // query-logging pair are published types of this namespace too, each created in the
    // owning service (`super::provisioner`): `CreateOutpostResolver`, `UpdateResolverConfig`,
    // `UpdateResolverDnssecConfig`, `CreateResolverQueryLogConfig` and
    // `AssociateResolverQueryLogConfig`.
    ROUTE53RESOLVER_OUTPOST_RESOLVER,
    ROUTE53RESOLVER_CONFIG,
    ROUTE53RESOLVER_DNSSEC_CONFIG,
    ROUTE53RESOLVER_ENDPOINT,
    ROUTE53RESOLVER_QUERY_LOGGING_CONFIG,
    ROUTE53RESOLVER_QUERY_LOGGING_CONFIG_ASSOCIATION,
    ROUTE53RESOLVER_RULE,
    ROUTE53RESOLVER_RULE_ASSOCIATION,
    // Amazon S3
    "AWS::S3::AccessGrant",
    "AWS::S3::AccessGrantsInstance",
    "AWS::S3::AccessGrantsLocation",
    "AWS::S3::AccessPoint",
    "AWS::S3::Bucket",
    "AWS::S3::BucketPolicy",
    "AWS::S3::MultiRegionAccessPoint",
    "AWS::S3::MultiRegionAccessPointPolicy",
    "AWS::S3::StorageLens",
    "AWS::S3::StorageLensGroup",
    // Amazon S3 Files, whose namespace segment is that model's own sdk identity
    // (`smithy_query(query="service_info",
    // model_path="services/service-com-amazonaws-s3files-s3files/smithy-model/\
    // com-amazonaws-s3files-s3files.json")`: `sdkId: S3Files`, `arnNamespace: s3files`). All
    // four are created in the owning control plane
    // (`super::provisioning::s3files_resources`), through that service's own
    // `CreateFileSystem`, `CreateAccessPoint`, `PutFileSystemPolicy` and
    // `CreateMountTarget`.
    S3FILES_ACCESS_POINT,
    S3FILES_FILE_SYSTEM,
    S3FILES_FILE_SYSTEM_POLICY,
    S3FILES_MOUNT_TARGET,
    // Amazon S3 Tables
    "AWS::S3Tables::Namespace",
    "AWS::S3Tables::Table",
    "AWS::S3Tables::TableBucket",
    "AWS::S3Tables::TableBucketPolicy",
    "AWS::S3Tables::TablePolicy",
    // Amazon S3 Vectors, whose namespace segment is that model's own sdk identity
    // (`smithy_query(query="service_info",
    // model_path="services/service-com-amazonaws-s3vectors-s3vectors/smithy-model/\
    // com-amazonaws-s3vectors-s3vectors.json")`: `sdkId: S3Vectors`,
    // `arnNamespace: s3vectors`), beside the sibling bucket variants above.
    "AWS::S3Vectors::Index",
    "AWS::S3Vectors::VectorBucket",
    // Amazon SES
    "AWS::SES::ConfigurationSet",
    // The six resources of that service's API v2 a template declares, each created in the
    // control plane that owns it (`super::provisioner::ses_v2_resources`):
    // `CreateConfigurationSetEventDestination` on the set that holds the destination,
    // `CreateContactList`, `CreateDedicatedIpPool`, `CreateMultiRegionEndpoint`,
    // `CreateTenant`, and the `PutAccountVdmAttributes` that writes the account's own VDM
    // configuration.
    SES_CONFIGURATION_SET_EVENT_DESTINATION,
    SES_CONTACT_LIST,
    SES_DEDICATED_IP_POOL,
    // The email identity is created in the owning service (`super::provisioner`), through
    // that service's own `CreateEmailIdentity`.
    SES_EMAIL_IDENTITY,
    // The five MAIL MANAGER resources of that service, each created in the control plane
    // that owns it (`super::provisioner::ses_mail_manager`): `CreateAddressList`,
    // `CreateArchive`, `CreateRelay`, `CreateRuleSet` and `CreateTrafficPolicy`.
    SES_MAILMANAGER_ADDRESS_LIST,
    SES_MAILMANAGER_ARCHIVE,
    SES_MAILMANAGER_RELAY,
    SES_MAILMANAGER_RULE_SET,
    SES_MAILMANAGER_TRAFFIC_POLICY,
    SES_MULTI_REGION_ENDPOINT,
    "AWS::SES::ReceiptRule",
    "AWS::SES::ReceiptRuleSet",
    "AWS::SES::Template",
    SES_TENANT,
    SES_VDM_ATTRIBUTES,
    // Amazon SNS
    "AWS::SNS::Subscription",
    "AWS::SNS::Topic",
    // The two types that carry a topic's access policy: the one that applies a document to
    // a list of topics, and the one that belongs to a single topic (`TopicArn` plus
    // `PolicyDocument`), which the resource reference publishes beside it.
    "AWS::SNS::TopicInlinePolicy",
    "AWS::SNS::TopicPolicy",
    // Amazon SQS
    "AWS::SQS::Queue",
    // The two types that carry a queue's access policy: the one that applies a document to
    // a list of queues, and the one that belongs to a single queue (`Queue` plus
    // `PolicyDocument`), which the resource reference publishes beside it.
    "AWS::SQS::QueueInlinePolicy",
    "AWS::SQS::QueuePolicy",
    // AWS Systems Manager
    "AWS::SSM::Association",
    "AWS::SSM::Document",
    "AWS::SSM::MaintenanceWindow",
    // The target a maintenance window's tasks run against, which the resource reference
    // publishes beside the window itself and which this emulator registers in that service
    // (`super::provisioner::ssm_maintenance_windows`).
    SSM_MAINTENANCE_WINDOW_TARGET,
    // ...and the task such a window runs, which the resource reference publishes beside them
    // and which this emulator registers in that service too.
    SSM_MAINTENANCE_WINDOW_TASK,
    // The operational work item of OpsCenter, created in that service
    // (`super::provisioner::ssm_ops_items`).
    SSM_OPS_ITEM,
    "AWS::SSM::Parameter",
    "AWS::SSM::PatchBaseline",
    "AWS::SSM::ResourceDataSync",
    // The resource-based policy a Systems Manager resource carries, stored in that service
    // (`super::provisioner::ssm_resource_policies`), and the account-level setting an `Id`
    // names, put in force there (`super::provisioner::ssm_service_settings`).
    SSM_RESOURCE_POLICY,
    SSM_SERVICE_SETTING,
    // AWS Systems Manager Quick Setup. The configuration manager a template declares is
    // created in that service (`super::provisioner::ssm_quicksetup_configuration_managers`),
    // which is where its definitions are deployed from.
    SSM_QUICKSETUP_CONFIGURATION_MANAGER,
    // Amazon SageMaker AI. The fourteen entities of that control plane a stack declares beside
    // its Studio estate and its hosting resources — the experiment and the trial component of
    // one, the three lineage entities, the algorithm, the model package, the hub, the model
    // card, the app image and Studio lifecycle configurations, the Git code repository, the
    // feature group and the AI workload configuration — are each created in that service
    // (`super::provisioning::sagemaker_ai_entities`).
    SAGEMAKER_ACTION,
    SAGEMAKER_AI_WORKLOAD_CONFIG,
    SAGEMAKER_ALGORITHM,
    SAGEMAKER_APP_IMAGE_CONFIG,
    SAGEMAKER_ARTIFACT,
    SAGEMAKER_CODE_REPOSITORY,
    SAGEMAKER_CONTEXT,
    "AWS::SageMaker::Domain",
    "AWS::SageMaker::Endpoint",
    "AWS::SageMaker::EndpointConfig",
    SAGEMAKER_EXPERIMENT,
    SAGEMAKER_FEATURE_GROUP,
    SAGEMAKER_HUB,
    // The custom image a Studio app or an app image configuration runs, created in that
    // control plane (`super::provisioning::sagemaker_image`).
    crate::state::provisioning::sagemaker_image::SAGEMAKER_IMAGE,
    "AWS::SageMaker::Model",
    SAGEMAKER_MODEL_CARD,
    SAGEMAKER_MODEL_PACKAGE,
    "AWS::SageMaker::ModelPackageGroup",
    "AWS::SageMaker::NotebookInstance",
    // The `OnCreate`/`OnStart` shell scripts a notebook instance's `LifecycleConfigName`
    // names, which the resource reference publishes beside the instance itself.
    "AWS::SageMaker::NotebookInstanceLifecycleConfig",
    "AWS::SageMaker::Pipeline",
    // The Studio estate: the domain, a user profile of one and a shared space in one, each
    // created in that control plane (`super::provisioning::sagemaker_studio`).
    SAGEMAKER_SPACE,
    SAGEMAKER_STUDIO_LIFECYCLE_CONFIG,
    SAGEMAKER_TRIAL_COMPONENT,
    "AWS::SageMaker::UserProfile",
    // Amazon EventBridge Scheduler
    "AWS::Scheduler::Schedule",
    "AWS::Scheduler::ScheduleGroup",
    // AWS Secrets Manager
    "AWS::SecretsManager::ResourcePolicy",
    "AWS::SecretsManager::RotationSchedule",
    "AWS::SecretsManager::Secret",
    "AWS::SecretsManager::SecretTargetAttachment",
    // Amazon Web Services Security Agent. An agent space is the space that service's own
    // control plane creates, addressed by the name it was created under and reported with the
    // identifier that plane assigns; Cloud Control API acts on one through this registry
    // record (`service-com-amazonaws-cloudcontrol-cloudapiservice`'s
    // `state::registry_schema`).
    "AWS::SecurityAgent::AgentSpace",
    // AWS Security Hub. The CSPM hub, and the three V2 resources the account's V2
    // subscription is enabled and configured through, each created in that service
    // (`super::provisioner::securityhub_v2`).
    "AWS::SecurityHub::Hub",
    crate::state::provisioner::securityhub_v2::SECURITYHUB_AGGREGATOR_V2,
    crate::state::provisioner::securityhub_v2::SECURITYHUB_AUTOMATION_RULE_V2,
    crate::state::provisioner::securityhub_v2::SECURITYHUB_HUB_V2,
    // AWS Serverless Application Model: the types the `AWS::Serverless-2016-10-31`
    // transform expands. Catalogued because a SAM template declares them directly.
    "AWS::Serverless::Api",
    "AWS::Serverless::Application",
    "AWS::Serverless::Function",
    "AWS::Serverless::HttpApi",
    "AWS::Serverless::LayerVersion",
    "AWS::Serverless::SimpleTable",
    "AWS::Serverless::StateMachine",
    "AWS::Serverless::WebSocketApi",
    // AWS Serverless Application Repository. The application a template publishes is created
    // in that service by its own `CreateApplication`
    // (`super::provisioner::serverlessrepo_applications`).
    crate::state::provisioner::serverlessrepo_applications::SERVERLESSREPO_APPLICATION,
    // AWS Service Catalog. The portfolio, the product and the membership of the one in the
    // other are each created in that service (`super::provisioner::service_catalog`), the five
    // CONSTRAINT types beside them in `super::provisioner::service_catalog_constraints`, and
    // the self-service action and its binding to a product version in
    // `super::provisioner::service_catalog_service_actions`. The TAG OPTION, the binding of one
    // to a portfolio or a product, and the access a portfolio grants a principal are each
    // applied in that service too (`super::provisioner::service_catalog_tag_options`), through
    // its own `CreateTagOption`, `AssociateTagOptionWithResource` and
    // `AssociatePrincipalWithPortfolio`.
    SERVICECATALOG_CLOUDFORMATION_PRODUCT,
    SERVICECATALOG_LAUNCH_NOTIFICATION_CONSTRAINT,
    SERVICECATALOG_LAUNCH_ROLE_CONSTRAINT,
    SERVICECATALOG_LAUNCH_TEMPLATE_CONSTRAINT,
    SERVICECATALOG_PORTFOLIO,
    SERVICECATALOG_PORTFOLIO_PRINCIPAL_ASSOCIATION,
    SERVICECATALOG_PORTFOLIO_PRODUCT_ASSOCIATION,
    SERVICECATALOG_RESOURCE_UPDATE_CONSTRAINT,
    SERVICECATALOG_SERVICE_ACTION,
    SERVICECATALOG_SERVICE_ACTION_ASSOCIATION,
    SERVICECATALOG_STACK_SET_CONSTRAINT,
    SERVICECATALOG_TAG_OPTION,
    SERVICECATALOG_TAG_OPTION_ASSOCIATION,
    // AWS Service Catalog AppRegistry
    "AWS::ServiceCatalogAppRegistry::Application",
    "AWS::ServiceCatalogAppRegistry::AttributeGroup",
    // AWS Cloud Map
    "AWS::ServiceDiscovery::HttpNamespace",
    "AWS::ServiceDiscovery::Instance",
    "AWS::ServiceDiscovery::PrivateDnsNamespace",
    "AWS::ServiceDiscovery::PublicDnsNamespace",
    "AWS::ServiceDiscovery::Service",
    // AWS Shield Advanced
    "AWS::Shield::Protection",
    "AWS::Shield::ProtectionGroup",
    // AWS End User Messaging SMS and Voice. All seven are created in the owning service
    // (`super::provisioner::sms_voice`), through that service's own `CreateConfigurationSet`,
    // `CreateOptOutList`, `CreateProtectConfiguration`, `PutResourcePolicy`,
    // `CreateRcsAgent`, `CreateRegistration` and `CreateRegistrationAttachment`.
    SMSVOICE_CONFIGURATION_SET,
    SMSVOICE_OPT_OUT_LIST,
    SMSVOICE_PROTECT_CONFIGURATION,
    SMSVOICE_RCS_AGENT,
    SMSVOICE_REGISTRATION,
    SMSVOICE_REGISTRATION_ATTACHMENT,
    SMSVOICE_RESOURCE_POLICY,
    // AWS Signer
    "AWS::Signer::ProfilePermission",
    "AWS::Signer::SigningProfile",
    // AWS IAM Identity Center
    "AWS::SSO::Assignment",
    "AWS::SSO::InstanceAccessControlAttributeConfiguration",
    "AWS::SSO::PermissionSet",
    // AWS Step Functions
    "AWS::StepFunctions::Activity",
    "AWS::StepFunctions::StateMachine",
    "AWS::StepFunctions::StateMachineAlias",
    "AWS::StepFunctions::StateMachineVersion",
    // AWS Support Authorization. A SUPPORT PERMIT is the authorization that service's own
    // `CreateSupportPermit` records for a support operator over a named set of actions and
    // resources, which `super::provisioner` creates there and `DeleteSupportPermit` revokes on
    // stack delete.
    SUPPORTAUTHZ_SUPPORT_PERMIT,
    // Amazon CloudWatch Synthetics. The canary and the group are each created in that
    // service (`super::provisioner::synthetics_resources`), so both type names live beside
    // those arms.
    SYNTHETICS_CANARY,
    SYNTHETICS_GROUP,
    // Amazon Timestream
    "AWS::Timestream::Database",
    "AWS::Timestream::Table",
    // Amazon Transcribe. The custom vocabulary, the medical custom vocabulary, the vocabulary
    // filter and the Call Analytics category are each created in the owning service
    // (`super::provisioner::transcribe_resources`), through that service's own
    // `CreateVocabulary`, `CreateMedicalVocabulary`, `CreateVocabularyFilter` and
    // `CreateCallAnalyticsCategory`, and removed by its matching `Delete…`; every type name
    // lives beside those arms.
    crate::state::provisioner::transcribe_resources::TRANSCRIBE_CALL_ANALYTICS_CATEGORY,
    crate::state::provisioner::transcribe_resources::TRANSCRIBE_MEDICAL_VOCABULARY,
    crate::state::provisioner::transcribe_resources::TRANSCRIBE_VOCABULARY,
    crate::state::provisioner::transcribe_resources::TRANSCRIBE_VOCABULARY_FILTER,
    // Amazon Translate. The parallel data resource and the custom terminology are each created
    // in the owning service (`super::provisioner::translate_resources`), through that service's
    // own `CreateParallelData` and `ImportTerminology`, and removed by its matching `Delete…`;
    // both type names live beside those arms.
    crate::state::provisioner::translate_resources::TRANSLATE_PARALLEL_DATA,
    crate::state::provisioner::translate_resources::TRANSLATE_TERMINOLOGY,
    // AWS Transfer Family
    "AWS::Transfer::Agreement",
    "AWS::Transfer::Certificate",
    "AWS::Transfer::Connector",
    "AWS::Transfer::Profile",
    "AWS::Transfer::Server",
    "AWS::Transfer::User",
    "AWS::Transfer::Workflow",
    // Amazon VPC Lattice. The service network and the access-log subscription of one are each
    // created in that service (`super::provisioner::vpc_lattice`), and the four
    // RESOURCE-ACCESS types beside them in `super::provisioner::vpc_lattice_resources`; the
    // namespace segment is that model's own `awsService.cloudFormationName` (`VpcLattice`).
    VPCLATTICE_ACCESS_LOG_SUBSCRIPTION,
    "AWS::VpcLattice::Listener",
    VPCLATTICE_RESOURCE_CONFIGURATION,
    VPCLATTICE_RESOURCE_GATEWAY,
    "AWS::VpcLattice::Service",
    VPCLATTICE_SERVICE_NETWORK,
    VPCLATTICE_SERVICE_NETWORK_RESOURCE_ASSOCIATION,
    VPCLATTICE_SERVICE_NETWORK_VPC_ASSOCIATION,
    "AWS::VpcLattice::TargetGroup",
    // AWS WAF classic (global)
    "AWS::WAF::ByteMatchSet",
    "AWS::WAF::IPSet",
    "AWS::WAF::Rule",
    "AWS::WAF::SizeConstraintSet",
    "AWS::WAF::SqlInjectionMatchSet",
    "AWS::WAF::WebACL",
    "AWS::WAF::XssMatchSet",
    // AWS WAF classic for regional resources, whose own model carries
    // `cloudFormationName: WAFRegional` (`smithy_query(query="service_info",
    // model_path="services/service-com-amazonaws-wafregional-awswaf-regional-20161128/\
    // smithy-model/com-amazonaws-wafregional-awswaf-regional-20161128.json")`). The
    // regional service publishes the four types the global one does not: a geo match set,
    // a rate-based rule, a regex pattern set and the association of a web ACL with a
    // regional resource.
    "AWS::WAFRegional::ByteMatchSet",
    "AWS::WAFRegional::GeoMatchSet",
    "AWS::WAFRegional::IPSet",
    "AWS::WAFRegional::RateBasedRule",
    "AWS::WAFRegional::RegexPatternSet",
    "AWS::WAFRegional::Rule",
    "AWS::WAFRegional::SizeConstraintSet",
    "AWS::WAFRegional::SqlInjectionMatchSet",
    "AWS::WAFRegional::WebACL",
    "AWS::WAFRegional::WebACLAssociation",
    "AWS::WAFRegional::XssMatchSet",
    // AWS WAF v2
    "AWS::WAFv2::IPSet",
    "AWS::WAFv2::LoggingConfiguration",
    "AWS::WAFv2::RegexPatternSet",
    "AWS::WAFv2::RuleGroup",
    "AWS::WAFv2::WebACL",
    "AWS::WAFv2::WebACLAssociation",
    // Amazon WorkSpaces
    "AWS::WorkSpaces::ConnectionAlias",
    "AWS::WorkSpaces::Workspace",
    crate::state::provisioning::workspaces_resources::WORKSPACES_IP_GROUP,
    // AWS X-Ray
    "AWS::XRay::Group",
    "AWS::XRay::ResourcePolicy",
    "AWS::XRay::SamplingRule",
];

/// Whether [`AWS_RESOURCE_TYPES`] publishes `resource_type`.
///
/// Compared byte for byte: a type name is case SENSITIVE, so `aws::s3::bucket` is not
/// `AWS::S3::Bucket`.
pub fn is_published(resource_type: &str) -> bool {
    AWS_RESOURCE_TYPES.contains(&resource_type)
}

/// Whether `resource_type` names a custom resource: `Custom::<Name>` within the documented
/// name alphabet and length, or the generic `AWS::CloudFormation::CustomResource`.
pub fn is_custom_resource(resource_type: &str) -> bool {
    if resource_type == CLOUDFORMATION_CUSTOM_RESOURCE {
        return true;
    }
    let Some(name) = resource_type.strip_prefix(CUSTOM_NAMESPACE_PREFIX) else {
        return false;
    };
    !name.is_empty()
        && name.chars().count() <= MAX_CUSTOM_RESOURCE_NAME_CHARS
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || CUSTOM_RESOURCE_NAME_PUNCTUATION.contains(&c))
}

/// Whether `resource_type` is one CloudFormation serves itself
/// ([`BUILT_IN_RESOURCE_TYPES`]).
///
/// Compared byte for byte, like every other case: a resource type is case SENSITIVE.
fn is_built_in(resource_type: &str) -> bool {
    BUILT_IN_RESOURCE_TYPES.contains(&resource_type)
}

/// Whether a template may declare a resource of type `resource_type`.
///
/// The four cases of the module documentation: a type CloudFormation serves itself, a
/// published `AWS::` type, a custom resource, or an extension this account's registry holds
/// — and no registry WRITER exists yet, so the last case is empty and a third-party or
/// private type is refused until one does.
pub fn is_recognized(resource_type: &str) -> bool {
    if is_built_in(resource_type) || is_custom_resource(resource_type) {
        return true;
    }
    // `AWS::` is Amazon Web Services' own namespace, and the catalogue is what it holds.
    // Any other namespace is a third-party or a private extension, which this account's
    // registry would have to hold first.
    resource_type.starts_with(AWS_NAMESPACE_PREFIX) && is_published(resource_type)
}

/// The types `declared` names that [`is_recognized`] does not, in the order of the
/// declarations given and without repetition.
///
/// A resource the template declares under a `Condition` counts: the type has to be
/// recognised for CloudFormation to read the template at all, which happens before any
/// condition is evaluated — the same way an IAM resource under a condition still requires
/// its capability (`super::template::required_capabilities`).
pub fn unrecognized<'a>(
    declared: impl IntoIterator<Item = &'a DeclaredResource>,
) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for resource in declared {
        if is_recognized(&resource.resource_type) || found.contains(&resource.resource_type) {
            continue;
        }
        found.push(resource.resource_type.clone());
    }
    found
}

/// The `ValidationError` message naming the types a template declared that CloudFormation
/// does not recognise, as the service words it: `Template format error: Unrecognized
/// resource types: [<type>, <type>]`.
///
/// Both halves are the recorded wording. The `Template format error: ` prefix is what
/// CloudFormation puts on a refusal of the template BODY (the same prefix the
/// no-resources and over-long-description refusals carry in
/// `crate::ops::validate_template`), and the list is the types, in the order they were
/// found and separated by `, `.
pub fn unrecognized_message(types: &[String]) -> String {
    format!(
        "{TEMPLATE_FORMAT_ERROR_PREFIX}Unrecognized resource types: [{}]",
        types.join(", ")
    )
}

/// The types `template` declares that [`is_recognized`] does not, with the TRANSFORM rule
/// already applied: a template declaring a `Transform` names none, because a macro's
/// expansion is what CloudFormation validates (see the module docs) and the only macro this
/// emulator expands has already been expanded by the time a template reaches here.
///
/// The types are listed in the order the BODY declares the resources that have them
/// ([`super::declaration_order`]), which is the order the refusal names them in and the order
/// they are reported as warnings in.
///
/// The ONE place that rule lives: [`refuse_unrecognized`] is this list refused, and an
/// operation that REPORTS the types instead (`GetTemplateSummary`'s
/// `Warnings$UnrecognizedResourceTypes`, where the request asks for warnings rather than an
/// error) reports this same list.
pub fn unrecognized_in(body: &str, template: &Template) -> Vec<String> {
    if !template.transforms.is_empty() {
        return Vec::new();
    }
    let declared = super::declaration_order::as_declared(
        body,
        super::declaration_order::RESOURCES,
        &template.resources,
        |resource| resource.logical_id.as_str(),
    );
    unrecognized(declared)
}

/// `Err(message)` for a template declaring a resource type CloudFormation does not
/// recognise — the refusal a submitted template is held to before anything is created.
///
/// `Ok(())` for a template that declares a `Transform`, which [`unrecognized_in`] is what
/// decides.
pub fn refuse_unrecognized(body: &str, template: &Template) -> Result<(), String> {
    let unrecognized = unrecognized_in(body, template);
    if unrecognized.is_empty() {
        return Ok(());
    }
    Err(unrecognized_message(&unrecognized))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every catalogue entry is spelled as a resource type: the `AWS::` namespace, a
    /// service namespace and a resource name, with no repetition.
    #[test]
    fn the_catalogue_is_well_formed() {
        for (index, entry) in AWS_RESOURCE_TYPES.iter().enumerate() {
            let segments: Vec<&str> = entry.split("::").collect();
            assert_eq!(
                segments.len(),
                3,
                "entry {entry:?}: expected three `::`-separated segments, got {segments:?}"
            );
            assert_eq!(
                segments[0], "AWS",
                "entry {entry:?}: expected the AWS namespace, got {:?}",
                segments[0]
            );
            assert!(
                segments[1..].iter().all(|segment| !segment.is_empty()),
                "entry {entry:?}: expected non-empty segments, got {segments:?}"
            );
            assert!(
                !AWS_RESOURCE_TYPES[index + 1..].contains(entry),
                "entry {entry:?}: expected one occurrence in the catalogue, found more"
            );
        }
    }

    /// A custom resource's name is held to its documented alphabet and length.
    #[test]
    fn custom_resource_names_follow_the_documented_rule() {
        let longest = format!(
            "{CUSTOM_NAMESPACE_PREFIX}{}",
            "a".repeat(MAX_CUSTOM_RESOURCE_NAME_CHARS)
        );
        let too_long = format!(
            "{CUSTOM_NAMESPACE_PREFIX}{}",
            "a".repeat(MAX_CUSTOM_RESOURCE_NAME_CHARS + 1)
        );
        let cases: &[(&str, bool)] = &[
            ("Custom::Provisioner", true),
            ("Custom::my_resource@v-1", true),
            (longest.as_str(), true),
            (too_long.as_str(), false),
            ("Custom::", false),
            ("Custom::has space", false),
            ("Custom::has/slash", false),
            (CLOUDFORMATION_CUSTOM_RESOURCE, true),
        ];
        for (spelled, expected) in cases {
            assert_eq!(
                is_recognized(spelled),
                *expected,
                "case {spelled:?}: expected recognized={expected}, got {}",
                is_recognized(spelled)
            );
        }
    }

    /// The refusal's wording, as recorded: the template-format prefix, then the types it
    /// did not recognise in brackets, separated by `, `.
    #[test]
    fn the_refusal_names_every_type_it_did_not_recognize() {
        let cases: &[(&[&str], &str)] = &[
            (
                &["AWS::SWF::Domain"],
                "Template format error: Unrecognized resource types: [AWS::SWF::Domain]",
            ),
            (
                &["AWS::SWF::Domain", "MyOrg::Analytics::Pipeline"],
                "Template format error: Unrecognized resource types: \
                 [AWS::SWF::Domain, MyOrg::Analytics::Pipeline]",
            ),
        ];
        for (types, expected) in cases {
            let types: Vec<String> = types.iter().map(|entry| (*entry).to_string()).collect();
            let message = unrecognized_message(&types);
            assert_eq!(
                message, *expected,
                "case {types:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// A type CloudFormation serves itself is recognised without the catalogue carrying it,
    /// and a near miss of one is not.
    #[test]
    fn a_built_in_type_is_recognized_and_a_near_miss_is_not() {
        for resource_type in BUILT_IN_RESOURCE_TYPES {
            assert!(
                is_recognized(resource_type),
                "type {resource_type:?}: expected a type CloudFormation serves itself to be \
                 recognized, it is not"
            );
            assert!(
                !is_published(resource_type),
                "type {resource_type:?}: expected the published catalogue not to carry a type \
                 CloudFormation serves itself, it does"
            );
            for near_miss in [
                format!("{resource_type}Nope"),
                resource_type.to_ascii_lowercase(),
                format!("{resource_type}s"),
            ] {
                assert!(
                    !is_recognized(&near_miss),
                    "type {near_miss:?}: expected a near miss of a built-in type to be \
                     unrecognized, it is recognized"
                );
            }
        }
    }

    /// The types this emulator carries published return values for are types a template
    /// may declare: the implemented set is a SUBSET of the catalogue.
    #[test]
    fn every_implemented_type_is_catalogued() {
        for resource_type in super::super::template::IMPLEMENTED_RESOURCE_TYPES {
            assert!(
                is_recognized(resource_type),
                "type {resource_type:?}: expected the catalogue to carry an implemented \
                 resource type, it does not"
            );
        }
    }
}
