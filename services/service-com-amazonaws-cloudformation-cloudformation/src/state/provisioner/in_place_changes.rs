// SPDX-License-Identifier: CC0-1.0

//! Applying a CHANGED declaration to a resource the stack ALREADY has: the two arms of
//! [`Provisioner`] that reach the owning service about a resource it already created —
//! its configuration ([`Provisioner::update`]) and the tags CloudFormation gives it
//! ([`Provisioner::retag`]) — which together are one concern beside the create, the
//! readiness walk and the delete in [`super`].

use super::*;

impl Provisioner {
    /// Apply a CHANGED configuration to a resource that already exists, through the owning
    /// service's own update API, and report what that service decided about it (the same
    /// [`Created`] an initial create answers with: the attributes it reported now).
    ///
    /// `resource` is the record of the resource as it stands — the identity its service
    /// knows it by, and the properties it was last deployed with — and `declared` is the
    /// property document this deployment declares for it. The difference between the two is
    /// what the call carries, so a property neither side changed is not re-sent.
    ///
    /// `Ok(None)` is a type this emulator has no update path for YET: nothing is asked of
    /// the owning service, and [`super::provisioning::reconcile`] reports the change as not
    /// applied rather than as a success that dropped it. `Err` is that service's own
    /// refusal of the change — including a change its API cannot make to an existing
    /// resource, which is the refusal a client would get.
    ///
    /// This is the resource's CONFIGURATION alone. The tags CloudFormation gives it travel
    /// separately, in [`Self::retag`], because they change independently of any declaration —
    /// with one exception, which is why `propagated` is here: an arm that applies a changed
    /// declaration by REPLACING the resource makes a CREATE, and a resource CloudFormation
    /// creates carries the stack's tags from the moment it exists.
    pub(crate) async fn update(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        resource: &StoredResource,
        declared: &Value,
        propagated: &[(String, String)],
    ) -> Result<Option<Created>, Refusal> {
        match self {
            Self::SqsQueue => update_queue(ctx, region, resource, declared).await.map(Some),
            // The same attribute write the create made, against the queues the NEW
            // declaration names: a queue it no longer names stops carrying the document,
            // which is how an update revokes a grant.
            Self::SqsQueuePolicy => update_queue_policy(ctx, region, resource, declared)
                .await
                .map(Some),
            // CloudWatch's own `PutMetricStream` is documented "Creates or updates a metric
            // stream", so the call that created the stream is the call that applies a
            // changed declaration to it — under the name the stack gave it, with the
            // configuration the template now declares.
            Self::CloudWatchMetricStream => {
                put_metric_stream_configuration(
                    ctx,
                    region,
                    &resource.physical_resource_id,
                    declared,
                )
                .await
                .map(Some)
            }
            // `PutDashboard` is documented "Creates a dashboard if it does not already
            // exist, or updates an existing dashboard. If you update a dashboard, the
            // entire contents are replaced with what you specify here", so the call that
            // created the dashboard is the call that applies a changed declaration to it.
            Self::CloudWatchDashboard => {
                put_dashboard_body(ctx, region, &resource.physical_resource_id, declared)
                    .await
                    .map(Some)
            }
            // `PutRule` is documented "Creates or updates the specified rule", so the call
            // that created the rule is the call that applies a changed declaration to it,
            // with the declared target list reconciled against the one it carries.
            Self::EventsRule => update_rule(ctx, region, resource, declared).await,
            // `UpdateEventBus` is the call that applies a changed declaration to the bus the
            // stack already has, under the name it was created under.
            Self::EventsEventBus => {
                event_buses::update_event_bus(ctx, region, resource, declared).await
            }
            // `PutPermission` is the call that installs a grant, and a grant installed again
            // under a statement id already on the bus replaces that one statement.
            Self::EventsEventBusPolicy => {
                event_buses::update_event_bus_policy(ctx, region, declared).await
            }
            // Each of the other four EventBridge types has an `Update…` of its own that
            // applies a changed declaration to the resource the stack already has, under the
            // name it was created under.
            Self::EventsArchive => {
                event_buses::update_archive(ctx, region, resource, declared).await
            }
            Self::EventsConnection => {
                event_connections::update_connection(ctx, region, resource, declared).await
            }
            Self::EventsApiDestination => {
                event_connections::update_api_destination(ctx, region, resource, declared).await
            }
            Self::EventsEndpoint => {
                event_endpoints::update_endpoint(ctx, region, resource, declared).await
            }
            // `PutParameter` is documented "Create or update a parameter in Parameter
            // Store", and `Overwrite` is what makes the second of the two: a changed
            // declaration whose difference is a member that call carries reaches Systems
            // Manager as a new version of the same parameter — while one whose whole
            // difference is the `Tags` that call cannot carry at all reaches it through
            // the tag plane alone, so it mints no version
            // ([`network_and_delivery::update_parameter`]).
            Self::SsmParameter => update_parameter(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateAssociation` takes the id Systems Manager minted together with the whole
            // declaration — the document the association applies included — so a changed
            // declaration reaches that service as a new version of the same association
            // rather than replacing it.
            Self::SsmAssociation => update_ssm_association(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateDocument` "updates one or more values for an SSM document" — it adds the
            // declared content to the document that NAME belongs to as a new version — so a
            // changed declaration reaches that service as a version of the same document, and
            // the version it created becomes the default one every later run resolves.
            Self::SsmDocument => update_ssm_document(ctx, region, resource, declared)
                .await
                .map(Some),
            // Each of the three maintenance-window types has a call of that service's own that
            // changes the resource where it stands — `UpdateMaintenanceWindow`,
            // `UpdateMaintenanceWindowTarget` and `UpdateMaintenanceWindowTask` — so a changed
            // declaration of one reaches that service as a change to the SAME window, target or
            // task, which keeps the id the stack published and leaves everything registered with
            // a window registered. One arm for the three: the three changes are one shape, so
            // one call is made of them
            // ([`ssm_maintenance_windows::update_ssm_maintenance_window_resource`]), BOXED for
            // the reason the create's own arms are — that call's future is the owning service's
            // whole handler, and holding it inline in this match's future is what grows the
            // deployment walk that awaits it.
            Self::SsmMaintenanceWindow
            | Self::SsmMaintenanceWindowTarget
            | Self::SsmMaintenanceWindowTask => {
                Box::pin(
                    ssm_maintenance_windows::update_ssm_maintenance_window_resource(
                        ctx, region, self, resource, declared,
                    ),
                )
                .await
                .map(Some)
            }
            // `UpdateOpsItem` changes the OpsItem the id already names, so a changed
            // declaration reaches OpsCenter as a change to the same item.
            Self::SsmOpsItem => {
                ssm_ops_items::update_ssm_ops_item(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `PutResourcePolicy` is the one call that stores a policy, so it is this type's
            // update as well as its create: the declared document becomes a new VERSION of the
            // policy the id already names, under the hash of the version in force.
            Self::SsmResourcePolicy => {
                ssm_resource_policies::update_ssm_resource_policy(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // Each of the four WAFv2 ENTITY types has an `Update…` of its own that "completely
            // replaces the mutable specifications that you already have" for the entity with the
            // ones the call provides, taking the type's properties as its own members together
            // with the triple the entity is addressed by and the lock token the entity stands
            // at — so a changed declaration of one reaches the entity where it stands rather
            // than replacing it, and the entity keeps the `Id` and the ARN AWS WAF minted for
            // it. Its name and its scope are parts of that triple, so a declaration restating
            // either asks for a different entity and is a replacement
            // ([`super::template::composite_identity_properties`]); its `Tags` travel
            // separately ([`Self::retag`]), none of these updates carrying the member at all.
            // The arms differ only in the operation names ([`Wafv2Calls`]). Boxed, as the arms
            // that reach a service through another of this emulator's own are.
            Self::Wafv2WebAcl => Box::pin(update_wafv2_entity(
                ctx,
                region,
                resource,
                declared,
                WAFV2_WEB_ACL_CALLS,
            ))
            .await
            .map(Some),
            Self::Wafv2RuleGroup => Box::pin(update_wafv2_entity(
                ctx,
                region,
                resource,
                declared,
                WAFV2_RULE_GROUP_CALLS,
            ))
            .await
            .map(Some),
            Self::Wafv2IpSet => Box::pin(update_wafv2_entity(
                ctx,
                region,
                resource,
                declared,
                WAFV2_IP_SET_CALLS,
            ))
            .await
            .map(Some),
            Self::Wafv2RegexPatternSet => Box::pin(update_wafv2_entity(
                ctx,
                region,
                resource,
                declared,
                WAFV2_REGEX_PATTERN_SET_CALLS,
            ))
            .await
            .map(Some),
            // `PutLoggingConfiguration` "completely replaces any mutable specifications that
            // you already have for a logging configuration with the ones that you provide to
            // this call", so it is this type's update as well as its create, addressed by the
            // web ACL the configuration is in front of.
            Self::Wafv2LoggingConfiguration => {
                wafv2_logging::update_wafv2_logging_configuration(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `PutResourcePolicy` stores a new revision of the policy of a name — "the resource
            // policy is created if it does not exist, or updated with an incremented revision
            // id" — so it is this type's update as well as its create, addressed by the name
            // the policy was stored under.
            Self::XrayResourcePolicy => {
                xray_resource_policies::update_xray_resource_policy(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateServiceSetting` is the one call that puts a value in force for a setting,
            // so it is this type's update as well as its create.
            Self::SsmServiceSetting => {
                ssm_service_settings::update_ssm_service_setting(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // Each half of a zonal autoshift configuration has a call of that service's that
            // changes it on the resource ARC already holds, so a changed declaration reaches
            // ARC as a change to the same configuration rather than replacing it.
            Self::ArcZonalShiftZonalAutoshiftConfiguration => {
                arc_zonal_shift::update_zonal_autoshift_configuration(
                    ctx, region, resource, declared,
                )
                .await
                .map(Some)
            }
            // `UpdateAutoshiftObserverNotificationStatus` is the one call that puts a value in
            // force for the account's setting, so it is this type's update as well as its
            // create.
            Self::ArcZonalShiftAutoshiftObserverNotificationStatus => {
                arc_zonal_shift::update_autoshift_observer_notification_status(
                    ctx, region, resource, declared,
                )
                .await
                .map(Some)
            }
            // `UpdatePlan` takes a Region switch plan's ARN together with every property the
            // model marks updatable, so a changed declaration of one reaches that service as a
            // change to the SAME plan — which keeps the ARN the stack published and every
            // execution recorded against it. Its create-only properties are no members of that
            // call at all, so a declaration restating one of them is a replacement rather than
            // a change carried here, and its `Tags` travel separately ([`Self::retag`]).
            Self::ArcRegionSwitchPlan => {
                arc_region_switch_plans::update_arc_region_switch_plan(
                    ctx, region, resource, declared,
                )
                .await
                .map(Some)
            }
            // `UpdateHost` takes a host's ARN together with the endpoint it is reached at and
            // the VPC it is reached through, so a changed declaration of either reaches AWS
            // CodeConnections as a change to the SAME host — which keeps the ARN the stack
            // published and every connection installed on it. The host's name and provider are
            // no members of that call, so a declaration restating one of them is a replacement
            // rather than a change carried here, and its `Tags` travel separately
            // ([`Self::retag`]). A CONNECTION has no arm at all: that service publishes no call
            // that reconfigures one, so every change to its declaration is a replacement.
            Self::CodeConnectionsHost => {
                codeconnections_resources::update_codeconnections_host(
                    ctx, region, resource, declared,
                )
                .await
                .map(Some)
            }
            // `UpdateScalingPlan` takes a scaling plan's name and version together with the two
            // members a declaration states, so a changed declaration of one reaches AWS Auto
            // Scaling as a change to the SAME plan — which keeps the identity the stack
            // published and the policies already installed against it.
            Self::AutoScalingPlansScalingPlan => {
                autoscaling_plans::update_autoscaling_plans_scaling_plan(
                    ctx, region, resource, declared,
                )
                .await
                .map(Some)
            }
            // `UpdateGroup` "updates any of the properties for precedence, IAM role, or
            // description" of a group the pool already holds, so a changed declaration of
            // those reaches Amazon Cognito through it — while the two members that make the
            // group's identity are not members of that call at all.
            Self::CognitoUserPoolGroup => update_group(ctx, region, resource, declared).await,
            // Each CONFIGURATION type's update is the call that wrote it, which REPLACES what
            // the level holds, and each managed-login type's is Amazon Cognito's own update of
            // the resource, addressed by the id that service minted — so none of the five is
            // replaced for a change to the settings it carries
            // ([`cognito_user_pool_bindings`]). A MEMBERSHIP has no update at all: all three of
            // its properties are its identity, so a declaration that restates any of them names
            // a different membership and is replaced ([`super::super::template::
            // replacement_properties`]).
            Self::CognitoLogDeliveryConfiguration => {
                cognito_user_pool_bindings::update_log_delivery_configuration(
                    ctx, region, resource, declared,
                )
                .await
            }
            Self::CognitoUserPoolRiskConfigurationAttachment => {
                cognito_user_pool_bindings::update_risk_configuration_attachment(
                    ctx, region, resource, declared,
                )
                .await
            }
            Self::CognitoUserPoolUICustomizationAttachment => {
                cognito_user_pool_bindings::update_ui_customization_attachment(
                    ctx, region, resource, declared,
                )
                .await
            }
            Self::CognitoManagedLoginBranding => {
                cognito_user_pool_bindings::update_managed_login_branding(
                    ctx, region, resource, declared,
                )
                .await
            }
            Self::CognitoTerms => {
                cognito_user_pool_bindings::update_terms(ctx, region, resource, declared).await
            }
            // A role's identity is its NAME, and every other property of
            // `AWS::IAM::Role` has an IAM call that changes it on the role that name
            // belongs to — the trust policy through `UpdateAssumeRolePolicy` — so a
            // changed declaration is applied to the role the stack created rather than
            // replacing it ([`update_role`]).
            Self::IamRole => update_role(ctx, region, resource, declared).await,
            // An instance profile's identity is its NAME, and the one property of
            // `AWS::IAM::InstanceProfile` beside that name and its path — the `Roles` the
            // profile carries — is moved on a profile that exists by the pair of IAM calls
            // that put a role in one and take a role out of it, so a changed declaration of
            // it is applied to the profile the stack created rather than replacing it
            // ([`update_instance_profile`]); the two create-only properties replace the
            // resource instead and never reach that arm
            // ([`INSTANCE_PROFILE_IN_PLACE_PROPERTIES`]).
            Self::IamInstanceProfile => {
                update_instance_profile(ctx, region, resource, declared).await
            }
            // A user's identity is its NAME, and every other property of `AWS::IAM::User`
            // has an IAM call that changes it on the user that name belongs to — its path
            // through `UpdateUser`, which keeps the user's unique identifier — so a
            // changed declaration is applied to the user the stack created rather than
            // replacing it ([`update_iam_user`]).
            Self::IamUser => update_iam_user(ctx, region, resource, declared).await,
            // An access key's `Status` is the one property of a key that exists IAM can
            // change — `UpdateAccessKey` "changes the status of the specified access key
            // from Active to Inactive, or vice versa" — so a changed declaration of it is
            // applied to the key the stack created ([`update_iam_access_key`]), while the
            // user it belongs to and the `Serial` it is rotated with replace the resource
            // rather than reaching this call at all.
            Self::IamAccessKey => update_iam_access_key(ctx, region, resource, declared).await,
            // A managed policy's identity is its ARN, and the document it grants from is
            // changed by adding a new DEFAULT version to the policy that ARN names, so a
            // changed declaration is applied to the policy the stack created rather than
            // replacing it ([`update_managed_policy`]).
            Self::IamManagedPolicy => {
                update_managed_policy(ctx, region, resource, declared).await
            }
            // Every property of a KMS key that can change on an existing one has a KMS
            // call that changes it — its description, its key policy, and the two switches
            // — so a changed declaration is applied to the key the stack created rather
            // than replacing it ([`update_kms_key`]).
            Self::KmsKey => update_kms_key(ctx, region, resource, declared).await.map(Some),
            // "Updates a specified pipeline with edits or changes to its structure":
            // `UpdatePipeline` takes the WHOLE declaration under the pipeline's own name, so
            // a changed structure is applied to the pipeline the stack created rather than
            // replacing it — and the VERSION that call answers with, which CodePipeline
            // increments on every structure update, is what this resource then publishes
            // ([`update_pipeline`]). Its name is a member of no other call, so a declaration
            // that renames it replaces the resource instead
            // ([`super::super::template::name_is_create_only`]); its tags travel separately
            // ([`Self::retag`]).
            Self::CodePipelinePipeline => update_pipeline(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateAlias` "associates an existing KMS alias with a different KMS key", so
            // a declaration that re-points an alias is applied to the alias the stack
            // created rather than replacing it ([`update_kms_alias`]).
            Self::KmsAlias => update_kms_alias(ctx, region, resource, declared).await,
            // Every attribute of a live subscription has one SNS call that writes it, so a
            // changed declaration of one is applied to the subscription the stack created
            // rather than dropped ([`update_subscription`]).
            Self::SnsSubscription => update_subscription(ctx, region, resource, declared).await,
            // `UpdateTargetAccountConfiguration` takes exactly the two members the create
            // does, so a changed role or description is applied to the configuration the
            // stack created rather than dropped
            // ([`fis_target_account_configurations::update_fis_target_account_configuration`]).
            Self::FisTargetAccountConfiguration => {
                update_fis_target_account_configuration(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // A topic's properties ARE its attributes, and SNS has one call that writes an
            // attribute of a live topic, so a changed declaration is applied to the topic
            // the stack created — under the ARN its `Ref` resolves to — rather than
            // replacing it ([`update_topic`]).
            Self::SnsTopic => update_topic(ctx, region, resource, declared).await.map(Some),
            // The same attribute write the create made, against the topics the NEW
            // declaration names: a topic it no longer names stops carrying the document,
            // which is how an update revokes a grant.
            Self::SnsTopicPolicy => update_topic_policy(ctx, region, resource, declared)
                .await
                .map(Some),
            // A parameter group's `Parameters` map is the one property of either group type
            // Amazon RDS can change on a group that exists, and the modify is the call that
            // changes it — the same call the create makes for the values a template declares
            // — so a changed declaration is applied to the group the stack created rather
            // than dropped ([`update_parameter_group`]).
            Self::RdsDbParameterGroup => {
                update_parameter_group(ctx, region, resource, declared, DB_PARAMETER_GROUP_CALLS)
                    .await
            }
            // Every setting of a DB cluster that Amazon RDS can change on a cluster that
            // exists is a member of `ModifyDBCluster`, so a changed declaration is applied
            // to the cluster the stack created rather than dropped
            // ([`rds_db_clusters::update_db_cluster`]).
            Self::RdsDbCluster => {
                Box::pin(update_db_cluster(ctx, region, resource, declared)).await
            }
            // The same for a DB instance, through `ModifyDBInstance` — except for a
            // create-only setting, which no modification can change and which that arm
            // therefore deploys by REPLACING the instance, so it is handed the tags a
            // replacement is created with ([`update_db_instance`]).
            Self::RdsDbInstance => {
                Box::pin(update_db_instance(ctx, region, resource, declared, propagated)).await
            }
            Self::RdsDbClusterParameterGroup => {
                update_parameter_group(
                    ctx,
                    region,
                    resource,
                    declared,
                    DB_CLUSTER_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            // A DB subnet group's description and its subnet list are everything it carries
            // beside the name it is addressed by and its tags, and `ModifyDBSubnetGroup` takes
            // both, so a changed declaration reaches the group the stack created
            // ([`update_db_subnet_group`]) — and the ARN the resource publishes stays the one
            // the owning service reports for it. The three types that declare the same
            // document against that same call ride the one arm, each under its own front door,
            // exactly as their creates do.
            Self::RdsDbSubnetGroup => {
                Box::pin(update_db_subnet_group(
                    ctx,
                    region,
                    resource,
                    declared,
                    RDS_DB_SUBNET_GROUP,
                    RDS_SDK_SERVICE,
                ))
                .await
            }
            Self::NeptuneDbSubnetGroup => {
                Box::pin(update_db_subnet_group(
                    ctx,
                    region,
                    resource,
                    declared,
                    neptune_relational::NEPTUNE_DB_SUBNET_GROUP,
                    neptune_relational::NEPTUNE_SDK_SERVICE,
                ))
                .await
            }
            Self::DocdbDbSubnetGroup => {
                Box::pin(update_db_subnet_group(
                    ctx,
                    region,
                    resource,
                    declared,
                    docdb_resources::DOCDB_DB_SUBNET_GROUP,
                    docdb_resources::DOCDB_SDK_SERVICE,
                ))
                .await
            }
            // Every setting of a replication group that Amazon ElastiCache can change on a
            // group that exists is a member of `ModifyReplicationGroup`, so a changed
            // declaration is applied to the group the stack created rather than dropped
            // ([`elasticache_replication_groups::update_replication_group`]).
            Self::ElastiCacheReplicationGroup => {
                Box::pin(update_replication_group(ctx, region, resource, declared)).await
            }
            // A cache subnet group's description and its subnet list are everything it carries
            // beside the name it is addressed by, and `ModifyCacheSubnetGroup` takes both, so
            // a changed declaration reaches the group the stack created
            // ([`elasticache_subnet_groups::update_cache_subnet_group`]).
            Self::ElastiCacheSubnetGroup => {
                Box::pin(update_cache_subnet_group(ctx, region, resource, declared)).await
            }
            // The Amazon Neptune cluster is in exactly that position: every setting of one that
            // the owning front door can change on a cluster that exists is a member of
            // `ModifyDBCluster`, so a changed declaration is applied to the cluster the stack
            // created rather than dropped
            // ([`neptune_relational::update_neptune_db_cluster`]).
            Self::NeptuneDbCluster => {
                Box::pin(neptune_relational::update_neptune_db_cluster(
                    ctx, region, resource, declared,
                ))
                .await
            }
            // The Amazon Neptune parameter groups are in exactly that position: their
            // `Parameters` map is the one part of either declaration the owning front door can
            // change on a group that exists, through the same modify their create makes for the
            // declared values.
            Self::NeptuneDbParameterGroup => {
                update_parameter_group(
                    ctx,
                    region,
                    resource,
                    declared,
                    neptune_relational::NEPTUNE_DB_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            Self::NeptuneDbClusterParameterGroup => {
                update_parameter_group(
                    ctx,
                    region,
                    resource,
                    declared,
                    neptune_relational::NEPTUNE_DB_CLUSTER_PARAMETER_GROUP_CALLS,
                )
                .await
            }
            // A Redshift parameter group's `Parameters` are the one part of its declaration
            // Amazon Redshift can change on a group that exists, and the modify is the call
            // that changes it — the same call the create makes for the declared values — so a
            // changed declaration is applied to the group the stack created rather than
            // dropped ([`update_cluster_parameter_group`]).
            Self::RedshiftClusterParameterGroup => {
                Box::pin(update_cluster_parameter_group(ctx, region, resource, declared)).await
            }
            // A snapshot copy grant has nothing Amazon Redshift can change on it — that
            // service publishes no modify for one — so the arm decides whether the change is
            // one the grant the stack has can take at all.
            Self::RedshiftSnapshotCopyGrant => update_snapshot_copy_grant(resource, declared),
            // `PutLexicon` is documented "Stores a pronunciation lexicon in an Amazon Web
            // Services Region. If a lexicon with the same name already exists in the region,
            // it is overwritten by the new lexicon", so the call that stored the lexicon is
            // the call that applies a changed declaration to it — under the name it was
            // stored by, which is this resource's physical id.
            Self::PollyLexicon => update_polly_lexicon(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateResourcePolicy` "replaces the existing resource policy for a bot or bot
            // alias with a new one", so a changed `AWS::Lex::ResourcePolicy` document is
            // applied to the policy the stack attached — on the resource it was attached to,
            // which is the policy's own identity. Every other Amazon Lex V2 type this variant
            // carries answers `Ok(None)` ([`lex_bots::update_lex_resource`]).
            Self::LexBot(kind) => update_lex_resource(ctx, region, kind, resource, declared).await,
            // `UpdateCustomAction` carries a custom action's whole configuration beside the ARN
            // that addresses it — its `Definition`, its `AliasName` and its `Attachments` —
            // which is every property of this type but the name it is stored under and its
            // tags, so a changed declaration is applied to the action the stack created rather
            // than replacing it ([`update_chatbot_custom_action`]).
            Self::ChatbotCustomAction => {
                update_chatbot_custom_action(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // Everything an event subscription carries beside its name and its tags is a
            // member of `ModifyEventSubscription`, so a changed declaration is applied to the
            // subscription the stack created rather than replacing it
            // ([`update_event_subscription`]).
            Self::RedshiftEventSubscription => {
                Box::pin(update_event_subscription(ctx, region, resource, declared)).await
            }
            // `ModifySnapshotSchedule` replaces a schedule's definitions, `ModifyUsageLimit`
            // carries the amount a limit bounds and its breach action, `ModifyScheduledAction`
            // carries everything an action holds beside its name, and `ModifyClusterSnapshot`
            // re-dates a manual snapshot — so a changed declaration of each reaches the
            // resource the stack created rather than replacing it, and a change the call cannot
            // carry is that arm's own refusal.
            Self::RedshiftSnapshotSchedule => {
                Box::pin(update_snapshot_schedule(ctx, region, resource, declared)).await
            }
            Self::RedshiftUsageLimit => {
                Box::pin(update_usage_limit(ctx, region, resource, declared)).await
            }
            Self::RedshiftScheduledAction => {
                Box::pin(update_redshift_scheduled_action(ctx, region, resource, declared)).await
            }
            Self::RedshiftSnapshot => {
                Box::pin(update_cluster_snapshot(ctx, region, resource, declared)).await
            }
            // Every member of a health check's configuration that can change on a live one
            // is a member of `UpdateHealthCheck`, so a changed declaration is applied to the
            // health check the stack created — under the id its `Ref` resolves to — rather
            // than replacing it ([`update_health_check`]).
            Self::Route53HealthCheck => update_health_check(ctx, region, resource, declared).await,
            // A record set is changed where it stands by the `UPSERT` of a change batch — "if a
            // resource set exists, Route 53 updates it with the values in the request" — and so
            // is every record set a GROUP holds, in one batch over the zone they are in; an
            // entry the group no longer declares is deleted from that zone in the same batch
            // ([`route53_in_place::update_record_set`],
            // [`route53_in_place::update_record_set_group`]).
            Self::Route53RecordSet => {
                route53_in_place::update_record_set(ctx, region, resource, declared).await
            }
            Self::Route53RecordSetGroup => {
                route53_in_place::update_record_set_group(ctx, region, resource, declared).await
            }
            // A hosted zone's comment is `UpdateHostedZoneComment` and the Amazon VPCs a
            // private zone answers for are that service's associate/disassociate pair, so a
            // changed declaration is applied to the zone the stack created — under the id its
            // `Ref` resolves to, with the delegation it was given — rather than replacing it
            // ([`route53_in_place::update_hosted_zone`]).
            Self::Route53HostedZone => {
                route53_in_place::update_hosted_zone(ctx, region, resource, declared).await
            }
            // `UpdateJob` takes the `JobUpdate` that "completely overwrites" the previous
            // job definition, and every property of `AWS::Glue::Job` but its name is a
            // member of that shape — so a changed declaration is applied to the job the
            // stack created rather than replacing it ([`update_glue_job`]).
            Self::GlueJob => update_glue_job(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateTrigger` takes the `TriggerUpdate` that "updates the previous trigger
            // definition by overwriting it completely", so a changed declaration is applied
            // to the trigger the stack created rather than replacing it — less the three
            // properties that shape carries no member for, which a change replaces the
            // trigger over ([`glue_triggers::GLUE_TRIGGER_CREATE_ONLY_PROPERTIES`]).
            Self::GlueTrigger => update_glue_trigger(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateDatabase` "updates an existing database definition" and takes the same
            // `DatabaseInput` the create did, so a changed declaration is applied to the
            // database the stack created rather than replacing it; `UpdateTable` is the same
            // call for a table's `TableInput`, and every property of `AWS::Glue::Crawler`
            // but its tags is a member of `UpdateCrawler`.
            Self::GlueDatabase => update_glue_database(ctx, region, resource, declared)
                .await
                .map(Some),
            Self::GlueTable => update_glue_table(ctx, region, resource, declared)
                .await
                .map(Some),
            // Lake Formation publishes no call that SETS the permissions a grant carries, so
            // a changed declaration reaches it as the revoke of what the grant no longer
            // carries and the grant of what it adds — the two calls a client makes
            // ([`update_lake_formation_permissions`]).
            Self::LakeFormationPermissions(grant) => {
                update_lake_formation_permissions(ctx, region, grant, resource, declared).await
            }
            Self::GlueCrawler => update_glue_crawler(ctx, region, resource, declared)
                .await
                .map(Some),
            // The AWS Glue resources whose owning service publishes a call that changes one in
            // place, each taking the declaration this deployment states against the handle the
            // resource is held under. The five that have no such call — a connection type
            // registration, a schema version, a version's metadata pair, a custom entity type
            // and a security configuration — fall through to `Ok(None)` and are REPLACED by a
            // changed declaration instead.
            Self::GlueClassifier => update_glue_classifier(ctx, region, resource, declared)
                .await
                .map(Some),
            Self::GlueConnection => update_glue_connection(ctx, region, resource, declared)
                .await
                .map(Some),
            Self::GluePartition => update_glue_partition(ctx, region, declared)
                .await
                .map(Some),
            Self::GlueRegistry => update_glue_registry(ctx, region, resource, declared)
                .await
                .map(Some),
            Self::GlueSchema => update_glue_schema(ctx, region, resource, declared)
                .await
                .map(Some),
            Self::GlueUserDefinedFunction => {
                update_glue_user_defined_function(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            Self::GlueDataQualityRuleset => {
                update_glue_data_quality_ruleset(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            Self::GlueDataCatalogEncryptionSettings => {
                update_glue_data_catalog_encryption_settings(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            Self::GlueIntegrationResourceProperty => {
                update_glue_integration_resource_property(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            Self::GlueWorkflow => update_glue_workflow(ctx, region, resource, declared)
                .await
                .map(Some),
            // EventBridge Scheduler's `UpdateSchedule` "uses all values, including empty
            // values, specified in the request and overrides the existing schedule", which
            // is exactly what a declaration states about a schedule — so the document that
            // created it is the document that applies a changed declaration to it
            // ([`update_schedule`]).
            Self::SchedulerSchedule => update_schedule(ctx, region, resource, declared).await,
            // `UpdatePipe` takes a pipe's name together with the configuration it is to
            // carry, so a changed declaration is applied to the pipe the stack created
            // rather than replacing it — less the `Source` that call takes no member for,
            // which a pipe cannot be repointed at ([`event_pipes::update_pipe`]).
            Self::PipesPipe => event_pipes::update_pipe(ctx, region, resource, declared).await,
            // A schedule group publishes its `Name`, which IS the group's identity, and its
            // `Tags`, which are no part of any call that changes a group that exists and
            // reach EventBridge Scheduler through its own tagging calls ([`Self::retag`]) —
            // and the rest of what a declaration may carry is the properties its schema marks
            // READ-ONLY, which no call of the type takes either. So a declaration whose change
            // is its tags or one of those has nothing else to ask of that service, and what it
            // publishes for the group is read back off the group ([`update_schedule_group`]).
            Self::SchedulerScheduleGroup => {
                update_schedule_group(ctx, region, resource, declared).await
            }
            // `UpdateGroup` changes a resource group's description and `UpdateGroupQuery` its
            // resource query, which are the two halves of a group a declaration can state
            // differently; its name is its identity and its tags reach that service through
            // its own tagging calls ([`Self::retag`]).
            Self::ResourceGroupsGroup => {
                update_resource_group(ctx, region, resource, declared).await
            }
            // `UpdateWorkloadIdentity` takes an identity's name together with the whole
            // list of allowed OAuth2 return URLs, which "replaces the existing list" — so
            // a changed declaration of that list is applied to the identity the stack
            // created rather than replacing it, and a declaration that states none leaves
            // it with none ([`update_workload_identity`]).
            // `UpdateGuardrail` "updates a guardrail with the values you specify", so a
            // changed declaration is applied to the guardrail the stack created rather
            // than replacing it; the guardrail's identity is the ARN Amazon Bedrock
            // minted, which an update leaves alone.
            Self::BedrockGuardrail => update_bedrock_guardrail(ctx, region, resource, declared)
                .await
                .map(Some),
            // Of the rest of Amazon Bedrock's own control-plane estate, three resources have a
            // call that rewrites one in place: `PutEnforcedGuardrailConfiguration` "creates or
            // replaces" the account's one configuration, `PutResourcePolicy` replaces the
            // document on the resource it is attached to, and
            // `UpdateAutomatedReasoningPolicy` takes a policy's whole definition beside its
            // name and description. The other three are snapshots that service publishes no
            // update of, which that arm reports as not applied so the type's create-only
            // properties replace the resource instead.
            Self::BedrockControlPlaneResource(resource_kind) => {
                Box::pin(update_bedrock_control_plane_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                ))
                .await
            }
            // `UpdateKnowledgeBase` takes a knowledge base's id together with the whole
            // configuration it is to carry, so a changed declaration is applied to the
            // knowledge base the stack created rather than replacing it; its identity is the
            // id Amazon Bedrock Agent minted, which an update leaves alone. A changed tag
            // map is no part of that call, which that arm reports as not applied.
            Self::BedrockKnowledgeBase => {
                update_bedrock_knowledge_base(ctx, region, resource, declared).await
            }
            // `UpdateDataSource` takes the knowledge base and the data source's own id
            // together with the whole declared configuration, so it is what applies a changed
            // declaration to the data source the stack created.
            Self::BedrockDataSource => {
                update_bedrock_data_source(ctx, region, resource, declared).await
            }
            // Each of the four Clean Rooms collaboration-content types has an `Update…` of its
            // own that applies a changed declaration to the resource the stack already has,
            // under the identity Clean Rooms minted for it; for a configured table and for an
            // association the arm reconciles the inline analysis rules beside it, each rule
            // being a call of its own on the resource. Boxed, so the future of one arm does not
            // sit on the stack frame this one `match` shares with every other.
            Self::CleanRoomsConfiguredTable => Box::pin(
                cleanrooms_tables::update_configured_table(ctx, region, resource, declared),
            )
            .await
            .map(Some),
            Self::CleanRoomsConfiguredTableAssociation => Box::pin(
                cleanrooms_tables::update_association(ctx, region, resource, declared),
            )
            .await
            .map(Some),
            Self::CleanRoomsAnalysisTemplate => Box::pin(
                cleanrooms_tables::update_analysis_template(ctx, region, resource, declared),
            )
            .await
            .map(Some),
            Self::CleanRoomsPrivacyBudgetTemplate => Box::pin(
                cleanrooms_tables::update_privacy_budget_template(ctx, region, resource, declared),
            )
            .await
            .map(Some),
            // `UpdateFlow` takes the flow's whole declared configuration by the identity
            // Amazon Bedrock Agent minted for it, the flow's name and its definition
            // included, so a changed declaration is applied to that flow rather than
            // replacing it. Its tags travel separately ([`Self::retag`]).
            Self::BedrockFlow => update_bedrock_flow(ctx, region, resource, declared).await,
            // `UpdatePrompt` and `UpdateFlowAlias` each take the resource's identity together
            // with the whole declared configuration, so a changed declaration of either reaches
            // the resource in place. (A cut prompt version and a cut flow version have no arm:
            // Amazon Bedrock Agent publishes no update of either, so every change to one is a
            // replacement.) Both are BOXED like the arms above: each builds the whole declared
            // document as a request, so boxing keeps the future of one arm off the stack frame
            // this one `match` shares with every other.
            Self::BedrockPrompt => {
                Box::pin(update_bedrock_prompt(ctx, region, resource, declared)).await
            }
            Self::BedrockFlowAlias => {
                Box::pin(update_bedrock_flow_alias(ctx, region, resource, declared)).await
            }
            // `UpdateRetrievalInstruction` takes the instruction's id together with the content
            // it is to serve and the description applied with it, so a changed declaration of
            // either reaches the instruction in place; its identity is the id Amazon Bedrock
            // Agent minted, which an update leaves alone. Boxed for the reason the arms above
            // are.
            Self::BedrockRetrievalInstruction => {
                Box::pin(update_bedrock_retrieval_instruction(
                    ctx, region, resource, declared,
                ))
                .await
                .map(Some)
            }
            // `UpdateSession` takes a session's identifier together with the metadata it is to
            // carry, so a changed declaration is applied to the session the stack created
            // rather than replacing it; its identity is the ARN the Bedrock Agent runtime
            // minted, which an update leaves alone.
            Self::BedrockSession => {
                update_bedrock_session(ctx, region, resource, declared).await
            }
            // Each Amazon Bedrock Data Automation update takes the resource's ARN together with
            // the configuration it is to carry — a blueprint's schema and stage, a project's
            // stage, description and output configurations, a library's description — so a
            // changed declaration is applied to the resource the stack created rather than
            // replacing it; its identity is the ARN that service minted, which an update leaves
            // alone. A changed tag list is no part of those calls, which that arm reports as not
            // applied.
            Self::BedrockDataAutomation(kind) => {
                update_bedrock_data_automation(ctx, region, kind, resource, declared).await
            }
            Self::BedrockAgentCoreWorkloadIdentity => {
                update_workload_identity(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateAgentRuntime`, `UpdateGateway` and `UpdateGatewayTarget` each take the
            // whole declared configuration of the resource by the identifier that control
            // plane minted for it, so a changed declaration is applied to that resource
            // rather than replacing it. Neither sandbox type has an arm: that service
            // publishes no update of a code interpreter or a browser, and the memory family's
            // own update takes a MODIFY document rather than the declaration
            // ([`Self::BedrockAgentCoreMemory`]) — a change either type cannot carry is
            // reported as not applied.
            Self::BedrockAgentCoreRuntime => {
                update_agentcore_runtime(ctx, region, resource, declared).await
            }
            Self::BedrockAgentCoreGateway => {
                update_agentcore_gateway(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            Self::BedrockAgentCoreGatewayTarget => {
                update_agentcore_gateway_target(ctx, region, resource, declared).await
            }
            // Each of the three AWS Config puts is documented to create OR update the
            // resource it names, so the call that created the recorder, the channel or the
            // rule is the call that applies a changed declaration to it — under the name
            // the stack gave it, with the configuration the template now declares.
            Self::ConfigConfigurationRecorder => put_recorder_configuration(
                ctx,
                region,
                &resource.physical_resource_id,
                declared,
            )
            .await
            .map(Some),
            Self::ConfigDeliveryChannel => put_channel_configuration(
                ctx,
                region,
                &resource.physical_resource_id,
                declared,
            )
            .await
            .map(Some),
            Self::ConfigConfigRule => {
                put_config_rule_configuration(ctx, region, &resource.physical_resource_id, declared)
                    .await
                    .map(Some)
            }
            // `UpdateDomainConfig` "modifies the cluster configuration of the specified
            // Amazon OpenSearch Service domain", and every property of
            // `AWS::OpenSearchService::Domain` that is a member of it can change on a domain
            // that exists — so a changed declaration is applied to the domain the stack
            // created, which keeps its name, its id, its ARN and the address it is reached
            // at, rather than replacing it ([`update_domain`]).
            Self::OpenSearchServiceDomain => update_domain(ctx, region, resource, declared).await,
            // `PutBucketPolicy` "applies an Amazon S3 bucket policy to an Amazon S3
            // bucket", replacing the one the bucket carries, so the call that attached the
            // policy is the call that applies a changed declaration to it.
            Self::S3BucketPolicy => set_bucket_policy(ctx, region, declared).await.map(Some),
            // `PutTableBucketMaintenanceConfiguration` "creates a new maintenance
            // configuration or replaces an existing maintenance configuration for a table
            // bucket", so a changed `UnreferencedFileRemoval` is applied to the table bucket
            // the stack created — which keeps the ARN that is its physical id and everything
            // it holds — rather than replacing it ([`update_table_bucket`]).
            Self::S3TablesTableBucket => {
                update_table_bucket(ctx, region, resource, declared).await
            }
            // `PutTableMaintenanceConfiguration` "creates a new maintenance configuration or
            // replaces an existing maintenance configuration for a table", so a changed
            // `Compaction` or `SnapshotManagement` is applied to the table the stack created —
            // which keeps the ARN that is its physical id and everything it holds — rather
            // than replacing it ([`update_table`]).
            Self::S3TablesTable => update_table(ctx, region, resource, declared).await,
            // Each policy put "attaches a resource-based policy document" to the bucket or the
            // table it addresses, replacing the document that resource carries — so the call
            // that attached the policy is the call that applies a changed declaration to it.
            Self::S3TablesTableBucketPolicy => set_table_bucket_policy(ctx, region, declared)
                .await
                .map(Some),
            Self::S3TablesTablePolicy => {
                Box::pin(set_table_policy(ctx, region, declared)).await.map(Some)
            }
            // Amazon EC2 Auto Scaling's own `UpdateAutoScalingGroup` is the call that
            // "updates the configuration for the specified Auto Scaling group", so a changed
            // declaration reaches the group through it — under the name the group was created
            // with, which is this resource's physical id.
            Self::AutoScalingGroup => {
                update_auto_scaling_group(ctx, region, resource, declared).await
            }
            // `PutScalingPolicy` "creates or updates a scaling policy for an Auto Scaling
            // group", so a changed declaration reaches the policy through the same call that
            // created it, under the name it was created with.
            Self::AutoScalingScalingPolicy => {
                update_scaling_policy(ctx, region, resource, declared).await
            }
            // Each of the three children of a group is stated by one upsert of its own —
            // `PutLifecycleHook`, `PutScheduledUpdateGroupAction` and `PutWarmPool` each
            // "creates or updates" the resource — so a changed declaration reaches the child
            // through the same call that created it, on the group it is already on.
            Self::AutoScalingLifecycleHook => {
                update_lifecycle_hook(ctx, region, resource, declared).await
            }
            Self::AutoScalingScheduledAction => {
                update_scheduled_action(ctx, region, resource, declared).await
            }
            Self::AutoScalingWarmPool => {
                update_warm_pool(ctx, region, resource, declared).await
            }
            // A LAUNCH TEMPLATE is a versioned document: `CreateLaunchTemplateVersion`
            // "creates a new version of a launch template", so a changed declaration of its
            // launch data reaches Amazon EC2 as a new version of the template the stack
            // created — under the `lt-` id that template keeps
            // ([`update_ec2_launch_template`]).
            Self::Ec2LaunchTemplate => {
                update_ec2_launch_template(ctx, region, resource, declared).await
            }
            // Each of these Amazon EC2 types takes a changed property through the call that
            // service publishes for it, so the resource keeps the identifier EC2 minted and
            // the stack reports the change as applied ([`ec2_in_place`]). A property no such
            // call carries is create-only and replaces the resource instead
            // ([`super::template::replacement_properties`]).
            Self::Ec2Vpc => update_ec2_vpc(ctx, region, resource, declared).await,
            Self::Ec2Subnet => update_ec2_subnet(ctx, region, resource, declared).await,
            Self::Ec2SecurityGroup => {
                update_ec2_security_group(ctx, region, resource, declared).await
            }
            // An Amazon EBS VOLUME's own `ModifyVolume` arm is not written here yet, so a
            // changed declaration of one is reported as not applied rather than as a success
            // that dropped the caller's change; its tags are reconciled all the same
            // ([`Self::retag`]), which is the one property a deployment can change without
            // asking anything of that call.
            Self::Ec2Volume if changed_properties(&resource.properties, declared)
                .iter()
                .all(|property| property == "Tags") =>
            {
                Ok(applied_in_place())
            }
            // `UpdateSpendingLimit` "updates an existing spending limit" by the ARN Amazon
            // Braket minted, taking the limit's amount and its period — every property of
            // the type except the device it caps, which replaces the resource instead — so a
            // changed declaration of either reaches the limit the stack created.
            // Amazon ECS's own `UpdateService` "modifies the parameters of a service", so a
            // changed declaration of a member it takes is applied to the service the stack
            // created rather than replacing it.
            Self::EcsService => Box::pin(update_ecs_service(ctx, region, resource, declared))
                .await
                .map(Some),
            // `PutClusterCapacityProviders` sets the WHOLE capacity-provider configuration of
            // the cluster it addresses, so a declaration stating different providers or a
            // different default strategy is that same call with the lists the template now
            // states — the type's update and its create alike.
            Self::EcsClusterCapacityProviderAssociations => {
                put_cluster_capacity_providers(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateTaskSet` changes the one property of a task set that is not fixed when it
            // is made, which is the scale its tasks are kept at
            // ([`ecs_task_sets::update_ecs_task_set`]).
            Self::EcsTaskSet => {
                Box::pin(update_ecs_task_set(ctx, region, resource, declared)).await
            }
            // There is one primary task set per service, so a declaration naming a different
            // task set is `UpdateServicePrimaryTaskSet` again with the one it now names.
            Self::EcsPrimaryTaskSet => {
                update_service_primary_task_set(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // CloudWatch's own `PutMetricAlarm` is documented "Creates or updates an alarm",
            // so a changed declaration reaches that service as the configuration the
            // template now declares, under the name the alarm was created with.
            Self::CloudWatchAlarm => update_metric_alarm(ctx, region, resource, declared)
                .await
                .map(Some),
            // `PutCompositeAlarm` is documented "Creates or updates a composite alarm" the
            // same way, so a changed rule reaches that service under the name the alarm was
            // created with.
            Self::CloudWatchCompositeAlarm => {
                update_composite_alarm(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // The objective's own update, which takes every member of the create but the
            // name; and the grouping configuration's PUT, documented "Creates or updates the
            // grouping configuration for this account", so the call that created it is the
            // call that applies a changed declaration to it. An INSTRUMENTATION CONFIG has no
            // arm here on purpose: "configurations are immutable after creation", so every
            // property of that type replaces the resource rather than changing it.
            Self::ApplicationSignalsServiceLevelObjective => {
                update_slo(ctx, region, resource, declared).await
            }
            Self::ApplicationSignalsGroupingConfiguration => {
                put_grouping_configuration(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            Self::BraketSpendingLimit => update_braket_spending_limit(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateMonitor` takes every member of the create but the monitor's own name — the
            // two caps, the log delivery, the health-event thresholds and the configuration state
            // — beside the difference the observed resource set changed by, so a changed
            // declaration reaches the monitor the stack created rather than replacing it
            // ([`internetmonitor_monitors`]). Boxed, as the arms that reach a service through
            // another of this emulator's own are.
            Self::InternetMonitorMonitor => {
                Box::pin(update_internetmonitor_monitor(
                    ctx, region, resource, declared,
                ))
                .await
                .map(Some)
            }
            // `UpdateApplication` takes the author, the description, the home page, the labels
            // and the readme of an application that exists, so a changed declaration of one of
            // them reaches the published application rather than replacing it
            // ([`serverlessrepo_applications`]). Boxed, as the arms that reach a service
            // through another of this emulator's own are.
            Self::ServerlessRepoApplication => {
                Box::pin(update_serverlessrepo_application(
                    ctx, region, resource, declared,
                ))
                .await
            }
            // A workspace's alias, its alert manager definition, its two logging configurations
            // and its workspace configuration are each written by a call of that service's own,
            // so a changed declaration of one reaches the workspace rather than replacing it; a
            // detector's and a namespace's own PUT takes every property of its create but the
            // ones that address it; and `PutResourcePolicy` is documented "Creates or updates a
            // resource-based policy", so the call that created the attachment applies a changed
            // document to it ([`aps_resources`]). Each arm is BOXED, as the arms that reach a
            // service through another of this emulator's own are.
            Self::ApsWorkspace => Box::pin(update_aps_workspace(ctx, region, resource, declared))
                .await
                .map(Some),
            Self::ApsAnomalyDetector => {
                Box::pin(update_aps_anomaly_detector(ctx, region, resource, declared))
                    .await
                    .map(Some)
            }
            Self::ApsResourcePolicy => {
                Box::pin(update_aps_resource_policy(ctx, region, resource, declared))
                    .await
                    .map(Some)
            }
            Self::ApsRuleGroupsNamespace => {
                Box::pin(update_aps_rule_groups_namespace(
                    ctx, region, resource, declared,
                ))
                .await
                .map(Some)
            }
            // `UpdateBudget` takes the whole budget under the name it is keyed by, and
            // `UpdateBudgetAction` an action's configuration beside the pair that addresses
            // it, so a changed declaration of either reaches the resource rather than
            // replacing it ([`budgets`]).
            Self::BudgetsBudget => update_budgets_budget(ctx, region, resource, declared)
                .await
                .map(Some),
            Self::BudgetsAction => update_budgets_action(ctx, region, resource, declared)
                .await
                .map(Some),
            // `PutResourcePolicy` attaches the document to the ARN it names whether or not
            // one is attached already, so the call that created an `AWS::SMSVOICE::
            // ResourcePolicy` is the call that applies a changed declaration to it. Every
            // other `AWS::SMSVOICE::*` type answers `Ok(None)`: that service changes a
            // configuration set's defaults, a protect configuration's deletion protection and
            // an RCS agent's channel through calls this emulator serves no provisioning path
            // for yet, so a changed declaration of one is reported as NOT applied rather than
            // as a success that dropped it.
            Self::SmsVoiceResource(sms_voice::Resource::Policy) => {
                update_sms_voice_resource_policy(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            Self::SmsVoiceResource(_) => Ok(None),
            // Each type of the AWS Resilience Hub V2 family has an `Update…` of its own, which
            // reconfigures the resource the stack created by the identity the stack published —
            // so a changed declaration of any member those calls take is applied to that
            // resource rather than replacing it. The tags of the three taggable ones travel
            // separately ([`Self::retag`]). Boxed, as the arms that reach a service through
            // another of this emulator's own are.
            Self::ResilienceHubV2(resource_kind) => Box::pin(update_resiliencehubv2_resource(
                ctx,
                region,
                resource_kind,
                resource,
                declared,
            ))
            .await
            .map(Some),
            // `UpdateDomain` and `UpdateProject` each reconfigure the Amazon DataZone resource
            // the stack created by the identity the stack published, so a changed declaration
            // of any member those calls take is applied to that resource rather than replacing
            // it. The two PROFILES answer `Ok(None)`: this emulator's Amazon DataZone serves
            // no update of either yet, so a changed declaration of one is reported as NOT
            // applied rather than as a success that dropped it. A domain's tags travel
            // separately ([`Self::retag`]). Boxed, as the arms that reach a service through
            // another of this emulator's own are.
            Self::DataZoneResource(resource_kind) => Box::pin(update_datazone_resource(
                ctx,
                region,
                resource_kind,
                resource,
                declared,
            ))
            .await,
            // `UpdateStage` changes the stage a stack created by the ARN that service minted,
            // taking a new name and a new auto-participant-recording configuration, and
            // `UpdateIngestConfiguration` changes the stage an ingest configuration is
            // attached to — so a changed declaration of one of those reaches the resource
            // rather than replacing it. The other three real-time kinds answer `Ok(None)`:
            // that service publishes no update of an encoder configuration, a public key or a
            // storage configuration at all, so a changed declaration of one is reported as NOT
            // applied rather than as a success that dropped it. Boxed, as the arms that reach a
            // service through another of this emulator's own are.
            Self::IvsRealTimeResource(resource_kind) => {
                Box::pin(update_ivs_realtime_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                ))
                .await
            }
            // `UpdateChannel` takes a channel's `arn` with every member its create took bar the
            // tags, and `UpdatePlaybackRestrictionPolicy` takes a policy's `arn` with its two
            // allow-lists, its strict-origin flag and a new name — so a changed declaration of
            // either reaches the resource rather than replacing it. The other three low-latency
            // kinds answer `Ok(None)`: that service publishes no update of a stream key, a
            // playback key pair or a recording configuration at all, so a changed declaration of
            // one is reported as NOT applied rather than as a success that dropped it. Boxed, as
            // the arms that reach a service through another of this emulator's own are.
            Self::IvsResource(resource_kind) => {
                Box::pin(update_ivs_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                ))
                .await
            }
            // `UpdateRoom` takes a room's `identifier` — the ARN that service minted — with a
            // new name, message limits, review handler and logging configurations, and
            // `UpdateLoggingConfiguration` takes a configuration's `identifier` with a new name
            // and destination — so a changed declaration of either reaches the resource rather
            // than replacing it. Boxed, as the arms that reach a service through another of
            // this emulator's own are.
            Self::IvsChatResource(resource_kind) => {
                Box::pin(update_ivschat_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                ))
                .await
            }
            // `UpdateChannelGroup` changes a group's description, `UpdateChannel` a channel's
            // description and its CMAF-only configurations, and `UpdateOriginEndpoint` the
            // whole packaging configuration of an endpoint — and either POLICY is re-put by the
            // same call that created it. So a changed declaration of any of the five reaches
            // the resource rather than replacing it. Boxed, as the arms that reach a service
            // through another of this emulator's own are.
            Self::MediaPackageV2Resource(resource_kind) => {
                Box::pin(update_mediapackagev2_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                ))
                .await
            }
            // `UpdateInvestigationGroup` "updates the configuration of the specified
            // investigation group" by the ARN Amazon CloudWatch investigations minted, taking
            // the role it gathers data as, its encryption configuration, its tag key
            // boundaries, its chat channels, its CloudTrail flag and its cross-account
            // configurations — every property of the type but the two its create alone fixes,
            // which replace the resource instead — so a changed declaration of one reaches the
            // group the stack created. The group's resource POLICY is a call of its own, which
            // the same arm makes ([`update_investigation_group`]).
            Self::AiOpsInvestigationGroup => {
                update_investigation_group(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateBuild` and `UpdateScript` each change the resource the stack created by
            // the id Amazon GameLift Servers minted for it: a build's name and version, and a
            // script's name, version and content source, are what those calls take — so a
            // declaration restating one of them is applied to the build or the script rather
            // than replacing it. Every other property of either type is fixed when the
            // resource is made ([`super::template::replacement_properties`]).
            Self::GameLiftBuild => Box::pin(update_gamelift_build(ctx, region, resource, declared))
                .await
                .map(Some),
            Self::GameLiftScript => {
                Box::pin(update_gamelift_script(ctx, region, resource, declared))
                    .await
                    .map(Some)
            }
            // Each `Update…` that service publishes for a game-hosting type takes the handle
            // it addresses the resource by with the members the declaration now states: an
            // alias's name, description and routing strategy, a fleet's attributes, and a
            // queue's and a matchmaking configuration's whole configuration. A custom location
            // and a matchmaking rule set have no update at all, so a changed declaration of
            // either replaces the resource ([`super::template::replacement_properties`]).
            Self::GameLiftEstate(resource_kind) => Box::pin(update_gamelift_estate_resource(
                ctx,
                region,
                resource_kind,
                resource,
                declared,
            ))
            .await,
            // Amazon AppStream 2.0 publishes an `Update…` for three of the seven types of its
            // application-and-identity estate: `UpdateApplication` carries an application's
            // launch details, icon, app block and the attributes a declaration asks to be
            // taken off it; `UpdateEntitlement` an entitlement's description, visibility and
            // attributes; and `UpdateDirectoryConfig` a Directory Config object's
            // organizational units, service account and certificate-based authentication. An
            // app block, a user and either binding have no update at all, so a changed
            // declaration of one of those replaces the resource
            // ([`super::template::replacement_properties`]).
            Self::AppStreamEstate(resource_kind) => {
                Box::pin(update_appstream_estate_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                ))
                .await
            }
            // Either `Update…` of AWS Direct Connect renames the resource the stack created,
            // by the identifier that service minted for it — the one thing either call
            // changes — so a declaration stating another name is applied to the gateway or
            // the group rather than replacing it. Every other property of either type is
            // fixed when the resource is made ([`super::template::replacement_properties`]).
            Self::DirectConnectGateway => {
                update_direct_connect_gateway(ctx, region, resource, declared).await
            }
            Self::DirectConnectResiliencyGroup => {
                update_resiliency_group(ctx, region, resource, declared).await
            }
            // Each `Update…` takes the resource's whole declared configuration by the ARN
            // that service minted for it, the name included — so a changed declaration is
            // applied to that dashboard or report rather than replacing it. Their tags travel
            // separately ([`Self::retag`]).
            Self::BcmDashboard => update_bcm_dashboard(ctx, region, resource, declared)
                .await
                .map(Some),
            Self::BcmScheduledReport => {
                update_bcm_scheduled_report(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateEnvironment` reconfigures the environment the stack created, by the name
            // Amazon MWAA knows it by, taking every member of the create but the ones fixed
            // when an environment is made — which replace the resource instead — so a changed
            // declaration is applied to that environment rather than replacing it.
            Self::MwaaEnvironment => update_mwaa_environment(ctx, region, resource, declared).await,
            // `UpdateApplication` ("updates a specified application") is the one call that
            // changes an application Amazon EMR Serverless already holds, and every property of
            // `AWS::EMRServerless::Application` but its name, its engine type and its tags is a
            // member of it — so a changed declaration of one is applied to the application the
            // stack created, which keeps the `applicationId` that service minted.
            Self::EmrServerlessApplication => {
                update_emr_serverless_application(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateApplication` is the one call that changes a Managed Service for Apache Flink
            // application that already exists — "Managed Service for Apache Flink updates the
            // ApplicationVersionId each time you update your application" — and it takes each
            // configuration member at the member its own `*Update` structure spells it with, so a
            // changed declaration of one is applied to the application the stack created, which
            // keeps the ARN and the `CreateTimestamp` it was created with. Boxed, as the arms
            // that reach a service through another of this emulator's own are. A SNAPSHOT has no
            // update at all: it is the state of one run, so a changed declaration of one is
            // reported as not applied.
            Self::KinesisAnalyticsV2Resource(
                kinesisanalyticsv2_applications::Resource::Application,
            ) => {
                Box::pin(update_kinesisanalyticsv2_application(
                    ctx, region, resource, declared,
                ))
                .await
            }
            // The single sign-on flag is the one property of either Directory Service
            // directory type a call of that service changes in place (`EnableSso` /
            // `DisableSso`); every other property is create-only, so a changed declaration of
            // one replaces the directory instead of reaching here.
            Self::DirectoryServiceDirectory(kind) => {
                update_ds_directory(ctx, region, kind, resource, declared).await
            }

            // `UpdateApi` ("updates an Api resource") is the one call that changes an api API
            // Gateway v2 already holds, and every property of
            // `AWS::ApiGatewayV2::Api` but its protocol, its definition and its tags is a
            // member of it — so a changed declaration of one is applied to the api the stack
            // created, which keeps the `ApiId` that service minted and the endpoint it serves
            // the api on, rather than replacing it. A declaration carrying a DEFINITION is
            // applied by `ReimportApi` instead, which puts that definition over the same api
            // ([`update_apigatewayv2_api`]).
            // BOXED, for the reason the other heavy arms of this match are: the call's future
            // is the owning service's whole handler, and holding one of those inline in this
            // match's state machine is what takes a deployment past the thread's stack.
            Self::ApiGatewayV2Api => {
                Box::pin(update_apigatewayv2_api(ctx, region, resource, declared)).await
            }
            // Each of the resources that live INSIDE an api has its own patch, addressed by
            // the api that holds it and the identifier that service minted for it, and taking
            // the same members its create does — so a changed declaration of an integration,
            // a route, a stage, a deployment or an authorizer is applied to the resource the
            // stack created rather than refused ([`update_apigatewayv2_child`]). Boxed for the
            // reason the api's own arm above is.
            Self::ApiGatewayV2Integration => {
                Box::pin(update_apigatewayv2_child(
                    ctx,
                    region,
                    resource,
                    declared,
                    &APIGATEWAYV2_INTEGRATION_CHILD,
                ))
                .await
            }
            Self::ApiGatewayV2Route => {
                Box::pin(update_apigatewayv2_child(
                    ctx,
                    region,
                    resource,
                    declared,
                    &APIGATEWAYV2_ROUTE_CHILD,
                ))
                .await
            }
            Self::ApiGatewayV2Stage => {
                Box::pin(update_apigatewayv2_child(
                    ctx,
                    region,
                    resource,
                    declared,
                    &APIGATEWAYV2_STAGE_CHILD,
                ))
                .await
            }
            // A DEPLOYMENT is one of them too: `UpdateDeployment` ("updates a Deployment")
            // takes the deployment's description by the api and the identifier that service
            // minted for it, so a declaration describing the deployment differently is
            // applied to the deployment the stack already has — which keeps its
            // `DeploymentId`, so the stage pinned to it stays pinned and goes on serving the
            // configuration that deployment froze. A declaration that names another api or
            // another stage is create-only
            // ([`super::super::template::replacement_properties`]), so such a change replaces
            // the deployment instead of reaching here.
            Self::ApiGatewayV2Deployment => {
                Box::pin(update_apigatewayv2_child(
                    ctx,
                    region,
                    resource,
                    declared,
                    &APIGATEWAYV2_DEPLOYMENT_CHILD,
                ))
                .await
            }
            Self::ApiGatewayV2Authorizer => {
                Box::pin(update_apigatewayv2_child(
                    ctx,
                    region,
                    resource,
                    declared,
                    &APIGATEWAYV2_AUTHORIZER_CHILD,
                ))
                .await
            }
            // The three that say what a route replies have their own patches too
            // (`UpdateIntegrationResponse`, `UpdateRouteResponse`, `UpdateModel`), each
            // addressed by the api, the parent that holds the resource and the identifier
            // that service minted for it, and each taking the same members its create does.
            // Boxed for the reason the arms above are.
            Self::ApiGatewayV2IntegrationResponse => {
                Box::pin(update_apigatewayv2_child(
                    ctx,
                    region,
                    resource,
                    declared,
                    &APIGATEWAYV2_INTEGRATION_RESPONSE_CHILD,
                ))
                .await
            }
            Self::ApiGatewayV2RouteResponse => {
                Box::pin(update_apigatewayv2_child(
                    ctx,
                    region,
                    resource,
                    declared,
                    &APIGATEWAYV2_ROUTE_RESPONSE_CHILD,
                ))
                .await
            }
            Self::ApiGatewayV2Model => {
                Box::pin(update_apigatewayv2_child(
                    ctx,
                    region,
                    resource,
                    declared,
                    &APIGATEWAYV2_MODEL_CHILD,
                ))
                .await
            }
            // `PutRoutingRule` ("puts a routing rule") is the one call that changes a routing
            // rule the custom domain name already holds, and it takes every property of
            // `AWS::ApiGatewayV2::RoutingRule` but the domain name that addresses it — so a
            // changed priority, condition set or action list is applied to the rule the stack
            // created, which keeps the id and the ARN that service minted, rather than
            // replacing it. Boxed for the reason the arms above are.
            Self::ApiGatewayV2RoutingRule => {
                Box::pin(update_apigatewayv2_routing_rule(
                    ctx, region, resource, declared,
                ))
                .await
                .map(Some)
            }
            // `UpdateVpcLink` is the one call that changes a VPC link that exists, and the one
            // member it takes besides the id is the link's name — so a changed name is applied
            // to the link the stack created, which keeps the id API Gateway v2 minted, rather
            // than replacing it. Every other property of the type is create-only
            // (`crate::state::template::replacement_properties`). Boxed for the reason the arms
            // above are.
            Self::ApiGatewayV2VpcLink => {
                Box::pin(update_apigatewayv2_vpc_link(ctx, region, resource, declared))
                    .await
                    .map(Some)
            }
            // `UpdatePortalProduct` is the one call that changes a portal product that
            // exists, and it takes every property of the type but its tags — so a changed
            // name, description or display order is applied to the product the stack created,
            // which keeps the id API Gateway v2 minted. Boxed for the reason the arms above
            // are.
            Self::ApiGatewayV2PortalProduct => {
                Box::pin(update_apigatewayv2_portal_product(
                    ctx, region, resource, declared,
                ))
                .await
                .map(Some)
            }
            // The overrides are applied by the same patches the create makes, onto the
            // resources API Gateway v2 manages for the api — so an edited override reaches
            // the managed stage, route or integration rather than being dropped. Boxed for
            // the reason the arms above are.
            Self::ApiGatewayV2ManagedOverrides => {
                Box::pin(update_apigatewayv2_managed_overrides(
                    ctx, region, resource, declared,
                ))
                .await
                .map(Some)
            }
            // Each `Update…` takes the entity's whole declared configuration by the id Amplify
            // UI Builder minted for it, in the app environment that is fixed when the entity
            // is made — a declaration restating either replaces the resource instead — so a
            // changed declaration is applied to that entity rather than replacing it.
            Self::AmplifyUiBuilderComponent => {
                update_ui_entity(ctx, region, UiEntity::Component, resource, declared).await
            }
            Self::AmplifyUiBuilderForm => {
                update_ui_entity(ctx, region, UiEntity::Form, resource, declared).await
            }
            Self::AmplifyUiBuilderTheme => {
                update_ui_entity(ctx, region, UiEntity::Theme, resource, declared).await
            }
            // `UpdateApp` takes the app's whole declared configuration by the id AWS Amplify
            // minted for it, the app's name included, so a changed declaration is applied to
            // that app rather than replacing it.
            Self::AmplifyApp => update_amplify_app(ctx, region, resource, declared).await,
            // `UpdateBranch` takes the branch's whole declared configuration by the app and the
            // name it was created under, so a changed declaration is applied to that branch
            // rather than replacing it. (A re-declared app or name replaces the resource
            // instead: both are [`super::template::replacing_properties`] of this type.)
            Self::AmplifyBranch => update_amplify_branch(ctx, region, resource, declared).await,
            // What a MemoryDB group's own service can change reaches it: a parameter group's
            // declared values, and a subnet group's description and subnets
            // ([`memorydb_groups::update_memorydb_group`]).
            Self::MemoryDbGroup(group) => {
                update_memorydb_group(ctx, region, group, resource, declared).await
            }
            // What each access-control type's own service can change reaches it: a user's
            // access string and authentication mode, and an ACL's membership as the two
            // difference lists `UpdateACL` takes
            // ([`memorydb_access::update_memorydb_access`]). Boxed, as the arms that reach a
            // service through another of this emulator's own are.
            Self::MemoryDbAccess(access) => {
                Box::pin(update_memorydb_access(ctx, region, access, resource, declared)).await
            }
            // `UpdateDomain` reconfigures the domain the stack created, by the name Amazon
            // Connect Customer Profiles knows it by, taking every property of the type but
            // that name — so a changed declaration is applied to that domain rather than
            // replacing it. Its tags travel separately ([`Self::retag`]).
            Self::CustomerProfilesDomain => {
                update_customer_profiles_domain(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateTemplate` reconfigures the template a stack created and `UpdateCase`
            // rewrites a case's field values, each by the identifiers the resource's own ARN
            // carries — so a changed declaration of one of those properties is applied to the
            // resource rather than replacing it. A DOMAIN and a RELATED ITEM have no such
            // call at all, which is why a changed declaration of either replaces the resource
            // ([`super::super::template::replacement_properties`]).
            // BOXED for the reason the other heavy arms of this match are.
            Self::CasesResource(resource_kind) => {
                Box::pin(cases_resources::update_cases_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                ))
                .await
            }
            // `UpdateConnectorProfile` re-configures the connector profile the stack created, by
            // the name Amazon AppFlow holds it under, taking the connection mode and the whole
            // `connectorProfileConfig` — so a changed declaration of one of those is applied to
            // that profile rather than replacing it. (The type publishes no `Tags` property, so
            // it has no arm in [`Self::retag`].)
            // BOXED, for the reason the other heavy arms of this match are: the call's future is
            // the owning service's whole handler — which here makes a nested call of its own, to
            // the service that holds the profile's credentials — and holding one of those inline
            // in this match's state machine is what takes a deployment past the thread's stack.
            Self::AppFlowConnectorProfile => {
                Box::pin(update_appflow_connector_profile(ctx, region, resource, declared))
                    .await
                    .map(Some)
            }
            // `UpdateFlow` re-defines the flow the stack created, by the name Amazon AppFlow
            // holds it under, taking the whole definition and a new description — so a changed
            // declaration of one of those is applied to that flow rather than replacing it, and
            // the status the declaration asks for is applied with that service's own `StartFlow`
            // and `StopFlow`. (Its tags travel separately, through [`Self::retag`].) BOXED for
            // the reason the arm above is.
            Self::AppFlowFlow => Box::pin(update_appflow_flow(ctx, region, resource, declared))
                .await
                .map(Some),
            // `UpdateConnectorRegistration` re-points the connector the stack registered, by the
            // label Amazon AppFlow holds it under, taking a new description and the whole
            // `connectorProvisioningConfig` — so a changed declaration of one of those is applied
            // to that registration rather than replacing it, and the ARN the type publishes stays
            // the one the register answered. (The type publishes no `Tags` property, so it has no
            // arm in [`Self::retag`].) BOXED for the reason the arm above is.
            Self::AppFlowConnector => {
                Box::pin(update_appflow_connector(ctx, region, resource, declared))
                    .await
                    .map(Some)
            }
            // `UpdateDataIntegration` renames and re-describes the data integration the stack
            // created, by the `Identifier` Amazon AppIntegrations knows it by — so a changed
            // name or description is applied to that integration rather than replacing it.
            // (Every other property is a member of the create alone, which is why a
            // declaration restating one replaces the resource; its tags travel separately
            // ([`Self::retag`]).)
            Self::AppIntegrationsDataIntegration => {
                update_appintegrations_data_integration(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateApplication` re-configures the application the stack created, by the `Arn`
            // Amazon AppIntegrations minted for it, taking everything about one but its
            // NAMESPACE, and `UpdateEventIntegration` re-describes the event integration the
            // stack created, by its own name — so a changed declaration of one of those members
            // is applied to the resource rather than replacing it. (Either type's tags travel
            // separately, through [`Self::retag`].) BOXED, for the reason the heavy arms above
            // are.
            Self::AppIntegrationsResource(kind) => Box::pin(update_appintegrations_resource(
                ctx, region, kind, resource, declared,
            ))
            .await
            .map(Some),
            // `UpdateRule` reconfigures the retention rule the stack created, by the
            // identifier Recycle Bin minted for it, taking the description, the retention
            // period and either resource selection — so a changed declaration of one of those
            // is applied to that rule rather than replacing it. Its tags travel separately
            // ([`Self::retag`]).
            Self::RbinRule => update_rbin_rule(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateResourceShare` reconfigures the share the stack created, by the ARN RAM
            // minted for it, taking its name and whether external principals may be
            // associated with it; what the share SHARES and the permissions attached to it
            // travel on that service's own associate and disassociate calls, which the same
            // arm makes. Its tags travel separately ([`Self::retag`]).
            Self::RamResourceShare => update_ram_resource_share(ctx, region, resource, declared)
                .await
                .map(Some),
            // `CreatePermissionVersion` writes the policy the template now declares as the
            // permission's new DEFAULT version, which is how RAM changes the policy a managed
            // permission that exists carries. Its tags travel separately ([`Self::retag`]).
            Self::RamPermission => update_ram_permission(ctx, region, resource, declared)
                .await
                .map(Some),
            // What the calls Amazon Kinesis Video Streams publishes for a resource that EXISTS
            // can change reaches it: a stream's retention window through `UpdateDataRetention`
            // and a channel's message retention window through `UpdateSignalingChannel`, each
            // addressed with the `CurrentVersion` that service keeps for the resource
            // ([`kinesis_video::update_kinesis_video_resource`]). Its tags travel separately
            // ([`Self::retag`]).
            // BOXED, as the other heavy arms of this match are: the call's future is the owning
            // service's whole handler, and holding one inline in this match's state machine is
            // what takes a deployment past the thread's stack.
            Self::KinesisVideoResource(kind) => {
                Box::pin(update_kinesis_video_resource(
                    ctx, region, kind, resource, declared,
                ))
                .await
            }
            // `UpdateLifecyclePolicy` reconfigures the lifecycle policy the stack created, by the
            // id Amazon Data Lifecycle Manager minted for it, taking its description, its
            // activation state, the role it runs under and its whole configuration — so a changed
            // declaration of one of those is applied to that policy rather than replacing it. Its
            // tags travel separately ([`Self::retag`]).
            Self::DlmLifecyclePolicy => update_dlm_lifecycle_policy(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateRunGroup` reconfigures the run group the stack created, by the id AWS
            // HealthOmics minted for it, taking its name and each of the four caps it enforces
            // — so a changed declaration of any of them is applied to that group rather than
            // replacing it. Its tags travel separately ([`Self::retag`]).
            Self::OmicsRunGroup => update_omics_run_group(ctx, region, resource, declared)
                .await
                .map(Some),
            // Each of the other four `AWS::Omics::*` types has an `Update…` of its own — a
            // store's and a cache's name and description, a workflow's name, description and
            // storage, a version's description and storage — addressed by the identity that
            // service minted, so a changed declaration of one of those members is applied to the
            // resource that exists rather than replacing it. A REFERENCE STORE has no such call
            // at all, which that arm answers `None` for, exactly as a type with no arm here
            // does. Their tags travel separately ([`Self::retag`]). Boxed, as the arms that
            // reach a service through another of this emulator's own are.
            Self::OmicsResource(resource_kind) => {
                Box::pin(update_omics_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                ))
                .await
            }
            // Each entity's own `Update…` reconfigures the one the stack created, by the ARN
            // AWS Network Security Manager minted for it, taking the description and the
            // configuration or associations it enforces — so a changed declaration of one of
            // those is applied to that entity rather than replacing it. (Its tags have no arm
            // in [`Self::retag`]: that service changes them through its own
            // `TagResource`/`UntagResource`, which no arm calls yet, so a changed tag set
            // replaces the entity — see [`template::replacement_properties`].)
            Self::NetworkSecurityManagerEntity(entity) => {
                update_entity(ctx, region, entity, resource, declared)
                    .await
                    .map(Some)
            }
            // Each `AWS::NetworkManager::*` OBJECT's own `Update…` reconfigures the one the
            // stack created, addressed by the identity the stack published, taking the members
            // that call declares — so a changed declaration of one of them is applied to that
            // object rather than replacing it. The three BINDINGS have no such call at all, so
            // that arm reports nothing applied for one and a changed declaration replaces it
            // ([`template::replacement_properties`]); so does a changed tag set, which that
            // service writes through its own `TagResource`/`UntagResource` and no arm here
            // calls yet.
            Self::NetworkManagerResource(kind) => {
                Box::pin(update_network_manager_resource(
                    ctx, region, kind, resource, declared,
                ))
                .await
            }
            // `UpdateHypervisor` reconfigures the hypervisor the stack imported, by the ARN
            // Backup Gateway minted for it, taking the host, the credentials, the name and the
            // log group — so a changed declaration of one of those is applied to that
            // hypervisor rather than replacing it. Its tags travel separately
            // ([`Self::retag`]).
            Self::BackupGatewayHypervisor => {
                update_backup_gateway_hypervisor(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateAnalyzer` reconfigures the analyzer the stack created, by the name it was
            // created under, taking the configuration alone — and the analyzer's own inline
            // archive rules are reconciled beside it, each through the call that adds, restates
            // or removes one. `UpdateArchiveRule` restates the criteria of a rule declared as a
            // resource of its own. So a changed declaration of either reaches that service
            // rather than replacing the resource; the analyzer's tags travel separately
            // ([`Self::retag`]).
            Self::AccessAnalyzerResource(kind) => {
                update_access_analyzer_resource(ctx, region, kind, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateGraph` reconfigures the graph the stack created, by the id Neptune
            // Analytics minted for it, taking the memory it is provisioned with and its two
            // flags — so a changed declaration of one of those is applied to that graph rather
            // than replacing it. Its tags travel separately ([`Self::retag`]). (A SNAPSHOT has
            // no arm: that service publishes no call that changes a snapshot's configuration,
            // and the one property of that type a deployment can change without replacing it
            // is its tags, which travel there too.)
            Self::NeptuneGraphGraph => update_neptune_graph(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateNamespace` reconfigures the namespace the stack created, by the name it was
            // created under, taking the admin credentials, the encryption keys, the IAM roles
            // and the log exports; `UpdateWorkgroup` reconfigures the workgroup the same way,
            // taking its compute, its ceiling, its port, its two flags, its subnets, its
            // security groups, its database settings and its price-performance target. So a
            // changed declaration of one of those reaches the resource rather than replacing
            // it. (A SNAPSHOT has no arm: that service's own `UpdateSnapshot` is not served
            // here, so a changed retention replaces the snapshot, whose create carries it.)
            Self::RedshiftServerlessNamespace => {
                update_redshift_serverless_namespace(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            Self::RedshiftServerlessWorkgroup => {
                update_redshift_serverless_workgroup(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateDestination` "updates the specified destination of the specified
            // Firehose stream", and "the target Firehose stream remains active while the
            // configurations are updated" — so a declaration stating the stream's
            // destination differently is applied to the stream the stack created, which
            // keeps its name, its ARN and the source it reads, rather than replacing it
            // ([`firehose_delivery_streams::update_delivery_stream`]).
            Self::FirehoseDeliveryStream => {
                update_delivery_stream(ctx, region, resource, declared).await
            }
            // Every setting of an Amazon ECR repository that service can write on a
            // repository that exists has a call of its own — its lifecycle policy through
            // `PutLifecyclePolicy`, its resource-based policy through `SetRepositoryPolicy`,
            // its tag mutability and its scanning configuration through their own puts — so a
            // changed declaration is applied to the repository the stack created, which keeps
            // its name, its ARN and its URI, rather than replacing it
            // ([`update_repository`]). Its tags travel separately
            // ([`Self::retag`]).
            Self::EcrRepository => update_repository(ctx, region, resource, declared).await,
            // And the registry's own signing configuration through the PUT that wrote it,
            // documented "Creates or updates the registry's signing configuration": the call
            // that created it is the call that applies a changed declaration to it, and the
            // registry holds one, so the configuration in force is replaced rather than
            // doubled.
            Self::EcrSigningConfiguration => {
                put_signing_configuration(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // And the registry's scanning configuration through the PUT that wrote it,
            // documented "Creates or updates the scanning configuration for your private
            // registry": the call that created it is the call that applies a changed declaration
            // to it, and the registry holds one, so the configuration in force is replaced rather
            // than doubled.
            Self::EcrRegistryScanningConfiguration => {
                put_registry_scanning_configuration(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // A repository creation template takes a new value for every property but the prefix
            // it is keyed by: `UpdateRepositoryCreationTemplate` carries all of them, so a changed
            // declaration reaches the template the stack registered rather than replacing it.
            Self::EcrRepositoryCreationTemplate => {
                update_repository_creation_template(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // ...and each registry-wide document through the PUT that wrote it, which is the one
            // call that writes it: the document in force is replaced rather than doubled.
            Self::EcrRegistryPolicy => put_registry_policy(ctx, region, resource, declared)
                .await
                .map(Some),
            Self::EcrReplicationConfiguration => {
                put_replication_configuration(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateConfigurationManager` takes the `ManagerArn` Quick Setup minted together
            // with a new name and description — everything that call can change on a manager
            // that exists — so a changed declaration of either reaches the manager the stack
            // created rather than replacing it. Its DEFINITIONS are not members of that call at
            // all, which is why a declaration restating them replaces the resource
            // ([`super::template::replacement_properties`]); its tags travel separately
            // ([`Self::retag`]).
            Self::SsmQuickSetupConfigurationManager => {
                update_configuration_manager(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // Every other type's in-place update is its own entry here, exactly as its
            // create and delete are: until one is written, nothing is asked of the owning
            // service and the deployment says so.
            // `UpdateSuiteDefinition` takes the suite's id together with its WHOLE
            // configuration — the same document the create carried — so a changed declaration
            // reaches the suite AWS IoT Core Device Advisor already holds rather than replacing
            // it, and that service allocates the new version label.
            Self::IotCoreDeviceAdvisorSuiteDefinition => {
                update_suite_definition(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateAssetModel` takes the model's id together with its WHOLE definition — its
            // name, description, external id, property definitions, hierarchies and composite
            // models — so a changed declaration of any of them reaches the model IoT SiteWise
            // already holds rather than replacing it. The KIND of model is not a member of that
            // call at all, which is why a declaration restating it replaces the resource
            // ([`super::super::template::replacement_properties`]); its tags travel separately
            // ([`Self::retag`]).
            Self::IotSiteWiseAssetModel => update_asset_model(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateServiceNetwork` takes the network's `authType` and nothing else, and
            // `UpdateAccessLogSubscription` takes the subscription's destination and nothing
            // else, so a changed declaration of either reaches the resource Amazon VPC Lattice
            // already holds rather than replacing it. Every other property of either type is
            // create-only ([`super::super::template::replacement_properties`]).
            Self::VpcLatticeServiceNetwork => {
                update_vpc_lattice_service_network(ctx, region, resource, declared).await
            }
            Self::VpcLatticeAccessLogSubscription => {
                update_vpc_lattice_access_log_subscription(ctx, region, resource, declared).await
            }
            // AWS Backup publishes no `UpdateBackupVault`: what a vault that exists can be
            // given a new value for is exactly the three configurations its own calls carry —
            // its lock, its resource policy and its notifications — so a changed declaration
            // of any of them reaches the vault AWS Backup already holds rather than replacing
            // it. Its name and its encryption key are create-only
            // ([`super::super::template::replacement_properties`]), and its tags travel
            // through [`Self::retag`].
            Self::BackupVault => update_backup_vault(ctx, region, resource, declared).await,
            // Each of the other five AWS Backup resources is reached through the one call of
            // that service that rewrites it — `UpdateReportPlan`, `UpdateRestoreTestingPlan`,
            // `UpdateRestoreTestingSelection`, `UpdateTieringConfiguration` — and an air-gapped
            // VAULT, which that service publishes no update of, through the two calls that
            // carry its resource policy and its notifications
            // ([`backup_resources::update_backup_resource`]). Every other property of each type
            // is create-only, and their tags travel through [`Self::retag`]. BOXED for the
            // reason the other heavy arms of this match are.
            Self::BackupResource(resource_kind) => {
                Box::pin(update_backup_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                ))
                .await
            }
            // A LEGAL HOLD takes no in-place change but its TAGS, for the reason that arm
            // records ([`backup_legal_holds::update_backup_legal_hold`]): that service
            // publishes no update of a hold, so every other property is create-only and a
            // declaration restating one replaces the hold instead of reaching here.
            Self::BackupLegalHold => update_backup_legal_hold(resource, declared),
            // `UpdatePackageGroup` takes a package group's contact information and its
            // description, and `UpdatePackageGroupOriginConfiguration` its origin restrictions,
            // so a changed declaration of any of them reaches the group CodeArtifact already
            // holds rather than replacing it. The domain it lives in and the pattern that
            // identifies it are members of neither call, so a declaration stating either
            // differently is create-only
            // ([`super::super::template::replacement_properties`]), and its tags travel
            // separately, through [`Self::retag`].
            Self::CodeArtifactPackageGroup => {
                update_codeartifact_package_group(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // `UpdateProject` "changes the settings of a build project": every property of an
            // `AWS::CodeBuild::Project` that the create carries is a member of it too, each
            // one the replacement for the setting it names, so a changed declaration reaches
            // the project CodeBuild already holds — under the name it was created with, which
            // is this resource's physical id and what its `Ref` publishes — rather than
            // replacing it. The project's NAME is the one property that call cannot change
            // ("You cannot change a build project's name"), so a declaration restating it
            // replaces the project instead ([`super::super::template::name_is_create_only`]).
            // Its tags travel in that same call, CodeBuild publishing no tagging call of its
            // own, which is why there is no `retag` arm for this type
            // ([`update_codebuild_project`]).
            Self::CodeBuildProject => update_codebuild_project(
                ctx,
                region,
                resource,
                declared,
                propagated,
            )
            .await
            .map(Some),
            // Every property of an `AWS::Batch::JobQueue` that `UpdateJobQueue` takes a
            // member for — its priority, its state, its scheduling policy and the three
            // ordered lists — is applied to the queue AWS Batch already holds, addressed by
            // the ARN this resource publishes, so the queue keeps that ARN and nothing that
            // reads it is invalidated ([`batch_in_place::update_batch_job_queue`]). Its name
            // and its `JobQueueType` are members of that call at no point, so a declaration
            // restating either replaces the queue instead
            // ([`super::super::template::replacement_properties`],
            // [`super::super::template::name_is_create_only`]); its tags travel separately
            // ([`Self::retag`]).
            Self::BatchJobQueue => {
                update_batch_job_queue(ctx, region, resource, declared).await
            }
            // The same reading of the other two Batch types whose configuration that service
            // can rewrite where it stands: `UpdateServiceEnvironment` takes an environment's
            // state and the capacity it is limited to, and `UpdateSchedulingPolicy` takes a
            // policy's whole share policy — each addressed by the ARN the create minted,
            // which the resource keeps.
            Self::BatchServiceEnvironment => {
                update_batch_service_environment(ctx, region, resource, declared).await
            }
            Self::BatchSchedulingPolicy => {
                update_batch_scheduling_policy(ctx, region, resource, declared).await
            }
            // And of the consumable resource: `UpdateConsumableResource` takes the total
            // quantity the resource now holds, addressed by the ARN AWS Batch holds it
            // under, which the resource keeps — so a changed `TotalQuantity` reaches the
            // resource a job definition of the same stack already claims quantity of. Its
            // name and its `ResourceType` are members of that call at no point, so a
            // declaration restating either replaces the resource instead.
            Self::BatchConsumableResource => {
                update_batch_consumable_resource(ctx, region, resource, declared).await
            }
            // "Updates an Amazon EKS cluster configuration. Your cluster continues to
            // function during the update": every property of an `AWS::EKS::Cluster` that
            // `UpdateClusterConfig` takes a member for is applied to the cluster Amazon EKS
            // already holds, and the Kubernetes version it runs through
            // `UpdateClusterVersion` — so the cluster keeps its name, and with it the ARN,
            // the API server endpoint, the certificate authority and the OIDC issuer URL
            // the stack published ([`eks_cluster_in_place::update_eks_cluster`]). Its tags
            // travel separately ([`Self::retag`]).
            Self::EksCluster => update_eks_cluster(ctx, region, resource, declared).await,
            // Amazon EKS publishes no call that rewrites an identity provider ASSOCIATION
            // that exists, so the one property of that type a change to reaches the
            // configuration is its `Tags`, which travel separately ([`Self::retag`]); a
            // change to any other asks for a different association
            // ([`eks_identity_provider_config::update_eks_identity_provider_config`]).
            Self::EksIdentityProviderConfig => {
                Ok(update_eks_identity_provider_config(resource, declared))
            }
            // "Updates an existing capability" — `UpdateCapability` takes the role the
            // capability acts through, the configuration of its own kind and the delete
            // propagation policy, so each of those reaches the capability Amazon EKS already
            // holds and the capability keeps its name, its ARN and the Kubernetes resources
            // that service installed for it. Its tags travel separately ([`Self::retag`]), and
            // a change to anything else asks for a different capability
            // ([`eks_capabilities::update_eks_capability`]).
            Self::EksCapability => update_eks_capability(ctx, region, resource, declared).await,
            // A Kinesis resource policy is stored by `PutResourcePolicy` whether or not the
            // resource already carries one — an attach "replaces whatever policy the resource
            // carried" — so that one call is this type's update as well as its create, and a
            // changed document reaches the stream or consumer the policy is on rather than
            // replacing the attachment. The `ResourceArn` is the resource's own identity, so a
            // declaration restating it asks for a DIFFERENT attachment and is create-only.
            Self::KinesisResourcePolicy => {
                put_kinesis_resource_policy(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            // An Amazon MSK cluster policy is stored by `PutClusterPolicy` whether or not the
            // cluster already carries one — that call "creates or updates the MSK cluster
            // policy specified by the cluster Amazon Resource Name (ARN) in the request" — so
            // that one call is this type's update as well as its create, and a changed document
            // reaches the cluster the policy is on rather than replacing the attachment. The
            // `ClusterArn` is the resource's own identity, so a declaration restating it asks
            // for a DIFFERENT attachment and is create-only.
            Self::MskClusterPolicy => put_msk_cluster_policy(ctx, region, resource, declared)
                .await
                .map(Some),
            // Every property of an `AWS::Kinesis::Stream` but its `Name` is one Amazon Kinesis
            // Data Streams changes on a stream that goes on existing, each through a call of
            // its own — the retention window, the shard count, the capacity mode, the
            // record-distribution strategy and server-side encryption
            // ([`kinesis_stream_in_place::update_kinesis_stream`]) — so the stream keeps its
            // name, and with it the ARN the stack published and every record already in it.
            // Its `Name` is create-only ([`super::super::template::name_is_create_only`]): no
            // call of that service renames a stream, so a declaration stating another name
            // asks for a different stream and is replaced instead. Its `Tags` travel
            // separately ([`Self::retag`]).
            Self::KinesisStream => {
                update_kinesis_stream(ctx, region, resource, declared).await
            }
            // The Amazon SageMaker AI types whose resources that service publishes no call to
            // rewrite: a changed declaration of one of them is a REPLACEMENT except for its
            // `Tags`, which that service changes in place through its own tagging calls
            // ([`sagemaker_resources::update_sagemaker_resource`], with [`Self::retag`]
            // carrying the set out).
            Self::SageMakerModel
            | Self::SageMakerEndpointConfig
            | Self::SageMakerEndpoint
            | Self::SageMakerNotebookInstance
            | Self::SageMakerNotebookInstanceLifecycleConfig => {
                Ok(update_sagemaker_resource(resource, declared))
            }
            // Each AWS Service Catalog resource a changed declaration can reach is reached
            // through the one call of that service that rewrites it: `UpdatePortfolio`,
            // `UpdateProduct`, `UpdateConstraint` and `UpdateServiceAction`, each addressed by
            // the id that service minted. The two BINDINGS have nothing to change — a binding
            // IS the resources it names — so a declaration naming others replaces it
            // ([`super::super::template::replacement_properties`]). Each portfolio's and
            // product's `Tags` travel separately ([`Self::retag`]).
            Self::ServiceCatalogPortfolio => {
                Box::pin(update_service_catalog_portfolio(
                    ctx, region, resource, declared,
                ))
                .await
                .map(Some)
            }
            Self::ServiceCatalogProduct => {
                Box::pin(update_service_catalog_product(ctx, region, resource, declared))
                    .await
                    .map(Some)
            }
            Self::ServiceCatalogConstraint(kind) => {
                Box::pin(update_service_catalog_constraint(
                    ctx, region, kind, resource, declared,
                ))
                .await
                .map(Some)
            }
            Self::ServiceCatalogServiceAction => {
                Box::pin(update_service_catalog_service_action(
                    ctx, region, resource, declared,
                ))
                .await
                .map(Some)
            }
            // `UpdateAcmeEndpoint` takes the ARN ACM minted together with the two properties
            // this type's provider applies to a live endpoint — its contact requirement and its
            // certificate authority — so a changed declaration of one of those is applied to the
            // endpoint the stack created rather than replacing it.
            // `UpdateCertificateOptions` is the certificate's one such call, carrying its
            // transparency-logging preference. Every other property of either type — the ACME
            // endpoint's authorization behavior among them, which that type fixes when the
            // endpoint is made — is one no call changes on the resource that exists, which is
            // why a declaration restating one replaces the resource
            // ([`super::template::replacement_properties`]); the tags of either travel
            // separately ([`Self::retag`]).
            Self::AcmAcmeEndpoint => acm_resources::update_acme_endpoint(
                ctx, region, resource, declared,
            )
            .await
            .map(Some),
            // `UpdateAcmeDomainValidation` takes the ARN ACM minted together with the one
            // property this type's provider applies to a live validation — its prevalidation
            // configuration — so a changed declaration of it is applied to the validation the
            // stack created rather than replacing it. The endpoint it authorizes and the domain
            // it validates are create-only, which is why a declaration restating either replaces
            // the resource ([`super::template::replacement_properties`]); its tags travel
            // separately ([`Self::retag`]).
            Self::AcmAcmeDomainValidation => acm_resources::update_acme_domain_validation(
                ctx, region, resource, declared,
            )
            .await
            .map(Some),
            Self::AcmCertificate => acm_resources::update_acm_certificate(
                ctx, region, resource, declared,
            )
            .await
            .map(Some),
            // ACM publishes no update of an external account binding at all, so the only
            // property of that type a change to reaches it is the tag set — which travels
            // separately — and a change to any other asks for a different binding
            // ([`acm_resources::update_acme_external_account_binding`]).
            Self::AcmAcmeExternalAccountBinding => {
                acm_resources::update_acme_external_account_binding(resource, declared).await
            }
            // Step Functions publishes no call that changes an existing activity: its
            // configuration is `CreateActivity`'s to set, so a changed declaration is deployed
            // by creating the activity it describes and that service decides the outcome
            // ([`network_and_delivery::update_activity`]).
            Self::StepFunctionsActivity => {
                Box::pin(update_activity(ctx, region, resource, declared, propagated)).await
            }
            // Each of the four Amazon Transcribe types has an update of its own —
            // `UpdateVocabulary`, `UpdateMedicalVocabulary`, `UpdateVocabularyFilter` and
            // `UpdateCallAnalyticsCategory` — which takes the resource's own name together
            // with the content it is rebuilt from, so a changed declaration is applied to the
            // resource the stack created rather than replacing it
            // ([`transcribe_resources::update_transcribe_resource`]).
            Self::TranscribeResource(kind) => {
                Box::pin(update_transcribe_resource(
                    ctx, region, kind, resource, declared,
                ))
                .await
                .map(Some)
            }
            // Each AWS Glue DataBrew resource has an `Update…` of its own, which takes the
            // resource's NAME as its URI label together with the configuration it is to end up
            // with — so a changed declaration is applied to the resource the stack created and
            // everything that service recorded of its creation, its `CreateDate` included, goes
            // on reading as it did.
            Self::DataBrewResource(kind) => {
                Box::pin(update_databrew_resource(
                    ctx, region, kind, resource, declared,
                ))
                .await
                .map(Some)
            }
            // An APPLICATION's only mutable property is its tag set, which reaches CodeDeploy
            // through that service's own tagging calls rather than through any update of the
            // application itself, so a change that reaches here states no member of any call
            // and the application keeps the id that service minted
            // ([`codedeploy_in_place::update_codedeploy_application`]).
            Self::CodeDeployApplication => Ok(Some(update_codedeploy_application())),
            // A DEPLOYMENT GROUP has an `UpdateDeploymentGroup` of its own, which takes the
            // group's identity beside every member its create takes — so a changed declaration
            // is applied to the group the stack created rather than replacing it
            // ([`codedeploy_in_place::update_codedeploy_deployment_group`]).
            Self::CodeDeployDeploymentGroup => {
                Box::pin(update_codedeploy_deployment_group(
                    ctx, region, resource, declared,
                ))
                .await
                .map(Some)
            }
            // The index's `Type` is `UpdateIndexType`, the view's filters and included
            // properties are `UpdateView`, and the Region's default-view pointer is
            // `AssociateDefaultView` again — each the one call of that service that changes the
            // resource where it stands ([`resource_explorer`]). Boxed, as the arms that reach a
            // service through another of this emulator's own are.
            Self::ResourceExplorer(kind) => Box::pin(update_resource_explorer_resource(
                ctx, region, kind, resource, declared,
            ))
            .await
            .map(Some),
            // `UpdateLicenseConfiguration` takes a configuration's ARN together with a new name,
            // description, count, count limit, rule list, product information and discovery
            // setting, so a changed declaration of one reaches the configuration rather than
            // replacing it. A license and a grant are changed by cutting a new VERSION of the
            // record, which this emulator does not serve yet, so that arm answers `None` and the
            // deployment reports the change as not applied ([`license_manager`]). Boxed, as the
            // arms that reach a service through another of this emulator's own are.
            Self::LicenseManagerResource(kind) => Box::pin(update_license_manager_resource(
                ctx, region, kind, resource, declared,
            ))
            .await,
            // `UpdateProduct`, `UpdateProductPage` and `UpdatePortal` each take the resource's own
            // identifier together with the properties the type declares, and a sharing policy is
            // replaced by another `PutProductSharingPolicy` — so a changed declaration of any of
            // the four reaches the resource where it stands rather than replacing it
            // ([`apiportal_resources`]). Boxed, as the arms that reach a service through another
            // of this emulator's own are.
            Self::ApiPortalResource(kind) => Box::pin(update_apiportal_resource(
                ctx, region, kind, resource, declared,
            ))
            .await
            .map(Some),
            _ => Ok(None),
        }
    }

    /// Bring the tags of a resource the stack ALREADY has back into step with the ones
    /// CloudFormation gives it ([`Self::create`]'s `propagated`), through the owning
    /// service's own tagging API.
    ///
    /// A stack operation's `Tags` are "propagated to the resources that CloudFormation
    /// creates in the stack", and a deployment that states them differently states them for
    /// the resources the stack already has as much as for the ones it creates — which is why
    /// this is asked of every carried-forward resource rather than only of one whose
    /// declaration changed: a stack's tags change without any resource's declaration
    /// changing at all.
    ///
    /// `Ok(())` for a type with no arm here: nothing is asked of its service, exactly as a
    /// type with no create arm is left declared-only. Each arm is expected to be
    /// IDEMPOTENT — it is called on every deployment — so a resource whose tags already
    /// agree with the set has nothing called about it.
    ///
    /// `declared` is the property document this deployment declares for the resource, whose
    /// own `Tags` are part of the set the resource must end up carrying.
    pub(crate) async fn retag(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        resource: &StoredResource,
        declared: &Value,
        propagated: &[(String, String)],
    ) -> Result<(), Refusal> {
        let propagated = &self.applicable_tags(propagated);
        match self {
            // `PutDashboard`'s `Tags` member cannot carry a change to a dashboard's tags:
            // that member is documented as ignored when the call updates a dashboard that
            // exists, so the change reaches CloudWatch through its own tagging calls.
            Self::CloudWatchDashboard => {
                retag_dashboard(ctx, region, resource, declared, propagated).await
            }
            // Each of the three other Amazon CloudWatch types is in exactly that position, and
            // the template's `Tags` are the COMPLETE set the resource is to carry — so a key a
            // later deployment no longer declares is taken off the live resource rather than
            // left on it:
            //
            // * an alarm's and a composite alarm's tags are each put's own `Tags` member only
            //   while it CREATES the alarm ("if you are using this operation to update an
            //   existing alarm, any tags you specify in this parameter are ignored. To change
            //   the tags of an existing alarm, use TagResource or UntagResource");
            // * a metric stream's are the same ("If you're using PutMetricStream to update an
            //   existing stream, you can't change the tags of the existing stream").
            Self::CloudWatchAlarm => {
                retag_metric_alarm(ctx, region, resource, declared, propagated).await
            }
            Self::CloudWatchCompositeAlarm => {
                retag_composite_alarm(ctx, region, resource, declared, propagated).await
            }
            Self::CloudWatchMetricStream => {
                retag_metric_stream(ctx, region, resource, declared, propagated).await
            }
            // An Amazon AppStream 2.0 APP BLOCK's and APPLICATION's tags are that service's own
            // `TagResource`/`UntagResource`: either create's `Tags` map applies to the resource
            // that call makes and to none that already exists, and `UpdateApplication` carries
            // no tag member at all — so this is where the set either is to end up carrying is
            // reconciled, and a key a later deployment no longer declares comes off the live
            // resource. The family's other five types publish no `Tags` property, so nothing is
            // asked of that service about any of them
            // ([`appstream_estate::retag_appstream_estate_resource`]).
            Self::AppStreamEstate(resource_kind) => {
                Box::pin(appstream_estate::retag_appstream_estate_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                    propagated,
                ))
                .await
            }
            // A retrieval instruction's tags are Amazon Bedrock Agent's own
            // `TagResource`/`UntagResource`: `CreateRetrievalInstruction`'s `tags` map applies
            // to the instruction that call creates and to none that already exists, and
            // `UpdateRetrievalInstruction` carries no tag member at all — so this is where the
            // set the instruction is to end up carrying is reconciled, and a key a later
            // deployment no longer declares comes off the live instruction.
            Self::BedrockRetrievalInstruction => {
                Box::pin(retag_bedrock_retrieval_instruction(
                    ctx, region, resource, declared, propagated,
                ))
                .await
            }
            // A hosted zone's and a health check's tags are Route 53's own
            // `ChangeTagsForResource`: neither `CreateHostedZone` nor `CreateHealthCheck` takes
            // a tag at all, so that call is how the resources were tagged when they were made
            // and how the set either is to end up carrying is reconciled now
            // ([`route53_in_place::reconcile_route53_tags`], the one reconciliation both types
            // share, since that service tags each by its own id). Each type spells its tag
            // property its own way — a zone's are `HostedZoneTags` and a check's
            // `HealthCheckTags` — which is what the two arms supply.
            Self::Route53HostedZone => {
                route53_in_place::retag_hosted_zone(ctx, region, resource, declared, propagated)
                    .await
            }
            Self::Route53HealthCheck => {
                route53_in_place::retag_health_check(ctx, region, resource, declared, propagated)
                    .await
            }
            // A domain's tags are Amazon OpenSearch Service's own `AddTags`/`RemoveTags`:
            // `CreateDomain`'s `TagList` applies to the domain that call creates and to no
            // domain that already exists, and `UpdateDomainConfig` carries no tag member at
            // all — so this is where the set a domain is to end up carrying is reconciled
            // ([`retag_opensearch_domain`]).
            Self::OpenSearchServiceDomain => {
                retag_opensearch_domain(ctx, region, resource, declared, propagated).await
            }
            // A repository's tags are Amazon ECR's own `TagResource`/`UntagResource`:
            // `CreateRepository`'s `tags` list applies to the repository that call creates and
            // to no repository that already exists, which is why
            // [`update_repository`] does not carry them — this is where the
            // set a repository is to end up carrying is reconciled.
            Self::EcrRepository => {
                retag_repository(ctx, region, resource, declared, propagated).await
            }
            // A monitor's tags are Amazon CloudWatch Internet Monitor's own
            // `TagResource`/`UntagResource`: `CreateMonitor`'s `Tags` map applies to the monitor
            // that call creates and to no monitor that already exists, and `UpdateMonitor` carries
            // no tag member at all — so this is where the set a monitor is to end up carrying is
            // reconciled ([`internetmonitor_monitors::retag_internetmonitor_monitor`]).
            Self::InternetMonitorMonitor => {
                Box::pin(retag_internetmonitor_monitor(
                    ctx, region, resource, declared, propagated,
                ))
                .await
            }
            // A cluster's tags are Amazon EKS's own `TagResource`/`UntagResource`:
            // `CreateCluster`'s `tags` map applies to the cluster that call creates and to no
            // cluster that already exists, and `UpdateClusterConfig` carries no tag member at
            // all — so this is where the set a cluster is to end up carrying is reconciled
            // ([`eks_cluster_in_place::retag_eks_cluster`]).
            Self::EksCluster => {
                Box::pin(retag_eks_cluster(ctx, region, resource, declared, propagated)).await
            }
            // An identity provider configuration's tags are the same two calls over the ARN
            // Amazon EKS minted for it: `AssociateIdentityProviderConfig`'s `tags` map applies
            // to the configuration that call associates and to no configuration that already
            // exists, and that service publishes no other call about one that carries a tag
            // — so this is where the set it is to end up carrying is reconciled
            // ([`eks_identity_provider_config::retag_eks_identity_provider_config`]).
            Self::EksIdentityProviderConfig => {
                Box::pin(retag_eks_identity_provider_config(
                    ctx, region, resource, declared, propagated,
                ))
                .await
            }
            // A capability's tags are the same two calls over the ARN Amazon EKS minted for
            // it: `CreateCapability`'s `tags` map applies to the capability that call creates
            // and to no capability that already exists, and `UpdateCapability` carries no tag
            // member at all — so this is where the set it is to end up carrying is reconciled
            // ([`eks_capabilities::retag_eks_capability`]).
            Self::EksCapability => {
                Box::pin(retag_eks_capability(
                    ctx, region, resource, declared, propagated,
                ))
                .await
            }
            // A role's tags are IAM's own `TagRole`/`UntagRole`, which is also why
            // [`update_role`] does not carry them: this is the one place the tag set a role
            // is to end up with is reconciled. Boxed, as the heavy arms of this file's other
            // matches are: the reconciliation reaches IAM through that service's own SDK
            // client, and this match's size is what every carried-forward resource pays.
            Self::IamRole => {
                Box::pin(retag_role(ctx, region, resource, declared, propagated)).await
            }
            // A user's tags are IAM's own `TagUser`/`UntagUser`, for the same reason a
            // role's are not carried by [`update_iam_user`].
            Self::IamUser => {
                Box::pin(retag_iam_user(ctx, region, resource, declared, propagated)).await
            }
            // A key's tags are KMS's own `TagResource`/`UntagResource`, which is why
            // [`update_kms_key`] does not carry them either.
            Self::KmsKey => retag_kms_key(ctx, region, resource, declared, propagated).await,
            // A pipeline's tags are CodePipeline's own `TagResource`/`UntagResource`:
            // `CreatePipeline`'s `tags` list applies to the pipeline that call creates, and
            // `UpdatePipeline` carries no tag member at all, so this is where the set a
            // pipeline is to end up carrying is reconciled ([`retag_pipeline`]).
            Self::CodePipelinePipeline => {
                retag_pipeline(ctx, region, resource, declared, propagated).await
            }
            // A package group's tags are CodeArtifact's own `TagResource`/`UntagResource`:
            // `CreatePackageGroup`'s `tags` list applies to the group that call creates, and
            // `UpdatePackageGroup` carries no tag member at all, so this is where the set a
            // group is to end up carrying is reconciled.
            Self::CodeArtifactPackageGroup => {
                retag_codeartifact_package_group(ctx, region, resource, declared, propagated)
                    .await
            }
            // An APPLICATION's and a DEPLOYMENT GROUP's tags are CodeDeploy's own
            // `TagResource`/`UntagResource`: each create's `tags` list applies to the resource
            // that call makes and to none that already exists, `UpdateApplication` takes
            // nothing but a new name and `UpdateDeploymentGroup` carries no tag member at all —
            // so this is where the set either is to end up carrying is reconciled, and a key a
            // later deployment no longer declares comes off the live resource
            // ([`codedeploy_in_place`]). The DEPLOYMENT CONFIGURATION publishes no `Tags`
            // property, so nothing is asked of that service about one.
            Self::CodeDeployApplication => {
                retag_codedeploy_application(ctx, region, resource, declared, propagated).await
            }
            Self::CodeDeployDeploymentGroup => {
                retag_codedeploy_deployment_group(ctx, region, resource, declared, propagated)
                    .await
            }
            // A portal product's tags are API Gateway v2's own `TagResource`/`UntagResource`:
            // `CreatePortalProduct`'s `tags` map applies to the product that call creates, and
            // `UpdatePortalProduct` carries no tag member at all, so this is where the set a
            // product is to end up carrying is reconciled.
            Self::ApiGatewayV2PortalProduct => {
                Box::pin(retag_apigatewayv2_portal_product(
                    ctx, region, resource, declared, propagated,
                ))
                .await
            }
            // A topic's tags are SNS's own `TagResource`/`UntagResource` — `Tags` is a
            // member of `CreateTopic` and no attribute of a topic — which is why
            // [`update_topic`] does not carry them.
            Self::SnsTopic => retag_topic(ctx, region, resource, declared, propagated).await,
            // A queue's tags are Amazon SQS's own `TagQueue`/`UntagQueue`: `CreateQueue`'s
            // `tags` map applies to the queue that call creates, and [`update_queue`] carries
            // only the tags the DECLARATION states — so this is where the set a queue is to
            // end up carrying, the stack's own tags included, is reconciled.
            Self::SqsQueue => retag_queue(ctx, region, resource, declared, propagated).await,
            // A schedule group's tags are EventBridge Scheduler's own `TagResource` and
            // `UntagResource`: `CreateScheduleGroup`'s `Tags` member applies to the group
            // that call creates and to no group that already exists, so this is where the
            // set a group is to end up carrying is reconciled.
            Self::SchedulerScheduleGroup => {
                retag_schedule_group(ctx, region, resource, declared, propagated).await
            }
            // A RULE's tags are Amazon EventBridge's own `TagResource` and `UntagResource`:
            // `PutRule`'s `Tags` member applies to the rule that call creates and to no rule
            // that already exists ("if you are updating an existing rule, any tags you
            // specify in the PutRule operation are ignored"), so this is where the set a rule
            // is to end up carrying is reconciled.
            Self::EventsRule => retag_rule(ctx, region, resource, declared, propagated).await,
            // A resource group's tags are Resource Groups' own `Tag` and `Untag`:
            // `CreateGroup`'s `Tags` member applies to the group that call creates and to no
            // group that already exists, so this is where the set a group is to end up
            // carrying is reconciled.
            Self::ResourceGroupsGroup => {
                retag_resource_group(ctx, region, resource, declared, propagated).await
            }
            // A stream's tags are Amazon Kinesis Data Streams' own `AddTagsToStream` and
            // `RemoveTagsFromStream`: `CreateStream`'s `Tags` member applies to the stream
            // that call creates and to no stream that already exists, so this is where the
            // set a stream is to end up carrying is reconciled.
            Self::KinesisStream => {
                retag_kinesis_stream(ctx, region, resource, declared, propagated).await
            }
            // An environment's tags are Amazon MWAA's own `TagResource` and `UntagResource`:
            // `CreateEnvironment`'s `Tags` member applies to the environment that call
            // creates, and `UpdateEnvironment` carries no tags at all, so this is where the
            // set an environment is to end up carrying is reconciled.
            Self::MwaaEnvironment => {
                retag_mwaa_environment(ctx, region, resource, declared, propagated).await
            }
            // An application's tags are Amazon EMR Serverless' own `TagResource` and
            // `UntagResource`: `CreateApplication`'s `tags` map applies to the application that
            // call creates, and `UpdateApplication` carries no tags at all, so this is where the
            // set an application is to end up carrying is reconciled.
            Self::EmrServerlessApplication => {
                retag_emr_serverless_application(ctx, region, resource, declared, propagated).await
            }
            // An application's and an enhanced snapshot's tags are Managed Service for Apache
            // Flink's own `TagResource` and `UntagResource`, addressed by the ARN it minted:
            // `CreateApplication`'s and `CreateSnapshot`'s `Tags` lists apply to the resource
            // that call creates, and `UpdateApplication` carries no tags at all, so this is where
            // the set the resource is to end up carrying is reconciled. Boxed, as the arms that
            // reach a service through another of this emulator's own are.
            Self::KinesisAnalyticsV2Resource(kind) => {
                Box::pin(retag_kinesisanalyticsv2_resource(
                    ctx, region, kind, resource, declared, propagated,
                ))
                .await
            }
            // A virtual cluster's tags are Amazon EMR on EKS' own `TagResource` and
            // `UntagResource`: `CreateVirtualCluster`'s `tags` map applies to the virtual cluster
            // that call creates, and `UpdateVirtualCluster` carries no tags at all, so this is
            // where the set a virtual cluster is to end up carrying is reconciled.
            Self::EmrContainersVirtualCluster => {
                retag_emr_containers_virtual_cluster(ctx, region, resource, declared, propagated)
                    .await
            }
            // A domain's tag set is carried by `UpdateDomain`'s own `Tags` member, which
            // REPLACES the map the domain holds: `CreateDomain`'s applies to the domain that
            // call creates, and the configuration update leaves tags alone, so this is where
            // the set a domain is to end up carrying is reconciled.
            Self::CustomerProfilesDomain => {
                retag_customer_profiles_domain(ctx, region, resource, declared, propagated).await
            }
            // A data integration's tags are Amazon AppIntegrations' own `TagResource` and
            // `UntagResource`: `CreateDataIntegration`'s `Tags` map applies to the integration
            // that call creates, and `UpdateDataIntegration` carries no tags at all, so this is
            // where the set an integration is to end up carrying is reconciled.
            Self::AppIntegrationsDataIntegration => {
                retag_appintegrations_data_integration(ctx, region, resource, declared, propagated)
                    .await
            }
            // An application's and an event integration's tags are the same service's own
            // `TagResource` and `UntagResource`, for the same reason the data integration's are:
            // each create's `Tags` map applies to the resource that call creates, and neither
            // update carries tags at all. BOXED, for the reason the heavy arms of this file's
            // other matches are.
            Self::AppIntegrationsResource(kind) => Box::pin(retag_appintegrations_resource(
                ctx, region, kind, resource, declared, propagated,
            ))
            .await,
            // A flow's tags are Amazon AppFlow's own `TagResource` and `UntagResource`:
            // `CreateFlow`'s `tags` map applies to the flow that call creates, and `UpdateFlow`
            // carries no tags at all, so this is where the set a flow is to end up carrying is
            // reconciled. BOXED, for the reason the heavy arms of this file's other matches are:
            // the calls' futures are the owning service's whole handlers.
            Self::AppFlowFlow => {
                Box::pin(retag_appflow_flow(ctx, region, resource, declared, propagated)).await
            }
            // A retention rule's tags are Recycle Bin's own `TagResource` and `UntagResource`:
            // `CreateRule`'s `Tags` member applies to the rule that call creates, and
            // `UpdateRule` carries no tags at all, so this is where the set a rule is to end
            // up carrying is reconciled.
            Self::RbinRule => {
                retag_rbin_rule(ctx, region, resource, declared, propagated).await
            }
            // A share's and a permission's tags are RAM's own `TagResource` and
            // `UntagResource`: each create's `tags` list applies to the resource that call
            // creates, and neither `UpdateResourceShare` nor `CreatePermissionVersion` carries
            // a tag at all, so this is where the set either resource is to end up carrying is
            // reconciled.
            Self::RamResourceShare => {
                retag_ram_resource_share(ctx, region, resource, declared, propagated).await
            }
            Self::RamPermission => {
                retag_ram_permission(ctx, region, resource, declared, propagated).await
            }
            // A stream's tags are Amazon Kinesis Video Streams' own `TagStream`/`UntagStream`
            // and a channel's that service's generic `TagResource`/`UntagResource`: each
            // create's tag set applies to the resource that call creates, and no call that
            // reconfigures one carries a tag at all, so this is where the set either resource is
            // to end up carrying is reconciled.
            Self::KinesisVideoResource(kind) => {
                Box::pin(retag_kinesis_video_resource(
                    ctx, region, kind, resource, declared, propagated,
                ))
                .await
            }
            // A lifecycle policy's tags are Amazon Data Lifecycle Manager's own `TagResource` and
            // `UntagResource`: `CreateLifecyclePolicy`'s `Tags` map applies to the policy that
            // call creates, and `UpdateLifecyclePolicy` carries no tags at all, so this is where
            // the set a policy is to end up carrying is reconciled.
            Self::DlmLifecyclePolicy => {
                retag_dlm_lifecycle_policy(ctx, region, resource, declared, propagated).await
            }
            // A run group's tags are AWS HealthOmics' own `TagResource` and `UntagResource`:
            // `CreateRunGroup`'s `tags` map applies to the group that call creates, and
            // `UpdateRunGroup` carries no tags at all, so this is where the set a group is to
            // end up carrying is reconciled.
            Self::OmicsRunGroup => {
                retag_omics_run_group(ctx, region, resource, declared, propagated).await
            }
            // The other four `AWS::Omics::*` types' tags are that service's own `TagResource`
            // and `UntagResource` in the same way: each create's `tags` map applies to the
            // resource that call makes, and no update of any of them carries a tag at all, so
            // this is where the set one is to end up carrying is reconciled. Boxed, as the arms
            // that reach a service through another of this emulator's own are.
            Self::OmicsResource(resource_kind) => {
                Box::pin(retag_omics_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                    propagated,
                ))
                .await
            }
            // A policy's, a service's and a system's tags are that control plane's own
            // `TagResource` and `UntagResource`: each create's `tags` map applies to the
            // resource that call creates, and no update of this family carries a tag at all, so
            // this is where the set one is to end up carrying is reconciled. A service function
            // and a user journey carry no tags, which that arm decides from the kind it
            // carries. Boxed, as the arms that reach a service through another of this
            // emulator's own are.
            Self::ResilienceHubV2(resource_kind) => {
                Box::pin(retag_resiliencehubv2_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                    propagated,
                ))
                .await
            }
            // A governance DOMAIN's tags are Amazon DataZone's own `TagResource` and
            // `UntagResource`: `CreateDomain`'s `Tags` map applies to the domain that call
            // creates, and `UpdateDomain` carries no tags at all, so this is where the set a
            // domain is to end up carrying is reconciled. The three resources a domain holds
            // carry no AWS tags, which that arm decides from the kind it carries. Boxed, as
            // the arms that reach a service through another of this emulator's own are.
            Self::DataZoneResource(resource_kind) => {
                Box::pin(retag_datazone_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                    propagated,
                ))
                .await
            }
            // A hypervisor's tags are Backup Gateway's own `TagResource` and `UntagResource`:
            // `ImportHypervisorConfiguration`'s `Tags` list applies to the hypervisor that call
            // imports, and `UpdateHypervisor` carries no tags at all, so this is where the set
            // a hypervisor is to end up carrying is reconciled.
            Self::BackupGatewayHypervisor => {
                retag_backup_gateway_hypervisor(ctx, region, resource, declared, propagated).await
            }
            // An analyzer's tags are IAM Access Analyzer's own `TagResource` and
            // `UntagResource`: `CreateAnalyzer`'s `tags` map applies to the analyzer that call
            // creates, and `UpdateAnalyzer` carries no tags at all, so this is where the set an
            // analyzer is to end up carrying is reconciled. An ARCHIVE RULE has no tags of its
            // own, which that arm decides from the kind it carries.
            Self::AccessAnalyzerResource(kind) => {
                retag_access_analyzer_resource(ctx, region, kind, resource, declared, propagated)
                    .await
            }
            // A dashboard's and a scheduled report's tags are that service's own
            // `TagResource` and `UntagResource`: each create's `resourceTags` list applies to
            // the resource it created, and neither update carries a tag at all, so this is
            // where the set either resource is to end up carrying is reconciled. One arm for
            // both, because `ResourceArn` names either kind.
            Self::BcmDashboard | Self::BcmScheduledReport => {
                retag_bcm_resource(ctx, region, resource, declared, propagated).await
            }
            // A graph's tags are Neptune Analytics' own `TagResource` and `UntagResource`:
            // `CreateGraph`'s `tags` map applies to the graph that call creates, and
            // `UpdateGraph` carries no tags at all, so this is where the set a graph is to end
            // up carrying is reconciled. A SNAPSHOT is in the same position: its `Tags` are the
            // one property of that type a deployment can change without replacing it, and that
            // service changes a snapshot's tags through those same two calls.
            Self::NeptuneGraphGraph => {
                retag_neptune_graph(ctx, region, resource, declared, propagated).await
            }
            Self::NeptuneGraphGraphSnapshot => {
                retag_graph_snapshot(ctx, region, resource, declared, propagated).await
            }
            // Every Amazon EC2 resource's tags are that service's own `CreateTags` and
            // `DeleteTags`: a create's tagging call applies to the resource it created and to
            // no resource that already exists, and none of these types' update calls carries a
            // tag — so this is where the set one of them is to end up carrying is reconciled
            // ([`ec2_in_place::retag_ec2_resource`]). A LAUNCH TEMPLATE states its own tags in
            // the `TagSpecifications` entry that names the template itself rather than in a
            // `Tags` property, so its set is read the way its create reads it
            // ([`launch_template_tags`]).
            Self::Ec2Vpc | Self::Ec2Subnet | Self::Ec2SecurityGroup | Self::Ec2Volume => {
                retag_ec2_resource(
                    ctx,
                    region,
                    &resource.physical_resource_id,
                    &tags_of(declared, propagated),
                )
                .await
            }
            Self::Ec2LaunchTemplate => {
                retag_ec2_resource(
                    ctx,
                    region,
                    &resource.physical_resource_id,
                    &launch_template_tags(declared, propagated),
                )
                .await
            }
            // An Auto Scaling group's tags are Amazon EC2 Auto Scaling's own
            // `CreateOrUpdateTags` and `DeleteTags`: `CreateAutoScalingGroup`'s `Tags` member
            // applies to the group that call creates, and `UpdateAutoScalingGroup` carries no
            // tags at all — the member does not exist on it — so this is where the set a group
            // is to end up carrying is reconciled, propagation flag included
            // ([`retag_auto_scaling_group`]).
            Self::AutoScalingGroup => {
                retag_auto_scaling_group(ctx, region, resource, declared, propagated).await
            }
            // A suite definition's tags are that service's own `TagResource` and
            // `UntagResource`: `CreateSuiteDefinition`'s `tags` map applies to the suite that
            // call creates, and `UpdateSuiteDefinition` carries no tags at all, so this is
            // where the set a suite is to end up carrying is reconciled.
            Self::IotCoreDeviceAdvisorSuiteDefinition => {
                retag_suite_definition(ctx, region, resource, declared, propagated).await
            }
            // An asset model's tags are IoT SiteWise's own `TagResource` and `UntagResource`:
            // `CreateAssetModel`'s `tags` map applies to the model that call creates, and
            // `UpdateAssetModel` carries no tags at all, so this is where the set a model is to
            // end up carrying is reconciled — by the ARN that service minted for it.
            Self::IotSiteWiseAssetModel => {
                retag_asset_model(ctx, region, resource, declared, propagated).await
            }
            // A configuration manager's tags are Quick Setup's own `TagResource` and
            // `UntagResource`: `CreateConfigurationManager`'s `Tags` map applies to the manager
            // that call creates, and `UpdateConfigurationManager` carries no tags at all, so
            // this is where the set a manager is to end up carrying is reconciled.
            Self::SsmQuickSetupConfigurationManager => {
                retag_configuration_manager(ctx, region, resource, declared, propagated).await
            }
            // An investigation group's tags are Amazon CloudWatch investigations' own
            // `TagResource` and `UntagResource`: `CreateInvestigationGroup`'s `tags` map
            // applies to the group that call creates, and `UpdateInvestigationGroup` carries no
            // tags at all, so this is where the set a group is to end up carrying is
            // reconciled.
            Self::AiOpsInvestigationGroup => {
                retag_investigation_group(ctx, region, resource, declared, propagated).await
            }
            // A support permit's tags are AWS Support Authorization's own `TagResource` and
            // `UntagResource`: `CreateSupportPermit`'s `tags` map applies to the permit that
            // call creates, and that service publishes no update of a permit at all, so this is
            // where the set a carried-forward permit is to end up carrying is reconciled — by
            // the ARN it is stored under, which is the resource's physical id.
            Self::SupportAuthZSupportPermit => {
                retag_support_permit(ctx, region, resource, declared, propagated).await
            }
            // Either Amazon VPC Lattice resource's tags are that service's own `TagResource`
            // and `UntagResource`: each create's `tags` map applies to the resource that call
            // creates, and neither update carries tags at all, so this is where the set either
            // resource is to end up carrying is reconciled — by the ARN that service minted,
            // which is the resource's physical id.
            Self::VpcLatticeServiceNetwork | Self::VpcLatticeAccessLogSubscription => {
                retag_vpc_lattice_resource(ctx, region, resource, declared, propagated).await
            }
            // A vault's tags are AWS Backup's own `TagResource` and `UntagResource`:
            // `CreateBackupVault`'s `BackupVaultTags` map applies to the vault that call
            // creates, and that service publishes no call that changes a vault's
            // configuration at all, so this is where the set a vault is to end up carrying is
            // reconciled — by the ARN it minted, which the type publishes as an attribute.
            Self::BackupVault => {
                retag_backup_vault(ctx, region, resource, declared, propagated).await
            }
            // The tags of each of the other four taggable AWS Backup resources are reconciled
            // the same way and for the same reason — each create's tag map applies to the
            // resource that call creates and to no resource that already exists — by the ARN
            // that service minted, which each type publishes as an attribute
            // ([`backup_resources::retag_backup_resource`]). A restore testing SELECTION
            // publishes no tag set, which that arm decides from the kind it carries.
            Self::BackupResource(resource_kind) => {
                Box::pin(retag_backup_resource(
                    ctx,
                    region,
                    resource_kind,
                    resource,
                    declared,
                    propagated,
                ))
                .await
            }
            // A legal hold's tags are reconciled the same way and for the same reason —
            // `CreateLegalHold`'s `Tags` map applies to the hold that call creates and to no hold
            // that already exists — by the ARN AWS Backup minted, which the type publishes as an
            // attribute ([`backup_legal_holds::retag_backup_legal_hold`]).
            Self::BackupLegalHold => {
                Box::pin(retag_backup_legal_hold(
                    ctx,
                    region,
                    resource,
                    declared,
                    propagated,
                ))
                .await
            }
            // Every Amazon RDS resource's tags are that service's own `AddTagsToResource` and
            // `RemoveTagsFromResource`, addressed by the resource's ARN: each create's `Tags`
            // list applies to the resource that call creates, and no call that changes a
            // resource which already exists carries a tag at all — `ModifyDBInstance` and its
            // siblings publish no `Tags` member — so this is where the set one of them is to
            // end up carrying is reconciled, for every type whose tags that service holds
            // ([`rds_tags::retag_rds_resource`], over
            // [`rds_tags::reported_arn_member`]'s catalogue).
            owner if reported_arn_member(owner).is_some() => {
                retag_rds_resource(ctx, region, owner, resource, declared, propagated).await
            }
            // Each of those SageMaker AI resources holds its tags in that service's own tag
            // store, written by `AddTags` and `DeleteTags` over the resource's ARN: the `Tags`
            // list of each create applies to the resource that call creates and to no resource
            // that already exists, so this is where the set a carried-forward one is to end up
            // carrying is reconciled ([`sagemaker_resources::retag_sagemaker_resource`]).
            Self::SageMakerModel
            | Self::SageMakerEndpointConfig
            | Self::SageMakerEndpoint
            | Self::SageMakerNotebookInstance
            | Self::SageMakerNotebookInstanceLifecycleConfig => {
                retag_sagemaker_resource(ctx, region, resource, declared, propagated).await
            }
            // An AWS Service Catalog portfolio and product each hold their tags on the resource
            // itself, and each create's `Tags` member applies to the resource that call creates
            // and to no resource that already exists — so the set a carried-forward one is to
            // end up carrying is reconciled through the `AddTags`/`RemoveTags` members of that
            // service's own update.
            Self::ServiceCatalogPortfolio => {
                Box::pin(retag_service_catalog_portfolio(
                    ctx, region, resource, declared, propagated,
                ))
                .await
            }
            Self::ServiceCatalogProduct => {
                Box::pin(retag_service_catalog_product(
                    ctx, region, resource, declared, propagated,
                ))
                .await
            }
            // A Region switch plan's tags are that service's own `TagResource`/`UntagResource`,
            // addressed by the ARN the create answered: `CreatePlan`'s `tags` map applies to the
            // plan that call creates and to no plan that already exists, and `UpdatePlan`
            // carries no tag member at all — so this is where the set a carried-forward plan is
            // to end up carrying is reconciled.
            Self::ArcRegionSwitchPlan => {
                arc_region_switch_plans::retag_arc_region_switch_plan(
                    ctx, region, resource, declared, propagated,
                )
                .await
            }
            // A connection's and a host's tags are that service's own
            // `TagResource`/`UntagResource`, addressed by the ARN the create answered: each
            // create's `Tags` list applies to the resource that call makes and to no resource
            // that already exists, and `UpdateHost` carries no tag member at all — so this is
            // where the set either of them is to end up carrying is reconciled.
            Self::CodeConnectionsConnection | Self::CodeConnectionsHost => {
                codeconnections_resources::retag_codeconnections_resource(
                    ctx, region, resource, declared, propagated,
                )
                .await
            }
            // The connection of the EARLIER endpoint of that API is retagged the same way, by the
            // same `ResourceArn` member of that endpoint's own tagging calls.
            Self::CodeStarConnectionsConnection => {
                codestarconnections_resources::retag_codestarconnections_connection(
                    ctx, region, resource, declared, propagated,
                )
                .await
            }
            // An ACME endpoint's, a domain validation's and an external account binding's tags
            // are ACM's own `TagResource`/`UntagResource`, and a certificate's that service's
            // `AddTagsToCertificate`/`RemoveTagsFromCertificate`: each create's `Tags` list
            // applies to the resource that call makes and to no resource that already exists,
            // and no call that reconfigures one of the four carries a tag at all — so this is
            // where the set each of them is to end up carrying is reconciled
            // ([`acm_resources`]), by the ARN ACM minted, which is the resource's physical id.
            Self::AcmAcmeEndpoint | Self::AcmAcmeExternalAccountBinding
            | Self::AcmAcmeDomainValidation => {
                acm_resources::retag_acme_resource(ctx, region, resource, declared, propagated)
                    .await
            }
            Self::AcmCertificate => {
                acm_resources::retag_certificate(ctx, region, resource, declared, propagated)
                    .await
            }
            // Every other type's re-tagging is its own entry here, for the same reason its
            // create, update and delete are: the tag set is the same for every type, but the
            // calls that apply it are each service's own.
            //
            // A budget's and an action's tags are AWS Budgets' own
            // `TagResource`/`UntagResource`: each create's `ResourceTags` member applies to
            // the resource that call makes and to none that already exists, and neither
            // update carries a tag member at all — so this is where the set either resource
            // is to end up carrying is reconciled.
            Self::BudgetsBudget | Self::BudgetsAction => {
                retag_budgets_resource(ctx, region, resource, declared, propagated).await
            }
            // A parameter's, a document's, a maintenance window's and an OpsItem's tags are AWS
            // Systems Manager's own `AddTagsToResource`/`RemoveTagsFromResource`, addressed by
            // the `(ResourceType, ResourceId)` pair that names each: every create of those
            // types takes a tag list that applies to the resource THAT CALL makes, while
            // `PutParameter` refuses tags beside `Overwrite` outright and the other three
            // updates publish no tag member at all — so this is where the set each of them is
            // to end up carrying is reconciled ([`ssm_tag_plane`]), a key the revision no
            // longer declares taken off the live resource rather than left on it.
            Self::SsmParameter
            | Self::SsmDocument
            | Self::SsmMaintenanceWindow
            | Self::SsmOpsItem => {
                Box::pin(ssm_tag_plane::retag_ssm_resource(
                    ctx, region, self, resource, declared, propagated,
                ))
                .await
            }
            // Every AWS Glue DataBrew resource's tags are that service's own `TagResource` and
            // `UntagResource`: each create's `Tags` map applies to the resource that call makes,
            // and no update of that service carries tags at all, so this is where the set a
            // carried-forward resource is to end up carrying is reconciled — by the
            // `ResourceArn` that service reports for it, which is the handle its tag plane takes.
            Self::DataBrewResource(kind) => {
                Box::pin(retag_databrew_resource(
                    ctx, region, kind, resource, declared, propagated,
                ))
                .await
            }
            // The index's and the view's tags are Resource Explorer's own `TagResource` and
            // `UntagResource`, addressed by the ARN that service minted: `CreateIndex`'s and
            // `CreateView`'s `Tags` maps apply to the resource each call makes and to none that
            // already exists, and neither `UpdateIndexType` nor `UpdateView` carries a tag
            // member at all — so this is where the set either is to end up carrying is
            // reconciled ([`resource_explorer::retag_resource_explorer_resource`]). A
            // default-view association publishes no `Tags` property, so nothing is asked about
            // one.
            Self::ResourceExplorer(kind) => {
                Box::pin(retag_resource_explorer_resource(
                    ctx, region, kind, resource, declared, propagated,
                ))
                .await
            }
            // Every AWS License Manager resource's tags are that service's own `TagResource` and
            // `UntagResource`, addressed by the ARN it minted: each create's `Tags` list applies
            // to the resource that call makes and to none that already exists, and
            // `UpdateLicenseConfiguration` carries no tag member at all — so this is where the
            // set a carried-forward resource is to end up carrying is reconciled
            // ([`license_manager::retag_license_manager_resource`]).
            Self::LicenseManagerResource(_) => {
                Box::pin(retag_license_manager_resource(
                    ctx, region, resource, declared, propagated,
                ))
                .await
            }
            // Every API Portal resource's tags are that service's own `TagResource` and
            // `UntagResource`, addressed by the ARN its tag plane takes for the resource: each
            // create's `tags` map applies to the resource that call makes and to none that
            // already exists, and no update of that service carries a tag member at all — so this
            // is where the set a carried-forward resource is to end up carrying is reconciled
            // ([`apiportal_resources::retag_apiportal_resource`]).
            Self::ApiPortalResource(kind) => {
                Box::pin(retag_apiportal_resource(
                    ctx, region, kind, resource, declared, propagated,
                ))
                .await
            }
            _ => Ok(()),
        }
    }
}
