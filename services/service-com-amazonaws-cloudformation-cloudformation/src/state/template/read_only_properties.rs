// SPDX-License-Identifier: CC0-1.0

//! The properties a resource type's schema marks READ-ONLY: values the owning service
//! COMPUTES for a resource rather than inputs any handler of the type takes.
//!
//! A resource provider schema classifies a type's properties, and the ones it lists under
//! `readOnlyProperties` are the ones a read of the resource ANSWERS with and no create or
//! update accepts — a resource's assigned identifier, the endpoint a service serves it on.
//! They are still properties of the type, so a template may carry one and a schema
//! validation passes it; what the deployment then does with it is NOTHING: there is no
//! member of any call it could travel as, so the document the owning service is asked to
//! create the resource with is the declaration WITHOUT it, and the value the resource
//! really carries stays that service's own.
//!
//! That is what this module holds: one row per resource type whose schema's read-only
//! classification this emulator knows, and the reading of the deployed property document
//! that drops them ([`without_read_only`], which
//! [`super::resolve_properties`] applies as it evaluates each declaration). A type with no
//! row is left exactly as declared, the same way every other catalogue of a type's schema
//! facts here is deliberately partial ([`crate::state::property_validation`] says so in
//! full).
//!
//! What a type's own HANDLER then does about a read-only property it was handed is that
//! handler's, and the two answers are both recorded: most ignore it, and the ones that REFUSE
//! the declaration for carrying it are named in [`REFUSED_READ_ONLY_PROPERTIES`] — such a
//! property is left in the document so the handler has it to refuse
//! ([`crate::state::provisioning::model_validation`] words that refusal), since dropping it
//! would deploy a declaration the real service does not.

use ::serde_json::Value;

/// One resource type and the properties its schema marks read-only.
#[derive(Debug, Clone, Copy)]
pub struct ReadOnlyProperties {
    /// The resource type the row is about, as a template declares it.
    pub resource_type: &'static str,
    /// Every property its schema lists under `readOnlyProperties`, in the order that list
    /// publishes them.
    pub read_only: &'static [&'static str],
}

/// The types this emulator knows the READ-ONLY properties of.
///
/// Source for each row: the resource type's `readOnlyProperties` pointers, with the
/// `/properties/` prefix of each dropped — the properties the type's "Return values"
/// section publishes as `Fn::GetAtt` attributes and its property reference does not
/// document as settable, which is the same classification Cloud Control API reads a
/// resource model's identity out of.
pub const READ_ONLY_PROPERTIES: &[ReadOnlyProperties] = &[
    // `AWS::ARCRegionSwitch::Plan`: the ARN ARC Region Switch minted for the plan and the two
    // members of its record that service decides — the account that owns it and the version it
    // is held at. `CreatePlan` takes the plan's name and no identifier at all, and none of the
    // three is a member of that call or of `UpdatePlan`.
    ReadOnlyProperties {
        resource_type: crate::state::provisioner::arc_region_switch_plans::ARC_REGION_SWITCH_PLAN,
        read_only: crate::state::provisioner::arc_region_switch_plans::PLAN_ATTRIBUTES,
    },
    // `AWS::CodeConnections::Connection`: the ARN AWS CodeConnections minted for the connection,
    // the status it holds it in and the account that owns it. `CreateConnection` takes the
    // connection's name, provider and host and no identifier at all, and none of the three is a
    // member of that call.
    ReadOnlyProperties {
        resource_type: crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_CONNECTION,
        read_only: crate::state::provisioner::codeconnections_resources::CONNECTION_ATTRIBUTES,
    },
    // `AWS::CodeStarConnections::Connection`: the same three values of a connection at that API's
    // earlier endpoint, and no member of the call that creates one there either.
    ReadOnlyProperties {
        resource_type: crate::state::provisioner::codestarconnections_resources::CODESTARCONNECTIONS_CONNECTION,
        read_only: crate::state::provisioner::codeconnections_resources::CONNECTION_ATTRIBUTES,
    },
    // `AWS::CodeConnections::Host`: the ARN that service minted for the host, the id inside that
    // ARN and the status it holds the host in — none of them a member of `CreateHost` or
    // `UpdateHost`.
    ReadOnlyProperties {
        resource_type: crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_HOST,
        read_only: crate::state::provisioner::codeconnections_resources::HOST_ATTRIBUTES,
    },
    // `AWS::AutoScalingPlans::ScalingPlan`: the plan's ARN, the name it was created under and the
    // version AWS Auto Scaling assigned it. The type's own properties are the application source
    // it covers and its scaling instructions — `CreateScalingPlan`'s name member is
    // CloudFormation's to decide and its version is that service's to assign, and no call of that
    // service carries an ARN at all — so none of the three is an input any handler of the type
    // takes.
    ReadOnlyProperties {
        resource_type: crate::state::provisioner::autoscaling_plans::AUTOSCALING_PLANS_SCALING_PLAN,
        read_only: crate::state::provisioner::autoscaling_plans::SCALING_PLAN_ATTRIBUTES,
    },
    // `AWS::CertificateManager::AcmeEndpoint`: the `EndpointUrl` ACM SERVES the endpoint on.
    // `CreateAcmeEndpoint` takes the endpoint's authorization behavior, its contact
    // requirement, its certificate authority and its tags and no URL at all, and
    // `UpdateAcmeEndpoint` carries none either
    // (`smithy_query(operation="CreateAcmeEndpoint,UpdateAcmeEndpoint")`): the address is that
    // service's own to assign, and `DescribeAcmeEndpoint` and `ListAcmeEndpoints` are what
    // report it. (The `AcmeEndpointArn` is NOT one: a declaration that states it names the
    // endpoint it asks for, which is what the pre-deployment existence check reads back
    // ([`crate::state::template::declared_name_property`]).)
    ReadOnlyProperties {
        resource_type: super::ACM_ACME_ENDPOINT,
        read_only: &[crate::state::provisioner::acm_resources::ACME_ENDPOINT_URL_ATTRIBUTE],
    },
    // `AWS::WAFv2::LoggingConfiguration`: the `ManagedByFirewallManager` flag, which says whether
    // Firewall Manager created the configuration. `PutLoggingConfiguration` takes the
    // `LoggingConfiguration` the type's other properties ARE and nothing else
    // (`smithy_query(query="operation",operation="PutLoggingConfiguration")`), so the flag is no
    // input to any call the type makes: it is that service's own to report, which
    // `GetLoggingConfiguration` is what does ([`crate::state::provisioner::wafv2_logging`]).
    ReadOnlyProperties {
        resource_type: crate::state::provisioner::wafv2_logging::WAFV2_LOGGING_CONFIGURATION,
        read_only: crate::state::provisioner::wafv2_logging::WAFV2_LOGGING_BOOLEAN_ATTRIBUTES,
    },
    // `AWS::ApplicationInsights::Application`: the `ApplicationARN` Application Insights
    // addresses the application by, which that service builds from the resource group the
    // application monitors and no member of `CreateApplication` accepts.
    ReadOnlyProperties {
        resource_type: super::APPLICATION_INSIGHTS_APPLICATION,
        read_only: &[super::APPLICATION_INSIGHTS_APPLICATION_ARN_ATTRIBUTE],
    },
    // The `AWS::ApiGateway::*` types whose IDENTITY API Gateway assigns
    // ([`super::identity_is_service_assigned`]): each create of one takes no identifier and
    // answers the id that service minted, so the id is no member of any call the type makes and
    // a declaration stating it is deployed as though it had not — the resource is made under
    // the id API Gateway chose, which is what the type's own `Ref`, and its `Fn::GetAtt`
    // attribute where it publishes one, then report.
    //
    // A REST API publishes two: the `RestApiId` that service assigned and the `RootResourceId`
    // of the resource it created the api with, neither a member of `CreateRestApi`,
    // `ImportRestApi` or `UpdateRestApi`.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_REST_API,
        read_only: &["RestApiId", "RootResourceId"],
    },
    // A RESOURCE of one publishes the `ResourceId` `CreateResource` answered; what a
    // declaration states is the api, the parent resource and the path segment.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_RESOURCE,
        read_only: &["ResourceId"],
    },
    // A DEPLOYMENT publishes the `DeploymentId` `CreateDeployment` answered; what a declaration
    // states is the api, the description and the stage the snapshot is deployed to.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_DEPLOYMENT,
        read_only: &["DeploymentId"],
    },
    // An API KEY publishes the `APIKeyId` `CreateApiKey` answered; what a declaration states is
    // the key's own name, value and stage keys.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_API_KEY,
        read_only: &["APIKeyId"],
    },
    // An AUTHORIZER publishes the `AuthorizerId` `CreateAuthorizer` answered; what a
    // declaration states is the api, the authorizer's name, type, identity source and the
    // function or user pools behind it.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_AUTHORIZER,
        read_only: &["AuthorizerId"],
    },
    // A REQUEST VALIDATOR publishes the `RequestValidatorId` `CreateRequestValidator`
    // answered; what a declaration states is the api, the validator's name and the halves of a
    // request it checks.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_REQUEST_VALIDATOR,
        read_only: &["RequestValidatorId"],
    },
    // A CLIENT CERTIFICATE publishes the `ClientCertificateId` `GenerateClientCertificate`
    // answered; what a declaration states is the certificate's description and its tags.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_CLIENT_CERTIFICATE,
        read_only: &["ClientCertificateId"],
    },
    // A VPC LINK publishes the `VpcLinkId` `CreateVpcLink` answered; what a declaration states
    // is the link's name, description, tags and the load balancers it reaches. A DOCUMENTATION
    // PART publishes the `DocumentationPartId` `CreateDocumentationPart` answered; what a
    // declaration states is the api, the location inside it and the content. That part id is the
    // one read-only property of these types this emulator records the type's own handler
    // REFUSING a declaration for ([`REFUSED_READ_ONLY_PROPERTIES`]), so it stays in the document
    // for that refusal to be made of.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_VPC_LINK,
        read_only: &["VpcLinkId"],
    },
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_DOCUMENTATION_PART,
        read_only: &[APIGATEWAY_DOCUMENTATION_PART_ID],
    },
    // A GATEWAY RESPONSE publishes the plain `Id` the three types below publish: the identifier
    // of the customization itself, which API Gateway addresses by the api and the response type
    // the declaration states ([`crate::state::template::apigateway_gateway_response_identity`])
    // and `PutGatewayResponse` takes no member for. It is a read-only property this emulator
    // records the type's own handler REFUSING a declaration for
    // ([`REFUSED_READ_ONLY_PROPERTIES`]), so it stays in the document for that refusal to be
    // made of.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_GATEWAY_RESPONSE,
        read_only: &[APIGATEWAY_ID],
    },
    // A USAGE PLAN, a USAGE PLAN KEY and the ACCOUNT's own settings each publish ONE read-only
    // property, `Id`: the id `CreateUsagePlan` answered, the id of the association
    // `CreateUsagePlanKey` made, and the identifier of the account's own API Gateway settings,
    // which no call of that service takes at all.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_USAGE_PLAN,
        read_only: &[APIGATEWAY_ID],
    },
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_USAGE_PLAN_KEY,
        read_only: &[APIGATEWAY_ID],
    },
    ReadOnlyProperties {
        resource_type: super::APIGATEWAY_ACCOUNT,
        read_only: &[APIGATEWAY_ID],
    },
    // `AWS::ApiGatewayV2::Api`: the api's own id, the endpoint API Gateway v2 serves it on —
    // "the default endpoint for an API" — and the ARN of that api's own invoke surface. That
    // service assigns the id when it makes the api and the other two are built from it, and
    // none of the three is a member of `CreateApi`, `ImportApi` or `UpdateApi`.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAYV2_API,
        read_only: &["ApiEndpoint", "ApiId", "ExecuteApiArn"],
    },
    // `AWS::ApiGatewayV2::Integration`: the `IntegrationId` API Gateway v2 assigns the
    // integration it makes. `CreateIntegration` (`POST /v2/apis/{ApiId}/integrations`) declares
    // no member for it — the id is only in that call's ANSWER and in a read of the integration —
    // so the declaration this type's provider deploys is the one WITHOUT it, and the identity
    // the stack publishes for the resource (its `Ref`, its own `IntegrationId` attribute and its
    // physical id) is the id that service minted. Which is what makes a consumer resource that
    // reads the attribute — a route whose `Target` is `integrations/<IntegrationId>` —
    // address the integration the api really holds.
    //
    // Its SIBLING types inside an api — an authorizer, a deployment, a route, a model — are not
    // catalogued here: what each of their providers does with a declared identifier is read from
    // that type's own recorded deployment, and what is recorded for them so far is a declared
    // `AuthorizerId` or `DeploymentId` kept as the resource's identity
    // ([`crate::state::provisioner::apigatewayv2_stated_identifier`]), so none of them has a row
    // yet. A row is added as a type's behaviour is observed, exactly as the handler behaviour
    // below ([`REFUSED_READ_ONLY_PROPERTIES`]) is, and the absence of one stays the deliberate
    // partiality this module's header describes.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAYV2_INTEGRATION,
        read_only: &[APIGATEWAYV2_INTEGRATION_ID],
    },
    // `AWS::ApiGatewayV2::RoutingRule`: the rule's own id and the ARN API Gateway v2 builds
    // around it. That service assigns the id when it makes the rule and the ARN carries it, and
    // neither is a member of `CreateRoutingRule` or `PutRoutingRule`.
    ReadOnlyProperties {
        resource_type: super::APIGATEWAYV2_ROUTING_RULE,
        read_only: &[
            crate::state::provisioner::ROUTING_RULE_ARN_ATTRIBUTE,
            crate::state::provisioner::ROUTING_RULE_ID_ATTRIBUTE,
        ],
    },
    // `AWS::ApiGatewayV2::PortalProduct`: the id API Gateway v2 minted for the product, the
    // ARN it built around it and the instant it records the product was last changed at. That
    // service assigns the id when it makes the product, the ARN carries it, the instant is its
    // own clock's, and none of the three is a member of `CreatePortalProduct` or
    // `UpdatePortalProduct`.
    ReadOnlyProperties {
        resource_type: crate::state::provisioner::apigatewayv2_portal_products::APIGATEWAYV2_PORTAL_PRODUCT,
        read_only: &[
            crate::state::provisioner::PORTAL_PRODUCT_LAST_MODIFIED_ATTRIBUTE,
            crate::state::provisioner::PORTAL_PRODUCT_ARN_ATTRIBUTE,
            crate::state::provisioner::PORTAL_PRODUCT_ID_ATTRIBUTE,
        ],
    },
    // `AWS::ApiGatewayV2::ApiGatewayManagedOverrides`: the resource's own `Id`, which no call
    // of API Gateway v2 takes at all — the overrides are written onto resources that service
    // manages for the api, and each patch is addressed by the api and that resource's own
    // identifier.
    ReadOnlyProperties {
        resource_type: crate::state::provisioner::apigatewayv2_managed_overrides::APIGATEWAYV2_MANAGED_OVERRIDES,
        read_only: &[crate::state::provisioner::MANAGED_OVERRIDES_ID_ATTRIBUTE],
    },
    // The `AWS::AppSync::*` types, whose read-only properties are the identifiers, ARNs and
    // endpoints AWS AppSync ASSIGNS a resource as it makes it: that service takes no identifier
    // on any of these creates — it answers the one it minted — and builds every ARN and every
    // served address around it, so none of them is a member of a create or an update of the
    // type and a declaration stating one is deployed as though it had not.
    //
    // An EVENT API publishes the id AppSync minted, the ARN built on it and the `Dns` records of
    // the two endpoints it is served at; what a declaration states is the API's `Name`, its
    // `EventConfig`, its `OwnerContact` and its `Tags`.
    ReadOnlyProperties {
        resource_type: super::APPSYNC_API,
        read_only: &["ApiArn", "ApiId", "Dns"],
    },
    // A CHANNEL NAMESPACE publishes the ARN AppSync builds for it under the API that holds it,
    // which carries that API's minted id; what a declaration states is the API, the namespace's
    // name, its handlers and its authorization modes.
    ReadOnlyProperties {
        resource_type: super::APPSYNC_CHANNEL_NAMESPACE,
        read_only: &["ChannelNamespaceArn"],
    },
    // A GRAPHQL API publishes the same pair and the four addresses it is served at — the two
    // endpoints' urls and the DNS records they are built on.
    ReadOnlyProperties {
        resource_type: super::APPSYNC_GRAPHQL_API,
        read_only: &[
            "ApiId",
            "Arn",
            "GraphQLDns",
            "GraphQLUrl",
            "RealtimeDns",
            "RealtimeUrl",
        ],
    },
    // The children of a GraphQL API each publish the ARN AppSync builds under that API, and a
    // pipeline function the `FunctionId` that service minted beside it. A data source's `Name`
    // and a function's are NOT read-only: each is what its create is made under.
    ReadOnlyProperties {
        resource_type: super::APPSYNC_DATA_SOURCE,
        read_only: &["DataSourceArn"],
    },
    ReadOnlyProperties {
        resource_type: super::APPSYNC_RESOLVER,
        read_only: &["ResolverArn"],
    },
    ReadOnlyProperties {
        resource_type: super::APPSYNC_FUNCTION_CONFIGURATION,
        read_only: &["FunctionArn", "FunctionId"],
    },
    // An API KEY publishes the key AppSync GENERATED — which is both the value a caller
    // presents and the key's own id — and the ARN built on it; what a declaration states is the
    // API, the description and the expiry. The key's own ID is the one of the three this
    // emulator records this type's handler REFUSING a declaration for
    // ([`REFUSED_READ_ONLY_PROPERTIES`]), so it stays in the document for that refusal to be
    // made of; the key and the ARN beside it are ignored.
    ReadOnlyProperties {
        resource_type: super::APPSYNC_API_KEY,
        read_only: &["ApiKey", APPSYNC_API_KEY_ID, "Arn"],
    },
    // One TYPE of an API's schema publishes its ARN and the `Name` and `Description` AppSync
    // reads off the definition the declaration states, which is why neither of those two is an
    // input ([`crate::state::provisioning::appsync_resources`] says the same of them).
    ReadOnlyProperties {
        resource_type: super::APPSYNC_TYPE,
        read_only: &["Description", "Name", "TypeArn"],
    },
    // The LINK of a source API into a Merged API publishes the association's own id, the ARN
    // built on it, and the id and ARN of each side of the link beside the state AppSync reports
    // the merge in; what a declaration states is the two APIs' identifiers, the description and
    // the merge type.
    ReadOnlyProperties {
        resource_type: super::APPSYNC_SOURCE_API_ASSOCIATION,
        read_only: &[
            "AssociationArn",
            "AssociationId",
            "MergedApiArn",
            "MergedApiId",
            "SourceApiArn",
            "SourceApiAssociationStatus",
            "SourceApiId",
        ],
    },
    // A custom DOMAIN publishes the endpoint AppSync serves it through, the hosted zone that
    // endpoint lives in and the ARN naming the domain, and the MAPPING of an API onto one
    // publishes the association's own identifier.
    ReadOnlyProperties {
        resource_type: crate::state::provisioning::appsync_domain_names::APPSYNC_DOMAIN_NAME,
        read_only: &["AppSyncDomainName", "DomainNameArn", "HostedZoneId"],
    },
    ReadOnlyProperties {
        resource_type:
            crate::state::provisioning::appsync_domain_names::APPSYNC_DOMAIN_NAME_API_ASSOCIATION,
        read_only: &["ApiAssociationIdentifier"],
    },
    // `AWS::LakeFormation::PrincipalPermissions`: the two halves of the grant's composite
    // primary identifier, which the type's handler computes from the principal and the
    // resource the declaration names and no create or update accepts.
    ReadOnlyProperties {
        resource_type:
            crate::state::provisioner::lake_formation_permissions::LAKEFORMATION_PRINCIPAL_PERMISSIONS,
        read_only: &[
            crate::state::provisioner::lake_formation_permissions::PRINCIPAL_IDENTIFIER_PROPERTY,
            crate::state::provisioner::lake_formation_permissions::RESOURCE_IDENTIFIER_PROPERTY,
        ],
    },
    // `AWS::AutoScaling::ScheduledAction`: the `ScheduledActionName` the action is held under.
    // The type publishes it as a return value alone — "Ref returns the scheduled action name"
    // and `Fn::GetAtt ScheduledActionName` reads it — and its property reference documents no
    // name a declaration may state: CloudFormation DECIDES the name and
    // `PutScheduledUpdateGroupAction` is made under the one it minted
    // ([`crate::state::provisioner::auto_scaling_group_children`] sends that name, never the
    // declaration's). So a template that carries one is deployed as though it had not, and what
    // the stack publishes for the action is the minted name
    // ([`super::naming_rules::minted_name_budget`] is the form it takes). (The LIFECYCLE
    // HOOK beside it is NOT this case: its `LifecycleHookName` is a settable property, so the
    // hook is created under the name the declaration states.)
    ReadOnlyProperties {
        resource_type:
            crate::state::provisioner::auto_scaling_group_children::AUTOSCALING_SCHEDULED_ACTION,
        read_only: &[SCHEDULED_ACTION_NAME],
    },
    // `AWS::Logs::LogGroup`: the `Arn` Amazon CloudWatch Logs builds for a group from the
    // account, the Region and the name CloudFormation created it under, which is the one value
    // of a group that is not an input — `CreateLogGroup` has no member for it, and a read of the
    // group ANSWERS it (`LogGroup$arn`). It is the type's one `Fn::GetAtt` attribute
    // ([`super::published_attribute_names`]), so a template that ROUND-TRIPS a described group
    // carries it; the declaration is deployed as though it had not, and the ARN every reader
    // reports is the one that service built. This type's handler IGNORES it, so it carries no
    // row in [`REFUSED_READ_ONLY_PROPERTIES`].
    ReadOnlyProperties {
        resource_type: crate::state::provisioning::logs_resources::LOGS_LOG_GROUP,
        read_only: &[LOGS_LOG_GROUP_ARN],
    },
    // `AWS::SNS::Topic`: the `TopicArn` Amazon SNS builds for a topic from the account, the
    // Region and the name the topic was created under — this type's primary identifier
    // ([`crate::state::primary_identifier`]) and the one value of a topic that is not an input:
    // a topic's own properties ARE its settable attributes
    // ([`crate::state::provisioner::application_services::topic_attributes`] carries them to
    // `CreateTopic`/`SetTopicAttributes`), and the ARN is no attribute of one — that call
    // ANSWERS it. The type's "Return values" section publishes it as an `Fn::GetAtt` attribute,
    // so a template round-tripped out of a stack read carries it; the declaration is deployed as
    // though it had not, and the ARN every reader reports is the one Amazon SNS minted. This
    // type's handler IGNORES it, so it carries no row in [`REFUSED_READ_ONLY_PROPERTIES`].
    ReadOnlyProperties {
        resource_type: super::SNS_TOPIC,
        read_only: &[SNS_TOPIC_ARN],
    },
    // `AWS::Signer::SigningProfile` and `AWS::Lambda::CodeSigningConfig`: the values each owning
    // service ASSIGNS the resource it created. A signing profile's name, ARN, version and version
    // ARN are all minted by `PutSigningProfile` — none of them a member of that call, which takes
    // only the platform, the validity period and the tags — and a code signing configuration's
    // `csc-` id and the ARN around it are minted by `CreateCodeSigningConfig`, whose members are
    // the publishers, the policy, the description and the tags. Each type publishes them as its
    // `Fn::GetAtt` attributes, so a template round-tripped out of a stack read carries them; the
    // declaration is deployed as though it had not, and what every reader reports is the value the
    // owning service holds ([`crate::state::provisioning::code_signing`]).
    ReadOnlyProperties {
        resource_type: crate::state::provisioning::code_signing::SIGNER_SIGNING_PROFILE,
        read_only: crate::state::provisioning::code_signing::PROFILE_ATTRIBUTES,
    },
    ReadOnlyProperties {
        resource_type: crate::state::provisioning::code_signing::LAMBDA_CODE_SIGNING_CONFIG,
        read_only: crate::state::provisioning::code_signing::CODE_SIGNING_CONFIG_ATTRIBUTES,
    },
    // `AWS::SNS::TopicPolicy` and `AWS::SQS::QueuePolicy`: the `Id` each of the two PLURAL
    // policy types publishes, which is the identifier CloudFormation itself assigns the policy
    // resource — the generated physical id its `Ref` returns ([`super::SNS_TOPIC_POLICY`] says
    // why a policy over a LIST of resources keeps that id). Neither policy is a resource of the
    // owning service at all — it is the `Policy` attribute of the topics or queues it names
    // ([`crate::state::provisioner::application_services`] writes it) — so there is no call of
    // that service the `Id` could travel in, and a declaration stating one is deployed as though
    // it had not, the resource keeping the id CloudFormation assigned.
    ReadOnlyProperties {
        resource_type: super::SNS_TOPIC_POLICY,
        read_only: &[POLICY_RESOURCE_ID],
    },
    ReadOnlyProperties {
        resource_type: super::SQS_QUEUE_POLICY,
        read_only: &[POLICY_RESOURCE_ID],
    },
    // `AWS::SQS::Queue`: the two values Amazon SQS computes for a queue — the `QueueUrl` it
    // serves the queue at, which is also this type's primary identifier, and the `Arn` built
    // from it. Neither is a member of `CreateQueue` or `SetQueueAttributes`: a queue's
    // properties ARE its settable attributes, and these two are answered by a read of the
    // queue instead ([`crate::state::provisioner::application_services`] maps the rest).
    // `QueueUrl` is one of the two properties this emulator records a handler REFUSING
    // ([`REFUSED_READ_ONLY_PROPERTIES`]), so it stays in the document for that refusal to be
    // made of; the ARN is ignored, and the queue is created as though the declaration had not
    // carried it.
    ReadOnlyProperties {
        resource_type: super::SQS_QUEUE,
        read_only: &[SQS_QUEUE_ARN, SQS_QUEUE_URL],
    },
    // `AWS::SSM::Parameter`: the `Arn` AWS Systems Manager builds for a parameter from the
    // account, the Region and the parameter's own name, which is the one value of a parameter
    // that is not an input — `PutParameter` has no member for it, and a read of the parameter
    // ANSWERS it (`Parameter$ARN`, "the Amazon Resource Name (ARN) of the parameter"). So a
    // declaration stating it is deployed as though it had not, and the ARN every reader reports
    // is the one Parameter Store minted ([`super::published_attribute_names`] publishes it as
    // this type's `Fn::GetAtt` attribute). This type's handler IGNORES it, so it carries no row
    // in [`REFUSED_READ_ONLY_PROPERTIES`].
    ReadOnlyProperties {
        resource_type: super::SSM_PARAMETER,
        read_only: &["Arn"],
    },
    // `AWS::SecretsManager::Secret`, `AWS::SecretsManager::ResourcePolicy` and
    // `AWS::SecretsManager::RotationSchedule` each publish ONE read-only property, `Id`: the
    // ARN Secrets Manager assigns the secret, which the type's own "Return values" section
    // publishes as its `Fn::GetAtt` attribute and no member of `CreateSecret`,
    // `PutResourcePolicy` or `RotateSecret` accepts. A secret's ARN ends in six characters
    // that service draws per secret, so nothing but that service could state it.
    ReadOnlyProperties {
        resource_type: super::SECRETSMANAGER_SECRET,
        read_only: &[SECRETSMANAGER_ID],
    },
    ReadOnlyProperties {
        resource_type: "AWS::SecretsManager::ResourcePolicy",
        read_only: &[SECRETSMANAGER_ID],
    },
    ReadOnlyProperties {
        resource_type: "AWS::SecretsManager::RotationSchedule",
        read_only: &[SECRETSMANAGER_ID],
    },
    // `AWS::Redshift::EventSubscription`: the six values Amazon Redshift ANSWERS for a
    // subscription and no member of `CreateEventSubscription` or `ModifyEventSubscription`
    // accepts — the account it belongs to, the name that service holds it under, its status,
    // the instant it was created, and the source and category lists as that service RESOLVED
    // them (the declaration states its own under `SourceIds` and `EventCategories`).
    ReadOnlyProperties {
        resource_type:
            crate::state::provisioner::redshift_event_subscriptions::REDSHIFT_EVENT_SUBSCRIPTION,
        read_only: &[
            "CustSubscriptionId",
            "CustomerAwsId",
            "EventCategoriesList",
            "SourceIdsList",
            "Status",
            "SubscriptionCreationTime",
        ],
    },
    // `AWS::SES::MultiRegionEndpoint`: the three values the Amazon SES API v2 ANSWERS for an
    // endpoint and no member of `CreateMultiRegionEndpoint` accepts — the `EndpointId` that
    // service drew for it, the provisioning `Status` it reports it in, and the instant it made
    // it.
    ReadOnlyProperties {
        resource_type: crate::state::provisioner::ses_v2_resources::SES_MULTI_REGION_ENDPOINT,
        read_only: &["CreatedTimestamp", "EndpointId", "Status"],
    },
    // `AWS::SES::ConfigurationSetEventDestination`: the destination's own `Id`, which is the
    // name it was created under — what the type's `Ref` returns — rather than a member of
    // `CreateConfigurationSetEventDestination`.
    ReadOnlyProperties {
        resource_type:
            crate::state::provisioner::ses_v2_resources::SES_CONFIGURATION_SET_EVENT_DESTINATION,
        read_only: &["Id"],
    },
    // `AWS::SES::VdmAttributes`: the identifier of the account's own VDM configuration, which
    // names the account rather than being a member of `PutAccountVdmAttributes`.
    ReadOnlyProperties {
        resource_type: crate::state::provisioner::ses_v2_resources::SES_VDM_ATTRIBUTES,
        read_only: &[
            crate::state::provisioner::ses_v2_resources::VDM_ATTRIBUTES_RESOURCE_ID_ATTRIBUTE,
        ],
    },
];

/// The one read-only property `AWS::Logs::LogGroup` publishes: the ARN Amazon CloudWatch Logs
/// builds for the group, which is also the type's one `Fn::GetAtt` attribute.
const LOGS_LOG_GROUP_ARN: &str = "Arn";

/// The one read-only property the `AWS::SecretsManager::*` types above publish.
const SECRETSMANAGER_ID: &str = "Id";

/// The one read-only property the `AWS::ApiGateway::UsagePlan`,
/// `AWS::ApiGateway::UsagePlanKey` and `AWS::ApiGateway::Account` types above publish.
const APIGATEWAY_ID: &str = "Id";

/// The id AWS AppSync mints for an API key, which `AWS::AppSync::ApiKey` publishes as a
/// read-only property and its handler refuses a declaration for
/// ([`REFUSED_READ_ONLY_PROPERTIES`]).
const APPSYNC_API_KEY_ID: &str = "ApiKeyId";

/// The id API Gateway mints for a documentation part, which
/// `AWS::ApiGateway::DocumentationPart` publishes as its one read-only property and its handler
/// refuses a declaration for ([`REFUSED_READ_ONLY_PROPERTIES`]).
const APIGATEWAY_DOCUMENTATION_PART_ID: &str = "DocumentationPartId";

/// The id API Gateway v2 mints for an integration of an api, which
/// `AWS::ApiGatewayV2::Integration` publishes as its one read-only property: the value
/// `CreateIntegration` answers with and `GetIntegration` reports, and a member of neither call's
/// input.
const APIGATEWAYV2_INTEGRATION_ID: &str = "IntegrationId";

/// The name the ARN Amazon SNS mints for a topic is published under, which
/// `AWS::SNS::Topic` states as its one read-only property and its `Ref` returns.
const SNS_TOPIC_ARN: &str = "TopicArn";

/// The one read-only property the two PLURAL resource-policy types above publish: the
/// identifier CloudFormation assigns the policy resource itself.
const POLICY_RESOURCE_ID: &str = "Id";

/// The two values Amazon SQS computes for a queue, which `AWS::SQS::Queue` publishes as its
/// read-only properties: the url that service serves the queue at and the ARN built from it.
const SQS_QUEUE_URL: &str = "QueueUrl";
const SQS_QUEUE_ARN: &str = "Arn";

/// The name Amazon EC2 Auto Scaling holds a scheduled action under, which
/// `AWS::AutoScaling::ScheduledAction` publishes as its one read-only property: CloudFormation
/// mints it and the action's `Ref` returns it.
const SCHEDULED_ACTION_NAME: &str = "ScheduledActionName";

/// The read-only properties a type's own HANDLER REFUSES a declaration for, rather than
/// ignoring — one row per type that has any.
///
/// A read-only property reaches no call of the type either way ([`without_read_only`] says
/// why), so whether the handler validates the model it was handed for one is the HANDLER's
/// own behaviour and cannot be derived from the schema: `AWS::SQS::Queue`'s handler refuses a
/// declaration that states the queue's own `QueueUrl` — the identity of a queue its create
/// would mint — while it ignores the `Arn` beside it, `AWS::AppSync::ApiKey`'s refuses one
/// that states the `ApiKeyId` AWS AppSync mints while it ignores the key and the ARN beside it,
/// where the read-only properties of every other `AWS::AppSync::*` type are ignored, and
/// `AWS::ApiGateway::DocumentationPart`'s refuses one that states the `DocumentationPartId`
/// API Gateway mints — the identity its create answers with — and
/// `AWS::ApiGateway::GatewayResponse`'s refuses one that states the `Id` of the customization
/// itself, while the identifiers the other `AWS::ApiGateway::*` types publish are ignored. So
/// this is stated per type, the same way every other per-type fact about a provider is, and a
/// type with no row ignores every read-only property it carries. How each handler WORDS that
/// refusal is a fact of the handler too, which is why the row carries it
/// ([`ReadOnlyWording`]).
///
/// A property named here must be one its type's row above carries: it is read-only first, and
/// refused second, which `a_refused_read_only_property_is_one_the_type_publishes` holds the
/// rows to.
pub const REFUSED_READ_ONLY_PROPERTIES: &[RefusedReadOnlyProperties] = &[
    RefusedReadOnlyProperties {
        resource_type: super::APIGATEWAY_DOCUMENTATION_PART,
        refused: &[APIGATEWAY_DOCUMENTATION_PART_ID],
        wording: ReadOnlyWording::Sentence,
    },
    RefusedReadOnlyProperties {
        resource_type: super::APIGATEWAY_GATEWAY_RESPONSE,
        refused: &[APIGATEWAY_ID],
        wording: ReadOnlyWording::Clause,
    },
    RefusedReadOnlyProperties {
        resource_type: super::APPSYNC_API_KEY,
        refused: &[APPSYNC_API_KEY_ID],
        wording: ReadOnlyWording::Sentence,
    },
    RefusedReadOnlyProperties {
        resource_type: super::SQS_QUEUE,
        refused: &[SQS_QUEUE_URL],
        wording: ReadOnlyWording::Sentence,
    },
    RefusedReadOnlyProperties {
        resource_type: crate::state::provisioner::wafv2_logging::WAFV2_LOGGING_CONFIGURATION,
        refused: crate::state::provisioner::wafv2_logging::WAFV2_LOGGING_BOOLEAN_ATTRIBUTES,
        wording: ReadOnlyWording::Capitalised,
    },
];

/// One type's read-only properties its own handler refuses a declaration for, and the text it
/// refuses them in.
#[derive(Debug, Clone, Copy)]
pub struct RefusedReadOnlyProperties {
    /// The resource type the row is about, as a template declares it.
    pub resource_type: &'static str,
    /// The read-only properties of that type its handler refuses a declaration for.
    pub refused: &'static [&'static str],
    /// How that handler words the refusal ([`ReadOnlyWording`]).
    pub wording: ReadOnlyWording,
}

/// How a type's own handler WORDS the refusal of a read-only property it was handed.
///
/// The statement is the same for every one of them — the property is read-only — and the text
/// is the HANDLER's, which is why it is recorded per type beside the properties it refuses: a
/// handler is a program of its own, and two of them state it differently. Neither form carries
/// a document location, since the handler checked the model itself rather than running it
/// through the schema validator
/// ([`crate::state::provisioning::model_validation::read_only_reason`] renders them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadOnlyWording {
    /// A full SENTENCE: `<Property> is a read-only property.`
    Sentence,
    /// The same statement as a CLAUSE, unhyphenated and closed by nothing:
    /// `<Property> is a read only property`
    Clause,
    /// The same clause with the classification CAPITALISED as the schema spells it, hyphenated
    /// and closed by nothing: `<Property> is a Read-Only property`
    Capitalised,
}

/// The properties of `resource_type` its schema marks read-only ([`READ_ONLY_PROPERTIES`]),
/// and the empty set for a type with no row.
pub fn read_only_properties(resource_type: &str) -> &'static [&'static str] {
    READ_ONLY_PROPERTIES
        .iter()
        .find(|row| row.resource_type == resource_type)
        .map_or(&[], |row| row.read_only)
}

/// The read-only properties of `resource_type` its own handler REFUSES a declaration for
/// ([`REFUSED_READ_ONLY_PROPERTIES`]), and the empty set for a type with no row.
pub fn refused_read_only_properties(resource_type: &str) -> &'static [&'static str] {
    refused_read_only_row(resource_type).map_or(&[], |row| row.refused)
}

/// How `resource_type`'s own handler words that refusal ([`ReadOnlyWording`]), and the
/// sentence form for a type with no row — which is the form every handler whose wording this
/// emulator has not recorded otherwise states it in.
pub fn read_only_refusal_wording(resource_type: &str) -> ReadOnlyWording {
    refused_read_only_row(resource_type).map_or(ReadOnlyWording::Sentence, |row| row.wording)
}

/// The row [`REFUSED_READ_ONLY_PROPERTIES`] holds for `resource_type`, if it holds one.
fn refused_read_only_row(resource_type: &str) -> Option<&'static RefusedReadOnlyProperties> {
    REFUSED_READ_ONLY_PROPERTIES
        .iter()
        .find(|row| row.resource_type == resource_type)
}

/// `properties` as the document the owning service is asked to apply: the declaration
/// without any member its type's schema marks read-only.
///
/// Such a member is no input to any call of the type, so a deployment that carried it would
/// have nowhere to send it — and one that refused the declaration for it would refuse a
/// template the real service deploys. Dropping it is what makes the value the resource
/// carries the OWNING service's own, which is what every reader of the resource then
/// reports.
///
/// One read-only member is KEPT: the one its type's own handler refuses a declaration for
/// ([`REFUSED_READ_ONLY_PROPERTIES`]). That handler never sends it anywhere either — it makes
/// no call at all — but the document it validates is the one the declaration stated, so the
/// member it refuses has to still be in it.
///
/// A document that is not an object carries no member to drop, and a type with no row keeps
/// every member exactly as declared.
pub fn without_read_only(resource_type: &str, properties: Value) -> Value {
    let read_only = read_only_properties(resource_type);
    if read_only.is_empty() {
        return properties;
    }
    let refused = refused_read_only_properties(resource_type);
    let Value::Object(declared) = properties else {
        return properties;
    };
    Value::Object(
        declared
            .into_iter()
            .filter(|(property, _)| {
                !read_only.contains(&property.as_str()) || refused.contains(&property.as_str())
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::json;

    /// RULE: a member a type's schema marks read-only is left out of the document the owning
    /// service is asked to apply, and every other member is carried exactly as declared — for
    /// a type whose read-only classification this emulator knows. A type with no row keeps
    /// every member, whatever it is called.
    ///
    /// The rows span what the rule generalises over: which read-only property is carried, how
    /// many at once, the form of its value, a document carrying none of them, a document that
    /// is not an object at all, and a type the catalogue holds no row for — including one
    /// whose own property set states a member another type marks read-only, and a SIBLING of a
    /// type with a row whose own declared identifier is kept instead
    /// ([`crate::state::provisioner::apigatewayv2_stated_identifier`]).
    #[test]
    fn a_read_only_property_is_left_out_of_the_deployed_document() {
        // (case, resource type, the declaration, the document the deployment applies).
        let rows: &[(&str, &str, Value, Value)] = &[
            (
                "an api carrying the read-only endpoint beside its own members",
                super::super::APIGATEWAYV2_API,
                json!({"Name": "an-api", "ProtocolType": "HTTP", "ApiEndpoint": "https://x"}),
                json!({"Name": "an-api", "ProtocolType": "HTTP"}),
            ),
            (
                "an api carrying both read-only properties, one of them not text",
                super::super::APIGATEWAYV2_API,
                json!({"Body": {"openapi": "3.0.1"}, "ApiEndpoint": "https://x", "ApiId": 7}),
                json!({"Body": {"openapi": "3.0.1"}}),
            ),
            (
                "an api carrying the read-only ARN of its own invoke surface",
                super::super::APIGATEWAYV2_API,
                json!({"Name": "an-api", "ExecuteApiArn": "arn:aws:execute-api:us-east-1:0:x"}),
                json!({"Name": "an-api"}),
            ),
            (
                "an api carrying none of them",
                super::super::APIGATEWAYV2_API,
                json!({"Name": "an-api", "ProtocolType": "WEBSOCKET"}),
                json!({"Name": "an-api", "ProtocolType": "WEBSOCKET"}),
            ),
            (
                "an api declaring no property document at all",
                super::super::APIGATEWAYV2_API,
                Value::Null,
                Value::Null,
            ),
            (
                "an integration of an api carrying the id that service mints for it, beside \
                 its own members",
                super::super::APIGATEWAYV2_INTEGRATION,
                json!({"ApiId": {"Ref": "Api"}, "IntegrationType": "MOCK",
                       "IntegrationId": "a1b2c3d"}),
                json!({"ApiId": {"Ref": "Api"}, "IntegrationType": "MOCK"}),
            ),
            (
                "an integration carrying that id as something other than text",
                super::super::APIGATEWAYV2_INTEGRATION,
                json!({"IntegrationType": "HTTP_PROXY", "IntegrationId": {"Ref": "Other"}}),
                json!({"IntegrationType": "HTTP_PROXY"}),
            ),
            (
                "an integration carrying none of it",
                super::super::APIGATEWAYV2_INTEGRATION,
                json!({"ApiId": "abcdef1", "IntegrationType": "MOCK", "Description": "echo"}),
                json!({"ApiId": "abcdef1", "IntegrationType": "MOCK", "Description": "echo"}),
            ),
            (
                "an authorizer of an api, a sibling type the catalogue holds no row for, \
                 carrying the identifier of its own that service mints",
                super::super::APIGATEWAYV2_AUTHORIZER,
                json!({"ApiId": {"Ref": "Api"}, "Name": "gate", "AuthorizerId": "wv8tmp"}),
                json!({"ApiId": {"Ref": "Api"}, "Name": "gate", "AuthorizerId": "wv8tmp"}),
            ),
            (
                "a parameter carrying the ARN its own service mints, beside its own members",
                super::super::SSM_PARAMETER,
                json!({"Name": "/a/parameter", "Type": "String", "Value": "v",
                       "Arn": "arn:aws:ssm:us-west-2:111122223333:parameter/not-the-real-one"}),
                json!({"Name": "/a/parameter", "Type": "String", "Value": "v"}),
            ),
            (
                "a parameter carrying that ARN as the only member it states",
                super::super::SSM_PARAMETER,
                json!({"Arn": {"Fn::GetAtt": ["Other", "Arn"]}}),
                json!({}),
            ),
            (
                "a parameter carrying none of them",
                super::super::SSM_PARAMETER,
                json!({"Type": "SecureString", "Value": "v", "Tier": "Advanced"}),
                json!({"Type": "SecureString", "Value": "v", "Tier": "Advanced"}),
            ),
            (
                "a topic carrying the ARN its own service mints, beside its own members",
                super::super::SNS_TOPIC,
                json!({"TopicName": "a-topic", "DisplayName": "A topic",
                       "TopicArn": "arn:aws:sns:us-east-1:000000000000:not-the-real-one"}),
                json!({"TopicName": "a-topic", "DisplayName": "A topic"}),
            ),
            (
                "a topic carrying that ARN as something other than text",
                super::super::SNS_TOPIC,
                json!({"TopicName": "a-topic", "TopicArn": 7}),
                json!({"TopicName": "a-topic"}),
            ),
            (
                "the policy over a list of topics carrying the id CloudFormation assigns it",
                super::super::SNS_TOPIC_POLICY,
                json!({"Topics": [{"Ref": "Topic"}], "PolicyDocument": {"Version": "2012-10-17"},
                       "Id": "an-id-the-template-chose"}),
                json!({"Topics": [{"Ref": "Topic"}], "PolicyDocument": {"Version": "2012-10-17"}}),
            ),
            (
                "the policy over a list of queues carrying that same id",
                super::super::SQS_QUEUE_POLICY,
                json!({"Queues": ["https://example.invalid/000/q"], "Id": "an-id"}),
                json!({"Queues": ["https://example.invalid/000/q"]}),
            ),
            (
                "the policy over a list of queues carrying none of it",
                super::super::SQS_QUEUE_POLICY,
                json!({"Queues": ["https://example.invalid/000/q"],
                       "PolicyDocument": {"Version": "2012-10-17"}}),
                json!({"Queues": ["https://example.invalid/000/q"],
                       "PolicyDocument": {"Version": "2012-10-17"}}),
            ),
            (
                "the INLINE policy of one topic, a type whose schema marks nothing read-only, \
                 carrying the member its plural sibling publishes",
                super::super::SNS_TOPIC_INLINE_POLICY,
                json!({"TopicArn": {"Ref": "Topic"}, "Id": "an-id"}),
                json!({"TopicArn": {"Ref": "Topic"}, "Id": "an-id"}),
            ),
            (
                "a type the catalogue holds no row for, whose own properties include a \
                 member another type marks read-only",
                super::super::APIGATEWAYV2_STAGE,
                json!({"ApiId": {"Ref": "Api"}, "StageName": "prod"}),
                json!({"ApiId": {"Ref": "Api"}, "StageName": "prod"}),
            ),
        ];
        for (case, resource_type, declared, applied) in rows {
            let deployed = without_read_only(resource_type, declared.clone());
            assert_eq!(
                &deployed, applied,
                "case {case:?}: expected the document the deployment applies, got {deployed:?}"
            );
        }
    }

    /// RULE: the identifier API Gateway ASSIGNS a REST-API resource is a read-only property of
    /// that resource's type, so a declaration stating it is deployed as though it had not —
    /// while the same name stated by a type that takes it as an INPUT is carried exactly as
    /// declared, because the classification is the type's own.
    ///
    /// The rows span what the rule generalises over: which of these types the declaration is
    /// of, which identifier it carries (the api's two, the id of a resource created under one,
    /// the id of a record of the account, the plain `Id` three of them publish), the form of the
    /// value (text, a number, an intrinsic), a declaration carrying nothing else, and the two
    /// types that STATE one of those names as a settable property of their own — a method's
    /// `AuthorizerId`, which names the authorizer the method uses, and a stage's
    /// `DeploymentId`, which names the snapshot it serves. The one of these types whose own
    /// handler REFUSES the declaration instead of ignoring the identifier is a documentation
    /// part, which `a_read_only_property_a_handler_refuses_is_kept_for_that_refusal` covers.
    #[test]
    fn an_api_gateway_assigned_identifier_is_left_out_of_the_deployed_document() {
        use crate::state::provisioning::apigateway_rest_api::{APIGATEWAY_METHOD, APIGATEWAY_STAGE};

        // (case, resource type, the declaration, the document the deployment applies).
        let rows: &[(&str, &str, Value, Value)] = &[
            (
                "an authorizer carrying the id its service mints, beside its own members",
                super::super::APIGATEWAY_AUTHORIZER,
                json!({"Name": "gate", "Type": "TOKEN", "AuthorizerId": "abc123"}),
                json!({"Name": "gate", "Type": "TOKEN"}),
            ),
            (
                "an authorizer carrying that id as the only member it states, as a number",
                super::super::APIGATEWAY_AUTHORIZER,
                json!({"AuthorizerId": 7}),
                json!({}),
            ),
            (
                "an api carrying both of the identifiers it publishes",
                super::super::APIGATEWAY_REST_API,
                json!({"Name": "an-api", "RestApiId": "abcde01234", "RootResourceId": "zyx987"}),
                json!({"Name": "an-api"}),
            ),
            (
                "a resource carrying the id its create answers",
                super::super::APIGATEWAY_RESOURCE,
                json!({"RestApiId": {"Ref": "Api"}, "PathPart": "items", "ResourceId": "r1"}),
                json!({"RestApiId": {"Ref": "Api"}, "PathPart": "items"}),
            ),
            (
                "a deployment carrying the id its create answers, stated as an intrinsic",
                super::super::APIGATEWAY_DEPLOYMENT,
                json!({"RestApiId": {"Ref": "Api"}, "DeploymentId": {"Fn::GetAtt": ["D", "Id"]}}),
                json!({"RestApiId": {"Ref": "Api"}}),
            ),
            (
                "an api key carrying the id API Gateway minted for it",
                super::super::APIGATEWAY_API_KEY,
                json!({"Name": "a-key", "Enabled": true, "APIKeyId": "abcde01234"}),
                json!({"Name": "a-key", "Enabled": true}),
            ),
            (
                "a request validator carrying the id its create answers",
                super::super::APIGATEWAY_REQUEST_VALIDATOR,
                json!({"Name": "body", "RequestValidatorId": "v12345"}),
                json!({"Name": "body"}),
            ),
            (
                "a client certificate carrying the id that service issued it under",
                super::super::APIGATEWAY_CLIENT_CERTIFICATE,
                json!({"Description": "a backend certificate", "ClientCertificateId": "c12345"}),
                json!({"Description": "a backend certificate"}),
            ),
            (
                "a VPC link carrying the id its create answers",
                super::super::APIGATEWAY_VPC_LINK,
                json!({"Name": "a-link", "TargetArns": ["arn:aws:elasticloadbalancing:::nlb"],
                       "VpcLinkId": "l12345"}),
                json!({"Name": "a-link", "TargetArns": ["arn:aws:elasticloadbalancing:::nlb"]}),
            ),
            (
                "a usage plan carrying the plain Id it publishes",
                super::super::APIGATEWAY_USAGE_PLAN,
                json!({"UsagePlanName": "metered", "Id": "abcde01234"}),
                json!({"UsagePlanName": "metered"}),
            ),
            (
                "an association carrying that same Id beside the pair that addresses it",
                super::super::APIGATEWAY_USAGE_PLAN_KEY,
                json!({"KeyId": {"Ref": "Key"}, "KeyType": "API_KEY", "Id": "abcde01234"}),
                json!({"KeyId": {"Ref": "Key"}, "KeyType": "API_KEY"}),
            ),
            (
                "the account's own settings carrying that same Id",
                super::super::APIGATEWAY_ACCOUNT,
                json!({"CloudWatchRoleArn": {"Fn::GetAtt": ["Role", "Arn"]}, "Id": "acc"}),
                json!({"CloudWatchRoleArn": {"Fn::GetAtt": ["Role", "Arn"]}}),
            ),
            (
                "a method, whose own AuthorizerId names the authorizer it uses",
                APIGATEWAY_METHOD,
                json!({"HttpMethod": "GET", "AuthorizationType": "CUSTOM",
                       "AuthorizerId": {"Ref": "Auth"}}),
                json!({"HttpMethod": "GET", "AuthorizationType": "CUSTOM",
                       "AuthorizerId": {"Ref": "Auth"}}),
            ),
            (
                "a stage, whose own DeploymentId names the snapshot it serves",
                APIGATEWAY_STAGE,
                json!({"StageName": "live", "DeploymentId": {"Ref": "Deployment"}}),
                json!({"StageName": "live", "DeploymentId": {"Ref": "Deployment"}}),
            ),
        ];
        for (case, resource_type, declared, applied) in rows {
            let deployed = without_read_only(resource_type, declared.clone());
            assert_eq!(
                &deployed, applied,
                "case {case:?}: expected the document the deployment applies, got {deployed:?}"
            );
        }
    }

    /// RULE: a read-only member its type's own handler REFUSES a declaration for is kept in
    /// the document that handler validates, while every other read-only member of the same
    /// type is dropped from it.
    ///
    /// The rows span what the rule generalises over: which type the declaration is of, which of
    /// that type's read-only members it carries, several of them at once, the form of the value,
    /// and a declaration carrying only the ones its handler ignores.
    #[test]
    fn a_read_only_property_a_handler_refuses_is_kept_for_that_refusal() {
        // (case, resource type, the declaration, the document the handler is handed).
        let rows: &[(&str, &str, Value, Value)] = &[
            (
                "a queue carrying the ARN its service computes",
                super::super::SQS_QUEUE,
                json!({"QueueName": "q", "Arn": "arn:aws:sqs:us-east-1:000000000000:q"}),
                json!({"QueueName": "q"}),
            ),
            (
                "a queue carrying the url its service serves it at",
                super::super::SQS_QUEUE,
                json!({"QueueName": "q", "QueueUrl": "https://example.invalid/000/q"}),
                json!({"QueueName": "q", "QueueUrl": "https://example.invalid/000/q"}),
            ),
            (
                "a queue carrying both, the ignored one stated as a document",
                super::super::SQS_QUEUE,
                json!({"VisibilityTimeout": 30, "Arn": {"Ref": "Other"}, "QueueUrl": 7}),
                json!({"VisibilityTimeout": 30, "QueueUrl": 7}),
            ),
            (
                "a queue carrying neither",
                super::super::SQS_QUEUE,
                json!({"QueueName": "q.fifo", "FifoQueue": true}),
                json!({"QueueName": "q.fifo", "FifoQueue": true}),
            ),
            (
                "a documentation part carrying the id API Gateway mints for it",
                super::super::APIGATEWAY_DOCUMENTATION_PART,
                json!({"RestApiId": {"Ref": "Api"}, "Location": {"Type": "API"},
                       "DocumentationPartId": "d12345"}),
                json!({"RestApiId": {"Ref": "Api"}, "Location": {"Type": "API"},
                       "DocumentationPartId": "d12345"}),
            ),
            (
                "an api key carrying the id AWS AppSync mints for it",
                super::super::APPSYNC_API_KEY,
                json!({"ApiId": "anapiid", "ApiKeyId": "da2-0123456789abcdefghijkl"}),
                json!({"ApiId": "anapiid", "ApiKeyId": "da2-0123456789abcdefghijkl"}),
            ),
            (
                "an api key carrying all three, the two ignored ones dropped",
                super::super::APPSYNC_API_KEY,
                json!({
                    "ApiId": "anapiid",
                    "Description": "d",
                    "ApiKey": "da2-0123456789abcdefghijkl",
                    "ApiKeyId": 7,
                    "Arn": {"Ref": "Other"},
                }),
                json!({"ApiId": "anapiid", "Description": "d", "ApiKeyId": 7}),
            ),
            (
                "an api key carrying only the two its handler ignores",
                super::super::APPSYNC_API_KEY,
                json!({"ApiId": "anapiid", "ApiKey": "da2-x", "Arn": "arn:aws:appsync:::x"}),
                json!({"ApiId": "anapiid"}),
            ),
            (
                "a documentation part carrying that id as something other than text",
                super::super::APIGATEWAY_DOCUMENTATION_PART,
                json!({"RestApiId": "a1b2c3", "DocumentationPartId": {"Ref": "Other"}}),
                json!({"RestApiId": "a1b2c3", "DocumentationPartId": {"Ref": "Other"}}),
            ),
            (
                "a documentation part carrying none of it",
                super::super::APIGATEWAY_DOCUMENTATION_PART,
                json!({"RestApiId": "a1b2c3", "Location": {"Type": "API"}}),
                json!({"RestApiId": "a1b2c3", "Location": {"Type": "API"}}),
            ),
            (
                "a gateway response carrying the id of the customization itself",
                super::super::APIGATEWAY_GATEWAY_RESPONSE,
                json!({"RestApiId": "a1b2c3", "ResponseType": "DEFAULT_4XX",
                       "Id": "a1b2c3:DEFAULT_4XX"}),
                json!({"RestApiId": "a1b2c3", "ResponseType": "DEFAULT_4XX",
                       "Id": "a1b2c3:DEFAULT_4XX"}),
            ),
            (
                "a gateway response carrying none of it",
                super::super::APIGATEWAY_GATEWAY_RESPONSE,
                json!({"RestApiId": "a1b2c3", "ResponseType": "DEFAULT_4XX",
                       "StatusCode": "404"}),
                json!({"RestApiId": "a1b2c3", "ResponseType": "DEFAULT_4XX",
                       "StatusCode": "404"}),
            ),
        ];
        for (case, resource_type, declared, handled) in rows {
            let deployed = without_read_only(resource_type, declared.clone());
            assert_eq!(
                &deployed, handled,
                "case {case:?}: expected the document the handler is handed, got {deployed:?}"
            );
        }
    }

    /// RULE: a property a type's handler refuses is one that type's schema marks read-only —
    /// it is read-only first and refused second, so every row of the refusal catalogue names a
    /// property the type's own read-only row carries.
    #[test]
    fn a_refused_read_only_property_is_one_the_type_publishes() {
        for RefusedReadOnlyProperties {
            resource_type,
            refused,
            ..
        } in REFUSED_READ_ONLY_PROPERTIES
        {
            let read_only = read_only_properties(resource_type);
            for property in *refused {
                assert!(
                    read_only.contains(property),
                    "case {resource_type:?}: expected the refused {property:?} to be one of \
                     the type's read-only properties {read_only:?}"
                );
            }
        }
    }
}
