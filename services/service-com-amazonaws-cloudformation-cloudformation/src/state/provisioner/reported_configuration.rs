// SPDX-License-Identifier: CC0-1.0

//! What the OWNING service reports a provisioned resource's configuration to be now: the
//! per-type read arm drift detection compares a stack's expected configuration against.
//!
//! One concern of [`super`], split out of that file so the dispatch enum and the create,
//! update and delete arms stay inside the line bound this project holds a file to.

use super::*;

impl Provisioner {
    /// What the service that OWNS a resource reports the resource's configuration to be
    /// NOW: the document its own read answers with. This is the ACTUAL configuration
    /// [`super::drift`] compares a resource's expected template configuration against, so
    /// drift is read off the owning service rather than off CloudFormation's own record of
    /// what it once applied.
    ///
    /// `Ok(None)` is that service answering that it no longer holds the resource — judged
    /// on its own not-found CODE, never on a message, exactly as [`Self::delete`] does —
    /// which is the `DELETED` drift status. `Err(refusal)` is any other refusal: the check
    /// did not run, and the detection reports that rather than a resource as checked.
    pub(crate) async fn actual_configuration(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        resource: &StoredResource,
    ) -> Result<Option<Value>, Refusal> {
        let physical_resource_id = &resource.physical_resource_id;
        match self {
            Self::FirehoseDeliveryStream => {
                describe_delivery_stream(ctx, region, physical_resource_id).await
            }
            Self::KinesisStream => {
                describe_kinesis_stream(ctx, region, physical_resource_id).await
            }
            // That service's own read of the application or the enhanced snapshot the stack
            // created, by the name it published. Boxed, as the arms that reach a service through
            // another of this emulator's own are.
            Self::KinesisAnalyticsV2Resource(kind) => {
                Box::pin(describe_kinesisanalyticsv2_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // That service's own reads of the other three resources a stack declares in it,
            // each by the ARN that is the resource's physical id: the channel, the registered
            // consumer, and the policy attached to the stream or consumer the id names.
            Self::KinesisChannel => {
                Box::pin(describe_kinesis_channel(ctx, region, physical_resource_id)).await
            }
            Self::KinesisStreamConsumer => {
                Box::pin(describe_kinesis_stream_consumer(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::KinesisResourcePolicy => {
                Box::pin(read_kinesis_resource_policy(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::CloudWatchMetricStream => {
                describe_metric_stream(ctx, region, physical_resource_id).await
            }
            Self::CloudWatchDashboard => {
                describe_dashboard(ctx, region, physical_resource_id).await
            }
            // CloudWatch's own read of the alarm the stack created, by the name it was
            // created under.
            Self::CloudWatchAlarm => {
                describe_metric_alarm(ctx, region, physical_resource_id).await
            }
            // CloudWatch's own read of the composite alarm the stack created, by the name it
            // was created under.
            Self::CloudWatchCompositeAlarm => {
                describe_composite_alarm(ctx, region, physical_resource_id).await
            }
            // Amazon ECS's own read of the service the stack created, by its name inside the
            // cluster it runs on.
            Self::EcsService => Box::pin(describe_ecs_service(ctx, region, resource)).await,
            Self::EcrPublicRepository => {
                describe_public_repository(ctx, region, physical_resource_id).await
            }
            Self::EcrRepository => describe_repository(ctx, region, physical_resource_id).await,
            // Amazon ECR publishes no read of ONE exclusion, so the record is read out of the
            // listing that registry answers its exclusion list in, by the principal ARN that
            // is this resource's physical id.
            Self::EcrPullTimeUpdateExclusion => {
                describe_pull_time_update_exclusion(ctx, region, physical_resource_id).await
            }
            // That registry's own read of its signing configuration, which carries no
            // identifier: a registry holds one, and it is the resource the stack declared.
            Self::EcrSigningConfiguration => describe_signing_configuration(ctx, region).await,
            // And that registry's own read of its scanning configuration, which carries no
            // identifier either: a registry holds one, and it is the resource the stack declared.
            Self::EcrRegistryScanningConfiguration => {
                describe_registry_scanning_configuration(ctx, region).await
            }
            // The template the stack registered, read out of the listing that registry answers
            // its templates in, narrowed to the prefix that is this resource's physical id.
            Self::EcrRepositoryCreationTemplate => {
                describe_repository_creation_template(ctx, region, physical_resource_id).await
            }
            // ...and that registry's own reads of its policy and of its replication
            // configuration, neither of which carries an identifier: a registry holds one of each.
            Self::EcrRegistryPolicy => describe_registry_policy(ctx, region).await,
            Self::EcrReplicationConfiguration => {
                describe_replication_configuration(ctx, region).await
            }

            Self::Ec2Vpc => describe_ec2_vpc(ctx, region, physical_resource_id).await,
            Self::Ec2Subnet => describe_ec2_subnet(ctx, region, physical_resource_id).await,
            Self::Ec2SecurityGroup => {
                describe_ec2_security_group(ctx, region, physical_resource_id).await
            }
            Self::Ec2Volume => describe_ec2_volume(ctx, region, physical_resource_id).await,
            Self::Ec2LaunchTemplate => {
                describe_ec2_launch_template(ctx, region, physical_resource_id).await
            }
            Self::AutoScalingGroup => {
                describe_auto_scaling_group(ctx, region, physical_resource_id).await
            }
            // Read back by the group and the name the policy was created under, which the
            // resource's own record carries.
            Self::AutoScalingScalingPolicy => {
                describe_scaling_policy(
                    ctx,
                    region,
                    &resource.properties,
                    &declared_name(resource),
                )
                .await
            }
            // The three children of a group are read back the same way: by the group the
            // resource's own record names and, for the two that carry a name, the name they
            // were created under.
            Self::AutoScalingLifecycleHook => {
                describe_lifecycle_hook(
                    ctx,
                    region,
                    &resource.properties,
                    &declared_name(resource),
                )
                .await
            }
            Self::AutoScalingScheduledAction => {
                describe_scheduled_action(
                    ctx,
                    region,
                    &resource.properties,
                    &declared_name(resource),
                )
                .await
            }
            Self::AutoScalingWarmPool => {
                describe_warm_pool(ctx, region, &resource.properties).await
            }
            Self::S3Bucket => describe_bucket(ctx, region, physical_resource_id).await,
            // A policy resource's configuration is the document the named bucket carries
            // now, read back from Amazon S3.
            Self::S3BucketPolicy => describe_bucket_policy(ctx, region, resource).await,
            Self::S3TablesTableBucket => {
                describe_table_bucket(ctx, region, physical_resource_id).await
            }
            // Read back by the same pair the delete addresses the namespace by.
            Self::S3TablesNamespace => describe_namespace(ctx, region, resource).await,
            // Read back by the ARN Amazon S3 Tables minted for the table, which is this
            // resource's physical id.
            Self::S3TablesTable => {
                describe_table(ctx, region, physical_resource_id).await
            }
            // A policy resource's configuration is the document the named bucket or table
            // carries now, read back from Amazon S3 Tables.
            Self::S3TablesTableBucketPolicy => {
                describe_table_bucket_policy(ctx, region, resource).await
            }
            Self::S3TablesTablePolicy => {
                Box::pin(describe_table_policy(ctx, region, resource)).await
            }
            Self::S3VectorsVectorBucket => {
                describe_vector_bucket(ctx, region, physical_resource_id).await
            }
            Self::S3VectorsIndex => describe_index(ctx, region, physical_resource_id).await,
            Self::EmrCluster => describe_job_flow(ctx, region, physical_resource_id).await,
            // Amazon EMR's own reads of the three resources a stack declares beside a
            // cluster: the configuration by the name it was stored under, the Studio by the
            // id that service minted, and the mapping by the triple it keys one by, which
            // only the resource's own declaration carries.
            Self::EmrSecurityConfiguration => {
                describe_emr_security_configuration(ctx, region, physical_resource_id).await
            }
            Self::EmrStudio => describe_emr_studio(ctx, region, physical_resource_id).await,
            Self::EmrStudioSessionMapping => {
                describe_emr_studio_session_mapping(ctx, region, resource).await
            }
            // Amazon EMR Serverless' own read of the application, by the id that service minted
            // for it.
            Self::EmrServerlessApplication => {
                describe_emr_serverless_application(ctx, region, physical_resource_id).await
            }
            // Amazon EMR on EKS' own read of the virtual cluster, by the id that service minted
            // for it.
            Self::EmrContainersVirtualCluster => {
                describe_emr_containers_virtual_cluster(ctx, region, physical_resource_id).await
            }
            // ...and its own reads of the job template and the security configuration, each by the
            // id inside the ARN the stack published for it.
            Self::EmrContainersJobTemplate => {
                describe_emr_containers_job_template(ctx, region, resource).await
            }
            Self::EmrContainersSecurityConfiguration => {
                describe_emr_containers_security_configuration(ctx, region, resource).await
            }
            Self::IamRole => describe_role(ctx, region, resource).await,
            Self::IamInstanceProfile => {
                describe_instance_profile(ctx, region, physical_resource_id).await
            }
            Self::IamUser => describe_iam_user(ctx, region, physical_resource_id).await,
            // Read back from the user's own list of keys, IAM publishing no read of ONE
            // access key.
            Self::IamAccessKey => describe_iam_access_key(ctx, region, resource).await,
            Self::IamManagedPolicy => {
                describe_managed_policy(ctx, region, physical_resource_id).await
            }
            Self::CodePipelinePipeline => {
                describe_pipeline(ctx, region, physical_resource_id).await
            }
            // Read back by the same triple the delete addresses the registration by.
            Self::CodePipelineCustomActionType => {
                describe_custom_action_type(ctx, region, resource).await
            }
            // Read back out of the account's own webhook listing, CodePipeline publishing no
            // read of ONE webhook.
            Self::CodePipelineWebhook => {
                describe_webhook(ctx, region, physical_resource_id).await
            }
            Self::EcsCluster => describe_cluster(ctx, region, physical_resource_id).await,
            // Amazon ECS's own read of the capacity provider the stack created, by the name
            // it was created under.
            Self::EcsCapacityProvider => {
                describe_ecs_capacity_provider(ctx, region, physical_resource_id).await
            }
            // The association is the capacity-provider configuration of ONE cluster, so what
            // is read back is that cluster — the resource's own physical id — as Amazon ECS
            // reports it.
            Self::EcsClusterCapacityProviderAssociations => {
                describe_cluster_capacity_providers(ctx, region, physical_resource_id).await
            }
            // Amazon ECS's own read of the task set the stack created, by the triple that
            // service addresses one by, and of the task set a service reports as its primary
            // one.
            Self::EcsTaskSet => Box::pin(describe_ecs_task_set(ctx, region, resource)).await,
            Self::EcsPrimaryTaskSet => {
                Box::pin(describe_service_primary_task_set(ctx, region, resource)).await
            }
            Self::SqsQueue => describe_queue(ctx, region, resource).await,
            // A policy resource's configuration is the `Policy` attribute of the queues it
            // names, which is read back from Amazon SQS as the document those queues carry
            // now.
            Self::SqsQueuePolicy => describe_queue_policy(ctx, region, resource).await,
            Self::OpenSearchServerlessCollection => {
                describe_collection(ctx, region, physical_resource_id).await
            }
            Self::OpenSearchServerlessSecurityPolicy => {
                describe_security_policy(ctx, region, resource).await
            }
            // The endpoint as that service reports it, read by the id it minted and
            // reported under the property names the type spells its members with.
            Self::OpenSearchServerlessVpcEndpoint => {
                describe_vpc_endpoint(ctx, region, physical_resource_id).await
            }
            Self::OpenSearchServiceDomain => {
                describe_opensearch_domain(ctx, region, physical_resource_id).await
            }
            Self::SageMakerModelPackageGroup => {
                describe_model_package_group(ctx, region, physical_resource_id).await
            }
            // SageMaker's own reads of the three resources, each by the name it was created
            // under, reported under the property names the type spells its members with.
            Self::SageMakerModel => {
                describe_sagemaker_model(ctx, region, physical_resource_id).await
            }
            Self::SageMakerEndpointConfig => {
                describe_sagemaker_endpoint_config(ctx, region, physical_resource_id).await
            }
            Self::SageMakerEndpoint => {
                describe_sagemaker_endpoint(ctx, region, physical_resource_id).await
            }
            Self::SageMakerNotebookInstance => {
                describe_sagemaker_notebook_instance(ctx, region, physical_resource_id).await
            }
            Self::SageMakerNotebookInstanceLifecycleConfig => {
                describe_sagemaker_notebook_instance_lifecycle_config(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            Self::SnsTopic => describe_topic(ctx, region, physical_resource_id).await,
            // A policy resource's configuration is the `Policy` attribute of the topics it
            // names, which is read back from Amazon SNS as the document those topics carry
            // now.
            Self::SnsTopicPolicy => describe_topic_policy(ctx, region, resource).await,
            Self::SnsSubscription => describe_subscription(ctx, region, resource).await,
            Self::FisExperimentTemplate => {
                describe_experiment_template(ctx, region, physical_resource_id).await
            }
            // Its own read of the target account configuration, by the pair that addresses one
            // — which is also what the delete addresses it by.
            Self::FisTargetAccountConfiguration => {
                describe_fis_target_account_configuration(ctx, region, resource).await
            }
            Self::WafRegionalIpSet => describe_ip_set(ctx, region, physical_resource_id).await,
            // Read back by the same triple the delete addresses the entity by.
            Self::Wafv2WebAcl => {
                describe_wafv2_entity(ctx, region, resource, WAFV2_WEB_ACL_CALLS).await
            }
            Self::Wafv2RuleGroup => {
                describe_wafv2_entity(ctx, region, resource, WAFV2_RULE_GROUP_CALLS).await
            }
            Self::Wafv2IpSet => {
                describe_wafv2_entity(ctx, region, resource, WAFV2_IP_SET_CALLS).await
            }
            Self::Wafv2RegexPatternSet => {
                describe_wafv2_entity(ctx, region, resource, WAFV2_REGEX_PATTERN_SET_CALLS).await
            }
            // Read back as the web ACL AWS WAF reports in front of the protected resource
            // now, which is what the declared pair is compared against.
            Self::Wafv2WebAclAssociation => {
                describe_web_acl_association(ctx, region, resource).await
            }
            // Read back by the same ARN the delete addresses the configuration by, and
            // reported as the type's own properties: the members of the stored
            // `LoggingConfiguration` are those properties.
            Self::Wafv2LoggingConfiguration => {
                wafv2_logging::describe_wafv2_logging_configuration(ctx, region, resource).await
            }
            Self::GlueJob => describe_glue_job(ctx, region, physical_resource_id).await,
            Self::GlueTrigger => {
                describe_glue_trigger(ctx, region, physical_resource_id).await
            }
            // Read back by the same handles the deletes address the two catalog entities by,
            // and reported as the type's own properties: a database's definition is the
            // `DatabaseInput` property, a table's the `TableInput` one.
            Self::GlueDatabase => describe_glue_database(ctx, region, resource).await,
            Self::GlueTable => describe_glue_table(ctx, region, resource).await,
            Self::GlueCrawler => describe_glue_crawler(ctx, region, physical_resource_id).await,
            Self::GlueTableOptimizer => {
                describe_glue_table_optimizer(ctx, region, resource).await
            }
            // Read back by the same handles the deletes address each AWS Glue resource by, and
            // reported as the type's own properties.
            Self::GlueClassifier => {
                describe_glue_classifier(ctx, region, physical_resource_id).await
            }
            Self::GlueConnection => describe_glue_connection(ctx, region, resource).await,
            Self::GlueConnectionType => {
                describe_glue_connection_type(ctx, region, resource).await
            }
            Self::GluePartition => describe_glue_partition(ctx, region, resource).await,
            Self::GlueRegistry => {
                describe_glue_registry(ctx, region, physical_resource_id).await
            }
            Self::GlueSchema => describe_glue_schema(ctx, region, physical_resource_id).await,
            Self::GlueSchemaVersion => {
                describe_glue_schema_version(ctx, region, physical_resource_id).await
            }
            Self::GlueSchemaVersionMetadata => {
                describe_glue_schema_version_metadata(ctx, region, resource).await
            }
            Self::GlueDataCatalogEncryptionSettings => {
                describe_glue_data_catalog_encryption_settings(ctx, region, resource).await
            }
            Self::GlueUserDefinedFunction => {
                describe_glue_user_defined_function(ctx, region, resource).await
            }
            Self::GlueDataQualityRuleset => {
                describe_glue_data_quality_ruleset(ctx, region, physical_resource_id).await
            }
            Self::GlueCustomEntityType => {
                describe_glue_custom_entity_type(ctx, region, physical_resource_id).await
            }
            Self::GlueIntegrationResourceProperty => {
                describe_glue_integration_resource_property(ctx, region, physical_resource_id)
                    .await
            }
            Self::GlueWorkflow => {
                describe_glue_workflow(ctx, region, physical_resource_id).await
            }
            Self::GlueSecurityConfiguration => {
                describe_glue_security_configuration(ctx, region, physical_resource_id).await
            }
            Self::GrafanaWorkspace => {
                describe_workspace(ctx, region, physical_resource_id).await
            }
            Self::GuardDutyDetector => describe_detector(ctx, region, physical_resource_id).await,
            // Read back by the same pair the delete addresses the list by.
            Self::GuardDutyIpSet => describe_guardduty_ip_set(ctx, region, resource).await,
            Self::KmsKey => describe_kms_key(ctx, region, physical_resource_id).await,
            Self::KmsAlias => describe_kms_alias(ctx, region, physical_resource_id).await,
            // One `DescribeClusterV2` reads a cluster of either kind back.
            Self::MskCluster | Self::MskServerlessCluster => {
                describe_msk_cluster(ctx, region, physical_resource_id).await
            }
            // And `DescribeConfiguration` reads a configuration back, by the ARN that
            // service minted for it.
            Self::MskConfiguration => {
                describe_msk_configuration(ctx, region, physical_resource_id).await
            }
            // And `GetClusterPolicy` reads the attached policy back, by the ARN of the cluster
            // it is on — which is this resource's physical id.
            Self::MskClusterPolicy => {
                Box::pin(describe_msk_cluster_policy(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::MqBroker => describe_mq_broker(ctx, region, physical_resource_id).await,
            // And `DescribeConfiguration` reads a configuration back, by the id that service
            // minted for it.
            Self::MqConfiguration => {
                describe_mq_configuration(ctx, region, physical_resource_id).await
            }
            Self::RdsDbInstance => {
                describe_db_instance(ctx, region, physical_resource_id).await
            }
            // The cluster is read back by the identifier it was created under, which is this
            // resource's physical id.
            Self::RdsDbCluster => {
                Box::pin(read_db_cluster(ctx, region, physical_resource_id)).await
            }
            Self::RdsDbSubnetGroup => {
                describe_db_subnet_group(ctx, region, physical_resource_id, RDS_SDK_SERVICE).await
            }
            // Amazon RDS's own read of the event subscription, by the name it was created
            // under.
            Self::RdsEventSubscription => {
                Box::pin(rds_event_subscriptions::read_subscription(
                    ctx,
                    region,
                    physical_resource_id,
                    RDS_SDK_SERVICE,
                ))
                .await
            }
            // Amazon RDS's own read of the option group, by the name it was created under.
            Self::RdsOptionGroup => {
                Box::pin(rds_option_groups::read_option_group(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::RdsDbParameterGroup => {
                describe_parameter_group(
                    ctx,
                    region,
                    physical_resource_id,
                    DB_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            Self::RdsDbClusterParameterGroup => {
                describe_parameter_group(
                    ctx,
                    region,
                    physical_resource_id,
                    DB_CLUSTER_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            // Amazon RDS's own read of either snapshot, by the identifier it was taken under.
            Self::RdsDbSnapshot => {
                Box::pin(rds_snapshots::read_snapshot(
                    ctx,
                    region,
                    physical_resource_id,
                    rds_snapshots::DB_SNAPSHOT_CALLS,
                ))
                .await
            }
            Self::RdsClusterSnapshot => {
                Box::pin(rds_snapshots::read_snapshot(
                    ctx,
                    region,
                    physical_resource_id,
                    rds_snapshots::DB_CLUSTER_SNAPSHOT_CALLS,
                ))
                .await
            }
            // Amazon RDS's own read of the custom endpoint, by the identifier it was created
            // under.
            Self::RdsDbClusterEndpoint => {
                Box::pin(rds_cluster_endpoints::read_cluster_endpoint(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // Amazon RDS's own read of the global database, by the identifier it was created
            // under.
            Self::RdsGlobalCluster => {
                Box::pin(rds_global_clusters::read_global_cluster(
                    ctx,
                    region,
                    physical_resource_id,
                    RDS_SDK_SERVICE,
                ))
                .await
            }
            // The same front door's own reads of the Amazon Neptune relational resources, each
            // by the name or identifier it was created under.
            Self::NeptuneDbCluster => {
                Box::pin(read_db_cluster(ctx, region, physical_resource_id)).await
            }
            Self::NeptuneDbInstance => {
                describe_db_instance(ctx, region, physical_resource_id).await
            }
            Self::NeptuneDbParameterGroup => {
                describe_parameter_group(
                    ctx,
                    region,
                    physical_resource_id,
                    neptune_relational::NEPTUNE_DB_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            Self::NeptuneDbClusterParameterGroup => {
                describe_parameter_group(
                    ctx,
                    region,
                    physical_resource_id,
                    neptune_relational::NEPTUNE_DB_CLUSTER_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            Self::NeptuneDbSubnetGroup => {
                describe_db_subnet_group(
                    ctx,
                    region,
                    physical_resource_id,
                    neptune_relational::NEPTUNE_SDK_SERVICE,
                )
                .await
            }
            // ...and of the Amazon DocumentDB ones, each by the identifier or name it was
            // created under ([`super::docdb_resources`]): the cluster and the instance are
            // read back by the same calls their Amazon RDS siblings are, since one front door
            // serves both control planes.
            Self::DocdbDbCluster => {
                Box::pin(read_db_cluster(ctx, region, physical_resource_id)).await
            }
            Self::DocdbDbInstance => {
                describe_db_instance(ctx, region, physical_resource_id).await
            }
            Self::DocdbDbSubnetGroup => {
                describe_db_subnet_group(
                    ctx,
                    region,
                    physical_resource_id,
                    docdb_resources::DOCDB_SDK_SERVICE,
                )
                .await
            }
            Self::DocdbDbClusterParameterGroup => {
                describe_parameter_group(
                    ctx,
                    region,
                    physical_resource_id,
                    docdb_resources::DOCDB_DB_CLUSTER_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            // ...and the subscription and the global cluster are read back by the calls their
            // siblings of the same documents are read back by
            // ([`rds_event_subscriptions`], [`rds_global_clusters`]), each by the name or
            // identifier it was created under.
            Self::DocdbEventSubscription => {
                Box::pin(rds_event_subscriptions::read_subscription(
                    ctx,
                    region,
                    physical_resource_id,
                    docdb_resources::DOCDB_SDK_SERVICE,
                ))
                .await
            }
            Self::DocdbGlobalCluster => {
                Box::pin(rds_global_clusters::read_global_cluster(
                    ctx,
                    region,
                    physical_resource_id,
                    docdb_resources::DOCDB_SDK_SERVICE,
                ))
                .await
            }
            Self::NeptuneGlobalCluster => {
                Box::pin(rds_global_clusters::read_global_cluster(
                    ctx,
                    region,
                    physical_resource_id,
                    neptune_relational::NEPTUNE_SDK_SERVICE,
                ))
                .await
            }
            // The Amazon Neptune subscription is read back by the call its sibling of the same
            // document is ([`rds_event_subscriptions`]), by the name it was created under.
            Self::NeptuneEventSubscription => {
                Box::pin(rds_event_subscriptions::read_subscription(
                    ctx,
                    region,
                    physical_resource_id,
                    neptune_relational::NEPTUNE_SDK_SERVICE,
                ))
                .await
            }
            // Amazon RDS's own read of the proxy, by the name it was created under.
            Self::RdsDbProxy => read_db_proxy(ctx, region, physical_resource_id).await,
            // Read back by the same proxy-and-group pair the delete addresses the
            // registrations by, which only the resource's own declaration carries.
            Self::RdsDbProxyTargetGroup => {
                describe_db_proxy_target_group(ctx, region, resource).await
            }
            // The read is addressed by the rule's name AND the bus it is bound to, which
            // only the resource's own record carries.
            Self::EventsRule => describe_rule(ctx, region, resource).await,
            // EventBridge's own read of the bus the stack created, by the name it was created
            // under.
            Self::EventsEventBus => {
                event_buses::describe_event_bus(ctx, region, physical_resource_id).await
            }
            // A grant is read out of the POLICY the bus it was installed on carries now, by
            // the statement id that identifies it.
            Self::EventsEventBusPolicy => {
                event_buses::describe_event_bus_policy(ctx, region, resource).await
            }
            // EventBridge's own read of the archive, the connection, the api destination and
            // the global endpoint the stack created, each by the name it was created under.
            Self::EventsArchive => {
                event_buses::describe_archive(ctx, region, physical_resource_id).await
            }
            Self::EventsConnection => {
                event_connections::describe_connection(ctx, region, physical_resource_id).await
            }
            Self::EventsApiDestination => {
                event_connections::describe_api_destination(ctx, region, physical_resource_id)
                    .await
            }
            Self::EventsEndpoint => {
                event_endpoints::describe_endpoint(ctx, region, physical_resource_id).await
            }
            Self::SsmParameter => describe_parameter(ctx, region, physical_resource_id).await,
            // Systems Manager's own read of the association the stack created, by the id it
            // minted for it.
            Self::SsmAssociation => {
                describe_ssm_association(ctx, region, physical_resource_id).await
            }
            // Systems Manager's own read of the window the stack created, by the id it minted
            // for it — and of the target, out of that window's own listing, which is the one
            // read that service publishes for a target.
            Self::SsmMaintenanceWindow => {
                describe_ssm_maintenance_window(ctx, region, physical_resource_id).await
            }
            Self::SsmMaintenanceWindowTarget => {
                describe_ssm_maintenance_window_target(ctx, region, resource).await
            }
            // ...and of the TASK, which that service does publish a read of, addressed by the
            // window and the task id the record carries.
            Self::SsmMaintenanceWindowTask => {
                describe_ssm_maintenance_window_task(ctx, region, resource).await
            }
            // Systems Manager's own read of the OpsItem the stack created, by the id it minted
            // for it.
            Self::SsmOpsItem => {
                ssm_ops_items::describe_ssm_ops_item(ctx, region, physical_resource_id).await
            }
            // The policy is read out of the listing of the resource it is on, which only the
            // record carries, by the id the put minted for it.
            Self::SsmResourcePolicy => {
                ssm_resource_policies::describe_ssm_resource_policy(ctx, region, resource).await
            }
            // Systems Manager's own read of the setting, by the setting id — this resource's
            // physical id.
            Self::SsmServiceSetting => {
                ssm_service_settings::describe_ssm_service_setting(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            // ARC's own read of the managed resource the configuration is for, by the
            // identifier the declaration named — which only the record carries — and of the
            // account's own setting, which no identifier addresses.
            Self::ArcZonalShiftZonalAutoshiftConfiguration => {
                arc_zonal_shift::describe_zonal_autoshift_configuration(ctx, region, resource)
                    .await
            }
            Self::ArcZonalShiftAutoshiftObserverNotificationStatus => {
                arc_zonal_shift::describe_autoshift_observer_notification_status(ctx, region).await
            }
            // That service's own read of the Region switch plan the stack created, by the ARN
            // it minted for it — which is the resource's physical id.
            Self::ArcRegionSwitchPlan => {
                arc_region_switch_plans::describe_arc_region_switch_plan(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            // That service's own read of the connection and of the host the stack created, each
            // by the ARN it minted for it — which is the resource's physical id.
            Self::CodeConnectionsConnection => {
                codeconnections_resources::describe_codeconnections_connection(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            Self::CodeConnectionsHost => {
                codeconnections_resources::describe_codeconnections_host(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            // ...and the EARLIER endpoint's own read of the connection the stack created there.
            Self::CodeStarConnectionsConnection => {
                codestarconnections_resources::describe_codestarconnections_connection(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            // That service's own read of the scaling plan the stack created, by the name the
            // resource's identity carries.
            Self::AutoScalingPlansScalingPlan => {
                autoscaling_plans::describe_autoscaling_plans_scaling_plan(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            // Systems Manager's own read of the document the stack created, by the name it was
            // created under.
            Self::SsmDocument => {
                describe_ssm_document(ctx, region, physical_resource_id).await
            }
            Self::StepFunctionsActivity => {
                describe_activity(ctx, region, physical_resource_id).await
            }
            Self::SchedulerScheduleGroup => {
                describe_schedule_group(ctx, region, physical_resource_id).await
            }
            // Resource Groups' own read of the group, by the name it was created under.
            Self::ResourceGroupsGroup => {
                describe_resource_group(ctx, region, physical_resource_id).await
            }
            // Application Insights' own read of the application, by the resource group it
            // monitors, which is how that service keys one.
            Self::ApplicationInsightsApplication => {
                describe_application(ctx, region, resource).await
            }
            // The read is addressed by the schedule's name AND its group, which only the
            // resource's own record carries.
            Self::SchedulerSchedule => describe_schedule(ctx, region, resource).await,
            Self::PipesPipe => {
                event_pipes::describe_pipe(ctx, region, physical_resource_id).await
            }
            // The read is addressed by the group's name AND the pool that holds it, which
            // only the resource's own record carries.
            Self::CognitoUserPoolGroup => describe_group(ctx, region, resource).await,
            // Each of the six types a template declares ON a pool is read back through the one
            // call of Amazon Cognito's that reports it, addressed by the values the resource's
            // own record carries ([`cognito_user_pool_bindings`]).
            Self::CognitoLogDeliveryConfiguration => {
                cognito_user_pool_bindings::describe_log_delivery_configuration(
                    ctx, region, resource,
                )
                .await
            }
            Self::CognitoUserPoolRiskConfigurationAttachment => {
                cognito_user_pool_bindings::describe_risk_configuration_attachment(
                    ctx, region, resource,
                )
                .await
            }
            Self::CognitoUserPoolUICustomizationAttachment => {
                cognito_user_pool_bindings::describe_ui_customization_attachment(
                    ctx, region, resource,
                )
                .await
            }
            Self::CognitoUserPoolUserToGroupAttachment => {
                cognito_user_pool_bindings::describe_user_to_group_attachment(
                    ctx, region, resource,
                )
                .await
            }
            Self::CognitoManagedLoginBranding => {
                cognito_user_pool_bindings::describe_managed_login_branding(ctx, region, resource)
                    .await
            }
            Self::CognitoTerms => {
                cognito_user_pool_bindings::describe_terms(ctx, region, resource).await
            }
            Self::AcmAcmeEndpoint => {
                describe_acme_endpoint(ctx, region, physical_resource_id).await
            }
            Self::AcmAcmeExternalAccountBinding => {
                describe_acme_external_account_binding(ctx, region, physical_resource_id).await
            }
            Self::AcmAcmeDomainValidation => {
                describe_acme_domain_validation(ctx, region, physical_resource_id).await
            }
            Self::AcmCertificate => describe_certificate(ctx, region, physical_resource_id).await,
            Self::AcmPcaCertificateAuthority => {
                describe_certificate_authority(ctx, region, physical_resource_id).await
            }
            // None of the properties an `AWS::ACMPCA::Certificate` declares — the
            // certification request it had signed, the template, the validity — is reported
            // by any read Amazon Web Services Private CA publishes for an issued
            // certificate, so what the check can establish about one is whether that
            // service still holds it.
            Self::AcmPcaCertificate => {
                issued_certificate_configuration(ctx, region, physical_resource_id).await
            }
            // An activation's one declared property that is also READ back is the status it
            // left the CA in, which `DescribeCertificateAuthority` reports.
            Self::AcmPcaCertificateAuthorityActivation => {
                activation_configuration(ctx, region, physical_resource_id).await
            }
            // A grant is read out of the CA's own listing of its permissions, by the
            // principal this record granted to.
            Self::AcmPcaPermission => describe_ca_permission(ctx, region, resource).await,
            Self::Route53ResolverEndpoint => {
                describe_resolver_endpoint(ctx, region, physical_resource_id).await
            }
            Self::Route53ResolverRule => {
                describe_resolver_rule(ctx, region, physical_resource_id).await
            }
            Self::Route53ResolverRuleAssociation => {
                describe_resolver_rule_association(ctx, region, physical_resource_id).await
            }
            Self::Route53ResolverFirewallDomainList => {
                describe_firewall_domain_list(ctx, region, physical_resource_id).await
            }
            Self::Route53ResolverFirewallRuleGroup => {
                describe_firewall_rule_group(ctx, region, physical_resource_id).await
            }
            Self::Route53ResolverFirewallRuleGroupAssociation => {
                describe_firewall_rule_group_association(ctx, region, physical_resource_id).await
            }
            Self::Route53ResolverQueryLoggingConfig => {
                describe_resolver_query_logging_config(ctx, region, physical_resource_id).await
            }
            Self::Route53ResolverQueryLoggingConfigAssociation => {
                describe_resolver_query_logging_config_association(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            // The read is addressed by the VPC the declaration names rather than by the
            // configuration's own id, which is what that service's read takes.
            Self::Route53ResolverConfig => describe_resolver_config(ctx, region, resource).await,
            Self::Route53ResolverDnssecConfig => {
                describe_resolver_dnssec_config(ctx, region, resource).await
            }
            Self::Route53ResolverOutpostResolver => {
                describe_outpost_resolver(ctx, region, physical_resource_id).await
            }
            Self::Route53HostedZone => {
                describe_hosted_zone(ctx, region, physical_resource_id).await
            }
            // The read is addressed by the record's own name, type and set identifier in the
            // zone its declaration names, which only the resource's own record carries.
            Self::Route53RecordSet => describe_record_set(ctx, region, resource).await,
            // Each record set the group declares, read back by its own name and type in the
            // zone the group names.
            Self::Route53RecordSetGroup => {
                describe_record_set_group(ctx, region, resource).await
            }
            // Read back by the id Route 53 minted, which is this resource's physical id.
            Self::Route53HealthCheck => describe_health_check(ctx, region, resource).await,
            // Read back by the identifier Route 53 minted for each, which is that
            // resource's physical id.
            Self::Route53CidrCollection => {
                describe_cidr_collection(ctx, region, physical_resource_id).await
            }
            Self::Route53DelegationSet => {
                describe_delegation_set(ctx, region, physical_resource_id).await
            }
            Self::Route53TrafficPolicy => {
                describe_traffic_policy(ctx, region, physical_resource_id).await
            }
            Self::ElasticBeanstalkApplication => {
                describe_eb_application(ctx, region, physical_resource_id).await
            }
            // The read is addressed by the version's label AND the application that
            // holds it, which only the resource's own record carries.
            Self::ElasticBeanstalkApplicationVersion => {
                describe_eb_application_version(ctx, region, resource).await
            }
            // And the saved configuration's settings by the template name AND the
            // application that holds it, which only the resource's own record carries.
            Self::ElasticBeanstalkConfigurationTemplate => {
                describe_eb_configuration_template(ctx, region, resource).await
            }
            Self::ElasticBeanstalkEnvironment => {
                describe_eb_environment(ctx, region, physical_resource_id).await
            }
            // Read back by the assigned `ServerId`, like the delete.
            Self::TransferServer => describe_transfer_server(ctx, region, resource).await,
            // And each of the four beside it by the identifier Transfer Family assigned,
            // which is this resource's physical id.
            Self::TransferResource(resource_kind) => {
                transfer_resources::describe(ctx, region, resource_kind, physical_resource_id).await
            }
            Self::CodeDeployApplication => {
                describe_codedeploy_application(ctx, region, physical_resource_id).await
            }
            // The read is addressed by the group's name AND the application that holds it,
            // which only the resource's own record carries.
            Self::CodeDeployDeploymentGroup => {
                describe_codedeploy_deployment_group(ctx, region, resource).await
            }
            Self::CodeDeployDeploymentConfig => {
                describe_codedeploy_deployment_config(ctx, region, physical_resource_id).await
            }
            // Batch's readers take a LIST and answer the records they found, so "no longer
            // held" is an empty list rather than a modelled not-found code
            // ([`batch_described`]).
            Self::BatchComputeEnvironment => {
                batch_described(
                    ctx,
                    region,
                    BATCH_DESCRIBE_COMPUTE_ENVIRONMENTS_URI,
                    "computeEnvironments",
                    physical_resource_id,
                )
                .await
            }
            Self::BatchJobQueue => {
                batch_described(
                    ctx,
                    region,
                    BATCH_DESCRIBE_JOB_QUEUES_URI,
                    "jobQueues",
                    physical_resource_id,
                )
                .await
            }
            Self::BatchJobDefinition => {
                describe_batch_job_definition(ctx, region, physical_resource_id).await
            }
            Self::BatchServiceEnvironment => {
                batch_described(
                    ctx,
                    region,
                    BATCH_DESCRIBE_SERVICE_ENVIRONMENTS_URI,
                    "serviceEnvironments",
                    physical_resource_id,
                )
                .await
            }
            // The two SHARING-plane types read back the same way: by the ARN that is the
            // resource's physical id, through a reader whose answer is a LIST.
            Self::BatchSchedulingPolicy => {
                describe_batch_scheduling_policy(ctx, region, physical_resource_id).await
            }
            Self::BatchQuotaShare => {
                describe_batch_quota_share(ctx, region, physical_resource_id).await
            }
            // A consumable resource reads back the same way, by the ARN that is the
            // resource's physical id, through the listing that answers a LIST.
            Self::BatchConsumableResource => {
                describe_batch_consumable_resource(ctx, region, physical_resource_id).await
            }
            // Read back by the same cluster-and-principal pair the delete uses.
            Self::EksAccessEntry => describe_access_entry(ctx, region, resource).await,
            Self::EksCluster => describe_eks_cluster(ctx, region, physical_resource_id).await,
            // Read back by the same cluster-and-name pair the delete uses.
            Self::EksAddon => describe_eks_addon(ctx, region, resource).await,
            Self::EksNodegroup => describe_eks_nodegroup(ctx, region, resource).await,
            Self::EksPodIdentityAssociation => {
                describe_pod_identity_association(ctx, region, resource).await
            }
            // Read back by the same cluster and `{type, name}` pair the disassociation uses.
            Self::EksIdentityProviderConfig => {
                describe_eks_identity_provider_config(ctx, region, resource).await
            }
            // Read back by the same cluster-and-identity pair each delete uses.
            Self::EksCapability => describe_eks_capability(ctx, region, resource).await,
            Self::EksCertificateAuthority => {
                describe_eks_certificate_authority(ctx, region, resource).await
            }
            Self::ApiGatewayDomainName => {
                describe_apigateway_domain_name(ctx, region, physical_resource_id).await
            }
            // Read back by the same domain-and-base-path pair the delete uses.
            Self::ApiGatewayBasePathMapping => {
                describe_apigateway_base_path_mapping(ctx, region, resource).await
            }
            Self::ApiGatewayV2Api => {
                describe_apigatewayv2_api(ctx, region, physical_resource_id).await
            }
            Self::ApiGatewayV2DomainName => {
                describe_apigatewayv2_domain_name(ctx, region, physical_resource_id).await
            }
            // Read back by the same domain-and-id pair the delete uses.
            Self::ApiGatewayV2ApiMapping => {
                describe_apigatewayv2_api_mapping(ctx, region, resource).await
            }
            // Read back by the same api-and-identifier pair each delete uses.
            Self::ApiGatewayV2Integration => {
                describe_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_INTEGRATION_CHILD)
                    .await
            }
            Self::ApiGatewayV2Route => {
                describe_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_ROUTE_CHILD).await
            }
            Self::ApiGatewayV2Stage => {
                describe_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_STAGE_CHILD).await
            }
            Self::ApiGatewayV2Deployment => {
                describe_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_DEPLOYMENT_CHILD)
                    .await
            }
            Self::ApiGatewayV2Authorizer => {
                describe_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_AUTHORIZER_CHILD)
                    .await
            }
            // Read back by the api, the parent and the identifier that address each one's
            // own delete.
            Self::ApiGatewayV2IntegrationResponse => {
                describe_apigatewayv2_child(
                    ctx,
                    region,
                    resource,
                    &APIGATEWAYV2_INTEGRATION_RESPONSE_CHILD,
                )
                .await
            }
            Self::ApiGatewayV2RouteResponse => {
                describe_apigatewayv2_child(
                    ctx,
                    region,
                    resource,
                    &APIGATEWAYV2_ROUTE_RESPONSE_CHILD,
                )
                .await
            }
            Self::ApiGatewayV2Model => {
                describe_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_MODEL_CHILD).await
            }
            // Read back by the same ARN the delete addresses the routing rule by.
            Self::ApiGatewayV2RoutingRule => {
                describe_apigatewayv2_routing_rule(ctx, region, resource).await
            }
            // Read back by the same id the delete addresses the VPC link by.
            Self::ApiGatewayV2VpcLink => {
                describe_apigatewayv2_vpc_link(ctx, region, physical_resource_id).await
            }
            // Read back by the same id the delete addresses the portal product by.
            Self::ApiGatewayV2PortalProduct => {
                describe_apigatewayv2_portal_product(ctx, region, resource).await
            }
            // The overrides are no resource of that service, so what is read back is the api
            // whose managed resources carry them.
            Self::ApiGatewayV2ManagedOverrides => {
                describe_apigatewayv2_managed_overrides(ctx, region, resource).await
            }
            Self::CodeCommitRepository => {
                describe_codecommit_repository(ctx, region, physical_resource_id).await
            }
            Self::CodeArtifactDomain => describe_codeartifact_domain(ctx, region, resource).await,
            Self::CodeArtifactRepository => {
                describe_codeartifact_repository(ctx, region, resource).await
            }
            // Read back by the same domain and pattern the delete addresses the group by.
            Self::CodeArtifactPackageGroup => {
                describe_codeartifact_package_group(ctx, region, resource).await
            }
            // Read back by the same ARN the delete addresses the group by.
            Self::CodeBuildReportGroup => {
                describe_codebuild_report_group(ctx, region, resource).await
            }
            // Read back out of the batch read of projects, by the name the project was
            // created under.
            Self::CodeBuildProject => {
                describe_codebuild_project(ctx, region, physical_resource_id).await
            }
            // Read back out of the batch read of fleets, by the same handle the delete
            // addresses the fleet by.
            Self::CodeBuildFleet => describe_codebuild_fleet(ctx, region, resource).await,
            // Read back by the same text the delete addresses the identity by.
            Self::SesEmailIdentity => {
                describe_ses_email_identity(ctx, region, physical_resource_id).await
            }
            Self::SesReceiptRuleSet => {
                describe_ses_receipt_rule_set(ctx, region, physical_resource_id).await
            }
            // Read back by the same set-and-rule pair the delete addresses the rule by.
            Self::SesReceiptRule => describe_ses_receipt_rule(ctx, region, resource).await,
            Self::BackupVault => {
                describe_backup_vault(ctx, region, physical_resource_id).await
            }
            Self::BackupPlan => describe_backup_plan(ctx, region, physical_resource_id).await,
            // Read back by the same plan-and-selection pair the delete uses.
            Self::BackupSelection => describe_backup_selection(ctx, region, resource).await,
            // AWS Backup's own read of each of the other five resources, by the handle the
            // stack published for it ([`backup_resources::describe_backup_resource`]). BOXED
            // like the arms below, so the future of one arm stays off the stack frame this one
            // `match` shares with every other.
            Self::BackupResource(resource_kind) => {
                Box::pin(describe_backup_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                ))
                .await
            }
            // AWS Backup's own read of the legal hold the stack placed, by the identity it minted
            // for it ([`backup_legal_holds::describe_backup_legal_hold`]).
            Self::BackupLegalHold => {
                Box::pin(describe_backup_legal_hold(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // Amazon Redshift's own read of the cluster the stack created, by the
            // identifier it was created under.
            Self::RedshiftCluster => {
                describe_redshift_cluster(ctx, region, physical_resource_id).await
            }
            // Amazon Bedrock's own read of the guardrail the stack created, by the
            // identifier it was created under.
            Self::BedrockGuardrail => {
                describe_bedrock_guardrail(ctx, region, physical_resource_id).await
            }
            // Amazon Bedrock Agent's own read of the knowledge base the stack created, by
            // the id it minted for it.
            Self::BedrockKnowledgeBase => {
                describe_bedrock_knowledge_base(ctx, region, physical_resource_id).await
            }
            // Amazon Bedrock Agent's own read of the data source the stack created, by the
            // knowledge base and the id it minted for it.
            Self::BedrockDataSource => {
                describe_bedrock_data_source(ctx, region, resource).await
            }
            // Amazon Bedrock Agent's own read of the flow the stack created, by the ARN it
            // minted for it.
            Self::BedrockFlow => describe_bedrock_flow(ctx, region, physical_resource_id).await,
            // Amazon Bedrock Agent's own reads of the prompt and the cut version the stack
            // created, by the ARN it minted for each, and of the flow version the stack cut, by
            // the flow and the number its identity joins, and of the alias, by the ARN it minted
            // for it. All four are BOXED like the arms above, so the future of one arm stays off
            // the stack frame this one `match` shares with every other.
            Self::BedrockPrompt => {
                Box::pin(describe_bedrock_prompt(ctx, region, physical_resource_id)).await
            }
            Self::BedrockPromptVersion => {
                Box::pin(describe_bedrock_prompt_version(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::BedrockFlowVersion => {
                Box::pin(describe_bedrock_flow_version(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::BedrockFlowAlias => {
                Box::pin(describe_bedrock_flow_alias(ctx, region, physical_resource_id)).await
            }
            // Amazon Bedrock Agent's own read of the retrieval instruction the stack created,
            // by the id it minted for it. Boxed for the reason the arms above are.
            Self::BedrockRetrievalInstruction => {
                Box::pin(describe_bedrock_retrieval_instruction(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // The Bedrock Agent runtime's own read of the session the stack created, by the
            // ARN it minted for it.
            Self::BedrockSession => {
                describe_bedrock_session(ctx, region, physical_resource_id).await
            }
            // Amazon Bedrock's own read of the application inference profile the stack
            // created, by the ARN it minted for it.
            Self::BedrockApplicationInferenceProfile => {
                describe_bedrock_inference_profile(ctx, region, physical_resource_id).await
            }
            // Amazon Bedrock's own read of each of the rest of its control-plane estate, by
            // the identity the resource was created under. Boxed like the arms above, so the
            // future of one arm stays off the stack frame this one `match` shares with every
            // other.
            Self::BedrockControlPlaneResource(resource_kind) => {
                Box::pin(describe_bedrock_control_plane_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Amazon Bedrock Data Automation's own read of the blueprint, the project or the
            // library the stack created, by the ARN it minted for it.
            Self::BedrockDataAutomation(kind) => {
                describe_bedrock_data_automation(ctx, region, kind, physical_resource_id).await
            }
            // Amazon Redshift's own read of the parameter group the stack created, by the
            // name it was created under.
            Self::RedshiftClusterParameterGroup => {
                describe_cluster_parameter_group(ctx, region, physical_resource_id).await
            }
            // Amazon Redshift's own read of the subnet group the stack created, by the name
            // it was created under.
            Self::RedshiftClusterSubnetGroup => {
                describe_cluster_subnet_group(ctx, region, physical_resource_id).await
            }
            // Amazon Redshift's own read of the snapshot copy grant the stack created, by the
            // name it was created under.
            Self::RedshiftSnapshotCopyGrant => {
                describe_snapshot_copy_grant(ctx, region, physical_resource_id).await
            }
            // Amazon Redshift's own read of the event subscription the stack created, by the
            // name it was created under.
            Self::RedshiftEventSubscription => {
                describe_event_subscription(ctx, region, physical_resource_id).await
            }
            // The same service's own reads of the snapshot schedule, the usage limit, the
            // scheduled action and the manual snapshot the stack created, each by the
            // identifier it is held under.
            Self::RedshiftSnapshotSchedule => {
                describe_snapshot_schedule(ctx, region, physical_resource_id).await
            }
            Self::RedshiftUsageLimit => {
                describe_usage_limit(ctx, region, physical_resource_id).await
            }
            Self::RedshiftScheduledAction => {
                describe_redshift_scheduled_action(ctx, region, physical_resource_id).await
            }
            Self::RedshiftSnapshot => {
                describe_cluster_snapshot(ctx, region, physical_resource_id).await
            }
            // The AgentCore control plane's own read of the identity, by the name it was
            // created under.
            Self::BedrockAgentCoreWorkloadIdentity => {
                describe_workload_identity(ctx, region, physical_resource_id).await
            }
            // The same control plane's own reads of the rest of its family, each by the
            // identifier it minted for the resource.
            Self::BedrockAgentCoreRuntime => {
                describe_agentcore_runtime(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreMemory => {
                describe_agentcore_memory(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreGateway => {
                describe_agentcore_gateway(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreGatewayTarget => {
                describe_agentcore_gateway_target(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreSandbox(sandbox) => {
                describe_agentcore_sandbox(ctx, region, sandbox, physical_resource_id).await
            }
            // The same control plane's own read of each of the rest of that estate, by the
            // identity it was created under.
            Self::BedrockAgentCoreEstate(resource_kind) => {
                describe_agentcore_estate_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                )
                .await
            }
            // Amazon Braket publishes no read of ONE spending limit, so the limit is read
            // out of the account's own listing, by the ARN that service minted for it.
            Self::BraketSpendingLimit => {
                describe_braket_spending_limit(ctx, region, physical_resource_id).await
            }
            // That service's own read of ONE application, by the `ApplicationId` it was
            // published under.
            Self::ServerlessRepoApplication => {
                Box::pin(describe_serverlessrepo_application(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // The Agent Registry control plane's own reads of the two resources a stack declares
            // in it: the registry by the id its ARN carries, and the record by that id beside
            // its own.
            Self::AgentRegistryRegistry => {
                Box::pin(describe_agent_registry(ctx, region, physical_resource_id)).await
            }
            Self::AgentRegistryRegistryRecord => {
                Box::pin(describe_agent_registry_record(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // The DevOps Agent control plane's own reads of the three resources a stack
            // declares in it: the space by the id it minted, the association by that id beside
            // its own, and the connection by the name it was created under.
            Self::DevOpsAgentAgentSpace => {
                Box::pin(describe_devops_agent_space(ctx, region, physical_resource_id)).await
            }
            Self::DevOpsAgentAssociation => {
                Box::pin(describe_devops_agent_association(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::DevOpsAgentPrivateConnection => {
                Box::pin(describe_devops_agent_private_connection(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // That service's own read of the resource this physical id names: the workspace, the
            // detector or the namespace beneath one, or the policy attached to one
            // ([`aps_resources`]). Boxed, as the arms that reach a service through another of this
            // emulator's own are.
            Self::ApsWorkspace => {
                Box::pin(describe_aps_workspace(ctx, region, physical_resource_id)).await
            }
            Self::ApsAnomalyDetector => {
                Box::pin(describe_aps_anomaly_detector(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::ApsResourcePolicy => {
                Box::pin(describe_aps_resource_policy(ctx, region, physical_resource_id)).await
            }
            Self::ApsRuleGroupsNamespace => {
                Box::pin(describe_aps_rule_groups_namespace(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // That service's own read of the budget this name is keyed by, and of the action
            // the pair in this physical id addresses.
            Self::BudgetsBudget => {
                describe_budgets_budget(ctx, region, physical_resource_id).await
            }
            Self::BudgetsAction => {
                describe_budgets_action(ctx, region, physical_resource_id).await
            }
            // `GetLexicon` reads the lexicon back by the name it was stored under, which is
            // this resource's physical id.
            Self::PollyLexicon => {
                describe_polly_lexicon(ctx, region, physical_resource_id).await
            }
            // That service's own read of the resource this physical id names: each of the six
            // resources out of its own listing narrowed to the one identifier, and a resource
            // policy through `GetResourcePolicy` on the ARN it is attached to. Boxed, as the
            // arms that reach a service through another of this emulator's own are.
            Self::SmsVoiceResource(resource_kind) => {
                Box::pin(describe_sms_voice_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // That control plane's own read of the resource, by the identity the stack
            // published: the ARN it minted, or the pair a child is addressed by — a service
            // FUNCTION having no read of its own, so the one the pair names is picked out of
            // that service's listing of its functions. Boxed, as the arms that reach a service
            // through another of this emulator's own are.
            Self::ResilienceHubV2(resource_kind) => {
                Box::pin(describe_resiliencehubv2_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Amazon DataZone's own read of the resource this physical id names: its
            // `GetDomain` by the identifier that service minted, or its `Get…` of the one kind
            // the declaration is, addressed by the domain and the minted identifier the pair
            // carries. Boxed, as the arms that reach a service through another of this
            // emulator's own are.
            Self::DataZoneResource(resource_kind) => {
                Box::pin(describe_datazone_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Mail Manager's own read of the resource this physical id names — its `Get…` of
            // the one kind the declaration is. Boxed, as the arms that reach a service through
            // another of this emulator's own are.
            Self::MailManagerResource(resource_kind) => {
                Box::pin(describe_mail_manager_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // That service's own read of the Amazon SES v2 resource the declaration addresses —
            // its `Get…` of the one kind the declaration is. Boxed, as the arms that reach a
            // service through another of this emulator's own are.
            Self::SesV2Resource(resource_kind) => {
                Box::pin(describe_ses_v2_resource(ctx, region, resource_kind, resource)).await
            }
            // That service's own read of the real-time resource this physical id names — its
            // `Get…` of the one kind the declaration is. Boxed, as the arms that reach a
            // service through another of this emulator's own are.
            Self::IvsRealTimeResource(resource_kind) => {
                Box::pin(describe_ivs_realtime_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // That service's own read of the low-latency resource this physical id names — its
            // `Get…` of the one kind the declaration is. Boxed, as the arms that reach a service
            // through another of this emulator's own are.
            Self::IvsResource(resource_kind) => {
                Box::pin(describe_ivs_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // That service's own read of the chat resource this physical id names — its
            // `GetRoom` or `GetLoggingConfiguration`. Boxed, as the arms that reach a service
            // through another of this emulator's own are.
            Self::IvsChatResource(resource_kind) => {
                Box::pin(describe_ivschat_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // That service's own read of the MediaPackage v2 resource the declaration
            // addresses — its `Get…` of the one kind the declaration is, by the hierarchy of
            // names every call about one takes. Boxed, as the arms that reach a service through
            // another of this emulator's own are.
            Self::MediaPackageV2Resource(resource_kind) => {
                Box::pin(describe_mediapackagev2_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                ))
                .await
            }
            // Amazon CloudWatch investigations' own read of ONE investigation group, by the
            // ARN it minted for the group — this resource's physical id.
            Self::AiOpsInvestigationGroup => {
                describe_investigation_group(ctx, region, physical_resource_id).await
            }
            // Amazon GameLift Servers' own reads of the build and of the script, each by the
            // id it minted for the resource.
            Self::GameLiftBuild => {
                Box::pin(describe_gamelift_build(ctx, region, physical_resource_id)).await
            }
            Self::GameLiftScript => {
                Box::pin(describe_gamelift_script(ctx, region, physical_resource_id)).await
            }
            // That service's own read of the game-hosting resource the declaration addresses:
            // its `Describe…` of the handle the stack published, or — for a resource it
            // publishes no read of ONE of, and for one whose named read refuses an identifier
            // it does not hold — the listing the record is found in. Boxed, as the arms that
            // reach a service through another of this emulator's own are.
            Self::GameLiftEstate(resource_kind) => Box::pin(describe_gamelift_estate_resource(
                ctx,
                region,
                resource_kind,
                physical_resource_id,
            ))
            .await,
            // That service's own read of the AppStream 2.0 resource the declaration
            // addresses: its paged `Describe…` narrowed to the name the stack published, and —
            // for an ASSOCIATION, which it publishes no read of ONE of — the fleets it reports
            // for the stack the declaration names. Boxed, as the arms that reach a service
            // through another of this emulator's own are.
            Self::AppStreamResource(resource_kind) => Box::pin(describe_appstream_resource(
                ctx,
                region,
                resource_kind,
                resource,
            ))
            .await,
            // That service's own read of the app block, application, directory config,
            // entitlement, user or binding the declaration addresses: the paged `Describe…` or
            // `List…` it publishes, narrowed to the identity the stack published. Boxed, as
            // the arms that reach a service through another of this emulator's own are.
            Self::AppStreamEstate(resource_kind) => {
                Box::pin(describe_appstream_estate_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                ))
                .await
            }
            // That service's own read of the EC2 Image Builder resource the ARN the stack
            // published addresses. Boxed, as the arms that reach a service through another of
            // this emulator's own are.
            Self::ImageBuilderResource(resource_kind) => {
                Box::pin(describe_imagebuilder_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Amazon EC2's own read of the Instance Connect Endpoint the id the stack published
            // addresses.
            Self::Ec2InstanceConnectEndpoint => {
                Box::pin(describe_instance_connect_endpoint(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // ...and of the placement group the NAME the stack published addresses.
            Self::Ec2PlacementGroup => {
                Box::pin(describe_ec2_placement_group(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // Service Catalog's own reads: the tag option by the id it minted, and each
            // association out of what that service reports for what the binding names — it
            // publishes no read of ONE binding.
            Self::ServiceCatalogTagOptionResource(
                service_catalog_tag_options::Resource::TagOption,
            ) => Box::pin(describe_service_catalog_tag_option(
                ctx,
                region,
                physical_resource_id,
            ))
            .await,
            Self::ServiceCatalogTagOptionResource(
                service_catalog_tag_options::Resource::TagOptionAssociation,
            ) => Box::pin(describe_service_catalog_tag_option_association(
                ctx, region, resource,
            ))
            .await,
            Self::ServiceCatalogTagOptionResource(
                service_catalog_tag_options::Resource::PortfolioPrincipalAssociation,
            ) => Box::pin(describe_service_catalog_principal_association(
                ctx, region, resource,
            ))
            .await,
            // AWS HealthLake's own reads: the data store by the `DatastoreId` it minted for
            // it, and the profile by the `ProfileId` inside the ARN the stack published.
            Self::HealthLakeFhirDatastore => {
                describe_fhir_datastore(ctx, region, physical_resource_id).await
            }
            Self::HealthLakeDataTransformationProfile => {
                describe_data_transformation_profile(ctx, region, physical_resource_id).await
            }
            // AWS HealthImaging's own read of the data store, by the `datastoreId` it minted
            // for it.
            Self::HealthImagingDatastore => {
                describe_health_imaging_datastore(ctx, region, physical_resource_id).await
            }
            // AWS Direct Connect's own reads: the gateway out of the listing its
            // `directConnectGatewayId` narrows, and the group through that service's own
            // `GetResiliencyGroup`, each by the identifier the ARN the stack published
            // carries.
            Self::DirectConnectGateway => {
                describe_direct_connect_gateway(ctx, region, physical_resource_id).await
            }
            Self::DirectConnectResiliencyGroup => {
                describe_resiliency_group(ctx, region, physical_resource_id).await
            }
            // That service's own read of the suite, by the id it drew for it.
            Self::IotCoreDeviceAdvisorSuiteDefinition => {
                describe_suite_definition(ctx, region, physical_resource_id).await
            }
            // IoT SiteWise's own read of the asset model, by the id it drew for it.
            Self::IotSiteWiseAssetModel => {
                describe_asset_model(ctx, region, physical_resource_id).await
            }
            // That service's own reads of the dashboard and of the scheduled report, each by
            // the ARN it minted for the resource.
            Self::BcmDashboard => {
                describe_bcm_dashboard(ctx, region, physical_resource_id).await
            }
            Self::BcmScheduledReport => {
                describe_bcm_scheduled_report(ctx, region, physical_resource_id).await
            }
            // Application Signals' own reads: the objective by the ARN it is addressed by, the
            // account's grouping configuration by the read that reports this account's
            // definitions, and the instrumentation point by the identity the stack holds for
            // it.
            Self::ApplicationSignalsServiceLevelObjective => {
                describe_slo(ctx, region, physical_resource_id).await
            }
            Self::ApplicationSignalsGroupingConfiguration => {
                describe_grouping_configuration(ctx, region).await
            }
            Self::ApplicationSignalsInstrumentationConfig => {
                describe_instrumentation_config(ctx, region, resource).await
            }
            // Clean Rooms ML's own read of the dataset, by the ARN it minted.
            Self::CleanRoomsMlTrainingDataset => {
                describe_training_dataset(ctx, region, physical_resource_id).await
            }
            // Each owning service's own read of the resource, by the identity it minted: a
            // collaboration and a membership by the uuid, either Clean Rooms ML resource by
            // the ARN.
            Self::CleanRoomsCollaboration => {
                describe_collaboration(ctx, region, physical_resource_id).await
            }
            Self::CleanRoomsMembership => {
                describe_membership(ctx, region, physical_resource_id).await
            }
            Self::CleanRoomsMlConfiguredModelAlgorithm => {
                describe_configured_model_algorithm(ctx, region, physical_resource_id).await
            }
            Self::CleanRoomsMlConfiguredModelAlgorithmAssociation => {
                describe_association(ctx, region, physical_resource_id).await
            }
            // Clean Rooms' own read of each collaboration-content resource, by the identity it
            // minted: a configured table by the uuid that is this resource's physical id, and
            // each of the three membership-scoped resources by the uuid and the membership that
            // identity joins.
            Self::CleanRoomsConfiguredTable => {
                cleanrooms_tables::describe_configured_table(ctx, region, physical_resource_id)
                    .await
            }
            Self::CleanRoomsConfiguredTableAssociation => {
                cleanrooms_tables::describe_association(ctx, region, resource).await
            }
            Self::CleanRoomsAnalysisTemplate => {
                cleanrooms_tables::describe_analysis_template(ctx, region, resource).await
            }
            Self::CleanRoomsPrivacyBudgetTemplate => {
                cleanrooms_tables::describe_privacy_budget_template(ctx, region, resource).await
            }
            // CloudHSM's own description of the cluster, by the id inside the ARN that is this
            // resource's physical id.
            Self::CloudHsmCluster => {
                describe_cloudhsm_cluster(ctx, region, physical_resource_id).await
            }
            // Amplify UI Builder's own read of the entity, by the id it minted, inside the app
            // environment the declaration names.
            Self::AmplifyUiBuilderComponent => {
                describe_ui_entity(ctx, region, UiEntity::Component, resource).await
            }
            Self::AmplifyUiBuilderForm => {
                describe_ui_entity(ctx, region, UiEntity::Form, resource).await
            }
            Self::AmplifyUiBuilderTheme => {
                describe_ui_entity(ctx, region, UiEntity::Theme, resource).await
            }
            // AWS Amplify's own read of the app, by the id it minted for it.
            Self::AmplifyApp => describe_amplify_app(ctx, region, resource).await,
            // AWS Amplify's own read of the branch, by the name it was created under inside the
            // app it belongs to.
            Self::AmplifyBranch => describe_amplify_branch(ctx, region, resource).await,
            // Amazon MWAA's own read of the environment, by the name it was created under.
            Self::MwaaEnvironment => {
                describe_mwaa_environment(ctx, region, physical_resource_id).await
            }
            // Directory Service's own description of the directory, by the id it minted for
            // it.
            Self::DirectoryServiceDirectory(_) => {
                describe_ds_directory(ctx, region, physical_resource_id).await
            }

            // X-Ray publishes no read of ONE sampling rule, so the rule is read out of the
            // account's own listing, by the identity that service minted for it.
            Self::XraySamplingRule => describe_sampling_rule(ctx, region, resource).await,
            // X-Ray's own read of ONE group, by the identity that service minted for it.
            Self::XrayGroup => describe_xray_group(ctx, region, resource).await,
            // X-Ray publishes no read of ONE resource policy, so the policy is read out of the
            // account's own listing, by the name it is stored under.
            Self::XrayResourcePolicy => {
                describe_xray_resource_policy(ctx, region, physical_resource_id).await
            }
            // Synthetics' own reads of the two resources a stack declares in it, each by the
            // name it was created under.
            Self::SyntheticsCanary => {
                describe_synthetics_canary(ctx, region, physical_resource_id).await
            }
            Self::SyntheticsGroup => describe_synthetics_group(ctx, region, resource).await,
            // Amazon Detective publishes no read of ONE behavior graph's configuration, so
            // the graph is only confirmed to still be there, out of the listing that service
            // answers its own graphs in, by the ARN it drew for it.
            Self::DetectiveGraph => {
                describe_detective_graph(ctx, region, physical_resource_id).await
            }
            // AWS Deadline Cloud's own read of the resource: `GetLicenseEndpoint` for a licence
            // endpoint, by the id that is this resource's physical id, and its own listing of an
            // endpoint's products for a metered product, which is addressed by the pair its
            // declaration states. Boxed, as the arms that reach a service through another of
            // this emulator's own are.
            Self::DeadlineResource(resource_kind) => {
                Box::pin(describe_deadline_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                ))
                .await
            }
            // Global Accelerator's own read of each resource, by the ARN that service minted
            // for it.
            Self::GlobalAccelerator(resource_kind) => {
                Box::pin(describe_global_accelerator_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Amazon CodeGuru Profiler's own read of ONE profiling group, by the name that is
            // this resource's physical id.
            Self::CodeGuruProfilerProfilingGroup => {
                describe_codeguruprofiler_profiling_group(ctx, region, physical_resource_id).await
            }
            // Internet Monitor's own read of ONE monitor, by the name that is this resource's
            // physical id.
            Self::InternetMonitorMonitor => {
                Box::pin(describe_internetmonitor_monitor(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // Security Hub's own read of each V2 resource, by the ARN that service answered
            // for it.
            Self::SecurityHubV2(resource_kind) => {
                Box::pin(describe_securityhub_v2_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Amazon Inspector publishes no read of ONE filter, so the filter is read out of
            // its own `ListFilters` narrowed to the ARN that is this resource's physical id;
            // the scan configuration has a read of its own, addressed by that same ARN.
            Self::InspectorV2Filter => {
                describe_inspectorv2_filter(ctx, region, physical_resource_id).await
            }
            Self::InspectorV2CodeSecurityScanConfiguration => {
                describe_inspectorv2_scan_configuration(ctx, region, physical_resource_id).await
            }
            // AWS Chatbot's own read of ONE custom action, by the ARN it is stored under.
            Self::ChatbotCustomAction => {
                describe_chatbot_custom_action(ctx, region, physical_resource_id).await
            }
            // AWS Support Authorization's own read of ONE support permit, by the ARN it is
            // stored under.
            Self::SupportAuthZSupportPermit => {
                describe_support_permit(ctx, region, physical_resource_id).await
            }
            // AWS Config's own reads of the three resources, each by the name it was
            // created under.
            Self::ConfigConfigurationRecorder => {
                describe_configuration_recorder(ctx, region, physical_resource_id).await
            }
            Self::ConfigDeliveryChannel => {
                describe_delivery_channel(ctx, region, physical_resource_id).await
            }
            Self::ConfigConfigRule => {
                describe_config_rule(ctx, region, physical_resource_id).await
            }
            // Amazon ElastiCache's own read of the cluster, by the identifier it was created
            // under. The cluster is reported with its SCALAR configuration — the engine, the
            // node type and count, the windows and the group names, each the member of the
            // same name the type declares — plus its configuration endpoint; a property that
            // is a LIST on the wire (the security groups, the log delivery configurations)
            // is left out, which is the position every arm whose property is not a scalar is
            // in and what [`super::drift`] documents.
            Self::ElastiCacheCacheCluster => {
                Box::pin(read_cache_cluster(ctx, region, physical_resource_id)).await
            }
            // The same service's own read of the serverless cache, by the name it was created
            // under, reported with its SCALAR configuration — the engine, the major version,
            // the description and the snapshot posture, each the member of the same name the
            // type declares — plus its two endpoints; a property that is a LIST on the wire
            // (the subnets, the security groups) or a STRUCTURE (the usage limits) is left
            // out, which is the position every arm whose property is not a scalar is in.
            Self::ElastiCacheServerlessCache => {
                Box::pin(read_serverless_cache(ctx, region, physical_resource_id)).await
            }
            // The same service's own read of the replication group, by the identifier it was
            // created under, reported with its SCALAR configuration — the engine, the node
            // type, the description and the snapshot posture, each the member of the same name
            // the type declares; a member that is a LIST (the node groups, the member
            // clusters) or a STRUCTURE (either endpoint) is left out, which is the position
            // every arm whose property is not a scalar is in.
            Self::ElastiCacheReplicationGroup => {
                Box::pin(read_replication_group(ctx, region, physical_resource_id)).await
            }
            // The same service's own read of the cache subnet group, by the name it was
            // created under, reported with its description and the VPC it sits in; its subnet
            // list is a composite member and is left out the same way.
            Self::ElastiCacheSubnetGroup => {
                Box::pin(read_cache_subnet_group(ctx, region, physical_resource_id)).await
            }
            // Amazon MemoryDB's own read of the group, by the name it was created under.
            Self::MemoryDbGroup(group) => {
                describe_memorydb_group(ctx, region, group, physical_resource_id).await
            }
            // Amazon MemoryDB's own read of the user or the ACL, by the name it was created
            // under. Boxed for the reason the other heavy arms of this match are.
            Self::MemoryDbAccess(access) => {
                Box::pin(describe_memorydb_access(
                    ctx,
                    region,
                    access,
                    physical_resource_id,
                ))
                .await
            }
            // Amazon Connect Customer Profiles' own read of the domain, by the name it was
            // created under.
            Self::CustomerProfilesDomain => {
                describe_customer_profiles_domain(ctx, region, physical_resource_id).await
            }
            // Amazon Connect Cases' own read of each resource a stack declares in it, by the
            // identifiers the ARN it was created under carries. Boxed for the reason the other
            // heavy arms of this match are.
            Self::CasesResource(resource_kind) => {
                Box::pin(cases_resources::describe_cases_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                ))
                .await
            }
            // Amazon AppFlow's own read of the connector profile, by the name the stack
            // published for it. Boxed for the reason the other heavy arms of this match are.
            Self::AppFlowConnectorProfile => {
                Box::pin(describe_appflow_connector_profile(ctx, region, physical_resource_id))
                    .await
            }
            // The same service's own read of the flow, by the name the stack published for it.
            // Boxed for the reason the arm above is.
            Self::AppFlowFlow => {
                Box::pin(describe_appflow_flow(ctx, region, physical_resource_id)).await
            }
            // The same service's own read of the registration, by the label the stack published
            // for it. Boxed for the reason the arms above are.
            Self::AppFlowConnector => {
                Box::pin(describe_appflow_connector(ctx, region, physical_resource_id)).await
            }
            // Amazon AppIntegrations' own read of the data integration, by the ARN it built
            // around the id it minted — this resource's physical id.
            Self::AppIntegrationsDataIntegration => {
                describe_appintegrations_data_integration(ctx, region, physical_resource_id).await
            }
            // The same service's own read of the application, by the ARN it minted for it, and of
            // the event integration, by the name it was created under — each this resource's
            // physical id. Boxed for the reason the other heavy arms of this match are.
            Self::AppIntegrationsResource(kind) => Box::pin(describe_appintegrations_resource(
                ctx,
                region,
                kind,
                physical_resource_id,
            ))
            .await,
            // Recycle Bin's own read of the rule, by the identifier it minted for it.
            Self::RbinRule => describe_rbin_rule(ctx, region, physical_resource_id).await,
            // Amazon Kinesis Video Streams' own read of the stream or the channel, by the name
            // it was created under.
            Self::KinesisVideoResource(kind) => {
                Box::pin(describe_kinesis_video_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // Amazon Data Lifecycle Manager's own read of the policy, by the id it minted for it.
            Self::DlmLifecyclePolicy => {
                describe_dlm_lifecycle_policy(ctx, region, physical_resource_id).await
            }
            // AWS HealthOmics' own read of the run group, by the id it minted for it.
            Self::OmicsRunGroup => {
                describe_omics_run_group(ctx, region, physical_resource_id).await
            }
            // AWS HealthOmics' own read of the store, the cache, the workflow or the version, by
            // the identity it minted for it. Boxed, as the arms that reach a service through
            // another of this emulator's own are.
            Self::OmicsResource(resource_kind) => {
                Box::pin(describe_omics_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // AWS Network Security Manager's own read of the entity, by the ARN it minted for
            // it.
            Self::NetworkSecurityManagerEntity(entity) => {
                describe_entity(ctx, region, entity, physical_resource_id).await
            }
            // AWS Network Manager's own read of the object, narrowed to it by the identity the
            // stack published — that service publishes a LISTING of each collection rather than
            // a read of one object, so the one the identity names is picked out of it.
            // Boxed for the reason the create arm is.
            Self::NetworkManagerResource(kind) => {
                Box::pin(describe_network_manager_resource(
                    ctx, region, kind, resource,
                ))
                .await
            }
            // Neptune Analytics' own reads of the graph and of the snapshot, each by the id it
            // minted for the resource.
            Self::NeptuneGraphGraph => {
                describe_neptune_graph(ctx, region, physical_resource_id).await
            }
            Self::NeptuneGraphGraphSnapshot => {
                describe_graph_snapshot(ctx, region, physical_resource_id).await
            }
            // Amazon Redshift Serverless' own reads of the namespace, the workgroup and the
            // snapshot, each by the name the stack published for the resource.
            Self::RedshiftServerlessNamespace => {
                describe_redshift_serverless_namespace(ctx, region, physical_resource_id).await
            }
            Self::RedshiftServerlessWorkgroup => {
                describe_redshift_serverless_workgroup(ctx, region, physical_resource_id).await
            }
            Self::RedshiftServerlessSnapshot => {
                describe_redshift_serverless_snapshot(ctx, region, physical_resource_id).await
            }
            // Backup Gateway's own read of the hypervisor, by the ARN it minted for it.
            Self::BackupGatewayHypervisor => {
                describe_backup_gateway_hypervisor(ctx, region, physical_resource_id).await
            }
            // IAM Access Analyzer's own read of the analyzer, by the name it was created under,
            // or of the archive rule, by that name and the rule's own.
            Self::AccessAnalyzerResource(kind) => {
                describe_access_analyzer_resource(ctx, region, kind, physical_resource_id).await
            }
            // MediaConvert publishes no read of its certificate associations, so the trust is
            // read from the other side: the resources Certificate Manager reports as using
            // the certificate that is this resource's physical id.
            Self::MediaConvertCertificateAssociation => {
                describe_mediaconvert_certificate_association(ctx, region, physical_resource_id)
                    .await
            }
            // Lake Formation's own read of what the principal the grant names holds on the
            // resource it is on, out of the listing of that resource's own grants.
            Self::LakeFormationPermissions(grant) => {
                describe_lake_formation_permissions(ctx, region, grant, resource).await
            }
            // Its own read of the data cells filter, by the four values that address one —
            // which is also what the delete addresses it by.
            // Boxed for the reason the create arm is.
            Self::LakeFormationDataCellsFilter => {
                Box::pin(describe_lake_formation_data_cells_filter(ctx, region, resource)).await
            }
            // Amazon EC2's own read of the Client VPN endpoint, by the id it minted for it.
            Self::Ec2ClientVpnEndpoint => {
                describe_client_vpn_endpoint(ctx, region, physical_resource_id).await
            }
            // Its own read of the authorization rule, out of the rules it reports for the
            // endpoint the declaration names — which, with the network, is the only handle
            // that service publishes for one.
            Self::Ec2ClientVpnAuthorizationRule => {
                describe_client_vpn_authorization_rule(ctx, region, resource).await
            }
            // Its own read of the certificate's associated roles, which is the only read that
            // service publishes for an association: the role the declaration names is looked
            // for among the roles it reports for the certificate.
            Self::Ec2EnclaveCertificateIamRoleAssociation => {
                describe_enclave_certificate_iam_role_association(ctx, region, resource).await
            }
            // Rekognition's own reads of the three resources a stack declares in it: the
            // collection by the id it was created under, the project out of the description it
            // reports for that name, and the dataset by the ARN it minted.
            Self::RekognitionCollection => {
                describe_rekognition_collection(ctx, region, physical_resource_id).await
            }
            Self::RekognitionProject => {
                describe_rekognition_project(ctx, region, physical_resource_id).await
            }
            Self::RekognitionDataset => {
                describe_rekognition_dataset(ctx, region, physical_resource_id).await
            }
            // Quick Setup's own read of the configuration manager, by the `ManagerArn` it
            // minted for it.
            Self::SsmQuickSetupConfigurationManager => {
                describe_configuration_manager(ctx, region, physical_resource_id).await
            }
            // Amazon VPC Lattice's own reads of the two resources a stack declares in it, each
            // by the ARN that service minted for it.
            Self::VpcLatticeServiceNetwork => {
                describe_vpc_lattice_service_network(ctx, region, physical_resource_id).await
            }
            Self::VpcLatticeAccessLogSubscription => {
                describe_vpc_lattice_access_log_subscription(ctx, region, physical_resource_id)
                    .await
            }
            // Its own read of one of the four RESOURCE-ACCESS resources, by that same ARN,
            // which is one of the two forms every identifier member of that service accepts.
            Self::VpcLatticeResource(kind) => {
                vpc_lattice_resources::describe_vpc_lattice_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                )
                .await
            }
            // Amazon Lex V2's own reads of the three resources a stack declares in it: the bot
            // by the `botId` it minted, and a version or an alias by the pair its identity is
            // composed of.
            Self::LexBot(kind) => describe_lex_resource(ctx, region, kind, resource).await,
            // Amazon Personalize's own read of each of the four resources a stack declares in
            // it, by the ARN that service minted for it — the one handle every one of those
            // reads takes.
            Self::PersonalizeResource(kind) => {
                describe_personalize_resource(ctx, region, kind, physical_resource_id).await
            }
            // Amazon Location's own read of each NAMED resource a stack declares in it, by
            // the name it was created under — the one handle each of those reads takes.
            Self::LocationResource(kind) => {
                describe_location_resource(ctx, region, kind, physical_resource_id).await
            }
            // That service publishes no read of ONE association, so the association is read
            // out of the consumers it reports for the tracker the declaration names.
            Self::LocationTrackerConsumer => {
                describe_tracker_consumer(ctx, region, resource).await
            }
            // RAM's own reads of the three resources a stack declares in it: the share by the
            // ARN that service minted for it, the permission by the ARN it built, and an
            // ATTACHMENT out of the associations it reports for the permission the declaration
            // names.
            Self::RamResourceShare => {
                describe_ram_resource_share(ctx, region, physical_resource_id).await
            }
            Self::RamPermission => {
                describe_ram_permission(ctx, region, physical_resource_id).await
            }
            Self::RamPermissionAssociation => {
                describe_ram_share_permission(ctx, region, resource).await
            }
            // Service Catalog's own reads of the resources a stack declares in it: the
            // portfolio and the product each by the id that service minted, a constraint and a
            // self-service action the same way, and each of the two BINDINGS out of what that
            // service reports for the resource it is on.
            Self::ServiceCatalogPortfolio => {
                describe_service_catalog_portfolio(ctx, region, physical_resource_id).await
            }
            Self::ServiceCatalogProduct => {
                Box::pin(describe_service_catalog_product(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::ServiceCatalogPortfolioProductAssociation => {
                describe_service_catalog_product_association(ctx, region, resource).await
            }
            Self::ServiceCatalogConstraint(kind) => {
                Box::pin(describe_service_catalog_constraint(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            Self::ServiceCatalogServiceAction => {
                Box::pin(describe_service_catalog_service_action(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::ServiceCatalogServiceActionAssociation => {
                describe_service_catalog_service_action_association(ctx, region, resource).await
            }
            // Amazon Transcribe's own read of the resource this physical id names — its `Get…`
            // of the one kind the declaration is, addressed by the name inside that
            // identifier. Boxed, as the arms that reach a service through another of this
            // emulator's own are.
            Self::TranscribeResource(kind) => {
                Box::pin(describe_transcribe_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // Amazon Translate's own read of the resource this physical id names — its `Get…`
            // of the one kind the declaration is, addressed by the name inside that identifier.
            // Boxed, as the arms that reach a service through another of this emulator's own
            // are.
            Self::TranslateResource(kind) => {
                Box::pin(describe_translate_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // Amazon Comprehend's own `DescribeDocumentClassifier` of the classifier this
            // physical id names, which reports the configuration the model was trained from.
            // Boxed, as the arms that reach a service through another of this emulator's own
            // are.
            Self::ComprehendDocumentClassifier => {
                Box::pin(describe_comprehend_document_classifier(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // AWS Glue DataBrew's own `Describe…` of ONE resource, by the name it was created
            // under — its own read of the kind the declaration is. Boxed, as the arms that reach
            // a service through another of this emulator's own are.
            Self::DataBrewResource(kind) => {
                Box::pin(describe_databrew_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // Resource Explorer's own read of the resource: `GetIndex` for the Region's index,
            // `GetView` for the view this physical id names, and `GetDefaultView` for the
            // Region's pointer. Boxed, as the arms that reach a service through another of this
            // emulator's own are.
            Self::ResourceExplorer(kind) => {
                Box::pin(describe_resource_explorer_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // AWS License Manager's own read of the resource this physical id names — its
            // `GetLicenseConfiguration`, `GetLicense` or `GetGrant`, addressed by the ARN that
            // service minted. Boxed, as the arms that reach a service through another of this
            // emulator's own are.
            Self::LicenseManagerResource(kind) => {
                Box::pin(describe_license_manager_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // API Portal's own read of the resource this record names — its `GetProduct`,
            // `GetProductPage`, `GetPortal` or `GetProductSharingPolicy`, addressed the way every
            // call of that service on it is. Boxed, as the arms that reach a service through
            // another of this emulator's own are.
            Self::ApiPortalResource(kind) => {
                Box::pin(describe_apiportal_resource(ctx, region, kind, resource)).await
            }
        }
    }
}
