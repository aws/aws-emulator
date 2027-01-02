// SPDX-License-Identifier: CC0-1.0

//! WHICH provisioner owns a template resource type: the one catalogue mapping a declared
//! `AWS::<Namespace>::<Resource>` onto the arm of [`super::Provisioner`] that creates, changes
//! and deletes it in the service that owns it. A type with no entry here is left
//! declared-only.
//!
//! One file of [`super`]'s, because the mapping is one concern beside the arms themselves: a
//! type gains an entry here the moment its arms exist, and nothing else in the module has to
//! be read to add one.

use super::*;

/// The provisioner that owns a template resource type, or `None` for a type this emulator
/// leaves declared-only.
pub(in crate::state) fn provisioner_for(resource_type: &str) -> Option<Provisioner> {
    match resource_type {
        ram_resource_sharing::RAM_RESOURCE_SHARE => Some(Provisioner::RamResourceShare),
        ram_resource_sharing::RAM_PERMISSION => Some(Provisioner::RamPermission),
        ram_resource_sharing::RAM_PERMISSION_ASSOCIATION => {
            Some(Provisioner::RamPermissionAssociation)
        }
        FIREHOSE_DELIVERY_STREAM => Some(Provisioner::FirehoseDeliveryStream),
        KINESIS_STREAM => Some(Provisioner::KinesisStream),
        kinesisanalyticsv2_applications::KINESISANALYTICSV2_APPLICATION => Some(
            Provisioner::KinesisAnalyticsV2Resource(
                kinesisanalyticsv2_applications::Resource::Application,
            ),
        ),
        kinesisanalyticsv2_applications::KINESISANALYTICSV2_SNAPSHOT => Some(
            Provisioner::KinesisAnalyticsV2Resource(
                kinesisanalyticsv2_applications::Resource::Snapshot,
            ),
        ),
        KINESIS_CHANNEL => Some(Provisioner::KinesisChannel),
        KINESIS_STREAM_CONSUMER => Some(Provisioner::KinesisStreamConsumer),
        KINESIS_RESOURCE_POLICY => Some(Provisioner::KinesisResourcePolicy),
        CLOUDWATCH_METRIC_STREAM => Some(Provisioner::CloudWatchMetricStream),
        cloudwatch_alarms::CLOUDWATCH_ALARM => Some(Provisioner::CloudWatchAlarm),
        cloudwatch_composite_alarms::CLOUDWATCH_COMPOSITE_ALARM => {
            Some(Provisioner::CloudWatchCompositeAlarm)
        }
        CLOUDWATCH_DASHBOARD => Some(Provisioner::CloudWatchDashboard),
        ECR_PUBLIC_REPOSITORY => Some(Provisioner::EcrPublicRepository),
        ECR_REPOSITORY => Some(Provisioner::EcrRepository),
        ECR_PULL_TIME_UPDATE_EXCLUSION => Some(Provisioner::EcrPullTimeUpdateExclusion),
        ECR_SIGNING_CONFIGURATION => Some(Provisioner::EcrSigningConfiguration),
        ECR_REGISTRY_SCANNING_CONFIGURATION => {
            Some(Provisioner::EcrRegistryScanningConfiguration)
        }
        ECR_REPOSITORY_CREATION_TEMPLATE => Some(Provisioner::EcrRepositoryCreationTemplate),
        ECR_REGISTRY_POLICY => Some(Provisioner::EcrRegistryPolicy),
        ECR_REPLICATION_CONFIGURATION => Some(Provisioner::EcrReplicationConfiguration),
        EC2_VPC => Some(Provisioner::Ec2Vpc),
        ec2_instance_connect_endpoints::EC2_INSTANCE_CONNECT_ENDPOINT => {
            Some(Provisioner::Ec2InstanceConnectEndpoint)
        }
        ec2_placement_groups::EC2_PLACEMENT_GROUP => Some(Provisioner::Ec2PlacementGroup),
        EC2_SUBNET => Some(Provisioner::Ec2Subnet),
        EC2_SECURITY_GROUP => Some(Provisioner::Ec2SecurityGroup),
        EC2_VOLUME => Some(Provisioner::Ec2Volume),
        EC2_LAUNCH_TEMPLATE => Some(Provisioner::Ec2LaunchTemplate),
        AUTOSCALING_GROUP => Some(Provisioner::AutoScalingGroup),
        auto_scaling_policies::AUTOSCALING_SCALING_POLICY => {
            Some(Provisioner::AutoScalingScalingPolicy)
        }
        auto_scaling_group_children::AUTOSCALING_LIFECYCLE_HOOK => {
            Some(Provisioner::AutoScalingLifecycleHook)
        }
        auto_scaling_group_children::AUTOSCALING_SCHEDULED_ACTION => {
            Some(Provisioner::AutoScalingScheduledAction)
        }
        auto_scaling_group_children::AUTOSCALING_WARM_POOL => {
            Some(Provisioner::AutoScalingWarmPool)
        }
        AOSS_COLLECTION => Some(Provisioner::OpenSearchServerlessCollection),
        AOSS_SECURITY_POLICY => Some(Provisioner::OpenSearchServerlessSecurityPolicy),
        AOSS_VPC_ENDPOINT => Some(Provisioner::OpenSearchServerlessVpcEndpoint),
        OPENSEARCH_DOMAIN => Some(Provisioner::OpenSearchServiceDomain),
        S3_BUCKET => Some(Provisioner::S3Bucket),
        S3_BUCKET_POLICY => Some(Provisioner::S3BucketPolicy),
        S3TABLES_TABLE_BUCKET => Some(Provisioner::S3TablesTableBucket),
        S3TABLES_NAMESPACE => Some(Provisioner::S3TablesNamespace),
        S3TABLES_TABLE => Some(Provisioner::S3TablesTable),
        S3TABLES_TABLE_BUCKET_POLICY => Some(Provisioner::S3TablesTableBucketPolicy),
        S3TABLES_TABLE_POLICY => Some(Provisioner::S3TablesTablePolicy),
        S3VECTORS_VECTOR_BUCKET => Some(Provisioner::S3VectorsVectorBucket),
        S3VECTORS_INDEX => Some(Provisioner::S3VectorsIndex),
        EMR_CLUSTER => Some(Provisioner::EmrCluster),
        emr_resources::EMR_SECURITY_CONFIGURATION => Some(Provisioner::EmrSecurityConfiguration),
        emr_resources::EMR_STUDIO => Some(Provisioner::EmrStudio),
        emr_resources::EMR_STUDIO_SESSION_MAPPING => Some(Provisioner::EmrStudioSessionMapping),
        emr_serverless_applications::EMRSERVERLESS_APPLICATION => {
            Some(Provisioner::EmrServerlessApplication)
        }
        emr_containers_virtual_clusters::EMRCONTAINERS_VIRTUAL_CLUSTER => {
            Some(Provisioner::EmrContainersVirtualCluster)
        }
        emr_containers_estate::EMRCONTAINERS_JOB_TEMPLATE => {
            Some(Provisioner::EmrContainersJobTemplate)
        }
        emr_containers_estate::EMRCONTAINERS_SECURITY_CONFIGURATION => {
            Some(Provisioner::EmrContainersSecurityConfiguration)
        }
        IAM_ROLE => Some(Provisioner::IamRole),
        IAM_INSTANCE_PROFILE => Some(Provisioner::IamInstanceProfile),
        IAM_USER => Some(Provisioner::IamUser),
        IAM_ACCESS_KEY => Some(Provisioner::IamAccessKey),
        IAM_MANAGED_POLICY => Some(Provisioner::IamManagedPolicy),
        CODEPIPELINE_PIPELINE => Some(Provisioner::CodePipelinePipeline),
        CODEPIPELINE_CUSTOM_ACTION_TYPE => Some(Provisioner::CodePipelineCustomActionType),
        CODEPIPELINE_WEBHOOK => Some(Provisioner::CodePipelineWebhook),
        CODEBUILD_REPORT_GROUP => Some(Provisioner::CodeBuildReportGroup),
        CODEBUILD_PROJECT => Some(Provisioner::CodeBuildProject),
        codebuild_fleets::CODEBUILD_FLEET => Some(Provisioner::CodeBuildFleet),
        ECS_CLUSTER => Some(Provisioner::EcsCluster),
        ECS_SERVICE => Some(Provisioner::EcsService),
        ecs_capacity_providers::ECS_CAPACITY_PROVIDER => Some(Provisioner::EcsCapacityProvider),
        ecs_cluster_capacity_providers::ECS_CLUSTER_CAPACITY_PROVIDER_ASSOCIATIONS => {
            Some(Provisioner::EcsClusterCapacityProviderAssociations)
        }
        ecs_task_sets::ECS_TASK_SET => Some(Provisioner::EcsTaskSet),
        ecs_task_sets::ECS_PRIMARY_TASK_SET => Some(Provisioner::EcsPrimaryTaskSet),
        SQS_QUEUE => Some(Provisioner::SqsQueue),
        SQS_QUEUE_POLICY | SQS_QUEUE_INLINE_POLICY => Some(Provisioner::SqsQueuePolicy),
        SAGEMAKER_MODEL_PACKAGE_GROUP => Some(Provisioner::SageMakerModelPackageGroup),
        SAGEMAKER_MODEL => Some(Provisioner::SageMakerModel),
        SAGEMAKER_ENDPOINT_CONFIG => Some(Provisioner::SageMakerEndpointConfig),
        SAGEMAKER_ENDPOINT => Some(Provisioner::SageMakerEndpoint),
        SAGEMAKER_NOTEBOOK_INSTANCE => Some(Provisioner::SageMakerNotebookInstance),
        SAGEMAKER_NOTEBOOK_INSTANCE_LIFECYCLE_CONFIG => {
            Some(Provisioner::SageMakerNotebookInstanceLifecycleConfig)
        }
        SNS_TOPIC => Some(Provisioner::SnsTopic),
        SNS_TOPIC_POLICY | SNS_TOPIC_INLINE_POLICY => Some(Provisioner::SnsTopicPolicy),
        SNS_SUBSCRIPTION => Some(Provisioner::SnsSubscription),
        FIS_EXPERIMENT_TEMPLATE => Some(Provisioner::FisExperimentTemplate),
        FIS_TARGET_ACCOUNT_CONFIGURATION => Some(Provisioner::FisTargetAccountConfiguration),
        WAF_REGIONAL_IP_SET => Some(Provisioner::WafRegionalIpSet),
        WAFV2_WEB_ACL => Some(Provisioner::Wafv2WebAcl),
        WAFV2_RULE_GROUP => Some(Provisioner::Wafv2RuleGroup),
        WAFV2_IP_SET => Some(Provisioner::Wafv2IpSet),
        WAFV2_REGEX_PATTERN_SET => Some(Provisioner::Wafv2RegexPatternSet),
        WAFV2_WEB_ACL_ASSOCIATION => Some(Provisioner::Wafv2WebAclAssociation),
        wafv2_logging::WAFV2_LOGGING_CONFIGURATION => {
            Some(Provisioner::Wafv2LoggingConfiguration)
        }
        GLUE_JOB => Some(Provisioner::GlueJob),
        GLUE_TRIGGER => Some(Provisioner::GlueTrigger),
        GLUE_DATABASE => Some(Provisioner::GlueDatabase),
        GLUE_TABLE => Some(Provisioner::GlueTable),
        GLUE_CRAWLER => Some(Provisioner::GlueCrawler),
        GLUE_TABLE_OPTIMIZER => Some(Provisioner::GlueTableOptimizer),
        glue_classifiers::GLUE_CLASSIFIER => Some(Provisioner::GlueClassifier),
        glue_connections::GLUE_CONNECTION => Some(Provisioner::GlueConnection),
        glue_connections::GLUE_CONNECTION_TYPE => Some(Provisioner::GlueConnectionType),
        glue_partitions::GLUE_PARTITION => Some(Provisioner::GluePartition),
        glue_schema_registry::GLUE_REGISTRY => Some(Provisioner::GlueRegistry),
        glue_schema_registry::GLUE_SCHEMA => Some(Provisioner::GlueSchema),
        glue_schema_registry::GLUE_SCHEMA_VERSION => Some(Provisioner::GlueSchemaVersion),
        glue_schema_registry::GLUE_SCHEMA_VERSION_METADATA => {
            Some(Provisioner::GlueSchemaVersionMetadata)
        }
        glue_catalog_encryption::GLUE_DATA_CATALOG_ENCRYPTION_SETTINGS => {
            Some(Provisioner::GlueDataCatalogEncryptionSettings)
        }
        glue_user_defined_functions::GLUE_USER_DEFINED_FUNCTION => {
            Some(Provisioner::GlueUserDefinedFunction)
        }
        glue_data_quality::GLUE_DATA_QUALITY_RULESET => {
            Some(Provisioner::GlueDataQualityRuleset)
        }
        glue_data_quality::GLUE_CUSTOM_ENTITY_TYPE => Some(Provisioner::GlueCustomEntityType),
        glue_integration_properties::GLUE_INTEGRATION_RESOURCE_PROPERTY => {
            Some(Provisioner::GlueIntegrationResourceProperty)
        }
        glue_workflows::GLUE_WORKFLOW => Some(Provisioner::GlueWorkflow),
        glue_workflows::GLUE_SECURITY_CONFIGURATION => {
            Some(Provisioner::GlueSecurityConfiguration)
        }
        GRAFANA_WORKSPACE => Some(Provisioner::GrafanaWorkspace),
        GUARDDUTY_DETECTOR => Some(Provisioner::GuardDutyDetector),
        GUARDDUTY_IP_SET => Some(Provisioner::GuardDutyIpSet),
        KMS_KEY => Some(Provisioner::KmsKey),
        KMS_ALIAS => Some(Provisioner::KmsAlias),
        MSK_CLUSTER => Some(Provisioner::MskCluster),
        MSK_SERVERLESS_CLUSTER => Some(Provisioner::MskServerlessCluster),
        MSK_CONFIGURATION => Some(Provisioner::MskConfiguration),
        MSK_CLUSTER_POLICY => Some(Provisioner::MskClusterPolicy),
        MQ_BROKER => Some(Provisioner::MqBroker),
        MQ_CONFIGURATION => Some(Provisioner::MqConfiguration),
        RDS_DB_INSTANCE => Some(Provisioner::RdsDbInstance),
        RDS_DB_CLUSTER => Some(Provisioner::RdsDbCluster),
        ELASTICACHE_CACHE_CLUSTER => Some(Provisioner::ElastiCacheCacheCluster),
        ELASTICACHE_SERVERLESS_CACHE => Some(Provisioner::ElastiCacheServerlessCache),
        ELASTICACHE_REPLICATION_GROUP => Some(Provisioner::ElastiCacheReplicationGroup),
        ELASTICACHE_SUBNET_GROUP => Some(Provisioner::ElastiCacheSubnetGroup),
        RDS_DB_SUBNET_GROUP => Some(Provisioner::RdsDbSubnetGroup),
        rds_option_groups::RDS_OPTION_GROUP => Some(Provisioner::RdsOptionGroup),
        RDS_DB_PARAMETER_GROUP => Some(Provisioner::RdsDbParameterGroup),
        RDS_DB_CLUSTER_PARAMETER_GROUP => Some(Provisioner::RdsDbClusterParameterGroup),
        rds_snapshots::RDS_DB_SNAPSHOT => Some(Provisioner::RdsDbSnapshot),
        rds_snapshots::RDS_CLUSTER_SNAPSHOT => Some(Provisioner::RdsClusterSnapshot),
        rds_cluster_endpoints::RDS_DB_CLUSTER_ENDPOINT => {
            Some(Provisioner::RdsDbClusterEndpoint)
        }
        rds_global_clusters::RDS_GLOBAL_CLUSTER => Some(Provisioner::RdsGlobalCluster),
        rds_event_subscriptions::RDS_EVENT_SUBSCRIPTION => {
            Some(Provisioner::RdsEventSubscription)
        }
        neptune_relational::NEPTUNE_DB_CLUSTER => Some(Provisioner::NeptuneDbCluster),
        neptune_relational::NEPTUNE_DB_INSTANCE => Some(Provisioner::NeptuneDbInstance),
        neptune_relational::NEPTUNE_DB_PARAMETER_GROUP => {
            Some(Provisioner::NeptuneDbParameterGroup)
        }
        neptune_relational::NEPTUNE_DB_CLUSTER_PARAMETER_GROUP => {
            Some(Provisioner::NeptuneDbClusterParameterGroup)
        }
        neptune_relational::NEPTUNE_DB_SUBNET_GROUP => Some(Provisioner::NeptuneDbSubnetGroup),
        neptune_relational::NEPTUNE_EVENT_SUBSCRIPTION => {
            Some(Provisioner::NeptuneEventSubscription)
        }
        neptune_relational::NEPTUNE_GLOBAL_CLUSTER => Some(Provisioner::NeptuneGlobalCluster),
        docdb_resources::DOCDB_DB_CLUSTER => Some(Provisioner::DocdbDbCluster),
        docdb_resources::DOCDB_DB_INSTANCE => Some(Provisioner::DocdbDbInstance),
        docdb_resources::DOCDB_DB_SUBNET_GROUP => Some(Provisioner::DocdbDbSubnetGroup),
        docdb_resources::DOCDB_DB_CLUSTER_PARAMETER_GROUP => {
            Some(Provisioner::DocdbDbClusterParameterGroup)
        }
        docdb_resources::DOCDB_EVENT_SUBSCRIPTION => Some(Provisioner::DocdbEventSubscription),
        docdb_resources::DOCDB_GLOBAL_CLUSTER => Some(Provisioner::DocdbGlobalCluster),
        RDS_DB_PROXY => Some(Provisioner::RdsDbProxy),
        RDS_DB_PROXY_TARGET_GROUP => Some(Provisioner::RdsDbProxyTargetGroup),
        REDSHIFT_CLUSTER => Some(Provisioner::RedshiftCluster),
        REDSHIFT_CLUSTER_SUBNET_GROUP => Some(Provisioner::RedshiftClusterSubnetGroup),
        REDSHIFT_CLUSTER_PARAMETER_GROUP => Some(Provisioner::RedshiftClusterParameterGroup),
        REDSHIFT_SNAPSHOT_COPY_GRANT => Some(Provisioner::RedshiftSnapshotCopyGrant),
        redshift_event_subscriptions::REDSHIFT_EVENT_SUBSCRIPTION => {
            Some(Provisioner::RedshiftEventSubscription)
        }
        redshift_snapshot_schedules::REDSHIFT_SNAPSHOT_SCHEDULE => {
            Some(Provisioner::RedshiftSnapshotSchedule)
        }
        redshift_usage_limits::REDSHIFT_USAGE_LIMIT => Some(Provisioner::RedshiftUsageLimit),
        redshift_scheduled_actions::REDSHIFT_SCHEDULED_ACTION => {
            Some(Provisioner::RedshiftScheduledAction)
        }
        redshift_cluster_snapshots::REDSHIFT_SNAPSHOT => Some(Provisioner::RedshiftSnapshot),
        EVENTS_RULE => Some(Provisioner::EventsRule),
        EVENTS_EVENT_BUS => Some(Provisioner::EventsEventBus),
        EVENTS_EVENT_BUS_POLICY => Some(Provisioner::EventsEventBusPolicy),
        EVENTS_ARCHIVE => Some(Provisioner::EventsArchive),
        EVENTS_CONNECTION => Some(Provisioner::EventsConnection),
        EVENTS_API_DESTINATION => Some(Provisioner::EventsApiDestination),
        EVENTS_ENDPOINT => Some(Provisioner::EventsEndpoint),
        PIPES_PIPE => Some(Provisioner::PipesPipe),
        POLLY_LEXICON => Some(Provisioner::PollyLexicon),
        RESOURCE_GROUPS_GROUP => Some(Provisioner::ResourceGroupsGroup),
        APPLICATION_INSIGHTS_APPLICATION => Some(Provisioner::ApplicationInsightsApplication),
        SSM_PARAMETER => Some(Provisioner::SsmParameter),
        SSM_ASSOCIATION => Some(Provisioner::SsmAssociation),
        ssm_maintenance_windows::SSM_MAINTENANCE_WINDOW => Some(Provisioner::SsmMaintenanceWindow),
        ssm_maintenance_windows::SSM_MAINTENANCE_WINDOW_TARGET => {
            Some(Provisioner::SsmMaintenanceWindowTarget)
        }
        ssm_maintenance_windows::SSM_MAINTENANCE_WINDOW_TASK => {
            Some(Provisioner::SsmMaintenanceWindowTask)
        }
        ssm_ops_items::SSM_OPS_ITEM => Some(Provisioner::SsmOpsItem),
        ssm_resource_policies::SSM_RESOURCE_POLICY => Some(Provisioner::SsmResourcePolicy),
        ssm_service_settings::SSM_SERVICE_SETTING => Some(Provisioner::SsmServiceSetting),
        ssm_documents::SSM_DOCUMENT => Some(Provisioner::SsmDocument),
        // The two Amazon Application Recovery Controller ZONAL SHIFT types, each a
        // configuration ARC holds about something that already exists
        // ([`arc_zonal_shift`]).
        arc_zonal_shift::ARC_ZONAL_SHIFT_ZONAL_AUTOSHIFT_CONFIGURATION => {
            Some(Provisioner::ArcZonalShiftZonalAutoshiftConfiguration)
        }
        arc_zonal_shift::ARC_ZONAL_SHIFT_AUTOSHIFT_OBSERVER_NOTIFICATION_STATUS => {
            Some(Provisioner::ArcZonalShiftAutoshiftObserverNotificationStatus)
        }
        // The Amazon Application Recovery Controller REGION SWITCH plan, created in that
        // service itself ([`arc_region_switch_plans`]).
        arc_region_switch_plans::ARC_REGION_SWITCH_PLAN => Some(Provisioner::ArcRegionSwitchPlan),
        codeconnections_resources::CODECONNECTIONS_CONNECTION => {
            Some(Provisioner::CodeConnectionsConnection)
        }
        codeconnections_resources::CODECONNECTIONS_HOST => Some(Provisioner::CodeConnectionsHost),
        // The same connection at the EARLIER endpoint of that API, created in that endpoint
        // itself ([`codestarconnections_resources`]).
        codestarconnections_resources::CODESTARCONNECTIONS_CONNECTION => {
            Some(Provisioner::CodeStarConnectionsConnection)
        }
        // The AWS Auto Scaling SCALING PLAN, created in that service itself
        // ([`autoscaling_plans`]).
        autoscaling_plans::AUTOSCALING_PLANS_SCALING_PLAN => {
            Some(Provisioner::AutoScalingPlansScalingPlan)
        }
        STEP_FUNCTIONS_ACTIVITY => Some(Provisioner::StepFunctionsActivity),
        SCHEDULER_SCHEDULE_GROUP => Some(Provisioner::SchedulerScheduleGroup),
        SCHEDULER_SCHEDULE => Some(Provisioner::SchedulerSchedule),
        COGNITO_USER_POOL_GROUP => Some(Provisioner::CognitoUserPoolGroup),
        // The six types a template declares ON a user pool that exists, each provisioned by the
        // one call of Amazon Cognito's that writes it ([`super::cognito_user_pool_bindings`]).
        super::cognito_user_pool_bindings::COGNITO_LOG_DELIVERY_CONFIGURATION => {
            Some(Provisioner::CognitoLogDeliveryConfiguration)
        }
        super::cognito_user_pool_bindings::COGNITO_USER_POOL_RISK_CONFIGURATION_ATTACHMENT => {
            Some(Provisioner::CognitoUserPoolRiskConfigurationAttachment)
        }
        super::cognito_user_pool_bindings::COGNITO_USER_POOL_UI_CUSTOMIZATION_ATTACHMENT => {
            Some(Provisioner::CognitoUserPoolUICustomizationAttachment)
        }
        super::cognito_user_pool_bindings::COGNITO_USER_POOL_USER_TO_GROUP_ATTACHMENT => {
            Some(Provisioner::CognitoUserPoolUserToGroupAttachment)
        }
        super::cognito_user_pool_bindings::COGNITO_MANAGED_LOGIN_BRANDING => {
            Some(Provisioner::CognitoManagedLoginBranding)
        }
        super::cognito_user_pool_bindings::COGNITO_TERMS => Some(Provisioner::CognitoTerms),
        ACM_ACME_ENDPOINT => Some(Provisioner::AcmAcmeEndpoint),
        // The DOMAIN VALIDATION of such an endpoint, created in ACM itself
        // ([`super::acm_resources`]).
        super::acm_resources::ACM_ACME_DOMAIN_VALIDATION => {
            Some(Provisioner::AcmAcmeDomainValidation)
        }
        // The EXTERNAL ACCOUNT BINDING of such an endpoint, created in ACM itself
        // ([`super::acm_resources`]).
        super::acm_resources::ACM_ACME_EXTERNAL_ACCOUNT_BINDING => {
            Some(Provisioner::AcmAcmeExternalAccountBinding)
        }
        ACM_CERTIFICATE => Some(Provisioner::AcmCertificate),
        ACMPCA_CERTIFICATE_AUTHORITY => Some(Provisioner::AcmPcaCertificateAuthority),
        ACMPCA_CERTIFICATE => Some(Provisioner::AcmPcaCertificate),
        ACMPCA_CERTIFICATE_AUTHORITY_ACTIVATION => {
            Some(Provisioner::AcmPcaCertificateAuthorityActivation)
        }
        ACMPCA_PERMISSION => Some(Provisioner::AcmPcaPermission),
        ROUTE53RESOLVER_ENDPOINT => Some(Provisioner::Route53ResolverEndpoint),
        ROUTE53RESOLVER_RULE => Some(Provisioner::Route53ResolverRule),
        ROUTE53RESOLVER_RULE_ASSOCIATION => Some(Provisioner::Route53ResolverRuleAssociation),
        ROUTE53RESOLVER_FIREWALL_DOMAIN_LIST => {
            Some(Provisioner::Route53ResolverFirewallDomainList)
        }
        ROUTE53RESOLVER_FIREWALL_RULE_GROUP => Some(Provisioner::Route53ResolverFirewallRuleGroup),
        ROUTE53RESOLVER_FIREWALL_RULE_GROUP_ASSOCIATION => {
            Some(Provisioner::Route53ResolverFirewallRuleGroupAssociation)
        }
        ROUTE53RESOLVER_QUERY_LOGGING_CONFIG => {
            Some(Provisioner::Route53ResolverQueryLoggingConfig)
        }
        ROUTE53RESOLVER_QUERY_LOGGING_CONFIG_ASSOCIATION => {
            Some(Provisioner::Route53ResolverQueryLoggingConfigAssociation)
        }
        ROUTE53RESOLVER_CONFIG => Some(Provisioner::Route53ResolverConfig),
        ROUTE53RESOLVER_DNSSEC_CONFIG => Some(Provisioner::Route53ResolverDnssecConfig),
        ROUTE53RESOLVER_OUTPOST_RESOLVER => Some(Provisioner::Route53ResolverOutpostResolver),
        ROUTE53_HOSTED_ZONE => Some(Provisioner::Route53HostedZone),
        ROUTE53_RECORD_SET => Some(Provisioner::Route53RecordSet),
        ROUTE53_RECORD_SET_GROUP => Some(Provisioner::Route53RecordSetGroup),
        ROUTE53_HEALTH_CHECK => Some(Provisioner::Route53HealthCheck),
        ROUTE53_CIDR_COLLECTION => Some(Provisioner::Route53CidrCollection),
        ROUTE53_DELEGATION_SET => Some(Provisioner::Route53DelegationSet),
        ROUTE53_TRAFFIC_POLICY => Some(Provisioner::Route53TrafficPolicy),
        ELASTIC_BEANSTALK_APPLICATION => Some(Provisioner::ElasticBeanstalkApplication),
        ELASTIC_BEANSTALK_APPLICATION_VERSION => {
            Some(Provisioner::ElasticBeanstalkApplicationVersion)
        }
        ELASTIC_BEANSTALK_CONFIGURATION_TEMPLATE => {
            Some(Provisioner::ElasticBeanstalkConfigurationTemplate)
        }
        ELASTIC_BEANSTALK_ENVIRONMENT => Some(Provisioner::ElasticBeanstalkEnvironment),
        TRANSFER_SERVER => Some(Provisioner::TransferServer),
        // The four Transfer Family resources beside the server, each created in that service
        // itself ([`transfer_resources`]); the one set of arms serves every one of them, so
        // the resource kind travels on the variant.
        transfer_resources::TRANSFER_CERTIFICATE
        | transfer_resources::TRANSFER_PROFILE
        | transfer_resources::TRANSFER_WORKFLOW
        | transfer_resources::TRANSFER_CONNECTOR => {
            transfer_resources::resource_of(resource_type).map(Provisioner::TransferResource)
        }
        CODEDEPLOY_APPLICATION => Some(Provisioner::CodeDeployApplication),
        CODEDEPLOY_DEPLOYMENT_GROUP => Some(Provisioner::CodeDeployDeploymentGroup),
        CODEDEPLOY_DEPLOYMENT_CONFIG => Some(Provisioner::CodeDeployDeploymentConfig),
        BATCH_COMPUTE_ENVIRONMENT => Some(Provisioner::BatchComputeEnvironment),
        BATCH_JOB_QUEUE => Some(Provisioner::BatchJobQueue),
        BATCH_JOB_DEFINITION => Some(Provisioner::BatchJobDefinition),
        BATCH_SERVICE_ENVIRONMENT => Some(Provisioner::BatchServiceEnvironment),
        BATCH_SCHEDULING_POLICY => Some(Provisioner::BatchSchedulingPolicy),
        BATCH_QUOTA_SHARE => Some(Provisioner::BatchQuotaShare),
        BATCH_CONSUMABLE_RESOURCE => Some(Provisioner::BatchConsumableResource),
        EKS_ACCESS_ENTRY => Some(Provisioner::EksAccessEntry),
        EKS_CLUSTER => Some(Provisioner::EksCluster),
        EKS_ADDON => Some(Provisioner::EksAddon),
        EKS_NODEGROUP => Some(Provisioner::EksNodegroup),
        EKS_POD_IDENTITY_ASSOCIATION => Some(Provisioner::EksPodIdentityAssociation),
        eks_identity_provider_config::EKS_IDENTITY_PROVIDER_CONFIG => {
            Some(Provisioner::EksIdentityProviderConfig)
        }
        eks_capabilities::EKS_CAPABILITY => Some(Provisioner::EksCapability),
        eks_capabilities::EKS_CERTIFICATE_AUTHORITY => Some(Provisioner::EksCertificateAuthority),
        APIGATEWAY_DOMAIN_NAME => Some(Provisioner::ApiGatewayDomainName),
        APIGATEWAY_BASE_PATH_MAPPING => Some(Provisioner::ApiGatewayBasePathMapping),
        APIGATEWAYV2_API => Some(Provisioner::ApiGatewayV2Api),
        APIGATEWAYV2_DOMAIN_NAME => Some(Provisioner::ApiGatewayV2DomainName),
        APIGATEWAYV2_API_MAPPING => Some(Provisioner::ApiGatewayV2ApiMapping),
        APIGATEWAYV2_INTEGRATION => Some(Provisioner::ApiGatewayV2Integration),
        APIGATEWAYV2_ROUTE => Some(Provisioner::ApiGatewayV2Route),
        APIGATEWAYV2_STAGE => Some(Provisioner::ApiGatewayV2Stage),
        APIGATEWAYV2_DEPLOYMENT => Some(Provisioner::ApiGatewayV2Deployment),
        APIGATEWAYV2_AUTHORIZER => Some(Provisioner::ApiGatewayV2Authorizer),
        APIGATEWAYV2_INTEGRATION_RESPONSE => Some(Provisioner::ApiGatewayV2IntegrationResponse),
        APIGATEWAYV2_ROUTE_RESPONSE => Some(Provisioner::ApiGatewayV2RouteResponse),
        APIGATEWAYV2_MODEL => Some(Provisioner::ApiGatewayV2Model),
        APIGATEWAYV2_ROUTING_RULE => Some(Provisioner::ApiGatewayV2RoutingRule),
        APIGATEWAYV2_VPC_LINK => Some(Provisioner::ApiGatewayV2VpcLink),
        apigatewayv2_portal_products::APIGATEWAYV2_PORTAL_PRODUCT => {
            Some(Provisioner::ApiGatewayV2PortalProduct)
        }
        apigatewayv2_managed_overrides::APIGATEWAYV2_MANAGED_OVERRIDES => {
            Some(Provisioner::ApiGatewayV2ManagedOverrides)
        }
        CODECOMMIT_REPOSITORY => Some(Provisioner::CodeCommitRepository),
        CODEARTIFACT_DOMAIN => Some(Provisioner::CodeArtifactDomain),
        CODEARTIFACT_REPOSITORY => Some(Provisioner::CodeArtifactRepository),
        codeartifact_package_groups::CODEARTIFACT_PACKAGE_GROUP => {
            Some(Provisioner::CodeArtifactPackageGroup)
        }
        SES_EMAIL_IDENTITY => Some(Provisioner::SesEmailIdentity),
        SES_RECEIPT_RULE_SET => Some(Provisioner::SesReceiptRuleSet),
        SES_RECEIPT_RULE => Some(Provisioner::SesReceiptRule),
        BACKUP_VAULT => Some(Provisioner::BackupVault),
        BACKUP_PLAN => Some(Provisioner::BackupPlan),
        BACKUP_SELECTION => Some(Provisioner::BackupSelection),
        // Each of the other five AWS Backup resources names which of the five it is, so the one
        // set of arms serves every type; the catalogue still lists every provisioned type here.
        backup_resources::BACKUP_LOGICALLY_AIR_GAPPED_BACKUP_VAULT
        | backup_resources::BACKUP_REPORT_PLAN
        | backup_resources::BACKUP_RESTORE_TESTING_PLAN
        | backup_resources::BACKUP_RESTORE_TESTING_SELECTION
        | backup_resources::BACKUP_TIERING_CONFIGURATION => {
            backup_resources::resource_of(resource_type).map(Provisioner::BackupResource)
        }
        // The LEGAL HOLD is reached through its own arms: its identity is the one AWS Backup
        // mints, it takes no update at all, and what undoes its create is that service's own
        // cancellation rather than a delete ([`backup_legal_holds`]).
        backup_legal_holds::BACKUP_LEGAL_HOLD => Some(Provisioner::BackupLegalHold),
        BEDROCK_GUARDRAIL => Some(Provisioner::BedrockGuardrail),
        BEDROCK_KNOWLEDGE_BASE => Some(Provisioner::BedrockKnowledgeBase),
        BEDROCK_DATA_SOURCE => Some(Provisioner::BedrockDataSource),
        BEDROCK_FLOW => Some(Provisioner::BedrockFlow),
        BEDROCK_PROMPT => Some(Provisioner::BedrockPrompt),
        BEDROCK_PROMPT_VERSION => Some(Provisioner::BedrockPromptVersion),
        BEDROCK_RETRIEVAL_INSTRUCTION => Some(Provisioner::BedrockRetrievalInstruction),
        BEDROCK_FLOW_VERSION => Some(Provisioner::BedrockFlowVersion),
        BEDROCK_FLOW_ALIAS => Some(Provisioner::BedrockFlowAlias),
        BEDROCK_SESSION => Some(Provisioner::BedrockSession),
        BEDROCK_APPLICATION_INFERENCE_PROFILE => {
            Some(Provisioner::BedrockApplicationInferenceProfile)
        }
        BEDROCK_AGENTCORE_WORKLOAD_IDENTITY => {
            Some(Provisioner::BedrockAgentCoreWorkloadIdentity)
        }
        BRAKET_SPENDING_LIMIT => Some(Provisioner::BraketSpendingLimit),
        serverlessrepo_applications::SERVERLESSREPO_APPLICATION => {
            Some(Provisioner::ServerlessRepoApplication)
        }
        agent_registry_resources::AGENT_REGISTRY_REGISTRY => {
            Some(Provisioner::AgentRegistryRegistry)
        }
        agent_registry_resources::AGENT_REGISTRY_REGISTRY_RECORD => {
            Some(Provisioner::AgentRegistryRegistryRecord)
        }
        devops_agent_resources::DEVOPSAGENT_AGENT_SPACE => Some(Provisioner::DevOpsAgentAgentSpace),
        devops_agent_resources::DEVOPSAGENT_ASSOCIATION => Some(Provisioner::DevOpsAgentAssociation),
        devops_agent_resources::DEVOPSAGENT_PRIVATE_CONNECTION => {
            Some(Provisioner::DevOpsAgentPrivateConnection)
        }
        template::APS_WORKSPACE => Some(Provisioner::ApsWorkspace),
        template::APS_ANOMALY_DETECTOR => Some(Provisioner::ApsAnomalyDetector),
        template::APS_RESOURCE_POLICY => Some(Provisioner::ApsResourcePolicy),
        template::APS_RULE_GROUPS_NAMESPACE => Some(Provisioner::ApsRuleGroupsNamespace),
        budgets::BUDGETS_BUDGET => Some(Provisioner::BudgetsBudget),
        budgets::BUDGETS_ACTION => Some(Provisioner::BudgetsAction),
        AIOPS_INVESTIGATION_GROUP => Some(Provisioner::AiOpsInvestigationGroup),
        GAMELIFT_BUILD => Some(Provisioner::GameLiftBuild),
        GAMELIFT_SCRIPT => Some(Provisioner::GameLiftScript),
        HEALTHLAKE_FHIR_DATASTORE => Some(Provisioner::HealthLakeFhirDatastore),
        HEALTHLAKE_DATA_TRANSFORMATION_PROFILE => {
            Some(Provisioner::HealthLakeDataTransformationProfile)
        }
        health_imaging_datastores::HEALTH_IMAGING_DATASTORE => {
            Some(Provisioner::HealthImagingDatastore)
        }
        SSM_QUICKSETUP_CONFIGURATION_MANAGER => {
            Some(Provisioner::SsmQuickSetupConfigurationManager)
        }
        DIRECT_CONNECT_GATEWAY => Some(Provisioner::DirectConnectGateway),
        DIRECT_CONNECT_RESILIENCY_GROUP => Some(Provisioner::DirectConnectResiliencyGroup),
        IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION => {
            Some(Provisioner::IotCoreDeviceAdvisorSuiteDefinition)
        }
        IOTSITEWISE_ASSET_MODEL => Some(Provisioner::IotSiteWiseAssetModel),
        BCM_DASHBOARD => Some(Provisioner::BcmDashboard),
        BCM_SCHEDULED_REPORT => Some(Provisioner::BcmScheduledReport),
        APPLICATION_SIGNALS_SERVICE_LEVEL_OBJECTIVE => {
            Some(Provisioner::ApplicationSignalsServiceLevelObjective)
        }
        APPLICATION_SIGNALS_GROUPING_CONFIGURATION => {
            Some(Provisioner::ApplicationSignalsGroupingConfiguration)
        }
        APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG => {
            Some(Provisioner::ApplicationSignalsInstrumentationConfig)
        }
        CLEANROOMSML_TRAINING_DATASET => Some(Provisioner::CleanRoomsMlTrainingDataset),
        cleanrooms_estate::CLEANROOMS_COLLABORATION => Some(Provisioner::CleanRoomsCollaboration),
        cleanrooms_estate::CLEANROOMS_MEMBERSHIP => Some(Provisioner::CleanRoomsMembership),
        cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM => {
            Some(Provisioner::CleanRoomsMlConfiguredModelAlgorithm)
        }
        cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM_ASSOCIATION => {
            Some(Provisioner::CleanRoomsMlConfiguredModelAlgorithmAssociation)
        }
        cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE => {
            Some(Provisioner::CleanRoomsConfiguredTable)
        }
        cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE_ASSOCIATION => {
            Some(Provisioner::CleanRoomsConfiguredTableAssociation)
        }
        cleanrooms_tables::CLEANROOMS_ANALYSIS_TEMPLATE => {
            Some(Provisioner::CleanRoomsAnalysisTemplate)
        }
        cleanrooms_tables::CLEANROOMS_PRIVACY_BUDGET_TEMPLATE => {
            Some(Provisioner::CleanRoomsPrivacyBudgetTemplate)
        }
        CLOUDHSM_CLUSTER => Some(Provisioner::CloudHsmCluster),
        AMPLIFYUIBUILDER_COMPONENT => Some(Provisioner::AmplifyUiBuilderComponent),
        AMPLIFYUIBUILDER_FORM => Some(Provisioner::AmplifyUiBuilderForm),
        AMPLIFYUIBUILDER_THEME => Some(Provisioner::AmplifyUiBuilderTheme),
        AMPLIFY_APP => Some(Provisioner::AmplifyApp),
        AMPLIFY_BRANCH => Some(Provisioner::AmplifyBranch),
        MWAA_ENVIRONMENT => Some(Provisioner::MwaaEnvironment),
        DIRECTORY_SERVICE_MICROSOFT_AD => Some(Provisioner::DirectoryServiceDirectory(
            directory_service_directories::DirectoryKind::MicrosoftAd,
        )),
        DIRECTORY_SERVICE_SIMPLE_AD => Some(Provisioner::DirectoryServiceDirectory(
            directory_service_directories::DirectoryKind::SimpleAd,
        )),

        XRAY_SAMPLING_RULE => Some(Provisioner::XraySamplingRule),
        XRAY_GROUP => Some(Provisioner::XrayGroup),
        XRAY_RESOURCE_POLICY => Some(Provisioner::XrayResourcePolicy),
        SYNTHETICS_CANARY => Some(Provisioner::SyntheticsCanary),
        SYNTHETICS_GROUP => Some(Provisioner::SyntheticsGroup),
        DETECTIVE_GRAPH => Some(Provisioner::DetectiveGraph),
        // The two AWS Deadline Cloud licensing types, which share one set of arms: the variant
        // carries which of them the declaration is.
        other if deadline_resources::resource_of(other).is_some() => {
            deadline_resources::resource_of(other).map(Provisioner::DeadlineResource)
        }
        // The four AWS Global Accelerator types, which share one set of arms: the variant
        // carries which of them the declaration is.
        other if global_accelerator::resource_of(other).is_some() => {
            global_accelerator::resource_of(other).map(Provisioner::GlobalAccelerator)
        }
        CODEGURUPROFILER_PROFILING_GROUP => Some(Provisioner::CodeGuruProfilerProfilingGroup),
        internetmonitor_monitors::INTERNETMONITOR_MONITOR => {
            Some(Provisioner::InternetMonitorMonitor)
        }
        // Each Security Hub V2 resource names which of the three it is, so the one set of
        // arms serves every type; the catalogue still lists every provisioned type here.
        securityhub_v2::SECURITYHUB_HUB_V2
        | securityhub_v2::SECURITYHUB_AGGREGATOR_V2
        | securityhub_v2::SECURITYHUB_AUTOMATION_RULE_V2 => {
            securityhub_v2::resource_of(resource_type).map(Provisioner::SecurityHubV2)
        }

        inspectorv2_resources::INSPECTORV2_FILTER => Some(Provisioner::InspectorV2Filter),
        inspectorv2_resources::INSPECTORV2_CODE_SECURITY_SCAN_CONFIGURATION => {
            Some(Provisioner::InspectorV2CodeSecurityScanConfiguration)
        }
        CHATBOT_CUSTOM_ACTION => Some(Provisioner::ChatbotCustomAction),
        SUPPORTAUTHZ_SUPPORT_PERMIT => Some(Provisioner::SupportAuthZSupportPermit),
        // Each AWS Glue DataBrew resource names which of the six it is, so the one set of arms
        // serves all of them ([`databrew_resources::resource_of`] is the one reading of those
        // type names).
        databrew_resources::DATABREW_DATASET
        | databrew_resources::DATABREW_JOB
        | databrew_resources::DATABREW_PROJECT
        | databrew_resources::DATABREW_RECIPE
        | databrew_resources::DATABREW_RULESET
        | databrew_resources::DATABREW_SCHEDULE => {
            databrew_resources::resource_of(resource_type).map(Provisioner::DataBrewResource)
        }
        CONFIG_CONFIGURATION_RECORDER => Some(Provisioner::ConfigConfigurationRecorder),
        CONFIG_DELIVERY_CHANNEL => Some(Provisioner::ConfigDeliveryChannel),
        CONFIG_CONFIG_RULE => Some(Provisioner::ConfigConfigRule),
        // Each MemoryDB group names which of the two it is, so the one pair of arms serves
        // both types; the catalogue still lists every provisioned type here.
        MEMORYDB_PARAMETER_GROUP => {
            Some(Provisioner::MemoryDbGroup(memorydb_groups::Group::Parameter))
        }
        MEMORYDB_SUBNET_GROUP => Some(Provisioner::MemoryDbGroup(memorydb_groups::Group::Subnet)),
        // Each MemoryDB access-control type names which of the two it is, so the one set of
        // arms serves both types; the catalogue still lists every provisioned type here.
        memorydb_access::MEMORYDB_USER | memorydb_access::MEMORYDB_ACL => {
            memorydb_access::Access::of(resource_type).map(Provisioner::MemoryDbAccess)
        }
        CUSTOMER_PROFILES_DOMAIN => Some(Provisioner::CustomerProfilesDomain),
        NEPTUNE_GRAPH_GRAPH => Some(Provisioner::NeptuneGraphGraph),
        NEPTUNE_GRAPH_GRAPH_SNAPSHOT => Some(Provisioner::NeptuneGraphGraphSnapshot),
        REDSHIFT_SERVERLESS_NAMESPACE => Some(Provisioner::RedshiftServerlessNamespace),
        REDSHIFT_SERVERLESS_WORKGROUP => Some(Provisioner::RedshiftServerlessWorkgroup),
        REDSHIFT_SERVERLESS_SNAPSHOT => Some(Provisioner::RedshiftServerlessSnapshot),
        APPFLOW_CONNECTOR_PROFILE => Some(Provisioner::AppFlowConnectorProfile),
        APPFLOW_FLOW => Some(Provisioner::AppFlowFlow),
        APPFLOW_CONNECTOR => Some(Provisioner::AppFlowConnector),
        APPINTEGRATIONS_DATA_INTEGRATION => Some(Provisioner::AppIntegrationsDataIntegration),
        // Each of the other two AppIntegrations resources names which of them it is, so the one
        // set of arms serves both types; the catalogue still lists every provisioned type here.
        APPINTEGRATIONS_APPLICATION | APPINTEGRATIONS_EVENT_INTEGRATION => {
            appintegrations_resources::Resource::of(resource_type)
                .map(Provisioner::AppIntegrationsResource)
        }
        RBIN_RULE => Some(Provisioner::RbinRule),
        // Each Kinesis Video Streams resource names which of the two it is, so the one set of
        // arms serves both types; the catalogue still lists every provisioned type here.
        KINESISVIDEO_STREAM => Some(Provisioner::KinesisVideoResource(
            kinesis_video::Resource::Stream,
        )),
        KINESISVIDEO_SIGNALING_CHANNEL => Some(Provisioner::KinesisVideoResource(
            kinesis_video::Resource::SignalingChannel,
        )),
        DLM_LIFECYCLE_POLICY => Some(Provisioner::DlmLifecyclePolicy),
        OMICS_RUN_GROUP => Some(Provisioner::OmicsRunGroup),
        // Each other `AWS::Omics::*` type names which of the five it is, so the one set of arms
        // serves them all; the catalogue still lists every provisioned type here.
        omics_resources::OMICS_REFERENCE_STORE
        | omics_resources::OMICS_SEQUENCE_STORE
        | omics_resources::OMICS_RUN_CACHE
        | omics_resources::OMICS_WORKFLOW
        | omics_resources::OMICS_WORKFLOW_VERSION => {
            omics_resources::omics_resource_of(resource_type).map(Provisioner::OmicsResource)
        }
        // Each AWS Network Security Manager entity names which of the four it is, so the one
        // set of arms serves every type; the catalogue still lists every provisioned type here.
        NETWORK_SECURITY_MANAGER_RULE => Some(Provisioner::NetworkSecurityManagerEntity(
            network_security_manager::Entity::Rule,
        )),
        NETWORK_SECURITY_MANAGER_TEMPLATE => Some(Provisioner::NetworkSecurityManagerEntity(
            network_security_manager::Entity::Template,
        )),
        NETWORK_SECURITY_MANAGER_POLICY => Some(Provisioner::NetworkSecurityManagerEntity(
            network_security_manager::Entity::Policy,
        )),
        NETWORK_SECURITY_MANAGER_SCOPE => Some(Provisioner::NetworkSecurityManagerEntity(
            network_security_manager::Entity::Scope,
        )),
        // Every `AWS::NetworkManager::*` type this catalogue provisions names which of the
        // eight it is, so one set of arms serves them all; the catalogue still lists every
        // provisioned type here.
        network_manager::NETWORKMANAGER_GLOBAL_NETWORK => Some(
            Provisioner::NetworkManagerResource(network_manager::Resource::GlobalNetwork),
        ),
        network_manager::NETWORKMANAGER_SITE => Some(Provisioner::NetworkManagerResource(
            network_manager::Resource::Site,
        )),
        network_manager::NETWORKMANAGER_DEVICE => Some(Provisioner::NetworkManagerResource(
            network_manager::Resource::Device,
        )),
        network_manager::NETWORKMANAGER_LINK => Some(Provisioner::NetworkManagerResource(
            network_manager::Resource::Link,
        )),
        network_manager::NETWORKMANAGER_CONNECTION => Some(Provisioner::NetworkManagerResource(
            network_manager::Resource::Connection,
        )),
        network_manager::NETWORKMANAGER_LINK_ASSOCIATION => Some(
            Provisioner::NetworkManagerResource(network_manager::Resource::LinkAssociation),
        ),
        network_manager::NETWORKMANAGER_TRANSIT_GATEWAY_REGISTRATION => {
            Some(Provisioner::NetworkManagerResource(
                network_manager::Resource::TransitGatewayRegistration,
            ))
        }
        network_manager::NETWORKMANAGER_CUSTOMER_GATEWAY_ASSOCIATION => {
            Some(Provisioner::NetworkManagerResource(
                network_manager::Resource::CustomerGatewayAssociation,
            ))
        }
        BACKUP_GATEWAY_HYPERVISOR => Some(Provisioner::BackupGatewayHypervisor),
        access_analyzer::ACCESSANALYZER_ANALYZER | access_analyzer::ACCESSANALYZER_ARCHIVE_RULE => {
            access_analyzer_provisioner_for(resource_type).map(Provisioner::AccessAnalyzerResource)
        }
        MEDIACONVERT_CERTIFICATE_ASSOCIATION => {
            Some(Provisioner::MediaConvertCertificateAssociation)
        }
        // Each Lake Formation grant names which of the two types it is, so the one set of
        // arms serves both; the catalogue still lists every provisioned type here.
        LAKEFORMATION_PERMISSIONS => Some(Provisioner::LakeFormationPermissions(
            lake_formation_permissions::Grant::Legacy,
        )),
        LAKEFORMATION_PRINCIPAL_PERMISSIONS => Some(Provisioner::LakeFormationPermissions(
            lake_formation_permissions::Grant::Principal,
        )),
        LAKEFORMATION_DATA_CELLS_FILTER => Some(Provisioner::LakeFormationDataCellsFilter),
        EC2_CLIENT_VPN_ENDPOINT => Some(Provisioner::Ec2ClientVpnEndpoint),
        EC2_CLIENT_VPN_AUTHORIZATION_RULE => Some(Provisioner::Ec2ClientVpnAuthorizationRule),
        EC2_ENCLAVE_CERTIFICATE_IAM_ROLE_ASSOCIATION => {
            Some(Provisioner::Ec2EnclaveCertificateIamRoleAssociation)
        }
        REKOGNITION_COLLECTION => Some(Provisioner::RekognitionCollection),
        REKOGNITION_PROJECT => Some(Provisioner::RekognitionProject),
        REKOGNITION_DATASET => Some(Provisioner::RekognitionDataset),
        VPCLATTICE_SERVICE_NETWORK => Some(Provisioner::VpcLatticeServiceNetwork),
        VPCLATTICE_ACCESS_LOG_SUBSCRIPTION => {
            Some(Provisioner::VpcLatticeAccessLogSubscription)
        }
        // The one Amazon Location type that declares no resource of its own: the association
        // between a tracker and a geofence collection, whose arms are the two calls that make
        // and remove it ([`location_resources`]).
        LOCATION_TRACKER_CONSUMER => Some(Provisioner::LocationTrackerConsumer),
        // The AWS Service Catalog family: the catalogue plane's three types, its five
        // constraint types (which share one set of arms and differ only in the
        // `ConstraintType` the variant carries) and the self-service action beside the binding
        // of one to a product version.
        service_catalog::SERVICECATALOG_PORTFOLIO => Some(Provisioner::ServiceCatalogPortfolio),
        service_catalog::SERVICECATALOG_CLOUDFORMATION_PRODUCT => {
            Some(Provisioner::ServiceCatalogProduct)
        }
        service_catalog::SERVICECATALOG_PORTFOLIO_PRODUCT_ASSOCIATION => {
            Some(Provisioner::ServiceCatalogPortfolioProductAssociation)
        }
        service_catalog_service_actions::SERVICECATALOG_SERVICE_ACTION => {
            Some(Provisioner::ServiceCatalogServiceAction)
        }
        service_catalog_service_actions::SERVICECATALOG_SERVICE_ACTION_ASSOCIATION => {
            Some(Provisioner::ServiceCatalogServiceActionAssociation)
        }
        // The Amazon Comprehend custom DOCUMENT CLASSIFIER, trained in that service itself
        // ([`comprehend_document_classifier`]).
        comprehend_document_classifier::COMPREHEND_DOCUMENT_CLASSIFIER => {
            Some(Provisioner::ComprehendDocumentClassifier)
        }
        // The Amazon Bedrock AgentCore family's entries are catalogued beside that family's
        // own type names and arms ([`type_registry`]), so adding one of its types is a change
        // to that file alone; the Amazon VPC Lattice family's are catalogued beside its own
        // arms the same way ([`vpc_lattice_resources`]); every other type answers `None` and
        // is left declared-only.
        _ => agentcore_provisioner_for(resource_type)
            .or_else(|| {
                personalize_provisioner_for(resource_type).map(Provisioner::PersonalizeResource)
            })
            .or_else(|| {
                sms_voice_provisioner_for(resource_type).map(Provisioner::SmsVoiceResource)
            })
            // The five AWS Resilience Hub V2 types are catalogued beside their own arms the
            // same way ([`resiliencehubv2`]).
            .or_else(|| {
                resiliencehubv2_provisioner_for(resource_type)
                    .map(Provisioner::ResilienceHubV2)
            })
            .or_else(|| {
                mail_manager_provisioner_for(resource_type)
                    .map(Provisioner::MailManagerResource)
            })
            // The seven Amazon SES API v2 types are catalogued beside their own arms the same
            // way ([`ses_v2_resources`]).
            .or_else(|| {
                ses_v2_provisioner_for(resource_type).map(Provisioner::SesV2Resource)
            })
            .or_else(|| {
                ivs_realtime_provisioner_for(resource_type)
                    .map(Provisioner::IvsRealTimeResource)
            })
            .or_else(|| ivs_provisioner_for(resource_type).map(Provisioner::IvsResource))
            .or_else(|| {
                ivschat_provisioner_for(resource_type).map(Provisioner::IvsChatResource)
            })
            .or_else(|| {
                mediapackagev2_provisioner_for(resource_type)
                    .map(Provisioner::MediaPackageV2Resource)
            })
            .or_else(|| {
                vpc_lattice_provisioner_for(resource_type)
                    .map(Provisioner::VpcLatticeResource)
                    .or_else(|| lex_bots::kind_of(resource_type).map(Provisioner::LexBot))
            })
            .or_else(|| {
                bedrock_data_automation_provisioner_for(resource_type)
                    .map(Provisioner::BedrockDataAutomation)
            })
            // The rest of Amazon Bedrock's OWN control-plane estate is catalogued beside its
            // own arms the same way ([`bedrock_control_plane`]).
            .or_else(|| {
                bedrock_control_plane::control_plane_resource_of(resource_type)
                    .map(Provisioner::BedrockControlPlaneResource)
            })
            // The six NAMED Amazon Location types are catalogued beside their own arms
            // ([`location_resources`]), so adding one of them is a change to that file alone.
            .or_else(|| {
                location_resources::resource_of(resource_type)
                    .map(Provisioner::LocationResource)
            })
            // The six Amazon GameLift Servers game-hosting ESTATE types are catalogued beside
            // their own arms the same way ([`gamelift_estate`]).
            .or_else(|| {
                gamelift_estate::resource_of(resource_type).map(Provisioner::GameLiftEstate)
            })
            // The four Amazon AppStream 2.0 types are catalogued beside their own arms the
            // same way ([`appstream_resources`]).
            .or_else(|| {
                appstream_resources::resource_of(resource_type)
                    .map(Provisioner::AppStreamResource)
            })
            // The seven further Amazon AppStream 2.0 types are catalogued beside their own
            // arms the same way ([`appstream_estate`]).
            .or_else(|| {
                appstream_estate::resource_of(resource_type).map(Provisioner::AppStreamEstate)
            })
            // The five EC2 Image Builder types are catalogued beside their own arms the same
            // way ([`imagebuilder_resources`]).
            .or_else(|| {
                imagebuilder_resources::resource_of(resource_type)
                    .map(Provisioner::ImageBuilderResource)
            })
            // The four Amazon Connect Cases types are catalogued beside their own arms the
            // same way ([`cases_resources`]).
            .or_else(|| {
                cases_resources::resource_of(resource_type).map(Provisioner::CasesResource)
            })
            // The four Amazon DataZone types are catalogued beside their own arms the same
            // way ([`datazone_resources`]).
            .or_else(|| {
                datazone_resources::resource_of(resource_type)
                    .map(Provisioner::DataZoneResource)
            })
            // The five AWS Service Catalog CONSTRAINT types are catalogued beside their own
            // arms the same way ([`service_catalog_constraints`]).
            .or_else(|| {
                service_catalog_constraints::Kind::of(resource_type)
                    .map(Provisioner::ServiceCatalogConstraint)
            })
            // The tag option, its association and a portfolio's principal grant are catalogued
            // beside their own arms the same way ([`service_catalog_tag_options`]).
            .or_else(|| {
                service_catalog_tag_options::resource_of(resource_type)
                    .map(Provisioner::ServiceCatalogTagOptionResource)
            })
            // The four Amazon Transcribe CUSTOM-INPUT types are catalogued beside their own
            // arms the same way ([`transcribe_resources`]).
            .or_else(|| {
                transcribe_resources::resource_of(resource_type)
                    .map(Provisioner::TranscribeResource)
            })
            // Amazon Translate's two types are catalogued beside their own arms the same way
            // ([`translate_resources`]).
            .or_else(|| {
                translate_resources::resource_of(resource_type)
                    .map(Provisioner::TranslateResource)
            })
            // The three `AWS::LicenseManager::*` types are catalogued beside their own arms the
            // same way ([`license_manager`]).
            .or_else(|| {
                license_manager::resource_of(resource_type)
                    .map(Provisioner::LicenseManagerResource)
            })
            // The three `AWS::ResourceExplorer2::*` types are catalogued beside their own arms
            // the same way ([`resource_explorer`]).
            .or_else(|| {
                resource_explorer::resource_of(resource_type).map(Provisioner::ResourceExplorer)
            })
            // The four `AWS::APIPortal::*` types are catalogued beside their own arms the same
            // way ([`apiportal_resources`]).
            .or_else(|| {
                apiportal_resources::resource_of(resource_type)
                    .map(Provisioner::ApiPortalResource)
            }),
    }
}
