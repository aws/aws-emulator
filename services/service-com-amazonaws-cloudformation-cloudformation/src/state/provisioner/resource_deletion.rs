// SPDX-License-Identifier: CC0-1.0

//! DELETING one resource from the service that owns it: the arm of [`Provisioner`] that makes
//! the call a stack's resource stops existing by ([`Provisioner::delete`]).
//!
//! One concern beside the catalogue's creates ([`super::resource_creation`]), its in-place
//! changes ([`super::in_place_changes`]) and its reads ([`super::reported_configuration`]), in
//! a file of its own so each stays inside the line bound a change may touch.

use super::*;

impl Provisioner {
    /// Delete one resource from the service that owns it. A resource that service no
    /// longer holds is already in the state the delete asks for, so each arm decides that
    /// on the answer's own terms: on its not-found CODE where the service models one —
    /// never on a message, which carries the request's own name — and, where it models
    /// none (SageMaker's model group), by READING the resource back.
    ///
    /// The whole record is passed, not just its physical id: a type whose identity is a
    /// PAIR (a security policy's `(type, name)`) needs the property that carries the other
    /// half.
    ///
    /// `final_snapshot` is the identifier CloudFormation asks for a SNAPSHOT of the resource
    /// under, for a resource whose `DeletionPolicy` is `Snapshot`
    /// ([`super::provisioning::final_snapshot_identifier`]). It reaches the arms of the types
    /// whose owning service takes a snapshot ON THE WAY OUT, as a member of the delete call
    /// itself (Amazon RDS's `FinalDBSnapshotIdentifier`, Amazon Redshift's
    /// `FinalClusterSnapshotIdentifier`) — the published list of types `Snapshot` supports is
    /// wider than that, and a type whose snapshot is a call of its own is not one of these
    /// arms yet, so it is deleted with no snapshot taken rather than with one invented for
    /// it.
    pub(crate) async fn delete(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        resource: &StoredResource,
        final_snapshot: Option<&str>,
    ) -> Result<(), Refusal> {
        let physical_resource_id = &resource.physical_resource_id;
        match self {
            Self::FirehoseDeliveryStream => {
                delete_delivery_stream(ctx, region, physical_resource_id).await
            }
            Self::KinesisStream => {
                delete_kinesis_stream(ctx, region, physical_resource_id).await
            }
            // The application and the snapshot are each addressed by the NAME they were created
            // under, which is this resource's physical id, beside the instant that service
            // records for them — which each delete also takes and only that service's own report
            // of the resource carries.
            Self::KinesisAnalyticsV2Resource(
                kinesisanalyticsv2_applications::Resource::Application,
            ) => delete_kinesisanalyticsv2_application(ctx, region, physical_resource_id).await,
            Self::KinesisAnalyticsV2Resource(kinesisanalyticsv2_applications::Resource::Snapshot) => {
                delete_kinesisanalyticsv2_snapshot(ctx, region, physical_resource_id).await
            }
            // Each is addressed by the ARN that is this resource's physical id: the channel's,
            // the consumer's, and — for a resource policy — the ARN of the stream or consumer
            // the policy is attached to.
            Self::KinesisChannel => {
                delete_kinesis_channel(ctx, region, physical_resource_id).await
            }
            Self::KinesisStreamConsumer => {
                deregister_kinesis_stream_consumer(ctx, region, physical_resource_id).await
            }
            Self::KinesisResourcePolicy => {
                delete_kinesis_resource_policy(ctx, region, physical_resource_id).await
            }
            Self::CloudWatchMetricStream => {
                delete_metric_stream(ctx, region, physical_resource_id).await
            }
            Self::CloudWatchDashboard => {
                delete_dashboard(ctx, region, physical_resource_id).await
            }
            Self::EcrPublicRepository => {
                delete_public_repository(ctx, region, physical_resource_id).await
            }
            Self::EcrRepository => delete_repository(ctx, region, resource).await,
            // The delete addresses the exclusion by the PRINCIPAL's ARN, which is this
            // resource's physical id and the one handle the deregister takes.
            Self::EcrPullTimeUpdateExclusion => {
                deregister_pull_time_update_exclusion(ctx, region, physical_resource_id).await
            }
            // The delete takes the configuration away from the registry it belongs to, which
            // is the one this emulator serves: it carries no identifier at all.
            Self::EcrSigningConfiguration => delete_signing_configuration(ctx, region).await,
            // That registry publishes no call that takes a scanning configuration off it — a
            // registry always reports one — so the removal puts it back to the configuration a
            // registry with none defined reports.
            Self::EcrRegistryScanningConfiguration => {
                reset_registry_scanning_configuration(ctx, region).await
            }
            // The delete addresses the template by the PREFIX it was registered under, which is
            // this resource's physical id and the one handle that call takes.
            Self::EcrRepositoryCreationTemplate => {
                delete_repository_creation_template(ctx, region, physical_resource_id).await
            }
            // The registry's own policy is taken away by the call that carries no identifier,
            // because the policy it removes is the one the registry holds; the replication
            // configuration has no such call, so its removal puts the registry back to the
            // configuration holding no rule.
            Self::EcrRegistryPolicy => delete_registry_policy(ctx, region).await,
            Self::EcrReplicationConfiguration => {
                reset_replication_configuration(ctx, region).await
            }
            Self::Ec2Vpc => delete_ec2_vpc(ctx, region, physical_resource_id).await,
            Self::Ec2Subnet => delete_ec2_subnet(ctx, region, physical_resource_id).await,
            Self::Ec2SecurityGroup => {
                delete_ec2_security_group(ctx, region, physical_resource_id).await
            }
            Self::Ec2Volume => delete_ec2_volume(ctx, region, physical_resource_id).await,
            Self::Ec2LaunchTemplate => {
                delete_ec2_launch_template(ctx, region, physical_resource_id).await
            }
            Self::AutoScalingGroup => {
                delete_auto_scaling_group(ctx, region, physical_resource_id).await
            }
            // The policy is addressed by the group it belongs to and the name it was created
            // under, and only the resource's own declaration says which group that is.
            Self::AutoScalingScalingPolicy => delete_scaling_policy(ctx, region, resource).await,
            // Each of the three children of a group is addressed by the group it belongs to —
            // and, for the two that carry a name, by the name it was created under — and only
            // the resource's own declaration says which group that is.
            Self::AutoScalingLifecycleHook => {
                delete_lifecycle_hook(ctx, region, resource).await
            }
            Self::AutoScalingScheduledAction => {
                delete_scheduled_action(ctx, region, resource).await
            }
            Self::AutoScalingWarmPool => delete_warm_pool(ctx, region, resource).await,
            Self::OpenSearchServerlessSecurityPolicy => {
                delete_security_policy(ctx, region, resource).await
            }
            Self::OpenSearchServerlessCollection => {
                delete_collection(ctx, region, physical_resource_id).await
            }
            // The endpoint is addressed by the `vpce-…` id that service minted, which is
            // this resource's physical id.
            Self::OpenSearchServerlessVpcEndpoint => {
                delete_vpc_endpoint(ctx, region, physical_resource_id).await
            }
            Self::OpenSearchServiceDomain => {
                delete_domain(ctx, region, physical_resource_id).await
            }
            Self::S3Bucket => Box::pin(delete_bucket(ctx, region, physical_resource_id)).await,
            // The policy is the named BUCKET's, and only the resource's own declaration
            // says which bucket that is.
            Self::S3BucketPolicy => Box::pin(delete_bucket_policy(ctx, region, resource)).await,
            Self::S3TablesTableBucket => {
                delete_table_bucket(ctx, region, physical_resource_id).await
            }
            // The namespace is addressed by the PAIR S3 Tables keys one by — the table bucket
            // holding it and its own name — which the resource's own declaration carries.
            Self::S3TablesNamespace => delete_namespace(ctx, region, resource).await,
            // The table is addressed by the three labels every Amazon S3 Tables call on one
            // by place takes — the bucket, the namespace and the table's own name — which the
            // resource's own declaration carries.
            Self::S3TablesTable => delete_table(ctx, region, resource).await,
            // Each policy is the named RESOURCE's, and only the resource's own declaration
            // says which bucket or table that is.
            Self::S3TablesTableBucketPolicy => {
                delete_table_bucket_policy(ctx, region, resource).await
            }
            Self::S3TablesTablePolicy => delete_table_policy(ctx, region, resource).await,
            Self::S3VectorsVectorBucket => {
                delete_vector_bucket(ctx, region, physical_resource_id).await
            }
            Self::S3VectorsIndex => delete_index(ctx, region, physical_resource_id).await,
            Self::EmrCluster => terminate_job_flow(ctx, region, physical_resource_id).await,
            // The configuration and the Studio are each removed by the identity they were
            // created under, which is this resource's physical id; a session mapping is
            // addressed by the triple only its own declaration carries.
            Self::EmrSecurityConfiguration => {
                delete_emr_security_configuration(ctx, region, physical_resource_id).await
            }
            Self::EmrStudio => delete_emr_studio(ctx, region, physical_resource_id).await,
            Self::EmrStudioSessionMapping => {
                delete_emr_studio_session_mapping(ctx, region, resource).await
            }
            // The application is addressed by the id EMR Serverless minted for it, which is this
            // resource's physical id and the one handle that delete takes.
            Self::EmrServerlessApplication => {
                delete_emr_serverless_application(ctx, region, physical_resource_id).await
            }
            // The virtual cluster is addressed by the id EMR on EKS minted for it, which is this
            // resource's physical id and the one handle that delete takes.
            Self::EmrContainersVirtualCluster => {
                delete_emr_containers_virtual_cluster(ctx, region, physical_resource_id).await
            }
            // The job template and the security configuration are each addressed by the id EMR on
            // EKS minted, which is the id inside the ARN that is this resource's physical id and
            // the `Id` attribute the create published.
            Self::EmrContainersJobTemplate => {
                delete_emr_containers_job_template(ctx, region, resource).await
            }
            Self::EmrContainersSecurityConfiguration => {
                delete_emr_containers_security_configuration(ctx, region, resource).await
            }
            // The role's policies have to go first, and only the resource's own record
            // says which ones there are. Boxed, as the heavy arms of this match are: each of
            // these teardowns reaches IAM through that service's own SDK client, and this
            // match's size is what every deletion pays, whichever type it removes.
            Self::IamRole => Box::pin(delete_role(ctx, region, resource)).await,
            // The roles the profile holds have to be taken out of it first, and only the
            // resource's own record says which ones there are.
            Self::IamInstanceProfile => {
                Box::pin(delete_instance_profile(ctx, region, resource)).await
            }
            // The user's password, policies and memberships have to go first, and only the
            // resource's own record says which ones there are.
            Self::IamUser => Box::pin(delete_iam_user(ctx, region, resource)).await,
            // The key is addressed by the PAIR IAM keys one by — the user that holds it and
            // the id IAM minted — and the user half is on the resource's own declaration.
            Self::IamAccessKey => Box::pin(delete_iam_access_key(ctx, region, resource)).await,
            // The policy's attachments and its non-default versions have to go first, and
            // only the resource's own record says which entities it was attached to.
            Self::IamManagedPolicy => Box::pin(delete_managed_policy(ctx, region, resource)).await,
            Self::CodePipelinePipeline => {
                delete_pipeline(ctx, region, physical_resource_id).await
            }
            // The registration is addressed by the triple its declaration states, not by
            // a name, so the delete takes the whole record rather than the id.
            Self::CodePipelineCustomActionType => {
                delete_custom_action_type(ctx, region, resource).await
            }
            // The webhook is removed by the name it was created under, which is this
            // resource's physical id.
            Self::CodePipelineWebhook => {
                delete_webhook(ctx, region, physical_resource_id).await
            }
            Self::EcsCluster => delete_cluster(ctx, region, physical_resource_id).await,
            // The provider is deleted by the name it was created under, which is this
            // resource's physical id.
            Self::EcsCapacityProvider => {
                delete_ecs_capacity_provider(ctx, region, resource).await
            }
            // The association is REMOVED by the same put with nothing associated: "any
            // existing capacity providers that are associated with a cluster that are omitted
            // from a PutClusterCapacityProviders API call will be disassociated with the
            // cluster".
            Self::EcsClusterCapacityProviderAssociations => {
                disassociate_cluster_capacity_providers(ctx, region, resource).await
            }
            // The task set is deleted by the triple Amazon ECS addresses one by, whose id is
            // the last part of this resource's physical id.
            Self::EcsTaskSet => Box::pin(delete_ecs_task_set(ctx, region, resource)).await,
            // A service HAS a primary task set for as long as it has task sets at all:
            // Amazon ECS publishes no call that un-sets one, and the task sets a stack
            // deletes are what take it away, so there is nothing to ask of that service for
            // the record going away.
            Self::EcsPrimaryTaskSet => Ok(()),
            Self::SqsQueue => delete_queue(ctx, region, physical_resource_id).await,
            Self::SqsQueuePolicy => delete_queue_policy(ctx, region, resource).await,
            Self::SageMakerModelPackageGroup => {
                delete_model_package_group(ctx, region, physical_resource_id).await
            }
            Self::SageMakerModel => {
                delete_sagemaker_model(ctx, region, physical_resource_id).await
            }
            Self::SageMakerEndpointConfig => {
                delete_sagemaker_endpoint_config(ctx, region, physical_resource_id).await
            }
            // The endpoint is deleted by name; the removal above waits for SageMaker to free
            // the resources it deployed.
            Self::SageMakerEndpoint => {
                delete_sagemaker_endpoint(ctx, region, physical_resource_id).await
            }
            // The instance has to be stopped before SageMaker will take it away, which is
            // what that arm asks for; the removal below finishes the deletion.
            Self::SageMakerNotebookInstance => {
                delete_sagemaker_notebook_instance(ctx, region, physical_resource_id).await
            }
            Self::SageMakerNotebookInstanceLifecycleConfig => {
                delete_sagemaker_notebook_instance_lifecycle_config(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            Self::SnsTopic => delete_topic(ctx, region, physical_resource_id).await,
            Self::SnsTopicPolicy => delete_topic_policy(ctx, region, resource).await,
            Self::SnsSubscription => unsubscribe(ctx, region, resource).await,
            Self::FisExperimentTemplate => {
                delete_experiment_template(ctx, region, physical_resource_id).await
            }
            // Addressed by the pair FIS keys one by, which the declaration carries and which
            // are this resource's physical id.
            Self::FisTargetAccountConfiguration => {
                delete_fis_target_account_configuration(ctx, region, resource).await
            }
            Self::WafRegionalIpSet => delete_ip_set(ctx, region, physical_resource_id).await,
            // WAF addresses an entity by the triple its create fixed — the declared name
            // and scope and the id that service assigned — so the delete takes the whole
            // record rather than the id.
            Self::Wafv2WebAcl => {
                delete_wafv2_entity(ctx, region, resource, WAFV2_WEB_ACL_CALLS).await
            }
            Self::Wafv2RuleGroup => {
                delete_wafv2_entity(ctx, region, resource, WAFV2_RULE_GROUP_CALLS).await
            }
            Self::Wafv2IpSet => {
                delete_wafv2_entity(ctx, region, resource, WAFV2_IP_SET_CALLS).await
            }
            Self::Wafv2RegexPatternSet => {
                delete_wafv2_entity(ctx, region, resource, WAFV2_REGEX_PATTERN_SET_CALLS).await
            }
            // The binding is addressed by the PROTECTED resource alone — "a resource has at
            // most one web ACL in front of it" — which the resource's own declaration
            // carries.
            Self::Wafv2WebAclAssociation => disassociate_web_acl(ctx, region, resource).await,
            // The configuration is addressed by the web ACL it is in front of — "deletes the
            // LoggingConfiguration from the specified web ACL" — which is this resource's own
            // identity.
            Self::Wafv2LoggingConfiguration => {
                wafv2_logging::delete_wafv2_logging_configuration(ctx, region, resource).await
            }
            Self::GlueJob => delete_glue_job(ctx, region, physical_resource_id).await,
            Self::GlueTrigger => delete_glue_trigger(ctx, region, physical_resource_id).await,
            // A database is addressed by its name in the catalog its declaration names, and
            // a table by that catalog, the database that holds it and its own name — so both
            // deletes take the whole record rather than the id.
            Self::GlueDatabase => delete_glue_database(ctx, region, resource).await,
            Self::GlueTable => delete_glue_table(ctx, region, resource).await,
            // A grant is revoked by the very request that made it — the principal, the
            // resource and the permissions it carries — so the revoke takes the whole record
            // rather than the id, and it takes away exactly what the stack granted.
            Self::LakeFormationPermissions(grant) => {
                revoke_lake_formation_permissions(ctx, region, grant, resource).await
            }
            // A data cells filter is addressed by the four values that service keys one by,
            // which the resource's own declaration carries — so the delete takes the whole
            // record rather than the id.
            Self::LakeFormationDataCellsFilter => {
                Box::pin(delete_lake_formation_data_cells_filter(ctx, region, resource)).await
            }
            // A Client VPN endpoint is addressed by the `cvpn-endpoint-…` id Amazon EC2
            // minted for it, which is this resource's physical id.
            Self::Ec2ClientVpnEndpoint => {
                delete_client_vpn_endpoint(ctx, region, physical_resource_id).await
            }
            // An authorization rule is revoked by the endpoint it is on, the network it
            // grants and the group it grants that network to — which only the resource's own
            // declaration carries, so the revoke takes the whole record rather than the id.
            Self::Ec2ClientVpnAuthorizationRule => {
                revoke_client_vpn_ingress(ctx, region, resource).await
            }
            // An enclave certificate association is removed by the certificate and the role it
            // binds — the pair that identifies it, which only the resource's own declaration
            // carries — so the disassociate takes the whole record rather than the id.
            Self::Ec2EnclaveCertificateIamRoleAssociation => {
                disassociate_enclave_certificate_iam_role(ctx, region, resource).await
            }
            Self::GlueCrawler => delete_glue_crawler(ctx, region, physical_resource_id).await,
            // An optimizer is addressed by the four values that service keys one by, which
            // the resource's own declaration carries — so the delete takes the whole record
            // rather than the id.
            Self::GlueTableOptimizer => {
                delete_glue_table_optimizer(ctx, region, resource).await
            }
            // The AWS Glue resources addressed by a NAME or a minted identifier, which is this
            // resource's physical id.
            Self::GlueClassifier => {
                delete_glue_classifier(ctx, region, physical_resource_id).await
            }
            Self::GlueConnectionType => {
                delete_glue_connection_type(ctx, region, resource).await
            }
            Self::GlueRegistry => {
                delete_glue_registry(ctx, region, physical_resource_id).await
            }
            Self::GlueSchema => delete_glue_schema(ctx, region, physical_resource_id).await,
            Self::GlueSchemaVersion => {
                delete_glue_schema_version(ctx, region, physical_resource_id).await
            }
            Self::GlueDataQualityRuleset => {
                delete_glue_data_quality_ruleset(ctx, region, physical_resource_id).await
            }
            Self::GlueCustomEntityType => {
                delete_glue_custom_entity_type(ctx, region, physical_resource_id).await
            }
            Self::GlueIntegrationResourceProperty => {
                delete_glue_integration_resource_property(ctx, region, physical_resource_id)
                    .await
            }
            Self::GlueWorkflow => {
                delete_glue_workflow(ctx, region, physical_resource_id).await
            }
            Self::GlueSecurityConfiguration => {
                delete_glue_security_configuration(ctx, region, physical_resource_id).await
            }
            // The AWS Glue resources addressed by SEVERAL values their own declaration carries
            // — the catalog and the database a connection or a function lives in, the values a
            // partition is keyed by, the version a metadata pair is on — so each delete takes
            // the whole record rather than the id.
            Self::GlueConnection => delete_glue_connection(ctx, region, resource).await,
            Self::GluePartition => delete_glue_partition(ctx, region, resource).await,
            Self::GlueUserDefinedFunction => {
                delete_glue_user_defined_function(ctx, region, resource).await
            }
            Self::GlueSchemaVersionMetadata => {
                remove_glue_schema_version_metadata(ctx, region, resource).await
            }
            // A catalog always carries an encryption configuration, so the resource leaving the
            // stack returns the catalog to the one a catalog nothing encrypts carries.
            Self::GlueDataCatalogEncryptionSettings => {
                reset_glue_data_catalog_encryption_settings(ctx, region, resource).await
            }
            Self::GrafanaWorkspace => {
                delete_workspace(ctx, region, physical_resource_id).await
            }
            Self::GuardDutyDetector => delete_detector(ctx, region, physical_resource_id).await,
            // A trusted IP list is addressed by the PAIR that identifies it — the detector
            // its declaration names and the id GuardDuty minted — so the delete takes the
            // whole record rather than the id.
            Self::GuardDutyIpSet => delete_guardduty_ip_set(ctx, region, resource).await,
            // A KMS key is not deleted at once: its deletion is SCHEDULED, for the waiting
            // period the declaration asks for.
            Self::KmsKey => {
                let properties = resource.properties.as_object().cloned().unwrap_or_default();
                schedule_kms_key_deletion(ctx, region, physical_resource_id, &properties).await
            }
            // An alias is deleted at once, and deleting it leaves the key it pointed at as
            // it is ("These operations don't affect the underlying KMS key").
            Self::KmsAlias => delete_kms_alias(ctx, region, physical_resource_id).await,
            // One `DeleteCluster` deletes a cluster of either kind, addressed by the ARN
            // Amazon MSK minted for it.
            Self::MskCluster | Self::MskServerlessCluster => {
                delete_msk_cluster(ctx, region, physical_resource_id).await
            }
            // A configuration is deleted by its own call, addressed by the ARN Amazon MSK
            // minted for it.
            Self::MskConfiguration => {
                delete_msk_configuration(ctx, region, physical_resource_id).await
            }
            // A cluster policy is taken off the cluster its physical id names, which is the
            // cluster the declaration attached it to.
            Self::MskClusterPolicy => {
                delete_msk_cluster_policy(ctx, region, physical_resource_id).await
            }
            Self::MqBroker => delete_mq_broker(ctx, region, physical_resource_id).await,
            // And a configuration by its own, addressed by the id Amazon MQ minted for it.
            Self::MqConfiguration => {
                delete_mq_configuration(ctx, region, physical_resource_id).await
            }
            // The delete carries one member off the resource's own declaration
            // (`DeleteAutomatedBackups`), so it takes the record rather than the id — and
            // the final snapshot a `Snapshot` deletion policy asks for is a member of that
            // same call.
            Self::RdsDbInstance => {
                delete_db_instance(ctx, region, resource, final_snapshot).await
            }
            // The final snapshot a `Snapshot` deletion policy asks for is a member of the
            // delete itself, and the delete carries one member off the resource's own
            // declaration (`DeleteAutomatedBackups`), so the arm takes the record.
            Self::RdsDbCluster => {
                Box::pin(delete_db_cluster(ctx, region, resource, final_snapshot)).await
            }
            // The final snapshot a `Snapshot` deletion policy asks for is a member of the
            // delete itself, so the arm takes it beside the cluster's identifier.
            Self::ElastiCacheCacheCluster => {
                Box::pin(delete_cache_cluster(
                    ctx,
                    region,
                    physical_resource_id,
                    final_snapshot,
                ))
                .await
            }
            // The serverless cache's own final snapshot is the `FinalSnapshotName` the
            // declaration states or the one a `Snapshot` deletion policy asks for, so the arm
            // takes the whole record beside that identifier.
            Self::ElastiCacheServerlessCache => {
                Box::pin(delete_serverless_cache(ctx, region, resource, final_snapshot)).await
            }
            // The final snapshot a `Snapshot` deletion policy asks for is a member of the
            // delete itself here too, so the arm takes it beside the group's identifier.
            Self::ElastiCacheReplicationGroup => {
                Box::pin(delete_replication_group(
                    ctx,
                    region,
                    physical_resource_id,
                    final_snapshot,
                ))
                .await
            }
            // A subnet group is addressed by its name, which is this resource's physical id.
            Self::ElastiCacheSubnetGroup => {
                Box::pin(delete_cache_subnet_group(ctx, region, physical_resource_id)).await
            }
            Self::RedshiftCluster => {
                delete_redshift_cluster(ctx, region, physical_resource_id, final_snapshot)
                    .await
            }
            Self::RedshiftClusterParameterGroup => {
                delete_cluster_parameter_group(ctx, region, physical_resource_id).await
            }
            Self::RedshiftClusterSubnetGroup => {
                delete_cluster_subnet_group(ctx, region, physical_resource_id).await
            }
            Self::RedshiftSnapshotCopyGrant => {
                delete_snapshot_copy_grant(ctx, region, physical_resource_id).await
            }
            Self::RedshiftEventSubscription => {
                delete_event_subscription(ctx, region, physical_resource_id).await
            }
            // A snapshot schedule, a scheduled action and a manual snapshot are each addressed
            // by the identifier they were created under, which is this resource's physical id;
            // a usage limit by the id Amazon Redshift minted for it, which is the same thing.
            Self::RedshiftSnapshotSchedule => {
                delete_snapshot_schedule(ctx, region, physical_resource_id).await
            }
            Self::RedshiftUsageLimit => {
                delete_usage_limit(ctx, region, physical_resource_id).await
            }
            Self::RedshiftScheduledAction => {
                delete_redshift_scheduled_action(ctx, region, physical_resource_id).await
            }
            Self::RedshiftSnapshot => {
                Box::pin(delete_cluster_snapshot(ctx, region, physical_resource_id)).await
            }
            Self::RdsDbSubnetGroup => {
                delete_db_subnet_group(ctx, region, physical_resource_id, RDS_SDK_SERVICE).await
            }
            Self::RdsOptionGroup => {
                rds_option_groups::delete_option_group(ctx, region, physical_resource_id).await
            }
            Self::RdsEventSubscription => {
                rds_event_subscriptions::delete_subscription(
                    ctx,
                    region,
                    physical_resource_id,
                    RDS_SDK_SERVICE,
                )
                .await
            }
            Self::RdsDbParameterGroup => {
                delete_parameter_group(
                    ctx,
                    region,
                    physical_resource_id,
                    DB_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            Self::RdsDbClusterParameterGroup => {
                delete_parameter_group(
                    ctx,
                    region,
                    physical_resource_id,
                    DB_CLUSTER_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            // Either snapshot type is addressed by the identifier it was taken under, which
            // is this resource's physical id.
            Self::RdsDbSnapshot => {
                rds_snapshots::delete_snapshot(
                    ctx,
                    region,
                    physical_resource_id,
                    rds_snapshots::DB_SNAPSHOT_CALLS,
                )
                .await
            }
            Self::RdsClusterSnapshot => {
                rds_snapshots::delete_snapshot(
                    ctx,
                    region,
                    physical_resource_id,
                    rds_snapshots::DB_CLUSTER_SNAPSHOT_CALLS,
                )
                .await
            }
            // The endpoint is addressed by the identifier it was created under, which is this
            // resource's physical id.
            Self::RdsDbClusterEndpoint => {
                rds_cluster_endpoints::delete_cluster_endpoint(ctx, region, physical_resource_id)
                    .await
            }
            // The global database is addressed by the identifier it was created under, which
            // is this resource's physical id.
            Self::RdsGlobalCluster => {
                rds_global_clusters::delete_global_cluster(
                    ctx,
                    region,
                    physical_resource_id,
                    RDS_SDK_SERVICE,
                )
                .await
            }
            // Each Amazon Neptune relational resource is addressed by the name or identifier
            // it was created under, which is this resource's physical id. The CLUSTER's delete
            // is the Amazon RDS arm, which carries what becomes of the data: the final
            // snapshot a `Snapshot` deletion policy asks for, or the skip that policy's
            // absence means.
            Self::NeptuneDbCluster => {
                Box::pin(delete_db_cluster(ctx, region, resource, final_snapshot)).await
            }
            // The INSTANCE's delete is that same front door's arm, which carries what becomes
            // of the data the same way — and removing the instance is what takes it out of the
            // cluster's own member list.
            Self::NeptuneDbInstance => {
                delete_db_instance(ctx, region, resource, final_snapshot).await
            }
            Self::NeptuneDbParameterGroup => {
                delete_parameter_group(
                    ctx,
                    region,
                    physical_resource_id,
                    neptune_relational::NEPTUNE_DB_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            Self::NeptuneDbClusterParameterGroup => {
                delete_parameter_group(
                    ctx,
                    region,
                    physical_resource_id,
                    neptune_relational::NEPTUNE_DB_CLUSTER_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            Self::NeptuneDbSubnetGroup => {
                delete_db_subnet_group(
                    ctx,
                    region,
                    physical_resource_id,
                    neptune_relational::NEPTUNE_SDK_SERVICE,
                )
                .await
            }
            Self::NeptuneGlobalCluster => {
                rds_global_clusters::delete_global_cluster(
                    ctx,
                    region,
                    physical_resource_id,
                    neptune_relational::NEPTUNE_SDK_SERVICE,
                )
                .await
            }
            // The subscription is addressed by the name it was created under, which is this
            // resource's physical id, through the arm of the type of the same document
            // ([`rds_event_subscriptions`]).
            Self::NeptuneEventSubscription => {
                rds_event_subscriptions::delete_subscription(
                    ctx,
                    region,
                    physical_resource_id,
                    neptune_relational::NEPTUNE_SDK_SERVICE,
                )
                .await
            }
            // Each Amazon DocumentDB resource is addressed by the identifier or name it was
            // created under, which is this resource's physical id, through the same front
            // door its create rode ([`docdb_resources`]). The cluster's and the instance's
            // deletes are the Amazon RDS arms, which carry what becomes of the data: the
            // final snapshot a `Snapshot` deletion policy asks for, or the skip that policy's
            // absence means.
            Self::DocdbDbCluster => {
                Box::pin(delete_db_cluster(ctx, region, resource, final_snapshot)).await
            }
            Self::DocdbDbInstance => {
                delete_db_instance(ctx, region, resource, final_snapshot).await
            }
            Self::DocdbDbSubnetGroup => {
                delete_db_subnet_group(
                    ctx,
                    region,
                    physical_resource_id,
                    docdb_resources::DOCDB_SDK_SERVICE,
                )
                .await
            }
            Self::DocdbDbClusterParameterGroup => {
                delete_parameter_group(
                    ctx,
                    region,
                    physical_resource_id,
                    docdb_resources::DOCDB_DB_CLUSTER_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            // The subscription is addressed by the name it was created under, and the global
            // cluster by the identifier it was created under — each this resource's physical id
            // — through the arms of the types of the same documents
            // ([`rds_event_subscriptions`], [`rds_global_clusters`]).
            Self::DocdbEventSubscription => {
                rds_event_subscriptions::delete_subscription(
                    ctx,
                    region,
                    physical_resource_id,
                    docdb_resources::DOCDB_SDK_SERVICE,
                )
                .await
            }
            Self::DocdbGlobalCluster => {
                rds_global_clusters::delete_global_cluster(
                    ctx,
                    region,
                    physical_resource_id,
                    docdb_resources::DOCDB_SDK_SERVICE,
                )
                .await
            }
            // The proxy is addressed by the name it was created under, which is this
            // resource's physical id.
            Self::RdsDbProxy => delete_db_proxy(ctx, region, physical_resource_id).await,
            // A registration is addressed by the PROXY and the target group that hold it,
            // and only the resource's own declaration carries either, so the delete takes
            // the record rather than its id — which is the group's ARN.
            Self::RdsDbProxyTargetGroup => {
                delete_db_proxy_target_group(ctx, region, resource).await
            }
            // A rule still carrying targets cannot be deleted, and only the rule's own
            // record says which bus it is on, so the delete takes the record.
            Self::EventsRule => delete_rule(ctx, region, resource).await,
            // A bus is addressed by the name it was created under, which is this resource's
            // physical id.
            Self::EventsEventBus => {
                event_buses::delete_event_bus(ctx, region, physical_resource_id).await
            }
            // A grant is addressed by the bus AND the statement id that identify it, and only
            // the resource's own declaration carries either, so the delete takes the record.
            Self::EventsEventBusPolicy => {
                event_buses::remove_event_bus_policy(ctx, region, resource).await
            }
            // An archive, a connection, an api destination and a global endpoint are each
            // addressed by the name they were created under, which is that resource's physical
            // id.
            Self::EventsArchive => {
                event_buses::delete_archive(ctx, region, physical_resource_id).await
            }
            Self::EventsConnection => {
                event_connections::delete_connection(ctx, region, physical_resource_id).await
            }
            Self::EventsApiDestination => {
                event_connections::delete_api_destination(ctx, region, physical_resource_id).await
            }
            Self::EventsEndpoint => {
                event_endpoints::delete_endpoint(ctx, region, physical_resource_id).await
            }
            Self::SsmParameter => delete_parameter(ctx, region, physical_resource_id).await,
            Self::SsmAssociation => {
                delete_ssm_association(ctx, region, physical_resource_id).await
            }
            // A window is addressed by the id Systems Manager minted for it, which is this
            // resource's physical id; a TARGET is addressed by that window AND its own minted
            // id, and only the resource's own record carries both, so that delete takes the
            // record.
            Self::SsmMaintenanceWindow => {
                delete_ssm_maintenance_window(ctx, region, physical_resource_id).await
            }
            Self::SsmMaintenanceWindowTarget => {
                delete_ssm_maintenance_window_target(ctx, region, resource).await
            }
            // A TASK is addressed the same way its sibling target is: by the window it belongs
            // to and the id the register minted for it, both of which only the record carries.
            Self::SsmMaintenanceWindowTask => {
                delete_ssm_maintenance_window_task(ctx, region, resource).await
            }
            // An OpsItem is removed by the id inside the identifier the stack published, which
            // `DeleteOpsItem` takes ([`ssm_ops_items`]).
            Self::SsmOpsItem => {
                ssm_ops_items::delete_ssm_ops_item(ctx, region, physical_resource_id).await
            }
            // A resource policy is addressed by the resource it is on, the id the put minted
            // and the hash of the version in force; only the record carries the first two, so
            // that delete takes the record.
            Self::SsmResourcePolicy => {
                ssm_resource_policies::delete_ssm_resource_policy(ctx, region, resource).await
            }
            // Deleting a service setting is putting the service team's own default back
            // (`ResetServiceSetting`), addressed by the setting id, which is this resource's
            // physical id.
            Self::SsmServiceSetting => {
                ssm_service_settings::delete_ssm_service_setting(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            // A document is addressed by its name, which is this resource's physical id.
            Self::SsmDocument => delete_ssm_document(ctx, region, physical_resource_id).await,
            // Deleting a zonal autoshift configuration withdraws the authorization the stack
            // granted and takes the practice run configuration it created away, addressed by
            // the managed resource the declaration named — which only the record carries.
            Self::ArcZonalShiftZonalAutoshiftConfiguration => {
                arc_zonal_shift::delete_zonal_autoshift_configuration(ctx, region, resource).await
            }
            // Deleting the account's notification setting is putting the un-opted-in value
            // back: the call takes no identifier, because the account holds one setting.
            Self::ArcZonalShiftAutoshiftObserverNotificationStatus => {
                arc_zonal_shift::delete_autoshift_observer_notification_status(ctx, region).await
            }
            // A Region switch plan is removed by the ARN it was created under, which
            // `DeletePlan` takes and which is this resource's physical id.
            Self::ArcRegionSwitchPlan => {
                arc_region_switch_plans::delete_arc_region_switch_plan(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            // A connection and a host are each removed by the ARN AWS CodeConnections minted
            // for it, which that service's own delete takes and which is this resource's
            // physical id.
            Self::CodeConnectionsConnection => {
                codeconnections_resources::delete_codeconnections_connection(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            Self::CodeConnectionsHost => {
                codeconnections_resources::delete_codeconnections_host(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            // ...and the connection of the EARLIER endpoint of that API by the ARN that endpoint
            // minted for it, which its own delete takes.
            Self::CodeStarConnectionsConnection => {
                codestarconnections_resources::delete_codestarconnections_connection(
                    ctx,
                    region,
                    physical_resource_id,
                )
                .await
            }
            // A scaling plan is removed by the NAME it was created under together with the
            // VERSION AWS Auto Scaling assigned it, which `DeleteScalingPlan` takes: the name is
            // the segment the resource's identity carries and the version only the record does, so
            // the delete takes the record.
            Self::AutoScalingPlansScalingPlan => {
                autoscaling_plans::delete_autoscaling_plans_scaling_plan(ctx, region, resource)
                    .await
            }
            Self::StepFunctionsActivity => {
                delete_activity(ctx, region, physical_resource_id).await
            }
            Self::SchedulerScheduleGroup => {
                delete_schedule_group(ctx, region, physical_resource_id).await
            }
            // A resource group is addressed by its name, which is this resource's physical id.
            Self::ResourceGroupsGroup => {
                delete_resource_group(ctx, region, physical_resource_id).await
            }
            // An application is addressed by the resource group it monitors, which its own
            // declaration carries rather than the ARN that is this resource's physical id.
            Self::ApplicationInsightsApplication => {
                delete_application(ctx, region, resource).await
            }
            // A schedule is addressed by its name AND the group that holds it, which only
            // the resource's own record carries, so the delete takes the record.
            Self::SchedulerSchedule => delete_schedule(ctx, region, resource).await,
            // A pipe is addressed by its name alone, which is this resource's physical id.
            Self::PipesPipe => {
                event_pipes::delete_pipe(ctx, region, physical_resource_id).await
            }
            // The delete addresses the group by the PAIR that identifies it, and the pool
            // half of that pair is on the resource's own declaration.
            Self::CognitoUserPoolGroup => delete_group(ctx, region, resource).await,
            // None of the four CONFIGURATION types has a delete of its own: what each created
            // is a record Amazon Cognito keeps about resources that already exist, so its
            // deletion is the call that puts the level back where a pool no stack ever
            // configured stands. A membership, a branding style and a set of terms documents do
            // have one, each addressed by the values that identify the resource
            // ([`cognito_user_pool_bindings`]).
            Self::CognitoLogDeliveryConfiguration => {
                cognito_user_pool_bindings::delete_log_delivery_configuration(
                    ctx, region, resource,
                )
                .await
            }
            Self::CognitoUserPoolRiskConfigurationAttachment => {
                cognito_user_pool_bindings::delete_risk_configuration_attachment(
                    ctx, region, resource,
                )
                .await
            }
            Self::CognitoUserPoolUICustomizationAttachment => {
                cognito_user_pool_bindings::delete_ui_customization_attachment(
                    ctx, region, resource,
                )
                .await
            }
            Self::CognitoUserPoolUserToGroupAttachment => {
                cognito_user_pool_bindings::delete_user_to_group_attachment(ctx, region, resource)
                    .await
            }
            Self::CognitoManagedLoginBranding => {
                cognito_user_pool_bindings::delete_managed_login_branding(ctx, region, resource)
                    .await
            }
            Self::CognitoTerms => {
                cognito_user_pool_bindings::delete_terms(ctx, region, resource).await
            }
            Self::AcmAcmeEndpoint => delete_acme_endpoint(ctx, region, physical_resource_id).await,
            // A binding is deleted by the ARN ACM minted for it, which is this resource's
            // physical id.
            Self::AcmAcmeExternalAccountBinding => {
                delete_acme_external_account_binding(ctx, region, physical_resource_id).await
            }
            // ...and so is a domain validation: `DeleteAcmeDomainValidation` takes that ARN and
            // nothing else.
            Self::AcmAcmeDomainValidation => {
                delete_acme_domain_validation(ctx, region, physical_resource_id).await
            }
            // The delete withdraws the validation records this provider published into the
            // hosted zones the declaration named before it deletes the certificate, so it
            // takes the whole record rather than the ARN alone.
            Self::AcmCertificate => delete_certificate(ctx, region, resource).await,
            Self::AcmPcaCertificateAuthority => {
                delete_certificate_authority(ctx, region, physical_resource_id).await
            }
            // Amazon Web Services Private CA publishes no call that un-issues a
            // certificate one of its CAs signed, so removing the resource that asked for
            // it removes the stack's record of it and nothing else.
            Self::AcmPcaCertificate => Ok(()),
            // An activation is not a resource of that service's own: what it DID was put
            // the CA's certificate into it and leave it able to issue. Removing it
            // withdraws that, which is `UpdateCertificateAuthority` putting the CA back in
            // `DISABLED` — the status a CA that holds a certificate but may not use it is
            // in, and the one the CA's own resource can then be deleted from.
            Self::AcmPcaCertificateAuthorityActivation => {
                deactivate_certificate_authority(ctx, region, physical_resource_id).await
            }
            // A grant is revoked by the CA-and-principal pair that identifies it, both
            // halves of which are on the resource's own declaration.
            Self::AcmPcaPermission => revoke_ca_permission(ctx, region, resource).await,
            Self::Route53ResolverEndpoint => {
                delete_resolver_endpoint(ctx, region, physical_resource_id).await
            }
            Self::Route53ResolverRule => {
                delete_resolver_rule(ctx, region, physical_resource_id).await
            }
            // The disassociate addresses the association by the PAIR that identifies it,
            // which only the resource's own record carries.
            Self::Route53ResolverRuleAssociation => {
                disassociate_resolver_rule(ctx, region, resource).await
            }
            Self::Route53ResolverFirewallDomainList => {
                delete_firewall_domain_list(ctx, region, physical_resource_id).await
            }
            Self::Route53ResolverFirewallRuleGroup => {
                delete_firewall_rule_group(ctx, region, physical_resource_id).await
            }
            // The disassociate addresses the association by the id Route 53 Resolver minted
            // for it, which is this resource's physical id.
            Self::Route53ResolverFirewallRuleGroupAssociation => {
                disassociate_firewall_rule_group(ctx, region, physical_resource_id).await
            }
            Self::Route53ResolverQueryLoggingConfig => {
                delete_resolver_query_logging_config(ctx, region, physical_resource_id).await
            }
            // The disassociate addresses the association by the configuration-and-VPC PAIR
            // that identifies it, which only the resource's own record carries.
            Self::Route53ResolverQueryLoggingConfigAssociation => {
                disassociate_resolver_query_logging_config(ctx, region, resource).await
            }
            // A VPC keeps its behaviour configuration whatever the stack does, so what the
            // deletion undoes is the MOVE the resource made: the setting goes back to the
            // default, read off the VPC the resource's own record names.
            Self::Route53ResolverConfig => revert_resolver_config(ctx, region, resource).await,
            Self::Route53ResolverDnssecConfig => {
                revert_resolver_dnssec_config(ctx, region, resource).await
            }
            Self::Route53ResolverOutpostResolver => {
                delete_outpost_resolver(ctx, region, physical_resource_id).await
            }
            Self::Route53HostedZone => {
                delete_hosted_zone(ctx, region, physical_resource_id).await
            }
            // Route 53 removes a record set by its own values, which only the resource's
            // own record carries — as is the zone its declaration names.
            Self::Route53RecordSet => delete_record_set(ctx, region, resource).await,
            // The same batch that created the group's record sets, removing them.
            Self::Route53RecordSetGroup => delete_record_set_group(ctx, region, resource).await,
            Self::Route53HealthCheck => {
                delete_health_check(ctx, region, physical_resource_id).await
            }
            // Each of the three is addressed by the identifier Route 53 minted for it, which
            // is this resource's physical id.
            Self::Route53CidrCollection => {
                delete_cidr_collection(ctx, region, physical_resource_id).await
            }
            Self::Route53DelegationSet => {
                delete_delegation_set(ctx, region, physical_resource_id).await
            }
            Self::Route53TrafficPolicy => {
                delete_traffic_policy(ctx, region, physical_resource_id).await
            }
            Self::ElasticBeanstalkApplication => {
                delete_eb_application(ctx, region, physical_resource_id).await
            }
            // An application version is keyed by the PAIR that identifies it, and the
            // application half of that pair is on the resource's own declaration.
            Self::ElasticBeanstalkApplicationVersion => {
                delete_eb_application_version(ctx, region, resource).await
            }
            // A saved configuration is keyed by the PAIR that identifies it, and the
            // application half of that pair is on the resource's own declaration.
            Self::ElasticBeanstalkConfigurationTemplate => {
                delete_eb_configuration_template(ctx, region, resource).await
            }
            Self::ElasticBeanstalkEnvironment => {
                terminate_eb_environment(ctx, region, physical_resource_id).await
            }
            // The server is addressed by the `ServerId` Transfer Family assigned it,
            // which this type's `ServerId` attribute carries — its physical id is the
            // server's ARN.
            Self::TransferServer => delete_transfer_server(ctx, region, resource).await,
            // Each of the four resources beside it is addressed by the identifier Transfer
            // Family assigned, which is this resource's physical id.
            Self::TransferResource(resource_kind) => {
                transfer_resources::delete(ctx, region, resource_kind, physical_resource_id).await
            }
            Self::CodeDeployApplication => {
                delete_codedeploy_application(ctx, region, physical_resource_id).await
            }
            // The delete addresses the group by the PAIR that identifies it, and the
            // application half of that pair is on the resource's own declaration.
            Self::CodeDeployDeploymentGroup => {
                delete_codedeploy_deployment_group(ctx, region, resource).await
            }
            Self::CodeDeployDeploymentConfig => {
                delete_codedeploy_deployment_config(ctx, region, physical_resource_id).await
            }
            Self::BatchComputeEnvironment => {
                delete_batch_compute_environment(ctx, region, physical_resource_id).await
            }
            Self::BatchJobQueue => {
                delete_batch_job_queue(ctx, region, physical_resource_id).await
            }
            Self::BatchJobDefinition => {
                delete_batch_job_definition(ctx, region, physical_resource_id).await
            }
            Self::BatchServiceEnvironment => {
                delete_batch_service_environment(ctx, region, physical_resource_id).await
            }
            // The policy is addressed by its own ARN, and the share by the ARN AWS Batch
            // composed under its queue — each this resource's physical id.
            Self::BatchSchedulingPolicy => {
                delete_batch_scheduling_policy(ctx, region, physical_resource_id).await
            }
            Self::BatchQuotaShare => {
                delete_batch_quota_share(ctx, region, physical_resource_id).await
            }
            // The consumable resource is addressed by the ARN AWS Batch holds it under,
            // which is this resource's physical id too.
            Self::BatchConsumableResource => {
                delete_batch_consumable_resource(ctx, region, physical_resource_id).await
            }
            // The delete addresses the entry by the PAIR Amazon EKS keys one by, both
            // halves of which are on the resource's own declaration.
            Self::EksAccessEntry => delete_access_entry(ctx, region, resource).await,
            Self::EksCluster => delete_eks_cluster(ctx, region, physical_resource_id).await,
            // Each addressed by the cluster that holds it and its own name, the cluster half
            // of which is on the resource's own declaration.
            Self::EksAddon => delete_eks_addon(ctx, region, resource).await,
            Self::EksNodegroup => delete_eks_nodegroup(ctx, region, resource).await,
            // The delete addresses the association by the cluster that holds it and the id
            // Amazon EKS assigned it, both of which are on the resource's own record.
            Self::EksPodIdentityAssociation => {
                delete_pod_identity_association(ctx, region, resource).await
            }
            // The disassociation addresses the configuration by the cluster it is on and the
            // `{type, name}` pair that identifies it, both of which are on the resource's own
            // declaration.
            Self::EksIdentityProviderConfig => {
                delete_eks_identity_provider_config(ctx, region, resource).await
            }
            // Each addressed by the cluster that holds it and its own identity — the
            // capability's name, or the id Amazon EKS minted for the certificate authority —
            // the cluster half of which is on the resource's own declaration.
            Self::EksCapability => delete_eks_capability(ctx, region, resource).await,
            Self::EksCertificateAuthority => {
                delete_eks_certificate_authority(ctx, region, resource).await
            }
            Self::ApiGatewayDomainName => {
                delete_apigateway_domain_name(ctx, region, physical_resource_id).await
            }
            // The delete addresses the mapping by the PAIR API Gateway keys one by — the
            // domain name and the base path — both of which are on the resource's own
            // declaration.
            Self::ApiGatewayBasePathMapping => {
                delete_apigateway_base_path_mapping(ctx, region, resource).await
            }
            Self::ApiGatewayV2Api => {
                delete_apigatewayv2_api(ctx, region, physical_resource_id).await
            }
            Self::ApiGatewayV2DomainName => {
                delete_apigatewayv2_domain_name(ctx, region, physical_resource_id).await
            }
            // The delete addresses the mapping by the PAIR API Gateway v2 keys one by, and
            // the domain half of that pair is on the resource's own declaration.
            Self::ApiGatewayV2ApiMapping => {
                delete_apigatewayv2_api_mapping(ctx, region, resource).await
            }
            // Each addressed by the api that holds it and its own identifier, both of
            // which the resource's record carries.
            Self::ApiGatewayV2Integration => {
                delete_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_INTEGRATION_CHILD)
                    .await
            }
            Self::ApiGatewayV2Route => {
                delete_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_ROUTE_CHILD).await
            }
            Self::ApiGatewayV2Stage => {
                delete_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_STAGE_CHILD).await
            }
            Self::ApiGatewayV2Deployment => {
                delete_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_DEPLOYMENT_CHILD)
                    .await
            }
            Self::ApiGatewayV2Authorizer => {
                delete_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_AUTHORIZER_CHILD)
                    .await
            }
            // Each addressed by the api, the parent that holds it and its own identifier,
            // every one of which the resource's record carries.
            Self::ApiGatewayV2IntegrationResponse => {
                delete_apigatewayv2_child(
                    ctx,
                    region,
                    resource,
                    &APIGATEWAYV2_INTEGRATION_RESPONSE_CHILD,
                )
                .await
            }
            Self::ApiGatewayV2RouteResponse => {
                delete_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_ROUTE_RESPONSE_CHILD)
                    .await
            }
            Self::ApiGatewayV2Model => {
                delete_apigatewayv2_child(ctx, region, resource, &APIGATEWAYV2_MODEL_CHILD).await
            }
            // The delete addresses the rule by the ARN API Gateway v2 minted for it, which is
            // this resource's physical id and carries both of the labels that delete takes:
            // the custom domain name the rule lives on and the rule's own id.
            Self::ApiGatewayV2RoutingRule => {
                delete_apigatewayv2_routing_rule(ctx, region, resource).await
            }
            // A link is addressed by the id API Gateway v2 minted for it, which is this
            // resource's physical id and the one label that delete takes.
            Self::ApiGatewayV2VpcLink => {
                delete_apigatewayv2_vpc_link(ctx, region, physical_resource_id).await
            }
            // A product is addressed by the id inside the ARN API Gateway v2 built for it,
            // which is this resource's physical id and what its `Ref` returns.
            Self::ApiGatewayV2PortalProduct => {
                delete_apigatewayv2_portal_product(ctx, region, resource).await
            }
            // The overrides are values written onto resources API Gateway v2 manages for the
            // api and that this resource never created, and that service publishes no call
            // that puts one back to its default — so removing the resource asks nothing of it
            // and the effect persists.
            Self::ApiGatewayV2ManagedOverrides => delete_apigatewayv2_managed_overrides(),
            Self::CodeCommitRepository => {
                delete_codecommit_repository(ctx, region, physical_resource_id).await
            }
            // Neither CodeArtifact type is addressed by its physical id: each type's `Ref`
            // is the resource's ARN, so the names its delete takes come off the resource's
            // own record ([`declared_name`], [`codeartifact_property`]).
            Self::CodeArtifactDomain => {
                delete_codeartifact_domain(ctx, region, &declared_name(resource)).await
            }
            Self::CodeArtifactRepository => {
                delete_codeartifact_repository(
                    ctx,
                    region,
                    &codeartifact_property(resource, CODEARTIFACT_DOMAIN_PROPERTY),
                    &codeartifact_property(resource, CODEARTIFACT_DOMAIN_OWNER_PROPERTY),
                    &declared_name(resource),
                )
                .await
            }
            // A package group is addressed by the domain and the PATTERN that identifies it,
            // neither of which is its physical id (that is the ARN CodeArtifact minted), so
            // both come off the resource's own record too.
            Self::CodeArtifactPackageGroup => {
                delete_declared_codeartifact_package_group(ctx, region, resource).await
            }
            // The delete addresses the group by the ARN CodeBuild keyed it by, which the
            // resource's own record carries.
            Self::CodeBuildReportGroup => {
                delete_codebuild_report_group(ctx, region, resource).await
            }
            // A project is addressed by the NAME it was created under, which is this
            // resource's physical id.
            Self::CodeBuildProject => {
                delete_codebuild_project(ctx, region, physical_resource_id).await
            }
            // A fleet is addressed by the ARN CodeBuild keyed it by, which this resource's
            // own record carries as its physical id.
            Self::CodeBuildFleet => delete_codebuild_fleet(ctx, region, resource).await,
            // An identity is addressed by its own TEXT, which is this resource's physical id.
            Self::SesEmailIdentity => {
                delete_ses_email_identity(ctx, region, physical_resource_id).await
            }
            Self::SesReceiptRuleSet => {
                delete_ses_receipt_rule_set(ctx, region, physical_resource_id).await
            }
            // A rule is addressed by its own name AND the set that holds it, and only the
            // resource's own declaration carries that set.
            Self::SesReceiptRule => delete_ses_receipt_rule(ctx, region, resource).await,
            Self::BackupVault => {
                delete_backup_vault(ctx, region, physical_resource_id).await
            }
            Self::BackupPlan => delete_backup_plan(ctx, region, physical_resource_id).await,
            // The delete addresses the selection by the PAIR AWS Backup keys one by, and
            // the plan half of that pair is on the resource's own declaration.
            Self::BackupSelection => delete_backup_selection(ctx, region, resource).await,
            // Each of the other five AWS Backup resources is addressed by the handle it was
            // created under: a name for four of them, the plan-and-selection pair for a
            // restore testing selection, and — for a report plan, whose physical id is the ARN
            // that service minted — the name its declaration states
            // ([`backup_resources::delete_backup_resource`]).
            Self::BackupResource(resource_kind) => {
                delete_backup_resource(ctx, region, resource_kind, resource).await
            }
            // A legal hold is RELEASED rather than deleted: `CancelLegalHold` is the one call
            // that undoes its create, and the cancelled hold's record is kept, so AWS Backup
            // still reports the hold a deleted stack leaves behind
            // ([`backup_legal_holds::cancel_backup_legal_hold`]).
            Self::BackupLegalHold => cancel_backup_legal_hold(ctx, region, resource).await,
            // The delete addresses the guardrail by the identifier Amazon Bedrock keyed it
            // by, which is this resource's physical id.
            Self::BedrockGuardrail => {
                delete_bedrock_guardrail(ctx, region, physical_resource_id).await
            }
            // The delete addresses the knowledge base by the id Amazon Bedrock Agent minted
            // for it, which is this resource's physical id.
            Self::BedrockKnowledgeBase => {
                delete_bedrock_knowledge_base(ctx, region, physical_resource_id).await
            }
            // Removed by the same knowledge-base-and-data-source pair the create was answered
            // with, which is this resource's physical id.
            Self::BedrockDataSource => delete_bedrock_data_source(ctx, region, resource).await,
            // The delete addresses the flow by the ARN Amazon Bedrock Agent minted for it,
            // which is this resource's physical id.
            Self::BedrockFlow => delete_bedrock_flow(ctx, region, physical_resource_id).await,
            // The delete addresses the prompt by the ARN Amazon Bedrock Agent minted for it,
            // which is this resource's physical id; a cut VERSION by the prompt and the number
            // the qualified ARN that is its own physical id carries. A flow VERSION is removed by
            // the flow and the number its physical id joins, and an ALIAS by the flow and the
            // alias id its own ARN carries. All four are BOXED like the arms above, so the future
            // of one arm stays off the stack frame this one `match` shares with every other.
            Self::BedrockPrompt => {
                Box::pin(delete_bedrock_prompt(ctx, region, physical_resource_id)).await
            }
            Self::BedrockPromptVersion => {
                Box::pin(delete_bedrock_prompt_version(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::BedrockFlowVersion => {
                Box::pin(delete_bedrock_flow_version(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::BedrockFlowAlias => {
                Box::pin(delete_bedrock_flow_alias(ctx, region, physical_resource_id)).await
            }
            // The delete addresses the retrieval instruction by the id Amazon Bedrock Agent
            // minted for it, which is this resource's physical id. Boxed for the reason the
            // arms above are.
            Self::BedrockRetrievalInstruction => {
                Box::pin(delete_bedrock_retrieval_instruction(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // The delete addresses the session by the ARN the Bedrock Agent runtime minted for
            // it, which is this resource's physical id.
            Self::BedrockSession => {
                delete_bedrock_session(ctx, region, physical_resource_id).await
            }
            // The delete addresses the inference profile by the ARN Amazon Bedrock minted for
            // it, which is this resource's physical id.
            Self::BedrockApplicationInferenceProfile => {
                delete_bedrock_inference_profile(ctx, region, physical_resource_id).await
            }
            // Each of the rest of Amazon Bedrock's own control-plane estate is removed by the
            // identity it was created under: the guardrail and the number its physical id
            // joins, the `configId` the put minted, the policy ARN with or without the number
            // of a cut, the router's ARN, or the ARN of the resource a policy is attached to.
            Self::BedrockControlPlaneResource(resource_kind) => {
                delete_bedrock_control_plane_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                )
                .await
            }
            Self::BedrockAgentCoreWorkloadIdentity => {
                delete_workload_identity(ctx, region, physical_resource_id).await
            }
            // Each delete addresses the resource by the identifier that control plane minted
            // for it, which is this resource's physical id — a gateway target by the gateway
            // and the target id that id joins.
            Self::BedrockAgentCoreRuntime => {
                delete_agentcore_runtime(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreMemory => {
                delete_agentcore_memory(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreGateway => {
                delete_agentcore_gateway(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreGatewayTarget => {
                delete_agentcore_gateway_target(ctx, region, physical_resource_id).await
            }
            Self::BedrockAgentCoreSandbox(sandbox) => {
                delete_agentcore_sandbox(ctx, region, sandbox, physical_resource_id).await
            }
            // Each of the rest of that estate is removed by the identity it was created
            // under: the identifier that control plane minted, the name it was created under,
            // the ARN the document is attached to, or the pair of a parent resource and the
            // resource's own identifier — all of which this resource's physical id carries.
            Self::BedrockAgentCoreEstate(resource_kind) => {
                delete_agentcore_estate_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                )
                .await
            }
            // The delete addresses the alarm by the name it was created under, which is this
            // resource's physical id.
            Self::CloudWatchAlarm => {
                delete_metric_alarm(ctx, region, physical_resource_id).await
            }
            // The same delete, addressing the composite alarm by the name it was created
            // under, which is this resource's physical id.
            Self::CloudWatchCompositeAlarm => {
                delete_composite_alarm(ctx, region, physical_resource_id).await
            }
            // The delete addresses the service by its own name inside the cluster it runs
            // on, which is what the ARN that is this resource's physical id carries.
            Self::EcsService => Box::pin(delete_ecs_service(ctx, region, resource)).await,
            // The delete addresses the spending limit by the ARN Amazon Braket minted for
            // it, which is this resource's physical id.
            Self::BraketSpendingLimit => {
                delete_braket_spending_limit(ctx, region, physical_resource_id).await
            }
            // The delete addresses the application by the `ApplicationId` it was published
            // under, which is this resource's physical id.
            Self::ServerlessRepoApplication => {
                Box::pin(delete_serverlessrepo_application(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // Each Agent Registry delete addresses the resource by the identifiers the ARN that
            // is this resource's physical id carries: the registry's own id, and — for a record
            // — that registry's id beside the record's.
            Self::AgentRegistryRegistry => {
                Box::pin(delete_agent_registry(ctx, region, physical_resource_id)).await
            }
            Self::AgentRegistryRegistryRecord => {
                Box::pin(delete_agent_registry_record(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // Each DevOps Agent delete addresses the resource by what this resource's physical
            // id carries: the space's own id, the space and the association beneath it, or the
            // connection's name ([`devops_agent_resources`]).
            Self::DevOpsAgentAgentSpace => {
                Box::pin(delete_devops_agent_space(ctx, region, physical_resource_id)).await
            }
            Self::DevOpsAgentAssociation => {
                Box::pin(delete_devops_agent_association(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            Self::DevOpsAgentPrivateConnection => {
                Box::pin(delete_devops_agent_private_connection(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // Each delete addresses the resource by what this resource's physical id carries: the
            // workspace's own id, the workspace and the detector or the namespace beneath it, or —
            // for the policy — the workspace it is attached to ([`aps_resources`]). Boxed, as the
            // arms that reach a service through another of this emulator's own are.
            Self::ApsWorkspace => {
                Box::pin(delete_aps_workspace(ctx, region, physical_resource_id)).await
            }
            Self::ApsAnomalyDetector => {
                Box::pin(delete_aps_anomaly_detector(ctx, region, physical_resource_id)).await
            }
            Self::ApsResourcePolicy => {
                Box::pin(delete_aps_resource_policy(ctx, region, physical_resource_id)).await
            }
            Self::ApsRuleGroupsNamespace => {
                Box::pin(delete_aps_rule_groups_namespace(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // The delete addresses the budget by the name it was created under, and the
            // action by the pair AWS Budgets addresses one by — both this resource's
            // physical id.
            Self::BudgetsBudget => {
                delete_budgets_budget(ctx, region, physical_resource_id).await
            }
            Self::BudgetsAction => {
                delete_budgets_action(ctx, region, physical_resource_id).await
            }
            // The delete addresses the lexicon by the name it was stored under, which is this
            // resource's physical id and the one handle Amazon Polly addresses a lexicon by.
            Self::PollyLexicon => {
                delete_polly_lexicon(ctx, region, physical_resource_id).await
            }
            // Each delete addresses the resource by this resource's physical id: the name the
            // declaration resolved to, the identifier that service minted, or the ARN a
            // policy is attached to.
            Self::SmsVoiceResource(resource_kind) => {
                delete_sms_voice_resource(ctx, region, resource_kind, physical_resource_id).await
            }
            // Each delete addresses the AWS Resilience Hub resource by the identity the stack
            // published: the ARN that service minted, or the parent and the minted identifier a
            // child's pair carries. Boxed, as the arms that reach a service through another of
            // this emulator's own are.
            Self::ResilienceHubV2(resource_kind) => {
                Box::pin(delete_resiliencehubv2_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Each delete addresses the Amazon DataZone resource by the identity the stack
            // published: the `DomainId` that service minted, or the domain and the minted
            // identifier a held resource's pair carries. Boxed, as the arms that reach a
            // service through another of this emulator's own are.
            Self::DataZoneResource(resource_kind) => {
                Box::pin(delete_datazone_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Each delete addresses the Mail Manager resource by the identifier that service
            // minted for it, which is this resource's physical id. Boxed, as the arms that
            // reach a service through another of this emulator's own are.
            Self::MailManagerResource(resource_kind) => {
                Box::pin(delete_mail_manager_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Each delete addresses the Amazon SES v2 resource by the name it was created
            // under — this resource's physical id — with the whole record passed because an
            // event destination is addressed by the configuration set its declaration names
            // beside that name, and the account's VDM configuration is switched back off
            // rather than taken away. Boxed, as the arms that reach a service through another
            // of this emulator's own are.
            Self::SesV2Resource(resource_kind) => {
                Box::pin(delete_ses_v2_resource(ctx, region, resource_kind, resource)).await
            }
            // Each delete addresses the real-time resource by the ARN that service minted for
            // it, which is this resource's physical id. Boxed, as the arms that reach a
            // service through another of this emulator's own are.
            Self::IvsRealTimeResource(resource_kind) => {
                Box::pin(delete_ivs_realtime_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Each delete addresses the low-latency resource by the ARN that service minted for
            // it, which is this resource's physical id. Boxed, as the arms that reach a service
            // through another of this emulator's own are.
            Self::IvsResource(resource_kind) => {
                Box::pin(delete_ivs_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Each delete addresses the chat resource by the ARN that service minted for it,
            // which is this resource's physical id. Boxed, as the arms that reach a service
            // through another of this emulator's own are.
            Self::IvsChatResource(resource_kind) => {
                Box::pin(delete_ivschat_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // Each delete addresses the MediaPackage v2 resource by the HIERARCHY of names its
            // declaration carries, which is what every call of that service on one takes — a
            // policy included, since a policy is the document on a channel or on an endpoint
            // rather than a resource with an identifier of its own. Boxed, as the arms that
            // reach a service through another of this emulator's own are.
            Self::MediaPackageV2Resource(resource_kind) => {
                Box::pin(delete_mediapackagev2_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                ))
                .await
            }
            // The investigation group is removed by the ARN Amazon CloudWatch investigations
            // minted for it, which is this resource's physical id and the `identifier` that
            // delete takes.
            Self::AiOpsInvestigationGroup => {
                delete_investigation_group(ctx, region, physical_resource_id).await
            }
            // Each delete addresses the build or the script by the id Amazon GameLift Servers
            // minted for it, which is this resource's physical id.
            Self::GameLiftBuild => {
                Box::pin(delete_gamelift_build(ctx, region, physical_resource_id)).await
            }
            Self::GameLiftScript => {
                Box::pin(delete_gamelift_script(ctx, region, physical_resource_id)).await
            }
            // Each game-hosting resource is removed by the handle it was created under: the id
            // that service minted for an alias or a fleet, and the name the declaration gave a
            // custom location, a queue, a rule set or a matchmaking configuration.
            Self::GameLiftEstate(resource_kind) => Box::pin(delete_gamelift_estate_resource(
                ctx,
                region,
                resource_kind,
                physical_resource_id,
            ))
            .await,
            // A fleet, a stack and an image builder are each removed by the name their
            // declaration gave them — this resource's physical id — and an association by the
            // pair of names it IS, which is why the whole record travels here.
            Self::AppStreamResource(resource_kind) => Box::pin(delete_appstream_resource(
                ctx,
                region,
                resource_kind,
                resource,
            ))
            .await,
            // An app block and an application are removed by the name their declaration gave
            // them, and each of the other five by the values that identify it, so the whole
            // record travels here for every one of them.
            Self::AppStreamEstate(resource_kind) => Box::pin(delete_appstream_estate_resource(
                ctx,
                region,
                resource_kind,
                resource,
            ))
            .await,
            // The delete addresses the EC2 Image Builder resource by the ARN that service
            // minted for it, which is this resource's physical id and the identifier every
            // call of that service on it takes.
            Self::ImageBuilderResource(resource_kind) => {
                Box::pin(delete_imagebuilder_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // The delete addresses the endpoint by the `eice-…` id Amazon EC2 minted for it,
            // which is this resource's physical id.
            Self::Ec2InstanceConnectEndpoint => {
                Box::pin(delete_instance_connect_endpoint(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // The placement group is deleted by the NAME it was created under — "Ref returns the
            // name of the placement group" — which is this resource's physical id.
            Self::Ec2PlacementGroup => {
                Box::pin(delete_ec2_placement_group(ctx, region, physical_resource_id)).await
            }
            // The tag option is deleted by the id Service Catalog minted for it — this
            // resource's physical id — and each association by what it binds, which is why the
            // whole record travels to those two arms.
            Self::ServiceCatalogTagOptionResource(
                service_catalog_tag_options::Resource::TagOption,
            ) => Box::pin(delete_service_catalog_tag_option(
                ctx,
                region,
                physical_resource_id,
            ))
            .await,
            Self::ServiceCatalogTagOptionResource(
                service_catalog_tag_options::Resource::TagOptionAssociation,
            ) => Box::pin(disassociate_service_catalog_tag_option(ctx, region, resource)).await,
            Self::ServiceCatalogTagOptionResource(
                service_catalog_tag_options::Resource::PortfolioPrincipalAssociation,
            ) => Box::pin(disassociate_service_catalog_principal(ctx, region, resource)).await,
            // The delete addresses the data store by the `DatastoreId` HealthLake minted for
            // it, which is this resource's physical id, and the profile by the `ProfileId`
            // inside the ARN that is the profile resource's physical id.
            Self::HealthLakeFhirDatastore => {
                delete_fhir_datastore(ctx, region, physical_resource_id).await
            }
            Self::HealthLakeDataTransformationProfile => {
                delete_data_transformation_profile(ctx, region, physical_resource_id).await
            }
            // The delete addresses the data store by the `datastoreId` AWS HealthImaging
            // minted for it, which is this resource's physical id.
            Self::HealthImagingDatastore => {
                delete_health_imaging_datastore(ctx, region, physical_resource_id).await
            }
            // The delete addresses the manager by the `ManagerArn` Quick Setup minted for it,
            // which is this resource's physical id.
            Self::SsmQuickSetupConfigurationManager => {
                delete_configuration_manager(ctx, region, physical_resource_id).await
            }
            // Each delete addresses its resource by the identifier AWS Direct Connect minted
            // for it, which the ARN that is this resource's physical id carries.
            Self::DirectConnectGateway => {
                delete_direct_connect_gateway(ctx, region, physical_resource_id).await
            }
            Self::DirectConnectResiliencyGroup => {
                delete_resiliency_group(ctx, region, physical_resource_id).await
            }
            // The delete addresses the suite by the id AWS IoT Core Device Advisor drew for
            // it, which is this resource's physical id.
            Self::IotCoreDeviceAdvisorSuiteDefinition => {
                delete_suite_definition(ctx, region, physical_resource_id).await
            }
            // The delete addresses the asset model by the id IoT SiteWise drew for it, which is
            // this resource's physical id.
            Self::IotSiteWiseAssetModel => {
                delete_asset_model(ctx, region, physical_resource_id).await
            }
            // Each delete addresses its resource by the ARN that service minted for it, which
            // is this resource's physical id.
            Self::BcmDashboard => delete_bcm_dashboard(ctx, region, physical_resource_id).await,
            Self::BcmScheduledReport => {
                delete_bcm_scheduled_report(ctx, region, physical_resource_id).await
            }
            // The objective is deleted by the ARN it is addressed by, which is this resource's
            // physical id; the account's grouping configuration by the one call that takes it
            // away, which carries no identifier; and the instrumentation point by the identity
            // the stack holds for it — the four dimensions its declaration states and the
            // location hash that service computed.
            Self::ApplicationSignalsServiceLevelObjective => {
                delete_slo(ctx, region, physical_resource_id).await
            }
            Self::ApplicationSignalsGroupingConfiguration => {
                delete_grouping_configuration(ctx, region).await
            }
            Self::ApplicationSignalsInstrumentationConfig => {
                delete_instrumentation_config(ctx, region, resource).await
            }
            // The delete addresses the dataset by the ARN Clean Rooms ML minted for it.
            Self::CleanRoomsMlTrainingDataset => {
                delete_training_dataset(ctx, region, physical_resource_id).await
            }
            // Each delete addresses its resource by the identity its owning service minted,
            // which is this resource's physical id: a collaboration and a membership by the
            // uuid, either Clean Rooms ML resource by the ARN.
            Self::CleanRoomsCollaboration => {
                delete_collaboration(ctx, region, physical_resource_id).await
            }
            Self::CleanRoomsMembership => {
                delete_membership(ctx, region, physical_resource_id).await
            }
            Self::CleanRoomsMlConfiguredModelAlgorithm => {
                delete_configured_model_algorithm(ctx, region, physical_resource_id).await
            }
            Self::CleanRoomsMlConfiguredModelAlgorithmAssociation => {
                delete_association(ctx, region, physical_resource_id).await
            }
            // Each delete addresses its resource by the identity Clean Rooms minted: a
            // configured table by the uuid that is this resource's physical id, and each of the
            // three membership-scoped resources by the uuid and the membership that identity
            // joins.
            Self::CleanRoomsConfiguredTable => {
                cleanrooms_tables::delete_configured_table(ctx, region, physical_resource_id).await
            }
            Self::CleanRoomsConfiguredTableAssociation => {
                cleanrooms_tables::delete_association(ctx, region, resource).await
            }
            Self::CleanRoomsAnalysisTemplate => {
                cleanrooms_tables::delete_analysis_template(ctx, region, resource).await
            }
            Self::CleanRoomsPrivacyBudgetTemplate => {
                cleanrooms_tables::delete_privacy_budget_template(ctx, region, resource).await
            }
            // The delete addresses the cluster by the id CloudHSM minted for it, which is the id
            // inside the ARN that is this resource's physical id.
            Self::CloudHsmCluster => {
                delete_cloudhsm_cluster(ctx, region, physical_resource_id).await
            }
            // The delete addresses the entity by the id Amplify UI Builder minted for it,
            // which is this resource's physical id, inside the app environment its declaration
            // names.
            Self::AmplifyUiBuilderComponent => {
                delete_ui_entity(ctx, region, UiEntity::Component, resource).await
            }
            Self::AmplifyUiBuilderForm => {
                delete_ui_entity(ctx, region, UiEntity::Form, resource).await
            }
            Self::AmplifyUiBuilderTheme => {
                delete_ui_entity(ctx, region, UiEntity::Theme, resource).await
            }
            // The delete addresses the app by the id AWS Amplify minted for it, which is the
            // id inside the ARN that is this resource's physical id.
            Self::AmplifyApp => delete_amplify_app(ctx, region, resource).await,
            // The delete addresses the branch by the name it was created under, inside the app
            // the ARN that is this resource's physical id carries.
            Self::AmplifyBranch => delete_amplify_branch(ctx, region, resource).await,
            // The delete addresses the environment by the name Amazon MWAA keyed it by,
            // which is this resource's physical id.
            Self::MwaaEnvironment => {
                delete_mwaa_environment(ctx, region, physical_resource_id).await
            }
            // The delete addresses the directory by the id Directory Service minted for it,
            // which is this resource's physical id.
            Self::DirectoryServiceDirectory(_) => {
                delete_ds_directory(ctx, region, physical_resource_id).await
            }

            // A rule is addressed by its name or by the ARN X-Ray minted — "either name
            // or ARN, but not both" — and the ARN is this resource's physical id.
            Self::XraySamplingRule => delete_sampling_rule(ctx, region, resource).await,
            // A group is addressed by its name or by the ARN X-Ray minted, and the ARN is
            // this resource's physical id.
            Self::XrayGroup => delete_xray_group(ctx, region, resource).await,
            // A policy is addressed by the name it was stored under, which is this resource's
            // physical id.
            Self::XrayResourcePolicy => {
                delete_xray_resource_policy(ctx, region, physical_resource_id).await
            }
            // A canary is addressed by the name it was created under, which is this
            // resource's physical id, and is stopped first where that service still reports
            // it running.
            Self::SyntheticsCanary => delete_synthetics_canary(ctx, region, resource).await,
            // A group is addressed by its name, one of the three forms `GroupIdentifier`
            // takes, which is this resource's physical id.
            Self::SyntheticsGroup => delete_synthetics_group(ctx, region, resource).await,
            // A behavior graph is addressed by the ARN Amazon Detective drew for it, which is
            // this resource's physical id.
            Self::DetectiveGraph => {
                delete_detective_graph(ctx, region, physical_resource_id).await
            }
            // A licence endpoint is addressed by the id AWS Deadline Cloud minted for it, which
            // is this resource's physical id; a metered product by the PAIR its declaration
            // states, which is why the whole record travels to this arm. Boxed, as the arms that
            // reach a service through another of this emulator's own are.
            Self::DeadlineResource(resource_kind) => {
                Box::pin(delete_deadline_resource(ctx, region, resource_kind, resource)).await
            }
            // Each Global Accelerator resource is addressed by the ARN that service minted for
            // it, which is this resource's physical id; an accelerator is disabled before it is
            // removed, which is what makes it deletable at all.
            Self::GlobalAccelerator(resource_kind) => {
                Box::pin(delete_global_accelerator_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // A profiling group is addressed by the name it was created under, which is this
            // resource's physical id.
            Self::CodeGuruProfilerProfilingGroup => {
                delete_codeguruprofiler_profiling_group(ctx, region, physical_resource_id).await
            }
            // A monitor is addressed by the name it was created under, which is this resource's
            // physical id.
            Self::InternetMonitorMonitor => {
                Box::pin(delete_internetmonitor_monitor(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // Each Security Hub V2 resource is addressed by the ARN that service answered for
            // it, which is this resource's physical id — the subscription by its account and
            // Region, which that ARN names and the call is signed for.
            Self::SecurityHubV2(resource_kind) => {
                Box::pin(delete_securityhub_v2_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // A filter and a scan configuration are each addressed by the ARN Amazon Inspector
            // minted for it, which is this resource's physical id.
            Self::InspectorV2Filter => {
                delete_inspectorv2_filter(ctx, region, physical_resource_id).await
            }
            Self::InspectorV2CodeSecurityScanConfiguration => {
                delete_inspectorv2_scan_configuration(ctx, region, physical_resource_id).await
            }
            // A custom action is addressed by the ARN AWS Chatbot stored it under, which is
            // this resource's physical id.
            Self::ChatbotCustomAction => {
                delete_chatbot_custom_action(ctx, region, physical_resource_id).await
            }
            // A support permit is addressed by the ARN AWS Support Authorization stored it
            // under, which is this resource's physical id.
            Self::SupportAuthZSupportPermit => {
                delete_support_permit(ctx, region, physical_resource_id).await
            }
            // Each of the three AWS Config types is addressed by its own name, which is
            // this resource's physical id.
            Self::ConfigConfigurationRecorder => {
                delete_configuration_recorder(ctx, region, physical_resource_id).await
            }
            Self::ConfigDeliveryChannel => {
                delete_delivery_channel(ctx, region, physical_resource_id).await
            }
            Self::ConfigConfigRule => {
                delete_config_rule(ctx, region, physical_resource_id).await
            }
            // Each group is addressed by its own name, which is this resource's physical
            // id.
            Self::MemoryDbGroup(group) => {
                delete_memorydb_group(ctx, region, group, physical_resource_id).await
            }
            // The user and the ACL are each addressed by their own name, which is this
            // resource's physical id. Boxed, as the arms that reach a service through another
            // of this emulator's own are.
            Self::MemoryDbAccess(access) => {
                Box::pin(delete_memorydb_access(
                    ctx,
                    region,
                    access,
                    physical_resource_id,
                ))
                .await
            }
            // The delete addresses the domain by the name Amazon Connect Customer Profiles
            // keyed it by, which is this resource's physical id.
            Self::CustomerProfilesDomain => {
                delete_customer_profiles_domain(ctx, region, physical_resource_id).await
            }
            // Each delete addresses the Amazon Connect Cases resource by the identifiers its
            // own ARN carries — this resource's physical id. Boxed, as the arms that reach a
            // service through another of this emulator's own are.
            Self::CasesResource(resource_kind) => {
                Box::pin(cases_resources::delete_cases_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // The delete addresses the data integration by the ARN Amazon AppIntegrations
            // built around the id it minted, which is this resource's physical id.
            Self::AppIntegrationsDataIntegration => {
                delete_appintegrations_data_integration(ctx, region, physical_resource_id).await
            }
            // The application's delete addresses it by the ARN that service minted, which is this
            // resource's physical id, and the event integration's by the NAME it was created
            // under, which is its own. Boxed, as the arms that reach a service through another of
            // this emulator's own are.
            Self::AppIntegrationsResource(kind) => Box::pin(delete_appintegrations_resource(
                ctx,
                region,
                kind,
                physical_resource_id,
            ))
            .await,
            // The delete addresses the rule by the identifier inside the ARN Recycle Bin
            // minted for it, which is this resource's physical id.
            Self::RbinRule => delete_rbin_rule(ctx, region, physical_resource_id).await,
            // Either Kinesis Video Streams delete addresses the resource by the ARN that
            // service minted for it, which the arm reads off that service's own report of the
            // stream or the channel the stack created under this resource's physical id.
            Self::KinesisVideoResource(kind) => {
                Box::pin(delete_kinesis_video_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // The delete addresses the policy by the id Amazon Data Lifecycle Manager minted for
            // it, which is this resource's physical id.
            Self::DlmLifecyclePolicy => {
                delete_dlm_lifecycle_policy(ctx, region, physical_resource_id).await
            }
            // The delete addresses the group by the id AWS HealthOmics minted for it, which is
            // this resource's physical id.
            Self::OmicsRunGroup => {
                delete_omics_run_group(ctx, region, physical_resource_id).await
            }
            // The delete addresses the resource by the identity AWS HealthOmics minted for it,
            // which is this resource's physical id — a workflow VERSION by the workflow and the
            // version name its ARN names, so dropping only the version from a template takes
            // away only that version. Boxed, as the arms that reach a service through another of
            // this emulator's own are.
            Self::OmicsResource(resource_kind) => {
                Box::pin(delete_omics_resource(
                    ctx,
                    region,
                    resource_kind,
                    physical_resource_id,
                ))
                .await
            }
            // The delete addresses the entity by the ARN AWS Network Security Manager minted
            // for it, which is this resource's physical id.
            Self::NetworkSecurityManagerEntity(entity) => {
                delete_entity(ctx, region, entity, physical_resource_id).await
            }
            // The delete addresses the object by the identity the stack published for it, taken
            // apart into the values AWS Network Manager's own delete binds — the global network
            // and the object's own id, or the pair or triple a binding is named by.
            // Boxed for the reason the create arm is.
            Self::NetworkManagerResource(kind) => {
                Box::pin(delete_network_manager_resource(ctx, region, kind, resource)).await
            }
            // Each delete addresses its resource by the id Neptune Analytics minted for it,
            // which is this resource's physical id.
            Self::NeptuneGraphGraph => {
                delete_neptune_graph(ctx, region, physical_resource_id).await
            }
            Self::NeptuneGraphGraphSnapshot => {
                delete_graph_snapshot(ctx, region, physical_resource_id).await
            }
            // Each delete addresses its resource by the NAME it was created under, which is
            // this resource's physical id. The namespace's takes the whole record because the
            // snapshot it is captured into on the way out is a property of the declaration.
            Self::RedshiftServerlessNamespace => {
                delete_redshift_serverless_namespace(ctx, region, resource).await
            }
            Self::RedshiftServerlessWorkgroup => {
                delete_redshift_serverless_workgroup(ctx, region, physical_resource_id).await
            }
            Self::RedshiftServerlessSnapshot => {
                delete_redshift_serverless_snapshot(ctx, region, physical_resource_id).await
            }
            // The delete addresses the connector profile by the NAME it was created under,
            // which is this resource's physical id. BOXED, for the reason the other heavy arms
            // of this match are: the call's future is the owning service's whole handler — which
            // here makes a nested call of its own, to the service that holds the profile's
            // credentials — and holding one of those inline in this match's state machine is
            // what takes a deployment past the thread's stack.
            Self::AppFlowConnectorProfile => {
                Box::pin(delete_appflow_connector_profile(ctx, region, physical_resource_id)).await
            }
            // The delete addresses the flow by the NAME it was created under, which is this
            // resource's physical id. BOXED for the reason the arm above is.
            Self::AppFlowFlow => {
                Box::pin(delete_appflow_flow(ctx, region, physical_resource_id)).await
            }
            // The unregister addresses the connector by the LABEL it was registered under, which
            // is this resource's physical id. BOXED for the reason the arms above are.
            Self::AppFlowConnector => {
                Box::pin(delete_appflow_connector(ctx, region, physical_resource_id)).await
            }
            // The delete addresses the hypervisor by the ARN Backup Gateway minted for it,
            // which is this resource's physical id.
            Self::BackupGatewayHypervisor => {
                delete_backup_gateway_hypervisor(ctx, region, physical_resource_id).await
            }
            // The delete addresses the association by the CERTIFICATE's ARN, which is this
            // resource's physical id and the one handle `DisassociateCertificate` takes.
            Self::MediaConvertCertificateAssociation => {
                disassociate_mediaconvert_certificate(ctx, region, physical_resource_id).await
            }
            // The delete addresses the collection by the `CollectionId` it was created under,
            // which is this resource's physical id.
            Self::RekognitionCollection => {
                delete_rekognition_collection(ctx, region, physical_resource_id).await
            }
            // The delete addresses the project by the `ProjectArn` Rekognition minted for it,
            // which the resource publishes as its own `Arn` rather than as its physical id
            // (that being the project's name).
            Self::RekognitionProject => delete_rekognition_project(ctx, region, resource).await,
            // The delete addresses the dataset by the `DatasetArn` Rekognition minted for it,
            // which is this resource's physical id.
            Self::RekognitionDataset => {
                delete_rekognition_dataset(ctx, region, physical_resource_id).await
            }
            // Either VPC Lattice delete addresses the resource by the ARN that service minted
            // for it, which is this resource's physical id.
            Self::VpcLatticeServiceNetwork => {
                delete_vpc_lattice_service_network(ctx, region, physical_resource_id).await
            }
            Self::VpcLatticeAccessLogSubscription => {
                delete_vpc_lattice_access_log_subscription(ctx, region, physical_resource_id)
                    .await
            }
            // Each of the four RESOURCE-ACCESS deletes addresses its resource by that same
            // ARN, which is one of the two forms every identifier member of that service
            // accepts.
            Self::VpcLatticeResource(kind) => {
                delete_vpc_lattice_resource(ctx, region, kind, physical_resource_id).await
            }
            // Each Amazon Bedrock Data Automation delete addresses its resource by the ARN that
            // service minted for it, which is this resource's physical id and the one handle
            // those calls bind as their URI label.
            Self::BedrockDataAutomation(kind) => {
                delete_bedrock_data_automation(ctx, region, kind, physical_resource_id).await
            }
            // Each Amazon Lex delete addresses its resource by the handle the create answered,
            // which is this resource's physical id: a bot by the `botId`, and a version or an
            // alias by the pair its own identity is composed of.
            Self::LexBot(kind) => delete_lex_resource(ctx, region, kind, resource).await,
            // Either IAM Access Analyzer delete addresses its resource by the names inside the
            // identity it was created under: an analyzer by its own name, a rule by that name
            // and the rule's.
            Self::AccessAnalyzerResource(kind) => {
                delete_access_analyzer_resource(ctx, region, kind, physical_resource_id).await
            }
            // Every Amazon Personalize delete addresses its resource by the ARN that service
            // minted for it, which is this resource's physical id and the one handle each of
            // those calls takes.
            Self::PersonalizeResource(kind) => {
                delete_personalize_resource(ctx, region, kind, physical_resource_id).await
            }
            // Every NAMED Amazon Location delete addresses its resource by the name it was
            // created under, which is this resource's physical id and the one handle each of
            // those calls binds as its URI label.
            Self::LocationResource(kind) => {
                delete_location_resource(ctx, region, kind, physical_resource_id).await
            }
            // The association is unbound by the PAIR it binds, which its own declaration
            // states and this resource's identity is composed of.
            Self::LocationTrackerConsumer => {
                disassociate_tracker_consumer(ctx, region, resource).await
            }
            // The share and the permission are each addressed by the ARN RAM minted for it,
            // which is this resource's physical id and the one handle each delete takes; an
            // ATTACHMENT is taken away by the PAIR it binds, which its own declaration states.
            Self::RamResourceShare => {
                delete_ram_resource_share(ctx, region, physical_resource_id).await
            }
            Self::RamPermission => {
                delete_ram_permission(ctx, region, physical_resource_id).await
            }
            Self::RamPermissionAssociation => {
                disassociate_ram_share_permission(ctx, region, resource).await
            }
            // Each AWS Service Catalog resource of the catalogue plane is deleted by the id
            // that service minted for it, which is this resource's physical id; a MEMBERSHIP
            // is taken away by the pair it binds, which its own declaration states.
            Self::ServiceCatalogPortfolio => {
                delete_service_catalog_portfolio(ctx, region, physical_resource_id).await
            }
            Self::ServiceCatalogProduct => {
                delete_service_catalog_product(ctx, region, physical_resource_id).await
            }
            Self::ServiceCatalogPortfolioProductAssociation => {
                disassociate_service_catalog_product(ctx, region, resource).await
            }
            // A constraint and a self-service action are each deleted by the id that service
            // minted; a service-action BINDING is taken away by the triple it binds.
            Self::ServiceCatalogConstraint(_) => {
                delete_service_catalog_constraint(ctx, region, physical_resource_id).await
            }
            Self::ServiceCatalogServiceAction => {
                delete_service_catalog_service_action(ctx, region, physical_resource_id).await
            }
            Self::ServiceCatalogServiceActionAssociation => {
                disassociate_service_catalog_service_action(ctx, region, resource).await
            }
            // Each of the four Amazon Transcribe deletes addresses its resource by the NAME it
            // was created under, which is the one its physical id carries. Boxed, as the arms
            // that reach a service through another of this emulator's own are.
            Self::TranscribeResource(kind) => {
                Box::pin(delete_transcribe_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // Both Amazon Translate deletes address their resource by the NAME it was created
            // under, which is the one its physical id carries. Boxed, as the arms that reach a
            // service through another of this emulator's own are.
            Self::TranslateResource(kind) => {
                Box::pin(delete_translate_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // `DeleteDocumentClassifier` addresses the classifier by the ARN it is held under,
            // which is this resource's physical id. Boxed, as the arms that reach a service
            // through another of this emulator's own are.
            Self::ComprehendDocumentClassifier => {
                Box::pin(delete_comprehend_document_classifier(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // Each AWS Glue DataBrew delete addresses its resource by the NAME it was created
            // under, which is the one this resource's physical id carries. Boxed, as the arms
            // that reach a service through another of this emulator's own are.
            Self::DataBrewResource(kind) => {
                Box::pin(delete_databrew_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // The index is addressed by the `Arn` and the view by the `ViewArn` that service
            // minted — each this resource's physical id — while a default-view association is
            // the Region's pointer, which the delete CLEARS. Boxed, as the arms that reach a
            // service through another of this emulator's own are.
            Self::ResourceExplorer(kind) => {
                Box::pin(delete_resource_explorer_resource(ctx, region, kind, resource)).await
            }
            // Each AWS License Manager delete addresses its resource by the ARN that service
            // minted for it — this resource's physical id — with the version it holds the record
            // at for the two VERSIONED records, which that service's own read reports. Boxed, as
            // the arms that reach a service through another of this emulator's own are.
            Self::LicenseManagerResource(kind) => {
                Box::pin(delete_license_manager_resource(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // Each API Portal delete addresses its resource the way every call of that service on
            // it is addressed: a product and a portal by the id inside the ARN this resource's
            // physical id is, a page by the two ids inside its own ARN, and a sharing policy by
            // the product it is on. Boxed, as the arms that reach a service through another of
            // this emulator's own are.
            Self::ApiPortalResource(kind) => {
                Box::pin(delete_apiportal_resource(ctx, region, kind, resource)).await
            }
        }
    }
}
