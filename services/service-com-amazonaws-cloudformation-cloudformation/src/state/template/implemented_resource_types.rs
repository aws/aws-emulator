// SPDX-License-Identifier: CC0-1.0

//! The catalogue of the resource types this emulator carries the published return values of —
//! one concern of [`super`], carried here so that file stays inside the line bound this project
//! holds a file to. Moved out of it unchanged, and re-exported so every caller still reads it
//! as `crate::state::template::IMPLEMENTED_RESOURCE_TYPES`.

use super::*;

/// The resource types this emulator IMPLEMENTS: the ones [`return_values`] below carries
/// the documented `Ref` and `Fn::GetAtt` return values of, so a stack that declares one
/// gets the physical id and the attributes the type's "Return values" section publishes
/// rather than a name and nothing.
///
/// This is the list of extensions the registry of every account and Region holds as
/// Amazon-Web-Services-published public resource types (see
/// [`crate::state::registry::aws_published`]): the registry reports an extension for a
/// resource type this emulator carries the return values of, and nothing for a name it
/// knows nothing about. Keep it in step with the `match` in [`return_values`] — one entry
/// per arm that publishes an `Fn::GetAtt` ATTRIBUTE.
///
/// An arm that publishes none has no entry: what the registry reports for an entry is that
/// type's schema, built from the attribute NAMES
/// ([`published_attribute_names`](crate::state::template::published_attribute_names)), and
/// `every_implemented_resource_type_has_known_return_values` holds every entry to at least
/// one of them. Several arms are in that position — `AWS::Route53::RecordSet`, whose `Ref` is
/// the record name without its terminal dot, `AWS::EC2::Route` and
/// `AWS::LakeFormation::Permissions`, whose `Ref` is the pair that identifies the binding —
/// each computing a physical id of its own and publishing no attribute to report.
///
/// It is NOT the set [`crate::state::provisioning`] creates in the owning service: the two
/// questions are independent — a type can have published return values this module knows
/// and no owning service mounted here (`AWS::CloudFront::ResponseHeadersPolicy`), or an
/// owning service that creates it and no published return value beyond its name
/// (`AWS::Glue::Job`, whose `Ref` is the job name, which is the default this module already
/// gives every type).
pub const IMPLEMENTED_RESOURCE_TYPES: &[&str] = &[
    // The AWS IoT STREAM, publishing the ARN its `Ref` returns and the id that ARN carries:
    // both are built from the `StreamId` the declaration states rather than minted by AWS IoT,
    // so these naming rules compute them from the declaration itself.
    crate::state::provisioning::iot_ota_resources::IOT_STREAM,
    // The two IAM Access Analyzer types: the analyzer, publishing the ARN that service records
    // for it, and the archive rule of one, publishing that ARN with the rule's own name beneath
    // it and the two instants that service keeps for the rule.
    crate::state::provisioner::access_analyzer::ACCESSANALYZER_ANALYZER,
    crate::state::provisioner::access_analyzer::ACCESSANALYZER_ARCHIVE_RULE,
    ACMPCA_CERTIFICATE,
    ACMPCA_CERTIFICATE_AUTHORITY,
    ACMPCA_CERTIFICATE_AUTHORITY_ACTIVATION,
    // The Amazon CloudWatch investigations INVESTIGATION GROUP, publishing the ARN that
    // service minted for it — the one return value these naming rules compute a stand-in for
    // before the group exists.
    AIOPS_INVESTIGATION_GROUP,
    // The Amazon EMR Serverless APPLICATION, publishing the id that service minted for it — what
    // its `Ref` returns — and the ARN built around that id, both stood in for by these naming
    // rules until the create has answered.
    crate::state::provisioner::emr_serverless_applications::EMRSERVERLESS_APPLICATION,
    // The Amazon EMR on EKS VIRTUAL CLUSTER, publishing the id that service minted for it — what
    // its `Ref` returns — and the ARN built around that id, both stood in for by these naming
    // rules until the create has answered.
    crate::state::provisioner::emr_containers_virtual_clusters::EMRCONTAINERS_VIRTUAL_CLUSTER,
    // The Amazon EMR on EKS JOB TEMPLATE and SECURITY CONFIGURATION, each publishing the ARN that
    // service built — what its `Ref` returns — the id inside it and the principal it recorded as
    // having created the resource, the first two stood in for by these naming rules until the
    // create has answered.
    crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_JOB_TEMPLATE,
    crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_SECURITY_CONFIGURATION,
    // The Amazon Application Recovery Controller REGION SWITCH plan, publishing the ARN that
    // service minted for it — which is also what its `Ref` returns — beside the account that
    // owns it and the version it is held at.
    crate::state::provisioner::arc_region_switch_plans::ARC_REGION_SWITCH_PLAN,
    // The AWS Auto Scaling SCALING PLAN, publishing the ARN built around the name it was created
    // under — which is also what its `Ref` returns — beside that name and the version that
    // service assigned it.
    crate::state::provisioner::autoscaling_plans::AUTOSCALING_PLANS_SCALING_PLAN,
    APIGATEWAY_ACCOUNT,
    APIGATEWAY_API_KEY,
    APIGATEWAY_AUTHORIZER,
    APIGATEWAY_CLIENT_CERTIFICATE,
    APIGATEWAY_DEPLOYMENT,
    APIGATEWAY_REQUEST_VALIDATOR,
    APIGATEWAY_RESOURCE,
    APIGATEWAY_REST_API,
    APIGATEWAY_USAGE_PLAN,
    APIGATEWAY_USAGE_PLAN_KEY,
    AMPLIFY_APP,
    AMPLIFY_BRANCH,
    AMPLIFYUIBUILDER_COMPONENT,
    AMPLIFYUIBUILDER_FORM,
    AMPLIFYUIBUILDER_THEME,
    APIGATEWAYV2_API,
    APIGATEWAYV2_API_MAPPING,
    APIGATEWAYV2_DOMAIN_NAME,
    // The PORTAL PRODUCT of the account, publishing the two values API Gateway v2 mints for
    // one: the id every call on a product takes and the ARN built around it.
    crate::state::provisioner::apigatewayv2_portal_products::APIGATEWAYV2_PORTAL_PRODUCT,
    // The MANAGED OVERRIDES of an api, publishing the one value the type declares read-only:
    // the resource's own `Id`, which no service assigns — the overrides are no resource of
    // API Gateway v2 — so it is the identifier these naming rules compute.
    crate::state::provisioner::apigatewayv2_managed_overrides::APIGATEWAYV2_MANAGED_OVERRIDES,
    // The ROUTING RULE of such a domain name, publishing the two values API Gateway v2 mints
    // for one: the ARN that identifies the rule and the id inside it.
    APIGATEWAYV2_ROUTING_RULE,
    // The VPC LINK of the account, publishing the one id API Gateway v2 mints for one: the
    // handle a private integration's `ConnectionId` names the link by.
    APIGATEWAYV2_VPC_LINK,
    // The three CloudWatch Application Signals types, publishing the read-only values that
    // service reports for each: the objective's ARN and the values it settles, the one instant
    // the account's grouping configuration carries, and the ARN, instant and location hash of
    // an instrumentation point.
    // The Amazon CloudWatch Application Insights APPLICATION, publishing the one value its
    // return values section names: the ARN that service addresses it by.
    APPLICATION_INSIGHTS_APPLICATION,
    APPLICATION_SIGNALS_SERVICE_LEVEL_OBJECTIVE,
    APPLICATION_SIGNALS_GROUPING_CONFIGURATION,
    APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG,
    // The three Amazon Managed Service for Prometheus types that publish a return value of
    // their own: the WORKSPACE, publishing the ARN its `Ref` returns, the id that service
    // minted inside it and the Prometheus endpoint it serves the workspace at; the ANOMALY
    // DETECTOR inside one, publishing that service's ARN and the id inside it; and the RULE
    // GROUPS NAMESPACE inside one, publishing the ARN it is held under. (An
    // `AWS::APS::ResourcePolicy` has no entry: it is the document attached to one workspace and
    // publishes no attribute, its `Ref` returning the `WorkspaceArn` its declaration states.)
    APS_WORKSPACE,
    APS_ANOMALY_DETECTOR,
    APS_RULE_GROUPS_NAMESPACE,
    // The account's own ARC Zonal Shift AUTOSHIFT OBSERVER NOTIFICATION STATUS, publishing the
    // account and the Region whose setting it is — the two read-only properties its schema
    // declares as its primary identifier. (The ZONAL AUTOSHIFT CONFIGURATION beside it has no
    // entry: it publishes no attribute at all, its `Ref` returning the `ResourceIdentifier`
    // the declaration states.)
    crate::state::provisioner::arc_zonal_shift::ARC_ZONAL_SHIFT_AUTOSHIFT_OBSERVER_NOTIFICATION_STATUS,
    // The two AWS AppConfig ROLLOUT types, each publishing the number that service minted for
    // the resource — and a deployment the state it reports the rollout in.
    APPCONFIG_HOSTED_CONFIGURATION_VERSION,
    APPCONFIG_DEPLOYMENT,
    // One RUN of an AWS AppConfig experiment definition, publishing the number that service
    // issued for it and the status it reports the run in.
    APPCONFIG_EXPERIMENT_RUN,
    // The Amazon Athena CAPACITY RESERVATION, publishing the ARN that identifies one — the
    // type's own primary identifier, which is what its `Ref` resolves to. (The other three
    // `AWS::Athena::*` types publish no return value beyond the name their `Ref` already
    // gives every type.)
    crate::state::provisioning::athena_resources::ATHENA_CAPACITY_RESERVATION,
    BACKUP_VAULT,
    // The other four AWS Backup types that publish a return value of their own: an air-gapped
    // vault's ARN, key, state and vault type, and the ARN AWS Backup minted for a report plan,
    // a restore testing plan and a tiering configuration. (A restore testing SELECTION publishes
    // none beyond the plan-and-selection pair its `Ref` already resolves to.)
    crate::state::provisioner::backup_resources::BACKUP_LOGICALLY_AIR_GAPPED_BACKUP_VAULT,
    crate::state::provisioner::backup_resources::BACKUP_REPORT_PLAN,
    crate::state::provisioner::backup_resources::BACKUP_RESTORE_TESTING_PLAN,
    crate::state::provisioner::backup_resources::BACKUP_TIERING_CONFIGURATION,
    // The LEGAL HOLD, publishing the identity AWS Backup minted for it, the ARN built around it
    // and the state the hold is in.
    crate::state::provisioner::backup_legal_holds::BACKUP_LEGAL_HOLD,
    BATCH_COMPUTE_ENVIRONMENT,
    BATCH_JOB_QUEUE,
    // The two types of the same service's SHARING plane: the policy a queue is scheduled by
    // and the quota share created on a queue, each publishing the ARN AWS Batch identifies it
    // by.
    BATCH_QUOTA_SHARE,
    BATCH_SCHEDULING_POLICY,
    BATCH_SERVICE_ENVIRONMENT,
    // The same service's CONSUMABLE RESOURCE, publishing the ARN AWS Batch holds one under —
    // the identity its `Ref` returns.
    BATCH_CONSUMABLE_RESOURCE,
    // The two Billing and Cost Management Dashboards types, each publishing the ARN that
    // service mints for it and the instants of its clock.
    BCM_DASHBOARD,
    BCM_SCHEDULED_REPORT,
    // The three Amazon Bedrock DATA AUTOMATION types, each publishing the ARN Amazon Bedrock
    // Data Automation mints for the resource — the identity its `Ref` returns.
    BEDROCK_BLUEPRINT,
    BEDROCK_DATA_AUTOMATION_LIBRARY,
    BEDROCK_DATA_AUTOMATION_PROJECT,
    // The Amazon Bedrock RETRIEVAL INSTRUCTION, publishing the id Amazon Bedrock Agent mints
    // for it — the identity its `Ref` returns — and the ARN built around that id.
    BEDROCK_RETRIEVAL_INSTRUCTION,
    // Every Amazon Bedrock AgentCore type but the resource policy, each publishing the
    // identifier that control plane mints for the resource and the ARN built around it. (A
    // resource POLICY publishes none: it is a document attached to another resource, and the
    // ARN its own declaration states is the identity its `Ref` returns.)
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
    "AWS::BedrockAgentCore::Runtime",
    crate::state::provisioner::BEDROCK_AGENTCORE_RUNTIME_ENDPOINT,
    "AWS::BedrockAgentCore::WorkloadIdentity",
    // The Clean Rooms ML training dataset, publishing the ARN that service mints for it.
    CLEANROOMSML_TRAINING_DATASET,
    // The four Clean Rooms / Clean Rooms ML estate types: the collaboration and the
    // membership each publishing the uuid Clean Rooms mints and the ARN built around it, and
    // the configured model algorithm and its association each publishing the ARN Clean Rooms
    // ML mints — the association beside the membership it was made under and the
    // collaboration that service resolved from it.
    crate::state::provisioner::cleanrooms_estate::CLEANROOMS_COLLABORATION,
    crate::state::provisioner::cleanrooms_estate::CLEANROOMS_MEMBERSHIP,
    crate::state::provisioner::cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM,
    crate::state::provisioner::cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM_ASSOCIATION,
    // The four Clean Rooms COLLABORATION-CONTENT types: the configured table and its
    // association each publishing the uuid Clean Rooms mints and the ARN built around it, and
    // the analysis template and the privacy budget template each publishing those beside the
    // collaboration that service resolved from the membership they belong to.
    crate::state::provisioner::cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE,
    crate::state::provisioner::cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE_ASSOCIATION,
    crate::state::provisioner::cleanrooms_tables::CLEANROOMS_ANALYSIS_TEMPLATE,
    crate::state::provisioner::cleanrooms_tables::CLEANROOMS_PRIVACY_BUDGET_TEMPLATE,
    // The Amazon Detective behavior graph, publishing the one value its type returns: the ARN
    // Detective draws for it, which is also what its `Ref` resolves to.
    DETECTIVE_GRAPH,
    // The AWS Deadline Cloud LICENCE ENDPOINT, publishing the ARN that service holds it under,
    // the DNS name it announces the licence plane at, the id it minted — what its `Ref`
    // resolves to — and the status and status message it reports; and the METERED PRODUCT of
    // one, publishing the family, the port and the vendor that service's catalogue publishes for
    // the product.
    crate::state::provisioner::deadline_resources::DEADLINE_LICENSE_ENDPOINT,
    crate::state::provisioner::deadline_resources::DEADLINE_METERED_PRODUCT,
    // The four AWS Global Accelerator types, each publishing the ARN that service mints for it
    // — what its `Ref` resolves to as well — and the accelerator publishing the DNS name it
    // announces beside the second one a dual-stack accelerator also has.
    crate::state::provisioner::global_accelerator::GLOBALACCELERATOR_ACCELERATOR,
    crate::state::provisioner::global_accelerator::GLOBALACCELERATOR_CROSS_ACCOUNT_ATTACHMENT,
    crate::state::provisioner::global_accelerator::GLOBALACCELERATOR_ENDPOINT_GROUP,
    crate::state::provisioner::global_accelerator::GLOBALACCELERATOR_LISTENER,
    // The three Amazon AppStream 2.0 APPLICATION-and-IDENTITY estate types that publish a
    // read-only value: the app block and the application, each publishing the ARN that service
    // builds around their name — what either `Ref` resolves to as well — beside the instant it
    // was created, and the entitlement, publishing the two instants of its clock.
    crate::state::provisioner::appstream_estate::APPSTREAM_APP_BLOCK,
    crate::state::provisioner::appstream_estate::APPSTREAM_APPLICATION,
    crate::state::provisioner::appstream_estate::APPSTREAM_ENTITLEMENT,
    // The Amazon CodeGuru Profiler profiling group, publishing the one value its type returns:
    // the ARN that service identifies the group by, beside the `Ref` that carries its name.
    CODEGURUPROFILER_PROFILING_GROUP,
    // The three Security Hub V2 resources, each publishing what that service reports for it:
    // the subscription's ARN, the aggregator's ARN beside the Region it aggregates into, and
    // the rule's ARN and identifier beside the two instants of its clock.
    crate::state::provisioner::securityhub_v2::SECURITYHUB_AGGREGATOR_V2,
    crate::state::provisioner::securityhub_v2::SECURITYHUB_AUTOMATION_RULE_V2,
    crate::state::provisioner::securityhub_v2::SECURITYHUB_HUB_V2,
    // The Agent Registry registry and the record inside one, each publishing the ARN that
    // control plane mints for it — the value its `Ref` resolves to — beside the id inside that
    // ARN, the status it reports the resource in and the two instants of its clock.
    crate::state::provisioner::agent_registry_resources::AGENT_REGISTRY_REGISTRY,
    crate::state::provisioner::agent_registry_resources::AGENT_REGISTRY_REGISTRY_RECORD,
    // The three DevOps Agent types: the agent space publishing the `agentSpaceId` that control
    // plane mints — the value its `Ref` resolves to — beside the ARN built around it and the two
    // instants of its clock, the association publishing the `associationId` it mints beside the
    // space holding it and the validation status it reports, and the private connection
    // publishing the ARN built around its declared name beside that type and status.
    crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_AGENT_SPACE,
    crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_ASSOCIATION,
    crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_PRIVATE_CONNECTION,
    // The Amazon Polly PRONUNCIATION LEXICON, publishing the one read-only value its type
    // carries: the `Id` a client reads the lexicon back by, which is the lexicon's ARN — the
    // value its `Ref` returns too.
    POLLY_LEXICON,
    // The AWS Chatbot CUSTOM ACTION, publishing the one read-only value its type carries: the
    // `CustomActionArn` every call of that service on an action takes, which is the value its
    // `Ref` returns too.
    CHATBOT_CUSTOM_ACTION,
    // The AWS Support Authorization SUPPORT PERMIT, publishing the ARN that service stores it
    // under — the value its `Ref` returns too — and the identifier that ARN carries, both
    // computed from the `Name` the declaration states. (The status the permit is in and the
    // instant it was created at are that service's to report, so neither is computed here.)
    SUPPORTAUTHZ_SUPPORT_PERMIT,
    // The CloudHSM cluster, publishing the ARN built around the id that service mints for it
    // and the read-only values it reports for the cluster.
    CLOUDHSM_CLUSTER,
    // The Amazon GameLift Servers custom game build and Realtime script, each publishing the
    // id that service mints for it and the ARN built around that id.
    GAMELIFT_BUILD,
    GAMELIFT_SCRIPT,
    // The six Amazon GameLift Servers game-hosting ESTATE types: the alias and the fleet each
    // publishing the id that service mints and the ARN around it, and the custom location, the
    // game session queue, the matchmaking rule set and the matchmaking configuration each
    // publishing the one ARN that service names the resource by.
    GAMELIFT_ALIAS,
    GAMELIFT_LOCATION,
    GAMELIFT_FLEET,
    GAMELIFT_GAME_SESSION_QUEUE,
    GAMELIFT_MATCHMAKING_RULE_SET,
    GAMELIFT_MATCHMAKING_CONFIGURATION,
    CLOUDFRONT_CACHE_POLICY,
    CLOUDFRONT_CONNECTION_FUNCTION,
    CLOUDFRONT_CONNECTION_GROUP,
    CLOUDFRONT_DISTRIBUTION,
    CLOUDFRONT_FUNCTION,
    CLOUDFRONT_KEY_GROUP,
    CLOUDFRONT_KEY_VALUE_STORE,
    CLOUDFRONT_ORIGIN_ACCESS_CONTROL,
    CLOUDFRONT_ORIGIN_ACCESS_IDENTITY,
    CLOUDFRONT_ORIGIN_REQUEST_POLICY,
    CLOUDFRONT_PUBLIC_KEY,
    CLOUDFRONT_RESPONSE_HEADERS_POLICY,
    // The VPC origin a distribution reads a private endpoint inside a VPC through, publishing
    // the ARN and the id CloudFront mints for it beside that service's own report of it.
    CLOUDFRONT_VPC_ORIGIN,
    // The real-time log configuration a cache behaviour sends its log records through,
    // publishing the ARN CloudFront mints for it.
    CLOUDFRONT_REALTIME_LOG_CONFIG,
    // The trust store a distribution validates viewer client certificates against, publishing
    // the ARN and the id CloudFront mints for it beside that service's own report of it.
    CLOUDFRONT_TRUST_STORE,
    "AWS::CloudWatch::Alarm",
    "AWS::CloudWatch::CompositeAlarm",
    CLOUDWATCH_METRIC_STREAM,
    CODEARTIFACT_DOMAIN,
    CODEARTIFACT_REPOSITORY,
    // The AWS CodeConnections connection and host, each publishing the ARN that service minted
    // for the resource — which is also what its `Ref` returns — beside what that service reports
    // for it: the connection's status and owning account, and the host's own id and status.
    crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_CONNECTION,
    crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_HOST,
    // ...and the connection of that API's earlier endpoint, whose ARN that endpoint mints the
    // same way.
    crate::state::provisioner::codestarconnections_resources::CODESTARCONNECTIONS_CONNECTION,
    CODEBUILD_PROJECT,
    CODEBUILD_REPORT_GROUP,
    // The CodePipeline pipeline, publishing the ARN that service keys it by and the version
    // it allocates, and the WEBHOOK, publishing the trigger URL it generates.
    CODEPIPELINE_PIPELINE,
    CODEPIPELINE_WEBHOOK,
    COGNITO_USER_POOL,
    // The Amazon Connect Customer Profiles domain, publishing the read-only values that
    // service reports for it.
    CUSTOMER_PROFILES_DOMAIN,
    // The four Amazon Connect Cases resources, each publishing the ARN that service minted
    // for it and the identifier that ARN is built around (the domain its status beside them).
    crate::state::provisioner::cases_resources::CASES_DOMAIN,
    crate::state::provisioner::cases_resources::CASES_TEMPLATE,
    crate::state::provisioner::cases_resources::CASES_CASE,
    crate::state::provisioner::cases_resources::CASES_RELATED_ITEM,
    // The Recycle Bin retention rule, publishing the ARN and the identifier that service
    // mints for it and the lock state it keeps.
    RBIN_RULE,
    // The two named AWS Resource Access Manager resources: the resource share, publishing the
    // ARN that service mints for it, and the customer managed permission, publishing that ARN
    // beside the version in force, the kind of managed permission it is and whether it is its
    // resource type's default. (The ATTACHMENT of one to the other has no entry: it publishes
    // no attribute at all, its `Ref` returning the pair its declaration states.)
    crate::state::provisioner::ram_resource_sharing::RAM_RESOURCE_SHARE,
    crate::state::provisioner::ram_resource_sharing::RAM_PERMISSION,
    // The Amazon Data Lifecycle Manager lifecycle policy, publishing the ARN that service
    // builds around the policy id it mints.
    DLM_LIFECYCLE_POLICY,
    // The AWS HealthOmics run group, publishing the ARN that service builds around the id it
    // mints, the instant it recorded the group at and that id itself.
    OMICS_RUN_GROUP,
    // The two HealthOmics STORES, the run cache and the workflow and workflow VERSION, each
    // publishing the identity that service minted for it, the instant it recorded the resource
    // at, the status it brought it up in where the type reports one, and — for a sequence store —
    // the S3 access point its objects are reached through.
    crate::state::provisioner::omics_resources::OMICS_REFERENCE_STORE,
    crate::state::provisioner::omics_resources::OMICS_SEQUENCE_STORE,
    crate::state::provisioner::omics_resources::OMICS_RUN_CACHE,
    crate::state::provisioner::omics_resources::OMICS_WORKFLOW,
    crate::state::provisioner::omics_resources::OMICS_WORKFLOW_VERSION,
    // The five AWS Resilience Hub V2 resources: a policy, a service and a system each
    // publishing the ARN that control plane mints for it (a system the `systemId` inside that
    // ARN beside it), and each CHILD publishing the identifier that service minted for it, the
    // other half of its `Ref` being the parent its own declaration states.
    crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_POLICY,
    crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_SERVICE,
    crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_SERVICE_FUNCTION,
    crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_SYSTEM,
    crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_USER_JOURNEY,
    // The Amazon DataZone governance domain, publishing the ARN that control plane builds
    // around the `DomainId` it mints and that identifier itself; and the three resources a
    // domain holds, each publishing the identifier that service minted for it, the domain it
    // was created in and the instant that service recorded it at, the other half of its `Ref`
    // being the domain its own declaration states.
    crate::state::provisioner::datazone_resources::DATAZONE_DOMAIN,
    crate::state::provisioner::datazone_resources::DATAZONE_PROJECT,
    crate::state::provisioner::datazone_resources::DATAZONE_ENVIRONMENT_PROFILE,
    crate::state::provisioner::datazone_resources::DATAZONE_PROJECT_PROFILE,
    // The AWS Direct Connect gateway and resiliency group, each publishing the identifier
    // that service mints for it, inside the ARN its `Ref` returns.
    DIRECT_CONNECT_GATEWAY,
    DIRECT_CONNECT_RESILIENCY_GROUP,
    // The two Directory Service directory types, each publishing the alias that service
    // answers the directory's access URL under — the directory id itself until an alias is
    // assigned — with a Simple AD publishing the id beside it.
    DIRECTORY_SERVICE_MICROSOFT_AD,
    DIRECTORY_SERVICE_SIMPLE_AD,
    // The four AWS Network Security Manager entities, each publishing the ARN that service
    // mints for it and the id inside that ARN.
    NETWORK_SECURITY_MANAGER_RULE,
    NETWORK_SECURITY_MANAGER_TEMPLATE,
    NETWORK_SECURITY_MANAGER_POLICY,
    NETWORK_SECURITY_MANAGER_SCOPE,
    // The Neptune Analytics graph, publishing the id that service mints for it, the ARN built
    // around that id and the endpoint it serves the graph on, and the SNAPSHOT of one, whose
    // `Ref` is the id that service minted for it.
    NEPTUNE_GRAPH_GRAPH,
    NEPTUNE_GRAPH_GRAPH_SNAPSHOT,
    // The three Amazon Redshift Serverless types, each publishing the values that service
    // reports for the resource under the prefix its own "Return values" section names: the
    // namespace's id, ARN, managed-credential secret, instant and status; the workgroup's id,
    // ARN, configuration, endpoint and status; and the snapshot's ARN, sizes, instants and
    // status.
    crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_NAMESPACE,
    crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_WORKGROUP,
    crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_SNAPSHOT,
    // The Amazon AppFlow connector profile, publishing the ARN that service mints for it and
    // the handle it holds the profile's credentials under, the FLOW, publishing the ARN that
    // service mints for it, and the registered CONNECTOR, publishing the ARN it mints for the
    // registration.
    crate::state::provisioner::appflow_connector_profiles::APPFLOW_CONNECTOR_PROFILE,
    crate::state::provisioner::appflow_flows::APPFLOW_FLOW,
    crate::state::provisioner::appflow_connectors::APPFLOW_CONNECTOR,
    // The Amazon CloudWatch Internet Monitor MONITOR, publishing the ARN that service holds it
    // under, the two instants of its clock and the state of its measurement pipeline beside the
    // sentence that goes with it.
    crate::state::provisioner::internetmonitor_monitors::INTERNETMONITOR_MONITOR,
    // The Amazon AppIntegrations data integration, publishing the ARN that service builds
    // around the id it mints for the integration and that id itself, and the APPLICATION,
    // publishing the ARN it builds around the id it mints for the application and that id. (The
    // EVENT INTEGRATION has no entry: its `Ref` is the integration's own NAME, which the naming
    // rules compute, and the one ARN it publishes is built around that name.)
    crate::state::provisioner::appintegrations_data_integrations::APPINTEGRATIONS_DATA_INTEGRATION,
    crate::state::provisioner::appintegrations_resources::APPINTEGRATIONS_APPLICATION,
    "AWS::DynamoDB::Table",
    EC2_DHCP_OPTIONS,
    // The VPC FLOW LOG, publishing the `fl-…` id Amazon EC2 minted for it.
    crate::state::provisioning::ec2_flow_log::EC2_FLOW_LOG,
    EC2_INTERNET_GATEWAY,
    EC2_NAT_GATEWAY,
    EC2_NETWORK_ACL,
    EC2_NETWORK_INTERFACE,
    EC2_ROUTE_TABLE,
    EC2_SECURITY_GROUP,
    EC2_SUBNET,
    EC2_VPC,
    EC2_VPC_ENDPOINT,
    EC2_VPN_GATEWAY,
    // The two BINDING types whose published `Id` this emulator carries: the subnet-route table
    // association and the VPC gateway attachment, each publishing the identifier its own `Ref`
    // returns.
    EC2_SUBNET_ROUTE_TABLE_ASSOCIATION,
    EC2_VPC_GATEWAY_ATTACHMENT,
    // The network PLUMBING types whose published return values this emulator carries: the
    // customer gateway's assigned id, the subnet-network ACL association's own id, and the
    // prefix list's ARN, owner, id and version
    // ([`crate::state::provisioning::ec2_network_plumbing`]).
    crate::state::provisioning::ec2_network_plumbing::EC2_CUSTOMER_GATEWAY,
    crate::state::provisioning::ec2_network_plumbing::EC2_PREFIX_LIST,
    crate::state::provisioning::ec2_network_plumbing::EC2_SUBNET_NETWORK_ACL_ASSOCIATION,
    // The TRANSIT GATEWAY types, each publishing the identifier Amazon EC2 minted for it — and
    // the gateway the ARN that service built around its own id
    // ([`crate::state::provisioning::ec2_transit_gateway`]).
    EC2_TRANSIT_GATEWAY,
    EC2_TRANSIT_GATEWAY_ROUTE_TABLE,
    EC2_TRANSIT_GATEWAY_ATTACHMENT,
    EC2_TRANSIT_GATEWAY_VPC_ATTACHMENT,
    // The ENCLAVE CERTIFICATE IAM ROLE ASSOCIATION, publishing the three facts of the
    // certificate bundle it uploads: the Amazon S3 bucket, the object key inside it and the
    // KMS key its private key is encrypted with
    // ([`crate::state::provisioner::enclave_certificate_associations`]).
    crate::state::provisioner::enclave_certificate_associations::EC2_ENCLAVE_CERTIFICATE_IAM_ROLE_ASSOCIATION,
    ECR_PUBLIC_REPOSITORY,
    ECR_REPOSITORY,
    // The private registry's own signing configuration, publishing the one return value its
    // section names: the registry it belongs to.
    ECR_SIGNING_CONFIGURATION,
    // ...and that registry's own scanning configuration, publishing the same one.
    ECR_REGISTRY_SCANNING_CONFIGURATION,
    // ...and the two documents beside them — the registry's resource-based policy and its
    // replication configuration — each publishing that same registry.
    ECR_REGISTRY_POLICY,
    ECR_REPLICATION_CONFIGURATION,
    // The repository creation template, publishing the two instants that registry's own clock
    // recorded for it.
    crate::state::provisioner::ECR_REPOSITORY_CREATION_TEMPLATE,
    ECS_CLUSTER,
    ECS_SERVICE,
    ECS_TASK_DEFINITION,
    // The three Amazon EFS types, each publishing the identifier Amazon EFS minted for it and
    // the value built around it: the file system's ARN, the access point's ARN, and the
    // address the mount target was placed at.
    EFS_FILE_SYSTEM,
    EFS_ACCESS_POINT,
    EFS_MOUNT_TARGET,
    // The three S3 Files types that publish return values of their own, each publishing the
    // handles its own create answers with: the file system's ARN and the id inside it beside
    // the status that service reports, the access point's ARN, id and status, and the mount
    // target's id, status and the network placement that service chose for it. (The fourth,
    // `AWS::S3Files::FileSystemPolicy`, publishes none and so is not here: the file system it
    // is on is its whole identity, which its `Ref` returns, and this catalogue is the types
    // whose published RETURN VALUES this emulator carries.)
    crate::state::provisioning::s3files_resources::S3FILES_FILE_SYSTEM,
    crate::state::provisioning::s3files_resources::S3FILES_ACCESS_POINT,
    crate::state::provisioning::s3files_resources::S3FILES_MOUNT_TARGET,
    // The two IAM Identity Center identity-store types, each publishing the one identifier its
    // own create answered: the group's `GroupId` and the membership's `MembershipId`, which is
    // also what either type's `Ref` returns.
    crate::state::provisioning::identitystore_resources::IDENTITYSTORE_GROUP,
    crate::state::provisioning::identitystore_resources::IDENTITYSTORE_GROUP_MEMBERSHIP,
    // The three Amazon SageMaker AI Studio types, each publishing the handles its own create
    // answers with: the domain's ARN, the `DomainId` that service minted and its Studio URL,
    // the user profile's ARN, and the space's ARN beside the address it is served at.
    crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN,
    crate::state::provisioning::sagemaker_studio::SAGEMAKER_USER_PROFILE,
    crate::state::provisioning::sagemaker_studio::SAGEMAKER_SPACE,
    crate::state::provisioner::ecs_task_sets::ECS_TASK_SET,
    EKS_CLUSTER,
    EKS_ADDON,
    EKS_NODEGROUP,
    EKS_POD_IDENTITY_ASSOCIATION,
    // The managed capability of a cluster, publishing the ARN Amazon EKS minted for it.
    crate::state::provisioner::eks_capabilities::EKS_CAPABILITY,
    ELB_LISTENER,
    ELB_LISTENER_RULE,
    ELB_LOAD_BALANCER,
    ELB_TARGET_GROUP,
    ELB_TRUST_STORE,
    EVENTS_EVENT_BUS,
    EVENTS_RULE,
    // The four other Amazon EventBridge types a stack creates in that service: the
    // authorization an api destination invokes with, the destination itself, the archive of a
    // bus's events, and the global endpoint a pair of buses is published behind — each
    // publishing the ARN EventBridge minted for it, and the endpoint the subdomain, address
    // and state that service reports for one.
    EVENTS_CONNECTION,
    EVENTS_API_DESTINATION,
    EVENTS_ARCHIVE,
    EVENTS_ENDPOINT,
    FIS_EXPERIMENT_TEMPLATE,
    GUARDDUTY_DETECTOR,
    GUARDDUTY_IP_SET,
    // The two AWS HealthLake types: the FHIR data store, publishing the ARN, the endpoint,
    // the id and the status HealthLake reports for one, and the data transformation profile,
    // publishing the ARN and the id it minted for one.
    HEALTHLAKE_FHIR_DATASTORE,
    HEALTHLAKE_DATA_TRANSFORMATION_PROFILE,
    // The AWS HealthImaging data store, publishing the id that service minted, the ARN built
    // around it, the status it reports the store in and the two instants of its clock.
    crate::state::provisioner::health_imaging_datastores::HEALTH_IMAGING_DATASTORE,
    // The five Amazon SES Mail Manager types: each publishes the ARN that service minted for
    // the resource and the identifier inside it, and an archive its `ArchiveState` beside
    // them.
    SES_MAILMANAGER_ADDRESS_LIST,
    SES_MAILMANAGER_ARCHIVE,
    SES_MAILMANAGER_RELAY,
    SES_MAILMANAGER_RULE_SET,
    SES_MAILMANAGER_TRAFFIC_POLICY,
    // The account's own Amazon SES Virtual Deliverability Manager configuration, publishing the
    // single read-only identifier that names it — the one return value of the six Amazon SES
    // API v2 types these naming rules compute, since the other five are named by their own
    // declarations.
    crate::state::provisioner::ses_v2_resources::SES_VDM_ATTRIBUTES,
    // The five Amazon IVS real-time types: each publishes the ARN that service minted for
    // the resource, and a public key, a stage and an ingest configuration the read-only
    // values that service decides beside it.
    IVS_ENCODER_CONFIGURATION,
    IVS_PUBLIC_KEY,
    IVS_STAGE,
    IVS_INGEST_CONFIGURATION,
    IVS_STORAGE_CONFIGURATION,
    // The five Amazon IVS low-latency streaming types: each publishes the ARN that service
    // minted for the resource, and a channel, a stream key, a playback key pair and a
    // recording configuration the read-only values that service decides beside it.
    IVS_CHANNEL,
    IVS_STREAM_KEY,
    IVS_PLAYBACK_KEY_PAIR,
    IVS_RECORDING_CONFIGURATION,
    IVS_PLAYBACK_RESTRICTION_POLICY,
    // The two Amazon IVS Chat types: each publishes the ARN that service minted for the
    // resource and the identifier inside it, and a logging configuration the `State` that
    // service reports it in beside them.
    IVSCHAT_ROOM,
    IVSCHAT_LOGGING_CONFIGURATION,
    // The three NAMED AWS Elemental MediaPackage v2 types: each publishes the ARN its own
    // hierarchy of names makes, beside the read-only values that service decides for the
    // resource. (The two POLICY types publish none and so are not here: the names the policy
    // is addressed by are its whole identity, which its `Ref` returns, and this catalogue is
    // the types whose published RETURN VALUES this emulator carries.)
    MEDIAPACKAGEV2_CHANNEL_GROUP,
    MEDIAPACKAGEV2_CHANNEL,
    MEDIAPACKAGEV2_ORIGIN_ENDPOINT,
    IAM_ACCESS_KEY,
    "AWS::IAM::Role",
    // The AWS IoT Core Device Advisor suite definition, publishing the id that service mints
    // for it, the ARN built around that id and the version label it keeps the suite's live
    // configuration under.
    IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION,
    // The IoT SiteWise asset model, publishing the id that service mints for it and the ARN
    // built around that id.
    IOTSITEWISE_ASSET_MODEL,
    // The six AWS End User Messaging SMS and Voice types that publish an attribute: each
    // publishes the ARN that service minted for the resource, and the four whose identity
    // that service assigns the identifier inside it beside it. (A resource policy has no
    // entry: its one return value is the ARN its `Ref` returns.)
    SMSVOICE_CONFIGURATION_SET,
    SMSVOICE_OPT_OUT_LIST,
    SMSVOICE_PROTECT_CONFIGURATION,
    SMSVOICE_RCS_AGENT,
    SMSVOICE_REGISTRATION,
    SMSVOICE_REGISTRATION_ATTACHMENT,
    KMS_KEY,
    // The newer Lake Formation permission type, publishing the two halves of the composite
    // identifier of the grant it declares.
    crate::state::provisioner::lake_formation_permissions::LAKEFORMATION_PRINCIPAL_PERMISSIONS,
    FIREHOSE_DELIVERY_STREAM,
    KINESIS_STREAM,
    // The delivery channel and the registered consumer of that same service, each publishing
    // the values only it can produce — the ARN it minted for the resource, the status it
    // reports it in and the instant it recorded it at. An `AWS::Kinesis::ResourcePolicy`
    // publishes no return value of its own: the resource IS the attachment, so its identity is
    // the ARN its declaration names.
    KINESIS_CHANNEL,
    KINESIS_STREAM_CONSUMER,
    "AWS::Lambda::Function",
    LAMBDA_ALIAS,
    LAMBDA_VERSION,
    // The Amazon Lex V2 types, each publishing the values that service's own create
    // answers for one: a bot's ARN and the `botId` inside it, the numeric version it assigned
    // when it cut a version, an alias's ARN, its own id and the status it is in, and the
    // identity and the revision of a resource policy attached to one of them.
    crate::state::provisioner::lex_bots::LEX_BOT,
    crate::state::provisioner::lex_bots::LEX_BOT_VERSION,
    crate::state::provisioner::lex_bots::LEX_BOT_ALIAS,
    crate::state::provisioner::lex_bots::LEX_RESOURCE_POLICY,
    "AWS::Logs::LogGroup",
    MQ_BROKER,
    // An Amazon MQ CONFIGURATION, publishing the ARN and the id that service minted for it
    // beside the number of the revision its declared document is stored as.
    MQ_CONFIGURATION,
    MSK_CLUSTER,
    MSK_SERVERLESS_CLUSTER,
    // An Amazon MSK configuration, publishing the ARN that service minted and the number and
    // creation instant of the revision it created.
    MSK_CONFIGURATION,
    // The POLICY attached to an Amazon MSK cluster, publishing the one read-only property its
    // schema states: the version that service holds the attached document at.
    MSK_CLUSTER_POLICY,
    // The two Amazon MemoryDB groups, each publishing the ARN its own service reports for
    // the group of that name.
    MEMORYDB_PARAMETER_GROUP,
    MEMORYDB_SUBNET_GROUP,
    MWAA_ENVIRONMENT,
    // The two Amazon Kinesis Video Streams resources, each publishing the ARN that service
    // minted for the stream or the signaling channel the stack created.
    KINESISVIDEO_STREAM,
    KINESISVIDEO_SIGNALING_CHANNEL,
    "AWS::RDS::DBCluster",
    "AWS::RDS::DBInstance",
    "AWS::RUM::AppMonitor",
    // The two Amazon WorkSpaces types a stack creates in that service: the connection alias,
    // publishing the identifier it minted and the state it reports the alias in, and the IP
    // access control group, publishing the ARN its `Ref` returns and the `GroupId` inside it.
    crate::state::provisioning::workspaces_resources::WORKSPACES_CONNECTION_ALIAS,
    crate::state::provisioning::workspaces_resources::WORKSPACES_IP_GROUP,
    RESOURCE_GROUPS_GROUP,
    ROUTE53_HEALTH_CHECK,
    ROUTE53_HOSTED_ZONE,
    ROUTE53_CIDR_COLLECTION,
    ROUTE53_DELEGATION_SET,
    ROUTE53_TRAFFIC_POLICY,
    S3_BUCKET,
    S3TABLES_TABLE_BUCKET,
    // The TABLE one of those buckets holds, publishing the ARN Amazon S3 Tables minted for
    // it beside the version token and the warehouse location that service reports.
    S3TABLES_TABLE,
    S3VECTORS_INDEX,
    S3VECTORS_VECTOR_BUCKET,
    // The Amazon SageMaker AI types `provisioner::sagemaker_resources` creates: each
    // publishes the one attribute carrying the resource's own name.
    crate::state::provisioner::sagemaker_resources::SAGEMAKER_ENDPOINT,
    crate::state::provisioner::sagemaker_resources::SAGEMAKER_ENDPOINT_CONFIG,
    crate::state::provisioner::sagemaker_resources::SAGEMAKER_MODEL,
    crate::state::provisioner::sagemaker_resources::SAGEMAKER_NOTEBOOK_INSTANCE,
    crate::state::provisioner::sagemaker_resources::SAGEMAKER_NOTEBOOK_INSTANCE_LIFECYCLE_CONFIG,
    // ...and the fourteen ENTITIES of that same control plane
    // (`provisioning::sagemaker_ai_entities`), each publishing that same pair: the ARN its `Ref`
    // returns and the one attribute carrying the resource's own name.
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_ACTION,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_AI_WORKLOAD_CONFIG,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_ALGORITHM,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_APP_IMAGE_CONFIG,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_ARTIFACT,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_CODE_REPOSITORY,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_CONTEXT,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_EXPERIMENT,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_FEATURE_GROUP,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_HUB,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_MODEL_CARD,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_MODEL_PACKAGE,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_STUDIO_LIFECYCLE_CONFIG,
    crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_TRIAL_COMPONENT,
    // The custom image that same control plane builds, publishing the ARN its own create
    // answered with — which is also what its `Ref` returns.
    crate::state::provisioning::sagemaker_image::SAGEMAKER_IMAGE,
    SCHEDULER_SCHEDULE,
    SCHEDULER_SCHEDULE_GROUP,
    SNS_TOPIC,
    SQS_QUEUE,
    "AWS::SecretsManager::Secret",
    SSM_ASSOCIATION,
    SSM_PARAMETER,
    // The patch baseline `provisioning::ssm_patch_baseline` creates, publishing the id
    // Systems Manager minted for it.
    crate::state::provisioning::ssm_patch_baseline::SSM_PATCH_BASELINE,
    // The Quick Setup configuration manager, publishing the ARN that service mints for it
    // beside the instants of its clock and the summaries of its deployment.
    SSM_QUICKSETUP_CONFIGURATION_MANAGER,
    STEP_FUNCTIONS_ACTIVITY,
    // The four Amazon Transcribe CUSTOM-INPUT resources, each publishing the ARN its `Ref`
    // returns — built around the name its own declaration states — with the processing state
    // Amazon Transcribe reports the build in beside it for the two vocabulary types.
    crate::state::provisioner::transcribe_resources::TRANSCRIBE_VOCABULARY,
    crate::state::provisioner::transcribe_resources::TRANSCRIBE_MEDICAL_VOCABULARY,
    crate::state::provisioner::transcribe_resources::TRANSCRIBE_VOCABULARY_FILTER,
    crate::state::provisioner::transcribe_resources::TRANSCRIBE_CALL_ANALYTICS_CATEGORY,
    // Amazon Translate's two resources, each publishing the ARN its `Ref` returns — the one
    // that service reports for the resource — with the languages it read off the imported file
    // beside it, and the import's own status for the parallel data resource.
    crate::state::provisioner::translate_resources::TRANSLATE_PARALLEL_DATA,
    crate::state::provisioner::translate_resources::TRANSLATE_TERMINOLOGY,
    // Amazon Comprehend's custom document classifier, publishing the ARN its `Ref` returns —
    // the one that service answered for the model it trained.
    crate::state::provisioner::comprehend_document_classifier::COMPREHEND_DOCUMENT_CLASSIFIER,
    // Amazon Web Services Resource Explorer's three resources: the Region's index, publishing
    // the ARN that service minted and the state it reports the index in, one view of it,
    // publishing the `ViewArn` that service minted, and the Region's default-view association,
    // publishing the principal the view is the default for.
    crate::state::provisioner::resource_explorer::RESOURCE_EXPLORER_INDEX,
    crate::state::provisioner::resource_explorer::RESOURCE_EXPLORER_VIEW,
    crate::state::provisioner::resource_explorer::RESOURCE_EXPLORER_DEFAULT_VIEW_ASSOCIATION,
    // AWS License Manager's three resources: the license configuration, publishing the
    // `LicenseConfigurationArn` that service minted, and the license and the grant, each
    // publishing the ARN that service minted with the version it holds the record at beside it.
    crate::state::provisioner::license_manager::LICENSEMANAGER_LICENSE_CONFIGURATION,
    crate::state::provisioner::license_manager::LICENSEMANAGER_LICENSE,
    crate::state::provisioner::license_manager::LICENSEMANAGER_GRANT,
    // API Portal's four resources: the product, one page of it and the portal that publishes
    // the products it includes, each publishing the ARN that service minted — which is its
    // physical id — and the id inside it, and the sharing policy, publishing the product it is
    // on, which is its whole identity.
    crate::state::provisioner::apiportal_resources::APIPORTAL_PRODUCT,
    crate::state::provisioner::apiportal_resources::APIPORTAL_PRODUCT_PAGE,
    crate::state::provisioner::apiportal_resources::APIPORTAL_PORTAL,
    crate::state::provisioner::apiportal_resources::APIPORTAL_PRODUCT_SHARING_POLICY,
    TRANSFER_SERVER,
    // The four AWS Transfer Family resources beside the server, each publishing the
    // identifier that service assigned and the ARN it built around it.
    crate::state::provisioner::transfer_resources::TRANSFER_CERTIFICATE,
    crate::state::provisioner::transfer_resources::TRANSFER_PROFILE,
    crate::state::provisioner::transfer_resources::TRANSFER_WORKFLOW,
    crate::state::provisioner::transfer_resources::TRANSFER_CONNECTOR,
    // The two Amazon VPC Lattice types, each publishing the ARN its `Ref` returns, the id
    // that service minted, and — for a network, the instants of its clock; for a
    // subscription, the monitored resource that service resolved.
    VPCLATTICE_SERVICE_NETWORK,
    VPCLATTICE_ACCESS_LOG_SUBSCRIPTION,
    // The four RESOURCE-ACCESS types of that service a stack really creates, each publishing
    // the ARN that service minted for the resource and the id inside it.
    VPCLATTICE_RESOURCE_GATEWAY,
    VPCLATTICE_RESOURCE_CONFIGURATION,
    VPCLATTICE_SERVICE_NETWORK_RESOURCE_ASSOCIATION,
    VPCLATTICE_SERVICE_NETWORK_VPC_ASSOCIATION,
];
