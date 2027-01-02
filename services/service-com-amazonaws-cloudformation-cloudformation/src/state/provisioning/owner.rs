// SPDX-License-Identifier: CC0-1.0

//! The one place each provisioning question is PUT to whichever module owns a resource type
//! ([`super::Owner`]).
//!
//! Every method here is the same question asked of one owner — create it, is it ready, apply
//! a changed declaration, re-tag it, delete it, what does its service report about it — so the
//! deployment algorithm beside it ([`super::reconcile`]) is unchanged by where an arm lives.
//! It is a file of its own so that adding a type's arms does not grow the algorithm's file
//! past the length a change to this repository may touch.

use std::collections::BTreeSet;

use super::*;

impl Owner {
    /// Create one resource in the service that owns it — see
    /// [`Provisioner::create`](super::provisioner::Provisioner::create).
    ///
    /// The declaration is validated against what its type's schema requires FIRST
    /// ([`model_validation`]): a provider validates the model it is handed before it calls
    /// anybody, so a declaration missing a property that schema marks required fails the
    /// resource with the validator's own sentence and nothing is asked of the owning service.
    pub(super) async fn create(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        resource: &StoredResource,
        propagated: &[(String, String)],
        acknowledged: &[String],
    ) -> Result<Created, Refusal> {
        if let Some(refusal) =
            model_validation::refusal(&resource.resource_type, &resource.properties)
        {
            return Err(refusal);
        }
        match self {
            Self::Builtin(provisioner) => {
                // BOXED, and so is every other call this file makes into the catalogue: that
                // one `match` carries an arm per resource type this emulator creates, so the
                // future it returns is as large as its largest arm's, and holding it inline
                // here would put that whole state inside the future of every deployment —
                // one that a `Box::pin` in a handler builds ON THE STACK before it moves it
                // to the heap. One pointer instead keeps a stack deployment's cost
                // independent of how many types the catalogue has grown to carry, which is
                // the reason its own arms give for boxing themselves
                // ([`Provisioner::create`]).
                Box::pin(provisioner.create(ctx, region, resource, propagated)).await
            }
            Self::DynamodbTable => {
                dynamodb_table::create(ctx, region, resource, propagated).await
            }
            // A global table is the same table plus the replicas of its group, created by
            // the same service's calls ([`dynamodb_table::global_table`]).
            Self::DynamodbGlobalTable => {
                dynamodb_table::global_table::create(ctx, region, resource, propagated).await
            }
            // An inline policy carries no tags of its own: it is not a resource, so
            // CloudFormation propagates none to it. Boxed for the reason the catalogue's own
            // arm above is: the call reaches IAM through that service's SDK client, and this
            // match's size is what every deployment carries.
            Self::IamPolicy(kind) => Box::pin(iam_policy::create(ctx, region, kind, resource))
                .await
                .map(|()| Created::default()),
            // Neither an alias nor a published version takes tags: Lambda's tagging calls
            // address FUNCTIONS, so there is no call that could carry a tag to one.
            Self::LambdaAlias => lambda_alias::create(ctx, region, resource).await,
            Self::LambdaVersion => lambda_version::create(ctx, region, resource).await,
            Self::LambdaEventSourceMapping => {
                lambda_event_source_mapping::create(ctx, region, resource, propagated).await
            }
            // An asynchronous-invocation configuration carries no tags of its own: it is not
            // a resource, but the configuration of a qualifier of the function it names, so
            // CloudFormation propagates none to it.
            Self::LambdaEventInvokeConfig => {
                lambda_event_invoke_config::create(ctx, region, resource).await
            }
            // Boxed for the same reason: a function's create reaches Lambda, reads its code
            // from Amazon S3 where the declaration names an object there, and is one of the
            // largest futures this match holds.
            Self::LambdaFunction => {
                Box::pin(lambda_function::create(ctx, region, resource, propagated)).await
            }
            // A layer version takes no tags: Lambda's tagging calls address FUNCTIONS, so
            // there is no call that could carry a tag to one.
            Self::LambdaLayerVersion => {
                lambda_layer_version::create(ctx, region, resource).await
            }
            // A policy statement carries no tags of its own: it is not a resource, so
            // CloudFormation propagates none to it.
            Self::LambdaPermission => lambda_permission::create(ctx, region, resource).await,
            // A function URL takes no tags either: Lambda's tagging calls address FUNCTIONS,
            // so there is no call that could carry a tag to one.
            Self::LambdaUrl => lambda_url::create(ctx, region, resource).await,
            // Neither a layer version's statement nor a resource-based policy carries tags of
            // its own: each is a document held about another resource rather than a resource,
            // so CloudFormation propagates none to it.
            Self::LambdaResourceGrant(kind) => {
                lambda_resource_grants::create(ctx, region, kind, resource).await
            }
            // A signing profile and a code signing configuration are each taggable: each
            // create takes a tag MAP, so each carries the tags CloudFormation gives the
            // resource beside its own ([`code_signing::create`]).
            Self::CodeSigning(kind) => {
                code_signing::create(ctx, region, kind, resource, propagated).await
            }
            Self::LogsResource(kind) => {
                logs_resources::create(ctx, region, kind, resource, propagated).await
            }
            Self::IotAuthorizer => {
                iot_authorizer::create(ctx, region, resource, propagated).await
            }
            // A provisioning template and a role alias are each taggable: `Tags` is the tag
            // list their creates take, so each carries the tags CloudFormation gives the
            // resource beside its own.
            Self::IotProvisioningResource(kind) => {
                iot_provisioning_resources::create(ctx, region, kind, resource, propagated).await
            }
            // A stream and an OTA update are each taggable too: `tags` is the tag LIST both
            // creates take, so each carries the tags CloudFormation gives the resource beside
            // its own ([`iot_ota_resources::create`]).
            Self::IotOtaResource(kind) => {
                iot_ota_resources::create(ctx, region, kind, resource, propagated).await
            }
            // An APP MONITOR is taggable: `Tags` is the tag map its create takes, so it
            // carries the tags CloudFormation gives the resource beside its own
            // ([`rum_app_monitor::create`]).
            Self::RumAppMonitor => {
                rum_app_monitor::create(ctx, region, resource, propagated).await
            }
            // A connection alias and an IP access control group are each taggable: `Tags` is the
            // tag list their creates take, so each carries the tags CloudFormation gives the
            // resource beside its own ([`workspaces_resources::create`]).
            Self::WorkSpacesResource(kind) => {
                workspaces_resources::create(ctx, region, kind, resource, propagated).await
            }
            // A THING carries no tags of its own: `AWS::IoT::Thing` publishes no `Tags`
            // property and AWS IoT's tagging calls address no thing, so CloudFormation
            // propagates none to it ([`iot_thing::create`]).
            Self::IotThing => iot_thing::create(ctx, region, resource).await,
            // A topic rule IS taggable: `TagResource` addresses one by the ARN its create
            // minted, so it carries the tags CloudFormation gives the resource beside its own
            // ([`iot_topic_rule::create`]).
            Self::IotTopicRule => {
                iot_topic_rule::create(ctx, region, resource, propagated).await
            }
            Self::Ec2VpcNetwork(kind) => {
                ec2_vpc_network::create(ctx, region, kind, resource, propagated).await
            }
            // All three IPAM types are taggable: each publishes a `Tags` property and each
            // resource is one Amazon EC2's `CreateTags` addresses, so each carries the tags
            // CloudFormation gives it beside its own ([`ec2_ipam::create`]).
            Self::Ec2Ipam(kind) => {
                ec2_ipam::create(ctx, region, kind, resource, propagated).await
            }
            // A GATEWAY and a ROUTE TABLE are each taggable: each publishes a `Tags` property
            // and each resource is one Amazon EC2's `CreateTags` addresses, so each carries the
            // tags CloudFormation gives it beside its own. An ATTACHMENT's tag set is a member
            // of its own create, which carries it there instead
            // ([`ec2_transit_gateway::create`]).
            Self::Ec2TransitGateway(kind) => {
                ec2_transit_gateway::create(ctx, region, kind, resource, propagated).await
            }
            // Neither ROUTING BINDING is a resource Amazon EC2's `CreateTags` addresses —
            // neither type publishes a `Tags` property at all — so no tag is propagated to
            // one ([`ec2_transit_gateway_routing::create`]).
            Self::Ec2TransitGatewayRouting(kind) => {
                ec2_transit_gateway_routing::create(ctx, region, kind, resource).await
            }
            // A STATIC ROUTE is no resource Amazon EC2's `CreateTags` addresses either — the
            // type publishes no `Tags` property at all — so no tag is propagated to one
            // ([`ec2_transit_gateway_route::create`]).
            Self::Ec2TransitGatewayRoute => {
                ec2_transit_gateway_route::create(ctx, region, resource).await
            }
            // Four of the plumbing types are taggable — the DHCP options set, the network ACL,
            // the customer gateway and the prefix list each publish a `Tags` property and each
            // resource is one Amazon EC2's `CreateTags` addresses — while neither association
            // nor an ACL entry is a resource that call reaches, so no tag is propagated to one
            // ([`ec2_network_plumbing::create`]).
            Self::Ec2NetworkPlumbing(kind) => {
                ec2_network_plumbing::create(ctx, region, kind, resource, propagated).await
            }
            // A VPN CONNECTION is taggable: the type publishes a `Tags` property and the
            // connection is a resource Amazon EC2's `CreateTags` addresses, so it carries the
            // tags CloudFormation gives it beside its own ([`ec2_vpn_connection::create`]).
            Self::Ec2VpnConnection => {
                ec2_vpn_connection::create(ctx, region, resource, propagated).await
            }
            Self::Ec2Instance => {
                ec2_instance::create(ctx, region, resource, propagated).await
            }
            // A flow log IS taggable: the type publishes a `Tags` property and a flow log is a
            // resource Amazon EC2's `CreateTags` addresses, so it carries the tags
            // CloudFormation gives it beside its own ([`ec2_flow_log::create`]).
            Self::Ec2FlowLog => {
                ec2_flow_log::create(ctx, region, resource, propagated).await
            }
            // A Spot Fleet request takes no tags of its own from CloudFormation: the type
            // publishes no `Tags` property at all — a fleet's tags are stated inside its
            // configuration — so no tag is propagated to one ([`ec2_spot_fleet::create`]).
            Self::Ec2SpotFleet => ec2_spot_fleet::create(ctx, region, resource).await,
            // A task-definition revision IS taggable: its `Tags` property is the tag list
            // `RegisterTaskDefinition` takes, so the revision carries the tags CloudFormation
            // gives the resource beside its own.
            Self::EcsTaskDefinition => {
                ecs_task_definition::create(ctx, region, resource, propagated).await
            }
            Self::CognitoIdentityPool(kind) => {
                cognito_identity_pool::create(ctx, region, kind, resource, propagated).await
            }
            // A POOL is taggable: its `UserPoolTags` property is the tag map `CreateUserPool`
            // takes, so it carries the tags CloudFormation gives the resource beside its own.
            // Neither an app client nor an identity provider is: every tagging call of that
            // service addresses a pool, so there is no call that could carry a tag to one.
            Self::CognitoUserPool(kind) => {
                cognito_user_pool::create(ctx, region, kind, resource, propagated).await
            }
            // A rotation schedule carries no tags of its own: it is not a resource of the
            // owning service, but the rotation CONFIGURATION of the secret it names, so
            // CloudFormation propagates none to it.
            Self::SecretsManagerRotationSchedule => {
                secretsmanager_rotation_schedule::create(ctx, region, resource).await
            }
            // A pull through cache rule carries no tags at all: Amazon ECR's
            // `CreatePullThroughCacheRule` takes none and the type publishes no `Tags`
            // property, so CloudFormation propagates none to it.
            Self::EcrPullThroughCacheRule => {
                ecr_pull_through_cache_rule::create(ctx, region, resource).await
            }
            // A resource policy carries no tags of its own either: it is not a resource of
            // the owning service, but the POLICY of the secret it names, so CloudFormation
            // propagates none to it.
            Self::SecretsManagerResourcePolicy => {
                secretsmanager_resource_policy::create(ctx, region, resource).await
            }
            // A secret IS taggable: its `Tags` property is the tag list `CreateSecret` takes,
            // so it carries the tags CloudFormation gives the resource beside its own.
            Self::SecretsManagerSecret => {
                secretsmanager_secret::create(ctx, region, resource, propagated).await
            }
            // A target attachment carries no tags of its own: it is not a resource of the
            // owning service, but the CONNECTION DETAILS of a database carried in the secret it
            // names, so CloudFormation propagates none to it.
            Self::SecretsManagerSecretTargetAttachment => {
                secretsmanager_secret_target_attachment::create(ctx, region, resource).await
            }
            // A nested stack carries the stack-level tags CloudFormation propagates to the
            // resources it creates and is created under the acknowledgement the parent's own
            // operation gave, which `CreateStack` takes as its `Tags` and `Capabilities`.
            //
            // BOXED, unlike every other arm: this call reaches CloudFormation's OWN
            // `CreateStack`, so the whole deploy-a-stack chain — this walk included — runs
            // again inside it. Boxing keeps the inner chain's state off this future, so the
            // stack a request needs does not multiply with the nesting the template declares.
            //
            // HOW DEEP that re-entry can go is bounded before the call is made, not here:
            // every level carries the chain of template references above it, and
            // `nested_stack::beyond_the_bounds` refuses a child past
            // `nested_stack::MAX_NESTING_DEPTH` — and one whose own reference the chain is
            // already deploying, which is what a template that nests itself is — as this
            // resource's failure. So the number of re-entries is fixed by that ceiling rather
            // than by the template graph, and a cyclic reference fails the resource instead of
            // recursing. The same bound is applied by the update and delete arms below, which
            // re-enter the same way.
            Self::NestedStack => {
                Box::pin(nested_stack::create(
                    ctx,
                    region,
                    resource,
                    propagated,
                    acknowledged,
                ))
                .await
            }
            Self::StepFunctionsStateMachine => {
                step_functions_state_machine::create(ctx, region, resource, propagated).await
            }
            // Neither a published version nor an alias takes tags: Step Functions' tagging
            // calls address a state machine or an activity, so there is no call that could
            // carry a tag to one.
            Self::StepFunctionsVersionOrAlias(kind) => {
                step_functions_versions_and_aliases::create(ctx, region, kind, resource).await
            }
            Self::ApiGatewayRestApi(kind) => {
                apigateway_rest_api::create(ctx, region, kind, resource, propagated).await
            }
            // A scalable TARGET is taggable: `RegisterScalableTarget$Tags` is the tag map that
            // call takes, so the target carries the tags CloudFormation gives the resource
            // beside its own. A scaling POLICY is not — that service's tagging calls address a
            // scalable target — so CloudFormation propagates no tag to one.
            Self::ApplicationAutoScaling(kind) => {
                application_auto_scaling::create(ctx, region, kind, resource, propagated).await
            }
            // Every one of these types IS taggable: its `Tags` property is the tag map each
            // AppConfig create takes, so the resource carries the tags CloudFormation gives it
            // beside its own.
            Self::AppConfigResource(kind) => {
                appconfig_resources::create(ctx, region, kind, resource, propagated).await
            }
            // A hosted configuration version is not taggable — AppConfig publishes no call that
            // carries a tag to one — while a DEPLOYMENT is: `StartDeployment$Tags` is the tag map
            // that call takes, so the rollout carries the tags CloudFormation gives the resource
            // beside its own ([`appconfig_rollout::create`]).
            Self::AppConfigRollout(kind) => {
                appconfig_rollout::create(ctx, region, kind, resource, propagated).await
            }
            // An experiment RUN is taggable: `StartExperimentRun$Tags` is "the tags to assign to
            // the experiment run", so the run carries the tags CloudFormation gives the resource
            // beside its own ([`appconfig_experiment_run::create`]).
            //
            // BOXED, for the reason the catalogue's own arm above is boxed: the state of this
            // arm's call would otherwise sit inside the future of EVERY deployment, which is
            // built on the stack before it moves to the heap. One pointer instead keeps a
            // deployment's cost independent of how many types this file has grown to answer for.
            Self::AppConfigExperimentRun => {
                Box::pin(appconfig_experiment_run::create(
                    ctx, region, resource, propagated,
                ))
                .await
            }
            // A GraphQL API is taggable: its `Tags` property is the tag map `CreateGraphqlApi`
            // takes, so the API carries the tags CloudFormation gives it beside its own. None
            // of its children is: every tagging call of that service addresses an API, so
            // there is no call that could carry a tag to a schema, a data source, a resolver, a
            // function or a key.
            Self::AppSyncResource(kind) => {
                appsync_resources::create(ctx, region, kind, resource, propagated).await
            }
            // Every one of these types publishes a `Tags` property and every one of the four
            // creates takes that list as its own member, so a stack's load balancer, target
            // group, listener and rule carry the tags CloudFormation gives them.
            Self::ElasticLoadBalancing(kind) => {
                elastic_load_balancing::create(ctx, region, kind, resource, propagated).await
            }
            // A certificate ATTACHMENT carries no tags of its own: it is not a resource, but
            // one or more entries of the certificate list of the listener it names, so
            // CloudFormation propagates none to it.
            Self::ElbListenerCertificate => {
                elbv2_listener_certificate::create(ctx, region, resource).await
            }
            // A revocation FILE carries no tags of its own either: it is not a resource, but one
            // revocation list in force in the trust store it names, so CloudFormation propagates
            // none to it.
            Self::ElbTrustStoreRevocation => {
                elbv2_trust_store_revocation::create(ctx, region, resource).await
            }
            // A DISTRIBUTION is taggable: its `Tags` property is the tag list the create that
            // carries tags takes, so it carries the tags CloudFormation gives it beside its
            // own. An origin access control is not: that type publishes no `Tags` property
            // and `CreateOriginAccessControl` takes none.
            Self::CloudFrontResource(kind) => {
                // Boxed, as the catalogue's own arms are: the enclosing future then holds one
                // pointer instead of this arm's whole state, so adding a type does not
                // enlarge the future a nested stack's provisioning walk keeps on the stack.
                Box::pin(cloudfront_resources::create(
                    ctx, region, kind, resource, propagated,
                ))
                .await
            }
            // A custom DOMAIN is taggable: its `Tags` property is the tag map
            // `CreateDomainName` takes, so it carries the tags CloudFormation gives the
            // resource beside its own. The MAPPING is not: it publishes no `Tags` property
            // and `AssociateApi` takes none, so CloudFormation propagates no tag to one.
            Self::AppSyncDomainName(kind) => {
                appsync_domain_names::create(ctx, region, kind, resource, propagated).await
            }
            // An EVENT API and a channel namespace are both taggable: each type publishes a
            // `Tags` property and its create takes that map, so the resource carries the tags
            // CloudFormation gives it beside its own. An ASSOCIATION is not: it publishes no
            // `Tags` property and `AssociateSourceGraphqlApi` takes none, so CloudFormation
            // propagates no tag to one.
            Self::AppSyncEventOrMergedApi(kind) => {
                appsync_event_and_merged_apis::create(ctx, region, kind, resource, propagated)
                    .await
            }
            // A namespace and a service are both taggable: each type publishes a `Tags`
            // property and its create takes that list, so the resource carries the tags
            // CloudFormation gives it beside its own. An INSTANCE is not: it publishes no
            // `Tags` property and `RegisterInstance` takes none, so CloudFormation propagates
            // no tag to one.
            Self::ServiceDiscovery(kind) => {
                service_discovery::create(ctx, region, kind, resource, propagated).await
            }
            // A workgroup and a data catalog are both taggable: each type publishes a `Tags`
            // property and its create takes that list, so the resource carries the tags
            // CloudFormation gives it beside its own — less the reserved namespace, which
            // Athena refuses on every public call that takes a tag list. A SAVED QUERY and a
            // PREPARED STATEMENT are not: neither publishes a `Tags` property and neither
            // `CreateNamedQuery` nor `CreatePreparedStatement` takes a tag list, so
            // CloudFormation propagates no tag to either.
            Self::Athena(kind) => {
                athena_resources::create(ctx, region, kind, resource, propagated).await
            }
            // All three MediaConvert types are taggable: each publishes a `Tags` property and
            // its create takes that map, so the resource carries the tags CloudFormation gives
            // it beside its own — less the reserved namespace, which that service publishes no
            // call to write from outside AWS.
            Self::MediaConvert(kind) => {
                mediaconvert_resources::create(ctx, region, kind, resource, propagated).await
            }
            // The four MediaConnect ROUTER types are taggable: each publishes a `Tags` property
            // and its create takes that map, so the resource carries the tags CloudFormation
            // gives it beside its own — less the reserved namespace. No type of the FLOW family
            // publishes a tag property at all, so CloudFormation propagates no tag to a flow, to
            // a gateway or to anything attached to a flow
            // ([`mediaconnect_resources::create`]).
            Self::MediaConnectResource(kind) => {
                Box::pin(mediaconnect_resources::create(
                    ctx, region, kind, resource, propagated,
                ))
                .await
            }
            // Every MediaLive type here is taggable: each publishes a `Tags` property and its
            // create takes that map, so the resource carries the tags CloudFormation gives it
            // beside its own — less the reserved namespace, which that service refuses on every
            // call that takes a tag.
            Self::MediaLive(kind) => {
                // Boxed, as the catalogue's own arms are: the enclosing future then holds one
                // pointer instead of this arm's whole state.
                Box::pin(medialive_resources::create(
                    ctx, region, kind, resource, propagated,
                ))
                .await
            }
            // A patch baseline IS taggable: its `Tags` property is the tag list
            // `CreatePatchBaseline` takes, so it carries the tags CloudFormation gives the
            // resource beside its own ([`ssm_patch_baseline::create`], which also registers
            // the patch groups the declaration asks for).
            Self::SsmPatchBaseline => {
                ssm_patch_baseline::create(ctx, region, resource, propagated).await
            }
            // A file system and an access point are each taggable: the tag list each one's
            // create takes is the property its own type spells them with, so the resource
            // carries the tags CloudFormation gives it beside its own. A MOUNT TARGET is not:
            // it publishes no tag property and the `ResourceId` of that service's tagging
            // calls admits only the other two ([`efs_resources::create`]).
            Self::EfsResource(kind) => {
                efs_resources::create(ctx, region, kind, resource, propagated).await
            }
            // A file system and an access point are each taggable: the `tags` member each
            // one's create takes is the `Tags` property its type publishes, so the resource
            // carries the tags CloudFormation gives it beside its own. A MOUNT TARGET and a
            // FILE SYSTEM POLICY are not: neither type publishes a tag property, and the
            // `ResourceId` of that service's tagging calls admits only the other two
            // ([`s3files_resources::create`]).
            Self::S3FilesResource(kind) => {
                s3files_resources::create(ctx, region, kind, resource, propagated).await
            }
            // Neither `AWS::IdentityStore::*` type publishes a `Tags` property and the identity
            // store publishes no tagging call at all, so CloudFormation propagates no tag to a
            // group or to a membership ([`identitystore_resources::create`]).
            Self::IdentityStoreResource(kind) => {
                identitystore_resources::create(ctx, region, kind, resource).await
            }
            // An access point IS taggable: `CreateAccessPoint`'s own `Tags` list is the
            // point's, and the set a point is to carry is the declaration's beside the tags
            // CloudFormation gives the resources it manages ([`s3_access_point::create`]).
            Self::S3AccessPoint => {
                s3_access_point::create(ctx, region, resource, propagated).await
            }
            // A Storage Lens group and the three Access Grants resources are each taggable:
            // the `Tags` list their creates take is the `Tags` property each type publishes,
            // so the resource a stack creates carries the tags CloudFormation gives it beside
            // the declared ones. A Multi-Region Access Point and the POLICY on one take none:
            // neither create carries a tag at all ([`s3control_resources::create`]).
            Self::S3ControlResource(kind) => {
                Box::pin(s3control_resources::create(
                    ctx, region, kind, resource, propagated,
                ))
                .await
            }
            // All three Studio types are taggable: each publishes a `Tags` property and its
            // create takes that list, so the domain, the user profile and the space a stack
            // creates carry the tags CloudFormation gives them beside the declared ones
            // ([`sagemaker_studio::create`]).
            Self::SageMakerStudio(kind) => {
                sagemaker_studio::create(ctx, region, kind, resource, propagated).await
            }
            // Every one of those SageMaker AI entities is taggable: each publishes a `Tags`
            // property and its create takes that list, so the resource a stack creates carries
            // the tags CloudFormation gives it beside the declared ones — bar a model package
            // registered IN a group, which takes the group's tags and whose create refuses a tag
            // argument at all ([`sagemaker_ai_entities::create`]).
            Self::SageMakerAiEntity(kind) => {
                Box::pin(sagemaker_ai_entities::create(
                    ctx, region, kind, resource, propagated,
                ))
                .await
            }
            // A custom image is taggable too: `CreateImage` takes the `Tags` list its type
            // publishes, so the image a stack creates carries the tags CloudFormation gives it
            // beside the declared ones ([`sagemaker_image::create`]).
            Self::SageMakerImage => sagemaker_image::create(ctx, region, resource, propagated).await,
        }
    }

    /// Whether the owning service reports the created resource ready — see
    /// [`Provisioner::readiness`](super::provisioner::Provisioner::readiness).
    ///
    /// `declared` is the properties the resource was declared with, where the records say
    /// which they are, so an arm that waits for a declared SETTING of a resource asks about
    /// the ones the declaration carries rather than about every setting of the type
    /// ([`dynamodb_table::readiness`]). `None` means the declaration is not known here, and
    /// an arm that reads it then holds to whatever that service reports about the resource.
    ///
    /// `putting_back` is whether the deployment asking is putting a configuration BACK rather
    /// than deploying one a client submitted
    /// ([`super::StackProvenance::putting_back`]): a resource that is itself a STACK is judged
    /// against it, since a child that rolled its own failed update back is already in the
    /// configuration a put-back asks for ([`nested_stack::readiness`]).
    ///
    /// `awaited_operation` is the OPERATION of the owning service whose outcome ends this wait,
    /// where the change was carried out as an operation of that service's own
    /// ([`super::Stabilising::awaited_operation`]): a Lambda alias whose traffic shift a
    /// CodeDeploy DEPLOYMENT is carrying out is ready when that deployment has succeeded, which
    /// is a question about the deployment rather than about the alias
    /// ([`codedeploy_alias_deployment::readiness`]). `None` for every other resource, and for an
    /// alias CloudFormation moved itself.
    pub(super) async fn readiness(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        physical_resource_id: &str,
        declared: Option<&Value>,
        awaited_operation: Option<&str>,
        putting_back: bool,
    ) -> Result<Readiness, Refusal> {
        match self {
            // An Auto Scaling group whose instances are being replaced by an instance REFRESH
            // of the owning service is READY when that service reports the refresh over: the
            // change this deployment asked for is that refresh, under the preferences the
            // group's `UpdatePolicy` declared, so the stack reports the group updated only once
            // the instances it asked to be replaced have been
            // ([`crate::state::provisioner::compute_fleet::instance_refresh::readiness`]). A
            // group changed with no refresh to wait for is ready as its own change answers,
            // which the builtin arm below answers.
            Self::Builtin(Provisioner::AutoScalingGroup) if awaited_operation.is_some() => {
                let Some(refresh) = awaited_operation else {
                    return Ok(Readiness::Ready);
                };
                Box::pin(
                    crate::state::provisioner::compute_fleet::instance_refresh::readiness(
                        ctx,
                        region,
                        physical_resource_id,
                        refresh,
                    ),
                )
                .await
            }
            Self::Builtin(provisioner) => {
                // Boxed for the reason [`Self::create`]'s arm records.
                Box::pin(provisioner.readiness(ctx, region, physical_resource_id, declared)).await
            }
            Self::DynamodbTable => {
                Ok(dynamodb_table::readiness(ctx, region, physical_resource_id, declared).await)
            }
            // A global table is a COMPOSITE resource: the table itself and then each
            // replica of its group has a window of its own, and the resource is ready once
            // that service reports every one of them settled
            // ([`dynamodb_table::global_table::readiness`]).
            Self::DynamodbGlobalTable => Ok(dynamodb_table::global_table::readiness(
                ctx,
                region,
                physical_resource_id,
                declared,
            )
            .await),
            // The document is embedded in every entity it names the moment the put answers.
            Self::IamPolicy(_) => Ok(Readiness::Ready),
            // The alias is in force, and the version exists and can be invoked, the moment
            // the call that made it answers: both are snapshots of a function AWS Lambda
            // already reports settled. An alias whose traffic shift a CodeDeploy DEPLOYMENT is
            // carrying out is the exception: the change CloudFormation asked for is that
            // deployment, so the resource is ready when CodeDeploy reports it succeeded
            // ([`codedeploy_alias_deployment::readiness`]).
            Self::LambdaAlias => match awaited_operation {
                Some(deployment_id) => {
                    codedeploy_alias_deployment::readiness(ctx, region, deployment_id).await
                }
                None => Ok(Readiness::Ready),
            },
            Self::LambdaVersion => Ok(Readiness::Ready),
            // `CreateEventSourceMapping` answers the mapping `Creating`, in which it reads
            // nothing from its event source, so this arm waits for AWS Lambda to report it in
            // the state its `Enabled` setting settles it in
            // ([`lambda_event_source_mapping::readiness`]).
            Self::LambdaEventSourceMapping => {
                Ok(lambda_event_source_mapping::readiness(ctx, region, physical_resource_id).await)
            }
            Self::LambdaEventInvokeConfig => Ok(lambda_event_invoke_config::readiness()),
            Self::LambdaFunction => Ok(lambda_function::readiness()),
            // The version exists, and a function may name it, the moment
            // `PublishLayerVersion` answers.
            Self::LambdaLayerVersion => Ok(Readiness::Ready),
            // The statement is in force the moment `AddPermission` answers.
            Self::LambdaPermission => Ok(Readiness::Ready),
            Self::LambdaUrl => Ok(lambda_url::readiness()),
            Self::LambdaResourceGrant(_) => Ok(lambda_resource_grants::readiness()),
            // Neither a signing profile nor a code signing configuration has a transient state
            // to settle out of ([`code_signing::readiness`]).
            Self::CodeSigning(_) => Ok(code_signing::readiness()),
            // A log group, a stream and a metric filter are each in force the moment the
            // call that made them answers, and an authorizer exists in the status its
            // declaration asked for.
            Self::LogsResource(_) => Ok(logs_resources::ready()),
            Self::IotAuthorizer => Ok(iot_authorizer::ready()),
            // A patch baseline exists from the moment its create answers too.
            Self::SsmPatchBaseline => Ok(ssm_patch_baseline::ready()),
            // Each of the three Amazon EFS resources comes up `creating` — a file system that
            // is not `available` takes no mount target and no access point — so that arm asks,
            // and applies the settings a file system takes only once it is available
            // ([`efs_resources::readiness`]).
            Self::EfsResource(kind) => {
                efs_resources::readiness(ctx, region, kind, physical_resource_id, declared).await
            }
            // The three S3 Files resources that are minted come up `creating` too — a file
            // system that is not `available` takes no mount target and no access point — so
            // that arm asks; a FILE SYSTEM POLICY is a document on a file system rather than a
            // resource with a lifecycle, and is in force the moment its put answers
            // ([`s3files_resources::readiness`]).
            Self::S3FilesResource(kind) => {
                s3files_resources::readiness(ctx, region, kind, physical_resource_id).await
            }
            // An identity-store group and a membership exist from the moment their own create
            // answers: that API reports no status for either ([`identitystore_resources::readiness`]).
            Self::IdentityStoreResource(_) => Ok(identitystore_resources::readiness()),
            Self::S3AccessPoint => Ok(s3_access_point::readiness()),
            // A Multi-Region Access Point comes up `CREATING` and a policy put is PROPOSED
            // until that service establishes it, so those two arms ask; the other four exist
            // from the moment their own create answers
            // ([`s3control_resources::readiness`]).
            Self::S3ControlResource(kind) => {
                s3control_resources::readiness(ctx, region, kind, physical_resource_id).await
            }
            // A provisioning template and a role alias each EXIST from the moment their
            // create answers ([`iot_provisioning_resources::ready`]).
            Self::IotProvisioningResource(_) => Ok(iot_provisioning_resources::ready()),
            // A stream exists the moment `CreateStream` answers, while an OTA update is
            // answered in a status its creation is still in — so that one is held open on AWS
            // IoT's own report of the update ([`iot_ota_resources::readiness`]).
            Self::IotOtaResource(kind) => {
                iot_ota_resources::readiness(ctx, region, kind, physical_resource_id).await
            }
            // An APP MONITOR is in the terminal state RUM reports the moment its create
            // answers ([`rum_app_monitor::ready`]).
            Self::RumAppMonitor => Ok(rum_app_monitor::ready()),
            // An alias and an IP access control group each EXIST from the moment their own
            // create answers ([`workspaces_resources::readiness`]).
            Self::WorkSpacesResource(_) => Ok(workspaces_resources::readiness()),
            // A thing EXISTS from the moment `CreateThing` answers ([`iot_thing::ready`]).
            Self::IotThing => Ok(iot_thing::ready()),
            // A rule is LIVE the moment `CreateTopicRule` answers
            // ([`iot_topic_rule::ready`]).
            Self::IotTopicRule => Ok(iot_topic_rule::ready()),
            // A distribution and an origin access control each EXIST from the moment their
            // create answers; a key value store is the one that has a status to come out of
            // ([`cloudfront_resources::readiness`]).
            Self::CloudFrontResource(kind) => {
                cloudfront_resources::readiness(ctx, region, kind, physical_resource_id).await
            }
            // A task-definition revision is `ACTIVE` the moment `RegisterTaskDefinition`
            // answers.
            Self::EcsTaskDefinition => Ok(ecs_task_definition::ready()),
            // Each of these resources EXISTS from the moment its create answers: the table
            // takes its routes, the association holds, the gateway is there to be attached,
            // the attachment is in force, the address is allocated, and the endpoint's own
            // route is in the tables the create named. A NAT GATEWAY is the one that comes up
            // in a state nothing routes through, which that arm waits out
            // ([`ec2_vpc_network::readiness`]).
            Self::Ec2VpcNetwork(kind) => {
                ec2_vpc_network::readiness(ctx, region, kind, physical_resource_id).await
            }
            // A FLOW LOG is `ACTIVE` the moment `CreateFlowLogs` answers — that service reports
            // no state a new one is still coming out of — so there is nothing to wait for.
            Self::Ec2FlowLog => Ok(Readiness::Ready),
            // Each IPAM resource comes up in a `create-in-progress` state, in which that
            // service refuses a scope's pool and a pool's CIDR, so that arm asks — and
            // provisions the CIDRs a POOL's declaration asks for once the pool is complete,
            // which is the only state that service takes them in ([`ec2_ipam::readiness`]).
            Self::Ec2Ipam(kind) => {
                ec2_ipam::readiness(ctx, region, kind, physical_resource_id, declared).await
            }
            // Each transit gateway resource comes up in a state nothing routes through — a
            // gateway `pending`, a route table of one `pending`, an attachment `pending` until
            // its gateway carries traffic — so that arm waits for Amazon EC2 to report it
            // available ([`ec2_transit_gateway::readiness`]).
            Self::Ec2TransitGateway(kind) => {
                ec2_transit_gateway::readiness(ctx, region, kind, physical_resource_id).await
            }
            // Neither routing binding is in force as its own call answers — an association
            // comes back `associating` and a propagation `enabling` — so that arm waits for
            // Amazon EC2 to report the pair bound
            // ([`ec2_transit_gateway_routing::readiness`]).
            Self::Ec2TransitGatewayRouting(kind) => {
                ec2_transit_gateway_routing::readiness(ctx, region, kind, physical_resource_id)
                    .await
            }
            // A STATIC ROUTE is answered in a terminal state — `active` for one that forwards
            // and `blackhole` for one that drops what matches it — so it is carrying traffic
            // the moment `CreateTransitGatewayRoute` answers and there is nothing to wait for.
            Self::Ec2TransitGatewayRoute => Ok(Readiness::Ready),
            // Every plumbing resource but the PREFIX LIST exists from the moment its own call
            // answers; a new prefix list comes up `create-in-progress`, holding none of its
            // entries, which that arm waits out ([`ec2_network_plumbing::readiness`]).
            Self::Ec2NetworkPlumbing(kind) => {
                ec2_network_plumbing::readiness(ctx, region, kind, physical_resource_id).await
            }
            // A VPN connection comes up `pending`, in which neither of its tunnels carries
            // traffic, so that arm waits for Amazon EC2 to report it available
            // ([`ec2_vpn_connection::readiness`]).
            Self::Ec2VpnConnection => {
                ec2_vpn_connection::readiness(ctx, region, physical_resource_id).await
            }
            // `RunInstances` answers the instance `pending`, in which nothing runs on it, so
            // this arm waits for Amazon EC2 to report it `running` — and applies the one
            // declared property that call serves only on an instance that is up, which is why
            // it is handed the declaration ([`ec2_instance::readiness`]).
            Self::Ec2Instance => {
                ec2_instance::readiness(ctx, region, physical_resource_id, declared).await
            }
            // `RequestSpotFleet` answers the request `submitted`, in which the fleet has placed
            // nothing, so this arm waits for Amazon EC2 to report it `active`
            // ([`ec2_spot_fleet::readiness`]).
            Self::Ec2SpotFleet => {
                ec2_spot_fleet::readiness(ctx, region, physical_resource_id).await
            }
            // A pool exists, its role configuration is in force, and a provider's
            // principal-tag attribute map is set, from the moment the owning service's own
            // call answers.
            Self::CognitoIdentityPool(_) => Ok(cognito_identity_pool::ready()),
            // A user pool, an app client and an identity provider each exist from the moment
            // their own create answers.
            Self::CognitoUserPool(_) => Ok(cognito_user_pool::ready()),
            // `CreateStack` answers as soon as the stack's creation has STARTED, so the
            // parent's resource is held open until CloudFormation reports the child settled.
            Self::NestedStack => {
                Box::pin(nested_stack::readiness(
                    ctx,
                    region,
                    physical_resource_id,
                    putting_back,
                ))
                .await
            }
            // `RotateSecret` answers while the rotation it started is still in flight, so
            // the resource is held open until the owning service reports the secret settled
            // ([`secretsmanager_rotation_schedule::readiness`]).
            Self::SecretsManagerRotationSchedule => {
                secretsmanager_rotation_schedule::readiness(ctx, region, physical_resource_id)
                    .await
            }
            Self::SecretsManagerSecret => Ok(secretsmanager_secret::readiness()),
            // The details are in the secret the moment the write of the merged value answers.
            Self::SecretsManagerSecretTargetAttachment => {
                Ok(secretsmanager_secret_target_attachment::readiness())
            }
            Self::EcrPullThroughCacheRule => Ok(ecr_pull_through_cache_rule::readiness()),
            Self::SecretsManagerResourcePolicy => {
                Ok(secretsmanager_resource_policy::readiness())
            }
            Self::StepFunctionsStateMachine => Ok(step_functions_state_machine::readiness()),
            // A published version and an alias each exist from the moment their own create
            // answers ([`step_functions_versions_and_aliases::ready`]).
            Self::StepFunctionsVersionOrAlias(_) => {
                Ok(step_functions_versions_and_aliases::ready())
            }
            // Each of these resources EXISTS from the moment its create answers: API Gateway
            // reports no state an api, a resource, a method, a deployment or a stage is still
            // coming up in — a stage serves the deployment it points at as soon as the create
            // that made it has answered. A VPC LINK is the one that comes up in a state no
            // integration carries traffic through, which that arm waits out
            // ([`apigateway_rest_api::readiness`]).
            Self::ApiGatewayRestApi(kind) => {
                apigateway_rest_api::readiness(ctx, region, kind, physical_resource_id).await
            }
            // A target is registered, and a policy is in force, from the moment the owning
            // service's own call answers.
            Self::ApplicationAutoScaling(_) => Ok(application_auto_scaling::ready()),
            // An application, an environment, a configuration profile and a deployment
            // strategy each exist from the moment their own create answers.
            Self::AppConfigResource(_) => Ok(appconfig_resources::ready()),
            // A hosted configuration version exists from the moment its create answers; a
            // DEPLOYMENT is reported at the first stage of its rollout, so that arm waits for
            // AppConfig to report the rollout finished
            // ([`appconfig_rollout::readiness`]).
            Self::AppConfigRollout(kind) => {
                appconfig_rollout::readiness(ctx, region, kind, physical_resource_id).await
            }
            // An experiment run is DELIVERING its treatments from the moment its start answers,
            // which is not a state it settles out of ([`appconfig_experiment_run::ready`]).
            Self::AppConfigExperimentRun => Ok(appconfig_experiment_run::ready()),
            // An API, a data source, a resolver, a function and a key each exist from the
            // moment their own create answers; a SCHEMA is installed ASYNCHRONOUSLY, so that
            // arm reads the creation's status back
            // ([`appsync_resources::readiness`]).
            Self::AppSyncResource(kind) => {
                appsync_resources::readiness(ctx, region, kind, physical_resource_id, declared)
                    .await
            }
            // `CreateLoadBalancer` answers the load balancer `provisioning`, in which it
            // serves no connection, so that arm waits for Elastic Load Balancing to report it
            // `active` ([`elastic_load_balancing::readiness`]); a target group, a listener and
            // a rule each exist the moment their own create answers.
            Self::ElasticLoadBalancing(kind) => {
                elastic_load_balancing::readiness(ctx, region, kind, physical_resource_id).await
            }
            // A certificate is in the listener's certificate list the moment
            // `AddListenerCertificates` answers.
            Self::ElbListenerCertificate => Ok(Readiness::Ready),
            // A revocation file is in the trust store the moment `AddTrustStoreRevocations`
            // answers: that service reports no state one of them is still being taken in in.
            Self::ElbTrustStoreRevocation => Ok(Readiness::Ready),
            // A custom domain exists as `CreateDomainName` answers; a MAPPING is reported
            // `PROCESSING` until AppSync has deployed it, which that arm waits out
            // ([`appsync_domain_names::readiness`]).
            Self::AppSyncDomainName(kind) => {
                appsync_domain_names::readiness(ctx, region, kind, physical_resource_id).await
            }
            // An Event API and a channel namespace exist as their creates answer; an
            // ASSOCIATION comes up `MERGE_SCHEDULED`, the merge it started being what makes the
            // Merged API serve the source API's schema, so that arm waits it out
            // ([`appsync_event_and_merged_apis::readiness`]).
            Self::AppSyncEventOrMergedApi(kind) => {
                appsync_event_and_merged_apis::readiness(ctx, region, kind, physical_resource_id)
                    .await
            }
            // A SERVICE and an INSTANCE exist from the moment the call that makes one has
            // answered; a NAMESPACE is created ASYNCHRONOUSLY — its create answers an
            // `OperationId` and reports the outcome through that operation alone — so that arm
            // holds the resource open until Cloud Map reports the operation terminal, and fails
            // it with the operation's own reason when it lands FAIL
            // ([`service_discovery::readiness`]).
            Self::ServiceDiscovery(kind) => {
                service_discovery::readiness(ctx, region, kind, physical_resource_id).await
            }
            // A WORKGROUP exists as its create answers and publishes no status at all, and so
            // do a SAVED QUERY and a PREPARED STATEMENT; a DATA CATALOG publishes one, and
            // Athena creates a federated
            // catalog asynchronously, so that arm asks ([`athena_resources::readiness`]).
            Self::Athena(kind) => {
                athena_resources::readiness(ctx, region, kind, physical_resource_id).await
            }
            // A queue, a job template and a preset each EXIST from the moment their own create
            // answers, and none of the three shapes publishes a state a brand-new one is still
            // coming up in ([`mediaconvert_resources::ready`]).
            Self::MediaConvert(_) => Ok(mediaconvert_resources::ready()),
            // A gateway and the three router resources each come up in a state they are not yet
            // usable in, which that arm waits out; a flow is answered in the `STANDBY` a created
            // flow rests in, a source endpoint `REGISTERED`, and the four resources attached to a
            // flow are part of it as the call that attached them returns
            // ([`mediaconnect_resources::readiness`]).
            Self::MediaConnectResource(kind) => {
                Box::pin(mediaconnect_resources::readiness(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // A network, a cluster and a channel placement group each come up in a state they
            // are not yet usable in, which that arm waits out; the monitoring templates, their
            // groups, a signal map, an SDI source and an input each exist the moment their own
            // create answers ([`medialive_resources::readiness`]).
            Self::MediaLive(kind) => {
                Box::pin(medialive_resources::readiness(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // Each of the three Studio resources is answered `Pending` — a domain in that status
            // admits no member, and neither member can be launched — so that arm asks until
            // SageMaker reports it `InService` ([`sagemaker_studio::readiness`]).
            Self::SageMakerStudio(kind) => {
                sagemaker_studio::readiness(ctx, region, kind, physical_resource_id).await
            }
            // A feature group is answered `Creating`, a hub `Creating`, and an algorithm and a
            // model package `Pending` while the validation their declaration asked for runs, so
            // that arm asks until SageMaker reports each of those in the status it serves it in;
            // the other ten of those entities exist the moment their create answers
            // ([`sagemaker_ai_entities::readiness`]).
            Self::SageMakerAiEntity(kind) => {
                sagemaker_ai_entities::readiness(ctx, region, kind, physical_resource_id).await
            }
            // A new image is answered `CREATING` while SageMaker builds it under the declared
            // role, so that arm asks until it reports the image `CREATED` — and an image it
            // settles into `CREATE_FAILED` fails the resource with the reason it gave
            // ([`sagemaker_image::readiness`]).
            Self::SageMakerImage => {
                sagemaker_image::readiness(ctx, region, physical_resource_id).await
            }
        }
    }

    /// Whether the set [`Self::ready_attributes`] reports is the WHOLE set of values the
    /// resource publishes, rather than the ones its create could not answer yet.
    ///
    /// It decides what a name the read does NOT carry means. An `AWS::CloudFormation::Stack`'s
    /// return values are not a roster of the TYPE at all — they are
    /// `Outputs.<NestedStackOutputName>`, one per output the CHILD's template declares — so
    /// which names exist is the child's to decide, and a revision of that template can stop
    /// declaring one: a name the child no longer publishes is a name nothing publishes, and the
    /// record must not go on reporting the value it read before. Every other type's return
    /// values are the fixed roster that type documents, which a read can only fill in and never
    /// retire, so their answers are merged into what the create already recorded.
    pub(super) fn publishes_every_attribute(self) -> bool {
        matches!(self, Self::NestedStack)
    }

    /// The attributes the owning service publishes for a resource it now reports up — see
    /// [`Provisioner::ready_attributes`](super::provisioner::Provisioner::ready_attributes).
    pub(super) async fn ready_attributes(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        resource_type: &str,
        physical_resource_id: &str,
        declared: Option<&Value>,
    ) -> Result<BTreeMap<String, String>, Refusal> {
        match self {
            Self::Builtin(provisioner) => {
                // Boxed for the reason [`Self::create`]'s arm records.
                Box::pin(provisioner.ready_attributes(
                    ctx,
                    region,
                    resource_type,
                    physical_resource_id,
                    declared,
                ))
                .await
            }
            // A function's `Arn` and the two members of its `SnapStartResponse` are the ones
            // its create answered with, so a resource this owner created has every attribute
            // it publishes already, and neither a layer
            // version nor a policy statement publishes one at all.
            // A mapping publishes the id its own create answered, which the resource already
            // carries as its physical id, so there is nothing left to read for it either; and
            // an inline policy publishes no attribute at all.
            // An alias's and a version's identifiers are the ones their own create
            // answered with, so there is nothing left to read for either.
            // An asynchronous-invocation configuration publishes no attribute at all: the
            // type's only return value is the pair that addresses it, which the resource
            // already carries as its physical id.
            Self::IamPolicy(_)
            | Self::LambdaAlias
            | Self::LambdaEventInvokeConfig
            | Self::LambdaEventSourceMapping
            | Self::LambdaFunction
            | Self::LambdaLayerVersion
            | Self::LambdaPermission
            | Self::LambdaResourceGrant(_)
            | Self::LambdaUrl
            | Self::LambdaVersion => Ok(BTreeMap::new()),
            // A signing profile's version and version ARN, and a code signing configuration's id
            // and ARN, are the ones their own creates answered with, so a resource this owner
            // created has every attribute it publishes already.
            Self::CodeSigning(_) => Ok(BTreeMap::new()),
            // A table's `Arn` and `StreamArn` are the ones its own `CreateTable` answered
            // with, and a global table's `TableId` beside them, so there is nothing left to
            // read once either resource is up.
            Self::DynamodbTable | Self::DynamodbGlobalTable => Ok(BTreeMap::new()),
            // A log group's `Arn` is the one CloudFormation's own naming rules compute for
            // it, and neither a stream nor a metric filter publishes an attribute at all; an
            // authorizer's `Arn` is the one its create answered with. So there is nothing
            // left to read once any of them is up.
            Self::LogsResource(_) | Self::IotAuthorizer => Ok(BTreeMap::new()),
            // A patch baseline's `Id` is the id its own create minted, so there is nothing
            // left to read once it is up.
            Self::SsmPatchBaseline => Ok(BTreeMap::new()),
            // Each Amazon EFS resource's published values — the file system's id and ARN, the
            // access point's id and ARN, the mount target's id and the address Amazon EFS
            // assigned it — are the ones its own create answered, so there is nothing left to
            // read once one is up.
            Self::EfsResource(_) => Ok(efs_resources::ready_attributes()),
            // Each S3 Files resource's published handles — the file system's id and ARN, the
            // access point's id and ARN, the mount target's id and the network placement that
            // service chose — are the ones its own create answered; its STATUS is the one the
            // resource was created in, so that one value is read again once the resource is up
            // ([`s3files_resources::ready_attributes`]).
            Self::S3FilesResource(kind) => {
                s3files_resources::ready_attributes(ctx, region, kind, physical_resource_id).await
            }
            // Each identity-store resource's one published handle is the identifier its own
            // create answered, so there is nothing left to read once it is up.
            Self::IdentityStoreResource(_) => Ok(identitystore_resources::ready_attributes()),
            // An access point's alias, ARN and network origin are the ones its own create read
            // back, so there is nothing left to read once it is up.
            Self::S3AccessPoint => Ok(BTreeMap::new()),
            // A POLICY's `PolicyStatus` is computed over the document that service has
            // ESTABLISHED, so that one value is read once the policy is in force; every other
            // type's published values are the ones its own create answered or read back
            // ([`s3control_resources::ready_attributes`]).
            Self::S3ControlResource(kind) => {
                s3control_resources::ready_attributes(ctx, region, kind, physical_resource_id)
                    .await
            }
            // A provisioning template's `TemplateArn` and a role alias's `RoleAliasArn` are
            // the ones their own creates answered with, so there is nothing left to read once
            // either is up.
            Self::IotProvisioningResource(_) => Ok(BTreeMap::new()),
            // A stream's ARN and id are the ones its own create answered, so there is nothing
            // left to read for one; an OTA update's STATUS is the one it was created in, so
            // the values that type publishes are read again once the update has settled
            // ([`iot_ota_resources::ready_attributes`]).
            Self::IotOtaResource(kind) => {
                iot_ota_resources::ready_attributes(ctx, region, kind, physical_resource_id).await
            }
            // An app monitor's `Id` is the one its own create answered, so there is nothing
            // left to read once it is up.
            Self::RumAppMonitor => Ok(BTreeMap::new()),
            // Neither Amazon WorkSpaces type publishes an attribute its own create did not
            // already answer ([`workspaces_resources::ready_attributes`]).
            Self::WorkSpacesResource(_) => Ok(workspaces_resources::ready_attributes()),
            // A topic rule's `Arn` is the one its create read back from the service that
            // minted it, and a thing's `Arn` and `Id` are the ones `CreateThing` answered, so
            // there is nothing left to read once either is up.
            Self::IotTopicRule | Self::IotThing => Ok(BTreeMap::new()),
            // A distribution's id and domain name, and an origin access control's id, are the
            // ones their own creates answered with; a key value store's STATUS is the one it
            // was created in, so that one value is read again once CloudFront reports the
            // store provisioned ([`cloudfront_resources::ready_attributes`]).
            Self::CloudFrontResource(kind) => {
                cloudfront_resources::ready_attributes(ctx, region, kind, physical_resource_id)
                    .await
            }
            // A custom domain's endpoint, zone and ARN are the ones `CreateDomainName`
            // answered with, and a mapping's identifier is the domain it was made on, so
            // there is nothing left to read once either resource is up.
            Self::AppSyncDomainName(_) => Ok(BTreeMap::new()),
            // An Event API's id, ARN and endpoints, and a channel namespace's ARN, are the ones
            // their own creates answered with; an ASSOCIATION publishes the STATE of the link,
            // which the merge its create scheduled has since left behind, so that one is read
            // again ([`appsync_event_and_merged_apis::ready_attributes`]).
            Self::AppSyncEventOrMergedApi(kind) => {
                appsync_event_and_merged_apis::ready_attributes(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                )
                .await
            }
            // A DNS namespace publishes the Route 53 hosted zone Cloud Map created WITH it,
            // which lives in another service and is therefore read again; a service's id, ARN
            // and name are the ones its own create answered with, and an instance publishes
            // nothing ([`service_discovery::ready_attributes`]).
            Self::ServiceDiscovery(kind) => {
                service_discovery::ready_attributes(ctx, region, kind, physical_resource_id)
                    .await
            }
            // A workgroup's and a data catalog's identity is the NAME the stack created it
            // under, a saved query's is the id its own create answered with and a prepared
            // statement's is the pair that addresses it, and none of them
            // publishes a further `Fn::GetAtt` attribute this emulator carries, so
            // there is nothing to read once one is up.
            Self::Athena(_) => Ok(BTreeMap::new()),
            // A MediaConvert queue, job template and preset each publish the NAME the stack
            // created them under and the ARN their own create answered with, so there is
            // nothing left to read once one is up.
            Self::MediaConvert(_) => Ok(BTreeMap::new()),
            // Each MediaConnect create answers the ARN that service minted and the read-only
            // values it reports beside it; a type whose resource comes up through a transient
            // state has the LIFECYCLE value it publishes read again once that service reports the
            // resource settled ([`mediaconnect_resources::ready_attributes`]).
            Self::MediaConnectResource(kind) => {
                Box::pin(mediaconnect_resources::ready_attributes(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // Each MediaLive create answers the id that service minted and the ARN built around
            // it; a type whose resource comes up through a transient state has the LIFECYCLE
            // value it publishes read again once that service reports the resource settled
            // ([`medialive_resources::ready_attributes`]).
            Self::MediaLive(kind) => {
                Box::pin(medialive_resources::ready_attributes(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // A Studio DOMAIN publishes the ARN and the Studio URL its own create answered
            // with, and a user profile its own ARN; a SPACE's address is no member of
            // `CreateSpace`'s answer at all, so that one is read off the space SageMaker now
            // holds ([`sagemaker_studio::ready_attributes`]).
            Self::SageMakerStudio(kind) => {
                sagemaker_studio::ready_attributes(ctx, region, kind, physical_resource_id).await
            }
            // Each of those SageMaker AI entities publishes what that service reports about it,
            // which that arm reads back once that service reports the resource up
            // ([`sagemaker_ai_entities::ready_attributes`]).
            Self::SageMakerAiEntity(kind) => {
                sagemaker_ai_entities::ready_attributes(ctx, region, kind, physical_resource_id)
                    .await
            }
            // An image publishes the one ARN its own create answered with, so there is nothing
            // left to read once that service reports it up.
            Self::SageMakerImage => Ok(BTreeMap::new()),
            // A task-definition revision's `TaskDefinitionArn` is the one its own
            // registration answered with, so there is nothing left to read once it is up.
            Self::EcsTaskDefinition => Ok(BTreeMap::new()),
            // Each of these types publishes its own identifier (an Elastic IP address its
            // address and allocation id, an attachment nothing at all), and the create
            // answered it, so there is nothing to read once the resource is up.
            Self::Ec2VpcNetwork(_) => Ok(BTreeMap::new()),
            // A flow log publishes its own identifier, which the create answered, so there is
            // nothing left to read once it is up.
            Self::Ec2FlowLog => Ok(BTreeMap::new()),
            // Each IPAM type's published values — the IPAM's ARN, default scopes, resource
            // discovery and counts, the scope's ARN and type, the pool's ARN and depth — are
            // the ones its own create answered, so there is nothing left to read once one is
            // up.
            Self::Ec2Ipam(_) => Ok(BTreeMap::new()),
            // Each transit gateway type publishes its own identifier — and the gateway its ARN
            // beside it — and the create answered every one of them, so there is nothing left to
            // read once one is up.
            Self::Ec2TransitGateway(_) => Ok(BTreeMap::new()),
            // Neither routing binding publishes an attribute at all: Amazon EC2 mints no
            // identifier for one, so there is nothing to read once it is in force.
            Self::Ec2TransitGatewayRouting(_) => Ok(BTreeMap::new()),
            // A STATIC ROUTE publishes no attribute at all: the type's only return value is the
            // pair that addresses it, which the resource already carries as its physical id.
            Self::Ec2TransitGatewayRoute => Ok(BTreeMap::new()),
            // Each plumbing type publishes its own identifier and, for a prefix list, the ARN,
            // owner and version its create answered, so there is nothing left to read once one
            // is up.
            Self::Ec2NetworkPlumbing(_) => Ok(BTreeMap::new()),
            // A VPN connection publishes its own identifier, which the create answered, so there
            // is nothing left to read once it is up.
            Self::Ec2VpnConnection => Ok(BTreeMap::new()),
            // An INSTANCE is the one Amazon EC2 type here with more to read once it is up:
            // its addresses and DNS names are not assigned until it is running
            // ([`ec2_instance::ready_attributes`]).
            Self::Ec2Instance => {
                ec2_instance::ready_attributes(ctx, region, physical_resource_id).await
            }
            // A Spot Fleet request's `Id` is the one its own request answered with, so there is
            // nothing left to read once the fleet is up.
            Self::Ec2SpotFleet => Ok(BTreeMap::new()),
            // A pool's `Name` is the one its own create answered with, and neither a role
            // attachment nor a principal-tag attribute map publishes an attribute this
            // emulator computes, so there is nothing left to read once the resource is up.
            Self::CognitoIdentityPool(_) => Ok(BTreeMap::new()),
            // A pool's ARN and issuer are read off the id its own create answered, a client's
            // name and secret are what that create answered, and an identity provider
            // publishes no attribute at all — so there is nothing left to read once any of
            // these resources is up.
            Self::CognitoUserPool(_) => Ok(BTreeMap::new()),
            // A nested stack's own id is what its create answered with, and the attributes it
            // publishes are its CHILD's outputs — "Fn::GetAtt … Outputs.<NestedStackOutputName>"
            // — which the child publishes only once it has finished coming up, so they are
            // read now ([`nested_stack::ready_attributes`]).
            Self::NestedStack => {
                Box::pin(nested_stack::ready_attributes(
                    ctx,
                    region,
                    physical_resource_id,
                ))
                .await
            }
            // A secret's ARN and name are the ones its own create answered with, so there is
            // nothing left to read once the resource is up; a state machine's `Arn` and `Name`
            // are the same case.
            // A rotation schedule's `Id` is the ARN of the secret it was configured on, which
            // its own create answered, so there is nothing left to read once it is up.
            Self::SecretsManagerRotationSchedule => Ok(BTreeMap::new()),
            // A pull through cache rule publishes no `Fn::GetAtt` attribute at all, so there
            // is nothing to read once it is up.
            Self::EcrPullThroughCacheRule => Ok(BTreeMap::new()),
            // A resource policy's `Id` is the ARN of the secret it was attached to, which its
            // own create answered, so there is nothing left to read once it is up.
            Self::SecretsManagerResourcePolicy => Ok(BTreeMap::new()),
            Self::SecretsManagerSecret | Self::StepFunctionsStateMachine => Ok(BTreeMap::new()),
            // An attachment publishes the ARN of the secret it attached a target to, which its
            // own create answered, so there is nothing left to read once it is made.
            Self::SecretsManagerSecretTargetAttachment => Ok(BTreeMap::new()),
            // A version's and an alias's `Arn` are the ones their own creates answered with, so
            // there is nothing left to read once either resource is up.
            Self::StepFunctionsVersionOrAlias(_) => Ok(BTreeMap::new()),
            // An api's id and its root resource, and the id of a resource or a deployment, are
            // the ones their own creates answered with, so there is nothing left to read once
            // the resource is up.
            Self::ApiGatewayRestApi(_) => Ok(BTreeMap::new()),
            // A target publishes no attribute at all, and a policy's `Arn` is the one its own
            // put answered with, so there is nothing left to read once either is up.
            Self::ApplicationAutoScaling(_) => Ok(BTreeMap::new()),
            // Each of these resources publishes the identifier its own create answered — which
            // the resource already carries as its physical id — and a profile's `KmsKeyArn`
            // came back with that same create, so there is nothing left to read once the
            // resource is up.
            Self::AppConfigResource(_) => Ok(BTreeMap::new()),
            // A hosted version's number came back with its own create, so there is nothing left
            // to read for one; a DEPLOYMENT publishes the STATE of the rollout, which the stages
            // it has been through since its create have left behind, so that one is read again
            // ([`appconfig_rollout::ready_attributes`]).
            Self::AppConfigRollout(kind) => {
                appconfig_rollout::ready_attributes(ctx, region, kind, physical_resource_id).await
            }
            // A run's number and the status it was started in both came back with its own start,
            // so there is nothing left to read for one
            // ([`appconfig_experiment_run::ready_attributes`]).
            Self::AppConfigExperimentRun => Ok(appconfig_experiment_run::ready_attributes()),
            // Each AppSync resource publishes the identifiers its own create answered — the
            // API's id, ARN and endpoints among them — so there is nothing left to read once
            // the resource is up.
            Self::AppSyncResource(_) => Ok(BTreeMap::new()),
            // A load balancer is the one type here with more to read once it is up: the host
            // it publishes, its hosted zone and the groups in front of it are what Elastic
            // Load Balancing fills in as it provisions the load balancer
            // ([`elastic_load_balancing::ready_attributes`]). A target group, a listener and a
            // rule publish the ARN their own create answered, so there is nothing left to read
            // for any of them.
            Self::ElasticLoadBalancing(kind) => {
                elastic_load_balancing::ready_attributes(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                )
                .await
            }
            // A certificate attachment publishes no attribute at all: Elastic Load Balancing
            // mints no handle for a certificate-list entry, so there is nothing to read for it.
            Self::ElbListenerCertificate => Ok(BTreeMap::new()),
            // Nor does a revocation file: what that service reports about one is read back
            // through its own read of the trust store's revocation files rather than published as
            // an attribute of the resource.
            Self::ElbTrustStoreRevocation => Ok(BTreeMap::new()),
        }
    }

    /// Whether the owning service has finished removing a deleted resource — see
    /// [`Provisioner::removal`](super::provisioner::Provisioner::removal), whose `declared`
    /// this passes straight through.
    pub(super) async fn removal(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        physical_resource_id: &str,
        declared: Option<&Value>,
    ) -> Result<Removal, Refusal> {
        match self {
            Self::Builtin(provisioner) => {
                // Boxed for the reason [`Self::create`]'s arm records.
                Box::pin(provisioner.removal(ctx, region, physical_resource_id, declared)).await
            }
            // The table in the stack's own Region is the resource either DynamoDB type is
            // addressed by, so the same read answers whether that service still holds it.
            Self::DynamodbTable | Self::DynamodbGlobalTable => {
                dynamodb_table::removal(ctx, region, physical_resource_id).await
            }
            // `Delete<entity>Policy` takes the embedded document away, so there is nothing
            // to wait for.
            Self::IamPolicy(_) => Ok(Removal::Gone),
            // `DeleteAlias` takes the alias away, so there is nothing to wait for.
            Self::LambdaAlias => Ok(Removal::Gone),
            Self::LambdaVersion => {
                lambda_version::removal(ctx, region, physical_resource_id).await
            }
            Self::LambdaEventSourceMapping => {
                lambda_event_source_mapping::removal(ctx, region, physical_resource_id).await
            }
            Self::LambdaFunction => {
                lambda_function::removal(ctx, region, physical_resource_id).await
            }
            // `DeleteLayerVersion` takes the version away, so there is nothing to wait for.
            Self::LambdaLayerVersion => Ok(Removal::Gone),
            // `RemovePermission` takes the statement away, so there is nothing to wait for.
            Self::LambdaPermission => Ok(Removal::Gone),
            // `DeleteFunctionUrlConfig` takes the URL away as it answers, and
            // `RemoveLayerVersionPermission` and `DeleteResourcePolicy` take their documents
            // away the same way, so there is nothing to wait for on any of them.
            Self::LambdaUrl | Self::LambdaResourceGrant(_) => Ok(Removal::Gone),
            // `CancelSigningProfile` takes the profile out of service as it answers and
            // `DeleteCodeSigningConfig` takes the configuration away, so there is nothing to wait
            // for on either ([`code_signing::removal`]).
            Self::CodeSigning(_) => Ok(code_signing::removal()),
            // `DeleteFunctionEventInvokeConfig` takes the configuration away as it answers,
            // so there is nothing to wait for either.
            Self::LambdaEventInvokeConfig => Ok(Removal::Gone),
            // Each of these deletes takes the resource away as it answers: neither
            // CloudWatch Logs nor AWS IoT reports a state a removed one is still being
            // deleted in.
            Self::LogsResource(_) => Ok(logs_resources::removal()),
            Self::IotAuthorizer => Ok(iot_authorizer::removal()),
            // `DeletePatchBaseline` takes the baseline away as it answers, so there is
            // nothing to wait for either.
            Self::SsmPatchBaseline => Ok(ssm_patch_baseline::removal()),
            // A file system and a mount target are gone as their deletes answer; an ACCESS
            // POINT is the one Amazon EFS keeps describing while it removes it, which that arm
            // waits out ([`efs_resources::removal`]).
            Self::EfsResource(kind) => {
                efs_resources::removal(ctx, region, kind, physical_resource_id).await
            }
            // Each S3 Files delete takes the resource away as it answers — a read of the
            // handle then answers that service's modelled 404 — so none of the four waits for
            // anything ([`s3files_resources::removal`]).
            Self::S3FilesResource(_) => Ok(s3files_resources::removal()),
            // Both identity-store deletes take the resource away as they answer — a read of the
            // handle then answers that API's own not-found — so neither waits for anything
            // ([`identitystore_resources::removal`]).
            Self::IdentityStoreResource(_) => Ok(identitystore_resources::removal()),
            Self::S3AccessPoint => Ok(s3_access_point::removal()),
            // A Multi-Region Access Point is reported `DELETING` while its delete propagates,
            // which that arm waits out; every other delete there takes the resource away as it
            // answers ([`s3control_resources::removal`]).
            Self::S3ControlResource(kind) => {
                s3control_resources::removal(ctx, region, kind, physical_resource_id).await
            }
            Self::IotProvisioningResource(_) => Ok(iot_provisioning_resources::removal()),
            Self::IotOtaResource(_) => Ok(iot_ota_resources::removal()),
            // `DeleteThing` takes the thing's record away as it answers too
            // ([`iot_thing::removal`]).
            Self::IotThing => Ok(iot_thing::removal()),
            // `DeleteAppMonitor` takes the monitor away as it answers too
            // ([`rum_app_monitor::removal`]).
            Self::RumAppMonitor => Ok(rum_app_monitor::removal()),
            // `DeleteIpGroup` takes the group away as it answers; a connection alias is the one
            // that has a removal to come out of, which that arm asks that service about
            // ([`workspaces_resources::removal`]).
            Self::WorkSpacesResource(kind) => {
                workspaces_resources::removal(ctx, region, kind, physical_resource_id).await
            }
            // `DeleteTopicRule` takes the rule away as it answers too
            // ([`iot_topic_rule::removal`]).
            Self::IotTopicRule => Ok(iot_topic_rule::removal()),
            // An origin access control is gone as its delete answers; a DISTRIBUTION has to
            // be disabled and its disabled configuration has to reach the edge locations
            // first, which this arm waits out ([`cloudfront_resources::removal`]).
            Self::CloudFrontResource(kind) => {
                // Boxed for the reason [`Self::create`]'s arm records.
                Box::pin(cloudfront_resources::removal(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // `DeregisterTaskDefinition` marks the revision `INACTIVE` as it answers, so
            // there is nothing to wait for.
            Self::EcsTaskDefinition => Ok(ecs_task_definition::removal()),
            // Each of these deletes takes the resource away as it answers — Amazon EC2
            // reports no state a deleted route table, association, endpoint, gateway,
            // attachment, address or route is still being removed in — except the NAT
            // gateway, whose `deleting` state that arm waits out
            // ([`ec2_vpc_network::removal`]).
            Self::Ec2VpcNetwork(kind) => {
                ec2_vpc_network::removal(ctx, region, kind, physical_resource_id).await
            }
            // `DeleteFlowLogs` takes the flow log away as it answers: Amazon EC2 reports no
            // state a deleted one is still being removed in.
            Self::Ec2FlowLog => Ok(Removal::Gone),
            // Each IPAM delete moves the resource into a `delete-in-progress` state rather
            // than taking it away as it answers, so that arm waits for that service to report
            // it gone ([`ec2_ipam::removal`]).
            Self::Ec2Ipam(kind) => {
                ec2_ipam::removal(ctx, region, kind, physical_resource_id).await
            }
            // Each transit gateway delete moves the resource into a `deleting` state rather than
            // taking it away as it answers, so that arm waits for Amazon EC2 to report it gone
            // ([`ec2_transit_gateway::removal`]).
            Self::Ec2TransitGateway(kind) => {
                ec2_transit_gateway::removal(ctx, region, kind, physical_resource_id).await
            }
            // An unbind leaves the binding being taken down rather than gone, and the route
            // table it named refuses its own delete while it is still there, so that arm holds
            // the deletion open until Amazon EC2 no longer reports the pair
            // ([`ec2_transit_gateway_routing::removal`]).
            Self::Ec2TransitGatewayRouting(kind) => {
                ec2_transit_gateway_routing::removal(ctx, region, kind, physical_resource_id)
                    .await
            }
            // `DeleteTransitGatewayRoute` takes the route out of its table as it answers: Amazon
            // EC2 reports no state a deleted route is still being removed in.
            Self::Ec2TransitGatewayRoute => Ok(Removal::Gone),
            // Every plumbing delete takes the resource away as it answers, and the two
            // associations are removed by putting the default back, except the prefix list's,
            // which that arm waits out ([`ec2_network_plumbing::removal`]).
            Self::Ec2NetworkPlumbing(kind) => {
                ec2_network_plumbing::removal(ctx, region, kind, physical_resource_id).await
            }
            // `DeleteVpnConnection` moves the connection into `deleting` rather than taking it
            // away as it answers, so that arm waits for Amazon EC2 to report it gone
            // ([`ec2_vpn_connection::removal`]).
            Self::Ec2VpnConnection => {
                ec2_vpn_connection::removal(ctx, region, physical_resource_id).await
            }
            // `TerminateInstances` moves the instance into `shutting-down`, so this arm waits
            // for Amazon EC2 to report it `terminated` ([`ec2_instance::removal`]).
            Self::Ec2Instance => {
                ec2_instance::removal(ctx, region, physical_resource_id).await
            }
            // `CancelSpotFleetRequests` moves the request into a cancelled state and that
            // service keeps the cancelled request on record, so this arm waits for the
            // cancellation to be in force ([`ec2_spot_fleet::removal`]).
            Self::Ec2SpotFleet => {
                ec2_spot_fleet::removal(ctx, region, physical_resource_id).await
            }
            // `DeleteIdentityPool` takes the pool away as it answers, and the calls that
            // clear a pool's roles and put a provider back on the default principal-tag
            // mappings leave nothing behind either.
            Self::CognitoIdentityPool(_) => Ok(Removal::Gone),
            // `DeleteUserPool`, `DeleteUserPoolClient` and `DeleteIdentityProvider` each take
            // the resource away as they answer.
            Self::CognitoUserPool(_) => Ok(Removal::Gone),
            // `DeleteStack` starts the child's deletion, so the parent's resource is held
            // open until CloudFormation no longer holds the stack.
            Self::NestedStack => {
                Box::pin(nested_stack::removal(ctx, region, physical_resource_id)).await
            }
            Self::SecretsManagerRotationSchedule => {
                Ok(secretsmanager_rotation_schedule::removal())
            }
            Self::EcrPullThroughCacheRule => Ok(ecr_pull_through_cache_rule::removal()),
            Self::SecretsManagerResourcePolicy => {
                Ok(secretsmanager_resource_policy::removal())
            }
            Self::SecretsManagerSecret => {
                secretsmanager_secret::removal(ctx, region, physical_resource_id).await
            }
            // The write that takes the details out of the secret answers as it is made, so
            // there is nothing to wait for.
            Self::SecretsManagerSecretTargetAttachment => {
                Ok(secretsmanager_secret_target_attachment::removal())
            }
            Self::StepFunctionsStateMachine => {
                step_functions_state_machine::removal(ctx, region, physical_resource_id).await
            }
            // `DeleteStateMachineVersion` and `DeleteStateMachineAlias` each take the resource
            // away as they answer, so there is nothing to wait for.
            Self::StepFunctionsVersionOrAlias(_) => {
                Ok(step_functions_versions_and_aliases::removal())
            }
            // Every API Gateway delete here takes the resource away as it answers: that
            // service reports no state a deleted api, resource, method, deployment, stage or
            // VPC link is still being removed in.
            Self::ApiGatewayRestApi(_) => Ok(Removal::Gone),
            // Deregistering a target and deleting a policy each take the resource away as the
            // call answers: Application Auto Scaling reports no state a deleted one is still
            // being removed in.
            Self::ApplicationAutoScaling(_) => Ok(Removal::Gone),
            // Each AppConfig delete takes the resource away as it answers: that service reports
            // no state a deleted application, environment, profile or strategy is still being
            // removed in.
            Self::AppConfigResource(_) => Ok(appconfig_resources::removal()),
            // `DeleteHostedConfigurationVersion` takes the version away as it answers, and a
            // deployment's removal stops a rollout still in flight, which AppConfig reports no
            // state a removed resource is still being deleted in
            // ([`appconfig_rollout::removal`]).
            Self::AppConfigRollout(_) => Ok(appconfig_rollout::removal()),
            // Stopping a run ends it as the call answers, and AppConfig reports no state a removed
            // run is still being deleted in ([`appconfig_experiment_run::removal`]).
            Self::AppConfigExperimentRun => Ok(appconfig_experiment_run::removal()),
            // Each AppSync delete takes the resource away as it answers: that service reports
            // no state a removed API, data source, resolver, function, key or schema type is
            // still being deleted in. A CACHE is the exception — `DeleteApiCache` takes the
            // instance down over a span it reports as `DELETING` — so that arm asks until the
            // API holds no cache any more ([`appsync_resources::removal`]).
            Self::AppSyncResource(kind) => {
                appsync_resources::removal(ctx, region, kind, physical_resource_id).await
            }
            // Each Elastic Load Balancing delete takes the resource away as it answers: that
            // service reports no state a deleted load balancer, target group, listener or rule
            // is still being removed in.
            Self::ElasticLoadBalancing(_) => Ok(elastic_load_balancing::removal()),
            // `RemoveListenerCertificates` takes the certificate off the list as it answers, so
            // there is nothing to wait for either.
            Self::ElbListenerCertificate => Ok(Removal::Gone),
            // `RemoveTrustStoreRevocations` takes the revocation file off the trust store as it
            // answers, so there is nothing to wait for either.
            Self::ElbTrustStoreRevocation => Ok(Removal::Gone),
            // `DeleteDomainName` takes the domain away as it answers — the mapping it
            // carried with it — and `DisassociateApi` leaves the domain carrying none, so
            // there is nothing to wait for either.
            Self::AppSyncDomainName(_) => Ok(appsync_domain_names::removal()),
            // `DeleteApi` and `DeleteChannelNamespace` each take the resource away as they
            // answer; `DisassociateSourceGraphqlApi` SCHEDULES the association's deletion, so
            // that arm asks until AppSync no longer holds the link
            // ([`appsync_event_and_merged_apis::removal`]).
            Self::AppSyncEventOrMergedApi(kind) => {
                appsync_event_and_merged_apis::removal(ctx, region, kind, physical_resource_id)
                    .await
            }
            // `DeleteService` and `DeregisterInstance` each take the resource away as they
            // answer, so neither is asked about; `DeleteNamespace` answers an `OperationId` and
            // the namespace goes on being reported while that operation runs, so that arm asks
            // until Cloud Map no longer holds the namespace
            // ([`service_discovery::removal`]).
            Self::ServiceDiscovery(kind) => {
                service_discovery::removal(ctx, region, kind, physical_resource_id).await
            }
            // `DeleteWorkGroup`, `DeleteDataCatalog`, `DeleteNamedQuery` and
            // `DeletePreparedStatement` each take the
            // resource away as they answer, so there is nothing to wait for; a CAPACITY
            // RESERVATION is removed in the two steps Athena requires — cancelled, then
            // deleted — so that arm asks until the account no longer holds it
            // ([`athena_resources::removal`]).
            Self::Athena(kind) => {
                athena_resources::removal(ctx, region, kind, physical_resource_id).await
            }
            // `DeleteQueue`, `DeleteJobTemplate` and `DeletePreset` each take the resource away
            // as they answer, so there is nothing to wait for
            // ([`mediaconvert_resources::removal`]).
            Self::MediaConvert(_) => Ok(mediaconvert_resources::removal()),
            // A gateway and the three router resources are each deleted ASYNCHRONOUSLY — the
            // delete answers the resource in the state that service settles the removal out of —
            // so that arm holds the removal open until MediaConnect reports it terminal or holds
            // the resource no longer; `DeleteFlow` and the removals of what is attached to a flow
            // take the resource away as they answer
            // ([`mediaconnect_resources::removal`]).
            Self::MediaConnectResource(kind) => {
                Box::pin(mediaconnect_resources::removal(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // A cluster and a channel placement group are each deleted ASYNCHRONOUSLY, and a
            // cluster still holding a group that has not reached its terminal state refuses its
            // own delete, so that arm holds the removal open until MediaLive no longer reports
            // the resource ([`medialive_resources::removal`]).
            Self::MediaLive(kind) => {
                Box::pin(medialive_resources::removal(
                    ctx,
                    region,
                    kind,
                    physical_resource_id,
                ))
                .await
            }
            // Every Studio delete is asynchronous: SageMaker reports the resource `Deleting` and
            // goes on answering reads of it until the removal is through, so that arm asks until
            // that service no longer holds it ([`sagemaker_studio::removal`]).
            Self::SageMakerStudio(kind) => {
                sagemaker_studio::removal(ctx, region, kind, physical_resource_id).await
            }
            // A feature group is reported `Deleting` until that service has let it go, while the
            // other thirteen are gone as their deletes answer: that arm decides which by READING
            // the resource back ([`sagemaker_ai_entities::removal`]).
            Self::SageMakerAiEntity(kind) => {
                sagemaker_ai_entities::removal(ctx, region, kind, physical_resource_id).await
            }
            // `DeleteImage` releases the image and every version of it, so that arm asks until
            // SageMaker no longer holds it ([`sagemaker_image::removal`]).
            Self::SageMakerImage => {
                sagemaker_image::removal(ctx, region, physical_resource_id).await
            }
        }
    }

    /// Apply a changed declaration to a resource that exists — see
    /// [`Provisioner::update`](super::provisioner::Provisioner::update).
    ///
    /// The declaration being applied is validated against what its type's schema requires
    /// first, as the create's is: the provider validates every model it is handed, so an
    /// update that DROPS a property that schema marks required fails the resource with the
    /// validator's own sentence rather than being applied without it.
    ///
    /// `putting_back` is whether the deployment asking is putting the configuration in force
    /// before a failed operation BACK rather than deploying one a client submitted
    /// ([`super::StackProvenance::putting_back`]): a resource that is itself a STACK is asked
    /// for nothing while it is undoing its own failed operation, because that is the same
    /// configuration being put back ([`nested_stack::update`]).
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn update(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        resource: &StoredResource,
        declared: &Value,
        propagated: &[(String, String)],
        acknowledged: &[String],
        putting_back: bool,
    ) -> Result<Option<Created>, Refusal> {
        if let Some(refusal) = model_validation::refusal(&resource.resource_type, declared) {
            return Err(refusal);
        }
        match self {
            // The bucket's own provider, whose update half lives beside this algorithm
            // ([`s3_bucket`]): a property Amazon S3 publishes a call to write on a live
            // bucket is applied to the bucket the stack created rather than replacing it.
            Self::Builtin(Provisioner::S3Bucket) => {
                s3_bucket::update(ctx, region, resource, declared).await
            }
            Self::Builtin(provisioner) => {
                // Boxed for the reason [`Self::create`]'s arm records.
                Box::pin(provisioner.update(ctx, region, resource, declared, propagated)).await
            }
            Self::DynamodbTable => {
                dynamodb_table::update(ctx, region, resource, declared).await
            }
            // A changed declaration of a global table moves the Regions its group spans,
            // which is `UpdateTable`'s `ReplicaUpdates`
            // ([`dynamodb_table::global_table::update`]).
            Self::DynamodbGlobalTable => {
                dynamodb_table::global_table::update(ctx, region, resource, declared).await
            }
            Self::IamPolicy(kind) => iam_policy::update(ctx, region, kind, resource, declared)
                .await
                .map(|()| Some(Created::default())),
            Self::LambdaAlias => lambda_alias::update(ctx, region, resource, declared)
                .await
                .map(Some),
            // The two properties of a published version that are calls of their own are
            // applied by making those calls again on the version the stack published; the
            // members the publish itself froze are create-only, so a declaration restating one
            // of them replaces the resource rather than reaching this arm
            // ([`lambda_version::update`]).
            Self::LambdaVersion => lambda_version::update(ctx, region, resource, declared)
                .await
                .map(Some),
            Self::LambdaEventSourceMapping => {
                lambda_event_source_mapping::update(ctx, region, resource, declared).await
            }
            // `PutFunctionEventInvokeConfig` writes the WHOLE configuration of the qualifier
            // it addresses, so a changed declaration is applied by putting it
            // ([`lambda_event_invoke_config::update`]).
            Self::LambdaEventInvokeConfig => {
                lambda_event_invoke_config::update(ctx, region, resource, declared)
                    .await
                    .map(Some)
            }
            Self::LambdaFunction => lambda_function::update(ctx, region, resource, declared)
                .await
                .map(Some),
            // A published layer version cannot be CHANGED: Lambda publishes no call that
            // edits one, so a changed declaration is reported as not applied rather than as
            // a success that dropped the caller's change.
            Self::LambdaLayerVersion => Ok(None),
            // A statement of a policy cannot be CHANGED in place: `AddPermission` adds one
            // and `RemovePermission` removes one, so a changed declaration is applied by
            // replacing the statement with the two calls Lambda publishes
            // ([`lambda_permission::update`]).
            Self::LambdaPermission => lambda_permission::update(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateFunctionUrlConfig` writes the settings of the URL it addresses, so a
            // changed declaration is applied by making that call
            // ([`lambda_url::update`]).
            Self::LambdaUrl => lambda_url::update(ctx, region, resource, declared)
                .await
                .map(Some),
            // A resource-based policy is written WHOLE by its put, so a changed declaration is
            // applied by putting it; a layer version's statement has no call that edits one
            // ([`lambda_resource_grants::update`]).
            Self::LambdaResourceGrant(kind) => {
                lambda_resource_grants::update(ctx, region, kind, resource, declared).await
            }
            // `UpdateCodeSigningConfig` takes every input member of its type, so a changed
            // declaration is applied to the configuration the stack created; a signing profile
            // cannot be changed at all ([`code_signing::update`]).
            Self::CodeSigning(kind) => {
                code_signing::update(ctx, region, kind, resource, declared).await
            }
            Self::LogsResource(kind) => {
                logs_resources::update(ctx, region, kind, resource, declared).await
            }
            Self::IotAuthorizer => {
                iot_authorizer::update(ctx, region, resource, declared).await
            }
            // A changed declaration is written to the baseline the stack already has, and the
            // patch groups it registers are brought into line with what it now asks for
            // ([`ssm_patch_baseline::update`]).
            Self::SsmPatchBaseline => {
                ssm_patch_baseline::update(ctx, region, resource, declared).await
            }
            // Each Amazon EFS resource takes a changed property through the call that service
            // publishes for changing it on the resource that exists — a file system's
            // throughput and the four settings that are calls of their own, a mount target's
            // security groups ([`efs_resources::update`]) — so the resource keeps the identity
            // Amazon EFS minted. Every other property is create-only and replaces it instead.
            Self::EfsResource(kind) => {
                efs_resources::update(ctx, region, kind, resource, declared).await
            }
            // An S3 Files mount target takes its security groups anew through the call that
            // service publishes for exactly that, and a FILE SYSTEM POLICY its whole document
            // through the put that "creates or replaces" one; a file system and an access
            // point are immutable beside their tags, so a changed declaration of either
            // replaces the resource instead ([`s3files_resources::update`]).
            Self::S3FilesResource(kind) => {
                s3files_resources::update(ctx, region, kind, resource, declared).await
            }
            // An identity-store GROUP takes its display name and its description anew through
            // that API's own `UpdateGroup`; a MEMBERSHIP is the binding its properties name and
            // that API publishes no update of one, so a changed declaration of it replaces the
            // membership instead ([`identitystore_resources::update`]).
            Self::IdentityStoreResource(kind) => {
                identitystore_resources::update(ctx, region, kind, resource, declared).await
            }
            // Everything `CreateAccessPoint` fixed is create-only and replaces the point
            // instead ([`crate::state::template::replacement_properties`] records them); its
            // TAG SET is the one property a point that exists takes anew, and that travels
            // through its own arm ([`s3_access_point::retag`]), so a declaration whose only
            // change is its tags is applied in place and the point keeps its identity
            // ([`s3_access_point::update`]).
            Self::S3AccessPoint => s3_access_point::update(resource, declared),
            // Every property of these types is one its create takes and no call of that
            // service changes in place — a Multi-Region Access Point's buckets are the set it
            // was created over, an Access Grants location's scope and role are create-only,
            // and a POLICY's whole configuration is the document its put established, which
            // the put below re-applies by replacing the resource — so a changed declaration is
            // reported as not applied and the algorithm above replaces the resource instead.
            Self::S3ControlResource(_) => Ok(None),
            Self::IotProvisioningResource(kind) => {
                iot_provisioning_resources::update(ctx, region, kind, resource, declared).await
            }
            // `UpdateStream` writes the description, the files and the role of the stream it
            // addresses by id, so a changed declaration is applied in place and the stream
            // keeps its identity and its ARN; AWS IoT publishes no call that edits an OTA
            // UPDATE at all, so a changed declaration of one replaces the resource instead
            // ([`iot_ota_resources::update`]).
            Self::IotOtaResource(kind) => {
                iot_ota_resources::update(ctx, region, kind, resource, declared).await
            }
            // `UpdateThing` writes the attribute list of the thing it addresses by name, so a
            // changed declaration is applied in place and the thing keeps its identity, its ARN
            // and its id ([`iot_thing::update`]).
            Self::IotThing => iot_thing::update(ctx, region, resource, declared)
                .await
                .map(Some),
            // `UpdateAppMonitor` writes the six members a monitor's declaration can change on
            // the monitor it addresses by name, so a changed declaration is applied in place
            // and the monitor keeps its identity, its id and its ARN
            // ([`rum_app_monitor::update`]).
            // A GROUP takes its rules anew through `UpdateRulesOfIpGroup`, the one call that
            // service publishes for changing a resource of this family; an ALIAS is the string it
            // redirects and is replaced instead ([`workspaces_resources::update`]).
            Self::WorkSpacesResource(kind) => {
                workspaces_resources::update(ctx, region, kind, resource, declared).await
            }
            Self::RumAppMonitor => rum_app_monitor::update(ctx, region, resource, declared)
                .await
                .map(Some),
            // `ReplaceTopicRule` writes the WHOLE payload of the rule it addresses by name, so
            // a changed declaration is applied by replacing it and the rule keeps its identity
            // and its ARN ([`iot_topic_rule::update`]).
            Self::IotTopicRule => iot_topic_rule::update(ctx, region, resource, declared)
                .await
                .map(Some),
            // Both CloudFront types are changed by that service's own update, which takes the
            // whole configuration and the version the caller read, so the resource keeps the
            // id its create minted ([`cloudfront_resources::update`]).
            Self::CloudFrontResource(kind) => {
                // Boxed for the reason [`Self::create`]'s arm records.
                Box::pin(cloudfront_resources::update(
                    ctx, region, kind, resource, declared, propagated,
                ))
                .await
            }
            // A task-definition revision cannot be CHANGED: Amazon ECS publishes no call that
            // edits one, so every property that travels to its registration is create-only and
            // a declaration stating one differently replaces the revision instead of reaching
            // the arm. What does reach it is a change to the resource's TAGS, which are
            // reconciled on the revision's ARN by the tagging pair ([`ecs_task_definition`]'s
            // own `update` and `retag`).
            Self::EcsTaskDefinition => ecs_task_definition::update(resource, declared),
            // Each of these Amazon EC2 types takes a changed property through the call that
            // service publishes for changing it on the resource that exists — a gateway
            // attachment's gateway through the detach and attach pair, a route's target
            // through `ReplaceRoute`, an endpoint's members through `ModifyVpcEndpoint`, a
            // rule's description through the update for its direction, and every taggable one's
            // tags through the tagging calls ([`ec2_vpc_network::update`]) — so the resource
            // keeps the identity it has. A property no such call carries is create-only and
            // replaces the resource instead.
            Self::Ec2VpcNetwork(kind) => {
                ec2_vpc_network::update(ctx, region, kind, resource, declared).await
            }
            // A flow log takes only its TAG SET anew: every other property of the type is a
            // member of `CreateFlowLogs` that no call of that service restates, so a changed
            // declaration is reported as not applied and the resource is replaced instead
            // ([`ec2_flow_log::update`]).
            Self::Ec2FlowLog => ec2_flow_log::update(resource, declared),
            // An IPAM takes its changed members through `ModifyIpam`, so it keeps the identity
            // that service minted; a changed SCOPE or POOL property is create-only here and
            // replaces the resource instead ([`ec2_ipam::update`]).
            Self::Ec2Ipam(kind) => {
                ec2_ipam::update(ctx, region, kind, resource, declared).await
            }
            // A transit gateway and a route table take only their TAG SET anew; an ATTACHMENT
            // takes nothing at all, its subnets being added and removed rather than stated — so
            // a changed declaration is reported as not applied
            // ([`ec2_transit_gateway::update`]).
            // Both properties of a routing binding are the binding it IS, so a changed
            // declaration asks for a different one and nothing is applied in place
            // ([`ec2_transit_gateway_routing::update`]).
            Self::Ec2TransitGatewayRouting(_) => {
                ec2_transit_gateway_routing::update(resource, declared)
            }
            // Every property of a STATIC ROUTE is fixed by the create — the table and the
            // destination are the route it IS, and no call of that service re-points the target
            // of the route the stack made — so nothing is applied in place
            // ([`ec2_transit_gateway_route::update`]).
            Self::Ec2TransitGatewayRoute => {
                ec2_transit_gateway_route::update(resource, declared)
            }
            Self::Ec2TransitGateway(kind) => {
                ec2_transit_gateway::update(kind, resource, declared)
            }
            // A plumbing resource takes only its TAG SET anew: every other property of each is a
            // member of the call that made it which no call of that service restates, so a
            // changed declaration is reported as not applied and the resource is replaced
            // instead ([`ec2_network_plumbing::update`]).
            Self::Ec2NetworkPlumbing(kind) => {
                ec2_network_plumbing::update(kind, resource, declared)
            }
            // A VPN connection takes only its TAG SET anew: every other property of the type is a
            // member of the create, and the calls that restate one on a connection that exists
            // are not applied here, so a changed declaration is reported as not applied and the
            // connection is replaced instead ([`ec2_vpn_connection::update`]).
            Self::Ec2VpnConnection => ec2_vpn_connection::update(resource, declared),
            // An INSTANCE takes the policies `ModifyInstanceAttribute` writes while it runs,
            // and its tags ([`ec2_instance::update`]); the properties that are part of the
            // machine it runs as are either create-only or applied by stopping the instance,
            // which this deployment does not do.
            Self::Ec2Instance => ec2_instance::update(ctx, region, resource, declared).await,
            // A Spot Fleet request takes the capacities `ModifySpotFleetRequest` changes on the
            // fleet that exists; a change to any other member of its configuration is one no
            // call of that service carries ([`ec2_spot_fleet::update`]).
            Self::Ec2SpotFleet => ec2_spot_fleet::update(ctx, region, resource, declared).await,
            Self::CognitoIdentityPool(kind) => {
                cognito_identity_pool::update(ctx, region, kind, resource, declared).await
            }
            Self::CognitoUserPool(kind) => {
                cognito_user_pool::update(ctx, region, kind, resource, declared, propagated)
                    .await
            }
            // A nested stack is CHANGED by CloudFormation's own `UpdateStack`, under the id
            // the create minted, so the child keeps its identity and its resources. Boxed for
            // the reason [`Self::create`]'s arm records.
            Self::NestedStack => {
                Box::pin(nested_stack::update(
                    ctx,
                    region,
                    resource,
                    declared,
                    propagated,
                    acknowledged,
                    putting_back,
                ))
                .await
            }
            Self::SecretsManagerRotationSchedule => {
                secretsmanager_rotation_schedule::update(ctx, region, resource, declared).await
            }
            Self::EcrPullThroughCacheRule => {
                ecr_pull_through_cache_rule::update(ctx, region, resource, declared).await
            }
            Self::SecretsManagerResourcePolicy => {
                secretsmanager_resource_policy::update(ctx, region, resource, declared).await
            }
            Self::SecretsManagerSecret => {
                secretsmanager_secret::update(ctx, region, resource, declared).await
            }
            // An attachment re-pointed at another target writes that target's details over the
            // ones it wrote before; one re-pointed at another SECRET is a different resource,
            // which that arm reports as a change it cannot make
            // ([`secretsmanager_secret_target_attachment::update`]).
            Self::SecretsManagerSecretTargetAttachment => {
                secretsmanager_secret_target_attachment::update(ctx, region, resource, declared)
                    .await
            }
            Self::StepFunctionsStateMachine => {
                step_functions_state_machine::update(ctx, region, resource, declared, propagated)
                    .await
            }
            // An alias is re-pointed in place by `UpdateStateMachineAlias`; a published
            // VERSION is the snapshot its publish took, so a changed declaration of one is
            // deployed as a new version rather than applied
            // ([`step_functions_versions_and_aliases::update`]).
            Self::StepFunctionsVersionOrAlias(kind) => {
                step_functions_versions_and_aliases::update(ctx, region, kind, resource, declared)
                    .await
            }
            // A CHANGED declaration of the api, of a resource of it, of a method, of a
            // deployment or of a stage is applied through the PATCH call API Gateway publishes
            // for that record, which is how that service changes one; a change no pointer of
            // that call can express is reported as NOT applied rather than as a success that
            // dropped the caller's change ([`apigateway_rest_api::update`]).
            Self::ApiGatewayRestApi(kind) => {
                apigateway_rest_api::update(ctx, region, kind, resource, declared).await
            }
            Self::ApplicationAutoScaling(kind) => {
                application_auto_scaling::update(ctx, region, kind, resource, declared).await
            }
            Self::AppConfigResource(kind) => {
                appconfig_resources::update(ctx, region, kind, resource, declared).await
            }
            // Every property of a hosted configuration version and of a deployment is fixed when
            // the resource is made, so a change to either is reported as NOT applied rather than
            // as a success that dropped the caller's change — which is why a deployment restating
            // one replaces the resource ([`appconfig_rollout::update`]).
            Self::AppConfigRollout(kind) => {
                appconfig_rollout::update(ctx, region, kind, resource, declared).await
            }
            // A run's description, exposure, treatment overrides and deployment parameters are
            // what `UpdateExperimentRun` takes, so a changed declaration of them is applied to the
            // run that exists in ONE call; a declaration re-pointing the application or the
            // definition names a different run, which the deployment replaces
            // ([`appconfig_experiment_run::update`]). Boxed for the reason the create arm is.
            Self::AppConfigExperimentRun => {
                Box::pin(appconfig_experiment_run::update(
                    ctx, region, resource, declared,
                ))
                .await
            }
            Self::AppSyncResource(kind) => {
                appsync_resources::update(ctx, region, kind, resource, declared).await
            }
            Self::ElasticLoadBalancing(kind) => {
                elastic_load_balancing::update(ctx, region, kind, resource, declared).await
            }
            // A certificate list is changed by the two calls Elastic Load Balancing publishes
            // for one: the declared certificates are added and the ones the declaration no
            // longer names removed ([`elbv2_listener_certificate::update`]).
            Self::ElbListenerCertificate => {
                elbv2_listener_certificate::update(ctx, region, resource, declared).await
            }
            // A revocation file takes no change at all: Elastic Load Balancing publishes no call
            // that re-points one, so every property of the type is create-only and the deployment
            // replaces the resource ([`elbv2_trust_store_revocation::update`]).
            Self::ElbTrustStoreRevocation => Ok(elbv2_trust_store_revocation::update()),
            // A domain takes its DESCRIPTION, which is the one member `UpdateDomainName`
            // carries, and a mapping takes its API, `AssociateApi` on a domain that already
            // carries one replacing the mapping ([`appsync_domain_names::update`]).
            Self::AppSyncDomainName(kind) => {
                appsync_domain_names::update(ctx, region, kind, resource, declared).await
            }
            // Each of these three is changed by the update call AppSync publishes for it, which
            // takes what that call takes and no more; a declaration restating a value the call's
            // own path binds names a different resource, which the deployment replaces
            // ([`appsync_event_and_merged_apis::update`]).
            Self::AppSyncEventOrMergedApi(kind) => {
                appsync_event_and_merged_apis::update(ctx, region, kind, resource, declared).await
            }
            // Each namespace takes its description — and a DNS namespace its SOA record —
            // which is what its own update carries; a service takes what `UpdateService`
            // carries, and an instance is re-registered under the same id, which is the one
            // call that changes its attributes ([`service_discovery::update`]).
            Self::ServiceDiscovery(kind) => {
                service_discovery::update(ctx, region, kind, resource, declared).await
            }
            // A workgroup takes what `UpdateWorkGroup` carries and a catalog what
            // `UpdateDataCatalog` carries, each addressed by the name it was created under, and
            // a prepared statement what `UpdatePreparedStatement` carries, addressed by the pair
            // that identifies it; a
            // declaration that DROPS a value neither call publishes a way to clear reports the
            // change as not applied, and so does any change to a SAVED QUERY, every property of
            // which is fixed when the query is saved ([`athena_resources::update`]).
            Self::Athena(kind) => {
                athena_resources::update(ctx, region, kind, resource, declared).await
            }
            // Each of these three is changed by the update call MediaConvert publishes for it,
            // addressed by the name it was created under and carrying what that call carries; a
            // declaration that DROPS a value the call publishes a way to clear carries that
            // value, and one restating a queue's pricing plan — which `UpdateQueue` has no
            // member for — replaces the resource rather than reaching this arm
            // ([`mediaconvert_resources::update`]).
            Self::MediaConvert(kind) => {
                mediaconvert_resources::update(ctx, region, kind, resource, declared).await
            }
            // MediaConnect publishes one update per type but two: each addresses the resource by
            // the ARN it minted and takes the members that CAN change on the resource that
            // exists, and a GATEWAY or a VPC INTERFACE — neither of which that service publishes
            // an update of — reports the change as not applied, so CloudFormation replaces it
            // ([`mediaconnect_resources::update`]).
            Self::MediaConnectResource(kind) => {
                Box::pin(mediaconnect_resources::update(
                    ctx, region, kind, resource, declared,
                ))
                .await
            }
            // MediaLive publishes one update per type, each addressing the resource by the id it
            // minted and taking the members that CAN change on the resource that exists
            // ([`medialive_resources::update`]).
            Self::MediaLive(kind) => {
                Box::pin(medialive_resources::update(
                    ctx, region, kind, resource, declared,
                ))
                .await
            }
            // No Studio type is changed in place by an arm here yet: `UpdateDomain`,
            // `UpdateUserProfile` and `UpdateSpace` are each still one of this emulator's stubs,
            // so there is no call that could apply a changed declaration to the resource that
            // exists — and the deployment reports the change as NOT APPLIED rather than as a
            // success that left the caller's change nowhere.
            Self::SageMakerStudio(_) => Ok(None),
            // Nor is any of those SageMaker AI entities changed in place by an arm here yet: each
            // type's own update is its own piece of work, so until one exists the deployment
            // reports the change as NOT APPLIED rather than as a success that left the caller's
            // change nowhere.
            Self::SageMakerAiEntity(_) => Ok(None),
            // An IMAGE of that same control plane is the one type here that IS changed in
            // place: `UpdateImage` takes the three members an image that exists can take anew,
            // and takes a property a revision no longer states away
            // ([`sagemaker_image::update`]).
            Self::SageMakerImage => sagemaker_image::update(ctx, region, resource, declared).await,
        }
    }

    /// Bring a carried-forward resource's tags back into step — see
    /// [`Provisioner::retag`](super::provisioner::Provisioner::retag).
    ///
    /// `applied_before` is the set of keys CloudFormation itself gave the resource before this
    /// deployment ([`super::tag_keys_applied_before`]), which is what an arm that reconciles a
    /// tag set may take a key away from: the keys outside it belong to whoever tagged the
    /// resource through the owning service's own API, and no deployment removes one of those.
    pub(super) async fn retag(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        resource: &StoredResource,
        declared: &Value,
        propagated: &[(String, String)],
        applied_before: &BTreeSet<String>,
    ) -> Result<(), Refusal> {
        match self {
            // A bucket's tags are Amazon S3's own `PutBucketTagging`/`DeleteBucketTagging`,
            // which is where the set a bucket must end up carrying is reconciled
            // ([`s3_bucket::retag`]) — the create's tagging call applies to the bucket it
            // creates and to no bucket that already exists.
            Self::Builtin(Provisioner::S3Bucket) => {
                s3_bucket::retag(ctx, region, resource, declared, propagated).await
            }
            // A table bucket's and a table's tags are Amazon S3 Tables' own
            // `TagResource`/`UntagResource` over the ARN each is addressed by: each create's
            // `tags` map applies to the resource that call creates and to no resource that
            // already exists — a bucket the stack ADOPTED was created by no call of that
            // service's at all — so this is where the set each is to end up carrying, the three
            // records CloudFormation keeps about a resource it manages included, is reconciled
            // ([`super::provisioner::s3_table_buckets::retag_s3tables_resource`], the one
            // reconciliation both types share, since that service tags either by its ARN).
            // The TABLE publishes no `Tags` property of its own, so the set it must carry is
            // the one CloudFormation propagates to it; the BUCKET's own declared tags are part
            // of its set.
            Self::Builtin(Provisioner::S3TablesTableBucket)
            | Self::Builtin(Provisioner::S3TablesTable) => {
                Box::pin(
                    crate::state::provisioner::s3_table_buckets::retag_s3tables_resource(
                        ctx,
                        region,
                        resource,
                        declared,
                        propagated,
                        applied_before,
                    ),
                )
                .await
            }
            Self::Builtin(provisioner) => {
                // Boxed for the reason [`Self::create`]'s arm records.
                Box::pin(provisioner.retag(ctx, region, resource, declared, propagated)).await
            }
            Self::LambdaFunction => {
                lambda_function::retag(ctx, region, resource, declared, propagated, applied_before)
                    .await
            }
            // A table's tags are DynamoDB's own `TagResource`/`UntagResource`:
            // `CreateTable`'s `Tags` member applies to the table that call creates and to no
            // table that already exists — a table the stack ADOPTED was created by no call of
            // that service's at all — so this is where the set a table is to end up carrying
            // is reconciled ([`dynamodb_table::retag`]).
            Self::DynamodbTable => {
                dynamodb_table::retag(ctx, region, resource, declared, propagated).await
            }
            // A global table states its tag set per REPLICA, and the one this stack's
            // resource carries is the table in its own Region: that replica's declaration is
            // the tag set reconciled, by the same call pair.
            Self::DynamodbGlobalTable => {
                let local = dynamodb_table::global_table::local_replica(declared, region);
                dynamodb_table::retag(ctx, region, resource, &local, propagated).await
            }
            // Neither a layer version nor a policy statement is taggable, and neither is an
            // inline policy, so nothing is asked about their tags; the tags of a mapping that
            // already exists are reconciled by no arm here yet ([`Provisioner::retag`]'s own
            // default).
            // Neither an alias nor a published version is taggable either: Lambda's tagging
            // calls address functions, so nothing is asked about their tags.
            // An asynchronous-invocation configuration is not taggable either: Lambda's
            // tagging calls address functions, so nothing is asked about its tags.
            Self::IamPolicy(_)
            | Self::LambdaAlias
            | Self::LambdaEventInvokeConfig
            | Self::LambdaEventSourceMapping
            | Self::LambdaLayerVersion
            | Self::LambdaPermission
            | Self::LambdaResourceGrant(_)
            | Self::LambdaUrl
            | Self::LambdaVersion => Ok(()),
            // The tags of a signing profile and of a code signing configuration that already
            // exist are reconciled by no arm here yet ([`Provisioner::retag`]'s own default), so
            // nothing is asked about them.
            Self::CodeSigning(_) => Ok(()),
            // Neither a log stream nor a metric filter is taggable at all — and CloudWatch
            // Logs tags no resource policy — while the tags of a log GROUP that already exists
            // are reconciled through that service's own `TagResource` and `UntagResource`
            // ([`logs_resources::retag`]): the create's `tags` map applies to the group it
            // created and to no group that already exists. The tags of an authorizer that
            // already exists are reconciled by no arm here yet ([`Provisioner::retag`]'s own
            // default), so nothing is asked about them.
            Self::LogsResource(kind) => {
                // Boxed for the reason [`Self::create`]'s arm records: this `match` carries an
                // arm per resource type, so its future is as large as its largest arm's.
                Box::pin(logs_resources::retag(
                    ctx,
                    region,
                    kind,
                    resource,
                    declared,
                    propagated,
                    applied_before,
                ))
                .await
            }
            Self::IotAuthorizer => Ok(()),
            // The tags of a patch baseline that already exists are reconciled by no arm here
            // yet ([`Provisioner::retag`]'s own default), so nothing is asked about them.
            Self::SsmPatchBaseline => Ok(()),
            // The tags of a file system and of an access point that already exist ARE
            // reconciled: each create's tag list applies to the resource it created and to no
            // resource that already exists, and no call that changes one of them carries a tag
            // — so the set one is to end up carrying is reconciled through that service's own
            // `TagResource` and `UntagResource` ([`efs_resources::retag`]).
            Self::EfsResource(kind) => {
                efs_resources::retag(ctx, region, kind, resource, declared, propagated).await
            }
            // The tags of an S3 Files file system and of an access point that already exist
            // are reconciled the same way, through that service's own `TagResource` and
            // `UntagResource`; a mount target and a file system policy are not taggable at all
            // ([`s3files_resources::retag`]).
            Self::S3FilesResource(kind) => {
                s3files_resources::retag(ctx, region, kind, resource, declared, propagated).await
            }
            // Neither identity-store type is taggable at all: neither publishes a tag property
            // and that API publishes no tagging call, so nothing is asked about their tags.
            Self::IdentityStoreResource(_) => Ok(()),
            // The tags of an access point that already exists ARE reconciled: the create's
            // `Tags` list applies to the point that call created and to no point that already
            // exists, and no other call of that service about one carries a tag — so the set it
            // is to end up carrying is reconciled through that service's own `TagResource` and
            // `UntagResource` on the point's ARN ([`s3_access_point::retag`]).
            Self::S3AccessPoint => {
                s3_access_point::retag(ctx, region, resource, declared, propagated, applied_before)
                    .await
            }
            // The tags of a Storage Lens group and of the Access Grants resources that already
            // exist are reconciled by no arm here yet, and a Multi-Region Access Point and the
            // policy on one are not taggable at all, so nothing is asked about any of them.
            Self::S3ControlResource(_) => Ok(()),
            // The tags of a provisioning template and of a role alias that already exist are
            // reconciled by no arm here yet either, so nothing is asked about them.
            Self::IotProvisioningResource(_) => Ok(()),
            // The tags of a stream and of an OTA update that already exist are reconciled by no
            // arm here yet ([`Provisioner::retag`]'s own default), so nothing is asked about
            // them.
            Self::IotOtaResource(_) => Ok(()),
            // The tags of a topic rule that already exists are reconciled by its own update,
            // which re-applies the declaration's whole tag set through `TagResource`
            // ([`iot_topic_rule::update`]), so nothing is asked about them here.
            Self::IotTopicRule => Ok(()),
            // A THING is not taggable at all: the type publishes no `Tags` property and AWS
            // IoT's tagging calls address no thing, so nothing is asked about its tags.
            Self::IotThing => Ok(()),
            // The tags of an app monitor that already exists are reconciled by no arm here
            // yet ([`Provisioner::retag`]'s own default): its create's tag map applies to the
            // monitor that call creates, and `UpdateAppMonitor` carries no tag at all, so
            // nothing is asked about them.
            Self::RumAppMonitor => Ok(()),
            // An origin access control is not taggable at all, and the tags of a distribution
            // that already exists are reconciled by no arm here yet
            // ([`Provisioner::retag`]'s own default), so nothing is asked about them.
            Self::CloudFrontResource(_) => Ok(()),
            // A task-definition revision's tags are Amazon ECS's own
            // `TagResource`/`UntagResource` on its ARN: `RegisterTaskDefinition`'s `tags` list
            // applies to the revision that call registers and to no revision that already
            // exists, so this is where the set a revision is to end up carrying is reconciled
            // ([`ecs_task_definition::retag`]).
            Self::EcsTaskDefinition => {
                ecs_task_definition::retag(ctx, region, resource, declared, propagated).await
            }
            // The tags of an Amazon EC2 resource that already exists are that service's own
            // `CreateTags` and `DeleteTags`: a create's tagging call applies to the resource it
            // created and to no resource that already exists, and no call that changes one of
            // these resources carries a tag — so this is where the set one is to end up
            // carrying is reconciled ([`ec2_vpc_network::retag`], [`ec2_instance::retag`]).
            Self::Ec2VpcNetwork(kind) => {
                ec2_vpc_network::retag(ctx, region, kind, resource, declared, propagated).await
            }
            // The tags of a flow log that already exists are reconciled through those same two
            // calls ([`ec2_flow_log::retag`]).
            Self::Ec2FlowLog => {
                ec2_flow_log::retag(ctx, region, resource, declared, propagated).await
            }
            // The tags of an IPAM, a scope and a pool that already exist are reconciled
            // through those same two calls ([`ec2_ipam::retag`]).
            Self::Ec2Ipam(_) => {
                ec2_ipam::retag(ctx, region, resource, declared, propagated).await
            }
            // The tags of a transit gateway and of a route table that already exist are
            // reconciled through those same two calls; an ATTACHMENT's travel with its own
            // create, so nothing is asked about them ([`ec2_transit_gateway::retag`]).
            // Neither routing binding is a taggable resource — neither type publishes a
            // `Tags` property and neither binding is one `CreateTags` addresses — so nothing
            // is asked about them.
            // A static route is not a taggable resource either, for the same two reasons, so
            // nothing is asked about its tags.
            Self::Ec2TransitGatewayRouting(_) | Self::Ec2TransitGatewayRoute => Ok(()),
            Self::Ec2TransitGateway(kind) => {
                ec2_transit_gateway::retag(ctx, region, kind, resource, declared, propagated)
                    .await
            }
            // The tags of a DHCP options set, a network ACL, a customer gateway and a prefix
            // list that already exist are reconciled through those same two calls; neither
            // association nor an ACL entry is taggable at all
            // ([`ec2_network_plumbing::retag`]).
            Self::Ec2NetworkPlumbing(kind) => {
                ec2_network_plumbing::retag(ctx, region, kind, resource, declared, propagated)
                    .await
            }
            // The tags of a VPN connection that already exists are reconciled through those same
            // two calls ([`ec2_vpn_connection::retag`]).
            Self::Ec2VpnConnection => {
                ec2_vpn_connection::retag(ctx, region, resource, declared, propagated).await
            }
            Self::Ec2Instance => {
                ec2_instance::retag(ctx, region, resource, declared, propagated).await
            }
            // A Spot Fleet request is not taggable by CloudFormation at all: the type publishes
            // no `Tags` property, so nothing is asked about its tags.
            Self::Ec2SpotFleet => Ok(()),
            // A pool's tags are replaced by its own update call, which carries the
            // declaration's whole configuration, so nothing is asked about them here.
            Self::CognitoIdentityPool(_) => Ok(()),
            // A user pool's tags are replaced by its own update call, which carries the
            // declaration's whole tag map, and neither an app client nor an identity provider
            // is taggable — so nothing is asked about any of them here.
            Self::CognitoUserPool(_) => Ok(()),
            // A nested stack's own tags are the ones its `UpdateStack` carries, over the
            // template it already has: the set it must end up with is reconciled here, since
            // a deployment can state the stack's tags differently with no declaration
            // changing at all ([`nested_stack::retag`]). Boxed for the reason
            // [`Self::create`]'s arm records.
            Self::NestedStack => {
                Box::pin(nested_stack::retag(ctx, region, resource, declared, propagated))
                    .await
            }
            // The tags of a state machine that already exists are reconciled by
            // no arm here yet ([`Provisioner::retag`]'s own default), so nothing is asked about
            // them.
            // A rotation schedule is not taggable at all, so nothing is asked about its tags.
            Self::SecretsManagerRotationSchedule => Ok(()),
            // A pull through cache rule is not taggable at all, so nothing is asked about its
            // tags.
            Self::EcrPullThroughCacheRule => Ok(()),
            // A resource policy is not taggable either, so nothing is asked about its tags.
            Self::SecretsManagerResourcePolicy => Ok(()),
            // The tags of a SECRET that already exists ARE reconciled: `CreateSecret`'s own
            // `Tags` list applies to the secret that call creates and to no secret that already
            // exists, and `UpdateSecret` carries no tag at all — so the set a secret is to end up
            // carrying is reconciled through that service's own `TagResource` and
            // `UntagResource`, against the id it is addressed by
            // ([`secretsmanager_secret::retag`]).
            Self::SecretsManagerSecret => {
                secretsmanager_secret::retag(
                    ctx,
                    region,
                    resource,
                    declared,
                    propagated,
                    applied_before,
                )
                .await
            }
            Self::StepFunctionsStateMachine => Ok(()),
            // An attachment is not taggable at all: no call that writes a secret's value carries
            // a tag, so nothing is asked about its tags.
            Self::SecretsManagerSecretTargetAttachment => Ok(()),
            // Neither a published version nor an alias is taggable at all, so nothing is asked
            // about their tags.
            Self::StepFunctionsVersionOrAlias(_) => Ok(()),
            // Nor are the tags of an api or a stage that already exists ([`Provisioner::retag`]'s
            // own default), so nothing is asked about those either.
            Self::ApiGatewayRestApi(_) => Ok(()),
            // The tags of a scalable TARGET that already exists ARE reconciled:
            // `RegisterScalableTarget`'s `Tags` member applies to the target that call creates
            // and to no target that already exists ("to tag an existing scalable target, use the
            // TagResource operation"), so the set a target is to end up carrying is reconciled
            // through that service's own `TagResource` and `UntagResource`, against the ARN it
            // addresses a target by ([`application_auto_scaling::retag`]). A scaling POLICY is
            // not taggable, so nothing is asked about its tags.
            Self::ApplicationAutoScaling(kind) => {
                application_auto_scaling::retag(
                    ctx,
                    region,
                    kind,
                    resource,
                    declared,
                    propagated,
                    applied_before,
                )
                .await
            }
            // The tags of an AppConfig resource that already exists ARE reconciled: every `Tags`
            // member that service takes is on a CREATE, and no call that CHANGES one of these
            // resources carries a tag at all — so the set each is to end up carrying is
            // reconciled through AppConfig's own `TagResource` and `UntagResource`, against the
            // ARN that service addresses the resource by ([`appconfig_resources::retag`]).
            Self::AppConfigResource(kind) => {
                appconfig_resources::retag(
                    ctx,
                    region,
                    kind,
                    resource,
                    declared,
                    propagated,
                    applied_before,
                )
                .await
            }
            // A hosted configuration version is not taggable — AppConfig publishes no call that
            // carries a tag to one — while a DEPLOYMENT is, and its tags are reconciled through
            // that same pair, against the ARN of the rollout
            // ([`appconfig_rollout::retag`]).
            Self::AppConfigRollout(kind) => {
                appconfig_rollout::retag(
                    ctx,
                    region,
                    kind,
                    resource,
                    declared,
                    propagated,
                    applied_before,
                )
                .await
            }
            // The tags of an experiment RUN that already exists ARE reconciled:
            // `StartExperimentRun$Tags` applies to the run that call starts and no call on an
            // existing run carries a tag at all — so the set it is to end up carrying is
            // reconciled through AppConfig's own `TagResource` and `UntagResource`, against the
            // ARN that service addresses the run by ([`appconfig_experiment_run::retag`]). Boxed
            // for the reason the create arm is.
            Self::AppConfigExperimentRun => {
                Box::pin(appconfig_experiment_run::retag(
                    ctx,
                    region,
                    resource,
                    declared,
                    propagated,
                    applied_before,
                ))
                .await
            }
            // The tags of a GraphQL API that already exists ARE reconciled: `CreateGraphqlApi`'s
            // tag map applies to the API that call creates and to no API that already exists,
            // and `UpdateGraphqlApi` carries no tags at all — so the set the API is to end up
            // carrying is reconciled through that service's own `TagResource` and
            // `UntagResource` ([`appsync_resources::retag`]). No child of an API is taggable at
            // all, so nothing is asked about one.
            Self::AppSyncResource(kind) => {
                appsync_resources::retag(
                    ctx,
                    region,
                    kind,
                    resource,
                    declared,
                    propagated,
                    applied_before,
                )
                .await
            }
            // The tags of a load balancer, a target group, a listener or a rule that already
            // exists are reconciled by no arm here yet ([`Provisioner::retag`]'s own default),
            // so nothing is asked about them.
            Self::ElasticLoadBalancing(_) => Ok(()),
            // A certificate attachment is not taggable at all: neither call that acts on a
            // certificate list carries a tag, so nothing is asked about its tags.
            Self::ElbListenerCertificate => Ok(()),
            // Nor is a revocation file: neither call that acts on one carries a tag, so nothing
            // is asked about its tags.
            Self::ElbTrustStoreRevocation => Ok(()),
            // Nor are the tags of a custom domain that already exists; a mapping is not
            // taggable at all.
            Self::AppSyncDomainName(_) => Ok(()),
            // The tags of an Event API or a channel namespace that already exists ARE
            // reconciled: each create's tag map applies to the resource it created and to no
            // resource that already exists, and neither `UpdateApi` nor
            // `UpdateChannelNamespace` carries a tag at all — so the set one is to end up
            // carrying is reconciled through that service's own `TagResource` and
            // `UntagResource`, against the ARN AppSync issued for it
            // ([`appsync_event_and_merged_apis::retag`]). An association is not taggable at all,
            // so nothing is asked about one.
            Self::AppSyncEventOrMergedApi(kind) => {
                appsync_event_and_merged_apis::retag(
                    ctx,
                    region,
                    kind,
                    resource,
                    declared,
                    propagated,
                    applied_before,
                )
                .await
            }
            // The tags of a namespace or a service that already exists are reconciled by no arm
            // here yet ([`Provisioner::retag`]'s own default), and an instance is not taggable
            // at all, so nothing is asked about them.
            Self::ServiceDiscovery(_) => Ok(()),
            // The tags of a workgroup or a data catalog that already exists are reconciled by
            // no arm here yet ([`Provisioner::retag`]'s own default), and neither a saved query
            // nor a prepared statement is taggable at all, so nothing is asked about them.
            Self::Athena(_) => Ok(()),
            // The tags of a MediaConvert queue, job template or preset that already exists are
            // reconciled by no arm here yet ([`Provisioner::retag`]'s own default), so nothing
            // is asked about them.
            Self::MediaConvert(_) => Ok(()),
            // The tag map a MediaConnect router create takes applies to the resource that call
            // creates and to no resource that already exists, so a carried-forward resource's tags
            // are reconciled through that service's own GLOBAL tagging calls — the three router
            // resources those calls address ([`mediaconnect_resources::retag`]). No type of the
            // FLOW family publishes a tag property at all, and that service publishes no call that
            // changes a registered source endpoint's tags.
            Self::MediaConnectResource(kind) => {
                Box::pin(mediaconnect_resources::retag(
                    ctx,
                    region,
                    kind,
                    resource,
                    declared,
                    propagated,
                    applied_before,
                ))
                .await
            }
            // The tag map each MediaLive create takes applies to the resource that call creates
            // and to no resource that already exists, exactly as the MediaConvert arm above
            // records: the set a resource a stack created carries is the declared one, and a
            // later deployment that restates it changes nothing about the resource.
            Self::MediaLive(_) => Ok(()),
            // The tags of a Studio domain, user profile or space that already exists are
            // reconciled by no arm here yet — each create's tag list applies to the resource it
            // created, and that service's `AddTags`/`DeleteTags` are not asked here — so nothing
            // is asked about them.
            Self::SageMakerStudio(_) => Ok(()),
            // The tags of one of those SageMaker AI entities are in the same position: each
            // create's tag list applies to the resource that call created, and that service's
            // `AddTags`/`DeleteTags` are not asked here, so nothing is asked about them.
            Self::SageMakerAiEntity(_) => Ok(()),
            // And so are a custom image's: `CreateImage`'s tag list applies to the image that
            // call creates, and that service's `AddTags`/`DeleteTags` are not asked here.
            Self::SageMakerImage => Ok(()),
            // An alias and an IP access control group that already exist are reconciled through
            // Amazon WorkSpaces' own `CreateTags`/`DeleteTags`, which address either by the
            // identifier that service minted ([`workspaces_resources::retag`]).
            Self::WorkSpacesResource(kind) => {
                workspaces_resources::retag(
                    ctx,
                    region,
                    kind,
                    resource,
                    declared,
                    propagated,
                    applied_before,
                )
                .await
            }
        }
    }

    /// Delete one resource from the service that owns it — see
    /// [`Provisioner::delete`](super::provisioner::Provisioner::delete).
    pub(super) async fn delete(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        resource: &StoredResource,
        final_snapshot: Option<&str>,
    ) -> Result<(), Refusal> {
        match self {
            Self::Builtin(provisioner) => {
                // Boxed for the reason [`Self::create`]'s arm records.
                Box::pin(provisioner.delete(ctx, region, resource, final_snapshot)).await
            }
            // DynamoDB's `DeleteTable` takes no snapshot of a table on the way out: there
            // is no such call (a backup is `CreateBackup`, a call of its own), so a
            // `Snapshot` deletion policy on this type deletes the table with no snapshot
            // invented for it.
            Self::DynamodbTable => dynamodb_table::delete(ctx, region, resource).await,
            // A global table is deleted the way it was created, in reverse: its replicas
            // first, then the table in the stack's own Region
            // ([`dynamodb_table::global_table::delete`]). DynamoDB takes no snapshot of
            // either on the way out, for the reason above.
            Self::DynamodbGlobalTable => {
                dynamodb_table::global_table::delete(ctx, region, resource).await
            }
            // Lambda's `DeleteFunction` takes no snapshot of a function on the way out:
            // there is no such call, so a `Snapshot` deletion policy on this type deletes
            // the function with no snapshot invented for it.
            // IAM takes no snapshot of an embedded policy on the way out: there is no such
            // call, so a `Snapshot` deletion policy on this type deletes it with no snapshot
            // invented for it.
            Self::IamPolicy(kind) => iam_policy::delete(ctx, region, kind, resource).await,
            // Lambda takes no snapshot of a mapping on the way out either: there is no such
            // call, so a `Snapshot` deletion policy on this type deletes the mapping with no
            // snapshot invented for it.
            // Lambda takes no snapshot of an alias or of a published version on the way out
            // either: there is no such call, so a `Snapshot` deletion policy on either type
            // deletes the resource with no snapshot invented for it.
            Self::LambdaAlias => lambda_alias::delete(ctx, region, resource).await,
            Self::LambdaVersion => lambda_version::delete(ctx, region, resource).await,
            Self::LambdaEventSourceMapping => {
                lambda_event_source_mapping::delete(ctx, region, resource).await
            }
            // Lambda takes no snapshot of an asynchronous-invocation configuration on the way
            // out either: there is no such call, so a `Snapshot` deletion policy on this type
            // takes the configuration off with no snapshot invented for it.
            Self::LambdaEventInvokeConfig => {
                lambda_event_invoke_config::delete(ctx, region, resource).await
            }
            Self::LambdaFunction => lambda_function::delete(ctx, region, resource).await,
            // `DeleteLayerVersion` takes no snapshot of a version on the way out either.
            Self::LambdaLayerVersion => {
                lambda_layer_version::delete(ctx, region, resource).await
            }
            Self::LambdaPermission => lambda_permission::delete(ctx, region, resource).await,
            // Lambda takes no snapshot of a function URL, of a layer version's statement or of
            // a resource-based policy on the way out either: there is no such call, so a
            // `Snapshot` deletion policy on any of them takes the resource away with no
            // snapshot invented for it.
            Self::LambdaUrl => lambda_url::delete(ctx, region, resource).await,
            Self::LambdaResourceGrant(kind) => {
                lambda_resource_grants::delete(ctx, region, kind, resource).await
            }
            // Neither AWS Signer nor AWS Lambda takes a snapshot of one of these on the way out:
            // there is no such call, so a `Snapshot` deletion policy on either type takes the
            // resource away with no snapshot invented for it.
            Self::CodeSigning(kind) => code_signing::delete(ctx, region, kind, resource).await,
            // Neither CloudWatch Logs nor AWS IoT takes a snapshot of one of these on the way
            // out: there is no such call for a log group, a stream, a metric filter or an
            // authorizer, so a `Snapshot` deletion policy on one of them deletes the resource
            // with no snapshot invented for it.
            Self::LogsResource(kind) => {
                logs_resources::delete(ctx, region, kind, resource).await
            }
            Self::IotAuthorizer => iot_authorizer::delete(ctx, region, resource).await,
            // Systems Manager takes no snapshot of a patch baseline on the way out either:
            // there is no such call, so a `Snapshot` deletion policy on this type deletes the
            // baseline — and the registrations that hold it — with no snapshot invented for
            // it ([`ssm_patch_baseline::delete`]).
            Self::SsmPatchBaseline => ssm_patch_baseline::delete(ctx, region, resource).await,
            // Amazon EFS takes no snapshot of a file system, an access point or a mount target
            // on the way out: there is no such call, so a `Snapshot` deletion policy on one of
            // them deletes the resource with no snapshot invented for it
            // ([`efs_resources::delete`]).
            Self::EfsResource(kind) => {
                efs_resources::delete(ctx, region, kind, resource).await
            }
            // S3 Files takes no snapshot of any of its four resources on the way out either:
            // there is no such call, so a `Snapshot` deletion policy on one of them deletes
            // the resource — or, for a file system policy, takes the document off the file
            // system — with no snapshot invented for it ([`s3files_resources::delete`]).
            Self::S3FilesResource(kind) => {
                s3files_resources::delete(ctx, region, kind, resource).await
            }
            // The identity store takes no snapshot of a group or a membership on the way out:
            // there is no such call, so a `Snapshot` deletion policy on either deletes the
            // resource with no snapshot invented for it ([`identitystore_resources::delete`]).
            Self::IdentityStoreResource(kind) => {
                identitystore_resources::delete(ctx, region, kind, resource).await
            }
            // Amazon S3 Control takes no snapshot of an access point on the way out: there is
            // no such call, so a `Snapshot` deletion policy on this type takes the point off
            // with no snapshot invented for it.
            Self::S3AccessPoint => s3_access_point::delete(ctx, region, resource).await,
            // Amazon S3 Control takes no snapshot of any of these on the way out either: there
            // is no such call, so a `Snapshot` deletion policy on one of them deletes the
            // resource with no snapshot invented for it ([`s3control_resources::delete`]).
            Self::S3ControlResource(kind) => {
                s3control_resources::delete(ctx, region, kind, resource).await
            }
            // Nor of a provisioning template or a role alias, for the same reason.
            Self::IotProvisioningResource(kind) => {
                iot_provisioning_resources::delete(ctx, region, kind, resource).await
            }
            // Nor of a stream or an OTA update, for the same reason
            // ([`iot_ota_resources::delete`]).
            Self::IotOtaResource(kind) => {
                iot_ota_resources::delete(ctx, region, kind, resource).await
            }
            // AWS IoT takes no snapshot of a topic rule on the way out either.
            Self::IotTopicRule => iot_topic_rule::delete(ctx, region, resource).await,
            // AWS IoT takes no snapshot of a thing on the way out: there is no such call, so a
            // `Snapshot` deletion policy on this type deletes the thing with no snapshot
            // invented for it — and a refusal of that delete fails the resource
            // ([`iot_thing::delete`]).
            Self::IotThing => iot_thing::delete(ctx, region, resource).await,
            // CloudWatch RUM takes no snapshot of an app monitor on the way out either: there
            // is no such call, so a `Snapshot` deletion policy on this type deletes the
            // monitor with no snapshot invented for it, and a refusal of that delete fails the
            // resource ([`rum_app_monitor::delete`]).
            Self::RumAppMonitor => rum_app_monitor::delete(ctx, region, resource).await,
            // Amazon WorkSpaces takes no snapshot of an alias or an IP access control group on
            // the way out: there is no such call, so a `Snapshot` deletion policy on either type
            // deletes the resource with no snapshot invented for it.
            Self::WorkSpacesResource(kind) => {
                workspaces_resources::delete(ctx, region, kind, resource).await
            }
            // CloudFront takes no snapshot of a distribution or an origin access control on
            // the way out: there is no such call, so a `Snapshot` deletion policy on either
            // deletes the resource with no snapshot invented for it. A distribution is
            // DISABLED on the way out, which is what that service requires before it will
            // take one away ([`cloudfront_resources::delete`]).
            Self::CloudFrontResource(kind) => {
                // Boxed for the reason [`Self::create`]'s arm records.
                Box::pin(cloudfront_resources::delete(ctx, region, kind, resource)).await
            }
            // Amazon ECS takes no snapshot of a task-definition revision on the way out:
            // there is no such call, so a `Snapshot` deletion policy on one deregisters the
            // revision with no snapshot invented for it.
            Self::EcsTaskDefinition => ecs_task_definition::delete(ctx, region, resource).await,
            // Amazon EC2 takes no snapshot of any of these on the way out: there is no such
            // call for a route table, an association, an endpoint, a gateway, an attachment
            // or an address, so a `Snapshot` deletion policy on one of them deletes the
            // resource with no snapshot invented for it.
            Self::Ec2VpcNetwork(kind) => {
                ec2_vpc_network::delete(ctx, region, kind, resource).await
            }
            // Nor of a FLOW LOG: there is no snapshot call for one, so a `Snapshot` deletion
            // policy on one deletes the flow log with no snapshot invented for it
            // ([`ec2_flow_log::delete`]).
            Self::Ec2FlowLog => ec2_flow_log::delete(ctx, region, resource).await,
            // Nor of an IPAM, a scope or a pool: there is no such call for one, so a
            // `Snapshot` deletion policy on one of them deletes the resource with no snapshot
            // invented for it ([`ec2_ipam::delete`]).
            Self::Ec2Ipam(kind) => ec2_ipam::delete(ctx, region, kind, resource).await,
            Self::Ec2TransitGateway(kind) => {
                ec2_transit_gateway::delete(ctx, region, kind, resource).await
            }
            // A routing binding is unbound by the call that undoes the one that made it,
            // addressed by the pair it binds ([`ec2_transit_gateway_routing::delete`]).
            Self::Ec2TransitGatewayRouting(kind) => {
                ec2_transit_gateway_routing::delete(ctx, region, kind, resource).await
            }
            // A static route is taken out of its table by `DeleteTransitGatewayRoute`,
            // addressed by the pair that names it; Amazon EC2 takes no snapshot of one on the
            // way out either ([`ec2_transit_gateway_route::delete`]).
            Self::Ec2TransitGatewayRoute => {
                ec2_transit_gateway_route::delete(ctx, region, resource).await
            }
            Self::Ec2NetworkPlumbing(kind) => {
                ec2_network_plumbing::delete(ctx, region, kind, resource).await
            }
            // Nor of a VPN CONNECTION: there is no snapshot call for one, so a `Snapshot`
            // deletion policy on one deletes the connection with no snapshot invented for it
            // ([`ec2_vpn_connection::delete`]).
            Self::Ec2VpnConnection => ec2_vpn_connection::delete(ctx, region, resource).await,
            // Nor of an INSTANCE: `CreateImage` and `CreateSnapshot` are calls of their own
            // that this teardown does not make, so a `Snapshot` deletion policy on one
            // terminates the instance with no image or snapshot invented for it.
            Self::Ec2Instance => ec2_instance::delete(ctx, region, resource).await,
            // Nor of a SPOT FLEET: the cancellation takes the fleet's capacity down with it and
            // there is no snapshot call for a fleet, so a `Snapshot` deletion policy on one
            // cancels the request with no snapshot invented for it
            // ([`ec2_spot_fleet::delete`]).
            Self::Ec2SpotFleet => ec2_spot_fleet::delete(ctx, region, resource).await,
            // Amazon Cognito Identity takes no snapshot of a pool on the way out: there is no
            // such call, so a `Snapshot` deletion policy on any of these types deletes the
            // resource with no snapshot invented for it.
            Self::CognitoIdentityPool(kind) => {
                cognito_identity_pool::delete(ctx, region, kind, resource).await
            }
            // Amazon Cognito user pools takes no snapshot of a pool, an app client or an
            // identity provider on the way out: there is no such call, so a `Snapshot`
            // deletion policy on one of them deletes the resource with no snapshot invented
            // for it.
            Self::CognitoUserPool(kind) => {
                cognito_user_pool::delete(ctx, region, kind, resource).await
            }
            // CloudFormation takes no snapshot of a stack on the way out: there is no such
            // call, so a `Snapshot` deletion policy on this type deletes the nested stack —
            // and each resource of it under ITS own deletion policies — with no snapshot
            // invented for it. Boxed for the reason [`Self::create`]'s arm records.
            Self::NestedStack => Box::pin(nested_stack::delete(ctx, region, resource)).await,
            // Secrets Manager takes no snapshot of a rotation configuration on the way out:
            // there is no such call, so a `Snapshot` deletion policy on this type turns the
            // rotation off with no snapshot invented for it.
            Self::SecretsManagerRotationSchedule => {
                secretsmanager_rotation_schedule::delete(ctx, region, resource).await
            }
            // Amazon ECR takes no snapshot of a pull through cache rule on the way out: there
            // is no such call, so a `Snapshot` deletion policy on this type takes the rule off
            // with no snapshot invented for it.
            Self::EcrPullThroughCacheRule => {
                ecr_pull_through_cache_rule::delete(ctx, region, resource).await
            }
            // Nor of a resource policy: there is no such call, so a `Snapshot` deletion
            // policy on this type takes the document off with no snapshot invented for it.
            Self::SecretsManagerResourcePolicy => {
                secretsmanager_resource_policy::delete(ctx, region, resource).await
            }
            // Secrets Manager takes no snapshot of a secret on the way out: there is no such
            // call, so a `Snapshot` deletion policy on this type deletes the secret with no
            // snapshot invented for it.
            Self::SecretsManagerSecret => {
                secretsmanager_secret::delete(ctx, region, resource).await
            }
            // Secrets Manager takes no snapshot of an attachment on the way out: there is no
            // such call, so a `Snapshot` deletion policy on one removes the details it wrote
            // with no snapshot invented for it.
            Self::SecretsManagerSecretTargetAttachment => {
                secretsmanager_secret_target_attachment::delete(ctx, region, resource).await
            }
            // Step Functions takes no snapshot of a state machine on the way out: there is no
            // such call, so a `Snapshot` deletion policy on this type deletes the machine with
            // no snapshot invented for it.
            Self::StepFunctionsStateMachine => {
                step_functions_state_machine::delete(ctx, region, resource).await
            }
            // Step Functions takes no snapshot of a version or an alias on the way out either:
            // there is no such call, so a `Snapshot` deletion policy on one of these types
            // deletes the resource with no snapshot invented for it.
            Self::StepFunctionsVersionOrAlias(kind) => {
                step_functions_versions_and_aliases::delete(ctx, region, kind, resource).await
            }
            // API Gateway takes no snapshot of an api, a resource, a method, a deployment or a
            // stage on the way out: there is no such call, so a `Snapshot` deletion policy on
            // one of them deletes the resource with no snapshot invented for it.
            Self::ApiGatewayRestApi(kind) => {
                apigateway_rest_api::delete(ctx, region, kind, resource).await
            }
            // Application Auto Scaling takes no snapshot of a target or a policy on the way
            // out: there is no such call, so a `Snapshot` deletion policy on one of them
            // deletes the resource with no snapshot invented for it.
            Self::ApplicationAutoScaling(kind) => {
                application_auto_scaling::delete(ctx, region, kind, resource).await
            }
            // AppConfig takes no snapshot of an application, an environment, a profile or a
            // strategy on the way out: there is no such call, so a `Snapshot` deletion policy
            // on one of them deletes the resource with no snapshot invented for it.
            Self::AppConfigResource(kind) => {
                appconfig_resources::delete(ctx, region, kind, resource).await
            }
            // AppConfig takes no snapshot of a hosted configuration version or of a deployment on
            // the way out either: there is no such call, so a `Snapshot` deletion policy on one of
            // them removes the resource with no snapshot invented for it
            // ([`appconfig_rollout::delete`]).
            Self::AppConfigRollout(kind) => {
                appconfig_rollout::delete(ctx, region, kind, resource).await
            }
            // Nor of an experiment run: AppConfig publishes no call that deletes one at all, so a
            // `Snapshot` deletion policy on one stops the run with no snapshot invented for it
            // ([`appconfig_experiment_run::delete`]). Boxed for the reason the create arm is.
            Self::AppConfigExperimentRun => {
                Box::pin(appconfig_experiment_run::delete(ctx, region, resource)).await
            }
            // AppSync takes no snapshot of an API or of anything under one on the way out:
            // there is no such call, so a `Snapshot` deletion policy on one of them deletes the
            // resource with no snapshot invented for it.
            Self::AppSyncResource(kind) => {
                appsync_resources::delete(ctx, region, kind, resource).await
            }
            // Elastic Load Balancing takes no snapshot of a load balancer, a target group, a
            // listener or a rule on the way out: there is no such call, so a `Snapshot`
            // deletion policy on one of them deletes the resource with no snapshot invented
            // for it.
            Self::ElasticLoadBalancing(kind) => {
                elastic_load_balancing::delete(ctx, region, kind, resource).await
            }
            // Nor of a certificate attachment: there is no such call, so a `Snapshot` deletion
            // policy on one removes it with no snapshot invented for it.
            Self::ElbListenerCertificate => {
                elbv2_listener_certificate::delete(ctx, region, resource).await
            }
            // Nor of a revocation file: there is no such call, so a `Snapshot` deletion policy on
            // one removes it with no snapshot invented for it.
            Self::ElbTrustStoreRevocation => {
                elbv2_trust_store_revocation::delete(ctx, region, resource).await
            }
            // AppSync takes no snapshot of a custom domain or of a mapping on the way out:
            // there is no such call, so a `Snapshot` deletion policy on either type deletes
            // the resource with no snapshot invented for it.
            Self::AppSyncDomainName(kind) => {
                appsync_domain_names::delete(ctx, region, kind, resource).await
            }
            // AppSync takes no snapshot of an Event API, a channel namespace or an association
            // on the way out: there is no such call, so a `Snapshot` deletion policy on one of
            // them deletes the resource with no snapshot invented for it.
            Self::AppSyncEventOrMergedApi(kind) => {
                appsync_event_and_merged_apis::delete(ctx, region, kind, resource).await
            }
            // Cloud Map takes no snapshot of a namespace, a service or an instance on the way
            // out: there is no such call, so a `Snapshot` deletion policy on one of them deletes
            // the resource with no snapshot invented for it.
            Self::ServiceDiscovery(kind) => {
                service_discovery::delete(ctx, region, kind, resource).await
            }
            // Athena takes no snapshot of a workgroup, a data catalog or a saved query on the
            // way out: there is no such call, so a `Snapshot` deletion policy on one of them
            // deletes the resource with no snapshot invented for it.
            Self::Athena(kind) => athena_resources::delete(ctx, region, kind, resource).await,
            // MediaConvert takes no snapshot of a queue, a job template or a preset on the way
            // out: there is no such call, so a `Snapshot` deletion policy on one of them deletes
            // the resource with no snapshot invented for it.
            Self::MediaConvert(kind) => {
                mediaconvert_resources::delete(ctx, region, kind, resource).await
            }
            // MediaConnect takes no snapshot of a flow, a gateway, a router resource or anything
            // attached to a flow on the way out: there is no such call, so a `Snapshot` deletion
            // policy on one of them deletes the resource with no snapshot invented for it
            // ([`mediaconnect_resources::delete`]).
            Self::MediaConnectResource(kind) => {
                Box::pin(mediaconnect_resources::delete(ctx, region, kind, resource)).await
            }
            // MediaLive takes no snapshot of any of the eleven resources on the way out either:
            // there is no such call, so a `Snapshot` deletion policy on one of them deletes the
            // resource with no snapshot invented for it ([`medialive_resources::delete`]).
            Self::MediaLive(kind) => {
                Box::pin(medialive_resources::delete(ctx, region, kind, resource)).await
            }
            // SageMaker takes no snapshot of a Studio domain, a user profile or a space on the
            // way out: there is no such call, so a `Snapshot` deletion policy on one of them
            // deletes the resource with no snapshot invented for it
            // ([`sagemaker_studio::delete`]).
            Self::SageMakerStudio(kind) => {
                sagemaker_studio::delete(ctx, region, kind, resource).await
            }
            // SageMaker takes no snapshot of one of those entities on the way out either, so a
            // `Snapshot` deletion policy on one deletes the resource with no snapshot invented
            // for it ([`sagemaker_ai_entities::delete`]).
            Self::SageMakerAiEntity(kind) => {
                sagemaker_ai_entities::delete(ctx, region, kind, resource).await
            }
            // Nor of a custom image: there is no such call, so a `Snapshot` deletion policy on
            // one deletes the image with no snapshot invented for it
            // ([`sagemaker_image::delete`]).
            Self::SageMakerImage => sagemaker_image::delete(ctx, region, resource).await,
        }
    }

    /// The resource's configuration as its owning service reports it, for drift detection —
    /// see
    /// [`Provisioner::actual_configuration`](super::provisioner::Provisioner::actual_configuration).
    ///
    /// Every arm below that READS the owning service answers in that convention, where
    /// `None` is that service answering that it no longer holds the resource
    /// ([`ActualConfiguration::read`]). An arm for a type whose configuration no read here
    /// reports answers [`ActualConfiguration::Unchecked`] instead: nothing was asked of any
    /// service for such a resource, which says nothing about it — and is a different answer
    /// from the resource being gone.
    pub(crate) async fn actual_configuration(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        resource: &StoredResource,
    ) -> Result<ActualConfiguration, Refusal> {
        let reported = match self {
            Self::Builtin(provisioner) => {
                // Boxed for the reason [`Self::create`]'s arm records.
                Box::pin(provisioner.actual_configuration(ctx, region, resource)).await?
            }
            Self::DynamodbTable => {
                dynamodb_table::actual_configuration(ctx, region, resource).await?
            }
            Self::DynamodbGlobalTable => {
                dynamodb_table::global_table::actual_configuration(ctx, region, resource).await?
            }
            // An embedded policy reports no configuration of its own to compare: the
            // document is read by the entity's own drift read, as a policy statement's is.
            Self::IamPolicy(_) => return Ok(ActualConfiguration::Unchecked),
            Self::LambdaAlias => {
                lambda_alias::actual_configuration(ctx, region, resource).await?
            }
            // A published version is immutable, so nothing of it can have drifted from its
            // declaration.
            Self::LambdaVersion => return Ok(ActualConfiguration::Unchecked),
            Self::LambdaEventSourceMapping => {
                lambda_event_source_mapping::actual_configuration(
                    ctx,
                    region,
                    &resource.physical_resource_id,
                )
                .await?
            }
            Self::LambdaEventInvokeConfig => {
                lambda_event_invoke_config::actual_configuration(ctx, region, resource).await?
            }
            Self::LambdaFunction => {
                lambda_function::actual_configuration(
                    ctx,
                    region,
                    &resource.physical_resource_id,
                )
                .await?
            }
            // A published layer version is immutable — every property of the type requires
            // the resource to be replaced, and Lambda publishes no call that edits one — so
            // nothing of it can have drifted from its declaration; and the policy a
            // statement belongs to is read by the function's own drift read, so a statement
            // reports no configuration of its own to compare either.
            // ...and the policy a layer version's statement belongs to, and the resource-based
            // policy a declaration writes, are read by the OWNING resource's own drift read
            // the same way, so neither reports a configuration of its own to compare.
            Self::LambdaLayerVersion
            | Self::LambdaPermission
            | Self::LambdaResourceGrant(_) => return Ok(ActualConfiguration::Unchecked),
            Self::CodeSigning(kind) => {
                code_signing::actual_configuration(ctx, region, kind, resource).await?
            }
            Self::LambdaUrl => lambda_url::actual_configuration(ctx, region, resource).await?,
            Self::LogsResource(kind) => {
                logs_resources::actual_configuration(ctx, region, kind, resource).await?
            }
            Self::IotAuthorizer => {
                iot_authorizer::actual_configuration(ctx, region, resource).await?
            }
            Self::SsmPatchBaseline => {
                ssm_patch_baseline::actual_configuration(ctx, region, resource).await?
            }
            Self::EfsResource(kind) => {
                efs_resources::actual_configuration(ctx, region, kind, resource).await?
            }
            Self::S3FilesResource(kind) => {
                s3files_resources::actual_configuration(ctx, region, kind, resource).await?
            }
            Self::IdentityStoreResource(kind) => {
                identitystore_resources::actual_configuration(ctx, region, kind, resource).await?
            }
            Self::S3AccessPoint => {
                s3_access_point::actual_configuration(ctx, region, resource).await?
            }
            // No read of these types' configuration is served here: every property of each is
            // one its create carried and no call of that service edits
            // ([`s3control_resources::actual_configuration`]).
            Self::S3ControlResource(_) => s3control_resources::actual_configuration(),
            Self::IotOtaResource(kind) => {
                iot_ota_resources::actual_configuration(ctx, region, kind, resource).await?
            }
            Self::IotProvisioningResource(kind) => {
                iot_provisioning_resources::actual_configuration(ctx, region, kind, resource)
                    .await?
            }
            Self::IotThing => iot_thing::actual_configuration(ctx, region, resource).await?,
            Self::RumAppMonitor => {
                rum_app_monitor::actual_configuration(ctx, region, resource).await?
            }
            Self::WorkSpacesResource(kind) => {
                workspaces_resources::actual_configuration(ctx, region, kind, resource).await?
            }
            Self::IotTopicRule => {
                iot_topic_rule::actual_configuration(ctx, region, resource).await?
            }
            // Each CloudFront type whose declared configuration that service's own read
            // answers is compared against that read; for the rest the arm reports a check
            // this emulator does not make ([`cloudfront_resources::actual_configuration`]).
            Self::CloudFrontResource(kind) => {
                cloudfront_resources::actual_configuration(ctx, region, kind, resource).await?
            }
            // A task-definition revision is immutable — every property of the type requires
            // the resource to be replaced, and Amazon ECS publishes no call that edits one —
            // so nothing of it can have drifted from its declaration.
            Self::EcsTaskDefinition => return Ok(ActualConfiguration::Unchecked),
            // A ROUTE TABLE, a ROUTE, an ATTACHMENT and the other VPC-network resources are read
            // back from Amazon EC2 itself, each by the identifier that service minted for it, so
            // the live model of one this emulator provisioned is an answer every reader of a
            // provisioned resource can be given ([`ec2_vpc_network::actual_configuration`],
            // which states which kinds that service serves no such read for).
            Self::Ec2VpcNetwork(kind) => {
                return ec2_vpc_network::actual_configuration(
                    ctx,
                    region,
                    kind,
                    &resource.physical_resource_id,
                )
                .await
            }
            // No read of these types' configuration is served here, so nothing is asked of
            // any service for one: an INSTANCE's properties were all set by the
            // launch, and a SPOT FLEET's are the configuration its own request carried, so
            // neither has an arm that reports a configuration to compare.
            // Nor of an IPAM, a scope or a pool: an IPAM's members are the ones `ModifyIpam`
            // takes and a scope's and a pool's are create-only, so none has an arm that
            // reports a configuration to compare.
            // Nor of a transit gateway, a route table of one or an attachment: every property
            // of each is a member of the call that made it, so none has one either.
            Self::Ec2Instance
            | Self::Ec2SpotFleet
            | Self::Ec2Ipam(_)
            | Self::Ec2TransitGateway(_)
            | Self::Ec2TransitGatewayRouting(_)
            | Self::Ec2TransitGatewayRoute
            // Nor of a VPN CONNECTION: every property of the type is a member of the create that
            // made it, so there is no arm that reports a configuration to compare.
            | Self::Ec2NetworkPlumbing(_)
            | Self::Ec2VpnConnection => return Ok(ActualConfiguration::Unchecked),
            // Nor of a FLOW LOG: every property of the type is a member of the create that
            // made it, so there is no arm that reports a configuration to compare.
            Self::Ec2FlowLog => return Ok(ActualConfiguration::Unchecked),
            Self::CognitoIdentityPool(kind) => {
                cognito_identity_pool::actual_configuration(ctx, region, kind, resource).await?
            }
            Self::CognitoUserPool(kind) => {
                cognito_user_pool::actual_configuration(ctx, region, kind, resource).await?
            }
            // A nested stack's own configuration is its TEMPLATE, and the drift of a nested
            // stack is detected by running a detection against that stack itself ("perform
            // DetectStackDrift directly on the nested stack"), so this arm reads nothing
            // back for the parent's resource rather than guessing at it.
            Self::NestedStack => return Ok(ActualConfiguration::Unchecked),
            Self::SecretsManagerRotationSchedule => {
                secretsmanager_rotation_schedule::actual_configuration(ctx, region, resource)
                    .await?
            }
            Self::EcrPullThroughCacheRule => {
                ecr_pull_through_cache_rule::actual_configuration(ctx, region, resource).await?
            }
            Self::SecretsManagerResourcePolicy => {
                secretsmanager_resource_policy::actual_configuration(ctx, region, resource)
                    .await?
            }
            // An attachment's three properties are its own identity and the target it reads:
            // Secrets Manager reports no record of an attachment to compare a declaration
            // against — what it holds is the secret's VALUE, which is no property of this type —
            // so the arm reports a check this emulator does not make.
            Self::SecretsManagerSecretTargetAttachment => {
                return Ok(ActualConfiguration::Unchecked)
            }
            Self::SecretsManagerSecret => {
                secretsmanager_secret::actual_configuration(ctx, region, resource).await?
            }
            Self::StepFunctionsStateMachine => {
                step_functions_state_machine::actual_configuration(
                    ctx,
                    region,
                    &resource.physical_resource_id,
                )
                .await?
            }
            Self::StepFunctionsVersionOrAlias(kind) => match kind {
                // A published version is the snapshot its publish took, and Step Functions
                // publishes no call that edits one, so nothing of it can have drifted from its
                // declaration.
                step_functions_versions_and_aliases::Kind::Version => {
                    return Ok(ActualConfiguration::Unchecked)
                }
                step_functions_versions_and_aliases::Kind::Alias => {
                    step_functions_versions_and_aliases::alias_configuration(
                        ctx, region, resource,
                    )
                    .await?
                }
            },
            Self::ApiGatewayRestApi(kind) => {
                apigateway_rest_api::actual_configuration(ctx, region, kind, resource).await?
            }
            // A target and a policy report no configuration of their own to compare yet: this
            // arm reads nothing back for drift detection, so neither one's configuration is
            // guessed at.
            Self::ApplicationAutoScaling(_) => return Ok(ActualConfiguration::Unchecked),
            Self::AppConfigResource(kind) => {
                appconfig_resources::actual_configuration(ctx, region, kind, resource).await?
            }
            // A hosted configuration version and a deployment are each immutable — every property
            // of both types requires the resource to be replaced, and AppConfig publishes no call
            // that edits one — so nothing of either can have drifted from its declaration.
            Self::AppConfigRollout(_) => return Ok(ActualConfiguration::Unchecked),
            // An experiment run's description, exposure and overrides ARE what
            // `UpdateExperimentRun` applies, so its read is the configuration a declaration can
            // have drifted from ([`appconfig_experiment_run::actual_configuration`]). Boxed for
            // the reason the create arm is.
            Self::AppConfigExperimentRun => {
                Box::pin(appconfig_experiment_run::actual_configuration(
                    ctx, region, resource,
                ))
                .await?
            }
            Self::AppSyncResource(kind) => {
                appsync_resources::actual_configuration(ctx, region, kind, resource).await?
            }
            Self::ElasticLoadBalancing(kind) => {
                elastic_load_balancing::actual_configuration(ctx, region, kind, resource).await?
            }
            Self::ElbListenerCertificate => {
                elbv2_listener_certificate::actual_configuration(ctx, region, resource).await?
            }
            Self::ElbTrustStoreRevocation => {
                elbv2_trust_store_revocation::actual_configuration(ctx, region, resource).await?
            }
            Self::AppSyncDomainName(kind) => {
                appsync_domain_names::actual_configuration(ctx, region, kind, resource).await?
            }
            Self::AppSyncEventOrMergedApi(kind) => {
                appsync_event_and_merged_apis::actual_configuration(ctx, region, kind, resource)
                    .await?
            }
            Self::ServiceDiscovery(kind) => {
                service_discovery::actual_configuration(ctx, region, kind, resource).await?
            }
            // No Athena type here reports a configuration of its own to compare yet. Athena
            // answers one error code for every refusal its reads make, so a read could not tell
            // the resource being GONE from any other refusal of it, and reporting a resource its
            // owning service still holds as deleted would report drift that is not there: this
            // arm reads nothing back, so no one's configuration is guessed at.
            Self::Athena(_) => return Ok(ActualConfiguration::Unchecked),
            // No MediaConvert type here reports a configuration of its own to compare yet: the
            // settings document a job template and a preset are declared with is normalised by
            // the owning service as it stores it — every member of the graph it did not state
            // reported with the value that service applies — so comparing a read of it against
            // the declaration would report drift that is not there. This arm reads nothing back,
            // so no one's configuration is guessed at.
            Self::MediaConvert(_) => return Ok(ActualConfiguration::Unchecked),
            // No MediaLive type here reports a configuration of its own to compare yet: every
            // read of one answers the members that service applied beside the ones the
            // declaration stated — the pools it normalised, the state it put the resource in —
            // so comparing a read against the declaration would report drift that is not there.
            // This arm reads nothing back, so no one's configuration is guessed at.
            Self::MediaLive(_) => return Ok(ActualConfiguration::Unchecked),
            // Nor does any MediaConnect type here: every value these arms publish is read off the
            // create's own answer, and no configuration read of one is served here yet, so there
            // is nothing to compare a declaration against.
            Self::MediaConnectResource(_) => return Ok(ActualConfiguration::Unchecked),
            // Each Studio type's description answers the create's own members under those same
            // names, so the read IS the configuration ([`sagemaker_studio::actual_configuration`]).
            Self::SageMakerStudio(kind) => {
                sagemaker_studio::actual_configuration(ctx, region, kind, resource).await?
            }
            // Each of those entities' descriptions answers its create's own members under those
            // same names, so the read IS the configuration
            // ([`sagemaker_ai_entities::actual_configuration`]).
            Self::SageMakerAiEntity(kind) => {
                sagemaker_ai_entities::actual_configuration(ctx, region, kind, resource).await?
            }
            // `DescribeImage` answers the create's own members, which the arm reads back into
            // the property vocabulary the declaration states them in
            // ([`sagemaker_image::actual_configuration`]).
            Self::SageMakerImage => {
                sagemaker_image::actual_configuration(ctx, region, resource).await?
            }
        };
        Ok(ActualConfiguration::read(reported))
    }

    /// How this type's provider words a refusal it classified — see
    /// [`Provisioner::handler_message`](super::provisioner::Provisioner::handler_message),
    /// which `token` is the resource request's own token for.
    ///
    /// `code` is the error code the refusal carries, for an arm whose wording applies only to
    /// the refusals the OWNING SERVICE answered: a provider that raised a refusal itself, before
    /// it called anything, reports its own sentence rather than that wording
    /// ([`athena_resources::handler_message`]).
    pub(super) fn handler_message(
        self,
        class: &str,
        code: &str,
        message: &str,
        token: &str,
    ) -> String {
        match self {
            Self::Builtin(provisioner) => provisioner.handler_message(class, code, message, token),
            // AWS IAM's resource provider reports the service's own message as it came.
            Self::IamPolicy(_) => message.to_string(),
            // The mapping's provider is written against the CloudFormation
            // resource-provider plugin and words a refusal through the exception class it put
            // it in, so an invalid-request refusal of AWS Lambda's reaches the reason as
            // `Invalid request provided: <the service's message>` — as the recorded
            // `ResourceStatusReason` of an `AWS::Lambda::EventSourceMapping` whose function's
            // execution role may not read the queue it polls carries it (in the behavioral
            // corpus `simparity-behavioral-aws-v1`, check
            // `cloudformation__lambda__sqs__ssm.sam-sqs-event-role-without-queue-access-fails-the-mapping-create`,
            // whose reason reads `Resource handler returned message: "Invalid request
            // provided: <the service's sentence> (Service: Lambda, Status Code: 400, Request
            // ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
            // InvalidRequest)`). Every refusal of this type that falls in that class is
            // worded this way, whichever call made it, and a refusal of any other class is
            // reported as it came.
            //
            // The wording belongs to the refusals AWS LAMBDA ANSWERED: a refusal this provider
            // raised ITSELF before it called that service
            // ([`lambda_event_source_mapping::refused_before_the_call`]) — its own model
            // validation against the type's schema ([`model_validation`]) among them — is its own
            // report of the declaration, and the class's opener would attribute it to a call that
            // was never made and throw away the sentence that names the template property.
            Self::LambdaEventSourceMapping
                if class == super::HANDLER_ERROR_INVALID_REQUEST
                    && !lambda_event_source_mapping::refused_before_the_call(code) =>
            {
                format!(
                    "{}{message}",
                    crate::state::provisioner::INVALID_REQUEST_PROVIDED,
                )
            }
            // AWS Lambda's other resource providers report the service's own message as it
            // came: each type's wording is its provider's own and cannot be derived from the
            // service they all call, so nothing is added for a type no recorded reason shows
            // the plugin's wording on.
            Self::LambdaAlias
            | Self::LambdaEventInvokeConfig
            | Self::LambdaEventSourceMapping
            | Self::LambdaFunction
            | Self::LambdaLayerVersion
            | Self::LambdaPermission
            | Self::LambdaResourceGrant(_)
            | Self::LambdaUrl
            | Self::LambdaVersion => message.to_string(),
            // The two code-signing providers report their owning service's own message as it
            // came, for the reason the providers above do: each type's wording is its provider's
            // own, and no recorded reason shows the plugin's wording on either.
            Self::CodeSigning(_) => message.to_string(),
            // Amazon DynamoDB's does the same, for the table and the global table alike.
            Self::DynamodbTable | Self::DynamodbGlobalTable => message.to_string(),
            // AWS IoT's does the same. Amazon CloudWatch Logs's providers word the plugin's
            // invalid-request exception around the SDK exception they wrapped, and that
            // wording is applied where the refusal is READ — at the call, which is where the
            // type whose provider made it is known ([`logs_resources::provider_exception`]) —
            // so nothing of it is added a second time here.
            Self::LogsResource(_) | Self::IotAuthorizer | Self::IotTopicRule | Self::IotThing => {
                message.to_string()
            }
            // CloudWatch RUM's resource provider reports that service's own message as it
            // came too.
            Self::RumAppMonitor => message.to_string(),
            // Amazon WorkSpaces' resource providers report that service's own message as it came.
            Self::WorkSpacesResource(_) => message.to_string(),
            // The two other AWS IoT providers report that service's own message as it came
            // too, and so do the two that create a stream and an OTA update.
            Self::IotProvisioningResource(_) | Self::IotOtaResource(_) => message.to_string(),
            // Amazon CloudFront's does the same.
            Self::CloudFrontResource(_) => message.to_string(),
            // Amazon ECS's does the same.
            Self::EcsTaskDefinition => message.to_string(),
            // Amazon EC2's does the same.
            Self::Ec2VpcNetwork(_) | Self::Ec2Instance | Self::Ec2SpotFleet => {
                message.to_string()
            }
            // And so does the one that turns a flow log on.
            Self::Ec2FlowLog => message.to_string(),
            // And so do Amazon EC2's three IPAM providers.
            Self::Ec2Ipam(_) => message.to_string(),
            // And so do the ones that provision its transit gateway estate.
            Self::Ec2TransitGateway(_)
            | Self::Ec2TransitGatewayRouting(_)
            | Self::Ec2TransitGatewayRoute => message.to_string(),
            // And so do the ones that provision its network plumbing.
            Self::Ec2NetworkPlumbing(_) => message.to_string(),
            // And so does the one that provisions its Site-to-Site VPN connections.
            Self::Ec2VpnConnection => message.to_string(),
            // Amazon Cognito Identity's and Amazon Cognito user pools' do the same.
            Self::CognitoIdentityPool(_) | Self::CognitoUserPool(_) => message.to_string(),
            // A nested stack is provisioned by CloudFormation itself rather than by a provider
            // of another service ([`Self::reported_by_a_resource_provider`]), so there is no
            // provider wording to add: what CloudFormation answered about the child is the
            // account of why the stack was not created, and it stands as it came.
            Self::NestedStack => message.to_string(),
            // Amazon ECR's provider reports that registry's own message as it came.
            Self::EcrPullThroughCacheRule => message.to_string(),
            // AWS Secrets Manager's and AWS Step Functions' do the same.
            Self::SecretsManagerRotationSchedule
            | Self::SecretsManagerResourcePolicy
            | Self::SecretsManagerSecret
            | Self::SecretsManagerSecretTargetAttachment
            | Self::StepFunctionsStateMachine
            | Self::StepFunctionsVersionOrAlias(_) => message.to_string(),
            // Amazon API Gateway's does the same.
            Self::ApiGatewayRestApi(_) => message.to_string(),
            // Application Auto Scaling's does the same.
            Self::ApplicationAutoScaling(_) => message.to_string(),
            // AWS AppConfig's does the same.
            Self::AppConfigResource(_) => message.to_string(),
            // And so does its rollout provider.
            Self::AppConfigRollout(_) => message.to_string(),
            // And so does its experiment-run provider.
            Self::AppConfigExperimentRun => message.to_string(),
            // AWS AppSync's does the same.
            Self::AppSyncResource(_) => message.to_string(),
            // Elastic Load Balancing's does the same.
            Self::ElasticLoadBalancing(_) => message.to_string(),
            // A certificate attachment is deployed by no resource provider at all
            // ([`Self::reported_by_a_resource_provider`]), so there is no provider wording to
            // add: what that service answered stands as it came.
            Self::ElbListenerCertificate => message.to_string(),
            // And so does the revocation-file provider.
            Self::ElbTrustStoreRevocation => message.to_string(),
            // AppSync's does the same.
            Self::AppSyncDomainName(_) => message.to_string(),
            // And so does its Event API and merged-API provider.
            Self::AppSyncEventOrMergedApi(_) => message.to_string(),
            // And so does AWS Cloud Map's.
            Self::ServiceDiscovery(_) => message.to_string(),
            // And so does Amazon Athena's — except the PREPARED STATEMENT's for a refusal that
            // service itself answered, which its handler maps none of and re-raises as the
            // plugin's general-service exception ([`athena_resources::handler_message`]).
            Self::Athena(kind) => athena_resources::handler_message(kind, code, message),
            // And so does AWS Elemental MediaConvert's.
            Self::MediaConvert(_) => message.to_string(),
            // MediaLive's resource providers report that service's own message as it came.
            Self::MediaLive(_) => message.to_string(),
            // And so do MediaConnect's.
            Self::MediaConnectResource(_) => message.to_string(),
            // And so does AWS Systems Manager's patch-baseline provider.
            Self::SsmPatchBaseline => message.to_string(),
            // And so do Amazon EFS's three providers.
            Self::EfsResource(_) => message.to_string(),
            // And so do S3 Files' four providers.
            Self::S3FilesResource(_) => message.to_string(),
            // And so do the identity store's two providers — except for the refusal they MAP
            // ([`Self::handler_error_class`]): a uniqueness claim that store already holds is
            // reported as the plugin's own already-exists sentence about the resource it was
            // asked to create, with that service's own exception standing in its identifier
            // slot.
            Self::IdentityStoreResource(kind)
                if class == super::HANDLER_ERROR_ALREADY_EXISTS =>
            {
                crate::state::early_validation::already_exists(
                    identitystore_resources::resource_type_of(kind),
                    message,
                )
            }
            Self::IdentityStoreResource(_) => message.to_string(),
            // Amazon S3 Control's provider reports that service's own message as it came too.
            // Amazon S3 Control's own providers report that service's message as it came too.
            // The one refusal these raise THEMSELVES — a declared bucket the object store
            // answered it holds none of — is already worded as the plugin's invalid-request
            // exception where it is raised ([`s3control_resources::absent_bucket_refusal`]), so
            // nothing of that wording is added a second time here.
            Self::S3AccessPoint | Self::S3ControlResource(_) => message.to_string(),
            // And so do Amazon SageMaker AI's three Studio providers.
            Self::SageMakerStudio(_) => message.to_string(),
            // And so do its providers for the entities beside them.
            Self::SageMakerAiEntity(_) => message.to_string(),
            // And so does that service's custom-image provider.
            Self::SageMakerImage => message.to_string(),
        }
    }

    /// Whether a failure of a resource of this type is a RESOURCE PROVIDER's answer — the
    /// registry extension of the service that owns the type, which CloudFormation asks to
    /// create, update and delete it and whose refusal it then quotes
    /// ([`super::handler_failure_reason`]).
    ///
    /// A type CloudFormation deploys ITSELF is provisioned by no such provider: a nested stack
    /// is created by CloudFormation's own `CreateStack` ([`nested_stack`]), so what fails its
    /// resource is CloudFormation's own account of why the stack was not created and is
    /// reported in those words ([`super::own_failure_reason`]) rather than attributed to a
    /// provider that answered nothing.
    ///
    /// So is a type CloudFormation deploys through a handler of its OWN rather than through a
    /// registry extension of the owning service: an
    /// `AWS::ElasticLoadBalancingV2::ListenerCertificate` is provisioned by the calls
    /// CloudFormation makes itself ([`elbv2_listener_certificate`]), so a refusal of one of them
    /// is reported as the exception that call raised and nothing quotes a provider around it.
    ///
    /// Each `AWS::AccessAnalyzer::*` type is one of those for every refusal its provider MAPS
    /// NONE of: the recorded `ResourceStatusReason` of an analyzer whose declared `Type` IAM
    /// Access Analyzer refuses carries that service's own sentence and the diagnostic its SDK
    /// appends and NOTHING else — no quoted provider message, no resource-request token and no
    /// `HandlerErrorCode` class, none of which a provider supplied (in the behavioral corpus
    /// `simparity-behavioral-aws-v1`, check
    /// `accessanalyzer__cloudformation.deploy-accessanalyzer-analyzer-invalid-type-rejected-and-rolled-back`,
    /// whose reason reads `<the service's sentence> (Service: AccessAnalyzer, Status Code:
    /// 400, Request ID: …) (SDK Attempt Count: …)`). The ONE refusal of that service those
    /// providers do map is answered through the envelope all the same, which is what
    /// [`Self::reports_a_refusal_through_a_provider`] decides.
    pub(super) fn reported_by_a_resource_provider(self) -> bool {
        !matches!(
            self,
            Self::NestedStack
                | Self::ElbListenerCertificate
                | Self::Builtin(Provisioner::AccessAnalyzerResource(_))
        )
    }

    /// Whether a refusal carrying `code` is reported as a resource PROVIDER's answer — the
    /// question [`super::handler_failure_reason`] asks of one refused call, as against the
    /// per-type one above.
    ///
    /// A provider reports in CloudFormation's envelope the refusals it MAPS: a provider answers
    /// a refusal it has a mapping for as a failure of its own, carrying the class it filed it
    /// under, and CloudFormation quotes that answer. An exception it maps none of is not the
    /// provider's answer at all — it is the owning service's, raised through the provider — so
    /// it reaches the resource's event as that service's SDK worded it, unquoted
    /// ([`super::own_failure_reason`]).
    ///
    /// That distinction only separates the two for the IAM Access Analyzer providers, whose
    /// recorded reasons show both: a declaration that service refuses on its merits is reported
    /// as that service's own exception (the per-type answer above), while the name the
    /// declaration asks for being one the account already holds an analyzer under is mapped —
    /// the provider answers the plugin's ALREADY-EXISTS failure about the identity it was asked
    /// to create ([`crate::state::provisioner::access_analyzer`]) — and CloudFormation quotes
    /// it beside the token of the resource request and that class (the same corpus, check
    /// `accessanalyzer__cloudformation.deploy-accessanalyzer-named-analyzer-type-change-rejected`,
    /// whose failed analyzer reports `Resource handler returned message: "…" (RequestToken: …,
    /// HandlerErrorCode: AlreadyExists)`). A refusal the PROVIDER classified itself travels as
    /// its code, which is what names it here, so the question is decided by what answered the
    /// call and never by the message it carried. Every other type is reported as its own type
    /// is, whatever the refusal.
    pub(super) fn reports_a_refusal_through_a_provider(self, code: &str) -> bool {
        if matches!(self, Self::Builtin(Provisioner::AccessAnalyzerResource(_))) {
            return code == super::HANDLER_ERROR_ALREADY_EXISTS;
        }
        self.reported_by_a_resource_provider()
    }

    /// Whether a resource of this type is put through its owning service's own UPDATE by
    /// EVERY deployment of the stack that declares it — a deployment that restates its
    /// declaration unchanged included.
    ///
    /// A nested stack is the one resource that is itself a STACK ([`nested_stack`]): what the
    /// declaration names is a deployment of its own, so an update of the stack that declares
    /// it is an update of the tree below it — each child stack takes an update of its own and
    /// reaches its own `UPDATE_COMPLETE`, whether the template the parent hands it is the one
    /// it already carries or a revised one. That is what lets a client tell whether a
    /// deployment reached every stack of a hierarchy: a child left reporting the status its
    /// creation ended in is one no later deployment reconciled. Nothing about the child is
    /// replaced by it — the update its parent asks for is the in-place one.
    ///
    /// Every other type here holds a CONFIGURATION, and a declaration restating the
    /// configuration in force asks the service that owns it for nothing.
    pub(super) fn reconciled_by_every_update(self) -> bool {
        matches!(self, Self::NestedStack)
    }

    /// Which `HandlerErrorCode` class this type's provider reports a resource it could NOT
    /// BRING UP under — see
    /// [`Provisioner::reported_failure_class`](super::provisioner::Provisioner::reported_failure_class).
    pub(super) fn reported_failure_class(self) -> &'static str {
        match self {
            Self::Builtin(provisioner) => provisioner.reported_failure_class(),
            // The DynamoDB table providers hold a created table open until that service
            // reports every setting the declaration asked for in force and give up on one it
            // settled where the declared configuration never comes into force, with their own
            // account of a resource that did not stabilize
            // ([`dynamodb_table::readiness`]) — which is the class such a report falls in.
            Self::DynamodbTable | Self::DynamodbGlobalTable => {
                super::HANDLER_ERROR_NOT_STABILIZED
            }
            // Every other provider here passes on the owning service's own failure to bring
            // the accepted resource up, which is the class that says a service failed.
            _ => super::HANDLER_ERROR_SERVICE_FAILED,
        }
    }

    /// Whether this type's provider reports the class CloudFormation filed the failure under
    /// — see
    /// [`Provisioner::reports_the_handler_error_class`](super::provisioner::Provisioner::reports_the_handler_error_class).
    ///
    /// A type this emulator has no provisioner for is reported the way every other provider's
    /// answer is: with the class.
    pub(super) fn reports_the_handler_error_class(self) -> bool {
        match self {
            Self::Builtin(provisioner) => provisioner.reports_the_handler_error_class(),
            _ => true,
        }
    }

    /// Which `HandlerErrorCode` class this type's provider puts a refusal carrying `code`
    /// in — see
    /// [`Provisioner::handler_error_class`](super::provisioner::Provisioner::handler_error_class).
    pub(super) fn handler_error_class(self, code: &str, classified: &'static str) -> &'static str {
        match self {
            Self::Builtin(provisioner) => provisioner.handler_error_class(code, classified),
            // A rule's PRIORITY is where its listener evaluates it — "a listener can't have
            // multiple rules with the same priority" — so a priority that listener already
            // holds a rule at is a rule that ALREADY EXISTS at the place the declaration asks
            // for, which is the class this provider puts that refusal in rather than the
            // in-use class the code's own wording reads as. The distinction is what a client
            // branches on: an already-exists failure is one no retry of the same template can
            // clear.
            Self::ElasticLoadBalancing(_) if code.contains(PRIORITY_IN_USE) => {
                super::HANDLER_ERROR_ALREADY_EXISTS
            }
            // A display name is a uniqueness CLAIM inside an identity store, so a claim that
            // store already holds is a group that ALREADY EXISTS under the name the declaration
            // asks for — which is the class these providers put that API's uniqueness refusal
            // in rather than the conflict class the code's own wording reads as. The
            // distinction is what a client branches on: an already-exists failure is one no
            // retry of the same template can clear.
            Self::IdentityStoreResource(_) if code == identitystore_resources::CONFLICT => {
                super::HANDLER_ERROR_ALREADY_EXISTS
            }
            // AWS AppSync's providers read the document a declaration holds in Amazon S3
            // themselves ([`appsync_s3_documents`]), and a read they could not make is an
            // exception the plugin has no mapping for: the provider classified it itself, and
            // the class it carries as its code is what it is reported under.
            Self::AppSyncResource(_) | Self::AppSyncEventOrMergedApi(_)
                if code == appsync_s3_documents::READ_FAILED =>
            {
                super::HANDLER_ERROR_SERVICE_FAILED
            }
            // API Gateway's providers map that service's own MODELLED errors — a bad request,
            // a resource it does not hold — and nothing else: a call its CONSTRAINT layer
            // refused carries that layer's own class ([`API_GATEWAY_VALIDATION`]), which is no
            // error API Gateway's model declares, so the plugin has no mapping for the
            // exception it was handed and reports it under its class for a service that failed
            // (as the recorded `ResourceStatusReason` of an `AWS::ApiGateway::RestApi` whose
            // declared `ApiKeySourceType` is outside that service's value set carries, in the
            // behavioral corpus `simparity-behavioral-aws-v1`, check `apigateway__\
            // cloudformation.deploy-cfn-apigateway-restapi-invalid-apikeysourcetype-rejected`,
            // whose reason closes `HandlerErrorCode: GeneralServiceException`). Its refusals
            // of a modelled error keep the class their own codes fall in.
            Self::ApiGatewayRestApi(_) if code == API_GATEWAY_VALIDATION => {
                super::HANDLER_ERROR_SERVICE_FAILED
            }
            // An api provider reads the definition a declaration holds in Amazon S3 itself
            // ([`apigateway_definitions`]), and a read it could not make is an exception the
            // plugin has no mapping for: the provider classified it itself, and the class it
            // carries as its code is what it is reported under — exactly as AWS AppSync's
            // providers' own reads above are.
            Self::ApiGatewayRestApi(_) if code == apigateway_definitions::READ_FAILED => {
                super::HANDLER_ERROR_SERVICE_FAILED
            }
            // And so does the state machine's provider, which reads the definition a
            // declaration holds in Amazon S3 itself
            // ([`step_functions_state_machine::read_definition`]).
            Self::StepFunctionsStateMachine
                if code == step_functions_state_machine::READ_FAILED =>
            {
                super::HANDLER_ERROR_SERVICE_FAILED
            }
            // Its MODELLED errors are mapped per TYPE, because each of these types has a
            // provider of its own: the module that owns a type states the mapping its provider
            // was recorded wording ([`apigateway_rest_api::handler_error_class`]).
            Self::ApiGatewayRestApi(kind) => {
                apigateway_rest_api::handler_error_class(kind, code, classified)
            }
            // The CUSTOMER GATEWAY's provider maps none of Amazon EC2's own refusals of a
            // parameter value that service cannot read — a `BgpAsn` that is no
            // autonomous-system number is one — so the plugin reports it under its class for a
            // service that failed, whatever the code itself reads like. Recorded behaviour,
            // read from the reason of the failed resource of a stack declaring such a gateway
            // (in the behavioral corpus `simparity-behavioral-aws-v1`, check
            // `cloudformation__ec2.deploy-ec2-customer-gateway-invalid-bgp-asn-rejected`, whose
            // reason closes `HandlerErrorCode: GeneralServiceException`), and decided — as
            // everywhere here — by the CODE that service answered rather than by its message,
            // so every refusal it answers under that code is reported this way whichever
            // property earned it. Its refusals carrying another code keep the class their own
            // codes fall in, and the other types of this module are not named here: which class
            // a refusal is filed under is the TYPE's provider's own.
            Self::Ec2NetworkPlumbing(ec2_network_plumbing::Kind::CustomerGateway)
                if code == ec2_network_plumbing::EC2_INVALID_PARAMETER_VALUE =>
            {
                super::HANDLER_ERROR_SERVICE_FAILED
            }
            // A MOUNT TARGET's provider reports the one-mount-target-per-Availability-Zone
            // refusal as a resource that ALREADY EXISTS: a zone that already holds this file
            // system's mount target is the place the declaration asks for one, and that is a
            // failure no retry of the same template clears — which is what a client branches
            // on — rather than the transient conflict the code's own wording reads as.
            Self::EfsResource(efs_resources::Kind::MountTarget)
                if code == efs_resources::MOUNT_TARGET_CONFLICT =>
            {
                super::HANDLER_ERROR_ALREADY_EXISTS
            }
            // Amazon CloudFront's providers classify a refusal naming a resource the
            // DECLARATION REFERENCES themselves, because that is a fault in the template
            // rather than a resource the provider addressed and did not find
            // ([`cloudfront_resources::handler_error_class`]).
            Self::CloudFrontResource(_) => {
                cloudfront_resources::handler_error_class(code, classified)
            }
            // Amazon Athena's PREPARED-STATEMENT provider maps none of that service's own
            // exceptions, so a refusal AMAZON ATHENA answered is reported under the class for a
            // service that failed ([`athena_resources::handler_error_class`]); a refusal the
            // provider raised itself, and every other type here, reports the class the error
            // code itself falls in.
            Self::Athena(kind) => athena_resources::handler_error_class(kind, code, classified),
            // Every other provider here reports the class the error code itself falls in.
            _ => classified,
        }
    }
}

/// The error code API Gateway's CONSTRAINT layer refuses a value outside a member's modelled
/// constraint with: the class of the layer in FRONT of every operation of that service, which
/// is no error its model declares for any of them
/// (`smithy_query(query="operation",operation="CreateRestApi")` declares
/// `BadRequestException`, `ConflictException`, `LimitExceededException`,
/// `NotFoundException`, `TooManyRequestsException` and `UnauthorizedException`).
const API_GATEWAY_VALIDATION: &str = "ValidationException";

/// The error code Elastic Load Balancing refuses a rule asking for a priority its listener
/// already evaluates a rule at with: the `awsQueryError` code of `CreateRule`'s own
/// `PriorityInUseException`
/// (`smithy_query(query="operation",operation="CreateRule")`: `awsQueryError {code:
/// 'PriorityInUse', httpResponseCode: 400}`), which `SetRulePriorities` refuses the same
/// conflict with.
const PRIORITY_IN_USE: &str = "PriorityInUse";

/// WHO owns a template resource type — the one question this algorithm asks before it
/// creates, updates, re-tags or deletes a resource, and the only thing it needs to know
/// about a type.
///
/// Most types' per-type half lives in [`super::provisioner`]'s own catalogue
/// ([`Self::Builtin`]). A type added since that file passed the length a change to this
/// repository may touch brings its own module instead ([`Self::LambdaFunction`], whose arm
/// is [`lambda_function`]), and this is where the two meet: every call below is the same
/// question put to whichever module owns the type, so the algorithm itself is unchanged by
/// where an arm lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Owner {
    /// A type whose create, update and delete arms are entries of
    /// [`provisioner_for`](super::provisioner::provisioner_for)'s catalogue.
    Builtin(Provisioner),
    /// `AWS::DynamoDB::Table`, whose arms are [`dynamodb_table`]'s.
    DynamodbTable,
    /// `AWS::DynamoDB::GlobalTable`, whose arms are [`dynamodb_table::global_table`]'s: the
    /// same table with the replicas of its group, created by the same service's calls.
    DynamodbGlobalTable,
    /// One of the inline-policy types [`iam_policy`] embeds in IAM (`AWS::IAM::Policy` and
    /// the per-entity `AWS::IAM::RolePolicy`, `UserPolicy` and `GroupPolicy`). Which of them
    /// it is travels with the owner, so the algorithm resolves the type once.
    IamPolicy(iam_policy::Kind),
    /// `AWS::Lambda::Alias`, whose arms are [`lambda_alias`]'s.
    LambdaAlias,
    /// `AWS::Lambda::EventInvokeConfig`, whose arms are
    /// [`lambda_event_invoke_config`]'s.
    LambdaEventInvokeConfig,
    /// `AWS::Lambda::EventSourceMapping`, whose arms are
    /// [`lambda_event_source_mapping`]'s.
    LambdaEventSourceMapping,
    /// `AWS::Lambda::Function`, whose arms are [`lambda_function`]'s.
    LambdaFunction,
    /// `AWS::Lambda::LayerVersion`, whose arms are [`lambda_layer_version`]'s.
    LambdaLayerVersion,
    /// `AWS::Lambda::Permission`, whose arms are [`lambda_permission`]'s.
    LambdaPermission,
    /// `AWS::Lambda::Url`, whose arms are [`lambda_url`]'s: the function URL AWS Lambda
    /// publishes in front of the qualifier a declaration names.
    LambdaUrl,
    /// One of the two `AWS::Lambda::*` types whose resource is a POLICY DOCUMENT AWS Lambda
    /// holds about another resource ([`lambda_resource_grants`]): one statement of a layer
    /// version's policy, and the whole resource-based policy of the resource a declaration
    /// names. Which of them it is travels with the owner, as it does for the types above.
    LambdaResourceGrant(lambda_resource_grants::Kind),
    /// One of the two types a stack deploys CODE SIGNING with ([`code_signing`]): the AWS Signer
    /// signing profile a package is signed under, and the AWS Lambda code signing configuration
    /// that trusts its versions. Which of them it is travels with the owner, as it does for the
    /// types above.
    CodeSigning(code_signing::Kind),
    /// `AWS::Lambda::Version`, whose arms are [`lambda_version`]'s.
    LambdaVersion,
    /// One of the three Amazon CloudWatch Logs types [`logs_resources`] creates: the log
    /// group, the stream inside one, and the metric filter on one. Which of them it is
    /// travels with the owner, so the algorithm resolves the type once.
    LogsResource(logs_resources::Kind),
    /// `AWS::IoT::Authorizer`, whose arms are [`iot_authorizer`]'s.
    IotAuthorizer,
    /// One of the two AWS IoT types [`iot_provisioning_resources`] creates: the
    /// fleet-provisioning template, and the role alias a device assumes credentials through.
    /// Which of them it is travels with the owner, so the algorithm resolves the type once.
    IotProvisioningResource(iot_provisioning_resources::Kind),
    /// One of the two AWS IoT types [`iot_ota_resources`] creates: the stream a file is
    /// delivered to a device in chunks through, and the over-the-air update deployed from one.
    /// Which of them it is travels with the owner, so the algorithm resolves the type once.
    IotOtaResource(iot_ota_resources::Kind),
    /// `AWS::IoT::Thing`, whose arms are [`iot_thing`]'s: the record of the AWS IoT thing
    /// registry every later control-plane call about the device resolves by name.
    IotThing,
    /// `AWS::IoT::TopicRule`, whose arms are [`iot_topic_rule`]'s.
    IotTopicRule,
    /// One of the Amazon EC2 VPC-network types [`ec2_vpc_network`] creates: the route table,
    /// the subnet association that puts a subnet on one, the VPC endpoint reached through it,
    /// the internet and virtual private gateways, the attachment that puts one of those on a
    /// VPC, and the Elastic IP address. Which of them it is travels with the owner, so the
    /// algorithm resolves the type once and every call below is about that same resource.
    Ec2VpcNetwork(ec2_vpc_network::Kind),
    /// One of the three Amazon VPC IPAM types [`ec2_ipam`] creates in Amazon EC2: the IPAM, a
    /// scope of one, and a pool in a scope. Which of them it is travels with the owner, as it
    /// does for the types above.
    Ec2Ipam(ec2_ipam::Kind),
    /// One of the Amazon EC2 TRANSIT GATEWAY types [`ec2_transit_gateway`] creates in Amazon
    /// EC2: the gateway, an additional route table of one, and the attachment that joins a VPC
    /// to one (declared as either of the two types that spell it). Which of them it is travels
    /// with the owner, as it does for the types above.
    Ec2TransitGateway(ec2_transit_gateway::Kind),
    /// One of the two Amazon EC2 transit gateway ROUTING BINDINGS
    /// [`ec2_transit_gateway_routing`] makes in Amazon EC2: the association that binds an
    /// attachment to a route table, and the propagation that pushes that attachment's routes
    /// into one. Which of them it is travels with the owner, as it does for the types above.
    Ec2TransitGatewayRouting(ec2_transit_gateway_routing::Kind),
    /// `AWS::EC2::TransitGatewayRoute`, whose arms are [`ec2_transit_gateway_route`]'s: the
    /// static route Amazon EC2's own `CreateTransitGatewayRoute` puts in the route table the
    /// declaration names, which that service addresses by the table and the destination it
    /// matches rather than by an id of its own.
    Ec2TransitGatewayRoute,
    /// One of the Amazon EC2 network-PLUMBING types [`ec2_network_plumbing`] creates in Amazon
    /// EC2: the DHCP options set and the association that puts one on a VPC, the network ACL, an
    /// entry of one and the association that puts one on a subnet, the customer gateway and the
    /// customer-managed prefix list. Which of them it is travels with the owner, as it does for
    /// the types above.
    Ec2NetworkPlumbing(ec2_network_plumbing::Kind),
    /// `AWS::EC2::VPNConnection`, whose arms are [`ec2_vpn_connection`]'s: the Site-to-Site VPN
    /// connection Amazon EC2 makes between the customer gateway the declaration names and the
    /// one Amazon-side gateway it names.
    Ec2VpnConnection,
    /// `AWS::ECS::TaskDefinition`, whose arms are [`ecs_task_definition`]'s: the revision
    /// Amazon ECS registers for the resource, whose ARN — revision and all — is the identity
    /// that service assigned it.
    EcsTaskDefinition,
    /// `AWS::EC2::Instance`, whose arms are [`ec2_instance`]'s: the instance Amazon EC2
    /// launches for the resource, which is a resource of that service's own rather than part
    /// of the VPC network above.
    Ec2Instance,
    /// `AWS::EC2::FlowLog`, whose arms are [`ec2_flow_log`]'s: the flow log Amazon EC2 turns on
    /// for the monitored resource the declaration names, which publishes its records to the
    /// destination that declaration names.
    Ec2FlowLog,
    /// `AWS::EC2::SpotFleet`, whose arms are [`ec2_spot_fleet`]'s: the Spot Fleet request
    /// Amazon EC2 makes for the resource, which holds the capacity the declaration asked for.
    Ec2SpotFleet,
    /// One of the three Amazon Cognito Identity types [`cognito_identity_pool`] creates: the
    /// identity pool, the role attachment that binds the pool's IAM roles to it, and the
    /// principal-tag attribute map of one of its providers. Which of them it is travels with
    /// the owner, as for the Amazon EC2 types above.
    CognitoIdentityPool(cognito_identity_pool::Kind),
    /// One of the three Amazon Cognito user-pool types [`cognito_user_pool`] creates: the
    /// pool, the app client that signs in against it, and the third-party identity provider
    /// it federates with. Which of them it is travels with the owner, as for the types above.
    CognitoUserPool(cognito_user_pool::Kind),
    /// `AWS::CloudFormation::Stack`, whose arms are [`nested_stack`]'s: the owning service is
    /// CloudFormation itself, so a nested stack is created by the same `CreateStack` a
    /// client calls.
    NestedStack,
    /// `AWS::ECR::PullThroughCacheRule`, whose arms are [`ecr_pull_through_cache_rule`]'s: the
    /// rule Amazon ECR's own `CreatePullThroughCacheRule` registers under the prefix the stack
    /// decided — the prefix this type's `Ref` returns — and `DeletePullThroughCacheRule` takes
    /// off, with `UpdatePullThroughCacheRule` applying the two properties a rule may take anew.
    EcrPullThroughCacheRule,
    /// `AWS::SecretsManager::RotationSchedule`, whose arms are
    /// [`secretsmanager_rotation_schedule`]'s.
    SecretsManagerRotationSchedule,
    /// `AWS::SecretsManager::ResourcePolicy`, whose arms are
    /// [`secretsmanager_resource_policy`]'s.
    SecretsManagerResourcePolicy,
    /// `AWS::SecretsManager::Secret`, whose arms are [`secretsmanager_secret`]'s.
    SecretsManagerSecret,
    /// `AWS::SecretsManager::SecretTargetAttachment`, whose arms are
    /// [`secretsmanager_secret_target_attachment`]'s: the resource is no entity of Secrets
    /// Manager's own but the CONNECTION DETAILS of the database it names, carried in the secret
    /// it names, which `PutSecretValue` writes and takes away again.
    SecretsManagerSecretTargetAttachment,
    /// `AWS::StepFunctions::StateMachine`, whose arms are
    /// [`step_functions_state_machine`]'s.
    StepFunctionsStateMachine,
    /// One of the two Step Functions types [`step_functions_versions_and_aliases`] creates
    /// beside a state machine: the published VERSION of one, and the ALIAS that routes traffic
    /// to versions. Which of them it is travels with the owner, as it does for the types
    /// above.
    StepFunctionsVersionOrAlias(step_functions_versions_and_aliases::Kind),
    /// One of the `AWS::ApiGateway::*` types of that service's REST control plane, which
    /// [`apigateway_rest_api`] creates in Amazon API Gateway: the api, a resource of it, a
    /// method on that resource, a deployment of them, the stage that serves it, and the four
    /// that govern who reaches that stage — an authorizer, an api key, a usage plan and the
    /// association that puts a key in a plan. Which of them it is travels with the owner, as
    /// it does for the Amazon EC2 types above.
    ApiGatewayRestApi(apigateway_rest_api::Kind),
    /// One of the five `AWS::ElasticLoadBalancingV2::*` types [`elastic_load_balancing`]
    /// creates in Elastic Load Balancing: the load balancer, a target group, a listener on
    /// the load balancer, a rule of that listener and the trust store its listeners
    /// authenticate client certificates against. Which of them it is travels with the
    /// owner, as it does for the types above.
    ElasticLoadBalancing(elastic_load_balancing::Kind),
    /// `AWS::ElasticLoadBalancingV2::ListenerCertificate`, whose arms are
    /// [`elbv2_listener_certificate`]'s: the resource is no resource of Elastic Load Balancing's
    /// own but one or more ENTRIES of the certificate list of the listener it names, which
    /// `AddListenerCertificates` adds and `RemoveListenerCertificates` removes.
    ElbListenerCertificate,
    /// `AWS::ElasticLoadBalancingV2::TrustStoreRevocation`, whose arms are
    /// [`elbv2_trust_store_revocation`]'s: the resource is no resource of Elastic Load Balancing's
    /// own but ONE revocation file in force in the trust store it names, which
    /// `AddTrustStoreRevocations` adds and `RemoveTrustStoreRevocations` takes away.
    ElbTrustStoreRevocation,
    /// One of the four `AWS::AppConfig::*` types [`appconfig_resources`] creates in AWS
    /// AppConfig: the application, an environment of it, a configuration profile of it and the
    /// deployment strategy a rollout follows. Which of them it is travels with the owner, as
    /// it does for the types above.
    AppConfigResource(appconfig_resources::Kind),
    /// One of the two `AWS::AppConfig::*` types [`appconfig_rollout`] creates in AWS AppConfig
    /// beyond that estate: the hosted configuration version a profile serves, and the deployment
    /// that rolls one of its versions into an environment. Which of them it is travels with the
    /// owner, as it does for the types above.
    AppConfigRollout(appconfig_rollout::Kind),
    /// `AWS::AppConfig::ExperimentRun`, whose arms are [`appconfig_experiment_run`]'s: one run of
    /// one experiment definition of that estate, which `StartExperimentRun` issues the number for,
    /// `UpdateExperimentRun` changes and `StopExperimentRun` ends.
    AppConfigExperimentRun,
    /// One of the six `AWS::AppSync::*` types [`appsync_resources`] creates in AWS AppSync:
    /// the GraphQL API, the schema it serves, a data source it reads through, a resolver on
    /// one of its fields, a pipeline function and an API key. Which of them it is travels with
    /// the owner, as it does for the types above.
    AppSyncResource(appsync_resources::Kind),
    /// One of the two Amazon CloudFront types [`cloudfront_resources`] creates: the
    /// distribution, and the origin access control its origins reach a private bucket with.
    /// Which of them it is travels with the owner, as it does for the types above.
    CloudFrontResource(cloudfront_resources::Kind),
    /// One of the two `AWS::ApplicationAutoScaling::*` types
    /// [`application_auto_scaling`] registers in Application Auto Scaling: the scalable
    /// target, and the scaling policy that steers one. Which of them it is travels with the
    /// owner, as it does for the types above.
    ApplicationAutoScaling(application_auto_scaling::Kind),
    /// One of the two AppSync custom-domain types [`appsync_domain_names`] creates in
    /// AppSync: the custom domain, and the mapping that makes a declared API answer on it.
    /// Which of them it is travels with the owner, as it does for the types above.
    AppSyncDomainName(appsync_domain_names::Kind),
    /// One of the three `AWS::AppSync::*` types [`appsync_event_and_merged_apis`] creates in
    /// AppSync beyond a GraphQL API's own estate: the Event API, a channel namespace of one,
    /// and the link of a source API into a Merged API. Which of them it is travels with the
    /// owner, as it does for the types above.
    AppSyncEventOrMergedApi(appsync_event_and_merged_apis::Kind),
    /// One of the five `AWS::ServiceDiscovery::*` types [`service_discovery`] creates in AWS
    /// Cloud Map: an HTTP, a public DNS or a private DNS namespace, a service of one, and an
    /// instance registered in a service. Which of them it is travels with the owner, as it
    /// does for the types above.
    ServiceDiscovery(service_discovery::Kind),
    /// One of the five Amazon Athena types [`athena_resources`] creates: the workgroup a
    /// stack's queries run in, the data catalog they are routed through, the query it saves
    /// in that workgroup, the statement it prepares for that workgroup's queries and the
    /// capacity reservation they run on. Which of them it is
    /// travels with the owner, as it does for the types above.
    Athena(athena_resources::Kind),
    /// One of the three `AWS::MediaConvert::*` types [`mediaconvert_resources`] creates in AWS
    /// Elemental MediaConvert: the queue a stack's jobs run in, the job template they are
    /// created from, and the preset an output is written with. Which of them it is travels with
    /// the owner, as it does for the types above.
    MediaConvert(mediaconvert_resources::Kind),
    /// One of the eleven `AWS::MediaLive::*` types [`medialive_resources`] creates in AWS Elemental
    /// MediaLive: the two monitoring template families and the signal map over them, the
    /// MediaLive Anywhere network, cluster and channel placement group, the SDI source, and the
    /// INPUT and the CHANNEL a live-video workflow is made of. Which of them it is travels with
    /// the owner, as it does for the types above.
    MediaLive(medialive_resources::Kind),
    /// One of the ten `AWS::MediaConnect::*` types [`mediaconnect_resources`] creates in AWS
    /// Elemental MediaConnect: the FLOW and the source, output, media stream and VPC interface of
    /// one, the GATEWAY of a hybrid deployment, and the router network interface, input, output
    /// and source endpoint of the router estate. Which of them it is travels with the owner, as it
    /// does for the types above.
    MediaConnectResource(mediaconnect_resources::Kind),
    /// `AWS::SSM::PatchBaseline`, whose arms are [`ssm_patch_baseline`]'s: the patch baseline
    /// Systems Manager mints for the resource, together with the patch groups the declaration
    /// registers it for.
    SsmPatchBaseline,
    /// One of the three `AWS::SageMaker::*` Studio types [`sagemaker_studio`] creates in the
    /// Amazon SageMaker AI control plane: the domain, a user profile of one, and a shared space
    /// in one. Which of them it is travels with the owner, so the algorithm resolves the type
    /// once.
    SageMakerStudio(sagemaker_studio::Kind),
    /// One of the fourteen `AWS::SageMaker::*` entities [`sagemaker_ai_entities`] creates in that
    /// same control plane: an experiment and a trial component of one, the three lineage entities,
    /// an algorithm, a model package, a hub, a model card, an app image configuration, a Studio
    /// lifecycle configuration, a code repository, a feature group and an AI workload
    /// configuration. Which of them it is travels with the owner, so the algorithm resolves the
    /// type once.
    SageMakerAiEntity(sagemaker_ai_entities::Kind),
    /// `AWS::SageMaker::Image`, whose arms are [`sagemaker_image`]'s: the custom image that same
    /// control plane builds under the role the declaration names, which every later call about
    /// the image resolves by the name inside the ARN the stack publishes.
    SageMakerImage,
    /// One of the three `AWS::EFS::*` types [`efs_resources`] creates in Amazon EFS: the file
    /// system, an access point of one, and the mount target a VPC's subnet reaches it through.
    /// Which of them it is travels with the owner, so the algorithm resolves the type once.
    EfsResource(efs_resources::Kind),
    /// `AWS::RUM::AppMonitor`, whose arms are [`rum_app_monitor`]'s: the app monitor
    /// CloudWatch RUM's own `CreateAppMonitor` makes under the name the stack decided, whose
    /// `Id` that service mints, and which `DeleteAppMonitor` takes away.
    RumAppMonitor,
    /// One of the four `AWS::S3Files::*` types [`s3files_resources`] creates in the S3 Files
    /// control plane: the file system, an access point of one, the resource policy on one, and
    /// the mount target a VPC's subnet reaches it through. Which of them it is travels with
    /// the owner, so the algorithm resolves the type once.
    S3FilesResource(s3files_resources::Kind),
    /// `AWS::S3::AccessPoint`, whose arms are [`s3_access_point`]'s: the access point Amazon S3
    /// Control's own `CreateAccessPoint` makes on a bucket under the name the stack decided,
    /// whose alias and ARN that service answers with and whose network origin it sets from the
    /// VPC configuration the create carried.
    S3AccessPoint,
    /// One of the six other `AWS::S3::*` types [`s3control_resources`] creates in Amazon S3
    /// Control: the Multi-Region Access Point and the policy on one, the Storage Lens group,
    /// and the S3 Access Grants instance, location and grant. Which of them it is travels with
    /// the owner, so the algorithm resolves the type once.
    S3ControlResource(s3control_resources::Kind),
    /// One of the two `AWS::IdentityStore::*` types [`identitystore_resources`] creates in the
    /// IAM Identity Center identity store: the group, and the membership that puts a member in
    /// one. Which of them it is travels with the owner, so the algorithm resolves the type once.
    IdentityStoreResource(identitystore_resources::Kind),
    /// One of the two `AWS::WorkSpaces::*` types [`workspaces_resources`] creates in Amazon
    /// WorkSpaces: the connection alias a client is redirected through, and the IP access
    /// control group that bounds the addresses a user may reach a WorkSpace from. Which of them
    /// it is travels with the owner, so the algorithm resolves the type once.
    WorkSpacesResource(workspaces_resources::Kind),
}

/// The owner of a template resource type, or `None` for a type this emulator leaves
/// declared-only.
pub(in crate::state) fn owner_for(resource_type: &str) -> Option<Owner> {
    if resource_type == dynamodb_table::DYNAMODB_TABLE {
        return Some(Owner::DynamodbTable);
    }
    if resource_type == dynamodb_table::global_table::DYNAMODB_GLOBAL_TABLE {
        return Some(Owner::DynamodbGlobalTable);
    }
    if let Some(kind) = iam_policy::kind_of(resource_type) {
        return Some(Owner::IamPolicy(kind));
    }
    if resource_type == lambda_alias::LAMBDA_ALIAS {
        return Some(Owner::LambdaAlias);
    }
    if resource_type == lambda_event_invoke_config::LAMBDA_EVENT_INVOKE_CONFIG {
        return Some(Owner::LambdaEventInvokeConfig);
    }
    if resource_type == lambda_event_source_mapping::LAMBDA_EVENT_SOURCE_MAPPING {
        return Some(Owner::LambdaEventSourceMapping);
    }
    if resource_type == lambda_function::LAMBDA_FUNCTION {
        return Some(Owner::LambdaFunction);
    }
    if resource_type == lambda_layer_version::LAMBDA_LAYER_VERSION {
        return Some(Owner::LambdaLayerVersion);
    }
    if resource_type == lambda_permission::LAMBDA_PERMISSION {
        return Some(Owner::LambdaPermission);
    }
    if resource_type == lambda_url::LAMBDA_URL {
        return Some(Owner::LambdaUrl);
    }
    if let Some(kind) = lambda_resource_grants::kind_of(resource_type) {
        return Some(Owner::LambdaResourceGrant(kind));
    }
    if let Some(kind) = code_signing::kind_of(resource_type) {
        return Some(Owner::CodeSigning(kind));
    }
    if resource_type == lambda_version::LAMBDA_VERSION {
        return Some(Owner::LambdaVersion);
    }
    if let Some(kind) = logs_resources::kind_of(resource_type) {
        return Some(Owner::LogsResource(kind));
    }
    if resource_type == iot_authorizer::IOT_AUTHORIZER {
        return Some(Owner::IotAuthorizer);
    }
    if let Some(kind) = iot_provisioning_resources::kind_of(resource_type) {
        return Some(Owner::IotProvisioningResource(kind));
    }
    if let Some(kind) = iot_ota_resources::kind_of(resource_type) {
        return Some(Owner::IotOtaResource(kind));
    }
    if resource_type == iot_thing::IOT_THING {
        return Some(Owner::IotThing);
    }
    if resource_type == iot_topic_rule::IOT_TOPIC_RULE {
        return Some(Owner::IotTopicRule);
    }
    if let Some(kind) = ec2_vpc_network::kind_of(resource_type) {
        return Some(Owner::Ec2VpcNetwork(kind));
    }
    if let Some(kind) = ec2_ipam::kind_of(resource_type) {
        return Some(Owner::Ec2Ipam(kind));
    }
    if let Some(kind) = ec2_transit_gateway::kind_of(resource_type) {
        return Some(Owner::Ec2TransitGateway(kind));
    }
    if let Some(kind) = ec2_transit_gateway_routing::kind_of(resource_type) {
        return Some(Owner::Ec2TransitGatewayRouting(kind));
    }
    if resource_type == ec2_transit_gateway_route::EC2_TRANSIT_GATEWAY_ROUTE {
        return Some(Owner::Ec2TransitGatewayRoute);
    }
    if let Some(kind) = ec2_network_plumbing::kind_of(resource_type) {
        return Some(Owner::Ec2NetworkPlumbing(kind));
    }
    if resource_type == ec2_vpn_connection::EC2_VPN_CONNECTION {
        return Some(Owner::Ec2VpnConnection);
    }
    if resource_type == ec2_instance::EC2_INSTANCE {
        return Some(Owner::Ec2Instance);
    }
    if resource_type == ec2_flow_log::EC2_FLOW_LOG {
        return Some(Owner::Ec2FlowLog);
    }
    if resource_type == ec2_spot_fleet::EC2_SPOT_FLEET {
        return Some(Owner::Ec2SpotFleet);
    }
    if resource_type == crate::state::template::ECS_TASK_DEFINITION {
        return Some(Owner::EcsTaskDefinition);
    }
    if let Some(kind) = cognito_identity_pool::kind_of(resource_type) {
        return Some(Owner::CognitoIdentityPool(kind));
    }
    if let Some(kind) = cognito_user_pool::kind_of(resource_type) {
        return Some(Owner::CognitoUserPool(kind));
    }
    if resource_type == nested_stack::CLOUDFORMATION_STACK {
        return Some(Owner::NestedStack);
    }
    if resource_type == ecr_pull_through_cache_rule::ECR_PULL_THROUGH_CACHE_RULE {
        return Some(Owner::EcrPullThroughCacheRule);
    }
    if resource_type == secretsmanager_rotation_schedule::SECRETSMANAGER_ROTATION_SCHEDULE {
        return Some(Owner::SecretsManagerRotationSchedule);
    }
    if resource_type == secretsmanager_resource_policy::SECRETSMANAGER_RESOURCE_POLICY {
        return Some(Owner::SecretsManagerResourcePolicy);
    }
    if resource_type == secretsmanager_secret::SECRETSMANAGER_SECRET {
        return Some(Owner::SecretsManagerSecret);
    }
    if resource_type
        == secretsmanager_secret_target_attachment::SECRETSMANAGER_SECRET_TARGET_ATTACHMENT
    {
        return Some(Owner::SecretsManagerSecretTargetAttachment);
    }
    if resource_type == step_functions_state_machine::STEP_FUNCTIONS_STATE_MACHINE {
        return Some(Owner::StepFunctionsStateMachine);
    }
    if let Some(kind) = step_functions_versions_and_aliases::kind_of(resource_type) {
        return Some(Owner::StepFunctionsVersionOrAlias(kind));
    }
    if let Some(kind) = apigateway_rest_api::kind_of(resource_type) {
        return Some(Owner::ApiGatewayRestApi(kind));
    }
    if let Some(kind) = application_auto_scaling::kind_of(resource_type) {
        return Some(Owner::ApplicationAutoScaling(kind));
    }
    if let Some(kind) = appconfig_resources::kind_of(resource_type) {
        return Some(Owner::AppConfigResource(kind));
    }
    if let Some(kind) = appconfig_rollout::kind_of(resource_type) {
        return Some(Owner::AppConfigRollout(kind));
    }
    if resource_type == crate::state::template::APPCONFIG_EXPERIMENT_RUN {
        return Some(Owner::AppConfigExperimentRun);
    }
    if let Some(kind) = appsync_resources::kind_of(resource_type) {
        return Some(Owner::AppSyncResource(kind));
    }
    if let Some(kind) = elastic_load_balancing::kind_of(resource_type) {
        return Some(Owner::ElasticLoadBalancing(kind));
    }
    if resource_type == elbv2_listener_certificate::ELB_LISTENER_CERTIFICATE {
        return Some(Owner::ElbListenerCertificate);
    }
    if resource_type == elbv2_trust_store_revocation::ELB_TRUST_STORE_REVOCATION {
        return Some(Owner::ElbTrustStoreRevocation);
    }
    if let Some(kind) = cloudfront_resources::kind_of(resource_type) {
        return Some(Owner::CloudFrontResource(kind));
    }
    if let Some(kind) = appsync_domain_names::kind_of(resource_type) {
        return Some(Owner::AppSyncDomainName(kind));
    }
    if let Some(kind) = appsync_event_and_merged_apis::kind_of(resource_type) {
        return Some(Owner::AppSyncEventOrMergedApi(kind));
    }
    if let Some(kind) = service_discovery::kind_of(resource_type) {
        return Some(Owner::ServiceDiscovery(kind));
    }
    if let Some(kind) = athena_resources::kind_of(resource_type) {
        return Some(Owner::Athena(kind));
    }
    if let Some(kind) = mediaconvert_resources::kind_of(resource_type) {
        return Some(Owner::MediaConvert(kind));
    }
    if let Some(kind) = medialive_resources::kind_of(resource_type) {
        return Some(Owner::MediaLive(kind));
    }
    if let Some(kind) = mediaconnect_resources::kind_of(resource_type) {
        return Some(Owner::MediaConnectResource(kind));
    }
    if resource_type == ssm_patch_baseline::SSM_PATCH_BASELINE {
        return Some(Owner::SsmPatchBaseline);
    }
    if let Some(kind) = efs_resources::kind_of(resource_type) {
        return Some(Owner::EfsResource(kind));
    }
    if let Some(kind) = s3files_resources::kind_of(resource_type) {
        return Some(Owner::S3FilesResource(kind));
    }
    if resource_type == s3_access_point::S3_ACCESS_POINT {
        return Some(Owner::S3AccessPoint);
    }
    if let Some(kind) = s3control_resources::kind_of(resource_type) {
        return Some(Owner::S3ControlResource(kind));
    }
    if let Some(kind) = identitystore_resources::kind_of(resource_type) {
        return Some(Owner::IdentityStoreResource(kind));
    }
    if let Some(kind) = sagemaker_studio::kind_of(resource_type) {
        return Some(Owner::SageMakerStudio(kind));
    }
    if let Some(kind) = sagemaker_ai_entities::kind_of(resource_type) {
        return Some(Owner::SageMakerAiEntity(kind));
    }
    if resource_type == sagemaker_image::SAGEMAKER_IMAGE {
        return Some(Owner::SageMakerImage);
    }
    if resource_type == rum_app_monitor::RUM_APP_MONITOR {
        return Some(Owner::RumAppMonitor);
    }
    if let Some(kind) = workspaces_resources::kind_of(resource_type) {
        return Some(Owner::WorkSpacesResource(kind));
    }
    provisioner_for(resource_type).map(Owner::Builtin)
}
